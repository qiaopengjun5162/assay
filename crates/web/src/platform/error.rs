//! 浏览器异常的归类与降级：把「拿不到 / 被拒绝」收成一句能进控制台的话。
//!
//! 归 W005 所有。浏览器 API 大量返回 `Result`，而绝大多数失败（摘一个没挂上的监听、
//! `replaceState` 被拒、`setTimeout` 排不上）在页面上没有可说的东西——原来一律写
//! `let _ = …`，等于把线索倒掉。这里给它们留一个出口：仍不改变页面行为，但坏的时候
//! 控制台有一行带着出处。
//!
//! 两条口径：
//!
//! - **只报，不重新抛**：这些失败都不该让翻页、聚焦、滚动停下。
//! - **native 下安静**：`cargo test` 里没有控制台，打出来只是噪声；判据是返回值，
//!   不是日志。所以这里不用 `cfg` 分支——`web_sys::console` 在 native 上不会被调到，
//!   由调用方（[`crate::platform::dom`] 等）先判 `window()`。

/// 报一条浏览器侧失败。`scope` 是出处的短名（`add_event_listener` 这种），
/// 不要写成一句话——同一个 API 的失败要能在控制台里按出处聚在一起。
///
/// native 下是空操作：`console` 是 wasm 静态导入，调了会 panic，而 `cargo test`
/// 里本来也没有控制台可看。判据是返回值，不是日志。
pub fn report(scope: &str, err: &impl std::fmt::Debug) {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::console::error_1(&format!("[{scope}] {err:?}").into());
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (scope, err);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// native 下必须是空操作而不是 panic——所有降级路径都会调到它。
    #[test]
    fn report_is_a_noop_on_native() {
        report("selftest", &"boom");
    }
}
