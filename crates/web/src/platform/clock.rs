//! 本机当天：实时判「逾期」用的基准日。
//!
//! 全站只有这一处读系统日期。判定链本身（[`crate::live::judge`]）**不读时钟**——
//! 基准日由调用方传进去，所以同一份响应配同一个基准日，结论逐字相同，native 上也
//! 能单测。读时钟这件事留在 `platform/`，与取数、读 DOM 同一层。
//!
//! ## 为什么是本机时区，不是 UTC
//!
//! 平台给的 `updateTime` 是本地时间（`2025-06-09 11:01:04`），滞后天数是
//! 「基准日 − 更新时间」两个本地日期相减。拿 UTC 当基准日，在本地凌晨那几小时会差
//! 一天：把「昨天该更新」判成「今天刚更新」，而页面上没有任何地方能让人发现。
//!
//! ## 为什么实时不沿用存证批次的基准日
//!
//! 不变量 4 管的是**存证侧**：那一批的基准日取自 `run.json` 的 `capturedAt`，同一批
//! 重跑结论逐字相同。实时没有批次——它要回答的是「到今天为止逾期没有」。
//!
//! 沿用旧基准日会把滞后天数算小：一条今天已经逾期的数据会被判成「未逾期」，也就是
//! **实时给出比存证更宽松的结论**，而面板上没有任何地方能让人发现。所以实时取点击
//! 那一刻的当天，存证那条链一个字都不动。
//!
//! 代价是两侧的 `lagDays` / `overdue` 本来就可能不同，因此 [`crate::live::reconcile`]
//! 不比它们（比与基准日无关的 `updateCycle` / `stopped` / `score`）。

use assay_judge::util::Ymd;

/// 今天（本机时区）。
///
/// native（`cargo test`）上取 **UTC** 日期：这里不引时区库，而 `std::time` 给不出本地
/// 时区。页面永远走 wasm 分支；native 只在渲染测试里走到，且没有任何断言依赖具体值。
/// **不要**在别处拿它当「本机当天」用——需要本地日期的业务逻辑只能在浏览器里成立。
///
/// 日期换算走 [`assay_judge::util::civil_from_days`]（不变量 14：公历算法只有一处实现），
/// 这里不自己写第二份。
#[must_use]
pub fn today() -> Ymd {
    #[cfg(target_arch = "wasm32")]
    {
        // `new_0` 是 JS 的 `new Date()`：本地时区的「现在」。
        // `get_month` 从 0 起，所以 +1。
        let d = js_sys::Date::new_0();
        (
            i64::from(d.get_full_year()),
            i64::from(d.get_month()) + 1,
            i64::from(d.get_date()),
        )
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        assay_judge::util::civil_from_days(secs.div_euclid(86_400))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// native 上也必须给出一个**合法**的公历日期：渲染测试会走到它，
    /// 拿到 `0-0-0` 或 panic 都会把「页面能渲染」这件事变成假的。
    #[test]
    fn today_is_a_plausible_civil_date() {
        let (y, m, d) = today();
        assert!((2024..=2100).contains(&y), "年不在合理范围：{y}");
        assert!((1..=12).contains(&m), "月不在 1..=12：{m}");
        assert!((1..=31).contains(&d), "日不在 1..=31：{d}");
    }

    /// 它必须与判定链用的是同一套公历算法：往返一次要回到自己。
    #[test]
    fn today_round_trips_through_the_one_civil_algorithm() {
        let (y, m, d) = today();
        let days = assay_judge::util::days_from_civil(y, m, d);
        assert_eq!(assay_judge::util::civil_from_days(days), (y, m, d));
    }
}
