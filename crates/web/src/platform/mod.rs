//! 平台层：全站唯一允许出现 `web_sys::` 的地方。
//!
//! 子模块的归属写在各自文件头；这里只登记名字。

pub mod clipboard;
pub mod dom;
pub mod download;
pub mod error;
pub mod file;
pub mod focus;
pub mod fonts;
pub mod http;
pub mod keys;
pub mod media;
pub mod raf;
pub mod selection;
pub mod storage;
pub mod sw;
pub mod url;
pub mod view_transition;
