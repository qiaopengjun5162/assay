//! Toast：操作结果的短暂回执。
//!
//! 归 W065 所有。以前复制成功、导出完成、恢复展板各写一行静态文字，位置与时长
//! 都不一样——同一个「做完了」在三个地方有三种样子。这里收成一套。
//!
//! 分工是刻意的：**判定全在纯函数里**（入队、出队、时长夹取），native 上直接可测；
//! 组件只做接线（挂定时器、清定时器、把点击转成出队）。DOM 一进来，边界条件就
//! 只能靠手点，而这里的三条边界恰好都是「点一次看不出错」的那种：
//!
//! 1. **队列有上限**：屏幕上最多三条，多出来的排队；排队也有上限，满了丢最旧的。
//!    没有上限时，一个循环里连点二十下会攒出一面墙，而且每一条都在同一秒争抢视线。
//!    「丢最旧的」而不是「丢弃新的」：刚点的那一下才是用户正看着的。
//! 2. **不抢焦点**。回执是通知，不是下一步：把焦点从刚点过的按钮上拽走，
//!    键盘用户就得重新找位置。落在 `role="status"` + `aria-live="polite"` 上，
//!    读屏会等当前句子念完再报，宿主也从不调用 `.focus()`。
//! 3. **时长可配但夹到安全区**。2 秒读完一句话不够，20 秒又像没走；越界值夹到
//!    [`MIN_MS`]–[`MAX_MS`]，调用方写 `0` 或 `999_999` 都不会出事。悬停/聚焦时
//!    暂停倒计时，正在读的那条不会在鼠标底下消失。
//!
//! 成功/失败只差语气，不差结构：同一张卡，描边色、图标与读屏前缀（「完成」/「失败」）
//! 三处一起变。只靠颜色的话，色觉异常与灰度打印下两种回执就是一样的。

#![allow(dead_code)]

use crate::ui::copy::toast as text;
use std::collections::VecDeque;
use std::time::Duration;

use leptos::prelude::*;

use crate::ui::icon::Icon;

/// 屏幕上同时最多几条。三条以上就开始互相盖，而且读者的眼睛会在它们之间跳。
pub const MAX_VISIBLE: usize = 3;

/// 排队上限。到顶之后丢最旧的一条——排队排十秒的回执已经没有意义了。
pub const MAX_PENDING: usize = 5;

/// 默认停留时长：够读完一句「已复制到剪贴板」，又不至于挡住下面的内容。
pub const DEFAULT_MS: u32 = 5_000;

/// 安全区下界：短于 3 秒，话还没读到期就没了。
pub const MIN_MS: u32 = 3_000;

/// 安全区上界：10 秒之后人已经开始怀疑它是不是不会走了。
pub const MAX_MS: u32 = 10_000;

/// 回执的语气。只有两种：做成了、没做成。
///
/// 不做「警告」「提示」之分：这一层的回执全部来自一次具体操作，三种语气会让人
/// 去分辨「黄色到底算成功还是算失败」。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// 做成了。
    Ok,
    /// 没做成。失败也要说清是什么没成，不能只报红。
    Fail,
}

impl Tone {
    /// `data-tone` 的取值，也是 `key=` 与测试里认的那一个字符串。
    pub const fn key(self) -> &'static str {
        match self {
            Tone::Ok => "ok",
            Tone::Fail => "fail",
        }
    }

    /// 卡片上的类名后缀。CSS 只认这两个词。
    pub const fn class(self) -> &'static str {
        match self {
            Tone::Ok => "toast ok",
            Tone::Fail => "toast fail",
        }
    }

    /// 图标名。颜色之外的第二重编码。
    pub const fn icon(self) -> &'static str {
        match self {
            Tone::Ok => "check",
            Tone::Fail => "alert",
        }
    }

    /// 读屏前缀。卡片整体是 `role="status"`，播报时先念「完成」/「失败」，
    /// 当事人不会只听到一句「已复制」却不知道是成是败。
    pub const fn label(self) -> &'static str {
        match self {
            Tone::Ok => text::OK,
            Tone::Fail => text::FAIL,
        }
    }
}

/// 一条回执。`id` 只增不减，用作渲染的 `key` 与出队凭据——
/// 用文本当键时，两句一样的「已复制」会被认成同一条。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toast {
    /// 唯一标识。
    pub id: u64,
    /// 语气。
    pub tone: Tone,
    /// 说了什么。
    pub message: String,
    /// 停留多久（已夹到安全区）。
    pub ms: u32,
}

/// 把调用方给的时长夹到 [`MIN_MS`]–[`MAX_MS`]。
///
/// 越界不报错而是夹取：回执是顺带的效果，为它让一次主流程失败不划算。
pub fn clamp_ms(ms: u32) -> u32 {
    ms.clamp(MIN_MS, MAX_MS)
}

/// 这一轮该不该排倒计时，排多久。
///
/// `None` 表示悬停/聚焦中——不是「0 毫秒后」，而是干脆不排：悬停期间重新排一个
/// 3 秒的定时器，鼠标一停就消失，等于悬停把回执提前了。
pub fn next_timeout(ms: u32, hovered: bool) -> Option<u32> {
    if hovered {
        None
    } else {
        Some(clamp_ms(ms))
    }
}

/// 可见队列 + 待排队列。
///
/// 两条队列而不是一条：可见的那几条各自在倒计时，排队的那几条**不**倒计时
/// （还没上场就开始计时，等轮到它时可能只剩半秒）。
#[derive(Debug, Default, Clone)]
pub struct ToastQueue {
    next_id: u64,
    visible: Vec<Toast>,
    pending: VecDeque<Toast>,
}

impl ToastQueue {
    /// 入队，返回这条的 id。
    ///
    /// 可见位没满就直接上屏；满了进排队；排队也满了丢**最旧的待排**那条——
    /// 可见的已经在被读了，不该被动；而队首那条是等得最久、最可能已经过期的。
    pub fn push(&mut self, tone: Tone, message: impl Into<String>, ms: u32) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        let toast = Toast {
            id,
            tone,
            message: message.into(),
            ms: clamp_ms(ms),
        };
        if self.visible.len() < MAX_VISIBLE {
            self.visible.push(toast);
        } else {
            if self.pending.len() >= MAX_PENDING {
                self.pending.pop_front();
            }
            self.pending.push_back(toast);
        }
        id
    }

    /// 当前可见的回执，按上屏顺序。
    pub fn visible(&self) -> &[Toast] {
        &self.visible
    }

    /// 排队中的条数（测试与调试用）。
    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }

    /// 出队。返回这条是否真的在可见列表里，没找到就是 `false`（重复点关闭、
    /// 定时器与手点同时到，都会走到这里）。
    ///
    /// 让出一个可见位之后立刻补队首：排队没有「等下一轮」的机会，不补就永远不补。
    pub fn dismiss(&mut self, id: u64) -> bool {
        let Some(pos) = self.visible.iter().position(|t| t.id == id) else {
            return false;
        };
        self.visible.remove(pos);
        while self.visible.len() < MAX_VISIBLE {
            let Some(next) = self.pending.pop_front() else {
                break;
            };
            self.visible.push(next);
        }
        true
    }

    /// 清空两端。
    pub fn clear(&mut self) {
        self.visible.clear();
        self.pending.clear();
    }
}

thread_local! {
    /// 全站只有这一份队列：回执是跨页面的（复制在榜单、导出在详情），
    /// 每个视图各持一份的话，谁都能弹但谁都不清。
    static QUEUE: RwSignal<ToastQueue> = RwSignal::new(ToastQueue::default());
}

/// 取队列。组件与调用方共享同一个信号，别各建一份。
pub fn queue() -> RwSignal<ToastQueue> {
    QUEUE.with(|q| *q)
}

/// 入队一条回执，时长用默认值。接线任务调这个就够。
pub fn notify(tone: Tone, message: impl Into<String>) {
    notify_with(tone, message, DEFAULT_MS);
}

/// 入队一条回执，自定时长（越界会被 [`clamp_ms`] 夹住）。
pub fn notify_with(tone: Tone, message: impl Into<String>, ms: u32) {
    queue().update(|q| {
        q.push(tone, message, ms);
    });
}

/// 挂载点。由外壳放一次，页面切来切去时它不动——跟着视图走的话，
/// 跳转会把还在读的回执一起带走。
///
/// 容器自身不是焦点目标（没有 `tabindex`），只是给读屏一个 `aria-live` 区：
/// 新卡片插进来时被念出来，焦点留在原处。
#[component]
pub fn ToastHost() -> impl IntoView {
    let q = queue();
    let on_dismiss = Callback::new(move |id: u64| {
        q.update(|q| {
            q.dismiss(id);
        });
    });
    view! {
        <div
            class="toasts"
            role="region"
            aria-label=text::REGION_LABEL
            aria-live="polite"
            aria-relevant="additions text"
        >
            <For each=move || q.get().visible().to_vec() key=|t| t.id let:toast>
                <ToastRow toast=toast on_dismiss=on_dismiss />
            </For>
        </div>
    }
}

/// 一行回执。只做接线：挂定时器、悬停/聚焦时清掉、点关闭时出队。
#[component]
fn ToastRow(toast: Toast, on_dismiss: Callback<u64>) -> impl IntoView {
    let id = toast.id;
    let ms = toast.ms;
    let timer = StoredValue::new(None::<TimeoutHandle>);
    let (hovered, set_hovered) = signal(false);

    // 排倒计时。`next_timeout` 说该排才排——悬停中重新排一次，等于把 5 秒的
    // 停留缩短成「鼠标停多久都不会消失」的反面。
    //
    // 不读引用里的信号（`get_untracked`），所以 Effect 只跑一次，等于一个挂载钩子：
    // 每来一条新回执只排一次，而不是每换一次悬停状态重排一遍。
    let arm = move || {
        // native 下没有 JS 全局，`window()` 会空指针；渲染到字符串的测试不需要定时器。
        if cfg!(not(target_arch = "wasm32")) {
            return;
        }
        if let Some(delay) = next_timeout(ms, hovered.get_untracked()) {
            let handle = set_timeout_with_handle(
                move || on_dismiss.run(id),
                Duration::from_millis(u64::from(delay)),
            )
            .ok();
            timer.set_value(handle);
        }
    };
    let pause = move || {
        if let Some(handle) = timer.get_value() {
            handle.clear();
        }
        timer.set_value(None);
        set_hovered.set(true);
    };
    let resume = move || {
        set_hovered.set(false);
        arm();
    };
    let close = move || {
        if let Some(handle) = timer.get_value() {
            handle.clear();
        }
        timer.set_value(None);
        on_dismiss.run(id);
    };

    // 挂在组件创建时：这行只跑一次，读的是上面那几个闭包。
    Effect::new(move |_| arm());

    view! {
        <div
            class=toast.tone.class()
            role="status"
            aria-live="polite"
            aria-atomic="true"
            data-tone=toast.tone.key()
            on:mouseenter=move |_| pause()
            on:mouseleave=move |_| resume()
            on:focusin=move |_| pause()
            on:focusout=move |_| resume()
        >
            // 图标是装饰：语气已经由读屏前缀说过了，念图标只会多出「图形」两字。
            <span class="toast-glyph" aria-hidden="true">
                <Icon name=toast.tone.icon() />
            </span>
            <span class="toast-msg">
                <span class="toast-sr">{toast.tone.label()}</span>
                {toast.message}
            </span>
            <button class="toast-x" type="button" aria-label=text::CLOSE on:click=move |_| close()>
                <Icon name="close" />
            </button>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOAST_CSS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/style/components/toast.css");
    const MAIN_CSS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/style/main.css");

    fn css() -> String {
        std::fs::read_to_string(TOAST_CSS).expect("读取 toast.css 失败")
    }

    /// 直接调组件时要过一遍 props：`#[component]` 生成的是 `(ToastRowProps)`。
    /// 组件本身要在 `with_owner` 里才创建，所以调用方把它包进闭包。
    fn row(t: Toast) -> impl IntoView {
        ToastRow(
            ToastRowProps::builder()
                .toast(t)
                .on_dismiss(Callback::new(|_: u64| {}))
                .build(),
        )
    }

    fn toast(id: u64, tone: Tone, msg: &str) -> Toast {
        Toast {
            id,
            tone,
            message: msg.to_string(),
            ms: DEFAULT_MS,
        }
    }

    /// native 上没有 JS 事件循环，而 effect 一创建就要 `spawn_local` 一个 future——
    /// 没设执行器时 reactive_graph 直接 panic。测试里给它一个「接住就丢」的执行器：
    /// 这里要的是首屏结构，不是 effect 跑完之后的样子。
    struct DropExecutor;

    impl leptos::task::CustomExecutor for DropExecutor {
        fn spawn(&self, _fut: std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>) {}
        fn spawn_local(&self, _fut: std::pin::Pin<Box<dyn std::future::Future<Output = ()>>>) {}
        fn poll_local(&self) {}
    }

    /// 起一个 owner 再跑 `f`：组件里 `signal` / `StoredValue` 都要求有 owner。
    fn with_owner<T>(f: impl FnOnce() -> T) -> T {
        let _ = leptos::task::Executor::init_local_custom_executor(DropExecutor);
        Owner::new().with(f)
    }

    /// 渲染成 HTML。`to_html` 走的是字符串渲染，不必起浏览器；
    /// 于是 `role`、`aria-*`、类名这些「接错也照样能跑」的东西能被断言。
    ///
    /// 收闭包而不是收视图：传视图参数时组件已经先构造好了，owner 与执行器都还没设。
    /// 也刻意不用 `AnyView`：它的 `to_html` 要 `ssr` 特性，而这仓是纯 CSR。
    fn html<V: IntoView>(f: impl FnOnce() -> V) -> String {
        with_owner(|| f().into_view().to_html())
    }

    #[test]
    fn duration_is_clamped_into_the_safe_zone() {
        assert_eq!(clamp_ms(0), MIN_MS);
        assert_eq!(clamp_ms(1), MIN_MS);
        assert_eq!(clamp_ms(MIN_MS), MIN_MS);
        assert_eq!(clamp_ms(4_500), 4_500, "安全区内的值不该被改");
        assert_eq!(clamp_ms(DEFAULT_MS), DEFAULT_MS);
        assert_eq!(clamp_ms(MAX_MS), MAX_MS);
        assert_eq!(clamp_ms(MAX_MS + 1), MAX_MS);
        assert_eq!(clamp_ms(u32::MAX), MAX_MS);
        const { assert!(MIN_MS < MAX_MS) };
        assert!(
            (MIN_MS..=MAX_MS).contains(&DEFAULT_MS),
            "默认时长必须落在安全区里"
        );
    }

    #[test]
    fn hovering_pauses_the_countdown() {
        assert_eq!(next_timeout(DEFAULT_MS, false), Some(DEFAULT_MS));
        assert_eq!(next_timeout(DEFAULT_MS, true), None);
        // 越界值在排定时器时同样夹住：调用方直接 push 了 1 秒也不会秒没。
        assert_eq!(next_timeout(1, false), Some(MIN_MS));
        assert_eq!(next_timeout(999_999, false), Some(MAX_MS));
        // 悬停不分语气，暂停是暂停，不是「换一个时长」。
        assert_eq!(next_timeout(MIN_MS, true), None);
    }

    #[test]
    fn push_fills_the_visible_slots_then_queues() {
        let mut q = ToastQueue::default();
        for i in 0..MAX_VISIBLE {
            let id = q.push(Tone::Ok, format!("第 {i} 条"), DEFAULT_MS);
            assert_eq!(id, i as u64, "id 必须单调唯一");
            assert_eq!(q.visible().len(), i + 1);
        }
        assert_eq!(q.pending_len(), 0);

        q.push(Tone::Fail, "排队的那条", DEFAULT_MS);
        assert_eq!(q.visible().len(), MAX_VISIBLE, "满了不许挤掉可见的");
        assert_eq!(q.pending_len(), 1);
        assert_eq!(q.visible().last().unwrap().message, "第 2 条");
    }

    #[test]
    fn queue_is_capped_and_drops_the_oldest_pending() {
        let mut q = ToastQueue::default();
        for i in 0..MAX_VISIBLE {
            q.push(Tone::Ok, format!("可见 {i}"), DEFAULT_MS);
        }
        for i in 0..MAX_PENDING + 3 {
            q.push(Tone::Ok, format!("排队 {i}"), DEFAULT_MS);
        }
        assert_eq!(q.pending_len(), MAX_PENDING, "排队有上限");

        // 丢掉的是队首三条（排队 0/1/2），留下的是最新的五条：把可见的三条
        // 全关掉，补上来的应当从「排队 3」开始，而不是从「排队 0」。
        let ids: Vec<u64> = q.visible().iter().map(|t| t.id).collect();
        for id in ids {
            assert!(q.dismiss(id));
        }
        let msgs: Vec<&str> = q.visible().iter().map(|t| t.message.as_str()).collect();
        assert_eq!(msgs, vec!["排队 3", "排队 4", "排队 5"]);
        assert_eq!(q.pending_len(), MAX_PENDING - MAX_VISIBLE);
    }

    #[test]
    fn dismissing_promotes_the_oldest_pending() {
        let mut q = ToastQueue::default();
        for i in 0..MAX_VISIBLE {
            q.push(Tone::Ok, format!("可见 {i}"), DEFAULT_MS);
        }
        let queued = q.push(Tone::Fail, "等着上场", DEFAULT_MS);
        let older = q.visible()[0].id;

        assert!(q.dismiss(older), "队里有的 id 应当出队成功");
        assert_eq!(q.pending_len(), 0, "让出的位子必须当场补上");
        assert_eq!(q.visible().len(), MAX_VISIBLE);
        assert!(q.visible().iter().any(|t| t.id == queued));
    }

    #[test]
    fn dismissing_an_unknown_id_is_a_no_op() {
        let mut q = ToastQueue::default();
        q.push(Tone::Ok, "只有一条", DEFAULT_MS);
        assert!(!q.dismiss(999));
        assert_eq!(q.visible().len(), 1);
        assert!(!q.dismiss(999), "重复关闭不该报错也不该多删");
        assert_eq!(q.visible().len(), 1);
    }

    #[test]
    fn pushed_duration_is_already_clamped() {
        let mut q = ToastQueue::default();
        q.push(Tone::Ok, "没配时长", 0);
        q.push(Tone::Ok, "配太长了", 60 * 60 * 1000);
        assert_eq!(q.visible()[0].ms, MIN_MS);
        assert_eq!(q.visible()[1].ms, MAX_MS);
    }

    #[test]
    fn ok_and_fail_differ_by_more_than_colour() {
        assert_ne!(Tone::Ok.class(), Tone::Fail.class());
        assert_ne!(Tone::Ok.icon(), Tone::Fail.icon());
        assert_ne!(Tone::Ok.label(), Tone::Fail.label());
        assert_ne!(Tone::Ok.key(), Tone::Fail.key());
        // 两段读屏前缀得能听出成败，不能是「提示1/提示2」这种。
        assert!(Tone::Fail.label().contains("失败"));
        assert!(!Tone::Ok.label().contains("失败"));
        // 也不许把语气词混进类名里互相包含（`.toast.ok` 与 `.toast.fail` 都要在）。
        let css = css();
        assert!(
            css.contains(".toast.fail"),
            "失败态没样式就只剩颜色差的文字"
        );
        assert!(css.contains(".toast.ok"), "成功态没样式");
    }

    #[test]
    fn card_is_a_polite_status_region_and_never_grabs_focus() {
        let html = html(|| row(toast(7, Tone::Fail, "复制失败")));
        assert!(html.contains(r#"role="status""#), "缺 role=status：{html}");
        assert!(
            html.contains(r#"aria-live="polite""#),
            "必须是 polite：抢占式的 alert 会把正在念的句子打断"
        );
        assert!(html.contains(r#"aria-atomic="true""#), "整张卡要一次念完");
        assert!(
            html.contains(r#"data-tone="fail""#),
            "语气必须留在 DOM 上，方便样式与排查"
        );
        assert!(
            !html.contains("tabindex"),
            "卡片自己不该进 Tab 序列：回执不设焦点目标"
        );
        assert!(!html.contains("autofocus"));
        // 读屏前缀在消息**之前**：先说成没成，再说细节。
        let label_at = html.find("失败").expect("缺语气前缀");
        let msg_at = html.find("复制失败").expect("缺消息");
        assert!(label_at < msg_at, "语气前缀必须排在消息前面：{html}");
        // 关闭得是能点的真按钮，键盘才够得着。
        assert!(html.contains("<button"), "关闭入口不是按钮：{html}");
        assert!(html.contains(r#"aria-label="关闭""#));
    }

    #[test]
    fn success_and_failure_render_distinct_classes() {
        let mut q = ToastQueue::default();
        q.push(Tone::Ok, "已复制", DEFAULT_MS);
        q.push(Tone::Fail, "复制失败", DEFAULT_MS);
        let first = q.visible()[0].clone();
        let second = q.visible()[1].clone();
        let ok = html(|| row(first));
        let fail = html(|| row(second));
        assert!(ok.contains(r#"class="toast ok""#), "{ok}");
        assert!(fail.contains(r#"class="toast fail""#), "{fail}");
        assert!(ok.contains("完成") && fail.contains("失败"));
    }

    #[test]
    fn host_is_the_live_region_and_renders_the_queue() {
        with_owner(|| {
            let q = queue();
            q.set(ToastQueue::default());
            q.update(|q| {
                q.push(Tone::Ok, "第一条", DEFAULT_MS);
                q.push(Tone::Fail, "第二条", DEFAULT_MS);
            });
            let html = ToastHost().into_view().to_html();
            assert!(html.contains(r#"class="toasts""#), "宿主容器缺类名：{html}");
            assert!(html.contains(r#"aria-live="polite""#), "宿主也要是 live 区");
            assert_eq!(
                html.matches(r#"role="status""#).count(),
                2,
                "可见的两条都该渲染出来：{html}"
            );
            q.set(ToastQueue::default());
        });
    }

    #[test]
    fn stylesheet_is_imported_and_layered() {
        let main = std::fs::read_to_string(MAIN_CSS).expect("读取 main.css 失败");
        assert!(
            main.contains("./components/toast.css"),
            "toast.css 没接进 main.css，样式写了也没人用"
        );
        let css = css();
        // 固定在角落、不随滚动跑掉；空队列不占位。
        assert!(css.contains("position: fixed"));
        assert!(css.contains(".toasts:empty"), "空栈要收起来，否则挡住页脚");
        // 容器不吃点击，卡片才吃——否则右下角那一块点不到下面的东西。
        assert!(css.contains("pointer-events: none"));
        assert!(css.contains("pointer-events: auto"));
        // 悬停是高亮给眼睛的确认：功能上的暂停由 `next_timeout` 负责。
        assert!(css.contains(".toast:hover"));
        // 减弱动效交给全局那条规则（motion.css 一刀切），这里不另写一份。
        assert!(css.contains("animation:"));
    }
}
