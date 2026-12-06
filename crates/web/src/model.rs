//! 前端数据模型：与 `web/data.json` 一一对应。

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Data {
    #[serde(default)]
    pub summary: Summary,
    #[serde(default)]
    pub datasets: Vec<Row>,
    /// 检查项清单：由 `crates/core/src/checks.rs` 直接发布，前端不自己写文案。
    #[serde(default)]
    pub checks: Vec<CheckRow>,
    /// 跑批历史（`history/summary.json` 的镜像）。空数组 = 还没开始攒。
    #[serde(default)]
    pub history: Vec<HistoryPoint>,
    #[serde(default)]
    pub total: usize,
    #[serde(default)]
    pub generated_at: String,
    /// 这批数据来自哪个平台（`export` 从 `run.json` 抄，没有就是 `None`）。
    ///
    /// 页脚「数据来源」只能读它。**不许在前端另写一个字面量**：写死过一次，
    /// 于是别家批次的页脚老老实实地写着「浙江省公共数据开放平台」。
    /// 缺字段时页脚说「未标注」，不补默认值。
    #[serde(default)]
    pub source: Option<String>,
}

/// 一条检查项的公开定义。`hits` 是全量命中数（分母是 `Data::total`，不是榜单行数）。
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CheckRow {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub dim: String,
    #[serde(default)]
    pub weight: f64,
    /// 怎么进问题分：`fixed` / `slope` / `annotate`。
    ///
    /// 不能靠 `weight == 0` 判断「不计分」——`empty-rate-high` 的 weight 是 0，
    /// 但它按空值率斜率最多贡献 3 分。缺这个字段时按 `fixed` 处理，只是兼容
    /// 旧产物；正常构建里它一定在（`export` 从 `checks.rs` 的 `rule` 直接取）。
    #[serde(default)]
    pub rule: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub hits: u64,
    #[serde(default)]
    pub of: u64,
}

/// 一次跑批的指标点。与 `crates/core/src/history.rs` 的 `Point` 同形。
///
/// 只含原始计数：问题分随权重变，曲线里混进分数等于把两把尺子画在同一张图上。
#[derive(Debug, Clone, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HistoryPoint {
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub audited: u64,
    #[serde(default)]
    pub with_preview: u64,
    #[serde(default)]
    pub lag_over90: u64,
    #[serde(default)]
    pub mismatch: u64,
    #[serde(default)]
    pub all_empty: u64,
    #[serde(default)]
    pub stopped: u64,
    #[serde(default)]
    pub empty_over30: u64,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    #[serde(default)]
    pub audited: u64,
    #[serde(default)]
    pub with_preview: u64,
    /// 字段清单来源计数：key 是 `catalog-csv` / `detail` / `sample-header` 等。
    ///
    /// 缺这个字段时（冻结快照就没有）顶部不渲染「对照有效性」——不猜，
    /// 也不拿别的数字凑一个出来。
    #[serde(default)]
    pub declared_source: std::collections::BTreeMap<String, u64>,
    #[serde(default)]
    pub empty_rate_mean: Option<f64>,
    #[serde(default)]
    pub empty_rate_over30: u64,
    #[serde(default)]
    pub all_empty_column_datasets: u64,
    #[serde(default)]
    pub schema_mismatch: u64,
    /// 本批有没有任何字段清单声明。
    ///
    /// `schemaMismatch == 0` 有两种完全不同的含义：**比过了，没对上** 和
    /// **压根没有可比的声明**（0/0）。缺了这个标记，页面只会印一个 0，
    /// 而 0 读起来就是「字段全对」。
    #[serde(default)]
    pub schema_no_basis: bool,
    #[serde(default)]
    pub stopped_update: u64,
    #[serde(default)]
    pub lag_over90_days: u64,
    #[serde(default)]
    pub lag_median_days: Option<i64>,
    #[serde(default)]
    pub proof_count: usize,
    #[serde(default)]
    pub evidence_count: usize,
    #[serde(default)]
    pub explain_count: usize,
    /// 更新周期分布：key 是平台原始码值（`-1`/`999`/`6` 等），值是个数。
    /// 码值翻人话只发生在前端展示层，这里保持与数据文件同形。
    #[serde(default)]
    pub update_cycle: std::collections::BTreeMap<String, u64>,
    /// 一致性错位类型分布：key 是 `SchemaKind` 文案，值是个数。
    #[serde(default)]
    pub mismatch_kinds: std::collections::BTreeMap<String, u64>,
    /// 部门维度统计，key 是部门全名
    #[serde(default)]
    pub by_dept: std::collections::BTreeMap<String, DeptRow>,
    /// 时效性判定的账（`claimedCycleOverdue` 的分母）。
    ///
    /// 缺这个字段时（老产物 / 冻结快照）顶部**不渲染**时效性那一行——
    /// 不拿 `lagOver90Days` 或别的数字凑一个替代说法，那会把「绝对天数」
    /// 冒充成「逾期」，两个口径混成一个。
    #[serde(default)]
    pub timeliness: Option<Timeliness>,
}

/// 时效性判定的账：能判多少条、判不了多少条、为什么判不了。
///
/// 与 `crates/core/src/aggregate.rs` 的 `Timeliness` 同形。前端只读不算：
/// 判定在 core 一处实现，页面重复算一遍就是第二个分母。
#[derive(Debug, Clone, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Timeliness {
    #[serde(default)]
    pub total: u64,
    #[serde(default)]
    pub decided: u64,
    #[serde(default)]
    pub overdue: u64,
    #[serde(default)]
    pub within_cycle: u64,
    #[serde(default)]
    pub undecided: u64,
    /// 原因短名（`unknown-cycle` / `no-threshold` 等）→ 条数。
    #[serde(default)]
    pub undecided_by_reason: std::collections::BTreeMap<String, u64>,
    /// 平台原始写法 → 条数。
    #[serde(default)]
    pub undecided_by_writing: std::collections::BTreeMap<String, u64>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DeptRow {
    #[serde(default)]
    pub n: u64,
    /// 平均空值率。`None` 表示这个部门一条样例都没拿到——是「不知道」，不是 0。
    ///
    /// `alias` 只兼容 2026-11-19 之前 clone 下来的旧快照（那时 `aggregate` 把 key
    /// 写成 snake_case）。**入库的 `web/data.json` 已是新格式**，由
    /// `crates/core/tests/artifact_parity.rs` 锁住：产物与代码键名不一致就红。
    /// 别再用 alias 掩盖产物没重跑——那是上一轮踩过的坑。
    #[serde(default, alias = "empty_avg")]
    pub empty_avg: Option<f64>,
    #[serde(default)]
    pub stopped: u64,
    #[serde(default)]
    pub mismatch: u64,
}

#[derive(Debug, Clone, Deserialize, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub dept: String,
    #[serde(default)]
    pub open_type: Option<String>,
    #[serde(default)]
    pub update_cycle: serde_json::Value,
    #[serde(default)]
    pub update_time: Option<String>,
    #[serde(default)]
    pub lag_days: Option<i64>,
    /// 平台是不是标了停更。**由 core 在导出时算好**（`checks::is_stopped_cycle`）。
    ///
    /// 前端以前自己拿 `updateCycle` 去比一张三字符串表——那是第二把尺子。
    /// 两边哪天对「-1 / 999 / 不更新」之外的写法不一致，页面和报告就会
    /// 对同一条数据给出两个停更结论，而且都不报错。缺这个字段（旧产物）时
    /// 按「没标停更」处理，不猜。
    #[serde(default)]
    pub stopped: bool,
    #[serde(default)]
    pub overdue: bool,
    #[serde(default)]
    pub declared_cols: usize,
    #[serde(default)]
    pub sample_cols: usize,
    #[serde(default)]
    pub sample_rows: usize,
    #[serde(default)]
    pub empty_rate: f64,
    #[serde(default)]
    pub all_empty_cols: usize,
    #[serde(default)]
    pub missing_fields: Vec<String>,
    #[serde(default)]
    pub extra_fields: Vec<String>,
    #[serde(default)]
    pub schema_kind: String,
    #[serde(default)]
    pub desc_len: usize,
    #[serde(default)]
    pub has_preview: i64,
    #[serde(default)]
    pub score: f64,
    #[serde(default)]
    pub proof: Option<Proof>,
    /// 「声明」这一列从哪来：`catalog-csv` / `detail` / `sample-header`。
    ///
    /// 只在产物带了这个字段时才有值。旧产物（含当前冻结的 `web/data.json`）
    /// 没有它，页面就不显示来源徽标——**不猜、不默认成 catalog-csv**：
    /// 猜错一次，读者会把「重言式对照」当成「字段真的全对」。
    #[serde(default)]
    pub declared_source: Option<String>,
    #[serde(default)]
    pub evidence: Option<Evidence>,
    #[serde(default)]
    pub explain: Option<Explain>,
    /// 站点里有这份数据集的 Markdown 报告
    #[serde(default)]
    pub report: bool,
}

#[derive(Debug, Clone, Deserialize, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Proof {
    #[serde(default)]
    pub index: usize,
    #[serde(default)]
    pub rows: usize,
    #[serde(default)]
    pub cols: usize,
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub source: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Evidence {
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub fetched_at: String,
    #[serde(default)]
    pub detail_bytes: usize,
    #[serde(default)]
    pub preview_bytes: usize,
    #[serde(default)]
    pub files: Vec<String>,
    /// 封条用的是哪一版算法。老产物没有这个字段（那时只有 v1），
    /// 页面按 `v1` 校验——但**不许把「不认识」当成「通过」**：
    /// 未知版本要明说页面不会算，让人用 CLI 复核。
    #[serde(default)]
    pub seal_algo: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Explain {
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub status: String,
}

impl Row {
    pub fn cycle_label(&self) -> String {
        let s = match &self.update_cycle {
            serde_json::Value::String(s) => s.clone(),
            serde_json::Value::Number(n) => n.to_string(),
            _ => String::new(),
        };
        match s.as_str() {
            "1" => "每日".into(),
            "7" => "每周".into(),
            "30" => "每月".into(),
            "365" => "每年".into(),
            "-1" | "999" | "不更新" => "停更".into(),
            "" => "未知".into(),
            other => other.to_string(),
        }
    }

    pub fn empty_pct(&self) -> f64 {
        self.empty_rate * 100.0
    }

    /// 非空比例，给「完整性」维度用。
    ///
    /// 不能把 `empty_pct()` 挂到完整性下面：空值率 100% 的数据集会显示成
    /// 「完整性 100.0%」，把最差的说成最好的。这个 bug 在页面上安静地显示，
    /// 只有对着同一条的报告（写的是「样例空值率 100.00%」）才看得出矛盾。
    pub fn fill_pct(&self) -> f64 {
        (1.0 - self.empty_rate) * 100.0
    }

    /// 报告文件名：与后端 `util::safe_id` 同一映射（非 `[A-Za-z0-9_-]` 一律换成 `_`，截 64）。
    pub fn report_path(&self) -> String {
        let name: String = self
            .id
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .take(64)
            .collect();
        format!("reports/{name}.md")
    }
}

/// 解析用户在网页上载入的 `data.json`。纯函数、不碰 DOM，native 下可单测。
///
/// 为什么不能直接 `serde_json::from_str::<Data>()`：`Data` 的每个字段都有
/// `#[serde(default)]`，于是 `{}`、HTML 错误页之外的任意对象都会被解析成
/// 「0 条数据集的空展板」，用户会以为自己载入成功了，其实什么都没载入。
/// 项目踩过「开着代理拿到一张错误页假装成功」的坑，这里必须挡住假成功。
///
/// 校验只做结构判断，不重算任何分数、不接触证据链——载入的是用户自己
/// `assay export` 的产物，口径由他那边决定，网页只负责如实呈现。
pub fn parse_uploaded_data(text: &str) -> Result<Data, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("文件是空的".into());
    }
    let value: serde_json::Value =
        serde_json::from_str(trimmed).map_err(|e| format!("不是合法的 JSON：{e}"))?;
    if !value.is_object() {
        return Err("顶层必须是对象（{...}），不是数组或字符串".into());
    }
    // 先按路径逐字段报错（`datasets[3].score 应该是数字`），再交给 serde 收口。
    // 顺序不能反：serde 的报错是字节偏移，用户拿着一份一兆字节的文件没法据此改数据。
    crate::domain::validate::check(&value)
        .map_err(|errs| crate::domain::validate::describe(&errs))?;
    let data: Data = serde_json::from_value(value).map_err(|e| format!("数据结构对不上：{e}"))?;
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_empty_and_garbage() {
        assert!(parse_uploaded_data("").is_err());
        assert!(parse_uploaded_data("   \n ").is_err());
        // HTML 错误页：代理拿错页面时就是长这样，必须挡住，不能假装载入成功。
        let e = parse_uploaded_data("<!doctype html><html>502 Bad Gateway</html>").unwrap_err();
        assert!(e.contains("JSON"), "{e}");
    }

    #[test]
    fn rejects_non_object_and_missing_datasets() {
        assert!(parse_uploaded_data("[]").unwrap_err().contains("顶层"));
        assert!(parse_uploaded_data("\"a string\"")
            .unwrap_err()
            .contains("顶层"));
        let e = parse_uploaded_data(r#"{"summary":{}}"#).unwrap_err();
        assert!(e.contains("datasets"), "{e}");
        let e = parse_uploaded_data(r#"{"datasets":"not-array"}"#).unwrap_err();
        assert!(e.contains("datasets"), "{e}");
    }

    #[test]
    fn accepts_minimal_valid_export() {
        // 空目录也算合法：页面自己会说「一条都没有」，不用校验替它说。
        let d = parse_uploaded_data(r#"{"datasets":[],"total":0}"#).unwrap();
        assert_eq!(d.total, 0);
        assert!(d.datasets.is_empty());
        assert!(d.generated_at.is_empty());

        let d = parse_uploaded_data(r#"{"datasets":[{"id":"x","name":"甲"}],"total":1}"#).unwrap();
        assert_eq!(d.datasets.len(), 1);
    }

    #[test]
    fn field_errors_survive_the_trip_out_with_their_path() {
        let json = r#"{"datasets":[{"id":"a","name":"甲"},{"id":"b","name":"乙","score":"42"}]}"#;
        let e = parse_uploaded_data(json).unwrap_err();
        assert!(e.contains("datasets[1].score"), "{e}");
    }

    #[test]
    fn the_shipped_data_json_passes_the_upload_validator() {
        // 站点自己那份 data.json 与用户上传走同一条路。校验如果拒绝了自己的产物，
        // 它拒绝的就不是「坏文件」，而是「所有文件」——但它仍会全绿，因为没人拿它对过真文件。
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/data.json");
        let text = std::fs::read_to_string(&path).expect("读不到 web/data.json");
        let d =
            parse_uploaded_data(&text).unwrap_or_else(|e| panic!("站点产物没通过上传校验：{e}"));
        assert!(!d.datasets.is_empty(), "站点产物里没有数据集");
    }

    #[test]
    fn keeps_real_fields_when_loading_own_data() {
        let json = r#"{
            "total": 4,
            "generatedAt": "2026-11-29",
            "datasets": [{
                "id": "mine-1",
                "name": "我的数据",
                "declaredCols": 3,
                "sampleCols": 10,
                "lagDays": 12,
                "score": 42.5
            }],
            "summary": {"audited": 4, "mismatch": 1},
            "checks": [{"id": "c1", "title": "字段错位", "hits": 1, "of": 4}]
        }"#;
        let d = parse_uploaded_data(json).unwrap();
        assert_eq!(d.total, 4);
        assert_eq!(d.generated_at, "2026-11-29");
        assert_eq!(d.datasets.len(), 1);
        assert_eq!(d.datasets[0].name, "我的数据");
        assert_eq!(d.datasets[0].score, 42.5);
        assert_eq!(d.summary.audited, 4);
        assert_eq!(d.checks.len(), 1);
    }
}
