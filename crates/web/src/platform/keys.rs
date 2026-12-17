//! 键盘组合键的归一化、快捷键登记表与输入框豁免。
//!
//! 归 W064 所有。快捷键散在各自的 `on:keydown` 里时，三件事都会出错：同一个键被
//! 两处认领（谁后挂谁赢，没有报错）、在搜索框里打 `g` 被当成跳转、说明面板和代码
//! 各记一份于是迟早对不上。所以这里把三件事都收成纯函数：
//!
//! 1. **一个组合键只有一种写法**（[`Chord::parse`]）：`mod+shift+g` 是「主修饰键、
//!    Shift、G」三者的组合。事件侧同样只经 [`Chord::from_event`] 归一——`ev.key()`
//!    在 Shift 按下时给大写 `G`，直接拿去做匹配表，`g` 与 `G` 就是两个键。
//! 2. **主修饰键按平台取**：macOS 上是 ⌘，其余平台是 Ctrl。两支都收（外接键盘的人
//!    按 Ctrl 是肌肉记忆），但**显示**只显示本机的那一支——写错平台的说明等于没说明。
//! 3. **输入框里单键让路**（[`Scope::OutsideText`]）：在搜索框里打 `g` 是输入，不是
//!    跳转。带主修饰键的组合与 Esc 不在此列，它们本来就不会和输入撞。
//!
//! 登记表（[`Registry`]）就是说明面板的数据源：冲突靠 [`Registry::push`] 当场拒掉，
//! 面板逐行照着 `rows()` 画，没有第二份手写清单可以对不上。
//!
//! native 下没有窗口：[`listen`] 返回一个不挂任何东西的 [`Listener`]，查询类函数给
//! `false`——调用方不必判环境。

use std::fmt;

use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;

use crate::platform::dom::{self, Element, Event, HtmlElement, KeyboardEvent, Window};

/// 主修饰键的叫法。只影响显示与解析，不影响匹配——两个平台的键都收。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Platform {
    /// macOS：主修饰键是 ⌘。
    Mac,
    /// 其余平台：主修饰键是 Ctrl。
    Other,
}

impl Platform {
    /// 从 UA 与 `navigator.platform` 判。判据只认 `mac`：iPad 的 UA 也含 `mac`，
    /// 而它接键盘时确实是 ⌘，跟着走是对的。
    pub fn of(user_agent: &str, navigator_platform: &str) -> Self {
        let hay = format!("{user_agent} {navigator_platform}").to_ascii_lowercase();
        if hay.contains("mac") {
            Self::Mac
        } else {
            Self::Other
        }
    }

    /// 当前平台。native 下没有 `navigator`，按编译目标猜——`macos` 也算 mac。
    pub fn current() -> Self {
        match dom::window() {
            Some(win) => {
                let nav = win.navigator();
                Self::of(
                    &nav.user_agent().unwrap_or_default(),
                    &nav.platform().unwrap_or_default(),
                )
            }
            None => Self::of("", std::env::consts::OS),
        }
    }

    /// 主修饰键在说明里的写法。
    pub fn primary_label(self) -> &'static str {
        match self {
            Self::Mac => "⌘",
            Self::Other => "Ctrl",
        }
    }

    /// 修饰键之间怎么连。macOS 的符号键位惯例是直接贴（`⌘⇧G`），其余平台用 `+`。
    fn joiner(self) -> &'static str {
        match self {
            Self::Mac => "",
            Self::Other => "+",
        }
    }
}

/// 能被登记的键。
///
/// 刻意不做 `Other(String)`：登记表是编译期就定下来的几条，多一个未知键也只会在
/// 匹配时静默失配；枚举则逼着人回来加一支。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Key {
    /// Esc：关面板 / 退出输入框。
    Escape,
    /// `?`：打开说明面板。
    Question,
    /// `/`：跳到搜索框。
    Slash,
    /// `g` / `G`：跳到目录最前 / 最后一条。大小写由 Shift 决定，不是一个独立键。
    G,
}

impl Key {
    /// 从 `KeyboardEvent::key()` 或说明表的写法解析。认不出来给 `None`——不认识的键
    /// 不参战，比猜错强。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "Escape" | "Esc" | "esc" => Some(Self::Escape),
            "?" => Some(Self::Question),
            "/" | "Slash" => Some(Self::Slash),
            "g" | "G" => Some(Self::G),
            _ => None,
        }
    }

    /// 这个键在说明表里的样子。`g` 加 Shift 读作大写 `G`：说明里写 `⇧g` 会让人以为
    /// 要按两下。
    fn label(self, shift: bool) -> &'static str {
        match self {
            Self::Escape => "Esc",
            Self::Question => "?",
            Self::Slash => "/",
            Self::G if shift => "G",
            Self::G => "g",
        }
    }
}

/// 修饰键。`primary` 已经把 ⌘ 与 Ctrl 归一成同一个概念。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct Mods {
    /// 主修饰键：macOS 的 ⌘ 或其余平台的 Ctrl。
    pub primary: bool,
    pub shift: bool,
    pub alt: bool,
}

impl Mods {
    /// 一个修饰键都没有。
    pub fn none() -> Self {
        Self::default()
    }

    /// 有任何一个修饰键。说明面板据此把「单键」与「组合键」分开写。
    pub fn any(self) -> bool {
        self.primary || self.shift || self.alt
    }
}

/// 一次按键：哪个键 + 哪些修饰键。空白与大小写已经归一。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Chord {
    pub key: Key,
    pub mods: Mods,
}

/// 说明表写法里的错。
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum SpecError {
    /// 空串。
    Empty,
    /// 认不出的修饰键。
    UnknownModifier(String),
    /// 只有修饰键，没有键。
    MissingKey,
    /// 认不出的键。
    UnknownKey(String),
}

impl fmt::Display for SpecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => write!(f, "空写法"),
            Self::UnknownModifier(m) => write!(f, "认不出的修饰键 `{m}`"),
            Self::MissingKey => write!(f, "只有修饰键，没有键"),
            Self::UnknownKey(k) => write!(f, "认不出的键 `{k}`"),
        }
    }
}

impl Chord {
    /// 解析说明表里的写法：`?`、`/`、`g`、`shift+g`、`mod+g`、`mod+shift+g`、`esc`。
    ///
    /// `mod` / `cmd` / `ctrl` / `meta` 都指主修饰键：说明表按平台无关的样子写，
    /// 显示时才落成 ⌘ 或 Ctrl。
    pub fn parse(spec: &str) -> Result<Self, SpecError> {
        let spec = spec.trim();
        if spec.is_empty() {
            return Err(SpecError::Empty);
        }
        let mut parts: Vec<&str> = spec.split('+').map(str::trim).collect();
        let raw_key = parts.pop().unwrap_or_default();
        if raw_key.is_empty() {
            return Err(SpecError::MissingKey);
        }
        let mut mods = Mods::none();
        for part in parts {
            match part.to_ascii_lowercase().as_str() {
                "mod" | "cmd" | "ctrl" | "meta" | "command" => mods.primary = true,
                "shift" => mods.shift = true,
                "alt" | "opt" | "option" => mods.alt = true,
                other => return Err(SpecError::UnknownModifier(other.to_string())),
            }
        }
        let key = Key::parse(raw_key).ok_or_else(|| SpecError::UnknownKey(raw_key.to_string()))?;
        Ok(Self { key, mods })
    }

    /// 从浏览器事件归一。⌘ 与 Ctrl 都算主修饰键；认不出的键给 `None`。
    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "四个 bool 直接接 KeyboardEvent 的 ctrlKey / metaKey / shiftKey / altKey，caller 从 web_sys::KeyboardEvent 里取，不会写 `from_event(k, true, false, true, false)` 这种看不懂的位量；合并成 Mods 结构体反而把 DOM 语义多包一层。"
    )]
    pub fn from_event(
        raw_key: &str,
        ctrl: bool,
        meta: bool,
        shift: bool,
        alt: bool,
    ) -> Option<Self> {
        let key = Key::parse(raw_key)?;
        Some(Self {
            key,
            mods: Mods {
                primary: ctrl || meta,
                shift,
                alt,
            },
        })
    }

    /// 说明表里的显示样子，按平台落成 ⌘ 或 Ctrl。
    ///
    /// Shift 只在**键名本身会因此变样**时才印（`g` → `G`）。`?` 不按 Shift 打不出来，
    /// 但印成 `⇧?` 会让人以为要按两下——它已经把 Shift 吃进键名里了。反过来，按
    /// 平台无关的写法登记（`shift+?`）时必须由这里兜住显示，否则说明表与解键各说各话。
    pub fn label(self, platform: Platform) -> String {
        let mut out = String::new();
        let sep = platform.joiner();
        if self.mods.primary {
            out.push_str(platform.primary_label());
            out.push_str(sep);
        }
        if self.mods.alt {
            out.push_str(match platform {
                Platform::Mac => "⌥",
                Platform::Other => "Alt",
            });
            out.push_str(sep);
        }
        if self.mods.shift && self.key.label(false) != self.key.label(true) {
            out.push_str(match platform {
                Platform::Mac => "⇧",
                Platform::Other => "Shift",
            });
            out.push_str(sep);
        }
        out.push_str(self.key.label(self.mods.shift));
        out
    }
}

/// 快捷键解读时的焦点上下文。
///
/// 之前 `resolve` 收的是 `typing: bool`（Clean Code Ch.3.7 禁项）：
/// 调用点 `t.resolve(&chord, false)` 看不出 `false` 是什么，得翻回定义才能知道
/// “当前不在输入框里”。换成 enum 后两条上下文在签名上就能看见。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Context {
    /// 焦点在普通页面上，所有 binding 参与匹配。
    Normal,
    /// 焦点在输入控件里，`Scope::OutsideText` 的行让路给文本输入。
    TextEditing,
}

impl Context {
    /// 从 `typing_now()` 的布尔回答构造。布尔本身是 DOM 事实，
    /// 不是模式开关，因此只在构造点上跨一次类型。
    pub fn from_typing(typing: bool) -> Self {
        if typing {
            Self::TextEditing
        } else {
            Self::Normal
        }
    }
}

/// 快捷键在什么情况下让路。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scope {
    /// 任何时候都算。Esc 与带主修饰键的组合：它们和输入本来就不撞。
    Always,
    /// 焦点在输入框里时让路。单键全是这一档——在搜索框里打 `g` 是输入。
    OutsideText,
}

/// 命令。说明表按它取文案，动作按它分派，冲突判定按它报「已有的那一条是谁」。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Command {
    /// 打开说明面板。
    Help,
    /// 跳到搜索框。
    Search,
    /// 跳到目录最前一条。
    First,
    /// 跳到目录最后一条。
    Last,
    /// 关面板；面板没开时退出输入框。
    Close,
}

impl Command {
    /// 说明表里的那一行话。**每条命令都必须有**——空字符串在面板上就是一行哑巴。
    pub fn describe(self) -> &'static str {
        match self {
            Self::Help => "打开这份说明",
            Self::Search => "跳到搜索框",
            Self::First => "跳到目录最前一条",
            Self::Last => "跳到目录最后一条",
            Self::Close => "关掉说明；在输入框里则退出输入框",
        }
    }
}

/// 登记表里的一行。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Binding {
    pub chord: Chord,
    pub command: Command,
    pub scope: Scope,
}

/// 同一个组合键被登记了两次。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Conflict {
    /// 撞车的那一个组合键。
    pub chord: Chord,
    /// 已经占着它的命令。
    pub existing: Command,
}

impl fmt::Display for Conflict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "`{:?}` 已经被「{}」占了",
            self.chord,
            self.existing.describe()
        )
    }
}

/// 快捷键登记表。
///
/// 冲突在**登记时**就拒掉，而不是等运行到那一键才发现：两张表都写得通，先挂的那条
/// 安静地赢，另一条从此是死代码，没有任何报错。
#[derive(Default)]
pub struct Registry {
    rows: Vec<Binding>,
}

impl Registry {
    /// 空表。
    pub fn new() -> Self {
        Self::default()
    }

    /// 登记一条。同一个组合键已在表里时给 [`Conflict`]，并且**不改动**原表。
    pub fn push(&mut self, chord: Chord, command: Command, scope: Scope) -> Result<(), Conflict> {
        if let Some(hit) = self.rows.iter().find(|b| b.chord == chord) {
            return Err(Conflict {
                chord,
                existing: hit.command,
            });
        }
        self.rows.push(Binding {
            chord,
            command,
            scope,
        });
        Ok(())
    }

    /// 表里的全部行，按登记顺序。说明面板就画这个。
    pub fn rows(&self) -> &[Binding] {
        &self.rows
    }

    /// 这一下按键该干什么。
    ///
    /// [`Context::TextEditing`] 下跳过 [`Scope::OutsideText`] 的行。修饰键必须**逐个相等**：
    /// `⌘⇧G` 与 `⌘G` 是两条不同的路，少判一个 Shift 就会互相顶掉。
    pub fn resolve(&self, chord: &Chord, ctx: Context) -> Option<Command> {
        self.rows
            .iter()
            .find(|b| {
                if b.chord != *chord {
                    return false;
                }
                match ctx {
                    Context::Normal => true,
                    Context::TextEditing => b.scope != Scope::OutsideText,
                }
            })
            .map(|b| b.command)
    }
}

/// 焦点所在的位置算不算「正在输入」。
///
/// 判据只认节点名与 input 的 type：`checkbox`、`range`、`file` 这些按字母不产生文本，
/// 单键照旧归快捷键；`text` / `search` / `textarea` / `contenteditable` 才让路。
/// 没有 type 的 `input` 按 `text` 算——UA 默认就是它，读不到 type 时不能反着猜。
pub fn is_text_entry(node_name: &str, input_type: &str, content_editable: bool) -> bool {
    if content_editable {
        return true;
    }
    match node_name.to_ascii_uppercase().as_str() {
        "TEXTAREA" | "SELECT" => true,
        "INPUT" => !matches!(
            input_type.to_ascii_lowercase().as_str(),
            "button"
                | "submit"
                | "reset"
                | "checkbox"
                | "radio"
                | "range"
                | "color"
                | "file"
                | "image"
        ),
        _ => false,
    }
}

/// 焦点此刻在不在输入控件里。没有焦点（在 `body` 上）算「不在」。
pub fn typing_now() -> bool {
    let Some(el) = dom::active_element() else {
        return false;
    };
    let editable = dom::attribute(&el, "contenteditable").is_some_and(|v| v != "false");
    let input_type = dom::attribute(&el, "type").unwrap_or_default();
    is_text_entry(&dom::node_name(&el), &input_type, editable)
}

/// 窗口级监听的把手。丢了就摘掉——视图重渲染留下旧监听，一次按键会触发两次。
pub struct Listener {
    win: Option<Window>,
    cb: Option<Closure<dyn FnMut(Event)>>,
}

impl Drop for Listener {
    fn drop(&mut self) {
        if let (Some(win), Some(cb)) = (&self.win, &self.cb) {
            dom::unlisten(win, "keydown", cb, false);
        }
    }
}

/// 挂窗口级 keydown。`handler` 收到归一后的组合键与「此刻是否在输入框里」，
/// 返回 `true` 表示认领了这一下（这里替它 `preventDefault`）。
///
/// `preventDefault` 由这里做而不是交给每个处理者：漏一次，`/` 就会在 Firefox 里
/// 同时打开快速查找，读者眼前出现两个搜索框。
///
/// 按住不放的重复键入被丢掉：`g` 连发只会把滚动搅乱，跳到第一条是幂等的。
pub fn listen<F>(handler: F) -> Listener
where
    F: Fn(Chord, Context) -> bool + 'static,
{
    let Some(win) = dom::window() else {
        return Listener {
            win: None,
            cb: None,
        };
    };
    let cb = Closure::<dyn FnMut(Event)>::new(move |ev: Event| {
        let Some(key_ev) = ev.dyn_ref::<KeyboardEvent>() else {
            return;
        };
        if key_ev.repeat() {
            return;
        }
        let Some(chord) = Chord::from_event(
            &key_ev.key(),
            key_ev.ctrl_key(),
            key_ev.meta_key(),
            key_ev.shift_key(),
            key_ev.alt_key(),
        ) else {
            return;
        };
        if handler(chord, Context::from_typing(typing_now())) {
            key_ev.prevent_default();
        }
    });
    dom::listen(&win, "keydown", &cb, false);
    Listener {
        win: Some(win),
        cb: Some(cb),
    }
}

/// 跳到哪一端。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Edge {
    First,
    Last,
}

/// 把焦点送到 `selector` 选中的第一个元素。没有匹配给 `false`。
pub fn focus_first(selector: &str) -> bool {
    let Some(root) = dom::document().and_then(|d| d.body()).map(Element::from) else {
        return false;
    };
    dom::query_selector(&root, selector).is_some_and(|el| focus_and_reveal(&el))
}

/// 圈里算「能接住焦点」的东西。`:not([disabled])` 与 `tabindex="-1"` 都要排除：
/// 它们要么排在 Tab 序外，要么 `focus()` 根本落不上去。
const FOCUSABLE: &str = "a[href], button:not([disabled]), input:not([disabled]), \
     select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex=\"-1\"])";

/// 跳到 `selector` 选中的第一条或最后一条。
///
/// 先滚再聚焦：滚过来是为了让人看见落点，聚焦是为了下一键（Tab / Enter）接得上。
///
/// **命中的元素不一定自己接得住焦点**。`ROW_SELECTOR` 同时收 `.rowlink` 与
/// `tr.row`：跳「第一条」时 `query_all` 按文档序给回的是行本身——行没有 `tabindex`，
/// 于是 `focus()` 静默失败，`g` 只滚不聚焦，焦点留在 `<body>`，下一键还是从头开始。
/// 跳「最后一条」时恰好命中的是链接，所以两条路径一条能用一条不能用，看不出规律。
/// 这里统一把落点换成效命中元素里第一个可聚焦的后代，找不到才用它自己。
pub fn jump_edge(selector: &str, edge: Edge) -> bool {
    let Some(root) = dom::document().and_then(|d| d.body()).map(Element::from) else {
        return false;
    };
    let hits = dom::query_all(&root, selector);
    let el = match edge {
        Edge::First => hits.first(),
        Edge::Last => hits.last(),
    };
    let Some(hit) = el else {
        return false;
    };
    let target = dom::query_selector(hit, FOCUSABLE).unwrap_or_else(|| hit.clone());
    dom::scroll_into_view(&target, false);
    let _ = focus_and_reveal(&target);
    true
}

/// 把焦点交给元素。不可聚焦时给 `false`——这不影响调用方已经完成的滚动。
fn focus_and_reveal(el: &Element) -> bool {
    el.dyn_ref::<HtmlElement>()
        .is_some_and(|h| h.focus().is_ok())
}

/// 退出当前输入框。焦点在 `body` 上时是个空操作。
pub fn blur_active() -> bool {
    let Some(el) = dom::active_element() else {
        return false;
    };
    el.dyn_ref::<HtmlElement>()
        .is_some_and(|h| h.blur().is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chord(spec: &str) -> Chord {
        Chord::parse(spec).expect("写法应当能解析")
    }

    /// 表里那七条与说明面板同源；测试里重建一份是为了逐条钉住解析结果。
    fn registry() -> Registry {
        let mut r = Registry::new();
        for (spec, cmd, scope) in [
            ("shift+?", Command::Help, Scope::OutsideText),
            ("/", Command::Search, Scope::OutsideText),
            ("g", Command::First, Scope::OutsideText),
            ("mod+g", Command::First, Scope::Always),
            ("shift+g", Command::Last, Scope::OutsideText),
            ("mod+shift+g", Command::Last, Scope::Always),
            ("esc", Command::Close, Scope::Always),
        ] {
            r.push(chord(spec), cmd, scope).expect("表内不该自撞");
        }
        r
    }

    // ── 归一化 ────────────────────────────────────────────────────────

    #[test]
    fn shift_makes_g_uppercase_instead_of_a_separate_key() {
        assert_eq!(chord("g").key, Key::G);
        assert_eq!(chord("G").key, Key::G, "大写写法解析成同一个键");
        assert!(chord("shift+g").mods.shift, "Shift 是修饰键，不是键名");
        assert_eq!(
            chord("G"),
            chord("g"),
            "直接写大写不能顺带塞一个 Shift 进去"
        );
    }

    #[test]
    fn the_two_primary_modifiers_normalize_to_the_same_field() {
        for raw in ["mod+g", "cmd+g", "ctrl+g", "meta+g"] {
            assert!(chord(raw).mods.primary, "{raw} 应当落到主修饰键上");
        }
        let mac_cmd = Chord::from_event("g", false, true, false, false).expect("认得 g");
        let win_ctrl = Chord::from_event("g", true, false, false, false).expect("认得 g");
        assert_eq!(mac_cmd, win_ctrl, "⌘ 与 Ctrl 必须归一成同一个组合键");
        assert_eq!(mac_cmd, chord("mod+g"));
    }

    #[test]
    fn shift_and_no_shift_are_different_chords() {
        assert_ne!(chord("mod+g"), chord("mod+shift+g"));
        assert_eq!(
            Chord::from_event("G", true, false, true, false),
            Some(chord("mod+shift+g")),
            "事件里 key 是大写 G 且 shiftKey 为真，要落成同一条"
        );
    }

    #[test]
    fn punctuation_keys_are_recognized() {
        assert_eq!(chord("?").key, Key::Question);
        assert_eq!(chord("/").key, Key::Slash);
        assert_eq!(chord("esc").key, Key::Escape);
        assert_eq!(
            Chord::from_event("?", false, false, false, false),
            Some(chord("?"))
        );
        assert_eq!(
            Chord::from_event("/", false, false, false, false),
            Some(chord("/"))
        );
        assert_eq!(
            Chord::from_event("Escape", false, false, false, false),
            Some(chord("esc"))
        );
    }

    #[test]
    fn unknown_keys_do_not_join_the_fight() {
        assert_eq!(Chord::from_event("q", false, false, false, false), None);
        assert_eq!(
            Chord::from_event("ArrowDown", false, false, false, false),
            None
        );
        assert_eq!(
            Chord::parse("mod+q"),
            Err(SpecError::UnknownKey("q".into()))
        );
    }

    #[test]
    fn a_bare_modifier_is_not_a_chord() {
        assert_eq!(Chord::parse("mod+"), Err(SpecError::MissingKey));
        assert_eq!(Chord::parse(""), Err(SpecError::Empty));
        assert_eq!(
            Chord::parse("hyper+g"),
            Err(SpecError::UnknownModifier("hyper".into()))
        );
    }

    #[test]
    fn alt_is_tracked_so_altgr_layouts_do_not_hijack_a_chord() {
        assert!(chord("alt+g").mods.alt);
        assert!(chord("mod+alt+g").mods.any());
        assert_eq!(chord("g").mods, Mods::none());
    }

    // ── 说明表的写法 ──────────────────────────────────────────────────

    #[test]
    fn labels_follow_the_platform() {
        let combo = chord("mod+shift+g");
        assert_eq!(combo.label(Platform::Mac), "⌘⇧G");
        assert_eq!(combo.label(Platform::Other), "Ctrl+Shift+G");
        assert_eq!(chord("?").label(Platform::Mac), "?");
        assert_eq!(chord("esc").label(Platform::Other), "Esc");
        assert_eq!(
            chord("shift+g").label(Platform::Mac),
            "⇧G",
            "带 Shift 时键名给大写，不写 ⇧g"
        );
    }

    /// 按 `?` 必然带 Shift（Shift+/），所以登记表里必须写成 `shift+?` 才解得开；
    /// 而显示时不能再印一个 `⇧`——否则说明面板上会出现「⇧?」，读者会去找一个
    /// 不存在的两步按法。
    #[test]
    fn the_question_mark_is_registered_with_the_shift_it_always_carries() {
        let typing_somewhere = Context::Normal;
        let pressed = Chord::from_event("?", false, false, true, false).expect("认得 ?");
        assert_eq!(
            registry().resolve(&pressed, typing_somewhere),
            Some(Command::Help),
            "按住 Shift 打出来的 ? 必须能开说明面板"
        );
        for platform in [Platform::Mac, Platform::Other] {
            assert_eq!(chord("shift+?").label(platform), "?", "{platform:?}");
        }
    }

    #[test]
    fn platform_detection_reads_mac_from_the_user_agent() {
        assert_eq!(
            Platform::of("Mozilla/5.0 (Macintosh)", "MacIntel"),
            Platform::Mac
        );
        assert_eq!(
            Platform::of("Mozilla/5.0 (Windows NT 10.0)", "Win32"),
            Platform::Other
        );
        assert_eq!(
            Platform::of("Mozilla/5.0 (iPad; CPU OS 17_0 like Mac OS X)", "iPad"),
            Platform::Mac,
            "接了键盘的 iPad 用的也是 ⌘"
        );
    }

    // ── 解键 ──────────────────────────────────────────────────────────

    #[test]
    fn every_registered_chord_resolves_to_its_own_command() {
        let r = registry();
        assert_eq!(
            r.resolve(&chord("shift+?"), Context::Normal),
            Some(Command::Help),
            "问号要能打开说明"
        );
        assert_eq!(
            r.resolve(&chord("/"), Context::Normal),
            Some(Command::Search)
        );
        assert_eq!(
            r.resolve(&chord("g"), Context::Normal),
            Some(Command::First)
        );
        assert_eq!(
            r.resolve(&chord("shift+g"), Context::Normal),
            Some(Command::Last)
        );
        assert_eq!(
            r.resolve(&chord("esc"), Context::Normal),
            Some(Command::Close)
        );
    }

    #[test]
    fn primary_modifier_variants_reach_the_same_command() {
        let r = registry();
        assert_eq!(
            r.resolve(&chord("mod+g"), Context::Normal),
            Some(Command::First)
        );
        assert_eq!(
            r.resolve(&chord("mod+shift+g"), Context::Normal),
            Some(Command::Last)
        );
    }

    #[test]
    fn shift_is_not_optional_when_matching() {
        let r = registry();
        let naked = chord("g");
        assert_eq!(r.resolve(&naked, Context::Normal), Some(Command::First));
        assert_ne!(
            r.resolve(&naked, Context::Normal),
            Some(Command::Last),
            "g 不带 Shift 不能落到最后一条上"
        );
    }

    #[test]
    fn unregistered_chords_are_ignored() {
        let r = registry();
        assert_eq!(
            r.resolve(&chord("shift+?"), Context::Normal),
            Some(Command::Help)
        );
        let alt_help = Chord::from_event("?", false, false, true, true).expect("认得 ?");
        assert_eq!(
            r.resolve(&alt_help, Context::Normal),
            None,
            "多按一个 Alt 就不该命中"
        );
    }

    // ── 输入框豁免 ────────────────────────────────────────────────────

    #[test]
    fn typing_keeps_escape_and_drops_single_keys() {
        let r = registry();
        assert_eq!(
            r.resolve(&chord("esc"), Context::TextEditing),
            Some(Command::Close),
            "输入框里 Esc 必须还在，否则退不出去"
        );
        assert_eq!(
            r.resolve(&chord("g"), Context::TextEditing),
            None,
            "输入 g 是打字"
        );
        assert_eq!(
            r.resolve(&chord("/"), Context::TextEditing),
            None,
            "输入 / 是打字"
        );
        assert_eq!(
            r.resolve(&chord("?"), Context::TextEditing),
            None,
            "输入 ? 是打字"
        );
    }

    #[test]
    fn typing_still_lets_modified_chords_through() {
        let r = registry();
        assert_eq!(
            r.resolve(&chord("mod+g"), Context::TextEditing),
            Some(Command::First),
            "⌘G 在输入框里也是跳转，输入框里正需要它"
        );
        assert_eq!(
            r.resolve(&chord("mod+shift+g"), Context::TextEditing),
            Some(Command::Last)
        );
    }

    #[test]
    fn text_entries_are_recognized_but_buttons_are_not() {
        for (node, ty, editable, want) in [
            ("INPUT", "text", false, true),
            ("INPUT", "search", false, true),
            ("INPUT", "", false, true),
            ("INPUT", "email", false, true),
            ("TEXTAREA", "", false, true),
            ("SELECT", "", false, true),
            ("DIV", "", true, true),
            ("DIV", "", false, false),
            ("INPUT", "checkbox", false, false),
            ("INPUT", "range", false, false),
            ("INPUT", "file", false, false),
            ("INPUT", "button", false, false),
            ("BODY", "", false, false),
        ] {
            assert_eq!(
                is_text_entry(node, ty, editable),
                want,
                "{node}/{ty}/editable={editable} 判错了"
            );
        }
    }

    // ── 冲突 ──────────────────────────────────────────────────────────

    #[test]
    fn re_registering_a_chord_is_refused_with_the_existing_command() {
        let mut r = registry();
        let err = r
            .push(chord("shift+?"), Command::Search, Scope::Always)
            .unwrap_err();
        assert_eq!(err.existing, Command::Help, "要指出是谁先占了它");
        assert_eq!(err.chord, chord("shift+?"));
        assert_eq!(
            r.resolve(&chord("shift+?"), Context::Normal),
            Some(Command::Help),
            "被拒的那条不能覆盖原表"
        );
    }

    #[test]
    fn conflict_message_names_both_sides() {
        let mut r = Registry::new();
        r.push(chord("g"), Command::First, Scope::OutsideText)
            .expect("第一条");
        let msg = r
            .push(chord("g"), Command::Last, Scope::OutsideText)
            .unwrap_err()
            .to_string();
        assert!(msg.contains("跳到目录最前一条"), "要把占位者写出来：{msg}");
    }

    #[test]
    fn every_command_has_a_description() {
        for cmd in [
            Command::Help,
            Command::Search,
            Command::First,
            Command::Last,
            Command::Close,
        ] {
            assert!(!cmd.describe().is_empty(), "{cmd:?} 没有说明");
        }
    }

    // ── 没有 DOM 时的降级 ─────────────────────────────────────────────

    #[test]
    fn listener_and_jumps_degrade_quietly_on_native() {
        let listener = listen(|_, _| true);
        drop(listener);
        assert!(!focus_first(".search"));
        assert!(!jump_edge(".row", Edge::First));
        assert!(!blur_active());
        assert!(!typing_now());
    }
}
