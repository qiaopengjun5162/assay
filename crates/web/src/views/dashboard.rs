//! 概览图与判定规则，以及部门索引。
//!
//! 部门页（`#/dept/<名>`）归 W048，实现落在 `views::dept`；部门索引（`#/depts`）归 W049。

use crate::charts::{self, Bar};
use crate::model::{Checklist, Data, Provenance};
use crate::shell::{boundary_notice, checks_section, fmt_num, Route};
use crate::ui::breadcrumb::Breadcrumb;
use crate::ui::copy::dashboard as text;
use crate::ui::kpi;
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

/// 环形图槽位数：前 `SLICE_CLASSES - 1` 个给真类别，最后一个**只**给「其他」。
///
/// 槽位数与槽位算法都取自 `charts::donut`（唯一实现），这里不另写一份取模——
/// 两处各写一次时，「其他」会安静地拿回第一个槽位，与首类同色。
///
/// 颜色不在这里定：扇区拿 `class="slice s1..s6"`，由 `charts/donut.css` 映射到
/// 令牌。写死 hex 的话，深色模式下这几个色会亮得刺眼，而 CSS 里根本看不到
/// 有人在用它们。
const SLICE_CLASSES: usize = charts::donut::SLOT_COUNT;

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
    // 环形图：更新周期分布。按计数降序取前 SLICE_CLASSES - 1 类，其余合并成「其他」。
    let mut cycles: Vec<(String, u64)> = data
        .summary
        .update_cycle
        .iter()
        .map(|(k, v)| (cycle_label(k), *v))
        .collect();
    cycles.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    // 真类别最多占前 SLICE_CLASSES - 1 个槽位，「其他」永远落在最后一个（中性灰）。
    // 早先这里是「截 6 再追加」：第 7 项取模回到 s1，与首类同色。
    if cycles.len() > SLICE_CLASSES - 1 {
        let rest: u64 = cycles[SLICE_CLASSES - 1..].iter().map(|(_, v)| *v).sum();
        cycles.truncate(SLICE_CLASSES - 1);
        cycles.push((text::CYCLE_OTHER.to_string(), rest));
    }
    let cycle_slices = charts::slices(&cycles);
    let cycle_bounds = charts::arc_bounds(&cycle_slices);
    // 带上原始下标：零长度段（计数为 0）没有可画的弧，会被滤掉；滤掉之后若重新
    // 从 0 编号，环上的颜色就会比图例整体错位一档。
    let cycle_arcs: Vec<(usize, String)> = cycle_slices
        .iter()
        .zip(cycle_bounds.iter())
        .enumerate()
        .filter_map(|(i, (_, (a, b)))| {
            let d = charts::donut_arc(60.0, 60.0, DONUT_R_OUT, DONUT_R_IN, *a, *b);
            (!d.is_empty()).then_some((i, d))
        })
        .collect();
    let cycle_legend: Vec<(String, String, String)> = cycle_slices
        .iter()
        .enumerate()
        .map(|(i, s)| {
            (
                format!("s{}", charts::donut::slot_of(i)),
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
                            {cycle_arcs.into_iter().map(|(i, d)| view! {
                                <path d=d class=format!("slice s{}", charts::donut::slot_of(i)) />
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
        {provenance_section(data.provenance.as_ref())}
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

/// 确权预检卡与合规自查表：批次级产物，原样照印。
///
/// 三条口径：
/// - 免责声明逐字印在每张表最前——「不构成结论」这句话只在 `provenance.rs` 写一次，
///   前端转述一遍就变成第二个版本；
/// - 每项都给「机器查到什么」+「要人看什么」，留白项不补结论；
/// - 缺这一档时明说「这批没生成清单」。整块消失会被读成「这批没问题」，
///   而真实情况往往是 `check` 还没跑到那一步。
fn provenance_section(p: Option<&Provenance>) -> impl IntoView {
    match p {
        None => view! {
            <section class="panel boundary" aria-label="确权与合规清单">
                <h2>"确权预检卡与合规自查表"</h2>
                <p class="explain">
                    "这批没生成清单——「check」还没跑到这一步，或这是一批老产物。"
                    "没有清单不等于没有问题。"
                </p>
            </section>
        }
        .into_any(),
        Some(p) => view! {
            <section class="panel boundary" aria-label="确权与合规清单">
                <h2>"确权预检卡与合规自查表"</h2>
                {checklist_view(&p.rights)}
                {checklist_view(&p.compliance)}
            </section>
        }
        .into_any(),
    }
}

fn checklist_view(list: &Checklist) -> impl IntoView {
    let title = list.title.clone();
    let disclaimer = list.disclaimer.clone();
    let items = list
        .items
        .iter()
        .map(|it| {
            let (class, label) = state_label(&it.state);
            view! {
                <div class="boundary-item" id=format!("prov-{}", it.id)>
                    <dt>{it.title.clone()}</dt>
                    <dd>
                        <span class=format!("chip {class}")>{label}</span>
                        " "
                        {it.fact.clone()}
                        <span class="prov-hint">" " {it.hint.clone()}</span>
                        {(!it.basis.is_empty()).then(|| view! {
                            <span class="prov-basis">" 依据链 " {it.basis.clone()}</span>
                        })}
                    </dd>
                </div>
            }
        })
        .collect_view();
    view! {
        <h3>{title}</h3>
        <p class="explain">{disclaimer}</p>
        <dl class="boundary-list" id=format!("prov-list-{}", list.id)>{items}</dl>
    }
}

/// 状态 → (色块类名, 人话)。文案与 `provenance.rs::CheckState::as_str` 同义，
/// 前端刻意不依赖 core，只能持一份副本；认不出的值落到「需人工判断」——
/// 宁可多留一项给人，也不要假装机器查过。
fn state_label(state: &str) -> (&'static str, &'static str) {
    match state {
        "checked" => ("ok", "已查"),
        "environment" => ("", "由环境保障"),
        _ => ("warn", "需人工判断"),
    }
}
