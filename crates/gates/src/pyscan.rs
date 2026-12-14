//! Python 的文本语义最小件——文档门禁迁移期间必须逐字对齐的那几件事。
//!
//! 批次 3 把 `scripts/*.py` 里判「文档写歪了」的门禁搬进 Rust。这些脚本的判据全部建立在
//! 三个 Python 行为上：`str.splitlines()` 的切行边界、`str.strip()` / `\s` 的空白集合、
//! `re.M` 的 `^` / `$` 锚点。三者在 Rust 里都有「看着一样、实际不同」的对应物：
//!
//! - `str::lines()` 只认 `\n`（且把 `\r` 留在行尾），`splitlines()` 还认 `\v \f \x1c-\x1e
//!   \x85 \u2028 \u2029` 并把 `\r\n` 当一个边界；
//! - `char::is_whitespace()` 按 Unicode `White_Space` 判，Python 的 `str.isspace()` 额外把
//!   `\x1c \x1d \x1e \x1f` 也算空白；
//! - `str::strip_prefix` 之类没有「行首」概念，而 `re.M` 的 `^` **只**在 `\n` 之后和串首成立
//!   ——它不认 `\u2028` 当行边界，这和 `splitlines()` 的口径不一致，是 Python 自己埋的坑。
//!
//! 最后一条最容易踩：同一份文档里「按 splitlines 切出来的行」和「re.M 眼里的行」用的不是同一
//! 套边界。这里把三个语义各写一份并写明差异，是为了让每道搬过来的门禁引用同一份——判据写两
//! 份就会分叉（D30 阈值、D58 `safe_id`、D60 日期算法是同一个形状）。
//!
//! 对齐证据不是读文档：`.workbuddy/doc-compare.py` 拿真实树与变异样本两侧逐字对，其中一条
//! 样本专门放 `\f` 与 `\u2028`，看两侧切出来的行数与报错行号是否还一致。

/// Python `str.isspace()` / str 模式里 `\s` 的集合：Unicode `White_Space` 再加 `\x1c-\x1f`。
///
/// 少掉那四个 C0 分隔符的后果不是崩溃，是**判据静默变化**：`## D7 \x1c新做法` 在 Python 里
/// 标题被 `\s*$` 吃掉尾部，在这里会当成标题的一部分，索引表于是与正文「不一致」而没人改过正文。
pub(crate) fn is_py_space(c: char) -> bool {
    c.is_whitespace() || matches!(c, '\u{1c}'..='\u{1f}')
}

/// `str.splitlines()`：按 Python 的边界集合切，**丢掉**分隔符本身，串尾的换行不产生空行。
///
/// `\r\n` 算一个边界（否则每行末尾多出一个空行，行号整体偏移）。
pub(crate) fn py_splitlines(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut it = text.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        let mut end = i + c.len_utf8();
        if c == '\r' {
            //  peek 到 '\n' 就把它一起吃掉，两者合为一个边界。
            if let Some(&(j, '\n')) = it.peek() {
                it.next();
                end = j + '\n'.len_utf8();
            }
        }
        if is_line_break(c) {
            out.push(&text[start..i]);
            start = end;
        }
    }
    if start < text.len() {
        out.push(&text[start..]);
    }
    out
}

/// `str.splitlines(keepends=True)`：边界集合与 [`py_splitlines`] 完全相同，但**保留**终止符。
///
/// `check-claims.py` 的 `strip_code` 用的是这一版，而它算行号用的是 `body.count("\n")`——
/// 同一个脚本里两套「行」的口径同时在场：含 `\f` 的文档里，`strip_code` 会把 `\f` 连同
/// 它所在行的尾部一起换成空格（因为 `raw.endswith("\n")` 为假），而行号一点也不知道这件事。
/// 照搬不修，理由见 D139；单独拆出这一条而不是给 `py_splitlines` 加开关，是因为两者的
/// 返回元素长度不同（一个含终止符一个不含），合成一个函数就会有人传错参数。
pub(crate) fn py_splitlines_keepends(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut it = text.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        let mut end = i + c.len_utf8();
        if c == '\r' {
            if let Some(&(j, '\n')) = it.peek() {
                it.next();
                end = j + '\n'.len_utf8();
            }
        }
        if is_line_break(c) {
            out.push(&text[start..end]);
            start = end;
        }
    }
    if start < text.len() {
        out.push(&text[start..]);
    }
    out
}

/// `str.lstrip()`：只按 `is_py_space` 判空白，只剥左侧。
///
/// `check-style` 的 `strip_code` 用它认围栏行（`raw.lstrip().startswith("```")`）。
/// 用 `trim_start()` 会差那四个 C0 分隔符：行首是 `\x1c` 的围栏在 Python 里仍是围栏，
/// 在这里会被当成正文——代码块里的裸数字于是被判成千分位缺失，凭空报红。
pub(crate) fn py_lstrip(s: &str) -> &str {
    let start = s
        .char_indices()
        .find(|(_, c)| !is_py_space(*c))
        .map_or(s.len(), |(i, _)| i);
    &s[start..]
}

/// `str.strip()` / `str.rstrip()`：只按 `is_py_space` 判空白。
pub(crate) fn py_strip(s: &str) -> &str {
    let start = s
        .char_indices()
        .find(|(_, c)| !is_py_space(*c))
        .map_or(s.len(), |(i, _)| i);
    let head = &s[start..];
    // 记下「最后一个非空白字符之后」的字节位置；全空白时它是 0，正好退化成空串。
    let mut end = 0usize;
    for (i, c) in head.char_indices() {
        if !is_py_space(c) {
            end = i + c.len_utf8();
        }
    }
    &head[..end]
}

/// `s.split()`（不带参数）：按任意长度空白串切，丢掉首尾与连续空白产生的空项。
///
/// Justfile 的 `gates := "a b c"` 就是靠它变成清单的；用 `split(' ')` 代替会让连续空格
/// 产出一个空名字，那张名字集合随后要和文档表格比对，空名字会伪装成「漏了一道门禁」。
pub(crate) fn py_split(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut cur = None;
    for (i, c) in s.char_indices() {
        if is_py_space(c) {
            if let Some(st) = cur.take() {
                out.push(&s[st..i]);
            }
        } else if cur.is_none() {
            cur = Some(i);
        }
    }
    if let Some(st) = cur {
        out.push(&s[st..]);
    }
    out
}

/// f-string 的 `{s:<N}`：按**码点**补齐到 N，不足才补，超了原样返回。
///
/// 表格输出的列宽全靠它。Rust 的 `{:<N}` 今天也数 `char`，两者恰好等价——但这条等价
/// 没写在任何一方的文档里，而「恰好一样」的东西最容易被下一次改动破坏（换成按字节、
/// 换成按显示宽度都不报编译错）。所以把口径显式命名并钉单测：中文列、超长列、零宽列。
///
/// 注意 Python 数的是码点而不是**显示宽度**：`{'任务':<6}` 得到的是 `任务` 加四个空格，
/// 在等宽终端里那两格中文实际占四列，所以原脚本的表头本来就和数据列对不齐。这是照搬
/// 不是修——改成按宽度对齐会让逐字对账变成一片 DIFF，而那份对账是「移植没改判据」的唯一证据。
/// `headline.rs::pad_right` 与 `claims.rs::pad_left` 各有一份同语义的私有实现，新建在这里是为了
/// 让后续门禁不必再抄第四份；那两份留在原处（改动它们不属于任何一批迁移）。
pub(crate) fn py_ljust(s: &str, w: usize) -> String {
    let n = s.chars().count();
    let mut out = s.to_string();
    for _ in n..w {
        out.push(' ');
    }
    out
}

/// f-string 的 `{n:>N}`：按码点补**左**。真实调用方都是 ASCII 数字，
/// 但口径与 [`py_ljust`] 保持同一套，免得日后有人拿它补中文列而差一位。
pub(crate) fn py_rjust(s: &str, w: usize) -> String {
    let n = s.chars().count();
    if n >= w {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len() + (w - n));
    for _ in n..w {
        out.push(' ');
    }
    out.push_str(s);
    out
}

/// `re.M` 眼里的行边界：Python 的 `re` 只把 `\n` 当换行，`^` 在串首或 `\n` 之后成立。
///
/// 与 [`py_splitlines`] 的边界集合**故意不同**——那不是我们的选择，是 Python 自己的行为。
/// 写清楚这一点，是因为「按 splitlines 的第 3 行」和「`^` 命中的第 3 行」在含 `\f` 的文件里
/// 不是同一行，靠记忆对齐必然对齐错。
pub(crate) fn is_line_start(chs: &[char], i: usize) -> bool {
    i == 0 || chs[i - 1] == '\n'
}

/// `re.M` 眼里的行尾：`\n` 之前，或整个串的末尾。
pub(crate) fn is_line_end(chs: &[char], i: usize) -> bool {
    i == chs.len() || chs[i] == '\n'
}

/// `Path.read_text(encoding="utf-8")`：读文件并按 Python 文本模式的 universal newlines 归一换行。
///
/// Python 读文本时把 `\r\n` 与孤立的 `\r` 都变成 `\n`（`\v \f \x85 \u2028` **不动**，它们不是
/// 换行而是 `splitlines()` 的边界）。这一步不做，`find_block` 拿到的段落就带着 `\r`，而索引表
/// 是用 `\n` 渲染的，于是永远判「索引与正文不一致」——对账里 CRLF 那条样本正是红在这：文件本来
/// 是对的，门禁却报红。这种红不是「宁严勿松」，是误判，会把人引去改一份没坏的文档。
pub(crate) fn py_read_text(path: &std::path::Path) -> std::io::Result<String> {
    let raw = std::fs::read_to_string(path)?;
    Ok(normalize_newlines(raw))
}

/// universal newlines 的归一规则；单独拆出来是为了能被单测钉住（读盘那条要落临时文件）。
pub(crate) fn normalize_newlines(s: String) -> String {
    if !s.contains('\r') {
        return s;
    }
    s.replace("\r\n", "\n").replace('\r', "\n")
}

/// `Path.read_text(encoding="utf-8", errors="replace")`：非法字节换成 U+FFFD，而不是放弃读盘。
///
/// 术语与死链两道门禁用的是这个口径，decisions / gate-doc 用的是 strict。两种都得在：
/// 把全部门禁统一成 strict，会让「文档里有一处坏字节」从「报术语命中」变成「门禁退 2」，
/// 那是把**判据失败**伪装成**环境问题**——正是 D19 与「先摸错误行再判门禁红」反复在防的那类。
///
/// 一处不声称对齐的地方：Rust 的 `from_utf8_lossy` 按「最大合法子序列」替换，CPython 的
/// `replace` 处理器逐字节替换，两者对一段坏字节可能给出不同个数的 U+FFFD。真实树全为合法
/// UTF-8（`check-doc-facts` 与 git 都保证不了，但实测如此），这条差异只在自造样本里可达，
/// 所以它登记在案而不是被当作已对齐。
pub(crate) fn py_read_text_lossy(path: &std::path::Path) -> std::io::Result<String> {
    let raw = std::fs::read(path)?;
    Ok(normalize_newlines(
        String::from_utf8_lossy(&raw).into_owned(),
    ))
}

/// 换行位置表：`\n` 的下标升序排好，`line_col` / `index_of` 就是一次二分。
///
/// 为什么要有它：按「每条命中都从串首重数 `\n`」的写法，命中数与文本长度相乘——一份
/// 200 KB、4000 处命中的文档要 6 秒（实测，见 D145），而门禁没有超时，`just check`
/// 只会一直等。把「哪几行」建成表是唯一不换判据的修法：口径仍是「行号只数 `\n`」，
/// 只是数一次。
///
/// 住在这一层而不是各模块一份：`check-style` 的 `--fix` 按列号改写文档，
/// `check-headline` 按行号报「哪个数写错了」，两者对同一份 Markdown 必须给出同一套
/// （行, 列），否则一处改了列、另一处报了行，读者对不上。
pub(crate) struct Newlines {
    at: Vec<usize>,
}

impl Newlines {
    pub(crate) fn of(chs: &[char]) -> Self {
        Self {
            at: chs
                .iter()
                .enumerate()
                .filter(|(_, c)| **c == '\n')
                .map(|(i, _)| i)
                .collect(),
        }
    }

    /// 整串下标 → （行, 列）。行号只数 `\n`——这正是 `re.M` 眼里的那套口径。
    ///
    /// 与 [`Self::index_of`] 互逆。
    pub(crate) fn line_col(&self, index: usize) -> (usize, usize) {
        let before = self.at.partition_point(|p| *p < index);
        let col = match before {
            0 => index + 1,
            _ => index - self.at[before - 1],
        };
        (before + 1, col)
    }

    /// （行, 列）→ 整串下标。列从 1 开始，行也从 1 开始。
    pub(crate) fn index_of(&self, line: usize, col: usize) -> usize {
        let start = if line <= 1 {
            0
        } else {
            self.at
                .get(line - 2)
                .copied()
                .expect("行号来自 count(\\n)，一定能找到")
                + 1
        };
        start + col - 1
    }
}

/// str 模式里 `\d` 的**可用子集**：只认 ASCII `0-9`。
///
/// Python 的 `\d` 认整个 Unicode Nd 类（全角 `２`、阿拉伯-印度 `٢` 都算，且
/// `int("２")==2` 真能算出值），Rust 的 `char::to_digit(10)` 只认 ASCII（实测：`'２'.to_digit(10)`
/// 是 `None`），std 里没有 Nd 谓词。补齐它要么抽一份 60 多段的 Unicode 区间表（那张表本身
/// 就是一个会过期的副本），要么引 `unicode-general-category` crate——两者都不值。
///
/// 为什么不补：**收窄只会让门禁变红，不会让它变绿**。`## D２ 第二条` 在这里不算标题，于是
/// 渲染出的索引表少一行，而磁盘上那张由 python 生成的表里有 → 判定「索引表与正文不一致」退 1；
/// 项数里的全角数字同理读不出来 → 「找不到那个标题」退 1。两个假想的分歧方向都是红。
/// 真正需要守的是「两侧都给绿但结论不同」，那种情形这里不存在。见 D133。
pub(crate) fn is_py_digit(c: char) -> bool {
    c.is_ascii_digit()
}

fn is_line_break(c: char) -> bool {
    matches!(
        c,
        '\n' | '\r'
            | '\u{b}'
            | '\u{c}'
            | '\u{1c}'
            | '\u{1d}'
            | '\u{1e}'
            | '\u{85}'
            | '\u{2028}'
            | '\u{2029}'
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splitlines_drops_terminators_and_merges_crlf() {
        assert_eq!(py_splitlines("a\nb\n"), vec!["a", "b"]);
        assert_eq!(py_splitlines("a\r\nb"), vec!["a", "b"]);
        assert_eq!(py_splitlines(""), Vec::<&str>::new());
        assert_eq!(py_splitlines("\n"), vec![""]);
        // 只有 splitlines 认这些边界；re.M 的 ^ 只认 \n（见 is_line_start）。
        assert_eq!(py_splitlines("a\u{c}b\u{2028}c"), vec!["a", "b", "c"]);
    }

    #[test]
    fn keepends_keeps_the_terminator_itself() {
        assert_eq!(py_splitlines_keepends("a\nb\n"), vec!["a\n", "b\n"]);
        assert_eq!(py_splitlines_keepends("a\r\nb"), vec!["a\r\n", "b"]);
        assert_eq!(
            py_splitlines_keepends("a\u{c}b\u{2028}"),
            vec!["a\u{c}", "b\u{2028}"]
        );
        assert_eq!(py_splitlines_keepends(""), Vec::<&str>::new());
        // 两版的元素拼回去必须等于原文：否则 `strip_code` 的等长替换就无从校验。
        let s = "a\u{c}b\u{2028}c\r\nd\ne";
        assert_eq!(py_splitlines_keepends(s).concat(), s);
    }

    #[test]
    fn c0_separators_count_as_whitespace_like_python() {
        assert!(is_py_space('\u{1c}'));
        assert!(!'\u{1c}'.is_whitespace());
        assert_eq!(py_strip("\u{1c} 标题 \u{1d}"), "标题");
        assert_eq!(py_strip("   "), "");
        assert_eq!(py_strip(""), "");
    }

    #[test]
    fn split_collapses_runs_and_drops_edges() {
        assert_eq!(py_split(" a  b\t\nc "), vec!["a", "b", "c"]);
        assert_eq!(py_split("   "), Vec::<&str>::new());
        assert_eq!(py_split(""), Vec::<&str>::new());
    }

    #[test]
    fn anchors_follow_only_newline() {
        let chs: Vec<char> = "a\nb\u{c}c".chars().collect();
        assert!(is_line_start(&chs, 0));
        assert!(!is_line_start(&chs, 1));
        assert!(is_line_start(&chs, 2));
        // `\f` 切行（splitlines 认），但不产生「行首」（re.M 不认）；串尾那格也不算。
        assert!(!is_line_start(&chs, 4));
        assert!(!is_line_start(&chs, 5));
        let one: Vec<char> = "x".chars().collect();
        assert!(is_line_end(&one, 1));
        assert!(!is_line_end(&one, 0));
    }

    #[test]
    fn crlf_and_lone_cr_fold_to_lf_like_read_text() {
        assert_eq!(normalize_newlines("a\r\nb".to_string()), "a\nb");
        assert_eq!(normalize_newlines("a\rb".to_string()), "a\nb");
        assert_eq!(normalize_newlines("a\r\n\rb".to_string()), "a\n\nb");
        // 不是换行的控制字符保持原样（splitlines 认 `\f` 当行边界，read_text 不改它）。
        assert_eq!(normalize_newlines("a\u{c}b".to_string()), "a\u{c}b");
        assert_eq!(normalize_newlines("纯 LF".to_string()), "纯 LF");
    }

    #[test]
    fn newline_table_round_trips_line_and_column() {
        let chs: Vec<char> = "ab\ncd\n\ne".chars().collect();
        let nl = Newlines::of(&chs);
        // 下标 0 → 第 1 行第 1 列；下标 3（'c'）→ 第 2 行第 1 列；下标 7（'e'）→ 第 4 行第 1 列。
        assert_eq!(nl.line_col(0), (1, 1));
        assert_eq!(nl.line_col(3), (2, 1));
        assert_eq!(nl.line_col(4), (2, 2));
        assert_eq!(nl.line_col(7), (4, 1));
        for i in 0..chs.len() {
            let (line, col) = nl.line_col(i);
            assert_eq!(nl.index_of(line, col), i);
        }
    }

    #[test]
    fn digits_are_ascii_only_on_purpose() {
        assert!(is_py_digit('0'));
        assert!(is_py_digit('9'));
        // 收窄的那两个：已知后果是「红」而不是「假绿」，理由在函数文档里。
        assert!(!is_py_digit('２'));
        assert!(!is_py_digit('Ⅷ')); // No 类，python 的 `\d` 也不认
    }

    #[test]
    fn lossy_read_keeps_going_where_strict_read_would_stop() {
        let dir = crate::TempDir::new("pyscan-lossy");
        let bad = dir.join("bad.md");
        // 「合」字的首字节单独出现：strict 读会 Err，lossy 必须换成 U+FFFD 继续。
        std::fs::write(&bad, [b'a', 0xE5, b'b']).expect("写临时文件应成功");
        assert!(py_read_text(&bad).is_err());
        let text = py_read_text_lossy(&bad).expect("lossy 读不该失败");
        assert_eq!(text, "a\u{fffd}b");
        // 换行归一同样生效：`errors=` 不改文本模式的那套 universal newlines。
        std::fs::write(&bad, "a\r\nb").expect("写临时文件应成功");
        assert_eq!(py_read_text_lossy(&bad).expect("应读到"), "a\nb");
    }

    #[test]
    fn padding_counts_codepoints_on_both_sides() {
        // 中文列：`{'任务':<6}` 是「任务」+ 四个空格（码点），不是两个。
        assert_eq!(py_ljust("任务", 6), "任务    ");
        assert_eq!(py_rjust("任务", 6), "    任务");
        // 超宽原样返回，不截断——Python 的 `<N` / `>N` 只做不足补足。
        assert_eq!(
            py_ljust("crates/web/src/views/checks.rs", 6),
            "crates/web/src/views/checks.rs"
        );
        assert_eq!(py_rjust("1234567", 5), "1234567");
        // 等宽与零宽：补齐到 0 就是原文，空串也能拿到整格空格。
        assert_eq!(py_ljust("abc", 3), "abc");
        assert_eq!(py_ljust("", 3), "   ");
        assert_eq!(py_rjust("42", 5), "   42");
        // 与 `{:<N}` / `{:>N}` 的等价是「今天恰好」，不是合同——拿一条断言钉住，
        // 下次谁把这里改成按字节补，单测当场红，而不是在逐字对账里变成一片假 DIFF。
        assert_eq!(py_ljust("虚拟列表", 10), format!("{:<10}", "虚拟列表"));
        assert_eq!(py_rjust("7", 7), format!("{:>7}", 7));
    }
}
