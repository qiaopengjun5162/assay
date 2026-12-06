//! 图表坐标的纯计算。刻意不依赖 DOM / Leptos，native 下可单测——
//! 图的坐标算错了不会报错，只会让人读到一张好看但说谎的图。
//!
//! 这里只做「数据 → 几何」，不碰颜色、文案、SVG 元素。视图层拿到坐标自己去画，
//! 这样同一套计算既能被单测钉住，也不会被 wasm 特有的 API 绑住。

pub mod a11y;
pub mod axis;
pub mod bars;
pub mod donut;
pub mod heatmap;
pub mod histogram;
pub mod line;
pub mod scale;
pub mod scatter;
pub mod tooltip;
pub mod waterfall;

use crate::model::HistoryPoint;

/// 一条带标签的数据，按值排序后画条形图。
#[derive(Debug, Clone, PartialEq)]
pub struct Bar {
    pub label: String,
    pub value: u64,
}

/// 把键值映射成按值降序的条形数据，最多取 `limit` 条。
///
/// 排序用 `(值降序, 标签升序)`：值相同的时候按标签定序，
/// 否则两个平台谁排前面会随 HashMap 迭代顺序抖动，图每次刷新长得不一样。
pub fn top_bars<K: AsRef<str>>(items: &[(K, u64)], limit: usize) -> Vec<Bar> {
    let mut bars: Vec<Bar> = items
        .iter()
        .map(|(k, v)| Bar {
            label: k.as_ref().to_string(),
            value: *v,
        })
        .collect();
    bars.sort_by(|a, b| b.value.cmp(&a.value).then(a.label.cmp(&b.label)));
    bars.truncate(limit);
    bars
}

/// 一组百分比扇区，按给定顺序画环形图（顺序由调用方定，保证图例稳定）。
#[derive(Debug, Clone, PartialEq)]
pub struct Slice {
    pub label: String,
    pub value: u64,
    pub pct: f64,
}

/// 把一组计数算成百分比扇区。分母为 0 时全部百分比为 0，不返回假比例。
///
/// 百分比保留一位小数用于图例；累积角度用原始计数算，避免逐段四舍五入后
/// 最后一段合不上 360°。
pub fn slices(items: &[(String, u64)]) -> Vec<Slice> {
    let total: u64 = items.iter().map(|(_, v)| *v).sum();
    items
        .iter()
        .map(|(label, value)| Slice {
            label: label.clone(),
            value: *value,
            pct: if total > 0 {
                (*value as f64 / total as f64) * 100.0
            } else {
                0.0
            },
        })
        .collect()
}

/// 环形图一段弧的 SVG path。圆心 (cx, cy)，外半径 r_out、内半径 r_in。
///
/// 角度从 12 点开始顺时针。整圈（start==end）画两个半圆而不是一个退化的弧，
/// 否则 SVG 会把它当空路径；零长度段返回空串，调用方跳过即可。
pub fn donut_arc(cx: f64, cy: f64, r_out: f64, r_in: f64, start: f64, end: f64) -> String {
    if end <= start || r_out <= 0.0 || r_in <= 0.0 || r_in >= r_out {
        return String::new();
    }
    let sweep = end - start;
    if sweep >= 360.0 - 1e-9 {
        // 整圈：两个半圆拼出带孔的圆环
        return format!(
            "M {cx} {cy_out_top} A {r_out} {r_out} 0 1 1 {cx} {cy_out_bottom} \
             A {r_out} {r_out} 0 1 1 {cx} {cy_out_top} Z \
             M {cx} {cy_in_top} A {r_in} {r_in} 0 1 0 {cx} {cy_in_bottom} \
             A {r_in} {r_in} 0 1 0 {cx} {cy_in_top} Z",
            cy_out_top = fmt(cy - r_out),
            cy_out_bottom = fmt(cy + r_out),
            cy_in_top = fmt(cy - r_in),
            cy_in_bottom = fmt(cy + r_in),
        );
    }
    let (x1, y1) = polar(cx, cy, r_out, start);
    let (x2, y2) = polar(cx, cy, r_out, end);
    let (x3, y3) = polar(cx, cy, r_in, end);
    let (x4, y4) = polar(cx, cy, r_in, start);
    let large = if sweep > 180.0 { 1 } else { 0 };
    format!(
        "M {x1} {y1} A {r_out} {r_out} 0 {large} 1 {x2} {y2} \
         L {x3} {y3} A {r_in} {r_in} 0 {large} 0 {x4} {y4} Z"
    )
}

/// 角度（度，从 12 点顺时针）转笛卡尔坐标。
fn polar(cx: f64, cy: f64, r: f64, deg: f64) -> (String, String) {
    let rad = (deg - 90.0) * std::f64::consts::PI / 180.0;
    (fmt(cx + r * rad.cos()), fmt(cy + r * rad.sin()))
}

/// 每段的累积角度，给环形图逐段调用 [`donut_arc`]。
///
/// 最后一段直接补到 360.0，消除浮点累积误差造成的缝。
pub fn arc_bounds(slices: &[Slice]) -> Vec<(f64, f64)> {
    let total: f64 = slices.iter().map(|s| s.value as f64).sum();
    if total <= 0.0 {
        return vec![(0.0, 0.0); slices.len()];
    }
    let mut acc = 0.0;
    let mut out = Vec::with_capacity(slices.len());
    for (i, s) in slices.iter().enumerate() {
        let start = acc;
        acc += s.value as f64 / total * 360.0;
        let end = if i + 1 == slices.len() { 360.0 } else { acc };
        out.push((start, end));
    }
    out
}

/// 直方图分桶：按固定宽度把值分到 `[0,w),[w,2w)…`，最后一桶标 `≥上限`。
///
/// 只统计 `Some` 且非负的值；缺失值单独计数，绝不补 0 混进分布——
/// 「不知道」画成 0 会让人以为这批数据很新。
pub fn histogram(values: &[Option<i64>], width: i64, buckets: usize) -> Vec<Bar> {
    let mut counts = vec![0u64; buckets + 1];
    let mut missing = 0u64;
    for v in values {
        match v {
            Some(n) if *n >= 0 => {
                let idx = (*n / width).min(buckets as i64) as usize;
                counts[idx] += 1;
            }
            Some(_) | None => missing += 1,
        }
    }
    let mut out: Vec<Bar> = counts
        .into_iter()
        .enumerate()
        .map(|(i, value)| {
            let label = if i == buckets {
                format!("≥{} 天", width * buckets as i64)
            } else {
                format!("{}–{} 天", width * i as i64, width * (i + 1) as i64 - 1)
            };
            Bar { label, value }
        })
        .collect();
    if missing > 0 {
        out.push(Bar {
            label: "无日期".to_string(),
            value: missing,
        });
    }
    out
}

/// 条形占轨道的百分比：最大值映射到 100，0 映射到 0。整批全是 0 时全 0。
///
/// 只给百分比，不给像素：轨道多宽由 CSS 决定，先换算成像素再去量轨道，
/// 等于把布局知识搬进视图层。目前三张条形图（不一致分类 / 部门停更 / 滞后分布）
/// 全部横向，写进 `width: {pct}%` 即可。
pub fn bar_pct(value: u64, max_value: u64) -> f64 {
    if max_value == 0 {
        0.0
    } else {
        value as f64 / max_value as f64 * 100.0
    }
}

/// 历史曲线里的一条指标线。
#[derive(Debug, Clone, PartialEq)]
pub struct Series {
    /// 图例文字
    pub label: &'static str,
    /// 变化量单位（`" 个百分点"` / `" 个"`）
    pub unit: &'static str,
    /// 是否按百分比展示（`lag_over90 / audited`）
    pub ratio: bool,
    /// 逐次跑批的值，顺序与 `history` 一致
    pub values: Vec<f64>,
}

/// 把历史点折成三条指标线：超 90 天未更新（占比）、声明列数不符（计数）、整列全空（计数）。
///
/// 这段原来写在 `board.rs` 的视图闭包里，**没被任何测试盯着**——而它最容易悄悄说谎的
/// 地方正是那个分母：`lag_over90 / audited`，`audited == 0` 时要么除零、要么被写成
/// 0%，后者在图上表现为「这一周完全没有滞后数据」，与「没跑批」长得一模一样。
///
/// 只喂原始计数，不喂问题分：分数随权重变，混进曲线等于把两把尺子画在同一张图上。
pub fn history_series(points: &[HistoryPoint]) -> Vec<Series> {
    let lag: Vec<f64> = points
        .iter()
        .map(|p| {
            if p.audited > 0 {
                p.lag_over90 as f64 / p.audited as f64 * 100.0
            } else {
                0.0
            }
        })
        .collect();
    vec![
        Series {
            label: "超过 90 天未更新",
            unit: " 个百分点",
            ratio: true,
            values: lag,
        },
        Series {
            label: "声明列数与实际不符",
            unit: " 个",
            ratio: false,
            values: points.iter().map(|p| p.mismatch as f64).collect(),
        },
        Series {
            label: "存在整列全空",
            unit: " 个",
            ratio: false,
            values: points.iter().map(|p| p.all_empty as f64).collect(),
        },
    ]
}

fn fmt(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn top_bars_sort_by_value_then_label() {
        let items = [("b", 5u64), ("a", 5), ("c", 9)];
        let bars = top_bars(&items, 2);
        assert_eq!(bars[0].label, "c");
        assert_eq!(bars[1].label, "a", "同值时按标签升序，结果稳定");
        assert_eq!(bars.len(), 2);
    }

    #[test]
    fn empty_items_produce_no_bars() {
        let empty: [(&str, u64); 0] = [];
        assert!(top_bars(&empty, 10).is_empty());
        assert!(slices(&[]).is_empty());
    }

    #[test]
    fn slices_sum_to_100_and_handle_zero_total() {
        let ss = slices(&[("A".into(), 1), ("B".into(), 3)]);
        assert!((ss[0].pct - 25.0).abs() < 1e-9);
        assert!((ss[1].pct - 75.0).abs() < 1e-9);
        let zero = slices(&[("A".into(), 0), ("B".into(), 0)]);
        assert!(zero.iter().all(|s| s.pct == 0.0));
    }

    #[test]
    fn arc_bounds_cover_full_circle_without_gaps() {
        let ss = slices(&[("A".into(), 1), ("B".into(), 2), ("C".into(), 3)]);
        let bounds = arc_bounds(&ss);
        assert_eq!(bounds.len(), 3);
        assert_eq!(bounds[0].0, 0.0);
        assert!((bounds[0].1 - 60.0).abs() < 1e-9);
        assert!((bounds[2].1 - 360.0).abs() < 1e-9, "末段补到 360 消除缝");
    }

    #[test]
    fn donut_arc_rejects_zero_and_full_circle_draws_ring() {
        assert_eq!(donut_arc(50.0, 50.0, 40.0, 25.0, 0.0, 0.0), "");
        let full = donut_arc(50.0, 50.0, 40.0, 25.0, 0.0, 360.0);
        assert!(full.starts_with("M "));
        assert!(full.contains("A 40 40"), "整圈用两个半圆，不是退化弧");
    }

    #[test]
    fn donut_arc_small_sweep_is_not_large_arc() {
        let arc = donut_arc(50.0, 50.0, 40.0, 25.0, 0.0, 30.0);
        assert!(arc.contains("0 1"), "小于 180 度不能用 large-arc 标记");
        assert!(!arc.contains("NaN") && !arc.contains("inf"));
    }

    #[test]
    fn histogram_buckets_and_missing_are_separate() {
        let vals = [Some(0), Some(29), Some(30), Some(120), None, Some(-1)];
        let bars = histogram(&vals, 30, 4);
        assert_eq!(bars[0].value, 2, "0–29 天两例");
        assert_eq!(bars[1].value, 1, "30–59 天一例");
        assert_eq!(bars[4].value, 1, "≥120 天一例");
        let last = bars.last().unwrap();
        assert_eq!(last.label, "无日期");
        assert_eq!(last.value, 2, "缺失与负数一起单列，不混进 0 天");
    }

    #[test]
    fn bar_pct_is_max_scaled_and_all_zero_stays_flat() {
        assert_eq!(bar_pct(5, 0), 0.0, "整批为 0 时不画长度，而不是画满");
        assert_eq!(bar_pct(10, 10), 100.0);
        assert_eq!(bar_pct(0, 10), 0.0);
        assert_eq!(bar_pct(5, 10), 50.0);
    }

    fn point(date: &str, audited: u64, lag: u64, mismatch: u64, all_empty: u64) -> HistoryPoint {
        HistoryPoint {
            date: date.to_string(),
            audited,
            lag_over90: lag,
            mismatch,
            all_empty,
            ..Default::default()
        }
    }

    /// 两条以上跑批才画线：两个点的路径必须横跨左右边界，且高值在上。
    #[test]
    fn history_series_two_points_reach_both_edges() {
        let pts = [
            point("2026-11-14", 100, 10, 3, 1),
            point("2026-11-21", 200, 40, 5, 2),
        ];
        let series = history_series(&pts);
        assert_eq!(series.len(), 3, "三条指标线，少一条图就少一段话");
        let lag = &series[0];
        assert_eq!(lag.values, vec![10.0, 20.0], "10/100 与 40/200 都是 10%");

        let d = crate::spark::path(&lag.values, 240.0, 44.0, 4.0);
        let xy: Vec<&str> = d.split_whitespace().collect();
        assert_eq!(xy[0], "M", "第一个点的命令字：{d}");
        assert_eq!(xy[1], "4", "第一个点贴左边界");
        assert_eq!(xy[3], "L", "两点之间用线段连：{d}");
        let second_x: f64 = xy[4].parse().expect("横坐标要是数字");
        assert!(
            (second_x - 236.0).abs() < 1e-9,
            "第二个点贴右边界：{second_x}"
        );
    }

    /// 单点不画线（单点连不成趋势），但三组值都要在，视图层据此改说「已记下第一条」。
    #[test]
    fn history_series_single_point_is_one_value_per_series() {
        let pts = [point("2026-11-14", 500, 120, 7, 9)];
        let series = history_series(&pts);
        for s in &series {
            assert_eq!(s.values.len(), 1, "{} 的值个数应与跑批次数一致", s.label);
            assert!(s.values[0].is_finite(), "{} 算出了 NaN/inf", s.label);
        }
        assert!((series[0].values[0] - 24.0).abs() < 1e-9, "120/500 = 24%");
    }

    /// 没跑批就没有线——返回三条空线而不是空 Vec：
    /// 视图层需要知道「有哪三条指标」，只是没有值可画。
    #[test]
    fn history_series_empty_has_no_values() {
        let series = history_series(&[]);
        assert_eq!(series.len(), 3);
        assert!(series.iter().all(|s| s.values.is_empty()));
    }

    /// `audited == 0` 是「这一批没体检到任何条目」，不是「滞后率为 0%」。
    ///
    /// 除零会得到 NaN（SVG 路径里变成 `NaN`，整条线不画），写成 0% 又会被读成
    /// 「这周没有滞后的数据」。这里选 0 但必须有测试说清这是折中：
    /// 曲线上它和真实的 0% 长得一样，所以**不可审计的批次根本不该进历史**
    /// （`history::Point` 的必填字段已经挡了一道）。
    #[test]
    fn history_series_zero_audited_is_not_nan() {
        let pts = [
            point("2026-11-14", 0, 0, 0, 0),
            point("2026-11-21", 100, 10, 1, 1),
        ];
        let lag = &history_series(&pts)[0];
        assert_eq!(lag.values[0], 0.0);
        assert!(lag.values.iter().all(|v| v.is_finite()));
        let d = crate::spark::path(&lag.values, 240.0, 44.0, 4.0);
        assert!(!d.contains("NaN") && !d.contains("inf"), "{d}");
    }
}
