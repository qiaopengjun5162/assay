//! 文本选中：复制失败时的兜底。
//!
//! 归 W071 所有。剪贴板写不进去（`file://`、用户拒绝）时，唯一还能当场救回来的
//! 动作是**把原文替读者选中**——他接着按 ⌘C 就还是复制。只印一句「复制失败」的话，
//! 读者还得自己用鼠标去拖一串 64 位哈希，拖到一半松手就是个错误的哈希。
//!
//! 所以失败分两步走，两步都在这里收口：
//!
//! 1. 选中（本模块）；
//! 2. 说清下一步（`ui::copy::copy_button::SELECTED_NOTE`）。
//!
//! 用 `Range` + `selectNodeContents` 而不是 `execCommand('selectAll')`：后者会把整页
//! 都选上；`Range` 只框住一个节点。`removeAllRanges()` 先清再 `addRange()`，是为了
//! 不吃上一次留下的选区——两次失败叠在一起时，旧选区还在，新选区会变成「两个框」。
//!
//! native 下全部返回 `false`：没有 DOM 就没有选区，但调用方不必判环境。

use wasm_bindgen::JsCast;

use crate::platform::dom::{self, Element, Node};

/// 选中 `node` 的全部内容（含它自己的文本）。成功给 `true`。
///
/// 只读不动：节点不在一棵已渲染的树里时，选区设上了也看不见，那种情况返回
/// `false` 让调用方知道「这一步没成」，不至于印一句「已选中」骗人。
pub fn select_contents(node: &Node) -> bool {
    let Some(doc) = dom::document() else {
        return false;
    };
    let Some(win) = dom::window() else {
        return false;
    };
    // 不在文档里（脱离的节点）就没有可见选区。
    if !doc.contains(Some(node)) {
        return false;
    }
    let Ok(range) = doc.create_range() else {
        return false;
    };
    if range.select_node_contents(node).is_err() {
        return false;
    }
    let Some(selection) = win.get_selection().ok().flatten() else {
        return false;
    };
    // 清掉上一次留下的选区：两次失败叠在一起时，旧框还在，新框会变成两个。
    let _ = selection.remove_all_ranges();
    selection.add_range(&range).is_ok()
}

/// 按 id 选中一个元素的内容。找不到元素时 `false`。
///
/// 复制按钮传的是**显示原文的那个节点**的 id，不是按钮自己的：选中的必须是读者
/// 眼里那串哈希，不是按钮上的四个字。
pub fn select_by_id(id: &str) -> bool {
    if id.trim().is_empty() {
        return false;
    }
    let Some(el) = dom::element_by_id(id) else {
        return false;
    };
    // `Element` 本身就是 `Node` 的子类型，按 Node 走。
    let node = el.dyn_ref::<Node>();
    node.is_some_and(select_contents)
}

/// 同一个动作的 Element 版本：调用方手里只有 `Element`（`NodeRef` 的产出）时用。
pub fn select_element(el: &Element) -> bool {
    el.dyn_ref::<Node>().is_some_and(select_contents)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 空 id 不许去查 DOM：`get_element_by_id("")` 在浏览器里是个空转。
    #[test]
    fn an_empty_id_selects_nothing() {
        assert!(!select_by_id(""));
        assert!(!select_by_id("   "));
    }

    /// native 下没有窗口：两个入口都得如实返回 `false`，不能 panic。
    #[test]
    fn native_has_no_selection_but_does_not_panic() {
        assert!(!select_by_id("tl-fact-1"));
    }
}
