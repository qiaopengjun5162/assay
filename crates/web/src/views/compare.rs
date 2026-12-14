//! 批次对比页 `#/compare?a=<日期>&b=<日期>`：两批七项计数并排，逐指标给出差值方向。
//!
//! 归 W051 所有。历史曲线已经攒了七项计数，但曲线只回答「趋势朝哪走」，回答不了
//! 「这一周到底变好了没有」——那要的是**两批放在一起**，逐项看差多少、朝哪边。
//! 所以这一页只做两件事：选两批，并排印出来。
//!
//! 四条规矩，改之前先读：
//!
//! 1. **方向与结论是两个信号，不许合成一个**。差值先落成 `Dir`（升 / 降 / 持平），
//!    再叠上指标的**极性**（`Polarity`）才得到 `Verdict`（变好了 / 变坏了 / 没变）。
//!    「超 90 天未更新」涨了是坏事，「体检条数」涨了是好事——同一个 ▲ 两种结论。
//!    所以表格里**箭头与文字都在**，颜色只是第三层：色弱、灰度打印、读屏三种读者
//!    各靠一种。
//! 2. **百分比只在一处算，且分母为 0 时给 `None`**。0 → 1,234 的「涨幅」是无穷大，
//!    写成 0% 会被读成「没变」。这里给破折号并说明「A 批是 0，不算百分比」；
//!    差值本身照给（`+1,234`），信息一点不少。
//! 3. **同批选两次与缺批是两种状态，各自有自己的句子**。两者都渲染成一张全 0 的
//!    表是这一页最容易犯的错：同批是真 0，缺批是「还没有数」。缺批还要说清缺的是
//!    A 还是 B，否则读者只知道「哪里不对」，不知道去改哪一边。
//! 4. **选择进地址栏**（`?a=` / `?b=`）：链接发出去，对方打开看到的是同样两批。
//!    地址里的日期在历史里对不上（旧链接、手改错一位）时退回缺省选择，而不是留一个
//!    选中不了的值——`<option selected>` 一个都匹配不上时浏览器只显示第一项，
//!    下拉框与状态会各说各话。
//!
//! 刻意的两处取舍：
//!
//! - **体检条数与有样例条数按「越多越好」算**。它们量的是覆盖面，不是问题数；掉一半
//!   意味着这一批只看了一半目录，把它读成「变好了」会掩盖掉这一点。真遇到平台断供
//!   导致的掉量，读数旁边还有绝对值可对。
//! - **问题分不进这一页**。分数随权重变，两批之间换过一次权重就不可比；这一页只
//!   印原始计数，和 `history/summary.json` 的七项一一对应。
//!
//! 文案暂时留在这个文件里：`ui/copy.rs` 是多任务共用的表，这一页进字典要等 W075 收口，
//! 先写在这儿，改动只落在自己名下这一个文件。

use crate::format::num::{fmt_num, pct};
use crate::model::HistoryPoint;
use crate::shell::{hash_query_string, query_value, set_query_in_hash, Route};
use crate::ui::breadcrumb::Breadcrumb;
use leptos::prelude::*;

/// 视图根节点的可测标识。native 下渲染不出视图，走查脚本只能靠这个属性认出页面。
pub(crate) const VIEW_MARKER: &str = "compare";

/// 地址栏里 A / B 两批的键名。三个地方共用（初值、写回、分享链接），只写在这里。
const KEY_A: &str = "a";
const KEY_B: &str = "b";

/// 指标极性：数值变大算好还是算坏。
///
/// 有这一个字段，`Verdict` 才是算出来的而不是各写一遍；漏了它，十个指标里有八个
/// 会默认成「涨了就是变坏」。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Polarity {
    HigherIsBetter,
    LowerIsBetter,
}

/// 一个指标：怎么读、叫什么、涨了是好是坏。
pub(crate) struct Metric {
    /// 稳定的键，落成 `data-metric`，走查与单测按它定位，不按行号。
    pub key: &'static str,
    pub label: &'static str,
    /// 单位。七项都是条数，写成字段是为了将来别处不再硬写「条」。
    pub unit: &'static str,
    pub polarity: Polarity,
    /// 从一批历史点里读出这一项。
    pub read: fn(&HistoryPoint) -> u64,
}

/// 七项指标，顺序即表格顺序：先覆盖面，后四类问题，最后是空值率。
///
/// 与 `history/summary.json` 的七个计数一一对应（`model::HistoryPoint` 同形）。
/// 缺一项就是一张少一行的表——`METRICS` 的长度与键唯一性由单测钉住。
pub(crate) const METRICS: [Metric; 7] = [
    Metric {
        key: "audited",
        label: "体检条数",
        unit: " 条",
        polarity: Polarity::HigherIsBetter,
        read: |p| p.audited,
    },
    Metric {
        key: "with-preview",
        label: "有样例的条数",
        unit: " 条",
        polarity: Polarity::HigherIsBetter,
        read: |p| p.with_preview,
    },
    Metric {
        key: "lag-over90",
        label: "超 90 天未更新",
        unit: " 条",
        polarity: Polarity::LowerIsBetter,
        read: |p| p.lag_over90,
    },
    Metric {
        key: "mismatch",
        label: "声明列数与实际不符",
        unit: " 条",
        polarity: Polarity::LowerIsBetter,
        read: |p| p.mismatch,
    },
    Metric {
        key: "all-empty",
        label: "存在整列全空",
        unit: " 条",
        polarity: Polarity::LowerIsBetter,
        read: |p| p.all_empty,
    },
    Metric {
        key: "stopped",
        label: "停更",
        unit: " 条",
        polarity: Polarity::LowerIsBetter,
        read: |p| p.stopped,
    },
    Metric {
        key: "empty-over30",
        label: "空值率超 30%",
        unit: " 条",
        polarity: Polarity::LowerIsBetter,
        read: |p| p.empty_over30,
    },
];

/// 差值方向。`Flat` 是精确相等，没有容差：计数值没有测量噪声，差 1 条就是差 1 条。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Dir {
    Up,
    Down,
    Flat,
}

impl Dir {
    /// 从带符号的差值判方向。
    pub(crate) fn of(delta: i128) -> Self {
        match delta.signum() {
            1 => Self::Up,
            -1 => Self::Down,
            _ => Self::Flat,
        }
    }

    /// 方向符号。`aria-hidden` 由视图加：旁边有正负号与结论文字，读屏不必听「向上三角」。
    pub(crate) fn symbol(self) -> &'static str {
        match self {
            Self::Up => "▲",
            Self::Down => "▼",
            Self::Flat => "=",
        }
    }

    /// 方向的说法。单测与 `title` 用得上，页面上靠符号。
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Up => "上升",
            Self::Down => "下降",
            Self::Flat => "持平",
        }
    }
}

/// 结论：三态，且三态各有自己的符号与文字，不只靠颜色。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Verdict {
    Better,
    Worse,
    Same,
}

impl Verdict {
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Better => "变好了",
            Self::Worse => "变坏了",
            Self::Same => "没变",
        }
    }

    /// 结论自己的符号。特意与方向箭头（▲▼）分开：变好可能是升也可能是降，
    /// 两套符号长得一样就分不出「朝哪走」与「好不好」。
    pub(crate) fn mark(self) -> &'static str {
        match self {
            Self::Better => "✓",
            Self::Worse => "✗",
            Self::Same => "＝",
        }
    }

    /// 结论的样式类。颜色只是第三层信号，符号与文字先到。
    pub(crate) fn class(self) -> &'static str {
        match self {
            Self::Better => "v-better",
            Self::Worse => "v-worse",
            Self::Same => "v-same",
        }
    }
}

/// 带符号差值：B 减 A。`i128` 而不是 `u64`：减反了要留负号，而 `u64` 相减
/// 在 `a > b` 时 panic（debug）或回绕（release），两种都不是「差值是负的」。
pub(crate) fn delta(a: u64, b: u64) -> i128 {
    b as i128 - a as i128
}

/// 方向 + 极性 → 结论。这是整个页面唯一一处「好不好」的判定。
pub(crate) fn verdict(dir: Dir, polarity: Polarity) -> Verdict {
    match (dir, polarity) {
        (Dir::Flat, _) => Verdict::Same,
        (Dir::Up, Polarity::HigherIsBetter) | (Dir::Down, Polarity::LowerIsBetter) => {
            Verdict::Better
        }
        (Dir::Up, Polarity::LowerIsBetter) | (Dir::Down, Polarity::HigherIsBetter) => {
            Verdict::Worse
        }
    }
}

/// 差值文字：`+1,234` / `-1,234` / `0`。
///
/// 零就写一个 `0`，不带正负号：`+0` 看着像「多了 0 条」，而它和「持平」是同一件事。
pub(crate) fn fmt_delta(d: i128) -> String {
    match d.signum() {
        0 => "0".to_string(),
        s => {
            let sign = if s > 0 { "+" } else { "-" };
            format!("{sign}{}", fmt_num(d.unsigned_abs() as u64))
        }
    }
}

/// 变化百分比。A 批为 0 时没有百分比（返回 `None`），交给视图印破折号。
///
/// `format::num::pct` 已经在分母为 0 时给 `None`，这里只是把「哪一端是分母」说清：
/// 分母永远是 A（较早的那批），差值是 B 减 A。
pub(crate) fn pct_change(a: u64, b: u64) -> Option<f64> {
    pct(delta(a, b) as f64, a as f64)
}

/// 百分比文字。到 1,000% 为止保留整数或一位小数，再往上换成整数并分组——
/// 量级悬殊时 `+999,900.0%` 的小数位没有信息量，反而挡住整数部分。
pub(crate) fn fmt_pct(p: f64) -> String {
    let sign = if p < 0.0 { "-" } else { "+" };
    let v = p.abs();
    if v >= 1000.0 {
        format!("{sign}{}%", fmt_num(v.round() as u64))
    } else if v >= 10.0 {
        format!("{sign}{v:.0}%")
    } else {
        format!("{sign}{v:.1}%")
    }
}

/// 选择解析出来的三种状态。
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Pair {
    /// 两批都在，且不是同一批。
    Ready(HistoryPoint, HistoryPoint),
    /// A 与 B 是同一批：差值全是 0，但那是「同一个数减自己」，不是「没变化」。
    SameBatch(HistoryPoint),
    /// 有一端（或两端）在历史里找不到。
    Missing(Missing),
}

/// 缺哪一端。分开而不是一个 `bool`：提示要说得出来缺 A 还是缺 B。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Missing {
    A,
    B,
    Both,
}

impl Missing {
    /// 提示标题。缺哪端写哪端，不写「批次不全」这种要读者自己对的话。
    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::A => "缺 A 批",
            Self::B => "缺 B 批",
            Self::Both => "A、B 两批都没有",
        }
    }

    /// `data-missing` 的值，给走查用。
    pub(crate) fn attr(self) -> &'static str {
        match self {
            Self::A => "a",
            Self::B => "b",
            Self::Both => "both",
        }
    }
}

/// 一条点的选择键：身份已知时是 `源名@日期`，身份未知时**就是日期**。
///
/// 日期在后、源名在前。**不做字符串反解**：`find` 是拿每个点现算的键去比，所以源名里
/// 就算有 `@` 也不会把键撕开。
///
/// 为什么带源名：两个源同一批日期是常态（都是同一天跑的），只用日期时它们在下拉框里
/// 长得一模一样、`find` 还会认错成同一条。
///
/// 为什么未知时**不带** `@`：老日志（`platform` 为 `None`）的键必须是 `2026-11-14`
/// 本身，与多源之前的口径逐字相同。已经有读者把 `#/compare?a=2026-11-14&b=2026-11-21`
/// 这样的链接发出去了，加一个多源能力不该把它们全废掉——被废掉的链接不会报错，
/// 只会安静地退回缺省两批，读者以为链接坏了。空白源名在导出侧与 `log_platform` 里
/// 已经归成未知，所以不会出现 `""@日期` 与 `日期` 撞车。
pub(crate) fn key_of(p: &HistoryPoint) -> String {
    match p.platform.as_deref() {
        Some(src) => format!("{src}@{}", p.date),
        None => p.date.clone(),
    }
}

/// 下拉框里显示的文本：`源名 · 日期`。
///
/// 源名未知时写「未标注源」——不猜成当前批次，也不留空（空着会被读成「这条没有源」）。
pub(crate) fn label_of(p: &HistoryPoint) -> String {
    format!(
        "{} · {}",
        p.platform.as_deref().unwrap_or("未标注源"),
        p.date
    )
}

/// 两批是否跨源。
///
/// 跨源与同源是两套读法：同源比的是「隔了一段时间变了多少」，跨源比的是「同一套阈值下
/// 两个平台差多少」——后者没有前后关系，所以结论列不能印「变好了 / 变坏了」。
pub(crate) fn is_cross(pa: &HistoryPoint, pb: &HistoryPoint) -> bool {
    pa.platform != pb.platform
}

/// 按选择键找一条。同一键重复出现时认第一条（历史不该重复，重复也不该让页面出错）。
fn find<'a>(points: &'a [HistoryPoint], key: &str) -> Option<&'a HistoryPoint> {
    points.iter().find(|p| key_of(p) == key)
}

/// 三段状态判定。**纯函数**：历史、两个键进，状态出，不碰 DOM。
pub(crate) fn resolve(points: &[HistoryPoint], a: &str, b: &str) -> Pair {
    let (fa, fb) = (find(points, a), find(points, b));
    match (fa, fb) {
        (None, None) => Pair::Missing(Missing::Both),
        (None, Some(_)) => Pair::Missing(Missing::A),
        (Some(_), None) => Pair::Missing(Missing::B),
        (Some(x), Some(y)) if key_of(x) == key_of(y) => Pair::SameBatch(x.clone()),
        (Some(x), Some(y)) => Pair::Ready(x.clone(), y.clone()),
    }
}

/// 候选项排序：日期倒序（最新在前），同一日期按源名升序，同一键只留一条。
///
/// 倒序的是日期不是源名：同日期下源名的顺序若也跟着倒，下拉框里两个源的先后会随排序
/// 写法的变化摇摆，读者每次打开看到的顺序不一样。
fn ordered(points: &[HistoryPoint]) -> Vec<&HistoryPoint> {
    let mut kept: Vec<&HistoryPoint> = points.iter().collect();
    kept.sort_by(|x, y| {
        y.date
            .cmp(&x.date)
            .then_with(|| x.platform.cmp(&y.platform))
    });
    kept.dedup_by(|x, y| key_of(x) == key_of(y));
    kept
}

/// 可选批次的键，与 [`ordered`] 同序。
pub(crate) fn choices(points: &[HistoryPoint]) -> Vec<String> {
    ordered(points).into_iter().map(key_of).collect()
}

/// 可选批次的 `(键, 显示文本)`，与 [`choices`] 同序。
///
/// 下拉框两个都要：值是键（写进地址栏），文本要带源名（否则两个源同一日期的选项分不
/// 开）。分成两个函数是为了让 [`choices`] 的既有调用方与单测不必知道文本长什么样。
pub(crate) fn choice_labels(points: &[HistoryPoint]) -> Vec<(String, String)> {
    ordered(points)
        .into_iter()
        .map(|p| (key_of(p), label_of(p)))
        .collect()
}

/// 初值：先认地址栏，认不上就退回「最近两批」。
///
/// 只有地址里的日期在候选项里、且两端都可用时才采纳——否则下拉框会出现一个
/// 选中不了的 `<option>`，浏览器显示第一项，而状态还是那个旧日期。
/// 返回 `Option`：历史不够两批时可能一端或两端都没有。
pub(crate) fn initial(query: &str, choices: &[String]) -> (Option<String>, Option<String>) {
    let pick = |key: &str| query_value(query, key).filter(|v| choices.iter().any(|c| c == v));
    let hinted = (pick(KEY_A), pick(KEY_B));
    if hinted.0.is_some() && hinted.1.is_some() {
        return hinted;
    }
    // 缺省：最新一批放 B，前一批放 A（A 是较早的那一端，差值方向才是「后来的减之前的」）。
    let b = choices.first().cloned();
    let a = choices.get(1).cloned();
    (a, b)
}

/// 分享链接。两批都进地址，路由本身是 `#/compare`。
pub(crate) fn href_for(a: &str, b: &str) -> String {
    crate::state::url::merge_query(
        &crate::shell::route_to_hash(&crate::shell::Route::Compare),
        &[(KEY_A, Some(a)), (KEY_B, Some(b))],
    )
}

/// 「同批」提示的正文：把那个日期说出来，并给一句怎么换。
fn same_batch_note(date: &str) -> String {
    format!(
        "A 与 B 选的是同一批（{date}），七项差值因此全是 0——这是同一个数减自己，\
         不表示这一批没有变化。换一边的选样器另挑一批再看。"
    )
}

/// 缺批提示的正文。历史不足两批是最常见的缺批原因，单独说清，不让人去翻选样器。
fn missing_note(missing: Missing, have: usize) -> String {
    let side = match missing {
        Missing::A => "地址里的 A 批在历史里找不到，或这一端还没选",
        Missing::B => "地址里的 B 批在历史里找不到，或这一端还没选",
        Missing::Both => "地址里两批都没写，或写的日期在历史里都对不上",
    };
    if have < 2 {
        format!("{side}。历史里目前只有 {have} 批，等下一次跑批落盘之后才有第二批可比。")
    } else {
        format!("{side}。从上面的两个选样器里各挑一批。")
    }
}

/// 并排表。`same` 为真时差值列照印（全是 0），但列题说明这是同一个数减自己。
///
/// `pa` 是 A（被减数），`pb` 是 B（减数）。七行由 `METRICS` 决定，这里不写死行。
///
/// `cross` 为真时两批不是同一个源：结论列换成中性的方向词，表头跟着改成「方向」，
/// 并在表后说清为什么——「变好了」要的是同一批数据隔一段时间再量一次，跨源没有前后
/// 关系，印上去就是编。
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "same / cross 不互斥：same=同一批时间对同一批（自对自），cross=跨源。caller 里两处写 `true, false` / `false, cross`，两个位量都带名字，读得懂；合一个 CompareMode enum 反而丢开三态语义。"
)]
fn cmp_table(pa: HistoryPoint, pb: HistoryPoint, same: bool, cross: bool) -> AnyView {
    let zero_base = pa.audited == 0 || pb.audited == 0;
    // 源名先落成 owned：`cross.then(|| view! {…})` 的闭包要 'static，借用活不到那里。
    let (src_a, src_b) = (src_of(&pa).to_string(), src_of(&pb).to_string());
    let rows = METRICS
        .iter()
        .map(|m| {
            let (va, vb) = ((m.read)(&pa), (m.read)(&pb));
            let d = delta(va, vb);
            let dir = Dir::of(d);
            let v = verdict(dir, m.polarity);
            let scale = if m.polarity == Polarity::LowerIsBetter {
                "越低越好"
            } else {
                "越高越好"
            };
            let change = match pct_change(va, vb) {
                Some(p) => view! { <span class="cmp-pct">{fmt_pct(p)}</span> }.into_any(),
                None => view! {
                    <span class="cmp-pct is-na"
                        title="A 批这一项是 0，涨幅没有分母，改看左边的绝对值">"—"</span>
                }
                .into_any(),
            };
            view! {
                <tr data-metric=m.key>
                    <th scope="row" class="c-metric">
                        {m.label}
                        <span class="c-scale">{scale}</span>
                    </th>
                    <td class="c-num">{fmt_num(va)}</td>
                    <td class="c-num">{fmt_num(vb)}</td>
                    <td class="c-delta">
                        <span class="cmp-arrow" title=dir.word() aria-hidden="true">{dir.symbol()}</span>
                        <span class="cmp-diff">{fmt_delta(d)}{m.unit}</span>
                        {change}
                    </td>
                    <td class="c-verdict">
                        {if cross {
                            view! {
                                <span class="cmp-verdict v-same">
                                    <span class="cmp-mark" aria-hidden="true">{dir.symbol()}</span>
                                    {dir.word()}
                                </span>
                            }
                            .into_any()
                        } else {
                            view! {
                                <span class=format!("cmp-verdict {}", v.class())>
                                    <span class="cmp-mark" aria-hidden="true">{v.mark()}</span>
                                    {v.word()}
                                </span>
                            }
                            .into_any()
                        }}
                    </td>
                </tr>
            }
        })
        .collect_view();

    view! {
        <div class="tablewrap">
            <table class="cmptable">
                <caption>
                    {same.then_some("同一批：")}
                    "A 批 " <b>{pa.date.clone()}</b> " 对 B 批 " <b>{pb.date.clone()}</b>
                    // 跨源才补源名：同源时两列本来就是同一个平台，写出来只是噪音。
                    {cross.then(|| view! {
                        <span class="cmp-src">
                            "（A：" {src_a.clone()} "；B：" {src_b.clone()} "）"
                        </span>
                    })}
                </caption>
                <thead>
                    <tr>
                        <th scope="col">"指标"</th>
                        <th scope="col" class="c-num">"A 批"</th>
                        <th scope="col" class="c-num">"B 批"</th>
                        <th scope="col">"差值（B − A）"</th>
                        <th scope="col">{if cross { "方向" } else { "结论" }}</th>
                    </tr>
                </thead>
                <tbody>{rows}</tbody>
            </table>
        </div>
        <p class="hint cmp-note">
            "七项都是原始计数，来自 " <code>"history/summary.json"</code>
            "。问题分不进这一页：分数随权重变，两批之间换过权重就不可比。"
        </p>
        {zero_base.then(|| view! {
            <p class="hint cmp-warn" role="note">
                "有一批的体检条数是 0（这一批没体检到任何条目）：它的各项读数是 0，"
                "但和「确实一条都没有」不是一个意思，差值会显得特别大。"
            </p>
        })}
        {cross.then(|| view! {
            <p class="hint cmp-warn" role="note">
                "这两批不是同一个源的前后两轮：差值是两个平台在同一套阈值下的读数差，"
                "不代表谁比谁好。所以这一列只给方向（升 / 降 / 持平），不给「变好了 / 变坏了」"
                "——后者要的是同一批数据隔一段时间再量一次。"
            </p>
        })}
    }
    .into_any()
}

/// 源名的显示文本。未知写「未标注源」：老日志没有这个字段，猜成当前批次就是把两批
/// 不同平台的数据说成同一个源。
fn src_of(p: &HistoryPoint) -> &str {
    p.platform.as_deref().unwrap_or("未标注源")
}

/// A 端选样器的标签。同源时带「较早」，跨源时去掉——两个平台没有先后。
fn label_a(cross: bool) -> &'static str {
    if cross {
        "批次 A（作被减数）"
    } else {
        "批次 A（较早，作被减数）"
    }
}

/// B 端选样器的标签。理由同 [`label_a`]。
fn label_b(cross: bool) -> &'static str {
    if cross {
        "批次 B（作减数）"
    } else {
        "批次 B（较晚，作减数）"
    }
}

/// 当前选择是否跨源：两端都找得到，且不同源。
fn picks_are_cross(points: &[HistoryPoint], a: &str, b: &str) -> bool {
    match resolve(points, a, b) {
        Pair::Ready(pa, pb) => is_cross(&pa, &pb),
        _ => false,
    }
}

/// 视图。`route` 只用于面包屑；选择状态活在这一层，地址栏是它唯一的初值来源。
pub(crate) fn compare_view(points: Vec<HistoryPoint>, route: RwSignal<Route>) -> impl IntoView {
    let keys = choices(&points);
    let (init_a, init_b) = initial(&hash_query_string(), &keys);
    let a = RwSignal::new(init_a.unwrap_or_default());
    let b = RwSignal::new(init_b.unwrap_or_default());

    // 换一边就把两端一起写进地址栏：只写变的那一端会让链接带上另一半的旧值。
    let write = move || {
        set_query_in_hash(&[
            (KEY_A, Some(a.get_untracked())),
            (KEY_B, Some(b.get_untracked())),
        ]);
    };

    let have = keys.len();
    let options = choice_labels(&points);
    let option_view = move |sig: RwSignal<String>| {
        options
            .clone()
            .into_iter()
            .map(|(key, shown)| {
                let sel = key.clone();
                view! {
                    <option value=key.clone() selected=move || sig.get() == sel>{shown}</option>
                }
            })
            .collect_view()
    };
    let opts_a = option_view(a).into_any();
    let opts_b = option_view(b).into_any();

    view! {
        <div class="cmp" data-view=VIEW_MARKER>
            <Breadcrumb route=route />
            <h1 class="detail-title">"两批并排对比"</h1>
            <p class="hint cmp-lede">
                "同一次体检的两次跑批，并排看差多少、朝哪边。差值一律是 B 减 A："
                <b>"负数是降，正数是升"</b>
                "。箭头与「变好了／变坏了」两个信号都在，颜色只是第三层。"
                "两份数据各自照同一套阈值体检，不评价数据本身准不准。"
            </p>
            <p class="hint cmp-share">
                "地址栏带着这两批，链接发给同事，对方打开看到的是同样两批。"
            </p>

            <div class="cmp-picks">
                <label class="cmp-pickwrap" for="cmp-a">
                    <span class="cmp-picklabel">{
                        let pts = points.clone();
                        move || label_a(picks_are_cross(&pts, &a.get(), &b.get()))
                    }</span>
                    <select id="cmp-a" class="cmp-pick" prop:value=move || a.get()
                        on:change=move |e| {
                            a.set(event_target_value(&e));
                            write();
                        }>{opts_a}</select>
                </label>
                <label class="cmp-pickwrap" for="cmp-b">
                    <span class="cmp-picklabel">{
                        let pts = points.clone();
                        move || label_b(picks_are_cross(&pts, &a.get(), &b.get()))
                    }</span>
                    <select id="cmp-b" class="cmp-pick" prop:value=move || b.get()
                        on:change=move |e| {
                            b.set(event_target_value(&e));
                            write();
                        }>{opts_b}</select>
                </label>
            </div>

            {move || match resolve(&points, &a.get(), &b.get()) {
                Pair::Missing(m) => {
                    view! {
                        <section class="cmp-missing" data-missing=m.attr() role="status">
                            <h2>{m.title()}</h2>
                            <p>{missing_note(m, have)}</p>
                            <p class="hint">
                                "这一页只读已经落盘的历史批次，等不了没发生的那一批："
                                "先看 " <a href="#/">"数据集目录"</a>
                                " 里当前的读数，等下一批跑完再回来。"
                            </p>
                        </section>
                    }
                    .into_any()
                }
                Pair::SameBatch(p) => {
                    view! {
                        <section class="cmp-same" role="status">
                            <h2>"两批是同一批"</h2>
                            <p>{same_batch_note(&p.date)}</p>
                        </section>
                        {cmp_table(p.clone(), p, true, false)}
                    }
                    .into_any()
                }
                Pair::Ready(pa, pb) => {
                    let cross = is_cross(&pa, &pb);
                    view! { {cmp_table(pa, pb, false, cross)} }.into_any()
                }
            }}
        </div>
    }
}

// 编译期引用：`href_for` 与几个只被单测/其它模块间接读到的符号靠这一段标成已用，
// 不为它们新开 `#[allow(dead_code)]` 例外。
#[cfg(not(test))]
const _: () = {
    let _ = fmt_delta;
    let _ = fmt_pct;
    let _ = pct_change;
    let _ = choices;
    let _ = choice_labels;
    let _ = key_of;
    let _ = label_of;
    let _ = is_cross;
    let _ = resolve;
    let _ = href_for;
    let _ = METRICS.len();
    let _ = Pair::Ready;
    let _ = Missing::Both;
};

#[cfg(test)]
mod tests {
    use super::*;

    fn point(date: &str, audited: u64, lag: u64, mismatch: u64) -> HistoryPoint {
        HistoryPoint {
            date: date.to_string(),
            audited,
            lag_over90: lag,
            mismatch,
            ..Default::default()
        }
    }

    /// 带源名的点。`point` 的源名是 `None`（身份未知），多源对比的判据要靠这一条。
    fn src_point(src: &str, date: &str, audited: u64, lag: u64, mismatch: u64) -> HistoryPoint {
        HistoryPoint {
            platform: Some(src.to_string()),
            ..point(date, audited, lag, mismatch)
        }
    }

    /// 七项、键唯一、每个键都能安全落成 `data-metric`。少一项就是一张少一行的表。
    #[test]
    fn metrics_are_seven_and_unique() {
        assert_eq!(METRICS.len(), 7, "历史里七项计数，表格就该七行");
        let mut keys: Vec<&str> = METRICS.iter().map(|m| m.key).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), 7, "指标键有重复，走查会定位到两行");
        for m in METRICS {
            assert!(!m.label.is_empty(), "{} 没有标签", m.key);
            assert!(
                m.key
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
                "{} 只许小写字母、数字与连字符（落成 data-metric）",
                m.key
            );
        }
    }

    /// 极性表本身要对：体检条数与有样例条数越高越好，四类问题与空值率越低越好。
    #[test]
    fn polarity_follows_the_meaning_of_each_metric() {
        for m in METRICS {
            let want = match m.key {
                "audited" | "with-preview" => Polarity::HigherIsBetter,
                _ => Polarity::LowerIsBetter,
            };
            assert_eq!(m.polarity, want, "{} 的极性写反了", m.key);
        }
    }

    /// 差值两个方向都留符号，掉回去是负数而不是 0 或回绕。
    #[test]
    fn delta_keeps_the_sign() {
        assert_eq!(delta(100, 137), 37);
        assert_eq!(delta(137, 100), -37, "降下来必须是负数");
        assert_eq!(delta(7, 7), 0);
        assert_eq!(
            delta(u64::MAX, 0),
            -(u64::MAX as i128),
            "反着减到边界不回绕"
        );
    }

    /// 方向判定只看符号。
    #[test]
    fn dir_is_the_sign_only() {
        assert_eq!(Dir::of(1), Dir::Up);
        assert_eq!(Dir::of(-1), Dir::Down);
        assert_eq!(Dir::of(0), Dir::Flat);
        assert_eq!(Dir::of(1_000_000_000_000), Dir::Up);
    }

    /// 同一对方向，极性相反就得到相反结论——这是这一页最容易写反的一处。
    #[test]
    fn verdict_combines_direction_with_polarity() {
        for (dir, pol, want) in [
            (Dir::Up, Polarity::HigherIsBetter, Verdict::Better),
            (Dir::Up, Polarity::LowerIsBetter, Verdict::Worse),
            (Dir::Down, Polarity::HigherIsBetter, Verdict::Worse),
            (Dir::Down, Polarity::LowerIsBetter, Verdict::Better),
            (Dir::Flat, Polarity::HigherIsBetter, Verdict::Same),
            (Dir::Flat, Polarity::LowerIsBetter, Verdict::Same),
        ] {
            assert_eq!(verdict(dir, pol), want, "{dir:?} + {pol:?}");
        }
    }

    /// 结论三态有两种互不相同的记号：文字、符号。颜色只是第三层。
    #[test]
    fn verdicts_have_distinct_words_and_marks() {
        let all = [Verdict::Better, Verdict::Worse, Verdict::Same];
        let words: Vec<&str> = all.iter().map(|v| v.word()).collect();
        let marks: Vec<&str> = all.iter().map(|v| v.mark()).collect();
        assert_eq!(words, ["变好了", "变坏了", "没变"]);
        let mut uniq = marks.clone();
        uniq.sort_unstable();
        uniq.dedup();
        assert_eq!(uniq.len(), 3, "三个结论的符号不许撞：{marks:?}");
        let classes: Vec<&str> = all.iter().map(|v| v.class()).collect();
        assert_eq!(classes, ["v-better", "v-worse", "v-same"]);
    }

    /// 方向符号三态互不相同（空符号等于只剩颜色）。
    #[test]
    fn dir_symbols_are_distinct() {
        let syms = [Dir::Up.symbol(), Dir::Down.symbol(), Dir::Flat.symbol()];
        assert_eq!(syms, ["▲", "▼", "="]);
    }

    /// 零基没有百分比：分母是 0 时给 `None`，不返回 inf 也不返回 0.0。
    #[test]
    fn pct_is_none_on_zero_base() {
        assert_eq!(pct_change(0, 1234), None);
        assert_eq!(pct_change(0, 0), None);
        let p = pct_change(100, 150).expect("有分母就算得出来");
        assert!((p - 50.0).abs() < 1e-9, "50 条 / 100 条 = +50%：{p}");
        assert!(pct_change(100, 50).expect("有分母").is_sign_negative());
    }

    /// 差值文字带符号与千分位，0 不带符号。
    #[test]
    fn delta_text_is_signed_and_grouped() {
        assert_eq!(fmt_delta(0), "0");
        assert_eq!(fmt_delta(1234), "+1,234");
        assert_eq!(fmt_delta(-1234), "-1,234");
        assert_eq!(
            fmt_delta(i128::from(u64::MAX)),
            "+18,446,744,073,709,551,615"
        );
    }

    /// 量级悬殊时百分比收成整数并分组，不拖一串小数。
    #[test]
    fn pct_text_keeps_magnitude_readable() {
        assert_eq!(fmt_pct(0.4), "+0.4%");
        assert_eq!(fmt_pct(-0.4), "-0.4%");
        assert_eq!(fmt_pct(50.0), "+50%");
        assert_eq!(fmt_pct(999_900.0), "+999,900%");
        assert_eq!(fmt_pct(-1000.0), "-1,000%");
        assert!(!fmt_pct(999_900.0).contains('.'));
    }

    /// 同批选两次是独立状态，不是「两批全 0」。
    #[test]
    fn same_batch_is_its_own_state() {
        let pts = [
            point("2026-11-14", 100, 5, 1),
            point("2026-11-21", 90, 3, 0),
        ];
        let k = key_of(&pts[0]);
        match resolve(&pts, &k, &k) {
            Pair::SameBatch(p) => assert_eq!(p.date, "2026-11-14"),
            other => panic!("同批应落 SameBatch，实际 {other:?}"),
        }
    }

    /// 缺批要说是缺哪一边，两端都缺另算一档。
    #[test]
    fn missing_names_the_side() {
        let only = point("2026-11-21", 90, 3, 0);
        let k = key_of(&only);
        let pts = [only];
        assert_eq!(resolve(&pts, "", &k), Pair::Missing(Missing::A));
        assert_eq!(resolve(&pts, &k, ""), Pair::Missing(Missing::B));
        assert_eq!(resolve(&pts, "", ""), Pair::Missing(Missing::Both));
        assert_eq!(
            resolve(&pts, "2026-01-01", &k),
            Pair::Missing(Missing::A),
            "地址里的键对不上，也算缺这一端"
        );
        assert_eq!(Missing::A.title(), "缺 A 批");
        assert_eq!(Missing::Both.title(), "A、B 两批都没有");
        assert_eq!(Missing::B.attr(), "b");
    }

    /// 缺批正文在「历史不足两批」时说清是批次不够，不把人赶去选样器。
    #[test]
    fn missing_note_offers_the_right_next_step() {
        let one = missing_note(Missing::B, 1);
        assert!(one.contains("只有 1 批"), "{one}");
        assert!(one.contains("B 批"), "{one}");
        let many = missing_note(Missing::A, 5);
        assert!(many.contains("选样器"), "{many}");
        assert!(!many.contains("只有"), "有 5 批时不该说批次不够：{many}");
    }

    /// 同批提示要说日期，并给出下一步。
    #[test]
    fn same_batch_note_names_the_date() {
        let n = same_batch_note("2026-11-14");
        assert!(n.contains("2026-11-14"), "{n}");
        assert!(n.contains("同一批"), "{n}");
        assert!(n.contains("选样器"), "{n}");
    }

    /// 候选项倒序去重：最新的在最前，同一键只留一条。
    #[test]
    fn choices_are_newest_first_and_deduped() {
        let pts = [
            point("2026-11-07", 1, 0, 0),
            point("2026-11-21", 1, 0, 0),
            point("2026-11-14", 1, 0, 0),
            point("2026-11-14", 1, 0, 0),
        ];
        assert_eq!(
            choices(&pts),
            ["2026-11-21", "2026-11-14", "2026-11-07"],
            "这些点都没标源：键就是日期，与多源之前的口径逐字相同"
        );
    }

    /// 两个源同一批日期必须能分开选。
    ///
    /// 这是多源对比存在的理由：只用日期做键时，它们会撞成一条（`find` 认第一条），
    /// 读者看到的是「两批选的是同一批」——而它们根本不是同一个平台。
    #[test]
    fn two_sources_on_the_same_date_stay_two_choices() {
        let pts = [
            src_point("浙江", "2026-11-14", 100, 5, 1),
            src_point("赛事", "2026-11-14", 80, 2, 0),
        ];
        let ks = choices(&pts);
        assert_eq!(ks.len(), 2, "同日期的两个源要各占一个选项：{ks:?}");
        assert_ne!(ks[0], ks[1]);
        match resolve(&pts, &ks[0], &ks[1]) {
            Pair::Ready(pa, pb) => {
                assert_eq!(pa.platform.as_deref(), Some("浙江"));
                assert_eq!(pb.platform.as_deref(), Some("赛事"));
            }
            other => panic!("跨源应落 Ready，实际 {other:?}"),
        }
    }

    /// 跨源判定只看源名：同源（即使日期不同）不是跨源，源名不同（即使日期相同）是。
    #[test]
    fn cross_means_different_platforms() {
        let zj = src_point("浙江", "2026-11-14", 100, 5, 1);
        let zj_later = src_point("浙江", "2026-11-21", 100, 5, 1);
        let hz = src_point("赛事", "2026-11-14", 100, 5, 1);
        assert!(!is_cross(&zj, &zj_later), "同源隔一周不算跨源");
        assert!(is_cross(&zj, &hz), "同日期不同源算跨源");
        // 身份未知与有源名：不能当成同一个源（未知不猜成谁）。
        let unknown = point("2026-11-14", 100, 5, 1);
        assert!(is_cross(&unknown, &zj), "身份未知的点不能冒充有源名的点");
        assert!(
            !is_cross(&unknown, &unknown),
            "两个都未知也不是跨源——它们可能是同一批"
        );
    }

    /// 键与显示文本的形状：键是 `源@日期`（未知时就是日期），文本是 `源 · 日期`
    /// （未知时写「未标注源」，不猜也不留空）。
    #[test]
    fn key_and_label_carry_the_source() {
        let zj = src_point("浙江", "2026-11-14", 1, 0, 0);
        assert_eq!(key_of(&zj), "浙江@2026-11-14");
        assert_eq!(label_of(&zj), "浙江 · 2026-11-14");
        let unknown = point("2026-11-14", 1, 0, 0);
        assert_eq!(
            key_of(&unknown),
            "2026-11-14",
            "未知时键必须与多源之前逐字相同：老分享链接靠它活着"
        );
        assert_eq!(label_of(&unknown), "未标注源 · 2026-11-14");
    }

    /// `choice_labels` 与 `choices` 同序：下拉框的值与文本不能错位。
    #[test]
    fn labels_line_up_with_keys() {
        let pts = [
            src_point("赛事", "2026-11-14", 1, 0, 0),
            src_point("浙江", "2026-11-21", 1, 0, 0),
            src_point("浙江", "2026-11-14", 1, 0, 0),
            // 身份未知：键就是日期，不带 `@`。这一行不是凑数——它钉住「未知源也能进
            // 下拉框，且键与多源之前逐字相同」，少一个点这条测试就只验了带源那一半。
            point("2026-11-07", 1, 0, 0),
        ];
        let ks = choices(&pts);
        let ls = choice_labels(&pts);
        assert_eq!(ls.len(), ks.len());
        for (i, (k, shown)) in ls.iter().enumerate() {
            assert_eq!(k, &ks[i], "第 {i} 项的键错位");
            // 标签里必须看得出是哪个源：身份已知时是源名，未知时是「未标注源」。
            // 不能写成 `split_once('@').expect(..)`——未知源的键里没有 `@`，
            // 那样会 panic 而不是报出哪一项错了。
            let src = k.split_once('@').map_or("未标注源", |(s, _)| s);
            assert!(
                shown.contains(src),
                "第 {i} 项的标签「{shown}」里没有源名「{src}」"
            );
        }
        // 日期倒序；同日期按源名升序——倒序的只有日期。
        // 升序是字节序不是拼音序：`浙`（U+6D59）在 `赛`（U+8D5B）前面。写法固定，
        // 读者每次打开看到的顺序都一样；要换成拼音序得另写一个比较器，不能靠这里猜。
        assert_eq!(ls[0].1, "浙江 · 2026-11-21");
        assert_eq!(ls[1].1, "浙江 · 2026-11-14");
        assert_eq!(ls[2].1, "赛事 · 2026-11-14");
        assert_eq!(ls[3].1, "未标注源 · 2026-11-07");
    }

    /// 跨源时选样器标签去掉「较早 / 较晚」：两个平台没有先后。
    #[test]
    fn cross_source_labels_drop_the_time_word() {
        assert_eq!(label_a(false), "批次 A（较早，作被减数）");
        assert_eq!(label_b(false), "批次 B（较晚，作减数）");
        assert_eq!(label_a(true), "批次 A（作被减数）");
        assert_eq!(label_b(true), "批次 B（作减数）");
    }

    /// 当前选择是否跨源：两端都找得到且不同源才算，缺批与同批都不算。
    #[test]
    fn picks_are_cross_only_when_both_resolve_to_different_sources() {
        let pts = [
            src_point("浙江", "2026-11-14", 1, 0, 0),
            src_point("赛事", "2026-11-14", 1, 0, 0),
        ];
        let (zj, hz) = (key_of(&pts[0]), key_of(&pts[1]));
        assert!(picks_are_cross(&pts, &zj, &hz));
        assert!(!picks_are_cross(&pts, &zj, &zj), "同批不是跨源");
        assert!(!picks_are_cross(&pts, &zj, "2026-01-01"), "缺一端不是跨源");
    }

    /// 缺省是最近两批，且 A 较早、B 较晚——方向读作「后来的减之前的」。
    #[test]
    fn initial_defaults_to_the_last_two_batches_older_first() {
        let c = ["2026-11-21".to_string(), "2026-11-14".to_string()];
        assert_eq!(
            initial("", &c),
            (Some("2026-11-14".into()), Some("2026-11-21".into()))
        );
        // 只有一批时 B 有值、A 没有。
        let one = ["2026-11-21".to_string()];
        assert_eq!(initial("", &one), (None, Some("2026-11-21".into())));
        assert_eq!(initial("", &[]), (None, None));
    }

    /// 地址栏两端都给且都对得上才采纳；一端对不上就整对退回缺省，
    /// 免得下拉框里出现一个选中不了的值。
    #[test]
    fn initial_honours_the_address_only_when_both_sides_resolve() {
        let c = [
            "2026-11-28".to_string(),
            "2026-11-21".to_string(),
            "2026-11-14".to_string(),
        ];
        assert_eq!(
            initial("a=2026-11-14&b=2026-11-28", &c),
            (Some("2026-11-14".into()), Some("2026-11-28".into()))
        );
        assert_eq!(
            initial("a=1999-01-01&b=2026-11-28", &c),
            (Some("2026-11-21".into()), Some("2026-11-28".into())),
            "A 端过期就整对退回缺省"
        );
        assert_eq!(
            initial("a=2026-11-14", &c),
            (Some("2026-11-21".into()), Some("2026-11-28".into())),
            "只写一端也退回缺省"
        );
    }

    /// 分享链接带上两批，且解析回来还是同一个视图。
    #[test]
    fn href_carries_both_batches() {
        let h = href_for("2026-11-14", "2026-11-21");
        assert_eq!(h, "#/compare?a=2026-11-14&b=2026-11-21");
        assert_eq!(crate::shell::parse_route(&h), Route::Compare);
        assert_eq!(
            query_value(h.split_once('?').expect("链接里有查询串").1, "b"),
            Some("2026-11-21".into())
        );
    }

    /// 全部七项在两批之间算出来的结论，与「极性 × 方向」的定义逐项吻合：
    /// 这是把整张表当成一个例子再走一遍，防的是往 `METRICS` 里塞错 `read`。
    #[test]
    fn table_directions_follow_the_data() {
        let a = HistoryPoint {
            date: "2026-11-14".into(),
            platform: None,
            audited: 100,
            with_preview: 50,
            lag_over90: 10,
            mismatch: 4,
            all_empty: 3,
            stopped: 2,
            empty_over30: 1,
        };
        let b = HistoryPoint {
            date: "2026-11-21".into(),
            platform: None,
            audited: 120,
            with_preview: 40,
            lag_over90: 12,
            mismatch: 4,
            all_empty: 2,
            stopped: 5,
            empty_over30: 0,
        };
        let got: Vec<(&str, Verdict)> = METRICS
            .iter()
            .map(|m| {
                let d = delta((m.read)(&a), (m.read)(&b));
                (m.key, verdict(Dir::of(d), m.polarity))
            })
            .collect();
        assert_eq!(
            got,
            [
                ("audited", Verdict::Better),
                ("with-preview", Verdict::Worse),
                ("lag-over90", Verdict::Worse),
                ("mismatch", Verdict::Same),
                ("all-empty", Verdict::Better),
                ("stopped", Verdict::Worse),
                ("empty-over30", Verdict::Better),
            ]
        );
    }
}
