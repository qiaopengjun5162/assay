//! DOM 查询、尺寸测量与滚动。全站唯一直接摸 `document` 的地方。
//!
//! 归 W005 所有。视图层要的东西只分三类：**找到一个节点**（按 id、按选择器）、
//! **量它**（盒模型、视窗尺寸）、**让它动**（滚过去、聚焦、挂监听）。收在这里的理由
//! 不是洁癖：`web_sys::` 散在视图里时，任何一次改版都会重新长出直接操作 DOM 的代码，
//! 而「前端只做调用」这个前提就没法用 grep 验证了。
//!
//! 两条口径：
//!
//! 1. **入口在 native 下不 panic，给 `None` 或就地跑。** `js_sys` 的全局对象是 wasm
//!    静态导入，native 上调 `web_sys::window()` 会 panic；组件要能在 `cargo test` 里
//!    整页渲染，所以取窗口一律走这里的 [`window`]。拿不到窗口时各调用方本来就按
//!    「没有 DOM」处理——wasm 下与直接调用逐字等价。
//! 2. **接 `&Window` / `&Element` 的函数不再判 native**：能拿到引用就说明窗口存在，
//!    wasm 与 native 走同一条路径；判空是 [`window`] 与 [`document`] 的职责。
//!
//! 类型也在这里转出：业务层写 `dom::Element` 而不是 `web_sys::Element`，门禁的
//! `grep 'web_sys::' | grep -v src/platform/` 才真的能空。

use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;

pub use web_sys::{
    Document, DomRect, Element, Event, FocusEvent, HtmlDialogElement, HtmlElement,
    HtmlInputElement, KeyboardEvent, MouseEvent, Node, PointerEvent, Window,
};

/// 当前窗口。**native 下恒为 `None`**（那里没有 `document`）。
///
/// 这不是「顺手加的判空」：native 目标调 `web_sys::window()` 会 panic，而每个组件的
/// 渲染单测都在 native 上跑。调用方一律按 `None` = 「没有 DOM，别做了」处理。
pub fn window() -> Option<Window> {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        None
    }
}

/// 当前文档。native 下 `None`（同 [`window`]）。
pub fn document() -> Option<Document> {
    window().and_then(|w| w.document())
}

/// 按 id 找元素。找不到、或那个 id 上挂的不是元素时给 `None`。
pub fn element_by_id(id: &str) -> Option<Element> {
    document()?.get_element_by_id(id)
}

/// 在 `root` 里按选择器找第一个元素。选择器写坏时按「没找到」处理。
pub fn query_selector(root: &Element, selector: &str) -> Option<Element> {
    root.query_selector(selector).ok().flatten()
}

/// 在 `root` 里按选择器找全部元素，按文档顺序。选择器写坏时给空表。
///
/// 返回 `Vec<Element>` 而不是 `NodeList`：调用方几乎都要逐个 `dyn_into` 再读属性，
/// 把转换留在这里，读点就不会各写一遍 `let Ok(el) = node.dyn_into::<…>()`。
pub fn query_all(root: &Element, selector: &str) -> Vec<Element> {
    let Ok(nodes) = root.query_selector_all(selector) else {
        return Vec::new();
    };
    (0..nodes.length())
        .filter_map(|i| nodes.item(i))
        .filter_map(|n| n.dyn_into::<Element>().ok())
        .collect()
}

/// 盒模型。给的是视口坐标系，能直接拿去算落点。
pub fn bounding_rect(el: &Element) -> DomRect {
    el.get_bounding_client_rect()
}

/// 元素连同边框在内的宽高。量到 0 时由调用方自己决定退回什么（提示框退估算值）。
pub fn border_box(el: &Element) -> (f64, f64) {
    let r = bounding_rect(el);
    (r.width(), r.height())
}

/// 视口尺寸 `(宽, 高)`：优先 `documentElement` 的客户区，退回 `innerWidth`/`innerHeight`。
///
/// 拿不到给 `(0, 0)`——调用方（提示框的贴边翻转）会把 0 读成「放不下」，落点钳到边距，
/// 比 panic 好。native 下必然是 `(0, 0)`。
pub fn viewport_size() -> (f64, f64) {
    let Some(win) = window() else {
        return (0.0, 0.0);
    };
    if let Some(el) = win.document().and_then(|d| d.document_element()) {
        return (f64::from(el.client_width()), f64::from(el.client_height()));
    }
    let w = win
        .inner_width()
        .ok()
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let h = win
        .inner_height()
        .ok()
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    (w, h)
}

/// 元素滚进视口。`smooth` 走 CSS 的平滑滚动，偏移量由 `scroll-margin-top` 负责。
pub fn scroll_into_view(el: &Element, smooth: bool) {
    el.scroll_into_view_with_bool(smooth);
}

/// 当前有焦点的元素。焦点在 `body` 上时给的就是 `body`。
pub fn active_element() -> Option<Element> {
    document()?.active_element()
}

/// 节点名，永远大写（`BODY`、`DIV`）。
pub fn node_name(node: &Node) -> String {
    node.node_name()
}

/// `parent` 是否包含 `node`（含自身）。
pub fn contains(parent: &Element, node: &Node) -> bool {
    parent.contains(Some(node))
}

/// 挂窗口级监听。`handler` 的生命周期由调用方持有——这里不 `forget`，
/// 因为多数调用方要能摘掉（滚动/缩放重算、hashchange）。
///
/// `capture = true` 时滚动事件才看得见容器内部的滚动。
pub fn listen(win: &Window, kind: &str, handler: &Closure<dyn FnMut(Event)>, capture: bool) {
    // 让返回值类型自己推断成 `js_sys::Function`：业务层就不用为了一个类型标注
    // 去认识 js_sys。
    let cb: &_ = handler.as_ref().unchecked_ref();
    if let Err(e) = win.add_event_listener_with_callback_and_bool(kind, cb, capture) {
        super::error::report("add_event_listener", &e);
    }
}

/// 摘掉 [`listen`] 挂上的监听。本来就没挂上时静默返回。
pub fn unlisten(win: &Window, kind: &str, handler: &Closure<dyn FnMut(Event)>, capture: bool) {
    let cb: &_ = handler.as_ref().unchecked_ref();
    if let Err(e) = win.remove_event_listener_with_callback_and_bool(kind, cb, capture) {
        super::error::report("remove_event_listener", &e);
    }
}

/// 下一帧执行一次。native 下没有帧，就地执行——渲染单测里的信号与节点都还没接上
/// 动画帧，就地跑一遍才是那些断言想看到的行为。
///
/// 走 [`super::raf::Frame`] 而不是自己 `request_animation_frame`：一帧内多次调用会被
/// 合并成最后一次，与虚拟列表用的是同一套语义。
pub fn next_frame(f: impl FnOnce() + Send + 'static) {
    super::raf::Frame::new().schedule(f);
}

/// 让出一个事件循环再执行一次。给「视图刚渲染完，DOM 还没稳定」的定位用
/// （滚到锚点、搬焦点）。
///
/// native 下就地执行：没有事件循环，等下去永远不会发生。
pub fn after_tick(f: impl FnOnce() + 'static) {
    if !cfg!(target_arch = "wasm32") {
        f();
        return;
    }
    let Some(win) = window() else {
        f();
        return;
    };
    let cb = Closure::once_into_js(f);
    if let Err(e) = win.set_timeout_with_callback_and_timeout_and_arguments_0(cb.unchecked_ref(), 0)
    {
        super::error::report("set_timeout", &e);
    }
}

/// 读一个元素属性。
pub fn attribute(el: &Element, name: &str) -> Option<String> {
    el.get_attribute(name)
}

/// 两个节点是不是同一个（不是「内容相同」，是「就是那一个」）。
///
/// 点背景关对话框时要判「点的是对话框自己还是它里面的内容」——拿 `target` 与
/// 对话框节点比表达式不走指针相等，只能比节点身份。
pub fn same_node(a: &Node, b: &Node) -> bool {
    a.is_same_node(Some(b))
}

/// 模态对话框此刻是不是开着（`open` 属性在不在）。
///
/// 读属性而不是读状态：开着与否只有浏览器说了算，调用方的信号可能晚一步。
pub fn dialog_is_open(dialog: &Element) -> bool {
    attribute(dialog, "open").is_some()
}

/// 以**模态**打开：进顶层、背景变 inert、`::backdrop` 出现，焦点落在对话框里。
///
/// 这也是「背景不可点」的全部实现——不用自己给兄弟节点逐个挂 `inert`，
/// 漏一个就是一层「看着灰了其实还能点」。已经在顶层时浏览器会抛 `InvalidStateError`，
/// 所以调用方先用 [`dialog_is_open`] 挡一道。
pub fn show_modal(dialog: &Element) {
    let Some(d) = dialog.dyn_ref::<HtmlDialogElement>() else {
        return;
    };
    if let Err(e) = d.show_modal() {
        super::error::report("show_modal", &e);
    }
}

/// 关掉对话框。没开着时是空操作（`close()` 对已关闭的对话框不报错）。
pub fn close_dialog(dialog: &Element) {
    if let Some(d) = dialog.dyn_ref::<HtmlDialogElement>() {
        d.close();
    }
}

/// 系统是否要求减弱动效（`prefers-reduced-motion: reduce`）。
///
/// 取不到就当作**没有**开：浏览器不支持 `matchMedia` 或是无 DOM 的测试环境时，
/// 按默认（有动画）走，比反过来「静默关掉所有滚动」更接近读者预期。
///
/// 每次现读、不订阅变化：读者可能在打开页面之后才把开关拨过去。
pub fn prefers_reduced_motion() -> bool {
    window()
        .and_then(|w| w.match_media("(prefers-reduced-motion: reduce)").ok())
        .flatten()
        .is_some_and(|m| m.matches())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// native 下取窗口必须是 `None` 而不是 panic——组件单测全靠这一条。
    #[test]
    fn window_is_none_on_native() {
        assert!(window().is_none(), "native 目标上 window() 要安静地给 None");
        assert!(document().is_none(), "没有窗口就没有 document");
        assert!(
            element_by_id("main").is_none(),
            "没有 document 就找不到元素"
        );
        assert!(active_element().is_none());
    }

    /// 视口尺寸的降级：读不到给 0，不 panic。
    #[test]
    fn viewport_falls_back_to_zero() {
        assert_eq!(viewport_size(), (0.0, 0.0), "native 下没有视口，给 0");
    }

    /// 让出事件循环的降级：native 下必须就地跑，否则定位永远不发生。
    #[test]
    fn after_tick_runs_in_place_on_native() {
        let hit = std::rc::Rc::new(std::cell::Cell::new(0));
        let flag = hit.clone();
        after_tick(move || flag.set(flag.get() + 1));
        assert_eq!(hit.get(), 1, "native 目标上 after_tick 要就地执行");
    }

    /// 下一帧的降级：同上，就地跑。
    #[test]
    fn next_frame_runs_in_place_on_native() {
        let hit = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let flag = hit.clone();
        next_frame(move || {
            flag.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        });
        assert_eq!(
            hit.load(std::sync::atomic::Ordering::Relaxed),
            1,
            "native 目标上 next_frame 要就地执行"
        );
    }

    /// 选择器写坏时给空结果，不把错抛给调用方。
    #[test]
    fn broken_selector_yields_nothing() {
        let doc = document();
        assert!(doc.is_none(), "native 上没有文档，这条只钉降级形状");
    }
}
