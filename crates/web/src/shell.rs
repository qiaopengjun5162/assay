//! 全站共享基础设施：路由解析、格式化、滚动、分页条、榜单行组件、页脚。
//! 这些被多个视图复用，放在独立的底层模块里保证依赖单向（视图 → shell，不反向）。

use crate::model::{CheckRow, Row};
use crate::pager;
use leptos::prelude::*;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Route {
    List,
    Detail(String),
    Proof(String),
    Dept(String),
    Depts,
    Proofs,
    Checks,
}

fn decode(s: &str) -> String {
    // hash 里的 id 是 encodeURIComponent 过的，只处理 %XX 就够
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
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
    // 列表级视图：部门榜 / 证明索引。放在单条路由之后，避免吃掉 detail/dept 前缀。
    if path == "depts" {
        return Route::Depts;
    }
    if path == "proofs" {
        return Route::Proofs;
    }
    Route::List
}

pub(crate) fn urlencoding(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            other => format!("%{other:02X}"),
        })
        .collect()
}

/// 从 hash 里取查询参数：`#/?dept=xxx` 这种。
///
/// 详情页的部门标签用它跳回榜单并预置筛选——读者看完一条自然会问
/// 「这个部门还有哪些」，不该让他自己再去下拉里找一遍。
pub(crate) fn hash_query(key: &str) -> String {
    web_sys::window()
        .and_then(|w| w.location().hash().ok())
        .and_then(|h| h.split_once('?').map(|(_, q)| q.to_string()))
        .and_then(|q| {
            q.split('&').find_map(|kv| {
                let (k, v) = kv.split_once('=')?;
                (k == key).then(|| decode(v))
            })
        })
        .unwrap_or_default()
}

/// 从一段 query 里取某个键的页码。**纯函数**，可在 native 下单测。
///
/// 只接受 >= 1 的整数：`p=0`、`p=abc`、`p=-1` 都当作「没写」，让调用方退回第 1 页。
/// 这不是在替 `clamp_page` 干活——页码越界（`p=999`）照样交给它夹到末页，
/// 这里只区分「有没有一个能用的页码」。
pub(crate) fn query_page(query: &str, key: &str) -> Option<usize> {
    query.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=')?;
        if k != key {
            return None;
        }
        v.trim().parse::<usize>().ok().filter(|p| *p >= 1)
    })
}

/// 当前 hash 里这个键的页码。`None` = 地址栏没写，调用方用第 1 页。
pub(crate) fn hash_query_page(key: &str) -> Option<usize> {
    let hash = web_sys::window()?.location().hash().ok()?;
    query_page(hash.split_once('?').map(|(_, q)| q).unwrap_or(""), key)
}

/// 把页码写进地址栏：`#/?p=3`、`#/depts?dp=2`，保留同视图的其他键。
///
/// **用 `replaceState` 而不是 `location.hash = …`**，两个理由都不是洁癖：
/// 改 hash 会触发 `hashchange` → 重新解析路由 → 视图重建，刚滚到标题的位置又丢了；
/// 而且每翻一页往浏览历史里塞一条，按「后退」只退回上一页，而不是退回上一屏。
///
/// `page == 1` 时**删掉**该键而不是写 `p=1`：第 1 页是缺省值，写出来只是噪音，
/// 而删掉之后「刷新回到第 1 页」与「第 1 页的 URL 不带参数」是同一件事。
pub(crate) fn set_page_in_hash(key: &str, page: usize) {
    let Some(w) = web_sys::window() else {
        return;
    };
    let loc = w.location();
    let hash = loc.hash().unwrap_or_default();
    let (path, query) = match hash.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (hash.clone(), String::new()),
    };
    // 同视图的其他键要留着（`#/?dept=x&p=3` 里的 dept 不能因为翻页丢了）。
    let mut kept: Vec<&str> = query
        .split('&')
        .filter(|kv| !kv.is_empty())
        .filter(|kv| kv.split_once('=').map(|(k, _)| k) != Some(key))
        .collect();
    if page > 1 {
        let kv = format!("{key}={page}");
        kept.push(&kv);
        let next = format!("{path}?{}", kept.join("&"));
        replace_hash(&w, &next);
        return;
    }
    let next = if kept.is_empty() {
        path
    } else {
        format!("{path}?{}", kept.join("&"))
    };
    replace_hash(&w, &next);
}

/// `replaceState` 的薄封装。失败就算了：地址栏没更新不影响这一页渲染，
/// 不该因为浏览器拒绝改 URL 就让翻页按钮失效。
fn replace_hash(w: &web_sys::Window, hash: &str) {
    if let Ok(history) = w.history() {
        let _ = history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(hash));
    }
}

pub(crate) fn fmt_num(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// 等一帧再滚到某个锚点。路由是 hash、视图是现渲染的，浏览器不会等元素出现，
/// 立刻滚就是滚个空，所以延迟一个事件循环。
///
/// 偏移由 CSS 的 `scroll-margin-top` 负责——顶栏与筛选条是 sticky 的，
/// 直接 `scrollIntoView` 会让它们盖住目标的前 76px。
fn scroll_to_id_after_render(id: &'static str) {
    use wasm_bindgen::prelude::*;
    let cb = Closure::<dyn FnMut()>::new(move || {
        let el = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id(id));
        if let Some(el) = el {
            let _ = el.dyn_ref::<web_sys::Element>().map(|e| {
                e.scroll_into_view_with_bool(true);
            });
        }
    });
    if let Some(w) = web_sys::window() {
        let _ =
            w.set_timeout_with_callback_and_timeout_and_arguments_0(cb.as_ref().unchecked_ref(), 0);
    }
    cb.forget();
}

/// 首屏 CTA → 详情页的证据锚点。
pub(crate) fn scroll_to_evidence() {
    scroll_to_id_after_render("evidence");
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
                <p class="pager-count">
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
            view! {
                <tr>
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
                "榜单上每个数字都出自这张表。命中数的分母是全量 "{fmt_num(total_checked)}
                " 条，不是榜单只展示的前 "{shown.to_string()}" 条。"
                "「问题分」是命中后加在排序分上的分值，「只标注」的项不进分数——"
                "不参与排序就该明说，而不是让人猜。"
            </p>
            <div class="tablewrap">
                <table class="checktable">
                    <thead>
                        <tr><th>"维度"</th><th>"检查项"</th><th>"命中"</th><th>"问题分"</th></tr>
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

pub(crate) fn row_view(i: usize, r: Row, route: RwSignal<Route>) -> impl IntoView {
    let id = r.id.clone();
    let flash = if r.score >= 8.0 {
        " bad"
    } else if r.score >= 5.0 {
        " warn"
    } else {
        ""
    };
    let mut chips: Vec<(String, String)> = Vec::new();
    if r.stopped() {
        chips.push(("chip bad".into(), "停更".into()));
    }
    if r.empty_rate > 0.0 {
        chips.push(("chip".into(), format!("空值 {:.1}%", r.empty_pct())));
    }
    if r.all_empty_cols > 0 {
        chips.push(("chip".into(), format!("{} 列全空", r.all_empty_cols)));
    }
    if r.declared_cols != r.sample_cols {
        chips.push((
            "chip".into(),
            format!("列数 {}→{}", r.declared_cols, r.sample_cols),
        ));
    }
    if r.proof.is_some() {
        chips.push(("chip ok".into(), "已证".into()));
    }
    view! {
        <a class=format!("row{flash}") href=format!("#/detail/{}", urlencoding(&id))
            on:click=move |_| { route.set(Route::Detail(id.clone())); }>
            <span class="num">{i + 1}</span>
            <div class="main">
                <div class="name">{r.name.clone()}</div>
                <div class="meta">{r.dept.clone()} " · " {r.cycle_label()} " · 问题分 " {format!("{:.1}", r.score)}</div>
            </div>
            <div class="chips">
                {chips.into_iter().map(|(c, t)| view! { <span class=c>{t}</span> }).collect_view()}
            </div>
        </a>
    }
}

/// 页脚三个视图共用。详情页、证明页也要能一眼看到「这是哪天的数据、代码在哪」——
/// 只挂在榜单页的话，从群里点进来直接落在详情页的读者就找不到出处。
#[component]
pub(crate) fn SiteFooter(generated_at: String, total: u64, shown: usize) -> impl IntoView {
    view! {
        <footer class="site">
            <p>
                "体检于 " <span class="nw">{generated_at}</span> " · 共 " {fmt_num(total)}
                " 个数据集，展示前 " {shown.to_string()} " 个 · 数据来源 浙江省公共数据开放平台"
            </p>
            <p class="foot-links">
                <a href="#/checks">"判定规则（10 条检查项）"</a>
                " · "
                <a href="https://github.com/qiaopengjun5162/assay" target="_blank" rel="noopener">"源码"</a>
                " · "
                <a href="https://github.com/qiaopengjun5162/assay/releases/latest"
                   target="_blank" rel="noopener">"下载校验器（离线复核）"</a>
                " · "
                <a href="https://github.com/qiaopengjun5162/assay/blob/main/docs/DECISIONS.md"
                   target="_blank" rel="noopener">"方法与决策记录"</a>
                " · "
                <a href="https://github.com/qiaopengjun5162/assay/issues"
                   target="_blank" rel="noopener">"发现算错了？开 issue"</a>
            </p>
            <p class="hint">
                "这是一个纯静态页面：没有账号、没有埋点、不向服务器发任何写请求。"
                "「在浏览器里重算」用的是你自己这台机器上的 CPU。"
            </p>
        </footer>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(parse_route("#/dept"), Route::List);
        assert_eq!(parse_route(""), Route::List);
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

    #[test]
    fn query_page_reads_only_usable_page_numbers() {
        assert_eq!(query_page("p=7", "p"), Some(7));
        assert_eq!(query_page("dept=x&p=7", "p"), Some(7), "多参数里挑自己的");
        assert_eq!(query_page("dp=3&p=7", "p"), Some(7), "不能把 dp 当成 p");
        // 没有、写错、越界前置条件：都当「没写」，由调用方决定缺省
        assert_eq!(query_page("", "p"), None);
        assert_eq!(query_page("q=7", "p"), None);
        assert_eq!(query_page("p=abc", "p"), None);
        assert_eq!(query_page("p=0", "p"), None, "页码从 1 起，0 等于没写");
        assert_eq!(query_page("p=", "p"), None);
        // 越界不在这里判：夹取是 pager::clamp_page 的活
        assert_eq!(query_page("p=999", "p"), Some(999));
    }
}
