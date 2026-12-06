//! 准入模式（应用层，**不是尺子的结论**）。
//!
//! 尺子只出事实；准入是「别人拿事实按自己的阈值加的判断」。
//! 规格第 4 节锁死五件事：
//! 1. 阈值由**调用方传入**（内置一套默认阈值仅供演示，标明「演示阈值」）；
//! 2. 默认**关闭**，默认输出仍是纯事实清单；
//! 3. 输出叫「按指定阈值的准入提示」，明确标「非尺子结论、不构成合规或权属认定」；
//! 4. 只对**单份数据**给过/不过，不排名、不打分、不做跨数据比较；
//! 5. 模式开关 + 所用阈值 + 规则指纹一起进封条，复核时能看出「当时按哪套阈值判的」。
//!
//! ## 为什么不进证明域
//!
//! 证明证的是尺子（`fires_core` 怎么判事实）；准入是应用层的判断，
//! 本来就不该混进尺子的证明。阈值可变是特性，但要显式化、可复算——
//! 所以它进封条、不进证明。

use crate::checks::{self, RuleSet};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

/// 演示阈值：调用方没给时用这档，报告里必须标明「演示阈值」。
/// 含义：某项命中数 **≥ 阈值** → 该份数据在这项上「不过」。
pub fn demo_thresholds(ruleset: RuleSet) -> BTreeMap<String, usize> {
    checks::ALL
        .iter()
        .filter(|c| ruleset.contains(c))
        .map(|c| (c.id.to_string(), 1))
        .collect()
}

/// 规则集指纹：对所用规则的判定内容算 SHA-256。
///
/// 取每条规则的 `id / weight / note / kind / rule`——改阈值、改权重、
/// 改判定分支都会变。用 `kind`/`rule` 的调试名（稳定判别式），
/// 不依赖 `Debug` 的具体排版。顺序按 `ALL` 固定，确定性。
pub fn ruleset_fingerprint(ruleset: RuleSet) -> String {
    let mut h = Sha256::new();
    for c in checks::ALL.iter().filter(|c| ruleset.contains(c)) {
        h.update(c.id.as_bytes());
        h.update(b"\x1f");
        h.update(c.weight.to_string().as_bytes());
        h.update(b"\x1f");
        h.update(c.note.as_bytes());
        h.update(b"\x1f");
        h.update(format!("{:?}", c.kind).as_bytes());
        h.update(b"\x1f");
        h.update(c.rule.as_str().as_bytes());
        h.update(b"\x1e");
    }
    crate::evidence::hex(&h.finalize())
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdmissionConfig {
    /// 是否开启。默认 false——尺子默认只出事实。
    pub enabled: bool,
    /// 阈值是否来自调用方。false 时用演示阈值，报告必须标明「演示阈值」。
    pub thresholds_from_caller: bool,
    /// 每项：命中数 ≥ 阈值 → 该项不过。调用方可只给部分项，其余用演示阈值补齐。
    pub thresholds: BTreeMap<String, usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Verdict {
    /// 命中数 < 阈值。
    Pass,
    /// 命中数 ≥ 阈值。
    Block,
}

impl Verdict {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pass => "达到该阈值",
            Self::Block => "未达到该阈值",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdmissionItem {
    pub id: String,
    /// 本份数据的命中数（事实，来自尺子）。
    pub hits: usize,
    /// 调用方定的阈值。
    pub threshold: usize,
    pub verdict: Verdict,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdmissionResult {
    /// 固定标题，明确不是尺子结论。
    pub title: String,
    pub disclaimer: String,
    /// 阈值来源标记：caller / demo。
    pub threshold_source: String,
    /// 当时用的规则集指纹（进封条，可复核）。
    pub ruleset_fingerprint: String,
    pub items: Vec<AdmissionItem>,
    /// 供人一眼看：几项不过。不是分数、不是等级。
    pub blocked_count: usize,
}

/// 对**单份数据**的命中数做准入判断。
///
/// `hits` 是该数据集各项的命中数（0/1，单份数据）；来自 `fires_core` 的事实，
/// 本函数只做「命中数 ≥ 阈值」的显式比较，不重新判事实。
pub fn evaluate(
    cfg: &AdmissionConfig,
    ruleset: RuleSet,
    hits: &BTreeMap<String, usize>,
) -> Result<Option<AdmissionResult>> {
    if !cfg.enabled {
        return Ok(None);
    }
    let demo = demo_thresholds(ruleset);
    let source = if cfg.thresholds_from_caller {
        "caller"
    } else {
        "demo"
    };
    let mut items = Vec::new();
    let mut blocked = 0usize;
    for (id, dflt) in &demo {
        let threshold = cfg.thresholds.get(id).copied().unwrap_or(*dflt);
        let n = hits.get(id).copied().unwrap_or(0);
        let verdict = if n >= threshold {
            blocked += 1;
            Verdict::Block
        } else {
            Verdict::Pass
        };
        items.push(AdmissionItem {
            id: id.clone(),
            hits: n,
            threshold,
            verdict,
        });
    }
    Ok(Some(AdmissionResult {
        title: "按指定阈值的准入提示".into(),
        disclaimer: DISCLAIMER.into(),
        threshold_source: source.into(),
        ruleset_fingerprint: ruleset_fingerprint(ruleset),
        items,
        blocked_count: blocked,
    }))
}

const DISCLAIMER: &str =
    "非尺子结论，不构成合规或权属认定；仅按调用方指定阈值对单份数据逐项提示，不打分、不排名。";

/// 确定性 JSON（可进封条）。
pub fn to_json(r: &AdmissionResult) -> Result<Vec<u8>> {
    Ok(serde_json::to_vec_pretty(r)?)
}

/// 解析调用方阈值：`id=N[,id=N...]`。只接受已知检查项 id，避免拼错名静默失效。
pub fn parse_thresholds(s: &str, ruleset: RuleSet) -> Result<BTreeMap<String, usize>> {
    let known: std::collections::BTreeSet<&str> = checks::ALL
        .iter()
        .filter(|c| ruleset.contains(c))
        .map(|c| c.id)
        .collect();
    let mut out = BTreeMap::new();
    for pair in s.split(',') {
        let pair = pair.trim();
        if pair.is_empty() {
            continue;
        }
        let (id, n) = pair
            .split_once('=')
            .ok_or_else(|| Error::Other(format!("阈值格式错：'{pair}'，应为 id=N")))?;
        if !known.contains(id) {
            return Err(Error::Other(format!(
                "未知检查项 '{id}'，可选：{}",
                known.into_iter().collect::<Vec<_>>().join(" / ")
            )));
        }
        let n: usize = n
            .trim()
            .parse()
            .map_err(|_| Error::Other(format!("阈值必须是非负整数：'{n}'")))?;
        out.insert(id.to_string(), n);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_by_default_emits_nothing() {
        let cfg = AdmissionConfig::default();
        let hits = BTreeMap::new();
        assert!(evaluate(&cfg, RuleSet::Default, &hits).unwrap().is_none());
    }

    #[test]
    fn marks_demo_threshold_when_caller_did_not_supply() {
        let cfg = AdmissionConfig {
            enabled: true,
            ..Default::default()
        };
        let r = evaluate(&cfg, RuleSet::Default, &BTreeMap::new())
            .unwrap()
            .unwrap();
        assert_eq!(r.threshold_source, "demo");
        assert!(r.title.contains("按指定阈值"));
        assert!(r.disclaimer.contains("非尺子结论"));
        assert_eq!(r.ruleset_fingerprint.len(), 64, "SHA-256 十六进制 64 位");
        // 演示阈值必须真的铺满规则集。只断言「来源 = demo」的话，
        // `demo_thresholds` 被改成返回空表也照过——那是这个功能最安静的失效方式：
        // 报告每一行都合规，只因为根本没有行。
        assert!(!r.items.is_empty(), "演示阈值不能是空表：空表 = 谁都不拦");
        assert!(
            r.items.iter().all(|i| i.threshold == 1),
            "演示档固定阈值 1，改了就与报告里的「演示阈值」说明不符"
        );
    }

    #[test]
    fn hits_at_or_above_threshold_block() {
        let cfg = AdmissionConfig {
            enabled: true,
            thresholds_from_caller: true,
            ..Default::default()
        };
        let mut hits = BTreeMap::new();
        hits.insert("all-empty-column".to_string(), 1);
        let r = evaluate(&cfg, RuleSet::Default, &hits).unwrap().unwrap();
        assert_eq!(r.threshold_source, "caller");
        let item = r.items.iter().find(|i| i.id == "all-empty-column").unwrap();
        assert_eq!(item.hits, 1);
        assert_eq!(item.threshold, 1);
        assert_eq!(item.verdict, Verdict::Block, "命中数 ≥ 阈值 → 不过");
        assert!(r.blocked_count >= 1);
    }

    #[test]
    fn caller_threshold_is_used() {
        let cfg = AdmissionConfig {
            enabled: true,
            thresholds_from_caller: true,
            thresholds: BTreeMap::from([("all-empty-column".to_string(), 2)]),
        };
        let mut hits = BTreeMap::new();
        hits.insert("all-empty-column".to_string(), 1);
        let r = evaluate(&cfg, RuleSet::Default, &hits).unwrap().unwrap();
        let item = r.items.iter().find(|i| i.id == "all-empty-column").unwrap();
        assert_eq!(item.threshold, 2);
        assert_eq!(item.verdict, Verdict::Pass, "1 < 2 → 达到该阈值");
    }

    #[test]
    fn fingerprint_changes_with_ruleset() {
        let a = ruleset_fingerprint(RuleSet::Default);
        let b = ruleset_fingerprint(RuleSet::HardFacts);
        assert_ne!(a, b, "不同规则集必须不同指纹");
        assert_eq!(a, ruleset_fingerprint(RuleSet::Default), "确定性");
    }

    #[test]
    fn parse_rejects_unknown_and_bad_threshold() {
        assert!(parse_thresholds("not-an-id=1", RuleSet::Default).is_err());
        assert!(parse_thresholds("all-empty-column=x", RuleSet::Default).is_err());
        let ok = parse_thresholds("all-empty-column=2", RuleSet::Default).unwrap();
        assert_eq!(ok.get("all-empty-column"), Some(&2));
    }

    #[test]
    fn output_is_deterministic_for_sealing() {
        let cfg = AdmissionConfig {
            enabled: true,
            ..Default::default()
        };
        let hits = BTreeMap::new();
        let a = to_json(&evaluate(&cfg, RuleSet::Default, &hits).unwrap().unwrap()).unwrap();
        let b = to_json(&evaluate(&cfg, RuleSet::Default, &hits).unwrap().unwrap()).unwrap();
        assert_eq!(a, b);
    }
}

#[cfg(test)]
mod wording_tests {
    use super::*;

    #[test]
    fn verdict_wording_is_exact_and_not_empty() {
        assert_eq!(Verdict::Pass.as_str(), "达到该阈值");
        assert_eq!(Verdict::Block.as_str(), "未达到该阈值");
    }

    #[test]
    fn json_output_is_the_real_result_not_a_placeholder() {
        let cfg = AdmissionConfig {
            enabled: true,
            thresholds_from_caller: true,
            ..Default::default()
        };
        let mut hits = BTreeMap::new();
        hits.insert("all-empty-column".to_string(), 1);
        let r = evaluate(&cfg, RuleSet::Default, &hits).unwrap().unwrap();
        let v: serde_json::Value = serde_json::from_slice(&to_json(&r).unwrap()).unwrap();
        assert_eq!(v["title"], "按指定阈值的准入提示");
        assert!(v["disclaimer"].as_str().unwrap().contains("非尺子结论"));
        assert_eq!(v["thresholdSource"], "caller");
        assert_eq!(
            v["blockedCount"].as_u64().unwrap() as usize,
            r.blocked_count,
            "汇总数必须和逐项结果一致"
        );
    }
}
