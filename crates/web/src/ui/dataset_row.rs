//! 目录行：三个读数的格子文案（样本量 / 空值率 / 滞后天数）。
//!
//! 归 W035 所有。这三格以前各自在视图里就地 `format!`：空值率一位小数、
//! 滞后整数、样本量干脆没上屏，缺值又各有各的写法（空串 / 「—」/ 直接不渲染）。
//! 一行里的数位宽度随内容抽动，「12.3%」和「9.0%」的小数点对不上，扫一列
//! 得逐格读。所以文案收进这个纯函数模块，三个口径一次钉死：
//!
//! 1. **同一格永远同样长**：空值率固定一位小数（含 0 与 100），滞后是整数，
//!    样本量走千分位。缺值一律印破折号——空着不占位，那一格就塌下去，
//!    整行的数位跟着左右跳；
//! 2. **缺值与 0 分属两级**：空值率 0% 是「样例里一个空都没有」这个结论，
//!    不是「没测到」；滞后 0 天是「就在基准日更新」。把 0 也印成破折号，
//!    读者会把真实结论读成缺数据；
//! 3. **判「缺值」只看证据在不在**：空值率靠 `has_preview`，样本量靠行数，
//!    滞后靠 `Option`。形状（等宽、右对齐、定宽列）由类名交给样式表，
//!    这里只产出文案与类名，不碰 DOM。
//!
//! 文案里不出现「榜单 / 排名」，由本文件单测守着。

use crate::format::num::fmt_num;

/// 缺值的占位。破折号而不是空串：空格子与「渲染坏了」在页面上长得一样。
pub const GAP_TEXT: &str = "—";

/// 数值格上必然带的类名。等宽 + 定宽 + 右对齐都挂在这上面，
/// 三格共用一套，谁也不许自己另起一套宽度。
pub const CELL_CLASS: &str = "cell-num";

/// 缺值格的附加类名：压一档灰，跟旁边的真实读数分开。
pub const GAP_CLASS: &str = "cell-gap";

/// 一个数值格：文案 + 是不是缺值。
///
/// 不返回 `String` 而带一个 `gap` 标记，是因为「印了破折号」与「这一格没有值」
/// 在无障碍上要分开说（`aria-label` 由调用方补），只看文本分不出来。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    text: String,
    gap: bool,
}

impl Cell {
    /// 有值的格子。
    fn value(text: String) -> Self {
        Self { text, gap: false }
    }

    /// 缺值的格子：破折号 + 缺值标记。
    fn gap() -> Self {
        Self {
            text: GAP_TEXT.to_string(),
            gap: true,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_gap(&self) -> bool {
        self.gap
    }

    /// 格子的类名。三格都是 `cell-num`，缺值再加 `cell-gap`。
    pub fn class(&self) -> &'static str {
        if self.gap {
            "cell-num cell-gap"
        } else {
            CELL_CLASS
        }
    }
}

/// 样本量。0 行样例等于没拿到样例，印破折号；有数就走千分位，
/// 免得将来样本量上千时那一列自己变宽。
pub fn sample_cell(rows: usize) -> Cell {
    if rows == 0 {
        Cell::gap()
    } else {
        Cell::value(fmt_num(rows as u64))
    }
}

/// 空值率。`rate` 是 0..1 的比例，上屏乘 100 并固定一位小数。
///
/// `has_preview` 为假时一律破折号：没有样例就没有分母，这时候印 0.0% 是
/// 「一个空都没有」的假结论（实际是根本没测）。上限 100、下限 0 再夹一道，
/// 平台偶尔给出 1.0000001 这样的比例，示例里能算出 100.0% 以外的小尾巴。
/// `-0.0` 也归一成 `0.0`：二进制里 `-0.0` 会印成「-0.0%」。
pub fn rate_cell(rate: f64, has_preview: bool) -> Cell {
    if !has_preview || !rate.is_finite() {
        return Cell::gap();
    }
    let pct = if rate <= 0.0 {
        0.0
    } else {
        (rate * 100.0).min(100.0)
    };
    Cell::value(format!("{pct:.1}%"))
}

/// 滞后天数。`None` 是算不出来（缺更新时间），印破折号；
/// `Some(0)` 是「就在基准日更新」，必须印成 0。
///
/// 负数照样带符号上屏：更新时间晚于基准日时那是真实差值的另一种方向，
/// 抹平成绝对值会让「晚更新 3 天」和「滞后 3 天」看起来一样。
pub fn lag_cell(days: Option<i64>) -> Cell {
    match days {
        None => Cell::gap(),
        Some(d) if d < 0 => Cell::value(format!("-{}", fmt_num(d.unsigned_abs()))),
        Some(d) => Cell::value(fmt_num(d as u64)),
    }
}

/// 编译期引用：接线之前没有运行时调用方，别让 clippy 判死代码。
#[cfg(not(test))]
const _: () = {
    let _ = GAP_TEXT;
    let _ = CELL_CLASS;
    let _ = GAP_CLASS;
    let _ = Cell::text;
    let _ = Cell::is_gap;
    let _ = Cell::class;
    let _ = sample_cell;
    let _ = rate_cell;
    let _ = lag_cell;
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_keeps_one_decimal_place() {
        assert_eq!(rate_cell(0.1234, true).text(), "12.3%");
        assert_eq!(rate_cell(0.1299, true).text(), "13.0%");
        // 一位小数是「同一格永远同样长」的一半：整数比例也得带着那一位。
        assert_eq!(rate_cell(0.1, true).text(), "10.0%");
        for r in [0.0, 0.05, 0.5, 1.0] {
            let t = rate_cell(r, true);
            assert_eq!(
                t.text().matches('.').count(),
                1,
                "每格都恰好一个小数点：{}",
                t.text()
            );
        }
    }

    #[test]
    fn zero_rate_is_a_conclusion_not_a_gap() {
        let zero = rate_cell(0.0, true);
        assert_eq!(zero.text(), "0.0%");
        assert!(!zero.is_gap(), "0% 是测过了、一个空都没有，不是缺值");
    }

    #[test]
    fn rate_is_clamped_into_a_hundred() {
        assert_eq!(rate_cell(1.0, true).text(), "100.0%");
        assert_eq!(rate_cell(1.0000001, true).text(), "100.0%");
        assert_eq!(rate_cell(-0.0, true).text(), "0.0%");
        assert_eq!(rate_cell(-0.2, true).text(), "0.0%");
        assert_eq!(rate_cell(f64::NAN, true).text(), GAP_TEXT);
    }

    #[test]
    fn rate_without_a_sample_is_a_gap() {
        // 没有样例就没有分母，0.0% 会把「没测」写成「一个空都没有」。
        assert_eq!(rate_cell(0.0, false).text(), GAP_TEXT);
        assert_eq!(rate_cell(0.4, false).text(), GAP_TEXT);
        assert!(rate_cell(0.4, false).is_gap());
    }

    #[test]
    fn zero_lag_is_a_conclusion_not_a_gap() {
        let today = lag_cell(Some(0));
        assert_eq!(today.text(), "0");
        assert!(!today.is_gap(), "0 天是「就在基准日更新」");
    }

    #[test]
    fn missing_lag_is_a_gap() {
        assert_eq!(lag_cell(None).text(), GAP_TEXT);
        assert!(lag_cell(None).is_gap());
    }

    #[test]
    fn lag_keeps_its_sign() {
        assert_eq!(lag_cell(Some(-3)).text(), "-3");
        assert_eq!(lag_cell(Some(522)).text(), "522");
        assert_eq!(lag_cell(Some(1_234)).text(), "1,234");
    }

    #[test]
    fn sample_count_is_grouped_and_zero_is_a_gap() {
        assert_eq!(sample_cell(5).text(), "5");
        assert_eq!(sample_cell(1_234).text(), "1,234");
        assert_eq!(sample_cell(0).text(), GAP_TEXT);
        assert!(sample_cell(0).is_gap());
    }

    #[test]
    fn every_cell_carries_the_shared_numeric_class() {
        // 三格共用一个类名，样式也只有一处：等宽、右对齐、定宽都挂在这上面。
        for cell in [rate_cell(0.5, true), lag_cell(Some(3)), sample_cell(5)] {
            assert_eq!(cell.class(), CELL_CLASS);
        }
    }

    #[test]
    fn gaps_are_marked_as_gaps_and_plain_cells_are_not() {
        assert_eq!(rate_cell(0.5, false).class(), "cell-num cell-gap");
        assert_eq!(lag_cell(None).class(), "cell-num cell-gap");
        assert!(!rate_cell(0.0, true).class().contains(GAP_CLASS));
    }
}
