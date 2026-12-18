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

mod arch;
mod auditsrc;
mod boundary;
mod claims;
mod css;
mod decisions;
mod docfacts;
mod dupcheck;
mod gatedoc;
mod gatetiming;
mod headline;
mod helpdocs;
mod json_min;
mod layers;
mod links;
mod prbody;
mod probewiring;
mod proxy;
mod pyscan;
mod ruleparity;
mod rxmin;
mod strip;
mod style;
mod sw;
mod taskgraph;
mod terms;
mod toml_min;
mod uigeom;
mod webgraph;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// 用法写在这里而不是各模块一份：构建钩子的默认值都依赖「以 cwd=crates/web、
/// 带 TRUNK_STAGING_DIR 运行」这一条 trunk 约定，分开写必然写歪；两道边界门禁又共用
/// `strip::strip_noise`，一份 USAGE 才看得出它们是同一套剥离在看两批规则。
const USAGE: &str = "\
用法：
  assay-gates sw-fingerprint [--stage <dist 目录>] [--src <sw.js>]
  assay-gates css-concat [--stage <dist 目录>] [--style <样式目录>] [--out <输出文件>] [--prune <清理目录>]
  assay-gates check-web-layers [--root <仓库根>] [--selftest] [--facts]
  assay-gates check-web-platform [--root <仓库根>] [--selftest] [--facts]
  assay-gates check-architecture [--root <仓库根>] [--selftest] [--facts]
  assay-gates check-proxy-parity [--root <仓库根>] [--selftest] [--facts]
  assay-gates check-decisions [--file <路径>] [--write] [--selftest] [--facts]
  assay-gates check-gate-doc [--root <仓库根>] [--selftest] [--facts]
  assay-gates check-terms [--root <仓库根>] [--list] [--selftest] [--facts]
  assay-gates check-links [--root <仓库根>] [--selftest] [--facts]
  assay-gates check-claims [--root <仓库根>] [--list] [--selftest] [--facts]
  assay-gates check-pr-body [--root <仓库根>] [--body <正文>] [--body-file <路径>] [--selftest]
  assay-gates check-style [--root <仓库根>] [--list] [--fix] [--selftest] [--facts]
  assay-gates check-headline [--root <仓库根>] [--list] [--selftest] [--facts]
  assay-gates check-doc-facts [--root <仓库根>] [--selftest] [--record] [--facts]
  assay-gates check-help-docs [--root <仓库根>] [--verbose] [--selftest]
  assay-gates check-audit-sources [--root <仓库根>] [--selftest]
  assay-gates check-rule-parity [--root <仓库根>] [--selftest]
  assay-gates task-graph [--root <仓库根>] [--check|--sync|--status|--md|--wave N [--all]|--packet IDS [--all]|--selftest]
  assay-gates task-graph-web [--root <仓库根>] [--check|--sync|--status|--md|--selftest]
  assay-gates geom-collect --probe <文件> --out <文件> --tier <档> --viewport <WxH> [--tolerance 0.5] [--width-free a,b]
  assay-gates geom-diff --baseline <文件> --measured <文件> [--tolerance 0.5] [--loose-tolerance]
  assay-gates geom-migrate --baseline <旧文件> --out <新文件> [--tier-tolerance \"1280:0.5 820:0.8\"]
  assay-gates geom-update --baseline <文件> --measured-dir <目录> --tiers \"1280 820\"
  assay-gates geom-selftest
  assay-gates dup-check [--trunk=<name>] [--offline] [--selftest]
  assay-gates gate-timing <门禁名...> | --selftest | --plan [门禁名...]
  assay-gates probe-wiring [--root <仓库根>] [--only <W0xx,...>] [--explain]
                           [--artifact] [--dist <产物目录>] [--selftest]

前两个是 trunk 的 post_build 钩子（`crates/web/Trunk.toml`），不带参数即可：
产物目录取 `$TRUNK_STAGING_DIR`，未设置时退回 `<cwd>/dist`；样式源取 `<cwd>/style`，
service worker 源取 `<cwd>/sw.js`。显式参数只给本地排查和测试用。

中间十六个是 `just check` 里的门禁（跑在 gates 上的判定不止这十六个：还有紧接着的两个
任务图自检，以及调用点写在 shell 里的 `ui-geom`——数这道门禁要按「判据跑在哪个二进制」，
不是按「`cargo run` 写在哪一行」）：两道扫前端文本（layers / boundary），一道扫 crate 依赖方向与
判定入口（architecture），一道扫代理与两个 Rust 适配器的字面量对齐（proxy），七道扫文档
（decisions 核索引表，gate-doc 核 5a 的门禁全表，terms 扫用户可见文案里的禁用词，
links 扫文档里的相对路径与 `#锚点`，claims 核对外材料里的数字有没有交代，
headline 核对外文档里的头条数是否等于当前产物的实测，
doc-facts 核文档里的「当前版本 / 快照日期 / 产物计数」是不是等于权威值），一道核 PR 正文
（pr-body：目标 / 路径 / 通过标准三段，缺段或空段就红；本地没有正文这个事实时只查模板），
一道核中文写作的四条数字/标点规则（style：千分位 / 单位空格 / 半角标点 / 字间空格；
`--fix` 就地改写无歧义的部分，`--list` 只打文件:行），
一道核帮助文本与文档的一致性（help-docs：文档教的选项 / 子命令在 CLI 里不存在即红，选项存在
但不属于那条子命令也红，CLI 有子命令而文档与 just 配方都没提也红；起 `assay --help` 子进程
读事实，`--verbose` 把「CLI 有但文档未提」的选项列全），
一道核政策调研凭据的三方一致（audit-sources：`docs/audit/sources/` 的清单 ↔ 磁盘快照 ↔
笔记引用；清单有磁盘没有 / 磁盘有清单没有 / 快照被改 / 清单被手改 / 笔记引了没登记 / 豁免理由
太短 / 登记了没抓，七类不合并成 `verify-bundle` 是因为那边是发布产物、这边是调研凭据），
一道核规则规格与实现的穷举对账（rule-parity：起 `lake build` 与 `lake env lean --run Parity.lean`
现算对照表，校验形状后交给 `cargo test --test rule_parity`；对照表不入库也不给注入口，
缺 lake / cargo 退 2 而不是退 1——没装齐不等于对不上）。
紧接着的两个是两张任务图的自检（task-graph 管 `tasks/task_graph.json` 的 T001–T100，
task-graph-web 管 `tasks/web_task_graph.json` 的 W001–W100），两道都在 `just check` 的
闸门里；入口是 Justfile 的 `just task-graph` / `just task-graph-web`（跑的是 `--check`），
子命令是它的实现。四模式 `--check` / `--sync` / `--status` / `--md`，主侧另有
`--wave N` 与 `--packet IDS` 两支出报告的口径。判的是 ID 唯一不跳号、依赖存在不自指
不成环、同波次 `files` 两两不相交、每项有可执行验收，以及三份文档里的生成块是否过期。
迁自 615 行与 419 行 python，七条 / 五条实测差异与逐字节对账见 D155。

再下面五个 geom-* 不是独立门禁，是 `scripts/ui-geom.sh` 的判定半边（进 `just check` 的那一道叫
`ui-geom`）：shell 从无头浏览器里量尺寸，这里把行 → JSON → 差异；档位表、选择器清单与
宽度豁免清单的唯一来源都在 shell 侧，随参数传进来。原先它们是 `scripts/ui-geom-diff.py`
的子命令加 shell 里两段 `importlib` 内联 python，见 D152。
最后三个都不在 `just check` 的清单里，但身份不同：dup-check 与 probe-wiring 是手动跑的元工具，
gate-timing 是跑那份清单的外壳。dup-check 在提交前判重：工作区这些改动
主干是不是已经有了，按 blob SHA 判，全部已有或本地落后就退 1——它要 fetch，而且判的是
「该不该提交」，不是「提交对不对」。probe-wiring 在把一项 W0xx 标 done 前查前端模块
到底有没有人按限定路径引用，分两轨出报告、退出码恒 0：它分不清「CSS 守卫模块（零 Rust
引用是设计意图）」与「组件未接线（零引用是缺陷）」，硬接进闸门会天天误报（见
`docs/bugfix/008`）；它的 `--artifact` 那一层还会去 wasm 字节里搜该模块独有的 CSS 类名，
把「换了实现」与「真没做」分开。
`gate-timing` 不在清单里，因为它就是那个清单的执行者。`just check` 把 Justfile 的
`gates` 变量整串交给它，它挨个 `just <目标>` 跑并计时，超预算只报警不判红（慢不等于错），
某道红了就停在那里、把自己的退出码交出去。清单只有一份，别处都是副本；预算表也是只有一份，
缺一条显式预算 `--selftest` 就红，所以「新增一道门禁忘登记」会让整条闸门红（见 `docs/bugfix/011`）。
迁自 `scripts/gate-timing.py`，耗时那一列是量出来的、两侧不可能逐字相同，对账口径见 D154。
不带参数时以 cwd 为仓库根。

`--selftest` 造越界样本证明门禁真的会红，`--facts` 打印逐文件的中间量（剥离哈希 +
各规则观测量），给「换语言而结论不变」这件事一个比退出码更强的对账面。

退出码：0 通过 / 1 执行失败或有越界 / 2 用法或环境不对。";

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
        "check-web-layers" => layers::cli(&argv[2..]),
        "check-web-platform" => boundary::cli(&argv[2..]),
        "check-architecture" => arch::cli(&argv[2..]),
        "check-proxy-parity" => proxy::cli(&argv[2..]),
        "check-decisions" => decisions::cli(&argv[2..]),
        "check-gate-doc" => gatedoc::cli(&argv[2..]),
        "check-terms" => terms::cli(&argv[2..]),
        "check-links" => links::cli(&argv[2..]),
        "check-claims" => claims::cli(&argv[2..]),
        "check-pr-body" => prbody::cli(&argv[2..]),
        "check-style" => style::cli(&argv[2..]),
        "check-headline" => headline::cli(&argv[2..]),
        "check-doc-facts" => docfacts::cli(&argv[2..]),
        "check-help-docs" => helpdocs::cli(&argv[2..]),
        "check-audit-sources" => auditsrc::cli(&argv[2..]),
        "check-rule-parity" => ruleparity::cli(&argv[2..]),
        "dup-check" => dupcheck::cli(&argv[2..]),
        "gate-timing" => gatetiming::cli(&argv[2..]),
        "task-graph" => taskgraph::cli(&argv[2..]),
        "task-graph-web" => webgraph::cli(&argv[2..]),
        "geom-collect" | "geom-diff" | "geom-migrate" | "geom-update" | "geom-selftest" => {
            uigeom::cli(sub, &argv[2..])
        }
        "probe-wiring" => probewiring::cli(&argv[2..]),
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

/// 解析后的参数：`--name value` 与 `--name=value` 都收进 `flags`；`switches` 里的名字
/// 只带自身、绝不吃后一个 token。位置参数一律不收。
pub(crate) struct Parsed {
    pub(crate) flags: BTreeMap<String, String>,
    switches: Vec<String>,
}

impl Parsed {
    /// 开关有没有给。用名字查而不是存 `bool` 字段：四个子命令的开关集合不同，
    /// 一个通用结构加一次 `has` 才不会每加一个开关就改一次 `Parsed`。
    pub(crate) fn has(&self, name: &str) -> bool {
        self.switches.iter().any(|s| s == name)
    }
}

/// 手写而不是引 clap：见 `Cargo.toml` 的依赖注释。
///
/// 未知参数一律报错而不是忽略——钩子的参数写错时，静默吞掉会让它拿默认值继续跑，
/// 产物照常生成、构建照样绿，只有线上缓存名或样式树是错的。
/// 开关同样要登记：`--selftes` 这种拼错如果当未知参数报错，比悄悄当「没开」安全得多。
pub(crate) fn parse(
    argv: &[String],
    allowed: &[&str],
    switches: &[&str],
) -> Result<Parsed, String> {
    let mut flags = BTreeMap::new();
    let mut given = Vec::new();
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
        if switches.contains(&name) {
            // 开关带值没有意义，写出来的一定是误解：`--facts=/tmp/x` 大概是想给 `--facts` 传路径。
            if inline.is_some() {
                return Err(format!("--{name} 是开关，不接受值"));
            }
            given.push(name.to_string());
            idx += 1;
            continue;
        }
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
    Ok(Parsed {
        flags,
        switches: given,
    })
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

/// 临时目录：建成即归一，退出即删。
///
/// 不只是测试工具——两道边界门禁的 `--selftest` 要在真实二进制里造越界样本树，
/// 所以它不能挂在 `#[cfg(test)]` 下：「门禁会红」这件事必须能从命令行验证，
/// 而不是只在 `cargo test` 里成立。单测复用同一个，不再养第二份几乎一样的实现。
pub(crate) struct TempDir {
    pub(crate) path: PathBuf,
}

impl TempDir {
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

    /// 子路径。运行时的 `--selftest` 靠它造「源码目录不存在」那一例，
    /// 单测靠它拿断言用的路径，所以两边都得在。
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

impl Drop for TempDir {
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
        let parsed = parse(&argv, &["stage", "out"], &["selftest"]).expect("应当解析成功");
        assert_eq!(parsed.flags.get("stage").map(String::as_str), Some("a"));
        assert_eq!(parsed.flags.get("out").map(String::as_str), Some("c"));
        assert!(!parsed.has("selftest"));
    }

    #[test]
    fn switches_take_no_value_and_are_reported_by_name() {
        let argv: Vec<String> = ["--selftest", "--root", "/tmp/x"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let parsed = parse(&argv, &["root"], &["selftest", "facts"]).expect("应当解析成功");
        assert!(parsed.has("selftest"));
        assert!(!parsed.has("facts"));
        // 开关不能把后面那个 token 当自己的值吃掉：`--selftest --root X` 里 root 仍要生效。
        assert_eq!(flag_path(&parsed, "root"), Some(PathBuf::from("/tmp/x")));
        let bad: Vec<String> = ["--facts=1"].iter().map(|s| s.to_string()).collect();
        assert!(parse(&bad, &["root"], &["facts"]).is_err());
    }

    #[test]
    fn rejects_unknown_flag_missing_value_and_positional() {
        let one: Vec<String> = ["--nope", "x"].iter().map(|s| s.to_string()).collect();
        assert!(parse(&one, &["stage"], &[]).is_err());
        let two: Vec<String> = ["--stage"].iter().map(|s| s.to_string()).collect();
        assert!(parse(&two, &["stage"], &[]).is_err());
        let three: Vec<String> = ["dist"].iter().map(|s| s.to_string()).collect();
        assert!(parse(&three, &["stage"], &[]).is_err());
    }

    #[test]
    fn explicit_stage_overrides_the_trunk_convention() {
        let argv: Vec<String> = ["--stage", "/tmp/elsewhere"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let parsed = parse(&argv, &["stage"], &[]).expect("应当解析成功");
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
