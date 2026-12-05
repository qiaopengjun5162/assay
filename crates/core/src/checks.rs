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
];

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
/// use assay_core::checks::{parse_cycle, CycleKind};
///
/// assert_eq!(parse_cycle("每周"), CycleKind::Weekly);
/// assert_eq!(parse_cycle(" 每周一次 "), CycleKind::Weekly); // 空白与「一次」都剥掉
/// assert_eq!(parse_cycle("不更新"), CycleKind::Stopped);    // 先查整串，不是先剥「更新」
/// assert_eq!(parse_cycle("按季"), CycleKind::Unknown);      // 不认识就是 Unknown，不猜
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
/// use assay_core::checks::is_stopped_cycle;
///
/// assert!(is_stopped_cycle("999"));
/// assert!(is_stopped_cycle("停止更新"));
/// // 不认识不等于停更：把未知当停更，会让「停更 N 条」凭空变大。
/// assert!(!is_stopped_cycle("按季"));
/// assert!(!is_stopped_cycle("不定期")); // 明说没有节奏，但仍在更新
/// ```
#[must_use]
pub fn is_stopped_cycle(raw: &str) -> bool {
    parse_cycle(raw) == CycleKind::Stopped
}

/// 基准日之后超过这么多天算「明显滞后」。只用于页面提示与分桶，不参与评分。
pub const LAG_WARN_DAYS: i64 = 90;
pub const LAG_LONG_DAYS: i64 = 365;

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
/// use assay_core::checks::fingerprint;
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
}

impl<'a> Facts<'a> {
    /// 只有跑批产物、没有目录快照时的构造：逾期类检查一律不命中。
    pub fn of(d: &'a Dataset) -> Self {
        Self {
            d,
            update_time: None,
        }
    }

    pub fn with_catalog(d: &'a Dataset, update_time: Option<&'a str>) -> Self {
        Self { d, update_time }
    }

    pub fn lag_days(&self) -> Option<i64> {
        self.update_time.and_then(crate::aggregate::lag_days)
    }

    /// 声称的周期都过了还没更新。周期不在已知词表里（比如「按季」没有阈值）时
    /// 返回 false：算不了就说算不了，不猜。
    pub fn overdue(&self) -> bool {
        match (
            crate::aggregate::cycle_threshold(&self.d.cycle_str()),
            self.lag_days(),
        ) {
            (Some(limit), Some(lag)) => lag > limit,
            _ => false,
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
        note: "拿不到表头与行，权重 1",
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
    match kind {
        Kind::SchemaCount => f.schema_kind == SchemaKind::ColumnCount,
        Kind::SchemaFieldSet => f.schema_kind == SchemaKind::FieldSet,
        Kind::SchemaNamingOnly => f.schema_kind == SchemaKind::NamingOnly,
        Kind::AllEmptyColumn => f.all_empty_cols > 0,
        Kind::EmptyRateHigh => f.empty_rate_high,
        Kind::StoppedUpdate => f.stopped,
        Kind::OverdueClaim => f.overdue,
        Kind::DescTooShort => f.desc_len < DESC_MIN,
        Kind::NoPreview => !f.has_preview,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Dataset;

    fn ds(declared: usize, sample: usize) -> Dataset {
        Dataset {
            declared_cols: declared,
            sample_cols: sample,
            has_preview: 1,
            desc_len: 40,
            ..Default::default()
        }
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
            Kind::NoPreview => !f.has_preview,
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
        assert!(Facts::with_catalog(&d, Some("2020-01-01")).overdue());
        assert!(!Facts::with_catalog(&d, None).overdue());
    }

    /// 周期不在已知词表里（按季没有阈值）时不算逾期——算不了就明说算不了。
    #[test]
    fn unknown_cycle_is_not_overdue() {
        let mut d = ds(1, 1);
        d.update_cycle = Some(serde_json::json!("按季"));
        assert!(!Facts::with_catalog(&d, Some("2020-01-01")).overdue());
    }

    /// 逾期是「严格大于」：允许 7 天，第 7 天不算逾期，第 8 天才算。
    ///
    /// 用 `>=` 时「正好到期」会被判成逾期，而这一天的数据集在账面上并不欠；
    /// 差一天的错误不会让任何测试挂掉，只会让榜单每天多出几百条误报。
    /// 日期以 `aggregate::NOW_YMD`（2026-11-14，不变量 4）为基准：改基准日时
    /// 这条会红，那是应该的——基准日变了，所有滞后判定都要重新确认。
    #[test]
    fn overdue_boundary_is_strictly_greater_than_limit() {
        let mut d = ds(1, 1);
        d.update_cycle = Some(serde_json::json!("1")); // 允许滞后 7 天
        assert!(
            !Facts::with_catalog(&d, Some("2026-11-07")).overdue(),
            "滞后 7 天正好等于上限，不该算逾期"
        );
        assert!(
            Facts::with_catalog(&d, Some("2026-11-06")).overdue(),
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
            // no-preview：平台不提供样例 → 命中；有样例 → 不命中
            (
                "no-preview",
                Dataset {
                    has_preview: 0,
                    sample_cols: 0,
                    ..preview(3, 3)
                },
                None,
                true,
            ),
            ("no-preview", preview(3, 3), None, false),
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
                Some(t) => Facts::with_catalog(&d, Some(t)),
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
