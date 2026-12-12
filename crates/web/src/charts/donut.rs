//! 环形图：问题构成占比与图例过滤。
//!
//! 归 W054 所有。百分比、弧路径、累积角度在 `charts/mod.rs`（[`slices`] /
//! [`donut_arc`] / [`arc_bounds`]）里已经算过一遍，这里**不重写几何**，只补
//! 「图例状态 → 可见扇区」这一层：哪些段被点掉、剩下的段怎样重新铺满一整圈。
//! 纯函数、不碰 DOM——图例按钮由视图层画，点击只回传一个下标。
//!
//! 三条约束：
//!
//! - **颜色槽位跟原始下标绑死**：隐藏第二段不能让第三段换颜色。读者点一下图例，
//!   整张图重新配色，就认不出刚才看的是哪一块了。
//! - **隐藏后剩余的段仍要首尾相接铺满 360°**：缝隙靠对可见段重算
//!   [`arc_bounds`] 消除，不是把被隐藏那段的角度留空。
//! - **全部隐藏是空环，不是整圈**：一个扇区都没有时画满一圈，会被读成「一类占满」。
//!
//! 零总量（全是 0）同样返回空环：比例没有分母，画出来的任何扇形都是编的。

use super::{arc_bounds, donut_arc, slices, Slice};

/// 扇区颜色槽位数：前五个是同一色相的明度阶梯，第六个是中性灰（只给「其他」）。
///
/// 与 `donut.css` 的 `.s1..s6` 对齐。
pub const SLOT_COUNT: usize = 6;

/// 空标签的兜底名称。图例与提示框都不能只剩一个色块。
pub const UNNAMED: &str = "未分类";

/// 原始下标对应的颜色槽位（1 基，直接拼成 `s{n}` 类名）。
///
/// 超出槽位数的下标**钉在最后一个槽位**，不循环回第一个：循环回去会让第 7 段
/// 与第 1 段同色，而这两段在环上隔着整整一圈，读者会以为它们是同一类。调用方
/// 应当先把尾部合并成「其他」（`views::dashboard` 就是这么做的），钉住只是保证
/// 「忘了合并」不会退化成同色。
pub fn slot_of(index: usize) -> usize {
    index.min(SLOT_COUNT - 1) + 1
}

/// 图例的一项。`hidden` 为真时扇区不画，但这一项仍留在图例里——否则点掉就再也点不回来。
#[derive(Debug, Clone, PartialEq)]
pub struct LegendItem {
    /// 原始下标，用来把点击回传给 [`Donut::toggle`]。
    pub index: usize,
    /// 颜色槽位，隐藏时不变。
    pub slot: usize,
    /// 可读名称，空标签已落回 [`UNNAMED`]。
    pub label: String,
    pub value: u64,
    /// 占**可见总量**的百分比，随隐藏状态重算。
    pub pct: f64,
    pub hidden: bool,
}

impl LegendItem {
    /// 图例右侧的百分比文案，固定一位小数。
    pub fn pct_text(&self) -> String {
        format!("{:.1}%", self.pct)
    }
}

/// 一段已经算好几何、可以直接画进 SVG 的扇区。
#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    /// 原始下标，与图例一一对应。
    pub index: usize,
    /// 颜色槽位，隐藏别的段时不移动。
    pub slot: usize,
    /// 可读名称（空标签已兜底）。
    pub label: String,
    pub value: u64,
    /// 占可见总量的百分比。
    pub pct: f64,
    /// 起始角度（度，12 点顺时针）。
    pub start: f64,
    /// 结束角度（度）。
    pub end: f64,
    /// 已渲染的弧路径；整圈是两个半圆拼成的环。
    pub path: String,
}

impl Segment {
    /// 给 `aria-label` 用的一句话：名称、计数、百分比缺一不可。
    pub fn describe(&self) -> String {
        format!("{}：{} 个，{:.1}%", self.label, self.value, self.pct)
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Row {
    label: String,
    value: u64,
    hidden: bool,
}

/// 环形图状态：数据 + 哪些段被图例点掉了。
///
/// 状态只有「隐藏了谁」，可见段、百分比与角度都是每次现算的派生量——
/// 把角度存起来，隐藏一段之后就得记得同步，迟早漏一处。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Donut {
    rows: Vec<Row>,
}

impl Donut {
    /// 从 `(名称, 计数)` 建图。顺序由调用方定，会原样进入图例。
    pub fn new(items: &[(String, u64)]) -> Self {
        Self {
            rows: items
                .iter()
                .map(|(label, value)| Row {
                    label: normalize_label(label),
                    value: *value,
                    hidden: false,
                })
                .collect(),
        }
    }

    /// 图例全貌（含被隐藏的项），百分比按可见总量现算。
    pub fn legend(&self) -> Vec<LegendItem> {
        let pcts = self.visible_pcts();
        self.rows
            .iter()
            .enumerate()
            .map(|(index, row)| LegendItem {
                index,
                slot: slot_of(index),
                label: row.label.clone(),
                value: row.value,
                pct: pcts.get(index).copied().unwrap_or(0.0),
                hidden: row.hidden,
            })
            .collect()
    }

    /// 切换第 `index` 段的可见性。越界返回 `false`，不建新状态。
    pub fn toggle(&mut self, index: usize) -> bool {
        match self.rows.get_mut(index) {
            Some(row) => {
                row.hidden = !row.hidden;
                true
            }
            None => false,
        }
    }

    /// 按名称切换（同名的一起切），返回命中的段数；没命中返回 0。
    ///
    /// 空名称按兜底名 [`UNNAMED`] 匹配，和图上印出来的字一致。
    pub fn toggle_label(&mut self, label: &str) -> usize {
        let want = normalize_label(label);
        let mut hits = 0;
        for row in self.rows.iter_mut().filter(|r| r.label == want) {
            row.hidden = !row.hidden;
            hits += 1;
        }
        hits
    }

    /// 全部隐藏。
    pub fn hide_all(&mut self) {
        self.rows.iter_mut().for_each(|row| row.hidden = true);
    }

    /// 全部恢复可见。
    pub fn show_all(&mut self) {
        self.rows.iter_mut().for_each(|row| row.hidden = false);
    }

    pub fn is_hidden(&self, index: usize) -> bool {
        self.rows.get(index).is_some_and(|row| row.hidden)
    }

    /// 可见段数。
    pub fn visible_count(&self) -> usize {
        self.rows.iter().filter(|row| !row.hidden).count()
    }

    /// 可见段的计数之和。
    pub fn visible_total(&self) -> u64 {
        self.visible_pairs().into_iter().map(|(_, (_, v))| v).sum()
    }

    /// 空环：一段可见的都没有，或可见的段全是 0。
    pub fn is_empty(&self) -> bool {
        self.visible_total() == 0
    }

    /// 可见段的弧，按原始顺序排列、首尾相接铺满 360°。
    ///
    /// 零长度段（计数为 0）没有可画的路径，不出现在结果里；它的名称仍在图例中。
    pub fn segments(&self, cx: f64, cy: f64, r_out: f64, r_in: f64) -> Vec<Segment> {
        let visible = self.visible_slices();
        let bounds = arc_bounds(
            &visible
                .iter()
                .map(|(_, slice)| slice.clone())
                .collect::<Vec<_>>(),
        );
        visible
            .iter()
            .zip(bounds)
            .filter_map(|((index, slice), (start, end))| {
                let path = donut_arc(cx, cy, r_out, r_in, start, end);
                (!path.is_empty()).then(|| Segment {
                    index: *index,
                    slot: slot_of(*index),
                    label: slice.label.clone(),
                    value: slice.value,
                    pct: slice.pct,
                    start,
                    end,
                    path,
                })
            })
            .collect()
    }

    fn visible_pairs(&self) -> Vec<(usize, (String, u64))> {
        self.rows
            .iter()
            .enumerate()
            .filter(|(_, row)| !row.hidden)
            .map(|(index, row)| (index, (row.label.clone(), row.value)))
            .collect()
    }

    /// 复用 [`slices`] 算百分比：分母是可见总量，隐藏一段别人就重新分摊。
    fn visible_slices(&self) -> Vec<(usize, Slice)> {
        let pairs = self.visible_pairs();
        let indexes: Vec<usize> = pairs.iter().map(|(index, _)| *index).collect();
        let items: Vec<(String, u64)> = pairs.into_iter().map(|(_, item)| item).collect();
        slices(&items)
            .into_iter()
            .zip(indexes)
            .map(|(slice, index)| (index, slice))
            .collect()
    }

    /// 每个原始下标当前的百分比（隐藏的为 0），供图例一次取齐。
    fn visible_pcts(&self) -> Vec<f64> {
        let mut pcts = vec![0.0; self.rows.len()];
        for (index, slice) in self.visible_slices() {
            pcts[index] = slice.pct;
        }
        pcts
    }
}

/// 标签去掉首尾空白，空的落回 [`UNNAMED`]。
fn normalize_label(label: &str) -> String {
    let trimmed = label.trim();
    if trimmed.is_empty() {
        UNNAMED.to_string()
    } else {
        trimmed.to_string()
    }
}

// 与 scale.rs / axis.rs 一样：这段现在只由单测驱动，视图接线在后续任务里。
// 编译期引用让 wasm 侧的 `-D warnings` 不把公开 API 当死代码。
#[cfg(not(test))]
const _: () = {
    let _ = SLOT_COUNT;
    let _ = UNNAMED;
    let _ = std::mem::size_of::<LegendItem>();
    let _ = std::mem::size_of::<Segment>();
    let _ = slot_of;
    let _ = Donut::new;
    let _ = Donut::legend;
    let _ = Donut::toggle;
    let _ = Donut::toggle_label;
    let _ = Donut::hide_all;
    let _ = Donut::show_all;
    let _ = Donut::is_hidden;
    let _ = Donut::visible_count;
    let _ = Donut::visible_total;
    let _ = Donut::is_empty;
    let _ = Donut::segments;
    let _ = LegendItem::pct_text;
    let _ = Segment::describe;
};

#[cfg(test)]
mod tests {
    use super::*;

    fn items() -> Vec<(String, u64)> {
        vec![
            ("每日".into(), 1),
            ("每周".into(), 2),
            ("每月".into(), 3),
            ("每年".into(), 4),
        ]
    }

    fn draw(donut: &Donut) -> Vec<Segment> {
        donut.segments(60.0, 60.0, 52.0, 36.0)
    }

    /// 一整圈 = 每段从上一段的终点起、到本段终点止，最后一段踩在 360°。
    fn assert_gap_free(segments: &[Segment]) {
        assert_eq!(segments[0].start, 0.0, "第一段必须从 12 点开始");
        for pair in segments.windows(2) {
            assert!(
                (pair[1].start - pair[0].end).abs() < 1e-9,
                "{} 的终点 {} 与 {} 的起点 {} 之间有空隙或重叠",
                pair[0].label,
                pair[0].end,
                pair[1].label,
                pair[1].start
            );
        }
        let last = segments.last().expect("至少一段");
        assert!(
            (last.end - 360.0).abs() < 1e-9,
            "末段必须补到 360°，否则整圈留缝：{}",
            last.end
        );
        for segment in segments {
            assert!(segment.end > segment.start, "零长度段不该生成路径");
            assert!(!segment.path.contains("NaN") && !segment.path.contains("inf"));
        }
    }

    /// 验收点：任意隐藏组合下，剩下的段都要首尾相接铺满一圈，不重叠。
    #[test]
    fn every_visible_subset_covers_the_circle_without_gaps() {
        let base = items();
        for mask in 1..(1usize << base.len()) {
            let mut donut = Donut::new(&base);
            for index in 0..base.len() {
                if mask & (1 << index) == 0 {
                    assert!(donut.toggle(index));
                }
            }
            let segments = draw(&donut);
            assert_eq!(
                segments.len(),
                mask.count_ones() as usize,
                "{mask:#b} 的可见段数不对"
            );
            assert_gap_free(&segments);
            let sweep: f64 = segments.iter().map(|s| s.end - s.start).sum();
            assert!((sweep - 360.0).abs() < 1e-9, "弧长和 {sweep} 不是一整圈");
        }
    }

    /// 验收点：点掉中间一段，剩余的段合起来仍然是一整圈，不留被隐藏那段的角度。
    #[test]
    fn hiding_a_middle_slice_closes_the_gap() {
        let mut donut = Donut::new(&items());
        assert!(donut.toggle(1));
        let segments = draw(&donut);
        assert_eq!(segments.len(), 3);
        assert_gap_free(&segments);
        assert!(segments.iter().all(|s| s.index != 1));
    }

    /// 验收点：全部隐藏是空环，不是一圈。
    #[test]
    fn all_hidden_is_an_empty_ring_not_a_full_circle() {
        let mut donut = Donut::new(&items());
        donut.hide_all();
        assert_eq!(donut.visible_count(), 0);
        assert!(donut.is_empty());
        assert!(donut.segments(60.0, 60.0, 52.0, 36.0).is_empty());
        let legend = donut.legend();
        assert_eq!(legend.len(), 4, "图例项仍在，才能逐条点回来");
        assert!(legend.iter().all(|item| item.hidden));
        assert!(donut.toggle(0), "隐藏状态下单个 toggle 会恢复它");
        assert_eq!(donut.visible_count(), 1);
        donut.show_all();
        assert_eq!(donut.visible_count(), 4);
    }

    /// 验收点：零总量渲染空环——没有分母，任何扇形都是编的。
    #[test]
    fn zero_total_draws_an_empty_ring_but_keeps_names() {
        let base = vec![("每日".to_string(), 0u64), ("每周".to_string(), 0u64)];
        let donut = Donut::new(&base);
        assert!(donut.is_empty());
        assert!(donut.segments(60.0, 60.0, 52.0, 36.0).is_empty());
        let legend = donut.legend();
        assert_eq!(legend.len(), 2);
        assert!(legend.iter().all(|item| item.pct == 0.0));
        assert_eq!(legend[0].label, "每日");
        assert_eq!(legend[0].pct_text(), "0.0%");
    }

    /// 验收点：图例点击可以来回切换，越界不慌。
    #[test]
    fn toggle_round_trips_and_out_of_range_is_a_noop() {
        let mut donut = Donut::new(&items());
        assert!(!donut.is_hidden(1));
        assert!(donut.toggle(1));
        assert!(donut.is_hidden(1));
        assert_eq!(donut.visible_count(), 3);
        assert!(donut.toggle(1));
        assert!(!donut.is_hidden(1));
        assert_eq!(donut.visible_count(), 4);
        assert!(!donut.toggle(99));
        assert_eq!(donut.visible_count(), 4);
    }

    /// 按名称点击：命中的全部切换，没命中的不动。
    #[test]
    fn toggle_by_label_hits_every_namesake() {
        let mut donut = Donut::new(&[
            ("其他".to_string(), 1),
            ("每日".to_string(), 2),
            ("其他".to_string(), 3),
        ]);
        assert_eq!(donut.toggle_label("其他"), 2);
        assert!(donut.is_hidden(0) && donut.is_hidden(2) && !donut.is_hidden(1));
        assert_eq!(donut.toggle_label("不存在"), 0);
        assert_eq!(donut.toggle_label("其他"), 2, "再点一次全部恢复");
        assert_eq!(donut.visible_count(), 3);
    }

    /// 隐藏一段不能让别的段换颜色：槽位只由原始下标决定。
    #[test]
    fn colour_slots_stay_put_when_a_slice_is_hidden() {
        let mut donut = Donut::new(&items());
        assert!(donut.toggle(0));
        let segments = draw(&donut);
        assert_eq!(segments[0].index, 1);
        assert_eq!(segments[0].slot, 2, "第一段隐藏后，第二段仍是槽位 2");
        let legend = donut.legend();
        assert_eq!(legend[0].slot, 1);
        assert_eq!(legend[3].slot, 4);
        let slots: std::collections::HashSet<usize> = legend.iter().map(|i| i.slot).collect();
        assert_eq!(slots.len(), legend.len(), "槽位互不重复");
    }

    /// 超出的段钉在最后一个槽位，不循环回第一个：循环回去会与首类同色。
    #[test]
    fn extra_slices_pile_into_the_last_slot_instead_of_wrapping() {
        let items: Vec<(String, u64)> =
            (0..SLOT_COUNT + 2).map(|i| (format!("类{i}"), 1)).collect();
        let legend = Donut::new(&items).legend();
        assert_eq!(legend[0].slot, 1);
        assert_eq!(legend[SLOT_COUNT - 1].slot, SLOT_COUNT);
        for item in &legend[SLOT_COUNT..] {
            assert_eq!(
                item.slot,
                SLOT_COUNT,
                "第 {} 段不能回到槽位 1（与首类同色）",
                item.index + 1
            );
        }
    }

    /// 验收点：扇区带可读名称；空标签落回兜底名，图例不出现空字符串。
    #[test]
    fn segments_carry_readable_names_with_a_fallback() {
        let base = vec![
            ("每日".to_string(), 2u64),
            ("   ".to_string(), 1),
            ("".to_string(), 1),
        ];
        let donut = Donut::new(&base);
        let legend = donut.legend();
        assert_eq!(legend[0].label, "每日");
        assert_eq!(legend[1].label, UNNAMED);
        assert_eq!(legend[2].label, UNNAMED);
        let segments = draw(&donut);
        assert!(segments.iter().all(|s| !s.label.trim().is_empty()));
        assert!(segments[0].describe().starts_with("每日：2 个"));
        assert!(segments[0].describe().ends_with('%'));
    }

    /// 只剩一段时画整圈：两个半圆拼成环，而不是退化弧。
    #[test]
    fn one_visible_slice_draws_a_full_ring() {
        let mut donut = Donut::new(&items());
        for index in 1..4 {
            assert!(donut.toggle(index));
        }
        let segments = draw(&donut);
        assert_eq!(segments.len(), 1);
        assert_eq!(segments[0].start, 0.0);
        assert_eq!(segments[0].end, 360.0);
        assert_eq!(segments[0].path.matches('M').count(), 2, "整圈是两个半圆");
    }

    /// 百分比重新按可见总量分摊：点掉一段，图例要跟着变，不能还是旧分母。
    #[test]
    fn percentages_are_recomputed_over_the_visible_total() {
        let base = vec![
            ("A".to_string(), 1u64),
            ("B".to_string(), 2),
            ("C".to_string(), 3),
        ];
        let mut donut = Donut::new(&base);
        assert!(donut.toggle(2));
        assert_eq!(donut.visible_total(), 3);
        let legend = donut.legend();
        assert!((legend[0].pct - 100.0 / 3.0).abs() < 1e-9);
        assert!((legend[1].pct - 200.0 / 3.0).abs() < 1e-9);
        assert_eq!(legend[2].pct, 0.0, "被隐藏的段不参与分摊");
        assert_eq!(legend[0].pct_text(), "33.3%");
        let segments = draw(&donut);
        assert!((segments[0].pct - 100.0 / 3.0).abs() < 1e-9);
    }

    /// 空图不 panic：没有段、没有图例、不是整圈。
    #[test]
    fn an_empty_donut_draws_nothing() {
        let donut = Donut::default();
        assert!(donut.is_empty());
        assert_eq!(donut.visible_count(), 0);
        assert!(donut.legend().is_empty());
        assert!(donut.segments(60.0, 60.0, 52.0, 36.0).is_empty());
        assert_eq!(Donut::new(&[]), donut);
    }
}
