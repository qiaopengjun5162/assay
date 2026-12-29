//! 多 provider 预检与对照表校验。
//!
//! 规格见 `docs/sdd/vendor-preflight/spec.md`。形状借自
//! MoonshotAI/Kimi-Vendor-Verifier（上游未逐行核验）：
//! pre-flight 预检先行，预检失败不计分但显式列为被
//! 排除，多 provider 对照表只在可比条件齐同时成立。
//! 本模块纯校验、无 IO；不发网络请求，不改分数。

use std::collections::BTreeSet;

/// 一次运行的预检声明。结果由调用方填，本校验只查自洽。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preflight {
    pub endpoint_reachable: bool,
    pub auth_ok: bool,
    pub context_window: usize,
    /// 所需上下文；为 0 表示没声明过，预检不算通过。
    pub required_context: usize,
    pub deterministic_supported: bool,
}

impl Preflight {
    pub fn passed(&self) -> bool {
        self.endpoint_reachable
            && self.auth_ok
            && self.required_context > 0
            && self.context_window >= self.required_context
            && self.deterministic_supported
    }
}

/// 对照表里的一行：一个 provider 的一次运行。
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderRun<'a> {
    pub provider: &'a str,
    pub model_id: &'a str,
    pub declared_model_id: &'a str,
    pub preflight: Preflight,
    pub benchmark_version: &'a str,
    pub prompt_digest: &'a str,
    pub rubric_version: &'a str,
    pub score: Option<f64>,
    pub scored_samples: usize,
    pub total_samples: usize,
    /// 报告是否宣称该行已进入排名。
    pub claimed_ranked: bool,
}

/// 一行在对照表里的状态。失败不记 0 分，也不进排名分母。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderStatus {
    Scored,
    ExcludedNotScored,
}

fn model_matches(run: &ProviderRun<'_>) -> bool {
    !run.model_id.is_empty() && run.model_id == run.declared_model_id
}

fn preflight_ok(run: &ProviderRun<'_>) -> bool {
    run.preflight.passed() && model_matches(run)
}

/// 该行状态：预检（含模型身份）通过且有分数才计分。
pub fn provider_status(run: &ProviderRun<'_>) -> ProviderStatus {
    if preflight_ok(run) && run.score.is_some() {
        ProviderStatus::Scored
    } else {
        ProviderStatus::ExcludedNotScored
    }
}

/// 拒绝原因。缺失一律按未过处理，不默认放行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VendorRejection {
    EmptyComparison,
    DuplicateProvider(String),
    /// 实际模型与声明模型对不上却带了分数。
    ModelMismatchScored(String),
    /// 预检失败却带了分数——失败不计分（AC-3）。
    PreflightFailedButScored(String),
    /// 预检失败却宣称已排名。
    PreflightFailedButRanked(String),
    /// 预检通过却没有分数。
    PassedButMissingScore(String),
    ScoreOutOfRange(String),
    InvalidSampleCounts(String),
    IncomparableBenchmarkVersion,
    IncomparablePromptDigest,
    IncomparableRubricVersion,
    /// 全部行都被排除，没有计分行的表不是结论（AC-6）。
    NoScoredProvider,
}

fn incomparable<'a>(values: impl Iterator<Item = &'a str>) -> bool {
    let distinct: BTreeSet<&str> = values.collect();
    distinct.len() != 1 || distinct.contains("")
}

/// 校验多 provider 对照表：返回全部拒绝原因，空 vec 放行。
pub fn validate_provider_comparison(runs: &[ProviderRun<'_>]) -> Vec<VendorRejection> {
    let mut rejections = Vec::new();
    if runs.is_empty() {
        rejections.push(VendorRejection::EmptyComparison);
        return rejections;
    }

    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut duplicated: BTreeSet<&str> = BTreeSet::new();
    for run in runs {
        if !seen.insert(run.provider) {
            duplicated.insert(run.provider);
        }
    }
    for provider in duplicated {
        rejections.push(VendorRejection::DuplicateProvider(provider.to_string()));
    }

    if incomparable(runs.iter().map(|r| r.benchmark_version)) {
        rejections.push(VendorRejection::IncomparableBenchmarkVersion);
    }
    if incomparable(runs.iter().map(|r| r.prompt_digest)) {
        rejections.push(VendorRejection::IncomparablePromptDigest);
    }
    if incomparable(runs.iter().map(|r| r.rubric_version)) {
        rejections.push(VendorRejection::IncomparableRubricVersion);
    }

    for run in runs {
        let name = run.provider.to_string();
        if !model_matches(run) && run.score.is_some() {
            rejections.push(VendorRejection::ModelMismatchScored(name.clone()));
        }
        if !run.preflight.passed() && run.score.is_some() {
            rejections.push(VendorRejection::PreflightFailedButScored(name.clone()));
        }
        if !preflight_ok(run) && run.claimed_ranked {
            rejections.push(VendorRejection::PreflightFailedButRanked(name.clone()));
        }
        if preflight_ok(run) && run.score.is_none() {
            rejections.push(VendorRejection::PassedButMissingScore(name.clone()));
        }
        if let Some(score) = run.score {
            if !(0.0..=1.0).contains(&score) {
                rejections.push(VendorRejection::ScoreOutOfRange(name.clone()));
            }
            if run.scored_samples == 0 {
                rejections.push(VendorRejection::InvalidSampleCounts(name.clone()));
            }
        }
        if run.scored_samples > run.total_samples {
            rejections.push(VendorRejection::InvalidSampleCounts(name));
        }
    }

    let any_scored = runs.iter().any(|r| provider_status(r) == ProviderStatus::Scored);
    if !any_scored {
        rejections.push(VendorRejection::NoScoredProvider);
    }

    rejections
}

#[cfg(test)]
mod tests {
    use super::*;

    fn passing_preflight() -> Preflight {
        Preflight {
            endpoint_reachable: true,
            auth_ok: true,
            context_window: 128_000,
            required_context: 32_000,
            deterministic_supported: true,
        }
    }

    fn run(provider: &'static str) -> ProviderRun<'static> {
        ProviderRun {
            provider,
            model_id: "model-a",
            declared_model_id: "model-a",
            preflight: passing_preflight(),
            benchmark_version: "bench-v3",
            prompt_digest: "sha256:prompts",
            rubric_version: "rubric-v2",
            score: Some(0.75),
            scored_samples: 100,
            total_samples: 100,
            claimed_ranked: true,
        }
    }

    #[test]
    fn comparable_scored_rows_pass() {
        let runs = vec![run("vendor-a"), run("vendor-b")];
        assert!(validate_provider_comparison(&runs).is_empty());
        assert_eq!(provider_status(&runs[0]), ProviderStatus::Scored);
    }

    #[test]
    fn preflight_failure_excluded_not_scored() {
        let mut failed = run("vendor-b");
        failed.preflight.endpoint_reachable = false;
        failed.score = None;
        failed.scored_samples = 0;
        failed.claimed_ranked = false;
        let runs = vec![run("vendor-a"), failed];
        // 失败行显式列为被排除，不记 0 分，对照表仍成立。
        assert!(validate_provider_comparison(&runs).is_empty());
        assert_eq!(provider_status(&runs[1]), ProviderStatus::ExcludedNotScored);
    }

    #[test]
    fn preflight_failure_with_score_rejected() {
        let mut failed = run("vendor-b");
        failed.preflight.auth_ok = false;
        failed.claimed_ranked = false;
        let runs = vec![run("vendor-a"), failed];
        assert_eq!(
            validate_provider_comparison(&runs),
            vec![VendorRejection::PreflightFailedButScored(
                "vendor-b".to_string()
            )]
        );
    }

    #[test]
    fn preflight_failure_claimed_ranked_rejected() {
        let mut failed = run("vendor-b");
        failed.preflight.deterministic_supported = false;
        failed.score = None;
        failed.scored_samples = 0;
        let runs = vec![run("vendor-a"), failed];
        assert_eq!(
            validate_provider_comparison(&runs),
            vec![VendorRejection::PreflightFailedButRanked(
                "vendor-b".to_string()
            )]
        );
    }

    #[test]
    fn model_mismatch_scored_rejected() {
        let mut swapped = run("vendor-b");
        swapped.model_id = "model-cheaper";
        swapped.claimed_ranked = false;
        let runs = vec![run("vendor-a"), swapped];
        assert_eq!(
            validate_provider_comparison(&runs),
            vec![VendorRejection::ModelMismatchScored(
                "vendor-b".to_string()
            )]
        );
        assert_eq!(provider_status(&runs[1]), ProviderStatus::ExcludedNotScored);
    }

    #[test]
    fn passed_but_missing_score_rejected() {
        let mut missing = run("vendor-b");
        missing.score = None;
        missing.scored_samples = 0;
        missing.claimed_ranked = false;
        let runs = vec![run("vendor-a"), missing];
        assert_eq!(
            validate_provider_comparison(&runs),
            vec![VendorRejection::PassedButMissingScore(
                "vendor-b".to_string()
            )]
        );
    }

    #[test]
    fn score_out_of_range_and_nan_rejected() {
        for bad in [-0.1, 1.1, f64::NAN] {
            let mut row = run("vendor-a");
            row.score = Some(bad);
            assert_eq!(
                validate_provider_comparison(&[row]),
                vec![VendorRejection::ScoreOutOfRange(
                    "vendor-a".to_string()
                )],
                "{bad}"
            );
        }
        for edge in [0.0, 1.0] {
            let mut row = run("vendor-a");
            row.score = Some(edge);
            assert!(validate_provider_comparison(&[row]).is_empty(), "{edge}");
        }
    }

    #[test]
    fn context_window_boundary() {
        let mut exact = run("vendor-a");
        exact.preflight.context_window = exact.preflight.required_context;
        assert!(exact.preflight.passed());
        let mut short = run("vendor-a");
        short.preflight.context_window = short.preflight.required_context - 1;
        assert!(!short.preflight.passed());
        let mut undeclared = run("vendor-a");
        undeclared.preflight.required_context = 0;
        assert!(!undeclared.preflight.passed());
    }

    #[test]
    fn incomparable_versions_rejected() {
        let mut other_bench = run("vendor-b");
        other_bench.benchmark_version = "bench-v4";
        let runs = vec![run("vendor-a"), other_bench];
        assert!(validate_provider_comparison(&runs)
            .contains(&VendorRejection::IncomparableBenchmarkVersion));

        let mut other_prompts = run("vendor-b");
        other_prompts.prompt_digest = "sha256:other";
        let runs = vec![run("vendor-a"), other_prompts];
        assert!(validate_provider_comparison(&runs)
            .contains(&VendorRejection::IncomparablePromptDigest));

        let mut other_rubric = run("vendor-b");
        other_rubric.rubric_version = "";
        let runs = vec![run("vendor-a"), other_rubric];
        assert!(validate_provider_comparison(&runs)
            .contains(&VendorRejection::IncomparableRubricVersion));
    }

    #[test]
    fn duplicate_provider_and_empty_table_rejected() {
        let runs = vec![run("vendor-a"), run("vendor-a")];
        assert_eq!(
            validate_provider_comparison(&runs),
            vec![VendorRejection::DuplicateProvider(
                "vendor-a".to_string()
            )]
        );
        assert_eq!(validate_provider_comparison(&[]), vec![VendorRejection::EmptyComparison]);
    }

    #[test]
    fn all_excluded_and_bad_sample_counts_rejected() {
        let mut failed = run("vendor-a");
        failed.preflight.endpoint_reachable = false;
        failed.score = None;
        failed.scored_samples = 0;
        failed.claimed_ranked = false;
        assert_eq!(
            validate_provider_comparison(&[failed]),
            vec![VendorRejection::NoScoredProvider]
        );

        let mut over = run("vendor-a");
        over.scored_samples = over.total_samples + 1;
        assert_eq!(
            validate_provider_comparison(&[over]),
            vec![VendorRejection::InvalidSampleCounts(
                "vendor-a".to_string()
            )]
        );

        let mut zero = run("vendor-a");
        zero.scored_samples = 0;
        assert_eq!(
            validate_provider_comparison(&[zero]),
            vec![VendorRejection::InvalidSampleCounts(
                "vendor-a".to_string()
            )]
        );
    }
}
