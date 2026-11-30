//! 单页应用：榜单 / 详情 / 证明三个视图。
//!
//! 路由走 hash（`#/detail/<id>`），刷新可直达；不引第三方路由库。
//! 只做组合根：持有全局信号、分派视图。视图实现分别落在 board / dashboard / detail / shell。

use crate::board::list_view;
use crate::dashboard::{checks_page, dept_view, depts_index};
use crate::detail::{detail_view, proof_view, proofs_index};
use crate::model::Data;
use crate::shell::{parse_route, Route, SiteFooter};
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
    let page = RwSignal::new(1usize);
    let depts_page = RwSignal::new(1usize);
    let proofs_page = RwSignal::new(1usize);
    let dept_page = RwSignal::new(1usize);

    // 浏览器前进/后退、手改 hash 都要能切视图
    {
        use wasm_bindgen::prelude::*;
        let cb = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
            if let Some(w) = web_sys::window() {
                route.set(parse_route(&w.location().hash().unwrap_or_default()));
            }
        });
        if let Some(w) = web_sys::window() {
            let _ = w.add_event_listener_with_callback("hashchange", cb.as_ref().unchecked_ref());
        }
        cb.forget();
    }

    leptos::task::spawn_local(async move {
        if let Ok(resp) = gloo_net::http::Request::get("data.json").send().await {
            if let Ok(d) = resp.json::<Data>().await {
                data.set(Some(d));
            }
        }
    });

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

    // 「恢复本站展板」：重新拉 data.json，把标签与错误一起复位。
    let on_reset = move || {
        let data = data;
        let source_label = source_label;
        let load_error = load_error;
        leptos::task::spawn_local(async move {
            if let Ok(resp) = gloo_net::http::Request::get("data.json").send().await {
                if let Ok(d) = resp.json::<Data>().await {
                    data.set(Some(d));
                    source_label.set("本站展板数据".into());
                    load_error.set(String::new());
                }
            }
        });
    };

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
                    <a href="#/" on:click=move |_| { route.set(Route::List); }>"榜单"</a>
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
                    "榜单、图表和判定规则都来自你选的 data.json；但「证据包」和「在浏览器里重算」"
                    "读取的是本站展板的原始文件，不对应你这批数据。要验自己的证据链，"
                    "请在本机用 " <code>"assay verify-evidence"</code> "（用法见用户指南）。"
                </div>
            })}
            {move || match (data.get(), route.get()) {
                (None, _) => view! {
                    <div class="skeleton" role="status" aria-label="正在加载榜单">
                        <div class="sk-line sk-title"></div>
                        <div class="sk-line sk-lede"></div>
                        <div class="sk-card"></div>
                        <div class="sk-grid">
                            <div class="sk-stat"></div><div class="sk-stat"></div>
                            <div class="sk-stat"></div><div class="sk-stat"></div>
                        </div>
                        <p class="hint">"正在加载榜单…"</p>
                    </div>
                }.into_any(),
                (Some(d), Route::List) => list_view(d, route, page).into_any(),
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
