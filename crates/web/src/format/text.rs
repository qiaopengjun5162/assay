//! 文本：按字素簇截断、省略策略。
//!
//! 归 W077 所有。不引外部 crate：`format` 层刻意保持零依赖（纯函数、不读环境），
//! 而这里要做的只是「别把用户看到的一个字切两半」——用一组窄而明确的 Unicode
//! 区间就够覆盖本项目实际会遇到的中英文、emoji 与组合音标。
//!
//! 三件事必须分清：
//!   - **字节**（`str` 的索引）永远不能拿来切中文；
//!   - **标量值**（`char`）会把 `e` + 组合重音切成两半，也会把 ZWJ emoji 拆开；
//!   - **显示列宽**又不等于字素数：一个汉字占两列，一个 ASCII 字母占一列。
//!
//! 所以先按字素簇分组，再按列宽累加，最后按「列」截断。
//!
//! 本模块是给后续视图任务用的纯函数库，接线前没有任何运行时调用方；CI 的
//! `clippy -D warnings` 会把「没人调用」判成错误，这里显式豁免整个模块，
//! 而不是把 API 塞进 `#[cfg(test)]`——那样接线时还得回来改一遍可见性。
#![allow(dead_code)]

/// 省略号占一列。用 `…` 而不是 `...`：后者在等宽字体里占三列，预算会失准。
const ELLIPSIS: char = '…';
const ELLIPSIS_WIDTH: usize = 1;

/// 组合标记：跟在基字后面，不能单独成簇。
///
/// 覆盖常见阻挡符号（U+0300–U+036F）、组合标记补充与扩展区、以及希伯来/阿拉伯
/// 的附加符号。不追求 Unicode 全表——这里是显示截断，不是文本处理库。
fn is_combining(c: char) -> bool {
    let u = c as u32;
    matches!(u,
        0x0300..=0x036F // Combining Diacritical Marks
      | 0x0483..=0x0489 // Cyrillic combining
      | 0x0591..=0x05BD | 0x05BF | 0x05C1..=0x05C2 | 0x05C4..=0x05C5 | 0x05C7
      | 0x0610..=0x061A | 0x064B..=0x065F | 0x0670 | 0x06D6..=0x06DC
      | 0x1AB0..=0x1AFF // Combining Diacritical Marks Extended
      | 0x1DC0..=0x1DFF // Combining Diacritical Marks Supplement
      | 0x20D0..=0x20FF // Combining Marks for Symbols
      | 0xFE20..=0xFE2F // Combining Half Marks
    )
}

/// 变体选择符（含 emoji 的 FE0F）：紧跟基字，决定渲染成文字还是图形。
fn is_variation_selector(c: char) -> bool {
    let u = c as u32;
    (0xFE00..=0xFE0F).contains(&u) || (0xE0100..=0xE01EF).contains(&u)
}

/// emoji 肤色修饰符：必须和前面的人形 emoji 留在同一簇。
fn is_skin_tone(c: char) -> bool {
    (0x1F3FB..=0x1F3FF).contains(&(c as u32))
}

/// 区域指示符（国旗字母）：两两配对才是一个旗 emoji。
fn is_regional_indicator(c: char) -> bool {
    (0x1F1E6..=0x1F1FF).contains(&(c as u32))
}

/// 零宽连接符：`👩‍💻` 这类序列靠它把几个 emoji 粘成一个字素。
const ZWJ: char = '\u{200D}';

/// 把字符串切成「用户眼里的一格」。
///
/// 规则按出现频率排：先吃基字后面的组合/变体/肤色，再处理 ZWJ 粘连与国旗配对。
/// 返回值是原字符串的切片，不分配新 String。
pub fn graphemes(s: &str) -> Vec<&str> {
    let chars: Vec<(usize, char)> = s.char_indices().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let start = chars[i].0;
        let is_ri = is_regional_indicator(chars[i].1);
        i += 1;

        // 基字后紧跟的组合标记 / 变体选择符 / 肤色，全部吞进当前簇。
        while i < chars.len() {
            let c = chars[i].1;
            if is_combining(c) || is_variation_selector(c) || is_skin_tone(c) {
                i += 1;
            } else {
                break;
            }
        }

        // ZWJ：把后面的整簇接上来。对方簇里的组合标记也一起吃掉。
        while i < chars.len() && chars[i].1 == ZWJ {
            i += 1;
            if i >= chars.len() {
                break;
            }
            i += 1; // ZWJ 后面的基字
            while i < chars.len()
                && (is_combining(chars[i].1)
                    || is_variation_selector(chars[i].1)
                    || is_skin_tone(chars[i].1))
            {
                i += 1;
            }
        }

        // 区域指示符两两成簇；落单的按一簇处理，不会被切在中间。
        if is_ri && i < chars.len() && is_regional_indicator(chars[i].1) {
            i += 1;
        }

        let stop = if i < chars.len() { chars[i].0 } else { s.len() };
        out.push(&s[start..stop]);
    }
    out
}

/// 一个 Unicode 标量在等宽字体里占几列。
///
/// 全角/宽字符记 2，其余记 1。覆盖 CJK、全角 ASCII、韩文、假名与常见 emoji：
/// 这些正是本项目页面上会出现且宽度容易算错的部分。
pub fn char_width(c: char) -> usize {
    let u = c as u32;
    if matches!(u,
        0x1100..=0x115F        // Hangul Jamo
      | 0x2329..=0x232A        // 〈〉
      | 0x2E80..=0xA4CF        // CJK 部首 / 汉字 / 注音（含扩展 A）
      | 0xAC00..=0xD7A3        // Hangul 音节
      | 0xF900..=0xFAFF        // CJK 兼容汉字
      | 0xFE10..=0xFE19        // 竖排标点
      | 0xFE30..=0xFE6F        // CJK 兼容形式
      | 0xFF00..=0xFF60        // 全角 ASCII
      | 0xFFE0..=0xFFE6        // 全角符号
      | 0x1F300..=0x1FAFF      // emoji 与主平面外符号
      | 0x20000..=0x3FFFD      // CJK 扩展 B 及以后
    ) {
        2
    } else {
        1
    }
}

/// 一个字素簇的显示列宽 = 簇内非组合字符里最宽的那个。
///
/// `é`（e + 组合重音）是一列而不是两列：组合标记自己不占列。ZWJ 序列里的每个
/// emoji 都占两列，但显示上是一个图，取最大值即可，不重复累加。
pub fn grapheme_width(g: &str) -> usize {
    g.chars()
        .filter(|c| !is_combining(*c) && !is_variation_selector(*c) && *c != ZWJ)
        .map(char_width)
        .max()
        .unwrap_or(1)
}

/// 按显示列宽截断，超限时在末尾放一个省略号。
///
/// 返回值保证 `display_width(结果) <= max_cols`；`max_cols` 小于省略号宽度时
/// 返回空串而不是 panic——列宽来自调用方，不该让它把页面整段打崩。
pub fn truncate(s: &str, max_cols: usize) -> String {
    if max_cols < ELLIPSIS_WIDTH {
        return String::new();
    }
    let clusters = graphemes(s);
    let total: usize = clusters.iter().map(|g| grapheme_width(g)).sum();
    if total <= max_cols {
        return s.to_string();
    }

    let budget = max_cols - ELLIPSIS_WIDTH;
    let mut used = 0usize;
    let mut end_byte = 0usize;
    for g in &clusters {
        let w = grapheme_width(g);
        if used + w > budget {
            break;
        }
        used += w;
        end_byte += g.len();
    }
    let mut out = String::with_capacity(end_byte + ELLIPSIS.len_utf8());
    out.push_str(&s[..end_byte]);
    out.push(ELLIPSIS);
    out
}

/// 显示列宽：截断门禁用它做断言，也供视图决定要不要加 `title`。
pub fn display_width(s: &str) -> usize {
    graphemes(s).iter().map(|g| grapheme_width(g)).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combining_marks_stay_with_their_base() {
        // e + U+0301 是一个字素；按字节或按 char 切都会把重音丢在下一半。
        let s = "e\u{0301}";
        let g = graphemes(s);
        assert_eq!(g.len(), 1, "组合重音必须和基字同簇：{g:?}");
        assert_eq!(g[0], s);
        assert_eq!(grapheme_width(s), 1, "组合标记自己不占列");
    }

    #[test]
    fn emoji_sequences_are_never_split() {
        for s in ["👩‍💻", "👍🏽", "❤️", "🇨🇳"] {
            let g = graphemes(s);
            assert_eq!(g.len(), 1, "{s} 被切开了：{g:?}");
            assert_eq!(g[0], s);
        }
    }

    #[test]
    fn fullwidth_characters_count_two_columns() {
        assert_eq!(char_width('中'), 2);
        assert_eq!(char_width('Ａ'), 2);
        assert_eq!(char_width('あ'), 2);
        assert_eq!(char_width('A'), 1);
        assert_eq!(display_width("中文"), 4);
        assert_eq!(display_width("中A"), 3);
    }

    #[test]
    fn truncation_never_exceeds_column_budget() {
        let long = "a".repeat(100);
        let cases: &[(&str, usize)] = &[
            ("中文混排ABC", 5),
            ("e\u{0301}abcdef", 3),
            ("👩‍💻🇨🇳ab", 3),
            (&long, 7),
        ];
        for &(s, max) in cases {
            let out = truncate(s, max);
            assert!(
                display_width(&out) <= max,
                "{s:?} 截到 {max} 列得到 {out:?}，实际 {} 列",
                display_width(&out)
            );
        }
    }

    #[test]
    fn truncation_does_not_cut_a_cluster_in_half() {
        let out = truncate("e\u{0301}abcdef", 2);
        // 预算 2 列 = 1 列内容 + 1 列省略号；`é` 必须完整留下。
        assert_eq!(out, "e\u{0301}…", "组合字符被切断：{out:?}");

        let out = truncate("🇨🇳中文", 3);
        assert_eq!(out, "🇨🇳…", "国旗 emoji 被切断：{out:?}");
    }

    #[test]
    fn short_text_is_returned_verbatim() {
        for (s, max) in [("abc", 8), ("中文", 4), ("👩‍💻", 2)] {
            assert_eq!(truncate(s, max), s, "没超宽就不该加省略号");
        }
    }

    #[test]
    fn zero_budget_is_empty_not_panic() {
        assert_eq!(truncate("中文", 0), "");
        assert_eq!(truncate("中文", 1), "…");
    }
}
