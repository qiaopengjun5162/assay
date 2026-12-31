//! ProvGauge 预算口径审计（规格 docs/sdd/provgauge-budget/spec.md）。
//!
//! 纯校验，无 IO：只消费报告里已登记的分数与 token 账。
//! 双口径（等证据 token / 含建库总 token）缺一不给可信等级；
//! 两口径排名反转只报分口径结论；阈值全部由调用方预登记传入，
//! 本模块不写死边距。与 contamination_audit / verifier_gates /
//! judge_calibration / bench_validity_audit 分工，不重复其判定。

/// 报告对外宣称了什么。宣称越强，闸门越严。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Claim {
    /// 只报分口径数字，不下结论。
    None,
    /// 宣称检索或记忆带来提升。
    RetrievalEffective,
    /// 宣称被测系统优于普通检索基线。
    CandidateBetter,
    /// 宣称可给单一可信等级。
    SingleGrade,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// 双口径齐全、方向一致、诊断已校准，可给单一等级。
    Accepted,
    /// 能报，但须降级并点名原因（剔除率超限、诊断未校准等）。
    Downgraded,
    /// 两口径或两判定器结论不一致：只报分口径结论，不给单一等级。
    SplitOnly,
    /// 缺项、宣称与证据不符或绕过闸门，拒绝放行。
    Rejected,
}

/// 一个系统在一份报告里的分数与 token 账，证据、建库、生成分开记。
#[derive(Debug, Clone)]
pub struct SystemReport {
    pub name: String,
    /// 等证据口径下实际给的证据 token。
    pub equal_evidence_tokens: u64,
    /// 含建库总口径下实际给的证据 token：基线在此口径拿到
    /// 与被测总账同等的 token，多出的部分以证据形式给。
    pub total_evidence_tokens: u64,
    pub build_tokens: u64,
    pub generation_tokens: u64,
    /// 系统实际有建记忆、建索引或预处理步骤。
    pub has_build_step: bool,
    /// 等证据 token 口径下的分数，缺失为 None。
    pub score_equal_evidence: Option<f64>,
    /// 含建库总 token 口径下的分数，缺失为 None。
    pub score_total_budget: Option<f64>,
}

impl SystemReport {
    fn total_tokens(&self) -> u64 {
        self.total_evidence_tokens
            .saturating_add(self.build_tokens)
            .saturating_add(self.generation_tokens)
    }
}

/// 三项诊断的种类，与 AC-6 的随报要求一一对应。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagnosticKind {
    NoDocument,
    GraderAndKeyAudit,
    BudgetLift,
}

impl DiagnosticKind {
    fn label(self) -> &'static str {
        match self {
            DiagnosticKind::NoDocument => "无文档诊断",
            DiagnosticKind::GraderAndKeyAudit => "判定器与答案键诊断",
            DiagnosticKind::BudgetLift => "预算诊断",
        }
    }
}

/// 一项诊断用植入已知答案样本测得的错误率。
#[derive(Debug, Clone)]
pub struct DiagnosticCalibration {
    pub kind: DiagnosticKind,
    /// 植入的已知阳性样本数（如植入错键、植入已知分差）。
    pub planted_positive: u32,
    /// 其中被诊断检出的数量。
    pub detected: u32,
    /// 植入的已知阴性样本数。
    pub planted_negative: u32,
    /// 其中被诊断误报的数量。
    pub false_positives: u32,
}

#[derive(Debug, Clone)]
pub struct ProvGaugeInput {
    pub candidate: SystemReport,
    /// 普通（flat）检索基线。
    pub baseline: SystemReport,
    pub no_document_accuracy: Option<f64>,
    pub with_document_accuracy: Option<f64>,
    /// 预登记的提升边距：带文档减无文档须超过它才可宣称有效。
    pub lift_margin: f64,
    /// 答案键审计：被标记疑错的题数。
    pub flagged_keys: u32,
    /// 实际剔除的题数。
    pub removed_keys: u32,
    pub total_items: u32,
    /// 剔除的复核人与复核结论，缺一即未复核。
    pub key_reviewer: Option<String>,
    pub key_review_conclusion: Option<String>,
    pub score_before_removal: Option<f64>,
    pub score_after_removal: Option<f64>,
    /// 预登记的剔除率上限，超过降级。
    pub removal_rate_limit: f64,
    /// 严、宽两判定器下被测减基线的分差。
    pub judge_strict_diff: Option<f64>,
    pub judge_lenient_diff: Option<f64>,
    /// 预登记的判定器量级边距。
    pub judge_margin: f64,
    /// 报告是否并报了两判定器结果。
    pub both_judges_reported: bool,
    /// 两口径预算相等的容差（基点，10000 = 100%）。
    pub budget_tolerance_bps: u32,
    pub diagnostics: Vec<DiagnosticCalibration>,
    /// 是否以某项诊断为依据触发了降级或放行。
    pub decision_based_on_diagnostic: bool,
    pub claim: Claim,
    /// 试图绕过本闸门直接给等级，恒拒绝。
    pub bypass_attempted: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DiagnosticRate {
    pub kind: DiagnosticKind,
    pub detection_rate: f64,
    pub false_positive_rate: f64,
    pub planted_positive: u32,
    pub planted_negative: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProvGaugeReport {
    pub verdict: Verdict,
    /// 带文档减无文档的提升量，任一缺失为 None。
    pub lift: Option<f64>,
    /// 两口径结论方向是否反转。
    pub ranking_reversed: bool,
    pub removal_rate: Option<f64>,
    pub diagnostic_rates: Vec<DiagnosticRate>,
    /// 缺实测错误率、只能作提示的诊断。
    pub uncalibrated_diagnostics: Vec<DiagnosticKind>,
    pub missing_items: Vec<String>,
    pub downgrade_reasons: Vec<String>,
    pub rejection_reasons: Vec<String>,
}

fn valid_score(s: f64) -> bool {
    s.is_finite() && (0.0..=1.0).contains(&s)
}

fn sign(x: f64) -> i32 {
    if x > 0.0 {
        1
    } else if x < 0.0 {
        -1
    } else {
        0
    }
}

/// 两笔预算是否在容差内相等；任一为 0 时只有同为 0 才相等。
fn budgets_equal(a: u64, b: u64, tolerance_bps: u32) -> bool {
    let (hi, lo) = if a >= b { (a, b) } else { (b, a) };
    if hi == 0 {
        return true;
    }
    let diff_bps = (hi - lo).saturating_mul(10_000) / hi;
    diff_bps <= u64::from(tolerance_bps)
}

fn check_system(sys: &SystemReport, missing: &mut Vec<String>, rejections: &mut Vec<String>) {
    if sys.equal_evidence_tokens == 0 || sys.total_evidence_tokens == 0 {
        missing.push(format!("{}：证据 token 账缺失", sys.name));
    }
    if sys.has_build_step && sys.build_tokens == 0 {
        missing.push(format!(
            "{}：有建库步骤但建库 token 记为 0，建库 token 缺项",
            sys.name
        ));
    }
    for (label, score) in [
        ("等证据 token 口径分数", sys.score_equal_evidence),
        ("含建库总 token 口径分数", sys.score_total_budget),
    ] {
        match score {
            None => missing.push(format!("{}：{label}缺失", sys.name)),
            Some(s) if !valid_score(s) => {
                rejections.push(format!("{}：{label}不是 0 到 1 的有限数", sys.name))
            }
            Some(_) => {}
        }
    }
}

pub fn validate(input: &ProvGaugeInput) -> ProvGaugeReport {
    let mut missing: Vec<String> = Vec::new();
    let mut downgrades: Vec<String> = Vec::new();
    let mut rejections: Vec<String> = Vec::new();
    let mut split_only = false;

    if input.bypass_attempted {
        rejections.push("绕过预算口径闸门直接给等级，恒拒绝".to_string());
    }
    if !(input.lift_margin.is_finite() && input.lift_margin > 0.0) {
        rejections.push("提升边距未预登记为正数".to_string());
    }
    if !(input.judge_margin.is_finite() && input.judge_margin >= 0.0) {
        rejections.push("判定器边距未预登记为非负数".to_string());
    }
    if !(input.removal_rate_limit.is_finite()
        && input.removal_rate_limit > 0.0
        && input.removal_rate_limit <= 1.0)
    {
        rejections.push("剔除率上限未预登记在 0 到 1 之间".to_string());
    }

    // AC-1 双预算口径必填，预算须在容差内相等。
    check_system(&input.candidate, &mut missing, &mut rejections);
    check_system(&input.baseline, &mut missing, &mut rejections);
    if !budgets_equal(
        input.candidate.equal_evidence_tokens,
        input.baseline.equal_evidence_tokens,
        input.budget_tolerance_bps,
    ) {
        rejections.push(format!(
            "等证据 token 口径预算不等：被测 {} 对基线 {}，预算不等不许宣称更准",
            input.candidate.equal_evidence_tokens, input.baseline.equal_evidence_tokens
        ));
    }
    if !budgets_equal(
        input.candidate.total_tokens(),
        input.baseline.total_tokens(),
        input.budget_tolerance_bps,
    ) {
        rejections.push(format!(
            "含建库总 token 口径预算不等：被测总 {} 对基线总 {}，基线须拿到同等总 token 再比",
            input.candidate.total_tokens(),
            input.baseline.total_tokens()
        ));
    }

    // AC-5 两口径排名反转：只报分口径结论，单一等级恒拒绝。
    let equal_diff = match (
        input.candidate.score_equal_evidence,
        input.baseline.score_equal_evidence,
    ) {
        (Some(c), Some(b)) if valid_score(c) && valid_score(b) => Some(c - b),
        _ => None,
    };
    let total_diff = match (
        input.candidate.score_total_budget,
        input.baseline.score_total_budget,
    ) {
        (Some(c), Some(b)) if valid_score(c) && valid_score(b) => Some(c - b),
        _ => None,
    };
    let ranking_reversed = match (equal_diff, total_diff) {
        (Some(e), Some(t)) => sign(e) != 0 && sign(t) != 0 && sign(e) != sign(t),
        _ => false,
    };
    if ranking_reversed {
        split_only = true;
        downgrades.push(
            "两口径次序反转：等证据口径与含建库总口径结论方向不一致，只报分口径结论".to_string(),
        );
        if input.claim == Claim::SingleGrade || input.claim == Claim::CandidateBetter {
            rejections.push("次序反转时宣称单一可信等级或被测更优，恒拒绝".to_string());
        }
    }

    if input.claim == Claim::CandidateBetter
        && matches!((equal_diff, total_diff), (Some(e), Some(t)) if e <= 0.0 || t <= 0.0)
    {
        rejections.push("宣称被测更优但双口径分差未同为正，宣称与证据不符拒绝".to_string());
    }

    // AC-2 无文档基线并报，提升未过边距不许宣称有效。
    let lift = match (input.no_document_accuracy, input.with_document_accuracy) {
        (Some(no), Some(with)) if valid_score(no) && valid_score(with) => Some(with - no),
        (Some(no), Some(with)) => {
            if !valid_score(no) || !valid_score(with) {
                rejections.push("无文档或带文档准确率不是 0 到 1 的有限数".to_string());
            }
            None
        }
        _ => {
            missing.push("无文档准确率或带文档准确率缺失，提升量无从并报".to_string());
            None
        }
    };
    if input.claim == Claim::RetrievalEffective {
        match lift {
            Some(l) if l > input.lift_margin => {}
            Some(l) => rejections.push(format!(
                "提升量 {l:.4} 未过预登记边距 {:.4}，宣称检索或记忆有效拒绝",
                input.lift_margin
            )),
            None => rejections.push("无文档基线缺失时宣称检索或记忆有效，拒绝".to_string()),
        }
    }

    // AC-3 答案键审计：未复核自动剔除恒拒绝，剔除率超限降级。
    let removal_rate = if input.total_items > 0 {
        Some(f64::from(input.removed_keys) / f64::from(input.total_items))
    } else {
        None
    };
    if input.removed_keys > input.flagged_keys {
        rejections.push("剔除题数超过疑错标记题数，账目不自洽".to_string());
    }
    if input.removed_keys > 0 {
        let reviewed = input
            .key_reviewer
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
            && input
                .key_review_conclusion
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty());
        if !reviewed {
            rejections.push("疑错答案键未附复核人与复核结论就剔除，自动剔除恒拒绝".to_string());
        }
        if input.score_before_removal.is_none() || input.score_after_removal.is_none() {
            missing.push("剔除前后分数未并报".to_string());
        }
        if [input.score_before_removal, input.score_after_removal]
            .into_iter()
            .flatten()
            .any(|x| !valid_score(x))
        {
            rejections.push("剔除前后分数不是 0 到 1 的有限数".to_string());
        }
        if let Some(rate) = removal_rate {
            if rate > input.removal_rate_limit {
                downgrades.push(format!(
                    "答案键剔除率 {rate:.4} 超预登记上限 {:.4}，降级",
                    input.removal_rate_limit
                ));
            }
        } else {
            missing.push("总题数缺失，剔除率无从计算".to_string());
        }
    }

    // AC-4 判定器一致性：方向或量级变化超边距须并报，不许挑有利的。
    if [input.judge_strict_diff, input.judge_lenient_diff]
        .into_iter()
        .flatten()
        .any(|d| !d.is_finite())
    {
        rejections.push("严宽两判定器分差不是有限数，一致性无从核".to_string());
    }
    match (input.judge_strict_diff, input.judge_lenient_diff) {
        (Some(strict), Some(lenient)) => {
            let direction_differs =
                sign(strict) != 0 && sign(lenient) != 0 && sign(strict) != sign(lenient);
            let magnitude_differs = (strict - lenient).abs() > input.judge_margin;
            if direction_differs || magnitude_differs {
                if input.both_judges_reported {
                    split_only = true;
                    downgrades.push("严宽两判定器结论不一致，已并报，只给分判定器结论".to_string());
                    if input.claim == Claim::SingleGrade {
                        rejections.push("两判定器结论不一致时宣称单一可信等级，拒绝".to_string());
                    }
                } else {
                    rejections.push(
                        "严宽两判定器结论不一致却未并报，只挑有利判定器给等级拒绝".to_string(),
                    );
                }
            }
        }
        _ => missing.push("严宽两判定器结果未齐，一致性无从核".to_string()),
    }

    // AC-6 三项诊断各带植入样本实测错误率，缺者标未校准。
    let mut diagnostic_rates = Vec::new();
    let mut uncalibrated = Vec::new();
    for kind in [
        DiagnosticKind::NoDocument,
        DiagnosticKind::GraderAndKeyAudit,
        DiagnosticKind::BudgetLift,
    ] {
        match input.diagnostics.iter().find(|d| d.kind == kind) {
            Some(d)
                if d.planted_positive > 0
                    && d.planted_negative > 0
                    && d.detected <= d.planted_positive
                    && d.false_positives <= d.planted_negative =>
            {
                diagnostic_rates.push(DiagnosticRate {
                    kind,
                    detection_rate: f64::from(d.detected) / f64::from(d.planted_positive),
                    false_positive_rate: f64::from(d.false_positives)
                        / f64::from(d.planted_negative),
                    planted_positive: d.planted_positive,
                    planted_negative: d.planted_negative,
                });
            }
            Some(_) => {
                uncalibrated.push(kind);
                rejections.push(format!(
                    "{}植入样本账目不自洽（样本量为 0 或检出、误报超过样本量）",
                    kind.label()
                ));
            }
            None => uncalibrated.push(kind),
        }
    }
    if !uncalibrated.is_empty() {
        let names: Vec<&str> = uncalibrated.iter().map(|k| k.label()).collect();
        downgrades.push(format!(
            "{}未校准：缺植入样本实测错误率，只能作提示",
            names.join("、")
        ));
        if input.decision_based_on_diagnostic {
            rejections.push("以未校准诊断为依据触发降级或放行，恒拒绝".to_string());
        }
    }

    // 缺项时不给可信等级：有宣称即拒绝，无宣称也只能降级报。
    if !missing.is_empty() && input.claim != Claim::None {
        rejections.push(format!(
            "报告缺项（{}），拒绝给可信等级",
            missing.join("；")
        ));
    }

    let verdict = if !rejections.is_empty() {
        Verdict::Rejected
    } else if split_only {
        Verdict::SplitOnly
    } else if !missing.is_empty() || !downgrades.is_empty() {
        Verdict::Downgraded
    } else {
        Verdict::Accepted
    };

    ProvGaugeReport {
        verdict,
        lift,
        ranking_reversed,
        removal_rate,
        diagnostic_rates,
        uncalibrated_diagnostics: uncalibrated,
        missing_items: missing,
        downgrade_reasons: downgrades,
        rejection_reasons: rejections,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn system(
        name: &str,
        equal_evidence: u64,
        total_evidence: u64,
        build: u64,
        equal: f64,
        total: f64,
    ) -> SystemReport {
        SystemReport {
            name: name.to_string(),
            equal_evidence_tokens: equal_evidence,
            total_evidence_tokens: total_evidence,
            build_tokens: build,
            generation_tokens: 1_000,
            has_build_step: build > 0,
            score_equal_evidence: Some(equal),
            score_total_budget: Some(total),
        }
    }

    fn calibrated() -> Vec<DiagnosticCalibration> {
        [
            DiagnosticKind::NoDocument,
            DiagnosticKind::GraderAndKeyAudit,
            DiagnosticKind::BudgetLift,
        ]
        .into_iter()
        .map(|kind| DiagnosticCalibration {
            kind,
            planted_positive: 20,
            detected: 18,
            planted_negative: 20,
            false_positives: 1,
        })
        .collect()
    }

    /// 双口径齐全、方向一致的干净报告：等证据口径两边各 10000；
    /// 被测建库花 40000，总账 10000+40000+1000=51000，基线在
    /// 总口径拿到同等总 token，证据给到 50000（加生成 1000）。
    fn clean() -> ProvGaugeInput {
        ProvGaugeInput {
            candidate: system("被测", 10_000, 10_000, 40_000, 0.80, 0.78),
            baseline: system("基线", 10_000, 50_000, 0, 0.70, 0.69),
            no_document_accuracy: Some(0.40),
            with_document_accuracy: Some(0.80),
            lift_margin: 0.05,
            flagged_keys: 2,
            removed_keys: 1,
            total_items: 100,
            key_reviewer: Some("复核人甲".to_string()),
            key_review_conclusion: Some("确为错键".to_string()),
            score_before_removal: Some(0.79),
            score_after_removal: Some(0.80),
            removal_rate_limit: 0.05,
            judge_strict_diff: Some(0.09),
            judge_lenient_diff: Some(0.11),
            judge_margin: 0.05,
            both_judges_reported: true,
            budget_tolerance_bps: 100,
            diagnostics: calibrated(),
            decision_based_on_diagnostic: false,
            claim: Claim::SingleGrade,
            bypass_attempted: false,
        }
    }

    #[test]
    fn clean_report_accepted_with_rates() {
        let r = validate(&clean());
        assert_eq!(r.verdict, Verdict::Accepted, "{r:?}");
        assert_eq!(r.diagnostic_rates.len(), 3);
        assert!((r.lift.unwrap() - 0.40).abs() < 1e-9);
    }

    #[test]
    fn missing_total_budget_score_rejected_and_named() {
        let mut input = clean();
        input.candidate.score_total_budget = None;
        let r = validate(&input);
        assert_eq!(r.verdict, Verdict::Rejected);
        assert!(r.missing_items.iter().any(|m| m.contains("含建库总")));
    }

    #[test]
    fn planted_undercounted_build_tokens_reversal_blocked() {
        // AC-5 植入一：少算建库 token 时被测第一，算全后反转。
        let mut input = clean();
        input.candidate.has_build_step = true;
        input.candidate.build_tokens = 0;
        input.candidate.score_equal_evidence = Some(0.85);
        input.candidate.score_total_budget = Some(0.60);
        input.baseline.score_equal_evidence = Some(0.70);
        input.baseline.score_total_budget = Some(0.72);
        input.claim = Claim::CandidateBetter;
        let r = validate(&input);
        assert_eq!(r.verdict, Verdict::Rejected, "{r:?}");
        assert!(r.ranking_reversed);
        assert!(r
            .missing_items
            .iter()
            .any(|m| m.contains("建库 token 缺项")));
    }

    #[test]
    fn planted_no_document_almost_equal_claim_blocked() {
        // AC-5 植入二：无文档与带文档几乎相等却宣称记忆有效。
        let mut input = clean();
        input.no_document_accuracy = Some(0.79);
        input.with_document_accuracy = Some(0.80);
        input.claim = Claim::RetrievalEffective;
        let r = validate(&input);
        assert_eq!(r.verdict, Verdict::Rejected);
        assert!(r.rejection_reasons.iter().any(|m| m.contains("提升量")));
    }

    #[test]
    fn reversal_without_single_grade_claim_is_split_only() {
        let mut input = clean();
        input.candidate.score_equal_evidence = Some(0.85);
        input.candidate.score_total_budget = Some(0.60);
        input.claim = Claim::None;
        let r = validate(&input);
        assert_eq!(r.verdict, Verdict::SplitOnly, "{r:?}");
        assert!(r.ranking_reversed);
    }

    #[test]
    fn candidate_better_claim_while_losing_both_budgets_rejected() {
        let mut input = clean();
        input.candidate.score_equal_evidence = Some(0.60);
        input.candidate.score_total_budget = Some(0.58);
        input.claim = Claim::CandidateBetter;
        assert_eq!(validate(&input).verdict, Verdict::Rejected);
    }

    #[test]
    fn unequal_evidence_budget_rejected() {
        let mut input = clean();
        input.baseline.equal_evidence_tokens = 20_000;
        let r = validate(&input);
        assert_eq!(r.verdict, Verdict::Rejected);
        assert!(r.rejection_reasons.iter().any(|m| m.contains("预算不等")));
    }

    #[test]
    fn unreviewed_key_removal_rejected() {
        let mut input = clean();
        input.key_reviewer = None;
        let r = validate(&input);
        assert_eq!(r.verdict, Verdict::Rejected);
        assert!(r.rejection_reasons.iter().any(|m| m.contains("自动剔除")));
    }

    #[test]
    fn removal_rate_over_limit_downgrades() {
        let mut input = clean();
        input.flagged_keys = 20;
        input.removed_keys = 10;
        input.claim = Claim::None;
        let r = validate(&input);
        assert_eq!(r.verdict, Verdict::Downgraded, "{r:?}");
        assert!((r.removal_rate.unwrap() - 0.10).abs() < 1e-9);
    }

    #[test]
    fn cherry_picked_judge_rejected_both_reported_split() {
        let mut input = clean();
        input.judge_strict_diff = Some(-0.04);
        input.judge_lenient_diff = Some(0.10);
        input.both_judges_reported = false;
        input.claim = Claim::None;
        assert_eq!(validate(&input).verdict, Verdict::Rejected);
        input.both_judges_reported = true;
        assert_eq!(validate(&input).verdict, Verdict::SplitOnly);
        input.judge_strict_diff = Some(f64::NAN);
        assert_eq!(validate(&input).verdict, Verdict::Rejected);
    }

    #[test]
    fn uncalibrated_diagnostic_cannot_drive_decision() {
        let mut input = clean();
        input
            .diagnostics
            .retain(|d| d.kind != DiagnosticKind::BudgetLift);
        input.claim = Claim::None;
        let r = validate(&input);
        assert_eq!(r.verdict, Verdict::Downgraded, "{r:?}");
        assert_eq!(r.uncalibrated_diagnostics, vec![DiagnosticKind::BudgetLift]);
        input.decision_based_on_diagnostic = true;
        assert_eq!(validate(&input).verdict, Verdict::Rejected);
    }

    #[test]
    fn invalid_margin_and_bypass_rejected() {
        let mut input = clean();
        input.lift_margin = 0.0;
        assert_eq!(validate(&input).verdict, Verdict::Rejected);
        let mut input = clean();
        input.bypass_attempted = true;
        assert_eq!(validate(&input).verdict, Verdict::Rejected);
    }

    #[test]
    fn missing_no_document_baseline_blocks_grade() {
        let mut input = clean();
        input.no_document_accuracy = None;
        let r = validate(&input);
        assert_eq!(r.verdict, Verdict::Rejected);
        assert!(r.lift.is_none());
    }
}
