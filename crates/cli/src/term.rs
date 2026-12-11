//! 终端表格渲染：检查项清单靠等宽列对齐，中文按双宽计格。
//!
//! 表格对齐没有门禁能验——歪了也不报错，只能靠 `pad`/`width` 的单测锁住算法。

use assay_core::{aggregate, audit, checks};
use std::path::Path;

/// 检查项清单的命中数：`(检查项, 本批命中数)` + 本批条数。
///
/// 抽出来是为了让 `print_checks`（终端表格）与 `checks_rows`（`check --json`
/// 的事件）算的是同一份东西——各算一遍，迟早一个分母变了另一个没变。
fn checks_tally(
    items_path: &str,
    catalog_path: &str,
    ruleset: checks::RuleSet,
) -> assay_core::Result<(Vec<(&'static checks::Check, usize)>, usize)> {
    let items: Vec<assay_core::Dataset> = if Path::new(items_path).is_file() {
        audit::read_items(items_path)?
    } else {
        Vec::new()
    };
    let update: std::collections::HashMap<String, String> = if Path::new(catalog_path).is_file() {
        aggregate::load_catalog(catalog_path)?
            .into_iter()
            .filter_map(|r| r.update_time.map(|t| (r.id, t)))
            .collect()
    } else {
        Default::default()
    };

    // 基准日只在**真的有更新时间**时才需要：没有更新时间就没有滞后天数，
    // 也就没有「几天没更新」可言。反过来，有更新时间却没有 run.json 就必报错——
    // 那时候缺的不是一个可选字段，而是整列结论的分母。
    let base = if update.is_empty() {
        None
    } else {
        let dir = Path::new(items_path).parent().unwrap_or(Path::new("."));
        Some(aggregate::base_date_of(
            &dir.join("run.json").to_string_lossy(),
        )?)
    };

    let tally = checks::tally_for(
        ruleset,
        items.iter().map(|d| {
            let ut = update.get(&d.id).map(|s| s.as_str());
            match (ut, base) {
                (Some(t), Some(b)) => checks::Facts::with_catalog(d, Some(t), b),
                _ => checks::Facts::of(d),
            }
        }),
    );
    Ok((tally, items.len()))
}

/// 检查项清单的 JSON 行。`check --json` 把它嵌进单文档的 `checks` 事件里。
pub(crate) fn checks_rows(
    items_path: &str,
    catalog_path: &str,
    ruleset: checks::RuleSet,
) -> assay_core::Result<Vec<serde_json::Value>> {
    let (tally, total) = checks_tally(items_path, catalog_path, ruleset)?;
    Ok(rows_of(&tally, total, ruleset))
}

fn rows_of(
    tally: &[(&'static checks::Check, usize)],
    total: usize,
    ruleset: checks::RuleSet,
) -> Vec<serde_json::Value> {
    tally
        .iter()
        .map(|(c, hits)| {
            serde_json::json!({
                "ruleset": ruleset.as_str(),
                "id": c.id,
                "title": c.title,
                "dim": c.dim,
                "weight": c.weight,
                "note": c.note,
                "hits": hits,
                "of": total,
            })
        })
        .collect()
}

/// 打检查项清单：定义 + 本批命中数。
///
/// 命中数按整批算，不受 `export --limit` 影响——「2,791 条里 163 条」这种句子
/// 两边的数必须来自同一个分母，否则又是一处「看起来对、对不上」。
pub(crate) fn print_checks(
    items_path: &str,
    catalog_path: &str,
    as_json: bool,
    ruleset: checks::RuleSet,
) -> assay_core::Result<()> {
    let (tally, total) = checks_tally(items_path, catalog_path, ruleset)?;

    if as_json {
        // 规则集标识必须进产物：否则调用方拿到子集计数，却以为是 default 全表。
        println!(
            "{}",
            serde_json::to_string_pretty(&rows_of(&tally, total, ruleset))?
        );
        return Ok(());
    }

    if total == 0 {
        // 两种 0 条要分开说：文件不在（还没跑过）与文件在但一行都没有（跑空了）。
        // 后者更危险——它看起来像跑完了，实际什么都没查（T038）。
        let why = if Path::new(items_path).is_file() {
            format!("{items_path} 里一行记录都没有：跑空了，命中数没有意义")
        } else {
            format!("没找到 {items_path}，只打定义；跑一次 audit 或传 --items 才有命中数")
        };
        println!(
            "规则集 {}：检查项 {} 条（{why}）",
            ruleset.as_str(),
            tally.len()
        );
    } else {
        println!(
            "规则集 {}：检查项 {} 条，本批 {total} 条数据的命中数：",
            ruleset.as_str(),
            tally.len()
        );
    }
    println!();
    println!(
        "{} {} {} {} 人话",
        pad("id", 20),
        pad("维度", 8),
        pad("命中", 12),
        pad("权重", 5)
    );
    for (c, hits) in &tally {
        let hit = if total == 0 {
            "—".to_string()
        } else {
            format!("{hits}/{total}")
        };
        let w = if c.weight.fract() == 0.0 {
            format!("{:.0}", c.weight)
        } else {
            format!("{}", c.weight)
        };
        println!(
            "{} {} {} {} {}",
            pad(c.id, 20),
            pad(c.dim, 8),
            pad(&hit, 12),
            pad(&w, 5),
            c.title
        );
    }
    println!();
    println!("权重 0 = 只做标注、不影响排序；阈值与权重全部在 crates/judge/src/checks.rs，");
    println!("改那里就是改结论，站点上的清单与这里同源。");
    println!("规则集只挑检查项子集，不改阈值；default 与线上默认同源。");
    Ok(())
}

/// 终端表格按显示宽度对齐：中文占两格，按字节或字符数都会被拉歪。
fn pad(s: &str, w: usize) -> String {
    let mut out = s.to_string();
    for _ in width(s)..w {
        out.push(' ');
    }
    out
}

fn width(s: &str) -> usize {
    s.chars()
        .map(|c| {
            let cp = c as u32;
            let wide = matches!(cp,
                0x1100..=0x115F | 0x2E80..=0xA4CF | 0xAC00..=0xD7A3
                | 0xF900..=0xFAFF | 0xFE30..=0xFE6F
                | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6
                | 0x20000..=0x2FFFD);
            if wide {
                2
            } else {
                1
            }
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 中文是双宽字符。按字节或字符数补齐都会把表拉歪，
    /// 而「表格不齐」这种东西没有测试会红，只能靠肉眼看出来。
    #[test]
    fn width_counts_cjk_as_two_cells() {
        assert_eq!(width("abc"), 3);
        assert_eq!(width("维度"), 4);
        assert_eq!(width("命中 12"), 7);
        assert_eq!(width(""), 0);
    }

    #[test]
    fn pad_fills_by_display_width_without_truncating() {
        assert_eq!(pad("ab", 4), "ab  ");
        assert_eq!(pad("维度", 4), "维度");
        assert_eq!(pad("维度", 6), "维度  ");
        // 超宽不截断：少一列比少一个字好查
        assert_eq!(pad("abc", 2), "abc");
    }
}
