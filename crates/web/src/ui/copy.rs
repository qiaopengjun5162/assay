//! 视图文案：按页面组织的静态文字。
//!
//! 归 W075 所有：本文件只提供「词从哪来」，把视图里的中文字面量逐页搬进来。
//! 别的任务往这里**只加自己那一页的条目**，不改别人的——文案分页归属，
//! 一处改动只影响一页。
//!
//! 与 `ui/i18n.rs` 的分工：`i18n` 是短词（导航、面包屑、状态），要按键查、会被
//! 多处引用；这里是整句、整段，按页面成组，视图直接引常量，不经查表。
//! 两者都遵守同一条：文案不带前后空格、不放标记。

/// 未知路由页（404）。
///
/// 四处口径：
///
/// - **不落回榜单**。落回榜单等于告诉读者「链接是有效的」，他只会觉得内容不对。
/// - **说清是「地址」的问题**，不是数据没有、也不是站点坏了——这两种误读会让人
///   去翻目录或重试刷新，而不是回去改链接。
/// - **两个出口**：回榜单（继续看数据）和回首页（重读这一页是什么）。只给「回首页」
///   的话，想接着看数据的人还得自己往下滚一遍。
/// - 404 码是装饰，标题才是内容：读屏先听到「这条链接不存在」，不会先念「四零四」。
pub mod notfound {
    /// 装饰性的状态码。
    pub const CODE: &str = "404";

    /// 页面标题。一句话说清发生了什么。
    pub const TITLE: &str = "这条链接不存在";

    /// 标题下的第一句：把原因归到地址上，并给出三种常见来路。
    pub const LEDE: &str = "地址对不上任何一页。可能是链接写错了、复制时截断了，或者这条记录已经不在当前这一批数据里。";

    /// 被访问地址那一行的标签。
    pub const PATH_LABEL: &str = "你访问的地址";

    /// 收尾：站内没有「刷新重试」这一步，别让读者在 404 上反复按刷新。
    pub const NOTE: &str = "站内没有「刷新重试」这一步：同样的地址再加载一次，结果还是这一页。";

    /// 出口一：回数据集目录看数据。全站不叫「榜单」——那是排行榜产品的叫法，
    /// 这一页主张的是对照（`scripts/check-terms.py` 会判）。
    pub const BACK_CATALOG: &str = "回数据集目录";

    /// 出口二：回首页。
    pub const BACK_HOME: &str = "回首页";

    /// 两个出口的 `aria-label` 前缀：出口都是回 `#/`，光听文案不够区分落点。
    pub const ACTION_LABEL: &str = "404 页面出口";
}

/// 规则页：阈值、命中数、命中列表入口。
///
/// 阈值列的说法**带占位符**，数值由视图插（阈值本身在 `constants` 与 core 里，
/// 文案只负责把那个数说成人话）。占位符顺序与 `views::checks::spec` 的实参顺序一致。
pub mod checks {
    /// 表格标题：说清这一页为什么把两个数并排放。
    pub const HEADING: &str = "阈值与命中数：每条规则的界线都写在同一行";

    /// 分母说明的第一段（后面紧跟全量条数）。
    pub const LEAD_TOTAL: &str = "命中数的分母是全量 ";
    /// 第二段：紧跟在总条数之后，拆穿「拿展示条数当分母」这个误读。
    pub const LEAD_SHOWN: &str = " 条，不是目录只展示的前 ";
    /// 第三段：紧跟展示条数之后，并引出阈值出处那一段代码路径。
    pub const LEAD_SOURCE: &str = " 条。阈值取自 ";
    /// 第四段：阈值只允许在一处改，说清为什么。
    pub const LEAD_RULE: &str = " 的登记表，改阈值就是改结论，所以只允许在那里改一次。";

    /// 三态的四种说法。没测是一个带问号的虚线徽标，0 是实心的 0 加「查过」。
    pub const UNMEASURED: &str = "没测";
    pub const CHECKED: &str = "查过";
    /// 新规则还没在页面登记阈值时的占位：留白会被读成「这一条没有阈值」。
    pub const UNREGISTERED: &str = "阈值未登记";

    /// 计分方式的两个词，与 `rule` 字段对应（看 `rule`，不看 `weight`，见 D47）。
    pub const WEIGHT_ANNOTATE: &str = "只标注";
    pub const WEIGHT_SLOPE: &str = "按斜率";

    /// 列表入口的两条文案。必须不同，否则读屏听到的是同一个词。
    pub const LIST_FILTERED: &str = "看命中 →";
    pub const LIST_PLAIN: &str = "看目录 →";

    /// 阈值列：逐条规则一句话。门槛写成比较式，不用「偏高 / 过短」这类形容词——
    /// 形容词没有界线，读者还是不知道该拿什么数去比。
    ///
    /// 带数字的三条是函数不是常量：`format!` 只吃字符串字面量，常量塞不进去。
    /// 数字全部由调用方传（阈值归 `constants` / core，文案只负责措辞）。
    pub const THRESHOLD_SCHEMA_COUNT: &str = "声明列数 ≠ 样例列数";
    pub const THRESHOLD_SCHEMA_FIELD_SET: &str = "列数相同，字段集合不同（部门前缀不算）";
    pub const THRESHOLD_SCHEMA_NAMING_ONLY: &str = "只差部门前缀，逐列同名";
    pub const THRESHOLD_ALL_EMPTY_COLUMN: &str = "至少 1 列整列为空";
    pub const THRESHOLD_STOPPED_UPDATE: &str = "更新周期写成 -1 / 999 / 不更新";
    pub const THRESHOLD_NO_PREVIEW: &str = "平台不给样例，样例行数 = 0";
    pub const THRESHOLD_HEADER_ONLY: &str = "给了表头但数据行 = 0";

    /// 空值率门槛。`pct` 是已带百分号的阈值。
    pub fn threshold_empty_rate(pct: &str) -> String {
        format!("样例空值率 > {pct}")
    }

    /// 逾期门槛：四个实参依次是日更 / 周更 / 月更 / 年更的天数上限。
    /// 阈值挂在周期语义上，不挂返回的原始写法——按日按年同一件事同一门槛。
    pub fn threshold_overdue_claim(daily: i64, weekly: i64, monthly: i64, yearly: i64) -> String {
        format!("滞后天数 > 该周期的上限（日更 {daily} / 周更 {weekly} / 月更 {monthly} / 年更 {yearly} 天）")
    }

    /// 说明过短门槛。`min` 是字数下限。
    pub fn threshold_desc_too_short(min: usize) -> String {
        format!("字段说明 < {min} 字")
    }

    /// 没测时的整句说明：徽标上那两个字离开这句话就只剩猜。
    pub const UNMEASURED_NOTE: &str =
        "本批产物里没有这一条的命中数（分母为 0）：不是「查过、一条都没有」，是「没查」。";

    /// 图例：三态各自是什么意思，只说一次。
    pub const LEGEND: &str = "没测 = 产物缺这一条的命中数，分母为 0；0 = 查过了，一条都没命中；其余是命中数与它在全量里的占比。";

    /// 占比与分母的口径说明：命中数按全量算，链接上的条数只作用于目录展示的那一截。
    pub const SCOPE_NOTE: &str =
        "命中数按全量算，分母写在同一格里；「看命中」进的是目录，筛选只作用于目录里展示的那一截，所以链接上可能比这里少。";

    /// 表格的五个列头。
    pub const TH_DIMENSION: &str = "维度";
    pub const TH_CHECK: &str = "检查项";
    pub const TH_LIMIT: &str = "阈值";
    pub const TH_HIT: &str = "命中";
    pub const TH_WEIGHT: &str = "计分";

    /// 机器可读出口：三片夹着两段 `<code>`。
    pub const MACHINE_READABLE: &str = "机器可读的版本：";
    pub const MACHINE_OR: &str = " 或 data.json 的 ";
    pub const MACHINE_FIELD: &str = " 字段。";
}
