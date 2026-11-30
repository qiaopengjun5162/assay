//! 榜单主页 `#/`：筛选、排序、概览图、分页与首屏导语。

use crate::dashboard::Dashboard;
use crate::model::{Data, Row};
use crate::pager;
use crate::shell::checks_section;
use crate::shell::{
    fmt_num, hash_query, pager_nav, row_view, scroll_to_evidence, urlencoding, Route,
};
use crate::spark;
use leptos::prelude::*;

pub(crate) fn list_view(
    data: Data,
    route: RwSignal<Route>,
    page: RwSignal<usize>,
) -> impl IntoView {
    let search = RwSignal::new(String::new());
    // 详情页点部门标签会带 `#/?dept=…` 过来，初次进入就按它筛好
    let dept = RwSignal::new(hash_query("dept"));
    let sort = RwSignal::new("score".to_string());
    let only_stopped = RwSignal::new(false);
    let only_empty = RwSignal::new(false);
    let only_mismatch = RwSignal::new(false);

    let mut depts: Vec<String> = data
        .datasets
        .iter()
        .map(|r| r.dept.clone())
        .filter(|d| !d.is_empty())
        .collect();
    depts.sort();
    depts.dedup();

    let s = data.summary.clone();
    // 部门全量条数：筛完只显示榜上那几条，得能说清「其余不在前 500 名里」
    let by_dept = data.summary.by_dept.clone();
    let rows = RwSignal::new(data.datasets.clone());

    // 首屏「最离谱的一条」：声明了列、但实际给的列数远多于声明。
    // 声明 0 列的（字段清单根本没填）是另一种毛病，这里排掉，免得被说成挑刺。
    let exhibit = data
        .datasets
        .iter()
        .filter(|r| r.declared_cols > 0 && r.sample_cols > r.declared_cols)
        .max_by_key(|r| r.sample_cols - r.declared_cols)
        .cloned();

    // 首屏那句话必须和下面的卡片同源；纯函数实现见 hero_claim_text，可被单测锁住。
    let hero_claim: String = hero_claim_text(exhibit.as_ref());

    let exhibit_view = exhibit.map(|e| {
        let id = e.id.clone();
        let cta_id = e.id.clone();
        view! {
            <section class="exhibit">
                <div class="exhibit-head">
                    <span class="tag">"最离谱的一条"</span>
                    <span class="exhibit-dept">{e.dept.clone()}</span>
                </div>
                <h2>{e.name.clone()}</h2>
                <div class="vs">
                    <div class="vs-col">
                        <div class="vs-h">"页面上写着"</div>
                        <div class="vs-num">{e.declared_cols}" 个字段"</div>
                    </div>
                    <div class="vs-arrow">"→"</div>
                    <div class="vs-col bad">
                        <div class="vs-h">"实际给到"</div>
                        <div class="vs-num">{e.sample_cols}" 列"</div>
                        {(e.all_empty_cols > 0).then(|| view! {
                            <div class="vs-note">"其中 "{e.all_empty_cols}" 列整列是空的"</div>
                        })}
                    </div>
                </div>
                <div class="exhibit-actions">
                    <a class="btn btn-primary" href=format!("#/detail/{}", urlencoding(&id))
                       on:click=move |_| {
                           route.set(Route::Detail(id.clone()));
                           scroll_to_evidence();
                       }>"点这里，现场验一条 →"</a>
                    <a class="exhibit-link" href=format!("#/detail/{}", urlencoding(&cta_id))
                       on:click=move |_| { route.set(Route::Detail(cta_id.clone())); }>
                        "或先看完整分析"
                    </a>
                </div>
            </section>
        }
    });

    // 部门维度：按停更数量排，取前 12
    let mut dept_top: Vec<(String, crate::model::DeptRow)> = s
        .by_dept
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    dept_top.sort_by(|a, b| b.1.stopped.cmp(&a.1.stopped).then(b.1.n.cmp(&a.1.n)));
    dept_top.truncate(12);

    // 检查项清单：把「尺子」印在榜下面。
    //
    // 文字与命中数全部来自 data.json 的 `checks`（由 core 的 `checks.rs` 发布），
    // 前端不自己写一份文案——写一份就是下一条要分叉的口径。
    // 分母是 `c.of`（全量 24,322），不是榜单展示的行数，两个数必须各自说清。
    let total_checked = data.checks.first().map(|c| c.of).unwrap_or(0);
    let checks_view = (!data.checks.is_empty())
        .then(|| checks_section(&data.checks, total_checked, rows.get().len()));

    // 跑批历史：只画原始计数。
    //
    // 一个点不画线——单点连不成趋势，画成一小段横线会被读成「稳定」。
    // 零个点整块不渲染：空白图例比没有图更糟。
    let history_view = {
        let pts = data.history.clone();
        (!pts.is_empty()).then(|| {
            if pts.len() < 2 {
                let p = &pts[0];
                return view! {
                    <section class="history">
                        <h2>"指标在变好还是变坏"</h2>
                        <p class="hint">
                            {format!(
                                "本周（{}）已记下第一条：滞后 > 90 天 {} 个、字段对不上 {} 个、整列全空 {} 个。周度巡检每周自动追加一条，攒够两条这里就会长出趋势线——每一条都是真实跑批，不会补点凑数。",
                                p.date,
                                fmt_num(p.lag_over90),
                                fmt_num(p.mismatch),
                                fmt_num(p.all_empty),
                            )}
                        </p>
                    </section>
                }
                .into_any();
            }

            let first = pts.first().map(|p| p.date.clone()).unwrap_or_default();
            let last = pts.last().map(|p| p.date.clone()).unwrap_or_default();
            let lag: Vec<f64> = pts
                .iter()
                .map(|p| {
                    if p.audited > 0 {
                        p.lag_over90 as f64 / p.audited as f64 * 100.0
                    } else {
                        0.0
                    }
                })
                .collect();
            let mism: Vec<f64> = pts.iter().map(|p| p.mismatch as f64).collect();
            let empty: Vec<f64> = pts.iter().map(|p| p.all_empty as f64).collect();

            let cards: Vec<(String, String, String, String)> = [
                ("超过 90 天未更新", &lag, " 个百分点", true),
                ("声明列数与实际不符", &mism, " 个", false),
                ("存在整列全空", &empty, " 个", false),
            ]
            .into_iter()
            .map(|(label, values, unit, is_ratio)| {
                let cur = *values.last().unwrap_or(&0.0);
                let prev = *values.get(values.len().saturating_sub(2)).unwrap_or(&0.0);
                let shown = if is_ratio {
                    format!("{cur:.1}%")
                } else {
                    fmt_num(cur as u64)
                };
                (
                    label.to_string(),
                    shown,
                    spark::trend(cur, prev, unit),
                    spark::path(values, 240.0, 44.0, 4.0),
                )
            })
            .collect();

            view! {
                <section class="history">
                    <h2>"指标在变好还是变坏"</h2>
                    <p class="hint">
                        {format!(
                            "每次跑批记一条，只记原始计数——问题分随权重变，分数进不了这条线。{first} → {last}，共 {} 次跑批。",
                            pts.len()
                        )}
                    </p>
                    <div class="sparkgrid">
                        {cards
                            .into_iter()
                            .map(|(label, shown, trend, d)| {
                                view! {
                                    <div class="spark">
                                        <div class="spark-h">{label}</div>
                                        <div class="spark-num">{shown}</div>
                                        <svg viewBox="0 0 240 44" preserveAspectRatio="none">
                                            <path d=d fill="none" stroke="currentColor" stroke-width="1.6" />
                                        </svg>
                                        <div class="spark-trend">{trend}</div>
                                    </div>
                                }
                            })
                            .collect_view()}
                    </div>
                </section>
            }
            .into_any()
        })
    };

    let filtered = move || {
        let q = search.get().to_lowercase();
        let dd = dept.get();
        let mut v: Vec<Row> = rows
            .get()
            .into_iter()
            .filter(|r| {
                q.is_empty()
                    || r.name.to_lowercase().contains(&q)
                    || r.dept.to_lowercase().contains(&q)
            })
            .filter(|r| dd.is_empty() || r.dept == dd)
            .filter(|r| !only_stopped.get() || r.stopped())
            .filter(|r| !only_empty.get() || r.empty_rate > crate::constants::EMPTY_RATE_HIGH)
            .filter(|r| !only_mismatch.get() || r.schema_kind.contains("不一致"))
            .collect();
        crate::sort::sort_rows(&mut v, sort.get().as_str());
        v
    };

    view! {
        <section class="hero">
            <p class="kicker">
                "浙江 · "{fmt_num(s.audited)}" 个数据集全查（"{fmt_num(s.with_preview)}" 个拿到样例）· 体检于 "
                <span class="nw">{data.generated_at.clone()}</span>
            </p>
            <h1>"政府开放数据「货不对板」榜"</h1>
            <p class="lede">
                {hero_claim}
                "有问题的排成榜，每条结论你都能自己验——不用信我。"
            </p>
        </section>
        {exhibit_view}

        <section class="stats">
            <div class="stat"><div class="num">{fmt_num(s.audited)}</div><div class="lbl">"纳入体检的数据集"</div></div>
            <div class="stat bad"><div class="num">{format!("{:.1}%", if s.audited > 0 { s.lag_over90_days as f64 / s.audited as f64 * 100.0 } else { 0.0 })}</div>
                <div class="lbl">{format!("超过 90 天未更新（{} 个）", fmt_num(s.lag_over90_days))}</div></div>
            <div class="stat bad"><div class="num">{fmt_num(s.empty_rate_over30)}</div><div class="lbl">"样例空值率 > 30%"</div></div>
            <div class="stat bad"><div class="num">{fmt_num(s.all_empty_column_datasets)}</div><div class="lbl">"存在整列为空"</div></div>
            <div class="stat warn"><div class="num">{fmt_num(s.schema_mismatch)}</div><div class="lbl">"声明列数与实际不符"</div></div>
            <div class="stat"><div class="num">{format!("{:.1}%", s.empty_rate_mean.unwrap_or(0.0) * 100.0)}</div><div class="lbl">"样例级平均空值率"</div></div>
            <div class="stat"><div class="num">{fmt_num(s.stopped_update)}</div><div class="lbl">"标注停更"</div></div>
            <div class="stat"><div class="num">{s.lag_median_days.unwrap_or(0)}</div><div class="lbl">"更新滞后中位数（天）"</div></div>
        </section>
        <p class="coverage">
            "榜上 "<b>{s.evidence_count}</b>" 条全部有证据包（点开就能自己重算哈希）· 其中 "
            <b>{s.proof_count}</b>" 条有机器证明 · AI 解读 "<b>{s.explain_count}</b>" 条"
            <span class="hint">"（剩下那些是平台只给了表头、没有数据行，没有可证的命题）"</span>
        </p>

        <Dashboard data=data.clone() route=route />

        <ol class="howto">
            <li><b>"① 看榜"</b>"按问题分排序，左边带红条的是停更或字段对不上的。"</li>
            <li><b>"② 点开一条"</b>"六维体检、具体哪几列对不上、AI 解读，都在同一页。"</li>
            <li><b>"③ 自己验"</b>"点按钮当场重算 SHA-256；也可以把命令复制到自己终端跑。"</li>
        </ol>

        {history_view}

        <section class="deptboard">
            <h2>"问题最多的部门"</h2>
            <p class="hint">"按「停更数据集数量」排序，取前 12 个部门。点进去看这个部门的体检结论。平均空值率来自样例（每份 5 行左右），只作参考。"</p>
            <div class="deptgrid">
                {dept_top.into_iter().map(|(name, d)| {
                    let href = format!("#/dept/{}", urlencoding(&name));
                    let pick = name.clone();
                    view! {
                    <a class="deptcard" href=href on:click=move |_| { route.set(Route::Dept(pick.clone())); }>
                        <div class="dname">{name}</div>
                        <div class="dmeta">{format!(
                            "{} 个数据集 · 停更 {} · 字段对不上 {} · 平均空值率 {}",
                            d.n,
                            d.stopped,
                            d.mismatch,
                            d.empty_avg
                                .map(|v| format!("{:.1}%", v * 100.0))
                                .unwrap_or_else(|| "无样例".to_string())
                        )}</div>
                    </a>
                }}).collect_view()}
            </div>
        </section>

        <section class="filters" aria-label="筛选与排序">
            <input class="search" type="search" placeholder="搜索数据集名称或部门…" aria-label="搜索数据集名称或部门"
                prop:value=move || search.get()
                on:input=move |e| { search.set(event_target_value(&e)); page.set(1); } />
            <select aria-label="按部门筛选" on:change=move |e| { dept.set(event_target_value(&e)); page.set(1); }>
                <option value="" selected=move || dept.get().is_empty()>"全部部门"</option>
                {depts.into_iter().map(|d| {
                    let val = d.clone();
                    let label = d.clone();
                    // 用 option 的 selected 而不是 select 的 value：
                    // `#/?dept=…` 进来时 options 还没渲染，prop:value 会被吞掉，
                    // 结果列表筛好了、下拉却显示「全部部门」。
                    view! {
                        <option value=val.clone() selected=move || dept.get() == val>{label}</option>
                    }
                }).collect_view()}
            </select>
            <select aria-label="排序方式" on:change=move |e| { sort.set(event_target_value(&e)); page.set(1); }>
                <option value="score" selected=move || sort.get() == "score">"按问题分"</option>
                <option value="empty" selected=move || sort.get() == "empty">"按空值率"</option>
                <option value="lag" selected=move || sort.get() == "lag">"按停更时长"</option>
            </select>
            <label class="check"><input type="checkbox" on:change=move |e| { only_stopped.set(event_target_checked(&e)); page.set(1); } />"只看停更"</label>
            <label class="check"><input type="checkbox" on:change=move |e| { only_empty.set(event_target_checked(&e)); page.set(1); } />"空值 > 30%"</label>
            <label class="check"><input type="checkbox" on:change=move |e| { only_mismatch.set(event_target_checked(&e)); page.set(1); } />"字段对不上"</label>
        </section>

        {/* 任何筛选生效都报命中数：搜一个词只剩 5 条时，读者需要知道「是筛出来的，不是只有 5 条」。
            部门卡说的「这个部门有多少」是全量，榜单只放前 500 名，两个数不写清楚会被读成藏数据。 */}
        {move || {
            let q = search.get();
            let dd = dept.get();
            let any = !q.is_empty()
                || !dd.is_empty()
                || only_stopped.get()
                || only_empty.get()
                || only_mismatch.get();
            any.then(|| {
                let n = filtered().len();
                let listed = rows.get().len();
                let kw = if q.is_empty() {
                    String::new()
                } else {
                    format!(" · 关键词「{q}」")
                };
                // 部门全量 vs 榜上条数：用「只按部门筛」的数算隐藏条数，不受搜索词干扰
                let dept_detail = if dd.is_empty() {
                    None
                } else {
                    let total = by_dept.get(&dd).map(|v| v.n).unwrap_or(0);
                    let in_board = rows.get().iter().filter(|r| r.dept == dd).count() as u64;
                    let hidden = total.saturating_sub(in_board);
                    Some(format!(
                        " · 「{dd}」全量 {total} 个，其余 {hidden} 个不在前 {listed} 名内"
                    ))
                };
                view! {
                    <p class="filter-note">
                        "筛出 " <b>{n.to_string()}</b> " 条（榜上共 "{listed.to_string()}" 条）"
                        {kw}
                        {dept_detail}
                        " "
                        <button class="linkbtn" on:click=move |_| {
                            search.set(String::new());
                            dept.set(String::new());
                            only_stopped.set(false);
                            only_empty.set(false);
                            only_mismatch.set(false);
                            page.set(1);
                        }>"清除筛选"</button>
                    </p>
                }
            })
        }}

        {move || {
            // 一次算出「这页的行」和「页码条」：同一个筛选+排序结果，
            // 分两处各算一遍等于把 500 行排两次，还容易两处对不上。
            let all = filtered();
            let total = all.len();
            let cur = pager::clamp_page(page.get(), total);
            let (start, here) = pager::slice(&all, cur);
            // 序号是**全局名次**（start + i），不是页内序号：
            // 第 2 页要从 26 起，写成 1 就等于把榜重排了一遍。
            let rows_view = here
                .iter()
                .cloned()
                .enumerate()
                .map(|(i, r)| row_view(start + i, r, route))
                .collect_view();
            view! {
                <section class="board" id="board">{rows_view}</section>
                {pager_nav(total, cur, page, "board", "榜单分页", "p")}
            }
        }}
        {checks_view}
    }
}

/// 首屏导语：只讲这条 exhibit 真实支撑的字段，和下方卡片同源。
///
/// 早期这里写死「每年更新、两年没动」，但快照里 exhibit 这条的
/// `update_cycle` 是 `999`（平台语义=停更，被误译成"每年"）、`lag_days` 只有 35。
/// 现在停更走 `stopped()` 判定、滞后取真实 lag，缺 lag 就不提时效，绝不补假数
/// （不变量 9 + 不造假）。
fn hero_claim_text(exhibit: Option<&crate::model::Row>) -> String {
    match exhibit {
        Some(e) => {
            let mut parts = vec![format!(
                "页面上写着 {} 个字段，实际给你 {} 列",
                e.declared_cols, e.sample_cols
            )];
            if e.all_empty_cols > 0 {
                parts.push(format!("其中 {} 列整列是空的", e.all_empty_cols));
            }
            // '999'/'不更新' 这类码在平台语义里是停更，前端统一由 stopped() 判定；
            // 早期写死成「每年更新」是把 999 误译了，这里走同一处判定不重造口径。
            if e.stopped() {
                parts.push("平台标了停更".to_string());
            }
            if let Some(lag) = e.lag_days {
                if lag > 0 {
                    parts.push(format!("距上次更新 {lag} 天"));
                }
            }
            format!("{}。", parts.join("，"))
        }
        None => "有问题的开放数据集，我们排成了榜。".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 首屏导语必须和 exhibit 同源：无 lag 时绝不冒出「两年没动」这种编造的时效话。
    #[test]
    fn hero_claim_never_invents_staleness_without_lag() {
        let e = crate::model::Row {
            declared_cols: 7,
            sample_cols: 92,
            all_empty_cols: 46,
            lag_days: None,
            ..Default::default()
        };
        let text = hero_claim_text(Some(&e));
        assert!(text.contains("7 个字段"), "{text}");
        assert!(text.contains("92 列"), "{text}");
        assert!(text.contains("46 列整列是空的"), "{text}");
        assert!(!text.contains("更新"), "没有 lag 就不该提时效，{text}");
        assert!(!text.contains("两年"), "绝不补假时效，{text}");
    }

    // 真实 exhibit 的 update_cycle='999' 是平台停更码，绝不能误译成「每年更新」。
    #[test]
    fn hero_claim_reads_stopped_from_real_cycle_code() {
        let e = crate::model::Row {
            declared_cols: 7,
            sample_cols: 92,
            update_cycle: serde_json::json!("999"),
            lag_days: Some(35),
            ..Default::default()
        };
        let text = hero_claim_text(Some(&e));
        assert!(text.contains("平台标了停更"), "999 必须判停更，{text}");
        assert!(text.contains("距上次更新 35 天"), "{text}");
        assert!(!text.contains("每年更新"), "999 被误译，{text}");
        assert!(!text.contains("两年"), "lag 只有 35 天，{text}");
    }

    #[test]
    fn hero_claim_uses_real_lag_when_present() {
        let e = crate::model::Row {
            declared_cols: 3,
            sample_cols: 10,
            all_empty_cols: 0,
            lag_days: Some(123),
            ..Default::default()
        };
        let text = hero_claim_text(Some(&e));
        assert!(text.contains("距上次更新 123 天"), "{text}");
        assert!(!text.contains("整列是空的"), "0 列全空不该印，{text}");
    }

    #[test]
    fn hero_claim_handles_no_exhibit() {
        assert_eq!(hero_claim_text(None), "有问题的开放数据集，我们排成了榜。");
    }
}
