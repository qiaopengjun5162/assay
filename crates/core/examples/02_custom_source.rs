//! 示例 02 · 实现你自己的 `CatalogSource`。
//!
//! 示例 01 用的是现成适配器；这一条回答「我的数据在数据库 / 内部 API 里，怎么接？」
//! 答案：只实现这个 trait，后面的 `audit` / `checks` / `proof` 全部原样复用。
//!
//! 真接数据时**只改 `MySource::new()`**：把三张内存表换成你的查询逻辑即可。
//! 特别提醒 `detail_raw` / `preview_raw` 必须返回**原始响应字节**——证据包要对它算
//! SHA-256，先反序列化再序列化会让哈希对不上原始响应（项目不变量 3）。
//!
//! 运行（仓库根目录）：
//!
//! ```bash
//! cargo run -p assay-core --example 02_custom_source
//! ```
//!
//! 更完整的多平台实现（含断言）见 `crates/core/tests/pipeline.rs`。

use assay_core::api::{CatalogSource, DatasetMeta};
use assay_core::audit::{audit, AuditOptions};
use assay_core::model::CatalogRecord;
use assay_core::{Error, Result};
use std::collections::HashMap;

/// 一个最小数据源：两条记录，全部放在内存里。
struct MySource {
    catalog: Vec<CatalogRecord>,
    meta: HashMap<String, DatasetMeta>,
    rows: HashMap<String, Vec<Vec<String>>>,
}

impl MySource {
    fn new() -> Self {
        // ↓↓↓ 换成你的数据库查询 / HTTP 拉取，其余代码一行不用改。
        let ids = ["demo-001", "demo-002"];
        let mut catalog = Vec::new();
        let mut meta = HashMap::new();
        let mut rows = HashMap::new();

        for (i, id) in ids.iter().enumerate() {
            catalog.push(CatalogRecord {
                id: (*id).to_string(),
                source_name: format!("我的数据 #{i}"),
                private_dept: Some("我的部门".into()),
                update_cycle: Some("每日".into()),
                update_time: Some("2026-11-20 08:00:00".into()),
                ..Default::default()
            });
            let _ = meta.insert(
                (*id).to_string(),
                DatasetMeta {
                    // 声明的字段：故意比下面的样例表头多一列，检查项会报 missingFields。
                    columns: vec!["标题".into(), "来源".into(), "摘要".into()],
                    has_preview: true,
                    description_len: 42,
                },
            );
            let _ = rows.insert(
                (*id).to_string(),
                vec![
                    vec!["标题".into(), "来源".into()],
                    vec![format!("第 {i} 条"), "我的系统".into()],
                ],
            );
        }

        Self {
            catalog,
            meta,
            rows,
        }
    }

    fn missing(&self, what: &str, id: &str) -> Error {
        Error::Other(format!("没有{what}: {id}"))
    }
}

impl CatalogSource for MySource {
    fn platform(&self) -> &str {
        "我的数据"
    }

    fn catalog_page(&self, current: usize) -> Result<(usize, usize, Vec<CatalogRecord>)> {
        // 只演示单页；真实平台按 current 翻页即可。
        let page = if current == 1 {
            self.catalog.clone()
        } else {
            Vec::new()
        };
        Ok((self.catalog.len(), 1, page))
    }

    fn catalog_all(&self, _threads: usize) -> Result<Vec<CatalogRecord>> {
        Ok(self.catalog.clone())
    }

    fn meta(&self, id: &str) -> Result<DatasetMeta> {
        self.meta
            .get(id)
            .cloned()
            .ok_or_else(|| self.missing("元信息", id))
    }

    fn rows(&self, id: &str, _size: usize) -> Result<Vec<Vec<String>>> {
        // 第一行必须是表头。
        self.rows
            .get(id)
            .cloned()
            .ok_or_else(|| self.missing("样例行", id))
    }

    fn rows_from_raw(&self, raw: &[u8]) -> Result<Vec<Vec<String>>> {
        // 每个平台的 preview.json 形状不同，怎么解析归适配器管，下游不该知道。
        Ok(serde_json::from_slice(raw)?)
    }

    fn detail_raw(&self, id: &str) -> Result<Vec<u8>> {
        let m = self
            .meta
            .get(id)
            .ok_or_else(|| self.missing("元信息", id))?;
        Ok(serde_json::to_vec(m)?)
    }

    fn preview_raw(&self, id: &str, _size: usize) -> Result<Vec<u8>> {
        let r = self
            .rows
            .get(id)
            .ok_or_else(|| self.missing("样例行", id))?;
        Ok(serde_json::to_vec(r)?)
    }
}

fn main() -> Result<()> {
    let source = MySource::new();
    let out = std::env::temp_dir().join(format!("assay-example-02-{}", std::process::id()));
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
    println!("声明了「摘要」但样例没有——同一套检查项会把它报成 missingFields。");
    Ok(())
}
