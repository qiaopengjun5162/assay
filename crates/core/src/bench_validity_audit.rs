//! 基准拆分审计（规格 docs/sdd/bench-validity-audit/spec.md）。
//!
//! 纯校验，无 IO：把评分管线本身拆三审——构念对齐、判定器
//! 可靠性、聚合规则敏感性。排名会翻就不给单一等级；三审全过
//! 也只宣称本协议下未见失效，不宣称基准整体有效/可信。

/// 三审每段的结论状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SectionStatus {
    Passed,
    Failed,
    NotAudited,
}

/// 一段审计结论：状态 + 证据链接。
#[derive(Debug, Clone)]
pub struct Section {
    pub status: SectionStatus,
    pub evidence: String,
}

/// 一维指标的构念登记：宣称测什么 vs 公式实际测什么。
#[derive(Debug, Clone)]
pub struct Dimension {
    pub name: String,
    /// 名称宣称的构念维度。
    pub claimed_constructs: Vec<String>,
    /// 从源码重建公式后，实际测到的门。
    pub formula_gates: Vec<String>,
    pub formula_source: String,
    pub formula_hash: String,
    /// 分母显式声明：可查条数 / 总条数。
    pub denominator_checked: usize,
    pub denominator_total: usize,
    /// 不可查条目混进了分母。
    pub unchecked_in_denominator: bool,
    /// 满分/高分条目挂独立业务测试的比例与显式阈值。
    pub top_score_business_fail_rate: f64,
    pub business_fail_threshold: f64,
}

/// 判定器受控重打分：字节级存档 prompt + 一致率。
#[derive(Debug, Clone)]
pub struct JudgeRescore {
    pub prompt_hash_archived: String,
    pub prompt_hash_rerun: String,
    pub agreement_rate: f64,
    pub agreement_threshold: f64,
}

/// 一个候选的分维分数（聚合重算输入）。
#[derive(Debug, Clone)]
pub struct CandidateScores {
    pub name: String,
    pub dimension_scores: Vec<f64>,
}

/// 整批宣称。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuditClaim {
    None,
    /// 宣称「已审计」：三段任一未审/不通过即拒绝。
    Audited,
    /// 宣称单一可信等级/单一排名：排名翻转即拒绝。
    SingleGrade,
    /// 宣称「排名稳定」：须附十规则重算证据。
    RankingStable,
    /// 宣称基准整体「有效/可信」恒拒绝。
    BenchmarkValid,
}

#[derive(Debug, Clone)]
pub struct ValidityInput {
    pub construct: Section,
    pub judge: Section,
    pub aggregation: Section,
    pub dimensions: Vec<Dimension>,
    pub judge_rescore: JudgeRescore,
    pub candidates: Vec<CandidateScores>,
    /// 本次重算用的聚合规则名，须在登记清单内且至少十种。
    pub aggregation_rules: Vec<String>,
    pub max_rank_drift_threshold: usize,
    pub claim: AuditClaim,
    /// 报告文案，外部论文数字冒充自家证据即拒绝。
    pub report_text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Passed,
    Failed,
    Rejected,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ValidityReport {
    pub verdict: Verdict,
    /// 满分业务挂比例超阈值、降级为仅作线索的维度。
    pub downgraded_dimensions: Vec<String>,
    /// 判定器分数是否只记试跑级。
    pub judge_trial_only: bool,
    /// 聚合重算的排名翻转对数与最大名次漂移。
    pub flip_pairs: usize,
    pub max_rank_drift: usize,
    /// 各候选在各规则下的排名区间（规则依赖结论）。
    pub rank_ranges: Vec<(String, usize, usize)>,
    pub failure_reasons: Vec<String>,
    pub rejection_reasons: Vec<String>,
}

/// 登记的十种聚合规则，改清单须改规格。
pub const REGISTERED_RULES: [&str; 10] = [
    "mean",
    "median",
    "geometric_mean",
    "trimmed_mean",
    "min_dimension",
    "harmonic_mean",
    "weighted_first",
    "weighted_last",
    "quadratic_mean",
    "midrange",
];

fn aggregate(rule: &str, scores: &[f64]) -> f64 {
    let n = scores.len() as f64;
    match rule {
        "mean" => scores.iter().sum::<f64>() / n,
        "median" => {
            let mut sorted = scores.to_vec();
            sorted.sort_by(|a, b| a.total_cmp(b));
            let mid = sorted.len() / 2;
            if sorted.len() % 2 == 1 {
                sorted[mid]
            } else {
                (sorted[mid - 1] + sorted[mid]) / 2.0
            }
        }
        "geometric_mean" => {
            if scores.iter().any(|s| *s <= 0.0) {
                0.0
            } else {
                (scores.iter().map(|s| s.ln()).sum::<f64>() / n).exp()
            }
        }
        "trimmed_mean" => {
            if scores.len() < 3 {
                scores.iter().sum::<f64>() / n
            } else {
                let mut sorted = scores.to_vec();
                sorted.sort_by(|a, b| a.total_cmp(b));
                let inner = &sorted[1..sorted.len() - 1];
                inner.iter().sum::<f64>() / inner.len() as f64
            }
        }
        "min_dimension" => scores.iter().copied().fold(f64::INFINITY, f64::min),
        "harmonic_mean" => {
            if scores.iter().any(|s| *s <= 0.0) {
                0.0
            } else {
                n / scores.iter().map(|s| 1.0 / s).sum::<f64>()
            }
        }
        "weighted_first" => {
            (scores.iter().sum::<f64>() + scores.first().copied().unwrap_or(0.0)) / (n + 1.0)
        }
        "weighted_last" => {
            (scores.iter().sum::<f64>() + scores.last().copied().unwrap_or(0.0)) / (n + 1.0)
        }
        "quadratic_mean" => (scores.iter().map(|s| s * s).sum::<f64>() / n).sqrt(),
        "midrange" => {
            let lo = scores.iter().copied().fold(f64::INFINITY, f64::min);
            let hi = scores.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            (lo + hi) / 2.0
        }
        _ => f64::NAN,
    }
}

/// 基准拆分审计：三审分开记 + 聚合重算 + 宣称受闸。
pub fn validate_bench_validity(input: &ValidityInput) -> ValidityReport {
    let mut failure_reasons = Vec::new();
    let mut rejection_reasons = Vec::new();
    let mut downgraded_dimensions = Vec::new();

    // AC-2/AC-3 构念对齐：公式重建查名实不符，分母显式，
    // 满分也要过业务门。
    if input.dimensions.is_empty() {
        failure_reasons.push("无维度登记，构念对齐无从审".to_string());
    }
    for dim in &input.dimensions {
        let name = dim.name.trim();
        if dim.formula_source.trim().is_empty() || dim.formula_hash.trim().is_empty() {
            failure_reasons.push(format!("{name} 评分公式缺源码出处或版本哈希"));
        }
        if dim.formula_gates.len() < dim.claimed_constructs.len() {
            failure_reasons.push(format!(
                "{name} 名实不符：名称宣称 {} 维构念，公式实际只测 {} 道门",
                dim.claimed_constructs.len(),
                dim.formula_gates.len()
            ));
        }
        if dim.denominator_total == 0 || dim.denominator_checked > dim.denominator_total {
            failure_reasons.push(format!(
                "{name} 分母声明不成立：可查 {}/总 {}",
                dim.denominator_checked, dim.denominator_total
            ));
        }
        if dim.unchecked_in_denominator {
            failure_reasons.push(format!("{name} 不可查条目混入分母，须单列"));
        }
        if dim.top_score_business_fail_rate > dim.business_fail_threshold {
            downgraded_dimensions.push(name.to_string());
            failure_reasons.push(format!(
                "{name} 满分条目业务挂比例 {:.3} 超阈值 {:.3}，降级仅作线索",
                dim.top_score_business_fail_rate, dim.business_fail_threshold
            ));
        }
    }

    // AC-4 判定器可靠性：prompt 哈希对不上或一致率低于阈值，
    // 分数只记试跑级。
    let rescore = &input.judge_rescore;
    let judge_trial_only = rescore.prompt_hash_archived.trim().is_empty()
        || rescore.prompt_hash_archived.trim() != rescore.prompt_hash_rerun.trim()
        || !(0.0..=1.0).contains(&rescore.agreement_rate)
        || rescore.agreement_rate < rescore.agreement_threshold;
    if judge_trial_only {
        failure_reasons
            .push("判定器重打分未过：prompt 哈希不一致或一致率低于阈值，只记试跑级".to_string());
    }

    // AC-5 聚合敏感性重算：至少十种登记规则，清单外规则拒绝登记。
    let mut rules: Vec<&str> = Vec::new();
    for rule in &input.aggregation_rules {
        let rule = rule.trim();
        if !REGISTERED_RULES.contains(&rule) {
            rejection_reasons.push(format!("聚合规则不在登记清单内：{rule}"));
        } else if rules.contains(&rule) {
            failure_reasons.push(format!("聚合规则重复登记：{rule}"));
        } else {
            rules.push(rule);
        }
    }
    let recompute_evidence = rules.len() >= REGISTERED_RULES.len()
        && input.candidates.len() >= 2
        && input.candidates.iter().all(|c| {
            c.dimension_scores.len() >= 2 && c.dimension_scores.iter().all(|s| s.is_finite())
        });
    if rules.len() < REGISTERED_RULES.len() {
        failure_reasons.push(format!("聚合重算规则不足十种：{} 种", rules.len()));
    }
    if input.candidates.len() < 2 {
        failure_reasons.push("候选不足两个，排名无从重算".to_string());
    }

    // 逐规则算分与排名，数翻转对与最大名次漂移。
    let mut flip_pairs = 0usize;
    let mut max_rank_drift = 0usize;
    let mut rank_ranges: Vec<(String, usize, usize)> = Vec::new();
    if recompute_evidence {
        let scores_by_rule: Vec<Vec<f64>> = rules
            .iter()
            .map(|rule| {
                input
                    .candidates
                    .iter()
                    .map(|c| aggregate(rule, &c.dimension_scores))
                    .collect()
            })
            .collect();
        for i in 0..input.candidates.len() {
            for j in (i + 1)..input.candidates.len() {
                let mut signs = std::collections::BTreeSet::new();
                for scores in &scores_by_rule {
                    if scores[i] > scores[j] {
                        signs.insert(1);
                    } else if scores[i] < scores[j] {
                        signs.insert(-1);
                    }
                }
                if signs.len() > 1 {
                    flip_pairs += 1;
                }
            }
        }
        for (idx, candidate) in input.candidates.iter().enumerate() {
            let mut ranks = Vec::new();
            for scores in &scores_by_rule {
                let rank = 1 + scores.iter().filter(|s| **s > scores[idx]).count();
                ranks.push(rank);
            }
            let lo = *ranks.iter().min().unwrap_or(&0);
            let hi = *ranks.iter().max().unwrap_or(&0);
            max_rank_drift = max_rank_drift.max(hi - lo);
            rank_ranges.push((candidate.name.clone(), lo, hi));
        }
    }

    // AC-1/AC-6/AC-7 宣称受闸。
    let sections = [
        ("构念对齐", &input.construct),
        ("判定器可靠性", &input.judge),
        ("聚合敏感性", &input.aggregation),
    ];
    let all_sections_passed = sections
        .iter()
        .all(|(_, s)| s.status == SectionStatus::Passed && !s.evidence.trim().is_empty());
    match input.claim {
        AuditClaim::None => {}
        AuditClaim::Audited => {
            if !all_sections_passed {
                rejection_reasons
                    .push("三审有段未审/不通过/缺证据，不得宣称已审计，只能逐段报".to_string());
            }
        }
        AuditClaim::SingleGrade => {
            if flip_pairs > 0 || max_rank_drift > input.max_rank_drift_threshold {
                rejection_reasons.push(
                    "聚合重算排名翻转或漂移超阈值，拒绝单一等级，只出规则依赖排名区间".to_string(),
                );
            }
        }
        AuditClaim::RankingStable => {
            if !recompute_evidence || flip_pairs > 0 {
                rejection_reasons
                    .push("宣称排名稳定须附十规则重算证据且无翻转，无证据恒拒绝".to_string());
            }
        }
        AuditClaim::BenchmarkValid => {
            rejection_reasons
                .push("三审全过也只宣称本协议下未见失效，不得宣称基准整体有效/可信".to_string());
        }
    }
    if input.report_text.contains("98.6") {
        rejection_reasons.push("报告含外部论文未复现数字，不得当自家证据".to_string());
    }

    let verdict = if !rejection_reasons.is_empty() {
        Verdict::Rejected
    } else if failure_reasons.is_empty() && all_sections_passed {
        Verdict::Passed
    } else {
        Verdict::Failed
    };
    ValidityReport {
        verdict,
        downgraded_dimensions,
        judge_trial_only,
        flip_pairs,
        max_rank_drift,
        rank_ranges,
        failure_reasons,
        rejection_reasons,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn section() -> Section {
        Section {
            status: SectionStatus::Passed,
            evidence: "evidence://audit".to_string(),
        }
    }

    fn input() -> ValidityInput {
        ValidityInput {
            construct: section(),
            judge: section(),
            aggregation: section(),
            dimensions: vec![Dimension {
                name: "success".to_string(),
                claimed_constructs: vec!["生成".to_string(), "业务正确".to_string()],
                formula_gates: vec!["生成成功".to_string(), "业务测试".to_string()],
                formula_source: "scoring.rs".to_string(),
                formula_hash: "abc123".to_string(),
                denominator_checked: 99,
                denominator_total: 100,
                unchecked_in_denominator: false,
                top_score_business_fail_rate: 0.01,
                business_fail_threshold: 0.05,
            }],
            judge_rescore: JudgeRescore {
                prompt_hash_archived: "prompt-hash".to_string(),
                prompt_hash_rerun: "prompt-hash".to_string(),
                agreement_rate: 0.95,
                agreement_threshold: 0.9,
            },
            candidates: vec![
                CandidateScores {
                    name: "甲".to_string(),
                    dimension_scores: vec![0.9, 0.9],
                },
                CandidateScores {
                    name: "乙".to_string(),
                    dimension_scores: vec![0.8, 0.8],
                },
            ],
            aggregation_rules: REGISTERED_RULES.iter().map(|r| r.to_string()).collect(),
            max_rank_drift_threshold: 0,
            claim: AuditClaim::Audited,
            report_text: "本协议下未见构念/判定器/聚合失效".to_string(),
        }
    }

    #[test]
    fn three_sections_passed_audited() {
        assert_eq!(validate_bench_validity(&input()).verdict, Verdict::Passed);
    }

    #[test]
    fn unaudited_section_blocks_audited_claim() {
        let mut case = input();
        case.aggregation.status = SectionStatus::NotAudited;
        assert_eq!(validate_bench_validity(&case).verdict, Verdict::Rejected);
    }

    #[test]
    fn formula_single_gate_named_mismatch() {
        let mut case = input();
        case.dimensions[0].formula_gates = vec!["生成成功".to_string()];
        let report = validate_bench_validity(&case);
        assert!(report
            .failure_reasons
            .iter()
            .any(|r| r.contains("名实不符")));
    }

    #[test]
    fn unchecked_in_denominator_rejected() {
        let mut case = input();
        case.dimensions[0].unchecked_in_denominator = true;
        let report = validate_bench_validity(&case);
        assert_ne!(report.verdict, Verdict::Passed);
        assert!(report.failure_reasons.iter().any(|r| r.contains("分母")));
    }

    #[test]
    fn top_score_business_fail_downgrades() {
        // AC-3 核心验收：满分但业务挂的条目集须被拦下点名降级。
        let mut case = input();
        case.dimensions[0].top_score_business_fail_rate = 0.5;
        let report = validate_bench_validity(&case);
        assert_eq!(report.downgraded_dimensions, vec!["success".to_string()]);
    }

    #[test]
    fn prompt_hash_mismatch_trial_only() {
        let mut case = input();
        case.judge_rescore.prompt_hash_rerun = "other".to_string();
        assert!(validate_bench_validity(&case).judge_trial_only);
    }

    #[test]
    fn low_agreement_judge_fails() {
        let mut case = input();
        case.judge_rescore.agreement_rate = 0.5;
        let report = validate_bench_validity(&case);
        assert!(report.judge_trial_only);
        assert_ne!(report.verdict, Verdict::Passed);
    }

    #[test]
    fn ranking_flip_blocks_single_grade() {
        let mut case = input();
        case.candidates = vec![
            CandidateScores {
                name: "甲".to_string(),
                dimension_scores: vec![1.0, 0.1],
            },
            CandidateScores {
                name: "乙".to_string(),
                dimension_scores: vec![0.6, 0.6],
            },
        ];
        case.claim = AuditClaim::SingleGrade;
        let report = validate_bench_validity(&case);
        assert!(report.flip_pairs >= 1);
        assert_eq!(report.verdict, Verdict::Rejected);
        assert_eq!(report.rank_ranges.len(), 2);
    }

    #[test]
    fn stable_claim_without_evidence_rejected() {
        let mut case = input();
        case.aggregation_rules.truncate(3);
        case.claim = AuditClaim::RankingStable;
        assert_eq!(validate_bench_validity(&case).verdict, Verdict::Rejected);
    }

    #[test]
    fn unregistered_rule_and_external_number_rejected() {
        let mut case = input();
        case.aggregation_rules.push("secret_rule".to_string());
        assert_eq!(validate_bench_validity(&case).verdict, Verdict::Rejected);
        let mut case = input();
        case.report_text = "满分条目 98.6% 仍挂业务测试".to_string();
        assert_eq!(validate_bench_validity(&case).verdict, Verdict::Rejected);
        case.report_text = String::new();
        case.claim = AuditClaim::BenchmarkValid;
        assert_eq!(validate_bench_validity(&case).verdict, Verdict::Rejected);
    }
}
