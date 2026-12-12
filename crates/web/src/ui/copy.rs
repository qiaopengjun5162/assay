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
    /// 这一页主张的是对照（`just check-terms` 会判）。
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

/// 概览图、判定规则页、部门索引与部门页。
///
/// 数字夹在句子中间的地方拆成「前段 / 中段 / 后段」三条常量：视图里那三段之间
/// 夹着 `<b>` 与数字，合成一个 `format!` 会把标记挤掉。带数字的整句仍是函数。
pub mod dashboard {
    /// 更新周期的码值 → 人话。数字码翻完还要把码值留在括号里（`每年（365）`）：
    /// 平台数据里 `365` 与「每年」是两套来源，翻成同一个名字会让图例出现两个「每年」。
    pub fn cycle_with_code(human: &str, code: &str) -> String {
        format!("{human}（{code}）")
    }
    pub const CYCLE_NEVER: &str = "不更新";
    pub const CYCLE_LONG_STOPPED: &str = "长期停更";
    pub const CYCLE_DAILY: &str = "每日";
    pub const CYCLE_WEEKLY: &str = "每周";
    pub const CYCLE_MONTHLY: &str = "每月";
    pub const CYCLE_YEARLY: &str = "每年";
    /// 环形图第 7 类之后的合并项：屏幕上不出现彩虹。
    pub const CYCLE_OTHER: &str = "其他";

    /// 概览区的抬头。
    pub const REGION_LABEL: &str = "体检结果概览图";
    pub const TITLE: &str = "一眼看懂这批数据";
    pub const LEDE: &str = "下面四张图只读本页数据，不重新抓、不重新算；点部门条可直接筛到该部门。";

    pub const CARD_CYCLE: &str = "更新周期分布";
    pub const CARD_CYCLE_LABEL: &str = "更新周期分布环形图";
    /// 环形图圆心那行数字下面的单位。
    pub const DONUT_UNIT: &str = "个数据集";

    pub const CARD_MISMATCH: &str = "字段与声明对不对得上";
    /// 错位图的分母说明：三段夹着两个数字。
    pub const MISMATCH_DEN_PRE: &str = "分母是全部 ";
    pub const MISMATCH_DEN_MID: &str = " 条，不是榜上前 ";
    pub const MISMATCH_DEN_SUF: &str = " 条";

    pub const CARD_DEPT: &str = "停更最多的部门";
    pub const CARD_DEPT_SUB: &str = "点部门名即可筛到该部门，看它的具体条目";

    pub const CARD_LAG: &str = "更新滞后分布";
    /// 滞后图的分母说明：只统计有日期的那一截，缺日期单列。
    pub const LAG_DEN_PRE: &str = "只统计榜上 ";
    pub const LAG_DEN_SUF: &str = " 条有日期的明细；无日期单列，不当成 0 天";

    /// 判定规则页。
    pub const CHECKS_TITLE: &str = "判定规则：每条结论的出处";
    pub const CHECKS_LEDE_A: &str = "这里列出全部检查项、阈值、命中数和它在排序里的权重。";
    pub const CHECKS_LEDE_B: &str = "目录里任何一条，都能在这张表里找到它命中了哪些检查项。";
    pub const BACK_CATALOG: &str = "← 回目录";

    /// 边界声明块：这一页先说自己不声称什么，再看上面的表。
    pub const BOUNDARY_LABEL: &str = "边界声明";
    pub const BOUNDARY_TITLE: &str = "这份报告不声称什么";
    pub const BOUNDARY_LEDE_A: &str = "尺子的边界和尺子本身一样重要。下面四条是我们刻意不做的事——";
    pub const BOUNDARY_LEDE_B: &str = "看目录时请连这几条一起看，别把体检结论当成担保。";

    /// 部门索引。
    pub const DEPTS_TITLE: &str = "全部部门";
    pub const DEPTS_LEDE_PRE: &str = "共 ";
    pub const DEPTS_LEDE_MID: &str = " 个部门，按停更数据集数量排序。";
    pub const DEPTS_LEDE_SUF: &str =
        "点部门看它的全量体检数字——这里统计覆盖全部数据集，不只是榜上前 500 名。";
    /// 部门索引卡：两个数字的单位。数字本身由视图填，单位留在文案里。
    pub const DEPT_CARD_DATASETS: &str = "条数据集";
    pub const DEPT_CARD_PROBLEMS: &str = "条有问题";
    /// 空部门在索引里那一格的说明。空部门不建卡片，卡片上的三个 0 会被读成「都合格」。
    pub const DEPT_CARD_EMPTY: &str = "无条目";

    /// 两处分页条的 `aria-label`：一个在部门索引，一个在部门页的条目列表。
    pub const PAGER_DEPTS: &str = "部门分页";

    /// 部门卡上的三个数。`{}` 依次是数据集数、停更数、字段对不上数。
    pub fn dept_card_meta(n: u64, stopped: u64, mismatch: u64) -> String {
        format!("{n} 个数据集 · 停更 {stopped} · 字段对不上 {mismatch}")
    }
}

/// 部门页（`#/dept/<部门名>`）：抬头、分布概览、最差的几条、口径声明。
///
/// 这一页的文案有一个额外的负担：它替读者挑了几条，就得当场把「挑法」和
/// 「不做排名」讲清楚。口径段的五条不是装饰，`SCOPE_ITEMS` 由测试钉住条数——
/// 少一条（尤其「不排名」那条）页面就变成了一份没说法的挑选。
pub mod dept {
    pub const BACK_CATALOG: &str = "← 回目录";

    /// 部门名对不上时。
    pub const MISSING: &str = "找不到这个部门";
    pub const MISSING_HINT: &str = "部门名要和数据集登记的一致。回目录用下拉框选，链接一定对。";

    /// 抬头：三条夹着部门数与全量占比，末尾接体检时间。
    pub const HEAD_PRE: &str = "该部门共 ";
    pub const HEAD_MID: &str = " 个数据集，占全量 ";
    pub const HEAD_SUF: &str = " · 体检于 ";

    /// 四格 KPI 标签。
    pub fn kpi_stopped(share: &str) -> String {
        format!("标了停更（占部门内 {share}）")
    }
    pub fn kpi_mismatch(share: &str) -> String {
        format!("声明列数与实际不符（占 {share}）")
    }
    pub const KPI_EMPTY_AVG: &str = "样例级平均空值率";
    pub const KPI_NO_PREVIEW: &str = "本部门没有样例";
    pub fn kpi_rank(total_depts: &str) -> String {
        format!("停更数量（共 {total_depts} 个部门）")
    }

    /// 口径说明：全量与榜上的那一截分开说，省得被读成「藏数据」。
    pub const SCOPE_PRE: &str = "这些是全量统计（";
    pub const SCOPE_MID: &str = " 个数据集都查过）。下面只列";
    pub const SCOPE_TOP: &str = "榜上前 500 名";
    pub const SCOPE_HOLD: &str = "里属于这个部门的 ";
    pub const SCOPE_TAIL: &str = " 条；";
    /// 被前 500 截掉的那些条：`{}` 是条数。
    pub fn scope_hidden(hidden: u64) -> String {
        format!(
            "另外 {hidden} 条未列入——目录只发布前 500 条，未列入不代表没问题，只代表事实标记没排进前 500。"
        )
    }
    pub const SCOPE_ORDER: &str = " 标记相同时按部门名定先后。";

    /// 分布概览。
    pub const SPREAD_LABEL: &str = "问题构成";
    pub const SPREAD_TITLE: &str = "分布概览";
    /// 导语把两个分母一次说清：空值率只数有样例的，周期数全部。
    pub fn spread_lede(shown: usize, measured: usize) -> String {
        format!(
            "榜上这 {shown} 条里，有样例的 {measured} 条：空值率只统计这 {measured} 条，更新周期看全部 {shown} 条。"
        )
    }
    pub const BAND_TITLE: &str = "样例空值率的分档";
    pub const CYCLE_TITLE: &str = "更新周期构成";
    /// 一条样例都没有：说没拿到，不画一排 0。
    pub const NO_SAMPLE: &str = "没拿到这个部门的样例：平台只给了表头，空值率分不出来。";

    /// 空值率六档。前两档必须分开：没测不是 0%。
    pub const BAND_NO_SAMPLE: &str = "没拿到样例";
    pub const BAND_ZERO: &str = "空值 0%";
    pub const BAND_UNDER_GATE: &str = "0–30%";
    pub const BAND_MID: &str = "30–60%";
    pub const BAND_HIGH: &str = "60–90%";
    pub const BAND_OVER: &str = "90% 以上";

    /// 最差的几条。`{}` 是上限条数。
    pub const WORST_TITLE: &str = "最差的几条";
    pub fn worst_note(n: usize) -> String {
        format!("按问题分从高到低取前 {n} 条；点标题进详情，看它是哪一条、为什么。")
    }
    /// 榜上这几条一条样例都没有：挑不出来，就直说。
    pub const WORST_NONE: &str = "这几条都没有样例，挑不出「最差」——没测不等于没问题。";

    /// 口径声明。位置在完整列表之前：先讲读法，再放条目。
    pub const SCOPE_LABEL: &str = "这一页的口径";
    pub const SCOPE_TITLE: &str = "这一页怎么读";
    pub const SCOPE_ITEMS: [(&str, &str); 5] = [
        (
            "不排名",
            "只把问题分最高的几条提到前面——第 1 条不比第 2 条「更差一个名次」，同分时按目录顺序。",
        ),
        (
            "问题分只用于排序",
            "它由几条事实标记加权而来，不是分数；换一批数据或换一版权重，两边的分都不能直接比。",
        ),
        (
            "分布只数榜上这几条",
            "全量的统计在抬头四格里，分母是这个部门的全部数据集，两者不是一回事，别拿一个去说另一个。",
        ),
        (
            "没样例就是没测",
            "平台只给表头时，空值率与「最差的几条」都留空，不补 0。",
        ),
        (
            "准确性不评价",
            "没有权威源可比，评了就是编。",
        ),
    ];

    /// 这个部门在榜上一条都没有。
    pub const EMPTY_TITLE: &str = "这个部门的目录条目";
    pub const EMPTY_PRE: &str = "该部门的 ";
    pub const EMPTY_MID: &str = " 个数据集都不在前 500 名内，所以这里没有可列的条目。";
    pub const EMPTY_SUF: &str = "这不等于它们没问题：目录只发布前 500 条。";

    /// 完整列表的标题、分页名与「只看这个部门」的入口。
    pub const LIST_TITLE: &str = "榜上前 500 名里的这个部门";
    pub const PAGER_DEPT_LIST: &str = "部门目录分页";
    pub const LIST_FILTER_PRE: &str = "在目录里只看这 ";
    pub const LIST_FILTER_SUF: &str = " 条";

    /// 页脚说明：空值率的分母是拿到样例的那部分。
    pub const EMPTY_AVG_NOTE: &str =
        "平均空值率只统计拿到样例的数据集（每份 5 行左右），拿不到样例的记作「无样例」，不是 0。";

    #[cfg(test)]
    mod tests {
        use super::*;

        /// 口径段必须留着「不排名」：它被删掉，这一页就成了一份没说法的挑选，
        /// 而页面上没有任何别的地方会说这句话。
        #[test]
        fn scope_items_keep_the_no_rank_line() {
            assert_eq!(SCOPE_ITEMS.len(), 5);
            assert!(
                SCOPE_ITEMS.iter().any(|(t, _)| *t == "不排名"),
                "口径段少了「不排名」"
            );
        }

        /// 六档文案两两不同：重复的档位在图上看起来像同一档被画了两次。
        #[test]
        fn band_labels_are_distinct() {
            let all = [
                BAND_NO_SAMPLE,
                BAND_ZERO,
                BAND_UNDER_GATE,
                BAND_MID,
                BAND_HIGH,
                BAND_OVER,
            ];
            let unique: std::collections::BTreeSet<&str> = all.into_iter().collect();
            assert_eq!(unique.len(), all.len(), "档位文案有重复");
        }

        /// 导语两个分母都写出来，且不相同也不塌成一个数。
        #[test]
        fn spread_lede_names_both_denominators() {
            let s = spread_lede(43, 41);
            assert!(s.contains("43") && s.contains("41"), "{s}");
        }
    }
}

/// 详情页：AI 解读与证据区块。
///
/// 解读的免责声明与「没有解读」的兜底**必须在任何解读出现时都在场**——读者最
/// 容易把模型生成的一段话当成结论，标注缺席一次，那一页就被读成结论了。
pub mod detail {
    /// 固定标注：模型生成，要用报告里的数字，对不上重写。
    pub const AI_DISCLAIMER: &str =
        "这段文字由模型生成，只允许使用报告里的数字；对不上就重写，仍不合格不展示。";

    /// 解读缺失时的兜底：区块不能因为没解读就整个消失，读者会读成「这一条没问题」。
    pub const AI_NONE: &str = "本条没有解读";

    /// 区块标题固定写「AI 解读」，不随状态变化。
    pub const AI_TITLE: &str = "AI 解读";

    /// 详情页其余各段：结论、六维、证据、证明、复核按钮。
    /// 「这一段的直链」那两句与 `detail_schema` 共用一份，不再各拼一遍。
    pub const NOT_FOUND: &str = "找不到这个数据集";
    pub const NOT_FOUND_HINT: &str = "链接可能来自另一份 data.json。";

    // 结论词在 `ui::verdict`（W040）：三种判断各一句，措辞与 `verdict.css`
    // 的三态一一对应，视图这里不再自己写一份。

    /// 结论后面的理由，逐条一句。`{}` 是数字。
    pub fn reason_cols(declared: usize, sample: usize) -> String {
        format!("声明 {declared} 列、实际 {sample} 列")
    }
    pub fn reason_all_empty(n: u64) -> String {
        format!("{n} 列整列全空")
    }
    pub const REASON_NO_BASIS: &str = "平台既没给字段清单，也没给样例行——没有可下结论的东西";

    /// 六维名与各自的读数。准确性一维恒为「不评价」——没有权威源可比（不变量 6）。
    pub const DIM_NORMATIVE: &str = "规范性";
    pub const DIM_COMPLETE: &str = "完整性";
    pub const DIM_CONSISTENT: &str = "一致性";
    pub const DIM_TIMELY: &str = "时效性";
    pub const DIM_REACHABLE: &str = "可访问性";
    pub const DIM_ACCURATE: &str = "准确性";
    pub const DIM_DESC_OK: &str = "有说明";
    pub const DIM_DESC_SHORT: &str = "说明过短";
    pub fn dim_desc_len(n: usize) -> String {
        format!("字段说明 {n} 字")
    }
    pub fn dim_non_empty(rows: usize, cols: usize) -> String {
        format!("非空比例 · 样例 {rows} 行 × {cols} 列")
    }
    pub fn dim_col_pair(declared: usize, sample: usize) -> String {
        format!("声明 {declared} 列 / 样例 {sample} 列")
    }
    pub const DIM_NOT_GRADED: &str = "不评价";
    pub const DIM_NO_AUTHORITY: &str = "没有权威源可比对";

    /// 抬头下的信息条。
    pub const DEPT_LINK_TITLE: &str = "回目录，只看这个部门";
    pub const CHIP_SCORE: &str = "事实标记 ";
    pub const CHIP_SCORE_TITLE: &str = "事实标记只用于把事实排先后，不是评分，也不代表数据真假";
    pub const CHIP_UPDATED_PRE: &str = "最近更新 ";
    pub const CHIP_OVERDUE: &str = "超过声明更新周期";
    pub const CHIP_PROVEN: &str = "已生成证明";
    pub const CHIP_REPORT: &str = "有书面报告";
    pub const CHIP_REPORT_OPEN: &str = "新标签看报告（.md）";
    pub const CHIP_REPORT_DL: &str = "下载报告（.md 纯文本）";
    pub fn seal_unknown(other: &str) -> String {
        format!("封条算法版本 {other}，页面只实现了 v1：请用 `assay verify-evidence` 复核")
    }

    /// 六维段与各段的标题。
    pub const DIMS_TITLE: &str = "GB/T 36344 六维体检（准确性不评价）";
    pub fn dim_title(std: &str) -> String {
        format!("GB/T 36344 对应条款：{std}")
    }
    pub const MISMATCH_PREFIX_ONLY: &str =
        "列数相同但只是加了部门前缀的，不算字段缺失，已在分类里单列。";

    /// 抬头里的体检时间：这一页的证据来自哪一批。
    ///
    /// 印批次日而不是「今天」：证据、哈希、结论都跟着那一批走，读者复核时要比的
    /// 也是那一批。写成本页面打开的时间，隔一天打开同一页就会声称另一天做的体检。
    pub const CHIP_CHECKED_PRE: &str = "体检时间 ";
    pub const CHIP_CHECKED_TITLE: &str = "这批证据抓取的日期；滞后天数也相对这一天";

    /// 维度卡上的证据入口。五个有依据的维度各带一条，准确性没有权威源可比。
    pub const DIM_EVIDENCE: &str = "核对依据 →";
    pub fn dim_evidence(label: &str) -> String {
        format!("到「{label}」核对这一项的凭据")
    }

    /// 原始响应段。两份 JSON 是哈希算过的原始字节，本页最底层的东西。
    pub const RAW_TITLE: &str = "原始响应（JSON）";
    pub const RAW_HINT: &str =
        "下面是本条数据集抓到的两个原始响应文件，逐字节落盘，上一节的哈希算的就是这两份字节。";
    pub const RAW_NOTE: &str = "文件名来自证据清单，点开就是原文件本身；页面不替你转述它。";
    pub const RAW_NONE: &str =
        "这一条没有落盘的原始响应：抓取时平台没给响应体，或这条数据集不在本批证据覆盖内。";
    pub const RAW_SIZE: &str = "字节";

    /// 证明段里的定理跳转列表：每条定理落在一列上，点开是证明页的那一行。
    pub const PROOF_THEOREMS_TITLE: &str = "这条的定理";
    pub const PROOF_THEOREMS_HINT: &str = "每条定理断言某一列的空值条数，由 Lean 4 内核穷举。";
    pub const PROOF_THEOREMS_LOADING: &str = "正在取证明原文…";
    pub const PROOF_THEOREMS_FAILED: &str =
        "证明原文没取到，定理列表这一屏是空的；上面的入口仍然可用。";

    /// 解读状态的两句。
    pub const EXPLAIN_CHECKED: &str = "数字已核对";
    pub const EXPLAIN_FAILED: &str = "未通过核对";

    /// 证据段。
    pub const EVIDENCE_TITLE: &str = "证据包";
    pub const EVIDENCE_HINT: &str = "接口原始响应逐字节落盘，全程确定性抓取，不经过任何模型。";
    pub const VERIFY_TITLE: &str = "自己验一遍";
    pub const VERIFY_BODY: &str = "不用装我们的东西。先在本页点按钮，浏览器会把两个原始文件取回来，在本地重算哈希并跟上表里的 SHA-256 逐字符比对；也可以把原始文件下到同一个目录，跑下面这条命令，输出必须与上面那一环的哈希相同。对不上，就是这份证据被动过。";
    pub const VERIFY_CMD_LABEL: &str = "复核命令";
    pub const VERIFY_SHASUM: &str = "Linux 把 shasum -a 256 换成 sha256sum 即可，输出格式一致。命令里已是完整网址，复制到任意电脑的终端都能跑。";

    /// 证明段。
    pub const PROOF_TITLE: &str = "证明";
    pub fn proof_body(rows: usize, cols: usize) -> String {
        format!(
            "这份报告的数值结论已由 Lean 4 内核复核：样例 {rows} 行 × {cols} 列，{cols} 条定理。"
        )
    }
    pub const PROOF_SHA_PRE: &str = "快照 SHA-256 ";
    pub const PROOF_LINK: &str = "查看证明详情 →";

    /// 没有定理的那几条：这一段仍然在，但换成人话讲清为什么，不摆 PASS。
    /// 覆盖面由调用方给：它随跑批变，写死一个数就是下一条要分叉的口径。
    pub fn no_proof_hint(done: usize) -> String {
        format!(
            "这条没进证明覆盖榜（本批能证的 {done} 条）：要么排在覆盖范围之外，要么平台只给了表头、没有数据行——没有可证的命题，不是漏做。"
        )
    }

    /// 页内复核按钮的四态。
    pub const VERIFY_IDLE: &str = "只读本页静态文件，不发任何写请求。";
    pub const VERIFY_RUNNING: &str = "取原始字节中…";
    /// 失败面板里的重试。幂等：不发写请求，可以一直点。
    pub const VERIFY_RETRY: &str = "重试重算";
    pub const ERR_NO_HASH: &str = "拿不到当前地址";
    pub const LINK_COPIED: &str = "已复制，可直接粘贴";
    pub const LINK_COPY: &str = "复制本条链接";
    pub fn copy_failed(e: &str) -> String {
        format!("复制失败：{e}")
    }
    pub const CMD_COPY: &str = "复制命令";
    pub const CMD_COPIED: &str = "已复制，粘到终端回车即可";
    pub fn cmd_copy_failed(e: &str) -> String {
        format!("复制失败：{e}；请手动选中上面的命令")
    }
    pub const CMD_HINT: &str = "复制到任意电脑的终端即可运行。";

    /// 滞后与停更的短语。
    pub const LAG_UNGRADED: &str = "—（没有样例行，不评）";
    /// 更新时间晚于基准日：差多少天写出来，别印成负数。
    pub fn lag_future(n: i64) -> String {
        format!("更新时间晚于本批基准日（差 {n} 天），滞后天数算不出来")
    }
    pub const LAG_MISSING: &str = "距上次更新：—（没有可用更新时间）";
    pub fn stopped_with_lag(phrase: &str) -> String {
        format!("平台标了停更，{phrase}")
    }
    pub const STOPPED_NO_LAG: &str = "平台标了停更（没有可用更新时间，说不出停了多久）";

    /// 预览一栏的三个词与三句注。
    pub const PREVIEW_HEADER_ONLY: &str = "仅表头";
    pub const PREVIEW_OK: &str = "可预览";
    pub const PREVIEW_NONE: &str = "无样例";
    pub const PREVIEW_HEADER_ONLY_NOTE: &str = "平台给了预览接口，但里面没有数据行";
    pub const PREVIEW_OK_NOTE: &str = "表头与样例可直接读取";
    pub const PREVIEW_NONE_NOTE: &str = "平台没有提供样例接口";

    /// 声明来源的四档。最后一档是「页面不认识这个值」，别据此判对照成立。
    pub const SRC_EXTERNAL: &str = "声明来源：外部目录 CSV";
    pub const SRC_EXTERNAL_NOTE: &str =
        "对照成立：声明来自平台导出的字段清单，实际来自样例表头，两者不同源。";
    pub const SRC_DETAIL_API: &str = "声明来源：详情接口";
    pub const SRC_DETAIL_API_NOTE: &str =
        "对照成立：声明来自详情接口的字段定义，实际来自样例表头。";
    pub const SRC_SAME: &str = "声明来源：样例表头（同源）";
    pub const SRC_SAME_NOTE: &str = "对照是重言式：声明与实际取自同一份表头，「字段一致」不代表字段真的对——这三条 schema 规则的 0 命中不算结论。";
    pub fn src_unknown(other: &str) -> String {
        format!("声明来源：{other}（页面不认识这个值）")
    }
    pub const SRC_UNKNOWN_NOTE: &str =
        "产物出现了页面没定义的来源取值，别据此判断对照是否成立；先对齐取值。";

    /// 证明索引页。
    pub const PROOFS_TITLE: &str = "机器证明索引";
    pub const PROOFS_LEDE_PRE: &str = "榜上有 ";
    pub const PROOFS_LEDE_MID: &str = " 条数据集的数值结论由 Lean 4 内核复核过。";
    pub const PROOFS_LEDE_NEXT: &str = "点开任意一条，进详情后点「查看证明详情」看定理与快照哈希。";
    pub const PROOFS_NOTE: &str = "这里只列能证的条目。其余数据集要么排在证明覆盖之外，要么平台只给了表头、没有数据行——没有可证的命题，不是漏做。";
    pub const PROOFS_PAGER: &str = "证明索引分页";
}

/// 证明与数据互跳：回跳链接、定理跳转列表。
pub mod proof_links {
    /// 没有可证命题时的既定说明。不能留白：整段不渲染会被读成「这一节漏了」，
    /// 而真实原因是平台没给够数据行。所以三件事要说全：没有、为什么、不是漏做。
    pub const NO_PROOF: &str = "这一条没有可证命题：平台没给出足够的数据行，或证明只覆盖数据集目录的一部分。没有可证的命题不是漏做。";

    /// 回跳链接的 `title`：说清落点，别让人以为回了页首。
    pub const BACK_TITLE: &str = "回到这条数据集的详情页，看它对应的是哪一行";
    /// 回跳链接的文字。箭头在字前：先认出「往回走」，再读去哪。
    pub const BACK_TEXT: &str = "↩ 数据";

    /// 定理列表的 `aria-label`。
    pub const JUMPS_LABEL: &str = "这条数据的定理";

    /// 一条定理的白话：第几列、断言空值恰好几条。`col` 是列序号，`count` 是条数。
    pub fn theorem_note(col: usize, count: u64) -> String {
        format!("第 {col} 列 · 断言空值恰好 {count} 条")
    }
}

/// 证明页 `#/proof/<id>`：三种落空、复核明细与 Lean 原文块。
///
/// 这一页最像证据，所以措辞只许直说：取不到就说取不到，不退回一段示意。
pub mod proof {
    /// 落空一：链接里的编号不在本批数据里。
    pub const MISSING_TITLE: &str = "找不到这份证明";
    pub const MISSING_HINT: &str =
        "链接里的编号不属于这份展板数据。可能是批次换了，或者链接抄漏了字符。";
    pub const BACK_CATALOG: &str = "← 回目录";

    /// 落空二：这条数据没有证明。覆盖条数由调用方给，不写死一个「前 100」——
    /// 覆盖面随跑批变，写死就是下一条要分叉的口径。
    pub const NO_PROOF_TITLE: &str = "这条没有证明";
    pub fn no_proof_hint(done: usize) -> String {
        format!(
            "证明覆盖榜上能证的 {done} 条：这条要么排在覆盖范围之外，要么平台只给了表头、没有数据行——没有可证的命题，不是漏做。"
        )
    }
    pub const SEE_VERDICT: &str = "看这条的体检结论";

    /// 通过卡片：说清是谁复核的、复核到什么程度。
    pub const PASS_STAMP: &str = "PASS";
    pub const PASS_TITLE: &str = "Lean 4 内核已复核";
    pub const PASS_HINT: &str = "报告的每个计数都由定理证明器独立校验：改一个数字，内核立即报错。";

    /// 相关材料：回详情、报告的两个出口。
    pub const XREF_LABEL: &str = "相关材料";
    pub const BACK_DETAIL: &str = "← 返回详情";
    pub const REPORT_OPEN: &str = "新标签看报告（.md）";
    pub const REPORT_DOWNLOAD: &str = "下载报告（.md 纯文本）";

    /// 复核明细表。
    pub const DETAIL_TITLE: &str = "内核复核明细";
    pub const K_INDEX: &str = "目录序号";
    pub const K_ROWS: &str = "样例规模";
    pub const K_THEOREMS: &str = "定理数量";
    pub const K_SHA: &str = "快照 SHA-256";
    pub const K_SOURCE: &str = "数据来源";
    pub const K_COMMAND: &str = "校验命令";
    pub const DOWNLOAD_LEAN: &str = "下载 TopProofs.lean（整份）";

    /// 明细里的三个值。
    pub fn ordinal(n: usize) -> String {
        format!("第 {n} 条")
    }
    pub fn sample_size(rows: usize, cols: usize) -> String {
        format!("{rows} 行 × {cols} 列")
    }
    pub fn theorem_count(n: usize) -> String {
        format!("{n} 条")
    }

    /// Lean 原文块的标题。
    pub const BLOCK_TITLE: &str = "这一步证的是什么";

    /// 落空三：文件取不到。`{}` 是原始错误，原文照登。
    pub const FETCH_FAIL_PRE: &str = "没能取到站点根目录的 ";
    pub const FETCH_FAIL_MID: &str = "：";
    pub const FETCH_FAIL_TAIL: &str =
        " —— 这份文件是证明的原文，页面不替你复述它。可以用上面的按钮下载整份，";
    pub const FETCH_FAIL_RUN: &str = "或在本机跑 ";
    pub const FETCH_FAIL_RECHECK: &str = " 自己复核。";
    /// 取文件时的状态行。
    pub const LOADING: &str = "正在取 TopProofs.lean…";

    /// 文件里没有这一段：生成侧缺口，不是页面省略。
    pub const NO_SECTION_PRE: &str = "整份文件里没有这一段：第 ";
    pub const NO_SECTION_MID: &str = " 条的定理没被生成。";
    pub const NO_SECTION_TAIL: &str =
        "这是生成侧的缺口，不是页面省略——别把「这里没有」读成「证明不成立」。";

    /// 定理条数与元数据列数不一致：`got` 是文件里的条数，`want` 是元数据说的列数。
    /// 两者不一致说明文件与 data.json 不是同一次生成，所以要以文件为准并提 issue。
    pub fn drift(got: usize, want: usize) -> String {
        format!(
            "注意：文件的这段里有 {got} 条定理，元数据写的是 {want} 列。两者不一致说明文件与 data.json 不是同一次生成，请以文件为准并提 issue。"
        )
    }

    /// 原文块前的说明：逐字复制、行号可核对、定理名可点。
    pub const RAW_PRE: &str = "以下是这份数据集在 ";
    pub const RAW_MID: &str = " 里的原文，未做任何改写。";
    pub const RAW_LINE_PRE: &str = "行号是文件里的真实行号（";
    pub const RAW_LINE_MID: &str = " 能对得上）；定理名可以点，得到一条指向这条定理的固定链接。";
    pub const RAW_LABEL: &str = "TopProofs.lean 原文";

    /// 中间省略的行数：样例行与定理在文件里隔得很远，不说明会让人以为行号坏了。
    pub fn gap_lines(n: usize) -> String {
        format!("⋯ 中间省略了 {n} 行（其余数据集的 rows 定义）")
    }

    /// 原文块后的读法：1 是空值，定理说的就是第 N 列有几条，内核穷举。
    pub const READ_PRE: &str =
        "每一行是一条真实样例记录，1 表示空值；定理断言「第 N 列恰好有 K 条空值」，";
    pub const READ_MID: &str = "由 ";
    pub const READ_TAIL: &str = " 交给内核穷举。";

    /// 取文件失败的三句原始错误，原文照登，别改写成「加载失败」。
    pub fn fetch_failed(e: &str) -> String {
        format!("请求没发出去（网络或跨域限制）：{e}")
    }
    pub fn http_status(code: u16) -> String {
        format!("服务器返回 HTTP {code}")
    }
    pub fn body_unreadable(e: &str) -> String {
        format!("拿到了内容但没能当文本读：{e}")
    }
}

/// 详情页：声明字段与实际列逐列对照。
///
/// 这一块最容易把「对不上」读成「字段消失」或「全对」两句话，所以每一条说明
/// 都只守一个误读：缺/多各自的意思、只按列名比、清单空不等于全对。
pub mod detail_schema {
    /// 两侧的单字标记。单字是为了让九十几行的表还能扫得动。
    pub const MARK_MISSING: &str = "缺";
    pub const MARK_EXTRA: &str = "多";
    /// 单字离开图例就没有含义，悬停与读屏用这一对整句。
    pub const LABEL_MISSING: &str = "声明里有、样例里没有";
    pub const LABEL_EXTRA: &str = "样例里有、声明里没有";

    pub const CONFLICT_NOTE: &str =
        "产物的列数与字段清单对不上：下面按清单逐列列出，缺 / 多的个数以清单为准，总数只作参考。";
    pub const NAME_ONLY_NOTE: &str =
        "对上只按列名相等来数，不含类型与含义；名字一样不代表这两列装的是同一种东西。";
    pub const NO_BASIS_NOTE: &str = "平台没给字段清单，这一条没有声明可对照——不是全对，是没得比。";
    pub const SAME_NOTE: &str = "两边逐列同名，没有缺也没有多。";
    /// 清单空着但两边列数不等：逐列清单没记全，这时「一列都不差」是假象。
    pub const COUNTS_ONLY_NOTE: &str =
        "清单里一列对不上的都没记，可上行的两个列数并不相等——逐列清单没记全，只能看计数。";
    pub const LEGEND: &str = "缺 = 声明里有、样例表头里没有；多 = 样例表头里有、声明里没有。";

    /// 计数行：五个数一个都不许省，只报「缺」不报「多」会被读成另一侧是 0。
    /// `matched` 由调用方决定带不带「约」（冲突时这个数是减出来的，不是数出来的）。
    pub fn counts_line(
        declared: &str,
        sample: &str,
        matched: &str,
        missing: &str,
        extra: &str,
    ) -> String {
        format!(
            "声明 {declared} 列 · 样例 {sample} 列 · 对上 {matched} · 缺 {missing} · 多 {extra}"
        )
    }

    /// 冲突时同名数前的「约」。
    pub fn about(n: &str) -> String {
        format!("约 {n}")
    }

    /// 段落标题旁的直链按钮。
    pub fn section_link_label(title: &str) -> String {
        format!("{title}这一段的直链")
    }
    pub const SECTION_LINK_TITLE: &str = "这一段的直链：复制地址栏就能把它单独发给别人";

    /// 没有声明列、却有样例列：那些列仍是他要面对的实际列，不能吞掉。
    pub fn sample_only_head(sample: &str) -> String {
        format!("样例表头给了 {sample} 列，全是声明里没有的：")
    }
    pub const NOTHING_AT_ALL: &str = "样例也没给表头，两样都没有。";

    /// 表标题：两侧各多少列、缺多少、多多少，一个都不省。
    pub fn caption(declared: &str, sample: &str, missing: &str, extra: &str) -> String {
        format!("逐列对照：{declared} 列声明 / {sample} 列样例，缺 {missing} 列、多 {extra} 列")
    }
    /// 长表的折叠开关：`n` 是行数。
    pub fn expand(n: &str) -> String {
        format!("展开逐列对照（{n} 行）")
    }

    /// 表头。
    pub const TH_NAME: &str = "列名";
    pub const TH_MARK: &str = "标记";
}

/// 数据集目录首页 `#/`：首屏导语、曝光条、KPI、引导、写法、筛选与命中提示。
///
/// 这一页的句子大多由纯函数拼（`hero_claim` / `coverage` / `onboarding`），单测锁的是
/// 拼出来的整句：片段搬进这里、拼法留在视图，锁句子的测试一行都不用改。
pub mod board {
    /// 句间与句末标点：拼句时统一从这里取，免得一半全角一半半角。
    pub const JOIN: &str = "，";
    pub const STOP: &str = "。";
    /// 数量单位。数字在视图里，单位在文案里——两边分开才拼得出千分位。
    pub const UNIT_FIELDS: &str = " 个字段";
    pub const UNIT_COLS: &str = " 列";

    /// 曝光条（首屏那条最离谱的）。
    pub const EXHIBIT_TAG: &str = "最离谱的一条";
    pub const EXHIBIT_DECLARED: &str = "页面上写着";
    pub const EXHIBIT_ARROW: &str = "→";
    pub const EXHIBIT_ACTUAL: &str = "实际给到";
    pub const EXHIBIT_EMPTY_COLS_PRE: &str = "其中 ";
    pub const EXHIBIT_EMPTY_COLS_SUF: &str = " 列整列是空的";
    pub const EXHIBIT_CTA: &str = "点这里，现场验一条 →";
    pub const EXHIBIT_MORE: &str = "或先看完整分析";

    /// 首屏抬头与主张。
    pub const KICKER_SITE: &str = "数验 Assay · ";
    pub const KICKER_MID: &str = " 个数据集（";
    pub const KICKER_SUF: &str = " 个拿到样例）· 体检于 ";
    pub const H1: &str = "面向 AI 的高质量数据集测评工具";
    pub const LEDE: &str =
        "不评好坏，只回答「它说的和它给的是不是一回事」——每条你自己能验，不用信我。";

    /// 首屏导语的三片：说清差异、说清全空列、说清时效。缺一条就不提一条。
    /// 三片带数字的导语走函数：`format!` 只吃字面量，常量塞不进去。
    pub fn hero_claimed(declared: usize, sample: usize) -> String {
        format!("页面上写着 {declared} 个字段，实际给你 {sample} 列")
    }
    pub fn hero_empty_cols(n: usize) -> String {
        format!("其中 {n} 列整列是空的")
    }
    pub const HERO_STOPPED: &str = "平台标了停更";
    pub fn hero_lag(lag: i64) -> String {
        format!("距上次更新 {lag} 天")
    }
    pub const HERO_NONE: &str = "这里给出的是一次数据集测评。";

    /// 八个 KPI 标签。缺值的两个各带一句 `hint` 说清为什么印「—」。
    pub const KPI_AUDITED: &str = "纳入体检的数据集";
    /// 分母与中位滞后那格同一句话：能判多少条就说多少条，别只给个数。
    /// 老产物没有分母时退回原句，不拿别的数字顶。
    pub fn kpi_overdue(n: &str, sample: Option<&str>) -> String {
        match sample {
            Some(s) => format!("超过 90 天未更新（{n} 个，样本 {s} 条）"),
            None => format!("超过 90 天未更新（{n} 个）"),
        }
    }
    pub const KPI_EMPTY_HIGH: &str = "样例空值率 > 30%";
    pub const KPI_ALL_EMPTY: &str = "存在整列为空";
    pub const KPI_MISMATCH: &str = "声明列数与实际不符";
    pub const KPI_NO_SCHEMA: &str = "没有字段清单，无法对照";
    pub const KPI_STOPPED: &str = "标注停更";
    pub const KPI_EMPTY_AVG: &str = "样例级平均空值率";
    pub const KPI_NO_PREVIEW: &str = "本批没有样例";
    pub const KPI_LAG_MEDIAN: &str = "更新滞后中位数（天）";
    pub const KPI_NO_LAG: &str = "没有可用的更新时间";

    /// 覆盖率那句话。分母固定是「榜上现在显示几条」，零覆盖不许说「全部」——
    /// 那是零分母也算成立的说法。`shown` 是分母，`evidence` / `proof` / `explain` 是分子。
    pub fn coverage_none(shown: usize) -> String {
        format!("榜上 {shown} 条都没有证据包——点开验不了哈希")
    }
    pub fn coverage_all(shown: usize) -> String {
        format!("榜上 {shown} 条全部有证据包（点开就能自己重算哈希）")
    }
    pub fn coverage_some(shown: usize, evidence: usize) -> String {
        format!("榜上 {shown} 条里 {evidence} 条带证据包（点开就能自己重算哈希）")
    }
    /// 有证据缺失时才追加的那句原因：平台只给表头，没有可证的命题。
    pub const COVERAGE_TAIL: &str = " · 没证据的那几条是平台只给了表头、没有数据行，没有可证的命题";
    pub fn coverage(proof: usize, explain: usize, tail: &str) -> String {
        format!(" · 其中 {proof} 条有机器证明 · AI 解读 {explain} 条{tail}")
    }

    /// 跑批历史：单点与多点各一句，标题共用。
    pub const HISTORY_TITLE: &str = "指标在变好还是变坏";
    pub fn history_first(date: &str, over90: &str, mismatch: &str, all_empty: &str) -> String {
        format!(
            "本周（{date}）已记下第一条：滞后 > 90 天 {over90} 个、字段对不上 {mismatch} 个、整列全空 {all_empty} 个。周度巡检每周自动追加一条，攒够两条这里就会长出趋势线——每一条都是真实跑批，不会补点凑数。"
        )
    }
    pub fn history_multi(first: &str, last: &str, n: usize) -> String {
        format!(
            "每次跑批记一条，只记原始计数——事实标记随权重变，计数进不了这条线。{first} → {last}，共 {n} 次跑批。"
        )
    }

    /// 新用户引导：这两句的边界最容易写歪（网页能载入 data.json，但不能上传）。
    pub const ONBOARD_TITLE: &str = "第一次来？先分清两件事";
    /// 两句话必须连着读：第二句承认顶栏的「载入 data.json」，同时说清载入只换结果、
    /// 不换证据。少第二句就是误导，拆成两个视图元素也容易被谁"顺手"删掉一句。
    pub const ONBOARD_WHAT: &str =
        "这一页是一次真实体检的冻结快照，看的是「这套方法能查出什么」。你也可以载入自己用工具导出的 data.json 看目录，但那是看结果——本站的证据包不跟着换。";
    pub const ONBOARD_HOW: &str =
        "要查自己的数据：下载命令行工具在本地跑，从原始数据算出结果、验证据链，产物只在你自己的目录。";
    pub const ONBOARD_GUIDE: &str = "使用指南：怎么查自己的数据 →";
    pub const ONBOARD_DOT: &str = " · ";
    pub const ONBOARD_DOWNLOAD: &str = "下载校验器";

    /// 把 HOW 里「下载工具在本地跑」落到能直接照抄的命令上：阶段一刚接的 `--csv`。
    /// 只给一行可执行的命令 + 一句衔接，不新开一个上传口（顶栏已有载入按钮）。
    /// 依旧不说「上传」——网页只读本地导出的文件（见同文件的引导测试）。
    pub const ONBOARD_CSV_LEAD: &str = "用自己的 CSV 跑同一套检查，命令是：";
    pub const ONBOARD_CSV_CMD: &str = "assay check --csv your.csv";
    pub const ONBOARD_CSV_TAIL: &str =
        "跑完接一句 assay export，再用顶栏「载入我的 data.json」看你这批结果。";

    /// 三步走。序号与动词分开：序号是排版，动词是内容。
    pub const STEP_1_N: &str = "① 看目录";
    pub const STEP_1: &str = "按事实标记排序，左边带红条的是停更或字段对不上的。";
    pub const STEP_2_N: &str = "② 点开一条";
    pub const STEP_2: &str = "六维体检、具体哪几列对不上、AI 解读，都在同一页。";
    pub const STEP_3_N: &str = "③ 自己验";
    pub const STEP_3: &str = "点按钮当场重算 SHA-256；也可以把命令复制到自己终端跑。";

    /// 部门墙：按停更数取前 12，说明里讲清平均空值率的来路。
    pub const DEPTS_TITLE: &str = "问题最多的部门";
    pub const DEPTS_HINT: &str = "按「停更数据集数量」排序，取前 12 个部门。点进去看这个部门的体检结论。平均空值率来自样例（每份 5 行左右），只作参考。";
    /// 部门卡上的四个数。最后一位是平均空值率，缺样例时由调用方给 `NO_SAMPLE`。
    pub fn dept_card(n: &str, stopped: &str, mismatch: &str, empty_avg: &str) -> String {
        format!("{n} 个数据集 · 停更 {stopped} · 字段对不上 {mismatch} · 平均空值率 {empty_avg}")
    }
    pub const NO_SAMPLE: &str = "无样例";

    /// 筛选行。排序那四个字（组名 + 三格标签）在 `copy::segmented`：W033 接线后
    /// `<select>` 没了，同一句话只能有一个家。
    pub const FILTERS_LABEL: &str = "筛选与排序";
    /// 抽屉标题（窄屏）。比 `FILTERS_LABEL` 短：抽屉顶上就这一行，而且按钮文案与它
    /// 同词，读者按下「筛选」、升起的标题也是「筛选」，对得上。
    pub const FILTERS_DRAWER_TITLE: &str = "筛选";
    pub const SEARCH_PLACEHOLDER: &str = "搜索名称、部门或说明，空格分词…";
    pub const SEARCH_LABEL: &str = "搜索数据集名称、部门或说明";

    /// 分面。部门那组要额外说一句「勾上就是只看这个部门」，问题类型那组不用。
    pub const FACET_DEPT_HINT: &str = "勾上就是只看这个部门；同组多个部门取或";
    pub const FACET_DEPT: &str = "部门";
    pub const FACET_PROBLEM: &str = "问题类型";
    pub const FACET_SAME_DIM: &str = "同组取或";
    pub const FACET_ACROSS_DIM: &str = "同组取或，与部门取且";

    /// 命中提示：数字与部门明细分片，最后一句「清除筛选」。
    pub const HIT_PRE: &str = "筛出 ";
    pub const HIT_MID: &str = " 条（目录共 ";
    pub const HIT_SUF: &str = " 条）";
    pub fn hit_keyword(q: &str) -> String {
        format!(" · 关键词「{q}」")
    }
    /// 单个部门的全量 vs 榜上：全量是部门卡里的数，榜上是目录发布的那一截。
    pub fn hit_dept_hidden(dept: &str, total: u64, hidden: u64, listed: usize) -> String {
        format!(" · 「{dept}」全量 {total} 个，其余 {hidden} 个不在前 {listed} 名内")
    }
    pub fn hit_depts_picked(n: usize) -> String {
        format!(" · 已选 {n} 个部门")
    }
    pub fn hit_problems(joined: &str) -> String {
        format!(" · 问题类型：{joined}")
    }
    pub fn hit_problems_join(list: &[&str]) -> String {
        list.join(" / ")
    }
    pub const CLEAR_FILTERS: &str = "清除筛选";

    /// 目录表的分页标签与表名。
    pub const BOARD_PAGER: &str = "目录分页";
    pub const TABLE_LABEL: &str = "数据集目录表";

    /// 导出当前筛选（W038）。文案里说清「是筛出来的这些」：读者最怕的正是
    /// 点一下导出，拿到的是整批，然后在材料里引用了一条自己没看过的。
    pub const EXPORT_LABEL: &str = "带走当前筛选";
    pub const EXPORT_CSV: &str = "存成 CSV";
    pub const EXPORT_JSON: &str = "存成 JSON";
    /// 两个按钮的说明（悬停/读屏）。分工是「表格软件打开」与「整行全字段」。
    pub const EXPORT_CSV_HINT: &str = "含逗号、引号的字段会按表格规则转义，Excel 直接打开";
    pub const EXPORT_JSON_HINT: &str = "同一批行的完整字段，含嵌套的证据与解读";
    pub fn export_hint(n: usize) -> String {
        format!("只存筛出来的这 {n} 条，在你自己的浏览器里生成，不上传")
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// 「超 90 天」那格也要给分母：13,974 个是多大的盘子里的 13,974。
        /// 没有分母（老产物）时原句不变，不拿别的数字顶。
        #[test]
        fn overdue_label_carries_the_denominator() {
            assert_eq!(
                kpi_overdue("13,974", Some("24,261")),
                "超过 90 天未更新（13,974 个，样本 24,261 条）"
            );
            assert_eq!(kpi_overdue("13,974", None), "超过 90 天未更新（13,974 个）");
        }
    }
}

/// 结论卡：只下「符合声明 / 不符合声明 / 没测到」三种判断。
///
/// 措辞一旦带回「质量差 / 基本可用」这类评价，口径就从「只核对声明」滑回「评价准确性」。
pub mod verdict {
    pub const CONFORMS: &str = "符合声明";
    pub const DEVIATES: &str = "不符合声明";
    /// 没有可测的东西：既不给字段清单也不给样例行。不是「基本可用」，更不是通过。
    pub const NOT_MEASURED: &str = "没测到";
    /// 范围声明：事实标记是排序用的，不是分数。
    pub const SCOPE_NOTE: &str = "事实标记只用于排序，不是评分。准确性不在评价范围内。";
    /// 证据入口：结论必须带一条能当场复核的链接，不能只给一句话。
    pub const EVIDENCE_ACTION: &str = "↓ 跳到证据，当场重算";

    /// 存证轨的徽标：这一段的每个数字都落过盘、算过哈希、能逐字节复核。
    ///
    /// 与 [`crate::ui::copy::live::BADGE`]（「实时·未存证」）是一对，同一页上两条轨
    /// 必须各带各的：只印实时那枚，读者会把整页都当成「现场算的」，于是不再去点
    /// 证据；只印存证那枚，实时面板的结论会被当成凭据引。
    pub const STORED_BADGE: &str = "已存证·可复核";

    /// 「可复核」凭什么：凭据是什么、怎么验。
    ///
    /// 写成正文而不是徽标上的悬停小字——悬停在小屏上根本看不到，而这一句是读者
    /// 决定「能不能拿这句话去引」的唯一依据。
    pub const STORED_NOTE: &str = "这一段的结论出自已落盘的那一批：原始响应留在证据里并算过 SHA-256，报告里印的是同一份哈希，可以逐字节复核。";
}

/// 零结果空状态的三段：为什么空、空是不是数据没了、接下来做什么。
///
/// 中段带一个 `{}` 占位符，由视图换成目录条数（`format!` 吃字面量，所以用 `replacen`）。
pub mod empty {
    pub const WHY_EMPTY: &str = "这组筛选在目录里没命中任何一条。";
    /// 没有分母的「0」读起来像「没有」，所以条数必须印出来。
    pub const NOT_LOST: &str = "数据没丢：目录里 {} 条还在，只是被这组条件挡在了外面。";
    pub const WAY_OUT: &str = "去掉一两个条件，或者清掉筛选重新看。";
}

/// 顶栏：品牌与四个导航入口。
pub mod topbar {
    /// 品牌汉字。后面的拉丁名 ` Assay` 留在视图里，中拉混排的空格是排版不是文案。
    pub const BRAND: &str = "数验";
    pub const NAV_LABEL: &str = "主导航";

    /// 五个入口。名字与路由一一对应，测试按顺序钉住。
    pub const NAV_CATALOG: &str = "数据集目录";
    pub const NAV_DEPTS: &str = "部门";
    pub const NAV_PROOFS: &str = "证明";
    pub const NAV_CHECKS: &str = "判定规则";
    /// 「对比」两个字就够：它在顶栏里是栏目名，一页的完整标题在页内（「两批并排对比」）。
    pub const NAV_COMPARE: &str = "对比";
}

/// 顶栏之下的口径行：本批规模与产物条数。
///
/// 四个数在下面的 KPI 区与正文里各有一份，这一行只把「这一页是哪一批」提前摆在
/// 抬头。它不是运行状态：静态站没有进程在跑，印一行全大写英文、装一盏呼吸灯，
/// 只会让页面读起来像后台模板。
pub mod status {
    pub const RECORDS: &str = "本批";
    pub const EVIDENCE: &str = "存证";
    pub const PROOF: &str = "证明";
    pub const BATCH: &str = "批次";
}

/// 页脚：批次时间、两条口径、复现命令与出口。
///
/// 这一块把站点的可信度押在「你能自己验」上，所以时间必须说清是数据那批的、
/// 命令必须真能跑；两条口径不在这里抄，从 `shell::boundary_notice()` 取。
pub mod footer {
    /// 页脚连接各项用的间隔符。
    pub const DOT: &str = " · ";
    /// 页脚挑的那两条口径，按 `boundary_notice()` 的标题逐字匹配。
    pub const SCOPE_HEAD_1: &str = "不评价准确性";
    pub const SCOPE_HEAD_2: &str = "样例级";
    pub const SCOPE_LABEL: &str = "本站的口径";
    /// 标题与说明之间的破折号。
    pub const SCOPE_DASH: &str = " —— ";

    pub const GENERATED_PRE: &str = "体检于 ";
    pub const GENERATED_TITLE: &str =
        "取自 data.json 的 generatedAt：这是数据那批的时间，不是你打开页面的时间";
    pub const COUNT_MID: &str = " · 共 ";
    pub const COUNT_SUF: &str = " 个数据集，展示前 ";
    pub const COUNT_TAIL: &str = " 个 · ";

    /// 数据来源。`{}` 由调用方填，缺字段时说「未标注」而不猜一个平台。
    pub fn source(s: &str) -> String {
        format!("数据来源 {s}")
    }
    pub const SOURCE_MISSING: &str = "数据来源未标注（产物里没有 source 字段）";

    /// 复现命令的固定前缀与原文。
    pub const VERIFY_PRE: &str = "自己验一遍（在产物目录下执行，点一下即全选）：";
    pub const VERIFY_CMD: &str =
        "assay verify-bundle --root web && assay verify-evidence web/data.json web/evidence";
    pub const VERIFY_TITLE: &str = "复制后到仓库根目录或解压好的发布包里执行";

    /// 页脚的五个出口。
    pub const LINK_CHECKS: &str = "判定规则（10 条检查项）";
    pub const LINK_SOURCE: &str = "源码";
    pub const LINK_DOWNLOAD: &str = "下载校验器（离线复核）";
    pub const LINK_DECISIONS: &str = "方法与决策记录";
    pub const LINK_ISSUE: &str = "发现算错了？开 issue";

    /// 尾注：纯静态、不埋点，重算用的是读者自己的 CPU。
    pub const NOTE: &str = "这是一个纯静态页面：没有账号、没有埋点、不向服务器发任何写请求。";
    pub const NOTE_CPU: &str = "「在浏览器里重算」用的是你自己这台机器上的 CPU。";

    /// 本地偏好：说明由 `state::prefs::privacy_note()` 数出来（存了几个字段，
    /// 抄成常量就会和 schema 分叉），这里只放按钮与它的结果。
    pub const PREF_CLEAR: &str = "清除本机偏好";
    pub const PREF_CLEAR_TITLE: &str = "清掉存在本机的配色与行密度，刷新后回到默认";
    pub const PREF_CLEARED: &str = "已清除，刷新后回到默认。";
    /// 清除失败（无痕窗口、配额满、存储被挡）时的说法：当次不生效，但页面没坏。
    pub const PREF_CLEAR_FAILED: &str = "这台浏览器没让清，刷新后可能仍是旧值。";
}

/// 样例表：缺失说明、整列标记、计数行与范围声明。
///
/// 这一块的「空」有很多种（没给样例、没给列头、只给列头），四种要分开说，
/// 合成一句「没有数据」就把「平台没给」说成了「数据为空」。
pub mod preview_table {
    pub const ABSENT: &str = "平台没有给样例：本次连表头都没有，没有可看的内容。";
    pub const NO_HEADER: &str = "样例没有列头：第一行是空的，下面按列位置编号。";
    pub const HEADER_ONLY: &str = "平台只给了列头，没有数据行：这一列没有任何数据可看。";
    /// 空单元格的可见占位。与别处的缺值占位同一个字符，全站只有一种「没有」的写法。
    pub const EMPTY_CELL_LABEL: &str = "空单元格";
    pub const EMPTY_COLUMN: &str = "整列为空";
    /// 整列标记的 `title`：把「整列」说清楚，免得读成「这一格空」。
    pub const EMPTY_COLUMN_TITLE: &str = "这一列所有样例行都是空";
    pub const UNNAMED_COLUMN_TITLE: &str = "平台没有给这一列的列名";

    /// 列头缺名时的后缀。`index` 从 0 起，印出去要 +1。
    pub const UNNAMED_COLUMN: &str = "（未命名）";
    pub fn unnamed_header(index: usize) -> String {
        format!("第 {index} 列{UNNAMED_COLUMN}")
    }

    /// 范围声明：这是样本、不是全量，以及占位符是什么。
    pub const SCOPE: &str = "样例是样本，不是全量；空单元格用 — 占位。";
    /// 横向滚动区的无障碍名称。
    pub const SCROLL_LABEL: &str = "样例表，可左右滚动";

    /// 表头上方的计数：列数、上屏行数、总行数。三样都印，缺一样都会被读成「没截」。
    pub fn count_without_rows(columns: usize) -> String {
        format!("{columns} 列 · 没有数据行")
    }
    pub fn count(columns: usize, shown: usize, total: usize) -> String {
        format!("{columns} 列 · 显示 {shown} 行（样例共 {total} 行）")
    }
    /// 被截掉的行数说明。
    pub fn hidden_note(hidden: usize, shown: usize) -> String {
        format!("其余 {hidden} 行未显示，样例只保留前 {shown} 行")
    }
}

/// 证据时间线：五个环节名、时间标记、复制按钮与计数。
///
/// 这条线唯一会撒谎的地方是时间：越界的原文不纠、不按当前时刻重算，只标「可疑」
/// 并把顺序降级成管道顺序。文案要把这条口径说在前面。
pub mod timeline {
    pub const SCOPE: &str = "由上到下是这一条证据的实际顺序：先抓原始响应，再按字节算哈希，最后取前几行样例。时间取自产物里记下的抓取时间；平台自己的更新日期单列一环，因为那是它自称的，不是我们记的。";
    pub const TIME_SOURCE: &str = "时间来自产物里的 fetchedAt（抓取时间），不按当前时刻重算。";

    pub const SUSPECT_TAG: &str = "时间可疑";
    /// 「可疑」= 原文越界，且没有替它纠正。
    pub const SUSPECT_TITLE: &str =
        "平台给的时分秒或日期越界，按原文显示，没有替它纠正，也没排进时间顺序";
    /// 时间字段是空串时的可见占位。
    pub const TIME_MISSING: &str = "没有记录时间";
    /// 可疑那一组的组名：组内按管道顺序，不按时间。
    pub const SUSPECT_GROUP: &str = "时间可疑（按管道顺序）";

    /// 平台自称更新日期那一环的注脚。
    pub const PLATFORM_NOTE: &str = "平台字段 updateTime，平台自称的更新日期，不是我们的抓取时间";

    pub const LIST_LABEL: &str = "证据时间线，按发生顺序排列";

    /// 复制按钮的三个状态与固定无障碍名（按钮文字会变，读屏念的名字不变）。
    pub const COPY_IDLE: &str = "复制哈希";
    pub const COPY_LABEL: &str = "复制 SHA-256 到剪贴板";

    /// 平台没给样例行。
    pub const NO_ROWS: &str = "平台没给数据行";

    /// 五个环节名，顺序即管道顺序。
    pub const STAGE_UPDATED: &str = "平台自称最近更新";
    pub const STAGE_DETAIL: &str = "抓取原始响应（detail.json）";
    pub const STAGE_PREVIEW: &str = "抓取预览响应（preview.json）";
    pub const STAGE_SEALED: &str = "对原始字节算 SHA-256";
    pub const STAGE_SAMPLED: &str = "取前几行样例";

    /// 文件环的字节数与链接文字。
    pub fn bytes(n: &str) -> String {
        format!("{n} 字节")
    }
    pub const OPEN_DETAIL: &str = "打开 detail.json";
    pub const OPEN_PREVIEW: &str = "打开 preview.json";
    pub const OPEN_RAW: &str = "看被哈希的原字节";
    /// 取样环：行数后面必须点明是样例级，别被读成全量（不变量 7）。
    pub fn sample_rows(n: &str) -> String {
        format!("{n} 行（样例级，不是全量）")
    }

    /// 一环的无障碍名：环号 + 环节 + 时间（可疑时带上标记）+ 事实。
    pub fn node_label(index: usize, stage: &str, when: &str, fact: &str) -> String {
        format!("第 {index} 环，{stage}，{when}，{fact}")
    }
    /// 可疑时间在无障碍名里的写法。
    pub fn suspect_when(shown: &str) -> String {
        format!("{shown}（{SUSPECT_TAG}）")
    }
    /// 链接的 `aria-label`：说清它是第几环的原字节。
    pub fn jump_label(label: &str, index: usize) -> String {
        format!("{label}，第 {index} 环的原始证据")
    }
    /// 计数行：全部有时间 / 有几环可疑。
    pub fn count_clean(total: usize) -> String {
        format!("{total} 环，全部有可用时间")
    }
    pub fn count_suspect(total: usize, suspect: usize) -> String {
        format!("{total} 环，其中 {suspect} 环时间可疑")
    }
}

/// 操作回执（toast）。
pub mod toast {
    /// 读屏前缀：卡片是一个 live region，播报时先说成/败，别让人只听到「已复制」。
    pub const OK: &str = "完成";
    pub const FAIL: &str = "失败";
    pub const REGION_LABEL: &str = "操作回执";
    pub const CLOSE: &str = "关闭";
}

/// 复制按钮（`ui/copy_button.rs`）的三种结果。
///
/// 三句话必须互不重复：按钮文字是这三种状态唯一的可见差别，重了两句，
/// 读者就只能靠颜色猜刚才那一下成没成。
pub mod copy_button {
    /// 闲时（含写入途中）。文案说的是「按下去做什么」，不是「正在做什么」——
    /// 写剪贴板通常几十毫秒，为它插一句「复制中」只会闪一下。
    pub const IDLE: &str = "复制";

    /// 写进去了。
    pub const COPIED: &str = "已复制";

    /// 没写成：文本已经被选中，现在就差读者自己按一下复制。
    pub const MANUAL: &str = "手动选中";

    /// 成功回执。
    pub const COPIED_TOAST: &str = "已复制到剪贴板";

    /// 失败回执的前半句。后半句是原因，由 [`failed`] 拼。
    pub const FAIL_LEAD: &str = "复制没成功";

    /// 失败之后能当场照做的那一步。选中已经替读者做了，只剩按键。
    pub const SELECTED_NOTE: &str = "文本已选中，按 ⌘C 也能复制";

    /// 一条失败回执：原因 + 下一步。原因来自 `platform::clipboard::CopyError`，
    /// 两句话不塌成一句「复制失败」——「换环境」与「再点一次」是两种动作。
    pub fn failed(reason: impl std::fmt::Display) -> String {
        format!("{FAIL_LEAD}：{reason}。{SELECTED_NOTE}")
    }
}

/// 骨架屏的两句加载文案。
pub mod skeleton {
    pub const LOADING_SAY: &str = "正在加载数据集目录…";
    pub const LOADING_DETAIL: &str = "正在加载这一条数据…";
}

/// 分段排序控件（手机窄屏上替代下拉）。
pub mod segmented {
    pub const GROUP_LABEL: &str = "排序方式";
    pub const SCORE: &str = "按事实标记";
    pub const EMPTY: &str = "按空值率";
    pub const LAG: &str = "按停更时长";
}

/// 数据表与分页条：列头、空页说明、页码条。
pub mod table {
    pub const COL_NO: &str = "序号";
    pub const COL_NAME: &str = "数据集";
    /// 样本量：样例给了几行。空值率的分母就是它，两列挨着放才读得通
    /// （「5 行里空了 0.7 行」比光看一个 13.4% 具体）。
    pub const COL_SAMPLE: &str = "样本量";
    pub const COL_EMPTY: &str = "空值率";
    pub const COL_LAG: &str = "停更天数";
    pub const COL_TAGS: &str = "标记";

    /// 空页时表体里那一行：没有行不代表数据没问题，先把退路给出来。
    pub const EMPTY_PAGE: &str =
        "这一页没有行。没有行不代表数据没问题——先回到第 1 页或放宽筛选，再下结论。";
    pub const SCROLL_LABEL: &str = "数据表，可左右滚动";

    /// 缺值的格子：`aria-label` 说清是「这一格没有值」，不是 0。
    pub const CELL_GAP_LABEL: &str = "这一格没有值";

    /// 页码条：跳页、上一页 / 下一页、计数行。
    pub const JUMP_PRE: &str = "跳至";
    pub const JUMP_LABEL: &str = "跳至指定页";
    pub const JUMP_SUF: &str = "页";
    pub fn page_button_label(p: usize) -> String {
        format!("第 {p} 页")
    }
    pub const PREV_LABEL: &str = "上一页";
    pub const PREV: &str = "← 上一页";
    pub const NEXT_LABEL: &str = "下一页";
    pub const NEXT: &str = "下一页 →";

    /// 计数行：共几条、现在第几到第几、第几页。三样都印，缺一样就不知道翻到哪了。
    pub fn pager_count(total: &str, start: &str, end: &str, cur: usize, pages: usize) -> String {
        format!("共 {total} 条 · 第 {start}-{end} 条 · 第 {cur} / {pages} 页")
    }
}

/// 模态对话框。
///
/// 说明文字写的是**操作办法**而不是「这是一个对话框」：读者已经看见框了，
/// 需要知道的是怎么出去、出去之后焦点在哪。
pub mod modal {
    /// 关闭按钮的 `aria-label`。图标本身只是两根斜线，读屏念不出意思。
    pub const CLOSE: &str = "关闭";
    /// 示例入口。
    pub const DEMO_TRIGGER: &str = "打开对话框";
    pub const DEMO_TITLE: &str = "对话框：焦点圈在框里";
    pub const DEMO_LEAD: &str =
        "按 Tab 走到最后一个控件会绕回第一个，Shift+Tab 反着绕，焦点出不去这块。";
    pub const DEMO_TEXT: &str =
        "按 Esc、点右上角的叉，或者点框外的灰底都能关掉。关掉之后焦点回到刚才那个按钮——不用重新找位置。";
    pub const DEMO_SECOND: &str = "留在这里";
    pub const DEMO_DISMISS: &str = "知道了";
}

/// 筛选抽屉（W066）：窄屏下把筛选条收进底部抽屉。
///
/// 文案只说「筛选」，不叫「筛选面板」——标题与触发按钮是同一个词，读者按下什么、
/// 打开什么才会对得上。
pub mod drawer {
    /// 关闭按钮的 `aria-label`。叉只是一根图形，读屏念不出意思。
    pub const CLOSE: &str = "关闭筛选";
    /// 抽屉顶部的说明：把手怎么用、还有哪些出口。拖拽是唯一没有视觉线索的操作，
    /// 不写一句的话，读者只知道往下滑页面。
    pub const HINT: &str = "往下拖把手或按 Esc 收起。";
    /// 底部按钮：一次选完的直接出口，比再去找 X 省一程。
    pub const DONE: &str = "看结果";
    /// 触发按钮上「已选 N 项」的读法。收起之后角标只剩数字，读屏与眼睛都需要一个单位。
    pub fn active(title: &str, n: usize) -> String {
        format!("{title}（已选 {n} 项）")
    }
}

/// 实时核验（详情页结论段里）：当场向上游取这一条，重跑判定链，与存证对账。
///
/// 三条口径，写文案时别破：
///
/// 1. **实时结果不存证**。没有落盘、没有哈希、没法复核，所以「实时·未存证」这个
///    徽标必须跟着每一句实时结论一起出现；少印一次，读者就会拿它当凭据引。
/// 2. **判不了的项要印成「实时未判定」**，不许印成「未命中」：读者会把「没查」
///    读成「查过、没问题」，而那两项（逾期、停更）的输入只在整批目录里。
/// 3. **对账四态分开说**。表格变了（该重新存证）与判定分叉了（该修代码）是两件事，
///    混成一句，读者会把「我们算错了」当成「平台更新了」。
pub mod live {
    use assay_judge::util::Ymd;

    /// 徽标：这一段是现场算的，不在存证里。
    pub const BADGE: &str = "实时·未存证";

    /// 按钮：空闲。
    pub const BTN_IDLE: &str = "实时核验";
    /// 按钮：正在取数。
    pub const BTN_RUNNING: &str = "正在取数…";

    /// 这一块怎么用。
    pub const HINT: &str = "点一下就向数据源当场取这一条，重跑同一套判定与表格指纹，再与这一页的存证逐项对账。实时结果不存证，不能当凭据。";

    /// 与存证轨的对照：读者看到「实时·未存证」时，要当场知道哪一段才是能复核的。
    ///
    /// 不写这一句，「未存证」只是个否定词，读者不知道那该信哪一段；写上之后两条轨
    /// 的分工才是一句话能说清的事。
    pub const TRACK_NOTE: &str =
        "上面那段结论已存证、可复核；这里现场算的不入存证，再取一次就可能变。";

    /// 还没点过。
    pub const IDLE: &str = "还没有取过。";
    /// 取数中。
    pub const RUNNING: &str = "正在向数据源取详情与样例…";

    /// 这一批没标可实时对接的源：不猜，实时核验不可用。
    pub const NO_SOURCE: &str = "这一批没有标注可实时对接的数据源，实时核验不可用。";

    /// 这次是向哪个地址取的。
    ///
    /// 地址栏的 `?proxy=` 能换掉代理地址，所以地址必须印出来：一条带 `?proxy=` 的
    /// 链接能让读者看到另一台服务器算出来的「实时」，不印地址这件事就无从发现。
    ///
    /// 空地址那句里的位置必须写清：`?proxy=` 由 `state::url::hash_query_string` 读，
    /// 它取的是 **hash 里** `?` 之后那截。写成 `?proxy=…#/detail/x` 读不到，
    /// 读者照着写会得到一个「实时不可用」的页面，而且没有任何报错（实测踩过）。
    pub fn proxy_note(base: &str) -> String {
        if base.is_empty() {
            "还没有配置实时代理地址（构建期环境变量 ASSAY_PROXY_BASE，或在地址栏 # 之后加 ?proxy=https://…，例如 #/detail/abc?proxy=https://x）。没有它浏览器取不到上游数据——这是跨域限制，不是上游挂了。".to_string()
        } else {
            format!("实时取数经由代理 {base}。")
        }
    }

    /// 实时问题分。
    pub const SCORE: &str = "实时问题分";
    /// 实时命中的检查项。
    pub const FIRED_TITLE: &str = "实时命中的检查项";
    /// 一条都没命中。
    pub const FIRED_NONE: &str = "一条都没命中。";
    /// 实时判不了的项。
    pub const UNDECIDABLE_TITLE: &str = "实时未判定（缺输入，不是未命中）";
    /// 一条都判不了：平台详情给了判定所需的全部输入。
    pub const UNDECIDABLE_NONE: &str = "没有判不了的项：平台详情给了判定所需的全部输入。";

    /// 一条判不了的项：标题 + 原因。
    ///
    /// 原因必须印：只印「未判定」，读者不知道该补的是词表、阈值还是平台数据。`reason`
    /// 由 `checks::NoVerdict::reason_zh` 给，前端不自己写第二张「原因 → 文案」的表。
    #[must_use]
    pub fn undecidable_line(title: &str, reason: Option<&'static str>) -> String {
        match reason {
            Some(r) => format!("{title}（{r}）"),
            None => title.to_string(),
        }
    }

    /// 两个基准日，以及它们为什么不同。
    ///
    /// 逾期是「基准日 − 更新时间」算出来的。实时用读者点这一下的当天，存证用这一批的
    /// 基准日；不印出来，读者无从判断一条「未逾期」按哪一天算，也无从理解为什么对账
    /// 不比 `lagDays` 与 `overdue`。
    #[must_use]
    pub fn base_note(base: Ymd, captured_at: &str) -> String {
        let (y, m, d) = base;
        let stored = if captured_at.trim().is_empty() {
            "这一批没记批次日".to_string()
        } else {
            captured_at.trim().to_string()
        };
        format!(
            "逾期按基准日算：实时用你点这一下的当天（{y:04}-{m:02}-{d:02}），存证用这一批的基准日（{stored}）。两侧基准日不同，所以对账不比 lagDays 与 overdue。"
        )
    }

    /// 平台详情给的时效输入。
    ///
    /// 没给就如实印「平台未给」：空白会被读成渲染坏了，而「我们没读」与「平台没给」是
    /// 两件事——hzdata 的详情里只有抓取痕迹，拿抓取时间冒充更新时间会把「从未更新」
    /// 判成「刚更新过」。
    #[must_use]
    pub fn timing_note(update_cycle: Option<&str>, update_time: Option<&str>) -> String {
        let show = |v: Option<&str>| match v.map(str::trim).filter(|s| !s.is_empty()) {
            Some(s) => s.to_string(),
            None => "平台未给".to_string(),
        };
        format!(
            "平台详情给的更新周期：{}；最后更新时间：{}。",
            show(update_cycle),
            show(update_time)
        )
    }
    /// 实时表格指纹。
    pub const FP_LIVE: &str = "实时表格指纹";
    /// 存证表格指纹。
    pub const FP_STORED: &str = "存证表格指纹";
    /// 实时样例表。
    pub const TABLE_TITLE: &str = "实时样例表";
    /// 样例级的口径声明（不变量 7）。
    pub const TABLE_SCOPE: &str = "样例级：只有平台样例接口给的这几行，不代表全量。";

    /// 指纹与判定逐项相同。
    pub const SAME: &str = "实时与存证一致：表格指纹相同，判定字段逐项相同。";
    /// 存证里没有对照物。
    pub const NO_BASELINE: &str =
        "存证里没有这一条的表格指纹，实时结论没有对照物——下面只是实时侧自己算的。";
    /// 上游真的更新了样例表。
    pub const CHANGED: &str = "上游更新了样例表：实时指纹与存证指纹不同。这一条该重新存证。";
    /// 表格没变，判定有出入。
    ///
    /// 两种来由，读者要能分清：① 两侧判定链不是同一版（该修代码）；② 平台的目录与详情
    /// 对同一项说法不一（先看清单里有没有 `updateCycle` / `stopped`）。只说「我们自己的
    /// 分叉」，读者看到周期不一致时会去查判定链，而该查的是平台。
    pub const DRIFT: &str =
        "表格没变，判定却有出入。两种来由：两侧判定链不是同一版（该修代码），或平台的目录与详情对同一项说法不一（先看下面有没有 updateCycle / stopped）。";

    /// 一处分叉的一行。字段名用产物里的 camelCase，读者拿它去查 `data.json`。
    pub fn drift_line(field: &str, live: &str, stored: &str) -> String {
        format!("{field}：实时 {live}，存证 {stored}")
    }
}
