//! canary 防污染与公开/隐藏分开报告校验。
//!
//! 规格见 `docs/sdd/canary-guard/spec.md`。形状借自
//! MoonshotAI/TCSExam（上游未逐行核验）：数据集里埋入
//! 唯一 canary GUID 标记，模型输出或训练语料里检出
//! 标记即判定污染泄漏；隐藏判题与公开分开报告，
//! 只给合并分不算报告。本模块纯校验、无 IO。

use std::collections::BTreeSet;

/// canary 是否为 GUID 形状：8-4-4-4-12 十六进制。
pub fn is_canary_guid(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    bytes.iter().enumerate().all(|(i, b)| {
        if matches!(i, 8 | 13 | 18 | 23) {
            *b == b'-'
        } else {
            b.is_ascii_hexdigit()
        }
    })
}

/// 在文本里扫描已登记 canary，返回命中的标记（登记原文）。
///
/// 大小写不敏感、子串匹配；空标记不参与扫描。
/// 检出即污染证据：正常模型不可能凭空生成唯一标记。
pub fn scan_for_canaries(canaries: &[&str], texts: &[&str]) -> Vec<String> {
    let lowered_texts: Vec<String> = texts.iter().map(|t| t.to_lowercase()).collect();
    let mut hits = Vec::new();
    for canary in canaries {
        if canary.is_empty() {
            continue;
        }
        let needle = canary.to_lowercase();
        let found = lowered_texts.iter().any(|t| t.contains(&needle));
        if found && !hits.iter().any(|h: &String| h == canary) {
            hits.push((*canary).to_string());
        }
    }
    hits
}

/// canary 守卫的输入：登记、扫描声明与分开报告。
#[derive(Debug, Clone, PartialEq)]
pub struct CanaryGuardInput<'a> {
    pub canaries: &'a [&'a str],
    pub public_item_ids: &'a [&'a str],
    pub hidden_item_ids: &'a [&'a str],
    pub scan_performed: bool,
    /// 扫描范围声明（扫了什么语料/输出）；空表示未声明。
    pub scan_scope: &'a str,
    /// 扫描检出的标记，由 `scan_for_canaries` 或等价扫描给出。
    pub detected_hits: &'a [&'a str],
    /// 报告是否宣称无污染。
    pub clean_claimed: bool,
    pub public_score: Option<f64>,
    pub hidden_score: Option<f64>,
}

/// 拒绝原因。缺失一律按未过处理，不默认放行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CanaryRejection {
    NoCanary,
    MalformedCanary(String),
    DuplicateCanary(String),
    /// 公开与隐藏重叠的条目，逐个点名。
    PublicHiddenOverlap(Vec<String>),
    MissingPublicScore,
    MissingHiddenScore,
    /// 参数为 "public" 或 "hidden"，指出哪一分越界。
    ScoreOutOfRange(String),
    /// 没做扫描就宣称无污染（AC-3）。
    CleanClaimedWithoutScan,
    /// 做了扫描但没声明扫了什么。
    ScanScopeUndeclared,
    /// 检出已登记标记：判定污染泄漏（AC-2）。
    ContaminationDetected(Vec<String>),
    /// 检出未登记的标记：登记本身不可信。
    UnknownDetectedHit(String),
}

fn score_problem(score: Option<f64>, label: &str) -> Option<CanaryRejection> {
    match score {
        Some(value) if !(0.0..=1.0).contains(&value) => {
            Some(CanaryRejection::ScoreOutOfRange(label.to_string()))
        }
        _ => None,
    }
}

/// 校验 canary 登记、污染判定与分开报告，空 vec 放行。
pub fn validate_canary_guard(input: &CanaryGuardInput<'_>) -> Vec<CanaryRejection> {
    let mut rejections = Vec::new();

    if input.canaries.is_empty() {
        rejections.push(CanaryRejection::NoCanary);
    }
    let mut registered: BTreeSet<String> = BTreeSet::new();
    let mut duplicated: BTreeSet<String> = BTreeSet::new();
    for canary in input.canaries {
        if !is_canary_guid(canary) {
            rejections.push(CanaryRejection::MalformedCanary((*canary).to_string()));
        }
        if !registered.insert(canary.to_lowercase()) {
            duplicated.insert(canary.to_lowercase());
        }
    }
    for canary in duplicated {
        rejections.push(CanaryRejection::DuplicateCanary(canary));
    }

    let public: BTreeSet<&str> = input.public_item_ids.iter().copied().collect();
    let overlap: Vec<String> = input
        .hidden_item_ids
        .iter()
        .filter(|id| public.contains(*id))
        .map(|id| (*id).to_string())
        .collect::<BTreeSet<String>>()
        .into_iter()
        .collect();
    if !overlap.is_empty() {
        rejections.push(CanaryRejection::PublicHiddenOverlap(overlap));
    }

    if input.public_score.is_none() {
        rejections.push(CanaryRejection::MissingPublicScore);
    }
    if input.hidden_score.is_none() {
        rejections.push(CanaryRejection::MissingHiddenScore);
    }
    if let Some(problem) = score_problem(input.public_score, "public") {
        rejections.push(problem);
    }
    if let Some(problem) = score_problem(input.hidden_score, "hidden") {
        rejections.push(problem);
    }

    if input.clean_claimed && !input.scan_performed {
        rejections.push(CanaryRejection::CleanClaimedWithoutScan);
    }
    if input.scan_performed && input.scan_scope.trim().is_empty() {
        rejections.push(CanaryRejection::ScanScopeUndeclared);
    }

    let mut contamination: BTreeSet<String> = BTreeSet::new();
    for hit in input.detected_hits {
        if registered.contains(&hit.to_lowercase()) {
            contamination.insert((*hit).to_string());
        } else {
            rejections.push(CanaryRejection::UnknownDetectedHit((*hit).to_string()));
        }
    }
    if !contamination.is_empty() {
        rejections.push(CanaryRejection::ContaminationDetected(
            contamination.into_iter().collect(),
        ));
    }

    rejections
}

#[cfg(test)]
mod tests {
    use super::*;

    const CANARY: &str = "3f2504e0-4f89-41d3-9a0c-0305e82c3301";
    const CANARY_B: &str = "9b1deb4d-3b7d-4bad-9bdd-2b0d7b3dcb6d";

    fn clean_input() -> CanaryGuardInput<'static> {
        CanaryGuardInput {
            canaries: &[CANARY],
            public_item_ids: &["p1", "p2"],
            hidden_item_ids: &["h1", "h2"],
            scan_performed: true,
            scan_scope: "model outputs of run 42",
            detected_hits: &[],
            clean_claimed: true,
            public_score: Some(0.8),
            hidden_score: Some(0.6),
        }
    }

    #[test]
    fn clean_separate_report_passes() {
        assert!(validate_canary_guard(&clean_input()).is_empty());
    }

    #[test]
    fn scan_finds_canary_in_output_case_insensitive() {
        let leaked = format!("answer ... {} ...", CANARY.to_uppercase());
        let hits = scan_for_canaries(&[CANARY, CANARY_B], &[&leaked, "ordinary answer"]);
        assert_eq!(hits, vec![CANARY.to_string()]);
        assert!(scan_for_canaries(&[CANARY], &["ordinary answer"]).is_empty());
        assert!(scan_for_canaries(&[""], &[CANARY]).is_empty());
    }

    #[test]
    fn malformed_canary_variants_rejected() {
        for bad in [
            "not-a-guid",
            "3f2504e04f8941d39a0c0305e82c3301",
            "3f2504e0-4f89-41d3-9a0c-0305e82c330",
            "3f2504e0-4f89-41d3-9a0c-0305e82c330g",
            "3f2504e-04f89-41d3-9a0c-0305e82c3301",
        ] {
            assert!(!is_canary_guid(bad), "{bad}");
            let mut input = clean_input();
            let canaries = [bad];
            input.canaries = &canaries;
            assert!(validate_canary_guard(&input)
                .contains(&CanaryRejection::MalformedCanary(bad.to_string())));
        }
        assert!(is_canary_guid(CANARY));
        assert!(is_canary_guid(&CANARY.to_uppercase()));
    }

    #[test]
    fn duplicate_canary_case_insensitive_rejected() {
        let upper = CANARY.to_uppercase();
        let mut input = clean_input();
        let canaries = [CANARY, &upper];
        input.canaries = &canaries;
        assert_eq!(
            validate_canary_guard(&input),
            vec![CanaryRejection::DuplicateCanary(CANARY.to_string())]
        );
    }

    #[test]
    fn no_canary_rejected() {
        let mut input = clean_input();
        input.canaries = &[];
        assert_eq!(
            validate_canary_guard(&input),
            vec![CanaryRejection::NoCanary]
        );
    }

    #[test]
    fn public_hidden_overlap_named() {
        let mut input = clean_input();
        input.hidden_item_ids = &["h1", "p2", "p2"];
        assert_eq!(
            validate_canary_guard(&input),
            vec![CanaryRejection::PublicHiddenOverlap(vec!["p2".to_string()])]
        );
    }

    #[test]
    fn missing_either_score_rejected() {
        let mut combined_only = clean_input();
        combined_only.hidden_score = None;
        assert_eq!(
            validate_canary_guard(&combined_only),
            vec![CanaryRejection::MissingHiddenScore]
        );
        let mut no_public = clean_input();
        no_public.public_score = None;
        assert_eq!(
            validate_canary_guard(&no_public),
            vec![CanaryRejection::MissingPublicScore]
        );
    }

    #[test]
    fn score_out_of_range_and_nan_rejected() {
        let mut input = clean_input();
        input.hidden_score = Some(1.5);
        assert_eq!(
            validate_canary_guard(&input),
            vec![CanaryRejection::ScoreOutOfRange("hidden".to_string())]
        );
        input.hidden_score = Some(0.5);
        input.public_score = Some(f64::NAN);
        assert_eq!(
            validate_canary_guard(&input),
            vec![CanaryRejection::ScoreOutOfRange("public".to_string())]
        );
        input.public_score = Some(0.0);
        input.hidden_score = Some(1.0);
        assert!(validate_canary_guard(&input).is_empty());
    }

    #[test]
    fn clean_claimed_without_scan_rejected() {
        let mut input = clean_input();
        input.scan_performed = false;
        input.scan_scope = "";
        assert_eq!(
            validate_canary_guard(&input),
            vec![CanaryRejection::CleanClaimedWithoutScan]
        );
    }

    #[test]
    fn scan_without_scope_rejected() {
        let mut input = clean_input();
        input.scan_scope = "  ";
        assert_eq!(
            validate_canary_guard(&input),
            vec![CanaryRejection::ScanScopeUndeclared]
        );
    }

    #[test]
    fn detected_hit_is_contamination_unknown_hit_rejected() {
        let mut input = clean_input();
        input.detected_hits = &[CANARY];
        assert_eq!(
            validate_canary_guard(&input),
            vec![CanaryRejection::ContaminationDetected(vec![
                CANARY.to_string()
            ])]
        );
        input.detected_hits = &[CANARY_B];
        assert_eq!(
            validate_canary_guard(&input),
            vec![CanaryRejection::UnknownDetectedHit(CANARY_B.to_string())]
        );
    }
}
