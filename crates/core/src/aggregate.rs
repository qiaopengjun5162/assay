//! 聚合：items.jsonl + 目录快照 → summary.json / leaderboard.md / leaderboard_dept.md。
//!
//! 所有口径与旧版 `scripts/aggregate.py` 一致；对比测试直接拿真实产物核对数字。

use crate::model::{CatalogRecord, Dataset, DeptStat};
use crate::scoring::{classify, score};
use crate::Result;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

// 日期三元组（`Ymd`）、周期阈值、滞后天数等纯函数都在 `assay-judge::util`，
// 这里 re-export 回来——`crate::aggregate::Ymd` / `::lag_days` / `::cycle_threshold`
// 的既有调用点（含本文件的 `base_date_of`）一个都不用改。
pub use crate::util::{cycle_threshold, days_between, lag_days, parse_update_time, Ymd, BAD_CYCLE};

/// 这一批的基准日：**跑批那一刻**，来自 `run.json` 的 `capturedAt`。
///
/// 它原来是一个写死的常量 `NOW_YMD = (2026, 11, 14)`，理由是「数字必须能复现」。
/// 但复现要的是「同一份输入 → 同一份输出」，而常量比这更强也更错：它让**所有**
/// 批次都拿同一天当基准。另一批是 2026-12-05 抓的，却按 11-14 算滞后，于是
///
/// - 221 条的 `lagDays` 是负数（更新时间比基准日还晚），「距上次更新 -13 天」
///   这种话没有任何含义；
/// - 「超 90 天未更新」按 11-14 算是 2,381，按 12-05 算是 2,407，差了 26 条——
///   中间那三周里变旧的数据被当成还新着。
///
/// `capturedAt` 同样是**一批一个值、写下来就不再变**，所以复现性一点没丢：
/// 拿同一份 `items.jsonl` + 同一个 `run.json` 重跑，结论逐字相同。
///
/// 拿不到就报错，不退回任何缺省日期——缺了基准日，滞后天数根本无从谈起，
/// 猜一个等于给整份报告编数字。
pub fn base_date_of(run_json_path: &str) -> Result<Ymd> {
    let text = fs::read_to_string(run_json_path).map_err(|e| {
        crate::Error::Other(format!(
            "读不到这一批的 run.json（{run_json_path}）：{e}。\
             滞后天数要有基准日才算得出来，缺了就不算，不猜。"
        ))
    })?;
    let v: Value = serde_json::from_str(&text)
        .map_err(|e| crate::Error::Other(format!("{run_json_path} 不是合法 JSON：{e}")))?;
    let stamp = v["capturedAt"].as_str().unwrap_or("");
    parse_update_time(stamp).ok_or_else(|| {
        crate::Error::Other(format!(
            "{run_json_path} 的 capturedAt 是 {stamp:?}：这不是一个可解析的日期，\
             不能当基准日。滞后天数宁可不给，也不能对着一个猜出来的日期算。"
        ))
    })
}

pub fn load_catalog(path: &str) -> Result<Vec<CatalogRecord>> {
    if !Path::new(path).exists() {
        return Ok(Vec::new());
    }
    let text = fs::read_to_string(path)?;
    // 解析失败不再 `unwrap_or_default()`：把「格式不认识」变成空表，等于让
    // 时效性整块变空白却照常出报告。认两种形状（带版本 / 旧裸数组）的细节
    // 在 `audit::parse_catalog_snapshot`，这里只负责读盘。
    crate::audit::parse_catalog_snapshot(&text)
}

/// 有序计数：并列时按首次出现顺序，和 Python Counter 的 most_common 一致。
#[derive(Default)]
struct OrderedCount {
    order: Vec<String>,
    counts: HashMap<String, usize>,
}

impl OrderedCount {
    fn add(&mut self, key: String) {
        if !self.counts.contains_key(&key) {
            self.order.push(key.clone());
        }
        *self.counts.entry(key).or_insert(0) += 1;
    }

    fn most_common(&self, n: usize) -> Vec<(String, usize)> {
        let mut v: Vec<(usize, &String)> = self.order.iter().enumerate().collect();
        v.sort_by(|a, b| self.counts[b.1].cmp(&self.counts[a.1]).then(a.0.cmp(&b.0)));
        v.into_iter()
            .take(n)
            .map(|(_, k)| (k.clone(), self.counts[k]))
            .collect()
    }
}

/// 中位数。输入必须是**已排序**切片。
///
/// 偶数个取中间两个的平均，奇数个取正中。空输入返回 `None`——「没有样本」与
/// 「中位数是 0」必须能区分：前者在 JSON 里是 `null`，后者会画出一条假的
/// 「降到了 0」的曲线（不变量 11）。
fn median_sorted(xs: &[f64]) -> Option<f64> {
    let n = xs.len();
    if n == 0 {
        return None;
    }
    Some(if n % 2 == 1 {
        xs[n / 2]
    } else {
        (xs[n / 2 - 1] + xs[n / 2]) / 2.0
    })
}

/// 先排序再取中位数。给「手上是乱序 Vec」的调用点用。
///
/// 同一批数据既算中位数又算 P90 时别用这个——排序是 O(n log n)，
/// 两万条排两遍纯属浪费；先排一次再分别调 [`median_sorted`] 与 [`p90_index`]。
fn median(mut xs: Vec<f64>) -> Option<f64> {
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    median_sorted(&xs)
}

/// P90 的下标：`floor(0.9 × n)`，0-based。
///
/// **口径说明——别顺手「修」成 `ceil(0.9n) - 1`。** 两种写法只在 `0.9n` 恰好是整数
/// 时差一格（即 n 是 10 的倍数）；其余情况完全一致。已经发布过的 `summary.json`
/// 用的都是 `floor`，换定义会让新旧 `emptyRateP90` 不可比——和 D31「两把尺子画在
/// 一张图上」是同一类错。2026-11-30 那批的 n=19830 正好命中这个边界（floor 取
/// 17847，相邻秩取 17846），当时核对过两者落在同一档空值率上，所以数字没变过。
///
/// 越界不可能：n ≥ 1 时 `0.9n < n`，截断后必然 ≤ n-1。
fn p90_index(n: usize) -> usize {
    (n as f64 * 0.9) as usize
}

fn round4(x: f64) -> f64 {
    crate::util::round_to(x, 4)
}

/// 部门统计的 JSON 形状。**这是 `web/data.json` 里 `byDept` 的公开契约**。
///
/// `emptyAvg` 是派生值（`empty_sum / empty_n`），`DeptStat` 上那个同义字段标了
/// `skip_serializing`，所以只能在这里手算并插入。其余多词键（`all_empty` 等）
/// 仍是 snake_case：前端 `DeptRow` 只读 `n / stopped / mismatch / emptyAvg`，
/// 没人读的键不值得为风格统一去改结构体。
///
/// 公开是为了让 `tests/artifact_parity.rs` 能拿它跟**入库的** `web/data.json`
/// 对键名——那次事故是「代码改了 key，产物没重跑，前端加 alias 兜住」，
/// 于是发布的契约与代码的行为长期不是一回事，而没有任何检查会红。
///
/// # Errors
///
/// `DeptStat` 序列化失败时向上抛（字段都是标量，实际不会发生）。
pub fn dept_object(v: &DeptStat) -> Result<Value> {
    let mut obj = serde_json::to_value(v)?;
    if let Some(m) = obj.as_object_mut() {
        let avg = if v.empty_n > 0 {
            Some(round4(v.empty_sum / v.empty_n as f64))
        } else {
            None
        };
        m.insert("emptyAvg".into(), json!(avg));
    }
    Ok(obj)
}

/// 聚合清单标题。
///
/// 对外口径是「数据集目录 + 事实标记」，不叫榜、不叫问题分。文件名 `leaderboard.md`
/// 是历史产物名，保留以免断链，但标题必须跟主话一致。
/// 浙江是本项目的原生场景；其他数据源**不许顶这个地名**：用 qunmind 的新闻条目跑一遍，
/// 清单标题却印着「浙江」，读者第一眼就被误导。缺平台信息时用中性标题，不猜。
fn board_title(platform: Option<&str>) -> String {
    match platform {
        Some(p) if p.contains("浙江") => "浙江开放数据 · 数据集目录（前 50 条）".to_string(),
        Some(p) => format!("{p} · 数据集目录（前 50 条）"),
        None => "数据集目录（前 50 条）".to_string(),
    }
}

/// 目录文件头的三行：标题 / 来源·下载日期·免责 / 空行。
///
/// 为什么抽成函数：这三行是**对外承诺**（赛制数据协议第 5 节第 5 条），以前散在
/// 模板字符串里，改版式时少一行不会报错——免责声明就这么悄悄消失，而产物本身
/// 看起来一切正常。抽出来之后，缺行是编译错误或测试失败，不是「没人发现」。
///
/// `captured_at` 由调用方传：函数里不读时钟，否则快照测试一过今天就过期。
#[must_use]
pub fn board_header_lines(platform: Option<&str>, captured_at: &str) -> [String; 3] {
    [
        format!("# {}", board_title(platform)),
        format!(
            "> 数据来源：{}；下载日期：{}。成果由参赛者完成，不代表平台/主办方立场。",
            platform.unwrap_or("未标注平台"),
            captured_at
        ),
        String::new(),
    ]
}

/// 榜单「说明」单元格：字数，不足阈值时加标记。
///
/// 只印字数不标「不足」，读者无法解释「这一行声明列、样例列、空值率、全空列全都正常，
/// 凭什么排在问题榜第一」。阈值取自 `checks::DESC_MIN`，与检查项同源，不另写字面量。
fn desc_cell(len: usize) -> String {
    if len < crate::checks::DESC_MIN {
        format!("{len}（不足）")
    } else {
        len.to_string()
    }
}

/// 整批数据的「声明」是不是全部来自样例表头。
///
/// 全 `sample-header` 意味着「声明」和「实际」取自同一份表头，schema 三条规则
/// 恒为 0——那不是「字段一致」，是**没得比**。一条都没记录来源时返回 false
/// （不知道不等于重言式，别乱喊）。
#[must_use]
pub fn schema_tautology<'a>(origins: impl Iterator<Item = &'a str>) -> bool {
    let mut seen = false;
    for o in origins {
        seen = true;
        if o != crate::api::DeclaredOrigin::SampleHeader.as_str() {
            return false;
        }
    }
    seen
}

/// 从 `run.json` 读源类型。**只认 `sourceKind` 这一个键**：键名写错不会报错，
/// 只会静默退回「老批次」分支——所以键名由单测钉住。
fn source_kind_of(run: Option<&Value>) -> Option<&str> {
    run.and_then(|v| v["sourceKind"].as_str())
}

/// 「大批条目没有 updateTime」时该说哪一句。
///
/// 三种情况必须分开说，因为**排查方向完全不同**：
/// - 在线目录接口（`remote-api`）：缺时间戳多半是接口在降级，该按跑批不可信处理；
/// - 本地文件源（`local-file`，fixture / news / csv）：**没有接口可降级**，缺的是条目
///   自己的时间字段（news 的 `published_at`、CSV 的更新列），补字段重跑即可；
/// - 老批次没记 `sourceKind`：不能替它猜，两种可能都写出来。
///
/// 抽成纯函数是为了让三种措辞都能被单测钉住：这句话只在跑批时打一行、产物里不留痕，
/// 写错不会让任何门禁红——而它决定读者往哪个方向排查。`n == 0` 时不除零（调用点已用
/// `n > 0` 守着，这里只是不让这个函数变成陷阱）。
#[must_use]
fn update_time_warning(source_kind: Option<&str>, n: usize, with_time: usize) -> String {
    let pct = if n > 0 {
        with_time as f64 / n as f64 * 100.0
    } else {
        0.0
    };
    let head = format!(
        "⚠ 警告：{n} 条里只有 {with_time} 条带 updateTime（{pct:.1}%），\
         滞后中位数与「超 90 天」是在被削薄的样本上算的；"
    );
    match source_kind {
        Some("local-file") => format!(
            "{head}这一批是本地文件源（fixture / news / csv），没有目录接口可降级——\
             缺的是条目自己的时间字段（news 的 published_at、CSV 的更新列），补上再跑。\n  \
             这不是跑批不可信；但滞后指标仍只在薄样本上算得出，别拿它写基线。"
        ),
        Some("remote-api") => format!(
            "{head}目录接口多半正在降级。\n  \
             若同时看到样例覆盖率也塌，按跑批不可信处理，别写基线。"
        ),
        // 老批次（`run.json` 里没有这个字段）：两种可能都成立，不替它选一个。
        _ => format!(
            "{head}这一批的 run.json 没记 sourceKind（老批次），\
             分不清是目录接口降级还是条目本身没带时间字段。\n  \
             两种排查方向不同：本地文件源（fixture / news / csv）没有接口可降级，\
             要补的是条目自己的时间字段；在线源才该怀疑接口降级。别直接当成接口降级。"
        ),
    }
}

pub fn aggregate(items_path: &str, catalog_path: &str, out_dir: &str) -> Result<Value> {
    let items = crate::audit::read_items(items_path)?;

    // 0 条不产聚合（T038）。这里必须**拒**，不能照常输出：
    // `audited: 0` 配一排 `0`，读起来就是「一条问题都没有」，
    // 而事实是这次什么都没查。空批次要么是数据源没返回，要么是上游断了——
    // 两种都不该产出一份看起来干净的 summary。
    if items.is_empty() {
        return Err(crate::Error::Unusable(format!(
            "{items_path} 里一条记录都没有：没有数据就没有结论。\
             空批次不产 summary——`0 命中 / 0 占比` 会被读成「全部通过」，\
             而实际上是这次什么都没查。先确认数据源真的返回了条目，再重跑。"
        )));
    }

    let catalog = load_catalog(catalog_path)?;
    let by_id: HashMap<&str, &CatalogRecord> = catalog.iter().map(|r| (r.id.as_str(), r)).collect();

    // 榜单标题里的数据源名：`audit` 把它写进同目录的 `run.json`。
    // 不能写死「浙江」——换个源（比如公众号日报条目）跑出来的榜会顶着浙江地名，
    // 读者第一眼就被误导。缺这个字段的老批次退回中性标题，不猜。
    let run_json = Path::new(out_dir).join("run.json");
    let run = fs::read_to_string(&run_json)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok());
    let platform = run
        .as_ref()
        .and_then(|v| v["platform"].as_str().map(str::to_string));
    // 「下载日期」必须是**这轮实际抓取的时间**，不是报告生成的时间。
    // 拿不到 `capturedAt` 才退回当前时间——把生成日印成下载日是产物在说假话。
    let captured_at = run
        .as_ref()
        .and_then(|v| v["capturedAt"].as_str())
        .map(str::to_string)
        .unwrap_or_else(crate::util::now_iso8601);
    // 源类型：在线目录接口还是本地文件。缺这个字段的是老批次——那时两种可能都要说，
    // 不替它猜（见 `update_time_warning`）。
    let source_kind = source_kind_of(run.as_ref());

    // 基准日同理，但**不允许缺**：数据源名缺了只是标题变中性，
    // 基准日缺了「几天没更新」就整个不存在。
    let base = base_date_of(&run_json.to_string_lossy())?;

    // 时效性。`lags` 只收「能算出天数」的条目，`timeliness` 记「能不能判逾期」——
    // 两个分母不是一回事（周期不认识时天数照样算得出），别把它们混成一个。
    let mut lags: Vec<i64> = Vec::new();
    for it in &items {
        let Some(ut) = by_id
            .get(it.id.as_str())
            .and_then(|r| r.update_time.as_deref())
        else {
            continue;
        };
        if let Some(d) = lag_days(ut, base) {
            lags.push(d.max(0));
        }
    }
    // 「逾期」的判定只在 `checks::Facts::overdue_verdict` 一处实现，账在这里记；
    // 不再自己写一遍 `d > limit`——两处各写一遍就是下一个分叉点。
    let timeliness = account_timeliness(&items, &by_id, base);

    let n = items.len();
    let with_preview: Vec<&Dataset> = items.iter().filter(|i| i.sample_rows > 0).collect();
    let rates: Vec<f64> = with_preview.iter().map(|i| i.empty_rate).collect();
    // 「结构对不上」的口径只有 `checks::schema_mismatch` 一处实现。
    // 原先这里手写三选一、`SchemaKind::is_mismatch()` 里手写两选一，
    // 两个数（1,284 / 1,256）谁先被用谁就错。
    let mismatch: Vec<&Dataset> = items
        .iter()
        .filter(|i| crate::checks::schema_mismatch(&crate::checks::Facts::of(i)))
        .collect();
    let stopped: Vec<&Dataset> = items
        .iter()
        .filter(|i| crate::checks::is_stopped_cycle(&i.cycle_str()))
        .collect();

    let mut kinds = OrderedCount::default();
    for it in &items {
        kinds.add(classify(it).as_str().to_string());
    }

    let mut cycles = OrderedCount::default();
    for it in &items {
        cycles.add(it.cycle_str());
    }

    // 部门维度（保持首次出现顺序，再按 n 降序稳定排序）
    let mut dept_order: Vec<String> = Vec::new();
    let mut dept_map: HashMap<String, DeptStat> = HashMap::new();
    for i in &items {
        let name = i
            .dept
            .as_deref()
            .unwrap_or("未知")
            .rsplit('/')
            .next()
            .unwrap_or("未知")
            .to_string();
        if !dept_map.contains_key(&name) {
            dept_order.push(name.clone());
        }
        let s = dept_map.entry(name).or_default();
        s.n += 1;
        if i.sample_rows > 0 {
            s.preview += 1;
            s.empty_sum += i.empty_rate;
            s.empty_n += 1;
        }
        if i.all_empty_cols > 0 {
            s.all_empty += 1;
        }
        if crate::checks::schema_mismatch(&crate::checks::Facts::of(i)) {
            s.mismatch += 1;
        }
        if i.desc_len < crate::checks::DESC_MIN {
            s.no_desc += 1;
        }
        if crate::checks::is_stopped_cycle(&i.cycle_str()) {
            s.stopped += 1;
        }
    }
    let mut dept_sorted: Vec<(&String, &DeptStat)> = dept_order
        .iter()
        .map(|k| (k, dept_map.get(k).unwrap()))
        .collect();
    dept_sorted.sort_by_key(|(_, s)| std::cmp::Reverse(s.n));

    // 中位数和 P90 用的是同一份排序结果：原来各 clone 一次、各排一次，
    // 2 万条时那次多余的排序是纯浪费（O(n log n) 跑两遍）。
    let mut sorted_rates = rates.clone();
    sorted_rates.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let empty_median = median_sorted(&sorted_rates);
    let p90 =
        (!sorted_rates.is_empty()).then(|| round4(sorted_rates[p90_index(sorted_rates.len())]));

    let mut by_dept = Map::new();
    for (k, v) in &dept_sorted {
        by_dept.insert((*k).clone(), dept_object(v)?);
    }

    // 「声明」全来自样例表头时，schema 三条的 0 命中是重言式。机器不喊，
    // 读的人只会看到「字段一致」——这是我们自己踩过的坑，必须让产物自己说出来。
    let tautology =
        schema_tautology(&mut items.iter().filter_map(|i| i.declared_source.as_deref()));
    if tautology {
        crate::ui::progress(format_args!(
            "⚠ 警告：这 {n} 条数据的「声明」全部来自样例表头——schema 三条规则的 0 命中是重言式（声明与实际同一份表头），不能当「字段一致」的结论。挂 --field-baseline 或换带字段定义的数据源再跑。"
        ));
    }
    // 「一份声明都没有」是**第三种**状态，不是「重言式为 false」。
    //
    // `tautology` 只对 `Some(origin)` 的条目判断；全为 `None` 时它是 false，
    // 于是「没有字段清单的批次」在 JSON 里看起来和「对照有效」一模一样。
    // 另一批 2,781 条正是这种情况：`schemaMismatch: 0`、`schemaTautology: false`，
    // 两项都漂亮，实际一个字段声明都没有。
    let no_basis = summary_declared_basis_is_empty(&items);
    if no_basis {
        crate::ui::progress(format_args!(
            "⚠ 警告：这 {n} 条数据没有任何字段清单声明——schema 三条规则的 0 命中是「没得比」（0/0），不是「字段全对」。"
        ));
    }

    // 时间戳大面积缺失时滞后指标不可信：先在跑批时喊一声，别等人去看 summary。
    // 阈值 90% 是「正常批次实测 99%+」的对侧，见 docs/bugfix/007。
    // 归因要分源：本地文件源没有目录接口可降级，把它说成「接口降级」会让读者去查
    // 一个不存在的接口（2026-12-11 实测：6 条 news 条目全无 updateTime，警告仍写
    // 「目录接口多半正在降级」）。
    if n > 0 && (lags.len() as f64) < n as f64 * 0.9 {
        crate::ui::progress(format_args!(
            "{}",
            update_time_warning(source_kind, n, lags.len())
        ));
    }

    let summary = json!({
        "audited": n,
        "withPreview": with_preview.len(),
        "emptyRateMean": (!rates.is_empty()).then(|| round4(rates.iter().sum::<f64>() / rates.len() as f64)),
        "emptyRateMedian": empty_median.map(round4),
        "emptyRateP90": p90,
        "emptyRateOver30": rates.iter().filter(|r| **r > crate::checks::EMPTY_RATE_HIGH).count(),
        "allEmptyColumnDatasets": items.iter().filter(|i| i.all_empty_cols > 0).count(),
        "schemaMismatch": mismatch.len(),
        "mismatchKinds": json_object(kinds.most_common(usize::MAX)),
        "noDescription": items.iter().filter(|i| i.desc_len < crate::checks::DESC_MIN).count(),
        "noColumnList": items.iter().filter(|i| i.declared_cols == 0).count(),
        // 「声明」从哪来，决定 schema 三条是否有意义。`sampleHeader` 计数 > 0
        // 就说明这批数据的「一致」是重言式（声明=样例表头本身），不能当结论。
        "declaredSource": json_object(
            items
                .iter()
                .filter_map(|i| i.declared_source.clone())
                .fold(OrderedCount::default(), |mut c, s| {
                    c.add(s);
                    c
                })
                .most_common(usize::MAX),
        ),
        // 对照是否退化成重言式。放进 summary 而不是只打日志：日志没人存，
        // 这个标记会跟着产物走，页面/报告/评审都能回头查。
        "schemaTautology": tautology,
        // 第三种状态：连声明都没有。`schemaTautology` 为 false 不代表「对照有效」，
        // 两个都要读——只看前者会把「没基准」当成「比过了」。
        "schemaNoBasis": no_basis,
        "stoppedUpdate": stopped.len(),
        // 滞后类指标只收「平台给了 `updateTime` 且能算出天数」的条目，这个数就是它的分母。
        // 单独成项是因为平台降级时会返回「页数条数都对、只有字段大面积空掉」的目录：
        // 那时滞后中位数看着像变好，实际是样本被削薄（2026-12-08 那批 82% 没有时间戳，
        // 中位滞后从 115 天变成 165 天）。见 docs/bugfix/007。
        "lagSampleCount": lags.len(),
        "lagSamplePct": (n > 0).then(|| round4(lags.len() as f64 / n as f64)),
        // 判定线跟着产物走：前端不依赖 core，拿不到这个常量，写副本就会分叉。
        // 三条一起读：`pct` 说「有多少」，`count` 说「多少条」，`floor` 说「多少算少」。
        "lagSampleFloor": crate::checks::MIN_UPDATE_TIME_RATIO,
        "lagMedianDays": median(lags.iter().map(|d| *d as f64).collect()).map(|m| m as i64),
        // 「超过」的语义与逾期判定共用 `checks::exceeds_days`：同一个「>」
        // 只写一次，边界（恰好 90 / 365 天不算超过）由规则对账表钉住。
        "lagOver90Days": lags
            .iter()
            .filter(|d| crate::checks::exceeds_days(**d, crate::checks::LAG_WARN_DAYS))
            .count(),
        "lagOver365Days": lags
            .iter()
            .filter(|d| crate::checks::exceeds_days(**d, crate::checks::LAG_LONG_DAYS))
            .count(),
        "claimedCycleOverdue": timeliness.overdue,
        // 「逾期」只有分子没有分母时，读者会默认分母是全部条目。这份账把
        // 可判 / 判不了 / 为什么判不了一起印出来，让 `claimedCycleOverdue`
        // 有一个能被核对的底。见 `account_timeliness` 的说明。
        "timeliness": timeliness.to_json(),
        "updateCycle": json_object(cycles.most_common(8)),
        "byDept": Value::Object(by_dept),
    });

    fs::create_dir_all(out_dir)?;
    fs::write(
        Path::new(out_dir).join("summary.json"),
        serde_json::to_string_pretty(&summary)?,
    )?;

    // 榜单
    let mut ranked = items.clone();
    ranked.sort_by(|a, b| {
        score(b)
            .partial_cmp(&score(a))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut md = Vec::new();
    // 赛制数据协议的硬要求（FINAL_SPEC 第 5 节第 5 条）：来源 + 下载日期 +
    // 免责声明。三行由 `board_header_lines` 一处生成，不再散在这段模板里。
    md.extend(board_header_lines(platform.as_deref(), &captured_at));
    // 字段清单来源单独拼好再引用：嵌在 `format!` 的实参里会被 clippy 判
    // 「format 套 format」——而且那一行本来也该有名字，方便测试直接断言。
    //
    // 「一份声明都没有」与「声明全来自样例表头」是两种不同的「没得比」：
    // 前者连对照对象都没有，后者比的是同一张表头。原来两种都落到「未标注」，
    // 读者看到的是「字段不一致：0」加一句无力的「未标注」——一个没有任何字段
    // 清单的批次，被读成了「字段全对」。这是本项目最贵的一种假绿：数字是真的，
    // 分母是零，而版面不说这件事。
    let declared_source = format!(
        "字段清单来源：{}",
        summary["declaredSource"]
            .as_object()
            .map(|m| m
                .iter()
                .map(|(k, v)| format!("{k} {} 条", v.as_u64().unwrap_or(0)))
                .collect::<Vec<_>>()
                .join(" / "))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "无（平台没有提供任何字段清单声明）".to_string())
    );
    // 没有基准时，「字段不一致 0 条」是 0/0，不是「零问题」。
    let mismatch_cell = if no_basis {
        "—（没有字段基准）".to_string()
    } else {
        mismatch.len().to_string()
    };
    // 「超 90 天未更新」的分母是「能算出滞后天数的条目」，不是全部条目。
    // 一条都算不出时印 0 会被读成「全都刚更新过」——实际是「没有任何一条带
    // 可用更新时间」。另一批 2,781 条、有样例 0 条，正文原本就同时印着
    // 「平均空值率 0.0%」和「超 90 天未更新 2,381」两个互相矛盾的说法。
    let lag_cell = if lags.is_empty() {
        "—（本批没有可用的更新时间）".to_string()
    } else {
        summary["lagOver90Days"].as_u64().unwrap_or(0).to_string()
    };
    md.extend([
        format!(
            "体检范围：{n} 个数据集；有样例：{}；样例级平均空值率：{}；字段不一致：{}；停更标注：{}；超 90 天未更新：{lag_cell}",
            with_preview.len(),
            // 这里原来写的是 `as_f64().unwrap_or(0.0) * 100.0`：`emptyRateMean` 在
            // 没有可测样本时是诚实的 `null`，被 `unwrap_or(0.0)` 抹成 0，于是正文
            // 印出「样例级平均空值率 0.0%」——**一份没有任何样例的批次被读成数据完美**。
            // 展示层不许把 `None` 当 0，这是本项目最容易犯也最难被发现的假绿。
            pct_or_dash(summary["emptyRateMean"].as_f64()),
            mismatch_cell,
            stopped.len(),
            // 时效性不进分数（`overdue-claim` 权重 0），但读者必须看得见——
            // 新闻批次里「一年前的旧闻混进今天的日报」比「摘要太短」严重得多，
            // 只把它留在 summary.json 里等于没报。
        ),
        // 上面那行「字段不一致：0」是一份会被人当结论引用的产物正文。
        // 声明全取自样例表头时那个 0 是重言式；连声明都没有时那个 0 是 0/0。
        // 两种都必须在同一页说清，不能只藏在 summary.json 的标记里。
        String::new(),
        format!("> {}{declared_source}", {
            // 措辞不写死「恒为 0」：同一批次里可能混着别的来源，
            // 也不该让一句断言和上面的计数自相矛盾。
            if tautology {
                "⚠ 本批数据的字段清单**全部取自样例表头**，与样例同源：\
                 schema 三条规则的命中数不是对照结论，不能读作「字段一致」。\n> "
            } else if no_basis {
                "⚠ 本批数据**没有任何字段清单**（平台只给了字段数或表头，没有可对照的声明）：\
                 schema 三条规则的命中数不是结论，它们只是「没得比」——\
                 别把「字段不一致 0」读成「字段全对」。\n> "
            } else {
                ""
            }
        }),
        String::new(),
        timeliness_note(&timeliness),
        String::new(),
        "| # | 数据集 | 部门 | 声明列 | 样例列 | 类型 | 空值率 | 全空列 | 说明 | 停更 |"
            .to_string(),
        "|---|---|---|---|---|---|---|---|---|---|".to_string(),
    ]);
    for (k, i) in ranked.iter().take(50).enumerate() {
        md.push(format!(
            "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
            k + 1,
            truncate(&i.name, 28),
            i.dept
                .as_deref()
                .unwrap_or("")
                .rsplit('/')
                .next()
                .unwrap_or(""),
            i.declared_cols,
            i.sample_cols,
            classify(i).as_str(),
            // 没有样例行时 `empty_rate` 是 0/0，不是「0% 空值」。
            empty_rate_cell(i),
            i.all_empty_cols,
            desc_cell(i.desc_len),
            if crate::checks::is_stopped_cycle(&i.cycle_str()) {
                "是"
            } else {
                ""
            }
        ));
    }
    fs::write(
        Path::new(out_dir).join("leaderboard.md"),
        md.join("\n") + "\n",
    )?;

    // 部门榜
    let mut bl = vec![
        "# 部门榜（按数据集数）".to_string(),
        String::new(),
        "| 部门 | 数据集 | 有样例 | 平均空值率 | 全空列 | 字段不一致 | 说明不足 | 停更 |"
            .to_string(),
        "|---|---|---|---|---|---|---|---|".to_string(),
    ];
    for (d, s) in dept_sorted.iter().take(25) {
        let avg = if s.empty_n > 0 {
            format!("{:.1}%", s.empty_sum / s.empty_n as f64 * 100.0)
        } else {
            "—".to_string()
        };
        bl.push(format!(
            "| {d} | {} | {} | {avg} | {} | {} | {} | {} |",
            s.n, s.preview, s.all_empty, s.mismatch, s.no_desc, s.stopped
        ));
    }
    fs::write(
        Path::new(out_dir).join("leaderboard_dept.md"),
        bl.join("\n") + "\n",
    )?;

    Ok(summary)
}

fn truncate(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// 这一批到底有没有任何一条声明了字段清单来源。
///
/// 与 `schema_tautology` 是两个问题：那个问「声明是不是就是样例表头」，
/// 这个问「有没有声明」。两个都为假，schema 三条的 0 命中才是真正的「对照有效」。
///
/// 空串也算「没有」：平台给了字段却留空，与完全没给在「能不能对照」上是同一件事。
#[must_use]
fn summary_declared_basis_is_empty(items: &[Dataset]) -> bool {
    items.iter().all(|i| {
        i.declared_source
            .as_deref()
            .map(|s| s.trim().is_empty())
            .unwrap_or(true)
    })
}

/// 榜单「空值率」列：没有样例行就印 `—`。
///
/// 表格里那个 `0.0%` 比首屏那句更隐蔽：首屏只有一行，读者会去看「有样例 0 条」；
/// 榜单是 50 行 × 每天一眼扫过去，50 个 `0.0%` 组成的观感就是「这批数据很干净」。
/// 而实际上一条样例行都没有。
#[must_use]
fn empty_rate_cell(d: &Dataset) -> String {
    if d.sample_rows == 0 {
        "—".to_string()
    } else {
        format!("{:.1}%", d.empty_rate * 100.0)
    }
}

/// 可选百分比 → 报告正文。**`None` 不许印成 0**。
///
/// `summary.json` 里 `emptyRateMean` 在没有可测样本时是诚实的 `null`；
/// 正文一旦用 `unwrap_or(0.0)` 渲染，读者看到的就是「样例级平均空值率 0.0%」——
/// 一份没有任何样例的批次，会被读成数据完美。这不是措辞问题，是把
/// 「没测」翻译成了「满分」。
///
/// 用 `—` 而不是省略整项：省略后读者会以为这一项不存在，而它其实是
/// **这一批最该解释的一项**。
#[must_use]
fn pct_or_dash(v: Option<f64>) -> String {
    match v {
        Some(x) => format!("{:.1}%", x * 100.0),
        None => "—（本批没有可测样本）".to_string(),
    }
}

/// 时效性那一小段正文。
///
/// 措辞的三条底线：① 分母写在分子旁边，别让读者自己补一个；② 判不了的
/// **写法**要点名——只说「N 条判不了」，读的人不知道该去补哪个词；
/// ③ 明写「判不了不等于没问题」，这不是免责话术，是把产物的边界划清楚。
fn timeliness_note(t: &Timeliness) -> String {
    let mut lines = vec![
        format!(
            "> 时效性：{} 条中 **{} 条可判**（逾期 {} / 在周期内 {}），**{} 条判不了**。",
            t.total,
            t.decided(),
            t.overdue,
            t.within_cycle,
            t.undecided
        ),
        // 两个「多久没更新」的数字挨着放，读者会把它们当成一件事。不是：
        // 一个是绝对天数，一个是相对各条自己声称的周期。差得越多越要说，
        // 否则「超 90 天未更新 2,381」与「逾期 162」看起来像互相打脸。
        "> 口径：逾期按各条**声称的周期**判定，与上面「超 90 天未更新」的绝对天数不是一回事\
         ——日更的数据 20 天没更新算逾期，年更的数据 300 天没更新不算。"
            .into(),
    ];
    if t.undecided == 0 {
        return lines.join("\n");
    }
    let reasons: Vec<String> = t
        .by_reason
        .iter()
        .filter(|(_, n)| *n > 0)
        .map(|(k, n)| format!("{} {} 条", k.reason_zh(), n))
        .collect();
    lines.push(format!("> 判不了的原因：{}。", reasons.join(" / ")));
    if !t.by_writing.is_empty() {
        // 正文只列前 8 种，余量说清总数：全部写法都在 summary.json，
        // 不在这里截断了事——截断而不交代，读者会以为这就是全部。
        let listed: Vec<String> = t
            .by_writing
            .iter()
            .take(8)
            .map(|(w, n)| format!("「{w}」{n}"))
            .collect();
        let tail = if t.by_writing.len() > 8 {
            format!(" 等 {} 种写法（全量见 summary.json）", t.by_writing.len())
        } else {
            String::new()
        };
        lines.push(format!(
            "> 这些条目声明的更新周期写法（条数）：{}{tail}。",
            listed.join(" / ")
        ));
    }
    lines.push("> **判不了不等于没问题**：以上条目本轮没有时效结论，不能读作「未逾期」。".into());
    lines.join("\n")
}

/// 时效性判定的账：能判多少条、判不了多少条、为什么判不了。
///
/// **为什么必须单独记一笔**：`claimedCycleOverdue` 只有分子没有分母。读者看到
/// 「逾期 162 条」会默认分母是全部 2,781 条，而真正判过的可能只有 575 条。
/// 同一个数字配不同的分母，结论从「5.8% 逾期」变成「28% 逾期」——两种读法都能
/// 从同一份产物里得出，而产物本身不说该用哪个。这是假绿的一种：数字是真的，
/// 分母是读者自己补的。
///
/// 所以账要跟着产物走，且**按平台原始写法分解**：只说「判不了 2,206 条」，
/// 读的人无从判断这是平台的毛病还是我们词表缺词；列出「『有数据更新时』1,824 /
/// 『存档』326」之后，该补什么一目了然。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Timeliness {
    pub total: usize,
    pub overdue: usize,
    pub within_cycle: usize,
    pub undecided: usize,
    /// 按 [`crate::checks::NoVerdict::ALL`] 的固定顺序，四类全列（含 0）。
    ///
    /// 全列而不是只列非零：读者要能看出「这一类我们查过、确实是 0」，
    /// 而不是「这一类压根没统计」。
    pub by_reason: Vec<(crate::checks::NoVerdict, usize)>,
    /// 判不了的那些条目，平台原始写法 → 条数，按条数降序。
    pub by_writing: Vec<(String, usize)>,
}

impl Timeliness {
    /// 有结论的条数（逾期 + 在周期内）。
    #[must_use]
    pub fn decided(&self) -> usize {
        self.overdue + self.within_cycle
    }

    /// 守恒式：`decided + undecided == total`。
    ///
    /// 合不上就说明统计口径分叉了——这份账会被审查方当分母用，
    /// 一个合不上的分母比没有分母更糟。
    #[must_use]
    pub fn balanced(&self) -> bool {
        self.decided() + self.undecided == self.total
    }

    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({
            "total": self.total,
            "decided": self.decided(),
            "overdue": self.overdue,
            "withinCycle": self.within_cycle,
            "undecided": self.undecided,
            "undecidedByReason": json_object(
                self.by_reason
                    .iter()
                    .map(|(k, v)| (k.as_str().to_string(), *v))
                    .collect(),
            ),
            "undecidedByWriting": json_object(self.by_writing.clone()),
        })
    }
}

/// 把一批条目的时效性判定记成一份账。
///
/// 判定本身只在 `checks::Facts::overdue_verdict` 一处实现；这里只做计数与分组，
/// 不重新判断——否则产物里的「逾期」会第三次长出独立的实现。
fn account_timeliness(
    items: &[Dataset],
    by_id: &HashMap<&str, &CatalogRecord>,
    base: Ymd,
) -> Timeliness {
    use crate::checks::{Facts, NoVerdict, OverdueVerdict};

    let mut overdue = 0usize;
    let mut within_cycle = 0usize;
    let mut reason_counts: HashMap<NoVerdict, usize> = HashMap::new();
    let mut writings = OrderedCount::default();

    for it in items {
        let ut = by_id
            .get(it.id.as_str())
            .and_then(|r| r.update_time.as_deref());
        match Facts::with_catalog(it, ut, base).overdue_verdict() {
            OverdueVerdict::Overdue => overdue += 1,
            OverdueVerdict::WithinCycle => within_cycle += 1,
            OverdueVerdict::Undecided(why) => {
                *reason_counts.entry(why).or_insert(0) += 1;
                let raw = it.cycle_str();
                // 空串是一个真实现象（源没声明周期），给它一个可读标签；
                // 不并进「其他」——审查方要能分清「源没给」和「写法怪」。
                let key = if raw.trim().is_empty() {
                    "(未声明)".to_string()
                } else {
                    raw
                };
                writings.add(key);
            }
        }
    }

    let by_reason: Vec<(crate::checks::NoVerdict, usize)> = NoVerdict::ALL
        .iter()
        .map(|n| (*n, reason_counts.get(n).copied().unwrap_or(0)))
        .collect();
    // 用原因表求和而不是 `total - decided`：两个来源各自算，对不上就是 bug。
    let undecided: usize = reason_counts.values().sum();

    let t = Timeliness {
        total: items.len(),
        overdue,
        within_cycle,
        undecided,
        by_reason,
        by_writing: writings.most_common(usize::MAX),
    };
    debug_assert!(
        t.balanced(),
        "时效性账不合：可判 {} + 判不了 {} ≠ 总数 {}",
        t.decided(),
        t.undecided,
        t.total
    );
    t
}

fn json_object(entries: Vec<(String, usize)>) -> Value {
    let mut m = Map::new();
    for (k, v) in entries {
        m.insert(k, json!(v));
    }
    Value::Object(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 坏快照必须报错。以前这里 `unwrap_or_default()`：文件在、JSON 坏了，
    /// 读出来是空表，于是「滞后天数」整列空白、报告照出——没人知道坏了。
    #[test]
    fn load_catalog_refuses_a_corrupt_snapshot() {
        let dir = crate::testtmp::TmpDir::new("catalog-corrupt");
        let p = dir.join("catalog_snapshot.json");
        fs::write(&p, b"{ not json").unwrap();
        assert!(load_catalog(p.to_str().unwrap()).is_err());

        // 「文件不存在」仍然是「这批没有目录」，不报错——这条容忍是既有口径。
        let missing = dir.join("nope.json");
        assert!(load_catalog(missing.to_str().unwrap()).unwrap().is_empty());
    }

    // ---- 缺 updateTime 时的归因：本地源没有接口可降级 ----

    /// 源类型只认 `sourceKind` 这一个键。键名写错（`source_kind` / `sourcekind`）时
    /// 不会报错，只会静默退回「老批次」分支——所以这条钉住键名本身。
    #[test]
    fn source_kind_is_read_from_the_recorded_key() {
        let read = |json: &str| {
            let v: Value = serde_json::from_str(json).unwrap();
            source_kind_of(Some(&v)).map(str::to_string)
        };
        assert_eq!(
            read(r#"{"sourceKind":"local-file"}"#).as_deref(),
            Some("local-file")
        );
        assert_eq!(
            read(r#"{"sourceKind":"remote-api"}"#).as_deref(),
            Some("remote-api")
        );
        // 老批次没有这个键：如实退回「没记」，不许猜。
        assert_eq!(read(r#"{"platform":"测试平台"}"#), None);
        // 键名写错等于没记——不能靠「看起来像」蒙过去。
        assert_eq!(read(r#"{"source_kind":"local-file"}"#), None);
        assert_eq!(source_kind_of(None), None);
    }

    /// 三种源各说各的：归因错了，读者会去查一个不存在的接口，而该补的字段没人提。
    #[test]
    fn update_time_warning_attributes_the_gap_by_source_kind() {
        let local = update_time_warning(Some("local-file"), 6, 3);
        assert!(
            local.contains("没有目录接口可降级"),
            "本地源要说出没有接口可降级：{local}"
        );
        assert!(
            local.contains("published_at"),
            "本地源要说出该补哪个字段：{local}"
        );
        assert!(
            !local.contains("目录接口多半正在降级"),
            "本地源不许归因成接口降级：{local}"
        );

        let remote = update_time_warning(Some("remote-api"), 6, 3);
        assert!(
            remote.contains("目录接口多半正在降级"),
            "在线源仍要怀疑接口降级：{remote}"
        );
        assert!(
            !remote.contains("没有目录接口可降级"),
            "在线源不许说没有接口可降级：{remote}"
        );

        let unknown = update_time_warning(None, 6, 3);
        assert!(
            unknown.contains("没记 sourceKind"),
            "老批次要说出为什么分不清：{unknown}"
        );
        assert!(
            unknown.contains("本地文件源"),
            "两种可能都要写出来：{unknown}"
        );
        assert!(
            !unknown.contains("目录接口多半正在降级"),
            "没记源类型就不许替它选一个：{unknown}"
        );
    }

    /// 在线源那句话是**既有口径**（对应 docs/bugfix/007），一个字都不许顺手润色：
    /// 改了不会让任何门禁红，只会让读者对不上旧批次的终端输出。
    #[test]
    fn remote_warning_is_unchanged_from_the_shipped_wording() {
        assert_eq!(
            update_time_warning(Some("remote-api"), 6, 3),
            "⚠ 警告：6 条里只有 3 条带 updateTime（50.0%），滞后中位数与「超 90 天」是在被削薄的样本上算的；目录接口多半正在降级。\n  若同时看到样例覆盖率也塌，按跑批不可信处理，别写基线。"
        );
    }

    /// `n == 0` 不除零：调用点已用 `n > 0` 守着，这里只是不让纯函数变成陷阱。
    #[test]
    fn update_time_warning_survives_an_empty_batch() {
        let w = update_time_warning(Some("local-file"), 0, 0);
        assert!(w.contains("0 条里只有 0 条带 updateTime（0.0%）"), "{w}");
    }

    // ---- T038：0 条不产假数字 ----

    /// 空批次必须**拒**，不能输出一排 0：`audited: 0` 配 `0` 命中，
    /// 读起来就是「一条问题都没有」，而事实是这次什么都没查。
    /// 同时断言「没写出 summary.json」——拒了还留半份产物，等于换一种方式撒谎。
    #[test]
    fn an_empty_batch_is_refused_instead_of_summarised_as_all_zeros() {
        let dir = crate::testtmp::TmpDir::new("aggregate-empty");
        let items = dir.join("items.jsonl");
        fs::write(&items, b"").unwrap();
        let out = dir.join("out");
        fs::create_dir_all(&out).unwrap();
        let catalog = dir.join("catalog_snapshot.json");

        let err = aggregate(
            items.to_str().unwrap(),
            catalog.to_str().unwrap(),
            out.to_str().unwrap(),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("一条记录都没有"), "要说清是空批次：{err}");
        assert!(err.contains("全部通过"), "要说清 0 会被误读成什么：{err}");
        assert!(
            !out.join("summary.json").exists(),
            "拒了就不该留下 summary.json"
        );
    }

    // ---- T033：榜单头三行 ----

    /// 快照：三行的字面量定死。改版式必须先改这条测试——这三行是对外承诺，
    /// 不是可以随手润色的正文。
    #[test]
    fn board_header_snapshot_is_exactly_three_lines() {
        let h = board_header_lines(Some("浙江省公共数据开放平台"), "2026-12-05");
        assert_eq!(h.len(), 3, "头必须是 标题 / 承诺行 / 空行");
        assert_eq!(h[0], "# 浙江开放数据 · 数据集目录（前 50 条）");
        assert_eq!(
            h[1],
            "> 数据来源：浙江省公共数据开放平台；下载日期：2026-12-05。\
             成果由参赛者完成，不代表平台/主办方立场。"
        );
        assert!(h[2].is_empty(), "第三行是分隔空行，否则表格会黏在引用块里");
    }

    /// 缺任一行必须红：标题没了、来源没了、日期没了、免责没了，四种都算。
    /// 这条测试就是「免责声明会悄悄消失」那类事故的守门人。
    #[test]
    fn board_header_never_drops_a_required_promise() {
        for platform in [Some("某平台"), None] {
            let h = board_header_lines(platform, "2026-12-05");
            let all = h.join("\n");
            for must in ["数据来源：", "下载日期：", "不代表平台/主办方立场。"]
            {
                assert!(all.contains(must), "缺了「{must}」：{all}");
            }
            assert!(!h[0].trim().is_empty(), "标题行不能是空的");
        }
        // 没有平台信息时写「未标注平台」，而不是把来源那一句省掉。
        assert!(board_header_lines(None, "2026-12-05")[1].contains("未标注平台"));
    }

    /// 「下载日期」取 `run.json` 的 `capturedAt`（这轮实际抓取时间），
    /// 不是报告生成那一刻。把生成日印成下载日，是一句看着无害的假话。
    #[test]
    fn header_date_comes_from_run_json_not_the_clock() {
        let dir = crate::testtmp::TmpDir::new("agg-captured-at");
        let items = dir.join("items.jsonl");
        // 一条就够：T038 之后空批次会被拒，这条测试验的是「头部日期从哪来」，
        // 不该因为另一条规则而造一个空批次。
        fs::write(&items, "{\"id\":\"a\",\"name\":\"甲\"}\n").unwrap();
        let catalog = dir.join("catalog_snapshot.json");
        fs::write(&catalog, "[]").unwrap();
        fs::write(
            dir.join("run.json"),
            r#"{"schema":"assay-run/v1","platform":"测试平台","capturedAt":"2026-12-05T10:00:00+08:00"}"#,
        )
        .unwrap();

        aggregate(
            items.to_str().unwrap(),
            catalog.to_str().unwrap(),
            dir.to_str().unwrap(),
        )
        .unwrap();

        let md = fs::read_to_string(dir.join("leaderboard.md")).unwrap();
        assert!(
            md.contains("下载日期：2026-12-05T10:00:00+08:00"),
            "没取 run.json 的抓取时间，退回了当前时钟：\n{md}"
        );
        assert!(md.contains("数据来源：测试平台"), "平台名也该来自 run.json");
    }

    /// 清单标题不能把「浙江」硬编码到别的数据源头上。
    ///
    /// 用 qunmind 的新闻条目跑一遍，标题印着「浙江开放数据……」——数据是新闻，
    /// 地名却是浙江。这是最容易被忽略的误导：标题没人当数据处理，也就没人校验。
    #[test]
    fn board_title_never_claims_zhejiang_for_other_platforms() {
        assert_eq!(
            board_title(Some("浙江省公共数据开放平台")),
            "浙江开放数据 · 数据集目录（前 50 条）",
            "浙江场景沿用既有叫法"
        );
        assert_eq!(
            board_title(Some("公众号日报（qunmind 条目）")),
            "公众号日报（qunmind 条目） · 数据集目录（前 50 条）"
        );
        assert!(
            !board_title(Some("公众号日报（qunmind 条目）")).contains("浙江"),
            "非浙江数据源不许出现浙江地名"
        );
        assert_eq!(
            board_title(None),
            "数据集目录（前 50 条）",
            "缺少平台信息时用中性标题，不猜"
        );
    }

    /// 「说明」列必须能让读者看出这一行为什么上榜。
    ///
    /// 新闻条目批次里 49/59 命中「说明不足」，但榜单其余列全是 0——没有这一列，
    /// 读者只会看到一片「一致 / 0.0% / 0」挤在问题榜前面。
    #[test]
    fn desc_cell_marks_short_descriptions() {
        let min = crate::checks::DESC_MIN;
        assert_eq!(desc_cell(0), "0（不足）");
        assert_eq!(desc_cell(min - 1), format!("{}（不足）", min - 1));
        assert_eq!(desc_cell(min), min.to_string(), "恰好达到阈值不算不足");
        assert_eq!(desc_cell(120), "120");
    }

    /// 部门维度的 key 必须是前端认得的 camelCase。
    ///
    /// 这个 bug 在页面上表现为「平均空值率全是 0.0%」——不报错、不崩，
    /// 只是安静地显示成 0，比崩溃更难发现。所以钉成测试。
    #[test]
    fn dept_object_uses_camel_case_keys() {
        let v = DeptStat {
            n: 4,
            empty_sum: 0.5,
            empty_n: 2,
            ..Default::default()
        };
        let obj = dept_object(&v).unwrap();

        assert_eq!(obj["emptyAvg"], json!(0.25), "空值率应按 camelCase 给出");
        assert!(
            obj.get("empty_avg").is_none(),
            "snake_case key 会让前端静默读成 0：{obj}"
        );
        // 单词类字段（n / stopped / mismatch）大小写一致，两边都读得到
        assert_eq!(obj["n"], json!(4));
    }

    /// 部门里一条样例都没有时，平均空值率是「不知道」（null），不是 0。
    #[test]
    fn dept_object_reports_null_when_no_samples() {
        let v = DeptStat {
            n: 3,
            empty_n: 0,
            ..Default::default()
        };
        assert_eq!(dept_object(&v).unwrap()["emptyAvg"], Value::Null);
    }

    /// 中位数是漂移判定的输入（`emptyRateMedian` 差 5pp 就判漂移），
    /// 算错不会报错，只会安静地让周报误判。边界一次钉死。
    #[test]
    fn median_covers_empty_odd_and_even() {
        assert_eq!(median_sorted(&[]), None, "没有样本是 None，不是 0");
        assert_eq!(median_sorted(&[0.5]), Some(0.5), "一个元素就是它自己");
        assert_eq!(median_sorted(&[0.0, 1.0]), Some(0.5), "偶数取中间两个平均");
        assert_eq!(median_sorted(&[0.0, 0.5, 1.0]), Some(0.5), "奇数取正中");
        assert_eq!(
            median_sorted(&[0.0, 0.0, 1.0, 1.0]),
            Some(0.5),
            "偶数个且中间两个不同"
        );
        // 重复值不该被「去重」影响：两万条里空值率大量并列，这是常态
        assert_eq!(median_sorted(&[0.0, 0.0, 0.0, 0.2]), Some(0.0));
    }

    /// 乱序输入必须先排序；未排序就取正中会得到一个看似合理的错数。
    #[test]
    fn median_sorts_before_picking_the_middle() {
        assert_eq!(median(vec![3.0, 1.0, 2.0]), Some(2.0));
        assert_eq!(median(vec![4.0, 1.0, 3.0, 2.0]), Some(2.5));
        assert_eq!(median(Vec::new()), None);
    }

    /// P90 的下标定义是**口径**，不是实现细节：换成相邻秩定义会让历史的
    /// `emptyRateP90` 不可比。这条测试锁的是「别顺手改」。
    #[test]
    fn p90_index_keeps_the_published_definition() {
        // floor(0.9 × n)
        assert_eq!(p90_index(1), 0);
        assert_eq!(p90_index(2), 1);
        assert_eq!(p90_index(9), 8);
        assert_eq!(p90_index(11), 9);
        assert_eq!(p90_index(101), 90);
        // n 是 10 的倍数时，floor 与 ceil(0.9n)-1 差一格——这里要的是 floor
        assert_eq!(p90_index(10), 9);
        assert_eq!(p90_index(100), 90);
        assert_eq!(p90_index(1000), 900);
        // 2026-11-30 那批的真实样本量，正好命中边界
        assert_eq!(p90_index(19_830), 17_847);
    }

    /// P90 要能当下标用：任何非空输入都不许越界。
    /// 写 `(n as f64 * 0.9) as usize` 时最怕的就是某个 n 截断后等于 n。
    #[test]
    fn p90_index_never_reaches_past_the_end() {
        for n in 1..=2_000usize {
            let i = p90_index(n);
            assert!(i < n, "n={n} 时下标 {i} 越界");
        }
        // 极端值也不越界（f64 在 2^53 以内是精确的整数域）
        for n in [1_000_000usize, 10_000_000, 4_000_000_000] {
            assert!(p90_index(n) < n, "n={n} 越界");
        }
    }

    /// 声明全来自样例表头 → 整批的 schema 对照是重言式。
    ///
    /// 这不是「字段一致」，是「没得比」：声明和实际取自同一份表头，
    /// `declared == sample` 恒成立，三条 schema 规则必然 0 命中。
    #[test]
    fn schema_tautology_is_true_only_when_every_origin_is_the_sample_header() {
        use crate::api::DeclaredOrigin as O;
        assert!(schema_tautology(
            [O::SampleHeader.as_str(), O::SampleHeader.as_str()].into_iter()
        ));
        assert!(schema_tautology(std::iter::once(O::SampleHeader.as_str())));

        // 混进任何一条独立声明，对照就重新有意义——哪怕只有一条。
        assert!(!schema_tautology(
            [O::SampleHeader.as_str(), O::CatalogCsv.as_str()].into_iter()
        ));
        assert!(!schema_tautology(
            [O::Detail.as_str(), O::SampleHeader.as_str()].into_iter()
        ));
        // 一条独立声明的批次不许被扣上重言式的帽子。
        assert!(!schema_tautology(
            [O::CatalogCsv.as_str(), O::Detail.as_str()].into_iter()
        ));
    }

    /// 没有任何来源记录时返回 false（不知道 ≠ 重言式），
    /// 也不能因为「一个 sample-header 的都没有」就 vacuous-truth 地喊真。
    #[test]
    fn schema_tautology_does_not_fire_on_an_empty_or_unknown_set() {
        assert!(!schema_tautology(std::iter::empty()));
        // 老批次没有 declaredSource 字段；未知取值也不许猜成重言式。
        assert!(!schema_tautology(
            ["sample-header", "unknown-vendor"].into_iter()
        ));
        assert!(!schema_tautology(["nope"].into_iter()));
    }

    /// 重言式必须进 `summary.json`，不能只打一行日志。
    ///
    /// 日志没人存：页面、报告、评审要能回头查「这批数据到底有没有得比」，
    /// 只能靠产物里的标记。用一次真实 `aggregate()` 落盘验证。
    #[test]
    fn summary_records_schema_tautology_on_disk() {
        /// 返回 (summary, 榜单 Markdown)。榜单是给人读的正文，
        /// 重言式警示必须也出现在那里——只写进 summary.json 等于没告知读者。
        fn agg(origins: &[&str]) -> (serde_json::Value, String) {
            let dir = crate::testtmp::TmpDir::new("agg-tautology");
            let items = origins
                .iter()
                .enumerate()
                .map(|(k, o)| {
                    json!({
                        "id": format!("D{k}"),
                        "name": format!("数据集{k}"),
                        "declaredSource": o,
                        "declaredCols": 3,
                        "sampleCols": 3,
                        "sampleRows": 5,
                        "hasPreview": 1,
                        "descLen": 40,
                    })
                    .to_string()
                })
                .collect::<Vec<_>>()
                .join("\n");
            std::fs::write(dir.join("items.jsonl"), items).unwrap();
            // catalog 缺失是允许的（load_catalog 返回空），这条测试只关心标记。
            // 但基准日**不许缺**（不变量 4）：滞后天数由本批 run.json 决定。
            let out = dir.join("out");
            std::fs::create_dir_all(&out).unwrap();
            std::fs::write(
                out.join("run.json"),
                r#"{"schema":"assay-run/v1","platform":"测试平台","capturedAt":"2026-11-14T00:00:00+08:00"}"#,
            )
            .unwrap();
            aggregate(
                dir.join("items.jsonl").to_str().unwrap(),
                dir.join("catalog-missing.json").to_str().unwrap(),
                out.to_str().unwrap(),
            )
            .unwrap();
            let raw = std::fs::read_to_string(out.join("summary.json")).unwrap();
            let v: serde_json::Value = serde_json::from_str(&raw).unwrap();
            // 计数按来源分桶，不能拿总条数去比——混批时 sample-header 只有一部分。
            let n_sample = origins.iter().filter(|o| **o == "sample-header").count();
            assert_eq!(
                v["declaredSource"]["sample-header"],
                json!(n_sample),
                "sample-header 计数应与输入一致：{v}"
            );
            let md = std::fs::read_to_string(out.join("leaderboard.md")).unwrap();
            (v, md)
        }

        let (all, all_md) = agg(&["sample-header", "sample-header"]);
        assert_eq!(
            all["schemaTautology"],
            json!(true),
            "全 sample-header 却把重言式报成 false：{all}"
        );
        assert!(
            all_md.contains("全部取自样例表头") && all_md.contains("不是对照结论"),
            "榜单正文没交代「没得比」，读者只会看到「字段不一致：0」：\n{all_md}"
        );
        assert!(
            all_md.contains("字段清单来源：sample-header 2 条"),
            "榜单必须交代字段清单从哪来：\n{all_md}"
        );
        // T033：来源 / 下载日期 / 免责三行是赛制协议的硬要求，落盘产物里必须都在。
        for must in ["数据来源：", "下载日期：", "不代表平台/主办方立场。"] {
            assert!(all_md.contains(must), "榜单头缺「{must}」：\n{all_md}");
        }

        let (mixed, mixed_md) = agg(&["sample-header", "catalog-csv"]);
        assert_eq!(
            mixed["schemaTautology"],
            json!(false),
            "有一条独立声明就不算重言式：{mixed}"
        );
        assert!(
            !mixed_md.contains("全部取自样例表头"),
            "有效对照的批次不该被喊「没得比」：\n{mixed_md}"
        );
    }

    /// 缺数据不许被印成 0——这是本项目最贵的一类假绿，三种形状一次验完。
    ///
    /// 素材取自真实批次（另一批 2,781 条）：`withPreview: 0`、没有任何字段清单。
    /// 修之前正文写「有样例：0；样例级平均空值率：0.0%；字段不一致：0」——
    /// 三个漂亮的读数，而这一批一个样例都没有、一个字段声明都没有。
    #[test]
    fn missing_samples_and_missing_basis_never_get_printed_as_zero() {
        let dir = crate::testtmp::TmpDir::new("agg-no-basis");
        let items = (0..3)
            .map(|k| {
                json!({
                    "id": format!("N{k}"),
                    "name": format!("无样板数据集{k}"),
                    // 没有声明的字段清单，也没有样例行
                    "declaredCols": 0,
                    "sampleCols": 0,
                    "sampleRows": 0,
                    "hasPreview": 0,
                    "descLen": 40,
                })
                .to_string()
            })
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::write(dir.join("items.jsonl"), items).unwrap();

        let out = dir.join("out");
        // 「没有基准」说的是字段清单；基准日仍然必须有，否则滞后天数无从算起。
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(
            out.join("run.json"),
            r#"{"schema":"assay-run/v1","platform":"测试平台","capturedAt":"2026-11-14T00:00:00+08:00"}"#,
        )
        .unwrap();
        aggregate(
            dir.join("items.jsonl").to_str().unwrap(),
            dir.join("catalog-missing.json").to_str().unwrap(),
            out.to_str().unwrap(),
        )
        .unwrap();
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(out.join("summary.json")).unwrap())
                .unwrap();
        let md = std::fs::read_to_string(out.join("leaderboard.md")).unwrap();

        // ① 三态里这是「没有基准」，不是「重言式」，也不是「对照有效」。
        assert_eq!(v["schemaNoBasis"], json!(true), "没有字段清单要标出来：{v}");
        assert_eq!(
            v["schemaTautology"],
            json!(false),
            "没有声明不等于重言式——两个标记各说各的，别合并：{v}"
        );

        // ② 正文三处都要说清「没测」，不许给 0 分。
        assert!(
            md.contains("—（本批没有可测样本）"),
            "没有样例时空值率不许印 0.0%：\n{md}"
        );
        assert!(
            md.contains("—（没有字段基准）"),
            "没有字段清单时「字段不一致」是 0/0，不是 0 条问题：\n{md}"
        );
        assert!(
            md.contains("没有任何字段清单") && md.contains("没得比"),
            "必须明写这批没有基准，否则「字段不一致 0」会被读成「字段全对」：\n{md}"
        );

        // ③ 榜单表格里也不许出现「0.0%」——50 行漂亮的 0 比一行更能骗人。
        assert!(
            !md.contains("0.0%"),
            "全批没有样例行时，任何位置都不该出现 0.0%：\n{md}"
        );
    }

    ///
    /// 三条纪律一次验完：① 账要守恒（可判 + 判不了 = 总数）；② 四类原因全列，
    /// 是 0 也要在（读者要能分出「查过是 0」和「没统计」）；③ 判不了的原始写法
    /// 要进产物（只说「N 条判不了」，读的人不知道该补什么词）。
    #[test]
    fn summary_records_the_timeliness_accounting() {
        let dir = crate::testtmp::TmpDir::new("agg-timeliness");

        // 建四条，覆盖四种结局里的三种。基准日 NOW_YMD = 2026-11-14。
        let items = [
            ("A", "1"),            // 日更，昨天更新 → 在周期内
            ("B", "1"),            // 日更，8 天前更新 → 逾期
            ("C", "存档"),         // 词表外的写法 → 判不了
            ("D", "有数据更新时"), // 词表外的写法 → 判不了
        ]
        .iter()
        .map(|(id, cycle)| {
            json!({
                "id": id,
                "name": format!("数据集{id}"),
                "updateCycle": cycle,
                "declaredSource": "detail",
                "declaredCols": 3,
                "sampleCols": 3,
                "sampleRows": 5,
                "hasPreview": 1,
                "descLen": 40,
            })
            .to_string()
        })
        .collect::<Vec<_>>()
        .join("\n");
        std::fs::write(dir.join("items.jsonl"), items).unwrap();

        // 目录快照是「距上次更新多少天」的唯一来源（裸数组形状也认）。
        let catalog = json!([
            {"id": "A", "updateTime": "2026-11-13"},
            {"id": "B", "updateTime": "2026-11-06"},
            {"id": "C", "updateTime": "2024-11-19"},
            {"id": "D", "updateTime": "2020-01-01"},
        ]);
        std::fs::write(
            dir.join("catalog.json"),
            serde_json::to_string(&catalog).unwrap(),
        )
        .unwrap();

        let out = dir.join("out");
        // 账里的天数要有个基准：这一批是 2026-11-14 抓的，逾期/在周期内的分界才有值。
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(
            out.join("run.json"),
            r#"{"schema":"assay-run/v1","platform":"测试平台","capturedAt":"2026-11-14T00:00:00+08:00"}"#,
        )
        .unwrap();
        aggregate(
            dir.join("items.jsonl").to_str().unwrap(),
            dir.join("catalog.json").to_str().unwrap(),
            out.to_str().unwrap(),
        )
        .unwrap();
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(out.join("summary.json")).unwrap())
                .unwrap();

        let t = &v["timeliness"];
        assert_eq!(t["total"], json!(4));
        assert_eq!(t["overdue"], json!(1), "只有 B 逾期：{t}");
        assert_eq!(t["withinCycle"], json!(1), "只有 A 在周期内：{t}");
        assert_eq!(t["undecided"], json!(2), "C 与 D 判不了：{t}");
        assert_eq!(
            t["decided"].as_u64().unwrap() + t["undecided"].as_u64().unwrap(),
            t["total"].as_u64().unwrap(),
            "账不守恒，就别拿去当分母：{t}"
        );
        // 顶层指标必须与新账同源，不能自己算一遍。
        assert_eq!(
            v["claimedCycleOverdue"], t["overdue"],
            "顶层 claimedCycleOverdue 与时效性账不同源：{v}"
        );

        // 五类原因全列，含 0——固定表头才能逐周对比。
        for key in [
            "no-update-time",
            "bad-date",
            "no-cycle",
            "unknown-cycle",
            "no-threshold",
        ] {
            assert!(
                t["undecidedByReason"].get(key).is_some(),
                "原因 `{key}` 没进产物，读者分不清「查过是 0」和「没统计」：{t}"
            );
        }
        assert_eq!(t["undecidedByReason"]["unknown-cycle"], json!(2));
        assert_eq!(t["undecidedByReason"]["no-update-time"], json!(0));

        // 判不了的原始写法要列出来：这是「该补哪个词」的唯一线索。
        assert_eq!(t["undecidedByWriting"]["存档"], json!(1));
        assert_eq!(t["undecidedByWriting"]["有数据更新时"], json!(1));

        // 正文也要说，而且要说出「不等于没问题」——否则「逾期 1 条」会被读成全量结论。
        let md = std::fs::read_to_string(out.join("leaderboard.md")).unwrap();
        assert!(md.contains("判不了"), "榜单正文没交代判不了多少条：\n{md}");
        assert!(
            md.contains("不等于"),
            "必须写清「判不了不等于没问题」，否则读者会把缺口读成结论：\n{md}"
        );
        assert!(
            md.contains("存档") && md.contains("有数据更新时"),
            "判不了的写法要逐个点名，只说条数没法指导下一步：\n{md}"
        );
    }

    /// 迁移前用**当时的 aggregate 算法**打出的基准值。收敛到 util 后必须逐项相等，
    /// 否则说明「两份逐字相同」的判断错了，或迁移改了行为。见 D60。
    #[test]
    fn golden_days_between_survives_util_migration() {
        let then = (2026, 11, 14); // 当时的实测基准日，现只用于钉住算法行为
        for (b, want) in [
            (then, 0),
            ((2025, 11, 14), 365),
            ((2000, 2, 29), 9755),   // 闰日
            ((1900, 2, 28), 46_280), // 世纪非闰
            ((1970, 1, 1), 20_771),
        ] {
            assert_eq!(days_between(then, b), want, "{then:?} - {b:?}");
        }
    }

    /// 建一份只有一条数据的最小批次，更新时间固定在 12-04。
    /// `captured_at` 决定这一批的基准日，`tag` 让并行测试互不踩目录。
    fn batch_dir(tag: &str, captured_at: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("assay-basedate-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("items.jsonl"),
            "{\"id\":\"d1\",\"name\":\"测试\",\"declaredCols\":2,\"sampleRows\":5,\"emptyRate\":0.1,\"descLen\":30,\"updateCycle\":\"按日\"}\n",
        )
        .unwrap();
        fs::write(
            dir.join("catalog.json"),
            r#"[{"id":"d1","updateTime":"2026-12-04 00:00:00"}]"#,
        )
        .unwrap();
        fs::write(
            dir.join("run.json"),
            format!(r#"{{"capturedAt":"{captured_at}","platform":"测试源"}}"#),
        )
        .unwrap();
        dir
    }

    /// 反例测试：基准日属于批次，不属于仓库。
    ///
    /// 同一条 12-04 更新的数据，按旧常量 11-14 算会得出 **-20 天**（未来数据），
    /// 再被 `max(0)` 抹成 0，看起来「今天刚更新」；按本批 12-05 算才是真实的 1 天。
    /// 若有人把基准日改回常量，这条立刻红。
    #[test]
    fn base_date_belongs_to_the_batch_not_to_the_repo() {
        assert_eq!(
            lag_days("2026-12-04 00:00:00", (2026, 11, 14)),
            Some(-20),
            "旧常量会把这批数据算成未来更新"
        );
        let old = batch_dir("old-base", "2026-11-14T00:00:00+08:00");
        let now = batch_dir("now-base", "2026-12-05T20:14:38+08:00");
        let a = aggregate(
            &old.join("items.jsonl").to_string_lossy(),
            &old.join("catalog.json").to_string_lossy(),
            &old.to_string_lossy(),
        )
        .unwrap();
        let b = aggregate(
            &now.join("items.jsonl").to_string_lossy(),
            &now.join("catalog.json").to_string_lossy(),
            &now.to_string_lossy(),
        )
        .unwrap();
        assert_eq!(a["lagMedianDays"], serde_json::json!(0));
        assert_eq!(
            b["lagMedianDays"],
            serde_json::json!(1),
            "换基准日必须跟着变"
        );
        fs::remove_dir_all(&old).unwrap();
        fs::remove_dir_all(&now).unwrap();
    }

    /// 反例测试：改成读 `run.json` 没有牺牲可复现性。
    /// 同一批产物（含同一个 run.json）跑两次，summary 必须逐字节相同。
    #[test]
    fn same_batch_reproduces_the_same_numbers() {
        let dir = batch_dir("repro", "2026-12-05T20:14:38+08:00");
        let items = dir.join("items.jsonl").to_string_lossy().to_string();
        let cat = dir.join("catalog.json").to_string_lossy().to_string();
        let out = dir.to_string_lossy().to_string();
        aggregate(&items, &cat, &out).unwrap();
        let first = fs::read(dir.join("summary.json")).unwrap();
        aggregate(&items, &cat, &out).unwrap();
        let second = fs::read(dir.join("summary.json")).unwrap();
        assert_eq!(first, second, "同一批跑两次必须逐字节相同");
        fs::remove_dir_all(&dir).unwrap();
    }

    /// 反例测试：缺基准日或基准日不可解析时，宁可不产出，也不猜一个日期。
    #[test]
    fn missing_or_invalid_base_date_is_refused_not_guessed() {
        let dir = batch_dir("bad-base", "2026-12-05T20:14:38+08:00");
        let items = dir.join("items.jsonl").to_string_lossy().to_string();
        let cat = dir.join("catalog.json").to_string_lossy().to_string();
        let out = dir.to_string_lossy().to_string();

        fs::remove_file(dir.join("run.json")).unwrap();
        let err = aggregate(&items, &cat, &out).unwrap_err();
        assert!(format!("{err}").contains("run.json"), "{err}");
        assert!(!dir.join("summary.json").exists(), "失败时不能留半份产物");

        fs::write(dir.join("run.json"), r#"{"capturedAt":"昨天"}"#).unwrap();
        let err = aggregate(&items, &cat, &out).unwrap_err();
        assert!(format!("{err}").contains("可解析的日期"), "{err}");
        assert!(!dir.join("summary.json").exists(), "失败时不能留半份产物");
        fs::remove_dir_all(&dir).unwrap();
    }
}
