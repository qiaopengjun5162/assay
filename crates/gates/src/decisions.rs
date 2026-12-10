//! 决策索引门禁：`docs/DECISIONS.md` 开头那张表必须与正文逐条一致。
//!
//! 迁自 `scripts/decisions-index.py`（285 行）。为什么需要它：决策记录已上百条，读的人不可
//! 能从头翻。索引一旦靠手抄，新增一条就会漏一条，而「漏了哪条」没人会发现——它会安静地变成
//! 一张「历史上曾经正确」的表。所以这张表是**生成的**：正文的 `## D<n> <一句话>` 是唯一事实，
//! 表由它渲染出来，本门禁只核对「表 == 渲染结果」外加三条结构事实。见 D133。
//!
//! 三个子命令对应原来的三条 recipe：默认核对（`just check-decisions`）、`--write` 重写
//! （`just decisions-index`）、`--selftest` 证明四类破法都会红（`just check-decisions-selftest`）。
//!
//! 退出码：0 一致 / 1 不一致或有结构问题 / 2 跑不动（文件读不到、不是 UTF-8、写不进去）。
//! 与 python 的差别只在「跑不动」那一档：python 对非 UTF-8 与写盘失败是抛异常退 1，这里统一
//! 退 2，让「环境不对」和「判据红」是两个码。沿 D130–D132 的口径。
//!
//! ## 两处刻意的不同（都在 D133 里登记）
//!
//! - **一条文案改名**：跳号提示原文是「要么在脚本的 GAPS 里写明为什么空着」，脚本已删，这句会
//!   把人支去找一个不存在的文件，所以这里写 `crates/gates/src/decisions.rs` 的 GAPS。对账表
//!   （`.workbuddy/doc-compare.py` 的 `NORM`）把这一条显式归一，别处一字不改。
//! - **一条检查变成类型约束**：python 的 `structural()` 里「状态写法只认两种」那条分支是死
//!   代码——`entries()` 只会产出「有效」和「被 D<n> 取代」两种串，正则已经保证了形状。这里用
//!   [`Status`] 枚举把同一件事变成编译期约束，不再留一条永不触发的运行时判断。

use std::path::Path;

use crate::pyscan::{is_py_digit, is_py_space, py_read_text, py_splitlines, py_strip};

const DEFAULT_FILE: &str = "docs/DECISIONS.md";
const START: &str = "<!-- decisions-index:start -->";
const END: &str = "<!-- decisions-index:end -->";
const NOTE: &str =
    "（这张表由 `just check-decisions` 生成并核对，别手改：手改的索引会与正文悄悄分叉。）";

/// 从未落过笔的空号 → 理由。**不是删掉的**：这两个号在任何历史版本里都不存在
/// （`git log --all -S"## D46"` 无结果），当时按文章提纲排号，这两条提纲没写。
/// 保留空号而不重排，因为文档按号引用，重排会让所有「见 D83」指错地方。
///
/// 理由只写在这里、不进判定：`structural()` 只看「这个号登记过没有」。
/// D46：提纲排过号、正文从未落笔。D63：同 D46，main 上一度用它记「基准日属于批次」，
/// 合入主干时改号 D101。
const GAPS: &[u32] = &[46, 63];

/// 状态只有两种形状，所以它是枚举而不是字符串——见模块头「一条检查变成类型约束」。
enum Status {
    Active,
    SupersededBy(String),
}

impl Status {
    fn text(&self) -> String {
        match self {
            Status::Active => "有效".to_string(),
            Status::SupersededBy(d) => format!("被 {d} 取代"),
        }
    }
}

struct Entry {
    num: u32,
    title: String,
    status: Status,
}

// ── 正文解析：`^## (D\d+)\s+(.+?)\s*$` 的手写等价物 ──────────────────────────

/// `HEAD.match(line)`：命中则给 (编号, 标题)。
///
/// 反直觉的是「标题全是空白」那一格。`\s+` 贪婪但有最小长度 1，`(.+?)` 至少吃一个字符，
/// 所以 `## D7 ␣`（两个空白、零个实词）在 python 里是**命中**的，标题 = 空白串再 `.strip()`
/// = 空串；而 `## D7 ␣`（恰好一个空白）是**不命中**的。写成「取最大空白 run 之后的部分再
/// strip」会让前者落到「无标题」分支，索引就少一行——两侧结论不同，且差的是看着最无害的那种行。
fn head_match(line: &str) -> Option<(u32, String)> {
    let chs: Vec<char> = line.chars().collect();
    let lit = |i: usize, s: &str| -> Option<usize> {
        let mut k = i;
        for want in s.chars() {
            if chs.get(k).copied() != Some(want) {
                return None;
            }
            k += 1;
        }
        Some(k)
    };
    let mut i = lit(0, "## ")?;
    i = lit(i, "D")?;
    let num_start = i;
    while chs.get(i).is_some_and(|c| is_py_digit(*c)) {
        i += 1;
    }
    if i == num_start {
        return None;
    }
    // `\d+` 贪婪 + 回溯不可能给出更短的编号：紧跟的若是数字就还是数字，若是实词则 `\s+` 必然失配。
    let num: u32 = chs[num_start..i]
        .iter()
        .fold(0u32, |acc, c| acc * 10 + c.to_digit(10).unwrap_or(0));
    let ws_start = i;
    while chs.get(i).is_some_and(|c| is_py_space(*c)) {
        i += 1;
    }
    let ws_len = i - ws_start;
    if ws_len == 0 {
        return None;
    }
    if i == chs.len() {
        // 后面全是空白：`\s+` 让出一个字符给 `(.+?)`，标题 strip 后为空。只剩一个空白时让不出来。
        return if ws_len >= 2 {
            Some((num, String::new()))
        } else {
            None
        };
    }
    Some((
        num,
        py_strip(&chs[i..].iter().collect::<String>()).to_string(),
    ))
}

/// `SUPERSEDED.search(title)`：`（已被\s*(D\d+)\s*取代）`，命中给（标题内 char 下标, 引用号）。
fn superseded_at(title: &[char]) -> Option<(usize, String)> {
    let mut from = 0usize;
    while let Some(off) = index_of(title, from, "（已被") {
        let mut i = off + "（已被".chars().count();
        while title.get(i).is_some_and(|c| is_py_space(*c)) {
            i += 1;
        }
        if title.get(i).copied() != Some('D') {
            from = off + 1;
            continue;
        }
        let num_start = i + 1;
        let mut j = num_start;
        while title.get(j).is_some_and(|c| is_py_digit(*c)) {
            j += 1;
        }
        if j == num_start {
            from = off + 1;
            continue;
        }
        let refs: String = title[num_start..j].iter().collect();
        let mut k = j;
        while title.get(k).is_some_and(|c| is_py_space(*c)) {
            k += 1;
        }
        if index_of_at(title, k, "取代）").is_some() {
            return Some((off, format!("D{refs}")));
        }
        from = off + 1;
    }
    None
}

fn index_of(hay: &[char], from: usize, needle: &str) -> Option<usize> {
    (from..=hay.len()).find(|&i| index_of_at(hay, i, needle).is_some())
}

fn index_of_at(hay: &[char], at: usize, needle: &str) -> Option<usize> {
    let want: Vec<char> = needle.chars().collect();
    if at + want.len() > hay.len() {
        return None;
    }
    (want.iter().enumerate())
        .all(|(k, c)| hay[at + k] == *c)
        .then_some(at)
}

/// `entries(text)`：按文档顺序抽 (编号, 标题, 状态)。
fn entries(text: &str) -> Vec<Entry> {
    let mut out = Vec::new();
    for line in py_splitlines(text) {
        let Some((num, title)) = head_match(line) else {
            continue;
        };
        let chs: Vec<char> = title.chars().collect();
        match superseded_at(&chs) {
            Some((at, d)) => {
                let cut: String = chs[..at].iter().collect();
                out.push(Entry {
                    num,
                    title: py_strip(&cut).to_string(),
                    status: Status::SupersededBy(d),
                });
            }
            None => out.push(Entry {
                num,
                title,
                status: Status::Active,
            }),
        }
    }
    out
}

// ── 索引表 ──────────────────────────────────────────────────────────────

/// `render(rows)`：按编号排序出表（编号相同时保持文档顺序，对齐 python 的稳定排序）。
fn render(rows: &[Entry]) -> String {
    let mut lines = vec![
        START.to_string(),
        String::new(),
        "| 编号 | 一句话 | 状态 |".to_string(),
        "|---|---|---|".to_string(),
    ];
    let mut order: Vec<&Entry> = rows.iter().collect();
    order.sort_by_key(|r| r.num);
    for r in order {
        lines.push(format!(
            "| D{} | {} | {} |",
            r.num,
            r.title,
            r.status.text()
        ));
    }
    lines.push(String::new());
    lines.push(NOTE.to_string());
    lines.push(END.to_string());
    lines.join("\n")
}

/// `BLOCK.search(text)` 的等价物：`START` 之后第一个 `END`，返回整段匹配的字节区间。
fn find_block(text: &str) -> Option<(usize, usize)> {
    let mut from = 0usize;
    while let Some(hit) = text[from..].find(START) {
        let s = from + hit;
        if let Some(e) = text[s + START.len()..].find(END) {
            return Some((s, s + START.len() + e + END.len()));
        }
        from = s + 1;
    }
    None
}

/// `structural(rows, gaps)`：编号层面的问题（重复、未登记跳号）。
fn structural(rows: &[Entry], gaps: &[u32]) -> Vec<String> {
    let mut problems = Vec::new();
    let mut seen: Vec<u32> = Vec::new();
    for r in rows {
        if seen.contains(&r.num) {
            problems.push(format!(
                "编号 D{} 出现了不止一次：同一个号指向两条决策，引用会指错",
                r.num
            ));
        }
        seen.push(r.num);
    }
    if !rows.is_empty() {
        let max = seen.iter().copied().max().unwrap_or(0);
        for n in 1..=max {
            if !seen.contains(&n) && !gaps.contains(&n) {
                problems.push(format!(
                    "D{n} 缺号且没有登记理由——跳号会让「见 D{n}」指向不存在的地方；要么补上正文，\
                     要么在 `crates/gates/src/decisions.rs` 的 GAPS 里写明为什么空着"
                ));
            }
        }
    }
    problems
}

/// `replace_block(text, block)`：有表就整段替换（只换第一处），没表就插到第一条决策之前。
fn replace_block(text: &str, block: &str) -> String {
    if let Some((s, e)) = find_block(text) {
        return format!("{}{block}{}", &text[..s], &text[e..]);
    }
    let lines = py_splitlines(text);
    for (i, line) in lines.iter().enumerate() {
        if head_match(line).is_some() {
            let mut head: Vec<&str> = lines[..i].to_vec();
            while head.last().is_some_and(|l| py_strip(l).is_empty()) {
                head.pop();
            }
            let mut out: Vec<String> = head.iter().map(|s| s.to_string()).collect();
            out.push(String::new());
            out.push(block.to_string());
            out.push(String::new());
            out.extend(lines[i..].iter().map(|s| s.to_string()));
            return format!("{}\n", out.join("\n"));
        }
    }
    format!("{}\n\n{block}\n", py_strip_end(text))
}

/// `text.rstrip()`：`replace_block` 的兜底分支只需要去尾部空白。
fn py_strip_end(s: &str) -> &str {
    let mut end = s.len();
    while end > 0 {
        let mut chs = s[..end].chars().rev();
        match chs.next() {
            Some(c) if is_py_space(c) => end -= c.len_utf8(),
            _ => break,
        }
    }
    &s[..end]
}

// ── 判定 ────────────────────────────────────────────────────────────────

#[derive(Debug)]
enum Judge {
    /// 正文里一条 `## D<n>` 都没有：这不是「索引一致」，是读错了文件。
    NoEntries,
    Problems(Vec<String>),
    Consistent(usize),
}

impl Judge {
    /// 把「会被打印什么」抽出来，自测的 `contains` 断言与真实输出共用一份文案定义：
    /// 两边各写一遍，就会有一边漂移而断言照样绿（D30 的同一个形状）。
    fn code_and_text(&self) -> (u8, String) {
        match self {
            Judge::NoEntries => (
                1,
                "  正文里一条 `## D<n>` 都没找到：这不是「索引一致」，是读错了文件".to_string(),
            ),
            Judge::Problems(ps) => {
                let mut lines: Vec<String> = ps.iter().map(|p| format!("  ✗ {p}")).collect();
                lines.push(
                    "  改法：just decisions-index（重写表）；结构问题按提示改正文。".to_string(),
                );
                (1, lines.join("\n"))
            }
            Judge::Consistent(n) => (
                0,
                format!("  ✓ {n} 条决策：索引与正文一致，编号不重复、不跳号。"),
            ),
        }
    }
}

fn judge(text: &str, gaps: &[u32]) -> Judge {
    let rows = entries(text);
    if rows.is_empty() {
        return Judge::NoEntries;
    }
    let mut problems = structural(&rows, gaps);
    let want = render(&rows);
    match find_block(text) {
        None => problems.push("开头没有索引表（或标记丢了）：读者只能从头翻 80 多条".to_string()),
        Some((s, e)) => {
            let got = &text[s..e];
            if got != want {
                let inner = &text[s + START.len()..e - END.len()];
                let have: Vec<&str> = py_splitlines(inner)
                    .into_iter()
                    .filter(|l| l.starts_with('|'))
                    .collect();
                let want_rows: Vec<&str> = py_splitlines(&want)
                    .into_iter()
                    .filter(|l| l.starts_with('|'))
                    .collect();
                let stale = have
                    .iter()
                    .zip(want_rows.iter())
                    .find(|(a, b)| a != b)
                    .map(|(a, b)| format!("表里是「{a}」，正文是「{b}」"))
                    .unwrap_or_else(|| {
                        format!("表里 {} 行，正文 {} 行", have.len(), want_rows.len())
                    });
                problems.push(format!("索引表与正文不一致：{stale}"));
            }
        }
    }
    if problems.is_empty() {
        Judge::Consistent(rows.len())
    } else {
        Judge::Problems(problems)
    }
}

fn read(path: &Path, shown: &str) -> Result<String, String> {
    // 走 py_read_text 而不是 read_to_string：python 的 read_text 会把 CRLF 归一成 LF，
    // 索引表也是按 LF 渲染的。不归一就会对一份本来正常的 CRLF 文档报「不一致」。
    py_read_text(path).map_err(|e| format!("  读不了 {shown}：{e}"))
}

fn check(path: &Path, shown: &str) -> u8 {
    let Ok(text) = read(path, shown) else {
        eprintln!("  读不了 {shown}：读不到该文件");
        return 2;
    };
    let got = judge(&text, GAPS);
    let (code, out) = got.code_and_text();
    // 逐行打还是整段打：python 是一条 print 一行，拼起来与逐行 eprintln 字节相同。
    if code == 0 {
        println!("{out}");
    } else {
        eprintln!("{out}");
    }
    code
}

fn write(path: &Path, shown: &str) -> u8 {
    let Ok(text) = read(path, shown) else {
        eprintln!("  读不了 {shown}：读不到该文件");
        return 2;
    };
    let rows = entries(&text);
    if rows.is_empty() {
        eprintln!("  正文里一条 `## D<n>` 都没找到，不写空表");
        return 1;
    }
    let problems = structural(&rows, GAPS);
    if !problems.is_empty() {
        for p in &problems {
            eprintln!("  ✗ {p}");
        }
        eprintln!("  先修结构问题再写索引（否则表会把错的编号固化下来）。");
        return 1;
    }
    let new = replace_block(&text, &render(&rows));
    if let Err(e) = std::fs::write(path, new) {
        eprintln!("  写不了 {shown}：{e}");
        return 2;
    }
    println!("  ✓ 已写回索引：{} 条", rows.len());
    0
}

/// `--facts`：把「解析结果」单独打表，给对账一个比退出码更强的面。
///
/// python 侧没有这个开关，它由 `.workbuddy/doc-baseline.py` 复用原文件的 `entries` /
/// `structural` / `find` 打同构的表——迁移期脚手架，不进仓库。
fn facts(path: &Path, shown: &str) -> u8 {
    let Ok(text) = read(path, shown) else {
        eprintln!("  读不了 {shown}：读不到该文件");
        return 2;
    };
    let rows = entries(&text);
    println!("entries\t{}", rows.len());
    for g in GAPS {
        println!("gap\tD{g}");
    }
    match find_block(&text) {
        Some(span) => {
            println!("block\tpresent");
            let want = render(&rows);
            println!(
                "block_eq\t{}",
                if &text[span.0..span.1] == want.as_str() {
                    "yes"
                } else {
                    "no"
                }
            );
        }
        None => {
            println!("block\tabsent");
            println!("block_eq\t-");
        }
    }
    for r in &rows {
        println!("row\tD{}\t{}\t{}", r.num, r.status.text(), r.title);
    }
    for p in structural(&rows, GAPS) {
        println!("problem\t{p}");
    }
    0
}

// ── 自测：门禁自己也要能被判死 ──────────────────────────────────────────────

fn selftest() -> u8 {
    let mut rc = 0u8;
    let mut expect = |name: &str, want: u8, gaps: &[u32], contains: &str, text: &str| {
        let got = judge(text, gaps);
        let (code, out) = got.code_and_text();
        if code == want && (contains.is_empty() || out.contains(contains)) {
            println!("  ✓ {name}");
        } else {
            eprintln!("  ✗ {name}（退出码 {code}，期望 {want}）");
            let head: Vec<&str> = py_splitlines(&out).into_iter().take(4).collect();
            eprintln!("{}", head.join("\n"));
            rc = 1;
        }
    };

    // seed()：写一份「表与正文一致」的文件；用例只在它上面做一处破坏。
    let seed = |body: &str| -> String {
        let text = format!("# 决策记录\n\n> 只记当时为什么这么选。\n\n{body}");
        let rows = entries(&text);
        replace_block(&text, &render(&rows))
    };

    // ① 干净：表与正文一致 → 过
    let good = seed("## D2 第二条\n\n正文\n\n## D1 第一条\n\n正文\n");
    expect("正例：索引与正文一致，不报", 0, GAPS, "", &good);

    // ② 正文改了标题、表没跟着改 → 红，并指出是哪一行
    let stale = good.replace("## D2 第二条", "## D2 第二条改了名");
    expect("反例：改了标题没重写索引会红", 1, GAPS, "不一致", &stale);

    // ③ 表被整块删掉 → 红（「没有表」不等于「表是对的」）
    let drop = {
        let s = stale.find(START);
        match s {
            Some(i) => {
                let e = stale[i..].find(END).map(|k| i + k + END.len());
                e.map(|e| format!("{}{}", &stale[..i], &stale[e..]))
                    .unwrap_or(stale.clone())
            }
            None => stale.clone(),
        }
    };
    expect("反例：索引表被删掉会红", 1, GAPS, "没有索引表", &drop);

    // ④ 编号重复 → 红
    let dup = seed("## D1 第一条\n\n正文\n\n## D1 重复的一条\n\n正文\n");
    expect("反例：同一编号出现两次会红", 1, GAPS, "不止一次", &dup);

    // ⑤ 未登记的空号 → 红，并指出号；登记了就不再红
    let holed = seed("## D3 第三条\n\n正文\n");
    expect("反例：跳号且没登记理由会红", 1, &[], "D2 缺号", &holed);
    expect("正例：跳号登记了理由就不报", 0, &[1, 2], "", &holed);

    // ⑥ 被取代的条目 → 表里状态写成「被 D2 取代」
    let sup = seed("## D2 新做法\n\n正文\n\n## D1 旧做法（已被 D2 取代）\n\n正文\n");
    expect("正例：被取代的条目状态正确", 0, GAPS, "", &sup);
    if sup.contains("| D1 | 旧做法 | 被 D2 取代 |") {
        println!("  ✓ 被取代的条目在表里写明被谁取代");
    } else {
        eprintln!("  ✗ 被取代的条目状态没写对");
        rc = 1;
    }

    rc
}

pub fn cli(argv: &[String]) -> u8 {
    let parsed = match crate::parse(argv, &["file"], &["write", "selftest", "facts"]) {
        Ok(p) => p,
        Err(err) => {
            eprintln!(
                "{err}\n  assay-gates check-decisions [--file <路径>] [--write] [--selftest] [--facts]"
            );
            return 2;
        }
    };
    if parsed.has("selftest") {
        println!("决策索引 · 自测");
        if selftest() == 0 {
            println!("自测通过：表过期、表消失、重复编号、未登记空号都会红。");
            return 0;
        }
        eprintln!("自测失败：这道门禁不可信。");
        return 1;
    }
    let shown = parsed
        .flags
        .get("file")
        .cloned()
        .unwrap_or_else(|| DEFAULT_FILE.to_string());
    let path = Path::new(&shown);
    if parsed.has("facts") {
        return facts(path, &shown);
    }
    if parsed.has("write") {
        return write(path, &shown);
    }
    check(path, &shown)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TempDir;

    #[test]
    fn head_needs_a_space_and_all_whitespace_title() {
        assert_eq!(head_match("## D7 第七条").unwrap().0, 7);
        assert_eq!(head_match("## D7 第七条").unwrap().1, "第七条");
        // 制表符也算 `\s+`。
        assert_eq!(head_match("## D7\t第七条").unwrap().1, "第七条");
        assert_eq!(head_match("## D7  第七条  ").unwrap().1, "第七条");
        assert!(head_match("## D7第七条").is_none(), "没有空白就不算标题");
        assert!(head_match("## D 第七条").is_none(), "D 后面必须有编号");
        assert!(head_match("### D7 第七条").is_none());
        // 恰好一个空白 + 无实词 → 不命中；两个空白 → 命中且标题为空串。python 的回溯就是这个形状。
        assert!(head_match("## D7 ").is_none());
        assert_eq!(head_match("## D7  ").unwrap(), (7, String::new()));
        // 已知收窄（不是 bug）：python 的 `\d` 认 Unicode Nd，`## D７ …` 在它那边是编号 7 的标题。
        // 后果是渲染出的表少一行→对账必红，不会假绿。理由见 `pyscan::is_py_digit` 与 D133。
        assert!(head_match("## D７ 第七条").is_none());
    }

    #[test]
    fn superseded_marker_is_found_anywhere_and_trims_the_title() {
        let t: Vec<char> = "旧做法（已被 D2 取代）".chars().collect();
        let (at, d) = superseded_at(&t).unwrap();
        assert_eq!(d, "D2");
        assert_eq!(py_strip(&t[..at].iter().collect::<String>()), "旧做法");
        // 空白可有可无，但全角括号与「取代」二字必须齐。
        let spaced: Vec<char> = "旧（已被  D12  取代）".chars().collect();
        assert_eq!(superseded_at(&spaced).unwrap().1, "D12");
        let broken: Vec<char> = "旧（已被 D2）".chars().collect();
        assert!(superseded_at(&broken).is_none());
    }

    #[test]
    fn render_sorts_and_marks_superseded_rows() {
        let rows = entries("## D2 新\n\n## D1 旧（已被 D2 取代）\n");
        let table = render(&rows);
        let lines: Vec<&str> = table.lines().filter(|l| l.starts_with("| D")).collect();
        assert_eq!(
            lines,
            vec![
                "| D1 | 旧 | 被 D2 取代 |",
                "| D2 | 新 | 有效 |",
                "| D1 | 旧 | 被 D2 取代 |",
                "| D2 | 新 | 有效 |"
            ]
            .into_iter()
            .take(2)
            .collect::<Vec<&str>>()
        );
        assert!(table.starts_with(START) && table.ends_with(END));
        assert!(table.contains(NOTE));
    }

    #[test]
    fn structural_flags_duplicates_and_unregistered_holes() {
        let rows = entries("## D1 a\n\n## D1 b\n");
        assert_eq!(structural(&rows, GAPS).len(), 1);
        let holed = entries("## D3 c\n");
        let ps = structural(&holed, &[]);
        assert_eq!(ps.len(), 2);
        assert!(ps[0].contains("D1 缺号") && ps[1].contains("D2 缺号"));
        // 登记的空号不再报——真实树上 D46 / D63 就是这么活着的。
        let real = entries("## D1 a\n\n## D47 b\n");
        assert!(structural(&real, GAPS)
            .iter()
            .all(|p| !p.contains("D46 缺号")));
        assert!(structural(&real, &[])
            .iter()
            .any(|p| p.contains("D46 缺号")));
    }

    #[test]
    fn replace_block_inserts_before_first_decision_and_pops_blanks() {
        let out = replace_block("# 标题\n\n> 引子。\n\n## D1 第一条\n", "| x |");
        assert_eq!(out, "# 标题\n\n> 引子。\n\n| x |\n\n## D1 第一条\n");
        // 没有决策标题：接到文件末尾。
        let tail = replace_block("# 标题\n\n", "| x |");
        assert_eq!(tail, "# 标题\n\n| x |\n");
        // 已有表：整段替换，前后内容一个字不动。
        let have = format!("头\n{START}\n旧的\n{END}\n尾\n");
        let rep = replace_block(&have, "| 新 |");
        assert_eq!(
            rep,
            format!("头\n{START}\n旧的\n{END}\n尾\n")
                .replace(&format!("{START}\n旧的\n{END}"), "| 新 |")
        );
    }

    #[test]
    fn judge_reports_the_stale_row_and_the_missing_table() {
        let text = "# 决策记录\n\n## D2 第二条\n\n## D1 第一条\n";
        let with_table = replace_block(text, &render(&entries(text)));
        assert!(matches!(judge(&with_table, GAPS), Judge::Consistent(2)));
        let renamed = with_table.replace("## D2 第二条", "## D2 改名了");
        match judge(&renamed, GAPS) {
            // 表行按编号排序，D1 那行两边相同，差异从 D2 开始报。
            Judge::Problems(ps) => {
                assert!(ps[0].contains("表里是「| D2 | 第二条 | 有效 |」"), "{ps:?}")
            }
            other => panic!("应当判不一致，实际 {other:?}"),
        }
        let stripped = {
            let s = with_table.find(START).unwrap();
            let e = with_table[s..].find(END).unwrap() + s + END.len();
            format!("{}{}", &with_table[..s], &with_table[e..])
        };
        match judge(&stripped, GAPS) {
            Judge::Problems(ps) => assert!(ps.iter().any(|p| p.contains("没有索引表"))),
            other => panic!("表没了要红，实际 {other:?}"),
        }
        assert!(matches!(judge("# 没有决策\n", GAPS), Judge::NoEntries));
    }

    #[test]
    fn row_count_mismatch_falls_back_to_the_counts() {
        // 表里少一行：公共前缀逐字相同，只能报「表里 N 行，正文 M 行」。
        let text = "# 决策记录\n\n## D2 第二条\n\n## D1 第一条\n";
        let rows = entries(text);
        let full = render(&rows);
        // 删的是排序后的末行（D2）。删中间一行会让下一行对不上，走的又是「表里是…」那条。
        let short = full.replace("| D2 | 第二条 | 有效 |\n", "");
        let doc = format!("{text}\n{short}\n");
        match judge(&doc, GAPS) {
            Judge::Problems(ps) => assert!(
                ps.iter().any(|p| p.contains("表里 3 行，正文 4 行")),
                "{ps:?}"
            ),
            other => panic!("应当报行数差，实际 {other:?}"),
        }
    }

    #[test]
    fn write_then_check_round_trips_on_disk() {
        let s = TempDir::new("decisions");
        let f = s.write(
            "DECISIONS.md",
            "# 决策记录\n\n## D2 第二条\n\n## D1 第一条\n",
        );
        let shown = f.to_string_lossy().to_string();
        assert_eq!(write(&f, &shown), 0, "写索引应当成功");
        assert_eq!(check(&f, &shown), 0, "刚写的表应当与正文一致");
        assert_eq!(facts(&f, &shown), 0);
        // 读不到 → 2，不是 1：环境问题不能混进「判据红」。
        assert_eq!(check(Path::new(&format!("{shown}.nope")), "nope"), 2);
        assert_eq!(write(Path::new(&format!("{shown}.nope")), "nope"), 2);
        assert_eq!(facts(Path::new(&format!("{shown}.nope")), "nope"), 2);
    }

    #[test]
    fn selftest_passes_and_usage_rejects_unknown_flag() {
        assert_eq!(selftest(), 0);
        let bad: Vec<String> = ["--root", "."].iter().map(|s| s.to_string()).collect();
        assert_eq!(cli(&bad), 2, "--root 不是本命令的参数，不能静默收下");
        let help: Vec<String> = ["--file"].iter().map(|s| s.to_string()).collect();
        assert_eq!(cli(&help), 2, "--file 缺值要报错");
    }
}
