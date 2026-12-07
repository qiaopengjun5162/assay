//! 模态对话框：焦点圈住、Esc 关闭、关掉后焦点回原处。
//!
//! 归 W067 所有。放大看一段证明、一条样例时需要一个能盖住页面的容器，而模态的
//! 难点从来不是那层灰底，是**焦点**：键盘用户打开它之后，Tab 一下就跑到背景里的
//! 链接上，等于对话框没打开；关掉之后焦点留在 `<body>`，下一个 Tab 从头开始，
//! 读者再也回不到刚按的那个按钮。
//!
//! 四条口径，逐条对应一个真实的坏法：
//!
//! 1. **用原生 `<dialog>` + `showModal()`**。背景 inert、进顶层、`::backdrop` 三件事
//!    浏览器一起给了；自己拿 div 拼就得逐个给兄弟节点挂 `inert`，漏一个就是「看着灰了
//!    其实还能点」，而且层叠上下文要自己管。
//! 2. **焦点循环由纯函数算**（[`cycle`]）：Tab 到头绕回第一个、Shift+Tab 到头绕回
//!    最后一个、圈里一个控件都没有就留在容器上。不用「每隔几十毫秒看焦点跑没跑」
//!    那种轮询——轮询在两次采样之间漏掉的位移就是「跑出去一下又被拽回来」。
//! 3. **初始焦点由纯函数挑**（[`initial`]）：调用方指名（比如主按钮）就用它，否则
//!    第一个可聚焦元素；一个都没有时退到对话框自身（`tabindex="-1"`）。落在正文第一段
//!    上是错的——那块不可聚焦，读者按 Tab 才发现自己在哪。
//! 4. **关掉必须归还焦点**：记住打开那一刻的 `activeElement`，关时还给它；记不到
//!    （触发者已被重渲染掉）就退回调用方给的 `return_to` id。两条都落空也不抛错。
//!
//! `aria-modal="true"` + `aria-labelledby` 指向标题：读屏进入时报的是对话框的**名字**，
//! 而不是「对话区」三个字。原生 `<dialog>` 已经隐含 modal 语义，这遍写出来是为了让
//! 字符串渲染的单测也能断言它——隐式语义测不到，删掉也不会红。
//!
//! Esc 在 keydown 里自己处理（并 `preventDefault`），不走浏览器的「关闭请求」：
//! 那条路径只有真人按键才触发，合成事件与单测都到不了，而且它不保证归还焦点。

use std::rc::Rc;

use leptos::prelude::*;
use wasm_bindgen::JsCast;

use crate::platform::dom::{self, Element, KeyboardEvent, MouseEvent};
use crate::platform::focus;
use crate::ui::copy::modal as text;
use crate::ui::icon::Icon;

/// 圈里算「能聚焦」的东西。`:not([disabled])` 是必须的：禁用控件在 Tab 序列里
/// 不存在，但 `querySelectorAll` 照旧会选中它，焦点落上去是个空。
///
/// `[tabindex="-1"]` 排掉：那类元素（包括对话框自身）只能被程序聚焦，
/// 混进循环里 Tab 会一次停两格。
const FOCUSABLE: &str = "a[href], button:not([disabled]), input:not([disabled]), \
     select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex=\"-1\"])";

/// 循环的方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Tab。
    Forward,
    /// Shift+Tab。
    Backward,
}

/// 焦点在圈里的下一格。
///
/// `len` 是当前可聚焦元素个数，`current` 是焦点所在的序号（`None` = 不在圈里：
/// 焦点被移到容器上、或者原来的元素被卸掉）。
///
/// 三条边界都是有意的：
///
/// - `len == 0` → `None`。圈里没东西时不该硬给一个序号，调用方把焦点留在容器上，
///   否则 Tab 一下焦点就跑到背景里。
/// - `current == None` → 按方向进**最前/最后一格**，而不是「当作 0 再走一步」。
///   从外面（容器、地址栏回来）进来时，反向应当落在最后一个控件上。
/// - 越界序号（元素刚被卸掉，序号比长度大）按 `None` 处理，同上。
///
/// 只有一圈一个元素时给回它自己：Tab 在原地不动，是正确行为——不是「跑出去了」。
pub fn cycle(len: usize, current: Option<usize>, step: Step) -> Option<usize> {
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

/// 打开时焦点该落在第几个可聚焦元素上。
///
/// `preferred` 是调用方指名的那一格（主操作）；它越界或为 `None` 时退到第一个。
/// `len == 0` → `None`，调用方把焦点给容器（`tabindex="-1"`）。
///
/// 「退到第一个」而不是「什么都不做」：不做的话焦点停在 `<body>`，Tab 第一下就出圈。
pub fn initial(len: usize, preferred: Option<usize>) -> Option<usize> {
    if len == 0 {
        return None;
    }
    Some(preferred.filter(|i| *i < len).unwrap_or(0))
}

/// 对话框里此刻能聚焦、且**看得见**的元素，按文档顺序。
///
/// 看得见要单独判：`display: none` 的控件留在选择器结果里，聚焦它是个空操作，
/// 键位却已经 `preventDefault` 掉了——表现出来是「Tab 按一下没反应」。
fn focusables(panel: &Element) -> Vec<Element> {
    dom::query_all(panel, FOCUSABLE)
        .into_iter()
        .filter(|el| {
            let (w, h) = dom::border_box(el);
            w > 0.0 || h > 0.0
        })
        .collect()
}

/// 焦点在 `list` 里的序号；不在（或在容器上）给 `None`。
fn index_of(list: &[Element], active: Option<&Element>) -> Option<usize> {
    let active = active?;
    list.iter().position(|el| dom::same_node(el, active))
}

/// 模态对话框。
///
/// `open` 由调用方持有：Esc、右上角关闭、点背景三条路都要能写回去。
/// 标题同时是 `aria-labelledby` 指向的文字，**不要**用只能看不能念的装饰文字充当。
#[component]
pub fn Dialog(
    /// 打开状态。
    open: RwSignal<bool>,
    /// 标题 id 的稳定后缀。一个页面里可能不止一个对话框，id 不能撞。
    slug: &'static str,
    /// 标题。
    title: String,
    /// 关掉之后焦点该回哪里（触发者的 id）。记不到 `activeElement` 时用它兜底。
    #[prop(optional, into)]
    return_to: Option<String>,
    children: Children,
) -> impl IntoView {
    let panel = NodeRef::<leptos::html::Dialog>::new();
    // 打开那一刻谁有焦点。关掉要还给它，所以整段打开期间都得留着。
    let opener = StoredValue::new(None::<Element>);
    // 每次打开复位：`close` 事件与主动关闭会同时走到归还那一句，只能还一次。
    let restored = StoredValue::new(true);
    let title_id = format!("modal-{slug}-title");

    let restore: Rc<dyn Fn()> = Rc::new(move || {
        if restored.get_value() {
            return;
        }
        restored.set_value(true);
        match opener.get_value() {
            // `body` 不算落点：它没有 tabindex，聚焦等于没聚焦。
            Some(el) if dom::node_name(&el) != "BODY" => {
                focus::focus(&el);
            }
            _ => {
                if let Some(id) = return_to.as_deref() {
                    focus::focus_by_id(id);
                }
            }
        }
    });

    // `Rc` 而不是可复制的闭包：`close` 要同时进 keydown、click、close 事件与视图，
    // 三处以上就无法用 `move` 各自捕获。
    let close: Rc<dyn Fn()> = {
        let restore = restore.clone();
        Rc::new(move || {
            if let Some(node) = panel.get() {
                let el: Element = node.into();
                if dom::dialog_is_open(&el) {
                    dom::close_dialog(&el);
                }
            }
            open.set(false);
            restore();
        })
    };

    // 打开：记下触发者 → 进顶层 → 下一拍把初始焦点放好。
    // 下一拍是必须的：`showModal()` 之前内容还没排版，量出来的尺寸全是 0，
    // 可见性过滤会把所有控件筛掉。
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
            opener.set_value(dom::active_element());
            dom::show_modal(&el);
            let panel = el.clone();
            dom::after_tick(move || {
                let list = focusables(&panel);
                match initial(list.len(), None) {
                    Some(i) => {
                        focus::focus(&list[i]);
                    }
                    None => {
                        focus::focus(&panel);
                    }
                }
            });
        } else {
            if !dom::dialog_is_open(&el) {
                return;
            }
            dom::close_dialog(&el);
            restore();
        }
    });

    // Esc 与 Tab 都在这一处处理。Tab 一定 `preventDefault`：我们自己搬焦点，
    // 再让浏览器按自己的顺序搬一次就是跳两格。
    let kd_close = close.clone();
    let on_keydown = move |ev: KeyboardEvent| match ev.key().as_str() {
        "Escape" => {
            ev.prevent_default();
            kd_close();
        }
        "Tab" => {
            ev.prevent_default();
            let Some(node) = panel.get() else {
                return;
            };
            let el: Element = node.into();
            let list = focusables(&el);
            let active = dom::active_element();
            let step = if ev.shift_key() {
                Step::Backward
            } else {
                Step::Forward
            };
            match cycle(list.len(), index_of(&list, active.as_ref()), step) {
                Some(i) => {
                    focus::focus(&list[i]);
                }
                // 圈里没有可聚焦元素：焦点留在容器上，不出来。
                None => {
                    focus::focus(&el);
                }
            }
        }
        _ => {}
    };

    // 点背景关：只有点到的正是 `<dialog>` 自己才算。点内容里的空白也算在对话框上，
    // 所以正文容器撑满可用宽度、内边距留给它。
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

    let title_id_view = title_id.clone();
    let x_close = close.clone();
    let ev_close = close.clone();
    view! {
        <dialog
            class="modal"
            node_ref=panel
            role="dialog"
            aria-modal="true"
            aria-labelledby=title_id_view
            // 兜底落点：圈里一个可聚焦元素都没有时焦点停在这里。
            tabindex="-1"
            on:keydown=on_keydown
            on:click=on_click
            // 浏览器自己关掉（表单 method=dialog、外部 `close()`）时同步状态。
            on:close=move |_| ev_close()
        >
            <div class="modal-head">
                <h2 class="modal-title" id=title_id>
                    {title}
                </h2>
                <button class="modal-x" type="button" aria-label=text::CLOSE on:click=move |_| x_close()>
                    <Icon name="close" />
                </button>
            </div>
            <div class="modal-body">{children()}</div>
        </dialog>
    }
}

/// 页面里的对话框示例入口。
///
/// 挂在 `app.rs` 里一处：模态是共用容器，没有它的话 a11y 走查与 `verify-ui`
/// 都看不见这个组件（关着的 `<dialog>` 是 `display: none`，axe 直接跳过）。
#[component]
pub fn ModalDemo() -> impl IntoView {
    // 触发者 id：关掉之后焦点回到这里。
    const TRIGGER: &str = "modal-demo-trigger";
    let open = RwSignal::new(false);
    let dismiss = move || open.set(false);
    view! {
        <div class="modal-demo">
            <button
                id=TRIGGER
                class="modal-demo-btn"
                type="button"
                aria-haspopup="dialog"
                aria-expanded=move || open.get().to_string()
                on:click=move |_| open.set(true)
            >
                {text::DEMO_TRIGGER}
            </button>
            <Dialog open=open slug="demo" title=text::DEMO_TITLE.to_string() return_to=TRIGGER>
                <p class="modal-lead">{text::DEMO_LEAD}</p>
                <p class="modal-text">{text::DEMO_TEXT}</p>
                <p class="modal-row">
                    <button type="button" class="modal-btn" on:click=move |_| dismiss()>
                        {text::DEMO_SECOND}
                    </button>
                    <button
                        type="button"
                        class="modal-btn modal-btn-primary"
                        on:click=move |_| dismiss()
                    >
                        {text::DEMO_DISMISS}
                    </button>
                </p>
            </Dialog>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODAL_CSS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/style/components/modal.css");
    const MAIN_CSS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/style/main.css");

    fn css() -> String {
        std::fs::read_to_string(MODAL_CSS).expect("读取 modal.css 失败")
    }

    /// native 上没有 JS 事件循环，`Effect` 一创建就要 `spawn_local`：
    /// 给它一个「接住就丢」的执行器，这里要的是首屏结构。
    struct DropExecutor;

    impl leptos::task::CustomExecutor for DropExecutor {
        fn spawn(&self, _fut: std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>) {}
        fn spawn_local(&self, _fut: std::pin::Pin<Box<dyn std::future::Future<Output = ()>>>) {}
        fn poll_local(&self) {}
    }

    fn with_owner<T>(f: impl FnOnce() -> T) -> T {
        let _ = leptos::task::Executor::init_local_custom_executor(DropExecutor);
        Owner::new().with(f)
    }

    fn html<V: IntoView>(f: impl FnOnce() -> V) -> String {
        with_owner(|| f().into_view().to_html())
    }

    fn dialog_markup() -> String {
        html(|| {
            let open = RwSignal::new(false);
            view! {
                <Dialog
                    open=open
                    slug="probe"
                    title="标题".to_string()
                    return_to="trigger".to_string()
                >
                    <p>"正文"</p>
                </Dialog>
            }
        })
    }

    // ── 焦点循环的边界 ────────────────────────────────────────────────

    #[test]
    fn forward_wraps_from_the_last_item_to_the_first() {
        assert_eq!(
            cycle(3, Some(2), Step::Forward),
            Some(0),
            "最后一个再 Tab 要回到第一个"
        );
        assert_eq!(cycle(3, Some(1), Step::Forward), Some(2), "中间照常往后走");
        assert_eq!(cycle(3, Some(0), Step::Forward), Some(1));
    }

    #[test]
    fn backward_wraps_from_the_first_item_to_the_last() {
        assert_eq!(
            cycle(3, Some(0), Step::Backward),
            Some(2),
            "第一个再 Shift+Tab 要去最后一个"
        );
        assert_eq!(cycle(3, Some(1), Step::Backward), Some(0));
        assert_eq!(cycle(3, Some(2), Step::Backward), Some(1));
    }

    /// 圈里没有可聚焦元素：不给序号，调用方把焦点留在容器上。
    #[test]
    fn empty_ring_yields_nothing_in_both_directions() {
        assert_eq!(cycle(0, None, Step::Forward), None);
        assert_eq!(cycle(0, None, Step::Backward), None);
        assert_eq!(
            cycle(0, Some(0), Step::Forward),
            None,
            "长度 0 时任何序号都无效"
        );
    }

    /// 焦点不在圈里（在容器上、被卸掉、或刚从地址栏回来）：按方向进两端。
    #[test]
    fn outside_the_ring_enters_at_each_end() {
        assert_eq!(cycle(3, None, Step::Forward), Some(0));
        assert_eq!(cycle(3, None, Step::Backward), Some(2));
    }

    /// 元素被卸掉后序号会越界：按「不在圈里」处理，不能让 `%` 拿到脏值。
    #[test]
    fn out_of_range_index_reads_as_outside() {
        assert_eq!(cycle(2, Some(5), Step::Forward), Some(0));
        assert_eq!(cycle(2, Some(5), Step::Backward), Some(1));
    }

    /// 只有一个控件时 Tab 停在原地，而不是「跑出去」。
    #[test]
    fn single_item_ring_stays_on_itself() {
        assert_eq!(cycle(1, Some(0), Step::Forward), Some(0));
        assert_eq!(cycle(1, Some(0), Step::Backward), Some(0));
    }

    /// 整圈走一遍必须恰好回到原点、且每一步都在圈内。
    #[test]
    fn a_full_lap_visits_every_item_once() {
        let len = 4;
        let mut seen = Vec::new();
        let mut cur = Some(0);
        for _ in 0..len {
            cur = cycle(len, cur, Step::Forward);
            let i = cur.expect("圈非空，必须一直有落点");
            assert!(i < len, "落点 {i} 跑出了 {len} 格的圈");
            seen.push(i);
        }
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), len, "一圈应当把每一格都走到，实际 {seen:?}");
    }

    // ── 初始焦点 ──────────────────────────────────────────────────────

    #[test]
    fn initial_focus_prefers_the_named_item() {
        assert_eq!(initial(3, Some(2)), Some(2), "调用方指名的那一格优先");
        assert_eq!(initial(3, Some(0)), Some(0));
    }

    #[test]
    fn initial_focus_falls_back_to_the_first_item() {
        assert_eq!(
            initial(3, None),
            Some(0),
            "没指名就落第一个，不能停在 body 上"
        );
        assert_eq!(
            initial(3, Some(9)),
            Some(0),
            "指名的越界（已被卸掉）同样退回第一个"
        );
    }

    #[test]
    fn initial_focus_is_none_when_nothing_is_focusable() {
        assert_eq!(initial(0, None), None, "圈里没东西时交给容器");
        assert_eq!(initial(0, Some(3)), None);
    }

    // ── 结构 ──────────────────────────────────────────────────────────

    #[test]
    fn dialog_carries_modal_semantics_and_a_name() {
        let m = dialog_markup();
        assert!(m.contains("<dialog"), "要用原生 dialog，不是 div：{m}");
        assert!(
            m.contains(r#"role="dialog""#),
            "显式 role 供无 DOM 的断言钉住：{m}"
        );
        assert!(
            m.contains(r#"aria-modal="true""#),
            "缺 aria-modal，读屏不会当模态：{m}"
        );
        assert!(
            m.contains(r#"aria-labelledby="modal-probe-title""#),
            "标题必须被 labelledby 关联：{m}"
        );
        assert!(
            m.contains(r#"id="modal-probe-title""#),
            "标题 id 要与 aria-labelledby 逐字一致：{m}"
        );
        assert!(m.contains("tabindex=\"-1\""), "容器要能兜住焦点：{m}");
    }

    #[test]
    fn title_id_is_namespaced_by_slug() {
        let a = html(|| {
            let open = RwSignal::new(false);
            view! { <Dialog open=open slug="one" title="A".to_string()><p>"x"</p></Dialog> }
        });
        let b = html(|| {
            let open = RwSignal::new(false);
            view! { <Dialog open=open slug="two" title="B".to_string()><p>"x"</p></Dialog> }
        });
        assert!(a.contains("modal-one-title") && b.contains("modal-two-title"));
        assert!(
            !a.contains("modal-two-title"),
            "同一页两个对话框的标题 id 不能撞"
        );
    }

    #[test]
    fn demo_trigger_announces_that_it_opens_a_dialog() {
        let m = html(ModalDemo);
        assert!(
            m.contains(r#"aria-haspopup="dialog""#),
            "触发者要预告打开的是对话框：{m}"
        );
        assert!(
            m.contains(r#"id="modal-demo-trigger""#),
            "归还焦点要靠这个 id：{m}"
        );
        assert!(m.contains(r#"aria-expanded="false""#), "初始是关着的：{m}");
    }

    // ── 样式 ──────────────────────────────────────────────────────────

    #[test]
    fn stylesheet_is_imported_once() {
        let main = std::fs::read_to_string(MAIN_CSS).expect("读取 main.css 失败");
        assert_eq!(
            main.matches("@import \"./components/modal.css\";").count(),
            1,
            "modal.css 要在 main.css 里恰好 import 一次"
        );
    }

    #[test]
    fn backdrop_is_painted_and_dialog_is_in_the_top_layer() {
        let c = css();
        assert!(
            c.contains(".modal::backdrop"),
            "没有背衬的话背景看着还能点：{c}"
        );
        assert!(
            c.contains("position: fixed"),
            "顶层元素仍要有定位，免得被祖先的 overflow 切掉"
        );
        assert!(c.contains(".modal:not([open])"), "关着时必须不占位");
        assert!(c.contains("focus-visible"), "键盘焦点环不能丢");
    }

    /// 颜色一律走 token：写字面色值的样式在换主题时会留下一条不跟着变的边。
    #[test]
    fn styles_use_tokens_instead_of_literal_colors() {
        let c = css();
        for lit in ["#fff", "#ffffff", "#000", "#000000"] {
            assert!(!c.contains(lit), "modal.css 里不该出现字面色值 {lit}");
        }
        assert!(c.contains("var(--"), "样式要用 token 变量");
    }
}
