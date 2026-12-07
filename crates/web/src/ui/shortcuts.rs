//! 快捷键说明面板：一份登记表，两个出口（`?` 与角上那颗按钮）。
//!
//! 归 W064 所有。登记表与解析全在 `platform::keys`，这里只做两件事：**照着表画**
//! 和**照着命令干活**。表只有一份，所以「代码里有、说明里没有」在结构上不可能发生
//! ——单测还会逐行数一遍，防的是有人绕过 `registry()` 往别处挂键。
//!
//! 几条刻意的：
//!
//! - **`?` 打开说明，说明的第一行就写 `?`**。快捷键最坏的样子是「只有开发者知道」；
//!   把入口本身登记进表里，说明面板就是它自己的用法。
//! - **输入框里只留 Esc 与带 ⌘/Ctrl 的组合**。判据在 `keys::Scope`，这里不重写一遍
//!   判断，只把 `typing` 交给 `resolve`。单键被让路后仍是原生输入行为，读者不会觉得
//!   键盘坏了——真正会坏的相反：在搜索框里打 `g` 却被弹到目录头上。
//! - **平台差异写在面板上**：macOS 显示 ⌘，其余平台显示 Ctrl，并且明说「本机是哪一种」。
//!   只写「⌘/Ctrl」等于两个平台都说了一半，读者得自己猜哪个是自己的。
//! - 面板用 `ui::modal::Dialog`：Esc、焦点圈、关掉归还焦点都是它的既有行为，这里不再
//!   拼第二套。

use leptos::prelude::*;

use crate::platform::keys::{self, typing_now, Command, Edge, Key, Platform, Scope};
use crate::ui::modal::Dialog;

/// 角上那颗按钮的 id：关掉面板之后焦点要回到这里。
const TRIGGER: &str = "shortcut-help-open";

const TITLE: &str = "键盘快捷键";
const LEAD: &str =
    "下面这些键在页面任何位置都能用；焦点在输入框里时，单键让给出输入，Esc 仍然管用。";
const CLOSE_LABEL: &str = "知道了";
const TRIGGER_LABEL: &str = "键盘快捷键说明";
const SEARCH_SELECTOR: &str = ".search";
const ROW_SELECTOR: &str = ".row .rowlink, .dtable tbody tr.row";

/// 登记表。**新增快捷键只改这里**，面板与解键同时跟上。
///
/// 两种写法各登记一次是故意的：`g` 是单键（输入框里让路），`⌘G` 是组合键（哪里都算）。
/// 输入框里正需要跳到目录头上，而那时单键已经让给打字了。
fn registry() -> keys::Registry {
    let mut table = keys::Registry::new();
    let entries = [
        // `?` 是 Shift+/，按下去 `ev.key()` 就是 `?` 且 `shiftKey` 为真。写不带 Shift 的
        // `?` 匹配不上（`resolve` 要求修饰键逐个相等），说明面板会成为一个按不开的键。
        ("shift+?", Command::Help, Scope::OutsideText),
        ("/", Command::Search, Scope::OutsideText),
        ("g", Command::First, Scope::OutsideText),
        ("mod+g", Command::First, Scope::Always),
        ("shift+g", Command::Last, Scope::OutsideText),
        ("mod+shift+g", Command::Last, Scope::Always),
        ("esc", Command::Close, Scope::Always),
    ];
    for (spec, command, scope) in entries {
        let chord = keys::Chord::parse(spec).expect("表内的写法都在单测里钉过");
        table
            .push(chord, command, scope)
            .expect("表内有重复组合键，说明表里两条会互相顶掉");
    }
    table
}

/// 说明面板，含角上的触发按钮。
///
/// 挂在根组件里一次就够：窗口级监听跟着组件挂上、跟着组件卸掉（`Listener` 的 `Drop`），
/// 不需要哪个视图再记一遍。
#[component]
pub fn ShortcutHelp() -> impl IntoView {
    let open = RwSignal::new(false);
    let platform = Platform::current();
    let table = StoredValue::new(registry());

    let listener = StoredValue::new_local(Some(keys::listen(move |chord, typing| {
        // 面板开着时只认 Esc，其余按键还给对话框自己（`?` 会再开一次没意义）。
        if open.get_untracked() {
            if chord.key == Key::Escape {
                open.set(false);
                return true;
            }
            return false;
        }
        let Some(command) = table.with_value(|t| t.resolve(&chord, typing)) else {
            return false;
        };
        match command {
            Command::Help => open.set(true),
            Command::Search => {
                keys::focus_first(SEARCH_SELECTOR);
            }
            Command::First => {
                keys::jump_edge(ROW_SELECTOR, Edge::First);
            }
            Command::Last => {
                keys::jump_edge(ROW_SELECTOR, Edge::Last);
            }
            // Esc 在面板外只负责退出输入框。**只在真的在输入框里才 blur**：
            // 模态与抽屉按 Esc 会先把焦点还给触发者，无差别 `blur()` 会把它抢成
            // `<body>`，读者回到的就是页首（a11y 走查的 focus_restore 就是这条）。
            Command::Close => {
                if typing_now() {
                    keys::blur_active();
                }
            }
        }
        true
    })));
    // `new_local`：`Closure` 不是 `Send`，只有本地存储收得下它；`set_value(None)`
    // 覆写即丢弃，`Listener::drop` 顺手摘掉窗口监听。
    on_cleanup(move || listener.set_value(None));

    view! {
        {/* 入流，不悬浮：悬浮按钮在任何滚动位置都会压住一截正文，`ui-zoom` 的
            重叠判定抓的就是这个；落在正文之后、页脚之前，位置稳定且谁也盖不到。 */}
        <p class="shortcuts-help">
            <button
                id=TRIGGER
                class="shortcut-open"
                type="button"
                aria-haspopup="dialog"
                aria-expanded=move || open.get().to_string()
                aria-label=TRIGGER_LABEL
                title=TITLE
                on:click=move |_| open.set(true)
            >
                <kbd class="shortcut-key" aria-hidden="true">"?"</kbd>
                <span>{TITLE}</span>
            </button>
        </p>
        <Dialog
            open=open
            slug="shortcuts"
            title=TITLE.to_string()
            return_to=TRIGGER
        >
            <p class="shortcuts-lead">{LEAD}</p>
            <p class="shortcuts-platform">{platform_note(platform)}</p>
            <dl class="shortcuts-list">
                {table.with_value(|t| {
                    t.rows()
                        .iter()
                        .map(|b| {
                            let label = b.chord.label(platform);
                            let single = !b.chord.mods.any();
                            view! {
                                <div class="shortcuts-row">
                                    <dt><kbd class="shortcut-key" data-single=single.to_string()>{label}</kbd></dt>
                                    <dd>{b.command.describe()}</dd>
                                </div>
                            }
                        })
                        .collect_view()
                })}
            </dl>
            <p class="shortcuts-row shortcuts-actions">
                <button
                    type="button"
                    class="modal-btn modal-btn-primary"
                    on:click=move |_| open.set(false)
                >
                    {CLOSE_LABEL}
                </button>
            </p>
        </Dialog>
    }
}

/// 平台那一行。指名本机是哪一种，再给另一种的写法。
fn platform_note(platform: Platform) -> String {
    match platform {
        Platform::Mac => format!(
            "本机按 macOS 识别：组合键用 {}（Command）。Windows / Linux 上同一组键是 Ctrl+…。",
            platform.primary_label()
        ),
        Platform::Other => format!(
            "本机按其他平台识别：组合键用 {}（Control）。macOS 上同一组键是 ⌘+…。",
            platform.primary_label()
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHORTCUTS_CSS: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/style/components/shortcuts.css"
    );

    /// native 上没有 JS 事件循环：`on_cleanup` / `Effect` 一创建就要一个执行器。
    struct DropExecutor;

    impl leptos::task::CustomExecutor for DropExecutor {
        fn spawn(&self, _f: std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>) {}
        fn spawn_local(&self, _f: std::pin::Pin<Box<dyn std::future::Future<Output = ()>>>) {}
        fn poll_local(&self) {}
    }

    fn html<V: IntoView>(f: impl FnOnce() -> V) -> String {
        let _ = leptos::task::Executor::init_local_custom_executor(DropExecutor);
        Owner::new().with(|| f().into_view().to_html())
    }

    fn panel() -> String {
        html(|| view! { <ShortcutHelp /> })
    }

    /// 表里的每一行都要在面板上出现一次，且**只有一次**。
    ///
    /// 计数据说行数会随平台变（mac 的 `⌘g` 与 `⌘G` 只差一个字母），所以按每条命令
    /// 的说明文字数：说明只出现在 `dd` 里，一条命令一行。
    #[test]
    fn every_binding_is_listed_on_the_panel() {
        let markup = panel();
        let table = registry();
        for b in table.rows() {
            let desc = b.command.describe();
            let n = markup.matches(desc).count();
            assert!(n >= 1, "`{desc}`（{:?}）不在说明表里", b.chord);
        }
        assert_eq!(
            markup.matches("shortcuts-row").count(),
            table.rows().len() + 1,
            "行数必须等于登记条数（多出来的那一行是关闭按钮）"
        );
    }

    #[test]
    fn both_platforms_have_their_own_labels() {
        let table = registry();
        let mac: Vec<String> = table
            .rows()
            .iter()
            .map(|b| b.chord.label(Platform::Mac))
            .collect();
        let other: Vec<String> = table
            .rows()
            .iter()
            .map(|b| b.chord.label(Platform::Other))
            .collect();
        assert!(mac.iter().any(|l| l == "⌘g"), "mac 上组合键要写 ⌘：{mac:?}");
        assert!(
            other.iter().any(|l| l == "Ctrl+g"),
            "其他平台要写 Ctrl：{other:?}"
        );
        assert!(
            !other.iter().any(|l| l.contains('⌘')),
            "非 mac 说明里不该冒出 ⌘：{other:?}"
        );
    }

    #[test]
    fn the_panel_names_the_local_platform() {
        assert!(platform_note(Platform::Mac).contains("Command"));
        assert!(platform_note(Platform::Other).contains("Control"));
        assert!(
            platform_note(Platform::Other).contains("⌘"),
            "要给出另一种平台的写法，读者换机才认得"
        );
    }

    /// 面板自己也得能被发现：一颗带名字的按钮 + `aria-haspopup`。
    #[test]
    fn there_is_a_named_trigger_for_the_panel() {
        let markup = panel();
        assert!(markup.contains(r#"aria-haspopup="dialog""#), "{markup}");
        assert!(
            markup.contains(r#"aria-label="键盘快捷键说明""#),
            "{markup}"
        );
        assert!(
            markup.contains(&format!(r#"id="{TRIGGER}""#)),
            "触发者要有 id 才能回收焦点：{markup}"
        );
        assert!(markup.contains("<dialog"), "面板用原生 dialog：{markup}");
    }

    /// 面板的第一条就是 `?` 自己：入口写在说明里，不用背。
    #[test]
    fn the_question_mark_opens_the_very_panel_that_documents_it() {
        let markup = panel();
        let list = markup.find("shortcuts-list").expect("要有说明表");
        let question = list
            + markup[list..]
                .find(">?</kbd>")
                .expect("`?` 要作为按键出现在表里");
        let first_row = list + markup[list..].find("shortcuts-row").expect("至少有一行");
        assert!(question > first_row, "`?` 是第一行");
        assert!(
            markup[question..].contains("打开这份说明"),
            "`?` 那一行要说明它是干这个的"
        );
    }

    #[test]
    fn single_keys_are_marked_so_they_can_be_styled_differently() {
        let markup = panel();
        assert!(
            markup.contains(r#"data-single="true""#),
            "单键要有标记（输入框里会让路，说明上看得出区别）"
        );
        assert!(
            markup.contains(r#"data-single="false""#),
            "组合键也要有标记"
        );
    }

    /// 对外可见的文案不许出现四个词。
    #[test]
    fn panel_copy_avoids_the_banned_terms() {
        let markup = panel();
        for term in ["榜单", "排名", "打分", "评分"] {
            assert!(!markup.contains(term), "面板文案里有「{term}」");
        }
    }

    #[test]
    fn the_registry_has_no_duplicates() {
        let table = registry();
        assert_eq!(table.rows().len(), 7, "登记条数变了就同步这条断言");
        for (i, a) in table.rows().iter().enumerate() {
            for b in &table.rows()[i + 1..] {
                assert_ne!(a.chord, b.chord, "{:?} 登记了两次", a.chord);
            }
        }
    }

    /// 样式表要跟着任务落在自己的文件里，并且真的被清单引到。
    #[test]
    fn styles_live_in_the_owned_file_and_are_imported() {
        let css = std::fs::read_to_string(SHORTCUTS_CSS).expect("读取 shortcuts.css 失败");
        assert!(css.contains(".shortcuts-list"), "说明表要有样式");
        assert!(css.contains(".shortcut-open"), "触发按钮要有样式");
        let main = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/style/main.css"))
            .expect("读取 main.css 失败");
        assert!(
            main.contains("components/shortcuts.css"),
            "没进 main.css 的 @import，样式不会生效"
        );
    }
}
