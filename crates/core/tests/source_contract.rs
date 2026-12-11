//! `CatalogSource` 适配器契约测试套件。
//!
//! 为什么要有这一层：以前每个适配器各写各的单测，假平台（fixture）能过，
//! 真平台换个 JSON 形状就在下游崩。契约应该只有一套断言，所有实现共用——
//! 新适配器只要在 [`sources`] 里加一行，就自动被这套断言检查一遍。
//!
//! ## 契约覆盖的性质
//!
//! 1. 不 panic：任何公开方法对注册过的 id 都不许炸；
//! 2. 目录 id 非空、无前后空白、互不重复；
//! 3. 分页拼接 == 全量目录，不重不漏；`catalog_all` 两次结果一致；
//! 4. `meta().columns` / `declared_fields()` 的字段名非空、无前后空白；
//! 5. `declared_fields()` 缺失时调用方能安全回退到 `meta().columns`；
//! 6. `declared_origin()` 只能是三个已知取值之一；
//! 7. 同一方法连续两次调用结果一致（幂等 / 确定性）；
//! 8. `rows_from_raw(preview_raw())` 与 `rows()` 同源（D20 的入口级保证）；
//! 9. 坏字节必须报错，不能悄悄返回空表（空表会被下游读成「平台没给样例」）；
//! 10. 每条都能交代证据出处：`detail_request` / `preview_request` 必须有，
//!     方法只能是 GET/POST，地址必须是绝对地址，且不许带 key（D79）。
//! 11. 源类型如实声明：本地文件源（fixture / news / csv）必须报 `local-file`，
//!     在线源报 `remote-api`——分流错了不会报错，只会让聚合阶段把「条目没带时间
//!     字段」归因成「目录接口降级」。
//!
//! ## 网络适配器怎么跑
//!
//! `Client`（浙江）和 `HzdataSource`（赛事 hzdata）的 `BASE` 是写死的 `const`，
//! crate 也没有可注入的 transport，测试里没法把 HTTP 指到本地。这里用
//! [`OfflineWrap`] 保留**真实适配器**，把它的离线解析入口（`rows_from_raw`、
//! `declared_fields`、`declared_origin`）原样接出来，目录与 detail/preview 字节
//! 用本地样本代替网络响应。于是契约检查的仍是适配器自己的解析代码，
//! 而不是另写一份假实现。已知边界：这两个适配器的**目录分页解析**是私有函数，
//! 契约只能验证外壳的分页口径，不能验证它们各自的 `parse_catalog_page`——
//! 那部分由 `hzdata_source` / `api` 的模块内单测覆盖。

use assay_core::api::{CatalogSource, Client, DatasetMeta, DeclaredOrigin, SourceKind};
use assay_core::csv_source::{CsvMapping, CsvMode, CsvSource};
use assay_core::fixture_source::FixtureSource;
use assay_core::hzdata_source::HzdataSource;
use assay_core::model::{CatalogRecord, EvidenceRequest};
use assay_core::news_source::NewsSource;
use assay_core::Result;
use std::collections::BTreeSet;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    // CARGO_MANIFEST_DIR = crates/core
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("仓库根目录")
}

/// 一个待检源 + 它保证能取到的 id。
struct SourceCase {
    /// 失败信息里用，便于定位是哪个源挂了。
    name: &'static str,
    src: Box<dyn CatalogSource>,
    known_ids: Vec<String>,
    /// 这个源读的是本地文件还是在线接口。契约要逐源核对声明是否如实，
    /// 所以期望值写在这里而不是从源自己反推。
    local: bool,
}

/// **新适配器只需在这里加一行。**
///
/// 每个 case 都跑同一套 [`assert_source_contract`]。
fn sources() -> Vec<SourceCase> {
    let root = repo_root();
    vec![
        fixture_case(&root),
        news_case(&root),
        csv_table_case(&root),
        csv_catalog_case(&root),
        zj_case(),
        hzdata_case(),
    ]
}

/// `CsvSource` Table 模式：整份 CSV = 一个数据集（本地文件源，非网络）。
fn csv_table_case(root: &Path) -> SourceCase {
    let src = CsvSource::open(
        &root.join("fixtures/csv-table-demo.csv"),
        CsvMode::Table,
        None,
        CsvMapping::default(),
    )
    .expect("CSV table 源必须能打开");
    let known_ids = ids_owned(&src.catalog_all(1).expect("CSV table 目录"));
    SourceCase {
        name: "csv(table)",
        src: Box::new(src),
        known_ids,
        local: true,
    }
}

/// `CsvSource` Catalog 模式：每行 = 一个数据集，列名映射进 CatalogRecord。
fn csv_catalog_case(root: &Path) -> SourceCase {
    let src = CsvSource::open(
        &root.join("fixtures/csv-catalog-demo.csv"),
        CsvMode::Catalog,
        Some("CSV 目录源"),
        CsvMapping {
            id: Some("code".into()),
            name: Some("title".into()),
            dept: Some("dept".into()),
            time: Some("updated".into()),
            cycle: Some("cycle".into()),
            desc: Some("summary".into()),
        },
    )
    .expect("CSV catalog 源必须能打开");
    let known_ids = ids_owned(&src.catalog_all(1).expect("CSV catalog 目录"));
    SourceCase {
        name: "csv(catalog)",
        src: Box::new(src),
        known_ids,
        local: true,
    }
}

fn fixture_case(root: &Path) -> SourceCase {
    let src = FixtureSource::open(&root.join("fixtures/zj-open-camera.json"))
        .expect("fixture 必须能打开（多行真实样例）");
    let known_ids = ids_owned(&src.catalog_all(1).expect("fixture 目录"));
    SourceCase {
        name: "fixture(zj-open-camera)",
        src: Box::new(src),
        known_ids,
        local: true,
    }
}

fn news_case(root: &Path) -> SourceCase {
    let src = NewsSource::open(&root.join("fixtures/qunmind-items.json"))
        .expect("news fixture 必须能打开");
    // id 是 sha256 派生的，不能在源码里写死——从目录里取。
    let known_ids = ids_owned(&src.catalog_all(1).expect("news 目录"));
    SourceCase {
        name: "news(qunmind-items)",
        src: Box::new(src),
        known_ids,
        local: true,
    }
}

/// 浙江平台的详情/样例样本（形状与 `api::preview_rows` 对齐）。
const ZJ_PREVIEW: &str = r#"{
  "result": {
    "hasPreviewData": 1,
    "data": [
      ["编号", "名称", "地区"],
      ["1", "甲", "杭州市"],
      ["2", "乙", "宁波市"]
    ]
  }
}"#;

const ZJ_DETAIL: &str = r#"{
  "result": {
    "hasPreviewData": 1,
    "columnList": [
      {"colNameCn": "编号", "colName": "id"},
      {"colNameCn": "名称", "colName": "name"},
      {"colNameCn": "地区", "colName": "area"}
    ],
    "dopSourceInfo": {"description": "样本说明"}
  }
}"#;

fn zj_case() -> SourceCase {
    let inner: Box<dyn CatalogSource> = Box::new(Client::new());
    let ids = ["zj-sample-1", "zj-sample-2"];
    SourceCase {
        name: "zj(Client, fixture transport)",
        src: Box::new(OfflineWrap::new(inner, &ids, ZJ_PREVIEW, ZJ_DETAIL)),
        known_ids: ids.iter().map(|s| (*s).to_string()).collect(),
        local: false,
    }
}

/// 赛事 hzdata 的详情样本（一次给全 metadata + 样例表，形状见 `hzdata_source`）。
const HZDATA_PREVIEW: &str = r#"{
  "success": true,
  "sourceCode": "S330000TAB0220210528000532",
  "metadata": {"title": "出口通关时长", "description": "一段说明文字"},
  "resource": {
    "preview": {
      "success": true,
      "result": {
        "data": [
          ["序号", "时间区间", "单量", "时长", "地区", "地区编码"],
          ["2", "2020-12", "49977", "2.78", "杭州市", "3301"],
          ["99", "2021-07", "458090", "0.46", "宁波市", "3302"]
        ]
      }
    }
  }
}"#;

fn hzdata_case() -> SourceCase {
    let inner: Box<dyn CatalogSource> = Box::new(HzdataSource::new());
    let ids = ["S330000TAB0220210528000532", "S330000TAB0220210528000533"];
    SourceCase {
        name: "hzdata(HzdataSource, fixture transport)",
        src: Box::new(OfflineWrap::new(
            inner,
            &ids,
            HZDATA_PREVIEW,
            HZDATA_PREVIEW,
        )),
        known_ids: ids.iter().map(|s| (*s).to_string()).collect(),
        local: false,
    }
}

fn ids_owned(recs: &[CatalogRecord]) -> Vec<String> {
    recs.iter().map(|r| r.id.clone()).collect()
}

fn sample_record(id: &str) -> CatalogRecord {
    CatalogRecord {
        id: id.to_string(),
        source_name: format!("样本 {id}"),
        ..Default::default()
    }
}

/// 网络适配器的离线契约外壳。
///
/// 保留真实适配器，只把「取字节」这一步换成本地样本；表格解析仍然走
/// `inner.rows_from_raw`，所以契约检验的是适配器自己的解析逻辑。
struct OfflineWrap {
    inner: Box<dyn CatalogSource>,
    catalog: Vec<CatalogRecord>,
    preview: Vec<u8>,
    detail: Vec<u8>,
}

impl OfflineWrap {
    fn new(inner: Box<dyn CatalogSource>, ids: &[&str], preview: &str, detail: &str) -> Self {
        Self {
            inner,
            catalog: ids.iter().map(|id| sample_record(id)).collect(),
            preview: preview.as_bytes().to_vec(),
            detail: detail.as_bytes().to_vec(),
        }
    }
}

impl CatalogSource for OfflineWrap {
    fn platform(&self) -> &str {
        self.inner.platform()
    }

    fn api_label(&self) -> &'static str {
        self.inner.api_label()
    }

    fn source_kind(&self) -> SourceKind {
        self.inner.source_kind()
    }

    fn catalog_page(&self, current: usize) -> Result<(usize, usize, Vec<CatalogRecord>)> {
        // 与 FixtureSource / NewsSource 同口径：每页 100，越界返回空页。
        const PER_PAGE: usize = 100;
        let total = self.catalog.len();
        let pages = total.div_ceil(PER_PAGE);
        let page = if current == 0 || current > pages {
            Vec::new()
        } else {
            self.catalog
                .iter()
                .skip((current - 1) * PER_PAGE)
                .take(PER_PAGE)
                .cloned()
                .collect()
        };
        Ok((total, pages, page))
    }

    fn catalog_all(&self, _threads: usize) -> Result<Vec<CatalogRecord>> {
        Ok(self.catalog.clone())
    }

    fn meta(&self, _id: &str) -> Result<DatasetMeta> {
        // 表头来自真实适配器的 `rows_from_raw`，不是这里另解析一遍。
        let table = self.inner.rows_from_raw(&self.preview)?;
        Ok(DatasetMeta {
            columns: table.first().cloned().unwrap_or_default(),
            has_preview: !table.is_empty(),
            description_len: 0,
        })
    }

    fn declared_fields(&self, id: &str) -> Option<Vec<String>> {
        self.inner.declared_fields(id)
    }

    fn declared_origin(&self) -> DeclaredOrigin {
        self.inner.declared_origin()
    }

    fn rows(&self, _id: &str, _size: usize) -> Result<Vec<Vec<String>>> {
        self.inner.rows_from_raw(&self.preview)
    }

    fn rows_from_raw(&self, raw: &[u8]) -> Result<Vec<Vec<String>>> {
        self.inner.rows_from_raw(raw)
    }

    fn detail_raw(&self, _id: &str) -> Result<Vec<u8>> {
        Ok(self.detail.clone())
    }

    fn preview_raw(&self, _id: &str, _size: usize) -> Result<Vec<u8>> {
        Ok(self.preview.clone())
    }

    // 出处是**真实适配器**给的：包装器不替它编地址，否则契约验的是包装器。
    fn detail_request(&self, id: &str) -> Option<EvidenceRequest> {
        self.inner.detail_request(id)
    }

    fn preview_request(&self, id: &str, size: usize) -> Option<EvidenceRequest> {
        self.inner.preview_request(id, size)
    }
}

/// 把 panic 变成一条能定位到源与方法的失败信息。
fn no_panic<T>(what: &str, f: impl FnOnce() -> T) -> T {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(v) => v,
        Err(_) => panic!("{what} 发生 panic（契约要求任何输入都不 panic）"),
    }
}

fn ids_of(recs: &[CatalogRecord]) -> Vec<&str> {
    recs.iter().map(|r| r.id.as_str()).collect()
}

/// 每条 `CatalogSource` 实现都必须满足的性质。
///
/// `known_ids` 是该源保证存在、且带样例的 id；契约只对这些 id 做「可取到」的断言，
/// 不要求适配器为任意字符串编造数据。
fn assert_source_contract(src: &dyn CatalogSource, known_ids: &[&str], expect_local: bool) {
    let label = src.platform().to_string();
    let at = |what: &str| format!("[{label}] {what}");
    assert!(
        !known_ids.is_empty(),
        "{}: known_ids 不能为空，否则契约没有任何可检查的样本",
        at("setup")
    );

    // —— 0. 元信息 ——
    assert!(!label.trim().is_empty(), "platform() 不能为空");
    assert_eq!(
        label.as_str(),
        label.trim(),
        "platform() 不能有前后空白: {label:?}"
    );
    assert!(
        !src.api_label().trim().is_empty(),
        "{}: api_label() 不能为空（产物要标注真实接口路径）",
        at("meta")
    );

    // —— 1. declared_origin 只能是三个已知取值 ——
    let origin = src.declared_origin();
    let known = [
        DeclaredOrigin::CatalogCsv,
        DeclaredOrigin::Detail,
        DeclaredOrigin::SampleHeader,
    ];
    assert!(
        known.contains(&origin),
        "{}: declared_origin 越界: {origin:?}",
        at("origin")
    );
    assert!(
        matches!(origin.as_str(), "catalog-csv" | "detail" | "sample-header"),
        "{}: declared_origin 的产物字符串越界: {}",
        at("origin"),
        origin.as_str()
    );

    // —— 2. 目录：不 panic / id 干净唯一 / 分页不重不漏 / 确定性 ——
    let (_total, pages, _first) = no_panic(&at("catalog_page(1)"), || src.catalog_page(1))
        .unwrap_or_else(|e| panic!("{}: catalog_page(1) 失败: {e}", at("catalog")));
    let all = no_panic(&at("catalog_all"), || src.catalog_all(1))
        .unwrap_or_else(|e| panic!("{}: catalog_all 失败: {e}", at("catalog")));
    let all_again = src
        .catalog_all(1)
        .unwrap_or_else(|e| panic!("{}: catalog_all 第二次失败: {e}", at("catalog")));
    assert_eq!(
        ids_of(&all),
        ids_of(&all_again),
        "{}: catalog_all 两次结果不一致（非确定性）",
        at("catalog")
    );

    let mut seen = BTreeSet::new();
    for rec in &all {
        assert!(
            !rec.id.trim().is_empty(),
            "{}: 目录记录 id 为空: {rec:?}",
            at("catalog")
        );
        assert_eq!(
            rec.id.as_str(),
            rec.id.trim(),
            "{}: 目录 id 有前后空白: {:?}",
            at("catalog"),
            rec.id
        );
        assert!(
            seen.insert(rec.id.clone()),
            "{}: 目录 id 重复: {}",
            at("catalog"),
            rec.id
        );
    }
    if pages == 0 {
        assert!(
            all.is_empty(),
            "{}: pages=0 但 catalog_all 非空（分页口径矛盾）",
            at("catalog")
        );
    }

    // 逐页取回，拼接后必须与 catalog_all 完全一致：不重不漏。
    let mut paged: Vec<CatalogRecord> = Vec::new();
    for page in 1..=pages {
        let (_, _, recs) = no_panic(&at("catalog_page"), || src.catalog_page(page))
            .unwrap_or_else(|e| panic!("{}: catalog_page({page}) 失败: {e}", at("pagination")));
        paged.extend(recs);
    }
    assert_eq!(
        ids_of(&paged),
        ids_of(&all),
        "{}: 分页拼接与 catalog_all 不一致（有重复或漏页）",
        at("pagination")
    );

    // —— 3. 逐条样本：meta / declared / rows / 快照 ——
    for id in known_ids {
        assert!(
            seen.contains(*id),
            "{}: known id 不在目录里，调用方无法追溯: {id}",
            at("catalog")
        );

        let meta = no_panic(&at("meta"), || src.meta(id))
            .unwrap_or_else(|e| panic!("{}: meta({id}) 失败: {e}", at("meta")));
        let meta_again = src
            .meta(id)
            .unwrap_or_else(|e| panic!("{}: meta({id}) 第二次失败: {e}", at("meta")));
        assert_eq!(meta, meta_again, "{}: meta({id}) 两次不一致", at("meta"));
        for col in &meta.columns {
            assert!(
                !col.trim().is_empty(),
                "{}: meta.columns 含空字段名（id={id}）",
                at("fields")
            );
            assert_eq!(
                col.as_str(),
                col.trim(),
                "{}: 字段名有前后空白: {col:?}（id={id}）",
                at("fields")
            );
        }

        // 独立声明：给了就必须干净；没给调用方必须能安全回退到 meta.columns。
        let declared = no_panic(&at("declared_fields"), || src.declared_fields(id));
        if let Some(fields) = &declared {
            for field in fields {
                assert!(
                    !field.trim().is_empty(),
                    "{}: declared_fields 含空字段名（id={id}）",
                    at("fields")
                );
                assert_eq!(
                    field.as_str(),
                    field.trim(),
                    "{}: declared_fields 有前后空白: {field:?}（id={id}）",
                    at("fields")
                );
            }
        }
        let effective = declared
            .clone()
            .filter(|fields| !fields.is_empty())
            .unwrap_or_else(|| meta.columns.clone());
        assert!(
            !effective.is_empty(),
            "{}: declared_fields 缺失且 meta.columns 也为空，调用方无法安全回退（id={id}）",
            at("fields")
        );

        // 样例表：非 panic、确定性、有表头。
        let rows = no_panic(&at("rows"), || src.rows(id, 10))
            .unwrap_or_else(|e| panic!("{}: rows({id}) 失败: {e}", at("rows")));
        let rows_again = src
            .rows(id, 10)
            .unwrap_or_else(|e| panic!("{}: rows({id}) 第二次失败: {e}", at("rows")));
        assert_eq!(rows, rows_again, "{}: rows({id}) 两次不一致", at("rows"));
        assert!(
            !rows.is_empty(),
            "{}: rows({id}) 返回空表（空表会被读成「平台没给样例」）",
            at("rows")
        );
        assert!(!rows[0].is_empty(), "{}: rows({id}) 表头为空", at("rows"));

        // 两份原始字节都要非空——证据包对它们算哈希。
        let detail = src
            .detail_raw(id)
            .unwrap_or_else(|e| panic!("{}: detail_raw({id}) 失败: {e}", at("raw")));
        assert!(!detail.is_empty(), "{}: detail_raw({id}) 为空", at("raw"));
        let preview = src
            .preview_raw(id, 10)
            .unwrap_or_else(|e| panic!("{}: preview_raw({id}) 失败: {e}", at("raw")));
        assert!(!preview.is_empty(), "{}: preview_raw({id}) 为空", at("raw"));

        // D20 的入口级保证：存证字节解析出的表必须等于实时表格。
        let from_raw = no_panic(&at("rows_from_raw"), || src.rows_from_raw(&preview))
            .unwrap_or_else(|e| {
                panic!(
                    "{}: rows_from_raw(preview_raw({id})) 失败: {e}",
                    at("snapshot")
                )
            });
        let from_raw_again = src
            .rows_from_raw(&preview)
            .unwrap_or_else(|e| panic!("{}: rows_from_raw 第二次失败: {e}", at("snapshot")));
        assert_eq!(
            from_raw,
            from_raw_again,
            "{}: rows_from_raw({id}) 两次不一致",
            at("snapshot")
        );
        assert_eq!(
            from_raw,
            rows,
            "{}: rows 与 rows_from_raw(preview_raw) 分叉（id={id}）——证明会证错东西",
            at("snapshot")
        );
    }

    // —— 4. 证据出处：每条都要能回答「从哪来」——
    //
    // 缺一项就不该存证（`evidence::capture_one` 会拒绝），所以契约在这里先拦住：
    // 适配器不交代出处，跑批到证据阶段才发现，代价是整轮抓取白跑。
    for id in known_ids {
        let url_of = |what: &str, req: Option<EvidenceRequest>| {
            let req = req.unwrap_or_else(|| {
                panic!("{}: {what}({id}) 没有缩出处（返回 None）", at("provenance"))
            });
            assert!(
                matches!(req.method.as_str(), "GET" | "POST"),
                "{}: {what} 的方法只能是 GET/POST，实际是 {}",
                at("provenance"),
                req.method
            );
            let absolute = ["http://", "https://", "fixture://", "csv://"]
                .iter()
                .any(|p| req.url.starts_with(p));
            assert!(
                absolute,
                "{}: {what} 的地址不是绝对地址: {}",
                at("provenance"),
                req.url
            );
            let lower = req.url.to_lowercase();
            for secret in ["key=", "apikey", "token=", "secret", "password"] {
                assert!(
                    !lower.contains(secret),
                    "{}: {what} 的地址里带了 `{secret}`——key 不许进产物: {}",
                    at("provenance"),
                    req.url
                );
            }
            if req.method == "POST" {
                assert!(
                    req.body.is_some(),
                    "{}: {what} 是 POST，却没记请求体——复核方照着发会拿到另一份响应",
                    at("provenance")
                );
            }
            req.url
        };

        let detail_url = url_of("detail_request", src.detail_request(id));
        let preview_url = url_of("preview_request", src.preview_request(id, 10));
        assert!(
            !detail_url.trim().is_empty() && !preview_url.trim().is_empty(),
            "{}: {id} 的请求地址不能是空串",
            at("provenance")
        );
    }

    // —— 5. 坏字节必须报错，不能伪装成空表 ——
    assert!(
        src.rows_from_raw(b"not a json document").is_err(),
        "{}: 坏字节必须返回 Err，不能悄悄给空表",
        at("snapshot")
    );

    // —— 6. 源类型必须如实声明 ——
    //
    // 分流错了不会报错，只会让聚合阶段把「条目没带时间字段」归因成「目录接口降级」，
    // 读者去查一个不存在的接口。期望值由 case 给，不由源自己反推。
    let kind = src.source_kind();
    let expect = if expect_local {
        SourceKind::LocalFile
    } else {
        SourceKind::RemoteApi
    };
    assert_eq!(
        kind,
        expect,
        "{}: source_kind 声明与实际不符（本地文件源必须报 local-file）",
        at("kind")
    );
    assert!(
        matches!(kind.as_str(), "remote-api" | "local-file"),
        "{}: source_kind 的产物字符串越界: {}",
        at("kind"),
        kind.as_str()
    );
}

/// 所有注册源共用同一套断言。
///
/// 刻意**不让第一个失败的源打断后面三个**：一次跑完收集全部失败，末尾统一点名。
/// 否则修好 fixture 才发现网络适配器也违约，等于每次只能前进一个源；
/// 而「只检查了一部分就报绿」正是本项目最忌讳的那种假绿。
#[test]
fn every_registered_source_satisfies_the_contract() {
    let cases = sources();
    let total = cases.len();
    assert!(total >= 2, "至少要有两个源，单源契约等于没验抽象");

    let mut failures: Vec<String> = Vec::new();
    let mut passed: Vec<&str> = Vec::new();

    for case in &cases {
        let ids: Vec<&str> = case.known_ids.iter().map(String::as_str).collect();
        eprintln!("契约检查: {} → {}", case.name, case.src.platform());
        // 把 panic 消息接出来，避免每个失败都在 stderr 里打一遍栈。
        let hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            assert_source_contract(case.src.as_ref(), &ids, case.local);
        }));
        std::panic::set_hook(hook);
        match outcome {
            Ok(()) => passed.push(case.name),
            Err(payload) => {
                let msg = payload
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_string()))
                    .unwrap_or_else(|| "（无消息的 panic）".to_string());
                failures.push(format!("{}: {msg}", case.name));
            }
        }
    }

    eprintln!("契约结果: 通过 {} / {total}", passed.len());
    assert!(
        failures.is_empty(),
        "{} 个源里有 {} 个违约：\n  - {}",
        total,
        failures.len(),
        failures.join("\n  - ")
    );
    assert_eq!(
        passed.len(),
        total,
        "有源既没通过也没报错——契约漏跑了某个源"
    );
}
