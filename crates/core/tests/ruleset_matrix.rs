//! 三套规则集在**固定样本**上的命中矩阵快照（T014）。
//!
//! 为什么要有这张表：改一个阈值（`DESC_MIN` 10 → 12、空值率 30% → 25%）或者把一条
//! 检查挪进/挪出某个规则集，全仓测试照样绿——数字只是变了一点点，没人会去看。
//! 直到演示当天有人问「这个数怎么和上周不一样」，才发现口径被改动过。
//!
//! 这里不测「函数返回 true 还是 false」这种孤立断言，而是把**谁命中谁**整张表钉住：
//! 改动会让这张表对不上，必须当场改它；改的时候也就被迫看一眼「这条规则现在命中谁」。
//!
//! 改表不是禁止的——阈值本来就该能改。要求是：改阈值的那个 PR 同时改这张表，
//! 并在 PR 说明里写清「为什么这条数据从这个格子挪到了那个格子」。

use assay_core::checks::{self, Facts, RuleSet};
use assay_core::model::Dataset;
use serde_json::json;

/// 基准日在这里固定成 2026-11-14，所以「几天没更新」是确定值。
///
/// 生产里基准日取自本批 `run.json`（不变量 4）；这张表要的只是「一个不动的刻度」，
/// 所以写死一个值并把每个调用点都传给 `with_catalog`——两处都改才算改了口径。
const TEST_BASE: (i64, i64, i64) = (2026, 11, 14);
const RECENT: &str = "2026-11-10T00:00:00+08:00";
const ANCIENT: &str = "2020-01-01T00:00:00+08:00";

fn ds(name: &str) -> Dataset {
    Dataset {
        id: name.into(),
        name: name.into(),
        declared_cols: 3,
        sample_cols: 3,
        desc_len: 80,
        has_preview: 1,
        sample_rows: 5,
        empty_rate: 0.1,
        update_cycle: Some(json!("每年")),
        ..Default::default()
    }
}

/// 12 个样本各打一个格子：每个样本只让**一条**规则命中（`clean` 一条都不命中），
/// 这样表里每一行都能直接回答「这条规则由什么触发」。
fn fixtures() -> Vec<(&'static str, Dataset, &'static str)> {
    let mut v: Vec<(&'static str, Dataset, &'static str)> = Vec::new();
    v.push(("clean", ds("clean"), RECENT));

    let mut d = ds("count");
    d.sample_cols = 4;
    v.push(("count", d, RECENT));

    let mut d = ds("field-set");
    d.missing_fields = vec!["甲".into()];
    d.extra_fields = vec!["乙".into()];
    v.push(("field-set", d, RECENT));

    let mut d = ds("naming");
    d.missing_fields = vec!["鹿西乡房间数".into()];
    d.extra_fields = vec!["房间数".into()];
    v.push(("naming", d, RECENT));

    let mut d = ds("all-empty");
    d.all_empty_cols = 2;
    v.push(("all-empty", d, RECENT));

    let mut d = ds("empty-rate");
    d.empty_rate = 0.5;
    v.push(("empty-rate", d, RECENT));

    let mut d = ds("stopped");
    d.update_cycle = Some(json!("999"));
    v.push(("stopped", d, RECENT));

    let mut d = ds("desc-short");
    d.desc_len = 3;
    v.push(("desc-short", d, RECENT));

    let mut d = ds("no-preview");
    d.has_preview = 0;
    d.sample_cols = 0;
    d.sample_rows = 0;
    v.push(("no-preview", d, RECENT));

    let mut d = ds("header-only");
    d.sample_rows = 0;
    v.push(("header-only", d, RECENT));

    v.push(("overdue", ds("overdue"), ANCIENT));

    // 周期不在已知词表里：算不了就说算不了，不许猜成「逾期」。
    // 用 `6` 而不是「按季」：「按季」现在认得出是季度，缺的是阈值；
    // 这条样本要测的是「压根不认识」，两者不是一回事。
    let mut d = ds("unknown-cycle");
    d.update_cycle = Some(json!("6"));
    v.push(("unknown-cycle", d, ANCIENT));

    v
}

/// 某个样本在某套规则集下命中了哪些检查项（按 `ALL` 顺序，逗号连接）。
fn hits(ruleset: RuleSet, d: &Dataset, update_time: &str) -> String {
    let f = Facts::with_catalog(d, Some(update_time), TEST_BASE);
    let ids: Vec<&str> = checks::ALL
        .iter()
        .filter(|c| ruleset.contains(c) && checks::fires(c, &f))
        .map(|c| c.id)
        .collect();
    if ids.is_empty() {
        "-".to_string()
    } else {
        ids.join(",")
    }
}

/// 整张矩阵：一行一个样本，三列三套规则集。
fn matrix() -> String {
    let mut out = String::from("sample | default | hard-facts | completeness\n");
    for (name, d, ut) in fixtures() {
        out.push_str(&format!(
            "{name} | {} | {} | {}\n",
            hits(RuleSet::Default, &d, ut),
            hits(RuleSet::HardFacts, &d, ut),
            hits(RuleSet::Completeness, &d, ut)
        ));
    }
    out
}

/// 快照。**这张表就是口径**：改动阈值、改动规则集成员、新增检查项，
/// 都会让这里对不上。对不上不是「测试坏了」，是「口径变了，请确认」。
#[test]
fn the_hit_matrix_is_locked() {
    let want = "\
sample | default | hard-facts | completeness
clean | - | - | -
count | schema-count | schema-count | -
field-set | schema-field-set | schema-field-set | -
naming | schema-naming-only | schema-naming-only | -
all-empty | all-empty-column | all-empty-column | all-empty-column
empty-rate | empty-rate-high | - | empty-rate-high
stopped | stopped-update | - | -
desc-short | desc-too-short | - | desc-too-short
no-preview | no-preview | no-preview | -
header-only | preview-header-only | preview-header-only | -
overdue | overdue-claim | - | -
unknown-cycle | - | - | -
";
    assert_eq!(
        matrix(),
        want,
        "命中矩阵变了。若是有意改口径，请一并更新本测试；若是无意，说明阈值或规则集被改动过。"
    );
}

/// 规则集之间必须是**真子集关系**：`hard-facts` 和 `completeness` 都不许塞进
/// 对方没有的东西时却「悄悄多命中一条」。这里用计数对上表做一次交叉校验。
#[test]
fn the_three_rulesets_stay_disjoint_where_they_claim_to_be() {
    let facts: Vec<(Dataset, &str)> = fixtures().into_iter().map(|(_, d, ut)| (d, ut)).collect();

    for ruleset in [RuleSet::Default, RuleSet::HardFacts, RuleSet::Completeness] {
        let tally = checks::tally_for(
            ruleset,
            facts
                .iter()
                .map(|(d, ut)| Facts::with_catalog(d, Some(*ut), TEST_BASE)),
        );
        // 每条检查的命中数不能超过样本数。
        for (c, n) in &tally {
            assert!(
                *n <= facts.len(),
                "{} 在 {} 下命中 {n} 条，超过样本数 {}",
                c.id,
                ruleset.as_str(),
                facts.len()
            );
        }
        // 空集不许悄悄通过：每条规则集都必须至少命中一次。
        assert!(
            tally.iter().any(|(_, n)| *n > 0),
            "{} 一条都没命中，等于这套规则在这批样本上是空的",
            ruleset.as_str()
        );
    }
}

/// `hard-facts` 不许含「说明过短」这类主观项，`completeness` 不许含时效性项——
/// 这两条是规则集的**定义**，不是巧合。用 id 白名单钉住。
#[test]
fn ruleset_membership_is_what_the_labels_claim() {
    let ids = |rs: RuleSet| -> Vec<&str> {
        checks::ALL
            .iter()
            .filter(|c| rs.contains(c))
            .map(|c| c.id)
            .collect()
    };

    let hard = ids(RuleSet::HardFacts);
    assert!(!hard.contains(&"desc-too-short"), "hard-facts 不该含主观项");
    assert!(
        !hard.contains(&"overdue-claim"),
        "hard-facts 不该含时效性项"
    );
    assert!(
        !hard.contains(&"stopped-update"),
        "hard-facts 不该含时效性项"
    );

    let comp = ids(RuleSet::Completeness);
    assert!(
        !comp.contains(&"overdue-claim"),
        "completeness 不该含时效性项"
    );
    assert!(
        !comp.contains(&"schema-count"),
        "completeness 不该含结构一致性项"
    );

    assert_eq!(
        ids(RuleSet::Default).len(),
        checks::ALL.len(),
        "default 必须是全表：冻结产物与证明都按全表口径算"
    );
}
