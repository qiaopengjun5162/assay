//! 把构建时的 commit 写进二进制。
//!
//! 为什么不用运行时 `git rev-parse`：产物可能被复制到一台没有 `.git`、甚至没有
//! `git` 的机器上复核。构建时记下来，才是「这份字节是哪一版代码编的」。
//!
//! 带 `-dirty` 的规则：工作区有未提交改动时，commit 后面加 `-dirty`。
//! 不加的话，「用改了但没提交的代码跑出的产物」会和一个干净的 commit 长得一模一样，
//! 而那正是最需要被识别出来的情况。
//!
//! 拿不到 git 时写 `unknown`，并且**不报错**：离线打包、源码快照解压后的构建
//! 都是合法的，写个假 commit 才是错的。

use std::path::Path;
use std::process::Command;

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    // 头文件变了说明切了分支 / 有新提交；不写这一行的话改完代码重编不会更新。
    println!(
        "cargo:rerun-if-changed={}",
        root.join(".git/HEAD").display()
    );
    println!("cargo:rerun-if-changed=build.rs");
    // 构建脚本自己的环境变化
    println!("cargo:rerun-if-env-changed=ASSAY_COMMIT");

    let commit = std::env::var("ASSAY_COMMIT")
        .ok()
        .filter(|s| !s.trim().is_empty());
    let commit = commit.unwrap_or_else(|| from_git(&root));
    println!("cargo:rustc-env=ASSAY_GIT_COMMIT={commit}");
}

fn from_git(root: &Path) -> String {
    let sha = git(root, &["rev-parse", "--short", "HEAD"]).unwrap_or_else(|| "unknown".into());
    if sha == "unknown" {
        return sha;
    }
    let dirty = git(root, &["status", "--porcelain"]).is_some_and(|s| !s.trim().is_empty());
    if dirty {
        format!("{sha}-dirty")
    } else {
        sha
    }
}

fn git(root: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!text.is_empty()).then_some(text)
}
