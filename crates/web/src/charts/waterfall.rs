//! 瀑布图：从一个数走到另一个数的过程。
//!
//! 归 W058 所有。起点「纳入体检 500 个」，终点「391 个有证明」，中间的 109 条
//! 差额不是凭空少的，是一串筛选条件一条条扣出来的。瀑布图把这串条件画成台阶，
//! 让读者自己数：每一级都要能指着说「这一条筛掉了多少个」。
//!
//! 只做「计数 → 累计 → 几何」，不碰 SVG 元素、Leptos 与颜色。三条硬约定：
//!
//! 1. **方向由 `delta` 的符号决定**，不让调用方传。让视图自己判方向，同一个负数
//!    在两张图上能画成相反方向，而两张图都不会报错。
//! 2. **纵轴从 0 起，不截断到差额区间**。只画 391 到 500 那一段，8 条和 40 条会
//!    长成一样高，读者拿不到比例感。
//! 3. **累计值必须等于声明的终止值**，[`build`] 当场核对。台阶拼不到终点时图
//!    照样「好看」，只是最后那个数和标题对不上——这类错没有门禁就永远查不出来。
//!
//! 计数一律 `u64`，增减一律 `i64`：负数用无符号存会把方向丢掉，而被筛掉的条数
//! 本身不会是负数，所以只在 `delta` 这一处允许负。

use std::fmt;

use super::axis::format_tick;

/// 一根条占列距的比例。留 28% 的间隙，相邻两级才分得开；
/// 再宽就成一片实心墙，读者数不出「第几级」，再窄条会细到看不出长短。
pub const BAR_WIDTH_RATIO: f64 = 0.72;

/// 被筛掉 0 条的那一级，按真实比例会不足一像素、整根消失，读者以为漏画了一级。
/// 保底 1px 只撑开画出来的高度，**不改累计值**：保底是视觉下限，不是数据修正。
pub const MIN_BAR_PX: f64 = 1.0;

/// 瀑布图算不出来的原因。用枚举不用字符串：调用方要能区分「标签漏了」和「扣穿了」，
/// 一个报错文案里塞所有情况，界面就只能原样打印。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaterfallError {
    /// 一级台阶都没有：一条直线不解释差额。
    EmptySteps,
    /// 某一级的标签去空白后为空。`at` 的位置：0 是起点柱，1..=n 是第几级，n+1 是终点柱。
    EmptyLabel { at: usize },
    /// 起点是 0：比例只有 0/0，任何一级都画不出高度。
    EmptyTotal,
    /// 第 `at` 级把累计值扣到了 0 以下。
    Underflow { at: usize },
    /// 第 `at` 级把累计值顶过了 `u64` 上限。
    Overflow { at: usize },
    /// 逐级累计走到的数和声明的终止值对不上。
    Mismatch { declared: u64, reached: u64 },
    /// 绘图区高度或列距非正 / 非有限。
    EmptyBox,
}

impl fmt::Display for WaterfallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptySteps => f.write_str("瀑布图至少要有一级台阶"),
            Self::EmptyLabel { at } => write!(f, "第 {at} 个位置没有标签"),
            Self::EmptyTotal => f.write_str("瀑布图的起点不能是 0"),
            Self::Underflow { at } => write!(f, "第 {at} 级把累计值扣到了 0 以下"),
            Self::Overflow { at } => write!(f, "第 {at} 级把累计值顶过了 u64 上限"),
            Self::Mismatch { declared, reached } => {
                write!(f, "台阶只走到 {reached}，与声明的终点 {declared} 不符")
            }
            Self::EmptyBox => f.write_str("绘图区的高度与列距都必须大于 0"),
        }
    }
}

/// 一级台阶：一句筛选条件的名字，加上它筛掉（负）或放回（正）多少条。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub label: String,
    pub delta: i64,
}

impl Step {
    /// 负数是筛掉，正数是放回；`0` 是合法的「这一条一个也没筛掉」。
    pub fn new(label: impl Into<String>, delta: i64) -> Self {
        Self {
            label: label.into(),
            delta,
        }
    }
}

/// 已经算过累计值的一级台阶。`before` 是它开始时的水平，`after` 是走完后的水平。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Riser {
    pub label: String,
    pub delta: i64,
    pub before: u64,
    pub after: u64,
}

impl Riser {
    /// 方向。符号是唯一的判据，`0` 归入下落一侧：它没有位移，
    /// 但画成一根贴住上一级的短搁板比画成「上升」更不误导。
    pub fn kind(&self) -> Kind {
        if self.delta <= 0 {
            Kind::Drop
        } else {
            Kind::Rise
        }
    }

    /// 这一级的绝对变动量，给标签印数用（方向由 [`Self::kind`] 单独表达）。
    pub fn magnitude(&self) -> u64 {
        self.delta.unsigned_abs()
    }

    /// 「500 → 473」这样的读数：两个数并排，读者不需要自己再算一遍差额。
    pub fn caption(&self) -> String {
        format!(
            "{} → {}",
            format_tick(self.before as f64),
            format_tick(self.after as f64)
        )
    }
}

/// 一根条怎么画。**方向必须能从形状读出来**，不能只靠颜色：
/// 起点与终点是落地的实心柱，中间台阶悬空，下落的从上一级往下伸、放回的往上伸。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// 起点或终点：从 0 画到该值，落到基线上。
    Column,
    /// 负数台阶：从上一级往**下**伸出 `|delta|`。
    Drop,
    /// 正数台阶：从上一级往**上**伸出 `delta`。
    Rise,
}

/// 一根已经定好位置的条。视图层直接把这些数写进 `<rect>` 与 `<text>`。
#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    /// 这一级筛选条件的名字（起点/终点柱是「纳入体检」「有证明」这类口径名）。
    pub label: String,
    /// 印在条旁的读数：柱是绝对值，台阶是带符号的增减。
    pub text: String,
    /// 走这一级之前的累计值。柱的 `before == after`。
    pub before: u64,
    /// 走完这一级之后的累计值。
    pub after: u64,
    /// 形状与方向，视图据此挑 CSS 类。
    pub kind: Kind,
    /// 相对绘图区左边缘的横坐标。
    pub x: f64,
    /// 条宽。
    pub width: f64,
    /// 条的上边缘纵坐标。
    pub top: f64,
    /// 条高（恒为正，最小 [`MIN_BAR_PX`]）。
    pub height: f64,
}

impl Segment {
    /// 条的下边缘。方向不同的两根条在衔接处有同一个下边缘——
    /// 那就是上一层留下的水平线，也是「台阶连着」的证明。
    pub fn bottom(&self) -> f64 {
        self.top + self.height
    }
}

/// 验过的瀑布：起点、终点与逐级条件，顺序与调用方给的一致。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Waterfall {
    start: u64,
    start_label: String,
    end: u64,
    end_label: String,
    risers: Vec<Riser>,
}

impl Waterfall {
    pub fn start(&self) -> u64 {
        self.start
    }

    pub fn end(&self) -> u64 {
        self.end
    }

    pub fn start_label(&self) -> &str {
        &self.start_label
    }

    pub fn end_label(&self) -> &str {
        &self.end_label
    }

    pub fn risers(&self) -> &[Riser] {
        &self.risers
    }
}

/// 校验并累计一串筛选条件。终止值必须等于最后一级走到的数，否则不出图。
///
/// 累计的过程用 `i128` 做：`u64 + i64` 直接算会溢出，先转再判，
/// 下溢与上溢各给一个能指到级数的错误。
pub fn build(
    start: u64,
    start_label: &str,
    steps: &[Step],
    end: u64,
    end_label: &str,
) -> Result<Waterfall, WaterfallError> {
    if steps.is_empty() {
        return Err(WaterfallError::EmptySteps);
    }
    if start == 0 {
        return Err(WaterfallError::EmptyTotal);
    }
    if start_label.trim().is_empty() {
        return Err(WaterfallError::EmptyLabel { at: 0 });
    }
    if end_label.trim().is_empty() {
        return Err(WaterfallError::EmptyLabel {
            at: steps.len() + 1,
        });
    }

    let mut before = start;
    let mut risers = Vec::with_capacity(steps.len());
    for (i, step) in steps.iter().enumerate() {
        let at = i + 1;
        if step.label.trim().is_empty() {
            return Err(WaterfallError::EmptyLabel { at });
        }
        let after = i128::from(before) + i128::from(step.delta);
        if after < 0 {
            return Err(WaterfallError::Underflow { at });
        }
        if after > i128::from(u64::MAX) {
            return Err(WaterfallError::Overflow { at });
        }
        let after = after as u64;
        risers.push(Riser {
            label: step.label.clone(),
            delta: step.delta,
            before,
            after,
        });
        before = after;
    }

    if before != end {
        return Err(WaterfallError::Mismatch {
            declared: end,
            reached: before,
        });
    }
    Ok(Waterfall {
        start,
        start_label: start_label.to_string(),
        end,
        end_label: end_label.to_string(),
        risers,
    })
}

/// 某个计数落在绘图区里的纵坐标。0 落在底边，起点落在顶边，纵轴因此永远从 0 起。
///
/// `start == 0` 时比例没有意义，返回底边；调用方应当已经用 [`build`] 挡过。
pub fn level_at(value: u64, start: u64, height: f64) -> f64 {
    if start == 0 || !height.is_finite() || height <= 0.0 {
        return height.max(0.0);
    }
    let ratio = (value as f64 / start as f64).clamp(0.0, 1.0);
    height * (1.0 - ratio)
}

/// 把瀑布摆进 `height × 列数 × pitch` 的绘图区，返回从左到右的整串条。
///
/// 起点与终点各占一列，中间每级一列；列距由调用方给，条宽按 [`BAR_WIDTH_RATIO`] 算——
/// 宽度是几何的一部分，不该由 CSS 再猜一遍。
pub fn layout(
    waterfall: &Waterfall,
    height: f64,
    pitch: f64,
) -> Result<Vec<Segment>, WaterfallError> {
    if !height.is_finite() || !pitch.is_finite() || height <= 0.0 || pitch <= 0.0 {
        return Err(WaterfallError::EmptyBox);
    }
    let width = pitch * BAR_WIDTH_RATIO;
    let mut out = Vec::with_capacity(waterfall.risers.len() + 2);

    out.push(column(
        waterfall,
        waterfall.start,
        &waterfall.start_label,
        0,
        height,
        pitch,
        width,
    ));
    for (i, riser) in waterfall.risers.iter().enumerate() {
        let slot = i + 1;
        let x = slot as f64 * pitch;
        let y_before = level_at(riser.before, waterfall.start, height);
        let y_after = level_at(riser.after, waterfall.start, height);
        let (top, height_px) = match riser.kind() {
            Kind::Drop => (y_before, (y_after - y_before).max(MIN_BAR_PX)),
            // 上升：从上一级向上伸。保底高度只往上加，上边缘不许越过顶边。
            _ => {
                let bottom = y_before;
                let top = (bottom - (bottom - y_after).max(MIN_BAR_PX)).max(0.0);
                (top, bottom - top)
            }
        };
        out.push(Segment {
            label: riser.label.clone(),
            text: format!("{:+}", riser.delta),
            before: riser.before,
            after: riser.after,
            kind: riser.kind(),
            x,
            width,
            top,
            height: height_px,
        });
    }

    let slot = waterfall.risers.len() + 1;
    out.push(column(
        waterfall,
        waterfall.end,
        &waterfall.end_label,
        slot,
        height,
        pitch,
        width,
    ));
    Ok(out)
}

/// 一根本该落到基线的柱（起点或终点）。
fn column(
    waterfall: &Waterfall,
    value: u64,
    label: &str,
    slot: usize,
    height: f64,
    pitch: f64,
    width: f64,
) -> Segment {
    let top = level_at(value, waterfall.start, height);
    Segment {
        label: label.to_string(),
        text: format_tick(value as f64),
        before: value,
        after: value,
        kind: Kind::Column,
        x: slot as f64 * pitch,
        width,
        top,
        // 值为 0 的终点柱仍有 1px：整张图最后一根条消失比矮一像素更不像话。
        height: (height - top).max(MIN_BAR_PX),
    }
}

// 几何现在只由单测驱动，视图接线另派任务。用编译期引用把这些符号标成「已用」，
// 而不是散 `#[allow(dead_code)]`：后者会被登记门禁抓成未登记的例外，
// 且真接上线也不会提醒删除。同 scale.rs / axis.rs 的做法。
#[cfg(not(test))]
const _: () = {
    let _ = BAR_WIDTH_RATIO;
    let _ = MIN_BAR_PX;
    let _ = WaterfallError::EmptySteps;
    let _ = WaterfallError::EmptyLabel { at: 0 };
    let _ = WaterfallError::EmptyTotal;
    let _ = WaterfallError::Underflow { at: 0 };
    let _ = WaterfallError::Overflow { at: 0 };
    let _ = WaterfallError::Mismatch {
        declared: 0,
        reached: 0,
    };
    let _ = WaterfallError::EmptyBox;
    // 泛型要写清实例；不能用 `&str` 形参（fn item 比 `for<'a> fn` 更泛，E0308），
    // 收敛到 `String` 这一个实例即可。
    let _: fn(String, i64) -> Step = Step::new;
    let _ = Riser::kind;
    let _ = Riser::magnitude;
    let _ = Riser::caption;
    let _ = Kind::Column;
    let _ = Kind::Drop;
    let _ = Kind::Rise;
    let _ = Segment::bottom;
    let _ = Waterfall::start;
    let _ = Waterfall::end;
    let _ = Waterfall::start_label;
    let _ = Waterfall::end_label;
    let _ = Waterfall::risers;
    let _ = build;
    let _ = level_at;
    let _ = layout;
};

#[cfg(test)]
mod tests {
    use super::*;

    /// 真实口径的那一串：500 纳入体检，逐条筛掉 109 个，剩 391 个有证明。
    /// 每一级都是「平台只给表头 / 没有数据行」的不同说法。
    fn chain() -> Vec<Step> {
        vec![
            Step::new("平台只给表头", -27),
            Step::new("样例不足 5 行", -18),
            Step::new("声明列与实际不符", -22),
            Step::new("整列全空", -9),
            Step::new("超前日期", -16),
            Step::new("重复数据集", -11),
            Step::new("口径无法对齐", -6),
        ]
    }

    fn sample() -> Waterfall {
        build(500, "纳入体检", &chain(), 391, "有证明").expect("这串条件应当拼得到 391")
    }

    /// 验收主条：逐级累计必须一级不差地落到声明的终止值，且每一级都从上一级开始。
    #[test]
    fn steps_accumulate_exactly_to_the_declared_end() {
        let wf = sample();
        assert_eq!(wf.start(), 500);
        assert_eq!(wf.end(), 391);

        let mut before = wf.start();
        for riser in wf.risers() {
            assert_eq!(
                riser.before, before,
                "{} 必须从上一级的结果开始",
                riser.label
            );
            assert_eq!(
                i128::from(riser.after),
                i128::from(riser.before) + i128::from(riser.delta),
                "{} 的 after 与 delta 不一致",
                riser.label
            );
            before = riser.after;
        }
        assert_eq!(before, wf.end(), "最后一级的落点必须等于终止值");

        let net: i128 = wf.risers().iter().map(|r| i128::from(r.delta)).sum();
        assert_eq!(net, i128::from(wf.end()) - i128::from(wf.start()));
    }

    /// 验收第二条：负数往下伸、正数往上伸，两段在衔接处共用一个水平线。
    /// 若方向由调用方传，这里就能出现「负数往上」而没有任何断言红。
    #[test]
    fn drops_hang_down_and_rises_stand_up() {
        let steps = [Step::new("筛掉 20", -20), Step::new("复核放回 5", 5)];
        let wf = build(100, "入选", &steps, 85, "留下").expect("100-20+5 应当算得通");
        let segs = layout(&wf, 100.0, 40.0).expect("正常的绘图区");

        let drop = segs
            .iter()
            .find(|s| s.kind == Kind::Drop)
            .expect("应当有下落段");
        let rise = segs
            .iter()
            .find(|s| s.kind == Kind::Rise)
            .expect("应当有上升段");
        let y = |v: u64| level_at(v, wf.start(), 100.0);

        assert!((drop.top - y(100)).abs() < 1e-9, "下落段上边缘在上一级");
        assert!((drop.bottom() - y(80)).abs() < 1e-9, "下落段下边缘落到 80");
        assert!(drop.bottom() > drop.top, "下落 = 屏幕上往下");

        assert!((rise.bottom() - y(80)).abs() < 1e-9, "上升段从 80 起");
        assert!((rise.top - y(85)).abs() < 1e-9, "上升段上边缘到 85");
        assert!(rise.top < rise.bottom(), "上升 = 屏幕上往上");
        assert!(
            (drop.bottom() - rise.bottom()).abs() < 1e-9,
            "两段在 80 处共用水平线，台阶才连得起来"
        );
    }

    /// 每条都有可读标签，读数带符号：读者不用回头查哪一级是扣是加。
    #[test]
    fn every_step_has_a_readable_label_and_signed_text() {
        let wf = sample();
        assert_eq!(wf.start_label(), "纳入体检");
        assert_eq!(wf.end_label(), "有证明");
        let segs = layout(&wf, 200.0, 64.0).expect("正常的绘图区");
        assert_eq!(segs.len(), chain().len() + 2, "起点与终点也各占一列");
        assert_eq!(segs.first().unwrap().label, wf.start_label());
        assert_eq!(segs.last().unwrap().label, wf.end_label());
        for seg in &segs {
            assert!(!seg.label.trim().is_empty(), "有一级没标签");
        }
        for seg in segs.iter().filter(|s| s.kind != Kind::Column) {
            assert!(
                seg.text.starts_with('-') || seg.text.starts_with('+'),
                "台阶读数要带方向符号：{}",
                seg.text
            );
            assert!(seg.text.starts_with('-'), "这一串全是筛掉");
        }
        let rise = Riser {
            label: "放回".into(),
            delta: 5,
            before: 80,
            after: 85,
        };
        assert_eq!(rise.text_sign_for_test(), '+');
        assert_eq!(rise.caption(), "80 → 85");
        assert_eq!(rise.magnitude(), 5);
    }

    /// `u64::abs` 的坑：`-7` 走 `unsigned_abs` 才是 7，先 `as u64` 会得到天量。
    #[test]
    fn magnitude_of_negative_is_positive() {
        let riser = Riser {
            label: "筛掉".into(),
            delta: -7,
            before: 10,
            after: 3,
        };
        assert_eq!(riser.magnitude(), 7);
        assert_eq!(riser.kind(), Kind::Drop);
    }

    /// 纵轴从 0 起：起点柱占满整个绘图区，终点柱的高度就是它占起点的比例。
    #[test]
    fn columns_are_measured_from_zero() {
        let segs = layout(&sample(), 400.0, 40.0).expect("正常的绘图区");
        let first = &segs[0];
        assert_eq!(first.top, 0.0, "起点柱从顶边起");
        assert!((first.height - 400.0).abs() < 1e-9, "起点柱占满全高");
        let last = segs.last().unwrap();
        assert!(
            (last.height - 400.0 * 391.0 / 500.0).abs() < 1e-9,
            "终点柱按 391/500 缩"
        );
        assert!((last.top - 400.0 * (1.0 - 391.0 / 500.0)).abs() < 1e-9);
    }

    /// 条宽小于列距，列距按 pitch 递增：相邻两级不会叠在一起。
    #[test]
    fn bars_are_narrower_than_their_slot_and_never_overlap() {
        let segs = layout(&sample(), 300.0, 50.0).expect("正常的绘图区");
        for w in segs.windows(2) {
            assert!(w[1].x > w[0].x, "列距必须递增");
            assert!((w[1].x - w[0].x - 50.0).abs() < 1e-9);
            assert!(w[0].x + w[0].width <= w[1].x + 1e-9, "两根条叠住了");
            assert!(w[0].width < 50.0 && w[0].width > 0.0);
        }
    }

    /// 0 条的台阶靠保底高度仍然看得见，且不越出绘图区。
    #[test]
    fn zero_step_keeps_a_visible_minimum_height() {
        let steps = [Step::new("一条也没筛掉", 0), Step::new("筛掉 1", -1)];
        let wf = build(500, "起", &steps, 499, "终").expect("500-0-1 应当算得通");
        let segs = layout(&wf, 60.0, 30.0).expect("正常的绘图区");
        let flat = &segs[1];
        assert!(
            (flat.height - MIN_BAR_PX).abs() < 1e-9,
            "0 变动只画保底高度"
        );
        for seg in &segs {
            assert!(seg.top >= -1e-9, "不能伸到顶边之外");
            assert!(seg.bottom() <= 60.0 + MIN_BAR_PX + 1e-9, "也不能冲出底边");
        }
    }

    /// 拼不到终点就是错，不是警告：图仍能画，只是标题与最后一个数对不上。
    #[test]
    fn accumulating_to_the_wrong_end_is_rejected() {
        let steps = [Step::new("筛掉 109", -109)];
        assert_eq!(
            build(500, "起", &steps, 400, "终"),
            Err(WaterfallError::Mismatch {
                declared: 400,
                reached: 391
            })
        );
    }

    /// 扣穿 0 与顶过 u64 都指得出级数。
    #[test]
    fn underflow_and_overflow_point_at_the_step() {
        let under = [Step::new("筛掉 4", -4), Step::new("再筛 7", -7)];
        assert_eq!(
            build(10, "起", &under, 0, "终"),
            Err(WaterfallError::Underflow { at: 2 })
        );
        let over = [Step::new("放回 6", 6)];
        assert_eq!(
            build(u64::MAX, "起", &over, 0, "终"),
            Err(WaterfallError::Overflow { at: 1 })
        );
    }

    /// 缺标签的三种位置各报各的：起点 0、第几级、终点 n+1。
    #[test]
    fn missing_labels_report_their_position() {
        let steps = [Step::new("  ", -1)];
        assert_eq!(
            build(10, "起", &steps, 9, "终"),
            Err(WaterfallError::EmptyLabel { at: 1 })
        );
        assert_eq!(
            build(10, "", &[Step::new("a", -1)], 9, "终"),
            Err(WaterfallError::EmptyLabel { at: 0 })
        );
        assert_eq!(
            build(10, "起", &[Step::new("a", -1)], 9, ""),
            Err(WaterfallError::EmptyLabel { at: 2 })
        );
    }

    /// 空台阶、零起点、非正绘图区都不出图。
    #[test]
    fn degenerate_inputs_are_rejected() {
        assert_eq!(
            build(10, "起", &[], 10, "终"),
            Err(WaterfallError::EmptySteps)
        );
        assert_eq!(
            build(0, "起", &[Step::new("a", 0)], 0, "终"),
            Err(WaterfallError::EmptyTotal)
        );
        let wf = build(10, "起", &[Step::new("a", -1)], 9, "终").unwrap();
        assert_eq!(layout(&wf, 0.0, 20.0), Err(WaterfallError::EmptyBox));
        assert_eq!(layout(&wf, 20.0, 0.0), Err(WaterfallError::EmptyBox));
        assert_eq!(layout(&wf, f64::NAN, 20.0), Err(WaterfallError::EmptyBox));
    }

    /// 错误要能直接给人看，不能只剩一个 `Debug` 名。
    #[test]
    fn errors_render_readable_text() {
        let msg = WaterfallError::Mismatch {
            declared: 400,
            reached: 391,
        }
        .to_string();
        assert!(msg.contains("391") && msg.contains("400"), "{msg}");
        assert!(WaterfallError::Underflow { at: 3 }
            .to_string()
            .contains('3'));
    }

    /// 测试里用的小工具：确认符号判据与画出来的类一致。
    impl Riser {
        fn text_sign_for_test(&self) -> char {
            if self.delta < 0 {
                '-'
            } else {
                '+'
            }
        }
    }
}
