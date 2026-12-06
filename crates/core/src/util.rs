//! 时间与文本小工具（不引第三方时间库）。

/// 当前时间的 ISO-8601（UTC+8），形如 `2026-11-15T12:30:00+08:00`。
pub fn now_iso8601() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let local = secs + 8 * 3600;
    let days = local.div_euclid(86_400);
    let rem = local.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}+08:00",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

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

fn civil_from_days(z: i64) -> (i64, i64, i64) {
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
/// use assay_core::util::safe_id;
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

/// 定长槽位的并行收集：多个 worker 从共享游标抢下标，结果按原下标回填。
///
/// 四个跑批入口（audit / explain / evidence / api）原先各写一遍这份骨架。
/// 收尾用 `unwrap_or_else(into_inner)` 而不是 `unwrap`：虽然 `thread::scope`
/// 通常会先把 worker 的 panic 传播出来，但收集函数不该依赖这个时序——
/// 槽位里的 `Option` 已经表达了谁没写，不需要锁再给一次「有人崩过」信号。
///
/// `start` 用于断点续跑：`[0, start)` 的槽位保持 `None` 不动，worker 只处理
/// `[start, len)`。返回 `Vec` 长度恒为 `len`，顺序与输入下标一致，与线程数无关。
///
/// `f` 返回 `None` 表示该条跳过（抓失败、空页等），由调用方决定如何处理空位。
pub fn parallel_fill<T, F>(start: usize, len: usize, threads: usize, f: F) -> Vec<Option<T>>
where
    T: Send,
    F: Fn(usize) -> Option<T> + Send + Sync,
{
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;

    let cursor = AtomicUsize::new(start);
    // 不用 `vec![None; len]`——那会凭空要求 `T: Clone`，而收集逻辑并不需要。
    let slots: Mutex<Vec<Option<T>>> = Mutex::new((0..len).map(|_| None).collect());
    std::thread::scope(|s| {
        let f = &f;
        for _ in 0..threads.max(1) {
            let cursor = &cursor;
            let slots = &slots;
            s.spawn(move || loop {
                let i = cursor.fetch_add(1, Ordering::SeqCst);
                if i >= len {
                    break;
                }
                slots.lock().unwrap_or_else(|e| e.into_inner())[i] = f(i);
            });
        }
    });
    slots.into_inner().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parallel_fill_keeps_input_order_regardless_of_threads() {
        for threads in [0, 1, 4, 16] {
            let got = parallel_fill(0, 100, threads, |i| Some(i * 2));
            let want: Vec<Option<usize>> = (0..100).map(|i| Some(i * 2)).collect();
            assert_eq!(got, want, "threads={threads} 时下标必须原样回填");
        }
    }

    #[test]
    fn parallel_fill_leaves_none_for_skipped_items() {
        // 偶数跳过：槽位保持 None，不能被邻近线程的结果覆盖。
        let got = parallel_fill(0, 8, 4, |i| (i % 2 == 1).then_some(i));
        assert_eq!(
            got.iter().flatten().copied().collect::<Vec<_>>(),
            vec![1, 3, 5, 7]
        );
        assert_eq!(got[0], None);
        assert_eq!(got[1], Some(1));
    }

    #[test]
    fn parallel_fill_respects_start_for_resume() {
        // 断点续跑：[0,3) 已落盘，这一次只补 [3, 6)。
        let got = parallel_fill(3, 6, 3, Some);
        assert_eq!(got, vec![None, None, None, Some(3), Some(4), Some(5)]);
    }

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
            assert_eq!(round_to(x, 2), scaled(x), "{x} 上两者应当一致");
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
    fn iso_format_shape() {
        let s = now_iso8601();
        assert_eq!(s.len(), 25);
        assert!(s.ends_with("+08:00"));
    }
}
