//! 赛事受限数据接口（`hzdata.coze.site`）适配器。
//!
//! 这是第三个 [`CatalogSource`] 实现，和浙江开放平台、本地 fixture 平级：
//! 内核（`audit` / `evidence` / `proof`）不认识这个平台的任何字段，
//! 平台形状的知识全部收在本文件里。换源只改 `--source`，尺子不动。
//!
//! ## 两个入口，共用一套解析
//!
//! - `GET /api/tables?page=N&size=100` → 目录分页（`total=23,897`，`pages=239`）
//! - `GET /api/tables/{sourceCode}` → 单条详情，一次给全 `metadata` +
//!   `resource.preview.result.data`（第一行表头，其后数据行）
//!
//! C 的「按 ID 单取」就是 B 适配器的详情入口，不另写一套。
//!
//! ## 存证纪律
//!
//! `detail_raw` / `preview_raw` 返回 **HTTP 原始响应字节**，不经二次序列化——
//! 证据封条对这串字节算哈希。`rows_from_raw` 从同一串字节解析回表格，
//! 保证「体检的表格」和「证明针对的快照」逐字同源。
//!
//! ## 已知边界（诚实标注）
//!
//! 该接口不提供独立于样例的「声明字段」清单（`columnList`），
//! 故 `meta().columns` 取样例表头；字段一致性检查（声明 vs 实际）
//! 在此源上退化为恒真。这是接口的数据边界，不是尺子的缺陷——
//! 空值率、规则命中、证据封条、证明复核全部照常工作。

use crate::api::{CatalogSource, DatasetMeta, DeclaredOrigin};
use crate::model::{CatalogRecord, EvidenceRequest};
use crate::{Error, Result};
use serde_json::Value;
use std::io::Read;
use std::time::Duration;

/// 赛事接口根地址（比赛阶段唯一在线源；不另接浙江公共平台）。
pub const BASE: &str = "https://hzdata.coze.site";
const TIMEOUT: Duration = Duration::from_secs(30);
const PER_PAGE: usize = 100;

/// 赛事受限数据接口数据源。
pub struct HzdataSource {
    agent: ureq::Agent,
    /// 外部目录导出的字段清单（`sourceCode → 字段名`）。
    ///
    /// 赛事详情接口没有 `columnList`，`meta()` 只能取样例表头当声明，导致
    /// 「声明 vs 实际」退化成重言式。CSV 给了就用它当独立声明；没给就保持
    /// 旧行为（并在产物里标明声明来自样例表头）。
    declared: Option<std::collections::BTreeMap<String, Vec<String>>>,
}

impl Default for HzdataSource {
    fn default() -> Self {
        Self::new()
    }
}

impl HzdataSource {
    pub fn new() -> Self {
        let agent = ureq::AgentBuilder::new()
            .timeout(TIMEOUT)
            .user_agent("Mozilla/5.0 assay/0.2")
            .build();
        Self {
            agent,
            declared: None,
        }
    }

    /// 挂上外部字段清单：`sourceCode → 字段名`。
    ///
    /// 只影响「声明」取自哪里，不改判定逻辑——`fires_core` 仍然是同一个纯函数。
    #[must_use]
    pub fn with_declared(
        mut self,
        declared: std::collections::BTreeMap<String, Vec<String>>,
    ) -> Self {
        self.declared = Some(declared);
        self
    }

    /// GET 原始响应字节。失败重试 3 次，避免现场网络抖动误判整批失败。
    fn get_raw(&self, path: &str) -> Result<Vec<u8>> {
        let url = format!("{BASE}{path}");
        let mut last = String::from("未知错误");
        for attempt in 0..3 {
            match self.agent.get(&url).call() {
                Ok(resp) => {
                    let mut buf = Vec::new();
                    let mut reader = resp.into_reader();
                    match reader.read_to_end(&mut buf) {
                        Ok(_) => return Ok(buf),
                        Err(e) => last = format!("读取失败: {e}"),
                    }
                }
                Err(e) => last = format!("HTTP 失败: {e}"),
            }
            std::thread::sleep(Duration::from_millis(300 * (attempt + 1) as u64));
        }
        Err(Error::Http(format!("{path}: {last}")))
    }

    fn get_json(&self, path: &str) -> Result<Value> {
        let raw = self.get_raw(path)?;
        serde_json::from_slice(&raw).map_err(|e| Error::Other(format!("{path} 不是合法 JSON: {e}")))
    }

    /// B 入口：目录分页（`current` 从 1 起）。
    pub fn catalog_page(&self, current: usize) -> Result<(usize, usize, Vec<CatalogRecord>)> {
        let v = self.get_json(&format!("/api/tables?page={current}&size={PER_PAGE}"))?;
        Ok(parse_catalog_page(&v))
    }

    /// B 全量目录：首页已在手，其余页并行补；缺任何一页整批作废，
    /// 绝不静默 flatten 出一份「看着完整」的缺页目录（与浙江客户端同纪律）。
    pub fn catalog_all(&self, threads: usize) -> Result<Vec<CatalogRecord>> {
        let (total, pages, first) = self.catalog_page(1)?;
        let mut slots = crate::util::parallel_fill(1, pages, threads, |p| {
            self.catalog_page(p + 1).ok().map(|(_, _, recs)| recs)
        });
        if pages > 0 {
            slots[0] = Some(first);
        }
        assemble_catalog_pages(slots, total)
    }

    fn detail_json(&self, id: &str) -> Result<Value> {
        self.get_json(&format!("/api/tables/{id}"))
    }
}

impl CatalogSource for HzdataSource {
    fn platform(&self) -> &str {
        "赛事受限开放数据（hzdata）"
    }

    fn api_label(&self) -> &'static str {
        "https://hzdata.coze.site/api/tables?page=N&size=100, /api/tables/{sourceCode}"
    }

    fn catalog_page(&self, current: usize) -> Result<(usize, usize, Vec<CatalogRecord>)> {
        HzdataSource::catalog_page(self, current)
    }

    fn catalog_all(&self, threads: usize) -> Result<Vec<CatalogRecord>> {
        HzdataSource::catalog_all(self, threads)
    }

    fn meta(&self, id: &str) -> Result<DatasetMeta> {
        Ok(meta_from_detail(&self.detail_json(id)?))
    }

    fn declared_fields(&self, id: &str) -> Option<Vec<String>> {
        self.declared.as_ref()?.get(id).cloned()
    }

    fn declared_origin(&self) -> DeclaredOrigin {
        DeclaredOrigin::SampleHeader
    }

    fn rows(&self, id: &str, _size: usize) -> Result<Vec<Vec<String>>> {
        Ok(preview_rows(&self.detail_json(id)?))
    }

    /// 从已存证的原始 HTTP 响应字节解析表格——证明针对快照，不重抓。
    fn rows_from_raw(&self, raw: &[u8]) -> Result<Vec<Vec<String>>> {
        let v: Value = serde_json::from_slice(raw)
            .map_err(|e| Error::Other(format!("hzdata 快照不是合法 JSON: {e}")))?;
        Ok(preview_rows(&v))
    }

    fn detail_raw(&self, id: &str) -> Result<Vec<u8>> {
        self.get_raw(&format!("/api/tables/{id}"))
    }

    fn preview_raw(&self, id: &str, _size: usize) -> Result<Vec<u8>> {
        // hzdata 一个响应就给了 metadata + 样例表，与 detail_raw 同源。
        self.get_raw(&format!("/api/tables/{id}"))
    }

    fn detail_request(&self, id: &str) -> Option<EvidenceRequest> {
        Some(EvidenceRequest {
            method: "GET".into(),
            url: format!("{BASE}/api/tables/{id}"),
            body: None,
        })
    }

    /// 与 `detail_request` 同址：这个平台的详情响应和样例响应是同一个接口。
    /// 照实写同一个地址，比编一个 `/preview` 更像话。
    fn preview_request(&self, id: &str, _size: usize) -> Option<EvidenceRequest> {
        self.detail_request(id)
    }
}

/// 目录页解析（纯函数）。分页字段缺失按 0，单条形状不对就跳过，
/// 不把整页 100 条一起丢掉——平台脏数据是常态。
fn parse_catalog_page(v: &Value) -> (usize, usize, Vec<CatalogRecord>) {
    let total = v["total"].as_u64().unwrap_or(0) as usize;
    let pages = v["pages"].as_u64().unwrap_or(0) as usize;
    let recs: Vec<CatalogRecord> = v["records"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|r| {
                    let id = r["sourceCode"].as_str()?;
                    Some(CatalogRecord {
                        id: id.to_string(),
                        source_name: r["title"].as_str().unwrap_or("").to_string(),
                        private_dept: r["provider"].as_str().map(str::to_string),
                        open_type: r["openType"].as_str().map(str::to_string),
                        // 目录里的 updateCycle 原样透传（含 "-1" 表示不更新），
                        // 停更判断交给规则层，不在适配器里擅自解释。
                        update_cycle: r["updateCycle"].as_str().map(str::to_string),
                        data_size: None,
                        area_type: r["areaType"].as_str().map(str::to_string),
                        // 目录没有最后更新时间字段（抓取时间在详情里），
                        // 这里留空，超期检查在该源上自然跳过，不拿 crawlTime 冒充。
                        update_time: None,
                        region_id: r["regionName"].as_str().map(str::to_string),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    (total, pages, recs)
}

/// 缺页即整批作废（纯函数，单测可构造「第 2 页没抓到」）。
fn assemble_catalog_pages(
    slots: Vec<Option<Vec<CatalogRecord>>>,
    declared_total: usize,
) -> Result<Vec<CatalogRecord>> {
    let missing: Vec<usize> = slots
        .iter()
        .enumerate()
        .filter_map(|(i, slot)| slot.is_none().then_some(i + 1))
        .collect();
    if !missing.is_empty() {
        return Err(Error::Other(format!(
            "目录缺 {} 页（第 {} 页）：整批作废，别拿这份目录跑体检",
            missing.len(),
            missing
                .iter()
                .map(usize::to_string)
                .collect::<Vec<_>>()
                .join("、")
        )));
    }
    let mut out = Vec::with_capacity(declared_total);
    for recs in slots.into_iter().flatten() {
        out.extend(recs);
    }
    Ok(out)
}

/// 详情响应 → 归一化元信息（纯函数）。
///
/// 接口没有独立 `columnList`，声明字段取样例表头（边界见模块文档）。
/// 说明字数取 `metadata.description`，与其余源口径一致。
fn meta_from_detail(v: &Value) -> DatasetMeta {
    let data = &v["resource"]["preview"]["result"]["data"];
    let columns: Vec<String> = data
        .as_array()
        .and_then(|a| a.first())
        .map(|header| {
            header
                .as_array()
                .map(|cells| cells.iter().map(cell_string).collect())
                .unwrap_or_default()
        })
        .unwrap_or_default();
    DatasetMeta {
        columns,
        has_preview: data.as_array().is_some_and(|a| !a.is_empty()),
        description_len: v["metadata"]["description"]
            .as_str()
            .unwrap_or("")
            .chars()
            .count(),
    }
}

/// 详情响应 → 样例表格，第一行是表头（纯函数，与浙江 `preview_rows` 同契约）。
pub fn preview_rows(v: &Value) -> Vec<Vec<String>> {
    v["resource"]["preview"]["result"]["data"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .map(|r| {
                    r.as_array()
                        .map(|cells| cells.iter().map(cell_string).collect())
                        .unwrap_or_default()
                })
                .collect()
        })
        .unwrap_or_default()
}

fn cell_string(c: &Value) -> String {
    match c {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 真实接口返回形状的精简样本（字段齐全 + 一条脏记录）。
    const CATALOG: &str = r#"{
        "success": true, "page": 1, "size": 100, "total": 23897, "pages": 239,
        "records": [
            {"sourceCode":"S330000TAB0220210528000532","title":"数字政府-出口通关时长信息",
             "provider":"省政府机构/省政府办公厅","openType":"B","updateCycle":"-1",
             "regionName":"浙江省","dataCount":122,"crawlStatus":"success"},
            {"crawlStatus":"failed"}
        ]
    }"#;

    const DETAIL: &str = r#"{
        "success": true, "sourceCode": "S330000TAB0220210528000532",
        "metadata": {"title":"出口通关时长","description":"一段说明文字"},
        "resource": {
            "preview": {"success": true, "result": {"data": [
                ["序号","时间区间","单量","时长","地区","地区编码"],
                ["2","2020-12","49977","2.78","杭州市","3301"],
                ["99","2021-07","458090","0.46","宁波市","3302"],
                ["38","2021-03","","0.84","杭州市","3301"]
            ]}}
        }
    }"#;

    #[test]
    fn catalog_page_maps_real_shape_and_skips_dirty_record() {
        let v: Value = serde_json::from_str(CATALOG).unwrap();
        let (total, pages, recs) = parse_catalog_page(&v);
        assert_eq!((total, pages), (23897, 239));
        assert_eq!(recs.len(), 1, "缺 sourceCode 的脏记录跳过，不整页作废");
        assert_eq!(recs[0].id, "S330000TAB0220210528000532");
        assert_eq!(recs[0].source_name, "数字政府-出口通关时长信息");
        assert_eq!(
            recs[0].private_dept.as_deref(),
            Some("省政府机构/省政府办公厅")
        );
        assert_eq!(recs[0].open_type.as_deref(), Some("B"));
        assert_eq!(recs[0].update_cycle.as_deref(), Some("-1"));
        assert_eq!(recs[0].region_id.as_deref(), Some("浙江省"));
        assert_eq!(recs[0].update_time, None, "不拿 crawlTime 冒充更新时间");
    }

    #[test]
    fn catalog_page_tolerates_missing_pagination() {
        let (total, pages, recs) = parse_catalog_page(&serde_json::json!({}));
        assert_eq!((total, pages, recs.len()), (0, 0, 0));
    }

    #[test]
    fn declared_fields_only_present_when_baseline_attached() {
        // 不挂基准：没有独立声明，产物必须回退到样例表头并如实标注。
        let bare = HzdataSource::new();
        assert_eq!(bare.declared_fields("S1"), None);
        assert_eq!(
            bare.declared_origin(),
            DeclaredOrigin::SampleHeader,
            "赛事接口没有 columnList，声明只能来自样例表头"
        );

        // 挂上基准：声明来自外部目录，对照重新有意义。
        let mut m = std::collections::BTreeMap::new();
        m.insert(
            "S1".to_string(),
            vec!["序号".to_string(), "名称".to_string()],
        );
        let with = HzdataSource::new().with_declared(m);
        assert_eq!(
            with.declared_fields("S1"),
            Some(vec!["序号".to_string(), "名称".to_string()])
        );
        assert_eq!(with.declared_fields("S2"), None, "CSV 没有的条目不许编");
        assert_eq!(
            with.declared_origin(),
            DeclaredOrigin::SampleHeader,
            "origin 描述的是回退路径，不随基准变化"
        );
    }

    #[test]
    fn missing_page_voids_the_whole_catalog() {
        let one = vec![CatalogRecord {
            id: "x".into(),
            ..Default::default()
        }];
        let err = assemble_catalog_pages(vec![Some(one.clone()), None, Some(one.clone())], 3)
            .unwrap_err();
        assert!(err.to_string().contains("第 2 页"));
        assert!(assemble_catalog_pages(vec![Some(one)], 1).is_ok());
    }

    #[test]
    fn detail_rows_keep_header_and_every_data_row() {
        let v: Value = serde_json::from_str(DETAIL).unwrap();
        let table = preview_rows(&v);
        assert_eq!(table.len(), 4, "表头 1 行 + 数据 3 行");
        assert_eq!(table[0].len(), 6);
        assert_eq!(table[3][2], "", "空值保留成空串，供空值率统计");
    }

    #[test]
    fn meta_uses_sample_header_and_description_len() {
        let v: Value = serde_json::from_str(DETAIL).unwrap();
        let m = meta_from_detail(&v);
        assert_eq!(m.columns.len(), 6);
        assert_eq!(m.columns[0], "序号");
        assert!(m.has_preview);
        assert_eq!(m.description_len, 6, "『一段说明文字』共 6 字");
    }

    #[test]
    fn raw_snapshot_roundtrips_to_same_table() {
        // 存证的是原始 HTTP 字节，rows_from_raw 必须从中解析出同一张表。
        let src = HzdataSource::new();
        let table = preview_rows(&serde_json::from_str(DETAIL).unwrap());
        let from_raw = src.rows_from_raw(DETAIL.as_bytes()).unwrap();
        assert_eq!(table, from_raw);
    }

    #[test]
    fn rows_from_raw_rejects_garbage_with_label() {
        let err = HzdataSource::new().rows_from_raw(b"nope").unwrap_err();
        assert!(err.to_string().contains("hzdata 快照"));
    }

    /// 源级 live 测试：需真实网络，不进 CI。手工跑 `cargo test -p assay-core live_hzdata -- --ignored`。
    #[test]
    #[ignore = "需要访问赛事接口，不进 CI"]
    fn live_hzdata_catalog_and_detail() {
        let src = HzdataSource::new();
        let (total, pages, recs) = src.catalog_page(1).unwrap();
        assert!(total >= 23897, "目录总数应约 23,897，实际 {total}");
        assert!(pages > 0 && !recs.is_empty());
        let table = src.rows(&recs[0].id, 10).unwrap();
        assert!(table.len() >= 2, "详情至少表头 + 1 行");
        let from_raw = src
            .rows_from_raw(&src.preview_raw(&recs[0].id, 10).unwrap())
            .unwrap();
        assert_eq!(table, from_raw, "实时表格与存证快照必须同源");
    }
}
