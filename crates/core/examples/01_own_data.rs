//! 示例 01 · 用你自己的 JSON 跑一次内核体检。
//!
//! 这一条回答「我不想测浙江的数据，能测自己的吗？」——能。
//! 内核只依赖 `CatalogSource` 这个平台无关接口，本示例用现成的 `FixtureSource`
//! 读本地 JSON。换成你自己的数据，只要文件有 `platform` / `declaredColumns` / `items`
//! 三个字段，命令行把路径传进来即可，`audit` 一行不用改。
//!
//! 运行（仓库根目录）：
//!
//! ```bash
//! cargo run -p assay-core --example 01_own_data
//! cargo run -p assay-core --example 01_own_data -- /path/to/your.json
//! ```
//!
//! 产物写在系统临时目录，**不会**碰 `web/` 下的冻结快照；路径会打印出来，方便打开看
//! `items.jsonl`（逐条结论）、`catalog_snapshot.json`（目录快照）、`run.json`（跑批起点）。

use assay_core::api::CatalogSource; // platform() 是 trait 方法，必须导入 trait 才能调用
use assay_core::audit::{audit, AuditOptions};
use assay_core::fixture_source::FixtureSource;
use std::path::{Path, PathBuf};

fn main() -> assay_core::Result<()> {
    let fixture = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("fixtures/daily-news.json"));

    let source = FixtureSource::open(Path::new(&fixture))?;
    let out = std::env::temp_dir().join(format!("assay-example-01-{}", std::process::id()));
    let outcome = audit(
        &AuditOptions {
            ids: None,
            resume: false,
            allow_thin_catalog: false,
            threads: 2,
            limit: 0,
            out_dir: out.to_string_lossy().into_owned(),
        },
        &source,
    )?;

    println!("平台：{}", source.platform());
    println!(
        "体检 {} 条，失败 {} 条，耗时 {:.1}s",
        outcome.audited, outcome.failed, outcome.elapsed_secs
    );
    println!("产物目录：{}", out.display());
    println!("想接着跑 checks / report，用这个目录作为 --out 即可。");
    Ok(())
}
