//! 字段一致性分类与问题分。
//!
//! 口径与旧版 `scripts/scoring.py` 完全一致——重构期间用真实产物做对比测试，
//! 任何一处权重的改动都会让测试红掉。

use crate::model::Dataset;
use serde::{Deserialize, Serialize};

/// 停更标记：平台用 -1 / 999 / 不更新 三种写法表达同一件事。
// 「停更」的写法表已并入 `checks::CYCLE_TABLE`：同一件事只留一处。
// 这里原来有一份三字符串副本，前端还有第二份，三份各改各的就会互相打脸。

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SchemaKind {
    /// 列数与字段名都对得上
    Consistent,
    /// 声明列数与样例列数不同——真的少了或多了
    ColumnCount,
    /// 列数相同，但名字对不上且不是前缀关系
    FieldSet,
    /// 列数相同，声明名 = 前缀 + 样例名（部门前缀的命名习惯）
    NamingOnly,
    /// 平台没给样例数据
    NoSample,
}

impl SchemaKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SchemaKind::Consistent => "一致",
            SchemaKind::ColumnCount => "列数不一致",
            SchemaKind::FieldSet => "字段集合不一致",
            SchemaKind::NamingOnly => "仅命名不一致",
            SchemaKind::NoSample => "无样例",
        }
    }
}

/// 两个字段名是否只差一个「部门前缀」。
///
/// 为什么单独抽出来：这条判定原来藏在 `classify_schema` 的闭包里，只能整体跑
/// `classify` 才能碰到它，没法单独喂十万组边界（空串、同名前缀、互为前缀、
/// 超长串、中文与 ASCII 混排）看它会不会翻脸。抽成纯函数后，
/// `tests/` 下的属性测试可以直接穷举，且它不读任何全局状态。
///
/// 两个方向都算：声明名 = 前缀 + 样例名（`鹿西乡` + `房间数`）是常见写法，
/// 但也不能假设哪一边一定带前缀——平台偶尔反过来。
#[must_use]
pub fn is_prefix_variant(declared: &str, sample: &str) -> bool {
    declared.ends_with(sample) || sample.ends_with(declared)
}

/// `missing` / `extra` 两组名字是否只是整体上的前缀差异。
///
/// 与重构前逐字等价的三条约束（顺序也保持）：
/// 1. 数量必须相同，且**非空**——空集不算「只是前缀不同」，那是「一致」；
/// 2. `missing` 里每个名字都要能在 `extra` 里找到一个前缀相关项；
/// 3. 存在性匹配即可，不要求一一配对（这是老实现的语义，刻意不改：
///    改成一配对就可能把某些真实数据从「仅命名」挪到「字段集」）。
#[must_use]
pub fn differs_only_by_department_prefix(missing: &[String], extra: &[String]) -> bool {
    if missing.is_empty() || missing.len() != extra.len() {
        return false;
    }
    missing
        .iter()
        .all(|m| extra.iter().any(|e| is_prefix_variant(m, e)))
}

/// 分类：先看有没有样例，再看列数，最后看名字是不是只是带前缀。
pub fn classify_schema(
    declared_cols: usize,
    sample_cols: usize,
    missing: &[String],
    extra: &[String],
) -> SchemaKind {
    if sample_cols == 0 {
        return SchemaKind::NoSample;
    }
    if declared_cols == sample_cols && missing.is_empty() && extra.is_empty() {
        return SchemaKind::Consistent;
    }
    if declared_cols != sample_cols {
        return SchemaKind::ColumnCount;
    }
    if differs_only_by_department_prefix(missing, extra) {
        return SchemaKind::NamingOnly;
    }
    SchemaKind::FieldSet
}

pub fn classify(d: &Dataset) -> SchemaKind {
    classify_schema(
        d.declared_cols,
        d.sample_cols,
        &d.missing_fields,
        &d.extra_fields,
    )
}

/// 问题分：只用于排序，不是科学指标。权重全部来自 `checks` 登记表，
/// 这里不再写字面量——两处各写一份，改一处忘一处的后果是榜单和页面解释打架。
pub fn score(d: &Dataset) -> f64 {
    use crate::checks::{EMPTY_CAP, EMPTY_SLOPE, W_ALL_EMPTY, W_DESC, W_NAMING};
    use crate::checks::{W_NO_PREVIEW, W_SCHEMA, W_STOPPED};
    let mut s = 0.0_f64;
    match classify(d) {
        SchemaKind::ColumnCount | SchemaKind::FieldSet => s += W_SCHEMA,
        SchemaKind::NamingOnly => s += W_NAMING,
        SchemaKind::Consistent | SchemaKind::NoSample => {}
    }
    if d.all_empty_cols > 0 {
        s += W_ALL_EMPTY;
    }
    s += (d.empty_rate * EMPTY_SLOPE).min(EMPTY_CAP);
    if crate::checks::is_stopped_cycle(&d.cycle_str()) {
        s += W_STOPPED;
    }
    if d.desc_len < crate::checks::DESC_MIN {
        s += W_DESC;
    }
    if d.has_preview == 0 && d.sample_rows == 0 {
        // 判据必须与 `checks::fires_core(Kind::NoPreview)` 逐字一致：
        // 平台标志为 0 但实拿到行的数据集不算「无样例」（D114）。
        // 单测 `no_preview_charge_matches_fires` 盯住两侧不分叉。
        s += W_NO_PREVIEW;
    }
    round2(s)
}

/// 从体检结果里挑前 `top` 条做产物：有样例 + 问题分降序。
///
/// 证据、报告、证明、AI 解读四处共用这一份口径（不变量 5）。曾经四处各写一遍
/// `filter` + `sort_by` + `truncate`：改一处的排序细节，另外三处不会编译报错，
/// 只会安静地给出另一个答案；产物门禁查的是「集合是否一致」，查不到
/// 「口径是否还是同一套」。见 D59。
///
/// `sort_by` 是稳定排序，同分保持 `items` 里的原顺序（即 `items.jsonl` 顺序）；
/// 非有限分数按相等处理，不让 NaN 破坏排序的传递性。
/// 榜、证据、报告、证明共用的唯一选择口径：**确实有样例**的行，按分数降序截前 N。
///
/// 「有样例」= 平台标志为 1 **或**实拿到了数据行。只认标志会把 96.5% 的平台
/// `hasPreviewData=0`（却真能取回表头 + 5 行的）判掉——2026-12-07 实测：那批
/// 5,000 条里 3,706 条标志为 0、其中 3,576 条有真数据，只认标志让覆盖率从
/// 81.5% 假性跌到 25.9%，`drift` 直接判跑批不可信。反过来的「标志 1 但只有表头」
/// 仍算有样例（有表头就有可显示的证据），只是证明取不到行。
pub fn pick_top(items: &[Dataset], top: usize) -> Vec<&Dataset> {
    let mut picked: Vec<&Dataset> = items
        .iter()
        .filter(|d| d.has_preview == 1 || d.sample_rows > 0)
        .collect();

    picked.sort_by(|a, b| {
        score(b)
            .partial_cmp(&score(a))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    picked.truncate(top);
    picked
}

/// 保留两位小数。Python 的 round 是「四舍六入五成双」，这里用同样的策略，
/// 保证同一份输入在两种实现下得到同一个分数。
pub fn round2(x: f64) -> f64 {
    crate::util::round_to(x, 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ds(declared: usize, sample: usize, missing: &[&str], extra: &[&str]) -> Dataset {
        Dataset {
            declared_cols: declared,
            sample_cols: sample,
            missing_fields: missing.iter().map(|s| s.to_string()).collect(),
            extra_fields: extra.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn consistent_when_everything_matches() {
        assert_eq!(classify(&ds(4, 4, &[], &[])), SchemaKind::Consistent);
    }

    #[test]
    fn column_count_mismatch_wins_over_names() {
        assert_eq!(
            classify(&ds(9, 8, &["更新时间"], &[])),
            SchemaKind::ColumnCount
        );
    }

    #[test]
    fn prefix_naming_is_not_a_data_problem() {
        let k = classify(&ds(
            2,
            2,
            &["鹿西乡民宿房间数", "鹿西乡民宿床位数"],
            &["房间数", "床位数"],
        ));
        assert_eq!(k, SchemaKind::NamingOnly);
    }

    #[test]
    fn field_set_mismatch_is_structural() {
        assert_eq!(
            classify(&ds(1, 1, &["甲公司名称"], &["联系人电话"])),
            SchemaKind::FieldSet
        );
    }

    #[test]
    fn no_sample_is_its_own_bucket() {
        assert_eq!(classify(&ds(13, 0, &[], &[])), SchemaKind::NoSample);
    }

    /// 一个「没有任何问题」的数据集：每一项都不触发。
    /// 有了这个零点，下面才能一次只改一个维度，测出「这一项值多少分」。
    fn clean() -> Dataset {
        Dataset {
            declared_cols: 2,
            sample_cols: 2,
            desc_len: 20,
            has_preview: 1,
            empty_rate: 0.0,
            all_empty_cols: 0,
            update_cycle: Some(serde_json::json!("1")),
            ..Default::default()
        }
    }

    #[test]
    fn healthy_dataset_scores_zero() {
        // 这条是全部单维测试的基准。它红了，说明「没问题」本身被算成了问题分。
        assert_eq!(score(&clean()), 0.0);
    }

    /// 逐项单独触发，断言的是「这一项值多少分」，而不是总分的巧合。
    ///
    /// 之前只有 `score_is_capped_and_additive` 一条测试：六个扣分项同时触发，
    /// 空值率还撞上了封顶。结果是把 `+=` 改成 `*=``、`>` 改成 `>=`、`*` 改成 `+`
    /// 都能全绿——单项全被总和的巧合掩盖了（变异测试实测 7 个存活）。
    #[test]
    fn each_problem_contributes_its_own_weight() {
        type Mut = fn(&mut Dataset);
        let cases: [(&str, Mut, f64); 7] = [
            ("列数不一致", |d| d.sample_cols = 1, 3.0),
            (
                "仅命名前缀不同",
                |d| {
                    d.declared_cols = 1;
                    d.sample_cols = 1;
                    d.missing_fields = vec!["鹿西乡房间数".into()];
                    d.extra_fields = vec!["房间数".into()];
                },
                1.0,
            ),
            ("有整列为空", |d| d.all_empty_cols = 2, 2.0),
            ("空值率 10%（未封顶）", |d| d.empty_rate = 0.1, 0.6),
            ("空值率 90%（封顶 3）", |d| d.empty_rate = 0.9, 3.0),
            (
                "更新周期为停更值",
                |d| d.update_cycle = Some(serde_json::json!("-1")),
                1.0,
            ),
            ("说明过短", |d| d.desc_len = 9, 1.0),
        ];

        for (label, mutate, expected) in cases {
            let mut d = clean();
            mutate(&mut d);
            assert_eq!(score(&d), expected, "{label} 的权重变了");
        }

        // 「无预览」单独一条：它的字段是 i64 而非 bool，`== 0` 与 `!= 0` 的
        // 方向写反时，上面任何一条都不会红。
        let mut d = clean();
        d.has_preview = 0;
        assert_eq!(score(&d), 1.0, "无预览的权重变了");
    }

    #[test]
    fn boundary_values_do_not_fire() {
        // `desc_len < DESC_MIN` 与 `<=` 只在等号处可分：正好 10 个字符不算过短。
        let mut d = clean();
        d.desc_len = crate::checks::DESC_MIN;
        assert_eq!(score(&d), 0.0);

        // `all_empty_cols > 0` 与 `>=` 只在 0 处可分：没有整列为空就不扣分。
        let mut d = clean();
        d.all_empty_cols = 0;
        assert_eq!(score(&d), 0.0);
    }

    #[test]
    fn duplicate_missing_name_is_structural_not_naming() {
        // 声明的字段里同一个列名出现两次，样例只多出一列。
        // 这仍是「字段集不同」（数量都对不上），不能被当成「只是前缀不同」放过。
        // 少了这条，「缺失与多余数量必须相等」这个前置条件可以被改成「或」而不被发现。
        let d = ds(2, 2, &["房间数", "房间数"], &["房间数"]);
        assert_eq!(classify(&d), SchemaKind::FieldSet);
    }

    #[test]
    fn score_is_capped_and_additive() {
        let mut d = ds(9, 8, &[], &[]);
        d.empty_rate = 0.9;
        d.all_empty_cols = 2;
        d.desc_len = 3;
        d.has_preview = 1;
        d.update_cycle = Some(serde_json::json!("-1"));
        // 3(列数) + 2(全空) + 3(空值上限) + 1(停更) + 1(说明太短)
        assert_eq!(score(&d), 10.0);
    }

    #[test]
    fn round2_matches_python_half_even() {
        assert_eq!(round2(2.5), 2.5);
        assert_eq!(round2(0.125), 0.12);
        assert_eq!(round2(0.135), 0.14);
    }

    // pick_top 是证据 / 报告 / 证明 / AI 解读四处共用的唯一口径（D59）。
    // 这些测试盯的是「选择行为」，不碰产物，所以能独立证伪排序或过滤的改动。

    /// `score` 的「无预览」扣分必须与 `checks::fires_core(Kind::NoPreview)`
    /// 同判据：平台标志为 0 但实拿到行的不扣（D114）。两处各写一遍判据，
    /// 改一处忘一处不会报错，只会让榜单排序与检查项命中各说各话。
    #[test]
    fn no_preview_charge_matches_fires() {
        use crate::checks::{fires_core, Facts, Kind, PureFacts};
        let baseline = score(&clean());
        for (hp, sr) in [(0_i64, 0_usize), (0, 5), (1, 0), (1, 5)] {
            let mut d = clean();
            d.has_preview = hp;
            d.sample_rows = sr;
            let charged = (score(&d) - baseline).abs() > 1e-9;
            let fired = fires_core(Kind::NoPreview, &PureFacts::from_facts(&Facts::of(&d)));
            assert_eq!(charged, fired, "has_preview={hp} sample_rows={sr}");
        }
    }

    #[test]
    fn pick_top_filters_sorts_and_truncates() {
        let mut low = clean();
        low.id = "low".into();
        let mut high = clean();
        high.id = "high".into();
        high.all_empty_cols = 2; // 问题分更高
        let mut no_preview = clean();
        no_preview.id = "no-preview".into();
        no_preview.has_preview = 0;
        no_preview.sample_rows = 0; // 标志为 0 且一行都没拿到，才算没样例
        no_preview.all_empty_cols = 9; // 分最高，但没样例，必须被滤掉

        let items = vec![low, high, no_preview];
        let picked = pick_top(&items, 1);
        assert_eq!(picked.len(), 1);
        assert_eq!(picked[0].id, "high");
    }

    #[test]
    fn pick_top_keeps_rows_that_platform_flagged_as_no_preview() {
        // 平台 `hasPreviewData=0` 却真能取回行：这是 2026-12-07 那批的主力情形，
        // 只认标志会让 96.5% 的真数据上不了榜。
        let mut flagged_off = clean();
        flagged_off.id = "flagged-off".into();
        flagged_off.has_preview = 0;
        flagged_off.sample_rows = 5;
        let items = vec![flagged_off];
        assert_eq!(
            pick_top(&items, 9)
                .iter()
                .map(|d| d.id.as_str())
                .collect::<Vec<_>>(),
            vec!["flagged-off"]
        );
    }

    #[test]
    fn pick_top_keeps_header_only_row() {
        // 只有表头（标志 1、行 0）仍算有样例：有表头就有可显示的证据。
        // 名字之前写作 `..._drops_flag_on_but_zero_rows_...`，与断言相反（断言是保留）。
        let mut header_only = clean();
        header_only.id = "header-only".into();
        header_only.sample_rows = 0;
        let items = vec![header_only];
        assert_eq!(pick_top(&items, 9).len(), 1);
    }

    #[test]
    fn pick_top_zero_limit_returns_empty() {
        let items = vec![clean()];
        assert!(pick_top(&items, 0).is_empty());
    }

    #[test]
    fn pick_top_limit_above_len_keeps_all_preview_items() {
        let mut a = clean();
        a.id = "a".into();
        let mut b = clean();
        b.id = "b".into();
        let mut no = clean();
        no.id = "no".into();
        no.has_preview = 2; // 标志 != 1 且 sample_rows == 0（clean() 的默认值），才被滤掉
        let items = vec![a, b, no];
        let picked = pick_top(&items, 99);
        assert_eq!(
            picked.iter().map(|d| d.id.as_str()).collect::<Vec<_>>(),
            vec!["a", "b"]
        );
    }

    #[test]
    fn pick_top_keeps_input_order_for_equal_scores() {
        // sort_by 是稳定排序；同分保持 items.jsonl 顺序，否则前后几次运行的
        // 报告顺序会漂，而产物门禁只看集合、看不出顺序变了。
        let items: Vec<Dataset> = ["first", "second", "third"]
            .iter()
            .map(|id| Dataset {
                id: (*id).into(),
                ..clean()
            })
            .collect();
        let picked = pick_top(&items, 3);
        assert_eq!(
            picked.iter().map(|d| d.id.as_str()).collect::<Vec<_>>(),
            vec!["first", "second", "third"]
        );
    }

    // ── T012：部门前缀规则抽成纯函数后，行为必须逐条不变 ──────────────────

    /// 重构**前**的实现，逐字抄在这里当对照物。
    ///
    /// 为什么要抄一份而不是「照记忆重写一遍」：照记忆写的对照物会跟记忆里的
    /// 偏差一起漂移，于是新旧两边一起错，测试照样绿。这一份必须与
    /// `git show HEAD~:crates/core/src/scoring.rs` 里那段代码逐字相同。
    fn classify_before_refactor(
        declared_cols: usize,
        sample_cols: usize,
        missing: &[String],
        extra: &[String],
    ) -> SchemaKind {
        if sample_cols == 0 {
            return SchemaKind::NoSample;
        }
        if declared_cols == sample_cols && missing.is_empty() && extra.is_empty() {
            return SchemaKind::Consistent;
        }
        if declared_cols != sample_cols {
            return SchemaKind::ColumnCount;
        }
        if !missing.is_empty() && missing.len() == extra.len() {
            let matched = missing
                .iter()
                .filter(|m| {
                    extra
                        .iter()
                        .any(|e| m.ends_with(e.as_str()) || e.ends_with(m.as_str()))
                })
                .count();
            if matched == missing.len() {
                return SchemaKind::NamingOnly;
            }
        }
        SchemaKind::FieldSet
    }

    /// 名字样本池：部门前缀 × 字段名的交叉。
    ///
    /// 特意混进空串、`"区"`/`"乡"` 这种既是前缀又能当名字的、ASCII 与全角、
    /// 以及长前缀——边界都在这些地方，不在「鹿西乡房间数」这种漂亮例子。
    fn name_pool() -> Vec<String> {
        const PREFIXES: [&str; 15] = [
            "",
            "鹿西乡",
            "洞头区",
            "东屏街道",
            "区",
            "乡",
            "A",
            "aaa",
            "0",
            "2024",
            "浙江省温州市洞头区",
            " ",
            "\u{3000}",
            "a",
            "ＡＢ",
        ];
        const BASES: [&str; 14] = [
            "",
            "房间数",
            "床位数",
            "数",
            "rooms",
            "room",
            "r",
            "0",
            "1",
            "更新时间",
            "时间",
            "a",
            "ＡＢ",
            " ",
        ];
        let mut pool = Vec::new();
        for p in PREFIXES {
            for b in BASES {
                pool.push(format!("{p}{b}"));
            }
        }
        pool.sort();
        pool.dedup();
        pool
    }

    /// 新旧实现在十万组输入上必须逐组一致。
    #[test]
    fn classify_schema_is_unchanged_by_the_refactor() {
        let pool = name_pool();
        assert!(
            pool.len() > 150,
            "名字池只有 {} 个，矩阵撑不到十万组",
            pool.len()
        );
        let mut cases = 0usize;
        let mut naming = 0usize;

        // ① 单字段对单字段：池子全组合 × 三种列数关系。
        for a in &pool {
            for b in &pool {
                let m = vec![a.clone()];
                let e = vec![b.clone()];
                // (列数相等) 才可能走到「仅命名」；(1,2)/(0,1) 用来钉住前置分支的优先级。
                for (dc, sc) in [(1, 1), (1, 2), (0, 1)] {
                    let got = classify_schema(dc, sc, &m, &e);
                    let want = classify_before_refactor(dc, sc, &m, &e);
                    assert_eq!(
                        got, want,
                        "单字段对不上：missing={a:?} extra={b:?} declared={dc} sample={sc}"
                    );
                    if got == SchemaKind::NamingOnly {
                        naming += 1;
                    }
                    cases += 1;
                }
            }
        }

        // ② 多字段：数量不等 / 部分配上 / 全部配上，都要落在同一个分类。
        for i in 0..pool.len() {
            for step in 1..=3 {
                let m: Vec<String> = (0..step)
                    .map(|k| pool[(i + k * 7) % pool.len()].clone())
                    .collect();
                let e: Vec<String> = (0..step)
                    .map(|k| pool[(i + k * 11 + 1) % pool.len()].clone())
                    .collect();
                for (dc, sc) in [(step, step), (step, step + 1), (step + 1, step), (0, step)] {
                    let got = classify_schema(dc, sc, &m, &e);
                    let want = classify_before_refactor(dc, sc, &m, &e);
                    assert_eq!(
                        got, want,
                        "多字段对不上：missing={m:?} extra={e:?} declared={dc} sample={sc}"
                    );
                    cases += 1;
                }
            }
        }

        assert!(
            cases >= 100_000,
            "矩阵只有 {cases} 组，没到「十万组边界」的验收线"
        );
        assert!(
            naming > 0,
            "十万组里一次都没命中「仅命名不一致」——样本没覆盖到目标规则，比对是空转"
        );
    }

    /// 钉住前缀判定的具体语义（含两个反直觉但要保留的边界）。
    #[test]
    fn prefix_variant_semantics_are_pinned() {
        // 部门前缀：声明名 = 前缀 + 样例名。
        assert!(is_prefix_variant("鹿西乡房间数", "房间数"));
        // 反方向也算：平台偶尔反过来写。
        assert!(is_prefix_variant("房间数", "鹿西乡房间数"));
        // 同名算「只是前缀」的退化情形（前缀为空），老实现就是 True。
        assert!(is_prefix_variant("房间数", "房间数"));
        // 不相干的名字不算。
        assert!(!is_prefix_variant("床位数量", "房间数"));
        // 边界一：两个空串在老实现里算 True（`"".ends_with("")`）。
        // 这里**刻意保留**而不是「顺手修好」——修它会改掉生产统计里的分类数，
        // 属于另一件事，得有单独的一次判定变更，不能夹带在重构里。
        assert!(is_prefix_variant("", ""));
        // 边界二：空串是任何串的后缀，所以「空 vs 非空」也算 True。同上，保留。
        assert!(is_prefix_variant("", "房间数"));
        assert!(is_prefix_variant("房间数", ""));
    }

    /// 集合口径：数量不等就是 False，空集是 False（那是「一致」的事）。
    #[test]
    fn department_prefix_needs_equal_non_empty_sets() {
        let one = |s: &str| vec![s.to_string()];
        assert!(differs_only_by_department_prefix(
            &one("鹿西乡房间数"),
            &one("房间数")
        ));
        assert!(!differs_only_by_department_prefix(&[], &[]));
        assert!(!differs_only_by_department_prefix(&one("房间数"), &[]));
        assert!(!differs_only_by_department_prefix(
            &["鹿西乡房间数".to_string(), "鹿西乡床位数".to_string()],
            &one("房间数")
        ));
        // 等长前提下「存在性匹配」即可，不要求一一配对：
        // 两个不同的 missing 都能对上同一个 extra 也算（老实现语义）。
        assert!(differs_only_by_department_prefix(
            &["鹿西乡房间数".to_string(), "洞头区房间数".to_string()],
            &["房间数".to_string(), "房间数".to_string()]
        ));
    }
}
