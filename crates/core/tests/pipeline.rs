//! 离线端到端测试：用一个内存里的假平台跑完 audit → aggregate。
//!
//! 意义：`CatalogSource` 这一层抽象真的能换掉平台；CI 不需要访问政府网站，
//! 也能验证「取数 → 分类 → 聚合」整条链路的数字。

use assay_core::api::{CatalogSource, DatasetMeta};
use assay_core::audit::{audit, AuditOptions};
use assay_core::csv_source::{CsvMapping, CsvMode, CsvSource};
use assay_core::{aggregate, model::CatalogRecord};
use std::collections::HashMap;
use std::path::PathBuf;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("仓库根目录")
}

/// 假平台：直接返回**归一化**数据，不模拟任何一家平台的 JSON。
///
/// 这一点本身就是被测的东西——如果下游还在按浙江的 `result.columnList` 取值，
/// 这个只有字段名和行的 fixture 就编译不过、跑不通。
struct FixtureSource {
    catalog: Vec<CatalogRecord>,
    meta: HashMap<String, DatasetMeta>,
    rows: HashMap<String, Vec<Vec<String>>>,
}

impl CatalogSource for FixtureSource {
    fn platform(&self) -> &str {
        "测试平台"
    }
    fn catalog_page(
        &self,
        current: usize,
    ) -> assay_core::Result<(usize, usize, Vec<CatalogRecord>)> {
        let page = if current == 1 {
            self.catalog.clone()
        } else {
            Vec::new()
        };
        Ok((self.catalog.len(), 1, page))
    }
    fn catalog_all(&self, _threads: usize) -> assay_core::Result<Vec<CatalogRecord>> {
        Ok(self.catalog.clone())
    }
    fn meta(&self, id: &str) -> assay_core::Result<DatasetMeta> {
        Ok(self.meta[id].clone())
    }
    fn rows(&self, id: &str, _size: usize) -> assay_core::Result<Vec<Vec<String>>> {
        Ok(self.rows[id].clone())
    }
    fn rows_from_raw(&self, raw: &[u8]) -> assay_core::Result<Vec<Vec<String>>> {
        // 假平台的快照格式就是它自己：JSON 数组，第一行表头。
        Ok(serde_json::from_slice(raw)?)
    }
    fn detail_raw(&self, id: &str) -> assay_core::Result<Vec<u8>> {
        Ok(serde_json::to_vec(&self.meta[id])?)
    }
    fn preview_raw(&self, id: &str, _size: usize) -> assay_core::Result<Vec<u8>> {
        Ok(serde_json::to_vec(&self.rows[id])?)
    }
}

fn rec(id: &str, name: &str) -> CatalogRecord {
    CatalogRecord {
        id: id.into(),
        source_name: name.into(),
        private_dept: Some("测试局/科室".into()),
        update_cycle: Some("30".into()),
        update_time: Some("2026-01-01 00:00:00".into()),
        ..Default::default()
    }
}

fn meta(cols: &[&str], desc: &str) -> DatasetMeta {
    DatasetMeta {
        columns: cols.iter().map(|c| c.to_string()).collect(),
        has_preview: true,
        description_len: desc.chars().count(),
    }
}

/// 表头 + 数据行，和 trait 约定的形状一致。
fn table(header: &[&str], rows: Vec<Vec<&str>>) -> Vec<Vec<String>> {
    let mut out: Vec<Vec<String>> = vec![header.iter().map(|s| s.to_string()).collect()];
    for r in rows {
        out.push(r.iter().map(|s| s.to_string()).collect());
    }
    out
}

fn fixture() -> FixtureSource {
    // 1) 完全一致；第 3 列两行都空 → 空值率 2/6，整列全空 1
    // 2) 声明 4 列、样例 3 列 → 列数不一致，缺「备注」
    // 3) 声明名带部门前缀 → 仅命名不一致（不算结构问题）
    let mut meta_map = HashMap::new();
    let mut rows_map = HashMap::new();
    meta_map.insert(
        "a".to_string(),
        meta(&["编号", "名称", "更新时间"], "示例说明文字足够长"),
    );
    rows_map.insert(
        "a".to_string(),
        table(
            &["编号", "名称", "更新时间"],
            vec![vec!["1", "甲", ""], vec!["2", "乙", ""]],
        ),
    );
    meta_map.insert(
        "b".to_string(),
        meta(&["编号", "名称", "更新时间", "备注"], "说明"),
    );
    rows_map.insert(
        "b".to_string(),
        table(
            &["编号", "名称", "更新时间"],
            vec![vec!["1", "丙", "2026-01-01"]],
        ),
    );
    meta_map.insert(
        "c".to_string(),
        meta(&["鹿西乡民宿房间数"], "说明文字也不短"),
    );
    rows_map.insert("c".to_string(), table(&["房间数"], vec![vec!["12"]]));

    FixtureSource {
        catalog: vec![
            rec("a", "一致的数据集"),
            rec("b", "少一列的数据集"),
            rec("c", "带前缀的数据集"),
        ],
        meta: meta_map,
        rows: rows_map,
    }
}

#[test]
fn audit_and_report_run_offline() {
    let dir: PathBuf = std::env::temp_dir().join(format!("assay-e2e-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.to_string_lossy().to_string();

    let src = fixture();
    let outcome = audit(
        &AuditOptions {
            ids: None,
            resume: false,
            allow_thin_catalog: false,
            threads: 2,
            limit: 0,
            out_dir: out.clone(),
        },
        &src,
    )
    .unwrap();
    assert_eq!(outcome.audited, 3);
    assert_eq!(outcome.failed, 0);

    let items = assay_core::audit::read_items(&format!("{out}/items.jsonl")).unwrap();
    assert_eq!(items.len(), 3);
    let a = items.iter().find(|d| d.id == "a").unwrap();
    assert_eq!(a.declared_cols, 3);
    assert_eq!(a.sample_cols, 3);
    assert_eq!(a.sample_rows, 2);
    assert_eq!(a.empty_rate, 0.3333);
    assert_eq!(a.all_empty_cols, 1);
    assert_eq!(a.desc_len, "示例说明文字足够长".chars().count());

    let b = items.iter().find(|d| d.id == "b").unwrap();
    assert_eq!(b.declared_cols, 4);
    assert_eq!(b.sample_cols, 3);
    assert_eq!(b.missing_fields, vec!["备注".to_string()]);

    let c = items.iter().find(|d| d.id == "c").unwrap();
    assert_eq!(
        assay_core::scoring::classify(c),
        assay_core::scoring::SchemaKind::NamingOnly
    );

    let summary = aggregate::aggregate(
        &format!("{out}/items.jsonl"),
        &format!("{out}/catalog_snapshot.json"),
        &out,
    )
    .unwrap();
    assert_eq!(summary["audited"], 3);
    assert_eq!(summary["withPreview"], 3);
    // 注意：schemaMismatch 统计的是「声明与样例对不上」的三类之和，
    // 包含仅命名不一致（历史口径，和冻结产物对齐）。结构性问题看 mismatchKinds。
    assert_eq!(summary["schemaMismatch"], 2);
    assert_eq!(summary["mismatchKinds"]["列数不一致"], 1);
    assert_eq!(summary["mismatchKinds"]["仅命名不一致"], 1);

    // 报告：与证明同一选择口径，只覆盖有样例的数据集；文件名走 safe_id
    let dest = format!("{out}/reports");
    let explanations = HashMap::new();
    let rendered = assay_core::single::render_top(&items, 10, &out, &dest, &explanations).unwrap();
    assert_eq!(rendered.written, 3);
    let top = items
        .iter()
        .max_by(|a, b| {
            assay_core::scoring::score(a)
                .partial_cmp(&assay_core::scoring::score(b))
                .unwrap()
        })
        .unwrap();
    let md = std::fs::read_to_string(format!("{dest}/{}.md", assay_core::util::safe_id(&top.id)))
        .unwrap();
    assert!(md.contains(&top.name));
    assert!(md.contains("## 体检结论"));
    // 下载出去的报告还得能回到这一条：回链用绝对 URL，id 逐字节编码。
    assert!(md.contains(&assay_core::single::detail_url(&top.id)));
    assert!(md.contains(&assay_core::single::proof_url(&top.id)));

    // 换证据根目录必须真的换源：11-18 的 500 份入库证据在 web/evidence，
    // 不在 out-full/evidence（后者只有 100 份）。这条防止报告又生成成无哈希的空壳。
    let alt_evidence = dir.join("alt-evidence");
    let alt_item = alt_evidence.join(assay_core::util::safe_id(&top.id));
    std::fs::create_dir_all(&alt_item).unwrap();
    std::fs::write(alt_item.join("detail.json"), b"{}").unwrap();
    std::fs::write(alt_item.join("preview.json"), b"[[\"c\"],[\"v\"]]").unwrap();
    let alt_dest = dir.join("alt-reports");
    assay_core::single::render_top_with_evidence(
        &items,
        10,
        &alt_evidence,
        &alt_dest.to_string_lossy(),
        &explanations,
    )
    .unwrap();
    let alt_md = std::fs::read_to_string(
        alt_dest.join(format!("{}.md", assay_core::util::safe_id(&top.id))),
    )
    .unwrap();
    assert!(alt_md.contains("## 证据"), "指定证据根目录没生效");

    let _ = std::fs::remove_dir_all(&dir);
}

/// 输入路径 C：按 ID 单取。目录快照仍要全量（lag 计算靠它），只过滤体检对象；
/// 查不到的 ID 必须报错，不能静默产出「0 条」。
#[test]
fn audit_by_ids_keeps_full_catalog_but_audits_one() {
    let dir: PathBuf = std::env::temp_dir().join(format!("assay-one-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.to_string_lossy().to_string();
    let src = fixture();

    let outcome = audit(
        &AuditOptions {
            ids: Some(vec!["b".to_string()]),
            resume: false,
            allow_thin_catalog: false,
            threads: 1,
            limit: 0,
            out_dir: out.clone(),
        },
        &src,
    )
    .unwrap();
    assert_eq!(outcome.audited, 1, "只体检指定的一条");
    let items = assay_core::audit::read_items(&format!("{out}/items.jsonl")).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].id, "b");

    // 目录快照仍是全量 3 条，否则 lag 天数会静默变成空。
    // T009 起快照是带版本的对象，条目在 items 里（形状变了，语义没变）。
    let snap: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(format!("{out}/catalog_snapshot.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(snap["schema"], assay_core::audit::CATALOG_SCHEMA);
    assert_eq!(snap["items"].as_array().map(|a| a.len()), Some(3));

    // 查不到的 ID：报错，不产出空结果
    let err = match audit(
        &AuditOptions {
            ids: Some(vec!["nope".to_string()]),
            resume: false,
            allow_thin_catalog: false,
            threads: 1,
            limit: 0,
            out_dir: format!("{out}-missing"),
        },
        &src,
    ) {
        Ok(_) => panic!("ID 不在目录里却跑成功了"),
        Err(e) => e,
    };
    assert!(err.to_string().contains("找不到"), "错误要说清缺哪个 ID");

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(format!("{out}-missing"));
}

/// 重跑必须显式：已有 `done.txt` 时默认报错，不替人决定「续跑」。
///
/// 这是一次真实事故的门禁：12-05 把重新生成产物跑成了 `audited=0`，
/// 下游聚合/封存/证明照旧读上一轮 items，报出「30 条、671 条定理」的假新结果。
#[test]
fn rerun_into_a_finished_dir_requires_explicit_resume() {
    let dir: PathBuf = std::env::temp_dir().join(format!("assay-resume-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.to_string_lossy().to_string();
    let src = fixture();

    let first = audit(
        &AuditOptions {
            ids: None,
            resume: false,
            allow_thin_catalog: false,
            threads: 2,
            limit: 0,
            out_dir: out.clone(),
        },
        &src,
    )
    .unwrap();
    assert_eq!(first.audited, 3);

    // 不加 --resume：必须报错，且错误里要告诉人两条出路
    let err = match audit(
        &AuditOptions {
            ids: None,
            resume: false,
            allow_thin_catalog: false,
            threads: 2,
            limit: 0,
            out_dir: out.clone(),
        },
        &src,
    ) {
        Ok(o) => panic!("已有 3 条结果却静默重跑：audited={}", o.audited),
        Err(e) => e.to_string(),
    };
    assert!(err.contains("--resume"), "要告诉人怎么续跑：{err}");
    assert!(err.contains("--out"), "也要告诉人怎么重跑：{err}");

    // 显式 --resume：接着跑，已完成的不重复写
    let resumed = audit(
        &AuditOptions {
            ids: None,
            resume: true,
            allow_thin_catalog: false,
            threads: 2,
            limit: 0,
            out_dir: out,
        },
        &src,
    )
    .unwrap();
    assert_eq!(resumed.audited, 0, "3 条都已完成，续跑不该重复写");
}

/// 业务侧 CSV 直连的端到端：真实 `CsvSource` 插进内核，audit → aggregate → report
/// 一行不改下游就能跑通。这是「换平台只加一个源文件」结论的又一次实证（不变量 #5）。
#[test]
fn csv_source_flows_through_the_kernel() {
    let root = repo_root();
    let src = CsvSource::open(
        &root.join("fixtures/csv-catalog-demo.csv"),
        CsvMode::Catalog,
        Some("我的目录"),
        CsvMapping {
            id: Some("code".into()),
            name: Some("title".into()),
            dept: Some("dept".into()),
            time: Some("updated".into()),
            cycle: Some("cycle".into()),
            desc: Some("summary".into()),
        },
    )
    .unwrap();

    let dir: PathBuf = std::env::temp_dir().join(format!("assay-csv-e2e-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.to_string_lossy().to_string();

    let outcome = audit(
        &AuditOptions {
            ids: None,
            resume: false,
            allow_thin_catalog: false,
            threads: 1,
            limit: 0,
            out_dir: out.clone(),
        },
        &src,
    )
    .unwrap();
    assert_eq!(outcome.audited, 3);
    assert_eq!(outcome.failed, 0);

    let items = assay_core::audit::read_items(&format!("{out}/items.jsonl")).unwrap();
    assert_eq!(items.len(), 3);
    // catalog 模式：声明 = 全量表头(6)，实际 = 该行非空列 → 空部门/空周期的缺列可被检出。
    let a2 = items.iter().find(|d| d.id == "A2").unwrap();
    assert_eq!(a2.declared_cols, 6);
    assert!(
        a2.missing_fields.iter().any(|f| f == "dept"),
        "空部门应进 missing_fields: {:?}",
        a2.missing_fields
    );
    let a3 = items.iter().find(|d| d.id == "A3").unwrap();
    assert!(
        a3.missing_fields.iter().any(|f| f == "cycle"),
        "空周期应进 missing_fields: {:?}",
        a3.missing_fields
    );
    // desc 映射命中 summary 列，说明长度取自该列。
    let a1 = items.iter().find(|d| d.id == "A1").unwrap();
    assert_eq!(
        a1.desc_len,
        "这是一段足够长的说明文字用于体检".chars().count()
    );

    let summary = aggregate::aggregate(
        &format!("{out}/items.jsonl"),
        &format!("{out}/catalog_snapshot.json"),
        &out,
    )
    .unwrap();
    // 同口径：audited == items 条数 == summary 里的 audited。
    assert_eq!(summary["audited"], 3);

    let dest = format!("{out}/reports");
    let rendered =
        assay_core::single::render_top(&items, 10, &out, &dest, &HashMap::new()).unwrap();
    assert_eq!(rendered.written, 3, "报告份数必须等于体检条数");

    let _ = std::fs::remove_dir_all(&dir);
}
