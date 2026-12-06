//! 单个部门页。
//!
//! 归 W048 所有。
//!
//! 这一页只回答一个问题：**这个部门的目录条目里，哪几条最不对劲**。
//! 顺序就是回答的顺序：抬头（是谁、多少条、哪批数据）→ 分布概览（问题集中在哪）
//! → 最差的几条（可点进详情）→ 口径声明（怎么读这几条，以及这里不做排名）
//! → 全部条目（想自己翻的话）。
//!
//! 三条刻意的取舍：
//!
//! 1. **先给上下文，再给条目**。「最差的几条」是在替读者挑一次；挑选一旦没有上下文，
//!    读者只能凭感觉相信它。分布放在它前面，读者先看到问题集中在空值上还是集中在
//!    停更上，再看到具体是哪几条。
//! 2. **没样例就说没拿到，不画空图**。平台只给表头时 `hasPreview == 0`，空值率是缺值；
//!    把它当 0 画进「空值 0%」那一档，读者会以为这些条目查过、而且干净。
//! 3. **不排名**。问题分只用于决定「先看哪几条」，第 1 条不比第 2 条更差一个名次；
//!    这句话写在页面自己的口径段里，不指望读者去别处找。
//!
//! 数字口径全在 `crates/core` 那边算好：这里只重排、只分档，不重算分数，也不再判一次
//! 停更。分布的分母是**榜上这一个部门的条目**，不是这个部门的全量——两个分母不同，
//! 页面上必须分开说，别让 N 和 M 混成一个。

use std::cmp::Ordering;
use std::collections::BTreeMap;

use crate::charts;
use crate::constants::EMPTY_RATE_HIGH;
use crate::model::{Data, Row};
use crate::shell::{fmt_num, pager_nav, row_view, urlencoding, Route};
use crate::ui::breadcrumb::Breadcrumb;
use crate::ui::copy::dept as text;
use crate::ui::kpi::{self, KpiBar, KpiRow, KpiValue, Tier};
use crate::ui::table;
use leptos::prelude::*;

/// 「最差的几条」最多列几条。
///
/// 为什么是 6：一行正文在手机上约 64px 高，六行正好一屏未滚的高度；给到十行以上，
/// 后面两段（口径、全部条目）会被顶到两三屏之外，而它们恰是最需要被读到的上下文。
/// 挑的是「先看哪几条」，不是「问题都在这里」——多出来的部分交给下面的完整列表。
const WORST_MAX: usize = 6;

/// 空值率分档的门槛（百分比）。第一档门槛就是判定用的 [`EMPTY_RATE_HIGH`]。
///
/// 为什么把档位挂在这个常量上而不是自己再挑一组整数：30% 是全站判「偏高」的那条线，
/// 分档若从 20% 划起，页面上就会出现「这一档算正常、规则却说命中」的对照错位。
/// 后两档取它的 2 倍、3 倍，是同一把尺子往深里走，不是三个新阈值。
const BAND_GATE: f64 = EMPTY_RATE_HIGH * 100.0;

/// 空值率落在哪一档。
///
/// [`EmptyBand::NoSample`] 必须独立于 [`EmptyBand::Zero`]：没有样例的那条，空值率是
/// **没测**，不是 0%。两档合一，读者看到「空值 0%：N 条」会以为它们都查过。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EmptyBand {
    /// 平台没给数据行，整条没测。
    NoSample,
    /// 有样例，样例里一个空格都没有。
    Zero,
    /// 0% < 空值率 < 门槛。左闭右开：正好等于门槛的那条落到下一档。
    UnderGate,
    /// 门槛 ≤ 空值率 < 2 × 门槛。
    Mid,
    /// 2 × 门槛 ≤ 空值率 < 3 × 门槛。
    High,
    /// ≥ 3 × 门槛。
    Over,
}

impl EmptyBand {
    /// 全部档位，**顺序即展示顺序**：从「没测」到「几乎全空」，顺着往下读就是
    /// 问题从轻到重的方向。
    pub(crate) const ALL: [EmptyBand; 6] = [
        EmptyBand::NoSample,
        EmptyBand::Zero,
        EmptyBand::UnderGate,
        EmptyBand::Mid,
        EmptyBand::High,
        EmptyBand::Over,
    ];

    /// 档位文案。档位只报事实，不带「好 / 差」这类评价词。
    pub(crate) fn label(self) -> &'static str {
        match self {
            EmptyBand::NoSample => text::BAND_NO_SAMPLE,
            EmptyBand::Zero => text::BAND_ZERO,
            EmptyBand::UnderGate => text::BAND_UNDER_GATE,
            EmptyBand::Mid => text::BAND_MID,
            EmptyBand::High => text::BAND_HIGH,
            EmptyBand::Over => text::BAND_OVER,
        }
    }
}

/// 一条数据集落在哪一档。
///
/// `has_preview != 1` 一律算没测（1 是「有」，别的值是脏数据），先判它再比空值率：
/// 反过来的话，缺值那条的空值率（`0.0`）会把它直接塞进「干净」那一档。
pub(crate) fn band_of(r: &Row) -> EmptyBand {
    if r.has_preview != 1 {
        return EmptyBand::NoSample;
    }
    let pct = r.empty_pct();
    if pct <= 0.0 {
        EmptyBand::Zero
    } else if pct < BAND_GATE {
        EmptyBand::UnderGate
    } else if pct < 2.0 * BAND_GATE {
        EmptyBand::Mid
    } else if pct < 3.0 * BAND_GATE {
        EmptyBand::High
    } else {
        EmptyBand::Over
    }
}

/// 空值率分布：每一档都出一条，**空的档也出**。
///
/// 缺档（只画有值的）看着干净，但读者分不清「这一档是 0 条」和「这一页没这一档」——
/// 后者会让人以为分档只有四档。计数之和恒等于入参条数，由单测钉住。
pub(crate) fn empty_bands(rows: &[Row]) -> Vec<(EmptyBand, usize)> {
    EmptyBand::ALL
        .iter()
        .map(|b| (*b, rows.iter().filter(|r| band_of(r) == *b).count()))
        .collect()
}

/// 更新周期构成：周期名 → 条数，按条数降序，同数按周期名定序。
///
/// 同数按名定序而不是保持出现顺序：出现顺序随产物行序漂，同一批数据两次打开会有
/// 两种画法，读者会以为数据变了。周期码值翻人话走 `Row::cycle_label`，
/// 前端不再写第二张码值表。
pub(crate) fn cycle_spread(rows: &[Row]) -> Vec<(String, usize)> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for r in rows {
        *counts.entry(r.cycle_label()).or_default() += 1;
    }
    let mut out: Vec<(String, usize)> = counts.into_iter().collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    out
}

/// 有样例的条数。分布与「最差的几条」都拿它当分母，缺值不算测过。
pub(crate) fn measured(rows: &[Row]) -> usize {
    rows.iter().filter(|r| r.has_preview == 1).count()
}

/// 「最差的几条」：只在有样例的条目里挑，按问题分降序，最多 `limit` 条。
///
/// 两个条件都不能省：
///
/// - **滤掉没样例的**：问题分由样例里的事实标记加权而来，没样例的那条分是 0 或残缺，
///   混进来会把它排到「没问题」的队伍里，而它恰恰是「没测」。
/// - **稳定排序**：`sort_by` 是稳定排序，同分保持调用方给的顺序（= 目录顺序），
///   同分时谁在前是可复现的，不由实现内部抖出来。
///
/// 返回带全局序号的 `(序号, 行)`：序号要和目录一致，读者按序号回去能对上。
pub(crate) fn worst(listed: &[(usize, Row)], limit: usize) -> Vec<(usize, Row)> {
    let mut picked: Vec<(usize, Row)> = listed
        .iter()
        .filter(|(_, r)| r.has_preview == 1)
        .cloned()
        .collect();
    picked.sort_by(|a, b| b.1.score.partial_cmp(&a.1.score).unwrap_or(Ordering::Equal));
    picked.truncate(limit);
    picked
}

/// 部门页：`#/dept/<部门名>`。
///
/// 全量数字（`n` / `stopped` / `mismatch` / `emptyAvg`）来自 `byDept`，覆盖这个部门的
/// 全部数据集；分布与条目只来自榜上那几条。两个分母不是一回事，页面上分开说。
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
                <h1 class="detail-title">{text::MISSING}</h1>
                <p class="hint">{text::MISSING_HINT}</p>
                <p class="verify"><a class="btn" href="#/">{text::BACK_CATALOG}</a></p>
            </section>
        }
        .into_any();
    };

    // 停更数量的名次：并列时按部门名定先后。它只说明这个部门在全站排到哪个位置，
    // 不是这一页的主语，所以只占抬头一格。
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

    // 榜上属于这个部门的行，带全局序号。序号不在本地重编成 1..N——读者点进详情
    // 再回来，靠的就是和目录一致的那个号。
    let listed: Vec<(usize, Row)> = data
        .datasets
        .iter()
        .cloned()
        .enumerate()
        .filter(|(_, r)| r.dept == name)
        .collect();
    let shown = listed.len();
    let rows: Vec<Row> = listed.iter().map(|(_, r)| r.clone()).collect();
    let measured_n = measured(&rows);

    let audited = data.summary.audited;
    // 两个百分比都走 ui::kpi：份额两位小数（份额常常不到 1%），部门内占比一位，
    // 分母为 0 一律印 `—` 而不是 `0.0%`。
    let share = kpi::share_text(d.n as f64, audited as f64);
    // `d.n` 先取成局部量：闭包要活到 `'static`（view 宏），借一个临时引用不行。
    let dept_n = d.n;
    let pct = move |a: u64| kpi::pct_text(kpi::ratio(a as f64, dept_n as f64));
    let dept_href = format!("#/?dept={}", urlencoding(name));
    let hidden = d.n.saturating_sub(shown as u64);

    // 分布与最差条目都在数据到手时一次算好：只依赖这一批数据，不依赖翻页。
    let bands = empty_bands(&rows);
    let band_max = bands.iter().map(|(_, n)| *n).max().unwrap_or(0);
    let cycles = cycle_spread(&rows);
    let cycle_max = cycles.iter().map(|(_, n)| *n).max().unwrap_or(0);
    let picks = worst(&listed, WORST_MAX);

    view! {
        <Breadcrumb route=route />
        <h1 class="detail-title">{name.to_string()}</h1>
        <p class="kicker">
            {text::HEAD_PRE}{fmt_num(d.n)}{text::HEAD_MID}{share}{text::HEAD_SUF}
            <span class="nw">{data.generated_at.clone()}</span>
        </p>

        {/* 与首页同一套语义：红只给「声明与实际不符」，停更降为琥珀。
            两格都挂条件：值为 0 时是「这条没问题」，保持中性不染色。分档、缺值、
            标签全部由 `ui::kpi` 决定，这里只给数。 */}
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
            // 没有样例时印 `—`，标签自己说清原因：这个部门一条样例都没有，是「没测」。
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

        {/* 分布概览：两栏并排。空值率那栏的分母是「有样例的 M 条」，周期那栏是全部
            N 条——两栏各自的分母写在导语里，读者不会拿错。 */}
        <section class="dspread" aria-label=text::SPREAD_LABEL>
            <h2>{text::SPREAD_TITLE}</h2>
            <p class="hint">{text::spread_lede(shown, measured_n)}</p>
            <div class="dcols">
                <div class="dcol">
                    <h3>{text::BAND_TITLE}</h3>
                    {if measured_n == 0 {
                        view! { <p class="hint nomore">{text::NO_SAMPLE}</p> }.into_any()
                    } else {
                        view! {
                            <div class="bars">
                                {bands.into_iter().map(|(b, n)| {
                                    let w = charts::bar_pct(n as u64, band_max as u64);
                                    let class = if n == 0 { "bar-row is-none" } else { "bar-row" };
                                    view! {
                                        <div class=class>
                                            <span class="bar-label">{b.label()}</span>
                                            <div class="bar-track"><div class="bar-fill" style=format!("width:{w:.1}%")></div></div>
                                            <span class="bar-num">{n.to_string()}</span>
                                        </div>
                                    }
                                }).collect_view()}
                            </div>
                        }
                        .into_any()
                    }}
                </div>
                <div class="dcol">
                    <h3>{text::CYCLE_TITLE}</h3>
                    <div class="bars">
                        {cycles.into_iter().map(|(label, n)| {
                            let w = charts::bar_pct(n as u64, cycle_max as u64);
                            view! {
                                <div class="bar-row">
                                    <span class="bar-label">{label}</span>
                                    <div class="bar-track"><div class="bar-fill" style=format!("width:{w:.1}%")></div></div>
                                    <span class="bar-num">{n.to_string()}</span>
                                </div>
                            }
                        }).collect_view()}
                    </div>
                </div>
            </div>
        </section>

        {/* 最差的几条：复用榜单行组件，点标题进详情。外层刻意不叫 `.board`——
            `.board .row` 是走查脚本数「一页 25 行」用的选择器，让 picks 混进去，
            翻页断言就会跟着条数变，而两者本来不是一回事。 */}
        <section class="dworst" aria-label=text::WORST_TITLE>
            <h2>{text::WORST_TITLE}</h2>
            <p class="hint">{text::worst_note(WORST_MAX)}</p>
            {if picks.is_empty() {
                view! { <p class="hint nomore">{text::WORST_NONE}</p> }.into_any()
            } else {
                view! {
                    <div class="dpicks">
                        {picks.into_iter().map(|(i, r)| row_view(i, r, route, "")).collect_view()}
                    </div>
                }
                .into_any()
            }}
        </section>

        {/* 口径声明：这一页怎么读。位置在完整列表之前——先讲清读法，再放条目，
            读者不会先看见一个没说法的挑选。 */}
        <section class="dscope" aria-label=text::SCOPE_LABEL>
            <h2>{text::SCOPE_TITLE}</h2>
            <dl class="dscope-list">
                {text::SCOPE_ITEMS.iter().map(|(t, d)| view! {
                    <div class="dscope-item">
                        <dt>{*t}</dt>
                        <dd>{*d}</dd>
                    </div>
                }).collect_view()}
            </dl>
        </section>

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
                // 一个部门最多能占几十条目录条目（慈溪市 43 条），整段铺开在手机上
                // 要滑很久才见到页脚；和目录、部门索引共用同一套分页。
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

/// 编译期引用：这些纯函数只在视图里被调用，native 下别留 `dead_code` 噪声。
#[cfg(not(test))]
const _: () = {
    let _ = std::mem::size_of::<EmptyBand>();
    let _ = EmptyBand::ALL;
    let _ = EmptyBand::label;
    let _ = band_of;
    let _ = empty_bands;
    let _ = cycle_spread;
    let _ = worst;
    let _ = measured;
    let _ = WORST_MAX;
    let _ = BAND_GATE;
};

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, empty_rate: f64, has_preview: i64, score: f64) -> Row {
        Row {
            id: id.into(),
            dept: "某局".into(),
            empty_rate,
            has_preview,
            score,
            update_cycle: serde_json::Value::String("30".into()),
            ..Default::default()
        }
    }

    /// 没样例与空值率 0 必须分属两档：合一之后读者以为没测的条目是干净的。
    #[test]
    fn no_sample_is_its_own_band_not_zero() {
        assert_eq!(band_of(&row("a", 0.0, 0, 9.0)), EmptyBand::NoSample);
        assert_eq!(band_of(&row("b", 0.0, 1, 9.0)), EmptyBand::Zero);
        // 缺值那条即使带着一个 0 的空值率，也不能落进「干净」。
        assert_eq!(band_of(&row("c", 0.0, 0, 0.0)), EmptyBand::NoSample);
    }

    /// 门槛左闭右开：等于门槛的那条进下一档，而不是留在上一档。
    #[test]
    fn the_gate_belongs_to_the_higher_band() {
        assert_eq!(band_of(&row("a", 0.2999, 1, 0.0)), EmptyBand::UnderGate);
        assert_eq!(band_of(&row("b", 0.3, 1, 0.0)), EmptyBand::Mid);
        assert_eq!(band_of(&row("c", 0.59, 1, 0.0)), EmptyBand::Mid);
        assert_eq!(band_of(&row("d", 0.6, 1, 0.0)), EmptyBand::High);
        assert_eq!(band_of(&row("e", 0.89, 1, 0.0)), EmptyBand::High);
        assert_eq!(band_of(&row("f", 0.9, 1, 0.0)), EmptyBand::Over);
        assert_eq!(band_of(&row("g", 1.0, 1, 0.0)), EmptyBand::Over);
    }

    /// 分档之和恒等于入参条数，且六档一条不少（空档也出）。
    #[test]
    fn every_row_lands_in_exactly_one_of_the_six_bands() {
        let rows = vec![
            row("a", 0.0, 0, 0.0),
            row("b", 0.0, 1, 0.0),
            row("c", 0.1, 1, 0.0),
            row("d", 0.75, 1, 0.0),
            row("e", 1.0, 1, 0.0),
        ];
        let bands = empty_bands(&rows);
        assert_eq!(bands.len(), 6, "六档必须都在，缺档会被读成「没有这一档」");
        assert_eq!(bands.iter().map(|(_, n)| n).sum::<usize>(), rows.len());
        assert_eq!(
            bands.iter().map(|(b, _)| b.label()).collect::<Vec<_>>(),
            EmptyBand::ALL.iter().map(|b| b.label()).collect::<Vec<_>>(),
            "档位顺序是从「没测」到「几乎全空」，不能重排"
        );
    }

    /// 空输入不画满格：六档都在，计数全 0。
    #[test]
    fn empty_input_counts_nothing() {
        let bands = empty_bands(&[]);
        assert_eq!(bands.len(), 6);
        assert!(bands.iter().all(|(_, n)| *n == 0));
        assert_eq!(measured(&[]), 0);
    }

    /// 周期构成按条数降序，同一个周期先合到一起。
    #[test]
    fn cycle_spread_merges_and_sorts() {
        let rows = vec![
            row("a", 0.0, 1, 0.0),
            row("b", 0.0, 1, 0.0),
            row("c", 0.0, 1, 0.0),
        ];
        // 三条同一个周期（每月）：只剩一项，计数 3。
        assert_eq!(cycle_spread(&rows), vec![("每月".to_string(), 3)]);

        let mut yearly = row("d", 0.0, 1, 0.0);
        yearly.update_cycle = serde_json::Value::String("365".into());
        let spread = cycle_spread(&[yearly, rows[0].clone()]);
        // 同数（各 1 条）按周期名的码点定序：「每年」（年 U+5E74）在「每月」（每 U+6BCF）前。
        // 按码点而不是拼音：拼音要一张表，码点顺序是现成的，而且两端一致。
        assert_eq!(
            spread,
            vec![("每年".to_string(), 1), ("每月".to_string(), 1)]
        );
    }

    /// 最差的几条：滤掉没样例的、按分降序、截断到上限，同分保持目录顺序。
    #[test]
    fn worst_filters_no_sample_and_keeps_catalogue_order_on_ties() {
        let listed = vec![
            (0, row("a", 0.0, 1, 1.0)),
            (1, row("b", 1.0, 0, 99.0)), // 分最高但没有样例，必须出局
            (2, row("c", 0.0, 1, 5.0)),
            (3, row("d", 0.0, 1, 5.0)),
            (4, row("e", 0.0, 1, 9.0)),
        ];
        let picked = worst(&listed, 3);
        let ids: Vec<&str> = picked.iter().map(|(_, r)| r.id.as_str()).collect();
        assert_eq!(ids, vec!["e", "c", "d"], "按分降序，同分按目录顺序");
        assert_eq!(picked[0].0, 4, "带出去的是全局序号，不是本地重编的");
        // 上限生效：给 2 条就只回 2 条。
        assert_eq!(worst(&listed, 2).len(), 2);
    }

    /// 全都没有样例时，最差列表是空的（页面据此说「挑不出来」，而不是列 0 条）。
    #[test]
    fn worst_is_empty_when_nothing_was_measured() {
        let listed = vec![(0, row("a", 0.0, 0, 12.0)), (1, row("b", 1.0, 0, 8.0))];
        assert!(worst(&listed, WORST_MAX).is_empty());
        assert_eq!(
            measured(&listed.iter().map(|(_, r)| r.clone()).collect::<Vec<_>>()),
            0
        );
    }

    /// 上限 0 回空，不 panic。
    #[test]
    fn worst_limit_zero_returns_empty() {
        assert!(worst(&[(0, row("a", 0.0, 1, 3.0))], 0).is_empty());
    }
}
