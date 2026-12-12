//! 证明生成：把样例快照变成 Lean 定理，交给内核逐条穷举验证。
//!
//! 优先读证据包里的 `preview.json`——证的就是已经落盘并算过哈希的那份字节，
//! 而不是重新抓一遍。这样「证明对象」和「存证对象」是同一份数据。

use crate::api::CatalogSource;
use crate::lean;
use crate::lean::LeanRunner;
use crate::model::{Dataset, ProofEntry};
use crate::util::safe_id;
use crate::{Error, Result};
use assay_judge::source::PREVIEW_SIZE;
use std::fs;
use std::path::Path;

/// 分片目录（相对产物根）。
///
/// 为什么分片不取代 `TopProofs.lean`：分片是按数据集切的**派生件**，让人能
/// 只挑一个数据集单独 `lean` 一遍；合并入口才是发出去的那一份。两者都在，
/// 就多了一条约束——分片并起来必须恰好等于合并入口（见 [`shards_cover_merged`]）。
pub const SHARDS_DIR: &str = "proofs";
/// 分片清单（相对产物根）。T023 的目录校验拿它当账本。
pub const INDEX_FILE: &str = "proofs/index.json";
/// 分片清单格式版本。
pub const INDEX_SCHEMA: &str = "assay-proofs/v1";
/// 「哪些没进证明、为什么」的账本（相对产物根）。
pub const SKIPPED_FILE: &str = "proofs_skipped.json";
/// 跳过账本格式版本。
pub const SKIPPED_SCHEMA: &str = "assay-proofs-skipped/v1";

pub struct ProofOutcome {
    pub theorems: usize,
    pub entries: usize,
    /// 落盘的分片数。正常情况下与 `entries` 相等；不等就是生成缺陷。
    pub shards: usize,
    /// 本批纳入证明、但按原因跳过的条数。
    pub skipped: usize,
    pub passed: bool,
    pub lean_stdout: String,
}

/// 一个数据集为什么没进证明。**有穷枚举**：想加一类理由必须先改这里，
/// 而不是在调用处随手拼一句字符串（那样统计表永远对不上）。
///
/// 「平台没给样例」不在此列：它由 `pick_top` 在进循环之前就过滤掉了，
/// 把它写成枚举成员只会得到一条永远进不去的分支。那一类在全量账上单列
/// （见 [`SkipTally::no_sample`]）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SkipReason {
    /// 解析出来的表**一行一列都没有**。线上实测最常见的原因是适配器与快照对不上
    /// （换 `--source` 后同一份字节解析出空表），而不是平台真的没数据——
    /// 所以它必须和「只有表头」分开记，否则排查方向会错。
    EmptyTable,
    /// 有表头但没有数据行：平台给了字段名，没给记录。
    EmptySample,
    /// 证据包里的 `preview.json` 解析不出表格，实时重取也没成功——
    /// 存证对象与适配器对不上，这种要优先查证据包，不是查网络。
    UnreadableSnapshot,
    /// 既没有可用快照，实时重取也失败。
    FetchFailed,
}

impl SkipReason {
    /// 机器读的键。改键等于改口径，`balanced` 的自检会跟着变。
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::EmptyTable => "empty-table",
            Self::EmptySample => "empty-sample",
            Self::UnreadableSnapshot => "unreadable-snapshot",
            Self::FetchFailed => "fetch-failed",
        }
    }

    /// 人读的一句话，`proofs.md` 里直接用。
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::EmptyTable => "解析出的表 0 行或 0 列（多半是适配器与快照对不上）",
            Self::EmptySample => "样例只有表头，没有数据行",
            Self::UnreadableSnapshot => "证据包里的样例解析不出表格，实时重取也失败",
            Self::FetchFailed => "没有可用快照，实时重取也失败",
        }
    }
}

/// 全量账本：每条数据集最后落到哪一格。
///
/// 四个格子的和必须等于全量，缺一格就说明「有数据集的去向没人记」：
///
/// ```text
/// 全量 = 没给样例 + 被 --top 截断 + 纳入证明（= 生成定理 + 按原因跳过）
/// ```
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SkipTally {
    /// 全量里平台没给样例（`has_preview != 1`）的条数。
    pub no_sample: usize,
    /// 有样例、但被 `--top N` 截断没进本批的条数。**不是**「不可证」。
    pub not_selected: usize,
    pub empty_table: usize,
    pub empty_sample: usize,
    pub unreadable_snapshot: usize,
    pub fetch_failed: usize,
}

impl SkipTally {
    fn hit(&mut self, why: SkipReason) {
        match why {
            SkipReason::EmptyTable => self.empty_table += 1,
            SkipReason::EmptySample => self.empty_sample += 1,
            SkipReason::UnreadableSnapshot => self.unreadable_snapshot += 1,
            SkipReason::FetchFailed => self.fetch_failed += 1,
        }
    }

    /// 本批纳入证明、但按原因跳过的总数。
    #[must_use]
    pub fn skipped(&self) -> usize {
        self.empty_table + self.empty_sample + self.unreadable_snapshot + self.fetch_failed
    }

    /// 本批纳入证明的条数。
    #[must_use]
    pub fn selected(&self, provable: usize) -> usize {
        provable + self.skipped()
    }

    /// 有非零项的理由，按固定顺序。
    #[must_use]
    pub fn reasons(&self) -> Vec<(SkipReason, usize)> {
        [
            (SkipReason::EmptyTable, self.empty_table),
            (SkipReason::EmptySample, self.empty_sample),
            (SkipReason::UnreadableSnapshot, self.unreadable_snapshot),
            (SkipReason::FetchFailed, self.fetch_failed),
        ]
        .into_iter()
        .filter(|(_, n)| *n > 0)
        .collect()
    }

    /// 账是否平：四格之和 == 全量。
    ///
    /// 这条等式就是 T030 的验收线。它不平只有两种可能：跳过的理由漏记了一类，
    /// 或者 `--top` 截断没算进去——两种都是产物在说假话，必须当场红。
    #[must_use]
    pub fn balanced(&self, provable: usize, audited: usize) -> bool {
        provable + self.skipped() + self.no_sample + self.not_selected == audited
    }
}

fn skip_note(d: &Dataset, why: SkipReason) -> serde_json::Value {
    serde_json::json!({"id": d.id, "name": d.name, "reason": why.key()})
}

/// 一个数据集对应的那一份：行定义块 + 它的定理 + 落盘文件名。
struct Piece {
    id: String,
    /// 在 `pick_top` 结果里的位置，也是 Lean 里的全局数据集编号 `k`。
    ///
    /// 不能拿 `pieces` 的下标代替：不可证的数据集被跳过，两个下标会错位，
    /// 于是 `picked[下标]` 取到的是别人——姓名、部门、空值率全串行。
    idx: usize,
    stem: String,
    block: String,
    theorems: Vec<String>,
    rows: usize,
    cols: usize,
    /// 样例指纹，与 `ProofEntry::sha256` 同源，构造时算一次。
    sha256: String,
}

/// 一行是不是定理声明。
///
/// 只认行首 `theorem `——定理一定从行首开始（`lean::count_empty_theorem` 不缩进），
/// 而注释里的示例哪怕长得像定理也不会顶格。用行而不是正则，是为了让
/// 「分片与合并入口一致」这条断言本身能被读明白。
///
/// 抽成谓词是因为两处都要用：整行比较（[`theorem_lines`]）与取名字
/// （[`theorem_names`]）。两处各写一遍 `starts_with` 就是两份口径，
/// 改一处不会编译报错，只会安静地给出另一个答案。
fn is_theorem_line(line: &str) -> bool {
    line.starts_with("theorem ")
}

/// 抽出模块里的定理行。
fn theorem_lines(module: &str) -> Vec<String> {
    module
        .lines()
        .filter(|l| is_theorem_line(l))
        .map(|l| l.trim_end().to_string())
        .collect()
}

/// 模块里每条定理的名字（`theorem <name> : …` 里的 `<name>`）。
///
/// 公理审计靠它决定问内核哪几条。漏一条就是那条没审过，所以口径必须与
/// [`theorem_lines`] 完全一致——同一个 [`is_theorem_line`] 判定。
pub fn theorem_names(module: &str) -> Vec<String> {
    module
        .lines()
        .filter(|l| is_theorem_line(l))
        .filter_map(|l| l["theorem ".len()..].split_whitespace().next())
        .map(String::from)
        .collect()
}

/// 分片并起来是否**恰好**等于合并入口：按多重集比较，不多不少。
///
/// 为什么按多重集而不是集合：同一批里若把两个数据集拼成同一个分片文件名，
/// 后一份会盖掉前一份——集合比较会漏掉「少了一片定理」，多重集比较会红。
/// 用 `Vec<String>` 而非 `HashSet` 就是为了留住重数。
pub fn shards_cover_merged(shards: &[String], merged: &str) -> bool {
    let mut from_shards: Vec<String> = shards.iter().flat_map(|s| theorem_lines(s)).collect();
    let mut from_merged = theorem_lines(merged);
    from_shards.sort();
    from_merged.sort();
    from_shards == from_merged
}

/// 清掉上一次跑批留在分片目录里的 `.lean`。
///
/// 不清理会有一种很难看的假绿：这批只证了 30 个数据集，目录里却躺着上一批的
/// 500 份分片，`check-proofs` 传目录时「每片都通过」，看起来像是证了 500 个。
/// 清之前限定扩展名，且只动这个目录——这里不是用户的文件。
fn clear_stale_shards(dir: &Path) -> Result<()> {
    let rd = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(Error::Other(format!("{}：{e}", dir.display()))),
    };
    for item in rd.flatten() {
        let p = item.path();
        if p.extension().and_then(|s| s.to_str()) == Some("lean") {
            fs::remove_file(&p)?;
        }
    }
    Ok(())
}

pub fn prove_top(
    items: &[Dataset],
    top: usize,
    out_dir: &str,
    client: &dyn CatalogSource,
) -> Result<ProofOutcome> {
    prove_top_with(items, top, out_dir, client, run_lean)
}

/// 执行 Lean 内核。抽成函数是让「生成」与「验证」在测试里能分开：
/// 生成逻辑要能离线校验，不该因为机器上没装 lean 就一行都测不了。
fn run_lean(path: &Path) -> (bool, String) {
    verdict_parts(lean::RealLean.check(path))
}

/// 把内核裁决翻成「过没过 + 给人看的正文」。
///
/// 单独成函数是因为这一层能单测：三种裁决各对应什么输出，不需要装 lean。
/// 起进程那一步在 `lean::RealLean`，门禁（`gates::check_proofs`）读的也是同一份
/// `Verdict`——「跑完 lean 之后怎么分结论」全仓只有这一处措辞。
fn verdict_parts(v: lean::Verdict) -> (bool, String) {
    match v {
        lean::Verdict::Pass => (true, String::new()),
        lean::Verdict::Kernel(msg) => (false, msg),
        lean::Verdict::NoLean(e) => (false, format!("无法执行 lean: {e}")),
    }
}

fn prove_top_with<F>(
    items: &[Dataset],
    top: usize,
    out_dir: &str,
    client: &dyn CatalogSource,
    verify: F,
) -> Result<ProofOutcome>
where
    F: Fn(&Path) -> (bool, String),
{
    let picked = crate::scoring::pick_top(items, top);

    let mut pieces: Vec<Piece> = Vec::new();
    let mut skipped: Vec<serde_json::Value> = Vec::new();
    // 全量在进循环**之前**就得切开：`pick_top` 已经把「没给样例」的过滤掉了，
    // 所以在循环里数它们只会数到 0。两格（没给样例 / 被 --top 截断）在这里定，
    // 另两格（生成定理 / 按原因跳过）在循环里定，四格加起来必须等于全量。
    //
    // 「有样例的条数」故意问 `pick_top(usize::MAX)`，而不是自己再写一遍
    // 「had_preview 等于 1」那种筛选：不变量 5 要求选择规则只有一份，
    // 门禁 `check-invariants` 会把第二份当场抓出来（连注释里抄一遍都算）。
    let with_preview = crate::scoring::pick_top(items, usize::MAX).len();
    let mut tally = SkipTally {
        no_sample: items.len() - with_preview,
        not_selected: with_preview - picked.len(),
        ..Default::default()
    };
    // 分片文件名由 id 派生，而 `safe_id` 会把非 [A-Za-z0-9-_] 一律折成 `_`
    // 并截到 64 位——不同 id 撞同一个文件名是可能的（`a/b` 与 `a:b`）。
    // 撞了就加序号，而不是让后写的那份静默盖掉前一份。
    let mut taken: Vec<(String, String)> = Vec::new();

    for (k, d) in picked.iter().enumerate() {
        // 每个被跳过的数据集都要有**理由**，理由必须来自一个有穷枚举。
        // 以前这里是 `_ => continue`：跳过就跳过了，事后没人说得清「391 个可证」
        // 背后那几百条为什么不可证，看起来像是在挑着证（T030）。
        let rows = match load_rows(d, out_dir, client) {
            Ok(r) => r,
            Err(why) => {
                tally.hit(why);
                skipped.push(skip_note(d, why));
                continue;
            }
        };
        // 空表与「只有表头」分开记：前者线上实测最常见的原因是适配器与快照
        // 对不上（换 `--source` 后同一份字节解析出 0 行），后者是平台确实没给记录。
        // 混成一格，排查时会往「平台没数据」方向走，白查一圈。
        let why = if rows.is_empty() || rows[0].is_empty() {
            Some(SkipReason::EmptyTable)
        } else if rows.len() == 1 {
            Some(SkipReason::EmptySample)
        } else {
            None
        };
        if let Some(why) = why {
            tally.hit(why);
            skipped.push(skip_note(d, why));
            continue;
        }
        let header = &rows[0];
        let body = &rows[1..];
        let ncols = header.len();
        let block = lean::rows_block(&d.name, k, body, ncols, d.empty_rate * 100.0);
        let mut theorems = Vec::new();
        for c in 0..ncols {
            let count = crate::matrix::per_col_empties(body, ncols)[c];
            theorems.push(lean::count_empty_theorem(k, c, count));
        }
        let base = safe_id(&d.id);
        let mut stem = base.clone();
        let mut n = 1;
        while taken.iter().any(|(s, id)| *s == stem && *id != d.id) {
            n += 1;
            stem = format!("{base}-{n}");
        }
        taken.push((stem.clone(), d.id.clone()));
        pieces.push(Piece {
            id: d.id.clone(),
            idx: k,
            stem,
            block,
            theorems,
            rows: body.len(),
            cols: ncols,
            sha256: fingerprint(&rows),
        });
    }

    // 分片先落盘：每片一个**自带 `rows_k` 定义**的独立模块。编号保留全局 `k`，
    // 于是分片是合并入口的字节子集，定理名逐字对得上，不需要任何重映射。
    let shard_dir = Path::new(out_dir).join(SHARDS_DIR);
    fs::create_dir_all(&shard_dir)?;
    clear_stale_shards(&shard_dir)?;
    let mut shard_sources: Vec<String> = Vec::new();
    let mut index: Vec<serde_json::Value> = Vec::new();
    for p in &pieces {
        let src = lean::module(std::slice::from_ref(&p.block), &p.theorems);
        fs::write(shard_dir.join(format!("{}.lean", p.stem)), &src)?;
        index.push(serde_json::json!({
            "id": p.id,
            // 分片保留全局编号，清单把编号写出来，读者才不必靠猜去对合并入口。
            "index": p.idx,
            "file": format!("{SHARDS_DIR}/{}.lean", p.stem),
            "theorems": p.theorems.len(),
            "rows": p.rows,
            "cols": p.cols,
        }));
        shard_sources.push(src);
    }
    fs::write(
        Path::new(out_dir).join(INDEX_FILE),
        serde_json::to_string_pretty(&serde_json::json!({
            "schema": INDEX_SCHEMA,
            "merged": "TopProofs.lean",
            "shards": index,
        }))?,
    )?;

    let blocks: Vec<String> = pieces.iter().map(|p| p.block.clone()).collect();
    let theorems: Vec<String> = pieces.iter().flat_map(|p| p.theorems.clone()).collect();
    let meta: Vec<ProofEntry> = pieces
        .iter()
        .map(|p| {
            let d = &picked[p.idx];
            ProofEntry {
                id: d.id.clone(),
                name: d.name.clone(),
                index: p.idx,
                dept: d.dept.clone(),
                rows: p.rows,
                cols: p.cols,
                empty_rate: d.empty_rate,
                all_empty_cols: d.all_empty_cols,
                missing_fields: d.missing_fields.clone(),
                sha256: p.sha256.clone(),
                source: Some(if evidence_exists(d, out_dir) {
                    "snapshot".into()
                } else {
                    "live".into()
                }),
            }
        })
        .collect();

    let module = lean::module(&blocks, &theorems);
    let lean_path = Path::new(out_dir).join("TopProofs.lean");
    fs::write(&lean_path, &module)?;

    // 落盘之后再断言：读的是**磁盘上真实的那几份字节**，不是内存里的变量。
    // 若分片与合并入口对不上，这是生成缺陷而不是数据问题，必须当场红——
    // 否则 `verify.txt` 会写 PASS，而读者拿分片复核时会看到另一套定理。
    let merged_on_disk = fs::read_to_string(&lean_path)?;
    let consistent = shards_cover_merged(&shard_sources, &merged_on_disk);

    // 账要平：四格之和 == 全量。
    // 不平就是「产物在说假话」，比内核拒绝更该红——内核至少还会报错。
    let balanced = tally.balanced(pieces.len(), items.len());

    let (passed, stdout) = if !consistent {
        (
            false,
            format!(
                "分片与合并入口的定理集合不一致：{} 片 vs TopProofs.lean。\
                 这是生成缺陷（多半是分片文件名相撞），不是数据问题。",
                pieces.len()
            ),
        )
    } else if !balanced {
        (
            false,
            format!(
                "全量账不平：生成定理 {} + 按原因跳过 {} + 没给样例 {} + 被 --top 截断 {} ≠ 全量 {}。\
                 有数据集既没证也没记理由。",
                pieces.len(),
                tally.skipped(),
                tally.no_sample,
                tally.not_selected,
                items.len()
            ),
        )
    } else {
        verify(&lean_path)
    };
    fs::write(
        Path::new(out_dir).join("verify.txt"),
        if passed {
            "PASS\n".to_string()
        } else {
            format!("FAIL\n{stdout}")
        },
    )?;
    fs::write(
        Path::new(out_dir).join("proofs.json"),
        serde_json::to_string_pretty(&meta)?,
    )?;

    // 没进证明的那些单独一份账。它不塞进 `proofs.json`：那个文件是**裸数组**，
    // `export` / `doctor` / `api ingest` 三个读者按数组契约读它，改成对象要么
    // 弄坏旧产物，要么给每个读者加一层兼容。分类回答的是另一个问题
    // （哪些没证、为什么），schema 自己演进（见 `docs/DECISIONS.md` D68）。
    let mut counts = serde_json::Map::new();
    for (why, n) in tally.reasons() {
        counts.insert(why.key().into(), serde_json::json!(n));
    }
    fs::write(
        Path::new(out_dir).join(SKIPPED_FILE),
        serde_json::to_string_pretty(&serde_json::json!({
            "schema": SKIPPED_SCHEMA,
            "audited": items.len(),
            "noSample": tally.no_sample,
            "selected": picked.len(),
            "notSelected": tally.not_selected,
            "provable": pieces.len(),
            "skipped": tally.skipped(),
            "counts": counts,
            "balanced": balanced,
            "reasons": skipped,
        }))?,
    )?;

    let mut md = vec![
        // 标题会随 proofs.md 发给读者。「榜单」在我们的术语里是被禁的
        // 说法（带回排名语义），产物正文一律用「数据集目录」。
        format!("# 数据集目录前 {} 名的机器可复核证明", meta.len()),
        String::new(),
        format!(
            "运行 `lean TopProofs.lean` 的结果：**{}**",
            if passed { "PASS" } else { "FAIL" }
        ),
        String::new(),
        format!(
            "分片：`{SHARDS_DIR}/` 下 {} 份，每份可单独 `lean` 校验；`TopProofs.lean` 是合并入口，{} 条定理与分片逐一对应。",
            pieces.len(),
            theorems.len()
        ),
        String::new(),
    ];

    // 读者最先问的往往不是「证了什么」，而是「剩下那些是不是挑着没证」。
    // 这一段把账摆在证明表**前面**：先交代全量怎么切，再看逐条。
    md.push(format!(
        "全量 {} 条 = 平台没给样例 {} 条 + 有样例 {} 条；有样例里被 `--top {}` 截断 {} 条，本批纳入 {} 条。\
         纳入的 {} 条里，{} 条生成了定理，{} 条按原因跳过。",
        items.len(),
        tally.no_sample,
        with_preview,
        top,
        tally.not_selected,
        tally.selected(pieces.len()),
        tally.selected(pieces.len()),
        pieces.len(),
        tally.skipped()
    ));
    md.push(String::new());
    if !tally.reasons().is_empty() {
        md.push("| 跳过原因 | 条数 | 含义 |".into());
        md.push("|---|---|---|".into());
        for (why, n) in tally.reasons() {
            md.push(format!("| `{}` | {} | {} |", why.key(), n, why.label()));
        }
        md.push(String::new());
    }
    if !balanced {
        md.push(
            "> ⚠ 账不平：上面几项加起来不等于纳入数。这份产物不能当作「全部条目都有交代」。".into(),
        );
        md.push(String::new());
    }

    md.push("| # | 数据集 | 样例 | 空值率 | 定理数 | 快照 SHA-256 |".into());
    md.push("|---|---|---|---|---|---|".into());
    for m in &meta {
        md.push(format!(
            "| {} | {} | {}×{} | {:.1}% | {} | `{}…` |",
            m.index,
            m.name.chars().take(26).collect::<String>(),
            m.rows,
            m.cols,
            m.empty_rate * 100.0,
            m.cols,
            &m.sha256[..16]
        ));
    }
    fs::write(Path::new(out_dir).join("proofs.md"), md.join("\n") + "\n")?;

    Ok(ProofOutcome {
        theorems: theorems.len(),
        entries: meta.len(),
        shards: pieces.len(),
        skipped: tally.skipped(),
        passed,
        lean_stdout: stdout,
    })
}

fn evidence_exists(d: &Dataset, out_dir: &str) -> bool {
    Path::new(out_dir)
        .join("evidence")
        .join(safe_id(&d.id))
        .join("preview.json")
        .exists()
}

/// 取样例：快照优先，快照读不出来才回退实时抓。
///
/// 返回 `Err` 时已经把「为什么」区分到 [`SkipReason`]：快照解析失败与网络抓不到
/// 是两个完全不同的排查方向，不能都写成一句「取样例失败」。
fn load_rows(
    d: &Dataset,
    out_dir: &str,
    client: &dyn CatalogSource,
) -> std::result::Result<Vec<Vec<String>>, SkipReason> {
    let path = Path::new(out_dir)
        .join("evidence")
        .join(safe_id(&d.id))
        .join("preview.json");
    let mut snapshot_broken = false;
    if let Ok(bytes) = fs::read(&path) {
        match client.rows_from_raw(&bytes) {
            // 快照优先，且由适配器解析——证明对象必须和存证对象是同一份字节。
            Ok(rows) => return Ok(rows),
            Err(_) => snapshot_broken = true,
        }
    }
    match client.rows(&d.id, PREVIEW_SIZE) {
        Ok(rows) => Ok(rows),
        Err(_) if snapshot_broken => Err(SkipReason::UnreadableSnapshot),
        Err(_) => Err(SkipReason::FetchFailed),
    }
}

/// 样例指纹：实现已搬进 `assay-judge::fingerprint`。
///
/// 实时模式要在浏览器里当场算它（现场抓的字节要和存证的 `preview.json` 对账），
/// 而本 crate 带着 `ureq` 与 `std::thread`，编不到 wasm。这里只 re-export，
/// `assay_core::proof::fingerprint` 的路径与行为一个都没变。见 D123。
pub use assay_judge::fingerprint::fingerprint;

/// 供 CLI 使用：`lean` 不在 PATH 时给出可操作的错误。
pub fn require_lean() -> Result<()> {
    lean::lean_command()
        .arg("--version")
        .output()
        .map(|_| ())
        .map_err(|_| Error::Other("找不到 lean，请先安装 elan/lean4".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::DatasetMeta;
    use crate::model::CatalogRecord;
    use serde_json::{json, Value};

    /// 只提供快照解析：这些测试把 `preview.json` 直接写到临时目录，
    /// 走「快照优先」路径，不需要任何网络。
    struct SnapshotSource;

    impl CatalogSource for SnapshotSource {
        fn platform(&self) -> &str {
            "测试平台"
        }
        fn catalog_page(&self, _: usize) -> Result<(usize, usize, Vec<CatalogRecord>)> {
            Err(Error::Other("测试用不到目录".into()))
        }
        fn catalog_all(&self, _: usize) -> Result<Vec<CatalogRecord>> {
            Err(Error::Other("测试用不到目录".into()))
        }
        fn meta(&self, _: &str) -> Result<DatasetMeta> {
            Err(Error::Other("测试用不到元信息".into()))
        }
        fn rows(&self, _: &str, _: usize) -> Result<Vec<Vec<String>>> {
            Err(Error::Other("测试只走快照，不应联网".into()))
        }
        fn rows_from_raw(&self, raw: &[u8]) -> Result<Vec<Vec<String>>> {
            let v: Value = serde_json::from_slice(raw)
                .map_err(|e| Error::Other(format!("测试快照非法 JSON: {e}")))?;
            Ok(crate::api::preview_rows(&v))
        }
        fn detail_raw(&self, _: &str) -> Result<Vec<u8>> {
            Err(Error::Other("测试用不到原始详情".into()))
        }
        fn preview_raw(&self, _: &str, _: usize) -> Result<Vec<u8>> {
            Err(Error::Other("测试用不到原始预览".into()))
        }
    }

    fn tmpdir(tag: &str) -> crate::testtmp::TmpDir {
        crate::testtmp::TmpDir::new(&format!("proof-{tag}"))
    }

    /// 没有落盘快照、只能实时取数的客户端。
    ///
    /// 它存在的唯一理由是让「没有存证就不算快照」这条能红：
    /// 只有「有快照」的用例时，`evidence_exists` 恒真也没人发现。
    struct LiveSource;

    impl CatalogSource for LiveSource {
        fn platform(&self) -> &str {
            "测试平台（实时）"
        }
        fn catalog_page(&self, _: usize) -> Result<(usize, usize, Vec<CatalogRecord>)> {
            Err(Error::Other("测试用不到目录".into()))
        }
        fn catalog_all(&self, _: usize) -> Result<Vec<CatalogRecord>> {
            Err(Error::Other("测试用不到目录".into()))
        }
        fn meta(&self, _: &str) -> Result<DatasetMeta> {
            Err(Error::Other("测试用不到元信息".into()))
        }
        fn rows(&self, _: &str, _: usize) -> Result<Vec<Vec<String>>> {
            Ok(vec![
                vec!["字段A".into(), "字段B".into()],
                vec![String::new(), "2".into()],
                vec!["v".into(), String::new()],
            ])
        }
        fn rows_from_raw(&self, _: &[u8]) -> Result<Vec<Vec<String>>> {
            Err(Error::Other("测试里没有快照".into()))
        }
        fn detail_raw(&self, _: &str) -> Result<Vec<u8>> {
            Err(Error::Other("测试用不到原始详情".into()))
        }
        fn preview_raw(&self, _: &str, _: usize) -> Result<Vec<u8>> {
            Err(Error::Other("测试用不到原始预览".into()))
        }
    }

    /// 第二个参数是平台说「有没有预览」。给 0 时连行一起清零——「没有样例」在这一批
    /// 里指的是**一行都没拿到**，平台标志为 0 却真取了行仍是可证对象（D114）。
    fn dataset(id: &str, has_preview: i64) -> Dataset {
        let n = if has_preview == 1 { 2 } else { 0 };
        Dataset {
            id: id.into(),
            name: format!("数据集{id}"),
            has_preview,
            declared_cols: 2,
            sample_cols: if n == 0 { 0 } else { 2 },
            sample_rows: n,
            empty_rate: 0.25,
            ..Default::default()
        }
    }

    /// 平台标志为 0、但接口真给了 5 行的数据集照样要出定理：拿标志当选人条件会把
    /// 这类整批漏掉（2026-12-07 那批 3,576 条就是这种）。
    #[test]
    fn flagged_no_preview_but_with_rows_still_gets_proofs() {
        let dir = tmpdir("flag-off-but-rows");
        let mut d = dataset("rows-but-flag-off", 0);
        d.sample_rows = 5;
        d.sample_cols = 2;
        put_snapshot(&dir, &d, sample_rows());

        let out = prove_top_with(&[d], 10, dir.to_str().unwrap(), &SnapshotSource, |_| {
            (true, "ok".into())
        })
        .unwrap();
        assert_eq!(out.entries, 1, "有行就该进证明，与平台标志无关");
        assert_eq!(skipped_json(&dir)["noSample"], 0);
        fs::remove_dir_all(&dir).unwrap();
    }

    fn put_snapshot(dir: &Path, d: &Dataset, data: Value) {
        let p = dir
            .join("evidence")
            .join(safe_id(&d.id))
            .join("preview.json");
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, serde_json::to_vec(&data).unwrap()).unwrap();
    }

    fn sample_rows() -> Value {
        json!({"result": {"data": [
            ["字段A", "字段B"],
            ["", "2"],
            ["v", null]
        ]}})
    }

    /// 生成的定理、元信息、快照来源都必须来自同一份落盘字节。
    /// 这里用假 Lean，机器没装 lean 也能验证生成侧。
    #[test]
    fn prove_top_generates_from_snapshot() {
        let dir = tmpdir("ok");
        let d = dataset("abc", 1);
        put_snapshot(&dir, &d, sample_rows());

        let out = prove_top_with(
            &[d.clone(), dataset("no-preview", 0)],
            10,
            dir.to_str().unwrap(),
            &SnapshotSource,
            |_| (true, "ok".into()),
        )
        .unwrap();
        assert_eq!(out.entries, 1, "没有样例的数据集不该进入证明");
        assert_eq!(out.theorems, 2, "两列应生成两条计数定理");
        assert!(out.passed);
        assert_eq!(out.lean_stdout, "ok");

        let proofs: Vec<serde_json::Value> =
            serde_json::from_slice(&fs::read(dir.join("proofs.json")).unwrap()).unwrap();
        assert_eq!(proofs.len(), 1);
        assert_eq!(proofs[0]["source"], "snapshot");
        assert_eq!(proofs[0]["id"], "abc");
        assert_eq!(proofs[0]["rows"], 2);
        assert_eq!(proofs[0]["sha256"].as_str().unwrap().len(), 64);

        let merged = fs::read_to_string(dir.join("TopProofs.lean")).unwrap();
        assert!(merged.contains("theorem"), "合并入口里必须有定理：{merged}");
        assert!(
            merged.contains("空值率 25.0%"),
            "数据集注释里的空值率要与数据一致（0.25 → 25.0%）：{merged}"
        );
        assert_eq!(
            fs::read_to_string(dir.join("verify.txt")).unwrap(),
            "PASS\n"
        );
        let md = fs::read_to_string(dir.join("proofs.md")).unwrap();
        assert!(
            !md.contains("| 跳过原因 |"),
            "一条都没按原因跳过，就不该印一张空表：{md}"
        );
        assert!(!md.contains("账不平"), "账是平的，不该警告读者账不平：{md}");
        assert!(md.contains("PASS"), "md 要交代内核结果：{md}");
        fs::remove_dir_all(&dir).unwrap();
    }

    /// T022 的主断言：分片并起来**恰好**等于合并入口，而且每片都能单独站住。
    ///
    /// 「单独站住」在这里的含义是可离线检查的：每个分片自带 `rows_k` 定义、
    /// 自带 `countEmpty`、定理引用的是同一片里的 `rows_k`。这样别人拿走一个
    /// `.lean` 文件就能单独 `lean` 一遍，不用先拼回合并文件。
    #[test]
    fn shards_union_exactly_matches_the_merged_entry() {
        let dir = tmpdir("shards");
        let a = dataset("aaa", 1);
        let b = dataset("bbb", 1);
        put_snapshot(&dir, &a, sample_rows());
        put_snapshot(&dir, &b, sample_rows());

        let out = prove_top_with(&[a, b], 10, dir.to_str().unwrap(), &SnapshotSource, |_| {
            (true, "ok".into())
        })
        .unwrap();
        assert_eq!(out.shards, 2, "两个可证数据集应落两份分片");
        assert_eq!(out.entries, 2);
        assert_eq!(out.theorems, 4, "2 列 × 2 个数据集");

        let merged = fs::read_to_string(dir.join("TopProofs.lean")).unwrap();
        let idx: serde_json::Value =
            serde_json::from_slice(&fs::read(dir.join(INDEX_FILE)).unwrap()).unwrap();
        assert_eq!(idx["schema"], INDEX_SCHEMA);
        assert_eq!(idx["merged"], "TopProofs.lean");
        let shards = idx["shards"].as_array().unwrap();
        assert_eq!(shards.len(), 2);

        let mut sources = Vec::new();
        for s in shards {
            let rel = s["file"].as_str().unwrap();
            let text = fs::read_to_string(dir.join(rel)).unwrap();
            let k = s["index"].as_u64().unwrap();
            // 自带定义，且定理不悬空：引用的 `rows_k` 就在同一份文件里。
            assert!(text.contains("def countEmpty"), "{rel} 缺计数函数");
            assert!(
                text.contains(&format!("def rows_{k} :")),
                "{rel} 缺 rows_{k} 定义，定理会悬空"
            );
            assert_eq!(
                s["theorems"].as_u64().unwrap() as usize,
                text.lines().filter(|l| l.starts_with("theorem ")).count(),
                "{rel} 清单登记的定理数与文件里实际条数不符"
            );
            sources.push(text);
        }
        assert!(
            shards_cover_merged(&sources, &merged),
            "分片定理集合与合并入口不一致"
        );

        // 合并入口覆盖两片：定理名带全局编号，能在分片里逐字找到。
        for s in shards {
            let text = fs::read_to_string(dir.join(s["file"].as_str().unwrap())).unwrap();
            for line in theorem_lines(&text) {
                assert!(merged.contains(&line), "合并入口里找不到分片定理：{line}");
            }
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    /// 上一批留在 `proofs/` 里的分片必须清掉：否则「30 份全通过」会被读成
    /// 「上一批的 500 份也还证着」。
    #[test]
    fn stale_shards_from_a_previous_run_are_cleared() {
        let dir = tmpdir("stale");
        let d = dataset("abc", 1);
        put_snapshot(&dir, &d, sample_rows());
        let stale = dir.join(SHARDS_DIR);
        fs::create_dir_all(&stale).unwrap();
        fs::write(
            stale.join("last-batch.lean"),
            "theorem old : True := by decide",
        )
        .unwrap();

        prove_top_with(&[d], 10, dir.to_str().unwrap(), &SnapshotSource, |_| {
            (true, "ok".into())
        })
        .unwrap();
        assert!(!stale.join("last-batch.lean").exists(), "旧分片没被清掉");
        fs::remove_dir_all(&dir).unwrap();
    }

    /// 两个 id 折成同一个文件名时不能静默互盖：加序号，两片都在。
    #[test]
    fn colliding_shard_names_get_a_suffix_instead_of_overwriting() {
        let dir = tmpdir("collide");
        let a = dataset("a/b", 1);
        let b = dataset("a:b", 1);
        put_snapshot(&dir, &a, sample_rows());
        put_snapshot(&dir, &b, sample_rows());

        let out = prove_top_with(&[a, b], 10, dir.to_str().unwrap(), &SnapshotSource, |_| {
            (true, "ok".into())
        })
        .unwrap();
        assert_eq!(out.shards, 2);
        assert!(dir.join(SHARDS_DIR).join("a_b.lean").is_file());
        assert!(dir.join(SHARDS_DIR).join("a_b-2.lean").is_file());
        assert!(out.passed, "碰撞已处理，不该因此判失败");
        fs::remove_dir_all(&dir).unwrap();
    }

    /// 守卫本身要能红：少一条、多一条、重复一条都必须判不一致。
    #[test]
    fn shard_guard_rejects_missing_extra_and_duplicated_theorems() {
        let merged = lean::module(
            &["def rows_0 : List (List Nat) := [[0]]".into()],
            &[lean::count_empty_theorem(0, 0, 0)],
        );
        let shard = lean::module(
            &["def rows_0 : List (List Nat) := [[0]]".into()],
            &[lean::count_empty_theorem(0, 0, 0)],
        );
        assert!(shards_cover_merged(std::slice::from_ref(&shard), &merged));

        // 少一条
        let empty = lean::module(&["def rows_0 : List (List Nat) := [[0]]".into()], &[]);
        assert!(!shards_cover_merged(&[empty], &merged));

        // 多一条
        let extra = lean::module(
            &["def rows_1 : List (List Nat) := [[0]]".into()],
            &[lean::count_empty_theorem(1, 0, 0)],
        );
        assert!(!shards_cover_merged(&[shard.clone(), extra], &merged));

        // 同一条出现两次：集合比较会放过，多重集比较必须红。
        assert!(!shards_cover_merged(&[shard.clone(), shard], &merged));
    }

    /// 公理审计问内核「哪几条定理」全靠 [`theorem_names`]：名字认错，问的就是别的定理，
    /// 内核照常报出一份足迹、门禁照常判绿——漏审的那条没人会发现。
    ///
    /// 这个函数此前只被 `crates/cli` 用，而 `cargo mutants` 的 `test_package` 只有
    /// `assay-core` 与 `assay-judge`（见 `.cargo/mutants.toml`），等于没有一条断言看过它：
    /// 「返回空集 / 返回一个假名字 / 返回空串」三条变异体因此全部存活。
    /// 补断言而不是登记白名单——它们活下来会让公理审计审错对象。
    #[test]
    fn theorem_names_list_every_top_level_theorem_and_nothing_else() {
        let module = "\
-- 数据集 abc
def rows_0 : List (List Nat) := [[0]]
theorem empty_0_0 : rows_0 0 = 0 := by decide
  theorem indented : True := trivial
-- theorem commented_out : True := trivial
theorem   spaced_name   : True := trivial
theorem second : rows_0 1 = 1 := by decide
";
        assert_eq!(
            theorem_names(module),
            vec![
                "empty_0_0".to_string(),
                "spaced_name".to_string(),
                "second".to_string(),
            ],
            "只认行首 `theorem `，名字按空白切，顺序照原样"
        );
        assert_eq!(
            theorem_names(module).len(),
            theorem_lines(module).len(),
            "取名字与取整行必须同一条口径：漏一条就是那条没审过"
        );
        assert!(
            theorem_names("def rows_0 : List (List Nat) := [[0]]\n").is_empty(),
            "没有定理的模块不该凭空报出名字"
        );
    }

    /// T030：全量账本。每条数据集必须落到四个格子之一，加起来等于全量。
    fn skipped_json(dir: &Path) -> serde_json::Value {
        serde_json::from_slice(&fs::read(dir.join(SKIPPED_FILE)).unwrap()).unwrap()
    }

    #[test]
    fn header_only_preview_is_counted_as_empty_sample() {
        let dir = tmpdir("skip-empty");
        let d = dataset("abc", 1);
        put_snapshot(&dir, &d, json!({"result": {"data": [["字段A", "字段B"]]}}));

        let out = prove_top_with(&[d], 10, dir.to_str().unwrap(), &SnapshotSource, |_| {
            (true, "ok".into())
        })
        .unwrap();
        assert_eq!(out.skipped, 1, "只有表头应记为跳过");
        assert!(out.passed, "账是平的、内核也没报错，不该红");

        let v = skipped_json(&dir);
        assert_eq!(v["schema"], SKIPPED_SCHEMA);
        assert_eq!(v["audited"], 1);
        assert_eq!(v["provable"], 0);
        assert_eq!(v["skipped"], 1);
        assert_eq!(v["counts"]["empty-sample"], 1);
        assert_eq!(v["balanced"], true);
        assert_eq!(v["reasons"][0]["id"], "abc");
        assert_eq!(v["reasons"][0]["reason"], "empty-sample");
        fs::remove_dir_all(&dir).unwrap();
    }

    /// 解析出 0 行的表和「只有表头」必须分开：线上实测前者多半是适配器对不上
    /// （同一份快照换个 `--source` 就解析出空表），后者是平台真没给记录。
    #[test]
    fn an_empty_table_is_not_the_same_as_a_header_only_sample() {
        let dir = tmpdir("skip-empty-table");
        let d = dataset("abc", 1);
        put_snapshot(&dir, &d, json!({"result": {"data": []}}));

        prove_top_with(&[d], 10, dir.to_str().unwrap(), &SnapshotSource, |_| {
            (true, "ok".into())
        })
        .unwrap();
        let v = skipped_json(&dir);
        assert_eq!(v["counts"]["empty-table"], 1);
        assert!(
            v["counts"].get("empty-sample").is_none(),
            "不该记成只有表头"
        );
        assert_eq!(v["balanced"], true);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// 没有快照、实时也取不到 → `fetch-failed`；快照存在但解析不出来 → 另一格。
    /// 两者混成一格，排查方向就错了（一个查网络，一个查证据包）。
    #[test]
    fn fetch_failures_and_unreadable_snapshots_are_counted_separately() {
        let dir = tmpdir("skip-fetch");
        let no_snapshot = dataset("no-snap", 1);
        let broken = dataset("broken-snap", 1);
        let p = dir
            .join("evidence")
            .join(safe_id(&broken.id))
            .join("preview.json");
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, b"{ this is not json").unwrap();

        let out = prove_top_with(
            &[no_snapshot, broken],
            10,
            dir.to_str().unwrap(),
            &SnapshotSource,
            |_| (true, "ok".into()),
        )
        .unwrap();
        assert_eq!(out.skipped, 2);
        let v = skipped_json(&dir);
        assert_eq!(v["counts"]["fetch-failed"], 1);
        assert_eq!(v["counts"]["unreadable-snapshot"], 1);
        assert_eq!(v["balanced"], true);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// 没给样例的那一类在进循环之前就数好：`pick_top` 会把它们过滤掉，
    /// 在循环里数只会数到 0，账就永远不平。
    #[test]
    fn catalog_rows_without_samples_are_counted_before_the_loop() {
        let dir = tmpdir("skip-nosample");
        let with = dataset("with", 1);
        put_snapshot(&dir, &with, sample_rows());

        let out = prove_top_with(
            &[dataset("without", 0), with],
            10,
            dir.to_str().unwrap(),
            &SnapshotSource,
            |_| (true, "ok".into()),
        )
        .unwrap();
        assert_eq!(out.entries, 1);
        let v = skipped_json(&dir);
        assert_eq!(v["audited"], 2);
        assert_eq!(v["noSample"], 1);
        assert_eq!(v["selected"], 1);
        assert_eq!(v["provable"], 1);
        assert_eq!(v["balanced"], true);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// 被 `--top` 截断的**不是**「不可证」：它们只是没被这一批试过。
    #[test]
    fn the_top_cut_is_counted_apart_from_unprovable() {
        let dir = tmpdir("skip-top");
        let a = dataset("aa", 1);
        let b = dataset("bb", 1);
        let c = dataset("cc", 1);
        for d in [&a, &b, &c] {
            put_snapshot(&dir, d, sample_rows());
        }

        let out = prove_top_with(
            &[a, b, c],
            2,
            dir.to_str().unwrap(),
            &SnapshotSource,
            |_| (true, "ok".into()),
        )
        .unwrap();
        assert_eq!(out.entries, 2);
        let v = skipped_json(&dir);
        assert_eq!(v["notSelected"], 1);
        assert_eq!(v["selected"], 2);
        assert_eq!(v["skipped"], 0);
        assert_eq!(v["balanced"], true);
        let md = fs::read_to_string(dir.join("proofs.md")).unwrap();
        assert!(md.contains("截断"), "md 里要交代被截断的那些：{md}");
        fs::remove_dir_all(&dir).unwrap();
    }

    /// 跳过理由与计数：两处都是「少一条就少一格」的表，只断言非空等于没断言。
    #[test]
    fn skip_labels_say_what_to_check_next() {
        let labels: Vec<&str> = [
            SkipReason::EmptyTable,
            SkipReason::EmptySample,
            SkipReason::UnreadableSnapshot,
            SkipReason::FetchFailed,
        ]
        .iter()
        .map(|r| r.label())
        .collect();
        for (i, want) in ["0 行或 0 列", "表头", "样例", "快照"].iter().enumerate() {
            assert!(
                labels[i].contains(want),
                "第 {i} 条理由要提到「{want}」，实际是「{}」",
                labels[i]
            );
        }
        let unique: std::collections::BTreeSet<&str> = labels.iter().copied().collect();
        assert_eq!(unique.len(), 4, "四条理由不能重样：{labels:?}");
    }

    #[test]
    fn selected_counts_provable_plus_skipped() {
        let mut t = SkipTally::default();
        assert_eq!(t.selected(3), 3, "没有跳过时纳入数就是可证数");
        t.hit(SkipReason::EmptyTable);
        t.hit(SkipReason::FetchFailed);
        assert_eq!(t.skipped(), 2);
        assert_eq!(
            t.selected(3),
            5,
            "纳入 = 真证了的 + 按原因跳过的；少算就把「跳过」说成「没纳入」"
        );
    }

    /// 清分片目录：目录不在是正常（第一批跑），路径是文件才是真错误。
    #[test]
    fn clear_stale_shards_tolerates_a_missing_dir_and_refuses_a_file() {
        let dir = tmpdir("clear");
        assert!(
            clear_stale_shards(&dir.join("no-such-subdir")).is_ok(),
            "目录不存在等于没有残留，不该报错"
        );
        let file = dir.join("not-a-dir.txt");
        fs::write(&file, b"x").unwrap();
        assert!(
            clear_stale_shards(&file).is_err(),
            "路径是文件时必须报错：静默跳过等于假装清干净了"
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    /// 账平的时候**不能**出现「账不平」警告；跳过表也不能只在空表时才印。
    #[test]
    fn the_markdown_prints_the_skip_table_only_when_there_are_skips() {
        let dir = tmpdir("md-skip");
        let d = dataset("abc", 1);
        put_snapshot(&dir, &d, json!({"result": {"data": [["字段A", "字段B"]]}}));
        let out = prove_top_with(&[d], 10, dir.to_str().unwrap(), &SnapshotSource, |_| {
            (true, "ok".into())
        })
        .unwrap();
        assert_eq!(out.entries, 0);
        let md = fs::read_to_string(dir.join("proofs.md")).unwrap();
        assert!(md.contains("| 跳过原因 |"), "有跳过就该印表：{md}");
        assert!(md.contains("`empty-sample`"), "原因要具体到键：{md}");
        assert!(!md.contains("账不平"), "这条已经交代过了，不该报不平：{md}");
        fs::remove_dir_all(&dir).unwrap();
    }

    /// 守卫本身要能红：少记一格就不算平。
    #[test]
    fn the_balance_check_rejects_on_accounted_dataset() {
        let mut t = SkipTally::default();
        assert!(t.balanced(0, 0), "空批次是平的");
        assert!(!t.balanced(0, 1), "全量有 1 条却一格都没记，必须不平");

        t.no_sample = 1;
        assert!(t.balanced(0, 1));

        t.not_selected = 1;
        assert!(!t.balanced(0, 1));
    }

    /// 「纳入」= 「可证」+ 「按原因跳过」。三个数互相对得上，账才能平。
    #[test]
    fn selected_adds_the_skipped_back_in() {
        let mut t = SkipTally::default();
        assert_eq!(t.selected(5), 5, "一条没跳过时，纳入数就是可证数");
        t.empty_table = 2;
        t.empty_sample = 1;
        assert_eq!(t.skipped(), 3);
        assert_eq!(t.selected(5), 8, "纳入 = 可证 + 按原因跳过");
    }

    /// 四个跳过理由的人读文案要能互相区分：它直接印在 `proofs.md` 的表格里。
    #[test]
    fn every_skip_reason_has_its_own_label() {
        let all = [
            SkipReason::EmptyTable,
            SkipReason::EmptySample,
            SkipReason::UnreadableSnapshot,
            SkipReason::FetchFailed,
        ];
        let labels: Vec<&str> = all.iter().map(|w| w.label()).collect();
        for (w, l) in all.iter().zip(&labels) {
            assert!(!l.is_empty(), "{} 的 label 不能是空串", w.key());
            assert!(*l != "xyzzy", "{} 的 label 不能是占位符", w.key());
        }
        let unique: std::collections::BTreeSet<&&str> = labels.iter().collect();
        assert_eq!(
            unique.len(),
            all.len(),
            "四个理由的文案必须互不相同：{labels:?}"
        );
        assert!(labels[0].contains("0 行或 0 列"), "{}", labels[0]);
        assert!(labels[1].contains("只有表头"), "{}", labels[1]);
        assert!(labels[2].contains("证据包"), "{}", labels[2]);
        assert!(labels[3].contains("没有可用快照"), "{}", labels[3]);
    }

    /// 清旧分片：目录不在不算错（第一次跑），但其它读盘错误必须报出来。
    /// 清不掉就会出现「这批 30 个，目录里却躺着上一批 500 份」的假绿。
    #[test]
    fn stale_shard_cleanup_tolerates_only_a_missing_dir() {
        let dir = tmpdir("shards-clean");
        let shards = dir.join("shards");

        // ① 目录不存在：第一次跑，不是错误。
        clear_stale_shards(&shards).expect("分片目录还不存在不算错");

        // ② 存在时只清 `*.lean`，别的文件不是我们的东西。
        fs::create_dir_all(&shards).unwrap();
        fs::write(shards.join("old.lean"), "theorem old : True := trivial").unwrap();
        fs::write(shards.join("keep.txt"), "别动我").unwrap();
        clear_stale_shards(&shards).unwrap();
        assert!(!shards.join("old.lean").exists(), "上一批的分片必须清掉");
        assert!(
            shards.join("keep.txt").exists(),
            "只动 .lean，不碰别人的文件"
        );

        // ③ 路径存在但不是目录：这不是「还没有目录」，必须报错而不能当成清完了。
        let not_a_dir = dir.join("not-a-dir");
        fs::write(&not_a_dir, "x").unwrap();
        let err = clear_stale_shards(&not_a_dir).expect_err("读不了目录就必须报错");
        assert!(err.to_string().contains("not-a-dir"), "{err}");

        fs::remove_dir_all(&dir).unwrap();
    }

    /// 内核三种裁决的翻译：过没过、正文写什么。这一层不需要装 lean，所以它活在单测里。
    /// 「装没装 lean」必须与「证明错了」分开——合成一句「失败」会把人送去改证明。
    #[test]
    fn verdict_parts_separate_a_missing_lean_from_a_rejection() {
        assert_eq!(verdict_parts(lean::Verdict::Pass), (true, String::new()));

        let (ok, text) = verdict_parts(lean::Verdict::Kernel("error: unsolved goals".into()));
        assert!(!ok);
        assert_eq!(text, "error: unsolved goals", "内核正文要原样落盘");

        let (ok, text) = verdict_parts(lean::Verdict::NoLean("No such file or directory".into()));
        assert!(!ok);
        assert!(text.contains("无法执行 lean"), "要说清是环境问题：{text}");
        assert!(text.contains("No such file"), "系统错因不能丢：{text}");
    }

    /// Lean 失败时要把内核输出原样落盘，而不是只写 FAIL 让人猜。
    #[test]
    fn prove_top_keeps_lean_output_on_failure() {
        let dir = tmpdir("fail");
        let d = dataset("abc", 1);
        put_snapshot(&dir, &d, sample_rows());

        let out = prove_top_with(&[d], 10, dir.to_str().unwrap(), &SnapshotSource, |_| {
            (false, "error: unsolved goals".into())
        })
        .unwrap();
        assert!(!out.passed);
        assert_eq!(out.lean_stdout, "error: unsolved goals");
        let verify = fs::read_to_string(dir.join("verify.txt")).unwrap();
        assert!(verify.starts_with("FAIL\nerror: unsolved goals"));
        fs::remove_dir_all(&dir).unwrap();
    }

    /// 对应线上 109/500：平台只给表头，没有可证命题，跳过而不是硬凑定理。
    #[test]
    fn prove_top_skips_header_only_preview() {
        let dir = tmpdir("header");
        let d = dataset("abc", 1);
        put_snapshot(&dir, &d, json!({"result": {"data": [["字段A", "字段B"]]}}));

        let out = prove_top_with(&[d], 10, dir.to_str().unwrap(), &SnapshotSource, |_| {
            (true, "ok".into())
        })
        .unwrap();
        assert_eq!(out.entries, 0);
        assert_eq!(out.theorems, 0);
        let proofs: Vec<serde_json::Value> =
            serde_json::from_slice(&fs::read(dir.join("proofs.json")).unwrap()).unwrap();
        assert!(proofs.is_empty());
        // 跳过了就得在 md 里交代，而且要说清是哪一类跳过。
        let md = fs::read_to_string(dir.join("proofs.md")).unwrap();
        assert!(md.contains("| 跳过原因 |"), "跳过表不能略：{md}");
        assert!(md.contains("`empty-sample`"), "要写清跳过原因：{md}");
        assert!(md.contains("只有表头"), "人读的那句话也要在：{md}");
        fs::remove_dir_all(&dir).unwrap();
    }

    /// 没有落盘快照、只能实时取数时，`proofs.json` 必须如实写 `live`。
    ///
    /// 反过来（永远当作有快照）会把「现场抓的」标成「快照」，
    /// 正好是不变量 2 要禁的事：证的对象必须已经存证。
    #[test]
    fn live_rows_are_labelled_live_not_snapshot() {
        let dir = tmpdir("live");
        let d = dataset("abc", 1); // 故意不写 preview.json

        let out = prove_top_with(&[d], 10, dir.to_str().unwrap(), &LiveSource, |_| {
            (true, "ok".into())
        })
        .unwrap();
        assert_eq!(out.entries, 1, "实时取数也要能出证明");
        let proofs: Vec<serde_json::Value> =
            serde_json::from_slice(&fs::read(dir.join("proofs.json")).unwrap()).unwrap();
        assert_eq!(
            proofs[0]["source"], "live",
            "没有落盘快照就不能标成 snapshot"
        );
        fs::remove_dir_all(&dir).unwrap();
    }
}
