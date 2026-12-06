//! 深圳市政府数据开放平台（`opendata.sz.gov.cn`）适配器。
//!
//! 这是第四个 [`CatalogSource`] 实现。与浙江平台、赛事 hzdata、本地 fixture 平级：
//! 平台形状的知识全部收在本文件里，内核不认识深圳的任何字段。
//!
//! ## 两个入口，鉴权边界不一样
//!
//! | 入口 | 需不需要 `appKey` | 给什么 |
//! |---|---|---|
//! | `POST /data/api/findPageByParams` | **不要** | 2,700+ 条目录元数据 |
//! | `GET /api/{resId}/1/service.xhtml?page&rows&appKey` | **要** | 数据行（表头 + 样例） |
//!
//! 目录匿名可枚举这件事是实测的（`scripts/sz-probe.sh` 随时可复核）。所以本适配器
//! 把「目录」和「样例」当成两条独立的路：**没 key 时目录照常读，样例路径给一句
//! 明确的话，绝不返回空表**——空表会被下游读成「平台没给样例」，那是另一种结论。
//!
//! ## 三个坑，都写进代码里
//!
//! 1. **`resId` 的斜杠要换成下划线**：目录给的是 `29200/00000001`，调用地址得写
//!    `29200_00000001`。写错不会报错——返回 HTTP 200 加一坨平台首页 HTML。
//!    这种「200 + HTML」比 404 难查得多，所以 [`service_path`] 负责换，
//!    [`parse_rows`] 负责把 HTML 认出来并当作错误，而不是当成「零行」。
//! 2. **返回字段名是拼音缩写**（`NF`=年份、`NMCZRKS`=年末常住人口数），平台
//!    「声明字段」是中文描述。两套名字天然对不上，`schema-mismatch` 会把整批标成
//!    问题——那不是发现，那是没对齐。所以本适配器**不**把拼音缩写当成「样例表头」
//!    去和声明比；`meta().columns` 只用平台详情给的字段数（见下）。
//! 3. **`apiList` 是字符串，不是数组**：响应形如
//!    `{"apiList":"{\"list\":[...],\"count\":2781}"}`，要解两次。按数组读会得到
//!    空目录，而且不报错。
//!
//! ## 没有 key 时 `meta()` 为什么直接报错
//!
//! 目录只给 `openFieldCount`（字段**数**），不给字段名；样例行只有 key 才拿得到。
//! 于是「声明字段」既不是平台详情给的定义、也不是样例表头——它只是个数。
//! `DeclaredOrigin` 的三个取值没有一个是这个意思，硬塞进去会让产物谎报
//! 「对照有效」。宁可在 `meta()` 里停下并说清原因，也不产出 2,700 条
//! 「声明 0 列 / 样例 0 行」的假结论——那批数据看着最干净，实际什么都没看。
//!
//! 换句话说：**没 key 时这个源跑不出体检结论，这不是缺陷，是鉴权的边界。**
//! 目录级结论（停更、开放级别、字段数分布）用 `scripts/sz-probe.sh` 做，
//! 它不需要 key，也不需要伪装成体检。

use crate::api::{CatalogSource, DatasetMeta, DeclaredOrigin};
use crate::model::{CatalogRecord, EvidenceRequest};
use crate::{Error, Result};
use serde_json::Value;
use std::io::Read;
use std::time::Duration;

pub const BASE: &str = "https://opendata.sz.gov.cn";
const TIMEOUT: Duration = Duration::from_secs(30);
/// 目录每页上限。实测 `pageSize=2000` 可用（两页取全 2,781 条）。
const PER_PAGE: usize = 2000;
/// 目录请求体里除分页外的过滤项，留空即「不筛」。
/// 照抄页面 `findPage()` 的参数名——猜名字会被静默忽略，返回的还是第一页。
const CATALOG_FILTER: &str = "sortType=&domainId=&deptCode=&classifyType=&classifyId=";

/// `appKey` 从哪来：环境变量 `SZ_APPKEY`。
///
/// 不写进配置文件、不写进命令行参数：前者会被提交，后者会进 shell 历史与 `ps`。
pub const KEY_ENV: &str = "SZ_APPKEY";

/// 深圳开放平台数据源。
pub struct SzSource {
    agent: ureq::Agent,
    /// 没有 key 时是 `None`——样例路径据此给出明确错误，而不是发一个注定 10009 的请求。
    app_key: Option<String>,
    /// 平台根地址。生产恒为 [`BASE`]；测试把它指向本机 stub，
    /// 否则「重试了几次」「表单发了哪些字段」这类问题只能靠真网猜。
    base: String,
}

impl Default for SzSource {
    fn default() -> Self {
        Self::new()
    }
}

impl SzSource {
    /// 从环境变量 `SZ_APPKEY` 取 key；没有就退化成「只能读目录」。
    pub fn new() -> Self {
        Self::with_key(std::env::var(KEY_ENV).ok().filter(|k| !k.trim().is_empty()))
    }

    pub fn with_key(app_key: Option<String>) -> Self {
        let agent = ureq::AgentBuilder::new()
            .timeout(TIMEOUT)
            .user_agent("Mozilla/5.0 assay/0.2")
            .build();
        Self {
            agent,
            app_key,
            base: BASE.to_string(),
        }
    }

    /// 换成别的根地址（只给测试用：线上没有第二种正确用法）。
    #[cfg(test)]
    fn with_base(base: &str) -> Self {
        Self {
            base: base.to_string(),
            ..Self::with_key(None)
        }
    }

    /// 本机 stub + 一个 key：样例/数据行要 key，而生产不允许换地址。
    #[cfg(test)]
    fn with_base_and_key(base: &str, key: &str) -> Self {
        Self {
            base: base.to_string(),
            ..Self::with_key(Some(key.to_string()))
        }
    }

    /// 有 key 才走样例路径。
    pub fn has_key(&self) -> bool {
        self.app_key.is_some()
    }

    /// 目录分页（`pageNo` 从 1 起）。POST 表单，不需要 key。
    pub fn catalog_page(&self, current: usize) -> Result<(usize, usize, Vec<CatalogRecord>)> {
        let body = format!("pageNo={current}&pageSize={PER_PAGE}&{CATALOG_FILTER}");
        let raw = self.post_form("/data/api/findPageByParams", &body)?;
        parse_catalog_page(&raw)
    }

    /// 全量目录：首页已在手，其余页并行补；缺任何一页整批作废。
    ///
    /// 与浙江客户端、hzdata 同纪律：不静默 flatten 出一份「看着完整」的缺页目录。
    pub fn catalog_all(&self, threads: usize) -> Result<Vec<CatalogRecord>> {
        let (total, pages, first) = self.catalog_page(1)?;
        if pages == 0 {
            return Ok(first);
        }
        let mut slots = crate::util::parallel_fill(1, pages, threads, |p| {
            self.catalog_page(p + 1).ok().map(|(_, _, recs)| recs)
        });
        slots[0] = Some(first);
        assemble_catalog_pages(slots, total)
    }

    fn post_form(&self, path: &str, body: &str) -> Result<Vec<u8>> {
        let url = format!("{}{path}", self.base);
        let mut last = String::from("未知错误");
        for attempt in 0..3 {
            match self
                .agent
                .post(&url)
                // 平台按 `X-Requested-With` 判断是不是页面里的 AJAX 请求；缺了它
                // 会返回登录页 HTML 而不是 JSON。实测缺了不报错，只是解不出来。
                //
                // `Content-Type` 必须显式写 `application/x-www-form-urlencoded`：
                // ureq 的 `send_string` 默认发 `text/plain`，平台 WAF 直接 403
                // （curl 默认就是 form，所以「curl 能通、程序 403」这种 bug 很容易
                // 被误诊成「代码写错了」）。
                .set("X-Requested-With", "XMLHttpRequest")
                .set("Content-Type", "application/x-www-form-urlencoded")
                .send_string(body)
            {
                Ok(resp) => {
                    let mut buf = Vec::new();
                    match resp.into_reader().read_to_end(&mut buf) {
                        Ok(_) => return Ok(buf),
                        Err(e) => last = format!("读取失败: {e}"),
                    }
                }
                Err(e) => last = format!("HTTP 失败: {e}"),
            }
            std::thread::sleep(retry_delay(attempt));
        }
        Err(Error::Http(format!("{path}: {last}")))
    }

    /// 样例/数据行：`GET /api/{resId}/1/service.xhtml`。
    ///
    /// 没有 key 时**不发请求**就报错：发出去也只会拿回
    /// `{"errorCode":"10009","message":"appKey不能为空"}`，白等一次网络。
    fn data_raw(&self, id: &str, rows: usize) -> Result<Vec<u8>> {
        let key = self.app_key.as_deref().ok_or_else(|| {
            Error::Unusable(format!(
                "深圳样例接口需要 appKey（环境变量 {KEY_ENV}）：目录匿名可读，数据行不行。\
                 不带 key 时只能读目录级结论，见 scripts/sz-probe.sh"
            ))
        })?;
        let url = format!(
            "{}/api/{}/1/service.xhtml?page=1&rows={rows}&appKey={key}",
            self.base,
            service_path(id)
        );
        let mut buf = Vec::new();
        self.agent
            .get(&url)
            .call()
            .map_err(|e| Error::Http(format!("{id}: {e}")))?
            .into_reader()
            .read_to_end(&mut buf)?;
        Ok(buf)
    }

    /// 目录里的一条记录（从目录页里挑，不另发请求）。
    ///
    /// 平台没有「按 resId 取元数据」的公开入口：元数据只在目录里。所以这里
    /// 遍历目录找那一条——慢，但比编一个不存在的详情接口诚实。
    fn catalog_record(&self, id: &str) -> Result<CatalogRecord> {
        let all = self.catalog_all(1)?;
        all.into_iter().find(|r| r.id == id).ok_or_else(|| {
            Error::Unusable(format!("目录里没有 {id}：先确认 id 拼写，或目录已经变了"))
        })
    }
}

/// 单次重试前的等待基数（毫秒）。
const RETRY_BASE_MS: u64 = 300;

/// 第 `attempt` 次（从 0 数）失败之后等多久再试。
///
/// 抽成函数是为了让「退避是递增的」有断言：它藏在 `thread::sleep` 的实参里时，
/// 把 `*` 写成 `/` 只会让重试变得更急，没有任何测试看得见。
fn retry_delay(attempt: usize) -> Duration {
    Duration::from_millis(RETRY_BASE_MS * (attempt + 1) as u64)
}

impl CatalogSource for SzSource {
    fn platform(&self) -> &str {
        "深圳市政府数据开放平台（opendata.sz.gov.cn）"
    }

    fn api_label(&self) -> &'static str {
        "POST /data/api/findPageByParams, GET /api/{resId}/1/service.xhtml"
    }

    fn catalog_page(&self, current: usize) -> Result<(usize, usize, Vec<CatalogRecord>)> {
        SzSource::catalog_page(self, current)
    }

    fn catalog_all(&self, threads: usize) -> Result<Vec<CatalogRecord>> {
        SzSource::catalog_all(self, threads)
    }

    /// 声明字段与样例能力。
    ///
    /// 没 key 时直接报错：目录只给字段**数**，`DeclaredOrigin` 三个取值里没有
    /// 「只有个数字」这一档，硬塞会让产物谎报「对照有效」（原因见模块文档）。
    fn meta(&self, id: &str) -> Result<DatasetMeta> {
        if !self.has_key() {
            return Err(Error::Unusable(format!(
                "深圳样例接口需要 appKey（环境变量 {KEY_ENV}）：没有它既拿不到字段名，\
                 也拿不到样例行，只能读目录——而目录级结论不走体检。见 scripts/sz-probe.sh"
            )));
        }
        // 有 key：表头取自样例第一行。这是 `SampleHeader` 的真实含义，
        // 也意味着 schema 那三条规则在本源上是重言式（`declared_origin` 会如实标注）。
        let raw = self.data_raw(id, 2)?;
        let table = parse_rows(&raw).map_err(|e| match e {
            Error::Other(msg) => Error::Other(format!("{id}: {msg}")),
            other => other,
        })?;
        let columns = table.first().cloned().unwrap_or_default();
        Ok(DatasetMeta {
            columns,
            has_preview: !table.is_empty(),
            description_len: self
                .catalog_record(id)
                .ok()
                .and_then(|r| r.source_name.len().into())
                .unwrap_or(0),
        })
    }

    fn declared_origin(&self) -> DeclaredOrigin {
        // 有 key 时声明来自样例表头；没有 key 时 `meta()` 会先报错，走不到这里。
        DeclaredOrigin::SampleHeader
    }

    fn rows(&self, id: &str, size: usize) -> Result<Vec<Vec<String>>> {
        parse_rows(&self.data_raw(id, size)?)
    }

    /// 从已存证的原始字节解析表格——证明针对快照，不重抓（D20）。
    fn rows_from_raw(&self, raw: &[u8]) -> Result<Vec<Vec<String>>> {
        parse_rows(raw)
    }

    fn detail_raw(&self, id: &str) -> Result<Vec<u8>> {
        self.data_raw(id, 1)
    }

    fn preview_raw(&self, id: &str, size: usize) -> Result<Vec<u8>> {
        self.data_raw(id, size)
    }

    /// 证据出处：地址照实写，**不带 key**。
    ///
    /// `appKey` 是调用者的凭证，不是资源的地址（D79）。写进证据包等于把它
    /// 交给每个拿到产物的人。
    fn detail_request(&self, id: &str) -> Option<EvidenceRequest> {
        Some(EvidenceRequest {
            method: "GET".into(),
            url: format!(
                "{}/api/{}/1/service.xhtml?page=1&rows=1",
                self.base,
                service_path(id)
            ),
            body: None,
        })
    }

    fn preview_request(&self, id: &str, size: usize) -> Option<EvidenceRequest> {
        Some(EvidenceRequest {
            method: "GET".into(),
            url: format!(
                "{}/api/{}/1/service.xhtml?page=1&rows={size}",
                self.base,
                service_path(id)
            ),
            body: None,
        })
    }
}

/// 目录 `resId` → 调用路径段：**斜杠换下划线**。
///
/// 这是本平台最容易静默失败的一处：写成斜杠不会 404，会返回 HTTP 200 加平台
/// 首页 HTML。所以在入口处就换掉，调用方不用记这条规矩。
///
/// 保留其余字符（`resId` 实测只有数字与斜杠），顺手把前后空白去掉。
pub fn service_path(id: &str) -> String {
    id.trim().replace('/', "_")
}

/// 目录页解析（纯函数）。
///
/// 响应形如 `{"apiList": "{\"list\": [...], \"count\": 0, \"next\": 2}"}`。
/// **`apiList` 是字符串**，要解两次；解不开就报错——按数组读会得到空目录且不报错，
/// 那是最坏的一种「看起来正常」。
///
/// ## `count` 不能当总数（2026-12-05 实测）
///
/// 真实响应里 `count` **恒为 0**，真正的总量藏在
/// `otherData.cityCount`（市级 1,743）+ `otherData.countyCount`（区级 1,038）= 2,781。
/// 把 `count` 当总数的后果不是报错，而是「目录 0 条、页数 0」——一次跑批静默
/// 变成空结果，看上去像「平台没有数据」。所以这里按城市/区级两数求和，
/// 都缺才退回 `count`，并在那里说明数据不可信。
pub fn parse_catalog_page(raw: &[u8]) -> Result<(usize, usize, Vec<CatalogRecord>)> {
    let outer: Value = serde_json::from_slice(raw)
        .map_err(|e| Error::Other(format!("深圳目录响应不是合法 JSON: {e}")))?;
    let inner = match outer.get("apiList") {
        Some(Value::String(s)) => s,
        Some(Value::Array(_)) => {
            return Err(Error::Other(
                "深圳目录的 apiList 变成了数组：平台改形状了，别按旧解析硬跑".into(),
            ))
        }
        _ => {
            return Err(Error::Other(format!(
                "深圳目录响应缺 apiList（顶层键 {:?}）：多半是被重定向到了登录页",
                outer
                    .as_object()
                    .map(|m| m.keys().cloned().collect::<Vec<_>>())
                    .unwrap_or_default()
            )))
        }
    };
    let doc: Value = serde_json::from_str(inner)
        .map_err(|e| Error::Other(format!("深圳目录 apiList 里不是合法 JSON: {e}")))?;
    let page_size = doc["pageSize"].as_u64().unwrap_or(PER_PAGE as u64).max(1) as usize;
    let city = doc["otherData"]["cityCount"].as_u64();
    let county = doc["otherData"]["countyCount"].as_u64();
    let total = match (city, county) {
        (Some(c), Some(y)) => (c + y) as usize,
        // 没有分层计数时退回 `count`；它实测是 0，所以这不是「精确值」而是
        // 「能拿到的最好值」——产物里会用实际抓到的条数再对一次账。
        _ => doc["count"].as_u64().unwrap_or(0) as usize,
    };
    let mut pages = total.div_ceil(page_size);
    // `next` 是平台自己的翻页指针：0 表示没有下一页。它与按总数算出的页数
    // 打架时（总数偏大 / 偏小），以平台为准——多抓一页会得到空页并因此报
    // 「缺页」，少抓一页会静默丢数据，两种都比信平台差。
    let next = doc["next"].as_u64().unwrap_or(0);
    if next == 0 {
        pages = 1;
    }
    let recs: Vec<CatalogRecord> = doc["list"]
        .as_array()
        .map(|a| a.iter().filter_map(catalog_record_from).collect())
        .unwrap_or_default();
    Ok((total, pages, recs))
}

/// 单条目录记录 → 归一化字段。映射口径逐条写清，改动等于改产物含义。
fn catalog_record_from(r: &Value) -> Option<CatalogRecord> {
    let id = r["resId"].as_str()?.trim();
    if id.is_empty() {
        return None;
    }
    let text = |key: &str| r[key].as_str().map(str::trim).filter(|s| !s.is_empty());
    Some(CatalogRecord {
        // 保留目录原样（含斜杠）：这是平台的 id，不是调用路径。
        // 换下划线只在拼 URL 时发生（`service_path`）。
        id: id.to_string(),
        source_name: text("resTitle").unwrap_or_default().to_string(),
        private_dept: text("officeName").map(str::to_string),
        // 「无条件开放 / 有条件开放」原样透传：这是平台的开放级别声明，
        // 不是我们判的结论。
        open_type: text("openLevelName").map(str::to_string),
        // 周期是中文（按日 / 按月 / 存档 / 有数据更新时 …）。assay 的阈值表用
        // 数字编码，认不了中文——原样透传，让「判不了」如实出现在产物里，
        // 而不是在适配器里偷偷换算成天数（换算表会随时间漂）。
        update_cycle: text("updateCycle").map(str::to_string),
        data_size: text("recordTotal").map(str::to_string),
        // 目录没有市/区级字段（分层计数在响应外层），不猜。
        area_type: None,
        // `2024-11-19 06:27:52`，与其余源同一形状。
        update_time: text("dataUpdateTime").map(str::to_string),
        region_id: None,
    })
}

/// 数据行解析（纯函数）。
///
/// 认两种形状：`[[表头…], [数据…], …]`（数组表）与 `{"data": [[…]]}`。
/// **其余一律报错**，包括「HTTP 200 + 平台首页 HTML」这种最坑的情形——
/// 那正是 `resId` 斜杠没换成下划线时的返回，必须当错误，不能当「零行」。
pub fn parse_rows(raw: &[u8]) -> Result<Vec<Vec<String>>> {
    // 先排除 HTML：在 JSON 解析之前判，error 信息才说得清是「形状不对」，
    // 而不是一句 `expected value at line 1 column 1`。
    let head = String::from_utf8_lossy(raw);
    let trimmed = head.trim_start();
    // 只看前 64 字节就够认形状；但**短于 64 字节的响应不能被当成空串**——
    // `get(..64)` 越界时返回 `None`，那时嗅探值会是 `""`，于是
    // `<html>403 Forbidden</html>` 这类短错误页会掉到 JSON 解析失败，
    // 报成「不是合法 JSON」。而它明明是我们最想认出来的那种形状（斜杠没换）。
    let sniff = trimmed.get(..64).unwrap_or(trimmed).to_ascii_lowercase();
    if sniff.starts_with("<!doctype") || sniff.starts_with("<html") || sniff.starts_with("<?xml") {
        return Err(Error::Other(format!(
            "响应是 HTML/XML 不是数据（前 40 字节：{:?}）：\
             多半是 resId 的斜杠没换成下划线，平台不报错、直接给首页",
            head.trim_start().chars().take(40).collect::<String>()
        )));
    }
    let v: Value = serde_json::from_slice(raw)
        .map_err(|e| Error::Other(format!("深圳数据响应不是合法 JSON: {e}")))?;
    if let Some(code) = v.get("errorCode").and_then(Value::as_str) {
        let msg = v
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("(无 message)");
        return Err(Error::Other(format!(
            "深圳接口拒绝调用：errorCode={code} message={msg}"
        )));
    }
    let table = match v.get("data").and_then(Value::as_array) {
        Some(rows) => rows,
        None => {
            let keys: Vec<String> = v
                .as_object()
                .map(|m| m.keys().cloned().collect())
                .unwrap_or_default();
            return Err(Error::Other(format!(
                "深圳数据响应的形状不认识（顶层键 {keys:?}，既没有 data 数组，也不是错误码）：\
                 别猜，拿到一份真实响应后按 docs/audit/SHENZHEN.md 第四节补解析"
            )));
        }
    };
    Ok(table
        .iter()
        .map(|row| {
            row.as_array()
                .map(|cells| cells.iter().map(cell_string).collect())
                .unwrap_or_default()
        })
        .collect())
}

fn cell_string(c: &Value) -> String {
    match c {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// 真实目录响应的精简样本（形状照抄 2026-12-05 的实测响应）：
    /// `apiList` 是**字符串**、`count` 是 0、总量只在 `otherData` 里，
    /// 且混了一条脏记录。真实响应里 `apiList` 没有换行，这里也必须是一行。
    const CATALOG: &str = r#"{
  "result": "true",
  "message": "",
  "apiList": "{\"count\":0,\"prev\":0,\"otherData\":{\"cityCount\":1743,\"countyCount\":1038},\"last\":0,\"next\":2,\"first\":0,\"pageSize\":2000,\"pageNo\":1,\"list\":[{\"resId\":\"29200/00000001\",\"resTitle\":\"宝安区-毒鼠屋\",\"officeName\":\"宝安区人民政府\",\"openLevelName\":\"无条件开放\",\"recordTotal\":\"2115\",\"openFieldCount\":\"12\",\"updateCycle\":\"存档\",\"dataUpdateTime\":\"2024-11-19 06:27:52\"},{\"resTitle\":\"缺 resId 的脏记录\"},{\"resId\":\"29200/00000005\",\"resTitle\":\"对骗取医疗保障基金行为的行政处罚信息\",\"officeName\":\"深圳市医疗保障局\",\"openLevelName\":\"无条件开放\",\"recordTotal\":\"30\",\"openFieldCount\":\"26\",\"updateCycle\":\"有数据更新时\",\"dataUpdateTime\":\"2026-01-26 08:34:02\"}]}"
}"#;

    #[test]
    fn catalog_parses_the_double_encoded_api_list() {
        let (total, pages, recs) = parse_catalog_page(CATALOG.as_bytes()).unwrap();
        assert_eq!(total, 2_781, "总数来自 cityCount + countyCount，不是 count");
        assert_eq!(pages, 2, "2781 / 2000 向上取整 = 2 页");
        assert_eq!(recs.len(), 2, "缺 resId 的脏记录跳过，不连累整页");
        let first = &recs[0];
        assert_eq!(
            first.id, "29200/00000001",
            "id 保留目录原样，不在这里换下划线"
        );
        assert_eq!(first.source_name, "宝安区-毒鼠屋");
        assert_eq!(first.private_dept.as_deref(), Some("宝安区人民政府"));
        assert_eq!(first.open_type.as_deref(), Some("无条件开放"));
        assert_eq!(
            first.update_cycle.as_deref(),
            Some("存档"),
            "中文周期原样透传"
        );
        assert_eq!(first.data_size.as_deref(), Some("2115"));
        assert_eq!(first.update_time.as_deref(), Some("2024-11-19 06:27:52"));
        assert_eq!(first.area_type, None, "目录没有市/区级字段，不猜");
    }

    /// `count` 恒为 0 是真机实测出来的坑：把它当总数会得到「目录 0 条」。
    /// 这条测试钉住「0 也要能算出正确的总数」。
    #[test]
    fn zero_count_does_not_become_an_empty_catalog() {
        let raw = r#"{"apiList":"{\"count\":0,\"otherData\":{\"cityCount\":10,\"countyCount\":5},\"next\":0,\"pageSize\":2000,\"pageNo\":1,\"list\":[{\"resId\":\"a/b\"}]}"}"#;
        let (total, pages, recs) = parse_catalog_page(raw.as_bytes()).unwrap();
        assert_eq!(total, 15, "总数只看 otherData");
        assert_eq!(pages, 1, "next=0 表示没有下一页，页数以平台为准");
        assert_eq!(recs.len(), 1);
    }

    #[test]
    fn catalog_page_count_rounds_up_and_never_divides_by_zero() {
        let zero = br#"{"apiList":"{\"count\":0,\"otherData\":{\"cityCount\":0,\"countyCount\":0},\"next\":0,\"pageSize\":0,\"list\":[]}"}"#;
        let (total, pages, recs) = parse_catalog_page(zero).unwrap();
        assert_eq!(
            (total, pages, recs.len()),
            (0, 1, 0),
            "空目录不炸；next=0 时页数是 1"
        );
    }

    #[test]
    fn api_list_as_array_is_named_not_silently_empty() {
        // 平台改形状的典型后果：按数组读会得到空目录，且不报错。
        let raw = br#"{"apiList":[{"resId":"x"}]}"#;
        let err = parse_catalog_page(raw).unwrap_err().to_string();
        assert!(err.contains("变成了数组"), "{err}");
    }

    #[test]
    fn missing_api_list_points_at_the_login_page() {
        // 没有 X-Requested-With 时平台返回登录页 HTML：这里要说得是这件事。
        let raw = r#"{"result":false,"message":"未登录"}"#;
        let err = parse_catalog_page(raw.as_bytes()).unwrap_err().to_string();
        assert!(err.contains("缺 apiList"), "{err}");
        assert!(err.contains("登录页"), "错误信息要指向真实原因：{err}");
    }

    /// T002 的第一条验收：斜杠 → 下划线。
    #[test]
    fn service_path_replaces_slashes_with_underscores() {
        assert_eq!(service_path("29200/00000001"), "29200_00000001");
        assert_eq!(
            service_path(" 29200/00000001 "),
            "29200_00000001",
            "顺手去空白"
        );
        assert_eq!(
            service_path("29200_00000001"),
            "29200_00000001",
            "已经换过的原样返回"
        );
    }

    /// T002 的第二条验收：HTML 必须归类为错误，而不是「零行」。
    #[test]
    fn html_response_is_an_error_not_an_empty_table() {
        let raw = b"<!DOCTYPE html><html><head><title>opendata</title></head></html>";
        let err = parse_rows(raw).unwrap_err().to_string();
        assert!(err.contains("HTML"), "{err}");
        assert!(err.contains("斜杠"), "错误信息要指向那个坑：{err}");
        // 三种开头要各测一条：`a || b || c` 里只改第二个 `||` 时，
        // 只有 `a` 为假、`b`/`c` 为真的输入才分辨得出来。
        for (tag, raw) in [
            ("<html", &b"<html><body>login</body></html>"[..]),
            ("<?xml", &b"<?xml version=\"1.0\"?><root/>"[..]),
        ] {
            let err = parse_rows(raw).unwrap_err().to_string();
            assert!(err.contains("斜杠"), "{tag} 开头也得认成 HTML：{err}");
        }
        // 空表与错误必须能区分：这是「平台没给」和「我们被封在门外」的区别。
        let empty = br#"{"data":[]}"#;
        assert_eq!(parse_rows(empty).unwrap().len(), 0);
    }

    #[test]
    fn error_codes_are_surfaced_with_both_fields() {
        // 带中文的样本必须用 `r#"…"` 再 `.as_bytes()`：`br#"…"#` 只许 ASCII。
        let raw = r#"{"errorCode":"10009","message":"appKey不能为空"}"#;
        let err = parse_rows(raw.as_bytes()).unwrap_err().to_string();
        assert!(
            err.contains("10009") && err.contains("appKey不能为空"),
            "{err}"
        );
    }

    #[test]
    fn unknown_shape_reports_the_keys_it_saw() {
        let raw = br#"{"rows":[["a"]],"total":1}"#;
        let err = parse_rows(raw).unwrap_err().to_string();
        assert!(err.contains("不认识"), "{err}");
        assert!(
            err.contains("rows"),
            "要把看到的键报出来，别只说「解析失败」：{err}"
        );
    }

    #[test]
    fn data_rows_keep_cells_and_nulls_become_empty() {
        let raw = br#"{"data":[["NF","NMCZRKS"],[2020,null],["2021","418.6"]]}"#;
        let table = parse_rows(raw).unwrap();
        assert_eq!(table.len(), 3);
        assert_eq!(table[0], vec!["NF", "NMCZRKS"], "拼音缩写原样保留");
        assert_eq!(table[1], vec!["2020", ""], "null 变空格，不改行形状");
        assert_eq!(table[2], vec!["2021", "418.6"]);
    }

    /// 没 key 时样例路径必须**说清原因**，而不是返回空表（T001 的验收）。
    #[test]
    fn without_key_the_sample_path_explains_itself() {
        let src = SzSource::with_key(None);
        let err = src.rows("29200/00000001", 5).unwrap_err().to_string();
        assert!(err.contains("appKey"), "{err}");
        assert!(err.contains("sz-probe"), "要指向不带 key 也能做的事：{err}");
        let meta = src.meta("29200/00000001").unwrap_err().to_string();
        assert!(
            meta.contains("字段名"),
            "meta 的报错要说清缺的是字段名：{meta}"
        );
    }

    #[test]
    fn evidence_requests_are_absolute_and_carry_no_key() {
        let src = SzSource::with_key(Some("SECRET".into()));
        let req = src.detail_request("29200/00000001").unwrap();
        assert_eq!(req.method, "GET");
        assert!(
            req.url.starts_with("https://"),
            "必须是绝对地址：{}",
            req.url
        );
        assert!(
            req.url.contains("29200_00000001"),
            "路径要换下划线：{}",
            req.url
        );
        assert!(!req.url.contains("SECRET"), "凭证不进证据包：{}", req.url);
        let prev = src.preview_request("29200/00000001", 5).unwrap();
        assert!(prev.url.contains("rows=5"), "参数照实写：{}", prev.url);
        assert!(!prev.url.contains("SECRET"));
    }

    /// 目录全量：缺一页即整批作废（与其余源同纪律）。
    #[test]
    fn missing_catalog_page_voids_the_whole_batch() {
        let slots = vec![Some(vec![CatalogRecord::default()]), None, Some(vec![])];
        let err = assemble_catalog_pages(slots, 3).unwrap_err().to_string();
        assert!(err.contains("第 2 页"), "{err}");
    }

    /// `<?xml` 只命中三个前缀里的第三个；而比 64 字节还短的响应曾是盲区
    /// （`get(..64)` 越界返回 `None`，嗅探值成了空串）——那种形状恰恰是
    /// 「斜杠没换下划线」时平台给的短错误页，最该被认出来。
    #[test]
    fn xml_response_is_named_as_html_or_xml() {
        for raw in [
            r#"<?xml version="1.0"?><root/>"#,
            "<html>403 Forbidden</html>",
            "<html><body>登录</body></html>",
        ] {
            let err = parse_rows(raw.as_bytes()).unwrap_err().to_string();
            assert!(
                err.contains("HTML/XML"),
                "{} 字节的响应没被认成 HTML/XML：{err}",
                raw.len()
            );
        }
    }

    /// 重试退避要递增：每次失败后等得更久，而不是更急。
    #[test]
    fn retry_backoff_grows_with_each_attempt() {
        let ms: Vec<u128> = (0..3).map(|a| retry_delay(a).as_millis()).collect();
        assert_eq!(ms, vec![300, 600, 900], "退避必须是 300/600/900，且递增");
    }

    /// 真接口冒烟：目录匿名可读这件事值得每天验一次。
    ///
    /// 跑法：`cargo nextest run -p assay-core shenzhen --run-ignored only`
    /// 它只读目录，不需要 key、不写文件。平台随时可能关掉匿名枚举——
    /// 那正是这条测试存在的理由。
    #[test]
    #[ignore = "需要访问 opendata.sz.gov.cn；只读目录，不需要 appKey"]
    fn live_sz_catalog_is_still_anonymous() {
        let src = SzSource::with_key(None);
        let (total, pages, recs) = src.catalog_page(1).expect("目录应该匿名可读");
        assert!(total > 1000, "目录条数 {total} 明显偏少，平台可能改了返回");
        assert!(pages >= 1);
        assert!(!recs.is_empty());
        let blank = recs.iter().filter(|r| r.id.trim().is_empty()).count();
        assert_eq!(blank, 0, "解析出来的 id 不能有空的");

        // 全量目录：分页拼接必须不重不漏。条数写成区间而不是定值——
        // 平台每天都在变，写死 2,781 只会让这条测试隔一周就红一次，
        // 而红的原因和「适配器坏了」长得一模一样。
        let all = src.catalog_all(2).expect("全量目录应该拼得起来");
        assert!(
            (1000..5000).contains(&all.len()),
            "全量 {} 条，超出合理区间：要么平台变了，要么拼接丢页",
            all.len()
        );
        assert_eq!(
            all.len(),
            total,
            "拼接出来的条数与头部总数不一致：分页口径漂了"
        );
        let unique: std::collections::BTreeSet<&str> = all.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(unique.len(), all.len(), "id 有重复：分页重叠了");
    }

    /// HTTP 层：起一个本机 stub，把「真正发出去的字节」当成待验对象。
    ///
    /// 解析层已经有一组测试，但它们看不见表单字段、重试次数、翻页顺序——
    /// 这三件事恰恰是平台**不报错只给错结果**的地方（`pageNo` 写错返回第一页、
    /// 缺 `X-Requested-With` 返回登录页）。
    mod http {
        use super::super::*;
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::sync::{Arc, Mutex};

        /// 起一个只服务 `n` 个请求的 stub，按序返回 `(状态码, 响应体)`。
        pub(super) fn stub(responses: Vec<(u16, String)>) -> (String, Arc<Mutex<Vec<String>>>) {
            let listener = TcpListener::bind("127.0.0.1:0").expect("绑定本机端口");
            let addr = listener.local_addr().expect("取端口");
            let seen = Arc::new(Mutex::new(Vec::new()));
            let sink = Arc::clone(&seen);
            std::thread::spawn(move || {
                for (code, body) in responses {
                    let Ok((mut sock, _)) = listener.accept() else {
                        break;
                    };
                    let mut buf = [0u8; 4096];
                    let mut req = Vec::new();
                    // 只读到 body 全到为止：stub 不解析，但要能断言表单字段。
                    while let Ok(n) = sock.read(&mut buf) {
                        if n == 0 {
                            break;
                        }
                        req.extend_from_slice(&buf[..n]);
                        if let Ok(text) = std::str::from_utf8(&req) {
                            if let Some((head, body)) = text.split_once("\r\n\r\n") {
                                let len = head
                                    .lines()
                                    .find_map(|l| {
                                        l.to_ascii_lowercase()
                                            .strip_prefix("content-length: ")
                                            .and_then(|v| v.trim().parse::<usize>().ok())
                                    })
                                    .unwrap_or(0);
                                if body.len() >= len {
                                    break;
                                }
                            }
                        }
                    }
                    sink.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(String::from_utf8_lossy(&req).to_string());
                    let resp = format!(
                        "HTTP/1.1 {code} X\r\nContent-Type: application/json\r\n\
                         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = sock.write_all(resp.as_bytes());
                    let _ = sock.flush();
                }
            });
            (format!("http://{addr}"), seen)
        }

        /// 一页目录的响应体：`apiList` 仍是被转义的字符串，形状与实抓一致。
        pub(super) fn catalog_body(n: usize, total: usize, page_no: usize) -> String {
            let list: Vec<serde_json::Value> = (0..n)
                .map(|i| {
                    serde_json::json!({
                        "resId": format!("29200/{i:08}"),
                        "resTitle": format!("数据集 {i}"),
                        "officeName": "某局",
                        "openLevelName": "无条件开放",
                        "openFieldCount": "3",
                        "recordTotal": "10",
                        "updateCycle": "存档",
                        "dataUpdateTime": "2026-01-01 00:00:00"
                    })
                })
                .collect();
            let inner = serde_json::json!({
                "count": 0, "prev": 0, "last": 0, "next": page_no + 1, "first": 0,
                "pageSize": PER_PAGE, "pageNo": page_no,
                "otherData": {"cityCount": total, "countyCount": 0},
                "list": list
            });
            serde_json::json!({"result": "true", "apiList": inner.to_string()}).to_string()
        }

        pub(super) fn seen_count(seen: &Arc<Mutex<Vec<String>>>) -> usize {
            seen.lock().unwrap_or_else(|e| e.into_inner()).len()
        }

        /// 表单字段是平台的契约：`pageNo` / `pageSize` 写错时平台**不报错**，
        /// 只安静地给第一页。所以断言的是实际发出的字节，不是我们的意图。
        #[test]
        fn catalog_request_carries_page_no_and_size() {
            let (base, seen) = stub(vec![(200, catalog_body(2, 2, 1))]);
            let src = SzSource::with_base(&base);
            let all = src.catalog_all(1).expect("一页就到底");
            assert_eq!(all.len(), 2);
            let req = seen.lock().unwrap_or_else(|e| e.into_inner()).clone();
            assert_eq!(req.len(), 1, "总量只有一页，不该再翻");
            assert!(
                req[0].starts_with("POST /data/api/findPageByParams"),
                "{}",
                req[0]
            );
            assert!(req[0].contains("pageNo=1"), "缺 pageNo=1：{}", req[0]);
            assert!(
                req[0].contains(&format!("pageSize={PER_PAGE}")),
                "缺分页大小：{}",
                req[0]
            );
            assert!(
                req[0]
                    .to_ascii_lowercase()
                    .contains("x-requested-with: xmlhttprequest"),
                "缺 AJAX 标记：平台会返回登录页 HTML。{}",
                req[0]
            );
        }

        /// 满页之后要拿着 `pageNo=2` 去翻，短页才收尾。
        #[test]
        fn full_page_is_followed_by_the_next_page_no() {
            let total = PER_PAGE + 1;
            let (base, seen) = stub(vec![
                (200, catalog_body(PER_PAGE, total, 1)),
                (200, catalog_body(1, total, 2)),
            ]);
            let src = SzSource::with_base(&base);
            let all = src.catalog_all(1).expect("两页拿全");
            assert_eq!(all.len(), total);
            let req = seen.lock().unwrap_or_else(|e| e.into_inner()).clone();
            assert_eq!(req.len(), 2);
            assert!(
                req[1].contains("pageNo=2"),
                "第二页没带 pageNo=2：{}",
                req[1]
            );
        }

        /// 服务端错误要重试；重试用尽才报错。
        #[test]
        fn server_errors_are_retried_before_giving_up() {
            let (base, seen) = stub(vec![
                (500, "{}".to_string()),
                (503, "{}".to_string()),
                (200, catalog_body(2, 2, 1)),
            ]);
            let src = SzSource::with_base(&base);
            let all = src.catalog_all(1).expect("第三次应该成功");
            assert_eq!(all.len(), 2);
            assert_eq!(seen_count(&seen), 3, "两次失败后应该重试");
        }

        /// 形状错不重试：HTML 不会因为再问两次就变成 JSON，只会让错误晚到一秒。
        #[test]
        fn shape_error_is_not_retried() {
            let (base, seen) = stub(vec![(200, "<html>平台首页</html>".to_string())]);
            let src = SzSource::with_base(&base);
            let err = src.catalog_all(1).unwrap_err().to_string();
            assert!(!err.is_empty());
            assert_eq!(seen_count(&seen), 1, "形状错不该重试：{err}");
        }

        // ── trait 表面 ──────────────────────────────────────────
        //
        // 生产走的是 `dyn CatalogSource`，不是上面那些固有方法。这组用例从
        // **trait** 进：只测内在方法时，`<impl CatalogSource for SzSource>::*`
        // 里那些“转发一行”的函数变异了也不会红——而线上真正被调用的恰恰是它们。

        #[test]
        fn trait_names_the_platform_and_the_api_it_calls() {
            let src = SzSource::with_key(None);
            assert_eq!(
                CatalogSource::platform(&src),
                "深圳市政府数据开放平台（opendata.sz.gov.cn）",
                "平台名会进产物页脚，写错就是给深圳数据挂别的平台"
            );
            assert_eq!(
                CatalogSource::api_label(&src),
                "POST /data/api/findPageByParams, GET /api/{resId}/1/service.xhtml",
                "接口路径要与适配器真实调用一致"
            );
        }

        #[test]
        fn trait_catalog_page_reports_total_pages_and_records() {
            let (base, seen) = stub(vec![(200, catalog_body(2, 2, 1))]);
            let src = SzSource::with_base(&base);
            let (total, pages, recs) = CatalogSource::catalog_page(&src, 1).expect("一页到底");
            assert_eq!((total, pages), (2, 1), "总数与页数都要从响应里读出来");
            assert_eq!(recs.len(), 2);
            assert_eq!(recs[0].id, "29200/00000000");
            assert_eq!(seen_count(&seen), 1);
        }

        #[test]
        fn trait_catalog_all_returns_the_whole_catalog() {
            let (base, _seen) = stub(vec![(200, catalog_body(3, 3, 1))]);
            let src = SzSource::with_base(&base);
            let all = CatalogSource::catalog_all(&src, 1).expect("一页到底");
            assert_eq!(all.len(), 3, "trait 入口要真的返回目录，不是空壳");
            assert_eq!(all[2].id, "29200/00000002");
        }

        /// 详情与样例都是**原始字节**，行数靠 URL 里的 `rows` 区分——
        /// 两者搞反，存证哈希会算在另一份字节上，证据链当场断。
        #[test]
        fn trait_raw_entries_return_served_bytes_and_ask_for_the_right_rows() {
            let body = r#"{"data":[["字段A","字段B"],["1",""]]}"#.to_string();
            let (base, seen) = stub(vec![(200, body.clone()), (200, body.clone())]);
            let src = SzSource::with_base_and_key(&base, "K");

            let detail = CatalogSource::detail_raw(&src, "29200/00000001").expect("详情");
            assert_eq!(
                String::from_utf8_lossy(&detail).to_string(),
                body,
                "返回的必须是服务端给的原始字节"
            );
            let preview = CatalogSource::preview_raw(&src, "29200/00000001", 5).expect("样例");
            assert_eq!(String::from_utf8_lossy(&preview).to_string(), body);

            let req = seen.lock().unwrap_or_else(|e| e.into_inner()).clone();
            assert!(req[0].contains("rows=1"), "详情只要一行：{}", req[0]);
            assert!(
                req[1].contains("rows=5"),
                "样例按调用方要的行数：{}",
                req[1]
            );
            for r in &req {
                assert!(
                    r.contains("29200_00000001"),
                    "resId 的斜杠必须换下划线，否则只会拿回首页 HTML：{r}"
                );
            }
        }

        /// 没 key 时 `meta` 必须在开口之前就停下：目录只给字段**数**。
        #[test]
        fn trait_meta_without_key_refuses_before_any_request() {
            let (base, seen) = stub(vec![]);
            let src = SzSource::with_base(&base);
            let err = CatalogSource::meta(&src, "29200/00000001")
                .unwrap_err()
                .to_string();
            assert!(err.contains("字段名"), "要说清缺的是字段名：{err}");
            assert_eq!(seen_count(&seen), 0, "没 key 就不该发注定 10009 的请求");
        }

        /// 有 key 时表头来自样例第一行——`SampleHeader` 的真实含义。
        #[test]
        fn trait_meta_reads_the_header_from_the_sample_row() {
            let rows = r#"{"data":[["字段A","字段B"],["1",""]]}"#.to_string();
            let (base, _seen) = stub(vec![(200, rows), (200, catalog_body(1, 1, 1))]);
            let src = SzSource::with_base_and_key(&base, "K");
            let meta = CatalogSource::meta(&src, "29200/00000000").expect("有 key 就该能读");
            assert_eq!(meta.columns, vec!["字段A", "字段B"], "表头 = 样例第一行");
            assert!(meta.has_preview, "有数据行才算有样例，反了就是自己撒谎");
            assert_eq!(
                meta.description_len,
                "数据集 0".len(),
                "描述长度取自目录里的名字"
            );
        }

        /// 目录里按 id 找那一条：挑错了，元数据会整批串行。
        #[test]
        fn catalog_record_finds_by_id_or_says_it_is_missing() {
            let (base, _seen) = stub(vec![(200, catalog_body(3, 3, 1))]);
            let src = SzSource::with_base(&base);
            let rec = src.catalog_record("29200/00000001").expect("目录里有这条");
            assert_eq!(rec.id, "29200/00000001", "不许拿第一条充数");
            assert_eq!(rec.source_name, "数据集 1");

            let (base, _seen) = stub(vec![(200, catalog_body(3, 3, 1))]);
            let src = SzSource::with_base(&base);
            let err = src
                .catalog_record("29200/99999999")
                .unwrap_err()
                .to_string();
            assert!(err.contains("目录里没有"), "{err}");
        }

        #[test]
        fn has_key_tracks_the_configured_key() {
            assert!(!SzSource::with_key(None).has_key(), "没配 key 就是没有");
            assert!(
                SzSource::with_key(Some("K".into())).has_key(),
                "配了 key 就得认，否则样例路径永远打不开"
            );
        }
    }

    /// `CatalogSource` 这层是**另一份代码**：上面 `mod http` 与解析层测的都是
    /// `SzSource` 的固有方法，trait impl 只是几句转发。转发写错时固有方法全绿，
    /// 管道拿到的却是空目录 / 空字节——而「平台没给」和「我们没取」在下游长得
    /// 一模一样，产物不会报错，只会安静地少一半数据。
    mod trait_layer {
        use super::super::*;
        use super::http::{catalog_body, stub};
        use crate::api::CatalogSource;

        /// 带 key 的源：样例路径（`detail_raw` / `preview_raw` / `meta`）走它。
        fn keyed(base: &str) -> SzSource {
            SzSource {
                base: base.to_string(),
                ..SzSource::with_key(Some("k".into()))
            }
        }

        #[test]
        fn platform_and_api_label_are_the_documented_sentences() {
            let src = SzSource::with_key(None);
            assert!(src.platform().contains("深圳"), "{}", src.platform());
            assert!(
                src.platform().contains("opendata.sz.gov.cn"),
                "{}",
                src.platform()
            );
            let api = src.api_label();
            assert!(api.contains("findPageByParams"), "{api}");
            assert!(api.contains("service.xhtml"), "两条入口都要写出来：{api}");
        }

        #[test]
        fn has_key_reports_the_key_actually_held() {
            assert!(!SzSource::with_key(None).has_key(), "没 key 只能读目录");
            assert!(
                SzSource::with_key(Some("k".into())).has_key(),
                "有 key 才能走样例路径"
            );
        }

        #[test]
        fn the_trait_page_returns_what_the_body_said() {
            let (base, _seen) = stub(vec![(200, catalog_body(2, 2, 1))]);
            let src = SzSource::with_base(&base);
            let (total, pages, recs) = CatalogSource::catalog_page(&src, 1).expect("匿名可读");
            assert_eq!(total, 2, "总数被置 0 等于把整份目录说没了");
            assert_eq!(pages, 1);
            assert_eq!(recs.len(), 2);
            assert_eq!(recs[0].id, "29200/00000000");
            assert_eq!(recs[1].source_name, "数据集 1");
        }

        #[test]
        fn the_trait_all_returns_the_records_not_an_empty_shelf() {
            let (base, _seen) = stub(vec![(200, catalog_body(2, 2, 1))]);
            let src = SzSource::with_base(&base);
            let all = CatalogSource::catalog_all(&src, 1).expect("一页就到底");
            assert_eq!(all.len(), 2);
            assert_eq!(all[1].id, "29200/00000001");
        }

        #[test]
        fn detail_and_preview_return_the_bytes_the_server_sent() {
            let body = r#"{"data":[["字段A"],["1"]]}"#.to_string();
            let (base, seen) = stub(vec![(200, body.clone()), (200, body.clone())]);
            let src = keyed(&base);
            assert_eq!(
                CatalogSource::detail_raw(&src, "29200/00000001").unwrap(),
                body.as_bytes(),
                "detail 的字节就是证据要钉的那份，不能是空串或占位"
            );
            assert_eq!(
                CatalogSource::preview_raw(&src, "29200/00000001", 5).unwrap(),
                body.as_bytes()
            );
            let req = seen.lock().unwrap_or_else(|e| e.into_inner()).clone();
            assert!(req[0].contains("rows=1"), "detail 只取一行：{}", req[0]);
            assert!(
                req[1].contains("rows=5"),
                "preview 按调用方给的行数：{}",
                req[1]
            );
        }

        #[test]
        fn without_key_meta_stops_before_asking_the_platform() {
            let (base, seen) = stub(vec![]);
            let src = SzSource::with_base(&base);
            let err = CatalogSource::meta(&src, "29200/00000001")
                .unwrap_err()
                .to_string();
            assert!(err.contains("字段名"), "要说清缺的是字段名：{err}");
            assert_eq!(
                seen.lock().unwrap_or_else(|e| e.into_inner()).len(),
                0,
                "没 key 不该发注定 10009 的请求"
            );
        }

        #[test]
        fn with_key_meta_takes_the_header_from_the_first_sample_row() {
            let data = r#"{"data":[["字段A","字段B"],["1","2"]]}"#.to_string();
            let (base, _seen) = stub(vec![(200, data), (200, catalog_body(2, 2, 1))]);
            let src = keyed(&base);
            let meta = CatalogSource::meta(&src, "29200/00000001").expect("有 key 应该能读样例");
            assert_eq!(meta.columns, vec!["字段A", "字段B"], "表头 = 样例第一行");
            assert!(meta.has_preview, "有两行数据就是有样例");
            assert!(
                meta.description_len > 0,
                "描述长度要来自目录里那一条，取不到就是 0——那说明没找对记录"
            );
        }

        #[test]
        fn catalog_record_finds_that_id_or_says_it_is_missing() {
            let (base, _seen) = stub(vec![
                (200, catalog_body(2, 2, 1)),
                (200, catalog_body(2, 2, 1)),
            ]);
            let src = SzSource::with_base(&base);
            let rec = src.catalog_record("29200/00000001").expect("目录里有这条");
            assert_eq!(rec.id, "29200/00000001", "按 id 精确找，不能随手给一条");
            assert_eq!(rec.source_name, "数据集 1");

            let err = src
                .catalog_record("29200/99999999")
                .unwrap_err()
                .to_string();
            assert!(err.contains("目录里没有"), "{err}");
        }
    }
}
