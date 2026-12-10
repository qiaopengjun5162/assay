//! 「判定输入 → 体检条目」的纯测量：目录记录 + 元信息 + 样例表 → `Dataset`。
//!
//! 为什么搬：这段原先是 `assay-core::audit::audit_one` 的后半截，夹在两次取数之间。
//! 实时模式要在浏览器里对同一条数据现场算出同一份 `Dataset`——若前端另写一遍
//! `empty_rate` / `all_empty_cols` / `missing_fields`，两套实现不会编译报错，
//! 只会让同一个平台在「实时」与「存证」两条链上给出不同的结论，而产物门禁只看
//! 存证那一侧，实时那一侧错了没人知道（不变量 1 / 10 的同一条道理）。
//!
//! 搬过来之后：**取数**（`client.meta` / `client.rows` / 失败归类）留在 `core`，
//! **怎么把拿到的表变成判定字段**只有这一份。

use crate::matrix::{all_empty_columns, empty_rate};
use crate::model::{CatalogRecord, Dataset};
use crate::source::{DatasetMeta, DeclaredOrigin};

/// 声明字段的优先级：外部目录 > 详情接口 > 样例表头。
///
/// 返回 `(字段清单, 来源)`，调用方只负责把来源写进产物。做成纯函数是为了能
/// 直接断言优先级——藏在 `audit_one` 里的 `match` 只有跑网络才验得到。
///
/// 三条规则：
/// 1. 外部目录给了非空清单 → 这是独立基准，最可信，用它；
/// 2. 否则退回详情接口的 `meta.columns`，来源照实标（浙江是 `detail`，
///    赛事接口是 `sample-header`——后者是重言式，产物必须能自证）；
/// 3. 适配器把「回退来源」报成 `catalog-csv` 是自相矛盾：回退路径根本拿不到
///    外部目录。这时按**最弱**的一条算（`sample-header`），宁可低估对照强度，
///    也不许给自己贴一个没发生过的独立基准。
#[must_use]
pub fn pick_declaration(
    baseline: Option<Vec<String>>,
    fallback: &[String],
    fallback_origin: DeclaredOrigin,
) -> (Vec<String>, DeclaredOrigin) {
    if let Some(fields) = baseline.filter(|f| !f.is_empty()) {
        return (fields, DeclaredOrigin::CatalogCsv);
    }
    let origin = match fallback_origin {
        DeclaredOrigin::CatalogCsv => DeclaredOrigin::SampleHeader,
        other => other,
    };
    (fallback.to_vec(), origin)
}

/// 目录记录 → 体检条目的骨架。只填「目录里就有」的那些字段，判定字段留空，
/// 由 [`apply_meta`] 与 [`measure_table`] 补。
///
/// `index` 是这一条在目录里的序号（`items.jsonl` 的 `i`）。实时模式没有目录序号，
/// 传 `None`。
#[must_use]
pub fn base_from_record(rec: &CatalogRecord, index: Option<usize>) -> Dataset {
    Dataset {
        i: index,
        id: rec.id.clone(),
        name: rec.source_name.clone(),
        dept: rec.private_dept.clone(),
        open_type: rec.open_type.clone(),
        update_cycle: rec.update_cycle.clone().map(serde_json::Value::String),
        data_size: rec.data_size.clone(),
        area_type: rec.area_type.clone(),
        ..Default::default()
    }
}

/// 把元信息与声明来源写进条目。
///
/// `declared` / `origin` 必须来自 [`pick_declaration`]——调用方不自己挑来源，
/// 优先级只有那一个地方写死。
pub fn apply_meta(
    d: &mut Dataset,
    meta: &DatasetMeta,
    declared: &[String],
    origin: DeclaredOrigin,
) {
    d.declared_source = Some(origin.as_str().to_string());
    d.declared_cols = declared.len();
    d.has_preview = if meta.has_preview { 1 } else { 0 };
    d.desc_len = meta.description_len;
}

/// 样例表测到了什么。三种结局是三种事实，调用方按它决定要不要记失败。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableOutcome {
    /// 表是空的，或者表头一列都没有：什么都没测到。
    Nothing,
    /// 只有表头，没有数据行。这是**事实**不是失败（`preview-header-only` 那条检查
    /// 说的就是它），读者需要看到它，而不是让它悄悄把整批变成「跑不完」。
    HeaderOnly,
    /// 表头 + 至少一行数据。
    WithRows,
}

/// 把样例表量成判定字段：列数、行数、空值率、整列全空、缺失与多余字段。
///
/// `declared` 是 [`pick_declaration`] 选出来的那份声明清单。
///
/// 口径与搬走前逐字相同，包括两条容易被「顺手修好」的边界：
///
/// - `sample_cols` / `sample_rows` 在判「表头为空」**之前**就写进去——空表头也是
///   一次测量结果，产物里要留着；
/// - 只有表头时不算失败，也不算空值率：0 行没有「空值」可言。
pub fn measure_table(d: &mut Dataset, declared: &[String], table: &[Vec<String>]) -> TableOutcome {
    let Some(header) = table.first() else {
        return TableOutcome::Nothing;
    };
    let body = &table[1..];
    let ncols = header.len();
    d.sample_cols = ncols;
    d.sample_rows = body.len();
    if ncols == 0 {
        // 表头都没有，等于什么都没给
        return TableOutcome::Nothing;
    }
    if body.is_empty() {
        return TableOutcome::HeaderOnly;
    }
    d.empty_rate = empty_rate(body, ncols);
    d.all_empty_cols = all_empty_columns(body, ncols);

    // 保持声明顺序 / 表头顺序，和旧版产物的数组顺序一致。
    // 成员判定用线性扫而不是 `BTreeSet`：列数是几十的量级，`O(n²)` 不可测，
    // 而 `BTreeSet` 会把节点分配、迭代器与 drop glue 一起拉进 wasm（实测体积见 D125）。
    // 两者都是「是不是成员」这一件事，语义逐字相同——去重与否不影响 `contains`。
    let has = |needle: &str, hay: &[String]| hay.iter().any(|h| h.as_str() == needle);
    d.missing_fields = declared
        .iter()
        .filter(|c| !has(c, header))
        .cloned()
        .collect();
    d.extra_fields = header
        .iter()
        .filter(|h| !has(h, declared))
        .cloned()
        .collect();
    TableOutcome::WithRows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec() -> CatalogRecord {
        CatalogRecord {
            id: "A1".into(),
            source_name: "数据集甲".into(),
            private_dept: Some("省交通运输厅".into()),
            open_type: Some("无条件开放".into()),
            update_cycle: Some("每月".into()),
            data_size: Some("1.2 万条".into()),
            area_type: Some("无条件开放".into()),
            update_time: Some("2025-06-09 08:27:49".into()),
            region_id: Some("330000".into()),
        }
    }

    fn meta() -> DatasetMeta {
        DatasetMeta {
            columns: vec!["序号".into(), "名称".into()],
            has_preview: true,
            description_len: 42,
        }
    }

    fn table() -> Vec<Vec<String>> {
        vec![
            vec!["序号".into(), "名称".into(), "备注".into()],
            vec!["1".into(), "甲".into(), "".into()],
            vec!["2".into(), "".into(), "".into()],
        ]
    }

    // ── pick_declaration ─────────────────────────────────────────

    /// 三处同时有值必须取外部目录——它是唯一独立基准。
    #[test]
    fn catalog_wins_over_detail_and_sample() {
        let (cols, origin) = pick_declaration(
            Some(vec!["序号".into(), "名称".into()]),
            &["序号".into(), "名称".into(), "备注".into()],
            DeclaredOrigin::Detail,
        );
        assert_eq!(cols, vec!["序号", "名称"], "必须用目录那份，不许 merge");
        assert_eq!(origin, DeclaredOrigin::CatalogCsv);

        // 详情接口也是独立声明，但优先级低于外部目录。
        let (_, origin) = pick_declaration(None, &["序号".into()], DeclaredOrigin::Detail);
        assert_eq!(origin, DeclaredOrigin::Detail);
    }

    /// 缺一级降一级：没有目录清单就用详情，两者都没有才落到样例表头。
    #[test]
    fn missing_a_level_drops_a_level() {
        let (cols, origin) = pick_declaration(None, &["序号".into()], DeclaredOrigin::Detail);
        assert_eq!(
            (cols, origin),
            (vec!["序号".to_string()], DeclaredOrigin::Detail)
        );

        let (cols, origin) = pick_declaration(None, &["序号".into()], DeclaredOrigin::SampleHeader);
        assert_eq!(cols, vec!["序号"]);
        assert_eq!(origin, DeclaredOrigin::SampleHeader);
    }

    /// 空清单等于没有清单：不能因为「给了个空 Vec」就宣称有独立基准。
    #[test]
    fn an_empty_baseline_is_no_baseline() {
        let (cols, origin) =
            pick_declaration(Some(vec![]), &["序号".into()], DeclaredOrigin::Detail);
        assert_eq!(cols, vec!["序号"]);
        assert_eq!(origin, DeclaredOrigin::Detail);
    }

    /// 适配器把回退来源报成 `catalog-csv` 属于自相矛盾，按最弱的算。
    #[test]
    fn a_fallback_claiming_to_be_a_catalog_is_downgraded() {
        let (_, origin) = pick_declaration(None, &["序号".into()], DeclaredOrigin::CatalogCsv);
        assert_eq!(
            origin,
            DeclaredOrigin::SampleHeader,
            "回退路径拿不到外部目录，不许贴独立基准的标签"
        );
    }

    // ── base_from_record ─────────────────────────────────────────

    /// 骨架只抄目录字段，判定字段一律留零——漏抄一个会在后面被当成「测出来是 0」。
    #[test]
    fn base_copies_catalog_fields_and_leaves_judgement_blank() {
        let d = base_from_record(&rec(), Some(7));
        assert_eq!(d.i, Some(7));
        assert_eq!(d.id, "A1");
        assert_eq!(d.name, "数据集甲");
        assert_eq!(d.dept.as_deref(), Some("省交通运输厅"));
        assert_eq!(d.open_type.as_deref(), Some("无条件开放"));
        assert_eq!(d.cycle_str(), "每月", "周期要字符串化，供停更词表比对");
        assert_eq!(d.data_size.as_deref(), Some("1.2 万条"));
        assert_eq!(d.area_type.as_deref(), Some("无条件开放"));
        for (label, got) in [
            ("declared_cols", d.declared_cols),
            ("desc_len", d.desc_len),
            ("sample_cols", d.sample_cols),
            ("sample_rows", d.sample_rows),
            ("all_empty_cols", d.all_empty_cols),
        ] {
            assert_eq!(got, 0, "{label} 不该由骨架填");
        }
        assert_eq!(d.empty_rate, 0.0);
        assert!(d.missing_fields.is_empty() && d.extra_fields.is_empty());
        assert!(d.declared_source.is_none(), "来源要由 pick_declaration 定");
    }

    /// 实时模式没有目录序号：`i` 留空，不编一个 0 充数。
    #[test]
    fn base_without_index_leaves_i_empty() {
        assert_eq!(base_from_record(&rec(), None).i, None);
    }

    // ── apply_meta ───────────────────────────────────────────────

    /// 元信息 → 四个字段，来源照 `pick_declaration` 给的写。
    #[test]
    fn meta_fills_declaration_and_description() {
        let mut d = base_from_record(&rec(), Some(1));
        let declared = vec!["序号".to_string(), "名称".to_string(), "备注".to_string()];
        apply_meta(&mut d, &meta(), &declared, DeclaredOrigin::Detail);
        assert_eq!(d.declared_source.as_deref(), Some("detail"));
        assert_eq!(d.declared_cols, 3, "声明列数取清单长度，不是样例列数");
        assert_eq!(d.has_preview, 1);
        assert_eq!(d.desc_len, 42);
    }

    /// 平台标志为假时写 0，不写 -1 也不写 2。
    #[test]
    fn meta_without_preview_writes_zero_flag() {
        let mut d = base_from_record(&rec(), None);
        let m = DatasetMeta {
            has_preview: false,
            ..meta()
        };
        apply_meta(&mut d, &m, &["序号".into()], DeclaredOrigin::SampleHeader);
        assert_eq!(d.has_preview, 0);
        assert_eq!(d.declared_source.as_deref(), Some("sample-header"));
    }

    // ── measure_table ────────────────────────────────────────────

    /// 正常表：列数、行数、空值率、整列全空、缺失与多余一次算齐。
    #[test]
    fn full_table_fills_every_judgement_field() {
        let mut d = base_from_record(&rec(), None);
        apply_meta(
            &mut d,
            &meta(),
            &["序号".into(), "名称".into()],
            DeclaredOrigin::Detail,
        );
        let outcome = measure_table(&mut d, &["序号".into(), "名称".into()], &table());
        assert_eq!(outcome, TableOutcome::WithRows);
        assert_eq!(d.sample_cols, 3);
        assert_eq!(d.sample_rows, 2, "行数不含表头");
        // 6 个格子里 3 个空（备注列两行全空 + 名称列一行空）
        assert_eq!(d.empty_rate, 0.5);
        assert_eq!(d.all_empty_cols, 1, "备注列两行都空");
        assert_eq!(d.missing_fields, Vec::<String>::new());
        assert_eq!(d.extra_fields, vec!["备注".to_string()]);
    }

    /// 缺失字段按**声明顺序**排，多余字段按**表头顺序**排：产物里的数组顺序是
    /// 逐字节比对脚本的前提，排序一变红出来的样子像「数据变了」。
    #[test]
    fn missing_and_extra_keep_source_order() {
        let mut d = base_from_record(&rec(), None);
        let declared = vec!["乙".to_string(), "甲".to_string(), "丙".to_string()];
        let t = vec![vec!["甲".to_string(), "丁".to_string(), "戊".to_string()]];
        // 只有表头也能量出缺失与多余吗？不能——只有表头时直接返回，不算字段差。
        assert_eq!(
            measure_table(&mut d, &declared, &t),
            TableOutcome::HeaderOnly
        );
        assert!(d.missing_fields.is_empty() && d.extra_fields.is_empty());

        let mut d = base_from_record(&rec(), None);
        let t = vec![
            vec!["甲".to_string(), "丁".to_string(), "戊".to_string()],
            vec!["1".to_string(), "2".to_string(), "3".to_string()],
        ];
        assert_eq!(measure_table(&mut d, &declared, &t), TableOutcome::WithRows);
        assert_eq!(d.missing_fields, vec!["乙".to_string(), "丙".to_string()]);
        assert_eq!(d.extra_fields, vec!["丁".to_string(), "戊".to_string()]);
    }

    /// 空表：什么都没测到，且**不留**半截列数。
    #[test]
    fn empty_table_measures_nothing() {
        let mut d = base_from_record(&rec(), None);
        assert_eq!(
            measure_table(&mut d, &["序号".into()], &[]),
            TableOutcome::Nothing
        );
        assert_eq!(d.sample_cols, 0);
        assert_eq!(d.sample_rows, 0);
    }

    /// 表头一列都没有：与空表同判，但**列数与行数要先写进去**——这是一次测量结果，
    /// 产物里要留着（搬走前就是这个顺序，改它等于改产物）。
    #[test]
    fn header_without_columns_measures_nothing_but_records_the_shape() {
        let mut d = base_from_record(&rec(), None);
        let t = vec![vec![], vec!["1".to_string()]];
        assert_eq!(
            measure_table(&mut d, &["序号".into()], &t),
            TableOutcome::Nothing
        );
        assert_eq!(d.sample_cols, 0);
        assert_eq!(d.sample_rows, 1, "行数照实记，哪怕表头是空的");
        assert_eq!(d.empty_rate, 0.0, "没量到就是 0，不是 NaN");
    }

    /// 只有表头：算事实不算失败，空值率保持 0（0 行没有空值可言）。
    #[test]
    fn header_only_is_a_fact_not_a_failure() {
        let mut d = base_from_record(&rec(), None);
        let t = vec![vec!["序号".to_string(), "名称".to_string()]];
        assert_eq!(
            measure_table(&mut d, &["序号".into(), "名称".into()], &t),
            TableOutcome::HeaderOnly
        );
        assert_eq!(d.sample_cols, 2);
        assert_eq!(d.sample_rows, 0);
        assert_eq!(d.empty_rate, 0.0);
        assert_eq!(d.all_empty_cols, 0, "没有数据行就不存在「整列为空」");
    }

    /// 声明与表头完全一致：两组差集都空。
    #[test]
    fn matching_declaration_yields_no_field_diff() {
        let mut d = base_from_record(&rec(), None);
        let declared = vec!["序号".to_string(), "名称".to_string()];
        let t = vec![
            vec!["序号".to_string(), "名称".to_string()],
            vec!["1".to_string(), "甲".to_string()],
        ];
        assert_eq!(measure_table(&mut d, &declared, &t), TableOutcome::WithRows);
        assert!(d.missing_fields.is_empty());
        assert!(d.extra_fields.is_empty());
    }

    /// 整张表全空：空值率 1.0，每一列都算「整列为空」。
    #[test]
    fn all_blank_body_is_full_empty_rate() {
        let mut d = base_from_record(&rec(), None);
        let declared = vec!["甲".to_string(), "乙".to_string()];
        let t = vec![
            vec!["甲".to_string(), "乙".to_string()],
            vec!["".to_string(), "  ".to_string()],
        ];
        assert_eq!(measure_table(&mut d, &declared, &t), TableOutcome::WithRows);
        assert_eq!(d.empty_rate, 1.0, "纯空白也算空（matrix 的约定）");
        assert_eq!(d.all_empty_cols, 2);
    }

    /// 声明里有重名：差集按集合算，重名不会让「缺失」多出一条。
    #[test]
    fn duplicate_declared_names_are_compared_as_a_set() {
        let mut d = base_from_record(&rec(), None);
        let declared = vec!["甲".to_string(), "甲".to_string()];
        let t = vec![
            vec!["甲".to_string(), "乙".to_string()],
            vec!["1".to_string(), "2".to_string()],
        ];
        assert_eq!(measure_table(&mut d, &declared, &t), TableOutcome::WithRows);
        assert!(d.missing_fields.is_empty(), "甲在表头里，重名不算缺失");
        assert_eq!(d.extra_fields, vec!["乙".to_string()]);
    }
}
