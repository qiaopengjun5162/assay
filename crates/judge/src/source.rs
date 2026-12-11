//! 源契约：平台无关的元信息、「声明从哪来」、适配层 trait，以及各源共用的纯函数。
//!
//! 为什么搬进 `assay-judge`：实时模式要在浏览器里把平台响应解析成判定输入，而这段
//! 解析原先住在 `assay-core`（带着 `ureq` 与 `std::thread`，编不到 wasm）。**存证与实时
//! 必须走同一份解析**——两套解析不会报错，只会让「实时判的表」与「存证判的表」在
//! 平台改字段名的那天悄悄分叉，而分叉的表现是同一份数据在两条链上给出不同结论。
//!
//! 这里只放**跨平台**的东西；平台自己的字段路径收在 `zj` / `hzdata` 各自模块里。
//! 「请求怎么发」（根地址、端点、`Referer`、`User-Agent`）刻意**不搬**：它们描述的是
//! IO 行为，由 `check-proxy-parity`（`crates/gates/src/proxy.rs`）与代理白名单逐字对账，留在 `assay-core`。

use crate::model::{CatalogRecord, EvidenceRequest};
use crate::{Error, Result};

/// 平台无关的数据集元信息。
///
/// 为什么要有这个结构：各平台返回的 JSON 形状差别很大（浙江是
/// `result.columnList[].colNameCn`，上海、山东是别的路径），如果让
/// `audit` 自己去 `detail["result"]["columnList"]` 取值，那 `CatalogSource`
/// 就只是个名字——换平台照样要改下游。凡是「平台形状」的知识都收在适配器里，
/// 跨过 trait 边界的只有这个结构。
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct DatasetMeta {
    /// 声明的字段名，顺序即声明顺序。
    pub columns: Vec<String>,
    /// 平台是否提供样例数据。
    pub has_preview: bool,
    /// 字段说明的字数。只要长度，不要内容——判断的是「有没有认真写说明」。
    pub description_len: usize,
}

/// 详情响应里的**时效输入**：更新周期与最后更新时间。
///
/// 为什么不并进 [`DatasetMeta`]：那个结构是「声明 / 有没有样例 / 说明字数」三件与
/// 判定字段直接相关的事，已被五个源适配器与一批测试逐字构造；时效是另一组输入
/// （喂 `checks::Facts` 而不是 `Dataset`），混进去会让每个 `DatasetMeta { .. }` 都
/// 多写两个字段，而其中四个源压根不提供它们。
///
/// 为什么需要它：实时模式按 id 取一条，拿不到目录分页——但**详情响应里就有这两个
/// 字段**（2026-12-09 实测：浙江 `result.dopSourceInfo.updateCycle` / `updateTime`
/// 与目录分页逐字相同；hzdata `metadata.updateCycle` 有、`updateTime` 没有）。
/// 所以「停更」与「逾期」在实时侧同样可判，不再需要整项列为「判不了」。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Timing {
    /// 平台声明的更新周期，原样透传（含 `-1` / `999` / `不更新` 这类停更写法）——
    /// 解释它的词表在 `util`，不在解析层。
    pub update_cycle: Option<String>,
    /// 平台给的最后更新时间，形如 `2025-06-09 11:01:04`。
    ///
    /// `None` 是**如实**的：hzdata 详情里只有抓取痕迹，没有更新时间，不拿抓取时间
    /// 冒充——该源上「逾期」会如实落进「判不了（目录未给更新时间）」，与存证侧同口径。
    pub update_time: Option<String>,
}

/// 「声明」这一列到底从哪来。
///
/// 为什么不用 `&'static str`：这个值会写进产物的 `declaredSource`，并被下游
/// 脚本当枚举匹配。字符串拼错一个字母（比如 `sample-headers`）**不会编译失败**，
/// 只会让一个没人认识的第四个取值悄悄出现——而「产物自证对照是否成立」这件事
/// 就靠这三个取值，多一个就让读者无从判断。
///
/// 三个取值各自意味着什么，写进产物就不许再改：
/// - `catalog-csv`：外部目录导出的字段清单，独立基准，对照有效
/// - `detail`：平台详情接口自带的字段定义，对照有效
/// - `sample-header`：没有独立声明，退回样例表头，schema 三条规则是重言式
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeclaredOrigin {
    CatalogCsv,
    Detail,
    SampleHeader,
}

impl DeclaredOrigin {
    /// 写进产物的字符串。改这里等于改产物格式，别顺手改。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CatalogCsv => "catalog-csv",
            Self::Detail => "detail",
            Self::SampleHeader => "sample-header",
        }
    }
}

/// 这一批数据是从**在线目录接口**取的，还是从**本地文件**读的。
///
/// 为什么要有它：聚合阶段看到「大批条目没有 updateTime」时，两种源的排查方向
/// **完全不同**——在线源要怀疑目录接口正在降级（该按跑批不可信处理），本地文件源
/// （fixture / news / csv）根本没有接口可降级，缺的是条目自己的时间字段
/// （news 的 `published_at`、CSV 的更新列）。把后者归因成「接口降级」，读者会去查
/// 一个不存在的接口，而真正要补的字段没人提。
///
/// 为什么不用 `platform()` / `api_label()` 的文案去猜：那两串是人话，改一次措辞
/// 判据就静默失效，而失效的表现是**归因变错**而不是报错。
///
/// 两个取值写进 `run.json` 的 `sourceKind` 就不许再改。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    /// 在线目录接口（浙江平台、赛事 hzdata、浏览器里的实时源）。
    RemoteApi,
    /// 本地文件（fixture / news / csv）：没有接口可降级。
    LocalFile,
}

impl SourceKind {
    /// 写进 `run.json` 的字符串。改这里等于改产物格式，别顺手改。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::RemoteApi => "remote-api",
            Self::LocalFile => "local-file",
        }
    }
}

/// 样例请求的条数。**全项目唯一一个**：逐条体检（`audit`）、存证（`evidence`）、
/// 证明（`proof`）与浏览器里的实时判定都必须用同一个数。
///
/// 为什么它决定指纹可比：`fingerprint` 算的是**解析后的表格**，而表格有几行就是
/// 这个数决定的。实时要 5 条、存证要 10 条，两边对同一条数据算出的指纹必然不同，
/// 「实时与存证对账」当场失去意义——而这个错不会让任何门禁红：实时侧压根没有
/// 产物可验，验的全是存证那一侧。
///
/// 它原先在 `evidence.rs` 里是私有的，另外两处各写一个字面量 `10`。三处各改各的
/// 不会编译失败，只会让「存的表」和「判的表」在某一次改动之后不再是同一张，
/// 而表现是证明与证据对不上——排查起来像数据问题。
pub const PREVIEW_SIZE: usize = 10;

/// 平台适配层：换一个开放数据平台，只实现这个 trait，其余流程不用动。
///
/// 新平台需要实现的方法只有六个：目录分页 / 目录全量 / 元信息 / 样例行 /
/// 两份原始字节。**不要**在 `meta` / `rows` 之外暴露平台原始 JSON，
/// 否则下游又会开始按某个平台的结构取值。
///
/// 约定：`detail_raw` / `preview_raw` 返回**原始响应字节**，
/// 证据包要对它算哈希，不能经过二次序列化。
///
/// 搬进 judge 之后这个 trait 有两个实现方：`assay-core` 里用 `ureq` 的
/// `Client` / `HzdataSource`（存证批次），以及浏览器里用 `gloo-net` 走代理的那一个
/// （实时批次）。两边实现同一个契约、解析走同一份纯函数，所以「实时判的」与
/// 「存证判的」不可能是两张表——这正是实时模式敢叫「同一把尺子」的原因。
pub trait CatalogSource: Send + Sync {
    /// 展示用平台名（写进产物与页面）。
    ///
    /// 借用 `&self` 而不是 `'static`：平台名可能来自运行时（配置文件 / fixture），
    /// 适配器按值持有即可，不必为对齐签名而永久泄漏内存。
    fn platform(&self) -> &str;
    /// 证据包 `evidence.json` 里标注的接口路径。必须写适配器真实调用的接口，
    /// 不能沿用某一平台的默认值——否则产物会谎报来源（12-05 修的 hzdata 错误）。
    /// 默认留给老适配器（浙江平台），新适配器一律显式覆盖。
    fn api_label(&self) -> &'static str {
        "/dopServer/dataCatalog/{catalogDetail,catalogDataPreview}"
    }
    /// 这一批的源类型：在线目录接口还是本地文件（见 [`SourceKind`]）。
    ///
    /// 默认 `RemoteApi`：浙江适配器与浏览器里的实时源都是在线接口；本地源
    /// （fixture / news / csv）必须**显式覆盖**——默认给本地源就等于让它继续
    /// 把「条目没带时间字段」归因成「目录接口降级」。
    fn source_kind(&self) -> SourceKind {
        SourceKind::RemoteApi
    }
    fn catalog_page(&self, current: usize) -> Result<(usize, usize, Vec<CatalogRecord>)>;
    fn catalog_all(&self, threads: usize) -> Result<Vec<CatalogRecord>>;
    /// 声明的字段、是否有样例、说明字数。
    fn meta(&self, id: &str) -> Result<DatasetMeta>;
    /// 外部目录给出的**独立**字段清单（可选，默认没有）。
    ///
    /// 为什么单列一个方法：`meta().columns` 是平台详情接口自己的声明，浙江平台
    /// 有真的 `columnList`，但赛事 hzdata 详情**没有**，只能取样例表头——那样
    /// 「声明」和「实际」同源，`schema-*` 三条规则恒真、永远 0 命中。
    /// 拿到外部目录字段清单的适配器返回它，对照才重新有意义。
    ///
    /// 返回 None 时调用方必须回退到 `meta().columns`，并在产物里标明
    /// 「声明来自样例表头」，不许把重言式当成「一致」。
    fn declared_fields(&self, _id: &str) -> Option<Vec<String>> {
        None
    }
    /// 拿不到独立字段清单时，`meta().columns` 实际是什么。
    ///
    /// 用来在产物里如实标注「声明从哪来」：浙江平台是详情接口的 `columnList`，
    /// 赛事 hzdata 是样例表头本身。后者会让 schema 对照退化成重言式，
    /// 产物必须能自证这一点，不能让读者把「一致」当结论。
    fn declared_origin(&self) -> DeclaredOrigin {
        DeclaredOrigin::Detail
    }
    /// 样例表格，**第一行是表头**。
    fn rows(&self, id: &str, size: usize) -> Result<Vec<Vec<String>>>;
    /// 从**已存证的原始字节**里解析出同一张表。
    ///
    /// 证明必须针对快照，而不是重新抓一遍（D20）。所以快照的解析也要归适配器管：
    /// 每个平台的 `preview.json` 形状不同，下游不该知道怎么读。
    fn rows_from_raw(&self, raw: &[u8]) -> Result<Vec<Vec<String>>>;
    fn detail_raw(&self, id: &str) -> Result<Vec<u8>>;
    fn preview_raw(&self, id: &str, size: usize) -> Result<Vec<u8>>;
    /// 抓详情时发的请求（方法 + 绝对地址 + 请求体）。
    ///
    /// 证据包靠它交代「这一条从哪来」。**不提供就抓不了证据**：
    /// `evidence::capture_one` 会直接报错——只有哈希没有出处的证据，
    /// 复核方无法判断它是从哪个接口、哪一次请求拿到的（D79）。
    ///
    /// 默认 `None` 只为兼容测试桩；生产适配器必须实现，`tests/source_contract.rs`
    /// 会逐源检查（缺一个就红）。
    fn detail_request(&self, _id: &str) -> Option<EvidenceRequest> {
        None
    }
    /// 抓样例时发的请求。参数（比如 `size`）必须照实写进 `body`，
    /// 否则复核方照着发的请求拿到的可能是另一份响应。
    fn preview_request(&self, _id: &str, _size: usize) -> Option<EvidenceRequest> {
        None
    }
}

/// 把并发抓回来的页拼成完整目录；缺任何一页就报错，绝不静默 `flatten` 掉。
///
/// `declared_total` 只用来预分配容量，不参与完整性判断——总条数可能带脏数据，
/// 页码缺口才是可判定的事实。抽成独立函数是因为真网络失败不可复现，
/// 单测要能直接构造「第 2 页没抓到」这种槽位。
///
/// **这份实现原先在 `api.rs` 与 `hzdata_source.rs` 各有一份且逐字相同**，两份各改各的
/// 不会报错，只会让两个源在缺页时给出不同的判定。合并到契约这一层。
pub fn assemble_catalog_pages(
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

/// 单元格 → 字符串：字符串原样、`null` 变空串、其余按 JSON 字面量。
///
/// 这个口径决定**空值率**，所以只有一份实现：原先浙江的 `preview_rows` 内联了一份
/// `match`，hzdata 另有一个 `cell_string`，两者逐字相同却各走各的。改一处不改另一处，
/// 同一个平台外的两个源会算出不同的空值率，而报告照常生成。
pub fn cell_string(c: &serde_json::Value) -> String {
    match c {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Null => String::new(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// 只实现必需方法的适配器：trait 的**默认实现**全靠它钉住。
    ///
    /// 四个默认实现（`api_label` / `source_kind` / `declared_fields` / `declared_origin`）
    /// 都不是「随手写的兜底」：前两个会进产物，第三个决定产物怎么标注对照口径，
    /// 第四个决定缺时间戳时往哪个方向归因。
    /// 浙江适配器一个都不覆盖，所以它们就是那条链上真实生效的值。
    struct Bare;
    impl CatalogSource for Bare {
        fn platform(&self) -> &str {
            "bare"
        }
        fn catalog_page(&self, _c: usize) -> Result<(usize, usize, Vec<CatalogRecord>)> {
            Ok((0, 0, Vec::new()))
        }
        fn catalog_all(&self, _t: usize) -> Result<Vec<CatalogRecord>> {
            Ok(Vec::new())
        }
        fn meta(&self, _id: &str) -> Result<DatasetMeta> {
            Ok(DatasetMeta::default())
        }
        fn rows(&self, _id: &str, _s: usize) -> Result<Vec<Vec<String>>> {
            Ok(Vec::new())
        }
        fn rows_from_raw(&self, _raw: &[u8]) -> Result<Vec<Vec<String>>> {
            Ok(Vec::new())
        }
        fn detail_raw(&self, _id: &str) -> Result<Vec<u8>> {
            Ok(Vec::new())
        }
        fn preview_raw(&self, _id: &str, _s: usize) -> Result<Vec<u8>> {
            Ok(Vec::new())
        }
    }

    #[test]
    fn catalog_pages_missing_page_is_an_error() {
        // 3 页里第 2 页没抓到——不能静默返回另外两页的 200 条。
        let slots = vec![Some(vec![CatalogRecord::default()]), None, Some(vec![])];
        let err = assemble_catalog_pages(slots, 300).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("缺 1 页"), "{msg}");
        assert!(msg.contains("第 2 页"), "{msg}");
        assert!(msg.contains("整批作废"), "{msg}");
    }

    #[test]
    fn catalog_pages_all_present_keeps_order() {
        let a = CatalogRecord::default();
        let b = CatalogRecord::default();
        let slots = vec![Some(vec![a]), Some(vec![b])];
        let out = assemble_catalog_pages(slots, 999).unwrap();
        // declared_total 只预分配容量；对不上不该报错，也不该凭空补条目。
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn catalog_pages_empty_catalog_is_ok() {
        assert!(assemble_catalog_pages(vec![], 0).unwrap().is_empty());
    }

    /// 钉住样例条数：改了它，存证、证明与实时三方拿到的就不是同一张表。
    ///
    /// 不是「10 神圣不可侵犯」，而是「三处必须同时改」——这条测试的存在是为了
    /// 让改它的人看见那三处，而不是等指纹对不上才发现。
    #[test]
    fn preview_size_is_the_single_sample_request_size() {
        assert_eq!(PREVIEW_SIZE, 10);
    }

    /// 三个取值是产物契约：改名等于改产物格式，钉在这里。
    #[test]
    fn as_str_is_an_artifact_contract() {
        assert_eq!(DeclaredOrigin::CatalogCsv.as_str(), "catalog-csv");
        assert_eq!(DeclaredOrigin::Detail.as_str(), "detail");
        assert_eq!(DeclaredOrigin::SampleHeader.as_str(), "sample-header");
    }

    /// 默认值取 `detail` 是保守选择：只有明确知道自己拿不到独立声明的适配器
    /// （赛事 hzdata）才降到 `sample-header`。反过来设默认，会让新适配器
    /// 默认自曝「对照是重言式」——一个忘了覆盖的方法就能把结论说反。
    #[test]
    fn default_origin_is_detail_not_sample_header() {
        assert_eq!(Bare.declared_origin(), DeclaredOrigin::Detail);
    }

    /// 默认 `api_label` 是**产物契约**：`audit` 与 `evidence` 都把它原样写进
    /// `evidence.json` 的 `api` 字段，复核方照着它判断这一条是从哪个接口拿到的。
    /// 换成别的字符串不会编译失败，只会让产物谎报来源——12-05 那次 hzdata 错误
    /// 就是「沿用默认值」造成的。浙江适配器用的正是这个默认实现。
    #[test]
    fn default_api_label_is_written_into_the_evidence() {
        assert_eq!(
            Bare.api_label(),
            "/dopServer/dataCatalog/{catalogDetail,catalogDataPreview}"
        );
    }

    /// 两个取值是 `run.json` 的契约：改名等于改产物格式，钉在这里。
    #[test]
    fn source_kind_as_str_is_an_artifact_contract() {
        assert_eq!(SourceKind::RemoteApi.as_str(), "remote-api");
        assert_eq!(SourceKind::LocalFile.as_str(), "local-file");
    }

    /// 默认必须是 `RemoteApi`：默认给本地源，会让 fixture / news / csv 的批次
    /// 继续把「条目没带时间字段」说成「目录接口正在降级」——读者去查一个不存在的
    /// 接口，而该补的字段没人提。反过来设默认则只是让本地源忘了覆盖时少说一句话，
    /// 代价小得多。
    #[test]
    fn default_source_kind_is_remote_api() {
        assert_eq!(Bare.source_kind(), SourceKind::RemoteApi);
    }

    /// 默认 `declared_fields` 必须是 `None`，不能是「空清单」。
    /// 调用方拿到 `None` 才回退到 `meta().columns` 并在产物里标明「声明来自样例表头」；
    /// 拿到 `Some(vec![])` 会把「声明」当成**空的**，schema 对照于是从重言式变成
    /// 「全部缺失字段」——同一个数据集的结论悄悄变错，而报告照常生成。
    #[test]
    fn default_declared_fields_is_none_not_an_empty_list() {
        assert_eq!(Bare.declared_fields("any-id"), None);
    }

    /// 单元格口径：数字转字符串、`null` 变空串、对象与数组按 JSON 字面量。
    #[test]
    fn cell_string_matches_the_exported_table_shape() {
        assert_eq!(cell_string(&json!("甲")), "甲");
        assert_eq!(cell_string(&json!(null)), "");
        assert_eq!(cell_string(&json!(2)), "2");
        assert_eq!(cell_string(&json!(1.5)), "1.5");
        assert_eq!(cell_string(&json!(true)), "true");
        assert_eq!(cell_string(&json!({"a": 1})), "{\"a\":1}");
        assert_eq!(cell_string(&json!([1, 2])), "[1,2]");
    }
}
