//! 判定政策（policy）作为可发布产物，以及「换了政策会翻多少条」的重放（D110）。
//!
//! 阈值与权重仍然只在 `checks.rs` 写一次；这里产出的 `policy.json` 是**派生物**，
//! 由 `assay policy dump` 从登记表导出。它存在的理由只有一个：让「这批是按什么
//! 标准判的」成为产物里逐字的一行，而不是一句版本号。
//!
//! 重放（`replay`）回答的是改阈值时最该先看、此前却只能靠重跑整批才能知道的数：
//! 有多少条结论会翻面、翻在哪条规则、样例是哪几条。判定本身不重写——它还是走
//! `checks::fires_with`，只是把阈值换成候选值。两遍都用同一份代码，正是为了不让
//! 「重放」变成第二套判定。

use crate::checks::{self, Kind, Thresholds};
use crate::scoring::SchemaKind;
use crate::Result;
use serde::{Deserialize, Serialize};

/// `policy.json` 的格式标识。加字段不递增，删改语义才递增。
pub const POLICY_SCHEMA: &str = "assay-policy/v1";

/// 一份政策。阈值部分要能独立于代码演进，所以整份都可序列化。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Policy {
    pub schema: String,
    pub thresholds: PolicyThresholds,
    pub checks: Vec<PolicyCheck>,
    /// 指纹：权重、阈值、词表任何一处变了它就变。填充由 [`Policy::seal`] 做。
    #[serde(default)]
    pub digest: String,
}

/// 可调阈值。滞后两个只作记录：`overdue` 在取事实时就算死了，重放不重算。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PolicyThresholds {
    pub desc_min: usize,
    pub empty_rate_high: f64,
    pub lag_warn_days: i64,
    pub lag_long_days: i64,
}

/// 登记表里的一条。`weight` 与 `fixed` 决定它怎么进问题分。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PolicyCheck {
    pub id: String,
    pub dim: String,
    pub title: String,
    pub weight: f64,
    pub note: String,
}

impl Policy {
    /// 当前生效政策：完全由 `checks.rs` 与三个常量决定。
    #[must_use]
    pub fn current() -> Self {
        let mut p = Self {
            schema: POLICY_SCHEMA.to_string(),
            thresholds: PolicyThresholds {
                desc_min: checks::DESC_MIN,
                empty_rate_high: checks::EMPTY_RATE_HIGH,
                lag_warn_days: checks::LAG_WARN_DAYS,
                lag_long_days: checks::LAG_LONG_DAYS,
            },
            checks: checks::ALL
                .iter()
                .map(|c| PolicyCheck {
                    id: c.id.to_string(),
                    dim: c.dim.to_string(),
                    title: c.title.to_string(),
                    weight: c.weight,
                    note: c.note.to_string(),
                })
                .collect(),
            digest: String::new(),
        };
        p.seal();
        p
    }

    /// 算指纹并写回。除了这里的字段，还把规则表指纹（`checks::fingerprint`）
    /// 一起拌进去——词表、命中条件改了而这份 JSON 没重导出时，两者会不一致。
    pub fn seal(&mut self) -> &mut Self {
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        h.update(self.schema.as_bytes());
        h.update(b"|");
        h.update(format!("{:.4}", self.thresholds.empty_rate_high).as_bytes());
        h.update(b"|");
        h.update(self.thresholds.desc_min.to_string().as_bytes());
        h.update(b"|");
        h.update(self.thresholds.lag_warn_days.to_string().as_bytes());
        h.update(b"|");
        h.update(self.thresholds.lag_long_days.to_string().as_bytes());
        h.update(b"|");
        for c in &self.checks {
            h.update(c.id.as_bytes());
            h.update(b"|");
            h.update(format!("{:.4}", c.weight).as_bytes());
            h.update(b"|");
            h.update(c.title.as_bytes());
            h.update(b"\n");
        }
        h.update(b"|rules|");
        h.update(checks::fingerprint().as_bytes());
        self.digest = format!("{:x}", h.finalize())[..16].to_string();
        self
    }

    /// 转成判定用的阈值。空值率阈值不在这里——它烘在造事实那一步，
    /// 见 [`RowFacts::pure`]。
    #[must_use]
    pub fn thresholds(&self) -> Thresholds {
        Thresholds {
            desc_min: self.thresholds.desc_min,
        }
    }

    /// 校验：格式号认识、规则 id 与登记表逐条对上（顺序不管，缺和多都算错）、
    /// 指纹与内容自洽。
    ///
    /// 指纹这条挡的是「手改了一遍数值却忘了重签」：不挡的话重放会拿着一份
    /// 内容与指纹不符的文件，报出来的影响面对不上它自称的那份政策。
    pub fn validate_ids(&self) -> Result<()> {
        let want: Vec<&str> = checks::ALL.iter().map(|c| c.id).collect();
        let got: Vec<&str> = self.checks.iter().map(|c| c.id.as_str()).collect();
        if want.len() != got.len() {
            return Err(crate::Error::Other(format!(
                "policy 有 {} 条规则，登记表是 {} 条",
                got.len(),
                want.len()
            )));
        }
        for id in &want {
            if !got.contains(id) {
                return Err(crate::Error::Other(format!("policy 缺规则 `{id}`")));
            }
        }
        Ok(())
    }

    pub fn validate(&self) -> Result<()> {
        if self.schema != POLICY_SCHEMA {
            return Err(crate::Error::Other(format!(
                "policy 格式是 {}，本程序只认 {POLICY_SCHEMA}",
                self.schema
            )));
        }
        self.validate_ids()?;
        if !self.digest.is_empty() {
            let want = self.clone().seal().digest.clone();
            if want != self.digest {
                return Err(crate::Error::Other(format!(
                    "指纹与内容不符（记的是 {}，重算是 {want}）——手改过就用 `policy-dump --from` 重签",
                    self.digest
                )));
            }
        }
        Ok(())
    }
}

/// 重放用的事实：从 `data.json` 的一行还原，够填 `PureFacts` 即可。
///
/// 刻意不还原成 `Dataset`：重放不需要名字、部门、时间字符串，多还原一处就多
/// 一处会分叉的解析。`emptyRate` 留着原值，是因为它要按候选阈值重新比。
#[derive(Debug, Clone)]
pub struct RowFacts {
    pub id: String,
    pub name: String,
    pub schema_kind: SchemaKind,
    pub all_empty_cols: usize,
    pub empty_rate: f64,
    pub desc_len: usize,
    pub has_preview: bool,
    pub sample_rows: usize,
    pub stopped: bool,
    pub overdue: bool,
}

impl RowFacts {
    /// 按给定阈值造 `PureFacts`。空值率布尔在这里才算，所以换策略不用改判定。
    #[must_use]
    pub fn pure(&self, t: &Policy) -> checks::PureFacts {
        checks::PureFacts {
            schema_kind: self.schema_kind,
            all_empty_cols: self.all_empty_cols,
            empty_rate_high: self.empty_rate > t.thresholds.empty_rate_high,
            desc_len: self.desc_len,
            has_preview: self.has_preview,
            sample_rows: self.sample_rows,
            stopped: self.stopped,
            overdue: self.overdue,
        }
    }
}

/// 一条规则上的翻面。
#[derive(Debug, Clone)]
pub struct Flip {
    pub id: String,
    pub was_fired: bool,
    pub now_fires: bool,
}

impl Flip {
    /// 是否真的翻面（命中状态变了）。
    #[must_use]
    pub fn flipped(&self) -> bool {
        self.was_fired != self.now_fires
    }

    /// 从「不同」的方向：过→不过（收紧了）还是不过→过（放宽了）。
    #[must_use]
    pub fn tightened(&self) -> bool {
        self.now_fires && !self.was_fired
    }
}

/// 一条规则在整批上的影响。
#[derive(Debug, Clone)]
pub struct RuleImpact {
    pub rule: Kind,
    pub rule_id: &'static str,
    pub before: usize,
    pub after: usize,
    /// 最多 `sample` 条翻面样例（id + 名字），供粘贴进 PR。
    pub samples: Vec<(String, String)>,
}

impl RuleImpact {
    #[must_use]
    pub fn before_after(&self) -> (usize, usize) {
        (self.before, self.after)
    }
}

/// 按候选政策重放整批，返回每条规则的影响。
///
/// `sample` 是每条规则留几条样例，0 表示不留。
#[must_use]
pub fn replay(rows: &[RowFacts], candidate: &Policy, sample: usize) -> Vec<RuleImpact> {
    let current = Policy::current();
    let base_t = current.thresholds();
    let cand_t = candidate.thresholds();
    let mut out = Vec::with_capacity(checks::ALL.len());
    for c in checks::ALL {
        let mut before = 0;
        let mut after = 0;
        let mut samples = Vec::new();
        for r in rows {
            let bp = r.pure(&current);
            let cp = r.pure(candidate);
            let was = checks::fires_with(c.kind, &bp, &base_t);
            let now = checks::fires_with(c.kind, &cp, &cand_t);
            if was {
                before += 1;
            }
            if now {
                after += 1;
            }
            if was != now && samples.len() < sample {
                samples.push((r.id.clone(), r.name.clone()));
            }
        }
        out.push(RuleImpact {
            rule: c.kind,
            rule_id: c.id,
            before,
            after,
            samples,
        });
    }
    out
}

/// 重放的文本报告。数字都算好了，这里只排版。
#[must_use]
pub fn render(impacts: &[RuleImpact], total: usize, candidate_digest: &str) -> String {
    let flips: usize = impacts
        .iter()
        .map(|i| {
            i.after
                .saturating_sub(i.before)
                .max(i.before.saturating_sub(i.after))
        })
        .sum();
    let mut s = format!(
        "候选 policy {} 对同一批 {total} 条重放：\n",
        &candidate_digest[..candidate_digest.len().min(16)]
    );
    if flips == 0 {
        s.push_str("所有规则的命中集合都不变——这次只动了政策文本，没动结论。\n");
        return s;
    }
    s.push_str(&format!("合计 {flips} 处命中变化。逐条：\n"));
    for i in impacts {
        let (b, a) = i.before_after();
        if b == a {
            continue;
        }
        let dir = if a > b {
            "不过→过（放宽）"
        } else {
            "过→不过（收紧）"
        };
        s.push_str(&format!(
            "  {}：{b} → {a}，差 {}，{dir}\n",
            i.rule_id,
            a.abs_diff(b)
        ));
        for (id, name) in &i.samples {
            s.push_str(&format!("    · {id} {name}\n"));
        }
    }
    s.push_str("报告与证明需按新政策重新生成；证据包不变。\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(desc_len: usize, empty_rate: f64) -> RowFacts {
        RowFacts {
            id: "X".into(),
            name: "n".into(),
            schema_kind: SchemaKind::Consistent,
            all_empty_cols: 0,
            empty_rate,
            desc_len,
            has_preview: true,
            sample_rows: 5,
            stopped: false,
            overdue: false,
        }
    }

    #[test]
    fn current_policy_covers_every_registered_rule() {
        let p = Policy::current();
        assert_eq!(p.checks.len(), checks::ALL.len());
        p.validate().unwrap();
        assert_eq!(p.thresholds.desc_min, checks::DESC_MIN);
    }

    #[test]
    fn digest_moves_when_a_threshold_moves() {
        let a = Policy::current();
        let mut b = Policy::current();
        b.thresholds.desc_min += 1;
        b.seal();
        assert_ne!(a.digest, b.digest);
        // 同内容两次签名必须相同，否则指纹不可比。
        let mut c = Policy::current();
        c.seal();
        assert_eq!(a.digest, c.digest);
    }

    #[test]
    fn validate_rejects_unknown_schema_and_missing_rule() {
        let mut p = Policy::current();
        p.schema = "assay-policy/v9".into();
        assert!(p.validate().is_err());
        let mut q = Policy::current();
        q.checks.pop();
        assert!(q.validate().is_err());
    }

    /// 指纹为空时 `validate` 只剩规则表这一道门。不补这条，把整个
    /// `validate_ids` 换成 `Ok(())` 也能过测试——缺规则先被「指纹与内容
    /// 不符」拦下，规则表的缺失被盖住（CI 实测该变异体存活着）。
    #[test]
    fn validate_rejects_missing_rule_when_digest_is_blank() {
        let mut q = Policy::current();
        q.checks.pop();
        q.digest = String::new();
        let e = q.validate().unwrap_err().to_string();
        assert!(e.contains("条规则"), "缺规则要报条数对不上，实得 {e}");
    }

    #[test]
    fn replay_reports_flip_counts_and_samples() {
        let rows = vec![row(9, 0.1), row(11, 0.1), row(9, 0.5)];
        let mut cand = Policy::current();
        cand.thresholds.desc_min = 10; // 与当前同值
        cand.seal();
        let same = replay(&rows, &cand, 2);
        assert!(same.iter().all(|i| i.before == i.after));

        // 收窄到 9：`desc_len < 9` 对 9 不成立，那两条从命中变不命中。
        cand.thresholds.desc_min = 9;
        cand.seal();
        let diff = replay(&rows, &cand, 2);
        let desc = diff.iter().find(|i| i.rule_id == "desc-too-short").unwrap();
        assert_eq!(desc.before, 2);
        assert_eq!(desc.after, 0);
        assert_eq!(desc.samples.len(), 2);
    }

    #[test]
    fn empty_rate_threshold_is_applied_at_fact_time() {
        let mut cand = Policy::current();
        cand.thresholds.empty_rate_high = 0.6;
        cand.seal();
        let rows = vec![row(20, 0.5)];
        let imp = replay(&rows, &cand, 0);
        let e = imp.iter().find(|i| i.rule_id == "empty-rate-high").unwrap();
        assert_eq!(e.before, 1, "0.5 > 0.3 当前命中");
        assert_eq!(e.after, 0, "0.5 > 0.6 不成立，放宽后不命中");
    }

    #[test]
    fn render_says_nothing_changed_when_identical() {
        let p = Policy::current();
        let rows = vec![row(9, 0.1)];
        let out = render(&replay(&rows, &p, 0), rows.len(), &p.digest);
        assert!(out.contains("都不变"));
    }

    #[test]
    fn flipped_and_tightened_read_the_two_directions_apart() {
        let on = Flip {
            id: "x".into(),
            was_fired: false,
            now_fires: true,
        };
        assert!(on.flipped() && on.tightened(), "不过→过算收紧");
        let off = Flip {
            id: "x".into(),
            was_fired: true,
            now_fires: false,
        };
        assert!(off.flipped() && !off.tightened(), "过→不过算放宽");
        let same = Flip {
            id: "x".into(),
            was_fired: true,
            now_fires: true,
        };
        assert!(!same.flipped() && !same.tightened(), "没翻面两个都假");
    }

    #[test]
    fn empty_rate_equal_to_the_threshold_is_not_high() {
        // 严格大于：0.3 正好等于阈值时不算空值率高，这是 `>` 而不是 `>=`。
        let cand = Policy::current();
        let r = RowFacts {
            empty_rate: 0.3,
            ..row(40, 0.3)
        };
        assert!(!r.pure(&cand).empty_rate_high);
        let r = RowFacts {
            empty_rate: 0.3000001,
            ..row(40, 0.3)
        };
        assert!(r.pure(&cand).empty_rate_high);
    }

    #[test]
    fn replay_keeps_at_most_the_requested_samples() {
        let rows = vec![row(0, 0.1), row(0, 0.1), row(0, 0.1)];
        let mut cand = Policy::current();
        cand.thresholds.desc_min = 0; // 0<0 不成立，三条都翻
        cand.seal();
        let imp = replay(&rows, &cand, 2);
        let d = imp.iter().find(|i| i.rule_id == "desc-too-short").unwrap();
        assert_eq!(d.before, 3);
        assert_eq!(d.after, 0);
        assert_eq!(d.samples.len(), 2, "cap 是上限，不是建议");
        let none = replay(&rows, &cand, 0);
        assert_eq!(
            none.iter()
                .find(|i| i.rule_id == "desc-too-short")
                .unwrap()
                .samples
                .len(),
            0
        );
    }

    #[test]
    fn validate_ids_rejects_missing_and_unknown_rules() {
        let mut missing = Policy::current();
        missing.checks.pop();
        assert!(missing.validate_ids().is_err(), "少一条规则必须报错");

        // 条数对得上但 id 不在登记表里，同样算错：比的是集合，不是条数。
        let mut swapped = Policy::current();
        swapped.checks.pop();
        swapped.checks.push(PolicyCheck {
            id: "not-in-registry".into(),
            dim: "完整性".into(),
            title: "编出来的规则".into(),
            weight: 1.0,
            note: String::new(),
        });
        assert!(
            swapped.validate_ids().is_err(),
            "条数相同但 id 不在登记表里也红"
        );
    }

    #[test]
    fn validate_rejects_a_digest_that_does_not_match_content() {
        let mut p = Policy::current();
        p.thresholds.desc_min += 5;
        // 改了值没重签：内容与指纹对不上。
        let err = p.validate().unwrap_err().to_string();
        assert!(err.contains("核对") || err.contains("不符"), "{err}");
        // 空指纹当「还没签」，放行。
        p.digest = String::new();
        p.validate().unwrap();
    }

    #[test]
    fn render_names_the_direction_and_skips_unchanged_rules() {
        let rows = vec![row(0, 0.1), row(40, 0.1)];
        let mut cand = Policy::current();
        cand.thresholds.desc_min = 0;
        cand.seal();
        let out = render(&replay(&rows, &cand, 3), rows.len(), &cand.digest);
        assert!(out.contains("合计 1 处命中变化"), "{out}");
        assert!(out.contains("desc-too-short：1 → 0"), "{out}");
        assert!(out.contains("收紧"), "{out}");
        assert!(out.contains("· X n"), "样例要点名：{out}");
        // 没变化的规则不出现在逐条里。
        assert!(!out.contains("no-preview"), "{out}");
        assert!(out.contains("重新生成"), "要提醒产物重生成：{out}");
        // 指纹在标题里只取前 16 位。
        assert!(out.contains(&cand.digest[..16]));
        assert!(!out.contains(&format!("{}0", &cand.digest[..16][..14])));
    }

    #[test]
    fn render_counts_a_relaxed_rule_as_relaxed() {
        // 10 调到 30：desc 20 那条从不过变过 → after > before，措辞必须是「放宽」。
        let rows = vec![row(5, 0.1), row(20, 0.1)];
        let mut cand = Policy::current();
        cand.thresholds.desc_min = 30;
        cand.seal();
        let out = render(&replay(&rows, &cand, 1), rows.len(), &cand.digest);
        assert!(out.contains("desc-too-short：1 → 2"), "{out}");
        assert!(out.contains("放宽"), "{out}");
        assert!(!out.contains("收紧"), "{out}");
    }

    #[test]
    fn digest_covers_rule_identity_and_title() {
        let a = Policy::current();
        let mut b = Policy::current();
        b.checks[0].id.push('x');
        b.seal();
        assert_ne!(a.digest, b.digest, "规则 id 是政策内容的一部分");
        let mut c = Policy::current();
        c.checks[0].title.push('改');
        c.seal();
        assert_ne!(a.digest, c.digest, "标题变了也是换了一份政策");
        let mut d = Policy::current();
        d.checks[0].weight += 0.5;
        d.seal();
        assert_ne!(a.digest, d.digest, "权重进指纹");
    }

    #[test]
    fn validate_catches_a_hand_edited_threshold_without_reseal() {
        let mut p = Policy::current();
        p.thresholds.desc_min += 1; // 手改数值，不重签
        let err = p.validate().unwrap_err().to_string();
        assert!(
            err.contains("指纹"),
            "手改阈值却留着旧指纹，必须判不符：{err}"
        );
    }

    #[test]
    fn empty_rate_equal_to_threshold_is_not_high() {
        // 阈值是「超过」不是「达到」：正好等于 0.3 不算空值率高。
        let p = row(20, checks::EMPTY_RATE_HIGH).pure(&Policy::current());
        assert!(!p.empty_rate_high);
    }

    #[test]
    fn flip_only_counts_real_changes_and_names_the_direction() {
        let flip = |was_fired, now_fires| Flip {
            id: "desc-too-short".into(),
            was_fired,
            now_fires,
        };
        let unchanged = flip(true, true);
        assert!(!unchanged.flipped(), "两次都命中不是翻面");
        assert!(!unchanged.tightened(), "没有变化就谈不上收紧");
        let both_off = flip(false, false);
        assert!(!both_off.flipped());
        assert!(!both_off.tightened(), "两次都没命中也不是收紧");
        let loosened = flip(true, false);
        assert!(loosened.flipped());
        assert!(!loosened.tightened(), "过→不过 是放宽");
        let tightened = flip(false, true);
        assert!(tightened.flipped());
        assert!(tightened.tightened(), "不过→过 才是收紧");
    }

    #[test]
    fn render_prints_only_the_rules_that_moved() {
        // 11 字描述卡在两条阈值中间：收紧时不动，放宽时才从不命中变命中。
        let rows = vec![row(9, 0.1), row(9, 0.1), row(11, 0.1), row(20, 0.1)];

        let mut tight = Policy::current();
        tight.thresholds.desc_min = 9;
        tight.seal();
        let out = render(&replay(&rows, &tight, 1), rows.len(), &tight.digest);
        assert!(
            out.contains("desc-too-short：2 → 0，差 2，过→不过（收紧）"),
            "{out}"
        );
        assert!(!out.contains("（放宽）"), "这一批只收紧：{out}");
        assert!(
            !out.contains("empty-rate-high"),
            "没翻面的规则不打印：{out}"
        );

        let mut wide = Policy::current();
        wide.thresholds.desc_min = 12;
        wide.seal();
        let out = render(&replay(&rows, &wide, 0), rows.len(), &wide.digest);
        assert!(out.contains("差 1，不过→过（放宽）"), "{out}");
        assert!(!out.contains("（收紧）"), "{out}");
    }

    #[test]
    fn replay_keeps_at_most_sample_lines_per_rule() {
        let rows = vec![row(9, 0.1), row(8, 0.1), row(7, 0.1)];
        let mut cand = Policy::current();
        cand.thresholds.desc_min = 5; // 三条全部从命中变不命中
        cand.seal();
        let impacts = replay(&rows, &cand, 1);
        let desc = impacts
            .iter()
            .find(|i| i.rule_id == "desc-too-short")
            .unwrap();
        assert_eq!((desc.before, desc.after), (3, 0));
        assert_eq!(desc.samples.len(), 1, "sample=1 时只留一条样例");
        let empty = impacts
            .iter()
            .find(|i| i.rule_id == "empty-rate-high")
            .unwrap();
        assert!(empty.samples.is_empty(), "没翻面的规则不带样例");
    }

    #[test]
    fn schema_mismatch_is_reported_as_schema_not_as_digest() {
        // 改格式号之后**重签**：内容与指纹自洽，只剩格式这一条不满足。
        // 两个分支都返回 `Err`，只断言 `is_err()` 分辨不出是谁在拦——
        // 把格式检查删掉，指纹检查会替它报错，测试照样绿。
        let mut p = Policy::current();
        p.schema = "assay-policy/v9".into();
        p.seal();
        let err = p.validate().unwrap_err().to_string();
        assert!(err.contains("格式"), "{err}");
        assert!(!err.contains("指纹"), "格式错了不该报指纹：{err}");
    }

    #[test]
    fn a_swapped_rule_id_is_reported_as_missing_not_as_a_count() {
        // 条数相同、id 换掉一个：条数检查过得去，必须由集合检查拦住，
        // 而且说的是「缺哪条」，不是「几条对几条」。
        let mut p = Policy::current();
        let last = p.checks.pop().expect("登记表非空");
        p.checks.push(PolicyCheck {
            id: "not-in-registry".into(),
            ..last
        });
        p.seal();
        let err = p.validate().unwrap_err().to_string();
        assert!(err.contains("缺规则"), "{err}");
    }

    #[test]
    fn unsigned_policy_skips_only_the_digest_check() {
        // `digest` 为空是「还没签」，不是「签错了」：`policy-dump` 导出的中间态
        // 要能通过格式与规则检查。把这一条当成必填，重签流程就无路可走。
        let mut p = Policy::current();
        p.digest.clear();
        p.validate().unwrap();
    }

    #[test]
    fn every_threshold_field_is_folded_into_the_digest() {
        // 少拌一个字段，改它就不会让指纹变，重放会拿着两份不同的政策报同一个身份。
        let base = Policy::current().digest.clone();
        let mut empty = Policy::current();
        empty.thresholds.empty_rate_high += 0.01;
        let mut warn = Policy::current();
        warn.thresholds.lag_warn_days += 1;
        let mut long = Policy::current();
        long.thresholds.lag_long_days += 1;
        for (name, mut p) in [
            ("empty_rate_high", empty),
            ("lag_warn_days", warn),
            ("lag_long_days", long),
        ] {
            p.seal();
            assert_ne!(base, p.digest, "{name} 改了却没进指纹");
        }
    }

    #[test]
    fn rule_weight_and_title_are_folded_into_the_digest() {
        let base = Policy::current().digest.clone();
        let mut heavy = Policy::current();
        heavy.checks[0].weight += 0.5;
        heavy.seal();
        assert_ne!(base, heavy.digest, "权重改了却没进指纹");
        let mut renamed = Policy::current();
        renamed.checks[0].title.push_str("（改）");
        renamed.seal();
        assert_ne!(base, renamed.digest, "标题改了却没进指纹");
    }

    #[test]
    fn render_accepts_a_short_digest_without_panicking() {
        // 正常指纹是 16 位，但 `render` 不该假设调用方一定给够长。
        let p = Policy::current();
        let rows = vec![row(9, 0.1)];
        let out = render(&replay(&rows, &p, 0), rows.len(), "abc");
        assert!(out.contains("abc"), "{out}");
    }
}
