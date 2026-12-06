//! 剪贴板：把一段文本写进系统剪贴板。
//!
//! 写入的**动**由 W005 填（视图层不许再摸 `navigator`）；W071 只做组件层的
//! 成功/失败提示（`ui/copy_button.rs`），不回到这里加第二套写法和第二套错误。
//!
//! 页面上的「复制这一页链接」「复制哈希」「复制命令」都走这里。`navigator.clipboard`
//! 只在**安全上下文**可用（`file://` 打开时没有），所以失败不是异常，是常态之一：
//! 调用方要给一句能照做的事，而不是转圈。
//!
//! 失败分两种，各自有话说，**不塌成一句「复制失败」**：
//!
//! - [`CopyError::Unavailable`]：环境没有剪贴板（非安全上下文、老浏览器）——
//!   换环境或手动选中复制。
//! - [`CopyError::Refused`]：有 API 但这次被拒（用户拒绝、页面失焦、权限策略）——
//!   再点一次。
//!
//! native 下恒为 `Unavailable`：没有 `window` 就没有剪贴板。

use crate::platform::dom::window;

/// 写剪贴板失败的原因。两句话不同，因为下一步动作不同。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CopyError {
    /// 环境没有剪贴板 API（非安全上下文、`file://`、老浏览器）。
    Unavailable,
    /// 有 API，但这次写入被拒（权限策略、用户拒绝、页面失焦）。
    Refused,
}

/// 把 `text` 写进剪贴板。成功返回 `()`。
pub async fn write_text(text: &str) -> Result<(), CopyError> {
    let clipboard = window()
        .map(|w| w.navigator().clipboard())
        .ok_or(CopyError::Unavailable)?;
    let promise = clipboard.write_text(text);
    wasm_bindgen_futures::JsFuture::from(promise)
        .await
        .map(|_| ())
        .map_err(|_| CopyError::Refused)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 两种失败必须能分开：塌成一种的话「换个环境」与「再点一次」就没法分开说。
    #[test]
    fn the_two_failures_are_distinct() {
        assert_ne!(CopyError::Unavailable, CopyError::Refused);
    }

    /// 写函数是 async 且只收 `&str`——签名记错了调用方的 `.await` 就编译不过。
    #[test]
    fn write_text_is_callable_with_a_str() {
        drop(write_text("x"));
    }
}
