//! 指标条：一块面板切成若干格，数字是主角、标签是注脚。
//!
//! 归 W037 所有。首页那一排读数与部门页的四格，原本各自写一遍 `format!`、各自判
//! 一次该不该染红；改一次口径要翻十来处，而且很容易改漏其中一处——漏掉的那一处
//! 不报错，只是安静地给出另一种写法。这里收成一个组件加几条纯函数：分档、缺值、
//! 标签都在本文件里决定，视图只回答「这一格是什么数、什么标签」。
//!
//! 三条口径，都由单测钉住：
//!
//! 1. **红只给「声明与实际不符」**。停更、空值率高、整列为空是常规数据质量问题，
//!    一律琥珀；全都标红等于都没有标红。
//! 2. **0 不染色**。值为 0 是「这一条没问题」，不是坏消息；写死 class 会把 0
//!    也染上，于是「不符 0 个」看起来和「不符 300 个」一样糟。
//! 3. **缺值印 `—`，而且不染色**。`null` 不是 0：分不出「没测」和「满分」的页面，
//!    后面所有数字都不必看了。缺少值的那一格，标签要自己说清为什么（`hint`）。
//!
//! 数值文本一律转给 [`crate::format::num`]，本文件不自己拼千分位或百分号——
//! 数字口径只有那一份实现。

use crate::format::num::{self, fmt_num, NO_DATA};
use crate::shell::days_or_dash;
use leptos::prelude::*;

/// 读数分级。只影响颜色，不参与任何判定。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Tier {
    /// 中性：合格、0，或者根本没测出来。
    #[default]
    Quiet,
    /// 琥珀：常规数据质量问题。
    Warn,
    /// 红：声明与实际不符，全站唯一的主张。
    Bad,
}

impl Tier {
    /// 格子的 class。前缀 `stat` 在样式表里是承重的，不能省。
    pub(crate) fn class(self) -> &'static str {
        match self {
            Tier::Quiet => "stat",
            Tier::Warn => "stat warn",
            Tier::Bad => "stat bad",
        }
    }

    /// 计数类读数：0 是「这条没问题」，只有大于 0 才升到琥珀。
    pub(crate) fn for_count(n: u64) -> Self {
        if n == 0 {
            Tier::Quiet
        } else {
            Tier::Warn
        }
    }

    /// 「声明列数与实际不符」。
    ///
    /// `has_basis` 为假时这一格是 0/0：没有字段清单就一个也对照不了，印出来的是
    /// `—`，此时红不红都说不通，只能保持中性。
    pub(crate) fn for_mismatch(n: u64, has_basis: bool) -> Self {
        if !has_basis || n == 0 {
            Tier::Quiet
        } else {
            Tier::Bad
        }
    }
}

/// 一格的内容。文本在渲染时才求值，`None` 与 [`KpiValue::Missing`] 都落到 `—`。
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum KpiValue {
    /// 计数，走千分位。
    Count(u64),
    /// 比例（0–1）。`None` 是分母为 0 或没有样例。
    Percent(Option<f64>),
    /// 滞后天数。`Some(0)` 是真实结论（全都在今天更新），必须与 `None` 分开。
    Days(Option<i64>),
    /// 整格没有可测的东西（例如没有字段清单），与 0 区分开。
    Missing,
}

impl KpiValue {
    /// 这一格是不是「没测出来」。缺值的格子一律不染色。
    pub(crate) fn missing(&self) -> bool {
        matches!(
            self,
            KpiValue::Missing | KpiValue::Percent(None) | KpiValue::Days(None)
        )
    }

    /// 数字位的文本。格式只从 [`crate::format::num`] 取。
    pub(crate) fn text(&self) -> String {
        match self {
            KpiValue::Count(n) => fmt_num(*n),
            KpiValue::Percent(v) => num::pct_or_dash(*v),
            KpiValue::Days(v) => days_or_dash(*v),
            KpiValue::Missing => NO_DATA.to_string(),
        }
    }
}

/// 缺值时把分级压回中性：`—` 染成红，读者会以为「负样本很多」，实际是「算不出」。
pub(crate) fn settle_tier(tier: Tier, value: &KpiValue) -> Tier {
    if value.missing() {
        Tier::Quiet
    } else {
        tier
    }
}

/// 标签。只有缺值时才把原因接在后面；有值时括号里那句「本批没有样例」是废话。
pub(crate) fn label_text(label: &str, missing: bool, hint: Option<&str>) -> String {
    match (missing, hint) {
        (true, Some(hint)) => format!("{label}（{hint}）"),
        _ => label.to_string(),
    }
}

/// 滞后指标那条的标签：有分母就把它写进去。
///
/// 中位滞后与「超 90 天」只收「平台给了 `updateTime`」的条目。降级目录会把它算在
/// 被削薄的样本上而数字照样漂亮（2026-12-08 那批 82% 没有时间戳，中位滞后看着
/// 从 115 天涨到 165 天，其实只是换了分母）。分母进标签，读者就能自己判。
///
/// 老产物没有这两个字段时返回原标签，不拿别的数字凑——「不知道分母」和「分母是全部」
/// 是两回事。
pub(crate) fn lag_label(label: &str, sample: Option<u64>, pct: Option<f64>) -> String {
    match (sample, pct) {
        (Some(n), Some(p)) => format!(
            "{label} · 样本 {} 条（{}）",
            num::fmt_num(n),
            num::pct_or_dash(Some(p))
        ),
        _ => label.to_string(),
    }
}

/// 覆盖率低于判定线时把中性压成琥珀：分母本身就是这格的结论。
///
/// 没有判定线（老产物）就不标，宁可少说一句也不编一条线。
pub(crate) fn lag_tier(base: Tier, pct: Option<f64>, floor: Option<f64>) -> Tier {
    match (pct, floor) {
        (Some(p), Some(f)) if p < f => Tier::Warn,
        _ => base,
    }
}

/// 比例 → 文案。分母为 0 与 NaN 印 `—`，绝不印 `0.0%`。转给 [`num::pct_or_dash`]。
pub(crate) fn pct_text(v: Option<f64>) -> String {
    num::pct_or_dash(v)
}

/// 占比：`part / whole`，**比例（0–1）**。分母 0 给 `None`，别让 `0/0` 变成一个 0。
///
/// 这里必须除回 100：`num::pct` 给的是百分数（0–100），而 [`KpiValue::Percent`]
/// 与 [`pct_text`] 收的都是比例（0–1）。差一个 ×100 不会报错、不会红门禁，
/// 只会在页面上印出一个大了一百倍的数——线上首页真出过 `5618.4%`（应为 56.2%），
/// 起因就是 `format!("{:.1}%", x / y * 100.0)` 被换成 `num::pct` 时漏掉了这一步。
pub(crate) fn ratio(part: f64, whole: f64) -> Option<f64> {
    num::pct(part, whole).map(|p| p / 100.0)
}

/// 已经带百分比单位的数（图表算好的 0–100）→ 一位小数文案。
///
/// 图表的 `pct` 自己就乘过 100 了，再走 [`num::pct_or_dash`] 会变成 `3000%`，
/// 所以先除回去：口径仍只由那一处决定。
pub(crate) fn percent_text(p: f64) -> String {
    num::pct_or_dash(Some(p / 100.0))
}

/// 「占多少」的括号文案：两位小数。
///
/// 份额常常不到 1%（`0.37%`），一位小数会把「占一点点」抹成 `0.4%`；「占部门内
/// 0.0%」这种读法尤其像「几乎没有」，而它明明有几百条。
pub(crate) fn share_text(part: f64, whole: f64) -> String {
    match num::pct(part, whole) {
        Some(x) => format!("{x:.2}%"),
        None => NO_DATA.to_string(),
    }
}

/// 一格读数。
///
/// 只收已经算好的值：视图那边负责取数，这里负责「长什么样」。`hint` 是缺值时
/// 附在标签后的原因，有值时不显示。
#[component]
pub(crate) fn KpiBar(
    value: KpiValue,
    #[prop(into)] label: String,
    /// 缺值时附在标签后的原因；有值时不显示，所以大多数格子传 `None`。
    hint: Option<String>,
    #[prop(optional)] tier: Tier,
) -> impl IntoView {
    let missing = value.missing();
    let text = value.text();
    let class = settle_tier(tier, &value).class();
    let label = label_text(&label, missing, hint.as_deref());
    view! {
        <div class=class>
            <div class="num">{text}</div>
            <div class="lbl">{label}</div>
        </div>
    }
}

/// 装格子的面板。
///
/// 用 `section` 而不是又一层 `div`：这一块读起来是一条横向的数表，给它一个
/// 语义容器，读屏器才有一个可以整体跳过的落点。
#[component]
pub(crate) fn KpiRow(children: ChildrenFn) -> impl IntoView {
    view! { <section class="stats">{move || children()}</section> }
}

// 组件与纯函数在视图接线之前也算用过一遍：编译期引用让 clippy 知道它们不是死代码，
// 又不新增需要登记的 `allow(dead_code)`（同 ui/preview_table.rs 末尾的写法）。
#[cfg(not(test))]
const _: () = {
    let _ = Tier::Quiet;
    let _ = Tier::Warn;
    let _ = Tier::Bad;
    let _ = Tier::class;
    let _ = Tier::for_count;
    let _ = Tier::for_mismatch;
    let _ = KpiValue::missing;
    let _ = KpiValue::text;
    let _ = std::mem::size_of::<KpiValue>();
    let _ = settle_tier;
    let _ = label_text;
    let _ = pct_text;
    let _ = ratio;
    let _ = percent_text;
    let _ = share_text;
    let _ = KpiBar;
    let _ = KpiRow;
};

#[cfg(test)]
mod tests {
    use super::*;

    /// 分母进标签：这一格最容易被「数字好看」骗过去。
    ///
    /// 130 天印在屏幕上，读者读作「这批普遍很旧」；实际是九千条里只有几十条带时间戳。
    /// 分母一写，同一句话立刻变成「拿这点样本说的」。
    #[test]
    fn lag_label_carries_the_denominator() {
        let out = lag_label("更新滞后中位数（天）", Some(8_324), Some(0.994));
        assert_eq!(out, "更新滞后中位数（天） · 样本 8,324 条（99.4%）");
    }

    /// 老产物没有分母字段：标签原样，不许拿别的数字凑一个——
    /// 「不知道分母」被写成「分母是全部」是另一种骗。
    #[test]
    fn lag_label_stays_plain_without_denominator() {
        let label = "更新滞后中位数（天）";
        assert_eq!(lag_label(label, None, None), label);
        assert_eq!(lag_label(label, Some(10), None), label);
    }

    /// 分母塌了要把这格压成琥珀：数字看着正常，可用性已经变了。
    #[test]
    fn thin_sample_turns_the_tile_warn() {
        assert_eq!(lag_tier(Tier::Quiet, Some(0.18), Some(0.9)), Tier::Warn);
        assert_eq!(lag_tier(Tier::Quiet, Some(0.994), Some(0.9)), Tier::Quiet);
    }

    /// 没有判定线（老产物）就不标：宁可少说一句，也不在前端编一条线。
    #[test]
    fn no_floor_means_no_warn() {
        assert_eq!(lag_tier(Tier::Quiet, Some(0.05), None), Tier::Quiet);
        assert_eq!(lag_tier(Tier::Quiet, None, Some(0.9)), Tier::Quiet);
    }

    /// `to_html` 走字符串渲染，不起浏览器；executor 接住就丢，免得一创建就 panic。
    struct DropExecutor;

    impl leptos::task::CustomExecutor for DropExecutor {
        fn spawn(&self, _f: std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>) {}
        fn spawn_local(&self, _f: std::pin::Pin<Box<dyn std::future::Future<Output = ()>>>) {}
        fn poll_local(&self) {}
    }

    /// 同 `ui/preview_table.rs`：`.into_view().to_html()` 走字符串渲染。
    /// 别直接对 `AnyView` 调 `to_html`——那要 `ssr` 特性，本仓是纯 CSR。
    fn html<V: IntoView + 'static>(f: impl FnOnce() -> V) -> String {
        let _ = leptos::task::Executor::init_local_custom_executor(DropExecutor);
        Owner::new().with(|| f().into_view().to_html())
    }

    /// 直接调组件而不经 `view!`：`view!` 会把子组件转成 `AnyView`，而
    /// `AnyView::to_html` 要 `ssr` 特性，本仓是纯 CSR（同 ui/toast.rs 的写法）。
    fn bar(value: KpiValue, label: &str, hint: Option<&str>, tier: Tier) -> String {
        let label = label.to_string();
        let hint = hint.map(str::to_string);
        html(move || {
            KpiBar(
                KpiBarProps::builder()
                    .value(value)
                    .label(label)
                    .hint(hint)
                    .tier(tier)
                    .build(),
            )
        })
    }

    /// 验收点：0 不染色。写死 class 会把「不符 0 个」也染红，红就贬值了。
    #[test]
    fn zero_counts_stay_quiet_and_positive_ones_go_warn() {
        assert_eq!(Tier::for_count(0), Tier::Quiet);
        assert_eq!(Tier::for_count(1), Tier::Warn);
        assert_eq!(Tier::for_count(24_322), Tier::Warn);
    }

    /// 红只给「声明与实际不符」：有字段清单且确实不符才配。
    #[test]
    fn only_mismatch_with_a_basis_turns_red() {
        assert_eq!(Tier::for_mismatch(0, true), Tier::Quiet);
        assert_eq!(Tier::for_mismatch(3, true), Tier::Bad);
        // 没有字段清单：0 是 0/0，不是「全对」，红不红都说不通。
        assert_eq!(Tier::for_mismatch(0, false), Tier::Quiet);
        assert_eq!(Tier::for_mismatch(7, false), Tier::Quiet);
    }

    /// 验收点：缺值压回中性。`—` 染红会被读成「负样本很多」，其实是「算不出」。
    #[test]
    fn missing_values_never_keep_a_color() {
        for value in [
            KpiValue::Missing,
            KpiValue::Percent(None),
            KpiValue::Days(None),
        ] {
            assert!(value.missing(), "{value:?}");
            assert_eq!(settle_tier(Tier::Bad, &value), Tier::Quiet);
            assert_eq!(settle_tier(Tier::Warn, &value), Tier::Quiet);
        }
        assert!(!KpiValue::Count(0).missing(), "0 是测出来的，不是缺值");
        assert!(!KpiValue::Percent(Some(0.0)).missing());
        assert!(!KpiValue::Days(Some(0)).missing());
    }

    /// 验收点：数字走格式化模块。断言「和 format::num 逐字相同」，而不是抄一份期望值——
    /// 抄下来的期望值会和实现一起错。
    #[test]
    fn count_text_is_delegated_to_the_format_module() {
        for n in [0, 7, 999, 1_000, 24_322, u64::MAX] {
            assert_eq!(KpiValue::Count(n).text(), fmt_num(n), "{n}");
        }
        assert_eq!(KpiValue::Count(24_322).text(), "24,322");
    }

    /// 缺值印 `—`，不印 `0.0%`：一份没有样例的数据，印 0 等于替它说「很干净」。
    #[test]
    fn missing_numbers_print_the_placeholder() {
        assert_eq!(KpiValue::Percent(None).text(), NO_DATA);
        assert_eq!(KpiValue::Days(None).text(), NO_DATA);
        assert_eq!(KpiValue::Missing.text(), NO_DATA);
        // 真的 0 要照实印：不能为了防误读把真实结论一起抹掉。
        assert_eq!(KpiValue::Percent(Some(0.0)).text(), pct_text(Some(0.0)));
        assert_eq!(KpiValue::Days(Some(0)).text(), "0");
        assert_eq!(KpiValue::Percent(Some(0.3)).text(), "30.0%");
    }

    /// 分级只改颜色，class 前缀不变；`stat` 是样式表里的承重名。
    #[test]
    fn tier_maps_to_the_three_known_classes() {
        assert_eq!(Tier::Quiet.class(), "stat");
        assert_eq!(Tier::Warn.class(), "stat warn");
        assert_eq!(Tier::Bad.class(), "stat bad");
    }

    /// 验收点：结构和顺序。数字在前、标签在后（数字是主角），格子在面板里按调用顺序排。
    #[test]
    fn bars_render_number_before_label_in_call_order() {
        let rendered = html(|| {
            view! {
                <div class="stats">
                    <KpiBar value=KpiValue::Count(1) label="第一格" hint=None />
                    <KpiBar value=KpiValue::Count(2) label="第二格" hint=None />
                </div>
            }
        });
        let first = rendered.find("第一格").expect("缺第一格");
        let second = rendered.find("第二格").expect("缺第二格");
        assert!(first < second, "顺序被打乱：{rendered}");
        assert!(
            rendered.contains(r#"class="stats""#),
            "面板 class 丢了：{rendered}"
        );
        for label in ["第一格", "第二格"] {
            let at = rendered.find(label).unwrap();
            let num = rendered[..at].rfind(r#"class="num""#).expect("数字位缺失");
            let lbl = rendered[..at].rfind(r#"class="lbl""#).expect("标签位缺失");
            assert!(num < lbl, "数字必须排在标签前：{rendered}");
        }
    }

    /// 标签只在缺值时带上原因；有值时括号里那句原因是废话。
    #[test]
    fn hint_only_shows_up_when_the_value_is_missing() {
        let absent = bar(
            KpiValue::Percent(None),
            "样例级平均空值率",
            Some("本批没有样例"),
            Tier::Quiet,
        );
        assert!(absent.contains("本批没有样例"), "{absent}");
        assert!(
            absent.contains("样例级平均空值率（本批没有样例）"),
            "{absent}"
        );
        assert!(
            absent.contains(r#"class="stat""#),
            "缺值必须保持中性：{absent}"
        );

        let present = bar(
            KpiValue::Percent(Some(0.3)),
            "样例级平均空值率",
            Some("本批没有样例"),
            Tier::Warn,
        );
        assert!(!present.contains("本批没有样例"), "{present}");
        assert!(present.contains(r#"class="stat warn""#), "{present}");
    }

    /// 缺值的格子即使传了红档也要落回中性——调用方忘了把 tier 判一遍是常态。
    #[test]
    fn missing_value_overrides_a_red_tier_at_render_time() {
        let rendered = bar(KpiValue::Missing, "声明列数与实际不符", None, Tier::Bad);
        assert!(rendered.contains(r#"class="stat""#), "{rendered}");
        assert!(!rendered.contains("bad"), "{rendered}");
        assert!(rendered.contains(NO_DATA), "{rendered}");
    }

    /// 面板本身是 `section`：这一块是一条数表，不是又一层无名的 `div`。
    ///
    /// 按源码核而不是渲染后核：`children: Children` 是 `AnyView`，`to_html` 一
    /// 进到孩子就 panic（本仓没开 `ssr`）。同 `ui/verdict.rs` 扫源码的写法。
    #[test]
    fn row_is_a_labelled_section() {
        let src = include_str!("kpi.rs");
        assert!(
            src.contains(r#"<section class="stats">{children()}</section>"#),
            "面板必须是带 class 的 section"
        );
    }

    /// 文本转换全走 format::num：断言相等而不是抄期望值，免得两处一起跑偏。
    #[test]
    fn text_helpers_delegate_to_the_format_module() {
        for v in [None, Some(0.0), Some(0.3), Some(1.0), Some(f64::NAN)] {
            assert_eq!(pct_text(v), num::pct_or_dash(v), "{v:?}");
        }
        assert_eq!(ratio(0.0, 0.0), None);
        // `ratio` 是比例、`num::pct` 是百分数：两个数差一个 ×100，混用不报错。
        assert_eq!(ratio(3.0, 10.0), Some(0.3));
        assert_eq!(num::pct(3.0, 10.0), Some(30.0));
        assert_eq!(ratio(0.0, 0.0), num::pct(0.0, 0.0));

        // 图表给的是 0–100 的百分数，除以 100 再交给同一处格式化。
        assert_eq!(percent_text(6.7), pct_text(Some(0.067)));
        assert_eq!(percent_text(100.0), "100.0%");
        assert_eq!(percent_text(0.0), "0.0%");

        // 份额保留两位小数；空分母仍是破折号，不是 0.00%。
        assert_eq!(share_text(1.0, 8.0), "12.50%");
    }

    /// 首页那一格：13,665 / 24,322 = 56.2%。
    ///
    /// 2026-12-07 线上印的是 `5618.4%`——`ratio` 当时返回的是百分数，又乘了一次 100。
    /// 这条断言钉的是「印出来的那个字符串」，不是中间值：中间值相等而单位不同，
    /// 正是这次事故的形状。
    #[test]
    fn lag_over90_kpi_prints_a_percentage_not_a_percentage_squared() {
        let v = KpiValue::Percent(ratio(13_665.0, 24_322.0));
        assert_eq!(v.text(), "56.2%");
    }

    #[test]
    fn share_text_keeps_two_decimals() {
        assert_eq!(share_text(3.0, 800.0), "0.38%");
        assert_eq!(share_text(0.0, 0.0), NO_DATA);
    }
}
