//! `check-style` —— 中文写作的四条数字/标点规则，机器可查。
//!
//! 规则全文在 `docs/WRITING_STYLE_ZH.md`，这里只做执行。四条都不是审美偏好，
//! 每条都对应一次「同一个数被写成两种样子，人和机器都要多读一遍」的事故：
//!
//! - R1 千分位：五位及以上计数用半角逗号分组（`24,322`，不是 `24322`）
//! - R2 单位空格：数字与英文单位之间留一个空格（`8.7 MB`，不是 `8.7MB`）；`%` 紧跟
//! - R3 中文标点：汉字后面用全角，半角只留给代码、路径、数字、英文
//! - R4 字间空格：汉字之间不留空格（`集中在`，不是「集中 在」）
//!
//! R4 的边界要说清：它只报「汉字+空格+汉字」这一种形状，报出来之后**该不该删仍由人
//! 判断**——「数据来源 浙江省」是产品真实渲染的文案、「文成 各 40+」是列举收尾、
//! 「信息技术 数据质量评价指标」是国标正式名称，三者与真正的打散在判据眼里一模一样。
//! 机器分不出来就不替人分，用 `style-ignore` 写明理由豁免。
//!
//! 查什么 / 不查什么：代码块、行内代码、URL 不查（那里的半角是对的）；含字母的数字串
//! 不查（ID、哈希、commit）；表格分隔线、链接目标不查。
//!
//! ## 从 python 搬过来时必须照搬的六件事
//!
//! 这六条都是实测出来的「看着一样、实际不同」，少对齐一条就有一类样本两侧结论不同：
//!
//! 1. **列号是字符列，不是字节列**。`line_col` 数的下标是码点下标，`--fix` 的
//!    `index_of` 也按码点反查。照字节算的话，汉字后面的命中会整体偏移，
//!    而 `--fix` 会照着偏移后的下标改坏文档。
//! 2. **`\d` 认整个 Nd 类**（`１2３4５` 命中 R1），**`\w` 认汉字**（`中GB 1` 不算标准号）。
//!    两处都按码点类别判，复用 `links::py_isalnum` 与 `category_abbr`——收窄成 ASCII
//!    会让 `１2３4５` 从红变绿，是**假绿**方向，与 `pyscan::is_py_digit` 那条收窄相反——
//!    两份语义不同，所以各自占一个名字（这里是 `is_nd`），同名才会有人 import 错。
//! 3. **`line_col` 与豁免用两套「行」**。报错行号来自 `body.count("\n")`（只认 `\n`），
//!    豁免行号来自 `body.splitlines()`（还认 `\f \u2028` 等）。含 `\f` 的文档里，
//!    `style-ignore` 所在的那一行与报错行号对不上，于是**豁免不掉**。这是 python 自己的
//!    行为，照搬不修（同 D139 的立场：移植不改判据）。
//! 4. **`\d{5,}` 贪婪后回溯必然失败**，所以不必实现回溯：回溯后的下一个字符一定还是
//!    数字（`\w`），后置断言照样失败。alternation 同理——五个标准号前缀互不为前缀，
//!    任意位置最多一个分支能匹配。
//! 5. **可选组 `(?:\s*/\s*T)?` 要么整段匹配、要么不消费**。`GB  36344`（可选组不成立）
//!    仍命中，靠的是外层 `\s*`；`\s*` 的回溯在这里无效（少吃点后下一个还是空白）。
//! 6. **`strip_code` 的 filler 决定 R4 的假阳性**。代码抹成等长空格时，
//!    `` 汉字`code`汉字 `` 会变成「汉字　　　汉字」，凭空造出一条 R4——所以 R4 扫的是
//!    用 `\x00` 抹过的那一份，长度与列号不变。
//!
//! 退出码：0 干净 / 1 有违规 / 2 用法或环境不对（读不到文档）。

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::links::{category_abbr, py_isalnum};
use crate::pyscan::{
    is_py_space, py_lstrip, py_read_text, py_splitlines, py_splitlines_keepends, Newlines,
};
use crate::strip::{match_token, sha16, skip_spaces};
use unicode_general_category::UNICODE_VERSION;

/// 四条规则，顺序即汇总行里的顺序。
const RULES: [&str; 4] = ["R1", "R2", "R3", "R4"];

/// R2 的单位表。**顺序就是 alternation 顺序**，不是字母序：`ms` 必须在 `s` 前、
/// `MB|GB|KB|TB` 必须在 `B` 前，否则 `1200ms` 会被 `s` 分支截成 `s`（列号偏一位）。
const UNITS: [&str; 7] = ["ms", "s", "MB", "GB", "KB", "TB", "B"];

/// R3 的半角开括号类。
const HALF_OPEN: [char; 4] = [',', ';', ':', '('];

/// R3 自动修用的映射：中文语境里的半角 → 全角。
fn wide_of(c: char) -> char {
    match c {
        ',' => '，',
        ';' => '；',
        ':' => '：',
        '(' => '（',
        ')' => '）',
        other => other,
    }
}

/// 一条命中。字段顺序**就是** python 五元组 `(line, col, rule, frag, hint)` 的顺序：
/// `sort()` 逐元素比，顺序错了排序结果就不同，而排序结果决定输出行的先后。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Finding {
    pub line: usize,
    pub col: usize,
    pub rule: &'static str,
    pub frag: String,
    pub hint: String,
}

// ── 码点谓词 ─────────────────────────────────────────────────────────────

/// 汉字区间。够用即可，不追求完整 Unicode 汉字表（与 python 版同一条边界）。
fn is_han(c: char) -> bool {
    ('\u{4e00}'..='\u{9fff}').contains(&c)
}

/// python str 模式里的 `\d`：整个 Nd 类，不是 ASCII。
///
/// 与 `pyscan::is_py_digit` 刻意不同名：那一份是收窄后的 ASCII 子集（后果只会更红），
/// 这一份必须认全 Nd（收窄会让 `１2３4５` 从红变绿，是假绿方向）。两个语义挤在同一个
/// 名字下，迟早有人 import 错的那一个，而错的那一个不会报错、只会安静地少报。
///
/// `pub(crate)`：`rxmin` 的 `\d` 用的就是这一份——正则子集里的数字类与这里必须同源，
/// 两份 Nd 判据会让「同一个字符算不算数字」在两道门禁里给出两个答案。
pub(crate) fn is_nd(c: char) -> bool {
    category_abbr(c) == "Nd"
}

/// python str 模式里的 `\w`：`isalnum() or '_'`。
///
/// 汉字算 `\w`，所以 `中GB 1` 没有词边界、不算标准号；`_` 也算，所以 `_24322` 不报 R1。
fn is_py_word(c: char) -> bool {
    py_isalnum(c) || c == '_'
}

/// Nd 字符的数值。Unicode 的每个 Nd 块恰好是 10 个连续码点、数值 0–9，
/// 所以「向前找到那个整段都是 Nd 的十连块」就能算出值——**不查表**，
/// 也就没有第二张会随 Unicode 版本过期的区间表。
fn nd_value(c: char) -> Option<u32> {
    if !is_nd(c) {
        return None;
    }
    let cp = c as u32;
    (0..10u32).find(|back| {
        cp.checked_sub(*back)
            .is_some_and(|start| (0..10u32).all(|k| char::from_u32(start + k).is_some_and(is_nd)))
    })
}

/// `f"{int(digits):,}"`：先按 Nd 数值转成 ASCII，再去前导零，最后每三位分组。
///
/// 不走数值类型：`int()` 是任意精度，一串 30 位数字在 python 里照样算得出来，
/// 用 `u128` 会在 `--fix` 里溢出成另一个数。
fn thousands(digits: &str) -> String {
    let ascii: String = digits
        .chars()
        .filter_map(|c| nd_value(c).and_then(|v| char::from_digit(v, 10)))
        .collect();
    let trimmed = ascii.trim_start_matches('0');
    let body = if trimmed.is_empty() { "0" } else { trimmed };
    let n = body.chars().count();
    let mut out = String::with_capacity(n + n / 3);
    for (i, c) in body.chars().enumerate() {
        if i > 0 && (n - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

// ── 剥离与坐标 ───────────────────────────────────────────────────────────

/// 把代码块与行内代码抹成等长填充，保留行号与列号。
///
/// 直接删掉会让后面的行整体前移，报错的行号就对不上了——报错行号错了，人就得自己在
/// 文件里再找一遍，这条门禁会很快被忽略。
///
/// `filler` 默认是空格（R1–R3 用）。R4 检测的就是**空格**，所以它传 `'\0'`：
/// 代码边界变成不可匹配的哨兵，而长度与列号不变。
fn strip_code(text: &str, filler: char) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_fence = false;
    for raw in py_splitlines_keepends(text) {
        let body = raw.trim_end_matches('\n');
        let is_fence = py_lstrip(raw).starts_with("```");
        if is_fence {
            in_fence = !in_fence;
        }
        if is_fence || in_fence {
            // 长度按字符算：python 的 `len()` 数码点，`trim_end_matches` 留下的 `\r`
            // 也占一格（读盘已归一，但 `scan_text` 是 pub 的，selftest 直接传字符串）。
            for _ in body.chars() {
                out.push(filler);
            }
            if raw.ends_with('\n') {
                out.push('\n');
            }
            continue;
        }
        out.push_str(&mask_inline_code(raw, filler));
    }
    out
}

/// `re.sub(r"`[^`\n]*`", …)`：成对的反引号整段换成 filler，未配对的原样留下。
fn mask_inline_code(raw: &str, filler: char) -> String {
    let chs: Vec<char> = raw.chars().collect();
    let mut out = String::with_capacity(raw.len());
    let mut i = 0usize;
    while i < chs.len() {
        if chs[i] == '`' {
            let mut j = i + 1;
            while j < chs.len() && chs[j] != '`' && chs[j] != '\n' {
                j += 1;
            }
            if j < chs.len() && chs[j] == '`' {
                for _ in i..=j {
                    out.push(filler);
                }
                i = j + 1;
                continue;
            }
        }
        out.push(chs[i]);
        i += 1;
    }
    out
}

// 换行位置表在 `pyscan::Newlines`（`check-style` 的 `--fix` 与 `check-headline` 的行号共用一份）。

// ── 六个手写匹配器（不引 regex，见 Cargo.toml 的依赖注释） ────────────────

/// `(?<![\w,.\-])(\d{5,})(?![\w,\-])`，返回匹配终点。
///
/// 不实现回溯：`\d{5,}` 缩短后，后置断言看到的是数字本身（`\w`），照样失败。
fn big_number_at(b: &[char], i: usize) -> Option<usize> {
    if i > 0 {
        let p = b[i - 1];
        if is_py_word(p) || p == ',' || p == '.' || p == '-' {
            return None;
        }
    }
    let mut j = i;
    while j < b.len() && is_nd(b[j]) {
        j += 1;
    }
    if j - i < 5 {
        return None;
    }
    if j < b.len() {
        let n = b[j];
        if is_py_word(n) || n == ',' || n == '-' {
            return None;
        }
    }
    Some(j)
}

/// `(?:\bGB|\bDB\d{2}|\bISO|\bIEC|\bRFC)(?:\s*/\s*T)?\s*\d[\d.\-]*`，返回匹配终点。
///
/// 标准号里的数字是**编号**不是计数：`--fix` 曾把 4 份文档里的 `GB/T 36344-2018`
/// 改成 `GB/T 36,344-2018`（一个不存在的标准号），所以按前缀整段跳过。
fn standard_no_at(b: &[char], i: usize) -> Option<usize> {
    // `\b`：两侧「是不是 \w」必须不同。
    let prev_word = i > 0 && is_py_word(b[i - 1]);
    let here_word = i < b.len() && is_py_word(b[i]);
    if prev_word == here_word {
        return None;
    }
    let mut p = if match_token(b, i, "GB").is_some() {
        i + 2
    } else if match_token(b, i, "DB").is_some()
        && i + 4 <= b.len()
        && is_nd(b[i + 2])
        && is_nd(b[i + 3])
    {
        i + 4
    } else if ["ISO", "IEC", "RFC"]
        .iter()
        .any(|p| match_token(b, i, p).is_some())
    {
        i + 3
    } else {
        return None;
    };
    // 可选组：要么整段吃掉，要么一点不消费。
    let q = skip_spaces(b, p);
    if q < b.len() && b[q] == '/' {
        let r = skip_spaces(b, q + 1);
        if r < b.len() && b[r] == 'T' {
            p = r + 1;
        }
    }
    p = skip_spaces(b, p);
    if p >= b.len() || !is_nd(b[p]) {
        return None;
    }
    p += 1;
    while p < b.len() && (is_nd(b[p]) || b[p] == '.' || b[p] == '-') {
        p += 1;
    }
    Some(p)
}

/// `(?<=\d)(ms|s|MB|GB|KB|TB|B)(?![\w])`，返回（终点, 命中的单位）。
fn unit_tight_at(b: &[char], i: usize) -> Option<(usize, &'static str)> {
    if i == 0 || !is_nd(b[i - 1]) {
        return None;
    }
    for unit in UNITS {
        if match_token(b, i, unit).is_some() {
            let end = i + unit.chars().count();
            if end < b.len() && is_py_word(b[end]) {
                return None;
            }
            return Some((end, unit));
        }
    }
    None
}

/// `HAN([,;:(])`，返回（终点, 那个半角标点）。
fn half_punct_at(b: &[char], i: usize) -> Option<(usize, char)> {
    if i + 1 >= b.len() || !is_han(b[i]) {
        return None;
    }
    let p = b[i + 1];
    HALF_OPEN.contains(&p).then_some((i + 2, p))
}

/// `HAN\)`，返回终点。
fn half_close_at(b: &[char], i: usize) -> Option<usize> {
    if i + 1 >= b.len() || !is_han(b[i]) || b[i + 1] != ')' {
        return None;
    }
    Some(i + 2)
}

/// `HAN + HAN`，返回（终点, 中间那串空格）。
///
/// 只认空格不认 tab：中文排版里制表符不出现在正文，而 `汉字\t汉字` 在 python 版里
/// 也不报。
fn cjk_space_at(m: &[char], i: usize) -> Option<(usize, String)> {
    if i >= m.len() || !is_han(m[i]) {
        return None;
    }
    let mut j = i + 1;
    while j < m.len() && m[j] == ' ' {
        j += 1;
    }
    if j == i + 1 || j >= m.len() || !is_han(m[j]) {
        return None;
    }
    Some((j + 1, m[i + 1..j].iter().collect()))
}

/// `<!--\s*style-ignore\s*[:：]\s*\S.*?-->` 在这一行里能不能找到。
///
/// 必须写理由（`\S`）：`<!-- style-ignore -->` 不算豁免，否则这个口子会退化成
/// 「哪里红就贴哪里」，规则等于被关掉。
fn style_ignore_in_line(line: &[char]) -> bool {
    for i in 0..line.len() {
        if match_token(line, i, "<!--").is_none() {
            continue;
        }
        let mut p = skip_spaces(line, i + 4);
        if match_token(line, p, "style-ignore").is_none() {
            continue;
        }
        p = skip_spaces(line, p + 12);
        if p >= line.len() || (line[p] != ':' && line[p] != '：') {
            continue;
        }
        p = skip_spaces(line, p + 1);
        if p >= line.len() || is_py_space(line[p]) {
            continue;
        }
        // `.*?` 非贪婪：这一行里最早的 `-->`（`.` 不跨行，行内无 `\n`）。
        if (p + 1..=line.len()).any(|q| match_token(line, q, "-->").is_some()) {
            return true;
        }
    }
    false
}

// ── 扫描与改写 ───────────────────────────────────────────────────────────

/// 返回全部命中。不碰文件系统，自测直接用。
pub fn scan_text(text: &str) -> Vec<Finding> {
    let body = strip_code(text, ' ');
    let masked = strip_code(text, '\0');
    let b: Vec<char> = body.chars().collect();
    let m: Vec<char> = masked.chars().collect();
    // 两份剥离等长且换行位置一致，所以一张表同时服务 R1–R3 与 R4。
    let nl = Newlines::of(&b);
    let mut out = Vec::new();

    let mut spans = Vec::new();
    let mut i = 0usize;
    while i < b.len() {
        match standard_no_at(&b, i) {
            Some(end) => {
                spans.push((i, end));
                i = end;
            }
            None => i += 1,
        }
    }

    let mut i = 0usize;
    while i < b.len() {
        match big_number_at(&b, i) {
            Some(end) => {
                if !spans.iter().any(|(s, e)| *s <= i && i < *e) {
                    let frag: String = b[i..end].iter().collect();
                    let (line, col) = nl.line_col(i);
                    out.push(Finding {
                        line,
                        col,
                        rule: "R1",
                        hint: thousands(&frag),
                        frag,
                    });
                }
                i = end;
            }
            None => i += 1,
        }
    }

    let mut i = 0usize;
    while i < b.len() {
        match unit_tight_at(&b, i) {
            Some((end, unit)) => {
                let (line, col) = nl.line_col(i);
                out.push(Finding {
                    line,
                    col,
                    rule: "R2",
                    frag: unit.to_string(),
                    hint: format!("数字与 {unit} 之间空一格"),
                });
                i = end;
            }
            None => i += 1,
        }
    }

    for scan in 0..2 {
        let mut i = 0usize;
        while i < b.len() {
            let hit = if scan == 0 {
                half_punct_at(&b, i).map(|(end, p)| (end, p.to_string(), "换成全角".to_string()))
            } else {
                half_close_at(&b, i).map(|end| (end, ")".to_string(), "换成全角）".to_string()))
            };
            match hit {
                Some((end, frag, hint)) => {
                    // 列号指向**标点本身**（匹配从汉字开始），修的时候正好替换它。
                    let (line, col) = nl.line_col(i + 1);
                    out.push(Finding {
                        line,
                        col,
                        rule: "R3",
                        frag,
                        hint,
                    });
                    i = end;
                }
                None => i += 1,
            }
        }
    }

    let mut i = 0usize;
    while i < m.len() {
        match cjk_space_at(&m, i) {
            Some((end, gaps)) => {
                // 列号指向**空格**本身，frag 是汉字间那串空格，修的时候正好整段删掉。
                let (line, col) = nl.line_col(i + 1);
                out.push(Finding {
                    line,
                    col,
                    rule: "R4",
                    frag: gaps,
                    hint: "删掉空格".to_string(),
                });
                i = end;
            }
            None => i += 1,
        }
    }

    // 行内豁免最后过一遍，只免掉它所在的那一行。行号用 `splitlines()` 的口径，
    // 与报错行号**不是同一套**（模块头第 3 条）。
    let ignored: BTreeSet<usize> = py_splitlines(&body)
        .iter()
        .enumerate()
        .filter(|(_, line)| style_ignore_in_line(&line.chars().collect::<Vec<char>>()))
        .map(|(n, _)| n + 1)
        .collect();
    if !ignored.is_empty() {
        out.retain(|f| !ignored.contains(&f.line));
    }

    out.sort();
    out
}

/// 按四条规则改写一份文档，返回（新文本, 改动处数）。
///
/// 只改**能证明无歧义**的地方：R2 在数字与单位之间插一个空格；R1 只重写纯计数
/// 字面量（ID / 哈希 / 代码已被 `strip_code` 排除）；R3 只换汉字后面那一个标点；
/// R4 只删两个汉字之间的空格。从后往前改，前面的坐标才不会因为长度变化而失效。
pub fn fix_text(text: &str) -> (String, usize) {
    let findings = scan_text(text);
    let mut chs: Vec<char> = text.chars().collect();
    // 命中的行号列号来自等长剥离的那一份，换行位置与原文一致，所以表建在原文上。
    let nl = Newlines::of(&chs);
    let mut order: Vec<&Finding> = findings.iter().collect();
    // 稳定降序，对齐 python 的 `sorted(..., reverse=True)`。
    order.sort_by_key(|f| (std::cmp::Reverse(f.line), std::cmp::Reverse(f.col)));
    let mut changed = 0usize;
    for f in order {
        let index = nl.index_of(f.line, f.col);
        match f.rule {
            "R1" => {
                let new = thousands(&f.frag);
                let n = f.frag.chars().count();
                chs.splice(index..index + n, new.chars());
            }
            "R2" => chs.insert(index, ' '),
            "R3" => {
                if let Some(c) = f.frag.chars().next() {
                    chs[index] = wide_of(c);
                }
            }
            _ => {
                let n = f.frag.chars().count();
                chs.drain(index..index + n);
            }
        }
        changed += 1;
    }
    (chs.into_iter().collect(), changed)
}

// ── python repr（对账用：两边 selftest 的失败输出必须逐字相同） ───────────

/// `str.isprintable()`：Cc/Cf/Cs/Co/Cn 与 Zl/Zp 不可打印，Zs 里只有空格可打印。
fn is_py_printable(c: char) -> bool {
    match category_abbr(c) {
        "Cc" | "Cf" | "Cs" | "Co" | "Cn" | "Zl" | "Zp" => false,
        "Zs" => c == ' ',
        _ => true,
    }
}

/// `repr(s)`。引号选择照 CPython：含单引号且不含双引号时用双引号。
fn py_repr(s: &str) -> String {
    let quote = if s.contains('\'') && !s.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::with_capacity(s.len() + 2);
    out.push(quote);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if is_py_printable(c) => out.push(c),
            c => {
                let cp = c as u32;
                if cp <= 0xff {
                    out.push_str(&format!("\\x{cp:02x}"));
                } else if cp <= 0xffff {
                    out.push_str(&format!("\\u{cp:04x}"));
                } else {
                    out.push_str(&format!("\\U{cp:08x}"));
                }
            }
        }
    }
    out.push(quote);
    out
}

fn py_repr_list(items: &[String]) -> String {
    let body: Vec<String> = items.iter().map(|s| py_repr(s)).collect();
    format!("[{}]", body.join(", "))
}

fn py_repr_findings(fs: &[Finding]) -> String {
    let body: Vec<String> = fs
        .iter()
        .map(|f| {
            format!(
                "({}, {}, {}, {}, {})",
                f.line,
                f.col,
                py_repr(f.rule),
                py_repr(&f.frag),
                py_repr(&f.hint)
            )
        })
        .collect();
    format!("[{}]", body.join(", "))
}

// ── 文档清单 ─────────────────────────────────────────────────────────────

/// `sorted((ROOT/"docs").glob("*.md")) + [ROOT/"README.md"]`。
///
/// glob 不递归、也不匹配以 `.` 开头的名字——`read_dir` 同样只读一层，但隐藏文件那条
/// 要自己判。
fn docs_of(root: &Path) -> Vec<PathBuf> {
    let mut docs = Vec::new();
    if let Ok(rd) = std::fs::read_dir(root.join("docs")) {
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.ends_with(".md") && !name.starts_with('.') {
                docs.push(entry.path());
            }
        }
    }
    // 按完整路径的字节序排；UTF-8 的字节序与码点序一致，与 python 的 `sorted()` 同序。
    docs.sort();
    docs.push(root.join("README.md"));
    docs
}

fn rel_of(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

// ── 自测 ─────────────────────────────────────────────────────────────────

struct Case {
    title: &'static str,
    body: String,
    want: Vec<&'static str>,
    /// got 是完整 findings 列表（python 那条直接传 `scan_text(...)`）。
    full: bool,
    /// got 要按字符串排序（python 那条用了 `sorted(...)`）。
    sorted: bool,
}

fn three_cases() -> Vec<Case> {
    let good = "仓库里 24,322 条，8.7 MB，389 个数据集（含 500 份证据），91.2% 有样例。\n\
                `cargo build --release` 与 `S330000TAB0220210528000532` 里的数字不算计数。\n\
                提交 f1a9c3e 改了 web/data.json，端口 8080。\n";
    let bad_big = "总共 24322 条数据。\n";
    let bad_unit = "包体积 8.7MB，耗时 1200ms。\n";
    let bad_punct = "他说:这样不对,下次改;另(见下)。\n";
    vec![
        Case {
            title: "正例：三千分位、单位带空格、全角标点都不报",
            body: good.to_string(),
            want: vec![],
            full: true,
            sorted: false,
        },
        Case {
            title: "R1：五位以上没分组",
            body: bad_big.to_string(),
            want: vec!["24322"],
            full: false,
            sorted: false,
        },
        Case {
            title: "R1：四位数不要求分组",
            body: "共 1234 条。\n".to_string(),
            want: vec![],
            full: false,
            sorted: false,
        },
        Case {
            title: "R1：标准号里的数字放过（写年份与写条款号两种）",
            body: "对齐 GB/T 36344-2018 六维；条款 GB/T 36344 03 是空白；日期按 ISO 8601。\n"
                .to_string(),
            want: vec![],
            full: false,
            sorted: false,
        },
        Case {
            title: "R1：但紧挨着标准号的普通计数照样报",
            body: "本次 36344 条。\n".to_string(),
            want: vec!["36344"],
            full: false,
            sorted: false,
        },
        Case {
            title: "R2：数字紧跟英文单位（两处）",
            body: bad_unit.to_string(),
            want: vec!["MB", "ms"],
            full: false,
            sorted: true,
        },
        Case {
            title: "R2：百分比紧跟不报",
            body: "覆盖率 81.53%。\n".to_string(),
            want: vec![],
            full: false,
            sorted: false,
        },
        Case {
            title: "R3：汉字后的半角冒号/逗号/分号/左右括号各报一次",
            body: bad_punct.to_string(),
            // python 写的是 `sorted([":", ",", ";", "(", ")"])`，码点序是 ( ) , : ;
            want: vec!["(", ")", ",", ":", ";"],
            full: false,
            sorted: true,
        },
        Case {
            title: "R4：汉字间夹空格（单空格与多空格各报一次，frag 就是那串空格）",
            body: "集中在 一起；每项标  真实抓取。\n".to_string(),
            want: vec![" ", "  "],
            full: false,
            sorted: false,
        },
        Case {
            title: "正例：行内代码两侧的空格不算字间空格",
            body: "用 `checked` 判断，汉字`code`汉字不算。\n".to_string(),
            want: vec![],
            full: false,
            sorted: false,
        },
        Case {
            title: "正例：汉字与数字/英文之间的空格是中文排版正确写法，不报",
            body: "共 640 组输入，对齐 GB/T 36344 六维。\n".to_string(),
            want: vec![],
            full: false,
            sorted: false,
        },
        Case {
            title: "正例：代码块里的半角标点与裸数字放过",
            body: "```bash\necho 24322; ls\n```\n".to_string(),
            want: vec![],
            full: false,
            sorted: false,
        },
        Case {
            title: "正例：行内代码里的参数与数字放过",
            body: "跑 `assay check --limit 500` 即可。\n".to_string(),
            want: vec![],
            full: false,
            sorted: false,
        },
        Case {
            title: "正例：style-ignore 只免掉本行，下一行照旧报",
            body: "端口 50218 不通<!-- style-ignore: 端口号是标识符 -->\n共 24322 条。\n"
                .to_string(),
            want: vec!["24322"],
            full: false,
            sorted: false,
        },
    ]
}

/// 四条规则各抓一条，几种合法写法各放过一条。
fn selftest() -> u8 {
    let cases = three_cases();
    let mut failed = 0usize;
    for c in &cases {
        let findings = scan_text(&c.body);
        let mut frags: Vec<String> = findings.iter().map(|f| f.frag.clone()).collect();
        if c.sorted {
            frags.sort();
        }
        let want: Vec<String> = c.want.iter().map(|s| s.to_string()).collect();
        let ok = if c.full {
            findings.is_empty() && want.is_empty()
        } else {
            frags == want
        };
        if ok {
            println!("  ✓ {}", c.title);
        } else {
            failed += 1;
            let got_repr = if c.full {
                py_repr_findings(&findings)
            } else {
                py_repr_list(&frags)
            };
            println!(
                "  ✗ {}\n      期望 {}\n      实际 {}",
                c.title,
                py_repr_list(&want),
                got_repr
            );
        }
    }
    if failed > 0 {
        println!("自测失败：{failed} 条不对");
        return 1;
    }
    println!(
        "自测通过：{} 条，四条规则抓得住，代码与 ID 不误伤。",
        cases.len()
    );
    0
}

// ── --facts ──────────────────────────────────────────────────────────────

/// 逐文档的剥离哈希 + 四条规则观测量。真实树零命中时，只有这张表能证明两侧
/// 「看的是同一批文件、剥出的是同一份文本」。
fn facts(root: &Path, docs: &[PathBuf]) -> u8 {
    println!("# docs {}", docs.len());
    // 与 `links.rs` 同一行格式：crate 编进去的是 Unicode 16.0.0，python 侧随解释器变，
    // 对账时这一行单独核对「版本确实被打印」。
    let (major, minor, micro) = UNICODE_VERSION;
    println!("UNICODE\t{major}.{minor}.{micro}");
    for path in docs {
        let text = match py_read_text(path) {
            Ok(t) => t,
            Err(err) => {
                eprintln!("读不到 {}：{err}", path.display());
                return 2;
            }
        };
        let findings = scan_text(&text);
        let count = |rule: &str| findings.iter().filter(|f| f.rule == rule).count();
        println!(
            "{}\t{}\tR1={}\tR2={}\tR3={}\tR4={}",
            rel_of(root, path),
            sha16(&strip_code(&text, ' ')),
            count("R1"),
            count("R2"),
            count("R3"),
            count("R4")
        );
    }
    0
}

// ── CLI ──────────────────────────────────────────────────────────────────

pub fn cli(argv: &[String]) -> u8 {
    let parsed = match crate::parse(argv, &["root"], &["selftest", "list", "fix", "facts"]) {
        Ok(p) => p,
        Err(err) => {
            eprintln!(
                "{err}\n  assay-gates check-style [--root <仓库根>] [--list] [--fix] \
                 [--selftest] [--facts]"
            );
            return 2;
        }
    };
    if parsed.has("selftest") {
        return selftest();
    }
    let root = crate::flag_path(&parsed, "root")
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let docs = docs_of(&root);
    let missing: Vec<&PathBuf> = docs.iter().filter(|p| !p.exists()).collect();
    if !missing.is_empty() {
        for p in &missing {
            eprintln!("缺少文档：{}", p.display());
        }
        return 2;
    }
    if parsed.has("facts") {
        return facts(&root, &docs);
    }

    if parsed.has("fix") {
        let mut touched = 0usize;
        for path in &docs {
            let text = match py_read_text(path) {
                Ok(t) => t,
                Err(err) => {
                    eprintln!("读不到 {}：{err}", path.display());
                    return 2;
                }
            };
            let (new, changed) = fix_text(&text);
            if changed > 0 {
                if let Err(err) = std::fs::write(path, new) {
                    eprintln!("写不回 {}：{err}", path.display());
                    return 2;
                }
                println!("  改了 {}：{changed} 处", rel_of(&root, path));
                touched += changed;
            }
        }
        println!("自动改写 {touched} 处；剩下的（如果有）需要人看");
    }

    let list = parsed.has("list");
    let mut per_rule = [0usize; 4];
    let mut total = 0usize;
    let mut files_hit = 0usize;
    for path in &docs {
        let text = match py_read_text(path) {
            Ok(t) => t,
            Err(err) => {
                eprintln!("读不到 {}：{err}", path.display());
                return 2;
            }
        };
        let findings = scan_text(&text);
        if findings.is_empty() {
            continue;
        }
        files_hit += 1;
        let rel = rel_of(&root, path);
        if list {
            let parts: Vec<String> = RULES
                .iter()
                .map(|rule| {
                    let n = findings.iter().filter(|f| f.rule == *rule).count();
                    format!("{rule}{n}")
                })
                .collect();
            println!("{rel}: {} 处（{}）", findings.len(), parts.join("/"));
        }
        for f in &findings {
            if let Some(slot) = RULES.iter().position(|r| *r == f.rule) {
                per_rule[slot] += 1;
            }
            total += 1;
            if !list {
                println!(
                    "{rel}:{}:{}  {}  {} → {}",
                    f.line,
                    f.col,
                    f.rule,
                    py_repr(&f.frag),
                    f.hint
                );
            }
        }
    }
    println!(
        "共查 {} 份文档，命中 {files_hit} 份 / {total} 处\
         （R1 千分位 {}、R2 单位 {}、R3 标点 {}、R4 字间空格 {}）",
        docs.len(),
        per_rule[0],
        per_rule[1],
        per_rule[2],
        per_rule[3]
    );
    if total > 0 {
        1
    } else {
        0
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
            "check-style 的 14 组样本必须全过：有一组不按预期红/绿，\
             说明这条门禁的约束力只是看起来在"
        );
    }

    #[test]
    fn the_real_docs_are_clean() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let docs = docs_of(&root);
        assert!(docs.len() > 1, "文档清单不该是空的：{docs:?}");
        for path in &docs {
            let text = py_read_text(path).expect("文档应可读");
            let findings = scan_text(&text);
            assert!(
                findings.is_empty(),
                "{} 有 {} 处违规：{:?}",
                rel_of(&root, path),
                findings.len(),
                findings.iter().take(5).collect::<Vec<_>>()
            );
        }
    }

    /// `\d` 认整个 Nd 类：收窄成 ASCII 会让这条从红变绿（假绿方向）。
    #[test]
    fn fullwidth_and_mixed_nd_digits_still_count() {
        let frags: Vec<String> = scan_text("共 ５５５５５ 条。\n")
            .iter()
            .map(|f| f.frag.clone())
            .collect();
        assert_eq!(frags, vec!["５５５５５".to_string()]);
        let mixed: Vec<String> = scan_text("共 １2３4５ 条。\n")
            .iter()
            .map(|f| f.frag.clone())
            .collect();
        assert_eq!(mixed, vec!["１2３4５".to_string()]);
        // 千分位建议按 Nd 数值算，不是按码点算。
        assert_eq!(thousands("５５５５５"), "55,555");
        assert_eq!(thousands("00123"), "123");
        assert_eq!(thousands("00000"), "0");
    }

    /// `\w` 认汉字：汉字后面的 GB 没有词边界，标准号不成立，编号退回普通计数。
    #[test]
    fn word_boundary_follows_han() {
        let hits = scan_text("对齐 中GB 36344 六维。\n");
        assert_eq!(
            hits.iter().filter(|f| f.rule == "R1").count(),
            1,
            "汉字让标准号识别失败，36344 就该当普通计数报：{hits:?}"
        );
        // 前面是空格时 GB 有词边界，标准号成立，编号不报。
        let clean = scan_text("对齐 GB 36344 六维。\n");
        assert!(
            clean.iter().all(|f| f.rule != "R1"),
            "标准号里的编号不该报：{clean:?}"
        );
        // 普通计数照样报。
        assert_eq!(scan_text("本次 36344 条。\n").len(), 1);
    }

    /// 两套「行」口径：报错只数 `\n`，豁免用 splitlines。含 `\f` 时豁免不掉。
    #[test]
    fn ignore_uses_splitlines_while_findings_count_only_newline() {
        let text = "共 24322 条。\u{c}共 24322 条。<!-- style-ignore: x -->\n";
        let findings = scan_text(text);
        assert_eq!(
            findings.len(),
            2,
            "两条都在第 1 行，都不该被豁免：{findings:?}"
        );
        assert!(findings.iter().all(|f| f.line == 1));
    }

    /// 列号是字符列，`--fix` 才能照着它改对位置。
    #[test]
    fn columns_are_character_columns() {
        let findings = scan_text("汉字汉字 24322 条\n");
        assert_eq!((findings[0].line, findings[0].col), (1, 6));
        let (new, changed) = fix_text("汉字汉字 24322 条\n");
        assert_eq!(new, "汉字汉字 24,322 条\n");
        assert_eq!(changed, 1);
    }

    #[test]
    fn fix_rewrites_only_the_unambiguous_parts() {
        assert_eq!(fix_text("总共 24322 条。\n").0, "总共 24,322 条。\n");
        assert_eq!(fix_text("包体积 8.7MB。\n").0, "包体积 8.7 MB。\n");
        assert_eq!(fix_text("他说:这样。\n").0, "他说：这样。\n");
        assert_eq!(fix_text("集中 在 一起。\n").0, "集中在 一起。\n");
        // 标准号不动：改成 36,344-2018 会造出一个不存在的标准号。
        assert_eq!(fix_text("GB/T 36344 六维。\n").1, 0);
        assert_eq!(fix_text("共 1234 条。\n").1, 0);
    }

    #[test]
    fn units_match_longest_first() {
        let frags: Vec<String> = scan_text("耗时 1200ms，体积 8.7MB，窗口 5s，页 5KB。\n")
            .iter()
            .map(|f| f.frag.clone())
            .collect();
        assert_eq!(frags, vec!["ms", "MB", "s", "KB"]);
    }

    #[test]
    fn strip_code_keeps_length_and_columns() {
        for text in [
            "用 `checked` 判断\n",
            "汉字`code`汉字\n",
            "a`b`c`d\n",
            "```\n`x` 24322\n```\n",
        ] {
            let body = strip_code(text, ' ');
            assert_eq!(
                body.chars().count(),
                text.chars().count(),
                "剥离必须等长，否则行号列号全错：{text:?}"
            );
        }
        // R4 那一遍用哨兵抹，行内代码两侧不会伪装成字间空格。
        assert!(scan_text("用 `checked` 判断，汉字`code`汉字不算。\n").is_empty());
    }

    #[test]
    fn repr_matches_python() {
        assert_eq!(py_repr("24322"), "'24322'");
        assert_eq!(py_repr(" "), "' '");
        assert_eq!(py_repr("  "), "'  '");
        assert_eq!(py_repr("a'b"), "\"a'b\"");
        assert_eq!(py_repr("a\nb"), "'a\\nb'");
        assert_eq!(py_repr_list(&[]), "[]");
        assert_eq!(
            py_repr_list(&["MB".to_string(), "ms".to_string()]),
            "['MB', 'ms']"
        );
    }
}
