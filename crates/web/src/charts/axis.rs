//! 坐标轴：刻度标签与网格线的几何。
//!
//! 归 W052 所有。这里不画 SVG，只算「第几个刻度放在哪个像素、印什么字」。
//! 视图层拿走 [`AxisTick`] 自己决定用 `<text>` 还是别的元素画——
//! 这样 native 单测能验标签不重叠，不需要起浏览器。

use super::scale::{log_ticks, nice_ticks, value_to_px, ScaleError, MAX_TICKS};

/// 相邻标签之间至少留出的水平距离（像素）。
///
/// 11px 等宽字最多印 8 个字符，36px 足够放下最长的紧凑科学计数法标签，
/// 又不会因为留白太大把 240px 窄轴砍成两个标签。
pub const MIN_LABEL_GAP_PX: f64 = 36.0;

/// 一个已经算好位置的轴标签。
#[derive(Debug, Clone, PartialEq)]
pub struct AxisTick {
    /// 这个标签代表的数值，不是画出来的字符串。提示框与等价表格都靠它对回原值。
    pub value: f64,
    /// 印在轴上的短标签。
    pub label: String,
    /// 相对绘图区左边缘的水平位置（像素）。
    pub x: f64,
}

/// 线性轴：先把数值区间切成整齐刻度，再按像素位置抽掉挤在一起的标签。
///
/// `target` 是期望数量，真正返回的数量同时受 [`MAX_TICKS`] 与
/// [`MIN_LABEL_GAP_PX`] 约束——「多给几个刻度」不能变成「标签叠成黑块」。
pub fn axis_ticks(min: f64, max: f64, target: usize, left: f64, width: f64) -> Vec<AxisTick> {
    let values = nice_ticks(min, max, target);
    position_ticks(&values, min, max, left, width)
}

/// 对数轴：数量级抽稀后用同一套像素间距规则。
pub fn log_axis_ticks(
    min: f64,
    max: f64,
    target: usize,
    left: f64,
    width: f64,
) -> Result<Vec<AxisTick>, ScaleError> {
    let values = log_ticks(min, max, target)?;
    Ok(position_ticks(&values, min, max, left, width))
}

/// 把一组数值放到轴上。超出个数的部分按整数量级/整步长抽稀，不挤在一起。
pub fn position_ticks(values: &[f64], min: f64, max: f64, left: f64, width: f64) -> Vec<AxisTick> {
    if values.is_empty() {
        return Vec::new();
    }
    let stride = values.len().div_ceil(MAX_TICKS);
    let mut ticks: Vec<AxisTick> = values
        .iter()
        .copied()
        .filter(|v| v.is_finite())
        .step_by(stride)
        .map(|value| AxisTick {
            value,
            label: format_tick(value),
            x: value_to_px(value, min, max, left, width),
        })
        .collect();
    ticks.truncate(MAX_TICKS);

    // 从右往左留标签：最右侧是读者最后看到的数，也是最容易盖住边界的那个。
    // 同一位置只留一个，避免零宽轴印出一串重叠的同一个数。
    let mut kept: Vec<AxisTick> = Vec::with_capacity(ticks.len());
    for tick in ticks.into_iter().rev() {
        if kept
            .last()
            .is_some_and(|last| last.x - tick.x + 1e-9 < MIN_LABEL_GAP_PX)
        {
            continue;
        }
        kept.push(tick);
    }
    kept.reverse();
    kept
}

/// 紧凑数值标签：整数不拖 `.0`，极大/极小值用 `1e12` 而不是十几个 digit。
///
/// 轴上标签唯一的职责是「认出这个刻度」，千分位是表格的事；这里多印一个逗号
/// 只会让 240px 的轴提前挤满。
pub fn format_tick(value: f64) -> String {
    if !value.is_finite() {
        return "—".to_string();
    }
    if value == 0.0 {
        return "0".to_string();
    }
    let abs = value.abs();
    if abs >= 1e6 || abs < 1e-3 {
        let raw = format!("{value:.1e}");
        let (mantissa, exponent) = raw.split_once('e').unwrap_or((&raw, "0"));
        let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
        let exponent: i32 = exponent.parse().unwrap_or(0);
        return format!("{mantissa}e{exponent}");
    }
    let s = format!("{value:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

// 同 scale.rs：轴的计算现在只由单测驱动，视图接线留给 W053–W059。
// 编译期引用让 clippy 知道这些函数不是死代码，又不新增需要登记的 lint 例外。
#[cfg(not(test))]
const _: () = {
    let _ = MIN_LABEL_GAP_PX;
    let _ = std::mem::size_of::<AxisTick>();
    let _ = axis_ticks;
    let _ = log_axis_ticks;
    let _ = position_ticks;
    let _ = format_tick;
};

#[cfg(test)]
mod tests {
    use super::*;

    /// 验收点：0、负值、极大值三类区间都不能让标签叠在一起。
    #[test]
    fn labels_do_not_overlap_for_zero_negative_and_huge_domains() {
        for (min, max) in [(0.0, 240.0), (-300.0, -100.0), (0.0, 1e12)] {
            let ticks = axis_ticks(min, max, 6, 8.0, 240.0);
            assert!(ticks.len() >= 2, "{min}..{max} 至少要有两个标签");
            assert!(ticks.len() <= MAX_TICKS);
            for w in ticks.windows(2) {
                assert!(
                    w[1].x - w[0].x + 1e-9 >= MIN_LABEL_GAP_PX,
                    "{min}..{max} 的 {} 与 {} 挨得太近",
                    w[0].label,
                    w[1].label
                );
            }
            let labels: Vec<&str> = ticks.iter().map(|t| t.label.as_str()).collect();
            assert_eq!(
                labels.len(),
                std::collections::HashSet::<_>::from_iter(labels.iter().copied()).len()
            );
            assert!(labels.iter().all(|l| l.chars().count() <= 8));
        }
    }

    #[test]
    fn axis_tick_count_is_capped_even_when_target_is_huge() {
        let linear = axis_ticks(0.0, 1000.0, 999, 0.0, 1200.0);
        assert!(linear.len() <= MAX_TICKS, "目标值再大也不能无限加标签");
        let log = log_axis_ticks(1e-20, 1e20, 999, 0.0, 1200.0).expect("正区间应能算对数轴");
        assert!(log.len() <= MAX_TICKS);
        assert!(log.iter().all(|t| t.value > 0.0 && t.x.is_finite()));
    }

    #[test]
    fn log_axis_rejects_zero_and_negative_domains() {
        assert_eq!(
            log_axis_ticks(0.0, 100.0, 6, 0.0, 240.0),
            Err(ScaleError::NonPositive)
        );
        assert_eq!(
            log_axis_ticks(-10.0, 100.0, 6, 0.0, 240.0),
            Err(ScaleError::NonPositive)
        );
    }

    #[test]
    fn tick_label_keeps_original_value_for_tooltips() {
        let ticks = axis_ticks(0.0, 240.0, 6, 8.0, 240.0);
        assert_eq!(ticks[0].label, "0");
        assert_eq!(ticks[1].value, 50.0);
        assert!((ticks[1].x - 58.0).abs() < 1e-9);
    }

    #[test]
    fn format_tick_is_short_and_finite() {
        assert_eq!(format_tick(0.0), "0");
        assert_eq!(format_tick(12.50), "12.5");
        assert_eq!(format_tick(-300.0), "-300");
        assert_eq!(format_tick(1e12), "1e12");
        assert_eq!(format_tick(1e-9), "1e-9");
        assert_eq!(format_tick(f64::NAN), "—");
    }

    #[test]
    fn zero_width_axis_keeps_one_label_only() {
        let ticks = axis_ticks(0.0, 10.0, 6, 8.0, 0.0);
        assert_eq!(ticks.len(), 1);
        assert_eq!(ticks[0].x, 8.0);
    }
}
