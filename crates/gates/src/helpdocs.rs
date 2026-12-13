//! `check-help-docs` —— 帮助文本与文档一致性门禁。
//!
//! 迁自 `scripts/check-help-docs.py`（D148）。守三个方向，各有一条真实破法
//! （`--selftest` 会逐条造一遍），外加一条「错位」：
//!
//! 1. **文档教了不存在的选项** → 红。演示时按文档抄一条命令却报 `unexpected argument`，
//!    比文档缺一个可选参数坏得多。
//! 2. **文档教了不存在的子命令** → 红。`assay report-one` 改名成 `assay report` 之后，
//!    文档里那行示例会静默失效；选项名错了至少还有 clap 兜着，子命令名错了往往只剩
//!    一句「没找到命令」。
//! 3. **CLI 有子命令、文档一次都没提** → 红。这是反方向里唯一值得判红的一格：子命令是
//!    **入口**，不是可选项。一个新入口没人知道，等于没做。选项级的反方向（CLI 有参数、
//!    文档没提）仍只提示不计错——那会逼人把 `--help` 抄一遍，文档反而更不可读。
//! 4. **选项存在但不属于这条子命令**（错位）→ 红。`--dir` 是 `serve` 的选项，写成
//!    `assay report-one --dir x` 照样报错，而只查「选项在 CLI 某处存在」的旧口径会放行。
//!
//! 提取来源：`target/release/assay --help` 与每个子命令的 `--help`；二进制不存在时退化为
//! `cargo run -q -p assay -- …`（允许编译）。文档是 `README.md` 与
//! `docs/USER_GUIDE_ZH.md`（代码块与散文都扫）。
//!
//! 退出码：0 = 一致；1 = 有漂移；2 = 文档缺失 / 帮助跑不起来 / 模式写不出来
//! （环境问题，不给结论）。
//!
//! ## 从 python 搬过来时必须照搬的九件事
//!
//! 1. **九条模式原样保留**（[`OPTION`] … [`ASSAY_WORD`]），引擎是 [`crate::rxmin`]。
//!    这道门禁的价值恰恰是「那几条边界判得准」，逐条手写成匹配器就再也看不出对应关系。
//! 2. **选项用窄扫描、子命令用宽扫描**：只有命令词是 assay 的那一行，`--flag` 才算
//!    assay 的选项（否则 `cargo build --release`、`git rev-parse --short HEAD` 全是误报）；
//!    子命令则认任意位置的 `assay <word>`（散文里「用 `assay serve --dir …` 起个服务」
//!    也算提到了 serve）。
//! 3. **续行沿用上一行的判定**（行尾反斜杠）：`assay check … \` 后面那行
//!    `--field-baseline <csv>` 属于同一条命令；而 `cargo build` 之后的续行同理不算。
//! 4. **`first_word` 的取词口径**：带值的选项连值一起跳（`--out out-mine audit` → audit），
//!    `--flag` 只跳自己；`|` 先换成空格再分词；反引号 / 引号从两端剥，`,.;:）)` 只剥右侧；
//!    不是纯 ASCII 小写词的（中文散文、`<占位符>`）直接判「没有子命令」。
//! 5. **`NOT_A_COMMAND`**：`assay --help` / `assay -V` 不是可执行示例。
//! 6. **错位只判「拿不准就不判」的三种行**：行上没有子命令、行上有多个子命令且有一个
//!    收这个选项（叙述句）、行上的子命令本身不存在（已在「多」里报过，别报两遍）。
//! 7. **`Justfile` / `justfile` 两个名字都试**：仓库里是大写 J，macOS 大小写不敏感所以本地
//!    怎么写都能命中，Linux CI 上只认写死的那个名字——配方集合一空，`tamper` / `drift` /
//!    `pack` 全被判成「没人知道」，而这个坑只在推上去之后才炸。
//! 8. **文案逐字对齐**（错位 / 失效 / 多 / 少 / 提示 / 汇总六种），包括「提示（不计错）」
//!    只列前 8 个、`--verbose` 才给全量。
//! 9. **子进程口径**：`--help` 的 stdout 与 stderr 合并着读；非零退出码一律退 2，
//!    报错串里带完整的命令行与退出码。
//!
//! ## 与 python 刻意不同的五处（都登记在 D148）
//!
//! - `--root` 缺省取 cwd（与 `assay-gates` 其余子命令同），python 取脚本所在仓库根。
//! - 文档 / justfile 读盘失败、模式编译失败一律退 2 并给一句话；python 抛 traceback（退 1）。
//!   方向一致（都是非零），但「读不了」与「文档在撒谎」必须分开计数。
//! - 子进程起不来（`Command::output` 失败）退 2；python 抛 `FileNotFoundError`（退 1）。
//! - `--selftest` 失败路径的「期望 / 实际」用 Rust 的 `{:?}`，python 用 `repr()`
//!   （set 的迭代顺序还依赖哈希，逐字复刻没有意义）。**成功路径的 13 行 `✓` 与末行逐字相同。**
//! - 子进程输出按 `from_utf8_lossy` 解码，python 按 locale（`text=True`）。

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::pyscan::{py_read_text, py_split, py_splitlines, py_strip};
use crate::rxmin::{Flags, Regex};

// ── 九条模式（原样保留，注释是原文的）──────────────────────────────

/// 长选项：以字母开头，避免把 `---`、`--`、`-->` 之类的排版符号当成选项。
const OPTION: &str = r"(?<![\w-])--[A-Za-z][A-Za-z0-9_-]*";

/// 顶层帮助里的子命令行：两个空格缩进 + 小写命令名 + 至少两个空格 + 描述。
const COMMAND_LINE: &str = r"^\s{2}([a-z][a-z0-9-]+)\s{2,}\S";

/// Options 段里带值的选项：`--out <OUT>` / `-o, --out <OUT>`。
const VALUED_OPTION: &str = r"(--[A-Za-z][A-Za-z0-9_-]*)\s+<[^>]+>";

/// 子命令候选必须是纯 ASCII 小写词。中文散文里的 `assay 会正确报「字段对不上」`
/// 也会命中 INVOCATION（assay 后面确实跟了空格），但那个词是中文，不算子命令。
const SUBCOMMAND_WORD: &str = r"^[a-z][a-z0-9-]*$";

/// justfile 里的配方。配方可以带参数（`reports n="100":`），所以名字和冒号之间允许别的
/// 字符；`:=` 是赋值（`set shell := [...]`），靠「冒号后必须到行尾 / 注释」排除。
const RECIPE: &str = r"^([a-z][a-z0-9-]*)(?:[^:\n]*):(?:\s*#.*)?$";

/// 文档里裸写的复合命令名（`check-proofs`、`verify-bundle`）。只认**带连字符**的词：
/// `report`、`check`、`history` 这些是普通英文单词，按裸词统计会把整篇散文都算成
/// 「提到了子命令」。
const COMPOUND: &str = r"(?<![\w-])([a-z][a-z0-9]*-[a-z][a-z0-9-]*)(?![\w-])";

/// 一行是不是在**调用 assay**。第一版只按「有没有 --flag」扫，结果把
/// `cargo build --release`、`cargo install trunk --locked`、
/// `git rev-parse --short HEAD` 全当成了 CLI 漂移——4 条全是误报。
const INVOCATION: &str = r"^\s*(?:\$\s+|>\s+|!\s+)?(?:\S*?/)?assay(?=\s|$)";

/// `cargo run -q -p assay -- check --id X` 这种写法也算调用 assay。旧版写的是
/// `.*\s--\s+assay`，而真实写法是 `-p assay -- <子命令>`，那条规则从没匹配上过
/// （一个哑规则比没有更坏：它让人以为覆盖到了）。
const CARGO_RUN: &str = r"cargo\s+run\b.*?\s(?:-p|--package)\s+assay\s+--\s+";

/// 任意位置的 `assay` 词。`(?![-\w])` 挡的是产物名：`assay-audit-2026-11-18.tar.gz`
/// 里的 `assay` 不是命令调用。少了这一条，那种写法后面的第一个小写词（示例里是 `gpg`）
/// 会被当成子命令——一次假红，而且只在加了 `.asc` 后缀之后才冒出来。
const ASSAY_WORD: &str = r"(?<![\w-])assay\b(?![-\w])";

/// 需要与 CLI 对齐的文档。
const DOCS: [&str; 2] = ["README.md", "docs/USER_GUIDE_ZH.md"];

/// justfile 的两个常见写法（见模块头第 7 条）。
const JUSTFILE_NAMES: [&str; 2] = ["Justfile", "justfile"];

/// 文档里 `assay` 之后紧跟这些东西时，不是一条可执行示例（是一条说明）。
const NOT_A_COMMAND: [&str; 4] = ["--help", "-h", "--version", "-V"];

/// 九条模式编译好的样子。编译失败 = 有模式用了 `rxmin` 不认的写法，门禁退 2——
/// 绝不静默把它当成一句普通文本放过（多认一种写法会静默多抓一处，少认一种会静默漏一处）。
struct Patterns {
    option: Regex,
    command_line: Regex,
    valued_option: Regex,
    subcommand_word: Regex,
    recipe: Regex,
    compound: Regex,
    invocation: Regex,
    cargo_run: Regex,
    assay_word: Regex,
}

impl Patterns {
    fn new() -> Result<Patterns, String> {
        Ok(Patterns {
            option: Regex::compile(OPTION, Flags::PLAIN)?,
            command_line: Regex::compile(COMMAND_LINE, Flags::PLAIN)?,
            valued_option: Regex::compile(VALUED_OPTION, Flags::PLAIN)?,
            subcommand_word: Regex::compile(SUBCOMMAND_WORD, Flags::PLAIN)?,
            recipe: Regex::compile(RECIPE, Flags::MULTILINE)?,
            compound: Regex::compile(COMPOUND, Flags::PLAIN)?,
            invocation: Regex::compile(INVOCATION, Flags::PLAIN)?,
            cargo_run: Regex::compile(CARGO_RUN, Flags::PLAIN)?,
            assay_word: Regex::compile(ASSAY_WORD, Flags::PLAIN)?,
        })
    }
}

fn chs(s: &str) -> Vec<char> {
    s.chars().collect()
}

// ── 起子进程读帮助 ──────────────────────────────────────────────────

/// 优先用已构建的 release 二进制；没有就让 cargo 现编。
fn find_binary(root: &Path) -> Option<PathBuf> {
    let candidate = root.join("target").join("release").join("assay");
    if candidate.is_file() && is_executable(&candidate) {
        Some(candidate)
    } else {
        None
    }
}

fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

/// 报错串里那一截命令行：与 python 的 `' '.join(cmd)` 逐字同形。
fn command_line(binary: Option<&Path>, args: &[&str]) -> String {
    let mut parts: Vec<String> = match binary {
        Some(b) => vec![b.to_string_lossy().into_owned()],
        None => ["cargo", "run", "-q", "-p", "assay", "--"]
            .iter()
            .map(|s| s.to_string())
            .collect(),
    };
    parts.extend(args.iter().map(|a| a.to_string()));
    parts.join(" ")
}

/// python `subprocess` 的 returncode：被信号杀掉时是负的信号号。
fn returncode(status: &std::process::ExitStatus) -> i32 {
    if let Some(code) = status.code() {
        return code;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(sig) = status.signal() {
            return -sig;
        }
    }
    -1
}

/// 跑一次 `--help`，返回 stdout+stderr。帮助自身失败是环境问题（退出 2）。
fn run_help(binary: Option<&Path>, root: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = match binary {
        Some(b) => {
            let mut c = std::process::Command::new(b);
            c.args(args);
            c
        }
        None => {
            let mut c = std::process::Command::new("cargo");
            c.args(["run", "-q", "-p", "assay", "--"]);
            c.args(args);
            c
        }
    };
    cmd.current_dir(root);
    let shown = command_line(binary, args);
    let out = cmd.output().map_err(|e| format!("`{shown}` 起不来：{e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "`{shown}` 退出码 {}：\n{}",
            returncode(&out.status),
            py_strip(&stderr)
        ));
    }
    // clap 的 help 走 stdout；个别版本把错误提示写 stderr，合并更稳。
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    Ok(text)
}

// ── 从帮助里提取 CLI 的事实 ──────────────────────────────────────────

/// 从顶层帮助的 Commands 段提取子命令名（`help` 不算）。
fn subcommands(p: &Patterns, top_help: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut in_commands = false;
    for line in py_splitlines(top_help) {
        if py_strip(line) == "Commands:" {
            in_commands = true;
            continue;
        }
        if in_commands {
            if py_strip(line).is_empty() {
                break;
            }
            let cs = chs(line);
            if let Some(m) = p.command_line.find_from(&cs, 0) {
                if m.start == 0 {
                    if let Some(name) = p.command_line.group_string(&cs, &m, 1) {
                        names.push(name);
                    }
                }
            }
        }
    }
    names.into_iter().filter(|n| n != "help").collect()
}

/// 顶层带值的选项（`--out <OUT>`）。用来在文档行里「跳过选项的值」：
/// `assay --out out-mine audit` 的第一个非选项 token 是 `out-mine`，不能当成子命令。
/// 写死一张表会随 `main.rs` 加全局参数而失效，所以从帮助里现读。
fn valued_options(p: &Patterns, top_help: &str) -> BTreeSet<String> {
    let cs = chs(top_help);
    p.valued_option
        .find_all(&cs)
        .into_iter()
        .filter_map(|m| p.valued_option.group_string(&cs, &m, 1))
        .collect()
}

/// 一段文本里出现过的全部长选项（`re.findall` 的口径）。
fn all_options(p: &Patterns, text: &str) -> BTreeSet<String> {
    let cs = chs(text);
    p.option
        .find_all(&cs)
        .into_iter()
        .filter_map(|m| p.option.group_string(&cs, &m, 0))
        .collect()
}

// ── 扫文档 ──────────────────────────────────────────────────────────

/// 这一行是不是在调用 assay（而不是 cargo / git / rustup / just）。
fn is_assay_line(p: &Patterns, line: &str) -> bool {
    let stripped = py_strip(py_strip(line).trim_start_matches('`'));
    let cs = chs(stripped);
    let invocation = p.invocation.find_from(&cs, 0).is_some_and(|m| m.start == 0);
    invocation || p.cargo_run.find_from(&cs, 0).is_some()
}

/// 取一段命令文本里的第一个「非选项」词，即子命令位置。
///
/// 跳过开头的选项：带值的选项连它的值一起跳过（`--out out-mine audit` → audit），
/// `--flag` 形式的布尔项只跳自己。不是纯 ASCII 小写的词（中文散文、`<占位符>`）
/// 直接判为「没有子命令」——`assay 会正确报「字段对不上」` 不该被当成命令。
fn first_word(p: &Patterns, segment: &str, valued: &BTreeSet<String>) -> Option<String> {
    // `assay check --source a | assay report` 这种用竖线写两条命令的散文，
    // 分词时不能把 `|` 粘在词上。
    let replaced = segment.replace('|', " ");
    let tokens = py_split(&replaced);
    let mut index = 0usize;
    while index < tokens.len() {
        let token = tokens[index];
        if token.starts_with('-') {
            index += if valued.contains(token) { 2 } else { 1 };
            continue;
        }
        let word = token
            .trim_matches(['`', '\'', '"'])
            .trim_end_matches([',', '.', ';', ':', '）', ')']);
        let cs = chs(word);
        // `SUBCOMMAND_WORD.match(word)`：两端都锚住，所以等于「整串匹配」。
        return match p.subcommand_word.find_from(&cs, 0) {
            Some(m) if m.start == 0 && m.end == cs.len() => Some(word.to_string()),
            _ => None,
        };
    }
    None
}

/// 一条文档行上出现的子命令（可能不止一个）。
///
/// 一行里凡是有 `assay` 就切一段出来判一次：`先跑 assay check 再跑 assay report`
/// 两个都算提到；`cargo run -q -p assay -- beta` 也算一处。另外把裸写的**复合**命令名
/// （`check-proofs`）也算上，但只认 CLI 真的有的名字——不查 `known` 的话，
/// `human-in-the-loop` 这种普通连字符词会被当成子命令。
fn doc_subcommands(
    p: &Patterns,
    line: &str,
    valued: &BTreeSet<String>,
    known: &BTreeSet<String>,
) -> Vec<String> {
    let cs = chs(line);
    let mut segments: Vec<String> = Vec::new();
    for m in p.cargo_run.find_all(&cs) {
        segments.push(cs[m.end..].iter().collect());
    }
    for m in p.assay_word.find_all(&cs) {
        segments.push(cs[m.end..].iter().collect());
    }
    let mut found: Vec<String> = Vec::new();
    for segment in &segments {
        if let Some(sub) = first_word(p, segment, valued) {
            if !NOT_A_COMMAND.iter().any(|x| *x == sub) && !found.contains(&sub) {
                found.push(sub);
            }
        }
    }
    for m in p.compound.find_all(&cs) {
        if let Some(sub) = p.compound.group_string(&cs, &m, 1) {
            if known.contains(&sub) && !found.contains(&sub) {
                found.push(sub);
            }
        }
    }
    found
}

/// （行号, 文本）清单：扫描结果按「选项」「子命令」分成两份。
type LineItems = Vec<(usize, String)>;

/// 返回（行号, 选项）与（行号, 子命令）两份清单。
///
/// 选项只认 assay 命令行（窄扫描）；子命令认任意位置的 `assay <word>`（宽扫描）。
fn scan_lines(
    p: &Patterns,
    lines: &[&str],
    valued: &BTreeSet<String>,
    known: &BTreeSet<String>,
) -> (LineItems, LineItems) {
    let mut options: LineItems = Vec::new();
    let mut commands: LineItems = Vec::new();
    let mut continuing = false;
    let mut in_assay = false;
    for (idx, line) in lines.iter().enumerate() {
        let lineno = idx + 1;
        if !continuing {
            in_assay = is_assay_line(p, line);
        }
        if in_assay {
            let cs = chs(line);
            for m in p.option.find_all(&cs) {
                if let Some(opt) = p.option.group_string(&cs, &m, 0) {
                    options.push((lineno, opt));
                }
            }
        }
        for sub in doc_subcommands(p, line, valued, known) {
            commands.push((lineno, sub));
        }
        continuing = py_strip(line).ends_with('\\');
    }
    (options, commands)
}

/// （行号, 选项, 子命令）：CLI 里确实有这个选项，但不是**这条**子命令的。
///
/// 拿不准的行不判：行上没有子命令（续行、`assay --help` 这类）；行上有多个子命令
/// （`assay check … | assay report` 这种叙述），只要有一个子命令收这个选项就算过；
/// 这一行写的子命令本身不存在（已在「多」里报过，别报两遍）。
fn misplaced_options(
    hits: &[(usize, String)],
    subs_by_line: &BTreeMap<usize, Vec<String>>,
    options_by_command: &BTreeMap<String, BTreeSet<String>>,
) -> Vec<(usize, String, String)> {
    let mut problems = Vec::new();
    for (lineno, option) in hits {
        let subs = subs_by_line.get(lineno).cloned().unwrap_or_default();
        let known_subs: Vec<&String> = subs
            .iter()
            .filter(|s| options_by_command.contains_key(*s))
            .collect();
        if subs.is_empty() || known_subs.len() != subs.len() {
            continue;
        }
        if known_subs
            .iter()
            .any(|s| options_by_command[*s].contains(option))
        {
            continue;
        }
        let joined = known_subs
            .iter()
            .map(|s| s.as_str())
            .collect::<Vec<_>>()
            .join("/");
        problems.push((*lineno, option.clone(), joined));
    }
    problems
}

/// justfile 里对外的配方名（`_` 开头与注释行不算）。
fn just_recipes(p: &Patterns, root: &Path) -> Result<BTreeSet<String>, String> {
    for name in JUSTFILE_NAMES {
        let path = root.join(name);
        if path.is_file() {
            let text = py_read_text(&path).map_err(|e| format!("{name}：{e}"))?;
            let cs = chs(&text);
            return Ok(p
                .recipe
                .find_all(&cs)
                .into_iter()
                .filter_map(|m| p.recipe.group_string(&cs, &m, 1))
                .collect());
        }
    }
    Ok(BTreeSet::new())
}

// ── 结论 ────────────────────────────────────────────────────────────

/// 四个方向的比对结果。字段名即结论，不另设布尔开关。
struct Report {
    cli_options: BTreeSet<String>,
    cli_subcommands: BTreeSet<String>,
    doc_options: BTreeSet<String>,
    doc_subcommands: BTreeSet<String>,
    just_recipes: BTreeSet<String>,
    misplaced: Vec<(usize, String, String)>,
}

impl Report {
    fn broken_options(&self) -> Vec<String> {
        self.doc_options
            .difference(&self.cli_options)
            .cloned()
            .collect()
    }

    fn broken_subcommands(&self) -> Vec<String> {
        self.doc_subcommands
            .difference(&self.cli_subcommands)
            .cloned()
            .collect()
    }

    /// just 配方是「另一个入口」：文档里 `just tamper` 一句同样让人找到路。
    fn missing_subcommands(&self) -> Vec<String> {
        self.cli_subcommands
            .iter()
            .filter(|s| !self.doc_subcommands.contains(*s) && !self.just_recipes.contains(*s))
            .cloned()
            .collect()
    }

    fn cli_only_options(&self) -> Vec<String> {
        self.cli_options
            .difference(&self.doc_options)
            .cloned()
            .collect()
    }

    fn ok(&self) -> bool {
        self.broken_options().is_empty()
            && self.broken_subcommands().is_empty()
            && self.missing_subcommands().is_empty()
            && self.misplaced.is_empty()
    }
}

/// 判不了的那几种（都退 2，不给结论）。
enum Fail {
    /// 起不了或跑不动 CLI 帮助。
    Help(String),
    /// 文档不存在。
    MissingDoc(String),
    /// 文档 / justfile 读不了。
    Unreadable(String),
}

fn check(root: &Path, p: &Patterns, verbose: bool) -> Result<u8, Fail> {
    let binary = find_binary(root);
    let bin = binary.as_deref();
    let top_help = run_help(bin, root, &["--help"]).map_err(Fail::Help)?;
    let commands = subcommands(p, &top_help);
    let valued = valued_options(p, &top_help);
    // 逐个子命令记一份选项表：只查「选项在 CLI 某处存在」会漏掉
    // `assay report-one --dir x` 这种「选项是真的，但不属于这条命令」的写法。
    let global_options = all_options(p, &top_help);
    let mut options_by_command: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    options_by_command.insert(String::new(), global_options.clone());
    for cmd in &commands {
        let help = run_help(bin, root, &[cmd.as_str(), "--help"]).map_err(Fail::Help)?;
        let mut set = global_options.clone();
        set.extend(all_options(p, &help));
        options_by_command.insert(cmd.clone(), set);
    }
    let cli_options: BTreeSet<String> = options_by_command.values().flatten().cloned().collect();
    let known: BTreeSet<String> = commands.iter().cloned().collect();

    let mut doc_hits: Vec<(String, usize, String)> = Vec::new();
    let mut doc_commands: Vec<(String, usize, String)> = Vec::new();
    let mut misplaced: Vec<(usize, String, String)> = Vec::new();
    for rel in DOCS {
        let path = root.join(rel);
        if !path.exists() {
            return Err(Fail::MissingDoc(rel.to_string()));
        }
        let text = py_read_text(&path).map_err(|e| Fail::Unreadable(format!("{rel}：{e}")))?;
        let lines = py_splitlines(&text);
        let (options, subs) = scan_lines(p, &lines, &valued, &known);
        let mut subs_by_line: BTreeMap<usize, Vec<String>> = BTreeMap::new();
        for (lineno, sub) in &subs {
            subs_by_line.entry(*lineno).or_default().push(sub.clone());
        }
        for (lineno, opt) in &options {
            doc_hits.push((rel.to_string(), *lineno, opt.clone()));
        }
        for (lineno, sub) in &subs {
            doc_commands.push((rel.to_string(), *lineno, sub.clone()));
        }
        for (lineno, opt, sub) in misplaced_options(&options, &subs_by_line, &options_by_command) {
            println!("{rel}:{lineno}  {opt}  不是 `assay {sub}` 的选项（写错命令了？）");
            misplaced.push((lineno, opt, sub));
        }
    }

    let recipes = just_recipes(p, root).map_err(Fail::Unreadable)?;
    let report = Report {
        cli_options,
        cli_subcommands: known,
        doc_options: doc_hits.iter().map(|(_, _, opt)| opt.clone()).collect(),
        doc_subcommands: doc_commands.iter().map(|(_, _, sub)| sub.clone()).collect(),
        just_recipes: recipes,
        misplaced,
    };

    let broken_options = report.broken_options();
    for (rel, lineno, opt) in &doc_hits {
        if broken_options.contains(opt) {
            println!("{rel}:{lineno}  {opt}  在 CLI 里不存在");
        }
    }
    let broken_subcommands = report.broken_subcommands();
    for (rel, lineno, sub) in &doc_commands {
        if broken_subcommands.contains(sub) {
            println!("{rel}:{lineno}  assay {sub}  不是 CLI 的子命令（改名了？）");
        }
    }
    let missing = report.missing_subcommands();
    if !missing.is_empty() {
        println!(
            "CLI 子命令没在任何对外文档或 just 配方里出现过：{}",
            missing.join(" ")
        );
        println!("  在 README 或 docs/USER_GUIDE_ZH.md 里给一条能照抄的最小示例即可。");
    }

    let cli_only = report.cli_only_options();
    if !cli_only.is_empty() {
        // 只报个数 + 前几个：每次 just check 刷 32 个参数名，人就不看了。
        // 要看全量用 `--verbose`。这个方向本来就不判红，噪声只会让门禁被忽略。
        let shown = cli_only
            .iter()
            .take(8)
            .cloned()
            .collect::<Vec<_>>()
            .join(" ");
        let more = if cli_only.len() <= 8 {
            String::new()
        } else {
            format!(" …（共 {} 个，--verbose 看全量）", cli_only.len())
        };
        println!(
            "提示（不计错）：CLI 有但文档未提 {} 个：{shown}{more}",
            cli_only.len()
        );
        if verbose {
            println!("  {}", cli_only.join(" "));
        }
    }

    println!(
        "选项：CLI {} 个 / 文档 {} 个 / 失效 {} 个 / 错位 {} 个；\
         子命令：CLI {} 个 / 文档 {} 个 / 多 {} 个 / 少 {} 个",
        report.cli_options.len(),
        report.doc_options.len(),
        broken_options.len(),
        report.misplaced.len(),
        report.cli_subcommands.len(),
        report.doc_subcommands.len(),
        broken_subcommands.len(),
        missing.len()
    );
    Ok(if report.ok() { 0 } else { 1 })
}

// ── 自测 ────────────────────────────────────────────────────────────

/// 一条自测的结论。五个变体对应 python 里五种 `got` / `want` 的形状。
#[derive(Clone, Debug, PartialEq, Eq)]
enum Got {
    Pair(Vec<String>, Vec<String>),
    List(Vec<String>),
    Set(BTreeSet<String>),
    Misplaced(Vec<(usize, String, String)>),
    JustNames(BTreeSet<(String, usize)>),
}

fn set_of(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| s.to_string()).collect()
}

fn list_of(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// 两个文件名各造一个目录，确认都能读出配方。
///
/// 每个名字一个独立子目录：macOS 的文件系统大小写不敏感，`Justfile` 与 `justfile`
/// 若放在同一目录里会撞成同一个 inode。
fn read_both_justfile_names(p: &Patterns) -> BTreeSet<(String, usize)> {
    let mut found = BTreeSet::new();
    let tmp = crate::TempDir::new("helpdocs-justfile");
    for (index, name) in JUSTFILE_NAMES.iter().enumerate() {
        let path = tmp.write(&format!("case{index}/{name}"), "alpha:\n    echo hi\n");
        let room = path.parent().expect("刚写的文件必有父目录");
        if let Ok(recipes) = just_recipes(p, room) {
            if !recipes.is_empty() {
                found.insert((name.to_string(), recipes.len()));
            }
        }
    }
    found
}

/// 在假帮助 / 假文档上把四类破法各造一遍，不碰真二进制。
fn selftest() -> u8 {
    let p = match Patterns::new() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            return 2;
        }
    };
    let fake_help = "\
Usage: assay [OPTIONS] <COMMAND>

Commands:
  alpha            第一个子命令
  beta             第二个子命令
  gamma            第三个子命令，文档与 just 都没有

Options:
      --out <OUT>        产物目录
      --source <SOURCE>  数据源
  -h, --help             Print help
";
    let fake_just = "\
# alpha: 注释里的东西不是配方
beta:
    ./target/release/assay beta --out out-full

_hidden:
    ./target/release/assay beta
";
    let valued = valued_options(&p, fake_help);
    let subs = subcommands(&p, fake_help);
    let global_options = all_options(&p, fake_help);
    // 假的逐子命令表：`--limit` 只有 alpha 收，beta 不收。
    let mut options_by_command: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    options_by_command.insert(String::new(), global_options.clone());
    for cmd in ["alpha", "beta", "gamma"] {
        let mut set = global_options.clone();
        if cmd == "alpha" {
            set.insert("--limit".to_string());
        }
        options_by_command.insert(cmd.to_string(), set);
    }
    let cli_options: BTreeSet<String> = options_by_command.values().flatten().cloned().collect();
    let recipes: BTreeSet<String> = {
        let cs = chs(fake_just);
        p.recipe
            .find_all(&cs)
            .into_iter()
            .filter_map(|m| p.recipe.group_string(&cs, &m, 1))
            .collect()
    };
    // `known` 取自**解析出来的**子命令而不是写死三个名字：python 那边也是
    // `set(subs)`，写死会让「子命令解析坏了」这条路径在自测里永远跑不到。
    let known: BTreeSet<String> = subs.iter().cloned().collect();

    let check_doc = |doc: &str| -> Report {
        let lines = py_splitlines(doc);
        let (options, commands) = scan_lines(&p, &lines, &valued, &known);
        let mut subs_by_line: BTreeMap<usize, Vec<String>> = BTreeMap::new();
        for (lineno, sub) in &commands {
            subs_by_line.entry(*lineno).or_default().push(sub.clone());
        }
        Report {
            cli_options: cli_options.clone(),
            cli_subcommands: known.clone(),
            doc_options: options.iter().map(|(_, o)| o.clone()).collect(),
            doc_subcommands: commands.iter().map(|(_, s)| s.clone()).collect(),
            just_recipes: recipes.clone(),
            misplaced: misplaced_options(&options, &subs_by_line, &options_by_command),
        }
    };

    let good = "\
```bash
./assay --out out-mine --source mydata.json alpha --limit 3
./assay beta out-mine/items.jsonl
```

> 承诺多了、实际没给， assay 会正确报「字段对不上」——中文散文不该被当成命令。
";
    let good_with_opt = format!("{good}\n./assay alpha --nope\n");
    let good_with_sub = format!("{good}\n./assay gama --limit 3\n");
    let only_alpha = "./assay alpha --limit 3\n";

    let cases: Vec<(String, Got, Got)> = vec![
        (
            "正例：两条真命令 + 一句中文散文，没有失效的选项或子命令".to_string(),
            {
                let r = check_doc(good);
                Got::Pair(r.broken_options(), r.broken_subcommands())
            },
            Got::Pair(Vec::new(), Vec::new()),
        ),
        (
            "反例：文档写了不存在的选项 --nope".to_string(),
            Got::List(check_doc(&good_with_opt).broken_options()),
            Got::List(list_of(&["--nope"])),
        ),
        (
            "反例：文档写了不存在的子命令 gama".to_string(),
            Got::List(check_doc(&good_with_sub).broken_subcommands()),
            Got::List(list_of(&["gama"])),
        ),
        (
            "反例：CLI 有 gamma，文档没提、just 也没包，判缺失".to_string(),
            Got::List(check_doc(only_alpha).missing_subcommands()),
            Got::List(list_of(&["gamma"])),
        ),
        (
            "正例：`--out` 的值不会被当成子命令".to_string(),
            Got::Set(check_doc("./assay --out out-mine alpha\n").doc_subcommands),
            Got::Set(set_of(&["alpha"])),
        ),
        (
            "正例：`cargo run -q -p assay --` 也认得出子命令".to_string(),
            Got::Set(check_doc("cargo run -q -p assay -- beta --limit 1\n").doc_subcommands),
            Got::Set(set_of(&["beta"])),
        ),
        (
            "正例：just 里有同名配方算覆盖（beta 于是不算缺失）".to_string(),
            Got::List(check_doc(only_alpha).missing_subcommands()),
            Got::List(list_of(&["gamma"])),
        ),
        (
            "正例：注释行与 `_` 开头的内部配方都不算对外入口".to_string(),
            Got::Set(recipes.clone()),
            Got::Set(set_of(&["beta"])),
        ),
        (
            "反例：`--limit` 只有 alpha 收，写成 `assay beta --limit` 判错位".to_string(),
            Got::Misplaced(check_doc("./assay beta --limit 3\n").misplaced),
            Got::Misplaced(vec![(1, "--limit".to_string(), "beta".to_string())]),
        ),
        (
            "正例：同一个选项写在收它的子命令上，不算错位".to_string(),
            Got::Misplaced(check_doc("./assay alpha --limit 3\n").misplaced),
            Got::Misplaced(Vec::new()),
        ),
        (
            "正例：续行上的选项不误报（那行没有 assay 词，判不了就不判）".to_string(),
            Got::Misplaced(check_doc("./assay alpha \\\n  --limit 3\n").misplaced),
            Got::Misplaced(Vec::new()),
        ),
        (
            "正例：`Justfile` 与 `justfile` 两个名字都读得到".to_string(),
            Got::JustNames(read_both_justfile_names(&p)),
            Got::JustNames(
                [
                    ("Justfile".to_string(), 1usize),
                    ("justfile".to_string(), 1usize),
                ]
                .into_iter()
                .collect(),
            ),
        ),
        (
            "正例：产物名 assay-audit-… 不算命令（后面的 gpg 也不该被子命令捡走）".to_string(),
            Got::Set(
                check_doc(
                    "产物在 `dist/assay-audit-2026-11-18.tar.gz.asc`，对方 gpg --verify a b\n",
                )
                .doc_subcommands,
            ),
            Got::Set(BTreeSet::new()),
        ),
    ];

    let mut failed = 0usize;
    for (title, got, want) in &cases {
        if got == want {
            println!("  ✓ {title}");
        } else {
            failed += 1;
            println!("  ✗ {title}\n      期望 {want:?}\n      实际 {got:?}");
        }
    }
    if failed > 0 {
        println!("自测失败：{failed} 条不对");
        return 1;
    }
    println!("自测通过：{} 条，四类破法都会红，正例不误杀。", cases.len());
    0
}

// ── 命令行 ──────────────────────────────────────────────────────────

pub fn cli(argv: &[String]) -> u8 {
    let parsed = match crate::parse(argv, &["root"], &["verbose", "selftest"]) {
        Ok(p) => p,
        Err(err) => {
            eprintln!(
                "{err}\n  assay-gates check-help-docs [--root <仓库根>] [--verbose] [--selftest]"
            );
            return 2;
        }
    };
    if parsed.has("selftest") {
        return selftest();
    }
    let given = crate::flag_path(&parsed, "root")
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let root = PathBuf::from(crate::links::resolve_root(&given));
    let p = match Patterns::new() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            return 2;
        }
    };
    match check(&root, &p, parsed.has("verbose")) {
        Ok(code) => code,
        Err(Fail::Help(e)) => {
            eprintln!("无法读取 CLI 帮助：{e}");
            2
        }
        Err(Fail::MissingDoc(rel)) => {
            eprintln!("缺少文档：{rel}");
            2
        }
        Err(Fail::Unreadable(e)) => {
            eprintln!("读不了文件：{e}");
            2
        }
    }
}

// ── 单元测试 ────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn patterns() -> Patterns {
        Patterns::new().expect("九条模式都应当能被 rxmin 编译")
    }

    #[test]
    fn the_cli_selftest_passes() {
        assert_eq!(
            selftest(),
            0,
            "自测必须全绿：它证明四类破法都会红、正例不误杀"
        );
    }

    /// 九条模式必须全都能编译。少认一种写法会在**运行时**才退 2，
    /// 而那种红看起来像「assay 没构建出来」。
    #[test]
    fn every_pattern_compiles() {
        let p = patterns();
        for (name, re) in [
            ("OPTION", &p.option),
            ("COMMAND_LINE", &p.command_line),
            ("VALUED_OPTION", &p.valued_option),
            ("SUBCOMMAND_WORD", &p.subcommand_word),
            ("RECIPE", &p.recipe),
            ("COMPOUND", &p.compound),
            ("INVOCATION", &p.invocation),
            ("CARGO_RUN", &p.cargo_run),
            ("ASSAY_WORD", &p.assay_word),
        ] {
            // 编译过了才拿得到；这里只钉「每一条都在」，并顺手跑一次空串确认不 panic。
            let _ = re.count(&chs(""));
            assert!(!name.is_empty());
        }
    }

    #[test]
    fn first_word_skips_valued_options_and_rejects_non_ascii() {
        let p = patterns();
        let valued = set_of(&["--out", "--source"]);
        assert_eq!(
            first_word(&p, " --out out-mine audit", &valued).as_deref(),
            Some("audit")
        );
        // 布尔项只跳自己。
        assert_eq!(
            first_word(&p, " --verbose audit", &valued).as_deref(),
            Some("audit")
        );
        // 中文散文不是子命令。
        assert_eq!(first_word(&p, " 会正确报「字段对不上」", &valued), None);
        // `<占位符>` 也不是。
        assert_eq!(first_word(&p, " <CSV>", &valued), None);
        // 竖线先换成空格，不粘在词上。
        assert_eq!(
            first_word(&p, " check | assay report", &valued).as_deref(),
            Some("check")
        );
        // 两端剥反引号与引号，右侧剥标点。
        assert_eq!(
            first_word(&p, " `report`", &valued).as_deref(),
            Some("report")
        );
        assert_eq!(
            first_word(&p, " report,", &valued).as_deref(),
            Some("report")
        );
        // 剥的顺序是「先两端剥引号、再右侧剥标点」：标点一挡，尾巴上那个反引号就剥不掉，
        // 整串于是不是子命令。照搬 python 的行为，不顺手「修好」它——改剥的顺序就是改判据，
        // 而两侧必须逐字对齐。
        assert_eq!(first_word(&p, " `report`,", &valued), None);
        assert_eq!(first_word(&p, " `report`）", &valued), None);
        // 只有选项没有词：没有子命令。
        assert_eq!(first_word(&p, " --help", &valued), None);
    }

    #[test]
    fn continuation_inherits_the_assay_verdict_and_others_do_not() {
        let p = patterns();
        let valued = set_of(&["--out"]);
        let known = set_of(&["check"]);
        let lines = [
            "assay check \\",
            "  --out out-mine",
            "cargo build \\",
            "  --release",
        ];
        let (options, _) = scan_lines(&p, &lines, &valued, &known);
        let got: Vec<(usize, String)> = options;
        assert_eq!(got, vec![(2, "--out".to_string())]);
    }

    #[test]
    fn artifact_names_and_prose_are_not_invocations() {
        let p = patterns();
        let valued = BTreeSet::new();
        let known = set_of(&["audit", "report-one"]);
        let line = "产物在 `dist/assay-audit-2026-11-18.tar.gz.asc`，对方 gpg --verify a b";
        assert!(doc_subcommands(&p, line, &valued, &known).is_empty());
        // 裸写的复合命令名只要 CLI 真的有就算提到。
        assert_eq!(
            doc_subcommands(&p, "见 `report-one` 那条命令", &valued, &known),
            vec!["report-one".to_string()]
        );
        // 不在 known 里的连字符词不算。
        assert!(doc_subcommands(&p, "这是 human-in-the-loop 的活", &valued, &known).is_empty());
    }

    #[test]
    fn misplaced_skips_lines_it_cannot_judge() {
        let mut options_by_command: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        options_by_command.insert(String::new(), set_of(&["--out"]));
        options_by_command.insert("alpha".to_string(), set_of(&["--out", "--limit"]));
        options_by_command.insert("beta".to_string(), set_of(&["--out"]));

        let mut subs_by_line: BTreeMap<usize, Vec<String>> = BTreeMap::new();
        subs_by_line.insert(1, vec!["beta".to_string()]);
        subs_by_line.insert(2, vec!["alpha".to_string(), "beta".to_string()]);
        subs_by_line.insert(3, vec!["gama".to_string()]);
        let hits = vec![
            (1, "--limit".to_string()),
            (2, "--limit".to_string()),
            (3, "--limit".to_string()),
            (4, "--limit".to_string()),
        ];
        let got = misplaced_options(&hits, &subs_by_line, &options_by_command);
        // 第 1 行：beta 不收 → 判错位；第 2 行有一个子命令收 → 放行；
        // 第 3 行子命令本身不存在（已在「多」里报过）→ 不判；第 4 行没有子命令 → 不判。
        assert_eq!(got, vec![(1, "--limit".to_string(), "beta".to_string())]);
    }

    #[test]
    fn recipe_pattern_reads_both_justfile_spellings() {
        let p = patterns();
        let found = read_both_justfile_names(&p);
        assert_eq!(
            found,
            [
                ("Justfile".to_string(), 1usize),
                ("justfile".to_string(), 1usize)
            ]
            .into_iter()
            .collect()
        );
    }
}
