//! 数验 Assay 的核心库。
//!
//! 分层约定：
//! - **纯函数**（`scoring` / `guard` / `matrix` / `lean` / `drift`）不碰网络和文件，CI 里可全速跑；
//! - **IO 层**（`api` / `aggregate` / `evidence` / `proof` / `export`）显式接收路径与客户端，
//!   便于用固定快照做对比测试；
//! - **解释层**（`explain`）只产出文字，数字由 `guard` 把关，模型不参与取数。

pub mod admission;
pub mod aggregate;
pub mod aigc;
pub mod api;
pub mod audit;
pub mod bundle;
pub mod checks;
pub mod config;
pub mod csv_source;
pub mod diff;
pub mod drift;
pub mod eval;
pub mod evidence;
pub mod explain;
pub mod export;
pub mod field_baseline;
pub mod fixture_source;
pub mod guard;
pub mod history;
pub mod hzdata_source;
pub mod lean;
pub mod matrix;
pub mod model;
pub mod news_source;
pub mod pack;
pub mod policy;
pub mod proof;
pub mod provenance;
pub mod raw_table;
pub mod redact;
pub mod scoring;
pub mod single;
pub mod toolchain;
pub mod ui;
pub mod util;

pub use model::{CatalogRecord, Dataset};

/// 统一错误类型：给 CLI 用，库内部尽量返回具体错误。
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

/// 测试专用的临时目录分配器；不进产物。
#[cfg(test)]
mod testtmp;
