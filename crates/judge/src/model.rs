//! 数据模型：目录记录、体检条目、证据与解读。
//!
//! 序列化口径与旧版 Python 产物保持一致（camelCase），
//! 这样重构期间可以直接拿已有的 `out-full/*.json(l)` 做对比测试。

use serde::{Deserialize, Serialize};

/// 目录接口返回的一条记录（只保留用得到的字段，其余忽略）。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogRecord {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub source_name: String,
    #[serde(default)]
    pub private_dept: Option<String>,
    #[serde(default)]
    pub open_type: Option<String>,
    #[serde(default)]
    pub update_cycle: Option<String>,
    #[serde(default)]
    pub data_size: Option<String>,
    #[serde(default)]
    pub area_type: Option<String>,
    /// 平台给的最后更新时间，形如 `2025-06-09 08:27:49`
    #[serde(default)]
    pub update_time: Option<String>,
    #[serde(default)]
    pub region_id: Option<String>,
}

/// 一个数据集的体检结果（items.jsonl 的一行）。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Dataset {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub i: Option<usize>,
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dept: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_cycle: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_cycle_detail: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_size: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area_type: Option<String>,
    #[serde(default)]
    pub declared_cols: usize,
    /// 「声明」取自哪里，决定 schema 对照是否有意义：
    /// - `catalog-csv`：外部目录字段清单（独立基准，对照有效）
    /// - `detail`：平台详情接口的字段定义（如浙江 `columnList`，对照有效）
    /// - `sample-header`：没有独立声明，退回样例表头（`declared == sample` 恒成立，
    ///   schema 三条规则此时是重言式，不许当成「一致」）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub declared_source: Option<String>,
    #[serde(default)]
    pub desc_len: usize,
    #[serde(default)]
    pub has_preview: i64,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail_error: Option<String>,

    // 聚合阶段补上的派生字段
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lag_days: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overdue: Option<bool>,
}

/// `items.jsonl` 一行里字段的**顺序**，就是磁盘上的字节顺序。
///
/// 为什么要把这件事写死：仓库里有一批逐字节比对的脚本（证据索引复算、
/// `--split` 前后对比、`cargo mutants` 的产物指纹）。字段顺序一变，它们全红，
/// 而红出来的样子是「数据变了」——人会先去查数据、查网络、查平台改版，
/// 实际上只是有人把一个 `pub declared_source` 挪到了 `declared_cols` 前面。
///
/// 规则：**只能追加到末尾**。要删字段先问「有没有脚本按位置读它」，
/// 要插字段先问「能不能放到最后」。改这里必须同时改下面的断言。
pub const ITEM_FIELDS: [&str; 24] = [
    "i",
    "id",
    "name",
    "dept",
    "openType",
    "updateCycle",
    "updateCycleDetail",
    "dataSize",
    "areaType",
    "declaredCols",
    "declaredSource",
    "descLen",
    "hasPreview",
    "sampleCols",
    "sampleRows",
    "emptyRate",
    "allEmptyCols",
    "missingFields",
    "extraFields",
    "previewError",
    "detailError",
    "schemaKind",
    "lagDays",
    "overdue",
];

/// 把平台给的 `updateCycle` 字符串化。
///
/// **唯一实现**：[`Dataset::cycle_str`] 调它，实时对账比对存证行的 `updateCycle` 也调它。
/// 两处各写一遍 `String` / `Number` / 其它 的三分支不会编译报错，只会让「平台两个接口
/// 对周期说法不一」这件事被漏报或误报——而那正是实时对账要报的事。
///
/// 数字写法（浙江的 `1` / `7` / `30` / `365`）与字符串写法必须落进同一个字符串：目录给
/// `7`、详情给 `"7"` 是同一个说法，判成「不一」等于我们自己造分叉。
#[must_use]
pub fn cycle_str_of(v: Option<&serde_json::Value>) -> String {
    match v {
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(serde_json::Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

impl Dataset {
    /// 平台声明的更新周期（字符串化，便于和 STOPPED 集合比对）。
    pub fn cycle_str(&self) -> String {
        cycle_str_of(self.update_cycle.as_ref())
    }
}

/// 证明条目（proofs.json 的一项）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProofEntry {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub index: usize,
    #[serde(default)]
    pub dept: Option<String>,
    pub rows: usize,
    pub cols: usize,
    #[serde(default)]
    pub empty_rate: f64,
    #[serde(default)]
    pub all_empty_cols: usize,
    #[serde(default)]
    pub missing_fields: Vec<String>,
    pub sha256: String,
    #[serde(default)]
    pub source: Option<String>,
}

/// 一条证据的请求地址。复核方要能照着再抓一次，所以方法、绝对地址、请求体
/// 三样都记——只写 URL 的话，POST 接口的参数还得靠猜。
///
/// **不含密钥**：地址里只允许出现接口路径与业务参数，key 一律走请求头或
/// 进程环境，不进产物（不变量「任何 key 不进仓库/日志」）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EvidenceRequest {
    /// `GET` / `POST`（大写，和 HTTP 一致）
    pub method: String,
    pub url: String,
    /// POST 的请求体；GET 省略。空对象也照写 `{}`——「空 body」和「没 body」不是一回事。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
}

/// 封条输入里的字节区间，左闭右开：`[start, end)`。
///
/// 为什么记区间而不是只记长度：长度相同的两段字节可以内容不同，区间能回答
/// 「哈希覆盖的是整个文件，还是只覆盖了前 N 字节」。复核方拿文件长度重算一遍
/// 区间，对不上就说明「这一段没进哈希」——只比长度是抓不住的。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SealRanges {
    pub detail: [usize; 2],
    pub preview: [usize; 2],
}

/// 证据包条目（evidence.json 的一项）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EvidenceEntry {
    pub id: String,
    pub name: String,
    pub fetched_at: String,
    pub detail_bytes: usize,
    pub preview_bytes: usize,
    pub sha256: String,
    pub files: Vec<String>,
    /// `detail.json` 与 `preview.json` 逐字节相同。为真时磁盘上只占一份
    /// （第二个名字是硬链接），但两个名字都还在，见 `evidence::capture_one`。
    /// 记录这个事实不只是为了省空间：它本身说明「该平台详情响应与样例响应
    /// 是同一份」，评审看得出证据里两个文件为什么一样。
    #[serde(default, skip_serializing_if = "is_false")]
    pub same_bytes: bool,
    /// 落盘前脱敏报告（规则版本 + 各类命中数）。无 PII 时省略；
    /// 旧 evidence.json 没有这个字段也照样能读（default）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub redaction: Option<crate::redact::RedactReport>,
    /// 封条用的是哪一版算法。写进产物，复核时按它选算法，不靠猜。
    ///
    /// 老产物没有这个字段：那时只有一种算法，按 `v1` 校验（见
    /// `evidence::verify_seal`）。**不许默认成「当前版本」**——那样换个哈希输入
    /// （比如脱敏顺序变了）之后，所有旧封条会安静地继续「验证通过」。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seal_algo: Option<String>,
    /// 这一条是怎么抓来的：方法 + 地址 + 请求体。
    ///
    /// 老产物没有这两个字段（那时只存了哈希）；**不许给他们补一个编造的地址**，
    /// 缺就是缺，复核方看到的 `null` 本身就是一条事实（D79）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail_request: Option<EvidenceRequest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_request: Option<EvidenceRequest>,
    /// 封条输入里的字节区间。同样只在新区产物里有。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seal_ranges: Option<SealRanges>,
}

/// serde 的 `skip_serializing_if` 要用一个函数，不能直接写 `bool::not`。
fn is_false(b: &bool) -> bool {
    !*b
}

/// 解释层条目。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Explanation {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub text: String,
    pub status: String,
    #[serde(default)]
    pub attempts: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub numbers: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub illegal: Vec<String>,
    /// 生成合成内容的**内容编号**（`sha256:<64 hex>`，算的是正文去首尾空白后的字节）。
    ///
    /// 标识办法要求隐式标识能说清「这是哪一段」。空值的含义是「这条没有正文」或
    /// 「旧产物」——旧产物反序列化时缺这个字段，不该因此读崩。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub content_id: String,
}

/// 部门维度的聚合结果。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DeptStat {
    pub n: usize,
    pub preview: usize,
    pub empty_sum: f64,
    pub empty_n: usize,
    pub all_empty: usize,
    pub mismatch: usize,
    pub no_desc: usize,
    pub stopped: usize,
    #[serde(skip_serializing)]
    pub empty_avg: Option<f64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 每个字段都给值，这样 `skip_serializing_if` 不会跳过任何一个——
    /// 拿默认值序列化会漏字段，断言就只验到「一半的顺序」，等于没验。
    fn full() -> Dataset {
        Dataset {
            i: Some(7),
            id: "A1".into(),
            name: "数据集甲".into(),
            dept: Some("省交通运输厅".into()),
            open_type: Some("无条件开放".into()),
            update_cycle: Some(serde_json::json!("每月")),
            update_cycle_detail: Some(serde_json::json!("每月 1 日")),
            data_size: Some("1.2 万条".into()),
            area_type: Some("无条件开放".into()),
            declared_cols: 7,
            declared_source: Some("catalog-csv".into()),
            desc_len: 42,
            has_preview: 1,
            sample_cols: 7,
            sample_rows: 5,
            empty_rate: 0.25,
            all_empty_cols: 1,
            missing_fields: vec!["备注".into()],
            extra_fields: vec!["新增列".into()],
            preview_error: Some("样例超时".into()),
            detail_error: Some("详情超时".into()),
            schema_kind: Some("一致".into()),
            lag_days: Some(35),
            overdue: Some(true),
        }
    }

    /// 从序列化结果里按出现顺序取出一层字段名。
    fn keys_in_order(s: &str) -> Vec<String> {
        let bytes: Vec<char> = s.chars().collect();
        let mut out = Vec::new();
        let mut idx = 0;
        while idx < bytes.len() {
            if bytes[idx] != '"' {
                idx += 1;
                continue;
            }
            // 读一段引号内文本，紧跟一个冒号才算字段名
            let start = idx + 1;
            let mut end = start;
            while end < bytes.len() && bytes[end] != '"' {
                end += 1;
            }
            if end + 1 < bytes.len() && bytes[end + 1] == ':' {
                out.push(bytes[start..end].iter().collect());
            }
            idx = end + 1;
        }
        out
    }

    /// 字段顺序是产物契约的一部分：顺序一变，逐字节比对的脚本全红，
    /// 而报出来像是「数据变了」。所以把它钉死，只能追加到末尾。
    #[test]
    fn item_field_order_is_locked_and_append_only() {
        let s = serde_json::to_string(&full()).unwrap();
        let got = keys_in_order(&s);
        assert_eq!(
            got,
            ITEM_FIELDS.to_vec(),
            "items.jsonl 字段顺序被改了。新增字段请追加到 ITEM_FIELDS 末尾，\
             不要在中间插——这是逐字节对比脚本的前提"
        );
    }

    /// 给 `Dataset` 加字段却忘了登记时，这条会红。
    #[test]
    fn every_serialized_field_is_registered() {
        let s = serde_json::to_string(&full()).unwrap();
        assert_eq!(
            keys_in_order(&s).len(),
            ITEM_FIELDS.len(),
            "有字段没登记进 ITEM_FIELDS：{s}"
        );
    }

    /// 缺省字段（`None`）不进产物，但已有的字段顺序不能因此乱掉。
    #[test]
    fn omitted_fields_do_not_reorder_the_rest() {
        let d = Dataset {
            id: "A2".into(),
            declared_cols: 3,
            ..Default::default()
        };
        let s = serde_json::to_string(&d).unwrap();
        let got = keys_in_order(&s);
        let want: Vec<String> = ITEM_FIELDS
            .iter()
            .filter(|k| got.iter().any(|g| g == *k))
            .map(|k| (*k).to_string())
            .collect();
        assert_eq!(got, want, "{s}");
    }

    /// 周期字符串化只有一处实现，且数字写法与字符串写法必须落进同一个字符串。
    ///
    /// 实时对账靠它比「目录给的 `updateCycle`」与「详情给的 `updateCycle`」：浙江的周期
    /// 有时是数字（`7`）、有时是字符串（`"7"`），判成「说法不一」等于我们自己造分叉。
    #[test]
    fn cycle_str_of_treats_numbers_and_strings_alike() {
        assert_eq!(cycle_str_of(Some(&serde_json::json!("每月"))), "每月");
        assert_eq!(cycle_str_of(Some(&serde_json::json!(7))), "7");
        assert_eq!(cycle_str_of(Some(&serde_json::json!("7"))), "7");
        assert_eq!(cycle_str_of(None), "", "没给周期就是空串，不是「0」");
        assert_eq!(
            cycle_str_of(Some(&serde_json::Value::Null)),
            "",
            "Null 不是「没给」之外的另一种周期"
        );
        assert_eq!(
            cycle_str_of(Some(&serde_json::json!(["每月"]))),
            "",
            "认不出的形状一律空串：猜一个周期会让停更判定凭空命中"
        );
    }

    /// `Dataset::cycle_str` 必须是 `cycle_str_of` 的转发，不是第二份实现。
    #[test]
    fn dataset_cycle_str_delegates_to_the_one_implementation() {
        for v in [
            serde_json::json!("每月"),
            serde_json::json!(365),
            serde_json::json!(null),
        ] {
            let d = Dataset {
                update_cycle: Some(v.clone()),
                ..Default::default()
            };
            assert_eq!(d.cycle_str(), cycle_str_of(Some(&v)));
        }
        assert_eq!(Dataset::default().cycle_str(), "");
    }
}
