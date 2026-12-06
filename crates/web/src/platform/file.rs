//! 本地文件读取：把用户选的 `data.json` 读成字符串。
//!
//! 归 W005 所有。路径只有一条——`<input type="file">` 的 `change` 事件拿到的
//! `FileList` 第一项——所以这里不做一个通用的文件抽象，只做这一件事。
//!
//! 三处取舍：
//!
//! - **只要文本**。上传的是 JSON，`File::text()` 直接给字符串；走 `array_buffer`
//!   再自己解 UTF-8 会在 BOM、截断上多出一层要判的东西。
//! - **名字跟着文本一起回**。页面要显示「你载入的 xxx.json」，名字是数据的一部分；
//!   让调用方回头再读一遍 `input.files()` 就该处理「读到这儿文件已经不在了」。
//! - **native 下给 `Err`**：`cargo test` 里没有文件选择器，也没有可供伪造的
//!   `FileList`。调用方的错误分支正是「读文件失败，请重试」，形状一致。
//!
//! 失败一律塌成 `()`：调用方对三种失败（没选、读不出、不是文本）说的是同一句话。

use crate::platform::dom::HtmlInputElement;

/// 读用户选中的第一个文件的 `(文件名, 全文)`。
pub async fn read_first_text(input: &HtmlInputElement) -> Result<(String, String), ()> {
    #[cfg(target_arch = "wasm32")]
    {
        let file = input.files().and_then(|list| list.get(0)).ok_or(())?;
        let name = file.name();
        let text = wasm_bindgen_futures::JsFuture::from(file.text())
            .await
            .map_err(|_| ())?;
        let text = text.as_string().ok_or(())?;
        Ok((name, text))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = input;
        Err(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 形状钉死：收 `&HtmlInputElement`、给一个 `Result<(名称, 全文), ()>` 的 future。
    ///
    /// `JsValue::NULL` 足以造出元素的壳（`files()` 要等到 poll 才真正被调到，
    /// 而这里不 poll），所以签名改了这行就编译不过。真读文件的路径由
    /// `just verify-ui` 的上传一条走查（wasm 上真跑）。
    #[test]
    fn read_first_text_keeps_its_shape() {
        let input = HtmlInputElement::from(wasm_bindgen::JsValue::NULL);
        drop(read_first_text(&input));
    }
}
