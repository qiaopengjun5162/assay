//! `FiresSpec.lean` 的规格与 `checks::fires_core` 的逐组合对账。
//!
//! 为什么不是普通单测：两侧必须**独立**。测试里如果再写一遍判定，比的就成了
//! 「第二份实现」对「第一份实现」——两份可以一起错，而且错得一样整齐。
//! 这里只做一件事：读 Lean 求值出来的对照表，把每一行交给 Rust 实现重算，
//! 不一致就打印反例。规格错、实现错、两边都错（但错得不一样），都会在这里现形。
//!
//! 由 `scripts/check-rule-parity.py` 驱动（先 `lake build`，再生成表，再跑本测试），
//! 所以默认 `#[ignore]`：没有表时跑它只会得到一条环境错误，那不是「通过」，
//! 也不该混进 `just test` 的绿。

use assay_core::checks::{fires_core, Kind, PureFacts};
use assay_core::scoring::SchemaKind;
use std::collections::{BTreeMap, BTreeSet};

const TABLE_ENV: &str = "ASSAY_RULE_PARITY_TABLE";

/// 域大小：5 类 schema × 2^7 个 Bool / 边界取值 = 640 组输入；× 10 条规则 = 6,400 行。
/// 域本身写在 `lean/FiresSpec.lean` 头部——两侧都改才算改域，只改一边这里会红。
const EXPECTED_INPUTS: usize = 640;
const EXPECTED_ROWS: usize = 6_400;
const EXPECTED_KINDS: usize = 10;

type InputKey = (String, usize, bool, usize, bool, usize, bool, bool);

fn parse_bool(s: &str) -> Option<bool> {
    match s {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

fn parse_schema(s: &str) -> Option<SchemaKind> {
    match s {
        "consistent" => Some(SchemaKind::Consistent),
        "column-count" => Some(SchemaKind::ColumnCount),
        "field-set" => Some(SchemaKind::FieldSet),
        "naming-only" => Some(SchemaKind::NamingOnly),
        "no-sample" => Some(SchemaKind::NoSample),
        _ => None,
    }
}

/// 与 `kindName` 同形的稳定标识，用作对照表的键。
fn kind_key(kind: Kind) -> &'static str {
    match kind {
        Kind::SchemaCount => "schema-count",
        Kind::SchemaFieldSet => "schema-field-set",
        Kind::SchemaNamingOnly => "schema-naming-only",
        Kind::AllEmptyColumn => "all-empty-column",
        Kind::EmptyRateHigh => "empty-rate-high",
        Kind::StoppedUpdate => "stopped-update",
        Kind::OverdueClaim => "overdue-claim",
        Kind::DescTooShort => "desc-too-short",
        Kind::NoPreview => "no-preview",
        Kind::PreviewHeaderOnly => "preview-header-only",
    }
}

fn parse_kind(s: &str) -> Option<Kind> {
    match s {
        "schema-count" => Some(Kind::SchemaCount),
        "schema-field-set" => Some(Kind::SchemaFieldSet),
        "schema-naming-only" => Some(Kind::SchemaNamingOnly),
        "all-empty-column" => Some(Kind::AllEmptyColumn),
        "empty-rate-high" => Some(Kind::EmptyRateHigh),
        "stopped-update" => Some(Kind::StoppedUpdate),
        "overdue-claim" => Some(Kind::OverdueClaim),
        "desc-too-short" => Some(Kind::DescTooShort),
        "no-preview" => Some(Kind::NoPreview),
        "preview-header-only" => Some(Kind::PreviewHeaderOnly),
        _ => None,
    }
}

/// 解析一行，返回（输入、规则、规格结论、原始行号）。
fn parse_row(line: &str, lineno: usize) -> (InputKey, Kind, bool) {
    let f: Vec<&str> = line.split(',').collect();
    assert_eq!(f.len(), 10, "第 {lineno} 行列数不是 10：{line}");

    let num = |i: usize| -> usize {
        f[i].parse()
            .unwrap_or_else(|_| panic!("第 {lineno} 行第 {i} 列不是整数：{line}"))
    };
    let boolean = |i: usize| -> bool {
        parse_bool(f[i]).unwrap_or_else(|| panic!("第 {lineno} 行第 {i} 列不是 true/false：{line}"))
    };

    let key: InputKey = (
        f[0].to_string(),
        num(1),
        boolean(2),
        num(3),
        boolean(4),
        num(5),
        boolean(6),
        boolean(7),
    );
    let kind = parse_kind(f[8]).unwrap_or_else(|| panic!("第 {lineno} 行规则名不认识：{}", f[8]));
    let verdict_parts: Vec<&str> = f[9].split_whitespace().collect();
    assert_eq!(
        verdict_parts.len(),
        1,
        "第 {lineno} 行的结论列不干净（多了字符？）：{}",
        f[9]
    );
    let verdict = parse_bool(verdict_parts[0])
        .unwrap_or_else(|| panic!("第 {lineno} 行结论不是 true/false：{}", f[9]));
    (key, kind, verdict)
}

#[test]
#[ignore = "由 scripts/check-rule-parity.py 驱动：需要 Lean 先生成对照表"]
fn lean_spec_matches_every_rust_verdict() {
    let path = std::env::var(TABLE_ENV).unwrap_or_else(|_| {
        panic!("没有设置 {TABLE_ENV}：这张表必须由 Lean 现算，不能入库也不能手写")
    });
    let text =
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("读不到对照表 {path}：{e}"));

    let mut rows = 0usize;
    let mut seen: BTreeMap<&'static str, BTreeSet<InputKey>> = BTreeMap::new();
    let mut verdicts: BTreeMap<&'static str, BTreeSet<bool>> = BTreeMap::new();
    let mut mismatches: Vec<String> = Vec::new();

    for (idx, raw) in text.lines().enumerate() {
        let lineno = idx + 1;
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("schema,") {
            continue;
        }
        let (key, kind, spec_verdict) = parse_row(line, lineno);

        let schema = parse_schema(&key.0)
            .unwrap_or_else(|| panic!("第 {lineno} 行 schema 名不认识：{}", key.0));
        let facts = PureFacts {
            schema_kind: schema,
            all_empty_cols: key.1,
            empty_rate_high: key.2,
            desc_len: key.3,
            has_preview: key.4,
            sample_rows: key.5,
            stopped: key.6,
            overdue: key.7,
        };
        let impl_verdict = fires_core(kind, &facts);

        if impl_verdict != spec_verdict {
            mismatches.push(format!(
                "第 {lineno} 行 规则={:?} schema={} allEmpty={} emptyRate={} descLen={} hasPreview={} sampleRows={} stopped={} overdue={} → 规格={} 实现={}",
                kind, key.0, key.1, key.2, key.3, key.4, key.5, key.6, key.7, spec_verdict, impl_verdict
            ));
        }

        rows += 1;
        let kind_key = kind_key(kind);
        seen.entry(kind_key).or_default().insert(key);
        verdicts.entry(kind_key).or_default().insert(spec_verdict);
    }

    let mut problems: Vec<String> = Vec::new();
    if rows != EXPECTED_ROWS {
        problems.push(format!(
            "对照表 {rows} 行，期望 {EXPECTED_ROWS}——域变了（两侧要一起改），或者 Lean 生成器少打了一段"
        ));
    }
    if seen.len() != EXPECTED_KINDS {
        let missing: Vec<&str> = [
            Kind::SchemaCount,
            Kind::SchemaFieldSet,
            Kind::SchemaNamingOnly,
            Kind::AllEmptyColumn,
            Kind::EmptyRateHigh,
            Kind::StoppedUpdate,
            Kind::OverdueClaim,
            Kind::DescTooShort,
            Kind::NoPreview,
            Kind::PreviewHeaderOnly,
        ]
        .iter()
        .map(|k| kind_key(*k))
        .filter(|k| !seen.contains_key(k))
        .collect();
        problems.push(format!(
            "对照表只覆盖 {} 条规则，期望 {EXPECTED_KINDS} 条；缺：{missing:?}",
            seen.len()
        ));
    }
    for (kind, inputs) in &seen {
        if inputs.len() != EXPECTED_INPUTS {
            problems.push(format!(
                "规则 {kind} 只覆盖 {} 组输入，期望 {EXPECTED_INPUTS}（重复行或漏行）",
                inputs.len()
            ));
        }
        if verdicts.get(kind).is_none_or(|v| v.len() != 2) {
            problems.push(format!(
                "规则 {kind} 在整张表里只有一种结论——规格退化成常量，对账就成了摆设"
            ));
        }
    }

    if !mismatches.is_empty() {
        let shown = mismatches.iter().take(10).cloned().collect::<Vec<_>>();
        problems.push(format!(
            "{} 条规格与实现不一致（下面最多 10 条）：\n{}",
            mismatches.len(),
            shown.join("\n")
        ));
    }

    assert!(
        problems.is_empty(),
        "规格 ↔ 实现穷举对账失败：\n{}",
        problems.join("\n")
    );
    println!(
        "对照 {rows} 条结论：规格与实现逐条一致（{} 条规则 × {EXPECTED_INPUTS} 组输入）",
        EXPECTED_KINDS
    );
}
