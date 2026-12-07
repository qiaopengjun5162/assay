//! 迷你折线的纯坐标逻辑与一句趋势话术。
//!
//! 坐标本身**不在这里算**：分段（缺测断线）、退化区间与内边全部沿用
//! [`crate::charts::line`] 那一份实现。缩略图和大图必须对同一列数给出同一个走向，
//! 各自算一遍之后先是宽高比例对不上，接着就是一处把缺测补成 0、另一处不肯补。
//!
//! 这里只剩两件事：把 `f64` 列转成「可缺测」的列，再给趋势写一句话。
//! 刻意不依赖 DOM / SVG 类型，native 下可单测。

use crate::charts::line::{self, Area};

/// 把浮点列转成可缺测列：非有限值一律算缺测，不给一个假坐标。
fn optional(values: &[f64]) -> Vec<Option<f64>> {
    values.iter().map(|v| v.is_finite().then_some(*v)).collect()
}

/// 一串数映射成 SVG 路径（`M x y L x y …`），画在 `w × h` 的框里，四周留 `pad`。
///
/// 规则由共用分段函数决定：
/// - 空数组 → 空串（不画，也不返回一个假的空路径）；
/// - 一个点 → 一个点（`M x y`），落在框心，由调用方决定要不要画成圆点；
/// - 全等 → 水平线走在中间（最大最小相等时不会被钉到顶上）；
/// - NaN / ±∞ → 断开，不连成一段穿越缺口的直线。
pub fn path(values: &[f64], w: f64, h: f64, pad: f64) -> String {
    line::path(&optional(values), Area::new(w, h, pad))
}

/// 已经带缺测（`None`）的列，直接走共用分段。
pub fn path_gaps(values: &[Option<f64>], w: f64, h: f64, pad: f64) -> String {
    line::path(values, Area::new(w, h, pad))
}

/// 与 [`path`] 同一套坐标，单独暴露给「要不要画点」的调用方。
///
/// 缺测的位置不占返回项——画点的人拿到的每一项都是真值。横向位置仍按原下标算，
/// 所以中间缺一段不会把后半段挤到左边。
pub fn points(values: &[f64], w: f64, h: f64, pad: f64) -> Vec<(f64, f64)> {
    line::runs(&optional(values), Area::new(w, h, pad))
        .into_iter()
        .flat_map(|run| run.anchors.into_iter().map(|a| (a.x, a.y)))
        .collect()
}

/// 与上一点相比的变化，给人看的一句话。`None` 表示「只有一个点，没得比」。
pub fn trend(current: f64, previous: f64, unit: &str) -> String {
    let d = current - previous;
    if d.abs() < 1e-9 {
        return format!("与上次持平（{}{unit}）", fmt(current));
    }
    let word = if d > 0.0 { "上升" } else { "下降" };
    format!("较上次{word} {}{unit}", fmt(d.abs()))
}

/// 两位小数足够：SVG 里再多位只是把产物撑大。
fn fmt(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

// 视图侧已经在用 `path` / `points` / `trend`；带缺测的入口要等 board 换成
// `history_series` 的缺测列，先用编译期引用标成「已用」（同 charts/line.rs）。
#[cfg(not(test))]
const _: () = {
    let _ = optional;
    let _ = path_gaps;
    let _ = path;
    let _ = points;
    let _ = trend;
    let _ = fmt;
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::charts::line;

    #[test]
    fn empty_series_draws_nothing() {
        assert_eq!(path(&[], 100.0, 30.0, 4.0), "");
        assert!(points(&[], 100.0, 30.0, 4.0).is_empty());
    }

    /// 一个点落在框心：贴左边界的话，孤点看起来像「线从这里开始」，
    /// 而它其实只是一次记录。
    #[test]
    fn single_point_sits_in_the_middle() {
        let p = points(&[5.0], 100.0, 30.0, 4.0);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].0, 50.0, "只有一个点时横向居中");
        assert!(path(&[5.0], 100.0, 30.0, 4.0).starts_with("M "));
    }

    #[test]
    fn two_points_reach_both_edges() {
        let p = points(&[0.0, 10.0], 100.0, 30.0, 4.0);
        assert_eq!(p[0].0, 4.0);
        assert_eq!(p[1].0, 96.0);
        // 值小在下、值大在上
        assert!(p[0].1 > p[1].1, "0 应当在 10 的下方");
    }

    #[test]
    fn flat_series_sits_in_the_middle_not_at_top() {
        let p = points(&[7.0, 7.0, 7.0], 100.0, 30.0, 4.0);
        let mid = 4.0 + (30.0 - 8.0) / 2.0;
        for (_, y) in p {
            assert!((y - mid).abs() < 1e-9, "平线走中间：{y} vs {mid}");
        }
    }

    #[test]
    fn path_uses_m_then_l_and_has_no_empty_numbers() {
        let d = path(&[1.0, 2.0, 3.0], 100.0, 30.0, 4.0);
        assert!(d.starts_with("M "), "{d}");
        assert_eq!(d.matches('M').count(), 1);
        assert_eq!(d.matches('L').count(), 2);
        assert!(!d.contains("NaN") && !d.contains("inf"), "{d}");
    }

    /// 验收点：与主图共用同一套分段。同一组输入从两条入口进去，路径必须逐字相同。
    #[test]
    fn geometry_is_the_same_function_as_the_main_chart() {
        let values = vec![1.0, f64::NAN, 3.0, 4.0, f64::INFINITY, 6.0];
        let opts: Vec<Option<f64>> = vec![Some(1.0), None, Some(3.0), Some(4.0), None, Some(6.0)];
        let area = line::Area::new(120.0, 30.0, 4.0);
        assert_eq!(path(&values, 120.0, 30.0, 4.0), line::path(&opts, area));
        assert_eq!(
            path(&values, 120.0, 30.0, 4.0),
            path_gaps(&opts, 120.0, 30.0, 4.0)
        );
    }

    /// 缺测处断开：三笔 `M`，两段之间没有 `L` 直接跨过去。
    #[test]
    fn gaps_break_the_path() {
        let d = path_gaps(&[Some(1.0), None, Some(3.0), Some(4.0)], 100.0, 30.0, 4.0);
        assert_eq!(d.matches('M').count(), 2, "{d}");
        assert_eq!(d.matches('L').count(), 1, "{d}");
        assert!(!d.contains("NaN"), "{d}");
    }

    #[test]
    fn numbers_are_trimmed() {
        assert_eq!(fmt(4.0), "4");
        assert_eq!(fmt(4.50), "4.5");
        assert_eq!(fmt(4.567), "4.57");
    }

    #[test]
    fn trend_words() {
        assert_eq!(trend(12.0, 10.0, " 个"), "较上次上升 2 个");
        assert_eq!(trend(8.0, 10.0, " 个"), "较上次下降 2 个");
        assert_eq!(trend(10.0, 10.0, " 个"), "与上次持平（10 个）");
    }
}
