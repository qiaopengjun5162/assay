//! 详情页首屏的「实时核验」：当场向上游取这一条，重跑判定链，与存证对账。
//!
//! 判定与对账全在 [`crate::live`]，这里只做编排与渲染——所以这一块在 native 上能
//! 整块渲染（`to_html`），而取数那一步在 native 上必然以「发不出去」收口，不会假装
//! 成功。
//!
//! 三条不许在这里破的规矩：
//!
//! 1. **不新增第八段**。详情页七段是信息架构（`state::anchors::Section::ALL`、
//!    `verify-ui` 与 `every_section_id_appears_exactly_once_and_takes_focus` 都按固定
//!    七段判），所以这一块挂在结论段里，不自己开一段、不加 `id`、不加 `tabindex="-1"`。
//! 2. **「实时·未存证」的徽标必须跟着结论一起出现**。实时算出来的东西没有落盘、
//!    没有哈希、没法复核；徽标少印一次，读者就会拿它当凭据引。
//! 3. **判不了的项印「实时未判定」并带原因**。`Verdict::undecidable` 里的项缺的是输入
//!    （平台详情没给周期 / 更新时间，或周期写法不在词表），印成「未命中」等于替平台作保；
//!    不带原因的话，读者不知道该补什么。
//! 4. **基准日必须印出来**。逾期是「基准日 − 更新时间」算出来的，而实时的基准日是读者
//!    点这一下的当天、存证是这一批的基准日——不印，读者无从判断一条「未逾期」按哪一天算。

use crate::live::{self, Reconcile, Verdict};
use crate::model::Row;
use crate::platform::http::{Cancel, Policy};
use crate::state::url::{hash_query_string, query_value};
use crate::ui::copy::live as text;
use crate::ui::preview_table::{PreviewTable, Sample};
use assay_judge::checks::NoVerdict;
use leptos::prelude::*;

/// 面板状态。`Done` 装箱：`Verdict` 带着整张样例表，放进枚举里会把 `Idle` 也撑大。
///
/// 必须 `Clone`：`RwSignal::get` 要拷一份出来（读信号不能把值留在信号里）。
#[derive(Clone)]
enum State {
    Idle,
    Running,
    /// 取数或判定失败，句子已经由 [`live::FetchError::sentence`] 写好。
    Failed(String),
    Done(Box<Verdict>, Reconcile),
}

/// 实时核验块。
///
/// `batch_source` 是这一批 `data.json` 的 `source`（人写的平台名）。认不出可实时
/// 对接的源就不给按钮：**不猜**——拿错源去请求会拿到一个「看起来正常」的响应。
///
/// `captured_at` 是这一批 `data.json` 的 `generatedAt`（批次日）。面板要把它和实时的
/// 基准日一起印出来：两侧逾期按不同的一天算，不印读者就无从判断。
#[component]
pub(crate) fn LiveCheck(
    row: Row,
    batch_source: Option<String>,
    captured_at: String,
) -> impl IntoView {
    let Some(source) = batch_source.as_deref().and_then(live::source_from_label) else {
        return view! { <p class="hint live-note">{text::NO_SOURCE}</p> }.into_any();
    };

    // 代理地址在渲染时就定下来并印在页面上：读者要知道这次是向哪台服务器取的。
    let base = live::configured_proxy(
        query_value(&hash_query_string(), "proxy").as_deref(),
        option_env!("ASSAY_PROXY_BASE"),
    );
    let proxy_note = text::proxy_note(&base);

    let state = RwSignal::new(State::Idle);
    let id = row.id.clone();
    let stored = row;

    // `Callback` 而不是闭包：按钮与失败后的「重试」要挂同一份逻辑。
    let run: Callback<()> = {
        let base = base.clone();
        Callback::new(move |_| {
            if matches!(state.get_untracked(), State::Running) {
                return;
            }
            state.set(State::Running);
            let cancel = Cancel::new();
            let base = base.clone();
            let id = id.clone();
            let stored = stored.clone();
            // 基准日取**点击这一刻**的当天，不是渲染那一刻：页面开着过夜再点，拿昨天的
            // 日期去判逾期会给出比存证更宽松的结论，而面板上没有任何地方能让人发现。
            let day = crate::platform::clock::today();
            leptos::task::spawn_local(async move {
                match live::fetch(&base, source, &id, Policy::default(), &cancel, day).await {
                    Ok(v) => {
                        let rec = live::reconcile(&v, Some(&stored));
                        state.set(State::Done(Box::new(v), rec));
                    }
                    Err(e) => state.set(State::Failed(e.sentence())),
                }
            });
        })
    };

    view! {
        <div class="live">
            <p class="verify">
                <button class="btn"
                        on:click=move |_| run.run(())
                        disabled=move || matches!(state.get(), State::Running)>
                    {move || if matches!(state.get(), State::Running) { text::BTN_RUNNING } else { text::BTN_IDLE }}
                </button>
                <span class="chip warn">{text::BADGE}</span>
            </p>
            <p class="hint">{text::HINT}</p>
            // 与存证轨的对照：只看「未存证」读者不知道该信哪一段，这一行把两条轨的
            // 分工说成一句话。
            <p class="hint">{text::TRACK_NOTE}</p>
            <p class="hint live-proxy">{proxy_note}</p>
            {move || match state.get() {
                State::Idle => view! { <p class="hint">{text::IDLE}</p> }.into_any(),
                State::Running => {
                    view! { <p class="hint" role="status">{text::RUNNING}</p> }.into_any()
                }
                State::Failed(msg) => {
                    view! { <p class="hint live-bad" role="alert">{msg}</p> }.into_any()
                }
                State::Done(v, rec) => done_view(*v, rec, &captured_at).into_any(),
            }}
        </div>
    }
    .into_any()
}

/// 取到之后的结论面板。
///
/// 四态各有一句人话（见 `ui::copy::live`），指纹与分叉清单跟着结论走：只说「不一致」
/// 而不给两个值，读者只能再跑一次命令行。
///
/// `captured_at` 是这一批的批次日，和 `v.base`（实时基准日）一起印：逾期按哪一天算是
/// 结论的一部分，不是实现细节。
fn done_view(v: Verdict, rec: Reconcile, captured_at: &str) -> impl IntoView {
    let platform = v.source.platform().to_string();
    let score = format!("{:.1}", v.score);
    let fingerprint = v.fingerprint.clone();
    let fired: Vec<&'static str> = v.fired.iter().map(|c| c.title).collect();
    // 判不了的项带原因：读者要知道该补的是词表、阈值还是平台数据，而不是只看到一句
    // 「未判定」。`reason_zh` 在 `checks` 里只有一份，前端不自己写第二张表。
    let undecidable: Vec<String> = v
        .undecidable
        .iter()
        .map(|u| text::undecidable_line(u.check.title, u.reason.map(NoVerdict::reason_zh)))
        .collect();
    let base_note = text::base_note(v.base, captured_at);
    let timing_note = text::timing_note(
        v.timing.update_cycle.as_deref(),
        v.timing.update_time.as_deref(),
    );
    let sample = Sample::build(&v.table);

    let (class, headline, detail): (&'static str, &'static str, Option<AnyView>) = match &rec {
        Reconcile::Same => ("live-verdict ok", text::SAME, None),
        Reconcile::NoBaseline => ("live-verdict na", text::NO_BASELINE, None),
        Reconcile::TableChanged { stored, .. } => (
            "live-verdict warn",
            text::CHANGED,
            Some(
                view! {
                    <p class="mono-sm live-fp">{text::FP_STORED}"："{stored.clone()}</p>
                }
                .into_any(),
            ),
        ),
        Reconcile::JudgementDrift(drifts) => (
            "live-verdict bad",
            text::DRIFT,
            Some(
                view! {
                    <ul class="live-list">
                        {drifts
                            .iter()
                            .map(|d| view! {
                                <li class="mono-sm">{text::drift_line(d.field, &d.live, &d.stored)}</li>
                            })
                            .collect_view()}
                    </ul>
                }
                .into_any(),
            ),
        ),
    };

    view! {
        <div class="live-result">
            <p class="live-head">
                <span class="chip warn">{text::BADGE}</span>
                " " {platform} " · " {text::SCORE} " " {score}
            </p>
            <p class=class><b>{headline}</b></p>
            <p class="mono-sm live-fp">{text::FP_LIVE}"："{fingerprint}</p>
            <p class="hint">{base_note}</p>
            <p class="hint">{timing_note}</p>
            {detail}
            <h3>{text::FIRED_TITLE}</h3>
            {if fired.is_empty() {
                view! { <p class="hint">{text::FIRED_NONE}</p> }.into_any()
            } else {
                view! {
                    <ul class="live-list">
                        {fired.into_iter().map(|t| view! { <li>{t}</li> }).collect_view()}
                    </ul>
                }
                .into_any()
            }}
            <h3>{text::UNDECIDABLE_TITLE}</h3>
            {if undecidable.is_empty() {
                view! { <p class="hint">{text::UNDECIDABLE_NONE}</p> }.into_any()
            } else {
                view! {
                    <ul class="live-list">
                        {undecidable.into_iter().map(|t| view! { <li>{t}</li> }).collect_view()}
                    </ul>
                }
                .into_any()
            }}
            <h3>{text::TABLE_TITLE}</h3>
            <PreviewTable sample=sample />
            <p class="hint">{text::TABLE_SCOPE}</p>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live::{Raw, Source};

    struct DropExecutor;

    impl leptos::task::CustomExecutor for DropExecutor {
        fn spawn(&self, _f: std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>) {}
        fn spawn_local(&self, _f: std::pin::Pin<Box<dyn std::future::Future<Output = ()>>>) {}
        fn poll_local(&self) {}
    }

    fn render(view: impl IntoView + 'static) -> String {
        let _ = leptos::task::Executor::init_local_custom_executor(DropExecutor);
        Owner::new().with(|| view.into_any().to_html())
    }

    fn row() -> Row {
        Row {
            id: "a+b/c=".to_string(),
            ..Row::default()
        }
    }

    /// 浙江的一条：详情给三个声明字段，样例表头只有两列。
    ///
    /// 详情里**故意不给**周期与更新时间：这样面板的「未判定」那一栏有内容，
    /// 带原因的那条路径才真的被渲染到。
    fn verdict() -> Verdict {
        let detail = r#"{"result":{"columnList":[{"colNameCn":"主键"},{"colNameCn":"名称"},{"colNameCn":"备注"}],
            "hasPreviewData":1,"dopSourceInfo":{"description":"这是一段十二字的说明文字"}}}"#;
        let preview = r#"{"result":{"data":[["主键","名称"],["1","甲"],["2",""]]}}"#;
        live::judge(
            Source::Zj,
            "a+b/c=",
            &Raw {
                detail: detail.as_bytes().to_vec(),
                preview: Some(preview.as_bytes().to_vec()),
            },
            (2026, 11, 14),
        )
        .expect("这条 fixture 必须能判")
    }

    /// 没标源就不给按钮：猜错源会拿到一个「看起来正常」的响应。
    #[test]
    fn a_batch_without_a_live_source_offers_no_button() {
        let out = render(
            view! { <LiveCheck row=row() batch_source=None captured_at="2026-11-14".to_string() /> },
        );
        assert!(out.contains(text::NO_SOURCE), "{out}");
        // 判据是「没有按钮」而不是「没有按钮文案」：`BTN_IDLE`（「实时核验」）本身
        // 就是那句提示的子串，拿文案当判据会恒假。
        assert!(!out.contains("<button"), "认不出源却给了按钮：{out}");
    }

    /// 认得出源就给按钮，并且**当场**印出徽标与代理地址说明。
    #[test]
    fn a_known_source_offers_the_button_with_the_unstored_badge() {
        let out = render(view! {
            <LiveCheck row=row()
                       batch_source=Some("浙江省 公共数据开放平台".to_string())
                       captured_at="2026-11-14".to_string() />
        });
        assert!(out.contains(text::BTN_IDLE), "{out}");
        assert!(
            out.contains(text::BADGE),
            "实时结论必须带「未存证」徽标：{out}"
        );
        assert!(
            out.contains(text::TRACK_NOTE),
            "实时面板必须说清哪一段才是可复核的：{out}"
        );
        assert!(out.contains(&text::proxy_note("")), "{out}");
    }

    /// 结论面板：四态各一句，命中与未判定分列，未判定那一列必须存在**并带原因**。
    #[test]
    fn the_done_panel_separates_fired_from_undecidable() {
        let v = verdict();
        let out = render(done_view(v.clone(), Reconcile::Same, "2026-11-14"));
        assert!(out.contains(text::BADGE), "{out}");
        assert!(out.contains(text::SAME), "{out}");
        assert!(out.contains(text::FIRED_TITLE), "{out}");
        assert!(out.contains(text::UNDECIDABLE_TITLE), "{out}");
        assert!(out.contains("实时未判定"), "未判定不能印成未命中：{out}");
        // 原因必须印：只印「未判定」，读者不知道该补词表、阈值还是平台数据。
        assert!(
            out.contains("未声明更新周期") && out.contains("目录未给更新时间"),
            "判不了的原因没印出来：{out}"
        );
        assert!(
            out.contains(text::TABLE_SCOPE),
            "样例级口径必须跟着表：{out}"
        );
    }

    /// 两个基准日都要印：逾期是「基准日 − 更新时间」算出来的，不印读者无从判断
    /// 一条「未逾期」按哪一天算。
    #[test]
    fn the_panel_prints_both_base_dates_and_the_timing_inputs() {
        let out = render(done_view(verdict(), Reconcile::Same, "2026-11-14"));
        assert!(out.contains("2026-11-14"), "批次日或实时基准日没印：{out}");
        assert!(
            out.contains(&text::base_note((2026, 11, 14), "2026-11-14")),
            "基准日说明没印：{out}"
        );
        // 平台详情没给的两项要如实印成「未给」，不能空白——空白读者会以为是渲染坏了。
        assert!(
            out.contains(&text::timing_note(None, None)),
            "时效输入没印：{out}"
        );
    }

    /// 表格变了与判定分叉了必须分开说：处置完全不同（重新存证 vs 修代码）。
    #[test]
    fn a_table_change_and_a_judgement_drift_are_told_apart() {
        let v = verdict();
        let changed = render(done_view(
            v.clone(),
            Reconcile::TableChanged {
                live: v.fingerprint.clone(),
                stored: "0".repeat(64),
            },
            "2026-11-14",
        ));
        assert!(changed.contains(text::CHANGED), "{changed}");
        assert!(
            changed.contains(&"0".repeat(64)),
            "要印出存证指纹：{changed}"
        );

        let drift = render(done_view(
            v,
            Reconcile::JudgementDrift(vec![crate::live::Drift {
                field: "sampleRows",
                live: "2".into(),
                stored: "99".into(),
            }]),
            "2026-11-14",
        ));
        assert!(drift.contains(text::DRIFT), "{drift}");
        assert!(drift.contains("sampleRows"), "要指名是哪一项：{drift}");
    }

    /// 没有对照物也是一档：不能因为「没法比」就印成一致。
    #[test]
    fn no_baseline_is_its_own_state() {
        let out = render(done_view(verdict(), Reconcile::NoBaseline, "2026-11-14"));
        assert!(out.contains(text::NO_BASELINE), "{out}");
    }
}
