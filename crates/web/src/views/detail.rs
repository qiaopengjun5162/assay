//! 详情页、证明索引与证明页，含浏览器内复核按钮。

use crate::format::num::{pct, pct_or_dash};
use crate::model::{Data, Row};
use crate::platform::clipboard::CopyError;
use crate::shell::{fmt_num, pager_nav, row_view, scroll_to_evidence, urlencoding, Route};
use crate::state::anchors::{self, Section};
use crate::ui::breadcrumb::Breadcrumb;
use crate::ui::copy::{dashboard, detail as text, detail_schema};
use crate::ui::table;
use crate::ui::verdict;
use crate::verify::{
    verify_command, Step, VerifyFailure, BADGE_MATCH, BADGE_MISMATCH, BTN_IDLE, BTN_RUNNING,
};
use crate::views::detail_evidence;
use crate::views::detail_explain;
use crate::views::detail_live::LiveCheck;
use crate::views::detail_schema::SchemaCompare;
use crate::views::proof::Theorem;
use crate::views::proof_links::TheoremJumps;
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
        <Breadcrumb route=route />
        <h1 class="detail-title">{text::PROOFS_TITLE}</h1>
        <p class="lede">
            {text::PROOFS_LEDE_PRE}{fmt_num(count as u64)}{text::PROOFS_LEDE_MID}
            {text::PROOFS_LEDE_NEXT}
        </p>
        <p class="hint">
            {text::PROOFS_NOTE}
        </p>
        <p class="verify"><a class="btn" href="#/">{dashboard::BACK_CATALOG}</a></p>
        {move || {
            let cur = table::clamp_page(page.get(), count);
            let (_, here) = table::slice(&proven, cur);
            let rows = here
                .iter()
                .map(|(i, r)| row_view(*i, r.clone(), route, ""))
                .collect_view();
            view! {
                <section class="board" id="board">{rows}</section>
                {pager_nav(count, cur, page, "board", text::PROOFS_PAGER, "pp")}
            }
        }}
    }
    .into_any()
}

/// 一张维度卡：名字、国标条款、这一维的结论、注解，以及可点的核对入口
/// （href、链接文字、读屏标签）。
///
/// 四项字符串各是各的用途，拆成结构体只是把 `view!` 里的位次再抄一遍；
/// 最后一项收 `Option` 是因为准确没有依据可点（不变量 6）。
type DimCard = (
    &'static str,
    &'static str,
    String,
    String,
    Option<(String, &'static str, String)>,
);

pub(crate) fn detail_view(data: Data, id: &str, route: RwSignal<Route>) -> impl IntoView {
    let Some(r) = data.datasets.iter().find(|r| r.id == id).cloned() else {
        // 找不到也要留面包屑与回头路：这一条通常是「链接来自另一份 data.json」或
        // 手改了地址栏，把人困在一句死胡同的错误信息上没有任何帮助。
        return view! {
            <Breadcrumb route=route />
            <section class="panel">
                <h2>{text::NOT_FOUND}</h2>
                <p class="hint">{text::NOT_FOUND_HINT}</p>
                <p class="verify"><a class="btn" href="#/">{dashboard::BACK_CATALOG}</a></p>
            </section>
        }
        .into_any();
    };
    let id_for_proof = r.id.clone();
    let bad = r.declared_cols != r.sample_cols || r.all_empty_cols > 0 || r.stopped;
    // 「什么都没测到」是第三种结论，不是「基本可用」。
    //
    // `bad` 全是「出了问题」的判据，一个问题都没发现时它给「基本可用」——
    // 但「没发现问题」有两种：**查过了没问题** 和 **压根没有可查的东西**。
    // 平台既不给字段清单、也不给样例行时（另一批 2,781 条里这类占大多数），
    // 两条判据都取不到值，`bad` 自然是假，于是页面给出一句「基本可用」——
    // 这是整页最容易被引用的一句话，而它一分证据都没有。
    let unmeasured = r.declared_cols == 0 && r.sample_rows == 0;
    let verdict = if bad {
        verdict::DEVIATES
    } else if unmeasured {
        verdict::NOT_MEASURED
    } else {
        verdict::CONFORMS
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
        reasons.push(text::reason_cols(r.declared_cols, r.sample_cols));
    }
    if r.all_empty_cols > 0 {
        reasons.push(text::reason_all_empty(r.all_empty_cols as u64));
    }
    if r.stopped {
        reasons.push(stopped_reason(r.lag_days));
    }
    if !bad && unmeasured {
        reasons.push(text::REASON_NO_BASIS.to_string());
    }
    let why = reasons.join("；");
    // 五张带证据入口的卡 + 准确性：它是唯一没有权威源可比的一维，所以只有它
    // 没有「核对依据」可点——给它挂一条也点不出东西的链接，比不挂更误导。
    let dims = vec![
        (
            text::DIM_NORMATIVE,
            "GB/T 36344 0101",
            if r.desc_len >= crate::constants::DESC_MIN {
                text::DIM_DESC_OK
            } else {
                text::DIM_DESC_SHORT
            }
            .to_string(),
            text::dim_desc_len(r.desc_len),
            Some(Section::Evidence),
        ),
        (
            text::DIM_COMPLETE,
            "GB/T 36344 02",
            completeness_text(r.sample_rows, r.fill_pct()),
            text::dim_non_empty(r.sample_rows, r.sample_cols),
            Some(Section::Mismatch),
        ),
        (
            text::DIM_CONSISTENT,
            "GB/T 36344 04",
            r.schema_kind.clone(),
            text::dim_col_pair(r.declared_cols, r.sample_cols),
            Some(Section::Mismatch),
        ),
        (
            text::DIM_TIMELY,
            "GB/T 36344 05",
            r.cycle_label(),
            lag_text(r.lag_days),
            Some(Section::Evidence),
        ),
        (
            text::DIM_REACHABLE,
            "GB/T 36344 06",
            access_text(r.has_preview, r.sample_rows),
            access_note(r.has_preview, r.sample_rows),
            Some(Section::Evidence),
        ),
        (
            text::DIM_ACCURATE,
            "GB/T 36344 03",
            text::DIM_NOT_GRADED.to_string(),
            text::DIM_NO_AUTHORITY.to_string(),
            None,
        ),
    ];
    let explain = r.explain.clone();
    let evidence = r.evidence.clone();
    let sample_rows = r.sample_rows;
    let update_time = r.update_time.clone();
    let proof = r.proof.clone();
    let report = r.report;
    let source = source_badge(r.declared_source.as_deref());
    // 实时核验要问「这一批来自哪个平台」，而平台名只在批次层的 `Data::source` 上。
    let batch_source = data.source.clone();
    // 实时面板要印两个基准日（实时：点击当天；存证：这一批的批次日）。先克隆出来，
    // `data` 随后会被下面那些 `move ||` 闭包拿走。
    let batch_date = data.generated_at.clone();

    let report_href = r.report_path();

    // 体检时间印的是**批次日**，不印今天（不变量 4：基准日取自本批 run.json）。
    // 印打开这一页的时间，隔一天再看同一页就会声称换了一天做的体检。
    let checked_at = crate::format::date::batch_date(Some(data.generated_at.as_str())).to_string();
    // 证明覆盖面：没有定理的那几条要拿它说清「排在覆盖范围之外还是确实无命题」。
    let proof_cover = data.summary.proof_count;

    // 原始响应：文件名与字节数都从证据里取，顺序就是证据清单的顺序（detail 在前）。
    // 清单只有两个文件（`recompute` 也这么认），多出来的按 preview 记字节数即可。
    let raw_files: Vec<(String, usize)> = evidence.as_ref().map_or_else(Vec::new, |e| {
        e.files
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let bytes = if i == 0 {
                    e.detail_bytes
                } else {
                    e.preview_bytes
                };
                (f.clone(), bytes)
            })
            .collect()
    });
    let raw_none = raw_files.is_empty();

    // `?s=<段落>`：从别处发来的链接直接落到那一段。
    // 放在找到这一条之后：找不到的那条没有段落可滚。
    //
    // 没带 `?s=` 时把焦点落在第一段结论上。路由切换之后焦点留在 `<body>`，用键盘的
    // 人得 Shift+Tab 从文档末尾反着走几十跳才够到返回链接——眼前的页面换了，焦点
    // 还停在旧位置。落点是现渲染的，所以走 `focus_by_id_after_tick`（等一帧、不滚动）；
    // 带 `?s=` 时已经落在指定段上，不再抢。
    if !anchors::jump_from_address_bar() {
        crate::platform::focus::focus_by_id_after_tick(Section::Verdict.id());
    }

    // 七个章节直链。先算成拥有所有权的 `String` 再进 `view!`：`id` 是借来的
    // 参数，而视图里的闭包要 `'static`。
    let link_verdict = Section::Verdict.href(id);
    let link_dims = Section::Dims.href(id);
    let link_explain = Section::Explain.href(id);
    // 声明字段与实际列这一段的直链由 `SchemaCompare` 自己的标题带着（它与本段
    // 同一个 id），这里不重复算一份。
    let link_evidence = Section::Evidence.href(id);
    let link_proof = Section::Proof.href(id);
    let link_raw = Section::Raw.href(id);
    // 维度卡上的证据入口同样先把 href 算出来（见上一条理由）。
    let dims: Vec<DimCard> = dims
        .into_iter()
        .map(|(n, std, v, note, sec)| {
            (
                n,
                std,
                v,
                note,
                sec.map(|s| {
                    (
                        s.href(id),
                        text::DIM_EVIDENCE,
                        text::dim_evidence(s.label()),
                    )
                }),
            )
        })
        .collect();

    view! {
        <Breadcrumb route=route />
        // ① 结论。抬头与结论卡同在一段：名称、部门、结论句、体检时间、证据入口。
        // 首屏必须同时给出「结论是什么」和「去哪验」，只给结论就是一句没人能核的话。
        <section class="dsec" id=Section::Verdict.id() tabindex="-1">
            <h1 class="detail-title">
                {r.name.clone()}
                <a class="sec-link" href=link_verdict
                   aria-label=detail_schema::section_link_label(Section::Verdict.label())
                   title=detail_schema::SECTION_LINK_TITLE>"#"</a>
            </h1>
            <div class="meta-chips">
                <a class="chip" href=format!("#/?dept={}", urlencoding(&r.dept))
                   title=text::DEPT_LINK_TITLE>{r.dept.clone()}</a>
                <span class="chip">{r.open_type.clone().unwrap_or_default()}</span>
                <span class="chip" title=text::CHIP_SCORE_TITLE>{text::CHIP_SCORE} {format!("{:.1}", r.score)}</span>
                <span class="chip" title=text::CHIP_CHECKED_TITLE>{text::CHIP_CHECKED_PRE} {checked_at}</span>
                {r.update_time.clone().map(|t| view! { <span class="chip">{text::CHIP_UPDATED_PRE} {t}</span> })}
                {r.overdue.then(|| view! { <span class="chip bad">{text::CHIP_OVERDUE}</span> })}
                {r.proof.is_some().then(|| view! { <span class="chip ok">{text::CHIP_PROVEN}</span> })}
                {report.then(|| view! { <span class="chip ok">{text::CHIP_REPORT}</span> })}
            </div>
            <div class=verdict_class>
                <b>{verdict}</b>
                {(!why.is_empty()).then(|| view! { <span>"：" {why.clone()}</span> })}
                // 存证轨的徽标：这一段的数字都落过盘、算过哈希。它与下面实时面板的
                // 「实时·未存证」是一对——两条轨各带各的，读者才分得清哪句能拿去复核。
                <span class="chip ok">{verdict::STORED_BADGE}</span>
                <span class="verdict-scope">{verdict::SCOPE_NOTE}</span>
                <p class="hint">{verdict::STORED_NOTE}</p>
                <p class="verify">
                    <button class="btn btn-primary" on:click=move |_| scroll_to_evidence()>{verdict::EVIDENCE_ACTION}</button>
                    <ShareLinkButton />
                    {report.then(|| view! {
                        <a class="btn" href=report_href.clone() target="_blank" rel="noopener">{text::CHIP_REPORT_OPEN}</a>
                        <a class="btn" href=report_href.clone() download>{text::CHIP_REPORT_DL}</a>
                    })}
                </p>
            </div>
            // 实时核验挂在结论段里（不新开第八段）：首屏就该能回答「现在还一样吗」。
            <LiveCheck row=r.clone() batch_source=batch_source captured_at=batch_date />
        </section>

        // ② 六维。结论的「为什么」在这里，五张有依据的卡各自带一条核对入口：
        // 读完结论伸手就能点到凭据，不必先往下滚一遍再找回来。
        <section class="dsec" id=Section::Dims.id() tabindex="-1">
            <h2 class="section">
                {text::DIMS_TITLE}
                <a class="sec-link" href=link_dims
                   aria-label=detail_schema::section_link_label(Section::Dims.label())
                   title=detail_schema::SECTION_LINK_TITLE>"#"</a>
            </h2>
            <section class="dims">
                {dims.into_iter().map(|(n, std, v, note, ev)| {
                    let na = n == text::DIM_ACCURATE;
                    view! {
                        <div class=format!("dim{}", if na { " na" } else { "" })>
                            // 国标条款号收进悬停：普通读者看「规范性/完整性」就够，
                            // 要对着国标核查的人把鼠标放上去就能拿到编号。
                            <h3 title=text::dim_title(std)>{n}</h3>
                            <p class="verdict-inline">{v}</p>
                            <p class="hint">{note}</p>
                            {ev.map(|(href, label, aria)| view! {
                                <a class="dim-ev" href=href title=aria.clone() aria-label=aria>{label}</a>
                            })}
                        </div>
                    }
                }).collect_view()}
            </section>
        </section>

        // ③ 解读。模型生成的一段话，接在结论后面、凭据前面：它是「为什么」的
        // 散文版，但一个字都不算凭据，所以标注必须跟着走。
        <section class="panel" id=Section::Explain.id() tabindex="-1">
            <h2>
                {detail_explain::SECTION_TITLE}
                <a class="sec-link" href=link_explain
                   aria-label=detail_schema::section_link_label(Section::Explain.label())
                   title=detail_schema::SECTION_LINK_TITLE>"#"</a>
                {explain.as_ref().map(|e| view! {
                    <span class=format!("chip {}", if e.status == "pass" { "ok" } else { "warn" })>
                        {if e.status == "pass" { text::EXPLAIN_CHECKED } else { text::EXPLAIN_FAILED }}
                    </span>
                })}
            </h2>
            {explain.as_ref().map(|e| view! {
                <p class="explain">{e.text.clone()}</p>
            }).unwrap_or_else(|| view! {
                <p class="explain">{detail_explain::NO_EXPLAIN.to_string()}</p>
            })}
            <p class="hint">{detail_explain::DISCLAIMER}</p>
        </section>

        // ④ 声明字段与实际列。凭据从这一层开始：先说声明从哪来（同源的对照是
        // 重言式），再逐列摆对不上的地方。没有依据时也照样出这一节——「一条都比
        // 不了」本身就是结论。
        <section class="dsec" id=Section::Mismatch.id() tabindex="-1">
            {source.map(|b| view! {
                <p class="hint" id="declared-source">
                    <span class=format!("chip {}", if b.independent { "ok" } else { "warn" })>{b.label}</span>
                    " " {b.note}
                </p>
            })}
            <SchemaCompare row=r.clone() />
            <p class="hint">{text::MISMATCH_PREFIX_ONLY}</p>
        </section>

        // ⑤ 证据包：抓取时间线、哈希、浏览器内重算。
        {evidence.map(|e| view! {
            <section class="panel" id=Section::Evidence.id() tabindex="-1">
                <h2>
                    {text::EVIDENCE_TITLE}
                    <a class="sec-link" href=link_evidence
                       aria-label=detail_schema::section_link_label(Section::Evidence.label())
                       title=detail_schema::SECTION_LINK_TITLE>"#"</a>
                </h2>
                <p class="hint">{text::EVIDENCE_HINT}</p>
                <detail_evidence::EvidenceTimeline evidence=e.clone() sample_rows=sample_rows update_time=update_time.clone() />
                <h3>{text::VERIFY_TITLE}</h3>
                <p class="hint">
                    {text::VERIFY_BODY}
                </p>
                {{
                    // 页头地址 = origin + pathname。命令要复制到评委自己的电脑上跑，
                    // 相对路径 `evidence/...` 会 curl 报 Could not resolve host，
                    // 开着代理时更糟——会拿到一张错误页假装成功。补成绝对 URL。
                    let loc = crate::shell::window().map(|w| w.location());
                    let base = loc
                        .as_ref()
                        .and_then(|l| l.origin().ok().zip(l.pathname().ok()))
                        .map(|(o, p)| format!("{o}{p}"))
                        .unwrap_or_default();
                    let cmd = verify_command(&base, &e.files);
                    // 命令同时交给按钮：重算失败时面板里的「复制命令」与下面的
                    // `CopyButton` 是同一串字符，不能各拼一份。
                    let for_button = cmd.clone();
                    view! {
                        <VerifyButton sha256=e.sha256.clone() files=e.files.clone()
                                      seal_algo=e.seal_algo.clone() cmd=for_button />
                        {(!cmd.is_empty()).then(|| view! {
                            <pre class="mono-block" tabindex="0" role="region" aria-label=text::VERIFY_CMD_LABEL>{cmd.clone()}</pre>
                            <p class="verify"><CopyButton text=cmd.clone() /></p>
                            <p class="hint">{text::VERIFY_SHASUM}</p>
                        })}
                    }
                }}
            </section>
        })}

        // ⑥ 证明：凭据的机器可核部分。定理列表按需取原文，取不到就明说，
        // 上一行的证明详情入口不依赖它。
        //
        // 段本身无条件渲染：七段的顺序是信息架构（`Section::ALL`、`verify-ui`
        // 与 `every_section_id_appears_exactly_once_and_takes_focus` 都按固定七段判），
        // 没有定理时整段消失，`#/detail/<id>?s=d-proof` 与键盘锚点就跳空。
        // 覆盖不到的少数几条讲清为什么，不摆一个空段、也不摆一个假 PASS。
        {match proof {
            Some(p) => {
                let pid = id_for_proof.clone();
                let index = p.index;
                view! {
                    <section class="panel" id=Section::Proof.id() tabindex="-1">
                        <h2>
                            {text::PROOF_TITLE}
                            <a class="sec-link" href=link_proof
                               aria-label=detail_schema::section_link_label(Section::Proof.label())
                               title=detail_schema::SECTION_LINK_TITLE>"#"</a>
                            <span class="chip ok">"PASS"</span>
                        </h2>
                        <p>{text::proof_body(p.rows, p.cols)}</p>
                        <p class="hint">{text::PROOF_SHA_PRE}{p.sha256.clone()}</p>
                        <p class="verify">
                            <a class="btn" href=format!("#/proof/{}", urlencoding(&pid))
                               on:click=move |_| route.set(Route::Proof(pid.clone()))>{text::PROOF_LINK}</a>
                        </p>
                        <h3>{text::PROOF_THEOREMS_TITLE}</h3>
                        <p class="hint">{text::PROOF_THEOREMS_HINT}</p>
                        <ProofTheorems dataset=id_for_proof.clone() index=index />
                    </section>
                }
                .into_any()
            }
            None => view! {
                <section class="panel" id=Section::Proof.id() tabindex="-1">
                    <h2>
                        {text::PROOF_TITLE}
                        <a class="sec-link" href=link_proof
                           aria-label=detail_schema::section_link_label(Section::Proof.label())
                           title=detail_schema::SECTION_LINK_TITLE>"#"</a>
                    </h2>
                    <p class="hint">{text::no_proof_hint(proof_cover)}</p>
                </section>
            }
            .into_any(),
        }}

        // ⑦ 原始响应。全页最底层：哈希算的就是这两份字节，下载走静态文件。
        <section class="panel" id=Section::Raw.id() tabindex="-1">
            <h2>
                {text::RAW_TITLE}
                <a class="sec-link" href=link_raw
                   aria-label=detail_schema::section_link_label(Section::Raw.label())
                   title=detail_schema::SECTION_LINK_TITLE>"#"</a>
            </h2>
            <p class="hint">{text::RAW_HINT}</p>
            {raw_none.then(|| view! { <p class="hint">{text::RAW_NONE}</p> })}
            {(!raw_none).then(|| view! {
                <ul class="raw-files">
                    {raw_files.into_iter().map(|(path, bytes)| {
                        // 文件名取路径末段：整串 `evidence/<id>/detail.json` 在窄屏
                        // 会折成三行，而末段正好是「detail.json / preview.json」。
                        let name = path.rsplit('/').next().unwrap_or(&path).to_string();
                        view! {
                            <li>
                                <a class="raw-file" href=path.clone() download title=path.clone()>{name}</a>
                                <span class="mono-sm">{fmt_num(bytes as u64)}{text::RAW_SIZE}</span>
                            </li>
                        }
                    }).collect_view()}
                </ul>
            })}
            <p class="hint">{text::RAW_NOTE}</p>
        </section>
    }.into_any()
}

/// 浏览器内复核：把两个原始文件取回来，在本地算 SHA-256，和索引里的值逐字符对照。
///
/// 等于把 `assay verify-evidence` 跑在页面里——评委不用装 Rust、不用开终端，
/// 只用看页面自己的结果。取值必须走原始字节（`binary()`），转成文本再算会漂。
///
/// 失败不显示一句「失败」：`VerifyFailure` 分成找不到文件 / 读不到字节 / 哈希不同 /
/// 剪贴板不可用四类，各带步骤名、文件名与一条能当场照做的下一步。
/// 面板同时给**两条路**——幂等重试（可重复点，不发写请求）与手动复制命令；
/// 复制走 `platform::clipboard`，本组件不摸 `navigator`。
#[component]
fn VerifyButton(
    sha256: String,
    files: Vec<String>,
    seal_algo: Option<String>,
    cmd: String,
) -> impl IntoView {
    let state = RwSignal::new(State::Idle);
    let copy_failed = RwSignal::new(None::<VerifyFailure>);
    let copied = RwSignal::new(false);
    let expected = sha256.clone();
    let files = std::sync::Arc::new(files);

    // `Callback` 而不是闭包：主按钮与面板里的「重试」要挂同一份逻辑，
    // 闭包在渲染闭包里被 move 一次就没了。
    let run: Callback<()> = Callback::new(move |_| {
        let files = files.clone();
        let expected = expected.clone();
        // 页面只实现了 v1 的字节序。别的版本不猜：猜错会让一份新产物显示「一致」，
        // 而它其实是用另一版输入顺序算的。
        if let Some(msg) = seal_algo_error(seal_algo.as_deref()) {
            state.set(State::Failed(VerifyFailure::unreadable(
                Step::Detail,
                Step::Detail.file_name(),
                msg,
            )));
            return;
        }
        state.set(State::Running);
        leptos::task::spawn_local(async move {
            state.set(match recompute(&files).await {
                Ok(d) if d == expected => State::Ok(d),
                Ok(d) => State::Failed(VerifyFailure::mismatch(&expected, &d)),
                Err(e) => State::Failed(e),
            });
        });
    });

    let copy_cmd: Callback<()> = {
        let cmd = cmd.clone();
        Callback::new(move |_| {
            let cmd = cmd.clone();
            leptos::task::spawn_local(async move {
                match crate::platform::clipboard::write_text(&cmd).await {
                    Ok(()) => {
                        copied.set(true);
                        copy_failed.set(None);
                    }
                    Err(e) => {
                        copied.set(false);
                        copy_failed.set(Some(VerifyFailure::clipboard(e)));
                    }
                }
            });
        })
    };

    view! {
        <p class="verify">
            <button class="btn" on:click=move |_| run.run(()) disabled=move || state.get() == State::Running>
                {move || if state.get() == State::Running { BTN_RUNNING } else { BTN_IDLE }}
            </button>
            {move || match state.get() {
                State::Idle => view! { <span class="hint">{text::VERIFY_IDLE}</span> }.into_any(),
                State::Running => view! { <span class="hint">{text::VERIFY_RUNNING}</span> }.into_any(),
                State::Ok(d) => view! {
                    <span class="chip ok">{BADGE_MATCH}</span>
                    <span class="mono-sm">{d}</span>
                }.into_any(),
                // 失败面板挂在 `<p>` 外面（`<p>` 装不了 `<div>`），这里只留位置。
                State::Failed(_) => ().into_any(),
            }}
        </p>
        {move || match state.get() {
            State::Failed(f) => Some(failure_panel(f, run, copy_cmd, copied, copy_failed)),
            _ => None,
        }}
    }
}

/// 失败面板。标题行是「徽标 + 第几步 + 哪个文件」，正文两句：出了什么事、下一步做什么。
///
/// 红只给「哈希不同」（声明与实际不一致）；文件不在与读不到字节都是警告色——
/// 它们还没到「这份证据被动过」那一步。
fn failure_panel(
    f: VerifyFailure,
    run: Callback<()>,
    copy_cmd: Callback<()>,
    copied: RwSignal<bool>,
    copy_failed: RwSignal<Option<VerifyFailure>>,
) -> AnyView {
    let badge = if matches!(f, VerifyFailure::Mismatch { .. }) {
        BADGE_MISMATCH
    } else {
        f.chip()
    };
    let chip = format!("chip {}", f.tone());
    let panel = format!("verify-fail {}", f.tone());
    let retry = f.retryable();
    view! {
        // 播报区只包「哪里不对 + 下一步」，按钮放在外面：带可点控件的 live region
        // 会把按钮文案也念一遍。
        <div class=panel>
            <div class="verify-fail-detail" role="status" aria-live="polite">
                <p class="verify-fail-head">
                    <span class=chip>{badge}</span>
                    <span class="verify-fail-step">{f.step_label()}</span>
                    <span class="verify-fail-file mono-sm">{f.file_label()}</span>
                </p>
                <p class="verify-fail-why">{f.headline()}</p>
                <p class="verify-fail-next">{f.next_action()}</p>
            </div>
            <p class="verify-fail-actions">
                {retry.then(|| view! {
                    <button class="btn" on:click=move |_| run.run(())>{text::VERIFY_RETRY}</button>
                })}
                <button class="btn" on:click=move |_| copy_cmd.run(())>{text::CMD_COPY}</button>
                {move || copied.get().then(|| view! { <span class="hint">{text::CMD_COPIED}</span> })}
            </p>
            // 复制失败单独一行，不顶掉上面的重算失败：读者可能只想知道下一步，
            // 也可能正是要那条命令。
            {move || copy_failed.get().map(|c| view! {
                <p class="verify-fail-copy">
                    <span class="chip warn">{c.chip()}</span> " " {c.headline()} " " {c.next_action()}
                </p>
            })}
        </div>
    }.into_any()
}

/// 复制当前页地址。详情页的地址本身就能直达（hash 路由），
/// 但让用户自己去地址栏选中一长串 `%3D%3D` 不现实，所以给个按钮。
#[component]
fn ShareLinkButton() -> impl IntoView {
    let done = RwSignal::new(false);
    let err = RwSignal::new(String::new());

    let copy = move |_| {
        let url = crate::platform::url::current_href();
        if url.is_empty() {
            err.set(text::ERR_NO_HASH.to_string());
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
            {move || if done.get() { text::LINK_COPIED } else { text::LINK_COPY }}
        </button>
        {move || {
            let e = err.get();
            (!e.is_empty()).then(|| view! { <span class="chip warn">{text::copy_failed(&e)}</span> })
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
        <button class="btn" on:click=copy>{text::CMD_COPY}</button>
        {move || if copied.get() {
            view! { <span class="chip ok">{text::CMD_COPIED}</span> }.into_any()
        } else if !failed.get().is_empty() {
            let msg = failed.get();
            view! { <span class="chip warn">{text::cmd_copy_failed(&msg)}</span> }.into_any()
        } else {
            view! { <span class="hint">{text::CMD_HINT}</span> }.into_any()
        }}
    }
}

/// 证明段里的定理列表。
///
/// `TopProofs.lean` 有四百多 KB，不在首屏关键路径上，所以按需取：取到就切出这一条
/// 的那一段、只把定理交出去；切不出来当空列表（`TheoremJumps` 会明说「没有可证
/// 命题」）。取不到也只降级这一小块——上面的证明入口与快照哈希照样可读。
#[component]
fn ProofTheorems(dataset: String, index: usize) -> impl IntoView {
    let theorems = RwSignal::new(None::<Vec<Theorem>>);
    let failed = RwSignal::new(false);
    leptos::task::spawn_local(async move {
        match crate::views::proof::fetch_lean().await {
            Ok(text) => {
                let list = crate::views::proof::section(&text, index)
                    .map(|s| s.theorems)
                    .unwrap_or_default();
                theorems.set(Some(list));
            }
            Err(_) => failed.set(true),
        }
    });
    let ds = dataset.clone();
    view! {
        {move || match theorems.get() {
            Some(t) => view! { <TheoremJumps dataset=ds.clone() theorems=t /> }.into_any(),
            None if failed.get() => view! { <p class="hint">{text::PROOF_THEOREMS_FAILED}</p> }.into_any(),
            None => view! { <p class="hint">{text::PROOF_THEOREMS_LOADING}</p> }.into_any(),
        }}
    }
}

/// 写剪贴板。写入本身在 `platform::clipboard`（W005）；这里只把 [`CopyError`] 翻成人话。
///
/// 文案只有 `CopyError` 的 `Display` 一份：重算面板、链接复制、命令复制三处都念它，
/// 免得「没有剪贴板」在这三处各写一个版本。`CopyError` 导入只为类型标注。
async fn copy_to_clipboard(text: &str) -> Result<(), String> {
    match crate::platform::clipboard::write_text(text).await {
        Ok(()) => Ok(()),
        Err(e @ (CopyError::Unavailable | CopyError::Refused)) => Err(e.to_string()),
    }
}

#[derive(Clone, Debug, PartialEq)]
enum State {
    Idle,
    Running,
    Ok(String),
    Failed(VerifyFailure),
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
        Some(other) => Some(text::seal_unknown(other)),
    }
}

async fn recompute(files: &[String]) -> Result<String, VerifyFailure> {
    let [detail_url, preview_url] = files else {
        return Err(VerifyFailure::from_file_count(files.len(), files));
    };
    let mut buf: Vec<u8> = Vec::new();
    for (i, url) in [detail_url, preview_url].iter().enumerate() {
        // 步骤跟着循环走：失败必须能说出停在哪一步、卡在哪个文件上。
        let step = if i == 0 { Step::Detail } else { Step::Preview };
        let resp = gloo_net::http::Request::get(url)
            .send()
            .await
            .map_err(|e| VerifyFailure::unreadable(step, url, e.to_string()))?;
        if !resp.ok() {
            return Err(VerifyFailure::from_status(step, url, resp.status()));
        }
        if i == 1 {
            buf.extend_from_slice(b"\n--split--\n");
        }
        buf.extend_from_slice(
            &resp
                .binary()
                .await
                .map_err(|e| VerifyFailure::unreadable(step, url, format!("读完字节失败：{e}")))?,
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
        text::LAG_UNGRADED.to_string()
    } else {
        // 百分比一律走 `format::num`：非有限值与分母 0 在那里已经收口成 `—`，
        // 视图这层不再自己拼小数位与百分号。
        //
        // `fill_pct` 本身是 0..100 的百分比，而 `pct_or_dash` 收的是比例
        // （内部乘 100），所以这里除法换回比例——`pct(.., 100.0)` 只是借用它
        // 对 NaN / 非有限输入的收口，不是再做一次换算。
        pct_or_dash(pct(fill_pct, 100.0).map(|v| v / 100.0))
    }
}

/// 「距上次更新多少天」这句人话。负数是**真实存在**的，得单独说。
///
/// 基准日取自本批 `run.json` 的 `capturedAt`（`aggregate::base_date_of`，不变量 4）。
/// 另一批是 2026-12-05 抓的，目录里有更新时间晚于基准日的条目，`lagDays` 会算成负数：
/// 详情页原本会印「距上次更新 -13 天」。读者没法把这句话理解成任何东西——
/// 「-13 天没更新」不是汉语。负数不是「刚更新」，是「更新时间比本批基准日还晚」，
/// 必须这么写出来，而不是抹成 0。
fn lag_phrase(lag: i64) -> String {
    if lag >= 0 {
        // 天数怎么印由 `format::date` 定：core 已经算好天数，前端只加前缀。
        format!(
            "距上次更新 {}",
            crate::format::date::relative_days(Some(lag))
        )
    } else {
        text::lag_future(-lag)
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
        None => text::LAG_MISSING.to_string(),
    }
}

/// 停更理由里那句。**不许说「停更了，距上次更新 0 天」**——自相矛盾。
///
/// `unwrap_or(0)` 会把「不知道多久没更新」印成「刚刚更新过」，而这句话前面
/// 紧跟着「平台标了停更」。一句自相矛盾的话比不写更糟：读者要么以为数据错了，
/// 要么以为「停更」判错了，两种结论都不对。
fn stopped_reason(lag: Option<i64>) -> String {
    match lag {
        Some(d) => text::stopped_with_lag(&lag_phrase(d)),
        None => text::STOPPED_NO_LAG.to_string(),
    }
}

/// 可访问性那一格的结论：`hasPreview=1` 但一行样例都没有，只能叫「仅表头」。
///
/// `has_preview` 是**平台的话**（「我有样例接口」），`sample_rows` 是**实际拿到的**。
/// 两者不一致时以实际为准：
/// - 接口给了、里面是空的 → 读者拿到的就是一张表头；
/// - 平台说没有、却实际取到了行 → 读者确实拿到了样例，仍算可预览。
///   2026-12-07 实测后者占 3706 条里的 3576 条，只看标志会把它们误标成「无样例」。
fn access_text(has_preview: i64, sample_rows: usize) -> String {
    match (has_preview == 1, sample_rows) {
        (true, 0) => text::PREVIEW_HEADER_ONLY.to_string(),
        (false, 0) => text::PREVIEW_NONE.to_string(),
        // 有数据行就以实际为准，不管平台标志怎么说。
        (_, _) => text::PREVIEW_OK.to_string(),
    }
}

/// 可访问性的注解：跟着结论走，别让「表头与样例可直接读取」贴在只有表头的行上，
/// 也别说「平台没有提供样例接口」——那样和实际拿到的行自相矛盾。
fn access_note(has_preview: i64, sample_rows: usize) -> String {
    match (has_preview == 1, sample_rows) {
        (true, 0) => text::PREVIEW_HEADER_ONLY_NOTE.to_string(),
        (false, 0) => text::PREVIEW_NONE_NOTE.to_string(),
        (_, _) => text::PREVIEW_OK_NOTE.to_string(),
    }
}

// W045：证明页搬到 `views/proof.rs` 了。这里只留转发，调用方（`app.rs`）不用改——
// 和 W004 把纯函数搬出 `shell.rs` 的做法一致：搬家只改定义所在的地方，不改引用点。
pub(crate) use crate::views::proof::proof_view;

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
            label: text::SRC_EXTERNAL.to_string(),
            note: text::SRC_EXTERNAL_NOTE,
            independent: true,
        },
        "detail" => SourceBadge {
            label: text::SRC_DETAIL_API.to_string(),
            note: text::SRC_DETAIL_API_NOTE,
            independent: true,
        },
        "sample-header" => SourceBadge {
            label: text::SRC_SAME.to_string(),
            note: text::SRC_SAME_NOTE,
            independent: false,
        },
        other => SourceBadge {
            label: text::src_unknown(other),
            note: text::SRC_UNKNOWN_NOTE,
            independent: false,
        },
    })
}

#[cfg(test)]
mod layout_tests {
    use super::*;

    struct DropExecutor;

    impl leptos::task::CustomExecutor for DropExecutor {
        fn spawn(&self, _f: std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>) {}
        fn spawn_local(&self, _f: std::pin::Pin<Box<dyn std::future::Future<Output = ()>>>) {}
        fn poll_local(&self) {}
    }

    /// 一条什么都有、什么都对不上的数据：证据、证明、报告、字段差异全在场。
    /// 用它渲染整页，七段里不该有一段因为缺字段而消失。
    fn row() -> Row {
        Row {
            id: "a+b/c=".to_string(),
            name: "宁波市某数据集".to_string(),
            dept: "宁波市统计局".to_string(),
            declared_cols: 7,
            sample_cols: 3,
            sample_rows: 5,
            empty_rate: 25.0,
            missing_fields: vec!["总库容".to_string()],
            extra_fields: vec!["法人名称".to_string()],
            evidence: Some(crate::model::Evidence {
                sha256: "c".repeat(64),
                fetched_at: "2026-11-18T14:33:46+08:00".to_string(),
                detail_bytes: 1_024,
                preview_bytes: 256,
                files: vec![
                    "evidence/x/detail.json".to_string(),
                    "evidence/x/preview.json".to_string(),
                ],
                seal_algo: None,
            }),
            proof: Some(crate::model::Proof {
                index: 7,
                rows: 5,
                cols: 3,
                sha256: "d".repeat(64),
                source: None,
            }),
            report: true,
            ..Row::default()
        }
    }

    fn html() -> String {
        html_of(row())
    }

    fn html_of(r: Row) -> String {
        let _ = leptos::task::Executor::init_local_custom_executor(DropExecutor);
        Owner::new().with(|| {
            let data = Data {
                generated_at: "2026-11-14".to_string(),
                datasets: vec![r],
                ..Data::default()
            };
            let route = RwSignal::new(Route::Detail("a+b/c=".to_string()));
            detail_view(data, "a+b/c=", route).into_any().to_html()
        })
    }

    /// 没有定理的那几条：证明段仍然在，换成人话讲清为什么，且不挂 PASS。
    ///
    /// 本批 500 条里恰好有 2 条样例行全空、凑不出可证的命题
    /// （`proofs_skipped.json` 里 reason 是 `empty-sample`），又都在第 20 页榜上。
    /// 段一消失，`#/detail/<id>?s=d-proof` 就跳空，`verify-ui` 与
    /// `every_section_id_appears_exactly_once_and_takes_focus` 也会一起红。
    #[test]
    fn a_dataset_without_a_proof_still_renders_the_proof_section() {
        let mut r = row();
        r.proof = None;
        let out = html_of(r);
        assert!(out.contains("id=\"d-proof\""), "{out}");
        assert!(out.contains("没进证明覆盖榜"), "{out}");
        assert!(!out.contains("chip ok\">PASS"), "{out}");
        // 段顺序不受影响：证明段仍夹在证据与原始响应之间。
        let at = |id: &str| out.find(&format!("id=\"{id}\"")).unwrap_or(0);
        assert!(
            at("d-evidence") < at("d-proof") && at("d-proof") < at("d-raw"),
            "{out}"
        );
    }

    /// 顺序本身就是结论：结论 → 六维 → 解读 → 声明对照 → 证据 → 证明 → 原始响应。
    ///
    /// 断位置而不是断「七段都在」：元素都在、顺序打乱时页面照样渲染，
    /// 只有逐段比先后才抓得住「凭据跑到结论前面」这类回归。
    #[test]
    fn the_page_runs_conclusion_then_basis_then_raw_material() {
        let out = html();
        let at = |id: &str| {
            out.find(&format!("id=\"{id}\""))
                .unwrap_or_else(|| panic!("页面里没有 {id}：{out}"))
        };
        let order = [
            at("d-verdict"),
            at("d-dims"),
            at("d-explain"),
            at("d-schema"),
            at("d-evidence"),
            at("d-proof"),
            at("d-raw"),
        ];
        assert!(
            order.windows(2).all(|w| w[0] < w[1]),
            "段落顺序不对：{order:?}"
        );
        // 首屏那一段必须带结论句与证据入口，只给名字等于让人自己去翻。
        let verdict_block = &out[order[0]..order[1]];
        assert!(
            verdict_block.contains(verdict::CONFORMS)
                || verdict_block.contains(verdict::DEVIATES)
                || verdict_block.contains(verdict::NOT_MEASURED)
        );
        assert!(verdict_block.contains(verdict::EVIDENCE_ACTION));
        // 体检时间是批次日，不是今天。
        assert!(verdict_block.contains("2026-11-14"), "{verdict_block}");
    }

    /// 每段一个 id，且整页不重样：重样的 id 只让 `getElementById` 拿到第一个，
    /// 后一个锚点永远滚不到，页面上却看不出任何区别（axe 也会报 duplicate-id）。
    #[test]
    fn every_section_id_appears_exactly_once_and_takes_focus() {
        let out = html();
        for s in Section::ALL {
            assert_eq!(
                out.matches(&format!("id=\"{}\"", s.id())).count(),
                1,
                "{} 应当恰好出现一次",
                s.id()
            );
        }
        // 落点必须可聚焦，否则跳过去焦点还留在原处。
        assert_eq!(out.matches("tabindex=\"-1\"").count(), Section::ALL.len());
    }

    /// 双轨标注：存证那一段带「已存证·可复核」，实时那一块带「实时·未存证」。
    ///
    /// 断的是两枚徽标同页、且都落在结论段里：只印实时那枚，读者会把整页都当成
    /// 「现场算的」，于是不再去点证据；只印存证那枚，实时面板的结论会被当凭据引。
    /// 实时面板要 `Data::source` 认得出来才渲染得出按钮与徽标，所以这里自己造
    /// `Data`——`html_of` 用的是 `Data::default()`，源是空的，面板只会印「不可用」。
    #[test]
    fn both_tracks_carry_their_own_badge() {
        use crate::ui::copy::live as live_text;
        let _ = leptos::task::Executor::init_local_custom_executor(DropExecutor);
        let out = Owner::new().with(|| {
            let data = Data {
                generated_at: "2026-11-14".to_string(),
                source: Some("浙江省 公共数据开放平台".to_string()),
                datasets: vec![row()],
                ..Data::default()
            };
            let route = RwSignal::new(Route::Detail("a+b/c=".to_string()));
            detail_view(data, "a+b/c=", route).into_any().to_html()
        });
        let at = |id: &str| out.find(&format!("id=\"{id}\"")).unwrap_or(0);
        let block = &out[at("d-verdict")..at("d-dims")];
        assert!(
            block.contains(verdict::STORED_BADGE),
            "存证轨缺徽标：{block}"
        );
        assert!(
            block.contains(verdict::STORED_NOTE),
            "存证轨缺「凭什么可复核」：{block}"
        );
        assert!(block.contains(live_text::BADGE), "实时轨缺徽标：{block}");
        assert!(
            block.contains(live_text::TRACK_NOTE),
            "实时轨缺与存证轨的对照：{block}"
        );
    }

    /// 五张有依据的维度卡各带一条核对入口，准确性那一张不带。
    #[test]
    fn only_the_graded_dimensions_carry_an_evidence_link() {
        let out = html();
        assert_eq!(out.matches("class=\"dim-ev\"").count(), 5, "{out}");
        for s in [Section::Mismatch, Section::Evidence] {
            assert!(
                out.contains(&format!("?s={}", s.key())),
                "维度卡应当指向 {}",
                s.key()
            );
        }
    }

    /// 原始响应段列出证据里的两个文件，并给出字节数——文件名取路径末段，
    /// 整串路径在窄屏会折成好几行。
    #[test]
    fn the_raw_section_links_both_stored_files() {
        let out = html();
        assert!(out.contains("evidence/x/detail.json"), "{out}");
        assert!(out.contains(">detail.json<"), "{out}");
        assert!(out.contains(">preview.json<"), "{out}");
        assert!(out.contains("1,024"), "字节数要按千分位印：{out}");
    }

    /// 没有证据时原始响应段照样在，只是换成一句说明：
    /// 整段消失会让读者以为这一页漏了一段。
    #[test]
    fn a_row_without_evidence_still_gets_the_raw_section() {
        let _ = leptos::task::Executor::init_local_custom_executor(DropExecutor);
        let out = Owner::new().with(|| {
            let data = Data {
                generated_at: "2026-11-14".to_string(),
                datasets: vec![Row {
                    id: "x".to_string(),
                    ..Row::default()
                }],
                ..Data::default()
            };
            let route = RwSignal::new(Route::Detail("x".to_string()));
            detail_view(data, "x", route).into_any().to_html()
        });
        assert!(out.contains("id=\"d-raw\""), "{out}");
        assert!(out.contains(text::RAW_NONE), "{out}");
        assert!(
            !out.contains("class=\"raw-files\""),
            "空表不该画出来：{out}"
        );
    }

    /// 验收点：视图里不再就地拼百分比，一律走 `format::num`。
    ///
    /// 断「与格式化模块逐字相同」而不是抄一份期望值：两处一起跑偏时，
    /// 抄下来的期望值会跟着一起错。NaN 也在这里钉一拍——旧写法会印 `NaN%`。
    #[test]
    fn completeness_goes_through_the_format_module() {
        // `pct_or_dash` 收比例，`fill_pct` 是百分比：0.75 与 75.0 是同一个数。
        assert_eq!(
            completeness_text(5, 75.0),
            crate::format::num::pct_or_dash(Some(0.75))
        );
        assert_eq!(completeness_text(5, 75.0), "75.0%");
        assert_eq!(
            completeness_text(5, f64::NAN),
            crate::format::num::NO_DATA,
            "非有限值要印占位，不是 NaN%"
        );
    }
}

#[cfg(test)]
mod source_badge_tests {
    use super::*;

    fn frozen() -> Data {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/data.json");
        let raw = std::fs::read(&path).expect("仓库里应当有冻结的 web/data.json");
        serde_json::from_slice(&raw).expect("冻结快照必须能被前端模型直接读")
    }

    /// 冻结产物里的 `declaredSource` 必须都能翻成一句有约束的话。
    ///
    /// 2026-12-07 批起浙江平台的详情接口给了字段定义，500 行都是 `detail`——
    /// 「声明来自详情接口，实际来自样例表头」，schema 三条规则的命中是真实对照，
    /// 不是重言式。所以这条不再假定产物「没有该字段」，而是逐个核对取值：
    /// 认识且独立的来源必须标成独立对照；页面不认识的取值当场判红，
    /// 逼人先把文案与取值对齐再上线（旧的「冻结产物没有 declaredSource」即此意）。
    #[test]
    fn frozen_data_json_marks_every_declared_source() {
        // 平台每条都声明了来源（部门自己报的），所以每一行都该带徽标。
        // 哪天产物里没有这个字段了，这条会红——而不是安静地少印一个徽标。
        let d = frozen();
        assert!(!d.datasets.is_empty(), "空榜会让这条断言变成空转");
        for r in &d.datasets {
            assert!(
                r.declared_source.is_some(),
                "{} 没有 declaredSource：产物的字段又变了",
                r.id
            );
            assert!(
                source_badge(r.declared_source.as_deref()).is_some(),
                "{} 的来源没印成徽标",
                r.id
            );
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
    /// 素材是另一批的典型行：`sampleRows: 0`、`emptyRate: 0.0`（缺省），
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

    /// 负数滞后是真实数据，不是异常：基准日 2026-11-14，另一个平台批 2026-12-05 抓，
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

        // 平台标志为 0 却实际拿到行：以实际为准，别印「无样例」自相矛盾。
        assert_eq!(access_text(0, 5), "可预览");
        assert_eq!(access_note(0, 5), "表头与样例可直接读取");
    }
}
