//! 页面骨架的导航槽位：跳过链接、页头、状态行、页脚。
//!
//! 为什么要有这个文件：`app.rs` 是组合根，应该只剩「持有状态、分派视图」。但页头、
//! 跳过链接、页脚这三块**每一页都一样**，写死在组合根里等于每改一次文案都去碰
//! 分派逻辑，也正是视图改动总要先读一遍 `app.rs` 的原因。
//!
//! 骨架保留的是**槽位**，不是标记：`PageShell` 摆出 `header` / `nav` / `main` /
//! `footer` 四个 landmark，主内容由调用方（分派结果）填。面包屑**不进骨架**：
//! 它必须跟着 `<h1>` 走，各视图把它放在自己那一节的开头（列表页在筛选条之前、
//! 详情页在标题之上），抽到骨架里就得给每个视图配一个「面包屑放在第几行」的开关，
//! 反而比现在难读。
//!
//! 两条行为由测试钉住，改这里之前先看：
//!
//! 1. **跳过链接是页面上第一个可 Tab 的东西**。目录一页 25 行，加上筛选条与页码
//!    条有六十来个焦点，一行行 Tab 过去没人受得了。所以它必须排在 `header` 的
//!    标记之前，不能只靠 CSS 的 `position` 装样子。
//! 2. **它是一个真链接（`href="#main"`）但点击不换 hash**。`#main` 会被路由解析成
//!    「回目录」，读者一按 Tab 就被送回首页，比不跳还糟；点击时 `prevent_default`
//!    并程序化聚焦。
//!
//! 归 W016 所有。顶栏本身（品牌、入口、当前项判定）在 `ui/topbar.rs`，页脚正文在
//! `ui/footer.rs`，这里只管把它们摆进骨架、管顺序与 landmark。

use crate::model::Data;
use crate::platform::{dom, file, focus, http, url};
use crate::shell::{fmt_num, Route};
use crate::ui::error_panel::{ErrorPanel, Failure, SITE_FILE};
use crate::ui::footer::SiteFooter;
use crate::ui::modal::ModalDemo;
use crate::ui::shortcuts::ShortcutHelp;
use crate::ui::skeleton::skeleton_view;
use crate::ui::table;
use crate::ui::topbar::Topbar;
use leptos::prelude::*;
use leptos::wasm_bindgen::JsCast;

/// 站点默认数据来源的标签。
///
/// 单独提出来是因为有三处在比它：页头显示、页头判断要不要出「恢复展板」、
/// `main` 之上判断要不要出「正在看你载入的数据」提示。三处各写一份字面量时，
/// 改一个字就会让提示与按钮同时失灵，且不会有任何报错。
pub(crate) const SITE_SOURCE: &str = "本站展板数据";

/// 跳过导航。键盘用户按 Tab 的第一站。
///
/// 文案里的「主要内容」与 `main` 的 `id` 同源（`#main`）；改一处忘了另一处，
/// 链接会静默跳到页面顶部，看着像「没反应」。
#[component]
pub(crate) fn SiteSkipLink() -> impl IntoView {
    view! {
        <a class="skip" href="#main" on:click=move |e| {
            e.prevent_default();
            focus::focus_by_id("main");
        }>"跳到主要内容"</a>
    }
}

/// 右端的「载入我的 data.json」：读文件、写全局信号，所以回调由组合根给。
///
/// 只在载入了自己的数据时才出现「恢复展板」——站点本来就在展板上，再给一颗
/// 「恢复」按钮只会让人以为当前数据是坏的。
#[component]
fn LoadOwn(
    /// 当前数据来源；等于站点默认那份时不显示「恢复展板」。
    source: RwSignal<String>,
    /// 选中文件之后：交给组合根去读、去解析、去显示错误。
    on_upload: Callback<dom::HtmlInputElement>,
    /// 恢复本站展板。
    on_reset: Callback<()>,
) -> impl IntoView {
    view! {
        <div class="load-own">
            <label class="load-btn" title="选一个自己用 assay export 导出的 data.json，网页立刻改成你的数据">
                "载入我的 data.json"
                <input type="file" accept=".json,application/json" on:change=move |ev| {
                    if let Some(input) = ev.target().and_then(|t| t.dyn_into::<dom::HtmlInputElement>().ok()) {
                        on_upload.run(input);
                    }
                } />
            </label>
            {move || (source.get() != SITE_SOURCE).then(|| view! {
                <button type="button" class="load-reset" on:click=move |_| on_reset.run(())>"恢复展板"</button>
            })}
        </div>
    }
}

/// 读入读者自己 export 的那份 `data.json`：读文件 → 纯函数解析校验 → 换信号。
///
/// 错误只写进 `load_error`，绝不半途改 `data`——否则旧数据被清空、新的又没进来，
/// 页面会卡在「正在加载」的骨架，用户以为站点坏了。
pub(crate) async fn read_own_data(
    input: dom::HtmlInputElement,
    data: RwSignal<Option<Data>>,
    source: RwSignal<String>,
    load_error: RwSignal<Option<Failure>>,
) {
    // 文件名先取下来：`File.text()` 失败时这条路唯一的现场就是「读者选了哪一个」，
    // 等失败之后再从 input 上找，一半的失败根本走不到那一步。
    let picked = input
        .files()
        .and_then(|list| list.get(0))
        .map(|f| f.name())
        .unwrap_or_default();
    match file::read_first_text(&input).await {
        Ok((name, text)) => {
            // `apply` 只在解析成功时才把新数据写进 `loaded`：失败时旧数据一个字节
            // 都不动（见 `domain::validate` 的同名测试）。
            let mut loaded = None;
            let parsed = crate::model::parse_uploaded_data(&text);
            match crate::domain::validate::apply(&mut loaded, parsed) {
                Ok(()) => {
                    data.set(loaded);
                    source.set(format!("你载入的 {name}"));
                    load_error.set(None);
                }
                Err(e) => load_error.set(Some(Failure::invalid(&picked, e))),
            }
        }
        // 读不出来是「文件没到手」，与「文件内容不对」分开：后者已经读过内容，
        // 断言它坏了；前者还没看过，只能说没读出来。
        Err(()) => load_error.set(Some(Failure::unreadable(&picked, String::new()))),
    }
}

/// 页头：顶栏 + 载入区。
///
/// 顺序（品牌 → 来源 → 入口 → 配色 → 载入区）由 `topbar.rs` 负责，这里只把
/// 载入区塞进它的 `children` 槽位。
#[component]
pub(crate) fn SiteHeader(
    route: RwSignal<Route>,
    source: RwSignal<String>,
    on_upload: Callback<dom::HtmlInputElement>,
    on_reset: Callback<()>,
) -> impl IntoView {
    view! {
        <Topbar route=route source=source>
            <LoadOwn source=source on_upload=on_upload on_reset=on_reset />
        </Topbar>
    }
}

/// 顶栏之下的仪表状态行：状态灯 + 本批规模 + 存证 / 证明条数 + 批次日期。
///
/// 位置在顶栏**之后**，不在之前。顶栏在宽屏下用一层 `position: fixed` 的
/// `::before` 铺满视口顶部 56px 做吸顶背景（`topbar.css` 那套出血方案），
/// 放在它前面的东西会被这层背景盖住——实测第一版就是这么消失的。
///
/// 滚动时它随内容一起滚走，顶栏留在顶部：这是对的，状态行是页面的抬头，
/// 不是常驻控件。
///
/// `aria-hidden` 是刻意的：这四个数在下面的 KPI 区和正文里各有一份，读屏用户
/// 不需要在页头再听一遍。它在这里的职责不是传达信息，而是让页面看起来**在运行**
/// ——一条持续存在的状态行，比任何一处大字号都更能说明「这是一台仪器，不是一份 PDF」。
#[component]
fn StatusRow(
    /// 还没有数据时只留「SYSTEM ONLINE」这一截，其余随数据出现。
    data: RwSignal<Option<Data>>,
) -> impl IntoView {
    view! {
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
    }
}

/// 页脚槽位。
///
/// 数据没进来时整块不出现：页脚印的是「哪一批、多少条」，没有数据就只剩一句
/// 复现命令，读者会拿它去验一份还不存在的产物。
#[component]
fn PageFooter(data: RwSignal<Option<Data>>) -> impl IntoView {
    view! {
        {move || data.get().map(|d| view! {
            <SiteFooter
                generated_at=d.generated_at.clone()
                total=d.total as u64
                shown=d.datasets.len()
                source=d.source.clone()
            />
        })}
    }
}

/// 页面骨架：四个 landmark 加两个常驻容器，主内容由调用方填。
///
/// `ModalDemo` 与 `ShortcutHelp` 挂在 `main` 之后、页脚之前：两者的触发按钮都要在
/// DOM 里，a11y 走查才扫得到（关着的 dialog 是 `display: none`，axe 会直接跳过）。
#[component]
pub(crate) fn PageShell(
    route: RwSignal<Route>,
    source: RwSignal<String>,
    data: RwSignal<Option<Data>>,
    on_upload: Callback<dom::HtmlInputElement>,
    on_reset: Callback<()>,
    /// 主内容槽位：路由分派出来的视图。
    children: Children,
) -> impl IntoView {
    view! {
        <div class="wrap">
            <SiteSkipLink />
            <SiteHeader route=route source=source on_upload=on_upload on_reset=on_reset />
            <StatusRow data=data />
            <main id="main" tabindex="-1">{children()}</main>
            <ModalDemo />
            <ShortcutHelp />
            <PageFooter data=data />
        </div>
    }
}

/// 载入失败横幅：「你选的文件坏了」。与站点的 `BootFailure` 分开。
///
/// 站点的展板数据保持不变是承诺，不是巧合——写在这里是为了让读者知道现在看的
/// 仍是上一份数据，不必怀疑页面已经空了一半。
///
/// 面板本身在 `ui::error_panel`（W025）：这里只负责「什么时候挂上去」与把当前
/// 地址交给它做诊断。用户文件那两路没有可重试的请求，所以不给 `retry`——
/// 下一步是重新选一次文件，按重发按钮只会原地打转。
#[component]
pub(crate) fn LoadErrorBanner(load_error: RwSignal<Option<Failure>>) -> impl IntoView {
    view! {
        {move || load_error.get().map(|f| view! {
            <ErrorPanel failure=f page=url::current_href() />
        })}
    }
}

/// 「你正在看别的数据」提示。
///
/// 必须在正文之前说：证据包与浏览器重算读的是本站展板的原始文件，不对应读者手上
/// 这一批。埋到页脚就没人看得见了。
#[component]
pub(crate) fn LoadNotice(source: RwSignal<String>) -> impl IntoView {
    view! {
        {move || (source.get() != SITE_SOURCE).then(|| view! {
            <div class="load-notice" role="status">
                <strong>"正在看你载入的数据。"</strong>
                "目录、图表和判定规则都来自你选的 data.json；但「证据包」和「在浏览器里重算」"
                "读取的是本站展板的原始文件，不对应你这批数据。要验自己的证据链，"
                "请在本机用 " <code>"assay verify-evidence"</code> "（用法见用户指南）。"
            </div>
        })}
    }
}

/// 站点展板数据取不到时的那一屏：还没失败就出骨架屏，失败就说清是哪一步。
///
/// 失败**已经**在 `http` 层分好类（超时 / 断网 / 状态码 / 正文读不成），这里
/// 把它翻成读者视角的四种之一交给 `ui::error_panel`：断网给重试，部署缺文件就说
/// 重试没用。分类不在这条链上重做一遍。
#[component]
pub(crate) fn BootFailure(
    boot_error: RwSignal<Option<http::Failure>>,
    route: RwSignal<Route>,
    on_retry: Callback<()>,
) -> impl IntoView {
    view! {
        {move || match boot_error.get() {
            // 形状由 `ui::skeleton` 按当前路由给（目录 / 详情两种），
            // 用真实行高列宽占位；这里只管「还没有数据」这一个分支。
            None => skeleton_view(&route.get_untracked()).into_any(),
            Some(f) => {
                // 这一屏为什么空着，由 `pager::load_failed_notice` 说（「没读到，不是没有」
                // 那句话只有一处实现，这里不另写一份）。它排在面板之后：读者先看清
                // 哪一步失败，再读这句概括。
                let notice = table::load_failed_notice(&f.sentence());
                view! {
                    <ErrorPanel
                        failure=Failure::from_http(&f, &site_file_url())
                        page=url::current_href()
                        retry=on_retry
                    />
                    <p class="hint">
                        {notice}
                        " 目录、图表、判定规则都来自站点根目录的 "<code>"data.json"</code>"。"
                    </p>
                }
                .into_any()
            }
        }}
    }
}

/// 站点自己那份数据的地址（`origin` + 路径 + `data.json`），进诊断串。
///
/// 用 `href` 砍掉 `#` 之后的 hash 再拼：`location.href` 是唯一在 `file://` 下也
/// 有值的东西，直接取 `origin()` 在那种环境里是 `null`。
pub(crate) fn site_file_url() -> String {
    let href = url::current_href();
    let base = href.split('#').next().unwrap_or(&href).to_string();
    crate::verify::absolute_url(&base, SITE_FILE)
}

/// 目录一条都没有时的说明。
///
/// 交给下面的表格去表达，读者只看到一个空表，很容易读成「这里没事」。
#[component]
pub(crate) fn EmptyCatalog(no_rows: bool) -> impl IntoView {
    view! {
        {no_rows.then(|| {
            let (title, body) = table::empty_state_notice();
            view! {
                <div class="load-notice" role="status">
                    <strong>{title}"："</strong>{body}
                </div>
            }
        })}
    }
}

/// 页码越界时的说明：给出「共几页、实际显示第几页」。
///
/// 不说的话，页面被 `clamp` 到末页而地址栏还写着 `dp=99`，读者只会觉得地址栏坏了。
#[component]
pub(crate) fn OutOfRange(page: RwSignal<usize>, total: usize) -> impl IntoView {
    view! {
        {move || table::out_of_range_notice(page.get(), total)
            .map(|msg| view! { <p class="load-notice" role="status">{msg}</p> })}
    }
}

/// 取站点根目录的展板数据。
///
/// 超时、退避重试与错误归类都在 `platform::http`（W080）：弱网下不再无限挂在骨架屏上，
/// 失败也按「能不能靠重试解决」分成人话——这里的职责只剩「取到展板数据并判形状」。
///
/// 三种失败分开报，因为下一步动作完全不同：
///
/// - 请求发不出去（断网 / `file://` 打开时的跨域限制）→ 换个环境或重试
/// - 服务器返回非 2xx（多半是 404，部署漏了 `data.json`）→ 得去看部署
/// - 拿到了内容但不是展板数据（比如 404 被渲染成一个 HTML 错误页）→ 同上去看部署
pub(crate) async fn fetch_site_data() -> Result<Data, http::Failure> {
    let cancel = http::Cancel::new();
    http::get_json::<Data>(
        "data.json",
        "一份展板数据",
        http::Policy::default(),
        &cancel,
    )
    .await
    // 分类原样带回：句子由面板按类给，这里不再折叠成字符串——一旦折叠，
    // 「能不能重试」就得靠 `contains` 去猜。
}

/// 只在单测里被调到的组件与常量，`-D warnings` 下不引用会被判 `dead_code`。
#[cfg(not(test))]
const _: () = {
    let _ = SiteSkipLink;
    let _ = SiteHeader;
    let _ = StatusRow;
    let _ = PageFooter;
    let _ = LoadOwn;
    let _ = PageShell;
    let _ = LoadErrorBanner;
    let _ = LoadNotice;
    let _ = BootFailure;
    let _ = EmptyCatalog;
    let _ = OutOfRange;
    let _ = read_own_data;
    let _ = site_file_url;
    let _ = SITE_SOURCE;
};

/// 骨架结构回归。
///
/// 走查是逐条点出来的，但「跳过链接是不是第一个可 Tab 的」这种顺序问题，点一遍
/// 页面反而不容易发现——读者习惯性先看内容。这里直接读渲染出来的标记顺序。
#[cfg(test)]
mod shell_tests {
    use super::*;

    /// `to_html` 走字符串渲染，不起浏览器；executor 接住就丢（同 `ui/kpi.rs`）。
    struct DropExecutor;

    impl leptos::task::CustomExecutor for DropExecutor {
        fn spawn(&self, _f: std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>) {}
        fn spawn_local(&self, _f: std::pin::Pin<Box<dyn std::future::Future<Output = ()>>>) {}
        fn poll_local(&self) {}
    }

    fn html<V: IntoView + 'static>(f: impl FnOnce() -> V) -> String {
        let _ = leptos::task::Executor::init_local_custom_executor(DropExecutor);
        Owner::new().with(|| f().into_view().to_html())
    }

    /// 渲染整副骨架，主内容给一段固定标记。
    fn shell() -> String {
        html(|| {
            PageShell(
                PageShellProps::builder()
                    .route(RwSignal::new(Route::List))
                    .source(RwSignal::new(SITE_SOURCE.to_string()))
                    .data(RwSignal::new(None::<Data>))
                    .on_upload(Callback::new(|_| {}))
                    .on_reset(Callback::new(|_| {}))
                    .children(Box::new(|| "正文".into_any()))
                    .build(),
            )
        })
    }

    /// 验收点一：跳过链接必须排在 `header` 与 `main` 之前。
    /// 只靠 CSS 藏起来不算——标记在后面时，Tab 顺序仍然是先过整条顶栏。
    #[test]
    fn skip_link_is_the_first_tabbable_thing() {
        let out = shell();
        let skip = out.find("class=\"skip\"").expect("骨架里没有跳过链接");
        let header = out.find("<header").expect("骨架里没有 header");
        let main = out.find("id=\"main\"").expect("骨架里没有 main");
        assert!(skip < header, "跳过链接排在了顶栏之后：{out}");
        assert!(skip < main, "跳过链接排在了 main 之后：{out}");
        // 它是真链接，且指向 main 的 id——两处必须同名，否则点击跳到页面顶部。
        assert!(
            out.contains("href=\"#main\""),
            "跳过链接没有指向 #main：{out}"
        );
    }

    /// 验收点二：`header` / `nav` / `main` / `footer` 的骨架在，`main` 可程序化
    /// 聚焦（`tabindex="-1"`），当前页仍是 `aria-current="page"`。
    #[test]
    fn landmarks_and_current_page_survive() {
        let out = shell();
        assert!(out.contains("id=\"main\""), "缺 main：{out}");
        assert!(
            out.contains("tabindex=\"-1\""),
            "main 不能被程序化聚焦：{out}"
        );
        assert!(out.contains("<nav"), "缺导航：{out}");
        assert!(
            out.contains("aria-current=\"page\""),
            "导航没有标出当前页：{out}"
        );
        // 标记唯一：`aria-current` 亮了不止一项时，读屏会念出两个当前页。
        assert_eq!(
            out.matches("aria-current=\"page\"").count(),
            1,
            "当前页标了不止一处：{out}"
        );
    }
}

/// 路由回归。
///
/// 路由全是手写的 `strip_prefix` / 精确相等，改一处 href 或前缀顺序就可能让某个
/// 视图 404（其实是静默落回目录），而不会报错。这里用一张**用例表**逐条钉住
/// 「hash → 视图 + 字段」，并额外加一道门禁：用例表必须覆盖全部视图种类，
/// 新增视图没补断言就红。
///
/// 放在本文件而不是 `app.rs`：这组用例只跟路由表有关，与组合根持有的信号无关；
/// 留在 `app.rs` 里会把骨架压成三百多行，读者翻到分派逻辑之前要先过一遍十九条断言。
#[cfg(test)]
mod route_regression {
    use super::*;
    use crate::shell::parse_route;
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
            Route::Compare => "compare",
            Route::NotFound => "notfound",
        }
    }

    /// 全部视图种类。新增视图要在 `kind_name` 里加分支（否则编译失败），
    /// 也要在这里登记；下面的覆盖测试拿它和用例表比对，缺一个就点名。
    /// 它紧挨着 `kind_name` 放，改一处很难漏掉另一处。
    const ALL_KINDS: [&str; 9] = [
        "list", "detail", "proof", "dept", "depts", "proofs", "checks", "compare", "notfound",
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
                note: "目录首页",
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
            Case {
                hash: "#/compare?a=2026-11-14&b=2026-11-21",
                want: Route::Compare,
                note: "批次对比带两批",
            },
            Case {
                hash: "#/nope",
                want: Route::NotFound,
                note: "认不出来的路径落到 404，不再冒充目录",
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

    /// 未知路由要明确落到 404，**只有空路径**才是首页。
    ///
    /// 早先的做法是「认不出来就回目录」：链接打错和首页一模一样，读者只会觉得
    /// 页面内容不对，然后照那串错地址再写一遍。这里把两边钉死——空 hash 走首页，
    /// 其余一律 404。
    #[test]
    fn only_empty_path_goes_home_unknown_paths_become_not_found() {
        for hash in ["", "#", "#/", "#/?p=20", "#/?q=%E5%85%AC%E5%AE%89"] {
            assert_eq!(parse_route(hash), Route::List, "{hash} 是首页");
        }
        for hash in [
            "#/nope", "#/dept", "#/detail", "#/proof", "#/depts/", "#/404",
        ] {
            assert_eq!(parse_route(hash), Route::NotFound, "{hash} 应进 404 视图");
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
