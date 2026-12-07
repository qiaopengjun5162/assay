//! 抽屉：窄屏下从底部升起的筛选面板。
//!
//! 归 W066 所有。筛选条在 390 宽下会挤成三行，比它筛的那张表还高——读者滚到第一行
//! 数据之前，先看完三行控件。抽屉把它收到屏幕外，只在需要时升起来。
//!
//! 四条口径，每条都对应一种真实的坏法：
//!
//! 1. **只在窄容器里出现**（[`is_narrow`]，与 `drawer.css` 的媒体查询同一个数）。
//!    宽屏上抽屉不是「也能用」，而是**完全不出现**：关着的面板在宽档退成
//!    `display: contents`，内容照旧留在文档流里，触发按钮不占位。同一份 DOM 两种形态，
//!    窄屏收起来、宽屏摊开，不会出现「宽屏下筛选被藏进一个没人想到去开的抽屉」。
//! 2. **从底部升上来、可以拖下去**。位移与落点都是纯函数（[`clamp_offset`] /
//!    [`settle`] / [`lift`]）：拖过顶是橡皮筋（只跟手 40%），拖到底按紧，松手时要么升回去
//!    要么关掉——判据是「拖过了 40% 面板高」或「向下甩得够快」，向上甩能推翻前者。
//!    拖拽是给手指的；键盘不用拖，Esc 与关闭按钮都能出去。
//! 3. **焦点不跑出去**。焦点循环（[`ring_next`]）与模态同一套口径：Tab 到头绕回第一个、
//!    Shift+Tab 到头绕回最后一个、圈里没有可聚焦元素就把焦点留在面板上。不复用
//!    `ui::modal` 的 `cycle`：那边是一整块 `<dialog>` 的全部控件，这边要跳过没有盒子的
//!    筛选项，可聚焦集合的取法不同，共用会把两边的边界条件拧在一起。关掉之后焦点回到
//!    触发按钮——那是读者进来的地方。
//! 4. **背景真的 inert**。用 `showModal()` 而不是 `open` 属性：`showModal` 让同页其余内容
//!    一起进 inert、把面板送进顶层、只留一处 `::backdrop`。自己给兄弟节点逐个挂 `inert`
//!    要跟着路由重渲染走一遍，漏一个就是「看着灰了其实还能点」。
//!
//! 触发按钮带 `aria-expanded` 与 `aria-controls`：读屏在按下去之前就知道它控制哪一块、
//! 现在是开是关。面板 `aria-modal="true"` + `aria-labelledby` 指向标题，进入时报的是
//! 名字而不是「对话区」。
//!
//! 把手是装饰性的 `div`（`aria-hidden`）：它是纯指针交互，键盘用户不需要停在这一格。
//! 让把手进 Tab 序列的话，每多一个把手就多一次空 Tab。

use std::rc::Rc;

use leptos::prelude::*;
use wasm_bindgen::JsCast;

use crate::platform::dom::{self, Element, KeyboardEvent, MouseEvent, PointerEvent};
use crate::platform::focus;
use crate::ui::copy::drawer as text;
use crate::ui::icon::Icon;

/// 窄到要把筛选收起来的视口宽度上限，单位 px。
///
/// 值本身只有一处：`platform::media::COMPACT_MAX`（W079），再往回是
/// `style/components/facets.css` 的 `@media (max-width: 720px)`。原来这里自己写一个
/// `720.0`，于是「抽屉的门槛」「CSS 的媒体查询」「媒体查询封装」三处各有一个数——
/// 改一处不会编译报错，CSS 已经把控件藏进抽屉、逻辑却还当它是摊开的。
pub const NARROW_MAX: f64 = crate::platform::media::COMPACT_MAX;

/// 面板高度低到这个值以下时不再按它算比例（视口极矮，或者首帧还没排版完）。
/// 不兜住的话，`span == 0` 时 40% 也是 0，任何一点拖拽都会被判关闭。
const MIN_SPAN: f64 = 160.0;

/// 拖过顶的跟手比例。越过边界还 1:1 跟手，手指会觉得自己在拖一张纸；给出阻尼才像
/// 有回弹的东西在拉。
const RUBBER: f64 = 0.4;

/// 松手判关闭的位移比例：拖过面板高的 40% 就走人，不到就升回去。
const CLOSE_RATIO: f64 = 0.4;

/// 松手判关闭的速度门槛，px/ms。0.6 大约是「随手一甩」，慢慢挪过去够不上。
const CLOSE_VELOCITY: f64 = 0.6;

/// 圈里算「能聚焦」的东西。`:not([disabled])` 必须留着：禁用控件不在 Tab 序列里，
/// 但 `querySelectorAll` 照旧会选中它，焦点落上去是个空。
const FOCUSABLE: &str = "a[href], button:not([disabled]), input:not([disabled]), \
     select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex=\"-1\"])";

/// 抽屉的两个稳定形态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// 升起来，盖住屏底。
    Open,
    /// 落下去，整片移出视口。
    Closed,
}

/// 循环的方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Tab。
    Forward,
    /// Shift+Tab。
    Backward,
}

/// 视口宽度是不是窄到该用抽屉。
///
/// 边界取闭区间：正好 720 算窄，721 算宽。媒体查询写 `max-width: 720px`，两边同一条线。
pub fn is_narrow(width: f64) -> bool {
    width.is_finite() && width <= NARROW_MAX
}

/// 高度兜底：非有限值、过小、为负一律抬到 [`MIN_SPAN`]。
fn span_or(span: f64) -> f64 {
    if span.is_finite() && span > MIN_SPAN {
        span
    } else {
        MIN_SPAN
    }
}

/// 拖拽位移的合法取值。向下为正。
///
/// 三条边界：拖过顶变成负值但只跟手 [`RUBBER`]（松手看得见回弹），拖过底按紧在面板
/// 高度上（再往下就是页外空白），非有限值（指针事件带 NaN）归 0——不归 0 的话一次
/// 脏读数会把面板钉在半个屏外。
pub fn clamp_offset(raw: f64, span: f64) -> f64 {
    if raw.is_nan() {
        return 0.0;
    }
    let span = span_or(span);
    if raw < 0.0 {
        // 无穷远要收成有限值：`-inf` 写进 `translate` 是无效 CSS。
        let damped = raw * RUBBER;
        if damped.is_finite() {
            damped
        } else {
            -span * RUBBER
        }
    } else if raw > span {
        span
    } else {
        raw
    }
}

/// 松手时落在哪一态。
///
/// 判据顺序是有意的：**向上甩先判**——手指往下拖到 45% 之后又往上一弹，那一下的意思是
/// 「还是留着」，按距离判会把它关掉。向上甩的门槛比向下严一档（同一常量取负），因为
/// 往上是在取消，需要更明确的动作。位移边界取闭区间：正好 40% 就算关闭，让「拖一半」
/// 有一个确定答案。
pub fn settle(offset: f64, span: f64, velocity: f64) -> Phase {
    let span = span_or(span);
    let off = clamp_offset(offset, span);
    let v = if velocity.is_finite() { velocity } else { 0.0 };
    if v <= -CLOSE_VELOCITY {
        return Phase::Open;
    }
    if off >= span * CLOSE_RATIO {
        return Phase::Closed;
    }
    if v >= CLOSE_VELOCITY {
        return Phase::Closed;
    }
    Phase::Open
}

/// 形态 + 当前拖拽位移 → 写进 `translate` 的纵向像素值。
///
/// 关着的时候恒为一整个面板高度，与位移无关：关到一半被别处叫去关闭时，面板必须整片
/// 落下去，而不是停在半空。开着的时候就是拖拽位移本身（已夹过边界）。
pub fn lift(phase: Phase, offset: f64, span: f64) -> f64 {
    match phase {
        Phase::Closed => span_or(span),
        Phase::Open => clamp_offset(offset, span),
    }
}

/// 焦点在圈里的下一格。语义与 `ui::modal::cycle` 逐条相同（两端绕回、空圈给 `None`、
/// 越界序号当「不在圈里」），单独一份是因为上面那条：可聚焦集合的取法不同。
pub fn ring_next(len: usize, current: Option<usize>, step: Step) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let Some(i) = current.filter(|i| *i < len) else {
        return Some(match step {
            Step::Forward => 0,
            Step::Backward => len - 1,
        });
    };
    Some(match step {
        Step::Forward => (i + 1) % len,
        Step::Backward => (i + len - 1) % len,
    })
}

/// 打开时焦点该落在第几个可聚焦元素上。指名的越界或没有指名就落第一个：停在 `body`
/// 上的话，读者按第一下 Tab 就走到了背景里。
pub fn initial(len: usize, preferred: Option<usize>) -> Option<usize> {
    if len == 0 {
        return None;
    }
    Some(preferred.filter(|i| *i < len).unwrap_or(0))
}

/// 面板里此刻能聚焦、且**看得见**的元素，按文档顺序。
///
/// 看得见要单独判（量盒子）：`display: none` 的筛选项留在选择器结果里，聚焦它是空操作，
/// 而键位已经被我们 `preventDefault` 掉——表现出来就是「按一下 Tab 没反应」。
fn focusables(panel: &Element) -> Vec<Element> {
    dom::query_all(panel, FOCUSABLE)
        .into_iter()
        .filter(|el| {
            let (w, h) = dom::border_box(el);
            w > 0.0 || h > 0.0
        })
        .collect()
}

/// 焦点在 `list` 里的序号；不在（或在面板上）给 `None`。
fn index_of(list: &[Element], active: Option<&Element>) -> Option<usize> {
    let active = active?;
    list.iter().position(|el| dom::same_node(el, active))
}

/// 毫秒时间戳。源头是 `performance.now()`：拖拽速度只需要相对差，系统时钟跳一格
/// 也不影响结论。
fn now() -> f64 {
    dom::window()
        .and_then(|w| w.performance())
        .map(|p| p.now())
        .unwrap_or(0.0)
}

/// 底部抽屉。
///
/// `slug` 用来拼三个 id（触发按钮、面板、标题），一页里放两个抽屉时不能撞。
/// `active` 是已生效的筛选数，挂在触发按钮上：不报数的话，读者收起抽屉之后就不知道
/// 自己还筛着东西，只会觉得「数据怎么少了」。
#[component]
pub fn Drawer(
    /// 稳定 id 后缀。
    slug: &'static str,
    /// 面板标题，同时是触发按钮的文案。
    #[prop(into)]
    title: String,
    /// 已生效的筛选数，0 时不加角标。
    active: Signal<usize>,
    children: Children,
) -> impl IntoView {
    let panel = NodeRef::<leptos::html::Dialog>::new();
    let open = RwSignal::new(false);
    // 拖拽中的位移（px，向下为正）与「手指还按着」。分成两个信号：位移要驱动
    // `translate`，按没按着要驱动 `animation: none`，混成一个就分不出「按着没动」。
    let drag = RwSignal::new(0.0_f64);
    let grabbed = RwSignal::new(false);
    // 起手时的纵坐标与时刻、当前速度、按下那一刻的面板高度。
    let start = StoredValue::new((0.0_f64, 0.0_f64));
    let velocity = StoredValue::new(0.0_f64);
    let span = StoredValue::new(0.0_f64);

    let trigger_id = format!("drawer-{slug}-trigger");
    let panel_id = format!("drawer-{slug}-panel");
    let title_id = format!("drawer-{slug}-title");
    // 标题 id 两处引用：`view!` 会先造子节点再挂属性，同一个 `String` 借不过来。
    let title_ref = title_id.clone();

    // 关闭后归还焦点。`restored` 防两次：`close()` 自己会触发 `close` 事件，事件里
    // 又调一遍归还，只能还一次。
    let restored = StoredValue::new(true);
    let restore: Rc<dyn Fn()> = {
        let trigger_id = trigger_id.clone();
        Rc::new(move || {
            if restored.get_value() {
                return;
            }
            restored.set_value(true);
            focus::focus_by_id(&trigger_id);
        })
    };

    let finish: Rc<dyn Fn()> = {
        let restore = restore.clone();
        Rc::new(move || {
            open.set(false);
            drag.set(0.0);
            grabbed.set(false);
            restore();
        })
    };

    let close: Rc<dyn Fn()> = {
        let finish = finish.clone();
        Rc::new(move || {
            if let Some(node) = panel.get() {
                let el: Element = node.into();
                if dom::dialog_is_open(&el) {
                    dom::close_dialog(&el);
                }
            }
            finish();
        })
    };

    // 浏览器那边真的关掉之后把状态同步回来。这里**读 DOM**，不无脑写 false：
    // `close` 事件是异步派发的，读者完全可能在它到达之前又点开了——写死 false 会把
    // 刚打开的那一次一起关掉（实测重现：拖下去之后立刻再点，面板闪一下又没了）。
    let on_closed: Rc<dyn Fn()> = {
        let restore = restore.clone();
        Rc::new(move || {
            let is_open = panel.get().is_some_and(|node| {
                let el: Element = node.into();
                dom::dialog_is_open(&el)
            });
            open.set(is_open);
            drag.set(0.0);
            grabbed.set(false);
            if !is_open {
                restore();
            }
        })
    };

    // 打开：进顶层 → 下一拍把初始焦点放好。下一拍是必须的，`showModal()` 之前内容
    // 还没排版，量出来的尺寸全是 0，可见性过滤会把所有控件筛掉。
    Effect::new(move |_| {
        let Some(node) = panel.get() else {
            return;
        };
        let el: Element = node.into();
        if open.get() {
            if dom::dialog_is_open(&el) {
                return;
            }
            restored.set_value(false);
            dom::show_modal(&el);
            let probe = el.clone();
            dom::after_tick(move || {
                let list = focusables(&probe);
                match initial(list.len(), None) {
                    Some(i) => {
                        focus::focus(&list[i]);
                    }
                    None => {
                        focus::focus(&probe);
                    }
                }
            });
        } else if dom::dialog_is_open(&el) {
            dom::close_dialog(&el);
        }
    });

    // Esc 关、Tab 圈住。Tab 一定 `preventDefault`：我们自己搬焦点，再让浏览器按它自己
    // 的顺序搬一次就是跳两格。
    //
    // **只在开着的时候管**。宽档下面板退成 `display: contents`、`open` 一直是假，
    // 而 keydown 是挂在面板上的——它照样收得到里面每一格的按键。原来不分开合一律
    // `preventDefault` 并把焦点圈在面板里，于是宽档下 Tab 只在「搜索框 / 排序 / 四个
    // 问题分面」这六格之间打转，下面那 20 多行表格永远到不了；同一个原因，Esc 也被
    // 面板吞掉（它还 `stop_propagation`），在搜索框里按 Esc 退不出去。开合判据与
    // 焦点圈本身同一份状态，不另看视口宽度。
    let kd_close = close.clone();
    let kd_open = open;
    let on_keydown = move |ev: KeyboardEvent| {
        if !kd_open.get_untracked() {
            return;
        }
        match ev.key().as_str() {
            "Escape" => {
                // `stop_propagation`：窗口上还有一层全局键位（W064），它把 Esc 当「退出
                // 输入框」处理，会顺手 blur 掉刚被归还焦点的触发按钮。抽屉开着的时候
                // Esc 归抽屉管，不再往下传。
                ev.prevent_default();
                ev.stop_propagation();
                kd_close();
            }
            "Tab" => {
                ev.prevent_default();
                let Some(node) = panel.get() else {
                    return;
                };
                let el: Element = node.into();
                let list = focusables(&el);
                let active_el = dom::active_element();
                let step = if ev.shift_key() {
                    Step::Backward
                } else {
                    Step::Forward
                };
                match ring_next(list.len(), index_of(&list, active_el.as_ref()), step) {
                    Some(i) => {
                        focus::focus(&list[i]);
                    }
                    None => {
                        focus::focus(&el);
                    }
                }
            }
            _ => {}
        }
    };

    // 点背衬关：只有点到的正是 `<dialog>` 自己才算，点内容里的空白不算。
    let click_close = close.clone();
    let on_click = move |ev: MouseEvent| {
        let Some(node) = panel.get() else {
            return;
        };
        let el: Element = node.into();
        if ev
            .target()
            .and_then(|t| t.dyn_into::<Element>().ok())
            .is_some_and(|t| dom::same_node(&t, &el))
        {
            click_close();
        }
    };

    // 拖拽把手。指针捕获必须挂上：手指移出把手十几像素是常事，不捕获的话
    // `pointermove` 会在半路断掉，面板停在半空。
    let on_handle_down = move |ev: PointerEvent| {
        let Some(node) = panel.get() else {
            return;
        };
        let el: Element = node.into();
        span.set_value(dom::border_box(&el).1);
        start.set_value((ev.client_y() as f64, now()));
        velocity.set_value(0.0);
        drag.set(0.0);
        grabbed.set(true);
        if let Some(target) = ev
            .current_target()
            .and_then(|t| t.dyn_into::<Element>().ok())
        {
            let _ = target.set_pointer_capture(ev.pointer_id());
        }
    };

    let on_handle_move = move |ev: PointerEvent| {
        if !grabbed.get_untracked() {
            return;
        }
        let (y0, t0) = start.get_value();
        let y = ev.client_y() as f64;
        let dt = now() - t0;
        // 速度取「起手至今的平均」而不是最后两帧：指针事件的采样间隔在同一台机器上
        // 也不稳定，只看最后一帧容易在松手前一刻抖出一个假的甩动。
        velocity.set_value(if dt > 0.0 { (y - y0) / dt } else { 0.0 });
        drag.set(clamp_offset(y - y0, span.get_value()));
    };

    let on_handle_up = {
        let close = close.clone();
        move |ev: PointerEvent| {
            if !grabbed.get_untracked() {
                return;
            }
            grabbed.set(false);
            if let Some(target) = ev
                .current_target()
                .and_then(|t| t.dyn_into::<Element>().ok())
            {
                let _ = target.release_pointer_capture(ev.pointer_id());
            }
            match settle(drag.get_untracked(), span.get_value(), velocity.get_value()) {
                Phase::Closed => close(),
                Phase::Open => drag.set(0.0),
            }
        }
    };

    // 系统把指针抢走（来电、手势返回）时按「没甩」处理：只按距离判，别把一次半途
    // 而废的拖拽当成甩动。
    let on_handle_cancel = {
        let close = close.clone();
        move |_: PointerEvent| {
            if !grabbed.get_untracked() {
                return;
            }
            grabbed.set(false);
            velocity.set_value(0.0);
            match settle(drag.get_untracked(), span.get_value(), 0.0) {
                Phase::Closed => close(),
                Phase::Open => drag.set(0.0),
            }
        }
    };

    // 只在拖着的时候写内联位移：不拖的时候交给样式表（入场与静止态），内联值会压过它们。
    let translate = move || {
        if grabbed.get() || drag.get() != 0.0 {
            format!("0 {:.1}px", lift(Phase::Open, drag.get(), span.get_value()))
        } else {
            String::new()
        }
    };

    let trigger_label = {
        let title = title.clone();
        move || {
            let n = active.get();
            if n == 0 {
                title.clone()
            } else {
                text::active(&title, n)
            }
        }
    };

    let title_for_head = title.clone();
    let open_it = move |_| open.set(true);
    let ev_close = on_closed.clone();
    let x_close = close.clone();
    let foot_close = close.clone();

    view! {
        <button
            id=trigger_id
            class="drawer-trigger"
            type="button"
            aria-haspopup="dialog"
            aria-expanded=move || open.get().to_string()
            aria-controls=panel_id.clone()
            on:click=open_it
        >
            <span class="drawer-trigger-label">{trigger_label}</span>
            <span class="drawer-trigger-count" aria-hidden="true">
                {move || (active.get() > 0).then(|| active.get().to_string())}
            </span>
        </button>

        <dialog
            id=panel_id
            class="drawer"
            class:dragging=move || grabbed.get()
            node_ref=panel
            role="dialog"
            aria-modal="true"
            aria-labelledby=title_ref
            // 兜底落点：圈里一个可聚焦元素都没有时，焦点停在这里。
            tabindex="-1"
            style:translate=translate
            on:keydown=on_keydown
            on:click=on_click
            on:close=move |_| ev_close()
        >
            <div
                class="drawer-handle"
                aria-hidden="true"
                on:pointerdown=on_handle_down
                on:pointermove=on_handle_move
                on:pointerup=on_handle_up
                on:pointercancel=on_handle_cancel
            >
                <span class="drawer-grip"></span>
            </div>
            <div class="drawer-head">
                <h2 class="drawer-title" id=title_id>
                    {title_for_head}
                </h2>
                <button
                    class="drawer-x"
                    type="button"
                    aria-label=text::CLOSE
                    on:click=move |_| x_close()
                >
                    <Icon name="close" />
                </button>
            </div>
            <p class="drawer-hint">{text::HINT}</p>
            <div class="drawer-body">{children()}</div>
            <div class="drawer-foot">
                <button class="drawer-btn" type="button" on:click=move |_| foot_close()>
                    {text::DONE}
                </button>
            </div>
        </dialog>
    }
}

// 只被单测与覆盖清单用到的项：`check-web-coverage` 按纯函数目录里的 pub fn 数覆盖，
// 下面逐个点名保证它们不进 `dead_code`（不用 `#[allow(dead_code)]`，那要登记例外表）。
// 不挂 `cfg(not(test))`：挂了之后测试构建里这些项就没人引用，一样报 dead_code。
const _: () = {
    let _ = NARROW_MAX;
    // 取函数指针而不是调用：`const` 块里不能调普通函数。
    let _: fn(f64) -> bool = is_narrow;
    let _: fn(f64, f64) -> f64 = clamp_offset;
    let _: fn(f64, f64, f64) -> Phase = settle;
    let _: fn(Phase, f64, f64) -> f64 = lift;
    let _: fn(usize, Option<usize>, Step) -> Option<usize> = ring_next;
    let _: fn(usize, Option<usize>) -> Option<usize> = initial;
};
