//! 样例表格 ↔ 存证快照的编解码。
//!
//! 两个 `CatalogSource` 实现（`news_source` / `fixture_source`）都把「样例表格」
//! 存成同一份 JSON：`{"columns":[...],"rows":[[...]]}`。证明链要求
//! `preview_raw` 存进去的格式和 `rows_from_raw` 读出来的格式**逐字对称**——
//! 以前这两处各写一遍，改一边忘另一边就会让 proof 静默失真。这里只留一份实现。
//!
//! 格式纪律（两源共用，改动必须同步反映在单测里）：
//! - `columns` 取表格第一行，`rows` 取第二行起**所有数据行**（每行自成一个数组）；
//!   没有数据行时 `rows` 为空数组。新闻条目只有一行，真实数据集可有多行，
//!   编解码一视同仁——只存一行会让多行样例的空值率/证明静默失真。
//! - 解析时非字符串单元格归 `""`，缺 `columns` / `rows` 归空——上游脏数据是常态，
//!   不能因为一格形状不对就整份快照读不出来。

use crate::{Error, Result};
use serde_json::Value;

/// 把存证快照解析回样例表格：第一行是表头，其后每一行是数据。
///
/// `label` 只用于错误信息前缀（"新闻条目" / "fixture"），让报错能定位到源。
pub fn parse(raw: &[u8], label: &str) -> Result<Vec<Vec<String>>> {
    let v: Value = serde_json::from_slice(raw)
        .map_err(|e| Error::Other(format!("{label} 快照不是合法 JSON: {e}")))?;
    let header = v["columns"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|c| c.as_str().unwrap_or("").to_string())
                .collect()
        })
        .unwrap_or_default();
    let mut out = vec![header];
    if let Some(rows) = v["rows"].as_array() {
        for r in rows {
            out.push(
                r.as_array()
                    .map(|a| {
                        a.iter()
                            .map(|c| c.as_str().unwrap_or("").to_string())
                            .collect()
                    })
                    .unwrap_or_default(),
            );
        }
    }
    Ok(out)
}

/// 把样例表格编成存证快照。`table[0]` 作表头，其余行全部存进 `rows`，与 `parse` 对称。
/// 新闻条目只有一行，真实数据集有多行——不能只存一行，否则证据/证明针对的快照
/// 会和实际体检的表格不是同一份。
pub fn encode(table: &[Vec<String>]) -> Result<Vec<u8>> {
    let rows: Vec<Vec<String>> = table.iter().skip(1).cloned().collect();
    let v = serde_json::json!({
        "columns": table.first().cloned().unwrap_or_default(),
        "rows": rows,
    });
    Ok(serde_json::to_vec(&v)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> Vec<Vec<String>> {
        vec![
            vec!["title".into(), "source".into(), "url".into()],
            vec![
                "一条新闻".into(),
                "日报".into(),
                "https://example.test/1".into(),
            ],
        ]
    }

    #[test]
    fn encode_parse_roundtrips_exactly() {
        let raw = encode(&table()).unwrap();
        assert_eq!(parse(&raw, "测试源").unwrap(), table());
    }

    #[test]
    fn encode_wraps_the_value_row_in_an_array() {
        // 关键：rows 必须是「行的数组」，不能把三个单元格当成三行。
        let raw = encode(&table()).unwrap();
        let v: Value = serde_json::from_slice(&raw).unwrap();
        assert_eq!(v["rows"].as_array().unwrap().len(), 1);
        assert_eq!(v["rows"][0].as_array().unwrap().len(), 3);
    }

    #[test]
    fn encode_keeps_every_data_row() {
        // 真实数据集：表头 + 4 行。一行都不能丢，证据快照才等于体检表格。
        let t = vec![
            vec!["h".into()],
            vec!["v1".into()],
            vec!["v2".into()],
            vec!["v3".into()],
            vec!["v4".into()],
        ];
        let raw = encode(&t).unwrap();
        assert_eq!(parse(&raw, "测试源").unwrap(), t, "多行必须原样往返");
        let v: Value = serde_json::from_slice(&raw).unwrap();
        assert_eq!(v["rows"].as_array().unwrap().len(), 4);
    }

    #[test]
    fn encode_without_value_row_produces_empty_rows() {
        let raw = encode(&[vec!["title".into()]]).unwrap();
        let v: Value = serde_json::from_slice(&raw).unwrap();
        assert_eq!(v["columns"][0], "title");
        assert_eq!(v["rows"].as_array().unwrap().len(), 0);
        // parse 回来只剩表头，不能凭空造一行。
        assert_eq!(
            parse(&raw, "测试源").unwrap(),
            vec![vec!["title".to_string()]]
        );
    }

    #[test]
    fn encode_of_empty_table_is_empty_columns_and_rows() {
        let raw = encode(&[]).unwrap();
        assert_eq!(parse(&raw, "测试源").unwrap(), vec![Vec::<String>::new()]);
    }

    #[test]
    fn parse_turns_non_string_cells_into_empty_strings() {
        let raw = br#"{"columns":[1,"ok",null],"rows":[[true,"v",3.5],"not-an-array"]}"#;
        assert_eq!(
            parse(raw, "测试源").unwrap(),
            vec![
                vec![String::new(), "ok".into(), String::new()],
                vec![String::new(), "v".into(), String::new()],
                Vec::<String>::new(),
            ]
        );
    }

    #[test]
    fn parse_tolerates_missing_columns_and_rows() {
        assert_eq!(
            parse(br#"{}"#, "测试源").unwrap(),
            vec![Vec::<String>::new()]
        );
        assert_eq!(
            parse(br#"{"columns":["a"]}"#, "测试源").unwrap(),
            vec![vec!["a".to_string()]]
        );
    }

    #[test]
    fn parse_rejects_invalid_json_with_label() {
        let err = parse(b"not json", "新闻条目").unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("新闻条目"), "错误要能定位到源: {msg}");
        assert!(msg.contains("快照不是合法 JSON"), "{msg}");
    }

    #[test]
    fn parse_keeps_all_table_rows() {
        // encode 存所有数据行；parse 全部读回（旧版只存第二行，多行样例会静默丢行）。
        let t = vec![vec!["h".into()], vec!["v1".into()], vec!["v2".into()]];
        let raw = encode(&t).unwrap();
        assert_eq!(parse(&raw, "测试源").unwrap(), t);
    }
}
