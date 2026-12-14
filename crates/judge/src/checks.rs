//! 检查项登记表：判定规则与阈值的唯一来源。
//!
//! 为什么要有这张表：阈值原先散在四个文件里。`desc_len < 10` 写在 `scoring`、
//! `aggregate`（两处）和前端（`app.rs` 的「有说明 / 说明过短」），`STOPPED_CYCLES`
//! 写在五个地方，`> 0.3` / `> 90` / `> 365` 各一处。改一处忘一处的后果不是编译错误，
//! 而是「首页说 1,234 条说明过短，详情页把同一条显示成『有说明』」——两个数字都
//! 出自同一份数据，却互相打脸，而且没有任何测试会红。本项目已经吃过两次这种亏
//! （`empty_avg` 反序列化失败静默归零、`fill_pct` 把最差显示成最好）。
//!
//! 所以规则集中到这里：`id`、人话、维度、权重、阈值只在 `checks.rs` 出现一次，
//! `scoring` / `aggregate` / `export` 全部从这里取；站点再把这张表原样印出来——
//! 「我们查了什么、阈值多少」不该要求读者去翻 Rust 源码。
//!
//! 前端是唯一的例外：`crates/web` 刻意不依赖本 crate（core 带 ureq 等网络依赖，
//! 拉进 wasm 会撑大产物），所以 `DESC_MIN` / `EMPTY_RATE_HIGH` 在
//! `crates/web/src/constants.rs` 有一份镜像。**改这里的常量必须同步那份镜像**，
//! `scripts/check-thresholds.sh` 会在 CI 里逐项比对，漂移即红。
//!
//! 「停更」不走镜像：`CYCLE_TABLE` 只在这里一份，导出时算成 `stopped` 布尔值，
//! 前端读字段（见 D66）。镜像只能保证「两份表一样」，保证不了「两份解析一样」；
//! 平台多一种写法就会一边红一边绿，而且两边都不报错。
//!
//! 这里刻意不做「用配置文件写规则」：一个能解释表达式的小引擎会带来新的失败面
//! （拼错字段名、未知算子、配置与代码版本错位），而它们全都在确定性路径上。
//! 现在这张表是数据，执行它的 `fires()` 只有一处实现，不存在两条执行路径。

use crate::model::Dataset;
use crate::scoring::{classify, SchemaKind};

/// 「更新周期」的语义。平台写法五花八门（`-1` / `999` / `每季度` / `不定期`），
/// 但下游只关心一件事：**这条到底是不是停更了**。
///
/// 为什么要分类而不是只判停更：`每季度` 和 `未知写法` 在「停更」上都是 false，
/// 但它们是两回事——前者是明确的低频更新，后者是我们没认出来的写法。
/// 混成一个布尔值，就没法回答「这条为什么没被标停更」。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CycleKind {
    /// 平台明说不再更新（`-1` / `999` / `不更新`）。
    Stopped,
    Realtime,
    Daily,
    Weekly,
    Monthly,
    Quarterly,
    Semiannual,
    Yearly,
    /// 明说「不定期」——声明了更新但没有节奏，不算停更。
    Irregular,
    /// 没见过的写法或空值。**不算停更**：不认识不等于停更，
    /// 把未知当停更会让「停更 11/30」这种数字凭空变大。
    Unknown,
}

/// 写法 → 语义。加一种写法只加一行；判定本身只有 `parse_cycle` 一处。
///
/// 这张表是「停更」的唯一来源：原来的 `STOPPED_CYCLES` 三字符串与之合并，
/// 免得「表里加了新写法、判停更的那份忘了改」。
pub const CYCLE_TABLE: &[(&str, CycleKind)] = &[
    ("-1", CycleKind::Stopped),
    ("999", CycleKind::Stopped),
    ("不更新", CycleKind::Stopped),
    ("停止更新", CycleKind::Stopped),
    ("不再更新", CycleKind::Stopped),
    ("实时", CycleKind::Realtime),
    ("实时更新", CycleKind::Realtime),
    ("每日", CycleKind::Daily),
    ("每天", CycleKind::Daily),
    ("日更新", CycleKind::Daily),
    ("每周", CycleKind::Weekly),
    ("周更新", CycleKind::Weekly),
    ("每月", CycleKind::Monthly),
    ("月度", CycleKind::Monthly),
    ("月更新", CycleKind::Monthly),
    ("每季", CycleKind::Quarterly),
    ("每季度", CycleKind::Quarterly),
    ("季度", CycleKind::Quarterly),
    ("每半年", CycleKind::Semiannual),
    ("半年", CycleKind::Semiannual),
    ("每年", CycleKind::Yearly),
    ("每年度", CycleKind::Yearly),
    ("年度", CycleKind::Yearly),
    ("年更新", CycleKind::Yearly),
    ("不定期", CycleKind::Irregular),
    // 「按X」句式：另一个平台用这一套（`按日`14 / `按月`47 / `按年`514 / `按周`7 /
    // `按季`14 条，2026-12-05 实测）。原来只认浙江的「每X」，于是同一个平台的
    // 同一字段，认了三种写法、丢了另外两种——这不是「不认识就不猜」，
    // 是同一种句式内的口径不一致（T003）。
    //
    // 只加**实测见过**的写法：「按天」「按半年」之类等真在数据里出现了再加，
    // 凭想象补词表会让「词表覆盖了多少」这件事变得不可核对。
    ("按日", CycleKind::Daily),
    ("按周", CycleKind::Weekly),
    ("按月", CycleKind::Monthly),
    ("按季", CycleKind::Quarterly),
    ("按年", CycleKind::Yearly),
];

/// 语义 → 允许的最大滞后天数。
///
/// **为什么阈值要挂在语义上，而不是原始写法上**：原先只有一张
/// `aggregate::BAD_CYCLE`（字面量 → 天数），那是按浙江的数字编码写死的。
/// 换个平台（有的平台用中文「按日/按月/按年」）就一条也对不上——词表认得出
/// 「按日 = 日更」，阈值表却还要再认一遍字面量，于是同一件事有两份判断依据。
/// 2026-12-05 实测：另一批 2,781 条里 `decided = 0`，一条都没判——不是数据没问题，
/// 是判定根本没用上词表。
///
/// **只给有依据的周期定阈值**：`7 / 10 / 45 / 400` 四个数原样来自 `BAD_CYCLE`，
/// 是同一批阈值的语义化重述，不是新造。`Quarterly`（90 天）与 `Semiannual`
/// （180 天）**没有现成依据，就不给**——拍一个「3 个月周期给 135 天」出来
/// 会让报告凭空多出几百条逾期，而且没人能复核这个 135 是怎么来的。
///
/// `Realtime` 也不给：实时的数据理论上不该滞后，但「多久算滞后」是业务约定，
/// 不是我们能替平台定的。
#[must_use]
pub fn kind_threshold(kind: CycleKind) -> Option<i64> {
    match kind {
        CycleKind::Daily => Some(7),
        CycleKind::Weekly => Some(10),
        CycleKind::Monthly => Some(45),
        CycleKind::Yearly => Some(400),
        // 认得出语义，但没定阈值 / 本就不该定：见上面。
        CycleKind::Realtime
        | CycleKind::Quarterly
        | CycleKind::Semiannual
        | CycleKind::Irregular
        | CycleKind::Stopped
        | CycleKind::Unknown => None,
    }
}

/// 去掉空白（含全角空格）。平台导出的值常带尾空格，`" -1 "` 与原值只差空格。
fn squeeze(raw: &str) -> String {
    raw.chars().filter(|c| !c.is_whitespace()).collect()
}

fn lookup(s: &str) -> Option<CycleKind> {
    CYCLE_TABLE
        .iter()
        .find(|(k, _)| *k == s)
        .map(|(_, kind)| *kind)
}

/// 解析更新周期。先查整串，再把尾巴上的「一次 / 更新」剥掉重查一次。
///
/// 为什么必须先查整串：`不更新` 本身就是一个键，先剥尾巴会变成 `不`——
/// 那正好把「停更」解析成「未知」。这个顺序不是风格问题，是正确性。
///
/// # 示例
///
/// ```
/// use assay_judge::checks::{parse_cycle, CycleKind};
///
/// assert_eq!(parse_cycle("每周"), CycleKind::Weekly);
/// assert_eq!(parse_cycle(" 每周一次 "), CycleKind::Weekly); // 空白与「一次」都剥掉
/// assert_eq!(parse_cycle("不更新"), CycleKind::Stopped);    // 先查整串，不是先剥「更新」
/// assert_eq!(parse_cycle("按周"), CycleKind::Weekly);       // 「按X」与「每X」同义（T003）
/// assert_eq!(parse_cycle("6"), CycleKind::Unknown);         // 6 天还是 6 个月？不知道就是不猜
/// ```
#[must_use]
pub fn parse_cycle(raw: &str) -> CycleKind {
    let s = squeeze(raw);
    if let Some(kind) = lookup(&s) {
        return kind;
    }
    let mut trimmed = s.as_str();
    for tail in ["一次", "更新"] {
        if trimmed.len() > tail.len() && trimmed.ends_with(tail) {
            trimmed = &trimmed[..trimmed.len() - tail.len()];
        }
    }
    if trimmed != s {
        if let Some(kind) = lookup(trimmed) {
            return kind;
        }
    }
    CycleKind::Unknown
}

/// 这条是不是停更。全部调用点走这一个函数，不再各自 `contains`。
///
/// # 示例
///
/// ```
/// use assay_judge::checks::is_stopped_cycle;
///
/// assert!(is_stopped_cycle("999"));
/// assert!(is_stopped_cycle("停止更新"));
/// // 不认识不等于停更：把未知当停更，会让「停更 N 条」凭空变大。
/// assert!(!is_stopped_cycle("6"));
/// assert!(!is_stopped_cycle("不定期")); // 明说没有节奏，但仍在更新
/// ```
#[must_use]
pub fn is_stopped_cycle(raw: &str) -> bool {
    parse_cycle(raw) == CycleKind::Stopped
}

/// 基准日之后超过这么多天算「明显滞后」。只用于页面提示与分桶，不参与评分。
pub const LAG_WARN_DAYS: i64 = 90;
pub const LAG_LONG_DAYS: i64 = 365;

/// 目录里带 `updateTime` 的条目至少占这么多，才算「时间戳没被抽掉」。
///
/// 滞后类指标（中位数、超 90 / 365 天）只在这一部分条目上算。平台降级时会返回
/// 「页数、条数都对、只有 `updateTime` 大面积空掉」的目录：那时样例覆盖率还高，
/// 滞后指标却在剩下的那一小撮上算，看着像变好（2026-11-18 那批 82% 没有时间戳，
/// 中位滞后 115 → 165 天）。见 `docs/bugfix/007`。
///
/// 90% 是正常批次实测（99% 以上）的对侧，不是拍出来的精确线——量级不对再调。
/// 只有一处：`audit` 拿它拦在开跑之前（3 条以上的目录才判），`aggregate` 拿它
/// 在聚合后再喊一声。
pub const MIN_UPDATE_TIME_RATIO: f64 = 0.9;

/// 目录小到这个数以下就不做覆盖率判定：三五个 fixture 目录说「九成没时间戳」
/// 没有统计意义，拦住只会让本地小样本跑批寸步难行。
pub const MIN_CATALOG_FOR_RATIO: usize = 20;

/// 「天数是否超过阈值」的唯一比较点：严格大于，恰好等于不算。
///
/// 两个阈值族都走这里——逾期判定（`overdue_verdict`，阈值 7 / 10 / 45 / 400
/// 来自 `kind_threshold`）与滞后统计（`aggregate` 的 90 / 365 分桶）。
/// 把 `>` 写成 `>=` 时不会有任何编译错误，页面只是多报一批「逾期」；
/// 边界由 `lean/FiresSpec.lean` 的 `lagExceeds` 与对账表（`-- lag --` 段，
/// 6 个阈值 × 3 个见证点 = 18 条结论）逐组合钉住。
#[must_use]
pub const fn exceeds_days(days: i64, limit: i64) -> bool {
    days > limit
}

/// 字段说明少于这么多字算「说明过短」。
pub const DESC_MIN: usize = 10;

/// 空值率高于这个比例算「偏高」。
pub const EMPTY_RATE_HIGH: f64 = 0.3;

/// 空值率对问题分的贡献：按斜率计，再封顶。
/// 这是唯一不是「命中/未命中」二值的检查项——空值率本身是连续量，
/// 把它二值化会丢掉「30% 和 90% 不该同分」这个信息。
pub const EMPTY_SLOPE: f64 = 6.0;
pub const EMPTY_CAP: f64 = 3.0;

/// 各检查项命中后对问题分的贡献。改这里就是改排序，会动到冻结产物。
pub const W_SCHEMA: f64 = 3.0;
pub const W_NAMING: f64 = 1.0;
pub const W_ALL_EMPTY: f64 = 2.0;
pub const W_STOPPED: f64 = 1.0;
pub const W_DESC: f64 = 1.0;
pub const W_NO_PREVIEW: f64 = 1.0;

/// 规则类型。每个变体对应 `fires()` 里的一个分支——不是字符串查表，
/// 所以拼错名字编译期就挂，不会静默变成「永远不命中」。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    SchemaCount,
    SchemaFieldSet,
    SchemaNamingOnly,
    AllEmptyColumn,
    EmptyRateHigh,
    StoppedUpdate,
    OverdueClaim,
    DescTooShort,
    NoPreview,
    PreviewHeaderOnly,
}

/// 这条检查怎么进问题分。
///
/// **为什么不能用 `weight == 0` 当「不计分」的哨兵**：`empty-rate-high` 的 `weight`
/// 也是 0，但它按斜率最多贡献 3 分，是排序里最重的项之一。拿 0 当哨兵，页面就会把它
/// 印成「只标注」——而同一行的 note 写着「按空值率×6 计分」，两列当场打脸。
/// 展示与真实状态分离到这里，读者没有任何办法自己发现（D47）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScoreRule {
    /// 命中即加 `weight` 分。
    Fixed,
    /// 按连续量线性计分（空值率 × 斜率，封顶）；`weight` 字段不参与。
    Slope,
    /// 只标注，不进问题分。
    Annotate,
}

impl ScoreRule {
    /// 导出到 `data.json` 的稳定标识。前端按它分流，不按中文文案匹配。
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fixed => "fixed",
            Self::Slope => "slope",
            Self::Annotate => "annotate",
        }
    }
}

/// 规则表的指纹：**规则变了，这个值就变**。
///
/// 为什么要有它：`run.json` 只记 `platform` 与条数，复核者无法判断「这份产物
/// 是按哪一版规则算的」。阈值、权重、计分方式任何一处变化，同一批数据都会得出
/// 不同的结论，而产物上看不出区别——这正是「口径悄悄改」最难抓的地方。
///
/// 指纹只覆盖**判定相关的字段**（`id` / `dim` / `weight` / `rule` / `note` 里的阈值），
/// 不覆盖人话标题：改个措辞不该让所有历史产物看起来「换了规则」。
/// 顺序也算——重排不是等价变化，`ALL` 的顺序会被 `checks` 输出直接继承。
///
/// # 示例
///
/// ```
/// use assay_judge::checks::fingerprint;
///
/// let f = fingerprint();
/// assert_eq!(f.len(), 16, "短指纹，够用且好念");
/// assert_eq!(f, fingerprint(), "同一份规则表必须稳定");
/// ```
#[must_use]
pub fn fingerprint() -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    for c in ALL {
        h.update(c.id.as_bytes());
        h.update(b"|");
        h.update(c.dim.as_bytes());
        h.update(b"|");
        // 权重是判定的一部分：用定点写法规避开浮点的末位差异。
        h.update(format!("{:.4}", c.weight).as_bytes());
        h.update(b"|");
        h.update(format!("{:?}", c.rule).as_bytes());
        h.update(b"|");
        h.update(c.note.as_bytes());
        h.update(b"\n");
    }
    let hex: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    hex[..16].to_string()
}

/// 一条检查项。字段全是 `'static`，整张表可以编译进二进制、也可以直接序列化。
#[derive(Debug, Clone, Copy)]
pub struct Check {
    pub id: &'static str,
    /// 人话。页面上直接显示，不出现「schemaMismatch」这类内部名。
    pub title: &'static str,
    /// GB/T 36344 维度。
    pub dim: &'static str,
    /// 命中后对问题分的贡献。**只在 `rule == Fixed` 时有意义**；`Slope` 与
    /// `Annotate` 的项这里是 0。判断「计不计分」请看 `rule`，别读这个数。
    pub weight: f64,
    /// 权重为什么是这个值 / 为什么不参与评分 / 阈值是多少。
    pub note: &'static str,
    pub kind: Kind,
    /// 怎么进问题分。与 `weight` 分开，是因为「加 0 分」和「不计分」不是一回事。
    pub rule: ScoreRule,
}

/// `data.json` 里 `checks` 数组的一行：一条检查项 + 本批命中数。
///
/// 单独定义，而不是在 `export` 里手写 `json!({...})`。手写的话，`Check` 加字段时
/// 导出不会跟着变——产物会悄悄少一个键，**而且没有任何编译错误**，只有读者
/// 拿到 `undefined`。有了结构体，键名由 derive 决定，`tests/artifact_parity.rs`
/// 再拿入库的 `web/data.json` 比对一次，两处都堵上。
///
/// 只导出**会被读者看到的**字段：`kind` 是内部判定分派用的，不进产物；
/// `Check::kind` 与 `id` 一一对应，前端也不需要它来判断什么。
///
/// `rule` 必须导出：前端要靠它区分「加固定分」「按斜率计分」「只标注」。
/// 少了这个字段，前端只能看 `weight == 0` 猜——而 `empty-rate-high` 的
/// `weight` 正是 0，会因此被印成「只标注」（D47）。
#[derive(Debug, Clone, Copy, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckRow {
    pub id: &'static str,
    pub title: &'static str,
    pub dim: &'static str,
    /// 命中后对问题分的贡献。只在 `rule == "fixed"` 时有意义。
    pub weight: f64,
    /// `fixed` / `slope` / `annotate`。见 [`ScoreRule`]。
    pub rule: &'static str,
    pub note: &'static str,
    /// 本批这条检查命中了多少条数据集。
    pub hits: usize,
    /// 分母：本批体检了多少条。与 `hits` 同屏显示才读得出比例。
    pub of: usize,
}

impl CheckRow {
    /// 从 `tally()` 的一项构造。`of` 是本批体检总数（`hits` 的分母）。
    #[must_use]
    pub fn new(c: &'static Check, hits: usize, of: usize) -> Self {
        Self {
            id: c.id,
            title: c.title,
            dim: c.dim,
            weight: c.weight,
            rule: c.rule.as_str(),
            note: c.note,
            hits,
            of,
        }
    }
}

/// 判定一条数据需要看的全部输入。
///
/// `update_time` 来自目录快照而不是 `Dataset` 本身——所以「逾期」这条检查
/// 在没有目录文件时会老实返回 false，而不是拿别的字段顶替。
#[derive(Debug, Clone, Copy)]
pub struct Facts<'a> {
    pub d: &'a Dataset,
    pub update_time: Option<&'a str>,
    /// 这一批的基准日。`None` 只出现在「根本没读目录」的构造里——
    /// 没有更新时间就没有滞后天数，两者同进同退。
    pub base: Option<crate::util::Ymd>,
}

impl<'a> Facts<'a> {
    /// 只有跑批产物、没有目录快照时的构造：逾期类检查一律不命中。
    pub fn of(d: &'a Dataset) -> Self {
        Self {
            d,
            update_time: None,
            base: None,
        }
    }

    /// 读目录时的构造。基准日**必须**一起给：滞后天数是「基准日 − 更新时间」，
    /// 少一个就只剩猜。原来它由 `aggregate::NOW_YMD` 这个常量补齐，
    /// 于是「12-05 抓的批次按 11-14 算」也能算出数来，只是算出来的没意义。
    pub fn with_catalog(
        d: &'a Dataset,
        update_time: Option<&'a str>,
        base: crate::util::Ymd,
    ) -> Self {
        Self {
            d,
            update_time,
            base: Some(base),
        }
    }

    pub fn lag_days(&self) -> Option<i64> {
        match (self.update_time, self.base) {
            (Some(t), Some(b)) => crate::util::lag_days(t, b),
            _ => None,
        }
    }

    /// 声称的周期都过了还没更新。算不了（写法不认识 / 认得但没阈值）时
    /// 返回 false：算不了就说算不了，不猜。
    ///
    /// 这是 [`Self::overdue_verdict`] 的**二值投影**。判定只在那一个地方实现，
    /// 这里不再手写一遍 `lag > limit`——两处各写一遍就是下一个分叉点：
    /// 报表印「逾期 0 条」（判不了的被跳过），详情页写「未逾期」（判不了的显示成
    /// 没问题），两个说法出自同一份数据却互相打脸，而且没有测试会红。
    pub fn overdue(&self) -> bool {
        matches!(self.overdue_verdict(), OverdueVerdict::Overdue)
    }

    /// 「逾期」的三态判定。
    ///
    /// 二值版把两件事压进了同一个 `false`：**「查过了，确实没逾期」** 和
    /// **「我们判不了」**。产物只印前者时，读者会把后者读成「没问题」——
    /// 另一个平台的目录 2,781 条里有 2,206 条的周期写法不在词表里，若不说清，
    /// 报告上的「逾期 162 条」会被当成「全量里只有 162 条逾期」。
    ///
    /// 所以三态要一路带到 `summary.json` 与报告正文，且**必须带原因**：
    /// 不明原因的「判不了 N 条」只让人焦虑，说不出下一步该补什么词。
    pub fn overdue_verdict(&self) -> OverdueVerdict {
        // 日期在前：没有可解析的日期，周期认得再准也算不出天数。
        let lag = match self.lag_days() {
            Some(d) => d,
            None => {
                // 这里区分「没给」与「给了但读不出」：前者是源头的缺口，
                // 后者是平台换了格式——两种都要人处理，但补的东西不一样。
                let reason = match self.update_time {
                    None => NoVerdict::NoUpdateTime,
                    Some(t) if t.trim().is_empty() => NoVerdict::NoUpdateTime,
                    Some(_) => NoVerdict::BadDate,
                };
                return OverdueVerdict::Undecided(reason);
            }
        };
        let cycle = self.d.cycle_str();
        if cycle.trim().is_empty() {
            return OverdueVerdict::Undecided(NoVerdict::NoCycle);
        }
        let Some(limit) = crate::util::cycle_threshold(&cycle) else {
            // 分两件事：词表不认识这个写法（该补词），还是认得但没定阈值（该定阈值）。
            // 合成一个数就永远不知道该补哪一头。
            let reason = match parse_cycle(&cycle) {
                CycleKind::Unknown => NoVerdict::UnknownCycle,
                _ => NoVerdict::NoThreshold,
            };
            return OverdueVerdict::Undecided(reason);
        };
        if exceeds_days(lag, limit) {
            OverdueVerdict::Overdue
        } else {
            OverdueVerdict::WithinCycle
        }
    }
}

/// 「逾期」判定的三态结果。
///
/// 只有三态才能把「判不了」从「没问题」里摘出来；两态做不到，因为两态里
/// 「false」同时承担了两种含义。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverdueVerdict {
    /// 声称的周期已经过去，而数据没更新。
    Overdue,
    /// 在声称的周期之内。
    WithinCycle,
    /// 判不了。**必须带原因**——不带原因的三态只是换了个词说「不知道」。
    Undecided(NoVerdict),
}

impl OverdueVerdict {
    /// 稳定短名，进 `summary.json`。改它等于改产物语义，不是改文案。
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Overdue => "overdue",
            Self::WithinCycle => "within-cycle",
            Self::Undecided(_) => "undecided",
        }
    }

    /// 这一条到底有没有结论。
    #[must_use]
    pub fn decided(self) -> bool {
        !matches!(self, Self::Undecided(_))
    }
}

/// 为什么判不了。
///
/// 刻意**没有「其他」兜底**：兜底桶会让「词表少了哪个写法」永远查不出来。
/// 新增一种缺口就加一个变体，让报表按类别计数、让审查方看得出该补什么。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NoVerdict {
    /// 目录快照里没有更新时间（字段缺失或空串）。
    NoUpdateTime,
    /// 有更新时间，但不是可解析的日期（平台换了格式）。
    BadDate,
    /// 没有声明更新周期。
    NoCycle,
    /// 声明了周期，但写法不在词表里。
    UnknownCycle,
    /// 写法认得（词表有），但这个周期没有定阈值——该定阈值，不是该补词。
    ///
    /// 单独一类的理由：`Quarterly` / `Semiannual` 的写法我们认识，
    /// 缺的是「多少天算逾期」这个决策。混进「写法不在词表」会让下一步
    /// 变成去补一个已经有的词，而阈值永远没人定。
    NoThreshold,
}

impl NoVerdict {
    /// 固定顺序的五个变体。报表按这个顺序印，缺的类别印 0——
    /// 读者要能看出「这一类我们查过、确实是 0」，而不是「这一类没统计」。
    pub const ALL: [Self; 5] = [
        Self::NoUpdateTime,
        Self::BadDate,
        Self::NoCycle,
        Self::UnknownCycle,
        Self::NoThreshold,
    ];

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NoUpdateTime => "no-update-time",
            Self::BadDate => "bad-date",
            Self::NoCycle => "no-cycle",
            Self::UnknownCycle => "unknown-cycle",
            Self::NoThreshold => "no-threshold",
        }
    }

    /// 给人读的一句话。报告正文用，不复用给机器读的短名。
    #[must_use]
    pub fn reason_zh(self) -> &'static str {
        match self {
            Self::NoUpdateTime => "目录未给更新时间",
            Self::BadDate => "更新时间不是可解析的日期",
            Self::NoCycle => "未声明更新周期",
            Self::UnknownCycle => "更新周期写法不在词表",
            Self::NoThreshold => "周期认得但没定阈值",
        }
    }
}

/// 判定核心的**纯事实**：没有字符串、浮点、引用与 IO，只有整数和布尔。
///
/// 为什么要单独抽出来：`fires()` 原本把「从 Dataset 取事实」和「按规则判定」
/// 搅在一个 match 里，形式化验证只能连字符串解析一起证，成本高一个量级。
/// 抽出来后 `fires_core` 是纯函数，交给 Verus 证明「对所有输入符合规格」；
/// 取事实的薄壳仍保留原有 f64 比较与文本分类，**行为逐位不变**。
///
/// 注意：这里刻意不把 `empty_rate` 转成整数 basis point。转换会引入
/// 0.3 边界的舍入语义变化；要改判定表示必须单独决策并补边界测试，
/// 不能夹在「纯重构」里悄悄做。
#[expect(
    clippy::struct_excessive_bools,
    reason = "四个 bool 都是阈值比较后的事实位（empty_rate_high / has_preview / stopped / overdue），不是模式 flag；PureFacts 同时是 `lean/FiresSpec.lean` 与 `check-rule-parity` 的命题载体，把 bool 换成 enum 会连带重写规格侧的阈值字面量与 640 组对账，不属重构范围。"
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PureFacts {
    pub schema_kind: SchemaKind,
    pub all_empty_cols: usize,
    /// 由薄壳用原来的 `empty_rate > EMPTY_RATE_HIGH` 算出。
    pub empty_rate_high: bool,
    pub desc_len: usize,
    /// 由 `d.has_preview != 0` 算出。
    pub has_preview: bool,
    pub sample_rows: usize,
    /// 由 `is_stopped_cycle(&d.cycle_str())` 算出。
    pub stopped: bool,
    /// 由 `Facts::overdue()` 算出。
    pub overdue: bool,
}

impl PureFacts {
    /// 唯一的取事实入口。字符串解析与浮点比较只发生在这里。
    #[must_use]
    pub fn from_facts(f: &Facts<'_>) -> Self {
        Self {
            schema_kind: classify(f.d),
            all_empty_cols: f.d.all_empty_cols,
            empty_rate_high: f.d.empty_rate > EMPTY_RATE_HIGH,
            desc_len: f.d.desc_len,
            has_preview: f.d.has_preview != 0,
            sample_rows: f.d.sample_rows,
            stopped: is_stopped_cycle(&f.d.cycle_str()),
            overdue: f.overdue(),
        }
    }
}

/// 全表。顺序 = 评分时的相加顺序，改动会让浮点末位变化（最后统一 `round2`，
/// 但别赌它一定盖得住），所以新增项请加在末尾。
pub const ALL: &[Check] = &[
    Check {
        id: "schema-count",
        title: "声明列数与样例列数不一致",
        dim: "一致性",
        weight: W_SCHEMA,
        note: "结构性缺失或多出，权重 3",
        kind: Kind::SchemaCount,
        rule: ScoreRule::Fixed,
    },
    Check {
        id: "schema-field-set",
        title: "字段集合对不上，且不是部门前缀造成的",
        dim: "一致性",
        weight: W_SCHEMA,
        note: "结构性不一致，权重 3",
        kind: Kind::SchemaFieldSet,
        rule: ScoreRule::Fixed,
    },
    Check {
        id: "schema-naming-only",
        title: "字段名只差部门前缀（如「鹿西乡房间数」对「房间数」）",
        dim: "一致性",
        weight: W_NAMING,
        note: "命名习惯差异，不是数据问题，权重 1",
        kind: Kind::SchemaNamingOnly,
        rule: ScoreRule::Fixed,
    },
    Check {
        id: "all-empty-column",
        title: "存在整列全空的字段",
        dim: "完整性",
        weight: W_ALL_EMPTY,
        note: "整列无值，权重 2",
        kind: Kind::AllEmptyColumn,
        rule: ScoreRule::Fixed,
    },
    Check {
        id: "empty-rate-high",
        title: "样例空值率超过 30%",
        dim: "完整性",
        weight: 0.0,
        note: "不按二值计分：按空值率×6 计分，上限 3 分",
        kind: Kind::EmptyRateHigh,
        rule: ScoreRule::Slope,
    },
    Check {
        id: "stopped-update",
        title: "平台自己标了停更（-1 / 999 / 不更新）",
        dim: "时效性",
        weight: W_STOPPED,
        note: "平台声明停止更新，权重 1",
        kind: Kind::StoppedUpdate,
        rule: ScoreRule::Fixed,
    },
    Check {
        id: "overdue-claim",
        title: "超过自称的更新周期仍未更新",
        dim: "时效性",
        weight: 0.0,
        note: "只做标注，不进问题分——它衡量的是「承诺没兑现」，与数据本身质量是两件事",
        kind: Kind::OverdueClaim,
        rule: ScoreRule::Annotate,
    },
    Check {
        id: "desc-too-short",
        title: "字段说明不足 10 字",
        dim: "规范性",
        weight: W_DESC,
        note: "说明过短，无法据此使用，权重 1",
        kind: Kind::DescTooShort,
        rule: ScoreRule::Fixed,
    },
    Check {
        id: "no-preview",
        title: "平台不提供样例数据",
        dim: "可访问性",
        weight: W_NO_PREVIEW,
        note: "平台标志为 0 且实拿 0 行，权重 1",
        kind: Kind::NoPreview,
        rule: ScoreRule::Fixed,
    },
    Check {
        id: "preview-header-only",
        title: "预览只返回了表头，没有数据行",
        dim: "可访问性",
        weight: 0.0,
        note: "只做标注，不进问题分。与 no-preview 是两件事：这个平台给了预览，但一行数据都没有。\
               也不等于 summary.withPreview——那个数的是「行数 > 0」",
        kind: Kind::PreviewHeaderOnly,
        rule: ScoreRule::Annotate,
    },
];

/// 是否属于「字段结构对不上」。三个 schema 变体的并集，也就是
/// `summary.schemaMismatch` 的口径（含「仅命名不一致」）。
///
/// 这个函数存在的理由：这个口径原来写在两处——`aggregate` 里一个三选一的
/// `matches!`，`SchemaKind::is_mismatch()` 里另一个两选一的版本。后者没人调用，
/// 但数字是 1,256，前者 1,284，谁先被拿去用谁就把统计搞错。
pub fn schema_mismatch(f: &Facts) -> bool {
    let pf = PureFacts::from_facts(f);
    ALL.iter()
        .filter(|c| {
            matches!(
                c.kind,
                Kind::SchemaCount | Kind::SchemaFieldSet | Kind::SchemaNamingOnly
            )
        })
        .any(|c| fires_core(c.kind, &pf))
}

/// 判定核心：只吃 `PureFacts`，不含任何字符串或浮点。
///
/// 这是以后 Verus 的证明对象——签名窄、输入有限、可穷举。
/// 分支与重构前的 `fires()` 一一对应，顺序不变。
#[must_use]
pub fn fires_core(kind: Kind, f: &PureFacts) -> bool {
    fires_with(kind, f, &Thresholds::CURRENT)
}

/// 一次判定用到的阈值。除 `CURRENT` 外只出现在「换了策略重放」里（D110）：
/// 同一批事实按两份阈值各算一遍，差出来的就是这次改政策的真实影响面。
///
/// 只放 `desc_min`。空值率阈值仍是 `from_facts` 造事实时算死的布尔——那样
/// `PureFacts` 保持无浮点（Lean/Verus 的输入集不含 f64）；重放时换阈值只要在
/// 造事实那一步用候选值算这个布尔即可。滞后阈值同理，目前不参与翻面对账。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Thresholds {
    pub desc_min: usize,
}

impl Thresholds {
    /// 当前生效值。与同名常量同源，改常量这里自动跟着变。
    pub const CURRENT: Self = Self { desc_min: DESC_MIN };
}

/// 按给定阈值判一条规则。`fires_core` 是它绑当前阈值的简写。
#[must_use]
pub fn fires_with(kind: Kind, f: &PureFacts, t: &Thresholds) -> bool {
    match kind {
        Kind::SchemaCount => f.schema_kind == SchemaKind::ColumnCount,
        Kind::SchemaFieldSet => f.schema_kind == SchemaKind::FieldSet,
        Kind::SchemaNamingOnly => f.schema_kind == SchemaKind::NamingOnly,
        Kind::AllEmptyColumn => f.all_empty_cols > 0,
        Kind::EmptyRateHigh => f.empty_rate_high,
        Kind::StoppedUpdate => f.stopped,
        Kind::OverdueClaim => f.overdue,
        Kind::DescTooShort => f.desc_len < t.desc_min,
        Kind::NoPreview => !f.has_preview && f.sample_rows == 0,
        Kind::PreviewHeaderOnly => f.has_preview && f.sample_rows == 0,
    }
}

/// 这条检查在给定数据上是否命中。
///
/// 取事实与判定分开：`from_facts` 保留原有文本 / 浮点语义，
/// `fires_core` 是唯一的判定出口。
pub fn fires(c: &Check, f: &Facts) -> bool {
    fires_core(c.kind, &PureFacts::from_facts(f))
}

/// 每条检查在整个批次上命中了多少条。返回顺序与 `ALL` 一致。
pub fn tally<'a, I>(facts: I) -> Vec<(&'static Check, usize)>
where
    I: IntoIterator<Item = Facts<'a>>,
{
    tally_for(RuleSet::Default, facts)
}

/// 预置规则集：从 `ALL` 里挑一组检查项，用户**选**而不**写**（D30）。
///
/// 关键设计约束：
/// - 只引用 `ALL` 里的 `Check`，不复制定义、不覆盖阈值——`fires()` 仍是唯一判定实现，
///   title/note 里的「10 字 / 30%」文案永远与常量一致（D47）。
/// - `Default` 就是现状全表，冻结产物与 4,970 条定理不受影响。
/// - 不做 `checks.yaml`、不做运行时表达式——那是确定性路径上的新失败面。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleSet {
    /// 全部 10 条，默认。与 `tally()` 现状字节级一致。
    Default,
    /// 只保留机械事实类：字段对不上、全空列、平台不给样例。
    /// 不含「说明过短」这类主观项，也不含时效性项。
    HardFacts,
    /// 只保留完整性 + 规范性：全空列、空值率、说明过短。
    Completeness,
}

impl RuleSet {
    /// 稳定标识，用于 CLI 参数与导出。
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::HardFacts => "hard-facts",
            Self::Completeness => "completeness",
        }
    }

    /// 解析 CLI 传入的标识；未知值返回 None（调用方报错，不静默回退到 default）。
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "default" => Some(Self::Default),
            "hard-facts" => Some(Self::HardFacts),
            "completeness" => Some(Self::Completeness),
            _ => None,
        }
    }

    /// 本集包含哪些检查项类型。用枚举而非字符串，拼错编译期就挂。
    fn kinds(self) -> &'static [Kind] {
        match self {
            Self::Default => &[
                Kind::SchemaCount,
                Kind::SchemaFieldSet,
                Kind::SchemaNamingOnly,
                Kind::AllEmptyColumn,
                Kind::EmptyRateHigh,
                Kind::StoppedUpdate,
                Kind::OverdueClaim,
                Kind::DescTooShort,
                Kind::NoPreview,
                Kind::PreviewHeaderOnly,
            ],
            Self::HardFacts => &[
                Kind::SchemaCount,
                Kind::SchemaFieldSet,
                Kind::SchemaNamingOnly,
                Kind::AllEmptyColumn,
                Kind::NoPreview,
                Kind::PreviewHeaderOnly,
            ],
            Self::Completeness => &[
                Kind::AllEmptyColumn,
                Kind::EmptyRateHigh,
                Kind::DescTooShort,
            ],
        }
    }

    /// 这条检查项是否属于本集。
    #[must_use]
    pub fn contains(self, c: &Check) -> bool {
        self.kinds().contains(&c.kind)
    }
}

/// 按规则集统计命中数。每条数据集只取一次事实，然后逐项调用 `fires_core`，
/// 与单条判定共用同一个核心——不存在第二条判定路径。
pub fn tally_for<'a, I>(ruleset: RuleSet, facts: I) -> Vec<(&'static Check, usize)>
where
    I: IntoIterator<Item = Facts<'a>>,
{
    let checks: Vec<&'static Check> = ALL.iter().filter(|c| ruleset.contains(c)).collect();
    let mut hits = vec![0usize; checks.len()];
    for f in facts {
        let pf = PureFacts::from_facts(&f);
        for (i, c) in checks.iter().enumerate() {
            if fires_core(c.kind, &pf) {
                hits[i] += 1;
            }
        }
    }
    checks.into_iter().zip(hits).collect()
}

/// 一条判不了的检查项，带上「为什么判不了」。
///
/// 判不了有两种：① 输入压根没有（平台没给周期 / 没给更新时间）；② 输入有但算不出
/// 结论（周期写法不在词表 / 认得但没定阈值）。不带原因的话，页面只能印「未判定」，
/// 读者无从判断该补什么——这正是 [`NoVerdict`] 分五类而不兜一个「其他」的理由。
///
/// 刻意不 derive 比较：`Check` 本身没有 `Eq`，给它加一个就等于给整张登记表加约束。
#[derive(Debug, Clone, Copy)]
pub struct Undecidable {
    pub check: &'static Check,
    /// 判不了的原因。停更的缺口是「没给周期」，与逾期的 `NoCycle` 是同一件事，
    /// 共用这个变体。
    pub reason: Option<NoVerdict>,
}

/// 有时效输入（实时模式）时跑完整张检查表。
///
/// 与存证侧**同一个** [`fires_core`] 与同一套 [`Facts`]：实时只是换了时效输入的
/// 来源（详情而不是目录分页）。三态分流住在这里，判定核心一个字没动——所以
/// `lean/FiresSpec.lean` 的对账面不受影响（`PureFacts` 里的 `overdue` / `stopped`
/// 仍是薄壳算好的 Bool）。
///
/// 「判不了」必须与「未命中」分开：拿不到结论时 `fires_core` 一定返回 false，而
/// false 读起来是「查过，没问题」——把「没判」印成「未命中」等于替平台作保。
///
/// 返回 `(命中, 判不了)`，都按 [`ALL`] 的登记顺序。
///
/// 为什么这段编排必须住在本文件：[`Facts`] 的构造只允许在这里
/// （`crates/gates/src/arch.rs` 的 `FACTS_HOME`）。在调用方手拼事实，
/// 同一份数据会因代码分支不同得到不同结论，而且没有编译错误。
#[must_use]
pub fn fires_with_timing(
    d: &Dataset,
    update_time: Option<&str>,
    base: crate::util::Ymd,
) -> (Vec<&'static Check>, Vec<Undecidable>) {
    // 名字里的 catalog 指 `update_time` 的出处；实时从详情拿同名字段，值与目录分页
    // 逐字相同（2026-12-09 实测）。刻意不另开一个构造：两个几乎一样的 `Facts`
    // 构造就是下一个分叉点，而分叉不会编译报错。
    let f = Facts::with_catalog(d, update_time, base);
    let pure = PureFacts::from_facts(&f);
    let mut fired = Vec::new();
    let mut undecidable = Vec::new();
    for check in ALL {
        match check.kind {
            Kind::OverdueClaim => match f.overdue_verdict() {
                OverdueVerdict::Overdue => fired.push(check),
                OverdueVerdict::WithinCycle => {}
                OverdueVerdict::Undecided(reason) => undecidable.push(Undecidable {
                    check,
                    reason: Some(reason),
                }),
            },
            // 停更只吃 `Dataset` 的周期字符串，但「没给周期」不等于「查过没停更」：
            // 空串在 `is_stopped_cycle` 里是 false，直接判就会印成「未命中」。
            Kind::StoppedUpdate => {
                if d.cycle_str().trim().is_empty() {
                    undecidable.push(Undecidable {
                        check,
                        reason: Some(NoVerdict::NoCycle),
                    });
                } else if fires_core(check.kind, &pure) {
                    fired.push(check);
                }
            }
            _ => {
                if fires_core(check.kind, &pure) {
                    fired.push(check);
                }
            }
        }
    }
    (fired, undecidable)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Dataset;

    /// 测试里的基准日。原来它由 `aggregate::NOW_YMD` 这个常量偷偷补上，
    /// 现在必须显式给——这正是这次改动的目的：基准日属于某一批，不属于仓库。
    const TEST_BASE: crate::util::Ymd = (2026, 11, 14);

    fn ds(declared: usize, sample: usize) -> Dataset {
        Dataset {
            declared_cols: declared,
            sample_cols: sample,
            has_preview: 1,
            desc_len: 40,
            ..Default::default()
        }
    }

    /// 给了周期与更新时间：停更不命中、逾期在周期内不命中，两项都判得了。
    #[test]
    fn timing_makes_both_time_checks_decidable() {
        let mut d = ds(2, 2);
        d.update_cycle = Some(serde_json::json!("每月"));
        let (fired, undecidable) = fires_with_timing(&d, Some("2026-11-01 00:00:00"), TEST_BASE);
        let ids: Vec<&str> = fired.iter().map(|c| c.id).collect();
        assert_eq!(
            ids,
            vec!["preview-header-only"],
            "`ds` 的 has_preview=1 + 0 行必然命中只有表头；停更与逾期都不该命中"
        );
        assert!(undecidable.is_empty(), "两项都有输入，不该有判不了的");
    }

    /// 停更码下「逾期」判不了：平台既然标了停更，就没有周期阈值可谈。
    ///
    /// 存证侧同一套 `overdue_verdict` 给出同一个结论（`NoThreshold`），所以实时与
    /// 存证在这条上不会分叉——判不了的是「周期」，不是「实时没读到」。
    #[test]
    fn a_stopped_cycle_makes_overdue_undecidable() {
        let mut d = ds(2, 2);
        d.update_cycle = Some(serde_json::json!("-1"));
        let (fired, undecidable) = fires_with_timing(&d, Some("2026-11-01 00:00:00"), TEST_BASE);
        assert!(fired.iter().any(|c| c.id == "stopped-update"));
        assert_eq!(undecidable.len(), 1);
        assert_eq!(undecidable[0].check.id, "overdue-claim");
        assert_eq!(undecidable[0].reason, Some(NoVerdict::NoThreshold));
    }

    /// 没给周期 / 没给更新时间：必须进「判不了」并带原因，不能印成「未命中」。
    #[test]
    fn a_missing_input_is_undecidable_with_a_reason() {
        let (fired, undecidable) = fires_with_timing(&ds(2, 2), None, TEST_BASE);
        let ids: Vec<&str> = undecidable.iter().map(|u| u.check.id).collect();
        assert_eq!(ids, vec!["stopped-update", "overdue-claim"]);
        assert_eq!(undecidable[0].reason, Some(NoVerdict::NoCycle));
        assert_eq!(undecidable[1].reason, Some(NoVerdict::NoUpdateTime));
        for u in &undecidable {
            assert!(
                !fired.iter().any(|f| f.id == u.check.id),
                "{} 判不了却又出现在命中列表里",
                u.check.id
            );
        }
    }

    /// 周期写法不在词表里：输入有但算不出结论，判不了且原因是「该补词」——
    /// 不是 `NoThreshold`（那个是「认得但没定阈值」，该定的是阈值而不是词）。
    #[test]
    fn an_unknown_cycle_writing_is_undecidable_not_within_cycle() {
        let mut d = ds(2, 2);
        d.update_cycle = Some(serde_json::json!("隔三差五"));
        let (_, undecidable) = fires_with_timing(&d, Some("2026-11-01 00:00:00"), TEST_BASE);
        assert_eq!(undecidable.len(), 1);
        assert_eq!(undecidable[0].check.id, "overdue-claim");
        assert_eq!(undecidable[0].reason, Some(NoVerdict::UnknownCycle));
    }

    /// 其余八项照常判。
    ///
    /// 断言的是**精确清单**而不是「命中数 + 判不了数 == 全表」：后者只在每项都命中
    /// 时成立，而少判一项恰恰不会报错，只会安静地少一个命中——只有逐项对得上才
    /// 抓得住。`ds(3, 2)` 的命中项由数据定：列数不一致（3 ≠ 2）与给了表头却没有
    /// 数据行（`has_preview = 1`、`sample_rows = 0`）。
    #[test]
    fn the_rest_of_the_table_still_fires_with_timing() {
        let mut d = ds(3, 2);
        d.update_cycle = Some(serde_json::json!("每月"));
        let (fired, undecidable) = fires_with_timing(&d, Some("2026-11-01 00:00:00"), TEST_BASE);
        let ids: Vec<&str> = fired.iter().map(|c| c.id).collect();
        assert_eq!(ids, vec!["schema-count", "preview-header-only"]);
        assert!(undecidable.is_empty(), "给了周期与更新时间，两项都判得了");
    }

    /// 表驱动：八种常见写法 + 停更码 + 空值 + 没见过的写法。
    ///
    /// 「停更 11/30」这种数字全靠这一处解析。一个分支写错，报告上的停更数
    /// 就整体偏了一档，而且**不会报错**——数字看起来仍然合理。
    #[test]
    fn cycle_table_maps_eight_writings_and_their_kinds() {
        for (raw, want) in [
            // 停更码：三种写法，语义一致
            ("-1", CycleKind::Stopped),
            ("999", CycleKind::Stopped),
            ("不更新", CycleKind::Stopped),
            ("停止更新", CycleKind::Stopped),
            ("不再更新", CycleKind::Stopped),
            // 有节奏的八种
            ("实时", CycleKind::Realtime),
            ("每日", CycleKind::Daily),
            ("每周", CycleKind::Weekly),
            ("每月", CycleKind::Monthly),
            ("每季度", CycleKind::Quarterly),
            ("每半年", CycleKind::Semiannual),
            ("每年", CycleKind::Yearly),
            ("不定期", CycleKind::Irregular),
            // 「更新」尾巴与空白不该影响结论
            ("每月更新一次", CycleKind::Monthly),
            ("  每周  ", CycleKind::Weekly),
            ("　每年", CycleKind::Yearly), // 全角空格
        ] {
            assert_eq!(parse_cycle(raw), want, "「{raw}」解析错了");
        }
        assert!(is_stopped_cycle("不更新"));
        assert!(!is_stopped_cycle("每季度"));
        assert!(
            !is_stopped_cycle("不定期"),
            "不定期是「声明了但不规律」，不是停更"
        );
    }

    /// 未知写法不算停更——不认识不等于停更。
    ///
    /// 反过来（未知当停更）会让停更数虚高；而且错得安静：报告里只会多几条
    /// 「标注停更」，没人会去核对原始字段。
    #[test]
    fn unknown_and_empty_are_not_stopped() {
        // 「每周数据」这类值长度够、结尾却不是「一次/更新」，剥尾条件里的
        // `len > tail.len() && ends_with(tail)` 两个子条件必须同时成立。
        // 若 `&&` 被改成 `||`，只要长度够就会硬剥 6 字节，「每周数据」被吃成
        // 「每周」误判成 Weekly——未知写法绝不能靠剥尾猜出来。
        for raw in [
            "",
            "   ",
            "按需",
            "T+1",
            "半年一次（视情况）",
            "每周数据",
            "0",
        ] {
            assert_eq!(parse_cycle(raw), CycleKind::Unknown, "「{raw}」应当算未知");
            assert!(!is_stopped_cycle(raw), "「{raw}」被误判成停更");
        }
    }

    /// 剥尾只在**真的以那两个尾巴结尾时**才发生。
    ///
    /// 这条钉的是 `trimmed.len() > tail.len() && trimmed.ends_with(tail)` 里的
    /// **合取**：把 `&&` 写成 `\|\|` 之后，「不够长但也剥」和「够长但没结尾也剥」
    /// 都会开始乱剥。后者更毒——`每年2次` 会被削成 `每年`，于是「没见过的写法」
    /// 静默变成「年更」，词表覆盖率凭空涨一档，而且没有任何一处会报错。
    ///
    /// `每年2次` 是真实平台上见过的写法（「每年 N 次」句式），词表里刻意没有它：
    /// 认不出来就该说认不出来，不能靠削尾猜出来。
    #[test]
    fn the_suffix_is_only_stripped_when_it_is_really_the_suffix() {
        for raw in ["每年2次", "每月更新中", "每季一次（视情况）"] {
            assert_eq!(
                parse_cycle(raw),
                CycleKind::Unknown,
                "「{raw}」不该靠削尾猜出周期"
            );
        }
        // 真的以尾巴结尾时才剥——这一侧也要钉，别把上面的测试写成「一律不剥」。
        assert_eq!(parse_cycle("每年更新"), CycleKind::Yearly);
        assert_eq!(parse_cycle("每季度一次"), CycleKind::Quarterly);
    }

    /// `parse_cycle` 剥尾条件 `trimmed.len() > tail.len()` 有一个等价变异体
    /// `>=`：只有当词表里存在「键本身恰好（或短于）尾巴」时才产生分歧——
    /// 那时剥完成空串，`lookup("")` 与 `lookup("更新")` 同为 None，结局仍相同。
    /// 白名单因此允许它活着。这条把前提做成断言：谁往 `CYCLE_TABLE` 加
    /// 「更新」这类两字键，这里先红，那条等价变异必须重新判，不能沿用。
    #[test]
    fn cycle_table_has_no_key_equal_to_a_strippable_tail() {
        for (key, _) in CYCLE_TABLE {
            for tail in ["一次", "更新"] {
                assert!(
                    !(key.len() <= tail.len() && key.ends_with(tail)),
                    "词表键「{key}」正好是（或短于）尾巴「{tail}」：\
                     parse_cycle 的 `len > tail.len()` 等价变异前提被打破，需重判"
                );
            }
        }
    }

    /// 「不更新」必须在剥尾之前被认出：先剥「更新」会剩一个「不」，
    /// 停更就变成未知。这条钉的是**顺序**，不是文案。
    #[test]
    fn stripping_the_update_suffix_must_not_eat_stopped_codes() {
        assert_eq!(squeeze("不更新"), "不更新");
        assert_eq!(parse_cycle("不更新"), CycleKind::Stopped);
        // 反向用例：确实需要剥才能认出来的写法
        assert_eq!(parse_cycle("季度更新"), CycleKind::Quarterly);
    }

    /// 重构前 `fires()` 的分支，原样留在测试里当参照物。
    /// 它和 `fires_core` 若对任何输入给出不同答案，就说明抽纯时改了行为。
    fn legacy_core(kind: Kind, f: &PureFacts) -> bool {
        match kind {
            Kind::SchemaCount => f.schema_kind == SchemaKind::ColumnCount,
            Kind::SchemaFieldSet => f.schema_kind == SchemaKind::FieldSet,
            Kind::SchemaNamingOnly => f.schema_kind == SchemaKind::NamingOnly,
            Kind::AllEmptyColumn => f.all_empty_cols > 0,
            Kind::EmptyRateHigh => f.empty_rate_high,
            Kind::StoppedUpdate => f.stopped,
            Kind::OverdueClaim => f.overdue,
            Kind::DescTooShort => f.desc_len < DESC_MIN,
            Kind::NoPreview => !f.has_preview && f.sample_rows == 0,
            Kind::PreviewHeaderOnly => f.has_preview && f.sample_rows == 0,
        }
    }

    /// 抽纯不能改行为：枚举所有事实组合，逐个 Kind 与旧分支比对。
    #[test]
    fn pure_core_matches_legacy_branches() {
        let kinds = [
            SchemaKind::Consistent,
            SchemaKind::ColumnCount,
            SchemaKind::FieldSet,
            SchemaKind::NamingOnly,
            SchemaKind::NoSample,
        ];
        let bools = [false, true];
        let mut cases = 0usize;
        for schema_kind in kinds {
            for empty_rate_high in bools {
                for stopped in bools {
                    for overdue in bools {
                        for has_preview in bools {
                            for all_empty_cols in [0, 1] {
                                for desc_len in [DESC_MIN - 1, DESC_MIN] {
                                    for sample_rows in [0, 1] {
                                        let pf = PureFacts {
                                            schema_kind,
                                            all_empty_cols,
                                            empty_rate_high,
                                            desc_len,
                                            has_preview,
                                            sample_rows,
                                            stopped,
                                            overdue,
                                        };
                                        for c in ALL {
                                            assert_eq!(
                                                fires_core(c.kind, &pf),
                                                legacy_core(c.kind, &pf),
                                                "{} 在 {pf:?} 上行为变了",
                                                c.id
                                            );
                                            cases += 1;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        assert_eq!(cases, 5 * 16 * 2 * 2 * 2 * 10);
    }

    /// 薄壳取事实必须逐字沿用旧表达式，特别是 0.3 边界与 has_preview 的 0/非 0。
    #[test]
    fn from_facts_keeps_legacy_expressions() {
        for empty_rate in [0.0, 0.3, 0.30001, 1.0] {
            for has_preview in [0, 1] {
                let d = Dataset {
                    desc_len: 9,
                    has_preview,
                    empty_rate,
                    all_empty_cols: 1,
                    declared_cols: 3,
                    sample_cols: 2,
                    update_cycle: Some(serde_json::json!("每月")),
                    ..Default::default()
                };
                let f = Facts::of(&d);
                let pf = PureFacts::from_facts(&f);
                assert_eq!(pf.empty_rate_high, empty_rate > EMPTY_RATE_HIGH);
                assert_eq!(pf.has_preview, has_preview != 0);
                assert_eq!(pf.desc_len, d.desc_len);
                assert_eq!(pf.all_empty_cols, d.all_empty_cols);
                assert_eq!(pf.stopped, is_stopped_cycle(&d.cycle_str()));
                assert_eq!(pf.overdue, f.overdue());
            }
        }
    }

    /// id 与 kind 都不能重复。重复 id 会让「按 id 取权重」取到错的那条，
    /// 重复 kind 会让同一条规则被算两次分——两种错误在运行时都看不出来。
    #[test]
    fn ids_and_kinds_are_unique() {
        for (i, a) in ALL.iter().enumerate() {
            for b in ALL.iter().skip(i + 1) {
                assert_ne!(a.id, b.id, "检查项 id 重复：{}", a.id);
                assert_ne!(a.kind, b.kind, "Kind 重复：{}", a.id);
            }
        }
    }

    /// 三个 schema 变体互斥：一条数据最多命中其中一个，
    /// 否则权重会叠着加，分数直接翻倍。
    #[test]
    fn schema_kinds_are_mutually_exclusive() {
        let cases = [
            ds(4, 4), // 一致
            ds(9, 8), // 列数
            Dataset {
                declared_cols: 1,
                sample_cols: 1,
                missing_fields: vec!["甲公司名称".into()],
                extra_fields: vec!["联系人电话".into()],
                has_preview: 1,
                desc_len: 40,
                ..Default::default()
            }, // 字段集合
        ];
        for d in cases {
            let f = Facts::of(&d);
            let hit = ALL
                .iter()
                .filter(|c| {
                    matches!(
                        c.kind,
                        Kind::SchemaCount | Kind::SchemaFieldSet | Kind::SchemaNamingOnly
                    ) && fires(c, &f)
                })
                .count();
            assert!(hit <= 1, "schema 检查组命中了 {hit} 条：{:?}", d.id);
        }
    }

    #[test]
    fn thresholds_are_the_documented_values() {
        // 这些数字是公开承诺，改了就要改文档，所以钉住。
        assert_eq!(DESC_MIN, 10);
        assert_eq!(EMPTY_RATE_HIGH, 0.3);
        assert_eq!(LAG_WARN_DAYS, 90);
        assert_eq!(LAG_LONG_DAYS, 365);
        let w: f64 = ALL.iter().map(|c| c.weight).sum();
        assert_eq!(w, 3.0 + 3.0 + 1.0 + 2.0 + 1.0 + 1.0 + 1.0);
    }

    /// 「超过」是严格大于：六个真实阈值的三个见证点，与 Lean 阈值边界表
    /// （`Parity.lean` 的 `-- lag --` 段）同一集合。`>` 写成 `>=` 时六个
    /// 「恰好等于」当场翻面。
    #[test]
    fn exceeds_days_is_strictly_greater() {
        for limit in [7, 10, 45, 90, 365, 400] {
            assert!(!exceeds_days(limit - 1, limit), "{limit} - 1 天不该算超过");
            assert!(!exceeds_days(limit, limit), "恰好 {limit} 天不该算超过");
            assert!(exceeds_days(limit + 1, limit), "{limit} + 1 天该算超过");
        }
    }

    /// 对账表必须覆盖全部真实阈值：新增一类周期却忘了进 `lean/Parity.lean`
    /// 的 `lagLimits`，这张表就会漏掉它的边界，而门禁仍然全绿。
    #[test]
    fn lag_boundary_table_covers_every_real_threshold() {
        let table = [7_i64, 10, 45, 90, 365, 400];
        let kinds = [
            CycleKind::Daily,
            CycleKind::Weekly,
            CycleKind::Monthly,
            CycleKind::Yearly,
            CycleKind::Realtime,
            CycleKind::Quarterly,
            CycleKind::Semiannual,
            CycleKind::Irregular,
            CycleKind::Stopped,
            CycleKind::Unknown,
        ];
        for kind in kinds {
            if let Some(t) = kind_threshold(kind) {
                assert!(
                    table.contains(&t),
                    "{kind:?} 的阈值 {t} 不在对账表里：先加进 lean/Parity.lean 的 lagLimits"
                );
            }
        }
        assert!(
            table.contains(&LAG_WARN_DAYS) && table.contains(&LAG_LONG_DAYS),
            "滞后常量 {LAG_WARN_DAYS} / {LAG_LONG_DAYS} 必须在对账表里"
        );
    }

    fn by_id(id: &str) -> &'static Check {
        ALL.iter()
            .find(|c| c.id == id)
            .unwrap_or_else(|| panic!("没有这条检查：{id}"))
    }

    #[test]
    fn desc_boundary_is_strictly_less_than_min() {
        let c = by_id("desc-too-short");
        let mut d = ds(1, 1);
        d.desc_len = DESC_MIN - 1;
        assert!(fires(c, &Facts::of(&d)));
        d.desc_len = DESC_MIN;
        assert!(!fires(c, &Facts::of(&d)));
    }

    /// 没有目录快照时必须老实说「算不了」，而不是拿别的字段顶替。
    #[test]
    fn overdue_needs_catalog_time() {
        let mut d = ds(1, 1);
        d.update_cycle = Some(serde_json::json!("1"));
        assert!(!Facts::of(&d).overdue());
        assert!(Facts::with_catalog(&d, Some("2020-01-01"), TEST_BASE).overdue());
        assert!(!Facts::with_catalog(&d, None, TEST_BASE).overdue());
    }

    /// 判不了的两个来源都不算逾期——「算不了就明说算不了」，不猜成逾期。
    #[test]
    fn unknown_cycle_is_not_overdue() {
        // ① 写法不在词表：`6` 是浙江里真实存在的 635 条，6 天还是 6 个月不知道。
        let mut d = ds(1, 1);
        d.update_cycle = Some(serde_json::json!("6"));
        assert!(!Facts::with_catalog(&d, Some("2020-01-01"), TEST_BASE).overdue());

        // ② 认得语义但没有阈值：季度是明确的，只是没人定「多少天算逾期」。
        //    这一条以前混在①里，于是「该补词」和「该定阈值」永远分不开。
        let mut q = ds(1, 1);
        q.update_cycle = Some(serde_json::json!("按季"));
        let f = Facts::with_catalog(&q, Some("2020-01-01"), TEST_BASE);
        assert!(!f.overdue());
        assert_eq!(
            f.overdue_verdict(),
            OverdueVerdict::Undecided(NoVerdict::NoThreshold),
            "认得上但没阈值，要归「该定阈值」而不是「该补词」"
        );
    }

    /// 同一语义的两种写法必须共享同一个阈值（T003 的不误判测试）。
    ///
    /// 「按日」和「每日」是同一件事的两个名字，不是「平台改了字段口径」。
    /// 只给其中一个加阈值，会让同一批数据里两个来源的「逾期」不可比——
    /// 而这种分叉不会让任何测试红，只会让报告上的数字对不上。
    #[test]
    fn same_meaning_two_writings_share_one_threshold() {
        let pairs = [
            ("按日", "每日"),
            ("按周", "每周"),
            ("按月", "每月"),
            ("按季", "每季"),
            ("按年", "每年"),
        ];
        for (a, b) in pairs {
            assert_eq!(parse_cycle(a), parse_cycle(b), "{a} 与 {b} 应同语义");
            assert_ne!(parse_cycle(a), CycleKind::Unknown, "{a} 应在词表里");
            assert_eq!(
                crate::util::cycle_threshold(a),
                crate::util::cycle_threshold(b),
                "{a} 与 {b} 的阈值不一致"
            );
        }
    }

    /// 阈值只给有依据的周期：认得语义不等于该定阈值。
    #[test]
    fn only_cycles_with_a_basis_have_a_threshold() {
        for kind in [
            CycleKind::Daily,
            CycleKind::Weekly,
            CycleKind::Monthly,
            CycleKind::Yearly,
        ] {
            assert!(kind_threshold(kind).is_some(), "{kind:?} 应有阈值");
        }
        for kind in [
            CycleKind::Quarterly,
            CycleKind::Semiannual,
            CycleKind::Realtime,
            CycleKind::Irregular,
            CycleKind::Stopped,
            CycleKind::Unknown,
        ] {
            assert!(
                kind_threshold(kind).is_none(),
                "{kind:?} 没有依据，不该凭空给阈值"
            );
        }
    }

    /// 二值 `overdue()` 必须与三态判定严格同源。
    ///
    /// 这条测试是给「以后有人想再写一遍 `lag > limit`」准备的：只要二值版
    /// 与三态版出现分歧，它就红。没有这条，两处判定会慢慢漂开，而漂开的那天
    /// 报表和详情页会同时显示两个不同的「逾期」数。
    #[test]
    fn binary_overdue_is_exactly_the_three_state_projection() {
        let cycles = ["1", "7", "30", "365", "每年", "按季", "", "有数据更新时"];
        let times = [
            None,
            Some(""),
            Some("2020-01-01"),
            Some("2026-11-07"),
            Some("2026-11-06"),
            Some("不是日期"),
        ];
        for c in cycles {
            for t in times {
                let mut d = ds(1, 1);
                d.update_cycle = Some(serde_json::json!(c));
                let f = Facts::with_catalog(&d, t, TEST_BASE);
                let verdict = f.overdue_verdict();
                assert_eq!(
                    f.overdue(),
                    matches!(verdict, OverdueVerdict::Overdue),
                    "周期 {c:?} / 更新时间 {t:?} 上二值与三态不一致"
                );
            }
        }
    }

    /// 四种缺口各归各类，不许混成一个「判不了」。
    #[test]
    fn undecided_carries_a_specific_reason() {
        let mut d = ds(1, 1);
        d.update_cycle = Some(serde_json::json!("1"));

        // 目录里没有这个字段
        assert_eq!(
            Facts::with_catalog(&d, None, TEST_BASE).overdue_verdict(),
            OverdueVerdict::Undecided(NoVerdict::NoUpdateTime)
        );
        // 有字段但是空串：和「没有」是同一件事，都是源头没给
        assert_eq!(
            Facts::with_catalog(&d, Some("  "), TEST_BASE).overdue_verdict(),
            OverdueVerdict::Undecided(NoVerdict::NoUpdateTime)
        );
        // 有值但解析不出日期：这是平台换了格式，要人去看
        assert_eq!(
            Facts::with_catalog(&d, Some("2026年11月"), TEST_BASE).overdue_verdict(),
            OverdueVerdict::Undecided(NoVerdict::BadDate)
        );

        // 没声明周期
        let mut no_cycle = ds(1, 1);
        no_cycle.update_cycle = None;
        assert_eq!(
            Facts::with_catalog(&no_cycle, Some("2020-01-01"), TEST_BASE).overdue_verdict(),
            OverdueVerdict::Undecided(NoVerdict::NoCycle)
        );

        // 声明了但写法不认识——非中文写法的平台目录里最常见的就是这一种
        let mut unknown = ds(1, 1);
        unknown.update_cycle = Some(serde_json::json!("有数据更新时"));
        assert_eq!(
            Facts::with_catalog(&unknown, Some("2020-01-01"), TEST_BASE).overdue_verdict(),
            OverdueVerdict::Undecided(NoVerdict::UnknownCycle)
        );
    }

    /// 纪律：判不了**不是**「在周期内」。
    ///
    /// 两个状态一旦合并，报告就会把 2,206 条没判过的数据算进「未逾期」的分母，
    /// 于是「逾期率」被稀释成一个看着很漂亮的假数字。
    #[test]
    fn undecided_is_not_within_cycle() {
        // 写法不认识
        let mut d = ds(1, 1);
        d.update_cycle = Some(serde_json::json!("6"));
        let v = Facts::with_catalog(&d, Some("2020-01-01"), TEST_BASE).overdue_verdict();
        assert!(!v.decided());
        assert_ne!(v, OverdueVerdict::WithinCycle);

        // 认得但没有阈值：日期再新也一样判不了——缺的是阈值，不是日期。
        let mut fresh = ds(1, 1);
        fresh.update_cycle = Some(serde_json::json!("按季"));
        assert!(!Facts::with_catalog(&fresh, Some("2026-11-13"), TEST_BASE)
            .overdue_verdict()
            .decided());
    }

    /// 四类缺口的短名与中文理由都要是固定字符串：它们会进 `summary.json`，
    /// 改名等于改产物语义，不能顺手改。
    #[test]
    fn novdict_labels_are_stable() {
        assert_eq!(NoVerdict::ALL.len(), 5);
        let names: Vec<_> = NoVerdict::ALL.iter().map(|n| n.as_str()).collect();
        assert_eq!(
            names,
            [
                "no-update-time",
                "bad-date",
                "no-cycle",
                "unknown-cycle",
                "no-threshold"
            ]
        );
        for n in NoVerdict::ALL {
            assert!(!n.reason_zh().is_empty(), "{n:?} 要给中文理由");
            assert!(!n.reason_zh().contains("其他"), "不许用「其他」兜底");
        }
        // 五个中文理由进的是给人看的报告正文（`aggregate` 按它分组计数），所以
        // **逐条钉死字面量**，而不是只断言「非空」或「互不相同」：
        // - 只断言非空：整个函数被替换成一句固定话，照样绿；
        // - 只断言互不相同：五条全换成另外五句，也照样绿。
        // 报表按 `ALL` 的顺序一行一类印出去，两条写同一句话时读者分不清「两类都
        // 命中了」还是「其中一类丢了、另一类被印了两遍」——字面量钉死后这个情况
        // 不可能出现。文案进的是产物，变了就等于报告换了说法，得先在 DECISIONS
        // 里记一条。
        let zh: Vec<&str> = NoVerdict::ALL.iter().map(|n| n.reason_zh()).collect();
        assert_eq!(
            zh,
            [
                "目录未给更新时间",
                "更新时间不是可解析的日期",
                "未声明更新周期",
                "更新周期写法不在词表",
                "周期认得但没定阈值"
            ],
            "理由文案变了就等于报告换了说法，得先在 DECISIONS 里记一条"
        );
    }

    /// 三态结论的短名与「有没有结论」也必须是固定语义。
    ///
    /// `as_str` 的返回值会进 `summary.json`，改名等于改产物语义；`decided` 是
    /// 「判不了」和「有结论」的唯一分界。两者都只有一处实现，也都必须被钉住——
    /// 原来只断言了 `Undecided.decided() == false`，于是「永远返回 false」
    /// 这个变异体能活下来：它把「逾期」和「没逾期」全说成「判不了」，
    /// 页面上会整体变成「无法判断」，而测试一条不红。
    #[test]
    fn overdue_verdict_labels_and_decided_are_stable() {
        assert_eq!(OverdueVerdict::Overdue.as_str(), "overdue");
        assert_eq!(OverdueVerdict::WithinCycle.as_str(), "within-cycle");
        assert_eq!(
            OverdueVerdict::Undecided(NoVerdict::NoCycle).as_str(),
            "undecided"
        );
        assert!(OverdueVerdict::Overdue.decided(), "逾期是有结论的");
        assert!(OverdueVerdict::WithinCycle.decided(), "在周期内是有结论的");
        for n in NoVerdict::ALL {
            let v = OverdueVerdict::Undecided(n);
            assert!(!v.decided(), "{n:?} 应当算「判不了」");
            assert_eq!(v.as_str(), "undecided", "{n:?} 的短名不该随原因变");
        }
    }

    /// 逾期是「严格大于」：允许 7 天，第 7 天不算逾期，第 8 天才算。
    ///
    /// 用 `>=` 时「正好到期」会被判成逾期，而这一天的数据集在账面上并不欠；
    /// 差一天的错误不会让任何测试挂掉，只会让榜单每天多出几百条误报。
    /// 日期以 `TEST_BASE`（2026-11-14）为基准：改基准日时这条会红，
    /// 那是应该的——基准日变了，所有滞后判定都要重新确认。
    #[test]
    fn overdue_boundary_is_strictly_greater_than_limit() {
        let mut d = ds(1, 1);
        d.update_cycle = Some(serde_json::json!("1")); // 允许滞后 7 天
        assert!(
            !Facts::with_catalog(&d, Some("2026-11-07"), TEST_BASE).overdue(),
            "滞后 7 天正好等于上限，不该算逾期"
        );
        assert!(
            Facts::with_catalog(&d, Some("2026-11-06"), TEST_BASE).overdue(),
            "滞后 8 天超过上限，该算逾期"
        );
    }

    /// 「有整列为空」的边界：0 列不命中，1 列命中。
    /// 少了 0 这一侧，`> 0` 被改成 `>= 0` 会让这条检查对每个数据集都命中。
    #[test]
    fn all_empty_column_needs_at_least_one() {
        let c = by_id("all-empty-column");
        let mut d = ds(1, 1);
        d.all_empty_cols = 0;
        assert!(!fires(c, &Facts::of(&d)));
        d.all_empty_cols = 1;
        assert!(fires(c, &Facts::of(&d)));
    }

    /// 空值率是「严格大于 30%」：正好 30% 不算高，30.01% 才算。
    /// 两侧都要有，否则 `<` / `==` 这类改写都能蒙混过关。
    #[test]
    fn empty_rate_boundary_is_strictly_greater_than_threshold() {
        let c = by_id("empty-rate-high");
        let mut d = ds(1, 1);

        d.empty_rate = 0.0;
        assert!(!fires(c, &Facts::of(&d)), "没有空值时不该命中");

        d.empty_rate = EMPTY_RATE_HIGH;
        assert!(!fires(c, &Facts::of(&d)), "正好 30% 不算过高");

        d.empty_rate = EMPTY_RATE_HIGH + 0.01;
        assert!(fires(c, &Facts::of(&d)), "超过 30% 才算过高");
    }

    /// 「结构对不上」必须包含「仅命名不一致」——与 `summary.schemaMismatch` 同口径。
    ///
    /// 这条测试是为了钉住一次真实的冲突：`aggregate` 里手写三选一（1,284 条），
    /// `SchemaKind::is_mismatch()` 里手写两选一（1,256 条），差的就是命名差异那 28 条。
    /// 后者没人调用，但谁先拿去用谁就把统计搞错，且不会报错。
    #[test]
    fn schema_mismatch_includes_naming_only() {
        let naming = Dataset {
            declared_cols: 2,
            sample_cols: 2,
            missing_fields: vec!["鹿西乡民宿房间数".into(), "鹿西乡民宿床位数".into()],
            extra_fields: vec!["房间数".into(), "床位数".into()],
            has_preview: 1,
            desc_len: 40,
            ..Default::default()
        };
        assert_eq!(classify(&naming), SchemaKind::NamingOnly);
        assert!(schema_mismatch(&Facts::of(&naming)));

        let clean = ds(3, 3);
        assert!(!schema_mismatch(&Facts::of(&clean)));
    }

    /// 「预览只有表头」与「没有预览」是两件事，不能合并计数。
    #[test]
    fn header_only_is_not_no_preview() {
        let mut d = ds(4, 4);
        d.has_preview = 1;
        d.sample_rows = 0;
        d.sample_cols = 4;
        let f = Facts::of(&d);
        assert!(fires(by_id("preview-header-only"), &f));
        assert!(!fires(by_id("no-preview"), &f));

        let mut none = ds(0, 0);
        none.has_preview = 0;
        let g = Facts::of(&none);
        assert!(fires(by_id("no-preview"), &g));
        assert!(!fires(by_id("preview-header-only"), &g));
    }

    /// 平台标志为 0、但实拿到了数据行：这是 audit 补上第二次探测后新出现的
    /// 状态（D114）。它不许再命中「无样例」——实拿有行就是有样例，否则详情页
    /// 写着「可预览」、检查页却说「平台不提供样例」，同一批数据两个结论。
    #[test]
    fn flagged_zero_but_rows_present_is_not_no_preview() {
        let mut d = ds(0, 0);
        d.has_preview = 0;
        d.sample_rows = 5;
        let f = Facts::of(&d);
        assert!(!fires(by_id("no-preview"), &f));
        assert!(!fires(by_id("preview-header-only"), &f));

        // 实拿 0 行时才回到「无样例」。
        d.sample_rows = 0;
        assert!(fires(by_id("no-preview"), &Facts::of(&d)));
    }

    #[test]
    fn tally_counts_each_check_independently() {
        let a = Dataset {
            declared_cols: 9,
            sample_cols: 8,
            has_preview: 1,
            desc_len: 40,
            ..Default::default()
        };
        let b = Dataset {
            declared_cols: 3,
            sample_cols: 3,
            has_preview: 1,
            desc_len: 3,
            ..Default::default()
        };
        let t = tally([Facts::of(&a), Facts::of(&b)]);
        let get = |id: &str| {
            t.iter()
                .find(|(c, _)| c.id == id)
                .map(|(_, n)| *n)
                .unwrap_or(0)
        };
        assert_eq!(get("schema-count"), 1);
        assert_eq!(get("desc-too-short"), 1);
        assert_eq!(get("no-preview"), 0);
        assert_eq!(t.len(), ALL.len());
    }

    /// `default` 规则集必须与原来的 `ALL` 全表逐项一致——这是冻结产物的红线：
    /// 新增规则集绝不能悄悄改变线上榜单的命中数。
    #[test]
    fn default_ruleset_is_the_whole_table() {
        let ids: Vec<&str> = ALL
            .iter()
            .filter(|c| RuleSet::Default.contains(c))
            .map(|c| c.id)
            .collect();
        assert_eq!(ids, ALL.iter().map(|c| c.id).collect::<Vec<_>>());
        assert_eq!(RuleSet::Default.as_str(), "default");
    }

    /// 每个预置集都要非空、不重复；三套的名字稳定且只认白名单。
    #[test]
    fn rulesets_are_nonempty_and_parse_strictly() {
        for rs in [RuleSet::Default, RuleSet::HardFacts, RuleSet::Completeness] {
            let count = ALL.iter().filter(|c| rs.contains(c)).count();
            assert!(count > 0, "{} 规则集是空的", rs.as_str());
        }
        assert_eq!(RuleSet::parse("default"), Some(RuleSet::Default));
        assert_eq!(RuleSet::parse("hard-facts"), Some(RuleSet::HardFacts));
        assert_eq!(RuleSet::parse("completeness"), Some(RuleSet::Completeness));
        assert_eq!(RuleSet::parse(""), None);
        assert_eq!(RuleSet::parse("HARD-FACTS"), None, "标识区分大小写");
        assert_eq!(
            RuleSet::parse("checks.yaml"),
            None,
            "不接受任意表达式配置名"
        );
    }

    /// 子集只统计选中的项：`hard-facts` 不含「说明过短」，`completeness` 含它。
    /// 这条锁住"规则集真的改变了统计口径"，而不只是改了个标签。
    #[test]
    fn tally_for_only_counts_selected_checks() {
        let short_desc = Dataset {
            declared_cols: 3,
            sample_cols: 3,
            has_preview: 1,
            desc_len: 3, // 命中 desc-too-short
            ..Default::default()
        };
        let facts = [Facts::of(&short_desc)];

        let hard = tally_for(RuleSet::HardFacts, facts.iter().copied());
        assert!(
            hard.iter().all(|(c, _)| c.id != "desc-too-short"),
            "hard-facts 不该统计说明过短"
        );

        let complete = tally_for(RuleSet::Completeness, facts.iter().copied());
        let hit = complete
            .iter()
            .find(|(c, _)| c.id == "desc-too-short")
            .map(|(_, n)| *n)
            .unwrap_or(0);
        assert_eq!(hit, 1, "completeness 应统计到说明过短");
    }

    /// `tally()` 与 `tally_for(Default, ..)` 必须逐项相等——
    /// 保证老调用方（export / term）的行为一个字节都没变。
    #[test]
    fn tally_and_tally_for_default_agree() {
        let d = Dataset {
            declared_cols: 9,
            sample_cols: 8,
            has_preview: 1,
            desc_len: 3,
            empty_rate: 0.5,
            all_empty_cols: 1,
            ..Default::default()
        };
        let facts = [Facts::of(&d)];
        let old = tally(facts.iter().copied());
        let new = tally_for(RuleSet::Default, facts.iter().copied());
        assert_eq!(
            old.iter().map(|(c, n)| (c.id, *n)).collect::<Vec<_>>(),
            new.iter().map(|(c, n)| (c.id, *n)).collect::<Vec<_>>()
        );
    }

    /// 计分方式、权重、文案三者必须互相说得通。
    ///
    /// 页面「问题分」列按 `rule` 渲染，note 里写着「权重 N」。任一处与 `weight`
    /// 对不上，页面就会给出自相矛盾的说法——两边都「看起来合理」，没有任何东西会报错。
    /// 这正是 D47 记的那次：`empty-rate-high` 的 `weight` 是 0，页面印「只标注」，
    /// 同一行的 note 却写着「按空值率×6 计分」。
    #[test]
    fn rule_weight_and_prose_agree() {
        for c in ALL {
            match c.rule {
                ScoreRule::Fixed => assert!(
                    c.weight > 0.0,
                    "{} 标了 fixed 却带 0 权重，页面上会显示成「+0」",
                    c.id
                ),
                ScoreRule::Slope | ScoreRule::Annotate => assert!(
                    c.weight == 0.0,
                    "{} 没有固定分，weight 应为 0，实际 {}",
                    c.id,
                    c.weight
                ),
            }
            if c.rule == ScoreRule::Annotate {
                assert!(
                    c.note.contains("不进问题分"),
                    "{} 只标注，note 必须明说不计分（别让读者猜）：{}",
                    c.id,
                    c.note
                );
            }
            // 反向也要成立：note 说了「不进问题分」的项，rule 必须是 Annotate。
            // 少了这一半，把 Annotate 改成 Slope 不会有任何断言变红——`weight` 都是 0，
            // 而 note 检查只在前者触发。
            assert_eq!(
                c.note.contains("不进问题分"),
                c.rule == ScoreRule::Annotate,
                "{} 的 note 与 rule 对不上：note={}，rule={:?}",
                c.id,
                c.note,
                c.rule
            );
        }
    }

    /// `as_str()` 是导出给前端的**稳定标识**，前端按它分流（`annotate` → 只标注、
    /// `slope` → 按斜率、其余 → `+N`）。三个值钉死：改坏一个，页面会把那类规则
    /// 全部渲染成「+0」，而编译、单测、axe 都不会报。
    #[test]
    fn score_rule_exports_stable_identifiers() {
        assert_eq!(ScoreRule::Fixed.as_str(), "fixed");
        assert_eq!(ScoreRule::Slope.as_str(), "slope");
        assert_eq!(ScoreRule::Annotate.as_str(), "annotate");
        for c in ALL {
            assert!(
                matches!(c.rule.as_str(), "fixed" | "slope" | "annotate"),
                "{} 导出了未知的计分标识：{}",
                c.id,
                c.rule.as_str()
            );
        }
    }

    /// `CheckRow` 的 `rule` 必须来自 `Check::rule`。写成常量的话，导出里每一行
    /// 都会是同一个值——`artifact_parity` 只比键名，比不出这个。
    #[test]
    fn check_row_carries_the_rule_through() {
        for c in ALL {
            let row = CheckRow::new(c, 0, 0);
            assert_eq!(row.rule, c.rule.as_str(), "{} 的导出丢了计分方式", c.id);
        }
    }

    /// 页面上的阈值是人话（「说明不足 10 字」「空值率超过 30%」），判定用的是常量。
    /// 改了常量忘改文案，页面就会说出一个已经不对的数字，而
    /// `scripts/check-thresholds.sh` 只比对 core ↔ web 的**常量值**，管不到文案这一层。
    #[test]
    fn prose_quotes_the_constants_it_is_checked_against() {
        let find = |id: &str| {
            ALL.iter()
                .find(|c| c.id == id)
                .unwrap_or_else(|| panic!("登记表里没有 {id}"))
        };

        let desc = find("desc-too-short");
        assert!(
            desc.title.contains(&DESC_MIN.to_string()),
            "desc-too-short 的 title 必须写出 DESC_MIN={DESC_MIN}：{}",
            desc.title
        );

        let empty = find("empty-rate-high");
        let pct = (EMPTY_RATE_HIGH * 100.0).round() as i64;
        assert!(
            empty.title.contains(&format!("{pct}%")),
            "empty-rate-high 的 title 必须写出 {pct}%：{}",
            empty.title
        );
        assert!(
            empty.note.contains(&format!("×{}", EMPTY_SLOPE as i64)),
            "note 里的斜率必须与 EMPTY_SLOPE={EMPTY_SLOPE} 一致：{}",
            empty.note
        );
        assert!(
            empty.note.contains(&format!("上限 {}", EMPTY_CAP as i64)),
            "note 里的上限必须与 EMPTY_CAP={EMPTY_CAP} 一致：{}",
            empty.note
        );
    }

    /// 空值率确实进分数。这条测试是为了让「页面把它印成只标注」这类错误
    /// 再也蒙混不过去：`rule` 说它是 `Slope`，`score()` 也必须真的给它加分。
    #[test]
    fn slope_rule_matches_what_score_actually_adds() {
        use crate::scoring::score;

        let base = Dataset {
            has_preview: 1,
            desc_len: 40,
            ..Default::default()
        };
        let mut full = base.clone();
        full.empty_rate = 1.0; // 全空：应当加满 EMPTY_CAP

        let delta = score(&full) - score(&base);
        assert!(
            (delta - EMPTY_CAP).abs() < 1e-9,
            "空值率 100% 应加满 {EMPTY_CAP} 分，实际加了 {delta}"
        );

        let c = ALL
            .iter()
            .find(|c| c.id == "empty-rate-high")
            .expect("登记表里必须有空值率这一项");
        assert_eq!(c.rule, ScoreRule::Slope, "它按斜率计分，不是只标注");
        assert_eq!(c.weight, 0.0, "它没有固定权重，靠斜率算");
    }

    /// 每条规则的正例与反例：`(规则 id, 数据集, 目录更新时间, 期望是否命中)`。
    ///
    /// 为什么用表而不是散着写测试：只测「该命中时命中」是没测边界——
    /// 阈值往哪边偏、`>=` 写成 `>` 都能过。表有两道用法：
    /// 1. `every_rule_has_a_positive_and_a_negative_case` 数覆盖，缺一面就红；
    /// 2. `rule_case_table_matches_fires_core` 逐行过 `fires_core`，表不能是摆设。
    fn rule_cases() -> Vec<(&'static str, Dataset, Option<&'static str>, bool)> {
        let preview = |declared: usize, sample: usize| Dataset {
            declared_cols: declared,
            sample_cols: sample,
            has_preview: 1,
            sample_rows: 3,
            desc_len: 40,
            ..Default::default()
        };

        vec![
            // schema-count：列数不一样 → 命中；一样 → 不命中
            ("schema-count", preview(5, 6), None, true),
            ("schema-count", preview(5, 5), None, false),
            // schema-field-set：列数相同但字段集合不同，且不是前缀差
            (
                "schema-field-set",
                Dataset {
                    missing_fields: vec!["甲".into()],
                    extra_fields: vec!["乙".into()],
                    ..preview(3, 3)
                },
                None,
                true,
            ),
            ("schema-field-set", preview(3, 3), None, false),
            // schema-naming-only：只差部门前缀 → 命中；完全一致 → 不命中
            (
                "schema-naming-only",
                Dataset {
                    missing_fields: vec!["房间数".into()],
                    extra_fields: vec!["鹿西乡房间数".into()],
                    ..preview(1, 1)
                },
                None,
                true,
            ),
            ("schema-naming-only", preview(1, 1), None, false),
            // all-empty-column：整列全空 ≥1 → 命中；0 → 不命中
            (
                "all-empty-column",
                Dataset {
                    all_empty_cols: 2,
                    ..preview(3, 3)
                },
                None,
                true,
            ),
            (
                "all-empty-column",
                Dataset {
                    all_empty_cols: 0,
                    ..preview(3, 3)
                },
                None,
                false,
            ),
            // empty-rate-high：严格大于 0.3 才命中，0.3 本身不命中
            (
                "empty-rate-high",
                Dataset {
                    empty_rate: 0.3001,
                    ..preview(3, 3)
                },
                None,
                true,
            ),
            (
                "empty-rate-high",
                Dataset {
                    empty_rate: 0.3,
                    ..preview(3, 3)
                },
                None,
                false,
            ),
            // stopped-update：平台自己标停更 → 命中；正常周期 → 不命中
            (
                "stopped-update",
                Dataset {
                    update_cycle: Some(serde_json::json!("-1")),
                    ..preview(3, 3)
                },
                None,
                true,
            ),
            (
                "stopped-update",
                Dataset {
                    update_cycle: Some(serde_json::json!("每月")),
                    ..preview(3, 3)
                },
                None,
                false,
            ),
            // overdue-claim：周期「30」（阈值 45 天）配 2000 年的更新时间 → 必然命中；
            // 周期不在已知词表里（算不了）→ 不命中。基准日固定 2026-11-14，
            // 所以这条用例不会随今天日期漂移。
            (
                "overdue-claim",
                Dataset {
                    update_cycle: Some(serde_json::json!("30")),
                    ..preview(3, 3)
                },
                Some("2000-01-01"),
                true,
            ),
            (
                "overdue-claim",
                Dataset {
                    update_cycle: Some(serde_json::json!("按季")),
                    ..preview(3, 3)
                },
                Some("2000-01-01"),
                false,
            ),
            // desc-too-short：不足 10 字命中，正好 10 字不命中
            (
                "desc-too-short",
                Dataset {
                    desc_len: 9,
                    ..preview(3, 3)
                },
                None,
                true,
            ),
            (
                "desc-too-short",
                Dataset {
                    desc_len: 10,
                    ..preview(3, 3)
                },
                None,
                false,
            ),
            // no-preview：平台标志为 0 **且**实拿 0 行 → 命中；
            // 有样例（或标志为 0 却实拿到了行）→ 不命中（D114）
            (
                "no-preview",
                Dataset {
                    has_preview: 0,
                    sample_cols: 0,
                    sample_rows: 0,
                    ..preview(3, 3)
                },
                None,
                true,
            ),
            ("no-preview", preview(3, 3), None, false),
            (
                "no-preview",
                Dataset {
                    has_preview: 0,
                    ..preview(3, 3)
                },
                None,
                false,
            ),
            // preview-header-only：有样例接口但只回表头 → 命中；有行 → 不命中
            (
                "preview-header-only",
                Dataset {
                    sample_rows: 0,
                    ..preview(3, 3)
                },
                None,
                true,
            ),
            ("preview-header-only", preview(3, 3), None, false),
        ]
    }

    /// 覆盖检查：`ALL` 里每条规则都必须有正例和反例，缺一面就红。
    #[test]
    fn every_rule_has_a_positive_and_a_negative_case() {
        let cases = rule_cases();
        for c in ALL {
            let pos = cases.iter().any(|(id, _, _, want)| *id == c.id && *want);
            let neg = cases.iter().any(|(id, _, _, want)| *id == c.id && !*want);
            assert!(
                pos,
                "{} 没有正例：只验「不误报」会漏掉整条规则从不触发",
                c.id
            );
            assert!(
                neg,
                "{} 没有反例：只验「该报就报」等于没测边界，阈值偏一点也能过",
                c.id
            );
        }
    }

    /// 表本身也要对账：每一行的期望值必须与 `fires_core` 一致。
    #[test]
    fn rule_case_table_matches_fires_core() {
        for (id, d, update_time, want) in rule_cases() {
            let check = ALL
                .iter()
                .find(|c| c.id == id)
                .unwrap_or_else(|| panic!("用例写了不存在的规则 {id}"));
            let facts = match update_time {
                Some(t) => Facts::with_catalog(&d, Some(t), TEST_BASE),
                None => Facts::of(&d),
            };
            let got = fires_core(check.kind, &PureFacts::from_facts(&facts));
            assert_eq!(
                got, want,
                "{id}：期望 {want}，实际 {got}（数据集 declared={} sample={} empty_rate={} desc_len={}）",
                d.declared_cols, d.sample_cols, d.empty_rate, d.desc_len
            );
        }
    }
}
