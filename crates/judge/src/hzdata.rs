//! 赛事受限数据接口（`hzdata.coze.site`）的**响应形状**（纯解析，不含任何 IO）。
//!
//! 两个入口，共用一套解析（取数在 `assay-core::hzdata_source::HzdataSource`）：
//!
//! - `GET /api/tables?page=N&size=100` → 目录分页（`total=23,897`，`pages=239`）
//! - `GET /api/tables/{sourceCode}` → 单条详情，一次给全 `metadata` +
//!   `resource.preview.result.data`（第一行表头，其后数据行）
//!
//! 与 `zj` 模块的 `parse_catalog_page` / `preview_rows` **同名但不同义**：这里没有
//! `result` / `data` 那层包裹，记录字段名也完全不同（`sourceCode` / `title` /
//! `provider`）。同名是为了让读的人一眼看出「这是同一件事在这个平台上的形状」，
//! 模块路径负责区分——真要合并成一个函数，两个平台的字段路径就混在一起了。

use crate::model::CatalogRecord;
use crate::source::{cell_string, DatasetMeta, Timing};
use serde_json::Value;

/// 目录页解析（纯函数）。分页字段缺失按 0，单条形状不对就跳过，
/// 不把整页 100 条一起丢掉——平台脏数据是常态。
pub fn parse_catalog_page(v: &Value) -> (usize, usize, Vec<CatalogRecord>) {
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

/// 详情响应 → 归一化元信息（纯函数）。
///
/// 接口没有独立 `columnList`，声明字段取样例表头（边界见适配器模块文档）。
/// 说明字数取 `metadata.description`，与其余源口径一致。
pub fn meta_from_detail(v: &Value) -> DatasetMeta {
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

/// 详情响应 → 时效输入（纯函数）。
///
/// `metadata.updateCycle` 有（2026-12-09 实测 `-1`）；**最后更新时间详情里没有**——
/// 只有 `crawlStatus` 这类抓取痕迹。拿抓取时间冒充更新时间，会让一条从未更新的数据
/// 在「逾期」上被判成「刚更新过」，所以 `update_time` 恒为 `None`：该源上「逾期」
/// 如实落进「判不了（目录未给更新时间）」，与目录解析同一口径。
#[must_use]
pub fn timing_from_detail(v: &Value) -> Timing {
    Timing {
        update_cycle: v["metadata"]["updateCycle"].as_str().map(str::to_string),
        update_time: None,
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

    /// 周期从详情读；更新时间**不编**——详情里只有抓取痕迹，拿它冒充会让一条从未
    /// 更新的数据在「逾期」上被判成「刚更新过」。
    #[test]
    fn timing_takes_cycle_and_never_invents_an_update_time() {
        let v: Value = serde_json::from_str(DETAIL).unwrap();
        let t = timing_from_detail(&v);
        assert_eq!(t.update_cycle, None, "样本详情里没有 updateCycle");
        assert_eq!(t.update_time, None);

        let v = serde_json::json!({"metadata": {"updateCycle": "-1"}});
        let t = timing_from_detail(&v);
        assert_eq!(t.update_cycle.as_deref(), Some("-1"));
        assert_eq!(t.update_time, None, "不拿 crawlTime 冒充更新时间");
    }
}
