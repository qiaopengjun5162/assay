//! 前端分层门禁：把 AGENTS.md / WEB_TASK_GRAPH_100.md 里写的依赖方向变成机器判（W007）。
//!
//! 迁自 `scripts/check-web-layers.py`。为什么需要它：依赖方向写进文档只挡得住第一次。
//! 视图层偶尔「就这一次」直接摸 `web_sys::window()`，纯函数层偶尔「临时」引一个 Leptos
//! 信号——每次都有当场理由，攒到后来，分层就只剩文档里的一句话。这道门禁让越界在提交时
//! 就红，不靠人记。
//!
//! 三条规则（来自 WEB_TASK_GRAPH_100.md「具体分三层」）：
//!
//! 1. **业务层不许碰 web_sys**：除 `platform/` 之外（`views/`、`ui/`、`state/`、
//!    `app.rs`、`shell.rs` 等）一律零容忍。浏览器 API 只许从 `platform/` 的具名函数
//!    进——那层带 native 降级，业务层因此在 `cargo test` 里能整页渲染。
//!    W005 之前这里是「按文件冻结计数」的基线；收口完成后基线已清空，
//!    剩下的机制只为一件事：哪天有人再加一处，报错里能点名是哪个文件。
//! 2. **charts / format 不许碰 Leptos**：这两层是纯函数，必须能在 native 上便宜地测。
//!    一旦引 Leptos，它们就得连 wasm 一起编译，覆盖率门禁随之失效。当前干净，零容忍。
//! 3. **ui 不许反向依赖 views**：`ui/` 是可复用组件，`views/` 是页面组装；反向引用
//!    会让「组件」绑死到具体页面，复用就不成立。当前干净，零容忍。
//!
//! 刻意不检查：命名风格、CSS 的 import 顺序、注释里提到的模块名。误报会训练人忽略
//! 门禁，比漏报更坏。
//!
//! 与 `boundary.rs`（W073）共用 [`crate::strip::strip_noise`]：两道门禁扫同一批文件，
//! 对同一个文件给出不同答案比一道都不给更坏。

use std::io::Write;
use std::path::{Path, PathBuf};

/// 业务层里允许的 web_sys 处数：按文件冻结，不是按行号——行号会随无关改动漂移，
/// 按行号冻结会变成「改个注释就红」的噪声源。表本身仍是「欠账登记」，不是额度：
/// 数字只能降，不能升。
///
/// W005 把 5 处全部搬进 `platform/` 之后，这张表**空了**：任何业务层文件再出现
/// `web_sys::` 都会因为 `allowed = 0` 当场红，报错里点名是哪个文件。留空表而不删机制，
/// 是为了保留「按文件点名」这句报错——W073 的门禁只判退出码，两者不冲突。
const WEB_SYS_BASELINE: &[(&str, usize)] = &[];

/// `web_sys` 唯一允许出现的目录（相对 crates/web/src）。
const WEB_SYS_HOME: &str = "platform/";

/// 这两处目录是纯函数层：不许出现 Leptos 的任何入口。
const PURE_DIRS: &[&str] = &["charts", "format"];

/// ui 反向依赖 views 的写法。两种都要挡：`crate::views` 是全路径，`views::` 是
/// 经 `use crate::*` 之后的短路径。
const UI_REVERSE_TOKENS: &[&str] = &["crate::views", "views::"];

/// web_sys 的判定 token。带 `::` 是为了不误伤注释里的泛指和变量名 web_sys_mod。
const WEB_SYS_TOKEN: &str = "web_sys::";

/// Leptos 的判定 token：`leptos::` 覆盖路径调用，`use leptos` 覆盖整体导入。
const LEPTOS_TOKENS: &[&str] = &["leptos::", "use leptos"];

pub fn cli(argv: &[String]) -> u8 {
    let parsed = match crate::parse(argv, &["root"], &["selftest", "facts"]) {
        Ok(p) => p,
        Err(err) => {
            eprintln!(
                "{err}\n  assay-gates check-web-layers [--root <仓库根>] [--selftest] [--facts]"
            );
            return 2;
        }
    };
    if parsed.has("selftest") {
        return selftest();
    }
    let root = crate::flag_path(&parsed, "root")
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let violations = check(&root);
    if parsed.has("facts") {
        facts(&root);
        return 0;
    }
    report(&violations)
}

/// 越界清单：`(相对路径, 原因)`。空表表示边界成立。
pub fn check(root: &Path) -> Vec<(String, String)> {
    let src = root.join("crates/web/src");
    let files = crate::strip::rs_files(&src);
    if files.is_empty() {
        return vec![(
            "crates/web/src".to_string(),
            "前端源码目录不在了：这次改动可能换了目录结构".to_string(),
        )];
    }

    let mut bad: Vec<(String, String)> = Vec::new();

    // 规则 1：业务层（除 platform/ 之外）不许出现 web_sys，按文件计数比对冻结基线。
    let mut counts: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for path in &files {
        let rel = crate::strip::rel_to(path, &src);
        if rel.starts_with(WEB_SYS_HOME) {
            continue;
        }
        let code = stripped(path);
        let hits = occurrences(&code, WEB_SYS_TOKEN);
        if hits > 0 {
            counts.insert(rel, hits);
        }
    }
    for (name, hits) in &counts {
        let allowed = WEB_SYS_BASELINE
            .iter()
            .find(|(file, _)| *file == name.as_str())
            .map_or(0, |(_, n)| *n);
        if *hits > allowed {
            bad.push((
                name.clone(),
                format!(
                    "业务层出现 {hits} 处 web_sys::，冻结基线是 {allowed} 处；\
                     浏览器 API 归 platform/（W005），不要从业务层直接摸"
                ),
            ));
        }
    }

    // 规则 2：纯函数层不许碰 Leptos。整目录零容忍——当前是干净的。
    for path in &files {
        let rel = crate::strip::rel_to(path, &src);
        if !PURE_DIRS.iter().any(|d| rel.starts_with(&format!("{d}/"))) {
            continue;
        }
        let code = stripped(path);
        for token in LEPTOS_TOKENS {
            if code.contains(token) {
                bad.push((
                    rel.clone(),
                    format!(
                        "纯函数层出现 '{token}'；这一层必须能在 native 上测，\
                         引 Leptos 会把它拖进 wasm 编译"
                    ),
                ));
                break;
            }
        }
    }

    // 规则 3：ui 不许反向依赖 views。
    for path in &files {
        let rel = crate::strip::rel_to(path, &src);
        if !rel.starts_with("ui/") {
            continue;
        }
        let code = stripped(path);
        for token in UI_REVERSE_TOKENS {
            if code.contains(token) {
                bad.push((
                    rel.clone(),
                    format!(
                        "ui 组件反向引用了 views（'{token}'）；\
                         组件不能绑死到具体页面，要依赖就往外提"
                    ),
                ));
                break;
            }
        }
    }
    bad
}

/// 迁移期的核对表：逐文件落「剥离后的内容哈希 + 三条规则各自的观测量」。
///
/// 为什么要有它：这道门禁在真实代码上是零命中，「两边都退出 0」对两个都写错的实现
/// 同样成立。这张表把 111 个真实文件的中间状态纳入比较面（见 `docs/PYTHON_PORT_PLAN_ZH.md`）。
fn facts(root: &Path) {
    let src = root.join("crates/web/src");
    let files = crate::strip::rs_files(&src);
    println!("# files\t{}", files.len());
    for path in &files {
        let rel = crate::strip::rel_to(path, &src);
        let code = stripped(path);
        let leptos = if PURE_DIRS.iter().any(|d| rel.starts_with(&format!("{d}/"))) {
            LEPTOS_TOKENS
                .iter()
                .copied()
                .find(|t| code.contains(t))
                .unwrap_or("-")
        } else {
            "-"
        };
        let ui_rev = if rel.starts_with("ui/") {
            UI_REVERSE_TOKENS
                .iter()
                .copied()
                .find(|t| code.contains(t))
                .unwrap_or("-")
        } else {
            "-"
        };
        println!(
            "{rel}\t{}\t{}\t{leptos}\t{ui_rev}",
            crate::strip::sha16(&code),
            occurrences(&code, WEB_SYS_TOKEN),
        );
    }
}

fn report(violations: &[(String, String)]) -> u8 {
    if violations.is_empty() {
        println!(
            "前端分层边界成立：业务层无 web_sys（全在 platform/），\
             charts/format 无 Leptos，ui 无反向依赖。"
        );
        return 0;
    }
    let err = std::io::stderr();
    let mut err = err.lock();
    let _ = writeln!(err, "前端分层边界被破坏（{} 处）：", violations.len());
    for (where_, why) in violations {
        let _ = writeln!(err, "  {where_}\n    {why}");
    }
    let _ = writeln!(
        err,
        "\n规则写在 WEB_TASK_GRAPH_100.md「具体分三层」。如果这次是有意放开，\
         先改本脚本的规则表/基线并在 PR 里写清为什么——不要为了让红灯变绿而删规则。"
    );
    1
}

fn stripped(path: &Path) -> String {
    let bytes = std::fs::read(path).unwrap_or_default();
    let text = String::from_utf8_lossy(&bytes).into_owned();
    crate::strip::strip_noise(&text)
}

fn occurrences(haystack: &str, needle: &str) -> usize {
    haystack.matches(needle).count()
}

/// selftest 的一组样本：`(名字, 覆盖写入的文件, 是否应当报, 期望出现在报错里的子串)`。
/// 起个名字而不是把四层嵌套的元组类型抄两遍：`clippy::type_complexity` 拦的就是这种。
type Scenario = (
    &'static str,
    Vec<(&'static str, &'static str)>,
    bool,
    &'static str,
);

/// 负向自测：造越界样本，证明「判红」真的有约束力，且注释不会被误报。
///
/// 每个场景都从一份最小可通关的树开始，只改一处。selftest 不碰真实代码——
/// 门禁的第一步是证明自己会红，那一步不该依赖「今天代码恰好是干净的」。
fn selftest() -> u8 {
    let cases: Vec<Scenario> = vec![
        ("干净骨架", vec![], false, ""),
        (
            "views 新增 web_sys",
            vec![(
                "views/mod.rs",
                "pub fn f() { let _ = web_sys::window(); }\n",
            )],
            true,
            "业务层出现",
        ),
        (
            "ui 新增 web_sys",
            vec![("ui/mod.rs", "pub fn f() { let _ = web_sys::document(); }\n")],
            true,
            "业务层出现",
        ),
        (
            "state 新增 web_sys",
            vec![(
                "state/mod.rs",
                "pub fn f() { let _ = web_sys::window(); }\n",
            )],
            true,
            "业务层出现",
        ),
        (
            "platform 里的 web_sys 放过",
            vec![(
                "platform/mod.rs",
                "pub fn window() -> Option<web_sys::Window> { web_sys::window() }\n",
            )],
            false,
            "",
        ),
        (
            "charts 引入 leptos",
            vec![("charts/mod.rs", "use leptos::prelude::*;\n")],
            true,
            "纯函数层出现",
        ),
        (
            "format 调用 leptos",
            vec![("format/mod.rs", "pub fn f() { leptos::signal(1); }\n")],
            true,
            "纯函数层出现",
        ),
        (
            "ui 反向依赖 views",
            vec![("ui/mod.rs", "use crate::views::board::Row;\n")],
            true,
            "反向引用",
        ),
        (
            "注释提到 web_sys 放过",
            vec![(
                "views/mod.rs",
                "/// 这里原本打算用 web_sys::window()，后来挪去 platform。\n\
                 /* 块注释里也有 web_sys::window() */\n\
                 pub fn f() {}\n",
            )],
            false,
            "",
        ),
        (
            "字符串里的 views:: 放过",
            vec![("ui/mod.rs", "pub const P: &str = \"views::board\";\n")],
            false,
            "",
        ),
        (
            // views 依赖 Leptos 是设计文档写明的「组件层」边界，不是越界。
            // 任务验收文字里「在 views 里加 use leptos 判红」与文档和当前代码都冲突
            // （views 已有多处 use leptos，判红会让「当前代码退出 0」当场失败）。
            // 这里钉死正确口径：views + Leptos 合法；判红的是 charts/format + Leptos。
            "views 依赖 leptos 放过",
            vec![("views/mod.rs", "use leptos::prelude::*;\npub fn f() {}\n")],
            false,
            "",
        ),
    ];
    run_scenarios(&cases)
}

/// selftest 的执行体。单测直接调用它，所以「门禁说自己会红」这件事在 `cargo test`
/// 里也被考一次，而不是只有人手动跑 `--selftest` 时才成立。
fn run_scenarios(cases: &[Scenario]) -> u8 {
    let mut failed = 0usize;
    for (idx, (name, writes, should_report, expect)) in cases.iter().enumerate() {
        let tmp = crate::TempDir::new(&format!("layers-{idx}"));
        for dir in ["views", "charts", "format", "ui", "state", "platform"] {
            tmp.write(&format!("crates/web/src/{dir}/mod.rs"), "// 骨架\n");
        }
        for (rel, text) in writes {
            tmp.write(&format!("crates/web/src/{rel}"), text);
        }
        let violations = check(&tmp.path);
        let reported = if expect.is_empty() {
            !violations.is_empty()
        } else {
            violations.iter().any(|(_, why)| why.contains(expect))
        };
        if reported == *should_report {
            println!("PASS {name}");
        } else {
            failed += 1;
            let want = if *should_report { "报" } else { "不报" };
            println!("FAIL {name}：期望{want}，实际 {violations:?}");
        }
    }
    println!("自测：{}/{} 通过", cases.len() - failed, cases.len());
    if failed == 0 {
        0
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_scenario_behaves_as_declared() {
        assert_eq!(
            super::selftest(),
            0,
            "check-web-layers 的负向自测必须全过：有一组样本不按预期红/绿，\
             说明这道门禁的约束力只是看起来在"
        );
    }
}
