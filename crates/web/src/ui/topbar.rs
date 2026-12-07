//! 顶栏：品牌、数据来源、主导航。
//!
//! 为什么从 `app.rs` 里搬出来：组合根该只剩「持有状态、分派视图」。顶栏那四个
//! 入口与「当前在哪一项」是**可以逐条断言的事实**，混在组合根里就只能靠打开
//! 网页点一遍才知道对不对。
//!
//! 高亮只有一处来源：`aria-current="page"`。样式（`style/layout/topbar.css`）与
//! 读屏读的是同一个属性——只做一个视觉上的 class，屏幕阅读器用户就永远不知道
//! 自己站在哪一页。
//!
//! 与 W016 的分工：这里只管顶栏这一条；把 header / nav / main / footer 四个
//! landmark 摆成骨架是 W016 的事。

use crate::shell::Route;
use crate::ui::copy::topbar as text;
use crate::ui::density::DensitySwitch;
use crate::ui::theme::ThemeSwitch;
use leptos::prelude::*;

/// 顶栏上的一个入口。
///
/// 用枚举而不是「把四个链接写死成四段 markup」：链接与路由的对应关系需要被
/// 单测逐条钉住，而闭包里的 markup 测不到。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Nav {
    Catalog,
    Depts,
    Proofs,
    Checks,
    Compare,
}

impl Nav {
    /// 顺序就是顶栏从左到右的顺序。
    pub(crate) const ALL: [Nav; 5] = [
        Nav::Catalog,
        Nav::Depts,
        Nav::Proofs,
        Nav::Checks,
        Nav::Compare,
    ];

    pub(crate) fn href(self) -> &'static str {
        match self {
            Nav::Catalog => "#/",
            Nav::Depts => "#/depts",
            Nav::Proofs => "#/proofs",
            Nav::Checks => "#/checks",
            Nav::Compare => "#/compare",
        }
    }

    /// 点它切到哪个路由。
    fn target(self) -> Route {
        match self {
            Nav::Catalog => Route::List,
            Nav::Depts => Route::Depts,
            Nav::Proofs => Route::Proofs,
            Nav::Checks => Route::Checks,
            Nav::Compare => Route::Compare,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Nav::Catalog => text::NAV_CATALOG,
            Nav::Depts => text::NAV_DEPTS,
            Nav::Proofs => text::NAV_PROOFS,
            Nav::Checks => text::NAV_CHECKS,
            Nav::Compare => text::NAV_COMPARE,
        }
    }

    /// 路由 → 应该亮着的那一项。
    ///
    /// **二级页归它的上一级**：从目录点进详情，读者仍属于「数据集目录」；部门里
    /// 的单条归「部门」，证明页归「证明」。少了这条映射，详情页上四项全灭——
    /// 导航栏看着像坏了，读者只能靠浏览器的后退键确认自己还在站内。
    pub(crate) fn of(route: &Route) -> Nav {
        match route {
            Route::List | Route::Detail(_) => Nav::Catalog,
            Route::Depts | Route::Dept(_) => Nav::Depts,
            Route::Proofs | Route::Proof(_) => Nav::Proofs,
            Route::Checks => Nav::Checks,
            // 对比页是独立栏目，不归任何二级页：它比的是历史批次，不属于某一条数据集。
            Route::Compare => Nav::Compare,
            // 404 不属于任何栏目。归到目录而不是全灭：读者离开 404 最常去的就是目录，
            // 而且 `exactly_one_item_is_current` 要求恰好一项亮着。
            Route::NotFound => Nav::Catalog,
        }
    }

    /// 这一项在这个路由下要不要标成当前页；`None` 会被渲染成「没有这个属性」。
    ///
    /// 只有恰好一项返回 `Some`，由 `exactly_one_item_is_current` 守。
    pub(crate) fn aria_current(self, route: &Route) -> Option<&'static str> {
        (Nav::of(route) == self).then_some("page")
    }
}

/// 顶栏。
///
/// `children` 是右端「载入我的 data.json」那一块：它要读文件、写全局信号，
/// 归组合根管。顶栏只负责把它摆在导航后面——`top-nav` 的 `margin-left: auto`
/// 负责把这一串推到右边。
#[component]
pub(crate) fn Topbar(
    /// 当前路由。用信号而不是值：切换路由时高亮要跟着变，重建顶栏没有必要。
    route: RwSignal<Route>,
    /// 数据来源（「本站展板数据」或「你载入的 xxx.json」）。
    source: RwSignal<String>,
    children: Children,
) -> impl IntoView {
    view! {
        <header class="topbar">
            <div class="brand"><span class="mark">{text::BRAND}</span>" Assay"</div>
            <div class="top-meta">{move || source.get()}</div>
            <nav class="top-nav" aria-label=text::NAV_LABEL>
                {Nav::ALL
                    .into_iter()
                    .map(|item| {
                        view! {
                            <a
                                href=item.href()
                                aria-current=move || item.aria_current(&route.get())
                                on:click=move |_| route.set(item.target())
                            >
                                {item.label()}
                            </a>
                        }
                    })
                    .collect_view()}
            </nav>
            // 配色三态（W013）：跟在导航后面、上传区之前。顶栏是它唯一的位置——
            // 配色是全局观感，不属于任何一页，收进某个视图就会出现「换个页面就没得调」。
            <ThemeSwitch />
            // 行密度三档（W027）：和配色一样是全局观感，不属于任何一页——
            // 收进目录页就会出现「在详情里没法调，回去又得重新滚回来」。
            <DensitySwitch />
            {children()}
        </header>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 每个路由都必须落到某一项上：全灭或全亮都说明映射写反了。
    #[test]
    fn exactly_one_item_is_current() {
        let routes = [
            Route::List,
            Route::Detail("x".into()),
            Route::Depts,
            Route::Dept("宁波市统计局".into()),
            Route::Proofs,
            Route::Proof("x".into()),
            Route::Checks,
            Route::Compare,
            // 404 也得恰好亮一项：全灭会让导航看着像坏了。
            Route::NotFound,
        ];
        for r in routes {
            let lit: Vec<Nav> = Nav::ALL
                .into_iter()
                .filter(|n| n.aria_current(&r).is_some())
                .collect();
            assert_eq!(lit.len(), 1, "路由 {r:?} 亮起了 {lit:?}");
            assert_eq!(lit[0].aria_current(&r), Some("page"));
        }
    }

    /// 二级页归上一级。详情页若一项都不亮，读者就以为自己已经离开了站点。
    #[test]
    fn second_level_pages_belong_to_their_list() {
        assert_eq!(Nav::of(&Route::Detail("x".into())), Nav::Catalog);
        assert_eq!(Nav::of(&Route::Dept("x".into())), Nav::Depts);
        assert_eq!(Nav::of(&Route::Proof("x".into())), Nav::Proofs);
        // 列表页本身也归自己：否则从详情退回来时高亮会先灭一下。
        assert_eq!(Nav::of(&Route::List), Nav::Catalog);
    }

    /// 四个链接必须指向四个不同的路由，且首尾两项不重复（`#/` 是前缀，最容易
    /// 被写成 `#/depts` 之类而看着仍然正常）。
    #[test]
    fn hrefs_are_distinct_and_start_at_the_root() {
        let hrefs: Vec<&str> = Nav::ALL.iter().map(|n| n.href()).collect();
        assert_eq!(
            hrefs,
            ["#/", "#/depts", "#/proofs", "#/checks", "#/compare"]
        );
        let mut uniq = hrefs.clone();
        uniq.sort_unstable();
        uniq.dedup();
        assert_eq!(
            uniq.len(),
            hrefs.len(),
            "有两个入口指向同一个地址：{hrefs:?}"
        );
    }

    /// `href` 与 `target` 必须是同一件事：链接写着 `#/depts`、点击却切到别处，
    /// 这种错页面不会报，只会在地址栏和内容里各说各的。
    ///
    /// 用 `parse_route` 做对照而不是自己格式化一遍：那个函数就是浏览器刷新时
    /// 真正走的那条路（`app.rs` 的 `hashchange` 回调），拿它反解链接才验的是
    /// 读者按 F5 之后看到的东西。
    #[test]
    fn click_target_matches_the_href() {
        for n in Nav::ALL {
            assert_eq!(
                crate::shell::parse_route(n.href()),
                n.target(),
                "{n:?} 的链接与落点不一致"
            );
        }
    }
}
