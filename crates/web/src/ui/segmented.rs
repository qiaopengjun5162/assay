//! 分段排序控件（W033）：三种排法一眼看全，左右键即切。
//!
//! 原来是一个 `<select>`：键盘要按三下才换一种排法，展开时也看不到另外两个
//! 选项的名字——读者得先记住「按停更时长」排第二。
//!
//! 用**原生 radio** 而不是一排 `<button aria-pressed>`：同组 radio 的左右键切换、
//! roving tabindex、读屏播报「2/3 已选」全是浏览器给的；换成按钮就得自己管焦点
//! （要拿 DOM 节点，而 `web_sys` 只许出现在 `platform/`），少写的那几行 JS 换来
//! 三处必须自己保证的语义，不划算。
//!
//! 所以任务书里那句「aria-pressed 与状态一致」落在 `checked` 上：`aria-pressed`
//! 是按钮的属性，给 radio 再加一个是错误用法——两个状态源打架时，读屏念的和
//! 眼睛看的会不一样，而这类错没有任何东西会报出来。

use leptos::prelude::*;

/// 模式 → 中文名。键必须与 `MODES` 一一对应，顺序也一致（`labels_cover_every_mode` 守着）。
///
/// 值不在这里另立一套：`MODES` 是地址栏 `sort=` 唯一认的清单，这里多写一个
/// 认不出来的值，点下去会被 `coerce_mode` 悄悄折回 `score`——选中态和实际排法
/// 就此分家。
pub(crate) const SEGMENTS: [(&str, &str); 3] = [
    ("score", "按事实标记"),
    ("empty", "按空值率"),
    ("lag", "按停更时长"),
];

/// 排序切换由调用方接：板面还要做「回第 1 页 + 写回地址栏」两件事，
/// 这两件事属于视图，不属于控件。
#[component]
pub(crate) fn SegmentedSort(
    current: RwSignal<String>,
    on_pick: Callback<&'static str>,
) -> impl IntoView {
    view! {
        <div class="segmented" role="radiogroup" aria-label="排序方式">
            {SEGMENTS
                .iter()
                .map(|(mode, label)| {
                    let mode = *mode;
                    view! {
                        <label class="seg">
                            <input
                                type="radio"
                                name="sort"
                                value=mode
                                prop:checked=move || current.get() == mode
                                on:change=move |_| on_pick.run(mode)
                            />
                            <span class="seg-label">{*label}</span>
                        </label>
                    }
                })
                .collect_view()}
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::select::sort::MODES;

    /// 段的值必须逐个对上 `MODES`：多一个、少一个、换个顺序，都会让「点下去
    /// 的」和「地址栏里写的」不是同一个东西。
    #[test]
    fn labels_cover_every_mode() {
        let modes: Vec<&str> = SEGMENTS.iter().map(|(m, _)| *m).collect();
        assert_eq!(modes, MODES.to_vec(), "段与 sort::MODES 必须逐项相等");
    }

    /// 三段的名字要能区分开：两个段写同一个词，读者分不清点的是哪个。
    #[test]
    fn every_label_is_present_once() {
        let mut seen = Vec::new();
        for (mode, label) in SEGMENTS {
            assert!(!mode.is_empty());
            assert!(!label.trim().is_empty(), "{mode} 没有名字");
            assert!(!seen.contains(&label), "「{label}」出现了两次");
            seen.push(label);
        }
    }

    #[test]
    fn labels_are_not_blank() {
        for (mode, label) in SEGMENTS {
            assert!(!mode.is_empty());
            assert!(!label.trim().is_empty(), "{mode} 没有名字");
        }
    }
}
