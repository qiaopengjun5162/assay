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

/// 日期三元组（年, 月, 日）。基准日与更新时间都走这一个类型。
pub type Ymd = (i64, i64, i64);

/// 这一批的基准日：**跑批那一刻**，来自 `run.json` 的 `capturedAt`。
///
/// 它原来是一个写死的常量 `NOW_YMD = (2026, 11, 14)`，理由是「数字必须能复现」。
/// 但复现要的是「同一份输入 → 同一份输出」，而常量比这更强也更错：它让**所有**
/// 批次都拿同一天当基准。深圳那批是 2026-12-05 抓的，却按 11-14 算滞后，于是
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

/// 声称的更新频率 → 允许的最大滞后天数。
pub const BAD_CYCLE: [(&str, i64); 5] =
    [("1", 7), ("7", 10), ("30", 45), ("365", 400), ("每年", 400)];

pub fn cycle_threshold(cycle: &str) -> Option<i64> {
    BAD_CYCLE
        .iter()
        .find(|(c, _)| *c == cycle)
        .map(|(_, days)| *days)
}

/// 两个日期之间的天数（a - b），按公历计算，不引入时间库。
///
/// 公历→纪元日只有 `util::days_from_civil` 一份实现（不变量 14）。这里原先
/// 逐字复刻了一遍：两边都在生产路径上（这边算滞后天数，那边算当前时间），
/// 却没有测试或门禁比较它们——改一处漏一处，滞后天数会安静地偏掉。见 D60。
pub fn days_between(a: (i64, i64, i64), b: (i64, i64, i64)) -> i64 {
    crate::util::days_from_civil(a.0, a.1, a.2) - crate::util::days_from_civil(b.0, b.1, b.2)
}

/// 解析 `2025-06-09 08:27:49`（也接受只有日期）。
pub fn parse_update_time(s: &str) -> Option<(i64, i64, i64)> {
    if s.len() < 10 {
        return None;
    }
    let y: i64 = s.get(0..4)?.parse().ok()?;
    let m: i64 = s.get(5..7)?.parse().ok()?;
    let d: i64 = s.get(8..10)?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // 时分秒也要合法：平台上存在 09:70:21 这种脏时间戳，
    // Python 的 strptime 会拒绝，Rust 这边必须同样拒绝，否则统计会多算一条。
    if let Some(t) = s.get(11..19) {
        let hh: u32 = t.get(0..2)?.parse().ok()?;
        let mm: u32 = t.get(3..5)?.parse().ok()?;
        let ss: u32 = t.get(6..8)?.parse().ok()?;
        if hh > 23 || mm > 59 || ss > 59 {
            return None;
        }
    }
    Some((y, m, d))
}

/// 与 Python `(datetime(基准日) - dt).days` 同口径：
/// 基准是当天 00:00，带时分秒的时间戳会少算一天（向下取整）。
///
/// `base` 是这一批的基准日，由 [`base_date_of`] 从 `run.json` 读出来。
/// 它不再是一个写死的常量：常量会让「12-05 抓的批次按 11-14 算」这种错
/// 安静地算出负数。
pub fn lag_days(update_time: &str, base: Ymd) -> Option<i64> {
    let dt = parse_update_time(update_time)?;
    let has_time = update_time
        .get(11..19)
        .map(|t| t != "00:00:00")
        .unwrap_or(false);
    Some(days_between(base, dt) - i64::from(has_time))
}

pub fn load_catalog(path: &str) -> Result<Vec<CatalogRecord>> {
    if !Path::new(path).exists() {
        return Ok(Vec::new());
    }
    let text = fs::read_to_string(path)?;
    Ok(serde_json::from_str(&text).unwrap_or_default())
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

/// 榜单标题。
///
/// 浙江是本项目的原生场景，标题沿用既有叫法（页面、文档、路演稿都对着它）。
/// 其他数据源**不许顶这个地名**：用 qunmind 的新闻条目跑一遍，榜首却印着
/// 「浙江开放数据健康榜」，读者第一眼就被误导。缺平台信息时用中性标题，不猜。
fn board_title(platform: Option<&str>) -> String {
    match platform {
        Some(p) if p.contains("浙江") => "浙江开放数据健康榜（问题 Top 50）".to_string(),
        Some(p) => format!("{p} · 数据体检榜（问题 Top 50）"),
        None => "数据体检健康榜（问题 Top 50）".to_string(),
    }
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

pub fn aggregate(items_path: &str, catalog_path: &str, out_dir: &str) -> Result<Value> {
    let items = crate::audit::read_items(items_path)?;
    let catalog = load_catalog(catalog_path)?;
    let by_id: HashMap<&str, &CatalogRecord> = catalog.iter().map(|r| (r.id.as_str(), r)).collect();

    // 榜单标题里的数据源名：`audit` 把它写进同目录的 `run.json`。
    // 不能写死「浙江」——换个源（比如公众号日报条目）跑出来的榜会顶着浙江地名，
    // 读者第一眼就被误导。缺这个字段的老批次退回中性标题，不猜。
    let run_json = Path::new(out_dir).join("run.json");
    let platform = fs::read_to_string(&run_json)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v["platform"].as_str().map(str::to_string));

    // 基准日同理，但**不允许缺**：数据源名缺了只是标题变中性，
    // 基准日缺了「几天没更新」就整个不存在。
    let base = base_date_of(&run_json.to_string_lossy())?;

    // 时效性
    let mut lags: Vec<i64> = Vec::new();
    let mut overdue = 0usize;
    for it in &items {
        let Some(ut) = by_id
            .get(it.id.as_str())
            .and_then(|r| r.update_time.clone())
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let Some(d) = lag_days(&ut, base) else {
            continue;
        };
        lags.push(d.max(0));
        // 「逾期」的判定只有 `checks::Facts::overdue` 一处实现，
        // 这里不再自己写 `d > limit`——两处各写一遍就是下一个分叉点。
        if crate::checks::Facts::with_catalog(it, Some(&ut), base).overdue() {
            overdue += 1;
        }
    }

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
        .filter(|i| crate::scoring::STOPPED_CYCLES.contains(&i.cycle_str().as_str()))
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
        if crate::scoring::STOPPED_CYCLES.contains(&i.cycle_str().as_str()) {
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
        "stoppedUpdate": stopped.len(),
        "lagMedianDays": median(lags.iter().map(|d| *d as f64).collect()).map(|m| m as i64),
        "lagOver90Days": lags.iter().filter(|d| **d > crate::checks::LAG_WARN_DAYS).count(),
        "lagOver365Days": lags.iter().filter(|d| **d > crate::checks::LAG_LONG_DAYS).count(),
        "claimedCycleOverdue": overdue,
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
    let mut md = vec![
        format!("# {}", board_title(platform.as_deref())),
        String::new(),
        format!(
            "体检范围：{n} 个数据集；有样例：{}；样例级平均空值率：{:.1}%；字段不一致：{}；停更标注：{}；超 90 天未更新：{}",
            with_preview.len(),
            summary["emptyRateMean"].as_f64().unwrap_or(0.0) * 100.0,
            mismatch.len(),
            stopped.len(),
            // 时效性不进分数（`overdue-claim` 权重 0），但读者必须看得见——
            // 新闻批次里「一年前的旧闻混进今天的日报」比「摘要太短」严重得多，
            // 只把它留在 summary.json 里等于没报。
            summary["lagOver90Days"].as_u64().unwrap_or(0)
        ),
        String::new(),
        "| # | 数据集 | 部门 | 声明列 | 样例列 | 类型 | 空值率 | 全空列 | 说明 | 停更 |"
            .to_string(),
        "|---|---|---|---|---|---|---|---|---|---|".to_string(),
    ];
    for (k, i) in ranked.iter().take(50).enumerate() {
        md.push(format!(
            "| {} | {} | {} | {} | {} | {} | {:.1}% | {} | {} | {} |",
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
            i.empty_rate * 100.0,
            i.all_empty_cols,
            desc_cell(i.desc_len),
            if crate::scoring::STOPPED_CYCLES.contains(&i.cycle_str().as_str()) {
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

    /// 榜单标题不能把「浙江」硬编码到别的数据源头上。
    ///
    /// 用 qunmind 的新闻条目跑一遍，榜首印着「浙江开放数据健康榜」——数据是新闻，
    /// 地名却是浙江。这是最容易被忽略的误导：标题没人当数据处理，也就没人校验。
    #[test]
    fn board_title_never_claims_zhejiang_for_other_platforms() {
        assert_eq!(
            board_title(Some("浙江省公共数据开放平台")),
            "浙江开放数据健康榜（问题 Top 50）",
            "浙江场景沿用既有叫法"
        );
        assert_eq!(
            board_title(Some("公众号日报（qunmind 条目）")),
            "公众号日报（qunmind 条目） · 数据体检榜（问题 Top 50）"
        );
        assert!(
            !board_title(Some("公众号日报（qunmind 条目）")).contains("浙江"),
            "非浙江数据源不许出现浙江地名"
        );
        assert_eq!(
            board_title(None),
            "数据体检健康榜（问题 Top 50）",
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
