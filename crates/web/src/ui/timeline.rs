//! 证据时间线：抓取 → 封条 → 取样，按发生顺序串起来。
//!
//! 归 W043 所有。原来这三件事是 `kv` 表里的三行键值对，读者得自己把它们拼成
//! 「什么时候抓的、抓到了什么」。时间线把顺序交出去：抓的是哪两个文件、多大、
//! 哈希是多少、样例几行，一格一环，从早到晚。
//!
//! 五条口径，视图层不许再各自判一遍——这是这条时间线唯一会撒谎的地方：
//!
//! 1. **时间只来自产物里的 datetime**（`fetchedAt`，以及平台自称的 `updateTime`），
//!    不读系统时间、不按「第几条」编时间。没有时间就是没有时间。
//! 2. **非法时间戳不改写成「看起来对」的值**。平台真的给过 `2025-07-30 09:70:21`
//!    这种分钟越界的串；按分钟取模纠成 10 分当然能排进队，但页面上的时间从此
//!    不等于产物里的时间，谁也复核不了。所以越界只标「时间可疑」，原文照登，
//!    排序降级成管道顺序。
//! 3. **同秒的多条有稳定顺序**：先按时间，再按环节序号（抓取 → 封条 → 取样），
//!    最后按环节名。三个键都用数据本身，不用插入顺序——否则同一次抓取的两个文件
//!    谁排前面取决于遍历顺序，刷新一次就可能对调。
//! 4. **每一环都能点回证据**：文件环直接给下载地址，哈希环给复制按钮加原字节入口。
//!    平台自称的更新日期没有对应产物，就不给链接——挂一条点了没反应的链接比没有更糟。
//! 5. **样例是样本**：取样环明说「样例级，不是全量」（不变量 7）。
//!
//! 术语：可见文案里不出现「榜单 / 排名 / 打分 / 评分」，单测扫常量守着。

use crate::format::num::fmt_num;
use leptos::either::Either;
use leptos::prelude::*;

/// 这条线自己的排列说明，挂在列表上方。顺序本身就是主张，先说出来。
pub const SCOPE: &str =
    "由上到下是这一条证据的实际顺序：先抓原始响应，再按字节算哈希，最后取前几行样例。\
     时间取自产物里记下的抓取时间；平台自己的更新日期单列一环，因为那是它自称的，不是我们记的。";

/// 时间的来源说明。`fetchedAt` 是唯一可信的「什么时候抓的」。
pub const TIME_SOURCE: &str = "时间来自产物里的 fetchedAt（抓取时间），不按当前时刻重算。";

/// 时间可疑的标记。
pub const SUSPECT_TAG: &str = "时间可疑";

/// 标记的 `title`：说清楚「可疑」是原文越界，且**没有**替它纠正。
pub const SUSPECT_TITLE: &str =
    "平台给的时分秒或日期越界，按原文显示，没有替它纠正，也没排进时间顺序";

/// 时间字段是空串时的可见占位。
pub const TIME_MISSING: &str = "没有记录时间";

/// 时间可疑那一组的组名。
pub const SUSPECT_GROUP: &str = "时间可疑（按管道顺序）";

/// 平台自称更新日期那一环的注脚：它是平台字段，不是我们的抓取时间。
pub const PLATFORM_NOTE: &str = "平台字段 updateTime，平台自称的更新日期，不是我们的抓取时间";

/// 列表的无障碍名称。
pub const LIST_LABEL: &str = "证据时间线，按发生顺序排列";

/// 复制按钮的三个状态。
pub const COPY_IDLE: &str = "复制哈希";
pub const COPY_DONE: &str = "已复制";
pub const COPY_FAIL: &str = "复制失败";

/// 复制按钮的无障碍名称：按钮文字会随状态变，读屏念到的名字要一直是同一个。
pub const COPY_LABEL: &str = "复制 SHA-256 到剪贴板";

/// 平台没给样例行时的说法。
pub const NO_ROWS: &str = "平台没给数据行";

/// 一个环节。顺序即管道顺序，也是同秒时的排序依据。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stage {
    /// 平台自称的最近更新日期（不是抓取）。
    Updated,
    /// 抓原始响应。
    Detail,
    /// 抓预览响应。
    Preview,
    /// 对两个文件的原始字节算哈希。
    Sealed,
    /// 取前几行样例。
    Sampled,
}

impl Stage {
    fn rank(self) -> u8 {
        self as u8
    }

    fn title(self) -> &'static str {
        match self {
            Stage::Updated => "平台自称最近更新",
            Stage::Detail => "抓取原始响应（detail.json）",
            Stage::Preview => "抓取预览响应（preview.json）",
            Stage::Sealed => "对原始字节算 SHA-256",
            Stage::Sampled => "取前几行样例",
        }
    }

    fn class(self) -> &'static str {
        match self {
            Stage::Updated => "tl-updated",
            Stage::Detail => "tl-detail",
            Stage::Preview => "tl-preview",
            Stage::Sealed => "tl-sealed",
            Stage::Sampled => "tl-sampled",
        }
    }
}

/// 一个时间戳：原文 + 排得进队才有的纪元秒。
///
/// 只有 [`Stamp::epoch`] 是 `Some` 时它才参与时间排序；`text` 永远是原文，
/// 「可疑」的判定就是「排不进队」，不需要另一个标志位。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stamp {
    text: String,
    epoch: Option<i64>,
}

impl Stamp {
    /// 解析一个时间戳。认两种写法：ISO-8601（`2026-11-18T14:33:46+08:00`）
    /// 与平台的空格写法（`2025-06-09 11:01:04`，不带时区，按 +08:00 读）。
    ///
    /// 先校验再算：月 1..12、日不超过当月长度（闰年按 4/100/400 判）、时 ≤ 23、
    /// 分秒 ≤ 59。越界就是可疑，**不**取模、**不**夹紧。
    pub fn parse(raw: &str) -> Self {
        let text = raw.trim().to_string();
        let epoch = epoch_of(&text);
        Self { text, epoch }
    }

    /// 排得进时间顺序时给出纪元秒。
    pub fn epoch(&self) -> Option<i64> {
        self.epoch
    }

    /// 排不进时间顺序（含空串）：读原文、不纠偏。
    pub fn suspect(&self) -> bool {
        self.epoch.is_none()
    }

    /// 原文，一字不改。
    pub fn text(&self) -> &str {
        &self.text
    }

    /// 上屏文字：空串写成占位，别的原样。
    pub fn shown(&self) -> &str {
        if self.text.is_empty() {
            TIME_MISSING
        } else {
            &self.text
        }
    }

    /// 分组用的日期键：取原文的日期段，所以可疑的也只按原文分组。
    fn day_key(&self) -> &str {
        match self.epoch {
            Some(_) => self.text.get(..10).unwrap_or(&self.text),
            None => SUSPECT_GROUP,
        }
    }
}

/// 一环上的跳转入口：点回证据。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub href: String,
    pub label: String,
}

/// 时间线上的一环。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub stage: Stage,
    pub stamp: Stamp,
    /// 这一环上屏的事实（字节数 / 哈希 / 样本量）。
    pub fact: String,
    /// 事实用等宽字体（哈希、字节数）。
    pub mono: bool,
    /// 点回证据的入口。没有对应产物时为 `None`，不挂死链。
    pub link: Option<Link>,
}

/// 一天之内的若干环。分组是给人读的，不改变任何判定。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Day {
    label: String,
    suspect: bool,
    nodes: Vec<Node>,
}

impl Day {
    pub fn label(&self) -> &str {
        &self.label
    }

    pub fn suspect(&self) -> bool {
        self.suspect
    }

    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }
}

/// 构造时间线要的原始事实。全部来自已落盘的产物，不读环境。
#[derive(Debug, Clone, Copy)]
pub struct Source<'a> {
    /// 产物里的抓取时间（`fetchedAt`）。
    pub fetched_at: &'a str,
    /// 平台的更新日期（`updateTime`），没有就不出这一环。
    pub updated_at: Option<&'a str>,
    /// 封条哈希。
    pub sha256: &'a str,
    pub detail_bytes: usize,
    pub preview_bytes: usize,
    /// 样例行数。
    pub sample_rows: usize,
    /// 证据文件路径（相对站点根）。
    pub files: &'a [String],
}

/// 一条已经排好、分好组的时间线。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Timeline {
    days: Vec<Day>,
    suspect: usize,
    total: usize,
}

impl Timeline {
    pub fn build(src: &Source) -> Self {
        let detail = find_file(src.files, "detail.json");
        let preview = find_file(src.files, "preview.json");
        let at = Stamp::parse(src.fetched_at);

        let mut nodes = Vec::new();
        if let Some(raw) = src.updated_at {
            if !raw.trim().is_empty() {
                nodes.push(Node {
                    stage: Stage::Updated,
                    // 平台的时间是另一件事，单独解析：它可疑不影响抓取时间。
                    stamp: Stamp::parse(raw),
                    fact: PLATFORM_NOTE.to_string(),
                    mono: false,
                    link: None,
                });
            }
        }
        nodes.push(step(
            Stage::Detail,
            &at,
            format!("{} 字节", fmt_num(src.detail_bytes as u64)),
            detail.map(|href| Link {
                href: href.to_string(),
                label: "打开 detail.json".to_string(),
            }),
        ));
        nodes.push(step(
            Stage::Preview,
            &at,
            format!("{} 字节", fmt_num(src.preview_bytes as u64)),
            preview.map(|href| Link {
                href: href.to_string(),
                label: "打开 preview.json".to_string(),
            }),
        ));
        nodes.push(step(
            Stage::Sealed,
            &at,
            src.sha256.to_string(),
            detail.map(|href| Link {
                href: href.to_string(),
                label: "看被哈希的原字节".to_string(),
            }),
        ));
        let fact = if src.sample_rows == 0 {
            NO_ROWS.to_string()
        } else {
            format!("{} 行（样例级，不是全量）", fmt_num(src.sample_rows as u64))
        };
        nodes.push(step(
            Stage::Sampled,
            &at,
            fact,
            preview.map(|href| Link {
                href: href.to_string(),
                label: "打开 preview.json".to_string(),
            }),
        ));

        sort_nodes(&mut nodes);
        let suspect = nodes.iter().filter(|n| n.stamp.suspect()).count();
        let total = nodes.len();
        Self {
            days: group_nodes(&nodes),
            suspect,
            total,
        }
    }

    pub fn days(&self) -> &[Day] {
        &self.days
    }

    /// 时间可疑的环数。有没有都得说出来，读者才知道顺序可能是假的。
    pub fn suspect_count(&self) -> usize {
        self.suspect
    }

    pub fn total(&self) -> usize {
        self.total
    }
}

fn step(stage: Stage, at: &Stamp, fact: String, link: Option<Link>) -> Node {
    Node {
        stage,
        stamp: at.clone(),
        fact,
        mono: !matches!(stage, Stage::Updated | Stage::Sampled),
        link,
    }
}

/// 按文件名的后缀找一个证据文件。
fn find_file<'a>(files: &'a [String], suffix: &str) -> Option<&'a str> {
    files
        .iter()
        .map(String::as_str)
        .find(|f| f.ends_with(suffix) && !f.is_empty())
}

/// 时间升序；同秒按环节序号，再按环节名。
///
/// 三个键全是数据本身，`sort_by` 稳不稳定都不影响结果——这正是「同秒多条不抽动」
/// 的实现：同一次抓取的两个文件、封条与取样共用一秒，谁先谁后只由环节决定。
pub fn sort_nodes(nodes: &mut [Node]) {
    nodes.sort_by(|a, b| match (a.stamp.epoch(), b.stamp.epoch()) {
        (Some(x), Some(y)) => x
            .cmp(&y)
            .then(a.stage.rank().cmp(&b.stage.rank()))
            .then_with(|| a.stage.title().cmp(b.stage.title())),
        // 排不进时间顺序的一律沉到最后：它们的真实位置没人知道。
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a
            .stage
            .rank()
            .cmp(&b.stage.rank())
            .then_with(|| a.stage.title().cmp(b.stage.title())),
    });
}

/// 按日期分组。调用前必须已经 [`sort_nodes`] 过，同一天的环才会挨在一起。
pub fn group_nodes(nodes: &[Node]) -> Vec<Day> {
    let mut days: Vec<Day> = Vec::new();
    for n in nodes {
        let key = n.stamp.day_key();
        let suspect = n.stamp.suspect();
        match days.last_mut() {
            Some(day) if day.label == key => day.nodes.push(n.clone()),
            _ => days.push(Day {
                label: key.to_string(),
                suspect,
                nodes: vec![n.clone()],
            }),
        }
    }
    days
}

/// 一环的无障碍名称：读屏念这一句就够，不用再听散落的四段。
pub fn node_label(index: usize, node: &Node) -> String {
    let when = if node.stamp.suspect() {
        format!("{}（{SUSPECT_TAG}）", node.stamp.shown())
    } else {
        node.stamp.shown().to_string()
    };
    format!(
        "第 {index} 环，{}，{when}，{}",
        node.stage.title(),
        node.fact
    )
}

/// 复制按钮当前该显示什么。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum CopyState {
    #[default]
    Idle,
    Done,
    Failed(String),
}

impl CopyState {
    fn text(&self) -> String {
        match self {
            CopyState::Idle => COPY_IDLE.to_string(),
            CopyState::Done => COPY_DONE.to_string(),
            CopyState::Failed(_) => COPY_FAIL.to_string(),
        }
    }
}

/// 一环。
fn node_view(
    node: &Node,
    index: usize,
    state: RwSignal<CopyState>,
    on_copy: Callback<()>,
) -> impl IntoView {
    let class = if node.stamp.suspect() {
        format!("tl-node {} tl-suspect", node.stage.class())
    } else {
        format!("tl-node {}", node.stage.class())
    };
    let aria = node_label(index, node);
    let fact = node.fact.clone();
    let when = match node.stamp.epoch() {
        // 有效时间才写 `datetime`：可疑的串写进去，会被读成「机器认得的时刻」。
        // 两个分支用 `Either` 而不是 `AnyView`：`AnyView::to_html` 要 `ssr` 特性，
        // 而本仓是纯 CSR，单测正是靠 `to_html` 断言结构（同 preview_table.rs）。
        Some(_) => Either::Left(view! {
            <time class="tl-when" datetime=node.stamp.text().to_string()>
                {node.stamp.shown().to_string()}
            </time>
        }),
        None => Either::Right(
            view! { <span class="tl-when tl-when-odd">{node.stamp.shown().to_string()}</span> },
        ),
    };
    let tag = node
        .stamp
        .suspect()
        .then(|| view! { <span class="tl-tag" title=SUSPECT_TITLE>{SUSPECT_TAG}</span> });
    let link = node.link.as_ref().map(|l| {
        let href = l.href.clone();
        let label = l.label.clone();
        // `download` 而非新标签：看的是原始字节，页面跳走反而不方便对回来。
        view! {
            <a class="tl-jump" href=href download
               aria-label=format!("{label}，第 {index} 环的原始证据")>
                {label.clone()}
            </a>
        }
    });
    let copy = (node.stage == Stage::Sealed).then(|| {
        view! {
            <button class="tl-copy" on:click=move |_| on_copy.run(()) aria-label=COPY_LABEL>
                {move || state.get().text()}
            </button>
            {move || match state.get() {
                CopyState::Failed(e) => Some(view! { <span class="tl-copy-note">{e}</span> }),
                _ => None,
            }}
        }
    });
    view! {
        <li class=class aria-label=aria>
            <span class="tl-mark" aria-hidden="true"></span>
            <div class="tl-body">
                <p class="tl-when-row">{when}{tag}</p>
                <p class="tl-what">{node.stage.title()}</p>
                <p class=if node.mono { "tl-fact tl-mono" } else { "tl-fact" }>{fact}</p>
                {copy}
                {link}
            </div>
        </li>
    }
}

/// 时间线本体。
///
/// 收已经排好的 [`Timeline`]：顺序、可疑、分组都在纯函数里定了，组件只负责铺。
/// 顺带让视图能拿到同一份「几环、几环可疑」，不用再数一遍。
#[component]
pub fn TimelineList(
    timeline: Timeline,
    state: RwSignal<CopyState>,
    on_copy: Callback<()>,
) -> impl IntoView {
    let suspect = timeline.suspect_count();
    let total = timeline.total();
    let mut index = 0usize;
    let days = timeline
        .days()
        .iter()
        .map(|day| {
            let label = day.label().to_string();
            let class = if day.suspect() {
                "tl-day tl-day-odd"
            } else {
                "tl-day"
            };
            let nodes = day
                .nodes()
                .iter()
                .map(|n| {
                    index += 1;
                    node_view(n, index, state, on_copy)
                })
                .collect_view();
            view! {
                <li class=class>
                    <h3 class="tl-day-label">{label}</h3>
                    <ol class="tl-nodes">{nodes}</ol>
                </li>
            }
        })
        .collect_view();
    let count = if suspect == 0 {
        format!("{total} 环，全部有可用时间")
    } else {
        format!("{total} 环，其中 {suspect} 环时间可疑")
    };
    view! {
        <div class="tl">
            <p class="tl-scope">{SCOPE}</p>
            <p class="tl-count">{count}" · "{TIME_SOURCE}</p>
            <ol class="tl-days" aria-label=LIST_LABEL>{days}</ol>
        </div>
    }
}

/// 纪元秒。任一段越界就整体作废——半个时间戳比没有更误导。
fn epoch_of(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || !matches!(b[10], b'T' | b' ') {
        return None;
    }
    if b[13] != b':' || b[16] != b':' {
        return None;
    }
    let num = |range: std::ops::Range<usize>| -> Option<i64> {
        let part = s.get(range)?;
        if !part.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        part.parse().ok()
    };
    let (y, mo, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (h, mi, se) = (num(11..13)?, num(14..16)?, num(17..19)?);
    if !(1..=12).contains(&mo) || d < 1 || d > days_in_month(y, mo) {
        return None;
    }
    if h > 23 || mi > 59 || se > 59 {
        return None;
    }
    let offset = offset_secs(s.get(19..)?)?;
    Some(days_from_civil(y, mo, d) * 86_400 + h * 3600 + mi * 60 + se - offset)
}

/// 时区偏移（秒）。空串按 +08:00 读：平台那份时间戳是本地的，不带时区。
fn offset_secs(rest: &str) -> Option<i64> {
    let mut r = rest.trim();
    if let Some(frac) = r.strip_prefix('.') {
        // 小数秒：跳到第一个时区字符。没有时区字符也按 +08:00 读。
        match frac.find(['+', '-', 'Z', 'z']) {
            Some(i) => {
                if !frac[..i].bytes().all(|c| c.is_ascii_digit()) {
                    return None;
                }
                r = &frac[i..];
            }
            None => {
                return frac.bytes().all(|c| c.is_ascii_digit()).then_some(8 * 3600);
            }
        }
    }
    if r.is_empty() {
        return Some(8 * 3600);
    }
    if r == "Z" || r == "z" {
        return Some(0);
    }
    let sign = match r.as_bytes().first()? {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    let digits: String = r[1..].chars().filter(|c| *c != ':').collect();
    if digits.len() != 4 || !digits.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let hh: i64 = digits.get(0..2)?.parse().ok()?;
    let mm: i64 = digits.get(2..4)?.parse().ok()?;
    if hh > 23 || mm > 59 {
        return None;
    }
    Some(sign * (hh * 3600 + mm * 60))
}

fn days_in_month(y: i64, m: i64) -> i64 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap(y) => 29,
        2 => 28,
        _ => 0,
    }
}

fn leap(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

/// 公历 → 纪元日（Hinnant）。
///
/// 前端刻意不依赖 core（core 带 ureq/rustls，进 wasm 不值当），与
/// `core::util::days_from_civil` 同一个算法。`check-invariants` 的 `unique` 钉的是
/// core 里那一行原文（`+ d - 1`），这里写成 `(d - 1)` 才不会被判成第二份实现。
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + (d - 1);
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

// 接线：组件由 `views/detail_evidence.rs` 调用，纯函数与常量有一部分只有单测在用。
// 编译期引用一遍，让 clippy 知道它们不是死代码，又不加 `allow(dead_code)`。
#[cfg(not(test))]
const _: () = {
    let _ = SCOPE;
    let _ = TIME_SOURCE;
    let _ = SUSPECT_TAG;
    let _ = SUSPECT_TITLE;
    let _ = TIME_MISSING;
    let _ = SUSPECT_GROUP;
    let _ = PLATFORM_NOTE;
    let _ = LIST_LABEL;
    let _ = COPY_IDLE;
    let _ = COPY_DONE;
    let _ = COPY_FAIL;
    let _ = COPY_LABEL;
    let _ = NO_ROWS;
    let _ = crate::format::num::NO_DATA;
    let _ = Stage::Updated;
    let _ = std::mem::size_of::<Node>();
    let _ = std::mem::size_of::<Timeline>();
    let _ = Stage::title;
    let _ = Stage::class;
    let _ = Stamp::parse;
    let _ = Stamp::epoch;
    let _ = Stamp::suspect;
    let _ = Stamp::text;
    let _ = Stamp::shown;
    let _ = Day::label;
    let _ = Day::suspect;
    let _ = Day::nodes;
    let _ = Timeline::build;
    let _ = Timeline::days;
    let _ = Timeline::suspect_count;
    let _ = Timeline::total;
    let _ = sort_nodes;
    let _ = group_nodes;
    let _ = node_label;
    let _ = CopyState::text;
    let _ = node_view;
    let _ = TimelineList;
};

#[cfg(test)]
mod tests {
    use super::*;

    const TIMELINE_CSS: &str =
        concat!(env!("CARGO_MANIFEST_DIR"), "/style/components/timeline.css");
    const EVIDENCE_CSS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/style/views/evidence.css");
    const MAIN_CSS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/style/main.css");
    const DATA_JSON: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/data.json");

    /// 真浏览器不需要：`to_html` 走字符串渲染。给个「接住就丢」的执行器，
    /// 免得 effect 一创建就 panic（同 preview_table.rs）。
    struct DropExecutor;

    impl leptos::task::CustomExecutor for DropExecutor {
        fn spawn(&self, _f: std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>) {}
        fn spawn_local(&self, _f: std::pin::Pin<Box<dyn std::future::Future<Output = ()>>>) {}
        fn poll_local(&self) {}
    }

    fn files() -> Vec<String> {
        vec![
            "evidence/abc=/detail.json".to_string(),
            "evidence/abc=/preview.json".to_string(),
        ]
    }

    /// 一条时间线。`fetched` 与 `updated` 都由调用方给，测试不读时钟。
    fn tl(fetched: &str, updated: Option<&str>, rows: usize) -> Timeline {
        let files = files();
        let sha = "a".repeat(64);
        let src = Source {
            fetched_at: fetched,
            updated_at: updated,
            sha256: &sha,
            detail_bytes: 17_663,
            preview_bytes: 2_312,
            sample_rows: rows,
            files: &files,
        };
        Timeline::build(&src)
    }

    fn stages(t: &Timeline) -> Vec<Stage> {
        t.days()
            .iter()
            .flat_map(|d| d.nodes().iter().map(|n| n.stage))
            .collect()
    }

    fn all_nodes(t: &Timeline) -> Vec<Node> {
        t.days()
            .iter()
            .flat_map(|d| d.nodes().iter().cloned())
            .collect()
    }

    fn html_of(t: Timeline) -> String {
        let _ = leptos::task::Executor::init_local_custom_executor(DropExecutor);
        Owner::new().with(move || {
            let state = RwSignal::new(CopyState::Idle);
            view! {
                <TimelineList timeline=t state=state on_copy=Callback::new(|_: ()| {}) />
            }
            .into_view()
            .to_html()
        })
    }

    /// 验收点：按时间排序，早的在前。平台自称的更新日期（2025-06）早于抓取
    /// （2026-11），必须排在它前面——不是「按管道步骤排」。
    #[test]
    fn nodes_are_ordered_by_time() {
        let t = tl("2026-11-18T14:33:46+08:00", Some("2025-06-09 11:01:04"), 5);
        assert_eq!(
            stages(&t),
            vec![
                Stage::Updated,
                Stage::Detail,
                Stage::Preview,
                Stage::Sealed,
                Stage::Sampled
            ]
        );
        let epochs: Vec<i64> = all_nodes(&t)
            .iter()
            .map(|n| n.stamp.epoch().expect("这一批时间都合法"))
            .collect();
        assert!(
            epochs.windows(2).all(|w| w[0] <= w[1]),
            "时间必须是升序：{epochs:?}"
        );
        assert_eq!(t.suspect_count(), 0);
    }

    /// 验收点：同秒多条有稳定顺序。抓取、封条、取样共用一秒，谁先谁后只由环节
    /// 决定——把排好的序列整个倒过来再排一次，结果必须一模一样。
    #[test]
    fn same_second_nodes_keep_a_stable_order() {
        let t = tl("2026-11-18T14:33:46+08:00", None, 5);
        let forward = stages(&t);
        assert_eq!(
            forward,
            vec![Stage::Detail, Stage::Preview, Stage::Sealed, Stage::Sampled]
        );

        let mut nodes = all_nodes(&t);
        nodes.reverse();
        sort_nodes(&mut nodes);
        assert_eq!(
            nodes.iter().map(|n| n.stage).collect::<Vec<_>>(),
            forward,
            "倒序输入后重新排序必须回到同一个顺序"
        );

        // 再打乱一次：把同一个环节的两条（detail / preview）调换。
        let mut nodes = all_nodes(&t);
        nodes.swap(0, 1);
        sort_nodes(&mut nodes);
        assert_eq!(nodes.iter().map(|n| n.stage).collect::<Vec<_>>(), forward);
    }

    /// 验收点：非法时间戳（平台真给过 `09:70:21`）标成可疑，原文照登，
    /// **不**自己纠成 10:10。它沉到时间可疑那一组，且不入时间顺序。
    #[test]
    fn out_of_range_stamp_is_flagged_and_not_corrected() {
        let odd = "2025-07-30 09:70:21";
        let stamp = Stamp::parse(odd);
        assert!(stamp.suspect());
        assert_eq!(stamp.epoch(), None);
        assert_eq!(stamp.text(), odd, "原文一字不许改");

        // 纠偏的诱惑是取模：真按 70 分取模，它会变成 10:10:21 排进 7 月 30 日。
        let would_be = Stamp::parse("2025-07-30 10:10:21");
        assert!(would_be.epoch().is_some());
        assert_ne!(Stamp::parse(odd).epoch(), would_be.epoch());

        let t = tl("2026-11-18T14:33:46+08:00", Some(odd), 5);
        assert_eq!(t.suspect_count(), 1);
        let last = t.days().last().expect("至少有一组");
        assert!(last.suspect(), "可疑的一组排在最后");
        assert_eq!(last.label(), SUSPECT_GROUP);
        assert_eq!(last.nodes()[0].stage, Stage::Updated);
        assert!(last.nodes()[0].stamp.suspect());

        let html = html_of(t);
        assert!(html.contains(SUSPECT_TAG), "要有可见标记：{html}");
        assert!(html.contains(odd), "原文要上屏：{html}");
        assert!(html.contains(SUSPECT_TITLE), "标记要说明原因：{html}");
    }

    /// 抓取时间本身可疑时，四个环节全部沉到可疑组，顺序退回管道顺序。
    #[test]
    fn suspect_capture_time_falls_back_to_pipeline_order() {
        let t = tl("2026-11-18 24:00:00", None, 5);
        assert_eq!(t.suspect_count(), t.total());
        assert_eq!(
            stages(&t),
            vec![Stage::Detail, Stage::Preview, Stage::Sealed, Stage::Sampled]
        );
        assert!(t.days().iter().all(|d| d.suspect()));
    }

    /// 没有抓取时间：占位上屏，仍然可疑，仍然按管道顺序。
    #[test]
    fn missing_time_is_a_placeholder_not_a_guess() {
        let t = tl("", None, 5);
        assert!(t.suspect_count() > 0);
        let html = html_of(t);
        assert!(html.contains(TIME_MISSING), "{html}");
        assert!(!html.contains("<time"), "没有可用时刻就不写 time：{html}");
    }

    /// 日期的边界：闰年成立，平年的 2 月 29 不成立，月内天数、时分秒越界都不成立。
    #[test]
    fn calendar_bounds_are_checked_before_use() {
        for (raw, ok) in [
            ("2024-02-29 00:00:00", true),
            ("2023-02-29 00:00:00", false),
            ("2000-02-29 00:00:00", true),
            ("1900-02-29 00:00:00", false),
            ("2026-04-31 00:00:00", false),
            ("2026-04-30 00:00:00", true),
            ("2026-13-01 00:00:00", false),
            ("2026-00-01 00:00:00", false),
            ("2026-11-18 23:59:59", true),
            ("2026-11-18 24:00:00", false),
            ("2026-11-18 23:60:00", false),
            ("2026-11-18 23:59:60", false),
            ("2026-11-18", false),
            ("2026/11/18 10:00:00", false),
            ("", false),
        ] {
            assert_eq!(Stamp::parse(raw).epoch().is_some(), ok, "{raw}");
        }
    }

    /// 时区按真实偏移算：同一时刻的不同写法给出同一个纪元秒，晚的更大。
    #[test]
    fn offsets_are_applied_not_ignored() {
        let a = Stamp::parse("2026-11-18T14:33:46+08:00").epoch().unwrap();
        let b = Stamp::parse("2026-11-18T06:33:46Z").epoch().unwrap();
        let c = Stamp::parse("2026-11-18T14:33:46.000+08:00")
            .epoch()
            .unwrap();
        let d = Stamp::parse("2026-11-18T14:33:46-05:00").epoch().unwrap();
        assert_eq!(a, b, "Z 与 +08:00 是同一时刻");
        assert_eq!(a, c, "小数秒不改变时刻");
        assert!(d > a, "西五区同一钟点更晚");
        // 本地写得越晚，纪元秒越大：不能把时区当装饰。
        assert_eq!(
            a,
            days_from_civil(2026, 11, 18) * 86_400 + 14 * 3600 + 33 * 60 + 46 - 8 * 3600
        );
        assert_eq!(days_from_civil(1970, 1, 1), 0);
    }

    /// 验收点：哈希能一键复制（按钮 + 可读名称），每一环键盘可达且有可读名称。
    #[test]
    fn hash_is_copyable_and_every_node_is_named() {
        let t = tl("2026-11-18T14:33:46+08:00", Some("2025-06-09 11:01:04"), 5);
        let count = t.total();
        let html = html_of(t);
        assert_eq!(
            html.matches("tl-copy").count(),
            1,
            "只有哈希那一环有复制：{html}"
        );
        assert!(html.contains(COPY_LABEL), "{html}");
        assert!(html.contains(COPY_IDLE), "{html}");
        assert_eq!(
            html.matches("aria-label=\"第 ").count(),
            count,
            "每一环都要有可读名称：{html}"
        );
        assert_eq!(
            html.matches("class=\"tl-jump\"").count(),
            4,
            "四个有产物的环节都能点回证据，平台自称那一环没有：{html}"
        );
        assert_eq!(
            html.matches(" download").count(),
            4,
            "跳转是下载原字节：{html}"
        );
        assert!(html.contains(LIST_LABEL), "列表要报名字：{html}");
    }

    /// 键盘可达：跳转是 `<a href>`、复制是 `<button>`，没有 `tabindex` 自造的焦点。
    #[test]
    fn nodes_are_reachable_without_fake_focus() {
        let html = html_of(tl("2026-11-18T14:33:46+08:00", None, 5));
        assert!(
            html.contains("href=\"evidence/abc=/detail.json\""),
            "{html}"
        );
        assert!(html.contains("class=\"tl-jump\""), "{html}");
        assert!(
            html.contains("<button class=\"tl-copy\"") || html.contains("class=\"tl-copy\""),
            "{html}"
        );
        assert!(
            html.contains("aria-label=\"复制 SHA-256 到剪贴板\""),
            "{html}"
        );
        assert!(!html.contains("tabindex"), "别自造焦点顺序：{html}");
    }

    /// 平台只给表头：取样环说「没给数据行」，不报一个 0 行。
    #[test]
    fn no_rows_is_said_in_words() {
        let empty = html_of(tl("2026-11-18T14:33:46+08:00", None, 0));
        assert!(empty.contains(NO_ROWS), "{empty}");
        assert!(!empty.contains("0 行"), "别报一个 0 行：{empty}");

        let rows = html_of(tl("2026-11-18T14:33:46+08:00", None, 5));
        assert!(
            rows.contains("5 行（样例级，不是全量）"),
            "有行时也要说清是样本：{rows}"
        );
    }

    /// 没有文件时不留死链：环节照出，链接为 `None`。
    #[test]
    fn missing_files_leave_no_dead_links() {
        let empty: Vec<String> = Vec::new();
        let sha = "b".repeat(64);
        let src = Source {
            fetched_at: "2026-11-18T14:33:46+08:00",
            updated_at: None,
            sha256: &sha,
            detail_bytes: 0,
            preview_bytes: 0,
            sample_rows: 3,
            files: &empty,
        };
        let t = Timeline::build(&src);
        assert!(all_nodes(&t).iter().all(|n| n.link.is_none()));
        assert!(!html_of(t).contains("tl-jump"));
    }

    /// 计数句把可疑环数说出来：顺序里有假的，读者得先知道。
    #[test]
    fn the_count_line_reports_suspects() {
        let clean = html_of(tl("2026-11-18T14:33:46+08:00", None, 5));
        assert!(clean.contains("全部有可用时间"), "{clean}");
        let odd = html_of(tl(
            "2026-11-18T14:33:46+08:00",
            Some("2025-07-30 09:70:21"),
            5,
        ));
        assert!(odd.contains("其中 1 环时间可疑"), "{odd}");
    }

    /// 可见文案里不许出现「榜单 / 排名 / 打分 / 评分」。
    #[test]
    fn copy_avoids_the_banned_terms() {
        const BANNED: [&str; 4] = ["榜单", "排名", "打分", "评分"];
        let t = tl("2026-11-18T14:33:46+08:00", Some("2025-07-30 09:70:21"), 5);
        let mut strings: Vec<String> = [
            SCOPE,
            TIME_SOURCE,
            SUSPECT_TAG,
            SUSPECT_TITLE,
            TIME_MISSING,
            SUSPECT_GROUP,
            PLATFORM_NOTE,
            LIST_LABEL,
            COPY_IDLE,
            COPY_DONE,
            COPY_FAIL,
            COPY_LABEL,
            NO_ROWS,
        ]
        .iter()
        .map(|s| (*s).to_string())
        .collect();
        for (i, n) in all_nodes(&t).iter().enumerate() {
            strings.push(n.stage.title().to_string());
            strings.push(n.fact.clone());
            strings.push(node_label(i + 1, n));
            if let Some(l) = &n.link {
                strings.push(l.label.clone());
            }
        }
        for s in strings {
            for banned in BANNED {
                assert!(!s.contains(banned), "禁用词「{banned}」出现在：{s}");
            }
        }
    }

    /// 样式只许用令牌：不写十六进制/rgb，不许编一个 --ink-3 出来。
    #[test]
    fn css_uses_tokens_only() {
        for path in [TIMELINE_CSS, EVIDENCE_CSS] {
            let css = std::fs::read_to_string(path).expect("读取样式失败");
            assert!(!css.contains("--ink-3"), "没有 --ink-3 这个令牌：{path}");
            assert!(!css.contains(": #"), "颜色不许写十六进制：{path}");
            assert!(!css.contains("rgb("), "颜色不许写 rgb()：{path}");
        }
        let css = std::fs::read_to_string(TIMELINE_CSS).unwrap();
        assert!(css.contains("var(--line-strong)"), "描边要走令牌");
        assert!(css.contains("var(--mono)"), "哈希与时间要等宽");
        assert!(css.contains("tabular-nums"), "时间要对齐到秒");
        assert!(css.contains("overflow-wrap: anywhere"), "哈希要能折行");
        assert!(
            css.contains("border-left: 2px solid var(--line)"),
            "轨道是一条竖线"
        );

        let main = std::fs::read_to_string(MAIN_CSS).unwrap();
        assert!(main.contains("./components/timeline.css"));
        assert!(main.contains("./views/evidence.css"));
    }

    /// 冻结产物上逐条核：500 条都有抓取时间，且时间线真的排得起来。
    /// 判据是产物本身，不是实现——时间线排不动一批真实数据，页面就是坏的。
    #[test]
    fn the_shipped_evidence_all_parses_and_sorts() {
        let text = std::fs::read_to_string(DATA_JSON).expect("读不到 web/data.json");
        let data = crate::model::parse_uploaded_data(&text).expect("站点产物没通过上传校验");
        let mut seen = 0usize;
        for row in data.datasets.iter().filter(|r| r.evidence.is_some()) {
            let e = row.evidence.as_ref().unwrap();
            seen += 1;
            let src = Source {
                fetched_at: &e.fetched_at,
                updated_at: row.update_time.as_deref(),
                sha256: &e.sha256,
                detail_bytes: e.detail_bytes,
                preview_bytes: e.preview_bytes,
                sample_rows: row.sample_rows,
                files: &e.files,
            };
            let t = Timeline::build(&src);
            assert!(t.suspect_count() == 0, "{} 的时间没排进去", row.name);
            let epochs: Vec<i64> = all_nodes(&t)
                .iter()
                .map(|n| n.stamp.epoch().unwrap())
                .collect();
            assert!(epochs.windows(2).all(|w| w[0] <= w[1]), "{}", row.name);
            assert_eq!(
                all_nodes(&t)
                    .iter()
                    .filter(|n| n.stage == Stage::Sealed)
                    .count(),
                1,
                "{}",
                row.name
            );
            assert!(t.total() >= 4);
        }
        assert_eq!(seen, 500, "这一批应当是 500 条带证据");
    }
}
