//! 行级验证门（规格 docs/sdd/row-verify/spec.md）。
//!
//! 纯校验，无 IO：模型 finding 交付前逐项对回数据集快照的
//! 行号与单元格值。verified 只证明引用对得上，不证明结论正确；
//! 未通过条目保留展示并降级，不静默删除。

use std::collections::BTreeSet;

/// 行号基准，必须显式声明，不猜。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowBase {
    Zero,
    One,
}

/// 单元格比对的规范化规则，未声明按字节相等。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CellRule {
    ByteEqual,
    Trim,
    NumericTolerance(f64),
    EmptyAsNull,
}

/// finding 声称的等级。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FindingLevel {
    Unclaimed,
    RowVerified,
    AggregateOnly,
}

/// 整批报告的宣称。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatchClaim {
    None,
    /// 宣称全部已验证：任一未通过或仅聚合即拒绝。
    AllVerified,
    /// 只许宣称「引用已核对」。
    ReferenceChecked,
    /// 宣称「结论已证实」恒拒绝。
    ConclusionProven,
}

/// 一条行引用：行号 + 基准 + 列名 + 声称值。
#[derive(Debug, Clone)]
pub struct RowRef {
    pub row_number: f64,
    pub base: Option<RowBase>,
    pub column: String,
    pub claimed_value: Option<String>,
    pub rule: Option<CellRule>,
    /// 敏感列对不上时只报哈希，不回显原值。
    pub sensitive: bool,
}

/// 一条模型 finding。
#[derive(Debug, Clone)]
pub struct Finding {
    pub id: String,
    pub dataset_hash: String,
    pub row_ref: Option<RowRef>,
    pub level: FindingLevel,
    /// 聚合数字的可重算口径，无行引用时必填。
    pub aggregate_basis: String,
}

/// 数据集快照：行与列名对齐，单元格可为空值。
#[derive(Debug, Clone)]
pub struct Snapshot {
    pub dataset_hash: String,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Option<String>>>,
}

#[derive(Debug, Clone)]
pub struct RowVerifyInput {
    pub snapshot: Snapshot,
    pub findings: Vec<Finding>,
    pub claim: BatchClaim,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Passed,
    Failed,
    Rejected,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowVerifyReport {
    pub verdict: Verdict,
    pub verified_ids: Vec<String>,
    pub unverified_ids: Vec<String>,
    pub aggregate_only_ids: Vec<String>,
    pub failure_reasons: Vec<String>,
    pub rejection_reasons: Vec<String>,
}

/// 敏感值只报 FNV-1a 哈希，不回显原值。
fn value_hash(value: &Option<String>) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let bytes: &[u8] = value.as_deref().map_or(&[], str::as_bytes);
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

fn cell_matches(claimed: &Option<String>, actual: &Option<String>, rule: CellRule) -> bool {
    match rule {
        CellRule::ByteEqual => claimed == actual,
        CellRule::Trim => match (claimed, actual) {
            (Some(a), Some(b)) => a.trim() == b.trim(),
            _ => claimed == actual,
        },
        CellRule::EmptyAsNull => {
            let norm = |v: &Option<String>| match v {
                Some(s) if !s.trim().is_empty() => Some(s.clone()),
                _ => None,
            };
            norm(claimed) == norm(actual)
        }
        CellRule::NumericTolerance(tol) => {
            if !tol.is_finite() || tol < 0.0 {
                return false;
            }
            match (claimed, actual) {
                (Some(a), Some(b)) => match (a.trim().parse::<f64>(), b.trim().parse::<f64>()) {
                    (Ok(x), Ok(y)) => x.is_finite() && y.is_finite() && (x - y).abs() <= tol,
                    _ => false,
                },
                _ => false,
            }
        }
    }
}

/// 行级验证：快照绑定 + 行存在 + 单元格对值 + 宣称受闸。
pub fn validate_row_verify(input: &RowVerifyInput) -> RowVerifyReport {
    let mut failure_reasons = Vec::new();
    let mut rejection_reasons = Vec::new();
    let mut verified_ids = Vec::new();
    let mut unverified_ids = Vec::new();
    let mut aggregate_only_ids = Vec::new();

    if input.findings.is_empty() {
        failure_reasons.push("finding 集为空".to_string());
    }
    if input.snapshot.dataset_hash.trim().is_empty() {
        rejection_reasons.push("数据集快照哈希为空，整批拒绝".to_string());
    }

    let mut seen = BTreeSet::new();
    for finding in &input.findings {
        let id = finding.id.trim();
        if id.is_empty() {
            failure_reasons.push("finding id 为空".to_string());
            continue;
        }
        if !seen.insert(id.to_string()) {
            failure_reasons.push(format!("finding id 重复：{id}"));
            unverified_ids.push(id.to_string());
            continue;
        }
        // AC-1 快照绑定：哈希不一致整批拒绝，不拿旧快照验新数据。
        if finding.dataset_hash.trim() != input.snapshot.dataset_hash.trim() {
            rejection_reasons.push(format!("{id} 数据集哈希与当前快照不一致，整批拒绝"));
            unverified_ids.push(id.to_string());
            continue;
        }
        let Some(row_ref) = &finding.row_ref else {
            // AC-4 无引用不冒充：只能标 aggregate-only 且须带可重算口径。
            if finding.level == FindingLevel::RowVerified {
                rejection_reasons.push(format!("{id} 无行引用却宣称 row-verified，拒绝"));
                unverified_ids.push(id.to_string());
            } else if finding.aggregate_basis.trim().is_empty() {
                failure_reasons.push(format!("{id} 无行引用且无聚合可重算口径"));
                unverified_ids.push(id.to_string());
            } else {
                aggregate_only_ids.push(id.to_string());
            }
            continue;
        };
        // AC-2 行存在：基准未声明、非整数、负数、越界逐条点名。
        let Some(base) = row_ref.base else {
            failure_reasons.push(format!("{id} 行号基准未声明（0/1-based 须显式）"));
            unverified_ids.push(id.to_string());
            continue;
        };
        let raw = row_ref.row_number;
        if !raw.is_finite() || raw.fract() != 0.0 {
            failure_reasons.push(format!("{id} 行号非整数：{raw}"));
            unverified_ids.push(id.to_string());
            continue;
        }
        let index = match base {
            RowBase::Zero => raw,
            RowBase::One => raw - 1.0,
        };
        if index < 0.0 || index >= input.snapshot.rows.len() as f64 {
            failure_reasons.push(format!(
                "{id} 行号越界：{raw}（快照共 {} 行）",
                input.snapshot.rows.len()
            ));
            unverified_ids.push(id.to_string());
            continue;
        }
        let row = &input.snapshot.rows[index as usize];
        let Some(col) = input
            .snapshot
            .columns
            .iter()
            .position(|c| c == row_ref.column.trim())
        else {
            failure_reasons.push(format!("{id} 列不存在：{}", row_ref.column.trim()));
            unverified_ids.push(id.to_string());
            continue;
        };
        let actual = row.get(col).cloned().unwrap_or(None);
        let rule = row_ref.rule.unwrap_or(CellRule::ByteEqual);
        if cell_matches(&row_ref.claimed_value, &actual, rule) {
            verified_ids.push(id.to_string());
        } else {
            // AC-3 单元格对不上点名列与期望/实际，敏感列只报哈希。
            if row_ref.sensitive {
                failure_reasons.push(format!(
                    "{id} 列 {} 单元格对不上（敏感列只报哈希：声称 {} / 实际 {}）",
                    row_ref.column.trim(),
                    value_hash(&row_ref.claimed_value),
                    value_hash(&actual)
                ));
            } else {
                failure_reasons.push(format!(
                    "{id} 列 {} 单元格对不上：声称 {:?} / 实际 {:?}",
                    row_ref.column.trim(),
                    row_ref.claimed_value,
                    actual
                ));
            }
            unverified_ids.push(id.to_string());
        }
    }

    // AC-5/AC-7 宣称受闸：部分通过不得宣称全部已验证，
    // verified 只证引用对得上，宣称结论已证实恒拒绝。
    match input.claim {
        BatchClaim::None => {}
        BatchClaim::AllVerified | BatchClaim::ReferenceChecked => {
            if !unverified_ids.is_empty()
                || !aggregate_only_ids.is_empty()
                || verified_ids.is_empty()
            {
                rejection_reasons.push(
                    "有条目未通过行级核对或仅聚合，不得宣称全部已验证/引用已核对".to_string(),
                );
            }
        }
        BatchClaim::ConclusionProven => {
            rejection_reasons.push("verified 只证明引用对得上，不得宣称结论已证实".to_string());
        }
    }

    let verdict = if !rejection_reasons.is_empty() {
        Verdict::Rejected
    } else if failure_reasons.is_empty() && unverified_ids.is_empty() {
        Verdict::Passed
    } else {
        Verdict::Failed
    };
    RowVerifyReport {
        verdict,
        verified_ids,
        unverified_ids,
        aggregate_only_ids,
        failure_reasons,
        rejection_reasons,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finding(id: &str, row: f64, claimed: &str) -> Finding {
        Finding {
            id: id.to_string(),
            dataset_hash: "hash-a".to_string(),
            row_ref: Some(RowRef {
                row_number: row,
                base: Some(RowBase::Zero),
                column: "score".to_string(),
                claimed_value: Some(claimed.to_string()),
                rule: None,
                sensitive: false,
            }),
            level: FindingLevel::RowVerified,
            aggregate_basis: String::new(),
        }
    }

    fn input() -> RowVerifyInput {
        RowVerifyInput {
            snapshot: Snapshot {
                dataset_hash: "hash-a".to_string(),
                columns: vec!["name".to_string(), "score".to_string()],
                rows: vec![
                    vec![Some("甲".to_string()), Some("10".to_string())],
                    vec![Some("乙".to_string()), Some("20".to_string())],
                ],
            },
            findings: vec![finding("f1", 0.0, "10"), finding("f2", 1.0, "20")],
            claim: BatchClaim::AllVerified,
        }
    }

    #[test]
    fn all_rows_verified_passes() {
        let report = validate_row_verify(&input());
        assert_eq!(report.verdict, Verdict::Passed);
        assert_eq!(report.verified_ids.len(), 2);
    }

    #[test]
    fn hash_mismatch_rejects_batch() {
        let mut case = input();
        case.findings[0].dataset_hash = "hash-old".to_string();
        let report = validate_row_verify(&case);
        assert_eq!(report.verdict, Verdict::Rejected);
        assert!(report.unverified_ids.contains(&"f1".to_string()));
    }

    #[test]
    fn out_of_range_row_named_unverified() {
        let mut case = input();
        case.findings[0] = finding("f1", 99.0, "10");
        let report = validate_row_verify(&case);
        assert_ne!(report.verdict, Verdict::Passed);
        assert!(report.failure_reasons.iter().any(|r| r.contains("越界")));
        assert_eq!(report.verified_ids, vec!["f2".to_string()]);
    }

    #[test]
    fn undeclared_base_and_non_integer_rejected() {
        let mut case = input();
        case.findings[0].row_ref.as_mut().unwrap().base = None;
        case.findings[1] = finding("f2", 0.5, "20");
        let report = validate_row_verify(&case);
        assert_eq!(report.unverified_ids.len(), 2);
        assert!(report.verified_ids.is_empty());
    }

    #[test]
    fn cell_mismatch_named_with_values() {
        let mut case = input();
        case.findings[1] = finding("f2", 1.0, "21");
        let report = validate_row_verify(&case);
        assert!(report
            .failure_reasons
            .iter()
            .any(|r| r.contains("score") && r.contains("21") && r.contains("20")));
    }

    #[test]
    fn tolerance_and_trim_rules_pass() {
        let mut case = input();
        case.findings[0] = finding("f1", 0.0, "10.04");
        case.findings[0].row_ref.as_mut().unwrap().rule = Some(CellRule::NumericTolerance(0.05));
        case.findings[1] = finding("f2", 1.0, " 20 ");
        case.findings[1].row_ref.as_mut().unwrap().rule = Some(CellRule::Trim);
        assert_eq!(validate_row_verify(&case).verdict, Verdict::Passed);
    }

    #[test]
    fn sensitive_column_not_echoed() {
        let mut case = input();
        case.findings[0] = finding("f1", 0.0, "secret-claimed");
        case.findings[0].row_ref.as_mut().unwrap().sensitive = true;
        let report = validate_row_verify(&case);
        assert!(report
            .failure_reasons
            .iter()
            .all(|r| !r.contains("secret-claimed")));
        assert!(report.failure_reasons.iter().any(|r| r.contains("哈希")));
    }

    #[test]
    fn no_reference_cannot_claim_row_verified() {
        let mut case = input();
        case.findings[0].row_ref = None;
        let report = validate_row_verify(&case);
        assert_eq!(report.verdict, Verdict::Rejected);
        case.findings[0].level = FindingLevel::AggregateOnly;
        case.findings[0].aggregate_basis = "count(rows) 可重算".to_string();
        case.claim = BatchClaim::None;
        let report = validate_row_verify(&case);
        assert_eq!(report.aggregate_only_ids, vec!["f1".to_string()]);
    }

    #[test]
    fn partial_pass_cannot_claim_all_verified() {
        let mut case = input();
        case.findings[1] = finding("f2", 1.0, "21");
        let report = validate_row_verify(&case);
        assert_eq!(report.verdict, Verdict::Rejected);
        assert_eq!(report.verified_ids.len(), 1);
        assert_eq!(report.unverified_ids.len(), 1);
    }

    #[test]
    fn planted_bad_row_and_bad_cell_both_caught() {
        // AC-6 核心验收：不存在行号 + 单元格对不上，两条都拦下，
        // 正常条通过；宣称结论已证实恒拒绝。
        let mut case = input();
        case.findings.push(finding("bad-row", 42.0, "10"));
        case.findings.push(finding("bad-cell", 0.0, "999"));
        case.claim = BatchClaim::ConclusionProven;
        let report = validate_row_verify(&case);
        assert_eq!(report.verdict, Verdict::Rejected);
        assert_eq!(report.verified_ids.len(), 2);
        assert_eq!(report.unverified_ids.len(), 2);
    }
}
