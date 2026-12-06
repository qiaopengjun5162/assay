//! 两份产物的差：同一批数据跑两次，哪些 ID 只在一边、哪条记录的哪个字段变了。
//!
//! 为什么需要它：`drift` 比的是**汇总值**相对基线的波动，它回答不了
//! 「这两份 `items.jsonl` 到底哪一条的哪个字段不一样」。没有这个工具，
//! 重跑对账只能靠人眼翻 JSON——而人不会翻。
//!
//! 边界写在最前面：**diff 只说「变没变」，不说「谁对」**。
//! 一致率 100% 不代表数据对，只代表两次跑出来的东西一样。
//!
//! 退出码：0 = 逐字段一致 / 1 = 有差异 / 2 = 比不了（产物缺失、重复 ID、空产物）。

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::Value;

use crate::audit::read_items;
use crate::model::Dataset;
use crate::{Error, Result};

/// 打印时每个字段最多留几个例子：够定位，又不至于把终端刷满。
const MAX_EXAMPLES: usize = 3;

/// 一个字段在两份产物里的差异。
#[derive(Debug, Clone)]
pub struct FieldDiff {
    pub field: String,
    /// 有多少条记录的这个字段不一样。
    pub changed: usize,
    /// `(id, A 的值, B 的值)`，最多 [`MAX_EXAMPLES`] 个。
    pub examples: Vec<(String, Value, Value)>,
}

/// 两份产物的对照结果。
#[derive(Debug, Clone, Default)]
pub struct Difference {
    pub a_count: usize,
    pub b_count: usize,
    /// 只在 A / 只在 B 的 ID（排序后，便于逐条看）。
    pub only_in_a: Vec<String>,
    pub only_in_b: Vec<String>,
    /// 按「变了的条数」降序，同数按字段名。
    pub field_diffs: Vec<FieldDiff>,
    /// 两边都有的 ID 数（判一致率的分母）。
    pub common: usize,
    /// 共同 ID 里，所有字段都相同的条数。
    pub identical: usize,
    pub a_platform: Option<String>,
    pub b_platform: Option<String>,
}

impl Difference {
    /// 一致率 = 逐字段一致的条数 / 共同条数。
    ///
    /// 没有共同条目时返回 0：那不是「全都一致」，是「没法比」——
    /// 把 0/0 说成 100% 是这份工具最不该犯的错。
    #[must_use]
    pub fn agree_rate(&self) -> f64 {
        if self.common == 0 {
            0.0
        } else {
            self.identical as f64 / self.common as f64
        }
    }

    /// 逐字段一致，且没有只在一边的 ID。
    #[must_use]
    pub fn is_same(&self) -> bool {
        self.only_in_a.is_empty() && self.only_in_b.is_empty() && self.field_diffs.is_empty()
    }

    #[must_use]
    pub fn exit_code(&self) -> i32 {
        if self.is_same() {
            0
        } else {
            1
        }
    }

    /// 人看的文本。故意把「比不了」和「一致」分开写——两者在终端里必须是两句话。
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut s = String::new();
        s.push_str(&format!(
            "A {} 条 / B {} 条；共同 {} 条，逐字段一致 {} 条",
            self.a_count, self.b_count, self.common, self.identical
        ));
        if self.common > 0 {
            s.push_str(&format!("（{:.1}%）", self.agree_rate() * 100.0));
        } else {
            s.push_str("（没有共同 ID，算不出一致率）");
        }
        s.push('\n');

        if let (Some(a), Some(b)) = (&self.a_platform, &self.b_platform) {
            if a != b {
                // 跨源对比是合法的用法（未来会比两个平台），但读者必须知道这一栏。
                s.push_str(&format!(
                    "注意：两份产物来自不同数据源（A「{a}」/ B「{b}」）\n"
                ));
            }
        }
        for (label, ids) in [("只在 A", &self.only_in_a), ("只在 B", &self.only_in_b)] {
            if ids.is_empty() {
                continue;
            }
            s.push_str(&format!("{label} {} 条：{}\n", ids.len(), join_head(ids)));
        }
        if self.field_diffs.is_empty() {
            s.push_str("字段差异：无\n");
        } else {
            s.push_str(&format!("字段差异 {} 个：\n", self.field_diffs.len()));
            for d in &self.field_diffs {
                s.push_str(&format!("  {:20} {} 条", d.field, d.changed));
                if let Some((id, a, b)) = d.examples.first() {
                    s.push_str(&format!("  例：{}  {} → {}", id, short(a), short(b)));
                }
                s.push('\n');
            }
        }
        s.push_str("说明：diff 只回答「变没变」，不回答「谁对」。一致率 100% 不等于数据正确。\n");
        s
    }
}

fn join_head(ids: &[String]) -> String {
    const HEAD: usize = 8;
    let mut s = ids
        .iter()
        .take(HEAD)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    if ids.len() > HEAD {
        s.push_str(&format!(" 等 {} 条", ids.len()));
    }
    s
}

/// 值太长就截断：例子是给人定位的，不是给人读全文的。
fn short(v: &Value) -> String {
    let text = match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    if text.chars().count() <= 40 {
        text
    } else {
        format!("{}…", text.chars().take(40).collect::<String>())
    }
}

/// 按字段累计：变了几条、留几个例子。
struct FieldAcc {
    changed: usize,
    examples: Vec<(String, Value, Value)>,
}

/// 按 ID 建索引。缺 ID 或 ID 重复都直接拒：这两种产物都没法「按 ID 对位」。
fn index<'a>(items: &'a [Dataset], side: &str) -> Result<BTreeMap<String, &'a Dataset>> {
    let mut map: BTreeMap<String, &Dataset> = BTreeMap::new();
    for d in items {
        if d.id.is_empty() {
            return Err(Error::Unusable(format!(
                "{side} 里有条目不写 id：diff 按 id 对位，缺 id 就不知道在比哪一条"
            )));
        }
        if map.insert(d.id.clone(), d).is_some() {
            return Err(Error::Unusable(format!(
                "{side} 里 id {} 出现了不止一次：产物本身有重复行，先把产物修好再比",
                d.id
            )));
        }
    }
    Ok(map)
}

/// 纯比较：给两份条目，算出差异。不碰文件系统，所以可以直接断言。
pub fn compare_items(a: &[Dataset], b: &[Dataset]) -> Result<Difference> {
    let ia = index(a, "A")?;
    let ib = index(b, "B")?;

    let ka: BTreeSet<&String> = ia.keys().collect();
    let kb: BTreeSet<&String> = ib.keys().collect();

    let mut out = Difference {
        a_count: a.len(),
        b_count: b.len(),
        only_in_a: ka.difference(&kb).map(|s| (*s).clone()).collect(),
        only_in_b: kb.difference(&ka).map(|s| (*s).clone()).collect(),
        ..Difference::default()
    };

    // 字段名 → (变了几条, 例子)。用 BTreeMap 让输出顺序稳定：
    // 顺序不稳定的报告没法贴进 PR 里对照。
    let mut acc: BTreeMap<String, FieldAcc> = BTreeMap::new();
    let mut identical = 0usize;

    for id in ka.intersection(&kb) {
        let va = serde_json::to_value(ia[*id])?;
        let vb = serde_json::to_value(ib[*id])?;
        let (Value::Object(ma), Value::Object(mb)) = (va, vb) else {
            return Err(Error::Other("条目不是 JSON 对象，比不了字段".into()));
        };
        let mut differs = false;
        let mut keys: BTreeSet<&String> = ma.keys().collect();
        keys.extend(mb.keys());
        for k in keys {
            let left = ma.get(k).cloned().unwrap_or(Value::Null);
            let right = mb.get(k).cloned().unwrap_or(Value::Null);
            if left == right {
                continue;
            }
            differs = true;
            let slot = acc.entry(k.clone()).or_insert(FieldAcc {
                changed: 0,
                examples: Vec::new(),
            });
            slot.changed += 1;
            if slot.examples.len() < MAX_EXAMPLES {
                slot.examples.push(((*id).clone(), left, right));
            }
        }
        if !differs {
            identical += 1;
        }
    }

    out.common = ka.intersection(&kb).count();
    out.identical = identical;
    let mut diffs: Vec<FieldDiff> = acc
        .into_iter()
        .map(|(field, a)| FieldDiff {
            field,
            changed: a.changed,
            examples: a.examples,
        })
        .collect();
    diffs.sort_by(|x, y| {
        y.changed
            .cmp(&x.changed)
            .then_with(|| x.field.cmp(&y.field))
    });
    out.field_diffs = diffs;
    Ok(out)
}

/// 读一个产物目录的 `items.jsonl`。
///
/// 缺文件、空文件都拒：两份空产物比出「100% 一致」是这份工具能给出的最假结论
/// ——和「门禁在零集合上通过」是同一种谎。
fn load(dir: &str, side: &str) -> Result<Vec<Dataset>> {
    let path = Path::new(dir).join("items.jsonl");
    if !path.is_file() {
        return Err(Error::Unusable(format!(
            "{side}（{dir}）里没有 items.jsonl：diff 比的是逐条体检结果。\
             网页产物 web/data.json 是另一层东西，别拿来比"
        )));
    }
    let items = read_items(&path.to_string_lossy())?;
    if items.is_empty() {
        return Err(Error::Unusable(format!(
            "{side}（{dir}）的 items.jsonl 是空的：两份空产物比出「一致」等于什么都没验"
        )));
    }
    Ok(items)
}

fn platform_of(dir: &str) -> Option<String> {
    let text = std::fs::read_to_string(Path::new(dir).join("run.json")).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    v.get("platform")?.as_str().map(str::to_string)
}

/// 比两个产物目录。
pub fn compare_dirs(a: &str, b: &str) -> Result<Difference> {
    let ia = load(a, "A")?;
    let ib = load(b, "B")?;
    let mut out = compare_items(&ia, &ib)?;
    out.a_platform = platform_of(a);
    out.b_platform = platform_of(b);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ds(id: &str, rows: usize) -> Dataset {
        Dataset {
            id: id.to_string(),
            name: format!("数据集{id}"),
            sample_rows: rows,
            empty_rate: 0.5,
            ..Default::default()
        }
    }

    // ---- 判定：一致 / 差异 / 比不了，必须三态分明 ----

    #[test]
    fn identical_batches_are_reported_as_identical_not_as_healthy() {
        let a = vec![ds("a", 3), ds("b", 4)];
        let d = compare_items(&a, &a).unwrap();
        assert!(d.is_same());
        assert_eq!(d.exit_code(), 0);
        assert_eq!(d.common, 2);
        assert_eq!(d.identical, 2);
        assert!((d.agree_rate() - 1.0).abs() < 1e-9);
        // 一致不等于「对」：这句话必须出现在文本里，否则会被当成体检结论引用。
        assert!(d.to_text().contains("不回答「谁对」"));
    }

    #[test]
    fn a_changed_field_is_named_with_both_values() {
        let a = vec![ds("a", 3), ds("b", 4)];
        let b = vec![ds("a", 3), ds("b", 9)];
        let d = compare_items(&a, &b).unwrap();
        assert!(!d.is_same());
        assert_eq!(d.exit_code(), 1);
        assert_eq!(d.identical, 1, "只有一条变了");
        assert!((d.agree_rate() - 0.5).abs() < 1e-9);
        assert_eq!(d.field_diffs.len(), 1, "只该报出真正变了的那个字段");
        let f = &d.field_diffs[0];
        assert_eq!(f.field, "sampleRows", "字段名用产物里的写法（camelCase）");
        assert_eq!(f.changed, 1);
        assert_eq!(f.examples[0].0, "b");
        assert_eq!(f.examples[0].1, serde_json::json!(4));
        assert_eq!(f.examples[0].2, serde_json::json!(9));
    }

    #[test]
    fn ids_that_exist_on_one_side_only_are_listed_not_counted_as_differences() {
        let a = vec![ds("a", 1), ds("b", 1)];
        let b = vec![ds("b", 1), ds("c", 1)];
        let d = compare_items(&a, &b).unwrap();
        assert_eq!(d.only_in_a, vec!["a".to_string()]);
        assert_eq!(d.only_in_b, vec!["c".to_string()]);
        assert_eq!(d.common, 1);
        assert_eq!(d.identical, 1, "b 两边一致，不该算进字段差异");
        assert!(d.field_diffs.is_empty());
        assert!(!d.is_same(), "有条目只在一侧，就不算一致");
        let text = d.to_text();
        assert!(text.contains("只在 A 1 条：a"), "{text}");
        assert!(text.contains("只在 B 1 条：c"), "{text}");
    }

    #[test]
    fn nothing_in_common_has_no_agreement_rate() {
        let d = compare_items(&[ds("a", 1)], &[ds("b", 1)]).unwrap();
        assert_eq!(d.common, 0);
        assert_eq!(d.agree_rate(), 0.0, "0/0 不许报成 100%");
        assert!(d.to_text().contains("算不出一致率"));
        assert_eq!(d.exit_code(), 1);
    }

    // ---- 报告正文：印出来的每一个数都要有用例 ----
    //
    // 这一组测试是变异门禁逼出来的：diff.rs 当初只在白名单里登记了，报告正文却几乎
    // 没断言——把 `a_count` 删了、把「等 N 条」的边界挪一位、把例子的截断阈值改成
    // `>`，测试全绿。而这几处静默出错的表现正好是最坏的那种：报告看起来正常。

    /// A / B 条数和一致率都要印出来：它们是读者判断「差得多不多」的唯一依据。
    #[test]
    fn the_text_reports_both_counts_and_the_agreement_rate() {
        let a = vec![ds("a", 1), ds("b", 1), ds("c", 1)];
        let b = vec![ds("a", 1), ds("b", 2)];
        let d = compare_items(&a, &b).unwrap();
        assert_eq!((d.a_count, d.b_count), (3, 2), "两边的条数都要数全");
        assert_eq!((d.common, d.identical), (2, 1));
        let text = d.to_text();
        assert!(text.contains("A 3 条 / B 2 条"), "{text}");
        assert!(text.contains("共同 2 条，逐字段一致 1 条"), "{text}");
        assert!(text.contains("（50.0%）"), "有共同 ID 就要印一致率：{text}");
    }

    /// 只在一边的 ID 列表印到第 8 条就停，并说清一共多少条。
    ///
    /// 边界差一位：正好 8 条时会多印一句「等 8 条」，把已经全印出来的又数了一遍；
    /// 而 9 条时会一条都不提示，读者以为列表是完整的。
    #[test]
    fn the_one_sided_list_stops_at_eight_and_says_how_many_there_are() {
        let ten: Vec<Dataset> = (0..10).map(|i| ds(&format!("d{i}"), 1)).collect();
        let d = compare_items(&ten, &[ds("d0", 1)]).unwrap();
        assert_eq!(d.only_in_a.len(), 9);
        assert!(
            d.to_text()
                .contains("只在 A 9 条：d1, d2, d3, d4, d5, d6, d7, d8 等 9 条"),
            "{}",
            d.to_text()
        );

        let nine: Vec<Dataset> = (0..9).map(|i| ds(&format!("d{i}"), 1)).collect();
        let d8 = compare_items(&nine, &[ds("d0", 1)]).unwrap();
        assert_eq!(d8.only_in_a.len(), 8);
        assert!(
            d8.to_text()
                .contains("只在 A 8 条：d1, d2, d3, d4, d5, d6, d7, d8\n"),
            "8 条要全印且不加「等」：{}",
            d8.to_text()
        );
    }

    /// 例子里超过 40 字的值才截断：例子是给人定位的，截早截晚都会让人以为值变了。
    #[test]
    fn only_over_long_example_values_are_truncated() {
        // 每行只印第一个例子，所以一个字段一个字段地比，别把两个阈值塞进同一份产物。
        let print = |left: String, right: String| {
            let mut a = vec![ds("a", 1)];
            a[0].name = left;
            let mut b = vec![ds("a", 1)];
            b[0].name = right;
            compare_items(&a, &b).unwrap().to_text()
        };
        let exact = print("z".repeat(40), "y".repeat(40));
        assert!(
            exact.contains(&format!("{} → {}", "z".repeat(40), "y".repeat(40))),
            "40 字要原样印：{exact}"
        );
        let over = print("x".repeat(41), "w".repeat(41));
        assert!(
            over.contains(&format!("{}…", "x".repeat(40))),
            "41 字要截成 40 字加省略号：{over}"
        );
    }

    /// 每个字段最多留 3 个例子，但「变了几条」要数全——例子是抽样，计数是结论。
    #[test]
    fn examples_are_capped_at_three_but_the_count_is_not() {
        let a: Vec<Dataset> = (0..5).map(|i| ds(&format!("d{i}"), 1)).collect();
        let b: Vec<Dataset> = (0..5).map(|i| ds(&format!("d{i}"), 2)).collect();
        let d = compare_items(&a, &b).unwrap();
        assert_eq!(d.field_diffs.len(), 1, "只有 sampleRows 变了");
        let f = &d.field_diffs[0];
        assert_eq!(f.changed, 5, "变了的条数要数全");
        assert_eq!(
            f.examples.len(),
            MAX_EXAMPLES,
            "例子只留前 {MAX_EXAMPLES} 个"
        );
    }

    // ---- 比不了的情形：每一种都要点名，不许静默给 0 条差异 ----

    #[test]
    fn a_missing_items_file_is_refused_with_the_reason() {
        let dir = crate::testtmp::TmpDir::new("diff-missing");
        let err = compare_dirs(&dir.to_string_lossy(), &dir.to_string_lossy()).unwrap_err();
        assert!(matches!(err, Error::Unusable(_)), "{err}");
        assert!(err.to_string().contains("没有 items.jsonl"), "{err}");
    }

    #[test]
    fn an_empty_items_file_is_refused_instead_of_reporting_full_agreement() {
        let a = crate::testtmp::TmpDir::new("diff-empty-a");
        let b = crate::testtmp::TmpDir::new("diff-empty-b");
        for d in [&a, &b] {
            std::fs::write(d.join("items.jsonl"), "").unwrap();
        }
        let err = compare_dirs(&a.to_string_lossy(), &b.to_string_lossy()).unwrap_err();
        assert!(matches!(err, Error::Unusable(_)), "{err}");
        assert!(err.to_string().contains("空的"), "{err}");
    }

    #[test]
    fn an_item_without_an_id_cannot_be_matched() {
        let err = compare_items(&[Dataset::default()], &[ds("a", 1)]).unwrap_err();
        assert!(err.to_string().contains("不写 id"), "{err}");
    }

    #[test]
    fn a_duplicated_id_is_named_instead_of_being_silently_folded() {
        let err = compare_items(&[ds("a", 1), ds("a", 2)], &[ds("a", 1)]).unwrap_err();
        assert!(matches!(err, Error::Unusable(_)), "{err}");
        assert!(err.to_string().contains("id a 出现了不止一次"), "{err}");
    }

    // ---- 文本层：印出来的每个数都要有断言，否则「删掉这个计数」不会被发现 ----

    #[test]
    fn the_text_names_both_sides_counts_and_the_rate() {
        let a = vec![ds("a", 3), ds("b", 4)];
        let b = vec![ds("a", 3), ds("b", 9)];
        let text = compare_items(&a, &b).unwrap().to_text();
        // 两侧条数：`a_count` / `b_count` 被删掉（退化成默认 0）时这两句会变。
        assert!(text.contains("A 2 条 / B 2 条"), "{text}");
        assert!(text.contains("共同 2 条，逐字段一致 1 条"), "{text}");
        // 有共同条目才印百分比；印不出来的一侧必须说「算不出来」。
        assert!(text.contains("（50.0%）"), "{text}");
    }

    #[test]
    fn only_three_examples_are_kept_per_field() {
        // 4 条同字段都变了：`changed` 记 4，例子只留 3 个。
        let a: Vec<Dataset> = (0..4).map(|i| ds(&format!("a{i}"), 1)).collect();
        let b: Vec<Dataset> = (0..4).map(|i| ds(&format!("a{i}"), 2)).collect();
        let d = compare_items(&a, &b).unwrap();
        let f = &d.field_diffs[0];
        assert_eq!(f.field, "sampleRows");
        assert_eq!(f.changed, 4);
        assert_eq!(f.examples.len(), 3, "例子最多 3 个，多留一个就是刷屏");
    }

    // ---- 两个渲染辅助函数：边界在 8 条 / 40 字上，正好是「差一」最爱出错的位置 ----

    #[test]
    fn a_long_id_list_is_cut_to_eight_with_a_total_count() {
        // 恰好 8 条：不该出现「等 8 条」——那是把总数又说了一遍。
        let eight: Vec<String> = (0..8).map(|i| format!("id{i}")).collect();
        let text = join_head(&eight);
        assert!(!text.contains("等"), "8 条不该加后缀：{text}");
        assert_eq!(text.split(", ").count(), 8, "{text}");

        // 9 条：前 8 条 + 「等 9 条」，第 9 条不展开。
        let nine: Vec<String> = (0..9).map(|i| format!("id{i}")).collect();
        let text = join_head(&nine);
        assert!(text.ends_with("等 9 条"), "{text}");
        assert!(text.contains("id7"), "{text}");
        assert!(!text.contains("id8"), "第 9 条不进列表：{text}");
    }

    #[test]
    fn values_are_cut_at_forty_chars_and_shorter_ones_are_kept_whole() {
        let keep = "x".repeat(40);
        assert_eq!(
            short(&Value::String(keep.clone())),
            keep,
            "40 字不该截断：恰好等于上限时保留原文"
        );
        let cut = short(&Value::String("y".repeat(41)));
        assert_eq!(cut.chars().count(), 41, "40 字 + 省略号：{cut}");
        assert!(cut.ends_with('…'), "{cut}");
        // 非字符串值走 `to_string()`，同样受这条规则约束。
        assert_eq!(short(&Value::Number(42.into())), "42");
    }

    // ---- 产物目录：连 run.json 的源一起读出来 ----

    #[test]
    fn two_dirs_from_different_sources_say_so_in_the_text() {
        let a = crate::testtmp::TmpDir::new("diff-src-a");
        let b = crate::testtmp::TmpDir::new("diff-src-b");
        for (d, platform) in [(&a, "浙江省公共数据开放平台"), (&b, "杭州")] {
            std::fs::write(d.join("items.jsonl"), "{\"id\":\"a\"}\n").unwrap();
            std::fs::write(
                d.join("run.json"),
                serde_json::json!({"platform": platform}).to_string(),
            )
            .unwrap();
        }
        let d = compare_dirs(&a.to_string_lossy(), &b.to_string_lossy()).unwrap();
        assert_eq!(d.a_platform.as_deref(), Some("浙江省公共数据开放平台"));
        assert_eq!(d.b_platform.as_deref(), Some("杭州"));
        assert!(d.to_text().contains("来自不同数据源"), "{}", d.to_text());
    }
}
