//! 单页应用：榜单 / 详情 / 证明三个视图。
//!
//! 路由走 hash（`#/detail/<id>`），刷新可直达；不引第三方路由库。
//! 只做组合根：持有全局信号、分派视图。视图实现分别落在 board / dashboard / detail / shell。

use crate::board::{list_view, Filters};
use crate::dashboard::{checks_page, dept_view, depts_index};
use crate::detail::{detail_view, proof_view, proofs_index};
use crate::model::Data;
use crate::shell::{hash_query_page, parse_route, query_page, set_page_in_hash, Route, SiteFooter};
use leptos::prelude::*;
use leptos::wasm_bindgen::JsCast;

#[component]
pub fn App() -> impl IntoView {
    let data = RwSignal::new(None::<Data>);
    // 数据来源标签：页面顶部如实显示「本站展板」还是「你载入的 xxx.json」，
    // 免得用户看着别人的数据以为是自己刚载入的那份。
    let source_label = RwSignal::new("本站展板数据".to_string());
    let load_error = RwSignal::new(String::new());
    let route = RwSignal::new(
        web_sys::window()
            .map(|w| parse_route(&w.location().hash().unwrap_or_default()))
            .unwrap_or(Route::List),
    );
    // 四处列表各记各的页码，都放在根组件而不是各自的视图里：从详情页点回来时
    // 视图会整个重建，页码若跟着局部信号走就会跳回第 1 页——读者刚看到第 12 页，
    // 点开一条再回来却发现回到开头，这是分页最招人烦的毛病。
    // 同一信号在不同部门之间共用是安全的：`clamp_page` 把越界页码夹到末页，
    // 短部门不会渲染成空白；进新部门时部门卡会顺手把页码复位到 1。
    //
    // 初值从地址栏读：`#/?p=20` 是「榜单第 20 页」。没有这一条，刷新、把链接发给
    // 同事、从收藏夹打开，三条路都会把读者送回第 1 页——而页面上没有任何东西
    // 提示他原本在哪。越界（`p=999`）照样交给 `clamp_page`，这里不做判断。
    let page = RwSignal::new(hash_query_page("p").unwrap_or(1));
    let depts_page = RwSignal::new(hash_query_page("dp").unwrap_or(1));
    let proofs_page = RwSignal::new(hash_query_page("pp").unwrap_or(1));
    let dept_page = RwSignal::new(hash_query_page("gp").unwrap_or(1));

    // 榜单的筛选与排序，和页码同一个理由提到根组件（详见 `board::Filters` 的文档）。
    // 初值同样从地址栏读：`#/?q=公安&st=1` 是「只看停更、含「公安」的那几条」，
    // 分享出去对方看到的是同一个视图，而不是默认榜单。
    let filters = Filters::from_hash();

    // 浏览器前进/后退、手改 hash 都要能切视图
    {
        use wasm_bindgen::prelude::*;
        let cb = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
            if let Some(w) = web_sys::window() {
                let hash = w.location().hash().unwrap_or_default();
                let r = parse_route(&hash);
                let q = hash.split_once('?').map(|(_, q)| q).unwrap_or("");
                // 筛选**先**归位再切路由：反过来的话视图会先用旧筛选渲染一遍，
                // 再被新筛选刷一次——读者会看到列表闪一下。
                if r == Route::List {
                    let changed = filters.adopt(q);
                    // 换了筛选就回第 1 页，和控件自己的处理一致。少了这一步：
                    // 在第 8 页点详情页的部门标签，会落到「某部门的第 8 页」——
                    // 那个部门可能一共才 3 条，页面被 clamp 到末页，而地址栏
                    // 还写着 `p=8`，谁看都觉得是坏的。
                    //
                    // 但 URL 里**明确写了**页码（`?dept=x&p=3`）就尊重它：那是
                    // 调用方指定过的位置，不是「上一个视图顺手留下的」。
                    if changed && query_page(q, "p").is_none() {
                        page.set(1);
                    }
                }
                route.set(r.clone());
                // 页码只在这个 hash **写了**该键时才跟：从详情页回到 `#/`（不带
                // 任何键）时必须保住原页码，那是 D41 特意把信号提到根组件的原因。
                // 手改地址栏写 `?p=7` 则会走到这里，跟着改。
                for (key, sig) in [
                    ("p", page),
                    ("dp", depts_page),
                    ("pp", proofs_page),
                    ("gp", dept_page),
                ] {
                    if let Some(p) = query_page(q, key) {
                        sig.set(p);
                    }
                }
                // 列表视图要把页码与筛选**补回**地址栏：从详情页返回时 hash 是干净的
                // `#/`，而列表还停在第 20 页、还筛着 5 条——少了这一步，读者此刻刷新
                // 就又回到开头，前面「返回保留」也白做。单条视图（detail/proof）不碰。
                match r {
                    Route::List => filters.write_to_hash(page.get_untracked()),
                    Route::Depts => set_page_in_hash("dp", depts_page.get_untracked()),
                    Route::Proofs => set_page_in_hash("pp", proofs_page.get_untracked()),
                    Route::Dept(_) => set_page_in_hash("gp", dept_page.get_untracked()),
                    _ => {}
                }
            }
        });
        if let Some(w) = web_sys::window() {
            let _ = w.add_event_listener_with_callback("hashchange", cb.as_ref().unchecked_ref());
        }
        cb.forget();
    }

    // 站点自己的展板数据拉不下来时的错误。与 `load_error`（用户上传的文件坏了）
    // 分开：一个是「这个站点部署有问题」，一个是「你选的文件有问题」，下一步动作不同。
    let boot_error = RwSignal::new(String::new());

    // 拉一份本站展板数据。三处共用：首次进入、错误态的「重试」、「恢复展板」。
    //
    // 失败**只**写 boot_error，绝不半途清空已有的 data——旧数据被清掉、新的又没进来，
    // 页面就卡在骨架屏上，而用户看不出是「还在加载」还是「已经失败」。
    let load_site = move || {
        leptos::task::spawn_local(async move {
            match fetch_data().await {
                Ok(d) => {
                    data.set(Some(d));
                    source_label.set("本站展板数据".into());
                    boot_error.set(String::new());
                    load_error.set(String::new());
                }
                Err(e) => boot_error.set(e),
            }
        });
    };
    // 首次进入就拉一次。
    load_site();

    // 载入用户自己 export 的 data.json：读文件 → 纯函数解析校验 → 替换信号。
    // 错误只写进 load_error，绝不半途改 data——否则旧数据被清空、新的又没进来，
    // 页面会卡在「正在加载」的骨架，用户以为站点坏了。
    let on_upload = move |input: web_sys::HtmlInputElement| {
        use wasm_bindgen_futures::JsFuture;
        let file = input.files().and_then(|list| list.get(0));
        let Some(file) = file else {
            return;
        };
        let name = file.name();
        let data = data;
        let source_label = source_label;
        let load_error = load_error;
        leptos::task::spawn_local(async move {
            match JsFuture::from(file.text()).await {
                Ok(js) => {
                    let text = js.as_string().unwrap_or_default();
                    match crate::model::parse_uploaded_data(&text) {
                        Ok(d) => {
                            data.set(Some(d));
                            source_label.set(format!("你载入的 {name}"));
                            load_error.set(String::new());
                        }
                        Err(e) => load_error.set(e),
                    }
                }
                Err(_) => load_error.set("读文件失败，请重试".into()),
            }
        });
    };

    // 「恢复本站展板」就是再拉一次，和首次进入、错误态的重试是同一条路径。
    let on_reset = load_site;

    view! {
        <div class="wrap">
            {/* 键盘用户按 Tab 第一下就能跳过页头；榜单 500 行，一行行 Tab 过去没人受得了。
                不能让它真的改 hash——那是路由，`#main` 会被解析成「回榜单」。 */}
            <a class="skip" href="#main" on:click=move |e| {
                e.prevent_default();
                if let Some(el) = web_sys::window()
                    .and_then(|w| w.document())
                    .and_then(|d| d.get_element_by_id("main"))
                {
                    let _ = el.dyn_ref::<web_sys::HtmlElement>().map(|h| h.focus());
                }
            }>"跳到主要内容"</a>
            <header class="topbar">
                <div class="brand"><span class="mark">"数验"</span>" Assay"</div>
                <div class="top-meta">{move || source_label.get()}</div>
                <nav class="top-nav" aria-label="主导航">
                    <a href="#/" on:click=move |_| { route.set(Route::List); }>"数据集目录"</a>
                    <a href="#/depts" on:click=move |_| { route.set(Route::Depts); }>"部门"</a>
                    <a href="#/proofs" on:click=move |_| { route.set(Route::Proofs); }>"证明"</a>
                    <a href="#/checks" on:click=move |_| { route.set(Route::Checks); }>"判定规则"</a>
                </nav>
                <div class="load-own">
                    <label class="load-btn" title="选一个自己用 assay export 导出的 data.json，网页立刻改成你的数据">
                        "载入我的 data.json"
                        <input type="file" accept=".json,application/json" on:change=move |ev| {
                            if let Some(input) = ev.target().and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok()) {
                                on_upload(input);
                            }
                        } />
                    </label>
                    {move || (source_label.get() != "本站展板数据").then(|| view! {
                        <button type="button" class="load-reset" on:click=move |_| on_reset()>"恢复展板"</button>
                    })}
                </div>
            </header>
            <main id="main" tabindex="-1">
            {move || {
                let err = load_error.get();
                (!err.is_empty()).then(|| view! {
                    <div class="load-error" role="alert">
                        <strong>"载入失败："</strong>{err}
                        " —— 本站展板数据保持不变。请确认选的是 assay export 生成的 data.json。"
                    </div>
                })
            }}
            {move || (source_label.get() != "本站展板数据").then(|| view! {
                <div class="load-notice" role="status">
                    <strong>"正在看你载入的数据。"</strong>
                    "目录、图表和判定规则都来自你选的 data.json；但「证据包」和「在浏览器里重算」"
                    "读取的是本站展板的原始文件，不对应你这批数据。要验自己的证据链，"
                    "请在本机用 " <code>"assay verify-evidence"</code> "（用法见用户指南）。"
                </div>
            })}
            {move || match (data.get(), route.get()) {
                (None, _) => {
                    // 取不到 data.json 时**必须**说清楚。原来的写法是
                    // `if let Ok(resp) = … { if let Ok(d) = … { … } }`：请求失败、
                    // 404、JSON 结构不对，三种情况全都安静地什么都不做，页面永远停在
                    // 上面的骨架屏。用户分不出「还在加载」和「已经失败」，只能一直等。
                    let err = boot_error.get();
                    if err.is_empty() {
                        view! {
                            <div class="skeleton" role="status" aria-label="正在加载数据集目录">
                                <div class="sk-line sk-title"></div>
                                <div class="sk-line sk-lede"></div>
                                <div class="sk-card"></div>
                                <div class="sk-grid">
                                    <div class="sk-stat"></div><div class="sk-stat"></div>
                                    <div class="sk-stat"></div><div class="sk-stat"></div>
                                </div>
                                <p class="hint">"正在加载数据集目录…"</p>
                            </div>
                        }
                        .into_any()
                    } else {
                        view! {
                            <section class="panel" role="alert">
                                <h2>"展板数据没能载入"</h2>
                                <p class="hint"><code>"data.json"</code>" · "{err}</p>
                                <p class="hint">
                                    "目录、图表、判定规则都来自站点根目录的 "
                                    <code>"data.json"</code>
                                    "。取不到它，这里就没有内容可显示——这不是「还在加载」，是真的失败了。"
                                    "读到这段说明要么站点部署缺了这个文件，要么此刻网络取不到它。"
                                </p>
                                <p class="verify">
                                    <button type="button" class="btn btn-primary"
                                        on:click=move |_| load_site()>"重试"</button>
                                </p>
                            </section>
                        }
                        .into_any()
                    }
                },
                (Some(d), Route::List) => list_view(d, route, page, filters).into_any(),
                (Some(d), Route::Detail(id)) => detail_view(d, &id, route).into_any(),
                (Some(d), Route::Proof(id)) => proof_view(d, &id, route).into_any(),
                (Some(d), Route::Dept(n)) => dept_view(d, &n, route, dept_page).into_any(),
                (Some(d), Route::Depts) => depts_index(d, route, depts_page, dept_page).into_any(),
                (Some(d), Route::Proofs) => proofs_index(d, route, proofs_page).into_any(),
                (Some(d), Route::Checks) => checks_page(d).into_any(),
            }}
            </main>
            {move || data.get().map(|d| view! {
                <SiteFooter
                    generated_at=d.generated_at.clone()
                    total=d.total as u64
                    shown=d.datasets.len()
                />
            })}
        </div>
    }
}

/// 取站点根目录的展板数据。
///
/// 三种失败分开报，因为下一步动作完全不同：
///
/// - 请求发不出去（断网 / `file://` 打开时的跨域限制）→ 换个环境或重试
/// - 服务器返回非 2xx（多半是 404，部署漏了 `data.json`）→ 得去看部署
/// - 拿到了内容但不是展板数据（比如 404 被渲染成一个 HTML 错误页）→ 同上去看部署
///
/// 全都写成「加载失败」等于没说：用户既不知道能不能靠重试解决，也不知道该找谁。
async fn fetch_data() -> Result<Data, String> {
    let resp = gloo_net::http::Request::get("data.json")
        .send()
        .await
        .map_err(|e| format!("请求没发出去（网络或跨域限制）：{e}"))?;
    // `json()` 会吃掉 resp，状态码得先取出来。
    let status = resp.status();
    if !resp.ok() {
        return Err(format!("服务器返回 HTTP {status}"));
    }
    resp.json::<Data>()
        .await
        .map_err(|e| format!("返回的不是一份展板数据：{e}"))
}
