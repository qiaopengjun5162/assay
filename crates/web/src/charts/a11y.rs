//! 图的等价表格：每张图都配一份逐行同值的真表格。
//!
//! 归 W060 所有。SVG 对读屏基本等于一张图——`<circle>`、`<rect>`、`<path>` 什么也不念，
//! 补一句 `aria-label` 也只是把「这里有个图」说出来。可访问性的正解是**另给一份能读的数据**：
//! 表头带 `scope`，每行都是原始读数，键盘能 Tab 到、读屏能一格一格念。
//!
//! 四条口径写死在这里，因为它们是这份降级唯一会骗人的四个地方：
//!
//! 1. **表从输入数据建，不从几何建**。表不读 SVG 坐标：图渲染坏了（SVG 没出来、
//!    浏览器把它当装饰跳过），表仍然是同一批数。反过来从几何反推表的话，图坏表就一起没了。
//! 2. **筛选、排序、截断与图同源**。行序与截断不在这里另写一遍，一律调用图自己的纯函数
//!    （[`bar_rows`] / [`scatter`] / [`waterfall::build`] / [`line::figure`] / [`Matrix`]）。
//!    两处各写一套「取前 N 个」，表就会比图多出几个读者在图上看不到的条目。
//! 3. **caption 必带图名与行数**。读屏进入一张表先念 caption；「共 12 行」让读者立刻知道
//!    自己会听到多少，而不是滑到一半才发现表很长。
//! 4. **缺失印破折号，不补 0**。图上缺的就是缺的，表里也一样（[`NO_DATA`]）；
//!    补 0 会把「没测到」写成「是 0」。
//!
//! 关联方向是**图指向表**：图挂 `role="img"`，`aria-describedby` 指向表的 `id`，
//! `aria-labelledby` 指向共用的 caption；表自己带 `tabindex="0"` 留在 Tab 序里
//! （视觉隐藏，但不从键盘上拿走）。两边的属性都由 [`Table::figure_attrs`] /
//! [`Table::table_attrs`] 给出，视图不再各拼一份字符串。
//!
//! 表格与图共处一个 [`FIGURE_CLASS`] 容器：表是图的兄弟节点而不是 SVG 的子节点——
//! 塞进 `<svg>` 里的 `<table>` 不参与文档流，也拿不到焦点。

use std::borrow::Cow;

use crate::format::num::{fmt_num, NO_DATA};

use super::bars::{self, bar_rows};
use super::heatmap::{cell_text, Matrix};
use super::histogram::{bin_label, Distribution};
use super::line::{self, Sample as LineSample};
use super::scatter::{self, Placement, Sample};
use super::waterfall::{self, Riser, Step};

/// 图与表共用的容器类名。视图把图、提示语、表都放进这一个节点，
/// 表格聚焦时的浮层才有可定位的锚点。
pub const FIGURE_CLASS: &str = "chart-a11y";

/// 表与图共用 caption 的 id 后缀。
const CAPTION_SUFFIX: &str = "-caption";

/// 没有图也照读的固定提示。可见，不是视觉隐藏：先看到它的应该是键盘读者。
pub const TABLE_HINT: &str = "本图的数字也在下方表格里，按 Tab 可到达。";

/// 算表格时用的假盒子。表不关心真实像素，传固定值只是为了走图同一条选点 / 截断路径——
/// 用真实宽高的话，同一批数据在小屏和大屏上会出两张不同的表。
const PROBE_WIDTH: f64 = 480.0;
const PROBE_HEIGHT: f64 = 240.0;

/// 折线表把图也跑一遍，只为拿到「抽稀了几个点」这句脚注。上限与 [`line::MAX_POINTS`] 同值。
const LINE_LIMIT: usize = line::MAX_POINTS;

/// 表头的作用域。首列恒为 `Row`：一行的名字就是它的行头，横向滚动把列头滚出视野后，
/// 读屏仍念得出「是哪个部门」。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Col,
    Row,
}

impl Scope {
    /// `scope` 属性的值。
    pub fn attr(self) -> &'static str {
        match self {
            Self::Col => "col",
            Self::Row => "row",
        }
    }
}

/// 一列。`label` 进 `th` 的文字。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    label: String,
    scope: Scope,
}

impl Column {
    /// 行头列（第一列）。
    pub fn row_header(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            scope: Scope::Row,
        }
    }

    /// 普通数据列。
    pub fn data(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            scope: Scope::Col,
        }
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    pub fn scope(&self) -> Scope {
        self.scope
    }
}

/// 一份等价表格：caption、表头、数据行、脚注，全部是纯文本。
///
/// 字段私有：行宽与列数不齐的表会把后面的格子整体挪一列，而这种错不报错、只是看着不对。
/// 构造一律走下面六个 `*_table`，[`Table::is_rectangular`] 由单测逐表核对。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    id: String,
    caption: String,
    columns: Vec<Column>,
    rows: Vec<Vec<String>>,
    notes: Vec<String>,
}

impl Table {
    /// 表元素的 `id`，也是图 `aria-describedby` 的指向。
    pub fn id(&self) -> &str {
        &self.id
    }

    /// caption 的 `id`：图与表共用它做 `aria-labelledby`，读屏念的是同一句话。
    pub fn caption_id(&self) -> String {
        format!("{}{CAPTION_SUFFIX}", self.id)
    }

    pub fn caption(&self) -> &str {
        &self.caption
    }

    pub fn columns(&self) -> &[Column] {
        &self.columns
    }

    pub fn rows(&self) -> &[Vec<String>] {
        &self.rows
    }

    /// 脚注：截断、缺失、图没画出来的原因。空表示没有。
    pub fn notes(&self) -> &[String] {
        &self.notes
    }

    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    /// 这一格是不是行头：是就渲染 `th scope="row"`，否则 `td`。
    pub fn is_row_header(&self, col: usize) -> bool {
        self.columns.get(col).is_some_and(|c| c.scope == Scope::Row)
    }

    /// 挂在图上（`<svg>` 或包它的 `<figure>`）的属性。
    ///
    /// `role="img"` 让读屏把它当一个整体，`aria-describedby` 指到表——这是
    /// 「图有等价替代物」的机器可读写法，只加 `aria-label` 表达不了。
    pub fn figure_attrs(&self) -> Vec<(&'static str, String)> {
        vec![
            ("role", "img".to_string()),
            ("aria-labelledby", self.caption_id()),
            ("aria-describedby", self.id.clone()),
        ]
    }

    /// 挂在表上的属性。`tabindex` 是「视觉隐藏但可聚焦」的那一半：
    /// 只 CSS 隐藏而不给 tabindex，键盘读者一辈子到不了这里。
    pub fn table_attrs(&self) -> Vec<(&'static str, String)> {
        vec![
            ("id", self.id.clone()),
            ("tabindex", "0".to_string()),
            ("aria-labelledby", self.caption_id()),
        ]
    }

    /// 行宽是否都等于列数。视图可据此信任表结构，构造处由单测逐表核对。
    pub fn is_rectangular(&self) -> bool {
        let want = self.columns.len();
        want > 0 && self.rows.iter().all(|r| r.len() == want)
    }
}

/// 组装一张表要的固定口径：表名、计数单位、缺 id 时的兜底 id。
///
/// 打成一个类型是因为 [`assemble`] 已经有五个数据参数，再拆成三个散参数就过
/// clippy 的七参上限——而拆成「表名 + 单位 + 兜底 id」的字符串三件套是最容易被搞混顺序的。
#[derive(Clone)]
struct Meta {
    // 热力矩阵的表名要带列数，是现算的；其余五张是常量。用 `Cow` 才不会为了
    // 一个每次重建都会变的字符串去 `Box::leak`（页面重绘一次就漏一段）。
    chart: Cow<'static, str>,
    unit_word: &'static str,
    fallback_id: &'static str,
}

const BAR_META: Meta = Meta {
    chart: Cow::Borrowed("部门条形图"),
    unit_word: "行",
    fallback_id: "chart-bars-table",
};

const HISTOGRAM_META: Meta = Meta {
    chart: Cow::Borrowed("空值率分布直方图"),
    unit_word: "行",
    fallback_id: "chart-histogram-table",
};

const WATERFALL_META: Meta = Meta {
    chart: Cow::Borrowed("筛选阶梯瀑布图"),
    unit_word: "行",
    fallback_id: "chart-waterfall-table",
};

const SCATTER_META: Meta = Meta {
    chart: Cow::Borrowed("空值率 × 滞后天数散点图"),
    unit_word: "行",
    fallback_id: "chart-scatter-table",
};

const LINE_META: Meta = Meta {
    chart: Cow::Borrowed("历史曲线"),
    unit_word: "个批次",
    fallback_id: "chart-line-table",
};

/// 组装。行数一律由 `rows.len()` 现算，不另传——传进来的数迟早和真实行数对不上。
fn assemble(
    id: &str,
    title: &str,
    meta: Meta,
    columns: Vec<Column>,
    rows: Vec<Vec<String>>,
    mut notes: Vec<String>,
) -> Table {
    let id = if id.trim().is_empty() {
        meta.fallback_id
    } else {
        id.trim()
    };
    let title = title.trim();
    let head = if title.is_empty() {
        meta.chart.to_string()
    } else {
        format!("{title}（{}）", meta.chart)
    };
    let caption = format!(
        "{head}：共 {} {}，数值与图逐行相同",
        fmt_num(rows.len() as u64),
        meta.unit_word
    );
    if rows.is_empty() {
        notes.push("没有可列出的数据。".to_string());
    }
    Table {
        id: id.to_string(),
        caption,
        columns,
        rows,
        notes,
    }
}

/// 部门条形图的等价表：部门 · 命中条数。行序与截断跟随 [`bar_rows`]。
pub fn bar_table(id: &str, title: &str, items: &[(String, u64)], limit: usize) -> Table {
    let (bars, truncation) = bar_rows(items, limit);
    let rows: Vec<Vec<String>> = bars
        .iter()
        .map(|b| vec![b.label.clone(), fmt_num(b.value)])
        .collect();
    let notes = bars::truncation_note(truncation).into_iter().collect();
    assemble(
        id,
        title,
        BAR_META,
        vec![Column::row_header("部门"), Column::data("命中条数")],
        rows,
        notes,
    )
}

/// 空值率分布直方图的等价表：区间 · 个数 · 占能算出来的比例。
///
/// 「无数据」单独一行，比例印破折号——它不在比例的分母里，跟着印一个百分比
/// 会让这一行看起来也参与了分布。
pub fn histogram_table(id: &str, title: &str, dist: &Distribution) -> Table {
    let last = dist.bins.len().saturating_sub(1);
    let mut rows: Vec<Vec<String>> = dist
        .bins
        .iter()
        .enumerate()
        .map(|(i, bin)| {
            vec![
                bin_label(bin, i == last),
                fmt_num(bin.count),
                format!("{:.1}%", dist.share(i)),
            ]
        })
        .collect();
    let mut notes = Vec::new();
    if dist.missing > 0 {
        rows.push(vec![
            "无数据".to_string(),
            fmt_num(dist.missing),
            NO_DATA.to_string(),
        ]);
        notes.push(format!(
            "另有 {} 个目录条目算不出空值率，已在末行单列，不计入比例的分母。",
            fmt_num(dist.missing)
        ));
    }
    assemble(
        id,
        title,
        HISTOGRAM_META,
        vec![
            Column::row_header("空值率区间"),
            Column::data("条目数"),
            Column::data("占能算出的比例"),
        ],
        rows,
        notes,
    )
}

/// 热力矩阵的等价表：部门 × 问题类型，末尾附行合计。
///
/// 行序与列序跟随 [`Matrix`] 自己的排序；缺格印破折号（与图同一份 [`cell_text`]）。
pub fn matrix_table(id: &str, title: &str, matrix: &Matrix) -> Table {
    let mut columns = vec![Column::row_header("部门")];
    columns.extend(matrix.cols().iter().map(|c| Column::data(c.short())));
    columns.push(Column::data("合计"));

    let rows: Vec<Vec<String>> = (0..matrix.rows().len())
        .map(|r| {
            let mut cells = vec![matrix.rows()[r].clone()];
            cells.extend((0..matrix.cols().len()).map(|c| cell_text(matrix.cell(r, c))));
            cells.push(fmt_num(matrix.row_total(r)));
            cells
        })
        .collect();

    let mut notes = Vec::new();
    if matrix.dropped_rows() > 0 {
        notes.push(format!(
            "另有 {} 个部门没有列出（按总量只保留前 {} 个）。",
            fmt_num(matrix.dropped_rows() as u64),
            fmt_num(matrix.rows().len() as u64)
        ));
    }
    let meta = Meta {
        chart: Cow::Owned(format!(
            "部门 × {} 类问题热力矩阵",
            fmt_num(matrix.cols().len() as u64)
        )),
        unit_word: "行",
        fallback_id: "chart-heatmap-table",
    };
    assemble(id, title, meta, columns, rows, notes)
}

/// 瀑布图的等价表：每一级筛掉（或放回）多少、走这一级之前与之后各是多少。
///
/// 累计值直接取 [`waterfall::build`] 的 [`Riser`]，表里不可能出现自己另算一遍的和。
/// 台阶拼不到声明的终点时 `build` 失败：图不画，但表照样列出原始阶梯（累计列印破折号），
/// 原因写进脚注——这就是「图坏了表仍在」。
pub fn waterfall_table(
    id: &str,
    title: &str,
    start: u64,
    start_label: &str,
    steps: &[Step],
    end: u64,
    end_label: &str,
) -> Table {
    let columns = vec![
        Column::row_header("台阶"),
        Column::data("增减"),
        Column::data("走这一级之前"),
        Column::data("走完这一级"),
    ];
    let (rows, notes) = match waterfall::build(start, start_label, steps, end, end_label) {
        Ok(w) => {
            let mut rows = vec![vec![
                w.start_label().to_string(),
                NO_DATA.to_string(),
                fmt_num(w.start()),
                fmt_num(w.start()),
            ]];
            rows.extend(w.risers().iter().map(riser_row));
            rows.push(vec![
                w.end_label().to_string(),
                NO_DATA.to_string(),
                fmt_num(w.end()),
                fmt_num(w.end()),
            ]);
            (rows, Vec::new())
        }
        Err(err) => {
            // 出错时累计列一律破折号：任何自己滚出来的和都与图上的台阶对不齐。
            let mut rows = vec![vec![
                start_label.to_string(),
                NO_DATA.to_string(),
                fmt_num(start),
                NO_DATA.to_string(),
            ]];
            rows.extend(steps.iter().map(|s| {
                vec![
                    s.label.clone(),
                    signed(s.delta),
                    NO_DATA.to_string(),
                    NO_DATA.to_string(),
                ]
            }));
            rows.push(vec![
                end_label.to_string(),
                NO_DATA.to_string(),
                NO_DATA.to_string(),
                fmt_num(end),
            ]);
            (
                rows,
                vec![format!("图没有画出来：{err}。表格仍列出原始阶梯。")],
            )
        }
    };
    assemble(id, title, WATERFALL_META, columns, rows, notes)
}

/// 一级台阶的一行。增减带符号，`0` 也带（`+0`）——不带的话看着像缺了一格。
fn riser_row(riser: &Riser) -> Vec<String> {
    vec![
        riser.label.clone(),
        signed(riser.delta),
        fmt_num(riser.before),
        fmt_num(riser.after),
    ]
}

/// 带符号的增减：`+12` / `-109`。正负号由这里出，视图不再判一次。
fn signed(delta: i64) -> String {
    format!("{delta:+}")
}

/// 散点图的等价表：条目 · 空值率 · 滞后天数 · 落在哪。
///
/// 行顺序与截断跟随 [`scatter`]，表里不会出现图上没有的条目；「落在哪」把图心与
/// 三条轨道写成字，靠位置表达的「这个点没有坐标」在表里也读得出来。
pub fn scatter_table(id: &str, title: &str, samples: &[Sample], limit: usize) -> Table {
    let columns = vec![
        Column::row_header("目录条目"),
        Column::data("空值率"),
        Column::data("滞后天数"),
        Column::data("落在"),
    ];
    let (rows, notes) = match scatter::scatter(samples, limit, PROBE_WIDTH, PROBE_HEIGHT) {
        Ok(s) => {
            let mut rows: Vec<Vec<String>> = Vec::new();
            for group in [s.points(), s.no_rate(), s.no_lag(), s.no_dimensions()] {
                rows.extend(group.iter().map(|p| {
                    vec![
                        p.label.clone(),
                        p.rate_text(),
                        p.lag_text(),
                        placement_text(p.placement).to_string(),
                    ]
                }));
            }
            let mut notes = Vec::new();
            if s.missing_len() > 0 {
                notes.push(format!(
                    "其中 {} 个条目缺了至少一个坐标，不在图心的趋势里。",
                    fmt_num(s.missing_len() as u64)
                ));
            }
            notes.extend(scatter::truncation_note(s.truncation()));
            (rows, notes)
        }
        Err(err) => {
            let rows: Vec<Vec<String>> = samples
                .iter()
                .take(limit.max(1))
                .map(|s| {
                    vec![
                        s.label.clone(),
                        rate_text(s.empty_rate),
                        lag_text(s.lag_days),
                        NO_DATA.to_string(),
                    ]
                })
                .collect();
            (
                rows,
                vec![format!("图没有画出来：{err}。表格仍列出原始读数。")],
            )
        }
    };
    assemble(id, title, SCATTER_META, columns, rows, notes)
}

/// 散点里一个点的落点，用字写出来。
fn placement_text(placement: Placement) -> &'static str {
    match placement {
        Placement::Plotted => "图心",
        Placement::NoRate => "右侧轨道（缺空值率）",
        Placement::NoLag => "下方轨道（缺滞后天数）",
        Placement::NoDimensions => "右下角（两维都缺）",
    }
}

fn rate_text(rate: Option<f64>) -> String {
    rate.map_or_else(|| NO_DATA.to_string(), |r| format!("{r:.1}%"))
}

fn lag_text(lag: Option<i64>) -> String {
    lag.map_or_else(|| NO_DATA.to_string(), |d| format!("{d} 天"))
}

/// 历史曲线的等价表：每条跑批一行，缺测的行留破折号而不是删掉。
///
/// 表不抽稀——图上被合并的点在表里仍是一行一行，抽稀说明只进脚注（那是
/// 「图少画了几个」的事，不是「表少了几行」的事）。
pub fn line_table(id: &str, title: &str, unit: &'static str, samples: &[LineSample]) -> Table {
    let columns = vec![Column::row_header("跑批日期"), Column::data("读数")];
    let rows: Vec<Vec<String>> = samples
        .iter()
        .map(|s| {
            vec![
                s.date.clone(),
                s.value
                    .filter(|v| v.is_finite())
                    .map_or_else(|| NO_DATA.to_string(), |v| format!("{v:.1}{unit}")),
            ]
        })
        .collect();

    let mut notes = Vec::new();
    let missing = samples.iter().filter(|s| s.value.is_none()).count();
    if missing > 0 {
        notes.push(format!(
            "{} 个批次缺测，读数印破折号：图上那段断开，这里仍留行。",
            fmt_num(missing as u64)
        ));
    }
    if let Ok(figure) = line::figure(samples, LINE_LIMIT, PROBE_WIDTH, PROBE_HEIGHT, unit) {
        notes.extend(line::decimation_note(figure.decimation()));
    }
    assemble(id, title, LINE_META, columns, rows, notes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::charts::heatmap::Issue;

    fn items(pairs: &[(&str, u64)]) -> Vec<(String, u64)> {
        pairs.iter().map(|(k, v)| ((*k).to_string(), *v)).collect()
    }

    fn matrix() -> Matrix {
        Matrix::from_pairs(
            &[
                ("甲部门", Issue::SchemaCount),
                ("甲部门", Issue::SchemaCount),
                ("甲部门", Issue::NoPreview),
                ("乙部门", Issue::NoPreview),
            ],
            0,
        )
    }

    fn line_sample(date: &str, value: Option<f64>) -> LineSample {
        LineSample::new(date, value)
    }

    /// 表覆盖的条目必须与图一模一样：多一条是编的，少一条是漏的。
    #[test]
    fn bar_rows_cover_exactly_what_the_chart_draws() {
        let src = items(&[("甲", 9), ("乙", 7), ("丙", 7), ("丁", 2), ("戊", 1)]);
        let table = bar_table("b1", "部门不一致", &src, 3);
        let (drawn, _) = bar_rows(&src, 3);

        assert_eq!(table.row_count(), drawn.len(), "表行数必须等于图上条数");
        let labels: Vec<&str> = table.rows().iter().map(|r| r[0].as_str()).collect();
        assert_eq!(
            labels,
            drawn.iter().map(|b| b.label.as_str()).collect::<Vec<_>>(),
            "行序（值降序、同值按名字升序）必须跟着图走"
        );
        assert_eq!(table.rows()[0][1], "9");
        assert!(table.is_rectangular(), "行宽必须都等于列数");
    }

    #[test]
    fn first_column_is_the_row_header_and_the_rest_are_columns() {
        let table = bar_table("b1", "", &items(&[("甲", 1)]), 12);
        assert!(table.is_row_header(0), "首列是行头，读屏靠它报出这是哪一行");
        assert_eq!(table.columns()[0].scope().attr(), "row");
        assert!(!table.is_row_header(1), "数值列不是行头");
        assert_eq!(table.columns()[1].scope().attr(), "col");
    }

    /// caption 是读屏进入表格时唯一的一句话：必须说清是哪张图、有几行。
    #[test]
    fn caption_names_the_chart_and_the_row_count() {
        let table = bar_table("b1", "部门不一致", &items(&[("甲", 1), ("乙", 2)]), 12);
        let caption = table.caption();
        assert!(caption.contains("部门不一致"), "{caption}");
        assert!(caption.contains("部门条形图"), "{caption}");
        assert!(caption.contains("共 2 行"), "{caption}");
        assert!(caption.contains("逐行相同"), "{caption}");
    }

    /// 图与表互相指到对方：describedby 指过去、id 对得上，缺一半就只是「有个图」。
    #[test]
    fn figure_and_table_point_at_each_other() {
        let table = bar_table("dept-1", "", &items(&[("甲", 1)]), 12);
        let figure = table.figure_attrs();
        let own = table.table_attrs();
        assert!(figure.contains(&("aria-describedby", table.id().to_string())));
        assert!(figure.contains(&("role", "img".to_string())));
        assert!(own.contains(&("id", table.id().to_string())));
        assert!(
            own.contains(&("tabindex", "0".to_string())),
            "没有 tabindex 就到不了这张表"
        );
        let caption_id = table.caption_id();
        assert!(figure.contains(&("aria-labelledby", caption_id.clone())));
        assert!(own.contains(&("aria-labelledby", caption_id)));
    }

    #[test]
    fn empty_id_falls_back_and_empty_input_still_produces_a_table() {
        let table = bar_table("  ", "", &[], 12);
        assert_eq!(table.id(), "chart-bars-table");
        assert_eq!(table.row_count(), 0);
        assert!(table.is_rectangular(), "只有表头的表也是矩形");
        assert!(
            table.notes().iter().any(|n| n.contains("没有可列出的数据")),
            "空表要说清为什么空"
        );
        assert!(table.caption().contains("共 0 行"));
    }

    #[test]
    fn truncation_note_reports_the_hidden_count() {
        let src: Vec<(String, u64)> = (0..20).map(|i| (format!("部门{i}"), 100 - i)).collect();
        let table = bar_table("b1", "", &src, 2);
        assert_eq!(table.row_count(), 2);
        let note = table.notes().join(" ");
        assert!(note.contains("18"), "截掉 18 个必须说出来：{note}");
    }

    /// 千分位与图上的读数一致：24322 印 24,322，别在表里退回裸数字。
    #[test]
    fn counts_use_the_thousand_separator() {
        let table = bar_table("b1", "", &items(&[("甲", 24_322)]), 12);
        assert_eq!(table.rows()[0][1], "24,322");
    }

    /// 缺失不补 0：末行印破折号，比例列也印破折号（它不进分母）。
    #[test]
    fn histogram_missing_row_is_a_dash_not_a_zero() {
        let dist =
            crate::charts::histogram::distribution(&[Some(10.0), Some(20.0), None, None], 10);
        let table = histogram_table("h1", "", &dist);
        let last = table.rows().last().expect("缺失行应在末位");
        assert_eq!(last[0], "无数据");
        assert_eq!(last[1], "2");
        assert_eq!(last[2], NO_DATA);
        assert_eq!(
            table.row_count(),
            dist.bins.len() + 1,
            "每个桶一行，再加一行缺失"
        );
        assert!(table.notes().join(" ").contains("不计入比例的分母"));
        assert!(
            !table
                .rows()
                .iter()
                .any(|r| r[2] == "0.0%" && r[0] == "无数据"),
            "缺失行不能印成 0%"
        );
    }

    #[test]
    fn matrix_cells_and_row_totals_follow_the_matrix() {
        let m = matrix();
        let table = matrix_table("m1", "", &m);
        assert_eq!(table.row_count(), m.rows().len());
        assert_eq!(
            table.columns().len(),
            m.cols().len() + 2,
            "行头 + 每类问题 + 合计"
        );
        for (r, row) in table.rows().iter().enumerate() {
            let total = row.last().expect("末列是合计");
            assert_eq!(total, &fmt_num(m.row_total(r)), "合计必须与矩阵同值");
            let counted: u64 = row[1..row.len() - 1]
                .iter()
                .map(|c| c.replace(',', "").parse::<u64>().unwrap_or(0))
                .sum();
            assert_eq!(
                counted.to_string(),
                total.replace(',', ""),
                "横向各格之和要等于合计"
            );
        }
        assert!(table.is_rectangular());
    }

    #[test]
    fn matrix_missing_cell_is_a_dash_and_dropped_rows_are_reported() {
        let m = Matrix::from_cells(
            &["甲部门".to_string()],
            &[Issue::SchemaCount, Issue::NoPreview],
            vec![vec![None, Some(3)]],
        )
        .expect("两列一格齐");
        let table = matrix_table("m1", "", &m);
        assert_eq!(table.rows()[0][1], NO_DATA, "缺格印破折号，不补 0");

        let dropped = Matrix::from_pairs(
            &[
                ("甲", Issue::SchemaCount),
                ("甲", Issue::SchemaCount),
                ("乙", Issue::SchemaCount),
            ],
            1,
        );
        let table = matrix_table("m2", "", &dropped);
        assert!(table.notes().join(" ").contains("另有 1 个部门没有列出"));
    }

    #[test]
    fn waterfall_rows_chain_the_running_total() {
        let steps = [Step::new("已停更", -100), Step::new("缺样例", -9)];
        let table = waterfall_table("w1", "", 500, "纳入体检", &steps, 391, "有证明");
        assert_eq!(table.row_count(), 4, "起点 + 两级 + 终点");
        assert_eq!(table.rows()[0], ["纳入体检", NO_DATA, "500", "500"]);
        assert_eq!(table.rows()[1], ["已停更", "-100", "500", "400"]);
        assert_eq!(table.rows()[2], ["缺样例", "-9", "400", "391"]);
        assert_eq!(table.rows()[3], ["有证明", NO_DATA, "391", "391"]);
        assert!(table.notes().is_empty(), "能画出图时不该有脚注");
    }

    #[test]
    fn zero_delta_keeps_its_sign() {
        let steps = [Step::new("没筛掉", 0)];
        let table = waterfall_table("w1", "", 10, "起点", &steps, 10, "终点");
        assert_eq!(table.rows()[1][1], "+0", "0 也要带符号，否则像缺一格");
    }

    /// 台阶拼不到终点：图不画，但表仍列出原始阶梯，累计列破折号，脚注说原因。
    #[test]
    fn waterfall_mismatch_still_lists_the_steps() {
        let steps = [Step::new("已停更", -100)];
        let table = waterfall_table("w1", "", 500, "纳入体检", &steps, 300, "有证明");
        assert_eq!(table.row_count(), 3, "起点 + 一级 + 终点，级数不因失败而丢");
        assert_eq!(table.rows()[1][1], "-100", "减量还在");
        assert_eq!(table.rows()[1][2], NO_DATA);
        assert_eq!(table.rows()[1][3], NO_DATA);
        let note = table.notes().join(" ");
        assert!(note.contains("图没有画出来"), "{note}");
        assert!(note.contains("仍列出原始阶梯"), "{note}");
    }

    #[test]
    fn scatter_rows_cover_every_placed_point_in_drawing_order() {
        let samples = [
            Sample::new("甲", Some(40.0), Some(400)),
            Sample::new("乙", None, Some(10)),
            Sample::new("丙", Some(5.0), None),
            Sample::new("丁", None, None),
        ];
        let table = scatter_table("s1", "", &samples, 500);
        let chart = scatter::scatter(&samples, 500, PROBE_WIDTH, PROBE_HEIGHT).expect("盒子可用");
        assert_eq!(
            table.row_count(),
            chart.placed_len(),
            "表行数等于图上的点数"
        );
        let labels: Vec<&str> = table.rows().iter().map(|r| r[0].as_str()).collect();
        assert_eq!(
            labels,
            ["甲", "乙", "丙", "丁"],
            "顺序与图一致：图心 → 轨道"
        );
        assert_eq!(table.rows()[1][1], NO_DATA, "缺空值率印破折号");
        assert!(table.rows()[1][3].contains("轨道"), "落点要用字写出来");
        assert_eq!(table.rows()[3][3], "右下角（两维都缺）");
    }

    /// 条目没名字时 `scatter` 直接失败；表必须退到原始读数而不是消失。
    #[test]
    fn scatter_with_a_nameless_sample_falls_back_to_raw_readings() {
        let samples = [Sample::new("", Some(1.0), Some(2))];
        let table = scatter_table("s1", "", &samples, 500);
        assert_eq!(table.row_count(), 1);
        assert_eq!(table.rows()[0][1], "1.0%");
        assert_eq!(table.rows()[0][2], "2 天");
        assert!(table.notes().join(" ").contains("图没有画出来"));
    }

    #[test]
    fn line_keeps_missing_batches_as_dash_rows() {
        let samples = [
            line_sample("2026-11-14", Some(12.0)),
            line_sample("2026-11-21", None),
        ];
        let table = line_table("l1", "", " 个百分点", &samples);
        assert_eq!(table.row_count(), 2, "缺测的批次留行，不删");
        assert_eq!(table.rows()[0][1], "12.0 个百分点");
        assert_eq!(table.rows()[1][1], NO_DATA);
        assert!(table.notes().join(" ").contains("1 个批次缺测"));
        assert!(table.caption().contains("共 2 个批次"));
    }

    #[test]
    fn line_drops_non_finite_values_to_a_dash() {
        let samples = [
            line_sample("2026-11-14", Some(f64::NAN)),
            line_sample("2026-11-21", Some(f64::INFINITY)),
        ];
        let table = line_table("l1", "", " 个", &samples);
        assert!(
            table.rows().iter().all(|r| r[1] == NO_DATA),
            "NaN/inf 不许进表"
        );
    }

    /// 视图要用的三个常量与列名。它们在非测试构建里由文件末尾的编译期引用兜着，
    /// 这一条保证值本身没被改坏（容器类名一改，CSS 就整体失效）。
    #[test]
    fn view_facing_constants_and_labels_are_stable() {
        assert_eq!(FIGURE_CLASS, "chart-a11y");
        assert!(TABLE_HINT.contains("Tab"));
        let table = bar_table("b1", "", &items(&[("甲", 1)]), 12);
        assert_eq!(table.columns()[0].label(), "部门");
        assert_eq!(table.columns()[1].label(), "命中条数");
    }

    /// 六张表都必须矩形，否则视图按列渲染时后面的格子整体挪一列。
    #[test]
    fn every_table_shape_is_rectangular() {
        let dist = crate::charts::histogram::distribution(&[Some(1.0), None], 4);
        let steps = [Step::new("已停更", -1)];
        let tables = [
            bar_table("a", "", &items(&[("甲", 2), ("乙", 1)]), 12),
            histogram_table("b", "", &dist),
            matrix_table("c", "", &matrix()),
            waterfall_table("d", "", 10, "起点", &steps, 9, "终点"),
            scatter_table("e", "", &[Sample::new("甲", Some(1.0), Some(2))], 500),
            line_table("f", "", " 个", &[line_sample("2026-11-14", Some(1.0))]),
        ];
        for table in &tables {
            assert!(table.is_rectangular(), "{} 的行宽不齐", table.id());
            assert!(table.is_row_header(0));
            assert!(!table.caption().is_empty());
        }
    }
}

// 编译期引用让 clippy 知道它们不是死代码，又不新增需要登记的 lint 例外。
#[cfg(not(test))]
const _: () = {
    let _ = FIGURE_CLASS;
    let _ = TABLE_HINT;
    let _ = Scope::attr;
    let _ = Scope::Row;
    // `impl Into<String>` 的泛型函数在 const 里调不了（返回值有析构），改成钉住
    // 单态的 fn 指针：顺带把「只收 &str」钉死在签名上。
    let _: fn(&'static str) -> Column = Column::row_header;
    let _: fn(&'static str) -> Column = Column::data;
    let _ = Column::label;
    let _ = Column::scope;
    let _ = std::mem::size_of::<Table>();
    let _ = Table::id;
    let _ = Table::caption_id;
    let _ = Table::caption;
    let _ = Table::columns;
    let _ = Table::rows;
    let _ = Table::notes;
    let _ = Table::row_count;
    let _ = Table::is_row_header;
    let _ = Table::figure_attrs;
    let _ = Table::table_attrs;
    let _ = Table::is_rectangular;
    let _ = bar_table;
    let _ = histogram_table;
    let _ = matrix_table;
    let _ = waterfall_table;
    let _ = scatter_table;
    let _ = line_table;
};
