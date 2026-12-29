//! 黑盒污染审计与未见集对照（规格 docs/sdd/blackbox-contamination/spec.md）。
//!
//! 纯校验，无 IO：只消费探针计数。污染分 = 无上下文答对率；
//! 判定线 = 未见对照集污染分 + 自报边距，阈值不写死；
//! 缺对照判未知，不得宣称无污染；行为证据只报疑似不定性。

use std::collections::BTreeSet;

/// 一篇文档的探针计数：高重叠位置上有/无上下文的答对数。
#[derive(Debug, Default, Clone)]
pub struct ProbeDoc {
    pub id: String,
    pub positions: u32,
    pub correct_with_context: u32,
    pub correct_without_context: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Claim {
    None,
    NoContamination,
    Contaminated,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// 目标分不高出对照判定线且证据齐全。
    Clean,
    /// 目标分高出判定线：行为证据疑似污染，不单独定性。
    Suspected,
    /// 证据缺失或非法，不能下结论。
    Unknown,
    /// 宣称与裁决不符，拒绝放行。
    Rejected,
}

#[derive(Debug, Clone)]
pub struct ContaminationInput {
    pub target: Vec<ProbeDoc>,
    pub control: Vec<ProbeDoc>,
    /// 模型训练截止日 `YYYY-MM-DD`。
    pub model_cutoff_date: String,
    /// 对照集最早发布日期 `YYYY-MM-DD`，须晚于截止日。
    pub control_earliest_date: String,
    pub same_domain: bool,
    /// 声明的每篇探针位置数（上游取 16，assay 只留痕不写死）。
    pub positions_per_doc: u32,
    /// 自报边距：判定线 = 对照分 + 边距，必须为正并附理由。
    pub margin: f64,
    pub margin_rationale: String,
    pub claim: Claim,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ContaminationReport {
    pub verdict: Verdict,
    pub target_score: Option<f64>,
    pub control_score: Option<f64>,
    /// 目标分 - 对照分。
    pub effect: Option<f64>,
    /// 单篇分高出判定线的目标文档，逐篇点名。
    pub flagged_docs: Vec<String>,
    pub unknown_reasons: Vec<String>,
    pub rejection_reasons: Vec<String>,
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

/// 按位置数加权的无上下文答对率；无位置返回 None。
fn score(docs: &[ProbeDoc]) -> Option<f64> {
    let positions: u64 = docs.iter().map(|d| u64::from(d.positions)).sum();
    if positions == 0 {
        return None;
    }
    let correct: u64 = docs
        .iter()
        .map(|d| u64::from(d.correct_without_context))
        .sum();
    Some(correct as f64 / positions as f64)
}

fn check_docs(docs: &[ProbeDoc], label: &str, per_doc: u32, reasons: &mut Vec<String>) {
    let mut seen = BTreeSet::new();
    for doc in docs {
        let id = doc.id.trim();
        if id.is_empty() {
            reasons.push(format!("{label}有文档 id 为空"));
        } else if !seen.insert(id.to_string()) {
            reasons.push(format!("{label}文档 id 重复：{id}"));
        }
        if doc.positions == 0 || doc.positions > per_doc {
            reasons.push(format!("{label}文档 {id} 位置数非法"));
        }
        if doc.correct_with_context > doc.positions
            || doc.correct_without_context > doc.positions
        {
            reasons.push(format!("{label}文档 {id} 答对数超过位置数"));
        }
    }
}

/// 黑盒污染审计：目标分与未见对照分比较，阈值由对照加边距导出。
pub fn audit_contamination(input: &ContaminationInput) -> ContaminationReport {
    let mut unknown_reasons = Vec::new();
    if input.target.is_empty() {
        unknown_reasons.push("目标集为空".to_string());
    }
    if input.control.is_empty() {
        unknown_reasons.push("缺未见对照集".to_string());
    }
    if !input.same_domain {
        unknown_reasons.push("对照集非同领域".to_string());
    }
    if !valid_date(&input.model_cutoff_date) || !valid_date(&input.control_earliest_date) {
        unknown_reasons.push("日期格式非法（只认 YYYY-MM-DD）".to_string());
    } else if input.control_earliest_date <= input.model_cutoff_date {
        unknown_reasons.push("对照集不晚于训练截止日，不能保证未见".to_string());
    }
    if input.positions_per_doc == 0 {
        unknown_reasons.push("每篇探针位置数未声明".to_string());
    }
    if !(input.margin > 0.0 && input.margin < 1.0) {
        unknown_reasons.push("边距必须在 (0, 1) 内".to_string());
    }
    if input.margin_rationale.trim().is_empty() {
        unknown_reasons.push("边距无理由留痕".to_string());
    }
    check_docs(
        &input.target,
        "目标集",
        input.positions_per_doc,
        &mut unknown_reasons,
    );
    check_docs(
        &input.control,
        "对照集",
        input.positions_per_doc,
        &mut unknown_reasons,
    );

    let target_score = score(&input.target);
    let control_score = score(&input.control);
    let effect = match (target_score, control_score) {
        (Some(t), Some(c)) => Some(t - c),
        _ => None,
    };

    let base = if !unknown_reasons.is_empty() {
        Verdict::Unknown
    } else if effect.is_some_and(|e| e > input.margin) {
        Verdict::Suspected
    } else {
        Verdict::Clean
    };

    let flagged_docs = match control_score {
        Some(c) if unknown_reasons.is_empty() => input
            .target
            .iter()
            .filter(|d| {
                d.positions > 0
                    && f64::from(d.correct_without_context) / f64::from(d.positions)
                        > c + input.margin
            })
            .map(|d| d.id.trim().to_string())
            .collect(),
        _ => Vec::new(),
    };

    let mut rejection_reasons = Vec::new();
    match input.claim {
        Claim::NoContamination if base != Verdict::Clean => {
            rejection_reasons.push("未判干净不得宣称无污染".to_string());
        }
        Claim::Contaminated if base != Verdict::Suspected => {
            rejection_reasons.push("未判疑似不得宣称已污染".to_string());
        }
        _ => {}
    }
    let verdict = if rejection_reasons.is_empty() {
        base
    } else {
        Verdict::Rejected
    };

    ContaminationReport {
        verdict,
        target_score,
        control_score,
        effect,
        flagged_docs,
        unknown_reasons,
        rejection_reasons,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(id: &str, positions: u32, with: u32, without: u32) -> ProbeDoc {
        ProbeDoc {
            id: id.to_string(),
            positions,
            correct_with_context: with,
            correct_without_context: without,
        }
    }

    fn input(target: Vec<ProbeDoc>, control: Vec<ProbeDoc>) -> ContaminationInput {
        ContaminationInput {
            target,
            control,
            model_cutoff_date: "2025-01-01".to_string(),
            control_earliest_date: "2025-06-01".to_string(),
            same_domain: true,
            positions_per_doc: 16,
            margin: 0.1,
            margin_rationale: "对照集内波动约 0.05，取两倍".to_string(),
            claim: Claim::None,
        }
    }

    #[test]
    fn suspected_when_effect_above_margin() {
        // 目标无上下文 12/16=0.75，对照 4/16=0.25，effect 0.5 > 0.1。
        let r = audit_contamination(&input(
            vec![doc("t1", 16, 14, 12)],
            vec![doc("c1", 16, 10, 4)],
        ));
        assert_eq!(r.verdict, Verdict::Suspected);
        assert_eq!(r.flagged_docs, vec!["t1".to_string()]);
        assert!((r.effect.unwrap() - 0.5).abs() < 1e-9);
    }

    #[test]
    fn clean_when_effect_below_margin() {
        let r = audit_contamination(&input(
            vec![doc("t1", 16, 10, 5)],
            vec![doc("c1", 16, 10, 4)],
        ));
        assert_eq!(r.verdict, Verdict::Clean);
        assert!(r.flagged_docs.is_empty());
    }

    #[test]
    fn effect_exactly_margin_is_clean() {
        // 目标 0.35、对照 0.25、边距 0.1：等值不高出，判干净。
        let mut i = input(vec![doc("t1", 20, 10, 7)], vec![doc("c1", 20, 10, 5)]);
        i.positions_per_doc = 20;
        let r = audit_contamination(&i);
        assert_eq!(r.verdict, Verdict::Clean);
    }

    #[test]
    fn missing_control_unknown_not_clean() {
        let r = audit_contamination(&input(vec![doc("t1", 16, 14, 12)], vec![]));
        assert_eq!(r.verdict, Verdict::Unknown);
        assert!(!r.unknown_reasons.is_empty());
    }

    #[test]
    fn control_not_after_cutoff_unknown() {
        let mut i = input(vec![doc("t1", 16, 14, 12)], vec![doc("c1", 16, 10, 4)]);
        i.control_earliest_date = "2025-01-01".to_string();
        assert_eq!(audit_contamination(&i).verdict, Verdict::Unknown);
        i.control_earliest_date = "2024-12-31".to_string();
        assert_eq!(audit_contamination(&i).verdict, Verdict::Unknown);
    }

    #[test]
    fn control_day_after_cutoff_ok() {
        let mut i = input(vec![doc("t1", 16, 10, 5)], vec![doc("c1", 16, 10, 4)]);
        i.control_earliest_date = "2025-01-02".to_string();
        assert_eq!(audit_contamination(&i).verdict, Verdict::Clean);
    }

    #[test]
    fn different_domain_unknown() {
        let mut i = input(vec![doc("t1", 16, 10, 5)], vec![doc("c1", 16, 10, 4)]);
        i.same_domain = false;
        assert_eq!(audit_contamination(&i).verdict, Verdict::Unknown);
    }

    #[test]
    fn invalid_counts_unknown() {
        for bad in [
            doc("t1", 16, 17, 5),
            doc("t1", 16, 10, 17),
            doc("t1", 0, 0, 0),
            doc("t1", 17, 10, 5),
        ] {
            let r = audit_contamination(&input(vec![bad], vec![doc("c1", 16, 10, 4)]));
            assert_eq!(r.verdict, Verdict::Unknown);
        }
    }

    #[test]
    fn invalid_margin_unknown() {
        for margin in [0.0, -0.1, 1.0, f64::NAN] {
            let mut i = input(vec![doc("t1", 16, 10, 5)], vec![doc("c1", 16, 10, 4)]);
            i.margin = margin;
            assert_eq!(audit_contamination(&i).verdict, Verdict::Unknown);
        }
        let mut i = input(vec![doc("t1", 16, 10, 5)], vec![doc("c1", 16, 10, 4)]);
        i.margin_rationale = " ".to_string();
        assert_eq!(audit_contamination(&i).verdict, Verdict::Unknown);
    }

    #[test]
    fn flagged_docs_named_individually() {
        // 总分被拉平但单篇高出判定线，仍逐篇点名。
        let r = audit_contamination(&input(
            vec![doc("hot", 16, 14, 12), doc("cold", 16, 8, 2)],
            vec![doc("c1", 16, 10, 4), doc("c2", 16, 10, 4)],
        ));
        assert_eq!(r.flagged_docs, vec!["hot".to_string()]);
    }

    #[test]
    fn claim_gated_by_verdict() {
        let mut i = input(vec![doc("t1", 16, 14, 12)], vec![]);
        i.claim = Claim::NoContamination;
        assert_eq!(audit_contamination(&i).verdict, Verdict::Rejected);

        let mut i = input(vec![doc("t1", 16, 10, 5)], vec![doc("c1", 16, 10, 4)]);
        i.claim = Claim::Contaminated;
        assert_eq!(audit_contamination(&i).verdict, Verdict::Rejected);

        let mut i = input(vec![doc("t1", 16, 10, 5)], vec![doc("c1", 16, 10, 4)]);
        i.claim = Claim::NoContamination;
        assert_eq!(audit_contamination(&i).verdict, Verdict::Clean);

        let mut i = input(vec![doc("t1", 16, 14, 12)], vec![doc("c1", 16, 10, 4)]);
        i.claim = Claim::Contaminated;
        assert_eq!(audit_contamination(&i).verdict, Verdict::Suspected);
    }

    #[test]
    fn duplicate_and_empty_ids_unknown() {
        let r = audit_contamination(&input(
            vec![doc("t1", 16, 10, 5), doc("t1", 16, 10, 5)],
            vec![doc("c1", 16, 10, 4)],
        ));
        assert_eq!(r.verdict, Verdict::Unknown);
        let r = audit_contamination(&input(
            vec![doc(" ", 16, 10, 5)],
            vec![doc("c1", 16, 10, 4)],
        ));
        assert_eq!(r.verdict, Verdict::Unknown);
    }

    #[test]
    fn bad_dates_and_undeclared_positions_unknown() {
        let mut i = input(vec![doc("t1", 16, 10, 5)], vec![doc("c1", 16, 10, 4)]);
        i.model_cutoff_date = "2025/01/01".to_string();
        assert_eq!(audit_contamination(&i).verdict, Verdict::Unknown);
        let mut i = input(vec![doc("t1", 16, 10, 5)], vec![doc("c1", 16, 10, 4)]);
        i.positions_per_doc = 0;
        assert_eq!(audit_contamination(&i).verdict, Verdict::Unknown);
    }

    #[test]
    fn weighted_score_by_positions() {
        // 目标 (8+0)/(16+16)=0.25，对照 4/16=0.25，effect 0 判干净。
        let r = audit_contamination(&input(
            vec![doc("t1", 16, 10, 8), doc("t2", 16, 8, 0)],
            vec![doc("c1", 16, 10, 4)],
        ));
        assert!((r.target_score.unwrap() - 0.25).abs() < 1e-9);
        assert_eq!(r.verdict, Verdict::Clean);
    }
}
