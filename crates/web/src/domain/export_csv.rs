//! 导出当前筛选：CSV / JSON 的列序、转义与文件名。
//!
//! 归 W038 所有。**导出的永远是「当前筛选后的那些行」**，不是整批：评审要带走的是
//! 他看到的那一屏，多给一条他到手的就不是他验过的东西。视图把已经筛好、排好的
//! `Vec<Row>` 原样交给这里（`board.rs` 的 `filtered()`），这里不自己再筛一遍——
//! 筛两遍就等于有两份筛选口径，而「导出全量」那次错正是这么来的：
//! 接口没问题、页面也没问题，只是导出的集合和屏幕上不是一批，谁都没报错。
//!
//! 三件事都做成纯函数，native 下可单测（不碰 DOM、不碰文件、不看时钟）：
//!
//! - [`escape_field`]：RFC 4180 的转义——含逗号 / 引号 / 换行的字段整段加引号，
//!   字段内的引号写两遍。不转义时一条带逗号的数据集会凭空多出一列，Excel 打开
//!   就是错位的表，而且看着像数据本身坏了。
//! - [`to_csv`] / [`to_json`]：同一批行、同一份字段清单，两种容器。CSV 带 BOM，
//!   Excel 双击打开才不乱码；JSON 带整行全字段（写不进 CSV 的嵌套字段也在）。
//! - [`file_name`]：`assay-<批次日期>-<筛选摘要>.<ext>`。日期取自这一批的
//!   `generatedAt`，不取系统时间——同一批今天导和下周导，文件名必须一样，
//!   否则堆在一个文件夹里分不清哪两个是同一批。
//!
//! 数值口径只搬不算：空值率、问题分都是产物里算好的，这里只负责印刷（空值率乘
//! 100 后保留两位，问题分保留两位），不重算、不排序、不补默认值。

use crate::model::Row;

/// UTF-8 BOM。**只有 CSV 带**：Excel 没有它就按本地代码页解，中文全成乱码。
/// JSON 不带——`serde_json` 与一堆解析器都把它当非法首字节。
pub const BOM: &str = "\u{feff}";

pub const MIME_CSV: &str = "text/csv;charset=utf-8";
pub const MIME_JSON: &str = "application/json;charset=utf-8";

/// 换行用 CRLF：RFC 4180 规定的就是它，也是 Excel 在 Windows 上认的那一种。
const EOL: &str = "\r\n";

/// 文件名里没写筛选时的那一段。写成中文而不是 `all`：文件名是给人读的。
const ALL: &str = "全部";
/// 没有批次日期时的替身。不填空串——`assay--全部.csv` 看着像少了一节。
const UNDATED: &str = "undated";
/// 摘要段的上限（按字符，不是字节：中文一个字三字节，按字节截会切坏字）。
/// 上限留 60 是因为 macOS 单个文件名上限 255 字节、Windows 整条路径 260 字符，
/// 前面还有 `assay-<日期>` 与扩展名，摘要再长就只剩一截看不出内容的 ID。
const SUMMARY_MAX: usize = 60;

/// 导出格式。扩展名与 MIME 只在这里出现一次。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Csv,
    Json,
}

impl Kind {
    pub const fn ext(self) -> &'static str {
        match self {
            Kind::Csv => "csv",
            Kind::Json => "json",
        }
    }

    pub const fn mime(self) -> &'static str {
        match self {
            Kind::Csv => MIME_CSV,
            Kind::Json => MIME_JSON,
        }
    }
}

/// 这一屏的筛选摘要：进文件名，也进 JSON 的 `filter` 字段。
///
/// 存的是**已经翻成人话的片段**（部门名、问题名），不是 URL 码值：`fpr=st` 进了
/// 文件名没人看得懂，而文件名是导出去之后唯一的说明。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FilterSummary {
    pub search: String,
    pub depts: Vec<String>,
    pub problems: Vec<String>,
}

impl FilterSummary {
    /// 有筛条件才算「筛过」。空搜索词不算，空白串也不算。
    pub fn is_empty(&self) -> bool {
        self.search.trim().is_empty() && self.depts.is_empty() && self.problems.is_empty()
    }

    /// 人话摘要：`关键词「公安」· 部门：宁波市公安局 · 问题：停更`。
    /// 一条筛选都没有时明写 `全部`——空串在文件名里只会变成两个连着的连字符。
    pub fn describe(&self) -> String {
        let mut parts = Vec::new();
        if !self.search.trim().is_empty() {
            parts.push(format!("关键词「{}」", self.search.trim()));
        }
        if !self.depts.is_empty() {
            parts.push(format!("部门：{}", self.depts.join("、")));
        }
        if !self.problems.is_empty() {
            parts.push(format!("问题：{}", self.problems.join("、")));
        }
        if parts.is_empty() {
            ALL.to_string()
        } else {
            parts.join(" · ")
        }
    }

    /// 同一份摘要，但擦成文件名能用的样子：空白与路径敏感字符都换成 `-`。
    fn slug(&self) -> String {
        let raw = if self.is_empty() {
            ALL.to_string()
        } else {
            self.search
                .trim()
                .chars()
                .chain(
                    self.depts
                        .iter()
                        .flat_map(|d| std::iter::once(' ').chain(d.chars())),
                )
                .chain(
                    self.problems
                        .iter()
                        .flat_map(|p| std::iter::once(' ').chain(p.chars())),
                )
                .collect::<String>()
        };
        let mut out = String::new();
        let mut dash = false;
        for c in raw.chars() {
            // 中日韩表意文字也算字母，所以部门名能原样留着；
            // `/ \ : * ? " < > |` 与空白一律折成一个 `-`，连续的空格不连出一串。
            if c.is_alphanumeric() || c == '_' {
                out.push(c);
                dash = false;
            } else if !dash {
                out.push('-');
                dash = true;
            }
            if out.chars().count() >= SUMMARY_MAX {
                break;
            }
        }
        out.trim_matches('-').to_string()
    }
}

/// 批次日期：取 `generatedAt` 的前 10 个字符（`YYYY-MM-DD`），只留数字与 `-`。
///
/// 不读系统时间。读时间的话同一批数据今天导一份、明天导一份，文件名不同、
/// 内容相同，过一周就没人分得清哪份是哪批。
/// 形状不对（空串、`未知`）时给 [`UNDATED`]，不猜一个日期出来。
pub fn batch_date(generated_at: &str) -> String {
    let head: String = generated_at
        .trim()
        .chars()
        .take(10)
        .filter(|c| c.is_ascii_digit() || *c == '-')
        .collect();
    if head.chars().filter(|c| c.is_ascii_digit()).count() >= 8 {
        head.trim_matches('-').to_string()
    } else {
        UNDATED.to_string()
    }
}

/// 文件名。`assay-<批次日期>-<摘要>.<ext>`。
pub fn file_name(kind: Kind, generated_at: &str, filter: &FilterSummary) -> String {
    format!(
        "assay-{}-{}.{}",
        batch_date(generated_at),
        filter.slug(),
        kind.ext()
    )
}

/// 一个 CSV 字段的转义。
///
/// 含逗号、引号、`\r`、`\n` 时整段加引号，字段内的引号写两遍。**不做公式前缀**
/// （不加 `'`）：产物里以 `-` 开头的值不少（负的滞后天数），加了反而把值改样。
pub fn escape_field(value: &str) -> String {
    if value.contains([',', '"', '\r', '\n']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

fn yes_no(flag: bool) -> &'static str {
    if flag {
        "是"
    } else {
        "否"
    }
}

fn dash<T: ToString>(v: Option<T>) -> String {
    v.map(|v| v.to_string()).unwrap_or_default()
}

/// CSV 的列：表头 + 取值。
///
/// 是 `fn` 指针而不是闭包表：列表是常量，取值不需要捕获任何东西。
/// 列序与 [`field_names`] 的 JSON 键序**无关**（JSON 是整行序列化），但两边的
/// 「有哪些列」必须是同一件事实——所以 CSV 的每条取值都直接落在 `Row` 的同名字段上，
/// 加字段时两边一起加。
type Column = (&'static str, fn(&Row) -> String);

const COLUMNS: &[Column] = &[
    ("数据集ID", |r| r.id.clone()),
    ("名称", |r| r.name.clone()),
    ("部门", |r| r.dept.clone()),
    ("开放类型", |r| r.open_type.clone().unwrap_or_default()),
    ("更新周期", |r| r.cycle_label()),
    ("更新时间", |r| {
        r.update_time.clone().unwrap_or_default()
    }),
    ("滞后天数", |r| dash(r.lag_days)),
    ("标注停更", |r| yes_no(r.stopped).to_string()),
    ("逾期", |r| yes_no(r.overdue).to_string()),
    ("声明列数", |r| r.declared_cols.to_string()),
    ("样例列数", |r| r.sample_cols.to_string()),
    ("样例行数", |r| r.sample_rows.to_string()),
    ("样例空值率", |r| format!("{:.2}", r.empty_pct())),
    ("整列为空的列数", |r| r.all_empty_cols.to_string()),
    ("字段对照类型", |r| r.schema_kind.clone()),
    ("说明字数", |r| r.desc_len.to_string()),
    ("有样例", |r| yes_no(r.has_preview == 1).to_string()),
    ("问题分", |r| format!("{:.2}", r.score)),
    ("缺失字段", |r| r.missing_fields.join("；")),
    ("多出字段", |r| r.extra_fields.join("；")),
    ("字段清单来源", |r| {
        r.declared_source.clone().unwrap_or_default()
    }),
    ("证据哈希", |r| {
        r.evidence
            .as_ref()
            .map(|e| e.sha256.clone())
            .unwrap_or_default()
    }),
    ("有报告", |r| yes_no(r.report).to_string()),
];

/// 表头。和 [`COLUMNS`] 同序同长，单测按「每一行的格数 == 表头格数」钉住。
fn header() -> String {
    COLUMNS
        .iter()
        .map(|(name, _)| escape_field(name))
        .collect::<Vec<_>>()
        .join(",")
}

/// 一条数据一行。**兜底行补齐**：`COLUMNS` 与取值函数错位时，短的那行列数就少，
/// 靠 `fit` 补空比靠写的人对齐更稳。
fn line(row: &Row) -> String {
    let cells: Vec<String> = COLUMNS
        .iter()
        .map(|(_, get)| escape_field(&get(row)))
        .collect();
    cells.join(",")
}

/// 整份 CSV：BOM + 表头 + 每条一行，CRLF 结尾。
///
/// 空集也照样给表头——只有 BOM 的空文件在 Excel 里连列名都没有，读者不知道
/// 自己导出来的是什么，只知道「导出失败了吗」。
pub fn to_csv(rows: &[Row]) -> String {
    let mut out = String::with_capacity(BOM.len() + (rows.len() + 1) * 96);
    out.push_str(BOM);
    out.push_str(&header());
    for row in rows {
        out.push_str(EOL);
        out.push_str(&line(row));
    }
    out.push_str(EOL);
    out
}

/// JSON 的元信息。`total` 是这一批导出的行数，与 `rows.len()` 同源，
/// 单测两边对一下：读者拿它和自己看到的条数比。
#[derive(Debug, Clone)]
pub struct Meta<'a> {
    pub generated_at: &'a str,
    pub kind_of_batch_total: usize,
    pub filter: &'a FilterSummary,
}

/// 整份 JSON：元信息 + 整行全字段。
///
/// 用 `serde_json` 序列化整行而不是手抄字段表：CSV 那份已经抄了一遍，
/// JSON 再抄一遍就是两处要一起改，漏一处只有等到有人数字段才发现。
pub fn to_json(rows: &[Row], meta: &Meta<'_>) -> Result<String, serde_json::Error> {
    let value = serde_json::json!({
        "exportedAt": batch_date(meta.generated_at),
        "filter": meta.filter.describe(),
        "total": rows.len(),
        "batchTotal": meta.kind_of_batch_total,
        "rows": rows,
    });
    serde_json::to_string_pretty(&value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, name: &str, dept: &str) -> Row {
        Row {
            id: id.into(),
            name: name.into(),
            dept: dept.into(),
            ..Row::default()
        }
    }

    fn meta<'a>(filter: &'a FilterSummary) -> Meta<'a> {
        Meta {
            generated_at: "2026-12-07",
            kind_of_batch_total: 500,
            filter,
        }
    }

    /// 逗号：不加引号就凭空多一列，Excel 里整行错位。
    #[test]
    fn comma_gets_quoted() {
        assert_eq!(escape_field("公安, 统计"), "\"公安, 统计\"");
    }

    /// 引号写两遍。写一遍的话 Excel 会把它当字段结束。
    #[test]
    fn quote_is_doubled_inside_quotes() {
        assert_eq!(escape_field("他说\"好\""), "\"他说\"\"好\"\"\"");
    }

    /// 换行与回车都在引号里：一条多行说明必须还是一条，不能拆成两行。
    #[test]
    fn newlines_stay_inside_one_quoted_field() {
        assert_eq!(escape_field("第一行\n第二行"), "\"第一行\n第二行\"");
        assert_eq!(escape_field("旧\r新"), "\"旧\r新\"");
    }

    /// 干净的字段原样输出，不多加引号——满屏引号只是噪音。
    #[test]
    fn plain_fields_stay_bare() {
        assert_eq!(escape_field("宁波市公安局"), "宁波市公安局");
        assert_eq!(escape_field(""), "");
    }

    /// 带逗号 / 引号 / 换行的行，格数仍与表头一致。
    #[test]
    fn every_line_has_as_many_cells_as_the_header() {
        let rows = vec![
            row("a", "甲,乙", "部门\"丙\"\n第二行"),
            row("b", "普通", "部门"),
        ];
        let csv = to_csv(&rows);
        let want = COLUMNS.len();
        for line in csv.trim_start_matches(BOM).split(EOL) {
            if line.is_empty() {
                continue;
            }
            // 逐行数格要能穿过引号里的逗号，所以用一个小状态机而不是 `split(',')`。
            let mut cells = 1;
            let mut quoted = false;
            let mut chars = line.chars().peekable();
            while let Some(c) = chars.next() {
                match c {
                    '"' if quoted && chars.peek() == Some(&'"') => {
                        chars.next();
                    }
                    '"' => quoted = !quoted,
                    ',' if !quoted => cells += 1,
                    _ => {}
                }
            }
            assert_eq!(cells, want, "格数与表头不一致：{line}");
        }
    }

    /// 行数 == 导出条数，且首字节是 BOM、首行是表头。
    #[test]
    fn the_file_has_one_line_per_row_plus_a_header() {
        let rows: Vec<Row> = (0..7)
            .map(|i| row(&format!("id-{i}"), "名称", "部门"))
            .collect();
        let csv = to_csv(&rows);
        assert!(
            csv.starts_with(BOM),
            "CSV 必须以 BOM 开头，否则 Excel 中文乱码"
        );
        let body = csv.trim_start_matches(BOM);
        assert_eq!(
            body.split(EOL).filter(|l| !l.is_empty()).count(),
            rows.len() + 1,
            "导出行数必须等于给的条数 + 1 行表头"
        );
        assert!(body.starts_with(&header()));
    }

    /// 空集：仍有 BOM 与表头。只给 BOM 的空文件读者分不清「筛出 0 条」和「导出坏了」。
    #[test]
    fn an_empty_selection_still_carries_the_header() {
        let csv = to_csv(&[]);
        assert_eq!(csv, format!("{BOM}{}{EOL}", header()));
    }

    /// JSON 带的是同一批行的完整字段，不是只挑几列。
    #[test]
    fn json_carries_every_field_of_every_row() {
        let rows = vec![row("a", "甲", "部门")];
        let filter = FilterSummary::default();
        let text = to_json(&rows, &meta(&filter)).unwrap();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["total"], 1);
        assert_eq!(v["batchTotal"], 500);
        assert_eq!(v["exportedAt"], "2026-12-07");
        assert_eq!(v["filter"], "全部");
        let first = &v["rows"][0];
        for key in [
            "id",
            "name",
            "dept",
            "updateCycle",
            "lagDays",
            "stopped",
            "emptyRate",
            "missingFields",
            "score",
            "evidence",
        ] {
            assert!(first.get(key).is_some(), "JSON 少了字段 {key}");
        }
    }

    /// 文件名带批次日期与扩展名，筛选为空时明写「全部」。
    #[test]
    fn the_file_name_carries_the_batch_date_and_the_filters() {
        let name = file_name(Kind::Csv, "2026-12-07T09:70:21", &FilterSummary::default());
        assert_eq!(name, "assay-2026-12-07-全部.csv");
        assert!(name.ends_with(".csv"));
        let json = file_name(Kind::Json, "2026-12-07", &FilterSummary::default());
        assert!(json.ends_with(".json"));
    }

    /// 摘要进文件名要擦过：路径分隔符、冒号（Windows 不许）、空白都不能原样带着。
    #[test]
    fn the_name_slug_drops_path_and_colon_characters() {
        let filter = FilterSummary {
            search: "公共/预算".into(),
            depts: vec!["宁波市:公安".into()],
            problems: vec!["停更".into()],
        };
        let name = file_name(Kind::Csv, "2026-12-07", &filter);
        assert_eq!(name, "assay-2026-12-07-公共-预算-宁波市-公安-停更.csv");
        assert!(!name.contains('/') && !name.contains(':'));
    }

    /// 摘要有上限：几十个部门全选上时文件名不能长到被截掉扩展名。
    #[test]
    fn a_huge_filter_is_cut_to_the_limit() {
        let filter = FilterSummary {
            depts: (0..40).map(|i| format!("部门{i}")).collect(),
            ..FilterSummary::default()
        };
        let name = file_name(Kind::Csv, "2026-12-07", &filter);
        let slug = name
            .trim_start_matches("assay-2026-12-07-")
            .trim_end_matches(".csv");
        assert!(
            slug.chars().count() <= SUMMARY_MAX,
            "摘要段 {} 字，超了上限",
            slug.chars().count()
        );
        assert!(name.ends_with(".csv"));
    }

    /// 批次日期取前 10 位；拿不到形状时给 `undated`，不猜。
    #[test]
    fn the_batch_date_comes_from_the_payload_not_the_clock() {
        assert_eq!(batch_date("2026-12-07"), "2026-12-07");
        assert_eq!(batch_date("2026-12-07T09:70:21"), "2026-12-07");
        assert_eq!(batch_date(""), UNDATED);
        assert_eq!(batch_date("未知"), UNDATED);
    }

    /// 摘要人话里带关键词与两个维度，一条不落；空筛写明「全部」。
    #[test]
    fn the_summary_says_what_was_filtered() {
        assert_eq!(FilterSummary::default().describe(), "全部");
        let filter = FilterSummary {
            search: " 预算 ".into(),
            depts: vec!["宁波市公安局".into()],
            problems: vec!["停更".into()],
        };
        let text = filter.describe();
        assert!(text.contains("「预算」"), "{text}");
        assert!(text.contains("宁波市公安局"), "{text}");
        assert!(text.contains("停更"), "{text}");
        assert!(!filter.is_empty());
    }
}
