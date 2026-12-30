//! LLM 评测复跑门（规格 docs/sdd/eval-rerun-gate/spec.md）。
//!
//! 纯校验，无 IO：只消费一次评测的运行记录。模型快照、
//! 解码参数、方差或置信区间任一缺失，分数只记不可复现、
//! 不进可信评级，并逐条点名缺了什么。

/// 一次 LLM 评测的运行记录：分数之外必须留下的复跑条件。
#[derive(Debug, Default, Clone)]
pub struct EvalRunRecord {
    pub model_id: String,
    /// 钉住的快照标识；latest / default 等可变别名不算钉住。
    pub model_snapshot: String,
    pub temperature: Option<f64>,
    pub seed: Option<u64>,
    pub top_p: Option<f64>,
    pub max_tokens: Option<u32>,
    /// 独立复跑次数；估方差至少要 2 次。
    pub rerun_count: u32,
    pub score: f64,
    pub variance: Option<f64>,
    /// (下界, 上界)，须包含所报分数。
    pub confidence_interval: Option<(f64, f64)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Claim {
    None,
    /// 宣称可复现：要求三项齐全。
    Reproducible,
    /// 宣称可进可信评级：要求三项齐全。
    TrustedRating,
    /// 宣称确定性：还须 temperature=0 且 seed 已记录。
    Deterministic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Reproducible,
    /// 任一复跑条件缺失或非法：只记不可复现，不进可信评级。
    NonReproducible,
    /// 宣称与裁决不符，拒绝放行。
    Rejected,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RerunGateReport {
    pub verdict: Verdict,
    pub enters_trusted_rating: bool,
    /// 缺失或非法的复跑条件，逐条点名。
    pub missing: Vec<String>,
    pub rejection_reasons: Vec<String>,
}

const MUTABLE_ALIASES: [&str; 4] = ["latest", "default", "stable", "current"];

fn check_snapshot(record: &EvalRunRecord, missing: &mut Vec<String>) {
    if record.model_id.trim().is_empty() {
        missing.push("模型标识未记录".to_string());
    }
    let snapshot = record.model_snapshot.trim();
    if snapshot.is_empty() {
        missing.push("模型快照未记录".to_string());
    } else if MUTABLE_ALIASES.contains(&snapshot.to_ascii_lowercase().as_str()) {
        missing.push(format!("模型快照是可变别名，未钉住：{snapshot}"));
    }
}

fn check_decoding(record: &EvalRunRecord, missing: &mut Vec<String>) {
    match record.temperature {
        None => missing.push("temperature 未记录".to_string()),
        Some(t) if !t.is_finite() || !(0.0..=2.0).contains(&t) => {
            missing.push(format!("temperature 非法：{t}"));
        }
        Some(t) => {
            if t != 0.0 && record.seed.is_none() {
                missing.push("seed 未记录且 temperature 非零，随机源未钉住".to_string());
            }
        }
    }
    match record.top_p {
        Some(p) if !p.is_finite() || p <= 0.0 || p > 1.0 => {
            missing.push(format!("top_p 非法：{p}"));
        }
        _ => {}
    }
    if record.max_tokens == Some(0) {
        missing.push("max_tokens 为 0".to_string());
    }
}

fn check_variance(record: &EvalRunRecord, missing: &mut Vec<String>) {
    if !record.score.is_finite() {
        missing.push("分数非有限值".to_string());
    }
    if record.rerun_count < 2 {
        missing.push(format!("复跑次数不足 2：{}", record.rerun_count));
    }
    let variance_ok = match record.variance {
        Some(v) if v.is_finite() && v >= 0.0 => true,
        Some(v) => {
            missing.push(format!("方差非法：{v}"));
            false
        }
        None => false,
    };
    let interval_ok = match record.confidence_interval {
        Some((lo, hi)) if lo.is_finite() && hi.is_finite() && lo <= hi => {
            if record.score.is_finite() && (record.score < lo || record.score > hi) {
                missing.push("置信区间不包含所报分数".to_string());
                false
            } else {
                true
            }
        }
        Some((lo, hi)) => {
            missing.push(format!("置信区间非法：[{lo}, {hi}]"));
            false
        }
        None => false,
    };
    if !variance_ok
        && !interval_ok
        && record.variance.is_none()
        && record.confidence_interval.is_none()
    {
        missing.push("方差与置信区间皆未报".to_string());
    }
}

/// 复跑门：快照、解码、方差三项齐全才可复现、才进可信评级。
pub fn check_eval_rerun(record: &EvalRunRecord, claim: Claim) -> RerunGateReport {
    let mut missing = Vec::new();
    check_snapshot(record, &mut missing);
    check_decoding(record, &mut missing);
    check_variance(record, &mut missing);

    let reproducible = missing.is_empty();
    let mut rejection_reasons = Vec::new();
    match claim {
        Claim::None => {}
        Claim::Reproducible | Claim::TrustedRating => {
            if !reproducible {
                rejection_reasons.push("复跑条件不全，不得宣称可复现或可进可信评级".to_string());
            }
        }
        Claim::Deterministic => {
            if !reproducible {
                rejection_reasons.push("复跑条件不全，不得宣称确定性".to_string());
            } else if record.temperature != Some(0.0) || record.seed.is_none() {
                rejection_reasons.push("宣称确定性须 temperature=0 且 seed 已记录".to_string());
            }
        }
    }

    let verdict = if !rejection_reasons.is_empty() {
        Verdict::Rejected
    } else if reproducible {
        Verdict::Reproducible
    } else {
        Verdict::NonReproducible
    };
    RerunGateReport {
        verdict,
        enters_trusted_rating: verdict == Verdict::Reproducible,
        missing,
        rejection_reasons,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn complete() -> EvalRunRecord {
        EvalRunRecord {
            model_id: "model-x".to_string(),
            model_snapshot: "model-x-2026-12-01".to_string(),
            temperature: Some(0.0),
            seed: Some(42),
            top_p: Some(1.0),
            max_tokens: Some(512),
            rerun_count: 3,
            score: 0.80,
            variance: Some(0.0004),
            confidence_interval: Some((0.76, 0.84)),
        }
    }

    #[test]
    fn complete_record_is_reproducible_and_trusted() {
        let r = check_eval_rerun(&complete(), Claim::TrustedRating);
        assert_eq!(r.verdict, Verdict::Reproducible);
        assert!(r.enters_trusted_rating);
        assert!(r.missing.is_empty());
    }

    #[test]
    fn missing_snapshot_is_named_and_not_trusted() {
        let mut rec = complete();
        rec.model_snapshot = "  ".to_string();
        let r = check_eval_rerun(&rec, Claim::None);
        assert_eq!(r.verdict, Verdict::NonReproducible);
        assert!(!r.enters_trusted_rating);
        assert_eq!(r.missing, vec!["模型快照未记录"]);
    }

    #[test]
    fn mutable_alias_snapshot_does_not_count_as_pinned() {
        let mut rec = complete();
        rec.model_snapshot = "Latest".to_string();
        let r = check_eval_rerun(&rec, Claim::None);
        assert_eq!(r.verdict, Verdict::NonReproducible);
        assert_eq!(r.missing.len(), 1);
        assert!(r.missing[0].contains("可变别名"));
    }

    #[test]
    fn unrecorded_temperature_is_missing() {
        let mut rec = complete();
        rec.temperature = None;
        let r = check_eval_rerun(&rec, Claim::None);
        assert_eq!(r.missing, vec!["temperature 未记录"]);
        assert!(!r.enters_trusted_rating);
    }

    #[test]
    fn out_of_range_temperature_is_missing() {
        let mut rec = complete();
        rec.temperature = Some(2.5);
        let r = check_eval_rerun(&rec, Claim::None);
        assert_eq!(r.missing.len(), 1);
        assert!(r.missing[0].contains("temperature 非法"));
    }

    #[test]
    fn nonzero_temperature_without_seed_is_unpinned() {
        let mut rec = complete();
        rec.temperature = Some(0.7);
        rec.seed = None;
        let r = check_eval_rerun(&rec, Claim::None);
        assert_eq!(r.missing.len(), 1);
        assert!(r.missing[0].contains("随机源未钉住"));
    }

    #[test]
    fn nonzero_temperature_with_seed_passes_decoding() {
        let mut rec = complete();
        rec.temperature = Some(0.7);
        let r = check_eval_rerun(&rec, Claim::Reproducible);
        assert_eq!(r.verdict, Verdict::Reproducible);
    }

    #[test]
    fn no_variance_and_no_interval_is_missing() {
        let mut rec = complete();
        rec.variance = None;
        rec.confidence_interval = None;
        let r = check_eval_rerun(&rec, Claim::None);
        assert_eq!(r.missing, vec!["方差与置信区间皆未报"]);
    }

    #[test]
    fn interval_alone_satisfies_uncertainty() {
        let mut rec = complete();
        rec.variance = None;
        let r = check_eval_rerun(&rec, Claim::None);
        assert_eq!(r.verdict, Verdict::Reproducible);
    }

    #[test]
    fn single_run_cannot_claim_variance() {
        let mut rec = complete();
        rec.rerun_count = 1;
        let r = check_eval_rerun(&rec, Claim::None);
        assert_eq!(r.missing.len(), 1);
        assert!(r.missing[0].contains("复跑次数不足 2"));
    }

    #[test]
    fn interval_excluding_score_is_missing() {
        let mut rec = complete();
        rec.variance = None;
        rec.confidence_interval = Some((0.90, 0.95));
        let r = check_eval_rerun(&rec, Claim::None);
        assert_eq!(r.missing, vec!["置信区间不包含所报分数"]);
    }

    #[test]
    fn claims_are_gated_by_verdict() {
        let mut rec = complete();
        rec.seed = None;
        rec.temperature = Some(0.7);
        let r = check_eval_rerun(&rec, Claim::TrustedRating);
        assert_eq!(r.verdict, Verdict::Rejected);
        assert!(!r.enters_trusted_rating);
        // 确定性宣称比可复现更严：有 seed 但温度非零仍拒绝。
        let r = check_eval_rerun(&complete(), Claim::Deterministic);
        assert_eq!(r.verdict, Verdict::Reproducible);
        let mut rec = complete();
        rec.temperature = Some(0.7);
        let r = check_eval_rerun(&rec, Claim::Deterministic);
        assert_eq!(r.verdict, Verdict::Rejected);
        assert_eq!(r.rejection_reasons.len(), 1);
    }

    #[test]
    fn top_p_boundaries_are_checked() {
        for bad in [0.0, 1.5, f64::NAN] {
            let mut rec = complete();
            rec.top_p = Some(bad);
            let r = check_eval_rerun(&rec, Claim::None);
            assert_eq!(r.missing.len(), 1, "top_p={bad}");
            assert!(r.missing[0].contains("top_p 非法"), "top_p={bad}");
        }
        let mut rec = complete();
        rec.top_p = Some(0.5);
        assert_eq!(
            check_eval_rerun(&rec, Claim::None).verdict,
            Verdict::Reproducible
        );
    }

    #[test]
    fn variance_alone_must_be_valid() {
        let mut rec = complete();
        rec.confidence_interval = None;
        assert_eq!(
            check_eval_rerun(&rec, Claim::None).verdict,
            Verdict::Reproducible
        );
        for bad in [-1.0, f64::NAN] {
            rec.variance = Some(bad);
            let r = check_eval_rerun(&rec, Claim::None);
            assert_eq!(r.missing.len(), 1, "variance={bad}");
            assert!(r.missing[0].contains("方差非法"), "variance={bad}");
        }
    }

    #[test]
    fn interval_alone_must_be_valid() {
        for bad in [(0.84, 0.76), (f64::NAN, 0.84)] {
            let mut rec = complete();
            rec.variance = None;
            rec.confidence_interval = Some(bad);
            let r = check_eval_rerun(&rec, Claim::None);
            assert_eq!(r.missing.len(), 1, "interval={bad:?}");
            assert!(r.missing[0].contains("置信区间非法"), "interval={bad:?}");
        }
    }

    #[test]
    fn score_at_interval_bounds_passes_and_above_fails() {
        for score in [0.76, 0.84] {
            let mut rec = complete();
            rec.variance = None;
            rec.score = score;
            assert_eq!(
                check_eval_rerun(&rec, Claim::None).verdict,
                Verdict::Reproducible
            );
        }
        let mut rec = complete();
        rec.variance = None;
        rec.score = 0.90;
        assert_eq!(
            check_eval_rerun(&rec, Claim::None).missing,
            vec!["置信区间不包含所报分数"]
        );
    }

    #[test]
    fn two_reruns_are_enough_for_variance() {
        let mut rec = complete();
        rec.rerun_count = 2;
        assert_eq!(
            check_eval_rerun(&rec, Claim::None).verdict,
            Verdict::Reproducible
        );
    }
}
