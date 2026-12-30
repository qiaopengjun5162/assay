//! 指针式基准发布校验（规格 docs/sdd/pointer-bench/spec.md）。
//!
//! 纯校验，无 IO：发布只发指针不发第三方源码/diff/PR 描述，
//! 每行钉 headSha 与 diff、许可证文件的 SHA-256；本地 hydrate
//! 后逐项复核，对不上排除评级并逐条点名。

use std::collections::{BTreeMap, BTreeSet};

/// 一行指针：只许指针与哈希，不许内嵌正文。
#[derive(Debug, Default, Clone)]
pub struct PointerRow {
    pub id: String,
    pub repo: String,
    pub head_sha: String,
    pub diff_sha256: String,
    pub license_path: String,
    pub license_sha256: String,
    pub license_id: String,
    /// 内嵌第三方源码/diff/PR 描述正文，非空恒拒绝。
    pub embedded_content: String,
}

/// 本地 hydrate 取回记录：与指针逐项复核。
#[derive(Debug, Default, Clone)]
pub struct HydratedRow {
    pub id: String,
    pub head_sha: String,
    pub diff_sha256: String,
    pub license_sha256: String,
    pub license_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Claim {
    None,
    /// 宣称可复现且可进评级：须全部行复核通过。
    Reproducible,
    /// 宣称可再分发：须显式声明。
    Redistributable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Passed,
    Failed,
    Rejected,
}

#[derive(Debug, Clone)]
pub struct PointerInput {
    pub rows: Vec<PointerRow>,
    pub hydrated: Vec<HydratedRow>,
    pub redistribution_declared: bool,
    pub claim: Claim,
    pub bypass_requested: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PointerReport {
    pub verdict: Verdict,
    /// 复核对不上或缺记录、被排除评级的行 id。
    pub excluded_ids: Vec<String>,
    pub failure_reasons: Vec<String>,
    pub rejection_reasons: Vec<String>,
}

fn is_hex(s: &str, len: usize) -> bool {
    s.len() == len && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// 指针式基准校验：指针完整性 + hydrate 逐项复核。
pub fn validate_pointer_bench(input: &PointerInput) -> PointerReport {
    let mut failure_reasons = Vec::new();
    let mut excluded = BTreeSet::new();
    if input.rows.is_empty() {
        failure_reasons.push("指针行集为空".to_string());
    }
    let mut rows: BTreeMap<String, &PointerRow> = BTreeMap::new();
    for row in &input.rows {
        let id = row.id.trim();
        if id.is_empty() {
            failure_reasons.push("指针行 id 为空".to_string());
            continue;
        }
        if rows.insert(id.to_string(), row).is_some() {
            failure_reasons.push(format!("指针行 id 重复：{id}"));
        }
        if row.repo.trim().is_empty() {
            failure_reasons.push(format!("{id} 缺仓库指针"));
            excluded.insert(id.to_string());
        }
        if !is_hex(row.head_sha.trim(), 40) {
            failure_reasons.push(format!("{id} headSha 不是 40 位十六进制"));
            excluded.insert(id.to_string());
        }
        if !is_hex(row.diff_sha256.trim(), 64) {
            failure_reasons.push(format!("{id} diff SHA-256 格式错"));
            excluded.insert(id.to_string());
        }
        if row.license_path.trim().is_empty() || !is_hex(row.license_sha256.trim(), 64) {
            failure_reasons.push(format!("{id} 许可证文件指针或 SHA-256 缺失/格式错"));
            excluded.insert(id.to_string());
        }
        if row.license_id.trim().is_empty() {
            failure_reasons.push(format!("{id} 许可证标识为空"));
            excluded.insert(id.to_string());
        }
        if !row.embedded_content.trim().is_empty() {
            failure_reasons.push(format!("{id} 内嵌第三方正文，只许发指针"));
            excluded.insert(id.to_string());
        }
    }

    let mut hydrated: BTreeMap<String, &HydratedRow> = BTreeMap::new();
    for item in &input.hydrated {
        let id = item.id.trim();
        if id.is_empty() {
            failure_reasons.push("hydrate 记录 id 为空".to_string());
        } else if !rows.contains_key(id) {
            failure_reasons.push(format!("hydrate 记录指向未知行：{id}"));
        } else if hydrated.insert(id.to_string(), item).is_some() {
            failure_reasons.push(format!("hydrate 记录重复：{id}"));
        }
    }

    for (id, row) in &rows {
        let Some(got) = hydrated.get(id) else {
            failure_reasons.push(format!("{id} 缺 hydrate 复核记录，排除评级"));
            excluded.insert(id.clone());
            continue;
        };
        let checks = [
            ("headSha", row.head_sha.trim(), got.head_sha.trim()),
            (
                "diff SHA-256",
                row.diff_sha256.trim(),
                got.diff_sha256.trim(),
            ),
            (
                "许可证 SHA-256",
                row.license_sha256.trim(),
                got.license_sha256.trim(),
            ),
            ("许可证标识", row.license_id.trim(), got.license_id.trim()),
        ];
        for (label, want, actual) in checks {
            if want != actual {
                failure_reasons.push(format!("{id} {label} hydrate 复核对不上，排除评级"));
                excluded.insert(id.clone());
            }
        }
    }

    let base = if failure_reasons.is_empty() {
        Verdict::Passed
    } else {
        Verdict::Failed
    };
    let mut rejection_reasons = Vec::new();
    if input.bypass_requested {
        rejection_reasons.push("绕过指针复核恒拒绝".to_string());
    }
    match input.claim {
        Claim::None => {}
        Claim::Reproducible => {
            if base != Verdict::Passed || !excluded.is_empty() {
                rejection_reasons.push("有行未复核通过，不得宣称可复现/可进评级".to_string());
            }
        }
        Claim::Redistributable => {
            if !input.redistribution_declared {
                rejection_reasons.push("未声明可再分发，不得宣称可再分发".to_string());
            }
        }
    }
    PointerReport {
        verdict: if rejection_reasons.is_empty() {
            base
        } else {
            Verdict::Rejected
        },
        excluded_ids: excluded.into_iter().collect(),
        failure_reasons,
        rejection_reasons,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sha(c: char, len: usize) -> String {
        std::iter::repeat_n(c, len).collect()
    }

    fn row(id: &str) -> PointerRow {
        PointerRow {
            id: id.to_string(),
            repo: "owner/repo".to_string(),
            head_sha: sha('a', 40),
            diff_sha256: sha('b', 64),
            license_path: "LICENSE".to_string(),
            license_sha256: sha('c', 64),
            license_id: "MIT".to_string(),
            embedded_content: String::new(),
        }
    }

    fn hydrated(id: &str) -> HydratedRow {
        HydratedRow {
            id: id.to_string(),
            head_sha: sha('a', 40),
            diff_sha256: sha('b', 64),
            license_sha256: sha('c', 64),
            license_id: "MIT".to_string(),
        }
    }

    fn input() -> PointerInput {
        PointerInput {
            rows: vec![row("r1"), row("r2")],
            hydrated: vec![hydrated("r1"), hydrated("r2")],
            redistribution_declared: false,
            claim: Claim::Reproducible,
            bypass_requested: false,
        }
    }

    #[test]
    fn all_verified_passes() {
        assert_eq!(validate_pointer_bench(&input()).verdict, Verdict::Passed);
    }

    #[test]
    fn embedded_content_rejected() {
        let mut case = input();
        case.rows[0].embedded_content = "diff --git a/x b/x".to_string();
        let report = validate_pointer_bench(&case);
        assert_eq!(report.verdict, Verdict::Rejected);
        assert_eq!(report.excluded_ids, vec!["r1".to_string()]);
    }

    #[test]
    fn diff_hash_mismatch_excludes_row() {
        let mut case = input();
        case.hydrated[1].diff_sha256 = sha('d', 64);
        let report = validate_pointer_bench(&case);
        assert_eq!(report.excluded_ids, vec!["r2".to_string()]);
        assert_ne!(report.verdict, Verdict::Passed);
    }

    #[test]
    fn license_hash_mismatch_excludes_row() {
        let mut case = input();
        case.hydrated[0].license_sha256 = sha('e', 64);
        assert_eq!(
            validate_pointer_bench(&case).excluded_ids,
            vec!["r1".to_string()]
        );
    }

    #[test]
    fn head_sha_mismatch_excludes_row() {
        let mut case = input();
        case.hydrated[0].head_sha = sha('f', 40);
        assert_eq!(
            validate_pointer_bench(&case).excluded_ids,
            vec!["r1".to_string()]
        );
    }

    #[test]
    fn missing_hydrate_excludes_row() {
        let mut case = input();
        case.hydrated.retain(|item| item.id != "r2");
        assert_eq!(
            validate_pointer_bench(&case).excluded_ids,
            vec!["r2".to_string()]
        );
    }

    #[test]
    fn bad_pin_format_fails() {
        let mut case = input();
        case.rows[0].head_sha = "abc".to_string();
        case.hydrated[0].head_sha = "abc".to_string();
        assert_ne!(validate_pointer_bench(&case).verdict, Verdict::Passed);
    }

    #[test]
    fn duplicate_and_unknown_fail() {
        let mut case = input();
        case.rows.push(row("r1"));
        case.hydrated.push(hydrated("ghost"));
        assert_ne!(validate_pointer_bench(&case).verdict, Verdict::Passed);
    }

    #[test]
    fn redistribution_claim_gated() {
        let mut case = input();
        case.claim = Claim::Redistributable;
        assert_eq!(validate_pointer_bench(&case).verdict, Verdict::Rejected);
        case.redistribution_declared = true;
        assert_eq!(validate_pointer_bench(&case).verdict, Verdict::Passed);
    }

    #[test]
    fn bypass_always_rejected() {
        let mut case = input();
        case.bypass_requested = true;
        assert_eq!(validate_pointer_bench(&case).verdict, Verdict::Rejected);
    }
}
