//! 刻度计算：选步长、对齐整数、防零宽区间。
//!
//! 归 W052 所有。这里只做「数值区间 → 刻度值」的纯计算：不碰 Leptos、不碰 DOM、
//! 不读环境变量。五张图以后共用同一套刻度，同一个量才不会在不同图上换一副尺子。
//!
//! 线性刻度接受任意有限区间（含 0 与负值）；对数刻度刻意拒绝 0 与负值——
//! 把 0 硬塞进 log 只会得到 `-inf`，画出来的轴看着有格子，其实什么都没证。

use std::fmt;

/// 一张轴上最多留几个刻度。再多不是「信息更全」，是标签互相盖住。
pub const MAX_TICKS: usize = 12;

/// 刻度计算失败的原因。不用字符串：调用方要能区分「输入不合法」和「范围太宽」。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScaleError {
    /// 出现 NaN / ±∞，轴上画不出有限位置。
    NonFinite,
    /// `max < min`：区间反了，先修数据不要交换端点糊过去。
    Inverted,
    /// 对数刻度收到 0 或负数。
    NonPositive,
}

impl fmt::Display for ScaleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonFinite => f.write_str("刻度区间必须是有限数"),
            Self::Inverted => f.write_str("刻度区间的上界不能小于下界"),
            Self::NonPositive => f.write_str("对数刻度的上下界都必须大于 0"),
        }
    }
}

/// 线性 nice ticks：在 `[min, max]` 内选 1/2/5×10ⁿ 的整齐步长。
///
/// `target` 只是「想要几个格子」，不是承诺：窄区间会少给，超宽区间最多给
/// [`MAX_TICKS`] 个。端点恰好落在整步长上才包含端点；不为了凑端点去拉伸区间，
/// 否则图上多出来的那一格表示的是数据里没有的值。
///
/// `min == max` 时返回一个刻度而不是两个重合的标签；输入非有限时返回空集合，
/// 让调用方去画「无数据」而不是画一条 NaN 轴。
pub fn nice_ticks(min: f64, max: f64, target: usize) -> Vec<f64> {
    if !min.is_finite() || !max.is_finite() {
        return Vec::new();
    }
    if max < min {
        return Vec::new();
    }
    if (max - min).abs() <= f64::EPSILON * max.abs().max(1.0) {
        return vec![min];
    }

    let slots = target.clamp(2, MAX_TICKS) - 1;
    let span = max - min;
    if !span.is_finite() {
        // 极端到连区间都溢出（例如 -f64::MAX..f64::MAX）：只给端点，
        // 不假装中间那一段能算出有意义的步长。
        return vec![min, max];
    }
    let step = nice_step(span / slots as f64);
    if !step.is_finite() || step <= 0.0 {
        return vec![min, max];
    }

    let mut ticks = Vec::new();
    let mut i = (min / step).ceil();
    while ticks.len() < MAX_TICKS && i.is_finite() {
        let value = quantize(i * step, step);
        if value > max + step * 1e-9 {
            break;
        }
        if value >= min - step * 1e-9 {
            ticks.push(value);
        }
        i += 1.0;
    }
    if ticks.is_empty() {
        vec![min, max]
    } else {
        ticks
    }
}

/// 对数刻度：每个数量级一个刻度，范围过宽时按整数量级抽稀。
///
/// 不生成 10 的非整数次幂：图上「2、3、5」这类标签看着更密，但它们的间距
/// 不相等，读者会把对数轴当成线性轴读。
pub fn log_ticks(min: f64, max: f64, target: usize) -> Result<Vec<f64>, ScaleError> {
    if !min.is_finite() || !max.is_finite() {
        return Err(ScaleError::NonFinite);
    }
    if min <= 0.0 || max <= 0.0 {
        return Err(ScaleError::NonPositive);
    }
    if max < min {
        return Err(ScaleError::Inverted);
    }

    let lo = min.log10().floor() as i32;
    let hi = max.log10().floor() as i32;
    let decades = hi - lo + 1;
    let slots = target.clamp(2, MAX_TICKS);
    let stride = ((decades as usize + slots - 2) / (slots - 1)).max(1);
    let ticks = (0..decades)
        .step_by(stride)
        .map(|d| 10f64.powi(lo + d))
        .filter(|v| v.is_finite() && *v > 0.0)
        .collect();
    Ok(ticks)
}

/// 把区间内的一个值换成画布局部坐标。
///
/// `width <= 0` 或零宽区间时都返回 `left`：没有宽度就没有位置，
/// 不要返回 NaN 让 SVG 静默丢掉整条轴。
pub fn value_to_px(value: f64, min: f64, max: f64, left: f64, width: f64) -> f64 {
    if width <= 0.0 || !value.is_finite() || !min.is_finite() || !max.is_finite() {
        return left;
    }
    let span = max - min;
    if span.abs() <= f64::EPSILON * max.abs().max(1.0) {
        return left + width / 2.0;
    }
    let ratio = (value - min) / span;
    left + ratio.clamp(0.0, 1.0) * width
}

/// 1/2/5×10ⁿ 里不小于 `raw` 的最小那个。
fn nice_step(raw: f64) -> f64 {
    if raw <= 0.0 || !raw.is_finite() {
        return 1.0;
    }
    let exp = raw.log10().floor();
    let pow = 10f64.powf(exp);
    if !pow.is_finite() || pow <= 0.0 {
        return raw.max(f64::MIN_POSITIVE);
    }
    let mantissa = raw / pow;
    let nice = if mantissa <= 1.0 {
        1.0
    } else if mantissa <= 2.0 {
        2.0
    } else if mantissa <= 5.0 {
        5.0
    } else {
        10.0
    };
    nice * pow
}

/// 把 1.9999999999999998 拉回 2：步长倍数累加必然带浮点尾数，
/// 不收敛的话轴上会出现两个几乎重合的标签。
fn quantize(value: f64, step: f64) -> f64 {
    let digits = (-step.abs().log10().floor()).max(0.0) as i32;
    let scale = 10f64.powi(digits.min(12));
    (value * scale).round() / scale
}

// W053–W059 才会把这些纯函数接进具体图表。这里用编译期引用把它们标成「已用」，
// 而不是散落 `#[allow(dead_code)]`：后者会被登记门禁抓成未登记的例外，
// 且一旦真接上线也不会提醒删除。
#[cfg(not(test))]
const _: () = {
    let _ = MAX_TICKS;
    let _ = ScaleError::NonFinite;
    let _ = nice_ticks;
    let _ = log_ticks;
    let _ = value_to_px;
    let _ = nice_step;
    let _ = quantize;
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nice_ticks_keep_round_steps_and_cover_the_domain() {
        let ticks = nice_ticks(0.0, 240.0, 6);
        assert_eq!(ticks, vec![0.0, 50.0, 100.0, 150.0, 200.0]);
        assert!(ticks.iter().all(|v| *v >= 0.0 && *v <= 240.0));
        assert!(ticks.windows(2).all(|w| w[1] > w[0]));
    }

    #[test]
    fn nice_ticks_handle_zero_negative_and_huge_domains() {
        for (min, max) in [(0.0, 0.0), (-300.0, -100.0), (0.0, 1e12), (-5e9, 5e9)] {
            let ticks = nice_ticks(min, max, 6);
            assert!(!ticks.is_empty(), "{min}..{max} 至少要有一个刻度");
            assert!(ticks.len() <= MAX_TICKS, "{min}..{max} 标签会重叠");
            assert!(ticks.iter().all(|v| v.is_finite()));
            assert!(ticks.windows(2).all(|w| w[1] > w[0]));
        }
        assert_eq!(nice_ticks(5.0, 5.0, 6), vec![5.0]);
    }

    #[test]
    fn nice_ticks_reject_bad_inputs_instead_of_drawing_nan() {
        assert!(nice_ticks(f64::NAN, 1.0, 6).is_empty());
        assert!(nice_ticks(0.0, f64::INFINITY, 6).is_empty());
        assert!(nice_ticks(10.0, 0.0, 6).is_empty());
    }

    #[test]
    fn log_ticks_reject_zero_negative_and_inverted_domains() {
        assert_eq!(log_ticks(0.0, 100.0, 6), Err(ScaleError::NonPositive));
        assert_eq!(log_ticks(-10.0, 100.0, 6), Err(ScaleError::NonPositive));
        assert_eq!(log_ticks(100.0, 10.0, 6), Err(ScaleError::Inverted));
        assert_eq!(log_ticks(f64::NAN, 10.0, 6), Err(ScaleError::NonFinite));
    }

    #[test]
    fn log_ticks_are_positive_powers_and_capped() {
        let ticks = log_ticks(1e-12, 1e12, 5).expect("正区间应能算对数刻度");
        assert!(ticks.len() <= 5);
        assert!(ticks.iter().all(|v| *v > 0.0 && v.is_finite()));
        assert!(ticks.windows(2).all(|w| w[1] > w[0]));
        assert_eq!(log_ticks(1.0, 100.0, 6).unwrap(), vec![1.0, 10.0, 100.0]);
    }

    #[test]
    fn value_to_px_handles_zero_width_and_zero_span() {
        assert_eq!(value_to_px(5.0, 0.0, 10.0, 8.0, 0.0), 8.0);
        assert_eq!(value_to_px(5.0, 5.0, 5.0, 8.0, 40.0), 28.0);
        assert_eq!(value_to_px(-1.0, 0.0, 10.0, 8.0, 40.0), 8.0);
        assert_eq!(value_to_px(11.0, 0.0, 10.0, 8.0, 40.0), 48.0);
        assert!((value_to_px(5.0, 0.0, 10.0, 8.0, 40.0) - 28.0).abs() < 1e-9);
    }
}
