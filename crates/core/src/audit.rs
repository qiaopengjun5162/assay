//! 全量体检：目录 → 详情 → 样例，逐条产出 `items.jsonl`。
//!
//! 三个产物必须一起落：
//! - `items.jsonl`：逐条体检结果（可断点续跑）
//! - `catalog_snapshot.json`：目录全量，聚合阶段用它算「距上次更新多少天」
//! - `run.json`：这次跑批是从什么时候开始的（`export` 的 `generatedAt` 从这读）
//!
//! 只落 items 不落目录快照，是新环境跑 `report` 时时效性整块为空的原因。
//! 不落 `run.json`，是页头日期只能写死、然后和证据里的 `fetchedAt` 对不上的原因。

use crate::api::{CatalogSource, SourceKind};
use crate::model::{CatalogRecord, Dataset};
use crate::{Error, Result};
use assay_judge::measure;
use assay_judge::source::PREVIEW_SIZE;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

/// 目录快照格式版本。
///
/// 为什么要版本：快照是「滞后天数」的唯一来源，而读取侧以前是
/// `serde_json::from_str(...).unwrap_or_default()`——少一个字段、改一次形状，
/// 读出来就是**空表**，下游把时效性算成空白却不报错。加了版本才能把
/// 「这是新格式我不认识」和「这份数据真的没更新过」分开。
pub const CATALOG_SCHEMA: &str = "assay-catalog/v1";

/// 读目录快照，认两种形状：
///
/// - `{"schema":"assay-catalog/v1","items":[...]}`（T009 起写这种）；
/// - 裸数组 `[...]`（T009 之前的产物，没有版本字段可读，按旧格式解析）。
///
/// 未知版本**报错**，不退回旧格式：新版本可能改了字段含义，按旧格式硬读出来的
/// 数字会看着正常、其实换了口径——这正是版本字段要防的事。
pub fn parse_catalog_snapshot(text: &str) -> Result<Vec<CatalogRecord>> {
    let v: Value = serde_json::from_str(text)
        .map_err(|e| Error::Other(format!("目录快照不是合法 JSON：{e}")))?;
    let items = match &v {
        Value::Array(_) => v,
        Value::Object(_) => {
            let schema = v["schema"].as_str().unwrap_or("");
            if schema != CATALOG_SCHEMA {
                return Err(Error::Other(format!(
                    "目录快照的 schema 是 `{schema}`，本程序只认 `{CATALOG_SCHEMA}`：\
                     文件可能来自更新的版本，别按旧口径读它"
                )));
            }
            match v.get("items") {
                Some(items) => items.clone(),
                None => return Err(Error::Other("目录快照缺 items 字段".into())),
            }
        }
        _ => {
            return Err(Error::Other(
                "目录快照既不是数组也不是对象：形状不认识".into(),
            ))
        }
    };
    serde_json::from_value(items)
        .map_err(|e| Error::Other(format!("目录快照的 items 解析失败：{e}")))
}

pub struct AuditOptions {
    pub threads: usize,
    pub limit: usize,
    pub out_dir: String,
    /// 只体检这些 `sourceCode`（输入路径 C：按 ID 单取）。
    ///
    /// 仍然先拉全量目录：目录快照是「距上次更新多少天」的唯一来源，单取也不能缺；
    /// 抓到后按 ID 过滤。ID 不在目录里直接报错，不静默产出空结果。
    pub ids: Option<Vec<String>>,
    /// 显式续跑：`done.txt` 里已有 N 条时，从第 N 条接着跑。
    ///
    /// 默认 `false`，而且**不是**「安静地接着跑」：把一次重跑写成续跑，
    /// 下游聚合/封存/证明读的是上一轮的 items，却照样报出一批新结论——
    /// 这就是 12-05 实际踩到的假绿（`audited=0` 但后面 30 条、671 条定理照旧）。
    /// 想重跑就换 `--out`，想续就跑加 `--resume`，不许默默替人决定。
    pub resume: bool,
    /// 目录里 `updateTime` 覆盖率低于下限也照跑。
    ///
    /// 默认拒跑：时间戳覆盖率过低的目录会落一份「条数都对、滞后指标在被削薄的样本上算」
    /// 的批次，事后只有 drift 能认出来——这条与源类型无关，本地文件源同样如此。
    /// 确有来源本身不带时间戳时（本地文件源很常见），用这个显式放行。
    pub allow_thin_catalog: bool,
}

/// 失败属于哪一类。**分开计数**，因为它们要三种不同的处置：
///
/// - `Network`：连接/超时/IO。重跑可能就好了，数据本身没问题
/// - `Shape`：拿到了响应，但结构不是我们认识的样子（JSON 不合法、字段没了）。
///   这种最危险：旧代码会把「读不出」当成「没有」，于是「详情失败 0 条」看起来最干净
/// - `Empty`：200，但没有样例/没有数据行。是数据本身的问题，不是抓取失败
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailKind {
    Network,
    Shape,
    Empty,
}

impl FailKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Network => "network",
            Self::Shape => "shape",
            Self::Empty => "empty",
        }
    }

    /// 错误类型 → 失败类别。
    ///
    /// `Other` 归到 `Shape`：在逐条体检这一层，适配器用 `Other` 表示
    /// 「这段响应我读不出来」（JSON 不合法、字段缺失）。网络问题走 `Http`/`Io`，
    /// 配置问题在开跑之前就返回了，不会走到这里。
    fn of_error(e: &crate::Error) -> Self {
        match e {
            crate::Error::Http(_) | crate::Error::Io(_) => Self::Network,
            crate::Error::Json(_) | crate::Error::Other(_) | crate::Error::Unusable(_) => {
                Self::Shape
            }
        }
    }
}

/// 三类失败的计数。`total()` 是原来那个笼统的「详情失败 N 条」。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Failures {
    pub network: usize,
    pub shape: usize,
    pub empty: usize,
}

impl Failures {
    pub fn total(&self) -> usize {
        self.network + self.shape + self.empty
    }

    fn add(&mut self, kind: FailKind) {
        match kind {
            FailKind::Network => self.network += 1,
            FailKind::Shape => self.shape += 1,
            FailKind::Empty => self.empty += 1,
        }
    }
}

pub struct AuditOutcome {
    pub audited: usize,
    pub failed: usize,
    pub elapsed_secs: f64,
    /// 三类失败分开计。`failed` 保留为 `failures.total()`，老调用方不用改。
    pub failures: Failures,
}

/// 同目录下的隐藏临时名：`.` 开头，`ls`、产物清单、证据扫描都不会把它当正式产物。
fn tmp_sibling(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "artifact".into());
    path.with_file_name(format!(".{name}.tmp-{}", std::process::id()))
}

/// 原子落盘：先写同目录临时文件，再 rename 覆盖目标。
///
/// 为什么不用 `fs::write`：写到一半被杀，留下的是**半份 JSON**。它不是空文件，
/// 解析会报错，而报错信息指向「文件坏了」，不是「上一轮没跑完」——两种故障
/// 长得不一样，排查成本差很多。原子写让目标只有两种状态：旧的完整版 / 新的完整版。
///
/// rename 在同一文件系统内是原子的；临时文件放在同目录，就是为了保证这一点。
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = tmp_sibling(path);
    let write = |tmp: &Path| -> std::io::Result<()> {
        let mut f = fs::File::create(tmp)?;
        f.write_all(bytes)?;
        f.sync_all()
    };
    if let Err(e) = write(&tmp) {
        fs::remove_file(&tmp).ok();
        return Err(e.into());
    }
    if let Err(e) = fs::rename(&tmp, path) {
        // 失败时清掉临时文件：留着它会让人以为「上一轮跑到一半」。
        fs::remove_file(&tmp).ok();
        return Err(e.into());
    }
    Ok(())
}

/// 把这一批**一次性**接到 `items.jsonl` 末尾。
///
/// 以前是 `OpenOptions::append(true)` 逐行 `writeln!`。中断时后果不是「这一批少几行」，
/// 而是**行数与 `done.txt` 对不上**：下次续跑从 done.txt 的位置接着写，
/// 前半批就成了重复行。重复行不会报错，只会让聚合把同一批数两遍。
///
/// 现在的写法：旧内容 + 新批次写进临时文件，`rename` 一次落定。要么整批都在，
/// 要么整批都不在；`done.txt` 在这之后原子写，最坏情况也只是「账本落后于数据」，
/// 而 [`repair_progress`] 会在下次开跑时把账本按实际行数修正。
fn commit_batch(jsonl: &Path, batch: &[Dataset]) -> Result<usize> {
    if batch.is_empty() {
        return Ok(0);
    }
    let tmp = tmp_sibling(jsonl);
    let run = |tmp: &Path| -> Result<()> {
        let mut out = fs::File::create(tmp)?;
        // 先搬旧内容：不做「读进内存再拼接」，2 万条 items 有 40MB，
        // 复制一份峰值就翻倍，流式拷贝只要一个缓冲区。
        if jsonl.exists() {
            let mut old = fs::File::open(jsonl)?;
            std::io::copy(&mut old, &mut out)?;
        }
        for ds in batch {
            writeln!(out, "{}", serde_json::to_string(ds)?)?;
        }
        out.flush()?;
        out.sync_all()?;
        Ok(())
    };
    if let Err(e) = run(&tmp) {
        fs::remove_file(&tmp).ok();
        return Err(e);
    }
    if let Err(e) = fs::rename(&tmp, jsonl) {
        fs::remove_file(&tmp).ok();
        return Err(e.into());
    }
    Ok(batch.len())
}

/// 以「实际的完整行数」为准修正进度账本。
///
/// `done.txt` 是缓存，`items.jsonl` 是事实。两者不一致只有两种成因：
/// - 上一轮在「写 items」与「写 done.txt」之间被杀 → 行数多于账本；
/// - 有人手改了文件 → 两个方向都可能。
///
/// 一律按行数走，并返回是否发生过修正，让调用方把这件事说出来。最后一行的换行
/// 缺失时把它截掉：半行不是记录，留着会让 [`read_items`] 直接拒绝整批。
fn repair_progress(jsonl: &Path, done: &Path) -> Result<(usize, bool, bool)> {
    let mut lines = 0usize;
    let mut complete_end = 0u64;
    let mut cut_tail = false;
    if jsonl.exists() {
        let mut reader = BufReader::new(fs::File::open(jsonl)?);
        let mut buf = Vec::new();
        let mut offset = 0u64;
        loop {
            buf.clear();
            let n = reader.read_until(b'\n', &mut buf)?;
            if n == 0 {
                break;
            }
            offset += n as u64;
            if buf.last() == Some(&b'\n') {
                lines += 1;
                complete_end = offset;
            }
        }
        if offset > complete_end {
            // 末尾有半行：截掉。不截的话 read_items 会报「第 N 行读不成记录」，
            // 而那一行本来就没写完，不是坏数据。
            let f = fs::OpenOptions::new().write(true).open(jsonl)?;
            f.set_len(complete_end)?;
            cut_tail = true;
        }
    }

    let recorded: usize = fs::read_to_string(done)
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0);
    if recorded != lines {
        write_atomic(done, lines.to_string().as_bytes())?;
        return Ok((lines, true, cut_tail));
    }
    Ok((lines, false, cut_tail))
}

/// 同一个产物目录里只能有一个数据源。
///
/// 为什么要在取证据 / 做证明之前查：`audit` 用 A 源跑出 items，之后有人忘了带
/// `--source` 就用 B 源取证据。B 源对 A 源的 ID 会答「数据不存在」——那是 HTTP 200
/// 的正常响应，于是**错误响应被原样存成证据，哈希还完全对得上**。
/// 2026-12-05 实际踩到：4 份 `{"success":false,"message":"数据不存在"}` 差点进包，
/// 是 `prove` 的「有样例却 0 条定理」把它拦下来的。那条守卫是运气，这条是查证。
///
/// 缺 `run.json`（早期产物）时不判：那时没有「这批是哪个源」的记录，
/// 编一个源名比没有更坏。
///
/// 比两样：平台名与**源类型**（D136）。只比平台名不够——`fixture` / `csv` 的平台名
/// 是运行时给的（`CsvSource::open` 的 `platform` 参数、fixture 文件里的 `platform`），
/// 本地源完全可以叫成一个在线平台的名字，那时平台名对得上、源却换了一类。
/// 老批次没记 `sourceKind` 时只比平台名：没有记录比编一个更坏。
pub fn check_source_matches_run(out_dir: &str, client: &dyn CatalogSource) -> Result<()> {
    let path = Path::new(out_dir).join("run.json");
    let Ok(text) = fs::read_to_string(&path) else {
        return Ok(());
    };
    let Ok(v) = serde_json::from_str::<Value>(&text) else {
        return Ok(()); // 读不成 JSON 由 doctor 去说，这里不抢它的活
    };
    let Some(recorded) = v.get("platform").and_then(Value::as_str) else {
        return Ok(());
    };
    let platform = client.platform();
    if recorded != platform {
        return Err(Error::Other(format!(
            "{} 是「{recorded}」跑出来的，当前数据源是「{platform}」——\
             同一个产物目录里混两个源，会把对方的错误响应当成证据存下来\
             （哈希照样对得上）。补上对应的 `--source`，或换一个 --out。",
            path.display()
        )));
    }
    let Some(recorded_kind) = v.get("sourceKind").and_then(Value::as_str) else {
        return Ok(()); // 老批次没记源类型：只比平台名
    };
    let kind = client.source_kind().as_str();
    if recorded_kind == kind {
        return Ok(());
    }
    Err(Error::Other(format!(
        "{} 是「{recorded}」（源类型 {recorded_kind}）跑出来的，当前数据源同名却是\
         「{kind}」——同一个产物目录里混两类源，会把对方的错误响应当成证据存下来\
         （哈希照样对得上）。补上对应的 `--source`，或换一个 --out。",
        path.display()
    )))
}

/// 续跑只能续**同一批**：换了 `--limit` 或 `--id-file` 就不是「接着做」，是「混两批」。
///
/// 为什么必须拒：`items.jsonl` 是往后面追加的。上一轮 `limit=200`、这一轮 `limit=20`，
/// 账本里的 200 条加新的 20 条会拼成一个 220 条的产物——条数看着正常，
/// 但它已经不是同一批数据了，而页头和 `summary` 只有一栏能写。
/// 与 D83 的混源守卫同一条道理：**事实在 `run.json` 里，所以必须在开跑前查**。
///
/// 缺 `run.json`（早期产物）时不判：那时没有「这批按什么参数跑」的记录，
/// 编一组参数比没有更坏。
pub fn check_batch_matches_run(out_dir: &str, limit: usize, ids: Option<&[String]>) -> Result<()> {
    let path = Path::new(out_dir).join("run.json");
    let Ok(text) = fs::read_to_string(&path) else {
        return Ok(());
    };
    let Ok(v) = serde_json::from_str::<Value>(&text) else {
        return Ok(()); // 读不成 JSON 由 doctor 去说，这里不抢它的活
    };
    let Some(recorded_limit) = v.get("limit").and_then(Value::as_u64) else {
        return Ok(());
    };
    let recorded_ids: BTreeSet<String> = v
        .get("ids")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let now_ids: BTreeSet<String> = ids.unwrap_or(&[]).iter().cloned().collect();

    let mut diffs = Vec::new();
    if recorded_limit != limit as u64 {
        diffs.push(format!(
            "--limit 上一轮 {recorded_limit} 条、这一轮 {limit} 条"
        ));
    }
    if recorded_ids != now_ids {
        diffs.push(format!(
            "按 ID 单取的清单 上一轮 {} 条、这一轮 {} 条",
            recorded_ids.len(),
            now_ids.len()
        ));
    }
    if diffs.is_empty() {
        return Ok(());
    }
    Err(Error::Unusable(format!(
        "{} 记的是另一批：{}。续跑只能续同一批——\
         换了参数请换一个 --out 重跑，或把参数改回原样；\
         硬续会把两批拼成一个条数正常、内容却是混的 items.jsonl。",
        path.display(),
        diffs.join("；")
    )))
}

/// 账本里已经做完的 ID。
///
/// 续跑必须按 ID 判，不能按「第几条」：目录顺序在两次请求之间会变
/// （接口按更新时间排序、中途有增量），按位置跳过会**重复体检一批、漏掉另一批**，
/// 而条数看起来仍然对得上。这种错没有声音，只有下游的数字会歪。
///
/// 用 [`read_items`] 读而不是逐行 `if let Ok`：坏行要按行号点名，
/// 静默丢一行等于悄悄少跳过一条，续跑就成了重复体检。
fn done_ids(jsonl: &Path) -> Result<BTreeSet<String>> {
    let path = jsonl.to_string_lossy();
    Ok(read_items(&path)?
        .into_iter()
        .filter(|d| !d.id.is_empty())
        .map(|d| d.id)
        .collect())
}

/// 开跑前守卫的措辞：成因与出路跟着源类型走，**判据本身不跟**。
///
/// 为什么拒跑与源类型无关：守卫拦的是「滞后指标会在被削薄的样本上算」，
/// 本地文件源同样如此——30 条里 3 条带时间戳，中位滞后照样不代表这批数据。
/// 变的只是成因与出路：在线源等平台恢复后重抓，本地源补条目自己的时间字段。
///
/// 聚合阶段那句警告（`aggregate::update_time_warning`）是同一条分流的两处实现，
/// 两边都按 [`SourceKind`] 分；改一处记得改另一处。
fn thin_catalog_message(
    kind: SourceKind,
    catalog_total: usize,
    with_time: usize,
    ratio: f64,
) -> String {
    let head = format!(
        "{catalog_total} 条里只有 {with_time} 条带 updateTime（{:.1}%，\
         低于 {}%）。滞后中位数与「超 90 天」会在这一小撮上算，看着像变好；\
         继续跑会落一份像样、但对不准的批次。\n",
        ratio * 100.0,
        crate::checks::MIN_UPDATE_TIME_RATIO * 100.0
    );
    match kind {
        SourceKind::RemoteApi => format!(
            "目录降级：{head}出路：平台恢复后换了 `--out` 重抓；\
             平台本身就该大面积没有时间戳时，加 `--allow-thin-catalog` 显式放行。"
        ),
        SourceKind::LocalFile => format!(
            "本地文件源缺时间字段：{head}这一批没有目录接口可降级——\
             缺的是条目自己的时间字段（news 的 published_at、fixture 的 publishedAt、\
             CSV 的 --csv-time 列）。\n\
             出路：补上时间字段再跑；这份数据本来就没有时间戳时，\
             加 `--allow-thin-catalog` 显式放行。"
        ),
    }
}

/// 跑一次体检。`done.txt` 记录已完成条数，用于续跑（跳过按 ID 判，见 [`done_ids`]）。
pub fn audit(opts: &AuditOptions, client: &dyn CatalogSource) -> Result<AuditOutcome> {
    let t0 = Instant::now();
    fs::create_dir_all(&opts.out_dir)?;

    let (total, pages, _) = client.catalog_page(1)?;
    crate::ui::progress(format_args!(
        "目录: total={total} pages={pages} threads={}",
        opts.threads
    ));
    let catalog = client.catalog_all(opts.threads)?;
    crate::ui::progress(format_args!(
        "目录拉取完成: {} 条，耗时 {:.1}s",
        catalog.len(),
        t0.elapsed().as_secs_f64()
    ));

    // 目录 0 条：来源一条都没返回。往下走会落一份空快照 + 空 items，
    // 而 `audited: 0` 配一排 0 在页面上长得像「全部通过」——12-05 就踩过一次
    // （audited=0，后面 30 条、671 条定理照旧）。在写任何产物之前就拒：
    // 半份产物比没有产物更难查。
    if catalog.is_empty() {
        return Err(Error::Unusable(format!(
            "目录 0 条：数据源「{}」没返回任何条目。\
             空批次不落任何产物——`audited: 0` 会被读成「全部通过」，\
             而实际上是这次什么都没查到。先确认来源与网络，再重跑。",
            client.platform()
        )));
    }

    // 目录快照必须落盘：aggregate 靠 updateTime 算滞后天数。
    // 带版本落盘，读取侧（`parse_catalog_snapshot`）才能把「格式不认识」和
    // 「这批数据没更新过」分开——两者以前都表现为一张空表。
    let snap_path = Path::new(&opts.out_dir).join("catalog_snapshot.json");
    write_atomic(
        &snap_path,
        serde_json::to_string(&json!({
            "schema": CATALOG_SCHEMA,
            "platform": client.platform(),
            "items": catalog,
        }))?
        .as_bytes(),
    )?;
    crate::ui::progress(format_args!(
        "目录快照: {}（{} 条）",
        snap_path.display(),
        catalog.len()
    ));
    let catalog_total = catalog.len();

    // 开跑之前先判这份目录能不能用。判在「目录已落盘、详情还没抓」这中间：
    // 时间戳被抽掉的目录是「页数、条数都对」，只有把两条一起看才看得出来；
    // 而跑到 aggregate 才发现时，二十来分钟已经花掉了。
    let with_time = catalog
        .iter()
        .filter(|r| {
            r.update_time
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty())
        })
        .count();
    if catalog_total >= crate::checks::MIN_CATALOG_FOR_RATIO {
        let ratio = with_time as f64 / catalog_total as f64;
        if ratio < crate::checks::MIN_UPDATE_TIME_RATIO {
            let msg = thin_catalog_message(client.source_kind(), catalog_total, with_time, ratio);
            if opts.allow_thin_catalog {
                crate::ui::progress(format_args!("⚠ {msg}（已按 --allow-thin-catalog 放行）"));
            } else {
                return Err(Error::Unusable(msg));
            }
        }
    }

    // 输入路径 C：先拉全量目录（快照要完整），再按 sourceCode 过滤。
    // 查不到就报错——宁可现场红一次，也不产出「0 条」让人以为这份数据没问题。
    let catalog = match opts.ids.as_deref() {
        Some(ids) if !ids.is_empty() => {
            let want: BTreeSet<&str> = ids.iter().map(String::as_str).collect();
            let picked: Vec<CatalogRecord> = catalog
                .into_iter()
                .filter(|r| want.contains(r.id.as_str()))
                .collect();
            let missing: Vec<&str> = want
                .iter()
                .copied()
                .filter(|id| !picked.iter().any(|r| r.id == *id))
                .collect();
            if !missing.is_empty() {
                return Err(Error::Other(format!(
                    "目录里找不到这些 sourceCode：{}",
                    missing.join(", ")
                )));
            }
            crate::ui::progress(format_args!(
                "按 ID 单取: {} 条（目录 {catalog_total} 条）",
                picked.len()
            ));
            picked
        }
        _ => catalog,
    };

    let picked: Vec<CatalogRecord> = if opts.limit > 0 {
        catalog.into_iter().take(opts.limit).collect()
    } else {
        catalog
    };
    let jsonl_path = Path::new(&opts.out_dir).join("items.jsonl");
    let done_path = Path::new(&opts.out_dir).join("done.txt");
    // 账本以**实际行数**为准：上一轮可能在「写 items」与「写 done.txt」之间被杀。
    let (done_before, ledger_fixed, tail_cut) = repair_progress(&jsonl_path, &done_path)?;
    if tail_cut {
        crate::ui::progress(format_args!(
            "items.jsonl 末尾有一段没写完的行，已截掉——它不是记录，留着会让读取层拒绝整批"
        ));
    }
    if ledger_fixed {
        crate::ui::progress(format_args!(
            "进度账本已按实际行数修正为 {done_before} 条（done.txt 与实际 items 不一致时以数据为准）"
        ));
    }
    if done_before > 0 && !opts.resume {
        return Err(Error::Other(format!(
            "{} 里已有 {done_before} 条体检结果（done.txt）。续跑请显式加 --resume；\
             想从头重跑请换一个 --out，或先清空该目录——\
             否则下游会拿上一轮的 items 算出「新结论」",
            opts.out_dir
        )));
    }
    if done_before > 0 {
        // 续跑前先把「是不是同一批、同一个源」问清楚。两项都查在**任何写入之前**：
        // 混进来的那批只要落了一行，事后就只能靠人眼分辨哪行是哪批的。
        check_source_matches_run(&opts.out_dir, client)?;
        check_batch_matches_run(&opts.out_dir, opts.limit, opts.ids.as_deref())?;
    }

    // 续跑按 ID 跳过，不按「第几条」。
    let planned = picked.len();
    let mut skipped = 0usize;
    let picked: Vec<CatalogRecord> = if done_before > 0 {
        let done = done_ids(&jsonl_path)?;
        let keep: Vec<CatalogRecord> = picked
            .into_iter()
            .filter(|r| !done.contains(&r.id))
            .collect();
        skipped = planned - keep.len();
        keep
    } else {
        picked
    };
    if done_before > 0 {
        if skipped > 0 {
            crate::ui::progress(format_args!(
                "检测到已完成 {done_before} 条，续跑：本轮范围内 {skipped} 条按 ID 跳过，剩 {planned}→{} 条要跑",
                picked.len()
            ));
        } else {
            // 账本非空却一条都对不上：目录内容变了（同参数、条目换了）。
            // 不是错误，但必须出声——否则「续跑」会静默变成「又整批重跑一遍」。
            crate::ui::progress(format_args!(
                "账本里有 {done_before} 条，但与本轮范围没有一条重叠——目录内容变了（参数没变），\
                 本轮把这 {} 条当新条目体检",
                picked.len()
            ));
        }
    }
    if picked.is_empty() {
        // 没有新条目**不是**「又跑了一批」：不写 items.jsonl、不动账本，
        // 但必须出声。静默返回 0 条会被下游读成「这一轮什么都没查到」。
        crate::ui::progress(format_args!(
            "本轮范围内 {planned} 条全部体检过，没有新条目：不写 items.jsonl，账本仍是 {done_before} 条"
        ));
        return Ok(AuditOutcome {
            audited: 0,
            failed: 0,
            elapsed_secs: t0.elapsed().as_secs_f64(),
            failures: Failures::default(),
        });
    }

    // 快照清单：给 `export` 一个不靠人记的时间来源。
    // 只在「新一轮」时写：续跑沿用第一次开跑的日期，否则同批数据会显示成两天。
    let run_path = Path::new(&opts.out_dir).join("run.json");
    if done_before == 0 || !run_path.exists() {
        let manifest = serde_json::json!({
            // 产物格式版本。`doctor` 靠它判断「这批产物是哪一版程序写的」；
            // 没有这个字段说明是更早的产物——那时候格式还没被当成契约。
            "schema": RUN_SCHEMA,
            "capturedAt": crate::util::now_iso8601(),
            // 数据源名：聚合阶段的榜单标题要用它，避免换源后标题还印着浙江。
            "platform": client.platform(),
            // 真实调用的接口路径：`data.json` 的 `api` 字段从这里取。
            // 以前 `export` 把它写死成浙江平台的 `/dopServer/dataCatalog/...`，
            // 赛事批次也跟着印那串路径——产物谎报了它根本没调过的接口。
            "api": client.api_label(),
            // 源类型：在线目录接口还是本地文件。聚合阶段靠它决定「大批缺 updateTime」
            // 往哪个方向归因——本地源没有接口可降级（见 `aggregate::update_time_warning`）。
            // 老批次没有这个字段，聚合阶段会如实说「分不清」，不猜。
            "sourceKind": client.source_kind().as_str(),
            "catalogTotal": catalog_total,
            // —— 以下按「怎么跑出来的」补齐（T036）——
            // 复核者拿到产物要能回答四件事：哪一版程序、哪一版规则、哪个源、
            // 按什么参数。少一样就得回头问人，而人往往已经不记得了。
            "limit": opts.limit,
            "threads": opts.threads,
            // `--resume` 会影响这一批包含哪些条目，属于「怎么跑出来的」。
            "resume": opts.resume,
            // 按 ID 单取时把清单写进产物：只看条数无法判断查的是不是同一批。
            // 不单取时写 null——不写空数组，空数组会被读成「查了 0 条」。
            "ids": opts.ids.clone(),
            "engine": {
                "version": env!("CARGO_PKG_VERSION"),
                // 构建时注入（`build.rs`）：`-dirty` 表示用未提交改动编出来的。
                "commit": env!("ASSAY_GIT_COMMIT"),
                // 规则表指纹：阈值 / 权重 / 计分方式任何一处变了，这个值就变。
                "checks": crate::checks::fingerprint(),
                // 编译器身份（D109）：同一段源码换一个 rustc 或换一组代码生成参数，
                // 编出的字节就可能不同。只写 commit 能答「哪段代码」，答不了
                // 「哪版编译器把它变成了这些字节」——而字节才是被存证的东西。
                "toolchain": crate::toolchain::current().as_json(),
            },
        });
        write_atomic(
            &run_path,
            serde_json::to_string_pretty(&manifest)?.as_bytes(),
        )?;
        crate::ui::progress(format_args!("跑批清单: {}", run_path.display()));
    }

    // 续跑会让 `resume` 从 false 变成事实上的 true。`run.json` 记的是「这批怎么来的」，
    // 留着 false 就是记录本身在撒谎——而它是复核时唯一能问的地方。
    if opts.resume {
        if let Ok(text) = fs::read_to_string(&run_path) {
            if let Ok(mut m) = serde_json::from_str::<Value>(&text) {
                m["resume"] = serde_json::json!(true);
                write_atomic(&run_path, serde_json::to_string_pretty(&m)?.as_bytes())?;
            }
        }
    }

    let t1 = Instant::now();
    let done = AtomicUsize::new(0);
    let failures = std::sync::Mutex::new(Failures::default());

    let rows: Vec<Dataset> = crate::util::parallel_fill(0, picked.len(), opts.threads, |i| {
        let rec = &picked[i];
        // `i` 是「在这一批里的第几条」。续跑时接着账本往下编号，
        // 免得两轮写出的序号重叠，报告排序时看不出先后。
        let (ds, kind) = audit_one(rec, done_before + i, client);
        if let Some(k) = kind {
            failures.lock().unwrap_or_else(|e| e.into_inner()).add(k);
        }

        let n = done.fetch_add(1, Ordering::SeqCst) + 1;
        if n.is_multiple_of(500) {
            let rate = n as f64 / t1.elapsed().as_secs_f64().max(1.0);
            let remain = (picked.len().saturating_sub(n)) as f64 / rate.max(0.01) / 60.0;
            crate::ui::progress(format_args!(
                "  进度 {n}/{} ({:.1}%) {rate:.1} 条/秒 预计剩余 {remain:.1} 分钟",
                picked.len(),
                n as f64 / picked.len().max(1) as f64 * 100.0
            ));
        }
        Some(ds)
    })
    .into_iter()
    .flatten()
    .collect();
    // 整批一次 rename 落地：中断只会得到「上一批」，不会得到「半批 + 重复行」。
    let written = commit_batch(&jsonl_path, &rows)?;
    write_atomic(&done_path, format!("{}", done_before + written).as_bytes())?;

    let elapsed = t1.elapsed().as_secs_f64() / 60.0;
    let failures = *failures.lock().unwrap_or_else(|e| e.into_inner());
    crate::ui::progress(format_args!(
        "体检完成: {written} 条，失败 {} 条（网络 {} / 形状 {} / 空 {}），耗时 {elapsed:.1} 分钟",
        failures.total(),
        failures.network,
        failures.shape,
        failures.empty
    ));
    // 计数进产物：`run.json` 是「这批是怎么来的」的唯一记录，失败构成也是它的一部分。
    if let Ok(text) = fs::read_to_string(&run_path) {
        if let Ok(mut m) = serde_json::from_str::<serde_json::Value>(&text) {
            m["failures"] = serde_json::json!({
                "network": failures.network,
                "shape": failures.shape,
                "empty": failures.empty,
            });
            write_atomic(&run_path, serde_json::to_string_pretty(&m)?.as_bytes())?;
        }
    }
    Ok(AuditOutcome {
        audited: written,
        failed: failures.total(),
        elapsed_secs: elapsed * 60.0,
        failures,
    })
}

/// `run.json` 的格式版本。改产物字段含义时 +1，别复用旧号。
pub const RUN_SCHEMA: &str = "assay-run/v1";

fn audit_one(
    rec: &CatalogRecord,
    index: usize,
    client: &dyn CatalogSource,
) -> (Dataset, Option<FailKind>) {
    let mut d = measure::base_from_record(rec, Some(index));

    let meta = match client.meta(&rec.id) {
        Ok(m) => m,
        Err(e) => {
            d.detail_error = Some(e.to_string());
            return (d, Some(FailKind::of_error(&e)));
        }
    };
    // 三处都可能给「声明」，优先级写死在一处（`measure::pick_declaration`）：
    // 外部目录 > 详情接口 > 样例表头。不写死就会随调用顺序变——同一批数据前后
    // 两次跑出不同的 declaredSource，而那个字段正是读者判断「有没有得比」的唯一依据。
    let (cols, origin) = measure::pick_declaration(
        client.declared_fields(&rec.id),
        &meta.columns,
        client.declared_origin(),
    );
    measure::apply_meta(&mut d, &meta, &cols, origin);

    // 平台标志只记不判：`has_preview` 忠实保留「平台怎么说」（前端据此区分
    // 平台接口与实拿数据），但「有没有样例」必须看实际能不能取到数据行。
    // 2026-12-07 实测：3706 个 `hasPreviewData=0` 的 id 里 3576 个（96.5%）
    // 调预览接口能拿到 1 表头 + 5 数据行——只信标志会把它们全判成 empty，
    // 样例覆盖率假性暴跌触发跑批不可信。需求 §4.5 本来就要求「标志 == 1
    // **且**预览返回表头」两个条件，旧代码在第一个条件不满足时就提前返回，
    // 等于把 AND 实现成了短路。这里补上被漏掉的第二次探测。
    let table = match client.rows(&rec.id, PREVIEW_SIZE) {
        Ok(t) => t,
        Err(e) => {
            d.preview_error = Some(e.to_string());
            return (d, Some(FailKind::of_error(&e)));
        }
    };
    // 「表为空 / 表头一列都没有」是失败（整批要能看出跑不完）；「只有表头」是事实，
    // 读者需要看到它，而不是让它悄悄把整批变成「跑不完」。三种结局由
    // `measure_table` 分，判据只有那一处（实时模式在浏览器里走的是同一份）。
    match measure::measure_table(&mut d, &cols, &table) {
        measure::TableOutcome::Nothing => (d, Some(FailKind::Empty)),
        measure::TableOutcome::HeaderOnly | measure::TableOutcome::WithRows => (d, None),
    }
}

/// 读回 items.jsonl；**坏行报错，不跳过**。
///
/// 以前是 `filter_map(.. .ok())`：一行 JSON 坏了就静默丢掉。后果不是「少一行」，
/// 是**这批的条数悄悄变小**——2 万条里坏 3 行，聚合报 24,319，没人看得出；
/// 全坏就是 0 条，而 0 条在页面上长得跟「没问题」一样（T038）。
/// 现在把行号报出来：坏了就修，不带着残缺去聚合。
pub fn read_items(path: &str) -> Result<Vec<Dataset>> {
    let text = fs::read_to_string(path).map_err(Error::Io)?;
    let mut out = Vec::new();
    let mut bad: Vec<usize> = Vec::new();
    for (i, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        match serde_json::from_str::<Dataset>(line) {
            Ok(d) => out.push(d),
            Err(_) => bad.push(i + 1),
        }
    }
    if !bad.is_empty() {
        let at = bad
            .iter()
            .take(3)
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join(" / ");
        return Err(Error::Unusable(format!(
            "{path} 有 {} 行读不成记录（第 {at} 行…）。\
             静默跳过会让这批的条数悄悄变少，0 条又长得像「全部通过」——\
             修好文件或重跑，不要带着残缺行去聚合。",
            bad.len()
        )));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{DatasetMeta, DeclaredOrigin, SourceKind};

    // ---- T038：目录 0 条不落产物 ----

    /// 一个「一条都不返回」的源：模拟接口安静地回了空目录。
    /// 这类失败最像成功——所以必须在落盘前拒。
    struct EmptyCatalog;

    impl CatalogSource for EmptyCatalog {
        fn platform(&self) -> &str {
            "空目录测试源"
        }
        fn catalog_page(&self, _current: usize) -> Result<(usize, usize, Vec<CatalogRecord>)> {
            Ok((0, 0, vec![]))
        }
        fn catalog_all(&self, _threads: usize) -> Result<Vec<CatalogRecord>> {
            Ok(vec![])
        }
        fn meta(&self, _id: &str) -> Result<DatasetMeta> {
            unreachable!("空目录不该走到逐条体检")
        }
        fn rows(&self, _id: &str, _size: usize) -> Result<Vec<Vec<String>>> {
            unreachable!("空目录不该走到逐条体检")
        }
        fn rows_from_raw(&self, _raw: &[u8]) -> Result<Vec<Vec<String>>> {
            unreachable!("空目录不该走到逐条体检")
        }
        fn detail_raw(&self, _id: &str) -> Result<Vec<u8>> {
            unreachable!("空目录不该走到逐条体检")
        }
        fn preview_raw(&self, _id: &str, _size: usize) -> Result<Vec<u8>> {
            unreachable!("空目录不该走到逐条体检")
        }
    }

    #[test]
    fn an_empty_catalog_is_refused_before_anything_is_written() {
        let dir = crate::testtmp::TmpDir::new("audit-empty-catalog");
        let opts = AuditOptions {
            threads: 2,
            limit: 10,
            out_dir: dir.to_string_lossy().into_owned(),
            ids: None,
            resume: false,
            allow_thin_catalog: false,
        };
        let err = match audit(&opts, &EmptyCatalog) {
            Ok(_) => panic!("空目录被当成一次成功的体检"),
            Err(e) => e,
        };
        assert!(matches!(err, Error::Unusable(_)), "要归到「不可用」：{err}");
        assert!(err.to_string().contains("目录 0 条"), "要点名成因：{err}");
        for f in ["items.jsonl", "catalog_snapshot.json", "run.json"] {
            assert!(!dir.join(f).exists(), "拒了就不该留下 {f}");
        }
    }

    // ---- 目录降级：时间戳被抽掉的目录要在开跑前拒掉 ----

    /// 一个「条数够多、但只有前几条带时间戳」的源，形如平台降级时的目录。
    struct ThinCatalog {
        n: usize,
        with_time: usize,
        /// 源类型：在线源说「目录降级」，本地源说「缺条目自己的时间字段」。
        kind: SourceKind,
    }

    impl CatalogSource for ThinCatalog {
        fn platform(&self) -> &str {
            "降级测试源"
        }
        fn source_kind(&self) -> SourceKind {
            self.kind
        }
        fn catalog_page(&self, _current: usize) -> Result<(usize, usize, Vec<CatalogRecord>)> {
            Ok((self.n, 1, Vec::new()))
        }
        fn catalog_all(&self, _threads: usize) -> Result<Vec<CatalogRecord>> {
            Ok((0..self.n)
                .map(|i| CatalogRecord {
                    id: format!("id{i:03}"),
                    source_name: format!("数据集{i}"),
                    update_time: (i < self.with_time).then(|| "2025-06-09 08:27:49".to_string()),
                    ..Default::default()
                })
                .collect())
        }
        fn meta(&self, _id: &str) -> Result<DatasetMeta> {
            Ok(DatasetMeta {
                columns: vec!["字段一".to_string()],
                has_preview: true,
                description_len: 12,
            })
        }
        fn rows(&self, _id: &str, _size: usize) -> Result<Vec<Vec<String>>> {
            Ok(vec![vec!["字段一".to_string()], vec!["值".to_string()]])
        }
        fn rows_from_raw(&self, _raw: &[u8]) -> Result<Vec<Vec<String>>> {
            Ok(vec![vec!["字段一".to_string()], vec!["值".to_string()]])
        }
        fn detail_raw(&self, _id: &str) -> Result<Vec<u8>> {
            Ok(b"{}".to_vec())
        }
        fn preview_raw(&self, _id: &str, _size: usize) -> Result<Vec<u8>> {
            Ok(b"{}".to_vec())
        }
    }

    /// 30 条里只有 3 条带时间戳：滞后指标会在这一小撮上算，必须拒。
    ///
    /// 拒在写完目录快照之后：快照留着能复查「那一份目录到底什么样」，
    /// 落半份 items 才是真正难查的东西。
    #[test]
    fn a_thin_catalog_is_refused_before_any_detail_is_crawled() {
        let dir = crate::testtmp::TmpDir::new("audit-thin-catalog");
        let opts = opts_for(&dir.to_string_lossy(), 0, false);
        let err = match audit(
            &opts,
            &ThinCatalog {
                n: 30,
                with_time: 3,
                kind: SourceKind::RemoteApi,
            },
        ) {
            Ok(_) => panic!("九成没有时间戳的目录被当成可用批次"),
            Err(e) => e,
        };
        assert!(matches!(err, Error::Unusable(_)), "要归到「不可用」：{err}");
        let text = err.to_string();
        assert!(text.contains("目录降级"), "要点名成因：{text}");
        assert!(text.contains("30 条里只有 3 条"), "要把数报出来：{text}");
        assert!(text.contains("--allow-thin-catalog"), "要给逃生口：{text}");
        assert!(!dir.join("items.jsonl").exists(), "一条详情都不该抓");
    }

    /// 显式放行时照跑：来源本身就不带时间戳是合法情况。
    #[test]
    fn a_thin_catalog_runs_when_explicitly_allowed() {
        let dir = crate::testtmp::TmpDir::new("audit-thin-allowed");
        let mut opts = opts_for(&dir.to_string_lossy(), 0, false);
        opts.allow_thin_catalog = true;
        let o = audit(
            &opts,
            &ThinCatalog {
                n: 30,
                with_time: 3,
                kind: SourceKind::RemoteApi,
            },
        )
        .expect("放了行还拒，逃生口等于没有");
        assert_eq!(o.audited, 30);
    }

    /// 小目录不判：三五个 fixture 说「九成没时间戳」没有统计意义。
    #[test]
    fn a_small_catalog_is_not_judged() {
        let dir = crate::testtmp::TmpDir::new("audit-small-catalog");
        let opts = opts_for(&dir.to_string_lossy(), 0, false);
        let o = audit(
            &opts,
            &ThinCatalog {
                n: 5,
                with_time: 0,
                kind: SourceKind::LocalFile,
            },
        )
        .expect("小目录被覆盖率闸门拦住了");
        assert_eq!(o.audited, 5);
    }

    /// 本地文件源同样拒跑（薄样本上的滞后指标照样不可信），但成因与出路必须说对：
    /// 没有目录接口可降级，要补的是条目自己的时间字段。
    #[test]
    fn a_thin_local_catalog_is_refused_with_the_local_cause() {
        let dir = crate::testtmp::TmpDir::new("audit-thin-local");
        let opts = opts_for(&dir.to_string_lossy(), 0, false);
        let err = match audit(
            &opts,
            &ThinCatalog {
                n: 30,
                with_time: 3,
                kind: SourceKind::LocalFile,
            },
        ) {
            Ok(_) => panic!("本地源九成没有时间戳也被当成可用批次"),
            Err(e) => e,
        };
        assert!(matches!(err, Error::Unusable(_)), "要归到「不可用」：{err}");
        let text = err.to_string();
        assert!(text.contains("本地文件源缺时间字段"), "要点名成因：{text}");
        assert!(!text.contains("目录降级"), "本地源没有接口可降级：{text}");
        assert!(
            !text.contains("平台恢复"),
            "等平台恢复对本地源没有意义：{text}"
        );
        assert!(text.contains("30 条里只有 3 条"), "要把数报出来：{text}");
        assert!(text.contains("--allow-thin-catalog"), "要给逃生口：{text}");
        assert!(!dir.join("items.jsonl").exists(), "一条详情都不该抓");
    }

    /// 在线源的措辞逐字不变：老批次与线上读者靠这句话认「目录降级」。
    #[test]
    fn a_thin_online_catalog_still_says_degradation() {
        let dir = crate::testtmp::TmpDir::new("audit-thin-online-wording");
        let opts = opts_for(&dir.to_string_lossy(), 0, false);
        let err = match audit(
            &opts,
            &ThinCatalog {
                n: 30,
                with_time: 3,
                kind: SourceKind::RemoteApi,
            },
        ) {
            Ok(_) => panic!("九成没有时间戳的目录被当成可用批次"),
            Err(e) => e,
        };
        let text = err.to_string();
        assert!(text.contains("目录降级"), "在线源仍是降级：{text}");
        assert!(
            text.contains("平台恢复后换了 `--out` 重抓"),
            "在线源仍给出路：{text}"
        );
        assert!(!text.contains("本地文件源"), "在线源不该提本地源：{text}");
    }

    // ---- 混源守卫：平台名对得上，源类型也要对得上 ----

    /// 平台名对得上、源类型不同：只比平台名时这道守卫等于没有。
    ///
    /// `fixture` / `csv` 的平台名是运行时给的，本地源完全可以叫成一个在线平台的名字。
    #[test]
    fn mixing_a_local_source_into_an_online_batch_is_refused() {
        let dir = crate::testtmp::TmpDir::new("audit-mixed-kind");
        fs::write(
            dir.join("run.json"),
            r#"{"platform":"本地源类型测试源","sourceKind":"remote-api"}"#,
        )
        .unwrap();
        let err = check_source_matches_run(&dir.to_string_lossy(), &LocalFileSource)
            .expect_err("同名但不同类的源必须拒");
        let text = err.to_string();
        assert!(text.contains("remote-api"), "要报出记的是哪类：{text}");
        assert!(text.contains("local-file"), "要报出当前是哪类：{text}");
    }

    /// 源类型一致就放行：同一类源续跑 / 取证据是常态。
    #[test]
    fn the_same_kind_is_allowed() {
        let dir = crate::testtmp::TmpDir::new("audit-same-kind");
        fs::write(
            dir.join("run.json"),
            r#"{"platform":"本地源类型测试源","sourceKind":"local-file"}"#,
        )
        .unwrap();
        check_source_matches_run(&dir.to_string_lossy(), &LocalFileSource).expect("同类源不该被拦");
    }

    /// 老批次没记 `sourceKind`：只比平台名，不替它猜。
    #[test]
    fn an_old_batch_without_source_kind_is_still_allowed() {
        let dir = crate::testtmp::TmpDir::new("audit-old-batch-kind");
        fs::write(dir.join("run.json"), r#"{"platform":"本地源类型测试源"}"#).unwrap();
        check_source_matches_run(&dir.to_string_lossy(), &LocalFileSource)
            .expect("老批次没记 sourceKind 时只比平台名");
    }

    /// 平台名不同仍然拒：源类型那层是**追加**的，不是替掉原来那层。
    #[test]
    fn another_platform_is_still_refused() {
        let dir = crate::testtmp::TmpDir::new("audit-other-platform");
        fs::write(
            dir.join("run.json"),
            r#"{"platform":"别的平台","sourceKind":"local-file"}"#,
        )
        .unwrap();
        let err = check_source_matches_run(&dir.to_string_lossy(), &LocalFileSource)
            .expect_err("平台名不同必须拒");
        assert!(err.to_string().contains("别的平台"), "要点名：{err}");
    }

    // ---- 源类型：run.json 要如实记下这批是本地文件还是在线接口 ----

    /// 一个声明自己是**本地文件**的最小源：只用来验 `run.json` 记下了 `sourceKind`。
    ///
    /// 为什么单独造一个而不是改 `FakeSet`：默认实现是 `RemoteApi`，要验「覆盖之后
    /// 真的写进产物」就必须有一个显式覆盖的源。
    struct LocalFileSource;

    impl CatalogSource for LocalFileSource {
        fn platform(&self) -> &str {
            "本地源类型测试源"
        }
        fn source_kind(&self) -> SourceKind {
            SourceKind::LocalFile
        }
        fn catalog_page(&self, _current: usize) -> Result<(usize, usize, Vec<CatalogRecord>)> {
            Ok((1, 1, self.catalog_all(1)?))
        }
        fn catalog_all(&self, _threads: usize) -> Result<Vec<CatalogRecord>> {
            Ok(vec![CatalogRecord {
                id: "id000".into(),
                source_name: "数据集".into(),
                ..Default::default()
            }])
        }
        fn meta(&self, _id: &str) -> Result<DatasetMeta> {
            Ok(DatasetMeta {
                columns: vec!["字段一".to_string()],
                has_preview: true,
                description_len: 12,
            })
        }
        fn rows(&self, _id: &str, _size: usize) -> Result<Vec<Vec<String>>> {
            Ok(vec![vec!["字段一".to_string()], vec!["值".to_string()]])
        }
        fn rows_from_raw(&self, _raw: &[u8]) -> Result<Vec<Vec<String>>> {
            self.rows("x", 10)
        }
        fn detail_raw(&self, _id: &str) -> Result<Vec<u8>> {
            Ok(b"{}".to_vec())
        }
        fn preview_raw(&self, _id: &str, _size: usize) -> Result<Vec<u8>> {
            Ok(b"{}".to_vec())
        }
    }

    /// `run.json` 必须记下源类型：聚合阶段靠它决定「大批缺 updateTime」往哪归因，
    /// 本地文件源没有目录接口可降级。字段缺了只能按老批次处理（两种可能都写出来）。
    #[test]
    fn run_json_records_whether_the_source_is_a_local_file() {
        let local = crate::testtmp::TmpDir::new("audit-source-kind-local");
        let out = local.to_string_lossy().into_owned();
        audit(&opts_for(&out, 0, false), &LocalFileSource).expect("本地源应能跑完");
        let run: Value =
            serde_json::from_str(&fs::read_to_string(format!("{out}/run.json")).unwrap()).unwrap();
        assert_eq!(
            run["sourceKind"].as_str(),
            Some("local-file"),
            "本地源必须如实记成 local-file：{run}"
        );

        // 不覆盖的源走默认实现：浙江与 hzdata 都是在线接口。
        let remote = crate::testtmp::TmpDir::new("audit-source-kind-remote");
        let out = remote.to_string_lossy().into_owned();
        audit(&opts_for(&out, 0, false), &FakeSet { ids: vec!["a"] }).expect("在线源应能跑完");
        let run: Value =
            serde_json::from_str(&fs::read_to_string(format!("{out}/run.json")).unwrap()).unwrap();
        assert_eq!(
            run["sourceKind"].as_str(),
            Some("remote-api"),
            "默认实现必须是 remote-api：{run}"
        );
    }

    // ---- T054：续跑按 ID 跳过，不按位置 ----

    /// 一个「目录固定、能随时换顺序」的源。
    ///
    /// 换顺序不是刁难：接口按更新时间排序，两次请求之间目录挪位很常见。
    /// 按位置跳过时，一次挪位就会「重复体检一批、漏掉另一批」，而条数看着还对得上。
    struct FakeSet {
        ids: Vec<&'static str>,
    }

    impl FakeSet {
        fn records(&self) -> Vec<CatalogRecord> {
            self.ids
                .iter()
                .map(|id| CatalogRecord {
                    id: (*id).to_string(),
                    source_name: format!("数据集{id}"),
                    ..Default::default()
                })
                .collect()
        }
    }

    impl CatalogSource for FakeSet {
        fn platform(&self) -> &str {
            "续跑测试源"
        }
        fn catalog_page(&self, _current: usize) -> Result<(usize, usize, Vec<CatalogRecord>)> {
            Ok((self.ids.len(), 1, self.records()))
        }
        fn catalog_all(&self, _threads: usize) -> Result<Vec<CatalogRecord>> {
            Ok(self.records())
        }
        fn meta(&self, _id: &str) -> Result<DatasetMeta> {
            Ok(DatasetMeta {
                columns: vec!["字段一".to_string()],
                has_preview: true,
                description_len: 12,
            })
        }
        fn rows(&self, _id: &str, _size: usize) -> Result<Vec<Vec<String>>> {
            Ok(vec![vec!["字段一".to_string()], vec!["值".to_string()]])
        }
        fn rows_from_raw(&self, _raw: &[u8]) -> Result<Vec<Vec<String>>> {
            Ok(vec![vec!["字段一".to_string()], vec!["值".to_string()]])
        }
        fn detail_raw(&self, _id: &str) -> Result<Vec<u8>> {
            Ok(b"{}".to_vec())
        }
        fn preview_raw(&self, _id: &str, _size: usize) -> Result<Vec<u8>> {
            Ok(b"{}".to_vec())
        }
    }

    fn opts_for(out: &str, limit: usize, resume: bool) -> AuditOptions {
        AuditOptions {
            threads: 1,
            limit,
            out_dir: out.to_string(),
            ids: None,
            resume,
            allow_thin_catalog: false,
        }
    }

    /// 目录变了顺序，续跑仍只跑没做过的那条。
    /// 按位置跳过的实现这里会「跳过 c、重复体检 a」，条数还是 3——错得没有声音。
    #[test]
    fn resume_skips_finished_ids_even_when_the_catalog_changed_order() {
        let dir = crate::testtmp::TmpDir::new("audit-resume-by-id");
        let out = dir.to_string_lossy().into_owned();

        let first = FakeSet {
            ids: vec!["a", "b", "c"],
        };
        assert_eq!(audit(&opts_for(&out, 2, false), &first).unwrap().audited, 2);

        // 第二轮：同参数、同源，只是目录顺序变成 c、a、b。
        let second = FakeSet {
            ids: vec!["c", "a", "b"],
        };
        let r = audit(&opts_for(&out, 2, true), &second).unwrap();
        assert_eq!(r.audited, 1, "只该跑 c 这一条");

        let items = read_items(&format!("{out}/items.jsonl")).unwrap();
        let mut ids: Vec<&str> = items.iter().map(|d| d.id.as_str()).collect();
        ids.sort_unstable();
        assert_eq!(ids, vec!["a", "b", "c"], "三个 ID 各一条，不许重复");
        assert_eq!(
            fs::read_to_string(format!("{out}/done.txt"))
                .unwrap()
                .trim(),
            "3"
        );

        // `run.json` 记的是「这批怎么来的」：续跑过就必须说续跑过。
        let run: Value =
            serde_json::from_str(&fs::read_to_string(format!("{out}/run.json")).unwrap()).unwrap();
        assert_eq!(run["resume"], true, "续跑之后 run.json 还写着没续跑");
    }

    /// 换了 `--limit` 的「续跑」不是续跑，是把两批拼起来。
    #[test]
    fn resuming_with_a_different_limit_is_refused_before_writing() {
        let dir = crate::testtmp::TmpDir::new("audit-resume-diff-limit");
        let out = dir.to_string_lossy().into_owned();
        let source = FakeSet {
            ids: vec!["a", "b", "c"],
        };
        audit(&opts_for(&out, 2, false), &source).unwrap();

        let err = match audit(&opts_for(&out, 3, true), &source) {
            Ok(_) => panic!("换了 --limit 的续跑被放行了"),
            Err(e) => e,
        };
        assert!(matches!(err, Error::Unusable(_)), "要归到「不可用」：{err}");
        assert!(err.to_string().contains("另一批"), "要点名成因：{err}");
        assert!(
            err.to_string().contains("--limit 上一轮 2 条、这一轮 3 条"),
            "要报出两边各是多少：{err}"
        );
        assert_eq!(
            read_items(&format!("{out}/items.jsonl")).unwrap().len(),
            2,
            "拒了就不该多写一条"
        );
    }

    /// 全都做完了再续跑：不写 items、不动账本，但必须出声。
    /// 静默返回 0 条会被下游读成「这一轮什么都没查到」。
    #[test]
    fn resuming_a_finished_batch_writes_nothing_and_says_so() {
        let dir = crate::testtmp::TmpDir::new("audit-resume-finished");
        let out = dir.to_string_lossy().into_owned();
        let source = FakeSet {
            ids: vec!["a", "b"],
        };
        assert_eq!(
            audit(&opts_for(&out, 2, false), &source).unwrap().audited,
            2
        );

        let r = audit(&opts_for(&out, 2, true), &source).unwrap();
        assert_eq!(r.audited, 0, "没有新条目就不该写东西");
        assert_eq!(read_items(&format!("{out}/items.jsonl")).unwrap().len(), 2);
        assert_eq!(
            fs::read_to_string(format!("{out}/done.txt"))
                .unwrap()
                .trim(),
            "2"
        );
    }

    /// 断点前后产物一致：一次跑完 vs 中途断掉再续跑，`items.jsonl` **逐字节**相同。
    ///
    /// 这条把两件事一起钉住：跳过按 ID 判（不会重复写一行），序号接着账本编号
    /// （续跑那行的 `i` 与一次跑完时相同）。任何一条松了，字节就会不一样。
    #[test]
    fn a_resumed_batch_lands_the_same_bytes_as_an_uninterrupted_one() {
        let dir = crate::testtmp::TmpDir::new("audit-resume-bytes");
        let out = dir.to_string_lossy().into_owned();
        let source = FakeSet {
            ids: vec!["a", "b", "c"],
        };
        audit(&opts_for(&out, 3, false), &source).unwrap();
        let whole = fs::read(format!("{out}/items.jsonl")).unwrap();

        // 模拟「第三行没落盘就被杀」：items 少一行、账本跟着少一条。
        // 这正是 T035 修的断电场景，续跑必须能把丢掉的那条补齐，且不留痕迹。
        let text = String::from_utf8(whole.clone()).unwrap();
        let first_two: String = text.lines().take(2).map(|l| format!("{l}\n")).collect();
        fs::write(format!("{out}/items.jsonl"), &first_two).unwrap();
        fs::write(format!("{out}/done.txt"), b"2").unwrap();

        assert_eq!(audit(&opts_for(&out, 3, true), &source).unwrap().audited, 1);
        let resumed = fs::read_to_string(format!("{out}/items.jsonl")).unwrap();
        assert_eq!(
            resumed,
            String::from_utf8(whole).unwrap(),
            "续跑写出来的 items.jsonl 与一次跑完不一致"
        );
    }

    // ---- T038：坏行要点名，不能静默跳过 ----

    /// 一行坏 JSON 以前会被 `filter_map(..ok())` 静默吞掉：条数悄悄变少，
    /// 全坏就是 0 条，而 0 条在页面上长得像「没问题」。
    #[test]
    fn a_line_that_is_not_a_record_is_named_instead_of_dropped() {
        let f = crate::testtmp::TmpFile::new("items-bad", "items.jsonl");
        f.write_str("{\"id\":\"ok-1\"}\nnot json\n{\"id\":\"ok-2\"}\n");
        let err = read_items(f.to_str().unwrap()).unwrap_err().to_string();
        assert!(err.contains("第 2 行"), "要点名坏行行号：{err}");
        assert!(err.contains("1 行读不成记录"), "要报出坏了几行：{err}");
    }

    /// 空文件由读取层照常返回空——「空批次要不要拒」是聚合层的决定
    /// （`aggregate` 里拒），读取层不该替它决定，也不该 panic。
    #[test]
    fn an_empty_file_reads_as_no_items() {
        let f = crate::testtmp::TmpFile::new("items-empty", "items.jsonl");
        f.write_str("\n\n");
        assert!(read_items(f.to_str().unwrap()).unwrap().is_empty());
    }

    /// 一个只会回固定答案的桩：用来把优先级钉在 `audit_one` 这个真实入口上。
    struct Stub {
        baseline: Option<Vec<String>>,
        origin: DeclaredOrigin,
        meta: DatasetMeta,
    }

    impl CatalogSource for Stub {
        fn platform(&self) -> &str {
            "stub"
        }
        fn catalog_page(&self, _current: usize) -> Result<(usize, usize, Vec<CatalogRecord>)> {
            Ok((0, 0, vec![]))
        }
        fn catalog_all(&self, _threads: usize) -> Result<Vec<CatalogRecord>> {
            Ok(vec![])
        }
        fn meta(&self, _id: &str) -> Result<DatasetMeta> {
            Ok(self.meta.clone())
        }
        fn declared_fields(&self, _id: &str) -> Option<Vec<String>> {
            self.baseline.clone()
        }
        fn declared_origin(&self) -> DeclaredOrigin {
            self.origin
        }
        fn rows(&self, _id: &str, _size: usize) -> Result<Vec<Vec<String>>> {
            Ok(vec![
                vec!["序号".into(), "名称".into()],
                vec!["1".into(), "甲".into()],
            ])
        }
        fn rows_from_raw(&self, _raw: &[u8]) -> Result<Vec<Vec<String>>> {
            self.rows("x", 10)
        }
        fn detail_raw(&self, _id: &str) -> Result<Vec<u8>> {
            Ok(b"{}".to_vec())
        }
        fn preview_raw(&self, _id: &str, _size: usize) -> Result<Vec<u8>> {
            Ok(b"{}".to_vec())
        }
    }

    fn stub_meta() -> DatasetMeta {
        DatasetMeta {
            columns: vec!["序号".into(), "名称".into()],
            has_preview: true,
            description_len: 42,
        }
    }

    fn audit_with(baseline: Option<Vec<String>>, origin: DeclaredOrigin) -> Dataset {
        let src = Stub {
            baseline,
            origin,
            meta: stub_meta(),
        };
        let rec = CatalogRecord {
            id: "S1".into(),
            source_name: "数据集甲".into(),
            ..Default::default()
        };
        audit_one(&rec, 0, &src).0
    }

    /// 桩源：按 `mode` 决定在第几层失败，用来分别造三类失败。
    ///
    /// 为什么要构造而不是等真平台出错：真出错的批次无法复现，而「三类各自
    /// 计到了哪个数」是产物里要写死的契约。
    struct FailSource {
        mode: FailMode,
    }

    enum FailMode {
        Network,
        Shape,
        NoPreview,
        HeaderOnly,
    }

    impl CatalogSource for FailSource {
        fn platform(&self) -> &str {
            "fail-stub"
        }
        fn catalog_page(&self, _c: usize) -> crate::Result<(usize, usize, Vec<CatalogRecord>)> {
            Ok((0, 0, vec![]))
        }
        fn catalog_all(&self, _t: usize) -> crate::Result<Vec<CatalogRecord>> {
            Ok(vec![])
        }
        fn meta(&self, _id: &str) -> crate::Result<DatasetMeta> {
            match self.mode {
                FailMode::Network => Err(crate::Error::Http("连接被重置".into())),
                FailMode::Shape => Err(crate::Error::Other("detail 里没有 result 字段".into())),
                FailMode::NoPreview => Ok(DatasetMeta {
                    columns: vec!["序号".into()],
                    has_preview: false,
                    description_len: 20,
                }),
                FailMode::HeaderOnly => Ok(DatasetMeta {
                    columns: vec!["序号".into()],
                    has_preview: true,
                    description_len: 20,
                }),
            }
        }
        fn rows(&self, _id: &str, _n: usize) -> crate::Result<Vec<Vec<String>>> {
            match self.mode {
                // 平台标志说没有，实拿也确实没有——这才是真的 empty。
                FailMode::NoPreview => Ok(vec![]),
                _ => Ok(vec![vec!["序号".into()]]),
            }
        }
        fn rows_from_raw(&self, _raw: &[u8]) -> crate::Result<Vec<Vec<String>>> {
            Ok(vec![vec!["序号".into()]])
        }
        fn detail_raw(&self, _id: &str) -> crate::Result<Vec<u8>> {
            Ok(b"{}".to_vec())
        }
        fn preview_raw(&self, _id: &str, _n: usize) -> crate::Result<Vec<u8>> {
            Ok(b"{}".to_vec())
        }
    }

    /// 平台标志为 0、但预览接口实际能拿到数据行——2026-12-07 发现的真实现象。
    /// 必须照实取数，不能因为标志为 0 就判 empty。
    struct FlagFalseButRowsPresent;

    impl CatalogSource for FlagFalseButRowsPresent {
        fn platform(&self) -> &str {
            "flag-false-but-rows"
        }
        fn catalog_page(&self, _c: usize) -> crate::Result<(usize, usize, Vec<CatalogRecord>)> {
            Ok((0, 0, vec![]))
        }
        fn catalog_all(&self, _t: usize) -> crate::Result<Vec<CatalogRecord>> {
            Ok(vec![])
        }
        fn meta(&self, _id: &str) -> crate::Result<DatasetMeta> {
            Ok(DatasetMeta {
                columns: vec!["序号".into(), "名称".into()],
                has_preview: false,
                description_len: 20,
            })
        }
        fn rows(&self, _id: &str, _n: usize) -> crate::Result<Vec<Vec<String>>> {
            Ok(vec![
                vec!["序号".into(), "名称".into()],
                vec!["1".into(), "甲".into()],
            ])
        }
        fn rows_from_raw(&self, _raw: &[u8]) -> crate::Result<Vec<Vec<String>>> {
            Ok(vec![])
        }
        fn detail_raw(&self, _id: &str) -> crate::Result<Vec<u8>> {
            Ok(b"{}".to_vec())
        }
        fn preview_raw(&self, _id: &str, _n: usize) -> crate::Result<Vec<u8>> {
            Ok(b"{}".to_vec())
        }
    }

    fn run_one(mode: FailMode) -> (Dataset, Option<FailKind>) {
        let rec = CatalogRecord {
            id: "S1".into(),
            source_name: "数据集甲".into(),
            ..Default::default()
        };
        audit_one(&rec, 0, &FailSource { mode })
    }

    /// 网络失败与形状失败必须分开：前者重跑可能就好，后者要改适配器。
    #[test]
    fn network_and_shape_failures_are_told_apart() {
        assert_eq!(run_one(FailMode::Network).1, Some(FailKind::Network));
        assert_eq!(run_one(FailMode::Shape).1, Some(FailKind::Shape));
    }

    /// 平台说「没有样例」是**数据缺**，不是抓取失败。
    ///
    /// 这条以前最容易被当成好消息：`failed == 0`，而实际上那批几乎没有样例。
    #[test]
    fn no_preview_is_counted_as_empty_not_as_success() {
        let (d, kind) = run_one(FailMode::NoPreview);
        assert_eq!(kind, Some(FailKind::Empty));
        assert_eq!(d.has_preview, 0);
    }

    /// 平台标志为 0 但实拿有数据：必须按实际取数，不能短路成 empty。
    /// 钉住 2026-12-07 那批 3706/3576 的假 empty——标志是「平台的话」，
    /// 数据行才是「实际拿到」，两者不一致时以实际为准。
    /// `has_preview` 必须继续保持 0（忠于平台标志），供 `no-preview` 检查项
    /// 与前端区分「平台说没有」；`sample_rows` 才记实拿。
    #[test]
    fn platform_flag_false_but_rows_present_is_not_empty() {
        let rec = CatalogRecord {
            id: "S1".into(),
            source_name: "数据集甲".into(),
            ..Default::default()
        };
        let (d, kind) = audit_one(&rec, 0, &FlagFalseButRowsPresent);
        assert_eq!(kind, None, "实拿有数据行就不算 empty");
        assert_eq!(d.has_preview, 0, "平台标志照实记 0，别被实拿覆盖");
        assert_eq!(d.sample_rows, 1);
        assert_eq!(d.sample_cols, 2);
    }

    /// 只有表头、没有数据行是**事实**（`preview-header-only`），不是失败：
    /// 算成失败会让一批本来正常的产物整体退出码变红，人就会去关掉这条检查。
    #[test]
    fn header_only_is_a_fact_not_a_failure() {
        let (d, kind) = run_one(FailMode::HeaderOnly);
        assert_eq!(kind, None, "表头-only 不该进失败计数");
        assert_eq!(d.sample_rows, 0);
        assert_eq!(d.sample_cols, 1);
    }

    /// 三类计数合起来等于原来那个笼统的 `failed`，别让两个数打脸。
    #[test]
    fn failure_classes_sum_to_the_old_single_counter() {
        let mut f = Failures::default();
        f.add(FailKind::Network);
        f.add(FailKind::Shape);
        f.add(FailKind::Empty);
        f.add(FailKind::Empty);
        assert_eq!(f.total(), 4);
        assert_eq!((f.network, f.shape, f.empty), (1, 1, 2));
    }

    /// 错误类型 → 类别：IO/Http 是网络，Json/Other 是形状。
    #[test]
    fn error_types_map_to_the_right_class() {
        use crate::Error;
        assert_eq!(
            FailKind::of_error(&Error::Http("x".into())),
            FailKind::Network
        );
        assert_eq!(
            FailKind::of_error(&Error::Io(std::io::Error::other("x"))),
            FailKind::Network
        );
        assert_eq!(
            FailKind::of_error(&Error::Other("x".into())),
            FailKind::Shape
        );
        let json: Error = serde_json::from_str::<serde_json::Value>("{oops")
            .unwrap_err()
            .into();
        assert_eq!(FailKind::of_error(&json), FailKind::Shape);
    }

    /// 真实入口也要走同一条优先级：`declaredSource` 是产物里唯一能自证的东西，
    /// 只在纯函数上正确、产物上写错，等于没修。
    #[test]
    fn audit_one_records_the_chosen_source() {
        let d = audit_with(
            Some(vec!["序号".into(), "名称".into()]),
            DeclaredOrigin::SampleHeader,
        );
        assert_eq!(d.declared_source.as_deref(), Some("catalog-csv"));
        assert_eq!(d.declared_cols, 2);
        assert!(d.missing_fields.is_empty() && d.extra_fields.is_empty());

        let d = audit_with(None, DeclaredOrigin::SampleHeader);
        assert_eq!(
            d.declared_source.as_deref(),
            Some("sample-header"),
            "没有独立声明却标成 catalog-csv，重言式会被当结论"
        );

        let d = audit_with(None, DeclaredOrigin::Detail);
        assert_eq!(d.declared_source.as_deref(), Some("detail"));
    }

    // ---- T009：目录快照版本化 ----

    fn rec(id: &str) -> serde_json::Value {
        serde_json::json!({"id": id, "name": id, "updateTime": "2026-11-01T00:00:00+08:00"})
    }

    /// 新格式读得出来，且条目字段还在（不是「解析成空表也算成功」）。
    #[test]
    fn a_versioned_snapshot_round_trips() {
        let text = serde_json::to_string(&json!({
            "schema": CATALOG_SCHEMA,
            "platform": "测试平台",
            "items": [rec("a"), rec("b")],
        }))
        .unwrap();
        let rows = parse_catalog_snapshot(&text).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, "a");
        assert_eq!(
            rows[1].update_time.as_deref(),
            Some("2026-11-01T00:00:00+08:00"),
            "滞后天数的唯一来源，不能丢"
        );
    }

    /// T009 之前的产物是裸数组，没有版本字段可读——按旧格式读，不报错。
    #[test]
    fn a_bare_array_snapshot_is_still_readable() {
        let text = serde_json::to_string(&vec![rec("a")]).unwrap();
        assert_eq!(parse_catalog_snapshot(&text).unwrap().len(), 1);
    }

    /// 认不得的版本必须报错：新格式改了字段含义，按旧口径读会看着正常、其实换口径。
    #[test]
    fn an_unknown_schema_version_is_refused() {
        let text = r#"{"schema":"assay-catalog/v9","items":[]}"#;
        let err = parse_catalog_snapshot(text).unwrap_err().to_string();
        assert!(err.contains("v9"), "报错要点名版本：{err}");
    }

    /// 坏 JSON 以前会安静地变成空表，然后「滞后天数」整列空白照常出报告。
    #[test]
    fn a_corrupt_snapshot_is_an_error_not_an_empty_table() {
        for bad in [
            "{ not json",
            "42",
            "\"abc\"",
            r#"{"schema":"assay-catalog/v1"}"#,
        ] {
            assert!(
                parse_catalog_snapshot(bad).is_err(),
                "不该把这一份读成空表：{bad}"
            );
        }
    }

    // ---- T035：产物原子写 ----

    /// 原子写的正常路径：目标被整份替换，目录里不留临时文件。
    #[test]
    fn write_atomic_replaces_the_file_and_leaves_no_temporary() {
        let dir = crate::testtmp::TmpDir::new("atomic-ok");
        let target = dir.join("run.json");
        fs::write(&target, b"old").unwrap();
        write_atomic(&target, b"new").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new");
        let leftovers: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains(".tmp-"))
            .collect();
        assert!(leftovers.is_empty(), "不该留下临时文件：{leftovers:?}");
    }

    /// 写不进去时：目标**原样不动**，临时文件也不留。
    ///
    /// 用一个同名目录把 rename 挡住——这是最容易造出来的失败，
    /// 而且它模拟的正是「写到一半发现落不了盘」。
    #[test]
    fn a_failed_write_leaves_the_old_artifact_and_no_temporary() {
        let dir = crate::testtmp::TmpDir::new("atomic-fail");
        let target = dir.join("done.txt");
        fs::create_dir(&target).unwrap();
        let err = write_atomic(&target, b"3").unwrap_err();
        assert!(!err.to_string().is_empty());
        assert!(target.is_dir(), "挡住它的目录不能被替换掉");
        let leftovers: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains(".tmp-"))
            .collect();
        assert!(leftovers.is_empty(), "失败也要清掉临时文件：{leftovers:?}");
    }

    /// 半行 + 账本落后：两条一起修。半行截掉（它不是记录），账本按实际行数改写。
    #[test]
    fn a_half_written_tail_is_cut_and_the_ledger_follows_the_data() {
        let dir = crate::testtmp::TmpDir::new("repair-progress");
        let jsonl = dir.join("items.jsonl");
        let done = dir.join("done.txt");
        fs::write(
            &jsonl,
            b"{\"id\":\"a\"}\n{\"id\":\"b\"}\n{\"id\":\"c\"}\n{\"id\":\"d",
        )
        .unwrap();
        fs::write(&done, b"1").unwrap();

        let (lines, repaired, cut) = repair_progress(&jsonl, &done).unwrap();
        assert_eq!(lines, 3, "只有三行是完整的");
        assert!(repaired, "账本与数据不一致时要报出来");
        assert!(cut, "截掉半行这件事也要报出来，不能悄悄做");
        assert_eq!(
            fs::read(&jsonl).unwrap(),
            b"{\"id\":\"a\"}\n{\"id\":\"b\"}\n{\"id\":\"c\"}\n",
            "半行要截掉，不能留给 read_items 去报「第 4 行读不成记录」"
        );
        assert_eq!(
            fs::read_to_string(&done).unwrap(),
            "3",
            "账本按数据修正，下次续跑才不会写出重复行"
        );
        // 第二次跑：已经一致了，不该再报「修正过」
        assert_eq!(repair_progress(&jsonl, &done).unwrap(), (3, false, false));
    }

    /// 一批要么整批进，要么整批不进：旧内容保留、顺序不变，空批次不碰文件。
    #[test]
    fn commit_batch_appends_a_whole_batch_or_nothing() {
        let dir = crate::testtmp::TmpDir::new("commit-batch");
        let jsonl = dir.join("items.jsonl");
        fs::write(&jsonl, b"{\"id\":\"old-1\"}\n").unwrap();

        let batch = vec![
            Dataset {
                id: "new-1".into(),
                ..Default::default()
            },
            Dataset {
                id: "new-2".into(),
                ..Default::default()
            },
        ];
        assert_eq!(commit_batch(&jsonl, &batch).unwrap(), 2);
        let text = fs::read_to_string(&jsonl).unwrap();
        let ids: Vec<&str> = text.lines().map(|l| l.split('"').nth(3).unwrap()).collect();
        assert_eq!(ids, vec!["old-1", "new-1", "new-2"], "顺序要保住：{text}");

        let before = fs::read(&jsonl).unwrap();
        assert_eq!(commit_batch(&jsonl, &[]).unwrap(), 0);
        assert_eq!(fs::read(&jsonl).unwrap(), before, "空批次不该改写文件");
    }

    // ---- T036：run.json 记全「怎么跑出来的」 ----

    /// 一条记录的源：用来跑通一次最小体检，专看 run.json。
    struct OneRecord;

    impl CatalogSource for OneRecord {
        fn platform(&self) -> &str {
            "run-json 测试源"
        }
        fn catalog_page(&self, _: usize) -> Result<(usize, usize, Vec<CatalogRecord>)> {
            Ok((
                1,
                1,
                vec![CatalogRecord {
                    id: "r-1".into(),
                    source_name: "示例".into(),
                    ..Default::default()
                }],
            ))
        }
        fn catalog_all(&self, _: usize) -> Result<Vec<CatalogRecord>> {
            Ok(vec![CatalogRecord {
                id: "r-1".into(),
                source_name: "示例".into(),
                ..Default::default()
            }])
        }
        fn meta(&self, _: &str) -> Result<DatasetMeta> {
            Ok(DatasetMeta {
                columns: vec!["序号".into()],
                has_preview: true,
                description_len: 4,
            })
        }
        fn rows(&self, _: &str, _: usize) -> Result<Vec<Vec<String>>> {
            Ok(vec![vec!["序号".into()], vec!["1".into()]])
        }
        fn rows_from_raw(&self, _: &[u8]) -> Result<Vec<Vec<String>>> {
            self.rows("x", 1)
        }
        fn detail_raw(&self, _: &str) -> Result<Vec<u8>> {
            Ok(b"{}".to_vec())
        }
        fn preview_raw(&self, _: &str, _: usize) -> Result<Vec<u8>> {
            Ok(b"{}".to_vec())
        }
    }

    #[test]
    fn run_json_records_how_the_run_was_made() {
        let dir = crate::testtmp::TmpDir::new("run-json-params");
        let opts = AuditOptions {
            threads: 3,
            limit: 1,
            out_dir: dir.to_string_lossy().into_owned(),
            ids: None,
            resume: false,
            allow_thin_catalog: false,
        };
        audit(&opts, &OneRecord).expect("最小体检要能跑通");
        let text = fs::read_to_string(dir.join("run.json")).unwrap();
        let v: Value = serde_json::from_str(&text).unwrap();

        // 缺一项，复核者就得回头问人「这跑的是哪一版、按什么参数」。
        for k in [
            "schema",
            "capturedAt",
            "platform",
            "catalogTotal",
            "limit",
            "threads",
            "resume",
            "ids",
            "engine",
        ] {
            assert!(v.get(k).is_some(), "run.json 缺 {k}：{text}");
        }
        assert_eq!(v["limit"], 1);
        assert_eq!(v["threads"], 3);
        assert_eq!(v["resume"], false);
        assert!(
            v["ids"].is_null(),
            "不按 ID 单取时写 null；空数组会被读成「查了 0 条」"
        );
        assert_eq!(
            v["engine"]["version"],
            env!("CARGO_PKG_VERSION"),
            "版本要能被产物自己说出来"
        );
        let commit = v["engine"]["commit"].as_str().unwrap();
        assert!(!commit.is_empty(), "commit 不许为空：{text}");
        assert_eq!(
            v["engine"]["checks"],
            crate::checks::fingerprint(),
            "规则指纹必须与当前规则表一致——阈值改了它就该变"
        );

        // 工具链（D109）：复核者要能从产物里读出「这些字节是哪版编译器编的」。
        let tc = &v["engine"]["toolchain"];
        for k in [
            "rustc",
            "target",
            "profile",
            "rustflags",
            "lockSha256",
            "lean",
        ] {
            assert!(
                tc.get(k).and_then(Value::as_str).is_some(),
                "engine.toolchain 缺 {k}：{text}"
            );
        }
        assert_eq!(
            tc["rustc"],
            crate::toolchain::current().rustc,
            "记下的必须是这份二进制自己的编译器"
        );
        assert_eq!(
            tc["lockSha256"],
            crate::toolchain::current().lock_sha256,
            "依赖集指纹要与当前构建一致"
        );
        assert_eq!(
            tc["lean"],
            crate::lean::locked_toolchain(),
            "证明用的 Lean 版本要与仓库锁定值一致"
        );
    }

    /// 按 ID 单取时，清单本身要进产物：只看条数判断不出查的是不是同一批。
    #[test]
    fn run_json_keeps_the_id_list_when_single_fetching() {
        let dir = crate::testtmp::TmpDir::new("run-json-ids");
        let opts = AuditOptions {
            threads: 1,
            limit: 0,
            out_dir: dir.to_string_lossy().into_owned(),
            ids: Some(vec!["r-1".into()]),
            resume: false,
            allow_thin_catalog: false,
        };
        audit(&opts, &OneRecord).expect("单取要能跑通");
        let v: Value =
            serde_json::from_str(&fs::read_to_string(dir.join("run.json")).unwrap()).unwrap();
        assert_eq!(v["ids"], serde_json::json!(["r-1"]));
    }
}
