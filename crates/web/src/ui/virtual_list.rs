//! 虚拟滚动：整批数据在同一屏里滚，DOM 里只有视窗那几十行。
//!
//! 归 W034 所有。分页把 500 行切成 20 页之后，「第 3 页和第 7 页的同一列并排看」
//! 要来回点两次、记一次；虚拟滚动把整批放进一个固定高度的框里，滚动就是翻页，
//! 但首屏只铺视窗那一屏，不付 500 个节点的代价。
//!
//! 三件事必须分清楚，混在一起就既不可测也不可改：
//!
//! 1. **几何算在 [`Metrics`]（纯函数）里**：行高、累计偏移、`y → 行号`、视窗区间、
//!    缓冲夹取。同一组输入必须给同一段区间，所以这里不读 DOM、不读信号——量出来的
//!    「真实行高」由组件交给 [`Metrics::set`]。
//! 2. **调度在 `platform::raf`**：滚动事件一帧来好几次，合并成一帧一次。合并策略
//!    与几何无关，放在平台层才能别处复用。
//! 3. **组件只做接线**：把滚动位置读进来、把量到的高度写回去、把焦点搬回去。
//!
//! 三条边界口径，都是「写反了不会报错、只会在某个输入下白屏」的那类：
//!
//! - **最少一行**：视口比一行还矮（\< 一行的 24px）、或者 `count == 1`，区间也必须是
//!   一行，不能是空区间——空区间就是一块白。
//! - **零行才是空**：`count == 0` 给 `0..0`，由调用方渲染空提示，别在几何里塞占位行。
//! - **缓冲两头夹死**：缓冲只是「多铺几行」，在顶部不许出现负行号、在底部不许越界，
//!   否则滚动到两头就是一次 panic 或一次空渲染。
//!
//! 聚焦与滚动的关系：行**不**进 Tab 序列（`tabindex="-1"`），整个列表只有一个 Tab 位。
//! 一百行都能 Tab 的话，想跳过这张表得按一百下；而进入列表之后方向键、PageUp/PageDown、
//! Home/End 都能走，走出一屏时先滚再搬焦点——**先把焦点目标算出来、滚到位、渲染完再
//! 搬**，顺序反了就会搬到一个即将被销毁的节点上，焦点掉回 `body`。
//!
//! 范围说明：这里只到组件层，`views/board.rs` 的表格接线归 W039。行壳给的是
//! 「序号 / 主体 / 尾格」三档轨道，与 `views/board-row.css` 的 `.row` 同形（单测逐段
//! 比对），这样接上去时行高不会从量好的值变成另一套。

use std::ops::Range;

use leptos::html;
use leptos::prelude::*;
use wasm_bindgen::JsCast;

use crate::platform::raf::Frame;

/// 视窗上下各多铺几行。
///
/// 一屏约 20 行，6 行差不多是 1/3 屏：够在快速滚动时垫住下一屏的头几行，不至于滚过去
/// 才铺出内容（那就是白）；再多就是给读不到的像素付渲染。取小不取大——真实滚动的
/// 一帧通常前进不到半屏，6 行已经盖住。
pub const DEFAULT_OVERSCAN: usize = 6;

/// 行高下限（px）。量到 0（`display:none`、还没加载字体）时不能拿它当分母。
pub const MIN_ROW_H: f64 = 8.0;

/// 行高上限（px）。单行超过这个数，多半是量到了整块未加载的图片或一个很高的单元格；
/// 夹住之后滚动条的比例至少还在能用的量级上。
pub const MAX_ROW_H: f64 = 2000.0;

/// 列表的无标题名。读屏进入时念这一句。
pub const LIST_LABEL: &str = "数据行，可上下滚动";

/// 零行时的说明。只说「这一批」——筛空与加载失败是两回事，后者由调用方另给。
pub const EMPTY_SAY: &str = "这一批没有可显示的行";

/// 行高簿：一行一个高度，外加一个统一的初始估计。
///
/// 为什么按行存而不是「一个行高 + 几条例外」：真实行高会来自三个方向（换字号、
/// 展开标签、某个单元格换行），例外会越攒越多，逐行存反而没有额外成本。1000 行是
/// 8KB，比一次重排便宜得多。
///
/// 累计偏移每次现算（`offset_of` 是 O(n)）：1000 行的加法在一帧里做两次，比维护
/// 一份前缀和缓存再处理失效更不容易写错。行数上万再换，那时才值得上树状结构。
#[derive(Clone, Debug)]
pub struct Metrics {
    heights: Vec<f64>,
    fallback: f64,
}

impl Metrics {
    /// 建一本 `total` 行的簿，一律按 `row_h` 估计。估计值先经 [`sanitize_h`] 夹过。
    pub fn new(total: usize, row_h: f64) -> Self {
        let fallback = sanitize_h(row_h);
        Self {
            heights: vec![fallback; total],
            fallback,
        }
    }

    /// 总行数。
    pub fn total(&self) -> usize {
        self.heights.len()
    }

    /// 估计行高。分页大小之类的比例都按它算。
    pub fn fallback(&self) -> f64 {
        self.fallback
    }

    /// 第 `i` 行的高度；越界时给估计值（调用方的行号可能来自上一帧）。
    pub fn height(&self, i: usize) -> f64 {
        self.heights.get(i).copied().unwrap_or(self.fallback)
    }

    /// 量到的 `h` 与现有值差多少（px）。组件用它判断「值不值得写一次信号」——
    /// 每次滚动都写一遍会把 memo 打醒，写一次不差 0.5px 的值等于白重算。
    pub fn diff(&self, i: usize, h: f64) -> f64 {
        (self.height(i) - sanitize_h(h)).abs()
    }

    /// 记下一行量到的高度。返回是否真的变了（越界行直接忽略）。
    ///
    /// 变了就得让视窗重算——这就是「行高变化要能重算」的入口：高度一变，后面所有行的
    /// 偏移与 `y → 行号` 一起变，没有第二条路径去同步。
    pub fn set(&mut self, i: usize, h: f64) -> bool {
        let h = sanitize_h(h);
        let Some(slot) = self.heights.get_mut(i) else {
            return false;
        };
        if (*slot - h).abs() < 0.5 {
            return false;
        }
        *slot = h;
        true
    }

    /// 改总行数，已量的高度按行号保留（同一次筛选里增删数据不会把量好的行高打回估计值）。
    pub fn resize(&mut self, total: usize) {
        self.heights.resize(total, self.fallback);
    }

    /// 整块内容的高度。
    pub fn content_h(&self) -> f64 {
        self.heights.iter().sum()
    }

    /// 第 `i` 行的顶端偏移；`i` 越界时夹到 `[0, total]`——末尾那一行之后就是整块高度，
    /// 底部占位要用它。
    pub fn offset_of(&self, i: usize) -> f64 {
        let end = i.min(self.heights.len());
        self.heights[..end].iter().sum()
    }

    /// `y` 落在第几行。底部之外的 `y` 给最后一行（不是越界），顶部之外的给第一行。
    pub fn index_at(&self, y: f64) -> usize {
        if self.heights.is_empty() {
            return 0;
        }
        let y = sanitize_len(y);
        let mut acc = 0.0;
        for (i, h) in self.heights.iter().enumerate() {
            acc += h;
            if y < acc {
                return i;
            }
        }
        self.heights.len() - 1
    }

    /// 视窗区间：`top` 起的 `viewport_h` 高，上下各加 `overscan` 行再夹进 `[0, total]`。
    ///
    /// 这是整个模块的核心一行，边界都交给 [`clamp_window`]：
    /// 零行给空区间；视口为 0 也给至少一行（否则超短容器是一片白）。
    pub fn window(&self, top: f64, viewport_h: f64, overscan: usize) -> Range<usize> {
        if self.heights.is_empty() {
            return 0..0;
        }
        let top = sanitize_len(top);
        let vh = sanitize_len(viewport_h);
        let first = self.index_at(top);
        // 「可见的最后一行」是 `index_at(底边)`，但底边正好落在某行顶端时那行还没露出来，
        // 仍要算上——所以取到它就收，不再 -1。
        let last = self.index_at(top + vh) + 1;
        clamp_window(first, last, self.heights.len(), overscan)
    }
}

/// 把一段「可见区间」加上缓冲并夹进 `[0, total]`。**纯函数**。
///
/// `first..last` 是可见的半开区间（`last` 不含），返回的是要渲染的区间：两端各加
/// `overscan`，夹在边界内，并保证至少一行。`total == 0` 时给空区间——零行没有任何
/// 行号可夹，硬给 `0..1` 会让调用方渲染出一个不存在的行。
pub fn clamp_window(first: usize, last: usize, total: usize, overscan: usize) -> Range<usize> {
    if total == 0 {
        return 0..0;
    }
    let first = first.min(total - 1);
    let last = last.max(first + 1).min(total);
    let start = first.saturating_sub(overscan);
    let end = last.saturating_add(overscan).min(total);
    start..end
}

/// `scroll_top` 对应的行号。**纯函数**，定高列表的直读映射。
///
/// 变高列表走 [`Metrics::index_at`]；这条留着给「还没量到任何行」的首帧与基准计算，
/// 避免调用方自己写一遍除法再各自处理除零。
pub fn row_at(scroll_top: f64, row_h: f64, total: usize) -> usize {
    if total == 0 {
        return 0;
    }
    let y = sanitize_len(scroll_top);
    let idx = (y / sanitize_h(row_h)).floor();
    (idx as usize).min(total - 1)
}

/// 一屏能放几行（键盘翻页的步长）。至少 1，免得 `PageDown` 原地不动。
pub fn page_rows(viewport_h: f64, row_h: f64) -> usize {
    let n = (sanitize_len(viewport_h) / sanitize_h(row_h)).floor();
    (n as usize).max(1)
}

/// 按一次键之后焦点该在哪一行。认不出来的键返回 `None`（`Tab`、字符键要放过）。
///
/// `at` 越界先夹进范围（焦点行号可能来自上一批数据）；零行时返回 `None`，
/// 因为没有可落的地方。
pub fn step_index(at: usize, total: usize, key: &str, page: usize) -> Option<usize> {
    if total == 0 {
        return None;
    }
    let at = at.min(total - 1);
    let page = page.max(1);
    match key {
        "ArrowDown" => Some((at + 1).min(total - 1)),
        "ArrowUp" => Some(at.saturating_sub(1)),
        "PageDown" => Some(at.saturating_add(page).min(total - 1)),
        "PageUp" => Some(at.saturating_sub(page)),
        "Home" => Some(0),
        "End" => Some(total - 1),
        _ => None,
    }
}

/// 要让第 `index` 行完整露出来，滚动位置该是多少。**纯函数**。
///
/// 已经看得到就不动（`top` 原样返回）：焦点在视窗内左右横跳时，每次都把行顶对齐会把
/// 列表自己拽得一跳一跳。只在上方/下方越界时才滚，且滚到「刚好露出」为止——滚到居中
/// 等于每按一次就翻半屏，读者会找不到刚看的那一行。
pub fn scroll_to_index(m: &Metrics, index: usize, viewport_h: f64, top: f64) -> f64 {
    let top = sanitize_len(top);
    let vh = sanitize_len(viewport_h);
    let head = m.offset_of(index);
    let foot = head + m.height(index);
    if head < top {
        head
    } else if foot > top + vh {
        (foot - vh).max(0.0)
    } else {
        top
    }
}

/// 行高夹进 `[MIN_ROW_H, MAX_ROW_H]`，NaN / 负数一并处理。
fn sanitize_h(h: f64) -> f64 {
    if h.is_finite() {
        h.clamp(MIN_ROW_H, MAX_ROW_H)
    } else {
        MIN_ROW_H
    }
}

/// 长度类输入夹到 `>= 0`：NaN 与负数都当 0。无穷大保留——滚动位置的无穷就是「最底」，
/// 归零会让它在底部滚出一屏顶部内容。
fn sanitize_len(v: f64) -> f64 {
    if v.is_nan() {
        0.0
    } else {
        v.max(0.0)
    }
}

/// 一行外壳。内容由 `render` 给，行号与集合大小由组件给。
fn row_shell(
    index: usize,
    set_size: usize,
    render: &Callback<usize, AnyView>,
    focus: RwSignal<Option<usize>>,
) -> impl IntoView {
    // 首行不要上边框：`.vlist-row` 有上边框做分隔，第一行前面没有行，留着就是一条
    // 悬空的线。判的是**行号**而不是 `:first-child`——滚到中间时渲染出来的第一个
    // 节点是第 300 行，它上面确实有行，这条线要留着。
    let class = if index == 0 {
        "vlist-row first"
    } else {
        "vlist-row"
    };
    view! {
        <div
            class=class
            class:vlist-row-focus=move || focus.get() == Some(index)
            role="listitem"
            tabindex="-1"
            data-index=index.to_string()
            aria-posinset=(index + 1).to_string()
            aria-setsize=set_size.to_string()
        >
            {render.run(index)}
        </div>
    }
}

/// 把视窗内的节点高度量回 [`Metrics`]。只认带 `data-index` 的子孙。
///
/// 每帧全量重量一遍渲染出来的这几十行：比逐行挂 `ResizeObserver` 便宜，也不用管
/// 「哪一行是新的」。差值不到 0.5px 的不写，免得自己把自己叫醒。
fn measure_rows(el: &web_sys::Element, metrics: RwSignal<Metrics>) {
    let Ok(nodes) = el.query_selector_all("[data-index]") else {
        return;
    };
    let mut found: Vec<(usize, f64)> = Vec::with_capacity(nodes.length() as usize);
    for i in 0..nodes.length() {
        let Some(node) = nodes.item(i) else {
            continue;
        };
        let Ok(node) = node.dyn_into::<web_sys::Element>() else {
            continue;
        };
        let Some(idx) = node
            .get_attribute("data-index")
            .and_then(|raw| raw.parse::<usize>().ok())
        else {
            continue;
        };
        let h = node.get_bounding_client_rect().height();
        found.push((idx, h));
    }
    let dirty = metrics.with_untracked(|m| found.iter().any(|(i, h)| m.diff(*i, *h) > 0.5));
    if !dirty {
        return;
    }
    metrics.update(|m| {
        for (i, h) in found {
            m.set(i, h);
        }
    });
}

/// 把焦点搬到第 `index` 行。搬不到就算了——值已经记在信号里，下一帧还会再试。
///
/// 只在两种情况下搬：焦点本来就在这棵树里，或者焦点已经落在 `body` 上。
/// `body` 是「焦点被重排销毁」与「从来没落定」的共同样子；读者点了页面别处的
/// 链接时 `active_element` 是那个链接，这时不该把焦点拽回来。
fn focus_row(el: &web_sys::Element, index: usize) {
    let active = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.active_element());
    let owned = match active {
        Some(active) => {
            let node: &web_sys::Node = active.unchecked_ref();
            el.contains(Some(node)) || active.node_name() == "BODY"
        }
        None => true,
    };
    if !owned {
        return;
    }
    let Ok(Some(node)) = el.query_selector(&format!("[data-index=\"{index}\"]")) else {
        return;
    };
    if let Ok(node) = node.dyn_into::<web_sys::HtmlElement>() {
        let _ = node.focus();
    }
}

/// 虚拟滚动列表。
///
/// `count` 是总行数，`render` 只对传来的行号渲染——行号之外的任何一行都不该在 DOM 里。
/// 容器高度由 `height` 定死（px），滚动由容器自己承担，不带动整页。
#[component]
pub fn VirtualList(
    /// 总行数。
    count: usize,
    /// 首帧行高估计（px）。量到真值之前的所有计算都用它。
    row_height: f64,
    /// 视口高度（px）。
    height: f64,
    /// 渲染一行内容。行壳（角色、行号、Tab 位）由组件给，回调只管格子。
    render: Callback<usize, AnyView>,
    /// 缓冲行数，默认 [`DEFAULT_OVERSCAN`]。
    #[prop(optional)]
    overscan: Option<usize>,
    /// 列表名，默认 [`LIST_LABEL`]。
    #[prop(optional)]
    label: Option<String>,
    /// 初始滚动到第几行，默认 0（从顶部开始）。
    #[prop(optional)]
    start_at: usize,
) -> impl IntoView {
    let overscan = overscan.unwrap_or(DEFAULT_OVERSCAN);
    let height = sanitize_len(height);
    let metrics = RwSignal::new(Metrics::new(count, row_height));
    let top = RwSignal::new(metrics.with_untracked(|m| m.offset_of(start_at)));
    let focus = RwSignal::new(None::<usize>);
    let wrap = NodeRef::<html::Div>::new();
    // 两个槽：一个读滚动位置，一个做渲染后的量高与搬焦点。分开是因为它们在同一次
    // 滚动里各要一次，合并会把「读到位置」与「布局稳定之后」压进同一帧的同一刻。
    let read_frame = Frame::new();
    let paint_frame = Frame::new();
    let label = label.unwrap_or_else(|| LIST_LABEL.to_string());

    let win = Memo::new(move |_| metrics.with(|m| m.window(top.get(), height, overscan)));
    // 行数变了就改簿子（同一次筛选里增删数据）：量好的高度按行号留着。
    Effect::new(move |_| {
        if metrics.with(|m| m.total()) != count {
            metrics.update(|m| m.resize(count));
            top.set(0.0);
        }
    });

    // 渲染之后：量高度，把越出视窗的焦点行搬到新节点上。
    //
    // 顺序要紧：先滚（键处理里已经做了）→ 再渲染 → 这里搬焦点。反过来会搬到一个
    // 已经不在区间里、正在被销毁的节点上，焦点静默掉回 `body`。
    let paint_in = paint_frame.clone();
    Effect::new(move |_| {
        let range = win.get();
        // 焦点行已经不在区间里就先不搬：搬也搬不到，等它滚回来再说。
        let want = focus.get().filter(|w| range.contains(w));
        let Some(el) = wrap.get() else {
            return;
        };
        let metrics_now = metrics;
        let paint = paint_in.clone();
        paint.schedule(move || {
            // 先量高再搬焦点：量高会让行高变化、可能触发一次重排，
            // 反过来做的话焦点会落在即将被重排掉的节点上。
            measure_rows(&el, metrics_now);
            if let Some(want) = want {
                focus_row(&el, want);
            }
        });
    });

    let read = read_frame.clone();
    let paint = paint_frame.clone();
    on_cleanup(move || {
        read.cancel();
        paint.cancel();
    });

    let on_scroll = {
        let read = read_frame.clone();
        move |_| {
            let Some(el) = wrap.get_untracked() else {
                return;
            };
            read.schedule(move || top.set(el.scroll_top() as f64));
        }
    };

    let on_key = {
        move |ev: web_sys::KeyboardEvent| {
            // 用整块的平均行高算一屏：估计值只该管首帧，估得离谱时翻页会一次
            // 跳过头。行高簿里是量过的真值，平均值跟着它走。
            let page = metrics.with_untracked(|m| {
                let avg = m.content_h() / m.total().max(1) as f64;
                page_rows(height, avg)
            });
            let at = focus
                .get_untracked()
                .unwrap_or_else(|| win.get_untracked().start);
            let Some(to) = step_index(at, count, &ev.key(), page) else {
                return;
            };
            ev.prevent_default();
            focus.set(Some(to));
            // 先滚到位，渲染由信号驱动，焦点在 paint 帧里搬。
            let Some(el) = wrap.get_untracked() else {
                return;
            };
            let y =
                metrics.with_untracked(|m| scroll_to_index(m, to, height, el.scroll_top() as f64));
            el.set_scroll_top(y.round() as i32);
            top.set(y);
        }
    };

    let on_focus_in = move |ev: web_sys::FocusEvent| {
        let Some(target) = ev.target() else {
            return;
        };
        let target: &web_sys::Element = target.unchecked_ref();
        if let Some(idx) = target
            .get_attribute("data-index")
            .and_then(|raw| raw.parse::<usize>().ok())
        {
            focus.set(Some(idx));
            return;
        }
        // 焦点落在容器本身（刚 Tab 进来）：搬到视窗第一行，方向键接着就从那里走。
        if let Some(first) = win.get_untracked().next() {
            focus.set(Some(first));
        }
    };

    view! {
        <div
            class="vlist"
            role="list"
            tabindex="0"
            aria-label=label
            node_ref=wrap
            style=format!("height:{height}px")
            on:scroll=on_scroll
            on:keydown=on_key
            on:focusin=on_focus_in
        >
            {move || {
                (count == 0).then(|| view! { <p class="vlist-empty">{EMPTY_SAY}</p> })
            }}
            <div
                class="vlist-track"
                style=move || {
                    let range = win.get();
                    metrics.with(|m| {
                        let head = m.offset_of(range.start);
                        let foot = (m.content_h() - m.offset_of(range.end)).max(0.0);
                        format!("padding-top:{head}px;padding-bottom:{foot}px")
                    })
                }
            >
                {move || {
                    win.get()
                        .map(|i| row_shell(i, count, &render, focus))
                        .collect_view()
                }}
            </div>
        </div>
    }
}

// 组件与几何在接线（W039）之前没有运行时调用方：编译期点名一次，别用 `allow(dead_code)`。
// 组件本体连 props 一起造一遍——`#[component]` 展开出的字段只被视图宏读过，单写函数名
// 不足以让它们算「读过」（同 `ui/segmented.rs` 末尾）。
#[cfg(not(test))]
const _: fn() = || {
    let _ = VirtualList(
        VirtualListProps::builder()
            .count(0)
            .row_height(MIN_ROW_H)
            .height(320.0)
            .render(Callback::new(|_: usize| ().into_any()))
            .build(),
    );
    let _ = DEFAULT_OVERSCAN;
    let _ = MAX_ROW_H;
    let _ = LIST_LABEL;
    let _ = EMPTY_SAY;
    let _ = std::mem::size_of::<Metrics>();
    let _ = Metrics::new;
    let _ = Metrics::total;
    let _ = Metrics::fallback;
    let _ = Metrics::height;
    let _ = Metrics::diff;
    let _ = Metrics::set;
    let _ = Metrics::resize;
    let _ = Metrics::content_h;
    let _ = Metrics::index_at;
    let _ = clamp_window;
    let _ = row_at;
    let _ = page_rows;
    let _ = step_index;
    let _ = scroll_to_index;
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    /// 一屏 20 行、1000 行数据：这是验收里写的规模，所有上限都按它判。
    const ROWS: usize = 1000;
    const ROW_H: f64 = 32.0;
    const VIEW_H: f64 = 640.0;

    /// 上限：可见行数 + 两侧缓冲 + 1（底边那一行常是多出来的半行）。
    /// 这个函数本身就是「DOM 节点上限」的定义，改动要一起改测试。
    fn node_cap(viewport_h: f64, row_h: f64, overscan: usize) -> usize {
        page_rows(viewport_h, row_h) + 2 * overscan + 1
    }

    fn book() -> Metrics {
        Metrics::new(ROWS, ROW_H)
    }

    // ---------- 区间边界 ----------

    /// 零行给空区间：几何里没有占位行，空提示归调用方。
    #[test]
    fn zero_rows_give_an_empty_window() {
        let m = Metrics::new(0, ROW_H);
        assert_eq!(m.window(0.0, VIEW_H, 6), 0..0, "零行必须是空区间");
        assert_eq!(clamp_window(0, 0, 0, 6), 0..0);
        assert_eq!(row_at(500.0, ROW_H, 0), 0);
        assert_eq!(m.index_at(500.0), 0);
        assert_eq!(m.content_h(), 0.0);
    }

    /// 只有一行时，滚到哪儿都只渲染这一行（夹取不许越界）。
    #[test]
    fn single_row_is_clamped_to_one() {
        let m = Metrics::new(1, ROW_H);
        for top in [0.0, 16.0, 5000.0] {
            assert_eq!(m.window(top, VIEW_H, 6), 0..1, "top={top}");
        }
        assert_eq!(
            clamp_window(0, 5, 1, 3),
            0..1,
            "total=1 时缓冲不许造出第 2 行"
        );
    }

    /// 视口比一行还矮（超短容器）：也要铺一行，否则滚到那一行之前是一块白。
    #[test]
    fn short_viewport_still_renders_one_row() {
        let m = book();
        for vh in [0.0, 1.0, ROW_H - 1.0] {
            let w = m.window(0.0, vh, 0);
            assert_eq!(w, 0..1, "视口 {vh}px 也要有一行");
            let w = m.window(0.0, vh, 2);
            assert!(w.len() >= 3, "缓冲给了 2 行，至少该有 1+2 行：{w:?}");
        }
    }

    /// 视口比整块内容还高（超高容器）：全都渲染，缓冲不把区间顶出 `total`。
    #[test]
    fn tall_viewport_renders_everything() {
        let m = Metrics::new(10, ROW_H);
        assert_eq!(m.window(0.0, 10.0 * ROW_H * 3.0, 6), 0..10);
        assert_eq!(m.window(0.0, 10_000.0, 6), 0..10);
    }

    /// 缓冲在两头夹死：顶部不许出现负行号，底部不许越过最后一行。
    #[test]
    fn overscan_is_clamped_at_both_ends() {
        let m = book();
        let head = m.window(0.0, VIEW_H, 6);
        assert_eq!(head.start, 0, "顶部没有上一行，起点必须是 0");
        let tail_top = m.content_h() - VIEW_H;
        let tail = m.window(tail_top, VIEW_H, 6);
        assert_eq!(tail.end, ROWS, "底部不许越界");
        assert!(tail.contains(&(ROWS - 1)));
        // 缓冲比整块还大时也只到两头为止。
        assert_eq!(clamp_window(0, ROWS, ROWS, 9999), 0..ROWS);
    }

    /// 负的 / NaN 滚动位置当 0：触控板回弹与 iOS 的橡皮筋会给负数。
    #[test]
    fn bad_scroll_positions_fall_back_to_zero() {
        let m = book();
        assert_eq!(m.window(-400.0, VIEW_H, 0).start, 0);
        assert_eq!(m.window(f64::NAN, VIEW_H, 0).start, 0);
        assert_eq!(row_at(f64::NAN, ROW_H, ROWS), 0);
        assert_eq!(row_at(-99.0, ROW_H, ROWS), 0);
        assert_eq!(
            m.window(f64::INFINITY, VIEW_H, 0).start,
            ROWS - 1,
            "无穷大滚到底，不是回到顶部"
        );
    }

    /// 行高非法（0 / 负 / NaN）也要能算，不能除零。
    #[test]
    fn illegal_row_height_is_clamped() {
        for h in [0.0, -4.0, f64::NAN] {
            let m = Metrics::new(50, h);
            assert_eq!(m.fallback(), MIN_ROW_H, "行高 {h} 要夹到下限");
            assert_eq!(m.window(0.0, 100.0, 0).start, 0);
        }
        let m = Metrics::new(1, 99_999.0);
        assert_eq!(m.height(0), MAX_ROW_H, "离谱的高度要夹到上限");
    }

    // ---------- 上限 ----------

    /// 验收点：1000 行、任意滚动位置，渲染节点数都不许超过「可见 + 缓冲」。
    #[test]
    fn rendered_span_never_exceeds_visible_plus_buffer() {
        let m = book();
        let cap = node_cap(VIEW_H, ROW_H, DEFAULT_OVERSCAN);
        assert_eq!(cap, 20 + 12 + 1, "上限口径：20 可见 + 双侧缓冲 + 1");
        let mut top = 0.0;
        while top < m.content_h() {
            let w = m.window(top, VIEW_H, DEFAULT_OVERSCAN);
            assert!(
                w.len() <= cap,
                "top={top} 铺了 {} 行，超过上限 {cap}",
                w.len()
            );
            assert!(w.end <= ROWS);
            top += 7.0;
        }
    }

    /// 缓冲取 0 时只剩可见行，且仍然至少一行。
    #[test]
    fn zero_overscan_shows_only_the_visible_rows() {
        let m = book();
        let w = m.window(0.0, VIEW_H, 0);
        // 640 / 32 = 20 行整，底边正好压在第 21 行的顶端——那行露了 0 像素，
        // 但滚动一点点它就出现了，留着比到时候再铺少一次白。
        assert_eq!(w, 0..21, "只有可见行，不多铺一行缓冲");
    }

    // ---------- 位置映射 ----------

    /// 行号映射：左闭右开，边界落在行顶时归下一行。
    #[test]
    fn row_mapping_is_half_open() {
        assert_eq!(row_at(0.0, ROW_H, ROWS), 0);
        assert_eq!(row_at(ROW_H - 0.1, ROW_H, ROWS), 0);
        assert_eq!(row_at(ROW_H, ROW_H, ROWS), 1);
        assert_eq!(row_at(ROW_H * 10.0 + 5.0, ROW_H, ROWS), 10);
        assert_eq!(row_at(1e9, ROW_H, ROWS), ROWS - 1, "底部之外给最后一行");
    }

    /// 区间与映射同源：区间里的第一行就是顶边所在的行。
    #[test]
    fn window_starts_at_the_row_under_the_top_edge() {
        let m = book();
        // 顶部给 10 行缓冲，起点回退到 0；视口内的第一行是第 10 行。
        let w = m.window(ROW_H * 10.0, VIEW_H, 10);
        assert_eq!(w.start, 0);
        assert!(w.contains(&10), "顶边所在行必须在区间里：{w:?}");
        let w = m.window(ROW_H * 10.0, VIEW_H, 0);
        assert_eq!(w.start, 10);
    }

    // ---------- 行高变化 ----------

    /// 行高变了，窗口要跟着变：同一位置原来能看 20 行，第 0 行撑高之后只能看更少。
    #[test]
    fn measured_heights_shrink_the_window() {
        let mut m = book();
        let before = m.window(0.0, VIEW_H, 0);
        assert!(m.set(0, 320.0), "第一次量到要算变化");
        let after = m.window(0.0, VIEW_H, 0);
        assert!(
            after.len() < before.len(),
            "首行撑到 320px 之后还铺 {} 行，等于没重算",
            after.len()
        );
        assert_eq!(m.offset_of(1), 320.0, "偏移要跟着行高走");
        assert_eq!(
            m.index_at(400.0),
            3,
            "第 0 行占掉 320px 之后，400 落在第 3 行"
        );
    }

    /// 同值不写（差值小于半像素），免得每帧都打醒 memo。
    #[test]
    fn tiny_measurement_noise_is_ignored() {
        let mut m = book();
        assert!(!m.set(0, ROW_H + 0.2), "0.2px 的抖动不该算变化");
        assert!(m.set(0, ROW_H + 2.0), "2px 的变化要算");
        assert!(!m.set(0, ROW_H + 2.1), "贴合当前值之后又不算");
        assert!(!m.set(9999, 40.0), "越界行忽略");
    }

    /// 行数变化时保留已量的高度，多出来的行回落到估计值。
    #[test]
    fn resize_keeps_measured_heights() {
        let mut m = Metrics::new(5, ROW_H);
        m.set(2, 100.0);
        m.resize(8);
        assert_eq!(m.total(), 8);
        assert_eq!(m.height(2), 100.0, "量过的行要留着");
        assert_eq!(m.height(7), ROW_H, "新行用估计值");
        m.resize(3);
        assert_eq!(m.total(), 3);
        assert_eq!(m.offset_of(99), m.content_h(), "越界偏移夹到整块高度");
    }

    // ---------- 键盘 ----------

    /// 上下键各走一行，两端停住；翻页走一屏；Home/End 去两头。
    #[test]
    fn arrow_keys_step_and_stop_at_edges() {
        assert_eq!(step_index(0, ROWS, "ArrowDown", 20), Some(1));
        assert_eq!(step_index(5, ROWS, "ArrowUp", 20), Some(4));
        assert_eq!(step_index(0, ROWS, "ArrowUp", 20), Some(0), "顶部停住");
        assert_eq!(
            step_index(ROWS - 1, ROWS, "ArrowDown", 20),
            Some(ROWS - 1),
            "底部停住"
        );
        assert_eq!(step_index(0, ROWS, "PageDown", 20), Some(20));
        assert_eq!(step_index(ROWS - 1, ROWS, "PageUp", 20), Some(ROWS - 21));
        assert_eq!(step_index(30, ROWS, "Home", 20), Some(0));
        assert_eq!(step_index(30, ROWS, "End", 20), Some(ROWS - 1));
    }

    /// 不认的键放过（`Tab` 要能出列表），零行时没有落点。
    #[test]
    fn unrelated_keys_and_empty_lists_are_left_alone() {
        assert_eq!(step_index(3, ROWS, "Tab", 20), None);
        assert_eq!(step_index(3, ROWS, "a", 20), None);
        assert_eq!(step_index(3, 0, "ArrowDown", 20), None);
    }

    /// 焦点行号越界（来自上一批数据）先夹进范围，不 panic。
    #[test]
    fn out_of_range_focus_is_clamped() {
        assert_eq!(step_index(99_999, ROWS, "ArrowDown", 20), Some(ROWS - 1));
        assert_eq!(step_index(99_999, ROWS, "Home", 20), Some(0));
        assert_eq!(step_index(99_999, ROWS, "PageUp", 20), Some(ROWS - 21));
    }

    /// 翻页步长遇到 0 视口也不许是 0（否则 PageDown 原地不动）。
    #[test]
    fn page_size_is_never_zero() {
        assert_eq!(page_rows(0.0, ROW_H), 1);
        assert_eq!(page_rows(VIEW_H, ROW_H), 20);
        assert_eq!(page_rows(f64::NAN, 0.0), 1);
    }

    /// 焦点已经有半行露在外面时不动：每次按键都重新对齐会把列表拽得一跳一跳。
    #[test]
    fn scroll_keeps_a_visible_row_still() {
        let m = book();
        let top = 33.0; // 第 1 行在第 1–33px，视口 33–673
        assert_eq!(scroll_to_index(&m, 2, VIEW_H, top), top, "看得见就别动");
    }

    /// 越出上边就贴到行顶；越出下边就滚到「刚好露完」。
    #[test]
    fn scroll_brings_offscreen_rows_back() {
        let m = book();
        let top = 32.0 * 40.0;
        assert_eq!(
            scroll_to_index(&m, 10, VIEW_H, top),
            320.0,
            "上方越界贴到行顶"
        );
        let top = 0.0;
        let want = scroll_to_index(&m, 30, VIEW_H, top);
        let foot = m.offset_of(30) + m.height(30);
        assert_eq!(want, foot - VIEW_H, "下方越界只滚到刚好露完");
        assert!((want + VIEW_H - foot).abs() < 0.001, "行底正好贴着视口底");
    }

    /// 视口为 0 时也要给出一个落点，不能把 `top` 原样吐回来（否则永远不滚）。
    #[test]
    fn zero_viewport_still_scrolls_to_the_row() {
        let m = book();
        assert_eq!(scroll_to_index(&m, 5, 0.0, 0.0), m.offset_of(5) + ROW_H);
    }

    // ---------- 渲染 ----------

    /// `to_html` 走字符串渲染，不起浏览器；executor 接住就丢。
    struct DropExecutor;

    impl leptos::task::CustomExecutor for DropExecutor {
        fn spawn(&self, _f: std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>) {}
        fn spawn_local(&self, _f: std::pin::Pin<Box<dyn std::future::Future<Output = ()>>>) {}
        fn poll_local(&self) {}
    }

    fn html<V: IntoView + 'static>(f: impl FnOnce() -> V) -> String {
        let _ = leptos::task::Executor::init_local_custom_executor(DropExecutor);
        Owner::new().with(|| f().into_view().to_html())
    }

    fn list(count: usize, start_at: usize) -> String {
        html(move || {
            VirtualList(
                VirtualListProps::builder()
                    .count(count)
                    .row_height(ROW_H)
                    .height(VIEW_H)
                    .start_at(start_at)
                    .render(Callback::new(|i: usize| {
                        view! { <span class="cell">{i.to_string()}</span> }.into_any()
                    }))
                    .build(),
            )
        })
    }

    /// 验收点：1000 行的列表上屏时，DOM 里只有视窗那几十个行节点。
    #[test]
    fn thousand_rows_render_only_the_window() {
        let out = list(ROWS, 0);
        let rows = out.matches("class=\"vlist-row").count();
        let cap = node_cap(VIEW_H, ROW_H, DEFAULT_OVERSCAN);
        assert!(rows > 0, "一行都没铺：{out}");
        assert!(
            rows <= cap,
            "铺了 {rows} 行，超过上限 {cap}：1000 行会全实例化"
        );
        assert!(out.contains("data-index=\"0\""));
        assert!(out.contains("aria-setsize=\"1000\""), "读屏要知道总数");
        assert!(out.contains("aria-posinset=\"13\""), "行号要念出来");
    }

    /// 初始位置能落在中间，不必先铺再跳。
    #[test]
    fn start_at_opens_mid_list() {
        let out = list(ROWS, 300);
        assert!(out.contains("data-index=\"300\""), "{out}");
        assert!(
            !out.contains("data-index=\"0\""),
            "从 300 行起不该有第 0 行"
        );
        // 300 行是视窗的起点，它的上方缓冲 6 行：占位按首个渲染行（294）算。
        assert!(out.contains("padding-top:9408px"), "上方占位要撑住：{out}");
        assert!(!out.contains("padding-bottom:0px"), "下方也要留占位");
    }

    /// 零行给空提示，不给一条空轨道。
    #[test]
    fn empty_list_gets_a_note() {
        let out = list(0, 0);
        assert!(out.contains("vlist-empty"), "{out}");
        assert!(out.contains(EMPTY_SAY));
        assert!(!out.contains("vlist-row"), "零行不许铺行节点");
    }

    /// 键盘能进：容器一个 Tab 位；行不进 Tab 序列（否则 Tab 一下就被几十行拦住）。
    #[test]
    fn container_is_the_only_tab_stop() {
        let out = list(40, 0);
        assert!(out.contains("tabindex=\"0\""), "容器要能 Tab 进来");
        // 属性顺序不稳定，按 role 数行、按同样的条数对 `tabindex` 计数。
        let rows = out.matches("role=\"listitem\"").count();
        assert!(rows > 0, "{out}");
        assert_eq!(
            out.matches("tabindex=\"-1\"").count(),
            rows,
            "每一行都要退出 Tab 序列"
        );
        assert_eq!(
            out.matches("tabindex=\"0\"").count(),
            1,
            "整张表只有一个 Tab 位"
        );
        assert!(out.contains("role=\"list\""), "{out}");
        assert!(out.contains("role=\"listitem\""));
        assert!(out.contains("aria-label=\""), "列表要有名字");
    }

    /// 标记确实接上了纯函数与帧调度：名字写错时纯函数全绿、页面却不动。
    #[test]
    fn markup_wires_the_pieces() {
        const SRC: &str = include_str!("virtual_list.rs");
        for needle in [
            "on:scroll=",
            "on:keydown=",
            "on:focusin=",
            "style=move ||",
            "read_frame",
            "paint_frame",
            "scroll_to_index",
            "step_index",
            "metrics.update",
        ] {
            assert!(SRC.contains(needle), "接线里缺 {needle}");
        }
        // 帧调度必须是合并的那一个实现，不许在组件里另起 requestAnimationFrame。
        // 只看测试之前的部分：这段断言自己就写着那个名字。
        let body = SRC.split("#[cfg(test)]").next().unwrap_or_default();
        assert!(
            !body.contains("request_animation_frame"),
            "组件里别自己排帧"
        );
    }

    /// 文案不许出现「榜单 / 排名 / 打分 / 评分」，这是默认口径。
    #[test]
    fn copy_avoids_the_four_banned_words() {
        for text in [LIST_LABEL, EMPTY_SAY] {
            for banned in ["榜单", "排名", "打分", "评分"] {
                assert!(!text.contains(banned), "{text} 里出现了 {banned}");
            }
        }
    }

    // ---------- 样式 ----------

    fn css() -> String {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("style/components/virtual.css");
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("读不到 {}：{e}", path.display()))
    }

    /// 令牌表：名 → 值。只认颜色/间距/字体这些本文件真会用到的文件。
    fn token_names() -> Vec<String> {
        let mut names = Vec::new();
        for f in [
            "tokens/color.css",
            "tokens/space.css",
            "tokens/type.css",
            "tokens/elevation.css",
            "tokens/motion.css",
        ] {
            let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("style").join(f);
            let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{f}: {e}"));
            for line in text.lines() {
                if let Some(rest) = line.trim().strip_prefix("--") {
                    if let Some((name, _)) = rest.split_once(':') {
                        names.push(format!("--{}", name.trim()));
                    }
                }
            }
        }
        names
    }

    /// 颜色与间距只用令牌：不许写字面色值，也不许编一个不存在的变量名。
    #[test]
    fn css_uses_tokens_only() {
        let css = css();
        for line in css.lines() {
            let code = line.split("/*").next().unwrap_or_default();
            let Some((_, value)) = code.split_once(':') else {
                continue;
            };
            let value = value.trim().trim_end_matches(';');
            if value.is_empty() || code.trim_start().starts_with('@') || !code.contains(':') {
                continue;
            }
            assert!(
                !value.contains('#') && !value.contains("rgb("),
                "写了字面色值：{line}"
            );
        }
        let names = token_names();
        for var in css.match_indices("var(--") {
            let rest = &css[var.0 + 4..];
            let name = &rest[..rest.find(')').unwrap_or(rest.len())];
            assert!(
                names.iter().any(|n| n == name),
                "用了不存在的令牌 {name}：先确认再写，别现编"
            );
        }
    }

    /// 行壳的三档轨道必须与真实行 `.row` 同形：接上去时行高才不跳。
    #[test]
    fn row_tracks_match_the_real_board_row() {
        let real = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("style/views/board-row.css"),
        )
        .expect("读不到 board-row.css");
        let tracks = |text: &str, selector: &str| -> Vec<String> {
            let at = text
                .find(&format!("\n{selector} {{"))
                .unwrap_or_else(|| panic!("没有 {selector} 的规则"));
            let body = &text[at..];
            let decl = body
                .split("grid-template-columns:")
                .nth(1)
                .unwrap_or_else(|| panic!("{selector} 没有轨道定义"));
            decl.split(';')
                .next()
                .unwrap_or_default()
                .split_whitespace()
                .map(str::to_string)
                .collect()
        };
        assert_eq!(
            tracks(&css(), ".vlist-row"),
            tracks(&real, ".row"),
            "虚拟行的轨道与真实行不同，接上去会横移"
        );
    }

    /// 样式表必须进样式入口，否则写了等于没写。
    #[test]
    fn stylesheet_is_imported() {
        let main =
            std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("style/main.css"))
                .expect("读不到 main.css");
        assert!(
            main.contains("@import \"./components/virtual.css\";"),
            "virtual.css 没进 main.css"
        );
    }

    /// 滚动区必须自己吃掉滚动、带焦点环、行不许被压缩。
    #[test]
    fn css_keeps_the_scroller_sane() {
        let css = css();
        for needle in [
            "overflow-y: auto",
            "overscroll-behavior: contain",
            "scrollbar-gutter: stable",
            ":focus-visible",
            "var(--ring)",
            "flex-shrink: 0",
        ] {
            assert!(css.contains(needle), "样式里缺 {needle}");
        }
    }
}
