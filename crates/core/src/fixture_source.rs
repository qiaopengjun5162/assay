//! 通用 JSON 数据源适配器（参考实现）。
//!
//! 这一层回答一个问题：`assay` 的内核（`audit` / `evidence` / `proof`）到底能不能
//! 脱离浙江平台跑？答案是能——内核只依赖 [`CatalogSource`] 这个平台无关的接口，
//! 本模块就是第二个实现：从一个本地 JSON 文件读条目，不触网、不碰冻结产物。
//!
//! 设计意图不是「再做一个玩具」，而是把「换数据源」这件事缩到最小：
//! - 赛前：证明同一套内核能查非浙江的数据，`just reuse-demo` 可现场复现；
//! - 赛后：把 `open()` 里读文件换成拉真实日报/新闻源，其余代码一行不用改。
//!
//! ## 字段映射（以公众号日报条目为例）
//!
//! 一个新闻条目被当成一个「数据集」来体检：
//! - `declaredColumns` = 日报模板承诺的字段（标题/来源/链接/摘要/作者/时间/分类）
//! - 条目里**实际非空**的字段 = 样例表头
//! - 两者差集 → `missingFields` / `extraFields`（字段对不上）
//! - `publishedAt` → 目录记录的 `updateTime`，直接复用超期/停更检查
//! - `summary` 字数 → `descriptionLen`（说明是否认真写）
//!
//! 于是「日报声称每条都有摘要和作者，某源实际只给了标题和链接」这种货不对板，
//! 用的是和 24,322 个政府数据集完全同一套检查，不是另写一套。

use crate::api::{CatalogSource, DatasetMeta, SourceKind};
use crate::model::{CatalogRecord, EvidenceRequest};
use crate::{Error, Result};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// fixture 文件格式。字段用 camelCase，和仓库现有产物口径一致。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FixtureFile {
    platform: String,
    /// 模板声明的字段全集（顺序保留，用于 missingFields 的对齐）
    declared_columns: Vec<String>,
    /// 声明的更新周期（可选），如「按日」「每日」
    #[serde(default)]
    cycle: Option<String>,
    items: Vec<Value>,
}

/// 从本地 JSON 文件读的只读数据源。
///
/// 全部字段在 `open()` 时一次性读入内存，之后只读；`Value` / `BTreeMap` 本身
/// 是 `Send + Sync`，所以不需要加锁就能满足 trait 的约束。
pub struct FixtureSource {
    // 平台名来自运行时的 fixture 文件，按值持有，随 source 一起释放。
    // 不再需要 Box::leak——trait 的 platform() 已改为借用 &self。
    platform: String,
    declared: Vec<String>,
    by_id: BTreeMap<String, Value>,
    catalog: Vec<CatalogRecord>,
    /// 这份 fixture 是从哪个文件读来的。证据里的请求地址指回它——
    /// 本地源没有 HTTP 接口，出处就是磁盘上那一份（`fixture://` 不是装饰）。
    origin: String,
}

impl FixtureSource {
    /// 从一个 JSON fixture 构造数据源。
    ///
    /// 文件格式见模块文档；`items[].id` 必须唯一且非空，重复会让证据覆盖。
    pub fn open(path: &Path) -> Result<Self> {
        let text = fs::read_to_string(path)
            .map_err(|e| Error::Other(format!("读取 fixture {}: {e}", path.display())))?;
        let f: FixtureFile = serde_json::from_str(&text)
            .map_err(|e| Error::Other(format!("fixture 不是合法 JSON: {e}")))?;
        if f.declared_columns.is_empty() {
            return Err(Error::Other("fixture 的 declaredColumns 不能为空".into()));
        }
        let mut by_id = BTreeMap::new();
        let mut catalog = Vec::with_capacity(f.items.len());
        for item in &f.items {
            let id = item["id"].as_str().unwrap_or("").to_string();
            if id.is_empty() {
                return Err(Error::Other("fixture 有条目缺 id".into()));
            }
            if by_id.insert(id.clone(), item.clone()).is_some() {
                return Err(Error::Other(format!("fixture 的 id 重复: {id}")));
            }
            // 新闻条目的字段映射成目录记录：这几个字段正好覆盖聚合阶段要用的量。
            catalog.push(CatalogRecord {
                id,
                source_name: item["title"].as_str().unwrap_or("").to_string(),
                private_dept: item["source"].as_str().map(str::to_string),
                open_type: None,
                // 声明周期进 updateCycle → 停更检查（STOPPED 集合）能复用
                update_cycle: f.cycle.clone(),
                // publishedAt 进 updateTime → 超期检查（lagDays）能复用
                update_time: item["publishedAt"].as_str().map(str::to_string),
                data_size: None,
                area_type: None,
                region_id: None,
            });
        }

        Ok(Self {
            platform: f.platform,
            declared: f.declared_columns,
            by_id,
            catalog,
            origin: path.display().to_string(),
        })
    }

    /// 一条条目 → 样例表格。两种形状，共用同一把尺子：
    ///
    /// 1. item 带 `rows`（`[[表头],[行1],...]`，真实数据集的完整样例）：优先原样返回。
    ///    这才能表达「声明 7 字段、样例 5 行」这类真实数据结构——旧的单行语义做不到。
    /// 2. 旧的新闻条目：第一行是「实际非空」的字段，第二行是值。
    ///
    /// 关键点：表头**不是**声明字段全集，而是样例真正给了的字段。
    /// 这样 audit 算 `missingFields` 时才能发现「模板说有、实际没给」。
    fn table(&self, item: &Value) -> Vec<Vec<String>> {
        // 真实数据集：item 自带完整样例表。格式不合法时退回单行语义，
        // 不让一份坏 fixture 把整条链路打断（audit 会把空表记成无样例）。
        if let Some(rows) = item.get("rows").and_then(|v| v.as_array()) {
            if !rows.is_empty() && rows.iter().all(|r| r.is_array()) {
                return rows
                    .iter()
                    .map(|row| {
                        row.as_array()
                            .unwrap()
                            .iter()
                            .map(|c| match c {
                                Value::String(s) => s.clone(),
                                Value::Null => String::new(),
                                other => other.to_string(),
                            })
                            .collect()
                    })
                    .collect();
            }
        }
        let mut header = Vec::new();
        let mut values = Vec::new();
        for col in &self.declared {
            let v = &item[col];
            let non_empty = match v {
                Value::Null => false,
                Value::String(s) => !s.trim().is_empty(),
                _ => true,
            };
            if non_empty {
                header.push(col.clone());
                values.push(match v {
                    Value::String(s) => s.clone(),
                    Value::Null => String::new(),
                    other => other.to_string(),
                });
            }
        }
        vec![header, values]
    }

    fn item(&self, id: &str) -> Result<&Value> {
        self.by_id
            .get(id)
            .ok_or_else(|| Error::Other(format!("fixture 里没有 id: {id}")))
    }
}

impl CatalogSource for FixtureSource {
    fn platform(&self) -> &str {
        &self.platform
    }

    fn api_label(&self) -> &'static str {
        "本地 fixture（非在线接口）"
    }

    fn source_kind(&self) -> SourceKind {
        SourceKind::LocalFile
    }

    fn catalog_page(&self, current: usize) -> Result<(usize, usize, Vec<CatalogRecord>)> {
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

    fn meta(&self, id: &str) -> Result<DatasetMeta> {
        let item = self.item(id)?;
        let summary = item["summary"].as_str().unwrap_or("");
        Ok(DatasetMeta {
            columns: self.declared.clone(),
            has_preview: true,
            description_len: summary.chars().count(),
        })
    }

    fn rows(&self, id: &str, _size: usize) -> Result<Vec<Vec<String>>> {
        Ok(self.table(self.item(id)?))
    }

    /// 从已存证的原始字节解析表格——证明必须针对快照，不能重新读 fixture。
    /// `preview_raw` 存的就是 `{"columns":[...],"rows":[[...]]}`，和这里对称；
    /// 编解码统一走 [`crate::raw_table`]，与新闻源共用同一份格式契约。
    fn rows_from_raw(&self, raw: &[u8]) -> Result<Vec<Vec<String>>> {
        crate::raw_table::parse(raw, "fixture")
    }

    fn detail_raw(&self, id: &str) -> Result<Vec<u8>> {
        Ok(serde_json::to_vec(self.item(id)?)?)
    }

    fn preview_raw(&self, id: &str, _size: usize) -> Result<Vec<u8>> {
        crate::raw_table::encode(&self.table(self.item(id)?))
    }

    fn detail_request(&self, id: &str) -> Option<EvidenceRequest> {
        Some(EvidenceRequest {
            method: "GET".into(),
            url: format!("fixture://{}#{id}", self.origin),
            body: None,
        })
    }

    /// 样例也是从同一份 fixture 派生的，没有第二个请求。
    fn preview_request(&self, id: &str, _size: usize) -> Option<EvidenceRequest> {
        self.detail_request(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_fixture(tag: &str, body: &str) -> crate::testtmp::TmpFile {
        let f = crate::testtmp::TmpFile::new(&format!("fixture-{tag}"), "fixture.json");
        f.write_str(body);
        f
    }

    const SAMPLE: &str = r#"{
        "platform": "公众号日报·AI 新闻条目",
        "declaredColumns": ["title", "source", "url", "summary", "author", "publishedAt", "category"],
        "cycle": "按日",
        "items": [
            {"id": "n1", "title": "完整条目", "source": "36氪", "url": "https://a", "summary": "一段摘要", "author": "张三", "publishedAt": "2026-11-13", "category": "AI"},
            {"id": "n2", "title": "缺字段条目", "source": "某站", "url": "https://b", "publishedAt": "2025-03-01"}
        ]
    }"#;

    #[test]
    fn maps_news_item_to_catalog_record() {
        let src = FixtureSource::open(&write_fixture("map", SAMPLE)).unwrap();
        assert_eq!(src.platform(), "公众号日报·AI 新闻条目");
        let (total, pages, page) = src.catalog_page(1).unwrap();
        assert_eq!((total, pages), (2, 1));
        assert_eq!(page[0].source_name, "完整条目");
        assert_eq!(page[0].private_dept.as_deref(), Some("36氪"));
        assert_eq!(page[0].update_time.as_deref(), Some("2026-11-13"));
        assert_eq!(page[0].update_cycle.as_deref(), Some("按日"));
    }

    #[test]
    fn actual_header_drops_missing_fields() {
        let src = FixtureSource::open(&write_fixture("hdr", SAMPLE)).unwrap();
        let full = src.rows("n1", 10).unwrap();
        assert_eq!(full[0].len(), 7, "字段齐全的条目表头 7 列");
        let thin = src.rows("n2", 10).unwrap();
        assert_eq!(thin[0], vec!["title", "source", "url", "publishedAt"]);
        assert!(
            !thin[0].contains(&"summary".to_string()),
            "缺的字段不进表头"
        );
    }

    #[test]
    fn meta_uses_declared_columns_and_summary_len() {
        let src = FixtureSource::open(&write_fixture("meta", SAMPLE)).unwrap();
        let m = src.meta("n1").unwrap();
        assert_eq!(m.columns.len(), 7, "声明字段是全量模板");
        assert_eq!(m.description_len, 4, "摘要字数");
        assert!(m.has_preview);
    }

    #[test]
    fn raw_snapshot_roundtrips_to_same_table() {
        let src = FixtureSource::open(&write_fixture("raw", SAMPLE)).unwrap();
        let fresh = src.rows("n2", 10).unwrap();
        let from_raw = src
            .rows_from_raw(&src.preview_raw("n2", 10).unwrap())
            .unwrap();
        assert_eq!(fresh, from_raw, "证明针对的快照必须与实时表格一致");
    }

    #[test]
    fn multi_row_sample_keeps_every_row_and_header() {
        // 真实数据集形状：声明 7 字段，样例表带表头 + 4 行数据。
        // 尺子必须逐格保留——旧的单行语义会把 4 行压成 1 行，空值率/整列空全失真。
        let body = r#"{
            "platform": "浙江省公共数据开放平台",
            "declaredColumns": ["经度", "纬度", "编号", "AI摄像名称"],
            "cycle": "999",
            "items": [{
                "id": "cam-1",
                "title": "市归集_AI摄像头信息",
                "rows": [
                    ["经度", "纬度", "编号", "AI摄像名称"],
                    ["120.21", "30.21", "39", "建设河缤纷街北"],
                    ["120.22", "30.20", "", "风情河滨和路南"],
                    ["120.23", "30.20", "29", ""]
                ]
            }]
        }"#;
        let src = FixtureSource::open(&write_fixture("multirow", body)).unwrap();
        let table = src.rows("cam-1", 10).unwrap();
        assert_eq!(table.len(), 4, "表头 1 行 + 数据 3 行，一行都不能丢");
        assert_eq!(table[0].len(), 4, "表头 4 列");
        assert_eq!(table[2][2], "", "空值要保留成空串，供空值率统计");
        // 编解码往返必须与实时表格一致，证据/证明才针对同一快照
        let from_raw = src
            .rows_from_raw(&src.preview_raw("cam-1", 10).unwrap())
            .unwrap();
        assert_eq!(table, from_raw, "多行快照必须能原样往返");
    }

    #[test]
    fn malformed_rows_falls_back_to_single_row() {
        // rows 形状不合法时退回旧语义，不让一份坏 fixture 打断整条链路。
        let body = r#"{
            "platform": "测试",
            "declaredColumns": ["a", "b"],
            "items": [{"id": "x", "a": "v", "rows": ["not", "a", "table"]}]
        }"#;
        let src = FixtureSource::open(&write_fixture("badrows", body)).unwrap();
        let table = src.rows("x", 10).unwrap();
        assert_eq!(table, vec![vec!["a"], vec!["v"]], "退回单行语义");
    }

    #[test]
    fn multiple_sources_keep_their_own_runtime_platform_name() {
        // 服务化场景：同一进程里可能同时持有多份数据源，平台名各不相同。
        // platform() 借用 &self，所以每份 source 的名字按值持有、互不覆盖；
        // 旧的 Box::leak 方案虽也能返回不同值，但每构造一份就永久泄漏一份。
        let a_body = SAMPLE.replace("公众号日报·AI 新闻条目", "源 A");
        let b_body = SAMPLE.replace("公众号日报·AI 新闻条目", "源 B");
        let a = FixtureSource::open(&write_fixture("plat-a", &a_body)).unwrap();
        assert_eq!(a.platform(), "源 A");
        {
            let b = FixtureSource::open(&write_fixture("plat-b", &b_body)).unwrap();
            assert_eq!(b.platform(), "源 B");
            assert_eq!(a.platform(), "源 A", "新 source 不能盖掉旧 source 的平台名");
        }
        assert_eq!(a.platform(), "源 A", "另一份 source 释放后本份仍可读");
    }

    #[test]
    fn rejects_empty_declared_and_duplicate_id() {
        let empty = r#"{"platform":"x","declaredColumns":[],"items":[]}"#;
        assert!(FixtureSource::open(&write_fixture("empty", empty)).is_err());
        let dup = r#"{"platform":"x","declaredColumns":["a"],"items":[
            {"id":"same"},{"id":"same"}]}"#;
        assert!(FixtureSource::open(&write_fixture("dup", dup)).is_err());
    }
}
