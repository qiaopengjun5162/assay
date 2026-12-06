//! 焦点：送到某个节点、按 id 送、判断焦点是不是还在这棵树里。
//!
//! 归 W005 所有。焦点是「看不见但坏得很响」的一类行为——跳段落只滚不聚焦，
//! 用键盘的人跳完仍从页首继续 Tab，「跳到了这一段」对他们等于没发生。
//!
//! 两处细节都在这里收口，视图不用各记一遍：
//!
//! - **`preventScroll`**（[`focus_without_scroll`]）：位置已经由滚动决定，
//!   再让浏览器按自己的规则重算一次，两段动画会互相打断。
//! - **等一个事件循环**（[`focus_by_id_after_tick`]）：视图是现渲染的，
//!   元素此刻还没进 DOM，立刻聚焦就是个空。
//!
//! native 下全部返回 `false` / 空操作——没有 DOM 可聚焦，但调用方不必判环境。

use wasm_bindgen::JsCast;

use crate::platform::dom::{self, Element, HtmlElement, Node};

/// 把焦点交给节点。节点不可聚焦（没 `tabindex`、被 `disabled`）时给 `false`。
pub fn focus(node: &Node) -> bool {
    let Some(el) = node.dyn_ref::<Element>() else {
        return false;
    };
    el.dyn_ref::<HtmlElement>()
        .is_some_and(|h| h.focus().is_ok())
}

/// 聚焦但**不滚动**。落点元素必须带 `tabindex="-1"`。
pub fn focus_without_scroll(node: &Node) -> bool {
    let Some(el) = node.dyn_ref::<HtmlElement>() else {
        return false;
    };
    let opts = web_sys::FocusOptions::new();
    opts.set_prevent_scroll(true);
    el.focus_with_options(&opts).is_ok()
}

/// 有焦点的元素是否还在 `root` 里（含自身），或者压根没有焦点（在 `body` 上）。
///
/// 「在 `body` 上」算「还算我们的」：那是「焦点被重排销毁」与「从来没落定」的共同样子。
/// 读者点了页面别处的链接时 `active_element` 是那个链接，这时不该把焦点拽回来。
pub fn focus_is_within(root: &Element) -> bool {
    match dom::active_element() {
        Some(active) => dom::contains(root, &active) || dom::node_name(&active) == "BODY",
        None => true,
    }
}

/// 按 id 聚焦，失败给 `false`（id 不存在、元素不可聚焦）。
pub fn focus_by_id(id: &str) -> bool {
    dom::element_by_id(id).is_some_and(|el| focus(&el))
}

/// 等一个事件循环再按 id 聚焦，且**不滚动**——给「刚渲染、还没进 DOM」的落点用。
///
/// 滚到哪由调用方（滚动那一步）决定；聚焦若再按浏览器自己的规则滚一次，
/// 两段动画会互相打断。
pub fn focus_by_id_after_tick(id: &str) {
    let id = id.to_string();
    dom::after_tick(move || {
        if let Some(el) = dom::element_by_id(&id) {
            focus_without_scroll(&el);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// native 下没有 DOM：按 id 聚焦必须安静地失败，不能 panic。
    #[test]
    fn focus_by_id_fails_quietly_on_native() {
        assert!(!focus_by_id("main"));
        focus_by_id_after_tick("main");
    }

    /// 没有焦点时算「还在我们的树里」——重排销毁焦点后要能再搬回去。
    #[test]
    fn no_active_element_reads_as_none() {
        // 有元素的那一半要真 DOM，走 `just verify-ui` 的跳过链接一条；这里钉降级形状。
        assert!(dom::active_element().is_none());
    }
}
