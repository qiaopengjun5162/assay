//! 散点图：空值率 × 滞后天数。
//!
//! 归 W059 所有。两个指标各自看都是一列数，叠在一张图上才看得出「空值多的那条，
//! 是不是也很久没更新」，以及有没有同时很差、又不在两个端点上的离群条目。
//! 这里只算「点放在哪、多深、读什么」，不碰 SVG 元素、Leptos 与颜色。
//!
//! 四条口径写死在这里，视图层不许再各自判一遍——这是这张图唯一会说谎的四个地方：
//!
//! 1. **缺一维的点不进趋势**。空值率算不出来的条目（平台不给字段）与滞后天数
//!    算不出来的条目（没有可用日期），都不许补 0 画进图心：补 0 会让它贴在
//!    左边缘或下边缘，看起来是「很干净并且刚更新过」。它们走图外的两条轨道——
//!    右侧轨道表示空值率缺失，下方轨道表示滞后缺失，右下角是两维都缺。
//!    宁可读者看见一个点在图外，也不能让他读到一个不存在的坐标。
//! 2. **横轴固定 0–100%，不按本批最大值拉伸**。空值率本身就是百分比；
//!    按本批最大值拉伸的话，最脏的那一批永远长着同一张脸，两批之间没法对照。
//! 3. **纵轴从 0 起、上界取本批最大滞后并向上取整**。截断到「30 天往上」会
//!    让 40 天和 300 天只差一厘米。全批都很新时上界托底 [`MIN_LAG_DAYS`]，
//!    免得 3 天和 5 天被拉满一张图而显得天差地别。
//! 4. **重叠不抖动**。位置只由数据决定，抖动过的坐标不再可复核（同一个点两次
//!    刷新落在两处）。密度用浓度表达：同一格里的点数越多，点上叠的墨越深，
//!    见 [`density_class`]。
//!
//! 点一律带 [`Point::aria`]：SVG 的 `<circle>` 什么也不念，读屏只能靠这一句
//! 「条目名 · 空值率 · 滞后天数」，两个坐标必须同时在里面。

use std::fmt;

use super::axis::{axis_ticks, AxisTick};
use super::scale::value_to_px;
use crate::format::num::NO_DATA;

/// 一张图最多画几个点。
///
/// 五百是本批目录条目的量级：再多的批次按目录顺序截断，并按 [`Truncation`]
/// 把截掉的数量说出来。超过这个量之后新增的点只会互相盖住，密度已经饱和，
/// 读者点不开、也数不清。
pub const MAX_POINTS: usize = 500;

/// 浓度档的上限：同一格里叠到 8 个点，墨色就到底了。
///
/// 再往上加档，相邻两档在屏幕上已经是同一个深度；而有 8 个点叠在一起时，
/// 「也许还有第 9 个」对读者的判断没有影响。
pub const MAX_DENSITY: u8 = 8;

/// 横轴的上界：空值率是百分比，永远是 100。
pub const RATE_MAX: f64 = 100.0;

/// 纵轴上界的托底（天）。全批都刚更新过时按这个值撑开纵轴，
/// 否则 3 天与 5 天会被拉成图的两端。
pub const MIN_LAG_DAYS: f64 = 30.0;

/// 图外轨道离绘图区边缘的距离（像素）。
///
/// 26px 够放一个点加半行标签，又窄到读者一眼看出「这是图外，不是坐标里的位置」。
/// 再宽会被当成第三根轴，再窄会和边框上的刻度标签叠在一起。
pub const RAIL_PX: f64 = 26.0;

/// 浓度分格的边长（像素）。
///
/// 一个点直径约 5px，按 6px 分格正好是「盖得住」的量级：格子再小，同一个点
/// 自己就会被算成两处；再大，相邻但没盖住的点被并成一档，浓度开始说谎。
pub const DENSITY_CELL_PX: f64 = 6.0;

/// 横轴想要几个刻度。
pub const X_TICKS: usize = 5;

/// 纵轴想要几个刻度。
pub const Y_TICKS: usize = 5;

/// 横轴标题。
pub const X_LABEL: &str = "空值率 %";

/// 纵轴标题。
pub const Y_LABEL: &str = "滞后天数";

/// 图注：把两条轨道的读法说清楚，否则图外那几个点会被当成「图没画完」。
pub const MISSING_NOTE: &str =
    "空值率或滞后天数缺失的条目画在图外的两条轨道上：右侧＝空值率未知，下方＝天数未知，右下角＝两维都缺；它们按原样留在图外，不补 0 混进趋势。";

/// 画不出来的原因。用枚举不用字符串：调用方要能区分「尺寸不对」和「缺名字」。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScatterError {
    /// 绘图区宽或高非正 / 非有限。
    EmptyBox,
    /// 第 `at` 个条目（按截断后的次序）没有名字：读屏念不出这一句。
    EmptyLabel { at: usize },
}

impl fmt::Display for ScatterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyBox => f.write_str("散点图的宽与高都必须大于 0"),
            Self::EmptyLabel { at } => write!(f, "第 {at} 个条目没有名字，读屏念不出这个点"),
        }
    }
}

/// 一个条目在两维上的读数。任一维是 `None` 表示「算不出来」，不是 0。
#[derive(Debug, Clone, PartialEq)]
pub struct Sample {
    /// 条目名，进 [`Point::aria`]。空名会让这个点在读屏里只剩两个数。
    pub label: String,
    /// 空值率，百分比 0–100。越界值不丢，落点夹到边界上（见 [`scatter`]）。
    pub empty_rate: Option<f64>,
    /// 滞后天数。负数按 0 处理落点，但原值仍留在字段里。
    pub lag_days: Option<i64>,
}

impl Sample {
    pub fn new(label: impl Into<String>, empty_rate: Option<f64>, lag_days: Option<i64>) -> Self {
        Self {
            label: label.into(),
            empty_rate,
            lag_days,
        }
    }

    /// 两维是不是都拿到了有限值。NaN / ±∞ 一律算「没拿到」：
    /// 它们能参与比较却给不出一个有限坐标，混进去只会得到一个不在任何地方的点和
    /// 一串 `NaN` 写进 SVG。
    fn rate(&self) -> Option<f64> {
        self.empty_rate.filter(|r| r.is_finite())
    }
}

/// 一个点落在哪儿。轨道三个变体与图心严格分开，视图据此挂类名，读者据此
/// 看出「这个点没有坐标」。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Placement {
    /// 两维齐全：落在绘图区里，参与趋势。
    Plotted,
    /// 只缺空值率：贴在右侧轨道上，纵坐标仍然是真值。
    NoRate,
    /// 只缺滞后天数：贴在下侧轨道上，横坐标仍然是真值。
    NoLag,
    /// 两维都缺：落在右下角。
    NoDimensions,
}

impl Placement {
    /// 挂到点上的类名。视图层只认这个字符串。
    pub fn class(self) -> &'static str {
        match self {
            Self::Plotted => "chart-scatter__pt",
            Self::NoRate => "chart-scatter__pt--no-rate",
            Self::NoLag => "chart-scatter__pt--no-lag",
            Self::NoDimensions => "chart-scatter__pt--no-both",
        }
    }

    /// 在不在绘图区里。趋势只由 `true` 的那些点构成。
    pub fn is_plotted(self) -> bool {
        matches!(self, Self::Plotted)
    }
}

/// 一个已经定好位置的点。
#[derive(Debug, Clone, PartialEq)]
pub struct Point {
    /// 条目名。
    pub label: String,
    /// 原始读数，读数与提示框用；与落点无关（落点已经夹过）。
    pub rate: Option<f64>,
    /// 原始滞后天数。
    pub lag: Option<i64>,
    /// 相对绘图区左边缘的横坐标；轨道点会大于 `width`。
    pub x: f64,
    /// 相对绘图区上边缘的纵坐标；轨道点会大于 `height`。
    pub y: f64,
    /// 落在图心还是哪条轨道上。
    pub placement: Placement,
    /// 同一格里的点数，1..=[`MAX_DENSITY`]。位置不动，只加深墨色。
    pub density: u8,
}

impl Point {
    /// 浓度档的类名。`1` 也是单独一档：最浅的那一档不能省略成「没有类」，
    /// 否则视图漏挂类名时图看起来「只是很淡」而不是「没上色」。
    pub fn density_class(&self) -> &'static str {
        density_class(self.density)
    }

    /// 空值率读数：`42.0%`，缺失印破折号。
    pub fn rate_text(&self) -> String {
        self.rate
            .map_or_else(|| NO_DATA.to_string(), |r| format!("{r:.1}%"))
    }

    /// 滞后读数：`400 天`，缺失印破折号。
    pub fn lag_text(&self) -> String {
        self.lag
            .map_or_else(|| NO_DATA.to_string(), |d| format!("{d} 天"))
    }

    /// 读屏念的一整句：条目名 + 两个坐标。两个数必须都在里面，
    /// 否则色盲与读屏读者拿到的只是「图上有这么个点」。
    pub fn aria(&self) -> String {
        format!(
            "{}：空值率 {}，滞后 {}",
            self.label,
            self.rate_text(),
            self.lag_text()
        )
    }
}

/// 浓度档位：1、2–3、4–7、8 以上各一档。
///
/// 分档按「最多能叠几个」的经验值而不是等距：两个点叠住时只需要一点点提示，
/// 八个点才是实心。跨档之后不再继续加深，避免整片糊成一个色块。
pub fn density_class(density: u8) -> &'static str {
    match density {
        0 | 1 => "chart-scatter__pt--d1",
        2..=3 => "chart-scatter__pt--d2",
        4..=7 => "chart-scatter__pt--d3",
        _ => "chart-scatter__pt--d4",
    }
}

/// 截断说明：截掉了几个点、其中几个本来是画得出来的。
///
/// 两个数都要：只说「另有 12 个」读者不知道被截掉的是不是全是缺维度的点。
/// 全是缺维度的话，图心其实一个点都不少。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Truncation {
    /// 没画出来的条目数。
    pub hidden: usize,
    /// 没画出来的条目里，两维齐全、本来会进图心的个数。
    pub hidden_plottable: usize,
}

/// 一个已经排好的轴标签：值、印的字、沿着轴的位置（像素，横轴从左边量、
/// 纵轴从上边量）。
///
/// 不复用 [`AxisTick`]：它的 `x` 只表达横向位置，纵轴的刻度会被读成横坐标。
#[derive(Debug, Clone, PartialEq)]
pub struct AxisMark {
    pub value: f64,
    pub label: String,
    pub pos: f64,
}

/// 一张算好的散点图。
///
/// 四个点组分开存：图心三个维度的缺失各自一堆，视图不用再按 `placement` 过滤
/// 一遍——过滤写在两处，早晚有一处漏掉。
#[derive(Debug, Clone, PartialEq)]
pub struct Scatter {
    points: Vec<Point>,
    no_rate: Vec<Point>,
    no_lag: Vec<Point>,
    no_dimensions: Vec<Point>,
    x_ticks: Vec<AxisMark>,
    y_ticks: Vec<AxisMark>,
    lag_axis_max: f64,
    width: f64,
    height: f64,
    total: usize,
    truncation: Option<Truncation>,
}

impl Scatter {
    /// 图心的点，按目录顺序。
    pub fn points(&self) -> &[Point] {
        &self.points
    }

    /// 空值率未知、贴右侧轨道的点。
    pub fn no_rate(&self) -> &[Point] {
        &self.no_rate
    }

    /// 滞后未知、贴下方轨道的点。
    pub fn no_lag(&self) -> &[Point] {
        &self.no_lag
    }

    /// 两维都缺、落在右下角的点。
    pub fn no_dimensions(&self) -> &[Point] {
        &self.no_dimensions
    }

    /// 画出来的总点数（含轨道）。
    pub fn placed_len(&self) -> usize {
        self.points.len() + self.no_rate.len() + self.no_lag.len() + self.no_dimensions.len()
    }

    /// 缺了至少一维的条目数。读屏与图注用它说「另有几个点不在趋势里」。
    pub fn missing_len(&self) -> usize {
        self.no_rate.len() + self.no_lag.len() + self.no_dimensions.len()
    }

    /// 输入里有几个条目（含被截掉的）。
    pub fn total(&self) -> usize {
        self.total
    }

    /// 一个点也画不出来。
    pub fn is_empty(&self) -> bool {
        self.placed_len() == 0
    }

    pub fn x_ticks(&self) -> &[AxisMark] {
        &self.x_ticks
    }

    pub fn y_ticks(&self) -> &[AxisMark] {
        &self.y_ticks
    }

    /// 纵轴上界（天），已托底 [`MIN_LAG_DAYS`] 并向上取整。
    pub fn lag_axis_max(&self) -> f64 {
        self.lag_axis_max
    }

    /// 绘图区宽（不含右侧轨道）。
    pub fn width(&self) -> f64 {
        self.width
    }

    /// 绘图区高（不含下方轨道）。
    pub fn height(&self) -> f64 {
        self.height
    }

    /// 连轨道在内的整个画布宽。视图的 `viewBox` 用它。
    pub fn box_width(&self) -> f64 {
        self.width + RAIL_PX
    }

    /// 连轨道在内的整个画布高。
    pub fn box_height(&self) -> f64 {
        self.height + RAIL_PX
    }

    /// 截断说明：没截断时是 `None`。
    pub fn truncation(&self) -> Option<Truncation> {
        self.truncation
    }
}

/// 截断说明的人话。`None` 表示没截断，视图层不留这一行。
///
/// 同时报出「其中几个本来是画得出来的」：只说总数，读者会以为整个图心都缺一块。
pub fn truncation_note(truncation: Option<Truncation>) -> Option<String> {
    truncation.map(|t| {
        format!(
            "另有 {} 个目录条目未画出（其中 {} 个两维齐全），按目录顺序只保留前 {} 个",
            t.hidden, t.hidden_plottable, MAX_POINTS
        )
    })
}

/// 把条目摆进 `width × height` 的绘图区，最多 `limit` 个（上限 [`MAX_POINTS`]）。
///
/// 落点走 [`value_to_px`]：越界值由它夹到边界上，不丢弃——空值率 140% 是上游
/// 算错了的痕迹，丢掉比画在 100% 上更难发现。缺失维度的点改用轨道坐标，
/// 所以同一个 `None` 永远不会落到 0 上。
///
/// 顺序按调用方给的来（目录本身已是稳定次序）：散点没有「谁更大」，
/// 只有「哪个是哪个」，重排只会让提示框的走查次序和目录对不上。
pub fn scatter(
    samples: &[Sample],
    limit: usize,
    width: f64,
    height: f64,
) -> Result<Scatter, ScatterError> {
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return Err(ScatterError::EmptyBox);
    }
    let limit = limit.clamp(1, MAX_POINTS);
    let kept = &samples[..samples.len().min(limit)];

    for (at, sample) in kept.iter().enumerate() {
        if sample.label.trim().is_empty() {
            return Err(ScatterError::EmptyLabel { at });
        }
    }

    let lag_axis_max = kept
        .iter()
        .filter_map(|s| s.lag_days)
        .max()
        .map_or(MIN_LAG_DAYS, |d| (d as f64).max(MIN_LAG_DAYS).ceil());

    let mut placed: Vec<Point> = Vec::with_capacity(kept.len());
    for sample in kept {
        let rate = sample.rate();
        let lag = sample.lag_days;
        let placement = match (rate, lag) {
            (Some(_), Some(_)) => Placement::Plotted,
            (None, Some(_)) => Placement::NoRate,
            (Some(_), None) => Placement::NoLag,
            (None, None) => Placement::NoDimensions,
        };
        // 已知的那一维照常落进轴，未知的那一维整条挪到轨道上。
        let x = match rate {
            Some(r) => value_to_px(r, 0.0, RATE_MAX, 0.0, width),
            None => width + RAIL_PX,
        };
        // 纵轴向下：天数越大越靠上，所以从高度往回量。
        let y = match lag {
            Some(d) => height - value_to_px(d as f64, 0.0, lag_axis_max, 0.0, height),
            None => height + RAIL_PX,
        };
        placed.push(Point {
            label: sample.label.clone(),
            rate,
            lag,
            x,
            y,
            placement,
            density: 1,
        });
    }

    tally_density(&mut placed);

    let mut points = Vec::new();
    let mut no_rate = Vec::new();
    let mut no_lag = Vec::new();
    let mut no_dimensions = Vec::new();
    for point in placed {
        match point.placement {
            Placement::Plotted => points.push(point),
            Placement::NoRate => no_rate.push(point),
            Placement::NoLag => no_lag.push(point),
            Placement::NoDimensions => no_dimensions.push(point),
        }
    }

    let hidden = samples.len().saturating_sub(kept.len());
    let hidden_plottable = if hidden == 0 {
        0
    } else {
        samples[kept.len()..]
            .iter()
            .filter(|s| s.rate().is_some() && s.lag_days.is_some())
            .count()
    };

    let x_ticks = marks(&axis_ticks(0.0, RATE_MAX, X_TICKS, 0.0, width), None);
    let y_ticks = marks(
        &axis_ticks(0.0, lag_axis_max, Y_TICKS, 0.0, height),
        Some(height),
    );

    Ok(Scatter {
        points,
        no_rate,
        no_lag,
        no_dimensions,
        x_ticks,
        y_ticks,
        lag_axis_max,
        width,
        height,
        total: samples.len(),
        truncation: (hidden > 0).then_some(Truncation {
            hidden,
            hidden_plottable,
        }),
    })
}

/// 轴标签转成带位置的标记。纵轴要翻过来：`height - x`，越大的值越靠上。
fn marks(ticks: &[AxisTick], flip: Option<f64>) -> Vec<AxisMark> {
    ticks
        .iter()
        .map(|tick| AxisMark {
            value: tick.value,
            label: tick.label.clone(),
            pos: flip.map_or(tick.x, |height| height - tick.x),
        })
        .collect()
}

/// 按 [`DENSITY_CELL_PX`] 分格数点，把同格的点数写回每个点。
///
/// 位置一律不动：抖动过的点刷新一次换一个地方，读者会以为数据变了。
fn tally_density(points: &mut [Point]) {
    let cell = |p: &Point| {
        (
            (p.x / DENSITY_CELL_PX).floor() as i64,
            (p.y / DENSITY_CELL_PX).floor() as i64,
        )
    };
    let cells: Vec<(i64, i64)> = points.iter().map(cell).collect();
    for (i, point) in points.iter_mut().enumerate() {
        let count = cells.iter().filter(|c| **c == cells[i]).count();
        point.density = (count.min(usize::from(MAX_DENSITY))) as u8;
    }
}

// 同 charts/scale.rs：这些纯函数现在只由单测驱动，视图接线另派任务。
// 编译期引用让 clippy 知道它们不是死代码，又不新增需要登记的 lint 例外。
#[cfg(not(test))]
const _: () = {
    let _ = MAX_POINTS;
    let _ = MAX_DENSITY;
    let _ = RATE_MAX;
    let _ = MIN_LAG_DAYS;
    let _ = RAIL_PX;
    let _ = DENSITY_CELL_PX;
    let _ = X_TICKS;
    let _ = Y_TICKS;
    let _ = X_LABEL;
    let _ = Y_LABEL;
    let _ = MISSING_NOTE;
    let _ = ScatterError::EmptyBox;
    let _ = ScatterError::EmptyLabel { at: 0 };
    let _: fn(String, Option<f64>, Option<i64>) -> Sample = Sample::new;
    let _ = Sample::rate;
    let _ = Placement::Plotted;
    let _ = Placement::NoRate;
    let _ = Placement::NoLag;
    let _ = Placement::NoDimensions;
    let _ = Placement::class;
    let _ = Placement::is_plotted;
    let _ = Point::density_class;
    let _ = Point::rate_text;
    let _ = Point::lag_text;
    let _ = Point::aria;
    let _ = density_class;
    let _ = std::mem::size_of::<Truncation>();
    let _ = std::mem::size_of::<AxisMark>();
    let _ = std::mem::size_of::<Scatter>();
    let _ = Scatter::points;
    let _ = Scatter::no_rate;
    let _ = Scatter::no_lag;
    let _ = Scatter::no_dimensions;
    let _ = Scatter::placed_len;
    let _ = Scatter::missing_len;
    let _ = Scatter::total;
    let _ = Scatter::is_empty;
    let _ = Scatter::x_ticks;
    let _ = Scatter::y_ticks;
    let _ = Scatter::lag_axis_max;
    let _ = Scatter::width;
    let _ = Scatter::height;
    let _ = Scatter::box_width;
    let _ = Scatter::box_height;
    let _ = Scatter::truncation;
    let _ = truncation_note;
    let _ = scatter;
    let _ = marks;
    let _ = tally_density;
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::charts::scale::MAX_TICKS;

    const W: f64 = 300.0;
    const H: f64 = 200.0;

    fn s(label: &str, rate: Option<f64>, lag: Option<i64>) -> Sample {
        Sample::new(label, rate, lag)
    }

    fn plot(samples: &[Sample]) -> Scatter {
        scatter(samples, MAX_POINTS, W, H).expect("正常的绘图区")
    }

    /// 验收主条：缺一维的点单独归类，且落点在绘图区之外——不是画在 0 上。
    ///
    /// 补 0 的话「空值率算不出来」会贴在左边缘、「没有日期」会贴在下边缘，
    /// 两者读起来都像「很干净、刚更新过」。
    #[test]
    fn missing_dimensions_land_on_their_own_rails() {
        let samples = [
            s("齐全", Some(40.0), Some(120)),
            s("缺率", None, Some(400)),
            s("缺天", Some(30.0), None),
            s("都缺", None, None),
        ];
        let fig = plot(&samples);
        assert_eq!(fig.points().len(), 1, "只有两维齐全的进图心");
        assert_eq!(fig.no_rate().len(), 1);
        assert_eq!(fig.no_lag().len(), 1);
        assert_eq!(fig.no_dimensions().len(), 1);
        assert_eq!(fig.missing_len(), 3);
        assert_eq!(fig.placed_len(), 4);

        let no_rate = &fig.no_rate()[0];
        assert_eq!(no_rate.placement, Placement::NoRate);
        assert!(no_rate.x > W, "空值率未知的点必须挪到右轨道上");
        assert!(
            (no_rate.y - (H - H * 400.0 / fig.lag_axis_max())).abs() < 1e-9,
            "缺的那一维走轨道，已知的一维仍然是真值"
        );

        let no_lag = &fig.no_lag()[0];
        assert!(no_lag.y > H, "天数未知的点必须挪到下轨道上");
        assert!((no_lag.x - W * 0.3).abs() < 1e-9);

        let neither = &fig.no_dimensions()[0];
        assert!(neither.x > W && neither.y > H, "两维都缺落在右下角");

        // 三个轨道类与图心类是四个不同的类名，CSS 必须各给一条规则。
        let classes = [
            Placement::Plotted.class(),
            Placement::NoRate.class(),
            Placement::NoLag.class(),
            Placement::NoDimensions.class(),
        ];
        let mut unique = classes.to_vec();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), classes.len(), "轨道类名不许和图心撞");
        for class in classes {
            assert_ne!(class, "chart-scatter__pt--no-rate--no-both");
        }

        // 真正的 0 落在左下角，与轨道点分得开。
        let origin = plot(&[s("真 0", Some(0.0), Some(0))]);
        let p = &origin.points()[0];
        assert_eq!((p.x, p.y), (0.0, H), "0/0 就是左下角，不是轨道");
    }

    /// 验收点：越界值夹到边界上，原值仍留在字段里。
    /// 丢掉越界值，上游算错的那几条就安静地消失了。
    #[test]
    fn out_of_range_values_clamp_to_the_border() {
        let samples = [
            s("负率", Some(-12.0), Some(10)),
            s("超率", Some(140.0), Some(10)),
            s("负天", Some(10.0), Some(-5)),
            s("超天", Some(10.0), Some(4000)),
        ];
        let fig = plot(&samples);
        let by = |label: &str| {
            fig.points()
                .iter()
                .find(|p| p.label == label)
                .expect("都在图心")
                .clone()
        };
        assert_eq!(by("负率").x, 0.0);
        assert_eq!(by("超率").x, W);
        assert_eq!(by("负天").y, H);
        assert_eq!(by("超天").y, 0.0);
        for p in fig.points() {
            assert!((0.0..=W).contains(&p.x) && (0.0..=H).contains(&p.y));
        }
        assert_eq!(by("超率").rate, Some(140.0), "越界的是落点，读数照旧");
        assert_eq!(by("超天").lag, Some(4000));
    }

    /// 验收点：超过上限按真数截断，计数不许差一。
    #[test]
    fn over_the_cap_records_how_many_were_dropped() {
        let samples: Vec<Sample> = (0..505)
            .map(|i| {
                // 前 500 个里有 20 个缺维度，被截掉的 5 个里 3 个是画得出来的。
                let lag = if i % 25 == 0 { None } else { Some(i as i64) };
                s(&format!("条目{i}"), Some(i as f64 % 100.0), lag)
            })
            .collect();
        let fig = scatter(&samples, 999, W, H).expect("正常的绘图区");
        assert_eq!(fig.placed_len(), MAX_POINTS, "limit 再大也不能超过上限");
        assert_eq!(fig.placed_len() + 5, fig.total(), "总数是原样 505");

        let t = fig.truncation().expect("被截掉就必须有说明");
        assert_eq!(t.hidden, 5);
        assert_eq!(t.hidden_plottable, 4, "被截掉的 500..=504 里只有 500 缺天");

        let note = truncation_note(Some(t)).expect("有截断就有话");
        assert!(note.contains("另有 5 个"), "说明要写真数：{note}");
        assert!(note.contains("其中 4 个两维齐全"), "{note}");
        assert!(note.contains("500"), "上限也要写出来：{note}");
    }

    #[test]
    fn exactly_at_the_cap_has_no_note() {
        let samples: Vec<Sample> = (0..MAX_POINTS)
            .map(|i| s(&format!("条目{i}"), Some(10.0), Some(i as i64)))
            .collect();
        let fig = plot(&samples);
        assert_eq!(fig.placed_len(), MAX_POINTS);
        assert_eq!(fig.truncation(), None);
        assert_eq!(truncation_note(None), None);
    }

    /// 截断是「按目录顺序取前 N 个」，不是随机也不是按值挑：否则同一批数据
    /// 两次跑批、两个读者看到的图不一样。
    #[test]
    fn truncation_keeps_the_first_entries_in_order() {
        let samples: Vec<Sample> = (0..8)
            .map(|i| s(&format!("条目{i}"), Some(10.0), Some(100 - i as i64)))
            .collect();
        let fig = scatter(&samples, 3, W, H).expect("正常的绘图区");
        let labels: Vec<&str> = fig.points().iter().map(|p| p.label.as_str()).collect();
        assert_eq!(labels, ["条目0", "条目1", "条目2"]);
    }

    #[test]
    fn limit_zero_still_places_one_point() {
        let samples: Vec<Sample> = (0..5)
            .map(|i| s(&format!("条目{i}"), Some(10.0), Some(10)))
            .collect();
        let fig = scatter(&samples, 0, W, H).expect("正常的绘图区");
        assert_eq!(fig.placed_len(), 1);
        assert_eq!(fig.truncation().map(|t| t.hidden), Some(4));
    }

    /// 验收点：空输入不 panic，也不留一条空说明。
    #[test]
    fn empty_input_is_an_empty_figure() {
        let fig = plot(&[]);
        assert!(fig.is_empty());
        assert_eq!(fig.placed_len(), 0);
        assert_eq!(fig.missing_len(), 0);
        assert_eq!(fig.total(), 0);
        assert_eq!(fig.truncation(), None);
        // 一条数据也没有时轴仍然要成形：空图好过没有轴的图。
        assert!(!fig.x_ticks().is_empty());
        assert_eq!(fig.lag_axis_max(), MIN_LAG_DAYS, "没数据时纵轴托底");
    }

    /// NaN / ±∞ 能参与比较却给不出坐标，必须按缺失走。
    #[test]
    fn non_finite_rates_are_treated_as_missing() {
        let samples = [
            s("nan", Some(f64::NAN), Some(10)),
            s("inf", Some(f64::INFINITY), Some(10)),
            s("齐全", Some(10.0), Some(10)),
        ];
        let fig = plot(&samples);
        assert_eq!(fig.points().len(), 1);
        assert_eq!(fig.no_rate().len(), 2);
        for p in fig.no_rate() {
            assert!(p.x > W && p.x.is_finite() && p.y.is_finite());
            assert_eq!(p.rate_text(), NO_DATA);
        }
    }

    /// 重叠只加深墨色，不动位置：两次算出来的坐标必须逐字相等。
    #[test]
    fn overlap_deepens_without_moving_the_point() {
        let samples: Vec<Sample> = (0..40).map(|_| s("同一点", Some(50.0), Some(60))).collect();
        let fig = plot(&samples);
        let first = &fig.points()[0];
        assert!(
            fig.points()
                .iter()
                .all(|p| p.x == first.x && p.y == first.y),
            "抖动过的坐标不再是数据"
        );
        assert_eq!(fig.points()[0].density, MAX_DENSITY, "40 个点叠在一格");
        assert!(fig.points().iter().all(|p| p.density <= MAX_DENSITY));
        assert_eq!(density_class(1), "chart-scatter__pt--d1");
        assert_eq!(density_class(0), "chart-scatter__pt--d1", "0 也要有档");
        assert_ne!(density_class(2), density_class(4));
        assert_eq!(density_class(99), density_class(MAX_DENSITY));
    }

    /// 只有两维完全相同的点才算重叠：6px 以内的邻近点可以同档，位置仍然不同。
    #[test]
    fn neighbouring_points_share_a_cell_but_not_a_position() {
        let samples = [
            s("甲", Some(10.0), Some(100)),
            s("乙", Some(11.0), Some(100)),
        ];
        let fig = plot(&samples);
        assert_eq!(fig.points()[0].density, 2);
        assert_ne!(fig.points()[0].x, fig.points()[1].x);
    }

    /// 刻度走的是公共 scale：不自己造 nice ticks，也不越出绘图区。
    #[test]
    fn ticks_come_from_the_shared_scale_and_stay_in_the_box() {
        let fig = plot(&[s("甲", Some(40.0), Some(500))]);
        assert!(!fig.x_ticks().is_empty() && !fig.y_ticks().is_empty());
        assert!(fig.x_ticks().len() <= MAX_TICKS && fig.y_ticks().len() <= MAX_TICKS);
        assert!(
            fig.x_ticks()
                .iter()
                .all(|t| t.value >= 0.0 && t.value <= RATE_MAX && t.pos <= W + 1e-9),
            "横轴刻度只在 0–100% 之间"
        );
        assert!(
            fig.y_ticks()
                .iter()
                .all(|t| t.pos >= -1e-9 && t.pos <= H + 1e-9),
            "纵轴刻度不许越出高度"
        );
        assert!(fig.x_ticks().iter().all(|t| !t.label.is_empty()));
        // 纵轴翻过：值越大 pos 越小。
        for w in fig.y_ticks().windows(2) {
            assert!(w[1].value > w[0].value && w[1].pos < w[0].pos);
        }
    }

    /// 全批都很新时纵轴托底，3 天与 5 天不会被拉满一张图。
    #[test]
    fn small_lags_are_lifted_to_the_floor() {
        let fig = plot(&[s("甲", Some(1.0), Some(3)), s("乙", Some(2.0), Some(5))]);
        assert_eq!(fig.lag_axis_max(), MIN_LAG_DAYS);
        let top = fig.points()[1].y;
        assert!(top > H / 2.0, "5 天不该贴顶：{top}");
    }

    /// 画布尺寸与落点类型的读数：视图取 viewBox 与类名都靠这几个。
    #[test]
    fn accessors_describe_the_box_and_the_placement() {
        let fig = plot(&[s("甲", Some(10.0), Some(10))]);
        assert_eq!(fig.width(), W);
        assert_eq!(fig.height(), H);
        assert_eq!(fig.box_width(), W + RAIL_PX, "画布要连轨道一起量");
        assert_eq!(fig.box_height(), H + RAIL_PX);
        let p = &fig.points()[0];
        assert!(p.placement.is_plotted());
        assert!(!Placement::NoDimensions.is_plotted());
        assert_eq!(p.density_class(), density_class(p.density));
    }

    /// 读屏的那一句必须同时带两个坐标；缺失的那一维念破折号。
    #[test]
    fn aria_reads_both_coordinates() {
        let fig = plot(&[s("鹿西乡·水质", Some(42.5), Some(400))]);
        let aria = fig.points()[0].aria();
        assert!(aria.contains("鹿西乡·水质"));
        assert!(aria.contains("42.5%"));
        assert!(aria.contains("400 天"), "{aria}");
        assert_eq!(fig.points()[0].rate_text(), "42.5%");

        let broken = plot(&[s("缺天", Some(30.0), None)]);
        assert!(broken.no_lag()[0].aria().contains(NO_DATA));
        assert!(broken.no_lag()[0].lag_text() == NO_DATA);
    }

    /// 尺寸与名字的错误各自指得出来，而且能直接给人看。
    #[test]
    fn bad_boxes_and_blank_labels_are_rejected() {
        let samples = [s("甲", Some(1.0), Some(1))];
        assert_eq!(
            scatter(&samples, MAX_POINTS, 0.0, H),
            Err(ScatterError::EmptyBox)
        );
        assert_eq!(
            scatter(&samples, MAX_POINTS, W, -1.0),
            Err(ScatterError::EmptyBox)
        );
        assert_eq!(
            scatter(&samples, MAX_POINTS, W, f64::NAN),
            Err(ScatterError::EmptyBox)
        );
        let blank = [s("  ", Some(1.0), Some(1))];
        assert_eq!(
            scatter(&blank, MAX_POINTS, W, H),
            Err(ScatterError::EmptyLabel { at: 0 })
        );
        assert!(ScatterError::EmptyLabel { at: 2 }.to_string().contains('2'));
    }

    /// 图注只许说清轨道，不许把缺失说成 0。
    #[test]
    fn missing_note_explains_the_rails() {
        assert!(MISSING_NOTE.contains("轨道"));
        assert!(MISSING_NOTE.contains("不补 0"));
        assert!(X_LABEL.contains("空值率") && Y_LABEL.contains("滞后"));
    }

    // ---- 样式对账：类名在这里，规则在 scatter.css，两边不许脱节 ----

    const SCATTER_CSS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/style/charts/scatter.css");
    const MAIN_CSS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/style/main.css");

    fn read(path: &str) -> String {
        std::fs::read_to_string(path).unwrap_or_else(|e| panic!("读取 {path} 失败：{e}"))
    }

    /// 函数给出的每一个类名都必须有规则：少一条的类会在页面上退回默认实底，
    /// 表现为「有几档没上色」，而且不报错。
    #[test]
    fn every_class_has_a_rule() {
        let css = read(SCATTER_CSS);
        for placement in [
            Placement::Plotted,
            Placement::NoRate,
            Placement::NoLag,
            Placement::NoDimensions,
        ] {
            assert!(
                css.contains(&format!(".{}", placement.class())),
                "scatter.css 缺少 .{}",
                placement.class()
            );
        }
        for density in 1..=MAX_DENSITY {
            assert!(
                css.contains(&format!(".{}", density_class(density))),
                "scatter.css 缺浓度档 .{}",
                density_class(density)
            );
        }
    }

    /// 颜色只走 token：这一份样式里不许出现色值字面量。
    /// 写死一个 `#333` 之后深色主题下档位深浅看着都对，只有字渐渐看不清。
    #[test]
    fn colours_are_tokens_only() {
        let css = read(SCATTER_CSS);
        assert!(!css.contains('#'), "scatter.css 里有色值字面量");
        assert!(!css.contains("--ink-3"), "没有 --ink-3 这个令牌");
        assert!(css.contains("--chart-1"), "图心点用 --chart-1");
        assert!(css.contains("--line"), "网格与轨道用 --line 系");
        assert!(css.contains("--muted"), "标签用 --muted");
    }

    /// 轨道点必须换形状（空心 + 虚线），不能只换颜色：
    /// 只靠颜色区分的话，三档轨道在色弱眼里就是同一堆点。
    #[test]
    fn rail_points_change_shape_not_only_colour() {
        let css = read(SCATTER_CSS);
        for class in [
            Placement::NoRate.class(),
            Placement::NoLag.class(),
            Placement::NoDimensions.class(),
        ] {
            let start = css
                .find(&format!(".{class}"))
                .unwrap_or_else(|| panic!("缺少 .{class}"));
            let body = &css[start..];
            let body = &body[..body.find('}').expect("规则没有闭合")];
            assert!(
                body.contains("fill") && body.contains("stroke-dasharray"),
                ".{class} 只换了颜色，看不出「图外」"
            );
        }
    }

    #[test]
    fn stylesheet_is_imported() {
        let main = read(MAIN_CSS);
        assert!(
            main.contains("./charts/scatter.css"),
            "scatter.css 没接进 main.css，样式写了也没人用"
        );
    }
}
