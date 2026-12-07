//! 用户偏好：主题、密度、动效。
//!
//! 这里只做「读出来 → 交给类型」和「校验过 → 写回去」两件事，落盘细节在
//! `platform::storage`，取值合法性在各自的类型里（主题是 `ui::theme::Mode`）。
//! 分三层写而不是让视图直接调 storage，是为了让「存了什么」只有一个解析点：
//! 视图各解一遍 `"dark"` 与 `"Dark"`，就会出现一处认一处不认。
//!
//! 两条口径：
//!
//! - **读出来的值一律过 `coerce`**。存储里的东西是上一个版本的代码写的，也可能是
//!   人手改的；认不得就当没写（主题回 `Auto`），页面绝不能因为一个字符串起不来。
//! - **没存过 = 默认**，不写「默认值」进存储。这样升级改默认时，没有主动选过的人
//!   会跟着新默认走，而不是被一个旧值钉死。
//!
//! 主题的 DOM 一侧（写 `data-theme`、订阅系统变化）在 `ui::theme`；本模块与
//! `ui::theme` 之间是模块级互相引用，但类型依赖只有 `prefs → theme::Mode` 一条。

use crate::platform::storage;
use crate::ui::theme::Mode;

/// 主题偏好的键（不带前缀，前缀由 `storage` 拼）。
pub const THEME_KEY: &str = "theme";

/// 当前主题偏好。没存过、存取不可用、值非法，一律 `Auto`。
///
/// 缺省是 `Auto` 而不是 `Dark`：默认跟着读者的系统走，是「工具」与「网页」的分界；
/// 产品自己的深色仍然是那一档的落点（见 `ui::theme` 的文件头）。
pub fn theme() -> Mode {
    storage::get(THEME_KEY)
        .as_deref()
        .map_or(Mode::Auto, Mode::coerce)
}

/// 存下主题偏好。给 `false` 表示这次没落盘（无痕窗口、配额满），
/// 当次会话仍然生效——只是刷新后回到默认。
pub fn set_theme(mode: Mode) -> bool {
    storage::set(THEME_KEY, mode.key())
}

/// 清掉主题偏好，回到「没选过」。
/// 现在 `Auto` 也照常落盘（读者主动选「跟随系统」是要记住的），留这个入口给
/// 「恢复默认」用。
pub fn clear_theme() -> bool {
    storage::remove(THEME_KEY)
}

/// 只在测试里趟到的入口显式点名：改名字会在这里当场编译失败。
#[cfg(not(test))]
const _: () = {
    let _ = clear_theme;
    let _ = THEME_KEY;
};

#[cfg(test)]
mod tests {
    use super::*;

    /// native 上没有存储：必须回默认而不是 panic。
    #[test]
    fn theme_falls_back_to_auto_without_storage() {
        assert_eq!(theme(), Mode::Auto, "没有存储时默认必须是跟随系统");
        assert!(!set_theme(Mode::Dark), "没有存储时写要安静地失败");
        assert!(!clear_theme());
    }

    /// 缺省值只能有一处：`theme()` 与 `Mode::coerce` 的空串分支必须同向，
    /// 两处都写「默认」而其中一处改成 `Dark` 时，空存储的行为会分叉。
    #[test]
    fn default_matches_the_coerce_fallback() {
        assert_eq!(Mode::coerce(""), theme());
    }

    /// 偏好层不许自己摸浏览器存储：那样 storage 的降级就被绕过去了。
    ///
    /// 只看测试模块之前的代码：整份源码里这段断言的文案本身也写着这个词。
    #[test]
    fn prefs_go_through_the_storage_module() {
        let src = include_str!("prefs.rs");
        let code = src.split("#[cfg(test)]").next().unwrap_or_default();
        assert!(
            !code.contains("local_storage"),
            "prefs 里不该直接调 local_storage()，那会绕过 storage 的降级"
        );
        for needle in ["storage::get", "storage::set", "storage::remove"] {
            assert!(src.contains(needle), "缺调用 {needle}");
        }
    }
}
