//! 路由切换的淡入：`startViewTransition` 的封装与降级判定。
//!
//! 归 W069 所有。换页原先是一下子换完，白屏闪一帧；这里把「旧页面拍一张快照 → 改 DOM →
//! 新页面淡入」交给浏览器，代价只有一条 CSS 过渡。
//!
//! 三条口径，都是「可用性优先于好看」：
//!
//! 1. **只在视图真的变了时才动**。同一页只换参数（页码、筛选、对比批次）时，DOM 只动
//!    一小块，整页淡入反而像卡了半拍——那种切换直接走，见 [`Direct::SamePage`]。
//! 2. **不支持就立刻切**。`startViewTransition` 缺失、被策略关掉、探测本身抛错，一律
//!    当场改 DOM，不等任何东西：动效不是功能，不能为了它让翻页慢一帧甚至不翻。
//! 3. **减弱动效时根本不发起过渡**。这里不靠 CSS 把时长压成 0——那仍然会走一遍
//!    快照与遮罩；直接在 JS 侧不调 API，连合成的开销都省掉。
//!
//! 判定（[`plan`]）是纯函数：三份输入、四种结论，native 上可整组单测。真正碰浏览器的
//! 只有 [`switch`] 一层，且它**保证 `update` 恰好跑一次**——走过渡也是、降级也是。
//!
//! 过渡期间快照层压在页面上，默认会吃掉点击；`transitions.css` 里给
//! `::view-transition` 写了 `pointer-events: none`，所以动画没跑完也能马上点下一处。

use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;
use wasm_bindgen::JsValue;

use super::dom;
use super::error;

/// 浏览器这侧有没有可用的 `startViewTransition`。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Support {
    /// 有，可以发起过渡。
    Available,
    /// 没有：老浏览器、被策略关掉、探测失败都算这一类。降级相同，所以不再细分。
    Missing,
}

/// 系统这侧的动效偏好（`prefers-reduced-motion`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motion {
    /// 没要求减弱，照常动。
    Fine,
    /// 要求减弱：不渲过渡。
    Reduced,
}

/// 这一次切换怎么走。
///
/// 降级不是一个布尔值而是带原因的枚举：几种原因在页面上都表现为「立刻切」，但排查时
/// 「为什么没动」需要能说出来，单测也要能逐个钉住。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plan {
    /// 包进 `startViewTransition`，由 `transitions.css` 淡入。
    Transition,
    /// 直接改 DOM，不发起过渡。
    Direct(Direct),
}

/// [`Plan::Direct`] 的原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direct {
    /// 前后是同一个视图，只有参数变了。
    SamePage,
    /// 系统要求减弱动效。
    ReducedMotion,
    /// 浏览器不支持。
    NoSupport,
}

/// 这一次要不要动。纯函数：三份输入、四种结论。
///
/// 判序是「同一页 → 减弱动效 → 不支持」。三条都落到 [`Plan::Direct`]，顺序只决定
/// 给出的原因；把同一页排在最前是因为它是导航本身的性质，在能力未知时也成立。
pub fn plan<T: PartialEq + ?Sized>(
    before: &T,
    after: &T,
    support: Support,
    motion: Motion,
) -> Plan {
    if before == after {
        return Plan::Direct(Direct::SamePage);
    }
    if motion == Motion::Reduced {
        return Plan::Direct(Direct::ReducedMotion);
    }
    match support {
        Support::Available => Plan::Transition,
        Support::Missing => Plan::Direct(Direct::NoSupport),
    }
}

/// 换一次视图：`update` 是真正改 DOM 的那一步（在 `app.rs` 里就是 `route.set`）。
///
/// `update` 恰好跑一次：
///
/// - 判定为直接切 → 立即调；
/// - 判定为过渡但 API 临场抛错 → 兜底立即调，不让页面停在那儿；
/// - 正常发起过渡 → 由浏览器在拍完旧快照后调，且只看 [`Slot`] 是否还在，重复调是空操作。
pub fn switch<T, F>(before: &T, after: &T, update: F)
where
    T: PartialEq + ?Sized,
    F: FnOnce() + 'static,
{
    match plan(before, after, support(), motion()) {
        Plan::Direct(_) => update(),
        Plan::Transition => animate(update),
    }
}

/// 浏览器有没有这个 API。
///
/// 走 `Reflect::get` 而不是 `Document::start_view_transition`：后者在 web-sys 里挂在
/// `web_sys_unstable_apis` 之下，得给 wasm 构建加一个 `--cfg`，而 CI 会把 `RUSTFLAGS`
/// 整个置空（见 AGENTS.md），cfg 会跟着一起没了。`Reflect` 两个目标上都编译得过。
///
/// 每一步都当成可能失败：没有 document、取属性抛错、取回来的不是函数，一律 `Missing`。
fn support() -> Support {
    let Some(doc) = dom::document() else {
        return Support::Missing;
    };
    let found = js_sys::Reflect::get(&doc, &JsValue::from_str("startViewTransition"))
        .ok()
        .and_then(|v| v.dyn_into::<js_sys::Function>().ok());
    match found {
        Some(_) => Support::Available,
        None => Support::Missing,
    }
}

/// 系统有没有要求减弱动效。取不到就按「没要求」处理，与 `dom::prefers_reduced_motion`
/// 同向：读不出来时宁可动。
fn motion() -> Motion {
    if dom::prefers_reduced_motion() {
        Motion::Reduced
    } else {
        Motion::Fine
    }
}

/// `update` 的一次性槽。浏览器可能把回调延迟一帧才调，槽得活过 `switch` 的栈帧，
/// 所以放 `Rc<Cell<Option<…>>>`；重复进入时槽已空，等于空操作。
///
/// 用 `Rc` + `Cell` 而不是 `Arc<Mutex>`：回调只在主线程跑。
type Slot = std::rc::Rc<std::cell::Cell<Option<Box<dyn FnOnce()>>>>;

/// 过渡结算的兜底上限。正常浏览器一帧就够（`rAF`），这里只为「帧永远不来」兜底。
const SETTLE_TIMEOUT_MS: i32 = 300;

/// 把 DOM 更新交给浏览器去拍快照。
fn animate<F: FnOnce() + 'static>(update: F) {
    let Some((doc, start)) = start_fn() else {
        // 探测说有能力、取的时候却没有：按不支持处理。
        update();
        return;
    };
    let slot: Slot = std::rc::Rc::new(std::cell::Cell::new(Some(Box::new(update))));
    let taken = slot.clone();
    // 回调**返回一个 promise**：Leptos 的副作用在微任务里刷 DOM，回调同步返回时新节点
    // 还没上屏，浏览器会在旧状态上再拍一张新快照，看着就是「没动」。promise 让浏览器
    // 等到 DOM 真的新了再拍。
    let cb = Closure::<dyn FnMut() -> JsValue>::new(move || match taken.take() {
        Some(update) => settle(update),
        // 浏览器调了两次（先跳过又重跑同一笔过渡）：不要再改一次。
        None => JsValue::UNDEFINED,
    });
    let called = slot.clone();
    // **回调必须当参数交出去**。`call0` 是零参数调用，而
    // `document.startViewTransition()` 不带更新函数照样返回一个过渡对象：
    // 浏览器拍完旧快照就没有下一步，`update` 永远跑不到——页面停在原地，
    // 控制台里一句错都没有。
    //
    // 这条写错时的表现很窄：点链接那条路在 `on:click` 里直接 `route.set`，
    // 不经过这里；只有 hash 驱动的换页（前进/后退、手改地址栏、脚本改 hash）
    // 会停在原地。`verify-offline.sh` 的「503 详情」正是用 `location.hash`
    // 切视图，是唯一踩得到它的门禁。
    match start.call1(&doc, cb.as_ref()) {
        Ok(_) => {
            // 已经交出去了，闭包得活到浏览器调它为止。
            cb.forget();
        }
        Err(e) => {
            error::report("startViewTransition", &e);
            // 抛错就不会再回调了：兜底跑一次，页面不能停着不动。
            if let Some(update) = called.take() {
                update();
            }
            drop(cb);
        }
    }
}

/// 取文档与它的 `startViewTransition`，`this` 必须是 document 本身。
fn start_fn() -> Option<(JsValue, js_sys::Function)> {
    let doc = dom::document()?;
    let start = js_sys::Reflect::get(&doc, &JsValue::from_str("startViewTransition"))
        .ok()?
        .dyn_into::<js_sys::Function>()
        .ok()?;
    let this: JsValue = doc.into();
    Some((this, start))
}

/// 跑 `update`，返回一个「下一帧才结算」的 promise。
fn settle(update: Box<dyn FnOnce()>) -> JsValue {
    let mut pending = Some(update);
    let promise = js_sys::Promise::new(&mut move |resolve, _reject| {
        if let Some(update) = pending.take() {
            update();
        }
        // 一帧足够：副作用表在本任务的微任务里就刷完了，rAF 排在它后面。
        match dom::window() {
            Some(w) => {
                let done = resolve.clone();
                let cb = Closure::once_into_js(move || {
                    let _ = done.call0(&JsValue::UNDEFINED);
                });
                if w.request_animation_frame(cb.unchecked_ref()).is_err() {
                    // 排不上帧（页面正在卸载）就当场结算，别让过渡一直挂着。
                    let _ = resolve.call0(&JsValue::UNDEFINED);
                    return;
                }
                // rAF 也可能一直不来：无头浏览器不给帧、页面被挂起、后台标签页。
                // 那时过渡永远"进行中"，旧快照的遮罩一直压在页面上——DOM 早换了，
                // 读者看到的还是上一页。给一个上限，帧与超时谁先到谁结算。
                let done = resolve.clone();
                let timeout = Closure::once_into_js(move || {
                    let _ = done.call0(&JsValue::UNDEFINED);
                });
                let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(
                    timeout.unchecked_ref(),
                    SETTLE_TIMEOUT_MS,
                );
            }
            None => {
                let _ = resolve.call0(&JsValue::UNDEFINED);
            }
        }
    });
    promise.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 回调必须**作为参数**交给 `startViewTransition`。
    ///
    /// 这条在 native 上跑不了（要真浏览器），而写错时症状又极窄：点链接在
    /// `on:click` 里直接 `route.set`，只有 hash 驱动的换页停在原地，控制台里一句错
    /// 都没有。所以退一步钉住调用形态：零参数调用会把更新函数整个丢掉。
    #[test]
    fn passes_the_update_callback_to_start_view_transition() {
        let src = include_str!("view_transition.rs");
        assert!(
            src.contains("start.call1(&doc, cb.as_ref())"),
            "回调没交给 startViewTransition: update 永远跑不到"
        );
        // 拼出来再比：直接把字面量写进断言，扫描源码时会扫到自己这一行。
        let zero_arg = concat!("start.call", "0(&doc)");
        assert!(!src.contains(zero_arg), "call0 是零参数调用，回调会被丢掉");
    }

    /// 同一页只换参数：路子没变，不要整页淡入。
    #[test]
    fn same_page_never_animates() {
        for support in [Support::Available, Support::Missing] {
            for motion in [Motion::Fine, Motion::Reduced] {
                assert_eq!(
                    plan("detail/a", "detail/a", support, motion),
                    Plan::Direct(Direct::SamePage),
                    "同页参数变化不该动（support={support:?} motion={motion:?}）"
                );
            }
        }
    }

    /// 系统要求减弱动效：有能力也不发起过渡——连快照那一步都省掉。
    #[test]
    fn reduced_motion_skips_even_when_supported() {
        assert_eq!(
            plan("list", "detail/a", Support::Available, Motion::Reduced),
            Plan::Direct(Direct::ReducedMotion),
            "减弱动效下必须直接切"
        );
    }

    /// 不支持就立即切，且原因说得出来。
    #[test]
    fn missing_support_falls_back_with_a_reason() {
        assert_eq!(
            plan("list", "detail/a", Support::Missing, Motion::Fine),
            Plan::Direct(Direct::NoSupport),
            "没有 API 时必须直接切"
        );
    }

    /// 唯一会动的那一格：换了视图、有 API、系统没要求减弱。
    #[test]
    fn only_a_real_route_change_animates_when_everything_allows() {
        assert_eq!(
            plan("list", "detail/a", Support::Available, Motion::Fine),
            Plan::Transition,
            "三者都允许时才会走过渡"
        );
    }

    /// native 上没有 document：探测要安静地给 `Missing`，不能 panic。
    #[test]
    fn probe_on_native_reports_missing() {
        assert_eq!(
            support(),
            Support::Missing,
            "没有 document 时要降级，不能 panic"
        );
        assert_eq!(motion(), Motion::Fine, "读不到偏好时按「要动」处理");
    }

    /// native 上不支持 → `switch` 必须就地跑且只跑一次。
    #[test]
    fn switch_runs_update_exactly_once_when_unsupported() {
        let hits = std::rc::Rc::new(std::cell::Cell::new(0usize));
        let counter = hits.clone();
        switch("list", "detail/a", move || {
            counter.set(counter.get() + 1);
        });
        assert_eq!(hits.get(), 1, "降级路径必须执行更新");
    }

    /// 同页时同样执行一次——只是不发动效。
    #[test]
    fn switch_still_updates_on_same_page() {
        let hits = std::rc::Rc::new(std::cell::Cell::new(0usize));
        let counter = hits.clone();
        switch("list?p=1", "list?p=1", move || {
            counter.set(counter.get() + 1);
        });
        assert_eq!(hits.get(), 1, "同页也要把更新做掉");
    }

    /// 接上真实类型：`Route` 的形状一变，这里的调用点先红。
    #[test]
    fn accepts_the_real_route_type() {
        use crate::shell::Route;
        assert_eq!(
            plan(
                &Route::List,
                &Route::Detail("x".into()),
                Support::Available,
                Motion::Fine
            ),
            Plan::Transition,
            "Route 变了就该动"
        );
        assert_eq!(
            plan(
                &Route::Depts,
                &Route::Depts,
                Support::Available,
                Motion::Fine
            ),
            Plan::Direct(Direct::SamePage),
            "同一个 Route 不动"
        );
    }

    /// 样式与判定必须一起走：时长只能引动效令牌，减弱动效有独立分支，快照层不吃点击。
    #[test]
    fn css_uses_tokens_and_honors_reduced_motion() {
        let css = include_str!("../../style/layout/transitions.css");
        assert!(
            css.contains("pointer-events: none"),
            "过渡期间快照层不能挡住点击，否则动画没完就点不动"
        );
        assert!(
            css.contains("@media (prefers-reduced-motion: reduce)"),
            "开关在过渡中途被拨过时，样式侧也要能兜住"
        );
        let animations: Vec<&str> = css
            .lines()
            .filter(|l| l.trim_start().starts_with("animation:"))
            .collect();
        assert!(!animations.is_empty(), "transitions.css 里没有动画声明");
        for line in animations {
            assert!(
                line.contains("var(--"),
                "时长必须走动效令牌，别写字面量：{line}"
            );
        }
        let entry = include_str!("../../style/main.css");
        assert!(
            entry.contains("@import \"./layout/transitions.css\";"),
            "transitions.css 必须被 main.css 引入，否则整套规则不生效"
        );
    }
}
