//! 判定器 Rasch 校准（规格 docs/sdd/judge-calibration/spec.md）。
//!
//! 纯校验，无 IO：严厉程度与作品位置分开估、各带标准误；
//! 端点变更先重估严厉再比分数；未签名校准包只试跑，
//! 不当可信凭证。数值用毫 logit 整数，避免浮点口径漂移。

#[derive(Debug, Default, Clone)]
pub struct CalibrationPack {
    pub signed: bool,
    pub signer: String,
    pub pack_hash: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Claim {
    None,
    /// 宣称已校准可比。
    Calibrated,
    /// 宣称校准包为可信凭证。
    TrustedCredential,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// 签名包且各项齐全：可作可信校准结论。
    Trusted,
    /// 未签名包：只试跑，不作可信凭证。
    TrialOnly,
    Rejected,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "四个 bool 是互相独立的校准事实（已重估/跨判定器比较/已做严厉调整/绕过），不是模式 flag；换 enum 会改规格字段形状，不属合并修复范围。"
)]
#[derive(Debug, Clone)]
pub struct CalibrationInput {
    pub judge_endpoint: String,
    pub calibrated_endpoint: String,
    /// 端点变更后是否已重估严厉程度。
    pub recalibrated: bool,
    /// 判定器严厉程度（毫 logit），与作品位置分开估。
    pub severity_milli: Option<i64>,
    pub severity_se_milli: Option<i64>,
    /// 作品在量表上的位置（毫 logit）。
    pub position_milli: Option<i64>,
    pub position_se_milli: Option<i64>,
    pub pack: CalibrationPack,
    /// 是否跨判定器比较，及是否已做严厉调整。
    pub cross_judge_compare: bool,
    pub severity_adjusted: bool,
    pub claim: Claim,
    pub bypass: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalibrationReport {
    pub verdict: Verdict,
    pub rejection_reasons: Vec<String>,
}

pub fn validate(input: &CalibrationInput) -> CalibrationReport {
    let mut reasons: Vec<String> = Vec::new();
    if input.bypass {
        reasons.push("绕过校准校验恒拒绝".into());
    }
    if input.judge_endpoint.trim().is_empty() || input.calibrated_endpoint.trim().is_empty() {
        reasons.push("判定器端点与校准端点必须具名".into());
    }
    if input.severity_milli.is_none() {
        reasons.push("严厉程度缺失：与作品位置分开估，缺一不给结论".into());
    }
    if input.position_milli.is_none() {
        reasons.push("作品位置缺失：只给位置和标准误，缺一不给结论".into());
    }
    for (label, se) in [
        ("严厉程度", input.severity_se_milli),
        ("作品位置", input.position_se_milli),
    ] {
        match se {
            None => reasons.push(format!("{label}标准误缺失")),
            Some(v) if v <= 0 => reasons.push(format!("{label}标准误必须为正")),
            _ => {}
        }
    }
    let endpoint_changed = input.judge_endpoint != input.calibrated_endpoint;
    if endpoint_changed && !input.recalibrated {
        reasons.push("判定器端点已变更但未重估严厉程度，拒绝比较".into());
    }
    if input.cross_judge_compare && !input.severity_adjusted {
        reasons.push("跨判定器比较未做严厉调整，拒绝".into());
    }
    if input.pack.signed
        && (input.pack.signer.trim().is_empty() || input.pack.pack_hash.trim().is_empty())
    {
        reasons.push("签名校准包须具名签名者与包哈希".into());
    }
    if !input.pack.signed && input.claim == Claim::TrustedCredential {
        reasons.push("未签名校准包只能试跑，不能当可信凭证".into());
    }
    if input.claim == Claim::Calibrated
        && (input.severity_milli.is_none()
            || input.position_milli.is_none()
            || input.severity_se_milli.is_none()
            || input.position_se_milli.is_none()
            || (endpoint_changed && !input.recalibrated))
    {
        reasons.push("宣称已校准但严厉/位置/标准误/重估不齐全".into());
    }
    let verdict = if !reasons.is_empty() {
        Verdict::Rejected
    } else if input.pack.signed {
        Verdict::Trusted
    } else {
        Verdict::TrialOnly
    };
    CalibrationReport {
        verdict,
        rejection_reasons: reasons,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok() -> CalibrationInput {
        CalibrationInput {
            judge_endpoint: "judge-a-v2".into(),
            calibrated_endpoint: "judge-a-v2".into(),
            recalibrated: true,
            severity_milli: Some(350),
            severity_se_milli: Some(80),
            position_milli: Some(1200),
            position_se_milli: Some(150),
            pack: CalibrationPack {
                signed: true,
                signer: "assay".into(),
                pack_hash: "abc123".into(),
            },
            cross_judge_compare: false,
            severity_adjusted: false,
            claim: Claim::Calibrated,
            bypass: false,
        }
    }

    #[test]
    fn signed_complete_is_trusted() {
        assert_eq!(validate(&ok()).verdict, Verdict::Trusted);
    }

    #[test]
    fn unsigned_pack_is_trial_only() {
        let mut i = ok();
        i.pack.signed = false;
        i.claim = Claim::None;
        assert_eq!(validate(&i).verdict, Verdict::TrialOnly);
    }

    #[test]
    fn unsigned_claiming_trusted_rejected() {
        let mut i = ok();
        i.pack.signed = false;
        i.claim = Claim::TrustedCredential;
        assert_eq!(validate(&i).verdict, Verdict::Rejected);
    }

    #[test]
    fn missing_severity_rejected() {
        let mut i = ok();
        i.severity_milli = None;
        assert_eq!(validate(&i).verdict, Verdict::Rejected);
    }

    #[test]
    fn missing_position_rejected() {
        let mut i = ok();
        i.position_milli = None;
        assert_eq!(validate(&i).verdict, Verdict::Rejected);
    }

    #[test]
    fn nonpositive_se_rejected() {
        let mut i = ok();
        i.position_se_milli = Some(0);
        assert_eq!(validate(&i).verdict, Verdict::Rejected);
    }

    #[test]
    fn endpoint_change_without_recalibration_rejected() {
        let mut i = ok();
        i.judge_endpoint = "judge-a-v3".into();
        i.recalibrated = false;
        assert_eq!(validate(&i).verdict, Verdict::Rejected);
    }

    #[test]
    fn endpoint_change_with_recalibration_ok() {
        let mut i = ok();
        i.judge_endpoint = "judge-a-v3".into();
        i.recalibrated = true;
        assert_eq!(validate(&i).verdict, Verdict::Trusted);
    }

    #[test]
    fn cross_judge_without_adjustment_rejected() {
        let mut i = ok();
        i.cross_judge_compare = true;
        i.severity_adjusted = false;
        assert_eq!(validate(&i).verdict, Verdict::Rejected);
    }

    #[test]
    fn bypass_always_rejected() {
        let mut i = ok();
        i.bypass = true;
        assert_eq!(validate(&i).verdict, Verdict::Rejected);
    }
}
