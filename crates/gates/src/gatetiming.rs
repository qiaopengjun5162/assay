//! `gate-timing` —— 逐项计时跑 `just check` 的各道门禁，打印耗时并对超预算的项报警。
//!
//! 迁自 `scripts/gate-timing.py`（386 行）。它是 `just check` 的**外壳**而不是其中一道门禁：
//! 清单仍只在 Justfile 的 `gates := "..."` 里有一份，`check` 把它整串交给本工具，本工具挨个
//! `just <目标>` 跑并计时。搬的理由不是「python 那边没人在守」——它的 `--selftest` 就是
//! `just check` 的第一行，改错一个比较符当场会红（这一条本批实测过：预算边界 `<=`→`<` 注入后
//! python 侧同样报错）。真正的收益是仓库里少一处 Python 运行时依赖（完成判据见
//! `docs/PYTHON_PORT_PLAN_ZH.md`），以及判据与单测落进同一棵树，nextest 能点名到函数。
//! 代价也说清：`assay-gates` 不在变异取样范围（`scripts/check-mutants.py` 的
//! `MUTATE_PACKAGES` 只有 core / judge），所以「这些断言真咬得住」在本批只能靠手做的变异注入
//! 证明，十三例结果见 D154。判据本体见下面的 `verdict` / `render_row` / `summary_markdown`。
//!
//! 退出码与 python 侧同口径：**慢不判红**（超预算只警告），返回的是某道门禁自己的退出码，
//! 空清单退 2。空清单必须退 2 而不是 0：「空集合上的全部通过」是假绿，这条写在文案里。
//!
//! 耗时那一列是量出来的，不是算出来的，所以两侧永远不可能逐字节相同——对账时把
//! `[0-9]+\.[0-9]s` 归一（见 D154），其余一字不改。为了让 run 模式可重放，对账用一棵
//! 假 `just`（按配方名决定睡多久、退几），真实门禁的耗时不在对账面上。

use crate::gatedoc::gates_from;
use crate::json_min::fixed_half_even;
use crate::links::py_repr;
use crate::pyscan::{py_ljust, py_read_text, py_rjust, py_split};
use std::path::Path;
use std::process::Command;

/// 没登记的项按这个算：宁可宽一点，别让新门禁第一天就天天报警。
const DEFAULT_BUDGET: u32 = 120;

/// 每项预算（秒）。键是 just 配方名；没登记的项用 `DEFAULT_BUDGET`。
///
/// 数值 = 2026-12-05 本机全量实测 × 3（向上取整到便于阅读的数），且不低于 10s。
/// 实测那轮 clippy / test 被另一个分支的半成品编译错误挡住，没量到真实值，
/// 这两项按「冷缓存、增量编译不了」的经验给 300s / 300s——它们本来也该是
/// 唯一会超过一分钟的门禁。改预算要有理由：先看 CI 摘要里的实测列，别凭手感调。
const BUDGETS: &[(&str, u32)] = &[
    // < 1s 实测：给 10s 下限，扛住冷启动与磁盘抖动
    ("typos", 10),
    ("check-thresholds", 10),
    // 两次 cargo run（dump + 校验）：冷缓存要重新编译 assay，给 60s。
    ("check-policy", 60),
    ("check-evidence-marker", 10),
    ("check-safe-id", 10),
    // 决策索引的核对与自测：同样走 assay-gates，实测 < 0.7s（含一次已增量的 cargo run）。
    ("check-decisions-selftest", 10),
    ("check-decisions", 10),
    ("check-invariants", 10),
    ("check-invariants-selftest", 10),
    // 中文写作门禁：迁进 assay-gates 后同样走 cargo run；14 组自测样本纯内存、不读盘，
    // 真树那趟要读 docs/*.md 与 README（40 多份）。实测都在 1s 内（含一次已增量的 cargo run），
    // 给 10s 下限——真正可能超时的是本轮第一次 `cargo run` 要编 assay-gates，那一下与
    // check-arch / check-web-layers / check-claims 共享同一个成品，谁先到谁付。
    ("check-style-selftest", 10),
    ("check-style", 10),
    // 读 28 个快照（17 MB，SHA-256 逐份重算）并扫 31 份笔记里的 URL：二进制直跑 0.05s，
    // 原 python 0.06s（两边都付在哈希上，本批不是提速批），自测造 8 棵临时树 0.02s。
    // 预算记的是配方墙钟，含 `cargo run -q` 那层（实测 0.9–2.7s）；给 10s 下限——本轮第一次
    // `cargo run` 要编 assay-gates（那一下与 check-arch / check-claims 共享同一个成品）。
    // 原脚本 docstring 里写的是「24 个 / 791 KB / 27 份」，那是旧批次的数字，搬迁时重新实测过一遍。
    ("check-audit-sources-selftest", 10),
    ("check-audit-sources", 10),
    // 迁进 assay-gates 后同样走 cargo run：真树要起 30 次 `assay --help` 子进程（1 个顶层 +
    // 29 个子命令），实测 release 0.10–0.12s，原 python 0.17–0.27s；自测在假帮助与假文档上跑，
    // 纯内存，release 实测 < 0.01s，原 python 0.05s。给 10s 下限——真正可能超时的是本轮第一次
    // `cargo run` 要编 assay-gates，以及没有 release 二进制时退化出的 `cargo run -q -p assay`
    // （那一下要编整个 CLI；CI 的 docs job 里它与 check-policy / check-readme 共享同一个成品）。
    ("check-help-docs-selftest", 10),
    ("check-help-docs", 10),
    // 术语门禁：同样走 assay-gates，实测 0.3s / 0.7s（扫 111 个 .rs + 4 份文档）。
    ("check-terms-selftest", 10),
    ("check-terms", 10),
    // 材料数字门禁：63 条自测样本要现搭临时树，真树那趟要 glob 全仓并数证据 / 报告目录
    // 的 1500 个文件。静止机器上直接跑 debug 二进制实测：真树 0.73s / selftest 0.19s，
    // 原 python 是 1.4s / 0.15s——真树快一倍，selftest 慢 0.04s。下面量到的是 recipe 全程
    // （just check 实测 1.0s / 0.4s），多出来的是 cargo run 的新鲜度检查那一下。
    // 曾在并行负载下记过一组 2.7–3.5s / 1.5–1.8s 的「搬迁后变慢」，同条件复测不成立，已改写。
    ("check-claims-selftest", 10),
    ("check-claims", 10),
    // 真源当场算（扫 crates/**.rs 与 web/ 产物）：原 python 实测 0.28s / 0.08s；迁进 assay-gates
    // 后直接跑 debug 二进制实测真树 1.9s / selftest 0.03s，release 二进制 0.36s——比 python 慢的
    // 那截是旧值表那 360 趟全文档扫描（模式以零宽断言开头时没有预筛，6.3s），预筛修好后回到
    // 亚秒级（D146）。下面量到的是 recipe 全程（含一次已增量的 cargo run）：1.90s / 0.28s。
    // 统一给 10s 下限，扛住冷启动与磁盘抖动。
    ("check-headline-selftest", 10),
    ("check-headline", 10),
    ("task-graph", 10),
    // 前端那张 100 项任务图：同一套静态自检，外加第一页的进度块比对。
    // 两道都已迁进 assay-gates（D155）：增量编译下 recipe 全程实测 0.4–1.0s，本轮第一次
    // `cargo run` 要链 assay-gates 会到 7.7s。10s 是冷启动下限，不是实测值，别下调。
    ("task-graph-web", 10),
    // 代理白名单与两个 Rust 适配器逐字对账 + 13 组自测样本，纯读文件；装了 node
    // 再加一次 `node --check`。实测 < 2s。
    ("check-proxy-parity", 10),
    // 只读 Justfile 与 ARCHITECTURE 的一节，纯集合比对（现在是 assay-gates 的两个子命令）。
    // 实测 < 0.2s；真正可能超时的是本轮第一次 `cargo run` 要编译 assay-gates，
    // 那一下与 check-arch / check-web-layers 共享同一个成品，谁先到谁付。
    ("check-gate-doc", 10),
    ("check-links-selftest", 10),
    ("check-links", 10),
    ("offline-selftest", 10),
    ("clean-out-selftest", 10),
    ("clean-out", 10),
    ("check-unsafe", 10),
    ("check-decisions-index", 10),
    // 纯静态扫描：一层目录依赖 / 一处 base 判定 / 一次 PNG 摘要比对 / 一组假输入。
    // 实测都在 1s 内（0.08–0.51s），统一给 10s 下限；og-check 要读整张 78KB PNG，给 15s。
    ("check-web-layers", 10),
    ("check-pr-target", 10),
    // 纯判断 + 16 组内存样本，不起 gh、不读网络；真跑只读模板一个文件。
    ("check-pr-body", 10),
    ("merge-guard-selftest", 10),
    // 纯判断 + 造 12 份内存快照，不起 gh、不起子进程
    ("check-main-selftest", 10),
    ("og-check", 15),
    // 1–10s 实测（× 3）。`check-doc-facts` 迁进 Rust：判据本体两侧同量级
    // （旧 shell 1.49–2.04s / 新二进制直调 1.35–1.70s，同一棵树各跑 3 轮，差在读 77 份
    // 文档 + 数一个 880KB 的包），但 recipe 走 `cargo run` 实测 1.4–4.9s——多出来的是
    // cargo 的 freshness 检查，不是判据。预算 15s 因此不动，留的正是这段编译检查余量。
    ("check-doc-facts", 15),
    ("check-arch", 15),
    ("check-web-platform", 10),
    ("check-doctest", 15),
    ("check-doctest-selftest", 15),
    ("check-cli-json", 10),
    ("check-cli-json-selftest", 10),
    ("wasm-offline-selftest", 15),
    // 首屏体积：只读 dist 里现成的文件做 gzip（wasm 5.6MB 一档），实测 0.2s；
    // 0.5s 是冷盘抖动，给它二十倍仍不到 5 秒的目标。
    ("web-budget", 10),
    // 41 条真实入口逐条点，实测 5.7s（含一次负向：站点缺 data.json）。
    ("verify-ui", 20),
    // 纯键盘全流程，每一步要等焦点落定，实测 13.4s；比 verify-ui 慢一倍是正常的。
    ("verify-ui-keys", 45),
    // 八视图 × 三档盒模型，实测 27.2s（1280 + 820 + 390 各一轮）。
    ("ui-geom", 90),
    ("ui-zoom", 50),
    // 十六次 axe 扫描（八视图 × 亮暗），实测 20.2s；与 ui-zoom 同一量级。
    ("ui-theme", 40),
    // 十六份 PDF（八视图 × 亮暗）+ 逐页灰度，实测 48s；分页/像素比 axe 贵，给三倍。
    ("ui-print", 150),
    ("verify-package-selftest", 20),
    ("check-readme", 20),
    ("check-readme-selftest", 30),
    ("check-mutants", 60),
    // > 10s 实测（× 3）
    ("verify-evidence", 90),
    // 这三项都要逐份读 500 个证据目录 / 1502 条清单，跟 verify-evidence 同一量级：
    // 实测 45.6–47.5s（2026-12-05，三次全量跑一致），原来给的 10s 一直在报警。
    ("verify-reports", 150),
    ("verify-bundle", 150),
    ("proofs", 150),
    ("gate-negative", 90),
    // 预算被 `lake build` 主导（冷缓存要把 Lean 那棵树整编一遍），迁进 assay-gates 后这一下不变：
    // 真树实测 14.3s（2026-12-13，`just check` 里的那次）、单独跑 31.8s（含 `cargo run` 那一下
    // 编译与半冷缓存）、--selftest 8.6s；180 继续算的是冷缓存那一次。
    ("check-rule-parity", 180),
    ("deny", 210),
    ("lint-docs", 60),
    ("fmt-check", 30),
    ("bundle", 60),
    // 没量到真实值（见上面注释）
    ("clippy", 300),
    ("clippy-wasm", 300),
    ("test", 300),
    // 前端纯函数目录覆盖率：要整轮重编 assay-web（含 llvm 插桩）再跑 568 条测试，
    // 本机热缓存约 30s、冷缓存到两分钟。它是 `test` 的同量级，不是亚秒门禁。
    ("web-coverage", 240),
];

/// 本工具的说明。python 侧就是模块 docstring（`print(__doc__)`），逐字搬来只改了三行
/// 自指的命令名与「本脚本」这个称呼——差异登记在 D154。
const DOC: &str = "\
逐项计时跑 `just check` 的各道门禁，打印耗时并对超预算的项报警。

为什么需要这个：门禁一变慢，人就会开始绕过它——先是「这次先不跑完整的」，
然后是「本地的门禁不用当真，CI 会跑」。而这种绕过在提交记录里看不出来。
所以时长必须是**每次跑都看得见的数字**，而不是某次 calibration 留下的传说。

做法：`just check` 不再用依赖语法（依赖语法没法逐项计时），改成把门禁清单
（Justfile 里的 `gates := \"...\"` 变量）作为参数交给本工具，由本工具挨个
`just <目标>` 跑并计时。清单仍然只有一份，就在 Justfile 里；
`scripts/gate-negative.sh` 与 `scripts/check-invariants.sh` 都从同一个变量读。

预算怎么来的：首次全量实测的耗时 × 3（向上取整到便于阅读的数）。
留三倍余量是因为门禁时长受机器冷热、增量/全量编译影响很大；
预算的作用是抓「数量级变化」，不是抓「慢了 10%」。

退出码：0 = 全部门禁通过（超预算只警告，不判红——慢不等于错）；
        其他 = 某道门禁的退出码（停在它那里，后续不再跑）。

用法：
  assay-gates gate-timing \"fmt-check clippy test\"         # 逐项计时
  assay-gates gate-timing --selftest                      # 负向自测
  assay-gates gate-timing --plan \"fmt-check test\"         # 只看清单与预算
";

/// 表里登记的原始值；`None` = 没登记。`budget_of` 与 `is_registered` 都读它，
/// 所以「`--plan` 说未登记却给出登记值」这种分叉在本模块里写不出来。
fn table_value(target: &str) -> Option<u32> {
    BUDGETS
        .iter()
        .find(|(name, _)| *name == target)
        .map(|(_, b)| *b)
}

fn budget_of(target: &str) -> u32 {
    table_value(target).unwrap_or(DEFAULT_BUDGET)
}

/// 有没有登记过。`--plan` 的那句「未登记，用默认值」和自测的缺预算点名都靠它。
fn is_registered(target: &str) -> bool {
    table_value(target).is_some()
}

/// 单项判定：先看这道门禁过没过，再说慢不慢。
///
/// 这句以前只答「慢不慢」，于是失败的门禁在日志里写成 `ok`，下一行才说「停在 X」。
/// 一行红字配一个 ok，读的人会把它当成绿的——门禁的输出把红写成绿，比没门禁更危险。
/// 顺序因此不能换：`rc != 0` 先返回。见 `docs/bugfix` 与 D154 的反向验证。
fn verdict(seconds: f64, budget: u32, rc: i32) -> &'static str {
    if rc != 0 {
        "fail"
    } else if seconds <= f64::from(budget) {
        "ok"
    } else {
        "超预算"
    }
}

/// `f"{seconds:7.1f}"`：定点一位、平局取偶（[`fixed_half_even`] 与 CPython 同一条舍入方向），
/// 再按宽度 7 补左。耗时列宽 7 是给三位数（`300.0`）留位的，改成 `{:<7}` 会让整张表错位。
fn fmt_secs(seconds: f64) -> String {
    py_rjust(&fixed_half_even(seconds, 1), 7)
}

fn render_row(
    index: usize,
    total: usize,
    target: &str,
    seconds: f64,
    budget: u32,
    rc: i32,
) -> String {
    format!(
        "[{}/{}] {}s / 预算 {}s  {}{}",
        py_rjust(&index.to_string(), 2),
        total,
        fmt_secs(seconds),
        py_rjust(&budget.to_string(), 4),
        py_ljust(verdict(seconds, budget, rc), 7),
        target,
    )
}

/// 一行记录：门禁名、耗时、预算、那道门禁的退出码。
type Row = (String, f64, u32, i32);

/// 超预算的项（慢不等于错，所以只挑 `rc == 0` 的）；run 与摘要共用这一个口径。
fn over_budget(rows: &[Row]) -> Vec<(String, f64, u32)> {
    rows.iter()
        .filter(|(_, s, b, rc)| *rc == 0 && *s > f64::from(*b))
        .map(|(t, s, b, _)| (t.clone(), *s, *b))
        .collect()
}

/// CI 摘要（GitHub Actions 会把它渲染到 job 页面）。
fn summary_markdown(rows: &[Row], elapsed: f64, budget: u32, failed: Option<&str>) -> String {
    let over = over_budget(rows);
    let mut lines: Vec<String> = vec![
        "### 门禁耗时".to_string(),
        String::new(),
        format!(
            "共 {} 项，总时长 **{}s**，预算 {}s（{}）。",
            rows.len(),
            fixed_half_even(elapsed, 1),
            budget,
            if f64::from(budget) < elapsed {
                "超预算"
            } else {
                "在预算内"
            }
        ),
        String::new(),
        "| # | 门禁 | 耗时 | 预算 | 判定 |".to_string(),
        "|---|---|---|---|---|".to_string(),
    ];
    for (i, (t, s, b, rc)) in rows.iter().enumerate() {
        lines.push(format!(
            "| {} | `{}` | {}s | {}s | {} |",
            i + 1,
            t,
            fixed_half_even(*s, 1),
            b,
            verdict(*s, *b, *rc)
        ));
    }
    if !over.is_empty() {
        let items: Vec<String> = over
            .iter()
            .map(|(t, s, b)| format!("`{}` {}s/{}s", t, fixed_half_even(*s, 1), b))
            .collect();
        lines.push(String::new());
        lines.push(format!("**超预算项：**{}", items.join("、")));
    }
    if let Some(t) = failed {
        lines.push(String::new());
        lines.push(format!("**停在 `{}`**，后续门禁未跑。", t));
    }
    lines.join("\n") + "\n"
}

/// 只在 CI 里写；本地跑不产生任何文件。
fn write_step_summary(text: &str) {
    let Some(dest) = std::env::var("GITHUB_STEP_SUMMARY")
        .ok()
        .filter(|s| !s.is_empty())
    else {
        return;
    };
    use std::io::Write;
    match std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(&dest)
    {
        Ok(mut fh) => {
            if let Err(err) = fh.write_all(text.as_bytes()) {
                eprintln!("  （写 CI 摘要失败：{err}）");
            }
        }
        Err(err) => eprintln!("  （写 CI 摘要失败：{err}）"),
    }
}

/// `f"{v:.1f}s"`：摘要与警告行用的短格式，比 `fmt_secs` 少一个宽度（表格列才需要补位）。
fn secs_1f(v: f64) -> String {
    fixed_half_even(v, 1) + "s"
}

fn run_gates(root: &Path, gates: &[String]) -> u8 {
    if gates.is_empty() {
        eprintln!("没有门禁可跑：check 清单为空。空清单上的「全部通过」是假绿。");
        return 2;
    }
    let total_budget: u32 = gates.iter().map(|g| budget_of(g)).sum();
    println!("门禁计时：{} 项，预算合计 {total_budget}s", gates.len());
    let mut rows: Vec<Row> = Vec::new();
    let started = std::time::Instant::now();
    let mut failed: Option<String> = None;
    let mut code: i32 = 0;
    for (i, gate) in gates.iter().enumerate() {
        let t0 = std::time::Instant::now();
        let Some(rc) = run_one(root, gate) else {
            return 2;
        };
        let spent = t0.elapsed().as_secs_f64();
        let b = budget_of(gate);
        rows.push((gate.clone(), spent, b, rc));
        println!("{}", render_row(i + 1, gates.len(), gate, spent, b, rc));
        if spent > f64::from(b) {
            eprintln!(
                "  ⚠ {gate} 用了 {}，超过预算 {b}s：要么这次机器慢，要么它真的变重了",
                secs_1f(spent)
            );
        }
        if rc != 0 {
            failed = Some(gate.clone());
            code = rc;
            break;
        }
    }
    let elapsed = started.elapsed().as_secs_f64();
    let over = over_budget(&rows);
    let tail = match &failed {
        Some(t) => format!("停在 {t}，后续未跑"),
        None => "全部通过".to_string(),
    };
    println!(
        "总时长 {} / 预算 {total_budget}s；{}/{} 项；{tail}",
        secs_1f(elapsed),
        rows.len(),
        gates.len()
    );
    if !over.is_empty() {
        let names: Vec<&str> = over.iter().map(|(t, _, _)| t.as_str()).collect();
        eprintln!(
            "超预算：{}（慢不判红，但要在 CI 摘要里看得见）",
            names.join("、")
        );
    }
    write_step_summary(&summary_markdown(
        &rows,
        elapsed,
        total_budget,
        failed.as_deref(),
    ));
    // python 是 `sys.exit(某道门禁的退出码)`，负数（被信号杀）按 CPython 的口径截成 u8。
    (code & 0xFF) as u8
}

/// 跑一道门禁。`None` = `just` 起不来（环境不对），调用方退 2。
///
/// python 在这里会抛 `FileNotFoundError` 退 1，与「门禁判红」共用一个非零码——
/// 而「没装 just」不是判据失败。差异登记在 D154。
fn run_one(root: &Path, gate: &str) -> Option<i32> {
    match Command::new("just").arg(gate).current_dir(root).status() {
        Ok(status) => Some(exit_code(&status)),
        Err(err) => {
            eprintln!("起不了 `just`：{err}（先装 just，或从仓库根跑）");
            None
        }
    }
}

/// 被信号杀掉时 python 的 `subprocess.call` 给负数，这里保持同一口径（`-9` 而非 `None`）。
/// 退出码本身两侧都是 8 bit 截断，见 `run_gates` 末尾。
fn exit_code(status: &std::process::ExitStatus) -> i32 {
    match status.code() {
        Some(c) => c,
        None => {
            #[cfg(unix)]
            {
                use std::os::unix::process::ExitStatusExt;
                status.signal().map_or(1, |s| -s)
            }
            #[cfg(not(unix))]
            {
                1
            }
        }
    }
}

/// 读 Justfile 里的门禁清单。
///
/// 与 `gate-negative.sh` / `check-invariants.sh` 读的是同一个变量：三张表
/// （清单 / 负向登记 / 预算）靠同一个来源才能逐项对得上。用默认预算顶住的项
/// 不算登记——`--selftest` 会把它们点出来，否则「预算是多少」就退回传说。
/// 解析规则本身不在本模块写第二份，复用 `gatedoc::gates_from`（同一形状的正则）。
fn gates_from_justfile(root: &Path) -> Vec<String> {
    match py_read_text(&root.join("Justfile")) {
        Ok(text) => gates_from(&text).unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

/// python 的 `expect(name, got, want)`：不等就追一条，文案里用 `repr` 把空串与引号显形。
fn expect(problems: &mut Vec<String>, name: &str, got: &str, want: &str) {
    if got != want {
        problems.push(format!(
            "{name}：期望 {}，实际 {}",
            py_repr(want),
            py_repr(got)
        ));
    }
}

/// 数字那一版不带引号，对齐 python 的 `{120!r}`。
fn expect_num(problems: &mut Vec<String>, name: &str, got: u32, want: u32) {
    if got != want {
        problems.push(format!("{name}：期望 {want}，实际 {got}"));
    }
}

/// `Justfile` 读不到与读到空清单是两件事：python 在前者抛 `FileNotFoundError` 退 1。
/// 这里分成两条文案，退出码仍与 python 侧相同（都是 1）——「没读到」写成「读到了 0 项」
/// 会把环境问题报成判据问题，而这条门禁自己就是判据。
fn selftest(root: &Path) -> u8 {
    let mut problems: Vec<String> = Vec::new();

    expect(
        &mut problems,
        "刚好等于预算算 ok",
        verdict(10.0, 10, 0),
        "ok",
    );
    expect(
        &mut problems,
        "超一点算超预算",
        verdict(10.4, 10, 0),
        "超预算",
    );
    expect(
        &mut problems,
        "失败的项判 fail",
        verdict(1.0, 10, 1),
        "fail",
    );
    expect(
        &mut problems,
        "失败且超预算也判 fail",
        verdict(99.0, 10, 1),
        "fail",
    );
    expect_num(
        &mut problems,
        "没登记的项有默认预算",
        budget_of("某个新门禁"),
        DEFAULT_BUDGET,
    );
    // python 那侧写的是 `BUDGET_S["test"]`，拿字面量查表——「登记值真的被用上」这件事
    // 本身在这条里测不出来（它恒过）。这是一处照搬不修：改掉它会让两侧的自测文案不可比，
    // 而真正的牙在下面那条「每一项都要有显式预算」上。
    expect_num(
        &mut problems,
        "登记过的项用登记值",
        budget_of("test"),
        table_value("test").unwrap_or(0),
    );

    // 三张表必须逐项相等：清单里每一道都要有显式预算。
    // 缺一条就是「预算回到了传说」，而预算恰恰是这门禁唯一要守的东西。
    if py_read_text(&root.join("Justfile")).is_err() {
        problems.push(format!("读不到 Justfile：{}/Justfile", root.display()));
    } else {
        let gates = gates_from_justfile(root);
        if gates.is_empty() {
            problems.push("Justfile 里读不到 gates 清单（或清单为空）".to_string());
        }
        let missing: Vec<&str> = gates
            .iter()
            .map(String::as_str)
            .filter(|g| !is_registered(g))
            .collect();
        if !missing.is_empty() {
            problems.push(format!(
                "这些门禁没有显式预算，只剩默认值：{}",
                missing.join("、")
            ));
        }
    }

    let rows: Vec<Row> = vec![
        ("fast".to_string(), 1.0, 10, 0),
        ("slow".to_string(), 99.0, 10, 0),
    ];
    let md = summary_markdown(&rows, 100.0, 20, None);
    if !md.contains("`slow`") || !md.contains("超预算项") {
        problems.push("摘要里没点名超预算的项".to_string());
    }
    if !md.contains("**50.0s**") && !md.contains("100.0s") {
        problems.push("摘要里没有总时长".to_string());
    }
    let md_fail = summary_markdown(&rows[..1], 1.0, 20, Some("slow"));
    if !md_fail.contains("停在 `slow`") {
        problems.push("摘要里没写停在哪一项".to_string());
    }
    let row = render_row(1, 2, "x", 3.0, 10, 0);
    if !row.contains("ok") || !row.contains('x') {
        problems.push(format!("单项行格式不对：{}", py_repr(&row)));
    }
    let red = render_row(2, 2, "x", 3.0, 10, 1);
    if !red.contains("fail") || red.contains(" ok ") {
        problems.push(format!("失败的门禁没在行内判红：{}", py_repr(&red)));
    }
    let md_red = summary_markdown(&[("x".to_string(), 3.0, 10, 1)], 3.0, 20, Some("x"));
    if !md_red.contains("| fail |") {
        problems.push(format!("失败的门禁在摘要里没判红：{}", py_repr(&md_red)));
    }

    if !problems.is_empty() {
        for p in &problems {
            eprintln!("✗ {p}");
        }
        return 1;
    }
    println!("gate-timing 自测通过：失败判红、超预算会报警、停了会点名、总时长进摘要");
    0
}

fn plan(gates: &[String]) -> u8 {
    let mut total: u32 = 0;
    for g in gates {
        let b = budget_of(g);
        total += b;
        println!(
            "  {} 预算 {}s{}",
            py_ljust(g, 28),
            py_rjust(&b.to_string(), 4),
            if is_registered(g) {
                ""
            } else {
                "（未登记，用默认值）"
            }
        );
    }
    println!("  合计 {total}s，共 {} 项", gates.len());
    0
}

/// `python3 scripts/gate-timing.py` 的 argv 口径：**没有选项解析器**。
/// 只有首 token 是 `--selftest` / `--plan` / `-h` / `--help` 时才当开关，
/// 其余一律是门禁名；`--plan --selftest` 里的 `--selftest` 就是一道叫这名字的门禁。
/// 这个反直觉的行为是判据本体（照搬不修），所以本模块不用 `main.rs::parse`。
pub(crate) fn cli(argv: &[String]) -> u8 {
    let root = std::env::current_dir().unwrap_or_else(|_| Path::new(".").to_path_buf());
    let Some(first) = argv.first().map(String::as_str) else {
        println!("{DOC}");
        return 2;
    };
    match first {
        "--selftest" => selftest(&root),
        "--plan" => plan(&split(&argv[1..])),
        "-h" | "--help" => {
            println!("{DOC}");
            0
        }
        _ => run_gates(&root, &split(argv)),
    }
}

/// 既接受 `"a b c"` 一个参数，也接受 `a b c` 多个参数。
fn split(args: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for a in args {
        out.extend(py_split(a).into_iter().map(str::to_string));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verdict_checks_pass_fail_before_slowness() {
        // 顺序是判据本体：先看过没过，再看慢不慢。写成先判慢会把失败的门禁印成 `ok`。
        assert_eq!(verdict(1.0, 10, 0), "ok");
        assert_eq!(verdict(10.0, 10, 0), "ok");
        assert_eq!(verdict(10.4, 10, 0), "超预算");
        assert_eq!(verdict(1.0, 10, 1), "fail");
        assert_eq!(verdict(99.0, 10, 1), "fail");
    }

    #[test]
    fn budget_lookup_falls_back_only_for_unregistered() {
        assert_eq!(budget_of("test"), 300);
        assert_eq!(budget_of("ui-geom"), 90);
        assert_eq!(budget_of("某个新门禁"), DEFAULT_BUDGET);
        assert!(is_registered("deny"));
        assert!(!is_registered("deny-not-here"));
        // budget_of 与 is_registered 必须读同一张表：一处登记一处没登记，`--plan`
        // 会打印「未登记」却给出登记值。
        for (name, b) in BUDGETS {
            assert!(is_registered(name), "{name} 在表里却没被认成已登记");
            assert_eq!(&budget_of(name), b, "{name} 两处读出不一样");
        }
    }

    #[test]
    fn row_columns_pad_to_the_recorded_widths() {
        // 与 python 侧 py-*.out 里真实那一行逐字对齐（宽度 7 / 4 / 7）。
        assert_eq!(
            render_row(1, 3, "a-ok", 0.04, 120, 0),
            "[ 1/3]     0.0s / 预算  120s  ok     a-ok"
        );
        assert_eq!(
            render_row(1, 2, "typos", 11.0, 10, 0),
            "[ 1/2]    11.0s / 预算   10s  超预算    typos"
        );
        assert_eq!(
            render_row(2, 3, "b-boom", 0.0, 120, 7),
            "[ 2/3]     0.0s / 预算  120s  fail   b-boom"
        );
        // 三位数耗时不补位（宽度 7 已经装下），但判定列仍补到 7 个**码点**。
        assert_eq!(
            render_row(12, 64, "clippy", 300.0, 300, 0),
            "[12/64]   300.0s / 预算  300s  ok     clippy"
        );
    }

    #[test]
    fn secs_use_ties_to_even_like_python() {
        // `{:.1f}` 在 CPython 里是十进制舍入 + 平局取偶，不是二进制最近舍入。
        assert_eq!(fmt_secs(0.25), "    0.2");
        assert_eq!(fmt_secs(0.75), "    0.8");
        assert_eq!(secs_1f(11.05), "11.1s");
        assert_eq!(secs_1f(11.04), "11.0s");
    }

    #[test]
    fn over_budget_skips_failed_gates() {
        let rows: Vec<Row> = vec![
            ("a".to_string(), 99.0, 10, 0),
            ("b".to_string(), 99.0, 10, 1),
            ("c".to_string(), 10.0, 10, 0),
        ];
        // 失败的那道不算超预算：它已经停了整条闸门，再报一次「慢」是噪声。
        // 恰好等于预算也不算（`>` 而不是 `>=`）。
        assert_eq!(over_budget(&rows).len(), 1);
        assert_eq!(over_budget(&rows)[0].0, "a");
    }

    #[test]
    fn summary_names_over_budget_and_the_stop_point() {
        let rows: Vec<Row> = vec![
            ("typos".to_string(), 11.0, 10, 0),
            ("b-boom".to_string(), 0.0, 120, 7),
        ];
        let md = summary_markdown(&rows, 11.1, 130, Some("b-boom"));
        let lines = md.lines().collect::<Vec<_>>();
        assert_eq!(lines[0], "### 门禁耗时");
        assert_eq!(
            lines[2],
            "共 2 项，总时长 **11.1s**，预算 130s（在预算内）。"
        );
        assert_eq!(lines[3], "");
        assert_eq!(lines[4], "| # | 门禁 | 耗时 | 预算 | 判定 |");
        assert_eq!(lines[6], "| 1 | `typos` | 11.0s | 10s | 超预算 |");
        assert_eq!(lines[7], "| 2 | `b-boom` | 0.0s | 120s | fail |");
        assert_eq!(lines[9], "**超预算项：**`typos` 11.0s/10s");
        assert_eq!(lines[11], "**停在 `b-boom`**，后续门禁未跑。");
        assert!(md.ends_with('\n'));
        // 总时长自己超预算时，那句括号要说超预算——否则摘要第一行就把红写成绿。
        let md_over = summary_markdown(&rows, 131.0, 130, None);
        assert!(md_over.contains("预算 130s（超预算）"), "{md_over}");
        assert!(!md_over.contains("停在"), "{md_over}");
    }

    #[test]
    fn plan_line_marks_unregistered_and_totals() {
        let gates: Vec<String> = ["typos", "nope"].iter().map(|s| s.to_string()).collect();
        assert!(is_registered("typos"));
        assert!(!is_registered("nope"));
        assert_eq!(budget_of("typos") + budget_of("nope"), 130);
        assert_eq!(
            format!(
                "  {} 预算 {}s{}",
                py_ljust("nope", 28),
                py_rjust(&DEFAULT_BUDGET.to_string(), 4),
                "（未登记，用默认值）"
            ),
            "  nope                         预算  120s（未登记，用默认值）"
        );
        assert_eq!(gates.len(), 2);
    }

    #[test]
    fn gates_list_is_read_from_the_same_variable() {
        let ok = "gates := \"a  b\tc\"\n";
        assert_eq!(gates_from(ok).unwrap().len(), 3);
        // 空清单读成「没有清单」：run 模式要的是那条「空清单上的全部通过是假绿」。
        assert_eq!(gates_from("gates := \"\"\n"), None);
        assert_eq!(gates_from("  gates := \"a\"\n"), None);
    }

    #[test]
    fn argv_splitting_accepts_one_string_or_many() {
        let one: Vec<String> = vec!["a b  c".to_string()];
        assert_eq!(split(&one), vec!["a", "b", "c"]);
        let many: Vec<String> = ["a", "b c"].iter().map(|s| s.to_string()).collect();
        assert_eq!(split(&many), vec!["a", "b", "c"]);
        let empty: Vec<String> = vec!["".to_string(), "   ".to_string()];
        assert!(split(&empty).is_empty());
    }

    #[test]
    fn empty_gate_list_is_not_a_green_run() {
        // 这一例真跑会去起 `just`，所以只验空清单那条退路：它必须退 2 且不打印任何计时行。
        let tmp = crate::TempDir::new("gate-timing-empty");
        assert_eq!(run_gates(&tmp.path, &[]), 2);
    }

    #[test]
    fn a_gate_that_cannot_be_run_never_reports_success() {
        // 环境不对不能让整条闸门看起来「过了」：无论是 `just` 起不来（退 2），
        // 还是那道配方真的红了（退它自己的码），都不得是 0。
        let tmp = crate::TempDir::new("gate-timing-nojust");
        let gates: Vec<String> = vec!["assay-gates-no-such-recipe".to_string()];
        assert_ne!(run_gates(&tmp.path, &gates), 0);
    }
}
