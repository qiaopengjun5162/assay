//! 架构边界门禁：把 AGENTS.md「分层边界」那三条话变成可判定的红。
//!
//! 迁自 `scripts/check-architecture.py`（775 行 / 29,980 字节）+ `scripts/check-architecture.sh`
//! （28 行，只负责 `cd` 到仓库根再 exec python）。为什么需要它：边界写进文档只挡得住
//! 第一次。`core` 里多一句 `std::fs::read`、前端多引一个 `assay-core`，都编译通过、
//! 测试通过，只是「纯函数」与「前端不共享 core 类型」这两个前提没了。
//!
//! 只回答五个能一票否决的问题：
//!
//! 1. **crate 依赖方向**（[`check_layering`]）：每个 crate 的内部依赖必须落在
//!    [`ALLOWED_EDGES`] 里。读的是 `Cargo.toml` 的 `path` 与 `workspace = true` 两条线索
//!    ——`{ workspace = true }` 的写法要顺着根 `[workspace.dependencies]` 还原成路径，
//!    否则方向检查可以被这一层绕过。
//! 2. **纯判定模块不碰 IO**（[`check_pure_modules`]）：[`PURE_MODULES`] 列出的模块源码里
//!    不得出现 [`FORBIDDEN_IN_PURE`] 的任何 token。
//! 3. **前端不引用 core 的符号**（[`check_web_independence`]）：绕过依赖声明直接
//!    `assay_core::` 也要挡。
//! 4. **`Facts` 只在 checks.rs 构造**（[`check_facts_construction`]）：判定吃的是
//!    `PureFacts`，而它只能由 `Facts` 派生。别处手拼事实，同一批数据会因代码分支不同
//!    得到不同结论，且没有编译错误。
//! 5. **前端与 CI 不直连上游平台**（[`check_no_upstream`]）：[`UPSTREAM_HOSTS`] 只许出现在
//!    存证侧（`crates/core`）与代理（`proxy/`）。这条是 CLAUDE.md 硬约束 8 / 9 唯一可判定
//!    的内核（那两条原先一条是假陈述、一条没有门禁，见 D143）。
//!
//! 刻意不检查：命名风格、注释质量、依赖版本、`unsafe` 用量。那些不是边界问题，混进来
//! 只会让这道门禁变成又一个「改一行文案就红」的噪声源。
//!
//! 与 `layers.rs` / `boundary.rs` 的关系要写清：那两道用的是
//! [`crate::strip::strip_noise`]，这里**不复用它**，因为三份剥离实现的语义确实不同——
//! 本文件内 [`strip_line_comments`] 保留字符串内容（`checks.rs` 的文档里正当地提到
//! `ureq`），[`sanitize_rust`] 把注释与字面量抹成空格且**严格等长**（数括号要靠它对齐
//! 行号），而 `strip_noise` 删注释但块注释吃掉定界符。把三者合成一份「更好的」剥离，
//! 换的正是它们各自依赖的那个性质。

use std::io::Write;
use std::path::{Path, PathBuf};

// 扫描最小件各只有一份：`proxy.rs` 扫 JS、本模块扫 Rust，但「什么算词字符」（`links::py_is_word`）
// 「`\s*` 吃什么」（`strip::skip_ws`）必须是同一个答案，否则两道门禁会分叉。词字符那份原先在
// `strip::is_word`，用 `char::is_alphanumeric()`，与 python 的 `\w` 差 14,343 个码点，见 D148。
use crate::links::py_is_word;
use crate::strip::{match_token, skip_ws};

/// 允许的内部依赖边。键是 crate 目录，值是它能依赖的 crate 目录集合。
///
/// `judge` 是纯判定层（字段分类 / 阈值 / 问题分 / 清单闭包 / 脱敏），不引 ureq / tar /
/// flate2，所以能编到 `wasm32-unknown-unknown`——浏览器实时判定要现场跑完整条判定链，
/// 而 `core` 带着阻塞式 HTTP 与 `std::thread`，编不进去。`core` 整体 re-export `judge`
/// 的模块，所以下游路径一个都没变。
const ALLOWED_EDGES: &[(&str, &[&str])] = &[
    ("crates/judge", &[]),
    ("crates/core", &["crates/judge"]),
    ("crates/cli", &["crates/core"]),
    // 前端依赖 judge（纯判定子集）：实时模式要在浏览器里现场跑判定链与表格指纹，
    // 前端另写一遍不会编译报错，只会让同一个平台在两条链上给出不同结论——
    // 而产物门禁验的全是存证那一侧，验不到实时侧。
    // 仍**不许**依赖 core（带 ureq / std::thread，编不到 wasm），见 check_web_independence。
    ("crates/web", &["crates/judge"]),
    ("crates/api", &["crates/core"]),
    // 门禁与构建期工具（D12 的兑现位）。**不许依赖 core**：它判的是仓库自身的文档与
    // 产物，一旦能 import 判定链，「口径只有一处实现」就会被第二个消费方稀释——
    // 真要读口径，读产物（summary.json / data.json），别读源码里的常量。
    ("crates/gates", &[]),
];

/// 必须是纯函数的模块（文件名去扩展名），值与理由一起打印，红的时候人能看懂。
/// 物理上住在 `crates/judge/src/`（`core` 只 re-export）。
const PURE_MODULES: &[(&str, &str)] = &[
    ("matrix", "矩阵解析"),
    ("scoring", "字段分类与问题分（不变量 1）"),
    ("guard", "解释层数字护栏"),
    ("util", "纯工具"),
    ("checks", "阈值与权重登记表（不变量 10）"),
    ("bundle", "产物清单与闭包判定（不变量 12）"),
    // 指纹搬进来是因为实时模式要在浏览器里当场算它（整响应字节不可复现，
    // 实时与存证唯一可比的口径就是这张表，见 D123）。它引 `sha2` 与 `serde_json`，
    // 两者都编得到 wasm；真正的风险是格式被改，所以纯度门禁之外还有 golden 测试。
    ("fingerprint", "样例表格指纹（不变量 2）"),
    // 平台响应 → 判定输入的纯解析。实时模式要在浏览器里解析同一份响应，与存证走
    // 同一份实现——两套解析不会报错，只会让同一个平台在两条链上给出不同结论。
    (
        "source",
        "源契约与跨平台纯函数（CatalogSource / DatasetMeta / 拼页 / 单元格口径）",
    ),
    ("zj", "浙江平台响应形状"),
    ("hzdata", "赛事 hzdata 响应形状"),
    // 判定输入 → `Dataset` 的测量。搬进来是因为实时模式要在浏览器里对同一条数据算出
    // 同一份条目：前端另写一遍不会编译报错，而产物门禁只看存证那一侧。
    ("measure", "样例表 → 判定字段（不变量 1 / 10 的同一份实现）"),
];

/// 纯函数模块的源码目录。`core/src/util.rs` 只剩 `now_iso8601` 与 `parallel_fill`
/// （两者都上不了 wasm），但仍要在纯模块清单里被扫一遍。
const PURE_MODULE_DIRS: &[&str] = &["crates/judge/src", "crates/core/src"];

/// 纯函数模块里不允许出现的路径。匹配的是源码，不含注释与字符串。
const FORBIDDEN_IN_PURE: &[&str] = &[
    "std::fs",
    "std::process",
    "std::net",
    "std::env",
    "std::io",
    "ureq",
];

/// 依赖表的表名。`[package]` 里的同名键不会命中——这里认的是表，不是键。
const DEP_TABLES: &[&str] = &["dependencies", "dev-dependencies", "build-dependencies"];

/// 判定事实的唯一构造入口所在文件。`fires_core` 只吃 `PureFacts`，而 `PureFacts`
/// 只能由 `Facts` 派生——所以 `Facts` 的构造必须收敛到这一处，否则同一批数据在不同
/// 调用路径上会被喂进不同的事实，结论不再由数据决定。
const FACTS_HOME: &str = "crates/judge/src/checks.rs";

/// 已登记的只读消费点：它们只是调用唯一构造入口 `Facts::of`，把数据集原样交给
/// `schema_mismatch` / `fires`，没有手拼任何字段。按「文件 + 去掉首尾空白后的整行」
/// 登记：行号漂移不会误伤，但新增一处调用不会被这句话盖住。
/// 新增消费点要么改成在 checks.rs 内取事实，要么在此登记并写清为什么安全。
const FACTS_REGISTERED_CALLS: &[(&str, &[&str])] = &[
    (
        "crates/core/src/aggregate.rs",
        &[
            ".filter(|i| crate::checks::schema_mismatch(&crate::checks::Facts::of(i)))",
            "if crate::checks::schema_mismatch(&crate::checks::Facts::of(i)) {",
        ],
    ),
    (
        "crates/cli/src/commands.rs",
        &["let facts = checks::Facts::of(d);"],
    ),
    // 唯一一条「没有基准日」的退路：整批都没有更新时间时才走这里，交出去的就是数据集
    // 本身，没有手拼任何字段。只要有更新时间就必走 `with_catalog`，而那条分支拿不到
    // 本批 `run.json` 会直接报错（不变量 4）。
    ("crates/cli/src/term.rs", &["_ => checks::Facts::of(d),"]),
];

/// `.worktrees` 是并行开发时挂在主仓库里的独立 checkout：它有自己的 git 状态，
/// 里面的代码归那个分支管，不算本仓库的边界。漏掉它会在主工作区跑门禁时把别人分支的
/// 越界代码算到自己头上——CI 全新 checkout 不受影响，只有本地会红。
const EXCLUDED_DIR_PARTS: &[&str] = &[
    "target",
    "dist",
    "vendor",
    ".workbuddy",
    ".git",
    "node_modules",
    ".worktrees",
];

/// 上游平台域名。只有存证侧（`crates/core`）与代理（`proxy/`）可以出现它们。
///
/// 为什么这条要机器守：前端一旦直连上游，浏览器现场算哈希的对象就不是代理转过来的那串
/// 字节（不变量 16 的前提），而且浏览器发不出 `Referer`，取到的会是另一类响应；
/// CI 一旦直连，门禁结果就取决于对方服务当天好不好，「同一提交重跑结论相同」没了。
/// 两处今天都是零命中，所以这道规则的价值全在负向自测上——见 [`scenarios`]。
const UPSTREAM_HOSTS: &[&str] = &["data.zjzwfw.gov.cn", "hzdata.coze.site"];

/// 不许出现上游域名的两处。**目录不存在也判红**：把目录整个删掉等于让规则消失，
/// 那是躲门禁不是修门禁。
const NO_UPSTREAM_DIRS: &[&str] = &["crates/web", ".github/workflows"];

/// 扫哪些后缀。`dist` / `target` / `vendor` 由 [`EXCLUDED_DIR_PARTS`] 排除。
const UPSTREAM_SCAN_EXTS: &[&str] = &[
    "rs", "toml", "js", "mjs", "json", "yml", "yaml", "html", "css",
];

/// 越界清单：`(位置, 人话说明)`。空表表示边界成立。
type Violation = (String, String);

/// 去掉行注释，**保留字符串字面量**。
///
/// 要处理这一步是因为 `checks.rs` 的模块文档里正当地提到了 `ureq`——直接 grep 会把
/// 一句解释判成越界。误报会训练人忽略门禁，比漏报更坏。
///
/// 与 `strip::strip_noise` 的两处实测差别，都不是「可以顺手统一」的地方：
///
/// 1. 字符串内容原样留下。这条规则判的是「代码里有没有出现某个路径 token」，而
///    `"assay-core"` 这种字符串在 `crates/api` 的文案里是真实依赖名的写法之一，
///    抹掉就漏判。
/// 2. 块注释不处理。`/* … ureq … */` 在 python 那份里就是会被判红——照搬，因为它
///    在整个仓库里没有出现过一次（出现过就会红，红了我们就会看见）。
fn strip_line_comments(src: &str) -> String {
    let chars: Vec<char> = src.chars().collect();
    let n = chars.len();
    let mut out = String::with_capacity(src.len());
    let mut i = 0usize;
    let mut in_str = false;
    let mut esc = false;
    while i < n {
        let c = chars[i];
        if in_str {
            out.push(c);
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
        if c == '"' {
            in_str = true;
            out.push(c);
            i += 1;
            continue;
        }
        if c == '/' && i + 1 < n && chars[i + 1] == '/' {
            while i < n && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

/// 把注释、字符串、字符字面量的内容替换成空格，保留换行与代码骨架，**严格等长**。
///
/// 只用于「数括号 / 找 token」：字符串里一个 `{` 或注释里的 `Facts::of` 不该被当证据。
/// 等长是硬要求——[`test_line_mask`] 要用同一套下标去标行号，长度一错，测试块的豁免
/// 就会盖到生产代码上（那是「该红的没红」，最坏的一种错）。
///
/// 三个照搬的细节：
///
/// 1. `'a` 这种生命周期没有闭合引号，单独放过（只前进一格），避免吞掉后文。
/// 2. `'x'` 三个字符全抹：判定从 `i+1` 起算，命中「下一个字符是单引号」时 `j += 2`
///    落在收尾引号之后，`blank(i, j)` 把开引号、内容、闭引号一起清空。
///    写成「只抹前两格」会留一个孤立引号，下一个引号就被当成开引号——豁免范围会变，
///    所以这里钉住迁移前那份的语义（见单测 `sanitizer_keeps_length_and_newlines`）。
/// 3. 原始字符串 `r"…"` / `r#"…"#` 整段抹掉；`r` 后面既不是 `#` 也不是引号时按普通
///    标识符走（`read`、`run` 这些词都以 r 开头）。
fn sanitize_rust(src: &str) -> String {
    let chars: Vec<char> = src.chars().collect();
    let n = chars.len();
    let mut out = chars.clone();
    let blank = |a: usize, b: usize, out: &mut Vec<char>| {
        for p in a..b.min(n) {
            if chars[p] != '\n' {
                out[p] = ' ';
            }
        }
    };

    let mut i = 0usize;
    while i < n {
        let c = chars[i];
        if c == '/' && i + 1 < n && chars[i + 1] == '/' {
            let mut j = i;
            while j < n && chars[j] != '\n' {
                j += 1;
            }
            blank(i, j, &mut out);
            i = j;
        } else if c == '/' && i + 1 < n && chars[i + 1] == '*' {
            let mut depth = 1usize;
            let mut j = i + 2;
            while j < n && depth > 0 {
                if chars[j] == '/' && j + 1 < n && chars[j + 1] == '*' {
                    depth += 1;
                    j += 2;
                } else if chars[j] == '*' && j + 1 < n && chars[j + 1] == '/' {
                    depth -= 1;
                    j += 2;
                } else {
                    j += 1;
                }
            }
            blank(i, j, &mut out);
            i = j;
        } else if c == 'r' && i + 1 < n && (chars[i + 1] == '#' || chars[i + 1] == '"') {
            let mut j = i + 1;
            let mut hashes = 0usize;
            while j < n && chars[j] == '#' {
                hashes += 1;
                j += 1;
            }
            if j < n && chars[j] == '"' {
                let term: Vec<char> = std::iter::once('"')
                    .chain(std::iter::repeat_n('#', hashes))
                    .collect();
                let mut k = j + 1;
                let mut found = n;
                while k + term.len() <= n {
                    if chars[k..k + term.len()] == term[..] {
                        found = k + term.len();
                        break;
                    }
                    k += 1;
                }
                blank(i, found, &mut out);
                i = found;
            } else {
                i += 1;
            }
        } else if c == '"' {
            let mut j = i + 1;
            while j < n {
                if chars[j] == '\\' {
                    j += 2;
                } else if chars[j] == '"' {
                    j += 1;
                    break;
                } else {
                    j += 1;
                }
            }
            blank(i, j, &mut out);
            i = j;
        } else if c == '\'' {
            let mut j = i + 1;
            if j < n && chars[j] == '\\' {
                j += 2;
                while j < n && chars[j] != '\'' {
                    j += 1;
                }
                j += 1;
            } else if j + 1 < n && chars[j + 1] == '\'' {
                j += 2;
            } else {
                i += 1;
                continue;
            }
            blank(i, j, &mut out);
            i = j;
        } else {
            i += 1;
        }
    }
    out.into_iter().collect()
}

/// 从 `open_idx` 处的 `{` 找到配对的 `}`。找不到就退到最后一个下标（python 同）。
fn brace_match(code: &[char], open_idx: usize) -> usize {
    let mut depth = 0usize;
    for (k, c) in code.iter().enumerate().skip(open_idx) {
        if *c == '{' {
            depth += 1;
        } else if *c == '}' {
            depth -= 1;
            if depth == 0 {
                return k;
            }
        }
    }
    code.len().saturating_sub(1)
}

/// 在 `code[from..]` 里找 `mod` + 空白 + `tests` + 空白 + `{`，返回 `(起始, 花括号下标)`。
///
/// 手写而不是正则：`\s` 要覆盖换行、`\b` 要按 Unicode 词字符判，而这里只有两个模式，
/// 为它引 `regex` 会让 gates 的依赖树从「只有 sha2」变成两条以上（D129 的取舍）。
fn find_mod_tests(code: &[char], from: usize) -> Option<(usize, usize)> {
    let mut i = from;
    while i < code.len() {
        // 词边界：`amod tests` 不算。
        if i == 0 || !py_is_word(code[i - 1]) {
            if let Some(open) = match_mod_tests(code, i) {
                return Some((i, open));
            }
        }
        i += 1;
    }
    None
}

/// 从 `at` 起试着匹配 `mod\s+tests\s*\{`，命中返回 `{` 的下标。
fn match_mod_tests(code: &[char], at: usize) -> Option<usize> {
    let mut i = at;
    for want in ['m', 'o', 'd'] {
        code.get(i).copied().filter(|c| *c == want)?;
        i += 1;
    }
    // `\b`：mod 之后必须不再是词字符（`mods` 不算）。
    if code.get(i).is_some_and(|c| py_is_word(*c)) {
        return None;
    }
    let before = i;
    i = skip_ws(code, i);
    if i == before {
        return None; // `\s+` 至少一个
    }
    for want in ['t', 'e', 's', 't', 's'] {
        code.get(i).copied().filter(|c| *c == want)?;
        i += 1;
    }
    if code.get(i).is_some_and(|c| py_is_word(*c)) {
        return None;
    }
    i = skip_ws(code, i);
    code.get(i).copied().filter(|c| *c == '{').map(|_| i)
}

/// 在 `code[from..]` 里找 `#\s*\[\s*cfg\s*\(\s*test\s*\)\s*\]`，返回 `(起始, 结束)`。
fn find_cfg_test(code: &[char], from: usize) -> Option<(usize, usize)> {
    let mut i = from;
    while i < code.len() {
        if code[i] == '#' {
            if let Some(end) = match_cfg_test(code, i) {
                return Some((i, end));
            }
        }
        i += 1;
    }
    None
}

/// 逐段吃掉「字面量 + 任意空白」（python 那边全是 `\s*`，零个或多个）；返回 `]` 之后的下标。
fn match_cfg_test(code: &[char], at: usize) -> Option<usize> {
    let mut i = at;
    for token in ["#[", "cfg", "(", "test", ")", "]"] {
        i = skip_ws(code, i);
        i = match_token(code, i, token)?;
    }
    Some(i)
}

/// 标出测试代码所在的行（1 基，返回 `mask[lineno]`）：`#[cfg(test)]` 标注的项与
/// `mod tests { … }` 整块。测试里造 `Facts` 是正当的（要喂边界用例），门禁只管生产路径。
fn test_line_mask(code: &[char]) -> Vec<bool> {
    let n = code.len();
    let mut char_mask = vec![false; n];
    let mut from = 0usize;
    while let Some((start, open)) = find_mod_tests(code, from) {
        let end = brace_match(code, open);
        for slot in char_mask.iter_mut().take(end + 1).skip(start) {
            *slot = true;
        }
        from = start + 1;
    }
    from = 0;
    while let Some((start, after)) = find_cfg_test(code, from) {
        let j = skip_ws(code, after);
        let semi = find_char(code, j, ';');
        let brace = find_char(code, j, '{');
        let end = match (semi, brace) {
            // 没有函数体（`#[cfg(test)] use …;`）就到分号；两者都没有就只盖到标注本身。
            (s, None) => s.unwrap_or(j),
            (Some(s), Some(b)) if s < b => s,
            // 否则整块到配对的 `}`。
            (_, Some(b)) => brace_match(code, b),
        };
        for slot in char_mask.iter_mut().take(end + 1).skip(start) {
            *slot = true;
        }
        from = start + 1;
    }

    // 每行的起始下标，用来把字符豁免映射成行豁免（bisect_right 的等价物）。
    let mut starts: Vec<usize> = vec![0];
    for (idx, ch) in code.iter().enumerate() {
        if *ch == '\n' {
            starts.push(idx + 1);
        }
    }
    let mut line_mask = vec![false; starts.len() + 1];
    let last = line_mask.len() - 1;
    for (idx, flag) in char_mask.iter().enumerate() {
        if *flag {
            let lineno = starts.partition_point(|s| *s <= idx);
            line_mask[lineno.min(last)] = true;
        }
    }
    line_mask
}

fn find_char(code: &[char], from: usize, target: char) -> Option<usize> {
    (from..code.len()).find(|k| code[*k] == target)
}

/// `\bFacts\s*::\s*of\b` 与 `\bFacts\s*\{`：命中即「在 checks.rs 之外构造事实」。
/// `\b` 让 `PureFacts {`、`HardFacts` 这类同后缀的标识符不被误伤。
///
/// 返回**至多两条**而不是首个命中：迁移前那份是两个 pattern 各扫一遍、
/// 各自报一条，同一行写成 `Facts::of(&Facts { .. })` 时会出两条红。合并成一条
/// 会少报——不影响退码，但会让「违规总数」这个可比较量对不上。
fn facts_hits(line: &str) -> Vec<&'static str> {
    let code: Vec<char> = line.chars().collect();
    // 所有 `\bFacts` 的起始下标（两个 pattern 共用的前缀）。
    let starts: Vec<usize> = (0..code.len())
        .filter(|&i| {
            (i == 0 || !py_is_word(code[i - 1])) && match_token(&code, i, "Facts").is_some()
        })
        .collect();
    let mut out: Vec<&'static str> = Vec::new();
    if starts.iter().any(|&i| facts_of_at(&code, i)) {
        out.push("调用了 `Facts::of`");
    }
    if starts.iter().any(|&i| facts_brace_at(&code, i)) {
        out.push("写了 `Facts { ... }` 字面量");
    }
    out
}

/// `Facts` 之后：`\s*::\s*of\b`。
fn facts_of_at(code: &[char], at: usize) -> bool {
    let Some(after) = match_token(code, at, "Facts") else {
        return false;
    };
    let j = skip_ws(code, after);
    let Some(colon_end) = match_token(code, j, "::") else {
        return false;
    };
    let k = skip_ws(code, colon_end);
    let Some(of_end) = match_token(code, k, "of") else {
        return false;
    };
    // 尾部 `\b`：`Facts::offset` 不算。
    !code.get(of_end).is_some_and(|c| py_is_word(*c))
}

/// `Facts` 之后：`\s*\{`。
fn facts_brace_at(code: &[char], at: usize) -> bool {
    match_token(code, at, "Facts")
        .map(|after| skip_ws(code, after))
        .is_some_and(|j| code.get(j) == Some(&'{'))
}

/// 路径里任何一段目录名命中排除表就跳过（`dist` 同时覆盖 crates/web/dist）。
fn is_excluded_rs(rel: &str) -> bool {
    let parts: Vec<&str> = rel.split('/').collect();
    parts[..parts.len().saturating_sub(1)]
        .iter()
        .any(|part| EXCLUDED_DIR_PARTS.contains(part) || part.starts_with("out-"))
}

fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|err| format!("读不到 {}：{err}", path.display()))
}

/// crate 目录 → 包名。包名和目录名不一致（`crates/cli` 叫 `assay`），依赖表里写的
/// 是包名，必须两边都认。
fn crate_dirs(root: &Path) -> Result<Vec<(String, String)>, String> {
    let mut out: Vec<(String, String)> = Vec::new();
    let base = root.join("crates");
    let entries = match std::fs::read_dir(&base) {
        Ok(rd) => rd,
        Err(_) => return Ok(out),
    };
    let mut names: Vec<String> = entries
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    for name in names {
        let cargo = base.join(&name).join("Cargo.toml");
        if !cargo.is_file() {
            continue;
        }
        let doc = crate::toml_min::parse(&read(&cargo)?)?;
        let Some(pkg) = doc
            .get("package")
            .and_then(|p| p.get("name"))
            .and_then(crate::toml_min::Toml::as_str)
        else {
            continue;
        };
        out.push((format!("crates/{name}"), pkg.to_string()));
    }
    Ok(out)
}

/// `[workspace.dependencies]` 里带 path 的条目。不读的话，`foo = { workspace = true }`
/// 这种写法会绕过依赖方向检查。
fn workspace_dep_paths(root: &Path) -> Result<Vec<(String, String)>, String> {
    let cargo = root.join("Cargo.toml");
    if !cargo.is_file() {
        return Ok(Vec::new());
    }
    let doc = crate::toml_min::parse(&read(&cargo)?)?;
    Ok(doc
        .get("workspace")
        .and_then(|w| w.get("dependencies"))
        .map(|deps| match deps {
            crate::toml_min::Toml::Table(entries) => entries
                .iter()
                .filter_map(|(name, spec)| {
                    spec.get("path")
                        .and_then(crate::toml_min::Toml::as_str)
                        .map(|p| (name.clone(), p.to_string()))
                })
                .collect(),
            _ => Vec::new(),
        })
        .unwrap_or_default())
}

/// 递归收集所有 `[dependencies]` 类表（含 target 限定与 build 依赖），保持出现顺序。
fn collect_dep_tables<'a>(
    node: &'a crate::toml_min::Toml,
    out: &mut Vec<&'a crate::toml_min::Toml>,
) {
    if let crate::toml_min::Toml::Table(entries) = node {
        for (key, value) in entries {
            if DEP_TABLES.contains(&key.as_str())
                && matches!(value, crate::toml_min::Toml::Table(_))
            {
                out.push(value);
            } else {
                collect_dep_tables(value, out);
            }
        }
    }
}

/// 把 `crates/cli/../core` 归一成 `crates/core`。
fn normalize(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            ".." => {
                parts.pop();
            }
            "." | "" => {}
            other => parts.push(other),
        }
    }
    parts.join("/")
}

/// 规则 1：crate 依赖方向。同时给出每个 crate 声明的内部依赖，供 `--facts` 打印。
pub fn declared_edges(root: &Path) -> Result<Vec<(String, Vec<String>)>, String> {
    let dirs = crate_dirs(root)?;
    let known: Vec<&str> = dirs.iter().map(|(d, _)| d.as_str()).collect();
    let ws_paths = workspace_dep_paths(root)?;
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for (crate_dir, _pkg) in &dirs {
        let cargo = root.join(crate_dir).join("Cargo.toml");
        let doc = crate::toml_min::parse(&read(&cargo)?)?;
        let mut tables = Vec::new();
        collect_dep_tables(&doc, &mut tables);
        let mut declared: Vec<String> = Vec::new();
        for table in tables {
            if let crate::toml_min::Toml::Table(entries) = table {
                for (dep_name, spec) in entries {
                    let target = match spec {
                        // 依赖表里的 path 相对于本 crate 目录。
                        crate::toml_min::Toml::Table(spec_map) => spec_map
                            .iter()
                            .find(|(k, _)| k == "path")
                            .and_then(|(_, v)| v.as_str())
                            .map(|p| format!("{crate_dir}/{p}")),
                        _ => None,
                    }
                    .or_else(|| {
                        // `[workspace.dependencies]` 里的 path 相对于仓库根——按 crate 目录
                        // 拼会得到 crates/web/crates/core 这种假路径，方向检查就被绕过去了
                        // （这条是自测抓出来的）。
                        let via_ws = match spec {
                            crate::toml_min::Toml::Table(spec_map) => {
                                spec_map
                                    .iter()
                                    .any(|(k, v)| k == "workspace" && v.is_true())
                                    && !spec_map.iter().any(|(k, _)| k == "path")
                            }
                            _ => false,
                        };
                        if via_ws {
                            ws_paths
                                .iter()
                                .find(|(name, _)| name == dep_name)
                                .map(|(_, p)| p.clone())
                        } else {
                            None
                        }
                    });
                    let Some(target) = target else { continue };
                    let resolved = normalize(&target);
                    if known.contains(&resolved.as_str()) && !declared.contains(&resolved) {
                        declared.push(resolved);
                    }
                }
            }
        }
        declared.sort();
        out.push((crate_dir.clone(), declared));
    }
    Ok(out)
}

fn check_layering(root: &Path) -> Result<Vec<Violation>, String> {
    let dirs = crate_dirs(root)?;
    if dirs.is_empty() {
        return Ok(vec![(
            "crates/*/Cargo.toml".to_string(),
            "一个 crate 都没读到：目录结构可能变了".to_string(),
        )]);
    }
    let mut bad: Vec<Violation> = Vec::new();
    for (crate_dir, declared) in declared_edges(root)? {
        let Some((_, allowed)) = ALLOWED_EDGES.iter().find(|(dir, _)| *dir == crate_dir) else {
            bad.push((
                crate_dir,
                "不在层规则表里：新增 crate 必须在 crates/gates/src/arch.rs 的 ALLOWED_EDGES 里登记它能依赖谁"
                    .to_string(),
            ));
            continue;
        };
        let allowed: Vec<&str> = allowed.to_vec();
        for dep in declared.iter().filter(|d| !allowed.contains(&d.as_str())) {
            let msg = if allowed.is_empty() {
                format!("依赖了 {dep}；允许的是 （无内部依赖）")
            } else {
                let mut sorted = allowed.clone();
                sorted.sort_unstable();
                format!(
                    "依赖了 {dep}；允许的是 [{}]",
                    sorted
                        .iter()
                        .map(|s| format!("'{s}'"))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
            bad.push((format!("{crate_dir}/Cargo.toml"), msg));
        }
    }
    Ok(bad)
}

fn read_code(path: &Path) -> Result<String, String> {
    let src = read(path)?;
    Ok(strip_line_comments(&src))
}

/// 规则 2：纯判定模块不碰 IO。
fn check_pure_modules(root: &Path) -> Vec<Violation> {
    let mut bad: Vec<Violation> = Vec::new();
    for (module, why) in PURE_MODULES {
        // 每个纯模块在两个目录里最多各有一份：`judge` 是实现，`core` 可能是留在本地的
        // 尾巴（`util` 就是这样）。两份都扫，缺了任何一份都不算红——只在一个目录里找的
        // 话，`core/src/util.rs` 那个尾巴就没人守了。
        let found: Vec<PathBuf> = PURE_MODULE_DIRS
            .iter()
            .map(|dir| root.join(dir).join(format!("{module}.rs")))
            .filter(|p| p.is_file())
            .collect();
        if found.is_empty() {
            bad.push((
                format!("crates/{{judge,core}}/src/{module}.rs"),
                format!("{why}：文件不在了，登记表该更新"),
            ));
            continue;
        }
        for src in found {
            let Ok(code) = read_code(&src) else { continue };
            let rel = src
                .strip_prefix(root)
                .unwrap_or(&src)
                .to_string_lossy()
                .replace('\\', "/");
            for token in FORBIDDEN_IN_PURE {
                if code.contains(token) {
                    bad.push((rel.clone(), format!("{why} 里出现了 {token}")));
                }
            }
        }
    }
    bad
}

fn check_web_independence(root: &Path) -> Vec<Violation> {
    let mut bad: Vec<Violation> = Vec::new();
    let web_src = root.join("crates/web/src");
    if !web_src.is_dir() {
        return vec![(
            "crates/web/src".to_string(),
            "前端目录不在了：目录结构可能变了".to_string(),
        )];
    }
    for path in crate::strip::rs_files(&web_src) {
        let Ok(code) = read_code(&path) else { continue };
        let rel = crate::strip::rel_to(&path, root);
        for token in ["assay_core", "assay-core"] {
            if code.contains(token) {
                bad.push((
                    rel.clone(),
                    format!(
                        "引用了 {token}：前端刻意不依赖 core（core 带 ureq / std::thread，\
                         编不到 wasm）。判定与阈值请从 assay-judge 取——ALLOWED_EDGES 只放行那一条边。"
                    ),
                ));
            }
        }
    }
    bad
}

/// 规则 5：前端与 CI 都不直连上游平台。
///
/// 注释只剥一半，是刻意的：`.rs` 走 [`strip_line_comments`]（Rust 字符串是双引号，
/// `https://` 里的 `//` 落在字符串内，不会被当成注释起点），所以文档里正当提到域名不算
/// 越界；其余后缀**扫原文**——`strip_line_comments` 认不出 JS 的单引号字符串，
/// `'https://data.zjzwfw.gov.cn'` 里的 `//` 会被当成注释起点、域名被整段吃掉，
/// 那是「该红的没红」。代价是 yml / js 的注释里提到域名会红，那种情况本来就值得看一眼。
fn check_no_upstream(root: &Path) -> Vec<Violation> {
    let mut bad: Vec<Violation> = Vec::new();
    for dir in NO_UPSTREAM_DIRS {
        let base = root.join(dir);
        if !base.is_dir() {
            bad.push((
                (*dir).to_string(),
                "目录不在了：这条规则会跟着消失，先确认是不是有意删的".to_string(),
            ));
            continue;
        }
        for path in crate::strip::walk_sorted(&base) {
            if !path.is_file() {
                continue;
            }
            let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
                continue;
            };
            if !UPSTREAM_SCAN_EXTS.contains(&ext) {
                continue;
            }
            let rel = crate::strip::rel_to(&path, root);
            // 排除表按目录段判（`dist` 同时覆盖 crates/web/dist），与规则 4 同一份口径。
            if is_excluded_rs(&rel) {
                continue;
            }
            let Ok(src) = read(&path) else { continue };
            let code = if ext == "rs" {
                strip_line_comments(&src)
            } else {
                src
            };
            for host in UPSTREAM_HOSTS {
                if code.contains(host) {
                    bad.push((
                        rel.clone(),
                        format!(
                            "出现了上游平台域名 {host}：这里只许读同源静态产物，实时取数走 \
                             proxy/ 代理（路径与请求体由 check-proxy-parity 对账）。前端直连会让 \
                             浏览器算的哈希不是代理转过来的那串字节；CI 直连则让门禁结果取决于 \
                             对方服务当天好不好。"
                        ),
                    ));
                }
            }
        }
    }
    bad
}

/// 全仓 `.rs` 文件，按 python `sorted(root.rglob("*.rs"))` 的同一顺序。
fn all_rs_files(root: &Path) -> Vec<PathBuf> {
    crate::strip::rs_files(root)
}

fn check_facts_construction(root: &Path) -> Vec<Violation> {
    let mut bad: Vec<Violation> = Vec::new();
    for path in all_rs_files(root) {
        let rel = crate::strip::rel_to(&path, root);
        if is_excluded_rs(&rel) || rel == FACTS_HOME {
            continue;
        }
        // 集成测试整文件都是测试代码，构造事实是它的本分。
        if rel.starts_with("tests/") || rel.contains("/tests/") {
            continue;
        }
        let Ok(src) = read(&path) else { continue };
        let code = sanitize_rust(&src);
        let code_chars: Vec<char> = code.chars().collect();
        let mask = test_line_mask(&code_chars);
        let allowed: &[&str] = FACTS_REGISTERED_CALLS
            .iter()
            .find(|(file, _)| *file == rel)
            .map(|(_, lines)| *lines)
            .unwrap_or(&[]);
        for (idx, code_line) in code.split('\n').enumerate() {
            let lineno = idx + 1;
            if lineno < mask.len() && mask[lineno] {
                continue;
            }
            let hits = facts_hits(code_line);
            if hits.is_empty() {
                continue;
            }
            let original = src.split('\n').nth(idx).unwrap_or("").trim().to_string();
            if allowed.contains(&original.as_str()) {
                continue;
            }
            for why in hits {
                bad.push((
                    format!("{rel}:{lineno}"),
                    format!(
                        "{why}——`Facts` 的构造只允许在 {FACTS_HOME}，否则判定就不再由数据决定，\
                         而是由这段手拼代码决定"
                    ),
                ));
            }
        }
    }
    bad
}

pub fn run(root: &Path) -> Result<Vec<Violation>, String> {
    let mut violations: Vec<Violation> = Vec::new();
    violations.extend(check_layering(root)?);
    violations.extend(check_pure_modules(root));
    violations.extend(check_web_independence(root));
    violations.extend(check_facts_construction(root));
    violations.extend(check_no_upstream(root));
    Ok(violations)
}

pub fn cli(argv: &[String]) -> u8 {
    let parsed = match crate::parse(argv, &["root"], &["selftest", "facts"]) {
        Ok(p) => p,
        Err(err) => {
            eprintln!("  {err}\n  assay-gates check-architecture [--root <仓库根>] [--selftest] [--facts]");
            return 2;
        }
    };
    if parsed.has("selftest") {
        return selftest();
    }
    let root = crate::flag_path(&parsed, "root")
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    if parsed.has("facts") {
        return match facts(&root) {
            Ok(()) => 0,
            Err(err) => {
                eprintln!("跑不动：{err}");
                2
            }
        };
    }
    match run(&root) {
        Ok(violations) => report(&violations),
        Err(err) => {
            // 迁移前是 python 抛异常退 1（连带一段栈）。这里退 2 并说清原因：
            // 「清单格式变了 / 读不到文件」是环境问题，不是边界被破坏，
            // 照着「有越界」去改代码只会改错地方。这条差异记在 D131。
            eprintln!("跑不动：{err}");
            2
        }
    }
}

fn report(violations: &[Violation]) -> u8 {
    if violations.is_empty() {
        println!(
            "架构边界成立：{} 个 crate 的依赖方向、{} 个纯判定模块、前端独立性、Facts 构造入口、\
             前端与 CI 不直连上游。",
            ALLOWED_EDGES.len(),
            PURE_MODULES.len(),
        );
        return 0;
    }
    let err = std::io::stderr();
    let mut err = err.lock();
    let _ = writeln!(err, "架构边界被破坏（{} 处）：", violations.len());
    for (where_, why) in violations {
        let _ = writeln!(err, "  {where_}\n    {why}");
    }
    let _ = writeln!(
        err,
        "\n边界写在 AGENTS.md「分层边界」。如果这次是有意放开，先改 \
         crates/gates/src/arch.rs 的规则表并在 PR 里写清为什么——\
         不要为了让红灯变绿而删掉规则。"
    );
    1
}

/// 迁移期的核对表：逐条落「依赖边集合 + 每份源码的剥离哈希 + 每条规则的观测量」。
///
/// 为什么一定要有它：这道门禁在真实仓库上也是零命中，「两边都退 0」对两个都写错的
/// 实现同样成立。这张表把真实文件吃进比较面——尤其 `sanitize_rust` 是否逐字符等价，
/// 只有哈希能看出来，退出码看不出来（`docs/PYTHON_PORT_PLAN_ZH.md` 第 3 步）。
fn facts(root: &Path) -> Result<(), String> {
    for (name, path) in workspace_dep_paths(root)? {
        println!("WSPATH\t{name}\t{path}");
    }
    for (crate_dir, declared) in declared_edges(root)? {
        println!(
            "EDGE\t{crate_dir}\t{}",
            if declared.is_empty() {
                "-".to_string()
            } else {
                declared.join(",")
            }
        );
    }
    for (module, _why) in PURE_MODULES {
        let found: Vec<PathBuf> = PURE_MODULE_DIRS
            .iter()
            .map(|dir| root.join(dir).join(format!("{module}.rs")))
            .filter(|p| p.is_file())
            .collect();
        if found.is_empty() {
            println!("PURE\t{module}\t-\t-\t-");
            continue;
        }
        for src in found {
            let code = strip_line_comments(&read(&src)?);
            let rel = src
                .strip_prefix(root)
                .unwrap_or(&src)
                .to_string_lossy()
                .replace('\\', "/");
            let hits: Vec<&str> = FORBIDDEN_IN_PURE
                .iter()
                .copied()
                .filter(|t| code.contains(t))
                .collect();
            println!(
                "PURE\t{module}\t{rel}\t{}\t{}",
                crate::strip::sha16(&code),
                if hits.is_empty() {
                    "-".to_string()
                } else {
                    hits.join(",")
                }
            );
        }
    }
    let web_src = root.join("crates/web/src");
    if web_src.is_dir() {
        for path in crate::strip::rs_files(&web_src) {
            let code = strip_line_comments(&read(&path)?);
            let rel = crate::strip::rel_to(&path, root);
            let hits: Vec<&str> = ["assay_core", "assay-core"]
                .into_iter()
                .filter(|t| code.contains(t))
                .collect();
            println!(
                "WEB\t{rel}\t{}\t{}",
                crate::strip::sha16(&code),
                if hits.is_empty() {
                    "-".to_string()
                } else {
                    hits.join(",")
                }
            );
        }
    }
    for path in all_rs_files(root) {
        let rel = crate::strip::rel_to(&path, root);
        // 与 check_facts_construction 同一套跳过条件，好让「被跳过」这件事本身可比较。
        let scanned = !is_excluded_rs(&rel)
            && rel != FACTS_HOME
            && !rel.starts_with("tests/")
            && !rel.contains("/tests/");
        if !scanned {
            println!("RS\tN\t{rel}\t-\t-\t-");
            continue;
        }
        let src = read(&path)?;
        let code = sanitize_rust(&src);
        let chars: Vec<char> = code.chars().collect();
        let mask = test_line_mask(&chars);
        let exempt = mask.iter().filter(|m| **m).count();
        let allowed: &[&str] = FACTS_REGISTERED_CALLS
            .iter()
            .find(|(file, _)| *file == rel)
            .map(|(_, lines)| *lines)
            .unwrap_or(&[]);
        let original: Vec<&str> = src.split('\n').map(str::trim).collect();
        let mut hits: Vec<String> = Vec::new();
        for (idx, line) in code.split('\n').enumerate() {
            let lineno = idx + 1;
            if lineno < mask.len() && mask[lineno] {
                continue;
            }
            let fired = facts_hits(line).len();
            if fired == 0 || allowed.contains(&original.get(idx).copied().unwrap_or("")) {
                continue;
            }
            // 两条模式同行都命中时记两次，行号重复出现——让表里的项数 = 违规条数。
            hits.extend(std::iter::repeat_n(lineno.to_string(), fired));
        }
        println!(
            "RS\tY\t{rel}\t{}\t{exempt}\t{}",
            crate::strip::sha16(&code),
            if hits.is_empty() {
                "-".to_string()
            } else {
                hits.join(",")
            }
        );
    }
    Ok(())
}

/// fixture 的一份文件：`(相对路径, 内容)`。
/// 名字不叫 `Write`：它和 `std::io::Write` 撞名，而 selftest 要往标准输出与标准错误写。
type Seed = (&'static str, &'static str);

/// 一个边界成立的迷你仓库——与迁移前 python 的 `_fixture` 逐字同。
///
/// 为什么照抄而不是「用真实仓库跑自测」：真实仓库今天干净，用它当样本就只能证明
/// 「没坏的时候不报错」，证明不了「坏的时候会展红」。
fn fixture() -> Vec<Seed> {
    let mut files: Vec<Seed> = PURE_MODULES
        .iter()
        .map(|(module, _why)| {
            let path: &'static str =
                Box::leak(format!("crates/judge/src/{module}.rs").into_boxed_str());
            (path, "pub fn f() -> u8 { 1 }\n")
        })
        .collect();
    files.extend([
        (
            "Cargo.toml",
            "[workspace]\nmembers = [\"crates/judge\", \"crates/core\", \"crates/web\"]\n",
        ),
        (
            "crates/judge/Cargo.toml",
            "[package]\nname = \"assay-judge\"\nversion = \"0.0.0\"\n",
        ),
        (
            "crates/core/Cargo.toml",
            "[package]\nname = \"assay-core\"\nversion = \"0.0.0\"\n\
             [dependencies]\nassay-judge = { path = \"../judge\" }\n",
        ),
        (
            "crates/cli/Cargo.toml",
            "[package]\nname = \"assay\"\nversion = \"0.0.0\"\n\
             [dependencies]\nassay-core = { path = \"../core\" }\n",
        ),
        (
            "crates/web/Cargo.toml",
            "[package]\nname = \"assay-web\"\nversion = \"0.0.0\"\n",
        ),
        (
            "crates/api/Cargo.toml",
            "[package]\nname = \"assay-api\"\nversion = \"0.0.0\"\n\
             [dependencies]\nassay-core = { path = \"../core\" }\n",
        ),
        (
            // 纯判定模块住在 judge；core 只 re-export（真实仓库里 core/src/util.rs 还留
            // 了两个上不了 wasm 的函数，所以两个目录都摆一份，验证两处都被扫到）。
            "crates/core/src/util.rs",
            "pub fn f() -> u8 { 1 }\n",
        ),
        (
            // 注释里提到 ureq 是正当的：核心 crate 确实带网络依赖，文档要解释这件事。
            "crates/judge/src/checks.rs",
            "//! core 带 ureq 等网络依赖，前端因此不共享本 crate。\npub fn f() -> u8 { 1 }\n",
        ),
        (
            // 字符串字面量里的 `//` 不能被当成注释截断。
            "crates/judge/src/scoring.rs",
            "pub fn f() -> &'static str { \"https://example.com/x\" }\n",
        ),
        ("crates/web/src/app.rs", "pub fn view() -> u8 { 0 }\n"),
        (
            // 规则 5 要求 `.github/workflows` 必须在：目录不在也判红，所以骨架里得有一份。
            ".github/workflows/ci.yml",
            "name: ci\non: [push]\njobs:\n  test:\n    runs-on: ubuntu-latest\n",
        ),
    ]);
    files
}

/// 越界场景：`(名字, 在骨架之上多写的文件, 是否应当报, 期望出现在报错里的子串)`。
type Scenario = (&'static str, Vec<Seed>, bool, &'static str);

fn scenarios() -> Vec<Scenario> {
    vec![
        ("边界成立", vec![], false, ""),
        (
            "core 反向依赖 cli",
            vec![(
                "crates/core/Cargo.toml",
                "[package]\nname = \"assay-core\"\nversion = \"0.0.0\"\n\
                 [dependencies]\nassay = { path = \"../cli\" }\n",
            )],
            true,
            "依赖了 crates/cli",
        ),
        (
            "前端依赖 core",
            vec![(
                "crates/web/Cargo.toml",
                "[package]\nname = \"assay-web\"\nversion = \"0.0.0\"\n\
                 [dependencies]\nassay-core = { path = \"../core\" }\n",
            )],
            true,
            "依赖了 crates/core",
        ),
        (
            // `{ workspace = true }` 得顺着根清单还原成路径，否则方向检查能被这一层绕过。
            "通过 workspace 依赖绕过方向检查",
            vec![
                (
                    "Cargo.toml",
                    "[workspace]\nmembers = [\"crates/core\", \"crates/web\"]\n\
                     [workspace.dependencies]\nassay-core = { path = \"crates/core\" }\n",
                ),
                (
                    "crates/web/Cargo.toml",
                    "[package]\nname = \"assay-web\"\nversion = \"0.0.0\"\n\
                     [dependencies]\nassay-core = { workspace = true }\n",
                ),
            ],
            true,
            "依赖了 crates/core",
        ),
        (
            "judge 反向依赖 core",
            vec![(
                "crates/judge/Cargo.toml",
                "[package]\nname = \"assay-judge\"\nversion = \"0.0.0\"\n\
                 [dependencies]\nassay-core = { path = \"../core\" }\n",
            )],
            true,
            "依赖了 crates/core",
        ),
        (
            "纯函数模块读文件",
            vec![(
                "crates/judge/src/scoring.rs",
                "pub fn f() -> String { std::fs::read_to_string(\"x\").unwrap() }\n",
            )],
            true,
            "std::fs",
        ),
        (
            "纯函数模块起子进程",
            vec![(
                "crates/judge/src/guard.rs",
                "pub fn f() { std::process::Command::new(\"lean\"); }\n",
            )],
            true,
            "std::process",
        ),
        (
            "core 里留下的纯模块尾巴读文件",
            vec![(
                "crates/core/src/util.rs",
                "pub fn f() -> String { std::fs::read_to_string(\"x\").unwrap() }\n",
            )],
            true,
            "std::fs",
        ),
        (
            "前端直接引用 core 符号",
            vec![(
                "crates/web/src/app.rs",
                "pub fn view() -> u8 { assay_core::scoring::score(&Default::default()) as u8 }\n",
            )],
            true,
            "assay_core",
        ),
        (
            "新增 crate 没登记层规则",
            vec![(
                "crates/extra/Cargo.toml",
                "[package]\nname = \"assay-extra\"\nversion = \"0.0.0\"\n\
                 [dependencies]\nassay-core = { path = \"../core\" }\n",
            )],
            true,
            "不在层规则表里",
        ),
        (
            "非 checks.rs 手拼 Facts 字面量",
            vec![(
                "crates/judge/src/scoring.rs",
                "pub fn f(d: &D) -> F { Facts { d, update_time: None } }\n",
            )],
            true,
            "Facts",
        ),
        (
            "非 checks.rs 调用 Facts::of",
            vec![(
                "crates/judge/src/guard.rs",
                "pub fn f(d: &D) { let _ = crate::checks::Facts::of(d); }\n",
            )],
            true,
            "Facts::of",
        ),
        (
            // 测试里造 Facts 是正当的（要喂边界用例），门禁只管生产路径。
            "测试块里造 Facts 合法",
            vec![(
                "crates/core/src/aggregate.rs",
                "#[cfg(test)]\nmod tests {\n    fn t(d: &D) { let _ = crate::checks::Facts::of(d); }\n}\n",
            )],
            false,
            "",
        ),
        (
            "嵌套 worktree 里的越界代码不算边界破坏",
            vec![(
                ".worktrees/w085/crates/core/src/aggregate.rs",
                "pub fn f(d: &D) { let _ = crate::checks::Facts::of(d); }\n",
            )],
            false,
            "",
        ),
        (
            "前端直连上游平台",
            vec![(
                "crates/web/src/live.rs",
                "pub const URL: &str = \"https://data.zjzwfw.gov.cn/dopServer/x\";\n",
            )],
            true,
            "data.zjzwfw.gov.cn",
        ),
        (
            "CI 直连上游平台",
            vec![(
                ".github/workflows/ci.yml",
                "name: ci\njobs:\n  smoke:\n    steps:\n      - run: curl https://hzdata.coze.site/api/tables\n",
            )],
            true,
            "hzdata.coze.site",
        ),
        (
            // 文档里正当提到域名不是越界：Rust 侧剥掉行注释，字符串照样扫得到。
            "Rust 注释里提到上游域名不算越界",
            vec![(
                "crates/web/src/live.rs",
                "//! 实时取数不直连 data.zjzwfw.gov.cn，只走代理。\npub fn f() -> u8 { 0 }\n",
            )],
            false,
            "",
        ),
    ]
}

/// 负向自测：十七组场景逐个证明「该红的会红、该放过的会放过」。
///
/// 输出格式与迁移前 python 逐字同（含前两格缩进与「OK」后那两格空格）：对账比的是
/// 两份 stdout 的字节，格式改了就成了假差异。
fn selftest() -> u8 {
    let base = fixture();
    let cases = scenarios();
    let mut failures = 0usize;
    let mut lines: Vec<String> = Vec::new();
    for (idx, (name, writes, should_report, expect)) in cases.iter().enumerate() {
        let tmp = crate::TempDir::new(&format!("arch-{idx}"));
        for (rel, text) in base.iter().chain(writes.iter()) {
            tmp.write(rel, text);
        }
        let violations = run(&tmp.path).unwrap_or_else(|err| vec![("（跑不动）".to_string(), err)]);
        let text: String = violations
            .iter()
            .map(|(where_, why)| format!("{where_}: {why}"))
            .collect::<Vec<_>>()
            .join("\n");
        let red = !violations.is_empty();
        let ok = red == *should_report && (!*should_report || text.contains(expect));
        lines.push(format!("  {} {name}", if ok { "OK  " } else { "FAIL" }));
        if !ok {
            failures += 1;
            lines.push(format!(
                "       期望{}，实际：",
                if *should_report { "报错" } else { "通过" }
            ));
            let body: Vec<&str> = if text.is_empty() {
                vec!["（无违规）"]
            } else {
                text.split('\n').collect()
            };
            for line in body {
                lines.push(format!("       {line}"));
            }
        }
    }
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    for line in lines {
        let _ = writeln!(out, "{line}");
    }
    if failures > 0 {
        let err = std::io::stderr();
        let mut err = err.lock();
        let _ = writeln!(err, "\n自测失败：{failures} 个场景没有按预期反应");
        return 1;
    }
    println!(
        "自测通过：{} 个场景（含 {} 种越界）都按预期反应",
        cases.len(),
        cases.len() - 1
    );
    0
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    #[test]
    fn every_scenario_behaves_as_declared() {
        assert_eq!(
            super::selftest(),
            0,
            "check-architecture 的负向自测必须全过：有一组场景不按预期红/绿，\
             说明边界只是看起来在守"
        );
    }

    /// `sanitize_rust` 的三条硬性质：等长、换行位置不动、字面量与注释内容变空格。
    /// 行号对齐全靠等长——长度一变，测试块的豁免就会盖到生产代码上。
    #[test]
    fn sanitizer_keeps_length_and_newlines() {
        let src = "// Facts::of 在注释里\nlet a = \"里有 { 括号\";\nlet b = 'x';\n";
        let out = super::sanitize_rust(src);
        assert_eq!(out.chars().count(), src.chars().count());
        assert_eq!(
            out.chars().filter(|c| *c == '\n').count(),
            src.chars().filter(|c| *c == '\n').count()
        );
        assert!(!out.contains("Facts::of"));
        assert!(!out.contains("里有"));
        // `'x'` 三个字符一起抹（含收尾引号）——迁移前就是这样，改成留一个孤立引号会换豁免范围。
        assert_eq!(out.lines().nth(2), Some("let b =    ;"));
    }

    /// 原始字符串与嵌套块注释都得整段抹掉，否则 `r#"Facts {"#` 会被当证据。
    #[test]
    fn sanitizer_eats_raw_strings_and_nested_blocks() {
        let src = "let s = r#\"Facts { a\"#;\n/* 外层 /* 内层 Facts::of */ 回到外层 */\n";
        let out = super::sanitize_rust(src);
        assert_eq!(out.chars().count(), src.chars().count());
        assert!(!out.contains("Facts"));
    }

    /// 词边界：`PureFacts {` 与 `Facts::offset` 都不算命中。
    #[test]
    fn facts_patterns_respect_word_boundaries() {
        assert!(super::facts_hits("let x = PureFacts { a: 1 };").is_empty());
        assert!(super::facts_hits("Facts::offset(1);").is_empty());
        assert_eq!(
            super::facts_hits("let _ = crate::checks::Facts::of(d);").as_slice(),
            ["调用了 `Facts::of`"]
        );
        assert_eq!(
            super::facts_hits("Facts { d, update_time: None }").as_slice(),
            ["写了 `Facts { ... }` 字面量"]
        );
        // 两个 pattern 各扫一遍：同一行两种写法都有，就报两条。
        assert_eq!(super::facts_hits("Facts::of(&Facts { a: 1 });").len(), 2);
        // 中间有空白也算（`\s*`）。
        assert_eq!(super::facts_hits("Facts  ::  of(d)").len(), 1);
        assert!(super::facts_hits("HardFacts{").is_empty());
    }

    /// `#[cfg(test)]` 覆盖到分号（`use` 那一类），`mod tests` 覆盖到配对的 `}`。
    #[test]
    fn test_mask_covers_attributed_item_and_module_block() {
        let code = "#[cfg(test)]\nuse assay_core::Facts::of;\n\nmod tests {\n    fn t() { Facts::of(d); }\n}\npub fn live() { Facts::of(d); }\n";
        let chars: Vec<char> = code.chars().collect();
        let mask = super::test_line_mask(&chars);
        assert!(mask[2], "被 cfg(test) 标注的那一行要豁免");
        assert!(mask[4] && mask[5] && mask[6], "mod tests 整块要豁免");
        assert!(!mask[7], "生产路径不豁免");
    }

    /// `normalize` 要吃掉 `..`，否则 `path = \"../core\"` 拼出的假路径会绕过方向检查。
    #[test]
    fn normalize_resolves_dotdot() {
        assert_eq!(super::normalize("crates/cli/../core"), "crates/core");
        assert_eq!(super::normalize("crates/./web"), "crates/web");
        assert_eq!(super::normalize("crates/a/../../b"), "b");
    }

    /// 排除表只看目录段，不看文件名；`out-` 前缀是产物目录的形状。
    #[test]
    fn exclusion_checks_directory_parts_only() {
        assert!(super::is_excluded_rs(".worktrees/w1/crates/core/src/a.rs"));
        assert!(super::is_excluded_rs("out-full/crates/a.rs"));
        assert!(!super::is_excluded_rs("crates/core/src/target.rs"));
        assert!(!super::is_excluded_rs("crates/core/src/a.rs"));
    }

    /// 真实仓库的 Cargo.toml 必须解析得动——解析器漏写法时，这一条会比「零违规」先红。
    #[test]
    fn parses_the_repo_manifests() {
        let root = repo_root();
        let edges = super::declared_edges(&root).expect("真实仓库的清单要能解析");
        let got: Vec<(&str, &str)> = edges
            .iter()
            .flat_map(|(k, v)| v.iter().map(move |d| (k.as_str(), d.as_str())))
            .collect();
        // 口径与 AGENTS.md 的分层边界一致：web/cli/api/core 各有一条向上的边。
        assert_eq!(
            got,
            vec![
                ("crates/api", "crates/core"),
                ("crates/cli", "crates/core"),
                ("crates/core", "crates/judge"),
                ("crates/web", "crates/judge"),
            ],
            "内部依赖边变了， ALLOWED_EDGES 与本测试要一起改"
        );
    }

    fn repo_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .expect("crates/gates 上面就是仓库根")
            .to_path_buf()
    }

    /// 真实仓库今天零命中——但「零命中」得由这条规则自己说出来，不能靠「没报错」。
    #[test]
    fn real_repo_never_reaches_upstream_from_web_or_ci() {
        let bad = super::check_no_upstream(&repo_root());
        assert!(bad.is_empty(), "前端与 CI 不得出现上游平台域名：{bad:?}");
    }
}
