//! 配色三态：跟随系统 / 亮 / 暗。
//!
//! 为什么是三态而不是一个开关：开关只有两个位置，而「跟系统」既不是「亮」也不是
//! 「暗」——它是读者把自己在别处的选择委托过来。系统日落切暗色时，只想要「别在
//! 我睡着时捅我一刀亮屏」的人，一个二选一的开关记不住他要的是哪一档，只能在每次
//! 系统变化后自己再点一次。三态把「他没意见」这件事也表达出来了。
//!
//! 三条口径：
//!
//! - **`data-theme` 只写解析后的 `light` / `dark`，不写 `auto`。** 顶栏上的三态是
//!   偏好（存在本地），DOM 上的是结论。这样样式表里所有带 `html[data-theme="dark"]`
//!   的规则（`theme-dark.css` 第 3–7 段、`motion.css` 的入场动画、图表词板）都照旧
//!   生效——不必给每一条再补一个 `@media` 分支。偏好另写 `data-theme-mode`，测试与
//!   样式都能看出「当前是跟随系统」，页面上却不出现第三种配色。样式表里那几段
//!   `@media (prefers-color-scheme: dark)` 因此只剩一个职责：**JS 没跑起来的兜底**
//!   （脚本被拦、读者关了 JS）。它们一律用 `html:not([data-theme="light"])` 打头，
//!   否则硬选「亮」的人会被系统深色顶掉。
//! - **跟随系统时要订阅变化**。只在启动时读一次，等于「跟随开机那一刻的系统」；
//!   日落切暗色后页面不动，读者会以为功能坏了。
//! - **首帧不闪**。`index.html` 里有一小段内联脚本，在样式表之前就把 `data-theme`
//!   写好（见该文件注释）。等 wasm 起来再套用的话，深色系统上会先白一屏——
//!   而白一屏是这个功能最容易被判「没用」的那一帧。
//!
//! 选择落 `state::prefs`（写进 `platform::storage`），视图不碰 `localStorage`。
//!
//! 判定全部是纯函数（[`resolve`] / [`Mode::next`] / [`Mode::pressed`]），渲染只调
//! 它们：三态的循环与非法值回退是最容易在 native 下测不到的那一半。

use crate::platform::dom::{self, Event};
use crate::state::prefs;
use leptos::prelude::*;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;

/// 系统偏好的媒体查询。字面量只在这里出现一次：启动脚本里那句是同一串，
/// 由 `boot_script_uses_the_same_key_and_query` 对齐。
pub const SYSTEM_QUERY: &str = "(prefers-color-scheme: dark)";

/// 一档偏好。`Auto` 是缺省，也是「跟随系统」。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// 跟随系统；系统变化时跟着变。
    Auto,
    /// 一直亮。
    Light,
    /// 一直暗。
    Dark,
}

/// 三档，顺序即按钮顺序：先「跟随系统」，让它最容易被选中。
pub const MODES: [Mode; 3] = [Mode::Auto, Mode::Light, Mode::Dark];

impl Mode {
    /// 落盘用的键。与读回时的认法共用一张表，不另设字段。
    pub fn key(self) -> &'static str {
        match self {
            Mode::Auto => "auto",
            Mode::Light => "light",
            Mode::Dark => "dark",
        }
    }

    /// 按钮上看得见的字。顶栏窄，所以是短字；完整意思在 `title` 与组标签里。
    pub fn label(self) -> &'static str {
        match self {
            Mode::Auto => "自动",
            Mode::Light => "亮",
            Mode::Dark => "暗",
        }
    }

    /// 悬停 / 读屏补充说明。只有 `Auto` 需要解释——另外两档看字就懂。
    pub fn title(self) -> &'static str {
        match self {
            Mode::Auto => "跟随系统设置",
            Mode::Light => "一直用亮色",
            Mode::Dark => "一直用暗色",
        }
    }

    /// 认一个键。**大小写敏感**：写出去永远是 [`Mode::key`]，大写只可能来自人手改，
    /// 认下来反而让「为什么这条生效那条不生效」变成谜。认不得给 `None`。
    pub fn from_key(key: &str) -> Option<Mode> {
        MODES.into_iter().find(|m| m.key() == key)
    }

    /// 认一个键，认不得回 `Auto`。存储与地址栏都可能是脏的，而「跟随系统」
    /// 是坏值之下最不打扰人的落点。
    pub fn coerce(key: &str) -> Mode {
        Mode::from_key(key).unwrap_or(Mode::Auto)
    }

    /// 循环：自动 → 亮 → 暗 → 自动。顺序与 [`MODES`] 一致，改一处必须改另一处。
    pub fn next(self) -> Mode {
        match self {
            Mode::Auto => Mode::Light,
            Mode::Light => Mode::Dark,
            Mode::Dark => Mode::Auto,
        }
    }

    /// 这一档该不该念成「已按下」。只跟当前偏好比——同一时刻恰好一档为 `"true"`。
    pub fn pressed(self, current: Mode) -> &'static str {
        if self == current {
            "true"
        } else {
            "false"
        }
    }

    /// 这一档是不是「跟随系统」。
    pub fn is_auto(self) -> bool {
        self == Mode::Auto
    }
}

/// 配色解析结果。[`Mode::Auto`] 在这里被系统偏好替换掉，DOM 上只出现这两种值。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Resolved {
    Light,
    Dark,
}

impl Resolved {
    /// `data-theme` 的值。样式表里每条深色规则都认这个字面量。
    pub fn attr(self) -> &'static str {
        match self {
            Resolved::Light => "light",
            Resolved::Dark => "dark",
        }
    }

    /// 移动端地址栏 / 状态栏的颜色。与 `color.css` 的 `--bg`、`theme-dark.css`
    /// 的 `--bg` 同值——这里抄一份是因为 `<meta>` 读不到 CSS 变量。
    /// `bar_color_matches_the_canvas` 两份都钉住。
    pub fn bar_color(self) -> &'static str {
        match self {
            Resolved::Light => "#f7f6f3",
            Resolved::Dark => "#010102",
        }
    }
}

/// 偏好 + 系统偏好 → 唯一结论。纯函数：系统那一半由调用方给，方便单测。
pub fn resolve(mode: Mode, system_dark: bool) -> Resolved {
    match mode {
        Mode::Auto if system_dark => Resolved::Dark,
        Mode::Auto => Resolved::Light,
        Mode::Light => Resolved::Light,
        Mode::Dark => Resolved::Dark,
    }
}

/// 系统是否偏好深色。取不到（native、老浏览器）按「不深」处理：亮色是更旧的默认，
/// 猜错时最多是白一屏，而不是让整页在无 JS 环境里突然变黑。
pub fn system_prefers_dark() -> bool {
    dom::window()
        .and_then(|w| w.match_media(SYSTEM_QUERY).ok())
        .flatten()
        .is_some_and(|m| m.matches())
}

/// 把一档偏好套到文档上：写 `data-theme`、写 `data-theme-mode`、换地址栏颜色。
///
/// 幂等，重复调用无副作用——启动脚本与组件挂载会各套一次，值相同。
pub fn apply(mode: Mode) {
    let resolved = resolve(mode, system_prefers_dark());
    let Some(root) = dom::document().and_then(|d| d.document_element()) else {
        return;
    };
    if let Err(e) = root.set_attribute("data-theme", resolved.attr()) {
        crate::platform::error::report("set_attribute(data-theme)", &e);
    }
    // 偏好与结论分开写：`auto` 从 `data-theme` 上是看不出来的，而「跟随系统时
    // 系统一变就得跟着变」这件事正需要它。
    let _ = root.set_attribute("data-theme-mode", mode.key());
    if let Some(meta) = dom::document().and_then(|d| {
        d.query_selector("meta[name=\"theme-color\"]")
            .ok()
            .flatten()
    }) {
        let _ = meta.set_attribute("content", resolved.bar_color());
    }
}

/// 订阅系统配色变化，只在 `Auto` 档跟随。
///
/// 监听常驻（页面生命周期内）：三档之间来回点时不必反复挂 / 摘，判据放在回调里。
/// 拿不到 `matchMedia` 就算了——那是老浏览器，`Auto` 退化成「启动那一刻的样子」。
fn watch_system(mode: RwSignal<Mode>) {
    let Some(mq) = dom::window()
        .and_then(|w| w.match_media(SYSTEM_QUERY).ok())
        .flatten()
    else {
        return;
    };
    let cb = Closure::<dyn FnMut(Event)>::new(move |_| {
        if mode.get_untracked().is_auto() {
            apply(Mode::Auto);
        }
    });
    let cb_ref: &_ = cb.as_ref().unchecked_ref();
    if let Err(e) = mq.add_event_listener_with_callback("change", cb_ref) {
        crate::platform::error::report("match_media(change)", &e);
    }
    // 常驻：组件不会重建，摘监听也就没有时机。忘了它反而会在 drop 后炸。
    cb.forget();
}

/// 偏好落盘 + 立刻套用。落盘失败只是刷新后不记得，当次照样生效。
fn choose(mode: RwSignal<Mode>, next: Mode) {
    mode.set(next);
    prefs::set_theme(next);
    apply(next);
}

/// 顶栏右端的三态开关。
///
/// 用三个 `aria-pressed` 按钮而不是 `role="radio"`：不提交、没有表单语义，
/// 按钮的按下态读屏能直接念出来（与 `ui::segmented` 同一套理由）。
///
/// 挂载时做两件事：把偏好套到文档上（与首帧脚本同值，幂等），订阅系统变化。
#[component]
pub fn ThemeSwitch() -> impl IntoView {
    // 初值来自存储。首帧脚本已经按同一个值写过 `data-theme`，这里不套就会分叉。
    let mode = RwSignal::new(prefs::theme());
    apply(mode.get_untracked());
    watch_system(mode);

    view! {
        <div class="tswitch" role="group" aria-label="配色（跟随系统 / 亮 / 暗）">
            {MODES
                .into_iter()
                .map(|m| {
                    view! {
                        <button
                            class="tswitch-btn"
                            type="button"
                            data-mode=m.key()
                            title=m.title()
                            aria-pressed=move || m.pressed(mode.get())
                            on:click=move |_| choose(mode, m)
                        >
                            {m.label()}
                        </button>
                    }
                })
                .collect_view()}
        </div>
    }
}

/// 组件与纯函数在本文件之外还没有调用方时，在这里显式点名：改名会当场编译失败，
/// 比 `#[allow(dead_code)]` 好（那要登记例外清单）。组件连 props 一起造一遍。
const _: fn() = || {
    let _ = ThemeSwitch();
    let _ = SYSTEM_QUERY;
    let _ = MODES;
    let _ = Mode::key;
    let _ = Mode::label;
    let _ = Mode::title;
    let _ = Mode::from_key;
    let _ = Mode::coerce;
    let _ = Mode::next;
    let _ = Mode::pressed;
    let _ = Mode::is_auto;
    let _ = Resolved::attr;
    let _ = Resolved::bar_color;
    let _ = resolve;
    let _ = system_prefers_dark;
    let _ = apply;
};

#[cfg(test)]
mod tests {
    use super::*;

    const DARK_CSS: &str = include_str!("../../style/tokens/theme-dark.css");
    const LIGHT_CSS: &str = include_str!("../../style/tokens/color.css");
    const PAGE: &str = include_str!("../../index.html");
    const SRC: &str = include_str!("theme.rs");

    /// 取一个选择器后面的大括号块。与 `charts::heatmap` 的测试同一个写法：
    /// 按大括号配平，不看缩进。
    ///
    /// 选择器后面紧跟的必须是 `{`（中间只许空白）才算命中：注释里也会提到选择器
    /// （本文件的文件头就写着 `html[data-theme="dark"]`），不然抓到的会是注释后面
    /// 那一块的兄弟规则，而测试照样「通过」——量到的是别的令牌。
    fn block(css: &str, selector: &str) -> String {
        let mut from = 0usize;
        loop {
            let start = css[from..]
                .find(selector)
                .map(|i| i + from)
                .unwrap_or_else(|| panic!("样式里缺少选择器 {selector}"));
            let after = start + selector.len();
            let head_len = css[after..].find('{').unwrap_or(css.len() - after);
            if css[after..after + head_len].trim().is_empty() {
                let body = &css[after + head_len + 1..];
                let mut depth = 1usize;
                for (i, ch) in body.char_indices() {
                    match ch {
                        '{' => depth += 1,
                        '}' => {
                            depth -= 1;
                            if depth == 0 {
                                return body[..i].to_string();
                            }
                        }
                        _ => {}
                    }
                }
                panic!("选择器 {selector} 的块没有闭合");
            }
            from = after;
        }
    }

    fn hex_str(body: &str, var: &str) -> String {
        body.lines()
            .map(str::trim)
            .find_map(|l| l.strip_prefix(&format!("{var}:")))
            .map(|v| {
                v.trim()
                    .trim_end_matches(';')
                    .trim()
                    .trim_start_matches('#')
                    .to_string()
            })
            .unwrap_or_else(|| panic!("缺少令牌 {var}"))
    }

    fn hex(body: &str, var: &str) -> [u8; 3] {
        let h = hex_str(body, var);
        assert_eq!(h.len(), 6, "{var} 必须是 #rrggbb");
        let ch = |a: usize, b: usize| {
            u8::from_str_radix(&h[a..b], 16).unwrap_or_else(|_| panic!("{var} 色值非法"))
        };
        [ch(0, 2), ch(2, 4), ch(4, 6)]
    }

    fn luminance(rgb: [u8; 3]) -> f64 {
        let lin = |c: u8| {
            let c = f64::from(c) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(rgb[0]) + 0.7152 * lin(rgb[1]) + 0.0722 * lin(rgb[2])
    }

    fn contrast(a: [u8; 3], b: [u8; 3]) -> f64 {
        let (la, lb) = (luminance(a), luminance(b));
        let (hi, lo) = (la.max(lb), la.min(lb));
        (hi + 0.05) / (lo + 0.05)
    }

    /// 三档循环：自动 → 亮 → 暗 → 回到自动，且每档都认得回自己。
    #[test]
    fn the_cycle_wraps_and_round_trips() {
        let mut seen = Vec::new();
        let mut mode = Mode::Auto;
        for _ in 0..MODES.len() {
            seen.push(mode);
            mode = mode.next();
        }
        assert_eq!(seen, MODES, "循环的顺序就是按钮的顺序");
        assert_eq!(mode, Mode::Auto, "转一圈必须回到起点，不能停在一头");
        for m in MODES {
            assert_eq!(Mode::from_key(m.key()), Some(m), "{m:?} 读不回自己");
        }
    }

    /// 非法值回退到跟随系统，而不是亮或暗——坏值之下最不打扰人的落点。
    #[test]
    fn unknown_keys_fall_back_to_auto() {
        for bad in ["", "Auto", "DARK", "system", " auto", "0"] {
            assert_eq!(Mode::coerce(bad), Mode::Auto, "{bad:?} 该回 Auto");
            assert_eq!(Mode::from_key(bad), None, "{bad:?} 不该被认成某一档");
        }
    }

    /// 解析：自动跟系统走，另外两档压过系统。
    #[test]
    fn only_auto_follows_the_system() {
        assert_eq!(resolve(Mode::Auto, true), Resolved::Dark);
        assert_eq!(resolve(Mode::Auto, false), Resolved::Light);
        assert_eq!(
            resolve(Mode::Light, true),
            Resolved::Light,
            "亮要压过深色系统"
        );
        assert_eq!(
            resolve(Mode::Dark, false),
            Resolved::Dark,
            "暗要压过亮色系统"
        );
        assert_eq!(Resolved::Dark.attr(), "dark");
        assert_eq!(Resolved::Light.attr(), "light");
    }

    /// 同一时刻恰好一档是按下态，且就是当前那档。
    #[test]
    fn exactly_one_button_is_pressed() {
        for current in MODES {
            let hits = MODES
                .into_iter()
                .filter(|m| m.pressed(current) == "true")
                .count();
            assert_eq!(hits, 1, "当前 {current:?} 时有 {hits} 档是按下态");
            assert_eq!(current.pressed(current), "true");
        }
    }

    /// 三档都要有字，且不许出现那四个词。
    #[test]
    fn labels_are_non_empty_and_avoid_banned_terms() {
        for m in MODES {
            assert!(!m.label().trim().is_empty(), "{m:?} 没有可见文案");
            assert!(!m.title().trim().is_empty(), "{m:?} 没有补充说明");
            for banned in ["榜单", "排名", "打分", "评分"] {
                assert!(
                    !m.label().contains(banned),
                    "文案「{}」含「{banned}」",
                    m.label()
                );
            }
        }
    }

    /// 暗色下**正文灰也要过 AA**：`--muted` 是次要文字（时间、来源、口径），
    /// 不是装饰。量的是最坏的一层实体表面，不是最黑的那一层——卡片有底，
    /// 字坐在卡片上。`--muted-2` 只给装饰，按非文本的 3:1 收。
    #[test]
    fn muted_passes_aa_on_every_dark_surface() {
        let dark = block(DARK_CSS, "html[data-theme=\"dark\"]");
        for s in ["--bg", "--panel", "--panel-2", "--panel-solid"] {
            let bg = hex(&dark, s);
            for fg in ["--muted", "--ink-2", "--ink", "--accent"] {
                let ratio = contrast(hex(&dark, fg), bg);
                assert!(ratio >= 4.5, "深色 {fg} 在 {s} 上只有 {ratio:.2}:1，读不清");
            }
            let deco = contrast(hex(&dark, "--muted-2"), bg);
            assert!(deco >= 3.0, "装饰灰在 {s} 上只有 {deco:.2}:1，太薄");
        }
        // 首屏那块墨是单独一套墨色，同样要过。
        for fg in ["--band-ink", "--band-ink-2"] {
            let ratio = contrast(hex(&dark, fg), hex(&dark, "--band"));
            assert!(ratio >= 4.5, "首屏 {fg} 对比度只有 {ratio:.2}:1");
        }
    }

    /// 跟随系统那一套（JS 没跑时的兜底）同样按正文灰过 AA。
    #[test]
    fn system_dark_muted_passes_aa() {
        let media = block(DARK_CSS, "@media (prefers-color-scheme: dark)");
        for s in ["--bg", "--panel", "--band"] {
            let bg = hex(&media, s);
            for fg in ["--muted", "--ink-2", "--ink", "--accent"] {
                let ratio = contrast(hex(&media, fg), bg);
                assert!(ratio >= 4.5, "兜底深色 {fg} 在 {s} 上只有 {ratio:.2}:1");
            }
        }
    }

    /// 亮色那一套同样过 AA：暗色有了名分，不代表亮色可以松。
    #[test]
    fn light_text_still_passes_aa() {
        let light = block(LIGHT_CSS, ":root");
        for s in ["--bg", "--panel"] {
            let bg = hex(&light, s);
            for fg in ["--muted", "--ink-2", "--ink", "--accent"] {
                let ratio = contrast(hex(&light, fg), bg);
                assert!(ratio >= 4.5, "亮色 {fg} 在 {s} 上只有 {ratio:.2}:1");
            }
        }
    }

    /// 底部地址栏颜色要与画布同值，否则移动端顶条会和页面分成两块。
    #[test]
    fn bar_color_matches_the_canvas() {
        let light = block(LIGHT_CSS, ":root");
        let dark = block(DARK_CSS, "html[data-theme=\"dark\"]");
        assert_eq!(
            Resolved::Light.bar_color(),
            format!("#{}", hex_str(&light, "--bg"))
        );
        assert_eq!(
            Resolved::Dark.bar_color(),
            format!("#{}", hex_str(&dark, "--bg"))
        );
    }

    /// 兜底分支只能用 `:not([data-theme="light"])` 打头：用裸 `:root` 的话，
    /// 硬选「亮」的人在深色系统上会被自己的系统顶掉——而这一步没有任何报错。
    #[test]
    fn media_fallbacks_yield_to_an_explicit_light_choice() {
        for (name, css) in [
            ("theme-dark.css", DARK_CSS),
            (
                "charts/palette.css",
                include_str!("../../style/charts/palette.css"),
            ),
            (
                "charts/heatmap.css",
                include_str!("../../style/charts/heatmap.css"),
            ),
        ] {
            let media = block(css, "@media (prefers-color-scheme: dark)");
            assert!(
                media.contains("html:not([data-theme=\"light\"])"),
                "{name} 的兜底没让位给硬选的亮色"
            );
        }
    }

    /// 渲染把纯函数接上了：属性名写错时纯函数全绿，页面却读不出按下态。
    #[test]
    fn markup_wires_the_pure_functions() {
        for needle in [
            "aria-pressed=",
            "role=\"group\"",
            "type=\"button\"",
            "data-mode=",
            "on:click",
            "aria-label=\"配色",
        ] {
            assert!(SRC.contains(needle), "渲染里缺 {needle}");
        }
    }

    /// 首帧：`data-theme` 必须在样式表之前写好，且 `<html>` 上不再写死一档。
    ///
    /// 写死了就永远闪一下再被改回来；脚本排在样式表后面，浏览器先按亮色画一帧。
    #[test]
    fn the_page_paints_the_theme_before_any_stylesheet() {
        let head_at = PAGE.find("style/main.css").expect("页面里没有样式入口");
        let boot_at = PAGE
            .find("prefers-color-scheme")
            .expect("页面里没有首帧脚本");
        assert!(boot_at < head_at, "首帧脚本必须排在样式表之前");
        let html_tag = PAGE
            .split_once("<html")
            .and_then(|(_, rest)| rest.split_once('>'))
            .map(|(t, _)| format!("<html{t}"))
            .expect("页面里没有 <html> 标签");
        assert!(
            !html_tag.contains("data-theme="),
            "<html> 上不该写死 data-theme，否则硬选的偏好会被它顶掉一帧"
        );
    }

    /// 首帧脚本用的键必须就是 `prefs` 那一份：两边各写一遍 `assay.theme`，
    /// 哪天改名只改一处，页面就会「存了但启动时不认」——刷新后回到默认。
    #[test]
    fn boot_script_uses_the_same_key_and_query() {
        let key = format!("{}{}", crate::platform::storage::PREFIX, prefs::THEME_KEY);
        assert!(PAGE.contains(&key), "首帧脚本没读 {key}");
        assert!(
            PAGE.contains(SYSTEM_QUERY),
            "首帧脚本没按 {SYSTEM_QUERY} 解析"
        );
        for v in [Resolved::Dark.attr(), Resolved::Light.attr()] {
            assert!(PAGE.contains(&format!("\"{v}\"")), "首帧脚本里没有 {v}");
        }
    }

    /// 样式只碰令牌：新控件的规则里不许出现字面色值。
    #[test]
    fn the_switch_styles_use_tokens_only() {
        let css = block(DARK_CSS, ".tswitch");
        assert!(!css.contains('#'), "控件样式里出现了字面色值");
        assert!(css.contains("var(--"), "控件样式没走令牌");
    }
}
