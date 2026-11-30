//! 六道发布门禁的 CLI 侧：产物清单、证据、报告、证明、篡改自测。
//!
//! 判定逻辑都在 core 里（`bundle` / `evidence` / `single`）；这里只负责扫目录、
//! 打逐条结果、给退出码。**退出码就是门禁的语义**，所以每个函数都返回 i32 而不是
//! `Result`——`just check` 只看退出码，把失败折成 Err 再统一打印会丢掉「哪一条红」。

use assay_core::bundle;
use std::path::Path;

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

/// 篡改演示：把一条定理的计数 +1，确认内核会拒绝。
///
/// 内核拒绝是预期结果——返回 Err 表示「证明确实有约束力」，不是失败。
pub(crate) fn tamper(path: &str) -> assay_core::Result<()> {
    use std::io::Write;
    let text = std::fs::read_to_string(path)?;
    let mut changed: Option<(String, usize, usize)> = None;
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        let trimmed = line.trim_start();
        if changed.is_none()
            && trimmed.starts_with("theorem empty_")
            && trimmed.ends_with(":= by decide")
        {
            if let Some(eq) = trimmed.find(" = ") {
                let rest = &trimmed[eq + 3..];
                if let Some(end) = rest.find(" := by decide") {
                    let old: usize = rest[..end].trim().parse().unwrap_or(0);
                    let new_line = format!(
                        "{}{}{}{}",
                        &line[..line.find(trimmed).unwrap_or(0)],
                        &trimmed[..eq + 3],
                        old + 1,
                        &rest[end..]
                    );
                    changed = Some((trimmed.to_string(), old, old + 1));
                    out.push_str(&new_line);
                    out.push('\n');
                    continue;
                }
            }
        }
        out.push_str(line);
        out.push('\n');
    }
    let Some((_t, old, new)) = changed else {
        return Err(assay_core::Error::Other("没找到可篡改的定理".into()));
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
