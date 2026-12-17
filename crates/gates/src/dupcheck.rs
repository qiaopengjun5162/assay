//! `dup-check` —— 提交前判重：工作区里这些改动，主干是不是已经有了。
//!
//! 迁自 `scripts/dup-check.py`（274 行）。为什么需要它这件事，原脚本的 docstring
//! 写得比任何转述都准：多个窗口并行开工时，另一个窗口可能已经做完并推送，此时提交
//! 只会制造一份逐字节相同的补丁——实际发生过一次，169 个文件当自己的活提交，结果与
//! 主干逐字节相同，两笔提交全部作废。
//!
//! 判据是 **blob SHA**，不是行数：行数会把「本地版本比主干旧」误判成「有独有内容」。
//!
//! 退出码：0 有本地独有内容（可以提交）／1 全部主干已有或本地落后（停手）／2 用法或环境错误。
//!
//! 四处刻意不同、两处照搬不修，全记在 `docs/DECISIONS.md` 的 D151。不同之处是
//! usage 首行的程序名、自测起的是 `current_exe()` 而不是「解释器 + 脚本」、起不来
//! git 时退 2 而非抛 traceback、自测建库失败时逐例记 FAIL 跑完而不中断整场。
//! 照搬不修的两处是 `wt == tr` 让「两边都没有」算成主干已有（新建的未跟踪目录正好
//! 落在这里），以及 `git diff --name-only` 的八进制转义路径永远配不上 porcelain 的
//! 真名。两条都在临时仓库里实测复现过，是判据本身的洞而不是移植引入的误差——
//! 修它们会同时改掉结论，所以先钉在测试里留痕。

use crate::pyscan::{py_splitlines, py_strip};
use std::path::{Path, PathBuf};
use std::process::Command;

const DEFAULT_TRUNK: &str = "refactor/raw-table";

/// 跑一条 git，返回 `(成功?, stdout, stderr)`。
///
/// python 侧的 `git()` 用 `capture_output=True` + text 模式；这里统一按字节取，
/// 要文本时再 lossy 转换。git 不存在时 python 抛 `FileNotFoundError`（退 1 带栈），
/// 这里返回失败元组，让调用方走「找不到 origin/\<name\>」那条路退 2。
fn git(cwd: &Path, args: &[&str]) -> (bool, Vec<u8>, Vec<u8>) {
    match Command::new("git").current_dir(cwd).args(args).output() {
        Ok(out) => (out.status.success(), out.stdout, out.stderr),
        Err(_) => (false, Vec::new(), Vec::new()),
    }
}

/// `stdout.strip()`，失败时 `None`（python 侧是「返回码非 0 就当没有」）。
fn git_out(cwd: &Path, args: &[&str]) -> Option<String> {
    let (ok, stdout, _) = git(cwd, args);
    if ok {
        Some(py_strip(&String::from_utf8_lossy(&stdout)).to_string())
    } else {
        None
    }
}

/// stdout 的文本，失败时给空串——python 里 `p.stdout` 在失败时仍是 `''`，
/// 后面 `.strip()` / `.splitlines()` 都作用在它上面，不区分成败。
fn git_text(cwd: &Path, args: &[&str]) -> String {
    let (_, stdout, _) = git(cwd, args);
    String::from_utf8_lossy(&stdout).to_string()
}

/// 当前目录所在仓库的根。status 输出的路径总相对仓库根，比对也必须以它为准。
fn repo_root() -> PathBuf {
    match git_out(Path::new("."), &["rev-parse", "--show-toplevel"]) {
        Some(s) if !s.is_empty() => PathBuf::from(s),
        _ => std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
    }
}

/// 工作区相对 HEAD 的改动（含未跟踪）。rename 只取新路径。
///
/// `-z` 的条目是 `XY path\0`，改名再多一条 `orig\0`；python 按下标跳 2 或 1，
/// 这里逐字照做。切片按**字节**取（python 的 `entry[:2]` 是 bytes 切片），
/// 不然多字节路径的第 3 个字符起就错位了。
fn changes(root: &Path, pathspecs: &[String]) -> Vec<String> {
    let mut args: Vec<&str> = vec!["status", "--porcelain=v1", "-z", "--"];
    for p in pathspecs {
        args.push(p.as_str());
    }
    let (_, stdout, _) = git(root, &args);
    let parts: Vec<&[u8]> = stdout.split(|b| *b == 0).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < parts.len() {
        let entry = parts[i];
        if entry.is_empty() {
            i += 1;
            continue;
        }
        let xy = &entry[..entry.len().min(2)];
        let path = if entry.len() > 3 { &entry[3..] } else { &[] };
        let is_rc = matches!(xy.first(), Some(b'R') | Some(b'C'))
            || matches!(xy.get(1), Some(b'R') | Some(b'C'));
        out.push(String::from_utf8_lossy(path).to_string());
        i += if is_rc { 2 } else { 1 };
    }
    out
}

fn worktree_blob(root: &Path, path: &str) -> Option<String> {
    git_out(root, &["hash-object", "--", path])
}

fn trunk_blob(root: &Path, name: &str, path: &str) -> Option<String> {
    git_out(root, &["rev-parse", &format!("origin/{name}:{path}")])
}

fn head_blob(root: &Path, path: &str) -> Option<String> {
    git_out(root, &["rev-parse", &format!("HEAD:{path}")])
}

/// 一个文件算「主干已有 / 本地落后 / 本地独有」，只看这几个观测值。
///
/// 抽出来是为了把两条**照搬不修**钉在测试里，而不是只在注释里声明：
/// ① `wt == tr` 排在删除判断之后，所以「两边都没有」会落进 `Same`；
/// ② `Stale` 要同时满足「主干后来改过」与「本地 HEAD 里有这个文件」，
///    后者挡的是「本地新建一个主干也有同名文件的新版本」——那是自己的内容。
#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    Same,
    Stale,
    Owns(&'static str),
}

#[expect(
    clippy::fn_params_excessive_bools,
    reason = "两个 bool 是调用方已经算好的事实：head_has = worktree 里有没有这个路径，trunk_moved = 主干上这个路径的 sha 变了没；与 wt / tr 一同参与匹配，不存在「开关控制实现分叉」的模式语义。"
)]
fn verdict(wt: Option<&str>, tr: Option<&str>, head_has: bool, trunk_moved: bool) -> Verdict {
    match (wt, tr) {
        (None, Some(_)) => Verdict::Owns("本地删除，主干还有"),
        (Some(_), None) => Verdict::Owns("主干没有"),
        (a, b) if a == b => Verdict::Same,
        _ if trunk_moved && head_has => Verdict::Stale,
        _ => Verdict::Owns("与主干不同"),
    }
}

fn usage() {
    println!("用法：assay-gates dup-check [选项] [路径...]");
    println!();
    println!("  --trunk=<name>  与哪个远端分支比对（默认 {DEFAULT_TRUNK}）");
    println!("  --offline       不 fetch，直接用本地 origin/<name>");
    println!("  --selftest      用临时仓库验证判据本身");
    println!();
    println!("不给路径时检查整个工作区；全部主干已有则退出 1。");
}

/// 比对前要不要先 fetch 远端。
///
/// 之前 `check(..., offline: bool)`（Clean Code Ch.3.7 禁项）：
/// `if !offline { fetch }` 的否定式判断本身在提醒“名字反了”，
/// 换 enum 后两条路径直接写名字，少一层否定。
#[derive(Clone, Copy, PartialEq, Eq)]
enum FetchMode {
    /// 先 `git fetch origin <name>`，失败退化成读本地 ref（与旧行为一致）。
    Fetch,
    /// 不联网，直接用本地 `origin/<name>`（`--offline`）。
    Offline,
}

fn check(root: &Path, pathspecs: &[String], name: &str, fetch: FetchMode) -> u8 {
    let refspec = format!("origin/{name}");
    if fetch == FetchMode::Fetch {
        let (ok, _, stderr) = git(root, &["fetch", "-q", "origin", name]);
        if !ok {
            // python: (p.stderr or "").strip().splitlines() 取最后一行
            let text = String::from_utf8_lossy(&stderr).to_string();
            let lines = py_splitlines(py_strip(&text));
            let last = lines.last().copied().unwrap_or("");
            eprintln!("  ⚠ fetch 失败，改用本地 {refspec}：{last}");
        }
    }
    let Some(head_full) = git_out(root, &["rev-parse", "--verify", "-q", &refspec]) else {
        eprintln!("找不到 {refspec}。先 git fetch，或用 --trunk=<name>。");
        return 2;
    };
    let head: String = head_full.chars().take(7).collect();

    let entries = changes(root, pathspecs);
    if entries.is_empty() {
        println!("主干 {refspec} @ {head}");
        println!("工作区没有改动。");
        let ahead = git_text(root, &["rev-list", "--count", &format!("{refspec}..HEAD")]);
        let ahead = py_strip(&ahead).to_string();
        if !ahead.is_empty() && ahead != "0" {
            println!("  但 HEAD 领先主干 {ahead} 个提交，查是否已有同样补丁：");
            println!("    git cherry -v {refspec} HEAD    # 前缀 - 表示主干已有");
        }
        return 0;
    }

    let mut same: Vec<String> = Vec::new();
    let mut stale: Vec<String> = Vec::new();
    let mut own: Vec<(String, &'static str)> = Vec::new();

    // 主干在本地 HEAD 之后改过哪些文件：这些文件本地再改，多半只是没同步。
    // 没有这条会误把「本地旧文案」当成「本地新工作」——实测 3 个过时文档
    // （同一个 key 的两种拼写）就这样被判成独有内容，提交上去等于回退修正。
    let behind_raw = git_text(root, &["rev-list", "--count", &format!("HEAD..{refspec}")]);
    let behind = py_strip(&behind_raw).to_string();
    let mut trunk_moved: Vec<String> = Vec::new();
    if behind != "0" {
        let moved = git_text(root, &["diff", "--name-only", "HEAD", &refspec]);
        trunk_moved = py_splitlines(&moved)
            .iter()
            .map(|s| (*s).to_string())
            .collect();
    }

    for path in &entries {
        let wt = worktree_blob(root, path);
        let tr = trunk_blob(root, name, path);
        // 只有「本地 HEAD 里已经有这个文件」才可能是落后：本地在新建一个主干
        // 也有同名文件的新版本，那是自己的内容，不该被当成没同步。
        match verdict(
            wt.as_deref(),
            tr.as_deref(),
            head_blob(root, path).is_some(),
            trunk_moved.iter().any(|m| m == path),
        ) {
            Verdict::Same => same.push(path.clone()),
            Verdict::Stale => stale.push(path.clone()),
            Verdict::Owns(why) => own.push((path.clone(), why)),
        }
    }

    println!("主干 {refspec} @ {head}（本地落后 {behind} 个提交）");
    println!(
        "  改动 {} 个文件：主干已有 {}，本地落后 {}，本地独有 {}",
        entries.len(),
        same.len(),
        stale.len(),
        own.len()
    );
    if !own.is_empty() {
        for (path, why) in own.iter().take(10) {
            println!("    + {path}  （{why}）");
        }
        if own.len() > 10 {
            println!("    … 另有 {} 个", own.len() - 10);
        }
        println!("结论：有本地独有内容，可以提交。");
        return 0;
    }
    if !stale.is_empty() {
        for path in stale.iter().take(10) {
            println!("    ! {path}  （主干后来改过它）");
        }
        if stale.len() > 10 {
            println!("    … 另有 {} 个", stale.len() - 10);
        }
        println!("结论：本地内容落后于主干，提交会把这些文件改回旧版。先同步再动手。");
        return 1;
    }
    for path in same.iter().take(5) {
        println!("    = {path}");
    }
    if same.len() > 5 {
        println!("    … 另有 {} 个", same.len() - 5);
    }
    println!(
        "结论：这 {} 个文件主干上都有同样内容，提交只会重复。停手。",
        same.len()
    );
    1
}

// ---------------------------------------------------------------------------
// 自测：造六个临时仓库，判据本身要能被这些场景证伪
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Case {
    Same,
    Diff,
    New,
    Delete,
    Clean,
    Stale,
}

impl Case {
    fn all() -> Vec<(&'static str, u8, Case)> {
        vec![
            ("未跟踪文件与主干逐字相同 → 停手", 1, Case::Same),
            ("同路径内容不同 → 可提交", 0, Case::Diff),
            ("主干没有的新文件 → 可提交", 0, Case::New),
            ("本地删除主干有的文件 → 可提交", 0, Case::Delete),
            ("工作区干净 → 0 并提示 cherry", 0, Case::Clean),
            ("本地内容落后主干 → 停手", 1, Case::Stale),
        ]
    }
}

fn write_file(dir: &Path, name: &str, body: &str) -> std::io::Result<()> {
    use std::io::Write;
    let mut f = std::fs::File::create(dir.join(name))?;
    f.write_all(body.as_bytes())?;
    f.flush()
}

/// 主干多一个 a.txt，本地回到没有它的那一版。
fn trunk_has_a(dir: &Path) -> std::io::Result<()> {
    write_file(dir, "a.txt", "A\n")?;
    must_git(dir, &["add", "."])?;
    must_git(dir, &["commit", "-qm", "trunk adds a.txt"])?;
    must_git(dir, &["update-ref", "refs/remotes/origin/trunk", "HEAD"])?;
    must_git(dir, &["reset", "--hard", "HEAD~1"])
}

fn must_git(dir: &Path, args: &[&str]) -> std::io::Result<()> {
    let (ok, stdout, stderr) = git(dir, args);
    if ok {
        Ok(())
    } else {
        Err(std::io::Error::other(format!(
            "git {} 失败：{}{}",
            args.join(" "),
            String::from_utf8_lossy(&stdout),
            String::from_utf8_lossy(&stderr)
        )))
    }
}

fn setup(dir: &Path, case: Case) -> std::io::Result<()> {
    match case {
        Case::Same => {
            trunk_has_a(dir)?;
            write_file(dir, "a.txt", "A\n") // 未跟踪，但主干有逐字相同的一份
        }
        Case::Diff => {
            trunk_has_a(dir)?;
            write_file(dir, "a.txt", "A2\n")
        }
        Case::New => {
            trunk_has_a(dir)?;
            write_file(dir, "b.txt", "B\n")
        }
        Case::Delete => {
            write_file(dir, "a.txt", "A\n")?;
            must_git(dir, &["add", "."])?;
            must_git(dir, &["commit", "-qm", "local has a"])?;
            must_git(dir, &["update-ref", "refs/remotes/origin/trunk", "HEAD"])?;
            std::fs::remove_file(dir.join("a.txt"))
        }
        Case::Clean => trunk_has_a(dir),
        Case::Stale => {
            // 本地改过，但主干也改过同一文件——本地那份是旧的。
            write_file(dir, "a.txt", "A\n")?;
            must_git(dir, &["add", "."])?;
            must_git(dir, &["commit", "-qm", "local adds a"])?;
            write_file(dir, "a.txt", "A2\n")?;
            must_git(dir, &["add", "."])?;
            must_git(dir, &["commit", "-qm", "trunk edits a"])?;
            must_git(dir, &["update-ref", "refs/remotes/origin/trunk", "HEAD"])?;
            must_git(dir, &["reset", "--hard", "HEAD~1"])?;
            write_file(dir, "a.txt", "A3\n")
        }
    }
}

/// `textwrap.indent(s, "      ")` 的形状：按 `\n` 切，纯空白的行不加前缀。
fn indent6(s: &str) -> String {
    s.split('\n')
        .map(|line| {
            if line.trim().is_empty() {
                line.to_string()
            } else {
                format!("      {line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn run_case(dir: &Path, case: Case) -> std::io::Result<(u8, String, String)> {
    // 建库
    git(dir, &["init", "-q", "-b", "main"]);
    must_git(dir, &["config", "user.email", "t@example.invalid"])?;
    must_git(dir, &["config", "user.name", "t"])?;
    write_file(dir, "base.txt", "base\n")?;
    must_git(dir, &["add", "."])?;
    must_git(dir, &["commit", "-qm", "base"])?;
    setup(dir, case)?;
    let exe = std::env::current_exe()?;
    let out = Command::new(exe)
        .args(["dup-check", "--offline", "--trunk=trunk"])
        .current_dir(dir)
        .output()?;
    Ok((
        out.status.code().unwrap_or(2) as u8,
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
    ))
}

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let p = std::env::temp_dir().join(format!(
        "assay-dupcheck-{tag}-{}-{nanos}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&p);
    let _ = std::fs::create_dir_all(&p);
    p
}

fn selftest() -> u8 {
    let mut failures = 0usize;
    for (name, expect, case) in Case::all() {
        let dir = temp_dir("case");
        let got = run_case(&dir, case);
        let _ = std::fs::remove_dir_all(&dir);
        let (rc, stdout, stderr) = match got {
            Ok(v) => v,
            Err(err) => {
                failures += 1;
                println!("  FAIL {name}（建临时仓库失败）");
                println!("{}", indent6(&err.to_string()));
                continue;
            }
        };
        let ok = rc == expect;
        if !ok {
            failures += 1;
        }
        let mark = if ok { "ok  " } else { "FAIL" };
        println!("  {mark} {name}（期望退出 {expect}，实得 {rc}）");
        if !ok {
            println!("{}", indent6(&(stdout + &stderr)));
        }
    }
    println!();
    if failures == 0 {
        println!("自测：全绿");
        0
    } else {
        println!("自测：{failures} 项失败");
        1
    }
}

pub fn cli(args: &[String]) -> u8 {
    let mut paths: Vec<String> = Vec::new();
    let mut name = DEFAULT_TRUNK.to_string();
    let mut fetch = FetchMode::Fetch;
    for arg in args {
        if arg == "--offline" {
            fetch = FetchMode::Offline;
        } else if let Some(v) = arg.strip_prefix("--trunk=") {
            name = v.to_string();
        } else if arg == "--selftest" {
            return selftest();
        } else if arg == "-h" || arg == "--help" {
            usage();
            return 0;
        } else if arg.starts_with('-') {
            eprintln!("未知选项：{arg}");
            usage();
            return 2;
        } else {
            paths.push(arg.clone());
        }
    }
    if paths.is_empty() {
        paths.push(".".to_string());
    }
    let root = repo_root();
    check(&root, &paths, &name, fetch)
}

#[cfg(test)]
mod tests {
    use super::{indent6, verdict, Verdict};

    #[test]
    fn verdict_covers_five_branches() {
        assert_eq!(
            verdict(None, Some("b"), false, false),
            Verdict::Owns("本地删除，主干还有")
        );
        assert_eq!(
            verdict(Some("a"), None, false, true),
            Verdict::Owns("主干没有")
        );
        assert_eq!(verdict(Some("a"), Some("a"), true, true), Verdict::Same);
        assert_eq!(verdict(Some("a"), Some("b"), true, true), Verdict::Stale);
        assert_eq!(
            verdict(Some("a"), Some("b"), true, false),
            Verdict::Owns("与主干不同")
        );
    }

    #[test]
    fn stale_needs_both_signals() {
        // 主干没改过它，或本地 HEAD 里没有它，都不能算「落后」。
        assert_eq!(
            verdict(Some("a"), Some("b"), false, true),
            Verdict::Owns("与主干不同")
        );
        assert_eq!(
            verdict(Some("a"), Some("b"), true, false),
            Verdict::Owns("与主干不同")
        );
    }

    #[test]
    fn both_missing_counts_as_same_not_own() {
        // 照搬不修：python 侧 `wt == tr` 让「两边都没有」落进 same，
        // 典型场景是未跟踪目录（`?? dir/`）与主干也没有该目录。修它会同时改掉判据，
        // 所以这条测试钉的是「现在的行为就是这样」，不是「这样最优」。
        assert_eq!(verdict(None, None, false, true), Verdict::Same);
        assert_eq!(verdict(None, None, true, true), Verdict::Same);
    }

    #[test]
    fn indent6_leaves_blank_lines_alone() {
        // textwrap.indent 的语义：纯空白行不加前缀。
        assert_eq!(indent6("a\n\n  \nb"), "      a\n\n  \n      b");
        assert_eq!(indent6(""), "");
    }
}
