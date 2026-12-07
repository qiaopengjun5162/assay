//! 未知路由页（404）。
//!
//! 归 W023 所有。hash 打错时落到这里，**不再**静默显示榜单：那样读者只看到一页
//! 正常的目录，会以为地址是有效的、只是内容不对，然后照那个形状再写一遍。
//!
//! 两个设计点：
//!
//! 1. **出口是一张表 `EXITS`**。出口有几条、各自落到哪个锚点由 native 单测钉住，
//!    视图只负责渲染。三个出口少一个、两条并成一条，都不是「少个按钮」而是读者少一条路。
//! 2. **根节点带 `data-view`**。视图本身在 native 下渲染不出来（要 wasm），
//!    路由测试只能对着纯函数断言；这个标记是唯一能让 DOM 侧测试认出「确实是 404 页」的东西。
//!
//! 文案全部来自 `ui/copy::notfound`，本文件不留中文字面量。

use crate::shell::{route_to_hash, scroll_to_id_after_render, Route};
use crate::ui::copy::notfound as text;
use leptos::prelude::*;

/// 视图根节点的可测标识，路由测试按它断言「现在确实是 404 视图」。
pub(crate) const VIEW_MARKER: &str = "notfound";

/// 一个出口：按钮文字 + 落地锚点。
pub(crate) struct Exit {
    pub label: &'static str,
    /// 落到 `#/` 之后的滚动目标（元素 id）。
    pub anchor: &'static str,
}

/// 两个出口。**都是 `#/`**——本站只有一份目录，「首页」就是目录页的抬头，
/// 没有第二个地址可去。差别只在落地后滚到哪：回榜单直接落到目录第一行，
/// 回首页回到页首重读这一页是什么。只留一个出口，另一种意图就得靠自己滚。
pub(crate) const EXITS: [Exit; 2] = [
    Exit {
        label: text::BACK_CATALOG,
        anchor: "board",
    },
    Exit {
        label: text::BACK_HOME,
        anchor: "main",
    },
];

/// `bad_path` 是读者敲进地址栏的那一段 hash，原样印出来：不印的话，读者没法
/// 对照着看出错在哪一个字符上。它只出现在 `<code>` 里，不参与任何判定。
pub(crate) fn notfound_view(route: RwSignal<Route>, bad_path: String) -> impl IntoView {
    view! {
        <section class="notfound" data-view=VIEW_MARKER aria-labelledby="notfound-title">
            {/* 状态码是装饰：旁边的一级标题已经说了同一件事，读屏不必先听「四零四」。 */}
            <p class="nf-code" aria-hidden="true">{text::CODE}</p>
            <h1 id="notfound-title">{text::TITLE}</h1>
            <p class="nf-lede">{text::LEDE}</p>
            <p class="nf-path">
                <span class="nf-path-label">{text::PATH_LABEL}</span>
                {/* 长路径不许撑破页面：`word-break` 在 notfound.css 里。 */}
                <code>{bad_path}</code>
            </p>
            <p class="nf-note">{text::NOTE}</p>
            <ul class="nf-actions" aria-label=text::ACTION_LABEL>
                {EXITS
                    .iter()
                    .enumerate()
                    .map(|(i, e)| {
                        let anchor = e.anchor;
                        // 出口地址由路由表拼（`Route::List`），这里不再抄一份 `#/`。
                        let href = route_to_hash(&Route::List);
                        // 第一个是主出口，拿全站唯一的强调底；第二个是次出口，
                        // 保留描边——两个都是实心按钮时读者要先读字才知道往哪点。
                        let class = if i == 0 { "btn btn-primary" } else { "btn" };
                        view! {
                            <li>
                                <a class=class href=href on:click=move |_| {
                                    route.set(Route::List);
                                    // 视图是现渲染的，立刻滚是滚个空：等一帧，见 shell 的注释。
                                    scroll_to_id_after_render(anchor);
                                }>{e.label}</a>
                            </li>
                        }
                    })
                    .collect_view()}
            </ul>
        </section>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 两个出口、两个不同落点。并成一条或落点写错（比如都写 `main`），
    /// 页面上还剩按钮，但「回榜单」其实回到了页首——这种事肉眼要滚一下才发现。
    #[test]
    fn exits_are_two_and_land_on_different_anchors() {
        assert_eq!(EXITS.len(), 2, "出口少了，读者就少一条路");
        let anchors: Vec<&str> = EXITS.iter().map(|e| e.anchor).collect();
        assert_ne!(anchors[0], anchors[1], "两个出口落在同一个锚点等于只有一个");
        // 第一个出口必须是榜单：主按钮去掉数据之外的地方没有意义。
        assert_eq!(EXITS[0].anchor, "board");
    }

    #[test]
    fn exits_and_marker_are_non_empty() {
        assert_eq!(VIEW_MARKER, "notfound", "data-view 标记是路由测试的落点");
        for e in &EXITS {
            assert!(!e.label.is_empty(), "出口 {} 没有文字", e.anchor);
            assert!(!e.anchor.is_empty(), "出口「{}」没有落点", e.label);
        }
    }

    /// 文案走 `ui/copy`，这里只认「有内容、说到点上」，不锁全文——
    /// 锁全文会让改一个词就红。
    #[test]
    fn copy_names_the_address_not_the_data() {
        assert!(
            text::TITLE.contains("链接"),
            "标题要指向地址：{}",
            text::TITLE
        );
        assert!(
            text::LEDE.contains("链接") && text::LEDE.contains("地址"),
            "说明要归到地址上，否则读者会去翻目录或重试刷新：{}",
            text::LEDE
        );
        assert!(text::ACTION_LABEL.contains("404"));
    }
}
