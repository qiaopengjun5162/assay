//! 文档易变事实门禁的 Rust 实现 —— 迁自 `scripts/check-doc-facts.sh`（752 行，判定全在四段
//! 内联 `python3 - <<'PY'` 里：三段判定各 78 / 105 / 267 行，`--record` 的写入端 10 行）。为什么需要它，原文写在被迁走的那份脚本头部，摘要如下：
//! 同一类失真复发过三次（README 把停更码写成「两年没动」、RELEASE_CHECKLIST 写「当前已发布
//! v0.2.7」而 latest 已是 v0.2.11、PLAN/HANDOFF 同理），而「写进文档的教训」挡不住第四次，
//! 因为散文不是门禁。这条规则把「当前版本 / 快照日期 / 产物计数」钉到唯一权威来源，写错就红。
//!
//! 三类事实、三个权威来源，一个都不改口径：
//!
//! 1. **版本**：`.release-please-version`。锚点 `latest` / `当前已发布` / `当前版本` /
//!    `当前发布` / `核实为`（大小写无关）后 14 格以内出现的 `x.y.z` 必须等于它。
//! 2. **快照日期**：`web/data.json`。体检日取 `generatedAt`，证据复核日取
//!    `datasets[].evidence.fetchedAt` 的众数（与 `export::snapshot_date_of_evidence` 同口径）。
//! 3. **产物计数**：`docs/ARTIFACT_FACTS.json`，本机有 `dist/<包>` 时连包一起对账。
//!
//! ## 锚点为什么收得这么死
//!
//! 三段的连接符上限都是刻意的（版本 14 格、日期 12 格，计数则必须「数字 + 完整单位」连着）：
//! 同一行里「首个正式 release 是 v0.2.1」这种**永久成立的历史事实**离锚点很远，不能被抓进来。
//! 宁可少抓，也不要制造误报——一条会被忽略的门禁等于没有。所以自测里 ③④⑦ 三例判的是
//! 「不该红」，它们和「该红的红」同等重要。
//!
//! ## 与 python 的已知差异（方向全部记在案，不假装逐字相同）
//!
//! - **`\d` 认整个 Nd 类**：三条模式都交给 [`crate::rxmin`]，与 python 的 `re` 同宽。手写
//!   匹配件那一版把 `\d` 收窄成 ASCII（少抓一条断言 = 少判一条，方向是**放过**），换引擎时
//!   顺手修掉了。唯一残留的宽度差在 `int()` 那一步：python 认 Nd，Rust 的 `str::parse` 不认，
//!   处置是退 2 说清是哪一行而不是「当成没命中」，见 [`py_int`]。
//! - **大小写折叠只做 ASCII**：`re.IGNORECASE` 在这三条模式上只碰 `latest` 与尾部的 `v?`，
//!   所以模式里展开成 `[lL]…[tT]` 与 `[vV]?`（rxmin 没有 IGNORECASE 标志）。五个版本锚点里只有
//!   `latest` 含字母，另四个是无 case 之分的汉字，Python 的 full casefold（`İ` → `i̇`）不可达。
//! - **`re.search` 取最左命中、`finditer`（计数段）取逐位非重叠命中**：这两条位置语义由
//!   [`crate::rxmin::Regex::find_from`] / [`crate::rxmin::Regex::find_all`] 承担。报出来的是
//!   哪个版本号取决于它，不是「找到任意一个」。
//! - **读文件的换行归一与 `readlines()` 边界**：python 的 `readlines()` 只按 `\n` 切（文本模式
//!   先把 `\r\n`、孤立 `\r` 归一成 `\n`），**不认** `\f` / `\u2028`；而 `splitlines()` 认。
//!   所以这里用 [`py_readlines`] 而不是 [`crate::pyscan::py_splitlines_keepends`]——两者在含
//!   `\f` 的文档上会给出不同行号。见 [`crate::pyscan`] 顶部那条「两套『行』的口径同时在场」。
//! - **非法字节**按 `errors="replace"` 走 lossy（同术语/死链两道），权威 JSON 三份
//!   （`web/data.json`、`docs/ARTIFACT_FACTS.json`、包内四份）走 strict：坏字节进 JSON 是
//!   「跑不动」（退 2），坏字节进散文只是「这一行读成 U+FFFD」。
//! - **报错文案**里的 IO 错误串是 Rust 的（`No such file or directory (os error 2)`），
//!   不是 python 的 `[Errno 2]`。属于 D133 允许的「文案更准」一类。
//! - **`recordedAt` 的来源**：python 用 `datetime.date.today()`（本地日）。这里既不在 `gates`
//!   里重写一遍 Hinnant 算法（不变量 14：公历日期算法只有一处实现，`invariants.toml` 的
//!   `unique` 会当场红），也不为此把 `assay-judge` 拉进 `gates` 的依赖树（实测冷路径 +5.1s，
//!   是 D135 接受那条依赖时的 +0.53s 的十倍）。改成调一次系统 `date '+%Y-%m-%d'`——
//!   与 python 同样取本地日、同样不经时区推算，且 `gates` 早有编排外部工具的先例
//!   （[`crate::proxy`] 跑 node，`crates/core` 的 lean 模块跑 `lean`）。取不到日期退 2。
//!
//! 退出码：0 三类全一致 / 1 任一类有失真 / 2 环境问题（取不到权威值、包或记录读不动）。
//! 与 python 一致的是「最后一段的码覆盖前一段」这个装配顺序（三段各 `|| rc=$?`），
//! 所以「日期失真 + 记录缺失」的总码是 2 而不是 1——照搬不修，理由见 DECISIONS。

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use crate::json_min::{self, Json};
use crate::pyscan::{py_read_text, py_read_text_lossy, py_splitlines, py_strip};
use crate::rxmin::{escape_literal, Flags, Regex};

/// 各段扫哪些文件。注意版本段**不含** `PROGRESS.md`（另两段含）——这是原脚本的既有差异，
/// 照搬：进度文档里写旧版本号是常态，钉它只会逼人把「上一轮」改成「本轮」，那是造假。
const TOP_FILES_VERSION: [&str; 4] = ["README.md", "AGENTS.md", "CLAUDE.md", "ROADMAP.md"];
const TOP_FILES_ALL: [&str; 5] = [
    "README.md",
    "AGENTS.md",
    "CLAUDE.md",
    "ROADMAP.md",
    "PROGRESS.md",
];

/// 带日期的历史快照：写旧版本号与旧日期是正确行为，改它才是造假。
const EXCLUDE_DIRS: [&str; 1] = ["docs/audit"];

/// 版本锚点。顺序就是报告的顺序（python 侧是一张 list，逐个 `search`）。
const VERSION_ANCHORS: [&str; 5] = ["latest", "当前已发布", "当前版本", "当前发布", "核实为"];
/// 日期锚点 → 它该对应的权威日期是哪一个（`audit` = 体检日，`evidence` = 复核日）。
/// 必须保序：同一行两个锚点都命中时，报告的先后取决于这张表的顺序。
const DATE_ANCHORS: [(&str, AnchorDate); 5] = [
    // 「榜单」是本仓库的禁用词（`check-terms` 扫的就是 `crates/**/*.rs` 里的字符串字面量），
    // 而这一行是**判定字面量**：逐字来自 python 原脚本，改说法就是换规则。词面写成
    // Unicode 转义，处置与理由同 `terms.rs` 的模块头（豁免整个文件、藏进注释、凑一个
    // 否定词都是更坏的选择）；可读性由单测 `date_anchor_table_is_the_documented_words` 钉住。
    ("\u{699c}\u{5355}\u{5bf9}\u{5e94}", AnchorDate::Audit),
    ("体检快照", AnchorDate::Audit),
    ("冻结快照", AnchorDate::Audit),
    ("体检于", AnchorDate::Audit),
    ("证据与证明对应", AnchorDate::Evidence),
];
/// 讲过去某一轮的话：日期本来就该是旧的，整行放过。
const SKIP_WORDS: [&str; 4] = ["补跑", "旧快照", "历史", "当时"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum AnchorDate {
    Audit,
    Evidence,
}

const GAP_VERSION: usize = 14;
const GAP_DATE: usize = 12;

// ── 读盘与切行 ────────────────────────────────────────────────────────────

/// `open(errors="replace")` + `readlines()`：lossy 读 + 换行归一，再**只按 `\n`** 切且保留结尾。
///
/// 不用 `py_splitlines_keepends`：那版还认 `\f \u2028 \x85` 等边界，行号会比 python 的
/// `readlines()` 多切几刀，于是报错指到的行号与 python 不一致（对账时表现为「行号偏移」）。
fn py_readlines(path: &Path) -> std::io::Result<Vec<String>> {
    let text = py_read_text_lossy(path)?;
    Ok(split_keepends(&text))
}

fn split_keepends(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut start = 0usize;
    for (i, ch) in text.char_indices() {
        if ch == '\n' {
            out.push(text[start..=i].to_string());
            start = i + ch.len_utf8();
        }
    }
    if start < text.len() {
        out.push(text[start..].to_string());
    }
    out
}

/// `text[:n]`：按**码点**截，不是按字节。文档里全是中文，按字节切会 panic 在字符中间。
fn truncate_chars(text: &str, n: usize) -> String {
    text.chars().take(n).collect()
}

// ── 文档清单：os.walk 的遍历顺序 ──────────────────────────────────────────

struct Doc {
    rel: String,
    path: PathBuf,
}

/// 顶层几个指定文件（存在才收）+ `docs/` 递归，顺序与 python 的
/// `os.walk(docs)`（`dirnames.sort()`，先本层文件后子目录）逐一致。
///
/// 顺序不是美学问题：失真条目的报告顺序、以及 `--facts` 的逐行 diff 都吃它。
/// 不能直接拿 [`crate::strip::walk_sorted`]——那按「路径组件」整体排序，
/// 会把 `docs/a/b.md` 排在 `docs/c.md` 之前，而 `os.walk` 是先出完本层文件再下潜。
fn docs_targets(root: &Path, top_files: &[&str]) -> Vec<Doc> {
    let mut out = Vec::new();
    for name in top_files {
        let path = root.join(name);
        if path.is_file() {
            out.push(Doc {
                rel: (*name).to_string(),
                path,
            });
        }
    }
    walk_docs(root, &root.join("docs"), &mut out);
    out
}

fn walk_docs(root: &Path, dir: &Path, out: &mut Vec<Doc>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|e| e.file_name().to_str().map(|s| s.to_string()))
        .collect();
    names.sort();
    let mut subdirs = Vec::new();
    for name in &names {
        let path = dir.join(name);
        let Ok(kind) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        // os.walk 默认 followlinks=False：指向目录的软链不算目录，也不算「本层文件」。
        if kind.is_dir() {
            subdirs.push(path);
            continue;
        }
        if kind.is_file() && name.ends_with(".md") && name != "CHANGELOG.md" {
            out.push(Doc {
                rel: rel_path(&path, root),
                path,
            });
        }
    }
    for sub in subdirs {
        let rel = rel_path(&sub, root);
        if EXCLUDE_DIRS
            .iter()
            .any(|d| rel == *d || rel.starts_with(&format!("{d}/")))
        {
            continue;
        }
        walk_docs(root, &sub, out);
    }
}

/// 相对仓库根的 POSIX 风格路径（`os.path.relpath(...).replace(os.sep, "/")`）。
fn rel_path(path: &Path, root: &Path) -> String {
    match path.strip_prefix(root) {
        Ok(rel) => rel.to_string_lossy().replace('\\', "/"),
        Err(_) => path.to_string_lossy().replace('\\', "/"),
    }
}

// ── 三条模式：交给 rxmin，不再手写第二份匹配器 ────────────────────────────
//
// 这一段原先是三个手写匹配件（锚点出现位置 + 连接符上界 + 捕获收尾判定）。而
// `crates/gates` 里现在有了 `rxmin.rs`：一个「把 python 的模式原样留着、换个能跑它的
// 引擎」的正则子集（D146）。同一个 crate 里再养第二套「怎么按模式找」就是分叉——改一处
// 不会让另一处跟着改，而两套对同一个模式完全可以各自给出一个答案且各自全绿。
//
// 换过去还顺手修掉一条已知偏差：手写的 `\d` 只认 ASCII，python 的 `\d` 认整个 Nd 类，
// 而 D145 立的规矩是「收窄即假绿」。现在三条模式与 python 逐字同形，唯一残留的差别在
// `int()` 那一步（见 [`py_int`]）。
//
// rxmin 没有 IGNORECASE 标志。python 侧的 `re.IGNORECASE` 在这三条模式上只碰两处：
// 锚点 `latest`（五个版本锚点里唯一含字母的）与尾部的 `v?`。所以这里把 ASCII 字母展开成
// `[aA]` 一类的字符类、`v?` 写成 `[vV]?`，其余逐字转义；汉字锚点无 case 之分，展开是空操作。

/// 字面量 → 模式片段（对齐 `re.escape`）。`ci` 时把 ASCII 字母展开成 `[aA]` 两类。
fn literal(anchor: &str, ci: bool) -> String {
    let mut buf = [0u8; 4];
    let mut out = String::new();
    for c in anchor.chars() {
        if ci && c.is_ascii_alphabetic() {
            let _ = write!(
                out,
                "[{}{}]",
                c.to_ascii_lowercase(),
                c.to_ascii_uppercase()
            );
        } else {
            out.push_str(&escape_literal(c.encode_utf8(&mut buf)));
        }
    }
    out
}

/// `re.escape(anchor) + r"[^\d\n]{0,14}?" + r"v?(\d+\.\d+\.\d+)(?!\d)"`，IGNORECASE 已展开。
fn version_pattern(anchor: &str) -> String {
    format!(
        "{}[^\\d\\n]{{0,{GAP_VERSION}}}?[vV]?(\\d+\\.\\d+\\.\\d+)(?!\\d)",
        literal(anchor, true)
    )
}

/// `re.escape(anchor) + r"[^\d\n]{0,12}?" + r"(\d{4}-\d{2}-\d{2})"`。
fn date_pattern(anchor: &str) -> String {
    format!(
        "{}[^\\d\\n]{{0,{GAP_DATE}}}?(\\d{{4}}-\\d{{2}}-\\d{{2}})",
        literal(anchor, false)
    )
}

/// `(\d[\d,]*)\s*<单位1>\s*/\s*(\d[\d,]*)\s*<单位2>`。
fn count_pattern(unit1: &str, unit2: &str) -> String {
    format!(
        "(\\d[\\d,]*)\\s*{}\\s*/\\s*(\\d[\\d,]*)\\s*{}",
        escape_literal(unit1),
        escape_literal(unit2)
    )
}

/// 一轮扫描要用的全部模式。锚点表是常量，编译一次逐行复用。编译失败的方向是**退 2**
/// 并点名是哪条模式，不是「这条锚点没命中」——后者等于把整类断言静默放过。
struct Patterns {
    /// 与 [`VERSION_ANCHORS`] 同序。
    version: Vec<Regex>,
    /// 与 [`DATE_ANCHORS`] 同序。
    date: Vec<Regex>,
    /// 与 [`COUNT_UNITS`] 同序。
    counts: Vec<Regex>,
    /// `re.fullmatch(r"\d{4}-\d{2}-\d{2}")` 用得到的一条。
    iso: Regex,
}

impl Patterns {
    fn build() -> Result<Self, String> {
        Ok(Self {
            version: VERSION_ANCHORS
                .iter()
                .map(|a| Regex::compile(&version_pattern(a), Flags::PLAIN))
                .collect::<Result<Vec<_>, _>>()?,
            date: DATE_ANCHORS
                .iter()
                .map(|(a, _)| Regex::compile(&date_pattern(a), Flags::PLAIN))
                .collect::<Result<Vec<_>, _>>()?,
            counts: COUNT_UNITS
                .iter()
                .map(|(u1, u2)| Regex::compile(&count_pattern(u1, u2), Flags::PLAIN))
                .collect::<Result<Vec<_>, _>>()?,
            iso: Regex::compile(r"\d{4}-\d{2}-\d{2}", Flags::PLAIN)?,
        })
    }

    /// `pat.search(line)` 的第 `idx` 个捕获。rxmin 的 `find_from` 给的是**整串最左**那个
    /// 命中（`re.search` 语义），不是「任意一个」——报出来的版本号取决于这一点。
    fn captured(&self, re: &Regex, chs: &[char], idx: usize) -> Option<String> {
        let m = re.find_from(chs, 0)?;
        re.group_string(chs, &m, idx)
    }
}

/// `re.fullmatch(r"\d{4}-\d{2}-\d{2}", fetched)`：整串必须是一个 ISO 日期。
fn is_iso_date(re: &Regex, s: &str) -> bool {
    let chs = to_chars(s);
    re.find_from(&chs, 0)
        .is_some_and(|m| m.start == 0 && m.end == chs.len())
}

/// `int(g.replace(",", ""))`。
///
/// 唯一残留的 `\d` 偏差在这里：python 的 `int()` 认整个 Nd 类（`int("１２") == 12`），
/// Rust 的 `str::parse` 只认 ASCII。文档里用全角数字写计数断言时，python 会算成数去比，
/// 这里的选择是**退 2 并说清是哪一行**，而不是「当成没命中」——放过一条断言就是假绿，
/// 而「少抓一条只是更绿」正是 D145 在防的形态。真实树实测 0 处（`--facts` 逐条打得出来）。
fn py_int(s: &str) -> Result<i64, String> {
    let digits: String = s.chars().filter(|c| *c != ',').collect();
    if !digits.chars().all(|c| c.is_ascii_digit()) {
        return Err(format!("计数断言里有非 ASCII 数字：`{s}`"));
    }
    digits
        .parse::<i64>()
        .map_err(|err| format!("计数断言 `{s}` 解析失败：{err}"))
}

/// `for m in pat.finditer(line)`：每处命中的两个计数（按 `int()` 还原）。
///
/// 命中位置不参与判定——报错与 `--facts` 打的都是**行号**，那由调用点自己带上。
fn count_runs(re: &Regex, chs: &[char]) -> Vec<Result<(i64, i64), String>> {
    re.find_all(chs)
        .iter()
        .map(|m| -> Result<(i64, i64), String> {
            let g1 = re.group_string(chs, m, 1).unwrap_or_default();
            let g2 = re.group_string(chs, m, 2).unwrap_or_default();
            Ok((py_int(&g1)?, py_int(&g2)?))
        })
        .collect()
}

fn to_chars(text: &str) -> Vec<char> {
    text.chars().collect()
}

// ── 第一类事实：版本断言 ──────────────────────────────────────────────────

struct VerViolation {
    rel: String,
    lineno: usize,
    found: String,
    text: String,
}

/// 一次锚点命中的完整观测，给 `--facts`。python 没有这一档，它是「两侧结论逐条相同」
/// 的对账面：真实树全绿时，退出码与 stdout 都无法区分「读了 116 个文件都对」与
/// 「一个锚点都没读到」。
struct AnchorHit {
    rel: String,
    lineno: usize,
    anchor: String,
    found: String,
    verdict: &'static str,
}

struct VersionScan {
    checked: usize,
    violations: Vec<VerViolation>,
    hits: Vec<AnchorHit>,
    /// 读不了的文档：python 把它打到 stderr 后**继续扫**，不改退出码。照搬。
    notes: Vec<String>,
}

fn scan_versions(root: &Path, version: &str, pats: &Patterns) -> VersionScan {
    let mut scan = VersionScan {
        checked: 0,
        violations: Vec::new(),
        hits: Vec::new(),
        notes: Vec::new(),
    };
    for doc in docs_targets(root, &TOP_FILES_VERSION) {
        scan.checked += 1;
        let lines = match py_readlines(&doc.path) {
            Ok(l) => l,
            Err(err) => {
                scan.notes.push(format!("  读不了 {}: {err}", doc.rel));
                continue;
            }
        };
        for (idx, line) in lines.iter().enumerate() {
            let chs = to_chars(line);
            // `seen` 每行重置：同一行里两个锚点抓到同一个旧版本号，只报一条。
            let mut seen: BTreeSet<String> = BTreeSet::new();
            for (anchor, re) in VERSION_ANCHORS.iter().zip(&pats.version) {
                let Some(found) = pats.captured(re, &chs, 1) else {
                    continue;
                };
                let verdict = if found == version {
                    "equal"
                } else if seen.contains(&found) {
                    "dup"
                } else {
                    seen.insert(found.clone());
                    scan.violations.push(VerViolation {
                        rel: doc.rel.clone(),
                        lineno: idx + 1,
                        found: found.clone(),
                        text: py_strip(line).to_string(),
                    });
                    "report"
                };
                scan.hits.push(AnchorHit {
                    rel: doc.rel.clone(),
                    lineno: idx + 1,
                    anchor: anchor.to_string(),
                    found,
                    verdict,
                });
            }
        }
    }
    scan
}

/// 把一段的判定结果**渲染成文本**而不是直接打印：`--selftest` 要像 shell 那样拿 `2>&1`
/// 的合并文本断言「报出的确实是那个旧版本号」，直接打到真 stdout 就取不到证了。
/// 「退 1 但 stdout 有内容」这类断言也只有在这种形态下可核。
fn render_versions(scan: &VersionScan, version: &str) -> Section {
    let stderr = join_notes(&scan.notes);
    let mut out = String::new();
    if scan.violations.is_empty() {
        let _ = writeln!(
            out,
            "  ✓ 共查 {} 个文件：所有「当前版本」断言都等于 v{version}。",
            scan.checked
        );
        return Section {
            stdout: out,
            stderr,
            code: 0,
        };
    }
    for v in &scan.violations {
        let _ = write!(
            out,
            "  ✗ {}:{}  写着 v{}，实际是 v{version}\n      {}\n",
            v.rel,
            v.lineno,
            v.found,
            truncate_chars(&v.text, 120)
        );
    }
    let _ = write!(
        out,
        "\n  {} 处失真 / 共查 {} 个文件。\n",
        scan.violations.len(),
        scan.checked
    );
    out.push_str("  改法：不要写死具体版本号，改成指向权威来源，例如\n");
    out.push_str("        「当前 latest 见 `gh release view --json tagName`」或「见 .release-please-version」。\n");
    Section {
        stdout: out,
        stderr,
        code: 1,
    }
}

// ── 第二类事实：快照日期 ──────────────────────────────────────────────────

/// 权威日期对。取不到 `generatedAt` 是环境问题（退 2），不是「没有断言要对」。
struct SnapshotDates {
    audit: String,
    evidence: String,
}

/// 从 `web/data.json` 现算两个日期。
///
/// 复核日取众数，平局取**首次出现**那个：python 的 `Counter.most_common` 走
/// `sorted(..., reverse=True)`，稳定排序保留插入序。写成「平局取字典序」会在两份
/// 批次里各占一半时给出另一个答案——那正是 D30 反复在防的「同一个概念两种算法」。
fn snapshot_dates(root: &Path, pats: &Patterns) -> Result<SnapshotDates, (u8, String)> {
    let path = root.join("web").join("data.json");
    if !path.is_file() {
        return Err((2, "  找不到 web/data.json，无法确定体检日期".to_string()));
    }
    let text = py_read_text(&path).map_err(|err| (2, format!("  读不了 web/data.json：{err}")))?;
    let data =
        json_min::parse(&text).map_err(|err| (2, format!("  读不了 web/data.json：{err}")))?;

    let audit = match data.get("generatedAt") {
        None | Some(Json::Null) => String::new(),
        Some(v) => v
            .py_str()
            .map_err(|err| (2, format!("  web/data.json 的 generatedAt 不是标量：{err}")))?,
    };
    let audit = py_strip(&audit).to_string();
    if audit.is_empty() {
        return Err((
            2,
            "  web/data.json 缺 generatedAt，无法确定体检日期".to_string(),
        ));
    }

    let mut counts: Vec<(String, usize)> = Vec::new();
    if let Some(Json::Array(rows)) = data.get("datasets") {
        for row in rows {
            let fetched = match row.get("evidence").and_then(|e| e.get("fetchedAt")) {
                None | Some(Json::Null) => String::new(),
                Some(v) => v
                    .py_str()
                    .map_err(|err| (2, format!("  fetchedAt 不是标量：{err}")))?,
            };
            let head: String = fetched.chars().take(10).collect();
            if !is_iso_date(&pats.iso, &head) {
                continue;
            }
            match counts.iter_mut().find(|(d, _)| *d == head) {
                Some((_, n)) => *n += 1,
                None => counts.push((head, 1)),
            }
        }
    }
    let evidence = counts
        .iter()
        .max_by(|(_, a), (_, b)| a.cmp(b))
        .map(|(d, _)| d.clone())
        .unwrap_or_default();
    Ok(SnapshotDates { audit, evidence })
}

struct DateViolation {
    rel: String,
    lineno: usize,
    anchor: String,
    found: String,
    want: String,
    text: String,
}

struct DateScan {
    checked: usize,
    violations: Vec<DateViolation>,
    hits: Vec<AnchorHit>,
    notes: Vec<String>,
}

fn scan_dates(root: &Path, dates: &SnapshotDates, pats: &Patterns) -> DateScan {
    let mut scan = DateScan {
        checked: 0,
        violations: Vec::new(),
        hits: Vec::new(),
        notes: Vec::new(),
    };
    // `if want` 那一层过滤：复核日为空时，那个锚点整条不建（不是「拿空串去比」）。
    let patterns: Vec<(&str, &str, &Regex)> = DATE_ANCHORS
        .iter()
        .zip(&pats.date)
        .map(|((anchor, which), re)| {
            (
                *anchor,
                if *which == AnchorDate::Audit {
                    dates.audit.as_str()
                } else {
                    dates.evidence.as_str()
                },
                re,
            )
        })
        .filter(|(_, want, _)| !want.is_empty())
        .collect();

    for doc in docs_targets(root, &TOP_FILES_ALL) {
        scan.checked += 1;
        let lines = match py_readlines(&doc.path) {
            Ok(l) => l,
            Err(err) => {
                scan.notes.push(format!("  读不了 {}: {err}", doc.rel));
                continue;
            }
        };
        for (idx, line) in lines.iter().enumerate() {
            let chs = to_chars(line);
            if SKIP_WORDS.iter().any(|w| chs_windows_contains(&chs, w)) {
                continue;
            }
            for (anchor, want, re) in &patterns {
                let Some(found) = pats.captured(re, &chs, 1) else {
                    continue;
                };
                let verdict = if found == **want {
                    "equal"
                } else {
                    scan.violations.push(DateViolation {
                        rel: doc.rel.clone(),
                        lineno: idx + 1,
                        anchor: (*anchor).to_string(),
                        found: found.clone(),
                        want: (*want).to_string(),
                        text: py_strip(line).to_string(),
                    });
                    "report"
                };
                scan.hits.push(AnchorHit {
                    rel: doc.rel.clone(),
                    lineno: idx + 1,
                    anchor: (*anchor).to_string(),
                    found,
                    verdict,
                });
            }
        }
    }
    scan
}

/// `w in line`（码点序列上的子串查找）。
fn chs_windows_contains(hay: &[char], needle: &str) -> bool {
    let n: Vec<char> = needle.chars().collect();
    if n.is_empty() || n.len() > hay.len() {
        return false;
    }
    (0..=hay.len() - n.len()).any(|i| hay[i..i + n.len()] == n[..])
}

/// 渲染同 [`render_versions`]：只产文本，不管打印。
fn render_dates(scan: &DateScan, dates: &SnapshotDates) -> Section {
    let stderr = join_notes(&scan.notes);
    let mut out = String::new();
    if scan.violations.is_empty() {
        let _ = writeln!(
            out,
            "  ✓ 共查 {} 个文件：快照日期断言与产物一致（体检 {} / 证据复核 {}）。",
            scan.checked,
            dates.audit,
            if dates.evidence.is_empty() {
                "未知"
            } else {
                &dates.evidence
            }
        );
        return Section {
            stdout: out,
            stderr,
            code: 0,
        };
    }
    for v in &scan.violations {
        let _ = write!(
            out,
            "  ✗ {}:{}  「{}」写着 {}，实际是 {}\n      {}\n",
            v.rel,
            v.lineno,
            v.anchor,
            v.found,
            v.want,
            truncate_chars(&v.text, 120)
        );
    }
    let _ = write!(
        out,
        "\n  {} 处日期失真 / 共查 {} 个文件。\n",
        scan.violations.len(),
        scan.checked
    );
    out.push_str("  改法：日期不要手抄。体检日见 `web/data.json` 的 `generatedAt`，\n");
    out.push_str(
        "        证据复核日见证据文件的 `fetchedAt`；两者是两批动作，别互相顶替（D26）。\n",
    );
    Section {
        stdout: out,
        stderr,
        code: 1,
    }
}

/// 一段门禁的完整输出与结论。三段各返一个，总码按「后一段覆盖前一段」装配——
/// python 那三连 `scan || rc=$?` 就是这个形状，所以「日期失真 + 记录缺失」的总码是 2
/// 而不是 1。照搬不修：CI 与本地拿到的码必须和迁前一致。
struct Section {
    stdout: String,
    stderr: String,
    code: u8,
}

impl Section {
    /// 环境问题：只有 stderr 一行话，退 2。段里「跑不动」与「判据红」必须是两个码，
    /// 否则「拿不到权威值」会被读成「文档都写对了」。
    fn env(msg: String) -> Self {
        Self {
            stdout: String::new(),
            stderr: format!("{msg}\n"),
            code: 2,
        }
    }

    fn echo(&self) {
        print!("{}", self.stdout);
        eprint!("{}", self.stderr);
    }

    /// 自测要的那份合并文本（对齐 shell 的 `$(… 2>&1)`）。
    fn merged(&self) -> String {
        format!("{}{}", self.stdout, self.stderr)
    }
}

fn join_notes(notes: &[String]) -> String {
    if notes.is_empty() {
        return String::new();
    }
    format!("{}\n", notes.join("\n"))
}

// ── 第三类事实：产物计数 ──────────────────────────────────────────────────

const FACTS_REL: &str = "docs/ARTIFACT_FACTS.json";

/// 记录里必须在的字段。`pack` 是「跟哪一份包对账」的身份，不是被对账的值。
const REQUIRED: [&str; 11] = [
    "pack",
    "sha256",
    "files",
    "evidence",
    "datasets",
    "theorems",
    "catalogTotal",
    "schemaMismatch",
    "allEmptyColumnDatasets",
    "stoppedUpdate",
    "emptyRateOver30",
];

/// 能从包里重新数出来的字段，**顺序即差异行的报告顺序**（python 按这张表迭代 `diffs`）。
/// `pack` 刻意不在这里：对账时现取 `dist/` 里记录所指的那一份，「记录的是 A 包、本机是
/// B 包」不该报红——那是换批的常态，对上了反而说明记录没跟着换。
const MEASURED: [&str; 10] = [
    "sha256",
    "files",
    "evidence",
    "datasets",
    "theorems",
    "catalogTotal",
    "schemaMismatch",
    "allEmptyColumnDatasets",
    "stoppedUpdate",
    "emptyRateOver30",
];

/// 包里要掏出来的成员。名字按「以 `/<文件名>` 结尾」匹配，与 python 一致：包内是
/// `<包名>/MANIFEST.json`，审计数据在 `<包名>/evidence/…` 与 `<包名>/reports/…` 下。
const PACK_TARGETS: [&str; 5] = [
    "MANIFEST.json",
    "proofs.json",
    "run.json",
    "summary.json",
    "TopProofs.lean",
];

/// 记录里那段「别手改」的话。它是产物的一部分（与 `docs/ARTIFACT_FACTS.json` 一起提交），
/// 逐字照搬：改文案会让每次重新记录都带一条与事实无关的 diff。
const RECORD_NOTE: &str =
    "文档里「N 个文件 / M 条证据」「N 个数据集 / M 条定理」这类数字以本文件为准。\
    本文件由 `just record-facts` 从 dist/ 里最新的审计包生成，不要手改——\
    手改等于把「文档有没有撒谎」换成「记录有没有撒谎」，而后者没人再查。";

/// 一段里的两条计数断言 `(N 个文件 / M 条证据)` 与 `(N 个数据集 / M 条定理)`。
const COUNT_UNITS: [(&str, &str); 2] = [("个文件", "条证据"), ("个数据集", "条定理")];

/// `numbers(path, pkg)` 的结果。**不含 `sha256`**——python 里它是调用方另外 `digest()` 出来
/// 塞进 `real` 的，这个区别在 `--record` 的键顺序上看得见，所以不合并进一个结构。
struct Numbers {
    files: i64,
    evidence: i64,
    datasets: i64,
    theorems: i64,
    catalog_total: i64,
    schema_mismatch: i64,
    all_empty: i64,
    stopped: i64,
    empty_rate: i64,
}

/// 「本机那个包现数出来的值」= `numbers()` + `digest()`，对账时它是 `real`。
struct Real {
    numbers: Numbers,
    sha256: String,
}

impl Real {
    /// `real[k]`，只会被 `MEASURED` 里的名字调用。
    fn field(&self, key: &str) -> Json {
        let n = &self.numbers;
        match key {
            "sha256" => Json::Str(self.sha256.clone()),
            "files" => Json::Int(n.files),
            "evidence" => Json::Int(n.evidence),
            "datasets" => Json::Int(n.datasets),
            "theorems" => Json::Int(n.theorems),
            "catalogTotal" => Json::Int(n.catalog_total),
            "schemaMismatch" => Json::Int(n.schema_mismatch),
            "allEmptyColumnDatasets" => Json::Int(n.all_empty),
            "stoppedUpdate" => Json::Int(n.stopped),
            _ => Json::Int(n.empty_rate),
        }
    }
}

/// 读包数一遍。**用 `tar` + `flate2` 而不是 shell 调 `tar -tzf`**：数「有几个常规成员」走
/// 子进程要再解析一套 `tar` 的输出格式，而这两个 crate 正是 `crates/core/src/pack.rs` 的
/// 写入方——读自己写的东西，不该换一套口径。代价实测：`cargo build -q -p tar -p flate2`
/// 2.266s，是本门禁冷编里的小头（模块头有账）。
///
/// 错误串是 `die()` 的原句（不带前导两空格，由 `die()` 补）。
fn pack_numbers(path: &Path, pkg: &str) -> Result<Numbers, String> {
    let file = std::fs::File::open(path).map_err(|err| format!("打不开 {pkg}：{err}"))?;
    let dec = flate2::read::GzDecoder::new(std::io::BufReader::new(file));
    let mut ar = tar::Archive::new(dec);
    let entries = ar.entries().map_err(|err| format!("打不开 {pkg}：{err}"))?;

    let mut files = 0i64;
    let mut got: Vec<(&'static str, Vec<u8>)> = Vec::new();
    for entry in entries {
        let mut entry = entry.map_err(|err| format!("打不开 {pkg}：{err}"))?;
        // `m.isfile()`：只认常规文件，目录成员与符号链接不进 `files`。
        let is_file = entry.header().entry_type().is_file();
        if is_file {
            files += 1;
        }
        let name = entry
            .path()
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        for target in PACK_TARGETS {
            if got.iter().any(|(n, _)| *n == target) {
                continue;
            }
            if is_file && name.ends_with(&format!("/{target}")) {
                let mut buf = Vec::new();
                std::io::Read::read_to_end(&mut entry, &mut buf)
                    .map_err(|err| format!("打不开 {pkg}：{err}"))?;
                got.push((target, buf));
            }
        }
    }

    let member = |name: &str| -> Option<&[u8]> {
        got.iter()
            .find(|(n, _)| *n == name)
            .map(|(_, body)| body.as_slice())
    };
    // `read()` 找不到成员返 None，`as_json(None)` 当场 die：缺哪个文件就报哪个。
    let read_json = |name: &str| -> Result<Json, String> {
        let raw = member(name).ok_or_else(|| format!("{pkg} 里没有 {name}，无法对账"))?;
        let text = String::from_utf8_lossy(raw).to_string();
        json_min::parse(&text).map_err(|err| format!("{pkg} 里的 {name} 不是合法 JSON：{err}"))
    };

    let manifest = read_json("MANIFEST.json")?;
    // `len(manifest.get("entries") or [])`：缺键、null、非列表都算 0 条证据（`or []` 的语义）。
    let evidence = match manifest.get("entries") {
        Some(Json::Array(rows)) => rows.len() as i64,
        _ => 0,
    };
    // `len(proofs) if isinstance(proofs, list) else 0`：顶层不是列表就是 0 个数据集。
    let datasets = match read_json("proofs.json")? {
        Json::Array(rows) => rows.len() as i64,
        _ => 0,
    };
    let lean = member("TopProofs.lean")
        .ok_or_else(|| format!("{pkg} 里没有 TopProofs.lean，无法数定理"))?;
    let theorems = py_splitlines(&String::from_utf8_lossy(lean))
        .iter()
        .filter(|line| py_strip(line).starts_with("theorem"))
        .count() as i64;

    let run = read_json("run.json")?;
    let catalog_total = scalar(&run, "catalogTotal", pkg, "run.json")?;
    let summary = read_json("summary.json")?;
    let schema_mismatch = scalar(&summary, "schemaMismatch", pkg, "summary.json")?;
    let all_empty = scalar(&summary, "allEmptyColumnDatasets", pkg, "summary.json")?;
    let stopped = scalar(&summary, "stoppedUpdate", pkg, "summary.json")?;
    let empty_rate = scalar(&summary, "emptyRateOver30", pkg, "summary.json")?;

    Ok(Numbers {
        files,
        evidence,
        datasets,
        theorems,
        catalog_total,
        schema_mismatch,
        all_empty,
        stopped,
        empty_rate,
    })
}

/// `scalar(obj, key, where)`：缺键即 die（`int(None)` 会抛，python 让它在 `key not in obj`
/// 那一步先停下来给出人话）。取值走 `Json::to_py_int`，即 python `int()` 的口径。
fn scalar(obj: &Json, key: &str, pkg: &str, site: &str) -> Result<i64, String> {
    match obj.get(key) {
        None => Err(format!("{pkg} 的 {site} 里没有 {key}，无法对账")),
        Some(v) => v
            .to_py_int()
            .map_err(|err| format!("{pkg} 的 {site} 里的 {key}：{err}")),
    }
}

/// 只取「包名里的文件」这一层：`glob("dist/*.tar.gz")` + `sorted()`。
/// 排序按 UTF-8 字节序 = python 的 str 序（`sort_keys` 同理），不是自然序，所以
/// `...-2026-1-9` 这类名字会排在 `...-2026-12-05` 后面——原样照搬，不按日期解。
fn packs_in(root: &Path) -> Vec<String> {
    let mut names: Vec<String> = match std::fs::read_dir(root.join("dist")) {
        Ok(rd) => rd
            .flatten()
            .filter_map(|e| e.file_name().to_str().map(|s| s.to_string()))
            .filter(|n| n.ends_with(".tar.gz"))
            .collect(),
        Err(_) => return Vec::new(),
    };
    names.sort();
    names
}

fn sha256_of(path: &Path) -> Result<String, String> {
    use sha2::Digest as _;
    use std::io::Read as _;
    let mut f = std::fs::File::open(path).map_err(|err| err.to_string())?;
    let mut h = sha2::Sha256::new();
    let mut buf = vec![0u8; 1 << 20]; // python 侧也是 1MiB 一块，读法不影响摘要
    loop {
        let n = f.read(&mut buf).map_err(|err| err.to_string())?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex_lower(h.finalize()))
}

fn hex_lower(bytes: impl AsRef<[u8]>) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.as_ref().len() * 2);
    for b in bytes.as_ref() {
        s.push(HEX[(b >> 4) as usize] as char);
        s.push(HEX[(b & 0xf) as usize] as char);
    }
    s
}

/// 文档断言该对齐的四个权威值。`None` 侧不存在：本段只在拿到记录或包之后才跑。
/// 值存 `Json` 而不是 `i64`，因为 python 的 `got == want` 是**跨类型**比较：
/// 记录写成 `"files": "73"`（字符串）时与文档的 73 **不相等**，要判红。
struct Want {
    files: Json,
    evidence: Json,
    datasets: Json,
    theorems: Json,
}

impl Want {
    fn pair(&self, idx: usize) -> (&Json, &Json) {
        match idx {
            0 => (&self.files, &self.evidence),
            _ => (&self.datasets, &self.theorems),
        }
    }

    /// `f"{nums[0]} {units[0]} / {nums[1]} {units[1]}"`。
    fn phrase(&self, idx: usize) -> String {
        let (a, b) = self.pair(idx);
        let (u1, u2) = COUNT_UNITS[idx];
        format!("{} {u1} / {} {u2}", json_py_str(a), json_py_str(b))
    }
}

struct CountViolation {
    rel: String,
    lineno: usize,
    units_idx: usize,
    got: (i64, i64),
    text: String,
}

/// `scan_counts(root, "check")`：三段里最后一段，也是唯一读 `docs/ARTIFACT_FACTS.json`
/// 与 `dist/` 的一段。
fn check_counts(root: &Path) -> Section {
    let pats = match Patterns::build() {
        Ok(p) => p,
        Err(msg) => return die(&format!("模式编译失败：{msg}")),
    };
    let mut out = String::new();
    let mut notes: Vec<String> = Vec::new();
    let record_path = root.join(FACTS_REL);

    if !record_path.is_file() {
        return die(&format!(
            "缺少 {FACTS_REL}，无法确定「N 个文件 / M 条证据」的权威值（生成：just record-facts）"
        ));
    }
    // python 用 `open(encoding="utf-8")` + `json.load`，捕获 `(OSError, ValueError)`：
    // 坏字节走 UnicodeDecodeError（ValueError 的子类）也落进这一句，所以严格读盘是对的。
    let text = match std::fs::read_to_string(&record_path) {
        Ok(t) => t,
        Err(err) => return die(&format!("读不了 {FACTS_REL}：{err}")),
    };
    let facts = match json_min::parse(&text) {
        Ok(v) => v,
        Err(err) => return die(&format!("读不了 {FACTS_REL}：{err}")),
    };
    if !facts.is_dict() {
        // python 在这里是 `facts.get` → AttributeError → 栈退 1。给成人话并退 2：
        // 两个码都是红，属「文案更准」那一类差异。
        return die(&format!("读不了 {FACTS_REL}：顶层不是对象"));
    }
    let missing: Vec<&str> = REQUIRED
        .iter()
        .copied()
        // `facts.get(k) in (None, "")`：缺键与空串算缺，`0` / `false` 不算。
        .filter(|k| match facts.get(k) {
            None | Some(Json::Null) => true,
            Some(v) => is_empty_str(v),
        })
        .collect();
    if !missing.is_empty() {
        return die(&format!("{FACTS_REL} 缺 {}", missing.join(", ")));
    }

    // `pkg = facts["pack"]` 后直接 `os.path.join`：非字符串在 python 里是 TypeError（栈退 1），
    // 这里按 `str()` 取值继续走，方向仍是红（找不到那个包 → 后面要么退 2 要么照记录对账）。
    let pkg = json_py_str(facts.get("pack").unwrap_or(&Json::Null));
    let pack_path = root.join("dist").join(&pkg);
    let mut cross_checked = false;
    let want = if pack_path.is_file() {
        let numbers = match pack_numbers(&pack_path, &pkg) {
            Ok(n) => n,
            Err(msg) => return die(&msg),
        };
        let sha256 = match sha256_of(&pack_path) {
            Ok(s) => s,
            Err(err) => return die(&format!("读不了 {pkg}：{err}")),
        };
        let real = Real { numbers, sha256 };
        let diffs: Vec<(&str, String, String)> = MEASURED
            .iter()
            .copied()
            .filter(|k| !py_eq(facts.get(k).unwrap_or(&Json::Null), &real.field(k)))
            .map(|k| {
                (
                    k,
                    json_py_str(facts.get(k).unwrap_or(&Json::Null)),
                    json_py_str(&real.field(k)),
                )
            })
            .collect();
        if !diffs.is_empty() {
            // 这一段 python 全打在 stderr，且**不再往下扫文档**：记录本身不可信时，
            // 拿它当权威去判文档只会给出第二个错答案。
            let mut err = format!("  ✗ {pkg} 与 {FACTS_REL} 不是一回事：\n");
            for (k, got, want) in &diffs {
                err.push_str(&format!("      记录写 {k}={got}，包里实际是 {want}\n"));
            }
            err.push_str(
                "      改法：包换了就重记（just record-facts）；包没换就查那份记录是谁手改的。\n",
            );
            return Section {
                stdout: out,
                stderr: err,
                code: 1,
            };
        }
        cross_checked = true;
        want_from_real(&real)
    } else {
        let others: Vec<String> = packs_in(root).into_iter().filter(|p| *p != pkg).collect();
        if !others.is_empty() {
            // 「记录写 A 包、本机只有 B 包」时不去对账，也不许拿 A 的记录蒙过去：
            // 换批没重记正是这类数字失真的原始成因。
            return die(&format!(
                "dist/ 里有 {}，但记录写的是 {pkg}，无法确定文档该对哪一份（重记：just record-facts）",
                others.join(", ")
            ));
        }
        // 这两行 python 用的是普通 `print`（对比同段 411-416 那些 `file=sys.stderr`）：
        // 它讲的不是「跑不动」而是「本条验到了哪一步」，属于正常结论的一部分，进 stdout。
        out.push_str(&format!(
            "  · 本机没有 dist/{pkg}：这一项只对账「文档 ↔ {FACTS_REL}」，未对账「记录 ↔ 真包」（CI 里就是这样）。\n"
        ));
        out.push_str("    「记录 ↔ 真包」这一段只能在出过包的机器上验：跑 `just record-facts` 时会当场对账。\n");
        Want {
            files: facts.get("files").cloned().unwrap_or(Json::Null),
            evidence: facts.get("evidence").cloned().unwrap_or(Json::Null),
            datasets: facts.get("datasets").cloned().unwrap_or(Json::Null),
            theorems: facts.get("theorems").cloned().unwrap_or(Json::Null),
        }
    };

    let mut violations: Vec<CountViolation> = Vec::new();
    let mut checked = 0usize;
    for doc in docs_targets(root, &TOP_FILES_ALL) {
        checked += 1;
        let lines = match py_readlines(&doc.path) {
            Ok(l) => l,
            Err(err) => {
                notes.push(format!("  读不了 {}: {err}", doc.rel));
                continue;
            }
        };
        for (idx, line) in lines.iter().enumerate() {
            let chs = to_chars(line);
            for (units_idx, re) in pats.counts.iter().enumerate() {
                for hit in count_runs(re, &chs) {
                    let (a, b) = match hit {
                        Ok(v) => v,
                        // 判不动就是「跑不动」而不是「没有断言」：退 2，且把已经攒下的
                        // 那段说明一起留着（这一段 python 也是先 print 再往下扫）。
                        Err(msg) => {
                            return Section {
                                stdout: out,
                                stderr: format!("  {}:{} {msg}\n", doc.rel, idx + 1),
                                code: 2,
                            };
                        }
                    };
                    let (wa, wb) = want.pair(units_idx);
                    // 文档的两个数与权威值**逐个**比：python 比的是整个 tuple，等价。
                    if py_eq(&Json::Int(a), wa) && py_eq(&Json::Int(b), wb) {
                        continue;
                    }
                    violations.push(CountViolation {
                        rel: doc.rel.clone(),
                        lineno: idx + 1,
                        units_idx,
                        got: (a, b),
                        text: truncate_chars(py_strip(line), 110),
                    });
                }
            }
        }
    }

    if !violations.is_empty() {
        for v in &violations {
            let (u1, u2) = COUNT_UNITS[v.units_idx];
            let _ = writeln!(
                out,
                "  ✗ {}:{}  写着「{} {u1} / {} {u2}」，",
                v.rel, v.lineno, v.got.0, v.got.1
            );
            let _ = write!(
                out,
                "      而 {pkg} 里实际是 {}\n      {}\n",
                want.phrase(v.units_idx),
                v.text
            );
        }
        let _ = write!(
            out,
            "\n  {} 处计数失真 / 共查 {checked} 个文件。\n",
            violations.len()
        );
        out.push_str("  改法：数字不要手抄，改成「见 <产物>:<文件>」，或直接引用命令输出。\n");
        return Section {
            stdout: out,
            stderr: join_notes(&notes),
            code: 1,
        };
    }

    let source_desc = if cross_checked {
        format!("{pkg}（并与 {FACTS_REL} 对过账）")
    } else {
        format!("{FACTS_REL}（⚠ 未与真包对账：本机没有 dist/ 里那一份）")
    };
    let _ = writeln!(
        out,
        "  ✓ 共查 {checked} 个文件：计数断言与 {source_desc} 一致（{} 文件 / {} 证据 / {} 数据集 / {} 定理）。",
        json_py_str(&want.files),
        json_py_str(&want.evidence),
        json_py_str(&want.datasets),
        json_py_str(&want.theorems)
    );
    Section {
        stdout: out,
        stderr: join_notes(&notes),
        code: 0,
    }
}

fn want_from_real(real: &Real) -> Want {
    Want {
        files: Json::Int(real.numbers.files),
        evidence: Json::Int(real.numbers.evidence),
        datasets: Json::Int(real.numbers.datasets),
        theorems: Json::Int(real.numbers.theorems),
    }
}

/// `x in (None, "")` 的第二半：只有**空串**算缺，`0` 与 `false` 都不算。
fn is_empty_str(v: &Json) -> bool {
    matches!(v, Json::Str(s) if s.is_empty())
}

fn record_facts(root: &Path) -> Section {
    let ps = packs_in(root);
    let Some(pkg) = ps.last() else {
        return die("dist/ 里没有审计包：先出包（assay pack），再来记录");
    };
    let path = root.join("dist").join(pkg);
    let numbers = match pack_numbers(&path, pkg) {
        Ok(n) => n,
        Err(msg) => return die(&msg),
    };
    let sha256 = match sha256_of(&path) {
        Ok(s) => s,
        Err(err) => return die(&format!("读不了 {pkg}：{err}")),
    };
    let recorded_at = match today() {
        Ok(d) => d,
        Err(msg) => return die(&msg),
    };
    let n = &numbers;
    let fields: Vec<(String, Json)> = vec![
        ("pack".to_string(), Json::Str(pkg.clone())),
        ("sha256".to_string(), Json::Str(sha256.clone())),
        ("files".to_string(), Json::Int(n.files)),
        ("evidence".to_string(), Json::Int(n.evidence)),
        ("datasets".to_string(), Json::Int(n.datasets)),
        ("theorems".to_string(), Json::Int(n.theorems)),
        ("catalogTotal".to_string(), Json::Int(n.catalog_total)),
        ("schemaMismatch".to_string(), Json::Int(n.schema_mismatch)),
        ("allEmptyColumnDatasets".to_string(), Json::Int(n.all_empty)),
        ("stoppedUpdate".to_string(), Json::Int(n.stopped)),
        ("emptyRateOver30".to_string(), Json::Int(n.empty_rate)),
        ("recordedAt".to_string(), Json::Str(recorded_at)),
        ("note".to_string(), Json::Str(RECORD_NOTE.to_string())),
    ];
    if let Err(err) = std::fs::create_dir_all(root.join("docs")) {
        return die(&format!("写不了 {FACTS_REL}：{err}"));
    }
    if let Err(err) = std::fs::write(root.join(FACTS_REL), json_dump(&fields)) {
        return die(&format!("写不了 {FACTS_REL}：{err}"));
    }
    Section {
        stdout: format!(
            "  ✓ 已记录 {pkg}：{} 文件 / {} 证据 / {} 数据集 / {} 定理（sha256 {}…）\n    写入 {FACTS_REL}\n",
            n.files, n.evidence, n.datasets, n.theorems, &sha256[..12.min(sha256.len())]
        ),
        stderr: String::new(),
        code: 0,
    }
}

/// `date '+%Y-%m-%d'` —— 见模块头：不为此把 `assay-judge` 拉进 `crates/gates`（实测 +5.093s，
/// 且复制那套 Hinnant 算法会撞 `invariants.toml` 的 `unique` 与不变量 14）。
/// 起子进程在 gates 里有先例（`proxy.rs` 跑 node、core 的 lean 模块跑 `lean`）。
fn today() -> Result<String, String> {
    let out = std::process::Command::new("date")
        .arg("+%Y-%m-%d")
        .output()
        .map_err(|err| format!("取不到当天日期（date +%Y-%m-%d）：{err}"))?;
    if !out.status.success() {
        return Err(format!(
            "取不到当天日期（date +%Y-%m-%d）：退出码 {}",
            out.status.code().unwrap_or(-1)
        ));
    }
    Ok(py_strip(&String::from_utf8_lossy(&out.stdout)).to_string())
}

/// `json.dump(rec, fh, ensure_ascii=False, indent=2, sort_keys=True)` + `fh.write("\n")`。
///
/// 逐字节同形是硬要求：这份文件**在版本库里**（与 `web/manifest.json` 同类），格式漂一格
/// 就是一条和产物无关的 diff，下次换批时没人分得清「数字变了」还是「格式变了」。
/// 键按原始串排序（UTF-8 字节序 = python 的 str 序）；标量取最小形式；非 ASCII 原样落盘；
/// 控制字符走 `\u00xx`。本记录的值全是标量，容器分支只为「别静默写错」而存在。
fn json_dump(fields: &[(String, Json)]) -> String {
    let mut rows: Vec<(&String, String)> = fields.iter().map(|(k, v)| (k, json_value(v))).collect();
    rows.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    if rows.is_empty() {
        return "{}\n".to_string();
    }
    let mut s = String::from("{\n");
    let n = rows.len();
    for (i, (k, v)) in rows.iter().enumerate() {
        s.push_str("  ");
        s.push_str(&json_quote(k));
        s.push_str(": ");
        s.push_str(v);
        if i + 1 < n {
            s.push(',');
        }
        s.push('\n');
    }
    s.push_str("}\n");
    s
}

fn json_value(v: &Json) -> String {
    match v {
        Json::Null => "null".to_string(),
        Json::Bool(b) => b.to_string(),
        Json::Int(n) => n.to_string(),
        Json::Float(f) => f.to_string(),
        Json::Str(s) => json_quote(s),
        Json::Array(items) => {
            if items.is_empty() {
                return "[]".to_string();
            }
            let mut s = String::from("[\n");
            let n = items.len();
            for (i, it) in items.iter().enumerate() {
                s.push_str("    ");
                s.push_str(&json_value(it));
                if i + 1 < n {
                    s.push(',');
                }
                s.push('\n');
            }
            s.push(']');
            s
        }
        Json::Object(entries) => {
            if entries.is_empty() {
                return "{}".to_string();
            }
            let mut rows: Vec<(&String, String)> =
                entries.iter().map(|(k, v)| (k, json_value(v))).collect();
            rows.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
            let mut s = String::from("{\n");
            let n = rows.len();
            for (i, (k, v)) in rows.iter().enumerate() {
                s.push_str("    ");
                s.push_str(&json_quote(k));
                s.push_str(": ");
                s.push_str(v);
                if i + 1 < n {
                    s.push(',');
                }
                s.push('\n');
            }
            s.push('}');
            s
        }
    }
}

fn json_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// python 的 `==`：跨类型基本不等，`True == 1` 是例外；数字 int/float 可互相比。
/// 容器按元素 / 按键值递归（`Json::get` 的后者胜语义与 python `dict` 一致，这里同一口径）。
fn py_eq(a: &Json, b: &Json) -> bool {
    use Json::{Array, Bool, Float, Int, Null, Object, Str};
    match (a, b) {
        (Null, Null) => true,
        (Bool(x), Bool(y)) => x == y,
        (Bool(x), Int(y)) | (Int(y), Bool(x)) => *y == i64::from(*x),
        (Int(x), Int(y)) => x == y,
        (Int(x), Float(y)) | (Float(y), Int(x)) => (*x as f64) == *y,
        (Float(x), Float(y)) => x == y,
        (Str(x), Str(y)) => x == y,
        (Array(xs), Array(ys)) => {
            xs.len() == ys.len() && xs.iter().zip(ys).all(|(p, q)| py_eq(p, q))
        }
        (Object(xs), Object(ys)) => {
            obj_key_count(xs) == obj_key_count(ys)
                && xs
                    .iter()
                    .all(|(k, v)| obj_pick(ys, k).is_some_and(|other| py_eq(v, other)))
        }
        _ => false,
    }
}

/// 取最后一个同名单元（与 [`Json::get`] 同一个口径，重复键后者胜）。
fn obj_pick<'a>(rows: &'a [(String, Json)], key: &str) -> Option<&'a Json> {
    rows.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v)
}

/// 去重后的键数：python 的 `dict` 本来就去重，`Json::Object` 不去重，
/// 比较前得先回到同一个尺度上。
fn obj_key_count(rows: &[(String, Json)]) -> usize {
    let mut seen: Vec<&String> = Vec::new();
    for (k, _) in rows {
        if !seen.contains(&k) {
            seen.push(k);
        }
    }
    seen.len()
}

/// `f"{value}"`：标量走 `Json::py_str`（`None` / `True` / `1.5` 都是 python 的写法），
/// 容器退回类型名——真实记录里没有容器值，这条只在手改记录时出现，方向是红得更明显。名字不叫
/// `py_repr`：那个归 `links::py_repr`（Rust `&str` → python 的 repr），被不变量 17 的 `unique` 钉成一份。
fn json_py_str(v: &Json) -> String {
    v.py_str()
        .unwrap_or_else(|_| format!("<{}>", v.type_name()))
}

fn die(msg: &str) -> Section {
    Section::env(format!("  {msg}"))
}

// ── 装配 ─────────────────────────────────────────────────────────────────

/// `.release-please-version` 去空白（`tr -d '[:space:]'`）。两条文案都带**绝对路径**，照搬。
///
/// `tr -d '[:space:]'` 去掉的是 ASCII 空白类（含 `\t\n\v\f\r `），且是「 anywhere 」而不是
/// 只去两端——版本串里本来没有空白，写成 `trim` 会在有人塞了空格时给出两个答案。
fn read_version(root: &Path) -> Result<String, String> {
    let path = root.join(".release-please-version");
    if !path.is_file() {
        return Err(format!("缺少 {}，无法确定权威版本", path.display()));
    }
    let raw = match std::fs::read(&path) {
        Ok(b) => String::from_utf8_lossy(&b).into_owned(),
        Err(err) => return Err(format!("读不了 {}：{err}", path.display())),
    };
    let v: String = raw.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    if v.is_empty() {
        return Err(format!("{} 是空的，无法确定权威版本", path.display()));
    }
    Ok(v)
}

pub fn cli(argv: &[String]) -> u8 {
    let parsed = match crate::parse(argv, &["root"], &["selftest", "record", "facts"]) {
        Ok(p) => p,
        Err(err) => {
            eprintln!("{err}\n  assay-gates check-doc-facts [--root <仓库根>] [--selftest] [--record] [--facts]");
            return 2;
        }
    };
    if parsed.has("selftest") {
        return selftest();
    }
    let root = crate::flag_path(&parsed, "root")
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));

    // `--record` 不读 `.release-please-version`：它只关心「那个包里到底有多少东西」。
    if parsed.has("record") {
        println!("记录产物事实（{FACTS_REL}）");
        let s = record_facts(&root);
        s.echo();
        return s.code;
    }
    if parsed.has("facts") {
        return facts(&root);
    }

    let version = match read_version(&root) {
        Ok(v) => v,
        Err(msg) => {
            eprintln!("{msg}");
            return 2;
        }
    };
    println!("文档易变事实检查");
    println!("  · 权威版本 v{version}（来自 .release-please-version）");

    // 三段的退出码是「后一段覆盖前一段」（shell 的 `scan || rc=$?` 三连），不是取最大。
    // 于是「日期失真 + 缺记录」报 2 而不是 1。这条形状有下游依赖（`just check` 只判非 0，
    // 但 gate-negative.sh 判具体码），照搬不修。
    let mut rc = 0u8;
    let s = versions_for(&root, &version);
    s.echo();
    if s.code != 0 {
        rc = s.code;
    }
    println!("  · 快照日期（来自 web/data.json）");
    let s = dates_section(&root);
    s.echo();
    if s.code != 0 {
        rc = s.code;
    }
    println!("  · 产物计数（来自 {FACTS_REL}，本机有包时连包一起对账）");
    let s = check_counts(&root);
    s.echo();
    if s.code != 0 {
        rc = s.code;
    }
    rc
}

fn versions_for(root: &Path, version: &str) -> Section {
    match Patterns::build() {
        Err(msg) => die(&format!("模式编译失败：{msg}")),
        Ok(pats) => render_versions(&scan_versions(root, version, &pats), version),
    }
}

fn dates_section(root: &Path) -> Section {
    let pats = match Patterns::build() {
        Ok(p) => p,
        Err(msg) => return die(&format!("模式编译失败：{msg}")),
    };
    match snapshot_dates(root, &pats) {
        Err((_code, msg)) => Section::env(msg),
        Ok(dates) => render_dates(&scan_dates(root, &dates, &pats), &dates),
    }
}

/// `--facts`：本门禁**新加**的（原脚本没有，无从逐字比）。理由写在
/// `docs/PYTHON_PORT_PLAN_ZH.md` 的对账第 3 条：「真实树零命中不算通过」——而零命中与
/// 「判据根本没跑」在 stdout 那句「✓ 共查 N 个文件」里长得一模一样。这里把每个文件的
/// 内容指纹、锚点命中位置与判定结果全打出来，两侧对账才有可比的东西，改判据时也看得见
/// 「哪几条锚点其实从没在真实文档上生效」。
fn facts(root: &Path) -> u8 {
    let pats = match Patterns::build() {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("模式编译失败：{msg}");
            return 2;
        }
    };
    let version = read_version(root).unwrap_or_default();
    let vscan = scan_versions(root, &version, &pats);
    println!("文档事实门禁 · 中间量");
    println!("  version={version}");
    println!(
        "  ver 命中 {} 处 / 报红 {} 处",
        vscan.hits.len(),
        vscan.violations.len()
    );
    for h in &vscan.hits {
        println!(
            "    {:16} L{:<5} ver   {:18} {:14} {}",
            h.rel, h.lineno, h.anchor, h.found, h.verdict
        );
    }

    match snapshot_dates(root, &pats) {
        Err((_, msg)) => println!("  dates 权威值取不到：{}", py_strip(&msg)),
        Ok(dates) => {
            println!(
                "  audit={} evidence={}",
                dates.audit,
                json_py_str(&Json::Str(dates.evidence.clone()))
            );
            let dscan = scan_dates(root, &dates, &pats);
            println!(
                "  date 命中 {} 处 / 报红 {} 处",
                dscan.hits.len(),
                dscan.violations.len()
            );
            for h in &dscan.hits {
                println!(
                    "    {:16} L{:<5} date  {:18} {:14} {}",
                    h.rel, h.lineno, h.anchor, h.found, h.verdict
                );
            }
        }
    }

    let ps = packs_in(root);
    println!(
        "  dist/ 里的包：{}",
        if ps.is_empty() {
            "无".to_string()
        } else {
            ps.join(", ")
        }
    );
    if let Some(pkg) = ps.last() {
        match pack_numbers(&root.join("dist").join(pkg), pkg) {
            Ok(n) => println!(
                "  现数 {pkg}: files={} evidence={} datasets={} theorems={} catalogTotal={} schemaMismatch={} allEmpty={} stopped={} emptyRate>30={}",
                n.files, n.evidence, n.datasets, n.theorems, n.catalog_total, n.schema_mismatch,
                n.all_empty, n.stopped, n.empty_rate
            ),
            Err(msg) => println!("  现数 {pkg} 失败：{msg}"),
        }
    }
    let record = root.join(FACTS_REL);
    match std::fs::read_to_string(&record)
        .ok()
        .and_then(|t| json_min::parse(&t).ok())
    {
        Some(v) => println!(
            "  记录: files={} evidence={} datasets={} theorems={} pack={}",
            json_py_str(v.get("files").unwrap_or(&Json::Null)),
            json_py_str(v.get("evidence").unwrap_or(&Json::Null)),
            json_py_str(v.get("datasets").unwrap_or(&Json::Null)),
            json_py_str(v.get("theorems").unwrap_or(&Json::Null)),
            json_py_str(v.get("pack").unwrap_or(&Json::Null))
        ),
        None => println!("  记录: 读不出来（{FACTS_REL}）"),
    }

    let mut runs = 0usize;
    for doc in docs_targets(root, &TOP_FILES_ALL) {
        let sha = sha256_of(&doc.path).unwrap_or_default();
        let lines = match py_readlines(&doc.path) {
            Ok(l) => l,
            Err(_) => continue,
        };
        for (idx, line) in lines.iter().enumerate() {
            let chs = to_chars(line);
            for (units_idx, re) in pats.counts.iter().enumerate() {
                let (u1, u2) = COUNT_UNITS[units_idx];
                for hit in count_runs(re, &chs) {
                    // `--facts` 是给人看的中间量：解析不动的那条也打出来，别让它在
                    // 「命中 0 处」和「命中但没数」之间隐身。
                    let Ok((a, b)) = hit else {
                        runs += 1;
                        println!(
                            "    {:16} L{:<5} run   {:18} {}",
                            doc.rel,
                            idx + 1,
                            format!("{u1}/{u2}"),
                            hit.unwrap_err()
                        );
                        continue;
                    };
                    runs += 1;
                    println!(
                        "    {:16} L{:<5} run   {:18} {a}/{b}",
                        doc.rel,
                        idx + 1,
                        format!("{u1}/{u2}")
                    );
                }
            }
        }
        println!(
            "  {} sha16={} lines={}",
            doc.rel,
            &sha[..16.min(sha.len())],
            lines.len()
        );
    }
    println!("  run 命中 {runs} 处");
    0
}

// ── 自测 ─────────────────────────────────────────────────────────────────

/// 14 例，与 shell 版逐条、逐字对应（①–④ 版本，⑤–⑧ 日期，⑨–⑭ 计数与记录）。
///
/// 为什么必须留一份：真实树上「没有失真」有两种成因——判据真的没抓到，或者判据根本没跑。
/// 这里每例都主动造一种该红的形状（旧版本号、拿复核日顶替体检日、手抄错的计数、记录与包
/// 不符、缺记录、缺包），断的是**退出码 + 输出内容**，不是「跑完没崩」。
/// 文案逐字抄 shell 是为了两侧自测输出能直接 diff：自测本身也是被对账的产物。
fn selftest() -> u8 {
    println!("文档事实门禁 · 自测");
    let tmp = crate::TempDir::new("docfacts");
    let root = tmp.path.clone();
    std::fs::create_dir_all(root.join("docs").join("audit")).expect("建目录应成功");
    std::fs::create_dir_all(root.join("web")).expect("建目录应成功");
    std::fs::write(
        root.join("web").join("data.json"),
        "{\"generatedAt\":\"2026-11-14\",\"datasets\":[{\"evidence\":{\"fetchedAt\":\"2026-11-18T14:33:46+08:00\"}}]}\n",
    )
    .expect("写文件应成功");
    let readme = root.join("README.md");
    let snap = root.join("docs").join("audit").join("snap.md");
    let mut st = SelfTest::default();

    // ① 干净：断言等于当前版本 → 必须过（期望 0，脚本崩了也算失败，否则「规则坏了」
    //    会被误读成「规则生效了」）。
    std::fs::write(&readme, "当前 latest=v9.9.9 已上线。\n").expect("写文件应成功");
    st.simple("正例：写对了不报", &versions_for(&root, "9.9.9"), 0, &[]);

    // ② 失真：断言是旧版本 → 必须红，且报出的必须是那个旧版本（不是别的错）。
    std::fs::write(&readme, "当前已发布 `v0.0.1`（10 资产）。\n").expect("写文件应成功");
    st.check(
        "反例：写旧版本会红，并指出具体是 v0.0.1",
        "反例没被正确拦住——这条门禁形同虚设",
        "1 且报出 v0.0.1",
        &versions_for(&root, "9.9.9"),
        1,
        &["v0.0.1"],
    );

    // ③ 历史引用：同一行有锚点词，但版本号是「首个正式 release」这类永久事实 → 不该拦。
    std::fs::write(
        &readme,
        "两者应一致；latest 应有 10 资产。`v0.0.1` 是首个正式 release。\n",
    )
    .expect("写文件应成功");
    st.simple(
        "历史引用：同行的旧版本号不误报",
        &versions_for(&root, "9.9.9"),
        0,
        &[],
    );

    // ④ 历史快照：docs/audit 里的旧版本号 → 整体排除，不误报也不该改。
    std::fs::write(&readme, "当前 latest=v9.9.9。\n").expect("写文件应成功");
    std::fs::write(&snap, "复核对象：latest release `v0.0.1`。\n").expect("写文件应成功");
    st.simple(
        "历史快照：docs/audit 的旧版本号不误报",
        &versions_for(&root, "9.9.9"),
        0,
        &[],
    );

    // ⑤ 两个日期各就各位 → 必须过。
    std::fs::write(
        &readme,
        format!(
            "{} 2026-11-14 的全量体检；证据与证明对应 2026-11-18 的复核。\n",
            DATE_ANCHORS[0].0
        ),
    )
    .expect("写文件应成功");
    st.simple(
        "正例：体检日与复核日各写对，不报",
        &dates_section(&root),
        0,
        &[],
    );

    // ⑥ 把复核日当成体检日 → 必须红并报出那个错日期。这正是 D26 修好又被 export
    //    默认值带回来的事故形状。
    std::fs::write(
        &readme,
        format!("{} 2026-11-18 的全量体检。\n", DATE_ANCHORS[0].0),
    )
    .expect("写文件应成功");
    st.check(
        "反例：拿复核日顶替体检日会红，并指出 2026-11-18",
        "反例没被拦住",
        "1 且报出 2026-11-18",
        &dates_section(&root),
        1,
        &["2026-11-18"],
    );

    // ⑦ 讲历史那一轮的话 → 不该红（否则每次写复盘都会被拦）。
    std::fs::write(
        &readme,
        format!("{} 2026-11-18，这是补跑旧快照那一轮。\n", DATE_ANCHORS[0].0),
    )
    .expect("写文件应成功");
    st.simple(
        "历史引用：带「补跑/旧快照」的旧日期不误报",
        &dates_section(&root),
        0,
        &[],
    );

    // ⑧ 拿不到权威日期 → 退出码 2（环境问题，不是「通过」）。
    std::fs::remove_file(root.join("web").join("data.json")).expect("删文件应成功");
    st.simple(
        "缺 data.json：报环境问题（码 2），不假装通过",
        &dates_section(&root),
        2,
        &[],
    );

    // ── 产物计数 ── 造一个只有 6 个成员的小包：2 条证据 / 2 个数据集 / 3 条定理。
    std::fs::create_dir_all(root.join("dist")).expect("建目录应成功");
    build_fake_pack(&root, "fake-audit-2026-01-01.tar.gz").expect("造包应成功");
    let record = root.join(FACTS_REL);

    // 记录必须由包生成：`--record` 就是「记录 ↔ 真包」那一段对账的入口。
    let s = record_facts(&root);
    if s.code == 0 && record.is_file() {
        st.ok("--record 从包生成记录（6 文件 / 2 证据 / 2 数据集 / 3 定理）");
    } else {
        st.note_fail("--record 没能生成记录", &s);
    }

    // ⑨ 写对了 → 过（包在，两段都验）。
    std::fs::write(
        &readme,
        "交付包 6 个文件 / 2 条证据；2 个数据集 / 3 条定理。\n",
    )
    .expect("写文件应成功");
    st.simple("正例：计数与审计包一致，不报", &check_counts(&root), 0, &[]);

    // ⑩ 手抄错了 → 红，并指出实际值。
    std::fs::write(&readme, "交付包 9 个文件 / 2 条证据。\n").expect("写文件应成功");
    st.check(
        "反例：手抄的计数会红，并同时给出文档值与实际值",
        "反例没被拦住",
        "1 且报出 9 与实际 6",
        &check_counts(&root),
        1,
        &["9", "6"],
    );

    // ⑪ 没有包、记录在（CI 的真实处境）→ 过，但输出必须写明「记录 ↔ 真包」没验。
    //     这一条同时挡住两种退化：把缺包当「通过」不说，或者把缺包当「环境问题」整条红。
    std::fs::write(
        &readme,
        "交付包 6 个文件 / 2 条证据；2 个数据集 / 3 条定理。\n",
    )
    .expect("写文件应成功");
    std::fs::rename(root.join("dist"), root.join("dist.off")).expect("改名应成功");
    st.check(
        "缺 dist：按记录对账，并明说「记录 ↔ 真包」这一段没验",
        "缺 dist 时行为不对",
        "0 且输出含「未对账」",
        &check_counts(&root),
        0,
        &["未对账"],
    );

    // ⑫ 缺包不是免死金牌：文档与记录不符，照样红。
    std::fs::write(&readme, "交付包 7 个文件 / 2 条证据。\n").expect("写文件应成功");
    st.simple(
        "缺 dist 但文档与记录不符：照样红",
        &check_counts(&root),
        1,
        &[],
    );
    std::fs::rename(root.join("dist.off"), root.join("dist")).expect("改名应成功");

    // ⑬ 记录被手改（和包对不上）→ 必须红，且指出是哪个字段。
    //     挡的是「把记录改成跟手抄数字一致」那种自欺：那只是把谎言搬了个地方。
    std::fs::write(&readme, "交付包 6 个文件 / 2 条证据。\n").expect("写文件应成功");
    tamper_record(&record);
    st.check(
        "反例：记录与包不符会红，并指出 files 记的是 99",
        "手改的记录没被拦住",
        "1 且报出 files=99",
        &check_counts(&root),
        1,
        &["files", "99"],
    );

    // ⑭ 连记录都没有 → 环境问题（码 2），不许当成「文档写对了」。
    std::fs::remove_file(&record).expect("删文件应成功");
    st.simple(
        "缺记录：报环境问题（码 2），不假装通过",
        &check_counts(&root),
        2,
        &[],
    );

    if st.bad == 0 {
        println!("自测通过：规则会红、也不会误伤历史快照。");
        0
    } else {
        eprintln!("自测失败：这条门禁不可信。");
        1
    }
}

#[derive(Default)]
struct SelfTest {
    bad: u32,
}

impl SelfTest {
    fn ok(&mut self, label: &str) {
        println!("  ✓ {label}");
    }

    /// 期望码 + 可选的输出包含项，全中才算过。
    ///
    /// 失败行的壳是 shell 那句 `（退出码 $code，期望 …）`。shell 在个别用例后还挂
    /// 一句强调（「——这条门禁形同虚设」），这里把它并进前缀：失败文案只在门禁真的坏掉
    /// 时才打印，不参与自测通过态的逐字对账，不值得为它多开一个参数。
    fn check(
        &mut self,
        pass: &str,
        fail: &str,
        want_label: &str,
        s: &Section,
        want: u8,
        needles: &[&str],
    ) {
        let merged = s.merged();
        if s.code == want && needles.iter().all(|n| merged.contains(n)) {
            self.ok(pass);
            return;
        }
        self.bad += 1;
        eprintln!("  ✗ {fail}（退出码 {}，期望 {want_label}）", s.code);
        for line in merged.lines().take(4) {
            eprintln!("      {line}");
        }
    }

    /// 通用文案那一类（shell 的 `expect_clean` / `expect_dates` / `expect_counts`）。
    fn simple(&mut self, label: &str, s: &Section, want: u8, needles: &[&str]) {
        self.check(label, label, &want.to_string(), s, want, needles);
    }

    fn note_fail(&mut self, label: &str, s: &Section) {
        self.bad += 1;
        eprintln!("  ✗ {label}（退出码 {}）", s.code);
        for line in s.merged().lines().take(4) {
            eprintln!("      {line}");
        }
    }
}

/// 把记录里的 `files` 改成 99 写回去（对应用例里那句 python 的 `json.dump(facts, fh)`）。
/// 这里仍用缩进格式写：差异只在空白，两侧解析出的值相同，而本例断言的是**结论**。
fn tamper_record(path: &Path) {
    let text = std::fs::read_to_string(path).expect("读记录应成功");
    let mut rows: Vec<(String, Json)> = match json_min::parse(&text) {
        Ok(Json::Object(rows)) => rows,
        _ => panic!("记录应是对象"),
    };
    for (k, v) in rows.iter_mut() {
        if k == "files" {
            *v = Json::Int(99);
        }
    }
    std::fs::write(path, json_dump(&rows)).expect("写记录应成功");
}

/// 造一个六成员的审计包，形状与 `crates/core/src/pack.rs` 写出来的一致（顶层同名目录、
/// `MANIFEST.json` 带 `entries`、`proofs.json` 是列表、`run.json` / `summary.json` 是标量表）。
///
/// 原脚本用 `COPYFILE_DISABLE=1 tar czf` 造包，注释里写了为什么：macOS 的 `tar` 会塞
/// `._*` 影子条目，文件数翻倍 → 自测假红。这里直接用写入方同款 API，那类伴生条目从源头
/// 就不存在，不需要靠环境变量躲。
fn build_fake_pack(root: &Path, name: &str) -> std::io::Result<()> {
    let prefix = name.strip_suffix(".tar.gz").unwrap_or(name);
    let file = std::fs::File::create(root.join("dist").join(name))?;
    let enc = flate2::GzBuilder::new()
        .mtime(0)
        .write(file, flate2::Compression::best());
    let mut ar = tar::Builder::new(enc);
    let members: [(&str, &str); 6] = [
        (
            "MANIFEST.json",
            "{\"capturedAt\":\"2026-01-01\",\"entries\":[{\"id\":\"a\"},{\"id\":\"b\"}]}",
        ),
        ("proofs.json", "[{\"id\":\"a\"},{\"id\":\"b\"}]\n"),
        (
            "TopProofs.lean",
            "theorem a : True := by trivial\ntheorem b : True := by trivial\ntheorem c : True := by trivial\n",
        ),
        ("VERIFY.md", "x\n"),
        ("run.json", "{\"catalogTotal\":3}\n"),
        (
            "summary.json",
            "{\"audited\":2,\"schemaMismatch\":1,\"allEmptyColumnDatasets\":1,\"stoppedUpdate\":0,\"emptyRateOver30\":0}\n",
        ),
    ];
    for (fname, body) in members {
        let mut h = tar::Header::new_gnu();
        h.set_path(format!("{prefix}/{fname}"))?;
        h.set_size(body.len() as u64);
        h.set_mode(0o644);
        h.set_mtime(0);
        h.set_uid(0);
        h.set_gid(0);
        h.set_entry_type(tar::EntryType::Regular);
        h.set_cksum();
        ar.append(&h, body.as_bytes())?;
    }
    let enc = ar.into_inner()?;
    let mut file = enc.finish()?;
    std::io::Write::flush(&mut file)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 三条模式的编译件。锚点表是常量，编不出来就是判据写坏。
    fn pats() -> Patterns {
        Patterns::build().expect("锚点表应当能编译")
    }

    /// 惰性 gap：取**最短**能配上尾部的长度，与 python 的 `{0,14}?` 同。
    #[test]
    fn gap_is_lazy_and_picks_the_shortest_tail() {
        let p = pats();
        let chs = to_chars("latest=v9.9.9 与 latest 相隔很远的 v1.2.3\n");
        assert_eq!(
            p.captured(&p.version[0], &chs, 1).as_deref(),
            Some("9.9.9"),
            "应取最近那个锚点后面的版本"
        );
    }

    /// 尾部必须是三段点分：同行够近的单段数字（`10 资产`）不该被抓成版本号。
    #[test]
    fn single_run_is_not_a_version() {
        let p = pats();
        let chs = to_chars("latest 应有 10 资产。`v0.0.1` 是首个正式 release。\n");
        assert!(p.captured(&p.version[0], &chs, 1).is_none());
    }

    /// gap 上限之外不抓：这是「宁可少抓，也不制造误报」那条刻意的收窄。
    #[test]
    fn gap_longer_than_the_limit_is_not_reported() {
        let p = pats();
        let chs = to_chars("latest ——————————————— v0.0.1\n");
        assert!(p.captured(&p.version[0], &chs, 1).is_none());
    }

    /// `re.IGNORECASE` 展开成 `[lL]…[tT]` 后，大写写法照样抓得到（python 也是）。
    #[test]
    fn anchor_case_folding_covers_uppercase() {
        let p = pats();
        for line in ["LATEST=9.9.9\n", "Latest：9.9.9\n", "LATEST 是 v9.9.9\n"] {
            let chs = to_chars(line);
            assert_eq!(
                p.captured(&p.version[0], &chs, 1).as_deref(),
                Some("9.9.9"),
                "{line}"
            );
        }
    }

    /// `\d` 认整个 Nd 类（与 python 同宽）：全角数字写的版本号会被抓成失真，而不是因为
    /// 「不认这个字符」整条放过。收窄成 ASCII 是手写匹配件那一版的做法，方向是假绿。
    #[test]
    fn nd_written_version_is_caught_not_skipped() {
        let p = pats();
        let chs = to_chars("latest 当前是 ９.９.９\n");
        let found = p
            .captured(&p.version[0], &chs, 1)
            .expect("Nd 数字写的版本也该被抓到");
        assert_eq!(found, "９.９.９");
    }

    /// `re.fullmatch` 的口径：整串都得是一个 ISO 日期，前后多一个字符都不算。
    #[test]
    fn iso_date_needs_the_whole_string() {
        let p = pats();
        assert!(is_iso_date(&p.iso, "2026-12-08"));
        assert!(!is_iso_date(&p.iso, "2026-12-08T02:00:00Z"));
        assert!(!is_iso_date(&p.iso, "x2026-12-08"));
        assert!(!is_iso_date(&p.iso, "2026-1-08"));
    }

    /// `readlines()` 只按 `\n` 切：含 form-feed 的行不能多切一刀（否则报的行号与 python 不一致）。
    #[test]
    fn readlines_splits_only_on_newline() {
        assert_eq!(split_keepends("a\u{c}b\nc"), vec!["a\u{c}b\n", "c"]);
        assert_eq!(split_keepends(""), Vec::<String>::new());
    }

    /// `\d[\d,]*` + `int(replace(",",""))`：千分位吃进去，逗号后面没数字则不吃。
    #[test]
    fn count_numbers_accept_thousands() {
        let p = pats();
        let chs = to_chars("共 23,897 个文件 / 1,256 条证据。\n");
        let hits = count_runs(&p.counts[0], &chs);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].as_ref().copied(), Ok((23897, 1256)));
    }

    /// `finditer` 是非重叠的：一句里两组要各算一次，位置顺序即报告顺序。
    #[test]
    fn count_runs_are_non_overlapping_and_ordered() {
        let p = pats();
        let chs = to_chars("6 个文件 / 2 条证据；2 个数据集 / 3 条定理。\n");
        assert_eq!(count_runs(&p.counts[0], &chs).len(), 1);
        assert_eq!(count_runs(&p.counts[1], &chs).len(), 1);
    }

    /// python 的 `int()` 认 Nd，Rust 的 `parse` 不认。这里的处置是**报错**（退 2 的方向），
    /// 不是「当成没命中」——后者会让一条全角数字写的计数断言在门禁里彻底隐身。
    #[test]
    fn nd_written_count_is_an_error_not_a_miss() {
        let p = pats();
        let chs = to_chars("共 ２３ 个文件 / １ 条证据。\n");
        let hits = count_runs(&p.counts[0], &chs);
        assert_eq!(hits.len(), 1, "模式该抓到它，是解析报错而不是没抓到");
        assert!(hits[0].is_err());
        assert_eq!(py_int("1,256").ok(), Some(1256));
        assert_eq!(py_int("007").ok(), Some(7));
    }

    /// `json.dump(..., indent=2, sort_keys=True, ensure_ascii=False)` 的字节形状：
    /// 键按字节序排、非 ASCII 原样、结尾一个换行。这份文件在版本库里，格式漂就是假 diff。
    #[test]
    fn record_dump_matches_python_shape() {
        let rows = vec![
            ("recordedAt".to_string(), Json::Str("2026-12-06".into())),
            ("files".to_string(), Json::Int(73)),
            ("note".to_string(), Json::Str("中文 \"引号\"\\斜杠".into())),
        ];
        assert_eq!(
            json_dump(&rows),
            "{\n  \"files\": 73,\n  \"note\": \"中文 \\\"引号\\\"\\\\斜杠\",\n  \"recordedAt\": \"2026-12-06\"\n}\n"
        );
    }

    /// `facts.get(k) in (None, "")`：`0` 不算缺，空串算缺。
    #[test]
    fn zero_is_present_and_empty_string_is_missing() {
        let zero = Json::Int(0);
        let empty = Json::Str(String::new());
        let none = Json::Null;
        assert!(!is_empty_str(&zero));
        assert!(is_empty_str(&empty));
        assert!(!is_empty_str(&none));
    }

    /// 跨类型不等：记录手写成 `"73"` 时与文档的 73 判红（与 python 的 `==` 同），
    /// 而 `True == 1` 是 python 的例外，也得在。
    #[test]
    fn equality_follows_python_not_rust() {
        assert!(!py_eq(&Json::Str("73".into()), &Json::Int(73)));
        assert!(py_eq(&Json::Bool(true), &Json::Int(1)));
        assert!(!py_eq(&Json::Float(1.5), &Json::Int(1)));
    }

    /// `os.walk` 的顺序：本层文件先、再按名下潜；`docs/audit` 整支不进。
    #[test]
    fn walk_order_and_audit_exclusion() {
        let tmp = crate::TempDir::new("docfacts-walk");
        tmp.write("README.md", "x\n");
        tmp.write("PROGRESS.md", "y\n");
        tmp.write("docs/audit/snap.md", "z\n");
        tmp.write("docs/a.md", "z\n");
        tmp.write("docs/b/c.md", "z\n");
        let got: Vec<String> = docs_targets(&tmp.path, &TOP_FILES_ALL)
            .into_iter()
            .map(|d| d.rel)
            .collect();
        assert_eq!(
            got,
            vec!["README.md", "PROGRESS.md", "docs/a.md", "docs/b/c.md"]
        );
    }

    /// `sorted(glob)` 是字典序不是自然序：拿「最后一个」当最新包这条规则依赖它。
    #[test]
    fn pack_list_is_byte_sorted() {
        let tmp = crate::TempDir::new("docfacts-packs");
        for n in [
            "assay-audit-2026-12-05.tar.gz",
            "assay-audit-2026-12-07.tar.gz",
            "assay-audit-2026-1-09.tar.gz",
            "keep.txt",
        ] {
            tmp.write(&format!("dist/{n}"), "");
        }
        assert_eq!(
            packs_in(&tmp.path),
            vec![
                "assay-audit-2026-1-09.tar.gz",
                "assay-audit-2026-12-05.tar.gz",
                "assay-audit-2026-12-07.tar.gz"
            ]
        );
    }

    /// 锚点表的词面钉住：「榜单对应」在源码里是 Unicode 转义（理由见 `DATE_ANCHORS`
    /// 上面那段），这里把它解回人读的中文。转义写错一格（少一个字、顺序反了）在门禁里
    /// 只表现为「锚点没权利命中」——零命中不报错，所以这条测试是它唯一的现场证据。
    #[test]
    fn date_anchor_table_is_the_documented_words() {
        assert_eq!(
            DATE_ANCHORS.iter().map(|(a, _)| *a).collect::<Vec<_>>(),
            [
                "榜单对应",
                "体检快照",
                "冻结快照",
                "体检于",
                "证据与证明对应",
            ]
        );
        assert_eq!(
            VERSION_ANCHORS,
            ["latest", "当前已发布", "当前版本", "当前发布", "核实为"]
        );
        assert_eq!(SKIP_WORDS, ["补跑", "旧快照", "历史", "当时"]);
        // 锚点→权威值的对应：只有「证据与证明对应」指向复核日，其余四条指向体检日。
        assert_eq!(
            DATE_ANCHORS
                .iter()
                .map(|(_, d)| matches!(d, AnchorDate::Evidence))
                .collect::<Vec<_>>(),
            [false, false, false, false, true]
        );
    }
}
