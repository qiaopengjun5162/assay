//! 时间、日期、文本与哈希小工具（不引第三方时间库）。
//!
//! 本模块只放**纯函数**，因此能整体编译到 wasm——浏览器里现场跑判定链靠的就是它。
//! 两样东西刻意留在这里之外：依赖线程的 `parallel_fill`（wasm 没有线程）与
//! 依赖系统时钟的 `now_iso8601`（wasm 上 `SystemTime::now()` 会 panic），
//! 它们仍在 `assay-core::util`，由后者 re-export 本模块的纯函数保持既有调用点不变。

use crate::checks;

/// 公历→纪元日（Howard Hinnant）。
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// 保留 `digits` 位小数。语义与 Python `round()` 一致：
/// 按真实二进制值做「最近舍入、半值取偶」。
///
/// 不用 `x * 10^n` 再取整——缩放会引入新的误差，
/// 0.15535 这类数会从「略小于半值」变成「恰好半值」，结果就差一位。
/// 直接走格式化（Rust 的 `{:.n}` 与 Python 的 round 同口径）再解析回来。
///
/// **负数舍到零时归一成 `+0.0`**：`format!("{:.2}", -0.001)` 得到 `"-0.00"`，
/// 解析回来是 `-0.0`，直接拼进报告就是「-0.00pp」。展示层不该出现负零，
/// 而 `-0.0 == 0.0` 为真，归一不影响任何数值比较。
///
/// 全项目**只此一处**做舍入：`scoring` / `guard` / `drift` 都调这里。
/// 曾经散着三份实现，其中两份走 `(x * 100.0).round() / 100.0`——那是「半值远离零」，
/// 和这里的「半值取偶」在 `0.015` / `0.125` 这类输入上差一位（见本模块测试）。
pub fn round_to(x: f64, digits: u32) -> f64 {
    if !x.is_finite() {
        return x;
    }
    let r: f64 = format!("{:.*}", digits as usize, x).parse().unwrap_or(x);
    if r == 0.0 {
        0.0
    } else {
        r
    }
}

/// 文件名安全化：只保留字母数字与 `- _`。
///
/// # 示例
///
/// ```
/// use assay_judge::util::safe_id;
///
/// // 平台的 id 带 `==`、`/`，直接当目录名会出问题；一律折成 `_`。
/// assert_eq!(safe_id("HuZoVx_QGmxtyEgbHu_Ulw=="), "HuZoVx_QGmxtyEgbHu_Ulw__");
/// assert_eq!(safe_id("a/b"), "a_b");
/// // 超过 64 字符会截断：文件名长度有上限，截断规则必须是确定的。
/// assert_eq!(safe_id(&"x".repeat(80)).len(), 64);
/// ```
pub fn safe_id(id: &str) -> String {
    id.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(64)
        .collect()
}

/// 字节串的十六进制小写编码。
///
/// 原先住在 `evidence` 里，而 `bundle` / `admission` 都要用——它们一旦跟着判定链
/// 进 wasm，`evidence` 的 IO 依赖会把整个 crate 拖下水。哈希编码本身是纯函数，
/// 放在这里让「算哈希」与「存哈希」共用同一份实现（不变量 3：哈希只算原始字节）。
pub fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(s, "{b:02x}");
    }
    s
}

/// 日期三元组（年, 月, 日）。基准日与更新时间都走这一个类型。
pub type Ymd = (i64, i64, i64);

/// 周期写法的第一层查表：字面量直查。
///
/// 浙江的数字编码（`1` / `7` / `30` / `365`）在这里命中，
/// 冻结产物的判定**逐条不变**——这一层不能撤，撤了 11,020 条会立刻从
/// 「能判」变成「判不了」，而报告不会报错，只会静默变空白。
pub const BAD_CYCLE: [(&str, i64); 5] =
    [("1", 7), ("7", 10), ("30", 45), ("365", 400), ("每年", 400)];

/// 更新周期对应的逾期天数阈值。
///
/// # 示例
///
/// ```
/// use assay_judge::util::cycle_threshold;
///
/// assert_eq!(cycle_threshold("按日"), Some(7)); // 非数字写法，走语义层
/// assert_eq!(cycle_threshold("每季"), None);    // 没定阈值 → 不判逾期，不猜
/// assert_eq!(cycle_threshold("存档"), None);    // 认不出的写法 → 不猜
/// ```
pub fn cycle_threshold(cycle: &str) -> Option<i64> {
    // 第一层：字面量直查（见 BAD_CYCLE 的说明）。
    if let Some((_, days)) = BAD_CYCLE.iter().find(|(c, _)| *c == cycle) {
        return Some(*days);
    }
    // 第二层：语义查表。新平台的写法（「按日 / 按月 / 按年 / 按周」）在
    // `checks::CYCLE_TABLE` 的语义层与既有阈值对齐——阈值只定义一次，不按平台复制。
    // 认不出的写法仍是 `None`（`kind_threshold` 对 Unknown 返回 None），不猜。
    checks::kind_threshold(checks::parse_cycle(cycle))
}

/// 两个日期之间的天数（a - b），按公历计算，不引入时间库。
///
/// # 示例
///
/// ```
/// use assay_judge::util::days_between;
///
/// assert_eq!(days_between((2026, 12, 5), (2026, 11, 14)), 21);
/// assert_eq!(days_between((2024, 3, 1), (2024, 2, 28)), 2); // 闰年二月
/// ```
///
/// 公历→纪元日只有 `days_from_civil` 一份实现（不变量 14）。这里原先
/// 逐字复刻了一遍：两边都在生产路径上（这边算滞后天数，那边算当前时间），
/// 却没有测试或门禁比较它们——改一处漏一处，滞后天数会安静地偏掉。见 D60。
pub fn days_between(a: (i64, i64, i64), b: (i64, i64, i64)) -> i64 {
    days_from_civil(a.0, a.1, a.2) - days_from_civil(b.0, b.1, b.2)
}

/// 解析 `2025-06-09 08:27:49`（也接受只有日期）。
pub fn parse_update_time(s: &str) -> Option<(i64, i64, i64)> {
    if s.len() < 10 {
        return None;
    }
    let y: i64 = s.get(0..4)?.parse().ok()?;
    let m: i64 = s.get(5..7)?.parse().ok()?;
    let d: i64 = s.get(8..10)?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // 时分秒也要合法：平台上存在 09:70:21 这种脏时间戳，
    // Python 的 strptime 会拒绝，Rust 这边必须同样拒绝，否则统计会多算一条。
    if let Some(t) = s.get(11..19) {
        let hh: u32 = t.get(0..2)?.parse().ok()?;
        let mm: u32 = t.get(3..5)?.parse().ok()?;
        let ss: u32 = t.get(6..8)?.parse().ok()?;
        if hh > 23 || mm > 59 || ss > 59 {
            return None;
        }
    }
    Some((y, m, d))
}

/// 与 Python `(datetime(基准日) - dt).days` 同口径：
/// 基准是当天 00:00，带时分秒的时间戳会少算一天（向下取整）。
///
/// `base` 是这一批的基准日，由调用方从 `run.json` 读出来。
/// 它不再是一个写死的常量：常量会让「12-05 抓的批次按 11-14 算」这种错
/// 安静地算出负数。
pub fn lag_days(update_time: &str, base: Ymd) -> Option<i64> {
    let dt = parse_update_time(update_time)?;
    let has_time = update_time
        .get(11..19)
        .map(|t| t != "00:00:00")
        .unwrap_or(false);
    Some(days_between(base, dt) - i64::from(has_time))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_roundtrip() {
        let z = days_from_civil(2026, 11, 14);
        assert_eq!(civil_from_days(z), (2026, 11, 14));
    }

    /// 现在两处日期计算都走这一个算法（不变量 14），它错一天会同时影响
    /// 页头时间戳和「超 90 天」命中数。原来只有一天往返测试，闰年和世纪边界
    /// 没人守；这里补齐，且用真实平台数据里的时点。
    #[test]
    fn civil_roundtrip_covers_leap_and_century_boundaries() {
        for date in [
            (2000, 2, 29), // 400 年整除，真闰日
            (1900, 2, 28), // 世纪非闰年的 2 月末
            (2024, 2, 29), // 4 年闰
            (2025, 7, 30), // 平台脏时间戳 09:70:21 那天，日期本身合法
            (1970, 1, 1),  // 纪元
            (2026, 11, 14),
        ] {
            assert_eq!(
                civil_from_days(days_from_civil(date.0, date.1, date.2)),
                date,
                "往返失败：{date:?}"
            );
        }
        // 相邻日必须差一天：单独测往返抓不到「整体平移一天」的改动。
        assert_eq!(
            days_from_civil(2000, 3, 1) - days_from_civil(2000, 2, 29),
            1
        );
        assert_eq!(
            days_from_civil(1900, 3, 1) - days_from_civil(1900, 2, 28),
            1
        );
    }

    #[test]
    fn safe_id_strips_plus_and_slash() {
        assert_eq!(safe_id("a+b/c=="), "a_b_c__");
    }

    /// 半值取偶：0.125 的第二位 `2` 是偶数，不进位。
    /// 这正是「半值远离零」会给出另一种答案的位置。
    ///
    /// 注意这里的判据是 **f64 里的真实值**，不是十进制字面值：
    /// - `0.125` = 1/8，可精确表示，是真正的半值 → 取偶得 `0.12`
    /// - `0.135` 实际是 `0.13500000000000000888`，**略大于**半值 → 进位得 `0.14`
    /// - `0.015` 实际是 `0.01499999999999999944`，**略小于**半值 → 舍去得 `0.01`
    /// - `0.025` 实际是 `0.02500000000000000138`，**略大于**半值 → 进位得 `0.03`
    ///
    /// 所以别按十进制直觉推：只有能被二进制精确表示的半值才会走到「取偶」那一支。
    #[test]
    fn round_to_breaks_ties_to_even() {
        assert_eq!(round_to(0.125, 2), 0.12); // 真半值，取偶
        assert_eq!(round_to(0.135, 2), 0.14); // 略大半值，进位
        assert_eq!(round_to(0.015, 2), 0.01); // 略小半值，舍去
        assert_eq!(round_to(0.025, 2), 0.03); // 略大半值，进位（不是十进制直觉的 0.02）
        assert_eq!(round_to(2.5, 0), 2.0); // 真半值，取偶
        assert_eq!(round_to(3.5, 0), 4.0);
    }

    /// 缩放再取整（`(x * 100.0).round() / 100.0`）与本实现**不等价**。
    ///
    /// 这条断言不是在测实现细节，是在钉住一个曾经真实存在的分歧：
    /// `guard` 与 `drift` 各自写过一份缩放版 `round2`，和 `scoring` 走本函数的
    /// 结果在 `0.015` / `0.045` / `0.125` 这类输入上差一位。
    /// 同一个概念有两种算法时，错的那一处不会报错，只会安静地给出另一个答案。
    #[test]
    fn round_to_differs_from_scale_then_round() {
        let scaled = |x: f64| (x * 100.0).round() / 100.0;
        for x in [0.015_f64, 0.045, 0.075, 0.125, 0.155, 0.185] {
            assert_ne!(
                round_to(x, 2),
                scaled(x),
                "{x} 上两种实现应当给出不同结果——若相等，说明本函数被改成了缩放版"
            );
        }
        // 绝大多数输入上两者一致，所以这个 bug 不会在常规数据里暴露
        for x in [0.1256_f64, 1.234, 1.236, 12.56, 0.0] {
            assert_eq!(round_to(x, 2), scaled(x), "{x} 上两种实现应当一致");
        }
    }

    /// `format!("{:.2}", -0.001)` 得 `"-0.00"`，解析回来是 `-0.0`。
    /// 不归一的话报告里会印出「-0.00pp」。
    #[test]
    fn round_to_normalizes_negative_zero() {
        let r = round_to(-0.001, 2);
        assert_eq!(r, 0.0);
        assert!(r.is_sign_positive(), "舍到零必须是 +0.0，否则会印成 -0.00");
        assert!(round_to(-0.0, 2).is_sign_positive());
    }

    #[test]
    fn round_to_passes_through_non_finite() {
        assert!(round_to(f64::NAN, 2).is_nan());
        assert_eq!(round_to(f64::INFINITY, 2), f64::INFINITY);
        assert_eq!(round_to(f64::NEG_INFINITY, 2), f64::NEG_INFINITY);
    }

    #[test]
    fn hex_encodes_lowercase_two_digits_per_byte() {
        assert_eq!(hex(&[0x00, 0x0f, 0xff]), "000fff");
        assert_eq!(hex(&[]), "");
    }

    #[test]
    fn cycle_threshold_keeps_both_layers() {
        // 第一层：浙江的数字编码，冻结产物的判定逐条不变。
        assert_eq!(cycle_threshold("1"), Some(7));
        assert_eq!(cycle_threshold("365"), Some(400));
        // 第二层：语义写法走 checks 的表。
        assert_eq!(cycle_threshold("按日"), Some(7));
        // 认不出的不猜。
        assert_eq!(cycle_threshold("每季"), None);
        assert_eq!(cycle_threshold("存档"), None);
    }

    #[test]
    fn lag_days_matches_python_floor_semantics() {
        // 基准是当天 00:00：带时分秒的时间戳少算一天。
        assert_eq!(lag_days("2026-11-14 00:00:00", (2026, 11, 14)), Some(0));
        assert_eq!(lag_days("2026-11-14 08:27:49", (2026, 11, 14)), Some(-1));
        assert_eq!(lag_days("2026-11-14", (2026, 11, 14)), Some(0));
        // 脏时间戳必须被拒，而不是静默多算一条。
        assert_eq!(lag_days("2025-07-30 09:70:21", (2026, 11, 14)), None);
    }
}
