//! 详情页、证明索引与证明页，含浏览器内复核按钮。

use crate::model::{Data, Row};
use crate::pager;
use crate::shell::{fmt_num, pager_nav, row_view, scroll_to_evidence, urlencoding, Route};
use crate::verify::{verify_command, BADGE_MATCH, BADGE_MISMATCH, BTN_IDLE, BTN_RUNNING};
use leptos::prelude::*;
use sha2::Digest;

/// 证明索引 `#/proofs`：首页说「391 条有机器证明」却没给出处，这里把所有可证条目列出来。
/// 只收录 `proof` 非空的行——口径与榜单、证据完全同源，不自己造数。
/// 行首数字是**榜单名次**（`enumerate` 在筛选之前做），所以这里翻页不会把名次重排。
pub(crate) fn proofs_index(
    data: Data,
    route: RwSignal<Route>,
    page: RwSignal<usize>,
) -> impl IntoView {
    let proven: Vec<(usize, Row)> = data
        .datasets
        .iter()
        .cloned()
        .enumerate()
        .filter(|(_, r)| r.proof.is_some())
        .collect();
    let count = proven.len();
    view! {
        <nav class="crumb" aria-label="面包屑"><a href="#/">"数据集目录"</a>" / 机器证明"</nav>
        <h1 class="detail-title">"机器证明索引"</h1>
        <p class="lede">
            "榜上有 "{fmt_num(count as u64)}" 条数据集的数值结论由 Lean 4 内核复核过。"
            "点开任意一条，进详情后点「查看证明详情」看定理与快照哈希。"
        </p>
        <p class="hint">
            "这里只列能证的条目。其余数据集要么排在证明覆盖之外，要么平台只给了表头、没有数据行——没有可证的命题，不是漏做。"
        </p>
        <p class="verify"><a class="btn" href="#/">"← 回目录"</a></p>
        {move || {
            let cur = pager::clamp_page(page.get(), count);
            let (_, here) = pager::slice(&proven, cur);
            let rows = here
                .iter()
                .map(|(i, r)| row_view(*i, r.clone(), route))
                .collect_view();
            view! {
                <section class="board" id="board">{rows}</section>
                {pager_nav(count, cur, page, "board", "证明索引分页", "pp")}
            }
        }}
    }
    .into_any()
}

pub(crate) fn detail_view(data: Data, id: &str, route: RwSignal<Route>) -> impl IntoView {
    let Some(r) = data.datasets.iter().find(|r| r.id == id).cloned() else {
        return view! { <section class="panel"><h2>"找不到这个数据集"</h2><p class="hint">"链接可能来自另一份 data.json。"</p></section> }.into_any();
    };
    let id_for_proof = r.id.clone();
    let bad = r.declared_cols != r.sample_cols || r.all_empty_cols > 0 || r.stopped;
    // 「什么都没测到」是第三种结论，不是「基本可用」。
    //
    // `bad` 全是「出了问题」的判据，一个问题都没发现时它给「基本可用」——
    // 但「没发现问题」有两种：**查过了没问题** 和 **压根没有可查的东西**。
    // 平台既不给字段清单、也不给样例行时（深圳 2,781 条里这类占大多数），
    // 两条判据都取不到值，`bad` 自然是假，于是页面给出一句「基本可用」——
    // 这是整页最容易被引用的一句话，而它一分证据都没有。
    let unmeasured = r.declared_cols == 0 && r.sample_rows == 0;
    let verdict = if bad {
        "问题较多"
    } else if unmeasured {
        "无法判断"
    } else {
        "基本可用"
    };
    let verdict_class = if bad {
        "verdict bad"
    } else if unmeasured {
        "verdict na"
    } else {
        "verdict"
    };
    // 判定「问题较多」的依据要写在脸上：只给结论不给理由，读者只能猜。
    let mut reasons: Vec<String> = Vec::new();
    if r.declared_cols != r.sample_cols {
        reasons.push(format!(
            "声明 {} 列、实际 {} 列",
            r.declared_cols, r.sample_cols
        ));
    }
    if r.all_empty_cols > 0 {
        reasons.push(format!("{} 列整列全空", r.all_empty_cols));
    }
    if r.stopped {
        reasons.push(stopped_reason(r.lag_days));
    }
    if !bad && unmeasured {
        reasons.push("平台既没给字段清单，也没给样例行——没有可下结论的东西".to_string());
    }
    let why = reasons.join("；");
    let dims = vec![
        (
            "规范性",
            "GB/T 36344 0101",
            if r.desc_len >= crate::constants::DESC_MIN {
                "有说明"
            } else {
                "说明过短"
            }
            .to_string(),
            format!("字段说明 {} 字", r.desc_len),
        ),
        (
            "完整性",
            "GB/T 36344 02",
            completeness_text(r.sample_rows, r.fill_pct()),
            format!(
                "非空比例 · 样例 {} 行 × {} 列",
                r.sample_rows, r.sample_cols
            ),
        ),
        (
            "一致性",
            "GB/T 36344 04",
            r.schema_kind.clone(),
            format!("声明 {} 列 / 样例 {} 列", r.declared_cols, r.sample_cols),
        ),
        (
            "时效性",
            "GB/T 36344 05",
            r.cycle_label(),
            lag_text(r.lag_days),
        ),
        (
            "可访问性",
            "GB/T 36344 06",
            access_text(r.has_preview, r.sample_rows),
            access_note(r.has_preview, r.sample_rows),
        ),
        (
            "准确性",
            "GB/T 36344 03",
            "不评价".to_string(),
            "没有权威源可比对".to_string(),
        ),
    ];
    let explain = r.explain.clone();
    let evidence = r.evidence.clone();
    let proof = r.proof.clone();
    let report = r.report;
    let source = source_badge(r.declared_source.as_deref());

    let report_href = r.report_path();

    view! {
        <nav class="crumb" aria-label="面包屑"><a href="#/" on:click=move |_| route.set(Route::List)>"数据集目录"</a>" / 数据集详情"</nav>
        <h1 class="detail-title">{r.name.clone()}</h1>
        <div class="meta-chips">
            <a class="chip" href=format!("#/?dept={}", urlencoding(&r.dept))
               title="回目录，只看这个部门">{r.dept.clone()}</a>
            <span class="chip">{r.open_type.clone().unwrap_or_default()}</span>
            <span class="chip" title="事实标记只用于把事实排先后，不是评分，也不代表数据真假">"事实标记 " {format!("{:.1}", r.score)}</span>
            {r.update_time.clone().map(|t| view! { <span class="chip">"最近更新 " {t}</span> })}
            {r.overdue.then(|| view! { <span class="chip bad">"超过声明更新周期"</span> })}
            {r.proof.is_some().then(|| view! { <span class="chip ok">"已生成证明"</span> })}
            {report.then(|| view! { <span class="chip ok">"有书面报告"</span> })}
        </div>
        <div class={verdict_class}>
            <b>{verdict}</b>
            {(!why.is_empty()).then(|| view! { <span>"：" {why.clone()}</span> })}
            " · 事实标记只用于排序，不是评分。准确性不在评价范围内。"
            <p class="verify">
                <button class="btn btn-primary" on:click=move |_| scroll_to_evidence()>"↓ 跳到证据，当场重算"</button>
                <ShareLinkButton />
                {report.then(|| view! {
                    <a class="btn" href=report_href.clone() target="_blank" rel="noopener">"新标签看报告（.md）"</a>
                    <a class="btn" href=report_href.clone() download>"下载报告（.md 纯文本）"</a>
                })}
            </p>
        </div>

        <h2 class="section">"GB/T 36344 六维体检（准确性不评价）"</h2>
        <section class="dims">
            {dims.into_iter().map(|(n, std, v, note)| view! {
                <div class=format!("dim{}", if n == "准确性" { " na" } else { "" })>
                    // 国标条款号收进悬停：普通读者看「规范性/完整性」就够，
                    // 要对着国标核查的人把鼠标放上去就能拿到编号。
                    <h3 title=format!("GB/T 36344 对应条款：{std}")>{n}</h3>
                    <p class="verdict-inline">{v}</p>
                    <p class="hint">{note}</p>
                </div>
            }).collect_view()}
        </section>

        {source.map(|b| view! {
            <p class="hint" id="declared-source">
                <span class=format!("chip {}", if b.independent { "ok" } else { "warn" })>{b.label}</span>
                " " {b.note}
            </p>
        })}

        {(!r.missing_fields.is_empty() || !r.extra_fields.is_empty()).then(|| view! {
            <section class="panel mismatch">
                <h2>"字段对不上的地方"</h2>
                {(!r.missing_fields.is_empty()).then(|| view! {
                    <p>"声明里有、样例里没有：" <b>{r.missing_fields.join("、")}</b></p>
                })}
                {(!r.extra_fields.is_empty()).then(|| view! {
                    <p>"样例里有、声明里没有：" <b>{r.extra_fields.join("、")}</b></p>
                })}
                <p class="hint">"列数相同但只是加了部门前缀的，不算字段缺失，已在分类里单列。"</p>
            </section>
        })}

        {explain.map(|e| view! {
            <section class="panel">
                <h2>"AI 解读" <span class=format!("chip {}", if e.status == "pass" { "ok" } else { "warn" })>
                    {if e.status == "pass" { "数字已核对" } else { "未通过核对" }}</span></h2>
                <p class="explain">{e.text}</p>
                <p class="hint">"这段文字由模型生成，只允许使用报告里的数字；对不上就重写，仍不合格不展示。"</p>
            </section>
        })}

        {evidence.map(|e| view! {
            <section class="panel" id="evidence">
                <h2>"证据包"</h2>
                <p class="hint">"接口原始响应逐字节落盘，全程确定性抓取，不经过任何模型。"</p>
                <table class="kv">
                    <tr><th>"抓取时间"</th><td>{e.fetched_at.clone()}</td></tr>
                    <tr><th>"SHA-256"</th><td>{e.sha256.clone()}</td></tr>
                    <tr><th>"响应大小"</th><td>{format!("detail {} 字节 / preview {} 字节", e.detail_bytes, e.preview_bytes)}</td></tr>
                    <tr><th>"原始文件"</th><td>
                        {e.files.iter().map(|f| {
                            let name = f.rsplit('/').next().unwrap_or(f).to_string();
                            view! { <a class="dl" href=f.clone() download>{name}" "</a> }
                        }).collect_view()}
                    </td></tr>
                </table>
                <h3>"自己验一遍"</h3>
                <p class="hint">
                    "不用装我们的东西。先在本页点按钮，浏览器会把两个原始文件取回来，在本地重算哈希并跟上表的 SHA-256 逐字符比对；也可以把原始文件下到同一个目录，跑下面这条命令，输出必须与上表相同。对不上，就是这份证据被动过。"
                </p>
                <VerifyButton sha256=e.sha256.clone() files=e.files.clone() seal_algo=e.seal_algo.clone() />
                {{
                    // 页头地址 = origin + pathname。命令要复制到评委自己的电脑上跑，
                    // 相对路径 `evidence/...` 会 curl 报 Could not resolve host，
                    // 开着代理时更糟——会拿到一张错误页假装成功。补成绝对 URL。
                    let loc = web_sys::window().map(|w| w.location());
                    let base = loc
                        .as_ref()
                        .and_then(|l| l.origin().ok().zip(l.pathname().ok()))
                        .map(|(o, p)| format!("{o}{p}"))
                        .unwrap_or_default();
                    let cmd = verify_command(&base, &e.files);
                    (!cmd.is_empty()).then(|| view! {
                        <pre class="mono-block" tabindex="0" role="region" aria-label="复核命令">{cmd.clone()}</pre>
                        <p class="verify"><CopyButton text=cmd /></p>
                        <p class="hint">"Linux 把 shasum -a 256 换成 sha256sum 即可，输出格式一致。命令里已是完整网址，复制到任意电脑的终端都能跑。"</p>
                    })
                }}
            </section>
        })}

        {proof.map(|p| view! {
            <section class="panel">
                <h2>"证明" <span class="chip ok">"PASS"</span></h2>
                <p>"这份报告的数值结论已由 Lean 4 内核复核：样例 " {format!("{} 行 × {} 列，{} 条定理", p.rows, p.cols, p.cols)} "。"</p>
                <p class="hint">"快照 SHA-256 " {p.sha256.clone()}</p>
                <a class="btn" href=format!("#/proof/{}", urlencoding(&id_for_proof))
                   on:click=move |_| route.set(Route::Proof(id_for_proof.clone()))>"查看证明详情 →"</a>
            </section>
        })}
    }.into_any()
}

/// 浏览器内复核：把两个原始文件取回来，在本地算 SHA-256，和索引里的值逐字符对照。
///
/// 等于把 `assay verify-evidence` 跑在页面里——评委不用装 Rust、不用开终端，
/// 只用看页面自己的结果。取值必须走原始字节（`binary()`），转成文本再算会漂。
#[component]
fn VerifyButton(sha256: String, files: Vec<String>, seal_algo: Option<String>) -> impl IntoView {
    let state = RwSignal::new(State::Idle);
    let expected = sha256.clone();

    let run = move |_| {
        let files = files.clone();
        let expected = expected.clone();
        // 页面只实现了 v1 的字节序。别的版本不猜：猜错会让一份新产物显示「一致」，
        // 而它其实是用另一版输入顺序算的。
        if let Some(msg) = seal_algo_error(seal_algo.as_deref()) {
            state.set(State::Failed(msg));
            return;
        }
        state.set(State::Running);
        leptos::task::spawn_local(async move {
            state.set(match recompute(&files).await {
                Ok(d) if d == expected => State::Ok(d),
                Ok(d) => State::Mismatch(d),
                Err(e) => State::Failed(e),
            });
        });
    };

    view! {
        <p class="verify">
            <button class="btn" on:click=run disabled=move || state.get() == State::Running>
                {move || if state.get() == State::Running { BTN_RUNNING } else { BTN_IDLE }}
            </button>
            {move || match state.get() {
                State::Idle => view! { <span class="hint">"只读本页静态文件，不发任何写请求。"</span> }.into_any(),
                State::Running => view! { <span class="hint">"取原始字节中…"</span> }.into_any(),
                State::Ok(d) => view! {
                    <span class="chip ok">{BADGE_MATCH}</span>
                    <span class="mono-sm">{d}</span>
                }.into_any(),
                State::Mismatch(d) => view! {
                    <span class="chip bad">{BADGE_MISMATCH}</span>
                    <span class="mono-sm">{d}</span>
                }.into_any(),
                State::Failed(e) => view! { <span class="chip warn">{e}</span> }.into_any(),
            }}
        </p>
    }
}

/// 复制当前页地址。详情页的地址本身就能直达（hash 路由），
/// 但让用户自己去地址栏选中一长串 `%3D%3D` 不现实，所以给个按钮。
#[component]
fn ShareLinkButton() -> impl IntoView {
    let done = RwSignal::new(false);
    let err = RwSignal::new(String::new());

    let copy = move |_| {
        let url = web_sys::window()
            .and_then(|w| w.location().href().ok())
            .unwrap_or_default();
        if url.is_empty() {
            err.set("拿不到当前地址".to_string());
            return;
        }
        leptos::task::spawn_local(async move {
            match copy_to_clipboard(&url).await {
                Ok(()) => {
                    done.set(true);
                    err.set(String::new());
                }
                Err(e) => {
                    done.set(false);
                    err.set(e);
                }
            }
        });
    };

    view! {
        <button class="btn" on:click=copy>
            {move || if done.get() { "已复制，可直接粘贴" } else { "复制本条链接" }}
        </button>
        {move || {
            let e = err.get();
            (!e.is_empty()).then(|| view! { <span class="chip warn">{format!("复制失败：{e}")}</span> })
        }}
    }
}

/// 一键把复核命令复制到剪贴板。clipboard API 只在安全上下文可用
/// （HTTPS 或 localhost）；不可用时如实提示手动选中，不假装成功。
#[component]
fn CopyButton(text: String) -> impl IntoView {
    let copied = RwSignal::new(false);
    let failed = RwSignal::new(String::new());

    let copy = move |_| {
        let text = text.clone();
        leptos::task::spawn_local(async move {
            match copy_to_clipboard(&text).await {
                Ok(()) => {
                    copied.set(true);
                    failed.set(String::new());
                }
                Err(e) => failed.set(e),
            }
        });
    };

    view! {
        <button class="btn" on:click=copy>"复制命令"</button>
        {move || if copied.get() {
            view! { <span class="chip ok">"已复制，粘到终端回车即可"</span> }.into_any()
        } else if !failed.get().is_empty() {
            let msg = failed.get();
            view! { <span class="chip warn">{format!("复制失败：{msg}；请手动选中上面的命令")}</span> }.into_any()
        } else {
            view! { <span class="hint">"复制到任意电脑的终端即可运行。"</span> }.into_any()
        }}
    }
}

/// 写剪贴板。web-sys 的 `write_text` 返回 Promise，用已有的 futures crate 等它。
async fn copy_to_clipboard(text: &str) -> Result<(), String> {
    let clipboard = web_sys::window()
        .map(|w| w.navigator().clipboard())
        .ok_or_else(|| "浏览器未开放剪贴板（需要 HTTPS 或 localhost）".to_string())?;
    let promise = clipboard.write_text(text);
    wasm_bindgen_futures::JsFuture::from(promise)
        .await
        .map_err(|_| "剪贴板写入未完成".to_string())?;
    Ok(())
}

#[derive(Clone, Debug, PartialEq)]
enum State {
    Idle,
    Running,
    Ok(String),
    Mismatch(String),
    Failed(String),
}

/// 与 core 的 `evidence::EVIDENCE_SPLIT` 同一字节序：detail ‖ 分隔符 ‖ preview。
/// 下面这个字面量是**副本**，由 `scripts/check-evidence-marker.sh` 守它与 core 逐字一致（D57）。
///
/// 只依赖 `sha2`，不引 `assay-core`——core 拖着 ureq/rustls，进 wasm 不值当。
/// 页面能重算的封条版本。
///
/// 只有 `v1`（以及没有声明版本的老产物）。不做「未知就按 v1 试一下」——
/// 试对了是运气，试错了会把一份新格式的证据显示成「不一致」或更糟的「一致」。
/// 返回 `Some(人话)` 表示不重算，并说明为什么。
fn seal_algo_error(algo: Option<&str>) -> Option<String> {
    match algo {
        None | Some("v1") => None,
        Some(other) => Some(format!(
            "封条算法版本 {other}，页面只实现了 v1：请用 `assay verify-evidence` 复核"
        )),
    }
}

async fn recompute(files: &[String]) -> Result<String, String> {
    let [detail_url, preview_url] = files else {
        return Err(format!("证据条目只给了 {} 个文件", files.len()));
    };
    let mut buf: Vec<u8> = Vec::new();
    for (i, url) in [detail_url, preview_url].iter().enumerate() {
        let resp = gloo_net::http::Request::get(url)
            .send()
            .await
            .map_err(|e| format!("取不到 {}：{e}", url.rsplit('/').next().unwrap_or(url)))?;
        if !resp.ok() {
            return Err(format!("{} 返回 HTTP {}", url, resp.status()));
        }
        if i == 1 {
            buf.extend_from_slice(b"\n--split--\n");
        }
        buf.extend_from_slice(
            &resp
                .binary()
                .await
                .map_err(|e| format!("读不出 {url}：{e}"))?,
        );
    }
    Ok(hex(&sha2::Sha256::digest(&buf)))
}

/// 与 `evidence::hex` 相同的十六进制小写输出。
fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// 完整性那一格：**没有样例行就没有「非空比例」**。
///
/// `empty_rate` 在拿不到样例行时留在 0（`audit.rs` 里「只有表头没有数据行」
/// 直接早退，不写这个字段），于是 `fill_pct()` 算出 **100.0%**。详情页会印：
///
/// ```text
/// 一致性  无样例     声明 0 列 / 样例 0 列
/// 完整性  100.0%     非空比例 · 样例 0 行 × 0 列
/// ```
///
/// 同一个屏幕上，「无样例」和「完整性 100%」互相打脸，而后者是最漂亮的读数。
/// `model.rs` 里 `fill_pct` 的注释已经记过一次同类 bug（把 `empty_pct` 挂到
/// 完整性下面，空值率 100% 的数据集显示成完整性 100%）——那次修的是「算错量」，
/// 这次是「没得算」。**没得算时不许给满分**，这不是措辞问题，是把「没测」
/// 翻译成了「完美」。
fn completeness_text(sample_rows: usize, fill_pct: f64) -> String {
    if sample_rows == 0 {
        "—（没有样例行，不评）".to_string()
    } else {
        format!("{fill_pct:.1}%")
    }
}

/// 「距上次更新多少天」这句人话。负数是**真实存在**的，得单独说。
///
/// 基准日取自本批 `run.json` 的 `capturedAt`（`aggregate::base_date_of`，不变量 4）。
/// 深圳那批是 2026-12-05 抓的，目录里有更新时间晚于基准日的条目，`lagDays` 会算成负数：
/// 详情页原本会印「距上次更新 -13 天」。读者没法把这句话理解成任何东西——
/// 「-13 天没更新」不是汉语。负数不是「刚更新」，是「更新时间比本批基准日还晚」，
/// 必须这么写出来，而不是抹成 0。
fn lag_phrase(lag: i64) -> String {
    if lag >= 0 {
        format!("距上次更新 {lag} 天")
    } else {
        format!("更新时间晚于本批基准日（差 {} 天），滞后天数算不出来", -lag)
    }
}

/// 时效性那一格。拿不到上次更新时间时印 `—`，不是 `-1 天`，也不是 `0 天`。
///
/// 原来写的是 `unwrap_or(-1)`：读者看到「距上次更新 -1 天」，第一反应是页面
/// 算错了，而不是「这条没有时间字段」。同一句话在榜单行里是**做对了**的
/// （`board.rs` 里 `if let Some(lag) = e.lag_days { parts.push(...) }`），
/// 详情页漏了这一步——同一件事两处实现，只改一处就是第二把尺子（D57 同类）。
fn lag_text(lag: Option<i64>) -> String {
    match lag {
        Some(d) => lag_phrase(d),
        None => "距上次更新：—（没有可用更新时间）".to_string(),
    }
}

/// 停更理由里那句。**不许说「停更了，距上次更新 0 天」**——自相矛盾。
///
/// `unwrap_or(0)` 会把「不知道多久没更新」印成「刚刚更新过」，而这句话前面
/// 紧跟着「平台标了停更」。一句自相矛盾的话比不写更糟：读者要么以为数据错了，
/// 要么以为「停更」判错了，两种结论都不对。
fn stopped_reason(lag: Option<i64>) -> String {
    match lag {
        Some(d) => format!("平台标了停更，{}", lag_phrase(d)),
        None => "平台标了停更（没有可用更新时间，说不出停了多久）".to_string(),
    }
}

/// 可访问性那一格的结论：`hasPreview=1` 但一行样例都没有，只能叫「仅表头」。
///
/// `has_preview` 是**平台的话**（「我有样例接口」），`sample_rows` 是**实际拿到的**。
/// 两者不一致时以实际为准：接口给了、里面是空的，读者拿到的就是一张表头。
fn access_text(has_preview: i64, sample_rows: usize) -> String {
    match (has_preview == 1, sample_rows) {
        (true, 0) => "仅表头".to_string(),
        (true, _) => "可预览".to_string(),
        (false, _) => "无样例".to_string(),
    }
}

/// 可访问性的注解：跟着结论走，别让「表头与样例可直接读取」贴在只有表头的行上。
fn access_note(has_preview: i64, sample_rows: usize) -> String {
    match (has_preview == 1, sample_rows) {
        (true, 0) => "平台给了预览接口，但里面没有数据行".to_string(),
        (true, _) => "表头与样例可直接读取".to_string(),
        (false, _) => "平台没有提供样例接口".to_string(),
    }
}

pub(crate) fn proof_view(data: Data, id: &str, route: RwSignal<Route>) -> impl IntoView {
    let Some(r) = data.datasets.iter().find(|r| r.id == id).cloned() else {
        return view! { <section class="panel"><h2>"找不到这份证明"</h2></section> }.into_any();
    };
    let Some(p) = r.proof.clone() else {
        // 数字不写死：证明覆盖面是随跑批变的，写死一个「前 100」就是下一条要分叉的口径。
        let done = data.summary.proof_count;
        return view! {
            <section class="panel"><h2>"这条没有证明"</h2>
            <p class="hint">{format!(
                "证明覆盖榜上能证的 {done} 条：这条要么排在覆盖范围之外，要么平台只给了表头、没有数据行——没有可证的命题。"
            )}</p></section>
        }
        .into_any();
    };
    // 这里只放格式示意，不放可执行代码：页面拿不到真实定理片段，
    // 编一条 `= 0` 出来反而会让懂行的人怀疑整份证明是假的。
    // 真实定理在 TopProofs.lean 里，下载入口就在下面。
    let theorem = format!(
        "-- 每条定理长这样（本数据集共 {} 条，真实内容见下方 TopProofs.lean）：\n\
         --\n\
         --   theorem empty_col_37 : countEmpty rows 37 = 2 := by decide\n\
         --\n\
         -- rows 是这份数据的样例矩阵，1 表示空值；\n\
         -- 等号右边是内核要验的结论，改一位数字就报错。",
        p.cols
    );
    // 证明页的读者多半是从报告或群里直接点进来的，必须能一步回到判定现场。
    let back_id = r.id.clone();
    let xref_id = r.id.clone();
    let report_href = r.report_path();
    view! {
        <nav class="crumb" aria-label="面包屑">
            <a href="#/" on:click=move |_| route.set(Route::List)>"数据集目录"</a>" / "
            <a href=format!("#/detail/{}", urlencoding(&back_id))
               on:click=move |_| route.set(Route::Detail(back_id.clone()))>"详情"</a>" / 证明"
        </nav>
        <h1 class="detail-title">{r.name.clone()}</h1>
        <div class="pass-card">
            <div class="stamp">"PASS"</div>
            <div><b>"Lean 4 内核已复核"</b><p class="hint">"报告的每个计数都由定理证明器独立校验：改一个数字，内核立即报错。"</p></div>
        </div>
        <nav class="xrefs" aria-label="相关材料">
            <a class="btn" href=format!("#/detail/{}", urlencoding(&xref_id))
               on:click=move |_| route.set(Route::Detail(xref_id.clone()))>"← 返回详情"</a>
            {r.report.then(|| view! {
                <a class="btn" href=report_href.clone() target="_blank" rel="noopener">"新标签看报告（.md）"</a>
                <a class="btn" href=report_href.clone() download>"下载报告（.md 纯文本）"</a>
            })}
        </nav>
        <section class="panel">
            <h2>"内核复核明细"</h2>
            <table class="kv">
                <tr><th>"目录序号"</th><td>{format!("第 {} 条", p.index + 1)}</td></tr>
                <tr><th>"样例规模"</th><td>{format!("{} 行 × {} 列", p.rows, p.cols)}</td></tr>
                <tr><th>"定理数量"</th><td>{format!("{} 条", p.cols)}</td></tr>
                <tr><th>"快照 SHA-256"</th><td>{p.sha256.clone()}</td></tr>
                <tr><th>"数据来源"</th><td>{p.source.clone().unwrap_or_else(|| "live".into())}</td></tr>
                <tr><th>"校验命令"</th><td>"lean TopProofs.lean"</td></tr>
            </table>
            <p><a class="btn" href="TopProofs.lean" download>"下载 TopProofs.lean"</a></p>
            <pre class="code" tabindex="0" role="region" aria-label="定理示例">{theorem}</pre>
            <p class="hint">"每一行是一条真实样例记录，1 表示空值；定理断言「第 N 列恰好有 K 条空值」，由 by decide 交给内核穷举。"</p>
        </section>
    }.into_any()
}

/// 「声明从哪来」的徽标内容。
pub(crate) struct SourceBadge {
    pub label: String,
    pub note: &'static str,
    /// 对照是不是独立的（声明与实际不同源）。`sample-header` 是重言式，标警示色。
    pub independent: bool,
}

/// 把产物里的 `declaredSource` 翻成一句能看的话。
///
/// 为什么要在页面上说这件事：`schema-count` / `schema-field-set` /
/// `schema-naming-only` 三条规则的 0 命中，只有在「声明」独立于「实际」时才有意义。
/// hzdata 详情接口不返回字段清单，默认只能拿样例表头当声明——那时三条规则恒为 0，
/// 页面照样显示「字段一致」。产物里已经记了 `declaredSource`，页面不说，
/// 等于把重言式当结论。
///
/// 没有这个字段（旧冻结产物，含当前 `web/data.json`）就返回 `None`，页面什么都不显示：
/// 宁可不说，也不默认成「声明独立」——猜错一次就是替平台作保。
pub(crate) fn source_badge(declared_source: Option<&str>) -> Option<SourceBadge> {
    let src = declared_source?;
    Some(match src {
        "catalog-csv" => SourceBadge {
            label: "声明来源：外部目录 CSV".to_string(),
            note: "对照成立：声明来自平台导出的字段清单，实际来自样例表头，两者不同源。",
            independent: true,
        },
        "detail" => SourceBadge {
            label: "声明来源：详情接口".to_string(),
            note: "对照成立：声明来自详情接口的字段定义，实际来自样例表头。",
            independent: true,
        },
        "sample-header" => SourceBadge {
            label: "声明来源：样例表头（同源）".to_string(),
            note: "对照是重言式：声明与实际取自同一份表头，「字段一致」不代表字段真的对——\
                   这三条 schema 规则的 0 命中不算结论。",
            independent: false,
        },
        other => SourceBadge {
            label: format!("声明来源：{other}（页面不认识这个值）"),
            note: "产物出现了页面没定义的来源取值，别据此判断对照是否成立；先对齐取值。",
            independent: false,
        },
    })
}

#[cfg(test)]
mod source_badge_tests {
    use super::*;

    fn frozen() -> Data {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/data.json");
        let raw = std::fs::read(&path).expect("仓库里应当有冻结的 web/data.json");
        serde_json::from_slice(&raw).expect("冻结快照必须能被前端模型直接读")
    }

    /// 当前冻结产物没有 `declaredSource`：页面不许崩，也不许自己编一个来源。
    #[test]
    fn frozen_data_json_shows_no_badge() {
        let d = frozen();
        assert!(!d.datasets.is_empty(), "空榜会让这条断言变成空转");
        let with_field = d
            .datasets
            .iter()
            .filter(|r| r.declared_source.is_some())
            .count();
        assert_eq!(
            with_field, 0,
            "冻结产物里出现 declaredSource 了，徽标文案要跟着核"
        );
        for r in &d.datasets {
            assert!(source_badge(r.declared_source.as_deref()).is_none());
        }
    }

    #[test]
    fn independent_sources_are_marked_ok() {
        for src in ["catalog-csv", "detail"] {
            let b = source_badge(Some(src)).unwrap();
            assert!(b.independent, "{src} 应当算独立对照");
            assert!(b.note.contains("对照成立"), "{src}: {}", b.note);
        }
    }

    /// 同源必须标警示色，而且话说清楚「0 命中不算结论」——
    /// 这是整个项目最容易被读成「字段全对」的地方。
    #[test]
    fn sample_header_is_flagged_as_tautology() {
        let b = source_badge(Some("sample-header")).unwrap();
        assert!(!b.independent, "同源不能标成 ok");
        assert!(b.note.contains("重言式"), "{}", b.note);
        assert!(b.note.contains("不算结论"), "{}", b.note);
    }

    /// 页面没定义过的取值：指出来，不猜成任何一种已知来源。
    #[test]
    fn unknown_source_is_named_not_guessed() {
        let b = source_badge(Some("sample-headers")).unwrap();
        assert!(!b.independent);
        assert!(b.label.contains("sample-headers"), "{}", b.label);
        assert!(b.label.contains("不认识"), "{}", b.label);
    }

    /// 徽标不许说让人放心的话：它出现的前提就是「这条对照可能有诈」。
    #[test]
    fn badge_never_promises_everything_is_fine() {
        for src in ["catalog-csv", "detail", "sample-header", "whatever"] {
            let b = source_badge(Some(src)).unwrap();
            for bad in ["一切正常", "无异常", "可以放心", "完全没有问题"] {
                assert!(!b.note.contains(bad), "{src} 的文案说了「{bad}」");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 老产物没有版本字段，页面必须照 v1 算（那时只有 v1）。
    #[test]
    fn unversioned_seal_is_computed_as_v1() {
        assert_eq!(seal_algo_error(None), None);
        assert_eq!(seal_algo_error(Some("v1")), None);
    }

    /// 认不出的版本不重算，并说清「请用 CLI」——不把「没算」装成「算过」。
    #[test]
    fn unknown_seal_version_refuses_instead_of_guessing() {
        let msg = seal_algo_error(Some("v2")).expect("必须拒绝");
        assert!(msg.contains("v2"), "要点名版本：{msg}");
        assert!(msg.contains("verify-evidence"), "要给出下一步：{msg}");
    }

    /// 没有样例行就没有「非空比例」——不许印 100.0%。
    ///
    /// 素材是深圳那批的典型行：`sampleRows: 0`、`emptyRate: 0.0`（缺省），
    /// `fill_pct()` 于是返回 100.0。修之前详情页写的是：
    /// 「完整性 100.0%」+「非空比例 · 样例 0 行 × 0 列」+「一致性 无样例」。
    #[test]
    fn completeness_is_not_a_full_marks_when_there_are_no_sample_rows() {
        let t = completeness_text(0, 100.0);
        assert!(!t.contains("100"), "没有样例时不许出现满分：{t}");
        assert!(t.starts_with("—"), "要印破折号：{t}");
        assert!(t.contains("不评"), "要说清为什么不给分：{t}");

        // 真的拿到样例行时照实印数，包括 100.0%。
        assert_eq!(completeness_text(5, 100.0), "100.0%");
        assert_eq!(completeness_text(5, 62.5), "62.5%");
    }

    /// 拿不到更新时间时说「没有」——`-1 天` 会被读成「页面算错了」。
    #[test]
    fn missing_update_time_says_so_instead_of_minus_one() {
        assert_eq!(lag_text(Some(35)), "距上次更新 35 天");
        let none = lag_text(None);
        assert!(!none.contains("-1"), "别印 -1 天：{none}");
        assert!(none.contains("没有可用更新时间"), "{none}");
    }

    /// 负数滞后是真实数据，不是异常：基准日 2026-11-14，深圳批 2026-12-05 抓，
    /// 221 条更新时间晚于基准日。这类行的每日详情原本印「距上次更新 -13 天」。
    #[test]
    fn negative_lag_is_explained_not_printed_as_a_minus_number() {
        let t = lag_text(Some(-13));
        assert!(!t.contains("-13 天"), "别印「-13 天」：{t}");
        assert!(t.contains("晚于本批基准日"), "{t}");
        assert!(t.contains("13 天"), "要说清差了多少：{t}");

        // 停更那句话同样不许出现负数。
        let s = stopped_reason(Some(-3));
        assert!(!s.contains("-3"), "{s}");
        assert!(s.contains("晚于本批基准日"), "{s}");
    }

    /// 「停更了，距上次更新 0 天」是自相矛盾的一句话，两个出口都要堵住。
    #[test]
    fn stopped_reason_never_contradicts_itself() {
        assert_eq!(stopped_reason(Some(120)), "平台标了停更，距上次更新 120 天");
        let none = stopped_reason(None);
        assert!(
            !none.contains("0 天"),
            "不知道停了多久，就不许印 0 天：{none}"
        );
        assert!(none.contains("说不出停了多久"), "{none}");
    }

    /// 平台说「有预览接口」不等于「拿到了数据行」：只有表头就只能叫「仅表头」。
    #[test]
    fn preview_flag_without_rows_is_called_header_only() {
        assert_eq!(access_text(1, 0), "仅表头");
        assert!(access_note(1, 0).contains("没有数据行"), "注释要跟上结论");

        assert_eq!(access_text(1, 5), "可预览");
        assert_eq!(access_note(1, 5), "表头与样例可直接读取");

        assert_eq!(access_text(0, 0), "无样例");
        assert!(access_note(0, 0).contains("没有提供样例"));
    }
}
