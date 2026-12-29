//! 判定器三门槛校验（规格：docs/sdd/verifier-gates/spec.md）。
//!
//! Precision、Recall、排名保真三项任一缺失或不过线，
//! 不给可信等级；闸门只收紧，不改分数、不抬评级。

/// 三门槛的声明值，须在测量前声明，落在 (0, 1]。
#[derive(Debug, Clone, Copy)]
pub struct GateThresholds {
    pub precision_min: f64,
    pub recall_min: f64,
    pub ranking_fidelity_min: f64,
}

/// 一次判定器审计测量。`None` 表示该项未测。
#[derive(Debug, Clone)]
pub struct GateMeasurement {
    pub benchmark_version: String,
    pub precision: Option<f64>,
    pub recall: Option<f64>,
    pub ranking_fidelity: Option<f64>,
    pub sample_size: usize,
    pub ranked_entries: usize,
    pub claims_trusted: bool,
}

/// 校验结果：问题逐条点名，`trusted_allowed` 为真才可给可信等级。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateVerdict {
    pub trusted_allowed: bool,
    pub issues: Vec<String>,
}

fn check_threshold(name: &str, value: f64, issues: &mut Vec<String>) {
    if value.is_nan() || value <= 0.0 || value > 1.0 {
        issues.push(format!("{name} 门槛须落在 (0, 1]，实际 {value}"));
    }
}

fn check_gate(name: &str, measured: Option<f64>, threshold: f64, issues: &mut Vec<String>) -> bool {
    match measured {
        None => {
            issues.push(format!("{name} 未测量，缺失不等于通过"));
            false
        }
        Some(v) if v.is_nan() || !(0.0..=1.0).contains(&v) => {
            issues.push(format!("{name} 测量值须落在 [0, 1]，实际 {v}"));
            false
        }
        Some(v) if v < threshold => {
            issues.push(format!("{name} {v:.3} 低于门槛 {threshold:.3}"));
            false
        }
        Some(_) => true,
    }
}

/// 三门槛校验：任一缺失或不过线，可信等级不成立。
pub fn evaluate_gates(t: &GateThresholds, m: &GateMeasurement) -> GateVerdict {
    let mut issues = Vec::new();
    check_threshold("Precision", t.precision_min, &mut issues);
    check_threshold("Recall", t.recall_min, &mut issues);
    check_threshold("排名保真", t.ranking_fidelity_min, &mut issues);
    if m.benchmark_version.trim().is_empty() {
        issues.push("测量未绑定被审基准版本".to_string());
    }
    if m.sample_size == 0 {
        issues.push("样本量为 0，零样本不算证据".to_string());
    }
    if m.ranked_entries < 2 {
        issues.push("参与排名条目少于 2，排名保真结论不成立".to_string());
    }
    let p = check_gate("Precision", m.precision, t.precision_min, &mut issues);
    let r = check_gate("Recall", m.recall, t.recall_min, &mut issues);
    let f = check_gate(
        "排名保真",
        m.ranking_fidelity,
        t.ranking_fidelity_min,
        &mut issues,
    );
    let trusted_allowed = issues.is_empty() && p && r && f;
    if m.claims_trusted && !trusted_allowed {
        issues.push("宣称可信但三门槛未全过，拒绝".to_string());
    }
    GateVerdict {
        trusted_allowed,
        issues,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thresholds() -> GateThresholds {
        GateThresholds {
            precision_min: 0.9,
            recall_min: 0.9,
            ranking_fidelity_min: 0.85,
        }
    }

    fn passing() -> GateMeasurement {
        GateMeasurement {
            benchmark_version: "bench-v3".to_string(),
            precision: Some(0.95),
            recall: Some(0.93),
            ranking_fidelity: Some(0.9),
            sample_size: 200,
            ranked_entries: 12,
            claims_trusted: true,
        }
    }

    #[test]
    fn all_gates_pass_allows_trusted() {
        let v = evaluate_gates(&thresholds(), &passing());
        assert!(v.trusted_allowed, "{:?}", v.issues);
        assert!(v.issues.is_empty());
    }

    #[test]
    fn missing_gate_blocks_trusted() {
        let mut m = passing();
        m.recall = None;
        m.claims_trusted = false;
        let v = evaluate_gates(&thresholds(), &m);
        assert!(!v.trusted_allowed);
        assert!(v.issues.iter().any(|i| i.contains("Recall 未测量")));
    }

    #[test]
    fn below_threshold_blocks_and_names_gate() {
        let mut m = passing();
        m.ranking_fidelity = Some(0.7);
        m.claims_trusted = false;
        let v = evaluate_gates(&thresholds(), &m);
        assert!(!v.trusted_allowed);
        assert!(v.issues.iter().any(|i| i.contains("排名保真")));
    }

    #[test]
    fn claiming_trusted_while_failing_is_rejected() {
        let mut m = passing();
        m.precision = Some(0.5);
        let v = evaluate_gates(&thresholds(), &m);
        assert!(!v.trusted_allowed);
        assert!(v.issues.iter().any(|i| i.contains("宣称可信")));
    }

    #[test]
    fn trivial_threshold_is_rejected() {
        let mut t = thresholds();
        t.precision_min = 0.0;
        let v = evaluate_gates(&t, &passing());
        assert!(!v.trusted_allowed);
        assert!(v.issues.iter().any(|i| i.contains("门槛须落在")));
    }

    #[test]
    fn out_of_range_measurement_is_rejected() {
        let mut m = passing();
        m.precision = Some(1.2);
        m.claims_trusted = false;
        let v = evaluate_gates(&thresholds(), &m);
        assert!(!v.trusted_allowed);
        assert!(v.issues.iter().any(|i| i.contains("测量值须落在")));
    }

    #[test]
    fn zero_sample_and_single_entry_block() {
        let mut m = passing();
        m.sample_size = 0;
        m.ranked_entries = 1;
        m.claims_trusted = false;
        let v = evaluate_gates(&thresholds(), &m);
        assert!(!v.trusted_allowed);
        assert_eq!(v.issues.len(), 2);
    }

    #[test]
    fn empty_version_blocks() {
        let mut m = passing();
        m.benchmark_version = "  ".to_string();
        m.claims_trusted = false;
        let v = evaluate_gates(&thresholds(), &m);
        assert!(!v.trusted_allowed);
        assert!(v.issues.iter().any(|i| i.contains("版本")));
    }
}
