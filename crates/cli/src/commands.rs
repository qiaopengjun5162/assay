//! 子命令编排：把 clap 解析出来的参数翻成 core 调用，再决定打印与退出码。
//!
//! 这里刻意不含业务判定——`run()` 的每个分支要么调 core，要么调 `gates`，
//! 自己只做路径拼接与输出格式。`make_source` 是唯一知道「有几种数据源」的地方。

use crate::gates::{
    bundle_manifest, check_proofs, tamper, verify_bundle, verify_evidence, verify_reports,
};
use crate::make_source;
use crate::serve::serve;
use crate::term::print_checks;
use crate::{Cli, Command};
use assay_core::{aggregate, audit, drift, evidence, explain, export, history, pack, proof};
use std::path::Path;
/// 全部子命令的编排入口。
///
/// 每个分支的纪律：**判定交给 core，输出与退出码留在这里**。
/// 会 `exit` 的分支集中在「结论已经算出来、只剩怎么表达」的地方（drift 的三种裁决、
/// 六道校验的通过与否）——`just check` 只看退出码，把它折成 `Err` 再统一打印
/// 会丢掉「哪一条红」这个信息。
pub(crate) fn run(cli: Cli) -> assay_core::Result<()> {
    let out = cli.out;
    let source = cli.source;
    match cli.command {
        Command::Audit { threads, limit } => {
            let client = make_source(source.as_deref())?;
            let o = audit::audit(
                &audit::AuditOptions {
                    threads,
                    limit,
                    out_dir: out,
                },
                client.as_ref(),
            )?;
            println!(
                "audited={} failed={} elapsed={:.1}s",
                o.audited, o.failed, o.elapsed_secs
            );
        }
        Command::Report => {
            let summary = aggregate::aggregate(
                &Path::new(&out).join("items.jsonl").to_string_lossy(),
                &Path::new(&out)
                    .join("catalog_snapshot.json")
                    .to_string_lossy(),
                &out,
            )?;
            for k in ["audited", "withPreview", "schemaMismatch", "lagOver90Days"] {
                println!("{k}={}", summary[k]);
            }
        }
        Command::Explain {
            top,
            threads,
            probe,
        } => {
            if probe {
                let r = explain::probe()?;
                println!("端点   {}", r.endpoint);
                println!("模型   {}", r.model);
                println!("协议   {}", r.protocol);
                println!("key    {}（来源：{}）", r.masked_key, r.source);
                println!("代理   {}", r.proxy.as_deref().unwrap_or("直连"));
                println!("响应   {:?}  {:.1}s", r.reply, r.latency_secs);
                return Ok(());
            }
            let o = explain::explain(&explain::ExplainOptions {
                items_path: &Path::new(&out).join("items.jsonl").to_string_lossy(),
                catalog_path: &Path::new(&out)
                    .join("catalog_snapshot.json")
                    .to_string_lossy(),
                out_dir: &out,
                top,
                threads,
            })?;
            println!(
                "解释层: {}/{} 条通过护栏，{:.1}s（模型 {}）",
                o.passed, o.total, o.elapsed_secs, o.model
            );
        }
        Command::Evidence { top, threads } => {
            let client = make_source(source.as_deref())?;
            let items = audit::read_items(&Path::new(&out).join("items.jsonl").to_string_lossy())?;
            let o = evidence::capture_top(&items, top, &out, client.as_ref(), threads)?;
            println!("证据包: {}/{} 条", o.captured, o.total);
        }
        Command::Prove { top } => {
            proof::require_lean()?;
            let client = make_source(source.as_deref())?;
            let items = audit::read_items(&Path::new(&out).join("items.jsonl").to_string_lossy())?;
            let o = proof::prove_top(&items, top, &out, client.as_ref())?;
            println!(
                "定理 {} 条 / {} 个数据集，lean 校验: {}",
                o.theorems,
                o.entries,
                if o.passed { "PASS" } else { "FAIL" }
            );
            if !o.passed {
                eprintln!("{}", o.lean_stdout);
                std::process::exit(1);
            }
        }
        Command::Export {
            limit,
            dest,
            split,
            shards,
            snapshot_date,
            history,
        } => {
            let reports_dir = Path::new(&dest).parent().map(|p| p.join("reports"));
            let reports_dir = reports_dir
                .as_ref()
                .map(|p| p.to_string_lossy().to_string());
            let o = export::export(&export::ExportOptions {
                items_path: &Path::new(&out).join("items.jsonl").to_string_lossy(),
                summary_path: &Path::new(&out).join("summary.json").to_string_lossy(),
                proofs_path: Some(&Path::new(&out).join("proofs.json").to_string_lossy()),
                catalog_path: Some(
                    &Path::new(&out)
                        .join("catalog_snapshot.json")
                        .to_string_lossy(),
                ),
                evidence_path: Some(&Path::new(&out).join("evidence.json").to_string_lossy()),
                explanations_path: Some(
                    &Path::new(&out).join("explanations.json").to_string_lossy(),
                ),
                reports_dir: reports_dir.as_deref(),
                out_path: &dest,
                limit,
                snapshot_date: snapshot_date.as_deref(),
                history_path: Some(&history),
                shards: split.then_some(shards),
            })?;
            println!(
                "导出 {} 条（共 {}）：证明 {} / 证据 {} / 解读 {}",
                o.rows, o.total, o.proofs, o.evidence, o.explanations
            );
            if o.shards_written > 0 {
                println!(
                    "分层：index.json {} 条（全量）+ {} 个分片 → {}",
                    o.total,
                    o.shards_written,
                    Path::new(&dest)
                        .parent()
                        .unwrap_or(Path::new("."))
                        .display()
                );
            }
        }
        Command::Reports {
            top,
            dest,
            evidence_dir,
            no_explain,
        } => {
            let items = assay_core::audit::read_items(&format!("{out}/items.jsonl"))?;
            let explanations = if no_explain {
                std::collections::HashMap::new()
            } else {
                assay_core::single::load_explanations(&out)
            };
            let evidence_dir =
                std::path::PathBuf::from(evidence_dir.unwrap_or_else(|| format!("{out}/evidence")));
            let o = assay_core::single::render_top_with_evidence(
                &items,
                top,
                &evidence_dir,
                &dest,
                &explanations,
            )?;
            println!(
                "报告: {} 条 → {dest}（证据来自 {}）",
                o.written,
                evidence_dir.display()
            );
        }
        Command::ReportOne {
            id,
            to,
            evidence_dir,
        } => {
            let items = assay_core::audit::read_items(&format!("{out}/items.jsonl"))?;
            let d = items
                .iter()
                .find(|d| d.id == id)
                .ok_or_else(|| assay_core::Error::Other(format!("未找到数据集 {id}")))?;
            let evidence_dir =
                std::path::PathBuf::from(evidence_dir.unwrap_or_else(|| format!("{out}/evidence")));
            let (ev, rows) = assay_core::single::load_evidence_dir(&evidence_dir, &id);
            let explain = assay_core::single::load_explanations(&out);
            let md = assay_core::single::render(
                d,
                d.lag_days,
                ev.as_ref(),
                rows.as_deref(),
                explain.get(&id).map(String::as_str),
            );
            match to {
                Some(path) => {
                    std::fs::write(&path, &md)?;
                    println!("已写出 {path}（{} 字节）", md.len());
                }
                None => print!("{md}"),
            }
        }
        Command::CheckProofs { files } => {
            std::process::exit(check_proofs(&files));
        }
        Command::VerifyEvidence {
            index,
            evidence_dir,
        } => {
            std::process::exit(verify_evidence(&index, &evidence_dir));
        }
        Command::VerifyReports {
            index,
            reports_dir,
            evidence_dir,
        } => {
            std::process::exit(verify_reports(&index, &reports_dir, &evidence_dir));
        }
        Command::BundleManifest { root, dest } => {
            std::process::exit(bundle_manifest(&root, dest.as_deref()));
        }
        Command::VerifyBundle { root } => {
            std::process::exit(verify_bundle(&root));
        }
        Command::Tamper { file } => {
            let path = file.unwrap_or_else(|| format!("{out}/TopProofs.lean"));
            tamper(&path)?;
        }
        Command::Drift {
            baseline,
            current,
            write_baseline,
            md_out,
            captured_at,
            commit,
            ratio_pp,
            lag_days,
            empty_rate,
        } => {
            let current = current.unwrap_or_else(|| format!("{out}/summary.json"));
            let mut th = drift::Thresholds::default();
            if let Some(v) = ratio_pp {
                th.ratio_pp = v;
            }
            if let Some(v) = lag_days {
                th.lag_days = v;
            }
            if let Some(v) = empty_rate {
                th.empty_rate = v;
            }

            let mut cur = match read_summary(&current) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("错误: {e}");
                    std::process::exit(2);
                }
            };
            // 采集日期和提交号写进基线，以后才能回答「这条基线是哪来的」。
            if cur.captured_at.is_none() {
                cur.captured_at = Some(captured_at.unwrap_or_else(today));
            }
            if cur.source_commit.is_none() {
                cur.source_commit = commit;
            }

            // 首跑：没有对照系就不判漂移，只落基线。
            // 不报 Healthy——「没比过」和「比过且正常」必须能区分开。
            if !Path::new(&baseline).exists() {
                println!("基线 {baseline} 不存在，首跑：跳过判定");
                match &write_baseline {
                    Some(dest) => match cur.to_baseline_text().and_then(|t| write_text(dest, &t)) {
                        Ok(()) => println!("已写入基线 {dest}"),
                        Err(e) => {
                            eprintln!("错误: {e}");
                            std::process::exit(2);
                        }
                    },
                    None => println!("提示：加 --write-baseline {baseline} 落一份基线"),
                }
                std::process::exit(0);
            }

            let base = match read_summary(&baseline) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("错误: {e}");
                    std::process::exit(2);
                }
            };
            let report = drift::compare(&base, &cur, &th);
            let md = report.to_markdown();

            if let Some(dest) = &md_out {
                if let Err(e) = write_text(dest, &md) {
                    eprintln!("错误: {e}");
                    std::process::exit(2);
                }
                println!("报告 → {dest}");
            }
            print!("{md}");

            match &report.verdict {
                drift::Verdict::Suspect { reason } => {
                    eprintln!("跑批不可信：{reason}");
                    eprintln!("基线未更新（{baseline}）——脏数据不能进对照系");
                }
                // 正常不动基线：基线代表「上次人工确认过的常态」。
                // 这样渐进漂移会累积到越过阈值才报，而不是每周都跟着数据走。
                drift::Verdict::Healthy => {
                    if write_baseline.is_some() {
                        println!("判定正常，基线不动（基线随漂移 PR 合并才前进）");
                    }
                }
                drift::Verdict::Drifted => {
                    if let Some(dest) = &write_baseline {
                        match cur.to_baseline_text().and_then(|t| write_text(dest, &t)) {
                            Ok(()) => println!("基线已更新 → {dest}（随 PR 合并才生效）"),
                            Err(e) => {
                                eprintln!("错误: {e}");
                                std::process::exit(2);
                            }
                        }
                    }
                }
            }
            std::process::exit(report.verdict.exit_code());
        }
        Command::History { current, log, date } => {
            let current = current.unwrap_or_else(|| format!("{out}/summary.json"));
            let summary = read_json_value(&current)
                .ok_or_else(|| assay_core::Error::Other(format!("缺少 {current}")))?;
            let date = match date {
                Some(d) => d,
                None => date_of_run(&current)?,
            };
            // 缺字段说明这份 summary 不是本工具的产物；不猜、不补 0。
            let point = history::Point::from_summary(&date, &summary).ok_or_else(|| {
                assay_core::Error::Other(format!(
                    "{current} 里缺指标或日期 {date} 不合法，不记这一轮"
                ))
            })?;
            let points = history::append(&log, point)?;
            let first = points.first().map(|p| p.date.as_str()).unwrap_or("-");
            let last = points.last().map(|p| p.date.as_str()).unwrap_or("-");
            println!("历史 {log}：{} 点（{first} → {last}）", points.len());
            if points.len() < 2 {
                println!("提示：曲线要两点以上才画得出来，等下一次周报");
            }
        }
        Command::Pack {
            dest,
            captured_at,
            commit,
        } => {
            let dest = dest.unwrap_or_else(|| format!("dist/assay-audit-{captured_at}.tar.gz"));
            let o = pack::pack(&pack::PackOptions {
                out_dir: &out,
                dest: &dest,
                captured_at: &captured_at,
                commit: commit.as_deref(),
            })?;
            println!("审计包 → {dest}");
            println!(
                "  {} 个文件 / {} 条证据；原始 {:.1} MB → {:.1} MB",
                o.files,
                o.evidence_entries,
                o.bytes_raw as f64 / 1_048_576.0,
                o.bytes_packed as f64 / 1_048_576.0
            );
            // 直接把验证命令打出来：交付时这一行就是要转给对方的话。
            println!("  验：tar xzf {dest} && cd assay-audit-{captured_at} && shasum -a 256 -c MANIFEST.sha256");
        }
        Command::Serve { dir, port } => serve(&dir, port)?,
        Command::Checks {
            items,
            catalog,
            json,
            ruleset,
        } => {
            // 未知规则集必须报错，不能静默回退到 default——否则用户以为换了尺子，
            // 实际拿到的是老口径，而且不会有任何提示。
            let ruleset = assay_core::checks::RuleSet::parse(&ruleset).ok_or_else(|| {
                assay_core::Error::Other(format!(
                    "未知规则集 '{ruleset}'，可选：default / hard-facts / completeness"
                ))
            })?;
            let items_path = items.unwrap_or_else(|| format!("{out}/items.jsonl"));
            let catalog_path = catalog.unwrap_or_else(|| format!("{out}/catalog_snapshot.json"));
            print_checks(&items_path, &catalog_path, json, ruleset)?;
        }
    }
    Ok(())
}

/// 读 summary.json。基线既可能是纯指标切片，也可能是完整跑批快照，
/// 两种形状都接受（形状判断在 `drift::Summary::from_value` 里）。
fn read_summary(path: &str) -> assay_core::Result<drift::Summary> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| assay_core::Error::Other(format!("读不到 {path}：{e}")))?;
    let v: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| assay_core::Error::Other(format!("{path} 不是合法 JSON：{e}")))?;
    drift::Summary::from_value(v)
}

fn write_text(dest: &str, text: &str) -> assay_core::Result<()> {
    // 报告目录可能还没建（CI 里第一次跑），这里顺手补上，
    // 免得 workflow 依赖「目录恰好被提交过」这种隐式前提。
    if let Some(dir) = Path::new(dest).parent() {
        if !dir.as_os_str().is_empty() {
            std::fs::create_dir_all(dir).map_err(|e| {
                assay_core::Error::Other(format!("建目录 {} 失败：{e}", dir.display()))
            })?;
        }
    }
    std::fs::write(dest, text).map_err(|e| assay_core::Error::Other(format!("写不到 {dest}：{e}")))
}

/// 当天日期（UTC+8）。只用于基线元数据，不参与任何评分口径。
fn today() -> String {
    let s = assay_core::util::now_iso8601();
    s.get(..10).unwrap_or(&s).to_string()
}

fn read_json_value(path: &str) -> Option<serde_json::Value> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

/// 这一轮跑批的日期：优先 `<summary 同目录>/run.json` 的 `capturedAt`。
///
/// 不用「今天」当默认值：补跑旧快照时「今天」会把横轴写成错的日期，
/// 而且这个错误没有任何报错——图上只是多了一个不该有的点。
fn date_of_run(current: &str) -> assay_core::Result<String> {
    let dir = Path::new(current).parent().unwrap_or(Path::new("."));
    let run = dir.join("run.json");
    let ts = read_json_value(&run.to_string_lossy())
        .and_then(|v| v["capturedAt"].as_str().map(str::to_string));
    match ts.as_deref().and_then(|s| s.get(..10)).map(str::to_string) {
        Some(d) if assay_core::history::is_iso_date(&d) => Ok(d),
        _ => Err(assay_core::Error::Other(format!(
            "推不出这一轮的日期：{} 里没有合法的 capturedAt。\
             补跑旧快照时用 --date YYYY-MM-DD 指定，不要用「今天」。",
            run.display()
        ))),
    }
}
