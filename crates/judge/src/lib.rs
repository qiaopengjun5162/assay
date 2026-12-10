//! 数验 Assay 的纯判定层。
//!
//! 这个 crate 只装「同样输入必须给同样答案」的代码：字段分类、阈值判定、
//! 问题分、样例表编解码、产物清单闭包、脱敏规则。**没有任何 IO**——不读文件、
//! 不起进程、不连网络、不读环境变量、不读系统时钟。
//!
//! 存在的理由是浏览器：实时模式下页面要现场抓取数据源、现场跑完整条判定链，
//! 而 `assay-core` 带着 `ureq`（阻塞式 HTTP）与 `std::thread`（`parallel_fill`），
//! 两者都编译不到 `wasm32-unknown-unknown`。把纯判定抽出来，`assay-web` 才能
//! 依赖它而不必把 IO 一起拖进 wasm 体积预算。
//!
//! 分层约定（由 `scripts/check-architecture.py` 机器核对）：
//! - `assay-judge` 不依赖任何内部 crate；
//! - `assay-core` / `assay-web` 依赖 `assay-judge`，反向不成立；
//! - 本 crate 内所有模块都在 `PURE_MODULES` 清单里，源码不得出现
//!   `std::fs` / `std::process` / `std::net` / `std::env` / `std::io` / `ureq`。

pub mod admission;
pub mod bundle;
pub mod checks;
pub mod fingerprint;
pub mod guard;
pub mod hzdata;
pub mod matrix;
pub mod measure;
pub mod model;
pub mod policy;
pub mod raw_table;
pub mod redact;
pub mod scoring;
pub mod source;
pub mod util;
pub mod zj;

pub use model::{CatalogRecord, Dataset};

/// 统一错误类型：给 CLI 用，库内部尽量返回具体错误。
///
/// **为什么纯判定 crate 里还留着 `Http` / `Io` 两个变体**：它们在本 crate 内
/// 没有任何构造点（`FORBIDDEN_IN_PURE` 门禁会拦下 `ureq` 与 `std::io`），
/// 留着只是为了让 `assay-core` 能整体 re-export 这一个类型——`assay_core::Error`
/// 的五个变体是 `cli` 退出码与 `api` 错误码的契约（见 `exit_code_for`），
/// 拆成两个错误类型会逼着下游每一个 `?` 都改一遍，而换来的「类型更诚实」
/// 在这里没有对应的 bug 被防住。若将来要拆，必须先有一条 D 条目写清
/// `cli` / `api` 的转换点怎么改。
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("网络请求失败: {0}")]
    Http(String),
    #[error("JSON 解析失败: {0}")]
    Json(#[from] serde_json::Error),
    #[error("IO 失败: {0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Other(String),
    /// 输入本身不可用（跑空了 / 文件里混着坏行 / 快照版本认不得）。
    ///
    /// 与 `Other` 分开，是为了让 CLI 能给出**正确的退出码**：这一档没有结论，
    /// 不该走「结论为不通过」（码 1）——那会让人以为我们看过这批数据并判了它。
    /// 见 main.rs 的 `exit_code_for`。
    #[error("{0}")]
    Unusable(String),
}

pub type Result<T> = std::result::Result<T, Error>;
