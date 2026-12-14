//! Service Worker 注册与离线状态提示（W093）。
//!
//! worker 本体在 `crates/web/sw.js`，这里只做三件事，都挂在应用启动之前：
//!   1. 注册 worker（`./sw.js`，默认作用域就是站点根——它在 dist 根目录）；
//!   2. 从 worker 收到「这次走了缓存」时，把离线状态显示出来；
//!   3. 断网打开时，页面里已经有 worker 写下的 `data-assay-offline`，这里据此
//!      第一帧就显示状态，不必等消息。
//!
//! **注册失败不阻断页面**：整段注册跑在一个 `spawn_local` 里，失败只写一句
//! `console.warn`。会场网络半通、浏览器禁存储、旧 Safari，都只该损失「断网可开」
//! 这一条，不该连页面一起打不开。
//!
//! 状态文案只说两件事：这是存档、断言不是新的。不写「离线模式」这种听着像功能
//! 开关的词——读者真正要判断的是「我看到的数字还作不作数」。

use leptos::wasm_bindgen::closure::Closure;
use leptos::wasm_bindgen::JsCast;
use wasm_bindgen_futures::{spawn_local, JsFuture};

/// 断网时 worker 写进 `<html>` 的标记，与 `sw.js::OFFLINE_ATTR` 逐字一致。
pub const OFFLINE_ATTR: &str = "data-assay-offline";

/// 离线状态条的 id。重复调用只留一条，不叠罗汉。
pub const NOTE_ID: &str = "assay-offline-note";

/// 状态文案。只说「存档 + 不是新数据」，不给读者「还在更新」的错觉。
pub const NOTE_TEXT: &str = "离线 · 打开的是本机存档，断言来自上一次抓取，不是新数据";

/// worker 脚本名。放在 dist 根目录，作用域才是 `/`（放进子目录就只能管子目录）。
const SW_FILE: &str = "sw.js";
const SW_URL: &str = concat!("./", "sw.js");

/// worker 发来的消息：纯字符串，不解析 JSON。
const MSG_OFFLINE: &str = "assay-offline";
const MSG_ONLINE: &str = "assay-online";

/// 状态条的样式。写在这里而不是 `style/`：这条元素由平台层插进 `<body>`，
/// 没有对应的视图文件认领它，样式跟着代码走才不会两处找。颜色一律走令牌。
const NOTE_STYLE: &str = concat!(
    "position:fixed;inset-block-start:12px;inset-inline-end:12px;z-index:60;",
    "max-inline-size:32rem;padding:10px 14px;border-radius:10px;",
    "background:var(--warn-bg);color:var(--warn);border:1px solid var(--line-strong);",
    "box-shadow:var(--shadow-2);font:var(--fs-12)/var(--lh-snug) var(--font-sans);",
);

/// 注册失败的原因。分开只是因为打印时能看出是「环境没有」还是「本站被拒」。
enum SwError {
    Unsupported,
    Rejected(String),
}

impl std::fmt::Display for SwError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported => write!(f, "不是安全上下文或没有 Service Worker"),
            Self::Rejected(why) => write!(f, "注册被拒：{why}"),
        }
    }
}

/// 这份文档的交付方式。决定状态条与 `assay-online` 消息怎么处理。
///
/// 之前两个函数都收 `archived: bool`（Clean Code Ch.3.7 禁项）：
/// `listen_window(&win, true)` 里那个 `true` 得翻定义才知道“真”是什么。
/// 换 enum 后，两条交付形态在签名上就能看见。
#[derive(Clone, Copy, PartialEq, Eq)]
enum SiteState {
    /// 从网络取回，`assay-online` 可以摘条。
    Live,
    /// 从 worker 缓存取回（HTML 上有 `data-assay-offline="1"`）；
    /// “网络回来”不等于数字变新，`assay-online` 不摘条。
    Archived,
}

/// 在应用挂载前调用。任何一步失败都只降级，不返回错误。
pub fn install() {
    let Some(win) = web_sys::window() else { return };

    // 这份文档本身是不是从缓存里交付的。它一旦成立就**不能撤销**：
    // 状态条说的是「页面里的断言来自上一次抓取」，而某个子资源后来走 HTTP 缓存
    // 取成功（worker 会因此发一条 `assay-online`）并不会让数字变新。
    //
    // 之前每一句 `assay-online` 都直接把条子摘掉，于是断网刷新时状态条闪一下就没了
    // ——恰好是最需要它的那一刻。`verify-offline.sh` 的 503 一段反复红的就是这条。
    let state = if offline_marked() {
        SiteState::Archived
    } else {
        SiteState::Live
    };
    if state == SiteState::Archived {
        show_note();
    }
    listen_window(&win, state);
    listen_worker(&win, state);

    // 注册异步跑：首屏不用等它。
    spawn_local(async move {
        if let Err(why) = register().await {
            warn(format!("service worker 未启用（页面照常可用）：{why}"));
        }
    });
}

async fn register() -> Result<(), SwError> {
    let win = web_sys::window().ok_or(SwError::Unsupported)?;
    // file:// 与普通 http 都不是安全上下文，注册必然失败；先挡掉省一条报错。
    if !win.is_secure_context() {
        return Err(SwError::Unsupported);
    }
    let container = win.navigator().service_worker();
    // 老的 Safari 上没有 service_worker，`register` 会抛；这里只能等 Promise 拒。
    let value = JsFuture::from(container.register(SW_URL))
        .await
        .map_err(|e| SwError::Rejected(format!("{e:?}")))?;
    // 顺手查一次更新：旧标签页长期开着时也会在一轮之后拿到新版本。
    // `update` 自己失败无所谓，下一次导航仍然会查。
    if let Ok(reg) = value.dyn_into::<web_sys::ServiceWorkerRegistration>() {
        if let Ok(p) = reg.update() {
            spawn_local(async move {
                let _ = JsFuture::from(p).await;
            });
        }
    }
    Ok(())
}

fn listen_window(win: &web_sys::Window, state: SiteState) {
    let offline = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| show_note());
    let _ = win.add_event_listener_with_callback("offline", offline.as_ref().unchecked_ref());
    // `SiteState::Archived` 下不挂 `online`：网络回来不等于这份存档变新了。
    if state == SiteState::Live {
        let online = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| hide_note());
        let _ = win.add_event_listener_with_callback("online", online.as_ref().unchecked_ref());
        online.forget();
    }
    // 两个闭包活到进程结束，泄露一次换掉一堆生命周期参数。
    offline.forget();
}

fn listen_worker(win: &web_sys::Window, state: SiteState) {
    let cb = Closure::<dyn FnMut(web_sys::Event)>::new(move |ev: web_sys::Event| {
        let Some(msg) = ev.dyn_ref::<web_sys::MessageEvent>() else {
            return;
        };
        match msg.data().as_string().as_deref() {
            Some(MSG_OFFLINE) => show_note(),
            // worker 发 `assay-online` 说的是「刚这笔请求走通了网络」，不是
            // 「这份页面里的数据变新了」。存档页收到它不该摘条（见 `install`）。
            Some(MSG_ONLINE) if state == SiteState::Live => hide_note(),
            _ => {}
        }
    });
    let _ = win
        .navigator()
        .service_worker()
        .add_event_listener_with_callback("message", cb.as_ref().unchecked_ref());
    cb.forget();
}

/// 页面是被 worker 从缓存里取出来的吗。
fn offline_marked() -> bool {
    document()
        .and_then(|d| d.document_element())
        .and_then(|e| e.get_attribute(OFFLINE_ATTR))
        .as_deref()
        == Some("1")
}

/// 显示状态条。已有就复用，不叠第二条。
fn show_note() {
    let Some(doc) = document() else { return };
    if doc.get_element_by_id(NOTE_ID).is_some() {
        return;
    }
    let Ok(el) = doc.create_element("div") else {
        return;
    };
    let _ = el.set_attribute("id", NOTE_ID);
    // role=status 自带 aria-live=polite：读屏会播报，但不打断正在读的正文。
    let _ = el.set_attribute("role", "status");
    let _ = el.set_attribute("style", NOTE_STYLE);
    el.set_text_content(Some(NOTE_TEXT));

    // 插进 body：状态条是页面的一部分，先在 DOM 里再靠 fixed 浮起来。
    // body 还没解析出来时退到根元素，免得装机时序不同就丢一条。
    let host: Option<web_sys::Node> = doc
        .body()
        .map(|b| b.unchecked_into())
        .or_else(|| doc.document_element().map(|e| e.unchecked_into()));
    if let Some(host) = host {
        let _ = host.append_child(&el.unchecked_into());
    }
}

fn hide_note() {
    if let Some(el) = document().and_then(|d| d.get_element_by_id(NOTE_ID)) {
        el.remove();
    }
}

fn document() -> Option<web_sys::Document> {
    web_sys::window().and_then(|w| w.document())
}

fn warn(msg: String) {
    leptos::logging::warn!("{msg}");
}

#[cfg(not(test))]
const _: () = {
    // 只在测试或 wasm 侧单用一处，让 native 构建不报 dead_code。
    let _ = SW_URL;
    let _ = SW_FILE;
};

#[cfg(test)]
mod tests {
    use super::*;

    const WEB: &str = env!("CARGO_MANIFEST_DIR");
    const SW_JS: &str = include_str!("../../sw.js");
    const TRUNK: &str = include_str!("../../Trunk.toml");
    const MAIN: &str = include_str!("../main.rs");

    #[test]
    fn sw_js_ships_the_same_offline_attribute() {
        // 一处写 `data-assay-offline`、一处写 `data-offline`，页面照样能开，
        // 只是状态条永远不出现——没有报错，最像「门禁已经绿了」的那种坏。
        assert!(
            SW_JS.contains(&format!("const OFFLINE_ATTR = '{OFFLINE_ATTR}'")),
            "sw.js 里的标记属性与 sw.rs::OFFLINE_ATTR 不一致"
        );
        assert!(
            SW_JS.contains("${OFFLINE_ATTR}=\"1\""),
            "sw.js 没有把标记写进返回的 HTML"
        );
    }

    #[test]
    fn build_hook_stamps_the_cache_name() {
        // 版本号策略：占位符由 post_build 换成产物哈希，缓存名随之改变。
        assert!(
            SW_JS.contains("__ASSAY_BUILD__"),
            "sw.js 里没有构建号占位符"
        );
        assert!(
            TRUNK.contains("stage = \"post_build\""),
            "Trunk.toml 没有 post_build 钩子"
        );
        // 写的是**暂存目录**：post_build 之后 trunk 才把暂存目录整体顶替 dist，
        // 直接写 dist 会被下一次「applying new distribution」盖掉。
        //
        // 这段动作原先是 Trunk.toml 里的内联 python，断言因此能逐字钉住
        // `(stage / "sw.js")`；实现搬进 `crates/gates` 后，这里钉的是**本模块拥有的
        // 契约**（钩子被接上、子命令名字对），而「写暂存目录而不是 dist」「占位符
        // 没换掉就报错」两条由 crates/gates/src/sw.rs 的单测守。不在这里 include 别
        // 个 crate 的源码：那会造出一条 Cargo.toml 里看不见、架构门禁也不看的依赖边。
        assert!(
            TRUNK.contains("assay-gates") && TRUNK.contains("sw-fingerprint"),
            "Trunk.toml 的 post_build 没接上 sw 指纹注入"
        );
        // 缓存名必须真的带着构建号，否则换版本也不会失效。
        // 名字由 `CACHE_PREFIX` 前缀拼出（activate 就是按这个前缀删旧缓存的），
        // 所以断言也认前缀，不再钉死字面量 `assay-`：两处分叉时清旧缓存会删不着。
        assert!(
            SW_JS.contains("${CACHE_PREFIX}shell-${BUILD}")
                && SW_JS.contains("${CACHE_PREFIX}runtime-${BUILD}"),
            "缓存名没带上构建号"
        );
    }

    #[test]
    fn activate_drops_every_stale_cache() {
        // 只删「上一版」不够：连着升两级的人会留下一代垃圾，所以按前缀整批删，
        // 只保当前这两只。
        assert!(
            SW_JS.contains("n.startsWith(CACHE_PREFIX)"),
            "没有按前缀挑旧缓存"
        );
        assert!(SW_JS.contains("caches.delete(n)"), "挑出来了却没删");
        assert!(
            SW_JS.contains("n !== SHELL_CACHE && n !== RUNTIME_CACHE"),
            "会把当前缓存一起删掉"
        );
    }

    #[test]
    fn shell_is_precached_with_its_stylesheets() {
        // 壳、样式、数据在安装时就进缓存：断网那一刻已经没有网络去补了。
        for seed in ["./index.html", "./style/main.css", "./data.json"] {
            assert!(SW_JS.contains(&format!("'{seed}'")), "壳没有预缓存 {seed}");
        }
        // CSS 已在构建时拼接为单份 main.css，不再有 @import 子文件需要递归发现。
        assert!(
            !SW_JS.contains("function imports"),
            "sw.js 不应再有 @import 递归发现逻辑（已拼接）"
        );
        // 导航失败必须给带标记的缓存壳，不能只给空响应。
        assert!(
            SW_JS.contains("offlineDocument(cached)"),
            "导航失败没有降级到离线页"
        );
    }

    #[test]
    fn precache_list_stays_same_origin() {
        let seeds = SW_JS
            .split("const SHELL_SEEDS = [")
            .nth(1)
            .and_then(|s| s.split("];").next())
            .expect("找不到 SHELL_SEEDS");
        for seed in seeds.split('\'') {
            let seed = seed.trim().trim_end_matches(',').trim();
            if seed.is_empty() {
                continue;
            }
            assert!(
                seed.starts_with("./"),
                "预缓存项 {seed} 不是站内相对路径：外链一断就拖住整次安装"
            );
        }
    }

    #[test]
    fn sw_is_served_from_the_site_root() {
        // 作用域 = 脚本所在目录。放进子目录，页面就不在作用域里，等于没装。
        assert_eq!(SW_URL, concat!("./", "sw.js"));
        assert_eq!(SW_FILE, "sw.js");
        assert!(
            std::path::Path::new(WEB).join(SW_FILE).is_file(),
            "crates/web/{SW_FILE} 不存在：钩子复制的是空文件"
        );
    }

    #[test]
    fn install_runs_before_mount_and_never_blocks() {
        // 注册放在挂载之前：断网打开时标记一到位就能显示状态；
        // 但注册本身在 spawn_local 里，挂载不等它。
        assert!(
            MAIN.contains("platform::sw::install();"),
            "main.rs 没调用 install"
        );
        let call = MAIN
            .find("platform::sw::install();")
            .expect("没有 install 调用");
        let mount = MAIN.find("mount_to_body").expect("没有 mount_to_body");
        assert!(call < mount, "install 必须在挂载之前");
        assert!(
            SW_JS.contains("skipWaiting"),
            "新版本不会立刻接手，旧缓存永远换不掉"
        );
    }

    #[test]
    fn note_text_avoids_the_four_banned_words() {
        for banned in ["榜单", "排名", "打分", "评分"] {
            assert!(!NOTE_TEXT.contains(banned), "状态文案里出现了「{banned}」");
        }
        // 文案里必须同时说清「这是存档」和「不是新数据」，少一句读者就会当成新数。
        assert!(
            NOTE_TEXT.contains("存档") && NOTE_TEXT.contains("不是新数据"),
            "文案没同时说清「这是存档」和「不是新数据」"
        );
    }
}
