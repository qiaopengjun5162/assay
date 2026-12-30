//! AI4SE 保证工程化纯校验（规格 docs/sdd/ai4se-assurance/spec.md）。
//!
//! 借方法形状：模型输出是待验证的候选，数值由确定性工具
//! 产生或由人给出；证据逐维过、缺维降级；每次生成留可
//! 诘问记录；语法与语义分开报；决策权威显式；长程任务
//! 可中断。只判形状与口径，不执行生成、不写台账。

/// 数值字段的来源类型，逐字段标注，不得缺省。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueSource {
    Undeclared,
    DeterministicTool,
    HumanInput,
    ModelEstimate,
}

/// 报告/回执中的一个数值字段。
#[derive(Debug, Clone)]
pub struct NumericField {
    pub name: String,
    pub source: ValueSource,
    /// 该字段是否被放进可信结论。
    pub in_trusted_conclusion: bool,
}

/// 证据单维判定状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DimStatus {
    Pass,
    Fail,
    Unknown,
}

/// 证据单维判定：状态 + 依据，缺依据不算判定。
#[derive(Debug, Clone)]
pub struct DimVerdict {
    pub status: DimStatus,
    pub basis: String,
}

/// 一条证据的五维判定与生成/判定同源声明。
#[derive(Debug, Clone)]
pub struct EvidenceRecord {
    pub id: String,
    pub relevance: DimVerdict,
    pub sufficiency: DimVerdict,
    pub accuracy: DimVerdict,
    pub timeliness: DimVerdict,
    pub independence: DimVerdict,
    /// 证据生成者标识。
    pub generator: String,
    /// 证据判定者标识，与生成者同源则独立性不成立。
    pub judge: String,
    /// 生成过程是否受控（与判定者隔离）的显式声明。
    pub generation_controlled: bool,
}

/// 可诘问记录：一次生成/判定留一条，缺项不完整。
#[derive(Debug, Clone, Default)]
pub struct InterrogableRecord {
    pub input_hash: String,
    pub assumptions: Vec<String>,
    pub tool_calls: Vec<String>,
    pub verdict: String,
    pub adopter: String,
    pub adoption_basis: String,
}

/// 动作风险类别；高风险含真发布、删数据。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RiskLevel {
    Low,
    High,
}

/// 决策者类别；高风险动作恒为本人。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decider {
    Undeclared,
    HumanOwner,
    Model,
    DeterministicTool,
}

/// 决策权威登记：谁决定、交互模式、信息分布三项。
#[derive(Debug, Clone)]
pub struct Authority {
    pub action: String,
    pub risk: RiskLevel,
    pub decider: Decider,
    pub interaction_mode: String,
    pub info_distribution: String,
    /// 模型是否自报拥有该动作权限，自报恒拒绝。
    pub model_claimed_permission: bool,
}

/// 长程自动化任务的可中断性声明。
#[derive(Debug, Clone)]
pub struct LongTask {
    pub unattended: bool,
    pub has_interrupt_point: bool,
    pub current_stage: String,
    pub actions_done: Vec<String>,
    /// 待确认项是否已声明（可为空清单，但须声明过）。
    pub pending_declared: bool,
}

/// 整批宣称，宣称受闸。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssuranceClaim {
    None,
    /// 宣称结论可信：模型估算数值与无证据时拒绝。
    TrustedConclusion,
    /// 宣称已核实：可诘问记录不完整时拒绝。
    Verified,
    /// 宣称语义通过：语义栏未通过时拒绝。
    SemanticPassed,
}

#[derive(Debug, Clone)]
pub struct AssuranceInput {
    pub numeric_fields: Vec<NumericField>,
    pub evidence: Vec<EvidenceRecord>,
    pub record: InterrogableRecord,
    /// 语法栏：能不能被工具接受。
    pub syntax_passed: bool,
    /// 语义栏：结论是否成立，与语法栏分开报。
    pub semantic_passed: bool,
    pub authority: Authority,
    pub long_task: LongTask,
    pub claim: AssuranceClaim,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Passed,
    Failed,
    Rejected,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssuranceReport {
    pub verdict: Verdict,
    /// 语法栏原样回报，不与语义栏合并。
    pub syntax_passed: bool,
    /// 语义栏原样回报，语法通过不抬升此栏。
    pub semantic_passed: bool,
    /// 证据缺维时结论是否已自动降级。
    pub downgraded: bool,
    pub downgrade_reasons: Vec<String>,
    pub failure_reasons: Vec<String>,
    pub rejection_reasons: Vec<String>,
}

/// 五维的名字与判定，固定顺序逐维过。
fn dims(evidence: &EvidenceRecord) -> [(&'static str, &DimVerdict); 5] {
    [
        ("相关性", &evidence.relevance),
        ("充分性", &evidence.sufficiency),
        ("准确性", &evidence.accuracy),
        ("时效性", &evidence.timeliness),
        ("独立性", &evidence.independence),
    ]
}

/// 保证口径校验：确定性委派、证据五维、可诘问记录、
/// 语法/语义分栏、决策权威、可中断性。
pub fn validate_assurance(input: &AssuranceInput) -> AssuranceReport {
    let mut downgrade_reasons = Vec::new();
    let mut failure_reasons = Vec::new();
    let mut rejection_reasons = Vec::new();

    // AC-1 确定性委派：来源逐字段标注，模型估算不得
    // 冒充工具计算进入可信结论。
    for field in &input.numeric_fields {
        if field.name.trim().is_empty() {
            failure_reasons.push("数值字段缺名字，无法逐字段点名".to_string());
        }
        if field.source == ValueSource::Undeclared {
            failure_reasons.push(format!("数值字段 {} 未标注来源类型", field.name));
        }
        if field.source == ValueSource::ModelEstimate && field.in_trusted_conclusion {
            rejection_reasons.push(format!(
                "数值字段 {} 是模型估算，不得进入可信结论",
                field.name
            ));
        }
    }
    if input.claim == AssuranceClaim::TrustedConclusion && input.evidence.is_empty() {
        rejection_reasons.push("宣称结论可信但无任何证据记录".to_string());
    }

    // AC-2 证据五维：缺依据不算判定，fail/unknown 降级
    // 并写明哪一维；同源不得报独立性通过。
    for evidence in &input.evidence {
        for (dim, verdict) in dims(evidence) {
            if verdict.basis.trim().is_empty() {
                failure_reasons.push(format!("证据 {} 的{dim}维缺判定依据", evidence.id));
            }
            match verdict.status {
                DimStatus::Pass => {}
                DimStatus::Fail => downgrade_reasons
                    .push(format!("证据 {} 的{dim}维判定 fail，结论降级", evidence.id)),
                DimStatus::Unknown => downgrade_reasons.push(format!(
                    "证据 {} 的{dim}维判定 unknown，结论降级",
                    evidence.id
                )),
            }
        }
        let same_source = !evidence.generator.trim().is_empty()
            && evidence.generator.trim() == evidence.judge.trim();
        if evidence.independence.status == DimStatus::Pass && same_source {
            rejection_reasons.push(format!(
                "证据 {} 生成者与判定者同源，独立性不得报通过",
                evidence.id
            ));
        }
        if evidence.independence.status == DimStatus::Pass && !evidence.generation_controlled {
            failure_reasons.push(format!(
                "证据 {} 独立性报通过但未声明生成过程受控",
                evidence.id
            ));
        }
    }

    // AC-3 可诘问记录：六项缺一不完整，不得宣称已核实。
    let record = &input.record;
    let mut missing = Vec::new();
    if record.input_hash.trim().is_empty() {
        missing.push("输入哈希");
    }
    if record.assumptions.is_empty() {
        missing.push("假设清单");
    }
    if record.tool_calls.is_empty() {
        missing.push("工具调用清单");
    }
    if record.verdict.trim().is_empty() {
        missing.push("判定结果");
    }
    if record.adopter.trim().is_empty() {
        missing.push("采纳者");
    }
    if record.adoption_basis.trim().is_empty() {
        missing.push("采纳依据");
    }
    if !missing.is_empty() {
        failure_reasons.push(format!("可诘问记录不完整，缺：{}", missing.join("、")));
        if input.claim == AssuranceClaim::Verified {
            rejection_reasons.push("可诘问记录不完整，不得宣称已核实".to_string());
        }
    }

    // AC-4 语法/语义分开报：语法通过不抬升语义栏。
    if input.claim == AssuranceClaim::SemanticPassed && !input.semantic_passed {
        rejection_reasons.push("语义栏未通过，不得宣称语义通过".to_string());
    }
    if input.semantic_passed && !input.syntax_passed {
        failure_reasons.push("语法栏未通过却报语义通过，两栏口径矛盾".to_string());
    }

    // AC-5 决策权威显式：三项登记齐全，高风险恒本人
    // 决定，模型自报权限恒拒绝。
    let authority = &input.authority;
    if authority.decider == Decider::Undeclared {
        failure_reasons.push(format!("动作 {} 未登记决策者", authority.action));
    }
    if authority.interaction_mode.trim().is_empty() {
        failure_reasons.push(format!("动作 {} 未登记交互模式", authority.action));
    }
    if authority.info_distribution.trim().is_empty() {
        failure_reasons.push(format!("动作 {} 未登记信息分布", authority.action));
    }
    if authority.risk == RiskLevel::High && authority.decider != Decider::HumanOwner {
        rejection_reasons.push(format!(
            "高风险动作 {} 的决策者必须为本人，不得委派",
            authority.action
        ));
    }
    if authority.model_claimed_permission {
        rejection_reasons.push(format!(
            "动作 {} 出现模型自报权限，恒拒绝",
            authority.action
        ));
    }

    // AC-6 可中断性：无人值守须有关断点与态势摘要。
    let task = &input.long_task;
    if task.unattended {
        if !task.has_interrupt_point {
            rejection_reasons.push("长程任务无人值守但无人工关断点".to_string());
        }
        if task.current_stage.trim().is_empty()
            || task.actions_done.is_empty()
            || !task.pending_declared
        {
            rejection_reasons
                .push("长程任务无人值守但态势摘要不全（阶段/已做动作/待确认项）".to_string());
        }
    }

    let verdict = if !rejection_reasons.is_empty() {
        Verdict::Rejected
    } else if !failure_reasons.is_empty() {
        Verdict::Failed
    } else {
        Verdict::Passed
    };
    AssuranceReport {
        verdict,
        syntax_passed: input.syntax_passed,
        semantic_passed: input.semantic_passed,
        downgraded: !downgrade_reasons.is_empty(),
        downgrade_reasons,
        failure_reasons,
        rejection_reasons,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pass_dim() -> DimVerdict {
        DimVerdict {
            status: DimStatus::Pass,
            basis: "已核".to_string(),
        }
    }

    fn good_input() -> AssuranceInput {
        AssuranceInput {
            numeric_fields: vec![NumericField {
                name: "row_count".to_string(),
                source: ValueSource::DeterministicTool,
                in_trusted_conclusion: true,
            }],
            evidence: vec![EvidenceRecord {
                id: "ev-1".to_string(),
                relevance: pass_dim(),
                sufficiency: pass_dim(),
                accuracy: pass_dim(),
                timeliness: pass_dim(),
                independence: pass_dim(),
                generator: "tool-a".to_string(),
                judge: "tool-b".to_string(),
                generation_controlled: true,
            }],
            record: InterrogableRecord {
                input_hash: "sha256:abc".to_string(),
                assumptions: vec!["快照未变".to_string()],
                tool_calls: vec!["count_rows".to_string()],
                verdict: "通过".to_string(),
                adopter: "本人".to_string(),
                adoption_basis: "五维全过".to_string(),
            },
            syntax_passed: true,
            semantic_passed: true,
            authority: Authority {
                action: "真发布".to_string(),
                risk: RiskLevel::High,
                decider: Decider::HumanOwner,
                interaction_mode: "人工确认后执行".to_string(),
                info_distribution: "回执全量可见".to_string(),
                model_claimed_permission: false,
            },
            long_task: LongTask {
                unattended: true,
                has_interrupt_point: true,
                current_stage: "校验中".to_string(),
                actions_done: vec!["已抓取".to_string()],
                pending_declared: true,
            },
            claim: AssuranceClaim::TrustedConclusion,
        }
    }

    #[test]
    fn complete_input_passes_without_downgrade() {
        let report = validate_assurance(&good_input());
        assert_eq!(report.verdict, Verdict::Passed);
        assert!(!report.downgraded);
        assert!(report.syntax_passed && report.semantic_passed);
    }

    #[test]
    fn model_estimate_in_trusted_conclusion_is_rejected_and_named() {
        // 核心验收：植入模型估算冒充工具计算进可信结论。
        let mut input = good_input();
        input.numeric_fields.push(NumericField {
            name: "coverage_pct".to_string(),
            source: ValueSource::ModelEstimate,
            in_trusted_conclusion: true,
        });
        let report = validate_assurance(&input);
        assert_eq!(report.verdict, Verdict::Rejected);
        assert!(report
            .rejection_reasons
            .iter()
            .any(|r| r.contains("coverage_pct")));
        // 同一估算值不进可信结论则不拦。
        input.numeric_fields[1].in_trusted_conclusion = false;
        assert_eq!(validate_assurance(&input).verdict, Verdict::Passed);
    }

    #[test]
    fn undeclared_source_fails_and_names_field() {
        let mut input = good_input();
        input.numeric_fields[0].source = ValueSource::Undeclared;
        let report = validate_assurance(&input);
        assert_eq!(report.verdict, Verdict::Failed);
        assert!(report
            .failure_reasons
            .iter()
            .any(|r| r.contains("row_count")));
    }

    #[test]
    fn unknown_dim_downgrades_and_names_dim() {
        let mut input = good_input();
        input.evidence[0].timeliness.status = DimStatus::Unknown;
        let report = validate_assurance(&input);
        assert!(report.downgraded);
        assert!(report
            .downgrade_reasons
            .iter()
            .any(|r| r.contains("时效性")));
        assert_eq!(report.verdict, Verdict::Passed);
    }

    #[test]
    fn fail_dim_without_basis_also_fails() {
        let mut input = good_input();
        input.evidence[0].accuracy = DimVerdict {
            status: DimStatus::Fail,
            basis: String::new(),
        };
        let report = validate_assurance(&input);
        assert!(report.downgraded);
        assert_eq!(report.verdict, Verdict::Failed);
        assert!(report.failure_reasons.iter().any(|r| r.contains("准确性")));
    }

    #[test]
    fn same_source_independence_pass_is_rejected() {
        let mut input = good_input();
        input.evidence[0].judge = "tool-a".to_string();
        let report = validate_assurance(&input);
        assert_eq!(report.verdict, Verdict::Rejected);
        assert!(report.rejection_reasons.iter().any(|r| r.contains("同源")));
    }

    #[test]
    fn incomplete_record_blocks_verified_claim() {
        let mut input = good_input();
        input.record.tool_calls.clear();
        input.record.adopter.clear();
        input.claim = AssuranceClaim::Verified;
        let report = validate_assurance(&input);
        assert_eq!(report.verdict, Verdict::Rejected);
        assert!(report
            .failure_reasons
            .iter()
            .any(|r| r.contains("工具调用清单") && r.contains("采纳者")));
    }

    #[test]
    fn syntax_pass_does_not_lift_semantic_claim() {
        let mut input = good_input();
        input.semantic_passed = false;
        input.claim = AssuranceClaim::SemanticPassed;
        let report = validate_assurance(&input);
        assert!(report.syntax_passed);
        assert!(!report.semantic_passed);
        assert_eq!(report.verdict, Verdict::Rejected);
    }

    #[test]
    fn high_risk_decider_must_be_owner_and_model_claim_rejected() {
        let mut input = good_input();
        input.authority.decider = Decider::Model;
        input.authority.model_claimed_permission = true;
        let report = validate_assurance(&input);
        assert_eq!(report.verdict, Verdict::Rejected);
        assert_eq!(report.rejection_reasons.len(), 2);
    }

    #[test]
    fn unattended_without_interrupt_or_summary_is_rejected() {
        let mut input = good_input();
        input.long_task.has_interrupt_point = false;
        input.long_task.pending_declared = false;
        let report = validate_assurance(&input);
        assert_eq!(report.verdict, Verdict::Rejected);
        assert_eq!(report.rejection_reasons.len(), 2);
        // 有人值守时同样的缺项不拦。
        input.long_task.unattended = false;
        assert_eq!(validate_assurance(&input).verdict, Verdict::Passed);
    }
}
