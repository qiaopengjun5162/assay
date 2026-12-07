//! 面包屑：从榜单跳进详情之后，告诉读者「你还在哪个批次里」。
//!
//! 为什么需要它：详情页与证明页原来只有一行标题，读者从榜单第 12 页点进来之后，
//! 页面上没有任何东西说明这几层关系（目录 → 数据集 → 证明），浏览器后退键是唯一的
//! 出路；把链接发给同事时，对方落到详情页也不知道这份数据在哪个批次、哪一层。
//!
//! 三项约定，都由测试钉住：
//!
//! 1. **最后一级不带链接**。当前页再给一个指向自己的链接，点了没反应，
//!    读者会以为链接坏了。
//! 2. **用 `ol`/`li` 而不是一串 `a` 加斜杠**。层级是结构，不是标点：
//!    读屏靠列表项数播报「第几级 / 共几级」，靠斜杠只能念出「斜杠」。
//! 3. **层级从路由反推**（`trail`），不由每个视图自己拼。同样的路径在详情页、
//!    证明页、部门页各写一遍，改一处忘一处就会出现「证明页的面包屑少一级」——
//!    而这种错没有任何测试会红。
//!
//! 与 W022 的分工：这里只负责「这一页在第几层」；把「任意章节 + 行」做成通用
//! 深链接是 W022 的事，两者共用同一套路由事实，不共用实现。

use crate::shell::{urlencoding, Route};
use crate::ui::i18n::t;
use crate::ui::icon::Icon;
use leptos::prelude::*;

/// 一级面包屑。
pub(crate) struct Crumb {
    /// 这一级显示什么。
    pub label: String,
    /// 点它去哪；`None` 表示这一级就是当前页，按约定不给链接。
    pub target: Option<Route>,
}

/// 根：所有层级都挂在「数据集目录」下面。
///
/// 写成函数而不是常量：`t` 是查表，`const` 里拿不到它的返回值；
/// 缓存一份又会和字典分叉——字典改词、面包屑不改，正是要防的那种不一致。
fn root() -> Crumb {
    Crumb {
        label: t("crumb.root").into_owned(),
        target: Some(Route::List),
    }
}

/// 当前页：只有文字，没有去处。
fn here(key: &str) -> Crumb {
    Crumb {
        label: t(key).into_owned(),
        target: None,
    }
}

/// 从路由反推层级。**纯函数**，native 可测。
///
/// 证明页特意保留「数据集详情」这一级并带上链接：证明页的读者多半是从报告或群里
/// 直接点进来的，需要一条回到判定现场的路，而不是只能退回榜单再找一遍。
pub(crate) fn trail(route: &Route) -> Vec<Crumb> {
    match route {
        Route::List => vec![Crumb {
            label: t("crumb.root").into_owned(),
            target: None,
        }],
        Route::Depts => vec![root(), here("crumb.depts")],
        Route::Proofs => vec![root(), here("crumb.proofs")],
        Route::Checks => vec![root(), here("crumb.checks")],
        Route::Compare => vec![root(), here("crumb.compare")],
        // 404 挂在根下面一级：读者至少能一眼看到「回数据集目录」这一级。
        Route::NotFound => vec![root(), here("crumb.notfound")],
        Route::Detail(_) => vec![root(), here("crumb.detail")],
        Route::Proof(id) => vec![
            root(),
            Crumb {
                label: t("crumb.detail").into_owned(),
                target: Some(Route::Detail(id.clone())),
            },
            here("crumb.proof"),
        ],
        Route::Dept(name) => {
            // 部门名缺失时退回「部门」：空白的最后一级会让整条面包屑看起来是坏的。
            let label = if name.trim().is_empty() {
                t("crumb.dept").into_owned()
            } else {
                name.clone()
            };
            vec![
                root(),
                Crumb {
                    label: t("crumb.dept").into_owned(),
                    target: Some(Route::Depts),
                },
                Crumb {
                    label,
                    target: None,
                },
            ]
        }
    }
}

/// 路由 → 地址栏里的写法。
///
/// 为什么放在这里而不是各视图自己 `format!`：详情页、证明页、部门页各自拼一遍，
/// 就有一份忘了 `urlencoding`——id 里带 `+ / =`（接口 id 真的带），
/// 链接点过去就落到别的东西上。W081 会把「路由定义只剩一处」连地址一起收进
/// `state/router.rs`，届时这里改成调用它，不另起一份。
pub(crate) fn href_for(route: &Route) -> String {
    match route {
        Route::List => "#/".to_string(),
        Route::Depts => "#/depts".to_string(),
        Route::Proofs => "#/proofs".to_string(),
        Route::Checks => "#/checks".to_string(),
        // 对比页的两批在查询串里，这里给的是不带批次的入口；视图会补上缺省的两批。
        Route::Compare => "#/compare".to_string(),
        // `#/404` 自己也会解析成 NotFound（`404` 不是任何已知前缀），所以它是个稳定地址。
        Route::NotFound => "#/404".to_string(),
        Route::Detail(id) => format!("#/detail/{}", urlencoding(id)),
        Route::Proof(id) => format!("#/proof/{}", urlencoding(id)),
        Route::Dept(name) => format!("#/dept/{}", urlencoding(name)),
    }
}

/// 一级的 DOM：分隔符 + 文字（或链接）。
fn level(route: RwSignal<Route>, i: usize, c: Crumb) -> AnyView {
    // 分隔符是装饰，不是内容：`aria-hidden` 之后读屏只念层级本身。
    let sep = (i > 0).then(|| {
        view! {
            <span class="crumb-sep">
                <Icon name="chevron-right" />
            </span>
        }
    });
    match c.target {
        Some(target) => {
            // 先算出地址再 `move` 进闭包：闭包里拿不到已经移走的 `target`。
            let href = href_for(&target);
            view! {
                <li>
                    {sep}
                    <a href=href on:click=move |_| route.set(target.clone())>{c.label}</a>
                </li>
            }
            .into_any()
        }
        None => view! {
            <li>
                {sep}
                <span aria-current="page">{c.label}</span>
            </li>
        }
        .into_any(),
    }
}

/// 面包屑导航。
///
/// 接的是路由信号而不是当前页名：层级由 `trail` 从路由反推，
/// 视图只需要说「我在哪个路由」，不必再各自描述一遍自己叫什么。
#[component]
pub(crate) fn Breadcrumb(route: RwSignal<Route>) -> impl IntoView {
    let label = t("nav.breadcrumb").into_owned();
    view! {
        <nav class="crumb" aria-label=label>
            <ol>
                {move || {
                    trail(&route.get())
                        .into_iter()
                        .enumerate()
                        .map(|(i, c)| level(route, i, c))
                        .collect_view()
                }}
            </ol>
        </nav>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 每一页的层级都要能一句话说清：谁的下一级、谁的当前页。
    #[test]
    fn every_route_ends_on_the_current_page() {
        let routes = [
            Route::List,
            Route::Depts,
            Route::Proofs,
            Route::Checks,
            Route::Compare,
            Route::Detail("ds-42".into()),
            Route::Proof("prf-7".into()),
            Route::Dept("宁波市统计局".into()),
        ];
        for r in routes {
            let levels = trail(&r);
            assert!(!levels.is_empty(), "{r:?} 没有面包屑");
            let last = levels.last().unwrap();
            assert!(
                last.target.is_none(),
                "{r:?} 的最后一级带了指向自己的链接：{:?}",
                last.label
            );
            assert!(!last.label.is_empty(), "{r:?} 的最后一级没有文字");
            // 除最后一级外都必须能点，否则读者没有回头路
            for c in &levels[..levels.len() - 1] {
                assert!(c.target.is_some(), "{r:?} 的中间一级「{}」不能点", c.label);
            }
        }
    }

    /// 层级数是结构的一部分：证明比详情多一级，部门比部门索引多一级。
    #[test]
    fn proof_sits_one_level_below_detail() {
        let detail = trail(&Route::Detail("ds-42".into()));
        // `#/proof/<id>` 里的 id 就是**数据集** id（证明页按它查数据），
        // 不是证明自己的编号——所以上一级会回到同一条数据的详情。
        let proof = trail(&Route::Proof("ds-42".into()));
        assert_eq!(detail.len(), 2, "详情：目录 / 数据集详情");
        assert_eq!(proof.len(), 3, "证明：目录 / 数据集详情 / 证明");
        assert_eq!(
            proof[1].target,
            Some(Route::Detail("ds-42".into())),
            "证明页的上一级必须回到**这一条**数据的详情，而不是随便哪个详情"
        );

        let depts = trail(&Route::Depts);
        let dept = trail(&Route::Dept("宁波市统计局".into()));
        assert_eq!(depts.len(), 2);
        assert_eq!(dept.len(), 3);
        assert_eq!(dept[2].label, "宁波市统计局", "最后一级要写出是哪个部门");
    }

    /// 部门名为空时不能渲染出一条「目录 › 部门 › 空」的面包屑。
    #[test]
    fn empty_dept_falls_back_to_the_generic_label() {
        let levels = trail(&Route::Dept("  ".into()));
        let last = levels.last().unwrap();
        assert_eq!(last.label, "部门", "部门名缺失时要退回通用称呼");
        assert!(!last.label.trim().is_empty());
    }

    /// 地址必须能原路解析回来：id 里带 `+ / =` 是平台的真实形态。
    #[test]
    fn href_round_trips_through_the_router() {
        let routes = [
            Route::List,
            Route::Depts,
            Route::Proofs,
            Route::Checks,
            Route::Compare,
            Route::Detail("6qd_iu5TE26TThQaLD1zmA__".into()),
            Route::Detail("a/b c+d=e".into()),
            Route::Proof("prf-7".into()),
            Route::Dept("宁波市统计局".into()),
        ];
        for r in routes {
            let href = href_for(&r);
            assert!(href.starts_with("#/"), "{r:?} 的地址不是站内路由：{href}");
            assert_eq!(
                crate::shell::parse_route(&href),
                r,
                "地址 {href} 解析不回 {r:?}——点过去会落到别的页面"
            );
        }
    }

    /// 层级文字必须来自字典：视图里再写一遍字面量，就是「同一个概念两个名字」的入口。
    #[test]
    fn labels_come_from_the_dictionary() {
        let keys = [
            "crumb.root",
            "crumb.detail",
            "crumb.proof",
            "crumb.proofs",
            "crumb.checks",
            "crumb.compare",
            "crumb.depts",
            "crumb.dept",
        ];
        for k in keys {
            let text = t(k);
            assert_ne!(text.as_ref(), k, "字典里没有 {k}——面包屑会直接显示键名");
        }
    }
}
