//! 概览图与判定规则，以及部门索引 / 部门页。

use crate::charts::{self, Bar};
use crate::model::{Data, Row};
use crate::pager;
use crate::shell::{
    boundary_notice, checks_section, fmt_num, pager_nav, row_view, urlencoding, Route,
};
use leptos::prelude::*;

/// 把更新周期的原始码值翻成人话。data.json 里 key 是 `-1` / `999` / `6` 这类码，
/// 直接印在图上没人看得懂；映射只在这里做一次，不回写数据。
///
/// 注意：数字码与文字 key 在平台数据里是**不同的来源**（如 `365` 7321 条、
/// `每年` 1280 条），不能翻译成同一个名字——那会在图例里出现两个「每年」，
/// 读者以为重复渲染了。所以数字码翻人话后保留码值（`每年（365）`），
/// 和纯文字 key（`每年`）分得开，也让人看得懂这个码是什么意思。
fn cycle_label(key: &str) -> String {
    let human = match key {
        "-1" => Some("不更新"),
        "999" => Some("长期停更"),
        "1" => Some("每日"),
        "6" => Some("每周"),
        "30" => Some("每月"),
        "365" => Some("每年"),
        _ => None,
    };
    match human {
        Some(h) => format!("{h}（{key}）"),
        None => key.to_string(),
    }
}

/// 环形图配色：语义色沿用 CSS 变量对应的 hex，图例与扇区一一对应。
/// 只用了 6 色，多于 6 个来源时后面的归到「其他」，避免屏幕上出现彩虹。
const SLICE_COLORS: [&str; 6] = [
    "#b3261e", "#8a5300", "#1f4ed8", "#0b6b3a", "#7a5ab8", "#5f6b7a",
];

/// 环形图几何：外半径 52、内半径 36。
///
/// 内半径不是随便定的：中心那行数字（`.donut-num`，16px 粗体）的**墨迹**必须整套落在
/// 洞里。18px 时实测墨迹最远到圆心 35.56，而内半径当时是 32——数字四个角压在扇区上，
/// 墨色 `#14161a` 叠在六种扇区色上的对比度只有 2.71–3.43，连大字号要求的 3:1 都不到。
/// axe 对这处只报 `incomplete`（环是 `<path>`，它算不出底下的颜色），所以这条约束
/// 由 `scripts/verify-ui.sh` 的「环形图中心数字不压扇区」守着，改字号或半径时它会红。
const DONUT_R_OUT: f64 = 52.0;
const DONUT_R_IN: f64 = 36.0;

/// 四张概览图：更新周期环形、错位类型条形、部门停更横向条（可点筛选）、滞后分布直方图。
/// 所有数据来自 `data.json`，前端不自己造数；图只是把已有聚合画出来。
#[component]
pub(crate) fn Dashboard(data: Data, route: RwSignal<Route>) -> impl IntoView {
    // 环形图：更新周期分布。按计数降序取前 6，其余合并成「其他」。
    let mut cycles: Vec<(String, u64)> = data
        .summary
        .update_cycle
        .iter()
        .map(|(k, v)| (cycle_label(k), *v))
        .collect();
    cycles.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    if cycles.len() > SLICE_COLORS.len() {
        let rest: u64 = cycles[SLICE_COLORS.len()..].iter().map(|(_, v)| *v).sum();
        cycles.truncate(SLICE_COLORS.len());
        cycles.push(("其他".to_string(), rest));
    }
    let cycle_slices = charts::slices(&cycles);
    let cycle_bounds = charts::arc_bounds(&cycle_slices);
    let cycle_arcs: Vec<String> = cycle_slices
        .iter()
        .zip(cycle_bounds.iter())
        .filter_map(|(_, (a, b))| {
            let d = charts::donut_arc(60.0, 60.0, DONUT_R_OUT, DONUT_R_IN, *a, *b);
            (!d.is_empty()).then_some(d)
        })
        .collect();
    let cycle_legend: Vec<(String, String, String)> = cycle_slices
        .iter()
        .enumerate()
        .map(|(i, s)| {
            (
                SLICE_COLORS[i % SLICE_COLORS.len()].to_string(),
                s.label.clone(),
                format!("{:.1}%", s.pct),
            )
        })
        .collect();

    // 错位类型条形图：只展示有命中的种类，「一致」占绝大多数会压扁其它条，
    // 所以按值降序取前 5，并在文案里说明分母。
    let mismatch: Vec<(String, u64)> = data
        .summary
        .mismatch_kinds
        .iter()
        .map(|(k, v)| (k.clone(), *v))
        .collect();
    let mism_bars = charts::top_bars(&mismatch, 5);
    let mism_max = mism_bars.first().map(|b| b.value).unwrap_or(0);

    // 部门横向条：按停更数排前 10，每条可点，直接把 route 切到部门页。
    let mut depts: Vec<(String, u64)> = data
        .summary
        .by_dept
        .iter()
        .map(|(k, v)| (k.clone(), v.stopped))
        .filter(|(_, n)| *n > 0)
        .collect();
    depts.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    depts.truncate(10);
    let dept_bars = charts::top_bars(&depts, 10);
    let dept_max = dept_bars.first().map(|b| b.value).unwrap_or(0);

    // 滞后直方图：用榜单前 500 条明细（summary 里只有聚合数，画不了分布）。
    // 分母必须写清是「榜上 500 条」，不能让人误以为是全量 24,322。
    let lags: Vec<Option<i64>> = data.datasets.iter().map(|r| r.lag_days).collect();
    let lag_bars = charts::histogram(&lags, 30, 8);
    let lag_max = lag_bars.iter().map(|b| b.value).max().unwrap_or(0);

    view! {
        <section class="dash" aria-label="体检结果概览图">
            <div class="dash-head">
                <h2>"一眼看懂这批数据"</h2>
                <p class="hint">"下面四张图只读本页数据，不重新抓、不重新算；点部门条可直接筛到该部门。"</p>
            </div>
            <div class="dashgrid">
                <div class="dcard">
                    <h3>"更新周期分布"</h3>
                    <div class="donut-row">
                        <svg class="donut" viewBox="0 0 120 120" role="img" aria-label="更新周期分布环形图">
                            {cycle_arcs.into_iter().enumerate().map(|(i, d)| view! {
                                <path d=d fill=SLICE_COLORS[i % SLICE_COLORS.len()] />
                            }).collect_view()}
                            <text x="60" y="56" text-anchor="middle" class="donut-num">{fmt_num(data.summary.audited)}</text>
                            <text x="60" y="70" text-anchor="middle" class="donut-cap">"个数据集"</text>
                        </svg>
                        <ul class="legend">
                            {cycle_legend.into_iter().map(|(color, label, pct)| view! {
                                <li><span class="sw" style=format!("background:{color}")></span>{label}" "{pct}</li>
                            }).collect_view()}
                        </ul>
                    </div>
                </div>

                <div class="dcard">
                    <h3>"字段与声明对不对得上"</h3>
                    <p class="dsub">"分母是全部 "{fmt_num(data.summary.audited)}" 条，不是榜上前 "{data.datasets.len()}" 条"</p>
                    <div class="bars">
                        {mism_bars.into_iter().map(|b: Bar| {
                            let h = charts::bar_height(b.value, mism_max, 100.0);
                            view! {
                                <div class="bar-row">
                                    <span class="bar-label">{b.label}</span>
                                    <div class="bar-track"><div class="bar-fill" style=format!("height:{h:.1}%")></div></div>
                                    <span class="bar-num">{fmt_num(b.value)}</span>
                                </div>
                            }
                        }).collect_view()}
                    </div>
                </div>

                <div class="dcard">
                    <h3>"停更最多的部门"</h3>
                    <p class="dsub">"点部门名即可筛到该部门，看它的具体条目"</p>
                    <div class="bars">
                        {dept_bars.into_iter().map(|b: Bar| {
                            let h = charts::bar_height(b.value, dept_max, 100.0);
                            let picked = b.label.clone();
                            let title = b.label.clone();
                            let shown = b.label.clone();
                            view! {
                                <button class="bar-row bar-link" on:click=move |_| route.set(Route::Dept(picked.clone()))>
                                    <span class="bar-label" title=title>{shown}</span>
                                    <div class="bar-track"><div class="bar-fill bad" style=format!("height:{h:.1}%")></div></div>
                                    <span class="bar-num">{fmt_num(b.value)}</span>
                                </button>
                            }
                        }).collect_view()}
                    </div>
                </div>

                <div class="dcard">
                    <h3>"更新滞后分布"</h3>
                    <p class="dsub">"只统计榜上 "{data.datasets.len()}" 条有日期的明细；无日期单列，不当成 0 天"</p>
                    <div class="bars hist">
                        {lag_bars.into_iter().map(|b: Bar| {
                            let h = charts::bar_height(b.value, lag_max, 100.0);
                            view! {
                                <div class="bar-row">
                                    <span class="bar-label">{b.label}</span>
                                    <div class="bar-track"><div class="bar-fill" style=format!("height:{h:.1}%")></div></div>
                                    <span class="bar-num">{fmt_num(b.value)}</span>
                                </div>
                            }
                        }).collect_view()}
                    </div>
                </div>
            </div>
        </section>
    }
}

/// 判定规则独立页：`#/checks`。
///
/// 榜单页把这张表放在 500 行之后，正常读者不会滚到那儿；页脚和首屏都要能一键到这里。
pub(crate) fn checks_page(data: Data) -> impl IntoView {
    let total_checked = data.checks.first().map(|c| c.of).unwrap_or(0);
    let shown = data.datasets.len();
    // 从榜单的小标签点进来时，`?hl=<id>` 指名要看哪一条。滚过去，
    // 让「这条结论的阈值哪来的」一步到位——不滚的话读者得自己在十行里找。
    if let Some(hl) = crate::shell::highlight_id(&crate::shell::hash_query_string()) {
        crate::shell::scroll_to_rule(&hl);
    }
    view! {
        <nav class="crumb" aria-label="面包屑"><a href="#/">"数据集目录"</a>" / 判定规则"</nav>
        <h1 class="detail-title">"判定规则：每条结论的出处"</h1>
        <p class="lede">
            "这里列出全部检查项、阈值、命中数和它在排序里的权重。"
            "目录里任何一条，都能在这张表里找到它命中了哪些检查项。"
        </p>
        <p class="verify"><a class="btn" href="#/">"← 回目录"</a></p>
        {checks_section(&data.checks, total_checked, shown)}
        <section class="panel boundary" aria-label="边界声明">
            <h2>"这份报告不声称什么"</h2>
            <p class="explain">
                "尺子的边界和尺子本身一样重要。下面四条是我们刻意不做的事——"
                "看目录时请连这几条一起看，别把体检结论当成担保。"
            </p>
            <dl class="boundary-list">
                {boundary_notice().iter().map(|(title, detail)| view! {
                    <div class="boundary-item">
                        <dt>{title.to_string()}</dt>
                        <dd>{detail.to_string()}</dd>
                    </div>
                }).collect_view()}
            </dl>
        </section>
    }
}

/// 部门索引 `#/depts`：首页只放前 12 个部门，这里放全量部门表。
/// 数字全部来自 `byDept`（覆盖全量），榜单条目仍只列前 500 名。
///
/// 2,500 张卡片一次铺开，手机上要滑好几分钟才能找到一个部门；分页只控制
/// **渲染多少张**，排序和「共 N 个部门」仍是全量——分页不改口径，只改一屏放几行。
pub(crate) fn depts_index(
    data: Data,
    route: RwSignal<Route>,
    page: RwSignal<usize>,
    dept_page: RwSignal<usize>,
) -> impl IntoView {
    let by_dept = data.summary.by_dept.clone();
    let mut names: Vec<String> = by_dept.keys().cloned().collect();
    names.sort_by(|a, b| {
        let sa = by_dept.get(a).map(|v| v.stopped).unwrap_or(0);
        let sb = by_dept.get(b).map(|v| v.stopped).unwrap_or(0);
        sb.cmp(&sa).then(a.cmp(b))
    });
    let count = names.len();
    view! {
        <nav class="crumb" aria-label="面包屑"><a href="#/">"数据集目录"</a>" / 全部部门"</nav>
        <h1 class="detail-title">"全部部门"</h1>
        <p class="lede">
            "共 "{fmt_num(count as u64)}" 个部门，按停更数据集数量排序。"
            "点部门看它的全量体检数字——这里统计覆盖全部数据集，不只是榜上前 500 名。"
        </p>
        <p class="verify"><a class="btn" href="#/">"← 回目录"</a></p>
        {move || {
            let cur = pager::clamp_page(page.get(), count);
            let (_, here) = pager::slice(&names, cur);
            let cards = here
                .iter()
                .map(|name| {
                    let d = by_dept.get(name).cloned();
                    let href = format!("#/dept/{}", urlencoding(name));
                    let pick = name.clone();
                    let label = name.clone();
                    let meta = d
                        .map(|v| {
                            format!(
                                "{} 个数据集 · 停更 {} · 字段对不上 {}",
                                v.n, v.stopped, v.mismatch
                            )
                        })
                        .unwrap_or_default();
                    view! {
                        <a class="deptcard" href=href on:click=move |_| {
                            // 换部门从第一页看起：接着上一个部门的页码，会让人以为点错了。
                            dept_page.set(1);
                            route.set(Route::Dept(pick.clone()));
                        }>
                            <div class="dname">{label}</div>
                            <div class="dmeta">{meta}</div>
                        </a>
                    }
                })
                .collect_view();
            view! {
                <div class="deptgrid" id="board">{cards}</div>
                {pager_nav(count, cur, page, "board", "部门分页", "dp")}
            }
        }}
    }
    .into_any()
}

/// 部门页：全量数字来自 `byDept`（覆盖全部部门），列表只能列出**榜上前 500 名**里的那几条。
///
/// 两个数不是一回事，必须在页面上说清：N 是全量，M 是榜上能看到的。
/// 没进榜不等于没问题——榜单只发布前 500 名。上一轮「部门卡点进去只剩 1 条」
/// 就是没说这句话，被读成「藏了 268 条」。
pub(crate) fn dept_view(
    data: Data,
    name: &str,
    route: RwSignal<Route>,
    page: RwSignal<usize>,
) -> impl IntoView {
    let Some(d) = data.summary.by_dept.get(name).cloned() else {
        return view! {
            <nav class="crumb" aria-label="面包屑">
                <a href="#/" on:click=move |_| route.set(Route::List)>"数据集目录"</a>" / 部门"
            </nav>
            <section class="panel">
                <h1 class="detail-title">"找不到这个部门"</h1>
                <p class="hint">"部门名要和数据集登记的一致。回目录用下拉框选，链接一定对。"</p>
                <p class="verify"><a class="btn" href="#/">"← 回目录"</a></p>
            </section>
        }
        .into_any();
    };

    // 停更数量的名次：并列时按部门名定先后，写清楚，免得被当成「并列第 3」
    let mut order: Vec<(&String, u64)> = data
        .summary
        .by_dept
        .iter()
        .map(|(k, v)| (k, v.stopped))
        .collect();
    order.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    let total_depts = order.len();
    let rank = order
        .iter()
        .position(|(k, _)| k.as_str() == name)
        .map(|i| i + 1)
        .unwrap_or(0);

    // 榜上属于这个部门的行。保留全局名次，行首数字要和榜单一致。
    let listed: Vec<(usize, Row)> = data
        .datasets
        .iter()
        .cloned()
        .enumerate()
        .filter(|(_, r)| r.dept == name)
        .collect();
    let shown = listed.len();
    let audited = data.summary.audited;
    let share = if audited == 0 {
        String::new()
    } else {
        format!("{:.2}%", d.n as f64 / audited as f64 * 100.0)
    };
    let pct = |a: u64| {
        if d.n == 0 {
            String::new()
        } else {
            format!("{:.1}%", a as f64 / d.n as f64 * 100.0)
        }
    };
    let empty_avg = d
        .empty_avg
        .map(|v| format!("{:.1}%", v * 100.0))
        .unwrap_or_else(|| "无样例".to_string());
    let dept_href = format!("#/?dept={}", urlencoding(name));
    let hidden = d.n.saturating_sub(shown as u64);

    view! {
        <nav class="crumb" aria-label="面包屑">
            <a href="#/" on:click=move |_| route.set(Route::List)>"数据集目录"</a>" / 部门"
        </nav>
        <h1 class="detail-title">{name.to_string()}</h1>
        <p class="kicker">
            "该部门共 "{fmt_num(d.n)}" 个数据集，占全量 "{share}" · 体检于 "
            <span class="nw">{data.generated_at.clone()}</span>
        </p>

        <section class="stats">
            <div class="stat bad">
                <div class="num">{fmt_num(d.stopped)}</div>
                <div class="lbl">{format!("标了停更（占部门内 {}）", pct(d.stopped))}</div>
            </div>
            <div class="stat warn">
                <div class="num">{fmt_num(d.mismatch)}</div>
                <div class="lbl">{format!("声明列数与实际不符（占 {}）", pct(d.mismatch))}</div>
            </div>
            <div class="stat">
                <div class="num">{empty_avg}</div>
                <div class="lbl">"样例级平均空值率"</div>
            </div>
            <div class="stat">
                <div class="num">{fmt_num(rank as u64)}</div>
                <div class="lbl">{format!("停更数量（共 {} 个部门）", fmt_num(total_depts as u64))}</div>
            </div>
        </section>

        <p class="filter-note">
            "这些是全量统计（"{fmt_num(audited)}" 个数据集都查过）。下面只列"
            <b>"榜上前 500 名"</b>"里属于这个部门的 "<b>{shown.to_string()}</b>" 条；"
            {(!name.is_empty() && hidden > 0).then(|| format!(
                "另外 {hidden} 条未列入——目录只发布前 500 条，未列入不代表没问题，只代表事实标记没排进前 500。"
            ))}
            " 标记相同时按部门名定先后。"
        </p>

        {if shown == 0 {
            view! {
                <section class="panel">
                    <h2>"这个部门的目录条目"</h2>
                    <p class="hint">
                        "该部门的 "{fmt_num(d.n)}" 个数据集都不在前 500 名内，所以这里没有可列的条目。"
                        "这不等于它们没问题：目录只发布前 500 条。"
                    </p>
                    <p class="verify"><a class="btn" href="#/">"← 回目录"</a></p>
                </section>
            }
            .into_any()
        } else {
            view! {
                // 一个部门最多能占几十条榜上行（慈溪市 43 条），整段铺开在手机上
                // 要滑很久才见到页脚；和榜单、部门索引共用同一套分页。
                {move || {
                    let cur = pager::clamp_page(page.get(), shown);
                    let (_, here) = pager::slice(&listed, cur);
                    let rows_view = here
                        .iter()
                        .map(|(i, r)| row_view(*i, r.clone(), route))
                        .collect_view();
                    view! {
                        <section class="board" id="board">
                            <h2 class="section">"榜上前 500 名里的这个部门"</h2>
                            {rows_view}
                        </section>
                        {pager_nav(shown, cur, page, "board", "部门目录分页", "gp")}
                    }
                }}
                <p class="verify">
                    <a class="btn" href=dept_href.clone()>"在目录里只看这 "{shown.to_string()}" 条"</a>
                    <a class="btn" href="#/">"← 回目录"</a>
                </p>
            }
            .into_any()
        }}
        <p class="hint">
            "平均空值率只统计拿到样例的数据集（每份 5 行左右），拿不到样例的记作「无样例」，不是 0。"
        </p>
    }
    .into_any()
}
