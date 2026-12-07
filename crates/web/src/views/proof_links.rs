//! 证明与数据互跳。
//!
//! 归 W046 所有。
//!
//! 证明是数据的子集：一条 `empty_0_1` 说的是「第 0 条数据的第 1 列恰好有 K 条空值」。
//! 但页面上两者互不相认——证明页列了定理，却不说是哪条数据的；详情页说「已证」，
//! 却点不进具体定理。结果「机器证明」成了一枚印章，而不是能顺着追的证据。
//!
//! 这里把两个方向的跳转收成纯函数：
//! - **定理 → 数据**：`#/detail/<id>?s=d-proof`，落在详情页的证明段；
//! - **数据 → 定理**：`#/proof/<id>?t=<name>`，落在证明页的那一行。
//!
//! 规则不自己发明：前一个方向复用 `state::anchors::Section` 的白名单，后一个方向
//! 与 `views::proof` 的 `theorem_id` / `theorem_href` 由测试逐字对账。dataset id 里
//! 有 `+ / =`，必须逐字符编码，否则 `/` 会被浏览器当成路径分隔符。
//!
//! `TheoremJumps` 留给 W039 接详情页证明区；在接线前它没有运行时调用方，
//! 用一处 `allow(dead_code)` 明确登记，理由见 `scripts/unsafe-allow-registry.txt`。

#![allow(dead_code)]

use crate::shell::{route_to_hash, Route};
use crate::state::anchors::Section;
use crate::ui::copy::proof_links as text;
use crate::views::proof::Theorem;
use leptos::prelude::*;

/// 没有可证命题时的既定说明。
///
/// 不能留白：详情页在 `proof` 为空时原本整段不渲染，读者只会以为这一节漏了。
/// 没有可证的命题不是漏做，得把原因说出来。
pub(crate) const NO_PROOF_COPY: &str = text::NO_PROOF;

/// 定理 → 数据：跳到这条数据集详情页的证明段。
///
/// 复用 `Section::Proof.href` 而不是自己拼 `#/detail/<id>?s=d-proof`：段落名是
/// 白名单，写第二份就多一处能改漏的地方。
pub(crate) fn back_to_data_href(dataset_id: &str) -> String {
    Section::Proof.href(dataset_id)
}

/// 定理行的锚点 id。规则与 `views::proof::theorem_id` 一致，由测试对账。
pub(crate) fn theorem_anchor_id(name: &str) -> String {
    format!("theorem-{name}")
}

/// 数据 → 定理：跳到证明页的这一行。视图地址由路由表拼，参数（数据集 id）由它编码。
pub(crate) fn theorem_link_href(dataset_id: &str, name: &str) -> String {
    format!(
        "{}?t={}",
        route_to_hash(&Route::Proof(dataset_id.to_string())),
        name
    )
}

/// 一条定理的跳转信息。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TheoremJump {
    /// 定理名，与 Lean 原文逐字一致。
    pub name: String,
    /// 证明页上那一行的 DOM 锚点。
    pub anchor: String,
    /// 固定链接，落到证明页的那一行。
    pub href: String,
    /// 给鼠标用户与读屏的同一句白话。
    pub note: String,
}

/// 把证明页解析出的定理转成跳转信息。
pub(crate) fn theorem_jumps(dataset_id: &str, theorems: &[Theorem]) -> Vec<TheoremJump> {
    theorems
        .iter()
        .map(|t| TheoremJump {
            name: t.name.clone(),
            anchor: theorem_anchor_id(&t.name),
            href: theorem_link_href(dataset_id, &t.name),
            note: text::theorem_note(t.col, t.count),
        })
        .collect()
}

/// 证明页每条定理后面跟的回跳链接。
#[component]
pub(crate) fn BackToDataLink(dataset: String) -> impl IntoView {
    let href = back_to_data_href(&dataset);
    view! {
        <a class="back-to-data" href=href
           title=text::BACK_TITLE>{text::BACK_TEXT}</a>
    }
}

/// 详情页证明区用的定理跳转列表，留给 W039 接线。
///
/// 定理为空时渲染既定说明，而不是一个空 `<ul>`：空列表在页面上就是一片空白，
/// 读者分不清「没有可证命题」和「这一节坏了」。
#[component]
pub(crate) fn TheoremJumps(dataset: String, theorems: Vec<Theorem>) -> impl IntoView {
    let jumps = theorem_jumps(&dataset, &theorems);
    if jumps.is_empty() {
        return view! { <p class="no-proof">{NO_PROOF_COPY}</p> }.into_any();
    }
    view! {
        <ul class="proof-jumps" aria-label=text::JUMPS_LABEL>
            {jumps.into_iter().map(|j| {
                let note = j.note.clone();
                let anchor = j.anchor.clone();
                view! {
                    <li>
                        <a class="proof-jump" href=j.href data-anchor=anchor
                           title=note.clone() aria-label=note>{j.name}</a>
                    </li>
                }
            }).collect_view()}
        </ul>
    }
    .into_any()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::{parse_route, Route};

    const MESSY_ID: &str = "HuZoVx_QGmxtyEgbHu_Ulw%3D%3D";

    fn theorem(name: &str, col: usize, count: u64) -> Theorem {
        Theorem {
            name: name.to_string(),
            col,
            count,
            line: 42,
            text: format!("theorem {name} : countEmpty rows_0 {col} = {count} := by decide"),
        }
    }

    /// 验收点：链接里带的 id 必须和榜单行的 id 逐字一致。
    ///
    /// 用含 `+ / =` 的 id：不编码会被路由切成两段，编码错了则 decode 不回原值。
    /// 两种错在页面上都表现为「点过去找不到这条数据」，没有别的报错。
    #[test]
    fn back_link_carries_the_exact_row_id() {
        let href = back_to_data_href(MESSY_ID);
        match parse_route(&href) {
            Route::Detail(id) => assert_eq!(id, MESSY_ID, "链接里的 id 不是榜单行的 id"),
            other => panic!("回跳没落在详情页：{other:?}"),
        }
    }

    /// 回跳必须落在证明段，而不是详情页页首：读者是从定理来的，
    /// 要接着看「这份证明对应哪条数据」，不是从头读一遍六维体检。
    #[test]
    fn back_link_lands_on_the_proof_section() {
        assert_eq!(
            back_to_data_href(MESSY_ID).split_once('?').map(|x| x.1),
            Some("s=d-proof")
        );
    }

    /// 定理 → 数据的链接与数据 → 定理的链接必须指向两条不同的路由；
    /// 写反了页面不会报错，只会绕回原地。
    #[test]
    fn two_directions_land_on_different_views() {
        let back = back_to_data_href(MESSY_ID);
        let forward = theorem_link_href(MESSY_ID, "empty_0_1");
        assert!(back.starts_with("#/detail/"), "{back}");
        assert!(forward.starts_with("#/proof/"), "{forward}");
        assert_ne!(back, forward);
    }

    /// 验收点：跳转用的锚点与 href 必须和证明页自己用的那一份完全一致。
    /// 两份规则各自实现，任何一边改了而另一边没跟，测试当场判红。
    #[test]
    fn jump_ids_match_the_proof_view_exactly() {
        for name in ["empty_0_1", "empty_12_34", "empty_1_2"] {
            assert_eq!(
                theorem_anchor_id(name),
                crate::views::proof::theorem_id(name),
                "{name} 的锚点与证明页不一致，跳过去不会高亮"
            );
            assert_eq!(
                theorem_link_href(MESSY_ID, name),
                crate::views::proof::theorem_href(MESSY_ID, name),
                "{name} 的链接与证明页不一致"
            );
        }
    }

    /// 数据 → 定理的链接要能被证明页的解释器读回来。编码过的 id 尤其容易在这里
    /// 出错：链接拼对了但 `?t=` 解析不出来，页面照样渲染，只是不高亮。
    #[test]
    fn theorem_link_round_trips_through_the_query() {
        let href = theorem_link_href(MESSY_ID, "empty_0_1");
        let query = href.split_once('?').expect("必须带查询串").1;
        assert_eq!(
            crate::views::proof::theorem_from_query(query).as_deref(),
            Some("empty_0_1")
        );
    }

    /// 每条定理都带齐名字、锚点、可点的链接和一句人说的话。
    /// 少一样，读者就得自己去 Lean 原文里数第几列。
    #[test]
    fn every_theorem_gets_a_jump_with_a_human_note() {
        let jumps = theorem_jumps(
            MESSY_ID,
            &[theorem("empty_0_1", 1, 5), theorem("empty_0_2", 2, 0)],
        );
        assert_eq!(jumps.len(), 2);
        assert_eq!(jumps[0].name, "empty_0_1");
        assert_eq!(jumps[0].anchor, "theorem-empty_0_1");
        assert_eq!(
            jumps[0].href,
            crate::views::proof::theorem_href(MESSY_ID, "empty_0_1")
        );
        assert_eq!(jumps[0].note, text::theorem_note(1, 5));
        assert_eq!(jumps[1].note, text::theorem_note(2, 0));
    }

    /// 没有定理时返回空列表是**数据**，不是页面：由组件决定显示既定说明。
    /// 这条钉住「空 ≠ 出错」，免得以后有人把空列表当成失败去报错。
    #[test]
    fn no_theorems_yield_an_empty_list_not_an_error() {
        assert!(theorem_jumps(MESSY_ID, &[]).is_empty());
    }

    /// 既定说明要写清「为什么没有」，且不能被改成一个空字符串或纯标点。
    #[test]
    fn no_proof_copy_says_why_it_is_missing() {
        assert!(!NO_PROOF_COPY.trim().is_empty());
        assert!(NO_PROOF_COPY.contains("不是漏做"));
        assert!(NO_PROOF_COPY.contains("没有可证命题"));
    }

    /// 三种状态的样式都要接进来，且样式表确实被主文件引用。
    /// 少一个 file 类，组件就退化成裸链接，放大和小屏上看不出是可点的。
    #[test]
    fn css_provides_all_three_states_and_is_wired() {
        let css = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/style/views/proof-links.css"
        ))
        .expect("读取 proof-links.css 失败");
        for class in [".back-to-data", ".proof-jumps", ".no-proof"] {
            assert!(css.contains(class), "proof-links.css 缺少 {class}");
        }
        let main = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/style/main.css"))
            .expect("读取 main.css 失败");
        assert!(
            main.contains(r#"@import "./views/proof-links.css";"#),
            "主样式表没有引入 proof-links.css"
        );
    }
}
