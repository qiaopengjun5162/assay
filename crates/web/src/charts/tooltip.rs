//! 图表提示框的内容与落点。
//!
//! 归 W061 所有。分工写死：**内容全部由这里的纯函数算**（标题、数值、占比/单位、
//! 截断、读屏句子），组件只拿结果去定位与显隐。这样 native 单测能验「贴边会翻转」
//! 与「超长会被截但保底有完整标题」，不用起浏览器。
//!
//! 四条口径写死在这里，因为它们是提示框唯一会说谎的地方：
//!
//! 1. **没有数据就不出空壳**。标题与数值都空时返回 `None`，视图层据此不渲染
//!    那一层——一个只有描边的空框会被读成「这里有数据，只是没显示」。
//! 2. **截断只截看得见的那一行，`title` 永远拿全文**。悬停本来就是为了看清被压扁的
//!    标签，截完不保底等于把要读的东西截掉了。
//! 3. **贴边先翻转，再钳制**。只钳制的话，提示框会盖住读者正在指的那个点；
//!    先翻到另一侧，另一侧也放不下才钳到边缘。
//! 4. **每个提示框都要能读出来**。`aria` 与可见文案同源，不是另写一句话：
//!    屏幕阅读器与眼睛不能拿到两份会分叉的说法。

use crate::format::num::NO_DATA;

/// 标题最多保留几个字符（含省略号）。
///
/// 24 是「一行还读得完」与「不会被 CSS 再折一次」的交点；按字符数不按字节数，
/// 中文才算得对。
pub const MAX_LABEL_CHARS: usize = 24;

/// 截断用的省略号。单个字符，不写 `...`：三个点占三格，而语义只有一个「后面还有」。
pub const ELLIPSIS: char = '…';

/// 标题为空时的兜底。不印空串：空标题在框里就是一截白边。
pub const UNNAMED: &str = "（未命名）";

/// 提示框与锚点的距离（像素）。太近会压住被指的元素，太远眼睛要来回找。
pub const ANCHOR_GAP: f64 = 10.0;

/// 提示框与容器边缘至少留出的距离（像素）。
///
/// 零距离贴边时，圆角与描边会被容器裁掉一半，看起来像溢出。
pub const EDGE_GAP: f64 = 8.0;

/// 已经拼好的一份提示内容。
#[derive(Debug, Clone, PartialEq)]
pub struct Content {
    /// 可见标题，可能已截断。
    pub title: String,
    /// 完整标题，给 `title` 属性；没截断时与 `title` 相同。
    pub full_title: String,
    /// 数值。缺失印 [`NO_DATA`]，不印 0。
    pub value: String,
    /// 占比或单位，例如「占 12.4%」「400 天」。没有就是 `None`，视图层不留那一行。
    pub detail: Option<String>,
    /// 读屏整句，与可见文案同源。
    pub aria: String,
}

impl Content {
    /// 标题是否被截过。视图层只在这种情况下挂 `title` 属性——没截断还挂一个同文
    /// 的悬停提示，等于让浏览器再弹一次一样的字。
    pub fn is_truncated(&self) -> bool {
        self.title != self.full_title
    }
}

/// 锚点，相对容器左上角（像素）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

/// 一个矩形尺寸（像素）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Size {
    pub w: f64,
    pub h: f64,
}

/// 算好的落点。`flip_*` 给视图层挂 `data-flip-*`，用来把圆角与投影换边。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    pub left: i32,
    pub top: i32,
    pub flip_x: bool,
    pub flip_y: bool,
}

/// 关闭提示框的原因。
///
/// 用枚举不用字符串：组件里少写一个 `"Escape"` 不会报错，只会让 Esc 安静地失效。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Close {
    /// 按了 Escape。
    Escape,
    /// 焦点移出了锚点。
    FocusOut,
    /// 指针离开了锚点。
    PointerLeave,
}

/// 这个原因该不该关。
///
/// 触摸长按之后手指抬起会产生 `pointerleave`，那一下**不能**关：长按的目的正是
/// 松手之后还能读。Escape 与焦点移出则一律关——它们是明确的「看完了」。
pub fn closes_on(reason: Close, touch_latched: bool) -> bool {
    match reason {
        Close::Escape | Close::FocusOut => true,
        Close::PointerLeave => !touch_latched,
    }
}

/// 把标题压到 [`MAX_LABEL_CHARS`] 以内，返回（可见标题, 是否截断）。
///
/// 截断点落在字符边界上，不会切出半个 UTF-8 字符；尾部空白先去掉，免得
/// 「字 + 空格 + …」中间空一格。没超长时原样返回并标 `false`。
pub fn truncate_label(label: &str) -> (String, bool) {
    if label.chars().count() <= MAX_LABEL_CHARS {
        return (label.to_string(), false);
    }
    let kept: String = label.chars().take(MAX_LABEL_CHARS - 1).collect();
    (format!("{}{ELLIPSIS}", kept.trim_end()), true)
}

/// 占比读数：`占 12.4%`。分母为 0 时返回 `None`，不印 `0.0%`——
/// 「一个都没有」和「占 0%」在只有 0 条时是两件事。
pub fn share(part: u64, total: u64) -> Option<String> {
    if total == 0 {
        return None;
    }
    Some(format!("占 {:.1}%", part as f64 / total as f64 * 100.0))
}

/// 带单位的读数：`400 天`。数字与中文单位之间留一格，和项目其余读数一致。
pub fn with_unit(value: u64, unit: &str) -> String {
    format!("{value} {unit}")
}

/// 拼一份提示内容。标题与数值都空时返回 `None`（不出空壳）。
///
/// 只有标题、没有数值时仍然出框：至少告诉读者「这是哪一条」。
/// 只有数值、没有标题时用 [`UNNAMED`] 兜底，不把空串塞进 `aria`。
pub fn content(label: &str, value: &str, detail: Option<&str>) -> Option<Content> {
    let label = label.split_whitespace().collect::<Vec<_>>().join(" ");
    let value = value.trim();
    if label.is_empty() && value.is_empty() {
        return None;
    }
    let full_title = if label.is_empty() {
        UNNAMED.to_string()
    } else {
        label
    };
    let (title, _) = truncate_label(&full_title);
    let value = if value.is_empty() {
        NO_DATA.to_string()
    } else {
        value.to_string()
    };
    let detail = detail
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .map(str::to_string);
    let aria = match &detail {
        Some(d) => format!("{full_title}：{value}，{d}"),
        None => format!("{full_title}：{value}"),
    };
    Some(Content {
        title,
        full_title,
        value,
        detail,
        aria,
    })
}

/// 算落点：默认在锚点右下方，越界先翻到另一侧，两侧都放不下才钳进容器。
///
/// 输入输出都是纯数值，容器也不必是视窗——单测可以拿一个 320×200 的假容器
/// 把四个边各撞一次。返回的 `left`/`top` 永远落在
/// `[EDGE_GAP, 容器边长 - EDGE_GAP - 自身边长]` 里（容器比提示框还窄时收到
/// 左上角的 [`EDGE_GAP`]，不返回负数）。
pub fn place(anchor: Point, tip: Size, bounds: Size) -> Placement {
    let max_left = (bounds.w - EDGE_GAP - tip.w).max(EDGE_GAP);
    let max_top = (bounds.h - EDGE_GAP - tip.h).max(EDGE_GAP);

    let right = anchor.x + ANCHOR_GAP;
    let left_side = anchor.x - ANCHOR_GAP - tip.w;
    let flip_x = right > max_left && left_side >= EDGE_GAP;
    let left = if flip_x { left_side } else { right };

    let below = anchor.y + ANCHOR_GAP;
    let above = anchor.y - ANCHOR_GAP - tip.h;
    let flip_y = below > max_top && above >= EDGE_GAP;
    let top = if flip_y { above } else { below };

    Placement {
        left: clamp(left, EDGE_GAP, max_left),
        top: clamp(top, EDGE_GAP, max_top),
        flip_x,
        flip_y,
    }
}

/// 夹到区间里并取整。先夹再四舍五入，避免 8.4 被舍成 7 而擦到边缘。
fn clamp(value: f64, min: f64, max: f64) -> i32 {
    if !value.is_finite() {
        return min.round() as i32;
    }
    value.clamp(min, max).round() as i32
}

/// 这一整套是给视图层与后续图种的公开面，二进制里可能暂时一个调用点都没有；
/// 用编译期引用点过名，别留 `allow(dead_code)`。
#[cfg(not(test))]
const _: fn() = || {
    let _: fn(&str) -> (String, bool) = truncate_label;
    let _ = share(1, 1);
    let _ = with_unit(1, "个");
    let _: fn(&str, &str, Option<&str>) -> Option<Content> = content;
    let c = Content {
        title: String::new(),
        full_title: String::new(),
        value: String::new(),
        detail: None,
        aria: String::new(),
    };
    let _ = c.is_truncated();
    let _ = Close::FocusOut;
    let _ = MAX_LABEL_CHARS;
    let _ = ELLIPSIS;
    let _ = UNNAMED;
};

#[cfg(test)]
mod tests {
    use super::*;

    fn long_label() -> String {
        "浙江省自然资源厅国土空间规划基础信息平台（2026 年第一季度）".repeat(2)
    }

    #[test]
    fn blank_content_is_no_shell() {
        assert_eq!(content("", "", None), None);
        assert_eq!(content("   ", "  ", None), None);
        assert_eq!(content("", "", Some("  ")), None);
    }

    #[test]
    fn only_a_value_still_gets_a_title() {
        let c = content("", "42", None).expect("有数值就该出框");
        assert_eq!(c.title, UNNAMED);
        assert_eq!(c.full_title, UNNAMED);
        assert_eq!(c.aria, "（未命名）：42");
    }

    #[test]
    fn only_a_title_still_gets_a_dash_for_value() {
        let c = content("省卫健委", "", None).expect("有标题就该出框");
        assert_eq!(c.value, NO_DATA);
        assert_eq!(c.aria, "省卫健委：—");
    }

    #[test]
    fn whitespace_inside_the_label_is_collapsed() {
        let c = content("  浙江省   卫健委 \n", "7", None).expect("有数据");
        assert_eq!(c.full_title, "浙江省 卫健委");
    }

    #[test]
    fn long_labels_truncate_but_keep_the_full_title() {
        let label = long_label();
        let c = content(&label, "12,345", None).expect("有数据");
        assert!(c.is_truncated(), "超长必须截断");
        assert_eq!(c.title.chars().count(), MAX_LABEL_CHARS);
        assert!(c.title.ends_with(ELLIPSIS));
        assert_eq!(c.full_title, label, "完整标题必须原样留着给 title 属性");
        assert!(c.aria.starts_with(&label), "读屏拿全文，不是截断版");
    }

    #[test]
    fn labels_at_the_limit_are_untouched() {
        let label = "数".repeat(MAX_LABEL_CHARS);
        let (shown, cut) = truncate_label(&label);
        assert!(!cut);
        assert_eq!(shown, label);
        let over = "数".repeat(MAX_LABEL_CHARS + 1);
        let (shown, cut) = truncate_label(&over);
        assert!(cut);
        assert_eq!(shown.chars().count(), MAX_LABEL_CHARS, "截断后不许超长");
    }

    #[test]
    fn truncation_never_splits_a_multibyte_char() {
        let label = "🦀".repeat(MAX_LABEL_CHARS + 3);
        let (shown, cut) = truncate_label(&label);
        assert!(cut);
        assert_eq!(
            shown.chars().filter(|c| *c == '🦀').count(),
            MAX_LABEL_CHARS - 1
        );
    }

    #[test]
    fn share_is_none_when_the_denominator_is_zero() {
        assert_eq!(share(0, 0), None);
        assert_eq!(share(1, 8).as_deref(), Some("占 12.5%"));
        assert_eq!(share(8, 8).as_deref(), Some("占 100.0%"));
    }

    #[test]
    fn unit_keeps_one_space_between_number_and_word() {
        assert_eq!(with_unit(400, "天"), "400 天");
        assert_eq!(with_unit(0, "个"), "0 个");
    }

    #[test]
    fn detail_is_part_of_the_readable_sentence() {
        let detail = share(3, 24);
        let c = content("省卫健委", "3", detail.as_deref()).expect("有数据");
        assert_eq!(c.detail.as_deref(), Some("占 12.5%"));
        assert_eq!(c.aria, "省卫健委：3，占 12.5%");
        assert_eq!(content("省卫健委", "3", Some(" ")).unwrap().detail, None);
    }

    fn bounds() -> Size {
        Size { w: 320.0, h: 200.0 }
    }

    fn tip() -> Size {
        Size { w: 160.0, h: 56.0 }
    }

    fn anchor(x: f64, y: f64) -> Point {
        Point { x, y }
    }

    #[test]
    fn center_places_below_right_without_flipping() {
        let p = place(anchor(80.0, 60.0), tip(), bounds());
        assert_eq!((p.left, p.top), (90, 70));
        assert!(!p.flip_x && !p.flip_y);
    }

    #[test]
    fn right_edge_flips_to_the_left_and_stays_inside() {
        let p = place(anchor(300.0, 60.0), tip(), bounds());
        assert!(p.flip_x, "右侧放不下必须翻到左边");
        assert!(
            p.left + 160 <= 320 - EDGE_GAP as i32,
            "翻完还得在容器里：{p:?}"
        );
        assert!(p.left >= EDGE_GAP as i32);
    }

    #[test]
    fn bottom_edge_flips_up_and_stays_inside() {
        let p = place(anchor(80.0, 190.0), tip(), bounds());
        assert!(p.flip_y, "底部放不下必须翻到上面");
        assert!(
            p.top + 56 <= 200 - EDGE_GAP as i32,
            "翻完还得在容器里：{p:?}"
        );
        assert!(p.top >= EDGE_GAP as i32);
    }

    #[test]
    fn corner_flips_both_axes() {
        let p = place(anchor(315.0, 195.0), tip(), bounds());
        assert!(p.flip_x && p.flip_y, "{p:?}");
        assert!(p.left + 160 <= 320 - EDGE_GAP as i32);
        assert!(p.top + 56 <= 200 - EDGE_GAP as i32);
    }

    #[test]
    fn no_room_on_either_side_clamps_instead_of_overflowing() {
        let tiny = Size { w: 120.0, h: 60.0 };
        let p = place(anchor(60.0, 30.0), tip(), tiny);
        assert_eq!((p.left, p.top), (EDGE_GAP as i32, EDGE_GAP as i32));
        assert!(
            p.left + 160 > 120,
            "容器本身比提示框窄，允许超出，但起点在边距上"
        );
    }

    #[test]
    fn anchors_outside_the_container_are_clamped_back() {
        let p = place(anchor(-40.0, -40.0), tip(), bounds());
        assert_eq!((p.left, p.top), (EDGE_GAP as i32, EDGE_GAP as i32));
        let far = place(anchor(9_999.0, 9_999.0), tip(), bounds());
        assert!(far.left + 160 <= 320 - EDGE_GAP as i32);
        assert!(far.top + 56 <= 200 - EDGE_GAP as i32);
    }

    #[test]
    fn nan_anchor_lands_on_the_margin_instead_of_panicking() {
        let p = place(anchor(f64::NAN, f64::INFINITY), tip(), bounds());
        assert_eq!((p.left, p.top), (EDGE_GAP as i32, EDGE_GAP as i32));
    }

    #[test]
    fn close_keys_are_equivalent_for_mouse_and_keyboard_except_leave() {
        assert!(closes_on(Close::Escape, false));
        assert!(closes_on(Close::Escape, true), "长按中也得能被 Esc 关掉");
        assert!(closes_on(Close::FocusOut, true), "焦点移出优先于长按");
        assert!(!closes_on(Close::PointerLeave, true), "长按松手不能关");
        assert!(closes_on(Close::PointerLeave, false));
    }
}
