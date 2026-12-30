//! 判定器失效与旧结论作废（Selvage 失效规则吸收，动态 2026-12-30）。
//!
//! 判定器爆出假阳性后，它此前发出的结论回执不能再信——回执自称
//! proven 也只是坏版本写下的。本模块纯校验：回执绑定判定器版本与
//! 被测物 hash，失效通知命中即作废，重跑必须关缓存、用修复版本、
//! 对同一被测物从干净输入重跑。规格见
//! `docs/sdd/verdict-invalidation/spec.md`。

/// 一条结论回执的绑定信息：谁判的、哪个版本、对哪个被测物。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceiptBinding {
    pub judge_name: String,
    pub judge_version: String,
    pub subject_hash: String,
    /// 回执自称的结论（如 proven/通过）。作废判定不看它：
    /// 坏版本写下的 proven 同样作废。
    pub claimed_proven: bool,
}

/// 判定器失效通知：点名受影响版本清单与修复版本。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidationNotice {
    pub judge_name: String,
    pub affected_versions: Vec<String>,
    pub fixed_in_version: String,
    pub reason: String,
}

/// 旧结论的存废判定。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerdictStatus {
    /// 绑定完整且未被失效通知命中。
    Valid,
    /// 命中失效通知：作废，必须无缓存重跑后才有新结论。
    Invalidated { reason: String },
    /// 绑定缺失：说不清是谁判的，不得宣称有效。
    Unknown { missing: Vec<&'static str> },
}

/// 判定一条回执在失效通知（可多份）下的存废。
pub fn assess(binding: &ReceiptBinding, notices: &[InvalidationNotice]) -> VerdictStatus {
    let mut missing = Vec::new();
    if binding.judge_name.trim().is_empty() {
        missing.push("judge_name");
    }
    if binding.judge_version.trim().is_empty() {
        missing.push("judge_version");
    }
    if binding.subject_hash.trim().is_empty() {
        missing.push("subject_hash");
    }
    if !missing.is_empty() {
        return VerdictStatus::Unknown { missing };
    }
    for notice in notices {
        if !notice_is_well_formed(notice) {
            continue;
        }
        if notice.judge_name == binding.judge_name
            && notice
                .affected_versions
                .iter()
                .any(|v| v == &binding.judge_version)
        {
            return VerdictStatus::Invalidated {
                reason: format!(
                    "判定器 {} {} 已被失效通知作废（修复于 {}）：{}",
                    binding.judge_name,
                    binding.judge_version,
                    notice.fixed_in_version,
                    notice.reason
                ),
            };
        }
    }
    VerdictStatus::Valid
}

/// 失效通知本身必须点名判定器、受影响版本与修复版本，
/// 否则不作废任何结论——含糊的通知不能误伤。
fn notice_is_well_formed(notice: &InvalidationNotice) -> bool {
    !notice.judge_name.trim().is_empty()
        && !notice.affected_versions.is_empty()
        && notice
            .affected_versions
            .iter()
            .all(|v| !v.trim().is_empty())
        && !notice.fixed_in_version.trim().is_empty()
        && !notice
            .affected_versions
            .iter()
            .any(|v| v == &notice.fixed_in_version)
}

/// 作废结论的重跑计划校验。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RerunPlan {
    pub judge_version: String,
    pub subject_hash: String,
    /// 是否复用作废结论的缓存/证明。必须为 false。
    pub reuse_cache: bool,
}

/// 校验重跑计划：关缓存、用修复版本（不在受影响清单内）、
/// 对同一被测物 hash。任一不满足逐条点名拒绝。
pub fn validate_rerun(
    binding: &ReceiptBinding,
    notice: &InvalidationNotice,
    plan: &RerunPlan,
) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();
    if plan.reuse_cache {
        errors.push("重跑不得复用作废结论的缓存/证明，必须从干净输入重跑".to_string());
    }
    if plan.judge_version.trim().is_empty() {
        errors.push("重跑计划缺判定器版本".to_string());
    } else if notice
        .affected_versions
        .iter()
        .any(|v| v == &plan.judge_version)
    {
        errors.push(format!(
            "重跑版本 {} 仍在受影响清单内，须用修复版本 {} 或更新",
            plan.judge_version, notice.fixed_in_version
        ));
    }
    if plan.subject_hash != binding.subject_hash {
        errors.push("被测物 hash 与原回执不一致，这不是同一结论的重验".to_string());
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// 宣称闸门：只有 Valid 才能被宣称为有效/已证明；
/// 作废或未知状态宣称有效恒拒绝。
pub fn claim_allowed(status: &VerdictStatus) -> bool {
    matches!(status, VerdictStatus::Valid)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn binding() -> ReceiptBinding {
        ReceiptBinding {
            judge_name: "assay-judge".to_string(),
            judge_version: "1.0.0".to_string(),
            subject_hash: "sha256:abc".to_string(),
            claimed_proven: true,
        }
    }

    fn notice() -> InvalidationNotice {
        InvalidationNotice {
            judge_name: "assay-judge".to_string(),
            affected_versions: vec!["0.9.0".to_string(), "1.0.0".to_string()],
            fixed_in_version: "1.1.1".to_string(),
            reason: "旧版能把假规则报成已证明".to_string(),
        }
    }

    #[test]
    fn missing_binding_is_unknown_not_valid() {
        let mut b = binding();
        b.judge_version = String::new();
        b.subject_hash = "  ".to_string();
        match assess(&b, &[]) {
            VerdictStatus::Unknown { missing } => {
                assert_eq!(missing, vec!["judge_version", "subject_hash"]);
            }
            other => panic!("expected Unknown, got {other:?}"),
        }
    }

    #[test]
    fn affected_version_invalidated_despite_claimed_proven() {
        match assess(&binding(), &[notice()]) {
            VerdictStatus::Invalidated { reason } => {
                assert!(reason.contains("1.0.0"));
                assert!(reason.contains("1.1.1"));
            }
            other => panic!("expected Invalidated, got {other:?}"),
        }
    }

    #[test]
    fn unaffected_version_stays_valid() {
        let mut b = binding();
        b.judge_version = "1.1.1".to_string();
        assert_eq!(assess(&b, &[notice()]), VerdictStatus::Valid);
    }

    #[test]
    fn other_judge_not_hit() {
        let mut b = binding();
        b.judge_name = "other-judge".to_string();
        assert_eq!(assess(&b, &[notice()]), VerdictStatus::Valid);
    }

    #[test]
    fn malformed_notice_invalidates_nothing() {
        let mut n = notice();
        n.affected_versions = Vec::new();
        assert_eq!(assess(&binding(), &[n]), VerdictStatus::Valid);
        let mut n = notice();
        n.fixed_in_version = "1.0.0".to_string();
        assert_eq!(assess(&binding(), &[n]), VerdictStatus::Valid);
    }

    #[test]
    fn clean_rerun_plan_accepted() {
        let plan = RerunPlan {
            judge_version: "1.1.1".to_string(),
            subject_hash: "sha256:abc".to_string(),
            reuse_cache: false,
        };
        assert!(validate_rerun(&binding(), &notice(), &plan).is_ok());
    }

    #[test]
    fn cache_reuse_rejected() {
        let plan = RerunPlan {
            judge_version: "1.1.1".to_string(),
            subject_hash: "sha256:abc".to_string(),
            reuse_cache: true,
        };
        let errors = validate_rerun(&binding(), &notice(), &plan).unwrap_err();
        assert!(errors.iter().any(|e| e.contains("缓存")));
    }

    #[test]
    fn affected_version_rerun_rejected() {
        let plan = RerunPlan {
            judge_version: "1.0.0".to_string(),
            subject_hash: "sha256:abc".to_string(),
            reuse_cache: false,
        };
        let errors = validate_rerun(&binding(), &notice(), &plan).unwrap_err();
        assert!(errors.iter().any(|e| e.contains("受影响清单")));
    }

    #[test]
    fn changed_subject_hash_rejected() {
        let plan = RerunPlan {
            judge_version: "1.1.1".to_string(),
            subject_hash: "sha256:xyz".to_string(),
            reuse_cache: false,
        };
        let errors = validate_rerun(&binding(), &notice(), &plan).unwrap_err();
        assert!(errors.iter().any(|e| e.contains("hash")));
    }

    #[test]
    fn claim_gate_only_valid() {
        assert!(claim_allowed(&VerdictStatus::Valid));
        assert!(!claim_allowed(&assess(&binding(), &[notice()])));
        let mut b = binding();
        b.judge_name = String::new();
        assert!(!claim_allowed(&assess(&b, &[])));
    }
}
