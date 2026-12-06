//! 部门横向条形图：长度差异本身就是答案。
//!
//! 归 W055 所有。这里只算「一行多长、印什么字、截掉几个」，不碰 DOM：
//! 宽度交给 CSS 的 `width: {pct}%`，视图层拿到 [`BarRow`] 直接铺即可。
//!
//! 三条口径写死在这里，因为它们是这张图唯一会说谎的地方：
//! - 比例的分母是**本图最大值**，不是总数——部门排名要读的是「相对最多的那个」，
//!   换成占总数的百分比，条会全部缩到左边，差值反而看不清；
//! - 超过 [`MAX_BARS`] 必须有截断说明，而且说明里的数字是真数，
//!   不写「若干」——被截掉的部门读者看不到，只能靠这句话知道少了几个；
//! - 整批全为 0 时全部长度为 0，不把空数据画成满格。

use super::{bar_pct, top_bars};

/// 一张图最多画几条。
///
/// 十二条是「轨道还剩多少可分辨」与「还能扫完」的折中：再多，相邻条的差值就落到
/// 两三个像素里，眼睛读不出来，等于把排名换成了一张糊掉的纹理。
pub const MAX_BARS: usize = 12;

/// 一条已经算好长度的条形。
#[derive(Debug, Clone, PartialEq)]
pub struct BarRow {
    /// 部门名。右对齐贴到轨道起点，长短不齐也不影响轨道对齐。
    pub label: String,
    /// 原始计数，读数用。
    pub value: u64,
    /// 相对最大值的长度百分比，0–100。
    pub pct: f64,
}

/// 截断说明：被截掉的条数与被截掉的总量。
///
/// 两个数都要：只说「另有 8 个」读者不知道它们是小尾巴还是大头。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Truncation {
    /// 没画出来的条数。
    pub hidden: usize,
    /// 没画出来的那些条的值之和。
    pub hidden_total: u64,
}

/// 把键值对排成条形数据，最多 `limit` 条（上限 [`MAX_BARS`]）。
///
/// 返回值第二项是截断说明：没有截断时是 `None`，不返回空字符串——
/// 视图层据 `None` 决定要不要留那一行，而不是靠「文字为空」去猜。
pub fn bar_rows(items: &[(String, u64)], limit: usize) -> (Vec<BarRow>, Option<Truncation>) {
    let limit = limit.min(MAX_BARS);
    let bars = top_bars(items, limit);
    let max_value = bars.first().map_or(0, |b| b.value);
    let rows: Vec<BarRow> = bars
        .into_iter()
        .map(|bar| BarRow {
            pct: bar_pct(bar.value, max_value),
            label: bar.label,
            value: bar.value,
        })
        .collect();

    let hidden = items.len().saturating_sub(rows.len());
    let hidden_total = if hidden == 0 {
        0
    } else {
        let mut rest = items.to_vec();
        rest.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        rest[rows.len()..].iter().map(|(_, value)| *value).sum()
    };

    let truncation = (hidden > 0).then_some(Truncation {
        hidden,
        hidden_total,
    });
    (rows, truncation)
}

/// 截断说明的人话。`None` 表示没截断，视图层不留这一行。
///
/// 「另有 8 个未列出（合计 37）」比「仅显示前 12 项」多给了两件事：
/// 少了几个、少了多少量——只写「前 12 项」的话，读者不知道剩下的尾巴有多大。
pub fn truncation_note(truncation: Option<Truncation>) -> Option<String> {
    truncation.map(|t| {
        format!(
            "另有 {} 个未列出（合计 {}），按数量降序只保留前 {}",
            t.hidden, t.hidden_total, MAX_BARS
        )
    })
}

// W053–W059 才会把这些纯函数接进视图。编译期引用让 clippy 知道它们不是死代码，
// 又不新增需要登记的 lint 例外（同 charts/scale.rs 的写法）。
#[cfg(not(test))]
const _: () = {
    let _ = MAX_BARS;
    let _ = std::mem::size_of::<BarRow>();
    let _ = std::mem::size_of::<Truncation>();
    let _ = bar_rows;
    let _ = truncation_note;
};

#[cfg(test)]
mod tests {
    use super::*;

    fn item(label: &str, value: u64) -> (String, u64) {
        (label.to_string(), value)
    }

    /// 验收点：条长与数值成比例。比例失真（例如按总数算、或给最小值留底宽）
    /// 会让「一半的部门」看起来像「八成的部门」。
    #[test]
    fn length_is_proportional_to_value() {
        let items = [item("甲", 40), item("乙", 20), item("丙", 10)];
        let (rows, _) = bar_rows(&items, MAX_BARS);
        assert_eq!(rows[0].pct, 100.0, "最大值撑满轨道");
        assert_eq!(rows[1].pct, 50.0);
        assert_eq!(rows[2].pct, 25.0);
        for w in rows.windows(2) {
            assert!(
                (w[0].pct / w[1].pct - w[0].value as f64 / w[1].value as f64).abs() < 1e-9,
                "任意两条的宽度比必须等于数值比"
            );
        }
    }

    /// 验收点：超过十二条要给截断说明，且说明里的数字是真数。
    #[test]
    fn over_limit_records_how_many_were_dropped() {
        let items: Vec<(String, u64)> =
            (0..15).map(|i| item(&format!("部门{i}"), 15 - i)).collect();
        let (rows, truncation) = bar_rows(&items, MAX_BARS);
        assert_eq!(rows.len(), MAX_BARS);
        let t = truncation.expect("被截掉就必须有说明");
        assert_eq!(t.hidden, 3);
        assert_eq!(t.hidden_total, 3 + 2 + 1, "截掉的是最小的三个：3、2、1");

        let note = truncation_note(Some(t)).expect("有截断就有话");
        assert!(note.contains("另有 3 个"), "说明要写出真数：{note}");
        assert!(note.contains("合计 6"), "还要写出被截掉的量：{note}");
    }

    #[test]
    fn exactly_at_limit_has_no_note() {
        let items: Vec<(String, u64)> = (0..MAX_BARS)
            .map(|i| item(&format!("部门{i}"), 100))
            .collect();
        let (rows, truncation) = bar_rows(&items, MAX_BARS);
        assert_eq!(rows.len(), MAX_BARS);
        assert_eq!(truncation, None);
        assert_eq!(truncation_note(None), None);
    }

    /// `limit` 传得比 [`MAX_BARS`] 大也不能破上限。
    #[test]
    fn limit_is_clamped_to_max_bars() {
        let items: Vec<(String, u64)> =
            (0..40).map(|i| item(&format!("部门{i}"), 40 - i)).collect();
        let (rows, _) = bar_rows(&items, 999);
        assert_eq!(rows.len(), MAX_BARS);
    }

    /// 全为 0：长度全是 0，不把「一条都没有」画成满格。
    #[test]
    fn all_zero_stays_flat() {
        let items = [item("甲", 0), item("乙", 0)];
        let (rows, truncation) = bar_rows(&items, MAX_BARS);
        assert!(rows.iter().all(|r| r.pct == 0.0));
        assert_eq!(truncation, None);
    }

    /// 排序口径来自 `top_bars`：值降序，同值按名字升序，结果不随输入顺序抖动。
    #[test]
    fn rows_are_sorted_and_stable() {
        let items = [item("b", 3), item("a", 3), item("c", 9)];
        let (rows, _) = bar_rows(&items, MAX_BARS);
        assert_eq!(
            rows.iter().map(|r| r.label.as_str()).collect::<Vec<_>>(),
            vec!["c", "a", "b"]
        );
    }

    /// 零条数据：空图，不留说明。
    #[test]
    fn empty_input_is_empty_figure() {
        let (rows, truncation) = bar_rows(&[], MAX_BARS);
        assert!(rows.is_empty());
        assert_eq!(truncation, None);
    }
}
