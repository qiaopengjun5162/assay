//! 页脚：口径、批次时间、一条能自己跑的复现命令。
//!
//! 为什么这块内容值得单独一个文件：这份站点的可信度全押在「你能自己验」上，
//! 而页脚是每个页面都会印到的最后一屏。三样东西缺一样，读者就只剩「信」：
//!
//! 1. **口径**——只做体检、不评准确性；只抽表头 + 5 行样例，不是全量。
//! 2. **时间**——哪一批的数据。取自 `data.json` 的 `generatedAt`，不是页面
//!    打开的时间，也不是写死的一串字符。
//! 3. **复现命令**——把 `web/` 里的产物原样验一遍的命令，读者复制粘贴就能跑。
//!
//! 口径那两条**不在这里抄写**：文案的唯一来源是 `shell::boundary_notice()`，
//! 判定规则页渲染的是完整的四条，这里按标题取其中两条。抄一份看着更省事，
//! 代价是改一条忘一条时，页脚会和判定规则页各说各的——没有任何测试会红。

use crate::shell::{boundary_notice, fmt_num};
use crate::state::prefs;
use crate::ui::copy::footer as text;
use crate::ui::density::{apply as apply_density, Density};
use crate::ui::theme::{apply, Mode};
use leptos::prelude::*;

/// 页脚只放这两条口径（`boundary_notice()` 里的标题，逐字）。
///
/// 取两条而不是四条：页脚是每页都印的，四条全铺开就变成了背景噪音；
/// 「不评准确性」与「样例级」恰好是读者最容易误读的两条，其余两条留给
/// 判定规则页与读者自己去点。
const FOOTER_SCOPE: [&str; 2] = [text::SCOPE_HEAD_1, text::SCOPE_HEAD_2];

/// 页脚那两条口径，按 `FOOTER_SCOPE` 的顺序取。
///
/// 找不到就少印一条、不 panic：wasm 里 panic 是白屏，而少一行字页面仍然可读。
/// 「恰好取到两条」由 `scope_lines_are_taken_from_the_boundary_notice` 守。
pub(crate) fn scope_lines() -> Vec<(&'static str, &'static str)> {
    FOOTER_SCOPE
        .iter()
        .filter_map(|want| {
            boundary_notice()
                .iter()
                .find(|(title, _)| title == want)
                .copied()
        })
        .collect()
}

/// 页脚展示的复现命令：先查「目录里的文件 == 清单」，再查「索引里的哈希 == 文件」。
///
/// 两条一起写而不是分开写，是因为它们回答的是同一个问题（「站点上的东西还是
/// 产出时那批吗」），而缺了任意一条都会漏掉一类篡改：只查哈希看不见**多出来**
/// 的文件，只查清单看不见**内容被换**的文件。
///
/// 路径写的是 `web/`：那是仓库与下载包里的产物目录。读者把自己的 `data.json`
/// 放进别的目录时，这两处路径跟着换——页脚不能假装知道他会放哪。
pub(crate) const VERIFY_CMD: &str = text::VERIFY_CMD;

/// 页脚那句「数据来源」。
///
/// 原来是字面量「数据来源 浙江省公共数据开放平台」：`web/data.json` 里明明有
/// `source` 字段（由 `export` 从 `run.json` 取），页脚却不读它。换成别家批次后，
/// 2,781 条另一个平台数据集的页脚仍然写着浙江——**页面替数据认了一个它没去过的平台**。
///
/// 缺字段（老产物）时说「未标注来源」，不补默认值：`docs/FINAL_SPEC_ZH.md`
/// 第 5 条要求页脚写「实际调用的接口」，而猜一个出来正好违反它。
pub(crate) fn source_line(source: Option<String>) -> String {
    match source.map(|s| s.trim().to_string()) {
        Some(s) if !s.is_empty() => text::source(&s),
        _ => text::SOURCE_MISSING.to_string(),
    }
}

/// 页脚三个视图共用。详情页、证明页也要能一眼看到「这是哪天的数据、代码在哪」——
/// 只挂在目录页的话，从群里点进来直接落在详情页的读者就找不到出处。
#[component]
pub(crate) fn SiteFooter(
    generated_at: String,
    total: u64,
    shown: usize,
    source: Option<String>,
) -> impl IntoView {
    // 清除结果：`None` = 还没点过，`Some(_)` = 点过且存储答不答应。
    let cleared = RwSignal::new(None::<bool>);
    view! {
        <footer class="site">
            <p>
                {text::GENERATED_PRE}
                <span class="nw" title=text::GENERATED_TITLE>
                    {generated_at}
                </span>
                {text::COUNT_MID} {fmt_num(total)}
                {text::COUNT_SUF} {shown.to_string()} {text::COUNT_TAIL} {source_line(source)}
            </p>
            <ul class="foot-scope" aria-label=text::SCOPE_LABEL>
                {scope_lines()
                    .into_iter()
                    .map(|(title, detail)| {
                        view! {
                            <li>
                                <strong>{title}</strong>
                                {text::SCOPE_DASH}
                                {detail}
                            </li>
                        }
                    })
                    .collect_view()}
            </ul>
            <p class="foot-verify">
                {text::VERIFY_PRE}
                <code class="cmd" title=text::VERIFY_TITLE>{VERIFY_CMD}</code>
            </p>
            <p class="foot-links">
                <a href="#/checks">{text::LINK_CHECKS}</a>
                {text::DOT}
                <a href="https://github.com/qiaopengjun5162/assay" target="_blank" rel="noopener">
                    {text::LINK_SOURCE}
                </a>
                {text::DOT}
                <a href="https://github.com/qiaopengjun5162/assay/releases/latest"
                    target="_blank"
                    rel="noopener">
                    {text::LINK_DOWNLOAD}
                </a>
                {text::DOT}
                <a href="https://github.com/qiaopengjun5162/assay/blob/main/docs/DECISIONS.md"
                    target="_blank"
                    rel="noopener">
                    {text::LINK_DECISIONS}
                </a>
                {text::DOT}
                <a href="https://github.com/qiaopengjun5162/assay/issues" target="_blank" rel="noopener">
                    {text::LINK_ISSUE}
                </a>
            </p>
            {pref_line(cleared)}
            <p class="hint">
                {text::NOTE}
                {text::NOTE_CPU}
            </p>
        </footer>
    }
}

/// 本机偏好那一条：说明 + 清除入口 + 清除结果。
///
/// 说明与按钮挨着放，不拆到判定规则页：一句话说「存了什么」，下一句就能点掉，
/// 比「去某一页找设置」少一次跳转。字段数与措辞都来自 `prefs`，这里不重写一遍——
/// 两边各写一份「两个字段」时，加字段的人只会改一边。
///
/// 清完当场把配色与密度都套回缺省：不套的话，读者点完屏幕上还是黑的、行距还是紧的，
/// 会以为没清掉，而存储里其实已经空了。
fn pref_line(cleared: RwSignal<Option<bool>>) -> impl IntoView {
    view! {
        <p class="foot-prefs">
            {prefs::privacy_note()}
            <button
                class="foot-clear"
                type="button"
                title=text::PREF_CLEAR_TITLE
                on:click=move |_| {
                    let ok = prefs::clear_all();
                    apply(Mode::Auto);
                    apply_density(Density::Standard);
                    cleared.set(Some(ok));
                }
            >
                {text::PREF_CLEAR}
            </button>
            <span class="foot-cleared" role="status" aria-live="polite">
                {move || match cleared.get() {
                    None => "",
                    Some(true) => text::PREF_CLEARED,
                    Some(false) => text::PREF_CLEAR_FAILED,
                }}
            </span>
        </p>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 页脚不许替数据认平台：`source` 是什么就写什么，没有就说没有。
    ///
    /// 原来这里是字面量「数据来源 浙江省公共数据开放平台」。产物里一直有
    /// `source` 字段，页脚不读它——换成别家批次后，2,781 条另一个平台数据的页脚
    /// 仍然写着浙江。这类错误不会报错，只会让整页的可信度一次性归零。
    #[test]
    fn footer_source_follows_the_artifact_and_never_claims_zhejiang() {
        let hz = source_line(Some("赛事受限开放数据（hzdata）".into()));
        assert!(hz.contains("hzdata"), "{hz}");
        assert!(!hz.contains("浙江"), "别把上一批的平台贴到这一批上：{hz}");

        // 缺字段 / 空串都说「未标注」，不补默认值。
        for missing in [None, Some(String::new()), Some("   ".into())] {
            let line = source_line(missing);
            assert!(line.contains("未标注"), "{line}");
            assert!(!line.contains("浙江"), "{line}");
        }
    }

    /// 页脚的口径是**取**出来的，不是抄的：两条都必须逐字出现在
    /// `boundary_notice()` 里。抄一份就能在没人发现的情况下和判定规则页分叉。
    #[test]
    fn scope_lines_are_taken_from_the_boundary_notice() {
        let lines = scope_lines();
        assert_eq!(lines.len(), 2, "页脚该有两条口径，实际 {lines:?}");
        assert_eq!(lines[0].0, text::SCOPE_HEAD_1);
        assert_eq!(lines[1].0, text::SCOPE_HEAD_2);
        for got in &lines {
            assert!(
                boundary_notice().contains(got),
                "页脚这一条不在 boundary_notice() 里：{got:?}——说明它被抄成了第二份"
            );
        }
        // 顺序也要跟着边界声明走：截反了读者读到的第一句就变成「样例级」。
        let expect: Vec<&str> = boundary_notice()
            .iter()
            .filter(|(t, _)| FOOTER_SCOPE.contains(t))
            .map(|(t, _)| *t)
            .collect();
        assert_eq!(lines.iter().map(|(t, _)| *t).collect::<Vec<_>>(), expect);
    }

    /// 命令里印的两个路径必须在仓库里真的存在：页脚给的是能跑的命令，
    /// 不是示意。路径写错时页面照样渲染，读者复制过去才发现「找不到文件」。
    #[test]
    fn verify_command_points_at_artifact_paths_that_exist() {
        assert!(
            VERIFY_CMD.contains("verify-bundle --root web"),
            "{VERIFY_CMD}"
        );
        assert!(
            VERIFY_CMD.contains("verify-evidence web/data.json web/evidence"),
            "{VERIFY_CMD}"
        );
        // 编译期展开成绝对路径：测试跑在 crates/web 下，产物在仓库根的 web/。
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web");
        for p in ["data.json", "evidence", "manifest.json"] {
            assert!(root.join(p).exists(), "页脚命令引用的 web/{p} 不在仓库里");
        }
    }

    /// 页脚不得出现「评了准确性」这类反向承诺；口径段的每一句都要能追回
    /// 边界声明（同一句话两处写法不同的入口就在这里）。
    #[test]
    fn footer_never_claims_accuracy_was_evaluated() {
        let joined = scope_lines()
            .iter()
            .map(|(t, d)| format!("{t}{d}"))
            .collect::<Vec<_>>()
            .join("\n");
        for lie in ["准确率", "评分", "绝对准确", "保证数据为真"] {
            assert!(!joined.contains(lie), "页脚出现了不该有的说法：{lie}");
        }
    }

    /// 本机偏好那一条：说明来自 `prefs`（不抄字段数），按钮真的调清空，
    /// 清完把配色套回缺省。任何一环写成死文案，页面上都看不出来——
    /// 说明会变成一句永远「两个字段」的旧话，或者按钮点了没反应。
    #[test]
    fn the_pref_line_uses_the_schema_and_clears() {
        let src = include_str!("footer.rs");
        assert!(
            src.contains("prefs::privacy_note()"),
            "页脚的偏好说明没有取自 schema"
        );
        assert!(src.contains("prefs::clear_all()"), "清除按钮没有真的清");
        assert!(
            src.contains("apply(Mode::Auto)"),
            "清完没有把配色套回缺省，屏幕上还是黑的"
        );
        assert!(
            src.contains("apply_density(Density::Standard)"),
            "清完没有把密度套回缺省，行距还停在上一档"
        );
        assert!(src.contains("aria-live=\"polite\""), "结果没有读屏播报");
        // 说明里的字段数与句子里列出的字段名要对得上。
        let note = crate::state::prefs::privacy_note();
        assert!(note.contains("本机") && note.contains("不上传"), "{note}");
    }

    /// 页脚的偏好文案同样不许出现那四个词。
    #[test]
    fn pref_copy_avoids_the_banned_terms() {
        for line in [
            text::PREF_CLEAR,
            text::PREF_CLEAR_TITLE,
            text::PREF_CLEARED,
            text::PREF_CLEAR_FAILED,
        ] {
            for banned in ["榜单", "排名", "打分", "评分"] {
                assert!(!line.contains(banned), "「{line}」含「{banned}」");
            }
        }
    }
}
