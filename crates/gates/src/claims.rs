//! 提交材料的数字核对：每个数字都要说清「从哪来」，能机核的就当场核。
//!
//! 迁自 `scripts/check-claims.py`（523 行）。`docs/SUBMISSION.md` 里的数字是名誉：抄错一个，
//! 整份材料就失信——读者没法只怀疑一个数，他会怀疑全部。规则三条都可机器判：值得核的数字
//! 后面必须跟一条 `<!--claim: 来源-->` / `<!--claim-manual: 出处-->` / `<!--claim-skip: 理由-->`
//! 标注；能机核的当场从产物里重算并比对；来源必须随仓库走。移植方法见 D133，本批的
//! 「JSON 怎么读」口径见 D139（`json_min.rs` 是本批新增的唯一一件，gates 的依赖表**没动**）。
//!
//! ## 真实树上死掉的三条路（所以判据的证据只能来自合成样本）
//!
//! 实测当前仓库：`docs/SUBMISSION.md` 174 行 / 7,780 字，剥离后 **46** 个数字令牌
//! （34 需交代、5 年份、7 豁免），**30** 条标注（机核 21 / 一次性 3 / 非我方 6），退 0。
//! 而下面三条语法在真实树上一次都不跑：
//!
//! 1. `path#theorems` 的**顶层是数组**语义（`sum(int(x["cols"]))`）。被引用的是
//!    `docs/ARTIFACT_FACTS.json#theorems`，顶层是对象 → 走普通字段那条；`web/proofs.json`
//!    根本不存在（实测）。所以那条特例分支由自测钉住，「真实树绿」证明不了它。
//! 2. `f"{v:g}"` 那条打印。21 条机核引用取到的值**全是整数**（实测三份产物的每个被引字段），
//!    `is_integer()` 恒真 → 永远走千分位分支。`%g` 与它的 ties-to-even 舍入只能靠合成样本。
//! 3. `\d` 的 Unicode Nd 分支：正文里没有任何一个非 ASCII 数字（实测 0 个）。
//!
//! 和 D135 的锚点层同一个形状：这三条写错了不会让 `just check-claims` 变红，所以
//! `check-claims-selftest` 不是凑数——它是这三条路唯一的现场证据。
//!
//! ## 四处必须照搬、不许「顺手写对」
//!
//! 1. **同一个数在两条路上打印不同**：单值走 `f"{int(v):,}"`（带千分位），比值走
//!    `f"{a}/{b}"`（**不带**）。所以 `24,397 / 24,397` 的期望串是 `24397/24397`。
//!    给它「统一加个千分位更整齐」会直接把 21 条机核里的 5 条比值判红。
//! 2. **覆盖判定是两个区间集合**，不是一个：标注自己交代过的数用 `covered`，标注体内写的
//!    理由文字用 `marker_spans`。真实树上第 73 行那条 `claim-manual` 的理由里正好有
//!    三个数（`23,897`、两个 `100`），少用后一个集合就会把理由里的数字判成没交代。
//! 3. **`(.+?)` 不跨 `\n`，而它两侧的 `\s*` 跨**：`<!--claim: a\n-->` 匹配，
//!    `<!--claim: a\nb-->` 不匹配（于是那个数字变成没标注）。这是 python `str` 模式 `.`
//!    的默认语义，不是 bug；「修成允许换行」会让一批排版塌掉的标注悄悄生效。
//! 4. **`strip_code` 按 `splitlines(keepends=True)` 逐行，行号却按 `\n` 数**。含 `\f` 的
//!    文档里这两套「行」不是同一套：`\f` 会被当成行尾并连同它自己一起换成空格，而行号
//!    不往前移。照搬（见 [`strip_code`]），对账样本里专门放一棵含 `\f` 与 `\u2028` 的。
//!
//! ## 与基准的已知字符属性差
//!
//! `is_ignored` 里 `SHA-256` 那条用到 python 的 `str.isalpha()`。这里用
//! [`crate::links::category_abbr`] 的首字母 ∈ L 判，与 D135 一样**不带覆盖段**：
//! crate 表（16.0.0）比基准（17.0.0）少认的那批新码点在此处会判成「不是字母」，
//! 于是那个数字**不**被豁免 → 要求标注 → 方向是**红**，与 D133 的 `\d` 同一条立场。
//! 真实树上四条命中全是 `SHA-256`（实测 4 处），ASCII 字母在两张表里都是 Lu，零影响。

use std::path::{Path, PathBuf};

use crate::json_min::{self, fixed_half_even, group_thousands, percent_g, Json};
use crate::pyscan::{is_py_digit, is_py_space, py_read_text, py_splitlines_keepends, py_strip};
use crate::strip::{find_seq, match_token, sha16, skip_spaces, starts_with};

/// 只核这一份文档（python 侧的 `DOC` 常量）。
const DOC: &str = "docs/SUBMISSION.md";

/// 「万/亿」量级的两个单位，对应 `TOKEN` 里 `\d+(?:\.\d+)?\s*[万亿]` 那条候选。
/// 拆成常量是为了让 `alt_wan` 里能直接比对（同一个判据写在中文字面量上容易看漏）。
const WAN: char = '万';
const YI: char = '亿';

// ── 文本层：剥离与令牌 ──────────────────────────────────────────────────

/// 抹掉代码块与行内代码，**等长**（空白替换，行号列号都不动）。
///
/// 逐行处理，行的边界取 `splitlines(keepends=True)` 那一套（比「按 `\n` 切」宽，见模块头第 4 条）。
/// 围栏行与围栏内的行整行变空格——`raw.rstrip("\n")` 的长度换成空格，尾部那个 `\n` 原样留着；
/// 所以行尾若是 `\f` 而不是 `\n`，`\f` 自己也会被换成空格（python 就是这么打的）。
fn strip_code(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_fence = false;
    for raw in py_splitlines_keepends(text) {
        let chars: Vec<char> = raw.chars().collect();
        let head = skip_spaces(&chars, 0);
        let is_fence_line = starts_with(&chars[head..], "```");
        if is_fence_line {
            in_fence = !in_fence;
        }
        if is_fence_line || in_fence {
            let keep = raw.ends_with('\n');
            let body_len = chars.len() - usize::from(keep);
            for _ in 0..body_len {
                out.push(' ');
            }
            if keep {
                out.push('\n');
            }
            continue;
        }
        out.push_str(&strip_inline_code(raw));
    }
    out
}

/// `` re.sub(r"`[^`\n]*`", 等长空格, raw) ``。
///
/// 与 `links.rs` 的 [`crate::links::strip_inline_code`] **不是同一条规则**：那条是 CommonMark 的
/// `` (`+)(.+?)\1 ``（定界符可长可短、要反向引用），这条是「一个反引号 + 任意个非反引号非换行
/// + 一个反引号」。合用一条会让 `` ``a`` `` 从「吃中间两个」变成「吃整段」，判据当场换结论。
fn strip_inline_code(raw: &str) -> String {
    let chars: Vec<char> = raw.chars().collect();
    let mut out = chars.clone();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '`' {
            if let Some(end) = inline_code_end(&chars, i) {
                for slot in out.iter_mut().take(end).skip(i) {
                    *slot = ' ';
                }
                i = end;
                continue;
            }
        }
        i += 1;
    }
    out.into_iter().collect()
}

/// 从 `at`（必须是反引号）起的一次 `` `[^`\n]*` `` 匹配：返回结束下标（不含）。
fn inline_code_end(line: &[char], at: usize) -> Option<usize> {
    let mut j = at + 1;
    while j < line.len() {
        match line[j] {
            '`' => return Some(j + 1),
            '\n' => return None,
            _ => j += 1,
        }
    }
    None
}

/// 一个「值得核」的令牌：`(start, end)`，码点下标。
///
/// `TOKEN` 是五路 alternation，**顺序就是语义**：同一位置先认更具体的写法——`500/500` 是比值
/// 而不是两个计数，`81.5%` 是百分数而不是 `5`。换序会让 `--list` 的行与 `covered` 区间一起变。
fn scan_tokens(body: &[char]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < body.len() {
        let len = match token_at(body, i) {
            Some(n) => n,
            None => {
                i += 1;
                continue;
            }
        };
        out.push((i, i + len));
        i += len;
    }
    out
}

fn token_at(body: &[char], at: usize) -> Option<usize> {
    for alt in [
        alt_percent as fn(&[char], usize) -> Option<usize>,
        alt_ratio,
        alt_wan,
        alt_grouped,
        alt_bare,
    ] {
        if let Some(n) = alt(body, at) {
            return Some(n);
        }
    }
    None
}

fn digit_at(body: &[char], i: usize) -> bool {
    body.get(i).is_some_and(|c| is_py_digit(*c))
}

/// `\d+` 的最长串末尾下标；至少一个数字，否则 `None`。
fn digits_end(body: &[char], at: usize, min: usize) -> Option<usize> {
    let mut i = at;
    while digit_at(body, i) {
        i += 1;
    }
    if i >= at + min {
        Some(i)
    } else {
        None
    }
}

/// `[\d,]*` 的最长串末尾下标（可以零个）。
fn digits_commas_end(body: &[char], at: usize) -> usize {
    let mut i = at;
    while body.get(i).is_some_and(|c| is_py_digit(*c) || *c == ',') {
        i += 1;
    }
    i
}

/// `\d+(?:\.\d+)?%`。
///
/// 无需回溯：`\d+` 取最长后，缩短一位会让下一位变成数字，而 `%` 与 `.` 都不是数字。
fn alt_percent(body: &[char], at: usize) -> Option<usize> {
    let mut i = digits_end(body, at, 1)?;
    if body.get(i) == Some(&'.') {
        let after = digits_end(body, i + 1, 1)?;
        i = after;
    }
    (body.get(i) == Some(&'%')).then_some(i + 1 - at)
}

/// `\d[\d,]*\s*/\s*\d[\d,]*`。
fn alt_ratio(body: &[char], at: usize) -> Option<usize> {
    if !digit_at(body, at) {
        return None;
    }
    let left = digits_commas_end(body, at + 1);
    let slash = skip_spaces(body, left);
    if body.get(slash) != Some(&'/') {
        return None;
    }
    let right = skip_spaces(body, slash + 1);
    if !digit_at(body, right) {
        return None;
    }
    Some(digits_commas_end(body, right + 1) - at)
}

/// `\d+(?:\.\d+)?\s*[万亿]`（`\s` 含换行，所以 `2.26\n亿` 也是一个令牌）。
fn alt_wan(body: &[char], at: usize) -> Option<usize> {
    let mut i = digits_end(body, at, 1)?;
    if body.get(i) == Some(&'.') {
        let after = digits_end(body, i + 1, 1)?;
        i = after;
    }
    let after_ws = skip_spaces(body, i);
    matches!(body.get(after_ws), Some(c) if *c == WAN || *c == YI).then_some(after_ws + 1 - at)
}

/// `\d{1,3}(?:,\d{3})+`。
///
/// 头段无需回溯：python 会先试三位、失败则退回两位再试，但**退回去永远救不回来**——
/// 短取一位的话，后面紧跟着的是数字而不是逗号。所以只按最长的那段数字试。
///
/// 组段反而**必须**允许后面还有数字：`\d{3}` 吃三位就收口，不要求后面是边界。
/// `12,3456` 在 python 里命中的是 `12,345`（第四个 `6` 留在外面），把它当成「必须恰好三位」
/// 会让整条分组候选作废、退到 `\d{3,}` 去数 `3456`——同一个数字变成两个不同的令牌，
/// `--list` 的行和 `covered` 区间一起错位。`token_alternation_is_measured_not_guessed` 钉这条。
fn alt_grouped(body: &[char], at: usize) -> Option<usize> {
    let run = digits_end(body, at, 1)? - at;
    let mut i = at + run.min(3);
    let mut hits = 0usize;
    while body.get(i) == Some(&',') && digits_end(body, i + 1, 3).is_some_and(|e| e >= i + 4) {
        i += 4;
        hits += 1;
    }
    (hits > 0).then_some(i - at)
}

/// `\d{3,}`。
fn alt_bare(body: &[char], at: usize) -> Option<usize> {
    digits_end(body, at, 3).map(|e| e - at)
}

/// `1900–2099` 的四位数、且后面不是数字 → 年份，不要求交代。
///
/// 代价与原脚本一致：「2,026 条」这种四位数计数会被放过。
fn is_year(body: &[char], start: usize, end: usize) -> bool {
    if end - start != 4 || !body[start..end].iter().all(|c| is_py_digit(*c)) {
        return false;
    }
    let n: i32 = body[start..end]
        .iter()
        .collect::<String>()
        .parse()
        .unwrap_or(0);
    if !(1900..=2099).contains(&n) {
        return false;
    }
    // python 是 `not nxt.isdigit()`；非 ASCII Nd 的处理见模块头最后一段。
    !body.get(end).is_some_and(|c| is_py_digit(*c))
}

/// `https?://[^\s)>\]]+` 的全部区间（finditer 的不重叠语义：跳过整段命中）。
fn url_spans(body: &[char]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while let Some(s) = find_seq(body, "http", i) {
        let mut j = s + 4;
        if body.get(j) == Some(&'s') {
            j += 1;
        }
        let Some(mut k) = match_token(body, j, "://") else {
            i = s + 4;
            continue;
        };
        while k < body.len()
            && !is_py_space(body[k])
            && body[k] != ')'
            && body[k] != '>'
            && body[k] != ']'
        {
            k += 1;
        }
        out.push((s, k));
        i = k;
    }
    out
}

/// 明显不是「我们的数字」的三种：URL 里的、`SHA-256` 这类标识符尾巴、`12/04` 这类月/日。
fn is_ignored(body: &[char], start: usize, end: usize, urls: &[(usize, usize)]) -> bool {
    if urls.iter().any(|&(s, e)| s <= start && end <= e) {
        return true;
    }
    if start >= 2 && body[start - 1] == '-' && py_isalpha(body[start - 2]) {
        return true;
    }
    date_ratio(&body[start..end])
}

/// python `str.isalpha()` 的口径：类别首字母 ∈ L，**不带** D135 那两张覆盖段（少了只会更红）。
fn py_isalpha(c: char) -> bool {
    crate::links::category_abbr(c).starts_with('L')
}

/// `\d{1,2}/0\d` 的 `fullmatch`。
fn date_ratio(tok: &[char]) -> bool {
    let n = tok.len();
    if n != 4 && n != 5 {
        return false;
    }
    let cut = n - 3;
    tok[..cut].iter().all(|c| is_py_digit(*c))
        && tok[cut] == '/'
        && tok[cut + 1] == '0'
        && is_py_digit(tok[cut + 2])
}

// ── 标注 ────────────────────────────────────────────────────────────────

/// `<!--\s*claim(-manual|-skip)?\s*:\s*(.+?)\s*-->` 的一次匹配结果。
struct Mark {
    start: usize,
    end: usize,
    kind: &'static str,
    arg: String,
}

/// 全量扫标注。扫的是**剥离后**的正文，所以写在行内代码里的语法示例不会被当成标注。
fn markers(body: &[char]) -> Vec<Mark> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while let Some(s) = find_seq(body, "<!--", i) {
        match mark_at(body, s) {
            Some(m) => {
                i = m.end;
                out.push(m);
            }
            None => i = s + 4,
        }
    }
    out
}

fn mark_at(body: &[char], at: usize) -> Option<Mark> {
    let mut j = skip_spaces(body, at + 4);
    j = match_token(body, j, "claim")?;
    let mut kind = "claim";
    if let Some(k) = match_token(body, j, "-manual") {
        j = k;
        kind = "manual";
    } else if let Some(k) = match_token(body, j, "-skip") {
        j = k;
        kind = "skip";
    }
    j = skip_spaces(body, j);
    j = match_token(body, j, ":")?;
    j = skip_spaces(body, j);
    // `(.+?)\s*-->`：内容取最短，且**不跨 `\n`**；候选每扩一格就试一次尾部。
    let mut k = j;
    while k < body.len() && body[k] != '\n' {
        let after_ws = skip_spaces(body, k + 1);
        if let Some(end) = match_token(body, after_ws, "-->") {
            let arg: String = body[j..=k].iter().collect();
            return Some(Mark {
                start: at,
                end,
                kind,
                arg: py_strip(&arg).to_string(),
            });
        }
        k += 1;
    }
    None
}

/// 标注指向的令牌 = 同一行里、标注左边**最后一条**数字。
///
/// 不要求紧贴（`24,322 个数据集<!--claim…-->` 也认），但必须是最近的——一条标注只交代一个数。
/// 隔了行不算：跨行「最近」会随排版漂移，锚点就不实了。这里的「行」是**按 `\n` 找**的
/// （`body.rfind("\n", 0, end)`），与 `strip_code` 那套 splitlines 边界又不是一套，见模块头。
fn tail_token(body: &[char], at: usize) -> Option<(usize, String)> {
    let line_start = match (0..at).rev().find(|&i| body[i] == '\n') {
        Some(i) => i + 1,
        None => 0,
    };
    let prefix = &body[line_start..at];
    let urls = url_spans(prefix);
    let mut found = None;
    for (s, e) in scan_tokens(prefix) {
        if is_year(prefix, s, e) || is_ignored(prefix, s, e, &urls) {
            continue;
        }
        found = Some((s, e));
    }
    let (s, e) = found?;
    // `s`/`e` 是 **prefix 内**的下标（`scan_tokens(prefix)` 返回的就是这个坐标系），取文本必须
    // 用 `prefix[s..e]`。写成 `body[s..e]` 只有在标注位于第一行时才碰巧对得上，从第二行起会
    // 拿到剥离后的空格——`fence_form_feed` 那条样本正是靠这个错才暴露：它把标注放在围栏之后。
    Some((line_start + s, prefix[s..e].iter().collect()))
}

/// 报错里用的行号：数**剥离后**正文里的 `\n`。所以标注 / 代码块改变了行内容时，
/// 行号仍是原文的（等长替换不改 `\n`），但 `\f` 不参与计数（模块头第 4 条）。
fn line_of(body: &[char], at: usize) -> usize {
    body[..at.min(body.len())]
        .iter()
        .filter(|c| **c == '\n')
        .count()
        + 1
}

fn col_of(body: &[char], at: usize) -> usize {
    let start = match (0..at).rev().find(|&i| body[i] == '\n') {
        Some(i) => i + 1,
        None => 0,
    };
    at - start
}

// ── 引用层：五种写法，够用为止 ──────────────────────────────────────────

/// `check_doc` 必须分开的两类失败。python 侧用异常类型区分（`MissingSource` 对
/// `ValueError`），这里显式建成两个变体，因为**退出码不同**：产物不在是 2，引用写坏是 1。
/// 混成一个计数，读的人会把「本机没跑全量」当成「文档在撒谎」。
#[derive(Debug)]
enum RefFail {
    /// `MissingSource`：来源文件不在。环境问题，不进 `problems`。
    Missing(String),
    /// 写法坏了 / 字段取不到 / 值不是数字。判据失败。
    Bad(String),
}

impl From<String> for RefFail {
    /// `json_min` 的错误都是「这份 JSON 有我们没写的写法」或「这个值不是数字」，
    /// 归 `Bad`：python 在这些位置要么正常给出另一个数、要么抛 `ValueError`，两侧都退 1。
    fn from(s: String) -> Self {
        RefFail::Bad(s)
    }
}

/// `ROOT / path`，`path` 是绝对路径时整体替换（python `PurePath` 的 `/` 就是这个语义）。
fn join_root(root: &Path, path: &str) -> PathBuf {
    let p = Path::new(path);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        root.join(p)
    }
}

/// `str.partition(sep)`：`(前半, 是否命中, 后半)`。
fn partition(hay: &str, sep: char) -> (&str, bool, &str) {
    match hay.find(sep) {
        Some(i) => (&hay[..i], true, &hay[i + sep.len_utf8()..]),
        None => (hay, false, ""),
    }
}

/// `float(v) == 0` 的判据：python 写的是 `if b == 0`，而 `False == 0` 在 python 里为真。
fn py_eq_zero(v: &Json) -> bool {
    match v {
        Json::Int(0) => true,
        Json::Float(f) => *f == 0.0,
        Json::Bool(false) => true,
        _ => false,
    }
}

/// 比值算百分数时的取值：`a / b` 只接受数字。非数字在 python 里是 `TypeError`（崩、退 1），
/// 这里归 `Bad`（同样退 1，但有一行可读的话）——见模块头「三条死路」下面那段说明。
fn as_f64(v: &Json) -> Result<f64, RefFail> {
    Ok(match v {
        Json::Int(n) => *n as f64,
        Json::Float(f) => *f,
        Json::Bool(b) => i64::from(*b) as f64,
        other => {
            return Err(RefFail::Bad(format!(
                "比值算不了：拿到 {}",
                other.type_name()
            )))
        }
    })
}

/// 读一份 JSON 产物。`exists()` 先问一次，就是为了把「没产物」和「产物读不动」分开。
fn read_json_file(root: &Path, path: &str) -> Result<Json, RefFail> {
    let p = join_root(root, path);
    if !p.exists() {
        return Err(RefFail::Missing(format!("来源文件不存在：{path}")));
    }
    let text = py_read_text(&p).map_err(|e| RefFail::Missing(format!("读不了 {path}：{e}")))?;
    Ok(json_min::parse(&text)?)
}

/// `^\s*theorem\s` 的 `findall` 计数（re.M，所以 `^` **只**在 `\n` 之后成立）。
///
/// 两个必须照搬的地方：① 扫描位置单调前移、命中后从命中末尾继续 —— 逐行起点各试一次会把
/// `"foo\n\n theorem x"` 数两遍（前一个 `^` 的 `\s*` 已经跨过那个空行）；② `\s*` 能吃换行，
/// 所以缩进之前有空行的声明照样算，而 `theorem` 紧贴下一行也不算两次。
/// ③ `\s` 结尾要求 `theorem` 后面真有一个空白：文件末尾那行 `theorem`（无空格）不计。
fn count_theorems(root: &Path, path: &str) -> Result<i64, RefFail> {
    let p = join_root(root, path);
    if !p.exists() {
        return Err(RefFail::Missing(format!("来源文件不存在：{path}")));
    }
    let text = py_read_text(&p).map_err(|e| RefFail::Missing(format!("读不了 {path}：{e}")))?;
    let chars: Vec<char> = text.chars().collect();
    let mut hits = 0i64;
    let mut i = 0usize;
    while i < chars.len() {
        if crate::pyscan::is_line_start(&chars, i) {
            let j = skip_spaces(&chars, i);
            if let Some(k) = match_token(&chars, j, "theorem") {
                if chars.get(k).is_some_and(|c| is_py_space(*c)) {
                    hits += 1;
                    i = k + 1;
                    continue;
                }
            }
        }
        i += 1;
    }
    Ok(hits)
}

/// `<文件>#<数组>.<元素字段>=<值>`：数组里字段等于该值的条数（只做等值过滤）。
///
/// `item_key` 可以带点（`explain.status`），逐层下钻，中途遇到非 dict 就断。断掉的那个值
/// 若是 JSON `null`，与「字段不存在」在 python 里是同一个 `None`，同样不算命中。
fn count_where(root: &Path, r: &str) -> Result<i64, RefFail> {
    let (path, rest) = {
        let (a, _, b) = partition(r, '#');
        (a, b)
    };
    let (left, sep, want) = partition(rest, '=');
    let (array_key, _, item_key) = partition(left, '.');
    if !(sep && !array_key.is_empty() && !item_key.is_empty() && !want.is_empty()) {
        return Err(RefFail::Bad(format!(
            "where: 要写成 `<文件>#<数组>.<元素字段>=<值>`：{r}"
        )));
    }
    let cur = read_json_file(root, path)?;
    let items = if cur.is_dict() {
        cur.get(array_key)
    } else {
        None
    };
    let Some(Json::Array(items)) = items else {
        return Err(RefFail::Bad(format!("{path}#{array_key} 不是数组")));
    };
    let mut hits = 0i64;
    for item in items {
        let mut v: Option<&Json> = Some(item);
        for part in item_key.split('.') {
            v = match v {
                Some(obj) if obj.is_dict() => obj.get(part),
                _ => None,
            };
            if v.is_none() {
                break;
            }
        }
        if let Some(val) = v {
            // `str(val) == want`：复合值（list / dict）走 `py_str` 的 `Err` 分支 → 红。
            // python 会给出 `"[1, 2]"` 这样的 repr 并有机会命中，那条路我们刻意不铺。
            if val.py_str()? == want {
                hits += 1;
            }
        }
    }
    Ok(hits)
}

/// `path#dotted.key` 取值：`#len` 取数组长度，纯数字段取下标。
///
/// `#theorems` 有**两套语义**，分流条件是顶层是不是数组：数组时算 `sum(int(x["cols"]))`
/// （历史证明清单的定理数 = 各数据集列数之和），对象时它就是普通字段。真实树上被引的那份
/// （`docs/ARTIFACT_FACTS.json`）顶层是对象，所以数组那条分支在真实树上不跑（模块头第 1 条），
/// 只能由自测钉住。**不许**把它简化成「只走字段查找」。
fn read_json_ref(root: &Path, r: &str) -> Result<Json, RefFail> {
    let (path, _, key) = partition(r, '#');
    if key.is_empty() {
        return Err(RefFail::Bad(format!("引用缺 `#字段`：{r}")));
    }
    let mut cur = read_json_file(root, path)?;
    if key == "theorems" {
        if let Json::Array(items) = &cur {
            let mut acc: i64 = 0;
            for x in items {
                // 缺键在 python 侧是 `KeyError('cols')`，str() 给 `'cols'`（带引号），
                // 落进 `except ... as e` 就是「引用解析失败：'cols'」。逐字照抄，为了对账有账面。
                let v = x
                    .get("cols")
                    .ok_or_else(|| RefFail::Bad("'cols'".to_string()))?;
                acc = acc
                    .checked_add(v.to_py_int()?)
                    .ok_or_else(|| RefFail::Bad("定理数之和超出 i64".to_string()))?;
            }
            return Ok(Json::Int(acc));
        }
    }
    for part in key.split('.') {
        let next: Option<Json> = match &cur {
            Json::Object(_) => cur.get(part).cloned(),
            Json::Array(items) if part == "len" => Some(Json::Int(items.len() as i64)),
            Json::Array(items) if !part.is_empty() && part.chars().all(is_py_digit) => {
                // 下标越界单独报，不落到「解析不了」那一支：python 在这里抛的是
                // `IndexError`（崩、退 1），不是一句「卡在 xxx」。
                match part
                    .parse::<usize>()
                    .ok()
                    .and_then(|i| items.get(i).cloned())
                {
                    Some(v) => Some(v),
                    None => {
                        return Err(RefFail::Bad(format!("{path}#{key} 下标越界：`{part}`")));
                    }
                }
            }
            _ => None,
        };
        match next {
            Some(v) => cur = v,
            None => {
                return Err(RefFail::Bad(format!(
                    "{path}#{key} 解析不了（卡在 `{part}`）"
                )));
            }
        }
    }
    Ok(cur)
}

/// 引用 → 数值。五种前缀的判定顺序照搬 python 的 `if` 链（`dircount:` 不落在 `count:` 上，
/// 因为 `startswith` 看的是前缀而不是包含）。
fn resolve_number(root: &Path, raw: &str) -> Result<Json, RefFail> {
    let r = py_strip(raw);
    if let Some(p) = r.strip_prefix("count:") {
        return Ok(Json::Int(glob_count(root, py_strip(p), false)));
    }
    if let Some(p) = r.strip_prefix("dircount:") {
        return Ok(Json::Int(glob_count(root, py_strip(p), true)));
    }
    if let Some(p) = r.strip_prefix("theorems:") {
        return Ok(Json::Int(count_theorems(root, py_strip(p))?));
    }
    if let Some(p) = r.strip_prefix("where:") {
        return Ok(Json::Int(count_where(root, py_strip(p))?));
    }
    read_json_ref(root, r)
}

/// 引用 → 「正文里应该写成的样子」。三条打印路径互不相通，见模块头第 1 条。
fn expected_text(root: &Path, arg: &str) -> Result<String, RefFail> {
    let a = py_strip(arg);
    let pct = a.ends_with('%');
    let body = if pct {
        py_strip(a.trim_end_matches('%'))
    } else {
        a
    };
    if body.contains(" / ") {
        let parts: Vec<&str> = body.split(" / ").collect();
        if parts.len() != 2 {
            // python 是 `left, right = body.split(" / ")` 抛的解包错。文案逐字照抄：
            // 它进 `problems`，是两侧对账的一部分。
            return Err(RefFail::Bad(format!(
                "too many values to unpack (expected 2, got {})",
                parts.len()
            )));
        }
        let a = resolve_number(root, parts[0])?;
        let b = resolve_number(root, parts[1])?;
        if pct {
            if py_eq_zero(&b) {
                return Err(RefFail::Bad(format!("比值的分母是 0：{arg}")));
            }
            let av = as_f64(&a)?;
            let bv = as_f64(&b)?;
            return Ok(format!("{}%", fixed_half_even(av / bv * 100.0, 1)));
        }
        return Ok(format!("{}/{}", a.py_str()?, b.py_str()?));
    }
    let v = resolve_number(root, body)?;
    if pct {
        return Err(RefFail::Bad(format!("百分数要写成 `a#k / b#k %`：{arg}")));
    }
    match &v {
        Json::Int(n) => Ok(group_thousands(*n)),
        Json::Float(f) => {
            if f.is_finite() && f.fract() == 0.0 {
                // `f"{int(v):,}"` 对 `1e30` 会打出三十几位整数（python 是任意精度）。
                // 这里退 `Err` → 红：与其打一个饱和错的数，不如报「引用解析失败」。
                if f.abs() >= 9_223_372_036_854_775_808.0 {
                    return Err(RefFail::Bad(format!("{body} 的整数值超出 i64")));
                }
                return Ok(group_thousands(f.trunc() as i64));
            }
            Ok(percent_g(*f))
        }
        // `isinstance(v, bool)` 先行判否，所以 `true` 报的是「不是数字（拿到 bool）」。
        other => Err(RefFail::Bad(format!(
            "{body} 不是数字（拿到 {}）",
            other.type_name()
        ))),
    }
}

/// `re.sub(r"\s+", "", s)`：比对时忽略空白，所以 `30 / 30` 与 `30/30` 是同一个数。
///
/// 这里的 `\s` 是 CPython str 模式那一套（Unicode `White_Space` 再加 `\x1c-\x1f`），不是
/// `char::is_whitespace()`。差的那四个字符在正文里不可达，但判据只能有一份。
fn normalize(s: &str) -> String {
    s.chars().filter(|c| !is_py_space(*c)).collect()
}

// ── glob：`count:` / `dircount:` 的那点语法 ─────────────────────────────

/// 这一段模式里有没有通配符。python 用的是 `glob.has_magic`（`*?[` 三个字符）。
fn has_magic(comp: &str) -> bool {
    comp.contains(['*', '?', '['])
}

/// `glob.glob(pattern)`（非递归）：逐段走目录。
///
/// 三条语义必须照搬，少一条就是换个数：
///
/// 1. `*` / `?` / 字符类**都不跨 `/`**（逐段匹配天然满足）；
/// 2. 通配段**不匹配以 `.` 开头的名字**，除非这一段模式自己就以 `.` 开头
///    （python `_glob1` 里 `if not _ishidden(pattern)` 那一行）；
/// 3. 没有 `**` 的递归语义：`**` 在这里就等价于 `*`（`glob.glob` 默认 `recursive=False`）。
///
/// 字面段走 `lexists`（断链的符号链接也算存在，由后面的 `is_file` / `is_dir` 淘汰），
/// 与 python 的 `os.path.lexists` 同一条。
fn glob_paths(root: &Path, pattern: &str) -> Vec<PathBuf> {
    let full = join_root(root, pattern);
    let s = full.to_string_lossy();
    let absolute = s.starts_with('/');
    let parts: Vec<&str> = s.split('/').filter(|p| !p.is_empty()).collect();
    let mut frontier = vec![PathBuf::from(if absolute { "/" } else { "." })];
    for comp in &parts {
        let pc: Vec<char> = comp.chars().collect();
        let mut next: Vec<PathBuf> = Vec::new();
        for dir in &frontier {
            if has_magic(comp) {
                let Ok(entries) = std::fs::read_dir(dir) else {
                    continue;
                };
                for entry in entries.flatten() {
                    let name = entry.file_name();
                    let name = name.to_string_lossy().into_owned();
                    if !comp.starts_with('.') && name.starts_with('.') {
                        continue;
                    }
                    let nc: Vec<char> = name.chars().collect();
                    if fnmatch(&nc, &pc) {
                        next.push(dir.join(&name));
                    }
                }
            } else {
                let p = dir.join(comp);
                if std::fs::symlink_metadata(&p).is_ok() {
                    next.push(p);
                }
            }
        }
        frontier = next;
        if frontier.is_empty() {
            break;
        }
    }
    frontier
}

/// `len([p for p in glob(...) if p.is_file()])`（`want_dir` 时换成 `is_dir()`）。
fn glob_count(root: &Path, pattern: &str, want_dir: bool) -> i64 {
    glob_paths(root, pattern)
        .into_iter()
        .filter(|p| if want_dir { p.is_dir() } else { p.is_file() })
        .count() as i64
}

/// `fnmatch` 的单段匹配：`*` 任意串（含空、含 `.`）、`?` 任意单字符、`[...]` 字符类。
///
/// 字符类支持 python 的那几个细节：`[!...]` 取反、首位 `]` 当字面量、`a-z` 是区间、
/// 没有闭合 `]` 时那个 `[` 当字面量。`\` 在类内不当转义符用（本仓的 glob 模式一个都不带
/// 方括号，这条边界由 `glob_matches_python_fnmatch_shapes` 的单测钉住，不靠推测）。
fn fnmatch(name: &[char], pat: &[char]) -> bool {
    let mut n = 0usize;
    let mut p = 0usize;
    // 最近一个 `*` 的回溯点：`(模式下标, 该 `*` 当前吃到的名字下标)`。
    let mut star: Option<(usize, usize)> = None;
    while n < name.len() {
        match pat.get(p) {
            Some('*') => {
                star = Some((p, n));
                p += 1;
            }
            Some('?') => {
                n += 1;
                p += 1;
            }
            Some('[') => match class_at(pat, p, name[n]) {
                Some((hit, end)) => {
                    if hit {
                        n += 1;
                        p = end;
                    } else if let Some((sp, sn)) = star {
                        p = sp + 1;
                        star = Some((sp, sn + 1));
                        n = sn + 1;
                    } else {
                        return false;
                    }
                }
                // 方括号没闭合：整段按字面处理。
                None => {
                    if pat[p] == name[n] {
                        n += 1;
                        p += 1;
                    } else if let Some((sp, sn)) = star {
                        p = sp + 1;
                        star = Some((sp, sn + 1));
                        n = sn + 1;
                    } else {
                        return false;
                    }
                }
            },
            Some(&c) if c == name[n] => {
                n += 1;
                p += 1;
            }
            _ => {
                let Some((sp, sn)) = star else {
                    return false;
                };
                p = sp + 1;
                star = Some((sp, sn + 1));
                n = sn + 1;
            }
        }
    }
    while pat.get(p) == Some(&'*') {
        p += 1;
    }
    p == pat.len()
}

/// 一次字符类尝试：`ch` 落不落在 `[...]` 里，以及类结束后的模式下标。
///
/// 三条 python `fnmatch.translate` 的细节：`[!...]` 取反、紧跟 `[` / `[!` 的那个 `]` 是**成员**
/// 而不是结束符、`a-z` 是区间而首尾的 `-` 是字面量。没有闭合 `]` 时整段不算类（返回 `None`，
/// 调用方按字面 `[` 处理），与 `translate` 里 `res.append("\\[")` 同一条。
fn class_at(pat: &[char], at: usize, ch: char) -> Option<(bool, usize)> {
    let mut j = at + 1;
    let neg = pat.get(j) == Some(&'!');
    if neg {
        j += 1;
    }
    let mut start = j;
    let mut hit = false;
    if pat.get(j) == Some(&']') {
        // 首位 `]` 是成员：先把它算进去，再从下一格找结束符。
        start = j + 1;
        hit = ch == ']';
    }
    let close = (start..pat.len()).find(|&k| pat[k] == ']')?;
    let mut k = start;
    while k < close {
        // 区间：`x-y`，要求 `-` 后面还有成员（`[a-]` 里的 `-` 是字面量）。
        if k + 2 < close && pat[k + 1] == '-' && pat[k + 2] != ']' {
            if pat[k] <= ch && ch <= pat[k + 2] {
                hit = true;
            }
            k += 3;
            continue;
        }
        if pat[k] == ch {
            hit = true;
        }
        k += 1;
    }
    Some((hit != neg, close + 1))
}

// ── 判定 ────────────────────────────────────────────────────────────────

/// 一条标注的结论，给 `--list` 打印。字段顺序与 python 的 finding 元组一致。
struct Finding {
    line: usize,
    col: usize,
    text: String,
    kind: &'static str,
    arg: String,
    verdict: String,
    ok: bool,
}

/// 一个数字令牌的分类，只给 `--facts` 用。
struct TokenFact {
    line: usize,
    col: usize,
    text: String,
    class: &'static str,
}

/// 一份文档的核对结果。`problems` 退 1，`missing` 退 2 —— 两者绝不合并计数。
///
/// 不存文件名：报错串里已经带着 `path.name`，再存一份就是第二个真源（两侧对不上时
/// 没人知道该信谁）。
struct Checked {
    body: Vec<char>,
    findings: Vec<Finding>,
    problems: Vec<String>,
    missing: Vec<String>,
    tokens: Vec<TokenFact>,
}

/// 数一批 Nd 非 ASCII 数字。见 [`check_doc`] 里那条兜底红为什么必须存在。
fn odd_digits(body: &[char]) -> Vec<char> {
    let mut seen: Vec<char> = Vec::new();
    for c in body {
        if !c.is_ascii_digit() && crate::links::category_abbr(*c) == "Nd" && !seen.contains(c) {
            seen.push(*c);
        }
    }
    seen
}

/// 返回 `(findings, problems, missing)` 的 Rust 版，外加逐令牌的分类（给 `--facts`）。
///
/// `root` 与 `doc` 分开传，而不是从 `doc` 的父目录推：python 侧引用一律相对**全局 `ROOT`**
/// 解析，而文档住在 `ROOT/docs/` 下。从 `doc.parent()` 推根会让所有引用悄悄指到
/// `ROOT/docs/`，`web/data.json#summary.*` 当场变成「缺产物」——方向是红，会被发现；
/// 但真正危险的是有人为了把它修绿而把引用改成 `../web/data.json`，那在换目录跑时就又红了。
///
/// 两条列表的**产生顺序**就是 python 的打印顺序：先按标注出现序，再按未标注数字出现序。
/// 对账时这个顺序是被比的东西之一，不是排版自由。
fn check_doc(root: &Path, doc: &Path) -> Result<Checked, String> {
    let raw = py_read_text(doc).map_err(|e| format!("读不了 {}: {e}", doc.display()))?;
    let name = doc
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let body: Vec<char> = strip_code(&raw).chars().collect();
    let marks = markers(&body);
    let marker_spans: Vec<(usize, usize)> = marks.iter().map(|m| (m.start, m.end)).collect();
    let urls = url_spans(&body);

    let mut covered: Vec<(usize, usize)> = Vec::new();
    let mut findings: Vec<Finding> = Vec::new();
    let mut problems: Vec<String> = Vec::new();
    let mut missing: Vec<String> = Vec::new();

    for m in &marks {
        let line = line_of(&body, m.start);
        let col = col_of(&body, m.start);
        let arg = m.arg.clone();
        let Some((start, text)) = tail_token(&body, m.start) else {
            problems.push(format!("{name}:{line} 标注前面没有数字（`{arg}`）"));
            continue;
        };
        covered.push((start, m.end));
        if m.kind == "manual" || m.kind == "skip" {
            // 「写清理由」的下限就是四个字符，且数的是**码点**（python 的 `len(str)`）。
            if arg.chars().count() < 4 {
                problems.push(format!(
                    "{name}:{line} `{}` 必须写清理由（现在只有 `{arg}`）",
                    m.kind
                ));
            }
            findings.push(Finding {
                line,
                col,
                text,
                kind: m.kind,
                arg,
                verdict: "有交代（不机核）".to_string(),
                ok: true,
            });
            continue;
        }
        match expected_text(root, &arg) {
            Err(RefFail::Missing(e)) => {
                missing.push(format!("{name}:{line} {e}"));
                findings.push(Finding {
                    line,
                    col,
                    text,
                    kind: m.kind,
                    arg,
                    verdict: "本机缺产物".to_string(),
                    ok: false,
                });
            }
            Err(RefFail::Bad(e)) => {
                problems.push(format!("{name}:{line} 引用解析失败：{e}"));
                findings.push(Finding {
                    line,
                    col,
                    text,
                    kind: m.kind,
                    arg,
                    verdict: "引用坏了".to_string(),
                    ok: false,
                });
            }
            Ok(want) => {
                let ok = normalize(&text) == normalize(&want);
                findings.push(Finding {
                    line,
                    col,
                    text: text.clone(),
                    kind: m.kind,
                    arg,
                    verdict: format!("应为 {want}"),
                    ok,
                });
                if !ok {
                    problems.push(format!(
                        "{name}:{line} 数字对不上：正文写 `{text}`，来源是 `{want}`"
                    ));
                }
            }
        }
    }

    // 没被任何标注覆盖的数字：一律算没交代。两个区间集合都要问，见模块头第 2 条。
    let mut tokens: Vec<TokenFact> = Vec::new();
    for (s, e) in scan_tokens(&body) {
        let text: String = body[s..e].iter().collect();
        let line = line_of(&body, s);
        let class = if is_year(&body, s, e) {
            "year"
        } else if is_ignored(&body, s, e, &urls) {
            "ignored"
        } else if covered.iter().any(|&(cs, ce)| cs <= s && s < ce) {
            "covered"
        } else if marker_spans.iter().any(|&(ms, me)| ms <= s && s < me) {
            "marker"
        } else {
            "open"
        };
        if class == "open" {
            problems.push(format!(
                "{name}:{line} 数字 `{text}` 没有标注：\
                 补 `<!--claim: 来源-->` / `<!--claim-manual: 出处-->` / `<!--claim-skip: 理由-->`"
            ));
        }
        tokens.push(TokenFact {
            line,
            col: col_of(&body, s),
            text,
            class,
        });
    }

    // 一条 python 没有、方向只可能更红的判定：非 ASCII 的 Nd 数字。
    //
    // `TOKEN` 的 `\d` 在这里是 ASCII-only（同 D133 的口径）。那两处收窄的方向是「红」，唯独
    // 这一处反过来：`2４３２２` 在 python 里是一条「没标注的数字」，而我们**看不见它** → 绿。
    // 假绿才是事故，所以补这道兜底——数不出的东西必须说出来，不能当它不存在。
    // 真实树实测 0 个非 ASCII Nd，所以它今天不影响结论；代价是将来谁写全角数字会被要求改
    // 成 ASCII（python 本来能算，但它算的是 `int("２")==2` 那套 Unicode 语义，我们不复刻）。
    for c in odd_digits(&body) {
        problems.push(format!(
            "{name}: 数字位置出现非 ASCII 数字 `{c}`（Nd 类）：本实现不数它，改成 ASCII 数字"
        ));
    }

    Ok(Checked {
        body,
        findings,
        problems,
        missing,
        tokens,
    })
}

/// python 的 `{s:<12}`：按**码点**补齐，不是按字节。中文标题按 16 格算就是这个意思。
fn pad_left(s: &str, w: usize) -> String {
    let n = s.chars().count();
    let mut out = s.to_string();
    for _ in n..w {
        out.push(' ');
    }
    out
}

/// 人读输出：`--list` 的逐条结论 + 汇总行 + 两类失败各自的清单。退出码同 python。
fn report(c: &Checked, list: bool) -> u8 {
    if list {
        for f in &c.findings {
            let mark = if f.ok { "✓" } else { "✗" };
            println!(
                "  {mark} {:>4}  {} {} {} {}",
                f.line,
                pad_left(&f.text, 12),
                pad_left(f.kind, 7),
                pad_left(&f.verdict, 16),
                f.arg
            );
        }
    }
    // 「不一致」只数真不一致的：缺产物另起一行报，不能挤进同一个计数里。
    let machine: Vec<&Finding> = c.findings.iter().filter(|f| f.kind == "claim").collect();
    let manual = c.findings.iter().filter(|f| f.kind == "manual").count();
    let skip = c.findings.iter().filter(|f| f.kind == "skip").count();
    let bad = machine
        .iter()
        .filter(|f| !f.ok && f.verdict != "本机缺产物")
        .count();
    println!(
        "数字标注：机核 {} 条（{} 条不一致） / 一次性实测 {manual} 条 / 非我方结果 {skip} 条",
        machine.len(),
        bad
    );
    for p in &c.problems {
        println!("  ✗ {p}");
    }
    if !c.missing.is_empty() {
        for m in &c.missing {
            println!("  ⚠ {m}");
        }
        println!(
            "缺产物：{} 处引用指向本机不存在的文件。先出产物（just full / just pack）再来核；不要为此去改文档里的数字。",
            c.missing.len()
        );
        return 2;
    }
    if !c.problems.is_empty() {
        println!("不合格：{} 处", c.problems.len());
        return 1;
    }
    println!("全部有交代：{} 条标注，机核的全对。", c.findings.len());
    0
}

/// 中间量清单：把「扫到了哪些数字、每条标注判成什么、哪两条列表」全部打出来。
///
/// 零命中的门禁最容易被空扫描蒙过去——`SUBMISSION.md` 当前有 46 个令牌 / 30 条标注，
/// 但只要 `strip_code` 或 `TOKEN` 写歪一格，结论可能从「全绿」变成「什么都没扫到」的绿。
/// 这张表把两件事分开：`STRIP` 行证明剥离结果本身对得上，`TOK` / `MARK` 行证明扫描真的跑过。
fn facts(c: &Checked) -> u8 {
    let body: String = c.body.iter().collect();
    println!(
        "STRIP\t{}\t{}\t{}",
        sha16(&body),
        c.body.len(),
        c.body.iter().filter(|ch| **ch == '\n').count() + 1
    );
    for t in &c.tokens {
        println!("TOK\t{}\t{}\t{}\t{}", t.line, t.col, t.text, t.class);
    }
    for f in &c.findings {
        println!(
            "MARK\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            f.line,
            f.col,
            f.kind,
            f.text,
            f.arg.replace('\t', " "),
            f.verdict.replace('\t', " "),
            if f.ok { "ok" } else { "no" }
        );
    }
    for p in &c.problems {
        println!("PROB\t{}", p.replace('\t', " "));
    }
    for m in &c.missing {
        println!("MISS\t{}", m.replace('\t', " "));
    }
    let machine = c.findings.iter().filter(|f| f.kind == "claim").count();
    let bad = c
        .findings
        .iter()
        .filter(|f| f.kind == "claim" && !f.ok && f.verdict != "本机缺产物")
        .count();
    println!(
        "SUMMARY\t{}\t{}\t{}\t{machine}\t{}\t{}",
        c.findings.len(),
        c.problems.len(),
        c.missing.len(),
        bad,
        c.tokens.len()
    );
    if !c.missing.is_empty() {
        return 2;
    }
    if !c.problems.is_empty() {
        return 1;
    }
    0
}

// ── 命令行 ───────────────────────────────────────────────────────────

pub fn cli(argv: &[String]) -> u8 {
    let parsed = match crate::parse(argv, &["root"], &["selftest", "facts", "list"]) {
        Ok(p) => p,
        Err(err) => {
            eprintln!("{err}\n  assay-gates check-claims [--root <仓库根>] [--list] [--selftest] [--facts]");
            return 2;
        }
    };
    if parsed.has("selftest") {
        return selftest();
    }
    let given = crate::flag_path(&parsed, "root")
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let root = PathBuf::from(crate::links::resolve_root(&given));
    let doc = root.join(DOC);
    if !doc.exists() {
        // 与 python 同一条：走 stderr，退 2。文档不在是环境不对，不是「材料有假」。
        eprintln!("找不到 {DOC}");
        return 2;
    }
    let checked = match check_doc(&root, &doc) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("  {e}");
            return 2;
        }
    };
    if parsed.has("facts") {
        return facts(&checked);
    }
    report(&checked, parsed.has("list"))
}

// ── 自测 ────────────────────────────────────────────────────────────────

/// 一份产物的生成方式。`Text` 之外那三种是「数要够三位才进得了 `TOKEN`」的代价：
/// 把 120 行 `.lean`、112 个数组元素抄进源码，注释会比判据还长。
#[derive(Clone, Copy)]
enum Gen {
    Text(&'static str),
    /// `n` 行 `theorem t{i} : True := by trivial`。
    Theorems(usize),
    /// `{"arr": [start, start+1, …)}` 共 `n` 个。
    Arr(usize, usize),
    /// 顶层 `[0, 1, …)` 共 `n` 个。
    Top(usize),
}

/// 一条样本：正文 + 配套产物 + **逐字**期望。
///
/// 期望一律抄**基准 python 实现**在同一棵树上的实测输出，不抄「我以为会报」。那份脚本已随
/// 本批删除，真值由 `.workbuddy/claims-cases.py` 驱动 `.workbuddy/claims-baseline.py` 从 PIN 提交
/// 复原基准原文后逐条跑出（对账与自测共用同一个载入器，脚本删了 harness 仍能重放，见 D139）。
/// `DIVERGENT` 结尾的那几条除外：那里两侧本来就该不同，期望写的是**我们**的输出，
/// 注释里写明 python 给的是什么、以及为什么同向。
struct Case {
    name: &'static str,
    doc: &'static str,
    files: &'static [(&'static str, Gen)],
    /// 要不要另建那棵 316 项的 glob 树（`count:` / `dircount:` 的数必须 ≥3 位）。
    glob_tree: bool,
    expect: &'static [&'static str],
}

const SRC: &[(&str, Gen)] = &[(
    "data.json",
    Gen::Text(r#"{"summary": {"audited": 24322, "withPreview": 19830}}"#),
)];

const LEAN: &[(&str, Gen)] = &[("p.lean", Gen::Theorems(120))];

const ROWS: &[(&str, Gen)] = &[(
    "d.json",
    Gen::Text(
        r#"{"list": [{"s": {"status": "pass"}}, {"s": {"status": "pass"}}, {"s": {"status": "fail"}}]}"#,
    ),
)];

const ARR: &[(&str, Gen)] = &[("g.json", Gen::Arr(100, 112))];

const VALS: &[(&str, Gen)] = &[(
    "v.json",
    Gen::Text(r#"{"a": 100000.5, "b": 100001.5, "c": 123456.78, "n": 111, "m": 222}"#),
)];

// 单份样本产物就在表里逐条内联：`&[("x.json", Gen::Text("…"))]` 在 `const` 位置比 helper
// 短——helper 要返回静态切片的引用，而那些字面量活不了那么久。

const CASES: &[Case] = &[
    // ── python `selftest()` 的 15 条：那边只断言「子串出现」，这里断言整行 ──
    Case {
        name: "ok_single",
        doc: "共 24,322 条<!--claim: data.json#summary.audited-->\n",
        files: SRC,
        glob_tree: false,
        expect: &["FIND\t1\t24,322\tclaim\t应为 24,322\tok\tdata.json#summary.audited"],
    },
    Case {
        name: "two_on_line",
        doc: "共 24,322 条<!--claim: data.json#summary.audited-->，\
              有样例 19,830 条<!--claim: data.json#summary.withPreview-->\n",
        files: SRC,
        glob_tree: false,
        expect: &[
            "FIND\t1\t24,322\tclaim\t应为 24,322\tok\tdata.json#summary.audited",
            "FIND\t1\t19,830\tclaim\t应为 19,830\tok\tdata.json#summary.withPreview",
        ],
    },
    Case {
        name: "wrong_number",
        doc: "共 24,321 条<!--claim: data.json#summary.audited-->\n",
        files: SRC,
        glob_tree: false,
        expect: &[
            "FIND\t1\t24,321\tclaim\t应为 24,322\tno\tdata.json#summary.audited",
            "PROB\tSUB.md:1 数字对不上：正文写 `24,321`，来源是 `24,322`",
        ],
    },
    Case {
        name: "no_thousands",
        doc: "共 24322 条<!--claim: data.json#summary.audited-->\n",
        files: SRC,
        glob_tree: false,
        expect: &[
            "FIND\t1\t24322\tclaim\t应为 24,322\tno\tdata.json#summary.audited",
            "PROB\tSUB.md:1 数字对不上：正文写 `24322`，来源是 `24,322`",
        ],
    },
    Case {
        name: "unmarked",
        doc: "共 24,322 条。\n",
        files: SRC,
        glob_tree: false,
        expect: &["PROB\tSUB.md:1 数字 `24,322` 没有标注：\
                   补 `<!--claim: 来源-->` / `<!--claim-manual: 出处-->` / `<!--claim-skip: 理由-->`"],
    },
    Case {
        name: "manual_ok",
        doc: "共 24,322 条<!--claim-manual: 2026-11-14 跑批日志-->\n",
        files: SRC,
        glob_tree: false,
        expect: &["FIND\t1\t24,322\tmanual\t有交代（不机核）\tok\t2026-11-14 跑批日志"],
    },
    Case {
        name: "missing_source",
        doc: "共 24,322 条<!--claim: gone.json#summary.audited-->\n",
        files: SRC,
        glob_tree: false,
        expect: &[
            "FIND\t1\t24,322\tclaim\t本机缺产物\tno\tgone.json#summary.audited",
            "MISS\tSUB.md:1 来源文件不存在：gone.json",
        ],
    },
    Case {
        name: "theorems_ok",
        doc: "120 条定理<!--claim: theorems:p.lean-->\n",
        files: LEAN,
        glob_tree: false,
        expect: &["FIND\t1\t120\tclaim\t应为 120\tok\ttheorems:p.lean"],
    },
    Case {
        name: "theorems_wrong",
        doc: "121 条定理<!--claim: theorems:p.lean-->\n",
        files: LEAN,
        glob_tree: false,
        expect: &[
            "FIND\t1\t121\tclaim\t应为 120\tno\ttheorems:p.lean",
            "PROB\tSUB.md:1 数字对不上：正文写 `121`，来源是 `120`",
        ],
    },
    Case {
        name: "where_ok",
        doc: "2 / 3 通过<!--claim: where:d.json#list.s.status=pass / d.json#list.len-->\n",
        files: ROWS,
        glob_tree: false,
        expect: &[
            "FIND\t1\t2 / 3\tclaim\t应为 2/3\tok\t\
             where:d.json#list.s.status=pass / d.json#list.len",
        ],
    },
    Case {
        name: "where_wrong",
        doc: "3 / 3 通过<!--claim: where:d.json#list.s.status=pass / d.json#list.len-->\n",
        files: ROWS,
        glob_tree: false,
        expect: &[
            "FIND\t1\t3 / 3\tclaim\t应为 2/3\tno\t\
             where:d.json#list.s.status=pass / d.json#list.len",
            "PROB\tSUB.md:1 数字对不上：正文写 `3 / 3`，来源是 `2/3`",
        ],
    },
    Case {
        name: "manual_short",
        doc: "共 24,322 条<!--claim-manual: 无-->\n",
        files: SRC,
        glob_tree: false,
        expect: &[
            "FIND\t1\t24,322\tmanual\t有交代（不机核）\tok\t无",
            "PROB\tSUB.md:1 `manual` 必须写清理由（现在只有 `无`）",
        ],
    },
    Case {
        name: "percent_ok",
        doc: "有样例 81.5%<!--claim: data.json#summary.withPreview / data.json#summary.audited %-->\n",
        files: SRC,
        glob_tree: false,
        expect: &[
            "FIND\t1\t81.5%\tclaim\t应为 81.5%\tok\t\
             data.json#summary.withPreview / data.json#summary.audited %",
        ],
    },
    Case {
        name: "percent_wrong",
        doc: "有样例 81.4%<!--claim: data.json#summary.withPreview / data.json#summary.audited %-->\n",
        files: SRC,
        glob_tree: false,
        expect: &[
            "FIND\t1\t81.4%\tclaim\t应为 81.5%\tno\t\
             data.json#summary.withPreview / data.json#summary.audited %",
            "PROB\tSUB.md:1 数字对不上：正文写 `81.4%`，来源是 `81.5%`",
        ],
    },
    Case {
        name: "ratio_spaced",
        doc: "封条 30 / 30 一致<!--claim: data.json#summary.withPreview / data.json#summary.audited-->\n",
        files: SRC,
        glob_tree: false,
        expect: &[
            // 期望串是 `19830/24322`——比值那条**不带千分位**，模块头第 1 条的现场证据。
            "FIND\t1\t30 / 30\tclaim\t应为 19830/24322\tno\t\
             data.json#summary.withPreview / data.json#summary.audited",
            "PROB\tSUB.md:1 数字对不上：正文写 `30 / 30`，来源是 `19830/24322`",
        ],
    },
    Case {
        name: "year_date",
        doc: "日期 2026-12-04，文号〔2026〕25 号。\n",
        files: SRC,
        glob_tree: false,
        expect: &[],
    },
    Case {
        name: "fence",
        doc: "```bash\n assay check --limit 500\n```\n",
        files: SRC,
        glob_tree: false,
        expect: &[],
    },
    Case {
        name: "skip_no_number",
        doc: "这不是我们的数<!--claim-skip: 引用别人的 HTTP 状态码-->\n",
        files: SRC,
        glob_tree: false,
        expect: &["PROB\tSUB.md:1 标注前面没有数字（`引用别人的 HTTP 状态码`）"],
    },
    // ── 真实树上不跑的三条死路 ──
    Case {
        name: "theorems_array_sum",
        doc: "671<!--claim: f.json#theorems-->\n",
        files: &[("f.json", Gen::Text(r#"[{"cols": 300}, {"cols": "371"}]"#))],
        glob_tree: false,
        expect: &["FIND\t1\t671\tclaim\t应为 671\tok\tf.json#theorems"],
    },
    Case {
        name: "theorems_keyerror",
        doc: "671<!--claim: f.json#theorems-->\n",
        files: &[("f.json", Gen::Text(r#"[{"cols": 1}, {"x": 2}]"#))],
        glob_tree: false,
        expect: &[
            "FIND\t1\t671\tclaim\t引用坏了\tno\tf.json#theorems",
            // `str(KeyError('cols'))` 带引号，逐字照抄。
            "PROB\tSUB.md:1 引用解析失败：'cols'",
        ],
    },
    Case {
        name: "theorems_object_field",
        doc: "671<!--claim: f.json#theorems-->\n",
        files: &[("f.json", Gen::Text(r#"{"theorems": 671}"#))],
        glob_tree: false,
        expect: &["FIND\t1\t671\tclaim\t应为 671\tok\tf.json#theorems"],
    },
    Case {
        name: "json_len_index",
        doc: "110<!--claim: g.json#arr.10--> 112<!--claim: g.json#arr.len-->\n",
        files: ARR,
        glob_tree: false,
        expect: &[
            "FIND\t1\t110\tclaim\t应为 110\tok\tg.json#arr.10",
            "FIND\t1\t112\tclaim\t应为 112\tok\tg.json#arr.len",
        ],
    },
    Case {
        name: "json_top_len",
        doc: "112<!--claim: a.json#len-->\n",
        files: &[("a.json", Gen::Top(112))],
        glob_tree: false,
        expect: &["FIND\t1\t112\tclaim\t应为 112\tok\ta.json#len"],
    },
    Case {
        name: "float_g",
        doc: "100000<!--claim: v.json#a--> 100002<!--claim: v.json#b--> 123457<!--claim: v.json#c-->\n",
        files: VALS,
        glob_tree: false,
        // `%g` 六位有效 + ties-to-even：100000.5→100000、100001.5→100002、123456.78→123457。
        expect: &[
            "FIND\t1\t100000\tclaim\t应为 100000\tok\tv.json#a",
            "FIND\t1\t100002\tclaim\t应为 100002\tok\tv.json#b",
            "FIND\t1\t123457\tclaim\t应为 123457\tok\tv.json#c",
        ],
    },
    Case {
        name: "float_integral",
        doc: "24,322<!--claim: w.json#a-->\n",
        files: &[("w.json", Gen::Text(r#"{"a": 24322.0}"#))],
        glob_tree: false,
        expect: &["FIND\t1\t24,322\tclaim\t应为 24,322\tok\tw.json#a"],
    },
    Case {
        name: "float_neg_zero",
        doc: "0<!--claim: w.json#a-->\n",
        files: &[("w.json", Gen::Text(r#"{"a": -0.0}"#))],
        glob_tree: false,
        // `-0.0` 打印成 `0`，而 `0` 只有一位 → 不进 TOKEN → 标注找不到数字。
        expect: &["PROB\tSUB.md:1 标注前面没有数字（`w.json#a`）"],
    },
    Case {
        name: "percent_half_even",
        doc: "12.8%<!--claim: w.json#a / w.json#b %-->\n",
        files: &[("w.json", Gen::Text(r#"{"a": 51, "b": 400}"#))],
        glob_tree: false,
        // 12.75 是二进制精确值，`.1f` 的 ties-to-even 给 12.8。
        expect: &["FIND\t1\t12.8%\tclaim\t应为 12.8%\tok\tw.json#a / w.json#b %"],
    },
    Case {
        name: "percent_half_even2",
        doc: "12.6%<!--claim: w.json#a / w.json#b %-->\n",
        files: &[("w.json", Gen::Text(r#"{"a": 506, "b": 4000}"#))],
        glob_tree: false,
        // 12.65 的双精度值略大于 12.65，所以进位到 12.7，不是「看到 5 就舍」能算出来的。
        expect: &[
            "FIND\t1\t12.6%\tclaim\t应为 12.7%\tno\tw.json#a / w.json#b %",
            "PROB\tSUB.md:1 数字对不上：正文写 `12.6%`，来源是 `12.7%`",
        ],
    },
    Case {
        name: "group_truncated",
        doc: "共 12,3456 条<!--claim: data.json#summary.audited-->\n",
        files: SRC,
        glob_tree: false,
        // `\d{3}` 吃满三位就收口，不要求后面是边界：命中的是 `12,345`，尾巴上那个 `6` 留在外面
        // （单独一位又进不了令牌表）。把它当「必须恰好三位」会让整条分组候选作废、退去数 `3456`，
        // 于是同一个数字在两侧变成两个不同的令牌。`alt_grouped` 的 `>=` 就是这个形状钉的。
        expect: &[
            "FIND\t1\t12,345\tclaim\t应为 24,322\tno\tdata.json#summary.audited",
            "PROB\tSUB.md:1 数字对不上：正文写 `12,345`，来源是 `24,322`",
        ],
    },
    // ── 引用层的取值与报错形状 ──
    Case {
        name: "json_bad_key",
        doc: "110<!--claim: g.json#arr.x-->\n",
        files: ARR,
        glob_tree: false,
        expect: &[
            "FIND\t1\t110\tclaim\t引用坏了\tno\tg.json#arr.x",
            "PROB\tSUB.md:1 引用解析失败：g.json#arr.x 解析不了（卡在 `x`）",
        ],
    },
    Case {
        name: "json_missing_hash",
        doc: "110<!--claim: g.json-->\n",
        files: ARR,
        glob_tree: false,
        expect: &[
            "FIND\t1\t110\tclaim\t引用坏了\tno\tg.json",
            "PROB\tSUB.md:1 引用解析失败：引用缺 `#字段`：g.json",
        ],
    },
    Case {
        name: "json_dup_key",
        doc: "24,322<!--claim: h.json#a-->\n",
        files: &[("h.json", Gen::Text(r#"{"a": 1, "a": 24322}"#))],
        glob_tree: false,
        expect: &["FIND\t1\t24,322\tclaim\t应为 24,322\tok\th.json#a"],
    },
    Case {
        name: "value_bool",
        doc: "100<!--claim: w.json#a-->\n",
        files: &[("w.json", Gen::Text(r#"{"a": true}"#))],
        glob_tree: false,
        expect: &[
            "FIND\t1\t100\tclaim\t引用坏了\tno\tw.json#a",
            "PROB\tSUB.md:1 引用解析失败：w.json#a 不是数字（拿到 bool）",
        ],
    },
    Case {
        name: "value_str",
        doc: "100<!--claim: w.json#a-->\n",
        files: &[("w.json", Gen::Text(r#"{"a": "x"}"#))],
        glob_tree: false,
        expect: &[
            "FIND\t1\t100\tclaim\t引用坏了\tno\tw.json#a",
            "PROB\tSUB.md:1 引用解析失败：w.json#a 不是数字（拿到 str）",
        ],
    },
    Case {
        name: "value_dict",
        doc: "100<!--claim: w.json#a-->\n",
        files: &[("w.json", Gen::Text(r#"{"a": {}}"#))],
        glob_tree: false,
        expect: &[
            "FIND\t1\t100\tclaim\t引用坏了\tno\tw.json#a",
            "PROB\tSUB.md:1 引用解析失败：w.json#a 不是数字（拿到 dict）",
        ],
    },
    Case {
        name: "value_null",
        doc: "100<!--claim: w.json#a-->\n",
        files: &[("w.json", Gen::Text(r#"{"a": null}"#))],
        glob_tree: false,
        expect: &[
            "FIND\t1\t100\tclaim\t引用坏了\tno\tw.json#a",
            // `type(None).__name__` 是 `NoneType`，不是 `null`。
            "PROB\tSUB.md:1 引用解析失败：w.json#a 不是数字（拿到 NoneType）",
        ],
    },
    Case {
        name: "ratio_den_zero",
        doc: "0%<!--claim: v.json#n / v.json#m %-->\n",
        files: &[("v.json", Gen::Text(r#"{"n": 111, "m": 0}"#))],
        glob_tree: false,
        expect: &[
            "FIND\t1\t0%\tclaim\t引用坏了\tno\tv.json#n / v.json#m %",
            "PROB\tSUB.md:1 引用解析失败：比值的分母是 0：v.json#n / v.json#m %",
        ],
    },
    Case {
        name: "pct_without_ratio",
        doc: "50%<!--claim: v.json#n %-->\n",
        files: &[("v.json", Gen::Text(r#"{"n": 111}"#))],
        glob_tree: false,
        expect: &[
            "FIND\t1\t50%\tclaim\t引用坏了\tno\tv.json#n %",
            "PROB\tSUB.md:1 引用解析失败：百分数要写成 `a#k / b#k %`：v.json#n %",
        ],
    },
    Case {
        name: "three_parts",
        doc: "100<!--claim: v.json#n / v.json#m / v.json#a-->\n",
        files: &[("v.json", Gen::Text(r#"{"n": 111, "m": 222, "a": 333}"#))],
        glob_tree: false,
        expect: &[
            "FIND\t1\t100\tclaim\t引用坏了\tno\tv.json#n / v.json#m / v.json#a",
            "PROB\tSUB.md:1 引用解析失败：too many values to unpack (expected 2, got 3)",
        ],
    },
    Case {
        name: "ratio_str_ok",
        doc: "1/2<!--claim: w.json#a / w.json#b-->\n",
        files: &[("w.json", Gen::Text(r#"{"a": "1", "b": "2"}"#))],
        glob_tree: false,
        expect: &["FIND\t1\t1/2\tclaim\t应为 1/2\tok\tw.json#a / w.json#b"],
    },
    Case {
        name: "count_dircount",
        doc: "105<!--claim: count:*.md--> 210<!--claim: count:*-->\n",
        files: &[],
        glob_tree: true,
        // 两条都是 106：`count:` 只数**文件**，`*.md` 那 105 份加上文档自己 `SUB.md` 正好 106，
        // 而 `*` 数到的文件也是这 106 份（103 个 `g*` 与 `sub` 是目录，`.hidden` 被隐藏规则挡掉）。
        expect: &[
            "FIND\t1\t105\tclaim\t应为 106\tno\tcount:*.md",
            "FIND\t1\t210\tclaim\t应为 106\tno\tcount:*",
            "PROB\tSUB.md:1 数字对不上：正文写 `105`，来源是 `106`",
            "PROB\tSUB.md:1 数字对不上：正文写 `210`，来源是 `106`",
        ],
    },
    Case {
        name: "count_dircount2",
        doc: "105<!--claim: dircount:*-->\n",
        files: &[],
        glob_tree: true,
        expect: &[
            "FIND\t1\t105\tclaim\t应为 104\tno\tdircount:*",
            "PROB\tSUB.md:1 数字对不上：正文写 `105`，来源是 `104`",
        ],
    },
    // ── 模块头第 2 条（两个区间集合）与第 3、4 条（行语义）──
    Case {
        name: "marker_cross_line_ok",
        doc: "共 24,322 条<!--claim: data.json#summary.audited\n-->\n",
        files: SRC,
        glob_tree: false,
        expect: &["FIND\t1\t24,322\tclaim\t应为 24,322\tok\tdata.json#summary.audited"],
    },
    Case {
        name: "marker_cross_line_bad",
        doc: "共 24,322 条<!--claim: data.json#summary.audited\nmore-->\n",
        files: SRC,
        glob_tree: false,
        expect: &["PROB\tSUB.md:1 数字 `24,322` 没有标注：\
                   补 `<!--claim: 来源-->` / `<!--claim-manual: 出处-->` / `<!--claim-skip: 理由-->`"],
    },
    Case {
        name: "marker_prev_line",
        doc: "共 24,322 条\n<!--claim: data.json#summary.audited-->\n",
        files: SRC,
        glob_tree: false,
        expect: &[
            "PROB\tSUB.md:2 标注前面没有数字（`data.json#summary.audited`）",
            "PROB\tSUB.md:1 数字 `24,322` 没有标注：\
             补 `<!--claim: 来源-->` / `<!--claim-manual: 出处-->` / `<!--claim-skip: 理由-->`",
        ],
    },
    Case {
        name: "marker_in_fence",
        doc: "```\n共 24,322 条<!--claim: data.json#summary.audited-->\n```\n",
        files: SRC,
        glob_tree: false,
        expect: &[],
    },
    Case {
        name: "marker_reason_numbers",
        doc: "共 24,322 条<!--claim-manual: 23,897 条 ÷ 每页 100 条向上取整-->\n",
        files: SRC,
        glob_tree: false,
        // 理由里的 `23,897` 与 `100` 靠 `marker_spans` 才不被判成没交代（模块头第 2 条）。
        expect: &["FIND\t1\t24,322\tmanual\t有交代（不机核）\tok\t23,897 条 ÷ 每页 100 条向上取整"],
    },
    Case {
        name: "inline_code_number",
        doc: "共 `24,322` 条与 19,830 条<!--claim: data.json#summary.withPreview-->\n",
        files: SRC,
        glob_tree: false,
        expect: &["FIND\t1\t19,830\tclaim\t应为 19,830\tok\tdata.json#summary.withPreview"],
    },
    Case {
        name: "sha_and_url",
        doc: "SHA-256 与 https://x.test/2026/a 不要求交代。\n",
        files: SRC,
        glob_tree: false,
        expect: &[],
    },
    Case {
        name: "cjk_dash_number",
        doc: "汉字-256 与 100。\n",
        files: SRC,
        glob_tree: false,
        // `256` 被豁免（前面是 `-` 再前面是字母），`100` 没有。豁免判据看的是字符类别，
        // 不是「这是英文单词」——`汉字-` 一样豁免，这条钉住它。
        expect: &["PROB\tSUB.md:1 数字 `100` 没有标注：\
                   补 `<!--claim: 来源-->` / `<!--claim-manual: 出处-->` / `<!--claim-skip: 理由-->`"],
    },
    Case {
        name: "wan_yi",
        doc: "2.26 亿行、24,397 万条<!--claim: data.json#summary.audited-->\n",
        files: SRC,
        glob_tree: false,
        // `2.26 亿` 是一个令牌，但标注只认领最近的那条 `24,397`；于是前者仍算没交代。
        expect: &[
            "FIND\t1\t24,397\tclaim\t应为 24,322\tno\tdata.json#summary.audited",
            "PROB\tSUB.md:1 数字对不上：正文写 `24,397`，来源是 `24,322`",
            "PROB\tSUB.md:1 数字 `2.26 亿` 没有标注：\
             补 `<!--claim: 来源-->` / `<!--claim-manual: 出处-->` / `<!--claim-skip: 理由-->`",
        ],
    },
    Case {
        name: "form_feed_tail",
        doc: "共 24,322 条\u{c}<!--claim: data.json#summary.audited-->\n",
        files: SRC,
        glob_tree: false,
        expect: &["FIND\t1\t24,322\tclaim\t应为 24,322\tok\tdata.json#summary.audited"],
    },
    Case {
        name: "u2028_tail",
        doc: "共 24,322 条\u{2028}<!--claim: data.json#summary.audited-->\n",
        files: SRC,
        glob_tree: false,
        expect: &["FIND\t1\t24,322\tclaim\t应为 24,322\tok\tdata.json#summary.audited"],
    },
    Case {
        name: "fence_form_feed",
        doc: "```\u{c}```\n24,322 条<!--claim: data.json#summary.audited-->\n",
        files: SRC,
        glob_tree: false,
        // splitlines 把 `` ```\f `` 当成一整行围栏，所以围栏在这里就关掉；行号仍按 `\n` 数 → 2。
        expect: &["FIND\t2\t24,322\tclaim\t应为 24,322\tok\tdata.json#summary.audited"],
    },
    // ── JSON 坏掉的两条：判据类别一致，消息文本是登记过的差异（见模块头「JSON 怎么读」）──
    Case {
        name: "json_broken",
        doc: "100<!--claim: bad.json#a-->\n",
        files: &[("bad.json", Gen::Text("{a: 1}"))],
        glob_tree: false,
        expect: &[
            "FIND\t1\t100\tclaim\t引用坏了\tno\tbad.json#a",
            // python：`Expecting property name enclosed in double quotes: line 1 column 2 (char 1)`
            "PROB\tSUB.md:1 引用解析失败：第 1 行的键不是字符串",
        ],
    },
    Case {
        name: "json_trailing_comma",
        doc: "100<!--claim: bad.json#a-->\n",
        files: &[("bad.json", Gen::Text(r#"{"a": 1,}"#))],
        glob_tree: false,
        expect: &[
            "FIND\t1\t100\tclaim\t引用坏了\tno\tbad.json#a",
            // python：`Illegal trailing comma before end of object: line 1 column 8 (char 7)`
            "PROB\tSUB.md:1 引用解析失败：第 1 行的键不是字符串",
        ],
    },
    // ── DIVERGENT：python 崩 / python 能算而我们刻意不数。两侧都红，方向一致 ──
    Case {
        name: "div_ratio_str_pct",
        doc: "100<!--claim: w.json#a / w.json#b %-->\n",
        files: &[("w.json", Gen::Text(r#"{"a": "1", "b": "2"}"#))],
        glob_tree: false,
        // python 在这里抛 `TypeError: unsupported operand type(s) for /`，进程崩、退 1；
        // 我们给一行可读的话，同样退 1。两侧都没有「绿」的窗口。
        expect: &[
            "FIND\t1\t100\tclaim\t引用坏了\tno\tw.json#a / w.json#b %",
            "PROB\tSUB.md:1 引用解析失败：比值算不了：拿到 str",
        ],
    },
    Case {
        name: "div_big_int",
        doc: "100<!--claim: big.json#a-->\n",
        files: &[(
            "big.json",
            Gen::Text(r#"{"a": 12345678901234567890123}"#),
        )],
        glob_tree: false,
        // python 有任意精度，打 `12,345,678,901,234,567,890,123` 并判「对不上」。
        // 我们超出 i64 就报引用坏——同样是红，且不假装能算。
        expect: &[
            "FIND\t1\t100\tclaim\t引用坏了\tno\tbig.json#a",
            "PROB\tSUB.md:1 引用解析失败：整数超出 i64（python 用任意精度）：\
             12345678901234567890123",
        ],
    },
    Case {
        name: "div_nd_digits",
        doc: "共 \u{ff12}\u{ff14}\u{ff13}\u{ff12}\u{ff12} 条。\n",
        files: SRC,
        glob_tree: false,
        // python 把它当 `\d{3,}` 命中 → 「没有标注」红。我们的 `\d` 是 ASCII-only，看不见它，
        // 于是 [`odd_digits`] 兜底：出现的每一个非 ASCII Nd 各报一条。少报一条就少一红。
        expect: &[
            "PROB\tSUB.md: 数字位置出现非 ASCII 数字 `\u{ff12}`（Nd 类）：本实现不数它，改成 ASCII 数字",
            "PROB\tSUB.md: 数字位置出现非 ASCII 数字 `\u{ff14}`（Nd 类）：本实现不数它，改成 ASCII 数字",
            "PROB\tSUB.md: 数字位置出现非 ASCII 数字 `\u{ff13}`（Nd 类）：本实现不数它，改成 ASCII 数字",
        ],
    },
    Case {
        name: "div_nd_in_ref",
        doc: "110<!--claim: g.json#arr\u{ff11}-->\n",
        files: ARR,
        glob_tree: false,
        // `part.isdigit()` 在 python 对全角也真，但 `arr１` 整体不是纯数字，两侧都落到
        // 「解析不了」这一支，**消息逐字相同**。
        //
        // 第三条是我们独有的：`１` 写在标注体内，剥离不改它，于是 `odd_digits` 也看得见它。
        // python 侧这里只有一条 PROB。方向是**更红**（多一条判据失败，退码仍是 1），
        // 与 [`div_nd_digits`] 那条「少看一个数字就变绿」的兜底是同一个机制的两个副作用。
        expect: &[
            "FIND\t1\t110\tclaim\t引用坏了\tno\tg.json#arr\u{ff11}",
            "PROB\tSUB.md:1 引用解析失败：g.json#arr\u{ff11} 解析不了（卡在 `arr\u{ff11}`）",
            "PROB\tSUB.md: 数字位置出现非 ASCII 数字 `\u{ff11}`（Nd 类）：本实现不数它，改成 ASCII 数字",
        ],
    },
    Case {
        name: "div_index_out_of_range",
        doc: "100<!--claim: g.json#arr.999-->\n",
        files: ARR,
        glob_tree: false,
        // python 抛 `IndexError`（崩、退 1）。注意正文里的 `999` 落在标注区间内，
        // 两侧都不额外报「没有标注」——这条是 `marker_spans` 的反向证据。
        expect: &[
            "FIND\t1\t100\tclaim\t引用坏了\tno\tg.json#arr.999",
            "PROB\tSUB.md:1 引用解析失败：g.json#arr.999 下标越界：`999`",
        ],
    },
    Case {
        name: "div_where_composite",
        doc: "100<!--claim: where:w.json#l.k=pass-->\n",
        files: &[("w.json", Gen::Text(r#"{"l": [{"k": [1, 2]}]}"#))],
        glob_tree: false,
        // python 会 `str([1,2])` 比 "pass" → 0 条 → 「对不上」红；我们直接拒绝复合值，同样红。
        expect: &[
            "FIND\t1\t100\tclaim\t引用坏了\tno\twhere:w.json#l.k=pass",
            "PROB\tSUB.md:1 引用解析失败：where: 的值是 list，不参与等值比较",
        ],
    },
    Case {
        name: "div_json_nan",
        doc: "100<!--claim: w.json#a-->\n",
        files: &[("w.json", Gen::Text(r#"{"a": NaN}"#))],
        glob_tree: false,
        // python 的 `json.loads` 认 NaN（非标准扩展）并打 `应为 nan`；标准 JSON 不认，
        // 我们也不认 → 引用坏。两侧都红。
        expect: &[
            "FIND\t1\t100\tclaim\t引用坏了\tno\tw.json#a",
            "PROB\tSUB.md:1 引用解析失败：第 1 行不是合法的 JSON 值（读到 \"N\"）",
        ],
    },
];

/// 把一条样本跑完，摊成和真值驱动同格式的逐行表。
fn rows(c: &Checked) -> Vec<String> {
    let mut out = Vec::new();
    for f in &c.findings {
        out.push(format!(
            "FIND\t{}\t{}\t{}\t{}\t{}\t{}",
            f.line,
            f.text,
            f.kind,
            f.verdict,
            if f.ok { "ok" } else { "no" },
            f.arg
        ));
    }
    for p in &c.problems {
        out.push(format!("PROB\t{p}"));
    }
    for m in &c.missing {
        out.push(format!("MISS\t{m}"));
    }
    out
}

/// 造那棵 glob 树：根下 105 份 `.md`、`sub/`（3 份 `.md`）、`.hidden/`（105 份 `.md`）、
/// 103 个空目录 `g000..g102`。四个数量都是刻意选的：`*` 数到 209、`dircount:*` 数到 104，
/// 每一位都是三位数，任何一位数都进不了 `TOKEN`，那两条判定就会静默变成「没扫到」。
fn write_glob_tree(root: &crate::TempDir) {
    for i in 0..105 {
        root.write(&format!("f{i:03}.md"), "");
    }
    for i in 0..3 {
        root.write(&format!("sub/s{i}.md"), "");
    }
    for i in 0..105 {
        root.write(&format!(".hidden/h{i:03}.md"), "");
    }
    for i in 0..103 {
        let _ = std::fs::create_dir_all(root.join(&format!("g{i:03}")));
    }
}

/// `(文件数, 目录数, 总命中数)` 的实测表，抄 `python3 -c "import glob; …"`。
///
/// 这 22 行是 `count:` / `dircount:` 唯一的现场证据：真实树上一条这样的引用都没有
/// （实测 0 条），而每一行都对应一条会静默换数值的语义——隐藏目录、尾斜杠、`**` 不递归、
/// 字符类取反、没闭合的 `[`、`?` 吃一个字符、字面段走 `lexists`。
const GLOB_TABLE: &[(&str, (usize, usize, usize))] = &[
    ("*.md", (105, 0, 105)),
    ("*", (105, 104, 209)),
    ("sub", (0, 1, 1)),
    ("sub/", (0, 1, 1)),
    ("sub/*", (3, 0, 3)),
    ("sub/*.md", (3, 0, 3)),
    ("sub/**/*.md", (0, 0, 0)),
    (".hidden/*.md", (105, 0, 105)),
    ("*/h*.md", (0, 0, 0)),
    ("*/*.md", (3, 0, 3)),
    ("g*", (0, 103, 103)),
    ("g00?", (0, 10, 10)),
    ("[fg]*", (105, 103, 208)),
    ("[!g]*", (105, 1, 106)),
    ("f[0-9][0-9][0-9].md", (105, 0, 105)),
    ("f[!0]*", (5, 0, 5)),
    ("f[]]*", (0, 0, 0)),
    ("nope/*.md", (0, 0, 0)),
    ("nope", (0, 0, 0)),
    ("s?b/*.md", (3, 0, 3)),
    ("**/*.md", (3, 0, 3)),
    ("sub/.", (0, 1, 1)),
];

/// 剥离层的四例等长断言（含围栏 + `\f`、行内代码、两个不配对的反引号）。
const STRIP_TABLE: &[(&str, &str)] = &[
    (
        "```bash\n assay check --limit 500\n```\n",
        "       \n                        \n   \n",
    ),
    (
        "```\u{c}```\n24,322 条<!--claim: x-->\n",
        "       \n24,322 条<!--claim: x-->\n",
    ),
    ("共 `24,322` 条\n", "共          条\n"),
    // `` `` 这种「反引号紧贴反引号」的写法不是不可匹配：第一个 `` ` `` 与后面最近的 `` ` ``
    // 配成一段（内容是空），于是两段各自被替换成两个空格，中间那个空格原样留下 → 6 个空格。
    // 期望值来自 `python3 -c` 实测，不是「我觉得它不匹配所以原样」——后者正是这条的错处。
    ("`` `` 两段\n", "      两段\n"),
];

fn selftest() -> u8 {
    let mut fails: Vec<String> = Vec::new();

    for case in CASES {
        let root = crate::TempDir::new("claims");
        for &(rel, gen) in case.files {
            match gen {
                Gen::Text(t) => {
                    root.write(rel, t);
                }
                Gen::Theorems(n) => {
                    let mut s = String::new();
                    for i in 0..n {
                        s.push_str(&format!("theorem t{i} : True := by trivial\n"));
                    }
                    root.write(rel, &s);
                }
                Gen::Arr(start, n) => {
                    let items: Vec<String> = (0..n).map(|k| (start + k).to_string()).collect();
                    root.write(rel, &format!(r#"{{"arr": [{}]}}"#, items.join(", ")));
                }
                Gen::Top(n) => {
                    let items: Vec<String> = (0..n).map(|k| k.to_string()).collect();
                    root.write(rel, &format!("[{}]", items.join(", ")));
                }
            }
        }
        if case.glob_tree {
            write_glob_tree(&root);
        }
        let doc = root.write("SUB.md", case.doc);
        let checked = match check_doc(&root.path, &doc) {
            Ok(c) => c,
            Err(e) => {
                fails.push(format!("{}：读不了 {e}", case.name));
                continue;
            }
        };
        let got = rows(&checked);
        if got != case.expect {
            fails.push(format!("{}：结论表不一致", case.name));
            for want in case.expect {
                if !got.iter().any(|g| g == want) {
                    fails.push(format!("  缺：{want}"));
                }
            }
            for g in &got {
                if !case.expect.iter().any(|w| w == g) {
                    fails.push(format!("  多：{g}"));
                }
            }
        }
    }

    // 剥离层的等长性：`strip_code` 一旦改变长度，行号与列号就整体错位，而 `TOKEN` 是在
    // 剥离后的正文上扫的——这类错不会让门禁红，只会让它报在错误的行上。
    for (raw, want) in STRIP_TABLE {
        let got = strip_code(raw);
        if &got != want {
            fails.push(format!(
                "剥离不一致：期望 {want:?}，实际 {got:?}（长度 {} vs {}）",
                want.chars().count(),
                got.chars().count()
            ));
        }
    }

    // glob 层：22 行实测表逐条核对。这里比 `count:` 更细——三个数分别是文件、目录、总命中，
    // 只核 `count:` 用得到的那一个，就会漏掉「隐藏目录被通配吞进来」这类只影响另两个数的错。
    let gt = crate::TempDir::new("claims-glob");
    write_glob_tree(&gt);
    for &(pat, (want_files, want_dirs, want_total)) in GLOB_TABLE {
        let n = glob_paths(&gt.path, pat).len();
        let f = glob_count(&gt.path, pat, false) as usize;
        let d = glob_count(&gt.path, pat, true) as usize;
        if (f, d, n) != (want_files, want_dirs, want_total) {
            fails.push(format!(
                "glob {pat:?}：期望 文件 {want_files} / 目录 {want_dirs} / 总 {want_total}，\
                 实际 {f} / {d} / {n}"
            ));
        }
    }

    // 空树形状：没有 SUBMISSION.md 的根目录必须退 2（环境问题），不是退 0（通过）。
    let empty = crate::TempDir::new("claims-empty");
    let argv: Vec<String> = vec![
        "assay-gates".to_string(),
        "check-claims".to_string(),
        format!("--root={}", empty.path.display()),
    ];
    if crate::run(&argv) != 2 {
        fails.push("缺文档的仓库根没有退 2（等于把「没材料」报成「材料全对」）".to_string());
    }

    if fails.is_empty() {
        println!(
            "自测通过：{} 条样本逐行核对，剥离等长 {} 例，glob 实测 {} 行，空树退 2。",
            CASES.len(),
            STRIP_TABLE.len(),
            GLOB_TABLE.len()
        );
        return 0;
    }
    for f in &fails {
        println!("  ✗ {f}");
    }
    println!("自测失败：{} 条不对", fails.len());
    1
}

// ── 单元测试 ──────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    /// 令牌表的期望值抄 python `TOKEN.finditer` 的实测，不抄「我以为正则会长成什么样」。
    /// 三条最容易写错的：`12,3456` 只吃到 `12,345`（分组段固定三位）、`1,234,567.89` 不含
    /// 小数部分（分组那条先命中，`.89` 留在外面）、`2.26 亿` 把中间的空格一起吃进来。
    #[test]
    fn token_alternation_is_measured_not_guessed() {
        let s = "12,3456 1,234,567.89 2.26 亿 12 30 / 30 81.5% 500/500 12/04 100万";
        let b = chars(s);
        let got: Vec<String> = scan_tokens(&b)
            .iter()
            .map(|&(st, e)| b[st..e].iter().collect())
            .collect();
        assert_eq!(
            got,
            [
                "12,345",
                "1,234,567",
                "2.26 亿",
                "30 / 30",
                "81.5%",
                "500/500",
                "12/04",
                "100万"
            ],
            "两位的 `12` 不该出现（不足三位），其余顺序即 finditer 顺序"
        );
    }

    /// 年份与三条豁免的实测表。`20260` 不是年份（`is_year` 要正好四位，且下一位不能是数字），
    /// `12/04` 是日期比值，`SHA-256` 的 256 走「字母-数字」那条。
    #[test]
    fn year_and_exemptions_are_measured() {
        let s = "2026 20260 1900 2100 SHA-256 12/04";
        let b = chars(s);
        let urls = url_spans(&b);
        let got: Vec<String> = scan_tokens(&b)
            .iter()
            .map(|&(st, e)| {
                let text: String = b[st..e].iter().collect();
                let cls = if is_year(&b, st, e) {
                    "year"
                } else if is_ignored(&b, st, e, &urls) {
                    "ignored"
                } else {
                    "open"
                };
                format!("{text}:{cls}")
            })
            .collect();
        assert_eq!(
            got,
            [
                "2026:year",
                "20260:open",
                "1900:year",
                "2100:open",
                "256:ignored",
                "12/04:ignored"
            ]
        );
    }

    /// URL 豁免要求**整段被包住**，不是「沾上就算」；且 URL 本身要真被 `url_spans` 认出来。
    #[test]
    fn url_span_contains_only_whole_tokens() {
        let b = chars("见 https://x.test/p/12345 与 12345");
        let urls = url_spans(&b);
        assert_eq!(urls.len(), 1, "`http` 后必须有 `s?://`，否则整段不算 URL");
        let hits = scan_tokens(&b);
        assert_eq!(hits.len(), 2);
        assert!(
            is_ignored(&b, hits[0].0, hits[0].1, &urls),
            "URL 里的 12345 不要求交代"
        );
        assert!(
            !is_ignored(&b, hits[1].0, hits[1].1, &urls),
            "URL 外面那个一模一样的数必须要求交代"
        );
    }

    /// 标注语法的边界：`\s*` 能跨换行（`<!--\nclaim: x-->` 算），而 `(.+?)` 不能
    /// （`<!--claim: a\nb-->` 不算）。两套「能不能跨行」在同一正则里并存，是模块头第 4 条。
    #[test]
    fn marker_syntax_boundaries_are_measured() {
        let yes: Vec<(&str, &str, &str)> = vec![
            ("<!--claim: x -->", "claim", "x"),
            ("<!--\nclaim: x-->", "claim", "x"),
            ("<!--claim : x-->\n", "claim", "x"),
            ("<!--claim-skip: 理由-->", "skip", "理由"),
            ("<!-- claim-manual: 理由 -->", "manual", "理由"),
            ("<!--claim:x-->", "claim", "x"),
        ];
        for (src, kind, arg) in yes {
            let b = chars(src);
            let ms = markers(&b);
            assert_eq!(ms.len(), 1, "{src:?} 应当命中一条");
            assert_eq!(ms[0].kind, kind, "{src:?} 的 kind");
            assert_eq!(ms[0].arg, arg, "{src:?} 的 arg（两侧都 strip）");
        }
        for src in [
            "<!--claim-->",
            "<!--claim: a\nb-->",
            "<!--claim-\nskip: x-->",
            "<!--claim-manualskip: x-->",
        ] {
            let b = chars(src);
            assert!(markers(&b).is_empty(), "{src:?} 不该命中");
        }
        // 相邻两条各自命中一次（`finditer` 从上一段末尾继续，不重叠）。
        let b = chars("<!--claim: x--><!--claim: y-->");
        assert_eq!(markers(&b).len(), 2);
    }

    /// `tail_token` 的两条：只认**同一行**、且取的是 `prefix` 坐标系里的文本。
    /// 后一条曾经写错成 `body[s..e]`，于是围栏之后那一行的标注拿到的是空格——`--selftest`
    /// 的 `fence_form_feed` 用例正是为它留的。
    #[test]
    fn tail_token_is_same_line_and_prefix_indexed() {
        // 围栏必须成对：第一条 ``` 开围栏，第二条关它，于是标注所在的那一行是**原样保留**的，
        // 而 body 在它前面已经背了两行空格。这正是坐标系的考点——写错成 `body[s..e]` 时
        // 拿到的是那两行空格，而不是「共 24,322 条」里的数字。
        let raw = "```x\n```\n共 24,322 条<!--claim: a-->\n";
        let body = chars(&strip_code(raw));
        let ms = markers(&body);
        assert_eq!(ms.len(), 1, "围栏行自己不含标注，标注在围栏之后");
        let (at, text) = tail_token(&body, ms[0].start).expect("同一行左侧有数字");
        assert_eq!(
            text, "24,322",
            "拿到的必须是原文数字，不是等长替换出来的空格"
        );
        assert_eq!(
            body[at..at + text.chars().count()]
                .iter()
                .collect::<String>(),
            text,
            "返回的下标必须落在 body 坐标系里"
        );

        // 换行左边的数字不算：跨行「最近」会随排版漂移。
        let b2 = chars("24,322\n一条没有数字的话<!--claim: a-->\n");
        let ms2 = markers(&b2);
        assert!(
            tail_token(&b2, ms2[0].start).is_none(),
            "标注左边同一行没有数字"
        );
    }

    /// 两个区间集合都要参与「有没有被交代」的判断。这条测的是 `marker_spans` 那一半：
    /// 标注自己指向不到数字时，`covered` 是空的，但理由文字里的 `23,897` / `100`
    /// 仍不能被当成没交代——只看 `covered` 就会多报两条（方向是红，但不是真问题）。
    #[test]
    fn covered_and_marker_spans_are_two_sets() {
        let t = crate::TempDir::new("claims-sets");
        let raw = "无数字的标注<!--claim-manual: 由 23,897 条推得，共 100 页-->\n\
                   共 24,322 条<!--claim-manual: 一次性实测，出处见跑批日志-->\n";
        let doc = t.write(DOC, raw);
        let c = check_doc(&t.path, &doc).unwrap();
        let got: Vec<(&str, &str)> = c
            .tokens
            .iter()
            .map(|tk| (tk.text.as_str(), tk.class))
            .collect();
        assert_eq!(
            got,
            [
                ("23,897", "marker"),
                ("100", "marker"),
                ("24,322", "covered")
            ],
            "前两个只被 `marker_spans` 护住，与 `covered` 无关"
        );
        assert_eq!(
            c.problems,
            vec!["SUBMISSION.md:1 标注前面没有数字（`由 23,897 条推得，共 100 页`）"],
            "该报的只有一条：它不能因为理由里有数字就被当成有交代"
        );
    }

    /// `^\s*theorem\s` 的四条实测：缩进算、空行之后的缩进算、`theoremx` 不算、
    /// 文件末尾没有后续空白的那条 `theorem` 不算。还有一条最反直觉的：紧跟在上一条命中
    /// 之后的换行**不会**让行首判定失效（扫描位置单调前移）。
    #[test]
    fn count_theorems_line_start_rules() {
        let t = crate::TempDir::new("claims-theorem");
        // 那一行样本是拼出来的，不直接写：`check-headline.py` 数的是「行首标注」而不是跑出来的
        // 用例，字符串字面量里那行 `#[test] theorem` 也会被它数进去，于是对外头条数比
        // `cargo nextest list` 多一（写下这行时实测 1,733 vs 1,732）。样本内容一个字没改，只换写法。
        let attr = "#[test]";
        let src = format!(
            "theorem t0 : True := by trivial\n\
             \n  theorem t1 : True := by trivial\n\
             theoremx t2 : True := by trivial\n\
             {attr} theorem\n\
             theorem\n\
              theorem t3 : True := by trivial"
        );
        t.write("a.lean", &src);
        assert_eq!(count_theorems(&t.path, "a.lean").unwrap(), 4);
        // 缺文件必须是 Missing（退 2 的那一支），不能和「写法坏了」混在一个计数里。
        assert!(matches!(
            count_theorems(&t.path, "gone.lean"),
            Err(RefFail::Missing(_))
        ));
    }

    /// 取字段的五种形状 + 两种失败。消息文本是对账比的东西之一，所以逐字断言。
    #[test]
    fn read_json_ref_paths_and_failures() {
        let t = crate::TempDir::new("claims-ref");
        t.write(
            "x.json",
            r#"{"arr": [100, 101, 102], "nest": {"deep": 7}, "theorems": 671}"#,
        );
        t.write("list.json", r#"[{"cols": 300}, {"cols": "371"}]"#);
        t.write("bad.json", "{a: 1}");
        assert_eq!(
            read_json_ref(&t.path, "x.json#nest.deep")
                .unwrap()
                .type_name(),
            "int"
        );
        assert_eq!(
            read_json_ref(&t.path, "x.json#arr.len").unwrap(),
            Json::Int(3)
        );
        assert_eq!(
            read_json_ref(&t.path, "x.json#arr.2").unwrap(),
            Json::Int(102)
        );
        // 顶层是对象时 `#theorems` 就是普通字段；是数组时才是 `sum(cols)`（`"371"` 走 int(str)）。
        assert_eq!(
            read_json_ref(&t.path, "x.json#theorems").unwrap(),
            Json::Int(671)
        );
        assert_eq!(
            read_json_ref(&t.path, "list.json#theorems").unwrap(),
            Json::Int(671)
        );
        let err = match read_json_ref(&t.path, "x.json#arr.9") {
            Err(RefFail::Bad(m)) => m,
            Err(RefFail::Missing(m)) => panic!("越界不该走 Missing：{m}"),
            Ok(v) => panic!("越界必须报错，拿到 {v:?}"),
        };
        assert_eq!(err, "x.json#arr.9 下标越界：`9`");
        assert!(matches!(
            read_json_ref(&t.path, "gone.json#a"),
            Err(RefFail::Missing(_))
        ));
        assert!(matches!(
            read_json_ref(&t.path, "bad.json#a"),
            Err(RefFail::Bad(_))
        ));
    }

    /// `where:` 只做等值过滤，且比的是 `str(v)`：`True` 打 `True`、`1.0` 打 `1.0`。
    /// 复合值（list / dict）刻意报 Err 而不是复刻 python 的 repr——方向是红。
    #[test]
    fn count_where_is_equality_on_str() {
        let t = crate::TempDir::new("claims-where");
        t.write(
            "d.json",
            r#"{"l": [{"s": {"status": "pass"}}, {"s": {"status": 1.0}},
                    {"s": {"status": true}}, {"s": {"status": 1}}, {}, {"s": null}]}"#,
        );
        // 复合值单独一份：它不是「这一项不参与比较」，而是整条引用作废（下面专配）。
        // 混在同一份数据里会让三条正常路径全部拿不到计数，看不出等值比较本身对不对。
        t.write("p.json", r#"{"l": [{"s": {"status": [1]}}]}"#);
        // `str(1.0)` 是 "1.0"、`str(1)` 是 "1"：两者不互相命中。
        assert_eq!(count_where(&t.path, "d.json#l.s.status=pass").unwrap(), 1);
        assert_eq!(count_where(&t.path, "d.json#l.s.status=1.0").unwrap(), 1);
        assert_eq!(count_where(&t.path, "d.json#l.s.status=1").unwrap(), 1);
        assert_eq!(count_where(&t.path, "d.json#l.s.status=True").unwrap(), 1);
        assert_eq!(count_where(&t.path, "d.json#l.s.status=nope").unwrap(), 0);
        // 复合值：python 会算 `str([1]) == "[1]"` 并有机会命中，我们让整条引用直接红。
        // 不取「跳过这一项」是因为跳过会假绿：基准数 1 / 本文数 0 时两边都不报错。
        let err = count_where(&t.path, "p.json#l.s.status=x").unwrap_err();
        assert!(
            matches!(&err, RefFail::Bad(m) if m.contains("list")),
            "复合值不参与比较，但要说出为什么：{err:?}"
        );
        for bad in ["d.json#l.s.status", "d.json#l=pass", "d.json#=pass"] {
            assert!(
                matches!(count_where(&t.path, bad), Err(RefFail::Bad(_))),
                "{bad} 的写法必须被拒"
            );
        }
        assert!(
            matches!(
                count_where(&t.path, "d.json#top.status=pass"),
                Err(RefFail::Bad(_))
            ),
            "数组键不存在时走「不是数组」"
        );
    }

    /// glob 的三条语义：通配段不碰隐藏名、字符类不跨 `/`、没有 `**` 递归。
    /// 数值来自 `.workbuddy/claims-cases.py` 那张 22 行实测表（同一棵树）。
    #[test]
    fn glob_hidden_and_separator_rules() {
        let t = crate::TempDir::new("claims-glob2");
        t.write("f001.md", "");
        t.write("sub/s0.md", "");
        t.write(".hidden/h000.md", "");
        std::fs::create_dir_all(t.join("g001")).unwrap();
        assert_eq!(glob_count(&t.path, "*", false), 1, "通配段看不见 .hidden");
        assert_eq!(
            glob_count(&t.path, ".*/*", false),
            1,
            "模式自己以 . 开头才认"
        );
        assert_eq!(
            glob_count(&t.path, "*/*.md", false),
            1,
            "只有一层深的 s0.md"
        );
        assert_eq!(glob_count(&t.path, "sub/**/*.md", false), 0, "没有递归语义");
        assert_eq!(glob_count(&t.path, "g*", true), 1, "dircount 数目录");
        assert_eq!(
            glob_count(&t.path, "g*", false),
            0,
            "同一模式在 count 下是 0"
        );
    }

    /// 三条打印路径互不相通：整数千分位、比值**不带**千分位、非整浮点走 `%g`。
    /// 中间那条是「顺手写对」最常犯的错——给比值也加上分组，`19830/24322` 就变成
    /// `19,830/24,322`，正文里的写法当场全错。
    #[test]
    fn expected_text_three_print_paths() {
        let t = crate::TempDir::new("claims-print");
        t.write(
            "v.json",
            r#"{"a": 19830, "b": 24322, "f": 123456.78, "z": 100000.5}"#,
        );
        assert_eq!(expected_text(&t.path, "v.json#a").unwrap(), "19,830");
        assert_eq!(
            expected_text(&t.path, "v.json#f").unwrap(),
            "123457",
            "%g 只留六位有效数字"
        );
        assert_eq!(
            expected_text(&t.path, "v.json#z").unwrap(),
            "100000",
            "%g 只留六位有效数字，且平局取偶（100000.5 → 100000）"
        );
        assert_eq!(
            expected_text(&t.path, "v.json#a / v.json#b").unwrap(),
            "19830/24322",
            "比值这条不加千分位"
        );
    }

    /// 百分数要两个引用，且分母为 0 单独报。`False == 0` 在 python 里为真，所以
    /// 分母是 JSON `false` 时也算 0——那条判据写在 [`py_eq_zero`]。
    #[test]
    fn percent_requires_two_refs_and_nonzero_denominator() {
        let t = crate::TempDir::new("claims-pct");
        t.write("v.json", r#"{"a": 51, "b": 400, "z": 0, "f": false}"#);
        assert_eq!(
            expected_text(&t.path, "v.json#a / v.json#b %").unwrap(),
            "12.8%"
        );
        for arg in [
            "v.json#a %",
            "v.json#a / v.json#z %",
            "v.json#a / v.json#f %",
        ] {
            assert!(
                matches!(expected_text(&t.path, arg), Err(RefFail::Bad(_))),
                "{arg} 必须红"
            );
        }
    }

    /// `normalize` 的 `\s` 是 CPython 那一套，比 `char::is_whitespace()` 多 `\x1c-\x1f`。
    #[test]
    fn normalize_drops_python_whitespace() {
        assert_eq!(normalize("30\u{1c}/ 30\u{85}"), "30/30");
        assert_eq!(normalize("a\u{2028}b\u{2029}c"), "abc");
        assert!(!is_py_space('a') && is_py_space('\u{1c}'));
    }

    /// 补齐按**码点**数，且只补不截（python 的 `{s:<12}` 对超长串是原样输出）。
    /// 按字节数会让一条中文标题少补八个空格，`--list` 的列就整体错位。
    #[test]
    fn pad_left_counts_codepoints_not_bytes() {
        assert_eq!(pad_left("非我方", 7), "非我方    ");
        assert_eq!(pad_left("24,322", 12), "24,322      ");
        // 九个码点 = 二十七个字节：按字节数就不补，`--list` 的这一列会往左塌三格。
        assert_eq!(pad_left("超过十二个字符的串", 12), "超过十二个字符的串   ");
        assert_eq!(pad_left("一", 12), "一           ");
        assert_eq!(pad_left("机核", 7), "机核     ");
    }

    /// Nd 兜底：同一个字符只报一条（否则一段全角数字会刷出十行同样的话）。
    #[test]
    fn odd_digits_dedupes_in_appearance_order() {
        let b = chars("２２１２");
        assert_eq!(odd_digits(&b), ['２', '１']);
        assert!(odd_digits(&chars("24,322")).is_empty());
    }

    /// 退码形状：缺文档 = 2（环境问题），不是 0（通过）。这条与 `--selftest` 末尾那一例
    /// 是一对——单测在这里钉住「不会把没材料报成全对」。
    #[test]
    fn missing_doc_exits_two_not_zero() {
        let t = crate::TempDir::new("claims-nodoc");
        assert_eq!(cli(&[format!("--root={}", t.path.display())]), 2);
    }

    #[test]
    fn the_cli_selftest_passes() {
        assert_eq!(
            selftest(),
            0,
            "`check-claims --selftest` 是判据表的真源，红了就是分叉"
        );
    }
}
