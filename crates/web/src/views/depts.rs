//! 部门索引页 `#/depts`：全部部门的入口表。
//!
//! 归 W049 所有。每一格是「部门名 + 条数 + 有问题的条数」，点进去是这个部门的
//! 全量体检数字。三个数都来自 `summary.byDept`（覆盖全部数据集），不是前 500 名。
//!
//! 卡片写成 `<a href>` 而不是按钮：可以右键新开、可以把地址转给别人，键盘 Tab 也
//! 到得了（`:focus-visible` 有描边），回车即进。
//!
//! 「条数差得远」要一眼看得出来，靠两件事：**分档函数与概览页同一套**
//! （`Tier::for_count` / `Tier::for_mismatch`，阈值不在这里另立），以及一条按全量
//! 最大值归一的比例条。只上色不够：色弱读者看不出深浅，条长是另一条独立的信号。
//!
//! 一条样例都没拿到的部门（`n == 0`）不建卡片——点进去是空页，卡片上三个 0 会被
//! 读成「体检过、都没问题」。它在自己那一格里留一段虚线说明，写「无条目」，
//! 这样「没数据」和「数据都好」分得开。

use std::collections::BTreeMap;

use crate::model::{Data, DeptRow};
use crate::shell::{fmt_num, pager_nav, urlencoding, Route};
use crate::ui::breadcrumb::Breadcrumb;
use crate::ui::copy::dashboard as text;
use crate::ui::kpi::Tier;
use crate::ui::table;
use leptos::prelude::*;

/// 一格卡片的内容。`Empty` 不是「0 条有问题」，是「一条样例都没拿到」。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Card {
    /// 有条目：条数、其中有问题的条数。
    Data { n: u64, problems: u64 },
    /// 空部门：不建链接卡片。
    Empty,
}

impl Card {
    /// 一行统计 → 一格内容。判据只有 `n == 0`。
    fn of(row: &DeptRow) -> Self {
        if row.n == 0 {
            Self::Empty
        } else {
            Self::Data {
                n: row.n,
                problems: problems(row),
            }
        }
    }
}

/// 「有问题」的条数：停更 + 字段对不上。
///
/// 一个数据集可能两样都占（停更了、字段顺序也换了），所以这是**上界**，不是去重
/// 后的并集。卡片上只用它分档与给量级，精确拆分在部门页。
fn problems(row: &DeptRow) -> u64 {
    row.stopped.saturating_add(row.mismatch)
}

/// 部门顺序：停更数降序，同分按名字升序。
///
/// 与概览页的部门条同一口径——两处排法一旦分岔，同一批数据在两张页面上会给出两种
/// 先后，读者会以为是两批数据。`BTreeMap` 的键序只用来兜同分，不拿来当主序。
fn order(by_dept: &BTreeMap<String, DeptRow>) -> Vec<String> {
    let mut names: Vec<String> = by_dept.keys().cloned().collect();
    names.sort_by(|a, b| {
        let sa = by_dept.get(a).map(|r| r.stopped).unwrap_or(0);
        let sb = by_dept.get(b).map(|r| r.stopped).unwrap_or(0);
        sb.cmp(&sa).then_with(|| a.cmp(b))
    });
    names
}

/// 比例条宽度（0–100）。`max == 0` 时一律 0：全空全给满格会让人以为「都占满了」。
fn bar_pct(n: u64, max: u64) -> f64 {
    if max == 0 {
        0.0
    } else {
        n as f64 / max as f64 * 100.0
    }
}

/// 部门索引：分页只控制**渲染多少格**，排序与「共 N 个部门」仍是全量。
///
/// 页码按全量部门数夹取，空部门也占一格（它要留原位说明，不是被跳过），否则同一页
/// 在两次访问里会给出不同的格数。
pub(crate) fn depts_index(
    data: Data,
    route: RwSignal<Route>,
    page: RwSignal<usize>,
    dept_page: RwSignal<usize>,
) -> impl IntoView {
    let by_dept = data.summary.by_dept.clone();
    let names = order(&by_dept);
    let count = names.len();
    // 比例条的分母取全量最大条数，不取本页：翻页时同一条部门的条长不该变。
    let max_n = by_dept.values().map(|r| r.n).max().unwrap_or(0);
    view! {
        <Breadcrumb route=route />
        <h1 class="detail-title">{text::DEPTS_TITLE}</h1>
        <p class="lede">
            {text::DEPTS_LEDE_PRE}{fmt_num(count as u64)}{text::DEPTS_LEDE_MID}
            {text::DEPTS_LEDE_SUF}
        </p>
        <p class="verify"><a class="btn" href="#/">{text::BACK_CATALOG}</a></p>
        {move || {
            let cur = table::clamp_page(page.get(), count);
            let (_, here) = table::slice(&names, cur);
            let cells = here
                .iter()
                .map(|name| {
                    let row = by_dept.get(name).cloned().unwrap_or_default();
                    match Card::of(&row) {
                        Card::Empty => view! {
                            <div class="dempty">
                                <span class="dname">{name.clone()}</span>
                                <span class="dempty-tag">{text::DEPT_CARD_EMPTY}</span>
                            </div>
                        }
                        .into_any(),
                        Card::Data { n, problems } => {
                            let href = format!("#/dept/{}", urlencoding(name));
                            let pick = name.clone();
                            let width = bar_pct(n, max_n);
                            // 卡片上只有两个合成后的数；悬停时给出拆分（停更 / 字段对不上），
                            // 「有问题」是上界，到底怎么来的不该只留一个总和。
                            let hint = text::dept_card_meta(n, row.stopped, row.mismatch);
                            view! {
                                <a class="deptcard" href=href title=hint on:click=move |_| {
                                    // 换部门从第一页看起：接着上一个部门的页码会让人以为点错了。
                                    dept_page.set(1);
                                    route.set(Route::Dept(pick.clone()));
                                }>
                                    <div class="dname">{name.clone()}</div>
                                    <div class="dnums">
                                        <span class=Tier::for_count(n).class()>
                                            <b class="num">{fmt_num(n)}</b>
                                            <span class="lbl">{text::DEPT_CARD_DATASETS}</span>
                                        </span>
                                        <span class=Tier::for_mismatch(problems, true).class()>
                                            <b class="num">{fmt_num(problems)}</b>
                                            <span class="lbl">{text::DEPT_CARD_PROBLEMS}</span>
                                        </span>
                                    </div>
                                    <div class="dbar" aria-hidden="true">
                                        <span class="dfill" style=format!("width:{width:.1}%")></span>
                                    </div>
                                </a>
                            }
                            .into_any()
                        }
                    }
                })
                .collect_view();
            view! {
                <div class="deptgrid" id="board">{cells}</div>
                {pager_nav(count, cur, page, "board", text::PAGER_DEPTS, "dp")}
            }
        }}
    }
    .into_any()
}

/// 只在单测里被调用的项，编译期各点一次：`-D warnings` 下否则是 `dead_code`。
#[cfg(not(test))]
const _: () = {
    let _ = Card::Empty;
    let _ = std::mem::size_of::<Card>();
    let _ = std::mem::size_of::<DeptRow>();
    let _ = Card::of;
    let _ = problems;
    let _ = order;
    let _ = bar_pct;
};

#[cfg(test)]
mod tests {
    use super::*;

    fn row(n: u64, stopped: u64, mismatch: u64) -> DeptRow {
        DeptRow {
            n,
            stopped,
            mismatch,
            ..DeptRow::default()
        }
    }

    fn map(pairs: &[(&str, DeptRow)]) -> BTreeMap<String, DeptRow> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect()
    }

    #[test]
    fn zero_datasets_is_empty_not_a_problem_free_card() {
        assert_eq!(Card::of(&row(0, 0, 0)), Card::Empty, "0 条要判空，不建卡片");
        assert_eq!(
            Card::of(&row(0, 5, 5)),
            Card::Empty,
            "0 条的部门不该带着问题数出现"
        );
        assert_eq!(
            Card::of(&row(3, 0, 0)),
            Card::Data { n: 3, problems: 0 },
            "有条目就是卡片，哪怕一个问题都没有"
        );
    }

    #[test]
    fn problems_adds_stopped_and_mismatch_without_panicking() {
        assert_eq!(problems(&row(9, 2, 3)), 5, "两个口径都要算进问题数");
        assert_eq!(
            problems(&row(1, u64::MAX, 1)),
            u64::MAX,
            "溢出饱和而不是回绕"
        );
    }

    #[test]
    fn order_is_stopped_desc_then_name() {
        let by_dept = map(&[
            ("乙", row(10, 1, 0)),
            ("甲", row(10, 4, 0)),
            ("丙", row(10, 1, 0)),
        ]);
        assert_eq!(
            order(&by_dept),
            vec!["甲".to_string(), "丙".to_string(), "乙".to_string()],
            "停更多的在前；同分按名字（丙 U+4E19 在乙 U+4E59 之前），不受插入顺序影响"
        );
    }

    #[test]
    fn order_keeps_every_department_including_empty() {
        let by_dept = map(&[("甲", row(1, 0, 0)), ("乙", row(0, 0, 0))]);
        assert_eq!(order(&by_dept).len(), 2, "空部门也要占位，不能被排掉");
    }

    #[test]
    fn bar_is_relative_to_max_and_capped() {
        assert_eq!(bar_pct(0, 10), 0.0, "0 条没有条长");
        assert!((bar_pct(10, 10) - 100.0).abs() < 1e-9, "最大条满格");
        assert!((bar_pct(5, 10) - 50.0).abs() < 1e-9, "一半是 50%");
    }

    #[test]
    fn bar_with_zero_max_is_zero_not_full() {
        assert_eq!(bar_pct(0, 0), 0.0, "全是 0 条时不给满格");
    }
}
