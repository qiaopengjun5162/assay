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
//!
//! 这里还记**编译器与依赖集的身份**（D109）：同一段源码 + 同一份 `Cargo.lock`，
//! 换一个 rustc、或换一组代码生成参数，编出来的字节就可能不同。产物里只写
//! commit，复核者能确认「哪段代码」，却确认不了「哪版编译器把它变成了这些字节」；
//! 而字节才是被哈希、被存证的东西。编译器因此和规则表一样属于证明的前提，
//! 必须随产物一起说出来，不能靠「大家用的都是 stable」这句口头保证。

use sha2::{Digest, Sha256};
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
    // 依赖集换了要重编：不写这一行，只改 Cargo.lock 时构建脚本不会重跑，
    // 产物里的依赖集指纹就停在上一版。
    println!(
        "cargo:rerun-if-changed={}",
        root.join("Cargo.lock").display()
    );
    println!("cargo:rerun-if-env-changed=RUSTFLAGS");

    let commit = std::env::var("ASSAY_COMMIT")
        .ok()
        .filter(|s| !s.trim().is_empty());
    let commit = commit.unwrap_or_else(|| from_git(&root));
    println!("cargo:rustc-env=ASSAY_GIT_COMMIT={commit}");

    // —— 编译器身份（D109）——
    // `-Vv` 第一行同时带版本与 commit，整行存下来比拆成字段更抗格式变化。
    println!("cargo:rustc-env=ASSAY_RUSTC={}", rustc_line());
    // 记的是编译目标（交叉编译时与主机不同），运行机器的信息不该出现在这里。
    println!(
        "cargo:rustc-env=ASSAY_TARGET={}",
        std::env::var("TARGET").unwrap_or_else(|_| "unknown".into())
    );
    println!(
        "cargo:rustc-env=ASSAY_PROFILE={}",
        std::env::var("PROFILE").unwrap_or_else(|_| "unknown".into())
    );
    println!("cargo:rustc-env=ASSAY_RUSTFLAGS={}", rustflags());
    println!("cargo:rustc-env=ASSAY_LOCK_SHA256={}", lock_sha256(&root));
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

/// `rustc -Vv` 的第一行，例如 `rustc 1.100.0 (0ef1bc386 2026-11-09)`。
///
/// 拿不到就写 `unknown`，不拿 `rustc --version` 顶替：那一行没有 commit，
/// 同一个版本号在不同 nightly 上是不同的编译器。
fn rustc_line() -> String {
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into());
    let out = Command::new(rustc).arg("-Vv").output();
    match out {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout)
            .lines()
            .next()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .unwrap_or_else(|| "unknown".into()),
        _ => "unknown".into(),
    }
}

/// 实际生效的代码生成参数。
///
/// `CARGO_ENCODED_RUSTFLAGS` 用 0x1f 分隔（cargo 为构建脚本准备的形式），
/// 展平成空格分隔给人读。仓库默认 `-C target-cpu=native`，CI 必须置空——
/// 同一 commit 在两个环境里编出不同字节，差别就在这里。
fn rustflags() -> String {
    if let Ok(s) = std::env::var("CARGO_ENCODED_RUSTFLAGS") {
        return s.replace('\u{1f}', " ").trim().to_string();
    }
    std::env::var("RUSTFLAGS")
        .unwrap_or_default()
        .trim()
        .to_string()
}

/// `Cargo.lock` 的 sha256：依赖集的身份。
///
/// 依赖换了而源码没动时 commit 不变、字节会变；这一串就是那件事的存证。
/// 读不到写 `unknown`——源码快照里没有锁文件是合法的，编一个哈希才是错的。
fn lock_sha256(root: &Path) -> String {
    match std::fs::read(root.join("Cargo.lock")) {
        Ok(bytes) => hex(&Sha256::digest(&bytes)),
        Err(_) => "unknown".into(),
    }
}

fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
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
