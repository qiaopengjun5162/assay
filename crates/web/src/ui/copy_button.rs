//! 复制按钮：页面上每一处「复制这一段」共用的一套反馈。
//!
//! 归 W071 所有。哈希、命令、链接、文件名四处原本各写一套：一处改按钮文字、一处
//! 弹 chip、一处只在失败时印一句、一处干脆没回执。同一个动作在四个地方有四种样子，
//! 读者每次都得重新认一遍「刚才那一下到底成没成」。
//!
//! 收成一套之后，三种结果只有一种结构，差别只在语气：
//!
//! ```text
//!   idle ──点──▶ busy ──写进去了──▶ copied ──两秒──▶ idle
//!                 └──没写成────▶ failed ──两秒──▶ idle
//! ```
//!
//! 五条口径，写在这里是因为它们都是「点一次看不出错」的那种：
//!
//! 1. **状态机是纯函数**（[`step`]）。DOM 一进来，重复点击、迟到的回调、过期的
//!    定时器这三条只能靠手速撞，撞不到就以为没有。`busy` 这个阶段不渲染成「复制中」
//!    （写入通常几十毫秒，闪一下反而像抖），它存在的唯一目的是**吃掉重复点击**：
//!    不然连点两下会发两次写、落下两个定时器，后一个把前一个的勾号提前收走。
//! 2. **超时带代次**（[`Event::Elapsed`]）。点第二下会换一个代次，第一下的定时器
//!    到点时对不上代次就空转——否则「点 A、点 B、A 的定时器到点」会把 B 的勾号清掉。
//! 3. **失败必须给下一步，而且替读者做到一半**。剪贴板写不进去是常态（`file://`
//!    打开、用户拒绝、页面失焦），不是异常：按钮改说「手动选中」，同时把原文选中，
//!    读者按 ⌘C 就还是复制。只印「复制失败」的话，他得自己拖一串 64 位哈希。
//! 4. **成功与失败都进 Toast**（W065）。按钮上的字会自己回落，两秒后就没了；读者
//!    可能正低头看别处，所以真正那句「已复制 / 复制没成功 + 原因」由 Toast 停五秒。
//! 5. **`aria-label` 说清复制的是什么，且不随状态变**。按钮文字从「复制哈希」变成
//!    「已复制」时，读屏念到的名字若也跟着变，同一个按钮在两次播报里就成了两个东西。
//!
//! 业务层不摸 `web_sys`：写剪贴板走 `platform::clipboard`，选中走 `platform::selection`
//! （分层见 `crates/gates/src/layers.rs`，`just check-web-layers` 跑的就是它）。

use leptos::html::Span;
use leptos::prelude::*;
use wasm_bindgen::JsCast;

use crate::platform::{clipboard, dom, selection};
use crate::ui::copy::copy_button as text;
use crate::ui::icon::Icon;
use crate::ui::toast::{self, Tone};

/// 勾号 / 提示在按钮上停留多久。
///
/// 两秒：够一次抬眼的确认，又不至于在读者已经去做下一件事时还挂着「已复制」——
/// 挂着的时候再点，看见的是上一轮的结果，分不清有没有连上。
/// 真正要读的句子在 Toast 上，五秒。
pub const REVERT_MS: u32 = 2_000;

/// 一次复制反馈的阶段。
///
/// 顺序是 `Idle → Busy → Copied | Failed → Idle`，没有第四种结局：
/// 「正在复制」不单列，`Busy` 的可见文字与 `Idle` 相同。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Phase {
    /// 没点过，或者上一轮已经回落。
    #[default]
    Idle,
    /// 已经点下、结果还没回来。只用于挡重复点击。
    Busy,
    /// 写进去了。
    Copied,
    /// 没写成。文本已被选中。
    Failed,
}

impl Phase {
    /// `data-phase` 的取值，也是样式与测试认的那一个词。
    pub const fn key(self) -> &'static str {
        match self {
            Phase::Idle => "idle",
            Phase::Busy => "busy",
            Phase::Copied => "copied",
            Phase::Failed => "failed",
        }
    }
}

/// 一次反馈：阶段 + 代次。
///
/// 代次只在「接受一次新的点击」时前进。它不参与渲染，作用只有一个：让上一轮的
/// 定时器到点时能认出自己已经过期。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Feedback {
    phase: Phase,
    gen: u64,
}

impl Feedback {
    /// 当前阶段。
    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// 当前代次。定时器记下它，到点时原样传回。
    pub fn gen(&self) -> u64 {
        self.gen
    }
}

/// 推状态机的事件。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// 点了一下（含连点）。
    Click,
    /// 写入回来了：`true` 写成、`false` 没写成。
    Settled(bool),
    /// 一个定时器到点，带着它开跑时的代次。
    Elapsed(u64),
}

/// 状态机的唯一步进函数。
///
/// 纯函数：同样输入必须给同样输出，所以它能在 native 上把连点、迟到回调、过期
/// 定时器全测一遍，不用起浏览器。
pub fn step(fb: Feedback, ev: Event) -> Feedback {
    match (fb.phase, ev) {
        // 写入途中再点：不排队第二次写，原样返回（调用方据此判断「这次点击不生效」）。
        (Phase::Busy, Event::Click) => fb,
        // 其余任何阶段点一下都开新一轮，代次前进。
        (_, Event::Click) => Feedback {
            phase: Phase::Busy,
            gen: fb.gen + 1,
        },
        // 结果只认写入中的那一次，迟到的一律丢掉。
        (Phase::Busy, Event::Settled(true)) => Feedback {
            phase: Phase::Copied,
            gen: fb.gen,
        },
        (Phase::Busy, Event::Settled(false)) => Feedback {
            phase: Phase::Failed,
            gen: fb.gen,
        },
        (_, Event::Settled(_)) => fb,
        // 定时器到点：只有代次对得上才回落。
        (Phase::Copied | Phase::Failed, Event::Elapsed(gen)) if gen == fb.gen => Feedback {
            phase: Phase::Idle,
            gen: fb.gen,
        },
        (_, Event::Elapsed(_)) => fb,
    }
}

/// 这一阶段要排多久的定时器。`None` = 不用排。
pub fn revert_after(phase: Phase) -> Option<u32> {
    match phase {
        Phase::Copied | Phase::Failed => Some(REVERT_MS),
        Phase::Idle | Phase::Busy => None,
    }
}

/// 按钮上的可见文字。
///
/// `Busy` 与 `Idle` 同一句：写入没有慢到值得说「复制中」，说了反而让一次
/// 几十毫秒的事看起来在卡。
pub fn label_for(phase: Phase, idle: &str) -> String {
    match phase {
        Phase::Idle | Phase::Busy => idle.to_string(),
        Phase::Copied => text::COPIED.to_string(),
        Phase::Failed => text::MANUAL.to_string(),
    }
}

/// 复制按钮。
///
/// 三个必填字：复制什么（`text`）、读屏叫它什么（`label`）、闲时写什么（`idle`）。
/// 摆放与字号由调用方的 `class` 决定——组件只管这三种状态的形状。
///
/// `target` 给的是**显示着原文的那个元素**的 id：失败时就地选中它。不给的话组件
/// 自己渲染一份原文（可视的小字块）并选中自己那份，调用方不必为了能选中而多包一层。
#[component]
pub fn CopyButton(
    /// 要复制的原文。
    #[prop(into)]
    text: String,
    /// 无障碍名称：说清复制的是什么（「复制 SHA-256 到剪贴板」）。
    #[prop(into)]
    label: String,
    /// 闲时的可见文字。空串用「复制」。
    #[prop(optional, into)]
    idle: String,
    /// 承载原文的元素 id。空串 = 组件自己渲染。
    #[prop(optional, into)]
    target: String,
    /// 调用方的类名。
    #[prop(optional, into)]
    class: String,
) -> impl IntoView {
    let idle = if idle.is_empty() {
        text::IDLE.to_string()
    } else {
        idle
    };
    let (fb, set_fb) = signal(Feedback::default());
    // 失败要说原因，而原因不进状态机（它不影响迁移）。
    let reason = RwSignal::new(String::new());
    let timer: StoredValue<Option<TimeoutHandle>> = StoredValue::new(None);
    let own = NodeRef::<Span>::new();
    let plain = target.trim().is_empty();

    on_cleanup(move || {
        if let Some(handle) = timer.get_value() {
            handle.clear();
        }
        timer.set_value(None);
    });

    // 排一次回落。旧定时器一律先清：两次点击之间只该有一个在跑。
    let arm = move |gen: u64| {
        if let Some(handle) = timer.get_value() {
            handle.clear();
        }
        timer.set_value(None);
        if cfg!(not(target_arch = "wasm32")) {
            // native 下没有事件循环：状态停在终态，单测断言的就是那一刻。
            return;
        }
        let handle = set_timeout_with_handle(
            move || {
                set_fb.update(|f| *f = step(*f, Event::Elapsed(gen)));
            },
            std::time::Duration::from_millis(u64::from(REVERT_MS)),
        )
        .ok();
        timer.set_value(handle);
    };

    let body = text.clone();
    let tgt = target.clone();
    let go = move |_| {
        let now = fb.get_untracked();
        let next = step(now, Event::Click);
        if next == now {
            // 写入途中：这一次点击不生效，也不重排定时器。
            return;
        }
        set_fb.set(next);
        let gen = next.gen();
        let body = body.clone();
        let tgt = tgt.clone();
        let own = own;
        leptos::task::spawn_local(async move {
            let written = clipboard::write_text(&body).await;
            set_fb.update(|f| *f = step(*f, Event::Settled(written.is_ok())));
            match written {
                Ok(()) => toast::notify(Tone::Ok, text::COPIED_TOAST),
                Err(e) => {
                    reason.set(text::failed(e));
                    // 先选中再报：读者读完回执就要按键，选中得已经在。
                    if !select(&tgt, &own) {
                        // 选中没成（节点不在文档里）也不误报：把下一步换成「再点一次」。
                        reason.set(format!("{}：{e}。", text::FAIL_LEAD));
                    }
                    toast::notify(Tone::Fail, reason.get_untracked());
                }
            }
            arm(gen);
        });
    };

    view! {
        <span class="cb">
            <button
                type="button"
                class=format!("cb-btn {class}")
                aria-label=label
                data-phase=move || fb.get().phase().key()
                disabled=move || fb.get().phase() == Phase::Busy
                on:click=go
            >
                // 图标是第二重编码：色觉异常、灰度打印下勾与叹号还在。
                <span class="cb-glyph" aria-hidden="true">
                    {move || match fb.get().phase() {
                        Phase::Copied => Some(view! { <Icon name="check" /> }),
                        Phase::Failed => Some(view! { <Icon name="alert" /> }),
                        _ => None,
                    }}
                </span>
                {move || label_for(fb.get().phase(), &idle)}
            </button>
            // 调用方没给目标节点：自己渲染一份原文，好让失败时也有东西可选。
            {plain.then(|| view! { <span class="cb-text" node_ref=own>{text.clone()}</span> })}
            {move || {
                (fb.get().phase() == Phase::Failed)
                    .then(|| view! { <span class="cb-note">{reason.get()}</span> })
            }}
        </span>
    }
}

/// 选中要复制的原文。给了 `target` 就按 id 找，没给就选组件自己那份。
fn select(target: &str, own: &NodeRef<Span>) -> bool {
    if !target.trim().is_empty() {
        return selection::select_by_id(target);
    }
    own.get()
        .and_then(|el| el.dyn_ref::<dom::Element>().cloned())
        .is_some_and(|el| selection::select_element(&el))
}

// 组件由 `views/detail_evidence.rs` 调用；纯函数与常量有一部分只有单测在用。
// 编译期引用一遍，免得 clippy 判死代码，又不加 `allow(dead_code)`。
#[cfg(not(test))]
const _: () = {
    let _ = REVERT_MS;
    let _ = Phase::key;
    let _ = Feedback::gen;
    let _ = revert_after;
    let _ = label_for;
};

#[cfg(test)]
mod tests {
    use super::*;

    fn b() -> Feedback {
        Feedback::default()
    }

    /// 一轮完整的成功：空闲 → 写入中 → 已复制 → 回落。
    #[test]
    fn a_successful_copy_falls_back_on_its_own() {
        let busy = step(b(), Event::Click);
        assert_eq!(busy.phase(), Phase::Busy);
        let done = step(busy, Event::Settled(true));
        assert_eq!(done.phase(), Phase::Copied);
        assert_eq!(
            step(done, Event::Elapsed(done.gen())).phase(),
            Phase::Idle,
            "自己那一轮的定时器到点必须回落"
        );
    }

    /// 失败同样会回落：失败不是终态，读者已经看到了那句话与选区。
    #[test]
    fn a_failed_copy_also_falls_back() {
        let failed = step(step(b(), Event::Click), Event::Settled(false));
        assert_eq!(failed.phase(), Phase::Failed);
        assert_eq!(
            step(failed, Event::Elapsed(failed.gen())).phase(),
            Phase::Idle
        );
    }

    /// 连点：写入途中的第二下不换阶段、不换代次——否则会发第二次写。
    #[test]
    fn a_second_click_while_busy_is_absorbed() {
        let busy = step(b(), Event::Click);
        let again = step(busy, Event::Click);
        assert_eq!(again, busy, "途中的点击必须原样返回");
        assert_eq!(again.gen(), busy.gen(), "代次不动，才不会有第二个定时器");
    }

    /// 已经出结果之后再点：开新一轮，代次前进。
    #[test]
    fn clicking_again_after_a_result_starts_a_new_round() {
        let done = step(step(b(), Event::Click), Event::Settled(true));
        let next = step(done, Event::Click);
        assert_eq!(next.phase(), Phase::Busy);
        assert_eq!(next.gen(), done.gen() + 1);
    }

    /// 过期定时器不许动当前状态：点第二下之后，第一下的定时器到点是空转。
    #[test]
    fn a_stale_timeout_does_not_clear_the_newer_state() {
        let first = step(b(), Event::Click);
        let done = step(first, Event::Settled(true));
        let second = step(done, Event::Click);
        let newer = step(second, Event::Settled(true));
        assert_eq!(
            step(newer, Event::Elapsed(done.gen())).phase(),
            Phase::Copied
        );
        assert_eq!(
            step(newer, Event::Elapsed(newer.gen())).phase(),
            Phase::Idle
        );
    }

    /// 空转之后迟到的写入结果不影响任何阶段。
    #[test]
    fn a_late_result_while_idle_is_ignored() {
        let idle = b();
        assert_eq!(step(idle, Event::Settled(true)), idle);
        assert_eq!(step(idle, Event::Elapsed(0)), idle);
    }

    /// 只有终态排定时器：空闲与写入中都不排。
    #[test]
    fn only_terminal_phases_get_a_timeout() {
        assert_eq!(revert_after(Phase::Idle), None);
        assert_eq!(revert_after(Phase::Busy), None);
        assert_eq!(revert_after(Phase::Copied), Some(REVERT_MS));
        assert_eq!(revert_after(Phase::Failed), Some(REVERT_MS));
        const { assert!(REVERT_MS > 0) };
        const { assert!(REVERT_MS <= 2_000, "再长就该怀疑「这是不是不会走了」") };
    }

    /// 三种状态的文案来自常量且互不重复。
    #[test]
    fn the_three_labels_come_from_constants_and_never_repeat() {
        assert_eq!(label_for(Phase::Idle, text::IDLE), text::IDLE);
        assert_eq!(label_for(Phase::Busy, text::IDLE), text::IDLE);
        assert_eq!(label_for(Phase::Copied, text::IDLE), text::COPIED);
        assert_eq!(label_for(Phase::Failed, text::IDLE), text::MANUAL);
        assert_ne!(text::IDLE, text::COPIED);
        assert_ne!(text::IDLE, text::MANUAL);
        assert_ne!(text::COPIED, text::MANUAL);
        // 调用方给的闲时文字要能覆盖默认那句（「复制」在哈希下面太泛）。
        assert_eq!(label_for(Phase::Idle, "复制哈希"), "复制哈希");
    }

    /// 失败的两句不塌成一句：原因与下一步都在，且「手动选中」是可照做的动作。
    #[test]
    fn a_failure_says_why_and_what_to_do_now() {
        let msg = text::failed(crate::platform::clipboard::CopyError::Unavailable);
        assert!(msg.starts_with(text::FAIL_LEAD));
        assert!(msg.contains("剪贴板"), "原因要原样带上：{msg}");
        assert!(msg.contains(text::MANUAL) || msg.contains("选中"), "{msg}");
        assert!(msg.contains("⌘C"), "{msg}");
        // 「这次被拒」与「没有剪贴板」的下一步不同，两句不许一样。
        assert_ne!(
            text::failed(crate::platform::clipboard::CopyError::Unavailable),
            text::failed(crate::platform::clipboard::CopyError::Refused)
        );
        // 回执不出现禁用词。
        for banned in ["榜单", "排名", "打分", "评分"] {
            assert!(!msg.contains(banned), "{banned} 出现在：{msg}");
        }
    }

    struct DropExecutor;

    impl leptos::task::CustomExecutor for DropExecutor {
        fn spawn(&self, _f: std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>) {}
        fn spawn_local(&self, _f: std::pin::Pin<Box<dyn std::future::Future<Output = ()>>>) {}
        fn poll_local(&self) {}
    }

    fn html(target: &str, class: &str) -> String {
        let _ = leptos::task::Executor::init_local_custom_executor(DropExecutor);
        let target = target.to_string();
        let class = class.to_string();
        Owner::new().with(move || {
            view! {
                <CopyButton
                    text="abc123".to_string()
                    label="复制 SHA-256 到剪贴板".to_string()
                    idle="复制哈希".to_string()
                    target=target
                    class=class
                />
            }
            .into_view()
            .to_html()
        })
    }

    /// 按钮得是真按钮，名字说清复制的是什么，选择器钩子来自调用方。
    #[test]
    fn the_button_names_what_it_copies() {
        let out = html("tl-fact-3", "tl-copy");
        assert!(out.contains(r#"type="button""#), "{out}");
        assert!(
            out.contains(r#"aria-label="复制 SHA-256 到剪贴板""#),
            "aria-label 必须说清复制的是什么：{out}"
        );
        assert!(out.contains(r#"class="cb-btn tl-copy""#), "{out}");
        assert!(out.contains("复制哈希"), "闲时文字要能覆盖：{out}");
        assert!(out.contains(r#"data-phase="idle""#), "{out}");
        // 给了目标节点就不再复制一份原文到 DOM 里。
        assert!(!out.contains("cb-text"), "{out}");
    }

    /// 没给目标节点：组件自己渲染原文，失败时才有东西可选。
    #[test]
    fn without_a_target_the_component_carries_the_text_itself() {
        let out = html("", "tl-copy");
        assert!(out.contains(r#"class="cb-text""#), "{out}");
        assert!(out.contains("abc123"), "{out}");
    }

    const CSS: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/style/components/copy-button.css"
    );
    const MAIN_CSS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/style/main.css");

    /// 样式只许用令牌；两种终态都得有自己的形状，不能只靠颜色。
    #[test]
    fn the_stylesheet_is_imported_and_uses_tokens() {
        let main = std::fs::read_to_string(MAIN_CSS).expect("读取 main.css 失败");
        assert!(
            main.contains("./components/copy-button.css"),
            "copy-button.css 没接进 main.css，样式写了也没人用"
        );
        let css = std::fs::read_to_string(CSS).expect("读取 copy-button.css 失败");
        assert!(!css.contains(": #"), "颜色不许写十六进制");
        assert!(!css.contains("rgb("), "颜色不许写 rgb()");
        assert!(!css.contains("--ink-3"), "没有 --ink-3 这个令牌");
        assert!(css.contains(r#"[data-phase="copied"]"#), "成功态没样式");
        assert!(css.contains(r#"[data-phase="failed"]"#), "失败态没样式");
        assert!(css.contains("var(--ok)"), "成功用 --ok");
        assert!(css.contains("var(--warn)"), "失败用 --warn");
        // 被选中的原文要看得见。
        assert!(css.contains("::selection") || css.contains("user-select"));
    }
}
