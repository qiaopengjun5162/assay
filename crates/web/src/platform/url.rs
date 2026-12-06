//! 地址栏读写：当前 hash / href、`set_hash`、`replaceState`。
//!
//! 归 W005 所有。编解码（`decode` / `merge_query`）留在 `state::url` 的纯函数侧，
//! 这里只放**碰浏览器**的那几个出口——纯函数在 native 上能测，摸 `location` 的不能。
//!
//! native 下（组件单测）统一给 `""` 或静默失败：调用方都是「读不到就当没写」，
//! 让它们各自判 `Option` 只会在视图里长出十几种写法。
//!
//! 两条选择都要说清：
//!
//! - **`replaceState` 而不是 `location.hash = …`**：改 hash 会触发 `hashchange` →
//!   重新解析路由 → 视图重建，刚滚到标题的位置又丢了；而且每改一次往历史里塞一条，
//!   按后退只退回上一次筛选，不是退回上一屏。
//! - **写失败不报错**：地址栏没更新不影响这一页渲染，不该因为浏览器拒绝改 URL
//!   就让翻页按钮失效。

use crate::platform::dom::window;

/// 当前 hash，含开头的 `#`。native 下是空串。
pub fn current_hash() -> String {
    window()
        .map(|w| w.location().hash().unwrap_or_default())
        .unwrap_or_default()
}

/// 当前完整地址（含 hash）。native 下是空串——详情页的「复制这一页链接」靠它判空。
pub fn current_href() -> String {
    window()
        .and_then(|w| w.location().href().ok())
        .unwrap_or_default()
}

/// 换 hash。会触发 `hashchange`（路由重解析），所以只给「明确要换视图」的地方用。
pub fn set_hash(hash: &str) {
    if let Some(w) = window() {
        if let Err(e) = w.location().set_hash(hash) {
            super::error::report("set_hash", &e);
        }
    }
}

/// 改写当前历史项的 hash，不触发 `hashchange`、也不新增历史项。
///
/// 失败就算了（见文件头），但仍按「吞掉会看不见」登记到 [`super::error`]。
pub fn replace_hash(hash: &str) {
    let Some(w) = window() else {
        return;
    };
    let Ok(history) = w.history() else {
        return;
    };
    if let Err(e) = history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(hash)) {
        super::error::report("replace_state", &e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// native 下读地址栏必须安静地给空串：视图在这些值上空判，不能 panic。
    #[test]
    fn reads_are_empty_on_native() {
        assert_eq!(current_hash(), "");
        assert_eq!(current_href(), "");
    }

    /// native 下写地址栏是空操作，也不该 panic。
    #[test]
    fn writes_are_noops_on_native() {
        replace_hash("#/");
        set_hash("#/detail/x");
    }
}
