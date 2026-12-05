//! 进度输出开关。
//!
//! `check --json` 的契约是「stdout 只有一个 JSON 文档」。core 里的进度行
//! （目录拉取、跑批清单、体检完成）原本直接 `println!`，会把文档污染成
//! 「几行人话 + 一段 JSON」——调用方 `json.loads(stdout)` 当场失败，
//! 而它失败在「这台机器上的体检到底过没过」这个最重要的问题上。
//!
//! 用进程级开关而不是给每个函数加参数：进度是横切关注点，为它改一遍
//! `audit()` 的签名，等于把「怎么显示」重新塞回判定逻辑里。

use std::sync::atomic::{AtomicBool, Ordering};

static QUIET: AtomicBool = AtomicBool::new(false);

/// 关掉进度输出（JSON 模式）。默认开——终端里跑的人需要看到跑到哪一步了。
pub fn set_quiet(quiet: bool) {
    QUIET.store(quiet, Ordering::Relaxed);
}

#[must_use]
pub fn is_quiet() -> bool {
    QUIET.load(Ordering::Relaxed)
}

/// 打一行进度。**只用于过程信息**：结论一律走返回值，别让人去 grep 终端。
pub fn progress(msg: std::fmt::Arguments<'_>) {
    if !is_quiet() {
        println!("{msg}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_flag_toggles_and_restores() {
        assert!(!is_quiet(), "默认必须开着，否则终端用户看不到进度");
        set_quiet(true);
        assert!(is_quiet());
        set_quiet(false);
        assert!(!is_quiet(), "关掉之后要能打开：同一进程里可能连着跑多条");
    }
}
