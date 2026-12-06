//! AI 解读评测台：拿已有文本，用生产的同一把尺子重判。
//!
//! 定位见 `docs/AI_EVAL_PROPOSAL.md`：不是让 AI 算结果再对比，而是拿 AI 当被测对象，
//! 用 `explain` / `guard` 那把尺子量它。本模块是**纯函数层**——不读文件、不调模型、
//! 不触网、不碰冻结产物；IO 留给 CLI。
//!
//! 判定顺序与生产 `explain::run_one_with` 严格一致：空 → 截断 → 数字护栏。
//! 顺序写反会把「截断且越界」算成不同类别，失败分布就对不上线上。
//! 阈值不在这里定义：`is_complete` 与 `check` 用的是 `explain` 的公开常量。
//!
//! 另含「规则集变更影响面」（T098）：同一批事实分别过旧、新两个规则集，报出
//! 命中集合变了的数据集。它只比**规则集成员**，不比阈值——阈值改动要拿两次跑批的
//! 产物跑 `diff`，别把这里的「零变化」读成「改阈值安全」。

use crate::checks::{fires_core, Facts, PureFacts, RuleSet, ALL};
use crate::explain::{is_complete, MAX_EXPLANATION_NUMBERS};
use crate::guard::{check, extract, facts_text};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};

/// id → 该数据集解释层能看到的事实字典。由 CLI 从 items + catalog 构建。
pub type FactsMap = HashMap<String, Vec<(&'static str, String)>>;

/// 一条待评测的解读：从 `explanations.json` 的 item 映射而来。
#[derive(Debug, Clone)]
pub struct EvalInput {
    pub id: String,
    pub name: String,
    pub text: String,
    /// 生产时记录的 status：`pass` / `rejected` / `error`。
    pub status: String,
}

/// 重判结论。六类，与生产可能落到的结果一一对应。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    Empty,
    Truncated,
    IllegalNumber(Vec<String>),
    TooManyNumbers(usize),
    /// id 在 facts 里查不到：换了一批数据，或解释来自别处。严格报错，不静默跳过。
    MissingFacts,
}

impl Verdict {
    /// 稳定的英文类别名，作 JSON 字段与统计 key，不随文案改动而变。
    pub fn reason(&self) -> &'static str {
        match self {
            Verdict::Pass => "pass",
            Verdict::Empty => "empty",
            Verdict::Truncated => "truncated",
            Verdict::IllegalNumber(_) => "illegal_number",
            Verdict::TooManyNumbers(_) => "too_many_numbers",
            Verdict::MissingFacts => "missing_facts",
        }
    }

    /// 明细：越界数字 / 实际引用数 / 缺 facts 无明细。供人回看，不参与判定。
    pub fn detail(&self) -> Vec<String> {
        match self {
            Verdict::IllegalNumber(v) => v.clone(),
            Verdict::TooManyNumbers(n) => vec![n.to_string()],
            _ => Vec::new(),
        }
    }

    pub fn is_pass(&self) -> bool {
        matches!(self, Verdict::Pass)
    }
}

/// 单条判定。判定权完全在 `is_complete` 与 `check`，这里只把结果分型。
///
/// 越界与超量的区分只用 `guard::extract` 做**原因解释**——`check` 已经给出了
/// 合格与否，抽取只是把 bad 列表翻译成人能看懂的类别，不构成第二套判定。
pub fn judge(text: &str, facts: &[(&'static str, String)]) -> Verdict {
    if text.trim().is_empty() {
        return Verdict::Empty;
    }
    if !is_complete(text) {
        return Verdict::Truncated;
    }
    let (ok, _bad) = check(text, facts, MAX_EXPLANATION_NUMBERS);
    if ok {
        return Verdict::Pass;
    }
    let allowed = extract(&facts_text(facts));
    let used = extract(text);
    let out: Vec<String> = used.difference(&allowed).cloned().collect();
    if !out.is_empty() {
        Verdict::IllegalNumber(out)
    } else {
        Verdict::TooManyNumbers(used.len())
    }
}

/// 一条评测结果。serde 直接序列化，CLI 的 `--json` 输出稳定。
#[derive(Debug, Clone, Serialize)]
pub struct EvalRow {
    pub id: String,
    pub name: String,
    /// 生产记录的 status。
    pub recorded: String,
    /// 重判类别名（见 `Verdict::reason`）。
    pub verdict: String,
    /// 越界数字或实际引用数。
    pub detail: Vec<String>,
    /// 重判结论是否与生产记录一致。
    pub agrees: bool,
}

/// 一批评测的汇总。
#[derive(Debug, Clone, Serialize)]
pub struct EvalReport {
    pub total: usize,
    /// 重判为 pass 的条数。
    pub pass: usize,
    /// 重判为不合格（截断 / 越界 / 超量）的条数。
    pub rejected: usize,
    /// 重判为空输出的条数（对应生产的传输失败）。
    pub error: usize,
    /// 缺 facts 的条数。
    pub missing_facts: usize,
    /// 各类别计数，key 见 `Verdict::reason`。
    pub by_reason: BTreeMap<String, usize>,
    /// 重判与生产记录一致的条数。
    pub agrees: usize,
    pub rows: Vec<EvalRow>,
}

/// 重判与生产 status 是否一致。
///
/// - `pass` 必须重判 Pass；
/// - `rejected` 必须重判为不合格且有文本（空文本归 `error`）；
/// - `error` 必须重判 Empty（传输失败时生产没留下可展示文本）。
fn agrees_with_recorded(recorded: &str, verdict: &Verdict) -> bool {
    match recorded {
        "pass" => verdict.is_pass(),
        "rejected" => {
            !verdict.is_pass() && !matches!(verdict, Verdict::Empty | Verdict::MissingFacts)
        }
        "error" => matches!(verdict, Verdict::Empty),
        // 未知 status 不算一致，避免把上游变化悄悄吞掉。
        _ => false,
    }
}

/// 批量评测。纯函数：只读 inputs 与 facts，不产生副作用。
pub fn evaluate(inputs: &[EvalInput], facts: &FactsMap) -> EvalReport {
    let mut by_reason: BTreeMap<String, usize> = BTreeMap::new();
    let mut pass = 0;
    let mut rejected = 0;
    let mut error = 0;
    let mut missing_facts = 0;
    let mut agrees = 0;
    let mut rows = Vec::with_capacity(inputs.len());

    for input in inputs {
        let verdict = match facts.get(&input.id) {
            Some(f) => judge(&input.text, f),
            None => Verdict::MissingFacts,
        };
        *by_reason.entry(verdict.reason().to_string()).or_insert(0) += 1;
        if verdict.is_pass() {
            pass += 1;
        } else if matches!(verdict, Verdict::MissingFacts) {
            missing_facts += 1;
        } else if matches!(verdict, Verdict::Empty) {
            error += 1;
        } else {
            rejected += 1;
        }
        let row_agrees = agrees_with_recorded(&input.status, &verdict);
        if row_agrees {
            agrees += 1;
        }
        rows.push(EvalRow {
            id: input.id.clone(),
            name: input.name.clone(),
            recorded: input.status.clone(),
            verdict: verdict.reason().to_string(),
            detail: verdict.detail(),
            agrees: row_agrees,
        });
    }

    EvalReport {
        total: inputs.len(),
        pass,
        rejected,
        error,
        missing_facts,
        by_reason,
        agrees,
        rows,
    }
}

/// 一个规则集相对另一个的命中数变化。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RuleDelta {
    pub id: String,
    /// 旧规则集里这条规则命中多少条。
    pub old: usize,
    /// 新规则集里这条规则命中多少条。
    pub new: usize,
    /// `new - old`，正数表示新规则集多命中。
    pub delta: i64,
}

/// 一条结论发生变化的数据集：多了哪些规则、少了哪些规则。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RuleImpactRow {
    pub id: String,
    pub name: String,
    /// 新规则集里命中、旧规则集里不命中（含「旧集根本没有这条规则」）。
    pub added: Vec<String>,
    /// 旧规则集里命中、新规则集里不命中（含「新集去掉了这条规则」）。
    pub removed: Vec<String>,
}

/// 规则集变更的影响面。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RuleImpact {
    pub total: usize,
    /// 命中集合发生变化的数据集条数。
    pub changed: usize,
    pub unchanged: usize,
    /// 所有条目新增 / 减少的「数据集 × 规则」命中总数。
    pub added_hits: usize,
    pub removed_hits: usize,
    /// 登记表里的每一条规则都出现，顺序与 `ALL` 一致；不涉及的规则两列为 0。
    pub by_rule: Vec<RuleDelta>,
    /// 只列发生变化的条目；没变的不进清单。
    pub rows: Vec<RuleImpactRow>,
}

/// 同一批事实分别过旧、新两个规则集，谁命中的规则变了。
///
/// 输入是 `Facts` 而不是 `Dataset`：逾期类规则依赖目录快照里的更新时间。
/// 只传 `Dataset` 会把「没有目录、算不了」悄悄当成 false——两边都不命中，
/// 报告看起来像「没有变化」，其实是没有比较。调用方拿不到目录时间时必须显式
/// 用 `Facts::of`，让这个前提留在类型上。
///
/// 空输入返回 `total = 0`：调用方要能区分「没有可比的数据」和「比过了，没变化」。
pub fn compare_rulesets<'a, I>(items: I, old: RuleSet, new: RuleSet) -> RuleImpact
where
    I: IntoIterator<Item = Facts<'a>>,
{
    let mut old_counts = vec![0usize; ALL.len()];
    let mut new_counts = vec![0usize; ALL.len()];
    let mut rows = Vec::new();
    let mut total = 0usize;
    let mut added_hits = 0usize;
    let mut removed_hits = 0usize;

    for f in items {
        total += 1;
        let pf = PureFacts::from_facts(&f);
        let mut added = Vec::new();
        let mut removed = Vec::new();
        for (i, c) in ALL.iter().enumerate() {
            if !fires_core(c.kind, &pf) {
                continue;
            }
            let in_old = old.contains(c);
            let in_new = new.contains(c);
            if in_old {
                old_counts[i] += 1;
            }
            if in_new {
                new_counts[i] += 1;
            }
            match (in_old, in_new) {
                (true, false) => removed.push(c.id.to_string()),
                (false, true) => added.push(c.id.to_string()),
                _ => {}
            }
        }
        if !added.is_empty() || !removed.is_empty() {
            added_hits += added.len();
            removed_hits += removed.len();
            rows.push(RuleImpactRow {
                id: f.d.id.clone(),
                name: f.d.name.clone(),
                added,
                removed,
            });
        }
    }

    let by_rule = ALL
        .iter()
        .enumerate()
        .map(|(i, c)| RuleDelta {
            id: c.id.to_string(),
            old: old_counts[i],
            new: new_counts[i],
            delta: new_counts[i] as i64 - old_counts[i] as i64,
        })
        .collect();

    RuleImpact {
        total,
        changed: rows.len(),
        unchanged: total - rows.len(),
        added_hits,
        removed_hits,
        by_rule,
        rows,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks;
    use crate::model::Dataset;

    fn facts() -> Vec<(&'static str, String)> {
        vec![
            ("样例空值率", "66.67%".into()),
            ("声明列数", "4".into()),
            ("实际样例列数", "3".into()),
            ("样例行数", "5".into()),
            ("数据集", "示例数据".into()),
        ]
    }

    fn input(status: &str, text: &str) -> EvalInput {
        EvalInput {
            id: "d1".into(),
            name: "示例".into(),
            text: text.into(),
            status: status.into(),
        }
    }

    fn map() -> FactsMap {
        let mut m = FactsMap::new();
        m.insert("d1".into(), facts());
        m
    }

    const GOOD: &str = "这份数据的字段说明不够完整，建议补齐后再对外发布，避免使用者误判。";

    #[test]
    fn judge_passes_clean_text() {
        assert_eq!(judge(GOOD, &facts()), Verdict::Pass);
    }

    #[test]
    fn judge_detects_empty_and_truncated() {
        assert_eq!(judge("", &facts()), Verdict::Empty);
        assert_eq!(judge("   ", &facts()), Verdict::Empty);
        // 标点结尾但不足 15 字 → 截断。
        assert_eq!(judge("太短。", &facts()), Verdict::Truncated);
    }

    #[test]
    fn judge_detects_illegal_number() {
        let bad = "这份数据有42处字段对不上，建议核对声明与实际样例，避免误用。";
        let verdict = judge(bad, &facts());
        match &verdict {
            Verdict::IllegalNumber(v) => assert_eq!(v, &vec!["42".to_string()]),
            other => panic!("应为越界数字，实际 {other:?}"),
        }
        // detail 要把越界数字带出来给人回看。少了这句断言，删掉 detail 的
        // IllegalNumber 分支测试照样绿——变异门禁实测抓到过这个漏洞。
        assert_eq!(verdict.detail(), vec!["42".to_string()]);
    }

    /// detail 是所有类别共用的输出面。逐类钉住返回值，空类别必须真的是空 vec——
    /// 把整个函数替换成 `vec![]` 或 `vec!["xyzzy"]` 都必须有测试会红。
    #[test]
    fn verdict_detail_is_exact_for_every_category() {
        assert!(Verdict::Pass.detail().is_empty());
        assert!(Verdict::Empty.detail().is_empty());
        assert!(Verdict::Truncated.detail().is_empty());
        assert!(Verdict::MissingFacts.detail().is_empty());
        assert_eq!(
            Verdict::IllegalNumber(vec!["42".into()]).detail(),
            vec!["42"]
        );
        assert_eq!(Verdict::TooManyNumbers(4).detail(), vec!["4"]);
    }

    #[test]
    fn judge_detects_too_many_numbers() {
        // 四个不同的数字都在事实里，但超过 3 个上限。extract 是集合，重复数字不算。
        let text = "声明4列实际3列，样例5行，空值率66.67%，建议核对后再用。";
        let verdict = judge(text, &facts());
        match &verdict {
            Verdict::TooManyNumbers(n) => assert_eq!(*n, 4),
            other => panic!("应为引用超量，实际 {other:?}"),
        }
        // detail 要把实际引用数带出来给人回看。少了这句断言，删掉 detail 的
        // TooManyNumbers 分支测试照样绿——变异门禁实测抓到过这个漏洞。
        assert_eq!(verdict.detail(), vec!["4".to_string()]);
    }

    /// 判定顺序：截断优先于护栏。「42 处……」既短又越界，必须判 Truncated，
    /// 否则失败分布与生产不一致（生产先 is_complete 再 check）。
    #[test]
    fn judge_checks_truncation_before_guard() {
        let text = "有42处。";
        assert_eq!(judge(text, &facts()), Verdict::Truncated);
    }

    #[test]
    fn evaluate_counts_by_reason_and_agreement() {
        let bad = "这份数据有42处字段对不上，建议核对声明与实际样例，避免误用。";
        let inputs = vec![
            input("pass", GOOD),
            input("rejected", bad),
            input("error", ""),
        ];
        let r = evaluate(&inputs, &map());
        assert_eq!(r.total, 3);
        assert_eq!(r.pass, 1);
        assert_eq!(r.rejected, 1);
        assert_eq!(r.error, 1, "空输出单列 error 档，不算 rejected");
        assert_eq!(r.missing_facts, 0);
        assert_eq!(r.agrees, 3);
        assert_eq!(r.by_reason["pass"], 1);
        assert_eq!(r.by_reason["illegal_number"], 1);
        assert_eq!(r.by_reason["empty"], 1);
    }

    #[test]
    fn evaluate_flags_missing_facts_and_disagreement() {
        let mut inputs = vec![input("pass", GOOD)];
        inputs[0].id = "not-in-map".into();
        let r = evaluate(&inputs, &map());
        assert_eq!(r.missing_facts, 1);
        assert_eq!(r.agrees, 0, "pass 却查不到 facts，必须判为不一致");
        assert_eq!(r.rows[0].verdict, "missing_facts");
    }

    #[test]
    fn evaluate_detects_recorded_pass_that_now_fails() {
        let bad = "这份数据有42处字段对不上，建议核对声明与实际样例，避免误用。";
        let r = evaluate(&[input("pass", bad)], &map());
        assert_eq!(r.agrees, 0);
        assert!(r.rows[0].verdict == "illegal_number");
    }

    /// recorded=rejected 但文本是空的，必须判为不一致。
    /// 生产里 rejected 一定留有被拒文本、空输出是 error——两者混淆会让
    /// `&&` 改 `||` 后测试照样绿（变异门禁实测抓到过）。
    #[test]
    fn evaluate_rejects_empty_text_recorded_as_rejected() {
        let r = evaluate(&[input("rejected", "")], &map());
        assert_eq!(r.rows[0].verdict, "empty");
        assert!(!r.rows[0].agrees, "rejected 记录配空输出是矛盾，必须不一致");
        assert_eq!(r.agrees, 0);
    }

    /// 同理，rejected 记录配缺 facts 也不能算一致。
    #[test]
    fn evaluate_rejects_missing_facts_recorded_as_rejected() {
        let mut inputs = vec![input("rejected", GOOD)];
        inputs[0].id = "not-in-map".into();
        let r = evaluate(&inputs, &map());
        assert!(!r.rows[0].agrees);
    }

    // ---- 规则集变更影响面（T098） ----

    fn ds(id: &str) -> Dataset {
        Dataset {
            id: id.into(),
            declared_cols: 3,
            sample_cols: 3,
            has_preview: 1,
            sample_rows: 5,
            desc_len: 40,
            ..Default::default()
        }
    }

    fn impact(items: &[Dataset], old: RuleSet, new: RuleSet) -> RuleImpact {
        compare_rulesets(items.iter().map(Facts::of), old, new)
    }

    fn deltas(r: &RuleImpact) -> std::collections::HashMap<&str, i64> {
        r.by_rule.iter().map(|d| (d.id.as_str(), d.delta)).collect()
    }

    #[test]
    fn identical_rulesets_report_no_change() {
        let items = vec![ds("a"), ds("b")];
        let r = impact(&items, RuleSet::Default, RuleSet::Default);
        assert_eq!((r.total, r.changed, r.unchanged), (2, 0, 2));
        assert!(r.rows.is_empty());
        assert!(r.by_rule.iter().all(|d| d.old == d.new && d.delta == 0));
    }

    /// hard-facts 不含「说明过短 / 停更 / 空值率」，换到 default 后这三条各多命中一条；
    /// 两边都含的 schema-count 不算变化——它命中与否不随规则集变。
    #[test]
    fn hard_facts_to_default_names_every_newly_fired_rule() {
        let mut short = ds("short");
        short.desc_len = 5;
        let mut stopped = ds("stopped");
        stopped.update_cycle = Some(serde_json::json!("-1"));
        let mut empty = ds("empty-rate");
        empty.empty_rate = 0.5;
        let mut mismatch = ds("mismatch");
        mismatch.sample_cols = 2;
        let r = impact(
            &[short, stopped, empty, mismatch],
            RuleSet::HardFacts,
            RuleSet::Default,
        );

        assert_eq!(r.total, 4);
        assert_eq!(r.changed, 3, "只有 desc / stopped / empty-rate 变了");
        assert_eq!(r.unchanged, 1);
        assert_eq!(r.added_hits, 3);
        assert_eq!(r.removed_hits, 0);
        let by_id = deltas(&r);
        assert_eq!(by_id["desc-too-short"], 1);
        assert_eq!(by_id["stopped-update"], 1);
        assert_eq!(by_id["empty-rate-high"], 1);
        assert_eq!(by_id["schema-count"], 0, "两边都含的规则不算变化");
        assert!(r.rows.iter().all(|row| row.removed.is_empty()));
        assert!(
            r.rows
                .iter()
                .any(|row| row.id == "short" && row.name.is_empty()),
            "受影响条目要带 id，不是只给一个总数"
        );
    }

    #[test]
    fn default_to_completeness_removes_rules_that_no_longer_apply() {
        let mut mismatch = ds("mismatch");
        mismatch.sample_cols = 2;
        let mut stopped = ds("stopped");
        stopped.update_cycle = Some(serde_json::json!("-1"));
        let mut hidden = ds("no-preview");
        hidden.has_preview = 0;
        hidden.sample_rows = 0;
        let r = impact(
            &[mismatch, stopped, hidden],
            RuleSet::Default,
            RuleSet::Completeness,
        );

        assert_eq!(r.changed, 3);
        assert_eq!(r.removed_hits, 3);
        assert_eq!(r.added_hits, 0);
        assert!(r.rows.iter().all(|row| row.added.is_empty()));
        let by_id = deltas(&r);
        assert_eq!(by_id["schema-count"], -1);
        assert_eq!(by_id["stopped-update"], -1);
        assert_eq!(by_id["no-preview"], -1);
    }

    /// 逾期依赖目录快照的时间。给了时间才算；没有目录就老实返回「不命中」，
    /// 不能把「算不了」报成「没有变化」。
    #[test]
    fn overdue_only_counts_when_the_catalog_gives_a_date() {
        // 基准日在这里只当「一个写死的刻度」用：分支只看「有日期 / 没日期」，
        // 不看逾期了多少天。具体取值不影响结论，和 `checks` 测试里的同一个值。
        const TEST_BASE: crate::aggregate::Ymd = (2026, 11, 14);
        let mut stale = ds("stale");
        stale.update_cycle = Some(serde_json::json!(7));
        let with_date = Facts::with_catalog(&stale, Some("2025-01-01"), TEST_BASE);
        let r = compare_rulesets([with_date], RuleSet::HardFacts, RuleSet::Default);
        assert_eq!(r.rows[0].added, vec!["overdue-claim"]);

        let r = compare_rulesets([Facts::of(&stale)], RuleSet::HardFacts, RuleSet::Default);
        assert!(r.rows.is_empty(), "没有目录时间就不猜逾期");
    }

    /// 一条数据集同时掉三条规则时，清单顺序必须跟登记表一致——
    /// 换实现顺序会让报告字节漂移，读者以为数据变了。
    #[test]
    fn affected_rows_keep_the_registry_order() {
        let mut d = ds("all-three");
        d.sample_cols = 2;
        d.update_cycle = Some(serde_json::json!("-1"));
        d.has_preview = 0;
        d.sample_rows = 0;
        let r = compare_rulesets([Facts::of(&d)], RuleSet::Default, RuleSet::Completeness);
        assert_eq!(
            r.rows[0].removed,
            vec!["schema-count", "stopped-update", "no-preview"]
        );
    }

    /// 空输入要给出 total=0：调用方才能区分「没有可比的数据」和「比过了，没变化」。
    #[test]
    fn empty_input_is_visible_as_zero_not_as_no_change() {
        let r = compare_rulesets(
            std::iter::empty::<Facts<'_>>(),
            RuleSet::Default,
            RuleSet::Completeness,
        );
        assert_eq!(r.total, 0);
        assert_eq!(r.changed, 0);
        assert!(r.rows.is_empty());
        assert_eq!(
            r.by_rule.len(),
            checks::ALL.len(),
            "表头不能因为空输入就少几行"
        );
        assert!(r.by_rule.iter().all(|d| d.old == 0 && d.new == 0));
    }

    #[test]
    fn by_rule_keeps_registry_order() {
        let r = compare_rulesets(
            std::iter::empty::<Facts<'_>>(),
            RuleSet::Default,
            RuleSet::Completeness,
        );
        let got: Vec<&str> = r.by_rule.iter().map(|d| d.id.as_str()).collect();
        let want: Vec<&str> = checks::ALL.iter().map(|c| c.id).collect();
        assert_eq!(got, want);
    }
}
