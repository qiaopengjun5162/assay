//! 命中高亮：切分与落点。
//!
//! 归 W030 所有。输入一段文本和一个查询，输出**覆盖整串**的片段序列：每段带一段
//! 原文切片和「中没中」，渲染层负责把命中段包成 `<mark>`。
//!
//! **为什么返回结构而不是拼好的 HTML 字符串**：拼串意味着要把原文插进 HTML，
//! 转义的责任就落到了这个纯函数身上——它既不知道调用方把结果塞进的是文本节点
//! 还是属性，也没法保证后来的人不直接把返回值写进 `innerHTML`。切成区间之后，
//! 原文永远是原文，转义由 Leptos 的文本节点做一次。
//!
//! **为什么复用 `index` 的切法**：词元只有一套切法（[`query_terms`]）。高亮若自己
//! 再切一遍，两份切法迟早在某天分叉：列表说「这条命中」，行里却一个 `<mark>` 都没有，
//! 用户看到的是「筛出来了，但为什么？」——不报错，只是白筛一次。
//!
//! 三条实现约束，都有单测钉着：
//!
//! 1. **片段拼起来必须等于原文**。漏一个字节就是页面上缺字，而缺字既不报错，
//!    也不容易在二十来个字的标题里被看出来；
//! 2. **命中区间先合并再画**。中文按二元组切，查「宁波市」拿到的「宁波」与「波市」
//!    是两段互相重叠的区间——不合并就会画成两个首尾相接的底纹；
//! 3. **最多标三段**。标题只有十几二十个字，标满五处之后整行变成色块，
//!    读者反而看不出究竟哪儿命中。多出来的命中不标，但仍按原文渲染。

use crate::select::index::query_terms;

/// 一行里最多标几段。多出来的不标，不是「没命中」。
const MAX_RUNS: usize = 3;

/// 切出来的一段：`text` 是原文的切片，`hit` 为真表示这段该包成 `<mark>`。
///
/// 借原文而不是拷一份 `String`：片段总是原文的连续切片，拷贝只会多一处
/// 可能与原文不同步的地方。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Segment<'a> {
    pub text: &'a str,
    pub hit: bool,
}

/// 把 `text` 按 `query` 切成「命中 / 不命中」交替的片段。
///
/// 返回的片段**拼起来正好等于 `text`**，包括没命中任何词的整串。空查询、纯标点
/// 查询返回**零个命中段**（整串仍作为一段返回）：调用方不需要为「没搜索」写分支，
/// 也不会有「空查询把整行标黄」这种后果。
pub fn segments<'a>(text: &'a str, query: &str) -> Vec<Segment<'a>> {
    let runs = hit_runs(text, &query_terms(query));
    if runs.is_empty() {
        return vec![Segment { text, hit: false }];
    }
    let mut out = Vec::with_capacity(runs.len() * 2 + 1);
    let mut cursor = 0;
    for (start, end) in runs {
        if cursor < start {
            out.push(Segment {
                text: &text[cursor..start],
                hit: false,
            });
        }
        out.push(Segment {
            text: &text[start..end],
            hit: true,
        });
        cursor = end;
    }
    if cursor < text.len() {
        out.push(Segment {
            text: &text[cursor..],
            hit: false,
        });
    }
    out
}

/// 命中的字节区间：升序、互不重叠、至多 [`MAX_RUNS`] 段。
fn hit_runs(text: &str, terms: &[String]) -> Vec<(usize, usize)> {
    if text.is_empty() || terms.is_empty() {
        return Vec::new();
    }
    let folded = fold(text);
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for term in terms {
        if term.is_empty() {
            continue;
        }
        let mut from = 0;
        while from < folded.len() {
            let Some(rel) = folded[from..].find(term.as_str()) else {
                break;
            };
            let start = from + rel;
            let end = start + term.len();
            if starts_a_word(&folded, term, start) {
                runs.push((start, end));
            }
            // 从**下一个字符**接着找，不是从词尾：中文二元组天然互相重叠
            // （「宁波」「波市」），按词长跳会漏掉紧邻的那一段。
            from = start + char_len_at(&folded, start);
        }
    }
    merge(runs, MAX_RUNS)
}

/// 大小写抹平，**字节长度不变**。
///
/// 只动 ASCII 大小写（每个字符仍是 1 个字节），于是在这里算出的偏移可以直接
/// 拿去切原文——换成 `to_lowercase` 就会遇到一个字符变几个字节的情况
/// （`İ` 之类），偏移全部错位，切出来的片段会从字符中间断开。
fn fold(text: &str) -> String {
    text.chars().map(|c| c.to_ascii_lowercase()).collect()
}

/// 英文与数字按**前缀**建表（见 [`crate::select::index`]），所以只有落在词首的
/// 那一段才算命中：`pub` 在 `Public` 里算，在 `republic` 里不算——否则行里会
/// 亮出一段跟查询八竿子打不着的底纹，用户点开详情还找不到它。
///
/// 中文词元没有词边界可言，一律放行。
fn starts_a_word(text: &str, term: &str, start: usize) -> bool {
    if !term.chars().all(|c| c.is_ascii_alphanumeric()) {
        return true;
    }
    text[..start]
        .chars()
        .next_back()
        .is_none_or(|c| !c.is_ascii_alphanumeric())
}

/// `text[at..]` 第一个字符的字节长度。`at` 一定落在字符边界上
/// （它来自一次 UTF-8 子串匹配的起点），所以这里不会取到半个字符。
fn char_len_at(text: &str, at: usize) -> usize {
    text[at..].chars().next().map_or(1, char::len_utf8)
}

/// 排序、合并、截断。
///
/// 合并的判据是 `start <= 上一段的 end`，相邻也算：`公安` 与紧随其后的 `数据`
/// 拼成一块底纹，比两个紧贴的色块干净，也更接近读者心里「这一串都中」的印象。
fn merge(mut runs: Vec<(usize, usize)>, cap: usize) -> Vec<(usize, usize)> {
    runs.sort_unstable();
    let mut out: Vec<(usize, usize)> = Vec::with_capacity(runs.len());
    for (start, end) in runs {
        match out.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => out.push((start, end)),
        }
    }
    // 排序之后再截断 = 保留最靠前的几处。超出部分不标，但文字照旧渲染。
    out.truncate(cap);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 只取命中段的原文。
    fn hits<'a>(segs: &[Segment<'a>]) -> Vec<&'a str> {
        segs.iter().filter(|s| s.hit).map(|s| s.text).collect()
    }

    /// 片段拼回去必须一字不差。这是全部用例的公共前提：漏字不报错，
    /// 只能靠这条断言抓。
    fn assert_tiles(text: &str, segs: &[Segment<'_>]) {
        let joined: String = segs.iter().map(|s| s.text).collect();
        assert_eq!(joined, text, "片段拼起来少了字");
    }

    #[test]
    fn a_whole_word_query_marks_the_whole_word() {
        // 「宁波市」切成「宁波」与「波市」两段重叠区间，合并后是一个完整的词。
        let segs = segments("宁波市公安数据", "宁波市");
        assert_eq!(hits(&segs), vec!["宁波市"]);
        assert_tiles("宁波市公安数据", &segs);
    }

    #[test]
    fn two_terms_far_apart_mark_two_runs() {
        let text = "宁波市公安交通数据";
        let segs = segments(text, "公安 数据");
        assert_eq!(hits(&segs), vec!["公安", "数据"]);
        assert_tiles(text, &segs);
    }

    #[test]
    fn adjacent_runs_merge_into_one() {
        // 两个词元紧挨着：合成一块底纹比两个贴在一起的色块干净。
        let segs = segments("公安数据", "公安 数据");
        assert_eq!(hits(&segs), vec!["公安数据"]);
    }

    #[test]
    fn runs_never_overlap_and_tile_the_text() {
        // 各种字符边界都过一遍：中文、英文、emoji（分隔符）、标点。
        let cases = [
            ("宁波市公安交通数据", "公安 数据"),
            ("数据🚀公安数据", "数据"),
            ("Public Budget 2025", "pub bud"),
            ("<b>公安</b>", "公安"),
            ("只有中文没有英文", "英文"),
        ];
        for (text, query) in cases {
            let segs = segments(text, query);
            assert_tiles(text, &segs);
            let mut last_end = 0;
            for seg in &segs {
                assert!(!seg.text.is_empty(), "{text} / {query} 切出了空段");
                let start = seg.text.as_ptr() as usize - text.as_ptr() as usize;
                assert_eq!(start, last_end, "{text} / {query} 片段之间有缝");
                last_end = start + seg.text.len();
            }
            assert_eq!(last_end, text.len(), "{text} / {query} 没盖到末尾");
        }
    }

    #[test]
    fn an_empty_query_marks_nothing() {
        for query in ["", "   ", "，。、"] {
            let segs = segments("宁波市公安数据", query);
            assert!(hits(&segs).is_empty(), "{query:?} 不该标任何段");
            // 整串仍作为一段返回：渲染层不需要为「没搜索」写分支。
            assert_eq!(segs.len(), 1);
            assert_tiles("宁波市公安数据", &segs);
        }
    }

    #[test]
    fn at_most_three_runs_are_marked() {
        let text = "甲数据乙数据丙数据丁数据戊数据";
        let segs = segments(text, "数据");
        assert_eq!(hits(&segs).len(), MAX_RUNS, "五处只标前三处");
        // 没标的那些字照旧在，只是不再包 mark——不能为了省一个底纹就吞字。
        assert_tiles(text, &segs);
        assert!(segs.iter().filter(|s| !s.hit).count() >= 2);
    }

    #[test]
    fn an_english_prefix_marks_only_word_starts() {
        // `republic` 里也有 `pub`，但它不是词首：标出来就是一处查不到的底纹。
        let segs = segments("Public budget republic", "pub");
        assert_eq!(hits(&segs), vec!["Pub"]);
        assert_tiles("Public budget republic", &segs);
    }

    #[test]
    fn case_differences_do_not_move_the_offsets() {
        // 大小写抹平只借不改：切出来的是**原文**的字，不是折叠后的。
        let segs = segments("PUBLIC Budget", "public");
        assert_eq!(hits(&segs), vec!["PUBLIC"]);
        assert_tiles("PUBLIC Budget", &segs);
    }

    #[test]
    fn markup_in_the_text_stays_plain_text() {
        // 数据集名里出现 `<` 时，它只是普通字符：返回值是切片，不是 HTML。
        let text = "<b>公安</b>";
        let segs = segments(text, "公安");
        assert_eq!(hits(&segs), vec!["公安"]);
        assert_tiles(text, &segs);
        assert_eq!(segs[0].text, "<b>", "尖括号留在命中段外面，原样渲染");
    }

    #[test]
    fn a_single_character_query_marks_every_occurrence_up_to_three() {
        let segs = segments("公安局公安", "公");
        assert_eq!(hits(&segs), vec!["公", "公"]);
        assert_tiles("公安局公安", &segs);
    }
}
