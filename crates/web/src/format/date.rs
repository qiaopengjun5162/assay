//! 日期：批次日期、相对天数。不碰时区，也不自己算公历。
//!
//! 归 W076 所有。这里刻意只有两个函数，且都不做日期运算：
//!
//! 1. `batch_date` 把 `data.json` 的 `generatedAt` 原样透传。那份日期由 core
//!    从本批 `run.json` 的 `capturedAt` 取（见 D101），不是页面打开的时间。
//!    前端一旦自己解析、补零、改格式，就有了「同一批数据两个日期」的分叉。
//! 2. `relative_days` 格式化 core 已经算好的 `lagDays`。公历天数算法在
//!    `core::aggregate::days_between` 只有一处实现（不变量 14），web 刻意不依赖
//!    core，重写一遍 Hinnant 算法会当场把 `check-invariants` 的 unique 判红。
//!
//! 「不带时区偏移」的意思是不做 UTC/local 换算：`generatedAt` 是批次日历日，
//! `lagDays` 是相对那批的整天数，两者都不是时间戳，套时区只会把日期挪一天。

/// 缺日期时的占位。不写「未知」以外的猜测值：老产物没有这个字段时，页面要
/// 如实说没有，而不是显示一个看起来像真的日期。
#[allow(dead_code)] // W037/W039 接视图时启用；本任务只动 format/。
pub(crate) const NO_DATE: &str = "—";

/// 批次日期：有就原样透传，缺失或空白就给占位。
///
/// 不 Trim 内容、不补零、不改分隔符——`generatedAt` 的格式由导出侧定，
/// 前端只负责显示它。
#[allow(dead_code)] // W037/W039 接视图时启用；本任务只动 format/。
pub(crate) fn batch_date(generated_at: Option<&str>) -> &str {
    match generated_at {
        Some(s) if !s.trim().is_empty() => s,
        _ => NO_DATE,
    }
}

/// 相对天数：把 core 算好的 `lagDays` 印成给人看的一句。
///
/// 负数不在这里出现——`lagDays` 的定义是「距批次日的滞后天数」，未来时间
/// 在导出侧就被钳住；真收到负数说明数据坏了，照实印，不 quietly 改成 0。
#[allow(dead_code)] // W037/W039 接视图时启用；本任务只动 format/。
pub(crate) fn relative_days(lag_days: Option<i64>) -> String {
    match lag_days {
        Some(n) => format!("{n} 天"),
        None => "没有滞后天数".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 日期原样透传：把它 Trim 或重排会造出「同一批两个日期」，而这一格
    /// 的用途正是让读者把页面和数字对上。
    #[test]
    fn batch_date_passes_through_the_snapshot_date() {
        assert_eq!(batch_date(Some("2026-11-14")), "2026-11-14");
    }

    /// 缺失日期不许落到空串：空串在表格里看起来像「还没算」，而实际是
    /// 「这份产物没有这个字段」，两件事不能混。
    #[test]
    fn batch_date_uses_placeholder_when_missing() {
        assert_eq!(batch_date(None), NO_DATE);
        assert_eq!(batch_date(Some("")), NO_DATE);
        assert_eq!(batch_date(Some("   ")), NO_DATE);
    }

    /// 相对天数只做格式化，不算天数：算法只有 core 一份（不变量 14）。
    #[test]
    fn relative_days_formats_the_core_value() {
        assert_eq!(relative_days(Some(0)), "0 天");
        assert_eq!(relative_days(Some(12)), "12 天");
        assert_eq!(relative_days(Some(365)), "365 天");
        assert_eq!(relative_days(None), "没有滞后天数");
    }

    /// 不补时区、不挪一天：日期是日历日，不是时间戳。
    #[test]
    fn date_stays_a_calendar_day_without_timezone_shift() {
        let day = batch_date(Some("2026-11-14"));
        assert_eq!(day, "2026-11-14");
        assert!(!day.contains('T'), "批次日期不带时间部分：{day}");
        assert!(!day.contains('+'), "批次日期不带时区偏移：{day}");
    }
}
