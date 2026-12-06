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
}
