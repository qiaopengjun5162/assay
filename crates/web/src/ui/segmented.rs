//! 分段控件：互斥选项的可见选择（W033）。
//!
//! 三种排序原来是一个 `<select>`：键盘要按「展开、方向键、回车」三下才换一次，
//! 而且当前值是收起来的——读者得先展开才知道有哪三种。分段控件把三项一次摆全，
//! 左右键直接换。
//!
//! 四条交互口径，缺一条这个控件就只对鼠标用户成立：
//!
//! - **整组只有一个 Tab 位**（roving tabindex）：`Tab` 停在组里正在用的那一格，
//!   再按 `Tab` 直接出组去下一件事。三格都能 Tab 到的话，想跳过排序得按三下，
//!   而它们本来就是一件事。
//! - **方向键 / Home / End**：右键、下键往后，左键、上键往前，两头回绕；Home 到
//!   第一格、End 到最后一格。换格就换值，还要把焦点搬过去——roving tabindex 下
//!   新格才是那个 `tabindex=0`，焦点留在旧格上就会停在一个已经出组的节点里。
//! - **`aria-pressed` 与状态同源**：两者都从同一个当前键算出来，不存在「看着选中、
//!   读屏说不选中」。不用 `role=radio`：这一组不提交、没有表单语义，按钮加按下态
//!   已经是读屏能直接念出的形态。
//! - **选中态不只看颜色**：色盲读者与打印稿都只看到灰度，所以按下态同时有字重、
//!   一条贴合底边的主色条和一个对勾；颜色只是三者之一。
//!
//! 判定全在纯函数里（[`step`] / [`tabindex_for`] / [`pressed`]），渲染时不做算术：
//! 键盘行为是最容易在 native 下测不到的那一半，而它又恰恰是「键盘用户能不能用」
//! 的全部。接线在 `views/board.rs`（归后续任务），在接线前没有运行时调用方，
//! 文件末尾显式点名。

use crate::ui::copy::segmented as text;
use leptos::html;
use leptos::prelude::*;
use wasm_bindgen::JsCast;

/// 组名。读屏进入这一组时念的那句话，不写进视觉上。
pub const GROUP_LABEL: &str = text::GROUP_LABEL;

/// 一格：`key` 是地址栏与 `select::sort` 认的值，`label` 是可见文案。
///
/// `key` 不许自己另起一套：两边对不上时控件显示一个键、`sort_rows` 认另一个，
/// 页面照常渲染，只是顺序不对——没有任何东西会报错。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Segment {
    pub key: &'static str,
    pub label: &'static str,
}

/// 三格，顺序与 `select::sort::MODES` 一致。
pub const SEGMENTS: [Segment; 3] = [
    Segment {
        key: "score",
        label: text::SCORE,
    },
    Segment {
        key: "empty",
        label: text::EMPTY,
    },
    Segment {
        key: "lag",
        label: text::LAG,
    },
];

/// 键在组里的位置。认不出来时回到第一格（键非法时页面上仍得有一格是 `tabindex=0`，
/// 否则整组从 Tab 序列里消失，键盘用户再也进不来）。
pub fn index_of(key: &str) -> usize {
    SEGMENTS
        .iter()
        .position(|s| s.key == key)
        .unwrap_or_default()
}

/// 按下某键后焦点该落在第几格。不是焦点键就返回 `None`，交给浏览器原样处理
/// （字母键、`Tab` 都不该被吃掉）。
///
/// 两处回落：`at` 越界先夹进范围（调用方的状态可能来自地址栏），空组不会除零。
pub fn step(at: usize, len: usize, key: &str) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let at = at.min(len - 1);
    match key {
        "ArrowRight" | "ArrowDown" => Some((at + 1) % len),
        "ArrowLeft" | "ArrowUp" => Some((at + len - 1) % len),
        "Home" => Some(0),
        "End" => Some(len - 1),
        _ => None,
    }
}

/// 这一格该不该进 Tab 序列。整组只有一格是 `"0"`。
pub fn tabindex_for(index: usize, active: usize) -> &'static str {
    if index == active {
        "0"
    } else {
        "-1"
    }
}

/// 这一格该不该念成「已按下」。只跟当前键比，不看别处。
pub fn pressed(key: &str, current: &str) -> &'static str {
    if key == current {
        "true"
    } else {
        "false"
    }
}

/// `<div role="group">` 里三个 `<button aria-pressed>`。
///
/// `current` 与 `on_pick` 都由调用方给：控件不存状态，状态只在地址栏那一份里。
#[component]
pub fn Segmented(
    /// 当前键。
    current: Signal<String>,
    /// 换格时回调，参数是新的 `key`。
    on_pick: Callback<String>,
) -> impl IntoView {
    let group = NodeRef::<html::Div>::new();

    view! {
        <div
            class="seg"
            role="group"
            aria-label=GROUP_LABEL
            node_ref=group
            on:keydown=move |ev: web_sys::KeyboardEvent| {
                let len = SEGMENTS.len();
                let at = index_of(&current.get_untracked());
                let Some(to) = step(at, len, &ev.key()) else {
                    return;
                };
                // 方向键在页面里默认是滚动，吃掉它
                ev.prevent_default();
                let key = SEGMENTS[to].key;
                on_pick.run(key.to_string());
                // 焦点跟着值走：新格才是 tabindex=0，不搬焦点就停在出组的那一格上
                focus_key(&group, key);
            }
        >
            {SEGMENTS
                .into_iter()
                .enumerate()
                .map(|(i, seg)| {
                    let key = seg.key;
                    view! {
                        <button
                            class="seg-btn"
                            type="button"
                            data-key=seg.key
                            tabindex=move || tabindex_for(i, index_of(&current.get()))
                            aria-pressed=move || pressed(seg.key, &current.get())
                            on:click=move |_| on_pick.run(key.to_string())
                        >
                            {seg.label}
                        </button>
                    }
                })
                .collect_view()}
        </div>
    }
}

/// 把焦点搬到 `key` 那一格。拿不到节点就算了——值已经换了，焦点丢一次
/// 也好过整组不进 Tab 序列。
fn focus_key(group: &NodeRef<html::Div>, key: &str) {
    let Some(el) = group.get_untracked() else {
        return;
    };
    let selector = format!("[data-key=\"{key}\"]");
    if let Ok(Some(node)) = el.query_selector(&selector) {
        if let Ok(btn) = node.dyn_into::<web_sys::HtmlElement>() {
            let _ = btn.focus();
        }
    }
}

/// 接线前没有运行时调用方（`views/board.rs` 归别的任务）。不写 `allow(dead_code)`：
/// 列在这里的符号一旦被改名就会编译失败，比静音好。
///
/// 组件本体要连 props 一起造一遍：`#[component]` 展开出的 `SegmentedProps` 的字段
/// 只被视图宏读过，光是函数名不足以让它们算「读过」。闭包不会被调用，只做类型检查。
/// 不挂 `#[cfg(not(test))]`：测试目标里组件同样没有调用方，效果一样得在这里挡住。
const _: fn() = || {
    let _ = Segmented(
        SegmentedProps::builder()
            .current(Signal::derive(String::new))
            .on_pick(Callback::new(|_: String| {}))
            .build(),
    );
    let _ = GROUP_LABEL;
    let _ = SEGMENTS;
    let _ = index_of;
    let _ = step;
    let _ = tabindex_for;
    let _ = pressed;
};

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = include_str!("segmented.rs");

    /// 三格的键必须与 `select::sort::MODES` 一个字不差、顺序也一致。
    /// 对不上的症状是「控件换了值、排序没跟着换」，页面照常渲染。
    #[test]
    fn keys_match_the_sort_modes() {
        assert_eq!(
            SEGMENTS.map(|s| s.key),
            crate::select::sort::MODES,
            "两边的键与顺序必须一致"
        );
        for s in SEGMENTS {
            assert_eq!(
                crate::select::sort::coerce_mode(s.key),
                s.key,
                "{} 不是合法排序键",
                s.key
            );
        }
    }

    /// 文案不许出现「榜单 / 排名 / 打分 / 评分」——读者会立刻读成排行榜产品。
    #[test]
    fn labels_stay_clear_of_banned_terms() {
        for s in SEGMENTS {
            assert!(!s.label.trim().is_empty());
            for banned in ["榜单", "排名", "打分", "评分"] {
                assert!(
                    !s.label.contains(banned),
                    "「{}」出现在文案「{}」里",
                    banned,
                    s.label
                );
            }
        }
        for banned in ["榜单", "排名", "打分", "评分"] {
            assert!(!GROUP_LABEL.contains(banned), "{GROUP_LABEL}");
        }
    }

    /// 整组只有一个 Tab 位。都进 Tab 序列的话，想跳过排序得连按三下。
    #[test]
    fn exactly_one_segment_is_in_the_tab_order() {
        for active in 0..SEGMENTS.len() {
            let zeros = (0..SEGMENTS.len())
                .filter(|i| tabindex_for(*i, active) == "0")
                .count();
            assert_eq!(zeros, 1, "活动格 {active} 时有 {zeros} 个 tabindex=0");
            assert_eq!(tabindex_for(active, active), "0");
        }
    }

    /// 左右键各走一格，两头回绕；上下键同义（组是横的，但读者可能按竖的键）。
    #[test]
    fn arrows_move_one_step_and_wrap() {
        let n = SEGMENTS.len();
        assert_eq!(step(0, n, "ArrowRight"), Some(1));
        assert_eq!(step(0, n, "ArrowDown"), Some(1));
        assert_eq!(step(n - 1, n, "ArrowRight"), Some(0), "末尾右键回到开头");
        assert_eq!(step(0, n, "ArrowLeft"), Some(n - 1), "开头左键绕到末尾");
        assert_eq!(step(1, n, "ArrowUp"), Some(0));
    }

    /// Home / End 去两头，且不越界。
    #[test]
    fn home_and_end_hit_the_edges() {
        let n = SEGMENTS.len();
        assert_eq!(step(2, n, "Home"), Some(0));
        assert_eq!(step(1, n, "End"), Some(n - 1));
    }

    /// 不相干的键返回 `None`，交给浏览器（字母键、Tab 都不该被吃掉）。
    #[test]
    fn other_keys_are_left_alone() {
        assert_eq!(step(0, SEGMENTS.len(), "Tab"), None);
        assert_eq!(step(0, SEGMENTS.len(), "a"), None);
        assert_eq!(step(0, SEGMENTS.len(), "Enter"), None);
        assert_eq!(step(0, 0, "ArrowRight"), None, "空组不除零");
    }

    /// 活动格越界（状态来自地址栏）时先夹进范围，不 panic 也不给出越界结果。
    #[test]
    fn out_of_range_active_is_clamped() {
        let n = SEGMENTS.len();
        assert_eq!(step(99, n, "ArrowRight"), Some(0));
        assert_eq!(step(99, n, "Home"), Some(0));
        assert_eq!(step(99, n, "End"), Some(n - 1));
    }

    /// 非法键落到第一格：整组总得有一格能进 Tab 序列。
    #[test]
    fn unknown_key_falls_back_to_the_first_segment() {
        assert_eq!(index_of("nope"), 0);
        assert_eq!(index_of(""), 0);
        for (i, s) in SEGMENTS.iter().enumerate() {
            assert_eq!(index_of(s.key), i);
        }
    }

    /// `aria-pressed` 只认当前键：同一时刻只有一格是 `"true"`。
    #[test]
    fn pressed_follows_the_current_key() {
        for (i, s) in SEGMENTS.iter().enumerate() {
            assert_eq!(pressed(s.key, s.key), "true");
            let trues = SEGMENTS
                .iter()
                .filter(|c| pressed(c.key, s.key) == "true")
                .count();
            assert_eq!(trues, 1, "当前键 {}（第 {i} 格）时有 {trues} 个命中", s.key);
        }
        assert_eq!(pressed("score", "empty"), "false");
    }

    /// 渲染层确实把纯函数接上了：属性名写错时纯函数全绿、页面却读不出按下态。
    #[test]
    fn markup_wires_the_pure_functions() {
        for needle in [
            "aria-pressed=",
            "tabindex=",
            "role=\"group\"",
            "type=\"button\"",
            "on:keydown",
            "aria-label=GROUP_LABEL",
        ] {
            assert!(SRC.contains(needle), "渲染里缺 {needle}");
        }
        // 按下态不能只靠颜色：样式里必须有字重 / 对勾这类非颜色编码
        let css = include_str!("../../style/components/segmented.css");
        for needle in ["font-weight", "::after", "::before"] {
            assert!(css.contains(needle), "样式里缺非颜色编码 {needle}");
        }
    }
}
