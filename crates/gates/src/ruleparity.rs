//! 规则规格 ↔ 实现的穷举对账：`lake build` → 现算对照表 → 交给 `cargo test --test rule_parity`。
//!
//! 迁自 `scripts/check-rule-parity.py`（235 行，D150）。判据、报错文案、检查顺序逐字照搬：
//! 这道门禁的输出就是「规格与实现有没有对上」这句话本身，文案进了两侧对账的基线。
//!
//! 为什么要有它：`TopProofs.lean` 证的是「这批数据满足阈值」，规则是给定的前提。
//! `checks::fires_core` 如果把 `>` 写成 `>=`，定理照样全过——定理与实现用的是同一份代码。
//! `lean/FiresSpec.lean` 是规则「应该是什么」的**独立**描述，本门禁让它在
//! 640 组输入 × 10 条规则 = 6,400 条结论上与实现逐条对账，另加 18 条阈值边界结论。
//!
//! 三段各管一类错（顺序不能换，前一段的产物是后一段的输入）：
//!
//! 1. `lake build`：规格与生成器过类型检查（含边界定理，拒绝 `sorry`）；
//! 2. `lake env lean --run Parity.lean`：把求值结果打到临时表的 stdout，随后做**形状校验**；
//! 3. `cargo test -p assay-core --test rule_parity -- --ignored`：Rust 侧逐行重算并比对。
//!
//! 形状校验为什么在中间而不是交给第 3 段：表是 `lake` 打出来的，段数、行数、分隔行的存在性
//! 都是「规格那边改了没」的证据。少了这一段，`Parity.lean` 少打一段 `-- lag --` 会让 Rust 测试
//! 拿到一张少 18 行的表并照样报「一致」——阈值写反时两侧会一起对上，那正是这一段唯一防的事。
//!
//! 对照表**不入库**（原脚本就这么写，这里也照做）：入库的表会变成可手改的第三个真相，
//! 而它唯一合法的来源是规格的现算结果。也因此本模块**刻意不提供** `--table` 之类的注入口：
//! 加了就等于允许用旧表换一次绿。对账时用的是 PATH 前置的假 `lake`（见 `docs/DECISIONS.md` D150）。
//!
//! 真实树基线（迁移前 python 侧实测，两侧逐字对）：
//!
//! ```text
//! lake build：规格与边界定理通过
//! 对照表：6400 行（640 组输入 × 10 条规则）
//! 阈值边界：18 行（6 个阈值 × 3 个见证点）
//! PASS 规格 ↔ 实现逐条一致：6400 + 18 条结论
//! ```
//!
//! 与 python 的已知差异只有两类，都不改变真实树上的判定：
//!
//! 1. **`--root` 与用法错的提示语**。python 的 ROOT 取自 `Path(__file__).parent.parent`，
//!    没有这个开关（给了会被 argparse 退 2 拒掉），参数写错时打的是 argparse 那两行；
//!    这里按 gates crate 的统一约定收 `--root`（默认值仍是 cwd），用法错打的是 crate
//!    那一句「未知参数 / 不认位置参数 + 本行用法」。两侧退出码相同。
//! 2. **原实现会崩的地方这里给一句话**，退出码不变：
//!    - 表不是合法 UTF-8：python 的 `read_text(encoding="utf-8")` 抛 `UnicodeDecodeError`
//!      （未捕获，退 1 + traceback），这里打 `对照表读不成文本：…` 退 1；
//!    - `--selftest` 要翻某一行的结论而那一行没有逗号：python 在 `parts[1]` 上抛
//!      `IndexError`（退 1），这里打一句「自测样本造不出来」（退 1）；
//!    - 找到的工具起不来（被并发删掉、权限只给 root）：python 抛 `FileNotFoundError`（退 1），
//!      这里退 2——「起不来」是环境问题，不是「规格与实现不一致」，把它报成 1 会让 CI
//!      把一台没装齐的机器判成判据失败。见 AGENTS.md「先摸错误行再判门禁红」。
//!
//! 三处**不声称对齐**、只在自造样本里可达的细节，写清楚而不是当作已对齐：
//! `shutil.which` 用 `os.access(X_OK)` 按当前 uid 判可执行，这里按「任一 x 位」判（归属不对时
//! 两侧会选到不同的候选）；子进程输出这里用 lossy 解码，CPython 是严格解码 + 抛异常；
//! PATH 分隔符硬写 `:`、不看 `PATHEXT`（python 两者都跟平台走），本仓库只在 macOS / Linux
//! 上跑这道门禁，所以不打算为它加一层平台分支。
//!
//! 反而是**子进程输出的换行**必须对齐，而这一步很容易漏：python 的
//! `subprocess.run(text=True)` 对抓回来的 stdout / stderr 做 universal newlines，所以
//! `cr-only` 那张表在第 3 段抛出的 panic 文案里，那 18 个 `\r` 已经被翻成 `\n`
//! （41 行 vs 23 行，字节数相同——只看退出码时两边都是 rc=1，很像已经对齐）。
//! 这里同样过一次 [`normalize_newlines`]，两侧才能逐字对得上。
//!
//! 退出码：0 规格与实现逐条一致 / 1 有不一致、表形状不对、门禁形同虚设 / 2 缺工具或用法不对。

use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::pyscan::{normalize_newlines, py_read_text, py_splitlines, py_strip};

const TABLE_ENV: &str = "ASSAY_RULE_PARITY_TABLE";

/// 主表表头。真值由 `parity_literals_are_one_ruler_across_three_files` 与
/// `lean/Parity.lean`、`crates/core/tests/rule_parity.rs` 对钉——三处副本任何一处改了
/// 而另两处没改，第 3 段会「读到一张空表」而不是报「域变了」。
const HEADER: &str =
    "schema,all_empty_cols,empty_rate_high,desc_len,has_preview,sample_rows,stopped,overdue,kind,verdict";

/// 两段之间的分隔行。比较用**精确相等**且取首次出现（python 的 `rows.index`）：
/// `marker-pad` 样本（分隔行尾部多一个空格）必须判「缺段」，任何「顺手 strip 一下」的
/// 实现会把它认成合法分隔行，然后报一个**不同**的理由。
const LAG_MARKER: &str = "-- lag --";
const LAG_HEADER: &str = "days,limit,verdict";

const EXPECTED_ROWS: usize = 6_400;
const EXPECTED_LAG_ROWS: usize = 18;

/// 两处 `need("lake")` 的提示语**故意不同**（build 那处多一句 lean-toolchain）。
/// 统一成一句更整齐，但文案是对账基线的一部分，照搬不修。
const HINT_LAKE_BUILD: &str =
    "装 elan：https://github.com/leanprover/elan，工具链由仓库根 lean-toolchain 指定";
const HINT_LAKE_RUN: &str = "装 elan：https://github.com/leanprover/elan";
const HINT_CARGO: &str = "装 Rust 工具链";

/// 一次 `fail()`。python 用 `SystemExit` 从任意深度跳出，这里把「码」显式带出来：
/// 直接 `process::exit` 会让退出码没法被单测断言（在 `cargo test` 里等于杀掉整个测试进程）。
#[derive(Debug)]
struct Fail {
    msg: String,
    code: u8,
}

impl Fail {
    fn new(msg: impl Into<String>, code: u8) -> Self {
        Self {
            msg: msg.into(),
            code,
        }
    }
}

type Gate<T> = Result<T, Fail>;

fn fail<T>(msg: impl Into<String>, code: u8) -> Gate<T> {
    Err(Fail::new(msg, code))
}

// ── 找工具 ────────────────────────────────────────────────────────────────

/// `shutil.which(name)`：按 PATH 顺序找第一个**可执行文件**。
///
/// 三条行为是 python 的，不是我们的选择，所以逐条实现而不是「差不多就行」：
/// 空条目算 cwd 且**不参与去重**；重复目录只查一次；目录本身不算命中（`os.path.isdir`）。
///
/// 返回的是「PATH 里那条目录 + 名字」拼出来的路径，**可能是相对路径**，也不 canonicalize：
/// python 把它直接交给 `subprocess.run(..., cwd=LEAN_DIR)`，相对条目因此是相对**子进程 cwd**
/// 解析的。这里归一成绝对路径会在含相对 PATH 条目的机器上换语义——两侧从此找的不是同一个文件。
fn which_from(path: &str, name: &str) -> Option<PathBuf> {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for dir in path.split(':') {
        let dir = if dir.is_empty() {
            // python: `if not dirpath: dirpath = os.curdir`，且这一条不进 seen。
            "."
        } else if !seen.insert(dir.to_string()) {
            continue;
        } else {
            dir
        };
        let cand = Path::new(dir).join(name);
        if is_executable(&cand) {
            return Some(cand);
        }
    }
    None
}

/// `shutil.which` 的外层：PATH 未设时用 `os.defpath`（POSIX 是 `:/bin:/usr/bin`），
/// 设成空串则「没找到」——注意这两种情况在 python 里结果不同，不能合并。
fn which(name: &str) -> Option<PathBuf> {
    let path = match std::env::var("PATH") {
        Ok(v) => {
            if v.is_empty() {
                return None;
            }
            v
        }
        Err(_) => ":/bin:/usr/bin".to_string(),
    };
    which_from(&path, name)
}

fn is_executable(p: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // 跟着软链看目标（`os.path.exists` + `isdir` 也是这个意思）：目标不存在就不算命中。
        match std::fs::metadata(p) {
            Ok(md) => md.is_file() && md.permissions().mode() & 0o111 != 0,
            Err(_) => false,
        }
    }
    #[cfg(not(unix))]
    {
        // 不声称对齐 Windows：那边 `shutil.which` 还按 PATHEXT 补后缀、按 `;` 分 PATH。
        // 本门禁要的 `lake` 由 elan 提供、只在 POSIX 上装（见 CONTRIBUTING 的 lean-toolchain 那段），
        // 所以这里只求「编译得过、不会把目录当命中」，不假装 Windows 可用。
        p.is_file()
    }
}

/// 找不到工具 = 环境问题（退 2），不是「对账失败」。原脚本的这句话是关键设计：
/// 一台没装 Lean 的机器上把这道门禁判成红，等于让「没跑」冒充「跑出问题」。
fn need(tool: &str, hint: &str) -> Gate<PathBuf> {
    match which(tool) {
        Some(p) => Ok(p),
        None => fail(
            format!("找不到 {tool}（{hint}）——这是环境问题，不是结论"),
            2,
        ),
    }
}

// ── 跑子进程 ──────────────────────────────────────────────────────────────

/// 子进程结局。`code` 只用来判 0 / 非 0（python 侧也只这么用），所以被信号杀死
/// （`code() == None`）在这里记非零，与 `returncode == -N` 同判。
struct Ran {
    code: i32,
    stdout: String,
    stderr: String,
}

fn run_captured(prog: &Path, args: &[&str], cwd: &Path, env: &[(&str, String)]) -> Gate<Ran> {
    let mut cmd = Command::new(prog);
    cmd.args(args).current_dir(cwd);
    for (k, v) in env {
        cmd.env(k, v);
    }
    let shown = format!("{} {}", prog.display(), args.join(" "));
    let out = cmd
        .output()
        .map_err(|e| Fail::new(format!("`{shown}` 起不来：{e}"), 2))?;
    Ok(Ran {
        code: i32::from(!out.status.success()),
        // python 的 `text=True` 在解码时做 universal newlines，这里同一步：cargo 的 panic
        // 文案会把表里的原始行内容打出来，表带 `\r` 时两侧差的就是十几行换行（见模块头）。
        stdout: normalize_newlines(String::from_utf8_lossy(&out.stdout).into_owned()),
        stderr: normalize_newlines(String::from_utf8_lossy(&out.stderr).into_owned()),
    })
}

/// `print(x, file=sys.stderr)`：原样写完再补一个换行——`x` 自带换行时那行是**空行**。
/// 用 `eprint!` 会少掉那个空行，两侧 stderr 的行数立刻对不上（`build-fail` 样本量的就是这个）。
fn echo_err(s: &str) {
    eprintln!("{s}");
}

/// 第 1 段：`lake build`。证明不过（含 `sorry`）这里就红。
fn build_spec(lake: &Path, lean_dir: &Path) -> Gate<()> {
    let r = run_captured(lake, &["build"], lean_dir, &[])?;
    if r.code != 0 {
        echo_err(&r.stdout);
        echo_err(&r.stderr);
        return fail("lake build 失败：规格或边界定理没通过", 1);
    }
    Ok(())
}

// ── 第 2 段：生成 + 形状校验 ──────────────────────────────────────────────

/// 把 `Parity.lean` 的 stdout 直接落进 `dest`，然后校验形状。
///
/// stdout 走 `Stdio::from(File)` 而不是管道：python 是 `stdout=out`（同一个 fd 重定向），
/// 子进程写什么字节，表里就是什么字节。**不能**在这里做换行归一——第 3 段读的是这份原始字节，
/// 归一会让 `cr-only` 那张表在两侧变成不同的表（实测：它正是靠原始 `\r` 让 Rust 测试报错）。
fn generate_table(lean_dir: &Path, dest: &Path) -> Gate<()> {
    let lake = need("lake", HINT_LAKE_RUN)?;
    let file =
        std::fs::File::create(dest).map_err(|e| Fail::new(format!("建临时对照表失败：{e}"), 2))?;
    let mut cmd = Command::new(&lake);
    let shown = lake.display().to_string();
    let out = cmd
        .args(["env", "lean", "--run", "Parity.lean"])
        .current_dir(lean_dir)
        .stdout(Stdio::from(file))
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| Fail::new(format!("`{shown}` 起不来：{e}"), 2))?
        .wait_with_output()
        .map_err(|e| Fail::new(format!("`{shown}` 等不到退出：{e}"), 2))?;
    if !out.status.success() {
        echo_err(&normalize_newlines(
            String::from_utf8_lossy(&out.stderr).into_owned(),
        ));
        return fail("生成对照表失败", 1);
    }
    let text = py_read_text(dest).map_err(|e| {
        // 差异 2 的第一条：python 在这里抛 UnicodeDecodeError。
        Fail::new(format!("对照表读不成文本：{e}"), 1)
    })?;
    check_shape(&py_splitlines(&text))
}

/// 表形状：分隔行存在（且精确）、两段表头逐字对、两段行数分别等于 6,400 与 18。
///
/// 五条判据的顺序照 python，因为它决定「同时坏两处时先报哪个」，那句话也是文案的一部分。
/// 行数一律「段内元素数 − 1」，即表头也算在段里；段空时不取 `[0]`，走 `not rows` 分支打 `<空>`。
fn check_shape(rows: &[&str]) -> Gate<()> {
    let marker_at = match rows.iter().position(|r| *r == LAG_MARKER) {
        Some(i) => i,
        None => {
            return fail(
                format!("对照表缺 `{LAG_MARKER}` 段：阈值边界（7/10/45/400/90/365）没有对账"),
                1,
            )
        }
    };
    let main_rows = &rows[..marker_at];
    let lag_rows = &rows[marker_at + 1..];
    if main_rows.is_empty() || py_strip(main_rows[0]) != HEADER {
        let shown = main_rows.first().copied().unwrap_or("<空>");
        return fail(format!("对照表表头不对：{shown}"), 1);
    }
    if main_rows.len() - 1 != EXPECTED_ROWS {
        return fail(
            format!(
                "对照表 {} 行，期望 {EXPECTED_ROWS}——域改了却没同步两边",
                main_rows.len() - 1
            ),
            1,
        );
    }
    if lag_rows.is_empty() || py_strip(lag_rows[0]) != LAG_HEADER {
        let shown = lag_rows.first().copied().unwrap_or("<空>");
        return fail(format!("阈值边界段表头不对：{shown}"), 1);
    }
    if lag_rows.len() - 1 != EXPECTED_LAG_ROWS {
        return fail(
            format!(
                "阈值边界段 {} 行，期望 {EXPECTED_LAG_ROWS}——阈值集合或见证点改了却没同步两边",
                lag_rows.len() - 1
            ),
            1,
        );
    }
    Ok(())
}

// ── 第 3 段：交给 Rust 测试 ───────────────────────────────────────────────

fn compare(root: &Path, table: &Path) -> Gate<Ran> {
    let cargo = need("cargo", HINT_CARGO)?;
    let table = table.display().to_string();
    run_captured(
        &cargo,
        &[
            "test",
            "-p",
            "assay-core",
            "--test",
            "rule_parity",
            "--",
            "--ignored",
            "--nocapture",
        ],
        root,
        &[(TABLE_ENV, table)],
    )
}

fn expect_pass(root: &Path, table: &Path) -> Gate<()> {
    let r = compare(root, table)?;
    if r.code != 0 {
        echo_err(&r.stdout);
        echo_err(&r.stderr);
        return fail("规格与实现不一致（或测试没能跑起来）", 1);
    }
    Ok(())
}

/// 破坏样本必须**以预期理由**变红。只要求「非零」是自测最常见的假绿：门禁因为
/// 起不来而红、因为拼错路径而红，都能满足「非零」，但那些都没有证明判据在。
/// 所以还要在 stdout+stderr 里找到那句needle；找不到就报「自测失效」并附前 2000 字。
fn expect_red(root: &Path, label: &str, table: &Path, needle: &str) -> Gate<()> {
    let r = compare(root, table)?;
    let out = format!("{}{}", r.stdout, r.stderr);
    if r.code == 0 {
        return fail(format!("自测失效：{label} 应该让对账失败，但它通过了"), 1);
    }
    if !out.contains(needle) {
        // python 是 `out[:2000]`，切的是**字符**；按字节切会落在多字节中间。
        let head: String = out.chars().take(2000).collect();
        return fail(
            format!("自测失效：{label} 失败了，但不是以预期理由（找不到「{needle}」）\n{head}"),
            1,
        );
    }
    println!("  PASS {label} → 红，且指出了原因");
    Ok(())
}

// ── 破坏样本的构造（纯文本，可单测）─────────────────────────────────────

/// 把第 `idx` 行的结论翻过来：`line.rsplit(",", 1)` 的尾段 strip 后是 `true` 就写 `false`，
/// 否则写 `true`。注意尾段是被**整段替换**的，原来带的空白随之消失（python 同形）。
///
/// 行里没有逗号时 python 会在 `parts[1]` 上抛 IndexError——这里给一句话（见模块头差异 2）。
fn flip_verdict_at(rows: &mut [String], idx: usize) -> Gate<()> {
    let Some(line) = rows.get_mut(idx) else {
        return Ok(());
    };
    let (head, tail) = match line.rsplit_once(',') {
        Some(x) => x,
        None => {
            return fail(
                format!("自测样本造不出来：第 {} 行没有逗号可翻", idx + 1),
                1,
            )
        }
    };
    let next = if py_strip(tail) == "true" {
        "false"
    } else {
        "true"
    };
    *line = format!("{head},{next}");
    Ok(())
}

/// 抽掉一条规则：删掉所有 `no-preview` 的行（按行尾两个精确后缀判，表头与 `-- lag --` 都不含它）。
/// 判据是「行数不足」+「覆盖少一条规则」两条一起响，少了任何一条都能被悄悄少比糊过去。
fn drop_no_preview(rows: &[String]) -> Vec<String> {
    rows.iter()
        .filter(|l| !l.ends_with(",no-preview,true") && !l.ends_with(",no-preview,false"))
        .cloned()
        .collect()
}

/// python 的 `Path.with_name(...)`：同一个父目录下的兄弟文件。
/// （`Path::with_name` 在 std 里仍未稳定，这里用 `parent().join()` 拼出同一个形状。）
fn sibling(table: &Path, name: &str) -> PathBuf {
    table
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map_or_else(|| PathBuf::from(name), |p| p.join(name))
}

/// python 的 `"\n".join(lines) + "\n"` 写到同目录的兄弟文件（`table.with_name(...)`）。
fn write_sibling(table: &Path, name: &str, lines: &[String]) -> Gate<PathBuf> {
    let path = sibling(table, name);
    let mut body = lines.join("\n");
    body.push('\n');
    let mut f = std::fs::File::create(&path)
        .map_err(|e| Fail::new(format!("写自测样本 {name} 失败：{e}"), 2))?;
    f.write_all(body.as_bytes())
        .map_err(|e| Fail::new(format!("写自测样本 {name} 失败：{e}"), 2))?;
    Ok(path)
}

fn write_sibling_raw(table: &Path, name: &str, body: &str) -> Gate<PathBuf> {
    let path = sibling(table, name);
    std::fs::write(&path, body)
        .map_err(|e| Fail::new(format!("写自测样本 {name} 失败：{e}"), 2))?;
    Ok(path)
}

/// 五种结局：① 正面基线必须过，否则下面四个「红」没有意义；② 改一条结论；
/// ③ 抽掉一条规则；④ 两段都只剩表头（空集合上的「一致」是最典型的假绿）；
/// ⑤ 翻一条阈值边界结论（「恰好等于不算超过」写反了）。
///
/// ⑤ 的下标是 `lag_at + 2`：跳过分隔行与段表头，落在第一个见证点上。
fn selftest(root: &Path, table: &Path) -> Gate<()> {
    expect_pass(root, table)?;
    println!("  PASS 正面基线：{EXPECTED_ROWS} + {EXPECTED_LAG_ROWS} 条逐条一致");

    let text = py_read_text(table).map_err(|e| Fail::new(format!("对照表读不成文本：{e}"), 1))?;
    let rows: Vec<String> = py_splitlines(&text)
        .iter()
        .map(|s| (*s).to_string())
        .collect();

    // ② 翻第一条数据行（表头之后那一行）。
    let mut flipped = rows.clone();
    flip_verdict_at(&mut flipped, 1)?;
    let bad = write_sibling(table, "table-flipped.csv", &flipped)?;
    expect_red(root, "改掉一条结论", &bad, "不一致")?;

    // ③ 抽掉 no-preview 整条规则。
    let dropped = drop_no_preview(&rows);
    let bad = write_sibling(table, "table-dropped.csv", &dropped)?;
    expect_red(root, "抽掉一条规则", &bad, "覆盖")?;

    // ④ 两段都只剩表头。这份不走 rows，是硬写的三行。
    let bad = write_sibling_raw(
        table,
        "table-empty.csv",
        &format!("{HEADER}\n{LAG_MARKER}\n{LAG_HEADER}\n"),
    )?;
    expect_red(root, "空表", &bad, "行")?;

    // ⑤ 翻阈值边界段的第一条结论。
    let lag_at = match rows.iter().position(|r| r == LAG_MARKER) {
        Some(i) => i,
        // 到这一步说明 generate_table 的形状校验刚通过，分隔行必然在；真不在就是并发把表改了。
        None => return fail("自测样本造不出来：对照表里没有分隔行", 1),
    };
    let mut lag_flipped = rows.clone();
    flip_verdict_at(&mut lag_flipped, lag_at + 2)?;
    let bad = write_sibling(table, "table-lag-flipped.csv", &lag_flipped)?;
    expect_red(root, "翻掉一条阈值边界结论", &bad, "阈值边界")?;

    Ok(())
}

// ── 入口 ──────────────────────────────────────────────────────────────────

fn gate(root: &Path, with_selftest: bool) -> Gate<()> {
    let lean_dir = root.join("lean");

    // 两段各自 need 一次 lake：python 就是这么写的（第二处还少一句 lean-toolchain）。
    let lake = need("lake", HINT_LAKE_BUILD)?;
    build_spec(&lake, &lean_dir)?;
    println!("lake build：规格与边界定理通过");

    // 表活在临时目录里，`gate` 一返回就没了——这是刻意的（见模块头「对照表不入库」）。
    let tmp = crate::TempDir::new("rule-parity");
    let table = tmp.join("table.csv");
    generate_table(&lean_dir, &table)?;
    println!("对照表：{EXPECTED_ROWS} 行（640 组输入 × 10 条规则）");
    println!("阈值边界：{EXPECTED_LAG_ROWS} 行（6 个阈值 × 3 个见证点）");

    if with_selftest {
        selftest(root, &table)?;
        println!("selftest PASS：四种破坏都让门禁变红");
        return Ok(());
    }

    expect_pass(root, &table)?;
    println!("PASS 规格 ↔ 实现逐条一致：{EXPECTED_ROWS} + {EXPECTED_LAG_ROWS} 条结论");
    Ok(())
}

pub fn cli(argv: &[String]) -> u8 {
    let parsed = match crate::parse(argv, &["root"], &["selftest"]) {
        Ok(p) => p,
        Err(err) => {
            eprintln!("{err}\n  assay-gates check-rule-parity [--root <仓库根>] [--selftest]");
            return 2;
        }
    };
    let root = crate::flag_path(&parsed, "root")
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    // 报错文案里带的 root 是对账时用的那个目录；和 auditsrc 一样先 canonicalize，
    // 否则同一台机器上会打出 `./lean` 与 `/repo/lean` 两种形状。
    let root = root.canonicalize().unwrap_or(root);

    match gate(&root, parsed.has("selftest")) {
        Ok(()) => 0,
        Err(f) => {
            eprintln!("FAIL {}", f.msg);
            f.code
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TempDir;

    fn repo_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .expect("gates 应在 crates/ 下")
            .to_path_buf()
    }

    /// 十条规则的稳定标识，与 `Parity.lean` 的 `kindName` 同序。
    const KINDS: [&str; 10] = [
        "schema-count",
        "schema-field-set",
        "schema-naming-only",
        "all-empty-column",
        "empty-rate-high",
        "stopped-update",
        "overdue-claim",
        "desc-too-short",
        "no-preview",
        "preview-header-only",
    ];

    /// 阈值边界段的 18 行真值（6 个阈值 × 3 个见证点，`days > limit`）。
    /// 用真值而不是 `0,7,false` 这种占位，是为了让「段表头不对」那条文案里的
    /// 首行数据（`6,7,false`）与 python 基线逐字相同。
    fn lag_rows() -> Vec<String> {
        let mut v = Vec::new();
        for limit in [7i64, 10, 45, 90, 365, 400] {
            for days in [limit - 1, limit, limit + 1] {
                v.push(format!("{days},{limit},{}", days > limit));
            }
        }
        v
    }

    /// 造一张形状合法的表：`main` 条主表数据行 + `lag` 条阈值边界数据行。
    /// 结论列给真 bool（不是 `i0` 这种占位），`flip_verdict_at` 的 `true`/`else` 两支才都被考到。
    fn table_text(main: usize, lag: usize) -> Vec<String> {
        let mut v = vec![HEADER.to_string()];
        for i in 0..main {
            v.push(format!(
                "consistent,0,false,9,false,0,false,false,{},{}",
                KINDS[i % KINDS.len()],
                if i % 2 == 0 { "false" } else { "true" }
            ));
        }
        v.push(LAG_MARKER.to_string());
        v.push(LAG_HEADER.to_string());
        v.extend(lag_rows().into_iter().take(lag));
        v
    }

    fn msg(rows: &[&str]) -> String {
        match check_shape(rows) {
            Ok(()) => String::new(),
            Err(f) => format!("FAIL {} (code {})", f.msg, f.code),
        }
    }

    /// 五条判据的文案逐字取自 python 侧对账基线（`.workbuddy/rp/py/*.err`，见 D150）。
    /// 真实树零命中不算通过，所以这里每一条都是**坏表**。
    #[test]
    fn each_shape_failure_prints_the_python_sentence() {
        let ok = table_text(EXPECTED_ROWS, EXPECTED_LAG_ROWS);
        let refs: Vec<&str> = ok.iter().map(String::as_str).collect();
        assert!(check_shape(&refs).is_ok(), "正面样本必须过：{}", msg(&refs));

        // ① 缺分隔行 / 整张表空：同一条「缺段」，且 `empty-file` 走的是后者。
        let no_marker: Vec<&str> = refs.iter().copied().filter(|l| *l != LAG_MARKER).collect();
        assert_eq!(
            msg(&no_marker),
            "FAIL 对照表缺 `-- lag --` 段：阈值边界（7/10/45/400/90/365）没有对账 (code 1)"
        );
        assert_eq!(
            msg(&[]),
            "FAIL 对照表缺 `-- lag --` 段：阈值边界（7/10/45/400/90/365）没有对账 (code 1)",
            "空表要先报缺段，不能被「表头不对」抢先"
        );

        // ② 表头不对（首行参与文案）。
        let mut bad_header = refs.clone();
        bad_header[0] = "schema,verdict";
        assert_eq!(
            msg(&bad_header),
            "FAIL 对照表表头不对：schema,verdict (code 1)"
        );

        // ③ 主表少一行 → 「域改了」。
        let short = table_text(EXPECTED_ROWS - 1, EXPECTED_LAG_ROWS);
        let short: Vec<&str> = short.iter().map(String::as_str).collect();
        assert_eq!(
            msg(&short),
            "FAIL 对照表 6399 行，期望 6400——域改了却没同步两边 (code 1)"
        );

        // ④ 阈值段表头不对（分隔行后直接是数据）。
        let mut lag_no_header: Vec<&str> = Vec::new();
        lag_no_header.extend(refs.iter().take(EXPECTED_ROWS + 1).copied());
        lag_no_header.push(LAG_MARKER);
        lag_no_header.extend(refs.iter().skip(EXPECTED_ROWS + 3).copied());
        assert_eq!(
            msg(&lag_no_header),
            "FAIL 阈值边界段表头不对：6,7,false (code 1)"
        );

        // ⑤ 阈值段少一行 → 另一句话（「阈值集合或见证点改了」）。
        let lag_short = table_text(EXPECTED_ROWS, EXPECTED_LAG_ROWS - 1);
        let lag_short: Vec<&str> = lag_short.iter().map(String::as_str).collect();
        assert_eq!(
            msg(&lag_short),
            "FAIL 阈值边界段 17 行，期望 18——阈值集合或见证点改了却没同步两边 (code 1)"
        );

        // 空段走 `<空>` 分支：真实生成器永远不会给空段，只能在自造样本里逼出来。
        assert_eq!(
            msg(&[LAG_MARKER, LAG_HEADER, "6,7,false"]),
            "FAIL 对照表表头不对：<空> (code 1)"
        );
        let mut marker_last: Vec<&str> = refs.clone();
        marker_last.truncate(EXPECTED_ROWS + 1);
        marker_last.push(LAG_MARKER);
        assert_eq!(msg(&marker_last), "FAIL 阈值边界段表头不对：<空> (code 1)");
    }

    /// 分隔行比较用**精确相等**：尾部多一个空格就是另一段表。
    /// 任何「先 strip 再比」的实现会在这里认下分隔行，然后报「阈值边界段 0 行」——
    /// 一个完全不同的理由，对账当场可见。
    #[test]
    fn padded_marker_is_a_missing_marker() {
        let rows = table_text(EXPECTED_ROWS, EXPECTED_LAG_ROWS);
        let padded: Vec<String> = rows
            .iter()
            .map(|l| {
                if l == LAG_MARKER {
                    format!("{l} ")
                } else {
                    l.clone()
                }
            })
            .collect();
        let refs: Vec<&str> = padded.iter().map(String::as_str).collect();
        assert_eq!(
            msg(&refs),
            "FAIL 对照表缺 `-- lag --` 段：阈值边界（7/10/45/400/90/365）没有对账 (code 1)"
        );
    }

    /// `str.splitlines()` 在 `\x1c` 上也断行，而 `str::lines()` 只认 `\n`。
    ///
    /// 这条差异在真实树上不可达（生成器只打 `\n`），但它决定了 `hdr-fs-short` 样本走哪条分支：
    /// python 断行后主表**仍然数成 6400 行**（多出的空行顶掉了被删的那一行），形状校验全过，
    /// 表原样交给 Rust 测试才红。用 `lines()` 的实现会早一步报「对照表表头不对」。
    /// 结论：本门禁的行语义必须是 `py_splitlines` + `py_read_text`，两处都不能省。
    #[test]
    fn x1c_is_a_line_break_so_the_shape_still_passes() {
        let mut rows = table_text(EXPECTED_ROWS - 1, EXPECTED_LAG_ROWS);
        rows[0] = format!("{HEADER}\x1c");
        let text = rows.join("\n") + "\n";
        let split = py_splitlines(&text);
        assert_eq!(split.len(), rows.len() + 1, "\\x1c 必须断出一行");
        assert_eq!(split[0], HEADER);
        assert_eq!(split[1], "");
        assert!(
            check_shape(&split).is_ok(),
            "形状校验要放行它，把判定留给第 3 段：{}",
            msg(&split)
        );
    }

    /// 孤立的 `\r` 也是行边界——但它是 `read_text` 的 universal newlines 管的，
    /// 不是 `splitlines` 单独能补的（`splitlines` 认 `\r`，可读进来的字节里 `\r` 已被换成 `\n`）。
    /// 这条钉的是「落盘的是原始 `\r`，读表时才归一」这个分工。
    #[test]
    fn cr_only_table_validates_after_read_normalizes() {
        let dir = TempDir::new("rp-cr");
        let path = dir.join("table.csv");
        let rows = table_text(EXPECTED_ROWS, EXPECTED_LAG_ROWS);
        std::fs::write(&path, rows.join("\r") + "\r").expect("写样本应成功");
        let text = py_read_text(&path).expect("读样本应成功");
        assert!(!text.contains('\r'), "universal newlines 应当吃掉 \\r");
        let split = py_splitlines(&text);
        assert!(check_shape(&split).is_ok(), "{}", msg(&split));
    }

    /// 尾部多一个空行：整表变成「第一段 + 空行 + 第二段」，阈值段数成 19。
    /// 任何「先去掉尾部空行再数」的实现会给 18，也就是给一次**假绿**。
    #[test]
    fn trailing_blank_line_counts_as_a_lag_row() {
        let text = {
            let mut rows = table_text(EXPECTED_ROWS, EXPECTED_LAG_ROWS);
            rows.push(String::new());
            rows.join("\n") + "\n"
        };
        let split = py_splitlines(&text);
        assert_eq!(
            msg(&split),
            "FAIL 阈值边界段 19 行，期望 18——阈值集合或见证点改了却没同步两边 (code 1)"
        );
    }

    /// 两条分隔行取**首次**（python 的 `rows.index`）：第一条还在 6401，
    /// 于是主表照旧数成 6400，第二条落进阈值段，那一段多一行。
    #[test]
    fn second_marker_falls_into_the_lag_section() {
        let mut rows = table_text(EXPECTED_ROWS, EXPECTED_LAG_ROWS);
        let at = rows
            .iter()
            .position(|r| r == LAG_HEADER)
            .expect("样本有段表头");
        rows.insert(at + 4, LAG_MARKER.to_string());
        let split: Vec<&str> = rows.iter().map(String::as_str).collect();
        assert_eq!(
            msg(&split),
            "FAIL 阈值边界段 19 行，期望 18——阈值集合或见证点改了却没同步两边 (code 1)",
            "首次匹配之后的分隔行只能算一条数据行"
        );
    }

    #[test]
    fn flip_verdict_targets_the_last_field_only() {
        // 尾段带空白时被整段替换（python 的 `parts[1] = ...` 同形）。
        let mut rows = vec!["a,1,true \t".to_string()];
        flip_verdict_at(&mut rows, 0).expect("有逗号就该翻得动");
        assert_eq!(rows[0], "a,1,false");
        // 不是 true 的一律翻成 true（包括脏值），与 python 的 `else` 分支一致。
        let mut rows = vec!["a,1,yes".to_string()];
        flip_verdict_at(&mut rows, 0).expect("有逗号就该翻得动");
        assert_eq!(rows[0], "a,1,true");
        // 越界不动（python 的 `range` 为空，循环一次都不进）。
        let mut rows = vec!["a,1,true".to_string()];
        flip_verdict_at(&mut rows, 7).expect("越界应当是空操作");
        assert_eq!(rows[0], "a,1,true");
    }

    #[test]
    fn flip_without_comma_fails_instead_of_panicking() {
        // python 在这里 IndexError（退 1 + traceback）；这里退 1 且给一句话，见模块头差异 2。
        let mut rows = vec!["nocomma".to_string()];
        let e = flip_verdict_at(&mut rows, 0).expect_err("没有逗号就该失败");
        assert_eq!(e.code, 1);
        assert!(e.msg.starts_with("自测样本造不出来"), "{}", e.msg);
    }

    /// 四种破坏样本的行数与内容：②③⑤ 派生自表，④ 是硬写的三行。
    /// 只验派生形状（哪几行变了、还剩几行），不验「下游会不会红」——那是第 3 段的事。
    #[test]
    fn mutation_samples_have_the_python_row_counts() {
        let dir = TempDir::new("rp-mutate");
        let rows = table_text(EXPECTED_ROWS, EXPECTED_LAG_ROWS);
        let table = dir.join("table.csv");
        std::fs::write(&table, rows.join("\n") + "\n").expect("写表应成功");

        // ② 只改一行，行数不变；翻的是最后一段（rsplit 取最右的逗号）。
        assert_eq!(
            rows[1],
            "consistent,0,false,9,false,0,false,false,schema-count,false"
        );
        let mut flipped = rows.clone();
        flip_verdict_at(&mut flipped, 1).expect("翻第一条数据行");
        assert_eq!(
            flipped[1],
            "consistent,0,false,9,false,0,false,false,schema-count,true"
        );
        assert_eq!(flipped.len(), rows.len());
        assert_eq!(
            flipped
                .iter()
                .zip(rows.iter())
                .filter(|(a, b)| a != b)
                .count(),
            1,
            "只能改一行"
        );

        // ③ 抽掉一条规则：no-preview 的 640 行全没了，表头与分隔行留着。
        let hit = rows.iter().filter(|l| l.contains("no-preview")).count();
        assert_eq!(hit, 640, "样本里就该有一整条规则的行");
        let dropped = drop_no_preview(&rows);
        assert_eq!(dropped.len(), rows.len() - hit);
        assert!(!dropped.iter().any(|l| l.contains("no-preview")));
        assert!(dropped.iter().any(|l| l == HEADER));
        assert!(dropped.iter().any(|l| l == LAG_MARKER));

        // ⑤ 下标是「分隔行 + 2」：跳过分隔行与段表头，正好落在第一个见证点上。
        let lag_at = rows
            .iter()
            .position(|r| r == LAG_MARKER)
            .expect("样本有分隔行");
        let mut lag_flipped = rows.clone();
        flip_verdict_at(&mut lag_flipped, lag_at + 2).expect("翻阈值段第一条");
        assert_eq!(lag_flipped[lag_at], LAG_MARKER);
        assert_eq!(lag_flipped[lag_at + 1], LAG_HEADER);
        assert_eq!(lag_flipped[lag_at + 2], "6,7,true");

        // 落盘形状：join 的那三份与硬写的 ④ 都在同目录，尾部恰一个换行。
        let bad = write_sibling(&table, "table-flipped.csv", &flipped).expect("写样本应成功");
        assert_eq!(bad, dir.join("table-flipped.csv"));
        let body = std::fs::read_to_string(&bad).expect("应当读回");
        assert_eq!(body, flipped.join("\n") + "\n");
        assert!(body.ends_with('\n') && !body.ends_with("\n\n"));
        let empty = format!("{HEADER}\n{LAG_MARKER}\n{LAG_HEADER}\n");
        let bad = write_sibling_raw(&table, "table-empty.csv", &empty).expect("写样本应成功");
        assert_eq!(std::fs::read_to_string(&bad).expect("应当读回"), empty);
        // ④ 那张表交给第 3 段前先确认形状校验会拒它：空集合上的「一致」就是这里拦的。
        let split = py_splitlines(&empty);
        assert_eq!(
            msg(&split),
            "FAIL 对照表 0 行，期望 6400——域改了却没同步两边 (code 1)"
        );
    }

    /// 三处副本是同一把尺子：表头 / 分隔行 / 两段行数同时写在生成器、本门禁、
    /// Rust 测试里。任何一处改了而另两处没改，第 3 段会「读到一张空表」或「段数不对」，
    /// 而那种红很容易被当成环境问题绕过去。这条测试把它变成当场红。
    #[test]
    fn parity_literals_are_one_ruler_across_three_files() {
        let root = repo_root();
        let gen = std::fs::read_to_string(root.join("lean").join("Parity.lean"))
            .expect("生成器源码应当读得到");
        let test = std::fs::read_to_string(
            root.join("crates")
                .join("core")
                .join("tests")
                .join("rule_parity.rs"),
        )
        .expect("对账测试源码应当读得到");

        for needle in [
            format!("IO.println \"{HEADER}\""),
            format!("IO.println \"{LAG_MARKER}\""),
            format!("IO.println \"{LAG_HEADER}\""),
        ] {
            assert!(gen.contains(&needle), "Parity.lean 里找不到 {needle}");
        }
        for (key, want) in [("LAG_MARKER", LAG_MARKER), ("LAG_HEADER", LAG_HEADER)] {
            assert!(
                test.contains(&format!("const {key}: &str = \"{want}\";")),
                "rule_parity.rs 的 {key} 与门禁不再是同一个值"
            );
        }
        assert!(
            test.contains("const EXPECTED_ROWS: usize = 6_400;"),
            "rule_parity.rs 的行数地板与门禁不再是同一个数"
        );
        assert!(
            test.contains(&format!(
                "const EXPECTED_LAG_ROWS: usize = {EXPECTED_LAG_ROWS};"
            )),
            "rule_parity.rs 的阈值段行数与门禁不再是同一个数"
        );
        // 生成器侧的域大小没写常量，是从 lagLimits 与 inputs 推出来的：这里核阈值集合。
        assert!(
            gen.contains("def lagLimits : List Int := [7, 10, 45, 90, 365, 400]"),
            "阈值集合换了要同时改 Parity.lean、生成段与门禁文案里的（7/10/45/400/90/365）"
        );
    }

    #[test]
    fn which_from_follows_path_order_and_requires_a_file() {
        let dir = TempDir::new("rp-which");
        let plain = dir.write("bin1/lake", "#!/bin/sh\nexit 0\n");
        let script = dir.join("bin2");
        std::fs::create_dir_all(&script).expect("建目录应成功");
        let exec = script.join("lake");
        std::fs::write(&exec, "#!/bin/sh\nexit 0\n").expect("写样本应成功");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // 只有 x 位才算命中：没有 x 的 lake 在 python 里也是跳过、继续往后找。
            std::fs::set_permissions(&plain, std::fs::Permissions::from_mode(0o644))
                .expect("改权限应成功");
            std::fs::set_permissions(&exec, std::fs::Permissions::from_mode(0o755))
                .expect("改权限应成功");
        }
        #[cfg(not(unix))]
        let _ = &plain;
        let path = format!("{}:{}", dir.join("bin1").display(), script.display());
        assert_eq!(which_from(&path, "lake").as_deref(), Some(exec.as_path()));

        // 目录本身叫 lake 也不算命中（`os.path.isdir` 那条排除）。
        std::fs::create_dir_all(dir.join("bin3/lake")).expect("建目录应成功");
        let path = format!("{}:{}", dir.join("bin3").display(), script.display());
        assert_eq!(
            which_from(&path, "lake").as_deref(),
            Some(exec.as_path()),
            "目录不算命中，要继续往后找"
        );

        // 重复目录只查一次；找不到给 None 而不是猜一个。
        let dup = format!(
            "{}:{}",
            dir.join("bin3").display(),
            dir.join("bin3").display()
        );
        assert_eq!(which_from(&dup, "lake"), None);
        assert_eq!(which_from("/nonexistent-dir-for-sure", "lake"), None);
    }

    #[test]
    fn cli_rejects_unknown_flag_and_positional() {
        // 三条都在 parse 里就拦住，不会真的去起 lake / cargo。
        assert_eq!(cli(&["--bogus".to_string()]), 2);
        assert_eq!(cli(&["lean".to_string()]), 2);
        assert_eq!(cli(&["--selftest=yes".to_string()]), 2);
    }
}
