//! 浙江公共数据开放平台的**响应形状**（纯解析，不含任何 IO）。
//!
//! 这里只有「平台返回的 JSON 长什么样」这一件事：目录分页、详情、样例三份响应的
//! 字段路径。取数（根地址、端点、`Referer`、`User-Agent`、重试）留在
//! `assay-core::api::Client`——那部分由 `check-proxy-parity`（`crates/gates/src/proxy.rs`）
//! 与代理白名单逐字对账，搬走会让那道门禁失去比对对象。
//!
//! 搬进 `assay-judge` 的理由：实时模式要在浏览器里把同一份响应解析成同一张表。
//! 存证与实时共用这份解析，平台改字段名时只有一处要改，两条链不会各解析各的。

use crate::model::CatalogRecord;
use crate::source::{cell_string, DatasetMeta, Timing};
use serde_json::Value;

/// id 里含 `+ / =`，必须逐字符编码，否则服务端解不出来。
///
/// 浏览器里拼代理路径用的是**同一份**编码：代理白名单按 `[^/]+` 匹配路径段，
/// 编码规则分叉会让实时请求落到 404 或者更糟——落到上游却带错 id。
pub fn enc(id: &str) -> String {
    id.replace('+', "%2B")
        .replace('/', "%2F")
        .replace('=', "%3D")
}

/// 目录页解析：平台响应的 `result` 里取分页与记录。
///
/// 抽成纯函数不是为了复用，是为了钉住两个口径：
/// - 分页字段缺失按 0 处理，不把「平台没给」变成 panic；
/// - 单条记录形状不对就跳过，不把整页 100 条一起丢掉（平台脏数据是常态）。
pub fn parse_catalog_page(v: &Value) -> (usize, usize, Vec<CatalogRecord>) {
    let total = v["result"]["total"].as_u64().unwrap_or(0) as usize;
    let pages = v["result"]["pages"].as_u64().unwrap_or(0) as usize;
    let recs: Vec<CatalogRecord> = v["result"]["records"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|r| serde_json::from_value(r.clone()).ok())
                .collect()
        })
        .unwrap_or_default();
    (total, pages, recs)
}

/// 浙江的详情响应 → 归一化元信息。
///
/// 字段名优先 `colNameCn`（中文名），没有才退到 `colName`；
/// 两个都没有就当成空列名——和旧产物的口径一致，不在这里静默补位。
pub fn meta_from_zj(detail: &Value) -> DatasetMeta {
    let r = &detail["result"];
    let columns: Vec<String> = r["columnList"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|c| {
                    c["colNameCn"]
                        .as_str()
                        .or_else(|| c["colName"].as_str())
                        .unwrap_or("")
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default();
    DatasetMeta {
        columns,
        has_preview: r["hasPreviewData"].as_i64().unwrap_or(0) == 1,
        description_len: r["dopSourceInfo"]["description"]
            .as_str()
            .unwrap_or("")
            .chars()
            .count(),
    }
}

/// 浙江详情响应 → 时效输入。
///
/// 字段在 `result.dopSourceInfo` 里，与目录分页给的同名同值（2026-12-09 实测：
/// `updateCycle="-1"`、`updateTime="2025-06-09 11:01:04"` 两侧逐字相同）。
/// 只读不解释：停更词表与周期阈值各只有一处实现（`util`），解析层不擅自判断。
#[must_use]
pub fn timing_from_zj(detail: &Value) -> Timing {
    let info = &detail["result"]["dopSourceInfo"];
    Timing {
        update_cycle: info["updateCycle"].as_str().map(str::to_string),
        update_time: info["updateTime"].as_str().map(str::to_string),
    }
}

/// 浙江的样例响应 → 表格（第一行是表头）。
///
/// 这是浙江的形状，不是通用形状：新平台在自己的模块里解析自己的响应。
pub fn preview_rows(v: &Value) -> Vec<Vec<String>> {
    v["result"]["data"]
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
    use serde_json::json;

    /// 浙江的详情里字段名有两个：`colNameCn`（中文）和 `colName`（英文）。
    /// 旧产物按中文名对齐，这里必须保持一致，否则换平台前先自己把口径改坏了。
    #[test]
    fn meta_prefers_chinese_name_then_falls_back() {
        let d = json!({"result": {
            "columnList": [
                {"colNameCn": "编号", "colName": "id"},
                {"colName": "name"},
                {}
            ],
            "hasPreviewData": 1,
            "dopSourceInfo": {"description": "说明文字"}
        }});
        let m = meta_from_zj(&d);
        assert_eq!(m.columns, vec!["编号", "name", ""]);
        assert!(m.has_preview);
        assert_eq!(m.description_len, 4);
    }

    #[test]
    fn meta_without_preview_or_description() {
        let m = meta_from_zj(&json!({"result": {"hasPreviewData": 0}}));
        assert!(m.columns.is_empty());
        assert!(!m.has_preview);
        assert_eq!(m.description_len, 0);
    }

    #[test]
    fn parse_catalog_page_skips_malformed_records() {
        let v = json!({"result": {
            "total": 24322,
            "pages": 244,
            "records": [
                {"id": "a", "sourceName": "甲"},
                {"id": 123, "sourceName": "类型错了"},
                {"id": "c", "updateTime": "2025-06-09 08:27:49"}
            ]
        }});
        let (total, pages, recs) = parse_catalog_page(&v);
        assert_eq!((total, pages), (24322, 244));
        assert_eq!(recs.len(), 2, "坏记录跳过，不能让整页消失");
        assert_eq!(recs[0].id, "a");
        assert_eq!(recs[1].update_time.as_deref(), Some("2025-06-09 08:27:49"));
    }

    /// 平台偶尔返回字符串数字或缺 result。解析要给出 0，不 panic。
    #[test]
    fn parse_catalog_page_defaults_to_zero() {
        let (total, pages, recs) = parse_catalog_page(&json!({}));
        assert_eq!((total, pages), (0, 0));
        assert!(recs.is_empty());
        let v = json!({"result": {"total": "24322", "pages": null, "records": {}}});
        let (total, pages, recs) = parse_catalog_page(&v);
        assert_eq!((total, pages), (0, 0));
        assert!(recs.is_empty());
    }

    #[test]
    fn preview_rows_parses_header_and_body() {
        let v = json!({"result": {"data": [["a", "b"], ["1", 2], [null]]}});
        let rows = preview_rows(&v);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0], vec!["a".to_string(), "b".to_string()]);
        // 数字转字符串，null 变空串——和导出的表格口径一致
        assert_eq!(rows[1], vec!["1".to_string(), "2".to_string()]);
        assert_eq!(rows[2], vec![String::new()]);
    }

    #[test]
    fn preview_rows_stringifies_non_string_cells() {
        let v = json!({"result": {"data": [[true, 1.5, {"a": 1}, [1, 2]]]}});
        let rows = preview_rows(&v);
        assert_eq!(rows[0], vec!["true", "1.5", "{\"a\":1}", "[1,2]"]);
        assert!(preview_rows(&json!({})).is_empty());
    }

    /// 详情里的时效字段与目录分页逐字相同（2026-12-09 实测的那一条）。
    ///
    /// 实时按 id 取单条拿不到目录分页，但拿得到这两个字段——「停更」与「逾期」因此
    /// 在实时侧同样可判。字段缺失时两个都缺，不拿别的字段顶替。
    #[test]
    fn timing_reads_cycle_and_time_from_source_info() {
        let d = json!({"result": {"dopSourceInfo": {
            "updateCycle": "-1",
            "updateTime": "2025-06-09 11:01:04",
            "updateCycleDetail": "因少数民族村按照法律规定设立，长期无变化"
        }}});
        let t = timing_from_zj(&d);
        assert_eq!(t.update_cycle.as_deref(), Some("-1"));
        assert_eq!(t.update_time.as_deref(), Some("2025-06-09 11:01:04"));

        assert_eq!(timing_from_zj(&json!({"result": {}})), Timing::default());
        assert_eq!(timing_from_zj(&json!({})), Timing::default());
    }

    /// id 是 base64，`+ / =` 三个字符在 URL 路径里有特殊含义。
    /// 漏掉一个，平台会返回 200 + 空数据而不是报错——静默丢数据。
    #[test]
    fn enc_codes_all_reserved_chars_and_leaves_others() {
        assert_eq!(enc("ab+cd/ef=gh"), "ab%2Bcd%2Fef%3Dgh");
        assert_eq!(enc("a_b-c.d"), "a_b-c.d");
        assert_eq!(enc(""), "");
    }
}
