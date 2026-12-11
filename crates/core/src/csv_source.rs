//! 通用 CSV 数据源适配器（业务侧直连）。
//!
//! 这一层回答的问题和 [`crate::fixture_source`] 同源，但面向不会写 Rust、
//! 只有一份表格的业务用户：`assay check --csv your.csv` 就能跑同一套确定性体检，
//! 不触网、不碰冻结产物。内核（`audit` / `evidence` / `proof`）只认 [`CatalogSource`]，
//! 本模块是它的又一个实现，下游采集、聚合、导出、证明**一行不用改**——
//! 这与 ROADMAP 已验证的「接第二个平台只加一个源文件」是同一条结论。
//!
//! ## 两种语义（`--csv-mode`，默认 `table`）
//!
//! - **Table**：整份 CSV = **一个数据集**。表头行是「声明字段」，数据行是样例。
//!   这时「声明」与「实际」同源（都来自这张表的表头），schema 三条规则是**重言式**，
//!   `declared_origin` 如实标成 [`DeclaredOrigin::SampleHeader`]——不把「字段都齐」
//!   当成发现（同 hzdata / news 的诚实处理，见 api.rs 与 D30）。空值率 / 整列空 /
//!   说明长度在这张表上照常算，这才是业务用户真正要的「数据质量」。
//! - **Catalog**：CSV **每行 = 一个数据集**，列是元数据。需要列名映射
//!   （`--csv-id` / `--csv-name` / `--csv-dept` / `--csv-time` / `--csv-cycle` /
//!   `--csv-desc`）。这时「声明」是完整表头、「实际」是该行非空的字段，两者有差 →
//!   `missingFields` 才重新有意义（同 fixture 的 `declaredColumns` 语义）。
//!
//! ## 证据一致性（不变量 2 / 3）
//!
//! `preview_raw` 与 `rows_from_raw` 统一走 [`crate::raw_table`] 的编解码，与 fixture /
//! news 共用同一份 `{"columns":[...],"rows":[[...]]}` 契约——证明针对的快照必须与
//! 实时体检的表格逐字节同一份。`detail_raw` 返回原始文件字节（不重新序列化），
//! `detail_request` 给出 `csv://<绝对路径>#<id>` 交代出处（本地源没有 HTTP 接口，
//! 出处就是磁盘上那一份，`csv://` 不是装饰）。

use crate::api::{CatalogSource, DatasetMeta, DeclaredOrigin, SourceKind};
use crate::model::{CatalogRecord, EvidenceRequest};
use crate::util::safe_id;
use crate::{Error, Result};
use std::fs;
use std::path::Path;

/// CSV 的两种产品语义。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CsvMode {
    /// 整份 CSV 是一个数据集（表头 = 字段，行 = 样例）。
    Table,
    /// CSV 每行是一个数据集（列 = 元数据）。
    Catalog,
}

impl CsvMode {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "table" => Some(CsvMode::Table),
            "catalog" => Some(CsvMode::Catalog),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            CsvMode::Table => "table",
            CsvMode::Catalog => "catalog",
        }
    }
}

/// Catalog 模式的列名映射。业务用户认列名不认下标，所以全部按**列名**指认。
///
/// 只有 `Catalog` 模式用得上；`Table` 模式除 `desc` 外忽略这些（一张表不需要 id/name 列）。
#[derive(Debug, Clone, Default)]
pub struct CsvMapping {
    /// 数据集标识列（缺省时用行号派生）。
    pub id: Option<String>,
    /// 名称列（缺省时回退 id 或「第 N 行」）。
    pub name: Option<String>,
    /// 部门列。
    pub dept: Option<String>,
    /// 最后更新时间列 → 喂给超期 / 停更检查。
    pub time: Option<String>,
    /// 更新周期列 → 喂给停更检查。
    pub cycle: Option<String>,
    /// 说明列 → `description_len`（Table 模式也用它指认「说明」是哪一列）。
    pub desc: Option<String>,
}

/// 从本地 CSV 文件构造的只读数据源。
///
/// 全量在 `open()` 时读进内存（表头 + 数据行 + 预建的目录记录），之后只读；
/// `String` / `Vec` 本身 `Send + Sync`，满足 trait 约束，无需加锁。
#[derive(Debug)]
pub struct CsvSource {
    platform: String,
    mode: CsvMode,
    /// 原始文件字节，`detail_raw` 直接返回它——证据要对**原始字节**算哈希（不变量 3）。
    raw: Vec<u8>,
    /// 解析后的表头（第一行）。
    header: Vec<String>,
    /// 解析后的数据行（表头之后）。
    body: Vec<Vec<String>>,
    /// 绝对路径，证据里的 `csv://` 出处。
    origin: String,
    /// Catalog 模式下预建的目录记录；Table 模式为单元素。
    catalog: Vec<CatalogRecord>,
    /// desc 列下标（映射列名命中时），供 `description_len`。
    desc_idx: Option<usize>,
    /// Table 模式的数据集 id（由文件名派生）。
    table_id: String,
}

impl CsvSource {
    /// 打开一份 CSV。`platform` 缺省时用文件名做平台名。
    ///
    /// - Table：整份当一张表，`mapping.desc` 可选指认说明列。
    /// - Catalog：每行一个数据集，`mapping` 的列名必须在表头里存在，缺列直接报错
    ///   （「不许编」——沿用 hzdata `with_declared` 的口径）。
    pub fn open(
        path: &Path,
        mode: CsvMode,
        platform: Option<&str>,
        mapping: CsvMapping,
    ) -> Result<Self> {
        let raw = fs::read(path)
            .map_err(|e| Error::Other(format!("读取 CSV {}: {e}", path.display())))?;
        let text = std::str::from_utf8(&raw).map_err(|_| {
            Error::Other(format!("CSV {} 不是 UTF-8，请转码后重试", path.display()))
        })?;
        let mut rows = parse_csv(text);
        if rows.is_empty() {
            return Err(Error::Other("CSV 是空的，没有任何行".into()));
        }
        let header = rows.remove(0);
        if header.iter().all(|h| h.trim().is_empty()) {
            return Err(Error::Other("CSV 表头是空的".into()));
        }
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "csv".to_string());
        let platform = platform
            .map(str::to_string)
            .unwrap_or_else(|| format!("CSV·{stem}"));
        let origin = fs::canonicalize(path)
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| path.display().to_string());

        let desc_idx = mapping.desc.as_deref().and_then(|c| col_index(&header, c));
        // desc 指认了列名却没命中，明确报错而不是静默取 0。
        if let Some(d) = mapping.desc.as_deref() {
            if desc_idx.is_none() {
                return Err(Error::Other(format!(
                    "--csv-desc 指的列 '{d}' 不在表头里（表头：{}）",
                    header.join(", ")
                )));
            }
        }

        let (catalog, table_id) = match mode {
            CsvMode::Table => {
                let id = format!("csv-{}", safe_id(&stem));
                let rec = CatalogRecord {
                    id: id.clone(),
                    source_name: platform.clone(),
                    private_dept: None,
                    open_type: None,
                    update_cycle: None,
                    data_size: None,
                    area_type: None,
                    // 单张表没有「最后更新时间」的概念，除非用户指认（此处保守留空）。
                    update_time: None,
                    region_id: None,
                };
                (vec![rec], id)
            }
            CsvMode::Catalog => {
                // 逐个解析映射列下标，任一命中的列名不在表头就当场报错（「不许编」）。
                let id_idx = resolve_idx(&header, &mapping.id, "id")?;
                let name_idx = resolve_idx(&header, &mapping.name, "name")?;
                let dept_idx = resolve_idx(&header, &mapping.dept, "dept")?;
                let time_idx = resolve_idx(&header, &mapping.time, "time")?;
                let cycle_idx = resolve_idx(&header, &mapping.cycle, "cycle")?;

                let mut catalog = Vec::with_capacity(rows.len());
                let mut seen: std::collections::BTreeSet<String> =
                    std::collections::BTreeSet::new();
                for (i, row) in rows.iter().enumerate() {
                    let cell = |idx: Option<usize>| -> Option<String> {
                        idx.and_then(|k| row.get(k))
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty())
                    };
                    let id = cell(id_idx).unwrap_or_else(|| format!("csv-{}", i + 1));
                    if !seen.insert(id.clone()) {
                        return Err(Error::Other(format!("CSV 的 id 列有重复值: {id}")));
                    }
                    catalog.push(CatalogRecord {
                        id,
                        source_name: cell(name_idx).unwrap_or_else(|| format!("第 {} 行", i + 1)),
                        private_dept: cell(dept_idx),
                        open_type: None,
                        update_cycle: cell(cycle_idx),
                        data_size: None,
                        area_type: None,
                        update_time: cell(time_idx),
                        region_id: None,
                    });
                }
                if catalog.is_empty() {
                    return Err(Error::Other("CSV 只有表头，没有数据行".into()));
                }
                (catalog, String::new())
            }
        };

        Ok(Self {
            platform,
            mode,
            raw,
            header,
            body: rows,
            origin,
            catalog,
            desc_idx,
            table_id,
        })
    }

    /// Catalog 模式下 id 对应的数据行（行序与 `catalog` 严格对齐，同一循环建的）。
    fn body_row(&self, id: &str) -> Result<&Vec<String>> {
        let idx = self
            .catalog
            .iter()
            .position(|r| r.id == id)
            .ok_or_else(|| Error::Other(format!("CSV 里没有 id: {id}")))?;
        self.body
            .get(idx)
            .ok_or_else(|| Error::Other(format!("CSV 第 {idx} 行缺失")))
    }

    fn cell(&self, row: &[String], idx: Option<usize>) -> String {
        idx.and_then(|k| row.get(k)).cloned().unwrap_or_default()
    }

    fn desc_len(&self, row: &[String]) -> usize {
        self.cell(row, self.desc_idx).chars().count()
    }
}

impl CatalogSource for CsvSource {
    fn platform(&self) -> &str {
        &self.platform
    }

    fn api_label(&self) -> &'static str {
        "本地 CSV（非在线接口）"
    }

    fn source_kind(&self) -> SourceKind {
        SourceKind::LocalFile
    }

    fn catalog_page(&self, current: usize) -> Result<(usize, usize, Vec<CatalogRecord>)> {
        const PER_PAGE: usize = 100;
        let total = self.catalog.len();
        let pages = total.div_ceil(PER_PAGE);
        let page = if current == 0 || current > pages {
            Vec::new()
        } else {
            self.catalog
                .iter()
                .skip((current - 1) * PER_PAGE)
                .take(PER_PAGE)
                .cloned()
                .collect()
        };
        Ok((total, pages, page))
    }

    fn catalog_all(&self, _threads: usize) -> Result<Vec<CatalogRecord>> {
        Ok(self.catalog.clone())
    }

    fn meta(&self, id: &str) -> Result<DatasetMeta> {
        match self.mode {
            CsvMode::Table => {
                // 声明 = 表头；「有没有样例」看是否真有数据行。
                Ok(DatasetMeta {
                    columns: self.header.clone(),
                    has_preview: !self.body.is_empty(),
                    description_len: self
                        .body
                        .iter()
                        .map(|r| self.desc_len(r))
                        .max()
                        .unwrap_or(0),
                })
            }
            CsvMode::Catalog => {
                let row = self.body_row(id)?;
                Ok(DatasetMeta {
                    // 声明是全量模板（表头），实际看该行非空字段 → missingFields 有意义。
                    columns: self.header.clone(),
                    has_preview: true,
                    description_len: self.desc_len(row),
                })
            }
        }
    }

    fn rows(&self, id: &str, size: usize) -> Result<Vec<Vec<String>>> {
        match self.mode {
            CsvMode::Table => {
                // 表头 + 前 size 行数据，逐格保留空串（空值率 / 整列空靠它）。
                let mut table = Vec::with_capacity(size.min(self.body.len()) + 1);
                table.push(self.header.clone());
                for r in self.body.iter().take(size) {
                    table.push(pad_to(r.clone(), self.header.len()));
                }
                Ok(table)
            }
            CsvMode::Catalog => {
                let row = self.body_row(id)?;
                // 表头 = 该行非空的列名；值行 = 对应值（同 fixture 单行语义）。
                let mut header = Vec::new();
                let mut values = Vec::new();
                for (k, col) in self.header.iter().enumerate() {
                    let v = row.get(k).map(|s| s.trim()).unwrap_or("");
                    if !v.is_empty() {
                        header.push(col.clone());
                        values.push(row.get(k).cloned().unwrap_or_default());
                    }
                }
                Ok(vec![header, values])
            }
        }
    }

    /// 从已存证的原始字节解析表格——与 `rows` 共用 `raw_table` 契约。
    fn rows_from_raw(&self, raw: &[u8]) -> Result<Vec<Vec<String>>> {
        crate::raw_table::parse(raw, "csv")
    }

    fn detail_raw(&self, id: &str) -> Result<Vec<u8>> {
        // Table：原始文件字节就是「详情」。Catalog：取该行对应的原始行字节。
        match self.mode {
            CsvMode::Table => Ok(self.raw.clone()),
            CsvMode::Catalog => {
                // 先确认 id 存在，再回整份原始字节（与 fixture 同源：详情即条目本身，
                // 而条目派生自这份文件；逐行再编码会破坏「原始字节」口径）。
                let _ = self.body_row(id)?;
                Ok(self.raw.clone())
            }
        }
    }

    fn preview_raw(&self, id: &str, size: usize) -> Result<Vec<u8>> {
        crate::raw_table::encode(&self.rows(id, size)?)
    }

    fn declared_origin(&self) -> DeclaredOrigin {
        match self.mode {
            // Table：声明就是表头本身，重言式，如实标注。
            CsvMode::Table => DeclaredOrigin::SampleHeader,
            // Catalog：表头是「模板」，实际取每行非空字段，两者有差，对照有效。
            CsvMode::Catalog => DeclaredOrigin::Detail,
        }
    }

    fn detail_request(&self, id: &str) -> Option<EvidenceRequest> {
        let frag = if self.mode == CsvMode::Table {
            self.table_id.as_str()
        } else {
            id
        };
        Some(EvidenceRequest {
            method: "GET".into(),
            url: format!("csv://{}#{frag}", self.origin),
            body: None,
        })
    }

    fn preview_request(&self, id: &str, _size: usize) -> Option<EvidenceRequest> {
        // 样例与详情派生自同一份文件，没有第二个请求。
        self.detail_request(id)
    }
}

/// 按列名在下标表里找位置（区分大小写不敏感，容忍 BOM/空白）。
fn col_index(header: &[String], name: &str) -> Option<usize> {
    let want = name.trim().trim_start_matches('\u{feff}');
    header
        .iter()
        .position(|h| h.trim().trim_start_matches('\u{feff}') == want)
}

fn resolve_idx(header: &[String], name: &Option<String>, tag: &str) -> Result<Option<usize>> {
    match name.as_deref() {
        Some(c) => match col_index(header, c) {
            Some(i) => Ok(Some(i)),
            None => Err(Error::Other(format!(
                "--csv-{tag} 指的列 '{c}' 不在表头里（表头：{}）",
                header.join(", ")
            ))),
        },
        None => Ok(None),
    }
}

/// 把一行补齐到 `n` 列（右侧补空串），保证列对齐——空值率 / 整列空按列数算，
/// 短行不能让某一列「凭空消失」。
fn pad_to(mut row: Vec<String>, n: usize) -> Vec<String> {
    row.resize(n, String::new());
    row
}

/// RFC4180 风格的极简 CSV 解析：支持引号包裹、`""` 转义、字段内的逗号与换行、
/// CRLF 行尾与首部 BOM。只吃 UTF-8（上层已校验），不处理分隔符自定义——
/// 分号 CSV 让用户先转码，不在这里养一把「什么都能猜」的糊涂尺子。
fn parse_csv(text: &str) -> Vec<Vec<String>> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut field = String::new();
    let mut row: Vec<String> = Vec::new();
    let mut in_quotes = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        match c {
            '"' => in_quotes = true,
            ',' => {
                row.push(std::mem::take(&mut field));
            }
            '\n' => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            '\r' => {
                // CRLF：\r 单独出现也当行尾；\r\n 由下一轮的 \n 收尾前 field 已空。
                if chars.peek() == Some(&'\n') {
                    continue;
                }
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            _ => field.push(c),
        }
    }
    // 收尾：还有未提交的 field 或 row 就补最后一行（文件末尾无换行是常态）。
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    // 丢掉完全空的尾行（只有一个空字段的行），避免尾随换行造出一行脏数据。
    while rows
        .last()
        .is_some_and(|r| r.len() == 1 && r[0].trim().is_empty())
    {
        rows.pop();
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_csv(tag: &str, body: &str) -> crate::testtmp::TmpFile {
        let f = crate::testtmp::TmpFile::new(&format!("csv-{tag}"), "data.csv");
        f.write_str(body);
        f
    }

    #[test]
    fn parses_quoted_fields_with_comma_and_escape() {
        let src = CsvSource::open(
            &tmp_csv(
                "quote",
                "名称,备注\n甲,一,二\n乙,\"带,逗号\"\n丙,\"含\"\"引号\"\"\"\n",
            ),
            CsvMode::Table,
            None,
            CsvMapping::default(),
        )
        .unwrap();
        // 第一行表头两列，数据里「甲,一,二」是 3 列——脏行不致命，但引号内逗号必须整块。
        let table = src.rows("csv-data", 10).unwrap();
        assert_eq!(table[0], vec!["名称", "备注"]);
        assert_eq!(table[2], vec!["乙", "带,逗号"]);
        assert_eq!(table[3][1], "含\"引号\"");
    }

    #[test]
    fn table_mode_declares_sample_header() {
        let src = CsvSource::open(
            &tmp_csv("table", "a,b,c\n1,,3\n4,5,\n"),
            CsvMode::Table,
            None,
            CsvMapping::default(),
        )
        .unwrap();
        assert_eq!(src.declared_origin(), DeclaredOrigin::SampleHeader);
        let m = src.meta("csv-data").unwrap();
        assert_eq!(m.columns, vec!["a", "b", "c"]);
        assert!(m.has_preview);
        let rows = src.rows("csv-data", 10).unwrap();
        assert_eq!(rows.len(), 3, "表头 + 2 数据行");
        assert_eq!(rows[1], vec!["1", "", "3"], "空值留成空串供空值率");
    }

    #[test]
    fn table_mode_truncates_to_size() {
        let body = "a,b\n".to_string() + &vec!["1,2"; 30].join("\n");
        let src = CsvSource::open(
            &tmp_csv("size", &body),
            CsvMode::Table,
            None,
            CsvMapping::default(),
        )
        .unwrap();
        let rows = src.rows("csv-data", 10).unwrap();
        assert_eq!(rows.len(), 11, "表头 + 至多 size 行");
    }

    #[test]
    fn catalog_mode_maps_records_and_flags_missing_fields() {
        let src = CsvSource::open(
            &tmp_csv(
                "catalog",
                "code,title,dept,updated\nA1,数据集甲,销售部,2026-01-01\nA2,数据集乙,,2025-03-01\n",
            ),
            CsvMode::Catalog,
            Some("我的目录"),
            CsvMapping {
                id: Some("code".into()),
                name: Some("title".into()),
                dept: Some("dept".into()),
                time: Some("updated".into()),
                cycle: None,
                desc: None,
            },
        )
        .unwrap();
        assert_eq!(src.platform(), "我的目录");
        let all = src.catalog_all(1).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].id, "A1");
        assert_eq!(all[0].source_name, "数据集甲");
        assert_eq!(all[0].private_dept.as_deref(), Some("销售部"));
        assert_eq!(all[0].update_time.as_deref(), Some("2026-01-01"));
        assert_eq!(all[1].private_dept, None, "空部门留 None，不编");
        // 声明 = 全量表头(4)，实际 = A2 非空列(3，缺 dept) → missingFields 有意义。
        assert_eq!(src.declared_origin(), DeclaredOrigin::Detail);
        let m = src.meta("A2").unwrap();
        assert_eq!(m.columns.len(), 4);
        let table = src.rows("A2", 10).unwrap();
        assert!(!table[0].contains(&"dept".to_string()), "空列不进表头");
    }

    #[test]
    fn catalog_mode_rejects_unknown_mapped_column() {
        let e = CsvSource::open(
            &tmp_csv("badmap", "a,b\n1,2\n"),
            CsvMode::Catalog,
            None,
            CsvMapping {
                id: Some("nonexistent".into()),
                ..Default::default()
            },
        );
        let err = e.unwrap_err().to_string();
        assert!(err.contains("--csv-id"), "报错要指到具体参数: {err}");
        assert!(err.contains("nonexistent"), "报错要印出错列名: {err}");
    }

    #[test]
    fn catalog_mode_rejects_duplicate_id() {
        let e = CsvSource::open(
            &tmp_csv("dup", "code,x\nA,1\nA,2\n"),
            CsvMode::Catalog,
            None,
            CsvMapping {
                id: Some("code".into()),
                ..Default::default()
            },
        );
        assert!(
            e.unwrap_err().to_string().contains("重复"),
            "id 重复必须出声"
        );
    }

    #[test]
    fn raw_snapshot_roundtrips_to_same_table() {
        // 不变量 2/3：证明针对的快照必须与实时表格逐字节一致。
        let src = CsvSource::open(
            &tmp_csv("raw", "a,b,c\n1,,3\n4,5,6\n"),
            CsvMode::Table,
            None,
            CsvMapping::default(),
        )
        .unwrap();
        let fresh = src.rows("csv-data", 10).unwrap();
        let from_raw = src
            .rows_from_raw(&src.preview_raw("csv-data", 10).unwrap())
            .unwrap();
        assert_eq!(fresh, from_raw);
    }

    #[test]
    fn rejects_empty_and_header_only() {
        let e = CsvSource::open(
            &tmp_csv("empty", ""),
            CsvMode::Table,
            None,
            CsvMapping::default(),
        );
        assert!(e.unwrap_err().to_string().contains("空"));
        let h = CsvSource::open(
            &tmp_csv("hdr", "a,b\n"),
            CsvMode::Catalog,
            None,
            CsvMapping::default(),
        );
        assert!(h.unwrap_err().to_string().contains("只有表头"));
    }

    #[test]
    fn detail_request_is_local_origin_not_http() {
        let src = CsvSource::open(
            &tmp_csv("req", "a,b\n1,2\n"),
            CsvMode::Table,
            None,
            CsvMapping::default(),
        )
        .unwrap();
        let req = src.detail_request("csv-data").unwrap();
        assert!(
            req.url.starts_with("csv://"),
            "本地源出处是磁盘那一份: {}",
            req.url
        );
        assert!(req.url.contains("#csv-data"));
        assert!(src.preview_request("csv-data", 10).is_some());
    }

    #[test]
    fn mode_parse_is_lenient_on_case_and_rejects_unknown() {
        assert_eq!(CsvMode::parse("TABLE"), Some(CsvMode::Table));
        assert_eq!(CsvMode::parse(" catalog "), Some(CsvMode::Catalog));
        assert_eq!(CsvMode::parse("json"), None);
    }

    #[test]
    fn strips_bom_and_crlf() {
        let src = CsvSource::open(
            &tmp_csv("bom", "\u{feff}a,b\r\n1,2\r\n"),
            CsvMode::Table,
            None,
            CsvMapping::default(),
        )
        .unwrap();
        assert_eq!(src.header[0], "a", "BOM 要剥掉，不然第一列名带脏字符");
        assert_eq!(src.rows("csv-data", 10).unwrap()[1], vec!["1", "2"]);
    }

    #[test]
    fn desc_len_reads_mapped_column() {
        let src = CsvSource::open(
            &tmp_csv("desc", "id,summary\nA,一段很长的说明文字\nB,短\n"),
            CsvMode::Catalog,
            None,
            CsvMapping {
                id: Some("id".into()),
                desc: Some("summary".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(
            src.meta("A").unwrap().description_len,
            "一段很长的说明文字".chars().count()
        );
        assert_eq!(src.meta("B").unwrap().description_len, 1);
    }
}
