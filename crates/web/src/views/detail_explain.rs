//! 详情页：AI 解读与边界标注。
//!
//! 归 W047 所有。模型生成的文字最容易被读成结论：这一块必须有固定标注，
//! 且不能不显示。标注文案与「没有解读」的兜底都收在常量里，视图只引用，
//! 不自己拼——否则同一句免责声明在两个视图里会各写一遍，改一处漏一处。
//!
//! 解读文本不参与任何计数：它只是给人读的一段话，`explain_count` 数的是
//! 「有几条带解读」，不是解读文本里出现了多少个数字。

use crate::ui::copy::detail as text;

/// 固定标注：模型生成，不是结论。任何解读出现时都必须带上这一句。
/// 文案在 `copy::detail::AI_DISCLAIMER`。
pub const DISCLAIMER: &str = text::AI_DISCLAIMER;

/// 解读缺失时的兜底文案。区块不能因为没解读就整个消失——读者会以为
/// 「这一条没问题」，而真实情况是「这一条没生成解读」。文案在 `copy::detail`。
pub const NO_EXPLAIN: &str = text::AI_NONE;

/// 区块标题固定写「AI 解读」，不随状态变化。文案在 `copy::detail`。
pub const SECTION_TITLE: &str = text::AI_TITLE;

#[cfg(test)]
mod tests {
    use super::{DISCLAIMER, NO_EXPLAIN, SECTION_TITLE};
    use crate::ui::copy::detail as text;

    #[test]
    fn disclaimer_names_source_and_non_conclusion() {
        // 标注要说清两件事：谁生成的（模型）、是不是结论（不是）。
        assert!(DISCLAIMER.contains("模型生成"), "标注必须点明来源");
        assert!(
            DISCLAIMER.contains("对不上就重写") || DISCLAIMER.contains("不合格不展示"),
            "标注必须说清它没经过结论级校验"
        );
        assert!(!DISCLAIMER.is_empty());
    }

    #[test]
    fn missing_explanation_has_explicit_text() {
        assert_eq!(NO_EXPLAIN, text::AI_NONE);
        assert!(!NO_EXPLAIN.is_empty());
    }

    #[test]
    fn section_title_is_stable() {
        assert_eq!(SECTION_TITLE, text::AI_TITLE);
    }
}
