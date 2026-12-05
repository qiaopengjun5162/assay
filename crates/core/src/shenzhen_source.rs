//! 深圳市政府数据开放平台（`opendata.sz.gov.cn`）目录适配器。
//!
//! ## 现在能做什么，刻意不做什么
//!
//! - **能**：匿名枚举全量目录。2026-12-05 实抓：`pageSize=2000` 两页取全，
//!   分页靠「短页 / 空页」收尾，平台不返回总条数（`apiList` 里只有
//!   `count=0`、`prev/next/first/last` 这类游标位，没有 total）；市级 / 区级
//!   计数在 `otherData.cityCount / countyCount`，只用于进度显示，不参与完整性判断。
//! - **不**：逐条体检。目录只给 `openFieldCount`（字段**数量**），不给字段名，
//!   也不给说明文字；`DatasetMeta.description_len` 只能填 0，而 0 会让每一条都
//!   命中 `desc-too-short`——2,781 条「问题」不是发现，是尺子没对齐。所以
//!   [`SzSource::meta`] 显式返回 `Unusable`：宁可这批跑不出逐条结论，也不给一版
//!   全错的分数。开闸要两样东西：`appKey`（`docs/audit/SHENZHEN.md` 第二节）与
//!   拼音缩写 ↔ 中文口径（同文第三节坑二、任务图 T003）。
//!   目录层统计（开放级别 / 字段数 / 数据量 / 入库时间 / 声称周期）不受影响，
//!   它们已经落进 `catalog_snapshot.json`。
//!
//! ## 两个形状坑都进了代码
//!
//! - `resId` 是 `29200/00000001`，把斜杠直接拼进调用地址会得到
//!   **HTTP 200 + 平台首页 HTML**——不报错，只是「什么也没给」。所以
//!   [`normalize_res_id`] 一律把 `/` 换成 `_`，解析层再拦一次：响应不是 JSON
//!   就按形状错误报，绝不返回空表（任务图 T002）。
//! - 目录响应里的 `apiList` 是**被转义的 JSON 字符串**（`"{\"list\":[…"`），
//!   不是对象。按对象读会得到「0 条目录」，同样不报错。
//!
//! ## 凭据纪律
//!
//! 调用数据接口要 `appKey`。本适配器**不**实现 `detail_request` /
//! `preview_request`：证据里记的请求是给第三方照着复算的，把 `appKey` 写进去
//! 等于把凭据随产物一起提交。没有出处就抓不了证据——`evidence::capture_one`
//! 会明确报错，这是刻意的取舍，不是漏实现。

use crate::api::{CatalogSource, DatasetMeta};
use crate::model::CatalogRecord;
use crate::{Error, Result};
use serde_json::Value;
use std::io::Read;
use std::time::Duration;

/// 平台根地址。
pub const BASE: &str = "https://opendata.sz.gov.cn";

/// 目录每页条数。平台 `pageSize` 上限 10,000；2,000 是「两页取全 2.8k 条」的实测值。
pub const PAGE_SIZE: usize = 2000;

/// 样例接口单次最多给的条数（平台文档口径）。
const MAX_ROWS: usize = 10_000;

/// 目录最多翻多少页。翻到上限还在给满页，说明接口没按 `pageNo` 翻页——
/// 那时宁可报错，也不返回一份「看着翻完了」的目录。
const MAX_PAGES: usize = 50;

const TIMEOUT: Duration = Duration::from_secs(30);

/// 深圳目录数据源。
///
/// 不实现 `Debug`：结构里存着 `appKey`，随手 `{:?}` 一次就是一次泄漏。
pub struct SzSource {
    agent: ureq::Agent,
    base: String,
    app_key: Option<String>,
}

impl Default for SzSource {
    fn default() -> Self {
        Self::new()
    }
}

impl SzSource {
    pub fn new() -> Self {
        Self::with_base(BASE)
    }

    /// 换根地址（测试与镜像用）。
    pub fn with_base(base: &str) -> Self {
        Self {
            agent: ureq::AgentBuilder::new().timeout(TIMEOUT).build(),
            base: base.trim_end_matches('/').to_string(),
            app_key: None,
        }
    }

    /// 挂上 `appKey`。没有 key 时目录照常可读，样例路径会给出明确错误。
    pub fn with_key(mut self, key: impl Into<String>) -> Self {
        let key = key.into();
        self.app_key = (!key.trim().is_empty()).then(|| key.trim().to_string());
        self
    }

    pub fn has_key(&self) -> bool {
        self.app_key.is_some()
    }

    fn fetch_page(&self, page: usize) -> Result<SzPage> {
        let url = format!("{}/data/api/findPageByParams", self.base);
        let page_no = page.to_string();
        let size = PAGE_SIZE.to_string();
        let form = [
            ("pageNo", page_no.as_str()),
            ("pageSize", size.as_str()),
            ("sortType", ""),
            ("domainId", ""),
            ("deptCode", ""),
            ("classifyType", ""),
            ("classifyId", ""),
        ];
        let mut last = String::from("未知错误");
        for attempt in 0..3 {
            match self
                .agent
                .post(&url)
                .set("X-Requested-With", "XMLHttpRequest")
                .set("Referer", &format!("{}/", self.base))
                .send_form(&form)
            {
                Ok(resp) => {
                    let mut buf = Vec::new();
                    match resp.into_reader().read_to_end(&mut buf) {
                        // 解析错误直接上抛，不重试：形状不对重试三次还是不对。
                        Ok(_) => return parse_catalog_page(&buf, PAGE_SIZE),
                        Err(e) => last = format!("读取失败: {e}"),
                    }
                }
                Err(e) => last = format!("HTTP 失败: {e}"),
            }
            std::thread::sleep(Duration::from_millis(300 * (attempt + 1) as u64));
        }
        Err(Error::Http(format!(
            "/data/api/findPageByParams page={page}: {last}"
        )))
    }

    /// 数据接口的原始响应字节。目录匿名、数据要 key，缺 key 时**不发**这个必失败的请求。
    fn service_bytes(&self, id: &str, size: usize) -> Result<Vec<u8>> {
        let key = self.app_key.as_deref().ok_or_else(|| {
            Error::Unusable(format!(
                "深圳「{id}」的样例要 appKey：目录匿名可读，调用数据接口不是。\
                 平台在缺 key 时回 {{errorCode:\"10009\", message:\"appKey不能为空\"}}；\
                 这里不替你发这个必失败的请求，直接说清楚缺什么——\
                 申请与订阅见 docs/audit/SHENZHEN.md 第二节。"
            ))
        })?;
        let id = normalize_res_id(id);
        let rows = size.clamp(1, MAX_ROWS);
        let url = format!("{}/api/{id}/1/service.xhtml?page=1&rows={rows}", self.base);
        let mut last = String::from("未知错误");
        for attempt in 0..3 {
            match self.agent.get(&url).query("appKey", key).call() {
                Ok(resp) => {
                    let mut buf = Vec::new();
                    match resp.into_reader().read_to_end(&mut buf) {
                        Ok(_) => return Ok(buf),
                        Err(e) => last = format!("读取失败: {e}"),
                    }
                }
                Err(e) => last = format!("HTTP 失败: {e}"),
            }
            std::thread::sleep(Duration::from_millis(300 * (attempt + 1) as u64));
        }
        // 错误里只留接口路径：URL 带着 appKey，不能进日志、也不能进产物。
        Err(Error::Http(format!(
            "深圳 /api/{id}/1/service.xhtml（appKey 不入日志）: {last}"
        )))
    }
}

/// `resId` 规范化：`29200/00000001` → `29200_00000001`。
///
/// 这条规则不是洁癖：把斜杠拼进 URL 时平台回 **HTTP 200 + 首页 HTML**，
/// 不报错；下游会把它读成「没有样例」。规范化放在唯一入口，查表用同一份字符串。
pub fn normalize_res_id(raw: &str) -> String {
    raw.trim().replace('/', "_")
}

/// 目录一页的解析结果。
pub struct SzPage {
    /// 平台自报的市级 + 区级计数。**不是列表长度**，只用于进度显示与页数估算。
    pub declared_total: usize,
    /// 按 `declared_total` 估出的页数（至少 1）。完整性以「短页即末页」为准。
    pub pages: usize,
    /// 这一页原始给了几条（含被跳过的脏记录）。判末页用它，不用 `records.len()`。
    pub raw_count: usize,
    pub records: Vec<CatalogRecord>,
}

/// 目录页解析：把被转义的 `apiList` 拆开，映射成 [`CatalogRecord`]。
///
/// 抽成纯函数是为了钉住两条口径：
/// - `apiList` 是字符串，要再解析一次；按对象读会安静地得到 0 条；
/// - 单条缺 `resId` 就跳过，不整页作废（平台脏数据是常态），但 `raw_count`
///   照实计——末页判据不能因为跳过几条就提前收尾。
pub fn parse_catalog_page(body: &[u8], page_size: usize) -> Result<SzPage> {
    let v: Value = serde_json::from_slice(body).map_err(|_| {
        Error::Other(format!(
            "深圳目录响应不是 JSON（{} 字节，开头：{}）——中间可能隔着代理 / 登录页",
            body.len(),
            head_of(body)
        ))
    })?;
    if let Some(result) = v["result"].as_str() {
        if result != "true" {
            let msg = v["message"].as_str().unwrap_or("");
            return Err(Error::Other(format!(
                "深圳目录返回失败：result={result} message={msg}"
            )));
        }
    }
    let inner: Value = match &v["apiList"] {
        Value::String(s) => serde_json::from_str(s).map_err(|e| {
            Error::Other(format!("深圳目录 apiList 是字符串，但不是合法 JSON：{e}"))
        })?,
        Value::Object(_) => v["apiList"].clone(),
        other => {
            return Err(Error::Other(format!(
                "深圳目录 apiList 形状不认识：{}",
                short(other)
            )))
        }
    };

    let raw: Vec<&Value> = inner["list"]
        .as_array()
        .map(|a| a.iter().collect())
        .unwrap_or_default();
    let raw_count = raw.len();
    let records: Vec<CatalogRecord> = raw.iter().filter_map(|r| record_from(r)).collect();

    let counts = &inner["otherData"];
    let declared_total = counts["cityCount"].as_u64().unwrap_or(0) as usize
        + counts["countyCount"].as_u64().unwrap_or(0) as usize;
    let page_size = page_size.max(1);
    let pages = if declared_total == 0 {
        1
    } else {
        declared_total.div_ceil(page_size)
    };
    Ok(SzPage {
        declared_total,
        pages,
        raw_count,
        records,
    })
}

/// 一条目录记录 → [`CatalogRecord`]；缺 `resId` 的跳过（它连调用地址都拼不出来）。
fn record_from(v: &Value) -> Option<CatalogRecord> {
    let res_id = v["resId"].as_str()?.trim();
    if res_id.is_empty() {
        return None;
    }
    Some(CatalogRecord {
        id: normalize_res_id(res_id),
        source_name: v["resTitle"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .to_string(),
        private_dept: opt_str(v, "officeName"),
        open_type: opt_str(v, "openLevelName"),
        update_cycle: opt_str(v, "updateCycle"),
        data_size: opt_str(v, "recordTotal").map(|n| format!("{n} 条")),
        // 目录行没有「市级 / 区级」这一列：计数是整批给的，不能拆到单条上。
        area_type: None,
        update_time: opt_str(v, "dataUpdateTime"),
        region_id: None,
    })
}

fn opt_str(v: &Value, key: &str) -> Option<String> {
    let s = v[key].as_str()?.trim();
    (!s.is_empty()).then(|| s.to_string())
}

/// 逐页走到末页。**任何一页失败都整批作废**，不返回「看着翻完了」的缺页目录。
///
/// 抽成独立函数是因为真网络失败不可复现：单测直接喂一个假的取页闭包，
/// 就能构造「第 2 页没抓到」「平台忽略 pageNo 一直返回第 1 页」这些场景。
fn walk_pages<F>(mut fetch: F) -> Result<Vec<CatalogRecord>>
where
    F: FnMut(usize) -> Result<SzPage>,
{
    let mut out = Vec::new();
    let mut prev_first: Option<String> = None;
    let mut page = 1usize;
    loop {
        if page > MAX_PAGES {
            return Err(Error::Other(format!(
                "深圳目录翻到第 {MAX_PAGES} 页还是满页：接口多半忽略了 pageNo。\
                 继续翻只会把同一批数据重复堆起来，停在这里报错。"
            )));
        }
        let p = fetch(page)?;
        let first = p.records.first().map(|r| r.id.clone());
        if page > 1 && first.is_some() && first == prev_first {
            return Err(Error::Other(format!(
                "深圳目录第 {page} 页与上一页首条相同（{:?}）：pageNo 被忽略，\
                 这样翻下去会得到一份全是重复的目录。",
                first.unwrap_or_default()
            )));
        }
        // 末页判据：这一页原始条数不满一页（含空页）。跳过脏记录不影响它。
        let last = p.raw_count < PAGE_SIZE;
        out.extend(p.records);
        if last {
            return Ok(out);
        }
        prev_first = first;
        page += 1;
    }
}

/// 数据接口响应 → JSON；平台错误码、HTML 混入都在这里拦。
///
/// 「不是 JSON」在本平台上几乎是**确定的**成因：`resId` 里的斜杠没换下划线，
/// 平台回首页 HTML。所以错误信息直接把这条经验写出来，不让人去猜。
fn parse_service_body(raw: &[u8]) -> Result<Value> {
    let v: Value = serde_json::from_slice(raw).map_err(|_| {
        Error::Other(format!(
            "深圳数据接口返回的不是 JSON（{} 字节，开头：{}）——\
             最常见的原因是 resId 里的斜杠没换成下划线，平台回了首页 HTML（HTTP 200，不报错）",
            raw.len(),
            head_of(raw)
        ))
    })?;
    if let Some(code) = v["errorCode"].as_str() {
        let msg = v["message"].as_str().unwrap_or("");
        return Err(Error::Other(format!(
            "深圳数据接口拒绝：{msg}（errorCode {code}）"
        )));
    }
    Ok(v)
}

/// 样例表格。**形状未用真 key 验证过**：拿不到 key 就没有一次成功响应可对照。
///
/// 这里只认一种形状——`data` 是对象数组，表头取各键首次出现的顺序。
/// 认不出就报错并说明「形状未验证」，不返回空表：空表会被下游读成
/// 「平台没给数据」，而真实情况是我们还没见过正确的响应。
pub fn rows_from_body(raw: &[u8]) -> Result<Vec<Vec<String>>> {
    let v = parse_service_body(raw)?;
    let arr = v["data"]
        .as_array()
        .filter(|a| !a.is_empty())
        .ok_or_else(|| {
            Error::Other(format!(
                "深圳样例里没有非空 data 数组（顶层键：{}）。\
                 这个形状还没用真实 appKey 验证过——先抓一次成功响应，再决定怎么解析；\
                 这里不猜，也不返回空表。",
                top_keys(&v)
            ))
        })?;
    let mut header: Vec<String> = Vec::new();
    for row in arr {
        let Some(obj) = row.as_object() else {
            return Err(Error::Other(format!(
                "深圳样例 data 里有非对象元素：{}；形状未验证，不猜。",
                short(row)
            )));
        };
        for k in obj.keys() {
            if !header.iter().any(|h| h == k) {
                header.push(k.clone());
            }
        }
    }
    if header.is_empty() {
        return Err(Error::Other("深圳样例 data 里的对象没有任何字段".into()));
    }
    let mut out = Vec::with_capacity(arr.len() + 1);
    out.push(header.clone());
    for row in arr {
        out.push(header.iter().map(|h| cell(&row[h])).collect());
    }
    Ok(out)
}

fn cell(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn head_of(raw: &[u8]) -> String {
    let n = raw.len().min(60);
    String::from_utf8_lossy(&raw[..n]).replace(['\n', '\r'], " ")
}

fn short(v: &Value) -> String {
    let s = v.to_string();
    if s.chars().count() <= 40 {
        s
    } else {
        format!("{}…", s.chars().take(40).collect::<String>())
    }
}

fn top_keys(v: &Value) -> String {
    v.as_object()
        .map(|m| m.keys().cloned().collect::<Vec<_>>().join(" / "))
        .unwrap_or_else(|| "不是对象".into())
}

impl CatalogSource for SzSource {
    fn platform(&self) -> &str {
        "深圳市政府数据开放平台"
    }

    fn api_label(&self) -> &'static str {
        "POST /data/api/findPageByParams（目录，匿名）, GET /api/{resId}/1/service.xhtml（样例，需 appKey）"
    }

    fn catalog_page(&self, current: usize) -> Result<(usize, usize, Vec<CatalogRecord>)> {
        let p = self.fetch_page(current)?;
        Ok((p.declared_total, p.pages, p.records))
    }

    /// 顺序逐页走，不并发：实测两页就到底，省下的时间抵不上「并行补页 + 缺页对账」
    /// 的复杂度；而且顺序走才能用「短页即末页」这条不依赖平台自报总数的判据。
    fn catalog_all(&self, _threads: usize) -> Result<Vec<CatalogRecord>> {
        walk_pages(|p| self.fetch_page(p))
    }

    /// 逐条体检**没开**：目录只声明字段数量，给不出字段名与说明文字。
    ///
    /// 把 `description_len` 记成 0 会让每一条都命中 `desc-too-short`，
    /// 把 2,781 条全标成问题不是发现，是尺子没对齐。要开闸，先拿到
    /// `appKey` 抓真实样例、定下拼音缩写 ↔ 中文的口径（任务图 T003）。
    fn meta(&self, id: &str) -> Result<DatasetMeta> {
        Err(Error::Unusable(format!(
            "深圳「{id}」逐条体检未开启：目录只给字段数量（openFieldCount），\
             不给字段名，也不给说明文字。把 description_len 记 0 会让全部条目\
             命中「说明过短」——那不是发现，是尺子没对齐。需要 appKey 抓一次\
             真实样例并定下拼音缩写 ↔ 中文口径（docs/audit/SHENZHEN.md 第三节、\
             任务图 T003）。目录层统计不受影响，已落 catalog_snapshot.json。"
        )))
    }

    fn declared_fields(&self, _id: &str) -> Option<Vec<String>> {
        // 目录只给 `openFieldCount`（数量），没有字段名可当独立声明。
        None
    }

    fn rows(&self, id: &str, size: usize) -> Result<Vec<Vec<String>>> {
        rows_from_body(&self.service_bytes(id, size)?)
    }

    fn rows_from_raw(&self, raw: &[u8]) -> Result<Vec<Vec<String>>> {
        rows_from_body(raw)
    }

    /// 深圳没有独立的详情接口：目录行本身就是元数据，样例接口给表头 + 行。
    fn detail_raw(&self, id: &str) -> Result<Vec<u8>> {
        self.service_bytes(id, 1)
    }

    fn preview_raw(&self, id: &str, size: usize) -> Result<Vec<u8>> {
        self.service_bytes(id, size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// 2026-12-05 实抓裁剪：保留响应形状（`apiList` 是被转义的字符串、
    /// `otherData` 带市级 / 区级计数），删掉与映射无关的长字段。
    fn recorded_page() -> Vec<u8> {
        let inner = json!({
            "count": 0, "prev": 0, "last": 0, "next": 2, "first": 0,
            "pageSize": 2000, "pageNo": 1,
            "otherData": {"cityCount": 1743, "countyCount": 1038},
            "list": [
                {
                    "resId": "29200/00000001",
                    "resTitle": "宝安区-毒鼠屋",
                    "officeName": "宝安区人民政府",
                    "openLevelName": "无条件开放",
                    "openFieldCount": "12",
                    "recordTotal": "2115",
                    "updateCycle": "存档",
                    "dataUpdateTime": "2024-11-19 06:27:52",
                    "remarks": null
                },
                {
                    "resId": "29200/00000005",
                    "resTitle": "统计月报-国民经济核算",
                    "officeName": "深圳市统计局",
                    "openLevelName": "有条件开放",
                    "openFieldCount": "26",
                    "recordTotal": "30",
                    "updateCycle": "有数据更新时",
                    "dataUpdateTime": "2026-01-26 08:34:02"
                }
            ]
        });
        json!({
            "result": "true",
            "subscribeList": "",
            "message": "",
            "webCollectionList": "",
            "apiList": inner.to_string()
        })
        .to_string()
        .into_bytes()
    }

    fn page_of(id: &str, n: usize) -> SzPage {
        SzPage {
            declared_total: 0,
            pages: 1,
            raw_count: n,
            records: (0..n)
                .map(|i| CatalogRecord {
                    id: format!("{id}-{i}"),
                    ..Default::default()
                })
                .collect(),
        }
    }

    #[test]
    fn escaped_api_list_is_parsed_and_fields_mapped() {
        let p = parse_catalog_page(&recorded_page(), PAGE_SIZE).unwrap();
        assert_eq!(p.raw_count, 2);
        assert_eq!(p.declared_total, 2781, "市级 1743 + 区级 1038");
        assert_eq!(p.pages, 2, "2781 条按 2000/页 是两页");
        assert_eq!(p.records.len(), 2);

        let r = &p.records[0];
        assert_eq!(r.id, "29200_00000001", "斜杠在入口就换成下划线");
        assert_eq!(r.source_name, "宝安区-毒鼠屋");
        assert_eq!(r.private_dept.as_deref(), Some("宝安区人民政府"));
        assert_eq!(r.open_type.as_deref(), Some("无条件开放"));
        assert_eq!(r.update_cycle.as_deref(), Some("存档"), "中文周期照原样存");
        assert_eq!(r.data_size.as_deref(), Some("2115 条"));
        assert_eq!(r.update_time.as_deref(), Some("2024-11-19 06:27:52"));
        assert_eq!(r.area_type, None, "目录行没有市级/区级标记，不许编");
    }

    #[test]
    fn slash_becomes_underscore_and_whitespace_is_trimmed() {
        assert_eq!(normalize_res_id("29200/00000001"), "29200_00000001");
        assert_eq!(normalize_res_id(" 29200_00000001 "), "29200_00000001");
        assert_eq!(normalize_res_id("440300/00000001/2"), "440300_00000001_2");
    }

    #[test]
    fn html_body_is_a_shape_error_not_an_empty_sample() {
        // 斜杠没换下划线时平台回的就是这个：HTTP 200 + 首页 HTML。
        let raw = b"<!doctype html><html><head><title>\xe6\xb7\xb1\xe5\x9c\xb3\xe5\xb8\x82</title></head>";
        let err = parse_service_body(raw).unwrap_err().to_string();
        assert!(err.contains("不是 JSON"), "{err}");
        assert!(err.contains("下划线"), "错误里要写清最可能的成因：{err}");
        assert!(
            rows_from_body(raw).is_err(),
            "错形状必须归类为错误，不能是空表"
        );
    }

    #[test]
    fn platform_error_codes_are_surfaced_verbatim() {
        let raw =
            br#"{"errorCode":"10001","message":"\u672a\u7ecf\u8bb8\u53ef\u7684\u8bc1\u4e66"}"#;
        let err = parse_service_body(raw).unwrap_err().to_string();
        assert!(err.contains("10001"), "错误码要原样带上：{err}");
        assert!(err.contains("未经许可的证书"), "{err}");
    }

    #[test]
    fn missing_key_is_a_named_error_not_empty_rows() {
        let src = SzSource::new();
        assert!(!src.has_key());
        let err = src.rows("29200/00000001", 10).unwrap_err();
        assert!(
            matches!(err, Error::Unusable(_)),
            "缺 key 是「不可用」：{err}"
        );
        let msg = err.to_string();
        assert!(msg.contains("appKey"), "{msg}");
        assert!(msg.contains("SHENZHEN.md"), "要给出申请路径：{msg}");
    }

    #[test]
    fn meta_refuses_instead_of_scoring_all_rows_as_short_description() {
        let err = SzSource::new().meta("29200_00000001").unwrap_err();
        assert!(matches!(err, Error::Unusable(_)), "{err}");
        let msg = err.to_string();
        assert!(msg.contains("description_len"), "{msg}");
        assert!(msg.contains("T003"), "要指向口径任务：{msg}");
    }

    #[test]
    fn records_without_res_id_are_skipped_but_count_toward_the_page() {
        let body = serde_json::to_vec(&json!({
            "result": "true",
            "apiList": json!({
                "otherData": {"cityCount": 1, "countyCount": 0},
                "list": [
                    {"resTitle": "缺 resId 的脏记录"},
                    {"resId": "29200/00000001", "resTitle": "正常"}
                ]
            })
            .to_string()
        }))
        .unwrap();
        let p = parse_catalog_page(&body, PAGE_SIZE).unwrap();
        assert_eq!(p.records.len(), 1);
        assert_eq!(p.raw_count, 2, "末页判据按原始条数，不按筛完剩下的");
    }

    #[test]
    fn walk_stops_on_short_page() {
        let mut asked = Vec::new();
        let out = walk_pages(|p| {
            asked.push(p);
            Ok(match p {
                1 => page_of("a", PAGE_SIZE),
                _ => page_of("b", 7),
            })
        })
        .unwrap();
        assert_eq!(asked, vec![1, 2], "第二页不满就停，不多发请求");
        assert_eq!(out.len(), PAGE_SIZE + 7);
    }

    #[test]
    fn walk_voids_the_batch_when_any_page_fails() {
        let err = walk_pages(|p| match p {
            1 => Ok(page_of("a", PAGE_SIZE)),
            _ => Err(Error::Http("boom".into())),
        })
        .unwrap_err();
        assert!(err.to_string().contains("boom"), "{err}");
    }

    #[test]
    fn walk_refuses_a_platform_that_ignores_page_no() {
        // 每页都回同一批 —— 典型的「page 参数被静默忽略」。
        let err = walk_pages(|_| Ok(page_of("same", PAGE_SIZE))).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("第 2 页"), "{msg}");
        assert!(msg.contains("pageNo"), "{msg}");
    }

    #[test]
    fn unverified_sample_shape_is_refused_not_faked() {
        let raw = br#"{"data":[]}"#;
        let err = rows_from_body(raw).unwrap_err().to_string();
        assert!(err.contains("没有非空 data"), "{err}");
        assert!(err.contains("验证"), "要承认形状未验证：{err}");
    }

    /// 联网验收：目录匿名可读，所以这条能被任何人复跑。
    ///
    /// 不进 `just check`（`#[ignore]`）：门禁要能离线跑。它是「实测别变成传说」
    /// 的现场复核——实抓两页，断言条数、条数自报与「短页即末页」三者不打架。
    #[test]
    #[ignore = "联网：实抓深圳目录（匿名可读），验真实页数与条数"]
    fn live_catalog_enumerates_every_page() {
        let src = SzSource::new();
        let (total, pages, first) = src.catalog_page(1).expect("目录首页要能匿名拉到");
        assert!(pages >= 1, "页数至少 1：{pages}");
        assert_eq!(
            first.len(),
            PAGE_SIZE,
            "首页非末页时应是满页（实抓 {PAGE_SIZE} 条）"
        );

        let all = src.catalog_all(1).expect("全量目录不该缺页");
        assert!(all.len() > PAGE_SIZE, "至少要跨过第一页：{} 条", all.len());
        let uniq: std::collections::BTreeSet<&str> = all.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(uniq.len(), all.len(), "目录里 resId 不该重复");
        // 平台自报的市级 + 区级计数只相差个位数就有问题：它跟列表长度是同一批对象。
        let drift = (all.len() as isize - total as isize).unsigned_abs();
        assert!(
            drift <= 50,
            "列表 {} 条 vs 自报 {total} 条，差 {drift} 条——差太多说明分页或计数口径变了",
            all.len()
        );
        println!("深圳目录实抓：{} 条（自报 {total}，{pages} 页）", all.len());
    }

    // ---- HTTP 层：目录分页的真实往返 ----
    //
    // 上面那些测试都停在「解析」这一半。`fetch_page` 发的是哪几个表单字段、
    // 500 会不会重试、形状错会不会白重试两遍、`catalog_all` 到底按 `pageNo`
    // 逐页走——这些只有真有 HTTP 往返才被覆盖。实网分不出「平台"时好时坏」与其
    // 实适配器写错，所以起一个本机 stub：把请求体抄下来，再按剧本回包。

    /// 一个只认 `POST /data/api/findPageByParams` 的本机服务，按顺序回放 `script`。
    ///
    /// 每个响应都带 `Connection: close`：ureq 复用连接时，stub 的第二条脚本
    /// 就永远等不到 `accept`。
    struct Stub {
        base: String,
        requests: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    }

    fn stub(script: Vec<(u16, String)>) -> Stub {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("绑本地端口");
        let addr = listener.local_addr().expect("取本地地址");
        let requests = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = requests.clone();
        std::thread::spawn(move || {
            for (code, body) in script {
                let Ok((mut sock, _)) = listener.accept() else {
                    return;
                };
                let mut buf = Vec::new();
                let mut tmp = [0u8; 1024];
                let head_end = loop {
                    match sock.read(&mut tmp) {
                        Ok(0) | Err(_) => return,
                        Ok(n) => buf.extend_from_slice(&tmp[..n]),
                    }
                    if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        break p;
                    }
                };
                let head = String::from_utf8_lossy(&buf[..head_end]).to_lowercase();
                let len: usize = head
                    .lines()
                    .find_map(|l| l.strip_prefix("content-length:"))
                    .and_then(|v| v.trim().parse().ok())
                    .unwrap_or(0);
                while buf.len() < head_end + 4 + len {
                    match sock.read(&mut tmp) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => buf.extend_from_slice(&tmp[..n]),
                    }
                }
                seen.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(String::from_utf8_lossy(&buf).to_string());
                let resp = format!(
                    "HTTP/1.1 {code} X\r\nContent-Type: application/json\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes());
                let _ = sock.flush();
            }
        });
        Stub {
            base: format!("http://{addr}"),
            requests,
        }
    }

    impl Stub {
        fn seen(&self) -> Vec<String> {
            self.requests
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
        }
    }

    /// 一页目录的响应体（`apiList` 仍是被转义的字符串，形状与实抓一致）。
    fn catalog_body(ids: &[String], page_no: usize) -> String {
        let list: Vec<serde_json::Value> = ids
            .iter()
            .map(|id| {
                json!({
                    "resId": id,
                    "resTitle": format!("数据集 {id}"),
                    "officeName": "某局",
                    "openLevelName": "无条件开放",
                    "openFieldCount": "3",
                    "recordTotal": "10",
                    "updateCycle": "存档",
                    "dataUpdateTime": "2026-01-01 00:00:00"
                })
            })
            .collect();
        let inner = json!({
            "count": 0, "prev": 0, "last": 0, "next": page_no + 1, "first": 0,
            "pageSize": PAGE_SIZE, "pageNo": page_no,
            "otherData": {"cityCount": 1743, "countyCount": 1038},
            "list": list
        });
        json!({"result": "true", "apiList": inner.to_string()}).to_string()
    }

    fn ids(n: usize) -> Vec<String> {
        ids_from(0, n)
    }

    fn ids_from(start: usize, n: usize) -> Vec<String> {
        (start..start + n)
            .map(|i| format!("29200/{i:08}"))
            .collect()
    }

    /// 表单字段是平台的契约：`pageNo` / `pageSize` 写错时平台**不报错**，
    /// 只安静地给第一页。所以这里断言的是实际发出去的字节，不是我们的意图。
    #[test]
    fn catalog_request_carries_page_no_and_size() {
        let s = stub(vec![(200, catalog_body(&ids(2), 1))]);
        let src = SzSource::with_base(&s.base);
        let all = src.catalog_all(1).expect("短页即末页，一页就到底");
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].id, "29200_00000000", "斜杠在入口换成下划线");

        let req = s.seen();
        assert_eq!(req.len(), 1, "短页之后不该再翻页");
        assert!(
            req[0].starts_with("POST /data/api/findPageByParams"),
            "{}",
            req[0]
        );
        assert!(req[0].contains("pageNo=1"), "缺 pageNo=1：{}", req[0]);
        assert!(
            req[0].contains(&format!("pageSize={PAGE_SIZE}")),
            "缺分页大小：{}",
            req[0]
        );
    }

    /// 满页之后必须拿着 `pageNo=2` 去翻，短页才收尾。
    #[test]
    fn full_page_is_followed_by_the_next_page_no() {
        let s = stub(vec![
            (200, catalog_body(&ids(PAGE_SIZE), 1)),
            (200, catalog_body(&ids_from(PAGE_SIZE, 1), 2)),
        ]);
        let src = SzSource::with_base(&s.base);
        let all = src.catalog_all(1).expect("两页拿全");
        assert_eq!(all.len(), PAGE_SIZE + 1);
        let req = s.seen();
        assert_eq!(req.len(), 2);
        assert!(
            req[1].contains("pageNo=2"),
            "第二页没带 pageNo=2：{}",
            req[1]
        );
    }

    /// 网络 / 服务端错误重试到成功；这跟「形状错」不同：后者重试三次还是错。
    #[test]
    fn server_errors_are_retried_before_giving_up() {
        let s = stub(vec![
            (500, "{}".to_string()),
            (503, "{}".to_string()),
            (200, catalog_body(&ids(2), 1)),
        ]);
        let src = SzSource::with_base(&s.base);
        let all = src.catalog_all(1).expect("第三次应成功");
        assert_eq!(all.len(), 2);
        assert_eq!(s.seen().len(), 3, "两次失败后重试了一次");
    }

    /// 形状错不重试：省下的两轮不会让 HTML 变成 JSON，只会让错误晚到一秒。
    #[test]
    fn shape_error_is_not_retried() {
        let s = stub(vec![(200, "<html>首页</html>".to_string())]);
        let src = SzSource::with_base(&s.base);
        let err = src.catalog_all(1).unwrap_err().to_string();
        assert!(err.contains("不是 JSON"), "{err}");
        assert_eq!(s.seen().len(), 1, "形状错不该重试");
    }
}
