//! 术语门禁：把「榜单 / 排名 / 打分 / 评分」挡在用户可见文案之外。
//!
//! 迁自 `scripts/check-terms.py`（231 行）。为什么需要它：定位话术就一句话——**对照，不是
//! 判断**。一旦文案里出现「榜单」「排名」「打分」，读者立刻把它读成一个排行榜产品，后面写
//! 多少「不评好坏」都救不回来。人的记性靠不住，所以要有一个能判死的门禁（见 D44 那轮口径改造、
//! D133 的移植方法、D134 的这批处置）。
//!
//! 扫两批东西，只扫**读得到**的：`crates/**/*.rs` 里的字符串字面量（产物正文与页面文案都在
//! 这里），以及四份对外交付文档。不扫 `docs/DECISIONS.md` / `PLAN.md` / `audit/` / `GLOSSARY_ZH.md`
//! / `COMMITMENTS_ZH.md`——那是历史记录与「把违禁说法列出来对照」的表本身，扫它只会逼人把
//! 反例写成含糊话。注释与 `#[cfg(test)]` 之后的测试代码同样不算：那里的「榜单」是在描述
//! 旧名字怎么被改掉。
//!
//! ## 两处必须照搬、不能「顺手写对」的地方
//!
//! 1. [`negated`] 的豁免范围是**词前最后一条分句边界之后**那一小段。七个边界写的是依次
//!    `rsplit(sep, 1)[-1]`，看着像「顺序会影响结果」，其实与「取最后一个边界的位置」等价：
//!    每一步只会把起点往后推，而轮到切全局最晚那条边界时，前面的切割都切不到它。python 侧
//!    穷举 55,987 个串（长度 ≤ 6，符号集 {不,甲,，,。,|,：}）实测 0 差异；Rust 侧由单测
//!    `sequential_cuts_equal_the_last_boundary` 拿 3,906 个串钉同一件事。
//!    真正反直觉的是它的**后果**：词紧跟在边界之后时那段是空的，前面的「不」一概保不住。
//!    `不做榜单、排名、打分` 实测只有「榜单」被豁免，「排名」「打分」照样报红——python 自己的
//!    docstring 写着「『不』能保三个词」，那句话和它自己的代码不符。这里照搬行为：改它等于
//!    单方面放宽判据（D133 只允许更红、不许更松），两侧一起改就不再是移植。
//! 2. [`quote_of`] 先过滤 `-1` 再取 `min`。python 写的是
//!    `min((p for p in (line.find('"'), line.find('r"')) if p >= 0), default=-1)`；
//!    少了那个 `if p >= 0`，「有引号但没有 `r"`」的行会算出 `min(-1, 8) == -1`，于是整行被
//!    `continue` 跳过——**违例词安静地不再被扫**，这是假绿，不是假红。
//!
//! 顺带记一件否掉的事：`line.find('r"')` 命中的下标指向 `r` 而不是引号，所以切片起点差一格。
//! 被跳过的那一个字符固定是 `r`，它既不是否定词也不是分句边界，因此这一格差异**不可观测**。
//! 仍然按原样实现（指向 `r`），因为「不可观测」是对当前词表的判断，不是对语言的保证。
//!
//! ## 其它对齐点
//!
//! - 读盘走 [`py_read_text_lossy`]：python 两侧都是 `errors="replace"`，坏字节换成 U+FFFD 而
//!   不是放弃读盘（decisions / gate-doc 用 strict，两种口径都得在，理由见 pyscan）。
//! - 文件顺序复用 [`crate::strip::rs_files`]：python 的 `sorted(Path)` 按**整串**比，`walk_sorted`
//!   按**组件**比。两者只在「某目录名是同级另一项的前缀、且其后紧跟 `/`」时给出不同顺序，
//!   当前 `crates/` 下没有这种名字，由单测 `real_tree_sorts_the_same_two_ways` 钉住这个前提，
//!   而不是写在注释里等人相信。
//! - `tests_depth` 会跑到**负数**（`#[cfg(test)] mod foo;` 这种声明式写法把深度设成 1，之后
//!   只减不加）。python 的 `if tests_depth:` 对负数同样为真，所以那之后的整份文件都不再扫——
//!   这是既有行为，照搬（见单测 `declared_test_mod_freezes_the_walker`）。
//! - `\s` 用 [`is_py_space`]（含 `\x1c-\x1f`），`\w` 用 [`is_word`]（Unicode 字母数字加下划线）。
//!
//! 退出码：0 零命中 / 1 有命中 / 2 环境问题（仓库根下没有 `crates/`）。python 在读盘失败时
//! 抛异常退 1，这里归到 2——沿 D130–D132 的立场：读不到文件是环境不对，不是文案违例，
//! 把两者混在一个退出码里会让人去改一份没写歪的文档。

use std::path::{Path, PathBuf};

use crate::pyscan::{is_py_space, py_read_text_lossy, py_splitlines, py_strip};
use crate::strip::{is_word, rel_to, rs_files};

/// 词 → 该怎么说。**顺序即输出顺序**：python 用的是有序字典，同一行里的多个命中按词序
/// 而不是按列序打印。换成 `HashMap` 会让 `--list` 的输出逐字变样，对账当场红。
///
/// 词面写成 Unicode 转义而不是中文，是因为**这份文件就在 `crates/**/*.rs` 里，而本门禁扫的
/// 正是 `crates/**/*.rs` 的字符串字面量**。把要挡的词直接写进代码，门禁会先判红自己（实测
/// 7 处），而三种「修法」里只有转义是可接受的：
///
/// - 豁免这个文件——等于让词表所在文件可以随便写文案，而且是一条**更松**的允许差异，
///   与 D133「只允许更红、不许假绿」的方向相反；
/// - 把整行藏进 `/* */`——那一行从此不再被扫，是同一个豁免换个写法；
/// - 靠否定词豁免——要在同一行同一个分句里摆个「不」，下一个读代码的人不识字就会删了它。
///
/// 右边那列「该怎么说」里有两处写明了违禁词（「本项目不做排名」与「本项目不打分」），
/// 它们靠的正是被否掉的第三种——同一行前面的「不做」把它们兜住了。这不矛盾：键列写错
/// 会是**7 处白送的红**，修的人手头没有比「把扫描范围放宽」更顺手的答案；值列写坏只会
/// 多报 1 处，而把它改对的唯一动作就是把「不」加回去。两边都能被门禁自己看见，但只有一边会被误修。
/// （这句注释本身不会被扫：本门禁只看字符串字面量。）
///
/// 转义唯一的代价是这里读不出词面，由单测 `table_keys_are_the_documented_words` 钉住
/// 「转义 == 模块头那四个词」（测试模块被扫描器跳过，所以那里可以写中文）。
const TERMS: [(&str, &str); 4] = [
    ("\u{699C}\u{5355}", "数据集目录 / 目录条目"),
    ("\u{6392}\u{540D}", "（本项目不做排名）"),
    ("\u{6253}\u{5206}", "（本项目不打分）"),
    ("\u{8BC4}\u{5206}", "问题分（仅用于排序）"),
];

/// 词前那段豁免范围内出现过这些字，就认为是在「声明不做」，放过。
const NEGATIONS: [char; 7] = ['不', '非', '禁', '别', '勿', '没', '无'];

/// 分句边界：一个顿号 / 分号 / 竖线之后就是另一个意思了，不能拿前面的「不」保后面。
/// 数组顺序**没意义**（依次切与取最晚边界等价，见模块头第 1 条），但输出顺序有——词表才是。
const CLAUSE_BREAKS: [char; 7] = ['，', '。', '；', '、', '|', '｜', '：'];

/// 对外交付文档。加文件前先问：外部读者真的会打开它吗？
const CURRENT_DOCS: [&str; 4] = [
    "README.md",
    "docs/PITCH.md",
    "docs/SUBMISSION.md",
    // 边界页是「不评价」这句承诺的对外门面：它写歪了，前面所有话术都白搭。
    "docs/BOUNDARIES_ZH.md",
];

/// 一次出现：文件、行号、词序号、以及「同一个分句里前面有没有否定词」。
///
/// 存 `negated` 而不是直接丢弃被豁免的命中，是为了让 `--facts` 能把两类结论分开打印：
/// 「一个词根本没出现」和「出现了但被否定句放过」在命中表里长得一样，在对账表里必须不一样。
#[derive(Debug)]
struct Occ {
    file: String,
    line: usize,
    term: usize,
    negated: bool,
}

// ── 字符下标层：python 的 find / slice 都按码点，Rust 的 &str 按字节 ──────────

/// `hay.find(needle)`，从 `from` 起，返回**码点**下标。
fn find_seq(hay: &[char], needle: &[char], from: usize) -> Option<usize> {
    if needle.is_empty() || from + needle.len() > hay.len() {
        return None;
    }
    (from..=hay.len() - needle.len()).find(|&i| &hay[i..i + needle.len()] == needle)
}

fn starts_with(hay: &[char], needle: &str) -> bool {
    let pat: Vec<char> = needle.chars().collect();
    hay.len() >= pat.len() && hay[..pat.len()] == pat[..]
}

fn contains(hay: &[char], needle: &str) -> bool {
    let pat: Vec<char> = needle.chars().collect();
    find_seq(hay, &pat, 0).is_some()
}

fn count_char(hay: &[char], c: char) -> i64 {
    hay.iter().filter(|x| **x == c).count() as i64
}

fn skip_spaces(line: &[char], mut i: usize) -> usize {
    while line.get(i).is_some_and(|c| is_py_space(*c)) {
        i += 1;
    }
    i
}

fn skip_word(line: &[char], mut i: usize) -> usize {
    while line.get(i).is_some_and(|c| is_word(*c)) {
        i += 1;
    }
    i
}

// ── 判据本体 ─────────────────────────────────────────────────────────

/// 词前最后一条分句边界之后那一段里，有否定词吗。
///
/// 只看**分句内**：`我们不做榜单。评分是别人做的事` 里「不」不该保第二句（实测：保不住）。
/// 同一条规则也吃掉第一句：`不做榜单、排名` 的「排名」紧跟在 `、` 之后，豁免段是空串，
/// 所以它**不**被豁免——python 的 docstring 声称「『不』能保三个词」，实测只保得住第一个。
/// 边界依次切与取最晚边界等价，见模块头第 1 条。
fn negated(line: &[char], at: usize) -> bool {
    let mut clause = &line[..at];
    for sep in CLAUSE_BREAKS {
        if let Some(pos) = clause.iter().rposition(|c| *c == sep) {
            clause = &clause[pos + 1..];
        }
    }
    clause.iter().any(|c| NEGATIONS.contains(c))
}

/// 该行里每个词的出现，连同否定判定。命中 = 未被否定的那些。
fn occurrences_in(line: &[char]) -> Vec<Occ> {
    let mut out = Vec::new();
    for (ti, (term, _)) in TERMS.iter().enumerate() {
        let pat: Vec<char> = term.chars().collect();
        let mut start = 0usize;
        while let Some(at) = find_seq(line, &pat, start) {
            out.push(Occ {
                file: String::new(),
                line: 0,
                term: ti,
                negated: negated(line, at),
            });
            start = at + pat.len();
        }
    }
    out
}

/// `min((p for p in (line.find('"'), line.find('r"')) if p >= 0), default=-1)`。
///
/// 那个 `if p >= 0` 是判据的一部分，不是装饰：见模块头第 2 条。
fn quote_of(line: &[char]) -> Option<usize> {
    let direct = line.iter().position(|c| *c == '"');
    let raw = find_seq(line, &['r', '"'], 0);
    direct.into_iter().chain(raw).min()
}

/// `^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+`（`re.search` 但带 `^`，等价于「这行是不是 mod 声明」）。
///
/// 认 `pub` / `pub(crate)` / `pub(super)` 前缀，因为 `app.rs` 里的测试模块就写成
/// `#[cfg(test)] pub mod ...` 的形状。只认 `mod tests` 会漏掉 `mod route_regression`，
/// 一漏就把测试用例里的说法当成产品文案报出来。
fn is_mod_decl(line: &[char]) -> bool {
    let mut i = skip_spaces(line, 0);
    if starts_with(&line[i..], "pub") {
        i += 3;
        if line.get(i) == Some(&'(') {
            // `[^)]*` 吃不到右括号就是这一组匹配失败；`^` 已钉住起点，整体没有第二次机会。
            match line[i + 1..].iter().position(|c| *c == ')') {
                Some(off) => i += 2 + off,
                None => return false,
            }
        }
        let after = skip_spaces(line, i);
        if after == i {
            return false;
        }
        i = after;
    }
    if !starts_with(&line[i..], "mod") {
        return false;
    }
    i += 3;
    let after = skip_spaces(line, i);
    if after == i {
        return false;
    }
    skip_word(line, after) > after
}

/// 只扫字符串字面量里的词：注释和测试代码里出现不算。
fn scan_rust_strings(path: &Path, shown: &str, out: &mut Vec<Occ>) -> Result<(), String> {
    let text = py_read_text_lossy(path).map_err(|e| format!("{shown}：{e}"))?;
    let mut in_block = false;
    let mut expecting_test_mod = false;
    let mut tests_depth: i64 = 0; // >0 表示正处在 `mod tests { ... }` 里；可能变负，见模块头
    for (idx, raw) in py_splitlines(&text).into_iter().enumerate() {
        let lineno = idx + 1;
        let line: Vec<char> = raw.chars().collect();
        let stripped: Vec<char> = py_strip(raw).chars().collect();

        if in_block {
            if contains(&line, "*/") {
                in_block = false;
            }
            continue;
        }
        if starts_with(&stripped, "/*") && !contains(&stripped, "*/") {
            in_block = true;
            continue;
        }
        if starts_with(&stripped, "/*") {
            continue;
        }
        if starts_with(&stripped, "//") {
            continue;
        }

        // `#[cfg(test)]` 后面那个 mod（不论叫什么）到匹配的右括号之间全部跳过。
        if tests_depth != 0 {
            tests_depth += count_char(&line, '{') - count_char(&line, '}');
            continue;
        }
        if expecting_test_mod {
            if is_mod_decl(&line) {
                tests_depth = (count_char(&line, '{') - count_char(&line, '}')).max(1);
                expecting_test_mod = false;
                continue;
            }
            if !stripped.is_empty() && !starts_with(&stripped, "#") {
                expecting_test_mod = false;
            }
        }
        if contains(&line, "#[cfg(test)]") {
            expecting_test_mod = true;
            continue;
        }

        // 只看第一个引号之后的部分：前面的标识符（如 `board.rs`）不算文案。
        let Some(quote) = quote_of(&line) else {
            continue;
        };
        for mut occ in occurrences_in(&line[quote..]) {
            occ.file = shown.to_string();
            occ.line = lineno;
            out.push(occ);
        }
    }
    Ok(())
}

fn scan_doc(path: &Path, shown: &str, out: &mut Vec<Occ>) -> Result<(), String> {
    let text = py_read_text_lossy(path).map_err(|e| format!("{shown}：{e}"))?;
    for (idx, raw) in py_splitlines(&text).into_iter().enumerate() {
        for mut occ in occurrences_in(&raw.chars().collect::<Vec<char>>()) {
            occ.file = shown.to_string();
            occ.line = idx + 1;
            out.push(occ);
        }
    }
    Ok(())
}

/// 扫全仓：`crates/**/*.rs` 的字符串字面量 + 四份对外文档。
///
/// 返回的是**出现**（含被否定豁免的），命中由调用方过滤——`--facts` 要的是前者，
/// 判定与退出码要的是后者，两套口径共用同一次扫描才不会各扫各的。
fn scan_all(root: &Path) -> Result<Vec<Occ>, String> {
    let mut out = Vec::new();
    for path in rs_files(&root.join("crates")) {
        let shown = rel_to(&path, root);
        scan_rust_strings(&path, &shown, &mut out)?;
    }
    for rel in CURRENT_DOCS {
        let path = root.join(rel);
        // 读绝对路径、显示相对路径：只传相对路径会读到当前工作目录的同名文件
        // ——python 版就踩过，临时目录的 README 没读到，读到了仓库根的那份。
        if path.exists() {
            scan_doc(&path, rel, &mut out)?;
        }
    }
    Ok(out)
}

fn hits(occs: &[Occ]) -> Vec<&Occ> {
    occs.iter().filter(|o| !o.negated).collect()
}

/// Python `repr` 的一小截：自测失败时要打印「实际扫到了什么」，python 打的是元组列表。
/// 复刻它是为了让 `--selftest` 在**坏的时候**两侧说一样的话。
fn occ_repr(list: &[&Occ]) -> String {
    let items: Vec<String> = list
        .iter()
        .map(|o| format!("('{}', {}, '{}')", o.file, o.line, TERMS[o.term].0))
        .collect();
    format!("[{}]", items.join(", "))
}

// ── 自测：扫描器自己也要能被判死 ──────────────────────────────────────────────

fn selftest() -> u8 {
    let mut fails: Vec<String> = Vec::new();
    let root = crate::TempDir::new("terms");
    let src = "crates/core/src";
    std::fs::create_dir_all(root.join(src)).expect("建目录应成功");

    // 样本里的词面都从词表拼，不写字面中文——原因见 TERMS 上那段：写了就是门禁判红自己。
    let bang = TERMS[0].0; // 榜单
    let pai = TERMS[1].0; // 排名

    let hit_terms = |list: &[&Occ], term: usize| -> bool { list.iter().any(|o| o.term == term) };

    // ① 字符串字面量里的「榜单」必须被抓到。
    let bad_path = root.join(&format!("{src}/bad.rs"));
    root.write(
        &format!("{src}/bad.rs"),
        &format!("fn f() {{ println!(\"# {bang}前 10 名\"); }}\n"),
    );
    let got = scan_all(&root.path).expect("临时树应当可读");
    if !hit_terms(&hits(&got), 0) {
        fails.push(format!("字符串字面量里的「{bang}」没被抓到"));
    }

    // ② 注释、块注释、`#[cfg(test)]` 里的词必须放过。
    std::fs::write(
        root.join(&format!("{src}/good.rs")),
        format!(
            "// {bang}：注释里出现不算违例\n\
             fn f() {{ println!(\"# 数据集目录前 10 名\"); }}\n\
             #[cfg(test)]\n\
             mod tests {{ #[test] fn t() {{ let _ = \"{bang}\"; }} }}\n"
        ),
    )
    .expect("写临时文件应成功");
    std::fs::remove_file(&bad_path).expect("删临时文件应成功");
    let got = scan_all(&root.path).expect("临时树应当可读");
    if !hits(&got).is_empty() {
        fails.push(format!(
            "注释 / 测试代码里的词被误判：{}",
            occ_repr(&hits(&got))
        ));
    }

    // ③ 否定句放过。
    root.write(
        &format!("{src}/neg.rs"),
        &format!("fn f() {{ println!(\"我们不{pai}，只对照\"); }}\n"),
    );
    let got = scan_all(&root.path).expect("临时树应当可读");
    if !hits(&got).is_empty() {
        fails.push(format!("否定句被误判：{}", occ_repr(&hits(&got))));
    }

    // ④ 豁免段是「词前最后一条边界之后」：`不榜单、排名` 里榜单前面没有边界，「不」保得住；
    //    排名紧跟在 `、` 之后，保不住。两面都要成立，缺一条就是判据写歪（见模块头第 1 条）。
    root.write(
        &format!("{src}/neg.rs"),
        &format!("fn f() {{ println!(\"不{bang}、{pai}\"); }}\n"),
    );
    let got = scan_all(&root.path).expect("临时树应当可读");
    let found = hits(&got);
    if hit_terms(&found, 0) || !hit_terms(&found, 1) {
        fails.push(format!(
            "边界前后的豁免不对（{bang} 该放过、{pai} 该报红）：{}",
            occ_repr(&found)
        ));
    }
    // 否定词在词之后不算豁免（实测 python 同结论）。
    root.write(
        &format!("{src}/neg.rs"),
        &format!("fn f() {{ println!(\"{bang}不做了\"); }}\n"),
    );
    let got = scan_all(&root.path).expect("临时树应当可读");
    if !hit_terms(&hits(&got), 0) {
        fails.push(format!("「不」在词之后仍被当成豁免（{bang} 应当报红）"));
    }
    // 同名边界夹着否定词：只看第一个边界的实现会在这里放行，而原实现报红。
    // 真实树与原有对账样本都拉不出这个形状（拿故障注入才看出这一处无牙），自测不写就没人报警。
    root.write(
        &format!("{src}/neg.rs"),
        &format!("fn f() {{ println!(\"甲，不，{bang}\"); }}\n"),
    );
    let got = scan_all(&root.path).expect("临时树应当可读");
    if !hit_terms(&hits(&got), 0) {
        fails.push(format!("两个逗号夹着「不」时{bang}被误放行（应当报红）"));
    }

    // ⑤ 引号起点：`min` 之前必须过滤 -1，否则「有引号无 `r\"`」的整行被跳过。
    root.write(
        &format!("{src}/neg.rs"),
        &format!("fn f() {{ println!(\"{bang}\"); }}\n"),
    );
    let got = scan_all(&root.path).expect("临时树应当可读");
    if !hit_terms(&hits(&got), 0) {
        fails.push(format!("普通双引号（同行没有 r 前缀）里的{bang}没被抓到"));
    }
    // ⑥ 声明式 `#[cfg(test)] mod foo;` 之后整份文件不再扫（python 的既有行为，照搬）。
    root.write(
        &format!("{src}/neg.rs"),
        &format!("#[cfg(test)]\nmod foo;\nfn f() {{ let _ = \"{bang}\"; }}\n"),
    );
    let got = scan_all(&root.path).expect("临时树应当可读");
    if hit_terms(&hits(&got), 0) {
        fails.push("声明式测试模块之后的代码被当成产品文案".to_string());
    }
    std::fs::remove_file(root.join(&format!("{src}/neg.rs"))).expect("删临时文件应成功");
    std::fs::remove_file(root.join(&format!("{src}/good.rs"))).expect("删临时文件应成功");

    // ⑦ 文档：README 里的词要抓得到，干净文档不误判。
    root.write("README.md", &format!("这里写{bang}\n"));
    let got = scan_all(&root.path).expect("临时树应当可读");
    if !hit_terms(&hits(&got), 0) {
        fails.push(format!("文档里的「{bang}」没被抓到"));
    }
    root.write("README.md", "这里写数据集目录\n");
    let got = scan_all(&root.path).expect("临时树应当可读");
    if !hits(&got).is_empty() {
        fails.push(format!("干净文档被误判：{}", occ_repr(&hits(&got))));
    }

    if !fails.is_empty() {
        for f in &fails {
            println!("FAIL {f}");
        }
        println!("自测失败：{} 条不对", fails.len());
        return 1;
    }
    println!("OK 扫描器自检通过：字符串 / 文档抓得住，注释 / 测试 / 否定句放得过");
    0
}

// ── 对账面 ───────────────────────────────────────────────────────────

/// 逐文件列出扫了什么、逐次出现给出判定。python 侧只用它自己的 `scan_all` 与文件清单就能
/// 复原同一张表，所以这里不引入第二套判据。
fn facts(root: &Path) -> u8 {
    let files: Vec<String> = rs_files(&root.join("crates"))
        .iter()
        .map(|p| rel_to(p, root))
        .collect();
    println!("rs_files\t{}", files.len());
    for f in &files {
        println!("rs\t{f}");
    }
    let docs: Vec<&str> = CURRENT_DOCS
        .iter()
        .copied()
        .filter(|rel| root.join(rel).exists())
        .collect();
    println!("doc_files\t{}", docs.len());
    for d in &docs {
        println!("doc\t{d}");
    }
    let occs = match scan_all(root) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("  读不了：{e}");
            return 2;
        }
    };
    for o in &occs {
        println!(
            "occ\t{}\t{}\t{}\t{}",
            o.file,
            o.line,
            o.term,
            if o.negated { "neg" } else { "pos" }
        );
    }
    let hs = hits(&occs);
    println!("hits\t{}", hs.len());
    for o in hs {
        println!("hit\t{}\t{}\t{}", o.file, o.line, o.term);
    }
    0
}

pub fn cli(argv: &[String]) -> u8 {
    let parsed = match crate::parse(argv, &["root"], &["selftest", "facts", "list"]) {
        Ok(p) => p,
        Err(err) => {
            eprintln!(
                "{err}\n  assay-gates check-terms [--root <仓库根>] [--list] [--selftest] [--facts]"
            );
            return 2;
        }
    };
    if parsed.has("selftest") {
        return selftest();
    }
    let root = crate::flag_path(&parsed, "root")
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    if !root.join("crates").is_dir() {
        eprintln!("找不到仓库根（{}）", root.display());
        return 2;
    }
    if parsed.has("facts") {
        // 对账表自己走一遍扫描（它还要打印逐文件清单），共用同一批函数才不会有两套口径。
        return facts(&root);
    }
    let occs = match scan_all(&root) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("  读不了：{e}");
            return 2;
        }
    };
    let found = hits(&occs);
    if parsed.has("list") || !found.is_empty() {
        for o in &found {
            println!(
                "{}:{}: 「{}」→ 改成 {}",
                o.file, o.line, TERMS[o.term].0, TERMS[o.term].1
            );
        }
    }
    if found.is_empty() {
        println!(
            "术语 OK：{} 个词零命中（代码字符串 + {} 份对外文档）",
            TERMS.len(),
            CURRENT_DOCS.len()
        );
        return 0;
    }
    eprintln!(
        "\n共 {} 处。要么改说法，要么把否定写清楚（「不做排名」）。",
        found.len()
    );
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    #[test]
    fn clause_scope_is_after_the_last_boundary() {
        // 下面每一个期望值都是拿 python 原实现的 `negated` 跑出来的，不是推的。
        assert!(negated(&chars("不做榜单"), 2));
        assert!(negated(&chars("不做排名|打分"), 3));
        // 空格不是边界：「不」隔着一个空格仍保得住。
        assert!(negated(&chars("不做榜单 排名"), 5));
        // 词紧跟在边界之后 → 豁免段是空串 → 不豁免。所以「不做榜单、排名、打分」
        // 这句口号实测只会报后两个词——原脚本的 docstring 说「能保三个词」，与代码不符。
        assert!(!negated(&chars("不做榜单、排名"), 5));
        assert!(!negated(&chars("不做排名|打分"), 5));
        assert!(!negated(&chars("乙。不，榜单"), 4));
        assert!(!negated(&chars("不。乙，榜单"), 4));
        // 「不」跳不过句号，也跑不到词后面去。
        assert!(!negated(&chars("我们不做榜单。评分是别人做的事"), 7));
        assert!(!negated(&chars("榜单不做了"), 0));
        // 两个**同名**边界夹着否定词：取最早那个边界的写法会在这里放行，原实现报红。
        // 真实树与原有对账样本都拉不出这个形状（拿故障注入才看出这一处无牙），所以必须在这里钉住。
        assert!(!negated(&chars("甲，不，榜单"), 4));
        assert!(negated(&chars("甲，不榜单"), 3));
    }

    #[test]
    fn sequential_cuts_equal_the_last_boundary() {
        // 「依次 rsplit」与「取最晚边界之后」等价。这件事可证，但等价性一旦被后人改成
        // 「取最早边界」，命中集会当场变样而不会编译报错，所以穷举钉住而不是写在注释里。
        let last_boundary = |line: &[char], at: usize| -> bool {
            let clause = &line[..at];
            let cut = CLAUSE_BREAKS
                .iter()
                .filter_map(|s| clause.iter().rposition(|c| c == s))
                .max();
            let tail = match cut {
                Some(p) => &clause[p + 1..],
                None => clause,
            };
            tail.iter().any(|c| NEGATIONS.contains(c))
        };
        let alpha = ['不', '甲', '，', '。', '|'];
        let mut checked = 0usize;
        for len in 0..=5usize {
            for n in 0..alpha.len().pow(len as u32) {
                let mut s = String::new();
                let mut k = n;
                for _ in 0..len {
                    s.push(alpha[k % alpha.len()]);
                    k /= alpha.len();
                }
                s.push_str("榜单");
                let line: Vec<char> = s.chars().collect();
                let at = line.len() - 2;
                checked += 1;
                assert_eq!(
                    negated(&line, at),
                    last_boundary(&line, at),
                    "串 {s} 上两种写法开始分叉"
                );
            }
        }
        // 穷举规模本身也钉住：少了长度上限等于没考。
        assert_eq!(checked, 3906);
    }

    #[test]
    fn every_term_is_checked_in_declared_order() {
        let occs = occurrences_in(&chars("榜单排名榜单"));
        // 词序优先于列序：两个「榜单」先出，再出「排名」。
        let terms: Vec<usize> = occs.iter().map(|o| o.term).collect();
        assert_eq!(terms, vec![0, 0, 1]);
    }

    #[test]
    fn quote_start_filters_absent_before_min() {
        assert_eq!(quote_of(&chars("let s = \"x\";")), Some(8));
        // 只有 `r"` 时取到的是 `r` 那一格（下标指向 r，不是引号）。
        assert_eq!(quote_of(&chars("let s = r\"x\";")), Some(8));
        assert_eq!(quote_of(&chars("no quote at all")), None);
        // 这一条钉住「不过滤 -1 就整行被跳过」那个假绿：有引号、无 `r"`，必须给 Some。
        assert!(quote_of(&chars("\"榜单\"")).is_some());
    }

    #[test]
    fn table_keys_are_the_documented_words() {
        // 词面在源码里写成 Unicode 转义（原因见 TERMS 上那段），可读性由这一条钉：
        // 转义必须正好是文档承诺的那四个词，而且顺序不变。改转义而不改这里 = 换判据当场红。
        let keys: Vec<&str> = TERMS.iter().map(|t| t.0).collect();
        assert_eq!(keys, vec!["榜单", "排名", "打分", "评分"]);
        assert_eq!(TERMS[0].1, "数据集目录 / 目录条目");
        assert_eq!(TERMS[3].1, "问题分（仅用于排序）");
    }

    #[test]
    fn mod_decl_recognizes_visibility_prefixes() {
        assert!(is_mod_decl(&chars("mod tests {")));
        assert!(is_mod_decl(&chars("    pub mod route_regression {")));
        assert!(is_mod_decl(&chars("pub(crate) mod inner {")));
        assert!(!is_mod_decl(&chars("pub(crate mod broken {")));
        assert!(!is_mod_decl(&chars("amod tests {")));
        assert!(!is_mod_decl(&chars("mod;")));
        assert!(!is_mod_decl(&chars("mod  \"x\"")));
    }

    #[test]
    fn declared_test_mod_freezes_the_walker() {
        let dir = crate::TempDir::new("terms-declmod");
        std::fs::create_dir_all(dir.join("crates/c/src")).expect("建目录应成功");
        dir.write(
            "crates/c/src/a.rs",
            "#[cfg(test)]\nmod foo;\nfn f() { let _ = \"榜单\"; }\n",
        );
        let occs = scan_all(&dir.path).expect("临时树应当可读");
        assert!(hits(&occs).is_empty(), "声明式 mod 之后不该再扫：{occs:?}");
    }

    #[test]
    fn block_comment_end_is_matched_on_the_raw_line() {
        let dir = crate::TempDir::new("terms-block");
        std::fs::create_dir_all(dir.join("crates/c/src")).expect("建目录应成功");
        dir.write(
            "crates/c/src/a.rs",
            "/* 榜单\n   仍注释里 榜单 */\nfn f() { let _ = \"榜单\"; }\n",
        );
        let occs = scan_all(&dir.path).expect("临时树应当可读");
        let hs = hits(&occs);
        assert_eq!(hs.len(), 1, "只有第三行该被抓到：{hs:?}");
        assert_eq!(hs[0].line, 3);
    }

    #[test]
    fn doc_lines_are_not_skipped_at_all() {
        let dir = crate::TempDir::new("terms-doc");
        std::fs::create_dir_all(dir.join("crates")).expect("建目录应成功");
        // 文档没有「注释跳过」这回事：// 开头也照扫。
        dir.write("README.md", "// 榜单\n");
        let occs = scan_all(&dir.path).expect("临时树应当可读");
        assert_eq!(hits(&occs).len(), 1);
    }

    #[test]
    fn missing_root_crates_is_an_environment_error() {
        let dir = crate::TempDir::new("terms-noroot");
        let argv = vec!["--root".to_string(), dir.path.display().to_string()];
        // 缺 `crates/` 是环境不对，退 2；不许伪装成文案违例的 1（不然改判据的人会去改文档）。
        assert_eq!(cli(&argv), 2);
        // 参数写错也退 2，而且不许 panic：`--root` 少了值时 `parse` 给 Err，得由 cli 接住。
        assert_eq!(cli(&["--root".to_string()]), 2);
    }

    #[test]
    fn real_tree_sorts_the_same_two_ways() {
        // `walk_sorted` 按组件比，python 的 `sorted(Path)` 按整串比。前提「当前树里两种比法
        // 给出同一顺序」必须被机器核对——它一旦破了，命中顺序就会和 python 分叉，而这不会
        // 让任何门禁红，只会让对账红在一个看不懂的地方。
        let root = std::env::current_dir().expect("应当有 cwd");
        let by_components: Vec<PathBuf> = rs_files(&root.join("crates"));
        let mut by_string = by_components.clone();
        by_string.sort_by(|a, b| a.as_os_str().cmp(b.as_os_str()));
        assert_eq!(
            by_components, by_string,
            "crates/ 下出现了「目录名是同级另一项前缀」的名字，组件序与整串序开始分叉"
        );
    }
}
