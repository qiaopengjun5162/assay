//! 六道发布门禁的 CLI 侧：产物清单、证据、报告、证明、篡改自测。
//!
//! 判定逻辑都在 core 里（`bundle` / `evidence` / `single`）；这里只负责扫目录、
//! 打逐条结果、给退出码。**退出码就是门禁的语义**，所以每个函数都返回 i32 而不是
//! `Result`——`just check` 只看退出码，把失败折成 Err 再统一打印会丢掉「哪一条红」。

use assay_core::bundle;
use std::path::Path;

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
/// 只收四类：`data.json`、`TopProofs.lean`、`evidence/**`、`reports/**`。
/// 前端静态资源（favicon、og.png）不进清单——换张图会在 diff 里明摆着，
/// 收进来只会让每次改图都动一次整仓哈希，把「这批产物变没变」这个信号淹掉。
/// `manifest.json` 自己也不收：清单不能包含自己，否则哈希不收敛。
fn scan_bundle(root: &Path) -> Result<Vec<bundle::Entry>, String> {
    let mut out = Vec::new();
    for name in ["data.json", "TopProofs.lean"] {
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

/// 证据复核：逻辑在 `evidence::verify_index`，这里只打结果与给退出码。
/// 索引里一条都没识别出来也算失败——空跑不能当通过。
pub(crate) fn verify_evidence(index: &str, evidence_dir: &str) -> i32 {
    let report = match assay_core::evidence::verify_index(
        std::path::Path::new(index),
        std::path::Path::new(evidence_dir),
    ) {
        Ok(r) => r,
        Err(e) => {
            println!("FAIL 复核不了 {index}：{e}");
            return 1;
        }
    };
    for c in &report.checks {
        if c.mismatched {
            println!("   FAIL {} 缺文件或哈希不符", c.name);
        } else {
            println!("   OK   {}", c.name);
        }
    }
    println!("== {} / {} 份一致", report.matched, report.listed);
    if report.passed() {
        0
    } else {
        1
    }
}

/// 报告复核：逻辑在 `single::verify_reports`，这里只打结果与给退出码。
///
/// 成功的**不逐条打**——500 份全 OK 的日志会淹掉真正的失败。
/// 失败逐条打，带具体是哪个哈希对不上。一份都没复核也算失败：空跑不能当通过。
pub(crate) fn verify_reports(index: &str, reports_dir: &str, evidence_dir: &str) -> i32 {
    let checks = match assay_core::single::verify_reports(
        std::path::Path::new(index),
        std::path::Path::new(reports_dir),
        std::path::Path::new(evidence_dir),
    ) {
        Ok(c) => c,
        Err(e) => {
            println!("FAIL 复核不了 {index}：{e}");
            return 1;
        }
    };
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
/// 规则：拒绝 sorry/admit；只有 lean 退出码 0 才算 PASS。
pub(crate) fn check_proofs(files: &[String]) -> i32 {
    let mut fail = 0;
    for f in files {
        println!("== {f}");
        let text = match std::fs::read_to_string(f) {
            Ok(t) => t,
            Err(_) => {
                println!("   FAIL 文件不存在");
                fail = 1;
                continue;
            }
        };
        let forbidden = text
            .split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .any(|w| w == "sorry" || w == "admit");
        if forbidden {
            println!("   FAIL 含 sorry/admit，拒绝接受");
            fail = 1;
            continue;
        }
        match assay_core::lean::lean_command().arg(f).output() {
            Ok(o) if o.status.success() => println!("   PASS 内核校验通过"),
            Ok(o) => {
                println!("   FAIL 内核拒绝:");
                let mut msg = String::from_utf8_lossy(&o.stdout).to_string();
                msg.push_str(&String::from_utf8_lossy(&o.stderr));
                for line in msg.lines().take(20) {
                    println!("{line}");
                }
                fail = 1;
            }
            Err(_) => {
                println!("   FAIL 找不到 lean 可执行文件");
                fail = 1;
            }
        }
    }
    fail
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

#[cfg(test)]
mod gate_tests {
    // 这个模块原来只管 tamper，现在也管 doctor——两者都是「拿到产物的人
    // 第一步会跑的检查」，放在一起比拆两个模块更好找。
    use super::{doctor, numeric_theorem_value, tamper_rewrite};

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

    /// 找不到可篡改的定理时返回 None（调用方据此报「演不了」而不是假装改了）。
    #[test]
    fn a_file_without_a_decidable_equality_has_nothing_to_tamper() {
        assert!(tamper_rewrite("-- 只有注释\n").is_none());
        assert!(tamper_rewrite("theorem t : True := by trivial\n").is_none());
    }
}
