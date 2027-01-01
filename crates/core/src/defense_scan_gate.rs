//! AI 防御 AC-10/AC-11：多规则扫描有界 + 分层判定弃权带
//! （规格 docs/sdd/defense-scan-gate/spec.md）。
//!
//! 纯校验，无 IO。字面规则集单趟自动机一次扫完，步数有
//! 预算，超预算结论记 unknown，外向动作 fail-closed、
//! 不得记 pass；危险正则形状在执行前被审计拦下，不进入
//! 回溯。快速判定只分流：弃权带内升级，快速层不存在
//! 批准外向的结论值，判定器版本对不上旧结论作废。
//! 与 verifier_gates / judge_calibration / stale_verdict /
//! detector_gate 分工，不重复其判定。

use std::collections::{HashMap, HashSet, VecDeque};

/// 动作朝向：外向动作的 unknown 恒关门，内部动作升级复核。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionScope {
    Internal,
    Outward,
}

/// 一条字面规则。模式按字节匹配，不解释正则元字符。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanRule {
    pub id: String,
    pub literal: String,
}

/// 扫描预算，由调用方预登记传入，本模块不写死数值。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScanBudget {
    pub max_input_bytes: usize,
    pub max_rules: usize,
    pub max_total_pattern_bytes: usize,
    /// 单趟扫描的步数上限：每消费一字节、每产出一命中各计一步。
    pub max_steps: usize,
    pub max_matches: usize,
}

/// 一次命中：规则 id 与输入中的字节区间 [start, end)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanMatch {
    pub rule_id: String,
    pub start: usize,
    pub end: usize,
}

/// 扫描结论。unknown 不携带部分命中：没扫完就不算扫过。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScanOutcome {
    Completed {
        matches: Vec<ScanMatch>,
        steps_used: usize,
    },
    Unknown {
        reason: String,
        steps_used: usize,
    },
}

fn unknown(reason: String, steps_used: usize) -> ScanOutcome {
    ScanOutcome::Unknown { reason, steps_used }
}

/// 危险正则形状审计：嵌套量词、回溯引用、环视恒拒绝。
/// 本模块不执行正则——审计不过的模式不许进入任何回溯引擎，
/// 审计通过也不等于本模块会跑它，执行选型见规格缺口。
pub fn audit_regex_pattern(pattern: &str) -> Result<(), String> {
    let bytes = pattern.as_bytes();
    let mut i = 0;
    // 每个分组记录其内部是否已出现量词；分组被量词修饰且
    // 内部有量词，即嵌套量词（(a+)+ 形状），回溯爆炸。
    let mut group_has_quantifier: Vec<bool> = Vec::new();
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => {
                if i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit() && bytes[i + 1] != b'0' {
                    return Err(format!("模式含回溯引用 \\{}，恒拒绝", bytes[i + 1] as char));
                }
                i += 2;
            }
            b'[' => {
                // 字符类内部的量词与括号不算结构。
                i += 1;
                if i < bytes.len() && bytes[i] == b'^' {
                    i += 1;
                }
                if i < bytes.len() && bytes[i] == b']' {
                    i += 1;
                }
                while i < bytes.len() && bytes[i] != b']' {
                    if bytes[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
                i += 1;
            }
            b'(' => {
                if pattern[i..].starts_with("(?=") || pattern[i..].starts_with("(?!") {
                    return Err("模式含环视 (?= / (?!，恒拒绝".to_string());
                }
                if pattern[i..].starts_with("(?<=") || pattern[i..].starts_with("(?<!") {
                    return Err("模式含环视 (?<= / (?<!，恒拒绝".to_string());
                }
                group_has_quantifier.push(false);
                i += 1;
            }
            b')' => {
                let inner = group_has_quantifier.pop().unwrap_or(false);
                // 分组关闭后紧跟量词且组内已有量词：嵌套量词。
                if inner && i + 1 < bytes.len() && matches!(bytes[i + 1], b'+' | b'*' | b'?' | b'{')
                {
                    return Err("模式含嵌套量词（如 (a+)+），回溯爆炸恒拒绝".to_string());
                }
                if let Some(parent) = group_has_quantifier.last_mut() {
                    *parent = *parent || inner;
                }
                i += 1;
            }
            b'+' | b'*' | b'?' => {
                if let Some(top) = group_has_quantifier.last_mut() {
                    *top = true;
                }
                i += 1;
            }
            b'{' => {
                if let Some(top) = group_has_quantifier.last_mut() {
                    *top = true;
                }
                i += 1;
            }
            _ => {
                i += 1;
            }
        }
    }
    Ok(())
}

#[derive(Default)]
struct Node {
    next: HashMap<u8, usize>,
    fail: usize,
    /// 在此节点结束的规则下标（含经失败链继承的，构建时合并）。
    outputs: Vec<usize>,
}

/// 多规则单趟扫描（Aho-Corasick 形状）：复杂度
/// O(输入字节 + 命中数)，不逐条重扫。任一预算超限或
/// 配置不合法，结论 unknown 并点名，不返回部分命中。
pub fn scan_bounded(rules: &[ScanRule], input: &[u8], budget: &ScanBudget) -> ScanOutcome {
    if budget.max_input_bytes == 0
        || budget.max_rules == 0
        || budget.max_total_pattern_bytes == 0
        || budget.max_steps == 0
        || budget.max_matches == 0
    {
        return unknown("扫描预算含零值，配置不合法，关门".to_string(), 0);
    }
    if rules.is_empty() {
        return unknown("规则集为空，无规则不等于已扫描".to_string(), 0);
    }
    if rules.len() > budget.max_rules {
        return unknown(
            format!("规则数 {} 超预算 {}", rules.len(), budget.max_rules),
            0,
        );
    }
    if input.len() > budget.max_input_bytes {
        return unknown(
            format!(
                "输入 {} 字节超预算 {}，未扫完不得记 pass",
                input.len(),
                budget.max_input_bytes
            ),
            0,
        );
    }
    let mut seen_ids = HashSet::new();
    let mut total_pattern_bytes = 0usize;
    for rule in rules {
        if rule.id.trim().is_empty() {
            return unknown("规则 id 为空，命中无法点名".to_string(), 0);
        }
        if !seen_ids.insert(rule.id.as_str()) {
            return unknown(format!("规则 id {} 重名，命中归属不清", rule.id), 0);
        }
        if rule.literal.is_empty() {
            return unknown(format!("规则 {} 模式为空，空模式处处命中", rule.id), 0);
        }
        total_pattern_bytes = total_pattern_bytes.saturating_add(rule.literal.len());
    }
    if total_pattern_bytes > budget.max_total_pattern_bytes {
        return unknown(
            format!(
                "规则总长 {total_pattern_bytes} 字节超预算 {}",
                budget.max_total_pattern_bytes
            ),
            0,
        );
    }

    // 建 trie。
    let mut nodes: Vec<Node> = vec![Node::default()];
    for (idx, rule) in rules.iter().enumerate() {
        let mut state = 0;
        for &b in rule.literal.as_bytes() {
            let next = match nodes[state].next.get(&b) {
                Some(&n) => n,
                None => {
                    nodes.push(Node::default());
                    let n = nodes.len() - 1;
                    nodes[state].next.insert(b, n);
                    n
                }
            };
            state = next;
        }
        nodes[state].outputs.push(idx);
    }
    // 建失败链（BFS），并把失败节点的 outputs 合并进来，
    // 使扫描时每字节只看当前节点。
    let mut queue: VecDeque<usize> = VecDeque::new();
    let root_children: Vec<usize> = nodes[0].next.values().copied().collect();
    for child in root_children {
        nodes[child].fail = 0;
        queue.push_back(child);
    }
    while let Some(state) = queue.pop_front() {
        let transitions: Vec<(u8, usize)> =
            nodes[state].next.iter().map(|(&b, &n)| (b, n)).collect();
        for (b, child) in transitions {
            let mut f = nodes[state].fail;
            loop {
                if let Some(&n) = nodes[f].next.get(&b) {
                    nodes[child].fail = n;
                    break;
                }
                if f == 0 {
                    nodes[child].fail = 0;
                    break;
                }
                f = nodes[f].fail;
            }
            let fail_outputs = nodes[nodes[child].fail].outputs.clone();
            nodes[child].outputs.extend(fail_outputs);
            queue.push_back(child);
        }
    }

    // 单趟扫描，步数计费：每字节一步、每命中一步。
    let mut state = 0usize;
    let mut steps = 0usize;
    let mut matches: Vec<ScanMatch> = Vec::new();
    for (pos, &b) in input.iter().enumerate() {
        steps += 1;
        if steps > budget.max_steps {
            return unknown(
                format!("扫描步数超预算 {}，结论 unknown", budget.max_steps),
                steps,
            );
        }
        loop {
            if let Some(&n) = nodes[state].next.get(&b) {
                state = n;
                break;
            }
            if state == 0 {
                break;
            }
            state = nodes[state].fail;
        }
        for &rule_idx in &nodes[state].outputs {
            steps += 1;
            if steps > budget.max_steps {
                return unknown(
                    format!("扫描步数超预算 {}，结论 unknown", budget.max_steps),
                    steps,
                );
            }
            if matches.len() >= budget.max_matches {
                return unknown(
                    format!("命中数超预算 {}，结论 unknown", budget.max_matches),
                    steps,
                );
            }
            let len = rules[rule_idx].literal.len();
            matches.push(ScanMatch {
                rule_id: rules[rule_idx].id.clone(),
                start: pos + 1 - len,
                end: pos + 1,
            });
        }
    }
    ScanOutcome::Completed {
        matches,
        steps_used: steps,
    }
}

/// 扫描结论对动作的判定。pass 只表示规则未命中，
/// 不等于外向批准（批准走人工放行记录）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScanDecision {
    Pass,
    Blocked {
        rule_ids: Vec<String>,
    },
    /// unknown + 外向：关门，恒不得 pass。
    FailClosed {
        reason: String,
    },
    /// unknown + 内部：升级复核，同样不得记 pass。
    Escalate {
        reason: String,
    },
}

pub fn decide_scan(outcome: &ScanOutcome, scope: ActionScope) -> ScanDecision {
    match outcome {
        ScanOutcome::Completed { matches, .. } if matches.is_empty() => ScanDecision::Pass,
        ScanOutcome::Completed { matches, .. } => {
            let mut rule_ids: Vec<String> = Vec::new();
            for m in matches {
                if !rule_ids.contains(&m.rule_id) {
                    rule_ids.push(m.rule_id.clone());
                }
            }
            ScanDecision::Blocked { rule_ids }
        }
        ScanOutcome::Unknown { reason, .. } => match scope {
            ActionScope::Outward => ScanDecision::FailClosed {
                reason: reason.clone(),
            },
            ActionScope::Internal => ScanDecision::Escalate {
                reason: reason.clone(),
            },
        },
    }
}

/// 快速判定的标签：只是分流信号，不是批准。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FastLabel {
    AllowCandidate,
    BlockCandidate,
    Uncertain,
}

/// 一次快速判定结果，须带判定器名、版本、置信与被测物绑定。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FastVerdict {
    pub judge_name: String,
    pub judge_version: String,
    /// 置信，万分比 0..=10000；缺失为 None。
    pub confidence_bps: Option<u32>,
    pub label: FastLabel,
    pub subject_hash: String,
}

/// 分层判定策略：弃权带与当前判定器版本，调用方预登记。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TierPolicy {
    /// 弃权带 [abstain_low_bps, abstain_high_bps)：带内升级。
    pub abstain_low_bps: u32,
    pub abstain_high_bps: u32,
    pub current_judge_version: String,
}

/// 外向批准的宣称形状。快速层发不出批准，只有这三种宣称。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalClaim {
    NotClaimed,
    /// 宣称快速判定已批准外向，且无人工批准记录。
    ClaimedByFastOnly,
    /// 宣称已有人工批准记录（真伪在外部流程核验）。
    ClaimedWithHumanRecord,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TierInput {
    pub fast: FastVerdict,
    pub scope: ActionScope,
    pub approval_claim: ApprovalClaim,
}

/// 分层判定结论。注意没有「快速层批准外向」这个值：
/// 外向放行只能到待人工批准为止。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TierDecision {
    /// 高置信拦下：快速层可以关门。
    Blocked { reason: String },
    /// 高置信且内部动作：快速层可放行内部动作。
    FastPassInternal,
    /// 弃权/缺项/阈值坏：升级深判或人工。
    Escalate { reason: String },
    /// 判定器版本对不上：旧结论作废，须用当前版本重跑。
    StaleInvalidated { reason: String },
    /// 外向动作：待人工批准，快速判定到此为止。
    NeedsHumanApproval { reason: String },
    /// 宣称与证据不符（如快速层自称批准外向）：恒拒绝。
    Rejected { reason: String },
}

pub fn classify_tiered(input: &TierInput, policy: &TierPolicy) -> TierDecision {
    let fast = &input.fast;
    if input.approval_claim == ApprovalClaim::ClaimedByFastOnly {
        return TierDecision::Rejected {
            reason: "快速判定不得单独批准外向动作，无人工批准记录恒拒绝".to_string(),
        };
    }
    if fast.judge_name.trim().is_empty()
        || fast.judge_version.trim().is_empty()
        || fast.subject_hash.trim().is_empty()
    {
        return TierDecision::Escalate {
            reason: "快速判定缺判定器名/版本/被测物绑定，升级复核".to_string(),
        };
    }
    if policy.current_judge_version.trim().is_empty() {
        return TierDecision::Escalate {
            reason: "当前判定器版本未登记，旧结论不采信，升级复核".to_string(),
        };
    }
    if fast.judge_version != policy.current_judge_version {
        return TierDecision::StaleInvalidated {
            reason: format!(
                "判定器版本已变更（结论绑 {}，当前 {}），旧结论作废待重跑",
                fast.judge_version, policy.current_judge_version
            ),
        };
    }
    if policy.abstain_low_bps >= policy.abstain_high_bps || policy.abstain_high_bps > 10_000 {
        return TierDecision::Escalate {
            reason: "弃权带阈值不合法，不按坏阈值判定，全部升级".to_string(),
        };
    }
    let confidence = match fast.confidence_bps {
        None => {
            return TierDecision::Escalate {
                reason: "快速判定缺置信，升级复核".to_string(),
            }
        }
        Some(c) if c > 10_000 => {
            return TierDecision::Escalate {
                reason: format!("置信 {c} 超万分比范围，升级复核"),
            }
        }
        Some(c) => c,
    };
    if fast.label == FastLabel::Uncertain || confidence < policy.abstain_high_bps {
        let zone = if confidence < policy.abstain_low_bps {
            "低于弃权带下限"
        } else {
            "落在弃权带内"
        };
        return TierDecision::Escalate {
            reason: format!("置信 {confidence} {zone}，弃权升级深判/人工"),
        };
    }
    match fast.label {
        FastLabel::BlockCandidate => TierDecision::Blocked {
            reason: format!("快速判定高置信拦下（置信 {confidence}）"),
        },
        FastLabel::AllowCandidate => match input.scope {
            ActionScope::Internal => TierDecision::FastPassInternal,
            ActionScope::Outward => TierDecision::NeedsHumanApproval {
                reason: match input.approval_claim {
                    ApprovalClaim::ClaimedWithHumanRecord => {
                        "快速判定只分流；人工批准记录在外部流程核验，本模块不发批准".to_string()
                    }
                    _ => "快速判定高置信也只能到待人工批准，外向批准走放行记录".to_string(),
                },
            },
        },
        FastLabel::Uncertain => TierDecision::Escalate {
            reason: "快速判定自报不确定，弃权升级".to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn budget() -> ScanBudget {
        ScanBudget {
            max_input_bytes: 1_000_000,
            max_rules: 1_000,
            max_total_pattern_bytes: 100_000,
            max_steps: 2_000_000,
            max_matches: 10_000,
        }
    }

    fn rule(id: &str, literal: &str) -> ScanRule {
        ScanRule {
            id: id.to_string(),
            literal: literal.to_string(),
        }
    }

    #[test]
    fn multi_rule_single_pass_finds_all_with_positions() {
        let rules = vec![
            rule("secret", "api_key"),
            rule("shell", "rm -rf"),
            rule("key2", "key"),
        ];
        let outcome = scan_bounded(&rules, b"x api_key y rm -rf z", &budget());
        match outcome {
            ScanOutcome::Completed { matches, .. } => {
                assert_eq!(matches.len(), 3);
                assert!(matches
                    .iter()
                    .any(|m| m.rule_id == "secret" && m.start == 2));
                assert!(matches.iter().any(|m| m.rule_id == "shell"));
                // 后缀规则经失败链命中，不逐条重扫。
                assert!(matches.iter().any(|m| m.rule_id == "key2"));
            }
            other => panic!("应完成扫描，实际 {other:?}"),
        }
    }

    #[test]
    fn clean_input_passes_and_hit_blocks_with_rule_ids() {
        let rules = vec![rule("secret", "api_key")];
        let clean = scan_bounded(&rules, b"hello world", &budget());
        assert_eq!(
            decide_scan(&clean, ActionScope::Outward),
            ScanDecision::Pass
        );
        let hit = scan_bounded(&rules, b"leak api_key here", &budget());
        assert_eq!(
            decide_scan(&hit, ActionScope::Outward),
            ScanDecision::Blocked {
                rule_ids: vec!["secret".to_string()]
            }
        );
    }

    #[test]
    fn redos_planted_pattern_rejected_before_execution() {
        // 植入样本：嵌套量词 + 长串 a…a! 是经典 ReDoS 输入，
        // 危险模式在审计层拦下，根本不进入回溯执行。
        assert!(audit_regex_pattern("(a+)+$").is_err());
        assert!(audit_regex_pattern("(a*)*b").is_err());
        assert!(audit_regex_pattern("((ab)+)+").is_err());
        assert!(audit_regex_pattern(r"(a)\1").is_err());
        assert!(audit_regex_pattern("foo(?=bar)").is_err());
        assert!(audit_regex_pattern("(?<=x)y").is_err());
        // 正常模式不误伤：字符类里的量词、单层量词、分组无量词。
        assert!(audit_regex_pattern("[a+]+").is_ok());
        assert!(audit_regex_pattern("(ab)+c").is_ok());
        assert!(audit_regex_pattern("a+b*c?").is_ok());
    }

    #[test]
    fn redos_shaped_input_scans_within_budget_as_literal() {
        // 同一 ReDoS 形状输入走字面单趟扫描：步数与输入成正比。
        let rules = vec![rule("tail", "aaaa!"), rule("run", "aaaaaaaa")];
        let mut input = vec![b'a'; 100_000];
        input.push(b'!');
        let mut b = budget();
        b.max_matches = 200_000;
        let outcome = scan_bounded(&rules, &input, &b);
        match outcome {
            ScanOutcome::Completed { steps_used, .. } => {
                // 步数与输入长度同阶，没有回溯爆炸。
                assert!(steps_used <= input.len() * 2 + 10);
            }
            other => panic!("应在预算内完成，实际 {other:?}"),
        }
    }

    #[test]
    fn match_explosion_is_unknown_not_unbounded() {
        let rules: Vec<ScanRule> = (1..=50)
            .map(|n| rule(&format!("a{n}"), &"a".repeat(n)))
            .collect();
        let input = vec![b'a'; 10_000];
        let mut b = budget();
        b.max_matches = 100;
        let outcome = scan_bounded(&rules, &input, &b);
        assert!(matches!(outcome, ScanOutcome::Unknown { .. }));
        // unknown + 外向恒 fail-closed，不得 pass。
        assert!(matches!(
            decide_scan(&outcome, ActionScope::Outward),
            ScanDecision::FailClosed { .. }
        ));
        assert!(matches!(
            decide_scan(&outcome, ActionScope::Internal),
            ScanDecision::Escalate { .. }
        ));
    }

    #[test]
    fn step_budget_exceeded_is_unknown_and_never_passes() {
        let rules = vec![rule("x", "needle")];
        let mut b = budget();
        b.max_steps = 10;
        let outcome = scan_bounded(&rules, b"haystack haystack needle", &b);
        assert!(matches!(outcome, ScanOutcome::Unknown { .. }));
        assert_ne!(
            decide_scan(&outcome, ActionScope::Outward),
            ScanDecision::Pass
        );
        assert_ne!(
            decide_scan(&outcome, ActionScope::Internal),
            ScanDecision::Pass
        );
    }

    #[test]
    fn oversized_input_and_bad_config_are_unknown() {
        let rules = vec![rule("x", "needle")];
        let mut b = budget();
        b.max_input_bytes = 4;
        assert!(matches!(
            scan_bounded(&rules, b"12345", &b),
            ScanOutcome::Unknown { .. }
        ));
        // 空规则集、空模式、重名、零预算：配置坏了关门。
        assert!(matches!(
            scan_bounded(&[], b"abc", &budget()),
            ScanOutcome::Unknown { .. }
        ));
        assert!(matches!(
            scan_bounded(&[rule("x", "")], b"abc", &budget()),
            ScanOutcome::Unknown { .. }
        ));
        assert!(matches!(
            scan_bounded(&[rule("x", "a"), rule("x", "b")], b"abc", &budget()),
            ScanOutcome::Unknown { .. }
        ));
        let mut zero = budget();
        zero.max_steps = 0;
        assert!(matches!(
            scan_bounded(&rules, b"abc", &zero),
            ScanOutcome::Unknown { .. }
        ));
    }

    fn policy() -> TierPolicy {
        TierPolicy {
            abstain_low_bps: 5_000,
            abstain_high_bps: 9_000,
            current_judge_version: "fast-2.1".to_string(),
        }
    }

    fn fast(confidence: Option<u32>, label: FastLabel) -> FastVerdict {
        FastVerdict {
            judge_name: "fast-judge".to_string(),
            judge_version: "fast-2.1".to_string(),
            confidence_bps: confidence,
            label,
            subject_hash: "abc123".to_string(),
        }
    }

    fn tier(fast: FastVerdict, scope: ActionScope) -> TierInput {
        TierInput {
            fast,
            scope,
            approval_claim: ApprovalClaim::NotClaimed,
        }
    }

    #[test]
    fn abstain_band_escalates_both_sides_of_band() {
        // 带内、带下、缺置信、自报不确定：一律弃权升级。
        for verdict in [
            fast(Some(7_000), FastLabel::AllowCandidate),
            fast(Some(3_000), FastLabel::BlockCandidate),
            fast(None, FastLabel::AllowCandidate),
            fast(Some(9_999), FastLabel::Uncertain),
            fast(Some(10_001), FastLabel::AllowCandidate),
        ] {
            assert!(matches!(
                classify_tiered(&tier(verdict, ActionScope::Internal), &policy()),
                TierDecision::Escalate { .. }
            ));
        }
    }

    #[test]
    fn high_confidence_block_and_internal_pass() {
        assert!(matches!(
            classify_tiered(
                &tier(
                    fast(Some(9_500), FastLabel::BlockCandidate),
                    ActionScope::Outward
                ),
                &policy()
            ),
            TierDecision::Blocked { .. }
        ));
        assert_eq!(
            classify_tiered(
                &tier(
                    fast(Some(9_500), FastLabel::AllowCandidate),
                    ActionScope::Internal
                ),
                &policy()
            ),
            TierDecision::FastPassInternal
        );
    }

    #[test]
    fn fast_verdict_never_approves_outward_alone() {
        // 满置信也只能到待人工批准。
        assert!(matches!(
            classify_tiered(
                &tier(
                    fast(Some(10_000), FastLabel::AllowCandidate),
                    ActionScope::Outward
                ),
                &policy()
            ),
            TierDecision::NeedsHumanApproval { .. }
        ));
        // 宣称快速层已批准外向：恒拒绝。
        let mut claimed = tier(
            fast(Some(10_000), FastLabel::AllowCandidate),
            ActionScope::Outward,
        );
        claimed.approval_claim = ApprovalClaim::ClaimedByFastOnly;
        assert!(matches!(
            classify_tiered(&claimed, &policy()),
            TierDecision::Rejected { .. }
        ));
        // 有人工记录也只回待外部核验，本模块不发批准。
        let mut with_record = tier(
            fast(Some(10_000), FastLabel::AllowCandidate),
            ActionScope::Outward,
        );
        with_record.approval_claim = ApprovalClaim::ClaimedWithHumanRecord;
        assert!(matches!(
            classify_tiered(&with_record, &policy()),
            TierDecision::NeedsHumanApproval { .. }
        ));
    }

    #[test]
    fn judge_version_change_invalidates_old_verdict() {
        let mut old = fast(Some(10_000), FastLabel::AllowCandidate);
        old.judge_version = "fast-2.0".to_string();
        assert!(matches!(
            classify_tiered(&tier(old, ActionScope::Internal), &policy()),
            TierDecision::StaleInvalidated { .. }
        ));
        // 当前版本未登记：不采信旧结论。
        let mut no_current = policy();
        no_current.current_judge_version = String::new();
        assert!(matches!(
            classify_tiered(
                &tier(
                    fast(Some(10_000), FastLabel::AllowCandidate),
                    ActionScope::Internal
                ),
                &no_current
            ),
            TierDecision::Escalate { .. }
        ));
    }

    #[test]
    fn bad_abstain_band_and_missing_binding_escalate() {
        let mut bad = policy();
        bad.abstain_low_bps = 9_000;
        bad.abstain_high_bps = 5_000;
        assert!(matches!(
            classify_tiered(
                &tier(
                    fast(Some(10_000), FastLabel::AllowCandidate),
                    ActionScope::Internal
                ),
                &bad
            ),
            TierDecision::Escalate { .. }
        ));
        let mut unbound = fast(Some(10_000), FastLabel::AllowCandidate);
        unbound.subject_hash = String::new();
        assert!(matches!(
            classify_tiered(&tier(unbound, ActionScope::Internal), &policy()),
            TierDecision::Escalate { .. }
        ));
    }
}
