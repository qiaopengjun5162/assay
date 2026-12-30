//! 基准审计：任务要求与评分代码实际检查逐项对照。
//!
//! 规格见 `docs/sdd/bench-audit/spec.md`。移植 BenchAuditor 的
//! 对照形状（仓库未逐行核验，五类缺陷命名为 assay 自行编码）：
//! 五类缺陷逐条点名、observed/source 证据分级、Accepted 须有
//! 该版本真实评分记录。本模块纯校验、无 IO；闸门只拒绝或放行
//! Accepted，不改分数、不抬不降评级。

/// 证据等级：实测与读源码推断不许混为一谈（AC-3）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvidenceGrade {
    /// 真实评分运行实测到的。
    Observed,
    /// 读评分源码静态对照推断的；不能冒充实测。
    Source,
}

/// 一条任务要求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Requirement<'a> {
    pub id: &'a str,
}

/// 评分检查与对应要求的对齐结论（来自人工或上游审计，AC-2）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alignment {
    /// 检查如实落实要求。
    Faithful,
    /// 检查弱化了要求（查得比说的松）。
    Weakened,
    /// 检查违背要求（查的与说的相反或无关）。
    Contradicts,
}

/// 一条评分检查：评分代码实际查什么。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScorerCheck<'a> {
    /// 规则 id，异常分数靠它追溯（AC-5）。
    pub rule_id: &'a str,
    /// 声称对应的要求 id。
    pub requirement_id: &'a str,
    pub alignment: Alignment,
    pub evidence: EvidenceGrade,
}

/// 一条评分记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScoringRecord<'a> {
    /// 产生该记录的基准版本。
    pub version: &'a str,
    pub evidence: EvidenceGrade,
}

/// 一条异常分数，须能追到具体规则（AC-5）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnomalousScore<'a> {
    pub id: &'a str,
    /// 声称产生该分数的规则 id；追不到记 Untraceable。
    pub rule_id: &'a str,
}

/// 五类缺陷编码（AC-2），逐条带定位 id。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Defect<'a> {
    /// 要求无评分检查。
    MissingCheck { requirement_id: &'a str },
    /// 评分查了要求没说的（引用不存在的要求）。
    ExtraCheck { rule_id: &'a str },
    /// 检查弱化或违背要求。
    Mismatch { rule_id: &'a str },
    /// 异常分数追不到具体规则。
    Untraceable { score_id: &'a str },
    /// 评分记录版本与被审版本不一致。
    StaleVersion { record_version: &'a str },
}

/// 审计输入。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BenchAuditInput<'a> {
    /// 被审基准版本。
    pub version: &'a str,
    pub requirements: &'a [Requirement<'a>],
    pub checks: &'a [ScorerCheck<'a>],
    pub scoring_records: &'a [ScoringRecord<'a>],
    pub anomalous_scores: &'a [AnomalousScore<'a>],
}

/// 审计结论。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BenchAuditVerdict<'a> {
    /// 对照无缺陷且该版本已有真实评分记录（AC-4）。
    Accepted,
    /// 对照无缺陷，但该版本尚无 Observed 评分记录：
    /// 「对照干净、未验收」，不等于 Accepted。
    CleanButUnproven,
    /// 有缺陷，逐条点名。
    Defects(Vec<Defect<'a>>),
    /// 空要求表或空检查表：没有对照对象不等于对照通过。
    EmptyComparison,
}

/// 逐项对照要求与评分检查，判定缺陷与 Accepted 门槛。
pub fn audit_benchmark<'a>(input: &BenchAuditInput<'a>) -> BenchAuditVerdict<'a> {
    if input.requirements.is_empty() || input.checks.is_empty() {
        return BenchAuditVerdict::EmptyComparison;
    }
    let mut defects = Vec::new();
    for req in input.requirements {
        if !input.checks.iter().any(|c| c.requirement_id == req.id) {
            defects.push(Defect::MissingCheck {
                requirement_id: req.id,
            });
        }
    }
    for check in input.checks {
        if !input
            .requirements
            .iter()
            .any(|r| r.id == check.requirement_id)
        {
            defects.push(Defect::ExtraCheck {
                rule_id: check.rule_id,
            });
        } else if check.alignment != Alignment::Faithful {
            defects.push(Defect::Mismatch {
                rule_id: check.rule_id,
            });
        }
    }
    for score in input.anomalous_scores {
        if !input.checks.iter().any(|c| c.rule_id == score.rule_id) {
            defects.push(Defect::Untraceable { score_id: score.id });
        }
    }
    let mut has_real_scoring = false;
    for record in input.scoring_records {
        if record.version != input.version {
            defects.push(Defect::StaleVersion {
                record_version: record.version,
            });
        } else if record.evidence == EvidenceGrade::Observed {
            has_real_scoring = true;
        }
    }
    if !defects.is_empty() {
        BenchAuditVerdict::Defects(defects)
    } else if has_real_scoring {
        BenchAuditVerdict::Accepted
    } else {
        BenchAuditVerdict::CleanButUnproven
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reqs() -> [Requirement<'static>; 2] {
        [Requirement { id: "r1" }, Requirement { id: "r2" }]
    }

    fn checks() -> [ScorerCheck<'static>; 2] {
        [
            ScorerCheck {
                rule_id: "c1",
                requirement_id: "r1",
                alignment: Alignment::Faithful,
                evidence: EvidenceGrade::Source,
            },
            ScorerCheck {
                rule_id: "c2",
                requirement_id: "r2",
                alignment: Alignment::Faithful,
                evidence: EvidenceGrade::Observed,
            },
        ]
    }

    fn input<'a>(
        requirements: &'a [Requirement<'a>],
        checks: &'a [ScorerCheck<'a>],
        records: &'a [ScoringRecord<'a>],
        scores: &'a [AnomalousScore<'a>],
    ) -> BenchAuditInput<'a> {
        BenchAuditInput {
            version: "v2",
            requirements,
            checks,
            scoring_records: records,
            anomalous_scores: scores,
        }
    }

    #[test]
    fn accepted_needs_clean_comparison_and_real_scoring() {
        let (r, c) = (reqs(), checks());
        let records = [ScoringRecord {
            version: "v2",
            evidence: EvidenceGrade::Observed,
        }];
        assert_eq!(
            audit_benchmark(&input(&r, &c, &records, &[])),
            BenchAuditVerdict::Accepted
        );
    }

    #[test]
    fn source_only_evidence_is_clean_but_unproven() {
        let (r, c) = (reqs(), checks());
        let records = [ScoringRecord {
            version: "v2",
            evidence: EvidenceGrade::Source,
        }];
        assert_eq!(
            audit_benchmark(&input(&r, &c, &records, &[])),
            BenchAuditVerdict::CleanButUnproven
        );
        assert_eq!(
            audit_benchmark(&input(&r, &c, &[], &[])),
            BenchAuditVerdict::CleanButUnproven
        );
    }

    #[test]
    fn missing_and_extra_checks_are_named() {
        let r = reqs();
        let c = [ScorerCheck {
            rule_id: "c9",
            requirement_id: "nope",
            alignment: Alignment::Faithful,
            evidence: EvidenceGrade::Source,
        }];
        let verdict = audit_benchmark(&input(&r, &c, &[], &[]));
        assert_eq!(
            verdict,
            BenchAuditVerdict::Defects(vec![
                Defect::MissingCheck {
                    requirement_id: "r1"
                },
                Defect::MissingCheck {
                    requirement_id: "r2"
                },
                Defect::ExtraCheck { rule_id: "c9" },
            ])
        );
    }

    #[test]
    fn weakened_check_is_mismatch() {
        let r = [Requirement { id: "r1" }];
        let c = [ScorerCheck {
            rule_id: "c1",
            requirement_id: "r1",
            alignment: Alignment::Weakened,
            evidence: EvidenceGrade::Observed,
        }];
        assert_eq!(
            audit_benchmark(&input(&r, &c, &[], &[])),
            BenchAuditVerdict::Defects(vec![Defect::Mismatch { rule_id: "c1" }])
        );
    }

    #[test]
    fn anomalous_score_must_trace_to_a_rule() {
        let (r, c) = (reqs(), checks());
        let scores = [
            AnomalousScore {
                id: "s1",
                rule_id: "c1",
            },
            AnomalousScore {
                id: "s2",
                rule_id: "ghost",
            },
        ];
        assert_eq!(
            audit_benchmark(&input(&r, &c, &[], &scores)),
            BenchAuditVerdict::Defects(vec![Defect::Untraceable { score_id: "s2" }])
        );
    }

    #[test]
    fn stale_version_record_blocks_accepted() {
        let (r, c) = (reqs(), checks());
        let records = [ScoringRecord {
            version: "v1",
            evidence: EvidenceGrade::Observed,
        }];
        assert_eq!(
            audit_benchmark(&input(&r, &c, &records, &[])),
            BenchAuditVerdict::Defects(vec![Defect::StaleVersion {
                record_version: "v1"
            }])
        );
    }

    #[test]
    fn empty_comparison_never_passes() {
        let (r, c) = (reqs(), checks());
        assert_eq!(
            audit_benchmark(&input(&[], &c, &[], &[])),
            BenchAuditVerdict::EmptyComparison
        );
        assert_eq!(
            audit_benchmark(&input(&r, &[], &[], &[])),
            BenchAuditVerdict::EmptyComparison
        );
    }
}
