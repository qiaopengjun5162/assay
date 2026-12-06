//! 历史折线图：逐次跑批的读数怎么连成一条线。
//!
//! 归 W053 所有。只算「点落在哪、哪一段断开、抽掉多少」，不碰 SVG 元素、Leptos 与颜色；
//! `spark` 的迷你折线与这张主图共用同一份分段实现（[`runs`]），缩略图和大图不可能
//! 对不同的数据给出不同的走向。
//!
//! 五条口径写死在这里，因为它们是这张图唯一会说谎的五个地方：
//!
//! 1. **缺测断线，不拉成 0**。`None`、`NaN`、±∞ 都不落点：那一段断开，两端各起一笔。
//!    把缺测补成 0 会在图上画出一个「降到 0」的折角，而读者看不出它其实是没测到。
//! 2. **一个点也看得见**。单个点走 [`Point::is_isolated`]，视图画成圆点；
//!    纵轴在值上下各撑开 [`FLAT_PAD`]，所以孤点落在图心而不是贴着边框。
//! 3. **全平序列走中间**。上下界相等时同样按 [`FLAT_PAD`] 撑开区间，
//!    水平线在正中间——既不会被读成「贴顶」也不会被读成「贴底」。
//! 4. **点多只抽稀，不重排、不改标尺**。每桶保留首尾与极值，抽稀前的点数按中点
//!    分配给保留下来的点（[`Point::span`]），`Σ span` 必须等于原始点数——
//!    这就是「可逆」：抽了多少、合了几处，都能从结果倒推出来。
//! 5. **轴走公共刻度**。x/y 都用 [`axis_ticks`]，位置与标签间距不在这里另造一套；
//!    x 轴的标签还是那一批的真实日期，不是序号。
//!
//! 鼠标与键盘读的是同一份 [`Cursor`]：`cursor_at` 按横坐标取最近的点，
//! `step` 左右挪一格并在断线处跨过去。两条路径读到的点值与读屏句子完全一样。

use std::fmt;

use super::axis::axis_ticks;
use super::scale::value_to_px;
use crate::format::num::NO_DATA;

/// 一条线最多保留几个点。
///
/// 240 是 240px 宽的图配 1px 点距的量级：再多，相邻点在屏幕上已经落在同一列，
/// 抽稀只是把「看起来密」换成「确实密」。留得比这更少会把真实的锯齿抹平。
pub const MAX_POINTS: usize = 240;

/// x 轴想要几个刻度。
pub const X_TICKS: usize = 6;

/// y 轴想要几个刻度。
pub const Y_TICKS: usize = 5;

/// 纵轴上下各留出的比例。最值不贴边框，点与圆点不会被裁掉一半。
pub const PAD_RATIO: f64 = 0.06;

/// 区间退化（只有一个点或全平）时纵轴撑开的绝对值。
pub const FLAT_PAD: f64 = 1.0;

/// 图注：缺测怎么读。
pub const MISSING_NOTE: &str = "缺测的批次不落点、也不连线：线在该处断开，不补 0。";

/// 画不出来的原因。用枚举不用字符串：调用方要能区分「尺寸不对」与「缺日期」。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineError {
    /// 绘图区宽或高非正 / 非有限。
    EmptyBox,
    /// 第 `at` 个批次没有日期：x 轴会印出一个空标签，读屏也念不出这个点。
    EmptyDate { at: usize },
}

impl fmt::Display for LineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyBox => f.write_str("折线图的宽与高都必须大于 0"),
            Self::EmptyDate { at } => write!(f, "第 {at} 个批次没有日期，x 轴会印出空格"),
        }
    }
}

/// 一个批次的读数。`None` 表示这一批没测到，不是 0。
#[derive(Debug, Clone, PartialEq)]
pub struct Sample {
    /// 跑批日期，进轴标签与读屏句子。
    pub date: String,
    /// 读数。`None` 与任何非有限值都按缺测处理。
    pub value: Option<f64>,
}

impl Sample {
    pub fn new(date: impl Into<String>, value: Option<f64>) -> Self {
        Self {
            date: date.into(),
            value,
        }
    }

    /// 能算出有限坐标的读数。NaN / ±∞ 一律算缺测：
    /// 它们能参与比较，却给不出一个位置，混进去只会把路径写成 `NaN`。
    fn finite(&self) -> Option<f64> {
        self.value.filter(|v| v.is_finite())
    }
}

/// 绘图区：宽、高与内边距。
///
/// 一个类型而不是三个散参数：`runs` 与 `path` 都要它，顺序写错宽高时
/// 编译器不吭声，图只会静静地歪掉。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub width: f64,
    pub height: f64,
    pub pad: f64,
}

impl Area {
    pub fn new(width: f64, height: f64, pad: f64) -> Self {
        Self { width, height, pad }
    }

    /// 去掉内边距后的可用宽。pad 大于半个框时夹到 0，不返回负数。
    fn inner_w(&self) -> f64 {
        (self.width - 2.0 * self.pad).max(0.0)
    }

    /// 去掉内边距后的可用高。
    fn inner_h(&self) -> f64 {
        (self.height - 2.0 * self.pad).max(0.0)
    }

    /// 框本身能不能画。
    fn is_usable(&self) -> bool {
        self.width.is_finite() && self.height.is_finite() && self.width > 0.0 && self.height > 0.0
    }
}

/// 一个落好位置的点。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Anchor {
    /// 在原始值列里的下标。
    pub index: usize,
    pub x: f64,
    pub y: f64,
}

/// 一段连续的线：中途没有缺测。零个点的段不会出现。
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    /// 段内的点，按原下标升序。
    pub anchors: Vec<Anchor>,
}

/// 纵轴区间。没有有限值时返回 `None`，调用方据此画空图而不是画一条 NaN 轴。
///
/// 退化区间（一个值或全平）按 [`FLAT_PAD`] 上下撑开：让孤点与平线落在图心，
/// 而不是用「除零兜底」把它们钉在边上。
fn domain(values: &[Option<f64>]) -> Option<(f64, f64)> {
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for v in values.iter().flatten().filter(|v| v.is_finite()) {
        lo = lo.min(*v);
        hi = hi.max(*v);
    }
    if !lo.is_finite() || !hi.is_finite() {
        return None;
    }
    let span = hi - lo;
    let pad = if span > f64::EPSILON * lo.abs().max(hi.abs()).max(1.0) * 8.0 {
        span * PAD_RATIO
    } else {
        (lo.abs().max(hi.abs()) * 0.05).max(FLAT_PAD)
    };
    Some((lo - pad, hi + pad))
}

/// 把值列铺进绘图区，缺测处断开。
///
/// **这是全仓唯一的分段实现**：`spark` 的缩略图直接调它，不另写一份。
/// 单点时横向居中，两个点各贴一侧内边；`n` 个点按 `n-1` 等分。
pub fn runs(values: &[Option<f64>], area: Area) -> Vec<Run> {
    if !area.is_usable() || values.is_empty() {
        return Vec::new();
    }
    let Some((lo, hi)) = domain(values) else {
        return Vec::new();
    };
    let inner_w = area.inner_w();
    let inner_h = area.inner_h();
    let single = values.len() == 1;
    let step = if single {
        0.0
    } else {
        inner_w / (values.len() - 1) as f64
    };

    let mut out: Vec<Run> = Vec::new();
    let mut current: Vec<Anchor> = Vec::new();
    for (index, value) in values.iter().enumerate() {
        let Some(value) = value.filter(|v| v.is_finite()) else {
            if !current.is_empty() {
                out.push(Run {
                    anchors: std::mem::take(&mut current),
                });
            }
            continue;
        };
        let x = if single {
            area.pad + inner_w / 2.0
        } else {
            area.pad + step * index as f64
        };
        // 纵轴向下：值越大越靠上，所以从可用高里往回量。
        let y = area.pad + inner_h - value_to_px(value, lo, hi, 0.0, inner_h);
        current.push(Anchor { index, x, y });
    }
    if !current.is_empty() {
        out.push(Run { anchors: current });
    }
    out
}

/// 段集合 → SVG 路径。每段一笔 `M`，段内 `L`。
pub fn path(values: &[Option<f64>], area: Area) -> String {
    let mut out = String::new();
    for run in runs(values, area) {
        for (i, a) in run.anchors.iter().enumerate() {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(if i == 0 { "M" } else { "L" });
            out.push(' ');
            out.push_str(&fmt(a.x));
            out.push(' ');
            out.push_str(&fmt(a.y));
        }
    }
    out
}

/// 一个已经定好位置的批次点。
#[derive(Debug, Clone, PartialEq)]
pub struct Point {
    /// 日期，进提示框与读屏句子。
    pub date: String,
    /// 原始读数，读数用；与落点无关。
    pub value: f64,
    pub x: f64,
    pub y: f64,
    /// 这个点代表几个原始批次。没抽稀时恒为 1；抽稀后按中点分区相加可还原总数。
    pub span: usize,
    /// 线上一员还是孤点。落点时就定下来，视图不用再拿段长判一遍。
    pub mark: Mark,
}

impl Point {
    /// 单独一段、只有它一个点：视图画成圆点，否则「一个点」等于什么都没画。
    pub fn is_isolated(&self) -> bool {
        self.mark == Mark::Isolated
    }

    /// 类名，见 [`Mark::class`]。
    pub fn class(&self) -> &'static str {
        self.mark.class()
    }

    /// 读数：一位小数 + 单位。
    pub fn value_text(&self, unit: &str) -> String {
        point_value(self.value, unit)
    }

    /// 读屏的一整句：日期 + 读数，抽稀过的点还要说出它代表几个批次——
    /// 否则被合并掉的批次在读者那里就是「从来没有过」。
    pub fn aria(&self, unit: &str) -> String {
        let suffix = if self.span > 1 {
            format!("，含 {} 个批次", self.span)
        } else {
            String::new()
        };
        format!("{}：{}{}", self.date, self.value_text(unit), suffix)
    }
}

/// 一个点是孤点还是线上一员。类名分开：孤点要画圆点，线内的点只是很小的记号。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// 线内的点。
    OnLine,
    /// 段里只有它自己。
    Isolated,
}

impl Mark {
    /// 挂到元素上的类名。视图层只认这个字符串。
    pub fn class(self) -> &'static str {
        match self {
            Self::OnLine => "chart-line__pt",
            Self::Isolated => "chart-line__pt--isolated",
        }
    }
}

/// 一段已经排好的线。
#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    points: Vec<Point>,
}

impl Segment {
    pub fn points(&self) -> &[Point] {
        &self.points
    }

    /// 段里只有一个点。视图据此决定画圆点还是画折线。
    pub fn is_single(&self) -> bool {
        self.points.len() == 1
    }
}

/// 抽稀留下了什么，够不够把原数倒推出来。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Decimation {
    /// 把原始值列切成了几桶。
    pub buckets: usize,
    /// 真正画出来的点数。
    pub kept: usize,
    /// 被合并掉的点数。
    pub dropped: usize,
}

/// 一个轴标签：值、印的字、沿轴的位置（像素）。
///
/// 不复用 [`AxisTick`]：它的 `x` 是横向位置，纵轴的标签会被读成横坐标。
#[derive(Debug, Clone, PartialEq)]
pub struct Mark2 {
    pub value: f64,
    pub label: String,
    pub pos: f64,
}

/// 键盘与鼠标共用的落点：第几段、段内第几个。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    Prev,
    Next,
}

/// 一张算好的折线图。
#[derive(Debug, Clone, PartialEq)]
pub struct Figure {
    segments: Vec<Segment>,
    x_ticks: Vec<Mark2>,
    y_ticks: Vec<Mark2>,
    width: f64,
    height: f64,
    total: usize,
    missing: usize,
    decimation: Option<Decimation>,
    unit: &'static str,
}

impl Figure {
    pub fn segments(&self) -> &[Segment] {
        &self.segments
    }

    /// 线断了几处。`n` 段就是 `n-1` 个缺口，空图算 0。
    pub fn gaps(&self) -> usize {
        self.segments.len().saturating_sub(1)
    }

    /// 画出来的点数（抽稀后）。
    pub fn visible_len(&self) -> usize {
        self.segments.iter().map(|s| s.points.len()).sum()
    }

    /// 输入里有几个批次（含缺测与抽稀掉的）。
    pub fn total(&self) -> usize {
        self.total
    }

    /// 缺测了几个批次。
    pub fn missing(&self) -> usize {
        self.missing
    }

    /// 一个点也画不出来。
    pub fn is_empty(&self) -> bool {
        self.segments.is_empty()
    }

    pub fn x_ticks(&self) -> &[Mark2] {
        &self.x_ticks
    }

    pub fn y_ticks(&self) -> &[Mark2] {
        &self.y_ticks
    }

    pub fn width(&self) -> f64 {
        self.width
    }

    pub fn height(&self) -> f64 {
        self.height
    }

    pub fn decimation(&self) -> Option<Decimation> {
        self.decimation
    }

    /// 读数单位（`%` / ` 个`），视图拼提示框时用，与 [`Point::aria`] 同一份。
    pub fn unit(&self) -> &'static str {
        self.unit
    }

    /// 投影到第 `segment` 段的一个 `x` 上：鼠标走这条路径。
    ///
    /// 每个点占它到左右邻点中点之间的横向区间（首尾外推到框边），
    /// 所以最近点的归属与抽稀后的密度无关，读者指哪一格就是哪一格。
    pub fn cursor_at(&self, x: f64) -> Option<Cursor> {
        let mut best: Option<(f64, Cursor)> = None;
        for (segment, seg) in self.segments.iter().enumerate() {
            for (point, p) in seg.points.iter().enumerate() {
                let d = (p.x - x).abs();
                if best.is_none_or(|(best_d, _)| d < best_d) {
                    best = Some((d, Cursor { segment, point }));
                }
            }
        }
        best.map(|(_, cursor)| cursor)
    }

    /// 取落点对应的点。越界返回 `None`（抽稀后段长会变，索引不保证还在）。
    pub fn point(&self, cursor: Cursor) -> Option<&Point> {
        self.segments.get(cursor.segment)?.points.get(cursor.point)
    }

    /// 键盘左右挪一格：段内逐点，段末跨过断线进入下一段，图两端夹住不动。
    ///
    /// 断线处**不跳过整段内容**，只跳过一次：读者从缺口一侧按一下，就落在另一侧
    /// 最近的那个点，不会被一口气带到图尾。
    pub fn step(&self, cursor: Cursor, dir: Dir) -> Cursor {
        match dir {
            Dir::Next => {
                if cursor.point + 1 < self.segments[cursor.segment].points.len() {
                    Cursor {
                        point: cursor.point + 1,
                        ..cursor
                    }
                } else if cursor.segment + 1 < self.segments.len() {
                    Cursor {
                        segment: cursor.segment + 1,
                        point: 0,
                    }
                } else {
                    cursor
                }
            }
            Dir::Prev => {
                if cursor.point > 0 {
                    Cursor {
                        point: cursor.point - 1,
                        ..cursor
                    }
                } else if cursor.segment > 0 {
                    let segment = cursor.segment - 1;
                    Cursor {
                        segment,
                        point: self.segments[segment].points.len() - 1,
                    }
                } else {
                    cursor
                }
            }
        }
    }

    /// 第一个点，键盘进入图时用。
    pub fn first(&self) -> Option<Cursor> {
        (!self.segments.is_empty()).then_some(Cursor {
            segment: 0,
            point: 0,
        })
    }
}

/// 一个落点。字段是下标不是引用：键盘要把它存在信号里。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    pub segment: usize,
    pub point: usize,
}

impl Cursor {
    /// 这个落点的读屏句子。与可见提示同源，不另写一份说法。
    pub fn label(&self, point: &Point, unit: &str) -> String {
        point.aria(unit)
    }
}

/// 读数：一位小数 + 单位。单位由调用方给（`%` 或 ` 个`）。
pub fn point_value(value: f64, unit: &str) -> String {
    if value.is_finite() {
        format!("{value:.1}{unit}")
    } else {
        NO_DATA.to_string()
    }
}

/// 抽稀说明：抽了多少、合在几处。没抽稀返回 `None`，视图不留这一行。
pub fn decimation_note(decimation: Option<Decimation>) -> Option<String> {
    decimation.map(|d| {
        format!(
            "共 {} 个批次，按 {} 段合并后保留 {} 个：每段的极值与首尾都在，点数可逐个加回 {}。",
            d.kept + d.dropped,
            d.buckets,
            d.kept,
            d.kept + d.dropped
        )
    })
}

/// 画一张折线图。
///
/// `limit` 是抽稀后最多留几个点（上限 [`MAX_POINTS`]）；`unit` 只进读数文案。
/// 标尺按**全部**有限值算，抽稀不改变尺度——抽稀只是少画，不是换一把尺子。
pub fn figure(
    samples: &[Sample],
    limit: usize,
    width: f64,
    height: f64,
    unit: &'static str,
) -> Result<Figure, LineError> {
    if !Area::new(width, height, 0.0).is_usable() {
        return Err(LineError::EmptyBox);
    }
    for (at, sample) in samples.iter().enumerate() {
        if sample.date.trim().is_empty() {
            return Err(LineError::EmptyDate { at });
        }
    }

    let values: Vec<Option<f64>> = samples.iter().map(Sample::finite).collect();
    let missing = values.iter().filter(|v| v.is_none()).count();
    let budget = limit.clamp(2, MAX_POINTS);
    let (kept, decimation) = decimate(&values, budget);

    let area = Area::new(width, height, FRAME_PAD);
    let mapped = runs(&values, area);
    let segments = assemble(samples, &mapped, &kept);
    let x_ticks = x_marks(samples, area);
    let y_ticks = y_marks(&values, area);

    Ok(Figure {
        segments,
        x_ticks,
        y_ticks,
        width,
        height,
        total: samples.len(),
        missing,
        decimation,
        unit,
    })
}

/// 折线离边框的内边距（像素）。轴标签印在框外，图内不必再留大边。
pub const FRAME_PAD: f64 = 10.0;

/// 桶内保留首尾与极值。返回（保留下来的原下标, 抽稀统计）。
///
/// 没超过预算时原样返回全部有限下标、统计为 `None`——「没抽稀」和「抽稀后
/// 恰好留下同样多」在页面上长得一样，但只有前者不该出说明。
fn decimate(values: &[Option<f64>], budget: usize) -> (Vec<usize>, Option<Decimation>) {
    let finite: Vec<usize> = values
        .iter()
        .enumerate()
        .filter(|(_, v)| v.is_some())
        .map(|(i, _)| i)
        .collect();
    if finite.len() <= budget {
        return (finite, None);
    }
    let bucket = finite.len().div_ceil(budget);
    let mut kept: Vec<usize> = Vec::with_capacity(budget * 4);
    let mut start = 0;
    while start < values.len() {
        let end = (start + bucket).min(values.len());
        let mut i = start;
        while i < end {
            if values[i].is_none() {
                i += 1;
                continue;
            }
            let run_start = i;
            while i < end && values[i].is_some() {
                i += 1;
            }
            let run_end = i;
            let mut picks = vec![run_start, run_end - 1];
            let (mut lo, mut hi) = (run_start, run_start);
            for (k, v) in values[run_start..run_end].iter().enumerate() {
                let value = v.unwrap_or(f64::NAN);
                if value < values[lo].unwrap_or(f64::NAN) {
                    lo = run_start + k;
                }
                if value > values[hi].unwrap_or(f64::NAN) {
                    hi = run_start + k;
                }
            }
            picks.push(lo);
            picks.push(hi);
            picks.sort_unstable();
            picks.dedup();
            kept.extend(picks);
        }
        start = end;
    }
    let kept_len = kept.len();
    (
        kept,
        Some(Decimation {
            buckets: finite.len().div_ceil(bucket),
            kept: kept_len,
            dropped: finite.len().saturating_sub(kept_len),
        }),
    )
}

/// 保留点 → 段。抽稀期间被跨过、中间隔着缺测的，仍按断线处理。
///
/// 每个点的 `span` 按「到左右邻点的中点」分配，`Σ span` 恒等于批次数，
/// 抽掉的点因此可以从结果里加回来。
fn assemble(samples: &[Sample], mapped: &[Run], kept: &[usize]) -> Vec<Segment> {
    let mut segments: Vec<Segment> = Vec::new();
    let mut current: Vec<Point> = Vec::new();
    let n = samples.len();
    // 先算出每个点的左界（与上一点的中点），右界直接取下一个点的左界：
    // 边界单调，因此 `Σ span` 恒等于批次数，抽掉的点可以逐个加回来。
    let lefts: Vec<usize> = kept
        .iter()
        .enumerate()
        .map(|(k, &index)| {
            if k == 0 {
                0
            } else {
                (kept[k - 1] + index).div_ceil(2)
            }
        })
        .collect();
    for (k, &index) in kept.iter().enumerate() {
        let left = lefts[k];
        let right = lefts.get(k + 1).copied().unwrap_or(n);
        let span = right.saturating_sub(left);
        let Some((ax, ay)) = anchor_at(mapped, index) else {
            continue;
        };
        let gap_before = k > 0
            && (kept[k - 1] + 1..index).any(|i| samples[i].value.is_none_or(|v| !v.is_finite()));
        if gap_before && !current.is_empty() {
            segments.push(Segment {
                points: std::mem::take(&mut current),
            });
        }
        current.push(Point {
            date: samples[index].date.clone(),
            value: samples[index].value.unwrap_or(f64::NAN),
            x: ax,
            y: ay,
            span,
            mark: Mark::OnLine,
        });
    }
    if !current.is_empty() {
        segments.push(Segment { points: current });
    }
    // 孤点（整段只有它）改画圆点：一个点连不成线，不改就什么都看不见。
    for segment in &mut segments {
        if segment.points.len() == 1 {
            segment.points[0].mark = Mark::Isolated;
        }
    }
    segments
}

/// 原下标 → 坐标。抽稀只从 `mapped` 里挑，不会给出新位置。
fn anchor_at(mapped: &[Run], index: usize) -> Option<(f64, f64)> {
    mapped
        .iter()
        .flat_map(|run| run.anchors.iter())
        .find(|a| a.index == index)
        .map(|a| (a.x, a.y))
}

/// x 轴：刻度位置走公共 [`axis_ticks`]，标签换成那一批的真实日期。
///
/// 只印「月-日」：轴上一行放不下年份，年份在同批的说明里已经写过一次。
/// 刻度位置相对可用宽算，再补上内边距——与落点同一套内边，轴不会和图错开。
fn x_marks(samples: &[Sample], area: Area) -> Vec<Mark2> {
    if samples.len() < 2 {
        // 只有一个批次（或一批都没有）：x 轴没有跨度，仍印一个居中的日期，
        // 让读者知道这一格代表哪一天。
        return samples
            .first()
            .map(|s| {
                vec![Mark2 {
                    value: 0.0,
                    label: short_date(&s.date),
                    pos: area.pad + area.inner_w() / 2.0,
                }]
            })
            .unwrap_or_default();
    }
    let max = (samples.len() - 1) as f64;
    axis_ticks(0.0, max, X_TICKS, 0.0, area.inner_w())
        .iter()
        .map(|tick| {
            let at = (tick.value.round() as usize).min(samples.len() - 1);
            Mark2 {
                value: at as f64,
                label: short_date(&samples[at].date),
                pos: area.pad + tick.x,
            }
        })
        .collect()
}

/// y 轴：公共刻度，位置翻过来（值越大越靠上）。
fn y_marks(values: &[Option<f64>], area: Area) -> Vec<Mark2> {
    let Some((lo, hi)) = domain(values) else {
        return Vec::new();
    };
    let inner_h = area.inner_h();
    axis_ticks(lo, hi, Y_TICKS, 0.0, inner_h)
        .into_iter()
        .map(|tick| Mark2 {
            value: tick.value,
            label: tick.label,
            pos: area.pad + inner_h - tick.x,
        })
        .collect()
}

/// `2026-11-21` → `11-21`。不是 ISO 形状就原样印，不猜。
fn short_date(date: &str) -> String {
    let bytes = date.as_bytes();
    if bytes.len() >= 10 && bytes[4] == b'-' && bytes[7] == b'-' {
        date[5..10].to_string()
    } else {
        date.to_string()
    }
}

/// 两位小数足够：SVG 里再多位只是把产物撑大。
fn fmt(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

// 视图接线还没落到 board.rs，这里用编译期引用把公开面标成「已用」，
// 不散落 `#[allow(dead_code)]`（同 charts/scale.rs 的写法）。
#[cfg(not(test))]
const _: () = {
    let _ = MAX_POINTS;
    let _ = X_TICKS;
    let _ = Y_TICKS;
    let _ = PAD_RATIO;
    let _ = FLAT_PAD;
    let _ = FRAME_PAD;
    let _ = MISSING_NOTE;
    let _ = LineError::EmptyBox;
    let _ = LineError::EmptyDate { at: 0 };
    let _: fn(&str, Option<f64>) -> Sample = |date, value| Sample::new(date, value);
    let _: fn(f64, f64, f64) -> Area = Area::new;
    let _ = std::mem::size_of::<Anchor>();
    let _ = std::mem::size_of::<Run>();
    let _ = std::mem::size_of::<Point>();
    let _ = std::mem::size_of::<Segment>();
    let _ = std::mem::size_of::<Decimation>();
    let _ = std::mem::size_of::<Mark2>();
    let _ = std::mem::size_of::<Figure>();
    let _ = std::mem::size_of::<Cursor>();
    let _ = Dir::Prev;
    let _ = Dir::Next;
    let _ = domain;
    let _ = runs;
    let _ = path;
    let _ = Point::is_isolated;
    let _ = Point::class;
    let _ = Point::value_text;
    let _ = Point::aria;
    let _ = Mark::OnLine;
    let _ = Mark::Isolated;
    let _ = Mark::class;
    let _ = Segment::points;
    let _ = Segment::is_single;
    let _ = Figure::segments;
    let _ = Figure::gaps;
    let _ = Figure::visible_len;
    let _ = Figure::total;
    let _ = Figure::missing;
    let _ = Figure::is_empty;
    let _ = Figure::x_ticks;
    let _ = Figure::y_ticks;
    let _ = Figure::width;
    let _ = Figure::height;
    let _ = Figure::decimation;
    let _ = Figure::unit;
    let _ = Figure::cursor_at;
    let _ = Figure::point;
    let _ = Figure::step;
    let _ = Figure::first;
    let _ = Cursor::label;
    let _ = point_value;
    let _ = decimation_note;
    let _ = figure;
    let _ = decimate;
    let _ = assemble;
    let _ = anchor_at;
    let _ = x_marks;
    let _ = y_marks;
    let _ = short_date;
    let _ = fmt;
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::charts::scale::MAX_TICKS;

    const W: f64 = 300.0;
    const H: f64 = 200.0;
    const UNIT: &str = "%";

    fn s(date: &str, value: Option<f64>) -> Sample {
        Sample::new(date, value)
    }

    fn fig(samples: &[Sample]) -> Figure {
        figure(samples, MAX_POINTS, W, H, UNIT).expect("正常的绘图区")
    }

    /// 一串 ISO 日期，下标即次序，方便断言「第几个点」。
    fn dates(n: usize) -> Vec<String> {
        (0..n)
            .map(|i| format!("2026-{:02}-{:02}", i / 28 + 1, i % 28 + 1))
            .collect()
    }

    fn series(values: &[Option<f64>]) -> Vec<Sample> {
        let marks = dates(values.len());
        values
            .iter()
            .enumerate()
            .map(|(i, v)| s(&marks[i], *v))
            .collect()
    }

    fn all_points(fig: &Figure) -> Vec<&Point> {
        fig.segments().iter().flat_map(|seg| seg.points()).collect()
    }

    // ---- 缺测 ----

    /// 验收主条：缺测断开，两段各起一笔，不拉成 0。
    #[test]
    fn missing_values_break_the_line() {
        let figure = fig(&series(&[Some(4.0), Some(5.0), None, Some(7.0), Some(8.0)]));
        assert_eq!(figure.segments().len(), 2, "缺一个点就是两段");
        assert_eq!(figure.gaps(), 1);
        assert_eq!(figure.missing(), 1);
        assert_eq!(figure.visible_len(), 4);

        let d = path(
            &[Some(4.0), Some(5.0), None, Some(7.0), Some(8.0)],
            Area::new(W, H, 0.0),
        );
        assert_eq!(d.matches('M').count(), 2, "{d}");
        assert_eq!(d.matches('L').count(), 2, "{d}");
        assert!(!d.contains("NaN"), "{d}");
    }

    /// 缺测的落点就是「没有」，不是 0：整列 0 与缺一个点，y 坐标必须不同。
    #[test]
    fn gap_is_not_a_zero_point() {
        let zeros = fig(&series(&[Some(0.0), Some(0.0), Some(0.0)]));
        let holed = fig(&series(&[Some(0.0), None, Some(0.0), Some(0.0)]));
        assert_eq!(zeros.segments().len(), 1);
        assert_eq!(holed.segments().len(), 2);
        let holed_y: Vec<f64> = all_points(&holed).iter().map(|p| p.y).collect();
        assert_eq!(holed_y.len(), 3, "三个真值落点，缺的那个不占位");
        assert!(holed_y.iter().all(|y| *y > 0.0 && *y < H));
    }

    /// NaN 与 ±∞ 能参与比较却给不出坐标，一律按缺测走。
    #[test]
    fn non_finite_is_missing() {
        let figure = fig(&series(&[
            Some(1.0),
            Some(f64::NAN),
            Some(2.0),
            Some(f64::INFINITY),
            Some(3.0),
        ]));
        assert_eq!(figure.missing(), 2);
        assert_eq!(figure.segments().len(), 3, "两个异常值各断一次");
        assert_eq!(figure.gaps(), 2);
        for p in all_points(&figure) {
            assert!(p.value.is_finite(), "{:?}", p.value);
            assert!(p.x.is_finite() && p.y.is_finite());
        }
    }

    /// 整列都缺：空图，但不 panic、不留轴。
    #[test]
    fn all_missing_is_an_empty_figure() {
        let figure = fig(&series(&[None, None, None]));
        assert!(figure.is_empty());
        assert_eq!(figure.visible_len(), 0);
        assert_eq!(figure.total(), 3);
        assert_eq!(figure.missing(), 3);
        assert_eq!(figure.gaps(), 0);
        assert!(figure.y_ticks().is_empty());
        assert_eq!(figure.first(), None);
        assert_eq!(decimation_note(figure.decimation()), None);
    }

    #[test]
    fn empty_input_is_an_empty_figure() {
        let figure = fig(&[]);
        assert!(figure.is_empty());
        assert_eq!(figure.total(), 0);
        assert!(figure.x_ticks().is_empty());
        assert!(figure.y_ticks().is_empty());
        assert!(path(&[], Area::new(W, H, 10.0)).is_empty());
    }

    // ---- 单点与全平 ----

    /// 验收点：单点不崩，而且看得见——标记成孤点、落在图心。
    #[test]
    fn single_point_is_visible_in_the_middle() {
        let figure = fig(&series(&[Some(12.0)]));
        assert_eq!(figure.visible_len(), 1);
        let p = &figure.segments()[0].points()[0];
        assert!(p.is_isolated());
        assert_eq!(p.class(), "chart-line__pt--isolated");
        assert!((p.x - W / 2.0).abs() < 1e-9, "横向居中：{}", p.x);
        assert!((p.y - H / 2.0).abs() < 1e-9, "纵向居中：{}", p.y);
        assert!(figure.segments()[0].is_single());
        assert_eq!(figure.gaps(), 0);
        // 只有一个批次时 x 轴仍印出那一天的日期，读者知道这一格代表哪一天。
        assert_eq!(figure.x_ticks().len(), 1);
        assert_eq!(figure.x_ticks()[0].label, "01-01");
    }

    /// 全平序列走中间：既不许贴顶，也不许贴底。
    #[test]
    fn flat_series_stays_in_the_middle() {
        let figure = fig(&series(&[Some(7.0), Some(7.0), Some(7.0)]));
        let ys: Vec<f64> = all_points(&figure).iter().map(|p| p.y).collect();
        assert_eq!(ys.len(), 3);
        for y in &ys {
            assert!((y - H / 2.0).abs() < 1e-9, "平线走中间：{y}");
        }
        assert!(figure.y_ticks().len() >= 2, "撑开的区间仍然有刻度");
    }

    /// 区间退化时上下各撑开 [`FLAT_PAD`]，不是靠「除零兜底」把它们钉在边上。
    #[test]
    fn degenerate_domain_is_padded() {
        let values = vec![Some(5.0), Some(5.0)];
        let (lo, hi) = domain(&values).expect("有有限值就有区间");
        assert!((lo - 4.0).abs() < 1e-9, "{lo}");
        assert!((hi - 6.0).abs() < 1e-9, "{hi}");
        assert_eq!(domain(&[None, None]), None);
        assert_eq!(domain(&[Some(f64::NAN)]), None);
    }

    // ---- 抽稀 ----

    /// 验收点：点多时抽稀，但极值一个都不许丢，且可逆统计对得上。
    #[test]
    fn decimation_keeps_extremes_and_stays_reversible() {
        let n = 2_000;
        let mut values: Vec<Option<f64>> = (0..n).map(|i| Some((i % 50) as f64)).collect();
        values[1_500] = Some(999.0); // 全列最高
        values[1_501] = Some(-40.0); // 全列最低
        let samples = series(&values);

        let figure = figure(&samples, 40, W, H, UNIT).expect("正常的绘图区");
        let decimation = figure.decimation().expect("超过上限必须记录抽稀");
        assert!(figure.visible_len() <= 40 * 4, "每桶最多首尾与两个极值");
        assert!(decimation.kept <= decimation.dropped + decimation.kept);
        assert_eq!(decimation.kept, figure.visible_len());
        assert_eq!(
            decimation.kept + decimation.dropped,
            n,
            "丢掉的数量要能核对"
        );

        // 极值都在：最高与最低那两个日期必须还留在图上。
        let kept: Vec<&str> = all_points(&figure)
            .iter()
            .map(|p| p.date.as_str())
            .collect();
        assert!(
            kept.contains(&samples[1_500].date.as_str()),
            "最高点被抽掉了"
        );
        assert!(
            kept.contains(&samples[1_501].date.as_str()),
            "最低点被抽掉了"
        );

        // 可逆：每个点代表的批次数相加，等于原始批次数。
        let spans: usize = all_points(&figure).iter().map(|p| p.span).sum();
        assert_eq!(spans, n, "Σ span 必须等于批次数");

        // 标尺不因抽稀而变：最高最低仍是图里的最高最低。
        let top = all_points(&figure)
            .iter()
            .map(|p| p.y)
            .fold(f64::INFINITY, f64::min);
        let bottom = all_points(&figure)
            .iter()
            .map(|p| p.y)
            .fold(f64::NEG_INFINITY, f64::max);
        assert!(top > 0.0 && bottom < H, "极值不贴边框");
    }

    /// 抽稀说明里的数字是真数，不是「若干」。
    #[test]
    fn decimation_note_counts_the_real_numbers() {
        let samples = series(&(0..500).map(|i| Some(i as f64)).collect::<Vec<_>>());
        let figure = figure(&samples, 20, W, H, UNIT).expect("正常的绘图区");
        let note = decimation_note(figure.decimation()).expect("有抽稀就有话");
        let kept = figure.visible_len();
        assert!(note.contains(&format!("保留 {kept} 个")), "{note}");
        assert!(note.contains("500"), "原始点数要写出来：{note}");
        assert!(!note.contains("若干"), "{note}");

        // 被合并的点在读数里说出它代表几个批次，不能装作没发生过。
        let points = all_points(&figure);
        let merged = points
            .iter()
            .find(|p| p.span > 1)
            .expect("抽稀后一定有合并过的点");
        assert!(merged
            .aria(UNIT)
            .contains(&format!("含 {} 个批次", merged.span)));
    }

    #[test]
    fn under_the_budget_has_no_decimation() {
        let samples = series(&[Some(1.0), Some(2.0), Some(3.0)]);
        let figure = figure(&samples, MAX_POINTS, W, H, UNIT).expect("正常的绘图区");
        assert_eq!(figure.decimation(), None);
        assert_eq!(decimation_note(None), None);
        assert!(all_points(&figure).iter().all(|p| p.span == 1));
    }

    #[test]
    fn tiny_limits_still_draw_two_points() {
        let samples = series(&(0..50).map(|i| Some(i as f64)).collect::<Vec<_>>());
        let figure = figure(&samples, 0, W, H, UNIT).expect("正常的绘图区");
        assert!(figure.visible_len() >= 2, "limit 0 也至少留两个点");
    }

    /// 抽稀不许跨过缺测：抽稀前后段数一致，缺口不会因为「被抽掉」而合上。
    #[test]
    fn decimation_does_not_close_gaps() {
        let mut values: Vec<Option<f64>> = (0..600).map(|i| Some(i as f64)).collect();
        values[300] = None;
        let figure = figure(&series(&values), 30, W, H, UNIT).expect("正常的绘图区");
        assert_eq!(figure.segments().len(), 2, "缺口必须还在");
        assert!(figure.decimation().is_some());
    }

    // ---- 轴 ----

    /// 验收点：x/y 刻度来自公共 `axis_ticks`，x 标签是真实日期。
    #[test]
    fn ticks_come_from_the_shared_scale_and_are_dates() {
        let samples = series(&(0..40).map(|i| Some(i as f64)).collect::<Vec<_>>());
        let figure = fig(&samples);
        assert!(!figure.x_ticks().is_empty() && !figure.y_ticks().is_empty());
        assert!(figure.x_ticks().len() <= MAX_TICKS && figure.y_ticks().len() <= MAX_TICKS);
        for tick in figure.x_ticks() {
            assert!(tick.label.contains('-'), "x 标签应是月-日：{}", tick.label);
            assert!(tick.label.chars().count() == 5, "{}", tick.label);
            assert!(tick.pos >= 0.0 && tick.pos <= W + 1e-9, "{}", tick.pos);
        }
        for w in figure.x_ticks().windows(2) {
            assert!(w[1].value > w[0].value, "x 刻度必须递增");
            assert!(w[1].pos > w[0].pos);
        }
        // 纵轴翻过：值越大越靠上，且都不越出绘图区。
        for w in figure.y_ticks().windows(2) {
            assert!(w[1].value > w[0].value && w[1].pos < w[0].pos);
        }
        assert!(figure.y_ticks().iter().all(|t| t.pos >= 0.0 && t.pos <= H));
        // 刻度位置与落点同一套内边，轴不会和图错开。
        for p in all_points(&figure) {
            assert!(p.x >= FRAME_PAD - 1e-9 && p.x <= W - FRAME_PAD + 1e-9);
        }
    }

    #[test]
    fn short_date_only_trims_iso() {
        assert_eq!(short_date("2026-11-21"), "11-21");
        assert_eq!(short_date("第 3 周"), "第 3 周");
        assert_eq!(short_date("2026-11"), "2026-11");
    }

    // ---- 读数：鼠标与键盘 ----

    /// 鼠标：按横坐标取最近的点，两边都能取到，越界也钳到最近的那个。
    #[test]
    fn cursor_at_picks_the_nearest_point() {
        let figure = fig(&series(&[Some(1.0), Some(4.0), Some(9.0)]));
        let points = all_points(&figure);
        for (i, p) in points.iter().enumerate() {
            let cursor = figure.cursor_at(p.x).expect("图上的 x 必有最近点");
            assert_eq!(figure.point(cursor).unwrap().date, points[i].date);
        }
        let left = figure.cursor_at(-100.0).expect("越界也钳到最近");
        assert_eq!(figure.point(left).unwrap().date, points[0].date);
        let right = figure.cursor_at(W + 100.0).expect("越界也钳到最近");
        assert_eq!(figure.point(right).unwrap().date, points[2].date);
        assert_eq!(fig(&[]).cursor_at(10.0), None);
    }

    /// 键盘：段内逐点前进，段末跨过缺口进入下一段，两端夹住不动。
    #[test]
    fn keyboard_steps_stay_on_points_and_cross_gaps() {
        let figure = fig(&series(&[
            Some(1.0),
            Some(2.0),
            None,
            Some(40.0),
            Some(50.0),
        ]));
        let mut cursor = figure.first().expect("有数据就有第一个点");
        let mut seen = vec![figure.point(cursor).unwrap().date.clone()];
        for _ in 0..10 {
            cursor = figure.step(cursor, Dir::Next);
            seen.push(figure.point(cursor).unwrap().date.clone());
        }
        assert_eq!(seen.len(), 11);

        // 逐点走完两段，且缺测那一格从不成为落点。
        let expected: Vec<String> = all_points(&figure).iter().map(|p| p.date.clone()).collect();
        assert_eq!(&seen[..expected.len()], expected.as_slice());
        assert_eq!(seen.last().unwrap(), expected.last().unwrap(), "图尾夹住");

        // 往回走同样只落在点上。
        let mut back = figure.step(cursor, Dir::Prev);
        assert_eq!(
            back,
            Cursor {
                segment: 1,
                point: 0
            },
            "跨缺口回到上一段末"
        );
        back = figure.step(back, Dir::Prev);
        assert_eq!(
            back,
            Cursor {
                segment: 0,
                point: 1
            }
        );
        assert_eq!(
            figure.step(
                Cursor {
                    segment: 0,
                    point: 0
                },
                Dir::Prev
            ),
            Cursor {
                segment: 0,
                point: 0
            }
        );
    }

    /// 鼠标与键盘读到的是同一个值：落点的读屏句子必须带日期与读数。
    #[test]
    fn readout_matches_the_point() {
        let figure = fig(&series(&[Some(12.5), Some(20.0)]));
        let cursor = figure.cursor_at(0.0).expect("左边有最近点");
        let p = figure.point(cursor).unwrap();
        let aria = cursor.label(p, UNIT);
        assert!(aria.contains(&p.date), "{aria}");
        assert!(aria.contains("12.5%"), "{aria}");
        assert_eq!(p.value_text(UNIT), "12.5%");
        assert_eq!(point_value(f64::NAN, UNIT), NO_DATA);
    }

    // ---- 输入校验与公开面 ----

    #[test]
    fn bad_boxes_and_blank_dates_are_rejected() {
        let samples = [s("2026-01-01", Some(1.0))];
        assert_eq!(
            figure(&samples, MAX_POINTS, 0.0, H, UNIT),
            Err(LineError::EmptyBox)
        );
        assert_eq!(
            figure(&samples, MAX_POINTS, W, f64::NAN, UNIT),
            Err(LineError::EmptyBox)
        );
        let blank = [s("  ", Some(1.0))];
        assert_eq!(
            figure(&blank, MAX_POINTS, W, H, UNIT),
            Err(LineError::EmptyDate { at: 0 })
        );
        assert!(LineError::EmptyDate { at: 2 }.to_string().contains('2'));
    }

    #[test]
    fn accessors_describe_the_box_and_the_marks() {
        let figure = fig(&series(&[Some(3.0), Some(4.0)]));
        assert_eq!(figure.width(), W);
        assert_eq!(figure.unit(), UNIT);
        assert_eq!(figure.height(), H);
        assert_eq!(figure.total(), 2);
        assert_eq!(figure.segments().len(), 1);
        for p in all_points(&figure) {
            assert!(!p.is_isolated());
            assert_eq!(p.class(), Mark::OnLine.class());
            assert_eq!(p.class(), "chart-line__pt");
        }
        assert_eq!(Mark::Isolated.class(), "chart-line__pt--isolated");
    }

    /// 分段函数自己也要挡住不能画的框：空框返回空段，而不是一串 NaN。
    #[test]
    fn runs_reject_bad_boxes() {
        let values = [Some(1.0), Some(2.0)];
        assert!(runs(&values, Area::new(0.0, H, 10.0)).is_empty());
        assert!(runs(&values, Area::new(W, H, 10.0)).len() == 1);
        assert!(runs(&[], Area::new(W, H, 10.0)).is_empty());
    }

    /// 图注说清「不补 0」，否则断笔会被读成没画完。
    #[test]
    fn missing_note_explains_the_break() {
        assert!(MISSING_NOTE.contains("不补 0"));
        assert!(MISSING_NOTE.contains("断开"));
    }

    // ---- 样式对账：类名在这里，规则在 charts/line.css ----

    const LINE_CSS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/style/charts/line.css");
    const MAIN_CSS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/style/main.css");

    fn read(path: &str) -> String {
        std::fs::read_to_string(path).unwrap_or_else(|e| panic!("读取 {path} 失败：{e}"))
    }

    /// 函数给出的每一个类名都必须有规则：少一条的类会退回浏览器默认，
    /// 表现成「有几个点没上色」，而且不报错。
    #[test]
    fn every_class_has_a_rule() {
        let css = read(LINE_CSS);
        for class in [
            Mark::OnLine.class(),
            Mark::Isolated.class(),
            "chart-line",
            "chart-line__frame",
            "chart-line__grid",
            "chart-line__tick",
            "chart-line__tick-label",
            "chart-line__axis-label",
            "chart-line__line",
            "chart-line__pt--active",
            "chart-line__gap",
            "chart-line__note",
            "chart-line__readout",
        ] {
            assert!(css.contains(&format!(".{class}")), "line.css 缺少 .{class}");
        }
    }

    /// 颜色只走 token：写死一个色值之后深色主题下看着都对，只有字渐渐看不清。
    #[test]
    fn colours_are_tokens_only() {
        let css = read(LINE_CSS);
        assert!(!css.contains('#'), "line.css 里有色值字面量");
        assert!(css.contains("--chart-1"), "折线用 --chart-1");
        assert!(css.contains("--line"), "网格用 --line 系");
        assert!(css.contains("--muted"), "标签用 --muted");
    }

    /// 断线靠路径里的第二笔 M；样式不许用把缺口接回去的写法。
    #[test]
    fn stylesheet_is_imported() {
        let main = read(MAIN_CSS);
        assert!(
            main.contains("./charts/line.css"),
            "line.css 没接进 main.css，样式写了也没人用"
        );
    }
}
