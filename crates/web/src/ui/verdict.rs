//! 结论卡：只下「符合声明 / 不符合声明 / 没测到」三种判断。
//!
//! 归 W040 所有。项目的对外口径是「准确性明确不评价」：能核对的只有「页面声明
//! 的字段与实际样例对不对得上」，不能说「质量差」「基本可用」这类评价。措辞一旦
//! 散在视图里，改一次口径就得翻遍所有页面；这里把它收成常量，测试扫描本模块，
//! 谁往里塞回一个评价词就当场红。
//!
//! 接线说明：`views/detail.rs`（W039）已经全部接上，所以本模块不再豁免
//! `dead_code`——常量一旦没人用就会当场红，不会悄悄留在库里。

use crate::ui::copy::verdict as text;

/// 核对通过：声明字段与实际样例一致，没有发现全空列，也没有中断。
pub const CONFORMS: &str = text::CONFORMS;

/// 核对不通过：字段对不上、出现全空列，或平台中途停止。只陈述事实，不评价质量。
pub const DEVIATES: &str = text::DEVIATES;

/// 没有可测的东西：既不给字段清单也不给样例行。不是「基本可用」，更不是通过。
pub const NOT_MEASURED: &str = text::NOT_MEASURED;

/// 结论卡上的范围声明：事实标记是排序用的，不是分数。
pub const SCOPE_NOTE: &str = text::SCOPE_NOTE;

/// 证据入口的按钮文案。结论必须带一条能当场复核的链接，不能只给一句话。
pub const EVIDENCE_ACTION: &str = text::EVIDENCE_ACTION;

/// 存证轨的徽标：这一段的数字都落过盘、算过哈希、能逐字节复核。
///
/// 与实时面板的「实时·未存证」是一对：同一页上两条轨各带各的，读者才分得清哪句
/// 能拿去复核。
pub const STORED_BADGE: &str = text::STORED_BADGE;

/// 「可复核」凭什么：原始响应在证据里、算过 SHA-256、报告印的是同一份哈希。
pub const STORED_NOTE: &str = text::STORED_NOTE;

#[cfg(test)]
mod tests {
    use super::*;

    const VERDICT_CSS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/style/components/verdict.css");

    /// 这些词一出现，就把「只核对声明、不评价准确性」的承诺变成了一句空话。
    /// 按整串扫描常量取值——「不评价准确性」本身必须能出现，所以不能禁「评价」。
    const BANNED: [&str; 8] = [
        "质量差",
        "质量好",
        "基本可用",
        "问题较多",
        "优秀",
        "糟糕",
        "评分高",
        "评分低",
    ];

    #[test]
    fn verdicts_are_the_only_two_judgments() {
        for banned in BANNED {
            for (name, value) in [
                ("CONFORMS", CONFORMS),
                ("DEVIATES", DEVIATES),
                ("NOT_MEASURED", NOT_MEASURED),
                ("SCOPE_NOTE", SCOPE_NOTE),
                ("EVIDENCE_ACTION", EVIDENCE_ACTION),
                // 双轨标注也印在结论卡上，同样不许带评价词。
                ("STORED_BADGE", STORED_BADGE),
                ("STORED_NOTE", STORED_NOTE),
            ] {
                assert!(
                    !value.contains(banned),
                    "常量 {name} 里出现了评价性措辞「{banned}」：{value}"
                );
            }
        }
    }

    #[test]
    fn pass_and_fail_are_distinct_and_unambiguous() {
        assert_ne!(CONFORMS, DEVIATES);
        assert_ne!(CONFORMS, NOT_MEASURED);
        assert_ne!(DEVIATES, NOT_MEASURED);
        // 「符合声明」说的是「和声明一致」，不是「数据是真的」——字面上不能出现后者。
        for value in [CONFORMS, DEVIATES, NOT_MEASURED] {
            assert!(!value.contains("真实"), "结论不得暗示判了数据真假：{value}");
            assert!(!value.contains("准确"), "结论不得暗示评了准确性：{value}");
        }
    }

    #[test]
    fn every_verdict_has_a_matching_css_state() {
        let css = std::fs::read_to_string(VERDICT_CSS).expect("读取 verdict.css 失败");
        // 三种结论分别对应默认（通过）、.bad、.na；缺一种样式，结论就只剩文字。
        assert!(css.contains(".verdict {"), "缺少通过态样式");
        assert!(css.contains(".verdict.bad"), "缺少不符合声明的样式");
        assert!(css.contains(".verdict.na"), "缺少没测到的样式");
        assert!(
            css.contains("border-left-color: var(--muted)"),
            "「没测到」不能用绿色或红色——没查不是通过，也不是不符合"
        );
    }

    #[test]
    fn verdict_card_carries_an_evidence_action() {
        assert!(
            EVIDENCE_ACTION.contains("证据"),
            "结论卡必须带证据入口：{EVIDENCE_ACTION}"
        );
        assert!(
            SCOPE_NOTE.contains("不是评分") && SCOPE_NOTE.contains("准确性不在评价范围内"),
            "范围声明被改弱了：{SCOPE_NOTE}"
        );
    }
}
