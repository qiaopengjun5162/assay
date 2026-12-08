//! 榜单主页 `#/`：筛选、排序、概览图、分页与首屏导语。

use crate::domain::export_csv::{self, FilterSummary};
use crate::model::{Data, Row};
use crate::platform::download;
use crate::select::facets::{self, Selection};
use crate::shell::checks_section;
use crate::shell::{
    fmt_num, hash_query_string, query_value, row_cells, scroll_to_evidence, set_query_in_hash,
    urlencoding, Route,
};
use crate::spark;
use crate::ui::copy::board as text;
use crate::ui::drawer::Drawer;
use crate::ui::empty;
use crate::ui::kpi::{self, KpiBar, KpiRow, KpiValue, Tier};
// 分页与排序状态都从表格模块走：视图不再直接引 `pager`，页码夹取、列宽、顺序
// 三件事只有 `ui::table` 一个入口。
use crate::ui::segmented::Segmented;
use crate::ui::table::{self, DataTable, PagerSpec, Sort, SortDir, TableRow, BOARD_COLUMNS};
use crate::views::dashboard::Dashboard;
use leptos::prelude::*;

/// 榜单的筛选与排序状态。
///
/// 这六个信号提到根组件（`App`），而不是留在 `list_view` 里。理由和页码一样：
/// `match route` 每次求值都会重建 `list_view`，局部信号一重建就回默认值——读者从
/// 详情页点回来，刚筛好的 5 条全没了，还得从头再筛一遍。提到根组件之后，它们同时
/// 承担三件事：跨路由活着、从地址栏读初值、变更时写回地址栏。
///
/// 地址栏键名（全站只此一张表）：
///
/// | 信号 | 键 | 值 |
/// |---|---|---|
/// | `search` | `q` | 关键词原文，空则不写 |
/// | `sel` 的部门 | `fdp` | 部门名（逐项编码后用 `,` 连接），空则不写 |
/// | `sel` 的问题 | `fpr` | 问题码 `st` / `em` / `ae` / `mm`，逗号分隔 |
/// | `sort` | `sort` | `score` / `empty` / `lag`，`score` 是缺省不写 |
///
/// 老的单选键 `dept` 与开关 `st` / `em` / `mm` 仍然认（详情页的部门标签还在生成
/// `#/?dept=…`），见 `Selection::parse`；写回时一律删掉，地址栏里不留两套。
#[derive(Clone, Copy)]
pub(crate) struct Filters {
    pub search: RwSignal<String>,
    pub sel: RwSignal<Selection>,
    pub sort: RwSignal<String>,
    /// 排序方向。**不进地址栏**：地址栏只记「按哪一列」（`sort=` 那三个键），
    /// 方向是这一屏的点击状态，刷新回默认降序——三个可排序列的高值都是
    /// 「更值得看」的一头，先给降序省一次点击。放在 `Filters` 里而不是
    /// `list_view` 里，是为了和 `sort` 一样跨路由活着（进详情页再回来不丢）。
    pub dir: RwSignal<SortDir>,
}

/// 从 query 解析出来的**纯值**，不含信号。
///
/// 单独拆出来是为了能在 native 下断言「哪个 URL 键落到哪个筛选」——`Filters` 里
/// 全是 `RwSignal`，native 单测碰它们要靠一个 Leptos owner，测起来不划算。
/// 键与字段的映射只写这一处，测住了就测住了。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FilterValues {
    pub search: String,
    pub sel: Selection,
    pub sort: &'static str,
}

impl Default for FilterValues {
    fn default() -> Self {
        Self {
            search: String::new(),
            sel: Selection::default(),
            sort: crate::select::sort::MODES[0],
        }
    }
}

impl FilterValues {
    /// 认不出来的 `sort=` 回落到默认模式，不是保留原值。
    pub(crate) fn parse(query: &str) -> Self {
        let sort = query_value(query, "sort").unwrap_or_default();
        Self {
            search: query_value(query, "q").unwrap_or_default(),
            sel: Selection::parse(query),
            sort: crate::select::sort::coerce_mode(&sort),
        }
    }
}

impl Filters {
    /// 从一段 query 构造。`window` 都不碰，值从 `FilterValues` 来。
    pub(crate) fn parse(query: &str) -> Self {
        Self::from_values(FilterValues::parse(query))
    }

    /// 当前地址栏里的筛选。
    pub(crate) fn from_hash() -> Self {
        Self::parse(&hash_query_string())
    }

    fn from_values(v: FilterValues) -> Self {
        Self {
            search: RwSignal::new(v.search),
            sel: RwSignal::new(v.sel),
            sort: RwSignal::new(v.sort.to_string()),
            dir: RwSignal::new(SortDir::Desc),
        }
    }

    /// 把地址栏里**写了的**键覆盖到现有信号上；没写的键保持原值。
    ///
    /// 「没写」不等于「默认值」：从详情页回到干净的 `#/` 时六个键一个都没有，
    /// 那时候必须保住内存里的筛选，否则读者刚筛好的 5 条又没了。所以逐键判断
    /// `is_some()`，而不是拿 `FilterValues::parse` 的结果整体覆盖。
    ///
    /// 返回「有没有覆盖任何筛选键」，调用方据此决定页码：换筛选要回第 1 页，
    /// 和控件自己的处理保持一致。没覆盖就别动页码——那正是从详情页返回的场景。
    pub(crate) fn adopt(self, query: &str) -> bool {
        let mut changed = false;
        if let Some(v) = query_value(query, "q") {
            self.search.set(v);
            changed = true;
        }
        if let Some(v) = query_value(query, "sort") {
            self.sort
                .set(crate::select::sort::coerce_mode(&v).to_string());
            // 地址栏不记方向，换列就等于回到缺省的降序。
            self.dir.set(SortDir::Desc);
            changed = true;
        }
        // 两个维度各自独立覆盖：地址栏里写了哪一维就换哪一维。
        //
        // 不能拿 `Selection::parse` 的结果整体覆盖：详情页的部门标签生成的是
        // `#/?dept=X`，那一跳只想换部门，却会把读者刚勾好的问题类型一并清掉。
        let has_depts = ["fdp", "dept"]
            .iter()
            .any(|k| query_value(query, k).is_some());
        let has_problems = ["fpr", "st", "em", "mm"]
            .iter()
            .any(|k| query_value(query, k).is_some());
        if has_depts || has_problems {
            let incoming = Selection::parse(query);
            let mut cur = self.sel.get_untracked();
            if has_depts {
                cur.adopt_depts(&incoming);
            }
            if has_problems {
                cur.adopt_problems(&incoming);
            }
            self.sel.set(cur);
            changed = true;
        }
        changed
    }

    /// 有没有任何筛选生效。「清除筛选」按钮与命中提示都按它判断。
    pub(crate) fn any_active(self) -> bool {
        !self.search.get().is_empty() || !self.sel.get().is_empty()
    }

    /// 清掉筛选并回到第 1 页，地址栏同步写干净。
    ///
    /// 两个入口共用：筛选行里的「清除筛选」与零结果空状态（W036）里的那颗
    /// 按钮。要做的是同样四件事——清关键词、清两个维度、回第 1 页、写回地址栏，
    /// 抄两份的话，某天只改了其中一处，两颗按钮就会给出不同结果，而页面上
    /// 没有任何东西会报错。
    ///
    /// 排序不算筛选，这里不动它：读者选的排法是他自己的偏好。
    pub(crate) fn clear(self, page: RwSignal<usize>) {
        self.search.set(String::new());
        self.sel.update(|s| s.clear());
        page.set(1);
        self.write_to_hash(1);
    }

    /// 把筛选与排序连同页码一次写回地址栏。缺省值写 `None`，即删键。
    ///
    /// 传入 `page` 而不是在这里读信号：清筛选、改筛选都是「回到第 1 页」，
    /// 而翻页是「不改筛选只改页码」——两个调用方对页码的意图不同，让它们各自说清楚。
    pub(crate) fn write_to_hash(self, page: usize) {
        let search = self.search.get_untracked();
        let sort = self.sort.get_untracked();
        let sel = self.sel.get_untracked();
        let mut pairs: Vec<(&'static str, Option<String>)> = vec![
            ("q", (!search.is_empty()).then_some(search)),
            (
                "sort",
                (sort != crate::select::sort::MODES[0]).then_some(sort),
            ),
        ];
        // 筛选的键只由 `Selection` 产出：它同时负责把四个老键写成 `None`（删掉），
        // 这里再手写一遍就会有一处忘了删。
        pairs.extend(sel.pairs());
        pairs.push(("p", (page > 1).then(|| page.to_string())));
        set_query_in_hash(&pairs);
    }
}

pub(crate) fn list_view(
    data: Data,
    route: RwSignal<Route>,
    page: RwSignal<usize>,
    filters: Filters,
) -> impl IntoView {
    let Filters {
        search,
        sel,
        sort,
        dir,
    } = filters;

    let s = data.summary.clone();
    // 部门全量条数：筛完只显示榜上那几条，得能说清「其余不在前 500 名里」
    let by_dept = data.summary.by_dept.clone();
    let rows = RwSignal::new(data.datasets.clone());
    // 导出的文件名要批次日期（`generatedAt`），不是今天：同一批今天导和下周导
    // 必须同名，否则一堆文件里分不清哪两个是同一批。先克隆出来——`data` 随后
    // 会被下面那个 `move ||` 闭包拿走。
    let batch_date = data.generated_at.clone();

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
    // 整批的「字段对照是否有效」也要在首屏可见：读者最先问的往往是「这份报告
    // 的字段对照算不算数」。只读 summary 里的 declaredSource 计数，缺了就整块不渲染。
    let compare_validity = crate::shell::compare_validity_text(&s.declared_source);
    // 「逾期 162 条」没有分母时，读者会把分母补成全部条目。这行把账摊开；
    // 老产物没这份账就整行不渲染（`timeliness_text` 返回 `None`）。
    let timeliness = crate::shell::timeliness_text(s.timeliness.as_ref());
    // `null` 不是 `0`。另一批 2,781 条那批没有任何样例，两个卡片原本会印成
    // 「0.0% 样例空值率」和「0 天 滞后中位数」——都读作「完美」，而这一批
    // 一个样例都没有。数值位交给 `KpiValue::Percent/Days`，缺值印 `—`；
    // 标签自己说清为什么（`hint` 只在缺值时才显示）。
    let empty_pct = KpiValue::Percent(s.empty_rate_mean);
    let lag_median = KpiValue::Days(s.lag_median_days);
    // 分母写进标签：滞后指标只在带 `updateTime` 的条目上算，降级目录会把它算在
    // 被削薄的样本上而数字照样好看。老产物没有分母字段时标签原样。
    let lag_label = kpi::lag_label(text::KPI_LAG_MEDIAN, s.lag_sample_count, s.lag_sample_pct);
    // 没有字段清单时，「声明列数与实际不符 0」是 0/0，不是「字段全对」。
    let mismatch = if s.schema_no_basis {
        KpiValue::Missing
    } else {
        KpiValue::Count(s.schema_mismatch)
    };
    // 分母是全部数据集；没有审计数时比例算不出来，印 `—` 而不是 0.0%。
    // 走 `kpi::ratio`（0–1）而不是 `num::pct`（0–100）：`KpiValue::Percent` 收的是比例，
    // 接错单位不会报错，只会把 56.2% 印成 5618.4%——线上首页出过。
    let lag_over90 = KpiValue::Percent(crate::ui::kpi::ratio(
        s.lag_over90_days as f64,
        s.audited as f64,
    ));

    let exhibit_view = exhibit.map(|e| {
        let id = e.id.clone();
        let cta_id = e.id.clone();
        view! {
            <section class="exhibit">
                <div class="exhibit-head">
                    <span class="tag">{text::EXHIBIT_TAG}</span>
                    <span class="exhibit-dept">{e.dept.clone()}</span>
                </div>
                <h2>{e.name.clone()}</h2>
                <div class="vs">
                    <div class="vs-col">
                        <div class="vs-h">{text::EXHIBIT_DECLARED}</div>
                        <div class="vs-num">{e.declared_cols}{text::UNIT_FIELDS}</div>
                    </div>
                    <div class="vs-arrow">{text::EXHIBIT_ARROW}</div>
                    <div class="vs-col bad">
                        <div class="vs-h">{text::EXHIBIT_ACTUAL}</div>
                        <div class="vs-num">{e.sample_cols}{text::UNIT_COLS}</div>
                        {(e.all_empty_cols > 0).then(|| view! {
                            <div class="vs-note">{text::EXHIBIT_EMPTY_COLS_PRE}{e.all_empty_cols}{text::EXHIBIT_EMPTY_COLS_SUF}</div>
                        })}
                    </div>
                </div>
                <div class="exhibit-actions">
                    <a class="btn btn-primary" href=format!("#/detail/{}", urlencoding(&id))
                       on:click=move |_| {
                           route.set(Route::Detail(id.clone()));
                           scroll_to_evidence();
                       }>{text::EXHIBIT_CTA}</a>
                    <a class="exhibit-link" href=format!("#/detail/{}", urlencoding(&cta_id))
                       on:click=move |_| { route.set(Route::Detail(cta_id.clone())); }>
                        {text::EXHIBIT_MORE}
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
                        <h2>{text::HISTORY_TITLE}</h2>
                        <p class="hint">
                            {text::history_first(
                                &p.date,
                                &fmt_num(p.lag_over90),
                                &fmt_num(p.mismatch),
                                &fmt_num(p.all_empty),
                            )}
                        </p>
                    </section>
                }
                .into_any();
            }

            let first = pts.first().map(|p| p.date.clone()).unwrap_or_default();
            let last = pts.last().map(|p| p.date.clone()).unwrap_or_default();

            let cards: Vec<(String, String, String, String)> =
                crate::charts::history_series(&pts)
                    .into_iter()
                    .map(|s| {
                        let cur = *s.values.last().unwrap_or(&0.0);
                        let prev = *s.values.get(s.values.len().saturating_sub(2)).unwrap_or(&0.0);
                        let shown = if s.ratio {
                            format!("{cur:.1}%")
                        } else {
                            fmt_num(cur as u64)
                        };
                        (
                            s.label.to_string(),
                            shown,
                            spark::trend(cur, prev, s.unit),
                            spark::path(&s.values, 240.0, 44.0, 4.0),
                        )
                    })
                    .collect();

            view! {
                <section class="history">
                    <h2>{text::HISTORY_TITLE}</h2>
                    <p class="hint">
                        {text::history_multi(&first, &last, pts.len())}
                    </p>
                    <div class="sparkgrid">
                        {cards
                            .into_iter()
                            .map(|(label, shown, trend, d)| {
                                view! {
                                    <div class="spark">
                                        <div class="spark-h">{label}</div>
                                        <div class="spark-num">{shown}</div>
                                        {/* 折线是装饰：旁边的数字与「较上次上升 N」已经说了同一件事。
                                            不标 aria-hidden 的话，有些读屏器会把 path 当无名图形念一遍，
                                            而这里既没有 aria-label 也不该有——图形本身没有额外信息。 */}
                                        <svg viewBox="0 0 240 44" preserveAspectRatio="none" aria-hidden="true">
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

    // 分面筛选（W031）：同维度取或、跨维度取与，口径全在 `select::facets`。
    //
    // 关键词那一步（倒排索引 + 相关度）在 `after_search` 里，这里和分面计数各调一次。
    // 试过用 `Memo` 缓存：它要求 `T: PartialEq`，而 `Row` 没有实现（也不该为一个
    // 只服务于缓存的理由去给数据模型加约束），而 500 行建表在毫秒内——两份计算
    // 比一份「忘了失效」的缓存便宜得多。
    let filtered = move || {
        let picked = sel.get();
        let mut v: Vec<Row> = after_search(&rows.get(), &search.get())
            .into_iter()
            .filter(|r| picked.admits(r))
            .collect();
        crate::select::sort::sort_rows(&mut v, sort.get().as_str());
        // 排序函数只会降序；升序把整段倒过来。稳定排序 + 整段倒置会让同值的行
        // 也一起反序，这是升序该有的样子，不必为它再写一份比较函数。
        if dir.get() == SortDir::Asc {
            v.reverse();
        }
        v
    };

    view! {
        <section class="hero">
            <p class="kicker">
                {text::KICKER_SITE}{fmt_num(s.audited)}{text::KICKER_MID}{fmt_num(s.with_preview)}{text::KICKER_SUF}
                <span class="nw">{data.generated_at.clone()}</span>
            </p>
            <h1>{text::H1}</h1>
            <p class="lede">
                {hero_claim}
                {text::LEDE}
            </p>
            {compare_validity.map(|t| view! { <p class="lede note">{t}</p> })}
            {timeliness.map(|t| view! { <p class="lede note">{t}</p> })}
        </section>
        {exhibit_view}

        {/* 红色只给第五格。前三个是「数据本身差」——竞品的常规指标，琥珀就够；
            第五格是「平台说的和给的不是一回事」——这是这一页真正的主张，也是
            别的工具不做的，所以它拿全站唯一的红。

            颜色都挂条件：值为 0 就是「这一条没问题」，不该染色。以前这里
            写死 class，于是「不符 0 个」也是红的——红表示存在不符，0 不是。
            同理 schema_no_basis 时显示的是「—」（0/0 不可判定），也不是坏消息。 */}
        <KpiRow>
            <KpiBar value=KpiValue::Count(s.audited) label=text::KPI_AUDITED hint=None />
            <KpiBar
                value=lag_over90.clone()
                label=text::kpi_overdue(
                    &fmt_num(s.lag_over90_days),
                    s.lag_sample_count.map(fmt_num).as_deref(),
                )
                hint=None
                tier=Tier::for_count(s.lag_over90_days)
            />
            <KpiBar
                value=KpiValue::Count(s.empty_rate_over30)
                label=text::KPI_EMPTY_HIGH
                hint=None
                tier=Tier::for_count(s.empty_rate_over30)
            />
            <KpiBar
                value=KpiValue::Count(s.all_empty_column_datasets)
                label=text::KPI_ALL_EMPTY
                hint=None
                tier=Tier::for_count(s.all_empty_column_datasets)
            />
            <KpiBar
                value=mismatch.clone()
                label=text::KPI_MISMATCH
                hint=Some(text::KPI_NO_SCHEMA.to_string())
                tier=Tier::for_mismatch(s.schema_mismatch, !s.schema_no_basis)
            />
            <KpiBar value=KpiValue::Count(s.stopped_update) label=text::KPI_STOPPED hint=None />
            <KpiBar
                value=empty_pct.clone()
                label=text::KPI_EMPTY_AVG
                hint=Some(text::KPI_NO_PREVIEW.to_string())
            />
            <KpiBar
                value=lag_median.clone()
                label=&lag_label
                hint=Some(text::KPI_NO_LAG.to_string())
                tier=kpi::lag_tier(Tier::Quiet, s.lag_sample_pct, s.lag_sample_floor)
            />
        </KpiRow>
        <p class="coverage">{coverage_text(rows.get().len(), s.evidence_count, s.proof_count, s.explain_count)}</p>

        <Dashboard data=data.clone() route=route />

        // 新用户引导：使用指南第一节反复强调、但首页此前缺失的一块——
        // 很多人第一眼问「我自己的数据放哪进去」，这里当场说清「网站是样品间，
        // 工具才是体检仪」。文案压到纯函数里，由 native 单测锁住口径，见 onboarding_copy。
        <aside class="panel onboarding">
            <h2>{text::ONBOARD_TITLE}</h2>
            <p>{onboarding_copy().0}</p>
            <p>{onboarding_copy().1}</p>
            // 把「本地跑」落到阶段一新接的 `--csv` 上：一行可直接照抄的命令 + 一句
            // 衔接（export 导出、顶栏载入）。不另开上传口，只把 HOW 那句话变得可执行。
            <p>
                {text::ONBOARD_CSV_LEAD}
                <code>{text::ONBOARD_CSV_CMD}</code>
            </p>
            <p>{text::ONBOARD_CSV_TAIL}</p>
            <p class="onboarding-links">
                <a href="https://github.com/qiaopengjun5162/assay/blob/main/docs/USER_GUIDE_ZH.md"
                   target="_blank" rel="noopener">{text::ONBOARD_GUIDE}</a>
                {text::ONBOARD_DOT}
                <a href="https://github.com/qiaopengjun5162/assay/releases/latest"
                   target="_blank" rel="noopener">{text::ONBOARD_DOWNLOAD}</a>
            </p>
        </aside>

        <ol class="howto">
            <li><b>{text::STEP_1_N}</b>{text::STEP_1}</li>
            <li><b>{text::STEP_2_N}</b>{text::STEP_2}</li>
            <li><b>{text::STEP_3_N}</b>{text::STEP_3}</li>
        </ol>

        {history_view}

        <section class="deptboard">
            <h2>{text::DEPTS_TITLE}</h2>
            <p class="hint">{text::DEPTS_HINT}</p>
            <div class="deptgrid">
                {dept_top.into_iter().map(|(name, d)| {
                    let href = format!("#/dept/{}", urlencoding(&name));
                    let pick = name.clone();
                    view! {
                    <a class="deptcard" href=href on:click=move |_| { route.set(Route::Dept(pick.clone())); }>
                        <div class="dname">{name}</div>
                        <div class="dmeta">{text::dept_card(
                            &d.n.to_string(),
                            &d.stopped.to_string(),
                            &d.mismatch.to_string(),
                            &d.empty_avg
                                .map(|v| format!("{:.1}%", v * 100.0))
                                .unwrap_or_else(|| text::NO_SAMPLE.to_string()),
                        )}</div>
                    </a>
                }}).collect_view()}
            </div>
        </section>

        {/* 窄屏把整条筛选收进底部抽屉（W066）；宽屏抽屉整块不出现，这一块照旧躺在
            文档流里。两份 DOM 会分叉，所以只写一份、由 CSS 切形态。 */}
        <Drawer
            slug="board"
            title=text::FILTERS_DRAWER_TITLE.to_string()
            active=Signal::derive(move || sel.get().depts().count() + sel.get().problems().count())
        >
        <section class="filters" aria-label=text::FILTERS_LABEL>
            <div class="filters-row">
                <input class="search" type="search" placeholder=text::SEARCH_PLACEHOLDER aria-label=text::SEARCH_LABEL
                    prop:value=move || search.get()
                    on:input=move |e| {
                            search.set(event_target_value(&e));
                            page.set(1);
                            filters.write_to_hash(1);
                        } />
                /* 分段排序控件（W033）：三项一次摆全，左右键直接换。控件本身不存
                   状态，`current` 与 `on_pick` 都接在这份地址栏状态上；换列时方向
                   跟着推回降序，跟原来那个 `<select>` 一致。 */
                <Segmented
                    current=Signal::derive(move || sort.get())
                    on_pick=Callback::new(move |m: String| {
                        sort.set(crate::select::sort::coerce_mode(&m).to_string());
                        dir.set(SortDir::Desc);
                        page.set(1);
                        filters.write_to_hash(1);
                    })
                />
            </div>
            {/* 分面（W031）：两个维度各自一组。同组多选取或、跨组取与，计数按
                **其他**维度算——选了「停更」之后每个部门的数字仍是「这个部门有几条停更」，
                而不是 0。口径全在 `select::facets`，这里只负责画。 */}
            {move || {
                let picked = sel.get();
                // 候选项用**全量**、计数用**搜索后**的行。两个集合混成一个的话，
                // 搜「统计局」之后部门分面里只剩命中行所属的那一个部门——读者想看
                // 「这批结果里别的部门有没有」，却发现列表里根本没有别的部门。
                let all = rows.get();
                let searched = after_search(&all, &search.get());
                let dept_opts = facets::dept_facets(&all, &searched, &picked)
                    .into_iter()
                    .map(|f| {
                        let name = f.label.clone();
                        facet_option(f, text::FACET_DEPT_HINT, move || {
                            let mut cur = sel.get_untracked();
                            cur.toggle_dept(&name);
                            sel.set(cur);
                            page.set(1);
                            filters.write_to_hash(1);
                        })
                    })
                    .collect_view();
                let problem_opts = facets::problem_facets(&searched, &picked)
                    .into_iter()
                    .map(|f| {
                        let p = f.problem;
                        facet_option(f, "", move || {
                            if let Some(p) = p {
                                let mut cur = sel.get_untracked();
                                cur.toggle_problem(p);
                                sel.set(cur);
                                page.set(1);
                                filters.write_to_hash(1);
                            }
                        })
                    })
                    .collect_view();
                view! {
                    <div class="facets">
                        <fieldset class="facet facet-dept">
                            <legend>
                                {text::FACET_DEPT}
                                <span class="facet-hint">{text::FACET_SAME_DIM}</span>
                            </legend>
                            <div class="facet-opts">{dept_opts}</div>
                        </fieldset>
                        <fieldset class="facet facet-problem">
                            <legend>
                                {text::FACET_PROBLEM}
                                <span class="facet-hint">{text::FACET_ACROSS_DIM}</span>
                            </legend>
                            <div class="facet-opts">{problem_opts}</div>
                        </fieldset>
                    </div>
                }
            }}
        </section>
        </Drawer>

        {/* 任何筛选生效都报命中数：搜一个词只剩 5 条时，读者需要知道「是筛出来的，不是只有 5 条」。
            部门卡说的「这个部门有多少」是全量，榜单只放前 500 名，两个数不写清楚会被读成藏数据。 */}
        {move || {
            filters.any_active().then(|| {
                let q = search.get();
                let picked_depts: Vec<String> = sel.get().depts().map(str::to_string).collect();
                // 勾了问题类型之后，命中数那段只说「筛出 359 条」，没说筛的是什么。
                // 带 `fpr=st,em` 从详情页回来时，读者只看见数字变了，看不出勾的是哪两类。
                let picked_problems: Vec<&'static str> =
                    sel.get().problems().map(|p| p.label()).collect();
                let n = filtered().len();
                let listed = rows.get().len();
                let kw = if q.is_empty() {
                    String::new()
                } else {
                    text::hit_keyword(&q)
                };
                // 部门全量 vs 榜上条数：用「只按部门筛」的数算隐藏条数，不受搜索词干扰。
                // 多选时不再逐部门展开——那句话会变成一串「其余 N 个」，反而看不清筛了什么。
                let dept_detail = match picked_depts.as_slice() {
                    [] => None,
                    [dd] => {
                        let total = by_dept.get(dd).map(|v| v.n).unwrap_or(0);
                        let in_board = rows.get().iter().filter(|r| &r.dept == dd).count() as u64;
                        let hidden = total.saturating_sub(in_board);
                        Some(text::hit_dept_hidden(dd, total, hidden, listed))
                    }
                    many => Some(text::hit_depts_picked(many.len())),
                };
                let prob_detail = if picked_problems.is_empty() {
                    String::new()
                } else {
                    text::hit_problems(&text::hit_problems_join(&picked_problems))
                };
                view! {
                    <p class="filter-note">
                        {/* 只把「命中数」这一段放进 live region。整个 `<p>` 加
                            `role="status"` 的话，里面的「清除筛选」按钮也会被当成播报
                            内容——每改一次筛选就多听四个字，而屏幕阅读器用户恰恰是唯一
                            需要靠这行字知道「筛完还剩几条」的人。 */}
                        <span role="status">
                            {text::HIT_PRE} <b>{n.to_string()}</b> {text::HIT_MID}{listed.to_string()}{text::HIT_SUF}
                            {kw}
                            {dept_detail}
                            {prob_detail}
                        </span>
                        " "
                        <button class="linkbtn" on:click=move |_| filters.clear(page)>{text::CLEAR_FILTERS}</button>
                    </p>
                }
            })
        }}

        {move || {
            // 一次算出「这页的行」和「页码条」：同一个筛选+排序结果，
            // 分两处各算一遍等于把 500 行排两次，还容易两处对不上。
            let all = filtered();
            // 高亮用的就是这一轮筛选的关键词。`filtered()` 已经读过 `search`，
            // 这里再读一次是为了拿到值本身：翻页不重建行，打字则整块重算，
            // 标出来的段就跟着关键词走。
            let q = search.get();
            let total = all.len();
            // 导出（W038）：交给 `export_csv` 的就是这块表格用的同一份 `all`。
            // 不在按钮里重算一遍筛选——重算就是第二份口径，「导出全量」那次错
            // 正是这么来的，而且两边都不报错。
            let picked = sel.get_untracked();
            let export_filter = FilterSummary {
                search: q.clone(),
                depts: picked.depts().map(str::to_string).collect(),
                problems: picked.problems().map(|p| p.label().to_string()).collect(),
            };
            // 按钮上挂的说明里带条数：读者点之前就知道会存下几条，
            // 事后对不上才成为问题。
            let csv_rows = all.clone();
            let json_rows = all.clone();
            let csv_filter = export_filter.clone();
            let json_filter = export_filter.clone();
            let csv_date = batch_date.clone();
            let json_date = batch_date.clone();
            let on_csv = move |_| {
                let name = export_csv::file_name(export_csv::Kind::Csv, &csv_date, &csv_filter);
                let body = export_csv::to_csv(&csv_rows);
                if let Err(e) = download::save_text(&name, &body, export_csv::Kind::Csv.mime()) {
                    // 没有回执位可写（toast 还没挂载），先报进控制台。
                    crate::platform::error::report("export_csv", &e);
                }
            };
            let on_json = move |_| {
                let name = export_csv::file_name(export_csv::Kind::Json, &json_date, &json_filter);
                let meta = export_csv::Meta {
                    generated_at: &json_date,
                    kind_of_batch_total: rows.get_untracked().len(),
                    filter: &json_filter,
                };
                match export_csv::to_json(&json_rows, &meta) {
                    Ok(body) => {
                        if let Err(e) =
                            download::save_text(&name, &body, export_csv::Kind::Json.mime())
                        {
                            crate::platform::error::report("export_json", &e);
                        }
                    }
                    Err(e) => crate::platform::error::report("export_json", &e),
                }
            };
            // 零结果（W036）：什么都没命中时，这一块原本是彻底空的——行没有，
            // 分页条也不渲染（只有一页时 `pager_nav` 返回 `None`），读者面前是
            // 一片空白，而唯一提到「0」的是上面那行小字。空状态要把这块地方
            // 占住，并当场给一条退路。
            if empty::should_show(total, filters.any_active()) {
                let on_clear = Callback::new(move |()| filters.clear(page));
                return view! {
                    <section class="board" id="board">
                        <empty::EmptyState total=rows.get().len() on_clear=on_clear />
                    </section>
                }
                    .into_any();
            }
            let cur = table::clamp_page(page.get(), total);
            let (_, here) = table::slice(&all, cur);
            // 序号是**全局位置**（`row_no` 给的是第几行，不是页内第几个）：
            // 第 2 页要从 26 起，写成 1 就等于把目录重排了一遍。
            let body: Vec<TableRow> = here
                .iter()
                .enumerate()
                .map(|(i, r)| {
                    let (flash, cells) = row_cells(r, route, q.trim());
                    TableRow::new(table::row_no(total, cur, i), flash, cells)
                })
                .collect();
            // 当前排序是「按哪一列 + 哪个方向」。键来自 `sort` 信号（与地址栏同一套值），
            // 所以点列头和动下拉不会指向两个不同的顺序。
            let state = Sort {
                key: Some(crate::select::sort::coerce_mode(sort.get().as_str())),
                dir: dir.get(),
            };
            let on_sort = Callback::new(move |key: &'static str| {
                let next = state.toggle(key);
                sort.set(next.key.unwrap_or(crate::select::sort::MODES[0]).to_string());
                dir.set(next.dir);
                page.set(1);
                filters.write_to_hash(1);
            });
            view! {
                <section class="board board-table" id="board">
                    <div class="board-tools">
                        <p class="coverage">
                            <b>{text::EXPORT_LABEL}</b>{text::JOIN}{text::export_hint(total)}
                        </p>
                        <button
                            class="linkbtn"
                            type="button"
                            title=text::EXPORT_CSV_HINT
                            disabled=total == 0
                            on:click=on_csv>{text::EXPORT_CSV}</button>
                        <button
                            class="linkbtn"
                            type="button"
                            title=text::EXPORT_JSON_HINT
                            disabled=total == 0
                            on:click=on_json>{text::EXPORT_JSON}</button>
                    </div>
                    <DataTable
                        columns=BOARD_COLUMNS
                        rows=body
                        total=total
                        page=page
                        sort=state
                        on_sort=on_sort
                        pager=PagerSpec::new("board", text::BOARD_PAGER, "p")
                        label=text::TABLE_LABEL />
                </section>
            }
                .into_any()
        }}
        {checks_view}
    }
}

/// 关键词筛选（W028 的倒排索引）与相关度排序（W029）。
///
/// 结果列表与分面计数都从这一步出发：两边必须看到同一批行，否则会出现
/// 「筛出 12 条，部门计数加起来 20」。
fn after_search(all: &[Row], q: &str) -> Vec<Row> {
    // 中文按二元组、英文按前缀、多个词取与。以前是「名称或部门里含这整串」，
    // 于是「公安 宁波」一条都搜不到。
    //
    // 三段文本都进索引：名称、部门、说明（AI 解读正文）。说明里才有「停更」
    // 「样例全为空」这类词——不建进表，搜它们就是零结果。
    //
    // 空关键词 = 不筛（浏览全部），与「搜了但没有结果」是两件事。
    let hits = (!q.trim().is_empty()).then(|| {
        let idx = crate::select::index::Index::build(all.iter().map(|r| {
            (
                r.name.as_str(),
                r.dept.as_str(),
                r.explain.as_ref().map(|e| e.text.as_str()).unwrap_or(""),
            )
        }));
        idx.search(q.trim())
    });
    // 命中的行按相关度重排：名称里写着 > 部门是它 > 说明里提过。这一步只决定
    // 「先拿哪些行」，调用方再按用户选的排序键排一次；`sort_rows` 是稳定排序，
    // 所以同分时保留的就是相关度顺序。
    match &hits {
        Some(h) => crate::select::rank::order(h)
            .into_iter()
            .map(|i| all[i].clone())
            .collect(),
        None => all.to_vec(),
    }
}

/// 一个分面选项：复选框 + 名字 + 计数。
///
/// 计数为 0 时**仍然渲染**，只是 `disabled`：直接不显示，「这个条件下没有数据」
/// 就变成「这个条件不存在」，读者会以为自己记错了筛选项。唯一例外是已选中的
/// （`enabled` 的算法在 `select::facets` 里）——筛出 0 行之后必须还能点掉。
fn facet_option(
    f: facets::Facet,
    fallback_hint: &'static str,
    on_toggle: impl Fn() + 'static,
) -> impl IntoView {
    // 问题类型的提示语归 `Problem::hint()`：口径与判定函数写在同一处，视图再抄一份，
    // 改了判定忘了改文案就得到一句名不副实的说明。
    let hint = f.problem.map(|p| p.hint()).unwrap_or(fallback_hint);
    let label = f.label;
    let count = f.count;
    let picked = f.picked;
    let enabled = f.enabled;
    // 选中与禁用都落成 class，而不是 CSS 的 `:has(input:checked)`：那个选择器
    // 在旧一点的浏览器上整条失效——失效的是样式，不是行为，最难被发现的一种。
    let class = if !enabled {
        "facet-opt off"
    } else if picked {
        "facet-opt on"
    } else {
        "facet-opt"
    };
    view! {
        <label class=class title=hint>
            <input type="checkbox" prop:checked=picked disabled=!enabled
                on:change=move |_| on_toggle() />
            <span class="facet-name">{label}</span>
            <span class="facet-count">{count.to_string()}</span>
        </label>
    }
}

/// 首屏导语：只讲这条 exhibit 真实支撑的字段，和下方卡片同源。
///
/// 早期这里写死「每年更新、两年没动」，但快照里 exhibit 这条的
/// `update_cycle` 是 `999`（平台语义=停更，被误译成"每年"）、`lag_days` 只有 35。
/// 现在停更读 `stopped` 字段（core 判一次）、滞后取真实 lag，缺 lag 就不提时效，绝不补假数
/// （不变量 9 + 不造假）。
fn hero_claim_text(exhibit: Option<&crate::model::Row>) -> String {
    match exhibit {
        Some(e) => {
            let mut parts = vec![text::hero_claimed(e.declared_cols, e.sample_cols)];
            if e.all_empty_cols > 0 {
                parts.push(text::hero_empty_cols(e.all_empty_cols));
            }
            // '999'/'不更新' 这类码在平台语义里是停更。判定只在 core 做一次，
            // 前端读 `stopped` 字段——早期写死成「每年更新」是把 999 误译了，
            // 那是第二把尺子；两把尺子迟早给出两个结论。
            if e.stopped {
                parts.push(text::HERO_STOPPED.to_string());
            }
            if let Some(lag) = e.lag_days {
                if lag > 0 {
                    parts.push(text::hero_lag(lag));
                }
            }
            format!("{}{}", parts.join(text::JOIN), text::STOP)
        }
        None => text::HERO_NONE.to_string(),
    }
}

/// 覆盖率那句话。**分子与分母都要写清，且「全部」不许靠零分母成立**。
///
/// 原来写的是「榜上 {evidenceCount} 条全部有证据包」——用「有证据的条数」当「榜上
/// 条数」。两个数一致时读起来毫无破绽（冻结快照正是全覆盖），一旦这次导出没带
/// 证据目录（`evidenceCount = 0`），句子就变成「榜上 0 条全部有证据包」：
/// 榜上明明有 20 行，读者看到的却是「一条都没有」。后面那句「剩下那些是平台只给了
/// 表头」更糟——它替 20 条数据编了一个页面并不知道的理由。
///
/// 所以：分母固定是「榜上现在显示几条」，覆盖不到就照实说覆盖不到；
/// 一条证据都没有时不再解释「为什么没有」。
fn coverage_text(shown: usize, evidence: usize, proof: usize, explain: usize) -> String {
    let head = if evidence == 0 {
        text::coverage_none(shown)
    } else if evidence >= shown {
        text::coverage_all(shown)
    } else {
        text::coverage_some(shown, evidence)
    };
    let tail = if evidence > 0 {
        text::COVERAGE_TAIL
    } else {
        ""
    };
    format!("{head}{}", text::coverage(proof, explain, tail))
}

/// 新用户引导的两段文案（站点 = 样品间，工具 = 体检仪）。
///
/// 抽成纯函数是为了能在 native 下单测锁住口径。这里有个必须说准的边界：
/// 站点默认展示冻结快照，但顶栏确实有「载入我的 data.json」按钮（见 app.rs），
/// USER_GUIDE 第三节也专门讲了。所以不能说「网页没有输入口」——那是错的，会误导。
/// 准确口径是：网页能载入你自己 export 的结果**看榜**，但证据链不跟着换；
/// 要从原始数据**跑体检 + 验证据**，得用本地工具。文案不能说「上传」（网页不上传），
/// 也不能说「不能载入」（明明有按钮）。两段对应「这页是什么」和「想查自己的怎么办」。
fn onboarding_copy() -> (&'static str, &'static str) {
    (text::ONBOARD_WHAT, text::ONBOARD_HOW)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 导出的是**筛选后的行**，不是整批。
    ///
    /// 这里走的就是视图那条路：`after_search` → `admits`。导出条数 = 这条路给出的
    /// 条数 + 1 行表头。三种筛法各一遍，最后一条专门钉住「没有筛选时才是全量」——
    /// 早先的错误正是把「没筛」当成了唯一情形，于是在筛过的屏幕上导出了整批。
    #[test]
    fn export_carries_exactly_the_rows_the_table_shows() {
        let all = vec![
            Row {
                id: "a".into(),
                name: "公安人口".into(),
                dept: "宁波市公安局".into(),
                ..Row::default()
            },
            Row {
                id: "b".into(),
                name: "预算表".into(),
                dept: "宁波市财政局".into(),
                stopped: true,
                ..Row::default()
            },
            Row {
                id: "c".into(),
                name: "统计年鉴".into(),
                dept: "统计局".into(),
                ..Row::default()
            },
        ];
        let mut sel = Selection::default();
        sel.toggle_dept("宁波市公安局");
        let kept: Vec<Row> = after_search(&all, "公安")
            .into_iter()
            .filter(|r| sel.admits(r))
            .collect();
        assert_eq!(kept.len(), 1, "关键词与部门同时生效时只该剩一条");
        let lines = crate::domain::export_csv::to_csv(&kept)
            .trim_start_matches(crate::domain::export_csv::BOM)
            .split("\r\n")
            .filter(|l| !l.is_empty())
            .count();
        assert_eq!(
            lines,
            kept.len() + 1,
            "导出行数必须等于筛出来的条数（外加表头）"
        );

        // 只筛部门：两条都不该丢成一条，也不该带回整批。
        let mut only_dept = Selection::default();
        only_dept.toggle_dept("宁波市公安局");
        let kept = after_search(&all, "")
            .into_iter()
            .filter(|r| only_dept.admits(r))
            .count();
        assert_eq!(kept, 1);

        // 完全没有条件才是全量——这是「全量」唯一成立的情形。
        let kept = after_search(&all, "")
            .into_iter()
            .filter(|r| Selection::default().admits(r))
            .count();
        assert_eq!(kept, all.len());
    }

    /// 覆盖率那句话：分母是榜上行数，不是「有证据的条数」。
    ///
    /// 素材是另一批导出：榜上 20 行、`evidenceCount = 0`。修之前印的是
    /// 「榜上 0 条全部有证据包」+「剩下那些是平台只给了表头，没有可证的命题」。
    #[test]
    fn coverage_sentence_uses_the_board_as_denominator() {
        // ① 一条证据都没有：说清「都没有」，不许出现「全部有证据包」这种零分母的成立。
        let none = coverage_text(20, 0, 0, 0);
        assert!(none.contains("20 条"), "分母是榜上行数：{none}");
        assert!(
            !none.contains("全部有证据包"),
            "零覆盖不许说「全部」：{none}"
        );
        assert!(none.contains("验不了哈希"), "{none}");
        assert!(
            !none.contains("没有可证的命题"),
            "页面不知道原因时不许替数据编理由：{none}"
        );

        // ② 全覆盖：照实说全部。
        let all = coverage_text(20, 20, 3, 5);
        assert!(all.contains("20 条全部有证据包"), "{all}");
        assert!(all.contains("3 条有机器证明"), "{all}");
        assert!(all.contains("AI 解读 5 条"), "{all}");

        // ③ 部分覆盖：分子写出来，别把「12 条」当「榜上 12 条」。
        let some = coverage_text(20, 12, 0, 0);
        assert!(some.contains("20 条里 12 条"), "{some}");
        assert!(
            some.contains("没有可证的命题"),
            "这时候才轮到那句解释：{some}"
        );
    }

    /// 引导文案必须同时说准三件事，缺一就是误导：
    /// ① 默认是冻结快照；② 网页确实能「载入 data.json 看榜」（顶栏有按钮，不能否认）；
    /// ③ 跑体检和验证据要用本地工具。且不能出现「上传」（网页只读本地文件、不上传）。
    #[test]
    fn onboarding_copy_states_snapshot_load_and_tool() {
        let (what, how) = onboarding_copy();
        assert!(what.contains("冻结快照"), "第一段要说清这是快照");
        assert!(
            what.contains("载入") && what.contains("data.json"),
            "必须承认顶栏的「载入 data.json」入口，否认就是误导"
        );
        assert!(
            what.contains("证据包不跟着换"),
            "要说明载入只是看结果、证据链不跟着换"
        );
        assert!(
            how.contains("下载") && how.contains("本地") && how.contains("验证据"),
            "第二段要给出「下载工具、本地跑、验证据」的出口"
        );
        assert!(
            !what.contains("上传") && !how.contains("上传"),
            "不能出现「上传」——网页只读本地文件、不上传，写了就是撒谎"
        );
        assert!(
            !what.contains("不能输") && !what.contains("没有输入"),
            "不能再说网页没有输入口——顶栏明明有载入按钮"
        );
        // 新增的 CSV 一行：命令得跟 CLI 真实开关逐字一致（改一边忘另一边，
        // 页面就会印出一条跑不通的命令），且同样不许说「上传」。
        assert_eq!(
            text::ONBOARD_CSV_CMD,
            "assay check --csv your.csv",
            "命令字面必须对得上阶段一接的 --csv 开关"
        );
        assert!(
            !text::ONBOARD_CSV_LEAD.contains("上传") && !text::ONBOARD_CSV_TAIL.contains("上传"),
            "引导新文案也不能出现「上传」"
        );
    }

    /// 地址栏键 → 筛选字段的映射，逐键钉住。
    ///
    /// 这张表写错一个字母，症状是「链接里明明有 `st=1`，打开却没筛」——
    /// 页面不报错、也不空白，只是筛选静默失效。视图层没法在 native 下测，
    /// 所以把映射压到 `FilterValues` 这个纯值结构上。
    #[test]
    fn filter_values_map_every_url_key() {
        let v = FilterValues::parse(
            "q=%E5%85%AC%E5%AE%89&dept=%E5%AE%81%E6%B3%A2&sort=lag&st=1&em=1&mm=1",
        );
        assert_eq!(v.search, "公安");
        assert_eq!(
            v.sel.depts().collect::<Vec<_>>(),
            ["宁波"],
            "老单选键仍然算部门"
        );
        assert_eq!(v.sort, "lag");
        assert_eq!(
            v.sel.problems().collect::<Vec<_>>(),
            [
                facets::Problem::Stopped,
                facets::Problem::EmptyHigh,
                facets::Problem::SchemaMismatch
            ]
        );

        // 只有部分键时，其余必须是默认值而不是被上一份污染
        let v = FilterValues::parse("st=1");
        assert_eq!(v.search, "");
        assert_eq!(v.sel.depts().next(), None);
        assert_eq!(v.sort, "score");
        assert_eq!(
            v.sel.problems().collect::<Vec<_>>(),
            [facets::Problem::Stopped]
        );
    }

    /// 多值部门：新键 `fdp` 里逗号是分隔符，而部门名本身可能带逗号。
    /// 写错一层的症状不是报错——筛选安安静静地少了一个部门。
    #[test]
    fn multi_dept_key_survives_a_name_with_a_comma() {
        let v = FilterValues::parse("fdp=A%252CB%2C%E5%AE%81%E6%B3%A2");
        assert_eq!(v.sel.depts().collect::<Vec<_>>(), ["A,B", "宁波"]);
    }

    /// `sort=xyz` 要回落到默认模式，不是原样保留。
    ///
    /// 保留原值的后果不是排错顺序（`sort_rows` 自己也会回落），而是下拉框
    /// `<option selected=…>` 一个都匹配不上，浏览器显示第一个选项「按问题分」——
    /// 看着对，但信号里存的是一个不存在的值，下次写回地址栏又会把它带出去。
    #[test]
    fn unknown_sort_mode_falls_back_to_the_default() {
        assert_eq!(FilterValues::parse("sort=xyz").sort, "score");
        assert_eq!(FilterValues::parse("sort=").sort, "score");
        assert_eq!(FilterValues::parse("").sort, "score");
        for m in crate::select::sort::MODES {
            assert_eq!(FilterValues::parse(&format!("sort={m}")).sort, m);
        }
    }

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

    // 停更判定只在 core 做一次，页面读 `stopped` 字段。
    // 这条钉的是「页面照抄结论」而不是「页面自己判」。
    #[test]
    fn hero_claim_reads_the_exported_stopped_flag() {
        let e = crate::model::Row {
            declared_cols: 7,
            sample_cols: 92,
            stopped: true,
            lag_days: Some(35),
            ..Default::default()
        };
        let text = hero_claim_text(Some(&e));
        assert!(text.contains("平台标了停更"), "{text}");
        assert!(text.contains("距上次更新 35 天"), "{text}");
        assert!(!text.contains("两年"), "lag 只有 35 天，{text}");
    }

    /// 前端不许再从 `updateCycle` 原始值里自己判停更。
    ///
    /// 以前这里是第二把尺子：平台多一种停更写法（或用 `999` 之外的码），
    /// 页面和报告就会对同一条给出两个结论，而且都不报错。现在只有 core 判，
    /// 页面拿到 `stopped=false` 就照 false 显示——哪怕原始码长得像停更。
    #[test]
    fn a_raw_cycle_code_alone_never_becomes_a_stopped_conclusion() {
        let e = crate::model::Row {
            declared_cols: 7,
            sample_cols: 92,
            update_cycle: serde_json::json!("999"),
            stopped: false,
            lag_days: Some(35),
            ..Default::default()
        };
        let text = hero_claim_text(Some(&e));
        assert!(
            !text.contains("平台标了停更"),
            "前端自己判停更了，这是第二把尺子：{text}"
        );
        assert!(!text.contains("每年更新"), "999 被误译成更新周期：{text}");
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
        assert_eq!(hero_claim_text(None), text::HERO_NONE);
    }
}
