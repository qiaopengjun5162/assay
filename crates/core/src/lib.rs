//! 数验 Assay 的核心库。
//!
//! 分层约定：
//! - **纯函数**（`scoring` / `guard` / `matrix` / `lean` / `drift`）不碰网络和文件，CI 里可全速跑；
//! - **IO 层**（`api` / `aggregate` / `evidence` / `proof` / `export`）显式接收路径与客户端，
//!   便于用固定快照做对比测试；
//! - **解释层**（`explain`）只产出文字，数字由 `guard` 把关，模型不参与取数。
//!
//! 纯判定那一半已经搬到 `assay-judge`（浏览器现场跑判定链要它能编译到 wasm），
//! 本 crate 整体 re-export 回来——`assay_core::checks` / `::scoring` / `::model` …
//! 与 `assay_core::Error` / `::Result` 的路径**一个都没变**，下游 `cli` / `api` 零改动。

pub mod aggregate;
pub mod ai4se_assurance;
pub mod aigc;
pub mod api;
pub mod audit;
pub mod bench_audit;
pub mod bench_validity_audit;
pub mod canary_guard;
pub mod config;
pub mod contamination_audit;
pub mod csv_source;
pub mod data_rights;
pub mod defense_scan_gate;
pub mod detector_gate;
pub mod diff;
pub mod distill_source;
pub mod drift;
pub mod eval;
pub mod eval_rerun_gate;
pub mod evidence;
pub mod explain;
pub mod export;
pub mod field_baseline;
pub mod fixture_source;
pub mod history;
pub mod hzdata_source;
pub mod judge_calibration;
pub mod judge_power;
pub mod leakage_audit;
pub mod lean;
pub mod multi_preference;
pub mod news_source;
pub mod pack;
pub mod pointer_bench;
pub mod proof;
pub mod provenance;
pub mod provgauge_budget;
pub mod row_verify;
pub mod silent_delete_audit;
pub mod single;
pub mod sparse_marker;
pub mod split_overlap;
pub mod stale_verdict;
pub mod toolchain;
pub mod ui;
pub mod util;
pub mod vendor_preflight;
pub mod verifier_gates;

// 纯判定模块与统一错误类型：定义在 `assay-judge`，这里只做 re-export。
// `util` 不在这一行里——它有一半（`parallel_fill` / `now_iso8601`）必须留在本 crate，
// 由 `core::util` 自己 re-export 另一半纯函数，见该文件顶部说明。
pub use assay_judge::{
    admission, bundle, checks, guard, matrix, model, policy, raw_table, redact, scoring, Error,
    Result,
};

pub use model::{CatalogRecord, Dataset};

/// 测试专用的临时目录分配器；不进产物。
#[cfg(test)]
mod testtmp;
