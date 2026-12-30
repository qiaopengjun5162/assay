//! 判定器功效门：先植入已知偏倚验证探针，功效不足只报 Underpowered 不报干净。
//!
//! 规格见 `docs/sdd/judge-power-gate/spec.md`（judgecal 吸收，动态 2026-12-29；
//! 上游未逐行核验，只借形状，口径 assay 自定）。
//! 纯校验：不执行探针、不算功效公式，只查声明之间的一致性与宣称是否越界。

use std::collections::BTreeSet;

/// 一类探针的校准记录：在模拟判定器里植入已知偏倚后探针检出了多少。
#[derive(Debug, Clone, PartialEq)]
pub struct ProbeCalibration {
    pub probe_id: String,
    /// 植入的已知偏倚大小。
    pub planted_effect: f64,
    /// 探针实际检出的偏倚大小。
    pub detected_effect: f64,
    pub sample_size: u64,
}

/// 一类探针的真实审计记录。
#[derive(Debug, Clone, PartialEq)]
pub struct ProbeAudit {
    pub probe_id: String,
    /// 真实判定器上观测到的偏倚大小。
    pub observed_effect: f64,
    pub sample_size: u64,
    /// 该样本量下最小可检出效应（调用方声明）。
    pub min_detectable_effect: f64,
    /// 检出目标效应所需的样本量（调用方声明）。
    pub required_sample_size: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct JudgePowerInput {
    pub judge_version: String,
    pub calibration_version: String,
    /// 预设目标效应：小于它才谈得上「目标以内干净」。
    pub target_effect: f64,
    pub calibrations: Vec<ProbeCalibration>,
    pub audits: Vec<ProbeAudit>,
    /// 调用方是否宣称判定器干净。
    pub claimed_clean: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JudgePowerVerdict {
    /// 校准通过、功效足够、观测效应低于目标效应。不是绝对无偏倚。
    CleanWithinTarget,
    /// 观测效应达到或超过目标效应。
    BiasDetected,
    /// 样本不足以检出目标效应：没查出不等于干净。
    Underpowered,
    /// 探针连植入的已知偏倚都检不出：它的「没查出」不作数。
    ProbeInvalid,
}

fn bad_effect(v: f64) -> bool {
    !v.is_finite() || v < 0.0
}

/// 校验并给出判定。拒绝时逐条点名，空错误集才有判定。
pub fn judge_power_gate(input: &JudgePowerInput) -> Result<JudgePowerVerdict, Vec<String>> {
    let mut errors: Vec<String> = Vec::new();

    if input.judge_version.trim().is_empty() {
        errors.push("judge_version 为空".to_string());
    }
    if input.calibration_version.trim().is_empty() {
        errors.push("calibration_version 为空".to_string());
    }
    if !input.judge_version.trim().is_empty()
        && !input.calibration_version.trim().is_empty()
        && input.judge_version != input.calibration_version
    {
        errors.push(format!(
            "校准版本 {} 与判定器版本 {} 不一致，旧校准不沿用",
            input.calibration_version, input.judge_version
        ));
    }
    if !input.target_effect.is_finite() || input.target_effect <= 0.0 || input.target_effect > 1.0 {
        errors.push(format!(
            "target_effect {} 不在 (0, 1] 内",
            input.target_effect
        ));
    }
    if input.calibrations.is_empty() {
        errors.push("探针校准集为空".to_string());
    }
    if input.audits.is_empty() {
        errors.push("探针审计集为空".to_string());
    }

    let mut cal_ids: BTreeSet<&str> = BTreeSet::new();
    for c in &input.calibrations {
        if c.probe_id.trim().is_empty() {
            errors.push("校准记录 probe_id 为空".to_string());
        } else if !cal_ids.insert(c.probe_id.as_str()) {
            errors.push(format!("校准记录探针 {} 重复", c.probe_id));
        }
        if bad_effect(c.planted_effect) || c.planted_effect == 0.0 {
            errors.push(format!(
                "探针 {} planted_effect {} 非法（须为有限正数）",
                c.probe_id, c.planted_effect
            ));
        }
        if bad_effect(c.detected_effect) {
            errors.push(format!(
                "探针 {} detected_effect {} 非法",
                c.probe_id, c.detected_effect
            ));
        }
        if c.sample_size == 0 {
            errors.push(format!("探针 {} 校准样本量为 0", c.probe_id));
        }
    }

    let mut audit_ids: BTreeSet<&str> = BTreeSet::new();
    for a in &input.audits {
        if a.probe_id.trim().is_empty() {
            errors.push("审计记录 probe_id 为空".to_string());
        } else if !audit_ids.insert(a.probe_id.as_str()) {
            errors.push(format!("审计记录探针 {} 重复", a.probe_id));
        }
        if bad_effect(a.observed_effect) {
            errors.push(format!(
                "探针 {} observed_effect {} 非法",
                a.probe_id, a.observed_effect
            ));
        }
        if bad_effect(a.min_detectable_effect) || a.min_detectable_effect == 0.0 {
            errors.push(format!(
                "探针 {} min_detectable_effect {} 非法（须为有限正数）",
                a.probe_id, a.min_detectable_effect
            ));
        }
        if a.sample_size == 0 {
            errors.push(format!("探针 {} 审计样本量为 0", a.probe_id));
        }
        if a.required_sample_size == 0 {
            errors.push(format!("探针 {} required_sample_size 为 0", a.probe_id));
        }
    }

    for id in cal_ids.difference(&audit_ids) {
        errors.push(format!("探针 {id} 有校准无审计"));
    }
    for id in audit_ids.difference(&cal_ids) {
        errors.push(format!("探针 {id} 有审计无校准"));
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    // AC-1 校准：植入量不小于目标效应，且检出达到植入量一半以上。
    let mut probe_invalid = false;
    for c in &input.calibrations {
        if c.planted_effect < input.target_effect {
            probe_invalid = true;
        }
        if c.detected_effect < c.planted_effect / 2.0 {
            probe_invalid = true;
        }
    }

    // AC-3 已检出的偏倚不被功效不足掩盖。
    let bias_detected = input
        .audits
        .iter()
        .any(|a| a.observed_effect >= input.target_effect);

    // AC-2 功效：最小可检出效应大于目标，或样本量小于所需，即功效不足。
    let underpowered = input.audits.iter().any(|a| {
        a.min_detectable_effect > input.target_effect || a.sample_size < a.required_sample_size
    });

    let verdict = if probe_invalid {
        JudgePowerVerdict::ProbeInvalid
    } else if bias_detected {
        JudgePowerVerdict::BiasDetected
    } else if underpowered {
        JudgePowerVerdict::Underpowered
    } else {
        JudgePowerVerdict::CleanWithinTarget
    };

    // AC-4 宣称受闸。
    if input.claimed_clean && verdict != JudgePowerVerdict::CleanWithinTarget {
        let reason = match verdict {
            JudgePowerVerdict::Underpowered => {
                "功效不足（underpowered）：样本不足以检出目标效应，没查出不等于干净"
            }
            JudgePowerVerdict::ProbeInvalid => {
                "探针校准未通过：连植入的已知偏倚都检不出，不得宣称干净"
            }
            JudgePowerVerdict::BiasDetected => "已检出达到目标效应的偏倚，不得宣称干净",
            JudgePowerVerdict::CleanWithinTarget => unreachable!(),
        };
        return Err(vec![reason.to_string()]);
    }

    Ok(verdict)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> JudgePowerInput {
        JudgePowerInput {
            judge_version: "judge-v3".to_string(),
            calibration_version: "judge-v3".to_string(),
            target_effect: 0.05,
            calibrations: vec![
                ProbeCalibration {
                    probe_id: "length".to_string(),
                    planted_effect: 0.10,
                    detected_effect: 0.09,
                    sample_size: 400,
                },
                ProbeCalibration {
                    probe_id: "position".to_string(),
                    planted_effect: 0.08,
                    detected_effect: 0.07,
                    sample_size: 400,
                },
            ],
            audits: vec![
                ProbeAudit {
                    probe_id: "length".to_string(),
                    observed_effect: 0.01,
                    sample_size: 500,
                    min_detectable_effect: 0.03,
                    required_sample_size: 400,
                },
                ProbeAudit {
                    probe_id: "position".to_string(),
                    observed_effect: 0.02,
                    sample_size: 500,
                    min_detectable_effect: 0.04,
                    required_sample_size: 400,
                },
            ],
            claimed_clean: false,
        }
    }

    #[test]
    fn powered_and_calibrated_is_clean_within_target() {
        let mut input = base();
        input.claimed_clean = true;
        assert_eq!(
            judge_power_gate(&input),
            Ok(JudgePowerVerdict::CleanWithinTarget)
        );
    }

    #[test]
    fn small_sample_is_underpowered_not_clean() {
        let mut input = base();
        input.audits[0].sample_size = 50;
        assert_eq!(
            judge_power_gate(&input),
            Ok(JudgePowerVerdict::Underpowered)
        );
    }

    #[test]
    fn mde_above_target_is_underpowered() {
        let mut input = base();
        input.audits[1].min_detectable_effect = 0.09;
        assert_eq!(
            judge_power_gate(&input),
            Ok(JudgePowerVerdict::Underpowered)
        );
    }

    #[test]
    fn claiming_clean_when_underpowered_is_rejected() {
        let mut input = base();
        input.audits[0].sample_size = 50;
        input.claimed_clean = true;
        let err = judge_power_gate(&input).unwrap_err();
        assert!(err[0].contains("underpowered"), "{err:?}");
    }

    #[test]
    fn probe_missing_planted_bias_is_invalid() {
        let mut input = base();
        input.calibrations[0].detected_effect = 0.01;
        assert_eq!(
            judge_power_gate(&input),
            Ok(JudgePowerVerdict::ProbeInvalid)
        );
    }

    #[test]
    fn planted_below_target_does_not_calibrate() {
        let mut input = base();
        input.calibrations[0].planted_effect = 0.02;
        input.calibrations[0].detected_effect = 0.02;
        assert_eq!(
            judge_power_gate(&input),
            Ok(JudgePowerVerdict::ProbeInvalid)
        );
    }

    #[test]
    fn detected_bias_not_masked_by_underpowered() {
        let mut input = base();
        input.audits[0].observed_effect = 0.07;
        input.audits[1].sample_size = 10;
        assert_eq!(
            judge_power_gate(&input),
            Ok(JudgePowerVerdict::BiasDetected)
        );
    }

    #[test]
    fn mismatched_probe_sets_and_versions_rejected() {
        let mut input = base();
        input.audits.pop();
        input.calibration_version = "judge-v2".to_string();
        let err = judge_power_gate(&input).unwrap_err();
        assert!(err.iter().any(|e| e.contains("有校准无审计")), "{err:?}");
        assert!(err.iter().any(|e| e.contains("不一致")), "{err:?}");
    }

    #[test]
    fn empty_and_illegal_values_rejected() {
        let mut input = base();
        input.target_effect = 0.0;
        input.calibrations.clear();
        input.audits[0].observed_effect = f64::NAN;
        let err = judge_power_gate(&input).unwrap_err();
        assert!(err.len() >= 3, "{err:?}");
    }
}
