//! 搜索索引：中文二元组的建表与查询。
//!
//! 归 W028 所有；W029 把命中从「一个行号」扩成「行号 + 命中在哪个字段」——
//! 排序要按字段分档，光有行号排不了。
//!
//! **为什么不继续用 `contains`**：`views/board.rs` 现在是「全表扫一遍，名称或部门里
//! 含这整串就算命中」，两个后果用户都看得见：
//!
//! 1. 中文只能整串命中。搜「公安 宁波」一条都找不到——没有哪条名称里带空格；
//! 2. 英文只能整串命中。搜 `pub` 找不到 `Public Budget`，用户得把单词打全。
//!
//! 这里建的是**倒排表**：
//!
//! - 中文按**二元组**切（`宁波市` → `宁波` / `波市`），另把每个字单独登记一份，
//!   于是单字查询也命中；
//! - 英文与数字按词切，把每个**前缀**都登记进去（`public` → `p` … `public`）；
//! - 查询切出同样的词元，要求**每个词元都命中**（词元之间是与）。这就是
//!   「公安 宁波」比「宁波」更窄、而不是更宽的原因。
//!
//! 中文走二元组而不是分词：这个仓库没有词典，也不能联网（离线可跑是硬约束）。
//! 二元组的召回对中文够用，代价是多一点误命中——那交给 W029 的字段权重收口，
//! 不在这里塞一张停用词表（第二份口径）。
//!
//! **500 行的规模谈性能是虚的**（建表在毫秒内，单测钉着上限），真正的理由是
//! 「一次建好、反复查」：用户每输入一个字只拿现成的表查，行变了才重建。
//!
//! 只覆盖中日韩统一表意文字与 ASCII 字母数字：产物里是中文与英文，其余字符
//! （全角标点、日文假名、emoji）一律当分隔符，不猜。

use std::collections::BTreeMap;

/// 一行里可以被搜的三段文本。说明（AI 解读正文）可能为空字符串。
#[derive(Debug, Default)]
struct Texts {
    name: String,
    dept: String,
    note: String,
}

/// 命中出现在哪些字段。
///
/// 三个布尔而不是一个「最强字段」的枚举：同一行可以同时在名称和部门里命中，
/// 排序只看最强的那一档，但 W030 的高亮要按段画，得知道每一段中没中。
/// 谁强谁弱是 [`crate::select::rank`] 的事，这里只报事实。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Fields {
    pub name: bool,
    pub dept: bool,
    pub note: bool,
}

/// 一条命中：行号 + 命中落在哪些字段。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    pub doc: usize,
    pub fields: Fields,
}

/// 词元 → 出现过的行号（升序，同一行出现两次就有两条）。
#[derive(Debug, Default)]
pub struct Index {
    terms: BTreeMap<String, Vec<usize>>,
    /// 按行号存三段原文。只给命中的那几行判字段，所以不做「每字段一张倒排表」：
    /// 那要把表结构乘三份，换来的只是省一次重切。
    texts: Vec<Texts>,
}

impl Index {
    /// 按顺序给每一行建表。行号就是这里遍历的下标，`search` 原样返回。
    ///
    /// 三个字段都进表：说明（AI 解读正文）里有「停更」「样例全为空」这类词，
    /// 它们在名称和部门里根本不出现——不建进表，搜「停更」就是零结果。
    pub fn build<I, S, T, U>(rows: I) -> Self
    where
        I: IntoIterator<Item = (S, T, U)>,
        S: AsRef<str>,
        T: AsRef<str>,
        U: AsRef<str>,
    {
        let mut index = Index::default();
        for (doc, (name, dept, note)) in rows.into_iter().enumerate() {
            let texts = Texts {
                name: name.as_ref().to_string(),
                dept: dept.as_ref().to_string(),
                note: note.as_ref().to_string(),
            };
            for field in [&texts.name, &texts.dept, &texts.note] {
                for term in index_terms(field) {
                    index.terms.entry(term).or_default().push(doc);
                }
            }
            index.texts.push(texts);
        }
        index
    }

    /// 每个词元都必须命中；空查询返回空结果，不返回全量。
    ///
    /// 空查询返回全量是另一种产品（「浏览」而不是「搜索」），由调用方自己决定要不要
    /// 在关键词为空时直接不筛。放在这里会让「没输入」和「搜不到」长得一样。
    ///
    /// 返回顺序是建表顺序（升序），不是相关度顺序——相关度是
    /// [`crate::select::rank`] 的事，而它需要一个稳定、可预期的输入。
    pub fn search(&self, query: &str) -> Vec<Hit> {
        let terms = query_terms(query);
        let Some(first) = terms.first() else {
            return Vec::new();
        };
        let Some(postings) = self.terms.get(first) else {
            return Vec::new();
        };
        let mut hits = postings.clone();
        for term in &terms[1..] {
            // 有一个词元从没出现过，交集必然为空。
            let Some(postings) = self.terms.get(term) else {
                return Vec::new();
            };
            hits.retain(|doc| postings.contains(doc));
        }
        // 建表时行号是升序压进去的，所以这里通常已经是升序且唯一的；
        // 同一行的多个字段、多个词元各压一条的重复项在这里收口。
        hits.sort_unstable();
        hits.dedup();
        hits.into_iter()
            .map(|doc| Hit {
                doc,
                fields: Fields {
                    name: contains_all(&self.texts[doc].name, &terms),
                    dept: contains_all(&self.texts[doc].dept, &terms),
                    note: contains_all(&self.texts[doc].note, &terms),
                },
            })
            .collect()
    }
}

/// 这段文本是不是**每一个**词元都含。用同一套切法重切，避免判据与建表分叉：
/// 哪天切法变了，字段判定跟着一起变，不会变成两套口径。
fn contains_all(text: &str, terms: &[String]) -> bool {
    let own = index_terms(text);
    terms.iter().all(|t| own.contains(t))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    /// 中日韩统一表意文字（含扩展 A 与兼容表意文字）。
    Cjk,
    /// ASCII 字母与数字：按词切、按前缀登记。
    Word,
    /// 其余都是分隔符：空白、标点、emoji。
    Sep,
}

// 名字刻意不叫 `classify`：那是 `scoring` 里给**数据集字段**分类的那个函数，
// `invariants.toml` 的不变量 1 就是用一个带 `fn ` 前缀的字面量守住「只有一处实现」的。
// 这里再写一个同名函数，门禁当场判成实现被复制了一份；而门禁读的是文本，
// 分不清「给字段分类」和「给字符分类」——所以连注释里都不能写出那个字面量。
fn char_class(c: char) -> Class {
    if matches!(c, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}') {
        Class::Cjk
    } else if c.is_ascii_alphanumeric() {
        Class::Word
    } else {
        Class::Sep
    }
}

enum Token {
    Cjk(Vec<char>),
    Word(String),
}

/// 把文本切成连续的同类段。大小写在切的时候就抹平：搜索不区分大小写，
/// 而建表与查询必须用同一套切法，否则两边切出来的词元对不上。
fn tokens(text: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut buf = String::new();
    let mut kind = Class::Sep;
    for c in text.chars() {
        let k = char_class(c);
        if k != kind {
            flush(&mut out, kind, &mut buf);
            kind = k;
        }
        if k != Class::Sep {
            buf.push(c.to_ascii_lowercase());
        }
    }
    flush(&mut out, kind, &mut buf);
    out
}

fn flush(out: &mut Vec<Token>, kind: Class, buf: &mut String) {
    if buf.is_empty() {
        return;
    }
    match kind {
        Class::Cjk => out.push(Token::Cjk(buf.chars().collect())),
        Class::Word => out.push(Token::Word(buf.clone())),
        Class::Sep => {}
    }
    buf.clear();
}

/// 建表用：中文单字 + 二元组；英文与数字的每个前缀。
fn index_terms(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for token in tokens(text) {
        match token {
            Token::Cjk(chars) => {
                for c in &chars {
                    out.push(c.to_string());
                }
                for pair in chars.windows(2) {
                    out.push(pair.iter().collect());
                }
            }
            Token::Word(word) => {
                for n in 1..=word.len() {
                    out.push(word[..n].to_string());
                }
            }
        }
    }
    out
}

/// 查询用：中文只切二元组（单字段查单字表）。查询也切单字会让「公安」退化成
/// 「公」与「安」两个词元的与——不连续的「公……安」也会命中，等于把误命中放大。
///
/// `pub(crate)` 是给 W030 的命中高亮用的：它要标的那几段必须与这里切出来的
/// 词元一一对应。高亮自己再切一遍，就会有一天出现「列表说命中、行里没标」——
/// 两份切法都不报错，只是给出两个答案。
pub(crate) fn query_terms(query: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for token in tokens(query) {
        match token {
            Token::Cjk(chars) => {
                if chars.len() < 2 {
                    out.push(chars[0].to_string());
                } else {
                    for pair in chars.windows(2) {
                        let term: String = pair.iter().collect();
                        if !out.contains(&term) {
                            out.push(term);
                        }
                    }
                }
            }
            Token::Word(word) => {
                if !out.contains(&word) {
                    out.push(word);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn docs(index: &Index, query: &str) -> Vec<usize> {
        index.search(query).into_iter().map(|h| h.doc).collect()
    }

    fn catalog() -> Index {
        Index::build([
            ("宁波市公安数据", "宁波市公安局", ""),
            ("宁波市交通运行数据", "宁波市交通局", ""),
            ("Public Budget 2025", "财政部", ""),
        ])
    }

    #[test]
    fn a_bigram_finds_a_hit_in_the_middle_of_a_title() {
        let idx = catalog();
        assert_eq!(docs(&idx, "公安"), vec![0]);
        assert_eq!(docs(&idx, "交通"), vec![1]);
    }

    #[test]
    fn a_single_chinese_character_hits() {
        // 单字查询走的是单字表：二元组表里没有「公」这一格。
        let idx = catalog();
        assert_eq!(docs(&idx, "公"), vec![0]);
        assert_eq!(docs(&idx, "局"), vec![0, 1]);
    }

    #[test]
    fn two_characters_that_are_not_adjacent_do_not_hit() {
        // 「公」「通」各自都在 0 号里，但它们不相邻：二元组只在本段中文内部切，
        // 所以「公通」不该命中。这一条钉住「中文按二元组」而不是「按单字与」。
        assert!(catalog().search("公通").is_empty());
    }

    #[test]
    fn an_english_prefix_hits_regardless_of_case() {
        let idx = catalog();
        assert_eq!(docs(&idx, "pub"), vec![2]);
        assert_eq!(docs(&idx, "PUBLIC"), vec![2]);
        assert_eq!(docs(&idx, "budg"), vec![2]);
        assert_eq!(docs(&idx, "p"), vec![2]);
    }

    #[test]
    fn every_term_must_hit_so_more_words_narrow_the_result() {
        let idx = catalog();
        // 单独搜「宁波」两行都中；加上「公安」只剩一行。
        assert_eq!(docs(&idx, "宁波"), vec![0, 1]);
        assert_eq!(docs(&idx, "宁波 公安"), vec![0]);
        // 顺序无关：交集与词元先后没有关系。更少见的词放后面也一样——
        // 「后一个词元直接替换结果」会在这里露馅。
        assert_eq!(docs(&idx, "公安 宁波"), vec![0]);
        assert_eq!(docs(&idx, "交通 宁波"), vec![1]);
        assert_eq!(docs(&idx, "宁波 交通"), vec![1]);
    }

    #[test]
    fn an_empty_query_matches_nothing_not_everything() {
        let idx = catalog();
        assert!(idx.search("").is_empty());
        assert!(idx.search("   ").is_empty());
        // 纯标点切不出词元，同样算空查询。
        assert!(idx.search("，。、").is_empty());
    }

    #[test]
    fn a_row_that_matches_twice_is_reported_once() {
        // 名称与部门各命中一次：词元在两个字段里各压了一条行号，
        // 结果里必须只有一条。
        let idx = Index::build([("公安数据", "公安局", "")]);
        assert_eq!(docs(&idx, "公安"), vec![0]);
        // 两个词元都命中同一行，也是同一条。
        assert_eq!(docs(&idx, "公安 数据"), vec![0]);
    }

    #[test]
    fn results_come_back_in_catalog_order() {
        let idx = Index::build([("乙公安", "甲", ""), ("甲公安", "乙", ""), ("丙", "丙", "")]);
        assert_eq!(docs(&idx, "公安"), vec![0, 1]);
    }

    #[test]
    fn a_word_that_is_not_in_the_catalog_matches_nothing() {
        let idx = catalog();
        assert!(idx.search("火星").is_empty());
        assert!(idx.search("zzz").is_empty());
    }

    #[test]
    fn a_hit_says_which_fields_it_landed_in() {
        // 名称与部门都含「公安」，说明里没有：两个布尔各自为真，第三个为假。
        let idx = Index::build([("宁波市公安数据", "宁波市公安局", "样例两列全空")]);
        let hit = idx.search("公安")[0];
        assert!(hit.fields.name && hit.fields.dept && !hit.fields.note);

        // 只在说明里出现的词：另两段不能无故为真——排序会把这条排到最低一档。
        let hit = idx.search("全空")[0];
        assert!(hit.fields.note && !hit.fields.name && !hit.fields.dept);
    }

    #[test]
    fn a_word_that_only_the_note_mentions_still_hits() {
        // 「停更」这类词只出现在 AI 解读里（真实产物里 328 行）：说明不进表
        // 的话它就是零结果。
        let idx = Index::build([("用电量信息", "统计局", "数据已停更，建议先确认空列原因")]);
        assert_eq!(docs(&idx, "停更"), vec![0]);
    }

    #[test]
    fn building_five_hundred_rows_is_quick() {
        // 上限给得很松（100 ms）：debug 构建下实测也在几十毫秒内。这条不是性能基准
        // （真基准见 docs/PERF_BASELINE.md），它守的是「别把建表写成每行重扫全表」。
        let rows: Vec<(String, String, String)> = (0..500)
            .map(|i| {
                (
                    format!("第{i}批公共数据开放目录"),
                    format!("第{}局", i % 40),
                    format!("第 {i} 条说明：样例为空。"),
                )
            })
            .collect();
        let started = std::time::Instant::now();
        let idx = Index::build(rows.iter().map(|(n, d, t)| (n, d, t)));
        let took = started.elapsed();
        assert!(took.as_millis() < 100, "500 行建表用了 {took:?}");

        // 五百行共有的那段中文：应全部命中（也就证明 500 行都进来了），
        // 且按建表顺序返回。
        assert_eq!(docs(&idx, "公共数据"), (0..500).collect::<Vec<_>>());
        // 带数字的那一行自己也要中。注意「第7批」不是一段连续中文——切成
        // 第 / 7 / 批 三个词元之后，「第47批」也含这三个，所以只断言「包含 7」。
        assert!(docs(&idx, "第7批").contains(&7));
        // 说明也进了表：每行都写了「样例为空」，所以整列都中。
        assert_eq!(docs(&idx, "样例为空"), (0..500).collect::<Vec<_>>());
    }

    #[test]
    fn the_shipped_catalog_is_searchable() {
        // 站点自己那份 web/data.json 走同一条索引：搜一个真实存在的词必须命中，
        // 并且每条命中都**真的**含这个词。这里的判据是最笨的 `contains`——
        // 判据与实现对不上，才是这条测试想抓的东西。
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/data.json");
        let text = std::fs::read_to_string(&path).expect("读不到 web/data.json");
        let data = crate::model::parse_uploaded_data(&text).expect("站点产物没通过上传校验");
        let idx = Index::build(data.datasets.iter().map(|r| {
            (
                r.name.as_str(),
                r.dept.as_str(),
                r.explain.as_ref().map(|e| e.text.as_str()).unwrap_or(""),
            )
        }));
        assert!(idx.search("").is_empty());

        let hits = idx.search("公安");
        assert!(
            !hits.is_empty(),
            "{} 条里搜不到「公安」",
            data.datasets.len()
        );
        for hit in &hits {
            let row = &data.datasets[hit.doc];
            let note = row.explain.as_ref().map(|e| e.text.as_str()).unwrap_or("");
            assert!(
                row.name.contains("公安") || row.dept.contains("公安") || note.contains("公安"),
                "误命中：{} / {}",
                row.name,
                row.dept
            );
        }
    }
}
