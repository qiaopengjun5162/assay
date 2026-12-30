//! 切分重叠检查与命中降级（规格 docs/sdd/split-overlap/spec.md）。
//!
//! 纯校验，无 IO：行哈希 / ID / 日期三维逐维算交集，命中按严重度
//! 降级（只收紧，不改分数、不抬评级）；缺失判未知并降级，
//! 不得宣称无重叠。与 leakage_audit 分工：那道查清单与复跑证据
//! 并拒绝评级，这道面对行级数据逐维查并降级。

use std::collections::BTreeSet;

/// 一侧切分的三份清单。日期为 `YYYY-MM-DD` 字面。
#[derive(Debug, Default, Clone)]
pub struct SplitSide {
    pub row_hashes: Vec<String>,
    pub ids: Vec<String>,
    pub dates: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// 三维零重叠且证据齐全。
    Clean,
    /// 命中重叠或证据缺失，评级降 `steps` 级（1..=3）。
    Downgraded { steps: u8 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverlapReport {
    pub verdict: Verdict,
    pub overlapping_rows: Vec<String>,
    pub overlapping_ids: Vec<String>,
    pub overlapping_dates: Vec<String>,
    /// 声明时间切分且测试最早日期不晚于训练最晚日期。
    pub temporal_leakage: bool,
    /// 集内重复（训练侧、测试侧合并去重后点名）。
    pub internal_duplicates: Vec<String>,
    /// 未知原因（空集 / 清单全缺 / 日期非法），非空即降级。
    pub unknown_reasons: Vec<String>,
}

fn normalized(items: &[String]) -> BTreeSet<String> {
    items
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn duplicates(items: &[String]) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    let mut dup = BTreeSet::new();
    for item in items.iter().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        if !seen.insert(item.to_string()) {
            dup.insert(item.to_string());
        }
    }
    dup
}

fn valid_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

/// 逐维查训练/测试重叠并给出降级裁决。
pub fn check_split_overlap(
    train: &SplitSide,
    test: &SplitSide,
    declared_temporal_split: bool,
) -> OverlapReport {
    let train_rows = normalized(&train.row_hashes);
    let test_rows = normalized(&test.row_hashes);
    let train_ids = normalized(&train.ids);
    let test_ids = normalized(&test.ids);
    let train_dates = normalized(&train.dates);
    let test_dates = normalized(&test.dates);

    let overlapping_rows: Vec<String> = train_rows.intersection(&test_rows).cloned().collect();
    let overlapping_ids: Vec<String> = train_ids.intersection(&test_ids).cloned().collect();
    let overlapping_dates: Vec<String> = train_dates.intersection(&test_dates).cloned().collect();

    let mut internal_duplicates: BTreeSet<String> = BTreeSet::new();
    for side in [train, test] {
        internal_duplicates.extend(duplicates(&side.row_hashes));
        internal_duplicates.extend(duplicates(&side.ids));
    }

    let mut unknown_reasons = Vec::new();
    if train_rows.is_empty() && train_ids.is_empty() {
        unknown_reasons.push("训练集行与 ID 清单全缺".to_string());
    }
    if test_rows.is_empty() && test_ids.is_empty() {
        unknown_reasons.push("测试集行与 ID 清单全缺".to_string());
    }
    if train_dates
        .iter()
        .chain(test_dates.iter())
        .any(|d| !valid_date(d))
    {
        unknown_reasons.push("日期格式非法（只认 YYYY-MM-DD）".to_string());
    }

    let temporal_leakage = declared_temporal_split
        && matches!(
            (train_dates.iter().max(), test_dates.iter().min()),
            (Some(train_max), Some(test_min)) if test_min <= train_max
        );

    // 降级分级：比例以测试侧为分母（被污染的正是测试结论）。
    let ratio = |hit: usize, total: usize| -> f64 {
        if total == 0 {
            0.0
        } else {
            hit as f64 / total as f64
        }
    };
    let worst_ratio = ratio(overlapping_rows.len(), test_rows.len())
        .max(ratio(overlapping_ids.len(), test_ids.len()));

    let mut steps: u8 = 0;
    if !overlapping_rows.is_empty() || !overlapping_ids.is_empty() {
        steps = 1;
        if worst_ratio > 0.05 || (!overlapping_rows.is_empty() && !overlapping_ids.is_empty()) {
            steps = 2;
        }
        if worst_ratio > 0.20 {
            steps = 3;
        }
    }
    if temporal_leakage {
        steps = steps.max(1);
    }
    if !unknown_reasons.is_empty() {
        steps = steps.max(1);
    }

    let verdict = if steps == 0 {
        Verdict::Clean
    } else {
        Verdict::Downgraded { steps }
    };

    OverlapReport {
        verdict,
        overlapping_rows,
        overlapping_ids,
        overlapping_dates,
        temporal_leakage,
        internal_duplicates: internal_duplicates.into_iter().collect(),
        unknown_reasons,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn side(rows: &[&str], ids: &[&str], dates: &[&str]) -> SplitSide {
        SplitSide {
            row_hashes: rows.iter().map(|s| s.to_string()).collect(),
            ids: ids.iter().map(|s| s.to_string()).collect(),
            dates: dates.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn clean_split_passes() {
        let r = check_split_overlap(
            &side(&["a", "b"], &["1", "2"], &["2026-01-01"]),
            &side(&["c"], &["3"], &["2026-02-01"]),
            true,
        );
        assert_eq!(r.verdict, Verdict::Clean);
    }

    #[test]
    fn row_overlap_named_and_downgraded() {
        let rows: Vec<String> = (0..100).map(|i| format!("r{i}")).collect();
        let train = SplitSide {
            row_hashes: rows,
            ..Default::default()
        };
        let r = check_split_overlap(&train, &side(&["r7", "x"], &[], &[]), false);
        assert_eq!(r.overlapping_rows, vec!["r7".to_string()]);
        // 1/2 = 50% > 20% → 3 级。
        assert_eq!(r.verdict, Verdict::Downgraded { steps: 3 });
    }

    #[test]
    fn small_overlap_one_step() {
        let test_rows: Vec<String> = (0..100).map(|i| format!("t{i}")).collect();
        let mut test = SplitSide {
            row_hashes: test_rows,
            ..Default::default()
        };
        test.row_hashes.push("shared".to_string());
        let r = check_split_overlap(&side(&["shared"], &[], &[]), &test, false);
        assert_eq!(r.verdict, Verdict::Downgraded { steps: 1 });
    }

    #[test]
    fn row_and_id_both_hit_two_steps() {
        let test_rows: Vec<String> = (0..100).map(|i| format!("t{i}")).collect();
        let test_ids: Vec<String> = (0..100).map(|i| format!("i{i}")).collect();
        let mut test = SplitSide {
            row_hashes: test_rows,
            ids: test_ids,
            dates: vec![],
        };
        test.row_hashes.push("shared".to_string());
        test.ids.push("shared-id".to_string());
        let r = check_split_overlap(&side(&["shared"], &["shared-id"], &[]), &test, false);
        assert_eq!(r.verdict, Verdict::Downgraded { steps: 2 });
    }

    #[test]
    fn temporal_leakage_downgrades() {
        let r = check_split_overlap(
            &side(&["a"], &["1"], &["2026-03-01"]),
            &side(&["b"], &["2"], &["2026-02-01"]),
            true,
        );
        assert!(r.temporal_leakage);
        assert_eq!(r.verdict, Verdict::Downgraded { steps: 1 });
    }

    #[test]
    fn date_overlap_without_temporal_declaration_recorded_only() {
        let r = check_split_overlap(
            &side(&["a"], &["1"], &["2026-01-01"]),
            &side(&["b"], &["2"], &["2026-01-01"]),
            false,
        );
        assert_eq!(r.overlapping_dates, vec!["2026-01-01".to_string()]);
        assert_eq!(r.verdict, Verdict::Clean);
    }

    #[test]
    fn missing_lists_unknown_and_downgraded() {
        let r = check_split_overlap(&side(&[], &[], &[]), &side(&["b"], &[], &[]), false);
        assert!(!r.unknown_reasons.is_empty());
        assert_eq!(r.verdict, Verdict::Downgraded { steps: 1 });
    }

    #[test]
    fn bad_date_unknown() {
        let r = check_split_overlap(
            &side(&["a"], &[], &["2026/01/01"]),
            &side(&["b"], &[], &[]),
            false,
        );
        assert_eq!(r.verdict, Verdict::Downgraded { steps: 1 });
    }

    #[test]
    fn internal_duplicates_reported_separately() {
        let r = check_split_overlap(
            &side(&["a", "a"], &["1"], &[]),
            &side(&["b"], &["2"], &[]),
            false,
        );
        assert_eq!(r.internal_duplicates, vec!["a".to_string()]);
        assert_eq!(r.verdict, Verdict::Clean);
    }

    #[test]
    fn whitespace_normalized() {
        let r = check_split_overlap(&side(&[" a "], &[], &[]), &side(&["a"], &[], &[]), false);
        assert_eq!(r.overlapping_rows, vec!["a".to_string()]);
    }

    #[test]
    fn exactly_five_percent_one_step() {
        let test_rows: Vec<String> = (0..19).map(|i| format!("t{i}")).collect();
        let mut test = SplitSide {
            row_hashes: test_rows,
            ..Default::default()
        };
        test.row_hashes.push("shared".to_string());
        let r = check_split_overlap(&side(&["shared"], &[], &[]), &test, false);
        assert_eq!(r.verdict, Verdict::Downgraded { steps: 1 });
    }

    #[test]
    fn above_five_percent_two_steps() {
        let test_rows: Vec<String> = (0..18).map(|i| format!("t{i}")).collect();
        let mut test = SplitSide {
            row_hashes: test_rows,
            ..Default::default()
        };
        test.row_hashes.push("shared".to_string());
        let r = check_split_overlap(&side(&["shared"], &[], &[]), &test, false);
        assert_eq!(r.verdict, Verdict::Downgraded { steps: 2 });
    }

    #[test]
    fn exactly_twenty_percent_two_steps() {
        let r = check_split_overlap(
            &side(&["shared"], &[], &[]),
            &side(&["shared", "a", "b", "c", "d"], &[], &[]),
            false,
        );
        assert_eq!(r.verdict, Verdict::Downgraded { steps: 2 });
    }

    #[test]
    fn temporal_equal_date_is_leakage() {
        let r = check_split_overlap(
            &side(&["a"], &[], &["2026-01-01"]),
            &side(&["b"], &[], &["2026-01-01"]),
            true,
        );
        assert!(r.temporal_leakage);
        assert_eq!(r.verdict, Verdict::Downgraded { steps: 1 });
    }

    #[test]
    fn temporal_after_train_is_clean() {
        let r = check_split_overlap(
            &side(&["a"], &[], &["2026-01-01", "2026-01-02"]),
            &side(&["b"], &[], &["2026-01-03"]),
            true,
        );
        assert!(!r.temporal_leakage);
        assert_eq!(r.verdict, Verdict::Clean);
    }

    #[test]
    fn id_only_overlap_named() {
        let r = check_split_overlap(
            &side(&[], &["x", "y"], &[]),
            &side(&[], &["y", "z"], &[]),
            false,
        );
        assert_eq!(r.overlapping_ids, vec!["y".to_string()]);
        assert_eq!(r.verdict, Verdict::Downgraded { steps: 3 });
    }

    #[test]
    fn duplicate_ids_and_empty_strings() {
        let r = check_split_overlap(
            &side(&["a"], &["1", "1", " "], &[]),
            &side(&["b"], &["2"], &[]),
            false,
        );
        assert_eq!(r.internal_duplicates, vec!["1".to_string()]);
        assert_eq!(r.verdict, Verdict::Clean);
    }

    #[test]
    fn bad_date_variants_unknown() {
        for bad in ["2026-1-01", "20260101", "2026-01-0x", "abcd-01-01"] {
            let r = check_split_overlap(&side(&["a"], &[], &[bad]), &side(&["b"], &[], &[]), false);
            assert_eq!(r.verdict, Verdict::Downgraded { steps: 1 }, "{bad}");
        }
    }
}
