//! 子命令编排：把 clap 解析出来的参数翻成 core 调用，再决定打印与退出码。
//!
//! 这里刻意不含业务判定——`run()` 的每个分支要么调 core，要么调 `gates`，
//! 自己只做路径拼接与输出格式。`make_source` 是唯一知道「有几种数据源」的地方。

use crate::gates::{
    bundle_manifest, check_proofs, doctor, tamper, verify_bundle, verify_evidence, verify_reports,
    OutputFormat,
};
use crate::make_source;
use crate::make_source_with_baseline;
use crate::resolve_csv;
use crate::serve::serve;
use crate::term::print_checks;
use crate::{Cli, Command, CsvOptions};
use assay_core::model::EvidenceEntry;
use assay_core::{
    aggregate, audit, diff, drift, eval, evidence, explain, export, field_baseline, history, pack,
    proof, provenance,
};
use sha2::{Digest, Sha256};
use std::path::Path;

/// 用 GPG 对整包做 detached 签名。
///
/// 为什么不自己写 PGP：签名这件事的细节（私钥、口令、密钥环格式）不该由本工具
/// 重新实现一遍；交给系统 gpg，用户也不需要学新的东西。
///
/// 契约来自 `pack::Signer`：签名文件必须叫 `<包文件>.asc`。写到别处会被 core 判错，
/// 因为包内 `signature.sigFile` 写的就是这个文件名——不一致等于包在撒谎。
struct GpgSigner<'a> {
    key: &'a str,
}

impl pack::Signer for GpgSigner<'_> {
    fn sign(&self, package: &Path) -> assay_core::Result<pack::SignedPackage> {
        let sig_path = std::path::PathBuf::from(format!("{}.asc", package.display()));
        let done = std::process::Command::new("gpg")
            .args([
                "--batch",
                "--yes",
                "--detach-sign",
                "--armor",
                "--local-user",
            ])
            .arg(self.key)
            .arg("--output")
            .arg(&sig_path)
            .arg(package)
            .output();
        let done = match done {
            Ok(o) => o,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(assay_core::Error::Other(
                    "找不到 gpg：装它（macOS: brew install gnupg），或去掉 --sign —— \
                     包内会明写「未签发」，不会假装签过"
                        .into(),
                ))
            }
            Err(e) => return Err(assay_core::Error::Other(format!("调 gpg 失败：{e}"))),
        };
        if !done.status.success() {
            // gpg 的 stderr 常是多行；一行一条地摊平，别让错误信息自己变成一坨。
            let stderr = String::from_utf8_lossy(&done.stderr)
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect::<Vec<_>>()
                .join("；");
            return Err(assay_core::Error::Other(format!(
                "gpg 签名失败（密钥 {}）：{stderr}",
                self.key
            )));
        }
        Ok(pack::SignedPackage {
            sig_path,
            // 指纹只打日志、不进包（签完再改包就破坏签名）。取不到就退回用户给的标识。
            key: fingerprint(self.key).unwrap_or_else(|| self.key.to_string()),
        })
    }
}

/// 从 `gpg --list-keys` 的机器可读输出里取第一枚指纹。
///
/// 为什么要指纹而不是名字：名字可以重名、可以伪造，指纹是密钥本身的哈希。
/// 取不到不算错——签名已经成了，只是日志里少一个更精确的标识。
fn fingerprint(key: &str) -> Option<String> {
    let out = std::process::Command::new("gpg")
        .args(["--batch", "--with-colons", "--list-keys", key])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .find(|l| l.starts_with("fpr:"))
        .and_then(|l| l.split(':').nth(9))
        .map(|s| s.to_string())
}

/// `check --json` 的阶段事件收集器：一条命令 = **一个** JSON 文档，每阶段一条事件。
///
/// 为什么不是每阶段打一行 NDJSON：调用方要的是「这次体检整体什么结果」，
/// 行流得自己拼，还会漏掉「没有输出的阶段」。单文档 `json.loads` 一次就够。
///
/// 终端模式下 `begin/field` 什么都不做——人话由调用点自己打（表格、多行提示
/// 都不是一行能表达的），这里只负责 JSON 那一侧。
struct StageLog {
    fmt: OutputFormat,
    events: Vec<serde_json::Value>,
    current: Option<usize>,
}

impl StageLog {
    fn new(fmt: OutputFormat) -> Self {
        Self {
            fmt,
            events: Vec::new(),
            current: None,
        }
    }

    /// 开一个阶段：`{"stage": name, "errors": []}`，后面的字段往里填。
    fn begin(&mut self, name: &str) {
        if self.fmt == OutputFormat::Text {
            return;
        }
        self.events
            .push(serde_json::json!({ "stage": name, "errors": [] }));
        self.current = Some(self.events.len() - 1);
    }

    /// 给当前阶段填字段。没开阶段（`begin` 之前）就丢弃——那种错由 `fail` 兜。
    fn field(&mut self, detail: serde_json::Value) {
        if self.fmt == OutputFormat::Text {
            return;
        }
        let Some(i) = self.current else { return };
        if let (serde_json::Value::Object(ev), serde_json::Value::Object(add)) =
            (&mut self.events[i], detail)
        {
            ev.extend(add);
        }
    }

    /// 把失败写进当前阶段的 `errors`。第一个阶段就炸（`current` 为空）时补一条
    /// `precheck` 事件——否则错误没有落脚处，文档会显示 `ok:false` 却一条原因都没有。
    fn fail(&mut self, msg: &str) {
        if self.current.is_none() {
            self.begin("precheck");
        }
        if let Some(i) = self.current {
            if let Some(errs) = self.events[i]
                .get_mut("errors")
                .and_then(serde_json::Value::as_array_mut)
            {
                errs.push(serde_json::Value::String(msg.to_string()));
            }
        }
    }

    fn finish(&self, ok: bool) -> String {
        let doc = serde_json::json!({ "ok": ok, "stages": self.events });
        serde_json::to_string(&doc).unwrap_or_else(|e| {
            // 序列化自己的 JSON 失败只可能是内部 bug；给一个还能被解析的兜底，
            // 别让调用方收到空 stdout。
            format!(r#"{{"ok":false,"stages":[],"error":"序列化失败：{e}"}}"#)
        })
    }
}

/// 读 ID 文件：每行一个 sourceCode，空行与 `#` 开头的整行注释忽略。
///
/// 三条规矩都写死在这里，不靠调用方自觉：
/// - **行内不允许再出现空白**：一行两个 ID 是笔误，猜哪个都是错，直接报行号；
/// - **空文件报错**：把它当成「没限定」会退回全量体检——一次本该抽 100 条的跑批
///   变成 2 万条，代价是几十分钟和一次误发布的结论；
/// - **注释只认 `#` 开头的整行**：ID 是 base64（含 `+ / =`，可能含 `-` `_`），
///   不把 `#` 当行内注释符，免得哪天 ID 里真的出现 `#` 被悄悄截断。
fn read_id_file(path: &str) -> assay_core::Result<Vec<String>> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| assay_core::Error::Other(format!("读 ID 文件 {path} 失败：{e}")))?;
    let mut ids: Vec<String> = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if t.split_whitespace().count() > 1 {
            return Err(assay_core::Error::Other(format!(
                "ID 文件 {path} 第 {} 行有多个字段：`{t}`。一行只能写一个 sourceCode——\
                 猜哪一个都是错，所以这里直接停下",
                i + 1
            )));
        }
        if !ids.iter().any(|x| x == t) {
            ids.push(t.to_string());
        }
    }
    if ids.is_empty() {
        return Err(assay_core::Error::Unusable(format!(
            "ID 文件 {path} 里没有一条 sourceCode（空行和 `#` 注释不算）。\
             空清单不等于「没限定」——照它跑会退回全量体检，先补上 ID 再跑"
        )));
    }
    Ok(ids)
}

/// 合并 `--id`（可重复）与 `--id-file`，顺序按传入先后，重复只留一份。
fn merge_ids(ids: Vec<String>, id_file: Option<&str>) -> assay_core::Result<Vec<String>> {
    let mut out = ids;
    if let Some(path) = id_file {
        out.extend(read_id_file(path)?);
    }
    let mut seen = std::collections::BTreeSet::new();
    out.retain(|id| seen.insert(id.clone()));
    Ok(out)
}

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
        Command::Audit {
            threads,
            limit,
            resume,
            allow_thin_catalog,
            csv,
        } => {
            let (source, csv_opts) = resolve_csv(source, csv)?;
            cmd_audit(
                source,
                out,
                threads,
                limit,
                resume,
                allow_thin_catalog,
                csv_opts,
            )?
        }
        cmd @ Command::Check { .. } => cmd_check(source, out, cmd)?,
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
            provider,
        } => cmd_explain(source, out, top, threads, probe, provider)?,
        Command::Evidence { top, threads } => cmd_evidence(source, out, top, threads)?,
        Command::Prove { top } => cmd_prove(source, out, top)?,
        cmd @ Command::Export { .. } => cmd_export(source, out, cmd)?,
        Command::Reports {
            top,
            dest,
            evidence_dir,
            no_explain,
        } => cmd_reports(source, out, top, dest, evidence_dir, no_explain)?,
        Command::ReportOne {
            id,
            to,
            evidence_dir,
        } => cmd_report_one(source, out, id, to, evidence_dir)?,
        Command::FieldBaseline { csv, out, output } => {
            use assay_core::hzdata_source::preview_rows;
            use assay_core::{field_baseline, raw_table};
            use std::fs;
            use std::path::Path;

            // 样例表头从证据的原始 preview.json 读——与封条同一份字节，不重新抓网。
            let mut rows: Vec<(String, String, Vec<String>)> = Vec::new();
            let items_path = Path::new(&out).join("items.jsonl");
            let body = fs::read_to_string(&items_path).map_err(|e| {
                assay_core::Error::Other(format!("读不到 {}: {e}", items_path.display()))
            })?;
            for line in body.lines() {
                if line.trim().is_empty() {
                    continue;
                }
                let item: serde_json::Value = serde_json::from_str(line)?;
                let id = item["id"].as_str().unwrap_or("").to_string();
                let name = item["name"].as_str().unwrap_or("").to_string();
                let preview_path = Path::new(&out)
                    .join("evidence")
                    .join(assay_core::util::safe_id(&id))
                    .join("preview.json");
                let raw = fs::read(&preview_path)?;
                let v: serde_json::Value = serde_json::from_slice(&raw)?;
                // hzdata 存的是原始响应，走与判定同一个 preview_rows；
                // 旧源（浙江 / fixture / news）存的是 raw_table 格式，按Columns读。
                let table = if v.get("resource").is_some() {
                    preview_rows(&v)
                } else {
                    raw_table::parse(&raw, "preview")?
                };
                let header = table.first().cloned().unwrap_or_default();
                rows.push((id, name, header));
            }
            let report = field_baseline::compare(&csv, &rows)?;
            let json = serde_json::to_string_pretty(&report)?;
            match output {
                Some(p) => {
                    fs::write(&p, format!("{json}\n"))?;
                    println!(
                        "字段基准：对照 {} 条 / 对不上 {} 条 / CSV 未找到 {} 条 → {}",
                        report.compared, report.disagreeing, report.not_found, p
                    );
                }
                None => println!("{json}"),
            }
        }
        Command::Doctor => {
            std::process::exit(doctor(&out));
        }
        Command::PolicyDump { out, from } => {
            let mut p = match from {
                Some(path) => {
                    let raw = std::fs::read_to_string(&path)?;
                    let mut p: assay_core::policy::Policy = serde_json::from_str(&raw)?;
                    p.validate_ids()?;
                    p.seal();
                    p
                }
                None => assay_core::policy::Policy::current(),
            };
            p.seal();
            let json = serde_json::to_string_pretty(&p)?;
            match out {
                Some(path) => {
                    std::fs::write(&path, format!("{json}\n"))?;
                    println!("政策 {} → {path}", p.digest);
                }
                None => println!("{json}"),
            }
        }
        Command::PolicyReplay {
            data,
            policy,
            sample,
            json,
        } => cmd_policy_replay(source, out, data, policy, sample, json)?,
        Command::CheckProofs { files } => cmd_check_proofs(source, out, files)?,
        Command::VerifyEvidence {
            index,
            evidence_dir,
            json,
        } => cmd_verify_evidence(source, out, index, evidence_dir, json)?,
        Command::VerifyReports {
            index,
            reports_dir,
            evidence_dir,
            json,
        } => cmd_verify_reports(source, out, index, reports_dir, evidence_dir, json)?,
        Command::BundleManifest { root, dest } => cmd_bundle_manifest(source, out, root, dest)?,
        Command::VerifyBundle { root } => cmd_verify_bundle(source, out, root)?,
        Command::Tamper { file } => cmd_tamper(source, out, file)?,
        cmd @ Command::Drift { .. } => cmd_drift(source, out, cmd)?,
        Command::History { current, log, date } => cmd_history(source, out, current, log, date)?,
        Command::Completions { shell } => cmd_completions(source, out, shell)?,
        Command::Diff { a, b } => cmd_diff(source, out, a, b)?,
        Command::Pack {
            dest,
            captured_at,
            commit,
            sign,
        } => cmd_pack(source, out, dest, captured_at, commit, sign)?,
        Command::Kit {
            dest,
            ids,
            id_file,
            commit,
        } => cmd_kit(source, out, dest, ids, id_file, commit)?,
        Command::Serve { dir, port } => serve(&dir, port)?,
        Command::Checks {
            items,
            catalog,
            json,
            ruleset,
        } => cmd_checks(source, out, items, catalog, json, ruleset)?,
        Command::Provenance { items } => cmd_provenance(source, out, items)?,
        Command::Eval {
            file,
            items,
            catalog,
            json,
        } => cmd_eval(source, out, file, items, catalog, json)?,
    }
    Ok(())
}

#[expect(
    clippy::fn_params_excessive_bools,
    reason = "CLI 命令处理器：resume / allow_thin_catalog 两个 bool 是 clap 的 --resume / --allow-thin-catalog flag 直传，caller 在 `Command::Audit { resume, allow_thin_catalog, .. }` 里以命名字段接住，不是位置布尔字面量。"
)]
fn cmd_audit(
    source: Option<String>,
    out: String,
    threads: usize,
    limit: usize,
    resume: bool,
    allow_thin_catalog: bool,
    csv: CsvOptions,
) -> assay_core::Result<()> {
    let client = make_source_with_baseline(source.as_deref(), None, csv)?;
    let o = audit::audit(
        &audit::AuditOptions {
            ids: None,
            resume,
            threads,
            limit,
            out_dir: out,
            allow_thin_catalog,
        },
        client.as_ref(),
    )?;
    println!(
        "audited={} failed={} elapsed={:.1}s",
        o.audited, o.failed, o.elapsed_secs
    );
    Ok(())
}

fn cmd_check(source: Option<String>, out: String, command: Command) -> assay_core::Result<()> {
    let Command::Check {
        ruleset,
        limit,
        json,
        no_evidence,
        admission,
        thresholds,
        field_baseline,
        ids,
        id_file,
        prove,
        resume,
        csv,
    } = command
    else {
        unreachable!("run 的 match 保证变体匹配")
    };

    // `--csv` 简写在这一步展开成 `csv:` source 规格 + 结构化选项，与 `--source` 互斥。
    let (source, csv_opts) = resolve_csv(source, csv)?;

    // `--id` 与 `--id-file` 叠加：两边都按顺序收集，重复的只留一份
    // （重复不影响判定，但会让人以为「传了两遍就会查两遍」）。
    let ids = merge_ids(ids, id_file.as_deref())?;
    let plan = ArgPlan {
        source: source.as_deref(),
        limit,
        no_evidence,
        admission,
        thresholds: thresholds.as_deref(),
        field_baseline: field_baseline.as_deref(),
        ids: &ids,
        prove,
    };
    // `--json` 的契约：stdout 是**一个** JSON 文档，每个阶段一条事件。
    // 以前只有 ③ 打数组、前后还是中文——编排方得先剥人话再用正则捞数组，
    // 而「捞到的数组缺了哪几个阶段」它自己也不知道。
    let mut log = StageLog::new(OutputFormat::from_json_flag(json));
    // JSON 模式下把 core 的进度行关掉：stdout 只留那一个文档，
    // 否则调用方 `json.loads(stdout)` 会被「目录拉取完成」这类行顶掉。
    assay_core::ui::set_quiet(json);
    let items_path = Path::new(&out)
        .join("items.jsonl")
        .to_string_lossy()
        .to_string();
    let catalog_path = Path::new(&out)
        .join("catalog_snapshot.json")
        .to_string_lossy()
        .to_string();

    // 闭包包住整条流水线：失败时才能把错误挂到「当前阶段」的 `errors` 上。
    // 不包的话，Err 一路冒到 main 往 stderr 打一段，stdout 只剩半截 JSON。
    let outcome: assay_core::Result<()> = (|| {
        if let Some(msg) = plan.conflict() {
            return Err(assay_core::Error::Other(msg));
        }
        // 文件是否存在是 I/O，不是参数语义，放在纯校验之后查。
        if let Some(csv) = field_baseline.as_deref() {
            if !std::path::Path::new(csv).is_file() {
                return Err(assay_core::Error::Other(format!(
                    "字段基准 CSV 不存在: {csv}"
                )));
            }
        }
        // 尺子入口：把已有的 audit/report/checks/evidence/verify 串成一条命令。
        // 判定全在 core，这里只接力产物路径——与拆分跑单命令完全同一套口径。
        let rs = assay_core::checks::RuleSet::parse(&ruleset).ok_or_else(|| {
            assay_core::Error::Other(format!(
                "未知规则集 '{ruleset}'，可选：default / hard-facts / completeness"
            ))
        })?;
        let client =
            make_source_with_baseline(source.as_deref(), field_baseline.as_deref(), csv_opts)?;
        let o = audit::audit(
            &audit::AuditOptions {
                ids: (!ids.is_empty()).then(|| ids.clone()),
                resume,
                threads: 4,
                limit,
                out_dir: out.clone(),
                // `check` 是一把梭的判据入口，时间戳覆盖率过低时宁可先红一次；
                // 要放行走 `audit --allow-thin-catalog` 再接着跑后面的步骤。
                allow_thin_catalog: false,
            },
            client.as_ref(),
        )?;
        log.begin("audit");
        // 三类分开报。原来只有 failed 一个数，「网络断了」「平台改了返回结构」
        // 「平台根本没给样例」挤在一起，读者没法判断该重跑还是该改适配器。
        log.field(serde_json::json!({
            "audited": o.audited,
            "failed": o.failed,
            "failures": {
                "network": o.failures.network,
                "shape": o.failures.shape,
                "empty": o.failures.empty,
            },
        }));
        if !json {
            println!(
                "① 体检：audited={} 失败 {}（网络 {} / 形状 {} / 空 {}）",
                o.audited, o.failed, o.failures.network, o.failures.shape, o.failures.empty
            );
        }
        // 任意一类 >0 都算「这批不完整」：产物照写（回头看得到缺在哪），
        // 但退出码非 0。把「少了几条」当完整跑完，就是最典型的假绿。
        let partial = (o.failed > 0).then(|| {
            // 一段话说完，别用行尾反斜杠续行——续行会把缩进原样带进
            // 用户看到的报错里，中间多出一堆空白。
            let why = "产物已写出，但这批不能当「全部检查过」：\
                               网络类重跑可能补齐，形状类要改适配器，空类是平台没给数据";
            format!(
                "这批体检不完整：{} 条失败（网络 {} / 形状 {} / 空 {}）。{why}",
                o.failed, o.failures.network, o.failures.shape, o.failures.empty
            )
        });

        let summary = aggregate::aggregate(&items_path, &catalog_path, &out)?;
        log.begin("aggregate");
        log.field(serde_json::json!({
            "withPreview": summary["withPreview"],
            "schemaMismatch": summary["schemaMismatch"],
        }));
        if !json {
            println!(
                "② 聚合：withPreview={} schemaMismatch={}",
                summary["withPreview"], summary["schemaMismatch"]
            );
        }

        log.begin("checks");
        if json {
            // 规则集标识必须进产物：否则调用方拿到子集计数，却以为是 default 全表。
            log.field(serde_json::json!({
                "ruleset": rs.as_str(),
                "items": crate::term::checks_rows(&items_path, &catalog_path, rs)?,
            }));
        } else {
            println!("③ 检查项（规则集 {}）：", rs.as_str());
            print_checks(&items_path, &catalog_path, false, rs)?;
        }

        // 独立字段基准：声明取自外部目录 CSV，实际取自样例表头。
        // 产物和规则命中是同一批事实，读者可以拿 CSV 自己复核。
        if let Some(csv) = field_baseline.as_deref() {
            let items = audit::read_items(&items_path)?;
            let rep = field_baseline::report_from_items(csv, &items)?;
            std::fs::write(
                Path::new(&out).join("field_baseline.json"),
                serde_json::to_vec_pretty(&rep)?,
            )?;
            log.begin("fieldBaseline");
            log.field(serde_json::json!({
                "compared": rep.compared,
                "agreeing": rep.agreeing,
                "disagreeing": rep.disagreeing,
                "skipped": rep.skipped,
                "notFound": rep.not_found,
            }));
            if !json {
                println!(
                    "   字段基准：对照 {} 条，一致 {}，不一致 {}（无样例 {}，CSV 查不到 {}）",
                    rep.compared, rep.agreeing, rep.disagreeing, rep.skipped, rep.not_found
                );
            }
        }

        if !no_evidence {
            // 产品包第 5、6 项：确权预检卡 + 合规自查表。
            // 逐项事实 + 留白、不给结论的实现只在 `write_provenance` 一处。
            let items = audit::read_items(&items_path)?;
            let prov = write_provenance(&out, None)?;
            let manual = prov
                .rights
                .items
                .iter()
                .chain(prov.compliance.items.iter())
                .filter(|i| i.state == provenance::CheckState::Manual)
                .count();
            log.begin("provenance");
            log.field(serde_json::json!({
                "rights": prov.rights.items.len(),
                "compliance": prov.compliance.items.len(),
                "manual": manual,
            }));
            if !json {
                println!(
                    "④ 确权卡/合规表：{} / {} 项（留白 {} 项）",
                    prov.rights.items.len(),
                    prov.compliance.items.len(),
                    manual
                );
            }

            // 准入模式（应用层，默认关）：调用方阈值 → 逐份提示，非尺子结论。
            if admission {
                use assay_core::admission;
                use assay_core::checks;
                let cfg = admission::AdmissionConfig {
                    enabled: true,
                    thresholds_from_caller: thresholds.is_some(),
                    thresholds: match thresholds.as_deref() {
                        Some(s) => admission::parse_thresholds(s, rs)?,
                        None => std::collections::BTreeMap::new(),
                    },
                };
                let selected: Vec<_> = checks::ALL.iter().filter(|c| rs.contains(c)).collect();
                let mut results = Vec::with_capacity(items.len());
                for d in &items {
                    let facts = checks::Facts::of(d);
                    let hits: std::collections::BTreeMap<String, usize> = selected
                        .iter()
                        .map(|c| (c.id.to_string(), usize::from(checks::fires(c, &facts))))
                        .collect();
                    if let Some(r) = admission::evaluate(&cfg, rs, &hits)? {
                        results.push(r);
                    }
                }
                let adm_path = Path::new(&out).join("admission.json");
                std::fs::write(&adm_path, serde_json::to_vec_pretty(&results)?)?;
                log.begin("admission");
                log.field(serde_json::json!({
                    "flagged": results.len(),
                    "thresholdsFrom": if thresholds.is_some() { "caller" } else { "demo" },
                }));
                if !json {
                    println!(
                        "   准入提示（非尺子结论）：{} 份，阈值来源 {}",
                        results.len(),
                        if thresholds.is_some() {
                            "调用方"
                        } else {
                            "演示"
                        }
                    );
                }
            }

            let ev = evidence::capture_top(&items, items.len(), &out, client.as_ref(), 4)?;
            log.begin("evidence");
            log.field(serde_json::json!({
                "captured": ev.captured,
                "total": ev.total,
            }));
            if !json {
                println!("⑤ 证据封存：{}/{} 条", ev.captured, ev.total);
            }

            // 直接用纯函数，不调 gates::verify_evidence——后者会 process::exit，
            // 在这里会把「尺子」整条命令提前截断，连退出码都表达不了。
            let report = evidence::verify_index(
                &Path::new(&out).join("evidence.json"),
                &Path::new(&out).join("evidence"),
            )?;
            let bad = report.listed - report.matched;
            log.begin("verifyEvidence");
            log.field(serde_json::json!({
                "listed": report.listed,
                "matched": report.matched,
                "mismatched": bad,
            }));
            if !json {
                println!("⑥ 封条复核：{} / {} 份一致", report.matched, report.listed);
            }
            if !report.passed() {
                return Err(assay_core::Error::Other(format!(
                    "封条复核有 {bad} 份不一致"
                )));
            }

            // 可选：接着出 Lean 证明，这样同一个目录能直接 `pack` 出审计包。
            // 不加 --prove 就停在封条——Lean 不是每台机器都有，默认不强制。
            if prove {
                log.begin("proof");
                proof::require_lean()?;
                let o = proof::prove_top(&items, items.len(), &out, client.as_ref())?;
                log.field(serde_json::json!({
                    "theorems": o.theorems,
                    "entries": o.entries,
                    "shards": o.shards,
                    "skipped": o.skipped,
                    "passed": o.passed,
                }));
                if !json {
                    println!(
                        "⑦ 证明：{} 条定理 / {} 个数据集（{} 份分片），跳过 {} 条已记账，内核 {}",
                        o.theorems,
                        o.entries,
                        o.shards,
                        o.skipped,
                        if o.passed { "PASS" } else { "FAIL" }
                    );
                }
                if !o.passed {
                    return Err(assay_core::Error::Other(format!(
                        "Lean 内核未通过：\n{}",
                        o.lean_stdout
                    )));
                }
            }
        }
        if let Some(why) = partial {
            return Err(assay_core::Error::Other(why));
        }
        Ok(())
    })();

    match outcome {
        Ok(()) => {
            if json {
                println!("{}", log.finish(true));
            }
        }
        Err(e) => {
            if json {
                log.fail(&e.to_string());
                println!("{}", log.finish(false));
                // 文档已经按契约输出了，失败由退出码表达。
                // 再 `return Err` 会让 main 往 stderr 补一段，与 stdout 的文档不同步。
                std::process::exit(1);
            }
            return Err(e);
        }
    }
    Ok(())
}

fn cmd_explain(
    _source: Option<String>,
    out: String,
    top: usize,
    threads: usize,
    probe: bool,
    provider: Option<String>,
) -> assay_core::Result<()> {
    // `--provider` 只在解释层生效（主管道不调 AI）；非法值当场报错并列可选，
    // 不默默退回启发式——否则用户以为选了 DeepSeek，实际走的另一族协议。
    let provider = match provider.as_deref() {
        Some(s) => Some(assay_core::config::Provider::parse(s).ok_or_else(|| {
            assay_core::Error::Other(format!(
                "未知 --provider '{s}'，可选：{}",
                assay_core::config::Provider::ALL
                    .iter()
                    .map(|p| p.as_str())
                    .collect::<Vec<_>>()
                    .join(" / ")
            ))
        })?),
        None => None,
    };
    if probe {
        let r = explain::probe(provider)?;
        println!("提供商 {}", r.provider);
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
        provider,
    })?;
    println!(
        "解释层: {}/{} 条通过护栏，{:.1}s（模型 {}）",
        o.passed, o.total, o.elapsed_secs, o.model
    );
    Ok(())
}

fn cmd_evidence(
    source: Option<String>,
    out: String,
    top: usize,
    threads: usize,
) -> assay_core::Result<()> {
    let client = make_source(source.as_deref())?;
    let items = audit::read_items(&Path::new(&out).join("items.jsonl").to_string_lossy())?;
    let o = evidence::capture_top(&items, top, &out, client.as_ref(), threads)?;
    println!("证据包: {}/{} 条", o.captured, o.total);
    Ok(())
}

fn cmd_prove(source: Option<String>, out: String, top: usize) -> assay_core::Result<()> {
    proof::require_lean()?;
    let client = make_source(source.as_deref())?;
    let items = audit::read_items(&Path::new(&out).join("items.jsonl").to_string_lossy())?;
    let o = proof::prove_top(&items, top, &out, client.as_ref())?;
    // 「0 个数据集、0 条定理、PASS」是最坏的假绿：存证快照得由**同一个**
    // 适配器解析（D20），换了源就会一条都读不出来，却仍然打印 PASS。
    // 有样例却一条都没进证明，一定是适配器/快照对不上，宁可红。
    // 选择规则只有 `scoring::pick_top` 一份（不变量 5）：这里也不另写筛选，
    // 直接问它「这批会选出几条」，和 prove_top 用的是同一处判定。
    let with_preview = assay_core::scoring::pick_top(&items, usize::MAX).len();
    if let Some(msg) = vacuous_proof_error(o.entries, with_preview) {
        return Err(assay_core::Error::Other(msg));
    }
    println!(
                "定理 {} 条 / {} 个数据集 / {} 份分片 / 跳过 {} 条（明细 proofs_skipped.json），lean 校验: {}",
                o.theorems,
                o.entries,
                o.shards,
                o.skipped,
                if o.passed { "PASS" } else { "FAIL" }
            );
    if !o.passed {
        eprintln!("{}", o.lean_stdout);
        std::process::exit(1);
    }
    Ok(())
}

fn cmd_export(_source: Option<String>, out: String, command: Command) -> assay_core::Result<()> {
    let Command::Export {
        limit,
        dest,
        split,
        shards,
        snapshot_date,
        history,
        other_history,
        provenance,
    } = command
    else {
        unreachable!("run 的 match 保证变体匹配")
    };

    // 历史日志跟着产物目录走：默认 `<out>/history/summary.json`。
    let history_path = history.unwrap_or_else(|| format!("{out}/history/summary.json"));
    // 其它源的日志没有缺省值：给一份就嵌一份，不给就只导本批。
    let other_refs: Vec<&str> = other_history.iter().map(String::as_str).collect();
    // 确权卡同理：默认跟着这一批的产物目录，不从 CWD 借。
    let provenance_path = provenance.unwrap_or_else(|| format!("{out}/provenance.json"));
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
        explanations_path: Some(&Path::new(&out).join("explanations.json").to_string_lossy()),
        provenance_path: Some(&provenance_path),
        reports_dir: reports_dir.as_deref(),
        out_path: &dest,
        limit,
        snapshot_date: snapshot_date.as_deref(),
        history_path: Some(&history_path),
        other_history_paths: &other_refs,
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
    Ok(())
}

fn cmd_reports(
    _source: Option<String>,
    out: String,
    top: usize,
    dest: String,
    evidence_dir: Option<String>,
    no_explain: bool,
) -> assay_core::Result<()> {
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
    Ok(())
}

fn cmd_report_one(
    _source: Option<String>,
    out: String,
    id: String,
    to: Option<String>,
    evidence_dir: Option<String>,
) -> assay_core::Result<()> {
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
    Ok(())
}

fn cmd_policy_replay(
    _source: Option<String>,
    _out: String,
    data: String,
    policy: String,
    sample: usize,
    json: bool,
) -> assay_core::Result<()> {
    std::process::exit(policy_replay(
        &data,
        &policy,
        sample,
        OutputFormat::from_json_flag(json),
    ));
}

fn cmd_check_proofs(
    _source: Option<String>,
    _out: String,
    files: Vec<String>,
) -> assay_core::Result<()> {
    std::process::exit(check_proofs(&files));
}

fn cmd_verify_evidence(
    _source: Option<String>,
    _out: String,
    index: String,
    evidence_dir: String,
    json: bool,
) -> assay_core::Result<()> {
    std::process::exit(verify_evidence(
        &index,
        &evidence_dir,
        OutputFormat::from_json_flag(json),
    ));
}

fn cmd_verify_reports(
    _source: Option<String>,
    _out: String,
    index: String,
    reports_dir: String,
    evidence_dir: String,
    json: bool,
) -> assay_core::Result<()> {
    std::process::exit(verify_reports(&index, &reports_dir, &evidence_dir, json));
}

fn cmd_bundle_manifest(
    _source: Option<String>,
    _out: String,
    root: String,
    dest: Option<String>,
) -> assay_core::Result<()> {
    std::process::exit(bundle_manifest(&root, dest.as_deref()));
}

fn cmd_verify_bundle(
    _source: Option<String>,
    _out: String,
    root: String,
) -> assay_core::Result<()> {
    std::process::exit(verify_bundle(&root));
}

fn cmd_tamper(
    _source: Option<String>,
    out: String,
    file: Option<String>,
) -> assay_core::Result<()> {
    let path = file.unwrap_or_else(|| format!("{out}/TopProofs.lean"));
    tamper(&path)?;
    Ok(())
}

fn cmd_drift(_source: Option<String>, out: String, command: Command) -> assay_core::Result<()> {
    let Command::Drift {
        baseline,
        current,
        write_baseline,
        md_out,
        captured_at,
        commit,
        ratio_pp,
        lag_days,
        empty_rate,
    } = command
    else {
        unreachable!("run 的 match 保证变体匹配")
    };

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

fn cmd_history(
    _source: Option<String>,
    out: String,
    current: Option<String>,
    log: String,
    date: Option<String>,
) -> assay_core::Result<()> {
    let current = current.unwrap_or_else(|| format!("{out}/summary.json"));
    let summary = read_json_value(&current)
        .ok_or_else(|| assay_core::Error::Other(format!("缺少 {current}")))?;
    let date = match date {
        Some(d) => d,
        None => date_of_run(&current)?,
    };
    let platform = platform_of_run(&current)?;
    // 缺字段说明这份 summary 不是本工具的产物；不猜、不补 0。
    let point =
        history::Point::from_summary(&date, &summary, Some(&platform)).ok_or_else(|| {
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
    Ok(())
}

fn cmd_completions(_source: Option<String>, _out: String, shell: String) -> assay_core::Result<()> {
    use clap::CommandFactory;
    let sh = match shell.as_str() {
        "bash" => clap_complete::Shell::Bash,
        "zsh" => clap_complete::Shell::Zsh,
        "fish" => clap_complete::Shell::Fish,
        other => {
            eprintln!("错误: 不认识的 shell「{other}」：只支持 bash / zsh / fish");
            std::process::exit(2);
        }
    };
    let mut cmd = Cli::command();
    clap_complete::generate(sh, &mut cmd, "assay", &mut std::io::stdout());
    Ok(())
}

fn cmd_diff(_source: Option<String>, _out: String, a: String, b: String) -> assay_core::Result<()> {
    let report = match diff::compare_dirs(&a, &b) {
        Ok(r) => r,
        Err(e) => {
            // 比不了就给 2，不给 0：「没比成」和「比过且一致」必须能分开。
            eprintln!("错误: {e}");
            std::process::exit(2);
        }
    };
    println!("A {a}");
    println!("B {b}");
    print!("{}", report.to_text());
    std::process::exit(report.exit_code());
}

fn cmd_pack(
    _source: Option<String>,
    out: String,
    dest: Option<String>,
    captured_at: Option<String>,
    commit: Option<String>,
    sign: Option<String>,
) -> assay_core::Result<()> {
    // 基准日只有一个来源：`--captured-at` 或产物自己的 run.json。
    // 两者都没有就报错，不拿「今天」顶上——包名会写着一个它没采过的日期。
    let captured_at = match captured_at {
        Some(d) => d,
        None => captured_date_of(&out)?,
    };
    let dest = dest.unwrap_or_else(|| format!("dist/assay-audit-{captured_at}.tar.gz"));
    let signer = sign.as_deref().map(|key| GpgSigner { key });
    let o = pack::pack(&pack::PackOptions {
        out_dir: &out,
        dest: &dest,
        captured_at: &captured_at,
        commit: commit.as_deref(),
        signer: signer.as_ref().map(|s| s as &dyn pack::Signer),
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
    println!(
        "  验：tar xzf {dest} && cd assay-audit-{captured_at} && shasum -a 256 -c MANIFEST.sha256"
    );
    match &o.signed {
        Some(s) => {
            println!(
                "  签发：{}（密钥 {}）",
                s.sig_path.display(),
                if s.key.is_empty() { "-" } else { &s.key }
            );
            println!("  验签：gpg --verify {} {dest}", s.sig_path.display());
            println!("  把两个文件一起发给对方——只发包、不发 .asc，等于没签。");
        }
        None => {
            println!("  未签发：包内已写明这一点（哈希证明「没被改」，不证明「谁给的」）");
            println!("  要来源保证：重跑加 `--sign <GPG 密钥>`");
        }
    }
    Ok(())
}

fn cmd_kit(
    _source: Option<String>,
    out: String,
    dest: Option<String>,
    ids: Vec<String>,
    id_file: Option<String>,
    commit: Option<String>,
) -> assay_core::Result<()> {
    let ids = merge_ids(ids, id_file.as_deref())?;
    // 基准日只从产物推，不拿「今天」顶上：包名写着一个它没采过的日期，
    // 之后所有引用都会跟着错（pack 踩过同一个坑，见 D26）。
    let captured_at = captured_date_of(&out)?;
    let dest = dest.unwrap_or_else(|| format!("dist/assay-kit-{captured_at}"));
    let o = build_kit(&out, &dest, &ids, commit.as_deref(), &captured_at)?;
    println!("复算包 → {dest}");
    println!(
        "  {} 条数据 / {} 个文件；原始字节 {:.1} KB；不含可执行文件",
        o.entries,
        o.files,
        o.bytes as f64 / 1024.0
    );
    // 这两行就是转给对方的话，别让人再去翻文档里找命令。
    println!("  验：cd {dest} && shasum -a 256 -c MANIFEST.sha256");
    println!("  算：按 RECOMPUTE.md 第二步复算封条（只用 cat / printf / shasum）");
    Ok(())
}

fn cmd_checks(
    _source: Option<String>,
    out: String,
    items: Option<String>,
    catalog: Option<String>,
    json: bool,
    ruleset: String,
) -> assay_core::Result<()> {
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
    Ok(())
}

fn cmd_provenance(
    _source: Option<String>,
    out: String,
    items: Option<String>,
) -> assay_core::Result<()> {
    let prov = write_provenance(&out, items.as_deref())?;
    let manual = prov
        .rights
        .items
        .iter()
        .chain(prov.compliance.items.iter())
        .filter(|i| i.state == provenance::CheckState::Manual)
        .count();
    println!(
        "确权卡 {} 项 / 合规表 {} 项（留白 {} 项）→ {out}/provenance.json",
        prov.rights.items.len(),
        prov.compliance.items.len(),
        manual
    );
    Ok(())
}

fn cmd_eval(
    _source: Option<String>,
    out: String,
    file: Option<String>,
    items: Option<String>,
    catalog: Option<String>,
    json: bool,
) -> assay_core::Result<()> {
    let file = file.unwrap_or_else(|| format!("{out}/explanations.json"));
    let items_path = items.unwrap_or_else(|| format!("{out}/items.jsonl"));
    let catalog_path = catalog.unwrap_or_else(|| format!("{out}/catalog_snapshot.json"));
    let report = run_eval(&file, &items_path, &catalog_path)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        print_eval_summary(&report);
    }
    Ok(())
}

/// 构建评测台的事实字典：id → 解释层能看到的事实。
///
/// 完全复用生产路径的函数——`load_catalog` / `lag_days`（aggregate）与 `facts_for`（explain），
/// 不在 CLI 里另写一遍部门截取或滞后计算。差一点，评测出的失败分布就和线上对不上。
/// 写确权预检卡与合规自查表到 `<out>/provenance.json`。
///
/// `check` 与 `provenance` 子命令共用这一份实现：两处各写一遍的话，
/// 「哪些项留白、声明怎么勾」迟早会分叉，而分叉的表现只是产物悄悄变样。
///
/// 声明口径：平台标了来源与开放级别就算「已标注」，授权声明默认「未提供」——
/// 工具不替人宣称有授权。
fn write_provenance(
    out: &str,
    items: Option<&str>,
) -> assay_core::Result<assay_core::provenance::Provenance> {
    let items_path = items.map_or_else(|| format!("{out}/items.jsonl"), str::to_string);
    let items = audit::read_items(&items_path)?;
    let decl = provenance::Declarations {
        source_declared: true,
        open_level_declared: true,
        authorization_declared: false,
    };
    let prov = provenance::build(&items, &decl)?;
    std::fs::write(
        Path::new(out).join("provenance.json"),
        provenance::to_json(&prov)?,
    )?;
    Ok(prov)
}

/// 从 items + catalog 重建事实字典（评测用）。
fn build_eval_facts(items_path: &str, catalog_path: &str) -> assay_core::Result<eval::FactsMap> {
    let all = audit::read_items(items_path)?;
    // load_catalog 对「文件不存在 / 坏 JSON」都静默返回空 vec——生产的 explain 能容忍
    // （只是少一列滞后），但评测台不行：滞后天数缺失会让事实字典和生产不一致，
    // 评测结果悄悄偏掉却没有任何提示。这里显式挡住。
    if !std::path::Path::new(catalog_path).exists() {
        return Err(assay_core::Error::Other(format!(
            "评测台需要目录快照来重建滞后天数，但找不到 {catalog_path}"
        )));
    }
    let catalog = aggregate::load_catalog(catalog_path)?;
    if catalog.is_empty() {
        return Err(assay_core::Error::Other(format!(
            "{catalog_path} 解析出 0 条目录记录，无法重建事实字典"
        )));
    }
    // 基准日与生产路径同源：这一批的 `run.json`。少了它，评测台重算出的滞后天数
    // 和线上不是一把尺子，而评测结果看不出这种偏差。
    let dir = std::path::Path::new(items_path)
        .parent()
        .map(std::path::Path::to_path_buf)
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    let base = aggregate::base_date_of(&dir.join("run.json").to_string_lossy())?;
    let lags: std::collections::HashMap<String, i64> = catalog
        .iter()
        .filter_map(|r| {
            r.update_time
                .as_deref()
                .and_then(|t| aggregate::lag_days(t, base))
                .map(|d| (r.id.clone(), d))
        })
        .collect();
    Ok(all
        .into_iter()
        .map(|d| (d.id.clone(), explain::facts_for(&d, &lags)))
        .collect())
}

/// 读 explanations.json → 用同一把尺子重判 → 汇总。
fn run_eval(
    file: &str,
    items_path: &str,
    catalog_path: &str,
) -> assay_core::Result<eval::EvalReport> {
    let text = std::fs::read_to_string(file)
        .map_err(|e| assay_core::Error::Other(format!("读不到 {file}：{e}")))?;
    let v: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| assay_core::Error::Other(format!("{file} 不是合法 JSON：{e}")))?;
    let items = v
        .get("items")
        .and_then(|x| x.as_array())
        .ok_or_else(|| assay_core::Error::Other(format!("{file} 缺少 items 数组")))?;
    let inputs: Vec<eval::EvalInput> = items
        .iter()
        .map(|it| eval::EvalInput {
            id: it
                .get("id")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
            name: it
                .get("name")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
            text: it
                .get("text")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
            status: it
                .get("status")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
        })
        .collect();
    let facts = build_eval_facts(items_path, catalog_path)?;
    Ok(eval::evaluate(&inputs, &facts))
}

/// 人话摘要：先给总数与一致率，再列失败分布。
fn print_eval_summary(r: &eval::EvalReport) {
    println!(
        "AI 评测：{} 条，重判通过 {} / 不合格 {} / 空 {} / 缺 facts {}",
        r.total, r.pass, r.rejected, r.error, r.missing_facts
    );
    println!(
        "与生产记录一致：{} / {}（{:.1}%）",
        r.agrees,
        r.total,
        if r.total == 0 {
            0.0
        } else {
            r.agrees as f64 * 100.0 / r.total as f64
        }
    );
    println!("失败分布：");
    for (reason, n) in &r.by_reason {
        println!("  {reason:<18} {n}");
    }
    // 把不一致的条目点出来，方便回看是尺子变了还是产物变了。
    let mismatches: Vec<&eval::EvalRow> = r.rows.iter().filter(|row| !row.agrees).collect();
    if !mismatches.is_empty() {
        println!("不一致条目（前 10）：");
        for row in mismatches.iter().take(10) {
            println!("  {}  记录={} 重判={}", row.id, row.recorded, row.verdict);
        }
    }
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

// ── 第三方复算最小包 ────────────────────────────────────────────
//
// 审计包是「一批产物的搬运工」：适合归档，但重几十兆，还夹着一整套判定结论。
// 对方若只想验**一条结论**，最小的一套其实是三样东西：
// **原始字节 + 一份清单 + 一段能照抄的命令**。
//
// 这个包里没有可执行文件、没有我们的代码，封条的合成顺序只用
// `cat` / `printf` / `shasum` 就能复现——所以「装不了 Rust」不再是一道门槛。
//
// 有一条硬规矩：进包前拿索引里记的封条**重算一遍**，对不上就整单失败。
// 允许「包里的封条和索引不一样」等于把不一致搬进了交付物，
// 而对方只会看包里那份——那才是最难发现的一种假。

#[derive(Debug)]
pub(crate) struct KitOutcome {
    pub entries: usize,
    pub files: usize,
    pub bytes: u64,
}

/// 一条数据的进包计划：原始字节的落地路径、字节数、应当对上的封条。
struct KitEntry {
    id: String,
    name: String,
    safe: String,
    detail_bytes: usize,
    preview_bytes: usize,
    seal: String,
}

fn sha256_hex(bytes: &[u8]) -> String {
    evidence::hex(&Sha256::digest(bytes))
}

fn read_evidence_index(out: &str) -> assay_core::Result<Vec<EvidenceEntry>> {
    let path = Path::new(out).join("evidence.json");
    let raw = std::fs::read(&path).map_err(|e| {
        assay_core::Error::Unusable(format!(
            "读不了 {}：{e}。复算包要搬原始字节，先跑 `assay evidence` 生成证据",
            path.display()
        ))
    })?;
    let v: serde_json::Value = serde_json::from_slice(&raw)?;
    let items = v.get("items").cloned().unwrap_or(serde_json::Value::Null);
    let entries: Vec<EvidenceEntry> = serde_json::from_value(items).map_err(|e| {
        assay_core::Error::Unusable(format!("{} 的 items 不是证据条目：{e}", path.display()))
    })?;
    if entries.is_empty() {
        // 空索引 → 空包 → `shasum -c` 在空清单上「通过」。这正是零集合上的假绿。
        return Err(assay_core::Error::Unusable(format!(
            "{} 里一条证据都没有。空包会在空清单上「验证通过」，但那什么都没证明——\
             先跑 `assay evidence` 再打包",
            path.display()
        )));
    }
    Ok(entries)
}

/// 生成复算包：`raw/<id>/{detail,preview}.json` + `seals.txt` + 清单 + 说明。
pub(crate) fn build_kit(
    out: &str,
    dest: &str,
    ids: &[String],
    commit: Option<&str>,
    captured_at: &str,
) -> assay_core::Result<KitOutcome> {
    let all = read_evidence_index(out)?;
    let picked: Vec<&EvidenceEntry> = if ids.is_empty() {
        all.iter().collect()
    } else {
        let mut missing: Vec<String> = Vec::new();
        let mut hit: Vec<&EvidenceEntry> = Vec::new();
        for id in ids {
            match all.iter().find(|e| &e.id == id) {
                Some(e) => hit.push(e),
                None => missing.push(id.clone()),
            }
        }
        if !missing.is_empty() {
            // 缺一条就整单失败：少打一条的包看起来「完整」，验的人不会去数少了谁。
            return Err(assay_core::Error::Unusable(format!(
                "这些 id 不在证据索引里：{}。先确认它们真的抓过证据（`assay evidence --id`）",
                missing.join(" ")
            )));
        }
        hit
    };

    let mut entries: Vec<KitEntry> = picked
        .iter()
        .map(|e| KitEntry {
            id: e.id.clone(),
            name: e.name.clone(),
            safe: assay_core::util::safe_id(&e.id),
            detail_bytes: e.detail_bytes,
            preview_bytes: e.preview_bytes,
            seal: e.sha256.clone(),
        })
        .collect();
    entries.sort_by(|a, b| a.id.cmp(&b.id));

    std::fs::create_dir_all(dest)
        .map_err(|e| assay_core::Error::Other(format!("建目录 {dest} 失败：{e}")))?;

    let mut seals_txt = String::new();
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut bytes_total: u64 = 0;

    for e in &entries {
        let src_dir = Path::new(out).join("evidence").join(&e.safe);
        let detail_path = src_dir.join("detail.json");
        let preview_path = src_dir.join("preview.json");
        let detail = std::fs::read(&detail_path).map_err(|err| {
            assay_core::Error::Unusable(format!("读不了 {}：{err}", detail_path.display()))
        })?;
        let preview = std::fs::read(&preview_path).map_err(|err| {
            assay_core::Error::Unusable(format!("读不了 {}：{err}", preview_path.display()))
        })?;

        // 索引自己说的字节数先对一遍：索引写 300 字节、文件是 299，说明索引和落盘不是
        // 同一次动作。这种不一致进包之后就再也看不出来了。
        if detail.len() != e.detail_bytes || preview.len() != e.preview_bytes {
            return Err(assay_core::Error::Unusable(format!(
                "{} 的字节数与索引不符（detail {} 对 {}、preview {} 对 {}）：\
                 证据目录和 evidence.json 不是同一次动作的产物",
                e.id,
                detail.len(),
                e.detail_bytes,
                preview.len(),
                e.preview_bytes
            )));
        }

        // 封条必须能由这两份字节算回来。对不上就停：包里的「结论」和「字节」已经不一致了。
        let seal = evidence::evidence_sha256(&detail, &preview);
        if seal != e.seal {
            return Err(assay_core::Error::Unusable(format!(
                "{} 的封条对不上：索引写 {}，按包内字节算出来是 {}。\
                 要么证据被动过、要么索引被改过——两种都不许打包",
                e.id, e.seal, seal
            )));
        }

        bytes_total += (detail.len() + preview.len()) as u64;
        seals_txt.push_str(&format!("{seal}  {}\n", e.id));
        files.push((format!("raw/{}/detail.json", e.safe), detail));
        files.push((format!("raw/{}/preview.json", e.safe), preview));
    }

    files.push(("seals.txt".to_string(), seals_txt.into_bytes()));
    // 复算说明也进清单：它是包里唯一教人怎么做的文件，被改过同样得红。
    files.push((
        "RECOMPUTE.md".to_string(),
        recompute_doc(out, captured_at, commit, entries.first(), entries.len()).into_bytes(),
    ));

    // 落盘原始字节：**逐字节照搬**，不做任何序列化往返。
    for (rel, body) in &files {
        let p = Path::new(dest).join(rel);
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir).map_err(|e| {
                assay_core::Error::Other(format!("建目录 {} 失败：{e}", dir.display()))
            })?;
        }
        std::fs::write(&p, body)
            .map_err(|e| assay_core::Error::Other(format!("写不到 {}：{e}", p.display())))?;
    }

    // 清单：每条数据的封条 + 每个文件的字节数与哈希。顺序固定 = 两次打包字节一致。
    let entry_json: Vec<serde_json::Value> = entries
        .iter()
        .map(|e| {
            serde_json::json!({
                "id": e.id,
                "name": e.name,
                "detailBytes": e.detail_bytes,
                "previewBytes": e.preview_bytes,
                "seal": e.seal,
                "files": [
                    format!("raw/{}/detail.json", e.safe),
                    format!("raw/{}/preview.json", e.safe),
                ],
            })
        })
        .collect();
    let file_json: Vec<serde_json::Value> = files
        .iter()
        .map(|(rel, body)| {
            serde_json::json!({
                "path": rel,
                "bytes": body.len(),
                "sha256": sha256_hex(body),
            })
        })
        .collect();
    let manifest = serde_json::json!({
        "kit": 1,
        "capturedAt": captured_at,
        "sealAlgo": evidence::SEAL_ALGO_V1,
        "source": { "out": out, "commit": commit },
        "note": "封条 = SHA-256(detail 字节 ‖ \"\\n--split--\\n\" ‖ preview 字节)。\
                 这个包不含可执行文件；按 RECOMPUTE.md 用系统 shasum 即可复算。",
        "entries": entry_json,
        "files": file_json,
    });
    let manifest_text = serde_json::to_string_pretty(&manifest)?;
    let manifest_path = Path::new(dest).join("MANIFEST.json");
    std::fs::write(&manifest_path, manifest_text.as_bytes()).map_err(|e| {
        assay_core::Error::Other(format!("写不到 {}：{e}", manifest_path.display()))
    })?;

    // 标准 shasum 清单。`MANIFEST.json` 自己也在里面——最后一条，覆盖前面全部的链。
    let mut lines: Vec<String> = files
        .iter()
        .map(|(rel, body)| format!("{}  {rel}", sha256_hex(body)))
        .collect();
    lines.push(format!(
        "{}  MANIFEST.json",
        sha256_hex(manifest_text.as_bytes())
    ));
    lines.sort();
    let sha_path = Path::new(dest).join("MANIFEST.sha256");
    std::fs::write(&sha_path, format!("{}\n", lines.join("\n")))
        .map_err(|e| assay_core::Error::Other(format!("写不到 {}：{e}", sha_path.display())))?;

    let recompute = recompute_doc(out, captured_at, commit, entries.first(), entries.len());
    let md_path = Path::new(dest).join("RECOMPUTE.md");
    std::fs::write(&md_path, recompute)
        .map_err(|e| assay_core::Error::Other(format!("写不到 {}：{e}", md_path.display())))?;

    Ok(KitOutcome {
        entries: entries.len(),
        // +2 = MANIFEST.json / MANIFEST.sha256（`files` 里已含 raw/、seals.txt、RECOMPUTE.md）
        files: files.len() + 2,
        bytes: bytes_total,
    })
}

/// 复算说明。**命令必须是能直接照抄的**：带占位符的「把 id 换成你的」等于没给。
fn recompute_doc(
    out: &str,
    captured_at: &str,
    commit: Option<&str>,
    example: Option<&KitEntry>,
    total: usize,
) -> String {
    let one = match example {
        Some(e) => format!(
            "只想验一条，把 `<id>` 换成 `{id}`：\n\n\
             ```sh\n\
             (cat raw/{safe}/detail.json; printf '\\n--split--\\n'; cat raw/{safe}/preview.json) \\\n\
             \x20 | shasum -a 256\n\
             ```\n\n\
             输出要与 `seals.txt` 里 `{id}` 那一行的哈希相同。",
            id = e.id,
            safe = e.safe
        ),
        None => String::new(),
    };
    format!(
        "# 复算说明（第三方，不需要装我们的东西）\n\n\
         这个包里没有可执行文件，也没有我们的判定代码。所有检查只用系统自带命令：\n\
         `shasum`（macOS / Linux）、`cat`、`printf`、`diff`。\n\n\
         ## 包里有什么\n\n\
         | 路径 | 是什么 |\n\
         |---|---|\n\
         | `raw/<id>/detail.json` | 平台详情接口的原始响应字节，未经重新序列化 |\n\
         | `raw/<id>/preview.json` | 表头 + 样例接口的原始响应字节 |\n\
         | `seals.txt` | 每条数据的合成封条，格式 `<64 位十六进制>  <id>` |\n\
         | `MANIFEST.json` | 每条数据的字节数、封条；每个文件的字节数、哈希；来源与基准日 |\n\
         | `MANIFEST.sha256` | 标准 shasum 清单，覆盖上面所有文件（含 `MANIFEST.json` 自己） |\n\n\
         本包共 {total} 条数据。来源目录 `{out}`，基准日 {captured_at}，commit {}。\n\n\
         ## 第一步：字节没被改过\n\n\
         ```sh\n\
         shasum -a 256 -c MANIFEST.sha256\n\
         ```\n\n\
         每一行都要以 `OK` 结尾。Linux 把 `shasum -a 256` 换成 `sha256sum`，输出格式一致。\n\
         任何一行 `FAILED`，就是那个文件被改过——**先别往下走**，先把文件名发回来。\n\n\
         ## 第二步：自己复算封条（这一步才叫复算）\n\n\
         封条 = `SHA-256(detail 的字节 ‖ \"\\n--split--\\n\" ‖ preview 的字节)`。\n\
         顺序不能换：先 detail、再分隔符、最后 preview。\n\n\
         ```sh\n\
         for d in raw/*/; do\n\
         \x20 id=$(basename \"$d\")\n\
         \x20 got=$( (cat \"$d/detail.json\"; printf '\\n--split--\\n'; cat \"$d/preview.json\") \\\n\
         \x20   | shasum -a 256 | cut -d' ' -f1 )\n\
         \x20 printf '%s  %s\\n' \"$got\" \"$id\"\n\
         done | sort > /tmp/got.txt\n\
         sort seals.txt | diff - /tmp/got.txt && echo \"全部一致\"\n\
         ```\n\n\
         没有输出、并打印「全部一致」，说明每一条封条都能从原始字节独立算回来。\n\n\
         {one}\n\n\
         ## 它能证明什么、不能证明什么\n\n\
         - **能**：包内每个字节没被动过；每条封条与原始字节一致；我们给你的结论不是\n\
         \x20 另写一份、而是从这两份字节算出来的。\n\
         - **不能**：平台数据本身是真的（哈希钉的是抓取时点）；\n\
         \x20 我们的判定口径对不对（列数怎么数、什么算空值，见仓库里的规则说明）；\n\
         \x20 这一批之外还有什么（这是本批的完整清单，不是平台的完整目录）。\n\n\
         ## 对不上怎么办\n\n\
         1. 第一步就 `FAILED`：那个文件被改过，或下载不完整。\n\
         2. 第一步全绿、第二步不一致：清单与封条不是同一次生成的——这是我们的错，\n\
         \x20 把 `diff` 的输出发回来，我们按新跑批纠正，**不改历史产物**。\n\
         3. Windows：第一步可以用 `Get-FileHash` 逐文件比对；第二步需要 Git Bash 或 WSL，\n\
         \x20 PowerShell 的管道不是字节级的 `cat`。\n",
        commit.unwrap_or("未记录"),
    )
}

fn read_json_value(path: &str) -> Option<serde_json::Value> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

/// 这一轮跑批的日期：优先 `<summary 同目录>/run.json` 的 `capturedAt`。
///
/// 不用「今天」当默认值：补跑旧快照时「今天」会把横轴写成错的日期，
/// 而且这个错误没有任何报错——图上只是多了一个不该有的点。
/// 从产物目录的 `run.json` 推基准日（`pack` 用）。
///
/// 和 `history` 的 `date_of_run` 读同一个字段：产物自己记着它是哪天抓的，
/// 人再抄一遍就有抄错的可能（12-05 实际发生：run.json 12-05、包名 12-04）。
fn captured_date_of(out: &str) -> assay_core::Result<String> {
    let run = Path::new(out).join("run.json");
    let ts = read_json_value(&run.to_string_lossy())
        .and_then(|v| v["capturedAt"].as_str().map(str::to_string));
    match ts.as_deref().and_then(|s| s.get(..10)).map(str::to_string) {
        Some(d) if assay_core::history::is_iso_date(&d) => Ok(d),
        _ => Err(assay_core::Error::Other(format!(
            "推不出基准日：{} 里没有合法的 capturedAt；             用 --captured-at YYYY-MM-DD 指定，别用「今天」——             包名会写着一个它没采过的日期。",
            run.display()
        ))),
    }
}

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

/// 这一轮的源身份：`run.json` 的 `platform`。
///
/// 历史日志按源分开攒，写入前要能说出「这一轮属于哪个源」。拿不到就直接报错，
/// 不写「未标注」——那条记录以后没人能判断它属于谁，而曲线一混就再也分不开。
fn platform_of_run(current: &str) -> assay_core::Result<String> {
    let dir = Path::new(current).parent().unwrap_or(Path::new("."));
    let run = dir.join("run.json");
    read_json_value(&run.to_string_lossy())
        .and_then(|v| v["platform"].as_str().map(str::trim).map(str::to_string))
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            assay_core::Error::Other(format!(
                "说不清这一轮的源：{} 里没有 platform。历史日志按源分开攒，写之前必须知道属于哪个源。",
                run.display()
            ))
        })
}

/// 读一批 `data.json` 的行，按候选政策重放，打印翻面。
///
/// 只读不写：重放是「改政策前先看一眼影响面」，不该顺手改产物。退出码：
/// 0 正常（有没有翻面都是 0）/ 3 政策对不上登记表 / 1 读文件失败。
fn policy_replay(data: &str, policy_path: &str, sample: usize, fmt: OutputFormat) -> i32 {
    use assay_core::policy::{self, RowFacts};

    let raw = match std::fs::read_to_string(policy_path) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("读不到候选政策 {policy_path}：{e}");
            return 1;
        }
    };
    let cand: policy::Policy = match serde_json::from_str(&raw) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("候选政策不是合法 JSON：{e}");
            return 1;
        }
    };
    if let Err(e) = cand.validate() {
        eprintln!("{e}");
        return 3;
    }

    let raw = match std::fs::read_to_string(data) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("读不到 {data}：{e}");
            return 1;
        }
    };
    let v: serde_json::Value = match serde_json::from_str(&raw) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("{data} 不是合法 JSON：{e}");
            return 1;
        }
    };
    let rows: Vec<RowFacts> = v["datasets"]
        .as_array()
        .map(|a| a.iter().filter_map(row_facts).collect())
        .unwrap_or_default();
    if rows.is_empty() {
        eprintln!("{data} 里没有可重放的条目（缺 datasets 或缺字段）");
        return 1;
    }

    let impacts = policy::replay(&rows, &cand, sample);
    if fmt == OutputFormat::Json {
        let out: Vec<_> = impacts
            .iter()
            .map(|i| {
                serde_json::json!({
                    "rule": i.rule_id,
                    "before": i.before,
                    "after": i.after,
                    "samples": i.samples,
                })
            })
            .collect();
        let payload = serde_json::json!({
            "total": rows.len(),
            "candidate": cand.digest,
            "current": policy::Policy::current().digest,
            "rules": out,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&payload).unwrap_or_default()
        );
    } else {
        print!("{}", policy::render(&impacts, rows.len(), &cand.digest));
        if cand.digest == policy::Policy::current().digest {
            println!("（候选与当前政策指纹相同，翻面为 0 是预期的。）");
        }
    }
    0
}

/// 把 `data.json` 的一行还原成重放事实。缺字段的行跳过而不是当 0。
fn row_facts(v: &serde_json::Value) -> Option<assay_core::policy::RowFacts> {
    use assay_core::scoring::SchemaKind;
    let id = v["id"].as_str()?.to_string();
    let kind = match v["schemaKind"].as_str()? {
        "一致" => SchemaKind::Consistent,
        "列数不一致" => SchemaKind::ColumnCount,
        "字段集合不一致" => SchemaKind::FieldSet,
        "仅命名不一致" => SchemaKind::NamingOnly,
        _ => SchemaKind::NoSample,
    };
    Some(assay_core::policy::RowFacts {
        name: v["name"].as_str().unwrap_or("").to_string(),
        id,
        schema_kind: kind,
        all_empty_cols: v["allEmptyCols"].as_u64().unwrap_or(0) as usize,
        empty_rate: v["emptyRate"].as_f64().unwrap_or(0.0),
        desc_len: v["descLen"].as_u64().unwrap_or(0) as usize,
        has_preview: v["hasPreview"].as_u64().unwrap_or(0) == 1,
        sample_rows: v["sampleRows"].as_u64().unwrap_or(0) as usize,
        stopped: v["stopped"].as_bool().unwrap_or(false),
        overdue: v["overdue"].as_bool().unwrap_or(false),
    })
}

#[cfg(test)]
mod policy_tests {
    use super::*;

    #[test]
    fn row_facts_reads_every_field_the_rules_need() {
        let v = serde_json::json!({
            "id": "A==", "name": "某局", "schemaKind": "列数不一致",
            "allEmptyCols": 2, "emptyRate": 0.75, "descLen": 3,
            "hasPreview": 0, "sampleRows": 0, "stopped": true, "overdue": true
        });
        let r = row_facts(&v).expect("齐字段应当能读");
        assert_eq!(r.id, "A==");
        assert_eq!(r.schema_kind, assay_core::scoring::SchemaKind::ColumnCount);
        assert_eq!(r.all_empty_cols, 2);
        assert!(!r.has_preview);
        assert!(r.stopped && r.overdue);
        // 空值率是原值，不在读取时按阈值折成布尔。
        assert!((r.empty_rate - 0.75).abs() < f64::EPSILON);
    }

    #[test]
    fn row_facts_skips_rows_without_id_or_kind() {
        assert!(row_facts(&serde_json::json!({"schemaKind": "一致"})).is_none());
        assert!(row_facts(&serde_json::json!({"id": "x"})).is_none());
    }

    #[test]
    fn unknown_schema_label_falls_back_to_no_sample() {
        let r = row_facts(&serde_json::json!({"id": "x", "schemaKind": "别的写法"})).unwrap();
        assert_eq!(r.schema_kind, assay_core::scoring::SchemaKind::NoSample);
    }
}

#[cfg(test)]
mod eval_tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp_dir(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "assay-eval-{tag}-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&p).unwrap();
        p
    }

    /// items.jsonl 一行：一个干净数据集。
    fn write_items(dir: &Path, id: &str) {
        let one = serde_json::json!({
            "id": id,
            "name": "测试数据集",
            "declaredColumns": ["a", "b"],
            "declaredCols": 4,
            "sampleCols": 3,
            "sampleRows": 5,
            "emptyRate": 0.1256,
            "allEmptyCols": 1,
            "descLen": 20,
            "updateCycle": "7",
        });
        fs::write(dir.join("items.jsonl"), format!("{one}\n")).unwrap();
        // 评测台要从同一份 `run.json` 取基准日，才能和生产用同一把尺子算滞后天数。
        // 没有它，`build_eval_facts` 会直接报错——这不是可以省掉的夹具。
        fs::write(
            dir.join("run.json"),
            r#"{"capturedAt":"2026-11-14T00:00:00+08:00"}"#,
        )
        .unwrap();
    }

    fn write_catalog(dir: &Path, id: &str) {
        let cat = serde_json::json!([{
            "id": id,
            "sourceName": "测试",
            "privateDept": "浙江省/测试局",
            "updateTime": "2025-01-01 08:00:00",
        }]);
        fs::write(dir.join("catalog.json"), cat.to_string()).unwrap();
    }

    fn write_explanations(dir: &Path, id: &str, text: &str, status: &str) {
        let v = serde_json::json!({
            "total": 1,
            "passed": if status == "pass" { 1 } else { 0 },
            "items": [{"id": id, "name": "测试数据集", "text": text, "status": status}],
        });
        fs::write(dir.join("explanations.json"), v.to_string()).unwrap();
    }

    const GOOD: &str = "这份数据的字段说明不够完整，建议补齐后再对外发布，避免使用者误判。";

    /// 端到端：IO 编排正确，干净解读重判 pass 且与生产一致。
    #[test]
    fn run_eval_maps_and_rejudges_clean_explanation() {
        let dir = tmp_dir("clean");
        let id = "d1";
        write_items(&dir, id);
        write_catalog(&dir, id);
        write_explanations(&dir, id, GOOD, "pass");
        let r = run_eval(
            &dir.join("explanations.json").to_string_lossy(),
            &dir.join("items.jsonl").to_string_lossy(),
            &dir.join("catalog.json").to_string_lossy(),
        )
        .unwrap();
        assert_eq!(r.total, 1);
        assert_eq!(r.pass, 1);
        assert_eq!(r.agrees, 1);
        assert_eq!(r.rows[0].id, id);
        assert!(r.rows[0].agrees);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// 注入越界数字：重判 illegal_number，与记录的 pass 不一致。
    #[test]
    fn run_eval_catches_fabricated_number() {
        let dir = tmp_dir("bad");
        let id = "d1";
        write_items(&dir, id);
        write_catalog(&dir, id);
        write_explanations(
            &dir,
            id,
            "这份数据有382条记录，声明四列实际只有三列，建议核对后再用。",
            "pass",
        );
        let r = run_eval(
            &dir.join("explanations.json").to_string_lossy(),
            &dir.join("items.jsonl").to_string_lossy(),
            &dir.join("catalog.json").to_string_lossy(),
        )
        .unwrap();
        assert_eq!(r.rows[0].verdict, "illegal_number");
        assert_eq!(r.rows[0].detail, vec!["382".to_string()]);
        assert!(!r.rows[0].agrees);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// catalog 缺失必须报错，不能静默产出偏掉的事实字典。
    #[test]
    fn run_eval_rejects_missing_catalog() {
        let dir = tmp_dir("nocat");
        let id = "d1";
        write_items(&dir, id);
        write_explanations(&dir, id, GOOD, "pass");
        let err = run_eval(
            &dir.join("explanations.json").to_string_lossy(),
            &dir.join("items.jsonl").to_string_lossy(),
            &dir.join("catalog-missing.json").to_string_lossy(),
        )
        .expect_err("缺 catalog 必须报错");
        assert!(err.to_string().contains("目录快照"), "{err}");
        fs::remove_dir_all(&dir).unwrap();
    }
}

/// `check` 的参数组合。收拢成一个结构，是为了让「哪些组合是错的」能被表驱动测试，
/// 而不是散在 `run()` 里、靠人读代码发现。
struct ArgPlan<'a> {
    source: Option<&'a str>,
    limit: usize,
    no_evidence: bool,
    admission: bool,
    thresholds: Option<&'a str>,
    field_baseline: Option<&'a str>,
    ids: &'a [String],
    prove: bool,
}

impl ArgPlan<'_> {
    /// 目录型数据源：省略 `--source`（内置浙江平台）或显式 `hzdata:`。
    /// 新闻源与本地 fixture 没有 `sourceCode` 目录，`--id` 在那里无意义。
    fn is_catalog(&self) -> bool {
        match self.source {
            None => true,
            Some(s) => s.starts_with("hzdata:"),
        }
    }

    /// 返回第一个冲突；`None` 表示组合合法。
    ///
    /// 判据只有一条：**不许静默忽略**。要么生效，要么明确报错——
    /// 静默忽略会让调用方拿到一份「看起来成功了、但没按你说的做」的产物，
    /// 这比直接失败更难查（`--prove --no-evidence` 踩过一次）。
    fn conflict(&self) -> Option<String> {
        if self.thresholds.is_some() && !self.admission {
            return Some(
                "--thresholds 必须和 --admission 一起用（阈值属于准入层，不是尺子的结论）".into(),
            );
        }
        if self.prove && self.no_evidence {
            return Some(
                "--prove 需先封存证据，不能与 --no-evidence 同用；只要证明就删掉 --no-evidence"
                    .into(),
            );
        }
        if self.field_baseline.is_some() && !self.is_catalog() {
            return Some(
                "--field-baseline 只对目录型数据源生效（--source hzdata:，或省略 --source 用内置浙江平台）"
                    .into(),
            );
        }
        if !self.ids.is_empty() && !self.is_catalog() {
            return Some(
                "--id / --id-file 只对目录型数据源生效（--source hzdata:，或省略 --source 用内置浙江平台）；新闻源与本地 fixture 没有 sourceCode 目录"
                    .into(),
            );
        }
        if !self.ids.is_empty() && self.limit > 0 {
            return Some(
                "--id / --id-file 与 --limit 不能同用：前者按 ID 单取，后者随机抽样；同时给，读产物的人无法判断到底体检了哪几条"
                    .into(),
            );
        }
        None
    }
}

/// 「0 个数据集、0 条定理、PASS」是假绿：有样样例却一条都没进证明，
/// 说明解析快照的适配器和存证时用的不是同一个（D20）。返回 Some(错误文案) 就该红。
fn vacuous_proof_error(entries: usize, with_preview: usize) -> Option<String> {
    (entries == 0 && with_preview > 0).then(|| {
        format!(
            "0 个数据集进入证明，但 {with_preview} 条有样例——多半是 --source 与存证快照的适配器不一致（赛事产物需加 `--source hzdata:`，不能让它回退到别的平台）"
        )
    })
}

#[cfg(test)]
mod vacuous_tests {
    use super::*;

    #[test]
    fn empty_proof_with_preview_is_an_error() {
        let msg = vacuous_proof_error(0, 30).expect("有样例却 0 条证明，必须报错");
        assert!(msg.contains("--source"), "错误要告诉人怎么修");
        assert!(msg.contains("30"));
    }

    #[test]
    fn empty_proof_without_preview_is_fine() {
        // 整批都没样例时，0 条证明是正确结果，不该报错
        assert!(vacuous_proof_error(0, 0).is_none());
    }

    #[test]
    fn non_empty_proof_is_fine() {
        assert!(vacuous_proof_error(30, 30).is_none());
    }
}

#[cfg(test)]
mod arg_matrix_tests {
    use super::*;

    /// 参数矩阵：每一对「互相矛盾或互相依赖」的参数都要有明确结论。
    /// 这里只钉「错的那几组必须报、对的那几组不许报」——报错文案另有一条测试。
    #[test]
    fn arg_matrix_separates_legal_from_illegal_combinations() {
        let no_ids: &[String] = &[];
        let ids: Vec<String> = vec!["S1".to_string()];

        let legal = std::panic::catch_unwind(|| {
            vec![
                // 默认：内置浙江平台，全量
                ArgPlan {
                    source: None,
                    limit: 0,
                    no_evidence: false,
                    admission: false,
                    thresholds: None,
                    field_baseline: None,
                    ids: &[],
                    prove: false,
                }
                .conflict(),
                // 单取 + 独立基准 + 证明：三者叠加是有意义的
                ArgPlan {
                    source: Some("hzdata:"),
                    limit: 0,
                    no_evidence: false,
                    admission: false,
                    thresholds: None,
                    field_baseline: Some("x.csv"),
                    ids: &ids,
                    prove: true,
                }
                .conflict(),
                // 新闻源只抽样，不用 --id
                ArgPlan {
                    source: Some("news:qunmind"),
                    limit: 30,
                    no_evidence: true,
                    admission: false,
                    thresholds: None,
                    field_baseline: None,
                    ids: &[],
                    prove: false,
                }
                .conflict(),
            ]
        })
        .expect("构造不该 panic");
        for (i, got) in legal.iter().enumerate() {
            assert!(got.is_none(), "第 {i} 组合法，却被判成冲突：{got:?}");
        }

        let illegal = vec![
            (
                "阈值必须配准入",
                ArgPlan {
                    source: None,
                    limit: 0,
                    no_evidence: false,
                    admission: false,
                    thresholds: Some("all-empty-column=1"),
                    field_baseline: None,
                    ids: no_ids,
                    prove: false,
                }
                .conflict(),
            ),
            (
                "证明要先封存",
                ArgPlan {
                    source: None,
                    limit: 0,
                    no_evidence: true,
                    admission: false,
                    thresholds: None,
                    field_baseline: None,
                    ids: no_ids,
                    prove: true,
                }
                .conflict(),
            ),
            (
                "新闻源没有字段清单可对照",
                ArgPlan {
                    source: Some("news:qunmind"),
                    limit: 0,
                    no_evidence: false,
                    admission: false,
                    thresholds: None,
                    field_baseline: Some("x.csv"),
                    ids: no_ids,
                    prove: false,
                }
                .conflict(),
            ),
            (
                "新闻源没有 sourceCode 目录",
                ArgPlan {
                    source: Some("news:qunmind"),
                    limit: 0,
                    no_evidence: false,
                    admission: false,
                    thresholds: None,
                    field_baseline: None,
                    ids: &ids,
                    prove: false,
                }
                .conflict(),
            ),
            (
                "本地 fixture 没有 sourceCode 目录",
                ArgPlan {
                    source: Some("fixtures/catalog.json"),
                    limit: 0,
                    no_evidence: false,
                    admission: false,
                    thresholds: None,
                    field_baseline: None,
                    ids: &ids,
                    prove: false,
                }
                .conflict(),
            ),
            (
                "单取与抽样语义冲突",
                ArgPlan {
                    source: None,
                    limit: 30,
                    no_evidence: false,
                    admission: false,
                    thresholds: None,
                    field_baseline: None,
                    ids: &ids,
                    prove: false,
                }
                .conflict(),
            ),
        ];
        for (name, got) in illegal {
            assert!(got.is_some(), "{name}：这组参数必须报错，不许静默忽略");
        }
    }

    /// 报错必须点出「删哪个参数」，否则用户只知道错了、不知道怎么改。
    #[test]
    fn every_conflict_names_the_flag_to_drop() {
        let ids: Vec<String> = vec!["S1".to_string()];
        let cases = [
            (
                ArgPlan {
                    source: None,
                    limit: 0,
                    no_evidence: true,
                    admission: false,
                    thresholds: None,
                    field_baseline: None,
                    ids: &[],
                    prove: true,
                },
                "--no-evidence",
            ),
            (
                ArgPlan {
                    source: Some("news:qunmind"),
                    limit: 0,
                    no_evidence: false,
                    admission: false,
                    thresholds: None,
                    field_baseline: Some("x.csv"),
                    ids: &[],
                    prove: false,
                },
                "--field-baseline",
            ),
            (
                ArgPlan {
                    source: None,
                    limit: 30,
                    no_evidence: false,
                    admission: false,
                    thresholds: None,
                    field_baseline: None,
                    ids: &ids,
                    prove: false,
                },
                "--limit",
            ),
        ];
        for (plan, flag) in cases {
            let msg = plan.conflict().expect("这组参数应该报错");
            assert!(msg.contains(flag), "报错里要点名 {flag}，实际：{msg}");
        }
    }
}

#[cfg(test)]
mod pack_date_tests {
    use super::*;
    use std::fs;

    fn tmp(tag: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("assay-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn pack_date_comes_from_the_artifact_not_from_today() {
        let dir = tmp("pack-date");
        fs::write(
            dir.join("run.json"),
            r#"{"capturedAt":"2026-12-05T09:23:14+08:00","limit":30}"#,
        )
        .unwrap();
        let got = captured_date_of(dir.to_str().unwrap()).unwrap();
        assert_eq!(got, "2026-12-05", "取的是产物记录，不是今天");
    }

    #[test]
    fn pack_without_run_json_asks_for_the_date_instead_of_guessing() {
        let dir = tmp("pack-date-missing");
        let err = captured_date_of(dir.to_str().unwrap())
            .expect_err("没有 run.json 时必须报错，不能拿今天顶上");
        let msg = err.to_string();
        assert!(msg.contains("--captured-at"), "要告诉人怎么补：{msg}");
    }

    #[test]
    fn pack_rejects_a_malformed_capture_time() {
        let dir = tmp("pack-date-bad");
        fs::write(dir.join("run.json"), r#"{"capturedAt":"昨天"}"#).unwrap();
        assert!(
            captured_date_of(dir.to_str().unwrap()).is_err(),
            "非法日期不许落成包名"
        );
    }
}

#[cfg(test)]
mod stage_log_tests {
    use super::*;

    fn doc(text: &str) -> serde_json::Value {
        serde_json::from_str(text).expect("整条输出必须能被 json 一次解析")
    }

    /// 契约：每阶段一条事件，事件里一定有 `errors` 数组；失败挂在**当前**阶段上。
    #[test]
    fn one_event_per_stage_and_failures_land_on_the_current_one() {
        let mut log = StageLog::new(OutputFormat::Json);
        log.begin("audit");
        log.field(serde_json::json!({ "audited": 30, "failed": 0 }));
        log.begin("verifyEvidence");
        log.field(serde_json::json!({ "listed": 30 }));
        log.fail("封条复核有 1 份不一致");

        let d = doc(&log.finish(false));
        assert_eq!(d["ok"], false);
        let stages = d["stages"].as_array().unwrap();
        assert_eq!(stages.len(), 2, "每阶段一条，不多不少");
        assert_eq!(stages[0]["stage"], "audit");
        assert_eq!(stages[0]["audited"], 30);
        assert_eq!(stages[1]["stage"], "verifyEvidence");
        for s in stages {
            assert!(s["errors"].is_array(), "每阶段都必须有 errors：{s}");
        }
        assert_eq!(stages[0]["errors"].as_array().unwrap().len(), 0);
        assert_eq!(stages[1]["errors"][0], "封条复核有 1 份不一致");
    }

    /// 第一个阶段就炸时错误没有落脚处，必须补一条 `precheck`——
    /// 否则文档显示 `ok:false` 却一条原因都没有，调用方只能猜。
    #[test]
    fn failure_before_any_stage_gets_a_precheck_event() {
        let mut log = StageLog::new(OutputFormat::Json);
        log.fail("未知规则集 x");
        let d = doc(&log.finish(false));
        let stages = d["stages"].as_array().unwrap();
        assert_eq!(stages.len(), 1);
        assert_eq!(stages[0]["stage"], "precheck");
        assert_eq!(stages[0]["errors"][0], "未知规则集 x");
    }

    /// 终端模式不许往文档里塞任何事件：人类看的输出由调用点自己打。
    #[test]
    fn terminal_mode_collects_nothing() {
        let mut log = StageLog::new(OutputFormat::Text);
        log.begin("audit");
        log.field(serde_json::json!({ "audited": 1 }));
        let d = doc(&log.finish(true));
        assert_eq!(d["ok"], true);
        assert_eq!(d["stages"].as_array().unwrap().len(), 0);
    }

    // ---- T058：--id-file 批量单取 ----

    static ID_FILE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

    /// 写一份临时 ID 文件。名字带进程号 + 序号：`cargo test` 是线程并行的，
    /// 固定名字会让两条测试互相覆盖（core 的 `testtmp` 不在 cli 里，这里自己来）。
    fn id_file(tag: &str, body: &str) -> String {
        let seq = ID_FILE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("assay-ids-{tag}-{}-{seq}.txt", std::process::id()));
        std::fs::write(&path, body).unwrap();
        path.to_string_lossy().into_owned()
    }

    #[test]
    fn id_file_ignores_blank_lines_and_comments_and_keeps_order() {
        let p = id_file(
            "ids-ok",
            "# 周一要复核的\n\nb-2\n\n# 下面是第二批\na-1\nb-2\n",
        );
        let ids = read_id_file(&p).unwrap();
        assert_eq!(ids, vec!["b-2", "a-1"], "顺序按文件，重复只留一份");
        std::fs::remove_file(&p).ok();
    }

    #[test]
    fn a_line_with_two_ids_is_refused_with_its_line_number() {
        let p = id_file("ids-two", "a-1 b-2\n");
        let err = read_id_file(&p).unwrap_err().to_string();
        assert!(err.contains("第 1 行"), "要点名行号：{err}");
        std::fs::remove_file(&p).ok();
    }

    /// 空文件不能当成「没限定」——那会从抽 100 条变成全量 2 万条。
    #[test]
    fn an_empty_id_file_is_unusable_not_a_full_run() {
        let p = id_file("ids-empty", "# 只有注释\n\n");
        let err = read_id_file(&p).unwrap_err();
        assert!(
            matches!(err, assay_core::Error::Unusable(_)),
            "要归到不可用"
        );
        assert!(
            err.to_string().contains("空清单不等于"),
            "要说清为什么不许空：{err}"
        );
        std::fs::remove_file(&p).ok();
    }

    #[test]
    fn id_flag_and_id_file_are_merged_without_duplicates() {
        let p = id_file("ids-merge", "b-2\nc-3\n");
        let merged = merge_ids(vec!["a-1".into(), "b-2".into()], Some(&p)).unwrap();
        assert_eq!(merged, vec!["a-1", "b-2", "c-3"]);
        std::fs::remove_file(&p).ok();
    }
}

#[cfg(test)]
mod kit_tests {
    use super::*;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "assay-kit-{tag}-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&p).unwrap();
        p
    }

    /// 目录里所有文件（递归），排序后返回，便于「两次打包逐字节相同」的断言。
    fn walk(dir: &Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
        let mut stack = vec![dir.to_path_buf()];
        while let Some(d) = stack.pop() {
            for e in fs::read_dir(&d).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    stack.push(p);
                } else {
                    out.push(p);
                }
            }
        }
        out.sort();
        out
    }

    /// 造一份「证据目录 + evidence.json」：两条数据，字节与封条都自洽。
    fn fixture(dir: &Path) -> Vec<(String, String)> {
        let ev = dir.join("evidence");
        let mut items = Vec::new();
        let mut sums = Vec::new();
        for id in ["alpha-1", "beta/2"] {
            let safe = assay_core::util::safe_id(id);
            let folder = ev.join(&safe);
            fs::create_dir_all(&folder).unwrap();
            let detail = format!(r#"{{"id":"{id}","cols":[1,2,3]}}"#).into_bytes();
            let preview = format!(r#"{{"id":"{id}","rows":[]}}"#).into_bytes();
            let sha = assay_core::evidence::evidence_sha256(&detail, &preview);
            fs::write(folder.join("detail.json"), &detail).unwrap();
            fs::write(folder.join("preview.json"), &preview).unwrap();
            items.push(serde_json::json!({
                "id": id,
                "name": format!("数据集 {id}"),
                "fetchedAt": "2026-11-18T00:00:00+08:00",
                "detailBytes": detail.len(),
                "previewBytes": preview.len(),
                "sha256": sha,
                "sealAlgo": "v1",
                "files": [
                    format!("evidence/{safe}/detail.json"),
                    format!("evidence/{safe}/preview.json"),
                ],
            }));
            sums.push((id.to_string(), sha));
        }
        fs::write(
            dir.join("evidence.json"),
            serde_json::to_vec(&serde_json::json!({ "items": items })).unwrap(),
        )
        .unwrap();
        sums
    }

    /// 复算包的核心承诺：清单能验、封条能自己算回来、里面没有可执行文件。
    #[test]
    fn kit_verifies_with_shasum_and_recomputes_every_seal() {
        let out = tmp("ok");
        let sums = fixture(&out);
        let dest = out.join("kit");
        let dest_s = dest.to_string_lossy().to_string();
        let o = build_kit(
            &out.to_string_lossy(),
            &dest_s,
            &[],
            Some("abc1234"),
            "2026-11-18",
        )
        .unwrap();
        assert_eq!(o.entries, 2);

        // ① 清单：每一行都能由包内文件算回来。
        let sha_list = fs::read_to_string(dest.join("MANIFEST.sha256")).unwrap();
        for line in sha_list.lines() {
            let (want, rel) = line.split_once("  ").unwrap();
            let body = fs::read(dest.join(rel)).unwrap();
            assert_eq!(want, sha256_hex(&body), "{rel} 的哈希与清单不符");
        }
        // 清单覆盖了除它自己以外的所有文件：少列一个就是「有文件没进清单」。
        // `MANIFEST.sha256` 是唯一没被列的文件——它没法包含自己的哈希。
        let on_disk = walk(&dest);
        let listed: Vec<String> = sha_list
            .lines()
            .map(|l| l.split_once("  ").unwrap().1.to_string())
            .collect();
        for p in &on_disk {
            let rel = p.strip_prefix(&dest).unwrap().to_string_lossy().to_string();
            if rel == "MANIFEST.sha256" {
                continue;
            }
            assert!(listed.contains(&rel), "{rel} 没进 MANIFEST.sha256");
        }
        assert_eq!(
            sha_list.lines().count(),
            on_disk.len() - 1,
            "清单条数不对：只差 MANIFEST.sha256 自己那一条"
        );

        // ② 封条：按 RECOMPUTE.md 第二步的算法，从原始字节独立算回来。
        let seals = fs::read_to_string(dest.join("seals.txt")).unwrap();
        for (id, want) in &sums {
            let safe = assay_core::util::safe_id(id);
            let detail = fs::read(dest.join(format!("raw/{safe}/detail.json"))).unwrap();
            let preview = fs::read(dest.join(format!("raw/{safe}/preview.json"))).unwrap();
            assert_eq!(*want, evidence::evidence_sha256(&detail, &preview));
            assert!(
                seals.lines().any(|l| l == format!("{want}  {id}")),
                "seals.txt 缺 {id} 那一行"
            );
        }

        // ③ 说明里给的是能直接照抄的命令，不是「把 id 换成你的」。
        let doc = fs::read_to_string(dest.join("RECOMPUTE.md")).unwrap();
        assert!(doc.contains("shasum -a 256 -c MANIFEST.sha256"));
        assert!(doc.contains("--split--"));
        assert!(doc.contains("alpha-1"), "示例要用包里真实存在的 id");
        assert!(doc.contains("abc1234"), "commit 要写进复算说明");

        // ④ 不含可执行文件：只有 json / md / txt / sha256 四类文本。
        for p in walk(&dest) {
            let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("");
            assert!(
                ["json", "md", "txt", "sha256"].contains(&ext),
                "包内混进了非文本文件：{}",
                p.display()
            );
        }
    }

    /// 同样的输入打两次，字节必须一致——否则「包的哈希」当不了指纹。
    #[test]
    fn kit_is_byte_identical_when_built_twice() {
        let out = tmp("twice");
        fixture(&out);
        let a = out.join("a").to_string_lossy().to_string();
        let b = out.join("b").to_string_lossy().to_string();
        build_kit(&out.to_string_lossy(), &a, &[], None, "2026-11-18").unwrap();
        build_kit(&out.to_string_lossy(), &b, &[], None, "2026-11-18").unwrap();
        let (fa, fb) = (walk(Path::new(&a)), walk(Path::new(&b)));
        assert_eq!(fa.len(), fb.len());
        for (x, y) in fa.iter().zip(fb.iter()) {
            assert_eq!(
                fs::read(x).unwrap(),
                fs::read(y).unwrap(),
                "{} 两次打包不一致",
                x.strip_prefix(&a).unwrap().display()
            );
        }
    }

    /// 证据被动过一个字节（长度不变）→ 封条对不上 → 整单失败。
    #[test]
    fn kit_refuses_when_bytes_disagree_with_the_recorded_seal() {
        let out = tmp("tampered");
        fixture(&out);
        let p = out.join("evidence").join("alpha-1").join("detail.json");
        let mut body = fs::read(&p).unwrap();
        body[0] = b'X'; // 换一个字节、不改长度：先撞封条，不该先撞字节数
        fs::write(&p, &body).unwrap();
        let err = build_kit(
            &out.to_string_lossy(),
            &out.join("kit").to_string_lossy(),
            &[],
            None,
            "2026-11-18",
        )
        .unwrap_err();
        assert!(err.to_string().contains("封条对不上"), "{err}");
    }

    /// 指定的 id 不在索引里 → 报错，不悄悄打个少一条的包。
    #[test]
    fn kit_with_an_unknown_id_fails_instead_of_shipping_fewer_entries() {
        let out = tmp("missing-id");
        fixture(&out);
        let err = build_kit(
            &out.to_string_lossy(),
            &out.join("kit").to_string_lossy(),
            &["没抓过".to_string()],
            None,
            "2026-11-18",
        )
        .unwrap_err();
        assert!(err.to_string().contains("不在证据索引里"), "{err}");
        assert!(err.to_string().contains("没抓过"), "要点名是哪个 id：{err}");
    }

    /// 空索引 → 拒绝。空包在空清单上「通过」，那是最容易骗过自己的假绿。
    #[test]
    fn kit_refuses_an_empty_evidence_index() {
        let out = tmp("empty");
        fs::write(out.join("evidence.json"), r#"{"items":[]}"#).unwrap();
        let err = build_kit(
            &out.to_string_lossy(),
            &out.join("kit").to_string_lossy(),
            &[],
            None,
            "2026-11-18",
        )
        .unwrap_err();
        assert!(err.to_string().contains("一条证据都没有"), "{err}");
    }
}
