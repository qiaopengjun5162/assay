//! 构建期 CSS 拼接：把 `style/` 下的 `@import` 树合成单份 `main.css`。
//!
//! 迁自 `scripts/concat-css.py`（连同 `Trunk.toml` 里那段负责清理子文件的内联
//! python）。行为逐字对齐的依据是实测基线，不是读代码：在合入 `assay-judge` 之后的
//! 基线上，主干（python 钩子）`just web` 产出的 `dist/style/main.css` 为 278,513 字节、
//! sha256 `cc9580227e1b088671205937aea80ef08b3ffcd452ea648083b19d946d9b1851`，日志两行为
//! 「拼接完成：68 个源文件 → main.css（278,513 字节）」与「清理 67 个已拼接的子样式文件」，
//! 本模块重跑必须给出同样三个数（对账做法见 `docs/DECISIONS.md` 的 D129）。
//!
//! 基线随主干漂移：样式树加一个文件，三个数就全变。所以它是一条**可重跑的核对**
//! （把主干的 python 钩子放回 `Trunk.toml` 跑一次 `just web` 留基线，再换回本钩子
//! 跑一次，比 `dist` 的逐文件哈希），不是写死在这儿不许动的常量。
//!
//! 源文件保持拆分（所有权与可读性不变），只有产物被拼接——浏览器加载 `main.css` 后
//! 不必逐条解析 `@import` 再发 67 个请求。为什么这条判据必须按「产物只有一份 CSS」
//! 而不是按体积看，理由记在 `scripts/web-budget.sh` 的 `check_css_count` 上。

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// 拼接入口，也是清理时唯一保留的文件名。
const ENTRY: &str = "main.css";

pub fn cli(argv: &[String]) -> u8 {
    let parsed = match crate::parse(argv, &["stage", "style", "out", "prune"], &[]) {
        Ok(p) => p,
        Err(err) => {
            eprintln!(
                "{err}\n  assay-gates css-concat [--stage <dist 目录>] [--style <样式目录>] [--out <输出文件>] [--prune <清理目录>]"
            );
            return 2;
        }
    };
    let root = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let stage = crate::stage_dir(&parsed, &root);
    // 输出落在暂存目录的 style/ 子树里，与迁移前那段钩子一致（`stage / "style" / "main.css"`）。
    let stage_style = stage.join("style");
    let style = crate::flag_path(&parsed, "style").unwrap_or_else(|| root.join("style"));
    let out_given = crate::flag_path(&parsed, "out");
    let out = out_given.clone().unwrap_or_else(|| stage_style.join(ENTRY));

    if !style.is_dir() {
        eprintln!("目录不存在：{}", style.display());
        return 1;
    }

    // 默认走 trunk 约定：清理的是暂存目录里那一份样式树。一旦显式给了 --out，
    // 清理目录就必须显式给——否则「把输出指到 style/ 里」会变成删自己的源文件。
    let prune = match crate::flag_path(&parsed, "prune") {
        Some(p) => Some(p),
        None if out_given.is_none() => Some(stage_style),
        None => None,
    };
    if let Some(dir) = &prune {
        if contains(&style, dir) {
            eprintln!(
                "拒绝清理 {}：它在样式源目录 {} 里面，删掉等于删源文件",
                dir.display(),
                style.display()
            );
            return 1;
        }
    }

    let result = match resolve_and_concat(&style) {
        Ok(text) => text,
        Err(err) => {
            eprintln!("CSS 拼接失败：{err}");
            return 1;
        }
    };
    if let Some(parent) = out.parent() {
        if let Err(err) = fs::create_dir_all(parent) {
            eprintln!("建目录失败 {}：{err}", parent.display());
            return 1;
        }
    }
    if let Err(err) = fs::write(&out, result.as_bytes()) {
        eprintln!("写 {} 失败：{err}", out.display());
        return 1;
    }

    // 统计口径与迁移前一致：源目录里的 CSS 份数，在写出之后数。
    let n_files = count_css(&style);
    let name = out
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    println!(
        "拼接完成：{n_files} 个源文件 → {name}（{} 字节）",
        thousands(result.len())
    );

    if let Some(dir) = &prune {
        match prune_css(dir) {
            Ok(removed) => println!("清理 {removed} 个已拼接的子样式文件"),
            Err(err) => {
                eprintln!("清理失败：{err}");
                return 1;
            }
        }
    }
    0
}

// `--stage` / `TRUNK_STAGING_DIR` 这条 trunk 约定的解析共用一份，定义在 `main.rs`。

/// 递归解析 `@import` 并拼接为单份 CSS 文本。
///
/// 保留注释（文件头注释是所有权标记），去掉 `@import` 语句本身，每段前加出处注释。
/// 与迁移前一致：入口文件不加出处标记；子文件若含 `@import`，段末补一个空行。
pub fn resolve_and_concat(style_dir: &Path) -> Result<String, String> {
    let dir = resolve_dir(style_dir);
    let base = dir.join(ENTRY);
    if !base.is_file() {
        return Err(format!("找不到入口文件：{}", base.display()));
    }
    let mut seen = BTreeSet::new();
    let mut parts = String::new();
    process(&base, &dir, &mut seen, &mut parts)?;
    Ok(parts)
}

fn process(
    path: &Path,
    dir: &Path,
    seen: &mut BTreeSet<PathBuf>,
    parts: &mut String,
) -> Result<(), String> {
    if !seen.insert(path.to_path_buf()) {
        return Ok(());
    }
    let text = fs::read_to_string(path).map_err(|e| format!("读 {} 失败：{e}", path.display()))?;
    let rel = path.strip_prefix(dir).map_err(|_| {
        format!(
            "{} 不在样式目录 {} 下，`@import` 跑出了目录",
            path.display(),
            dir.display()
        )
    })?;
    let rel = rel.to_string_lossy().replace('\\', "/");
    let is_entry = rel == ENTRY;
    if !is_entry {
        parts.push_str(&format!("/* ── {rel} ── */\n"));
    }
    let mut has_import = false;
    for line in split_lines_keepends(&text) {
        match import_target(line) {
            Some(reference) => {
                has_import = true;
                let parent = path.parent().unwrap_or(dir);
                let target = resolve_file(parent, &reference);
                if !target.is_file() {
                    eprintln!("  ⚠ @import 目标不存在：{}", target.display());
                    continue;
                }
                process(&target, dir, seen, parts)?;
            }
            None => parts.push_str(line),
        }
    }
    if has_import && !is_entry {
        parts.push('\n');
    }
    Ok(())
}

/// 复刻 `concat-css.py` 的 `IMPORT_RE`：
/// `@import\s+(?:url\()?["\']?([^"\')\s;]+)["\']?\s*\)?\s*;`
///
/// 逐位置尝试，取最靠右仍失败、最靠左成功的那个——等价于 `re.search`。
/// 命中时只返回捕获到的引用；迁移前也只认每行第一个 `@import`，其余内容照抄进产物。
pub fn import_target(line: &str) -> Option<String> {
    let bytes = line.as_bytes();
    let mut from = 0usize;
    while let Some(offset) = find(bytes, b"@import", from) {
        if let Some(cap) = match_import(bytes, offset + b"@import".len()) {
            return Some(cap);
        }
        from = offset + 1;
    }
    None
}

fn match_import(bytes: &[u8], mut i: usize) -> Option<String> {
    let ws_start = i;
    while i < bytes.len() && is_ws(bytes[i]) {
        i += 1;
    }
    if i == ws_start {
        return None;
    }
    if bytes[i..].starts_with(b"url(") {
        i += 4;
    }
    if i < bytes.len() && matches!(bytes[i], b'"' | b'\'') {
        i += 1;
    }
    let cap_start = i;
    while i < bytes.len() && !matches!(bytes[i], b'"' | b'\'' | b')' | b';') && !is_ws(bytes[i]) {
        i += 1;
    }
    if i == cap_start {
        return None;
    }
    let cap = String::from_utf8_lossy(&bytes[cap_start..i]).into_owned();
    if i < bytes.len() && matches!(bytes[i], b'"' | b'\'') {
        i += 1;
    }
    while i < bytes.len() && is_ws(bytes[i]) {
        i += 1;
    }
    if i < bytes.len() && bytes[i] == b')' {
        i += 1;
    }
    while i < bytes.len() && is_ws(bytes[i]) {
        i += 1;
    }
    if i < bytes.len() && bytes[i] == b';' {
        Some(cap)
    } else {
        None
    }
}

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if from + needle.len() > hay.len() {
        return None;
    }
    (from..=hay.len() - needle.len()).find(|&i| &hay[i..i + needle.len()] == needle)
}

fn is_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
}

/// 按行切分并保留行尾换行，对齐 python 的 `splitlines(keepends=True)`。
/// 不用 `str::lines()`：它会把 `\r\n` 里的 `\r` 吃掉，末尾空行也会少一段。
fn split_lines_keepends(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0usize;
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'\n' => {
                out.push(&text[start..=i]);
                i += 1;
                start = i;
            }
            b'\r' => {
                let end = if bytes.get(i + 1) == Some(&b'\n') {
                    i + 2
                } else {
                    i + 1
                };
                out.push(&text[start..end]);
                start = end;
                i = end;
            }
            _ => i += 1,
        }
    }
    if start < text.len() {
        out.push(&text[start..]);
    }
    out
}

/// `style_dir` 解析成绝对路径（对齐 python 的 `resolve()`）。目录不存在时退回原路径，
/// 由调用方的存在性检查给出那句「目录不存在」。
fn resolve_dir(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| normalize(path))
}

fn resolve_file(base: &Path, reference: &str) -> PathBuf {
    let joined = base.join(reference);
    joined.canonicalize().unwrap_or_else(|_| normalize(&joined))
}

/// 不触盘的 `..` / `.` 归一，用在校验「目标不存在」那条路径上。
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn contains(ancestor: &Path, other: &Path) -> bool {
    let a = resolve_dir(ancestor);
    let b = resolve_dir(other);
    b.starts_with(&a)
}

fn count_css(dir: &Path) -> usize {
    let mut files = Vec::new();
    collect(dir, &mut files);
    files.iter().filter(|p| ends_with_css(p)).count()
}

fn ends_with_css(path: &Path) -> bool {
    path.file_name()
        .map(|n| n.to_string_lossy().ends_with(".css"))
        .unwrap_or(false)
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, out);
        } else {
            out.push(path);
        }
    }
}

/// 删除产物目录里已被拼进 `main.css` 的子样式，返回删掉的份数。
fn prune_css(dir: &Path) -> Result<usize, String> {
    let mut files = Vec::new();
    collect(dir, &mut files);
    let mut removed = 0usize;
    for path in files {
        if !ends_with_css(&path) {
            continue;
        }
        if path.file_name().map(|n| n == ENTRY).unwrap_or(false) {
            continue;
        }
        fs::remove_file(&path).map_err(|e| format!("删 {} 失败：{e}", path.display()))?;
        removed += 1;
    }
    Ok(removed)
}

/// python 的 `f"{n:,}"`：从右往左三位一撇。体积数字要和人读的那份一致。
fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let len = digits.len();
    let mut out = String::with_capacity(len + len / 3);
    for (idx, ch) in digits.char_indices() {
        if idx != 0 && (len - idx).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TempDir;

    #[test]
    fn inlines_imports_in_order_with_provenance_markers() {
        let s = TempDir::new("css-order");
        s.write(
            "main.css",
            "/* 入口 */\n@import \"base/reset.css\";\n@import tokens/color.css;\n",
        );
        s.write("base/reset.css", "html{margin:0}\n");
        s.write("tokens/color.css", ":root{--bg:#fff}\n");

        let out = resolve_and_concat(&s.path).expect("拼接应成功");
        // 段末的空行只在「这个子文件自己还含 @import」时补：两个叶子文件都不该有空行。
        assert_eq!(
            out,
            "/* 入口 */\n/* ── base/reset.css ── */\nhtml{margin:0}\n/* ── tokens/color.css ── */\n:root{--bg:#fff}\n"
        );
    }

    #[test]
    fn adds_a_blank_line_only_after_a_nested_import_file() {
        let s = TempDir::new("css-blank");
        s.write("main.css", "@import mid.css;\n");
        s.write("mid.css", "@import leaf.css;\n.mid{}\n");
        s.write("leaf.css", ".leaf{}\n");

        let out = resolve_and_concat(&s.path).expect("拼接应成功");
        // 空行只出现在「自己含 @import」的那一层末尾：leaf 是叶子，它后面不补空行。
        assert_eq!(
            out,
            "/* ── mid.css ── */\n/* ── leaf.css ── */\n.leaf{}\n.mid{}\n\n"
        );
    }

    #[test]
    fn repeated_import_is_included_once() {
        let s = TempDir::new("css-dup");
        s.write("main.css", "@import a.css;\n@import b.css;\n");
        s.write("a.css", "@import shared.css;\n.a{}\n");
        s.write("b.css", "@import shared.css;\n.b{}\n");
        s.write("shared.css", ".x{}\n");

        let out = resolve_and_concat(&s.path).expect("拼接应成功");
        assert_eq!(out.matches("/* ── shared.css ── */").count(), 1);
        assert!(out.contains(".a{}"));
        assert!(out.contains(".b{}"));
    }

    #[test]
    fn import_is_dropped_and_missing_target_only_warns() {
        let s = TempDir::new("css-missing");
        s.write(
            "main.css",
            "@import gone.css;\n@import here.css;\n.tail{}\n",
        );
        s.write("here.css", ".here{}\n");

        let out = resolve_and_concat(&s.path).expect("缺目标不应失败");
        assert!(
            !out.contains("gone"),
            "缺失的 @import 不应留在产物里: {out}"
        );
        assert!(out.contains(".here{}"));
        assert!(out.ends_with(".tail{}\n"));
    }

    #[test]
    fn matches_the_four_import_spellings() {
        assert_eq!(
            import_target("@import \"a.css\";").as_deref(),
            Some("a.css")
        );
        assert_eq!(import_target("@import 'a.css';").as_deref(), Some("a.css"));
        assert_eq!(import_target("@import a.css;").as_deref(), Some("a.css"));
        assert_eq!(
            import_target("@import url(a.css);").as_deref(),
            Some("a.css")
        );
        assert_eq!(
            import_target("@import url(\"a.css\") ;").as_deref(),
            Some("a.css")
        );
        assert_eq!(
            import_target("@import  url('a.css')  ;").as_deref(),
            Some("a.css")
        );
    }

    #[test]
    fn rejects_lines_that_are_not_imports() {
        assert_eq!(import_target(".foo { margin: 0; }"), None);
        assert_eq!(
            import_target("/* @import 写在注释里也没有分号收尾 */"),
            None
        );
        // 目标里带空格：捕获在此停下，后面又不是分号，整条不认（与 python 一致）。
        assert_eq!(import_target("@import \"a b.css\";"), None);
        assert_eq!(import_target("@import a.css"), None);
        assert_eq!(import_target("@import;"), None);
    }

    #[test]
    fn keeps_crlf_and_final_newline_fidelity() {
        assert_eq!(split_lines_keepends("a\nb\r\nc"), vec!["a\n", "b\r\n", "c"]);
        assert_eq!(split_lines_keepends("a\n"), vec!["a\n"]);
        assert_eq!(split_lines_keepends(""), Vec::<&str>::new());
    }

    #[test]
    fn prune_removes_children_but_keeps_the_entry_and_refuses_source_tree() {
        let s = TempDir::new("css-prune");
        s.write("style/main.css", "@import a.css;\n");
        s.write("style/a.css", ".a{}\n");
        s.write("style/deep/b.css", ".b{}\n");
        s.write("dist/style/main.css", "merged\n");
        s.write("dist/style/a.css", ".a{}\n");
        s.write("dist/style/deep/b.css", ".b{}\n");
        s.write("dist/keep.css", "not under the style tree\n");

        assert_eq!(prune_css(&s.join("dist/style")).expect("清理应成功"), 2);
        assert!(s.join("dist/style/main.css").is_file());
        assert!(!s.join("dist/style/a.css").exists());
        assert!(!s.join("dist/style/deep/b.css").exists());
        assert!(s.join("dist/keep.css").is_file());

        // 清理目录落在样式源里面时必须拒绝，否则一次误传参数就毁掉可编辑的源文件。
        assert!(contains(&s.join("style"), &s.join("style/deep")));
    }

    #[test]
    fn groups_digits_like_the_python_format() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1000), "1,000");
        assert_eq!(thousands(278513), "278,513");
        assert_eq!(thousands(1234567), "1,234,567");
        assert_eq!(thousands(461822), "461,822");
    }

    #[test]
    fn missing_entry_fails_with_the_ported_message() {
        let s = TempDir::new("css-noentry");
        s.write("other.css", ".a{}\n");
        let err = resolve_and_concat(&s.path).expect_err("缺入口应失败");
        assert!(err.starts_with("找不到入口文件："), "消息变了: {err}");
    }
}
