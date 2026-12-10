//! 导出给前端读的静态 JSON。
//!
//! 字段口径与旧版 `scripts/export_web.py` 一致；前端只读这个文件，不需要后端。

use crate::aggregate::load_catalog;
use crate::model::{Dataset, EvidenceEntry, Explanation, ProofEntry};
use crate::util::safe_id;
use crate::{Error, Result};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// `data.json` / `index.json` 的格式版本（行契约）。
///
/// 与 `bundle::FORMAT` 是同一种思路、两个独立版本号：那份管产物清单（路径、哈希、
/// 聚合 digest），这份管前端读什么字段。两者变化的理由不同，合成一个数会让
/// 「加一行字段」和「清单换算法」被迫共用一个版本号。
///
/// 递增规则：删字段、改语义（同一个键换了单位或口径）必须 +1；只加可选字段不必——
/// 旧前端读新数据时会忽略多余的键，结论仍然正确。
/// 前端 `crates/web/src/model.rs` 持有一份副本（它刻意不依赖 core），那份副本由
/// 那边的 `format_copies_stay_in_sync` 测试逐字守着。
pub const DATA_FORMAT: u32 = 1;

pub struct ExportOptions<'a> {
    pub items_path: &'a str,
    pub summary_path: &'a str,
    pub proofs_path: Option<&'a str>,
    pub catalog_path: Option<&'a str>,
    pub evidence_path: Option<&'a str>,
    pub explanations_path: Option<&'a str>,
    /// 批次的确权卡与合规自查表（`<out>/provenance.json`）。给了就嵌进 `data.json`
    /// 的 `provenance`，前端在检查项页底部原样印出来。
    ///
    /// 这是**批次级**产物，不是行级：它说的是「这一批机器查到了什么」，所以
    /// 不进索引行白名单、也不进 `light_row`——那两处装的是逐条数据集的字段。
    pub provenance_path: Option<&'a str>,
    /// 报告目录：命中 `<dir>/<safe_id>.md` 的行会在前端得到下载链接
    pub reports_dir: Option<&'a str>,
    pub out_path: &'a str,
    pub limit: usize,
    /// 快照日期（写进 `generatedAt`）。`None` 时按 `run.json` → 证据时间自动推，
    /// 都拿不到就**报错**，不猜。
    pub snapshot_date: Option<&'a str>,
    /// 跑批历史日志（`history/summary.json`）。给了就嵌进 `data.json` 的 `history`，
    /// 前端据此画曲线。只**读**不写：追加由 `assay history` 负责，
    /// 让「导出」保持纯读，副作用只在一个地方发生。
    pub history_path: Option<&'a str>,
    /// **其它源**的跑批历史日志，一源一份。
    ///
    /// 给了就按源名分组嵌进 `data.json` 的 `histories`，供多源对比页并排。本批自己的
    /// 源仍走 [`Self::history_path`]——同一批数字不存两处：两处都在时改一处忘另一处，
    /// 页面上会比出一个两边都没说过的数。
    ///
    /// 一份日志只记一个源（`history::append` 拒绝把两个源写进同一份日志），所以多源靠
    /// 多份日志。读不到源名的日志（老日志）与本批同源的日志都会被跳过并提示，不猜。
    pub other_history_paths: &'a [&'a str],
    /// `Some(n)` 时额外产出 `index.json` + `shards/NN.json`（**全量，不受 limit 影响**）。
    ///
    /// 起因：单文件 `data.json` 是全量加载的，一周涨 723KB，52 周就是 37MB。
    /// 分层后索引（列表用）常驻，详情按分片懒加载。`data.json` 保持原样，
    /// 两个产物并存，前端可以分步迁移。
    pub shards: Option<usize>,
}

#[derive(Debug)]
pub struct ExportOutcome {
    pub rows: usize,
    pub total: usize,
    pub proofs: usize,
    pub evidence: usize,
    pub explanations: usize,
    /// 实际写出的分片数（未开 split 时为 0）
    pub shards_written: usize,
}

/// 数据集 → 分片号。纯函数、确定性：同一批数据任何时候切分结果一致。
///
/// 用 SHA-256 前 4 字节取模，而不是 `id.len()` 之类的便宜哈希——平台 id 是
/// base64（含 `+ / =`），前缀高度相似，便宜哈希会让分片严重倾斜。
///
/// 分片号同时写进索引的每一行，前端**不需要**复刻这个函数：
/// 「只有一处实现」这个不变量在跨语言边界上同样成立。
pub fn shard_of(id: &str, shards: usize) -> usize {
    if shards <= 1 {
        return 0;
    }
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(id.as_bytes());
    let d = h.finalize();
    let n = u32::from_be_bytes([d[0], d[1], d[2], d[3]]) as usize;
    n % shards
}

/// 索引行的字段白名单：列表页要用到的全部字段。
///
/// 刻意用手写白名单而不是「全字段减几个」——新增字段时默认**不进**索引，
/// 逼着人想一次「这个字段列表页真的需要吗」，避免索引悄悄膨胀回单文件的体积。
const INDEX_FIELDS: [&str; 12] = [
    "id",
    "name",
    "dept",
    "updateCycle",
    "lagDays",
    "stopped",
    "declaredCols",
    "sampleCols",
    "emptyRate",
    "allEmptyCols",
    "schemaKind",
    "score",
];

pub fn export(opts: &ExportOptions<'_>) -> Result<ExportOutcome> {
    let items = crate::audit::read_items(opts.items_path)?;
    let summary: Value = read_json(opts.summary_path)?
        .ok_or_else(|| Error::Other(format!("缺少 {}", opts.summary_path)))?;

    let tables = SideTables::load(opts.proofs_path, opts.evidence_path, opts.explanations_path);
    let provenance = match opts.provenance_path {
        Some(p) => read_provenance(p)?,
        None => None,
    };
    let catalog = load_update_times(opts.catalog_path)?;

    let total = items.len();
    let mut summary = summary;
    // 快照日期必须来自这次跑批，不能写死。
    //
    // 这里原来是 `const SNAPSHOT_DATE = "2026-11-14"`，注释写着「重跑时跟着改」——
    // 而事实是没人会记得改：页头写死 11-14，500 份证据每份都写着 `fetchedAt: 11-18`，
    // 同一页两个日期。写死的日期不会报错，只会安静地变旧。
    //
    // 三档来源，按可信度排队：显式参数 → `run.json`（audit 开跑时写的清单）
    // → 证据里的抓取日期。都拿不到就报错：export 没有能力知道数据是哪天的，
    // 编一个出来只会把错误藏到页面上。
    //
    // 来源本身也写进产物（`generatedAtFrom`）：同样的日期，来自清单和来自
    // 「记得传参数」是两件事，读产物的人有权知道是哪种。
    let (snapshot_date, snapshot_from) = match opts.snapshot_date {
        Some(s) => (Some(s.to_string()), "explicit"),
        None => {
            match captured_at_of(opts.items_path).and_then(|t| date_part(&t).map(str::to_string)) {
                Some(d) => (Some(d.to_string()), "run.json"),
                None => (snapshot_date_of_evidence(&tables.evidence), "evidence"),
            }
        }
    };
    let snapshot_date = snapshot_date.ok_or_else(|| {
        Error::Other(format!(
            "无法确定快照日期：{} 旁边没有 run.json，也没有证据文件。\
             跑一次 audit 会写 run.json，或用 --snapshot-date 显式指定。",
            opts.items_path
        ))
    })?;

    // 基准日要等快照日期判完之后再取：快照日期缺了有 `--snapshot-date` 这条出路，
    // 先报它，调用方才知道怎么补；基准日缺了没有出路，放后面报。
    // 两者读的是同一个 `capturedAt`，但前一个可以用证据兜底，后一个不能。
    let base = run_base_date(opts.items_path)?;
    // 榜上只放**可验**的行：选择口径与证据 / 报告 / 证明同一处（`scoring::pick_top`，
    // 不变量 5）。这里以前是把全部 items 直接映射成行、只按分数排，于是没有预览的
    // 数据集也会挤进前 500——点进去七段里缺四段，页面上「你自己能验」的话对它们不成立。
    //
    // `total` 仍是全量（受影响的只有 "N/M" 里的 M），`rows` 才是可验集。
    let mut rows: Vec<Value> = crate::scoring::pick_top(&items, usize::MAX)
        .into_iter()
        .map(|d| row(d, &catalog, &tables, opts.reports_dir, base))
        .collect();
    sort_by_score_desc(&mut rows);

    if let Some(m) = summary.as_object_mut() {
        m.insert("proofCount".into(), json!(tables.proofs.len()));
        m.insert("evidenceCount".into(), json!(tables.evidence.len()));
        m.insert("explainCount".into(), json!(tables.explanations.len()));
    }
    // 产物向读者声称的「数据来源」与「调过的接口」。
    //
    // 原来这两项在下面 `json!` 里是字面量（浙江平台的名字 + 浙江平台的接口路径）。
    // 对浙江批次恰好是对的，对另一批 2,781 条就是把另一个平台数据标成浙江平台的——页面
    // 页脚也跟着说「数据来源 浙江省公共数据开放平台」。这不是笔误，是**产物谎报来源**，
    // 而 `docs/FINAL_SPEC_ZH.md` 第 5 条明确要求「页脚写实际调用的接口，来源必须与
    // 适配器真实调用一致」——同一条已经修过一次（12-05 的 hzdata），这里又漏了一处。
    //
    // 拿不到就不写（`null`）：页面显示「未标注来源」。宁可承认不知道，也不能默认成浙江。
    let origin = source_of(opts.items_path);
    // 检查项清单：把「尺子」本身也发布出去。
    //
    // 之前这些阈值只存在于 Rust 源码里，读者想问「你们凭什么说它有问题、门槛多少」
    // 只能去翻代码——而翻代码的人不会相信结论，信结论的人不会去翻代码。
    // 命中数是按这一批全量算的（不受 `--limit` 影响），所以「N/M」两数都对得上。
    let tally = crate::checks::tally(items.iter().map(|d| {
        crate::checks::Facts::with_catalog(d, catalog.get(&d.id).map(|s| s.as_str()), base)
    }));
    let checks_json: Vec<crate::checks::CheckRow> = tally
        .iter()
        .map(|(c, hits)| crate::checks::CheckRow::new(c, *hits, total))
        .collect();
    // 曲线数据：只读日志。日志坏了就让导出失败——静默当成空数组会在页面上
    // 表现成「历史被清空」，而人往往先看到图、后去查原因。
    let history_json: Vec<crate::history::Point> = match opts.history_path {
        Some(p) => {
            let points = crate::history::read_log(p)?;
            let batch = keep_only_this_batch(points, origin.0.as_deref(), p, total);
            // 提示只在这里打印，取舍结果从上面的返回值来：
            // 判了什么、为什么判，测试能直接断言，不用去 grep 终端。
            if let Some(msg) = batch.notice.as_deref() {
                crate::ui::progress(format_args!("{msg}"));
            }
            batch.kept
        }
        None => Vec::new(),
    };
    // 其它源的曲线：按源名分组，供多源对比页并排。取舍在 `group_other_sources` 里
    // 判，这里只负责读盘与打印——与上面 `history` 同一个分工：判定与打印分开，
    // 「跳过了谁、为什么」才能被测试断言（`ui::progress` 走 stdout，用例抓不到）。
    let other_logs: Vec<(String, Vec<crate::history::Point>)> = opts
        .other_history_paths
        .iter()
        .map(|p| crate::history::read_log(p).map(|pts| (p.to_string(), pts)))
        .collect::<Result<Vec<_>>>()?;
    let other = group_other_sources(&other_logs, origin.0.as_deref());
    for msg in &other.notices {
        crate::ui::progress(format_args!("{msg}"));
    }
    let out = json!({
        "format": DATA_FORMAT,
        "generatedAt": snapshot_date,
        "generatedAtFrom": snapshot_from,
        "source": origin.0,
        "api": origin.1,
        "summary": summary,
        "checks": checks_json,
        "provenance": provenance,
        "history": history_json,
        "histories": other.grouped,
        "datasets": rows.iter().take(opts.limit).collect::<Vec<_>>(),
        "total": total,
    });
    if let Some(dir) = Path::new(opts.out_path).parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(opts.out_path, serde_json::to_string(&out)?)?;

    let shards_written = match opts.shards {
        Some(n) if n > 0 => write_split(&rows, &out, opts.out_path, n)?,
        _ => 0,
    };

    Ok(ExportOutcome {
        rows: rows.len().min(opts.limit),
        total,
        proofs: tables.proofs.len(),
        evidence: tables.evidence.len(),
        explanations: tables.explanations.len(),
        shards_written,
    })
}

/// 三张旁路表：证明、证据、解释，都按 id 索引。
///
/// 它们在 `row()` 里永远结伴出现（都是「这条数据有没有旁证」的答案），
/// 拆成三个参数的话，`index_rows` 那种「只用一张」的调用方得手写两个
/// `&HashMap::new()`——而这两个空表是**声明**，不是顺手。
#[derive(Default)]
struct SideTables {
    proofs: HashMap<String, ProofEntry>,
    evidence: HashMap<String, EvidenceEntry>,
    explanations: HashMap<String, Explanation>,
}

impl SideTables {
    /// 三个路径都按「可缺省」读：缺文件、JSON 坏了、类型对不上，一律当空表。
    ///
    /// 这份宽容是既有口径，不是新决定——`audit` 跑完还没生成 proofs 是正常顺序，
    /// 缺旁证在页面上表现为「没有标记」，不该让整个导出失败。真正必填的东西
    /// （`items.jsonl`、`summary.json`）由 `export` 自己报错。
    fn load(
        proofs_path: Option<&str>,
        evidence_path: Option<&str>,
        explanations_path: Option<&str>,
    ) -> Self {
        let mut t = Self::default();
        // 证明文件是裸数组；证据与解释都在 `{"items": [...]}` 里。
        for e in read_list::<ProofEntry>(proofs_path, &[]) {
            // 空 `sha256` 的证明条目等于没有证明，不进表——`hasProof` 就是靠
            // 这张表的键集算出来的。
            if !e.sha256.is_empty() {
                t.proofs.insert(e.id.clone(), e);
            }
        }
        for e in read_list::<EvidenceEntry>(evidence_path, &["items"]) {
            t.evidence.insert(e.id.clone(), e);
        }
        for e in read_list::<Explanation>(explanations_path, &["items"]) {
            if !e.text.is_empty() {
                t.explanations.insert(e.id.clone(), e);
            }
        }
        t
    }
}

/// 读一个「数组」文件，`keys` 是取到数组要走的路径（裸数组传空）。
///
/// 任何一环不对都返回空表，理由见 `SideTables::load`。
fn read_list<T: serde::de::DeserializeOwned>(path: Option<&str>, keys: &[&str]) -> Vec<T> {
    let Some(v) = path.and_then(|p| read_json(p).ok().flatten()) else {
        return Vec::new();
    };
    let mut at = &v;
    for k in keys {
        at = &at[*k];
    }
    serde_json::from_value(at.clone()).unwrap_or_default()
}

/// 目录里的更新时间，按 id 索引。只有带 `updateTime` 的条目进来——
/// 没有时间的条目对「滞后天数」没有贡献，留一个 `None` 只会让下游多一次判空。
fn load_update_times(catalog_path: Option<&str>) -> Result<HashMap<String, String>> {
    Ok(match catalog_path {
        Some(p) => load_catalog(p)?
            .into_iter()
            .filter_map(|r| r.update_time.map(|t| (r.id, t)))
            .collect(),
        None => HashMap::new(),
    })
}

/// 问题分降序。`sort_by` 是稳定排序，同分保持原有顺序（即 `items.jsonl` 里的顺序）。
///
/// 单独抽出来是因为 `export` 和 `index_rows` 各写了一遍同样的闭包——两份排序
/// 一旦有一份被改成升序，静态页和数据库接口的顺序就会不一致，而对不上的是
/// 两万个 id，没人会逐条看。
fn sort_by_score_desc(rows: &mut [Value]) {
    rows.sort_by(|a, b| {
        b["score"]
            .as_f64()
            .unwrap_or(0.0)
            .partial_cmp(&a["score"].as_f64().unwrap_or(0.0))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
}

/// 这一批的基准日（滞后天数的「今天」），取自 `items.jsonl` 旁边的 `run.json`。
///
/// 与 [`captured_at_of`] 读的是同一个字段，但**处理方式相反**：那边缺文件返回
/// `None`、由调用方退到证据里的抓取时间；这边缺文件直接报错。原因是两者拿这个
/// 日期做的事不一样——快照日期只是页面上的标注，基准日决定每一条数据的滞后天数。
/// 拿一个错的基准日算滞后，结果是全表都错，而且看起来很正常。
fn run_base_date(items_path: &str) -> Result<crate::aggregate::Ymd> {
    let dir = Path::new(items_path).parent().unwrap_or(Path::new("."));
    crate::aggregate::base_date_of(&dir.join("run.json").to_string_lossy())
}

/// 读这次跑批的开跑时间（`audit` 写在 `items.jsonl` 旁边的 `run.json`）。
///
/// 为什么不做成必填参数：清单本来就躺在产物目录里，多一个「别忘了传」的参数
/// 就多一个忘记传的地方。文件不在返回 `None`，由调用方退到下一档来源。
fn captured_at_of(items_path: &str) -> Option<String> {
    let dir = Path::new(items_path).parent()?;
    let path = dir.join("run.json");
    let v = read_json(path.to_str()?).ok().flatten()?;
    v["capturedAt"].as_str().map(str::to_string)
}

/// 取舍的结果：留下的点 + 一句该不该说的话。
///
/// 提示文案以前直接在函数里打印，于是「排除了几条」「该不该警告」这两件事
/// 只存在于终端里——改坏 `before - kept.len()` 或把 `> 0` 写错，没有任何测试
/// 看得见。落成返回值之后，条数和文案都能断言（`ui.rs` 的规矩：结论走返回值）。
struct BatchHistory {
    kept: Vec<crate::history::Point>,
    notice: Option<String>,
}

/// 只留**属于这一批**的历史点：按源身份过滤，不按条数猜。
///
/// 起点是一个真事故：`--history` 的默认值曾是 CWD 相对的 `history/summary.json`，
/// 从仓库根导出别家批次时，浙江那一轮巡检点（`audited = 24,322`）被嵌进另一个平台的
/// `data.json`，页面上「本周已记下第一条：滞后 > 90 天 13,665 个」压在 2,781 条
/// 另一个平台数据上方。两批数字在一句话里，读者不可能知道它们不是一回事。
///
/// 第一版修法用「条数差 2 倍就拒」——那是启发式，两个平台都是几千条时什么都拦不住。
/// 根因是日志点没有**身份**：现在 `Point.platform` 记着「这条是哪个源的」，
/// 过滤就变成判定而不是猜测：
///
/// - 身份一致 → 留；
/// - 身份不同 → 丢，并说清两边各是谁；
/// - 任一侧身份未知（老日志 / 没有 run.json）→ 丢。**「不知道」不等于「同一批」**，
///   把身份不明的东西塞进这一页，等于用版面替它背书。
///
/// 过滤得到的两个东西：留下来的点，以及**要不要警告、警告说什么**。
///
/// 文案也在这里拼好，是为了能被断言：`ui::progress` 走 stdout，用例抓不到。
/// 判定和打印混在一个函数里时，「丢了几条」这个数就永远没人验——`before -
/// kept.len()` 一旦写成 `before + kept.len()`，印出来的「N 条不属于本批」
/// 会多报一倍，而它出现在页头那句「本周已记下第一条」旁边，读者会当成结论。
fn keep_only_this_batch(
    points: Vec<crate::history::Point>,
    current: Option<&str>,
    path: &str,
    total: usize,
) -> BatchHistory {
    let Some(current) = current.map(str::trim).filter(|s| !s.is_empty()) else {
        let n = points.len();
        return BatchHistory {
            kept: Vec::new(),
            notice: (n > 0).then(|| {
                format!(
                    "⚠ 警告：本批没有源标注（{path} 旁边没有 run.json 的 platform），{n} 条历史点一律不嵌进 data.json——无法证明它们属于这一批。"
                )
            }),
        };
    };
    let before = points.len();
    let kept: Vec<_> = points
        .into_iter()
        .filter(|p| p.platform.as_deref().map(str::trim) == Some(current))
        .collect();
    let dropped = before - kept.len();
    BatchHistory {
        kept,
        notice: (dropped > 0).then(|| {
            format!(
                "⚠ 警告：历史日志 {path} 里 {dropped} 条记录不属于「{current}」，已排除（本批 {total} 条）。页面上那句「本周已记下第一条」会把两批数字并排说，读者没法知道它们不是一回事。"
            )
        }),
    }
}

/// 其它源曲线的取舍结果：分好组的点 + 该说清的话。
///
/// 与 [`BatchHistory`] 同一个理由：判定与打印分开，「排除了几条」「为什么整份跳过」
/// 才能被测试断言——`ui::progress` 走 stdout，用例抓不到。
struct OtherHistories {
    grouped: std::collections::BTreeMap<String, Vec<crate::history::Point>>,
    notices: Vec<String>,
}

/// 把**其它源**的日志按源名分组。
///
/// 一份日志只记一个源（`history::append` 拒绝把两个源写进同一份日志），所以多源靠
/// 多份日志。这里把「读进来的一堆日志」收成「源名 → 那条曲线」，四条规矩：
///
/// - 读不出源名（老日志）→ 整份不嵌。「不知道是谁的」不能挂到任何一个源名下，
///   那是用版面替它背书。
/// - 与本批同源 → 整份不嵌。本批的曲线走 `history`，同一批数字不存两处：两处都在时
///   改一处忘另一处，页面上会比出一个两边都没说过的数。
/// - 日志里混进别的源的记录 → 逐条排除并报数（正常不会发生，除非手改过日志）。
/// - 同一个源给了两份日志 → 后一份覆盖前一份并说清。静默取一份等于让读者以为
///   这就是全部。
///
/// 空日志（文件还没建、或那个源还没跑过批）既不嵌也不提示：里面一个点都没有，
/// 「没有源标注」这句话在空文件上是假话。
///
/// `current` 是本批的源名，`None` = 本批自己也没标注——那时**不**把日志判成同源：
/// 「本批不知道是谁」推不出「日志是本批的」。
fn group_other_sources(
    logs: &[(String, Vec<crate::history::Point>)],
    current: Option<&str>,
) -> OtherHistories {
    let current = current.map(str::trim).filter(|s| !s.is_empty());
    let mut grouped = std::collections::BTreeMap::new();
    let mut notices = Vec::new();
    for (path, points) in logs {
        if points.is_empty() {
            continue;
        }
        let Some(platform) = crate::history::log_platform(points)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            notices.push(format!(
                "⚠ 警告：历史日志 {path} 里没有源标注，不嵌进 data.json 的 histories——无法证明它们是哪个源的。"
            ));
            continue;
        };
        if current == Some(platform) {
            notices.push(format!(
                "⚠ 警告：历史日志 {path} 记的是「{platform}」，与本批同源，已跳过——本批的曲线走 history，不重复存。"
            ));
            continue;
        }
        let before = points.len();
        let kept: Vec<_> = points
            .iter()
            .filter(|p| p.platform.as_deref().map(str::trim) == Some(platform))
            .cloned()
            .collect();
        if kept.len() != before {
            notices.push(format!(
                "⚠ 警告：历史日志 {path} 里 {} 条记录不属于「{platform}」，已排除。",
                before - kept.len()
            ));
        }
        if kept.is_empty() {
            continue;
        }
        if grouped.insert(platform.to_string(), kept).is_some() {
            notices.push(format!(
                "⚠ 警告：有两份日志都记着「{platform}」，后一份覆盖了前一份——同一个源的两份日志不该同时给。"
            ));
        }
    }
    OtherHistories { grouped, notices }
}

/// 「这批是哪来的」：`(source, api)`，两项都可能拿不到。
///
/// 只认这次跑批的 `run.json`——它是「这批怎么跑出来的」唯一记录。
/// **不许有默认值**：默认值一旦存在，换源之后没人会记得改，而产物会安静地
/// 继续声称自己是上一个平台的数据。`null` 是诚实的，浙江不是默认值。
fn source_of(items_path: &str) -> (Option<String>, Option<String>) {
    let Some(dir) = Path::new(items_path).parent() else {
        return (None, None);
    };
    let Some(v) = read_json(dir.join("run.json").to_str().unwrap_or_default())
        .ok()
        .flatten()
    else {
        return (None, None);
    };
    let text = |k: &str| {
        v.get(k)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    (text("platform"), text("api"))
}

/// 取 ISO-8601 的日期部分；形状不对就当没有。
///
/// 宁可让 `export` 报错，也不要写出 `2026-11` 这种半截日期——页面上它会被当成
/// 「抓取于 2026-11」原样显示出来，比缺字段更难发现。
fn date_part(ts: &str) -> Option<&str> {
    let head = ts.get(..10)?;
    let shaped = head.as_bytes().iter().enumerate().all(|(i, b)| match i {
        4 | 7 => *b == b'-',
        _ => b.is_ascii_digit(),
    });
    shaped.then_some(head)
}

/// 证据里出现最多的那个日期，并列取较晚的。
///
/// 证据是唯一自带时间的产物：`items.jsonl` 没有时间戳，`summary.json` 也不能加
/// （加了 `drift` 每周都会报漂移）。所以没有 `run.json` 时只能退到这一档。
///
/// 取众数而不是最大值：跑批跨零点时会有几条落在第二天，取最大值会把整批数据
/// 的日期推后一天。并列取较晚的，是为了让「一半 14 号一半 18 号」这种异常
/// 至少显示成较新的那天，而不是随机挑一个。
pub fn snapshot_date_of_evidence(evidence: &HashMap<String, EvidenceEntry>) -> Option<String> {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for e in evidence.values() {
        if let Some(d) = date_part(&e.fetched_at) {
            *counts.entry(d).or_insert(0) += 1;
        }
    }
    counts
        .into_iter()
        .max_by(|(da, ca), (db, cb)| ca.cmp(cb).then(da.cmp(db)))
        .map(|(d, _)| d.to_string())
}

/// 写 `index.json` + `shards/NN.json`，返回实际分片数。
///
/// 索引与 `data.json` 共用 `summary` / `total`，但 `datasets` 是**全量**且只含
/// `INDEX_FIELDS`；详情整行按 `shard_of` 分到各分片里。
///
/// 空分片也照写：前端按 `index.shards.count` 决定要拉哪些，缺文件会比空数组
/// 更难处理（404 vs 空列表）。
fn write_split(rows: &[Value], full: &Value, out_path: &str, shards: usize) -> Result<usize> {
    let dir = Path::new(out_path)
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let shard_dir = dir.join("shards");
    fs::create_dir_all(&shard_dir)?;

    let mut buckets: Vec<Vec<Value>> = vec![Vec::new(); shards];
    let mut index_rows_out: Vec<Value> = Vec::with_capacity(rows.len());

    for v in rows {
        let id = v["id"].as_str().unwrap_or_default();
        let n = shard_of(id, shards);
        index_rows_out.push(light_row(v, Some(n)));
        buckets[n].push(v.clone());
    }

    for (n, bucket) in buckets.iter().enumerate() {
        let file = shard_dir.join(format!("{n:02}.json"));
        let body = json!({ "shard": n, "datasets": bucket });
        fs::write(file, serde_json::to_string(&body)?)?;
    }

    let index = json!({
        // 索引是同一份行契约的分层版：版本号跟着 data.json 走，不另立一个。
        "format": full["format"],
        "generatedAt": full["generatedAt"],
        "generatedAtFrom": full["generatedAtFrom"],
        "source": full["source"],
        "api": full["api"],
        "summary": full["summary"],
        "checks": full["checks"],
        "history": full["history"],
        "histories": full["histories"],
        "total": full["total"],
        "shards": { "count": shards, "dir": "shards" },
        "datasets": index_rows_out,
    });
    fs::write(dir.join("index.json"), serde_json::to_string(&index)?)?;
    Ok(shards)
}

/// 把整行压成列表页要用的轻量行。
///
/// `hasProof` / `shard` 是派生字段：前者来自 `proof` 是否存在（列表上有个
/// 「已证」标记），后者是分片号。两者都进索引，前端就不必自己推导。
fn light_row(v: &Value, shard: Option<usize>) -> Value {
    let mut obj = serde_json::Map::with_capacity(INDEX_FIELDS.len() + 2);
    for k in INDEX_FIELDS {
        obj.insert(k.to_string(), v[k].clone());
    }
    obj.insert("hasProof".into(), json!(!v["proof"].is_null()));
    if let Some(n) = shard {
        obj.insert("shard".into(), json!(n));
    }
    Value::Object(obj)
}

/// 供 `assay ingest` 复用：算出与 `index.json` 单行同形的行（不带 `shard`）。
///
/// 为什么不另写一份：字段分类（`scoring::classify`）、评分（`scoring::score`）、
/// 停更判定（`checks::is_stopped_cycle`）、部门取末段这些规则一旦在「导出静态文件」和
/// 「写数据库」两处各写一遍，迟早分叉——而分叉后表现是前端和接口对同一条数据
/// 给出不同分数，最难查。所以这里直接走 `row()` + `light_row()`。
///
/// 返回顺序与 `export` 一致（问题分降序），调用方不必再排。
pub fn index_rows(
    items_path: &str,
    catalog_path: Option<&str>,
    proofs_path: Option<&str>,
) -> Result<Vec<Value>> {
    let items = crate::audit::read_items(items_path)?;

    // 这里刻意只读证明：`index.json` 的字段白名单里没有 `evidence` / `explain`，
    // 读进来也会被 `light_row` 丢掉，白付一次反序列化。
    let tables = SideTables::load(proofs_path, None, None);
    let catalog = load_update_times(catalog_path)?;
    let base = run_base_date(items_path)?;

    let mut rows: Vec<Value> = crate::scoring::pick_top(&items, usize::MAX)
        .into_iter()
        .map(|d| light_row(&row(d, &catalog, &tables, None, base), None))
        .collect();
    sort_by_score_desc(&mut rows);
    Ok(rows)
}

fn row(
    d: &Dataset,
    catalog: &HashMap<String, String>,
    tables: &SideTables,
    reports_dir: Option<&str>,
    base: crate::aggregate::Ymd,
) -> Value {
    let update_time = catalog.get(&d.id).cloned();
    let facts = crate::checks::Facts::with_catalog(d, update_time.as_deref(), base);
    let lag = facts.lag_days();
    let overdue = facts.overdue();
    let report = reports_dir
        .map(|dir| {
            Path::new(dir)
                .join(format!("{}.md", safe_id(&d.id)))
                .is_file()
        })
        .unwrap_or(false);
    let cycle = d.cycle_str();
    // 停更判定只有 `checks::is_stopped_cycle` 一处。前端不再自己判，
    // 直接读这个字段——两套尺子必然有一天给出两个数。
    let stopped = crate::checks::is_stopped_cycle(&cycle);
    json!({
        "id": d.id,
        "name": d.name,
        "dept": d.dept.as_deref().unwrap_or("").rsplit('/').next().unwrap_or(""),
        "openType": d.open_type,
        "updateCycle": d.update_cycle,
        "updateDetail": d.update_cycle_detail,
        "updateTime": update_time,
        "lagDays": lag,
        "overdue": overdue,
        "stopped": stopped,
        "declaredCols": d.declared_cols,
        // 「声明这一列从哪来」必须跟着行走：详情页要据此判断这次对照是不是
        // 重言式（声明与实际同源时，schema 三条规则的 0 命中不算结论）。
        // 旧产物没有这个字段，前端就不显示徽标——不猜。
        "declaredSource": d.declared_source,
        "sampleCols": d.sample_cols,
        "sampleRows": d.sample_rows,
        "emptyRate": d.empty_rate,
        "allEmptyCols": d.all_empty_cols,
        "missingFields": d.missing_fields,
        "extraFields": d.extra_fields,
        "schemaKind": crate::scoring::classify(d).as_str(),
        "descLen": d.desc_len,
        "hasPreview": d.has_preview,
        "score": crate::scoring::score(d),
        "proof": tables.proofs.get(&d.id),
        "evidence": tables.evidence.get(&d.id).map(slim_evidence),
        "explain": tables.explanations.get(&d.id),
        "report": report,
    })
}

/// `data.json` 里每条证据只带页面读的与复核要的字段。
///
/// `evidence.json` 是完整档案：这一条怎么抓的（方法 / 地址 / 请求体）、脱敏报告、
/// 同字节标记都在那里。首屏数据重抄一份请求体，500 行就多出约 250 KB 原文、
/// 60 KB 传输体积——详情页要看「从哪来」，读证据文件本身。
///
/// `id` / `name` / `sha256` / `sealRanges` 不能删：`verify-evidence` 把这一行反序列化回
/// `EvidenceEntry` 再逐份重算哈希，缺了 `id`/`name` 整条会被默默滤掉——门禁会变成
/// 「0 / 0 份一致」的假绿。
fn slim_evidence(e: &EvidenceEntry) -> Value {
    json!({
        "id": e.id,
        "name": e.name,
        "sha256": e.sha256,
        "fetchedAt": e.fetched_at,
        "detailBytes": e.detail_bytes,
        "previewBytes": e.preview_bytes,
        "files": &e.files,
        "sealAlgo": &e.seal_algo,
        "sealRanges": &e.seal_ranges,
    })
}

fn read_json(path: &str) -> Result<Option<Value>> {
    if !Path::new(path).exists() {
        return Ok(None);
    }
    Ok(Some(serde_json::from_slice(&fs::read(path)?)?))
}

/// 读批次的确权卡与合规自查表。
///
/// 三态，与旁路表的宽容口径一致：路径没给 → `None`（老调用方）；文件不在 →
/// `None`（`check` 没跑到那一步是正常顺序）；文件在但读不动 → 报错。
/// 最后一档刻意不吞：清单坏了在页面上表现成「这批没有清单」，读者会以为
/// 是这批数据缺，而不是产物坏了。
fn read_provenance(path: &str) -> Result<Option<crate::provenance::Provenance>> {
    if !Path::new(path).exists() {
        return Ok(None);
    }
    let bytes = fs::read(path)?;
    Ok(Some(serde_json::from_slice(&bytes).map_err(|e| {
        Error::Other(format!("{path} 不是可用的 provenance.json：{e}"))
    })?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Dataset;
    use std::collections::HashSet;

    /// export / index_rows 现在必须有基准日：滞后天数 = 基准日 − 更新时间。
    /// 夹具统一写一份，漏一条就红得莫名其妙。
    fn write_base_date(dir: &std::path::Path) {
        fs::write(
            dir.join("run.json"),
            r#"{"capturedAt":"2026-11-14T00:00:00+08:00"}"#,
        )
        .unwrap();
    }

    fn ids(n: usize) -> Vec<String> {
        // 前缀高度相似，模拟平台 base64 id 的形状
        (0..n).map(|i| format!("Y2F0YWxvZ0lk{i:08}==")).collect()
    }

    /// 确权卡与合规表是**批次级**产物：`check` 写了就整份嵌进 `data.json`，
    /// 没有就写 `null`——导出常跑在 `check` 之前，缺这一档不该让导出失败。
    /// 内容原样透传：前端一个字不重写，措辞只在 `provenance.rs` 一处。
    #[test]
    fn provenance_is_embedded_as_is_and_null_when_absent() {
        let dir = crate::testtmp::TmpDir::new("provenance");
        let items_path = dir.join("items.jsonl");
        let d = Dataset {
            id: "id/a".to_string(),
            name: "甲".to_string(),
            has_preview: 1,
            ..Default::default()
        };
        fs::write(
            &items_path,
            format!("{}\n", serde_json::to_string(&d).unwrap()),
        )
        .unwrap();
        let summary_path = dir.join("summary.json");
        fs::write(&summary_path, r#"{"audited":1}"#).unwrap();
        write_base_date(&dir);

        let prov_path = dir.join("provenance.json");
        fs::write(
            &prov_path,
            r#"{"rights":{"id":"rights-precheck","title":"确权预检卡","disclaimer":"不构成结论",
                "items":[{"id":"r1","title":"是否标注来源","fact":"机器查到：有","hint":"提示",
                "state":"checked","basis":"无（纯事实项）"}]},
               "compliance":{"id":"compliance-selfcheck","title":"合规自查表","disclaimer":"不构成结论",
                "items":[{"id":"c1","title":"是否有防篡改封条","fact":"机器查到：有","hint":"提示",
                "state":"manual","basis":"A"}]}}"#,
        )
        .unwrap();

        let out_path = dir.join("data.json");
        export(&ExportOptions {
            items_path: items_path.to_str().unwrap(),
            summary_path: summary_path.to_str().unwrap(),
            proofs_path: None,
            catalog_path: None,
            evidence_path: None,
            explanations_path: None,
            provenance_path: Some(prov_path.to_str().unwrap()),
            reports_dir: None,
            out_path: out_path.to_str().unwrap(),
            limit: 5,
            snapshot_date: None,
            history_path: None,
            other_history_paths: &[],
            shards: None,
        })
        .unwrap();

        let data: Value = serde_json::from_slice(&fs::read(&out_path).unwrap()).unwrap();
        assert_eq!(
            data["provenance"]["rights"]["items"][0]["title"],
            "是否标注来源"
        );
        assert_eq!(
            data["provenance"]["compliance"]["items"][0]["state"], "manual",
            "状态要逐字透传：前端按它画三种标"
        );
        assert_eq!(
            data["provenance"]["rights"]["disclaimer"], "不构成结论",
            "免责声明是清单第一行，不许前端改写"
        );

        // 缺这一档（老批次，或 `check` 还没跑到）：null，既不报错也不给空对象。
        fs::remove_file(&prov_path).unwrap();
        export(&ExportOptions {
            items_path: items_path.to_str().unwrap(),
            summary_path: summary_path.to_str().unwrap(),
            proofs_path: None,
            catalog_path: None,
            evidence_path: None,
            explanations_path: None,
            provenance_path: Some(prov_path.to_str().unwrap()),
            reports_dir: None,
            out_path: out_path.to_str().unwrap(),
            limit: 5,
            snapshot_date: None,
            history_path: None,
            other_history_paths: &[],
            shards: None,
        })
        .unwrap();
        let data: Value = serde_json::from_slice(&fs::read(&out_path).unwrap()).unwrap();
        assert!(
            data["provenance"].is_null(),
            "缺清单要写 null，不能省键、也不能给空对象：{}",
            data["provenance"]
        );
    }

    /// 「声明从哪来」必须跟着行走到页面上：详情页据此判断这次对照是不是重言式。
    /// 丢了这个字段，页面就只能沉默——而沉默会被读成「字段全对」。
    #[test]
    fn row_carries_declared_source() {
        let mut d = Dataset {
            id: "x".to_string(),
            name: "样例".to_string(),
            declared_cols: 2,
            sample_cols: 2,
            ..Default::default()
        };
        let tables = SideTables::default();
        // 基准日不影响 `declaredSource`：这里只验「来源有没有原样带走」。
        const BASE: crate::aggregate::Ymd = (2026, 11, 14);
        let v = row(&d, &HashMap::new(), &tables, None, BASE);
        assert!(
            v["declaredSource"].is_null(),
            "没记录来源时是 null，前端据此不显示徽标：{v}"
        );
        d.declared_source = Some("sample-header".to_string());
        let v = row(&d, &HashMap::new(), &tables, None, BASE);
        assert_eq!(
            v["declaredSource"], "sample-header",
            "来源必须原样进 data.json，别在导出时丢掉"
        );
    }

    #[test]
    fn shard_of_is_deterministic_and_in_range() {
        for id in ids(500) {
            let a = shard_of(&id, 24);
            let b = shard_of(&id, 24);
            assert_eq!(a, b, "同一 id 两次结果必须一致");
            assert!(a < 24, "分片号越界：{a}");
        }
        assert_eq!(shard_of("anything", 1), 0, "只有一片时必须是 0");
    }

    #[test]
    fn shard_distribution_is_not_skewed() {
        // 便宜的哈希（长度、首字符）会让 base64 前缀相似的 id 全挤在一片
        let shards = 24;
        let mut counts = vec![0usize; shards];
        let sample = ids(20_000);
        for id in &sample {
            counts[shard_of(id, shards)] += 1;
        }
        let min = *counts.iter().min().unwrap();
        let max = *counts.iter().max().unwrap();
        let avg = sample.len() / shards;
        assert!(min > 0, "有分片是空的：{counts:?}");
        assert!(
            max < avg * 2,
            "分布倾斜：max={max} avg={avg} counts={counts:?}"
        );
    }

    /// `sort_by_score_desc` 的 doc 说「同分保持原有顺序」——这句话要能被测试证伪。
    ///
    /// 顺带钉住另一件没写在类型里的事：缺 `score` 键的行按 0 分算、排在最后，
    /// 而不是 panic 或被当成 `NaN` 排到任意位置。`unwrap_or(0.0)` 是唯一实现，
    /// 但它没有任何类型层面的保证。
    #[test]
    fn sort_is_descending_and_keeps_ties_in_input_order() {
        let rows_of = |pairs: &[(&str, Option<f64>)]| -> Vec<Value> {
            pairs
                .iter()
                .map(|(id, score)| match score {
                    Some(s) => serde_json::json!({ "id": id, "score": s }),
                    None => serde_json::json!({ "id": id }),
                })
                .collect()
        };

        let mut rows = rows_of(&[
            ("x", Some(2.0)),
            ("a", Some(1.0)),
            ("b", Some(2.0)),
            ("c", Some(1.0)),
            ("no-score", None),
        ]);
        sort_by_score_desc(&mut rows);
        let got: Vec<&str> = rows.iter().map(|r| r["id"].as_str().unwrap()).collect();
        assert_eq!(
            got,
            vec!["x", "b", "a", "c", "no-score"],
            "降序或同分顺序不对：{got:?}"
        );
    }

    #[test]
    fn split_writes_every_row_exactly_once() {
        let dir = crate::testtmp::TmpDir::new("split");

        let items_path = dir.join("items.jsonl");
        let mut body = String::new();
        let n = 37;
        for i in 0..n {
            let d = Dataset {
                id: format!("id/{i}"),
                name: format!("数据集 {i}"),
                dept: Some("某部门/子部门".into()),
                declared_cols: 7,
                sample_cols: if i % 3 == 0 { 9 } else { 7 },
                empty_rate: (i as f64) / 100.0,
                has_preview: 1,
                ..Default::default()
            };
            body.push_str(&serde_json::to_string(&d).unwrap());
            body.push('\n');
        }
        fs::write(&items_path, body).unwrap();
        let summary_path = dir.join("summary.json");
        fs::write(&summary_path, r#"{"audited":37}"#).unwrap();
        // 跑批清单：`generatedAt` 从这读，不写死
        fs::write(
            dir.join("run.json"),
            r#"{"capturedAt":"2027-03-05T09:12:00+08:00"}"#,
        )
        .unwrap();

        let out_path = dir.join("data.json");
        let o = export(&ExportOptions {
            items_path: items_path.to_str().unwrap(),
            summary_path: summary_path.to_str().unwrap(),
            proofs_path: None,
            catalog_path: None,
            evidence_path: None,
            explanations_path: None,
            provenance_path: None,
            reports_dir: None,
            out_path: out_path.to_str().unwrap(),
            // limit 故意小于总数：索引与分片必须是全量，不受它影响
            limit: 5,
            snapshot_date: None,
            history_path: None,
            other_history_paths: &[],
            shards: Some(4),
        })
        .unwrap();

        assert_eq!(o.total, n);
        assert_eq!(o.rows, 5, "data.json 仍受 limit 约束");
        assert_eq!(o.shards_written, 4);

        let data: Value = serde_json::from_slice(&fs::read(&out_path).unwrap()).unwrap();
        assert_eq!(
            data["generatedAt"], "2027-03-05",
            "generatedAt 必须来自 run.json，不是写死的常量"
        );
        assert_eq!(data["generatedAtFrom"], "run.json", "来源也要落盘");
        assert_eq!(
            data["format"],
            json!(crate::export::DATA_FORMAT),
            "data.json 必须带格式号：它是内核与前端之间的契约，没有版本号就拒不了过新的数据"
        );
        let index: Value =
            serde_json::from_slice(&fs::read(dir.join("index.json")).unwrap()).unwrap();
        assert_eq!(
            index["generatedAt"], data["generatedAt"],
            "index.json 与 data.json 的日期必须一致，否则分层后两页各说各话"
        );
        assert_eq!(
            index["format"], data["format"],
            "索引与 data.json 必须是同一份格式：前端按索引决定怎么读分片"
        );
        let rows = index["datasets"].as_array().unwrap();
        assert_eq!(rows.len(), n, "索引必须是全量");
        assert_eq!(index["shards"]["count"], 4);

        // 索引里每行都必须有分片号，且索引本身不含重字段
        for r in rows {
            assert!(r["shard"].is_u64(), "索引行缺 shard：{r}");
            assert!(r["hasProof"].is_boolean());
            for heavy in [
                "proof",
                "evidence",
                "explain",
                "sampleRows",
                "missingFields",
            ] {
                assert!(r.get(heavy).is_none(), "索引不该带重字段 {heavy}");
            }
        }

        // 分片合并起来必须正好等于索引里的 id 集合，不多不少
        let index_ids: HashSet<&str> = rows.iter().map(|r| r["id"].as_str().unwrap()).collect();
        let mut shard_ids: HashSet<String> = HashSet::new();
        for s in 0..4 {
            let p = dir.join("shards").join(format!("{s:02}.json"));
            let v: Value = serde_json::from_slice(&fs::read(&p).unwrap()).unwrap();
            assert_eq!(v["shard"], s);
            for r in v["datasets"].as_array().unwrap() {
                let id = r["id"].as_str().unwrap().to_string();
                assert!(shard_ids.insert(id.clone()), "id 重复：{id}");
                // 分片里的行必须与索引记的分片号一致
                let row = rows.iter().find(|x| x["id"] == r["id"]).unwrap();
                assert_eq!(row["shard"].as_u64().unwrap() as usize, s, "分片号不一致");
            }
        }
        assert_eq!(shard_ids.len(), n, "分片总量与索引不符");
        assert!(
            index_ids.iter().all(|i| shard_ids.contains(*i)),
            "分片丢了索引里的某些 id"
        );
    }

    /// 产物里的「数据来源」和「调过的接口」只能来自这次跑批的 `run.json`。
    ///
    /// 这两项原来是字面量（浙江平台名 + 浙江平台接口路径）。对浙江批次碰巧是对的，
    /// 对另一批 2,781 条就是**产物谎报来源**，而且会一路走到页脚：「数据来源
    /// 浙江省公共数据开放平台」。规格（`FINAL_SPEC_ZH` 第 5 条）要求页脚写
    /// 实际调用的接口——这条已经修过一次（hzdata），`data.json` 这一处一直漏着。
    ///
    /// 两个方向都要验：认得出的照抄，认不出的**不许补默认值**。
    #[test]
    fn source_comes_from_run_json_and_never_defaults_to_zhejiang() {
        let dir = crate::testtmp::TmpDir::new("export-origin");
        let items_path = dir.join("items.jsonl");
        let d = Dataset {
            id: "hz/1".to_string(),
            name: "别家样例".to_string(),
            ..Default::default()
        };
        fs::write(&items_path, serde_json::to_string(&d).unwrap() + "\n").unwrap();
        // 基准日取自 `items.jsonl` 旁边的 `run.json`（不变量 4）：缺了就不算滞后。
        fs::write(
            dir.join("run.json"),
            r#"{"schema":"assay-run/v1","platform":"测试平台","capturedAt":"2026-11-14T00:00:00+08:00"}"#,
        )
        .unwrap();
        let summary_path = dir.join("summary.json");
        fs::write(&summary_path, r#"{"audited":1}"#).unwrap();
        let out_path = dir.join("data.json");

        let run = |out: &Path| {
            export(&ExportOptions {
                items_path: items_path.to_str().unwrap(),
                summary_path: summary_path.to_str().unwrap(),
                proofs_path: None,
                catalog_path: None,
                evidence_path: None,
                explanations_path: None,
                provenance_path: None,
                reports_dir: None,
                out_path: out.to_str().unwrap(),
                limit: 5,
                snapshot_date: Some("2026-12-05"),
                history_path: None,
                other_history_paths: &[],
                shards: None,
            })
            .unwrap();
            let v: Value = serde_json::from_slice(&fs::read(out).unwrap()).unwrap();
            (v["source"].clone(), v["api"].clone())
        };

        // ① 跑批清单说是另一个平台 → 产物必须说另一个平台，接口路径也一样。
        fs::write(
            dir.join("run.json"),
            r#"{"capturedAt":"2026-12-05T20:14:38+08:00",
                "platform":"赛事受限开放数据（hzdata）",
                "api":"/hz/{catalog,detail,preview}"}"#,
        )
        .unwrap();
        let (source, api) = run(&out_path);
        assert_eq!(
            source,
            json!("赛事受限开放数据（hzdata）"),
            "来源必须照抄 run.json"
        );
        assert_eq!(api, json!("/hz/{catalog,detail,preview}"), "接口路径同理");

        // ② 没有 run.json（老产物 / 手搓 items）→ 导出直接拒：基准日缺了，
        //    「滞后多少天」整列都无从算起，而滞后又决定问题分与排序。
        //    以前这里能过、只是来源写成 null；换口径之后「猜一个基准日」比「不导出」更糟。
        fs::remove_file(dir.join("run.json")).unwrap();
        let err = export(&ExportOptions {
            items_path: items_path.to_str().unwrap(),
            summary_path: summary_path.to_str().unwrap(),
            proofs_path: None,
            catalog_path: None,
            evidence_path: None,
            explanations_path: None,
            provenance_path: None,
            reports_dir: None,
            out_path: out_path.to_str().unwrap(),
            limit: 5,
            snapshot_date: Some("2026-12-05"),
            history_path: None,
            other_history_paths: &[],
            shards: None,
        })
        .unwrap_err();
        assert!(
            format!("{err}").contains("run.json"),
            "缺基准日要明说缺的是 run.json，不能退回一个猜的日期：{err}"
        );
    }

    /// 一块历史点的构造：只关心「它说的源是谁」。
    fn hist_point(platform: Option<&str>) -> crate::history::Point {
        crate::history::Point {
            date: "2026-11-14".into(),
            platform: platform.map(str::to_string),
            audited: 1,
            with_preview: 0,
            lag_over90: 0,
            mismatch: 0,
            all_empty: 0,
            stopped: 0,
            empty_over30: 0,
        }
    }

    /// 警告里的条数就是真丢掉的条数。
    ///
    /// `before - kept.len()` 写成 `+` 时会印出「5 条不属于本批」而实际只有 1 条；
    /// 全留下时又不该开口。这两种都在 stdout 上，用例抓不到打印，所以判定与文案
    /// 拆到 `keep_only_this_batch`，这里断言的是它的返回值。
    #[test]
    fn the_dropped_count_in_the_warning_is_what_was_actually_dropped() {
        let points = vec![
            hist_point(Some("杭州")),
            hist_point(Some("杭州")),
            hist_point(Some("浙江")),
        ];
        let k = keep_only_this_batch(points, Some("杭州"), "history.json", 5);
        assert_eq!(k.kept.len(), 2);
        let w = k.notice.expect("丢了一条就该说话");
        assert!(w.contains("1 条记录不属于「杭州」"), "{w}");
        assert!(w.contains("本批 5 条"), "要交代这一批有多大：{w}");

        // 一条都没丢：不许开口。`>` 写成 `>=` / `==` / `<` 都会在这里翻车。
        let points = vec![hist_point(Some("杭州"))];
        let k = keep_only_this_batch(points, Some("杭州"), "history.json", 1);
        assert_eq!(k.kept.len(), 1);
        assert_eq!(k.notice, None, "全都属于本批时不该有警告");
    }

    /// 源身份未知：一条都不留，且说清原因；日志本来就是空的就别说话。
    #[test]
    fn an_unknown_batch_embeds_nothing_and_says_so() {
        let points = vec![hist_point(Some("浙江")), hist_point(None)];
        let k = keep_only_this_batch(points, None, "history.json", 5);
        assert!(k.kept.is_empty(), "不知道属于哪一批就一条都不嵌");
        let w = k.notice.expect("要说清为什么嵌不进去");
        assert!(w.contains("没有源标注"), "{w}");
        assert!(w.contains("2 条历史点"), "要报出被挡下的条数：{w}");

        let k = keep_only_this_batch(Vec::new(), None, "history.json", 5);
        assert!(k.kept.is_empty());
        assert_eq!(k.notice, None, "空日志没有可挡的东西，不用刷屏");
    }

    /// 历史日志串批要拦下来。
    ///
    /// 素材照抄真实误用：从仓库根导出别家批次，`--history` 默认值指向浙江的
    /// `history/summary.json`（最后一轮 24,322 条），于是 `data.json` 里嵌进一条
    /// 浙江的巡检点，页面上「本周已记下第一条：滞后 > 90 天 13,665 个」压在
    /// 2,781 条另一个平台数据上方。两批数字在同一句话里，读者不可能知道它们不是一回事。
    #[test]
    fn history_from_another_batch_is_not_embedded() {
        let dir = crate::testtmp::TmpDir::new("export-history-batch");
        let items_path = dir.join("items.jsonl");
        let mut body = String::new();
        for i in 0..5 {
            let d = Dataset {
                id: format!("id/{i}"),
                name: format!("数据集 {i}"),
                ..Default::default()
            };
            body.push_str(&serde_json::to_string(&d).unwrap());
            body.push('\n');
        }
        fs::write(&items_path, body).unwrap();
        let summary_path = dir.join("summary.json");
        fs::write(&summary_path, r#"{"audited":5}"#).unwrap();
        // 这一批的源身份（`source_of` 只认 run.json）。
        fs::write(
            dir.join("run.json"),
            r#"{"capturedAt":"2026-12-05T20:14:38+08:00",
                "platform":"赛事受限开放数据（hzdata）"}"#,
        )
        .unwrap();
        let log = dir.join("history.json");
        let point = |audited: u64, platform: &str| {
            json!({
                "date": "2026-11-14", "audited": audited, "withPreview": 0,
                "lagOver90": 0, "mismatch": 0, "allEmpty": 0, "stopped": 0,
                "emptyOver30": 0, "platform": platform
            })
        };
        let run = |log_path: &str| {
            let out_path = dir.join("data.json");
            export(&ExportOptions {
                items_path: items_path.to_str().unwrap(),
                summary_path: summary_path.to_str().unwrap(),
                proofs_path: None,
                catalog_path: None,
                evidence_path: None,
                explanations_path: None,
                provenance_path: None,
                reports_dir: None,
                out_path: out_path.to_str().unwrap(),
                limit: 5,
                snapshot_date: Some("2026-12-05"),
                history_path: Some(log_path),
                other_history_paths: &[],
                shards: None,
            })
            .unwrap();
            let v: Value = serde_json::from_slice(&fs::read(&out_path).unwrap()).unwrap();
            v["history"].as_array().unwrap().len()
        };

        // ① 日志标的是浙江，本批是另一个平台 → 不嵌。
        fs::write(
            &log,
            serde_json::to_string(&vec![point(24322, "浙江省公共数据开放平台")]).unwrap(),
        )
        .unwrap();
        assert_eq!(
            run(log.to_str().unwrap()),
            0,
            "另一个源的历史不许嵌进这批的 data.json"
        );

        // ② 同一源（条数差 8 倍也照嵌：身份一致就不是串批，涨跌是真实变化）。
        fs::write(
            &log,
            serde_json::to_string(&vec![point(24322, "赛事受限开放数据（hzdata）")]).unwrap(),
        )
        .unwrap();
        assert_eq!(
            run(log.to_str().unwrap()),
            1,
            "同一源的历史要照嵌，不许拿条数当身份"
        );

        // ③ 身份未知的老日志 → 也不嵌：不知道不等于同一批。
        fs::write(
            &log,
            serde_json::to_string(&vec![json!({
                "date": "2026-11-14", "audited": 5, "withPreview": 0,
                "lagOver90": 0, "mismatch": 0, "allEmpty": 0, "stopped": 0,
                "emptyOver30": 0
            })])
            .unwrap(),
        )
        .unwrap();
        assert_eq!(
            run(log.to_str().unwrap()),
            0,
            "没有源标注的历史点不许嵌：无法证明它属于这一批"
        );
    }

    /// 取舍结果要能从返回值看出来：留下几条、排除了几条、什么情况下不吭声。
    ///
    /// 这段文案以前只打印到终端，「排除了 1 条」与「排除了 3 条」在测试眼里
    /// 一模一样——现在条数进返回值，改坏减法或比较符当场红。
    #[test]
    fn batch_history_reports_what_it_dropped() {
        let p = |platform: Option<&str>| {
            crate::history::Point::from_summary(
                "2026-11-14",
                &json!({
                    "audited": 5, "withPreview": 5, "lagOver90Days": 0,
                    "schemaMismatch": 0, "allEmptyColumnDatasets": 0,
                    "stoppedUpdate": 0, "emptyRateOver30": 0
                }),
                platform,
            )
            .expect("字段齐全")
        };
        let hz = "赛事受限开放数据（hzdata）";

        // 同源照留，别源排掉，并在提示里说清排掉几条。
        let batch = keep_only_this_batch(
            vec![p(Some(hz)), p(Some("浙江省公共数据开放平台")), p(Some(hz))],
            Some(hz),
            "history.json",
            2781,
        );
        assert_eq!(batch.kept.len(), 2);
        let notice = batch.notice.expect("排掉了一条就必须说");
        assert!(notice.contains("1 条记录不属于"), "{notice}");
        assert!(notice.contains("本批 2781 条"), "{notice}");

        // 全是同源 → 没什么可说的。
        let batch = keep_only_this_batch(vec![p(Some(hz))], Some(hz), "history.json", 1);
        assert_eq!(batch.kept.len(), 1);
        assert!(
            batch.notice.is_none(),
            "一条都没排掉就不该吭声：{:?}",
            batch.notice
        );

        // 本批没有源身份（None 或全空白）→ 一条都不嵌，并说明几条被挡在外面。
        for unknown in [None, Some("   ")] {
            let batch =
                keep_only_this_batch(vec![p(Some(hz)), p(None)], unknown, "history.json", 1);
            assert!(batch.kept.is_empty(), "身份未知时不许嵌任何历史点");
            let notice = batch.notice.expect("挡下了点就必须说");
            assert!(notice.contains("2 条历史点一律不嵌"), "{notice}");
        }

        // 没有点、也没有身份 → 连提示都不必有。
        let batch = keep_only_this_batch(Vec::new(), None, "history.json", 0);
        assert!(batch.kept.is_empty());
        assert!(batch.notice.is_none(), "空日志不该报警");
    }

    #[test]
    fn index_rows_matches_index_json_rows() {
        // ingest 写库的字段必须与 index.json 逐字段同形。两者都从 `row()` 派生，
        // 但只要有人改了 INDEX_FIELDS 却忘了另一边，这里立刻红——这正是
        // 「字段分类只有一处实现」在跨产物上的落点。
        let dir = crate::testtmp::TmpDir::new("index-rows");
        write_base_date(&dir);

        let items_path = dir.join("items.jsonl");
        let mut body = String::new();
        for i in 0..5 {
            let d = Dataset {
                id: format!("id/{i}"),
                name: format!("数据集 {i}"),
                dept: Some("省交通运输厅/子处".into()),
                declared_cols: 7,
                sample_cols: if i % 2 == 0 { 7 } else { 9 },
                empty_rate: (i as f64) / 10.0,
                has_preview: 1,
                update_cycle: Some(serde_json::json!(30)),
                ..Default::default()
            };
            body.push_str(&serde_json::to_string(&d).unwrap());
            body.push('\n');
        }
        fs::write(&items_path, body).unwrap();

        let summary_path = dir.join("summary.json");
        fs::write(&summary_path, r#"{"audited":5}"#).unwrap();
        let out_path = dir.join("data.json");
        export(&ExportOptions {
            items_path: items_path.to_str().unwrap(),
            summary_path: summary_path.to_str().unwrap(),
            proofs_path: None,
            catalog_path: None,
            evidence_path: None,
            explanations_path: None,
            provenance_path: None,
            reports_dir: None,
            out_path: out_path.to_str().unwrap(),
            limit: 5,
            snapshot_date: Some("2026-01-02"),
            history_path: None,
            other_history_paths: &[],
            shards: Some(2),
        })
        .unwrap();

        let index: Value =
            serde_json::from_slice(&fs::read(dir.join("index.json")).unwrap()).unwrap();
        let exported: std::collections::HashMap<String, Value> = index["datasets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| (r["id"].as_str().unwrap().to_string(), r.clone()))
            .collect();

        let rows = index_rows(items_path.to_str().unwrap(), None, None).unwrap();
        assert_eq!(rows.len(), 5);
        for r in &rows {
            let id = r["id"].as_str().unwrap();
            let want = exported
                .get(id)
                .unwrap_or_else(|| panic!("导出侧没有 {id}"));
            assert!(
                r.get("shard").is_none(),
                "ingest 行不该带分片号，那是静态分片专用的"
            );
            for k in INDEX_FIELDS.iter().chain(["hasProof"].iter()) {
                assert_eq!(&r[*k], &want[*k], "字段 {k} 两侧不一致（id={id}）");
            }
        }

        // 顺序也必须一致，否则「榜单前 N」在接口与静态站会不同
        assert_eq!(rows[0]["id"], index["datasets"][0]["id"]);
    }

    /// 目录里的 `updateTime` 必须真的走到行里。
    ///
    /// 这条测试的由来是一个**存活的变异体**：把 `load_update_times` 改成
    /// 返回空表，全部测试照样绿。而它丢掉的是 `updateTime` / `lagDays` /
    /// `overdue` 三个字段——页面上「逾期 4,120 天」会安静地变成「—」，
    /// 榜单顺序一分不变，也没有任何地方会报错。这类「安静的错」正是变异测试
    /// 要抓的东西。
    ///
    /// 走的是完整 `export()` 而不是 `index_rows()`：`updateTime` 与 `overdue`
    /// 都**不在** `INDEX_FIELDS` 白名单里（列表页只留 `lagDays`），索引那条路
    /// 验证不到它们。
    #[test]
    fn catalog_update_time_reaches_the_row() {
        let dir = crate::testtmp::TmpDir::new("catalog-time");

        let items_path = dir.join("items.jsonl");
        let d = Dataset {
            id: "with-time".into(),
            name: "有目录时间的数据集".into(),
            update_cycle: Some(serde_json::json!(30)),
            has_preview: 1,
            ..Default::default()
        };
        fs::write(
            &items_path,
            format!("{}\n", serde_json::to_string(&d).unwrap()),
        )
        .unwrap();

        let summary_path = dir.join("summary.json");
        fs::write(&summary_path, r#"{"audited":1}"#).unwrap();

        // 基准日必须显式给，不能靠常量补齐。
        write_base_date(&dir);

        // 第二条没有 `updateTime`：它不该被塞进表里，也不该把整张表读崩。
        let catalog_path = dir.join("catalog_snapshot.json");
        let stamp = "2019-03-04 00:00:00";
        fs::write(
            &catalog_path,
            serde_json::to_string(&serde_json::json!([
                { "id": "with-time", "updateTime": stamp },
                { "id": "no-time" },
            ]))
            .unwrap(),
        )
        .unwrap();

        let out_path = dir.join("data.json");
        export(&ExportOptions {
            items_path: items_path.to_str().unwrap(),
            summary_path: summary_path.to_str().unwrap(),
            proofs_path: None,
            catalog_path: Some(catalog_path.to_str().unwrap()),
            evidence_path: None,
            explanations_path: None,
            provenance_path: None,
            reports_dir: None,
            out_path: out_path.to_str().unwrap(),
            limit: 10,
            snapshot_date: Some("2026-01-02"),
            history_path: None,
            other_history_paths: &[],
            shards: None,
        })
        .unwrap();

        let data: Value = serde_json::from_slice(&fs::read(&out_path).unwrap()).unwrap();
        let row = &data["datasets"][0];
        assert_eq!(row["updateTime"], stamp, "目录时间没进到行里");
        assert_eq!(
            row["lagDays"],
            serde_json::json!(crate::aggregate::lag_days(stamp, (2026, 11, 14))),
            "滞后天数不是从目录时间算的"
        );
        assert_eq!(
            row["overdue"],
            serde_json::json!(true),
            "2019 年的时间按 30 天周期必须判逾期"
        );
    }

    fn evidence(id: &str, fetched_at: &str) -> EvidenceEntry {
        serde_json::from_value(serde_json::json!({
            "id": id,
            "name": format!("数据集 {id}"),
            "fetchedAt": fetched_at,
            "detailBytes": 1,
            "previewBytes": 1,
            "sha256": "deadbeef",
            "files": [],
        }))
        .unwrap()
    }

    /// 瘦身只许删页面之外的字段：复核要读的那几项一个都不能少。
    ///
    /// `verify-evidence` 把 `datasets[].evidence` 反序列化回 `EvidenceEntry`，
    /// 缺 `id`/`name` 的条目会被默默滤掉，门禁从「500 / 500」变成「0 / 0」——
    /// 两种输出都像通过，后者是假的。
    #[test]
    fn slim_evidence_keeps_what_the_verifier_reads() {
        let mut e = evidence("id/0", "2026-11-20T00:00:00+08:00");
        e.detail_request = Some(crate::model::EvidenceRequest {
            method: "POST".to_string(),
            url: "https://example.test/detail".to_string(),
            body: Some("{}".to_string()),
        });
        e.seal_algo = Some("v2".to_string());
        e.seal_ranges = Some(crate::model::SealRanges {
            detail: [0, 1],
            preview: [0, 1],
        });
        let v = slim_evidence(&e);
        assert!(v.get("detailRequest").is_none(), "请求体留在 evidence.json");
        for key in [
            "id",
            "name",
            "sha256",
            "fetchedAt",
            "detailBytes",
            "previewBytes",
            "files",
            "sealAlgo",
            "sealRanges",
        ] {
            assert!(v.get(key).is_some(), "瘦身后丢了 {key}");
        }
        let back: EvidenceEntry = serde_json::from_value(v).expect("复核要把这一行读回去");
        assert_eq!(back.id, "id/0");
        assert_eq!(back.name, "数据集 id/0");
        assert_eq!(back.sha256, "deadbeef");
        assert_eq!(back.detail_bytes, 1);
        assert_eq!(back.preview_bytes, 1);
        assert_eq!(back.seal_algo.as_deref(), Some("v2"));
        assert_eq!(back.seal_ranges.map(|r| r.detail), Some([0, 1]));
        assert!(back.detail_request.is_none(), "完整记录不跟着首屏走");
    }

    #[test]
    fn date_part_only_accepts_full_dates() {
        assert_eq!(date_part("2026-11-18T14:33:46+08:00"), Some("2026-11-18"));
        assert_eq!(date_part("2026-11-18"), Some("2026-11-18"));
        // 半截日期不许通过：页面上会被原样显示成「抓取于 2026-11」
        assert_eq!(date_part("2026-11"), None);
        assert_eq!(date_part("2026/11/18"), None);
        assert_eq!(date_part(""), None);
    }

    #[test]
    fn evidence_date_uses_mode_not_max() {
        // 跑批跨零点：3 条落在 14 号、2 条落在 15 号，整批属于 14 号
        let mut ev = HashMap::new();
        for (i, d) in ["2026-11-14", "2026-11-14", "2026-11-14"]
            .iter()
            .enumerate()
        {
            ev.insert(
                format!("a{i}"),
                evidence(&format!("a{i}"), &format!("{d}T23:5{i}:00+08:00")),
            );
        }
        for (i, d) in ["2026-11-15", "2026-11-15"].iter().enumerate() {
            ev.insert(
                format!("b{i}"),
                evidence(&format!("b{i}"), &format!("{d}T00:0{i}:00+08:00")),
            );
        }
        assert_eq!(
            snapshot_date_of_evidence(&ev).as_deref(),
            Some("2026-11-14")
        );

        // 并列取较晚的：不能随机挑一个
        let mut tie = HashMap::new();
        tie.insert("x".into(), evidence("x", "2026-11-14T10:00:00+08:00"));
        tie.insert("y".into(), evidence("y", "2026-11-18T10:00:00+08:00"));
        assert_eq!(
            snapshot_date_of_evidence(&tie).as_deref(),
            Some("2026-11-18")
        );

        assert_eq!(snapshot_date_of_evidence(&HashMap::new()), None);
    }

    #[test]
    fn export_refuses_to_invent_a_date() {
        // 没有 run.json、也没有证据：无从知道数据是哪天的。
        // 以前这里会静默写出写死的常量，页头于是长期显示一个错的日期。
        let dir = crate::testtmp::TmpDir::new("nodate");
        let items_path = dir.join("items.jsonl");
        let d = Dataset {
            id: "id/0".into(),
            name: "数据集 0".into(),
            ..Default::default()
        };
        fs::write(
            &items_path,
            format!("{}\n", serde_json::to_string(&d).unwrap()),
        )
        .unwrap();
        let summary_path = dir.join("summary.json");
        fs::write(&summary_path, r#"{"audited":1}"#).unwrap();

        let err = export(&ExportOptions {
            items_path: items_path.to_str().unwrap(),
            summary_path: summary_path.to_str().unwrap(),
            proofs_path: None,
            catalog_path: None,
            evidence_path: None,
            explanations_path: None,
            provenance_path: None,
            reports_dir: None,
            out_path: dir.join("data.json").to_str().unwrap(),
            limit: 5,
            snapshot_date: None,
            history_path: None,
            other_history_paths: &[],
            shards: None,
        })
        .unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("无法确定快照日期"), "错误信息要说得清：{msg}");
        assert!(msg.contains("--snapshot-date"), "错误信息要给出出路：{msg}");
    }

    /// 空 `sha256` 的证明、空 `text` 的解读必须**不进**索引。
    ///
    /// 它们不是「资料缺失」，是「资料坏了」：哈希为空说明那份字节从来没被算过，
    /// 挂到页面上就是一个点了没反应的链接。删掉那三个 `!`，索引会反过来只收
    /// 空条目——比不显示更糟。
    #[test]
    fn empty_hash_or_empty_text_is_not_attached() {
        let dir = crate::testtmp::TmpDir::new("export-empty-meta");
        write_base_date(&dir);
        let items_path = dir.join("items.jsonl");
        let mut body = String::new();
        for i in 0..2 {
            // 这条测的是空哈希/空文本挂不挂得上，与「筛不筛」无关，
            // 但导出只收 `has_preview == 1` 的行，取样得给上。
            let d = Dataset {
                id: format!("id/{i}"),
                name: format!("数据集 {i}"),
                has_preview: 1,
                ..Default::default()
            };
            body.push_str(&serde_json::to_string(&d).unwrap());
            body.push('\n');
        }
        fs::write(&items_path, body).unwrap();
        let summary_path = dir.join("summary.json");
        fs::write(&summary_path, r#"{"audited":2}"#).unwrap();

        let proofs_path = dir.join("proofs.json");
        fs::write(
            &proofs_path,
            r#"[{"id":"id/0","name":"数据集 0","rows":1,"cols":1,"sha256":"deadbeef"},
                {"id":"id/1","name":"数据集 1","rows":1,"cols":1,"sha256":""}]"#,
        )
        .unwrap();
        let evidence_path = dir.join("evidence.json");
        fs::write(
            &evidence_path,
            r#"{"items":[
                {"id":"id/0","name":"a","fetchedAt":"2026-11-20T00:00:00+08:00","detailBytes":1,"previewBytes":1,"sha256":"aa","files":[]},
                {"id":"id/1","name":"b","fetchedAt":"2026-11-20T00:00:00+08:00","detailBytes":1,"previewBytes":1,"sha256":"bb","files":[]}
            ]}"#,
        )
        .unwrap();
        let explanations_path = dir.join("explanations.json");
        fs::write(
            &explanations_path,
            r#"{"items":[
                {"id":"id/0","name":"a","text":"有话说","status":"ok"},
                {"id":"id/1","name":"b","text":"","status":"ok"}
            ]}"#,
        )
        .unwrap();

        let out_path = dir.join("data.json");
        export(&ExportOptions {
            items_path: items_path.to_str().unwrap(),
            summary_path: summary_path.to_str().unwrap(),
            proofs_path: Some(proofs_path.to_str().unwrap()),
            catalog_path: None,
            evidence_path: Some(evidence_path.to_str().unwrap()),
            explanations_path: Some(explanations_path.to_str().unwrap()),
            provenance_path: None,
            reports_dir: None,
            out_path: out_path.to_str().unwrap(),
            limit: 5,
            snapshot_date: Some("2026-11-20"),
            history_path: None,
            other_history_paths: &[],
            shards: None,
        })
        .unwrap();

        let data: Value = serde_json::from_slice(&fs::read(&out_path).unwrap()).unwrap();
        let rows = data["datasets"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        let by_id = |id: &str| {
            rows.iter()
                .find(|r| r["id"] == id)
                .unwrap_or_else(|| panic!("导出里没有 {id}"))
                .clone()
        };
        let ok = by_id("id/0");
        let bad = by_id("id/1");
        assert!(ok["proof"].is_object(), "有哈希的证明要挂上");
        assert!(ok["explain"].is_object(), "有话说的解读要挂上");
        assert!(ok["evidence"].is_object(), "证据照挂");
        assert!(
            bad["proof"].is_null(),
            "空 sha256 的证明不能挂上：{}",
            bad["proof"]
        );
        assert!(
            bad["explain"].is_null(),
            "空 text 的解读不能挂上：{}",
            bad["explain"]
        );
        assert!(
            bad["evidence"].is_object(),
            "证据没有空值判据，不该被这里挡掉"
        );
    }

    /// 没预览的行**不进榜单**，但「全量」口径不变。
    ///
    /// 这条钉的是 2026-12-07 那次刷新暴露的口径裂缝：证据 / 报告 / 证明都按
    /// `has_preview == 1` 选（`pick_top`），只有导出把全部 items 统统发出去。
    /// 两端各自全绿，集合却不是同一个——前 500 里有 120 条点进去缺四段。
    /// 判据两头都要：无预览的不出现，`total` 仍报全量（"N/M" 的 M 不能缩水）。
    #[test]
    fn rows_without_preview_do_not_reach_the_board() {
        let dir = crate::testtmp::TmpDir::new("export-no-preview");
        write_base_date(&dir);
        let items_path = dir.join("items.jsonl");
        let mut body = String::new();
        for (i, preview) in [(0, 1), (1, 0), (2, 1)] {
            let d = Dataset {
                id: format!("id/{i}"),
                name: format!("数据集 {i}"),
                has_preview: preview,
                ..Default::default()
            };
            body.push_str(&serde_json::to_string(&d).unwrap());
            body.push('\n');
        }
        fs::write(&items_path, body).unwrap();
        let summary_path = dir.join("summary.json");
        fs::write(&summary_path, r#"{"audited":3}"#).unwrap();

        let out_path = dir.join("data.json");
        export(&ExportOptions {
            items_path: items_path.to_str().unwrap(),
            summary_path: summary_path.to_str().unwrap(),
            proofs_path: None,
            catalog_path: None,
            evidence_path: None,
            explanations_path: None,
            provenance_path: None,
            reports_dir: None,
            out_path: out_path.to_str().unwrap(),
            limit: 10,
            snapshot_date: Some("2026-11-20"),
            history_path: None,
            other_history_paths: &[],
            shards: None,
        })
        .unwrap();

        let data: Value = serde_json::from_slice(&fs::read(&out_path).unwrap()).unwrap();
        let ids: Vec<&str> = data["datasets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, vec!["id/0", "id/2"], "没预览的那条不该上榜");
        assert_eq!(data["total"], 3, "全量口径要报回 3，不能跟着缩成 2");
    }

    /// `ingest` 走的 `index_rows` 与导出共用同一条 `row()`，空哈希在这里也得挡掉。
    /// 它对外只暴露 `hasProof` 布尔值，所以断言落在这个字段上。
    #[test]
    fn index_rows_drops_proofs_without_hash() {
        let dir = crate::testtmp::TmpDir::new("export-index-hash");
        write_base_date(&dir);
        let items_path = dir.join("items.jsonl");
        let mut body = String::new();
        for i in 0..2 {
            // 索引与榜单同一口径，无预览的进不了索引，取样补上。
            let d = Dataset {
                id: format!("id/{i}"),
                name: format!("数据集 {i}"),
                has_preview: 1,
                ..Default::default()
            };
            body.push_str(&serde_json::to_string(&d).unwrap());
            body.push('\n');
        }
        fs::write(&items_path, body).unwrap();
        let proofs_path = dir.join("proofs.json");
        fs::write(
            &proofs_path,
            r#"[{"id":"id/0","name":"数据集 0","rows":1,"cols":1,"sha256":"deadbeef"},
                {"id":"id/1","name":"数据集 1","rows":1,"cols":1,"sha256":""}]"#,
        )
        .unwrap();

        let rows = index_rows(
            items_path.to_str().unwrap(),
            None,
            Some(proofs_path.to_str().unwrap()),
        )
        .unwrap();
        let by_id = |id: &str| {
            rows.iter()
                .find(|r| r["id"] == id)
                .unwrap_or_else(|| panic!("index_rows 里没有 {id}"))
                .clone()
        };
        assert_eq!(by_id("id/0")["hasProof"], true, "有哈希的要有 hasProof");
        assert_eq!(
            by_id("id/1")["hasProof"],
            false,
            "空哈希的证明不能算 hasProof"
        );
    }

    /// `shards: 0` 不是「分 0 片」，是「不分片」。
    ///
    /// 把 `n > 0` 写成 `>= 0` 会真的去写 0 片，`chunk` 的分母变成 0；
    /// 把守卫整个去掉则连 `Some(0)` 都进分片路径。两种都会在半夜的定时任务里
    /// 表现成「导出成功，但页面空了」。
    #[test]
    fn zero_shards_means_no_split() {
        let dir = crate::testtmp::TmpDir::new("export-zero-shards");
        write_base_date(&dir);
        let items_path = dir.join("items.jsonl");
        let d = Dataset {
            id: "id/0".into(),
            name: "数据集 0".into(),
            ..Default::default()
        };
        fs::write(
            &items_path,
            format!("{}\n", serde_json::to_string(&d).unwrap()),
        )
        .unwrap();
        let summary_path = dir.join("summary.json");
        fs::write(&summary_path, r#"{"audited":1}"#).unwrap();

        let out_path = dir.join("data.json");
        let outcome = export(&ExportOptions {
            items_path: items_path.to_str().unwrap(),
            summary_path: summary_path.to_str().unwrap(),
            proofs_path: None,
            catalog_path: None,
            evidence_path: None,
            explanations_path: None,
            provenance_path: None,
            reports_dir: None,
            out_path: out_path.to_str().unwrap(),
            limit: 5,
            snapshot_date: Some("2026-11-20"),
            history_path: None,
            other_history_paths: &[],
            shards: Some(0),
        })
        .unwrap();

        assert_eq!(outcome.shards_written, 0, "0 片就是不分片");
        assert!(!dir.join("index.json").exists(), "不该写出分片索引");
        assert!(out_path.exists(), "主文件仍要写出来");
    }

    // ── 多源曲线（`histories`）─────────────────────────────────────────────
    //
    // 一份日志只记一个源，所以多源靠多份日志。这里钉的是「谁进得来、谁进不来、
    // 不进的那份有没有说清为什么」——判定走 `group_other_sources` 的返回值，
    // 不用去 grep 终端。

    fn hpoint(date: &str, platform: Option<&str>) -> crate::history::Point {
        crate::history::Point {
            date: date.into(),
            platform: platform.map(str::to_string),
            audited: 100,
            with_preview: 90,
            lag_over90: 10,
            mismatch: 1,
            all_empty: 2,
            stopped: 3,
            empty_over30: 4,
        }
    }

    fn hlog(
        path: &str,
        points: Vec<crate::history::Point>,
    ) -> (String, Vec<crate::history::Point>) {
        (path.to_string(), points)
    }

    #[test]
    fn other_logs_group_by_source_name() {
        let logs = vec![
            hlog("a.json", vec![hpoint("2026-11-14", Some("甲平台"))]),
            hlog(
                "b.json",
                vec![
                    hpoint("2026-11-14", Some("乙平台")),
                    hpoint("2026-11-21", Some("乙平台")),
                ],
            ),
        ];
        let out = group_other_sources(&logs, Some("本批源"));
        assert_eq!(out.grouped.len(), 2, "两个源就是两个键：{:?}", out.grouped);
        assert_eq!(out.grouped["甲平台"].len(), 1);
        assert_eq!(out.grouped["乙平台"].len(), 2, "同一个源的两轮要在一起");
        assert!(
            out.notices.is_empty(),
            "一切正常就不该说话：{:?}",
            out.notices
        );
    }

    /// 本批自己的源走 `history`，不能同时出现在 `histories` 里。
    ///
    /// 同一批数字存两处，改一处忘另一处时页面上会比出一个两边都没说过的数。
    #[test]
    fn a_log_for_this_batch_is_skipped_and_says_why() {
        let logs = vec![hlog(
            "own.json",
            vec![hpoint("2026-11-14", Some("浙江省公共数据开放平台"))],
        )];
        let out = group_other_sources(&logs, Some("浙江省公共数据开放平台"));
        assert!(out.grouped.is_empty(), "同源的不能嵌第二次");
        assert_eq!(out.notices.len(), 1);
        assert!(
            out.notices[0].contains("与本批同源"),
            "要说清为什么跳过：{}",
            out.notices[0]
        );
    }

    /// 老日志读不出源名：不能挂到任何一个源名下。
    #[test]
    fn a_log_without_a_source_is_skipped_and_says_why() {
        let logs = vec![hlog("legacy.json", vec![hpoint("2026-11-14", None)])];
        let out = group_other_sources(&logs, Some("浙江省公共数据开放平台"));
        assert!(out.grouped.is_empty(), "身份未知的不能猜成任何一个源");
        assert_eq!(out.notices.len(), 1);
        assert!(
            out.notices[0].contains("没有源标注"),
            "要说清为什么跳过：{}",
            out.notices[0]
        );
    }

    /// 空日志（那个源还没跑过批）不该报「没有源标注」：里面一个点都没有，
    /// 这句话在空文件上是假话。
    #[test]
    fn an_empty_log_is_silent() {
        let out = group_other_sources(&[hlog("never-ran.json", vec![])], Some("本批源"));
        assert!(out.grouped.is_empty());
        assert!(
            out.notices.is_empty(),
            "空文件没什么可说的：{:?}",
            out.notices
        );
    }

    /// 同一个源给了两份日志：后一份覆盖前一份，并说清。
    ///
    /// 静默取一份等于让读者以为这就是全部。
    #[test]
    fn two_logs_for_one_source_keep_the_last_and_say_so() {
        let logs = vec![
            hlog("first.json", vec![hpoint("2026-11-07", Some("甲平台"))]),
            hlog("second.json", vec![hpoint("2026-11-14", Some("甲平台"))]),
        ];
        let out = group_other_sources(&logs, Some("本批源"));
        assert_eq!(out.grouped.len(), 1, "一个源只能有一条曲线");
        assert_eq!(out.grouped["甲平台"][0].date, "2026-11-14", "取后一份");
        assert!(
            out.notices.iter().any(|m| m.contains("后一份覆盖了前一份")),
            "覆盖要说出来：{:?}",
            out.notices
        );
    }

    /// 日志里混进别的源的记录（手改过）：逐条排除并报数。
    ///
    /// 报数写错（`before - kept.len()` 写成 `before + kept.len()`）时页面旁边
    /// 那句话会被当成结论，所以这个数要有测试钉住。
    #[test]
    fn points_from_another_source_inside_one_log_are_dropped() {
        let logs = vec![hlog(
            "mixed.json",
            vec![
                hpoint("2026-11-07", Some("甲平台")),
                hpoint("2026-11-14", Some("甲平台")),
                hpoint("2026-11-21", Some("乙平台")),
            ],
        )];
        let out = group_other_sources(&logs, Some("本批源"));
        assert_eq!(
            out.grouped["甲平台"].len(),
            2,
            "乙平台那条不能留在甲平台名下"
        );
        assert!(
            out.notices.iter().any(|m| m.contains("1 条记录不属于")),
            "排除了几条要报准：{:?}",
            out.notices
        );
    }

    /// 本批自己没源标注时，不能把所有日志都当成「本批的」而跳过。
    ///
    /// 「本批不知道是谁」推不出「日志是本批的」。
    #[test]
    fn an_unlabeled_batch_does_not_treat_logs_as_its_own() {
        let logs = vec![hlog("a.json", vec![hpoint("2026-11-14", Some("甲平台"))])];
        let out = group_other_sources(&logs, None);
        assert_eq!(out.grouped.len(), 1, "本批没标注不等于日志都同源");
        assert!(out.notices.is_empty(), "{:?}", out.notices);
    }

    /// 端到端：`data.json` 与 `index.json` 的 `histories` 同形，同源日志不进。
    #[test]
    fn export_writes_other_sources_under_histories() {
        let dir = crate::testtmp::TmpDir::new("export-histories");
        fs::write(
            dir.join("run.json"),
            r#"{"capturedAt":"2026-11-14T00:00:00+08:00","platform":"浙江省公共数据开放平台"}"#,
        )
        .unwrap();
        let items_path = dir.join("items.jsonl");
        let d = Dataset {
            id: "id/0".into(),
            name: "数据集 0".into(),
            has_preview: 1,
            ..Default::default()
        };
        fs::write(
            &items_path,
            format!("{}\n", serde_json::to_string(&d).unwrap()),
        )
        .unwrap();
        let summary_path = dir.join("summary.json");
        fs::write(&summary_path, r#"{"audited":1}"#).unwrap();

        let own = dir.join("own.json");
        crate::history::write_log(
            own.to_str().unwrap(),
            &[hpoint("2026-11-14", Some("浙江省公共数据开放平台"))],
        )
        .unwrap();
        let hz = dir.join("hz.json");
        crate::history::write_log(
            hz.to_str().unwrap(),
            &[hpoint("2026-11-14", Some("赛事受限开放数据（hzdata）"))],
        )
        .unwrap();
        // 又一份浙江日志：与本批同源，必须被跳过。
        let dup = dir.join("dup.json");
        crate::history::write_log(
            dup.to_str().unwrap(),
            &[hpoint("2026-11-07", Some("浙江省公共数据开放平台"))],
        )
        .unwrap();

        let out_path = dir.join("data.json");
        export(&ExportOptions {
            items_path: items_path.to_str().unwrap(),
            summary_path: summary_path.to_str().unwrap(),
            proofs_path: None,
            catalog_path: None,
            evidence_path: None,
            explanations_path: None,
            provenance_path: None,
            reports_dir: None,
            out_path: out_path.to_str().unwrap(),
            limit: 5,
            snapshot_date: None,
            history_path: Some(own.to_str().unwrap()),
            other_history_paths: &[hz.to_str().unwrap(), dup.to_str().unwrap()],
            shards: Some(2),
        })
        .unwrap();

        let data: Value = serde_json::from_slice(&fs::read(&out_path).unwrap()).unwrap();
        assert_eq!(data["history"].as_array().unwrap().len(), 1, "本批曲线照旧");
        let h = &data["histories"];
        assert_eq!(
            h.as_object().unwrap().len(),
            1,
            "同源那份不能进 histories：{h}"
        );
        assert_eq!(h["赛事受限开放数据（hzdata）"][0]["date"], "2026-11-14");

        let index: Value =
            serde_json::from_slice(&fs::read(dir.join("index.json")).unwrap()).unwrap();
        assert_eq!(
            index["histories"], data["histories"],
            "两个产物要同形：前端读哪个都不该看到两份不一样的"
        );
    }
}
