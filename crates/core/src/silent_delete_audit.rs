//! 静默删数据审计（规格 docs/sdd/silent-deletion-audit/spec.md）。
//!
//! 纯校验，无 IO：只消费原始/产物清单（id + 字段哈希）。
//! 原始须声明只读并带来源哈希；处理后逐项核对 ID 集合与
//! 字段差异，未声明的删/增/改一律整步失败并逐条点名，
//! 不等人工抽查才暴露。

use std::collections::{BTreeMap, BTreeSet};

/// 一条记录的清单项：id 加逐字段哈希。
#[derive(Debug, Default, Clone)]
pub struct RecordDigest {
    pub id: String,
    /// (字段名, 字段值哈希)。
    pub fields: Vec<(String, String)>,
}

/// 原始数据清单：处理前登记，声明只读。
#[derive(Debug, Default, Clone)]
pub struct RawManifest {
    pub source_hash: String,
    pub read_only: bool,
    pub records: Vec<RecordDigest>,
}

/// 事先声明的变更：只有声明内差异才放行，且必须带理由。
#[derive(Debug, Default, Clone)]
pub struct DeclaredChanges {
    pub removed_ids: Vec<String>,
    pub added_ids: Vec<String>,
    /// (记录 id, 字段名)。
    pub changed_fields: Vec<(String, String)>,
    pub rationale: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Claim {
    None,
    /// 宣称无数据损失：要求零声明删除与零声明字段变更。
    NoDataLoss,
    /// 宣称仅声明内变更。
    DeclaredOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Passed,
    /// 任一未声明差异或清单非法：整步失败，不给部分通过。
    Failed,
    /// 宣称与裁决不符，拒绝放行。
    Rejected,
}

#[derive(Debug, Clone)]
pub struct AuditInput {
    pub raw: RawManifest,
    /// 处理产物回指的来源哈希，须与原始一致。
    pub processed_source_hash: String,
    pub processed: Vec<RecordDigest>,
    pub declared: DeclaredChanges,
    pub claim: Claim,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditReport {
    pub verdict: Verdict,
    /// 未声明缺失的原始 id，逐条点名。
    pub silently_removed: Vec<String>,
    /// 未声明新增的 id，逐条点名。
    pub silently_added: Vec<String>,
    /// 未声明字段差异，格式 `id.字段`，逐条点名。
    pub silently_changed: Vec<String>,
    pub failure_reasons: Vec<String>,
    pub rejection_reasons: Vec<String>,
}

fn index(
    records: &[RecordDigest],
    label: &str,
    reasons: &mut Vec<String>,
) -> BTreeMap<String, BTreeMap<String, String>> {
    let mut map = BTreeMap::new();
    for record in records {
        let id = record.id.trim();
        if id.is_empty() {
            reasons.push(format!("{label}有记录 id 为空"));
            continue;
        }
        let mut fields = BTreeMap::new();
        for (name, hash) in &record.fields {
            let name = name.trim();
            if name.is_empty() || hash.trim().is_empty() {
                reasons.push(format!("{label}记录 {id} 有字段名或字段哈希为空"));
            } else if fields.insert(name.to_string(), hash.clone()).is_some() {
                reasons.push(format!("{label}记录 {id} 字段重复：{name}"));
            }
        }
        if map.insert(id.to_string(), fields).is_some() {
            reasons.push(format!("{label}记录 id 重复：{id}"));
        }
    }
    map
}

fn declared_set(ids: &[String], label: &str, reasons: &mut Vec<String>) -> BTreeSet<String> {
    let mut set = BTreeSet::new();
    for id in ids {
        let id = id.trim();
        if id.is_empty() {
            reasons.push(format!("声明{label}有空 id"));
        } else if !set.insert(id.to_string()) {
            reasons.push(format!("声明{label}重复：{id}"));
        }
    }
    set
}

/// 静默删数据审计：原始只读清单与产物清单逐项对账。
pub fn audit_silent_deletion(input: &AuditInput) -> AuditReport {
    let mut failure_reasons = Vec::new();
    if !input.raw.read_only {
        failure_reasons.push("原始数据未声明只读".to_string());
    }
    if input.raw.source_hash.trim().is_empty() {
        failure_reasons.push("原始清单缺来源哈希".to_string());
    } else if input.processed_source_hash != input.raw.source_hash {
        failure_reasons.push("产物回指来源哈希与原始不一致".to_string());
    }
    if input.raw.records.is_empty() {
        failure_reasons.push("原始清单为空".to_string());
    }
    let has_declared = !input.declared.removed_ids.is_empty()
        || !input.declared.added_ids.is_empty()
        || !input.declared.changed_fields.is_empty();
    if has_declared && input.declared.rationale.trim().is_empty() {
        failure_reasons.push("声明变更无理由留痕".to_string());
    }

    let raw = index(&input.raw.records, "原始清单", &mut failure_reasons);
    let processed = index(&input.processed, "产物清单", &mut failure_reasons);
    let declared_removed = declared_set(&input.declared.removed_ids, "删除", &mut failure_reasons);
    let declared_added = declared_set(&input.declared.added_ids, "新增", &mut failure_reasons);
    let mut declared_changed = BTreeSet::new();
    for (id, field) in &input.declared.changed_fields {
        let key = (id.trim().to_string(), field.trim().to_string());
        if key.0.is_empty() || key.1.is_empty() {
            failure_reasons.push("声明字段变更有空 id 或空字段名".to_string());
        } else if !declared_changed.insert(key.clone()) {
            failure_reasons.push(format!("声明字段变更重复：{}.{}", key.0, key.1));
        }
    }

    // ID 集合对账：缺失/新增逐条点名，声明须真实发生。
    let mut silently_removed = Vec::new();
    for id in raw.keys() {
        if !processed.contains_key(id) && !declared_removed.contains(id) {
            silently_removed.push(id.clone());
        }
    }
    let mut silently_added = Vec::new();
    for id in processed.keys() {
        if !raw.contains_key(id) && !declared_added.contains(id) {
            silently_added.push(id.clone());
        }
    }
    for id in &declared_removed {
        if !raw.contains_key(id) {
            failure_reasons.push(format!("声明删除指向不存在的原始 id：{id}"));
        } else if processed.contains_key(id) {
            failure_reasons.push(format!("声明删除未发生，产物仍有：{id}"));
        }
    }
    for id in &declared_added {
        if raw.contains_key(id) {
            failure_reasons.push(format!("声明新增的 id 原始已有：{id}"));
        } else if !processed.contains_key(id) {
            failure_reasons.push(format!("声明新增未发生，产物没有：{id}"));
        }
    }

    // 字段差异对账：同 id 逐字段比哈希，删/增/改逐条点名。
    let mut silently_changed = Vec::new();
    let mut actual_changed = BTreeSet::new();
    for (id, raw_fields) in &raw {
        let Some(processed_fields) = processed.get(id) else {
            continue;
        };
        let names: BTreeSet<&String> = raw_fields.keys().chain(processed_fields.keys()).collect();
        for name in names {
            if raw_fields.get(name) != processed_fields.get(name) {
                actual_changed.insert((id.clone(), name.clone()));
                if !declared_changed.contains(&(id.clone(), name.clone())) {
                    silently_changed.push(format!("{id}.{name}"));
                }
            }
        }
    }
    for (id, field) in &declared_changed {
        if !actual_changed.contains(&(id.clone(), field.clone())) {
            failure_reasons.push(format!("声明字段变更未发生：{id}.{field}"));
        }
    }

    if !silently_removed.is_empty() {
        failure_reasons.push(format!(
            "静默删除 {} 条：{}",
            silently_removed.len(),
            silently_removed.join(", ")
        ));
    }
    if !silently_added.is_empty() {
        failure_reasons.push(format!(
            "静默新增 {} 条：{}",
            silently_added.len(),
            silently_added.join(", ")
        ));
    }
    if !silently_changed.is_empty() {
        failure_reasons.push(format!(
            "静默字段变更 {} 处：{}",
            silently_changed.len(),
            silently_changed.join(", ")
        ));
    }

    let base = if failure_reasons.is_empty() {
        Verdict::Passed
    } else {
        Verdict::Failed
    };
    let mut rejection_reasons = Vec::new();
    match input.claim {
        Claim::None => {}
        Claim::NoDataLoss => {
            if base != Verdict::Passed {
                rejection_reasons.push("审计未通过，不得宣称无数据损失".to_string());
            } else if !declared_removed.is_empty() || !declared_changed.is_empty() {
                rejection_reasons.push("有声明删除/字段变更，只能宣称仅声明内变更".to_string());
            }
        }
        Claim::DeclaredOnly => {
            if base != Verdict::Passed {
                rejection_reasons.push("审计未通过，不得宣称仅声明内变更".to_string());
            }
        }
    }
    AuditReport {
        verdict: if rejection_reasons.is_empty() {
            base
        } else {
            Verdict::Rejected
        },
        silently_removed,
        silently_added,
        silently_changed,
        failure_reasons,
        rejection_reasons,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(id: &str, seq_hash: &str) -> RecordDigest {
        RecordDigest {
            id: id.to_string(),
            fields: vec![
                ("sequence".to_string(), seq_hash.to_string()),
                ("label".to_string(), "h-label".to_string()),
            ],
        }
    }

    fn input(processed: Vec<RecordDigest>) -> AuditInput {
        AuditInput {
            raw: RawManifest {
                source_hash: "src-1".to_string(),
                read_only: true,
                records: vec![record("a", "h-a"), record("b", "h-b")],
            },
            processed_source_hash: "src-1".to_string(),
            processed,
            declared: DeclaredChanges::default(),
            claim: Claim::None,
        }
    }

    #[test]
    fn identical_passes() {
        let report = audit_silent_deletion(&input(vec![record("a", "h-a"), record("b", "h-b")]));
        assert_eq!(report.verdict, Verdict::Passed);
    }

    #[test]
    fn silent_removal_fails_and_names_id() {
        let report = audit_silent_deletion(&input(vec![record("a", "h-a")]));
        assert_eq!(report.verdict, Verdict::Failed);
        assert_eq!(report.silently_removed, vec!["b".to_string()]);
    }

    #[test]
    fn silent_addition_fails() {
        let report = audit_silent_deletion(&input(vec![
            record("a", "h-a"),
            record("b", "h-b"),
            record("c", "h-c"),
        ]));
        assert_eq!(report.verdict, Verdict::Failed);
        assert_eq!(report.silently_added, vec!["c".to_string()]);
    }

    #[test]
    fn silent_field_rewrite_fails() {
        let report = audit_silent_deletion(&input(vec![record("a", "h-a"), record("b", "")]));
        assert_eq!(report.verdict, Verdict::Failed);
        assert!(report.silently_changed.contains(&"b.sequence".to_string()));
    }

    #[test]
    fn silent_field_drop_fails() {
        let mut dropped = record("b", "h-b");
        dropped.fields.retain(|(name, _)| name != "sequence");
        let report = audit_silent_deletion(&input(vec![record("a", "h-a"), dropped]));
        assert_eq!(report.verdict, Verdict::Failed);
        assert_eq!(report.silently_changed, vec!["b.sequence".to_string()]);
    }

    #[test]
    fn declared_removal_with_rationale_passes() {
        let mut case = input(vec![record("a", "h-a")]);
        case.declared.removed_ids = vec!["b".to_string()];
        case.declared.rationale = "去重，b 与 a 同源".to_string();
        case.claim = Claim::DeclaredOnly;
        assert_eq!(audit_silent_deletion(&case).verdict, Verdict::Passed);
    }

    #[test]
    fn declared_change_not_happening_fails() {
        let mut case = input(vec![record("a", "h-a"), record("b", "h-b")]);
        case.declared.removed_ids = vec!["b".to_string()];
        case.declared.rationale = "计划删除".to_string();
        assert_eq!(audit_silent_deletion(&case).verdict, Verdict::Failed);
    }

    #[test]
    fn declared_without_rationale_fails() {
        let mut case = input(vec![record("a", "h-a")]);
        case.declared.removed_ids = vec!["b".to_string()];
        assert_eq!(audit_silent_deletion(&case).verdict, Verdict::Failed);
    }

    #[test]
    fn not_read_only_fails() {
        let mut case = input(vec![record("a", "h-a"), record("b", "h-b")]);
        case.raw.read_only = false;
        assert_eq!(audit_silent_deletion(&case).verdict, Verdict::Failed);
    }

    #[test]
    fn source_hash_mismatch_fails() {
        let mut case = input(vec![record("a", "h-a"), record("b", "h-b")]);
        case.processed_source_hash = "src-2".to_string();
        assert_eq!(audit_silent_deletion(&case).verdict, Verdict::Failed);
    }

    #[test]
    fn duplicate_raw_id_fails() {
        let mut case = input(vec![record("a", "h-a"), record("b", "h-b")]);
        case.raw.records.push(record("a", "h-a"));
        assert_eq!(audit_silent_deletion(&case).verdict, Verdict::Failed);
    }

    #[test]
    fn no_data_loss_claim_gated() {
        let mut case = input(vec![record("a", "h-a")]);
        case.declared.removed_ids = vec!["b".to_string()];
        case.declared.rationale = "去重".to_string();
        case.claim = Claim::NoDataLoss;
        assert_eq!(audit_silent_deletion(&case).verdict, Verdict::Rejected);
        let mut failed = input(vec![record("a", "h-a")]);
        failed.claim = Claim::NoDataLoss;
        assert_eq!(audit_silent_deletion(&failed).verdict, Verdict::Rejected);
    }

    #[test]
    fn declared_addition_or_change_without_rationale_fails() {
        let mut added = input(vec![
            record("a", "h-a"),
            record("b", "h-b"),
            record("c", "h-c"),
        ]);
        added.declared.added_ids = vec!["c".to_string()];
        let report = audit_silent_deletion(&added);
        assert_eq!(report.verdict, Verdict::Failed);
        assert!(report.failure_reasons.iter().any(|r| r.contains("无理由")));
        let mut changed = input(vec![record("a", "h-a2"), record("b", "h-b")]);
        changed.declared.changed_fields = vec![("a".to_string(), "sequence".to_string())];
        let report = audit_silent_deletion(&changed);
        assert_eq!(report.verdict, Verdict::Failed);
        assert!(report.failure_reasons.iter().any(|r| r.contains("无理由")));
    }

    #[test]
    fn no_data_loss_claim_rejected_by_declared_change_only() {
        let mut case = input(vec![record("a", "h-a2"), record("b", "h-b")]);
        case.declared.changed_fields = vec![("a".to_string(), "sequence".to_string())];
        case.declared.rationale = "修正序列哈希".to_string();
        case.claim = Claim::NoDataLoss;
        assert_eq!(audit_silent_deletion(&case).verdict, Verdict::Rejected);
    }

    #[test]
    fn empty_field_name_or_hash_fails() {
        let mut no_name = record("a", "h-a");
        no_name.fields[0].0 = " ".to_string();
        let report = audit_silent_deletion(&input(vec![no_name, record("b", "h-b")]));
        assert_eq!(report.verdict, Verdict::Failed);
        assert!(report.failure_reasons.iter().any(|r| r.contains("为空")));
        let mut no_hash = record("a", "h-a");
        no_hash.fields[0].1 = " ".to_string();
        let report = audit_silent_deletion(&input(vec![no_hash, record("b", "h-b")]));
        assert_eq!(report.verdict, Verdict::Failed);
        assert!(report.failure_reasons.iter().any(|r| r.contains("为空")));
    }

    #[test]
    fn declared_changes_must_point_at_real_records() {
        let mut removed = input(vec![record("a", "h-a"), record("b", "h-b")]);
        removed.declared.removed_ids = vec!["z".to_string()];
        removed.declared.rationale = "清理".to_string();
        let report = audit_silent_deletion(&removed);
        assert_eq!(report.verdict, Verdict::Failed);
        assert!(report.failure_reasons.iter().any(|r| r.contains("不存在")));
        let mut added = input(vec![record("a", "h-a"), record("b", "h-b")]);
        added.declared.added_ids = vec!["c".to_string()];
        added.declared.rationale = "补录".to_string();
        let report = audit_silent_deletion(&added);
        assert_eq!(report.verdict, Verdict::Failed);
        assert!(report.failure_reasons.iter().any(|r| r.contains("未发生")));
        let mut changed = input(vec![record("a", "h-a"), record("b", "h-b")]);
        changed.declared.changed_fields = vec![("a".to_string(), "sequence".to_string())];
        changed.declared.rationale = "修正".to_string();
        let report = audit_silent_deletion(&changed);
        assert_eq!(report.verdict, Verdict::Failed);
        assert!(report.failure_reasons.iter().any(|r| r.contains("未发生")));
    }

    #[test]
    fn declared_change_with_empty_id_or_field_fails() {
        for key in [("", "sequence"), ("a", "")] {
            let mut case = input(vec![record("a", "h-a"), record("b", "h-b")]);
            case.declared.changed_fields = vec![(key.0.to_string(), key.1.to_string())];
            case.declared.rationale = "修正".to_string();
            let report = audit_silent_deletion(&case);
            assert_eq!(report.verdict, Verdict::Failed, "key={key:?}");
            assert!(
                report.failure_reasons.iter().any(|r| r.contains("有空")),
                "key={key:?}"
            );
        }
    }

    #[test]
    fn duplicate_declared_change_fails() {
        let mut case = input(vec![record("a", "h-a2"), record("b", "h-b")]);
        case.declared.changed_fields = vec![
            ("a".to_string(), "sequence".to_string()),
            ("a".to_string(), "sequence".to_string()),
        ];
        case.declared.rationale = "修正".to_string();
        let report = audit_silent_deletion(&case);
        assert_eq!(report.verdict, Verdict::Failed);
        assert!(report.failure_reasons.iter().any(|r| r.contains("重复")));
    }

    #[test]
    fn declared_addition_and_change_with_rationale_pass() {
        let mut case = input(vec![
            record("a", "h-a2"),
            record("b", "h-b"),
            record("c", "h-c"),
        ]);
        case.declared.added_ids = vec!["c".to_string()];
        case.declared.changed_fields = vec![("a".to_string(), "sequence".to_string())];
        case.declared.rationale = "补录 c 并修正 a".to_string();
        case.claim = Claim::DeclaredOnly;
        assert_eq!(audit_silent_deletion(&case).verdict, Verdict::Passed);
    }
}
