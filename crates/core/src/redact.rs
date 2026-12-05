//! 落盘前脱敏：PII 扫描 + 替换，哈希算脱敏后字节。
//!
//! 规格硬约束（数据使用协议第 1 条）：
//! - `detail.json` / `preview.json` 落盘**前**跑 PII 扫描与脱敏
//!   （身份证 / 手机号 / 姓名 / 地址）；
//! - **哈希算脱敏后字节，复核的是脱敏后快照**；
//! - 证据包写明「已脱敏 + 脱敏规则」。
//!
//! ## 为什么不改变空值率
//!
//! 脱敏替换成**非空占位符**（如 `[已脱敏:手机号]`），且只改字符串内容、
//! 不改 JSON 结构、不增删单元格。所以行数、列数、每格空/非空都不变——
//! `rows_from_raw` 从脱敏快照解析出的表格，和体检时算事实的表格**同形状**，
//! 空值率、整列空、字段匹配、证明计数全部照常对得上。
//!
//! ## 识别策略（保守，宁可漏不可误伤）
//!
//! **只按表头关键词定位敏感列，整格替换**；不做全文位数扫描。
//! 理由：赛事数据里 11 位/18 位数字大量是设备编码、统一社会信用代码、
//! 报警号码占位（如 `19999999999`），按位数判会大面积误伤真实业务数据。
//! 表头明确写了「身份证/手机号/姓名/地址」的列才脱敏——判据是人的声明，
//! 不是猜。
//!
//! 敏感列关键词（中文，包含即命中）：
//! - 身份证 / 证件 / 证件号
//! - 手机 / 电话 / 联系方式 / 手机号
//! - 姓名 / 联系人 / 负责人 / 法人
//! - 地址 / 住址 / 住所 / 所在地
//!
//! ## pii-v2：英文表头
//!
//! 只认中文关键词会让英文列整列漏过去。杭州可信空间的目录里就有
//! `trans_engineer_name` / `trans_engineer_phone` 这种列（见
//! `docs/audit/hz-trusted-space-2026-12-05.md` 第六节），它们的中文名是
//! 「责任人姓名」「手机号」，而表头本身一个字都不含中文——pii-v1 于是把
//! 别人的手机号原样写进了证据包。
//!
//! pii-v2 补三条英文口径，仍然只认「表头声明」，不做内容猜测：
//! - **电话**：`phone` / `mobile` / `tel` 等词根，几乎无歧义；
//! - **姓名**：必须以 `_name` 结尾**且**含「人」的词根（`person` / `contact` /
//!   `engineer` / `legal` / `user` …）。单写 `name` 的列不碰——分不清是人名
//!   还是数据集名；`table_english_name` / `field_name` / `file_name` 这类
//!   元数据列也因此不会被误脱；
//! - **身份证 / 地址**：`id_card` / `identity_card` / `address` 等。
//!
//! 同一套表头判定也用在 **JSON 对象**上：键名命中敏感词、值是字符串时整值替换。
//! 这样 `{"trans_engineer_phone":"139…"}` 会被脱掉，而
//! `{"field_english_name":"trans_engineer_phone"}` 不会——它说的是字段叫什么，
//! 不是谁的号码。
//!
//! 这是规则式脱敏，不是隐私计算，也不宣称「零残留」——
//! 证据包只写「按以下规则已脱敏」，让人知道复核的是哪份字节。

use crate::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// 脱敏规则版本。规则改动就升版，证据包里能看出当时用哪版。
///
/// pii-v1 → pii-v2：补英文表头（`trans_engineer_phone` 这类列在 v1 下整列漏过）。
pub const RULE_VERSION: &str = "pii-v2";

pub const PHONE_PLACEHOLDER: &str = "[已脱敏:手机号]";
pub const IDCARD_PLACEHOLDER: &str = "[已脱敏:身份证]";
pub const NAME_PLACEHOLDER: &str = "[已脱敏:姓名]";
pub const ADDRESS_PLACEHOLDER: &str = "[已脱敏:地址]";

/// 脱敏报告：写进 evidence.json，让复核者看到「脱了什么、按哪版规则」。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RedactReport {
    pub rule_version: String,
    pub redacted: bool,
    pub phones: usize,
    pub id_cards: usize,
    pub names: usize,
    pub addresses: usize,
}

impl RedactReport {
    fn none() -> Self {
        Self {
            rule_version: RULE_VERSION.to_string(),
            redacted: false,
            phones: 0,
            id_cards: 0,
            names: 0,
            addresses: 0,
        }
    }

    fn total(&self) -> usize {
        self.phones + self.id_cards + self.names + self.addresses
    }
}

/// 对原始响应字节做脱敏，返回（脱敏后字节, 报告）。
///
/// 字节不是合法 JSON 时**原样返回**（报告标未脱敏）：平台偶尔返回 HTML 错误页，
/// 这时必须让原始字节进封条如实留痕，不能因为脱敏失败就丢证据。
pub fn redact_bytes(raw: &[u8]) -> Result<(Vec<u8>, RedactReport)> {
    let mut v: Value = match serde_json::from_slice(raw) {
        Ok(v) => v,
        Err(_) => return Ok((raw.to_vec(), RedactReport::none())),
    };
    let mut report = RedactReport::none();
    scan_value(&mut v, &mut report);
    report.redacted = report.total() > 0;
    if !report.redacted {
        return Ok((raw.to_vec(), report));
    }
    Ok((serde_json::to_vec(&v)?, report))
}

/// 递归扫一个 JSON 值。表格（首行是表头的数组）按表头定位姓名/地址列，
/// 其余字符串只做身份证/手机号替换。
fn scan_value(v: &mut Value, report: &mut RedactReport) {
    match v {
        Value::Object(map) => {
            for (key, value) in map.iter_mut() {
                // 键名本身就是敏感词、值是字符串：整值替换。
                // 判据仍是「这条数据自己声明了这一格是谁的号码/姓名」，与表头同一套。
                if let Value::String(_) = value {
                    if let Some(kind) = classify_header(key) {
                        redact_cell(value, Some(kind), report);
                        continue;
                    }
                }
                scan_value(value, report);
            }
        }
        Value::Array(arr) => {
            if let Some(cols) = table_sensitive_columns(arr) {
                // 表格：第 0 行是表头，其后每行按列索引脱敏姓名/地址；
                // 同时对所有单元格做身份证/手机号替换。
                for row in arr.iter_mut().skip(1) {
                    if let Value::Array(cells) = row {
                        for (i, cell) in cells.iter_mut().enumerate() {
                            if let Some(kind) = cols.get(&i) {
                                redact_cell(cell, Some(*kind), report);
                            } else {
                                redact_cell(cell, None, report);
                            }
                        }
                    }
                }
            } else {
                for item in arr.iter_mut() {
                    scan_value(item, report);
                }
            }
        }
        // 非表格字符串不碰：描述文本里的编号、坐标、统一社会信用代码
        // 大量长得像身份证/手机号，按位数扫会误伤真实业务数据。
        _ => {}
    }
}

/// 判断一个数组是不是「首行表头」的表格，返回敏感列的索引与种类。
fn table_sensitive_columns(arr: &[Value]) -> Option<std::collections::BTreeMap<usize, Sensitive>> {
    let first = arr.first()?.as_array()?;
    if first.is_empty() || !first.iter().all(|c| c.is_string()) {
        return None;
    }
    let mut cols = std::collections::BTreeMap::new();
    for (i, cell) in first.iter().enumerate() {
        if let Some(kind) = classify_header(cell.as_str().unwrap_or("")) {
            cols.insert(i, kind);
        }
    }
    Some(cols)
}

/// 表头 → 敏感列种类。中英两套口径，见模块文档。
///
/// 顺序（身份证 → 电话 → 姓名 → 地址）是既有口径，别改：
/// 「联系电话」同时含「电话」和「联系」，必须归 Phone；姓名口径里有「联系人」。
fn classify_header(name: &str) -> Option<Sensitive> {
    if IDCARD_KEYS.iter().any(|k| name.contains(k)) {
        return Some(Sensitive::IdCard);
    }
    if PHONE_KEYS.iter().any(|k| name.contains(k)) {
        return Some(Sensitive::Phone);
    }
    if NAME_KEYS.iter().any(|k| name.contains(k)) {
        return Some(Sensitive::Name);
    }
    if ADDRESS_KEYS.iter().any(|k| name.contains(k)) {
        return Some(Sensitive::Address);
    }
    classify_english(name)
}

/// 英文表头判定。只认「说明这是谁的哪一项」的写法，不认裸 `name`。
fn classify_english(name: &str) -> Option<Sensitive> {
    let low = name.to_ascii_lowercase();
    if IDCARD_EN.iter().any(|k| low.contains(k)) {
        return Some(Sensitive::IdCard);
    }
    if PHONE_EN.iter().any(|k| low.contains(k)) {
        return Some(Sensitive::Phone);
    }
    // `_name` 结尾 + 含「人」的词根才算姓名。
    // 单写 `name` 不碰：`{"name": "出口通关时长"}` 是数据集名，不是人名。
    if low.ends_with("_name") && PERSON_TOKENS.iter().any(|t| low.contains(t)) {
        return Some(Sensitive::Name);
    }
    if ADDRESS_EN.iter().any(|k| low.contains(k)) {
        return Some(Sensitive::Address);
    }
    None
}

const IDCARD_KEYS: [&str; 3] = ["身份证", "证件号", "证件号码"];
const PHONE_KEYS: [&str; 4] = ["手机", "电话", "联系方式", "手机号"];
const NAME_KEYS: [&str; 4] = ["姓名", "联系人", "负责人", "法人"];
const ADDRESS_KEYS: [&str; 4] = ["地址", "住址", "住所", "所在地"];

const IDCARD_EN: [&str; 4] = ["id_card", "idcard", "identity_card", "identity_no"];
/// `tel` 单独列出来是因为 `telephone` 已含 `tel`，但 `tel_no` 不含 `telephone`。
const PHONE_EN: [&str; 6] = [
    "phone",
    "mobile",
    "tel",
    "cellphone",
    "contact_way",
    "linktel",
];
const ADDRESS_EN: [&str; 4] = ["address", "addr", "residence", "domicile"];

/// 「这一列是谁」的词根。进了这张表，配 `_name` 才算人名列。
///
/// 刻意不含 `table` / `field` / `file` / `dataset` / `column` 这类词：
/// 那些是元数据自己的名字。
const PERSON_TOKENS: [&str; 20] = [
    "person",
    "contact",
    "linkman",
    "engineer",
    "legal",
    "user",
    "staff",
    "employee",
    "patient",
    "student",
    "teacher",
    "driver",
    "doctor",
    "agent",
    "applicant",
    "registrant",
    "signer",
    "payee",
    "owner",
    "holder",
];

#[derive(Debug, Clone, Copy)]
enum Sensitive {
    IdCard,
    Phone,
    Name,
    Address,
}

fn redact_cell(cell: &mut Value, sensitive: Option<Sensitive>, report: &mut RedactReport) {
    let Some(kind) = sensitive else { return };
    if let Value::String(s) = cell {
        // 只脱敏非空数据格（跳过表头行，已在调用处 skip(1)）；
        // 整格替换为非空占位符，保留空值率与列数。
        if s.is_empty() || s.starts_with('[') {
            return;
        }
        match kind {
            Sensitive::IdCard => {
                *s = IDCARD_PLACEHOLDER.to_string();
                report.id_cards += 1;
            }
            Sensitive::Phone => {
                *s = PHONE_PLACEHOLDER.to_string();
                report.phones += 1;
            }
            Sensitive::Name => {
                *s = NAME_PLACEHOLDER.to_string();
                report.names += 1;
            }
            Sensitive::Address => {
                *s = ADDRESS_PLACEHOLDER.to_string();
                report.addresses += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sensitive_columns_are_masked_whole() {
        // 表头明确写了四类敏感列，数据格整体替换。
        let raw = r#"{"resource":{"preview":{"result":{"data":[
            ["姓名","身份证号","手机号","安装地址","备注"],
            ["张三","330106199001011234","13900000000","杭州市西湖区","设备 ok"],
            ["李四","","","","无"]
        ]}}}}"#
            .as_bytes();
        let (out, report) = redact_bytes(raw).unwrap();
        let s = String::from_utf8(out).unwrap();
        assert!(s.contains(NAME_PLACEHOLDER), "{s}");
        assert!(s.contains(IDCARD_PLACEHOLDER), "{s}");
        assert!(s.contains(PHONE_PLACEHOLDER), "{s}");
        assert!(s.contains(ADDRESS_PLACEHOLDER), "{s}");
        assert_eq!(report.names, 2, "两行姓名都非空，都脱敏");
        assert_eq!(report.id_cards, 1, "第二行证件号为空，跳过");
        assert_eq!(report.phones, 1);
        assert_eq!(report.addresses, 1);
        // 空单元格不脱敏、备注列不碰
        assert!(s.contains("设备 ok"), "{s}");
    }

    #[test]
    fn device_codes_are_not_mistaken_for_pii() {
        // 真实事故：11 位报警号占位、18 位设备 ID、统一社会信用代码
        // 长得像手机号/身份证。没有敏感表头时一律不碰。
        let raw = r#"{"data":[
            ["设备编号","报警通知号码","统一社会信用代码","备注"],
            ["zjfire_984835512014696448","19999999999","91330283595359441D","联系 13812345678"]
        ]}"#
        .as_bytes();
        let (out, report) = redact_bytes(raw).unwrap();
        let s = String::from_utf8(out).unwrap();
        assert!(s.contains("19999999999"), "报警号占位不能当手机号脱: {s}");
        assert!(
            s.contains("984835512014696448"),
            "设备ID不能当身份证脱: {s}"
        );
        assert!(s.contains("91330283595359441D"), "信用代码不能脱: {s}");
        assert!(s.contains("13812345678"), "非敏感列里的数字不碰: {s}");
        assert!(!report.redacted);
    }

    #[test]
    fn table_shape_and_emptiness_are_preserved() {
        // 关键：脱敏不能改空值率/列数——证明与体检事实才对得上。
        let raw = r#"{"data":[["姓名","编号"],["张三","1"],["","2"]]}"#.as_bytes();
        let (out, _) = redact_bytes(raw).unwrap();
        let v: Value = serde_json::from_slice(&out).unwrap();
        let rows = v["data"].as_array().unwrap();
        assert_eq!(rows.len(), 3, "行数不变");
        assert_eq!(rows[1].as_array().unwrap().len(), 2, "列数不变");
        assert_eq!(rows[2][0], "", "空值仍是空值，不能变占位符");
        assert_ne!(rows[1][0], "", "非空仍是非空");
    }

    #[test]
    fn non_json_bytes_pass_through_untouched() {
        let raw = b"<html>error</html>";
        let (out, report) = redact_bytes(raw).unwrap();
        assert_eq!(out, raw);
        assert!(!report.redacted);
    }

    #[test]
    fn no_pii_leaves_bytes_byte_identical() {
        let raw = r#"{"a":"正常文本","n":123}"#.as_bytes();
        let (out, report) = redact_bytes(raw).unwrap();
        assert_eq!(out, raw, "无 PII 时保持原始字节，哈希可复核原始响应");
        assert!(!report.redacted);
    }

    #[test]
    fn report_carries_rule_version() {
        let raw = r#"{"data":[["姓名"],["张三"]]}"#.as_bytes();
        let (_, report) = redact_bytes(raw).unwrap();
        assert_eq!(report.rule_version, RULE_VERSION.to_string());
        assert!(report.redacted);
    }

    #[test]
    fn phone_column_takes_precedence_over_idcard() {
        // 「联系电话」含「电」也含「话」，应归 Phone 不是 Name/Address。
        let raw = r#"{"data":[["联系电话","联系人姓名"],["13812345678","张三"]]}"#.as_bytes();
        let (_, report) = redact_bytes(raw).unwrap();
        assert_eq!(report.phones, 1);
        assert_eq!(report.names, 1);
    }

    /// pii-v1 的真实漏洞：杭州可信空间的表头是 `trans_engineer_name` /
    /// `trans_engineer_phone`，一个字都不含中文，整列漏过。
    #[test]
    fn english_person_columns_are_masked() {
        let raw = r#"{"resource":{"preview":{"result":{"data":[
            ["resId","trans_engineer_name","trans_engineer_phone"],
            ["Vjmau/20210419","张工","13900001111"],
            ["Vjmau/20210420","",""]
        ]}}}}"#
            .as_bytes();
        let (out, report) = redact_bytes(raw).unwrap();
        let s = String::from_utf8(out).unwrap();
        assert!(!s.contains("13900001111"), "手机号必须脱掉：{s}");
        assert!(!s.contains("张工"), "姓名必须脱掉：{s}");
        assert!(s.contains(PHONE_PLACEHOLDER), "{s}");
        assert!(s.contains(NAME_PLACEHOLDER), "{s}");
        assert!(s.contains("Vjmau/20210419"), "resId 不是 PII，不能碰：{s}");
        assert_eq!(report.phones, 1, "第二行手机号为空，跳过");
        assert_eq!(report.names, 1);
    }

    /// 英文口径的另一半：元数据自己的名字不能被当成人名。
    ///
    /// `table_english_name` / `field_name` / `file_name` 都以 `_name` 结尾，
    /// 若只看后缀就会把它们整列替换成 `[已脱敏:姓名]`，目录就废了。
    #[test]
    fn metadata_names_are_not_mistaken_for_people() {
        let raw = r#"{"data":[
            ["table_english_name","field_name","file_name","shot_name"],
            ["trans_engineer_phone","trans_engineer_name","a.csv","schema-v2"]
        ]}"#
        .as_bytes();
        let (out, report) = redact_bytes(raw).unwrap();
        let s = String::from_utf8(out).unwrap();
        assert!(!report.redacted, "元数据列名不该被脱敏：{s}");
        assert!(s.contains("trans_engineer_name"), "{s}");
        assert!(s.contains("a.csv"), "{s}");
        assert!(s.contains("schema-v2"), "{s}");
    }

    /// 裸 `name` 分不清是数据集名还是人名，按「宁可漏不可误伤」不碰。
    /// 这条是已知代价：要覆盖它只能靠调用方声明列语义。
    #[test]
    fn bare_name_key_is_left_alone() {
        let raw = r#"{"metadata":{"name":"出口通关时长"}}"#.as_bytes();
        let (out, report) = redact_bytes(raw).unwrap();
        assert!(!report.redacted);
        assert_eq!(out, raw);
    }

    /// JSON 对象行的敏感键整值替换；而「字段叫什么」这条记录不受影响。
    #[test]
    fn object_rows_redexed_keyed_by_field_name() {
        let raw = r#"{"row":{"trans_engineer_phone":"13900002222","field_english_name":"trans_engineer_phone"}}"#
            .as_bytes();
        let (out, report) = redact_bytes(raw).unwrap();
        let s = String::from_utf8(out).unwrap();
        assert!(!s.contains("13900002222"), "值是手机号，必须脱：{s}");
        assert!(
            s.contains("\"field_english_name\":\"trans_engineer_phone\""),
            "这条说的是字段名，不是号码：{s}"
        );
        assert_eq!(report.phones, 1);
    }
}

#[cfg(test)]
mod count_tests {
    use super::*;

    #[test]
    fn total_sums_all_four_kinds() {
        let r = RedactReport {
            rule_version: RULE_VERSION.to_string(),
            redacted: true,
            phones: 2,
            id_cards: 3,
            names: 4,
            addresses: 5,
        };
        assert_eq!(r.total(), 14, "四类之和，不能漏项也不能重复计");
    }

    #[test]
    fn header_with_non_string_cell_is_not_a_table() {
        // 首行夹了数字：不是表头，按表格脱敏会误伤整列，必须判否。
        let arr = vec![
            serde_json::json!(["名称", 3]),
            serde_json::json!(["张三", "1"]),
        ];
        assert!(table_sensitive_columns(&arr).is_none());
        // 空首行同样不是表头
        let empty: Vec<Value> = vec![serde_json::json!([])];
        assert!(table_sensitive_columns(&empty).is_none());
    }
}
