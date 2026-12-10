//! `docs/ARCHITECTURE.md` 第 5a 节的「门禁全表」必须与 Justfile 的 `gates` 逐名一致。
//!
//! 迁自 `scripts/check-gate-doc.py`（186 行）。为什么需要它：那张表是读者了解「提交前要过哪些
//! 闸门」的唯一入口，而它已经**手写漂移了两轮**——`check-policy` 与 `check-main-selftest` 早就
//! 进了 `gates`，表里却一直没有；标题里的项数停在 54，实际是 57。漂移不会让任何门禁红：门禁照
//! 跑、`just check` 照绿，只有读者按表去找一道不存在的门（或以为某道门没人跑）时才暴露。同一类
//! 坑项目里已修过三次（D30 阈值两处实现、D58 `safe_id` 两份、D60 日期算法两份），外加 010 号
//! 事故（第一页手写「100 / 100」而生成块没人核）。见 D133。
//!
//! 核三件事，一条没减：标题项数 == `len(gates)`；正文「N 项逐项计时」的 N 也 == `len(gates)`
//! （同一个数写两处，改一处就红）；表格第二列反引号里的名字集合与 `gates` **双向**相等。
//! 只认表格第二列——「守什么」列与节内散文里也有反引号（`crates/web/dist`、
//! `scripts/gate-negative.sh`），它们不是门禁名，扫进来只会逼人写豁免。
//!
//! 退出码：0 一致 / 1 不一致 / 2 跑不动（两份文件任一份读不到）。python 在「读不到」时退 2，
//! 这一档本来就对得上；唯一的差别是它读非 UTF-8 会抛异常退 1，这里同样归到 2（沿 D130–D132）。
//!
//! ## 五条正则全部手写扫描，没引 `regex`
//!
//! 沿 D129 / D131 / D132 的依赖立场。这五条的共同形状是「字面前缀 + 一个数字捕获 + 可选后缀」，
//! 需要的不是正则引擎而是三个最小件：行首锚点（`re.M` 的 `^` 只认 `\n`，见 [`crate::pyscan`]）、
//! 贪婪数字 run、以及「`[^"]+` 不能跨引号」。真正容易写错的是 [`section_of`]：`.*?$` 开了
//! `re.S` 后可以跨行，但 `$` 在 MULTILINE 下只在行尾成立，所以它吃的是**本行剩余**；捕获组随后
//! 从那个换行符开始（所以返回串以 `\n` 开头），一直找到下一个以 `## ` 开头的行首。少算这一格，
//! 表格第一行就会变成 `n| 段 | 门禁 |`，第二列错位，全部名字都读不出来。

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::pyscan::{
    is_line_end, is_line_start, is_py_digit, py_read_text, py_split, py_splitlines,
};
use crate::strip::match_token;

const JUSTFILE_REL: &str = "Justfile";
const ARCH_REL: &str = "docs/ARCHITECTURE.md";

const GATES_MARK: &str = "gates";
const SECTION_MARK: &str = "## 5a.";
const TITLE_MARK: &str = "## 5a. 门禁全表（`just check` ";
const TITLE_TAIL: &str = " 项）";
const COUNT_MARK: &str = "`just check` 是提交前唯一一条闸门，";
const COUNT_TAIL: &str = " 项逐项计时";

/// Python `repr(str)` 的一小截：单引号、只反斜杠和引号要转义、非 ASCII 原样输出。
///
/// 自测的失败文案里要打印「实际抓到了什么」，python 打的是列表 repr。看着像排版细节，但它是
/// 「门禁判错时会说什么」的一部分——复刻它，是为了让 `--selftest` 在两侧**坏的时候也说一样的话**。
fn py_repr(s: &str) -> String {
    let mut out = String::from("'");
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            _ => out.push(c),
        }
    }
    out.push('\'');
    out
}

fn py_list_repr(items: &[String]) -> String {
    let inner: Vec<String> = items.iter().map(|s| py_repr(s)).collect();
    format!("[{}]", inner.join(", "))
}

/// `[ \t]`——注意不是 `\s`：Justfile 里那行不会以换行续，制表符以外的空白不算。
fn is_gate_space(c: char) -> bool {
    c == ' ' || c == '\t'
}

/// `^gates[ \t]*:=[ \t]*"([^"]+)"`（MULTILINE）：`gates` 清单的唯一读法。
fn gates_from(justfile: &str) -> Option<Vec<String>> {
    let chs: Vec<char> = justfile.chars().collect();
    let mut i = 0usize;
    while i < chs.len() {
        if !is_line_start(&chs, i) {
            i += 1;
            continue;
        }
        let Some(mut k) = match_token(&chs, i, GATES_MARK) else {
            i += 1;
            continue;
        };
        k = skip_run(&chs, k, is_gate_space);
        if chs.get(k).copied() != Some(':') {
            i += 1;
            continue;
        }
        k += 1;
        k = skip_run(&chs, k, is_gate_space);
        if chs.get(k).copied() != Some('=') {
            i += 1;
            continue;
        }
        k += 1;
        k = skip_run(&chs, k, is_gate_space);
        if chs.get(k).copied() != Some('"') {
            i += 1;
            continue;
        }
        k += 1;
        let val_start = k;
        while chs.get(k).is_some_and(|c| *c != '"') {
            k += 1;
        }
        // `[^"]+`：至少一个字符，且收口的那个引号必须在同一行内（换行也不是引号，所以 python
        // 这里同样能跨行吃——保持一致，不做额外限制）。
        if k == val_start || chs.get(k).copied() != Some('"') {
            i += 1;
            continue;
        }
        let val: String = chs[val_start..k].iter().collect();
        return Some(py_split(&val).into_iter().map(str::to_string).collect());
    }
    None
}

/// `^## 5a\..*?$(.*?)^## `（MULTILINE | DOTALL）：5a 节正文，含标题行末尾的那个换行。
fn section_of(doc: &str) -> Option<String> {
    let chs: Vec<char> = doc.chars().collect();
    let mut i = 0usize;
    while i < chs.len() {
        if !is_line_start(&chs, i) || match_token(&chs, i, SECTION_MARK).is_none() {
            i += 1;
            continue;
        }
        // `.*?$` 吃掉了本行剩下的部分，位置落到行尾的换行符上（或整个串的末尾）。
        let mut j = i;
        while !is_line_end(&chs, j) {
            j += 1;
        }
        // `(.*?)^## `：从 j 起找下一个「行首且以 ## 开头」的位置。j 自己那格是换行符，
        // `^` 在它后面才成立，所以循环从 j 开始也自然跳过它。
        let mut k = j;
        while k <= chs.len() {
            if is_line_start(&chs, k) && match_token(&chs, k, "## ").is_some() {
                return Some(chs[j..k].iter().collect());
            }
            k += 1;
        }
        // 这一处 5a 后面没有别的 `## ` 节：整条 pattern 失配，继续试后面的候选起点。
        i += 1;
    }
    None
}

/// `^## 5a\. 门禁全表（\`just check\` (\d+) 项）`（MULTILINE）：标题里的项数。
fn title_count(doc: &str) -> Option<Option<String>> {
    // 两层 Option：外层「这个锚点还在不在」，内层「锚点在但数字读不出」。锚点在 python 的
    // 正则里是 `(\d+)` 的一部分，读不出数字就等于整条不命中，所以这里合成一个 Result 语义：
    // None = 找不到标题，Some(Some(n)) = 找到且拿到 n。Some(None) 不出现。
    let chs: Vec<char> = doc.chars().collect();
    let mut i = 0usize;
    while i < chs.len() {
        if !is_line_start(&chs, i) {
            i += 1;
            continue;
        }
        let Some(mut k) = match_token(&chs, i, TITLE_MARK) else {
            i += 1;
            continue;
        };
        let num_start = k;
        k = skip_run(&chs, k, is_py_digit);
        if k > num_start && match_token(&chs, k, TITLE_TAIL).is_some() {
            return Some(Some(chs[num_start..k].iter().collect()));
        }
        i += 1;
    }
    Some(None)
}

/// `` `just check` 是提交前唯一一条闸门，(\d+) 项逐项计时 ``：正文里的项数（不限行首）。
fn body_count(doc: &str) -> Option<String> {
    let chs: Vec<char> = doc.chars().collect();
    let mut from = 0usize;
    while let Some(off) = find_from(&chs, from, COUNT_MARK) {
        let mut k = off + COUNT_MARK.chars().count();
        let num_start = k;
        k = skip_run(&chs, k, is_py_digit);
        if k > num_start && match_token(&chs, k, COUNT_TAIL).is_some() {
            return Some(chs[num_start..k].iter().collect());
        }
        from = off + 1;
    }
    None
}

/// `` `([^`]+)` `` 的全部命中：反引号里至少一个字符。
fn backtick_names(text: &str) -> Vec<String> {
    let chs: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < chs.len() {
        if chs[i] != '`' {
            i += 1;
            continue;
        }
        let start = i + 1;
        let mut j = start;
        while j < chs.len() && chs[j] != '`' {
            j += 1;
        }
        // 找不到闭合反引号：再往后的位置同样找不到，整段收工（python 的 findall 也是这个行为）。
        if j == chs.len() {
            break;
        }
        if j > start {
            out.push(chs[start..j].iter().collect());
            i = j + 1;
        } else {
            // 空反引号 `` 不产生命中。而紧跟其后的那一对会被当成「开引号」，于是
            // " `a` `` `b` " 在 python 里抽到的是 ['a', ' ']——那个带空串的名字不是门禁名，
            // 会变成一条幽灵告警。这是原实现的行为，不是 bug 修复的对象（改它就换了判据）。
            i += 1;
        }
    }
    out
}

/// `table_names(section)`：只取表格第二列反引号里的名字（集合 → 排序，输出与 python 的 set 无关）。
fn table_names(section: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for line in py_splitlines(section) {
        if !line.starts_with('|') {
            continue;
        }
        let cells: Vec<&str> = line.split('|').collect();
        if cells.len() < 4 {
            continue;
        }
        // cells[0] 是行首竖线左边的空串，cells[2] 是第二列。
        for n in backtick_names(cells[2]) {
            names.insert(n);
        }
    }
    names
}

// `match_token` 不重写：它定的是「从某处起能不能吃下一个字面 token」，整个 crate 只有
// `strip.rs` 那一份（不变量 17 的 `unique`）。写完本模块时我在本地复刻了一份逐字相同的，
// `just check-invariants` 当场拦下——这正是 D132 收拢三个最小件要防的事。
fn skip_run(chs: &[char], mut i: usize, pred: fn(char) -> bool) -> usize {
    while chs.get(i).is_some_and(|c| pred(*c)) {
        i += 1;
    }
    i
}

fn find_from(hay: &[char], from: usize, needle: &str) -> Option<usize> {
    let want: Vec<char> = needle.chars().collect();
    if want.is_empty() {
        return Some(from.min(hay.len()));
    }
    (from..=hay.len().saturating_sub(want.len())).find(|&i| match_token(hay, i, needle).is_some())
}

/// 判定清单：每条是一行报错原文，空表表示对账成立。顺序与 python 一致。
pub fn check(gates: &[String], doc: &str) -> Vec<String> {
    let mut errs: Vec<String> = Vec::new();
    if gates.is_empty() {
        errs.push("Justfile 里读不到 `gates := \"...\"`（或清单为空）".to_string());
        return errs;
    }
    let tm = match title_count(doc) {
        Some(Some(n)) => Some(n),
        _ => None,
    };
    let tm = match tm {
        None => {
            errs.push(
                "ARCHITECTURE.md 里找不到「## 5a. 门禁全表（`just check` N 项）」这个标题"
                    .to_string(),
            );
            return errs;
        }
        Some(n) => n,
    };

    let want = gates.len();
    if tm.parse::<usize>().unwrap_or(usize::MAX) != want {
        errs.push(format!("标题里的项数是 {tm}，实际 gates 有 {want} 项"));
    }

    match body_count(doc) {
        None => errs.push(
            "ARCHITECTURE.md 5a 正文里找不到「`just check` 是提交前唯一一条闸门，N 项逐项计时」"
                .to_string(),
        ),
        Some(n) => {
            if n.parse::<usize>().unwrap_or(usize::MAX) != want {
                errs.push(format!("正文里的项数是 {n}，实际 gates 有 {want} 项"));
            }
        }
    }

    let listed = table_names(&section_of(doc).unwrap_or_default());
    let missing: Vec<&String> = gates
        .iter()
        .filter(|g| !listed.contains(g.as_str()))
        .collect();
    let ghost: Vec<String> = listed
        .iter()
        .filter(|n| !gates.iter().any(|g| g == *n))
        .cloned()
        .collect();
    if !missing.is_empty() {
        let names: Vec<&str> = missing.iter().map(|s| s.as_str()).collect();
        errs.push(format!(
            "表里漏了 {} 道门禁：{}",
            names.len(),
            names.join(" ")
        ));
    }
    if !ghost.is_empty() {
        errs.push(format!(
            "表里有 gates 中不存在的门禁：{}（文档许诺了一道不存在的门）",
            ghost.join(" ")
        ));
    }
    errs
}

fn report(errs: &[String]) -> u8 {
    if errs.is_empty() {
        return 0;
    }
    for e in errs {
        eprintln!("  ✗ {e}");
    }
    1
}

// ── 自测：干净样本放过，五类破坏都要红 ────────────────────────────────────────

fn selftest() -> u8 {
    let gates: Vec<String> = ["fmt-check", "clippy", "test", "task-graph-web"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let good = "## 5a. 门禁全表（`just check` 4 项）\n\n\
                `just check` 是提交前唯一一条闸门，4 项逐项计时，判红只认退出码。\n\n\
                | 段 | 门禁 | 守什么 |\n|---|---|---|\n\
                | 格式与静态 | `fmt-check` `clippy` | 编译期能守的规矩 |\n\
                | 测试与覆盖 | `test` `task-graph-web` | 单元与集成 |\n\n\
                末端读 `crates/web/dist`，见 `scripts/gate-negative.sh`。\n\n\
                ## 6. 构建与部署\n";
    let mut fails: Vec<String> = Vec::new();

    let expect = |doc: String, want: &str, label: &str, fails: &mut Vec<String>| {
        let got = check(&gates, &doc);
        if !got.iter().any(|e| e.contains(want)) {
            let head: Vec<String> = got.iter().take(2).cloned().collect();
            fails.push(format!(
                "{label}：没抓到「{want}」，实际 {}",
                py_list_repr(&head)
            ));
        }
    };

    let clean = check(&gates, good);
    if !clean.is_empty() {
        let head: Vec<String> = clean.iter().take(2).cloned().collect();
        fails.push(format!("干净样本被误判：{}", py_list_repr(&head)));
    }

    expect(
        good.replace("`just check` 4 项", "`just check` 3 项"),
        "标题里的项数",
        "标题数字漂移",
        &mut fails,
    );
    expect(
        good.replace("闸门，4 项逐项计时", "闸门，5 项逐项计时"),
        "正文里的项数",
        "正文数字漂移",
        &mut fails,
    );
    expect(
        good.replace(" `task-graph-web`", ""),
        "表里漏了",
        "漏一道门禁",
        &mut fails,
    );
    expect(
        good.replace("| `test` ", "| `test` `ghost-gate` "),
        "不存在的门禁",
        "幽灵门禁",
        &mut fails,
    );
    expect(
        good.replace("## 5a. 门禁全表（`just check` 4 项）", "## 5a. 门禁全表"),
        "找不到",
        "标题被改坏",
        &mut fails,
    );

    // 散文里的反引号不是门禁名：干净样本里已经有 `crates/web/dist` 与
    // `scripts/gate-negative.sh`，上面没误判就说明第二列之外没被扫进来。
    if !fails.is_empty() {
        for f in &fails {
            eprintln!("  ✗ {f}");
        }
        return 1;
    }
    println!(
        "  ✓ check-gate-doc 自测通过：干净样本放过，标题数字 / 正文数字 / 漏列 / 幽灵名字 / 标题丢失五类破坏全红"
    );
    0
}

/// `--facts`：把五条扫描的**中间量**各自打一行，让对账能看出「结论同为绿但读法不同」。
///
/// python 侧没有这个开关，由 `.workbuddy/doc-baseline.py` 复用原文件的函数打同构的表。
fn facts(root: &Path, justfile: &str, doc: &str) {
    let gates = gates_from(justfile).unwrap_or_default();
    println!("gates\t{}", gates.len());
    for g in &gates {
        println!("gate\t{g}");
    }
    match title_count(doc) {
        Some(Some(n)) => println!("title\tyes\t{n}"),
        _ => println!("title\tno\t-"),
    }
    match body_count(doc) {
        Some(n) => println!("count\tyes\t{n}"),
        None => println!("count\tno\t-"),
    }
    match section_of(doc) {
        Some(s) => println!("section\tyes\t{}", py_splitlines(&s).len()),
        None => println!("section\tno\t0"),
    }
    let listed = table_names(&section_of(doc).unwrap_or_default());
    println!("listed\t{}", listed.len());
    for n in &listed {
        println!("name\t{n}");
    }
    let _ = root;
}

pub fn cli(argv: &[String]) -> u8 {
    let parsed = match crate::parse(argv, &["root"], &["selftest", "facts"]) {
        Ok(p) => p,
        Err(err) => {
            eprintln!(
                "{err}\n  assay-gates check-gate-doc [--root <仓库根>] [--selftest] [--facts]"
            );
            return 2;
        }
    };
    if parsed.has("selftest") {
        return selftest();
    }
    let root = crate::flag_path(&parsed, "root")
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    // python 在解析之前先挡这一条：两份文件缺任何一份都是「跑不动」，不是「文档漂移」。
    for (rel, path) in [
        (JUSTFILE_REL, root.join(JUSTFILE_REL)),
        (ARCH_REL, root.join(ARCH_REL)),
    ] {
        if !path.is_file() {
            eprintln!("  读不了 {rel}");
            return 2;
        }
    }
    // 两份都走 py_read_text：python 的 read_text 做 universal newlines，CRLF 仓库里逐行扫描的
    // 「行尾」在两侧必须是同一个位置（见 pyscan 里的理由）。
    let justfile = match py_read_text(&root.join(JUSTFILE_REL)) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("  读不了 {JUSTFILE_REL}：{e}");
            return 2;
        }
    };
    let doc = match py_read_text(&root.join(ARCH_REL)) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("  读不了 {ARCH_REL}：{e}");
            return 2;
        }
    };
    let gates = gates_from(&justfile).unwrap_or_default();
    if parsed.has("facts") {
        facts(&root, &justfile, &doc);
        return 0;
    }
    let errs = check(&gates, &doc);
    if errs.is_empty() {
        println!(
            "  ✓ 门禁全表与 gates 一致：{} 项，标题与正文的项数都对得上，无漏列、无幽灵名字。",
            gates.len()
        );
        return 0;
    }
    if report(&errs) == 0 {
        return 0;
    }
    eprintln!("  改法：把表与项数改成与 Justfile 的 `gates` 一致（新增门禁五处登记见 5a 末尾）。");
    1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TempDir;

    #[test]
    fn gates_list_needs_the_exact_assign_shape() {
        let ok = "some:\n\tcargo x\ngates := \"a  b\tc\"\nother:\n\tcargo y\n";
        assert_eq!(
            gates_from(ok).unwrap(),
            vec!["a".to_string(), "b".to_string(), "c".to_string()],
            "`split()` 会把连续空白当一个分隔符"
        );
        // 行首锚点：缩进的 gates 不算（re.M 的 ^ 只认行首）。
        assert_eq!(gates_from("  gates := \"a b\"\n"), None);
        // 空清单是「读不到」而不是「读到 0 项」：后面的判定要走缺清单那条文案。
        assert_eq!(gates_from("gates := \"\"\n"), None);
        // 只吃第一个候选：出现两行时以先出现者为准，与 re.search 一致。
        assert_eq!(
            gates_from("gates := \"a\"\ngates := \"b\"\n").unwrap(),
            vec!["a".to_string()]
        );
    }

    #[test]
    fn section_starts_with_the_newline_after_the_title() {
        let doc = "前文\n## 5a. 门禁全表（`just check` 1 项）\n正文\n| a | `x` | c |\n## 6. 下一节\n尾巴\n";
        let sec = section_of(doc).unwrap();
        assert_eq!(
            sec, "\n正文\n| a | `x` | c |\n",
            "捕获从标题行的换行开始，到下一个 ## 之前"
        );
        // 5a 是最后一节、后面没有别的 ## → 整条 pattern 失配。
        assert_eq!(
            section_of("## 5a. 只有它\n正文\n"),
            None,
            "python 的 (.*?)^## 找不到收口，section_of 返回空串"
        );
        // 有多个 5a 行时，第一个能配上后续 ## 的才算——第一个后面没 ## 就继续试。
        let two = "## 5a. 无后续段\nx\n";
        assert_eq!(section_of(two), None);
    }

    #[test]
    fn title_and_body_counts_read_only_digits() {
        let doc = "## 5a. 门禁全表（`just check` 60 项）\n`just check` 是提交前唯一一条闸门，61 项逐项计时\n";
        assert_eq!(title_count(doc), Some(Some("60".to_string())));
        assert_eq!(body_count(doc).as_deref(), Some("61"));
        // 锚点在但数字缺 → 整条不命中（python 的 (\d+) 是必须项）。
        assert_eq!(
            title_count("## 5a. 门禁全表（`just check` N 项）"),
            Some(None)
        );
        assert_eq!(
            body_count("`just check` 是提交前唯一一条闸门，逐项计时"),
            None
        );
    }

    #[test]
    fn only_the_second_column_is_read_and_empty_backticks_are_skipped() {
        let sec = "\n| 段 | 门禁 | 守什么 |\n|---|---|---|\n\
                   | 格式 | `fmt-check` `` `clippy` | 读 `policy.json` |\n\
                   | 短 | `x`\n";
        let names = table_names(sec);
        assert!(names.contains("fmt-check"));
        // 连续两个反引号不产生命中，但第二个会被当成开引号，抽到一个纯空格名字——python 实测如此。
        assert!(names.contains(" "), "{names:?}");
        assert!(
            !names.contains("clippy"),
            "被空反引号吐掉的开引号不再是 'clippy'"
        );
        assert!(!names.contains("policy.json"), "守什么列不算门禁名");
        assert_eq!(names.len(), 2, "不足四列的行整行跳过");
    }

    #[test]
    fn check_orders_errors_title_then_body_then_names() {
        let gates: Vec<String> = ["a", "b"].iter().map(|s| s.to_string()).collect();
        let doc = "## 5a. 门禁全表（`just check` 9 项）\n\
                   `just check` 是提交前唯一一条闸门，8 项逐项计时\n\n\
                   | 段 | 门禁 | 守什么 |
|---|---|---|
| x | `a` `ghost` | y |

## 6. z
";
        let errs = check(&gates, doc);
        assert_eq!(errs.len(), 4, "{errs:?}");
        assert!(errs[0].starts_with("标题里的项数是 9"));
        assert!(errs[1].starts_with("正文里的项数是 8"));
        assert!(errs[2].starts_with("表里漏了 1 道门禁：b"));
        assert!(errs[3].starts_with("表里有 gates 中不存在的门禁：ghost"));
        // 空清单直接一条返回，不再去看文档。
        assert_eq!(
            check(&[], doc),
            vec!["Justfile 里读不到 `gates := \"...\"`（或清单为空）"]
        );
        // 标题丢了也只报这一条。
        assert_eq!(
            check(&gates, "## 5a. 门禁全表\n"),
            vec!["ARCHITECTURE.md 里找不到「## 5a. 门禁全表（`just check` N 项）」这个标题"]
        );
    }

    #[test]
    fn selftest_and_missing_files_are_distinguishable() {
        assert_eq!(selftest(), 0);
        let s = TempDir::new("gate-doc");
        let arg: Vec<String> =
            ["--root".to_string(), s.path.to_string_lossy().to_string()].to_vec();
        assert_eq!(cli(&arg), 2, "两份文件都不在，是跑不动");
        s.write("Justfile", "gates := \"a\"\n");
        assert_eq!(cli(&arg), 2, "缺 ARCHITECTURE.md 同样是跑不动");
        s.write(
            "docs/ARCHITECTURE.md",
            "## 5a. 门禁全表（`just check` 1 项）\n\
                `just check` 是提交前唯一一条闸门，1 项逐项计时\n\n\
                | 段 | 门禁 | 守什么 |
|---|---|---|
| x | `a` | y |

## 6. z
",
        );
        assert_eq!(cli(&arg), 0);
        let mut with_facts = arg.clone();
        with_facts.push("--facts".to_string());
        assert_eq!(cli(&with_facts), 0);
        let mut bad = arg.clone();
        bad.push("--selftes".to_string());
        assert_eq!(cli(&bad), 2, "开关拼错要报错，不能当没开");
    }

    #[test]
    fn python_repr_keeps_the_failure_text_readable() {
        assert_eq!(py_list_repr(&[]), "[]");
        assert_eq!(
            py_list_repr(&["a".into(), "b\\c".into()]),
            "['a', 'b\\\\c']"
        );
    }
}
