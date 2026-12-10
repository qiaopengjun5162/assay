//! 热力矩阵：部门 × 问题类型的密度。
//!
//! 归 W057 所有。两个维度各自看都是一列数，叠起来才看得出「哪个部门集中出哪类
//! 问题」——所以这里只做「交叉计数 → 档位」。不碰 Leptos、不碰 DOM，native 下
//! 可单测：色阶映射错了不会报错，只会让人读到一张好看但说谎的表。
//!
//! 三条口径写死在这里，视图层不许再各自判一遍：
//!
//! 1. **缺失 ≠ 0**。0 是「查过了，一个也没有」，缺失是「这格根本没查到」。
//!    两者都参与画格子，但档位不同（[`Tone::Zero`] / [`Tone::Missing`]），
//!    文字不同（`0` / `—`）。把缺失补成 0，热力图会把「不知道」画成「很干净」——
//!    这是这类图最常见的假绿。
//! 2. **档位只看本矩阵的最大值**，分五档等宽。不按全站历史最大：跨批次比较时
//!    最大值会漂，同一张表里两格深浅不变，读者却会拿两批颜色互相对照。
//! 3. **行与列的次序是确定的**：按总量降序，同量按名字升序。用 HashMap 的迭代
//!    顺序去画，刷新一次图就换个样子，读者会以为数据变了。
//!
//! 颜色值不在 Rust 里：档位只给出 CSS 类名（[`Tone::class`]），具体色值在
//! `style/charts/heatmap.css` 里成对定义，单测读回那份文件逐档量对比度。

use crate::format::num::{fmt_num, NO_DATA};

/// 色阶档数。五档是「看得出梯子」与「相邻还分得清」的交点：
/// 三档分不出「略多」，七档以上相邻两格在屏幕上已经是同一个颜色。
pub const LEVELS: u8 = 5;

/// 一格能是多少种「问题类型」。
///
/// 与 `crates/judge/src/checks.rs` 的十张检 查表一一对应。前端刻意不依赖 core
/// （core 带网络依赖，拉进 wasm 会撑大产物），所以 id 与短名在这里持一份：
/// 单测拿 `include_str!` 把 id 逐条和 core 的登记表对账，写错一个字母就红。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Issue {
    SchemaCount,
    SchemaFieldSet,
    SchemaNamingOnly,
    AllEmptyColumn,
    EmptyRateHigh,
    StoppedUpdate,
    OverdueClaim,
    DescTooShort,
    NoPreview,
    PreviewHeaderOnly,
}

impl Issue {
    /// 稳定的规则 id，与 core 的 `Check::id` 同字面。
    pub fn id(self) -> &'static str {
        match self {
            Self::SchemaCount => "schema-count",
            Self::SchemaFieldSet => "schema-field-set",
            Self::SchemaNamingOnly => "schema-naming-only",
            Self::AllEmptyColumn => "all-empty-column",
            Self::EmptyRateHigh => "empty-rate-high",
            Self::StoppedUpdate => "stopped-update",
            Self::OverdueClaim => "overdue-claim",
            Self::DescTooShort => "desc-too-short",
            Self::NoPreview => "no-preview",
            Self::PreviewHeaderOnly => "preview-header-only",
        }
    }

    /// 列头上的短名。core 的 `title` 是整句（「声明列数与样例列数不一致」），
    /// 直接当列头会在 4.5ch 宽的表头里折成五行，读者得靠数行高对列。
    /// 短名只求认得出，完整说法在 `title` 属性与图注里。
    pub fn short(self) -> &'static str {
        match self {
            Self::SchemaCount => "列数不符",
            Self::SchemaFieldSet => "字段集合不符",
            Self::SchemaNamingOnly => "仅命名差异",
            Self::AllEmptyColumn => "整列全空",
            Self::EmptyRateHigh => "空值率偏高",
            Self::StoppedUpdate => "平台标停更",
            Self::OverdueClaim => "逾期未更新",
            Self::DescTooShort => "说明过短",
            Self::NoPreview => "无样例",
            Self::PreviewHeaderOnly => "仅表头",
        }
    }

    /// 全部十种，顺序同 core 的登记表。画图时列次序会重排，这里是「全集」。
    pub const ALL: [Self; 10] = [
        Self::SchemaCount,
        Self::SchemaFieldSet,
        Self::SchemaNamingOnly,
        Self::AllEmptyColumn,
        Self::EmptyRateHigh,
        Self::StoppedUpdate,
        Self::OverdueClaim,
        Self::DescTooShort,
        Self::NoPreview,
        Self::PreviewHeaderOnly,
    ];

    /// id → 类型。认不出返回 `None` 而不是塞一个「其他」：
    /// 新规则上线时，前端会**少一列**而不是把几条不同的规则混进同一列。
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|i| i.id() == id)
    }
}

/// 一格落在哪一档。
///
/// `Missing` 与 `Zero` 单独成档，不占五个热度档：它们回答的不是「多不多」，
/// 而是「这一格算不算数」。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Tone {
    /// 没查到这一格。底纹画斜线，文字是破折号。
    Missing,
    /// 查过了，一个也没有。实底，文字是 0。
    Zero,
    L1,
    L2,
    L3,
    L4,
    L5,
}

impl Tone {
    /// 挂到格子上的类名。视图层只认这个字符串，不看数字档位自己拼。
    pub fn class(self) -> &'static str {
        match self {
            Self::Missing => "heatmap__cell--missing",
            Self::Zero => "heatmap__cell--zero",
            Self::L1 => "heatmap__cell--l1",
            Self::L2 => "heatmap__cell--l2",
            Self::L3 => "heatmap__cell--l3",
            Self::L4 => "heatmap__cell--l4",
            Self::L5 => "heatmap__cell--l5",
        }
    }

    /// 热度档位序号（1..=5）；缺失与 0 返回 `None`。
    ///
    /// 给「档位 → 图例」这类按序号取值的场景用；判断「是不是缺失」请用
    /// `matches!(tone, Tone::Missing)`，别比序号。
    pub fn level(self) -> Option<u8> {
        match self {
            Self::Missing | Self::Zero => None,
            Self::L1 => Some(1),
            Self::L2 => Some(2),
            Self::L3 => Some(3),
            Self::L4 => Some(4),
            Self::L5 => Some(5),
        }
    }
}

/// 取值 → 档位。`None` 是缺失，`Some(0)` 是零，`Some(n>0)` 按 `max` 等分五档。
///
/// 单调不减：同一列里更大的数不会落到更浅的档。用整数向上取整而不是浮点，
/// 避免 `0.2 * 5` 这类尾数把相邻两格推到不同档又在另一台机器上翻回去。
/// `max == 0`（整张表全是 0 或全缺失）时，非零值给最低档而不是除零。
pub fn tone(value: Option<u64>, max: u64) -> Tone {
    let Some(v) = value else {
        return Tone::Missing;
    };
    if v == 0 {
        return Tone::Zero;
    }
    if max == 0 {
        return Tone::L1;
    }
    let level = (u128::from(v) * u128::from(LEVELS))
        .div_ceil(u128::from(max))
        .clamp(1, u128::from(LEVELS)) as u8;
    match level {
        1 => Tone::L1,
        2 => Tone::L2,
        3 => Tone::L3,
        4 => Tone::L4,
        _ => Tone::L5,
    }
}

/// 格子里印的字：缺失印 [`NO_DATA`]，其余印千分位数字（含 0）。
///
/// 0 必须印出来。留白看起来更像「没有」，读者会把「查过、结果是 0」当成缺失。
pub fn cell_text(value: Option<u64>) -> String {
    match value {
        None => NO_DATA.to_string(),
        Some(n) => fmt_num(n),
    }
}

/// 读屏念的这一格：部门 · 问题类型 · 数量。
///
/// 表格的视觉列头在横向滚动后会被滚出视野，读屏拿不到「这一格是第几列」，
/// 所以每一格自己带全名。缺失与 0 分别念「无数据」「0 条」，不靠破折号。
pub fn cell_aria(row: &str, col: Issue, value: Option<u64>) -> String {
    let count = match value {
        None => "无数据".to_string(),
        Some(n) => format!("{} 条", fmt_num(n)),
    };
    format!("{row} · {}：{count}", col.short())
}

/// 矩阵构造失败的原因。不用字符串：调用方要能区分「列重复」和「行不齐」。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatrixError {
    /// 给了行却没有列，画出来只剩一列部门名。
    NoColumns,
    /// 同一类型出现两列，数字会被拆到两处，两边都少一半。
    DuplicateColumn(Issue),
    /// 第 `row` 行的格子数与列数不符。
    Ragged { row: usize, want: usize, got: usize },
}

/// 部门 × 问题类型的计数表。
///
/// 格子是 `Option<u64>`：`None` 表示这一格没查到，与 0 严格分开（见模块文档）。
/// 字段私有，只能经 [`Matrix::from_cells`] / [`Matrix::from_pairs`] 构造——
/// 外面手拼一个行数不齐的 `Matrix` 不会编译失败，只会在画表时少掉一截。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Matrix {
    rows: Vec<String>,
    cols: Vec<Issue>,
    cells: Vec<Vec<Option<u64>>>,
    dropped_rows: usize,
}

impl Matrix {
    /// 从现成的格子构造。`cells[r][c]` 对应 `rows[r]` × `cols[c]`。
    pub fn from_cells(
        rows: &[String],
        cols: &[Issue],
        cells: Vec<Vec<Option<u64>>>,
    ) -> Result<Self, MatrixError> {
        if cols.is_empty() {
            return Err(MatrixError::NoColumns);
        }
        for (i, c) in cols.iter().enumerate() {
            if cols[..i].contains(c) {
                return Err(MatrixError::DuplicateColumn(*c));
            }
        }
        if cells.len() != rows.len() {
            return Err(MatrixError::Ragged {
                row: cells.len(),
                want: rows.len(),
                got: cells.len(),
            });
        }
        for (i, row) in cells.iter().enumerate() {
            if row.len() != cols.len() {
                return Err(MatrixError::Ragged {
                    row: i,
                    want: cols.len(),
                    got: row.len(),
                });
            }
        }
        Ok(Self {
            rows: rows.to_vec(),
            cols: cols.to_vec(),
            cells,
            dropped_rows: 0,
        })
    }

    /// 从「一条数据集命中一类问题」的流水构造：每条 `(部门, 类型)` 记一次。
    ///
    /// 流水是完整的（每个部门都逐条看过），所以交叉出来的格子**全部有值**，
    /// 计数为 0 的写 `Some(0)` 而不是 `None`。要表达「某格没查到」用
    /// [`Matrix::from_cells`]。
    ///
    /// `row_limit == 0` 不截断；否则只留总量最高的 `row_limit` 个部门，
    /// 其余计数进 [`Matrix::dropped_rows`]——截断必须说出来，不然读者会以为
    /// 榜单就是全部。
    pub fn from_pairs(pairs: &[(&str, Issue)], row_limit: usize) -> Self {
        // 先只数交叉格，行/列总量再由它汇总：两套计数器各自累加，某天改了一处
        // 就会出现「行头总数与那一横排的数字对不上」，而且不报错。
        let mut tally: Vec<((String, Issue), u64)> = Vec::new();
        for (dept, issue) in pairs {
            let key = ((*dept).to_string(), *issue);
            match tally.iter_mut().find(|(k, _)| *k == key) {
                Some((_, n)) => *n += 1,
                None => tally.push((key, 1)),
            }
        }

        let mut row_totals: Vec<(String, u64)> = Vec::new();
        let mut col_totals: Vec<(Issue, u64)> = Vec::new();
        for ((dept, issue), n) in &tally {
            match row_totals.iter_mut().find(|(name, _)| name == dept) {
                Some((_, total)) => *total += n,
                None => row_totals.push((dept.clone(), *n)),
            }
            match col_totals.iter_mut().find(|(i, _)| i == issue) {
                Some((_, total)) => *total += n,
                None => col_totals.push((*issue, *n)),
            }
        }

        // 同量按名字升序：顺序不稳，两批数据之间的列次序会无故互换。
        row_totals.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        col_totals.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));

        let dropped = if row_limit > 0 && row_totals.len() > row_limit {
            row_totals.len() - row_limit
        } else {
            0
        };
        row_totals.truncate(if row_limit == 0 {
            row_totals.len()
        } else {
            row_limit
        });

        let rows: Vec<String> = row_totals.into_iter().map(|(name, _)| name).collect();
        let cols: Vec<Issue> = col_totals.into_iter().map(|(issue, _)| issue).collect();
        let cells = rows
            .iter()
            .map(|dept| {
                cols.iter()
                    .map(|issue| {
                        let key = (dept.clone(), *issue);
                        Some(tally.iter().find(|(k, _)| *k == key).map_or(0, |(_, n)| *n))
                    })
                    .collect()
            })
            .collect();

        Self {
            rows,
            cols,
            cells,
            dropped_rows: dropped,
        }
    }

    /// 部门名，已按总量降序排好。
    pub fn rows(&self) -> &[String] {
        &self.rows
    }

    /// 问题类型，已按总量降序排好。
    pub fn cols(&self) -> &[Issue] {
        &self.cols
    }

    /// 取一格。越界返回 `None`（与「没查到」同值，所以调用方用 `rows()/cols()`
    /// 的长度去循环，不要靠这一格判断边界）。
    pub fn cell(&self, row: usize, col: usize) -> Option<u64> {
        self.cells.get(row)?.get(col).copied().flatten()
    }

    /// 整张表的色阶上界，只数有值的格子。全缺失或全 0 时是 0。
    pub fn max(&self) -> u64 {
        self.cells
            .iter()
            .flatten()
            .filter_map(|v| *v)
            .max()
            .unwrap_or(0)
    }

    /// 这一行有值的格子之和。行头右侧的总数用它，读者才不必自己加一横排。
    pub fn row_total(&self, row: usize) -> u64 {
        self.cells
            .get(row)
            .map(|r| r.iter().filter_map(|v| *v).sum())
            .unwrap_or(0)
    }

    /// 被 `row_limit` 截掉、没进表的部门数。
    pub fn dropped_rows(&self) -> usize {
        self.dropped_rows
    }

    /// 没有任何格子可画。
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty() || self.cols.is_empty()
    }
}

// 同 scale.rs / axis.rs：这些函数现在只由单测驱动，视图接线留给后续任务。
// 编译期引用让 clippy 知道它们不是死代码，又不新增需要登记的 lint 例外。
#[cfg(not(test))]
const _: () = {
    let _ = LEVELS;
    let _ = Issue::ALL;
    let _ = Issue::id;
    let _ = Issue::short;
    let _ = Issue::from_id;
    let _ = Tone::Missing;
    let _ = Tone::class;
    let _ = Tone::level;
    let _ = tone;
    let _ = cell_text;
    let _ = cell_aria;
    let _ = MatrixError::NoColumns;
    let _ = std::mem::size_of::<Matrix>();
    let _ = Matrix::from_cells;
    let _ = Matrix::from_pairs;
    let _ = Matrix::rows;
    let _ = Matrix::cols;
    let _ = Matrix::cell;
    let _ = Matrix::max;
    let _ = Matrix::row_total;
    let _ = Matrix::dropped_rows;
    let _ = Matrix::is_empty;
};

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| (*n).to_string()).collect()
    }

    /// 验收里写死的一条：缺失与 0 必须是两个不同的档，而且文字也不同。
    /// 补 0 的话两张表在页面上长得一模一样，「没查到」就被读成「很干净」。
    #[test]
    fn missing_and_zero_land_in_different_tones() {
        let missing = tone(None, 100);
        let zero = tone(Some(0), 100);
        assert_eq!(missing, Tone::Missing);
        assert_eq!(zero, Tone::Zero);
        assert_ne!(missing, zero);
        assert_ne!(missing.class(), zero.class());
        assert_eq!(cell_text(None), NO_DATA);
        assert_eq!(cell_text(Some(0)), "0");
        assert_ne!(cell_text(None), cell_text(Some(0)));
        assert!(cell_aria("鹿西乡", Issue::EmptyRateHigh, None).contains("无数据"));
        assert!(cell_aria("鹿西乡", Issue::EmptyRateHigh, Some(0)).contains("0 条"));
    }

    /// 档位随值单调不减，且上下界钉死：1 永远最低档，等于上界才是第 5 档。
    #[test]
    fn tone_is_monotone_and_capped() {
        let max = 1000u64;
        let mut last = 0u8;
        for v in [0u64, 1, 199, 200, 201, 400, 600, 800, 999, 1000, 5000] {
            let level = tone(Some(v), max).level().unwrap_or(0);
            assert!(level >= last, "值 {v} 落到了更浅的档（{last} → {level}）");
            last = level;
        }
        assert_eq!(tone(Some(1), max), Tone::L1);
        assert_eq!(tone(Some(max), max), Tone::L5);
        assert_eq!(tone(Some(max), max).level(), Some(LEVELS));
    }

    /// 整张表全是 0 / 全缺失时不能除零，非零值也不能判成缺失。
    #[test]
    fn tone_handles_zero_max_and_overflow() {
        assert_eq!(tone(Some(7), 0), Tone::L1);
        assert_eq!(tone(None, 0), Tone::Missing);
        assert_eq!(tone(Some(u64::MAX), 1), Tone::L5);
        assert_eq!(tone(Some(0), 0), Tone::Zero);
    }

    #[test]
    fn issue_ids_round_trip_and_are_unique() {
        for issue in Issue::ALL {
            assert_eq!(Issue::from_id(issue.id()), Some(issue));
            assert!(!issue.short().is_empty());
            assert!(
                issue.short().chars().count() <= 8,
                "{} 的列头超过 8 字，窄列会折成两行",
                issue.id()
            );
        }
        let mut ids: Vec<&str> = Issue::ALL.iter().map(|i| i.id()).collect();
        ids.sort_unstable();
        let before = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), before, "类型 id 重复");
        assert_eq!(Issue::from_id("no-such-check"), None);
    }

    /// 前端持一份 id 副本，所以拿 core 的登记表对账：写错一个字母不会编译失败，
    /// 只会让那一列永远空着。
    #[test]
    fn every_issue_is_registered_in_core() {
        let registry = include_str!("../../../judge/src/checks.rs");
        for issue in Issue::ALL {
            assert!(
                registry.contains(&format!("id: \"{}\"", issue.id())),
                "热力图列 {} 不在 crates/judge/src/checks.rs 里注册过",
                issue.id()
            );
        }
    }

    #[test]
    fn from_pairs_counts_and_orders_by_total_then_name() {
        let pairs = [
            ("甲", Issue::NoPreview),
            ("甲", Issue::NoPreview),
            ("乙", Issue::SchemaCount),
            ("丙", Issue::NoPreview),
        ];
        let m = Matrix::from_pairs(&pairs, 0);
        assert_eq!(m.rows(), ["甲", "丙", "乙"], "量大的在前，同量按名字");
        assert_eq!(m.cols(), [Issue::NoPreview, Issue::SchemaCount]);
        assert_eq!(m.cell(0, 0), Some(2));
        assert_eq!(m.cell(1, 0), Some(1));
        // 流水是完整的：没命中的交叉格是 0，不是缺失
        assert_eq!(m.cell(1, 1), Some(0));
        assert_eq!(m.max(), 2);
        assert_eq!(m.row_total(0), 2);
        assert_eq!(m.dropped_rows(), 0);
    }

    #[test]
    fn from_pairs_truncates_rows_and_reports_the_rest() {
        let pairs = [
            ("甲", Issue::NoPreview),
            ("乙", Issue::NoPreview),
            ("丙", Issue::NoPreview),
        ];
        let m = Matrix::from_pairs(&pairs, 2);
        assert_eq!(m.rows().len(), 2);
        assert_eq!(m.dropped_rows(), 1, "截掉的数量必须能被页面说出来");
    }

    #[test]
    fn empty_pairs_make_an_empty_matrix() {
        let m = Matrix::from_pairs(&[], 0);
        assert!(m.is_empty());
        assert_eq!(m.max(), 0);
        assert_eq!(m.cell(0, 0), None);
    }

    #[test]
    fn from_cells_keeps_missing_and_ignores_it_for_max() {
        let m = Matrix::from_cells(
            &rows(&["甲", "乙"]),
            &[Issue::NoPreview, Issue::EmptyRateHigh],
            vec![vec![None, Some(9)], vec![Some(0), None]],
        )
        .expect("2×2 应当构得出来");
        assert_eq!(m.cell(0, 0), None);
        assert_eq!(m.cell(0, 1), Some(9));
        assert_eq!(m.max(), 9, "缺失不参与上界");
        assert_eq!(tone(m.cell(0, 0), m.max()), Tone::Missing);
        assert_eq!(tone(m.cell(1, 0), m.max()), Tone::Zero);
        assert_eq!(m.row_total(1), 0);
    }

    #[test]
    fn from_cells_rejects_ragged_and_duplicate_shapes() {
        assert_eq!(
            Matrix::from_cells(&rows(&["甲"]), &[], vec![vec![]]),
            Err(MatrixError::NoColumns)
        );
        assert_eq!(
            Matrix::from_cells(
                &rows(&["甲"]),
                &[Issue::NoPreview, Issue::NoPreview],
                vec![vec![Some(1), Some(2)]],
            ),
            Err(MatrixError::DuplicateColumn(Issue::NoPreview))
        );
        assert_eq!(
            Matrix::from_cells(
                &rows(&["甲", "乙"]),
                &[Issue::NoPreview, Issue::DescTooShort],
                vec![vec![Some(1), Some(2)], vec![Some(3)]],
            ),
            Err(MatrixError::Ragged {
                row: 1,
                want: 2,
                got: 1
            })
        );
        assert_eq!(
            Matrix::from_cells(
                &rows(&["甲", "乙"]),
                &[Issue::NoPreview],
                vec![vec![Some(1)]],
            ),
            Err(MatrixError::Ragged {
                row: 1,
                want: 2,
                got: 1
            }),
            "行名比格子多一行，画出来会有一个部门没有格子"
        );
    }

    // ---- 样式对账：颜色在 heatmap.css，档位类名在这里，两边不许脱节 ----

    const HEATMAP_CSS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/style/charts/heatmap.css");
    const MAIN_CSS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/style/main.css");

    fn read_css() -> String {
        std::fs::read_to_string(HEATMAP_CSS).expect("读取 style/charts/heatmap.css 失败")
    }

    /// 取一个选择器块的内部文本（大括号配对，不靠正则）。只读自己这份文件。
    fn block(css: &str, selector: &str) -> String {
        let start = css
            .find(selector)
            .unwrap_or_else(|| panic!("heatmap.css 缺少选择器 {selector}"));
        let rest = &css[start + selector.len()..];
        let open = rest
            .find('{')
            .unwrap_or_else(|| panic!("选择器 {selector} 后没有左大括号"));
        let body = &rest[open + 1..];
        let mut depth = 1usize;
        for (i, ch) in body.char_indices() {
            match ch {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return body[..i].to_string();
                    }
                }
                _ => {}
            }
        }
        panic!("选择器 {selector} 的块没有闭合");
    }

    fn hex(body: &str, var: &str) -> [u8; 3] {
        let line = body
            .lines()
            .map(str::trim)
            .find_map(|l| l.strip_prefix(&format!("{var}:")))
            .unwrap_or_else(|| panic!("缺少令牌 {var}"));
        let value = line.trim().trim_end_matches(';').trim();
        let hex = value
            .strip_prefix('#')
            .unwrap_or_else(|| panic!("{var} 不是十六进制色值：{value}"));
        assert_eq!(hex.len(), 6, "{var} 必须是 #rrggbb");
        let ch = |a: usize, b: usize| {
            u8::from_str_radix(&hex[a..b], 16).unwrap_or_else(|_| panic!("{var} 色值非法"))
        };
        [ch(0, 2), ch(2, 4), ch(4, 6)]
    }

    fn luminance(rgb: [u8; 3]) -> f64 {
        let lin = |c: u8| {
            let c = f64::from(c) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(rgb[0]) + 0.7152 * lin(rgb[1]) + 0.0722 * lin(rgb[2])
    }

    fn contrast(a: [u8; 3], b: [u8; 3]) -> f64 {
        let (la, lb) = (luminance(a), luminance(b));
        let (hi, lo) = (la.max(lb), la.min(lb));
        (hi + 0.05) / (lo + 0.05)
    }

    /// 验收点：明暗两主题、含 0 档在内，每一格的字都要过 AA（4.5:1）。
    /// 色阶是「浅底配深字、深底配白字」的梯子，任何一档墨色配反了都读不出来。
    #[test]
    fn every_level_meets_wcag_aa_in_both_themes() {
        let css = read_css();
        let light = block(&css, ":root");
        let dark = block(&css, "html[data-theme=\"dark\"]");
        for (theme, body) in [("浅色", &light), ("深色", &dark)] {
            for level in 0..=LEVELS {
                let bg = hex(body, &format!("--heat-{level}"));
                let ink = hex(body, &format!("--heat-{level}-ink"));
                let ratio = contrast(bg, ink);
                assert!(
                    ratio >= 4.5,
                    "{theme}第 {level} 档对比度 {ratio:.2} < 4.5，数字读不清"
                );
            }
            let missing = contrast(hex(body, "--heat-0"), hex(body, "--heat-missing-ink"));
            assert!(
                missing >= 4.5,
                "{theme}缺失格破折号对比度 {missing:.2} < 4.5"
            );
        }
    }

    #[test]
    fn system_dark_ramp_matches_the_manual_one() {
        let css = read_css();
        let media = block(&css, "@media (prefers-color-scheme: dark)");
        let system = block(&media, "html:not([data-theme=\"light\"])");
        let manual = block(&css, "html[data-theme=\"dark\"]");
        for level in 0..=LEVELS {
            assert_eq!(
                hex(&system, &format!("--heat-{level}")),
                hex(&manual, &format!("--heat-{level}")),
                "第 {level} 档在系统深色与手动深色之间漂移了"
            );
        }
    }

    /// 函数给出七个类名，CSS 就得有七个规则；少一个的格子会退回默认实底，
    /// 在图上表现为「有几格没上色」，而且不报错。
    #[test]
    fn every_tone_class_has_a_rule() {
        let css = read_css();
        for tone in [
            Tone::Missing,
            Tone::Zero,
            Tone::L1,
            Tone::L2,
            Tone::L3,
            Tone::L4,
            Tone::L5,
        ] {
            assert!(
                css.contains(&format!(".{}", tone.class())),
                "heatmap.css 缺少 .{}",
                tone.class()
            );
        }
    }

    /// 缺失不能借 0 档的样式：两者共用一条规则，底纹一删就混成同一件事。
    #[test]
    fn missing_has_its_own_hatch() {
        let css = read_css();
        let missing = block(&css, ".heatmap__cell--missing");
        assert!(missing.contains("background-image"));
        assert!(missing.contains("dashed"), "缺失格还需要虚线边，不只靠底纹");
    }

    #[test]
    fn stylesheet_is_imported() {
        let main = std::fs::read_to_string(MAIN_CSS).expect("读取 style/main.css 失败");
        assert!(
            main.contains("./charts/heatmap.css"),
            "heatmap.css 没接进 main.css，样式写了也没人用"
        );
    }
}
