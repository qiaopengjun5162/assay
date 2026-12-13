//! Lean 4 证明生成。
//!
//! 只做一件事：把「某列空值恰好 N 条」写成内核可以穷举验证的定理。
//! 数据以二维列表嵌入模块，1 表示空值；改任何数字，`by decide` 都会报错。

use crate::matrix;

/// 单条结论：第 `col` 列空值恰好 `count` 条。
pub fn count_empty_theorem(dataset: usize, col: usize, count: usize) -> String {
    format!(
        "theorem empty_{dataset}_{col} : countEmpty rows_{dataset} {col} = {count} := by decide"
    )
}

/// 一个数据集的行定义块。`rate_percent` 只用于注释，方便人核对。
pub fn rows_block(
    name: &str,
    dataset: usize,
    rows: &[Vec<String>],
    ncols: usize,
    rate_percent: f64,
) -> String {
    let body: Vec<String> = rows
        .iter()
        .map(|r| {
            let bits: Vec<String> = matrix::empty_bits(r, ncols)
                .iter()
                .map(|b| b.to_string())
                .collect();
            format!("  [{}]", bits.join(", "))
        })
        .collect();
    format!(
        "-- {dataset}：{name} | 样例 {}x{ncols} | 空值率 {rate_percent:.1}%\ndef rows_{dataset} : List (List Nat) := [\n{}\n]",
        rows.len(),
        body.join(",\n")
    )
}

pub const COUNT_EMPTY_FN: &str = "/-- 某列空值条数 -/
def countEmpty (rs : List (List Nat)) (col : Nat) : Nat :=
  (rs.filter (fun r => r.getD col 0 == 1)).length";

/// 拼出完整模块：头注释 + 计数函数 + 数据块 + 定理。
pub fn module(blocks: &[String], theorems: &[String]) -> String {
    format!(
        "/-\n  自动生成 by assay\n  平台: 浙江省公共数据开放平台\n  说明: 1 = 空值；每行对应一条真实样例记录。改动任何数字，内核报错。\n-/\n\n{}\n\n{}\n\n{}\n",
        COUNT_EMPTY_FN,
        blocks.join("\n\n"),
        theorems.join("\n")
    )
}

/// 项目锁定的 Lean 工具链，编译时从仓库根 `lean-toolchain` 嵌入。
///
/// 为什么编译时嵌入而不是运行时读文件：Releases 里的压缩包只有一个 `assay`
/// 二进制，用户所在目录没有 `lean-toolchain`。elan 在运行目录找不到锁文件时，
/// 会转去安装自己的默认版本——实测卡在 v4.36 的安装锁上，只打印一行
/// `waiting for previous installation request to finish` 就长时间不动。
/// 把版本编进二进制，`prove` 在任何目录跑都对得齐仓库真正验证过的版本。
///
/// 代价：本 crate 依赖仓库根的 `lean-toolchain`，不能脱离仓库单独 `cargo package`。
/// assay 只通过 GitHub Releases 分发、不发布到 crates.io，这个取舍可接受。
pub const LOCKED_TOOLCHAIN_FILE: &str = include_str!("../../../lean-toolchain");

/// 去掉行尾换行后的工具链标识，例如 `leanprover/lean4:v4.27.0`。
pub fn locked_toolchain() -> &'static str {
    LOCKED_TOOLCHAIN_FILE.trim()
}

/// 决定要不要给 `lean` 注入 `ELAN_TOOLCHAIN`。
///
/// 用户已经显式指定时为 `None`，让用户的选择优先；否则返回项目锁定版本。
/// 抽成纯函数是为了单测不碰进程级环境变量——并行测试里改环境变量会互相干扰。
pub fn toolchain_override(current: Option<&std::ffi::OsStr>) -> Option<&'static str> {
    if current.is_some() {
        None
    } else {
        Some(locked_toolchain())
    }
}

/// 内核对一份证明的裁决。
///
/// 三种结果必须分开：`找不到 lean` 与 `内核拒绝` 是两回事——一个是环境没装好，
/// 一个是证明真错了。折成一个 bool 之后，前者会被打印成后者：复核的人会去改
/// 证明，而真正该做的是装 elan。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// 退出码 0：内核认可。
    Pass,
    /// 退出码非 0：内核报错，正文是 `lean` 的 stdout + stderr。
    Kernel(String),
    /// 起不来 `lean`：正文是操作系统的错误（通常是没装）。
    NoLean(String),
}

/// 一次 `lean` 运行的完整结果：裁决 + 标准输出。
///
/// stdout 要单独留着，因为 `#print axioms` 的报告打在那里——内核认不认看退出码，
/// 信任基有没有扩张只能读这份文字。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub verdict: Verdict,
    pub stdout: String,
}

/// 跑内核的唯一出口。
///
/// 抽成 trait 不是为了换实现，是为了让**门禁的判定**能在没装 lean 的机器上被测：
/// `check-proofs` 的目录模式要判「哪一片红 / 缺片 / 合并入口一致」，这些规则若只能
/// 在装了 elan 的 CI 里跑，本地就一条都验不了。
pub trait LeanRunner {
    /// 跑 `lean <path>`：常规校验，诊断里带真实文件名。
    fn check(&self, path: &std::path::Path) -> Verdict;

    /// 把 `source` 当模块从标准输入喂给内核，交回裁决与 stdout。
    ///
    /// 审计走这条路而不是「写临时文件再跑」：临时文件落进产物目录会变成孤儿
    /// （`verify-bundle` 会红），放系统临时目录又要管清理。`--stdin` 什么都不落。
    fn run_source(&self, source: &str) -> Run;
}

/// 真的起一次 `lean` 子进程。
pub struct RealLean;

impl LeanRunner for RealLean {
    fn check(&self, path: &std::path::Path) -> Verdict {
        match lean_command().arg(path).output() {
            Ok(o) if o.status.success() => Verdict::Pass,
            Ok(o) => Verdict::Kernel(join_output(&o)),
            Err(e) => Verdict::NoLean(e.to_string()),
        }
    }

    fn run_source(&self, source: &str) -> Run {
        use std::io::Write;
        let spawned = lean_command()
            .arg("--stdin")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn();
        let mut child = match spawned {
            Ok(c) => c,
            Err(e) => {
                return Run {
                    verdict: Verdict::NoLean(e.to_string()),
                    stdout: String::new(),
                }
            }
        };
        // 子进程可能在我们写完之前就退出（语法错），写失败不算门禁红：
        // 裁决照样看退出码与 stdout。
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(source.as_bytes());
        }
        match child.wait_with_output() {
            Ok(o) if o.status.success() => Run {
                verdict: Verdict::Pass,
                stdout: String::from_utf8_lossy(&o.stdout).to_string(),
            },
            Ok(o) => Run {
                verdict: Verdict::Kernel(join_output(&o)),
                stdout: String::from_utf8_lossy(&o.stdout).to_string(),
            },
            Err(e) => Run {
                verdict: Verdict::NoLean(e.to_string()),
                stdout: String::new(),
            },
        }
    }
}

/// 诊断正文：`lean` 的 stdout + stderr（`--stdin` 时诊断也在 stdout）。
fn join_output(o: &std::process::Output) -> String {
    let mut msg = String::from_utf8_lossy(&o.stdout).to_string();
    msg.push_str(&String::from_utf8_lossy(&o.stderr));
    msg
}

/// 允许出现在公理足迹里的名字。
///
/// 这三条是 Lean 标准库里不引入新信任的公理：命题外延、经典选择、商类型。
/// 其余一律拒——`Lean.ofReduceBool` / `Lean.trustCompiler`（`native_decide` 的产物）
/// 把判定外包给了编译器与原生代码，`sorryAx` 是没证完，自定义 `axiom` 是自己造的前提。
/// 它们都能让 `lean` 的退出码是 0（实测：含 `native_decide` 的证明退出码 0）。
pub const PERMITTED_AXIOMS: [&str; 3] = ["propext", "Classical.choice", "Quot.sound"];

/// 逐条审计的定理数上限。
///
/// 实测：合并入口 `web/TopProofs.lean` 有 10767 条定理，追加同样多的 `#print axioms` 会让
/// lean 以 `Stack overflow detected. Aborting.` 退出（退出码 134，中止前只写出 9715 行报告）。
/// 所以门禁只审计「跑内核的那一次」——单文件与每个分片（实测一份 23 条的分片 0.25s → 1.7s）；
/// 合并入口在目录模式里本来就不跑内核，靠 `proof::shards_cover_merged` 逐条比对传递。
pub const AXIOM_AUDIT_MAX_THEOREMS: usize = 256;

/// 追加到模块末尾的审计命令：每条定理问内核一次。
pub fn axiom_audit_appendix(names: &[String]) -> String {
    let mut out = String::new();
    for n in names {
        out.push_str("#print axioms ");
        out.push_str(n);
        out.push('\n');
    }
    out
}

/// 公理审计的裁决。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AxiomAudit {
    /// 每条定理都问到了，公理全在允许清单里。
    Clean { theorems: usize },
    /// 越界或读不出的条目，一行一条。
    Violations(Vec<String>),
}

/// 从内核的标准输出里读出每条定理的公理足迹并判。
///
/// 认两种行（v4.27.0 实测）：
/// `'t' does not depend on any axioms`
/// `'t' depends on axioms: [propext, Classical.choice]`
///
/// **读不到就是红**：输出格式变了、或定理名认错，都表现为「没读到某条定理」，
/// 这时判绿等于把没审过的证明当审过了。
pub fn audit_axioms(stdout: &str, names: &[String]) -> AxiomAudit {
    let mut reported: Vec<(&str, Vec<String>)> = Vec::new();
    for line in stdout.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix('\'') else {
            continue;
        };
        // 按 `'` + 空格切名字，不按第一个 `'`：实测定理名带撇号时内核输出
        // `'foo'' does not depend on any axioms`，按第一个 `'` 切会得到名字 `foo`、
        // 尾巴 `' does not…` 对不上，判成「读不到足迹」——方向安全，但是假红。
        // 标识符不含空格，所以 `' ` 只可能出现在名字与尾巴之间。
        let Some((name, tail)) = rest.split_once("' ") else {
            continue;
        };
        let tail = tail.trim();
        if tail == "does not depend on any axioms" {
            reported.push((name, Vec::new()));
        } else if let Some(list) = tail.strip_prefix("depends on axioms: [") {
            let list = list.strip_suffix(']').unwrap_or(list);
            let axioms = list
                .split(',')
                .map(|a| a.trim().to_string())
                .filter(|a| !a.is_empty())
                .collect();
            reported.push((name, axioms));
        }
    }

    let mut violations = Vec::new();
    for n in names {
        match reported.iter().find(|(name, _)| name == n) {
            None => violations.push(format!("{n}：内核没报出它的公理足迹（读不到就是没审过）")),
            Some((_, axioms)) => {
                for a in axioms {
                    if !PERMITTED_AXIOMS.contains(&a.as_str()) {
                        violations.push(format!("{n} 依赖 {a}，不在允许清单里"));
                    }
                }
            }
        }
    }
    if violations.is_empty() {
        AxiomAudit::Clean {
            theorems: names.len(),
        }
    } else {
        AxiomAudit::Violations(violations)
    }
}

/// 构造一个对齐项目版本的 `lean` 命令。
///
/// 只额外设置 `ELAN_TOOLCHAIN`；非 elan 安装的 lean 会忽略它，行为不变。
pub fn lean_command() -> std::process::Command {
    let mut cmd = std::process::Command::new("lean");
    let current = std::env::var_os("ELAN_TOOLCHAIN");
    if let Some(tc) = toolchain_override(current.as_deref()) {
        cmd.env("ELAN_TOOLCHAIN", tc);
    }
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theorem_shape_is_stable() {
        let t = count_empty_theorem(3, 7, 2);
        assert!(t.starts_with("theorem empty_3_7 :"));
        assert!(t.contains("rows_3 7 = 2"));
        assert!(t.ends_with(":= by decide"));
    }

    #[test]
    fn rows_block_encodes_empties() {
        let rows = vec![
            vec!["a".to_string(), "".to_string()],
            vec!["".to_string(), "b".to_string()],
        ];
        let b = rows_block("示例", 0, &rows, 2, 50.0);
        assert!(b.contains("[0, 1]"));
        assert!(b.contains("[1, 0]"));
        assert!(b.contains("空值率 50.0%"));
    }

    #[test]
    fn module_has_no_sorry() {
        let m = module(&["def rows_0 : List (List Nat) := []".into()], &[]);
        assert!(!m.contains("sorry"));
        assert!(m.contains("def countEmpty"));
    }

    #[test]
    fn locked_toolchain_is_well_formed() {
        let tc = locked_toolchain();
        assert!(
            tc.starts_with("leanprover/lean4:v"),
            "锁定的工具链格式不对: {tc:?}"
        );
        assert!(!tc.contains('\n'), "不应残留换行: {tc:?}");
    }

    #[test]
    fn explicit_env_wins_over_pin() {
        let own = std::ffi::OsStr::new("leanprover/lean4:v4.35.0");
        assert_eq!(toolchain_override(Some(own)), None);
    }

    #[test]
    fn missing_env_falls_back_to_pin() {
        assert_eq!(toolchain_override(None), Some(locked_toolchain()));
    }

    #[test]
    fn appendix_asks_the_kernel_once_per_theorem() {
        let names = vec!["empty_0_0".to_string(), "empty_0_1".to_string()];
        assert_eq!(
            axiom_audit_appendix(&names),
            "#print axioms empty_0_0\n#print axioms empty_0_1\n"
        );
    }

    #[test]
    fn audit_reads_both_report_shapes() {
        let names = vec!["t_clean".to_string(), "t_propext".to_string()];
        let out = concat!(
            "'t_clean' does not depend on any axioms\n",
            "'t_propext' depends on axioms: [propext, Classical.choice]\n"
        );
        assert_eq!(audit_axioms(out, &names), AxiomAudit::Clean { theorems: 2 });
    }

    #[test]
    fn audit_refuses_an_axiom_outside_the_list() {
        let names = vec!["t_native".to_string()];
        let out = "'t_native' depends on axioms: [Lean.ofReduceBool, Lean.trustCompiler]\n";
        match audit_axioms(out, &names) {
            AxiomAudit::Violations(v) => {
                assert_eq!(v.len(), 2, "两条越界公理各报一条：{v:?}");
                assert!(
                    v[0].contains("Lean.ofReduceBool"),
                    "要点名是哪条公理：{v:?}"
                );
            }
            other => panic!("越界公理必须红：{other:?}"),
        }
    }

    #[test]
    fn audit_refuses_a_theorem_it_never_read() {
        let names = vec!["t_a".to_string(), "t_b".to_string()];
        let out = "'t_a' does not depend on any axioms\n";
        match audit_axioms(out, &names) {
            AxiomAudit::Violations(v) => {
                assert_eq!(v.len(), 1);
                assert!(v[0].contains("t_b"), "要点名是哪条没读到：{v:?}");
            }
            other => panic!("读不到就是没审过，必须红：{other:?}"),
        }
    }

    #[test]
    fn audit_reads_a_name_that_ends_with_an_apostrophe() {
        // 实测：定理名带撇号时内核输出 `'foo'' does not depend on any axioms`。
        // 按第一个 `'` 切会得到名字 `foo`、尾巴对不上，判成「读不到足迹」。
        let names = vec!["foo'".to_string()];
        let out = "'foo'' does not depend on any axioms\n";
        assert_eq!(audit_axioms(out, &names), AxiomAudit::Clean { theorems: 1 });
    }

    #[test]
    fn an_apostrophe_name_outside_the_list_still_goes_red() {
        let names = vec!["foo'".to_string()];
        let out = "'foo'' depends on axioms: [Lean.ofReduceBool]\n";
        match audit_axioms(out, &names) {
            AxiomAudit::Violations(v) => {
                assert_eq!(v.len(), 1, "撇号名也要点名越界公理：{v:?}");
                assert!(
                    v[0].contains("Lean.ofReduceBool"),
                    "必须是因为越界公理而红，不是「读不到」：{v:?}"
                );
                assert!(v[0].contains("foo'"), "名字不能被切丢：{v:?}");
            }
            other => panic!("撇号名的越界公理必须红：{other:?}"),
        }
    }

    #[test]
    fn audit_ignores_unrelated_stdout_lines() {
        let names = vec!["t".to_string()];
        let out = concat!(
            "<stdin>:2:28: error: something\n",
            "'t' depends on axioms: [propext]\n",
            "some other info line\n"
        );
        assert_eq!(audit_axioms(out, &names), AxiomAudit::Clean { theorems: 1 });
    }
}
