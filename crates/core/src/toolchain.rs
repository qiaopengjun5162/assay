//! 工具链存证（D109）：编译器是证明链的一部分。
//!
//! `run.json` 的 `engine` 段以前只说「哪一版程序、哪一版规则」，没说「哪一版
//! 编译器把这些源码变成了这些字节」。而复核者手里只有字节：同一个 commit、
//! 同一份 `Cargo.lock`，换一个 rustc 或换一组代码生成参数，产物的哈希就可能变，
//! 结论却还写着同一个版本号——链路在这里断了一环。
//!
//! 存证的口径是「构建时注入、运行时只读」：值由 `build.rs` 在编译期写进二进制，
//! 这里只做结构化与序列化。**不**在运行时回头问本机的 `rustc` 是多少——那是复核
//! 环境，不是生产环境；问它只会得到「现在装了什么」，而不是「当时用了什么」。

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// 一次构建的身份：编译器 + 目标 + 代码生成参数 + 依赖集 + 证明用的 Lean。
///
/// 字段全部来自编译期常量，同一份二进制每次读到的值逐字节相同——
/// 这是它能进 `run.json`、跟着产物一起被哈希的前提。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Toolchain {
    /// `rustc -Vv` 第一行，例如 `rustc 1.100.0 (0ef1bc386 2026-11-09)`。
    /// 带 commit 才有区分力：同一个版本号在不同 nightly 上是不同的编译器。
    pub rustc: String,
    /// 编译目标 triple（交叉编译时为 wasm 之类，不是运行机器的）。
    pub target: String,
    /// `debug` / `release`：优化档位不同，结论相同而字节不同。
    pub profile: String,
    /// 实际生效的代码生成参数。仓库默认 `-C target-cpu=native`，CI 必须置空
    /// （异代 runner 上 `native` 产物会 SIGILL）——两者的差别就记在这一栏。
    pub rustflags: String,
    /// `Cargo.lock` 的 sha256：依赖集的身份。依赖换了而源码没动时，commit 不变。
    pub lock_sha256: String,
    /// 证明用的 Lean 工具链（仓库根 `lean-toolchain` 的锁定值，编译期嵌入）。
    pub lean: String,
}

impl Toolchain {
    /// 序列化成 `run.json` 的 `engine.toolchain` 那一块。
    ///
    /// 手写而不是直接 `serde_json::to_value`：字段顺序与命名是产物契约的一部分，
    /// 让它显式存在，改名时看得到改的是契约。
    pub fn as_json(&self) -> Value {
        json!({
            "rustc": self.rustc,
            "target": self.target,
            "profile": self.profile,
            "rustflags": self.rustflags,
            "lockSha256": self.lock_sha256,
            "lean": self.lean,
        })
    }
}

/// 本二进制被编出来时用的工具链。
///
/// 值由 `build.rs` 注入；拿不到 git / rustc 时对应字段是 `unknown`，不猜。
pub fn current() -> Toolchain {
    Toolchain {
        rustc: env!("ASSAY_RUSTC").to_string(),
        target: env!("ASSAY_TARGET").to_string(),
        profile: env!("ASSAY_PROFILE").to_string(),
        rustflags: env!("ASSAY_RUSTFLAGS").to_string(),
        lock_sha256: env!("ASSAY_LOCK_SHA256").to_string(),
        lean: crate::lean::locked_toolchain().to_string(),
    }
}

/// 依赖集指纹是否像一串 sha256（64 位十六进制）。
///
/// 给门禁与单测共用：`unknown` 是合法缺失，空串与半截值不是。
pub fn looks_like_sha256(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_is_complete() {
        let tc = current();
        assert!(!tc.rustc.is_empty(), "rustc 一行必须有内容");
        assert!(
            tc.rustc.starts_with("rustc "),
            "rustc 一行的形状是 `rustc <版本> (<commit> <日期>)`：{}",
            tc.rustc
        );
        assert!(!tc.target.is_empty(), "target 不许为空");
        assert!(
            tc.profile == "debug" || tc.profile == "release",
            "profile 只该是 debug / release：{}",
            tc.profile
        );
        assert!(
            !tc.lean.is_empty() && tc.lean.starts_with("leanprover/lean4:"),
            "Lean 版本取自 lean-toolchain，形状是 leanprover/lean4:vX.Y.Z：{}",
            tc.lean
        );
        assert!(
            looks_like_sha256(&tc.lock_sha256) || tc.lock_sha256 == "unknown",
            "依赖集指纹要么是 sha256，要么明确写 unknown：{}",
            tc.lock_sha256
        );
    }

    #[test]
    fn lock_fingerprint_is_read_from_the_repo_lockfile() {
        // 在仓库里构建时锁文件一定在，指纹不许是 unknown——它是「依赖集没换」
        // 的唯一证据；退化成 unknown 等于这一栏白记。
        let tc = current();
        assert!(
            looks_like_sha256(&tc.lock_sha256),
            "仓库内构建却拿不到 Cargo.lock 指纹：{}",
            tc.lock_sha256
        );
    }

    #[test]
    fn json_conversion_is_deterministic_and_keeps_contract_keys() {
        let tc = current();
        let a = tc.as_json();
        let b = current().as_json();
        assert_eq!(a, b, "同一份二进制每次读到的身份必须一致");

        let obj = a.as_object().unwrap();
        let mut keys: Vec<&str> = obj.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "lean",
                "lockSha256",
                "profile",
                "rustc",
                "rustflags",
                "target"
            ],
            "字段名进的是产物契约，改名要同步 run.json 的读者与文档"
        );
    }

    #[test]
    fn rustflags_are_recorded_verbatim() {
        // `-C target-cpu=native` 写在 .cargo/config.toml 里，本地构建必然生效。
        // 这里不断言具体值（CI 会置空），只钉住「原样记下、不加工」。
        let tc = current();
        assert!(
            !tc.rustflags.contains('\u{1f}'),
            "0x1f 分隔符必须在构建期展开：{:?}",
            tc.rustflags
        );
    }

    #[test]
    fn sha256_shape_check_rejects_near_misses() {
        assert!(looks_like_sha256(&"a".repeat(64)));
        assert!(!looks_like_sha256(&"a".repeat(63)));
        assert!(!looks_like_sha256(&"a".repeat(65)));
        assert!(!looks_like_sha256(""));
        assert!(!looks_like_sha256("unknown"));
        assert!(!looks_like_sha256(&"g".repeat(64)));
    }
}
