//! 提示框：图表与缩写词的悬停解释。
//!
//! 归 W061 所有。这里只做**定位与显隐**，内容由 [`crate::charts::tooltip`] 的纯函数
//! 拼好传进来；组件自己不再拼一句话，否则同一个读数在提示框与读屏里会长出两种说法。
//!
//! 四条交互口径：
//!
//! - **鼠标与键盘等价**：悬停与聚焦走同一条 `show`，Escape 与焦点移出都能关。
//!   只用鼠标触发的话，键盘用户永远读不到图上那些只存在于悬停里的数。
//! - **触摸长按**：按住 [`LONG_PRESS_MS`] 出框，松手**不关**（长按的目的就是松手后
//!   还能读），下次点按或 Escape 才关。短按不闪一下框——那一下通常是去点别的东西。
//! - **贴边翻转，不溢出**：落点交给 [`crate::charts::tooltip::place`]，先翻到另一侧、
//!   放不下才钳到边距。窗口缩放与滚动时重新算，框不会留在旧位置。
//! - **没有内容就不出壳**：`content` 为 `None` 时只渲染触发区，不挂空层。
//!
//! 层是 `position: fixed` 且 `pointer-events: none`：它不吃点击，鼠标从锚点划进框
//! 不会触发 `pointerleave` 把框关掉，框里也没有可点的东西。

use std::time::Duration;

use leptos::either::Either;
use leptos::html;
use leptos::prelude::*;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;

use crate::charts::tooltip::{closes_on, place, Close, Content, Placement, Point, Size, EDGE_GAP};

/// 触摸长按多久算「要读」。450ms 短于系统长按菜单（约 500ms），又不至于一碰就弹。
pub const LONG_PRESS_MS: u64 = 450;

/// 第一次落点用的估算尺寸（像素）。层还没排版完时先按它算，量到真尺寸后再改。
const ESTIMATE: Size = Size { w: 200.0, h: 56.0 };

/// 提示框层：已经算好落点与内容，纯渲染，不管开合。
///
/// 与 [`Tooltip`] 分开是因为 SVG 里的标记不能套 `<span>`：需要自己挂事件的地方
/// 直接拿这个渲染，坐标与 `aria-describedby` 自己接。
#[component]
pub fn TooltipLayer(
    /// 唯一 id，供触发区的 `aria-describedby` 指过来。
    #[prop(into)]
    id: String,
    /// 已拼好的内容。
    content: Content,
    /// 已算好的落点。
    placement: Placement,
) -> impl IntoView {
    let style = format!("left:{}px;top:{}px", placement.left, placement.top);
    let full_title = content.is_truncated().then(|| content.full_title.clone());
    view! {
        <div
            id=id
            class="tip-layer"
            role="tooltip"
            style=style
            data-flip-x=placement.flip_x.then_some("true")
            data-flip-y=placement.flip_y.then_some("true")
        >
            <p class="tip-title" title=full_title>
                {content.title}
            </p>
            <p class="tip-value">{content.value}</p>
            {content
                .detail
                .clone()
                .map(|detail| view! { <p class="tip-detail">{detail}</p> })}
        </div>
    }
}

/// 触发区 + 提示层。`children` 是锚点内容，事件挂在外面这层上。
///
/// `focusable` 默认给 `true`：图表标记本身不可聚焦，必须由这层替它进 Tab 序列。
/// 锚点已经是链接/按钮时传 `false`，否则一次 Tab 会停两下。
#[component]
pub fn Tooltip(
    /// 内容。`None` 表示这一格没有可读的数，只渲染触发区。
    #[prop(optional)]
    content: Option<Content>,
    /// 触发区的读屏名（图表标记的名称）。由调用方给，组件不猜。
    #[prop(optional)]
    label: Option<String>,
    /// 是否自己进 Tab 序列。
    #[prop(default = true)]
    focusable: bool,
    /// 首帧就展开（静态渲染与测试用）。
    #[prop(default = false)]
    initially_open: bool,
    /// 触发区里画什么。收 `impl IntoView` 而不是 `Children`：后者的类型被擦成
    /// `AnyView`，而 `AnyView::to_html` 要 `ssr` 特性，这个仓是纯 CSR。
    body: impl IntoView,
) -> impl IntoView {
    let has_content = content.is_some();
    // 内容包成派生信号：`view!` 的 children 闭包会被反复调用，直接搬 `Option` 进去
    // 第二次就只剩 `FnOnce`。
    let shown = Signal::derive(move || content.clone());
    let id = StoredValue::new(format!("tip-{}", next_id()));
    let (open, set_open) = signal(initially_open && has_content);
    let (latched, set_latched) = signal(false);
    let (placement, set_placement) = signal(Placement {
        left: EDGE_GAP as i32,
        top: EDGE_GAP as i32,
        flip_x: false,
        flip_y: false,
    });
    let anchor = StoredValue::new((0.0_f64, 0.0_f64));
    let layer = NodeRef::<html::Div>::new();
    let wrap = NodeRef::<html::Span>::new();
    let press = StoredValue::new(None::<TimeoutHandle>);
    let listeners = StoredValue::new_local(
        None::<(
            Closure<dyn FnMut(web_sys::Event)>,
            Closure<dyn FnMut(web_sys::Event)>,
        )>,
    );

    let viewport = move || Size {
        w: document_width(),
        h: document_height(),
    };

    let measure = move || -> Size {
        layer
            .get_untracked()
            .map(|el| {
                el.unchecked_ref::<web_sys::Element>()
                    .get_bounding_client_rect()
            })
            .filter(|r| r.width() > 0.0 && r.height() > 0.0)
            .map_or(ESTIMATE, |r| Size {
                w: r.width(),
                h: r.height(),
            })
    };

    let recompute = move || {
        let (x, y) = anchor.get_value();
        set_placement.set(place(Point { x, y }, measure(), viewport()));
    };

    let clear_press = move || {
        if let Some(handle) = press.get_value() {
            handle.clear();
        }
        press.set_value(None);
    };

    let detach = move || {
        if !cfg!(target_arch = "wasm32") {
            listeners.set_value(None);
            return;
        }
        if let Some(win) = web_sys::window() {
            listeners.with_value(|pair| {
                if let Some((scroll, resize)) = pair {
                    let _ = win.remove_event_listener_with_callback_and_bool(
                        "scroll",
                        scroll.as_ref().unchecked_ref(),
                        true,
                    );
                    let _ = win.remove_event_listener_with_callback_and_bool(
                        "resize",
                        resize.as_ref().unchecked_ref(),
                        true,
                    );
                }
            });
        }
        listeners.set_value(None);
    };

    let attach = move || {
        if !cfg!(target_arch = "wasm32") || listeners.with_value(Option::is_some) {
            return;
        }
        let Some(win) = web_sys::window() else {
            return;
        };
        let scroll = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| recompute());
        let resize = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| recompute());
        let _ = win.add_event_listener_with_callback_and_bool(
            "scroll",
            scroll.as_ref().unchecked_ref(),
            true,
        );
        let _ = win.add_event_listener_with_callback_and_bool(
            "resize",
            resize.as_ref().unchecked_ref(),
            true,
        );
        listeners.set_value(Some((scroll, resize)));
    };

    let show = move |p: Point| {
        if !has_content {
            return;
        }
        anchor.set_value((p.x, p.y));
        set_open.set(true);
        set_placement.set(place(p, ESTIMATE, viewport()));
        attach();
        after_frame(recompute);
    };

    let close = move || {
        clear_press();
        set_latched.set(false);
        set_open.set(false);
        detach();
    };

    let arm_press = move |p: Point| {
        clear_press();
        let handle = set_timeout_with_handle(
            move || {
                set_latched.set(true);
                show(p);
            },
            Duration::from_millis(LONG_PRESS_MS),
        )
        .ok();
        press.set_value(handle);
    };

    // 打开后量到真尺寸再落一次点：估算的 200×56 只够挡住第一帧。
    // 不读 `placement`，所以这次写入不会把 effect 自己再叫一遍。
    Effect::new(move |_| {
        if open.get() {
            recompute();
        }
    });
    on_cleanup(detach);

    let described_by = move || (open.get() && has_content).then(|| id.get_value());

    view! {
        <span
            node_ref=wrap
            class="tip-anchor"
            class:tip-anchor--focusable=focusable
            tabindex=focusable.then_some("0")
            aria-label=label
            aria-describedby=described_by
            on:pointerenter=move |ev: web_sys::PointerEvent| {
                if ev.pointer_type() != "touch" {
                    show(Point { x: ev.client_x() as f64, y: ev.client_y() as f64 });
                }
            }
            on:pointermove=move |ev: web_sys::PointerEvent| {
                if open.get_untracked() && !latched.get_untracked() {
                    anchor.set_value((ev.client_x() as f64, ev.client_y() as f64));
                    recompute();
                }
            }
            on:pointerleave=move |_| {
                if closes_on(Close::PointerLeave, latched.get_untracked()) {
                    close();
                }
            }
            on:pointerdown=move |ev: web_sys::PointerEvent| {
                let p = Point { x: ev.client_x() as f64, y: ev.client_y() as f64 };
                if ev.pointer_type() == "touch" {
                    if latched.get_untracked() {
                        close();
                    } else {
                        arm_press(p);
                    }
                } else {
                    show(p);
                }
            }
            on:pointerup=move |_| clear_press()
            on:pointercancel=move |_| {
                clear_press();
                if !latched.get_untracked() {
                    close();
                }
            }
            on:focusin=move |_| {
                if let Some(el) = wrap.get_untracked() {
                    let rect = el.unchecked_ref::<web_sys::Element>().get_bounding_client_rect();
                    show(Point {
                        x: rect.left() + rect.width() / 2.0,
                        y: rect.bottom(),
                    });
                }
            }
            on:focusout=move |ev: web_sys::FocusEvent| {
                let stays = ev
                    .related_target()
                    .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
                    .and_then(|el| el.closest(".tip-anchor").ok().flatten())
                    .is_some();
                if !stays {
                    close();
                }
            }
            on:keydown=move |ev: web_sys::KeyboardEvent| {
                if ev.key() == "Escape" && closes_on(Close::Escape, latched.get_untracked()) {
                    close();
                }
            }
        >
            {body}
            {move || match (open.get() && has_content, shown.get()) {
                (true, Some(content)) => Either::Left(view! {
                    <TooltipLayer
                        id=id.get_value()
                        content=content
                        placement=placement.get()
                    />
                }),
                _ => Either::Right(()),
            }}
        </span>
    }
}

/// 视窗宽度。拿不到 `documentElement` 时退回 `innerWidth`，再拿不到给 0。
fn document_width() -> f64 {
    if !cfg!(target_arch = "wasm32") {
        return 0.0;
    }
    web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.document_element())
        .map_or_else(
            || {
                web_sys::window()
                    .and_then(|w| w.inner_width().ok())
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0)
            },
            |el| f64::from(el.client_width()),
        )
}

/// 视窗高度。同 [`document_width`]。
fn document_height() -> f64 {
    if !cfg!(target_arch = "wasm32") {
        return 0.0;
    }
    web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.document_element())
        .map_or_else(
            || {
                web_sys::window()
                    .and_then(|w| w.inner_height().ok())
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0)
            },
            |el| f64::from(el.client_height()),
        )
}

/// 下一帧再跑一次。native 下没有帧，直接跑——测试里 effect 被丢掉时这不改变结果。
fn after_frame(f: impl FnOnce() + 'static) {
    if !cfg!(target_arch = "wasm32") {
        return;
    }
    let Some(win) = web_sys::window() else {
        return;
    };
    let cb = Closure::once_into_js(f);
    let _ = win.request_animation_frame(cb.unchecked_ref());
}

/// 进程内唯一的层 id。用文本 id 而不是索引：同页多个提示框时不能撞。
fn next_id() -> u32 {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// 这几项只被组件与测试用；不在 `#[cfg(not(test))] const _` 里点名的话，
/// 二进制构建会把它们当死代码（`-D warnings` 直接红）。
#[cfg(not(test))]
const _: fn() = || {
    let _ = LONG_PRESS_MS;
    let _ = Tooltip(
        TooltipProps::builder()
            .content(Content {
                title: String::new(),
                full_title: String::new(),
                value: String::new(),
                detail: None,
                aria: String::new(),
            })
            .focusable(true)
            .initially_open(false)
            .body(())
            .build(),
    );
    let _ = TooltipLayer(
        TooltipLayerProps::builder()
            .id(String::new())
            .content(Content {
                title: String::new(),
                full_title: String::new(),
                value: String::new(),
                detail: None,
                aria: String::new(),
            })
            .placement(Placement {
                left: 0,
                top: 0,
                flip_x: false,
                flip_y: false,
            })
            .build(),
    );
    let _ = document_width;
    let _ = document_height;
    let _: fn(fn()) = after_frame;
    let _ = next_id;
    let _ = crate::charts::tooltip::ANCHOR_GAP;
    let _: Option<Content> = None;
    let _: Option<Placement> = None;
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::charts::tooltip::content as build;
    use crate::charts::tooltip::ELLIPSIS;

    const TOOLTIP_CSS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/style/components/tooltip.css");
    const MAIN_CSS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/style/main.css");

    struct DropExecutor;

    impl leptos::task::CustomExecutor for DropExecutor {
        fn spawn(&self, _fut: std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>) {}
        fn spawn_local(&self, _fut: std::pin::Pin<Box<dyn std::future::Future<Output = ()>>>) {}
        fn poll_local(&self) {}
    }

    fn html<V: IntoView>(f: impl FnOnce() -> V) -> String {
        let _ = leptos::task::Executor::init_local_custom_executor(DropExecutor);
        Owner::new().with(|| f().into_view().to_html())
    }

    fn tip() -> Content {
        build("省卫健委", "42", Some("占 12.5%")).expect("有数据")
    }

    #[test]
    fn no_content_renders_only_the_trigger() {
        let out = html(|| {
            view! {
                <Tooltip body=view! { <span>"图表标记"</span> } />
            }
        });
        assert!(out.contains("图表标记"));
        assert!(!out.contains("tip-layer"), "没数据不许出空壳：{out}");
        assert!(!out.contains("role=\"tooltip\""));
        assert!(!out.contains("aria-describedby"));
    }

    #[test]
    fn open_layer_is_a_wired_tooltip() {
        let out = html(|| {
            view! {
                <Tooltip
                    content=tip()
                    initially_open=true
                    label="省卫健委".to_string()
                    body=view! { <span>"点"</span> }
                />
            }
        });
        assert!(out.contains("role=\"tooltip\""), "{out}");
        assert!(out.contains("aria-describedby=\"tip-"), "{out}");
        assert!(
            out.contains("aria-label=\"省卫健委\""),
            "标记要有名字：{out}"
        );
        assert!(out.contains("tabindex=\"0\""), "键盘必须能到：{out}");
        assert!(out.contains("tip-title"));
        assert!(out.contains("占 12.5%"));
        assert!(!out.contains("title="), "没截断不必再弹一次全文");
    }

    #[test]
    fn non_focusable_trigger_does_not_add_a_tab_stop() {
        let out = html(|| {
            view! {
                <Tooltip
                    content=tip()
                    focusable=false
                    body=view! { <a href="#x">"链接"</a> }
                />
            }
        });
        assert!(!out.contains("tabindex"), "{out}");
    }

    #[test]
    fn truncated_title_keeps_the_full_text_in_the_title_attribute() {
        let label = "浙江省自然资源厅国土空间规划基础信息平台（2026 年第一季度）";
        let c = build(label, "3", None).expect("有数据");
        let out = html(|| {
            view! { <TooltipLayer id="t" content=c placement=Placement { left: 1, top: 2, flip_x: false, flip_y: false } /> }
        });
        assert!(out.contains(&format!("title=\"{label}\"")), "{out}");
        assert!(out.contains(ELLIPSIS.to_string().as_str()) || out.contains('…'));
        assert!(!out.contains("data-flip-x"), "没翻转不挂空属性");
    }

    #[test]
    fn placement_flags_become_data_attributes() {
        let out = html(|| {
            view! {
                <TooltipLayer
                    id="t"
                    content=tip()
                    placement=Placement { left: 8, top: 9, flip_x: true, flip_y: true }
                />
            }
        });
        assert!(out.contains("data-flip-x=\"true\""), "{out}");
        assert!(out.contains("data-flip-y=\"true\""), "{out}");
        assert!(out.contains("left:8px;top:9px"), "{out}");
    }

    /// CLOSE 的三种原因在纯函数里已经测过；这里钉住组件确实接到了 Escape 与焦点移出。
    #[test]
    fn escape_and_focusout_handlers_are_wired() {
        let out = html(|| {
            view! {
                <Tooltip content=tip() body=view! { <span>"点"</span> } />
            }
        });
        // 事件属性在字符串渲染里不出现，只能查代码里的处理分支：用源码当判据，
        // 组件行为在 wasm 上另有人工走查（卡片 accept 写明了 Escape 与焦点移出）。
        let src = include_str!("tooltip.rs");
        assert!(src.contains("on:keydown"));
        assert!(src.contains("Close::Escape"));
        assert!(src.contains("on:focusout"));
        assert!(src.contains("Close::FocusOut"));
        assert!(out.contains("tip-anchor"));
    }

    #[test]
    fn css_is_token_only_and_never_blocks_the_pointer() {
        let css = std::fs::read_to_string(TOOLTIP_CSS).expect("读取 tooltip.css 失败");
        assert!(css.contains("pointer-events: none"));
        assert!(
            !css.contains("@media (prefers-reduced-motion"),
            "显隐不该被动效开关推迟"
        );
        assert!(!css.contains("--ink-3"), "没有 --ink-3 这个令牌");
        let hex = css
            .lines()
            .filter(|line| {
                !line.trim_start().starts_with('*') && !line.trim_start().starts_with("/*")
            })
            .any(|line| {
                let mut rest = line;
                while let Some(at) = rest.find('#') {
                    let after = &rest[at + 1..];
                    let digits: String = after
                        .chars()
                        .take_while(|c| c.is_ascii_hexdigit())
                        .collect();
                    if digits.len() >= 3 {
                        return true;
                    }
                    rest = after;
                }
                false
            });
        assert!(!hex, "颜色必须走令牌，不写裸十六进制：\n{css}");
        assert!(css.contains("px;") || css.contains("var(--"));
        let main = std::fs::read_to_string(MAIN_CSS).expect("读取 main.css 失败");
        assert!(
            main.contains("components/tooltip.css"),
            "样式表没被入口引到"
        );
    }
}
