//! `assay-gates` —— 仓库自身的门禁与构建期工具。
//!
//! 为什么单独一个 crate：D12 当初写「仓库内不再有 Python 运行时依赖」，但门禁
//! 这些年又长回 `scripts/*.py`，`just check`、CI 与 trunk 构建钩子都要 python3 ≥ 3.10
//! 才跑得动（见 `scripts/lib/py.sh` 里那次把「环境不对」误判成「门禁坏了」的记录）。
//! 迁回 Rust 的落点选这里而不是 `assay` 的子命令，理由有两条实测：
//!
//! 1. 发布资产打的是 `assay` 二进制（`release.yml` 的 10 个资产）。把八千行文档解析
//!    塞进产品 CLI，等于让终端用户为仓库自检代码付体积与编译时间。
//! 2. AGENTS.md 的分层边界写明 `crates/cli` 只解析参数与编排、业务落 core；门禁解析的
//!    是仓库自己的文档与产物，既不是产品逻辑，也不该被 core 的变异与覆盖率口径统计。
//!
//! 这里不放判定口径：字段分类、阈值、榜单选择仍只有 `crates/core` 一份实现。

mod css;
mod sw;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// 用法写在这里而不是各模块一份：两条子命令的默认值都依赖「以 cwd=crates/web、
/// 带 TRUNK_STAGING_DIR 运行」这一条 trunk 约定，分开写必然写歪。
const USAGE: &str = "\
用法：
  assay-gates sw-fingerprint [--stage <dist 目录>] [--src <sw.js>]
  assay-gates css-concat [--stage <dist 目录>] [--style <样式目录>] [--out <输出文件>] [--prune <清理目录>]

两个子命令都是 trunk 的 post_build 钩子（`crates/web/Trunk.toml`），不带参数即可：
产物目录取 `$TRUNK_STAGING_DIR`，未设置时退回 `<cwd>/dist`；样式源取 `<cwd>/style`，
service worker 源取 `<cwd>/sw.js`。显式参数只给本地排查和测试用。

退出码：0 通过 / 1 执行失败 / 2 用法不对。";

fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args().collect();
    ExitCode::from(run(&argv))
}

/// 把「退出码」和 `main` 分开，是为了让用法层能被单测考到——直接写 `process::exit`
/// 的话，参数拼错这条路径只能靠人手工试，而它正是钩子挂掉时最先撞上的那一步。
fn run(argv: &[String]) -> u8 {
    let Some(sub) = argv.get(1).map(String::as_str) else {
        eprintln!("缺少子命令\n{USAGE}");
        return 2;
    };
    match sub {
        "sw-fingerprint" => sw::cli(&argv[2..]),
        "css-concat" => css::cli(&argv[2..]),
        "-h" | "--help" | "help" => {
            println!("{USAGE}");
            0
        }
        other => {
            eprintln!("未知子命令：{other}\n{USAGE}");
            2
        }
    }
}

/// 解析后的参数：`--name value` 与 `--name=value` 都收，其余按位置参数留着。
pub(crate) struct Parsed {
    pub(crate) flags: BTreeMap<String, String>,
}

/// 手写而不是引 clap：见 `Cargo.toml` 的依赖注释。
///
/// 未知参数一律报错而不是忽略——钩子的参数写错时，静默吞掉会让它拿默认值继续跑，
/// 产物照常生成、构建照样绿，只有线上缓存名或样式树是错的。
pub(crate) fn parse(argv: &[String], allowed: &[&str]) -> Result<Parsed, String> {
    let mut flags = BTreeMap::new();
    let mut idx = 0usize;
    while idx < argv.len() {
        let arg = &argv[idx];
        let Some(rest) = arg.strip_prefix("--") else {
            return Err(format!(
                "不认位置参数：{arg}（本工具的默认值来自 trunk 约定，无需位置参数）"
            ));
        };
        let (name, inline) = match rest.split_once('=') {
            Some((n, v)) => (n, Some(v.to_string())),
            None => (rest, None),
        };
        if !allowed.contains(&name) {
            return Err(format!("未知参数：--{name}"));
        }
        let value = match inline {
            Some(v) => v,
            None => {
                idx += 1;
                let Some(v) = argv.get(idx) else {
                    return Err(format!("--{name} 缺值"));
                };
                v.clone()
            }
        };
        flags.insert(name.to_string(), value);
        idx += 1;
    }
    Ok(Parsed { flags })
}

/// 两个子命令共用的一条 trunk 约定：产物先落暂存目录，`dist` 会被整体顶替。
/// 空字符串按「未设置」处理，对齐 python 的 `os.environ.get(...) or root / "dist"`。
/// 只写这一处：两个钩子对同一条规则各写一份，早晚会分叉。
pub(crate) fn stage_dir(parsed: &Parsed, root: &Path) -> PathBuf {
    match flag_path(parsed, "stage") {
        Some(p) => p,
        None => match std::env::var("TRUNK_STAGING_DIR") {
            Ok(v) if !v.is_empty() => PathBuf::from(v),
            _ => root.join("dist"),
        },
    }
}

pub(crate) fn flag_path(parsed: &Parsed, name: &str) -> Option<PathBuf> {
    parsed.flags.get(name).map(PathBuf::from)
}

/// 测试用的临时目录：建成即归一，退出即删。
#[cfg(test)]
pub(crate) struct Scratch {
    pub(crate) path: PathBuf,
}

#[cfg(test)]
impl Scratch {
    /// 名字带 pid 与递增序号，所以并行跑的用例互不覆盖。
    ///
    /// 建完立刻 canonicalize：macOS 的 `/tmp` 是指向 `/private/tmp` 的软链，
    /// 不归一的话被测代码里的 canonicalize 结果与传入路径对不上，看着像逻辑错。
    pub(crate) fn new(tag: &str) -> Self {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let raw =
            std::env::temp_dir().join(format!("assay-gates-{}-{tag}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&raw);
        std::fs::create_dir_all(&raw).expect("建临时目录应成功");
        Self {
            path: raw.canonicalize().expect("临时目录应可归一"),
        }
    }

    pub(crate) fn join(&self, rel: &str) -> PathBuf {
        self.path.join(rel)
    }

    /// 写一份内容，顺手建齐父目录，返回绝对路径。
    pub(crate) fn write(&self, rel: &str, content: &str) -> PathBuf {
        let path = self.path.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("建父目录应成功");
        }
        std::fs::write(&path, content).expect("写文件应成功");
        path
    }
}

#[cfg(test)]
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_both_spellings_and_keeps_last_value() {
        let argv: Vec<String> = ["--stage", "a", "--out=b", "--out=c"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let parsed = parse(&argv, &["stage", "out"]).expect("应当解析成功");
        assert_eq!(parsed.flags.get("stage").map(String::as_str), Some("a"));
        assert_eq!(parsed.flags.get("out").map(String::as_str), Some("c"));
    }

    #[test]
    fn rejects_unknown_flag_missing_value_and_positional() {
        let one: Vec<String> = ["--nope", "x"].iter().map(|s| s.to_string()).collect();
        assert!(parse(&one, &["stage"]).is_err());
        let two: Vec<String> = ["--stage"].iter().map(|s| s.to_string()).collect();
        assert!(parse(&two, &["stage"]).is_err());
        let three: Vec<String> = ["dist"].iter().map(|s| s.to_string()).collect();
        assert!(parse(&three, &["stage"]).is_err());
    }

    #[test]
    fn explicit_stage_overrides_the_trunk_convention() {
        let argv: Vec<String> = ["--stage", "/tmp/elsewhere"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let parsed = parse(&argv, &["stage"]).expect("应当解析成功");
        assert_eq!(
            stage_dir(&parsed, Path::new("/repo/crates/web")),
            PathBuf::from("/tmp/elsewhere")
        );
    }

    #[test]
    fn missing_or_unknown_subcommand_exits_with_usage_code() {
        assert_eq!(run(&[]), 2);
        assert_eq!(run(&["assay-gates".into(), "frobnicate".into()]), 2);
    }
}
