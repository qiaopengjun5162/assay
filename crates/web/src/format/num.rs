//! 数字：千分位、百分比、单位间距。
//!
//! W004 把原本长在 `shell.rs` 里的 `fmt_num` 搬到这里；W076 会接着收口百分号
//! 与「缺失不许渲染成 0」那几条规则。这个文件是纯函数，不读环境、不碰 DOM，
//! 所以能在 native 下单测。
//!
//! 参数是 `u64` 不是 `i64`：这一页的数字全是**计数**（数据集条数、滞后天数、
//! 空列个数），没有负数。将来真要显示差值，那是另一个函数——给它加个 `-` 号
//! 的方法是 `format!("-{}", fmt_num(n))`，别在这里塞一个 `bool is_negative`，
//! 那种签名会让每个调用点都要回答一个它并不关心的问题。

/// 没有可测数据时的占位。不是「0」也不是空串：前者把「没测」说成「满分」，
/// 后者让读者以为这一格不存在，而它恰恰是最该解释的一项。
// 视图侧要到 W037/W039 才换成这里的函数；在那之前只有单测在用。
#[allow(dead_code)]
pub(crate) const NO_DATA: &str = "—";

/// 千分位分组：`24322` → `24,322`。
pub(crate) fn fmt_num(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// 比例 → 百分比：`0.3` → `30.0%`。
///
/// 分母为 0 时不算出一个 `NaN` 交给调用方：NaN 参与任何比较都是 false，
/// 它会安静地穿过「> 阈值」这类判断，把「算不了」变成「没命中」。
/// 返回 `None` 让调用方必须正面处理这种情况。
#[allow(dead_code)] // W037/W039 接视图时启用；本任务只动 format/。
pub(crate) fn pct(part: f64, whole: f64) -> Option<f64> {
    if whole == 0.0 || !part.is_finite() || !whole.is_finite() {
        return None;
    }
    Some(part / whole * 100.0)
}

/// 可选百分比 → 页面上的数字位：`None` 与 NaN 都印 `—`，绝不印 `0.0%`。
///
/// 接口与 `shell::pct_or_dash` **逐字兼容**（收 `Option<f64>`，内部乘 100），
/// 因为视图侧要到 W037/W039 才换调用；换过来时页面数字不许变样。
/// 差别只在新增的 NaN 防护：`Some(f64::NAN)` 在旧实现里会印 `NaN%`。
#[allow(dead_code)] // W037/W039 接视图时启用；本任务只动 format/。
pub(crate) fn pct_or_dash(v: Option<f64>) -> String {
    match v {
        Some(x) if x.is_finite() => format!("{:.1}%", x * 100.0),
        _ => NO_DATA.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 三位一组从右往左数。左边那组可以不足三位，右边每段必须正好三位——
    /// 写错一处不会报错，只会让「1,2345」这种读不出量级的数字上页面。
    #[test]
    fn fmt_num_groups_every_three_digits() {
        assert_eq!(fmt_num(0), "0");
        assert_eq!(fmt_num(7), "7");
        assert_eq!(fmt_num(42), "42");
        assert_eq!(fmt_num(100), "100");
        assert_eq!(fmt_num(999), "999");
        assert_eq!(fmt_num(1_000), "1,000");
        assert_eq!(fmt_num(9_999), "9,999");
        assert_eq!(fmt_num(10_000), "10,000");
        assert_eq!(fmt_num(24_322), "24,322");
        assert_eq!(fmt_num(1_234_567), "1,234,567");
    }

    /// 999→1,000 是唯一一处「位数变了」的边界：多一个逗号、少一个字符都可能
    /// 在加号的瞬间露出来，所以单独钉一条。
    #[test]
    fn fmt_num_crosses_the_thousand_boundary_once() {
        assert_eq!(fmt_num(998), "998");
        assert_eq!(fmt_num(999), "999");
        assert_eq!(fmt_num(1_000), "1,000");
        assert_eq!(fmt_num(1_001), "1,001");
    }

    /// 零不能被省略成空串，也不能带逗号：页面上「0 个」与「这一格没数据」
    /// 是两件事，空串会让它们看起来一样。
    #[test]
    fn fmt_num_renders_zero_as_a_single_digit() {
        assert_eq!(fmt_num(0), "0");
        assert_ne!(fmt_num(0), "");
    }

    /// `u64` 的上限有 20 位，分组必须一直正确到最后一个逗号。
    #[test]
    fn fmt_num_holds_at_u64_max() {
        assert_eq!(fmt_num(u64::MAX), "18,446,744,073,709,551,615");
    }

    /// 分母为 0 不许算出 NaN：NaN 的所有比较都是 false，会安静地穿过
    /// 「> 阈值」这类判定，把「算不了」变成「没命中」。
    #[test]
    fn pct_refuses_zero_denominator() {
        assert_eq!(pct(1.0, 0.0), None);
        assert_eq!(pct(0.0, 0.0), None);
        assert_eq!(pct(24.0, 0.0), None);
        // 正常比例仍要算对，别为了防 0 把有用输入一起挡掉。
        assert_eq!(pct(3.0, 10.0), Some(30.0));
        // 浮点除法先乘后除与先除后乘的舍入不同，用容差而不是精确相等。
        let third = pct(1.0, 3.0).expect("非零分母必须给出比例");
        assert!((third - 100.0 / 3.0).abs() < 1e-9, "{third}");
    }

    /// 非有限输入（NaN / ±∞）同样返回 None，交给调用方正面处理。
    #[test]
    fn pct_refuses_non_finite_inputs() {
        assert_eq!(pct(f64::NAN, 10.0), None);
        assert_eq!(pct(1.0, f64::NAN), None);
        assert_eq!(pct(f64::INFINITY, 10.0), None);
        assert_eq!(pct(1.0, f64::INFINITY), None);
    }

    /// 缺失印破折号，不印 `0.0%`：一份没有样例的批次，首屏印「0.0%」会被
    /// 读成「数据很干净」，实际是「这条根本没测」。
    #[test]
    fn pct_or_dash_uses_placeholder_for_missing_and_non_finite() {
        assert_eq!(pct_or_dash(None), NO_DATA);
        assert_eq!(pct_or_dash(Some(f64::NAN)), NO_DATA);
        assert_eq!(pct_or_dash(Some(f64::INFINITY)), NO_DATA);
    }

    /// `Some(0.0)` 是真实结论（真的 0%），必须照实印，不能和「没测」合并。
    /// 这条逐字钉住 shell 侧现有口径，保证 W037/W039 换调用时数字不变样。
    #[test]
    fn pct_or_dash_renders_real_zero_as_zero_point_zero() {
        assert_eq!(pct_or_dash(Some(0.0)), "0.0%");
        assert_eq!(pct_or_dash(Some(0.3)), "30.0%");
        assert_eq!(pct_or_dash(Some(1.0)), "100.0%");
        assert_ne!(pct_or_dash(Some(0.0)), NO_DATA);
    }
}
