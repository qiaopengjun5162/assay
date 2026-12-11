//! 平台接口客户端（浙江公共数据开放平台）。
//!
//! 三个端点都免登录：目录分页、字段定义、样例预览。
//! 分页参数是 `current` / `size`——用 `page` 之类的名字会被静默忽略并返回第一页，
//! 所以这里把请求体固定在该客户端里，避免调用方再猜。
//!
//! 本文件只留**取数**：根地址、端点、`Referer` / `User-Agent`、重试。响应怎么解析住在
//! `assay-judge::zj`，连同源契约 `assay-judge::source`（`DatasetMeta` /
//! `DeclaredOrigin` / `CatalogSource` / `assemble_catalog_pages` / `cell_string`）。
//! 这里 re-export，所以 `assay_core::api::{CatalogSource, DatasetMeta, DeclaredOrigin,
//! enc, preview_rows}` 的路径一个都没变。
//!
//! 解析搬走的理由：实时模式要在浏览器里把同一份响应解析成同一张表，而本 crate 编不到
//! wasm；两边共用一份解析，平台改字段名时只有一处要改。
//! 取数留下的理由：`check-proxy-parity`（`crates/gates/src/proxy.rs`）要拿 `BASE` /
//! `Referer` / `User-Agent` 与代理白名单逐字对账，搬走那道门禁就失去比对对象了。

use crate::model::{CatalogRecord, EvidenceRequest};
use crate::{Error, Result};
use assay_judge::source::assemble_catalog_pages;
use assay_judge::zj::{meta_from_zj, parse_catalog_page};
use serde_json::{json, Value};
use std::time::Duration;

pub use assay_judge::source::{CatalogSource, DatasetMeta, DeclaredOrigin, SourceKind};
pub use assay_judge::zj::{enc, preview_rows};

pub const BASE: &str = "https://data.zjzwfw.gov.cn/dopServer";
const TIMEOUT: Duration = Duration::from_secs(30);

pub struct Client {
    agent: ureq::Agent,
}

impl Default for Client {
    fn default() -> Self {
        Self::new()
    }
}

impl Client {
    pub fn new() -> Self {
        let agent = ureq::AgentBuilder::new()
            .timeout(TIMEOUT)
            .user_agent("Mozilla/5.0 assay/0.2")
            .build();
        Self { agent }
    }

    fn post(&self, path: &str, body: &Value) -> Result<Value> {
        let mut last = String::from("未知错误");
        for attempt in 0..3 {
            match self
                .agent
                .post(&format!("{BASE}{path}"))
                .set("Content-Type", "application/json")
                .set("Referer", "https://data.zjzwfw.gov.cn/dopServer/")
                .send_json(body)
            {
                Ok(resp) => match resp.into_json::<Value>() {
                    Ok(v) => return Ok(v),
                    Err(e) => last = format!("解析失败: {e}"),
                },
                Err(e) => last = format!("HTTP 失败: {e}"),
            }
            std::thread::sleep(Duration::from_millis(300 * (attempt + 1) as u64));
        }
        Err(Error::Http(format!("{path}: {last}")))
    }

    /// 原始响应字节——证据包要存原样，不能存二次序列化的结果。
    pub fn post_raw(&self, path: &str, body: &Value) -> Result<Vec<u8>> {
        let mut last = String::from("未知错误");
        for attempt in 0..3 {
            match self
                .agent
                .post(&format!("{BASE}{path}"))
                .set("Content-Type", "application/json")
                .set("Referer", "https://data.zjzwfw.gov.cn/dopServer/")
                .send_json(body)
            {
                Ok(resp) => {
                    let mut buf = Vec::new();
                    use std::io::Read;
                    let mut r = resp.into_reader();
                    match r.read_to_end(&mut buf) {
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

    /// 目录一页（100 条）。`current` 从 1 开始。
    pub fn catalog_page(&self, current: usize) -> Result<(usize, usize, Vec<CatalogRecord>)> {
        let v = self.post(
            "/dataCatalog/dataQueryPage",
            &json!({
                "current": current, "size": 100, "sourceType": "A", "dataDomain": "",
                "openType": "", "deptId": null, "sortPath": null, "dataName": "",
                "order": "", "orderFiled": ""
            }),
        )?;
        Ok(parse_catalog_page(&v))
    }

    /// 全量目录，按原顺序返回。任何一页没抓到就整批报错，不返回「看着完整」的缺页目录。
    pub fn catalog_all(&self, threads: usize) -> Result<Vec<CatalogRecord>> {
        let (total, pages, first) = self.catalog_page(1)?;
        // 首页已在上面抓取；从下标 1 起并行补 [2, pages]，槽位 0 留给首页。
        // 抓失败就让槽位空着，由 assemble_catalog_pages 统一判缺页。
        // 不要在这里 if let Ok 吞掉：产物里 catalog_total 取的是实抓条数，
        // 少一整页也不会和首页声明的 total 对不上，verify-evidence /
        // verify-reports 验的是已落盘的东西自洽，发现不了这种缺口。
        // 闭包参数 p 是槽位下标（1 起），实际页码是 p + 1。
        let mut slots = crate::util::parallel_fill(1, pages, threads, |p| {
            self.catalog_page(p + 1).ok().map(|(_, _, recs)| recs)
        });
        if pages > 0 {
            slots[0] = Some(first);
        }
        assemble_catalog_pages(slots, total)
    }

    pub fn detail(&self, id: &str) -> Result<Value> {
        self.post(
            &format!("/dataCatalog/catalogDetail/{}", enc(id)),
            &json!({}),
        )
    }

    pub fn preview(&self, id: &str, size: usize) -> Result<Value> {
        self.post(
            &format!("/dataCatalog/catalogDataPreview/{}", enc(id)),
            &json!({"current": 1, "size": size}),
        )
    }
}

impl CatalogSource for Client {
    fn platform(&self) -> &str {
        "浙江省公共数据开放平台"
    }
    fn catalog_page(&self, current: usize) -> Result<(usize, usize, Vec<CatalogRecord>)> {
        Client::catalog_page(self, current)
    }
    fn catalog_all(&self, threads: usize) -> Result<Vec<CatalogRecord>> {
        Client::catalog_all(self, threads)
    }
    fn meta(&self, id: &str) -> Result<DatasetMeta> {
        Ok(meta_from_zj(&self.detail(id)?))
    }
    fn rows(&self, id: &str, size: usize) -> Result<Vec<Vec<String>>> {
        Ok(preview_rows(&self.preview(id, size)?))
    }
    fn rows_from_raw(&self, raw: &[u8]) -> Result<Vec<Vec<String>>> {
        let v: Value = serde_json::from_slice(raw)
            .map_err(|e| Error::Other(format!("浙江快照不是合法 JSON: {e}")))?;
        Ok(preview_rows(&v))
    }
    fn detail_raw(&self, id: &str) -> Result<Vec<u8>> {
        self.post_raw(
            &format!("/dataCatalog/catalogDetail/{}", enc(id)),
            &json!({}),
        )
    }
    fn preview_raw(&self, id: &str, size: usize) -> Result<Vec<u8>> {
        self.post_raw(
            &format!("/dataCatalog/catalogDataPreview/{}", enc(id)),
            &json!({"current": 1, "size": size}),
        )
    }
    fn detail_request(&self, id: &str) -> Option<EvidenceRequest> {
        Some(EvidenceRequest {
            method: "POST".into(),
            url: format!("{BASE}/dataCatalog/catalogDetail/{}", enc(id)),
            body: Some("{}".into()),
        })
    }
    fn preview_request(&self, id: &str, size: usize) -> Option<EvidenceRequest> {
        Some(EvidenceRequest {
            method: "POST".into(),
            url: format!("{BASE}/dataCatalog/catalogDataPreview/{}", enc(id)),
            body: Some(json!({"current": 1, "size": size}).to_string()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 快照解析必须走适配器：坏字节要报错，不能悄悄返回空表
    /// （空表会被下游当成「平台没给样例」，把抓取失败伪装成平台缺陷）。
    #[test]
    fn rows_from_raw_rejects_non_json() {
        let c = Client::new();
        assert!(c.rows_from_raw(b"\x00\x01not json").is_err());
        let rows = c
            .rows_from_raw(br#"{"result":{"data":[["h"],["v"]]}}"#)
            .unwrap();
        assert_eq!(rows.len(), 2);
    }
}
