//! 全站共享基础设施：路由解析、格式化、滚动、分页条、榜单行组件。
//! 这些被多个视图复用，放在独立的底层模块里保证依赖单向（视图 → shell，不反向）。
//!
//! 页脚（W018）与顶栏（W017）已经搬进 `ui/`：它们只描述「长什么样」，
//! 不持有状态，也没有浏览器 API——放在这里的代价是每改一句文案都要重新
//! 读一遍跟它无关的路由代码。

use crate::model::{CheckRow, Row};
use crate::pager;
use crate::ui::copy::table as text;
use crate::ui::dataset_row;
use leptos::prelude::*;

// W004：URL 编解码与数字格式化已经搬走，这里只留转发。
//
// 调用方（`app.rs` / `views/*`）仍然写 `shell::fmt_num`、`shell::urlencoding`，
// 搬家不改二十几处引用；每一行都是 `pub(crate) use`，**没有第二份实现**——
// 两份实现的后果不是报错，而是某天只改了一处，两个页面开始给出不同的数字。
pub(crate) use crate::format::num::fmt_num;
pub(crate) use crate::state::url::{
    decode, hash_query_page, hash_query_string, query_page, query_value, set_page_in_hash,
    set_query_in_hash, urlencoding,
};

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Route {
    List,
    Detail(String),
    Proof(String),
    Dept(String),
    Depts,
    Proofs,
    Checks,
    /// 批次对比（`#/compare?a=…&b=…`）。两批的参数走查询串：日期只有数字与连字符，
    /// 不必占路径段，也让「只有一页」的路由不用再学带参数的形式。
    Compare,
    /// 认不出来的路径。**不再**落回 `List`：落回榜单会让读者以为地址是有效的，
    /// 只是内容不对；之后他照那个形状再写一遍，还是错。视图在 `views/notfound.rs`。
    NotFound,
}

pub(crate) fn parse_route(hash: &str) -> Route {
    let h = hash.trim_start_matches('#').trim_start_matches('/');
    // 先把 query 整段剥掉，再拿路径做匹配。
    //
    // 原来是各分支自己 `split('?')`，而 `depts` / `proofs` / `checks` 三个分支
    // 拿的是**精确相等**：`#/depts?dp=2` 不等于 `"depts"`，一路滑到末尾变成
    // `Route::List`。表现出来的症状是「点了部门页的下一页，页面跳回榜单」——
    // 而链接本身看着完全正常。剥一次就够，不给下一个分支留同样的坑。
    let path = h.split('?').next().unwrap_or("");
    if let Some(rest) = path.strip_prefix("detail/") {
        return Route::Detail(decode(rest));
    }
    if let Some(rest) = path.strip_prefix("proof/") {
        return Route::Proof(decode(rest));
    }
    if let Some(rest) = path.strip_prefix("dept/") {
        // 部门名里有中文和空格，链接里是 encodeURIComponent 过的
        return Route::Dept(decode(rest));
    }
    if path == "checks" {
        return Route::Checks;
    }
    // 批次对比：两批在查询串里（`?a=…&b=…`），路径只要认得出这一页。
    // 缺参数也照样进视图——「缺 A 批」这句话得由视图说，路由不该替它拒绝。
    if path == "compare" {
        return Route::Compare;
    }
    // 列表级视图：部门榜 / 证明索引。放在单条路由之后，避免吃掉 detail/dept 前缀。
    if path == "depts" {
        return Route::Depts;
    }
    if path == "proofs" {
        return Route::Proofs;
    }
    // 空路径是首页：`#`、`#/`、`#/?p=20` 都是它。
    if path.is_empty() {
        return Route::List;
    }
    // 剩下的都认不出来。落 `NotFound`，由 `views/notfound.rs` 明说「这条链接不存在」。
    // 此前这里回 `Route::List`，链接打错和首页长得一模一样，读者只会觉得「页面内容不对」。
    Route::NotFound
}

/// `web_sys::window()` 的 native 安全版。
///
/// 非 wasm 目标上直接叫 `web_sys::window()` 会 panic（`js_sys` 的全局对象是 wasm
/// 静态导入，native 下取不到）。视图要能在 `cargo test` 里整页渲染，取窗口就统一
/// 走这里：wasm 下与原来逐字等价，native 下给 `None`——调用方本来就都按
/// 「拿不到窗口」处理。
pub(crate) fn window() -> Option<web_sys::Window> {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        None
    }
}

/// 等一帧再滚到某个锚点。路由是 hash、视图是现渲染的，浏览器不会等元素出现，
/// 立刻滚就是滚个空，所以延迟一个事件循环。
///
/// 偏移由 CSS 的 `scroll-margin-top` 负责——顶栏与筛选条是 sticky 的，
/// 直接 `scrollIntoView` 会让它们盖住目标的前 76px。
pub(crate) fn scroll_to_id_after_render(id: impl Into<String>) {
    scroll_to_id(id, true);
}

/// 同一件事，但**不做平滑滚动**。
///
/// 给「跳到某一行源码」这类定位用：文件里的一行没有「附近」可言，动画只是多等一会儿；
/// 而且系统开了「减弱动效」时，平滑滚动本身就是不适来源——不做动画天然尊重这个偏好，
/// 比先读 `prefers-reduced-motion` 再分岔更简单，也少一个会读错的地方。
pub(crate) fn scroll_to_id_instant(id: impl Into<String>) {
    scroll_to_id(id, false);
}

fn scroll_to_id(id: impl Into<String>, smooth: bool) {
    use wasm_bindgen::prelude::*;
    let id: String = id.into();
    let cb = Closure::<dyn FnMut()>::new(move || {
        let el = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id(&id));
        if let Some(el) = el {
            let _ = el.dyn_ref::<web_sys::Element>().map(|e| {
                e.scroll_into_view_with_bool(smooth);
            });
        }
    });
    if let Some(w) = web_sys::window() {
        let _ =
            w.set_timeout_with_callback_and_timeout_and_arguments_0(cb.as_ref().unchecked_ref(), 0);
    }
    cb.forget();
}

/// 首屏 CTA / 目录行 → 详情页的证据锚点。
///
/// 段名只写在 `state::anchors` 一处：这里再写一遍字面量，改锚点时这一处就会
/// 漏掉，而症状是「点按钮什么也不发生」。
pub(crate) fn scroll_to_evidence() {
    crate::state::anchors::scroll_to(crate::state::anchors::Section::Evidence);
}

/// 规则视图里被 `?hl=` 点名的那一条，滚过去并高亮。
///
/// 为什么用查询参数而不是 `#/checks#check-xxx`：我们已经有一个 `#` 在 hash 里，
/// 再写一个 `#` 浏览器会当成第二个片段标识，路由拿到的还是 `#/checks`，
/// 高亮信息在到路由之前就丢了。查询参数进得去 `hash_query_string`，也就进得去测试。
pub(crate) fn scroll_to_rule(hl: &str) {
    scroll_to_id_after_render(format!("check-{hl}"));
}

/// 从查询串里取要高亮的规则 id。**纯函数**，native 可测。
///
/// 只有字符集合法的 id 才认（小写字母、数字、连字符）：地址栏是手改得动的，
/// `?hl=<script>` 会被拼进 `id` 属性，虽然 Leptos 会转义，但「多一条莫名其妙的
/// 高亮」比「什么都不高亮」更难排查。空串与缺键都返回 `None`。
pub(crate) fn highlight_id(query: &str) -> Option<String> {
    let raw = query.split('&').find_map(|kv| {
        kv.split_once('=')
            .filter(|(k, _)| *k == "hl")
            .map(|(_, v)| v)
    })?;
    let ok = !raw.is_empty()
        && raw
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    ok.then(|| raw.to_string())
}

/// 榜单行的每个小标签都指向一条判定规则。id 只写在这里——`row_view` 引用常量，
/// 单测拿 `RULE_IDS` 去和 `crates/core/src/checks.rs` 对账。
///
/// 为什么要绕这一道：写错一个字母不会编译失败，页面上只会得到一个点过去
/// 滚不到任何地方的高亮，比不给链接更糟。表在只一处，才有「对账」这件事可做。
pub(crate) const RULE_STOPPED: &str = "stopped-update";
pub(crate) const RULE_EMPTY_RATE: &str = "empty-rate-high";
pub(crate) const RULE_ALL_EMPTY: &str = "all-empty-column";
pub(crate) const RULE_SCHEMA_COUNT: &str = "schema-count";

/// 上面四条规则的全集，只给单测对账用（`const fn` 拼不出来，只能手写一遍再断言不重复）。
/// `cfg(test)` 是故意的：生产代码里没有任何地方该遍历它们——用得上的是上面四个常量，
/// 留一个没人用的全集在产物里，只会诱使后来的人「顺手」再抄一份。
#[cfg(test)]
pub(crate) const RULE_IDS: &[&str] = &[
    RULE_STOPPED,
    RULE_EMPTY_RATE,
    RULE_ALL_EMPTY,
    RULE_SCHEMA_COUNT,
];

/// 某个规则在规则视图里的地址。
pub(crate) fn rule_href(check_id: &str) -> String {
    format!("#/checks?hl={check_id}")
}

/// 分页条：报清「第几条到第几条 / 共几条」，再给翻页。
///
/// 一页以内不渲染。没有可翻的时候摆一排灰按钮是纯噪声，而「筛出 3 条」那句话
/// 已经在筛选提示里写清了。
///
/// 条数必须写出来：分页把 500 行切成 20 屏，读者随时要能回答「我看到的这段
/// 在总量里是哪一截」。只给页码、不给区间，等于让人自己乘。
///
/// `anchor` 是翻页后要滚回的容器 id：不滚的话读者点「下一页」会停在**上一页的末尾**，
/// 一屏之内看不到任何新内容，会以为按钮坏了——这是分页最常见的可感知故障。
/// `label` 是给读屏用的导航名：三处列表共用同一套按钮，名字不区分等于让人不知道自己在翻哪一页。
///
/// `query_key` 是页码在地址栏里的键名（`p` / `dp` / `pp` / `gp`）。翻页时写回地址栏，
/// 刷新和分享才不会把人送回第 1 页。四个列表各一个键，是因为四份页码各活各的：
/// 共用一个键的话，在部门索引第 3 页刷新，榜单也会被初始化成第 3 页。
pub(crate) fn pager_nav(
    total: usize,
    cur: usize,
    page: RwSignal<usize>,
    anchor: &'static str,
    label: &'static str,
    query_key: &'static str,
) -> Option<AnyView> {
    let pages = pager::page_count(total);
    if pages <= 1 {
        return None;
    }
    let (start, end) = pager::bounds(total, cur);
    let go = move |p: usize| {
        page.set(p);
        set_page_in_hash(query_key, p);
        scroll_to_id_after_render(anchor);
    };
    // 首末页的边界先算成 bool：`disabled=cur > 1` 这种写在标签里会让
    // view! 把 `>` 当成标签结束符，编译器报的却是「找不到函数 pages」。
    let (at_first, at_last) = (cur <= 1, cur >= pages);
    let prev = move |_| {
        if !at_first {
            go(cur - 1);
        }
    };
    let next = move |_| {
        if !at_last {
            go(cur + 1);
        }
    };
    let links = pager::page_links(cur, pages)
        .into_iter()
        .map(|link| match link {
            Some(p) => view! {
                <button class=if p == cur { "pgbtn on" } else { "pgbtn" }
                    aria-label=format!("第 {p} 页")
                    aria-current=if p == cur { "page" } else { "false" }
                    on:click=move |_| if p != cur { go(p) }>{p.to_string()}</button>
            }
            .into_any(),
            None => view! { <span class="pggap" aria-hidden="true">"…"</span> }.into_any(),
        })
        .collect_view();
    // 页码条收成窗口时，中间那些页只能从这里直达。
    let jump = pager::needs_jump(pages).then(|| {
        let opts = (1..=pages)
            .map(|p| {
                view! {
                    <option value=p.to_string() selected=p == cur>{p.to_string()}</option>
                }
            })
            .collect_view();
        view! {
            <label class="pgjump">
                "跳至"
                <select aria-label="跳至指定页" on:change=move |e| {
                    if let Ok(p) = event_target_value(&e).parse::<usize>() {
                        go(p);
                    }
                }>{opts}</select>
                "页"
            </label>
        }
    });
    Some(
        view! {
            <nav class="pager" aria-label=label>
                {/* 翻页是离散动作，屏幕阅读器用户需要听到「翻到哪了」——视觉用户一眼
                    就能看到页码，听觉用户只有这一行文字。`polite` 是 `role="status"`
                    的隐含值，不会打断正在读的内容。 */}
                <p class="pager-count" role="status">
                    "第 " <b>{format!("{}-{}", fmt_num(start as u64 + 1), fmt_num(end as u64))}</b>
                    " 条，共 " <b>{fmt_num(total as u64)}</b> " 条"
                </p>
                <div class="pager-btns">
                    <button class="pgbtn" aria-label="上一页" disabled=at_first on:click=prev>
                        "← 上一页"
                    </button>
                    {links}
                    <button class="pgbtn" aria-label="下一页" disabled=at_last on:click=next>
                        "下一页 →"
                    </button>
                    {jump}
                </div>
            </nav>
        }
        .into_any(),
    )
}

/// 10 条检查项的表格。榜单页尾和 `#/checks` 共用同一份渲染，
/// 避免两处阈值文案各写一遍就分叉。
pub(crate) fn checks_section(
    checks: &[CheckRow],
    total_checked: u64,
    shown: usize,
) -> impl IntoView {
    // 被 `?hl=` 点名的那一条：加 `id` 是为了能被滚到，加 `hit` 是为了落地后看得见。
    // 两个都做：只滚不亮，读者会以为自己点错了；只亮不滚，规则表一屏就四五行，
    // 高亮落在屏幕外等于没做。
    let hl = highlight_id(&hash_query_string());
    let rows_view = checks
        .iter()
        .map(|c| {
            let share = if c.of == 0 {
                String::new()
            } else {
                format!("{:.1}%", c.hits as f64 / c.of as f64 * 100.0)
            };
            // 计分方式看 `rule`，不看 `weight`：`empty-rate-high` 的 weight 是 0，
            // 但它按空值率斜率最多贡献 3 分。拿 0 当「不计分」的哨兵会把它印成
            // 「只标注」，和同一行的 note（「按空值率×6 计分」）当场打脸（D47）。
            let weight = match c.rule.as_str() {
                "annotate" => "只标注".to_string(),
                // 斜率的具体数值写在 note 里（「×6，上限 3」），这里只说清「怎么算」，
                // 不复制一份会过期的数字。
                "slope" => "按斜率".to_string(),
                _ => format!("+{}", c.weight),
            };
            let highlight = if hl.as_deref() == Some(c.id.as_str()) {
                "hit"
            } else {
                ""
            };
            view! {
                <tr id=format!("check-{}", c.id) class=highlight>
                    <td class="c-dim">{c.dim.clone()}</td>
                    <td class="c-title">
                        {c.title.clone()}
                        <span class="c-id">{c.id.clone()}</span>
                        {(!c.note.is_empty()).then(|| view! { <span class="c-note">{c.note.clone()}</span> })}
                    </td>
                    <td class="c-hit">{fmt_num(c.hits)}<span class="c-share">{share}</span></td>
                    <td class="c-w">{weight}</td>
                </tr>
            }
        })
        .collect_view();

    view! {
        <section class="checks" id="checks">
            <h2>"我们查了这 "{checks.len()}" 条，阈值全在这里"</h2>
            <p class="hint">
                "目录里每个数字都出自这张表。命中数的分母是全量 "{fmt_num(total_checked)}
                " 条，不是目录只展示的前 "{shown.to_string()}" 条。"
                "「事实标记」是命中项加权得到的排序键，只用来把事实排先后，不是评分——"
                "不参与排序就该明说，而不是让人猜。"
            </p>
            <div class="tablewrap">
                <table class="checktable">
                    <thead>
                        <tr><th>"维度"</th><th>"检查项"</th><th>"命中"</th><th>"权重"</th></tr>
                    </thead>
                    <tbody>{rows_view}</tbody>
                </table>
            </div>
            <p class="hint">
                "机器可读的版本：" <code>"assay checks --json"</code>
                " 或 data.json 的 "<code>"checks"</code>
                " 字段；定义源码在 "<code>"crates/core/src/checks.rs"</code>
                "。改阈值就是改结论，所以只允许在那里改一次。"
            </p>
        </section>
    }
}

/// 一行里可以复用的几段：名称、副行、标签。表格排布与 `<div>` 排布各取所需。
///
/// 两套排布（`row_view` 的 div 栅格、`row_cells` 的表格格）如果各拼一遍标签，
/// 文案会先分叉、再由某次「顺手改一处」彻底走岔。所以分的是**壳**，不是内容：
/// 这里产出的三块视图两种排布共用，谁也不再自己拼一遍 chip。
pub(crate) struct RowParts {
    /// 状态类名（`bad` / `warn` / 空串）。左描边用，不是内容是状态。
    pub flash: &'static str,
    pub href: String,
    pub id: String,
    pub name: AnyView,
    pub meta: AnyView,
    pub chips: AnyView,
}

/// 把一行拆成可复用的几段。`query` 只用于高亮命中段；没有搜索上下文的列表传空串。
pub(crate) fn row_parts(r: &Row, query: &str) -> RowParts {
    let id = r.id.clone();
    let href = format!("#/detail/{}", urlencoding(&id));
    // 名称与部门是行里唯一可见的两段可搜文本，命中就标在这两段上。
    let name_runs = crate::select::highlight::segments(&r.name, query);
    let dept_runs = crate::select::highlight::segments(&r.dept, query);
    // 这一行能出现在名单里，只可能是某个词命中了它的名称、部门或 AI 解读。
    // 前两段都没标出东西，那命中就只可能在后一段——不说话的话，读者看到的是一行
    // 「筛出来了，但看不出为什么」的结果，而且会怀疑筛选是不是坏的。
    let note_only = !query.trim().is_empty()
        && !name_runs.iter().any(|s| s.hit)
        && !dept_runs.iter().any(|s| s.hit);
    let flash = if r.score >= 8.0 {
        "bad"
    } else if r.score >= 5.0 {
        "warn"
    } else {
        ""
    };
    // (样式, 文案, 规则 id)。规则 id 为 `None` 的标签不是结论，只是状态
    // （「已证」说的是这份数据有证明，不是哪条检查项命中），不做成链接——
    // 让人点进规则表找不到东西，比不给链接更糟。
    let mut chips: Vec<(&str, String, Option<&'static str>)> = Vec::new();
    // 「停更」用琥珀不用红：这是平台自己声明的状态，不是我们查出的「说的和给的不一样」。
    // 整页十几行都挂着红标签时，红就不再指向那个真正要证明的不一致了（D30 同一条口径）。
    if r.stopped {
        chips.push(("chip warn", "停更".into(), Some(RULE_STOPPED)));
    }
    if r.empty_rate > 0.0 {
        chips.push((
            "chip",
            format!("空值 {:.1}%", r.empty_pct()),
            Some(RULE_EMPTY_RATE),
        ));
    }
    if r.all_empty_cols > 0 {
        chips.push((
            "chip",
            format!("{} 列全空", r.all_empty_cols),
            Some(RULE_ALL_EMPTY),
        ));
    }
    if r.declared_cols != r.sample_cols {
        chips.push((
            "chip",
            format!("列数 {}→{}", r.declared_cols, r.sample_cols),
            Some(RULE_SCHEMA_COUNT),
        ));
    }
    if r.proof.is_some() {
        chips.push(("chip ok", "已证".into(), None));
    }
    let cycle = r.cycle_label();
    let score = format!("{:.1}", r.score);
    let meta = view! {
        {marked(dept_runs)} " · " {cycle} " · 事实标记 " {score}
        {note_only.then(|| view! {
            <span class="hit-why" title="关键词只出现在 AI 解读正文里，行里只标出能标的两段">
                " · AI 解读里命中"
            </span>
        })}
    };
    let chips = view! {
        <div class="chips">
            {chips.into_iter().map(|(c, t, rule)| match rule {
                Some(rule) => view! {
                    <a class=c href=rule_href(rule) title="这条标签出自哪条判定规则">{t}</a>
                }.into_any(),
                None => view! { <span class=c>{t}</span> }.into_any(),
            }).collect_view()}
        </div>
    };
    RowParts {
        flash,
        href,
        id,
        name: marked(name_runs),
        meta: meta.into_any(),
        chips: chips.into_any(),
    }
}

/// 榜单一行。
///
/// 行不再是整块 `<a>`：小标签要各自跳到规则表，而 `<a>` 里套 `<a>` 是非法嵌套，
/// 浏览器会替我们把内层拆出去（于是标签脱离那一行，点哪都不对）。所以行是
/// `<div>`，可点的东西只剩两个：标题链接和每个标签链接——都是真链接，
/// 键盘能 Tab 到、能右键「在新标签打开」，不需要额外补 `role`。
///
/// `query` 只用于高亮命中段。没有搜索上下文的列表（详情页相关条目、看板小榜）
/// 传空串：空查询切出零个命中段，渲染出来的就是原文。
pub(crate) fn row_view(i: usize, r: Row, route: RwSignal<Route>, query: &str) -> impl IntoView {
    let p = row_parts(&r, query);
    let id = p.id.clone();
    let class = if p.flash.is_empty() {
        "row".to_string()
    } else {
        format!("row {}", p.flash)
    };
    let RowParts {
        href,
        name,
        meta,
        chips,
        flash,
        ..
    } = p;
    let dot = (!flash.is_empty())
        .then(|| view! { <span class=format!("row-dot {flash}") aria-hidden="true"></span> });
    view! {
        <div class=class>
            <span class="no-cell">
                {dot}
                <span class="num">{i + 1}</span>
            </span>
            <div class="main">
                <a class="rowlink" href=href on:click=move |_| { route.set(Route::Detail(id.clone())); }>
                    <div class="name">{name}</div>
                    <div class="meta">{meta}</div>
                </a>
            </div>
            {chips}
        </div>
    }
}

/// 同一行的表格格：`(状态类名, 各列格子)`。
///
/// 格子顺序**必须**与 `ui::table::BOARD_COLUMNS` 一致
/// （名称 / 样本量 / 空值率 / 停更天数 / 标签）；序号列不给格子——那一列由表格
/// 按全局序号自己填，`fit` 会补洞也会截多。
///
/// 三个读数走 `ui::dataset_row` 的格子函数，不在这里就地拼：小数位、缺值与
/// 「0 不是缺值」那几条口径在那边一次钉死并单测，视图只负责把类名挂上去。
pub(crate) fn row_cells(
    r: &Row,
    route: RwSignal<Route>,
    query: &str,
) -> (&'static str, Vec<AnyView>) {
    let p = row_parts(r, query);
    let id = p.id.clone();
    let name = view! {
        <a class="rowlink" href=p.href on:click=move |_| { route.set(Route::Detail(id.clone())); }>
            <div class="name">{p.name}</div>
            <div class="meta">{p.meta}</div>
        </a>
    };
    // 读数列的 `<td>` 类名由列定义给（`c-num` 负责右对齐），这里只再挂文案类。
    let num = |cell: dataset_row::Cell| {
        let class = cell.class();
        let text = cell.text().to_string();
        let gap = cell.is_gap();
        view! {
            <span class=class aria-label=gap.then_some(text::CELL_GAP_LABEL)>{text}</span>
        }
        .into_any()
    };
    (
        p.flash,
        vec![
            name.into_any(),
            num(dataset_row::sample_cell(r.sample_rows)),
            num(dataset_row::rate_cell(r.empty_rate, r.has_preview == 1)),
            num(dataset_row::lag_cell(r.lag_days)),
            p.chips,
        ],
    )
}

/// 把切好的片段渲染成「原文 + `<mark>`」。
///
/// 不拼 HTML 字符串：数据集名里可能出现 `<`、`&`，那些字符作为文本节点交给 Leptos，
/// 转义只做一次。没命中的片段也走文本节点——它们本来就是原文，多包一层 `<span>`
/// 只会让 `text-overflow: ellipsis` 多几个盒子要算。
fn marked(segs: Vec<crate::select::highlight::Segment<'_>>) -> AnyView {
    segs.into_iter()
        .map(|s| match s.hit {
            true => view! { <mark>{s.text.to_string()}</mark> }.into_any(),
            false => s.text.to_string().into_any(),
        })
        .collect_view()
        .into_any()
}

/// 判定规则页底部的「边界声明」：把 SUBMISSION.md 的「不声称的部分」放到读者眼前。
/// 抽成纯函数是为了用单测锁住口径——网页一旦写出「证明数据没问题」就是撒谎。
pub(crate) fn boundary_notice() -> &'static [(&'static str, &'static str)] {
    &[
        (
            "不评价准确性",
            "没有权威源可比对，硬评就是编。报告里写「不评价」，不是 0 分。",
        ),
        (
            "样例级",
            "体检基于表头 + 5 行样例，不是全量 2.26 亿行。样例足以暴露声明与实际的列数不一致。",
        ),
        (
            "不证明数据为真",
            "证明对象是「从这份快照推出的计数」，快照本身真伪不在范围内。",
        ),
        (
            "不假设商业模式",
            "先证明有人愿意为可验证的报告付钱，不预先设计收费与账号。",
        ),
    ]
}

/// 首屏「字段对照有效性」一句话。缺计数就不渲染（返回 `None`）。
///
/// 口径：只有清单来自**独立声明**（`catalog-csv` / `detail`）才算「对照有效」；
/// `sample-header` 与样例同源，它那条对照是重言式——两边本来就是同一张表头，
/// 命中数不是「字段一致」的结论。把这类混进分母，页面就会显示一个漂亮然而
/// 没有信息量的「全一致」。
///
/// 未知来源单列而不并入分母：新平台多一种来源写法时，页面说「N 条来源未计入」
/// 比悄悄把它算成「有效」诚实。整张表都没有独立声明时也照实说（0/N），
/// 那句 0 本身就是要传达的信息。
pub(crate) fn compare_validity_text(
    counts: &std::collections::BTreeMap<String, u64>,
) -> Option<String> {
    let total: u64 = counts.values().sum();
    if total == 0 {
        // **最该说话的时候不能沉默。** 页面上「声明列数与实际不符：0」照常印着，
        // 这里若返回 `None`（整块不渲染），读者只会看到那个 0，并把它读成
        // 「字段全对」。另一批 2,781 条那批就是：一个字段清单都没有，
        // `schemaMismatch` 是 0/0，首屏一片安静。
        return Some(
            "字段对照：本批没有任何字段清单来源（平台只给了字段数或表头），\
             所以「声明列数与实际不符」的命中数是 0/0，不是「字段全对」。"
                .to_string(),
        );
    }
    let sample_only = counts.get("sample-header").copied().unwrap_or(0);
    let independent: u64 = counts
        .iter()
        .filter(|(k, _)| k.as_str() != "sample-header")
        .filter(|(k, _)| matches!(k.as_str(), "catalog-csv" | "detail"))
        .map(|(_, v)| *v)
        .sum();
    let unknown = total - sample_only - independent;

    let mut text = format!("字段对照有效 {independent}/{total} 条");
    if sample_only > 0 {
        text.push_str(&format!(
            "；其余 {sample_only} 条的字段清单取自样例表头，与样例同源——只能证明表头自洽，不能读作「字段一致」"
        ));
    }
    if unknown > 0 {
        text.push_str(&format!("；另有 {unknown} 条来源未标注，未计入有效"));
    }
    Some(format!("{text}。"))
}

/// 时效性那一行：`claimedCycleOverdue` 的分子必须有分母陪着出现。
///
/// 首屏下面有个「超过 90 天未更新（N 个）」，那是**绝对天数**；「逾期」是
/// **相对各条自己声称的周期**。两个数挨着放会互相打脸（另一批 2,781 条：
/// 超 90 天 2,381 条，逾期只有 162 条），所以这一行的第一句就要把口径挑明。
///
/// `undecided > 0` 时必须写出「判不了不等于没问题」。这不是免责话术：
/// 判不了的那些条目本轮确实没有时效结论，页面若不写，读者会把它们读进
/// 「未逾期」的分母里——逾期率被稀释成一个看着很漂亮的假数字。
pub(crate) fn timeliness_text(t: Option<&crate::model::Timeliness>) -> Option<String> {
    let t = t?;
    if t.total == 0 {
        return None;
    }
    let mut text = format!(
        "时效性：{} 条里可判 {} 条（逾期 {}）——逾期按各条自己声称的周期算，\
         与上面「超 90 天未更新」的绝对天数不是一回事",
        t.total, t.decided, t.overdue
    );
    if t.undecided > 0 {
        text.push_str(&format!(
            "；其余 {} 条判不了，本轮没有时效结论，不能读作「未逾期」",
            t.undecided
        ));
        let writings = top_writings(&t.undecided_by_writing, 4);
        if !writings.is_empty() {
            text.push_str(&format!("（主要是这些写法：{writings}）"));
        }
    }
    Some(format!("{text}。"))
}

/// 取条数最多的前 `n` 种写法。并列时按写法的字典序——排序必须稳定，
/// 否则同一份数据两次渲染会给出不同的顺序，页面截图没法比对。
fn top_writings(m: &std::collections::BTreeMap<String, u64>, n: usize) -> String {
    let mut v: Vec<(&String, &u64)> = m.iter().collect();
    v.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    v.into_iter()
        .take(n)
        .map(|(w, c)| format!("「{w}」{c}"))
        .collect::<Vec<_>>()
        .join(" / ")
}

/// 可选天数 → 页面上的数字位。`None` 印 `—`，`Some(0)` 照实印 `0`。
///
/// 这两个必须分开：滞后中位数 `0` 天是真实结论（全都在今天更新），
/// `null` 是「一条都算不出滞后天数」——把它们印成同一个 `0`，
/// 等于把「无法测量」写成「表现最好」。
/// 百分比与标签拼接同理收在 `ui::kpi`（W037）；这里只留仍在被引用的天数口径。
pub(crate) fn days_or_dash(v: Option<i64>) -> String {
    match v {
        Some(d) => d.to_string(),
        None => "—".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 榜单标签指向的规则必须真的存在。写错一个字母不会编译失败，
    // 页面上只会得到一个滚不到任何地方的高亮——比不给链接更糟。
    // 规则 id 在 core 里，前端刻意不依赖 core（wasm 体积），所以按源码文本核：
    // `include_str!` 在编译期把两边的字面量对上，多引一套类型依赖换不来这条断言。
    #[test]
    fn every_chip_rule_is_a_real_registered_check() {
        let registry = include_str!("../../core/src/checks.rs");
        for id in RULE_IDS {
            assert!(
                registry.contains(&format!("id: \"{id}\"")),
                "榜单标签指向的规则 {id} 不在 crates/core/src/checks.rs 里注册过"
            );
        }
    }

    #[test]
    fn chip_rule_ids_are_unique_and_complete() {
        let mut ids: Vec<&str> = RULE_IDS.to_vec();
        assert_eq!(ids.len(), 4, "四个标签各一条规则，少一条就是漏了哪个标签");
        ids.sort_unstable();
        let before = ids.len();
        ids.dedup();
        assert_eq!(before, ids.len(), "RULE_IDS 里有重复的规则 id");
    }

    // 规则表每行都要有锚点，否则 `?hl=` 滚不到。这条断言防的是「重构表格时顺手
    // 把 id 去掉」：去掉之后页面照常渲染，只是再点标签也滚不动，没人会发现。
    #[test]
    fn checks_table_rows_carry_anchor_ids() {
        let page = include_str!("shell.rs");
        assert!(
            page.contains(r#"id=format!("check-{}", c.id)"#),
            "规则表的行没有 id=check-<规则id>，榜单标签点过来无处可落"
        );
    }

    #[test]
    fn highlight_id_accepts_only_plain_slugs() {
        assert_eq!(
            highlight_id("hl=stopped-update").as_deref(),
            Some("stopped-update")
        );
        assert_eq!(
            highlight_id("p=2&hl=schema-count").as_deref(),
            Some("schema-count")
        );
        assert_eq!(highlight_id("hl="), None);
        assert_eq!(highlight_id("hl=Stopped"), None, "大写不是合法 id");
        assert_eq!(highlight_id("hl=a%20b"), None, "编码过的值不解码就当没有");
        assert_eq!(highlight_id("p=2"), None);
        assert_eq!(highlight_id(""), None);
    }

    #[test]
    fn rule_href_points_at_the_checks_view() {
        // 这个地址能被路由认成 checks 由 app.rs 的 parse_route 测试兜着
        // （`assert_eq!(parse_route("#/checks?x=1"), Route::Checks)`）。
        assert_eq!(rule_href("stopped-update"), "#/checks?hl=stopped-update");
    }

    // 边界声明是产品的诚实底线：四条必须都在，且不得出现「证明数据没问题」这类反向承诺。
    #[test]
    fn boundary_notice_states_all_four_limits_without_false_claims() {
        let notice = boundary_notice();
        assert_eq!(notice.len(), 4);
        let joined = notice
            .iter()
            .map(|(t, d)| format!("{t}{d}"))
            .collect::<Vec<_>>()
            .join("\n");
        for key in ["不评价准确性", "样例级", "不证明数据为真", "不假设商业模式"]
        {
            assert!(joined.contains(key), "边界声明缺了: {key}");
        }
        for lie in ["证明数据没问题", "保证数据为真", "绝对准确"] {
            assert!(!joined.contains(lie), "边界声明出现了虚假承诺: {lie}");
        }
    }

    // 部门名里有中文和空格，链接是 encodeURIComponent 过的。
    // 这条路径一旦解析错，页面上会显示一串 %E5%AE%81…，而且不报错。
    #[test]
    fn dept_route_decodes_percent_escapes() {
        assert_eq!(
            parse_route("#/dept/%E5%AE%81%E6%B3%A2%E5%B8%82%E7%BB%9F%E8%AE%A1%E5%B1%80"),
            Route::Dept("宁波市统计局".into())
        );
    }

    #[test]
    fn dept_route_drops_query_string() {
        assert_eq!(parse_route("#/dept/foo?x=1"), Route::Dept("foo".into()));
    }

    // `dept/` 与 `detail/` 都以 d 开头，改前缀顺序时容易互相吃掉。
    #[test]
    fn detail_route_still_wins_over_dept() {
        assert_eq!(parse_route("#/detail/abc"), Route::Detail("abc".into()));
        assert_eq!(parse_route("#/proof/abc"), Route::Proof("abc".into()));
    }

    #[test]
    fn dept_without_slash_is_not_a_dept_page() {
        // 缺斜杠认不出是哪一条，交给 404；空 hash 仍然是首页。
        assert_eq!(parse_route("#/dept"), Route::NotFound);
        assert_eq!(parse_route(""), Route::List);
        assert_eq!(parse_route("#/"), Route::List);
    }

    // 顶栏两个新入口必须能解析，否则点「部门」「证明」只会回到榜单。
    #[test]
    fn index_routes_parse() {
        assert_eq!(parse_route("#/depts"), Route::Depts);
        assert_eq!(parse_route("#/proofs"), Route::Proofs);
    }

    // 单条路由不能被列表路由吃掉：`dept/` 前缀 must win over `depts`。
    #[test]
    fn single_item_routes_win_over_index_routes() {
        assert_eq!(parse_route("#/dept/foo"), Route::Dept("foo".into()));
        assert_eq!(parse_route("#/proof/foo"), Route::Proof("foo".into()));
    }

    /// 列表级视图带上 query 之后**必须还是它自己**。
    ///
    /// 这是页号进地址栏的前提：`#/depts?dp=2` 曾一路滑到 `Route::List`，
    /// 症状是「点了部门页的下一页，页面跳回榜单」，而链接看起来完全正常——
    /// 只有 `depts` / `proofs` / `checks` 三个分支拿精确相等做判断，踩得到。
    #[test]
    fn index_routes_survive_a_query_string() {
        assert_eq!(parse_route("#/depts?dp=2"), Route::Depts);
        assert_eq!(parse_route("#/proofs?pp=16"), Route::Proofs);
        assert_eq!(parse_route("#/checks?x=1"), Route::Checks);
        assert_eq!(parse_route("#/?p=20"), Route::List);
        assert_eq!(parse_route("#/detail/abc?p=3"), Route::Detail("abc".into()));
    }

    /// 对比页：两批在查询串里，路由必须认得出这一页；**缺参数也要进**，
    /// 「缺哪一批」由视图说，路由替它拒绝的话读者只会看到 404。
    #[test]
    fn compare_route_parses_with_and_without_its_batches() {
        assert_eq!(parse_route("#/compare"), Route::Compare);
        assert_eq!(
            parse_route("#/compare?a=2026-11-14&b=2026-11-21"),
            Route::Compare
        );
        assert_eq!(parse_route("#/compare?b=2026-11-21"), Route::Compare);
    }

    // ---- T042：首屏「字段对照有效性」 ----

    fn counts(pairs: &[(&str, u64)]) -> std::collections::BTreeMap<String, u64> {
        pairs.iter().map(|(k, v)| ((*k).to_string(), *v)).collect()
    }

    /// 只有独立声明（catalog-csv / detail）算有效；sample-header 不算。
    #[test]
    fn compare_validity_only_counts_independent_declarations() {
        let t = compare_validity_text(&counts(&[
            ("catalog-csv", 20),
            ("detail", 3),
            ("sample-header", 7),
        ]))
        .expect("有计数就该渲染");
        assert!(t.contains("23/30"), "有效数算错了：{t}");
        assert!(t.contains("采样") || t.contains("样例表头"), "{t}");
        assert!(t.contains("不能读作"), "必须说清重言式那条口径：{t}");
    }

    /// 一条声明都没有时，**必须说话**——这是这一行存在的理由。
    ///
    /// 原实现返回 `None`（整块不渲染），理由是「不猜」。但版面不会因此变安静：
    /// 「声明列数与实际不符：0」照常印在下面，读者看到的是一个没有注解的 0。
    /// 沉默在这里等于替这批数据背书。
    #[test]
    fn compare_validity_speaks_up_when_there_is_no_basis_at_all() {
        let t = compare_validity_text(&counts(&[])).expect("没有基准时更该说话，不是沉默");
        assert!(t.contains("没有任何字段清单"), "{t}");
        assert!(
            t.contains("0/0") && t.contains("不是「字段全对」"),
            "要明说这个 0 的分母是零：{t}"
        );
    }

    /// 全都取自样例表头时照实说 0/N。那句 0 本身就是要传达的信息，
    /// 藏起来等于把「没得比」粉饰成「没问题」。
    #[test]
    fn compare_validity_says_zero_instead_of_hiding() {
        let t = compare_validity_text(&counts(&[("sample-header", 5)])).unwrap();
        assert!(t.contains("0/5"), "{t}");
    }

    /// 认不得的来源单列，不悄悄算进「有效」。
    #[test]
    fn compare_validity_does_not_swallow_unknown_sources() {
        let t = compare_validity_text(&counts(&[("catalog-csv", 1), ("mystery", 4)])).unwrap();
        assert!(t.contains("1/5"), "{t}");
        assert!(t.contains("4 条来源未标注"), "{t}");
    }

    /// fixture 两种情况：产物里带计数 → 渲染；不带 → 不渲染。
    /// 直接喂 summary 的 JSON，和页面读到的形状一致。
    #[test]
    fn summary_fixture_covers_both_shapes() {
        let with: crate::model::Summary = serde_json::from_str(
            r#"{"audited":30,"withPreview":30,"declaredSource":{"catalog-csv":30}}"#,
        )
        .unwrap();
        let text = compare_validity_text(&with.declared_source).unwrap();
        assert!(text.contains("30/30"), "{text}");

        let without: crate::model::Summary =
            serde_json::from_str(r#"{"audited":30,"withPreview":30}"#).unwrap();
        // 老产物没有 `declaredSource`：不是「不渲染」，而是「说清没有基准」。
        let text = compare_validity_text(&without.declared_source).unwrap();
        assert!(text.contains("没有任何字段清单"), "{text}");
    }

    /// 时效性那行：缺字段就不渲染，有字段才说话。
    ///
    /// 老产物没有 `timeliness`，页面不能拿 `lagOver90Days` 顶上去——
    /// 那会把「绝对天数」冒充成「逾期」，两个口径混成一个。
    #[test]
    fn timeliness_needs_the_field_and_does_not_borrow_a_substitute() {
        let old: crate::model::Summary =
            serde_json::from_str(r#"{"audited":30,"lagOver90Days":20}"#).unwrap();
        assert!(old.timeliness.is_none(), "老产物不该凭空长出时效性账");
        assert!(
            timeliness_text(old.timeliness.as_ref()).is_none(),
            "缺账就不渲染，不拿别的数字凑"
        );

        let empty: crate::model::Timeliness = Default::default();
        assert!(timeliness_text(Some(&empty)).is_none(), "0 条不是一条结论");
    }

    /// 判不了必须连原因和「不等于没问题」一起写出来。
    #[test]
    fn timeliness_names_what_could_not_be_judged() {
        let t: crate::model::Timeliness = serde_json::from_str(
            r#"{"total":2781,"decided":582,"overdue":162,"withinCycle":420,
                "undecided":2199,
                "undecidedByReason":{"unknown-cycle":2150,"no-threshold":49},
                "undecidedByWriting":{"有数据更新时":1824,"存档":326,"半年":35,"按季":14}}"#,
        )
        .unwrap();
        let text = timeliness_text(Some(&t)).unwrap();

        assert!(text.contains("582"), "要写可判条数：{text}");
        assert!(text.contains("162"), "要写逾期条数：{text}");
        assert!(text.contains("2199"), "判不了也要写：{text}");
        assert!(
            text.contains("绝对天数"),
            "必须点明与「超 90 天未更新」不是一个口径：{text}"
        );
        assert!(
            text.contains("不能读作") && text.contains("未逾期"),
            "不写这句，读者会把判不了的算进「未逾期」：{text}"
        );
        // 条数最多的两种写法要在，且降序——这是「该补哪个词」的唯一线索。
        let a = text.find("「有数据更新时」1824").expect("最多的写法要出现");
        let b = text.find("「存档」326").expect("第二多的要出现");
        assert!(a < b, "写法应按条数降序：{text}");
    }

    /// 全判得了的时候不写「判不了」，也不留一个空的括号。
    #[test]
    fn timeliness_is_quiet_when_everything_was_judged() {
        let t: crate::model::Timeliness = serde_json::from_str(
            r#"{"total":10,"decided":10,"overdue":1,"withinCycle":9,"undecided":0}"#,
        )
        .unwrap();
        let text = timeliness_text(Some(&t)).unwrap();
        assert!(!text.contains("判不了"), "{text}");
        assert!(!text.contains("（）"), "别留空括号：{text}");
    }

    /// `None` 不许被印成 `0`——这是本项目最隐蔽的一类假绿。
    ///
    /// 另一批 2,781 条那批 `withPreview = 0`、`lagMedianDays = null`，
    /// 卡片原本会印成「0.0% 样例空值率」和「0 天 更新滞后中位数」，
    /// 两个都是最漂亮的读数，而这一批压根没有任何样例。
    /// 百分比那一半随 W037 搬进 `ui::kpi` 的单测（同一组断言），这里只剩天数。
    #[test]
    fn missing_numbers_are_not_rendered_as_zero() {
        assert_eq!(days_or_dash(None), "—");

        // 真的 0 要照实印 0：这里不能为了「避免误读」把真实结论也抹掉。
        assert_eq!(days_or_dash(Some(0)), "0");
    }
}
