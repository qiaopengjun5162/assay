//! 基准泄漏审计闸门：切分清单核对 + 独立推理复跑。
//!
//! 规格见 `docs/sdd/leakage-audit/spec.md`。教训来源：测试数据混入
//! 训练集且低分掩盖泄漏（Stream3D-VLM 撤稿事件，作者自述）。
//! 本模块纯校验、无 IO；闸门只拒绝或放行，不改分数、不抬评级。

use std::collections::BTreeSet;

/// 切分清单：训练集与测试集的条目 id（或内容哈希）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitManifest<'a> {
    pub train_ids: &'a [&'a str],
    pub test_ids: &'a [&'a str],
    /// 清单摘要，复跑记录须与之对上。
    pub digest: &'a str,
}

/// 独立推理复跑记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndependentRerun<'a> {
    /// 复跑所用推理路径 id，须与原始路径不同。
    pub path_id: &'a str,
    /// 复跑所用切分清单摘要，须与提交清单一致。
    pub manifest_digest: &'a str,
}

/// 「无污染」结论的证据基础。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CleanClaimBasis {
    /// 两道检查全过（唯一可接受的基础）。
    BothChecksPassed,
    /// 只有低分——低分不能证明无污染，拒绝。
    LowScoreOnly,
    /// 只有提交方自述——拒绝。
    SelfReportedOnly,
}

/// 评级前泄漏审计的输入。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeakageAuditInput<'a> {
    pub manifest: Option<SplitManifest<'a>>,
    pub original_path_id: &'a str,
    pub rerun: Option<IndependentRerun<'a>>,
    pub clean_claim: CleanClaimBasis,
}

/// 拒绝原因。缺失一律按未过处理，不默认放行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeakageRejection {
    MissingManifest,
    EmptyTrainSet,
    EmptyTestSet,
    DuplicateTrainId(String),
    DuplicateTestId(String),
    /// 训练集与测试集重叠的条目，逐个点名。
    OverlappingIds(Vec<String>),
    MissingDigest,
    MissingRerun,
    /// 复跑与原始是同一条推理路径，不算独立复跑。
    RerunNotIndependent,
    /// 复跑所用清单摘要与提交清单对不上。
    RerunDigestMismatch,
    /// 以低分作为无污染证据。
    LowScoreAsCleanEvidence,
    /// 以自述作为无污染证据。
    SelfReportAsCleanEvidence,
}

fn duplicates(ids: &[&str]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut dup = Vec::new();
    for id in ids {
        if !seen.insert(*id) && !dup.iter().any(|d: &String| d == id) {
            dup.push((*id).to_string());
        }
    }
    dup
}

/// 评级前泄漏审计：返回全部拒绝原因，空 vec 表示放行。
///
/// 两道检查缺一不可，且与分数无关——分数再低也不能替代检查
/// （AC-3），清单或复跑缺失按未过处理（AC-4）。
pub fn validate_leakage_audit(input: &LeakageAuditInput<'_>) -> Vec<LeakageRejection> {
    let mut rejections = Vec::new();

    match input.clean_claim {
        CleanClaimBasis::BothChecksPassed => {}
        CleanClaimBasis::LowScoreOnly => {
            rejections.push(LeakageRejection::LowScoreAsCleanEvidence);
        }
        CleanClaimBasis::SelfReportedOnly => {
            rejections.push(LeakageRejection::SelfReportAsCleanEvidence);
        }
    }

    let manifest = match &input.manifest {
        Some(m) => m,
        None => {
            rejections.push(LeakageRejection::MissingManifest);
            if input.rerun.is_none() {
                rejections.push(LeakageRejection::MissingRerun);
            }
            return rejections;
        }
    };

    if manifest.train_ids.is_empty() {
        rejections.push(LeakageRejection::EmptyTrainSet);
    }
    if manifest.test_ids.is_empty() {
        rejections.push(LeakageRejection::EmptyTestSet);
    }
    for id in duplicates(manifest.train_ids) {
        rejections.push(LeakageRejection::DuplicateTrainId(id));
    }
    for id in duplicates(manifest.test_ids) {
        rejections.push(LeakageRejection::DuplicateTestId(id));
    }
    let train: BTreeSet<&str> = manifest.train_ids.iter().copied().collect();
    let overlap: Vec<String> = manifest
        .test_ids
        .iter()
        .filter(|id| train.contains(*id))
        .map(|id| (*id).to_string())
        .collect();
    if !overlap.is_empty() {
        rejections.push(LeakageRejection::OverlappingIds(overlap));
    }
    if manifest.digest.is_empty() {
        rejections.push(LeakageRejection::MissingDigest);
    }

    match &input.rerun {
        None => rejections.push(LeakageRejection::MissingRerun),
        Some(rerun) => {
            if rerun.path_id == input.original_path_id || rerun.path_id.is_empty() {
                rejections.push(LeakageRejection::RerunNotIndependent);
            }
            if rerun.manifest_digest != manifest.digest {
                rejections.push(LeakageRejection::RerunDigestMismatch);
            }
        }
    }

    rejections
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clean_input() -> LeakageAuditInput<'static> {
        LeakageAuditInput {
            manifest: Some(SplitManifest {
                train_ids: &["t1", "t2"],
                test_ids: &["e1", "e2"],
                digest: "sha256:abc",
            }),
            original_path_id: "runner-a",
            rerun: Some(IndependentRerun {
                path_id: "runner-b",
                manifest_digest: "sha256:abc",
            }),
            clean_claim: CleanClaimBasis::BothChecksPassed,
        }
    }

    #[test]
    fn both_checks_pass_allows_rating() {
        assert!(validate_leakage_audit(&clean_input()).is_empty());
    }

    #[test]
    fn overlap_is_named() {
        let mut input = clean_input();
        input.manifest.as_mut().unwrap().test_ids = &["e1", "t2"];
        assert_eq!(
            validate_leakage_audit(&input),
            vec![LeakageRejection::OverlappingIds(vec!["t2".to_string()])]
        );
    }

    #[test]
    fn missing_manifest_and_rerun_rejected() {
        let input = LeakageAuditInput {
            manifest: None,
            original_path_id: "runner-a",
            rerun: None,
            clean_claim: CleanClaimBasis::BothChecksPassed,
        };
        assert_eq!(
            validate_leakage_audit(&input),
            vec![
                LeakageRejection::MissingManifest,
                LeakageRejection::MissingRerun
            ]
        );
    }

    #[test]
    fn empty_and_duplicate_ids_rejected() {
        let mut input = clean_input();
        input.manifest.as_mut().unwrap().train_ids = &["t1", "t1"];
        input.manifest.as_mut().unwrap().test_ids = &[];
        let r = validate_leakage_audit(&input);
        assert!(r.contains(&LeakageRejection::EmptyTestSet));
        assert!(r.contains(&LeakageRejection::DuplicateTrainId("t1".to_string())));
    }

    #[test]
    fn same_path_rerun_not_independent() {
        let mut input = clean_input();
        input.rerun.as_mut().unwrap().path_id = "runner-a";
        assert_eq!(
            validate_leakage_audit(&input),
            vec![LeakageRejection::RerunNotIndependent]
        );
    }

    #[test]
    fn digest_mismatch_rejected() {
        let mut input = clean_input();
        input.rerun.as_mut().unwrap().manifest_digest = "sha256:other";
        assert_eq!(
            validate_leakage_audit(&input),
            vec![LeakageRejection::RerunDigestMismatch]
        );
    }

    #[test]
    fn low_score_is_not_clean_evidence() {
        // 即使两道检查的输入齐全，证据基础写成「低分」也拒绝：
        // 低分掩盖泄漏正是本闸门要堵的失效形状。
        let mut input = clean_input();
        input.clean_claim = CleanClaimBasis::LowScoreOnly;
        assert_eq!(
            validate_leakage_audit(&input),
            vec![LeakageRejection::LowScoreAsCleanEvidence]
        );
    }

    #[test]
    fn self_report_is_not_clean_evidence() {
        let mut input = clean_input();
        input.clean_claim = CleanClaimBasis::SelfReportedOnly;
        assert_eq!(
            validate_leakage_audit(&input),
            vec![LeakageRejection::SelfReportAsCleanEvidence]
        );
    }
    #[test]
    fn empty_digest_and_empty_train_rejected() {
        let mut input = clean_input();
        input.manifest.as_mut().unwrap().train_ids = &[];
        input.manifest.as_mut().unwrap().digest = "";
        input.rerun.as_mut().unwrap().manifest_digest = "";
        let r = validate_leakage_audit(&input);
        assert!(r.contains(&LeakageRejection::EmptyTrainSet));
        assert!(r.contains(&LeakageRejection::MissingDigest));
    }

    #[test]
    fn empty_rerun_path_not_independent() {
        let mut input = clean_input();
        input.rerun.as_mut().unwrap().path_id = "";
        assert_eq!(
            validate_leakage_audit(&input),
            vec![LeakageRejection::RerunNotIndependent]
        );
    }

    #[test]
    fn duplicate_test_id_named_once() {
        let mut input = clean_input();
        input.manifest.as_mut().unwrap().test_ids = &["e1", "e1", "e1"];
        assert_eq!(
            validate_leakage_audit(&input),
            vec![LeakageRejection::DuplicateTestId("e1".to_string())]
        );
    }

    #[test]
    fn missing_rerun_rejected_even_with_clean_manifest() {
        let mut input = clean_input();
        input.rerun = None;
        assert_eq!(
            validate_leakage_audit(&input),
            vec![LeakageRejection::MissingRerun]
        );
    }
}
