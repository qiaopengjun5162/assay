//! platform 边界门禁：`web_sys::` 与裸摸 `window` / `document` 只许出现在 `crates/web/src/platform/`（W073）。
//!
//! 迁自 `scripts/check-web-platform.sh`（那段 shell 只是参数壳，判定全在里面内联的 python）。
//! 为什么需要它：W005 已经把散在视图里的 `web_sys::` 搬进了 `platform/` 一个目录，但那是
//! **手搬**，不是约束。半年后视图里会重新长出 `window().unwrap()`：每次都有当场理由
//! （「就这一次取个尺寸」），而平台层带 native 降级、视图层不带——一旦绕过，页面在
//! `cargo test` 里就渲染不出来，可是浏览器里看不出任何异常，没人会当场发现。
//!
//! 与 [`crate::layers`]（W007）的分工，两条都在 `just check` 里，不重叠：
//!
//! · layers —— **分层基线**。管业务层 `web_sys::` 的按文件计数与空基线、charts/format
//!   不许引 Leptos、ui 不许反向依赖 views。口径是**计数**，为的是将来松口时能按文件放行。
//! · 本门禁 —— **零容忍的入口唯一性**。web_sys 之外还管**裸摸浏览器全局**：
//!   `window()` / `document.xxx()` / `navigator()` / `localStorage` 这类不写 `web_sys::`
//!   也照样越过平台层的写法（layers 的 token 是 `web_sys::`，抓不到它们，因为那些调用
//!   往往前面只写一句 `use web_sys::...`）。命中时不只报文件，还给一句「该搬去哪个
//!   platform 模块」——报错要能直接照着做。
//!
//! 刻意不管：命名风格、CSS、注释里提到的模块名（注释与字符串里的 `web_sys` 不算）；
//! `JsCast` / `dyn_into` 这类「事件类型转换」留在视图里（Leptos 事件签名本身就要求），
//! 不当成越界——误报会训练人忽略门禁，比漏报更坏。同理放过 `set_timeout_with_handle`：
//! 它是 Leptos 的再导出，native 下也活。
//!
//! 剥离与 [`crate::layers`] 共用 [`crate::strip::strip_noise`]，不抄第二份：两道门禁
//! 对同一个文件给出不同答案，比一道都不给更坏。
//!
//! 正则没有引 crate：python 侧用了 `(?<![A-Za-z0-9_])` 这种 lookbehind，Rust 的 `regex`
//! 不支持，硬搬必然改语义。所以这里把每条规则写成手写的定位函数——看着比正则啰嗦，
//! 但它把「为什么是 lookbehind 而不是 `\b`」这件事写进了代码而不是注释里。

use std::io::Write;
use std::path::{Path, PathBuf};

use crate::links::py_is_word;

const SRC_REL: &str = "crates/web/src";
/// `web_sys` 与裸摸全局唯一允许出现的目录（相对 crates/web/src）。
const HOME: &str = "platform/";

/// 规则的判定形态。四种覆盖了 python 侧那五条正则的全部差异，
/// 差异不是风格问题：少一个 lookbehind 就会把 `self.window()` 判成越界。
enum Kind {
    /// 字面 token，无 lookbehind：`web_sys::`、`console::`。
    /// 后者刻意不带 lookbehind——`web_sys::console::` 也要被抓到（再由已限定判断放行）。
    Token(&'static str),
    /// 裸调用：标识符前不能是 ASCII 单词字符，后面允许空白再跟 `(`。
    Call(&'static str),
    /// 多拼法的裸调用（storage 的四种写法）。顺序即候选顺序，与 python 的交替一致。
    CallAny(&'static [&'static str]),
    /// 裸引用：前面不能是 ASCII 单词字符，后面必须到词尾（python 的 `\b`，按 unicode 判）。
    Word(&'static str),
}

struct Rule {
    name: &'static str,
    kind: Kind,
    /// 建议搬去的出口。`web_sys` 那条按符号另算，所以这里留空。
    suggestion: &'static str,
}

/// 顺序即输出顺序：同一文件里先报 web_sys 再报其余，命中按位置升序。
/// 报错顺序变了会让人以为「上次报的那条消失了」，所以这条表不能重排。
const RULES: &[Rule] = &[
    Rule {
        name: "web_sys",
        kind: Kind::Token("web_sys::"),
        suggestion: "",
    },
    Rule {
        name: "window",
        kind: Kind::Call("window"),
        suggestion: "platform::dom::window()",
    },
    Rule {
        name: "document",
        kind: Kind::Word("document"),
        suggestion: "platform::dom 的查询 / 量尺寸出口",
    },
    Rule {
        name: "storage",
        kind: Kind::CallAny(&[
            "local_storage",
            "localStorage",
            "session_storage",
            "sessionStorage",
        ]),
        suggestion: "platform::storage",
    },
    Rule {
        name: "navigator",
        kind: Kind::Call("navigator"),
        suggestion: "platform::clipboard（或 platform::url）",
    },
    Rule {
        name: "location",
        kind: Kind::Call("location"),
        suggestion: "platform::url",
    },
    Rule {
        name: "frame",
        kind: Kind::Call("request_animation_frame"),
        suggestion: "platform::raf",
    },
    Rule {
        name: "console",
        kind: Kind::Token("console::"),
        suggestion: "platform::error",
    },
];

/// `web_sys::X` 的 X → 该去哪个模块。表外的符号给一句通用的，不猜。
const WEB_SYS_HOME_BY_SYMBOL: &[(&str, &str)] = &[
    ("window", "platform::dom::window()"),
    ("document", "platform::dom"),
    ("Element", "platform::dom::Element"),
    ("HtmlElement", "platform::dom::Element"),
    ("Event", "platform::dom::Event"),
    ("FocusEvent", "platform::dom::FocusEvent"),
    ("KeyboardEvent", "platform::dom::KeyboardEvent"),
    ("PointerEvent", "platform::dom::PointerEvent"),
    ("Storage", "platform::storage"),
    ("Navigator", "platform::clipboard"),
    ("Location", "platform::url"),
    ("console", "platform::error"),
    ("Blob", "platform::download"),
    ("Url", "platform::download"),
    ("File", "platform::file"),
    ("FileList", "platform::file"),
    ("ServiceWorkerContainer", "platform::sw"),
    ("MediaQueryList", "platform::media"),
    ("FontFaceSet", "platform::fonts"),
];

const WEB_SYS_GENERIC: &str = "platform/ 里对应的具名出口（先看 platform/ 有没有现成的，别新造）";

/// 允许的前缀：这些写法已经是「经由平台层」或「不是浏览器全局」了。
///
/// `web_sys::` 排在末尾是有原因的：它由 web_sys 那条规则报，同一个调用不该再按
/// window/document 报第二遍（一行两报会让人以为有两处）。
const QUALIFIED_SUFFIX: &[&str] = &["platform::", "shell::", "dom::", ".", "fn", "web_sys::"];

/// 一处命中：文件、行号、规则名、建议。
#[derive(Debug)]
struct Hit {
    rel: String,
    line: usize,
    rule: &'static str,
    suggestion: String,
}

impl Hit {
    /// selftest 的判据要在命中拼出的文本里子串匹配「报的是不是对的那一处」。
    fn describe(&self) -> String {
        format!(
            "{}:{}:{}:{}",
            self.rel, self.line, self.rule, self.suggestion
        )
    }
}

pub fn cli(argv: &[String]) -> u8 {
    let parsed = match crate::parse(argv, &["root"], &["selftest", "facts"]) {
        Ok(p) => p,
        Err(err) => {
            eprintln!(
                "{err}\n  assay-gates check-web-platform [--root <仓库根>] [--selftest] [--facts]"
            );
            return 2;
        }
    };
    if parsed.has("selftest") {
        return selftest();
    }
    let root = crate::flag_path(&parsed, "root")
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let (hits, scanned) = match scan(&root) {
        Ok(v) => v,
        Err(src) => {
            // 目录不在是「环境问题」，退 2；layers 那边同样情况算一次越界退 1。
            // 两边不一致是原样保留的既有行为——改它换的是结论，不是语言。
            eprintln!(
                "找不到前端源码目录 {}：这次改动可能换了目录结构",
                src.display()
            );
            return 2;
        }
    };
    if parsed.has("facts") {
        facts(&root, &hits, scanned);
        return 0;
    }
    report(&hits, scanned)
}

/// 返回 (命中清单, 扫描文件数)。扫描数含 `platform/`——它说的是「看过多少文件」，
/// 不是「判过多少文件」，报错里那句「111 个文件里」靠的是它。
fn scan(root: &Path) -> Result<(Vec<Hit>, usize), PathBuf> {
    let src = root.join(SRC_REL);
    if !src.is_dir() {
        return Err(src);
    }
    let files = crate::strip::rs_files(&src);
    let mut hits: Vec<Hit> = Vec::new();
    for path in &files {
        let rel = crate::strip::rel_to(path, &src);
        if rel.starts_with(HOME) {
            continue; // platform/ 就是这个 token 的家
        }
        let code = crate::strip::strip_noise(&read(path));
        let chars: Vec<char> = code.chars().collect();
        for rule in RULES {
            for at in positions(&chars, &rule.kind) {
                // 「已限定就跳过」只对非 web_sys 规则生效：`web_sys::` 本身就是越界本体，
                // 而它带在 `window` 前面时，正是靠这条豁免把同一行压成一次报告。
                if rule.name != "web_sys" && is_qualified(&chars, at) {
                    continue;
                }
                hits.push(Hit {
                    rel: rel.clone(),
                    line: newlines_before(&chars, at) + 1,
                    rule: rule.name,
                    suggestion: suggestion_for(rule, &chars, at),
                });
            }
        }
    }
    Ok((hits, files.len()))
}

/// 读源码。python 侧 `read_text(encoding="utf-8")` 遇到非法字节会抛，
/// 这里 lossy：门禁不该因为一个非 UTF-8 文件而崩在半路，扫不到就是漏报，
/// 而 `.rs` 不是 UTF-8 这件事由 rustc 自己先红。
fn read(path: &Path) -> String {
    let bytes = std::fs::read(path).unwrap_or_default();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// 一条规则在剥离后的源码里的全部命中起点，左起、不重叠——对齐 python `finditer`。
fn positions(code: &[char], kind: &Kind) -> Vec<usize> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < code.len() {
        match match_len(code, i, kind) {
            Some(len) => {
                out.push(i);
                i += len.max(1);
            }
            None => i += 1,
        }
    }
    out
}

/// 从 `i` 起这条规则能不能命中，能则给出吃掉多少字符。
fn match_len(code: &[char], i: usize, kind: &Kind) -> Option<usize> {
    match kind {
        Kind::Token(lit) => lit_at(code, i, lit),
        Kind::Call(word) => {
            if !lookbehind_ok(code, i) {
                return None;
            }
            call_at(code, i, word)
        }
        Kind::Word(word) => {
            if !lookbehind_ok(code, i) {
                return None;
            }
            let len = word.chars().count();
            if !starts_with(code, i, word) {
                return None;
            }
            // `\b`：`word` 以单词字符结尾，所以要求下一个字符不是单词字符（或已到结尾）。
            match code.get(i + len) {
                Some(c) if py_is_word(*c) => None,
                _ => Some(len),
            }
        }
        Kind::CallAny(words) => {
            if !lookbehind_ok(code, i) {
                return None;
            }
            words.iter().find_map(|w| call_at(code, i, w))
        }
    }
}

/// 字面 token：不需要 lookbehind，只需要前缀匹配。返回 token 长度。
fn lit_at(code: &[char], i: usize, lit: &str) -> Option<usize> {
    let len = lit.chars().count();
    if starts_with(code, i, lit) {
        Some(len)
    } else {
        None
    }
}

/// `标识符\s*\(`：前缀对得上后，跳过空白，必须落在 `(` 上。返回吃掉的字符数。
///
/// 为什么不是直接 `contains`：`fn window()` 和 `window ()` 在原实现里都算这一条规则
/// 命中（再靠已限定判断放过），只看紧邻的 `window(` 会把 `window ()` 漏掉。
fn call_at(code: &[char], i: usize, word: &str) -> Option<usize> {
    let wlen = word.chars().count();
    if !starts_with(code, i, word) {
        return None;
    }
    let mut j = i + wlen;
    while matches!(code.get(j), Some(c) if c.is_whitespace()) {
        j += 1;
    }
    match code.get(j) {
        Some('(') => Some(j - i + 1),
        _ => None,
    }
}

fn starts_with(code: &[char], i: usize, needle: &str) -> bool {
    needle
        .chars()
        .enumerate()
        .all(|(k, c)| code.get(i + k) == Some(&c))
}

/// python 的 `(?<![A-Za-z0-9_])`：前一个字符存在时不能是 **ASCII** 字母数字或下划线。
/// 这里刻意用 ASCII 而不是 `is_alphanumeric()`——`éwindow()` 在原实现里是要报的。
fn lookbehind_ok(code: &[char], i: usize) -> bool {
    match i.checked_sub(1).and_then(|k| code.get(k)) {
        Some(c) => !(c.is_ascii_alphanumeric() || *c == '_'),
        None => true,
    }
}

// `\b` 后置用的词字符判定走 `links::py_is_word`：原先这里写的是
// `char::is_alphanumeric()`，它比 python 的 `\w` 多认一批码点（`U+0345` 这类
// Other_Alphabetic 组合标记、`U+208F` 这类符号），多认即多一次假红。真实树与自测样本上
// 两版结论相同（扫的是 Rust 源码），换口径的理由与实测见 D148。

fn newlines_before(code: &[char], at: usize) -> usize {
    code[..at].iter().filter(|c| **c == '\n').count()
}

/// 匹配位置之前是不是已经带了平台路径 / 是方法调用 / 是函数定义本身。
///
/// `dom::window()` `crate::shell::window()` `m.window(…)` `fn window()` 都算已限定；
/// 真正要挡的是光秃秃的 `window()`——那才是在业务层直接摸浏览器全局。
fn is_qualified(code: &[char], at: usize) -> bool {
    // python 是 `code[:at].rstrip()` 再取尾部 `[A-Za-z0-9_:.]*`：先去掉尾部空白，
    // 再从剩下的尾巴往回收。少掉 rstrip 这一步，`m .window()` 就会漏判。
    let mut end = at;
    while matches!(code.get(end.saturating_sub(1)), Some(c) if c.is_whitespace()) && end > 0 {
        end -= 1;
    }
    let mut start = end;
    while matches!(code.get(start.saturating_sub(1)), Some(c) if is_path_char(*c)) && start > 0 {
        start -= 1;
    }
    let prefix: String = code[start..end].iter().collect();
    QUALIFIED_SUFFIX.iter().any(|s| prefix.ends_with(s))
}

/// 路径尾巴允许出现的字符（`self.` 的点、`crate::shell::` 的冒号都算）。
fn is_path_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == ':' || c == '.'
}

fn suggestion_for(rule: &Rule, code: &[char], at: usize) -> String {
    if rule.name != "web_sys" {
        return rule.suggestion.to_string();
    }
    // `web_sys::([A-Za-z_][A-Za-z0-9_]*)` 锚在命中处：把符号取出来查表。
    let head = match code.get(at..at + "web_sys::".chars().count()) {
        Some(_) => at + "web_sys::".chars().count(),
        None => return WEB_SYS_GENERIC.to_string(),
    };
    let mut end = head;
    if let Some(first) = code.get(head) {
        if first.is_ascii_alphabetic() || *first == '_' {
            end += 1;
            while matches!(code.get(end), Some(c) if c.is_ascii_alphanumeric() || *c == '_') {
                end += 1;
            }
        }
    }
    let symbol: String = code[head..end].iter().collect();
    WEB_SYS_HOME_BY_SYMBOL
        .iter()
        .find(|(k, _)| *k == symbol.as_str())
        .map_or_else(|| WEB_SYS_GENERIC.to_string(), |(_, v)| v.to_string())
}

fn report(hits: &[Hit], scanned: usize) -> u8 {
    if hits.is_empty() {
        println!(
            "platform 边界成立：{scanned} 个文件里，platform/ 之外无 web_sys、无裸摸 window/document"
        );
        return 0;
    }
    let err = std::io::stderr();
    let mut err = err.lock();
    let _ = writeln!(
        err,
        "platform 边界被破坏（{} 处，扫过 {scanned} 个文件）：",
        hits.len()
    );
    for hit in hits {
        let _ = writeln!(
            err,
            "  crates/web/src/{}:{}  [{}]",
            hit.rel, hit.line, hit.rule
        );
        let _ = writeln!(err, "    搬去 {}", hit.suggestion);
    }
    let _ = write!(
        err,
        "\n业务层不直接摸浏览器：API 归 platform/，那一层带 native 降级，页面因此在 cargo test\n\
         里能整页渲染。平台层确实没有现成出口时，先补 platform/ 再改调用点（W005）。\n"
    );
    1
}

/// 迁移期的核对表：逐文件落「剥离后的内容哈希 + 命中位置」。
///
/// 为什么要有它：这道门禁在真实代码上是零命中，「两边都退出 0」对两个都写错的实现
/// 同样成立。这张表把 111 个真实文件的中间状态纳入比较面（见 `docs/PYTHON_PORT_PLAN_ZH.md`）。
fn facts(root: &Path, hits: &[Hit], scanned: usize) {
    let mut by_file: std::collections::BTreeMap<String, Vec<String>> =
        std::collections::BTreeMap::new();
    for hit in hits {
        by_file
            .entry(hit.rel.clone())
            .or_default()
            .push(format!("{}:{}", hit.line, hit.rule));
    }
    println!("# files\t{scanned}");
    let src = root.join(SRC_REL);
    for path in crate::strip::rs_files(&src) {
        let rel = crate::strip::rel_to(&path, &src);
        let joined = by_file.get(&rel).map_or("-".to_string(), |v| v.join(","));
        // 剥离哈希对所有文件都算，含 `platform/`：跳过的目录也要能对得上，
        // 才能证明「跳过它」这件事两边跳的是同一个目录、读的是同一份字节。
        let hash = crate::strip::sha16(&crate::strip::strip_noise(&read(&path)));
        println!("{rel}\t{hash}\t{joined}");
    }
}

/// 负向自测：造越界样本，既证明「会红」也证明「不乱红」。不碰真实代码。
///
/// 每个场景从一份最小可通关的树开始，只改一处；判据是退出码 + 命中处数，
/// 另加一条子串确认报的是对的那一处（报对了规则比「反正红了」有用）。
fn selftest() -> u8 {
    struct Case {
        name: &'static str,
        write: Option<(&'static str, &'static str)>,
        want_rc: u8,
        want_sub: &'static str,
    }
    // want_n 在原实现里默认等于 want_rc（0 = 不该报，1 = 恰好一处）；
    // 给数字是为了钉住「同一行不许两报」这类退化——`web_sys::window()` 曾同时被
    // web_sys 与 window 两条规则各报一次，看着像两处。这里两边都是 1 处。
    let cases = vec![
        Case {
            name: "干净骨架",
            write: None,
            want_rc: 0,
            want_sub: "",
        },
        Case {
            name: "views 里加一行 web_sys::（卡片验收那条）",
            write: Some((
                "views/mod.rs",
                "pub fn f() { let _ = web_sys::window(); }\n",
            )),
            want_rc: 1,
            want_sub: "platform::dom::window()",
        },
        Case {
            name: "ui 里裸摸 document",
            write: Some((
                "ui/mod.rs",
                "pub fn f() { let _ = document.get_element_by_id(\"x\"); }\n",
            )),
            want_rc: 1,
            want_sub: "platform::dom",
        },
        Case {
            name: "state 里裸调 window()",
            write: Some((
                "state/mod.rs",
                "pub fn f() { let _ = window().unwrap(); }\n",
            )),
            want_rc: 1,
            want_sub: "platform::dom::window()",
        },
        Case {
            name: "views 里裸用 localStorage",
            write: Some(("views/mod.rs", "pub fn f() { let _ = localStorage(); }\n")),
            want_rc: 1,
            want_sub: "platform::storage",
        },
        Case {
            name: "web_sys 的 Storage 给对建议",
            write: Some(("ui/mod.rs", "pub fn f() -> web_sys::Storage { todo!() }\n")),
            want_rc: 1,
            want_sub: "platform::storage",
        },
        Case {
            name: "platform/ 自己不受管",
            write: Some((
                "platform/mod.rs",
                "pub fn f() -> Option<web_sys::Window> { web_sys::window() }\n",
            )),
            want_rc: 0,
            want_sub: "",
        },
        Case {
            name: "注释里的 web_sys 放过",
            write: Some((
                "views/mod.rs",
                "/// 这里本来用 web_sys::window()。\n/* 也是 web_sys::window() */\npub fn f() {}\n",
            )),
            want_rc: 0,
            want_sub: "",
        },
        Case {
            name: "字符串里的 web_sys 放过",
            write: Some(("ui/mod.rs", "pub const P: &str = \"web_sys::window()\";\n")),
            want_rc: 0,
            want_sub: "",
        },
        Case {
            name: "已经走 platform::dom::window() 放过",
            write: Some((
                "app.rs",
                "pub fn f() { let _ = platform::dom::window(); }\n",
            )),
            want_rc: 0,
            want_sub: "",
        },
        Case {
            name: "已经走 shell::window() 放过",
            write: Some((
                "state/mod.rs",
                "pub fn f() { let _ = crate::shell::window(); }\n",
            )),
            want_rc: 0,
            want_sub: "",
        },
        Case {
            name: "方法调用 window(…) 放过",
            write: Some(("ui/mod.rs", "pub fn f() { let _ = self.window(1.0); }\n")),
            want_rc: 0,
            want_sub: "",
        },
        Case {
            name: "函数定义 fn window 放过",
            write: Some(("shell.rs", "pub fn window() -> Option<u32> { None }\n")),
            want_rc: 0,
            want_sub: "",
        },
        Case {
            name: "set_timeout_with_handle 放过（Leptos 再导出）",
            write: Some((
                "ui/mod.rs",
                "pub fn f() { let _ = set_timeout_with_handle(); }\n",
            )),
            want_rc: 0,
            want_sub: "",
        },
    ];

    let mut failed = 0usize;
    for (idx, case) in cases.iter().enumerate() {
        let tmp = crate::TempDir::new(&format!("boundary-{idx}"));
        for dir in ["views", "ui", "state", "platform", "charts", "format"] {
            tmp.write(&format!("{SRC_REL}/{dir}/mod.rs"), "// 骨架\n");
        }
        if let Some((rel, text)) = case.write {
            tmp.write(&format!("{SRC_REL}/{rel}"), text);
        }
        let (hits, _) = scan(&tmp.path).expect("骨架树应当扫得动");
        let got_rc = if hits.is_empty() { 0 } else { 1 };
        let want_n = usize::from(case.want_rc != 0);
        let text: Vec<String> = hits.iter().map(Hit::describe).collect();
        let ok = got_rc == case.want_rc
            && hits.len() == want_n
            && (case.want_sub.is_empty() || text.iter().any(|t| t.contains(case.want_sub)));
        if ok {
            println!("PASS {}", case.name);
        } else {
            failed += 1;
            let sub = if case.want_sub.is_empty() {
                String::new()
            } else {
                format!(" 且报出 '{}'", case.want_sub)
            };
            println!(
                "FAIL {}：期望退出 {}、命中 {want_n} 处{sub}，实际退出 {got_rc}，命中 {text:?}",
                case.name, case.want_rc
            );
        }
    }

    // 最后一条是环境：源码目录不在时必须 exit 2，不能悄悄绿。
    let missing = crate::TempDir::new("boundary-missing");
    match scan(&missing.join("nope")) {
        Err(_) => println!("PASS 源码目录缺失 → 环境问题（exit 2）"),
        Ok((hits, _)) => {
            failed += 1;
            println!("FAIL 源码目录缺失：没有报错，返回 {hits:?}");
        }
    }

    let total = cases.len() + 1;
    println!("自测：{}/{total} 通过", total - failed);
    if failed == 0 {
        0
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_scenario_behaves_as_declared() {
        assert_eq!(
            super::selftest(),
            0,
            "check-web-platform 的负向自测必须全过：有一组样本不按预期红/绿，\
             说明这道门禁要么挡不住越界，要么在乱挡"
        );
    }

    /// 拿到一个 token 在字符序列里的起点。手写索引易错位（这一条已经错过一次），
    /// 一律算出来：断言里的数字该是「意图」，不该是「我数了几个字符」。
    fn at(code: &[char], token: &str) -> usize {
        (0..code.len())
            .find(|&i| starts_with(code, i, token))
            .unwrap_or_else(|| panic!("样本里没有 {token}"))
    }

    #[test]
    fn lookbehind_is_ascii_only_and_qualification_reads_the_path_tail() {
        let chars: Vec<char> = "let a = éwindow();\n".chars().collect();
        // é 不在 python 的 `[A-Za-z0-9_]` 里，所以这一处照样算裸摸。
        // （反过来，「我document」那种 ASCII 前缀就是要挡不住，见 `mydocument` 那一例。）
        assert!(lookbehind_ok(&chars, at(&chars, "window")));
        let qualified: Vec<char> = "self.window(1.0)".chars().collect();
        assert!(
            is_qualified(&qualified, at(&qualified, "window")),
            "m.window() 是方法调用，不算越界"
        );
        let defined: Vec<char> = "pub fn window()".chars().collect();
        assert!(
            is_qualified(&defined, at(&defined, "window")),
            "fn window 是定义本身"
        );
        let plain: Vec<char> = "let _ = window();".chars().collect();
        assert!(
            !is_qualified(&plain, at(&plain, "window")),
            "光秃秃的 window() 才是要挡的那个"
        );
        // rstrip 那一转的真实作用：点和名字之间隔了空白，仍算方法调用。
        let spaced: Vec<char> = "m .window()".chars().collect();
        assert!(
            is_qualified(&spaced, at(&spaced, "window")),
            "「m .window()」不能漏判——少了 rstrip 就漏"
        );
    }

    #[test]
    fn web_sys_and_window_on_one_line_are_reported_once() {
        // 这条钉住 QUALIFIED_SUFFIX 末尾那个 web_sys:: 的作用：去掉它就会一行两报。
        let tmp = crate::TempDir::new("boundary-oneline");
        for dir in ["views", "ui", "state", "platform", "charts", "format"] {
            tmp.write(&format!("{SRC_REL}/{dir}/mod.rs"), "// 骨架\n");
        }
        tmp.write(
            &format!("{SRC_REL}/views/mod.rs"),
            "pub fn f() { let _ = web_sys::window(); }\n",
        );
        let (hits, _) = scan(&tmp.path).expect("骨架树应当扫得动");
        let names: Vec<&str> = hits.iter().map(|h| h.rule).collect();
        assert_eq!(names, vec!["web_sys"], "`web_sys::window()` 只能报一处");
    }
}
