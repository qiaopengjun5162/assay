//! 生成并触发下载（CSV / JSON）。
//!
//! 归 W038 所有。业务层只把**文本 + 文件名 + MIME** 交过来，编字、落盘两件事都在这里：
//! 视图里出现 `web_sys` 就会被分层门禁点名，而下载又是三处（Blob、对象 URL、
//! 临时 `<a>`）一起才成立的——散在调用方就不会有人记得撤销对象 URL。
//!
//! 做法是浏览器唯一不发请求的那条路：`Blob` → `URL.createObjectURL` →
//! 一个带 `download` 的 `<a>` 点一下 → 立刻 `revokeObjectURL`。
//! **不用 data: URL**：一行一行的证据哈希很容易把地址撑到几兆，Chrome 对超长
//! data URL 会截断，而且截断是静默的。
//!
//! 三条口径：
//!
//! - **恒为「另存为」，不导航**：`download` 属性让浏览器交给下载器，当前页的
//!   hash 路由、筛选状态、滚动位置全都不动。用 `location.assign` 会离开页面，
//!   读者点完「导出 JSON」回来得重新筛一遍。
//! - **同步返回、不报告进度**：产物在一兆量级，Blob 建好就完事；这里没有可报的
//!   中间态，硬加一个进度条只会闪一下。失败分两种（见 [`SaveError`]），
//!   各自给一句能照做的话。
//! - **撤销放在点击之后，且失败不掩盖成功**：对象 URL 不撤销就一直占着内存，
//!   但已经触发下载之后再报错，读者也拿得到文件——所以 `revoke` 失败只记日志。
//!
//! native 下恒为 [`SaveError::Unavailable`]：`cargo test` 里没有下载器。

#[cfg(target_arch = "wasm32")]
use crate::platform::dom::document;

/// 落盘失败的原因。两句话不同，因为下一步动作不同。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveError {
    /// 环境没有浏览器下载入口（native、无 `document`）。
    Unavailable,
    /// 有入口，但这次没建起来（Blob / 对象 URL / 点不动）。
    Refused,
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SaveError::Unavailable => f.write_str("这个环境不能下载文件，请在浏览器里打开本页"),
            SaveError::Refused => f.write_str("下载没有发出去，请再点一次"),
        }
    }
}

/// 把一个文本文件交给浏览器下载。
///
/// `body` 由 `domain::export_csv` 生成（这里不改一个字）；`mime` 从
/// `export_csv::Kind::mime` 来，只影响浏览器给的默认打开方式。
pub fn save_text(file_name: &str, body: &str, mime: &str) -> Result<(), SaveError> {
    #[cfg(target_arch = "wasm32")]
    {
        use wasm_bindgen::JsCast;
        use web_sys::BlobPropertyBag;

        let Some(doc) = document() else {
            return Err(SaveError::Unavailable);
        };
        // 名字不合用就先退：`download` 属性拿到空主文件名时，浏览器会按 MIME
        // 自己编一个名字，页面上看不出错，用户只收到一个 `download.csv`。
        if !is_usable_name(file_name) {
            return Err(SaveError::Refused);
        }
        let parts = js_sys::Array::new();
        parts.push(&wasm_bindgen::JsValue::from_str(body));
        let options = BlobPropertyBag::new();
        options.set_type(mime);
        let blob = web_sys::Blob::new_with_str_sequence_and_options(&parts, &options)
            .map_err(|_| SaveError::Refused)?;
        let url =
            web_sys::Url::create_object_url_with_blob(&blob).map_err(|_| SaveError::Refused)?;

        // 锚点不插进文档也能点（Chrome / Safari 都认），但插进去更稳：
        // 某些版本对游离节点的 `click()` 不发下载。插到 body 末尾再立刻移除。
        let anchor = doc
            .create_element("a")
            .map_err(|_| SaveError::Refused)?
            .dyn_into::<web_sys::HtmlAnchorElement>()
            .map_err(|_| SaveError::Refused)?;
        anchor.set_href(&url);
        anchor.set_download(file_name);
        let clicked = doc
            .body()
            .map(|body| body.append_child(&anchor).is_ok())
            .unwrap_or(false)
            .then(|| anchor.click())
            .is_some();
        anchor.remove();
        // 撤销时机不能早于下载器取走数据：`click()` 只是把任务投进队列，
        // 同一帧撤销在 Chrome 上已验证可以，Safari 老版本会拿不到文件。
        // 一次 tick 之后撤销是两边都能跑的折中。
        let url_for_revoke = url;
        crate::platform::dom::after_tick(move || {
            if let Err(e) = web_sys::Url::revoke_object_url(&url_for_revoke) {
                super::error::report("revoke_object_url", &e);
            }
        });
        if clicked {
            Ok(())
        } else {
            Err(SaveError::Refused)
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (body, mime);
        // native 上没有 `document`，也就没有下载器：错误分支的形状与真失败一致。
        // 名字不合用是调用方的错，不是环境：两种失败在这里也分得开。
        if is_usable_name(file_name) {
            Err(SaveError::Unavailable)
        } else {
            Err(SaveError::Refused)
        }
    }
}

/// 当前环境这个文件名会不会被下载成别的样子（扩展名被浏览器按 MIME 覆盖）。
/// 纯判据、native 可测：空名或只剩扩展名的名字交给调用方重新拼。
pub fn is_usable_name(name: &str) -> bool {
    let stem = name.rsplit_once('.').map(|(s, _)| s).unwrap_or("");
    !stem.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 两种失败必须分得开：「换个环境」与「再点一次」是两句不同的话。
    #[test]
    fn the_two_failures_are_distinct() {
        assert_ne!(SaveError::Unavailable, SaveError::Refused);
        assert_ne!(
            SaveError::Unavailable.to_string(),
            SaveError::Refused.to_string()
        );
    }

    /// 签名钉死：同步 `Fn(&str, &str, &str) -> Result<(), SaveError>`。
    /// wasm 上真下载由 `just verify-ui` 的导出一条走查。
    #[test]
    fn save_text_keeps_its_shape() {
        let got = save_text("a.csv", "x", "text/csv");
        assert_eq!(got, Err(SaveError::Unavailable));
        // 名字不合用时是调用方的错，与「这个环境没有下载器」分得开。
        assert_eq!(save_text(".csv", "x", "text/csv"), Err(SaveError::Refused));
    }

    /// 只剩扩展名（`.csv`）的名字会被存成没有主文件名的文件。
    #[test]
    fn a_bare_extension_is_not_a_usable_name() {
        assert!(is_usable_name("assay-2026-12-07-全部.csv"));
        assert!(!is_usable_name(".csv"));
        assert!(!is_usable_name(""));
    }
}
