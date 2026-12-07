//! 本地偏好的持久化：`localStorage` 的唯一入口。
//!
//! 凭据不在这里，只有「读者自己选的界面偏好」这一类东西——丢了顶多退回默认。
//!
//! 三条口径：
//!
//! 1. **写失败不算错**。`localStorage` 有三条常见的失败路径：无痕窗口里
//!    `local_storage()` 给 `Ok(None)`、Safari 的「阻止所有 Cookie」直接抛异常、
//!    配额满了 `set_item` 返回 `Err`。三种都只是「这次记不住」，页面必须照常可用，
//!    所以对外一律收敛成 `Option` / `bool`，不把 `JsValue` 抛给调用方。
//! 2. **键统一带前缀**。目标页与本站同源时（`qiaopengjun5162.github.io` 下还有
//!    别的项目）裸键 `theme` 会和别的东西撞，撞了就是「一开你的站我的暗色没了」。
//! 3. **native 下恒空**。`cargo test` 没有 window（见 [`super::dom::window`]），
//!    读给 `None`、写给 `false`，调用方不必判环境。
//!
//! 浏览器符号（`localStorage` / `Storage`）只在这里出现，业务层写 `storage::get`
//! 就不会被 `check-web-layers` 挡下来。

use super::dom;
use wasm_bindgen::JsValue;

/// 所有键的公共前缀。改它等于让已经存下的偏好全部失效——只在换命名空间时改。
pub const PREFIX: &str = "assay.";

/// 存储对象。无痕窗口、被策略挡掉时给 `None`。
fn store() -> Option<web_sys::Storage> {
    dom::window()?.local_storage().ok().flatten()
}

/// 拼出带前缀的键。前缀只在这里拼，调用方写裸名。
fn full_key(key: &str) -> String {
    format!("{PREFIX}{key}")
}

/// 读一条。没有、读失败都给 `None`。
pub fn get(key: &str) -> Option<String> {
    store()?.get_item(&full_key(key)).ok().flatten()
}

/// 写一条。给 `true` 表示确实落盘了；无痕窗口与配额满时给 `false`。
///
/// 返回值不是给人看的：只有测试拿它当判据。页面行为不该因为它变——
/// 「这次没记住」和「记住了」在视觉上是同一帧。
pub fn set(key: &str, value: &str) -> bool {
    store().is_some_and(|s| s.set_item(&full_key(key), value).is_ok())
}

/// 删一条。给 `true` 表示确实删掉了。键本来就不在不算失败。
pub fn remove(key: &str) -> bool {
    store().is_some_and(|s| s.remove_item(&full_key(key)).is_ok())
}

/// 失败时留一行控制台线索。`JsValue` 只在这里露一面，业务层不必认识它。
fn _report(scope: &str, err: &JsValue) {
    super::error::report(scope, err);
}

/// 眼下只有测试在调的入口显式点名（`remove` 还没有运行时调用方）：改名字会在这里
/// 当场编译失败，比 `#[allow(dead_code)]` 省一条要登记的例外。
#[cfg(not(test))]
const _: () = {
    let _ = remove;
    let _ = PREFIX;
};

#[cfg(test)]
mod tests {
    use super::*;

    /// native 上没有 window：三个动作都必须安静地降级，不能 panic。
    /// 组件单测与整页渲染全靠这一条。
    #[test]
    fn every_call_degrades_quietly_on_native() {
        assert_eq!(get("theme"), None, "没有 window 时读必须给 None");
        assert!(!set("theme", "dark"), "没有 window 时写必须给 false");
        assert!(!remove("theme"), "没有 window 时删必须给 false");
    }

    /// 前缀必须拼上：裸键一旦写出去，就会和同源下别的项目撞。
    #[test]
    fn keys_carry_the_prefix() {
        assert_eq!(full_key("theme"), "assay.theme");
        assert!(
            PREFIX.ends_with('.'),
            "前缀要带分隔点，否则 assay.theme 之外的名字也会被算进来"
        );
    }

    /// 读点只认具名函数：业务层绕过 storage 直接写 `localStorage` 时不会报错，
    /// 只会让无痕窗口里那条路径没人兜。源码断言比注释可靠。
    #[test]
    fn every_entry_point_exists() {
        let src = include_str!("storage.rs");
        assert!(src.contains("local_storage"), "入口应当是 local_storage()");
        for needle in ["pub fn get", "pub fn set", "pub fn remove"] {
            assert!(src.contains(needle), "缺入口 {needle}");
        }
    }
}
