//! 独立字段基准：拿外部目录的字段清单当「声明」，和样例表头做真正的对照。
//!
//! 为什么需要它：赛事 hzdata 详情接口**没有** `columnList`，`meta()` 只能从样例
//! 表头取 `declared_cols`——于是 `declared == sample` 恒成立，`schema-count` /
//! `schema-field-set` / `schema-naming-only` 三条规则在新数据上永远 0 命中。
//! 这不是数据没问题，是「声明」和「实际」来自同一处，对照退化成重言式。
//!
//! 本模块是**旁路增强**，不是第 11 条规则：
//! - 不进 `fires_core`、不改 `checks::ALL`、不碰冻结产物与封条；
//! - 只读外部 CSV（赛事目录导出的 `字段1..字段N`）当独立声明；
//! - 输出逐条对照事实与汇总，读者能自己拿 CSV 复核。
//!
//! CSV 格式：`sourceCode,title,...,字段1,字段2,...`，空单元格不算字段。

use crate::model::Dataset;
use crate::{Error, Result};
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// 一条数据集的字段对照结果。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FieldComparison {
    pub source_code: String,
    pub name: String,
    /// 外部目录声明的字段数。
    pub declared_count: usize,
    /// 样例表头的列数。
    pub sample_count: usize,
    /// 声明里有、样例里没有的字段名。
    pub missing: Vec<String>,
    /// 样例里有、声明里没有的字段名。
    pub extra: Vec<String>,
}

impl FieldComparison {
    /// 字段是否对得上（忽略顺序，但区分名字）。
    #[must_use]
    pub fn agrees(&self) -> bool {
        self.declared_count == self.sample_count && self.missing.is_empty() && self.extra.is_empty()
    }
}

/// 汇总报告。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BaselineReport {
    /// 这份基准是什么、怎么用、边界在哪——产物离开仓库后还能自解释。
    pub note: String,
    pub source_csv: String,
    /// CSV 里有多少条带字段清单的记录。
    pub catalog_entries: usize,
    /// 参与对照的数据集条数。
    pub compared: usize,
    /// 字段对得上的条数。
    pub agreeing: usize,
    /// 字段对不上的条数。
    pub disagreeing: usize,
    /// 跑了体检但 CSV 里查不到的数据集：这些条目的「声明」仍来自样例表头，
    /// 不算命中，也不猜。
    pub not_found: usize,
    /// CSV 里同一个 `sourceCode` 出现多次的次数（后者覆盖前者）。
    ///
    /// 不当作错误——导出工具重复行很常见；但必须计数：不数的话，
    /// 「4,259 条有字段清单」会被读成 4,259 条各不相同的记录，
    /// 实际可能是一部分行重复出现的。
    pub duplicate_ids: usize,
    /// 没给样例、因此不参与字段对照的条目（归 `no-preview` 规则管）。
    pub skipped: usize,
    pub items: Vec<FieldComparison>,
}

const NOTE: &str = "本文件是「声明 vs 实际」的独立对照：声明取自外部目录导出的字段清单（CSV），实际取自样例表头。声明与样例若来自同一处，对照退化成重言式，因此这里必须用外部基准。只回答字段名对不对得上，不评价数据好坏，也不构成合规或权属结论。";

/// 最小 CSV 行解析：支持双引号包裹的逗号和 `""` 转义，不引入新依赖。
/// 这份基准 CSV 的字段值都是简单中文列名，不需要完整 RFC 4180 状态机。
fn split_csv_line(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => {
                out.push(std::mem::take(&mut cur));
            }
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out
}

/// 解析 CSV：sourceCode → 非空字段清单。只读第一行表头 + 数据行，空单元格不算字段。
///
/// 对外公开，是因为判定链要把它喂给数据源当「独立声明」，
/// 和这里的对照必须用**同一份**解析结果——两套解析等于两把尺子。
pub fn load(path: &str) -> Result<BTreeMap<String, Vec<String>>> {
    read_baseline(Path::new(path)).map(|(map, _)| map)
}

/// 返回 (sourceCode → 字段清单, 重复条数)。重复按「后者覆盖前者」处理，
/// 并把次数带出来——静默覆盖会让条目数看起来比实际多。
fn read_baseline(path: &Path) -> Result<(BTreeMap<String, Vec<String>>, usize)> {
    let text =
        fs::read_to_string(path).map_err(|e| Error::Other(format!("字段基准 CSV 打不开: {e}")))?;
    // BOM 出现在文件第一行的第一个单元格里；不剥掉的话，「字段1」列会找不到，
    // 报的却是「CSV 没有字段1列」——一个字符让整份基准不可用。
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let mut lines = text.lines();
    let headers = split_csv_line(lines.next().unwrap_or(""));
    let field_start = headers
        .iter()
        .position(|h| h.trim_start_matches('\u{feff}') == "字段1")
        .ok_or_else(|| Error::Other("字段基准 CSV 没有「字段1」列".into()))?;

    let mut out = BTreeMap::new();
    let mut duplicates = 0usize;
    for line in lines {
        let row = split_csv_line(line.trim_end_matches('\r'));
        let id = row.first().map(|s| s.trim()).unwrap_or("");
        if id.is_empty() {
            continue;
        }
        let fields: Vec<String> = row
            .iter()
            .skip(field_start)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        // 字段列全空的行不构成基准；同一 sourceCode 出现第二次按「后者覆盖前者」，
        // 并计数——静默覆盖会让条目数看起来比实际多。
        if !fields.is_empty() && out.insert(id.to_string(), fields).is_some() {
            duplicates += 1;
        }
    }
    Ok((out, duplicates))
}

/// 拿 CSV 字段清单逐条对照样例表头。
///
/// `rows` 提供每条数据集的 `sourceCode`、名字、样例表头（第一行）。
/// CSV 里查不到的条目进 `not_found`，不猜测、不算命中。
pub fn compare(csv_path: &str, rows: &[(String, String, Vec<String>)]) -> Result<BaselineReport> {
    let (baseline, duplicate_ids) = read_baseline(Path::new(csv_path))?;
    let mut items = Vec::with_capacity(rows.len());
    let mut not_found = 0;

    for (id, name, header) in rows {
        let Some(declared) = baseline.get(id) else {
            not_found += 1;
            continue;
        };
        let missing = declared
            .iter()
            .filter(|f| !header.contains(f))
            .cloned()
            .collect::<Vec<_>>();
        let extra = header
            .iter()
            .filter(|f| !declared.contains(f))
            .cloned()
            .collect::<Vec<_>>();
        items.push(FieldComparison {
            source_code: id.clone(),
            name: name.clone(),
            declared_count: declared.len(),
            sample_count: header.len(),
            missing,
            extra,
        });
    }

    let disagreeing = items.iter().filter(|i| !i.agrees()).count();
    Ok(BaselineReport {
        note: NOTE.to_string(),
        source_csv: csv_path.to_string(),
        catalog_entries: baseline.len(),
        compared: items.len(),
        agreeing: items.len() - disagreeing,
        disagreeing,
        not_found,
        duplicate_ids,
        skipped: 0,
        items,
    })
}

/// 从已落盘的体检条目直接出报告——保证「报告里的结论」和「规则算出的命中」
/// 是同一批事实，不会各算一遍。
///
/// 只在数据集带样例（`sample_cols > 0`）时比较；无样例的条目由 `no-preview`
/// 那条规则负责，混进来会把「没给样例」误报成「字段对不上」。
pub fn report_from_items(csv_path: &str, items: &[Dataset]) -> Result<BaselineReport> {
    let (baseline, duplicate_ids) = read_baseline(Path::new(csv_path))?;
    let mut out = Vec::new();
    let mut not_found = 0;
    let mut skipped = 0;

    for d in items {
        if d.sample_cols == 0 {
            skipped += 1;
            continue;
        }
        if !baseline.contains_key(&d.id) {
            not_found += 1;
            continue;
        }
        out.push(FieldComparison {
            source_code: d.id.clone(),
            name: d.name.clone(),
            declared_count: d.declared_cols,
            sample_count: d.sample_cols,
            missing: d.missing_fields.clone(),
            extra: d.extra_fields.clone(),
        });
    }

    let disagreeing = out.iter().filter(|i| !i.agrees()).count();
    Ok(BaselineReport {
        note: NOTE.to_string(),
        source_csv: csv_path.to_string(),
        catalog_entries: baseline.len(),
        compared: out.len(),
        agreeing: out.len() - disagreeing,
        disagreeing,
        not_found,
        duplicate_ids,
        skipped,
        items: out,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn csv(dir: &Path) -> String {
        let p = dir.join("baseline.csv");
        fs::write(
            &p,
            "sourceCode,title,provider,字段1,字段2,字段3\n\
             A1,数据集甲,部门甲,序号,名称,值\n\
             A2,数据集乙,部门乙,编号,日期,\n",
        )
        .unwrap();
        p.to_str().unwrap().to_string()
    }

    #[test]
    fn agrees_when_fields_match_ignoring_order() {
        let dir = std::env::temp_dir().join("field-baseline-agree");
        fs::create_dir_all(&dir).unwrap();
        let p = csv(&dir);
        let rows = vec![(
            "A1".to_string(),
            "数据集甲".to_string(),
            vec!["值".into(), "序号".into(), "名称".into()],
        )];
        let report = compare(&p, &rows).unwrap();
        assert_eq!(report.compared, 1);
        assert_eq!(report.agreeing, 1);
        assert!(report.items[0].agrees());
    }

    #[test]
    fn detects_missing_and_extra_fields() {
        let dir = std::env::temp_dir().join("field-baseline-diff");
        fs::create_dir_all(&dir).unwrap();
        let p = csv(&dir);
        let rows = vec![(
            "A1".to_string(),
            "数据集甲".to_string(),
            vec!["序号".into(), "名称".into(), "新列".into()],
        )];
        let report = compare(&p, &rows).unwrap();
        assert_eq!(report.disagreeing, 1);
        assert_eq!(report.items[0].missing, vec!["值".to_string()]);
        assert_eq!(report.items[0].extra, vec!["新列".to_string()]);
    }

    #[test]
    fn missing_csv_entry_is_not_a_false_hit() {
        let dir = std::env::temp_dir().join("field-baseline-missing");
        fs::create_dir_all(&dir).unwrap();
        let p = csv(&dir);
        let rows = vec![("ZZZ".to_string(), "未知".to_string(), vec!["列".into()])];
        let report = compare(&p, &rows).unwrap();
        assert_eq!(report.not_found, 1);
        assert_eq!(report.compared, 0);
    }

    fn item(id: &str, declared: usize, sample: usize, missing: &[&str]) -> Dataset {
        Dataset {
            id: id.into(),
            name: format!("数据集 {id}"),
            declared_cols: declared,
            declared_source: Some("catalog-csv".into()),
            sample_cols: sample,
            missing_fields: missing.iter().map(|s| (*s).to_string()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn report_from_items_skips_no_sample_and_reports_unknown() {
        let dir = std::env::temp_dir().join("field-baseline-items");
        fs::create_dir_all(&dir).unwrap();
        let p = csv(&dir);
        let items = vec![
            // CSV 有、样例有、字段对不上 → 参与对照
            item("A1", 3, 4, &["值"]),
            // CSV 里查不到 → not_found，不算命中
            item("ZZZ", 2, 2, &[]),
            // 没给样例 → 归 no-preview 管，不参与字段对照，也不许算「不一致」
            item("A2", 2, 0, &[]),
        ];
        let r = report_from_items(&p, &items).unwrap();
        assert_eq!((r.compared, r.disagreeing, r.agreeing), (1, 1, 0));
        assert_eq!(r.not_found, 1);
        assert_eq!(r.skipped, 1, "无样例不能被误报成字段对不上");
        assert_eq!(r.items[0].missing, vec!["值".to_string()]);
    }

    #[test]
    fn report_carries_its_own_boundary_note() {
        let dir = std::env::temp_dir().join("field-baseline-note");
        fs::create_dir_all(&dir).unwrap();
        let p = csv(&dir);
        let r = report_from_items(&p, &[]).unwrap();
        assert!(r.note.contains("不构成合规"), "产物离开仓库后要能自证边界");
        assert!(r.note.contains("声明"), "要说清声明从外部来");
    }
}

#[cfg(test)]
mod csv_tests {
    use super::*;
    use std::fs;

    #[test]
    fn quoted_comma_and_doubled_quote_round_trip() {
        let row = split_csv_line("A1,\"字段,甲\",\"他说\"\"好\"\"\"");
        assert_eq!(
            row,
            vec![
                "A1".to_string(),
                "字段,甲".to_string(),
                "他说\"好\"".to_string()
            ],
            "引号里的逗号不能当分隔符，\"\" 要还原成一个引号"
        );
        // 没有引号时按逗号切
        assert_eq!(
            split_csv_line("a,b,c"),
            vec!["a".to_string(), "b".to_string(), "c".to_string()]
        );
    }

    #[test]
    fn load_reads_only_rows_with_fields() {
        let dir = std::env::temp_dir().join("field-baseline-load");
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join("baseline.csv");
        fs::write(
            &p,
            "sourceCode,title,provider,字段1,字段2\n\
             A1,甲,部门,序号,名称\n\
             A2,乙,部门,,\n\
             A3,丙,部门,编号,\n",
        )
        .unwrap();
        let m = load(p.to_str().unwrap()).unwrap();
        assert_eq!(m.len(), 2, "字段列全空的行不构成基准条目");
        assert_eq!(
            m.get("A1").unwrap(),
            &vec!["序号".to_string(), "名称".to_string()]
        );
        assert_eq!(m.get("A3").unwrap(), &vec!["编号".to_string()]);
        assert!(
            !m.contains_key("A2"),
            "字段列全空的行不能进基准（否则会拿空声明去对照）"
        );
    }

    #[test]
    fn compare_counts_agreeing_as_compared_minus_disagreeing() {
        let dir = std::env::temp_dir().join("field-baseline-count");
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join("baseline.csv");
        fs::write(
            &p,
            "sourceCode,title,provider,字段1,字段2\n\
             A1,甲,部门,序号,名称\n\
             A2,乙,部门,编号,日期\n",
        )
        .unwrap();
        let rows = vec![
            (
                "A1".to_string(),
                "甲".to_string(),
                vec!["序号".into(), "名称".into()],
            ),
            (
                "A2".to_string(),
                "乙".to_string(),
                vec!["编号".into(), "别的列".into()],
            ),
            ("ZZZ".to_string(), "未知".to_string(), vec!["列".into()]),
        ];
        let r = compare(p.to_str().unwrap(), &rows).unwrap();
        assert_eq!(
            (r.compared, r.agreeing, r.disagreeing, r.not_found),
            (2, 1, 1, 1)
        );
        assert_eq!(r.duplicate_ids, 0, "这份 CSV 没有重复行");
    }

    #[test]
    fn bom_and_crlf_do_not_break_the_baseline() {
        // Windows 导出的两个特征一起出现：文件头 BOM、行尾 CRLF。
        // BOM 不剥掉 → 找不到「字段1」列，整份基准报「没有字段1列」；
        // CRLF 不剥掉 → 最后一个字段名带上 \r，「名称」变成「名称\r」，
        // 对照全线误判成「声明里有、样例里没有」。两种都不是数据问题，
        // 却会让产物输出一份「28 条全对不上」的假结论。
        let dir = crate::testtmp::TmpDir::new("field-baseline-bom");
        let p = dir.join("baseline.csv");
        fs::write(
            &p,
            "\u{feff}sourceCode,title,provider,字段1,字段2\r\n\
             A1,甲,部门,序号,名称\r\n",
        )
        .unwrap();
        let (map, dup) = read_baseline(&p).unwrap();
        assert_eq!(dup, 0);
        assert_eq!(
            map.get("A1").unwrap(),
            &vec!["序号".to_string(), "名称".to_string()],
            "BOM 不能进字段名，CRLF 的 \\r 也不能"
        );
    }

    #[test]
    fn duplicate_source_code_last_wins_and_is_counted() {
        // 导出工具重复行很常见。按「后者覆盖前者」处理，但必须计数：
        // 不数的话，catalogEntries 会把同一份清单算成两条独立记录。
        let dir = crate::testtmp::TmpDir::new("field-baseline-dup");
        let p = dir.join("baseline.csv");
        fs::write(
            &p,
            "sourceCode,title,provider,字段1,字段2\n\
             A1,甲,部门,序号,名称\n\
             A1,甲,部门,编号,日期\n\
             A2,乙,部门,列,\n",
        )
        .unwrap();
        let (map, dup) = read_baseline(&p).unwrap();
        assert_eq!(dup, 1, "重复行要计数，不能静默覆盖");
        assert_eq!(map.len(), 2, "同一个 sourceCode 只占一条");
        assert_eq!(
            map.get("A1").unwrap(),
            &vec!["编号".to_string(), "日期".to_string()],
            "后者覆盖前者"
        );
    }
}
