//! 证明页 `#/proof/<id>`：把 `TopProofs.lean` 里属于这一条的那一段原样摆出来。
//!
//! 归 W045 所有。
//!
//! 上一版这块是**编**的：页面当时拿不到定理片段，于是印了一段「每条定理长这样」的
//! 示意代码，定理名与结论都是写死的。对一个整站论点就是「你能自己验」的项目来说，
//! 这是最坏的一种妥协——页面上最像证据的那块，恰好是唯一没有被核对过的文字。
//!
//! 真数据一直就在站上：`web/TopProofs.lean` 由 assay 生成、随站点一起发布。每条数据集
//! 在里面有一段 `def rows_<n> := [...]` 和一组 `theorem empty_<n>_<col> : ... := by decide`，
//! `<n>` 就是 `proof.index`。这页按序号把那段切出来原样显示，并带上**文件里的真实行号**；
//! 切不出来就直说切不出来，绝不退回一段示意代码。
//!
//! 分工：解析是纯函数（native 可测，用仓库里冻结的那份文件当素材），视图只负责排版。

use crate::model::Data;
use crate::shell::{hash_query_string, query_value, scroll_to_id_instant, urlencoding, Route};
use crate::ui::breadcrumb::Breadcrumb;
use crate::ui::copy::proof as text;
use crate::ui::copy::proof_links;
use crate::views::proof_links::BackToDataLink;
use leptos::prelude::*;

/// Lean 文件里的一行，`no` 是它在 `TopProofs.lean` 里的真实行号（1 起）。
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Line {
    pub no: usize,
    pub text: String,
}

/// 一条定理：名字、列号、内核要验的计数，以及它在文件里的行号与原文。
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Theorem {
    pub name: String,
    pub col: usize,
    pub count: u64,
    pub line: usize,
    pub text: String,
}

/// 一条数据集在 `TopProofs.lean` 里的那一段。
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Section {
    /// 文件里那行 `-- <n>：<名字> | 样例 RxC | 空值率 P%` 的正文（去掉 `-- `）。
    pub title: Option<String>,
    /// `def rows_<n> …` 到闭合的 `]`，逐行原文。
    pub rows: Vec<Line>,
    pub theorems: Vec<Theorem>,
}

/// 把某条数据集的段落从 Lean 文件里切出来。切不出来返回 `None`，不猜。
///
/// 三个必须精确的点：
/// - 序号按**整词**匹配：`rows_1` 不能命中 `rows_12`，否则详情页会拿到别人家的定理；
/// - `rows` 段以单独的 `]` 收尾（生成器就是这么写的），找不到闭合就整段放弃；
/// - 定理只认 `empty_<n>_<col>` 且 `countEmpty rows_<n> <col>` 与名字自洽的那几条。
pub(crate) fn section(lean: &str, index: usize) -> Option<Section> {
    let lines: Vec<&str> = lean.lines().collect();
    let head = format!("def rows_{index}");
    let start = lines.iter().position(|l| {
        l.strip_prefix(head.as_str())
            .is_some_and(|rest| rest.starts_with(' ') || rest.starts_with(':'))
    })?;
    let end = (start..lines.len()).find(|&i| lines[i].trim() == "]")?;

    let rows = (start..=end)
        .map(|i| Line {
            no: i + 1,
            text: lines[i].to_string(),
        })
        .collect::<Vec<_>>();

    // 段标题是紧挨在 `def` 上一行的注释。生成器漏了它就是没有，不编一个。
    let title = start
        .checked_sub(1)
        .and_then(|i| lines[i].strip_prefix("-- "))
        .map(str::to_string);

    let theorems = lines
        .iter()
        .enumerate()
        .filter_map(|(i, l)| theorem(l, index).map(|t| (i, t)))
        .map(|(i, mut t)| {
            t.line = i + 1;
            t
        })
        .collect::<Vec<_>>();

    Some(Section {
        title,
        rows,
        theorems,
    })
}

/// 解析一行定理。不是这条数据集的行、或格式对不上，一律返回 `None`（跳过，不 panic）。
///
/// 认的行长这样：`theorem empty_0_1 : countEmpty rows_0 1 = 5 := by decide`
fn theorem(line: &str, index: usize) -> Option<Theorem> {
    let name = line.strip_prefix("theorem ")?.split(' ').next()?;
    let want = format!("empty_{index}_");
    let col = name.strip_prefix(&want)?;
    // 名字后半必须是纯数字列号：`empty_0_1` 归第 0 条，`empty_0_10` 是第 0 条的第 10 列，
    // 而不是「第 1 条」——这里按名字拆，不按 `_` 之后的整段数字碰运气。
    if col.is_empty() || !col.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let col: usize = col.parse().ok()?;
    let tail = line.strip_prefix("theorem ")?;
    let (_, body) = tail.split_once(' ')?;
    let body = body.trim_start().strip_prefix(": ")?;
    // 命题里的 `rows_<n> <col>` 必须和名字说的是同一件事，否则跳过：
    // 展示一条「名字是第 3 列、算的是第 7 列」的定理，比不展示更坏。
    let premise = format!("countEmpty rows_{index} {col} = ");
    let rest = body.strip_prefix(&premise)?;
    let (count, _) = rest.split_once(" := ")?;
    Some(Theorem {
        name: name.to_string(),
        col,
        count: count.trim().parse().ok()?,
        line: 0, // 由调用方按行号补上
        // 原文逐字留下：页面只把名字挑出来做成链接，命题一个字符都不重写。
        text: line.to_string(),
    })
}

/// 定理的锚点 id。取 `theorem-` 前缀，避免和文件里的行号锚点撞名。
pub(crate) fn theorem_id(name: &str) -> String {
    format!("theorem-{name}")
}

/// 一条定理的固定链接：`#/proof/<id>?t=<name>`。
///
/// 用查询参数而不是第二个 `#`：路由本身就在 hash 里，再塞一个 `#` 会被浏览器截断，
/// 高亮信息到不了路由（同一个理由见 `shell::scroll_to_rule`）。
pub(crate) fn theorem_href(dataset_id: &str, name: &str) -> String {
    format!("#/proof/{}?t={}", urlencoding(dataset_id), name)
}

/// 从查询串里取要高亮的定理名。**纯函数**，native 可测。
///
/// 只认 `empty_<数字>_<数字>` 这个形状、且字符集只许小写字母与数字：地址栏是手改得动的，
/// 宽松匹配等于把任意字符串拼进 DOM 的 `id` 与查询串。空串、缺键、形状不对都返回 `None`。
pub(crate) fn theorem_from_query(query: &str) -> Option<String> {
    let raw = query_value(query, "t")?;
    let col = raw.strip_prefix("empty_")?;
    let (row, col) = col.split_once('_')?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    (digits(row) && digits(col)).then_some(raw)
}

/// 证明页。
///
/// 三种落空各说各的话，且都能走出去（面包屑 + 回目录）：
/// 找不到这条数据集、这条没有证明、以及有证明但 Lean 文件取不到。
pub(crate) fn proof_view(data: Data, id: &str, route: RwSignal<Route>) -> AnyView {
    let Some(r) = data.datasets.iter().find(|r| r.id == id).cloned() else {
        return view! {
            <Breadcrumb route=route />
            <h1 class="detail-title">{text::MISSING_TITLE}</h1>
            <p class="hint">{text::MISSING_HINT}</p>
            <p class="verify"><a class="btn" href="#/">{text::BACK_CATALOG}</a></p>
        }
        .into_any();
    };
    let Some(p) = r.proof.clone() else {
        // 数字不写死：证明覆盖面是随跑批变的，写死一个「前 100」就是下一条要分叉的口径。
        let done = data.summary.proof_count;
        return view! {
            <Breadcrumb route=route />
            <h1 class="detail-title">{r.name.clone()}</h1>
            <section class="panel"><h2>{text::NO_PROOF_TITLE}</h2>
            <p class="hint">{text::no_proof_hint(done)}</p>
            <p><a class="btn" href=format!("#/detail/{}", urlencoding(&r.id))>{text::SEE_VERDICT}</a></p>
            </section>
        }
        .into_any();
    };

    // 证明页的读者多半是从报告或群里直接点进来的，必须能一步回到判定现场。
    let xref_id = r.id.clone();
    let report_href = r.report_path();
    let index = p.index;
    view! {
        <Breadcrumb route=route />
        <h1 class="detail-title">{r.name.clone()}</h1>
        <div class="pass-card">
            <div class="stamp">{text::PASS_STAMP}</div>
            <div><b>{text::PASS_TITLE}</b><p class="hint">{text::PASS_HINT}</p></div>
        </div>
        <nav class="xrefs" aria-label=text::XREF_LABEL>
            <a class="btn" href=format!("#/detail/{}", urlencoding(&xref_id))
               on:click=move |_| route.set(Route::Detail(xref_id.clone()))>{text::BACK_DETAIL}</a>
            {r.report.then(|| view! {
                <a class="btn" href=report_href.clone() target="_blank" rel="noopener">{text::REPORT_OPEN}</a>
                <a class="btn" href=report_href.clone() download>{text::REPORT_DOWNLOAD}</a>
            })}
        </nav>
        <section class="panel">
            <h2>{text::DETAIL_TITLE}</h2>
            <table class="kv">
                <tr><th>{text::K_INDEX}</th><td>{text::ordinal(p.index + 1)}</td></tr>
                <tr><th>{text::K_ROWS}</th><td>{text::sample_size(p.rows, p.cols)}</td></tr>
                <tr><th>{text::K_THEOREMS}</th><td>{text::theorem_count(p.cols)}</td></tr>
                <tr><th>{text::K_SHA}</th><td>{p.sha256.clone()}</td></tr>
                <tr><th>{text::K_SOURCE}</th><td>{p.source.clone().unwrap_or_else(|| "live".into())}</td></tr>
                <tr><th>{text::K_COMMAND}</th><td><code>"lean TopProofs.lean"</code></td></tr>
            </table>
            <p><a class="btn" href="TopProofs.lean" download>{text::DOWNLOAD_LEAN}</a></p>
        </section>
        <LeanBlock dataset=id.to_string() index=index cols=p.cols />
    }
    .into_any()
}

/// 这一段 Lean 原文。取不到就明说取不到，并把「自己跑一遍」的入口留在原地。
#[component]
fn LeanBlock(dataset: String, index: usize, cols: usize) -> impl IntoView {
    let lean = RwSignal::new(None::<String>);
    let err = RwSignal::new(String::new());
    // 深链接目标在挂载时就定下来：后续 `?t=` 的点击由行内链接自己处理。
    let target = theorem_from_query(&hash_query_string());
    let scroll_to = target.clone();

    leptos::task::spawn_local(async move {
        match fetch_lean().await {
            Ok(text) => {
                lean.set(Some(text));
                // 段落是这一刻才进 DOM 的，滚过去必须等这一帧。
                if let Some(name) = scroll_to {
                    scroll_to_id_instant(theorem_id(&name));
                }
            }
            Err(e) => err.set(e),
        }
    });

    view! {
        <section class="panel lean-panel">
            <h2>{text::BLOCK_TITLE}</h2>
            {move || {
                let fail = err.get();
                if !fail.is_empty() {
                    return view! {
                        <p class="hint">
                            {text::FETCH_FAIL_PRE} <code>"TopProofs.lean"</code> {text::FETCH_FAIL_MID} {fail}
                            {text::FETCH_FAIL_TAIL}
                            {text::FETCH_FAIL_RUN} <code>"lean TopProofs.lean"</code> {text::FETCH_FAIL_RECHECK}
                        </p>
                    }.into_any();
                }
                match lean.get() {
                    None => view! {
                        <p class="hint" role="status">{text::LOADING}</p>
                    }.into_any(),
                    Some(text) => match section(&text, index) {
                        None => view! {
                            <p class="hint">
                                {text::NO_SECTION_PRE} {index + 1} {text::NO_SECTION_MID}
                                {text::NO_SECTION_TAIL}
                            </p>
                        }.into_any(),
                        Some(sec) => {
                            // 定理条数与样例列数不一致时先说出来，别让读者自己数。
                            let want = cols;
                            let got = sec.theorems.len();
                            let drift = (got != want).then(|| text::drift(got, want));
                            section_view(&dataset, sec, target.as_deref(), drift)
                        }
                    },
                }
            }}
        </section>
    }
}

/// 把切出来的段落排成「行号 + 原文」。定理名做成可点的固定链接。
fn section_view(
    dataset: &str,
    sec: Section,
    target: Option<&str>,
    drift: Option<String>,
) -> AnyView {
    let title = sec.title.clone();
    // 样例行与定理在文件里隔得很远（定理集中在文件末尾）。行号是真实行号，所以中间那段
    // 省略必须显式说一句——不然读者会以为行号是坏的，或者以为定理属于上一个 rows。
    let gap = match (sec.rows.last(), sec.theorems.first()) {
        (Some(last), Some(first)) if first.line > last.no + 1 => Some(first.line - last.no - 1),
        _ => None,
    };
    let rows = sec
        .rows
        .iter()
        .map(|l| {
            view! {
                <li class="ln" data-ln=l.no.to_string()><code>{l.text.clone()}</code></li>
            }
        })
        .collect_view();
    let theorems = sec
        .theorems
        .iter()
        .map(|t| {
            let href = theorem_href(dataset, &t.name);
            let name = t.name.clone();
            let scroll_name = t.name.clone();
            // 原文里名字之后的那一段（` : countEmpty rows_0 1 = 5 := by decide`）逐字保留：
            // 页面只把名字挑出来做成链接，不重排命题。
            let tail = t
                .text
                .strip_prefix("theorem ")
                .and_then(|s| s.split_once(' '))
                .map(|(_, rest)| rest.to_string())
                .unwrap_or_default();
            let is_target = target == Some(t.name.as_str());
            // 列号与计数是内核要验的那两个数：给鼠标用户一句白话，屏幕阅读器读到的是同一个串。
            let note = proof_links::theorem_note(t.col, t.count);
            let line_no = t.line.to_string();
            let class = if is_target {
                "ln theorem-line is-target"
            } else {
                "ln theorem-line"
            };
            let id = theorem_id(&t.name);
            // W046：定理要能跳回它证的那条数据，否则「已证」只是一枚印章。
            // 链接落在详情页证明段，地址里的 id 由 Section::href 统一编码。
            view! {
                <li class=class data-ln=line_no>
                    <code>
                        <span class="kw">"theorem"</span> " "
                        <a class="theorem" id=id href=href.clone() title=note
                           on:click=move |ev| {
                               ev.prevent_default();
                               // 自己写 hash + 自己滚：路由值没变，不会触发重渲染。
                               if let Some(w) = web_sys::window() {
                                   let _ = w.location().set_hash(&href);
                               }
                               scroll_to_id_instant(theorem_id(&scroll_name));
                           }>{name}</a>
                        <span class="theorem-tail">{tail}</span>
                    </code>
                    <BackToDataLink dataset=dataset.to_string() />
                </li>
            }
            .into_any()
        })
        .collect_view();

    view! {
        {title.map(|t| view! { <p class="hint lean-title">{t}</p> })}
        {drift.map(|d| view! { <p class="load-notice" role="status">{d}</p> })}
        <p class="hint">
            {text::RAW_PRE} <code>"TopProofs.lean"</code> {text::RAW_MID}
            {text::RAW_LINE_PRE} <code>"sed -n '<行号>p' TopProofs.lean"</code>
            {text::RAW_LINE_MID}
        </p>
        <ol class="lean-lines" aria-label=text::RAW_LABEL>
            {rows}
            {gap.map(|n| view! {
                <li class="gap" aria-hidden="true">{text::gap_lines(n)}</li>
            })}
            {theorems}
        </ol>
        <p class="hint">
            {text::READ_PRE}
            {text::READ_MID} <code>"by decide"</code> {text::READ_TAIL}
        </p>
    }
    .into_any()
}

/// 取站点根目录的 Lean 原文。
///
/// 不缓存到全局：这是 430KB 的静态文件，浏览器 HTTP 缓存本来就会命中；
/// 自己在内存里再存一份，只会多一处「页面上的和文件里的可能不是一版」。
/// 取整份 `TopProofs.lean`。详情页段（W039）复用它拿定理列表：两份视图都要
/// 同一份原文，各自拼一次 URL 就是两个能写错的地方。
pub(crate) async fn fetch_lean() -> Result<String, String> {
    let resp = gloo_net::http::Request::get("TopProofs.lean")
        .send()
        .await
        .map_err(|e| text::fetch_failed(&e.to_string()))?;
    if !resp.ok() {
        return Err(text::http_status(resp.status()));
    }
    resp.text()
        .await
        .map_err(|e| text::body_unreadable(&e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn frozen_lean() -> String {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/TopProofs.lean");
        std::fs::read_to_string(&path).expect("仓库里应当有随站点发布的 TopProofs.lean")
    }

    fn frozen_data() -> Data {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/data.json");
        let raw = std::fs::read(&path).expect("仓库里应当有冻结的 web/data.json");
        serde_json::from_slice(&raw).expect("冻结快照必须能被前端模型直接读")
    }

    /// 冻结文件里的每一条证明都要能切出来，且定理条数等于元数据里的列数。
    ///
    /// 这条是「页面显示的东西 == 站上发布的东西」的可复核版本：只要生成器改了段落格式，
    /// 它当场红，而不是等读者点开一条证明页看到「文件里没有这一段」。
    #[test]
    fn every_proven_dataset_has_a_section_with_matching_theorem_count() {
        let lean = frozen_lean();
        let data = frozen_data();
        let mut checked = 0;
        for r in &data.datasets {
            let Some(p) = &r.proof else { continue };
            let sec = section(&lean, p.index)
                .unwrap_or_else(|| panic!("第 {} 条（{}）切不出段落", p.index, r.name));
            assert_eq!(
                sec.theorems.len(),
                p.cols,
                "第 {} 条的定理条数与元数据列数不一致",
                p.index
            );
            // rows 段 = 定义行 + p.rows 条样例 + 闭合的 `]`
            assert_eq!(
                sec.rows.len(),
                p.rows + 2,
                "第 {} 条的样例行数不对",
                p.index
            );
            let expect = format!("def rows_{} :", p.index);
            assert!(
                sec.rows[0].text.starts_with(&expect),
                "第 {} 条拿到的第一行不是它的定义：{}",
                p.index,
                sec.rows[0].text
            );
            checked += 1;
        }
        assert_eq!(
            checked, data.summary.proof_count,
            "有证明的条数与摘要对不上"
        );
    }

    /// 序号按整词匹配：`rows_1` 不许命中 `rows_12`，否则详情页会显示别人家的定理。
    #[test]
    fn index_matching_is_whole_word() {
        let lean = "\
-- 11：乙
def rows_11 : List (List Nat) := [
  [0]
]
";
        assert!(section(lean, 11).is_some());
        assert!(section(lean, 1).is_none(), "rows_1 不该命中 rows_11");
        assert!(section(lean, 0).is_none());
    }

    /// 没有闭合的 `]` 就整段放弃：宁可说「没切出来」，也不切一半当全文。
    #[test]
    fn unterminated_rows_block_is_refused() {
        let lean = "-- 0：甲\ndef rows_0 : List (List Nat) := [\n  [0, 1]\n";
        assert!(section(lean, 0).is_none());
    }

    /// 定理行按名字与命题双向核对：名字说第 3 列、命题算第 7 列的，必须跳过。
    #[test]
    fn inconsistent_theorem_lines_are_skipped() {
        let lean = "\
-- 0：甲
def rows_0 : List (List Nat) := [
  [0, 1]
]
theorem empty_0_1 : countEmpty rows_0 1 = 5 := by decide
theorem empty_0_2 : countEmpty rows_0 7 = 5 := by decide
theorem empty_0_x : countEmpty rows_0 0 = 0 := by decide
theorem empty_0_3 countEmpty rows_0 3 = 1 := by decide
";
        let sec = section(lean, 0).expect("段落应当切得出来");
        assert_eq!(
            sec.theorems.len(),
            1,
            "只该留下自洽的那一条：{:?}",
            sec.theorems
        );
        let t = &sec.theorems[0];
        assert_eq!(t.name, "empty_0_1");
        assert_eq!((t.col, t.count), (1, 5));
        assert_eq!(t.line, 5, "行号要指向文件里那一行");
        assert!(t.text.starts_with("theorem empty_0_1 :"), "{}", t.text);
        assert!(t.text.ends_with(":= by decide"), "{}", t.text);
    }

    /// 段标题取自 `def` 上一行的注释；没有就返回 `None`，不编。
    #[test]
    fn title_comes_from_the_comment_above_or_not_at_all() {
        let with = "-- 3：南浔区_行政许可信息 | 样例 5x10\ndef rows_3 : List (List Nat) := [\n]\n";
        assert_eq!(
            section(with, 3).unwrap().title.as_deref(),
            Some("3：南浔区_行政许可信息 | 样例 5x10")
        );
        let without = "def rows_3 : List (List Nat) := [\n]\n";
        assert!(section(without, 3).unwrap().title.is_none());
    }

    /// 空文件、空串、越界序号都返回 `None`，不 panic。
    #[test]
    fn nothing_to_show_is_none_not_a_panic() {
        assert!(section("", 0).is_none());
        assert!(section("\n\n", 7).is_none());
        assert!(section(&frozen_lean(), 100_000).is_none());
    }

    /// 深链接只认 `empty_<数字>_<数字>`：地址栏是手改得动的，宽松匹配等于把任意串
    /// 拼进查询与 DOM。
    #[test]
    fn deep_link_query_is_validated() {
        assert_eq!(
            theorem_from_query("t=empty_0_1").as_deref(),
            Some("empty_0_1")
        );
        for bad in [
            "",
            "x=empty_0_1",
            "t=",
            "t=empty_0",
            "t=empty__1",
            "t=empty_0_1\"><script>",
            "t=EMPTY_0_1",
            "t=empty_a_1",
        ] {
            assert!(theorem_from_query(bad).is_none(), "{bad} 不该被认成定理名");
        }
    }

    /// 固定链接要能被自己的路由解析回同一条数据集，且 `t` 原样保留。
    #[test]
    fn theorem_link_round_trips_through_the_router() {
        let id = "HuZoVx_QGmxtyEgbHu_Ulw==";
        let href = theorem_href(id, "empty_0_1");
        assert!(href.starts_with("#/proof/"));
        assert!(href.ends_with("?t=empty_0_1"), "{href}");
        assert_eq!(
            crate::shell::parse_route(&href),
            Route::Proof(id.to_string()),
            "链接里的 id 编码后仍要解回原样：{href}"
        );
        let q = href.split_once('?').unwrap().1;
        assert_eq!(theorem_from_query(q).as_deref(), Some("empty_0_1"));
    }

    /// 行号必须严格递增且不重复：页面上「第几行」是可核对的坐标，串行就等于没有坐标。
    #[test]
    fn line_numbers_are_unique_and_increasing() {
        let lean = frozen_lean();
        let sec = section(&lean, 0).expect("第 0 条应当有段落");
        let no: Vec<usize> = sec
            .rows
            .iter()
            .map(|l| l.no)
            .chain(sec.theorems.iter().map(|t| t.line))
            .collect();
        let uniq: BTreeSet<usize> = no.iter().copied().collect();
        assert_eq!(uniq.len(), no.len(), "行号有重复");
        assert!(no.windows(2).all(|w| w[0] < w[1]), "行号没有递增：{no:?}");
    }

    /// 页面上不再出现「编出来的示意定理」。这条守的是 W045 之前那版的回归：
    /// 真文件在、切得出来，就没有任何理由再摆一段假的。
    #[test]
    fn the_page_shows_real_theorems_not_a_sample() {
        let lean = frozen_lean();
        let sec = section(&lean, 0).unwrap();
        assert!(!sec.theorems.is_empty());
        for t in &sec.theorems {
            assert!(
                lean.contains(t.text.as_str()),
                "展示的定理必须在文件里逐字存在：{}",
                t.text
            );
        }
    }
}
