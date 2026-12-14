//! 六道发布门禁的 CLI 侧：产物清单、证据、报告、证明、篡改自测。
//!
//! 判定逻辑都在 core 里（`bundle` / `evidence` / `single`）；这里只负责扫目录、
//! 打逐条结果、给退出码。**退出码就是门禁的语义**，所以每个函数都返回 i32 而不是
//! `Result`——`just check` 只看退出码，把失败折成 Err 再统一打印会丢掉「哪一条红」。

use assay_core::bundle;
use assay_core::lean::{
    audit_axioms, axiom_audit_appendix, AxiomAudit, LeanRunner, RealLean, Verdict,
    AXIOM_AUDIT_MAX_THEOREMS,
};
use assay_core::proof::theorem_names;
use std::path::Path;

/// CLI 输出的两种格式。
///
/// 之前 3 个函数都收 `json: bool`（Clean Code Ch.3.7 禁项）：
/// 调用点 `verify_evidence(..., true)` 里的 `true` 得翻定义才知道是 JSON 模式，
/// 且与旁边的 `same_bytes: bool` / `has_preview: bool` 这类数据 flag 同形，
/// 容易误读。换成 enum 后两条输出形态在签名上就能看见。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum OutputFormat {
    /// 人读的文本输出（默认）。
    Text,
    /// 一个 stdout 文档（`--json`），与 `check --json` 同一契约。
    Json,
}

impl OutputFormat {
    /// 从 clap 解析的 `--json` 开关构造。开关本身是布尔数据（用户提没提这个 flag），
    /// 不是模式开关，因此只在边界上跨一次类型。
    pub(crate) fn from_json_flag(json: bool) -> Self {
        if json {
            Self::Json
        } else {
            Self::Text
        }
    }
}

/// 产物自检：拿到别人给的一批产物，先回答「缺什么、能不能复核」。
///
/// 为什么要有这个命令：以前只能一个个子命令试——`verify-evidence` 缺文件报的是
/// 「哈希不符」，`report` 缺快照报的是「滞后天数为空」，`export` 缺 summary 直接 Err。
/// 三种报错都在很久之后出现，而且都不说「你少了哪个文件」。人拿到一个陌生目录，
/// 第一件事本该是「先看它完整不完整」。
///
/// 分两档：
/// - **缺件**（退出码 1）：没有它下游结论就是错的，必须补
/// - **提醒**（不影响退出码）：能跑但结论会变弱（缺快照 → 时效性全空；缺 platform
///   → 报告头写「未标注平台」；证明来自实时抓取 → 不是针对快照的证明）
///
/// 不做的事：不猜「这应该是哪一批数据」，不替人决定能不能用。
pub(crate) fn doctor(out: &str) -> i32 {
    let root = Path::new(out);
    if !root.is_dir() {
        println!("FAIL {out} 不是目录（--out 指错了？）");
        return 1;
    }

    let mut missing: Vec<String> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    let mut oks: Vec<String> = Vec::new();

    // ---- 必需件 ----
    // 每个都写清「没有它会怎样」，否则「缺文件」只是一个待办，不是风险。
    for (name, why) in [
        ("items.jsonl", "体检结果本体，后面所有产物都从它算"),
        ("summary.json", "聚合指标，页面与报告的数字来源"),
        (
            "run.json",
            "这批产物是哪次跑批、哪个平台——没有它日期与平台只能猜",
        ),
    ] {
        if root.join(name).is_file() {
            oks.push(format!("{name} 在"));
        } else {
            missing.push(format!("缺 {name}：{why}"));
        }
    }

    // ---- 条目数自洽 ----
    if root.join("items.jsonl").is_file() && root.join("summary.json").is_file() {
        let rows = std::fs::read_to_string(root.join("items.jsonl"))
            .map(|s| s.lines().filter(|l| !l.trim().is_empty()).count())
            .unwrap_or(0);
        let audited = std::fs::read_to_string(root.join("summary.json"))
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .and_then(|v| v["audited"].as_u64());
        match audited {
            Some(a) if a == rows as u64 => {
                oks.push(format!("条目数自洽：{rows} 行 = summary.audited"))
            }
            Some(a) => missing.push(format!(
                "items.jsonl {rows} 行，但 summary.audited={a}：summary 是上一轮算的，数字对不上"
            )),
            None => notes.push("summary.json 没有 audited 字段：老格式，页面会显示 0".to_string()),
        }
    }

    // ---- 版本 ----
    if root.join("run.json").is_file() {
        let run = std::fs::read_to_string(root.join("run.json"))
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok());
        match run.as_ref().and_then(|v| v["schema"].as_str()) {
            Some("assay-run/v1") => oks.push("产物格式 assay-run/v1".to_string()),
            Some(other) => notes.push(format!(
                "产物格式 `{other}`：本程序只认 `assay-run/v1`，字段含义可能已变"
            )),
            None => notes.push("run.json 没有 schema 字段：老产物（本程序仍按 v1 读）".to_string()),
        }
        if run
            .as_ref()
            .and_then(|v| v["platform"].as_str())
            .is_none_or(str::is_empty)
        {
            notes.push("run.json 没有 platform：报告头会写成「未标注平台」".to_string());
        }
        if run
            .as_ref()
            .and_then(|v| v["capturedAt"].as_str())
            .is_none()
        {
            notes.push("run.json 没有 capturedAt：产物日期无从查证".to_string());
        }

        // ---- 工具链（D109）----
        // 「这些字节是哪版编译器编的」以前没有任何地方能回答。老产物没这一栏
        // 不算错，但要说出来：缺它就等于复核时少了一环。
        match run
            .as_ref()
            .and_then(|v| v.get("engine"))
            .and_then(|e| e.get("toolchain"))
        {
            Some(t) => {
                let (t_oks, mut t_notes) = toolchain_lines(t);
                oks.extend(t_oks);
                notes.append(&mut t_notes);
            }
            None => notes.push(
                "run.json 没有 engine.toolchain：老产物，这份字节由哪版编译器编出来无从查证"
                    .to_string(),
            ),
        }
    }

    // ---- 可选件：缺了不算错，但要说清结论会弱在哪 ----
    if !root.join("catalog_snapshot.json").is_file() {
        notes.push("缺 catalog_snapshot.json：滞后天数与逾期标注全空（时效性不可算）".to_string());
    }
    if root.join("proofs.json").is_file() {
        let proofs = std::fs::read_to_string(root.join("proofs.json"))
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok());
        if let Some(list) = proofs.as_ref().and_then(|v| v.as_array()) {
            let live = list
                .iter()
                .filter(|p| p["source"].as_str().is_some_and(|s| s != "snapshot"))
                .count();
            if live > 0 {
                notes.push(format!(
                    "有 {live} 条证明的来源不是快照：证明的是「重抓的那份」，不是证据包里那份"
                ));
            } else {
                oks.push(format!("{} 条证明全部针对快照", list.len()));
            }
        } else {
            notes.push("proofs.json 读不出数组：证明索引格式不认识".to_string());
        }
        if !root.join("TopProofs.lean").is_file() {
            notes.push("有 proofs.json 却没有 TopProofs.lean：内核这一步没法重跑".to_string());
        }
        // 全量账：说不出「剩下那些为什么没证」，材料里的「N 个可证」就会被读成挑着证。
        match root.join("proofs_skipped.json").is_file() {
            false => notes.push(
                "缺 proofs_skipped.json：说不出没进证明的那些为什么没进（T030 之前的产物）"
                    .to_string(),
            ),
            true => {
                let book = std::fs::read_to_string(root.join("proofs_skipped.json"))
                    .ok()
                    .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok());
                match book {
                    None => notes.push("proofs_skipped.json 读不出 JSON：跳过账本坏了".to_string()),
                    Some(v) if v["balanced"] == serde_json::json!(false) => notes.push(
                        "proofs_skipped.json 自己写着账不平：有数据集既没证也没记理由".to_string(),
                    ),
                    Some(v) => oks.push(format!(
                        "全量账平：全量 {} = 没给样例 {} + 纳入 {} + 截断 {}",
                        v["audited"], v["noSample"], v["selected"], v["notSelected"]
                    )),
                }
            }
        }
    } else {
        notes.push(
            "没有 proofs.json：这批产物没有机器证明（不是错误，但别在材料里写「有证明」）"
                .to_string(),
        );
    }

    // ---- 证据：有索引就真验一遍，别只看文件在不在 ----
    if root.join("evidence.json").is_file() {
        match assay_core::evidence::verify_index(
            &root.join("evidence.json"),
            &root.join("evidence"),
        ) {
            Ok(r) if r.passed() && r.listed > 0 => {
                oks.push(format!("证据 {}/{} 份一致", r.matched, r.listed))
            }
            Ok(r) if r.listed == 0 => {
                missing.push("evidence.json 里一条证据都没有：空索引不能算「验过」".to_string())
            }
            Ok(r) => missing.push(format!(
                "证据只有 {} / {} 份一致：{} 份缺文件或哈希不符",
                r.matched,
                r.listed,
                r.listed - r.matched
            )),
            Err(e) => missing.push(format!("证据复核不了：{e}")),
        }
    } else {
        notes.push("没有 evidence.json：不能现场重算哈希（没有封条可验）".to_string());
    }

    // ---- 输出 ----
    println!("自检 {}", root.display());
    for s in &oks {
        println!("  OK   {s}");
    }
    for s in &notes {
        println!("  注意 {s}");
    }
    for s in &missing {
        println!("  FAIL {s}");
    }
    if missing.is_empty() {
        println!(
            "== 必需件齐全（{} 项提醒）。下一步：assay verify-evidence {out}/evidence.json {out}/evidence",
            notes.len()
        );
        0
    } else {
        println!("== 缺 {} 件：补不齐就别说「这批产物能复核」", missing.len());
        1
    }
}

/// 产物清单：扫描 → 建清单 → 写文件。
///
/// 空目录算失败。「一个产物都没扫到」与「产物确实全删了」在退出码上必须能分开，
/// 否则清单被清空也算通过——那是这个门禁最容易被绕过的方式。
pub(crate) fn bundle_manifest(root: &str, dest: Option<&str>) -> i32 {
    let root = Path::new(root);
    let entries = match scan_bundle(root) {
        Ok(e) => e,
        Err(e) => {
            println!("FAIL 扫不了 {}：{e}", root.display());
            return 1;
        }
    };
    if entries.is_empty() {
        println!("FAIL {} 里没扫到任何产物", root.display());
        return 1;
    }
    let manifest = bundle::build(entries);
    let dest = dest
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| root.join(bundle::FILE));
    let text = match serde_json::to_string_pretty(&manifest) {
        Ok(t) => t + "\n",
        Err(e) => {
            println!("FAIL 清单序列化失败：{e}");
            return 1;
        }
    };
    if let Err(e) = std::fs::write(&dest, text) {
        println!("FAIL 写不了 {}：{e}", dest.display());
        return 1;
    }
    println!(
        "已写出 {}（{} 项，聚合哈希 {}）",
        dest.display(),
        manifest.entries.len(),
        &manifest.digest[..12.min(manifest.digest.len())]
    );
    0
}

/// 产物清单校验：双向闭包 + 清单自洽。
///
/// 失败逐条打，通过只打一行——500 份产物全 OK 的日志会淹掉真正的失败。
pub(crate) fn verify_bundle(root: &str) -> i32 {
    let root = Path::new(root);
    let path = root.join(bundle::FILE);
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) => {
            println!("FAIL 读不了 {}：{e}", path.display());
            println!("     先跑 `just bundle` 生成清单");
            return 1;
        }
    };
    let manifest: bundle::Manifest = match serde_json::from_str(&text) {
        Ok(m) => m,
        Err(e) => {
            println!("FAIL 清单解析失败（{}）：{e}", path.display());
            return 1;
        }
    };
    let actual = match scan_bundle(root) {
        Ok(a) => a,
        Err(e) => {
            println!("FAIL 扫不了 {}：{e}", root.display());
            return 1;
        }
    };
    let c = bundle::check(&manifest, &actual);
    for p in &c.missing {
        println!("   FAIL 缺失：{p}");
    }
    for p in &c.extra {
        println!("   FAIL 孤儿（清单里没有）：{p}");
    }
    for p in &c.mismatched {
        println!("   FAIL 内容与清单不符：{p}");
    }
    for p in &c.duplicated {
        println!("   FAIL 清单里重复登记：{p}");
    }
    println!("== {}", c.summary());
    i32::from(!c.clean())
}

/// 扫描产物根目录，得到「路径 + 哈希 + 字节数」。
///
/// 只收这几类：`data.json`、`TopProofs.lean`、`evidence/**`、`reports/**`，外加可安装用到的
/// `app.webmanifest` 与两张图标。
/// 其余前端静态资源（favicon、og.png）不进清单——换张图会在 diff 里明摆着，
/// 收进来只会让每次改图都动一次整仓哈希，把「这批产物变没变」这个信号淹掉。
/// 清单三件是例外：它们靠**路径**被 `index.html` 的 `<link rel="manifest">` 引着，
/// 缺一张或清单写坏不是「换了张图」，而是装上桌面后没图标、子路径下点开 404，
/// 页面上看不出一点异样。`manifest.json` 自己也不收：清单不能包含自己，否则哈希不收敛。
fn scan_bundle(root: &Path) -> Result<Vec<bundle::Entry>, String> {
    let mut out = Vec::new();
    for name in [
        "data.json",
        "TopProofs.lean",
        "app.webmanifest",
        "icon-192.png",
        "icon-512.png",
    ] {
        let p = root.join(name);
        if p.is_file() {
            push_entry(root, &p, &mut out)?;
        }
    }
    for dir in ["evidence", "reports"] {
        collect_dir(root, &root.join(dir), &mut out)?;
    }
    Ok(out)
}

fn collect_dir(root: &Path, dir: &Path, out: &mut Vec<bundle::Entry>) -> Result<(), String> {
    let rd = match std::fs::read_dir(dir) {
        Ok(rd) => rd,
        // 目录不存在按「没有产物」处理：小样本跑批时本来就不会有报告目录。
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("{}：{e}", dir.display())),
    };
    for item in rd {
        let p = item.map_err(|e| format!("{}：{e}", dir.display()))?.path();
        if p.is_dir() {
            collect_dir(root, &p, out)?;
        } else if p.is_file() {
            push_entry(root, &p, out)?;
        }
    }
    Ok(())
}

fn push_entry(root: &Path, path: &Path, out: &mut Vec<bundle::Entry>) -> Result<(), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}：{e}", path.display()))?;
    let rel = path
        .strip_prefix(root)
        .map_err(|e| format!("{}：{e}", path.display()))?;
    let rel = rel.to_string_lossy();
    out.push(bundle::entry(&rel, &bytes));
    Ok(())
}

/// JSON 文档的唯一构造点。抽出来是为了能单测：否则「`--json` 的字段齐不齐」
/// 只能靠人眼看终端输出，而这类契约最爱在重构里悄悄少一个字段。
///
/// `ok` 直接取 `report.passed()`，不在这里另算一遍——两份判定迟早会分叉。
fn evidence_json(
    index: &str,
    evidence_dir: &str,
    report: Option<&assay_core::evidence::CheckReport>,
    error: Option<&str>,
) -> serde_json::Value {
    let listed = report.map_or(0, |r| r.listed);
    let matched = report.map_or(0, |r| r.matched);
    let items: Vec<serde_json::Value> = report
        .map(|r| {
            r.checks
                .iter()
                .map(|c| serde_json::json!({"name": c.name, "mismatched": c.mismatched}))
                .collect()
        })
        .unwrap_or_default();
    let bad = report.map_or(0, |r| r.checks.iter().filter(|c| c.mismatched).count());
    let mut doc = serde_json::json!({
        "command": "verify-evidence",
        "index": index,
        "evidenceDir": evidence_dir,
        "listed": listed,
        "matched": matched,
        "bad": bad,
        "ok": report.is_some_and(assay_core::evidence::CheckReport::passed),
        "items": items,
    });
    if let Some(why) = error {
        doc["error"] = serde_json::json!(why);
    }
    doc
}

/// 证据复核：逻辑在 `evidence::verify_index`，这里只打结果与给退出码。
/// 索引里一条都没识别出来也算失败——空跑不能当通过。
///
/// [`OutputFormat::Json`] 时只往 stdout 写**一个**文档（与 `check --json` 同一契约），
/// 逐条结果全在里面；退出码两种模式完全一致，脚本不必为了读结论去解析文本。
pub(crate) fn verify_evidence(index: &str, evidence_dir: &str, fmt: OutputFormat) -> i32 {
    let report = match assay_core::evidence::verify_index(
        std::path::Path::new(index),
        std::path::Path::new(evidence_dir),
    ) {
        Ok(r) => r,
        Err(e) => {
            if fmt == OutputFormat::Json {
                println!(
                    "{}",
                    evidence_json(index, evidence_dir, None, Some(&e.to_string()))
                );
            } else {
                println!("FAIL 复核不了 {index}：{e}");
            }
            return 1;
        }
    };

    if fmt == OutputFormat::Json {
        println!(
            "{}",
            evidence_json(index, evidence_dir, Some(&report), None)
        );
        return i32::from(!report.passed());
    }

    for c in &report.checks {
        if c.mismatched {
            match &c.reason {
                Some(why) => println!("   FAIL {} {why}", c.name),
                // 老索引能走到这里说明结论来自别处（比如整批读不成记录）；
                // 不编一个理由，照旧说「不一致」。
                None => println!("   FAIL {} 不一致", c.name),
            }
        } else {
            println!("   OK   {}", c.name);
        }
    }
    println!("== {} / {} 份一致", report.matched, report.listed);
    i32::from(!report.passed())
}

/// 报告复核的 JSON 文档。键与 `verify-evidence` 对齐（`listed/matched/bad/ok/items`），
/// 让脚本用同一套字段读两种复核的结论；`command` 区分是哪一个。
fn reports_json(
    index: &str,
    reports_dir: &str,
    checks: &[assay_core::single::ReportCheck],
    error: Option<&str>,
) -> serde_json::Value {
    let bad = checks.iter().filter(|c| c.problem.is_some()).count();
    let items: Vec<serde_json::Value> = checks
        .iter()
        .map(|c| serde_json::json!({"name": c.name, "problem": c.problem}))
        .collect();
    let mut doc = serde_json::json!({
        "command": "verify-reports",
        "index": index,
        "reportsDir": reports_dir,
        "listed": checks.len(),
        "matched": checks.len() - bad,
        "bad": bad,
        // 与文本模式同一条判定：一份都没复核 = 没通过（空跑不能当通过）。
        "ok": !checks.is_empty() && bad == 0,
        "items": items,
    });
    if let Some(why) = error {
        doc["error"] = serde_json::json!(why);
    }
    doc
}

/// 报告复核：逻辑在 `single::verify_reports`，这里只打结果与给退出码。
///
/// 成功的**不逐条打**——500 份全 OK 的日志会淹掉真正的失败。
/// 失败逐条打，带具体是哪个哈希对不上。一份都没复核也算失败：空跑不能当通过。
///
/// `json` 时只往 stdout 写**一个**文档，退出码与文本模式完全一致（T027）。
pub(crate) fn verify_reports(
    index: &str,
    reports_dir: &str,
    evidence_dir: &str,
    json: bool,
) -> i32 {
    let checks = match assay_core::single::verify_reports(
        std::path::Path::new(index),
        std::path::Path::new(reports_dir),
        std::path::Path::new(evidence_dir),
    ) {
        Ok(c) => c,
        Err(e) => {
            if json {
                println!(
                    "{}",
                    reports_json(index, reports_dir, &[], Some(&e.to_string()))
                );
            } else {
                println!("FAIL 复核不了 {index}：{e}");
            }
            return 1;
        }
    };
    if json {
        println!("{}", reports_json(index, reports_dir, &checks, None));
        return i32::from(checks.is_empty() || checks.iter().any(|c| c.problem.is_some()));
    }
    if checks.is_empty() {
        println!("FAIL 一份报告都没复核：{index} 里没有带证据的数据集？");
        return 1;
    }
    let mut bad = 0usize;
    for c in &checks {
        if let Some(p) = &c.problem {
            println!("   FAIL {}：{p}", c.name);
            bad += 1;
        }
    }
    println!("== {} / {} 份一致", checks.len() - bad, checks.len());
    i32::from(bad > 0)
}

/// 证明门禁：等价于原 ci/check_proofs.sh，但用 Rust 实现。
/// 规则：拒绝 sorry/admit/native_decide；只有 lean 退出码 0 才算 PASS；
/// **并且**每条定理的公理足迹都只能在 `propext` / `Classical.choice` / `Quot.sound` 之内。
///
/// 为什么要有第三条：退出码 0 只说明「内核认了」，不说明「信任基没被扩张」。
/// 实测含 `native_decide` 的证明退出码就是 0——判定被外包给了编译器，
/// `Lean.ofReduceBool` / `Lean.trustCompiler` 进了公理足迹，而门禁看不见。
/// 自定义 `axiom` 同理：自己造的前提，内核照单全收。
///
/// 传文件就查那一份；传**目录**就按 `proofs/index.json` 逐片查并汇总（T023）。
/// 为什么要支持目录：`prove` 现在按数据集分片输出，接口却仍只收单文件，等于逼
/// 使用者自己拼回合并入口——产物和接口对不上，就会有人拿合并文件当「全部证据」，
/// 跳过逐片复核这一步。
pub(crate) fn check_proofs(targets: &[String]) -> i32 {
    let mut fail = 0;
    for t in targets {
        if Path::new(t).is_dir() {
            fail |= check_proof_dir(Path::new(t));
        } else if !check_one(Path::new(t)) {
            fail = 1;
        }
    }
    fail
}

/// 「假证明」的判定：把文本切成词，逐个比 `sorry` / `admit` / `native_decide`。
///
/// 不用子串匹配：`nosorry` 这种标识符、注释里的英文句子都会被误杀。
///
/// `native_decide` 在文本层就拒，是因为它一定会在公理足迹里留下
/// `Lean.ofReduceBool` / `Lean.trustCompiler`——先拒掉省一次内核。
/// 它与 [`audit_axioms`] 不是同一判据的两份实现：文本层只认得这三个词，
/// 自定义 `axiom`、`@[implemented_by]` 这类写法文本层认不出来，只有审计能抓。
fn forbidden_proof_word(text: &str) -> bool {
    text.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .any(|w| matches!(w, "sorry" | "admit" | "native_decide"))
}

/// 跑内核之前就该拒的两种情况，单文件与目录模式共用一份口径。
///
/// 零条定理：空集合上的门禁通过是最典型的假绿（`plan_shards` 拒空清单是同一条理由）。
/// 超上限：实测给 9715 条定理逐条追加 `#print axioms` 会让 lean 以
/// `Stack overflow detected. Aborting.` 退出（退出码 134），所以合并入口不能这样审——
/// 传产物目录走分片模式，每片都审，合并入口靠 `shards_cover_merged` 逐条比对传递。
fn audit_refusal(names: &[String]) -> Option<String> {
    if names.is_empty() {
        return Some("一条定理都没有：零集合上的门禁通过是假绿".to_string());
    }
    if names.len() > AXIOM_AUDIT_MAX_THEOREMS {
        return Some(format!(
            "{} 条定理，超过逐条审计上限 {AXIOM_AUDIT_MAX_THEOREMS}\
             （实测给合并入口的 10767 条逐条审计会让 lean 栈溢出）：传产物目录走分片模式，\
             每片都审，合并入口靠定理集合比对传递",
            names.len()
        ));
    }
    None
}

fn print_capped(msg: &str) {
    for line in msg.lines().take(20) {
        println!("{line}");
    }
}

fn check_one(path: &Path) -> bool {
    check_one_with(path, &RealLean)
}

/// 单文件模式的判定本体。`runner` 是给单测留的：`sorry` 拒收之后不该再问内核，
/// 这条短路径只能用假内核验。
///
/// 校验与审计是**同一次**内核运行：把模块原文加上 `#print axioms` 一起从标准输入
/// 喂进去，退出码判「内核认不认」，stdout 判「信任基有没有被扩张」。
/// 跑两次进程既让耗时翻倍，也多一份「两次看到的不是同一份模块」的风险。
fn check_one_with(path: &Path, runner: &dyn LeanRunner) -> bool {
    println!("== {}", path.display());
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(_) => {
            println!("   FAIL 文件不存在");
            return false;
        }
    };
    if forbidden_proof_word(&text) {
        println!("   FAIL 含 sorry/admit/native_decide，拒绝接受");
        return false;
    }
    let names = theorem_names(&text);
    if let Some(why) = audit_refusal(&names) {
        println!("   FAIL {why}");
        return false;
    }
    let source = format!("{text}\n{}", axiom_audit_appendix(&names));
    let run = runner.run_source(&source);
    match run.verdict {
        Verdict::Pass => match audit_axioms(&run.stdout, &names) {
            AxiomAudit::Clean { theorems } => {
                println!("   PASS 内核校验通过");
                println!("   PASS 公理足迹干净（{theorems} 条定理）");
                true
            }
            AxiomAudit::Violations(v) => {
                println!("   FAIL 公理足迹越界:");
                print_capped(&v.join("\n"));
                false
            }
        },
        Verdict::Kernel(msg) => {
            println!("   FAIL 内核拒绝:");
            print_capped(&msg);
            false
        }
        Verdict::NoLean(e) => {
            println!("   FAIL 找不到 lean 可执行文件（{e}）：先装 elan/lean4，不是证明错了");
            false
        }
    }
}

/// 一份分片在清单里的登记。
struct ShardRef {
    /// 相对产物根，如 `proofs/abc.lean`
    rel: String,
    theorems: usize,
}

/// 从清单读出来的「该查什么」。
struct ShardPlan {
    /// 产物根（`TopProofs.lean` 与 `proofs/` 所在的那一层）
    root: std::path::PathBuf,
    shards: Vec<ShardRef>,
    /// 读清单时就发现的问题（缺文件、孤儿）。交给调用方决定怎么打。
    problems: Vec<String>,
}

/// 只读磁盘、不跑内核的那一半：找清单、认版本、点缺片、点孤儿。
///
/// 与「跑 lean」分开，是为了让这部分能在没装 lean 的机器上被测试——
/// 「缺一片即红」这条规则如果只能在装了 elan 的 CI 里验，就等于没验。
fn plan_shards(dir: &Path) -> Result<ShardPlan, String> {
    // 两种传法都认：产物目录（里面有 `proofs/index.json`），或直接传 `proofs`。
    let (root, index_path) = if dir.join(assay_core::proof::INDEX_FILE).is_file() {
        (dir.to_path_buf(), dir.join(assay_core::proof::INDEX_FILE))
    } else if dir.join("index.json").is_file() {
        let root = dir
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| dir.to_path_buf());
        (root, dir.join("index.json"))
    } else {
        return Err(format!(
            "没找到 {}：分片清单是 `assay prove` 写的，先跑一遍",
            dir.join(assay_core::proof::INDEX_FILE).display()
        ));
    };

    let raw =
        std::fs::read(&index_path).map_err(|e| format!("读不了 {}：{e}", index_path.display()))?;
    let v: serde_json::Value = serde_json::from_slice(&raw)
        .map_err(|e| format!("{} 不是合法 JSON：{e}", index_path.display()))?;
    let schema = v["schema"].as_str().unwrap_or("");
    if schema != assay_core::proof::INDEX_SCHEMA {
        return Err(format!(
            "分片清单版本 `{schema}` 认不得（本程序只认 `{}`）：\
             产物可能来自更新的版本，别用旧程序放行",
            assay_core::proof::INDEX_SCHEMA
        ));
    }
    let entries = v["shards"]
        .as_array()
        .ok_or_else(|| "分片清单里没有 shards 数组".to_string())?;
    if entries.is_empty() {
        // 空清单当通过就是「0 条定理 PASS」的假绿：证明门禁在零集合上通过。
        return Err("分片清单里一份都没登记：空集合不能当通过".to_string());
    }

    let mut shards = Vec::new();
    let mut problems = Vec::new();
    for s in entries {
        let rel = s["file"].as_str().unwrap_or("");
        if rel.is_empty() {
            problems.push("清单里有一条没写 file 字段".to_string());
            continue;
        }
        if !root.join(rel).is_file() {
            problems.push(format!("清单登记了 {rel}，磁盘上没有"));
        }
        shards.push(ShardRef {
            rel: rel.to_string(),
            theorems: s["theorems"].as_u64().unwrap_or(0) as usize,
        });
    }

    // 孤儿：磁盘上有、清单里没登记。上一批残留最容易这样留下来，
    // 而且比缺片更危险——它看着「多证了几个数据集」。
    let shard_dir = root.join(assay_core::proof::SHARDS_DIR);
    if let Ok(rd) = std::fs::read_dir(&shard_dir) {
        let mut extras: Vec<String> = Vec::new();
        for item in rd.flatten() {
            let p = item.path();
            if p.extension().and_then(|x| x.to_str()) != Some("lean") {
                continue;
            }
            let rel = p
                .strip_prefix(&root)
                .map(|r| r.to_string_lossy().replace('\\', "/"))
                .unwrap_or_else(|_| p.to_string_lossy().to_string());
            if !shards.iter().any(|s| s.rel == rel) {
                extras.push(rel);
            }
        }
        extras.sort();
        for rel in extras {
            problems.push(format!("{rel} 没在清单里登记（上一批残留？）"));
        }
    }

    Ok(ShardPlan {
        root,
        shards,
        problems,
    })
}

fn check_proof_dir(dir: &Path) -> i32 {
    check_proof_dir_with(dir, &RealLean)
}

/// 目录模式的判定本体。
///
/// `runner` 存在的理由不是「以后换实现」，而是这个函数原来**一条测试都没有**：
/// 它要起 lean，而本地/单测里都没有装；`just proofs` 又只传 `fixtures/expected.lean`
/// 这一个文件，所以「一片红算不算整体失败」「缺片时会不会照样说合并入口一致」
/// 全仓只有人工跑 `assay check-proofs <产物目录>` 时才会被看见。
fn check_proof_dir_with(dir: &Path, runner: &dyn LeanRunner) -> i32 {
    println!("== {}（证明分片）", dir.display());
    let plan = match plan_shards(dir) {
        Ok(p) => p,
        Err(why) => {
            println!("   FAIL {why}");
            return 1;
        }
    };

    let mut fail = 0;
    for p in &plan.problems {
        println!("   FAIL {p}");
        fail = 1;
    }

    let mut passed = 0;
    let mut declared = 0;
    let mut texts = Vec::new();
    for s in &plan.shards {
        declared += s.theorems;
        let shard = plan.root.join(&s.rel);
        if !shard.is_file() {
            continue;
        }
        let text = match std::fs::read_to_string(&shard) {
            Ok(t) => t,
            Err(e) => {
                println!("   FAIL {} 读不了：{e}", s.rel);
                fail = 1;
                continue;
            }
        };
        if forbidden_proof_word(&text) {
            println!("   FAIL {} 含 sorry/admit/native_decide，拒绝接受", s.rel);
            fail = 1;
            continue;
        }
        let names = theorem_names(&text);
        if let Some(why) = audit_refusal(&names) {
            println!("   FAIL {} {why}", s.rel);
            fail = 1;
            continue;
        }
        let source = format!("{text}\n{}", axiom_audit_appendix(&names));
        let run = runner.run_source(&source);
        match run.verdict {
            Verdict::Pass => match audit_axioms(&run.stdout, &names) {
                AxiomAudit::Clean { .. } => {
                    passed += 1;
                    println!("   OK   {}（{} 条定理，公理足迹干净）", s.rel, s.theorems);
                    texts.push(text);
                }
                AxiomAudit::Violations(v) => {
                    println!("   FAIL {} 公理足迹越界:", s.rel);
                    print_capped(&v.join("\n"));
                    fail = 1;
                }
            },
            Verdict::Kernel(msg) => {
                println!("   FAIL {} 内核拒绝:", s.rel);
                print_capped(&msg);
                fail = 1;
            }
            Verdict::NoLean(e) => {
                println!("   FAIL 找不到 lean 可执行文件（{e}）：先装 elan/lean4，不是证明错了");
                return 1;
            }
        }
    }

    // 合并入口必须还在，而且定理集合要**恰好**等于分片并集。
    // 这一步不跑内核：它是跨文件的记账问题，纯文本就能判。
    // 也**不审计**：合并入口有 10767 条定理，逐条 `#print axioms` 会让 lean 栈溢出
    // （实测退出码 134）。审计靠 `shards_cover_merged` 传递——它按整行定理语句做
    // 多重集比较，分片里审过的每一条语句都在合并入口里逐字出现。
    //
    // 只在「前面一片都没红」时才比：缺片或内核拒绝时，定理集合当然对不上，
    // 再报一条「不一致」只是把真正的原因埋在第二行。
    let merged = plan.root.join("TopProofs.lean");
    if fail == 0 {
        match std::fs::read_to_string(&merged) {
            Err(_) => {
                println!(
                    "   FAIL 没有 {}：分片在、合并入口不在，交付件不完整",
                    merged.display()
                );
                fail = 1;
            }
            Ok(m) => {
                if !assay_core::proof::shards_cover_merged(&texts, &m) {
                    println!("   FAIL 分片定理集合与 TopProofs.lean 不一致");
                    fail = 1;
                }
            }
        }
    }

    println!(
        "{}",
        shard_summary(passed, plan.shards.len(), declared, fail)
    );
    fail
}

/// 分片模式的结论行。
///
/// 单独成函数是为了能断言一句话：**有失败项时绝不能说「合并入口一致」**。
/// 这句原来直接 println，只在终端上；读代码时看着对，但没人能证明它真不会说错。
fn shard_summary(passed: usize, total: usize, declared: usize, fail: i32) -> String {
    if fail == 0 {
        format!("== {passed} / {total} 份分片通过，合并入口一致（清单登记 {declared} 条定理）")
    } else {
        format!("== {passed} / {total} 份分片通过（清单登记 {declared} 条定理），失败项见上方")
    }
}

/// 在一行里找「等式定理的数字」，返回它在该行里的字节区间与数值。
///
/// 为什么不用 `trimmed.starts_with("theorem empty_")`：定理名是随批次生成的
/// （`empty_…`、`lag_…`、`blank_col_…`），写死前缀等于把演示绑死在某一次产物上。
/// 换一批数据定理名变了，现场就只剩「没找到可篡改的定理」——而观众正看着。
///
/// 判定条件留得很紧：必须是 `theorem` 行、必须带 `:= by decide`、` = ` 后面
/// 必须紧跟十进制数字、数字后面必须紧跟 `:= by decide`。宁可找不到，
/// 也不改到一行「改了内核也不会红」的注释或命题上——那种演示会当场翻车。
fn numeric_theorem_value(line: &str) -> Option<(usize, usize, usize)> {
    let lead = line.len() - line.trim_start().len();
    let t = line.trim_start();
    if !t.starts_with("theorem ") || !t.contains(":= by decide") {
        return None;
    }
    // 等式左边可能有 `(h : a = 3)` 这种干扰，所以逐个 ` = ` 试到能对上为止。
    let mut search = 0;
    while let Some(pos) = t[search..].find(" = ") {
        let after_eq = search + pos + 3;
        let tail = &t[after_eq..];
        let num_rel = after_eq + (tail.len() - tail.trim_start().len());
        let digits: usize = t[num_rel..]
            .chars()
            .take_while(char::is_ascii_digit)
            .count();
        if digits > 0
            && t[num_rel + digits..]
                .trim_start()
                .starts_with(":= by decide")
        {
            let old: usize = t[num_rel..num_rel + digits].parse().ok()?;
            return Some((lead + num_rel, lead + num_rel + digits, old));
        }
        search = after_eq;
    }
    None
}

/// 把第一条可篡改的定理数字 +1，其余字节原样保留。
///
/// 返回 `(改写后的全文, 原值, 新值)`。用 `split_inclusive('\n')` 而不是 `lines()`：
/// `lines()` 会吞掉行尾差异，改写后的文件跟原文件比就不止「一个数字不同」了，
/// 而演示要的正是「只差一个数字，内核就拒绝」。
fn tamper_rewrite(text: &str) -> Option<(String, usize, usize)> {
    let mut out = String::with_capacity(text.len() + 8);
    let mut done: Option<(usize, usize)> = None;
    for line in text.split_inclusive('\n') {
        if done.is_none() {
            if let Some((start, end, old)) = numeric_theorem_value(line) {
                out.push_str(&line[..start]);
                out.push_str(&(old + 1).to_string());
                out.push_str(&line[end..]);
                done = Some((old, old + 1));
                continue;
            }
        }
        out.push_str(line);
    }
    done.map(|(old, new)| (out, old, new))
}

/// 文件里前几条 `theorem` 行，用来在演不出来时告诉人「你的文件长什么样」。
fn theorem_preview(text: &str) -> String {
    let lines: Vec<&str> = text
        .lines()
        .filter(|l| l.trim_start().starts_with("theorem "))
        .take(3)
        .collect();
    if lines.is_empty() {
        "  （文件里连一行 theorem 都没有）".to_string()
    } else {
        lines
            .iter()
            .map(|l| format!("  {}", l.trim()))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// 篡改演示：把一条定理的计数 +1，确认内核会拒绝。
///
/// 内核拒绝是预期结果——返回 Err 表示「证明确实有约束力」，不是失败。
pub(crate) fn tamper(path: &str) -> assay_core::Result<()> {
    use std::io::Write;
    if !std::path::Path::new(path).exists() {
        return Err(assay_core::Error::Other(format!(
            "找不到证明文件：{path}\n\
             默认路径是 <--out>/TopProofs.lean。先跑 `prove`（或整条 `just all`），\
             也可以用 `--file` 指到具体文件。\n\
             这里宁可停下也不「随便找个文件改一下」——改了不红的东西，\
             等于在台上演了一场什么都没证明的戏。"
        )));
    }
    let text = std::fs::read_to_string(path)?;
    let Some((out, old, new)) = tamper_rewrite(&text) else {
        return Err(assay_core::Error::Other(format!(
            "在 {path} 里没找到「theorem … = <数字> := by decide」形式的定理，演不了篡改。\n\
             这个文件里的 theorem 行：\n{}\n\
             篡改演示需要一个内核判得死的等式定理；只有注释或纯命题的文件演不出来。",
            theorem_preview(&text)
        )));
    };
    let tmp = std::env::temp_dir().join(format!("assay-tamper-{}.lean", std::process::id()));
    std::fs::File::create(&tmp)?.write_all(out.as_bytes())?;
    // 屏幕上的第一行要短：演示时投影不会给长路径留位置，但也不能说假话——
    // 括号里标明这是临时副本，原文件没动。
    println!(
        "篡改: 空值数 {old} → {new}（临时副本 {}，原文件未动）",
        tmp.file_name().unwrap_or_default().to_string_lossy()
    );
    let res = assay_core::lean::lean_command().arg(&tmp).output()?;
    let stdout = String::from_utf8_lossy(&res.stdout);
    let stderr = String::from_utf8_lossy(&res.stderr);
    for l in stdout.lines().chain(stderr.lines()).take(12) {
        println!("{l}");
    }
    let _ = std::fs::remove_file(&tmp);
    if res.status.success() {
        return Err(assay_core::Error::Other(
            "篡改后仍然通过，证明没有约束力".into(),
        ));
    }
    // code() 为 None 表示被信号杀掉，不能打印成 `Some(1)` —— 那是给调试看的，不是给人看的。
    match res.status.code() {
        Some(code) => println!("\n内核拒绝（预期）—— lean 退出码 {code}"),
        None => println!("\n内核拒绝（预期）—— lean 被信号终止"),
    }
    Ok(())
}

fn short_sha(s: &str) -> String {
    let cut: String = s.chars().take(12).collect();
    if cut.chars().count() < s.chars().count() {
        format!("{cut}…")
    } else {
        s.to_string()
    }
}

/// 把 `run.json` 的 `engine.toolchain` 翻成给人看的结论行。
///
/// 单独抽出来是为了能单测：doctor 只打印，这些行不影响退出码，但「提醒说没
/// 说到位」恰恰是复核时会误导人的地方。
fn toolchain_lines(t: &serde_json::Value) -> (Vec<String>, Vec<String>) {
    let mut oks = Vec::new();
    let mut notes = Vec::new();
    let rustc = t["rustc"].as_str().unwrap_or("unknown");
    let target = t["target"].as_str().unwrap_or("unknown");
    let lean = t["lean"].as_str().unwrap_or("unknown");
    oks.push(format!(
        "工具链 {rustc}（{target}），依赖集 {}",
        short_sha(t["lockSha256"].as_str().unwrap_or("unknown"))
    ));
    // 跨机器复核的已知雷：`-C target-cpu=native` 编出的产物在异代 CPU 上会 SIGILL，
    // 而产物外表看不出任何区别。
    if t["rustflags"]
        .as_str()
        .is_some_and(|f| f.contains("target-cpu=native"))
    {
        notes.push(
            "工具链带 -C target-cpu=native：产物只在本代 CPU 上跑，换机器复核请按 run.json 重编"
                .to_string(),
        );
    }
    if lean != assay_core::lean::locked_toolchain() {
        notes.push(format!(
            "证明用的 Lean 是 {lean}，当前程序锁定的是 {}：核证明要装记录的那个版本",
            assay_core::lean::locked_toolchain()
        ));
    }
    (oks, notes)
}

#[cfg(test)]
mod gate_tests {
    // 这个模块原来只管 tamper，现在也管 doctor——两者都是「拿到产物的人
    // 第一步会跑的检查」，放在一起比拆两个模块更好找。
    use super::{
        check_one_with, check_proof_dir_with, doctor, evidence_json, forbidden_proof_word,
        numeric_theorem_value, plan_shards, shard_summary, tamper_rewrite, toolchain_lines,
        LeanRunner, Verdict, AXIOM_AUDIT_MAX_THEOREMS,
    };
    // `Run` 只有假内核用得到，顶层不引——引了就是一条 unused import 警告。
    use assay_core::lean::Run;

    /// 定理名不再写死：换一批数据、名字变了，照样能篡改。
    #[test]
    fn any_named_theorem_is_tamperable() {
        for name in ["empty_0", "lag_7", "blank_col_12", "one_shot"] {
            let line = format!("theorem {name} : 3 = 3 := by decide");
            let (s, e, old) = numeric_theorem_value(&line).expect("应能识别");
            assert_eq!(&line[s..e], "3");
            assert_eq!(old, 3, "取到的应是等号右边的数字");
        }
    }

    /// 等式左边带 `(h : a = 3)` 这种干扰时，要取右边那个数字，不能取左边。
    #[test]
    fn a_parameterised_hypothesis_does_not_fool_the_picker() {
        let line = "theorem x (h : a = 3) : 7 = 7 := by decide";
        let (s, e, old) = numeric_theorem_value(line).expect("应能识别");
        assert_eq!(&line[s..e], "7");
        assert_eq!(old, 7);
    }

    /// 不是「内核判得死的等式定理」就不许碰——碰了也不会红，等于白演。
    #[test]
    fn non_numeric_or_non_decidable_theorems_are_left_alone() {
        for line in [
            "theorem prop : True := by trivial",
            "theorem empty_0 : 3 = 3 := by simp",
            "theorem empty_0 : n = n := by decide",
            "-- theorem empty_0 : 3 = 3 := by decide",
            "",
        ] {
            assert!(
                numeric_theorem_value(line).is_none(),
                "不该认这一行：{line:?}"
            );
        }
    }

    /// 只改一个数字，其余字节一个不动（含行尾与缩进）。
    #[test]
    fn rewrite_changes_exactly_one_number_and_keeps_every_other_byte() {
        let text = "import Mathlib\n\ntheorem empty_0 : 3 = 3 := by decide\n  theorem lag_7 : 12 = 12 := by decide";
        let (out, old, new) = tamper_rewrite(text).expect("应改写第一条");
        assert_eq!((old, new), (3, 4));
        assert_eq!(
            out,
            "import Mathlib\n\ntheorem empty_0 : 3 = 4 := by decide\n  theorem lag_7 : 12 = 12 := by decide"
        );
        // 只差一个字符长度（"3" → "4"）。
        assert_eq!(out.len(), text.len());
    }

    /// 原文件末尾没有换行时，不许凭空加一个——那是「多改了一处」。
    #[test]
    fn missing_trailing_newline_is_preserved() {
        let text = "theorem a_1 : 1 = 1 := by decide";
        let (out, old, new) = tamper_rewrite(text).expect("应改写");
        assert_eq!((old, new), (1, 2));
        assert_eq!(out, "theorem a_1 : 1 = 2 := by decide");
        assert!(
            !out.ends_with('\n'),
            "原文件没有行尾换行，改写后也不该凭空加一个"
        );
    }

    // ---- doctor ----

    /// 每个测试独占一个目录：并发跑时同名目录会互相删文件。
    fn tmp(tag: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let p =
            std::env::temp_dir().join(format!("assay-doctor-{tag}-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    /// 一份最小但完整的产物目录。`audited` 由调用方给，方便造「数字对不上」。
    fn batch(tag: &str, rows: usize, audited: usize) -> std::path::PathBuf {
        let d = tmp(tag);
        std::fs::write(d.join("items.jsonl"), "{\"id\":\"a\"}\n".repeat(rows)).unwrap();
        std::fs::write(d.join("summary.json"), format!("{{\"audited\":{audited}}}")).unwrap();
        std::fs::write(
            d.join("run.json"),
            r#"{"schema":"assay-run/v1","platform":"测试平台","capturedAt":"2026-12-05T10:00:00+08:00"}"#,
        )
        .unwrap();
        d
    }

    #[test]
    fn doctor_passes_a_complete_batch() {
        let d = batch("ok", 2, 2);
        assert_eq!(doctor(d.to_str().unwrap()), 0, "必需件齐全应当通过");
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// 缺必需件必须点名是哪一个，而不是「验不过」。
    #[test]
    fn doctor_names_the_missing_file() {
        let d = batch("missing", 2, 2);
        std::fs::remove_file(d.join("summary.json")).unwrap();
        assert_eq!(doctor(d.to_str().unwrap()), 1);
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// items 与 summary 的条数对不上 = summary 是上一轮算的。
    /// 这种产物「文件齐全」，但结论是旧的——正好是 doctor 该抓的。
    #[test]
    fn doctor_catches_a_stale_summary() {
        let d = batch("stale", 2, 3);
        assert_eq!(doctor(d.to_str().unwrap()), 1);
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// 空证据索引不能算「验过」：0/0 一致是最典型的假绿。
    #[test]
    fn doctor_rejects_an_empty_evidence_index() {
        let d = batch("empty-evidence", 2, 2);
        std::fs::create_dir_all(d.join("evidence")).unwrap();
        std::fs::write(d.join("evidence.json"), r#"{"items":[]}"#).unwrap();
        assert_eq!(doctor(d.to_str().unwrap()), 1);
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// `--out` 指到不存在的地方要报「指错了」，不能像空批次一样通过。
    #[test]
    fn doctor_rejects_a_path_that_is_not_a_directory() {
        assert_eq!(doctor("/nonexistent/assay-doctor-probe"), 1);
    }

    // ---- 工具链存证（D109） ----

    /// 指纹进屏幕只留前缀：64 位十六进制打全了没人会读，但前 12 位足够对。
    #[test]
    fn toolchain_line_shortens_the_lock_hash() {
        let (oks, notes) = toolchain_lines(&serde_json::json!({
            "rustc": "rustc 1.100.0 (0ef1bc386 2026-11-09)",
            "target": "aarch64-apple-darwin",
            "rustflags": "",
            "lockSha256": "34184f670e365791237cf23bd724ea9bb03b064cb2591fedc76e1f5311d30647",
            "lean": assay_core::lean::locked_toolchain(),
        }));
        assert_eq!(oks.len(), 1);
        assert!(oks[0].contains("rustc 1.100.0"), "{}", oks[0]);
        assert!(
            oks[0].contains("34184f670e36…"),
            "指纹要截断成可读前缀：{}",
            oks[0]
        );
        assert!(
            notes.is_empty(),
            "本机与 CI 都能跑的档位不靠提醒：{notes:?}"
        );
    }

    /// 两个已知雷要在产物自检里说出来：native 产物跨机器会 SIGILL，
    /// Lean 版本漂了则核证明时对不上。
    #[test]
    fn toolchain_warns_on_native_and_lean_drift() {
        let (_, notes) = toolchain_lines(&serde_json::json!({
            "rustc": "rustc 1.100.0 (0ef1bc386 2026-11-09)",
            "target": "aarch64-apple-darwin",
            "rustflags": "-C target-cpu=native",
            "lockSha256": "unknown",
            "lean": "leanprover/lean4:v4.20.0",
        }));
        assert!(
            notes.iter().any(|n| n.contains("target-cpu=native")),
            "{notes:?}"
        );
        assert!(
            notes.iter().any(|n| n.contains("v4.20.0")),
            "Lean 版本漂了必须点名：{notes:?}"
        );
    }

    /// 字段缺了写 `unknown`，不 panic也不编一个值。
    #[test]
    fn toolchain_lines_survive_missing_fields() {
        let (oks, _) = toolchain_lines(&serde_json::json!({}));
        assert!(
            oks[0].contains("unknown"),
            "缺字段要显式写 unknown：{}",
            oks[0]
        );
    }

    /// 老产物没有 engine.toolchain：提醒，但不判死——缺的是记录，不是结论。
    #[test]
    fn doctor_tolerates_a_batch_without_toolchain() {
        let d = batch("no-toolchain", 1, 1);
        assert_eq!(doctor(d.to_str().unwrap()), 0, "老批产物要仍能通过自检");
        std::fs::remove_dir_all(&d).unwrap();
    }

    // ---- verify-evidence --json（T026） ----

    fn report(
        listed: usize,
        matched: usize,
        checks: &[(&str, bool)],
    ) -> assay_core::evidence::CheckReport {
        assay_core::evidence::CheckReport {
            listed,
            matched,
            checks: checks
                .iter()
                .map(|(name, bad)| assay_core::evidence::Check {
                    name: (*name).to_string(),
                    mismatched: *bad,
                    // 测试只关心汇总数与 ok 的联动，不在这里演具体原因。
                    reason: bad.then(|| "哈希与索引不符".to_string()),
                })
                .collect(),
        }
    }

    /// JSON 模式要把「程序化判生死」需要的东西全给出来：汇总数 + 逐条结果 + ok。
    #[test]
    fn evidence_json_carries_summary_and_every_item() {
        let r = report(2, 1, &[("a", false), ("b", true)]);
        let doc = evidence_json("evidence.json", "evidence", Some(&r), None);
        assert_eq!(doc["command"], "verify-evidence");
        assert_eq!(doc["listed"], 2);
        assert_eq!(doc["matched"], 1);
        assert_eq!(doc["bad"], 1);
        assert_eq!(doc["ok"], false);
        assert_eq!(doc["items"].as_array().unwrap().len(), 2);
        assert_eq!(doc["items"][1]["name"], "b");
        assert_eq!(doc["items"][1]["mismatched"], true);
        assert!(doc.get("error").is_none(), "成功路径不该带 error 字段");
    }

    /// 全对时 ok=true；`bad` 与 `matched` 不许互相矛盾。
    #[test]
    fn evidence_json_marks_a_clean_batch_ok() {
        let r = report(2, 2, &[("a", false), ("b", false)]);
        let doc = evidence_json("idx", "ev", Some(&r), None);
        assert_eq!(doc["ok"], true);
        assert_eq!(doc["bad"], 0);
    }

    /// 复核跑不起来（索引读不出）也要给一个文档：脚本不该为了拿错误信息去解析文本。
    #[test]
    fn evidence_json_reports_the_error_in_the_document() {
        let doc = evidence_json("idx", "ev", None, Some("读不了 idx"));
        assert_eq!(doc["ok"], false);
        assert_eq!(doc["listed"], 0);
        assert_eq!(doc["error"], "读不了 idx");
        assert_eq!(doc["items"].as_array().unwrap().len(), 0);
    }

    /// 索引里一条都没识别出来（0/0）不算通过——空集合上的门禁通过是最典型的假绿。
    #[test]
    fn evidence_json_does_not_pass_an_empty_index() {
        let doc = evidence_json("idx", "ev", Some(&report(0, 0, &[])), None);
        assert_eq!(doc["ok"], false, "0 / 0 一致不能算 ok");
    }

    /// 找不到可篡改的定理时返回 None（调用方据此报「演不了」而不是假装改了）。
    #[test]
    fn a_file_without_a_decidable_equality_has_nothing_to_tamper() {
        assert!(tamper_rewrite("-- 只有注释\n").is_none());
        assert!(tamper_rewrite("theorem t : True := by trivial\n").is_none());
    }

    // ---- check-proofs 目录模式（T023） ----

    /// 造一个最小「产物目录」：`n` 份分片 + 合并入口 + 分片清单。
    ///
    /// 分片正文刻意写成 `assay_core::proof::shards_cover_merged` 认得的形状，
    /// 这样目录模式里「合并入口一致」那一步能在没装 lean 的机器上被验到。
    fn proof_batch(tag: &str, n: usize) -> std::path::PathBuf {
        let d = tmp(tag);
        std::fs::create_dir_all(d.join("proofs")).unwrap();
        let mut shards = Vec::new();
        let mut merged_parts = Vec::new();
        for k in 0..n {
            let block = format!("def rows_{k} : List (List Nat) := [[0]]");
            let stmt = format!("theorem empty_{k}_0 : countEmpty rows_{k} 0 = 0 := by decide");
            std::fs::write(
                d.join("proofs").join(format!("ds{k}.lean")),
                format!("def countEmpty (rs : List (List Nat)) (col : Nat) : Nat := 0\n\n{block}\n\n{stmt}\n"),
            )
            .unwrap();
            shards.push(serde_json::json!({
                "id": format!("ds{k}"),
                "index": k,
                "file": format!("proofs/ds{k}.lean"),
                "theorems": 1,
                "rows": 1,
                "cols": 1,
            }));
            merged_parts.push(block);
            merged_parts.push(stmt);
        }
        std::fs::write(d.join("TopProofs.lean"), merged_parts.join("\n\n")).unwrap();
        std::fs::write(
            d.join("proofs/index.json"),
            serde_json::to_string(&serde_json::json!({
                "schema": "assay-proofs/v1",
                "merged": "TopProofs.lean",
                "shards": shards,
            }))
            .unwrap(),
        )
        .unwrap();
        d
    }

    /// 清单是账本：登记了几片就查几片，且合并入口的定理集合要恰好等于分片并集。
    #[test]
    fn dir_mode_plans_every_listed_shard() {
        let d = proof_batch("plan-ok", 3);
        let plan = plan_shards(&d).expect("清单合法就该读得出来");
        assert_eq!(plan.shards.len(), 3);
        assert!(
            plan.problems.is_empty(),
            "不该有缺片/孤儿：{:?}",
            plan.problems
        );

        let texts: Vec<String> = plan
            .shards
            .iter()
            .map(|s| std::fs::read_to_string(plan.root.join(&s.rel)).unwrap())
            .collect();
        let merged = std::fs::read_to_string(d.join("TopProofs.lean")).unwrap();
        assert!(assay_core::proof::shards_cover_merged(&texts, &merged));
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// 「缺一片」必须点名是哪一片，不能整体报「验不过」。
    #[test]
    fn dir_mode_names_a_missing_shard() {
        let d = proof_batch("plan-missing", 2);
        std::fs::remove_file(d.join("proofs/ds1.lean")).unwrap();
        let plan = plan_shards(&d).expect("清单还在，只是少了一片");
        assert!(
            plan.problems.iter().any(|p| p.contains("proofs/ds1.lean")),
            "没点名缺的是哪片：{:?}",
            plan.problems
        );
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// 磁盘上有、清单里没有的分片同样要红：它看着像「多证了几个数据集」。
    #[test]
    fn dir_mode_names_an_orphan_shard() {
        let d = proof_batch("plan-orphan", 1);
        std::fs::write(
            d.join("proofs/last-batch.lean"),
            "theorem old : True := by decide",
        )
        .unwrap();
        let plan = plan_shards(&d).expect("清单本身没坏");
        assert!(
            plan.problems
                .iter()
                .any(|p| p.contains("last-batch.lean") && p.contains("残留")),
            "没点出孤儿分片：{:?}",
            plan.problems
        );
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// 认不得的清单版本要报错，而不是当空清单放过。
    #[test]
    fn dir_mode_rejects_an_unknown_index_schema() {
        let d = proof_batch("plan-schema", 1);
        std::fs::write(
            d.join("proofs/index.json"),
            r#"{"schema":"assay-proofs/v9","merged":"TopProofs.lean","shards":[]}"#,
        )
        .unwrap();
        let err = plan_shards(&d).err().expect("版本不认识必须报错");
        assert!(err.contains("v9"), "报错没点名版本：{err}");
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// 空清单是最典型的假绿：零条定理也能「全部通过」。
    #[test]
    fn dir_mode_refuses_an_empty_index() {
        let d = proof_batch("plan-empty", 0);
        let err = plan_shards(&d).err().expect("空清单不能当通过");
        assert!(err.contains("空集合"), "报错没说清原因：{err}");
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// 传产物目录或直接传 `proofs/` 都要认——否则使用者得先猜该传哪一层。
    #[test]
    fn dir_mode_accepts_the_shard_directory_itself() {
        let d = proof_batch("plan-inner", 2);
        let plan = plan_shards(&d.join("proofs")).expect("直接传 proofs 目录也该读得出来");
        assert_eq!(plan.shards.len(), 2);
        assert_eq!(plan.root, d, "合并入口要回到上一层去找");
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// 假内核：按**源码里的标记**决定裁决与 stdout。目录模式原先只能起真 lean 才能跑，
    /// 于是「一片红算不算整体红」这条规则从来没被验过。
    ///
    /// 标记从文件名改成源码内容：门禁现在把模块从标准输入喂给内核（校验与公理审计
    /// 是同一次运行），假内核得按同一份输入判，否则测的就不是被测的那条路径。
    struct FakeLean {
        /// 源码里出现这些标记就判内核拒绝。
        reject: Vec<&'static str>,
        no_lean: bool,
        /// 内核报出的公理；空 = 每条定理「不依赖任何公理」。
        axioms: Vec<&'static str>,
        /// 内核对 `#print axioms` 一声不吭。
        silent: bool,
    }

    impl FakeLean {
        fn passing() -> Self {
            FakeLean {
                reject: Vec::new(),
                no_lean: false,
                axioms: Vec::new(),
                silent: false,
            }
        }

        fn rejecting(marker: &'static str) -> Self {
            FakeLean {
                reject: vec![marker],
                ..FakeLean::passing()
            }
        }

        fn missing() -> Self {
            FakeLean {
                no_lean: true,
                ..FakeLean::passing()
            }
        }

        /// 每条定理都报同一组公理（测越界）。
        fn with_axioms(axioms: &[&'static str]) -> Self {
            FakeLean {
                axioms: axioms.to_vec(),
                ..FakeLean::passing()
            }
        }

        /// 内核认了，但对公理足迹什么都不说（测「读不到就是没审过」）。
        fn silent() -> Self {
            FakeLean {
                silent: true,
                ..FakeLean::passing()
            }
        }
    }

    impl LeanRunner for FakeLean {
        fn check(&self, _: &std::path::Path) -> Verdict {
            panic!("门禁不该再按路径跑内核：校验与公理审计必须是同一次运行");
        }

        fn run_source(&self, source: &str) -> Run {
            if self.no_lean {
                return Run {
                    verdict: Verdict::NoLean("No such file or directory".into()),
                    stdout: String::new(),
                };
            }
            if let Some(marker) = self.reject.iter().find(|m| source.contains(**m)) {
                return Run {
                    verdict: Verdict::Kernel(format!("error: unsolved goals near {marker}")),
                    stdout: String::new(),
                };
            }
            let mut stdout = String::new();
            if !self.silent {
                for line in source.lines() {
                    let Some(name) = line.strip_prefix("#print axioms ") else {
                        continue;
                    };
                    if self.axioms.is_empty() {
                        stdout.push_str(&format!("'{name}' does not depend on any axioms\n"));
                    } else {
                        stdout.push_str(&format!(
                            "'{name}' depends on axioms: [{}]\n",
                            self.axioms.join(", ")
                        ));
                    }
                }
            }
            Run {
                verdict: Verdict::Pass,
                stdout,
            }
        }
    }

    /// 文本层就该拒收的证明，用它证明「真的没问内核」。
    struct NeverAsked;

    impl LeanRunner for NeverAsked {
        fn check(&self, _: &std::path::Path) -> Verdict {
            panic!("文本层就该拒收的证明，不该再交给内核");
        }

        fn run_source(&self, _: &str) -> Run {
            panic!("文本层就该拒收的证明，不该再交给内核");
        }
    }

    // ---- 跑内核的那一半（假内核，不需要 elan） ----

    /// 每一片都过：退出码 0，结论行才可以说「合并入口一致」。
    #[test]
    fn dir_mode_passes_only_when_every_shard_verifies() {
        let d = proof_batch("run-ok", 2);
        assert_eq!(check_proof_dir_with(&d, &FakeLean::passing()), 0);
        assert!(
            shard_summary(2, 2, 2, 0).contains("合并入口一致"),
            "全过了却不敢说一致"
        );
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// 一片内核拒绝就整体红，而且结论行不许再说「合并入口一致」——
    /// 这句是给复核的人看的，说错了比不打印更坏。
    ///
    /// 合并入口故意改成只留通过的那一片：否则「内核拒绝」与「合并入口对不上」
    /// 两条规则会同时置红，测不出到底是哪一条在起作用（实测过：把这条置红删掉，
    /// 测试依旧绿——是另一条规则接住了）。
    #[test]
    fn dir_mode_goes_red_when_one_shard_is_rejected() {
        let d = proof_batch("run-reject", 2);
        let ds0 = std::fs::read_to_string(d.join("proofs/ds0.lean")).unwrap();
        std::fs::write(d.join("TopProofs.lean"), ds0).unwrap();
        assert_eq!(
            check_proof_dir_with(&d, &FakeLean::rejecting("rows_1")),
            1,
            "片越过了内核却被当成通过"
        );
        let line = shard_summary(1, 2, 2, 1);
        assert!(!line.contains("合并入口一致"), "失败了还宣称一致：{line}");
        assert!(line.contains("失败项"), "得指路去看失败项：{line}");
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// 没装 lean 是环境问题，仍然红；但错误行要与「内核拒绝」分开，
    /// 否则复核的人会去改一个没错的证明。
    #[test]
    fn dir_mode_fails_when_lean_is_missing() {
        let d = proof_batch("run-nolean", 1);
        assert_eq!(check_proof_dir_with(&d, &FakeLean::missing()), 1);
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// 分片都过、但合并入口多出一条定理：也是红。
    /// 合并文件是发给读者的那一份，它与分片对不上就说明产物在说两套话。
    #[test]
    fn dir_mode_compares_the_merged_entry_against_the_shards() {
        let d = proof_batch("run-merge", 2);
        let merged = std::fs::read_to_string(d.join("TopProofs.lean")).unwrap();
        std::fs::write(
            d.join("TopProofs.lean"),
            format!("{merged}\n\ntheorem extra : 1 = 1 := by decide\n"),
        )
        .unwrap();
        assert_eq!(check_proof_dir_with(&d, &FakeLean::passing()), 1);
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// `sorry` 在文本层就拒收，不必再起内核——用一个会炸的 runner 证明没问。
    #[test]
    fn a_sorry_proof_is_refused_before_the_kernel_is_asked() {
        let d = tmp("run-sorry");
        let f = d.join("sorry.lean");
        std::fs::write(&f, "theorem t : 1 = 1 := by sorry\n").unwrap();
        assert!(!check_one_with(&f, &NeverAsked));
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// 单文件模式下内核拒绝与内核通过都要认：这是「退出码就是语义」的最小验证。
    #[test]
    fn a_single_file_follows_the_kernel_verdict() {
        let d = tmp("run-single");
        let f = d.join("t.lean");
        std::fs::write(&f, "theorem t : 1 = 2 := by decide\n").unwrap();
        assert!(!check_one_with(&f, &FakeLean::rejecting("1 = 2")));
        assert!(check_one_with(&f, &FakeLean::passing()));
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// 公理足迹越界：内核认了（退出码 0），但信任基被扩张——门禁必须红。
    /// 这条就是新判据存在的理由：含 `native_decide` 的证明退出码就是 0。
    #[test]
    fn an_axiom_outside_the_list_goes_red_even_when_the_kernel_accepts() {
        let d = tmp("run-axiom");
        let f = d.join("t.lean");
        std::fs::write(&f, "theorem t : 1 = 1 := by decide\n").unwrap();
        assert!(
            !check_one_with(
                &f,
                &FakeLean::with_axioms(&["Lean.ofReduceBool", "Lean.trustCompiler"])
            ),
            "退出码 0 不等于信任基没变"
        );
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// 内核对 `#print axioms` 一声不吭：读不到就是没审过，判绿等于把没审的当审了。
    #[test]
    fn a_theorem_the_kernel_never_reported_goes_red() {
        let d = tmp("run-silent");
        let f = d.join("t.lean");
        std::fs::write(&f, "theorem t : 1 = 1 := by decide\n").unwrap();
        assert!(!check_one_with(&f, &FakeLean::silent()));
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// 零条定理不能算通过：空集合上的门禁通过是最典型的假绿。
    #[test]
    fn a_module_without_theorems_is_refused_before_the_kernel_is_asked() {
        let d = tmp("run-no-theorem");
        let f = d.join("t.lean");
        std::fs::write(&f, "-- 只有注释\ndef x := 1\n").unwrap();
        assert!(!check_one_with(&f, &NeverAsked));
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// 超过逐条审计上限：实测 9715 条定理会让 lean 栈溢出（退出码 134），
    /// 所以先拒并指路分片模式，而不是硬跑一次必炸的审计。
    #[test]
    fn too_many_theorems_are_refused_before_the_kernel_is_asked() {
        let d = tmp("run-huge");
        let f = d.join("t.lean");
        let body: String = (0..=AXIOM_AUDIT_MAX_THEOREMS)
            .map(|k| format!("theorem t_{k} : 1 = 1 := by decide\n"))
            .collect();
        std::fs::write(&f, body).unwrap();
        assert!(!check_one_with(&f, &NeverAsked));
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// `native_decide` 在文本层就拒收，不必再起内核。
    #[test]
    fn native_decide_is_refused_before_the_kernel_is_asked() {
        let d = tmp("run-native");
        let f = d.join("t.lean");
        std::fs::write(&f, "theorem t : 1 = 1 := by native_decide\n").unwrap();
        assert!(!check_one_with(&f, &NeverAsked));
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// 分片里有一片公理越界：整体必须红，结论行不许再说「合并入口一致」。
    #[test]
    fn dir_mode_goes_red_when_a_shard_leaves_the_axiom_list() {
        let d = proof_batch("run-axiom-dir", 2);
        assert_eq!(
            check_proof_dir_with(&d, &FakeLean::with_axioms(&["sorryAx"])),
            1,
            "分片越过了公理清单却整体通过"
        );
        let line = shard_summary(0, 2, 2, 1);
        assert!(!line.contains("合并入口一致"), "失败了还宣称一致：{line}");
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// 拆词判定不能误杀 `nosorry`；但注释里出现这个词也一律拒收——
    /// 宁可疑一次，也别让假证明混过去（改一句注释的成本远低于放过一条 sorry）。
    #[test]
    fn forbidden_word_matching_is_whole_word_only() {
        assert!(forbidden_proof_word("theorem t : 1 = 1 := by sorry"));
        assert!(forbidden_proof_word("admit"));
        assert!(forbidden_proof_word(
            "theorem t : 1 = 1 := by native_decide"
        ));
        assert!(!forbidden_proof_word("def nosorry := 1"));
        assert!(!forbidden_proof_word("def not_native_decide := 1"));
        assert!(forbidden_proof_word("-- we do not admit anything here"));
    }
}
