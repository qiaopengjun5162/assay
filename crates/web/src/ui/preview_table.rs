//! 样例表：平台样例接口给的那几行列头 + 5 行样例，渲染成一张能自己看的小表。
//!
//! 归 W042 所有。样例是整个网站上唯一能当场自验的东西，所以这张表的第一职责不是
//! 「好看」，是**把「没有」也画出来**：
//!
//! - 平台只给表头、不给数据行（391 条证明之外的那 109 条就是这样），空 `<tbody>`
//!   看起来和「加载失败」一模一样，这里给一行明文占位；
//! - 整列为空时列头带标记。一列全是空，和「这一列有值但都很短」在视觉上没差别，
//!   而前者正是「声明了字段却没有数据」的直接证据；
//! - 空单元格给一个可见占位（—），不是一个空白格。空白格让人分不清「值是空」
//!   和「这一格没渲染出来」。
//!
//! 三条几何约束，理由都在「样例是长条宽表」这件事上：
//!
//! 1. **横向滚动收在表自己身上**（`.pt-wrap`），不让整页左右晃；
//! 2. **列宽按内容取一次最大值再定死**（`col_width`，配 `table-layout: fixed`），
//!    逐行按内容撑开的话，换一行就是一次抖动；
//! 3. 单元格按显示列宽截断（`CELL_CAP`），数字单元格右对齐 + `tabular-nums`，
//!    让同一列的小数点对齐——读样例就是在读「这一列长什么样」。
//!
//! 口径：这里是**样例级**，字号、列数都只代表平台样例接口那几行，文案里不许说成
//! 全量（不变量 7）。措辞也不许用「榜单 / 排名 / 打分 / 评分」——样例只是样本，
//! 没有名次，更没有分数。四条禁词由单测扫常量守着。

use crate::format::num::NO_DATA;
use crate::format::text::{display_width, truncate};
use crate::ui::copy::preview_table as text;
use leptos::either::Either;
use leptos::prelude::*;

/// 最多渲染几行样例。
///
/// 五行的来历是平台 `PREVIEW_SIZE`：样例接口本来只回 5 行，多出来的行是对齐别的
/// 源时留下的，展示超过 5 行会让读者以为看到了全量。
pub const MAX_ROWS: usize = 5;

/// 一格最多占多少显示列。截断是为了列宽有上界：一格的 GB 级长 JSON 能把表撑到
/// 几屏宽，读到第三列就忘了第一列是什么。
pub const CELL_CAP: usize = 28;

/// 列宽下界（显示列）。太窄的列让列头折行，列头一折，整张表的行高就被它绑架。
const MIN_COL_CH: usize = 8;

/// 列宽上界：截断长度再留一点，给省略号和列头标记。
const MAX_COL_CH: usize = CELL_CAP + 4;

/// 超过这个长度的「像数字的串」按文本处理：再长多半是编号或拼接键，右对齐反而读不顺。
const NUM_MAX_CHARS: usize = 24;

/// 整个样例缺失（连第一行都没有）。
pub const ABSENT: &str = text::ABSENT;

/// 有行但没有列头：第一行是空的，按位置编号，读者要知道编号不是平台给的名字。
pub const NO_HEADER: &str = text::NO_HEADER;

/// 只有列头、没有数据行。这是最常见的一种「空」，必须说出来。
pub const HEADER_ONLY: &str = text::HEADER_ONLY;

/// 空单元格的可见占位。与数值缺口的占位同一个字符，全站只有一个「没有」的写法。
pub const EMPTY_CELL_LABEL: &str = text::EMPTY_CELL_LABEL;

/// 整列为空时挂在列头上的标记。
pub const EMPTY_COLUMN: &str = text::EMPTY_COLUMN;

/// 整列标记的 `title`：把「整列」说清楚，免得读成「这一格空」。
pub const EMPTY_COLUMN_TITLE: &str = text::EMPTY_COLUMN_TITLE;

/// 列头缺名时的后缀。
pub const UNNAMED_COLUMN: &str = text::UNNAMED_COLUMN;

/// 范围声明：一句话交代这是样本、不是全量，以及占位符的含义。
pub const SCOPE: &str = text::SCOPE;

/// 横向滚动区的无障碍名称。
pub const SCROLL_LABEL: &str = text::SCROLL_LABEL;

/// 一格的形态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// 空白（含只有空格）。渲染成可见占位。
    Empty,
    /// 文本。
    Text,
    /// 数字（含日期、时间、百分比这类可以右对齐的串）。
    Number,
}

/// 一个已经截断、归好类的单元格。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    /// 上屏文字，已按 [`CELL_CAP`] 截断。
    pub text: String,
    /// 未截断的原值；只在需要 `title` 时用。
    pub full: String,
    pub kind: Kind,
    /// 是否被截断（`text != full`）。只有截断过的格子才挂 `title`，
    /// 否则每个格子都悬停出提示，噪声比信息多。
    pub truncated: bool,
}

impl Cell {
    /// 截断过的格子才需要 `title`。
    pub fn title(&self) -> Option<&str> {
        self.truncated.then_some(self.full.as_str())
    }
}

/// 一列列头。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    /// 列名；平台没给名字时是「第 N 列（未命名）」。
    pub label: String,
    /// 平台没给名字（首行为空）。
    pub unnamed: bool,
    /// 这一列所有样例行都是空。
    pub empty: bool,
}

/// 样例缺失的两种原因。分开是因为读者要做的下一件事不一样：
/// 前者只能去看别处，后者能确认「平台给了行、只是没起名」。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Missing {
    /// 连第一行都没有。
    Absent,
    /// 有行，但首行是空行，连一个列头单元格都没有。
    NoHeader,
}

/// 一张已经规整好的样例表。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sample {
    columns: Vec<Header>,
    rows: Vec<Vec<Cell>>,
    /// 样例总行数（含被截掉、没上屏的）。
    total_rows: usize,
    missing: Option<Missing>,
}

impl Sample {
    /// 空样例。`missing` 说明原因，列与行都为空。
    fn missing(kind: Missing) -> Self {
        Self {
            columns: Vec::new(),
            rows: Vec::new(),
            total_rows: 0,
            missing: Some(kind),
        }
    }

    /// 从样例响应构造：`table[0]` 是列头，其后每一行是数据（超出 [`MAX_ROWS`] 的截掉）。
    ///
    /// 行比列短时补空格子（截断的样例常见）；行比列长时多出来的格子**不渲染**——
    /// 列是列头定的，凭空多出的格子没有列名，显示出来只会让人以为列头漏了一列。
    /// 「列数与声明不符」是 W041 的话题，这里不抢。
    pub fn build(table: &[Vec<String>]) -> Self {
        let Some(first) = table.first() else {
            return Self::missing(Missing::Absent);
        };
        if first.is_empty() {
            return Self::missing(Missing::NoHeader);
        }

        let mut columns: Vec<Header> = first
            .iter()
            .enumerate()
            .map(|(i, name)| Header {
                label: header_label(name, i),
                unnamed: name.trim().is_empty(),
                empty: false,
            })
            .collect();

        let body = &table[1..];
        let rows: Vec<Vec<Cell>> = body
            .iter()
            .take(MAX_ROWS)
            .map(|row| {
                (0..columns.len())
                    .map(|i| {
                        row.get(i)
                            .map_or_else(Cell::empty, |raw| classify_cell(raw))
                    })
                    .collect()
            })
            .collect();

        // 整列为空要等行都分类完才知道：只有把每一行都看过，才谈得上「整列」。
        for (i, column) in columns.iter_mut().enumerate() {
            column.empty = column_is_empty(&rows, i);
        }

        Self {
            columns,
            rows,
            total_rows: body.len(),
            missing: None,
        }
    }

    pub fn missing_kind(&self) -> Option<Missing> {
        self.missing
    }

    pub fn columns(&self) -> &[Header] {
        &self.columns
    }

    pub fn rows(&self) -> &[Vec<Cell>] {
        &self.rows
    }

    /// 上屏行数。
    pub fn shown_rows(&self) -> usize {
        self.rows.len()
    }

    /// 样例总行数（含没上屏的）。
    pub fn total_rows(&self) -> usize {
        self.total_rows
    }

    /// 被截掉、没上屏的行数。
    pub fn hidden_rows(&self) -> usize {
        self.total_rows.saturating_sub(self.rows.len())
    }

    /// 整列为空的列数。
    pub fn empty_columns(&self) -> usize {
        self.columns.iter().filter(|c| c.empty).count()
    }

    /// 各列宽度（显示列）。**与行的顺序无关**：取的是整列的最大值，
    /// 所以同一批样例换个行序，表宽不会跳。
    pub fn widths(&self) -> Vec<usize> {
        self.columns
            .iter()
            .enumerate()
            .map(|(i, column)| col_width(column, &self.rows, i))
            .collect()
    }
}

impl Cell {
    fn empty() -> Self {
        Self {
            text: String::new(),
            full: String::new(),
            kind: Kind::Empty,
            truncated: false,
        }
    }
}

/// 列头文字：平台给了名字就用原名（同样截断），没给就按位置编号并明说未命名。
pub fn header_label(raw: &str, index: usize) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        text::unnamed_header(index + 1)
    } else {
        truncate(trimmed, CELL_CAP)
    }
}

/// 一格归类：空白 → [`Kind::Empty`]，像数字 → [`Kind::Number`]，其余 → [`Kind::Text`]。
///
/// 空白先判：只含空格的格子如果按文本走，会渲染成一个看不出宽度的空格，
/// 读者分不清它是空还是「有一个看不见的字符」。
pub fn classify_cell(raw: &str) -> Cell {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Cell::empty();
    }
    let text = truncate(trimmed, CELL_CAP);
    let kind = if looks_numeric(trimmed) {
        Kind::Number
    } else {
        Kind::Text
    };
    Cell {
        truncated: text != trimmed,
        text,
        full: trimmed.to_string(),
        kind,
    }
}

/// 像不像一个可以右对齐的数字。
///
/// 只认「数字 + 常见分隔符」这几种字符，且必须至少有一个阿拉伯数字：
/// 判宽了（例如允许任意字母）会把「2025-07-30」这种也判成文本，小数点就对不齐；
/// 判窄了会把「35.2%」判成文本，同样对不齐。日期与时间刻意算数字——它们同长等宽，
/// 右对齐后按秒对齐。
pub fn looks_numeric(raw: &str) -> bool {
    let s = raw.trim();
    if s.is_empty() || s.chars().count() > NUM_MAX_CHARS {
        return false;
    }
    let mut digits = 0usize;
    for c in s.chars() {
        match c {
            '0'..='9' => digits += 1,
            '.' | ',' | '%' | '-' | '+' | ':' | '/' | '：' | ' ' => {}
            _ => return false,
        }
    }
    digits > 0
}

/// 这一列是不是整列为空：每一行在这一列都是空格子。
///
/// 没有任何行时返回 `true`：一列没有任何数据，对读者就是空的。
pub fn column_is_empty(rows: &[Vec<Cell>], column: usize) -> bool {
    rows.iter().all(|row| {
        matches!(
            row.get(column),
            None | Some(Cell {
                kind: Kind::Empty,
                ..
            })
        )
    })
}

/// 一列的显示宽度：列头与所有格子取最大值，再夹到上下界。
///
/// 取最大值而不是取第一行：第一行常常刚好是短值，按它定宽，后面每行都要被截。
pub fn col_width(header: &Header, rows: &[Vec<Cell>], column: usize) -> usize {
    let mut width = display_width(&header.label);
    for row in rows {
        if let Some(cell) = row.get(column) {
            let w = if matches!(cell.kind, Kind::Empty) {
                display_width(NO_DATA)
            } else {
                display_width(&cell.text)
            };
            width = width.max(w);
        }
    }
    width.clamp(MIN_COL_CH, MAX_COL_CH)
}

/// 表头上方那一行计数：列数、上屏行数与总行数。
pub fn count_text(columns: usize, shown: usize, total: usize) -> String {
    if total == 0 {
        text::count_without_rows(columns)
    } else {
        text::count(columns, shown, total)
    }
}

/// 被截行数的说明。没有截断时返回 `None`，视图据它决定留不留 `tfoot`。
pub fn hidden_note(shown: usize, total: usize) -> Option<String> {
    (total > shown).then(|| text::hidden_note(total - shown, shown))
}

/// 一格。
///
/// 返回 `<td>` 一种元素，靠类与内容区分三种形态：换元素种类（`th`、`div`）会
/// 让每种形态各成一个 Rust 类型，`tbody` 里就没法用一个 `Vec` 装。
fn cell_view(cell: Cell) -> impl IntoView {
    // 先拆开再进 `view!`：属性里的借用与正文的移出同时出现会「借用后又部分移动」。
    let Cell {
        text,
        full,
        kind,
        truncated,
    } = cell;
    let title = if matches!(kind, Kind::Empty) {
        Some(EMPTY_CELL_LABEL.to_string())
    } else {
        truncated.then_some(full)
    };
    let (class, body) = match kind {
        Kind::Empty => ("pt-cell-empty", NO_DATA.to_string()),
        Kind::Number => ("pt-num", text),
        Kind::Text => ("", text),
    };
    // 「—」单独念出来是一声「破折号」，读屏得靠 aria-label 知道这是空格子。
    let label = matches!(kind, Kind::Empty).then_some(EMPTY_CELL_LABEL);
    view! { <td class=class title=title aria-label=label>{body}</td> }
}

/// 样例表。
///
/// 收 `Sample` 而不是原始二维数组：行数、整列空、列宽都是这一份已经算好的事实，
/// 组件只负责铺；顺带让外面（详情页的结论卡）能拿到同一份计数，不用再数一遍。
///
/// 分支用 [`Either`] 而不是 `AnyView`：`AnyView::to_html` 要 `ssr` 特性，而本仓是
/// 纯 CSR，单测却正是靠 `to_html` 断言结构（同 `ui/toast.rs`）。
#[component]
pub fn PreviewTable(sample: Sample) -> impl IntoView {
    let columns = sample.columns().to_vec();
    let rows = sample.rows().to_vec();
    let count = count_text(columns.len(), sample.shown_rows(), sample.total_rows());
    let span = columns.len().to_string();
    let widths = sample.widths();
    let note = hidden_note(sample.shown_rows(), sample.total_rows());

    let head = columns
        .iter()
        .map(|column| {
            let label = column.label.clone();
            let (class, title) = if column.empty {
                ("empty", Some(EMPTY_COLUMN_TITLE))
            } else if column.unnamed {
                ("unnamed", Some(text::UNNAMED_COLUMN_TITLE))
            } else {
                ("", None)
            };
            let mark = column
                .empty
                .then(|| view! { <span class="pt-col-mark">{EMPTY_COLUMN}</span> });
            view! {
                <th scope="col" class=class title=title>
                    <span class="pt-col-name">{label}</span>
                    {mark}
                </th>
            }
        })
        .collect_view();

    let mut body: Vec<Either<_, _>> = rows
        .into_iter()
        .map(|row| Either::Left(view! { <tr>{row.into_iter().map(cell_view).collect_view()}</tr> }))
        .collect();
    if body.is_empty() {
        body.push(Either::Right(view! {
            <tr class="pt-only-header">
                <td colspan=span.clone()>{HEADER_ONLY}</td>
            </tr>
        }));
    }
    let body = body.into_iter().collect_view();

    let table = view! {
        <figcaption class="pt-cap">
            <span class="pt-count">{count}</span>
            <span class="pt-scope">{SCOPE}</span>
        </figcaption>
        // tabindex=0 是给键盘的：可滚动区不带焦点，用键盘的人根本滚不动它。
        <div class="pt-wrap" role="region" tabindex="0" aria-label=SCROLL_LABEL>
            <table class="pt-table">
                <colgroup>
                    {widths
                        .into_iter()
                        .map(|w| view! { <col style=format!("width: {w}ch") /> })
                        .collect_view()}
                </colgroup>
                <thead>
                    <tr>{head}</tr>
                </thead>
                <tbody>{body}</tbody>
                {note
                    .map(|text| {
                        view! {
                            <tfoot>
                                <tr>
                                    <td class="pt-more" colspan=span.clone()>
                                        {text}
                                    </td>
                                </tr>
                            </tfoot>
                        }
                    })}
            </table>
        </div>
    };

    // 缺失态不搭空表：空 `<tbody>` 和「加载失败」在页面上是一个样子。
    let inner = if let Some(kind) = sample.missing_kind() {
        let text = match kind {
            Missing::Absent => ABSENT,
            Missing::NoHeader => NO_HEADER,
        };
        Either::Left(view! {
            <div class="pt-missing">
                <p class="pt-missing-title">{text}</p>
                <p class="pt-scope">{SCOPE}</p>
            </div>
        })
    } else {
        Either::Right(table)
    };

    view! { <figure class="pt-fig">{inner}</figure> }
}

// 接线（W039）之前组件与这几个纯函数没有运行时调用方。编译期引用让 clippy 知道
// 它们不是死代码，又不新增需要登记的 lint 例外（同 charts/heatmap.rs 的写法）。
#[cfg(not(test))]
const _: () = {
    let _ = MAX_ROWS;
    let _ = CELL_CAP;
    let _ = ABSENT;
    let _ = NO_HEADER;
    let _ = HEADER_ONLY;
    let _ = EMPTY_CELL_LABEL;
    let _ = EMPTY_COLUMN;
    let _ = EMPTY_COLUMN_TITLE;
    let _ = UNNAMED_COLUMN;
    let _ = SCOPE;
    let _ = SCROLL_LABEL;
    let _ = Kind::Empty;
    let _ = std::mem::size_of::<Cell>();
    let _ = std::mem::size_of::<Header>();
    let _ = std::mem::size_of::<Sample>();
    let _ = Missing::Absent;
    let _ = Cell::title;
    let _ = Sample::build;
    let _ = Sample::missing_kind;
    let _ = Sample::columns;
    let _ = Sample::rows;
    let _ = Sample::shown_rows;
    let _ = Sample::total_rows;
    let _ = Sample::hidden_rows;
    let _ = Sample::empty_columns;
    let _ = Sample::widths;
    let _ = header_label;
    let _ = classify_cell;
    let _ = looks_numeric;
    let _ = column_is_empty;
    let _ = col_width;
    let _ = count_text;
    let _ = hidden_note;
    let _ = cell_view;
    let _ = PreviewTable;
};

#[cfg(test)]
mod tests {
    use super::*;

    /// 真浏览器不需要：`to_html` 走字符串渲染。这里要的是首屏结构，
    /// 所以给个「接住就丢」的执行器，免得 effect 一创建就 panic（同 toast.rs）。
    struct DropExecutor;

    impl leptos::task::CustomExecutor for DropExecutor {
        fn spawn(&self, _f: std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>) {}
        fn spawn_local(&self, _f: std::pin::Pin<Box<dyn std::future::Future<Output = ()>>>) {}
        fn poll_local(&self) {}
    }

    fn html_of(sample: &Sample) -> String {
        let sample = sample.clone();
        let _ = leptos::task::Executor::init_local_custom_executor(DropExecutor);
        Owner::new().with(|| {
            view! { <PreviewTable sample=sample /> }
                .into_view()
                .to_html()
        })
    }

    /// 表格字面量 → `Sample`。每个字符串是一格。
    fn sample(table: &[&[&str]]) -> Sample {
        let owned: Vec<Vec<String>> = table
            .iter()
            .map(|row| row.iter().map(|c| (*c).to_string()).collect())
            .collect();
        Sample::build(&owned)
    }

    fn one_row() -> Sample {
        sample(&[
            &["网点名称", "地址", "跨省通办"],
            &["余姚支行", "南雷路 1 号", "是"],
        ])
    }

    /// 验收点：空单元格渲染成**可见**占位，不是空 `<td>`。
    /// 空 `<td>` 与「没渲染出来」在页面上长得一样。
    #[test]
    fn blank_cells_render_a_visible_placeholder() {
        let s = sample(&[&["a", "b"], &["", "  "], &["x", ""]]);
        let html = html_of(&s);
        assert_eq!(
            html.matches("pt-cell-empty").count(),
            3,
            "三个空格子都要有占位类：{html}"
        );
        assert!(html.contains(NO_DATA), "占位符要真的上屏：{html}");
        assert_eq!(
            html.matches(&format!("aria-label=\"{EMPTY_CELL_LABEL}\""))
                .count(),
            3,
            "每个空格子都要能被读屏念成「空」：{html}"
        );
        assert!(!html.contains("<td></td>"), "不许出现没有内容的 td：{html}");
    }

    /// 验收点：整列为空时列头带标记；有值的列不许带。
    #[test]
    fn fully_empty_column_is_marked_on_its_header() {
        let s = sample(&[&["名称", "备注"], &["甲", ""], &["乙", ""]]);
        let html = html_of(&s);
        assert_eq!(s.empty_columns(), 1);
        assert!(s.columns()[1].empty, "备注列整列为空");
        assert!(!s.columns()[0].empty, "名称列有值");
        assert!(html.contains(EMPTY_COLUMN), "列头要给可见标记：{html}");
        // 标记只挂在那一列上：两个 th，只有一个带 empty。
        assert_eq!(html.matches("class=\"empty\"").count(), 1, "{html}");
    }

    /// 验收点：单行样例也要成表（行数、列数、整列空、截断都成立）。
    #[test]
    fn single_row_sample_is_a_real_table() {
        let s = one_row();
        assert_eq!(s.missing_kind(), None);
        assert_eq!(s.shown_rows(), 1);
        assert_eq!(s.total_rows(), 1);
        assert_eq!(s.hidden_rows(), 0);
        assert_eq!(s.columns().len(), 3);
        assert_eq!(s.empty_columns(), 0);
        let html = html_of(&s);
        assert!(html.contains("<tbody>"), "{html}");
        assert!(html.contains("余姚支行"), "{html}");
        assert!(html.contains("显示 1 行"), "计数要如实：{html}");
    }

    /// 全空的列在单行样例里同样成立：一行空白就是一列空，不因为它只有一行就漏判。
    #[test]
    fn single_blank_row_empties_every_column() {
        let s = sample(&[&["a", "b"], &["", ""]]);
        assert_eq!(s.empty_columns(), 2);
    }

    /// 只有列头、没有数据行：给明文占位，不是空 tbody。
    #[test]
    fn header_only_sample_says_so_instead_of_an_empty_table() {
        let s = sample(&[&["网点名称", "地址"]]);
        assert_eq!(s.shown_rows(), 0);
        assert_eq!(s.empty_columns(), 2, "没有数据行，两列都算空");
        let html = html_of(&s);
        assert!(html.contains(HEADER_ONLY), "{html}");
        assert!(html.contains("没有数据行"), "计数也要说出来：{html}");
        assert!(html.contains("colspan=\"2\""), "占位要横跨整行：{html}");
    }

    /// 整个样例缺失与缺列头是两句不同的话。
    #[test]
    fn absent_and_headerless_have_their_own_words() {
        let absent = html_of(&Sample::build(&[]));
        assert!(absent.contains(ABSENT), "{absent}");
        assert!(
            !absent.contains("<table"),
            "没有东西可表，不留空表：{absent}"
        );

        let no_header = html_of(&Sample::build(&[vec![]]));
        assert!(no_header.contains(NO_HEADER), "{no_header}");

        assert_ne!(ABSENT, NO_HEADER);
        assert_eq!(Sample::build(&[]).missing_kind(), Some(Missing::Absent));
        assert_eq!(
            Sample::build(&[vec![]]).missing_kind(),
            Some(Missing::NoHeader)
        );
    }

    /// 没给列名的列按位置编号，并且明说「未命名」。
    #[test]
    fn unnamed_columns_are_numbered_and_flagged() {
        let s = sample(&[&["名称", "", "电话"], &["甲", "x", "1"]]);
        assert_eq!(s.columns()[1].label, "第 2 列（未命名）");
        assert!(s.columns()[1].unnamed);
        assert!(!s.columns()[0].unnamed);
        assert!(s.columns()[1].label.contains(UNNAMED_COLUMN));
        let html = html_of(&s);
        assert!(html.contains("class=\"unnamed\""), "{html}");
    }

    /// 超过五行要截断，且截断必须说出真数与被藏起来的量。
    #[test]
    fn extra_rows_are_cut_and_counted() {
        let s = sample(&[
            &["名称"],
            &["1"],
            &["2"],
            &["3"],
            &["4"],
            &["5"],
            &["6"],
            &["7"],
        ]);
        assert_eq!(s.shown_rows(), MAX_ROWS);
        assert_eq!(s.total_rows(), 7);
        assert_eq!(s.hidden_rows(), 2);
        let note = hidden_note(s.shown_rows(), s.total_rows()).expect("有截断就有话");
        assert!(note.contains("其余 2 行"), "{note}");
        let html = html_of(&s);
        assert!(html.contains("pt-more"), "{html}");
        assert!(html.contains("其余 2 行"), "{html}");
    }

    /// 恰好五行不留截断说明。
    #[test]
    fn exactly_max_rows_has_no_note() {
        let s = sample(&[&["a"], &["1"], &["2"], &["3"], &["4"], &["5"]]);
        assert_eq!(s.hidden_rows(), 0);
        assert_eq!(hidden_note(s.shown_rows(), s.total_rows()), None);
        let html = html_of(&s);
        assert!(!html.contains("pt-more"), "{html}");
    }

    /// 长格子按显示列宽截断（中文按两列算），完整值留在 `title` 里。
    #[test]
    fn long_cells_are_truncated_and_keep_the_full_value() {
        let long = "超长的说明文字".repeat(8);
        let s = sample(&[&["说明"], &[long.as_str()]]);
        let cell = &s.rows()[0][0];
        assert!(cell.truncated, "超长格子要截断");
        assert!(
            display_width(&cell.text) <= CELL_CAP,
            "截断后不得超过上限：{} 列",
            display_width(&cell.text)
        );
        assert_eq!(cell.title(), Some(long.as_str()));
        let html = html_of(&s);
        assert!(html.contains("title="), "截断值要能悬停看全：{html}");
        assert!(html.contains(&long), "title 里是完整原值：{html}");
    }

    /// 短格子不挂 `title`：每个格子都弹提示是噪声。
    #[test]
    fn short_cells_have_no_title() {
        let s = one_row();
        assert!(s.rows()[0].iter().all(|c| c.title().is_none()));
        let html = html_of(&s);
        assert!(!html.contains("title="), "{html}");
    }

    /// 数字、日期、时间右对齐并开等宽数字；文本不右对齐。
    #[test]
    fn numbers_are_right_aligned() {
        assert_eq!(classify_cell("35.2%").kind, Kind::Number);
        assert_eq!(classify_cell("1,234").kind, Kind::Number);
        assert_eq!(classify_cell("2025-07-30 09:70:21").kind, Kind::Number);
        assert_eq!(classify_cell("2025-07-30").kind, Kind::Number);
        assert_eq!(classify_cell("余姚支行").kind, Kind::Text);
        assert_eq!(classify_cell("A12").kind, Kind::Text);
        assert_eq!(classify_cell("").kind, Kind::Empty);
        assert_eq!(classify_cell("   ").kind, Kind::Empty);

        let s = sample(&[&["值"], &["12.5"]]);
        let html = html_of(&s);
        assert!(html.contains("class=\"pt-num\""), "{html}");
        assert!(
            !html.contains("class=\"pt-num\" title"),
            "短值不挂 title：{html}"
        );
    }

    /// 列宽取整列最大值，与行序无关：换个顺序，表宽不许变。
    #[test]
    fn column_widths_do_not_depend_on_row_order() {
        let a = sample(&[&["名称"], &["很长很长很长很长很长"], &["短"]]);
        let b = sample(&[&["名称"], &["短"], &["很长很长很长很长很长"]]);
        assert_eq!(a.widths(), b.widths(), "行序不该改变列宽");

        // 列宽有上界：超长内容不会把表撑到几屏宽。
        let long = "字".repeat(200);
        let wide = sample(&[&["x"], &[long.as_str()]]);
        assert!(wide.widths()[0] <= MAX_COL_CH);
        // 也有下界：列头很短时列不许塌成一条。
        let narrow = sample(&[&["a"], &["b"]]);
        assert!(narrow.widths()[0] >= MIN_COL_CH);
    }

    /// 横滚区与列头语义：可滚动区能拿焦点、列头是 `scope="col"`。
    #[test]
    fn table_is_scrollable_and_semantically_a_table() {
        let html = html_of(&one_row());
        assert!(html.contains("role=\"region\""), "{html}");
        assert!(html.contains("tabindex=\"0\""), "键盘要能滚：{html}");
        assert!(html.contains(SCROLL_LABEL), "{html}");
        assert_eq!(html.matches("scope=\"col\"").count(), 3, "{html}");
        assert!(html.contains("<colgroup>"), "列宽靠 colgroup 定死：{html}");
        assert!(html.contains("pt-cap"), "要有列数与范围说明：{html}");
    }

    /// 可见文案里不许出现「榜单 / 排名 / 打分 / 评分」。
    #[test]
    fn copy_avoids_the_banned_terms() {
        const BANNED: [&str; 4] = ["榜单", "排名", "打分", "评分"];
        for value in [
            ABSENT,
            NO_HEADER,
            HEADER_ONLY,
            EMPTY_CELL_LABEL,
            EMPTY_COLUMN,
            EMPTY_COLUMN_TITLE,
            UNNAMED_COLUMN,
            SCOPE,
            SCROLL_LABEL,
        ] {
            for banned in BANNED {
                assert!(
                    !value.contains(banned),
                    "文案里出现了禁用词「{banned}」：{value}"
                );
            }
        }
        // 计数句也是上屏文案，一起扫。
        for text in [count_text(3, 2, 5), count_text(0, 0, 0)] {
            for banned in BANNED {
                assert!(!text.contains(banned), "{text}");
            }
        }
    }

    /// 样式只许用令牌：颜色/间距不写裸值，也不许编一个 --ink-3 出来。
    #[test]
    fn css_uses_tokens_only() {
        let css = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/style/components/preview-table.css"
        ))
        .expect("读取 preview-table.css 失败");
        assert!(!css.contains("--ink-3"), "没有 --ink-3 这个令牌");
        assert!(!css.contains(": #"), "颜色不许写十六进制：{css}");
        assert!(!css.contains("rgb("), "颜色不许写 rgb()：{css}");
        assert!(css.contains("tabular-nums"), "数字要等宽对齐");
        assert!(css.contains("overflow-x: auto"), "宽表由表自己横滚");
        assert!(css.contains("var(--line)"), "描边要走令牌");
        assert!(
            css.contains("table-layout: fixed"),
            "列宽要定死，不随内容抖动"
        );
    }
}
