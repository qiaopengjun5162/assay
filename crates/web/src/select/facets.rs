//! 分面筛选：同维度取或、跨维度取与，计数随其他维度联动。
//!
//! 归 W031 所有。
//!
//! **为什么需要它**：原来只有「一个部门下拉 + 三个复选框」——部门只能单选，
//! 三个复选框是**且**的关系。要回答「哪几个部门里各有几条停更、几条字段对不上」，
//! 只能来回改下拉、把数字抄下来自己相加。
//!
//! 这里的语义只有两条，都是行业里默认的那套：
//!
//! 1. **同一维度内多选是「或」**：勾了 A、B 两个部门，就是 A 或 B 的行。
//! 2. **跨维度是「且」**：部门是 A **且** 有停更。
//!
//! 计数则**不看自己这一维**：勾上「停更」之后，部门列表里每个数字是「这个部门
//! 有几条停更」，而不是「这个部门有几条停更、并且它同时在已选部门里」。后者会让
//! 没被选中的部门一律显示 0——读者会以为「别的部门没有停更数据」，实际上只是被
//! 自己的选择筛掉了。这是分面计数最容易写错的一处，下面的测试钉着它。
//!
//! 计数为 0 的选项**照样显示、但禁用**：直接不显示，「这个条件下没有数据」就变成
//! 「这个条件不存在」，读者会以为自己记错了筛选项。唯一的例外是**已经选中的**：
//! 它的计数降到 0 时必须还能点掉——否则筛出 0 行之后就没有出口了，只能手动改地址栏。
//!
//! 判定一律读 core 导出时算好的字段（`Row.stopped` / `Row.schema_kind` 等），不在这里
//! 重新比阈值：前端再写一遍阈值就是第二把尺子（不变量 10，`check-thresholds` 只
//! 能比对数字，比不了「判定顺序」）。

use std::collections::BTreeSet;

use crate::model::Row;
use crate::state::url::{decode, query_flag, query_value, urlencoding};

/// 一类可以勾的问题。
///
/// 文案与判定都在这里：视图只负责渲染，不再各自写一遍中文——两份文案不会编译失败，
/// 只会某天一处改了、另一处还写着旧说法。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Problem {
    /// 平台自己标的停更（`updateCycle` 是 -1 / 999 / 不更新）。
    Stopped,
    /// 样例空值率高于 30%。
    EmptyHigh,
    /// 至少一列整列是空的。
    AllEmpty,
    /// 声明列数或字段集合与实际不符。
    SchemaMismatch,
}

impl Problem {
    /// 全部问题类型，顺序就是界面上的顺序。
    ///
    /// 不按命中数重排：勾一下筛选整组选项就换位置，读者点第二个的时候会点错。
    pub const ALL: [Problem; 4] = [
        Problem::Stopped,
        Problem::EmptyHigh,
        Problem::AllEmpty,
        Problem::SchemaMismatch,
    ];

    /// 地址栏里的短码。`st` / `em` / `mm` 沿用老的单选键，旧链接照样认。
    pub fn code(self) -> &'static str {
        match self {
            Problem::Stopped => "st",
            Problem::EmptyHigh => "em",
            Problem::AllEmpty => "ae",
            Problem::SchemaMismatch => "mm",
        }
    }

    /// 短码 → 问题类型。认不出来的码返回 `None`：地址栏是手改得动的，
    /// 未知值该被忽略，而不是让整个筛选失效或 panic。
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.code() == code)
    }

    /// 界面上的名字。
    pub fn label(self) -> &'static str {
        match self {
            Problem::Stopped => "停更",
            Problem::EmptyHigh => "空值 > 30%",
            Problem::AllEmpty => "整列为空",
            Problem::SchemaMismatch => "字段对不上",
        }
    }

    /// 悬停说明：告诉读者这一条读的是哪个字段，省得自己猜口径。
    pub fn hint(self) -> &'static str {
        match self {
            Problem::Stopped => "平台自己标的停更（周期写成 -1 / 999 / 不更新）",
            Problem::EmptyHigh => "样例里空值占比高于 30%",
            Problem::AllEmpty => "至少有一列整列都是空的",
            Problem::SchemaMismatch => "声明的列数或字段集合与样例对不上",
        }
    }

    /// 这条数据有没有这个问题。**只读 core 导出的派生字段**。
    pub fn hits(self, r: &Row) -> bool {
        match self {
            Problem::Stopped => r.stopped,
            // 阈值来自 `constants::EMPTY_RATE_HIGH`，与 core 的 `EMPTY_RATE_HIGH`
            // 由 `check-thresholds` 逐字比对——这里不许再写字面量。
            Problem::EmptyHigh => r.empty_rate > crate::constants::EMPTY_RATE_HIGH,
            Problem::AllEmpty => r.all_empty_cols > 0,
            // `schema_kind` 的取值只有五种（一致 / 列数不一致 / 字段集合不一致 /
            // 前缀命名差异 / 无样例），含「不一致」的正是两种真不一致：
            // `NamingOnly` 是部门前缀的命名习惯，不算问题，别把它算进来。
            Problem::SchemaMismatch => r.schema_kind.contains("不一致"),
        }
    }
}

/// 当前选中的筛选项。
///
/// 只有筛选，不含排序与页码：排序是读者自己的偏好，清筛选时不该被一起清掉
/// （`board.rs` 的「清除筛选」按钮注释里写着同一条）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Selection {
    depts: BTreeSet<String>,
    problems: BTreeSet<Problem>,
}

impl Selection {
    /// 选中的部门（按名字排序）。视图渲染「已选几个」用它。
    pub fn depts(&self) -> impl Iterator<Item = &str> {
        self.depts.iter().map(String::as_str)
    }

    /// 选中的问题类型。
    pub fn problems(&self) -> impl Iterator<Item = Problem> + '_ {
        self.problems.iter().copied()
    }

    /// 一个都没勾。
    pub fn is_empty(&self) -> bool {
        self.depts.is_empty() && self.problems.is_empty()
    }

    /// 部门这一维是否通过。空选 = 不筛（浏览全部），与「选了但没有命中」是两件事。
    fn admits_depts(&self, r: &Row) -> bool {
        self.depts.is_empty() || self.depts.contains(&r.dept)
    }

    /// 问题这一维是否通过。**勾了几个就是其中任一个成立**——同维度取或。
    ///
    /// 不取「同时有这几个问题」：勾「停更」+「字段对不上」的人想看的是
    /// 「有问题的都列出来」，而不是交集（交集往往只剩几条，看着像筛选坏了）。
    fn admits_problems(&self, r: &Row) -> bool {
        self.problems.is_empty() || self.problems.iter().any(|p| p.hits(r))
    }

    /// 这一行是否通过全部维度。
    pub fn admits(&self, r: &Row) -> bool {
        self.admits_depts(r) && self.admits_problems(r)
    }

    /// 筛完还剩几行。与「目录一共几行」是两个必答的数：
    /// 只报命中数，读者不知道筛掉了多少；只报总数，读者以为筛选没生效。
    ///
    /// 只给单测用：视图的命中数从 `filtered()` 直接取长度——那里顺带排过序，
    /// 再调一次 `count` 等于把同一批行数两遍。留这个函数是为了让单测能直接断言
    /// 「筛出几条」，而不必为了数一下就把排序也拖进来。
    #[cfg(test)]
    pub fn count(&self, rows: &[Row]) -> usize {
        rows.iter().filter(|r| self.admits(r)).count()
    }

    /// 勾选/取消一个部门。
    pub fn toggle_dept(&mut self, dept: &str) {
        if !self.depts.remove(dept) {
            self.depts.insert(dept.to_string());
        }
    }

    /// 勾选/取消一个问题类型。
    pub fn toggle_problem(&mut self, p: Problem) {
        if !self.problems.remove(&p) {
            self.problems.insert(p);
        }
    }

    /// 清空筛选（排序不在里面，不动它）。
    pub fn clear(&mut self) {
        self.depts.clear();
        self.problems.clear();
    }

    /// 整个换掉部门这一维（地址栏写了部门、但没写问题时用）。
    ///
    /// 两个维度分开覆盖，是因为「跳到某部门」这类链接（详情页的部门标签）
    /// 只想换部门：一并清掉读者刚勾的问题类型，就变成「我只是想看看这个部门，
    /// 结果筛选全没了」。
    pub fn adopt_depts(&mut self, other: &Selection) {
        self.depts = other.depts.clone();
    }

    /// 整个换掉问题这一维（地址栏写了问题、但没写部门时用）。
    pub fn adopt_problems(&mut self, other: &Selection) {
        self.problems = other.problems.clone();
    }

    /// 从一段 query 解析。**纯函数**，native 可测。
    ///
    /// 新键是 `fdp`（部门，逗号分隔）与 `fpr`（问题码，逗号分隔）。同时兼容
    /// 老的单选键 `dept` 与开关 `st` / `em` / `mm`：详情页的部门标签至今还在
    /// 生成 `#/?dept=…`，那些链接和已经发出去的评审材料不该在升级后突然失效。
    pub fn parse(query: &str) -> Self {
        let mut sel = Selection::default();
        if let Some(v) = query_value(query, "fdp") {
            for raw in v.split(',') {
                let d = decode(raw);
                if !d.is_empty() {
                    sel.depts.insert(d);
                }
            }
        }
        if let Some(v) = query_value(query, "fpr") {
            for raw in v.split(',') {
                if let Some(p) = Problem::from_code(raw) {
                    sel.problems.insert(p);
                }
            }
        }
        // 老链接：单选部门 + 三个开关。`ae`（整列为空）在老界面里没有对应复选框，
        // 所以这里只映射当时真的能选出来的三项。
        if let Some(d) = query_value(query, "dept").filter(|d| !d.is_empty()) {
            sel.depts.insert(d);
        }
        for (key, p) in [
            ("st", Problem::Stopped),
            ("em", Problem::EmptyHigh),
            ("mm", Problem::SchemaMismatch),
        ] {
            if query_flag(query, key) {
                sel.problems.insert(p);
            }
        }
        sel
    }

    /// 写回地址栏的键值对；`None` 是删键。
    ///
    /// 老键一并写成 `None`：升级后地址栏里不该同时留着 `dept=x` 和 `fdp=%E2…` 两套。
    /// 留着的话，读者手删新键会掉回老键，看起来像「筛选清不掉」。
    pub fn pairs(&self) -> Vec<(&'static str, Option<String>)> {
        vec![
            ("fdp", self.depts_key()),
            ("fpr", self.problems_key()),
            ("dept", None),
            ("st", None),
            ("em", None),
            ("mm", None),
        ]
    }

    /// 部门键。每一项**先各自编码再拼接**，逗号才是安全的分隔符：
    /// 部门名本身可能带逗号（`A,B`），不先编码的话拼起来就分不出是三个还是一个。
    /// 整串交给 `merge_query` 再编码一次，读回时先解一层、再逐项解一层，正好还原。
    fn depts_key(&self) -> Option<String> {
        if self.depts.is_empty() {
            return None;
        }
        Some(
            self.depts
                .iter()
                .map(|d| urlencoding(d))
                .collect::<Vec<_>>()
                .join(","),
        )
    }

    fn problems_key(&self) -> Option<String> {
        if self.problems.is_empty() {
            return None;
        }
        Some(
            self.problems
                .iter()
                .map(|p| p.code())
                .collect::<Vec<_>>()
                .join(","),
        )
    }
}

/// 一个可勾的选项：名字、是否已选、按**其他维度**算出的命中数、能不能点。
///
/// 名字是 `String` 而不是借用 `Row.dept`：调用方（`board.rs`）的行集合来自
/// `Memo::get()`，那是个临时的克隆，借它比多分配几十个小字符串更难维护。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facet {
    pub label: String,
    pub picked: bool,
    pub count: usize,
    /// `count > 0` 或已选中。已选中的必须能点掉——否则筛出 0 行就出不来了。
    pub enabled: bool,
    /// 问题维度的选项带上枚举本身，视图不必拿中文名反查（反查迟早对不上）。
    /// 部门维度的选项是 `None`。
    pub problem: Option<Problem>,
}

/// 部门这一维的选项。顺序**按名字**，不按命中数。
///
/// 动态重排看着机灵，实际是分面 UI 的经典坑：读者勾完第一个，整列换位置，
/// 第二个就点到隔壁去了。名字序至少每次都是一样的。
///
/// `candidates` 决定**有哪些部门**（全量）；`kept` 决定**每个部门几条**
/// （已经过关键词与其他维度）。两个集合必须分开传：拿 `kept` 同时当候选，
/// 搜一个词之后就只剩命中行所属的那一个部门了——读者想在结果里按部门细分，
/// 却发现别的部门根本不在列表里，分面也就等于没了。
pub fn dept_facets(candidates: &[Row], kept: &[Row], sel: &Selection) -> Vec<Facet> {
    let mut names: Vec<&str> = candidates
        .iter()
        .map(|r| r.dept.as_str())
        .filter(|d| !d.is_empty())
        .collect();
    names.sort_unstable();
    names.dedup();
    names
        .into_iter()
        .map(|name| {
            // 计数不看本维度：否则勾了 A 之后 B 的计数恒为 0。
            let count = kept
                .iter()
                .filter(|r| r.dept == name && sel.admits_problems(r))
                .count();
            let picked = sel.depts.contains(name);
            Facet {
                label: name.to_string(),
                picked,
                count,
                enabled: count > 0 || picked,
                problem: None,
            }
        })
        .collect()
}

/// 问题这一维的选项。顺序固定（`Problem::ALL`）。
///
/// 四项永远全在列表里（不随命中清空），`kept` 只决定数字——
/// 「这类问题在结果里一条都没有」与「没有这类问题」是两件事。
pub fn problem_facets(kept: &[Row], sel: &Selection) -> Vec<Facet> {
    Problem::ALL
        .into_iter()
        .map(|p| {
            // 同上：计数只看别的维度（这里是部门与关键词），不看问题本身的选择。
            let count = kept
                .iter()
                .filter(|r| sel.admits_depts(r) && p.hits(r))
                .count();
            let picked = sel.problems.contains(&p);
            Facet {
                label: p.label().to_string(),
                picked,
                count,
                enabled: count > 0 || picked,
                problem: Some(p),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 只关心与筛选有关的字段，其余走默认值。
    fn row(dept: &str, stopped: bool, empty_rate: f64, all_empty: usize, kind: &str) -> Row {
        Row {
            dept: dept.into(),
            stopped,
            empty_rate,
            all_empty_cols: all_empty,
            schema_kind: kind.into(),
            ..Default::default()
        }
    }

    fn pick(facets: &[Facet], label: &str) -> (usize, bool, bool) {
        let f = facets
            .iter()
            .find(|f| f.label == label)
            .unwrap_or_else(|| panic!("没有 {label} 这个选项"));
        (f.count, f.picked, f.enabled)
    }

    #[test]
    fn same_dimension_is_or() {
        // 勾 A、B 两个部门 = A 或 B 的行，C 不算。
        let rows = vec![
            row("A", false, 0.0, 0, "一致"),
            row("B", false, 0.0, 0, "一致"),
            row("C", false, 0.0, 0, "一致"),
        ];
        let mut sel = Selection::default();
        sel.toggle_dept("A");
        sel.toggle_dept("B");
        assert_eq!(sel.count(&rows), 2, "同维度多选是或，不是第一个说了算");
        assert!(sel.admits(&rows[0]) && sel.admits(&rows[1]));
        assert!(!sel.admits(&rows[2]));
    }

    #[test]
    fn across_dimensions_is_and() {
        // 部门 A 且 停更：A 的两条里只有一条停更。
        let rows = vec![
            row("A", true, 0.0, 0, "一致"),
            row("A", false, 0.0, 0, "一致"),
            row("B", true, 0.0, 0, "一致"),
        ];
        let mut sel = Selection::default();
        sel.toggle_dept("A");
        sel.toggle_problem(Problem::Stopped);
        assert_eq!(sel.count(&rows), 1);
    }

    #[test]
    fn a_problem_inside_its_own_dimension_is_or() {
        // 勾「停更」和「整列为空」= 有停更 **或** 有整列空——不是要求两条都占。
        let rows = vec![
            row("A", true, 0.0, 0, "一致"),
            row("A", false, 0.0, 2, "一致"),
            row("A", false, 0.0, 0, "一致"),
        ];
        let mut sel = Selection::default();
        sel.toggle_problem(Problem::Stopped);
        sel.toggle_problem(Problem::AllEmpty);
        assert_eq!(sel.count(&rows), 2);
    }

    #[test]
    fn dept_counts_ignore_the_dept_selection_but_follow_the_problems() {
        // 这是分面计数的核心断言：勾了 A（部门维）+ 停更（问题维）之后，
        // B 的数字仍然是「B 有几条停更」，而不是 0。
        // 写成 0 的那种实现，读者会以为「B 部门没有停更数据」。
        let rows = vec![
            row("A", true, 0.0, 0, "一致"),
            row("A", false, 0.0, 0, "一致"),
            row("B", true, 0.0, 0, "一致"),
            row("B", true, 0.0, 0, "一致"),
            row("B", false, 0.0, 0, "一致"),
        ];
        let mut sel = Selection::default();
        sel.toggle_dept("A");
        sel.toggle_problem(Problem::Stopped);
        let f = dept_facets(&rows, &rows, &sel);
        assert_eq!(pick(&f, "A"), (1, true, true), "A：停更 1 条，已选中");
        assert_eq!(
            pick(&f, "B"),
            (2, false, true),
            "B：停更 2 条，未选中但可点"
        );
    }

    #[test]
    fn problem_counts_ignore_the_problem_selection_but_follow_the_dept() {
        let rows = vec![
            row("A", true, 0.0, 2, "列数不一致"),
            row("A", false, 0.9, 0, "一致"),
            row("B", true, 0.0, 0, "一致"),
        ];
        let mut sel = Selection::default();
        sel.toggle_dept("A");
        sel.toggle_problem(Problem::Stopped);
        let f = problem_facets(&rows, &sel);
        // 只看 A 的两条：停更 1、空值高 1、整列空 1、字段对不上 1。
        assert_eq!(pick(&f, "停更"), (1, true, true));
        assert_eq!(pick(&f, "空值 > 30%"), (1, false, true));
        assert_eq!(pick(&f, "整列为空"), (1, false, true));
        assert_eq!(pick(&f, "字段对不上"), (1, false, true));
    }

    #[test]
    fn searching_narrows_the_counts_but_not_the_candidate_list() {
        // 关键词只影响数字，不影响候选项：搜一个词之后，没命中的部门仍要列在
        // 分面里、数字为 0、不可点。拿“搜到的行”同时当候选集的话，这里会
        // 只剩 A——读者想在结果里换一个部门看，却发现列表里没有别的部门。
        let rows = vec![
            row("A", true, 0.0, 0, "一致"),
            row("A", true, 0.0, 0, "一致"),
            row("B", true, 0.0, 0, "一致"),
        ];
        let kept: Vec<Row> = rows.iter().filter(|r| r.dept == "A").cloned().collect();
        let f = dept_facets(&rows, &kept, &Selection::default());
        assert_eq!(f.len(), 2, "B 没命中也要在列表里");
        assert_eq!(pick(&f, "A"), (2, false, true));
        assert_eq!(pick(&f, "B"), (0, false, false), "0 计数仍显示但禁用");
    }

    #[test]
    fn a_zero_count_option_stays_visible_but_disabled() {
        let rows = vec![
            row("A", false, 0.0, 0, "一致"),
            row("B", true, 0.0, 0, "一致"),
        ];
        let mut sel = Selection::default();
        sel.toggle_problem(Problem::Stopped);
        let f = dept_facets(&rows, &rows, &sel);
        assert_eq!(f.len(), 2, "计数为 0 的部门也要列出来，不能凭空消失");
        assert_eq!(pick(&f, "A"), (0, false, false), "0 且未选中 → 禁用");
        assert_eq!(pick(&f, "B"), (1, false, true));
    }

    #[test]
    fn a_picked_option_with_zero_count_can_still_be_clicked() {
        // 筛出 0 行之后必须还有出口：已选中的那一项即使计数掉了也保持可点。
        // 把它一起禁用的话，页面就成了死局——只能去手改地址栏。
        let rows = vec![row("A", true, 0.0, 0, "一致")];
        let mut sel = Selection::default();
        sel.toggle_dept("A");
        sel.toggle_problem(Problem::AllEmpty);
        assert_eq!(sel.count(&rows), 0, "先确认真的筛空了");
        let d = dept_facets(&rows, &rows, &sel);
        assert_eq!(
            pick(&d, "A"),
            (0, true, true),
            "已选中的 0 计数必须还能取消"
        );
        let p = problem_facets(&rows, &sel);
        assert_eq!(pick(&p, "整列为空"), (0, true, true));
    }

    #[test]
    fn the_filtered_count_and_the_total_are_two_numbers() {
        // 「筛出 2 条（目录共 5 条）」里的两个数各自独立可断言。
        let rows = vec![
            row("A", true, 0.0, 0, "一致"),
            row("A", false, 0.0, 0, "一致"),
            row("A", true, 0.0, 0, "一致"),
            row("B", false, 0.0, 0, "一致"),
            row("B", false, 0.0, 0, "一致"),
        ];
        let mut sel = Selection::default();
        sel.toggle_dept("A");
        assert_eq!(sel.count(&rows), 3);
        assert_eq!(rows.len(), 5);
    }

    #[test]
    fn every_problem_reads_the_derived_fields() {
        let clean = row("A", false, 0.1, 0, "一致");
        assert!(
            !Problem::ALL.iter().any(|p| p.hits(&clean)),
            "干净的一条不该命中任何问题"
        );
        assert!(Problem::Stopped.hits(&row("A", true, 0.0, 0, "一致")));
        // 恰好 30% 不算「高于 30%」：判定是严格大于，和 core 一致。
        assert!(!Problem::EmptyHigh.hits(&row("A", false, 0.3, 0, "一致")));
        assert!(Problem::EmptyHigh.hits(&row("A", false, 0.31, 0, "一致")));
        assert!(Problem::AllEmpty.hits(&row("A", false, 0.0, 1, "一致")));
        assert!(Problem::SchemaMismatch.hits(&row("A", false, 0.0, 0, "列数不一致")));
        assert!(Problem::SchemaMismatch.hits(&row("A", false, 0.0, 0, "字段集合不一致")));
        // 前缀命名差异是部门命名习惯，不是问题——把它算进来会凭空多出一批「对不上」。
        assert!(!Problem::SchemaMismatch.hits(&row("A", false, 0.0, 0, "前缀命名差异")));
        assert!(!Problem::SchemaMismatch.hits(&row("A", false, 0.0, 0, "无样例")));
    }

    #[test]
    fn a_selection_survives_the_url_round_trip() {
        // 部门名里带空格、斜杠、逗号，都得原样回来。逗号最危险：它是分隔符。
        let mut sel = Selection::default();
        sel.toggle_dept("省政府机构/省民政厅");
        sel.toggle_dept("A,B");
        sel.toggle_dept("市 统计局");
        sel.toggle_problem(Problem::Stopped);
        sel.toggle_problem(Problem::AllEmpty);

        let query = sel
            .pairs()
            .into_iter()
            .filter_map(|(k, v)| v.map(|v| format!("{k}={}", urlencoding(&v))))
            .collect::<Vec<_>>()
            .join("&");
        let back = Selection::parse(&query);
        assert_eq!(back, sel, "写进去再读回来必须一模一样：{query}");
    }

    #[test]
    fn unknown_keys_and_codes_are_ignored_not_fatal() {
        let sel = Selection::parse("fdp=%E7%94%B2&fpr=st,zz&nonsense=1");
        assert_eq!(sel.depts().collect::<Vec<_>>(), ["甲"]);
        assert_eq!(sel.problems().collect::<Vec<_>>(), [Problem::Stopped]);
        // 全都不认识 → 空选择，等于「不筛」，页面照常出全部行。
        assert!(Selection::parse("fpr=zz&fdp=&x=y").is_empty());
    }

    #[test]
    fn legacy_links_still_work_and_get_rewritten() {
        // 详情页的部门标签和发出去的评审材料还是老键，必须认。
        let sel = Selection::parse("dept=%E5%AE%81%E6%B3%A2&st=1&mm=1&p=3");
        assert_eq!(sel.depts().collect::<Vec<_>>(), ["宁波"]);
        assert_eq!(
            sel.problems().collect::<Vec<_>>(),
            [Problem::Stopped, Problem::SchemaMismatch]
        );
        // 认完之后写回去：新键有值，老键写成 None（删掉）。
        let pairs = sel.pairs();
        let get = |k: &str| {
            pairs
                .iter()
                .find(|(pk, _)| *pk == k)
                .unwrap_or_else(|| panic!("缺键 {k}"))
                .1
                .clone()
        };
        assert!(get("fdp").is_some() && get("fpr").is_some());
        for old in ["dept", "st", "em", "mm"] {
            assert_eq!(get(old), None, "老键 {old} 必须被删掉，不能两套并存");
        }
    }

    #[test]
    fn clearing_removes_both_keys() {
        let mut sel = Selection::default();
        sel.toggle_dept("A");
        sel.toggle_problem(Problem::Stopped);
        sel.clear();
        assert!(sel.is_empty());
        let pairs = sel.pairs();
        assert!(pairs.iter().all(|(_, v)| v.is_none()), "清空后一个键都不写");
    }

    #[test]
    fn toggling_twice_returns_to_the_start() {
        let mut sel = Selection::default();
        sel.toggle_dept("A");
        sel.toggle_problem(Problem::AllEmpty);
        sel.toggle_dept("A");
        sel.toggle_problem(Problem::AllEmpty);
        assert!(sel.is_empty(), "同一个选项点两下必须回到未选");
    }
}
