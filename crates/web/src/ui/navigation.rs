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
use crate::platform::{dom, file, http, url};
use crate::shell::{fmt_num, Route};
use crate::ui::error_panel::{ErrorPanel, Failure, SITE_FILE};
use crate::ui::footer::SiteFooter;
use crate::ui::modal::ModalDemo;
use crate::ui::shortcuts::ShortcutHelp;
use crate::ui::skeleton::skeleton_view;
use crate::ui::skip_link::{SiteSkipLink, MAIN_ID};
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
            <main id=MAIN_ID tabindex="-1">{children()}</main>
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
    /// 标记本身归 `ui/skip_link.rs`（那里钉 `href` / 文案 / 落点环），这里只钉顺序。
    #[test]
    fn skip_link_is_the_first_tabbable_thing() {
        let out = shell();
        let skip = out.find("class=\"skip\"").expect("骨架里没有跳过链接");
        let header = out.find("<header").expect("骨架里没有 header");
        let main = out
            .find(&format!("id=\"{MAIN_ID}\""))
            .expect("骨架里没有 main");
        assert!(skip < header, "跳过链接排在了顶栏之后：{out}");
        assert!(skip < main, "跳过链接排在了 main 之后：{out}");
        // 它是真链接，且指向 main 的 id——两处必须同名，否则点击跳到页面顶部。
        assert!(
            out.contains(&format!("href=\"#{MAIN_ID}\"")),
            "跳过链接没有指向 main 的 id：{out}"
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

// 路由回归用例（hash → 视图、视图 → hash、覆盖门禁）随 W081 搬进了
// `state/router.rs`：它们的对象是那张路由表本身，与这里的骨架摆位无关。
