//! 实时判定的纯函数层：原始响应字节 → 判定结论 → 与存证对账。
//!
//! 这一层**不碰 DOM、不发请求、不读时钟**。取数在 `platform` 层（`gloo-net` 走代理），
//! 拿到字节后交给这里，所以它 native 可单测，wasm 上直接调用。
//!
//! ## 为什么判定链必须复用 `assay-judge`
//!
//! 浏览器里另写一遍字段分类、阈值判定与指纹算法**不会编译失败**，只会让同一个平台
//! 在两条链上给出不同结论——而所有产物门禁验的都是存证那一侧，验不到实时侧。
//! 所以这里只做编排：解析走 [`assay_judge::zj`] / [`assay_judge::hzdata`]，测量走
//! [`assay_judge::measure`]，判定走 [`assay_judge::scoring`] / [`assay_judge::checks`]，
//! 指纹走 [`assay_judge::fingerprint`]。
//!
//! ## 实时判不了什么（如实标注，不猜）
//!
//! 实时只按 id 取一条，拿不到目录分页——但**详情响应里就有时效字段**（2026-12-09 实测：
//! 浙江 `result.dopSourceInfo` 的 `updateCycle` / `updateTime` 与目录分页逐字相同；hzdata
//! 的 `metadata.updateCycle` 有、`updateTime` 没有）。所以停更与逾期**照常判**，走的是与
//! 存证同一个 [`checks::fires_with_timing`]，判不了的只剩三种如实的情况：
//!
//! - 平台没给周期（`NoCycle`）或没给更新时间（`NoUpdateTime`，hzdata 恒如此）；
//! - 周期写法不在词表（`UnknownCycle`）或认得但没定阈值（`NoThreshold`）；
//! - 没有外部目录 CSV → 声明来源最多是 `detail`（浙江）或 `sample-header`（hzdata），
//!   永远不会出现 `catalog-csv`。
//!
//! 前两类在 [`Verdict::undecidable`] 里单独列出并**带原因**：页面必须显示「实时未判定」，
//! 把「没判」印成「未命中」会让读者以为我们看过并放行了；不带原因的话读者不知道该补什么。
//!
//! ## 基准日：实时取点击那一刻的当天
//!
//! 存证侧的基准日取自本批 `run.json` 的 `capturedAt`（不变量 4）；实时没有批次，所以基准日
//! 是「读者按下按钮的那一天」，由调用方从 [`crate::platform::clock::today`] 取来传进
//! [`judge`]——**这一层不读时钟**。为什么不能沿用存证的基准日见 `platform::clock`：沿用会
//! 把滞后天数算小，实时会给出比存证更宽松的结论，而面板上没有任何地方能让人发现。
//!
//! ## 与存证对账比什么
//!
//! [`reconcile`] 比**与基准日无关**的那几项：`updateCycle`、`stopped`、`score` 与全部
//! 表 / 判定字段。
//!
//! **不比 `lagDays` / `overdue`**：两侧基准日不同，差是口径差不是分叉——比了只会让读者
//! 去查判定链，而该查的是「实时用的是哪一天」。`updateTime` 也不比：只有「两侧都有」时才
//! 有意义，而 hzdata 详情恒缺，那个条件分支漏一侧就会安静地少报或误报。抓「平台两个接口
//! 说法不一」靠 `updateCycle`，它两侧都有。

use crate::model::Row;
use crate::platform::http::{self, Cancel, Failure, Policy};
use assay_judge::checks::{self, Check, Undecidable};
use assay_judge::fingerprint::fingerprint;
use assay_judge::measure::{self, TableOutcome};
use assay_judge::model::{cycle_str_of, CatalogRecord, Dataset};
use assay_judge::scoring;
use assay_judge::source::{DeclaredOrigin, Timing, PREVIEW_SIZE};
use assay_judge::util::Ymd;
use assay_judge::{hzdata, zj};
use serde_json::Value;

/// 实时能对接的数据源。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// 浙江省公共数据开放平台：详情与样例是**两个**接口。
    Zj,
    /// 赛事受限数据接口（hzdata）：一个响应给全 metadata + 样例。
    Hzdata,
}

impl Source {
    /// 代理路径前缀。与 `proxy/src/index.js` 的 `ROUTES` 键逐字对应——改一边就 404。
    #[must_use]
    pub fn prefix(self) -> &'static str {
        match self {
            Self::Zj => "/zj",
            Self::Hzdata => "/hz",
        }
    }

    /// 展示用平台名。
    #[must_use]
    pub fn platform(self) -> &'static str {
        match self {
            Self::Zj => "浙江省公共数据开放平台",
            Self::Hzdata => "赛事受限数据接口（hzdata）",
        }
    }

    /// 「声明」这一列从哪来。
    ///
    /// 实时拿不到外部目录 CSV（那是整批跑批时才读的独立基准），所以最独立的一档就是
    /// `detail`；hzdata 连详情接口都没有独立字段清单，只能是 `sample-header`，
    /// 此时 schema 三条规则是重言式，产物必须自证这一点。
    fn declared_origin(self) -> DeclaredOrigin {
        match self {
            Self::Zj => DeclaredOrigin::Detail,
            Self::Hzdata => DeclaredOrigin::SampleHeader,
        }
    }
}

/// 一次要发出去的请求。**只描述、不发**——发请求是 `platform` 层的事。
///
/// 单独成结构是为了让「路径 + 方法 + 请求体」能被单测钉住：代理白名单正是按这三样
/// 对账的，而「实时拿到的字节」必须与存证那批是同一类东西，对账才成立。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub method: &'static str,
    /// 代理路径，已含 `/zj` 或 `/hz` 前缀。
    pub path: String,
    /// POST 的请求体；GET 为 `None`。
    pub body: Option<String>,
}

/// 详情请求。
#[must_use]
pub fn detail_request(source: Source, id: &str) -> Request {
    match source {
        Source::Zj => Request {
            method: "POST",
            // id 含 `+ / =`，必须逐字符编码：代理白名单按 `[^/]+` 匹配路径段，
            // 编码规则分叉会让实时请求落到 404，或者更糟——落到上游却带错 id。
            path: format!(
                "{}/dataCatalog/catalogDetail/{}",
                source.prefix(),
                zj::enc(id)
            ),
            body: Some("{}".into()),
        },
        Source::Hzdata => Request {
            method: "GET",
            path: format!("{}/api/tables/{id}", source.prefix()),
            body: None,
        },
    }
}

/// 样例请求。
#[must_use]
pub fn preview_request(source: Source, id: &str) -> Request {
    match source {
        Source::Zj => Request {
            method: "POST",
            path: format!(
                "{}/dataCatalog/catalogDataPreview/{}",
                source.prefix(),
                zj::enc(id)
            ),
            // 与 `core::api::Client::preview_request` 的请求体逐字相同：复核方照着这个
            // body 重发，拿到的必须是同一类响应。条数取 `PREVIEW_SIZE`——它是全项目
            // 唯一一个样例条数，换个数两侧指纹就对不上了。
            body: Some(format!(r#"{{"current":1,"size":{PREVIEW_SIZE}}}"#)),
        },
        // hzdata 一个响应就给全 metadata + 样例，与详情同址。
        Source::Hzdata => detail_request(source, id),
    }
}

/// 一条数据的原始响应字节。
///
/// 字节原样留着：指纹算的是解析出来的表，但复核要能回到字节。
#[derive(Debug, Clone)]
pub struct Raw {
    pub detail: Vec<u8>,
    /// 样例响应。`None` 表示它与 `detail` 是同一份（hzdata），不必取两次。
    pub preview: Option<Vec<u8>>,
}

/// 实时判定失败。**失败不等于「判为有问题」**：拿不到表就是拿不到表。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LiveError {
    /// 详情响应不是合法 JSON。
    DetailNotJson(String),
    /// 样例响应不是合法 JSON。
    PreviewNotJson(String),
    /// 响应里没有可用的表（空表 / 表头一列都没有）。
    ///
    /// 与「只有表头」分开：后者是事实（平台真没给数据行），前者是这一条判不了。
    NoTable,
}

impl LiveError {
    /// 给读者的一句。
    #[must_use]
    pub fn sentence(&self) -> String {
        match self {
            Self::DetailNotJson(m) => format!("详情响应不是合法 JSON：{m}"),
            Self::PreviewNotJson(m) => format!("样例响应不是合法 JSON：{m}"),
            Self::NoTable => {
                "响应里没有可用的表（空表，或表头一列都没有），这一条实时判不了".into()
            }
        }
    }
}

/// 实时判定结论。
#[derive(Debug, Clone)]
pub struct Verdict {
    /// 取自哪个源。
    pub source: Source,
    /// 判定链算出的完整条目，与存证侧 `items.jsonl` 的一行同形。
    pub dataset: Dataset,
    /// 解析出来的样例表，第一行是表头。
    pub table: Vec<Vec<String>>,
    /// 表格指纹（[`fingerprint`]）。与存证的 `proof.sha256` 是同一个口径。
    pub fingerprint: String,
    /// 问题分（`scoring::score`），与存证的 `Row::score` 同口径。
    pub score: f64,
    /// 命中的检查项，按 `checks::ALL` 的登记顺序。
    ///
    /// 带整条 [`Check`] 而不是 id：页面要印的是 `title`（人话），再按 id 查一遍
    /// 就是第二份「id → 文案」的映射，而那份映射迟早会与登记表分叉。
    pub fired: Vec<&'static Check>,
    /// 实时判不了的检查项，**带原因**。页面必须显示「未判定」，不能显示「未命中」。
    ///
    /// 与存证侧同一套三态：判不了不是「查过没问题」，也不该被算成命中。
    pub undecidable: Vec<Undecidable>,
    /// 这次判定用的基准日（读者按下按钮那一天的本地日期）。
    ///
    /// 面板必须把它印出来：逾期是「基准日 − 更新时间」算出来的，基准日不印，读者无从
    /// 判断一条「未逾期」是按哪一天算的。
    pub base: Ymd,
    /// 这次从详情响应读到的时效输入，原样留着给面板印。
    ///
    /// 原样而不是只留结论：读者要能看见「平台详情到底给没给更新时间」——hzdata 的
    /// `update_time` 恒为 `None`，那是如实缺口，不是我们没读。
    pub timing: Timing,
}

/// 原始响应 → 判定结论。
///
/// 走的是与存证**同一份**解析、测量、判定与指纹（见模块文档），所以「实时判的表」
/// 与「存证判的表」不可能是两张。
///
/// `base` 是基准日，由调用方给（见模块文档「基准日」一节）：这一层不读时钟，同一份
/// 响应配同一个基准日就得到逐字相同的结论。
///
/// # Errors
///
/// 响应不是合法 JSON，或者压根没有可用的表。
pub fn judge(source: Source, id: &str, raw: &Raw, base: Ymd) -> Result<Verdict, LiveError> {
    let detail: Value =
        serde_json::from_slice(&raw.detail).map_err(|e| LiveError::DetailNotJson(e.to_string()))?;
    let preview_bytes = raw.preview.as_deref().unwrap_or(&raw.detail);
    let preview: Value = serde_json::from_slice(preview_bytes)
        .map_err(|e| LiveError::PreviewNotJson(e.to_string()))?;

    let (meta, table, timing) = match source {
        Source::Zj => (
            zj::meta_from_zj(&detail),
            zj::preview_rows(&preview),
            zj::timing_from_zj(&detail),
        ),
        Source::Hzdata => (
            hzdata::meta_from_detail(&detail),
            hzdata::preview_rows(&preview),
            hzdata::timing_from_detail(&detail),
        ),
    };

    // 周期必须进 `Dataset`：`scoring::score` 与停更判定读的都是 `d.cycle_str()`，
    // 不进就等于实时凭空少判一项，而且实时分数与存证不可比。
    // `base_from_record` 会把它收成 `Value::String`，所以数字写法与字符串写法落进
    // 同一个字符串（`cycle_str_of`），目录给 `7`、详情给 `"7"` 不会被判成说法不一。
    let rec = CatalogRecord {
        id: id.to_string(),
        update_cycle: timing.update_cycle.clone(),
        ..Default::default()
    };
    let mut d = measure::base_from_record(&rec, None);
    // 声明来源的优先级写死在 `measure::pick_declaration` 一处：外部目录 > 详情 > 样例表头。
    // 实时没有外部目录（`None`），所以退到后两档。
    let (cols, origin) = measure::pick_declaration(None, &meta.columns, source.declared_origin());
    measure::apply_meta(&mut d, &meta, &cols, origin);
    match measure::measure_table(&mut d, &cols, &table) {
        TableOutcome::Nothing => return Err(LiveError::NoTable),
        TableOutcome::HeaderOnly | TableOutcome::WithRows => {}
    }
    d.schema_kind = Some(scoring::classify(&d).as_str().to_string());

    // 整张检查表的编排住在 `checks` 里（`Facts` 的构造只许在那一处）：实时只是把时效
    // 输入的来源从目录分页换成详情响应，三态分流与存证同一条路。
    let (fired, undecidable) = checks::fires_with_timing(&d, timing.update_time.as_deref(), base);

    // 先算指纹再组装：`table` 进结构体就是 move，之后不能再借它。
    let fingerprint = fingerprint(&table);
    Ok(Verdict {
        source,
        score: scoring::score(&d),
        dataset: d,
        table,
        fingerprint,
        fired,
        undecidable,
        base,
        timing,
    })
}

/// 取数失败。带平台与阶段，是为了让读者知道「哪一源、哪一步」没成——
///
/// 只说「实时取数失败」，读者无从判断是代理没通、上游挂了，还是平台压根没给样例。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchError {
    /// 请求没发出去 / 超时 / 非 2xx。
    Request {
        platform: &'static str,
        /// `详情` / `样例`。
        stage: &'static str,
        failure: Failure,
    },
    /// 字节拿到了，但判不了。
    Judge(LiveError),
}

impl FetchError {
    /// 给读者的一句。
    #[must_use]
    pub fn sentence(&self) -> String {
        match self {
            Self::Request {
                platform,
                stage,
                failure,
            } => format!("实时取{platform}的{stage}失败：{}", failure.sentence()),
            Self::Judge(e) => e.sentence(),
        }
    }
}

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.sentence())
    }
}

/// 代理地址 + 路径 → 绝对地址。
///
/// 尾部斜杠要吃掉：代理根地址写成 `https://x.dev/` 与 `https://x.dev` 是同一个地方，
/// 拼出 `https://x.dev//zj/...` 会让 Workers 的路由正则匹配不上而 404。
#[must_use]
pub fn proxy_url(base: &str, path: &str) -> String {
    format!("{}{}", base.trim_end_matches('/'), path)
}

/// 批次标签 → 源。
///
/// 标签是人写的、格式不保证（历史批次里出现过中间夹空格的写法），所以比较前先去掉
/// 空白——**当前 `web/data.json` 的 `source` 不带空格**，别把「容忍」当成产物现状。
/// 认不出来就 `None`：**不猜**——拿错源去请求，页面会拿到一个「看起来正常」的响应，
/// 并给出一份没人能复核的结论。
#[must_use]
pub fn source_from_label(label: &str) -> Option<Source> {
    let key: String = label.chars().filter(|c| !c.is_whitespace()).collect();
    match key.as_str() {
        "浙江省公共数据开放平台" => Some(Source::Zj),
        "赛事受限数据接口（hzdata）" | "hzdata" => Some(Source::Hzdata),
        _ => None,
    }
}

/// 实时代理地址从哪来。
///
/// 两个来源，地址栏优先：`?proxy=https://…`（本地起 `wrangler dev` 调试、换部署
/// 都不必重编 wasm）与构建期的 `ASSAY_PROXY_BASE`（`option_env!`，部署时注入一次）。
/// 两个都没有就是空串，[`fetch`] 会当场拒——「没部署」与「上游挂了」必须说成两件事。
///
/// **`?proxy=` 的位置在 hash 里**：调用方传的是 `state::url::hash_query_string()` 的
/// 结果，它取的是 `location.hash` 里 `#` 之后那截的 query。所以要写成
/// `#/detail/x?proxy=…`；写成 `index.html?proxy=…#/detail/x` 读不到，页面会印
/// 「还没有配置实时代理地址」而且不报错（2026-12-09 浏览器实测踩过，探针当时就是这么
/// 写错的）。文案侧也要说清位置，见 `ui::copy::live::proxy_note`。
///
/// 地址栏能改代理地址，所以页面必须把「这次是向哪个地址取的」印出来（见
/// `ui::copy::live::proxy_note`）：一条带 `?proxy=` 的链接能让读者看到另一台服务器
/// 算出来的「实时」，不印地址这件事就无从发现。
#[must_use]
pub fn configured_proxy(from_query: Option<&str>, compiled: Option<&str>) -> String {
    from_query
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| compiled.map(str::trim).filter(|s| !s.is_empty()))
        .unwrap_or_default()
        .to_string()
}

/// 取一条数据并当场判定。
///
/// `proxy_base` 由调用方给：**不写死在这里**——写死一个 Worker 地址意味着换部署就要
/// 重编 wasm；更糟的是没部署时页面会去请求一个猜出来的地址，把「未部署」表现成
/// 「上游挂了」。空地址直接拒，不发无意义的相对请求。
///
/// hzdata 的详情与样例同址（`preview_request == detail_request`），只取一次。
///
/// `base` 是基准日，由调用方给（见模块文档「基准日」一节）：取「按下按钮那一刻的当天」，
/// 所以页面开着过夜再点也不会拿昨天的日期去判逾期。
///
/// # Errors
///
/// 代理没配 / 请求失败（[`FetchError::Request`]），或响应判不了（[`FetchError::Judge`]）。
pub async fn fetch(
    proxy_base: &str,
    source: Source,
    id: &str,
    policy: Policy,
    cancel: &Cancel,
    base: Ymd,
) -> Result<Verdict, FetchError> {
    if proxy_base.trim().is_empty() {
        return Err(FetchError::Request {
            platform: source.platform(),
            stage: "详情",
            failure: Failure::Offline("没有配置实时代理地址".into()),
        });
    }
    let d = detail_request(source, id);
    let detail = send(
        proxy_url(proxy_base, &d.path),
        &d,
        policy,
        cancel,
        source,
        "详情",
    )
    .await?;
    let p = preview_request(source, id);
    let preview = if p == d {
        None
    } else {
        Some(
            send(
                proxy_url(proxy_base, &p.path),
                &p,
                policy,
                cancel,
                source,
                "样例",
            )
            .await?,
        )
    };
    judge(source, id, &Raw { detail, preview }, base).map_err(FetchError::Judge)
}

async fn send(
    url: String,
    req: &Request,
    policy: Policy,
    cancel: &Cancel,
    source: Source,
    stage: &'static str,
) -> Result<Vec<u8>, FetchError> {
    let got = match req.body.as_deref() {
        Some(body) => http::post_bytes(&url, body, policy, cancel).await,
        None => http::get_bytes(&url, policy, cancel).await,
    };
    got.map_err(|failure| FetchError::Request {
        platform: source.platform(),
        stage,
        failure,
    })
}

/// 与存证对账的结论。
#[derive(Debug, Clone, PartialEq)]
pub enum Reconcile {
    /// 存证里没有这一条，或它没有存证指纹：实时结论没有对照物。
    NoBaseline,
    /// 指纹一致，判定字段逐项相同：实时与存证是同一份数据、同一套结论。
    Same,
    /// 指纹不同：上游真的更新了样例表。**这正是实时模式要报的事。**
    TableChanged { live: String, stored: String },
    /// 指纹相同，判定字段却有出入：两侧判定链不是同一版。
    ///
    /// 与 [`Reconcile::TableChanged`] 分开，是因为两者处置完全不同——
    /// 前者是数据变了（该重新存证），后者是我们自己分叉了（该修代码）。
    /// 混成一种，读者会把「我们算错了」当成「平台更新了」。
    JudgementDrift(Vec<Drift>),
}

/// 一处判定字段的分叉。字段名用产物里的 camelCase，读者拿它去查 `data.json`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drift {
    pub field: &'static str,
    pub live: String,
    pub stored: String,
}

/// 浮点对账的容差。
///
/// 存证侧的 `emptyRate` / `score` 经 JSON 往返，实时侧现算；两侧同算法同输入本应
/// 逐位相同，容差只用来吸收 JSON 往返的末位差。阈值量级是 0.3、权重量级是 1，
/// `1e-9` 远小于任何真实分歧——**不是拿它盖分叉**。
const F64_TOLERANCE: f64 = 1e-9;

/// 把实时结论与存证行对账。
///
/// 比的是**与基准日无关**的那几项（见模块文档「与存证对账比什么」）：`updateCycle` /
/// `stopped` / `score` 与全部表 / 判定字段。`lagDays` / `overdue` 不比——两侧基准日不同
/// （存证是本批 `capturedAt`，实时是点击当天），差是口径差不是分叉。
#[must_use]
pub fn reconcile(verdict: &Verdict, stored: Option<&Row>) -> Reconcile {
    let Some(row) = stored else {
        return Reconcile::NoBaseline;
    };
    let Some(proof) = row.proof.as_ref() else {
        return Reconcile::NoBaseline;
    };
    if proof.sha256.is_empty() {
        return Reconcile::NoBaseline;
    }
    if verdict.fingerprint != proof.sha256 {
        return Reconcile::TableChanged {
            live: verdict.fingerprint.clone(),
            stored: proof.sha256.clone(),
        };
    }

    let d = &verdict.dataset;
    let mut drifts = Vec::new();
    push_usize(
        &mut drifts,
        "declaredCols",
        d.declared_cols,
        row.declared_cols,
    );
    push_usize(&mut drifts, "sampleCols", d.sample_cols, row.sample_cols);
    push_usize(&mut drifts, "sampleRows", d.sample_rows, row.sample_rows);
    push_f64(&mut drifts, "emptyRate", d.empty_rate, row.empty_rate);
    push_usize(
        &mut drifts,
        "allEmptyCols",
        d.all_empty_cols,
        row.all_empty_cols,
    );
    // 顺序也要比：数组顺序是产物契约（`items.jsonl` 逐字节比对脚本的前提），
    // 两侧走了同一份 `measure`，顺序本应一致，不一致就是分叉。
    push_list(
        &mut drifts,
        "missingFields",
        &d.missing_fields,
        &row.missing_fields,
    );
    push_list(
        &mut drifts,
        "extraFields",
        &d.extra_fields,
        &row.extra_fields,
    );
    push_str(
        &mut drifts,
        "schemaKind",
        d.schema_kind.as_deref().unwrap_or(""),
        &row.schema_kind,
    );
    push_usize(&mut drifts, "descLen", d.desc_len, row.desc_len);
    push_i64(&mut drifts, "hasPreview", d.has_preview, row.has_preview);
    // 周期与停更与基准日无关，两侧都判得了：平台目录与详情对同一项说法不一要当场报出来。
    // 放在 score 之前——读者先看到「周期说法不一」，才知道下面的分数差是它的后果。
    // 两边都过 `cycle_str_of`（唯一实现）：目录给数字 `7`、详情给字符串 `"7"` 是同一个
    // 说法，不能被判成不一。
    push_str(
        &mut drifts,
        "updateCycle",
        &d.cycle_str(),
        &cycle_str_of(Some(&row.update_cycle)),
    );
    push_bool(
        &mut drifts,
        "stopped",
        verdict.fired.iter().any(|c| c.id == "stopped-update"),
        row.stopped,
    );
    // score 无条件比：停更两侧同判了（周期进了 `Dataset`，`scoring::score` 读的就是它），
    // 逾期是 `ScoreRule::Annotate` 不进分，所以两侧口径相同。权重改了照样抓得住。
    push_f64(&mut drifts, "score", verdict.score, row.score);

    if drifts.is_empty() {
        Reconcile::Same
    } else {
        Reconcile::JudgementDrift(drifts)
    }
}

fn push_usize(out: &mut Vec<Drift>, field: &'static str, live: usize, stored: usize) {
    if live != stored {
        out.push(Drift {
            field,
            live: live.to_string(),
            stored: stored.to_string(),
        });
    }
}

fn push_i64(out: &mut Vec<Drift>, field: &'static str, live: i64, stored: i64) {
    if live != stored {
        out.push(Drift {
            field,
            live: live.to_string(),
            stored: stored.to_string(),
        });
    }
}

fn push_str(out: &mut Vec<Drift>, field: &'static str, live: &str, stored: &str) {
    if live != stored {
        out.push(Drift {
            field,
            live: live.to_string(),
            stored: stored.to_string(),
        });
    }
}

#[expect(
    clippy::fn_params_excessive_bools,
    reason = "live / stored 就是本行要对比的两个 bool 值本身（实时取回 vs 存证快照），与 push_f64 / push_str 同形；caller 传的都是变量，不会写 `push_bool(&mut v, \"x\", true, false)` 这种看不懂的位量。"
)]
fn push_bool(out: &mut Vec<Drift>, field: &'static str, live: bool, stored: bool) {
    if live != stored {
        out.push(Drift {
            field,
            live: live.to_string(),
            stored: stored.to_string(),
        });
    }
}

fn push_f64(out: &mut Vec<Drift>, field: &'static str, live: f64, stored: f64) {
    // 非有限值走精确比较：NaN 与任何数都「不相等」，但差值恒 NaN 会让下面这个
    // 条件恒 false，把分叉放过去。
    let same = if live.is_finite() && stored.is_finite() {
        (live - stored).abs() < F64_TOLERANCE
    } else {
        live == stored || (live.is_nan() && stored.is_nan())
    };
    if !same {
        out.push(Drift {
            field,
            live: live.to_string(),
            stored: stored.to_string(),
        });
    }
}

fn push_list(out: &mut Vec<Drift>, field: &'static str, live: &[String], stored: &[String]) {
    if live != stored {
        out.push(Drift {
            field,
            live: format!("{live:?}"),
            stored: format!("{stored:?}"),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Proof;
    use assay_judge::checks::NoVerdict;

    /// 浙江详情响应：三个声明字段，说明 12 字（不短），平台说有样例。
    ///
    /// `dopSourceInfo` 里带周期与最后更新时间（2026-12-09 实测：详情接口与目录分页逐字
    /// 相同），所以停更与逾期在实时侧同样判得了，不再整项列为「判不了」。
    const ZJ_DETAIL: &str = r#"{"result":{
        "columnList":[{"colNameCn":"主键"},{"colNameCn":"名称"},{"colNameCn":"备注"}],
        "hasPreviewData":1,
        "dopSourceInfo":{"description":"这是一段十二字的说明文字",
            "updateCycle":"每月","updateTime":"2026-11-01 00:00:00"}
    }}"#;

    /// 测试用的基准日。判定链不读时钟，基准日必须显式给——同一份响应配同一个基准日就
    /// 得到逐字相同的结论，换基准日才是换口径。
    const TEST_BASE: Ymd = (2026, 11, 14);

    /// 浙江样例响应：表头缺「备注」→ `extra`/`missing` 都要动，列数对不上。
    const ZJ_PREVIEW: &str =
        r#"{"result":{"data":[["主键","名称"],["1","甲"],["2",""],["3",null]]}}"#;

    fn zj_raw() -> Raw {
        Raw {
            detail: ZJ_DETAIL.as_bytes().to_vec(),
            preview: Some(ZJ_PREVIEW.as_bytes().to_vec()),
        }
    }

    // ── 请求形状 ────────────────────────────────────────────────────────

    /// 代理白名单按路径正则对账：id 里的 `+ / =` 必须编码，编码规则只有一份
    /// （`zj::enc`）。漏一个字符，平台会返回 200 + 空数据而不是报错——静默丢数据。
    #[test]
    fn zj_paths_percent_encode_the_id() {
        let r = detail_request(Source::Zj, "ab+cd/ef=gh");
        assert_eq!(r.method, "POST");
        assert_eq!(r.path, "/zj/dataCatalog/catalogDetail/ab%2Bcd%2Fef%3Dgh");
        assert_eq!(r.body.as_deref(), Some("{}"));
    }

    /// 样例请求体必须与存证侧逐字相同，条数取全项目唯一的 `PREVIEW_SIZE`。
    /// 换个数，两侧拿到的就不是同一张表，指纹必然对不上。
    #[test]
    fn zj_preview_body_matches_the_stored_request() {
        let r = preview_request(Source::Zj, "x");
        assert_eq!(
            r.path, "/zj/dataCatalog/catalogDataPreview/x",
            "路径必须落在代理白名单里"
        );
        assert_eq!(r.body.as_deref(), Some(r#"{"current":1,"size":10}"#));
        assert_eq!(PREVIEW_SIZE, 10, "样例条数被改了：存证、证明、实时要一起改");
    }

    /// hzdata 一个响应给全 metadata + 样例，所以详情与样例同址；它没有 Referer、
    /// 不带 body，方法也是 GET。
    #[test]
    fn hzdata_detail_and_preview_are_the_same_get() {
        let d = detail_request(Source::Hzdata, "S330000TAB0220210528000532");
        let p = preview_request(Source::Hzdata, "S330000TAB0220210528000532");
        assert_eq!(d, p, "hzdata 不该发两次请求");
        assert_eq!(d.method, "GET");
        assert_eq!(d.path, "/hz/api/tables/S330000TAB0220210528000532");
        assert!(d.body.is_none());
    }

    /// 前缀必须与代理 `ROUTES` 的键一致：改一边就 404。
    #[test]
    fn prefixes_match_the_proxy_route_keys() {
        assert_eq!(Source::Zj.prefix(), "/zj");
        assert_eq!(Source::Hzdata.prefix(), "/hz");
    }

    // ── 判定链 ──────────────────────────────────────────────────────────

    /// 完整链路：解析 → 测量 → 判定 → 指纹。断言的是「和存证侧同一套口径」，
    /// 不是「看起来合理」。
    #[test]
    fn zj_verdict_walks_the_shared_judgement_chain() {
        let v = judge(Source::Zj, "zj-1", &zj_raw(), TEST_BASE).unwrap();
        let d = &v.dataset;
        assert_eq!(d.id, "zj-1");
        assert_eq!(d.declared_cols, 3, "声明字段来自详情接口的 columnList");
        assert_eq!(d.declared_source.as_deref(), Some("detail"));
        assert_eq!(d.sample_cols, 2);
        assert_eq!(d.sample_rows, 3, "样例 3 行");
        assert_eq!(d.missing_fields, vec!["备注".to_string()]);
        assert!(d.extra_fields.is_empty());
        assert_eq!(
            d.schema_kind.as_deref(),
            Some("列数不一致"),
            "列数不同优先于名字差异"
        );
        // 表头 2 列 × 3 行 = 6 格，空 1 格（`""`）+ 1 格 null = 2 格空。
        // `matrix::empty_rate` 会 round 到四位小数，所以是 0.3333 而不是 2/6 的精确值。
        assert!((d.empty_rate - 0.3333).abs() < 1e-12, "{}", d.empty_rate);
        assert_eq!(d.has_preview, 1);
        assert_eq!(v.table.len(), 4, "表头 1 行 + 数据 3 行");
        assert_eq!(v.fingerprint, fingerprint(&v.table), "指纹算的就是这张表");
        assert_eq!(v.fingerprint.len(), 64);
        assert!(
            v.fired.iter().any(|c| c.id == "schema-count"),
            "列数不一致该命中：{:?}",
            v.fired
        );
        assert!(!v.fired.iter().any(|c| c.id == "no-preview"));
    }

    /// hzdata 没有独立字段清单，声明只能取样例表头——`declaredSource` 必须如实标成
    /// `sample-header`，否则读者会把「重言式对照」当成「字段真的全对」。
    #[test]
    fn hzdata_declares_from_sample_header_and_says_so() {
        // 字节串里不能放非 ASCII，所以用普通 raw string 再取字节。
        let detail = r#"{"metadata":{"description":"一段说明文字"},
            "resource":{"preview":{"result":{"data":[
                ["序号","时间区间"],["2","2020-12"],["99","2021-07"]
            ]}}}}"#
            .as_bytes();
        let v = judge(
            Source::Hzdata,
            "S1",
            &Raw {
                detail: detail.to_vec(),
                preview: None,
            },
            TEST_BASE,
        )
        .unwrap();
        assert_eq!(v.dataset.declared_source.as_deref(), Some("sample-header"));
        assert_eq!(v.dataset.declared_cols, 2);
        assert_eq!(v.dataset.sample_cols, 2);
        assert!(v.dataset.missing_fields.is_empty());
        assert!(v.dataset.extra_fields.is_empty());
        assert_eq!(
            v.dataset.schema_kind.as_deref(),
            Some("一致"),
            "声明 == 表头时对照是重言式，分类上是「一致」，但来源标了 sample-header"
        );
        // hzdata 详情里只有抓取痕迹、没有更新时间：逾期必须如实落进「判不了」并带原因。
        // 拿抓取时间冒充更新时间会把「从未更新」判成「刚更新过」，而页面上看不出来。
        let ids: Vec<&str> = v.undecidable.iter().map(|u| u.check.id).collect();
        assert_eq!(
            ids,
            vec!["stopped-update", "overdue-claim"],
            "{:?}",
            v.undecidable
        );
        assert_eq!(v.undecidable[0].reason, Some(NoVerdict::NoCycle));
        assert_eq!(v.undecidable[1].reason, Some(NoVerdict::NoUpdateTime));
        assert!(
            v.timing.update_time.is_none(),
            "不该编出一个更新时间：{:?}",
            v.timing
        );
    }

    /// 详情给了周期与更新时间：停更与逾期都**真判**，不再整项列为「判不了」。
    ///
    /// 2026-12-09 之前这两项在实时侧是整项判不了（当时以为详情里没有时效字段）；实测
    /// 详情里有，且与目录分页逐字相同。
    #[test]
    fn time_checks_are_decided_from_the_detail_response() {
        let v = judge(Source::Zj, "zj-1", &zj_raw(), TEST_BASE).unwrap();
        assert!(
            v.undecidable.is_empty(),
            "周期与更新时间都给了，不该有判不了的：{:?}",
            v.undecidable
        );
        assert!(!v.fired.iter().any(|c| c.id == "stopped-update"));
        assert!(
            !v.fired.iter().any(|c| c.id == "overdue-claim"),
            "11-01 更新、基准日 11-14、周期每月：在周期之内"
        );
        assert_eq!(v.timing.update_cycle.as_deref(), Some("每月"));
        assert_eq!(v.timing.update_time.as_deref(), Some("2026-11-01 00:00:00"));
        assert_eq!(v.base, TEST_BASE, "基准日必须原样留在结论里给面板印");
    }

    /// 详情没给周期 / 更新时间：必须进「判不了」并**带原因**，不能印成「未命中」。
    ///
    /// 把「没判」印成「查过没问题」是这一层最该防的事；不带原因的话读者不知道该补什么。
    #[test]
    fn a_detail_without_timing_is_undecidable_with_reasons() {
        let detail = r#"{"result":{
            "columnList":[{"colNameCn":"主键"},{"colNameCn":"名称"}],
            "hasPreviewData":1,
            "dopSourceInfo":{"description":"这是一段十二字的说明文字"}
        }}"#;
        let v = judge(
            Source::Zj,
            "x",
            &Raw {
                detail: detail.as_bytes().to_vec(),
                preview: Some(ZJ_PREVIEW.as_bytes().to_vec()),
            },
            TEST_BASE,
        )
        .unwrap();
        let ids: Vec<&str> = v.undecidable.iter().map(|u| u.check.id).collect();
        assert_eq!(
            ids,
            vec!["stopped-update", "overdue-claim"],
            "判不了的恰好是这两条（按登记表顺序），其余八条都要真判"
        );
        assert_eq!(v.undecidable[0].reason, Some(NoVerdict::NoCycle));
        assert_eq!(v.undecidable[1].reason, Some(NoVerdict::NoUpdateTime));
        for u in &v.undecidable {
            assert!(
                !v.fired.iter().any(|f| f.id == u.check.id),
                "{} 判不了却又出现在命中列表里",
                u.check.id
            );
        }
    }

    /// 坏字节要报错，不能悄悄返回空表——空表会被下游当成「平台没给样例」，
    /// 把抓取失败伪装成平台缺陷。
    #[test]
    fn non_json_responses_are_errors_not_empty_tables() {
        let e = judge(
            Source::Zj,
            "x",
            &Raw {
                detail: b"\x00not json".to_vec(),
                preview: None,
            },
            TEST_BASE,
        )
        .unwrap_err();
        assert!(matches!(e, LiveError::DetailNotJson(_)), "{e:?}");

        let e = judge(
            Source::Zj,
            "x",
            &Raw {
                detail: ZJ_DETAIL.as_bytes().to_vec(),
                preview: Some(b"<html>502</html>".to_vec()),
            },
            TEST_BASE,
        )
        .unwrap_err();
        assert!(matches!(e, LiveError::PreviewNotJson(_)), "{e:?}");
    }

    /// 响应合法但没有表：这一条判不了，不是「判为无样例」。
    #[test]
    fn a_response_without_a_table_is_not_a_verdict() {
        let e = judge(
            Source::Zj,
            "x",
            &Raw {
                detail: ZJ_DETAIL.as_bytes().to_vec(),
                preview: Some(br#"{"result":{"data":[]}}"#.to_vec()),
            },
            TEST_BASE,
        )
        .unwrap_err();
        assert_eq!(e, LiveError::NoTable);
    }

    /// 只有表头是**事实**，不是失败：有表头就有可显示的证据。
    #[test]
    fn header_only_is_a_fact_not_a_failure() {
        let v = judge(
            Source::Zj,
            "x",
            &Raw {
                detail: ZJ_DETAIL.as_bytes().to_vec(),
                preview: Some(r#"{"result":{"data":[["主键","名称"]]}}"#.as_bytes().to_vec()),
            },
            TEST_BASE,
        )
        .unwrap();
        assert_eq!(v.dataset.sample_rows, 0);
        assert_eq!(v.dataset.sample_cols, 2);
        assert!(
            v.fired.iter().any(|c| c.id == "preview-header-only"),
            "{:?}",
            v.fired
        );
    }

    /// 指纹口径的可执行基准：这张表是 `web/evidence/05azA69gM5LYZEhkgZlOYA__/preview.json`
    /// 解析出来的 6 行，`web/data.json` 里它的 `proof.sha256` 是 `a8960342…`。
    /// 实时在浏览器里对同一份响应算出的值必须等于它——否则「实时与存证对账」不成立。
    #[test]
    fn fingerprint_matches_the_shipped_proof() {
        let table: Vec<Vec<String>> = vec![
            vec![
                "主键",
                "分类代码",
                "分类名称",
                "创建人",
                "创建时间",
                "修改人",
                "修改时间",
                "备注",
            ],
            vec!["27", "HW27", "含锑废物", "", "1582166050000", "", "", ""],
            vec![
                "6",
                "HW06",
                "废有机溶剂与含有机溶剂废物",
                "",
                "1582166050000",
                "",
                "",
                "",
            ],
            vec!["43", "HW47", "含钡废物", "", "1582166050000", "", "", ""],
            vec![
                "33",
                "HW33",
                "无机氰化物废物",
                "",
                "1582166050000",
                "",
                "",
                "",
            ],
            vec!["36", "HW36", "石棉废物", "", "1582166050000", "", "", ""],
        ]
        .into_iter()
        .map(|r| r.into_iter().map(String::from).collect())
        .collect();
        assert_eq!(
            fingerprint(&table),
            "a8960342e9df3ac86e857a8aa50744dc46fccdd73a57c48b7776d14d66005286"
        );
    }

    // ── 取数 ────────────────────────────────────────────────────────────

    /// native 上的 `block_on`：请求链是纯 async、退避在 native 上不等真墙钟，
    /// 一个空 waker 循环跑到底就够。
    fn block_on<F: std::future::Future>(fut: F) -> F::Output {
        use std::task::{Context, Poll, Waker};
        let mut fut = std::pin::pin!(fut);
        let waker = Waker::noop();
        let mut cx = Context::from_waker(waker);
        loop {
            if let Poll::Ready(out) = fut.as_mut().poll(&mut cx) {
                return out;
            }
        }
    }

    /// 尾部斜杠要吃掉：`https://x.dev//zj/...` 会让代理的路由正则匹配不上而 404。
    #[test]
    fn proxy_url_eats_trailing_slashes() {
        assert_eq!(proxy_url("https://x.dev", "/zj/a"), "https://x.dev/zj/a");
        assert_eq!(proxy_url("https://x.dev/", "/zj/a"), "https://x.dev/zj/a");
        assert_eq!(proxy_url("https://x.dev//", "/zj/a"), "https://x.dev/zj/a");
    }

    /// 批次标签认不出来就是 `None`：猜错源会拿到一个「看起来正常」的响应。
    #[test]
    fn an_unknown_batch_label_is_not_a_guessed_source() {
        assert_eq!(
            source_from_label("浙江省 公共数据开放平台"),
            Some(Source::Zj),
            "标签里夹了空白也要认得出：产物是人写的，格式不保证"
        );
        assert_eq!(
            source_from_label("浙江省公共数据开放平台"),
            Some(Source::Zj)
        );
        assert_eq!(source_from_label("hzdata"), Some(Source::Hzdata));
        assert_eq!(source_from_label("某个还没接的平台"), None);
        assert_eq!(source_from_label(""), None);
    }

    /// 代理地址：地址栏优先；两个都没有就是空串（[`fetch`] 会当场拒）。
    #[test]
    fn the_address_bar_proxy_overrides_the_build_time_one() {
        assert_eq!(
            configured_proxy(Some(" https://a.dev "), Some("https://b.dev")),
            "https://a.dev"
        );
        assert_eq!(
            configured_proxy(Some("   "), Some("https://b.dev")),
            "https://b.dev",
            "地址栏写了空值等于没写，不能把构建期的地址盖掉"
        );
        assert_eq!(configured_proxy(None, None), "");
        assert_eq!(configured_proxy(Some(""), Some("")), "");
    }

    /// 没配代理地址就直接拒，不去发一个无意义的相对请求。
    /// 把「没部署」表现成「上游挂了」是最容易骗到人的一种错。
    #[test]
    fn an_unconfigured_proxy_is_refused_before_any_request() {
        let e = block_on(fetch(
            "  ",
            Source::Zj,
            "x",
            Policy::default(),
            &Cancel::new(),
            TEST_BASE,
        ))
        .unwrap_err();
        match e {
            FetchError::Request {
                platform,
                stage,
                failure,
            } => {
                assert_eq!(platform, "浙江省公共数据开放平台");
                assert_eq!(stage, "详情");
                assert!(matches!(failure, Failure::Offline(_)), "{failure:?}");
            }
            other => panic!("应为 Request，实际 {other:?}"),
        }
    }

    /// native 上没有 fetch：必须以「发不出去」收口，不能假装判定成功。
    #[test]
    fn native_fetch_fails_loudly_instead_of_faking_a_verdict() {
        let e = block_on(fetch(
            "https://proxy.example",
            Source::Zj,
            "x",
            Policy::default().attempts(1),
            &Cancel::new(),
            TEST_BASE,
        ))
        .unwrap_err();
        assert!(matches!(e, FetchError::Request { .. }), "{e:?}");
        let s = e.sentence();
        assert!(s.contains("浙江省公共数据开放平台"), "{s}");
        assert!(s.contains("详情"), "{s}");
    }

    // ── 对账 ────────────────────────────────────────────────────────────

    /// 按实时结论造一行「存证侧」的 `Row`：字段全部从 `Verdict` 抄，
    /// 这样只改一个字段就能造出分叉，其余全绿。
    ///
    /// `updateCycle` / `stopped` 也要抄：它们现在参与对账，不抄的话「两侧一致」这个
    /// 前提本身就不成立，后面每条分叉测试都会变成假绿。
    fn stored_row(v: &Verdict) -> Row {
        Row {
            id: v.dataset.id.clone(),
            declared_cols: v.dataset.declared_cols,
            sample_cols: v.dataset.sample_cols,
            sample_rows: v.dataset.sample_rows,
            empty_rate: v.dataset.empty_rate,
            all_empty_cols: v.dataset.all_empty_cols,
            missing_fields: v.dataset.missing_fields.clone(),
            extra_fields: v.dataset.extra_fields.clone(),
            schema_kind: v.dataset.schema_kind.clone().unwrap_or_default(),
            desc_len: v.dataset.desc_len,
            has_preview: v.dataset.has_preview,
            score: v.score,
            update_cycle: v
                .dataset
                .update_cycle
                .clone()
                .unwrap_or(serde_json::Value::Null),
            stopped: v.fired.iter().any(|c| c.id == "stopped-update"),
            proof: Some(Proof {
                sha256: v.fingerprint.clone(),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn no_stored_row_or_no_proof_means_no_baseline() {
        let v = judge(Source::Zj, "zj-1", &zj_raw(), TEST_BASE).unwrap();
        assert_eq!(reconcile(&v, None), Reconcile::NoBaseline);

        let mut row = stored_row(&v);
        row.proof = None;
        assert_eq!(reconcile(&v, Some(&row)), Reconcile::NoBaseline);

        let mut row = stored_row(&v);
        row.proof = Some(Proof::default());
        assert_eq!(
            reconcile(&v, Some(&row)),
            Reconcile::NoBaseline,
            "存证指纹为空等于没有对照物，不能当成「一致」"
        );
    }

    /// 同一份数据、同一套结论：逐项相同才是 `Same`。
    #[test]
    fn identical_verdict_and_row_reconcile_as_same() {
        let v = judge(Source::Zj, "zj-1", &zj_raw(), TEST_BASE).unwrap();
        assert_eq!(reconcile(&v, Some(&stored_row(&v))), Reconcile::Same);
    }

    /// 指纹不同 = 上游真的更新了样例表。这是实时模式要报的事，必须单独一档。
    #[test]
    fn a_different_fingerprint_is_a_table_change() {
        let v = judge(Source::Zj, "zj-1", &zj_raw(), TEST_BASE).unwrap();
        let mut row = stored_row(&v);
        row.proof = Some(Proof {
            sha256: "0".repeat(64),
            ..Default::default()
        });
        match reconcile(&v, Some(&row)) {
            Reconcile::TableChanged { live, stored } => {
                assert_eq!(live, v.fingerprint);
                assert_eq!(stored, "0".repeat(64));
            }
            other => panic!("应为 TableChanged，实际 {other:?}"),
        }
    }

    /// 指纹相同但判定字段有出入 = 我们自己分叉了，必须单独点名。
    /// 混进 `TableChanged`，读者会把「算错了」当成「平台更新了」。
    #[test]
    fn same_table_but_different_judgement_is_a_drift_not_a_change() {
        let v = judge(Source::Zj, "zj-1", &zj_raw(), TEST_BASE).unwrap();
        let mut row = stored_row(&v);
        row.sample_rows = 99;
        row.score = 4.5;
        match reconcile(&v, Some(&row)) {
            Reconcile::JudgementDrift(drifts) => {
                let fields: Vec<&str> = drifts.iter().map(|d| d.field).collect();
                assert_eq!(fields, vec!["sampleRows", "score"], "{drifts:?}");
                assert_eq!(drifts[0].live, v.dataset.sample_rows.to_string());
                assert_eq!(drifts[0].stored, "99");
            }
            other => panic!("应为 JudgementDrift，实际 {other:?}"),
        }
    }

    /// 分数差**一律**报分叉：两侧口径已经相同。
    ///
    /// 2026-12-09 之前这里有一处豁免（存证命中停更 / 逾期时不比 score），因为当时实时
    /// 判不了这两项；详情接口给了时效字段之后豁免必须撤掉——留着它，权重改了也抓不住。
    #[test]
    fn a_score_difference_is_always_a_drift() {
        let v = judge(Source::Zj, "zj-1", &zj_raw(), TEST_BASE).unwrap();
        let mut row = stored_row(&v);
        row.stopped = true;
        row.score = v.score + 1.0;
        match reconcile(&v, Some(&row)) {
            Reconcile::JudgementDrift(drifts) => {
                let fields: Vec<&str> = drifts.iter().map(|d| d.field).collect();
                assert_eq!(fields, vec!["stopped", "score"], "{drifts:?}");
            }
            other => panic!("应为 JudgementDrift，实际 {other:?}"),
        }
    }

    /// 数组顺序也是契约：`missingFields` 只是顺序变了仍算分叉。
    #[test]
    fn a_reordered_field_list_is_a_drift() {
        let v = judge(
            Source::Zj,
            "x",
            &Raw {
                detail: r#"{"result":{"columnList":[{"colNameCn":"甲"},{"colNameCn":"乙"}],
                    "hasPreviewData":1,"dopSourceInfo":{"description":"十二个字的一段说明"}}}"#
                    .as_bytes()
                    .to_vec(),
                preview: Some(r#"{"result":{"data":[["丙"],["1"]]}}"#.as_bytes().to_vec()),
            },
            TEST_BASE,
        )
        .unwrap();
        let mut row = stored_row(&v);
        row.missing_fields = vec!["乙".into(), "甲".into()];
        match reconcile(&v, Some(&row)) {
            Reconcile::JudgementDrift(drifts) => {
                assert_eq!(drifts.len(), 1, "{drifts:?}");
                assert_eq!(drifts[0].field, "missingFields");
            }
            other => panic!("应为 JudgementDrift，实际 {other:?}"),
        }
    }

    /// 浮点末位差不许变成分叉：JSON 往返会让 `emptyRate` 差一个 ulp，
    /// 那是同一份数据，不是两套口径。
    #[test]
    fn a_sub_tolerance_float_difference_is_not_a_drift() {
        let v = judge(Source::Zj, "zj-1", &zj_raw(), TEST_BASE).unwrap();
        let mut row = stored_row(&v);
        row.empty_rate += 1e-12;
        assert_eq!(reconcile(&v, Some(&row)), Reconcile::Same);

        // 但真差一个量级必须报出来——容差不是拿来盖分叉的。
        let mut row = stored_row(&v);
        row.empty_rate += 0.1;
        assert!(matches!(
            reconcile(&v, Some(&row)),
            Reconcile::JudgementDrift(_)
        ));
    }

    /// NaN 不能靠「差值恒 NaN → 条件恒 false」溜过去。
    #[test]
    fn a_non_finite_score_is_compared_exactly() {
        let v = judge(Source::Zj, "zj-1", &zj_raw(), TEST_BASE).unwrap();
        let mut row = stored_row(&v);
        row.score = f64::NAN;
        assert!(matches!(
            reconcile(&v, Some(&row)),
            Reconcile::JudgementDrift(_)
        ));
    }

    /// `lagDays` / `overdue` 不参与对账：两侧基准日不同（存证是本批 `capturedAt`，实时是
    /// 点击当天），差是口径差不是分叉——比了只会让读者去查判定链，而该查的是「实时用的
    /// 是哪一天」。
    #[test]
    fn lag_and_overdue_never_cause_a_drift() {
        let v = judge(Source::Zj, "zj-1", &zj_raw(), TEST_BASE).unwrap();
        let mut row = stored_row(&v);
        row.update_time = Some("2025-06-09 08:27:49".into());
        row.lag_days = Some(400);
        row.overdue = true;
        assert_eq!(reconcile(&v, Some(&row)), Reconcile::Same);
    }

    /// 平台两个接口对周期说法不一：必须报出来，而且连着 `stopped` 与 `score` 一起报。
    ///
    /// 这三项有因果：周期不一 → 停更判定不一 → 分数不一。`updateCycle` 排在最前，读者
    /// 先看到它，才知道下面的分数差不是判定链分叉。
    #[test]
    fn a_cycle_disagreement_is_reported_with_its_consequences() {
        let v = judge(Source::Zj, "zj-1", &zj_raw(), TEST_BASE).unwrap();
        let mut row = stored_row(&v);
        row.update_cycle = serde_json::json!("-1");
        row.stopped = true;
        row.score = v.score + 1.0;
        match reconcile(&v, Some(&row)) {
            Reconcile::JudgementDrift(drifts) => {
                let fields: Vec<&str> = drifts.iter().map(|d| d.field).collect();
                assert_eq!(
                    fields,
                    vec!["updateCycle", "stopped", "score"],
                    "{drifts:?}"
                );
            }
            other => panic!("应为 JudgementDrift，实际 {other:?}"),
        }
    }

    /// 数字写法与字符串写法是同一个说法：目录给 `7`、详情给 `"7"` 不能报分叉。
    ///
    /// 两边都过 `cycle_str_of`（唯一实现）——两处各写一遍三分支的话，这里会安静地报出一个
    /// 不存在的分叉，而读者会拿它去查平台。
    #[test]
    fn a_cycle_written_as_a_number_is_not_a_disagreement() {
        let mut v = judge(Source::Zj, "zj-1", &zj_raw(), TEST_BASE).unwrap();
        v.dataset.update_cycle = Some(serde_json::json!(7));
        let mut row = stored_row(&v);
        row.update_cycle = serde_json::json!("7");
        assert_eq!(reconcile(&v, Some(&row)), Reconcile::Same);
    }
}
