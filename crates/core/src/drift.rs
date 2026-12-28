//! 周度漂移对比：把两次体检的 `summary.json` 摆在一起，判断指标是否漂了。
//!
//! 本模块在纯函数层：不读文件、不联网，`cli` 负责 IO，单测可以全速跑。
//!
//! 口径三条（改之前先想清楚）：
//!
//! 1. **比例类**指标按「占 `audited` 的百分比点数（pp）」比，不比绝对条数。
//!    数据集总量每周都在变，绝对条数涨了不代表质量变了。
//! 2. **绝对类**指标（中位滞后天数、空值率中位数）按原单位比。
//! 3. `audited` 本身只记录不告警——平台增删数据集是常态。
//!
//! 关键约束：跑批不健康时**不判漂移**（见 [`Verdict::Suspect`]）。否则一次跑批
//! 抖动就会把脏数字写进基线，此后所有对比全部失真。这比漏报一次漂移贵得多。

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// `summary.json` 的结构版本。
///
/// 为什么要版本号：字段改名 / 增删时，读侧拿到的是 `None`，下游脚本再把它当 0，
/// 于是「读不到」变成「没有问题」——这跟把空数据当成「平台没给样例」是同一类假绿。
/// 有了版本号，读侧可以先判断「这份文件是不是我认识的形状」。
///
/// 版本规则：只增不改。新增字段 → 版本不变（老读者忽略它，性质安全）；
/// 字段改名 / 改单位 / 改语义 → 版本 +1，老程序读到更高版本必须拒绝。
pub const SUMMARY_SCHEMA_VERSION: u32 = 1;

/// 指标键清单（camelCase，与产物里逐字一致）。
///
/// `fields` 这把锁就是对着这张表做的双向闭包：文件里有的必须列进 `fields`，
/// 列进 `fields` 的必须真的在文件里。任何一头对不上都说明文件被改过。
pub const METRIC_KEYS: [&str; 12] = [
    "audited",
    "withPreview",
    "schemaMismatch",
    "stoppedUpdate",
    "claimedCycleOverdue",
    "allEmptyColumnDatasets",
    "noColumnList",
    "emptyRateOver30",
    "emptyRateMedian",
    "emptyRateP90",
    "lagMedianDays",
    "lagSampleCount",
];

/// `summary.json` 的读侧视图。
///
/// 字段全为 `Option`：基线可能来自旧版本代码，缺字段必须当「不知道」，
/// 不能当 0——否则新增字段的第一周会凭空报一次漂移。
/// 未列出的字段（`byDept` / `updateCycle` / `mismatchKinds`）反序列化时被忽略：
/// 它们逐周波动大，放进基线只会让 PR diff 变成噪音。
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    /// 采集日期（`YYYY-MM-DD`）。只有基线文件带，CI 新鲜产出的 summary 没有。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub captured_at: Option<String>,
    /// 采集时的提交号，用于追溯「这条基线是哪一版代码跑出来的」。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_commit: Option<String>,
    /// 结构版本。缺省视为「旧版文件」（见 [`Summary::validate_against`]）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema_version: Option<u32>,
    /// 本文件里**确实写了值**的指标名清单。
    ///
    /// 它不是为了好看：读者拿 `fields` 就知道该期待哪些键，
    /// 不用写 `if let Some(x)` 去猜，也不会把「文件里没有」误当「值是 0」。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fields: Option<Vec<String>>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audited: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub with_preview: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema_mismatch: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stopped_update: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claimed_cycle_overdue: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub all_empty_column_datasets: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_column_list: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty_rate_over30: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty_rate_median: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty_rate_p90: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lag_median_days: Option<i64>,
    /// 能算出滞后天数的条目数（`lagMedianDays` 的分母）。老基线没有这个字段 → `None`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lag_sample_count: Option<u64>,
}

impl Summary {
    /// 从 `summary.json` 的 JSON 值读指标。
    ///
    /// 同时接受两种形状：直接是 summary 本体，或包在 `{"summary": {...}}` 里。
    /// 后者是为了让「一次跑批的全量快照」也能直接拿来当基线用。
    ///
    /// 解析成功后还要过 [`Summary::validate_against`]：版本太新、字段清单与
    /// 文件内容对不上，都会在这里报错，而不是让下游读出一串 `None` 再算成 0。
    ///
    /// # Errors
    /// JSON 结构不是对象、字段类型对不上、版本比本程序新、
    /// 或 `fields` 与文件里的键不一致时返回错误。
    pub fn from_value(mut v: Value) -> crate::Result<Self> {
        if let Some(inner) = v.get("summary") {
            v = inner.clone();
        }
        let s: Self = serde_json::from_value(v.clone())?;
        s.validate_against(&v)?;
        Ok(s)
    }

    /// 这份文件是不是本程序认识的形状。
    ///
    /// 三条判定：
    /// 1. `schemaVersion` 比 [`SUMMARY_SCHEMA_VERSION`] 新 → 拒读。
    ///    硬读的后果是新字段全变 `None`，下游算成 0，看起来「没有漂移」。
    /// 2. `fields` 列了某个键但文件里没有 → 拒读（文件被截断或被手改过）。
    /// 3. 文件里有指标键但 `fields` 没列 → 拒读（写侧忘了更新清单，
    ///    读者按清单取值会漏掉那个指标，而漏掉的指标不会报错）。
    ///
    /// 没有 `schemaVersion` / `fields` 的老文件按「旧版」接受：
    /// 拒绝它们等于让仓库里已有的基线一夜之间不可用，那是另一种谎。
    fn validate_against(&self, v: &Value) -> crate::Result<()> {
        if let Some(ver) = self.schema_version {
            if ver > SUMMARY_SCHEMA_VERSION {
                return Err(crate::Error::Other(format!(
                    "summary 的 schemaVersion={ver}，比本程序认识的 \
                     {SUMMARY_SCHEMA_VERSION} 新：硬读会把不认识的字段当成 0，\
                     所以这里直接拒绝——请升级 assay，或换一份同版本的基线"
                )));
            }
        }
        let Some(listed) = &self.fields else {
            return Ok(());
        };
        let Some(obj) = v.as_object() else {
            return Ok(());
        };
        for name in listed {
            if !obj.contains_key(name) {
                return Err(crate::Error::Other(format!(
                    "summary 的 fields 声称有 `{name}`，但文件里没有——这份基线不可信"
                )));
            }
        }
        for key in METRIC_KEYS {
            if obj.contains_key(key) && !listed.iter().any(|l| l == key) {
                return Err(crate::Error::Other(format!(
                    "summary 里有指标 `{key}`，但 fields 没列它——\
                     字段清单与文件内容不一致，按清单读会漏掉这个指标"
                )));
            }
        }
        Ok(())
    }

    /// 某个指标键在这份 summary 里是否有值。
    fn has_metric(&self, key: &str) -> bool {
        match key {
            "audited" => self.audited.is_some(),
            "withPreview" => self.with_preview.is_some(),
            "schemaMismatch" => self.schema_mismatch.is_some(),
            "stoppedUpdate" => self.stopped_update.is_some(),
            "claimedCycleOverdue" => self.claimed_cycle_overdue.is_some(),
            "allEmptyColumnDatasets" => self.all_empty_column_datasets.is_some(),
            "noColumnList" => self.no_column_list.is_some(),
            "emptyRateOver30" => self.empty_rate_over30.is_some(),
            "emptyRateMedian" => self.empty_rate_median.is_some(),
            "emptyRateP90" => self.empty_rate_p90.is_some(),
            "lagMedianDays" => self.lag_median_days.is_some(),
            "lagSampleCount" => self.lag_sample_count.is_some(),
            _ => false,
        }
    }

    /// 当前有值的指标名，顺序与 [`METRIC_KEYS`] 一致。
    #[must_use]
    pub fn metric_names_present(&self) -> Vec<String> {
        METRIC_KEYS
            .iter()
            .filter(|k| self.has_metric(k))
            .map(|k| (*k).to_string())
            .collect()
    }

    /// 写成基线文件的文本（pretty JSON，字段缺省即省略）。
    ///
    /// 写的时候自动盖上 `schemaVersion` 与 `fields`：两者都由本函数推导，
    /// 不让人手填。手填的字段清单迟早和文件对不上，而那时候没人会发现。
    ///
    /// 注意：**只在基线路径上盖章**（`drift` 写 `baseline/summary.json`）。
    /// `out/summary.json` 不盖，因为它会被 `export` 原样嵌进冻结的
    /// `web/data.json`——给那里加键等于悄悄改一份已发布产物，
    /// 该走「重新冻结 + 重算 MANIFEST」的正规流程，不能夹在这里做。
    ///
    /// # Errors
    /// 序列化失败时返回 [`crate::Error::Json`]（正常不会发生）。
    pub fn to_baseline_text(&self) -> crate::Result<String> {
        let mut stamped = self.clone();
        stamped.schema_version = Some(SUMMARY_SCHEMA_VERSION);
        stamped.fields = Some(self.metric_names_present());
        Ok(serde_json::to_string_pretty(&stamped)?)
    }
}

/// 漂移阈值。**全部是经验值**，需要按实测校准，别当定理用。
///
/// 校准方法见 `docs/audit/README.md`：连续跑 4 周，取真实波动的 P95 再留一倍余量。
#[derive(Debug, Clone, Copy)]
pub struct Thresholds {
    /// 样例覆盖率（`withPreview / audited`）下跌超过这么多 pp → 判跑批异常。
    pub preview_drop_pp: f64,
    /// 比例类指标变化超过这么多 pp → 判漂移。
    pub ratio_pp: f64,
    /// 中位滞后天数变化超过这么多天 → 判漂移。
    pub lag_days: i64,
    /// 空值率中位数变化超过这个绝对值（0~1）→ 判漂移。
    pub empty_rate: f64,
    /// 目录条目数减少超过这个比例 → 判跑批异常（多半是分页/接口坏了）。
    pub audited_drop: f64,
    /// 「能算出滞后」的样本占比下跌超过这么多 pp → 判跑批异常。
    ///
    /// 平台降级时会返回「页数条数都对、只有字段大面积空掉」的目录：2026-12-08 那批
    /// 82% 的条目没有 `updateTime`，滞后中位数被削到 165 天（真值 130），
    /// 而当时所有指标都「在阈值内」。这类降级不撞 `preview_drop_pp`，得单独一条。
    pub lag_sample_drop_pp: f64,
}

impl Default for Thresholds {
    fn default() -> Self {
        Self {
            preview_drop_pp: 5.0,
            ratio_pp: 2.0,
            lag_days: 14,
            empty_rate: 0.05,
            audited_drop: 0.2,
            lag_sample_drop_pp: 20.0,
        }
    }
}

/// 单个指标的显示单位。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    /// 百分数（值已乘 100）或百分比点数。
    Percent,
    /// 天。
    Days,
    /// 条。
    Count,
}

/// 单条指标的判定。
///
/// `Info` 不是「通过」，而是「这个指标只记录、不告警」——`audited` 用这一档。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Stable,
    Drift,
    Info,
}

/// 一行对比结果。
///
/// `baseline` / `current` 用 [`Unit`] 指定的单位；`delta` 是 `current - baseline`。
#[derive(Debug, Clone)]
pub struct MetricDelta {
    pub name: &'static str,
    pub baseline: f64,
    pub current: f64,
    pub delta: f64,
    pub unit: Unit,
    pub level: Level,
}

/// 样例覆盖率对比。这一项单独拿出来，因为它是「数据可不可信」的前置判断。
///
/// 指标是 `withPreview / audited`——**有样例数据行的条数 / 体检总条数**，
/// 见 `aggregate.rs` 的 `items.filter(|i| i.sample_rows > 0)`。
///
/// 它**不是**「抓取成功率」：这个仓库从头到尾没有统计过抓取失败的条数，
/// `Summary` 里也没有那个字段（详情失败数只出现在日志里）。所有请求都成功、
/// 但源头不再返回样例时，这个比率一样会掉——2026-12 那次横幅就是这么被误读的。
#[derive(Debug, Clone, Copy)]
pub struct PreviewCoverage {
    pub baseline_pct: f64,
    pub current_pct: f64,
    pub drop_pp: f64,
}

/// 整体判定。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// 各指标都在阈值内。
    Healthy,
    /// 有指标越过阈值，值得开 PR 让人看。
    Drifted,
    /// 跑批本身不可信（样例覆盖率骤降 / 目录条目骤减），本轮不应更新基线。
    Suspect { reason: String },
}

impl Verdict {
    /// CLI 退出码：0 正常、1 漂移、2 跑批异常。
    ///
    /// 分开给码是为了让 workflow 能区分「该开 PR」和「该判失败」——
    /// 两者都非零，但处置完全相反。
    pub fn exit_code(&self) -> i32 {
        match self {
            Verdict::Healthy => 0,
            Verdict::Drifted => 1,
            Verdict::Suspect { .. } => 2,
        }
    }
}

/// 对比报告。
#[derive(Debug, Clone)]
pub struct DriftReport {
    pub verdict: Verdict,
    pub coverage: Option<PreviewCoverage>,
    pub deltas: Vec<MetricDelta>,
    pub baseline_captured_at: Option<String>,
    pub current_captured_at: Option<String>,
}

impl DriftReport {
    /// 渲染成 Markdown。PR 正文与 `docs/audit/latest.md` 用同一份文本，
    /// 避免「PR 里说的」和「存档里的」对不上。
    pub fn to_markdown(&self) -> String {
        let mut s = String::new();
        s.push_str("# 周度体检漂移报告\n\n");

        match &self.verdict {
            Verdict::Healthy => s.push_str("**判定：正常。** 各指标均在阈值内。\n\n"),
            Verdict::Drifted => s.push_str(
                "**判定：漂移。** 下表标 `漂移` 的指标越过了阈值，请确认是否接受为新常态。\n\n",
            ),
            Verdict::Suspect { reason } => s.push_str(&format!(
                "**判定：跑批不可信，未更新基线。** {reason}\n\n\
                 > 本轮数据不进入对照系。先分清是哪一种：源头不再返回样例（平台侧），\
                 还是本项目的解析/抓取逻辑变了。前者要重新确认基线，后者要修代码。\
                 修好后用 `workflow_dispatch` 重跑。\n\n"
            )),
        }

        if let Some(at) = &self.baseline_captured_at {
            s.push_str(&format!("- 基线采集日：{at}\n"));
        }
        if let Some(at) = &self.current_captured_at {
            s.push_str(&format!("- 本次采集日：{at}\n"));
        }
        if let Some(h) = &self.coverage {
            // 0 变化时 `-0.0` 会打印成 "-0.00pp"，这里显式归零。
            // 用精确的 `== 0.0` 而不是 `< 0.005`：`drop_pp` 出自 `round2`
            // （两位小数），值域是 0.01 的倍数，0.005 从生成路径上不可达。
            // 写一个到不了的半格阈值只会让人以为存在中间值；前提由
            // `coverage_drop_pp_is_always_two_decimals` 钉住。
            let change_pp = if h.drop_pp == 0.0 { 0.0 } else { -h.drop_pp };
            s.push_str(&format!(
                "- 样例覆盖率：{:.2}% → {:.2}%（{change_pp:+.2}pp）\n",
                h.baseline_pct, h.current_pct
            ));
        }
        s.push('\n');

        s.push_str("| 指标 | 基线 | 本次 | 变化 | 判定 |\n|---|---:|---:|---:|---|\n");
        for d in &self.deltas {
            s.push_str(&format!(
                "| {} | {} | {} | {} | {} |\n",
                d.name,
                fmt_value(d.baseline, d.unit),
                fmt_value(d.current, d.unit),
                fmt_delta(d.delta, d.unit),
                match d.level {
                    Level::Stable => "正常",
                    Level::Drift => "**漂移**",
                    Level::Info => "仅记录",
                }
            ));
        }

        s.push_str(
            "\n> 口径：比例类指标按占 `audited` 的百分比点数（pp）比，不比绝对条数；\
             `体检条目数` 只记录不告警，因为平台增删数据集是常态。\n\
             > 阈值是经验值，需按实测校准，见 `docs/audit/README.md`。\n",
        );

        // 处置步骤随报告走：报告可能以 PR 正文、issue 正文或产物文件三种形态
        // 被读到，读的人不该再去别处拼「接下来该干什么」。2026-12-14 的漂移
        // issue（#435）只有判定没有接受流程，基线冻结一周后又撞上不可信
        // （#451），两个 issue 互相堵着。
        match &self.verdict {
            Verdict::Healthy => {}
            Verdict::Drifted => s.push_str(
                "\n## 处置\n\n\
                 接受为新常态 = 合并漂移 PR，基线随合并前进。\n\
                 没有 `AUDIT_PAT` 时本报告以 issue 交付，基线不会自己前进：\
                 从该次运行的 Artifacts 下载 `summary.json`（保留 30 天，过期就用 \
                 `workflow_dispatch` 重跑全量），在分支上跑：\n\n\
                 ```bash\n\
                 assay drift --baseline baseline/summary.json \\\n  \
                   --current <下载的 summary.json> \\\n  \
                   --write-baseline baseline/summary.json\n\
                 ```\n\n\
                 把更新后的基线开 PR 合并。不要手改基线数字——手填的基线没有采集凭据，\
                 下一次对比就失去对照系。\n",
            ),
            Verdict::Suspect { .. } => s.push_str(
                "\n## 处置\n\n\
                 先用 `workflow_dispatch` 重跑一次全量，区分平台一时抖动与源头真变了：\
                 重跑恢复，关掉失败 issue 即可，基线不用动。\n\
                 连续两周都不可信，先查平台接口返回结构是否变了，再考虑阈值\
                 （见 `docs/audit/README.md`）。\n\
                 确认源头永久变了、要重新确认基线时，只能在本地用一份可信的全量跑批\
                 重新落基线并开 PR 说明理由；不要为了变绿手改基线或放宽闸门——\
                 那等于把「源头变差」记成「正常」。\n",
            ),
        }
        s
    }
}

/// 对比两份 summary。
///
/// 判定顺序：先查跑批健康度（不可信则直接 [`Verdict::Suspect`]），
/// 再看各指标是否越过阈值。顺序不能反——不健康的跑批，任何指标都不作数。
///
/// 缺失字段（`None`）一律跳过，不参与对比，也不报错。
pub fn compare(baseline: &Summary, current: &Summary, th: &Thresholds) -> DriftReport {
    let coverage = match (
        ratio(baseline.with_preview, baseline.audited),
        ratio(current.with_preview, current.audited),
    ) {
        (Some(b), Some(c)) => Some(PreviewCoverage {
            baseline_pct: round2(b * 100.0),
            current_pct: round2(c * 100.0),
            drop_pp: round2((b - c) * 100.0),
        }),
        _ => None,
    };

    let mut suspect: Option<String> = None;

    if let Some(h) = &coverage {
        if h.drop_pp > th.preview_drop_pp {
            suspect = Some(format!(
                "样例覆盖率 {:.2}% → {:.2}%（跌 {:.2}pp，阈值 {:.2}pp）",
                h.baseline_pct, h.current_pct, h.drop_pp, th.preview_drop_pp
            ));
        }
    }

    // 目录条目骤减：更可能是分页参数被忽略、接口改了返回结构，而不是数据真的少了。
    if let (Some(b), Some(c)) = (baseline.audited, current.audited) {
        if b > 0 && (c as f64) < b as f64 * (1.0 - th.audited_drop) {
            suspect.get_or_insert_with(|| {
                format!(
                    "目录条目 {b} → {c}（减少 {:.1}%，阈值 {:.0}%）",
                    (1.0 - c as f64 / b as f64) * 100.0,
                    th.audited_drop * 100.0
                )
            });
        }
    }

    // 滞后样本覆盖率塌陷：和样例覆盖率是两回事，别合并。样例还在、时间戳没了的时候，
    // `lagMedianDays` / `lagOver90Days` 会拿一小撮样本算出一个看着正常的数。
    if let (Some(b), Some(c)) = (
        ratio(baseline.lag_sample_count, baseline.audited),
        ratio(current.lag_sample_count, current.audited),
    ) {
        let drop_pp = round2((b - c) * 100.0);
        if drop_pp > th.lag_sample_drop_pp {
            suspect.get_or_insert_with(|| {
                format!(
                    "滞后样本覆盖率 {:.2}% → {:.2}%（跌 {:.2}pp，阈值 {:.2}pp）：滞后指标是在被削薄的样本上算的",
                    b * 100.0, c * 100.0, drop_pp, th.lag_sample_drop_pp
                )
            });
        }
    }

    let mut deltas: Vec<MetricDelta> = Vec::new();

    deltas.extend(ratio_delta(
        "字段一致性问题占比",
        baseline.schema_mismatch,
        current.schema_mismatch,
        baseline.audited,
        current.audited,
        th.ratio_pp,
    ));
    deltas.extend(ratio_delta(
        "停更占比",
        baseline.stopped_update,
        current.stopped_update,
        baseline.audited,
        current.audited,
        th.ratio_pp,
    ));
    deltas.extend(ratio_delta(
        "声称周期已逾期占比",
        baseline.claimed_cycle_overdue,
        current.claimed_cycle_overdue,
        baseline.audited,
        current.audited,
        th.ratio_pp,
    ));
    deltas.extend(ratio_delta(
        "整列为空的数据集占比",
        baseline.all_empty_column_datasets,
        current.all_empty_column_datasets,
        baseline.audited,
        current.audited,
        th.ratio_pp,
    ));
    deltas.extend(ratio_delta(
        "无列清单占比",
        baseline.no_column_list,
        current.no_column_list,
        baseline.audited,
        current.audited,
        th.ratio_pp,
    ));

    deltas.extend(value_delta(
        "空值率中位数",
        baseline.empty_rate_median.map(|v| v * 100.0),
        current.empty_rate_median.map(|v| v * 100.0),
        th.empty_rate * 100.0,
        Unit::Percent,
    ));
    deltas.extend(value_delta(
        "中位滞后天数",
        baseline.lag_median_days.map(|v| v as f64),
        current.lag_median_days.map(|v| v as f64),
        th.lag_days as f64,
        Unit::Days,
    ));

    // 只记录不告警：总量变化本身没有好坏，解释它需要人看新增/消失的是哪些数据集。
    if let (Some(b), Some(c)) = (baseline.audited, current.audited) {
        deltas.push(MetricDelta {
            name: "体检条目数",
            baseline: b as f64,
            current: c as f64,
            delta: c as f64 - b as f64,
            unit: Unit::Count,
            level: Level::Info,
        });
    }

    let verdict = match suspect {
        Some(reason) => Verdict::Suspect { reason },
        None if deltas.iter().any(|d| d.level == Level::Drift) => Verdict::Drifted,
        None => Verdict::Healthy,
    };

    DriftReport {
        verdict,
        coverage,
        deltas,
        baseline_captured_at: baseline.captured_at.clone(),
        current_captured_at: current.captured_at.clone(),
    }
}

fn ratio(num: Option<u64>, den: Option<u64>) -> Option<f64> {
    match (num, den) {
        (Some(n), Some(d)) if d > 0 => Some(n as f64 / d as f64),
        _ => None,
    }
}

fn ratio_delta(
    name: &'static str,
    b_num: Option<u64>,
    c_num: Option<u64>,
    b_den: Option<u64>,
    c_den: Option<u64>,
    limit_pp: f64,
) -> Option<MetricDelta> {
    let b = ratio(b_num, b_den)? * 100.0;
    let c = ratio(c_num, c_den)? * 100.0;
    let delta = c - b;
    Some(MetricDelta {
        name,
        baseline: round2(b),
        current: round2(c),
        delta: round2(delta),
        unit: Unit::Percent,
        level: if delta.abs() >= limit_pp {
            Level::Drift
        } else {
            Level::Stable
        },
    })
}

fn value_delta(
    name: &'static str,
    b: Option<f64>,
    c: Option<f64>,
    limit: f64,
    unit: Unit,
) -> Option<MetricDelta> {
    let (b, c) = (b?, c?);
    let delta = c - b;
    Some(MetricDelta {
        name,
        baseline: round2(b),
        current: round2(c),
        delta: round2(delta),
        unit,
        level: if delta.abs() >= limit {
            Level::Drift
        } else {
            Level::Stable
        },
    })
}

fn fmt_value(v: f64, unit: Unit) -> String {
    match unit {
        Unit::Percent => format!("{v:.2}%"),
        Unit::Days => format!("{v:.0} 天"),
        Unit::Count => format!("{:.0}", v),
    }
}

fn fmt_delta(v: f64, unit: Unit) -> String {
    match unit {
        Unit::Percent => format!("{v:+.2}pp"),
        Unit::Days => format!("{v:+.0} 天"),
        Unit::Count => format!("{v:+.0}"),
    }
}

/// 两位小数。全项目只有 [`crate::util::round_to`] 一份实现——这里曾经自带一份
/// `(x * 100.0).round() / 100.0`，与 `scoring` 的半值取偶在 `0.125` 这类输入上差一位。
fn round2(x: f64) -> f64 {
    crate::util::round_to(x, 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 基准场景：24,322 条，样例覆盖率约 81.5%。
    fn base() -> Summary {
        Summary {
            captured_at: Some("2026-11-18".into()),
            audited: Some(24_322),
            with_preview: Some(19_830),
            schema_mismatch: Some(1_284),
            stopped_update: Some(8_843),
            claimed_cycle_overdue: Some(2_940),
            all_empty_column_datasets: Some(3_976),
            no_column_list: Some(129),
            empty_rate_median: Some(0.0),
            empty_rate_p90: Some(0.2),
            lag_median_days: Some(115),
            lag_sample_count: Some(24_000),
            ..Default::default()
        }
    }

    #[test]
    fn identical_summary_is_healthy() {
        let r = compare(&base(), &base(), &Thresholds::default());
        assert_eq!(r.verdict, Verdict::Healthy);
        assert_eq!(r.verdict.exit_code(), 0);
    }

    #[test]
    fn ratio_jump_is_drift() {
        let mut now = base();
        // 字段一致性问题从 5.28% 涨到 8.5%，越 2pp 阈值
        now.schema_mismatch = Some(2_067);
        let r = compare(&base(), &now, &Thresholds::default());
        assert_eq!(r.verdict, Verdict::Drifted);
        assert_eq!(r.verdict.exit_code(), 1);
        let d = r
            .deltas
            .iter()
            .find(|d| d.name == "字段一致性问题占比")
            .unwrap();
        assert_eq!(d.level, Level::Drift);
        assert!(d.delta > 2.0, "{:?}", d);
    }

    #[test]
    fn lag_days_is_drift() {
        let mut now = base();
        now.lag_median_days = Some(140);
        let r = compare(&base(), &now, &Thresholds::default());
        assert_eq!(r.verdict, Verdict::Drifted);
    }

    #[test]
    fn preview_drop_beats_everything() {
        let mut now = base();
        // 样例覆盖率从 81.5% 掉到 50%，同时指标看起来「变好」了
        now.with_preview = Some(12_161);
        now.schema_mismatch = Some(10);
        let r = compare(&base(), &now, &Thresholds::default());
        match r.verdict {
            Verdict::Suspect { .. } => {}
            other => panic!("期望 Suspect，得到 {other:?}"),
        }
        assert_eq!(r.verdict.exit_code(), 2);
    }

    /// 样例还在、时间戳没了：滞后指标会在一小撮样本上给出一个看着正常的数。
    /// 2026-12-08 那批 82% 没有 `updateTime`，中位滞后 115 → 165 天，当时所有指标
    /// 都在阈值内，没人发现是样本被削薄。
    #[test]
    fn lag_sample_collapse_is_suspect() {
        let mut now = base();
        now.lag_sample_count = Some(4_250);
        now.lag_median_days = Some(165);
        let r = compare(&base(), &now, &Thresholds::default());
        match r.verdict {
            Verdict::Suspect { ref reason } => {
                assert!(reason.contains("滞后样本覆盖率"), "{reason}");
            }
            other => panic!("期望 Suspect，得到 {other:?}"),
        }
        assert_eq!(r.verdict.exit_code(), 2, "判可疑就该挡住基线前进");
    }

    /// 老基线没有 `lagSampleCount`：不知道就别判，免得新字段上线第一周凭空红一次。
    #[test]
    fn missing_lag_sample_count_is_not_judged() {
        let mut old = base();
        old.lag_sample_count = None;
        let mut now = base();
        now.lag_sample_count = Some(10);
        let r = compare(&old, &now, &Thresholds::default());
        assert!(
            !matches!(r.verdict, Verdict::Suspect { .. }),
            "{:?}",
            r.verdict
        );
    }

    #[test]
    fn catalog_shrink_is_suspect() {
        let mut now = base();
        now.audited = Some(9_000);
        now.with_preview = Some(7_400);
        let r = compare(&base(), &now, &Thresholds::default());
        assert!(
            matches!(r.verdict, Verdict::Suspect { .. }),
            "{:?}",
            r.verdict
        );
    }

    #[test]
    fn missing_fields_do_not_invent_drift() {
        let bare = Summary::default();
        let r = compare(&bare, &base(), &Thresholds::default());
        assert_eq!(r.verdict, Verdict::Healthy);
        assert!(r.coverage.is_none());
        // 缺字段的指标整行跳过，不留 0 值假象
        assert!(r.deltas.iter().all(|d| d.name != "中位滞后天数"));
    }

    #[test]
    fn audited_change_is_info_only() {
        let mut now = base();
        now.audited = Some(25_000);
        now.with_preview = Some(20_400);
        let r = compare(&base(), &now, &Thresholds::default());
        let d = r.deltas.iter().find(|d| d.name == "体检条目数").unwrap();
        assert_eq!(d.level, Level::Info);
        assert_eq!(r.verdict, Verdict::Healthy, "总量变化不该告警");
    }

    #[test]
    fn parses_summary_wrapped_and_raw() {
        let raw: Value = serde_json::json!({
            "audited": 100, "withPreview": 80,
            "byDept": {"某厅": {"n": 1}},
            "updateCycle": {"365": 3},
        });
        let s = Summary::from_value(raw).unwrap();
        assert_eq!(s.audited, Some(100));
        assert_eq!(s.with_preview, Some(80));

        let wrapped: Value = serde_json::json!({
            "summary": {"audited": 7}, "something": 1
        });
        assert_eq!(Summary::from_value(wrapped).unwrap().audited, Some(7));
    }

    /// 11 个指标名逐个单点打开：`has_metric` 的那张 match 表少写一行时，
    /// 「本批有哪些指标」会安静地少一格——曲线上就是一条永远不出现的线。
    #[test]
    fn every_metric_key_is_reported_when_only_it_has_a_value() {
        let cases: Vec<(&str, Summary)> = vec![
            (
                "audited",
                Summary {
                    audited: Some(1),
                    ..Default::default()
                },
            ),
            (
                "withPreview",
                Summary {
                    with_preview: Some(1),
                    ..Default::default()
                },
            ),
            (
                "schemaMismatch",
                Summary {
                    schema_mismatch: Some(1),
                    ..Default::default()
                },
            ),
            (
                "stoppedUpdate",
                Summary {
                    stopped_update: Some(1),
                    ..Default::default()
                },
            ),
            (
                "claimedCycleOverdue",
                Summary {
                    claimed_cycle_overdue: Some(1),
                    ..Default::default()
                },
            ),
            (
                "allEmptyColumnDatasets",
                Summary {
                    all_empty_column_datasets: Some(1),
                    ..Default::default()
                },
            ),
            (
                "noColumnList",
                Summary {
                    no_column_list: Some(1),
                    ..Default::default()
                },
            ),
            (
                "emptyRateOver30",
                Summary {
                    empty_rate_over30: Some(1),
                    ..Default::default()
                },
            ),
            (
                "emptyRateMedian",
                Summary {
                    empty_rate_median: Some(0.1),
                    ..Default::default()
                },
            ),
            (
                "emptyRateP90",
                Summary {
                    empty_rate_p90: Some(0.2),
                    ..Default::default()
                },
            ),
            (
                "lagMedianDays",
                Summary {
                    lag_median_days: Some(115),
                    ..Default::default()
                },
            ),
            (
                "lagSampleCount",
                Summary {
                    lag_sample_count: Some(400),
                    ..Default::default()
                },
            ),
        ];
        assert_eq!(cases.len(), METRIC_KEYS.len(), "清单要盖住每一个指标键");
        for (key, s) in cases {
            assert_eq!(
                s.metric_names_present(),
                vec![key.to_string()],
                "{key} 有值却没被列出来"
            );
        }
    }

    #[test]
    fn baseline_text_omits_unknown_fields() {
        let text = base().to_baseline_text().unwrap();
        assert!(text.contains("\"audited\": 24322"));
        assert!(!text.contains("null"), "未知字段应省略而不是写 null");
        assert!(!text.contains("byDept"));
    }

    #[test]
    fn markdown_carries_verdict_and_rows() {
        let mut now = base();
        now.schema_mismatch = Some(2_067);
        let md = compare(&base(), &now, &Thresholds::default()).to_markdown();
        assert!(md.contains("判定：漂移"));
        assert!(md.contains("字段一致性问题占比"));
        assert!(md.contains("**漂移**"));
    }

    #[test]
    fn suspect_markdown_says_baseline_untouched() {
        let mut now = base();
        now.with_preview = Some(1_000);
        let md = compare(&base(), &now, &Thresholds::default()).to_markdown();
        assert!(md.contains("未更新基线"));
    }

    /// 漂移报告必须自带接受流程。issue 形态交付时没有 PR 可合，
    /// 报告里不写「下载产物、跑命令、开 PR」，基线就永远冻结在旧常态，
    /// 同一份漂移每周重报（#435 冻了一周，下一周撞上 #451）。
    #[test]
    fn drifted_markdown_carries_acceptance_steps() {
        let mut now = base();
        now.schema_mismatch = Some(2_067);
        let md = compare(&base(), &now, &Thresholds::default()).to_markdown();
        assert!(md.contains("## 处置"), "漂移报告缺处置段：\n{md}");
        assert!(md.contains("--write-baseline"), "缺接受命令：\n{md}");
        assert!(md.contains("不要手改基线"), "缺手改禁令：\n{md}");
    }

    /// 不可信报告必须自带重跑与重新确认基线的路径，且明说不许为变绿改基线。
    #[test]
    fn suspect_markdown_carries_rerun_steps() {
        let mut now = base();
        now.with_preview = Some(1_000);
        let md = compare(&base(), &now, &Thresholds::default()).to_markdown();
        assert!(md.contains("## 处置"), "不可信报告缺处置段：\n{md}");
        assert!(md.contains("workflow_dispatch"), "缺重跑路径：\n{md}");
        assert!(md.contains("不要为了变绿"), "缺变绿禁令：\n{md}");
    }

    /// 正常报告不带处置段：没事的时候写一堆处置步骤，只会训练人跳过整份报告。
    #[test]
    fn healthy_markdown_has_no_disposal_section() {
        let md = compare(&base(), &base(), &Thresholds::default()).to_markdown();
        assert!(!md.contains("## 处置"), "正常报告不该有处置段：\n{md}");
    }

    /// 样例覆盖率下降要在报告里显示成负数。
    ///
    /// `drop_pp` 存的是「掉了多少」，渲染时取负。符号丢了以后报告会写
    /// 「81.50% → 50.00%（+31.50pp）」——读者只会看到成功率「涨了 31 个点」，
    /// 而实际上这一批数据已经不可信。少一个 `-` 不会让任何测试挂掉。
    #[test]
    fn markdown_reports_capture_drop_with_minus_sign() {
        let r = DriftReport {
            verdict: Verdict::Healthy,
            coverage: Some(PreviewCoverage {
                baseline_pct: 81.5,
                current_pct: 50.0,
                drop_pp: 31.5,
            }),
            deltas: Vec::new(),
            baseline_captured_at: None,
            current_captured_at: None,
        };
        let md = r.to_markdown();
        assert!(md.contains("-31.50pp"), "覆盖率下降必须带负号：\n{md}");
        assert!(md.contains("样例覆盖率"), "指标叫法是口径的一部分：\n{md}");
        assert!(
            !md.contains("抓取成功率"),
            "这个指标不是「抓取成功率」——仓库里没有统计抓取失败条数的地方：\n{md}"
        );
    }

    /// 没有变化时不能打印 `-0.00pp`：负零会让读者以为有微小下降。
    #[test]
    fn markdown_never_prints_negative_zero() {
        let r = DriftReport {
            verdict: Verdict::Healthy,
            coverage: Some(PreviewCoverage {
                baseline_pct: 81.5,
                current_pct: 81.5,
                drop_pp: 0.0,
            }),
            deltas: Vec::new(),
            baseline_captured_at: None,
            current_captured_at: None,
        };
        let md = r.to_markdown();
        assert!(!md.contains("-0.00"), "不该出现负零：\n{md}");
    }

    /// 三个格式化函数的单位与符号。少了这条，把它们整体替换成空字符串
    /// 也不会有测试挂掉——报告会变成一张只有指标名、没有数字的表。
    #[test]
    fn formatters_keep_unit_and_sign() {
        assert_eq!(fmt_value(0.5, Unit::Percent), "0.50%");
        assert_eq!(fmt_value(3.7, Unit::Days), "4 天");
        assert_eq!(fmt_value(1234.6, Unit::Count), "1235");

        assert_eq!(fmt_delta(1.5, Unit::Percent), "+1.50pp");
        assert_eq!(fmt_delta(-2.4, Unit::Days), "-2 天");
        assert_eq!(fmt_delta(5.0, Unit::Count), "+5");
    }

    #[test]
    fn round2_normalizes_negative_zero() {
        assert_eq!(round2(1.234), 1.23);
        assert_eq!(round2(1.236), 1.24);
        assert_eq!(round2(-0.001), 0.0);
        // `-0.0 == 0.0` 为真，所以上面那句用位模式确认符号也归零了。
        assert!(round2(-0.001).is_sign_positive());
    }

    /// `to_markdown` 用 `drop_pp == 0.0` 判断「零变化」，前提是 `drop_pp`
    /// 只可能是两位小数（`compare` 里经 `round2` 生成，值域 0.01 的倍数，
    /// 0.005 不可达）。这条把前提钉住：精度若改成三位，0.005 变成可达，
    /// 这里先红，提醒回去重判那处比较与白名单里的同名条目。
    #[test]
    fn coverage_drop_pp_is_always_two_decimals() {
        let thresholds = Thresholds::default();
        for audited in [1_u64, 3, 7, 999, 24_322] {
            for preview in [
                0_u64,
                1,
                2,
                5,
                audited / 3,
                audited / 2,
                audited - 1,
                audited,
            ] {
                if preview > audited {
                    continue;
                }
                let summary = |preview: u64| Summary {
                    audited: Some(audited),
                    with_preview: Some(preview),
                    ..Default::default()
                };
                let r = compare(
                    &summary(preview),
                    &summary(preview.saturating_sub(1)),
                    &thresholds,
                );
                let pp = r.coverage.expect("两侧都有 audited / with_preview").drop_pp;
                let cents = pp * 100.0;
                assert!(
                    (cents - cents.round()).abs() < 1e-6,
                    "drop_pp = {pp} 不是两位小数（audited={audited}, preview={preview}）"
                );
            }
        }
    }

    /// 断言的是「表里的数字」，不是「判定」。只断言 `Drift` / `Healthy` 时，
    /// 把百分比换算里的 `*` 改成 `+` 或 `/`、把差值 `-` 改成 `+`，
    /// 结论照样对，但报告里印的数字全错——而人读报告读的就是数字。
    #[test]
    fn deltas_carry_the_actual_numbers() {
        let mut now = base();
        now.schema_mismatch = Some(2_067);
        let r = compare(&base(), &now, &Thresholds::default());

        let h = r
            .coverage
            .expect("两侧都有 audited / with_preview 时必须有健康度");
        // 19830 / 24322 = 81.53%
        assert!((h.baseline_pct - 81.53).abs() < 0.01, "{h:?}");
        assert!((h.current_pct - 81.53).abs() < 0.01, "{h:?}");
        assert_eq!(h.drop_pp, 0.0);

        let d = r
            .deltas
            .iter()
            .find(|d| d.name == "字段一致性问题占比")
            .expect("这条指标必须存在");
        // 1284/24322 = 5.28%；2067/24322 = 8.50%；差 3.22pp
        assert!((d.baseline - 5.28).abs() < 0.01, "{d:?}");
        assert!((d.current - 8.50).abs() < 0.01, "{d:?}");
        assert!((d.delta - 3.22).abs() < 0.01, "{d:?}");
        assert_eq!(d.unit, Unit::Percent);

        let n = r
            .deltas
            .iter()
            .find(|d| d.name == "体检条目数")
            .expect("条目数一直记录，不参与告警");
        assert_eq!(n.baseline, 24_322.0);
        assert_eq!(n.current, 24_322.0);
        assert_eq!(n.delta, 0.0);
        assert_eq!(n.level, Level::Info);
    }

    /// 空值率中位数在汇总里是 0~1 的小数，展示和阈值都要乘 100 换成百分点。
    /// 三处 `* 100.0` 各漏一处症状不同：baseline 漏了数值错位到百位数，
    /// current 漏了差值离谱，阈值漏了——1pp 的小抖动被判成漂移。
    #[test]
    fn empty_rate_median_is_converted_to_percent_points() {
        let th = Thresholds::default();
        let mut before = base();
        before.empty_rate_median = Some(0.10);
        let mut now = before.clone();
        now.empty_rate_median = Some(0.25);
        let r = compare(&before, &now, &th);
        let d = r
            .deltas
            .iter()
            .find(|d| d.name == "空值率中位数")
            .expect("中位数一直在对比项里");
        assert_eq!(d.baseline, 10.0, "0.10 要显示成 10.00%");
        assert_eq!(d.current, 25.0, "0.25 要显示成 25.00%");
        assert_eq!(d.delta, 15.0, "差值必须是 15.00pp");
        assert_eq!(d.level, Level::Drift, "15pp 远超 5pp 阈值");

        // 1pp 抖动在 5pp 阈值下是稳定。阈值那处写成 `/ 100.0` 会缩到 0.05pp，
        // 于是这条小抖动也被判成漂移——报告里全是假警报，人就不看了。
        let mut small = before.clone();
        small.empty_rate_median = Some(0.11);
        let r2 = compare(&before, &small, &th);
        let d2 = r2.deltas.iter().find(|d| d.name == "空值率中位数").unwrap();
        assert_eq!(d2.delta, 1.0);
        assert_eq!(d2.level, Level::Stable, "1pp 不该越过 5pp 阈值");
    }

    /// 样例覆盖率「正好跌阈值」不算不可信：阈值是严格大于。
    /// 用 9000/10000 这种整除的数，才能让 drop_pp 精确等于 5.00。
    #[test]
    fn preview_drop_at_threshold_is_still_healthy() {
        let mut before = base();
        before.audited = Some(10_000);
        before.with_preview = Some(9_000); // 90%

        let mut after = before.clone();
        after.with_preview = Some(8_500); // 85%，正好跌 5pp

        let r = compare(&before, &after, &Thresholds::default());
        assert_eq!(r.coverage.map(|h| h.drop_pp), Some(5.0));
        assert!(
            !matches!(r.verdict, Verdict::Suspect { .. }),
            "{:?}",
            r.verdict
        );
    }

    /// 目录条目「正好少到阈值」不算骤减：20000 → 16000 正好是 -20%。
    #[test]
    fn audited_drop_at_threshold_is_not_suspect() {
        let mut before = base();
        before.audited = Some(20_000);
        before.with_preview = Some(18_000);

        let mut after = before.clone();
        after.audited = Some(16_000); // 正好 -20%
        after.with_preview = Some(14_400); // 保持 90%，避免触发成功率那条

        let r = compare(&before, &after, &Thresholds::default());
        assert!(
            !matches!(r.verdict, Verdict::Suspect { .. }),
            "{:?}",
            r.verdict
        );
    }

    /// 分母为 0 时算不出比例，必须返回「算不了」而不是 NaN。
    /// `d > 0` 被改成 `>= 0` 会得到 NaN，NaN 参与比较全部为假，
    /// 于是「零条目的一次跑批」会被判成完全健康。
    #[test]
    fn zero_denominator_is_not_a_ratio() {
        let mut before = base();
        before.audited = Some(0);
        before.with_preview = Some(0);

        let mut after = base();
        after.audited = Some(0);
        after.with_preview = Some(0);

        let r = compare(&before, &after, &Thresholds::default());
        assert!(
            r.coverage.is_none(),
            "分母为 0 时不该给出比例：{:?}",
            r.coverage
        );
        assert_eq!(r.verdict, Verdict::Healthy);
    }

    // ── T031：结构版本与字段清单 ────────────────────────────────────────

    fn repo_root() -> std::path::PathBuf {
        // CARGO_MANIFEST_DIR = crates/core
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()
            .expect("仓库根目录")
    }

    /// 未来版本必须拒读，而不是把不认识的字段读成 None 再算成 0。
    #[test]
    fn a_future_schema_version_is_refused_by_name() {
        let v: Value = serde_json::json!({
            "schemaVersion": SUMMARY_SCHEMA_VERSION + 1,
            "audited": 10
        });
        let err = Summary::from_value(v).expect_err("更高版本必须拒绝");
        let msg = err.to_string();
        assert!(
            msg.contains(&(SUMMARY_SCHEMA_VERSION + 1).to_string())
                && msg.contains(&SUMMARY_SCHEMA_VERSION.to_string()),
            "报错要点名两个版本号，实际：{msg}"
        );
    }

    /// 清单里写了、文件里没有 → 文件不可信。
    #[test]
    fn fields_claiming_a_missing_key_are_refused() {
        let v: Value = serde_json::json!({
            "schemaVersion": 1,
            "audited": 10,
            "fields": ["audited", "lagMedianDays"]
        });
        let err = Summary::from_value(v).expect_err("清单说有的键文件里没有，必须拒绝");
        assert!(
            err.to_string().contains("lagMedianDays"),
            "报错要点名缺的那个键，实际：{err}"
        );
    }

    /// 文件里有指标、清单没列 → 按清单取值会漏指标，且漏了不报错。
    #[test]
    fn metrics_missing_from_the_list_are_refused() {
        let v: Value = serde_json::json!({
            "schemaVersion": 1,
            "audited": 10,
            "lagMedianDays": 115,
            "fields": ["audited"]
        });
        let err = Summary::from_value(v).expect_err("清单漏了 lagMedianDays，必须拒绝");
        assert!(
            err.to_string().contains("lagMedianDays"),
            "报错要点名没列的那个键，实际：{err}"
        );
    }

    /// 没有版本号的老基线必须照旧能读——否则「加版本」等于让历史基线一夜作废。
    #[test]
    fn legacy_summary_without_version_still_reads() {
        let v: Value = serde_json::json!({ "audited": 5, "withPreview": 4 });
        let s = Summary::from_value(v).expect("老基线必须能读");
        assert_eq!(s.audited, Some(5));
        assert!(s.schema_version.is_none(), "老文件不该被凭空补上版本号");
        assert_eq!(s.metric_names_present(), vec!["audited", "withPreview"]);
    }

    /// 十二个指标键，每一个都得有一个会说话的分支。
    ///
    /// `has_metric` 是一张手写的 match 表，`METRIC_KEYS` 是另一张手写的常量表；
    /// 两张表对不上时，缺的那一条不会报错——它只是让那个指标从 `fields` 里消失，
    /// 于是 `to_baseline_text` 盖出来的清单悄悄少一项。而读侧的闭包校验只比对
    /// 「文件里有的 vs 清单列了的」，少一项两边一起少，照样自洽。
    /// 删掉任何一条 match 臂，这条断言当场红。
    #[test]
    fn every_metric_key_with_a_value_is_reported_by_name() {
        let all = Summary {
            audited: Some(1),
            with_preview: Some(1),
            schema_mismatch: Some(0),
            stopped_update: Some(0),
            claimed_cycle_overdue: Some(0),
            all_empty_column_datasets: Some(0),
            no_column_list: Some(0),
            empty_rate_over30: Some(0),
            empty_rate_median: Some(0.0),
            empty_rate_p90: Some(0.0),
            lag_median_days: Some(0),
            lag_sample_count: Some(0),
            ..Default::default()
        };
        assert_eq!(
            all.metric_names_present(),
            METRIC_KEYS,
            "有值的指标必须逐个点名，少一个就是从基线上抹掉一个指标"
        );
        // 反向也要成立：一个都没有时不许凭空报出名字，否则「不知道」被说成「全有」。
        assert!(
            Summary::default().metric_names_present().is_empty(),
            "空 summary 不该报出任何指标"
        );
    }

    /// 写基线时自动盖章：版本号 + 字段清单，且盖完之后自己读得回来。
    #[test]
    fn baseline_text_stamps_version_and_fields_then_round_trips() {
        let text = base().to_baseline_text().expect("序列化");
        let v: Value = serde_json::from_str(&text).expect("合法 JSON");
        assert_eq!(
            v["schemaVersion"].as_u64(),
            Some(u64::from(SUMMARY_SCHEMA_VERSION)),
            "写出去的基线没盖版本号"
        );
        let listed: Vec<String> = v["fields"]
            .as_array()
            .expect("fields 必须是数组")
            .iter()
            .map(|x| x.as_str().expect("字段名是字符串").to_string())
            .collect();
        assert_eq!(
            listed,
            base().metric_names_present(),
            "字段清单必须恰好等于真有值的指标"
        );
        // 盖完章的基线必须仍然读得回来（双向闭包自洽）。
        let back = Summary::from_value(v).expect("盖过章的基线必须能读回");
        assert_eq!(back.audited, Some(24_322));
    }

    /// 仓库里那份 `baseline/summary.json` 必须自洽。
    ///
    /// 它曾经是手改的：手填的 `fields` 与文件内容一对不上，
    /// 读侧就会拒读，而拒读只会发生在那个人下次跑 drift 的时候——也就是最晚的时候。
    #[test]
    fn shipped_baseline_is_consistent_with_its_own_fields() {
        let path = repo_root().join("baseline/summary.json");
        let text = std::fs::read_to_string(&path).expect("读 baseline/summary.json");
        let v: Value = serde_json::from_str(&text).expect("基线是合法 JSON");
        let s = Summary::from_value(v).expect("入库的基线必须读得回来");
        assert_eq!(
            s.schema_version,
            Some(SUMMARY_SCHEMA_VERSION),
            "入库基线没盖 schemaVersion；它是漂移对比的唯一基准，必须自证版本"
        );
        assert!(
            s.fields.is_some(),
            "入库基线缺 fields：读者只能靠猜哪些指标有值"
        );
    }
}
