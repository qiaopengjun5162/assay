//! 源码文本的剥离与遍历——两道「扫前端边界」的门禁共用这一份。
//!
//! 迁自 `scripts/check-web-layers.py::strip_noise`（`scripts/check-web-platform.sh`
//! 里那段内联 python 也 `importlib` 复用它，注释里写得很明白：两道门禁对同一个文件
//! 给出不同答案，比一道都不给更坏）。搬到 Rust 之后这条复用关系必须原样保留，所以
//! 剥离只有这里一份实现。
//!
//! 行为对齐的依据不是读代码，是实测：把主干的 python 实现与本页在**同一棵真实源码树**
//! 上各跑一次，逐文件比剥离结果的 sha256（111 个文件全对），再比每条规则的命中位置。
//! 判据为什么不能只是「两边都退出 0」——这两道门禁在当前代码上都是零命中，
//! 两个都写错的实现同样会给出两个绿。对账步骤见 `docs/PYTHON_PORT_PLAN_ZH.md`。

use std::path::{Path, PathBuf};

/// 把注释与字符串/字符字面量的内容抹成空格，只留代码骨架，换行数不变。
///
/// 注释必须抹：`views/detail.rs` 顶部就用 `///` 解释过 web-sys 的用法，直接 grep
/// 会把说明文字判成越界。字符串也要抹：Rust 里真正的模块依赖是 `use` 与路径调用，
/// 出现在字符串里的 `views::board` 多半是日志文案或文档示例，不是依赖边。
/// 抹成空格而不是删除，才不会把两段代码拼在一起制造假 token。
///
/// 四个照搬的细节，都是「看着像可以简化、简化了就换结论」的地方：
///
/// 1. 行号要保住：命中报的是第几行，所以换行符原样输出，其余代码字符等长替换成空格。
///    但块注释不等长——`/*` 与 `*/` 四个字符被整段吃掉，输出比输入短 4。留着它们是
///    「拿输出反推源码偏移」的陷阱，而这里没人这么用。
/// 2. 单引号先看一眼后面：`'a` 是生命周期而不是字符字面量。判据是「第三个字符是
///    单引号，且第二个字符不是字母数字」——所以 `' '`、`'\n'` 进字符态，`'x'` 不进
///    （第二个字符是字母）。看着像 bug，但它就是主干那份 python 的判据，改了就换结论；
///    影响面为零：Rust 里 `'x'` 这种单字符字面量不含可被判的标识符。
/// 3. 三引号不做特殊处理：`"""` 在这里是「开、关、开」，与 python 那份完全一致。
///    看着像 bug，但它决定了某些文档注释里剩下的引号会不会被当成进入字符串态。
/// 4. 注释符只在非字符串态判：`let url = "http://x"` 里的 `//` 不是注释。
pub(crate) fn strip_noise(src: &str) -> String {
    let chars: Vec<char> = src.chars().collect();
    let n = chars.len();
    let mut out = String::with_capacity(src.len());
    let mut i = 0usize;
    let mut in_str = false;
    let mut in_char = false;
    let mut esc = false;
    while i < n {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if in_str {
            out.push(if c == '\n' { '\n' } else { ' ' });
            if esc {
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == '"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if in_char {
            out.push(if c == '\n' { '\n' } else { ' ' });
            if esc {
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == '\'' {
                in_char = false;
            }
            i += 1;
            continue;
        }
        if c == '"' {
            in_str = true;
            out.push(' ');
            i += 1;
            continue;
        }
        if c == '\'' {
            let is_char_literal = chars
                .get(i + 2)
                .copied()
                .filter(|third| *third == '\'')
                .is_some()
                && !chars.get(i + 1).copied().unwrap_or('0').is_alphanumeric();
            if is_char_literal {
                in_char = true;
                out.push(' ');
            } else {
                out.push(c);
            }
            i += 1;
            continue;
        }
        if c == '/' && next == Some('/') {
            while i < n && chars[i] != '\n' {
                out.push(' ');
                i += 1;
            }
            continue;
        }
        if c == '/' && next == Some('*') {
            i += 2;
            while i < n && !(chars[i] == '*' && chars.get(i + 1) == Some(&'/')) {
                out.push(if chars[i] == '\n' { '\n' } else { ' ' });
                i += 1;
            }
            i += 2;
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

/// 递归列出条目并按路径组件排序，对齐 python 的 `sorted(path.rglob(...))`。
///
/// 排序不能省：门禁的报错顺序、以及 `sw.rs` 的构建指纹都吃遍历顺序。
/// 曾在 `sw.rs` 里有一份，两道门禁搬进来后成了第三个消费方，于是挪到这里。
pub(crate) fn walk_sorted(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    collect(root, &mut out);
    out.sort_by(|a, b| a.components().cmp(b.components()));
    out
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        out.push(path.clone());
        if path.is_dir() {
            collect(&path, out);
        }
    }
}

/// 某目录下的 `.rs` 文件，按上面那条顺序。
pub(crate) fn rs_files(dir: &Path) -> Vec<PathBuf> {
    walk_sorted(dir)
        .into_iter()
        .filter(|p| p.is_file() && p.extension().map(|e| e == "rs").unwrap_or(false))
        .collect()
}

/// 相对 `dir` 的 POSIX 风格路径：门禁的报错与基线表都用 `views/detail.rs` 这种短键。
pub(crate) fn rel_to(path: &Path, dir: &Path) -> String {
    match path.strip_prefix(dir) {
        Ok(rel) => rel.to_string_lossy().replace('\\', "/"),
        Err(_) => path.to_string_lossy().replace('\\', "/"),
    }
}

/// 摘要字节 → 小写十六进制：`hashlib.sha256(...).hexdigest()` 的后半截。
///
/// 住在这里而不是 `sw.rs`（它原先的家）：`check-audit-sources` 要的是**全量** hexdigest（与
/// 清单里存的 sha256 逐字比），`sw.rs` 要的是前 12 位，`sha16` 要的是前 16 位——三个长度
/// 同一个编码。各自写一份时，有人会顺手用大写 `{b:02X}`，而哈希字符串比的是字面。
pub(crate) fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// 一次性 sha256 全量十六进制（`sha256_hex(b"hello")` == python 的
/// `hashlib.sha256(b"hello").hexdigest()`）。边读边 `update` 的走 `hex(&finalize())`。
pub(crate) fn sha256_hex(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex(&Sha256::digest(data))
}

/// 取前 16 位十六进制：`--facts` 表里用它代表「剥离后的内容」，
/// 全量哈希没必要进表，16 位够把任何一次真实改动暴露出来。
pub(crate) fn sha16(text: &str) -> String {
    sha256_hex(text.as_bytes())[..16].to_string()
}

// ── 手写扫描的最小件 ─────────────────────────────────────────────────────
//
// 为什么不引 `regex`：见 `Cargo.toml` 的依赖注释与 D129。而一旦自己扫源码，
// 「什么算词字符」就是一个判据：它决定 `\bmod tests` 抓不抓得到 `amod tests`。
// 这种判据写两份就会分叉（D30 / D58 的同一个形状），所以整个 crate 只有下面这一族。

// 「什么算词字符」原先就写在这一行（`c == '_' || c.is_alphanumeric()`），现在整 crate 只有
// `links::py_is_word` 一处：那一份按码点类别判并补了 crate 16.0 → 基准 17.0 的版本差覆盖段，
// 而 `char::is_alphanumeric()` 比 python 的 `\w` 多认 14,343 个码点（`U+0345` 这类
// Other_Alphabetic 组合标记、`U+208F` 这类符号），多认即多一次假红。arch / proxy / terms
// 三处直接调它，见 D148。

/// `\s*`：跳掉零个或多个空白（含换行），返回之后的下标。
pub(crate) fn skip_ws(code: &[char], mut i: usize) -> usize {
    while code.get(i).is_some_and(|c| c.is_whitespace()) {
        i += 1;
    }
    i
}

/// 从 `at` 起吃一个字面 token，返回之后的下标；不吃空白、不判词边界。
pub(crate) fn match_token(code: &[char], at: usize, token: &str) -> Option<usize> {
    let mut i = at;
    for want in token.chars() {
        if code.get(i).copied() != Some(want) {
            return None;
        }
        i += 1;
    }
    Some(i)
}

// 下面三条全部建在 `match_token` 上，不是四份并列的实现：字面串的比对只有一处。
//
// 为什么需要这一族而不是直接用 `&str` 的方法：python 的 `str.find` 与切片下标都按**码点**走，
// Rust 的 `&str` 按字节。文档里全是中文，拿字节下标去切一个由 `chars()` 数出来的位置，
// 要么 panic 在字符中间，要么静默切错一格。

/// `hay.find(needle)`，从 `from` 起，返回**码点**下标。
pub(crate) fn find_seq(hay: &[char], needle: &str, from: usize) -> Option<usize> {
    let n = needle.chars().count();
    if n == 0 || from + n > hay.len() {
        return None;
    }
    (from..=hay.len() - n).find(|&i| match_token(hay, i, needle).is_some())
}

/// `hay.startswith(needle)`，按码点。
pub(crate) fn starts_with(hay: &[char], needle: &str) -> bool {
    match_token(hay, 0, needle).is_some()
}

/// `needle in hay`，按码点。
pub(crate) fn contains(hay: &[char], needle: &str) -> bool {
    find_seq(hay, needle, 0).is_some()
}

/// python 口径的 `\s*`：跳掉零个或多个空白（含 `\x1c-\x1f`），返回之后的下标。
///
/// 与上面的 [`skip_ws`] **不是同一个判据**：那条扫的是 Rust / JS 源码，用的是
/// `char::is_whitespace()`；这条扫文档文本，要跟上 CPython `re` 的 `\s`。合并成一条会让
/// `\x1c` 从源码侧凭空变成空白。
pub(crate) fn skip_spaces(line: &[char], mut i: usize) -> usize {
    while line.get(i).is_some_and(|c| crate::pyscan::is_py_space(*c)) {
        i += 1;
    }
    i
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TempDir;

    /// 两条不变量一起断言：换行必须保住（报错里的行号靠它），结果必须与期望逐字相同。
    /// 不断言「等长」：块注释的 `/*` 与 `*/` 四个字符是被吃掉的，不是被替换。
    fn check_stripped(input: &str, expected: &str, tokens: &[&str]) {
        let stripped = strip_noise(input);
        assert_eq!(
            stripped.matches('\n').count(),
            input.matches('\n').count(),
            "换行位置必须原样保住，否则报错里的行号会偏"
        );
        assert_eq!(stripped, expected);
        for token in tokens {
            assert!(
                !stripped.contains(token),
                "注释/字符串里的 {token:?} 不该被当成依赖边"
            );
        }
    }

    /// 空格个数由被抹掉的字符数决定。期望值一律用 `repeat` 拼出**可核对的构成**，
    /// 不手数空格——手数的期望值错一位，测试自己就成了噪声源。
    fn blank(prefix: &str, span: &str, suffix: &str) -> String {
        format!("{prefix}{}{suffix}", " ".repeat(span.chars().count()))
    }

    #[test]
    fn line_and_block_comments_become_spaces_but_keep_newlines() {
        let line = "// web_sys::window()";
        check_stripped(
            &format!("{line}\nlet x = 1;\n"),
            &format!("{}\nlet x = 1;\n", " ".repeat(line.chars().count())),
            &["web_sys::"],
        );
        // 块注释：两个记号被吃掉，中间内容变空格、换行留着。
        check_stripped("/* a\nb */let x = 1;", "  \n  let x = 1;", &["a", "b"]);
    }

    #[test]
    fn strings_are_blanked_but_lifetimes_survive() {
        let quoted = "\"views::board\"";
        check_stripped(
            &format!("pub const P: &str = {quoted};"),
            &blank("pub const P: &str = ", quoted, ";"),
            &["views::"],
        );
        let kept = strip_noise("fn f(s: &'a str) {}");
        assert_eq!(kept, "fn f(s: &'a str) {}", "生命周期不是字符串，不能抹");
        // 照搬 python 的判据：只有「第三个字符是引号、且第二个字符不是字母数字」才算
        // 字符字面量。所以 `' '` 被抹、`'x'` 不被抹。看着像原实现的洞，但迁移阶段
        // 逐字保留——改掉它换的是结论而不是语言，那要单独一条 commit 与理由。
        let space_lit = "' '";
        check_stripped(
            &format!("let c = {space_lit};"),
            &blank("let c = ", space_lit, ";"),
            &[],
        );
        assert_eq!(strip_noise("let c = 'x';"), "let c = 'x';");
    }

    #[test]
    fn escapes_inside_strings_do_not_close_them() {
        // 源码里的 `"web_sys::\""`：反斜杠那一格不闭合字符串，后面的引号才是结尾。
        let quoted = "\"web_sys::\\\"\"";
        check_stripped(
            &format!("let a = {quoted}; let b = 1;"),
            &blank("let a = ", quoted, "; let b = 1;"),
            &["web_sys::"],
        );
    }

    #[test]
    fn unterminated_block_comment_blanks_the_rest() {
        // 找不到 */ 就把剩下的全部抹掉（行号仍保住）——与 python 一致。
        check_stripped(
            "let a = 1;\n/* x\nlet b = 2;\n",
            "let a = 1;\n  \n          \n",
            &["let b"],
        );
    }

    #[test]
    fn walk_sorts_by_path_components_not_by_string() {
        let s = TempDir::new("walk-order");
        s.write("src/b.rs", "");
        s.write("src/a/c.rs", "");
        s.write("src/a.rs", "");
        let files = rs_files(&s.join("src"));
        let names: Vec<String> = files.iter().map(|p| rel_to(p, &s.path)).collect();
        // 整串比会先撞 `.`（0x2e）与 `/`（0x2f），`a.rs` 反而排在 `a/c.rs` 前面；
        // 逐组件比才是 python `sorted(Path...)` 的序（已拿 3.15 实测对齐）。
        assert_eq!(
            names,
            vec!["src/a/c.rs", "src/a.rs", "src/b.rs"],
            "按组件比时 `a/` 排在 `a.rs` 之前（`a` < `a.rs`）——实测 python 的 Path 排序就是这个序"
        );
    }

    /// 这一族数的是**码点**，不是字节：`&str` 的方法按字节，而 `chars()` 数出来的下标按码点，
    /// 两者混用会在中文文档里静默切错一格（或 panic 在字符中间）。
    #[test]
    fn the_index_layer_counts_codepoints_not_bytes() {
        let line: Vec<char> = "前缀死链".chars().collect(); // 每字 3 字节、1 个码点
        assert_eq!(find_seq(&line, "死链", 0), Some(2));
        assert_eq!(find_seq(&line, "死链", 3), None);
        assert!(starts_with(&line, "前缀"));
        assert!(!starts_with(&line, "死链"));
        assert!(contains(&line, "链"));
        assert!(!contains(&line, "不存在"));
        // 空 needle：python 的 `find("")` 给 0，这里一律给 None——调用方不该拿空串来比。
        assert_eq!(find_seq(&line, "", 0), None);
        // `skip_spaces` 跟 CPython 的 `\s`：`\x1c` 算空白；`skip_ws` 扫源码，不算。
        let odd: Vec<char> = "\u{1c} 标题".chars().collect();
        assert_eq!(skip_spaces(&odd, 0), 2);
        assert_eq!(skip_ws(&odd, 0), 0);
    }
}
