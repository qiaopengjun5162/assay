//! 平台层：全站唯一允许出现 `web_sys::` 的地方。
//!
//! 子模块的归属写在各自文件头；这里只登记名字。

pub mod clipboard;
/// 本机当天（实时判「逾期」的基准日）。全站唯一读系统日期的地方。
pub mod clock;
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
