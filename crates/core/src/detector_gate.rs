//! AI 检测分数闸门：真人对照集 + 误报率报告 + 只作线索不定性。
//!
//! 规格见 `docs/sdd/ai-detector-gate/spec.md`。教训来源：真人语音
//! 逐字转写被检测器判为 100% AI 生成（二手复述，失效形状）。
//! 本模块纯校验、无 IO；闸门只拒绝或放行线索用途，不改分数、
//! 不抬不降评级。

/// 误报率默认阈值（万分比）：超过则检测分数连线索也不作。
pub const DEFAULT_MAX_FALSE_POSITIVE_BPS: u32 = 500;

/// 真人对照集结果：检测分数进入评级前必须先过这一关。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HumanControlSet<'a> {
    /// 对照集条目数（真人样本）。
    pub total: u32,
    /// 其中被判为 AI 生成的条目数（误报数）。
    pub false_positives: u32,
    /// 对照集来源说明（真人作者/转写等可核来源），不可为空。
    pub provenance: &'a str,
}

/// 检测分数的用途。枚举里只有线索是可接受的；定性与直接扣分
/// 显式建模出来，是为了让拒绝可点名，而不是靠调用方自觉。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetectorScoreUse {
    /// 只作线索：触发人工复核（唯一可接受用途）。
    LeadOnly,
    /// 以分数定性（判定 AI 生成/真人）——拒绝。
    DefinitiveVerdict,
    /// 据分数直接扣分/降级——拒绝。
    DirectPenalty,
}

/// 闸门输入。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectorGateInput<'a> {
    /// 检测分数（万分比，0..=10000）。极端分数不豁免对照要求。
    pub score_bps: u32,
    /// 真人对照集结果；缺失按未过处理。
    pub control: Option<HumanControlSet<'a>>,
    /// 分数用途；缺失按未过处理。
    pub score_use: Option<DetectorScoreUse>,
    /// 误报率阈值（万分比）；`None` 用默认值。
    pub max_false_positive_bps: Option<u32>,
}

/// 拒绝原因，逐条点名。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DetectorGateError {
    /// 分数超出万分比范围。
    ScoreOutOfRange,
    /// 无真人对照集（极端分数同样拒绝，AC-4）。
    MissingControlSet,
    /// 对照集为空。
    EmptyControlSet,
    /// 对照集来源缺失。
    MissingProvenance,
    /// 误报数大于对照集条目数，数据不一致。
    InconsistentCounts,
    /// 误报率超过阈值：连线索也不作。
    FalsePositiveRateTooHigh { rate_bps: u32, max_bps: u32 },
    /// 用途缺失。
    MissingUse,
    /// 定性用途拒绝（AC-3）。
    DefinitiveUseForbidden,
    /// 直接扣分用途拒绝（AC-3）。
    DirectPenaltyForbidden,
}

/// 校验检测分数可否作为线索进入评级。返回机算误报率（万分比）。
pub fn validate_detector_score(input: &DetectorGateInput) -> Result<u32, DetectorGateError> {
    if input.score_bps > 10_000 {
        return Err(DetectorGateError::ScoreOutOfRange);
    }
    let control = input
        .control
        .as_ref()
        .ok_or(DetectorGateError::MissingControlSet)?;
    if control.total == 0 {
        return Err(DetectorGateError::EmptyControlSet);
    }
    if control.provenance.trim().is_empty() {
        return Err(DetectorGateError::MissingProvenance);
    }
    if control.false_positives > control.total {
        return Err(DetectorGateError::InconsistentCounts);
    }
    // 误报率机算，不接受自报百分比（AC-2）。
    let rate_bps = control.false_positives * 10_000 / control.total;
    let max_bps = input
        .max_false_positive_bps
        .unwrap_or(DEFAULT_MAX_FALSE_POSITIVE_BPS);
    if rate_bps > max_bps {
        return Err(DetectorGateError::FalsePositiveRateTooHigh { rate_bps, max_bps });
    }
    match input.score_use {
        None => Err(DetectorGateError::MissingUse),
        Some(DetectorScoreUse::DefinitiveVerdict) => Err(DetectorGateError::DefinitiveUseForbidden),
        Some(DetectorScoreUse::DirectPenalty) => Err(DetectorGateError::DirectPenaltyForbidden),
        Some(DetectorScoreUse::LeadOnly) => Ok(rate_bps),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn control(total: u32, fp: u32) -> Option<HumanControlSet<'static>> {
        Some(HumanControlSet {
            total,
            false_positives: fp,
            provenance: "真人语音逐字转写集，作者可核",
        })
    }

    fn input<'a>(
        score_bps: u32,
        control: Option<HumanControlSet<'a>>,
        score_use: Option<DetectorScoreUse>,
    ) -> DetectorGateInput<'a> {
        DetectorGateInput {
            score_bps,
            control,
            score_use,
            max_false_positive_bps: None,
        }
    }

    #[test]
    fn lead_only_with_control_passes_and_reports_rate() {
        let rate = validate_detector_score(&input(
            9_800,
            control(200, 4),
            Some(DetectorScoreUse::LeadOnly),
        ))
        .unwrap();
        assert_eq!(rate, 200); // 4/200 = 2%
    }

    #[test]
    fn extreme_score_without_control_rejected() {
        // 100% AI 生成的极端分数，无对照集同样拒绝（AC-4）。
        assert_eq!(
            validate_detector_score(&input(10_000, None, Some(DetectorScoreUse::LeadOnly))),
            Err(DetectorGateError::MissingControlSet)
        );
    }

    #[test]
    fn empty_control_and_missing_provenance_rejected() {
        assert_eq!(
            validate_detector_score(&input(
                5_000,
                control(0, 0),
                Some(DetectorScoreUse::LeadOnly)
            )),
            Err(DetectorGateError::EmptyControlSet)
        );
        let no_prov = Some(HumanControlSet {
            total: 100,
            false_positives: 0,
            provenance: "  ",
        });
        assert_eq!(
            validate_detector_score(&input(5_000, no_prov, Some(DetectorScoreUse::LeadOnly))),
            Err(DetectorGateError::MissingProvenance)
        );
    }

    #[test]
    fn inconsistent_counts_rejected() {
        assert_eq!(
            validate_detector_score(&input(
                5_000,
                control(10, 11),
                Some(DetectorScoreUse::LeadOnly)
            )),
            Err(DetectorGateError::InconsistentCounts)
        );
    }

    #[test]
    fn high_false_positive_rate_rejected_even_as_lead() {
        // 真人对照 100 条误报 30 条 = 30%，超默认 5% 阈值。
        assert_eq!(
            validate_detector_score(&input(
                10_000,
                control(100, 30),
                Some(DetectorScoreUse::LeadOnly)
            )),
            Err(DetectorGateError::FalsePositiveRateTooHigh {
                rate_bps: 3_000,
                max_bps: 500
            })
        );
    }

    #[test]
    fn definitive_and_penalty_uses_rejected() {
        assert_eq!(
            validate_detector_score(&input(
                9_900,
                control(200, 2),
                Some(DetectorScoreUse::DefinitiveVerdict)
            )),
            Err(DetectorGateError::DefinitiveUseForbidden)
        );
        assert_eq!(
            validate_detector_score(&input(
                9_900,
                control(200, 2),
                Some(DetectorScoreUse::DirectPenalty)
            )),
            Err(DetectorGateError::DirectPenaltyForbidden)
        );
    }

    #[test]
    fn rate_exactly_at_threshold_passes_one_bp_over_fails() {
        // 5/100 = 500 bps 恰在阈值：放行；51/1000 = 510 bps：拒绝。
        assert_eq!(
            validate_detector_score(&input(
                10_000,
                control(100, 5),
                Some(DetectorScoreUse::LeadOnly)
            )),
            Ok(500)
        );
        assert_eq!(
            validate_detector_score(&input(
                10_000,
                control(1000, 51),
                Some(DetectorScoreUse::LeadOnly)
            )),
            Err(DetectorGateError::FalsePositiveRateTooHigh {
                rate_bps: 510,
                max_bps: 500
            })
        );
        // 自定义阈值生效：同一误报率在 1000 bps 阈值下放行。
        let mut custom = input(10_000, control(1000, 51), Some(DetectorScoreUse::LeadOnly));
        custom.max_false_positive_bps = Some(1000);
        assert_eq!(validate_detector_score(&custom), Ok(510));
        // 零误报率如实报告 0。
        assert_eq!(
            validate_detector_score(&input(0, control(100, 0), Some(DetectorScoreUse::LeadOnly))),
            Ok(0)
        );
    }

    #[test]
    fn missing_use_and_out_of_range_rejected() {
        assert_eq!(
            validate_detector_score(&input(5_000, control(100, 1), None)),
            Err(DetectorGateError::MissingUse)
        );
        assert_eq!(
            validate_detector_score(&input(
                10_001,
                control(100, 1),
                Some(DetectorScoreUse::LeadOnly)
            )),
            Err(DetectorGateError::ScoreOutOfRange)
        );
    }
}
