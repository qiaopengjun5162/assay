//! 确权预检卡 + 合规自查表（产品包第 5、6 项）。
//!
//! 这两项的产品形态是**逐项事实清单 + 提示语 + 留白**，不是带结论的卡片：
//! - 机器只勾事实层（是否标来源、是否有封条、开放级别是否标、字段是否逐字段相同、有无改动痕迹）；
//! - 判不了的（显著性、增值性、实质性替代、授权路径是否合规）**明确标「需人工判断」**；
//! - 五不里「拿不走 / 进不来 / 看不懂」由运营环境保障，assay 不查，标「由环境保障」；
//! - **不给**「是/否衍生数据」「合规/不合规」「分数」「等级」——那是人的判断。
//!
//! ## 三条依据链（答辩时别混用）
//!
//! - **A**：国家数据局《政策解读 | 衍生数据的产权配置》(2026-03-20)——
//!   显著性（结构/形态/内容与原始数据有显著差异）+ 增值性（价值显著高于原始数据）。
//! - **B**：最高法第 47 批指导性案例（法〔2025〕150 号）——
//!   264 号（依法采集+符合标准编制方法+合理利用+未损害权益→不构成侵权）、
//!   262 号（实质性替代→不正当竞争）、263 号（有授权+合理范围+不替代=合法）。
//! - **C**：国家数据局《政策解读 | 自动化程序收集公开数据的合法边界》(2026-03-17)——
//!   不侵入网络 / 不干扰服务 / 不破坏技术措施 / 不损害权益；创新开发且不实质性替代才可对外提供。
//!
//! ## 确定性纪律
//!
//! 输出是纯函数：同样的 `Dataset` 切片与来源声明 → 逐字节相同的 JSON。
//! 没有时间戳、没有随机数、没有 AI 介入——AI 只在别处写解释，不碰这里的算数。

use crate::model::Dataset;
use crate::Result;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// 一项的状态。三种，对应规格的「已查 · 需人工判断 · 由环境保障」。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CheckState {
    /// 机器查到了事实（勾选或明确未勾选）。
    Checked,
    /// 机器判不了，留白交人（显著性、增值性、实质性替代、授权路径合规）。
    Manual,
    /// 由运营环境保障，assay 不查（五不里的拿不走/进不来/看不懂）。
    Environment,
}

impl CheckState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Checked => "已查",
            Self::Manual => "需人工判断",
            Self::Environment => "由环境保障",
        }
    }
}

/// 清单里的一行：检查项 / 机器查到的事实 / 提示语 / 状态 / 依据链。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChecklistItem {
    pub id: String,
    pub title: String,
    /// 机器查到的事实陈述。已查项写明「是/否 + 依据值」，留白项写明「机器无法判定」。
    pub fact: String,
    pub hint: String,
    pub state: CheckState,
    /// 依据链编号：A / B / C / 无（纯事实项）。
    pub basis: String,
}

/// 一份清单（确权卡或合规表）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Checklist {
    pub id: String,
    pub title: String,
    /// 明确声明：本清单不构成结论。
    pub disclaimer: String,
    pub items: Vec<ChecklistItem>,
}

/// 两份清单的合成输出。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Provenance {
    pub rights: Checklist,
    pub compliance: Checklist,
}

/// 调用方对来源的声明。默认全部「未提供」——工具不替人宣称有授权。
#[derive(Debug, Clone, Default)]
pub struct Declarations {
    /// 是否声明了授权路径（assay 不判合规，只记录「有没有声明」）。
    pub authorization_declared: bool,
    /// 是否声明了来源。
    pub source_declared: bool,
    /// 是否声明开放级别。
    pub open_level_declared: bool,
}

const DISCLAIMER: &str =
    "本清单只列机器可验的事实，判不了的一律留白标「需人工判断」；不构成确权、合规或法律结论，不打分、不评级。";

/// 为一批数据集生成两份清单。
///
/// 清单是**批次级**的：勾的是「这一批里机器查到了什么」，
/// 不是给某个数据集下结论。`datasets` 为空时仍产出结构完整的清单（全项标未查）。
pub fn build(datasets: &[Dataset], decl: &Declarations) -> Result<Provenance> {
    let n = datasets.len();
    let with_source = decl.source_declared
        && datasets
            .iter()
            .any(|d| d.dept.as_deref().is_some_and(|s| !s.is_empty()));
    let with_open_level = decl.open_level_declared
        && datasets
            .iter()
            .any(|d| d.open_type.as_deref().is_some_and(|s| !s.is_empty()));
    // 格式串里不能嵌函数调用，先算成字符串。
    let source_word = yes_no(with_source);
    let open_level_word = yes_no(with_open_level);
    let with_preview = datasets.iter().any(|d| d.has_preview == 1);
    let identical_fields = datasets.iter().all(|d| {
        // 接口无独立原始字段清单时 sampleCols == declaredCols 表示「逐字段相同」；
        // 缺原始基准数据时不宣称相同，标需人工判断（见下）。
        d.sample_cols == d.declared_cols && d.declared_cols > 0
    });

    // ---- 确权预检卡（链 A：显著性 + 增值性）----
    let rights = Checklist {
        id: "rights-precheck".into(),
        title: "确权预检卡（逐项事实清单，非认定结论）".into(),
        disclaimer: DISCLAIMER.into(),
        items: vec![
            item(
                "rights-source-marked",
                "是否标注来源",
                fmt(&format!("本批 {n} 条中，{source_word}可定位的提供机构标注")),
                CheckState::Checked,
                "无（纯事实项）",
                "来源标注是主张权利的前提；未标注不等于无权利，只说明机器查不到。",
            ),
            item(
                "rights-original-baseline",
                "是否有可比的原始数据基准",
                "赛事接口不提供原始数据集的逐字段基准；机器无法判断字段是否逐字段相同。".into(),
                CheckState::Manual,
                "A",
                "请提供原始数据集或登记机构记录的字段清单，再逐字段比对。",
            ),
            item(
                "rights-fields-identical",
                "样例字段与声明字段是否一致",
                fmt(&format!(
                    "本批 {n} 条中，{} 条声明列数与样例列数一致（逐字段相同性{}）",
                    datasets
                        .iter()
                        .filter(|d| d.sample_cols == d.declared_cols)
                        .count(),
                    if identical_fields {
                        "在列数层面成立"
                    } else {
                        "在列数层面不成立"
                    }
                )),
                CheckState::Checked,
                "A",
                "字段完全一致通常意味着未做结构化改造；是否构成显著差异仍须人工判断。",
            ),
            item(
                "rights-change-trace",
                "有无改动痕迹",
                fmt(&format!(
                    "本批 {} 条中，{} 条出现声明字段与样例字段不一致",
                    n,
                    datasets
                        .iter()
                        .filter(|d| !d.missing_fields.is_empty() || !d.extra_fields.is_empty())
                        .count()
                )),
                CheckState::Checked,
                "A",
                "改动痕迹是显著性的线索，不是显著性的证明。",
            ),
            item(
                "rights-significance",
                "显著性（结构/形态/内容是否显著差异）",
                "机器无法判断「显著差异」——这需要对原始与衍生的语义比较。".into(),
                CheckState::Manual,
                "A",
                "按《数据融合开发合同（示范文本）》约定，或咨询登记机构；认定标准尚在积累。",
            ),
            item(
                "rights-value-add",
                "增值性（价值是否显著高于原始数据）",
                "机器无法判断价值高低——这是人的知识劳动与市场判断。".into(),
                CheckState::Manual,
                "A",
                "请由业务方给出增值说明；assay 不代下结论。",
            ),
            item(
                "rights-registration",
                "登记前是否已完成自查",
                if with_source && with_preview {
                    "本批已具备来源标注与样例，可作为登记前自查的佐证材料。".into()
                } else {
                    "本批来源或样例不完整，登记前自查材料不足。".into()
                },
                CheckState::Checked,
                "A",
                "自查佐证不等于产权登记结果；登记以登记机构认定为准。",
            ),
        ],
    };

    // ---- 合规自查表（链 B + C）----
    let compliance = Checklist {
        id: "compliance-selfcheck".into(),
        title: "合规自查表（逐项事实清单，非合规结论）".into(),
        disclaimer: DISCLAIMER.into(),
        items: vec![
            item(
                "compliance-source-marked",
                "是否标注来源",
                fmt(&format!("本批 {n} 条中，{source_word}可定位的来源标注")),
                CheckState::Checked,
                "B",
                "最高法 264 号把「依法采集」列为不构成侵权的前提之一。",
            ),
            item(
                "compliance-seal",
                "是否有防篡改封条",
                if datasets.is_empty() {
                    "本批为空，无封条可查。".into()
                } else {
                    "封条由证据包单独生成（evidence.json / MANIFEST.sha256）；本清单与封条同批交付。".into()
                },
                CheckState::Checked,
                "无（纯事实项）",
                "封条证明「没被改过」，不证明数据真实或规则合理。",
            ),
            item(
                "compliance-authorization",
                "是否有授权声明",
                if decl.authorization_declared {
                    "调用方声明本批有授权路径（assay 只记录声明，不判合规）。".into()
                } else {
                    "未提供授权声明——机器查不到，不代表没有授权。".into()
                },
                CheckState::Checked,
                "B",
                "最高法 263 号：有授权 + 合理范围 + 不替代 = 合法；授权路径是否合规须人工判断。",
            ),
            item(
                "compliance-open-level",
                "开放级别是否标注",
                fmt(&format!("本批 {n} 条中，{open_level_word}开放级别标注")),
                CheckState::Checked,
                "C",
                "开放级别决定能否对外提供，须按平台标注核对。",
            ),
            item(
                "compliance-substitution",
                "是否构成实质性替代",
                "机器无法判断是否实质性替代——需比对原产品的市场与使用关系。".into(),
                CheckState::Manual,
                "B / C",
                "最高法 262 号把实质性替代列为不正当竞争；链 C 也要求创新开发且不可替代。",
            ),
            item(
                "compliance-collect-boundary",
                "收集边界（不侵入/不干扰/不破坏/不损害）",
                "机器无法判断四个边界是否满足——assay 的取数走公开接口、只读目录与样例，最终判断仍需人工。".into(),
                CheckState::Manual,
                "C",
                "链 C 四条：不侵入网络 / 不干扰服务 / 不破坏技术措施 / 不损害权益。",
            ),
            item(
                "compliance-environment",
                "拿不走 / 进不来 / 看不懂",
                "由运营环境保障，assay 不查——这三项是平台侧的安全与权限控制。".into(),
                CheckState::Environment,
                "无（环境保障）",
                "不要拿 assay 的封条当环境安全证明；安全由运营环境与法律约束解决。",
            ),
        ],
    };

    Ok(Provenance { rights, compliance })
}

/// 序列化成确定性 JSON（字段顺序由结构体固定，无时间戳）。
pub fn to_json(p: &Provenance) -> Result<Vec<u8>> {
    Ok(serde_json::to_vec_pretty(p)?)
}

fn item(
    id: &str,
    title: &str,
    fact: String,
    state: CheckState,
    basis: &str,
    hint: &str,
) -> ChecklistItem {
    ChecklistItem {
        id: id.into(),
        title: title.into(),
        fact,
        state,
        basis: basis.into(),
        hint: hint.into(),
    }
}

fn yes_no(v: bool) -> &'static str {
    if v {
        "有"
    } else {
        "无"
    }
}

/// 只为让语句通顺：把事实串包一层「机器查到：」。
fn fmt(s: &str) -> String {
    format!("机器查到：{s}")
}

/// 给网页/脚本用的依据链常量，避免文案在多处漂移。
pub fn basis_notes() -> Value {
    json!({
        "A": "国家数据局《政策解读 | 衍生数据的产权配置》(2026-03-20)：显著性 + 增值性",
        "B": "最高法第47批指导性案例（法〔2025〕150号）：264/262/263 号",
        "C": "国家数据局《政策解读 | 自动化程序收集公开数据的合法边界》(2026-03-17)：四条边界"
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dataset(id: &str) -> Dataset {
        Dataset {
            i: None,
            id: id.into(),
            name: format!("数据集 {id}"),
            dept: Some("某机构".into()),
            open_type: Some("B".into()),
            update_cycle: None,
            update_cycle_detail: None,
            data_size: None,
            area_type: None,
            declared_cols: 6,
            declared_source: Some("detail".into()),
            desc_len: 100,
            has_preview: 1,
            sample_cols: 6,
            sample_rows: 5,
            empty_rate: 0.0,
            all_empty_cols: 0,
            missing_fields: vec![],
            extra_fields: vec![],
            preview_error: None,
            detail_error: None,
            schema_kind: None,
            lag_days: None,
            overdue: None,
        }
    }

    #[test]
    fn leaves_manual_fields_blank_instead_of_concluding() {
        let p = build(&[dataset("x")], &Declarations::default()).unwrap();
        let manual: Vec<_> = p
            .rights
            .items
            .iter()
            .chain(p.compliance.items.iter())
            .filter(|i| i.state == CheckState::Manual)
            .map(|i| i.id.as_str())
            .collect();
        assert!(manual.contains(&"rights-significance"));
        assert!(manual.contains(&"rights-value-add"));
        assert!(manual.contains(&"compliance-substitution"));
        assert!(manual.contains(&"compliance-collect-boundary"));
        for id in &manual {
            let item = p
                .rights
                .items
                .iter()
                .chain(p.compliance.items.iter())
                .find(|i| i.id == *id)
                .unwrap();
            assert!(
                item.fact.contains("无法判断") || item.fact.contains("无法"),
                "{id}"
            );
            assert!(!item.basis.is_empty(), "每项留白都要给依据链: {id}");
        }
    }

    #[test]
    fn environment_items_are_marked_not_checked() {
        let p = build(&[], &Declarations::default()).unwrap();
        let env = p
            .compliance
            .items
            .iter()
            .find(|i| i.id == "compliance-environment")
            .unwrap();
        assert_eq!(env.state, CheckState::Environment);
        assert!(env.state.as_str().contains("环境"));
    }

    #[test]
    fn no_scores_or_verdicts_anywhere() {
        // 产品纪律：不给分数、不给等级、不给「合规/不合规」结论。
        let p = build(&[dataset("a"), dataset("b")], &Declarations::default()).unwrap();
        let text = to_json(&p).unwrap();
        let text = String::from_utf8(text).unwrap();
        assert!(!text.contains("\"score\""));
        assert!(!text.contains("\"grade\""));
        assert!(!text.contains("合规或不合规"));
        assert!(p.rights.disclaimer.contains("不构成"));
    }

    #[test]
    fn deterministic_output() {
        let d = [dataset("a"), dataset("b")];
        let a = to_json(&build(&d, &Declarations::default()).unwrap()).unwrap();
        let b = to_json(&build(&d, &Declarations::default()).unwrap()).unwrap();
        assert_eq!(a, b, "同样输入必须逐字节一致，才能进封条");
    }

    #[test]
    fn checked_items_reflect_facts() {
        let decl = Declarations {
            source_declared: true,
            open_level_declared: true,
            authorization_declared: true,
        };
        let p = build(&[dataset("x")], &decl).unwrap();
        let src = p
            .rights
            .items
            .iter()
            .find(|i| i.id == "rights-source-marked")
            .unwrap();
        assert_eq!(src.state, CheckState::Checked);
        assert!(src.fact.contains("有"), "事实要写明有标注: {}", src.fact);
        let auth = p
            .compliance
            .items
            .iter()
            .find(|i| i.id == "compliance-authorization")
            .unwrap();
        assert!(auth.fact.contains("声明"), "授权声明要如实记录");
    }

    #[test]
    fn empty_batch_still_produces_full_structure() {
        let p = build(&[], &Declarations::default()).unwrap();
        assert_eq!(p.rights.items.len(), 7);
        assert_eq!(p.compliance.items.len(), 7);
    }
}

#[cfg(test)]
mod facts_tests {
    use super::*;

    fn base(id: &str) -> Dataset {
        Dataset {
            id: id.into(),
            name: "数据集".into(),
            dept: Some("某机构".into()),
            open_type: Some("B".into()),
            declared_cols: 6,
            declared_source: Some("detail".into()),
            sample_cols: 6,
            sample_rows: 5,
            has_preview: 1,
            ..Default::default()
        }
    }

    fn detail(p: &Provenance, id: &str) -> String {
        p.rights
            .items
            .iter()
            .chain(p.compliance.items.iter())
            .find(|i| i.id == id)
            .map(|i| i.fact.clone())
            .unwrap_or_else(|| panic!("没有 {id} 这一项"))
    }

    #[test]
    fn source_and_open_level_need_both_declaration_and_data() {
        // 声明了来源，但数据里没有机构字段 → 仍算「查不到」
        let mut d = base("x");
        d.dept = None;
        let p = build(
            &[d],
            &Declarations {
                source_declared: true,
                open_level_declared: true,
                authorization_declared: false,
            },
        )
        .unwrap();
        assert!(
            detail(&p, "rights-source-marked").contains("无可定位"),
            "没有机构字段就不能宣称有来源标注"
        );

        // 声明了开放级别，但字段是空串 → 仍算「查不到」
        let mut d = base("y");
        d.open_type = Some(String::new());
        let p = build(
            &[d],
            &Declarations {
                source_declared: true,
                open_level_declared: true,
                authorization_declared: false,
            },
        )
        .unwrap();
        assert!(
            detail(&p, "compliance-open-level").contains("无开放级别"),
            "空字符串不是有效标注"
        );

        // 两边都有 → 才算「查得到」
        let p = build(
            &[base("z")],
            &Declarations {
                source_declared: true,
                open_level_declared: true,
                authorization_declared: false,
            },
        )
        .unwrap();
        assert!(detail(&p, "rights-source-marked").contains("有可定位"));
        assert!(detail(&p, "compliance-open-level").contains("有开放级别"));
    }

    #[test]
    fn registration_selfcheck_requires_both_source_and_preview() {
        let p = build(&[base("x")], &Declarations::default()).unwrap();
        // 默认 Declarations 全部未声明 → 来源缺失
        assert!(detail(&p, "rights-registration").contains("不完整"));

        let p = build(
            &[base("x")],
            &Declarations {
                source_declared: true,
                open_level_declared: true,
                authorization_declared: false,
            },
        )
        .unwrap();
        assert!(detail(&p, "rights-registration").contains("已具备来源标注与样例"));
    }

    #[test]
    fn zero_columns_is_not_field_identity() {
        // sample == declared == 0：两边都空，不能算「逐字段相同」
        let mut d = base("x");
        d.declared_cols = 0;
        d.sample_cols = 0;
        let p = build(&[d], &Declarations::default()).unwrap();
        assert!(
            detail(&p, "rights-fields-identical").contains("在列数层面不成立"),
            "0 == 0 不能当一致性证据"
        );

        // 列数相同且大于 0 → 在列数层面成立（0 == 0 不算）
        let p = build(&[base("y")], &Declarations::default()).unwrap();
        assert!(
            detail(&p, "rights-fields-identical").contains("在列数层面成立"),
            "6 == 6 应判成立"
        );
    }

    #[test]
    fn json_and_basis_notes_are_real_content() {
        let p = build(&[base("x")], &Declarations::default()).unwrap();
        let v: serde_json::Value = serde_json::from_slice(&to_json(&p).unwrap()).unwrap();
        assert_eq!(v["rights"]["id"], "rights-precheck");
        assert_eq!(v["compliance"]["items"].as_array().unwrap().len(), 7);

        let notes = basis_notes();
        assert!(notes["A"].as_str().unwrap().contains("衍生数据的产权配置"));
        assert!(notes["B"].as_str().unwrap().contains("264"));
        assert!(notes["C"].as_str().unwrap().contains("合法边界"));
    }
}
