//! 蒸馏来源登记闸（规格 docs/sdd/distill-source/spec.md）。
//!
//! 纯校验，无 IO：只消费语料登记里已声明的来源与许可字段。
//! 数据集或评测语料含模型生成内容时，来源模型与版本、生成方式、
//! 使用许可依据、占比与可剔除性缺一，结论只能标「来源未明」，
//! 不得宣称自有 / 独立 / 干净；条款明示禁止训练用途且无书面许可
//! 直接拒绝并点名条款，不降级放行。与 data_rights 分工：三权管
//! 权利字段，本模块管「模型输出进训练 / 评测」的来源与许可；
//! 与 vendor_preflight / contamination_audit 不重复判定。
//! 阈值由调用方预登记传入，本模块不写死容差。

/// 模型内容进入语料的生成方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GenerationMode {
    /// 直采模型输出。
    DirectOutput,
    /// 模型改写既有文本。
    Rewrite,
    /// 模型只辅助标注，正文非模型生成。
    AnnotationAssist,
}

impl GenerationMode {
    fn label(self) -> &'static str {
        match self {
            GenerationMode::DirectOutput => "直采输出",
            GenerationMode::Rewrite => "改写",
            GenerationMode::AnnotationAssist => "标注辅助",
        }
    }
}

/// 使用许可依据。条款指针与书面许可至少其一才算有依据；
/// 条款明示禁止训练用途时单独登记，靠书面许可才可解除。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LicenseBasis {
    /// 条款原文指针（URL 或文档定位），且条款未禁止训练用途。
    TermsPointer(String),
    /// 条款明示禁止训练用途，附禁止条款定位；无书面许可恒拒绝。
    ProhibitedByTerms { clause: String },
    /// 许可依据未登记。
    Missing,
}

/// 内容的取得渠道。用个人账号或第三方转供绕过访问限制是红旗。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AcquisitionChannel {
    /// 官方 API 或官方授权渠道。
    Official,
    /// 个人账号采集。
    PersonalAccount,
    /// 第三方聚合服务转供。
    ThirdPartyResupply,
    /// 渠道未登记。
    Unknown,
}

/// 一份模型生成内容的来源登记。
#[derive(Debug, Clone)]
pub struct ModelContentEntry {
    /// 来源模型名，缺失为 None。
    pub source_model: Option<String>,
    /// 来源模型版本，缺失为 None。
    pub source_version: Option<String>,
    /// 生成方式，缺失为 None。
    pub mode: Option<GenerationMode>,
    pub license: LicenseBasis,
    /// 书面许可指针；条款禁止训练用途时靠它解除拒绝。
    pub written_permission: Option<String>,
    /// 该部分占语料的百分比（0..=100），缺失为 None。
    pub share_percent: Option<f64>,
    /// 该部分能否从语料中剔除，缺失为 None。
    pub removable: Option<bool>,
    pub channel: AcquisitionChannel,
    /// 第三方转供时的上游模型，缺失为 None。
    pub upstream_model: Option<String>,
    /// 第三方转供时的上游许可链指针，缺失为 None。
    pub upstream_license_ref: Option<String>,
    /// 取得时是否绕过了访问限制（个人账号 / 转供绕过均算）。
    pub bypassed_access_restriction: bool,
    /// 来源访问可被撤销（条款保留撤销权）。
    pub access_revocable: bool,
    /// 条款含审计条款，来源须持续接受核查。
    pub audit_clause: bool,
}

/// 语料对外宣称的来源。宣称越强，闸门越严。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CorpusClaim {
    /// 不宣称来源结论，只报登记现状。
    None,
    /// 宣称人工编写。
    HumanWritten,
    /// 宣称自有 / 独立 / 干净。
    OwnIndependentClean,
    /// 宣称合规采集。
    CompliantCollection,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DistillVerdict {
    /// 登记齐全、许可有据、无红旗，可按宣称放行。
    Accepted,
    /// 能报，但须附持续风险说明（访问可撤销 / 审计条款）。
    Downgraded,
    /// 登记缺项或许可链断裂：只能标「来源未明」。
    SourceUnknown,
    /// 条款禁止、宣称与登记不一致或绕过红旗，拒绝放行。
    Rejected,
}

#[derive(Debug, Clone)]
pub struct DistillInput {
    /// 语料是否含模型生成内容（含标注辅助）。
    pub contains_model_content: bool,
    pub claim: CorpusClaim,
    pub entries: Vec<ModelContentEntry>,
    /// 预登记的人工宣称容差（百分比）：宣称人工编写时，
    /// 登记的模型内容总占比超过它即判宣称与登记不一致。
    pub human_claim_tolerance_percent: f64,
}

#[derive(Debug, Clone)]
pub struct DistillOutcome {
    pub verdict: DistillVerdict,
    /// 逐条点名的问题与风险，拒绝 / 降级 / 来源未明都须给出。
    pub findings: Vec<String>,
}

fn non_empty(value: &Option<String>) -> bool {
    value.as_deref().is_some_and(|s| !s.trim().is_empty())
}

/// 校验一份语料的蒸馏来源登记。纯函数：同输入同结论。
pub fn check_distill_source(input: &DistillInput) -> DistillOutcome {
    let mut findings: Vec<String> = Vec::new();
    let mut rejected = false;
    let mut source_unknown = false;
    let mut persistent_risk = false;

    if !input.contains_model_content && input.entries.is_empty() {
        return DistillOutcome {
            verdict: DistillVerdict::Accepted,
            findings,
        };
    }
    if input.contains_model_content && input.entries.is_empty() {
        findings.push("语料含模型生成内容但无来源登记，来源未明".to_string());
        source_unknown = true;
    }
    if !input.contains_model_content && !input.entries.is_empty() {
        findings.push("声明不含模型生成内容却附模型来源登记，声明与登记不一致".to_string());
        rejected = true;
    }

    let mut total_share = 0.0_f64;
    for (index, entry) in input.entries.iter().enumerate() {
        let nth = index + 1;
        let mut missing: Vec<&str> = Vec::new();
        if !non_empty(&entry.source_model) {
            missing.push("来源模型");
        }
        if !non_empty(&entry.source_version) {
            missing.push("来源模型版本");
        }
        if entry.mode.is_none() {
            missing.push("生成方式");
        }
        match &entry.license {
            LicenseBasis::TermsPointer(pointer) if !pointer.trim().is_empty() => {}
            LicenseBasis::TermsPointer(_) => missing.push("使用许可依据"),
            LicenseBasis::Missing => {
                if !non_empty(&entry.written_permission) {
                    missing.push("使用许可依据");
                }
            }
            LicenseBasis::ProhibitedByTerms { clause } => {
                if clause.trim().is_empty() {
                    missing.push("禁止条款定位");
                }
                if non_empty(&entry.written_permission) {
                    findings.push(format!(
                        "第 {nth} 项条款禁止训练用途（{clause}），已附书面许可"
                    ));
                } else {
                    findings.push(format!(
                        "第 {nth} 项条款明示禁止训练用途且无书面许可（{clause}），拒绝放行"
                    ));
                    rejected = true;
                }
            }
        }
        match entry.share_percent {
            Some(share) if share.is_finite() && (0.0..=100.0).contains(&share) => {
                total_share += share;
            }
            Some(_) => {
                findings.push(format!("第 {nth} 项占比不是 0..=100 的有限数"));
                rejected = true;
            }
            None => missing.push("占比"),
        }
        if entry.removable.is_none() {
            missing.push("可剔除性");
        }
        if !missing.is_empty() {
            findings.push(format!(
                "第 {nth} 项来源登记缺{}，来源未明",
                missing.join("、")
            ));
            source_unknown = true;
        }

        if entry.channel == AcquisitionChannel::ThirdPartyResupply
            && (!non_empty(&entry.upstream_model) || !non_empty(&entry.upstream_license_ref))
        {
            findings.push(format!(
                "第 {nth} 项为第三方聚合服务转供且无上游模型与许可链，来源未明"
            ));
            source_unknown = true;
        }
        if entry.channel == AcquisitionChannel::Unknown {
            findings.push(format!("第 {nth} 项取得渠道未登记，来源未明"));
            source_unknown = true;
        }
        if entry.bypassed_access_restriction {
            let channel = match entry.channel {
                AcquisitionChannel::PersonalAccount => "个人账号",
                AcquisitionChannel::ThirdPartyResupply => "第三方转供",
                _ => "未登记渠道",
            };
            findings.push(format!(
                "第 {nth} 项以{channel}绕过访问限制取得，红旗：不得宣称合规采集"
            ));
            if input.claim == CorpusClaim::CompliantCollection {
                rejected = true;
            } else {
                source_unknown = true;
            }
        }
        if entry.access_revocable || entry.audit_clause {
            findings.push(format!(
                "第 {nth} 项来源访问可被撤销{}，登记为持续风险，不把一次性拿到数据当长期权利",
                if entry.audit_clause {
                    "且条款含审计条款"
                } else {
                    ""
                }
            ));
            persistent_risk = true;
        }
    }

    if total_share > 100.0 {
        findings.push(format!("模型内容登记总占比 {total_share:.1}% 超过 100%"));
        rejected = true;
    }
    if input.claim == CorpusClaim::HumanWritten
        && !(input.human_claim_tolerance_percent.is_finite()
            && (0.0..=100.0).contains(&input.human_claim_tolerance_percent))
    {
        findings.push(format!(
            "预登记人工宣称容差 {} 不是 0..=100 的有限数，容差失效不得放行人工宣称",
            input.human_claim_tolerance_percent
        ));
        rejected = true;
    }
    if input.claim == CorpusClaim::HumanWritten && total_share > input.human_claim_tolerance_percent
    {
        let modes: Vec<&str> = input
            .entries
            .iter()
            .filter_map(|entry| entry.mode.map(GenerationMode::label))
            .collect();
        findings.push(format!(
            "宣称人工编写，但登记显示模型内容占 {total_share:.1}%（{}），宣称与登记不一致，不得按人工语料评级",
            modes.join("、")
        ));
        rejected = true;
    }
    if source_unknown && input.claim != CorpusClaim::None {
        findings.push("来源未明时不得宣称人工编写、自有 / 独立 / 干净或合规采集".to_string());
        rejected = true;
    }

    let verdict = if rejected {
        DistillVerdict::Rejected
    } else if source_unknown {
        DistillVerdict::SourceUnknown
    } else if persistent_risk {
        DistillVerdict::Downgraded
    } else {
        DistillVerdict::Accepted
    };
    DistillOutcome { verdict, findings }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn complete_entry() -> ModelContentEntry {
        ModelContentEntry {
            source_model: Some("example-model".to_string()),
            source_version: Some("1.0".to_string()),
            mode: Some(GenerationMode::DirectOutput),
            license: LicenseBasis::TermsPointer(
                "https://example.invalid/terms#training".to_string(),
            ),
            written_permission: None,
            share_percent: Some(30.0),
            removable: Some(true),
            channel: AcquisitionChannel::Official,
            upstream_model: None,
            upstream_license_ref: None,
            bypassed_access_restriction: false,
            access_revocable: false,
            audit_clause: false,
        }
    }

    fn input(claim: CorpusClaim, entries: Vec<ModelContentEntry>) -> DistillInput {
        DistillInput {
            contains_model_content: true,
            claim,
            entries,
            human_claim_tolerance_percent: 0.0,
        }
    }

    #[test]
    fn no_model_content_accepted() {
        let outcome = check_distill_source(&DistillInput {
            contains_model_content: false,
            claim: CorpusClaim::HumanWritten,
            entries: Vec::new(),
            human_claim_tolerance_percent: 0.0,
        });
        assert_eq!(outcome.verdict, DistillVerdict::Accepted);
    }

    #[test]
    fn complete_registration_accepted() {
        let outcome = check_distill_source(&input(
            CorpusClaim::OwnIndependentClean,
            vec![complete_entry()],
        ));
        assert_eq!(outcome.verdict, DistillVerdict::Accepted);
        assert!(outcome.findings.is_empty());
    }

    #[test]
    fn missing_registration_is_source_unknown() {
        let outcome = check_distill_source(&input(CorpusClaim::None, Vec::new()));
        assert_eq!(outcome.verdict, DistillVerdict::SourceUnknown);
    }

    #[test]
    fn missing_fields_named_and_block_clean_claim() {
        let mut entry = complete_entry();
        entry.source_version = None;
        entry.license = LicenseBasis::Missing;
        entry.removable = None;
        let outcome = check_distill_source(&input(CorpusClaim::OwnIndependentClean, vec![entry]));
        assert_eq!(outcome.verdict, DistillVerdict::Rejected);
        assert!(outcome.findings.iter().any(|f| f.contains("来源模型版本")));
        assert!(outcome.findings.iter().any(|f| f.contains("使用许可依据")));
        assert!(outcome.findings.iter().any(|f| f.contains("可剔除性")));
    }

    #[test]
    fn missing_fields_without_claim_only_source_unknown() {
        let mut entry = complete_entry();
        entry.mode = None;
        let outcome = check_distill_source(&input(CorpusClaim::None, vec![entry]));
        assert_eq!(outcome.verdict, DistillVerdict::SourceUnknown);
        assert!(outcome.findings.iter().any(|f| f.contains("生成方式")));
    }

    #[test]
    fn prohibited_terms_without_permission_rejected_and_clause_named() {
        let mut entry = complete_entry();
        entry.license = LicenseBasis::ProhibitedByTerms {
            clause: "条款第 4.2 条：禁止用于训练".to_string(),
        };
        let outcome = check_distill_source(&input(CorpusClaim::None, vec![entry]));
        assert_eq!(outcome.verdict, DistillVerdict::Rejected);
        assert!(outcome.findings.iter().any(|f| f.contains("第 4.2 条")));
    }

    #[test]
    fn prohibited_terms_with_written_permission_accepted() {
        let mut entry = complete_entry();
        entry.license = LicenseBasis::ProhibitedByTerms {
            clause: "条款第 4.2 条：禁止用于训练".to_string(),
        };
        entry.written_permission = Some("书面许可 2026-12-31".to_string());
        let outcome = check_distill_source(&input(CorpusClaim::None, vec![entry]));
        assert_eq!(outcome.verdict, DistillVerdict::Accepted);
    }

    /// 植入负例一：声明人工编写，登记显示 80% 模型直采且许可为空。
    #[test]
    fn planted_human_claim_with_80_percent_direct_output_rejected() {
        let mut entry = complete_entry();
        entry.share_percent = Some(80.0);
        entry.license = LicenseBasis::Missing;
        let outcome = check_distill_source(&input(CorpusClaim::HumanWritten, vec![entry]));
        assert_eq!(outcome.verdict, DistillVerdict::Rejected);
        assert!(outcome
            .findings
            .iter()
            .any(|f| f.contains("宣称与登记不一致") && f.contains("80.0%")));
    }

    /// 植入负例二：第三方聚合转供、无上游模型与许可链。
    #[test]
    fn planted_third_party_resupply_without_chain_source_unknown() {
        let mut entry = complete_entry();
        entry.channel = AcquisitionChannel::ThirdPartyResupply;
        entry.source_model = None;
        entry.source_version = None;
        entry.license = LicenseBasis::Missing;
        let outcome = check_distill_source(&input(CorpusClaim::None, vec![entry]));
        assert_eq!(outcome.verdict, DistillVerdict::SourceUnknown);
        assert!(outcome.findings.iter().any(|f| f.contains("许可链")));
    }

    #[test]
    fn third_party_resupply_with_full_chain_accepted() {
        let mut entry = complete_entry();
        entry.channel = AcquisitionChannel::ThirdPartyResupply;
        entry.upstream_model = Some("upstream-model 2.0".to_string());
        entry.upstream_license_ref = Some("上游许可链指针".to_string());
        let outcome = check_distill_source(&input(CorpusClaim::None, vec![entry]));
        assert_eq!(outcome.verdict, DistillVerdict::Accepted);
    }

    #[test]
    fn bypass_via_personal_account_blocks_compliant_claim() {
        let mut entry = complete_entry();
        entry.channel = AcquisitionChannel::PersonalAccount;
        entry.bypassed_access_restriction = true;
        let outcome = check_distill_source(&input(CorpusClaim::CompliantCollection, vec![entry]));
        assert_eq!(outcome.verdict, DistillVerdict::Rejected);
        assert!(outcome.findings.iter().any(|f| f.contains("红旗")));
    }

    #[test]
    fn revocable_access_downgraded_with_persistent_risk() {
        let mut entry = complete_entry();
        entry.access_revocable = true;
        entry.audit_clause = true;
        let outcome = check_distill_source(&input(CorpusClaim::None, vec![entry]));
        assert_eq!(outcome.verdict, DistillVerdict::Downgraded);
        assert!(outcome
            .findings
            .iter()
            .any(|f| f.contains("来源访问可被撤销")));
    }

    #[test]
    fn share_over_100_rejected() {
        let mut first = complete_entry();
        first.share_percent = Some(70.0);
        let mut second = complete_entry();
        second.share_percent = Some(40.0);
        let outcome = check_distill_source(&input(CorpusClaim::None, vec![first, second]));
        assert_eq!(outcome.verdict, DistillVerdict::Rejected);
    }

    #[test]
    fn nan_share_rejected() {
        let mut entry = complete_entry();
        entry.share_percent = Some(f64::NAN);
        let outcome = check_distill_source(&input(CorpusClaim::None, vec![entry]));
        assert_eq!(outcome.verdict, DistillVerdict::Rejected);
    }

    #[test]
    fn human_claim_within_preregistered_tolerance_accepted() {
        let mut entry = complete_entry();
        entry.mode = Some(GenerationMode::AnnotationAssist);
        entry.share_percent = Some(2.0);
        let mut declared = input(CorpusClaim::HumanWritten, vec![entry]);
        declared.human_claim_tolerance_percent = 5.0;
        let outcome = check_distill_source(&declared);
        assert_eq!(outcome.verdict, DistillVerdict::Accepted);
    }

    /// 植入负例三：容差写成 NaN / 无穷 / 超 100，80% 直采也不得
    /// 靠失效容差绕过人工宣称拦截（fail-closed）。
    #[test]
    fn planted_invalid_tolerance_cannot_bypass_human_claim() {
        for tolerance in [f64::NAN, f64::INFINITY, 150.0, -1.0] {
            let mut entry = complete_entry();
            entry.share_percent = Some(80.0);
            let mut declared = input(CorpusClaim::HumanWritten, vec![entry]);
            declared.human_claim_tolerance_percent = tolerance;
            let outcome = check_distill_source(&declared);
            assert_eq!(
                outcome.verdict,
                DistillVerdict::Rejected,
                "容差 {tolerance}"
            );
            assert!(outcome.findings.iter().any(|f| f.contains("容差")));
        }
    }

    #[test]
    fn unknown_channel_is_source_unknown_and_blocks_compliant_claim() {
        let mut entry = complete_entry();
        entry.channel = AcquisitionChannel::Unknown;
        let outcome = check_distill_source(&input(
            CorpusClaim::CompliantCollection,
            vec![entry.clone()],
        ));
        assert_eq!(outcome.verdict, DistillVerdict::Rejected);
        assert!(outcome
            .findings
            .iter()
            .any(|f| f.contains("取得渠道未登记")));
        let outcome = check_distill_source(&input(CorpusClaim::None, vec![entry]));
        assert_eq!(outcome.verdict, DistillVerdict::SourceUnknown);
    }

    #[test]
    fn human_claim_with_missing_share_rejected_not_only_unknown() {
        let mut entry = complete_entry();
        entry.share_percent = None;
        entry.license = LicenseBasis::Missing;
        let outcome = check_distill_source(&input(CorpusClaim::HumanWritten, vec![entry]));
        assert_eq!(outcome.verdict, DistillVerdict::Rejected);
        assert!(outcome.findings.iter().any(|f| f.contains("来源未明")));
    }

    #[test]
    fn prohibited_terms_with_empty_clause_named_missing() {
        let mut entry = complete_entry();
        entry.license = LicenseBasis::ProhibitedByTerms {
            clause: "  ".to_string(),
        };
        entry.written_permission = Some("书面许可 2026-12-31".to_string());
        let outcome = check_distill_source(&input(CorpusClaim::None, vec![entry]));
        assert_eq!(outcome.verdict, DistillVerdict::SourceUnknown);
        assert!(outcome.findings.iter().any(|f| f.contains("禁止条款定位")));
    }

    #[test]
    fn denied_model_content_with_entries_rejected() {
        let outcome = check_distill_source(&DistillInput {
            contains_model_content: false,
            claim: CorpusClaim::HumanWritten,
            entries: vec![complete_entry()],
            human_claim_tolerance_percent: 0.0,
        });
        assert_eq!(outcome.verdict, DistillVerdict::Rejected);
    }
}
