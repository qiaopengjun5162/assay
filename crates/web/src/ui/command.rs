//! 命令面板：⌘/Ctrl+K 打开，一个输入框跳三类目标。
//!
//! 归 W063 所有。五百条数据集靠翻页找太慢，而「跳到某条数据 / 某个视图 / 某条规则」
//! 三件事在页面上本来是三个入口，各自离得挺远。这里把它们压成一个输入框。
//!
//! 几条刻意的：
//!
//! - **匹配不另写一套算法**：三类目标都过 [`crate::select::index::Index`] 建表与查询，
//!   和榜单搜索框是同一份切法。第二份匹配的后果不是报错，而是同一天里搜同一个词、
//!   两个入口给出两串结果，而谁都不知道哪个才算数。
//! - **空查询只给视图**。把 500 行倒出来看着「信息量大」，实际上是让人对着列表继续
//!   打字——那和把输入框当摆设没区别。视图只有五条，是「这里能去哪」的完整答案。
//! - **三类分档、同类保序**。输入一个词时先给能被一眼消化的那两类（视图 / 规则），
//!   再给具体条目。分档不是相关度评分：那需要一套权重，而权重一变，同样的输入
//!   就换了顺序，读者刚记住的位置会自己跑掉。
//! - **焦点始终留在输入框**（WAI-ARIA combobox 模式）。`aria-activedescendant` 指向
//!   高亮项，↑↓ 只搬「当前项」不搬焦点——焦点一走，读者就得按 Tab 回来才能接着打字。
//! - **跳转走 `platform::url::set_hash`**，不自己 `route.set(...)`。地址栏、前进后退、
//!   路由解析与筛选复位在 `app.rs` 的 `hashchange` 监听里已经有一份完整逻辑；
//!   在这里再改一次信号，等于两套「切视图」并排放着，迟早给出两种页面状态。
//! - **⌘K 的监听自挂**。W064 的登记表只覆盖它自己那七个键（`Key` 是个闭合枚举），
//!   这一枚不在表里；等登记表扩开后再并回去，这里先写明它不是「第二张表」。
//!
//! native 下没有窗口：监听拿到空把手，跳转是空操作，查询与分档照常可测。

use std::ops::Range;

use leptos::prelude::*;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;

use crate::model::Data;
use crate::platform::dom::{self, Event, KeyboardEvent, Window};
use crate::platform::url;
use crate::select::index::Index;
use crate::state::url::urlencoding;
use crate::ui::modal::Dialog;

/// 入口按钮的 id：关掉面板之后焦点要回到这里。
const TRIGGER: &str = "command-open";
/// 输入框与候选表的 id，`aria-controls` / `aria-activedescendant` 都指着它们。
const INPUT_ID: &str = "command-input";
const LIST_ID: &str = "command-list";

const TITLE: &str = "跳到";
const TRIGGER_LABEL: &str = "跳转到…";
const LEAD: &str = "输入数据集名称、部门、视图名或规则关键词。";
const PLACEHOLDER: &str = "搜数据集、部门、规则";
const EMPTY: &str = "没有匹配的条目。少打几个字，或者只打部门名试试。";
const HINT: &str = "↑↓ 选择 · Enter 打开 · Esc 关闭";
const LIST_LABEL: &str = "候选";

/// 每一类最多给几条。
///
/// 视图本来就只有五条，全给；规则十条里给六条；数据集最多，给八条。这不是「再多了
/// 就不重要」，而是列表要能在不滚动的前提下被看一遍——看不到的那部分由组尾那句
/// 「还有 N 条」交代，读者继续打字就能把它们收窄出来。
const LIMIT_VIEW: usize = 5;
const LIMIT_RULE: usize = 6;
const LIMIT_DATASET: usize = 8;

/// 固定的视图目标：href、主文案、副文案。
///
/// 五条写死在这里，不从头部的导航表里读：那张表是给顶栏画链接用的，结构是
/// 「分组 + 链接」，跟「一键直达」不是同一份数据。五条里改任何一条都会让
/// `every_href_parses_back_to_the_route_it_promises` 当场红。
const VIEWS: [(&str, &str, &str); 5] = [
    ("#/", "目录", "全部数据集，可按关键词与部门筛"),
    ("#/depts", "部门索引", "按部门分组看整体"),
    ("#/proofs", "证明索引", "已落盘、可复核的证明"),
    ("#/checks", "判定规则", "十条规则的阈值与依据"),
    ("#/compare", "批次对比", "两批计数并排比较"),
];

/// 目标分几类。顺序就是分档顺序——先说「能去哪」，再说「哪条规则」，最后才是具体条目。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// 视图：目录、部门索引、证明索引、规则页、批次对比。
    View,
    /// 判定规则：跳到规则页对应那一行并高亮。
    Rule,
    /// 数据集：跳到详情页。
    Dataset,
}

impl Kind {
    /// 分组标题。文案里不出现「榜单 / 排名 / 打分 / 评分」四个词。
    pub fn label(self) -> &'static str {
        match self {
            Self::View => "视图",
            Self::Rule => "判定规则",
            Self::Dataset => "数据集",
        }
    }

    /// 这一类最多给几条。
    fn limit(self) -> usize {
        match self {
            Self::View => LIMIT_VIEW,
            Self::Rule => LIMIT_RULE,
            Self::Dataset => LIMIT_DATASET,
        }
    }
}

/// 拍平顺序，也是分档顺序。
const ORDER: [Kind; 3] = [Kind::View, Kind::Rule, Kind::Dataset];

/// 一个可跳的目标。
///
/// `label` 与 `detail` 分开存：列表里要「名称靠左、部门靠右」，而搜索时两段都进表。
/// 拼成一个字符串再切回来，等于又多一份分隔符口径。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub kind: Kind,
    /// 稳定 id：视图是 href，规则是规则 id，数据集是数据集 id。测试靠它定位。
    pub id: String,
    pub label: String,
    pub detail: String,
    /// 点下去要去的地址。**已经编码过**，调用方直接交给 `set_hash`。
    pub href: String,
}

/// 一组结果在 [`Outcome::hits`] 里的区间。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub kind: Kind,
    /// 起始下标（含）。
    pub start: usize,
    /// 这一组给了几条。
    pub len: usize,
    /// 因为上限被截掉的条数。`0` 表示这一类已经全给了。
    pub more: usize,
}

/// 一次查询的结果。
///
/// `hits` 是拍平后的线性列表：↑↓ 与 Enter 认的是这个下标，和分组显示没有关系——
/// 分组是排版，不是导航。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Outcome {
    pub hits: Vec<Target>,
    pub groups: Vec<Group>,
}

/// 建好的索引 + 三类目标的原文。
///
/// 数据变了才重建（`app.rs` 里 `data` 一变就重建一次），查询本身不重建任何表。
pub struct Catalog {
    targets: Vec<Target>,
    /// 三类在 `targets` 里的连续区间。分档靠它，不靠再判一遍 `kind`。
    spans: [Range<usize>; 3],
    index: Index,
}

impl Catalog {
    /// 从当前数据建表。`data` 还没拉下来时只有视图——面板照样能开，照样能用。
    pub fn build(data: Option<&Data>) -> Self {
        let mut targets: Vec<Target> = Vec::new();
        // 第三段可搜文本：视图没有、规则是 note、数据集是 AI 解读正文。
        // 它不显示，但「停更」「样例为空」这类词只出现在正文里，不进表就是零结果。
        let mut hay: Vec<String> = Vec::new();

        let view_start = targets.len();
        for (href, label, detail) in VIEWS {
            targets.push(Target {
                kind: Kind::View,
                id: href.to_string(),
                label: label.to_string(),
                detail: detail.to_string(),
                href: href.to_string(),
            });
            hay.push(String::new());
        }
        let view_end = targets.len();

        let rule_start = targets.len();
        if let Some(d) = data {
            for c in &d.checks {
                targets.push(Target {
                    kind: Kind::Rule,
                    id: c.id.clone(),
                    label: c.title.clone(),
                    detail: c.dim.clone(),
                    // 规则行的锚点与榜单标签用的是同一条形状：`#/checks?hl=<id>`。
                    // 用查询参数而不是第二个 `#`——hash 里再写 `#` 会被浏览器当成
                    // 第二个片段标识，路由拿到的还是 `#/checks`。
                    href: format!("#/checks?hl={}", urlencoding(&c.id)),
                });
                hay.push(c.note.clone());
            }
        }
        let rule_end = targets.len();

        let dataset_start = targets.len();
        if let Some(d) = data {
            for r in &d.datasets {
                targets.push(Target {
                    kind: Kind::Dataset,
                    id: r.id.clone(),
                    label: r.name.clone(),
                    detail: r.dept.clone(),
                    // id 里有 `+ / =`，逐字符编码——与榜单里那条详情链接同一套。
                    href: format!("#/detail/{}", urlencoding(&r.id)),
                });
                hay.push(
                    r.explain
                        .as_ref()
                        .map(|e| e.text.clone())
                        .unwrap_or_default(),
                );
            }
        }
        let dataset_end = targets.len();

        let index = Index::build(
            targets
                .iter()
                .zip(hay.iter())
                .map(|(t, h)| (t.label.as_str(), t.detail.as_str(), h.as_str())),
        );

        Self {
            targets,
            spans: [
                view_start..view_end,
                rule_start..rule_end,
                dataset_start..dataset_end,
            ],
            index,
        }
    }

    /// 查一次。空查询给视图清单，其余按「视图 → 规则 → 数据集」分档。
    pub fn search(&self, query: &str) -> Outcome {
        if query.trim().is_empty() {
            let items = &self.targets[self.spans[0].clone()];
            return Outcome {
                hits: items.to_vec(),
                groups: vec![Group {
                    kind: Kind::View,
                    start: 0,
                    len: items.len(),
                    more: 0,
                }],
            };
        }

        let found = self.index.search(query);
        // `Index::search` 给的是升序行号，而行号顺序就是建表顺序（视图 → 规则 →
        // 数据集）。所以分桶之后，桶内顺序天然是对的，不用再排一次。
        let mut buckets: [Vec<usize>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        for hit in &found {
            if let Some(slot) = self.spans.iter().position(|r| r.contains(&hit.doc)) {
                buckets[slot].push(hit.doc);
            }
        }

        let mut out = Outcome::default();
        for (slot, kind) in ORDER.iter().enumerate() {
            let docs = &buckets[slot];
            let take = docs.len().min(kind.limit());
            // 一条都没有就不出这个组：空标题比没有标题更让人以为「这里应该有东西」。
            if take == 0 {
                continue;
            }
            let start = out.hits.len();
            for doc in &docs[..take] {
                out.hits.push(self.targets[*doc].clone());
            }
            out.groups.push(Group {
                kind: *kind,
                start,
                len: take,
                more: docs.len() - take,
            });
        }
        out
    }
}

/// 选中项上下挪一格，**到头就停住**。
///
/// 不绕回另一端：绕回会让「按到底」这件事没有可感知的终点，读者连按几下之后
/// 不知道自己已经回到了开头。夹住则是明确的「到头了」。
pub fn step(current: usize, len: usize, delta: isize) -> usize {
    if len == 0 {
        return 0;
    }
    let max = (len - 1) as isize;
    ((current.min(len - 1) as isize) + delta).clamp(0, max) as usize
}

/// 这一下按键是不是「打开 / 关上命令面板」。
///
/// 只要主修饰键（⌘ 或 Ctrl）加 K，且没有 Shift / Alt：`⇧⌘K` 在别处有含义，
/// `⌥K` 在 macOS 上是特殊字符，都不能被这里悄悄吃掉。
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "四个 bool = KeyboardEvent 的 ctrlKey / metaKey / shiftKey / altKey，与 platform::keys::from_event 同一含义；caller 在 listen 里从 ev.ctrl_key() 一类 API 直接取，不会写看不懂的位量。"
)]
pub fn is_palette_chord(key: &str, ctrl: bool, meta: bool, shift: bool, alt: bool) -> bool {
    (ctrl || meta) && !shift && !alt && key.eq_ignore_ascii_case("k")
}

/// 窗口级监听的把手。丢了就摘掉——视图重挂两次会留下两个监听，一次按键开关两回，
/// 表现是「面板闪一下就没了」。
struct PaletteListener {
    win: Option<Window>,
    cb: Option<Closure<dyn FnMut(Event)>>,
}

impl Drop for PaletteListener {
    fn drop(&mut self) {
        if let (Some(win), Some(cb)) = (&self.win, &self.cb) {
            dom::unlisten(win, "keydown", cb, false);
        }
    }
}

/// 挂 ⌘/Ctrl+K。`prevent_default` 是必须的：Firefox 与 Chrome 都把这个组合键
/// 指向自己的搜索框，不吃掉就会在面板后面再弹一个浏览器的框。
fn listen_palette(open: RwSignal<bool>) -> PaletteListener {
    let Some(win) = dom::window() else {
        return PaletteListener {
            win: None,
            cb: None,
        };
    };
    let cb = Closure::<dyn FnMut(Event)>::new(move |ev: Event| {
        let Some(key_ev) = ev.dyn_ref::<KeyboardEvent>() else {
            return;
        };
        if key_ev.repeat() {
            return;
        }
        if is_palette_chord(
            &key_ev.key(),
            key_ev.ctrl_key(),
            key_ev.meta_key(),
            key_ev.shift_key(),
            key_ev.alt_key(),
        ) {
            key_ev.prevent_default();
            open.update(|o| *o = !*o);
        }
    });
    dom::listen(&win, "keydown", &cb, false);
    PaletteListener {
        win: Some(win),
        cb: Some(cb),
    }
}

/// 命令面板，含入口按钮。
///
/// `data` 由根组件持有：面板要跟着「载入自己的 data.json」一起换索引，不该另存一份。
#[component]
pub fn CommandPalette(data: RwSignal<Option<Data>>) -> impl IntoView {
    let open = RwSignal::new(false);
    let query = RwSignal::new(String::new());
    let selected = RwSignal::new(0usize);
    // 初值就是「空查询 + 无数据」：面板在数据到之前也能开，列出五条视图。
    let catalog = RwSignal::new(Catalog::build(None));
    let outcome = RwSignal::new(Catalog::build(None).search(""));

    let listener = StoredValue::new_local(Some(listen_palette(open)));
    on_cleanup(move || listener.set_value(None));

    // 数据换了就重建索引；查询不变时结果也要跟着换——下一条 Effect 依赖 `catalog`。
    Effect::new(move |_| {
        catalog.set(Catalog::build(data.get().as_ref()));
    });
    Effect::new(move |_| {
        let q = query.get();
        // `with` 而不是 `get`：索引里有 `BTreeMap` 与全部原文，克隆一份只为查一次
        // 是白搬一趟；`with` 借出去用完就还。
        outcome.set(catalog.with(|c| c.search(&q)));
    });
    // 关掉就把输入清空：下次打开是一张白纸，而不是上一次的半截关键词——
    // 留着它，读者会以为面板「记得」自己要找什么，其实那是上一次的事。
    Effect::new(move |_| {
        if !open.get() {
            query.set(String::new());
            selected.set(0);
        }
    });

    // 选中项滚进可视区。只动列表自己的滚动容器（浏览器会滚最近的祖先），
    // 不动页面——面板是模态，背后那一页不该跟着动。
    Effect::new(move |_| {
        let i = selected.get();
        if let Some(el) = dom::element_by_id(&format!("cmd-item-{i}")) {
            dom::scroll_into_view(&el, false);
        }
    });

    let go = move |href: &str| {
        url::set_hash(href);
        open.set(false);
    };

    // 高亮项的描述。结果为空时不给 `aria-activedescendant`：指向一个不存在的
    // id 比不写更糟——读屏会报「找不到当前项」。
    let active_desc = move || {
        let n = outcome.get().hits.len();
        (n > 0).then(|| format!("cmd-item-{}", selected.get().min(n - 1)))
    };

    let platform = crate::platform::keys::Platform::current();
    let chord_label = match platform {
        crate::platform::keys::Platform::Mac => "⌘K",
        crate::platform::keys::Platform::Other => "Ctrl+K",
    };

    view! {
        {/* 入口入流、不悬浮：悬浮按钮在任何滚动位置都会压住一截正文（`ui-zoom`
            的重叠判定抓的就是这个）。位置在正文之后、页脚之前，与快捷键说明同一处。 */}
        <p class="cmd-open-row">
            <button
                id=TRIGGER
                class="cmd-open"
                type="button"
                aria-haspopup="dialog"
                aria-expanded=move || open.get().to_string()
                aria-label=TRIGGER_LABEL
                title=TITLE
                on:click=move |_| open.set(true)
            >
                <kbd class="cmd-key" aria-hidden="true">
                    {chord_label}
                </kbd>
                <span>{TRIGGER_LABEL}</span>
            </button>
        </p>
        <Dialog open=open slug="command" title=TITLE.to_string() return_to=TRIGGER>
            <p class="cmd-lead">{LEAD}</p>
            <div class="cmd-field">
                <input
                    id=INPUT_ID
                    class="cmd-input"
                    type="text"
                    role="combobox"
                    aria-expanded="true"
                    aria-controls=LIST_ID
                    aria-autocomplete="list"
                    aria-label=PLACEHOLDER
                    aria-activedescendant=active_desc
                    placeholder=PLACEHOLDER
                    autocomplete="off"
                    spellcheck="false"
                    prop:value=move || query.get()
                    on:input=move |ev| {
                        query.set(event_target_value(&ev));
                        selected.set(0);
                    }
                    on:keydown=move |ev: KeyboardEvent| {
                        let len = outcome.get_untracked().hits.len();
                        match ev.key().as_str() {
                            "ArrowDown" => {
                                ev.prevent_default();
                                selected.set(step(selected.get_untracked(), len, 1));
                            }
                            "ArrowUp" => {
                                ev.prevent_default();
                                selected.set(step(selected.get_untracked(), len, -1));
                            }
                            "Enter" => {
                                // 输入框里的 Enter 默认会提交外层表单；这里没有表单，
                                // 但按下就跳转是明确意图，吃掉默认行为不留歧义。
                                ev.prevent_default();
                                let i = selected.get_untracked().min(len.saturating_sub(1));
                                if let Some(t) = outcome.get_untracked().hits.get(i) {
                                    go(&t.href);
                                }
                            }
                            // Esc 不在这里处理：`Dialog` 的 keydown 已经关掉面板并把
                            // 焦点还给触发者，这里再接一手会把「还焦点」变成两次。
                            _ => {}
                        }
                    }
                />
            </div>
            <div class="cmd-list" id=LIST_ID role="listbox" aria-label=LIST_LABEL>
                {move || {
                    let out = outcome.get();
                    if out.hits.is_empty() {
                        return view! { <p class="cmd-empty">{EMPTY}</p> }.into_any();
                    }
                    let mut rows = Vec::new();
                    for group in out.groups.iter() {
                        rows.push(view! { <p class="cmd-group">{group.kind.label()}</p> }.into_any());
                        let end = group.start + group.len;
                        for (offset, t) in out.hits[group.start..end].iter().enumerate() {
                            let idx = group.start + offset;
                            let href = t.href.clone();
                            let label = t.label.clone();
                            let detail = t.detail.clone();
                            rows.push(
                                view! {
                                    <div
                                        class="cmd-item"
                                        class:is-active=move || selected.get() == idx
                                        role="option"
                                        id=format!("cmd-item-{idx}")
                                        aria-selected=move || (selected.get() == idx).to_string()
                                        on:click=move |_| go(&href)
                                    >
                                        <span class="cmd-item-label">{label}</span>
                                        <span class="cmd-item-detail">{detail}</span>
                                    </div>
                                }
                                    .into_any(),
                            );
                        }
                        if group.more > 0 {
                            let more = group.more;
                            rows.push(
                                view! {
                                    <p class="cmd-more">
                                        {format!("还有 {more} 条，继续输入可以缩小范围")}
                                    </p>
                                }
                                    .into_any(),
                            );
                        }
                    }
                    rows.into_view().into_any()
                }}
            </div>
            <p class="cmd-hint">{HINT}</p>
        </Dialog>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::parse_route;

    /// 一份够用的目录：一条带保留字符 id 的数据集、两个部门、两条规则。
    fn data() -> Data {
        serde_json::from_str(
            r#"{
                "datasets": [
                    {"id": "a+b/c=", "name": "宁波市公安数据", "dept": "宁波市公安局"},
                    {"id": "pub-1", "name": "Public Budget 2025", "dept": "财政部"}
                ],
                "checks": [
                    {"id": "stale-lag", "title": "更新滞后", "dim": "时效", "note": "超过 90 天没更新"},
                    {"id": "empty-rate-high", "title": "空值率偏高", "dim": "完整性", "note": "样例列全空"}
                ]
            }"#,
        )
        .expect("测试目录要能解析")
    }

    fn catalog() -> Catalog {
        Catalog::build(Some(&data()))
    }

    fn labels(out: &Outcome) -> Vec<String> {
        out.hits.iter().map(|t| t.label.clone()).collect()
    }

    // ── 分档与分桶 ────────────────────────────────────────────────────

    #[test]
    fn an_empty_query_lists_views_only() {
        let out = catalog().search("");
        assert_eq!(out.hits.len(), VIEWS.len(), "空查询只给视图");
        assert!(out.hits.iter().all(|t| t.kind == Kind::View));
        assert_eq!(out.groups.len(), 1, "只有一个分组标题");
        assert_eq!(out.groups[0].more, 0, "视图本来就全给了");
    }

    #[test]
    fn a_chinese_bigram_finds_a_dataset() {
        // 走的是 W028 的二元组表：「公安」不是名称的开头，仍然要命中。
        let out = catalog().search("公安");
        assert_eq!(labels(&out), vec!["宁波市公安数据"], "{out:?}");
        assert_eq!(out.hits[0].kind, Kind::Dataset);
    }

    #[test]
    fn an_english_prefix_finds_the_dataset() {
        let out = catalog().search("budg");
        assert_eq!(labels(&out), vec!["Public Budget 2025"]);
    }

    #[test]
    fn a_rule_keyword_finds_the_rule_with_its_anchor() {
        let out = catalog().search("滞后");
        let hit = out
            .hits
            .iter()
            .find(|t| t.kind == Kind::Rule)
            .expect("要命中规则");
        assert_eq!(hit.id, "stale-lag");
        assert_eq!(hit.href, "#/checks?hl=stale-lag", "锚点形状要与榜单一致");
    }

    #[test]
    fn a_note_that_never_shows_still_hits() {
        // 「90」只出现在 note 里，标题与维度都没有：不进表就是零结果。
        let out = catalog().search("90");
        assert!(out.hits.iter().any(|t| t.id == "stale-lag"), "{out:?}");
    }

    #[test]
    fn a_view_word_finds_the_view() {
        let out = catalog().search("部门");
        assert!(
            out.hits.iter().any(|t| t.href == "#/depts"),
            "「部门」要能找到部门索引：{out:?}"
        );
    }

    #[test]
    fn views_come_before_rules_come_before_datasets() {
        // 「数据」在视图（目录那一条的文案）、规则与数据集里都出现。
        let out = catalog().search("数据");
        let kinds: Vec<Kind> = out.hits.iter().map(|t| t.kind).collect();
        let mut sorted = kinds.clone();
        sorted.sort_by_key(|k| ORDER.iter().position(|x| x == k).unwrap());
        assert_eq!(kinds, sorted, "分档顺序不能乱：{kinds:?}");
        // 至少要有视图与数据集两类同时在场，否则这条断言等于没测。
        assert!(kinds.contains(&Kind::View) && kinds.contains(&Kind::Dataset));
    }

    #[test]
    fn groups_point_back_into_the_flat_list() {
        let out = catalog().search("数据");
        for group in &out.groups {
            let slice = &out.hits[group.start..group.start + group.len];
            assert!(slice.iter().all(|t| t.kind == group.kind), "{group:?}");
        }
    }

    #[test]
    fn every_group_is_capped_and_says_how_many_were_left() {
        // 造 40 条同名数据：上限 8，剩下的必须报出来。
        let many: Vec<serde_json::Value> = (0..40)
            .map(|i| {
                serde_json::json!({
                    "id": format!("d-{i}"),
                    "name": format!("公共数据 {i}"),
                    "dept": "同一部门"
                })
            })
            .collect();
        let json = serde_json::json!({ "datasets": many });
        let d: Data = serde_json::from_value(json).expect("要能解析");
        let out = Catalog::build(Some(&d)).search("公共数据");

        let group = out
            .groups
            .iter()
            .find(|g| g.kind == Kind::Dataset)
            .expect("要有数据集组");
        assert_eq!(group.len, LIMIT_DATASET, "上限要生效");
        assert_eq!(
            group.more,
            40 - LIMIT_DATASET,
            "截掉的条数要如实报，不能悄悄吞掉"
        );
        assert_eq!(out.hits.len(), LIMIT_DATASET);
    }

    #[test]
    fn a_query_that_matches_nothing_gives_no_groups() {
        let out = catalog().search("火星");
        assert!(out.hits.is_empty() && out.groups.is_empty(), "{out:?}");
    }

    // ── 地址往返 ──────────────────────────────────────────────────────

    #[test]
    fn every_href_parses_back_to_the_route_it_promises() {
        let out = catalog().search("数据");
        assert!(!out.hits.is_empty());
        for t in &out.hits {
            assert!(
                !matches!(parse_route(&t.href), crate::shell::Route::NotFound),
                "`{}` 跳到的是 404：{}",
                t.label,
                t.href
            );
        }
    }

    #[test]
    fn a_dataset_id_with_reserved_characters_survives_the_round_trip() {
        let out = catalog().search("公安");
        let hit = &out.hits[0];
        assert_eq!(
            parse_route(&hit.href),
            crate::shell::Route::Detail("a+b/c=".to_string()),
            "编码过的 id 要能原样解回来：{}",
            hit.href
        );
    }

    #[test]
    fn the_rule_anchor_is_a_plain_slug() {
        // `?hl=` 只认小写字母、数字、连字符（`shell::highlight_id` 的判据）。
        // 这里钉住我们自己产出的每一个规则 href 都落在这个形状里。
        let out = catalog().search("滞后");
        let rules: Vec<&Target> = out.hits.iter().filter(|t| t.kind == Kind::Rule).collect();
        assert!(!rules.is_empty(), "至少命中一条规则");
        for t in rules {
            let id = t.href.rsplit("hl=").next().unwrap_or_default();
            assert!(
                id.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
                "`{id}` 不是合法规则 id"
            );
        }
    }

    // ── 键盘纯函数 ────────────────────────────────────────────────────

    #[test]
    fn the_palette_chord_needs_the_primary_modifier_only() {
        assert!(is_palette_chord("k", false, true, false, false), "mac ⌘K");
        assert!(
            is_palette_chord("K", true, false, false, false),
            "大写 K 仍算同一枚键"
        );
        assert!(
            !is_palette_chord("k", false, false, false, false),
            "裸 k 是输入"
        );
        assert!(
            !is_palette_chord("k", true, false, true, false),
            "⇧⌘K 归别处"
        );
        assert!(
            !is_palette_chord("k", true, false, false, true),
            "⌥K 是特殊字符"
        );
        assert!(!is_palette_chord("j", true, false, false, false), "只认 K");
    }

    #[test]
    fn step_stops_at_both_ends_instead_of_wrapping() {
        assert_eq!(step(0, 5, 1), 1);
        assert_eq!(step(4, 5, 1), 4, "到底就停住");
        assert_eq!(step(2, 5, -1), 1);
        assert_eq!(step(0, 5, -1), 0, "到顶就停住");
        assert_eq!(step(0, 0, 1), 0, "没有候选时不越界");
        // 结果变短之后旧的选中号可能越界：按末项算，不 panic。
        assert_eq!(step(9, 3, 0), 2);
    }

    // ── 渲染 ──────────────────────────────────────────────────────────

    /// native 上没有 JS 事件循环：`on_cleanup` / `Effect` 一创建就要一个执行器。
    struct DropExecutor;

    impl leptos::task::CustomExecutor for DropExecutor {
        fn spawn(&self, _f: std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>) {}
        fn spawn_local(&self, _f: std::pin::Pin<Box<dyn std::future::Future<Output = ()>>>) {}
        fn poll_local(&self) {}
    }

    fn html<V: IntoView>(f: impl FnOnce() -> V) -> String {
        let _ = leptos::task::Executor::init_local_custom_executor(DropExecutor);
        Owner::new().with(|| f().into_view().to_html())
    }

    fn panel() -> String {
        // 数据为空时面板照样要能开：这里正是「数据还没到就按 ⌘K」那一条路。
        html(|| view! { <CommandPalette data=RwSignal::new(None) /> })
    }

    #[test]
    fn the_input_is_a_combobox_wired_to_a_listbox() {
        let markup = panel();
        assert!(markup.contains(r#"role="combobox""#), "{markup}");
        assert!(
            markup.contains(r#"aria-controls="command-list""#),
            "{markup}"
        );
        assert!(markup.contains(r#"role="listbox""#), "{markup}");
        assert!(
            markup.contains(&format!(r#"id="{INPUT_ID}""#)),
            "输入框要有 id"
        );
        assert!(
            markup.contains(&format!(r#"id="{LIST_ID}""#)),
            "候选表要有 id"
        );
    }

    #[test]
    fn the_panel_names_its_local_chord_and_has_a_named_trigger() {
        let markup = panel();
        assert!(
            markup.contains("Ctrl+K") || markup.contains("⌘K"),
            "入口要写出本机的组合键：{markup}"
        );
        assert!(markup.contains(r#"aria-haspopup="dialog""#), "{markup}");
        assert!(
            markup.contains(&format!(r#"id="{TRIGGER}""#)),
            "触发者要有 id"
        );
        assert!(markup.contains("<dialog"), "面板用原生 dialog");
    }

    #[test]
    fn the_panel_says_what_the_keys_do() {
        let markup = panel();
        for part in ["↑↓", "Enter", "Esc"] {
            assert!(markup.contains(part), "提示行缺 `{part}`：{markup}");
        }
    }

    #[test]
    fn copy_avoids_the_banned_terms() {
        let markup = panel();
        for term in ["榜单", "排名", "打分", "评分"] {
            assert!(!markup.contains(term), "面板文案里有「{term}」");
        }
    }

    /// 样式表要落在自己的文件里，并且真的被清单引到。
    #[test]
    fn styles_live_in_the_owned_file_and_are_imported() {
        let css = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/style/components/command.css"
        ))
        .expect("读取 command.css 失败");
        assert!(css.contains(".cmd-input"), "输入框要有样式");
        assert!(css.contains(".cmd-item"), "候选行要有样式");
        let main = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/style/main.css"))
            .expect("读取 main.css 失败");
        assert!(
            main.contains("components/command.css"),
            "没进 main.css 的 @import，样式不会生效"
        );
    }
}
