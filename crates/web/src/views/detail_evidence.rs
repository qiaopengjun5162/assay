//! 详情页：证据区块。
//!
//! 归 W043 所有。这一块只有一件事：把这条数据集的证据按**发生顺序**摆出来，
//! 每一环都能点回原始字节。排法、可疑判定、分组全在 `ui::timeline` 的纯函数里，
//! 这里只做两件视图层的活：
//!
//! 1. 把产物字段搬进 `timeline::Source`（`evidence` 与 `sample_rows` 是同一个
//!    数据集上的两组事实，别处不许各取一半）；
//! 2. 提供剪贴板写入——哈希要能一键复制，而组件层「不碰浏览器 API」。
//!    复制失败必须说出来：静默失败时读者会以为已经复制了，粘贴出上一份内容。
//!
//! 剪贴板这段与 `views/detail.rs` 里的 `copy_to_clipboard` 同形。等 W071 把
//! `platform::clipboard` 填上，两处都搬过去；现在那个文件还是空占位，
//! 提前引用会让本任务编译不过。

use crate::model::Evidence;
use crate::ui::copy::detail as text;
use crate::ui::timeline::{CopyState, Source, Timeline, TimelineList};
use leptos::prelude::*;

/// 证据时间线。
///
/// `sample_rows` 与 `update_time` 由调用方给：它们和 `evidence` 来自同一行，
/// 但不在证据包里（一个是本批的样例行数，一个是平台字段）。
#[component]
pub fn EvidenceTimeline(
    evidence: Evidence,
    sample_rows: usize,
    update_time: Option<String>,
) -> impl IntoView {
    let source = Source {
        fetched_at: &evidence.fetched_at,
        updated_at: update_time.as_deref(),
        sha256: &evidence.sha256,
        detail_bytes: evidence.detail_bytes,
        preview_bytes: evidence.preview_bytes,
        sample_rows,
        files: &evidence.files,
    };
    // 先建好再进视图：`Source` 借的是 `evidence`，而 `Timeline` 已经拥有全部事实。
    let timeline = Timeline::build(&source);
    let state = RwSignal::new(CopyState::Idle);
    let hash = evidence.sha256.clone();

    let on_copy = Callback::new(move |_: ()| {
        let text = hash.clone();
        leptos::task::spawn_local(async move {
            let next = match write_text(&text).await {
                Ok(()) => CopyState::Done,
                Err(e) => CopyState::Failed(e),
            };
            state.set(next);
        });
    });

    view! {
        <div class="ev-timeline">
            <TimelineList timeline=timeline state=state on_copy=on_copy />
        </div>
    }
}

/// 写剪贴板。只在安全上下文可用（`file://` 打开时没有），失败给一句能照做的事。
///
/// 写入本身搬到了 `platform::clipboard`（W005）；这里只把两种失败翻成这一块自己的
/// 文案——「环境没有」与「这次被拒」的下一步动作不同，不能并成一句。
async fn write_text(text: &str) -> Result<(), String> {
    match crate::platform::clipboard::write_text(text).await {
        Ok(()) => Ok(()),
        Err(crate::platform::clipboard::CopyError::Unavailable) => {
            Err(text::CLIPBOARD_UNAVAILABLE.to_string())
        }
        Err(crate::platform::clipboard::CopyError::Refused) => {
            Err(text::CLIPBOARD_REFUSED.to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct DropExecutor;

    impl leptos::task::CustomExecutor for DropExecutor {
        fn spawn(&self, _f: std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>) {}
        fn spawn_local(&self, _f: std::pin::Pin<Box<dyn std::future::Future<Output = ()>>>) {}
        fn poll_local(&self) {}
    }

    fn evidence() -> Evidence {
        Evidence {
            sha256: "c".repeat(64),
            fetched_at: "2026-11-18T14:33:46+08:00".to_string(),
            detail_bytes: 17_663,
            preview_bytes: 2_312,
            files: vec![
                "evidence/abc=/detail.json".to_string(),
                "evidence/abc=/preview.json".to_string(),
            ],
            seal_algo: None,
        }
    }

    fn html(updated: Option<&str>, rows: usize) -> String {
        let evidence = evidence();
        let updated = updated.map(str::to_string);
        let _ = leptos::task::Executor::init_local_custom_executor(DropExecutor);
        Owner::new().with(move || {
            view! {
                <EvidenceTimeline
                    evidence=evidence
                    sample_rows=rows
                    update_time=updated
                />
            }
            .into_view()
            .to_html()
        })
    }

    /// 接线：区块拿到证据就铺出时间线，并且套在自己的框里（样式靠 `.ev-timeline`）。
    #[test]
    fn the_block_renders_the_timeline_inside_its_frame() {
        let out = html(Some("2025-06-09 11:01:04"), 5);
        assert!(out.contains("class=\"ev-timeline\""), "{out}");
        assert!(out.contains("tl-days"), "{out}");
        assert!(out.contains("evidence/abc=/detail.json"), "{out}");
        assert!(out.contains(&"c".repeat(64)), "哈希要上屏：{out}");
        assert!(out.contains("复制哈希"), "{out}");
    }

    /// 平台时间可疑时，区块自己不说一句「乖话」，把标记交给时间线。
    #[test]
    fn a_suspect_platform_stamp_reaches_the_mark() {
        let out = html(Some("2025-07-30 09:70:21"), 5);
        assert!(out.contains(crate::ui::timeline::SUSPECT_TAG), "{out}");
        assert!(out.contains("2025-07-30 09:70:21"), "原文照登：{out}");
    }

    /// 平台没给更新日期：时间线照样有四环，不少一环也不编一环。
    #[test]
    fn no_platform_stamp_still_leaves_the_four_pipeline_steps() {
        let out = html(None, 0);
        assert_eq!(out.matches("class=\"tl-node ").count(), 4, "{out}");
        assert!(out.contains(crate::ui::timeline::NO_ROWS), "{out}");
    }
}
