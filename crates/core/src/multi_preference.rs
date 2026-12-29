//! 多偏好对齐闸门：分维建对、分开学再组合、全维汇报，单维涨不许藏其他维跌。
//!
//! 规格见 `docs/sdd/multi-preference-gate/spec.md`（LeVo 吸收，公众号
//! THUHCSI NeurIPS 2025 介绍；只借方法形状，效果数字为作者报告未复现不引用）。
//! 纯校验：不训练、不算偏好，只查声明之间的一致性与宣称是否越界。

use std::collections::BTreeSet;

/// 一个偏好维度的声明（如歌词对齐 / 提示一致 / 音乐性）。
#[derive(Debug, Clone, PartialEq)]
pub struct PreferenceDimension {
    pub name: String,
    /// 该维偏好对数量。
    pub pair_count: u64,
    /// 建对最小差距门槛（bps）：差距不明确的样本不组成优劣对。
    pub min_gap_bps: u32,
    /// 组合权重（bps），全部维度之和须为 10000。
    pub weight_bps: u32,
    /// 是否用奖励模型放大该维偏好对。
    pub reward_model_scaled: bool,
    /// 人工排序锚点对数（奖励模型放大前必须先有）。
    pub human_anchor_pairs: u64,
    /// 人工锚点一致性是否已核查声明。
    pub human_anchor_consistency_checked: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CombineMethod {
    /// 分别训练各维偏好再插值组合（默认推荐）。
    SeparateThenInterpolate,
    /// 三类偏好数据直接混合训练（须与分开组合做过对照）。
    MixedTraining,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Claim {
    NoClaim,
    Improvement,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MultiPreferenceInput {
    pub dimensions: Vec<PreferenceDimension>,
    pub combine_method: CombineMethod,
    /// 混合训练时是否已与分开组合做过对照。
    pub compared_against_separate: bool,
    /// 是否声明了无对齐基线（w/o alignment）对照。
    pub ablation_baseline_reported: bool,
    /// 宣称改善时实际汇报的维度名集合。
    pub reported_dimensions: Vec<String>,
    pub claim: Claim,
    pub skip_gate: bool,
}

/// 校验多偏好对齐声明。拒绝时逐条点名，空错误集才通过。
pub fn multi_preference_gate(input: &MultiPreferenceInput) -> Result<(), Vec<String>> {
    let mut errors: Vec<String> = Vec::new();

    if input.skip_gate {
        errors.push("skip_gate 为真：绕过闸门恒拒绝".to_string());
    }
    if input.dimensions.len() < 2 {
        errors.push(format!(
            "偏好维度只有 {} 个：多偏好至少 2 维，单维不走本闸门",
            input.dimensions.len()
        ));
    }

    let mut names: BTreeSet<&str> = BTreeSet::new();
    let mut weight_sum: u64 = 0;
    for dim in &input.dimensions {
        let name = dim.name.trim();
        if name.is_empty() {
            errors.push("偏好维度名称为空".to_string());
            continue;
        }
        if !names.insert(name) {
            errors.push(format!("偏好维度 {name} 重复声明"));
        }
        if dim.pair_count == 0 {
            errors.push(format!("维度 {name} 偏好对数量为 0"));
        }
        if dim.min_gap_bps == 0 {
            errors.push(format!(
                "维度 {name} 未声明建对最小差距门槛：差距不明确的样本不组成优劣对"
            ));
        }
        if dim.weight_bps == 0 {
            errors.push(format!("维度 {name} 组合权重为 0：等于没纳入，不许挂名"));
        }
        weight_sum += u64::from(dim.weight_bps);
        if dim.reward_model_scaled && dim.human_anchor_pairs == 0 {
            errors.push(format!("维度 {name} 用奖励模型放大却无人工排序锚点"));
        }
        if dim.reward_model_scaled && !dim.human_anchor_consistency_checked {
            errors.push(format!("维度 {name} 人工锚点一致性未声明核查，不许放大"));
        }
    }
    if !input.dimensions.is_empty() && weight_sum != 10_000 {
        errors.push(format!("组合权重和为 {weight_sum} bps，须恰为 10000"));
    }

    if input.combine_method == CombineMethod::MixedTraining && !input.compared_against_separate {
        errors.push("混合训练未与分别训练后插值组合做过对照：默认分开学再组合".to_string());
    }
    if input.claim == Claim::Improvement && !input.ablation_baseline_reported {
        errors.push("宣称改善却无无对齐基线对照：没有基线不许宣称对齐带来改善".to_string());
    }
    if input.claim == Claim::Improvement {
        let reported: BTreeSet<&str> = input.reported_dimensions.iter().map(|s| s.trim()).collect();
        for name in &names {
            if !reported.contains(name) {
                errors.push(format!("宣称改善却未汇报维度 {name}：涨的报跌的藏不通过"));
            }
        }
        for name in &reported {
            if !names.contains(name) {
                errors.push(format!("汇报了未声明的维度 {name}"));
            }
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dim(name: &str, weight_bps: u32) -> PreferenceDimension {
        PreferenceDimension {
            name: name.to_string(),
            pair_count: 1000,
            min_gap_bps: 500,
            weight_bps,
            reward_model_scaled: false,
            human_anchor_pairs: 0,
            human_anchor_consistency_checked: false,
        }
    }

    fn ok_input() -> MultiPreferenceInput {
        MultiPreferenceInput {
            dimensions: vec![
                dim("lyric", 4000),
                dim("prompt", 3000),
                dim("musicality", 3000),
            ],
            combine_method: CombineMethod::SeparateThenInterpolate,
            compared_against_separate: false,
            ablation_baseline_reported: true,
            reported_dimensions: vec![
                "lyric".to_string(),
                "prompt".to_string(),
                "musicality".to_string(),
            ],
            claim: Claim::Improvement,
            skip_gate: false,
        }
    }

    #[test]
    fn separate_then_interpolate_full_report_passes() {
        assert!(multi_preference_gate(&ok_input()).is_ok());
    }

    #[test]
    fn single_dimension_rejected() {
        let mut input = ok_input();
        input.dimensions = vec![dim("lyric", 10_000)];
        input.reported_dimensions = vec!["lyric".to_string()];
        assert!(multi_preference_gate(&input).is_err());
    }

    #[test]
    fn zero_gap_threshold_rejected() {
        let mut input = ok_input();
        input.dimensions[0].min_gap_bps = 0;
        let err = multi_preference_gate(&input).unwrap_err();
        assert!(err.iter().any(|e| e.contains("最小差距")));
    }

    #[test]
    fn weight_sum_must_be_10000() {
        let mut input = ok_input();
        input.dimensions[0].weight_bps = 3000;
        assert!(multi_preference_gate(&input).is_err());
    }

    #[test]
    fn zero_weight_dimension_rejected() {
        let mut input = ok_input();
        input.dimensions[1].weight_bps = 0;
        input.dimensions[0].weight_bps = 7000;
        let err = multi_preference_gate(&input).unwrap_err();
        assert!(err.iter().any(|e| e.contains("不许挂名")));
    }

    #[test]
    fn mixed_training_without_comparison_rejected() {
        let mut input = ok_input();
        input.combine_method = CombineMethod::MixedTraining;
        assert!(multi_preference_gate(&input).is_err());
        input.compared_against_separate = true;
        assert!(multi_preference_gate(&input).is_ok());
    }

    #[test]
    fn hiding_a_dimension_rejected() {
        let mut input = ok_input();
        input.reported_dimensions = vec!["lyric".to_string(), "musicality".to_string()];
        let err = multi_preference_gate(&input).unwrap_err();
        assert!(err.iter().any(|e| e.contains("prompt")));
    }

    #[test]
    fn claim_without_ablation_baseline_rejected() {
        let mut input = ok_input();
        input.ablation_baseline_reported = false;
        assert!(multi_preference_gate(&input).is_err());
    }

    #[test]
    fn reward_scaling_needs_checked_human_anchor() {
        let mut input = ok_input();
        input.dimensions[2].reward_model_scaled = true;
        assert!(multi_preference_gate(&input).is_err());
        input.dimensions[2].human_anchor_pairs = 400;
        assert!(multi_preference_gate(&input).is_err());
        input.dimensions[2].human_anchor_consistency_checked = true;
        assert!(multi_preference_gate(&input).is_ok());
    }

    #[test]
    fn skip_gate_always_rejected() {
        let mut input = ok_input();
        input.skip_gate = true;
        assert!(multi_preference_gate(&input).is_err());
    }
}
