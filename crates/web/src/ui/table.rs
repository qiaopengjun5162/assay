//! 数据表：列定义、排序指示、分页，一套。
//!
//! 归 W026 所有。这张表把三件原本各过各的事收在一处：
//!
//! 1. **列是定义，不是缩进**。渲染时先过一遍 [`Column`] 列表决定格数，
//!    调用方漏给或多给了格子会补成占位 / 截掉，而不是让某一行的列数悄悄和表头对不上；
//! 2. **排序指示挂在列头上**（`aria-sort` + 箭头）。翻页与排序不再各是一个下拉、
//!    一堆按钮，读者点哪一列就按哪一列排，读屏也能听到「当前升序 / 降序」；
//! 3. **分页器是表格的下半截**。页码夹取、空页说明与翻页控件都在这里，
//!    视图只调用 [`DataTable`]，不再直接引 `pager`。
//!
//! 三条几何约束，理由都在「一页 25 行、行高固定」上：
//!
//! - 列宽由 `colgroup` 定死（`table-layout: fixed`），按内容撑开的话换一页就是一次抖动；
//! - 行高固定、数字列 `tabular-nums` 右对齐，翻页时行不会忽高忽低；
//! - 表头 `position: sticky`：读到第 20 行仍然知道每一列是什么。
//!
//! 空页（页码越界、这一批就是空的）不搭一张空表：表体里放一行明文说明，
//! 分页条照旧在下面，读者当场能看见「共几页」并翻回去。
//!
//! 文案口径：可见文案里不出现「榜单 / 排名 / 打分 / 评分」，由单测扫常量守着。

use crate::shell::{fmt_num, scroll_to_id_after_render, set_page_in_hash};
use crate::ui::copy::table as text;
use leptos::prelude::*;

// 分页的状态与算法仍然只有 `pager.rs` 一份实现，这里只是把入口搬到表格边上：
// 视图 import 表格就够了，不会出现「页数算在 A、页码夹在 B」的两套规矩。
pub use crate::pager::{
    bounds, clamp_page, empty_state_notice, load_failed_notice, needs_jump, out_of_range_notice,
    page_count, page_links, slice, PAGE_SIZE,
};

/// 序号列的 id。这一列由表格按全局序号自己填，调用方不用给格子。
pub const COL_NO: &str = "no";

/// 空页时表体里那一行说明。页码越界另有更具体的句子（见 [`out_of_range_notice`]）。
pub const EMPTY_PAGE: &str = text::EMPTY_PAGE;

/// 横滚区的无障碍名称。
pub const SCROLL_LABEL: &str = text::SCROLL_LABEL;

/// 排序箭头（`aria-hidden`，语义由 `aria-sort` 承担）。
pub const GLYPH_ASC: &str = "↑";
pub const GLYPH_DESC: &str = "↓";
pub const GLYPH_IDLE: &str = "↕";

// 列宽（px）。定死的理由见文件头；数值只在这里出现一次。
//
// 三个读数列（样本量 / 空值率 / 停更天数）各占一档固定宽：宽度随内容走的话，
// 换一页就是一列一列地挪，「12.3%」和「9.0%」的小数点永远对不上。
// 这几档之和 + 标签列就是 `views/board-row.css` 里 `.board .dtable` 的 min-width，
// 窄屏靠它触发横滚，而不是把最右一列压扁截掉。
const W_NO: u16 = 48;
const W_SAMPLE: u16 = 72;
const W_RATE: u16 = 96;
const W_LAG: u16 = 84;
const W_TAGS: u16 = 300;

/// 列宽。`Fill` 是唯一的弹性列（名称），其余一律定宽。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColWidth {
    Fixed(u16),
    Fill,
}

impl ColWidth {
    /// 宽度值。`Fill` 给 `auto`：剩下的宽度都归它，`table-layout: fixed` 会照办。
    pub fn css(self) -> String {
        match self {
            Self::Fixed(px) => format!("{px}px"),
            Self::Fill => "auto".to_string(),
        }
    }
}

/// 对齐。数字列右对齐，读的时候小数点能对成一条线。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Start,
    End,
}

impl Align {
    fn class(self) -> &'static str {
        match self {
            Self::Start => "",
            Self::End => "c-num",
        }
    }
}

/// 一列。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Column {
    pub id: &'static str,
    pub label: &'static str,
    pub width: ColWidth,
    pub align: Align,
    /// 可排序时是写进地址栏 `sort=` 的那个键，不可排序是 `None`。
    pub sort: Option<&'static str>,
}

impl Column {
    /// 序号列：定宽、右对齐、不排序。
    pub const fn no() -> Self {
        Self {
            id: COL_NO,
            label: text::COL_NO,
            width: ColWidth::Fixed(W_NO),
            align: Align::End,
            sort: None,
        }
    }

    /// 左对齐的填充列。`sort` 是它的排序键，不需要就传 `None`。
    pub const fn text(id: &'static str, label: &'static str, sort: Option<&'static str>) -> Self {
        Self {
            id,
            label,
            width: ColWidth::Fill,
            align: Align::Start,
            sort,
        }
    }

    /// 定宽的数字列。
    pub const fn number(
        id: &'static str,
        label: &'static str,
        px: u16,
        sort: Option<&'static str>,
    ) -> Self {
        Self {
            id,
            label,
            width: ColWidth::Fixed(px),
            align: Align::End,
            sort,
        }
    }

    /// 定宽的标签列（左对齐，留给一串小标签）。
    pub const fn tags(id: &'static str, label: &'static str, px: u16) -> Self {
        Self {
            id,
            label,
            width: ColWidth::Fixed(px),
            align: Align::Start,
            sort: None,
        }
    }

    pub fn is_no(&self) -> bool {
        self.id == COL_NO
    }
}

// 目录页的列定义。排序键就是地址栏 `sort=` 认的那三个（`select::sort::MODES`）：
// 列头与下拉指向同一套值，点列头不会排出下拉里没有的顺序。
//
// 样本量不给排序键：它只有 0..5 几个值，按它排等于把 500 行切成五堆，
// 堆里还得再找一趟。它挨着空值率是为了让「几行里空了多少」当场读得出来。
pub const BOARD_COLUMNS: &[Column] = &[
    Column::no(),
    Column::text("name", text::COL_NAME, Some("score")),
    Column::number("sample", text::COL_SAMPLE, W_SAMPLE, None),
    Column::number("empty", text::COL_EMPTY, W_RATE, Some("empty")),
    Column::number("lag", text::COL_LAG, W_LAG, Some("lag")),
    Column::tags("chips", text::COL_TAGS, W_TAGS),
];

/// 排序方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortDir {
    Asc,
    Desc,
}

impl SortDir {
    pub fn flip(self) -> Self {
        match self {
            Self::Asc => Self::Desc,
            Self::Desc => Self::Asc,
        }
    }
}

/// 排序状态：按哪一列、哪个方向。
///
/// 是纯值不是信号：表格跟着外层筛选块整体重建，拿信号反而要处理「信号变了但行没重排」。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sort {
    pub key: Option<&'static str>,
    pub dir: SortDir,
}

impl Sort {
    /// 缺省：按事实标记降序。与地址栏缺省一致（不写 `sort=` 即此值）。
    pub const DEFAULT: Sort = Sort {
        key: Some("score"),
        dir: SortDir::Desc,
    };

    pub const fn new(key: &'static str, dir: SortDir) -> Self {
        Self {
            key: Some(key),
            dir,
        }
    }

    /// 点同一列翻方向，点别的列回到降序。
    ///
    /// 「点别的列先降序」不是随手定的：三个可排序列的高值都是「更值得看」的一头
    /// （事实标记高、空值率高、停更久），先给高的一头省掉一次多余的点击。
    pub fn toggle(self, key: &'static str) -> Self {
        if self.key == Some(key) {
            Self {
                key: self.key,
                dir: self.dir.flip(),
            }
        } else {
            Self::new(key, SortDir::Desc)
        }
    }

    /// 这一列当前的方向；不可排序或不是当前列时 `None`。
    pub fn dir_for(self, column: &Column) -> Option<SortDir> {
        match column.sort {
            Some(key) if self.key == Some(key) => Some(self.dir),
            _ => None,
        }
    }

    /// 列头的 `aria-sort`。不可排序的列**不挂这个属性**——挂个 `none` 会让读屏
    /// 以为这一列点得动。
    pub fn aria_sort(self, column: &Column) -> Option<&'static str> {
        column.sort?;
        Some(match self.dir_for(column) {
            Some(SortDir::Asc) => "ascending",
            Some(SortDir::Desc) => "descending",
            None => "none",
        })
    }

    /// 列头上那个箭头。
    pub fn glyph(self, column: &Column) -> &'static str {
        match self.dir_for(column) {
            Some(SortDir::Asc) => GLYPH_ASC,
            Some(SortDir::Desc) => GLYPH_DESC,
            None => GLYPH_IDLE,
        }
    }

    /// 排完序后要不要整段倒过来（升序）。
    pub fn needs_reverse(self) -> bool {
        self.dir == SortDir::Asc
    }
}

/// 这一列要不要调用方给格子。序号列由表格自己填。
pub fn takes_cell(column: &Column) -> bool {
    !column.is_no()
}

/// 一行最多几个格子：列定义里除了序号列之外的数量。
///
/// 调用方按这个数给格子。给少了补「—」，给多了截掉——两个方向都不会让
/// 某一行的列数和表头对不上（对不上的表格，读的人根本不知道哪一格是哪一列）。
pub fn slot_count(columns: &[Column]) -> usize {
    columns.iter().filter(|c| takes_cell(c)).count()
}

/// 把一格格子按列定义摊开：够数的补 `None`，多出来的截掉。
///
/// 泛型是为了能在 native 下用整数测，不必造视图。
pub fn fit<T>(columns: &[Column], cells: Vec<T>) -> Vec<Option<T>> {
    let mut it = cells.into_iter();
    columns
        .iter()
        .map(|c| if takes_cell(c) { it.next() } else { None })
        .collect()
}

/// 这一页第 `i` 行的**全局**序号（从 1 起）。
///
/// 第 2 页第一行是 26 而不是 1：序号是目录里的位置，翻页不重排。
pub fn row_no(total: usize, page: usize, i: usize) -> usize {
    bounds(total, page).0 + i + 1
}

/// 表体空着时那一行说明。页码越界时用更具体的那句（共几页、显示第几页）。
pub fn empty_row_note(page: usize, total: usize) -> String {
    if total == 0 {
        return EMPTY_PAGE.to_string();
    }
    out_of_range_notice(page, total).unwrap_or_else(|| EMPTY_PAGE.to_string())
}

/// 一行：全局序号 + 状态类名 + 各列格子（不含序号列）。
///
/// 状态类名只有 `bad` / `warn` / 空串三种，行左侧的描边靠它——`<tr>` 由表格
/// 自己生成，调用方没法在视图里改它，所以要随行带进来。
pub struct TableRow {
    pub no: usize,
    pub class: &'static str,
    pub cells: Vec<AnyView>,
}

impl TableRow {
    pub fn new(no: usize, class: &'static str, cells: Vec<AnyView>) -> Self {
        Self { no, class, cells }
    }

    /// `<tr>` 的 class：`bad` / `warn` 要拼成 `row bad`，空的时候不留尾空格。
    pub fn class_name(&self) -> String {
        if self.class.is_empty() {
            "row".to_string()
        } else {
            format!("row {}", self.class)
        }
    }

    /// 行内状态点用哪一档：只有 `bad` / `warn` 两级，没有状态就是 `None`。
    ///
    /// 点画在序号格里、不画成一个「新的一列」：状态是这一行的属性，不是一条读数。
    /// 用点而不是整行变色——25 行整片染色时读者看到的是一块地毯，蓝的黄的紫的，
    /// 却分不出「哪几行值得看」（见 `views/board-row.css` 文件头）。
    pub fn status(&self) -> Option<&'static str> {
        match self.class {
            "bad" => Some("bad"),
            "warn" => Some("warn"),
            _ => None,
        }
    }
}

/// 分页条要滚回去的锚点、读屏用的名字、页码写回地址栏的键名。
#[derive(Debug, Clone, Copy)]
pub struct PagerSpec {
    pub anchor: &'static str,
    pub label: &'static str,
    pub query_key: &'static str,
}

impl PagerSpec {
    pub const fn new(anchor: &'static str, label: &'static str, query_key: &'static str) -> Self {
        Self {
            anchor,
            label,
            query_key,
        }
    }
}

/// 分页条：报清「共几条 / 第几页」，再给翻页。
///
/// 一页以内不渲染。没有可翻的时候摆一排灰按钮是纯噪声，而筛选提示那句话
/// 已经写清了条数。
///
/// 条数与页码必须都写出来：分页把 500 行切成 20 屏，读者随时要能回答
/// 「我看到的这段在总量里是哪一截」「现在是第几屏」。只给页码、不给区间，
/// 等于让人自己乘。
///
/// `anchor` 是翻页后要滚回的容器 id：不滚的话读者点「下一页」会停在上一页的末尾，
/// 一屏之内看不到任何新内容，会以为按钮坏了——这是分页最常见的可感知故障。
/// `label` 是给读屏用的导航名：四处列表共用同一套按钮，名字不区分等于让人
/// 不知道自己在翻哪一页。`query_key` 是页码在地址栏里的键名。
pub fn pager_nav(
    total: usize,
    cur: usize,
    page: RwSignal<usize>,
    anchor: &'static str,
    label: &'static str,
    query_key: &'static str,
) -> Option<AnyView> {
    let pages = page_count(total);
    if pages <= 1 {
        return None;
    }
    let (start, end) = bounds(total, cur);
    let go = move |p: usize| {
        page.set(p);
        set_page_in_hash(query_key, p);
        scroll_to_id_after_render(anchor);
    };
    // 首末页的边界先算成 bool：`disabled=cur > 1` 这种写在标签里会让
    // view! 把 `>` 当成标签结束符，编译器报的却是「找不到函数 pages」。
    let (at_first, at_last) = (cur <= 1, cur >= pages);
    let prev = move |_| {
        if !at_first {
            go(cur - 1);
        }
    };
    let next = move |_| {
        if !at_last {
            go(cur + 1);
        }
    };
    let links = page_links(cur, pages)
        .into_iter()
        .map(|link| match link {
            Some(p) => view! {
                <button class=if p == cur { "pgbtn on" } else { "pgbtn" }
                    aria-label=text::page_button_label(p)
                    aria-current=if p == cur { "page" } else { "false" }
                    on:click=move |_| if p != cur { go(p) }>{p.to_string()}</button>
            }
            .into_any(),
            None => view! { <span class="pggap" aria-hidden="true">"…"</span> }.into_any(),
        })
        .collect_view();
    // 页码条收成窗口时，中间那些页只能从这里直达。
    let jump = needs_jump(pages).then(|| {
        let opts = (1..=pages)
            .map(|p| {
                view! {
                    <option value=p.to_string() selected=p == cur>{p.to_string()}</option>
                }
            })
            .collect_view();
        view! {
            <label class="pgjump">
                {text::JUMP_PRE}
                <select aria-label=text::JUMP_LABEL on:change=move |e| {
                    if let Ok(p) = event_target_value(&e).parse::<usize>() {
                        go(p);
                    }
                }>{opts}</select>
                {text::JUMP_SUF}
            </label>
        }
    });
    Some(
        view! {
            <nav class="pager" aria-label=label>
                {/* 翻页是离散动作，读屏用户需要听到「翻到哪了」——视觉用户一眼
                    就能看到页码，听觉用户只有这一行文字。 */}
                <p class="pager-count" role="status">
                    {text::pager_count(
                        &fmt_num(total as u64),
                        &fmt_num(start as u64 + 1),
                        &fmt_num(end as u64),
                        cur,
                        pages,
                    )}
                </p>
                <div class="pager-btns">
                    <button class="pgbtn" aria-label=text::PREV_LABEL disabled=at_first on:click=prev>
                        {text::PREV}
                    </button>
                    {links}
                    <button class="pgbtn" aria-label=text::NEXT_LABEL disabled=at_last on:click=next>
                        {text::NEXT}
                    </button>
                    {jump}
                </div>
            </nav>
        }
        .into_any(),
    )
}

/// 一个列头：可排序的包成按钮，`aria-sort` 只挂在可排序的列上。
fn head_cell(column: &'static Column, sort: Sort, on_sort: Callback<&'static str>) -> AnyView {
    let width = column.width.css();
    let aria = sort.aria_sort(column);
    match column.sort {
        Some(key) => {
            let glyph = sort.glyph(column);
            view! {
                <th scope="col" class=column.align.class() aria-sort=aria style:width=width>
                    <button class="dtable-sort" type="button" on:click=move |_| on_sort.run(key)>
                        {column.label}
                        <span class="dtable-arrow" aria-hidden="true">{glyph}</span>
                    </button>
                </th>
            }
            .into_any()
        }
        None => view! {
            <th scope="col" class=column.align.class() style:width=width.clone()>{column.label}</th>
        }
        .into_any(),
    }
}

/// 一行：按列定义摊开格子，缺的补占位。
///
/// 序号格里还带一个状态点（`.row-dot.bad` / `.row-dot.warn`）：点本身没有文字，
/// 序号格的 `textContent` 仍是纯数字——翻页断言按 `.num` 读数字，点一进来
/// 就会把「485」读成「•485」。
fn body_row(columns: &'static [Column], row: TableRow) -> AnyView {
    let class = row.class_name();
    let dot = row.status();
    let TableRow { no, cells, .. } = row;
    let tds = fit(columns, cells)
        .into_iter()
        .zip(columns.iter())
        .map(|(cell, column)| match cell {
            Some(view) => view! { <td class=column.align.class()>{view}</td> }.into_any(),
            // 序号列由表格自己填：调用方给的格子对不上时也要有个「—」占住，
            // 空 `<td>` 和「这一格没渲染出来」在页面上长得一样。
            None if column.is_no() => view! {
                <td class="c-num c-no num">
                    {dot.map(|d| view! { <span class=format!("row-dot {d}") aria-hidden="true"></span> })}
                    {no.to_string()}
                </td>
            }
            .into_any(),
            None => view! { <td class="c-num c-gap" aria-label=text::CELL_GAP_LABEL>"—"</td> }
                .into_any(),
        })
        .collect_view();
    view! { <tr class=class>{tds}</tr> }.into_any()
}

/// 数据表：表头（可排序、粘性）+ 表体 + 分页条。
///
/// `rows` 是**已经切好的一页**，由 [`slice`] 给出；序号由 [`row_no`] 算好带进来。
#[component]
pub fn DataTable(
    columns: &'static [Column],
    rows: Vec<TableRow>,
    total: usize,
    page: RwSignal<usize>,
    sort: Sort,
    on_sort: Callback<&'static str>,
    /// 给了就渲染分页条；单页列表传 `None`。
    #[prop(optional)]
    pager: Option<PagerSpec>,
    /// 表体空着时的说明。默认按「空一批 / 页码越界」自动选一句。
    #[prop(optional)]
    empty_note: Option<String>,
    #[prop(into, optional)] label: Option<String>,
) -> impl IntoView {
    // 读原始页码：越界说明要用「你要第几页」，夹取之后那个数已经看不出来了。
    // `get_untracked` 是因为组件由外层筛选块整体重建，不是在跟踪上下文里建的。
    let requested = page.get_untracked();
    let cur = clamp_page(requested, total);
    let span = columns.len().to_string();
    let cols = columns
        .iter()
        .map(|c| view! { <col style:width=c.width.css() /> })
        .collect_view();
    let head = columns
        .iter()
        .map(|c| head_cell(c, sort, on_sort))
        .collect_view();

    let note = empty_note.unwrap_or_else(|| empty_row_note(requested, total));
    let body = if rows.is_empty() {
        view! {
            <tr class="dtable-empty">
                <td colspan=span.clone()>{note}</td>
            </tr>
        }
        .into_any()
    } else {
        rows.into_iter()
            .map(|r| body_row(columns, r))
            .collect_view()
            .into_any()
    };
    let nav =
        pager.and_then(|spec| pager_nav(total, cur, page, spec.anchor, spec.label, spec.query_key));
    let label = label.unwrap_or_else(|| SCROLL_LABEL.to_string());

    view! {
        // tabindex=0 是给键盘的：可滚动区不带焦点，用键盘的人根本滚不动它。
        <div class="tablewrap dtable-wrap" role="region" tabindex="0" aria-label=label>
            <table class="dtable">
                <colgroup>{cols}</colgroup>
                <thead>
                    <tr>{head}</tr>
                </thead>
                <tbody>{body}</tbody>
            </table>
        </div>
        {nav}
    }
}

// 编译期引用：组件与几个纯函数在接线之前没有运行时调用方，让 clippy 知道
// 它们不是死代码（同 `ui/preview_table.rs` 的写法，不加 `allow(dead_code)`）。
#[cfg(not(test))]
const _: () = {
    let _ = COL_NO;
    let _ = PAGE_SIZE;
    let _ = slice::<u8>;
    let _ = out_of_range_notice;
    let _ = needs_jump;
    let _ = GLYPH_IDLE;
    let _ = ColWidth::css;
    let _ = Align::class;
    let _ = Column::no;
    let _ = Column::text;
    let _ = Column::number;
    let _ = Column::tags;
    let _ = Column::is_no;
    let _ = BOARD_COLUMNS;
    let _ = SortDir::flip;
    let _ = Sort::DEFAULT;
    let _ = Sort::new;
    let _ = Sort::toggle;
    let _ = Sort::dir_for;
    let _ = Sort::needs_reverse;
    let _ = takes_cell;
    let _ = slot_count;
    let _ = fit::<u8>;
    let _ = row_no;
    let _ = empty_row_note;
    let _ = PagerSpec::new;
    let _ = TableRow::class_name;
    let _ = TableRow::status;
    let _ = empty_state_notice;
    let _ = load_failed_notice;
    let _ = page_count;
    let _ = page_links;
    let _ = DataTable;
};

#[cfg(test)]
mod tests {
    use super::*;

    struct DropExecutor;

    impl leptos::task::CustomExecutor for DropExecutor {
        fn spawn(&self, _f: std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>) {}
        fn spawn_local(
            &self,
            _f: std::pin::Pin<Box<dyn std::future::Future<Output = ()> + 'static>>,
        ) {
        }
        fn poll_local(&self) {}
    }

    fn html_of(rows: Vec<TableRow>, total: usize, page_no: usize) -> String {
        let _ = leptos::task::Executor::init_local_custom_executor(DropExecutor);
        Owner::new().with(|| {
            let page = RwSignal::new(page_no);
            view! {
                <DataTable
                    columns=BOARD_COLUMNS
                    rows=rows
                    total=total
                    page=page
                    sort=Sort::DEFAULT
                    on_sort=Callback::new(|_: &'static str| {})
                    pager=PagerSpec::new("board", "目录分页", "p")
                    label="测试表" />
            }
            .into_view()
            .to_html()
        })
    }

    fn row(no: usize, cells: Vec<AnyView>) -> TableRow {
        TableRow::new(no, "", cells)
    }

    fn cell(text: &str) -> AnyView {
        text.to_string().into_any()
    }

    fn full_row(no: usize) -> TableRow {
        row(
            no,
            vec![cell("名称"), cell("5"), cell("1.0%"), cell("3"), cell("标")],
        )
    }

    /// 验收点：列定义 → 单元格数量的映射是定死的。
    #[test]
    fn every_row_has_one_cell_per_column() {
        // 列定义里有几列，每行就该有几个 `<td>`；序号列由表格自己填。
        assert_eq!(slot_count(BOARD_COLUMNS), BOARD_COLUMNS.len() - 1);
        let html = html_of(vec![full_row(1)], 1, 1);
        assert_eq!(html.matches("<td").count(), BOARD_COLUMNS.len(), "{html}");
    }

    #[test]
    fn missing_cells_are_padded_and_extra_cells_are_dropped() {
        // 给少三个：不够的格子补占位，列数仍然对得上表头。
        let short = html_of(vec![row(1, vec![cell("名称")])], 1, 1);
        assert_eq!(short.matches("<td").count(), BOARD_COLUMNS.len(), "{short}");
        assert_eq!(
            short.matches("c-gap").count(),
            BOARD_COLUMNS.len() - 2,
            "缺的格子要有占位：{short}"
        );
        // 给多两个：多出来的截掉，不会多出没有列名的格子。
        let long = html_of(
            vec![row(
                1,
                vec![
                    cell("a"),
                    cell("b"),
                    cell("c"),
                    cell("d"),
                    cell("e"),
                    cell("f"),
                ],
            )],
            1,
            1,
        );
        assert_eq!(long.matches("<td").count(), BOARD_COLUMNS.len(), "{long}");
        assert!(!long.contains(">f<"), "第 6 格没有列，不该上屏：{long}");
    }

    #[test]
    fn fit_pads_with_none_and_keeps_column_order() {
        let fitted = fit(BOARD_COLUMNS, vec![10, 20, 30, 40, 50]);
        assert_eq!(fitted.len(), BOARD_COLUMNS.len());
        assert_eq!(fitted[0], None, "序号列留给表格自己填");
        assert_eq!(
            fitted[1..],
            [Some(10), Some(20), Some(30), Some(40), Some(50)]
        );
        let short = fit(BOARD_COLUMNS, vec![10]);
        assert_eq!(short.iter().filter(|c| c.is_some()).count(), 1);
        assert_eq!(short[2..].len(), BOARD_COLUMNS.len() - 2);
        assert!(short[2..].iter().all(Option::is_none), "缺的格子要补洞");
    }

    /// 验收点：可排序的列头带 `aria-sort`，不可排序的不带。
    #[test]
    fn aria_sort_is_only_on_sortable_headers() {
        let html = html_of(vec![full_row(1)], 1, 1);
        assert!(html.contains("aria-sort=\"descending\""), "{html}");
        assert_eq!(
            html.matches("aria-sort=").count(),
            BOARD_COLUMNS.iter().filter(|c| c.sort.is_some()).count(),
            "只有可排序的列配 aria-sort：{html}"
        );
    }

    #[test]
    fn sort_toggles_direction_and_resets_on_a_new_column() {
        let s = Sort::DEFAULT;
        assert_eq!(s.toggle("score").dir, SortDir::Asc, "同一列翻方向");
        assert_eq!(s.toggle("empty"), Sort::new("empty", SortDir::Desc));
        assert!(!Sort::DEFAULT.needs_reverse());
        assert!(Sort::new("lag", SortDir::Asc).needs_reverse());
    }

    #[test]
    fn aria_words_follow_the_direction() {
        let score = &BOARD_COLUMNS[1];
        assert_eq!(Sort::DEFAULT.aria_sort(score), Some("descending"));
        let asc = Sort::new("score", SortDir::Asc);
        assert_eq!(asc.aria_sort(score), Some("ascending"));
        let other = Sort::new("lag", SortDir::Desc);
        assert_eq!(other.aria_sort(score), Some("none"), "非当前列是 none");
        assert_eq!(other.aria_sort(&BOARD_COLUMNS[0]), None, "序号列不排序");
        assert_eq!(other.glyph(score), GLYPH_IDLE);
        assert_eq!(asc.glyph(score), GLYPH_ASC);
    }

    #[test]
    fn col_widths_are_fixed_except_the_one_fill_column() {
        let fills = BOARD_COLUMNS
            .iter()
            .filter(|c| c.width == ColWidth::Fill)
            .count();
        assert_eq!(fills, 1, "只允许一个弹性列，否则定宽就没意义");
        assert_eq!(ColWidth::Fixed(W_NO).css(), "48px");
        assert_eq!(ColWidth::Fill.css(), "auto");
    }

    /// 序号是全局位置：第 2 页第一行是 26。
    #[test]
    fn row_numbers_are_global_not_page_local() {
        assert_eq!(row_no(500, 1, 0), 1);
        assert_eq!(row_no(500, 2, 0), 26);
        assert_eq!(row_no(500, 20, 24), 500);
    }

    /// 状态用点标在序号格里，且不许把点混进序号文本——翻页断言按 `.num`
    /// 读数字，点一进来就会把「485」读成「•485」。
    #[test]
    fn status_dot_sits_in_the_number_cell_without_touching_the_number() {
        let bad = html_of(vec![TableRow::new(7, "bad", vec![cell("名")])], 1, 1);
        assert!(bad.contains("row-dot bad"), "坏行要有红点：{bad}");
        let cell_html = bad
            .split("<td class=\"c-num c-no num\">")
            .nth(1)
            .and_then(|s| s.split("</td>").next())
            .expect("序号格");
        // 点的 `<span>` 里一个字都没有：标签剥掉后只剩序号本身。
        let digits: String = cell_html.chars().filter(char::is_ascii_digit).collect();
        assert_eq!(digits, "7", "序号文本不许被点污染：{cell_html}");
        // 没有状态的行不给点：空点比没有点更像出了故障。
        let plain = html_of(vec![row(8, vec![cell("名")])], 1, 1);
        assert!(!plain.contains("row-dot"), "{plain}");
    }

    /// 三个读数列各有一条固定宽，且都右对齐；宽度不能是 `Fill`。
    #[test]
    fn the_three_readings_are_fixed_width_and_right_aligned() {
        let nums: Vec<&Column> = BOARD_COLUMNS
            .iter()
            .filter(|c| matches!(c.id, "sample" | "empty" | "lag"))
            .collect();
        assert_eq!(nums.len(), 3, "样本量 / 空值率 / 停更天数三列都要在");
        for c in nums {
            assert_ne!(c.width, ColWidth::Fill, "{} 列会随内容抽动", c.id);
            assert_eq!(c.align, Align::End, "{} 列要右对齐", c.id);
        }
        // 定宽加起来超过手机宽度，窄屏必须横滚而不是把最右一列压没。
        let fixed: u16 = BOARD_COLUMNS
            .iter()
            .filter_map(|c| match c.width {
                ColWidth::Fixed(px) => Some(px),
                ColWidth::Fill => None,
            })
            .sum();
        assert!(fixed >= 560, "定宽合计 {fixed}px 太窄，标签列会被挤掉");
    }

    /// 空页不搭空表：表体里要有一行说明，且分页条还在。
    #[test]
    fn empty_page_gets_a_note_row_not_an_empty_body() {
        let html = html_of(Vec::new(), 500, 21);
        assert!(html.contains("dtable-empty"), "{html}");
        assert!(html.contains("页码超出范围"), "{html}");
        assert!(html.contains("共 20 页"), "越界要报总页数：{html}");
        assert!(
            html.contains("pager-count"),
            "分页条仍在，读者能翻回去：{html}"
        );
        // 一批就是空的：说明里要有「不代表」这个限定语。
        let none = empty_row_note(1, 0);
        assert!(none.contains("不代表"), "{none}");
    }

    #[test]
    fn table_is_sticky_headed_and_scrollable() {
        let html = html_of(vec![full_row(1)], 1, 1);
        assert!(html.contains("<thead>"), "{html}");
        assert!(html.contains("<colgroup>"), "列宽靠 colgroup 定死：{html}");
        assert!(html.contains("scope=\"col\""), "{html}");
        assert!(html.contains("role=\"region\""), "{html}");
        assert!(html.contains("tabindex=\"0\""), "键盘要能滚：{html}");
        assert_eq!(html.matches("<colgroup>").count(), 1);
        assert_eq!(html.matches("<col ").count(), BOARD_COLUMNS.len());
    }

    /// 可见文案里不许出现「榜单 / 排名 / 打分 / 评分」。
    #[test]
    fn copy_avoids_the_banned_terms() {
        const BANNED: [&str; 4] = ["榜单", "排名", "打分", "评分"];
        for text in [EMPTY_PAGE, SCROLL_LABEL] {
            for banned in BANNED {
                assert!(!text.contains(banned), "文案含禁用词「{banned}」：{text}");
            }
        }
        for text in [empty_row_note(3, 0), empty_row_note(21, 500)] {
            for banned in BANNED {
                assert!(!text.contains(banned), "{text}");
            }
        }
        // 表头也是上屏文案。
        for column in BOARD_COLUMNS {
            for banned in BANNED {
                assert!(!column.label.contains(banned), "{}", column.label);
            }
        }
    }

    /// 样式只许用令牌：颜色不写裸值，也不许编一个 --ink-3 出来；行高固定、数字等宽。
    #[test]
    fn css_uses_tokens_only() {
        let css = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/style/components/table.css"
        ))
        .expect("读取 table.css 失败");
        assert!(!css.contains("--ink-3"), "没有 --ink-3 这个令牌");
        assert!(!css.contains(": #"), "颜色不许写十六进制");
        assert!(!css.contains("rgb("), "颜色不许写 rgb()");
        assert!(css.contains("var(--line)"), "描边要走令牌");
        assert!(css.contains("tabular-nums"), "数字要等宽对齐");
        assert!(
            css.contains("table-layout: fixed"),
            "列宽要定死，不随内容抖动"
        );
        assert!(css.contains("position: sticky"), "表头要粘住");
        assert!(css.contains("line-height"), "行高要写死，翻页不许跳");
    }
}
