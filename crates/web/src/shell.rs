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
    // hash 里的 id 是 encodeURIComponent 过的，只处理 %XX 就够。
    //
    // 逐**字节**取值而不是 `&s[i + 1..i + 3]`：字符串切片要落在 UTF-8 字符边界上，
    // 而地址栏是人手改得动的地方——`#/?q=%中` 这种畸形输入里 `%` 后面紧跟中文首字节，
    // 切片会直接 panic，整个页面白屏。取两个字节再自己解十六进制，坏输入就退化成
    // 原样输出，最差是搜索不到东西。
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if let (Some(hi), Some(lo)) = (bytes.get(i + 1), bytes.get(i + 2)) {
                if let Some(v) = hex_pair(*hi, *lo) {
                    out.push(v);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// 两个 ASCII 十六进制字符 → 一个字节。不是合法十六进制就返回 `None`。
fn hex_pair(hi: u8, lo: u8) -> Option<u8> {
    fn nibble(b: u8) -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        }
    }
    Some(nibble(hi)? << 4 | nibble(lo)?)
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

/// 从一段 query 里取某个键的值（已解码）。**纯函数**，可在 native 下单测。
///
/// `None` 与 `Some("")` 不是一回事：前者是「地址栏没写这个键」，后者是
/// 「写了但值是空的」。筛选调用方一般把两者当同一件事处理，但「没写」要能
/// 与内存里的当前值区分开——否则从详情页回到干净的 `#/` 时会把筛选清空。
pub(crate) fn query_value(query: &str, key: &str) -> Option<String> {
    query.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=')?;
        (k == key).then(|| decode(v))
    })
}

/// 从一段 query 里读一个开关：写 `1` 为真，其余（含没写）为假。**纯函数**。
///
/// 只认 `1`，不认 `true` / `yes` / `on`：地址栏里写的都是我们自己写进去的，
/// 多认几种拼写只会让「为什么这个链接勾上了、那个没勾上」变成一门要记的方言。
pub(crate) fn query_flag(query: &str, key: &str) -> bool {
    matches!(query_value(query, key).as_deref(), Some("1"))
}

/// 当前地址栏里 `?` 之后那一段；没有 query 就是空串。
///
/// 三个「从 hash 取键」的入口都走它，省得各自再写一遍 `split_once('?')`——
/// 那种重复不会有编译错误，只会让某天新增的键在其中一个入口上悄悄失效。
pub(crate) fn hash_query_string() -> String {
    web_sys::window()
        .and_then(|w| w.location().hash().ok())
        .and_then(|h| h.split_once('?').map(|(_, q)| q.to_string()))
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
    query_page(&hash_query_string(), key)
}

/// 在 `hash` 上替换或删除若干查询键，返回新的 hash。**纯函数**，native 可测。
///
/// `pairs` 里的值是**未编码**的原值（中文、空格都行），编码在这里做——调用方
/// 只关心「这个筛选是什么值」，不该各自记得先 `encodeURIComponent`。
/// 值是 `None` 表示删掉该键；删空了连 `?` 一起去掉，不留 `#/?` 这种半截尾巴。
///
/// 已有但不在这批里的键**原样保留**：写筛选时不能把页码扔了，翻页时也不能把
/// 筛选扔了。两边都调这一个函数，就不会出现「翻个页筛选没了」这类互相踩。
pub(crate) fn merge_query(hash: &str, pairs: &[(&str, Option<&str>)]) -> String {
    let (path, query) = match hash.split_once('?') {
        Some((p, q)) => (p, q),
        None => (hash, ""),
    };
    let mut kept: Vec<String> = query
        .split('&')
        .filter(|kv| !kv.is_empty())
        .filter(|kv| {
            let k = kv.split_once('=').map(|(k, _)| k).unwrap_or(kv);
            !pairs.iter().any(|(pk, _)| *pk == k)
        })
        .map(str::to_string)
        .collect();
    for (k, v) in pairs {
        if let Some(v) = v {
            kept.push(format!("{k}={}", urlencoding(v)));
        }
    }
    if kept.is_empty() {
        path.to_string()
    } else {
        format!("{path}?{}", kept.join("&"))
    }
}

/// 把若干键一次性写回地址栏；值为 `None` 表示**删掉**该键。
///
/// 一次写完而不是每个键调一次：`replaceState` 调七次也能用，但每调一次浏览器
/// 都要重算当前历史项，中途任何一次失败都会留下「写了一半」的地址栏——一半新、
/// 一半旧，刷新后是个谁也没选过的筛选组合。一次构造、一次替换，要么全有要么全无。
///
/// **用 `replaceState` 而不是 `location.hash = …`**，两个理由都不是洁癖：
/// 改 hash 会触发 `hashchange` → 重新解析路由 → 视图重建，刚滚到标题的位置又丢了；
/// 而且每改一次往浏览历史里塞一条，按「后退」只退回上一次筛选，而不是退回上一屏。
///
/// 空值是**删键**而不是写 `k=`：缺省值写出来只是噪音，删掉之后「刷新回到默认视图」
/// 和「默认视图的 URL 不带参数」是同一件事，旧链接也照常工作。
pub(crate) fn set_query_in_hash(pairs: &[(&str, Option<String>)]) {
    let Some(w) = web_sys::window() else {
        return;
    };
    let hash = w.location().hash().unwrap_or_default();
    let borrowed: Vec<(&str, Option<&str>)> =
        pairs.iter().map(|(k, v)| (*k, v.as_deref())).collect();
    replace_hash(&w, &merge_query(&hash, &borrowed));
}

/// 把页码写进地址栏：`#/?p=3`、`#/depts?dp=2`，保留同视图的其他键。
/// `page == 1` 时删键——第 1 页是缺省值，写出来只是噪音。
pub(crate) fn set_page_in_hash(key: &str, page: usize) {
    let value = (page > 1).then(|| page.to_string());
    set_query_in_hash(&[(key, value)]);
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
fn scroll_to_id_after_render(id: impl Into<String>) {
    use wasm_bindgen::prelude::*;
    let id: String = id.into();
    let cb = Closure::<dyn FnMut()>::new(move || {
        let el = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id(&id));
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

/// 榜单一行。
///
/// 行不再是整块 `<a>`：小标签要各自跳到规则表，而 `<a>` 里套 `<a>` 是非法嵌套，
/// 浏览器会替我们把内层拆出去（于是标签脱离那一行，点哪都不对）。所以行是
/// `<div>`，可点的东西只剩两个：标题链接和每个标签链接——都是真链接，
/// 键盘能 Tab 到、能右键「在新标签打开」，不需要额外补 `role`。
pub(crate) fn row_view(i: usize, r: Row, route: RwSignal<Route>) -> impl IntoView {
    let id = r.id.clone();
    let href = format!("#/detail/{}", urlencoding(&id));
    let flash = if r.score >= 8.0 {
        " bad"
    } else if r.score >= 5.0 {
        " warn"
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
    view! {
        <div class=format!("row{flash}")>
            <span class="num">{i + 1}</span>
            <div class="main">
                <a class="rowlink" href=href on:click=move |_| { route.set(Route::Detail(id.clone())); }>
                    <div class="name">{r.name.clone()}</div>
                    <div class="meta">{r.dept.clone()} " · " {r.cycle_label()} " · 事实标记 " {format!("{:.1}", r.score)}</div>
                </a>
            </div>
            <div class="chips">
                {chips.into_iter().map(|(c, t, rule)| match rule {
                    Some(rule) => view! {
                        <a class=c href=rule_href(rule) title="这条标签出自哪条判定规则">{t}</a>
                    }.into_any(),
                    None => view! { <span class=c>{t}</span> }.into_any(),
                }).collect_view()}
            </div>
        </div>
    }
}

/// 页脚那句「数据来源」。
///
/// 原来这里是字面量「数据来源 浙江省公共数据开放平台」：`web/data.json` 里明明有
/// `source` 字段（由 `export` 从 `run.json` 取），页脚却不读它。换成深圳批次后，
/// 2,781 条深圳数据集的页脚仍然写着浙江——**页面替数据认了一个它没去过的平台**。
///
/// 缺字段（老产物）时说「未标注来源」，不补默认值：`docs/FINAL_SPEC_ZH.md`
/// 第 5 条要求页脚写「实际调用的接口」，而猜一个出来正好违反它。
fn source_line(source: Option<String>) -> String {
    match source.map(|s| s.trim().to_string()) {
        Some(s) if !s.is_empty() => format!("数据来源 {s}"),
        _ => "数据来源未标注（产物里没有 source 字段）".to_string(),
    }
}

/// 页脚三个视图共用。详情页、证明页也要能一眼看到「这是哪天的数据、代码在哪」——
/// 只挂在榜单页的话，从群里点进来直接落在详情页的读者就找不到出处。
#[component]
pub(crate) fn SiteFooter(
    generated_at: String,
    total: u64,
    shown: usize,
    source: Option<String>,
) -> impl IntoView {
    view! {
        <footer class="site">
            <p>
                "体检于 " <span class="nw">{generated_at}</span> " · 共 " {fmt_num(total)}
                " 个数据集，展示前 " {shown.to_string()} " 个 · " {source_line(source)}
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
        // 「字段全对」。深圳 2,781 条那批就是：一个字段清单都没有，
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
/// **相对各条自己声称的周期**。两个数挨着放会互相打脸（深圳 2,781 条：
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

/// 可选百分比 → 页面上的数字位。**`None` 印 `—`，绝不印 `0.0%`**。
///
/// `summary.emptyRateMean` 在没有可测样本时是 `null`，而卡片原本写的是
/// `unwrap_or(0.0)`：一份没有样例的批次，首屏会印出「0.0% 样例级平均空值率」——
/// 读者读成「数据很干净」，实际是「这条根本没测」。整个产品的卖点是
/// 「它说的和它给的是不是一回事」，自己先把「没测」说成「满分」，后面的数字
/// 就都不必看了。
pub(crate) fn pct_or_dash(v: Option<f64>) -> String {
    match v {
        Some(x) => format!("{:.1}%", x * 100.0),
        None => "—".to_string(),
    }
}

/// 可选天数 → 页面上的数字位。`None` 印 `—`，`Some(0)` 照实印 `0`。
///
/// 这两个必须分开：滞后中位数 `0` 天是真实结论（全都在今天更新），
/// `null` 是「一条都算不出滞后天数」——把它们印成同一个 `0`，
/// 等于把「无法测量」写成「表现最好」。
pub(crate) fn days_or_dash(v: Option<i64>) -> String {
    match v {
        Some(d) => d.to_string(),
        None => "—".to_string(),
    }
}

/// 数字位印 `—` 时，标签要自己说清为什么，不能留一个没头没脑的破折号。
pub(crate) fn label_with_hint(base: &str, missing: bool, hint: &str) -> String {
    if missing {
        format!("{base}（{hint}）")
    } else {
        base.to_string()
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

    /// 写回地址栏的核心：替换自己的键、留着别人的键、`None` 删键。
    ///
    /// 这一组全是「安静地错」的类型——写错了页面照样能开，只是翻个页筛选没了、
    /// 或者筛选写进去了但页码被顺手清掉。没有单测，只能靠人一个个点。
    #[test]
    fn merge_query_only_touches_the_keys_it_was_given() {
        assert_eq!(
            merge_query("#/?dept=x&p=3", &[("q", Some("a"))]),
            "#/?dept=x&p=3&q=a",
            "写筛选不能把部门与页码扔了"
        );
        assert_eq!(
            merge_query("#/?q=a&p=3", &[("q", Some("b"))]),
            "#/?p=3&q=b",
            "同一个键要替换，不是叠一份"
        );
    }

    #[test]
    fn merge_query_none_removes_the_key() {
        assert_eq!(merge_query("#/?q=a&dept=x", &[("q", None)]), "#/?dept=x");
        assert_eq!(
            merge_query("#/?q=a", &[("q", None)]),
            "#/",
            "删空了连问号一起去掉，不留 `#/?` 这种半截尾巴"
        );
    }

    /// 值里带中文和空格时，必须编码之后再写进 URL。
    /// 不编码的后果不是报错，而是链接发出去对方打开搜不到东西——`&` 更糟，
    /// 它会把一个值劈成两个参数。
    #[test]
    fn merge_query_encodes_values() {
        assert_eq!(
            merge_query("#/", &[("dept", Some("宁波市统计局"))]),
            "#/?dept=%E5%AE%81%E6%B3%A2%E5%B8%82%E7%BB%9F%E8%AE%A1%E5%B1%80"
        );
        assert_eq!(merge_query("#/", &[("q", Some("a&b=c"))]), "#/?q=a%26b%3Dc");
    }

    /// `decode` 以前用 `&s[i + 1..i + 3]` 切片，要求落在 UTF-8 字符边界上。
    /// `#/?q=%中` 这种畸形输入里 `%` 后面紧跟中文首字节，切片直接 panic——
    /// 地址栏是人手改得动的地方，等于给了个白屏入口。
    #[test]
    fn decode_survives_a_percent_followed_by_multibyte_text() {
        assert_eq!(query_value("q=%中", "q").as_deref(), Some("%中"));
        assert_eq!(query_value("q=%E4%B8%AD", "q").as_deref(), Some("中"));
        assert_eq!(query_value("q=%zz", "q").as_deref(), Some("%zz"));
        assert_eq!(query_value("q=100%", "q").as_deref(), Some("100%"));
    }

    /// 开关只认 `1`。写 `true` / `yes` 一律当没开——多认几种拼写只会让
    /// 「为什么这个链接勾上了、那个没勾上」变成一门要记的方言。
    #[test]
    fn query_flag_only_accepts_one() {
        assert!(query_flag("st=1", "st"));
        assert!(!query_flag("st=0", "st"));
        assert!(!query_flag("st=true", "st"));
        assert!(!query_flag("em=1", "st"), "不能把别的键当成自己的");
        assert!(!query_flag("", "st"));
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
    /// 深圳 2,781 条那批 `withPreview = 0`、`lagMedianDays = null`，
    /// 卡片原本会印成「0.0% 样例空值率」和「0 天 更新滞后中位数」，
    /// 两个都是最漂亮的读数，而这一批压根没有任何样例。
    #[test]
    fn missing_numbers_are_not_rendered_as_zero() {
        assert_eq!(pct_or_dash(None), "—");
        assert_eq!(days_or_dash(None), "—");

        // 真的 0 要照实印 0：这里不能为了「避免误读」把真实结论也抹掉。
        assert_eq!(pct_or_dash(Some(0.0)), "0.0%");
        assert_eq!(days_or_dash(Some(0)), "0");

        // 数字位是破折号时，标签必须自己解释，否则读者只看到一个空指标。
        assert!(
            label_with_hint("样例级平均空值率", true, "本批没有样例").contains("本批没有样例"),
            "缺数据时标签要说清原因"
        );
        assert_eq!(
            label_with_hint("样例级平均空值率", false, "本批没有样例"),
            "样例级平均空值率"
        );
    }

    /// 页脚不许替数据认平台：`source` 是什么就写什么，没有就说没有。
    ///
    /// 原来这里是字面量「数据来源 浙江省公共数据开放平台」。产物里一直有
    /// `source` 字段，页脚不读它——换成深圳批次后，2,781 条深圳数据的页脚
    /// 仍然写着浙江。这类错误不会报错，只会让整页的可信度一次性归零。
    #[test]
    fn footer_source_follows_the_artifact_and_never_claims_zhejiang() {
        let sz = source_line(Some("深圳市政府数据开放平台（opendata.sz.gov.cn）".into()));
        assert!(sz.contains("深圳"), "{sz}");
        assert!(!sz.contains("浙江"), "别把上一批的平台贴到这一批上：{sz}");

        // 缺字段 / 空串都说「未标注」，不补默认值。
        for missing in [None, Some(String::new()), Some("   ".into())] {
            let line = source_line(missing);
            assert!(line.contains("未标注"), "{line}");
            assert!(!line.contains("浙江"), "{line}");
        }
    }
}
