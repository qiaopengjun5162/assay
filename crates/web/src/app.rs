//! 单页应用：目录 / 详情 / 证明三个视图。
//!
//! 路由走 hash（`#/detail/<id>`），刷新可直达；不引第三方路由库。
//!
//! 这里**只做组合根**：持有全局信号、分派视图。页头、页脚、跳过链接与四个
//! landmark 的摆位在 `ui/navigation.rs`（`PageShell`），本文件只剩「拿到的路由
//! 该渲染哪个视图」这一件事。路由回归用例也搬去了 `ui/navigation.rs`，它们的
//! 对象是路由表，不是这里的信号。

use crate::model::Data;
use crate::platform::{dom, http, url, view_transition};
use crate::shell::{hash_query_page, parse_route, query_page, set_page_in_hash, Route};
use crate::ui::command::CommandPalette;
use crate::ui::error_panel::Failure as LoadFailure;
use crate::ui::navigation::{
    fetch_site_data, read_own_data, BootFailure, EmptyCatalog, LoadErrorBanner, LoadNotice,
    OutOfRange, PageShell, SITE_SOURCE,
};
use crate::ui::toast::ToastHost;
use crate::views::board::{list_view, Filters};
use crate::views::compare::compare_view;
use crate::views::dashboard::checks_page;
use crate::views::dept::dept_view;
use crate::views::depts::depts_index;
use crate::views::detail::{detail_view, proof_view, proofs_index};
use crate::views::notfound::notfound_view;
use leptos::prelude::*;

#[component]
pub fn App() -> impl IntoView {
    let data = RwSignal::new(None::<Data>);
    // 数据来源标签：页面顶部如实显示「本站展板」还是「你载入的 xxx.json」，
    // 免得用户看着别人的数据以为是自己刚载入的那份。
    let source_label = RwSignal::new(SITE_SOURCE.to_string());
    // 用户文件那一路的错误。载荷是 `Failure` 而不是字符串：面板要按类给下一步，
    // 「文件读不出来」与「字段对不上」塌成一句话之后，就只剩「重试」这条路可走。
    let load_error = RwSignal::new(None::<LoadFailure>);
    let route = RwSignal::new(parse_route(&url::current_hash()));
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
        // 上一次真正交给渲染的视图。**不能用 `route` 信号自己比**：视图里的链接
        // （目录行、面包屑、顶栏）在 `on:click` 里已经先 `route.set` 了，等
        // `hashchange` 跑到这里，信号里早就是新值——比出来永远是「同一页」，
        // 过渡一次也不会发起。所以另记一份「屏幕上那份」，切完再跟上。
        let mut shown = parse_route(&url::current_hash());
        let cb = Closure::<dyn FnMut(dom::Event)>::new(move |_| {
            if let Some(w) = dom::window() {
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
                // 换视图这一步包进过渡（W069）：只有视图真的变了才动，同页只换
                // 参数（页码 / 筛选）直接切；不支持、系统要求减弱动效也直接切，
                // 判定与降级都在 `platform::view_transition`，这里不重复判。
                view_transition::switch(&shown, &r, {
                    let next = r.clone();
                    move || route.set(next)
                });
                shown = r.clone();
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
        if let Some(w) = dom::window() {
            dom::listen(&w, "hashchange", &cb, false);
        }
        cb.forget();
    }

    // 站点自己的展板数据拉不下来时的错误。与 `load_error`（用户上传的文件坏了）
    // 分开：一个是「这个站点部署有问题」，一个是「你选的文件有问题」，下一步动作不同。
    // 这里存请求层的 `Failure` 而不是它渲染好的句子：能不能重试是判断不是文案，
    // 折成字符串之后只能靠 `contains("重试")` 去猜。
    let boot_error = RwSignal::new(None::<http::Failure>);

    // 拉一份本站展板数据。三处共用：首次进入、错误态的「重试」、「恢复展板」。
    //
    // 失败**只**写 boot_error，绝不半途清空已有的 data——旧数据被清掉、新的又没进来，
    // 页面就卡在骨架屏上，而用户看不出是「还在加载」还是「已经失败」。
    let load_site = move || {
        leptos::task::spawn_local(async move {
            match fetch_site_data().await {
                Ok(d) => {
                    data.set(Some(d));
                    source_label.set(SITE_SOURCE.into());
                    boot_error.set(None);
                    load_error.set(None);
                }
                Err(e) => boot_error.set(Some(e)),
            }
        });
    };
    // 首次进入就拉一次。
    load_site();

    // 载入用户自己 export 的 data.json：读文件 → 解析校验 → 换信号，
    // 实现挨着载入区（`navigation::read_own_data`）。
    let on_upload = move |input: dom::HtmlInputElement| {
        leptos::task::spawn_local(read_own_data(input, data, source_label, load_error));
    };

    // 「恢复本站展板」就是再拉一次，和首次进入、错误态的重试是同一条路径。
    let on_reset = load_site;

    view! {
        {/* 骨架：跳过链接 → 页头 → 状态行 → main → 常驻容器 → 页脚。
            标记与顺序都在 `ui/navigation.rs`，这里只交出主内容槽位。 */}
        <PageShell
            route=route
            source=source_label
            data=data
            on_upload=Callback::new(move |input: dom::HtmlInputElement| on_upload(input))
            on_reset=Callback::new(move |()| on_reset())
        >
            <LoadErrorBanner load_error=load_error />
            <LoadNotice source=source_label />
            {move || match (data.get(), route.get()) {
                // 未知路由**先于**数据判：404 不需要数据，`data.json` 没载入时也该立刻
                // 说「这条链接不存在」，而不是让读者对着骨架屏等一份跟这个地址无关的数据。
                //
                // 打错的地址要原样印出来：只印「404」读者没法对照出错在哪个字符上。
                // hash 只有一个来源——此刻的地址栏。
                (_, Route::NotFound) => {
                    let bad_path = url::current_hash();
                    notfound_view(route, bad_path).into_any()
                }
                // 取不到 data.json 时**必须**说清楚。原来的写法是
                // `if let Ok(resp) = … { if let Ok(d) = … { … } }`：请求失败、404、
                // JSON 结构不对，三种情况全都安静地什么都不做，页面永远停在骨架屏。
                // 用户分不出「还在加载」和「已经失败」，只能一直等。
                (None, _) => view! {
                    <BootFailure
                        boot_error=boot_error
                        route=route
                        on_retry=Callback::new(move |()| load_site())
                    />
                }
                .into_any(),
                (Some(d), Route::List) => {
                    // 读到数据但一条都没有：单独说清「空不等于没问题」。
                    // 交给 board 的空白列表区去表达的话，读者只看到一个空表格。
                    let no_rows = d.datasets.is_empty();
                    view! {
                        <EmptyCatalog no_rows=no_rows />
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
                    view! {
                        <OutOfRange page=depts_page total=dept_total />
                        {depts_index(d, route, depts_page, dept_page)}
                    }
                    .into_any()
                }
                (Some(d), Route::Proofs) => proofs_index(d, route, proofs_page).into_any(),
                (Some(d), Route::Checks) => checks_page(d, route).into_any(),
                // 对比页只要历史批次，不要把整份数据搬进去：它一页只用那七个计数，
                // 顺带让「载入自己的 data.json」也能比自己的两批。
                //
                // `all_history` 把本批曲线与其它源的曲线并成一张表（`histories` 缺字段时
                // 就等于 `history`，单源页面逐字不变）；曲线页仍只画 `history`——两个源的
                // 点画在同一条线上，涨跌没有意义（`core::history::append` 拒绝的正是这个）。
                (Some(d), Route::Compare) => compare_view(d.all_history(), route).into_any(),
            }}
            // 命令面板（W063）挂在组合根、跟着根组件活：窗口级 ⌘K 监听只挂一次，
            // 跳转与索引都读同一份 `data`。放在视图之外——它跳的是别的视图，
            // 不该因为当前这一页重渲染而跟着卸载重建。
            <CommandPalette data=data />
            // 复制、导出这类操作的回执挂在这里，一次就够：跟着视图走的话，
            // 跳页会把还在读的那一条一起带走（W065 / W071）。
            <ToastHost />
        </PageShell>
    }
}
