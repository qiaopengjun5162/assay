//! 概览图与判定规则，以及部门索引 / 部门页。

use crate::charts::{self, Bar};
use crate::model::{Data, Row};
use crate::shell::{
    boundary_notice, checks_section, fmt_num, pager_nav, row_view, urlencoding, Route,
};
use crate::ui::breadcrumb::Breadcrumb;
use crate::ui::copy::dashboard as text;
use crate::ui::kpi::{self, KpiBar, KpiRow, KpiValue, Tier};
use crate::ui::table;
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
        "-1" => Some(text::CYCLE_NEVER),
        "999" => Some(text::CYCLE_LONG_STOPPED),
        "1" => Some(text::CYCLE_DAILY),
        "6" => Some(text::CYCLE_WEEKLY),
        "30" => Some(text::CYCLE_MONTHLY),
        "365" => Some(text::CYCLE_YEARLY),
        _ => None,
    };
    match human {
        Some(h) => text::cycle_with_code(h, key),
        None => key.to_string(),
    }
}

/// 环形图分段数上限：多于 6 类时后面的归到「其他」，避免屏幕上出现彩虹。
///
/// 颜色不在这里定：扇区拿 `class="slice s1..s6"`，由 `charts/donut.css` 映射到
/// `--chart-*` 令牌。写死 hex 的话，深色模式下这六个色会亮得刺眼，而 CSS 里
/// 根本看不到有人在用它们。
const SLICE_CLASSES: usize = 6;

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
    if cycles.len() > SLICE_CLASSES {
        let rest: u64 = cycles[SLICE_CLASSES..].iter().map(|(_, v)| *v).sum();
        cycles.truncate(SLICE_CLASSES);
        cycles.push((text::CYCLE_OTHER.to_string(), rest));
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
                format!("s{}", i % SLICE_CLASSES + 1),
                s.label.clone(),
                kpi::percent_text(s.pct),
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
        <section class="dash" aria-label=text::REGION_LABEL>
            <div class="dash-head">
                <h2>{text::TITLE}</h2>
                <p class="hint">{text::LEDE}</p>
            </div>
            <div class="dashgrid">
                <div class="dcard">
                    <h3>{text::CARD_CYCLE}</h3>
                    <div class="donut-row">
                        <svg class="donut" viewBox="0 0 120 120" role="img" aria-label=text::CARD_CYCLE_LABEL>
                            {cycle_arcs.into_iter().enumerate().map(|(i, d)| view! {
                                <path d=d class=format!("slice s{}", i % SLICE_CLASSES + 1) />
                            }).collect_view()}
                            <text x="60" y="56" text-anchor="middle" class="donut-num">{fmt_num(data.summary.audited)}</text>
                            <text x="60" y="70" text-anchor="middle" class="donut-cap">{text::DONUT_UNIT}</text>
                        </svg>
                        <ul class="legend">
                            {cycle_legend.into_iter().map(|(cls, label, pct)| view! {
                                <li><span class=format!("sw {cls}")></span>{label}" "{pct}</li>
                            }).collect_view()}
                        </ul>
                    </div>
                </div>

                <div class="dcard">
                    <h3>{text::CARD_MISMATCH}</h3>
                    <p class="dsub">{text::MISMATCH_DEN_PRE}{fmt_num(data.summary.audited)}{text::MISMATCH_DEN_MID}{data.datasets.len()}{text::MISMATCH_DEN_SUF}</p>
                    <div class="bars">
                        {mism_bars.into_iter().map(|b: Bar| {
                            let w = charts::bar_pct(b.value, mism_max);
                            view! {
                                <div class="bar-row">
                                    <span class="bar-label">{b.label}</span>
                                    <div class="bar-track"><div class="bar-fill" style=format!("width:{w:.1}%")></div></div>
                                    <span class="bar-num">{fmt_num(b.value)}</span>
                                </div>
                            }
                        }).collect_view()}
                    </div>
                </div>

                <div class="dcard">
                    <h3>{text::CARD_DEPT}</h3>
                    <p class="dsub">{text::CARD_DEPT_SUB}</p>
                    <div class="bars">
                        {dept_bars.into_iter().map(|b: Bar| {
                            let w = charts::bar_pct(b.value, dept_max);
                            let picked = b.label.clone();
                            let title = b.label.clone();
                            let shown = b.label.clone();
                            view! {
                                <button class="bar-row bar-link" on:click=move |_| route.set(Route::Dept(picked.clone()))>
                                    <span class="bar-label" title=title>{shown}</span>
                                    <div class="bar-track"><div class="bar-fill" style=format!("width:{w:.1}%")></div></div>
                                    <span class="bar-num">{fmt_num(b.value)}</span>
                                </button>
                            }
                        }).collect_view()}
                    </div>
                </div>

                <div class="dcard">
                    <h3>{text::CARD_LAG}</h3>
                    <p class="dsub">{text::LAG_DEN_PRE}{data.datasets.len()}{text::LAG_DEN_SUF}</p>
                    <div class="bars hist">
                        {lag_bars.into_iter().map(|b: Bar| {
                            let w = charts::bar_pct(b.value, lag_max);
                            view! {
                                <div class="bar-row">
                                    <span class="bar-label">{b.label}</span>
                                    <div class="bar-track"><div class="bar-fill" style=format!("width:{w:.1}%")></div></div>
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
pub(crate) fn checks_page(data: Data, route: RwSignal<Route>) -> impl IntoView {
    let total_checked = data.checks.first().map(|c| c.of).unwrap_or(0);
    let shown = data.datasets.len();
    // 从榜单的小标签点进来时，`?hl=<id>` 指名要看哪一条。滚过去，
    // 让「这条结论的阈值哪来的」一步到位——不滚的话读者得自己在十行里找。
    if let Some(hl) = crate::shell::highlight_id(&crate::shell::hash_query_string()) {
        crate::shell::scroll_to_rule(&hl);
    }
    view! {
        <Breadcrumb route=route />
        <h1 class="detail-title">{text::CHECKS_TITLE}</h1>
        <p class="lede">
            {text::CHECKS_LEDE_A}
            {text::CHECKS_LEDE_B}
        </p>
        <p class="verify"><a class="btn" href="#/">{text::BACK_CATALOG}</a></p>
        {checks_section(&data.checks, total_checked, shown)}
        <section class="panel boundary" aria-label=text::BOUNDARY_LABEL>
            <h2>{text::BOUNDARY_TITLE}</h2>
            <p class="explain">
                {text::BOUNDARY_LEDE_A}
                {text::BOUNDARY_LEDE_B}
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
            let cards = here
                .iter()
                .map(|name| {
                    let d = by_dept.get(name).cloned();
                    let href = format!("#/dept/{}", urlencoding(name));
                    let pick = name.clone();
                    let label = name.clone();
                    let meta = d
                        .map(|v| {
                            text::dept_card_meta(v.n, v.stopped, v.mismatch)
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
                {pager_nav(count, cur, page, "board", text::PAGER_DEPTS, "dp")}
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
            <Breadcrumb route=route />
            <section class="panel">
                <h1 class="detail-title">{text::DEPT_MISSING}</h1>
                <p class="hint">{text::DEPT_MISSING_HINT}</p>
                <p class="verify"><a class="btn" href="#/">{text::BACK_CATALOG}</a></p>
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
    // 两个百分比都走 ui::kpi：份额两位小数（份额常常不到 1%），部门内占比一位，
    // 分母为 0 一律印 `—` 而不是 `0.0%`。
    let share = kpi::share_text(d.n as f64, audited as f64);
    // `d.n` 先取成局部量：闭包要活到 `'static`（view 宏），借一个临时引用不行。
    let dept_n = d.n;
    let pct = move |a: u64| kpi::pct_text(kpi::ratio(a as f64, dept_n as f64));
    let dept_href = format!("#/?dept={}", urlencoding(name));
    let hidden = d.n.saturating_sub(shown as u64);

    view! {
        <Breadcrumb route=route />
        <h1 class="detail-title">{name.to_string()}</h1>
        <p class="kicker">
            {text::DEPT_HEAD_PRE}{fmt_num(d.n)}{text::DEPT_HEAD_MID}{share}{text::DEPT_HEAD_SUF}
            <span class="nw">{data.generated_at.clone()}</span>
        </p>

        {/* 与首页同一套语义：红只给「声明与实际不符」，停更降为琥珀。

            两格都挂条件：值为 0 时是「这条没问题」，保持中性不染色。部门页
            尤其明显——宁波这类部门不符数就是 0，写死 class 只会把 0 染成红。
            分档、缺值、标签全部由 `ui::kpi` 决定，这里只给数。 */}
        <KpiRow>
            <KpiBar
                value=KpiValue::Count(d.stopped)
                label=text::kpi_stopped(&pct(d.stopped))
                hint=None
                tier=Tier::for_count(d.stopped)
            />
            <KpiBar
                value=KpiValue::Count(d.mismatch)
                label=text::kpi_mismatch(&pct(d.mismatch))
                hint=None
                tier=Tier::for_mismatch(d.mismatch, true)
            />
            // 没有样例时印 `—`，标签自己说清原因：部门里一条样例都没有，是「没测」。
            <KpiBar
                value=KpiValue::Percent(d.empty_avg)
                label=text::KPI_EMPTY_AVG
                hint=Some(text::KPI_NO_PREVIEW.to_string())
            />
            <KpiBar
                value=KpiValue::Count(rank as u64)
                label=text::kpi_rank(&fmt_num(total_depts as u64))
                hint=None
            />
        </KpiRow>

        <p class="filter-note">
            {text::SCOPE_PRE}{fmt_num(audited)}{text::SCOPE_MID}
            <b>{text::SCOPE_TOP}</b>{text::SCOPE_HOLD}<b>{shown.to_string()}</b>{text::SCOPE_TAIL}
            {(!name.is_empty() && hidden > 0).then(|| text::scope_hidden(hidden))}
            {text::SCOPE_ORDER}
        </p>

        {if shown == 0 {
            view! {
                <section class="panel">
                    <h2>{text::EMPTY_TITLE}</h2>
                    <p class="hint">
                        {text::EMPTY_PRE}{fmt_num(d.n)}{text::EMPTY_MID}
                        {text::EMPTY_SUF}
                    </p>
                    <p class="verify"><a class="btn" href="#/">{text::BACK_CATALOG}</a></p>
                </section>
            }
            .into_any()
        } else {
            view! {
                // 一个部门最多能占几十条榜上行（慈溪市 43 条），整段铺开在手机上
                // 要滑很久才见到页脚；和榜单、部门索引共用同一套分页。
                {move || {
                    let cur = table::clamp_page(page.get(), shown);
                    let (_, here) = table::slice(&listed, cur);
                    let rows_view = here
                        .iter()
                        .map(|(i, r)| row_view(*i, r.clone(), route, ""))
                        .collect_view();
                    view! {
                        <section class="board" id="board">
                            <h2 class="section">{text::LIST_TITLE}</h2>
                            {rows_view}
                        </section>
                        {pager_nav(shown, cur, page, "board", text::PAGER_DEPT_LIST, "gp")}
                    }
                }}
                <p class="verify">
                    <a class="btn" href=dept_href.clone()>{text::LIST_FILTER_PRE}{shown.to_string()}{text::LIST_FILTER_SUF}</a>
                    <a class="btn" href="#/">{text::BACK_CATALOG}</a>
                </p>
            }
            .into_any()
        }}
        <p class="hint">
            {text::EMPTY_AVG_NOTE}
        </p>
    }
    .into_any()
}
