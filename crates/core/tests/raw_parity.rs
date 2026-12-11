//! D20：`rows()` 与 `rows_from_raw()` 必须同源。
//!
//! 证明要针对**已存证的原始字节**，所以「体检用的表格」和「快照解析出的表格」
//! 不能是两条各写各的路径。这里把两个入口分别接到生产代码 `audit::audit` 上，
//! 各产出一份 `items.jsonl`，要求两份 `Dataset` 序列化后**逐字节相同**。
//!
//! ## 怎么造「两种入口」
//!
//! [`Entry`] 是一个只改取表方式的 `CatalogSource` 外壳：
//! - `via_snapshot = false`：`rows()` 直接调真实源的 `rows()`；
//! - `via_snapshot = true` ：`rows()` 先 `preview_raw()` 再 `rows_from_raw()`，
//!   模拟「只拿得到存证字节」的场景。
//!
//! 其余方法（目录 / meta / declared）原样转发，所以两份 Dataset 的差异只可能来自
//! 取表路径。`audit` 是生产代码，Dataset 的每个字段都由它填，不是测试里手搓的。
//!
//! ## 自证「改一个解析分支必须红」
//!
//! 临时把 `crates/judge/src/raw_table.rs` 里 `encode` 的
//! `table.iter().skip(1)` 改成 `skip(2)`（快照丢掉第一条数据行），再跑
//! `cargo nextest run -p assay-core --test raw_parity`：下面的
//! `assert_eq!(direct, snapshot)` 会立刻红。改回来即绿。这条实验实际做过一次，
//! 结果写进了交付说明——它不是纸面声明。

use assay_core::api::{CatalogSource, DatasetMeta, DeclaredOrigin, SourceKind};
use assay_core::audit::{audit, AuditOptions};
use assay_core::fixture_source::FixtureSource;
use assay_core::model::{CatalogRecord, Dataset};
use assay_core::news_source::NewsSource;
use assay_core::Result;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    // CARGO_MANIFEST_DIR = crates/core
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("仓库根目录")
}

/// 只改「取表入口」的外壳：其余方法全部转发给真实源。
struct Entry<'a> {
    inner: &'a dyn CatalogSource,
    via_snapshot: bool,
    /// 记录快照分支真的被走了几次。
    ///
    /// 没有这个计数，`via_snapshot` 被谁改坏（例如 `rows()` 忘了看这个开关）时，
    /// 两个入口会走同一条路、结果当然相同——测试照样绿，但什么也没证。
    /// 这类「两路退化成一路」正是本项目最怕的假绿。
    snapshot_calls: std::sync::atomic::AtomicUsize,
}

impl<'a> Entry<'a> {
    fn new(inner: &'a dyn CatalogSource, via_snapshot: bool) -> Self {
        Self {
            inner,
            via_snapshot,
            snapshot_calls: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    /// 快照分支被走了几次（只读）。
    fn snapshot_calls(&self) -> usize {
        self.snapshot_calls
            .load(std::sync::atomic::Ordering::Relaxed)
    }
}

impl CatalogSource for Entry<'_> {
    fn platform(&self) -> &str {
        self.inner.platform()
    }

    fn api_label(&self) -> &'static str {
        self.inner.api_label()
    }

    fn source_kind(&self) -> SourceKind {
        self.inner.source_kind()
    }

    fn catalog_page(&self, current: usize) -> Result<(usize, usize, Vec<CatalogRecord>)> {
        self.inner.catalog_page(current)
    }

    fn catalog_all(&self, threads: usize) -> Result<Vec<CatalogRecord>> {
        self.inner.catalog_all(threads)
    }

    fn meta(&self, id: &str) -> Result<DatasetMeta> {
        self.inner.meta(id)
    }

    fn declared_fields(&self, id: &str) -> Option<Vec<String>> {
        self.inner.declared_fields(id)
    }

    fn declared_origin(&self) -> DeclaredOrigin {
        self.inner.declared_origin()
    }

    fn rows(&self, id: &str, size: usize) -> Result<Vec<Vec<String>>> {
        if self.via_snapshot {
            // 只能拿到存证字节的场景：先取 preview_raw，再从字节解析。
            self.snapshot_calls
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let raw = self.inner.preview_raw(id, size)?;
            self.inner.rows_from_raw(&raw)
        } else {
            self.inner.rows(id, size)
        }
    }

    fn rows_from_raw(&self, raw: &[u8]) -> Result<Vec<Vec<String>>> {
        self.inner.rows_from_raw(raw)
    }

    fn detail_raw(&self, id: &str) -> Result<Vec<u8>> {
        self.inner.detail_raw(id)
    }

    fn preview_raw(&self, id: &str, size: usize) -> Result<Vec<u8>> {
        self.inner.preview_raw(id, size)
    }
}

struct Run {
    /// `items.jsonl` 的原始字节（最终比对对象）。
    raw: Vec<u8>,
    /// 解析回来的 Dataset，用于同时做一次 `serde_json::to_string` 层面的比较。
    datasets: Vec<Dataset>,
}

fn run_audit(entry: &Entry<'_>, dir: &Path) -> Run {
    // 每轮都从空目录开始：`audit` 看到残留的 done.txt 会拒绝重跑（这是它的纪律）。
    let _ = std::fs::remove_dir_all(dir);
    let opts = AuditOptions {
        threads: 1,
        limit: 0,
        out_dir: dir.to_string_lossy().into_owned(),
        ids: None,
        resume: false,
        allow_thin_catalog: false,
    };
    audit(&opts, entry).expect("audit 必须成功");

    let raw = std::fs::read(dir.join("items.jsonl")).expect("audit 应写出 items.jsonl");
    let text = String::from_utf8(raw.clone()).expect("items.jsonl 必须是 UTF-8");
    let datasets = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).expect("items.jsonl 每行必须是合法 Dataset"))
        .collect();
    Run { raw, datasets }
}

fn assert_parity(name: &str, src: &dyn CatalogSource) {
    let base = std::env::temp_dir().join(format!("assay-raw-parity-{}-{name}", std::process::id()));
    let direct_entry = Entry::new(src, false);
    let snapshot_entry = Entry::new(src, true);
    let direct = run_audit(&direct_entry, &base.join("direct"));
    let snapshot = run_audit(&snapshot_entry, &base.join("snapshot"));

    // 先证明「两条路真的是两条路」：否则下面的一致性是自证同义反复。
    assert!(
        snapshot_entry.snapshot_calls() > 0,
        "{name}: 快照入口一次都没被走到——两条路退化成了同一条，比较没有意义"
    );
    assert_eq!(
        direct_entry.snapshot_calls(),
        0,
        "{name}: 实时入口不该走快照分支"
    );
    assert_eq!(
        snapshot_entry.snapshot_calls(),
        direct.datasets.len(),
        "{name}: 快照分支调用次数与条目数不符，说明有的条目绕过了存证字节"
    );

    assert!(
        !direct.raw.is_empty(),
        "{name}: items.jsonl 为空，比较没有意义"
    );
    assert_eq!(
        direct.datasets.len(),
        snapshot.datasets.len(),
        "{name}: 两种入口产出的条目数不同"
    );

    // 序列化后逐字节相同：Dataset 的每个字段（含派生出的空值率、缺字段）都必须一致。
    let direct_json = serde_json::to_string(&direct.datasets).expect("Dataset 可序列化");
    let snapshot_json = serde_json::to_string(&snapshot.datasets).expect("Dataset 可序列化");
    assert_eq!(
        direct_json, snapshot_json,
        "{name}: rows 与 rows_from_raw 产出的 Dataset 序列化后不同（D20 要求证明针对已存证字节）"
    );
    // 落盘字节也逐字节相同，避免「序列化结果相同但写盘路径不同」这类偏差。
    assert_eq!(
        direct.raw, snapshot.raw,
        "{name}: items.jsonl 逐字节不同——两条解析路径分叉了"
    );

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn fixture_source_rows_and_snapshot_produce_identical_datasets() {
    let path = repo_root().join("fixtures/zj-open-camera.json");
    let src = FixtureSource::open(&path).expect("fixture 必须能打开");
    assert_parity("fixture", &src);
}

#[test]
fn news_source_rows_and_snapshot_produce_identical_datasets() {
    let path = repo_root().join("fixtures/qunmind-items.json");
    let src = NewsSource::open(&path).expect("news fixture 必须能打开");
    assert_parity("news", &src);
}
