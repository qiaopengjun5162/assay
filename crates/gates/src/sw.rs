//! service worker 的构建指纹注入。
//!
//! 迁自 `crates/web/Trunk.toml` 里第一段 `post_build` 钩子（内联 python）。
//! 两条事实决定了它为什么不能省：
//!
//! 1. `sw.js` 必须在 **dist 根目录**（作用域是 `/`），且缓存名里的构建号只有构建完才知道，
//!    所以动作只能落在 post_build，且必须写进 **暂存目录**——写 `dist` 会被 trunk 下一次
//!    「applying new distribution」原样盖掉（这个坑记在 Trunk.toml 的注释里）。
//! 2. 占位符没被替换掉时必须让构建失败：否则缓存名原地不动，旧缓存被无限期钉住，
//!    修好磁盘文件后硬刷新也清不掉，而所有产物门禁看起来全绿。
//!
//! 基线（合入 `assay-judge` 后的主干 `just web` 实测）：缓存版本 `d4a1fa90d9a2`，
//! 与 python 钩子逐字节相同（整棵 dist 1,513 个文件的 sha256 清单都对得上，见 D129）。
//! 钩子顺序也照搬——指纹先算、
//! CSS 后拼，所以参与哈希的是拼接前的样式树；换顺序会得到另一个号，那是一次刻意的
//! 缓存失效，不属于「换语言」这一步。

use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

const PLACEHOLDER: &str = "__ASSAY_BUILD__";

pub fn cli(argv: &[String]) -> u8 {
    let parsed = match crate::parse(argv, &["stage", "src"]) {
        Ok(p) => p,
        Err(err) => {
            eprintln!("{err}\n  assay-gates sw-fingerprint [--stage <dist 目录>] [--src <sw.js>]");
            return 2;
        }
    };
    let root = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let stage = crate::stage_dir(&parsed, &root);
    let src = crate::flag_path(&parsed, "src").unwrap_or_else(|| root.join("sw.js"));
    match stamp(&stage, &src) {
        // 这行文案逐字搬过来：日志里 grep 它的人比写它的人多。
        Ok(build) => {
            println!("sw.js -> dist/sw.js（缓存版本 {build}）");
            0
        }
        Err(err) => {
            eprintln!("{err}");
            1
        }
    }
}

/// 算出构建号，并把替换后的 `sw.js` 写进暂存目录。
///
/// 源文件与产物分开（`src` 是 `crates/web/sw.js`，`stage` 是暂存的 dist）：
/// 若两者同目录，写回的 `sw.js` 会进下一轮的哈希——所以遍历里按文件名跳过它。
pub fn stamp(stage: &Path, src: &Path) -> Result<String, String> {
    if !stage.is_dir() {
        return Err("找不到暂存目录（TRUNK_STAGING_DIR）：检查 trunk 版本".to_string());
    }
    let bytes = fs::read(src).map_err(|e| format!("读 {} 失败：{e}", src.display()))?;
    let text = std::str::from_utf8(&bytes)
        .map_err(|e| format!("{} 不是 UTF-8：{e}", src.display()))?
        .to_string();
    if !text.contains(PLACEHOLDER) {
        return Err("sw.js 里没有 __ASSAY_BUILD__：缓存名不会随构建变化".to_string());
    }
    let build = build_id(stage, &bytes)?;
    let out = stage.join("sw.js");
    fs::write(&out, text.replace(PLACEHOLDER, &build))
        .map_err(|e| format!("写 {} 失败：{e}", out.display()))?;
    Ok(build)
}

/// 指纹 = sha256(按序 (相对路径 ‖ 内容) 遍历产物树，再掺入源 `sw.js` 的字节) 的前 12 位。
///
/// 两处细节各有理由：跳过任何叫 `sw.js` 的文件（否则刚写进去的构建号会被自己哈希到，
/// 第二轮就变了），以及掺入源 `sw.js` 的字节（只改 worker 逻辑时产物树哈希不动，
/// 不掺进来缓存名原地不动，旧缓存永远留着）。
/// 12 位十六进制只求「读得出变没变」，不是安全边界。
pub fn build_id(stage: &Path, src_bytes: &[u8]) -> Result<String, String> {
    let mut hasher = Sha256::new();
    for path in walk_sorted(stage) {
        if !path.is_file() {
            continue;
        }
        if path.file_name().map(|n| n == "sw.js").unwrap_or(false) {
            continue;
        }
        let rel = path
            .strip_prefix(stage)
            .map_err(|_| format!("{} 不在 {} 下", path.display(), stage.display()))?
            .to_string_lossy()
            .replace('\\', "/");
        hasher.update(rel.as_bytes());
        hasher.update(fs::read(&path).map_err(|e| format!("读 {} 失败：{e}", path.display()))?);
    }
    hasher.update(src_bytes);
    Ok(hex(&hasher.finalize())[..12].to_string())
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// 递归列出条目并按路径组件排序，对齐 python 的 `sorted(stage.rglob("*"))`。
///
/// 排序必须显式按组件比：哈希吃了遍历顺序，顺序一变构建号就变，
/// 而「缓存名换了一版」在本地看不出任何差别——只有线上读者拿得到新旧两份缓存。
fn walk_sorted(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    collect(root, &mut out);
    out.sort_by(|a, b| a.components().cmp(b.components()));
    out
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        out.push(path.clone());
        if path.is_dir() {
            collect(&path, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Scratch;

    #[test]
    fn same_tree_gives_the_same_id_and_any_byte_changes_it() {
        let s = Scratch::new("sw-stable");
        let src = s.write("sw.js", "const BUILD = '__ASSAY_BUILD__';\n");
        s.write("stage/index.html", "<html>1</html>\n");
        s.write("stage/style/main.css", ".a{}\n");
        let stage = s.join("stage");
        let bytes = fs::read(&src).expect("源应可读");

        let first = build_id(&stage, &bytes).expect("指纹应算得出");
        let second = build_id(&stage, &bytes).expect("指纹应算得出");
        assert_eq!(first, second, "同一份产物必须给同一个号");
        assert_eq!(first.len(), 12);

        s.write("stage/style/main.css", ".a{}.changed\n");
        let third = build_id(&stage, &bytes).expect("指纹应算得出");
        assert_ne!(first, third, "产物变一个字节就得换号");
    }

    #[test]
    fn path_is_part_of_the_hash_not_only_content() {
        // 两份树内容相同、文件名不同：号必须不同，否则「换个文件名发布」会被旧缓存钉住。
        let a = Scratch::new("sw-name-a");
        let b = Scratch::new("sw-name-b");
        a.write("stage/x/y.css", ".same{}\n");
        b.write("stage/x/z.css", ".same{}\n");

        let first = build_id(&a.join("stage"), b"src").expect("a 应算得出");
        let second = build_id(&b.join("stage"), b"src").expect("b 应算得出");
        assert_ne!(first, second);
    }

    #[test]
    fn sw_js_anywhere_in_the_tree_is_skipped_but_the_source_is_hashed() {
        let s = Scratch::new("sw-exclude");
        s.write("stage/index.html", "<html></html>\n");
        let stage = s.join("stage");
        let before = build_id(&stage, b"src").expect("指纹应算得出");

        fs::write(stage.join("sw.js"), b"const BUILD = 'ffffffffffff';\n").expect("写应成功");
        // 子目录里叫 sw.js 的文件同样跳过——判据是文件名，不是位置。
        s.write("stage/deep/sw.js", "x\n");
        assert_eq!(
            before,
            build_id(&stage, b"src").expect("指纹应算得出"),
            "叫 sw.js 的文件必须整棵跳过，判据是文件名不是位置"
        );

        // 源字节变了也要换号：只改 worker 逻辑时产物树是不动的。
        assert_ne!(before, build_id(&stage, b"changed").expect("指纹应算得出"));
    }

    #[test]
    fn stamp_writes_the_id_into_every_placeholder() {
        let s = Scratch::new("sw-stamp");
        let src = s.write(
            "sw.js",
            "const A = '__ASSAY_BUILD__';\nconst B = '__ASSAY_BUILD__';\n",
        );
        s.write("stage/index.html", "<html></html>\n");
        let stage = s.join("stage");

        let build = stamp(&stage, &src).expect("注入应成功");
        assert_eq!(build.len(), 12);
        let written = fs::read_to_string(stage.join("sw.js")).expect("应写出 sw.js");
        assert_eq!(written.matches(&build).count(), 2, "两处占位符都要换");
        assert!(!written.contains(PLACEHOLDER), "不许有残留");
        // 源文件本身不动：改的是产物，不是可编辑的源。
        assert!(fs::read_to_string(&src)
            .expect("源应可读")
            .contains(PLACEHOLDER));
    }

    #[test]
    fn missing_stage_or_placeholder_fails_loudly() {
        let s = Scratch::new("sw-errors");
        let src = s.write("sw.js", "const BUILD = 'fixed';\n");

        assert_eq!(
            stamp(&s.join("no-such-stage"), &src).expect_err("缺暂存目录应失败"),
            "找不到暂存目录（TRUNK_STAGING_DIR）：检查 trunk 版本"
        );

        // 占位符被删掉时必须报错，而不是「什么都不做然后构建绿」——那等于缓存永不失效。
        s.write("stage/keep.txt", "x\n");
        assert_eq!(
            stamp(&s.join("stage"), &src).expect_err("没有占位符应失败"),
            "sw.js 里没有 __ASSAY_BUILD__：缓存名不会随构建变化"
        );
        assert!(
            !s.join("stage").join("sw.js").exists(),
            "失败路径不该留下半份产物"
        );
    }
}
