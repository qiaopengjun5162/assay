//! 单页应用：榜单 / 详情 / 证明三个视图。
//!
//! 路由走 hash（`#/detail/<id>`），刷新可直达；不引第三方路由库。
//! 只做组合根：持有全局信号、分派视图。视图实现分别落在 board / dashboard / detail / shell。

use crate::model::Data;
use crate::pager;
use crate::shell::{
    fmt_num, hash_query_page, parse_route, query_page, set_page_in_hash, Route, SiteFooter,
};
use crate::views::board::{list_view, Filters};
use crate::views::dashboard::{checks_page, dept_view, depts_index};
use crate::views::detail::{detail_view, proof_view, proofs_index};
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
                    // `apply` 只在解析成功时才把新数据写进 `loaded`：失败时旧数据
                    // 一个字节都不动（见 `domain::validate` 的同名测试）。
                    let mut loaded = None;
                    let parsed = crate::model::parse_uploaded_data(&text);
                    match crate::domain::validate::apply(&mut loaded, parsed) {
                        Ok(()) => {
                            data.set(loaded);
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
                    {/* 当前所在的那一项要能被指出来两次：给眼睛的是样式（`aria-current`
                        选择器在 topbar.css 里），给读屏的是这个属性本身。只做视觉高亮，
                        屏幕阅读器用户就永远不知道自己站在哪一页。
                        详情页归「数据集目录」：从榜单点进去，面包屑的上一级就是它。 */}
                    <a href="#/" aria-current=move || {
                        matches!(route.get(), Route::List | Route::Detail(_)).then_some("page")
                    } on:click=move |_| { route.set(Route::List); }>"数据集目录"</a>
                    <a href="#/depts" aria-current=move || {
                        matches!(route.get(), Route::Depts | Route::Dept(_)).then_some("page")
                    } on:click=move |_| { route.set(Route::Depts); }>"部门"</a>
                    <a href="#/proofs" aria-current=move || {
                        matches!(route.get(), Route::Proofs | Route::Proof(_)).then_some("page")
                    } on:click=move |_| { route.set(Route::Proofs); }>"证明"</a>
                    <a href="#/checks" aria-current=move || {
                        (route.get() == Route::Checks).then_some("page")
                    } on:click=move |_| { route.set(Route::Checks); }>"判定规则"</a>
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
            {/* 顶栏之下的仪表状态行：状态灯 + 本批规模 + 存证/证明条数 + 批次日期。

                位置在顶栏**之后**，不在之前。顶栏在宽屏下用一层 `position: fixed`
                的 `::before` 铺满视口顶部 56px 做吸顶背景（topbar.css 里那套出血方案），
                放在它前面的东西会被这层背景盖住——实测第一版就是这么消失的。

                滚动时它会随内容一起滚走，顶栏留在顶部：这是对的，状态行是页面的
                抬头，不是常驻控件。

                `aria-hidden` 是刻意的：这四个数在下面的 KPI 区和正文里各有一份，
                读屏用户不需要在页头再听一遍。它在这里的职责不是传达信息，
                而是让页面看起来**在运行**——一条持续存在的状态行，比任何一处
                大字号都更能说明「这是一台仪器，不是一份 PDF」。 */}
            <div class="instrument" aria-hidden="true">
                <span class="inst-led"></span>
                <span class="inst-pair"><b>"SYSTEM"</b>"ONLINE"</span>
                <span class="inst-sep"></span>
                {move || data.get().map(|d| {
                    let s = &d.summary;
                    view! {
                        <span class="inst-pair"><b>"RECORDS"</b>{fmt_num(s.audited)}</span>
                        <span class="inst-sep"></span>
                        <span class="inst-pair"><b>"EVIDENCE"</b>{fmt_num(s.evidence_count as u64)}</span>
                        <span class="inst-sep"></span>
                        <span class="inst-pair"><b>"PROOF"</b>{fmt_num(s.proof_count as u64)}</span>
                        <span class="inst-sep"></span>
                        <span class="inst-pair"><b>"BATCH"</b>{d.generated_at.clone()}</span>
                    }
                })}
                <span class="inst-tail"><span class="inst-caret"></span></span>
            </div>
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
                        // 先算好句子，再让它进视图：`{err}` 会在视图里被移动，
                        // 之后再借 `err` 就编译不过了。
                        let fail_notice = pager::load_failed_notice(&err);
                        view! {
                            <section class="panel" role="alert">
                                <h2>"展板数据没能载入"</h2>
                                <p class="hint"><code>"data.json"</code>" · "{err}</p>
                                <p class="hint">
                                    {fail_notice}
                                    " 目录、图表、判定规则都来自站点根目录的 " <code>"data.json"</code>
                                    "；读到这段说明要么站点部署缺了这个文件，要么此刻网络取不到它。"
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
                (Some(d), Route::List) => {
                    // 读到数据但一条都没有：单独说清「空不等于没问题」。
                    // 交给 board 的空白列表区去表达的话，读者只看到一个空表格，
                    // 很容易读成「这里没事」。
                    let no_rows = d.datasets.is_empty();
                    view! {
                        {no_rows.then(|| {
                            let (title, body) = pager::empty_state_notice();
                            view! {
                                <div class="load-notice" role="status">
                                    <strong>{title}"："</strong>{body}
                                </div>
                            }
                        })}
                        {list_view(d, route, page, filters)}
                    }
                    .into_any()
                }
                (Some(d), Route::Detail(id)) => detail_view(d, &id, route).into_any(),
                (Some(d), Route::Proof(id)) => proof_view(d, &id, route).into_any(),
                (Some(d), Route::Dept(n)) => dept_view(d, &n, route, dept_page).into_any(),
                (Some(d), Route::Depts) => {
                    // 页码越界时给出「共几页、实际显示第几页」，而不是被 clamp 后
                    // 静默显示末页、让地址栏的 dp 与眼前的页号对不上。
                    let dept_total = d.summary.by_dept.len();
                    let page_sig = depts_page;
                    view! {
                        {move || pager::out_of_range_notice(page_sig.get(), dept_total)
                            .map(|msg| view! {
                                <p class="load-notice" role="status">{msg}</p>
                            })}
                        {depts_index(d, route, depts_page, dept_page)}
                    }
                    .into_any()
                }
                (Some(d), Route::Proofs) => proofs_index(d, route, proofs_page).into_any(),
                (Some(d), Route::Checks) => checks_page(d, route).into_any(),
            }}
            </main>
            {move || data.get().map(|d| view! {
                <SiteFooter
                    generated_at=d.generated_at.clone()
                    total=d.total as u64
                    shown=d.datasets.len()
                    source=d.source.clone()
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

/// 七视图路由回归。
///
/// 路由全是手写的 `strip_prefix` / 精确相等，改一处 href 或前缀顺序就可能让某个
/// 视图 404（其实是静默落回榜单），而不会报错。这里用一张**用例表**逐条钉住
/// 「hash → 视图 + 字段」，并额外加一道门禁：用例表必须覆盖全部视图种类，
/// 新增视图没补断言就红。
#[cfg(test)]
mod route_regression {
    use super::*;
    use std::collections::BTreeSet;

    /// 路由「种类」名。**穷尽匹配**——`shell.rs` 里给 `Route` 加变体时，这里会
    /// 编译失败。这是「新增视图必须补路由断言」的第一道、也是硬性的门禁：
    /// 编译不过，就别谈合并。
    fn kind_name(r: &Route) -> &'static str {
        match r {
            Route::List => "list",
            Route::Detail(_) => "detail",
            Route::Proof(_) => "proof",
            Route::Dept(_) => "dept",
            Route::Depts => "depts",
            Route::Proofs => "proofs",
            Route::Checks => "checks",
        }
    }

    /// 全部视图种类。新增视图要在 `kind_name` 里加分支（否则编译失败），
    /// 也要在这里登记；下面的覆盖测试拿它和用例表比对，缺一个就点名。
    /// 它紧挨着 `kind_name` 放，改一处很难漏掉另一处。
    const ALL_KINDS: [&str; 7] = [
        "list", "detail", "proof", "dept", "depts", "proofs", "checks",
    ];

    struct Case {
        hash: &'static str,
        want: Route,
        /// 这条用例在说什么；失败时连同 hash 一起打出来。
        note: &'static str,
    }

    fn cases() -> Vec<Case> {
        vec![
            Case {
                hash: "#/",
                want: Route::List,
                note: "榜单首页",
            },
            Case {
                hash: "#/detail/abc",
                want: Route::Detail("abc".into()),
                note: "详情页带 id",
            },
            Case {
                hash: "#/proof/abc",
                want: Route::Proof("abc".into()),
                note: "单条证明带 id",
            },
            Case {
                hash: "#/dept/foo",
                want: Route::Dept("foo".into()),
                note: "部门页带部门名",
            },
            Case {
                hash: "#/depts",
                want: Route::Depts,
                note: "部门索引",
            },
            Case {
                hash: "#/proofs",
                want: Route::Proofs,
                note: "证明索引",
            },
            Case {
                hash: "#/checks",
                want: Route::Checks,
                note: "判定规则",
            },
        ]
    }

    /// 七条路由逐条断言：解析出的视图对、携带的字段也对。
    #[test]
    fn each_view_parses_to_its_own_route() {
        for c in cases() {
            assert_eq!(
                parse_route(c.hash),
                c.want,
                "{}（{}）解析错了",
                c.hash,
                c.note
            );
        }
    }

    /// 覆盖门禁：用例表必须覆盖 `ALL_KINDS` 的每一个种类。
    ///
    /// 新增视图若忘了补用例，`missing` 会点名那个视图并让测试变红。
    #[test]
    fn every_view_kind_has_a_route_case() {
        let covered: BTreeSet<&str> = cases().iter().map(|c| kind_name(&c.want)).collect();
        let registered: BTreeSet<&str> = ALL_KINDS.into_iter().collect();
        let missing: Vec<&str> = registered.difference(&covered).copied().collect();
        assert!(
            missing.is_empty(),
            "这些视图还没有路由断言（新增视图必须补一条 Case）：{missing:?}"
        );
        let unknown: Vec<&str> = covered.difference(&registered).copied().collect();
        assert!(
            unknown.is_empty(),
            "用例里出现未登记的视图种类（先加进 ALL_KINDS）：{unknown:?}"
        );
        // 登记表本身不许有重复，否则 `difference` 会掩盖一个漏掉的视图。
        assert_eq!(registered.len(), ALL_KINDS.len(), "ALL_KINDS 有重复项");
    }

    /// 带参视图携带的 id / 部门名要与输入一致（包括 `%20` 解成空格）。
    #[test]
    fn ids_and_dept_names_carry_the_input() {
        match parse_route("#/detail/ds-42") {
            Route::Detail(id) => assert_eq!(id, "ds-42"),
            other => panic!("应为 Detail，实际 {other:?}"),
        }
        match parse_route("#/proof/prf-7") {
            Route::Proof(id) => assert_eq!(id, "prf-7"),
            other => panic!("应为 Proof，实际 {other:?}"),
        }
        match parse_route("#/dept/foo%20bar") {
            Route::Dept(name) => assert_eq!(name, "foo bar", "部门名里的 %20 要解成空格"),
            other => panic!("应为 Dept，实际 {other:?}"),
        }
    }

    /// 未知路由必须有明确兜底：回榜单，而不是白屏或 panic。
    #[test]
    fn unknown_routes_fall_back_to_the_board() {
        for hash in [
            "#/nope", "#/dept", "#/detail", "#/proof", "#/depts/", "", "#/?",
        ] {
            assert_eq!(parse_route(hash), Route::List, "{hash} 应兜底回榜单");
        }
    }

    /// 空 id：前缀在、id 为空时保留空串，不升级成列表、也不 panic。
    #[test]
    fn empty_ids_are_kept_as_empty_not_list() {
        assert_eq!(parse_route("#/detail/"), Route::Detail(String::new()));
        assert_eq!(parse_route("#/proof/"), Route::Proof(String::new()));
        assert_eq!(parse_route("#/dept/"), Route::Dept(String::new()));
    }

    /// 部门名带中文，链接是 encodeURIComponent 过的：必须解回来，不能留一串 %E5…
    #[test]
    fn encoded_dept_name_round_trips() {
        assert_eq!(
            parse_route("#/dept/%E5%AE%81%E6%B3%A2%E5%B8%82%E7%BB%9F%E8%AE%A1%E5%B1%80"),
            Route::Dept("宁波市统计局".into())
        );
    }

    /// 单条路由与列表路由后面的 query 都不能改变视图。
    #[test]
    fn query_string_does_not_change_the_view() {
        assert_eq!(parse_route("#/dept/foo?x=1"), Route::Dept("foo".into()));
        assert_eq!(parse_route("#/detail/abc?p=3"), Route::Detail("abc".into()));
        assert_eq!(parse_route("#/depts?dp=2"), Route::Depts);
        assert_eq!(parse_route("#/proofs?pp=16"), Route::Proofs);
        assert_eq!(parse_route("#/checks?x=1"), Route::Checks);
        assert_eq!(parse_route("#/?p=20"), Route::List);
    }

    /// 畸形的百分号编码不能让地址栏变成白屏入口：要么解出来，要么原样保留。
    #[test]
    fn malformed_percent_escapes_do_not_panic() {
        assert_eq!(parse_route("#/detail/%"), Route::Detail("%".into()));
        assert_eq!(parse_route("#/detail/%中"), Route::Detail("%中".into()));
        assert_eq!(parse_route("#/dept/%zz"), Route::Dept("%zz".into()));
    }
}
