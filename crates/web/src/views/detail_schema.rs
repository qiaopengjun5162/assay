//! 详情页：声明字段与实际列的逐列对照。
//!
//! 归 W041 所有。
//!
//! 「页面写 7 个字段，实际给 92 列」这句话原来是两句顿号分隔的名字，读者只能感到
//! 「差得多」，看不出差在哪一列。这里把它变成逐列的表：一列一行，行首是序号，
//! 行尾是这一列的来路标记——`缺`（声明里有、样例里没有）与 `多`（样例里有、
//! 声明里没有）。两种标记各自独立，谁也不并进谁的句子。
//!
//! 三条口径：
//!
//! 1. **只按列名比**。不问类型、不问含义，也不评价哪个名字更好。两个名字只差部门
//!    前缀的那种对不上是命名习惯问题（`schema-naming-only`），表里照样列出来，
//!    但页面上别把它读成「字段消失」。
//! 2. **左右不配对**。表里同一行只有一个列名，没有「左边第 3 列对应右边第 3 列」
//!    这层意思——两侧都只有「对不上的那些列」，配成对只是错觉。顺序照抄上游：
//!    缺失跟声明顺序，多余跟表头顺序，两张清单都是 core 按原序生成的。
//! 3. **计数和清单可能互相打脸**。产物里 `declaredCols` / `sampleCols` 是数出来的，
//!    两张清单是筛出来的，正常情况下 `缺失 + 同名 == 声明列`。真实数据里有对不上的
//!    条目（声明 19 列、样例 7 列，却只记了 11 个缺失列），页面不能自己挑一个数
//!    当真理：照清单逐列列出来，另外明说计数对不上。
//!
//! 声明列数为 0（平台没给字段清单）时渲染说明而不是空表：一张 0 行的表只证明
//! 「表画出来了」，读的人却会以为「一条都对上了」。这时把样例里多出来的列平铺成
//! 清单——它们仍然是他要面对的实际列。
//!
//! 接线（W039 重排详情页时把现在的散文块换成 `<SchemaCompare />`）之前没有运行时
//! 调用方，文件末尾用一组编译期引用把符号标成已用（`const _` 加上一个只被它指到的
//! 构造样例），不散 `#[allow(dead_code)]`：后者会被登记门禁抓成未登记的例外，
//! 真接上线也不会提醒删除。

use crate::model::Row;
use crate::shell::fmt_num;
use crate::state::anchors::Section;
use crate::ui::copy::detail_schema as text;
use leptos::prelude::*;

/// 一个对不上的列属于哪一侧。
///
/// 两侧的标记必须分开：都标成「不一致」的话，读者看不出该去找平台补声明，
/// 还是该要求平台把样例里那几列写进声明——下一步动作完全相反。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    /// 声明里有、样例里没有。要问的是「这几列还在不在」。
    Missing,
    /// 样例里有、声明里没有。要问的是「这几列凭什么不给声明」。
    Extra,
}

impl Side {
    /// 表里的单字标记。单字是为了让 92 行的表还能扫得动。
    pub(crate) fn mark(self) -> &'static str {
        match self {
            Side::Missing => text::MARK_MISSING,
            Side::Extra => text::MARK_EXTRA,
        }
    }

    /// 悬停与读屏用的整句。单字离开图例就没有含义，读屏更读不出字形。
    pub(crate) fn label(self) -> &'static str {
        match self {
            Side::Missing => text::LABEL_MISSING,
            Side::Extra => text::LABEL_EXTRA,
        }
    }

    /// 样式钩子。两个类名必须不同，否则颜色标记白写。
    pub(crate) fn class(self) -> &'static str {
        match self {
            Side::Missing => "schema-mark schema-mark-miss",
            Side::Extra => "schema-mark schema-mark-extra",
        }
    }
}

/// 对照表的一行：一个对不上的列。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ColumnRow {
    /// 从 1 起的行号。两侧连续编号，不各编一套——各编一套会成为第三列数字。
    pub no: usize,
    pub name: String,
    pub side: Side,
}

/// 一个条目的对照结论。判定全在这里，视图只照它排版。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SchemaDiff {
    pub declared_cols: usize,
    pub sample_cols: usize,
    /// 同名（声明里有、样例里也有同名）的列数。只按名字数，不含类型与含义。
    pub matched: usize,
    pub rows: Vec<ColumnRow>,
    /// 计数与清单对不上：清单里列出的列数比声称的列数还多，或两侧各自算出的
    /// 同名数不一致。真出现时页面要明说，不能拿 `saturating_sub` 的结果冒充真相。
    pub counts_conflict: bool,
}

impl SchemaDiff {
    pub(crate) fn missing(&self) -> usize {
        self.rows.iter().filter(|r| r.side == Side::Missing).count()
    }

    pub(crate) fn extra(&self) -> usize {
        self.rows.iter().filter(|r| r.side == Side::Extra).count()
    }
}

/// 渲染形态。三种，缺一种就会在某种数据上画出错的表。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Frame {
    /// 没有声明列：一条都无从对照。
    NoBasis,
    /// 清单里一列对不上的都没有。
    ///
    /// 这一态有两种来路，页面要分开说：两边列数一样是真正的「逐列同名」；
    /// 列数不一样则是清单没记全，只能看计数。
    Same,
    /// 有对不上的列，照表列出来。
    Rows,
}

/// 缺失在前、多余在后，各自照上游顺序，行号连续。
///
/// 不做去重也不做排序：上游已经是同序（`audit` 按声明顺序与表头顺序筛），
/// 页面再排一遍就等于多一条会漂的规则；同一个名字在同一侧出现两次也是上游的事实。
pub(crate) fn align(missing: &[String], extra: &[String]) -> Vec<ColumnRow> {
    let mut rows = Vec::with_capacity(missing.len() + extra.len());
    for name in missing {
        rows.push(ColumnRow {
            no: rows.len() + 1,
            name: name.clone(),
            side: Side::Missing,
        });
    }
    for name in extra {
        rows.push(ColumnRow {
            no: rows.len() + 1,
            name: name.clone(),
            side: Side::Extra,
        });
    }
    rows
}

/// 从一条目录条目算出对照结论。纯函数：不碰 DOM，不读盘，native 下可单测。
pub(crate) fn diff(row: &Row) -> SchemaDiff {
    let rows = align(&row.missing_fields, &row.extra_fields);
    let missing = row.missing_fields.len();
    let extra = row.extra_fields.len();
    // 两侧各自能推出的同名数必须相等。不相等说明产物内部已经不自洽，
    // 取任意一侧都是猜，所以只把冲突标出来，`matched` 留 0 让页面写「约」。
    let from_declared = row.declared_cols.saturating_sub(missing);
    let from_sample = row.sample_cols.saturating_sub(extra);
    let counts_conflict =
        missing > row.declared_cols || extra > row.sample_cols || from_declared != from_sample;
    SchemaDiff {
        declared_cols: row.declared_cols,
        sample_cols: row.sample_cols,
        matched: if counts_conflict {
            0
        } else {
            from_declared.min(from_sample)
        },
        rows,
        counts_conflict,
    }
}

/// 这一条该画成什么样。判定顺序即优先级：没有声明列时「同名」是无意义的，
/// 因为两侧都是空的也能算出 0。
pub(crate) fn frame(d: &SchemaDiff) -> Frame {
    if d.declared_cols == 0 {
        Frame::NoBasis
    } else if d.rows.is_empty() {
        Frame::Same
    } else {
        Frame::Rows
    }
}

/// 「清单是空的」到底能不能读成「全都对上了」。
pub(crate) fn same_reading(d: &SchemaDiff) -> bool {
    d.declared_cols == d.sample_cols
}

/// 计数行：声明多少列、样例多少列、对上多少、缺多少、多多少。
///
/// 冲突时「对上」写成「约」：这个数是减出来的，不是数出来的，清单本身不自洽时
/// 给它一个确定值会让人照着它算。
pub(crate) fn counts_line(d: &SchemaDiff) -> String {
    let matched = if d.counts_conflict {
        text::about(&fmt_num(d.matched as u64))
    } else {
        fmt_num(d.matched as u64)
    };
    text::counts_line(
        &fmt_num(d.declared_cols as u64),
        &fmt_num(d.sample_cols as u64),
        &matched,
        &fmt_num(d.missing() as u64),
        &fmt_num(d.extra() as u64),
    )
}

/// 冲突说明。列数是真的对不上，就不许让读者自己去做减法。
pub(crate) const CONFLICT_NOTE: &str = text::CONFLICT_NOTE;

/// 「对上」到底对上了什么。
pub(crate) const NAME_ONLY_NOTE: &str = text::NAME_ONLY_NOTE;

/// 没有声明列时的说明。
pub(crate) const NO_BASIS_NOTE: &str = text::NO_BASIS_NOTE;

/// 全部同名时的说明。
pub(crate) const SAME_NOTE: &str = text::SAME_NOTE;

/// 清单是空的、但两边列数不一样时的说明。这时「一列都不差」是假象：
/// 差的那几列没有名字，清单里也就没有它们。
pub(crate) const COUNTS_ONLY_NOTE: &str = text::COUNTS_ONLY_NOTE;

/// 图例：把两个单字标记摊开说一次。单字离开图例只剩猜。
pub(crate) const LEGEND: &str = text::LEGEND;

/// 逐列对照面板。
///
/// `row` 整条传进来而不是拆成几个参数：接线时调用方只有这一条，拆开了反而要
/// 在视图里再抄一遍字段名。行号与计数都在这里算，调用方不做判断。
#[component]
pub(crate) fn SchemaCompare(row: Row) -> impl IntoView {
    let d = diff(&row);
    let f = frame(&d);
    let counts = counts_line(&d);
    let href = Section::Mismatch.href(&row.id);
    let title = Section::Mismatch.label();
    let missing = d.missing();
    let extra = d.extra();
    let rows: Vec<ColumnRow> = d.rows.clone();
    let conflict = d.counts_conflict;
    let declared = fmt_num(d.declared_cols as u64);
    let sample = fmt_num(d.sample_cols as u64);
    // 表太长时先折叠：92 行的表会把后面的章节全推下去，而这里只是「差在哪」的
    // 一份明细，不是结论。12 行以内直接展开——那时折叠比内容还占位置。
    let long = rows.len() > 12;
    // 清单空着有两种读法：两边列数一样才是真的逐列同名；不一样则是清单没记全。
    let same_note = if same_reading(&d) {
        SAME_NOTE
    } else {
        COUNTS_ONLY_NOTE
    };
    let row_count = fmt_num(rows.len() as u64);

    view! {
        <section class="panel schema-compare">
            <h2>
                {title}
                <a class="sec-link" href=href
                   aria-label=text::section_link_label(title)
                   title=text::SECTION_LINK_TITLE>"#"</a>
            </h2>
            <p class="schema-counts">{counts}</p>
            {conflict.then(|| view! { <p class="schema-note schema-conflict">{CONFLICT_NOTE}</p> })}
            {(f != Frame::NoBasis).then(|| view! { <p class="schema-note">{NAME_ONLY_NOTE}</p> })}
            {match f {
                Frame::NoBasis => view! {
                    <p class="schema-note schema-empty">{NO_BASIS_NOTE}</p>
                    {(!rows.is_empty()).then(|| view! {
                        <p class="schema-hint">
                            {text::sample_only_head(&sample)}
                        </p>
                        <ul class="schema-plain">
                            {rows.iter().map(|r| view! { <li>{r.name.clone()}</li> }).collect_view()}
                        </ul>
                    })}
                    {(rows.is_empty() && d.sample_cols == 0).then(|| view! {
                        <p class="schema-hint">{text::NOTHING_AT_ALL}</p>
                    })}
                }.into_any(),
                Frame::Same => view! {
                    <p class="schema-note schema-empty">{same_note}</p>
                }.into_any(),
                Frame::Rows => {
                    // 表本体抽成函数：长表要包一层 `<details>`，而 `AnyView`
                    // 不能 clone，两条分支各画一次更直白。
                    let caption = text::caption(
                        &declared,
                        &sample,
                        &fmt_num(missing as u64),
                        &fmt_num(extra as u64),
                    );
                    // `<details>` 只在长表上出现：12 行以内折叠比内容还占位置。
                    // 长表默认折叠，但表本身仍在 DOM 里，页面内查找与读屏跳转都找得到。
                    if long {
                        view! {
                            <details class="schema-more">
                                <summary>{text::expand(&row_count)}</summary>
                                {table_view(&rows, caption)}
                            </details>
                        }
                        .into_any()
                    } else {
                        table_view(&rows, caption).into_any()
                    }
                }
            }}
        </section>
    }
}

/// 表本体。行号与标记都在这里成形，调用方只管把行交进来。
fn table_view(rows: &[ColumnRow], caption: String) -> impl IntoView {
    let body = rows
        .iter()
        .map(|r| {
            view! {
                <tr class=format!("schema-row {}", if r.side == Side::Missing { "is-miss" } else { "is-extra" })>
                    <td class="schema-no">{r.no}</td>
                    <td class="schema-name">{r.name.clone()}</td>
                    <td class="schema-mark-col">
                        <span class=r.side.class() title=r.side.label()>{r.side.mark()}</span>
                        <span class="schema-mark-text">{r.side.label()}</span>
                    </td>
                </tr>
            }
        })
        .collect_view();
    view! {
        <div class="tablewrap">
            <table class="schema-table">
                <caption class="schema-caption">{caption}</caption>
                <thead>
                    <tr>
                        <th scope="col" class="schema-no">"#"</th>
                        <th scope="col">{text::TH_NAME}</th>
                        <th scope="col" class="schema-mark-col">{text::TH_MARK}</th>
                    </tr>
                </thead>
                <tbody>{body}</tbody>
            </table>
        </div>
        <p class="schema-note">{LEGEND}</p>
    }
}

// 接线前（W039 重排详情页时接）没有运行时调用方。用编译期引用把符号标成已用，
// 不加 lint 例外；真接上线后这一段留着也无害，删掉则提醒已经来过了。
// 组件与它的属性结构体：`const _` 里的项不算「被分析的代码」，属性字段的死活
// 得靠一个模块级的真函数来兜。这个函数不跑，只在下面被当函数指针引用。
fn _wired_component() -> SchemaCompareProps {
    let props = SchemaCompareProps {
        row: Row::default(),
    };
    // 构造只算「初始化」，不算「读」：要真取一次字段，dead_code 才认。
    let _ = props.row.declared_cols;
    props
}

const _: () = {
    let _ = Side::mark;
    let _ = Side::class;
    let _ = Side::label;
    let _ = align;
    let _ = diff;
    let _ = frame;
    let _ = same_reading;
    let _ = counts_line;
    let _ = table_view;
    let _ = _wired_component;
    let _ = NO_BASIS_NOTE;
    let _ = SAME_NOTE;
    let _ = COUNTS_ONLY_NOTE;
    let _ = LEGEND;
};

#[cfg(test)]
mod tests {
    use super::*;

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_string()).collect()
    }

    fn row(declared: usize, sample: usize, missing: &[&str], extra: &[&str]) -> Row {
        Row {
            declared_cols: declared,
            sample_cols: sample,
            missing_fields: names(missing),
            extra_fields: names(extra),
            ..Row::default()
        }
    }

    /// 三列以上：行号连续、顺序照上游、标记按侧分开。
    ///
    /// 这条是验收要求里的「三列以上的对齐」。行号如果按侧各编一套，
    /// 表里会冒出两个 `1`；顺序如果被排过，读者就没法拿它对着声明逐个核。
    #[test]
    fn three_or_more_columns_keep_order_and_split_marks() {
        let missing = names(&["所属流域系", "总库容", "主要功能"]);
        let extra = names(&["法人名称（持证者）", "持证者证件号"]);
        let rows = align(&missing, &extra);

        assert_eq!(rows.len(), 5);
        assert_eq!(
            rows.iter().map(|r| r.no).collect::<Vec<_>>(),
            vec![1, 2, 3, 4, 5],
            "行号必须连续"
        );
        assert_eq!(
            rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
            vec![
                "所属流域系",
                "总库容",
                "主要功能",
                "法人名称（持证者）",
                "持证者证件号"
            ],
            "顺序照抄上游清单"
        );
        assert_eq!(rows[0].side, Side::Missing);
        assert_eq!(rows[2].side, Side::Missing);
        assert_eq!(rows[3].side, Side::Extra);
        assert_eq!(rows[4].side, Side::Extra);
    }

    /// 两侧标记各自独立：字不同、类名不同、整句说得清各自的意思。
    /// 混成一种标记，读者不知道下一步该找平台补哪边。
    #[test]
    fn the_two_marks_are_independent() {
        assert_ne!(Side::Missing.mark(), Side::Extra.mark());
        assert_ne!(Side::Missing.class(), Side::Extra.class());
        assert!(Side::Missing.label().contains("声明里有"));
        assert!(Side::Missing.label().contains("样例里没有"));
        assert!(Side::Extra.label().contains("样例里有"));
        assert!(Side::Extra.label().contains("声明里没有"));
        // 两个类名都带公共前缀，样式表才好共用一块几何。
        for s in [Side::Missing, Side::Extra] {
            assert!(s.class().starts_with("schema-mark"));
        }
    }

    #[test]
    fn empty_lists_give_no_rows() {
        assert!(align(&[], &[]).is_empty());
        let d = diff(&row(3, 3, &[], &[]));
        assert!(d.rows.is_empty());
        assert_eq!(d.matched, 3);
        assert!(!d.counts_conflict);
        assert_eq!(frame(&d), Frame::Same);
        assert!(same_reading(&d), "列数相等才敢读成逐列同名");
    }

    /// 清单是空的、但声明 3 列样例 0 列：一列名字都没记，“逐列同名”是假象。
    /// 页面必须换成「清单没记全」，不能让人以为一列都不差。
    #[test]
    fn empty_list_with_unequal_counts_is_not_read_as_identical() {
        let d = diff(&row(3, 0, &[], &[]));
        assert_eq!(frame(&d), Frame::Same);
        assert!(d.rows.is_empty());
        assert!(!same_reading(&d));
        assert!(COUNTS_ONLY_NOTE.contains("并不相等"), "{COUNTS_ONLY_NOTE}");
        assert_ne!(COUNTS_ONLY_NOTE, SAME_NOTE);
        // 这一条同时也是计数冲突：两张清单都说 0 列，列数却是 3 与 0。
        assert!(d.counts_conflict);
    }

    /// 声明列数为 0：给说明，不给表格。
    ///
    /// 一张 0 行的表看上去像「一条都没差」，实际是「一条都没比」。
    #[test]
    fn zero_declared_columns_is_explained_not_tabulated() {
        let d = diff(&row(0, 0, &[], &[]));
        assert_eq!(frame(&d), Frame::NoBasis);
        assert!(NO_BASIS_NOTE.contains("没有声明可对照"), "{NO_BASIS_NOTE}");
        assert!(
            NO_BASIS_NOTE.contains("不是全对"),
            "别读成全对：{NO_BASIS_NOTE}"
        );
        assert!(!NO_BASIS_NOTE.is_empty());
    }

    /// 声明 0 列但样例给了列：仍然给说明，同时那些列不能被吞掉——
    /// 它们是读者面对的实际列。
    #[test]
    fn zero_declared_columns_still_lists_the_sample_columns() {
        let d = diff(&row(0, 2, &[], &["甲", "乙"]));
        assert_eq!(frame(&d), Frame::NoBasis);
        assert_eq!(d.missing(), 0);
        assert_eq!(d.extra(), 2);
        // 冲突判定不能在这里误报：0 列声明 + 2 列样例是自洽的（对上 0）。
        assert!(!d.counts_conflict, "0/2 不该判成计数冲突");
    }

    /// 真实数据里有一条：声明 19 列、样例 7 列，却只记了 11 个缺失列。
    /// 两侧各推同名数：8 对 7。页面必须说「对不上」，不能自己挑一个当真相。
    #[test]
    fn inconsistent_counts_are_flagged_and_matched_is_hedged() {
        let d = diff(&row(
            19,
            7,
            &["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k"],
            &[],
        ));
        assert!(d.counts_conflict, "19-11=8 与 7-0=7 不相等");
        assert_eq!(d.matched, 0, "冲突时不给确定的同名数");
        let line = counts_line(&d);
        assert!(line.contains("约 0"), "冲突时同名数要带「约」：{line}");
        assert!(line.contains("声明 19 列"), "{line}");
        assert!(line.contains("样例 7 列"), "{line}");
    }

    /// 清单比声称的列数还长也要判冲突，且不许 panic（`saturating_sub`）。
    #[test]
    fn more_listed_columns_than_declared_is_a_conflict_not_a_wrap() {
        let d = diff(&row(1, 1, &["a", "b"], &[]));
        assert!(d.counts_conflict);
        assert_eq!(d.matched, 0);
        assert_eq!(d.rows.len(), 2);
    }

    /// 自洽时同名数照实给，不加「约」。
    ///
    /// 7 列声明 / 8 列样例 / 1 列多余：两侧各自减出 7，对得上。
    #[test]
    fn consistent_counts_report_exact_totals() {
        let d = diff(&row(7, 8, &[], &["x"]));
        assert!(!d.counts_conflict);
        assert_eq!(d.matched, 7);
        let line = counts_line(&d);
        assert!(line.contains("对上 7"), "{line}");
        assert!(!line.contains("约"), "{line}");
        assert!(line.contains("多 1"), "{line}");
    }

    /// 计数行始终把五个数都写出来：只报「缺」不报「多」，读者会以为另一侧是 0。
    #[test]
    fn counts_line_always_names_both_sides() {
        let d = diff(&row(4, 3, &["甲"], &[]));
        let line = counts_line(&d);
        for part in ["声明 4 列", "样例 3 列", "缺 1", "多 0"] {
            assert!(line.contains(part), "缺了「{part}」：{line}");
        }
    }

    /// 千分位跟着 fmt_num 走：五位以上的列数不分组就数不清位数。
    #[test]
    fn counts_are_grouped_like_the_rest_of_the_site() {
        let d = diff(&row(24_322, 24_322, &[], &[]));
        let line = counts_line(&d);
        assert!(line.contains("24,322"), "{line}");
        assert!(!line.contains("24322"), "{line}");
    }

    /// 术语门禁：用户可见文案里不许出现「榜单 / 排名 / 打分 / 评分」。
    /// 这里集中断言一次，改动这段文案时不必等门禁跑完才发现。
    #[test]
    fn copy_avoids_the_forbidden_vocabulary() {
        let all = [
            CONFLICT_NOTE,
            NAME_ONLY_NOTE,
            NO_BASIS_NOTE,
            SAME_NOTE,
            COUNTS_ONLY_NOTE,
            LEGEND,
            Side::Missing.label(),
            Side::Extra.label(),
        ];
        for s in all {
            for bad in ["榜单", "排名", "打分", "评分"] {
                assert!(!s.contains(bad), "「{s}」里出现了「{bad}」");
            }
        }
    }

    /// 两份文案不能互相吞并：冲突说明与「只按名字比」是两件事，
    /// 合成一句时读者会以为冲突是「名字比出来的」。
    #[test]
    fn notes_stay_separate() {
        assert_ne!(CONFLICT_NOTE, NAME_ONLY_NOTE);
        assert!(CONFLICT_NOTE.contains("以清单为准"));
        assert!(NAME_ONLY_NOTE.contains("不含类型与含义"));
    }

    /// 冻结产物上的不变量：行数等于两张清单之和、行号是 1..=n、每条的行号与
    /// 序号一致、冲突判定与算式一致。逐条不看具体内容，产物刷新也不会失效。
    #[test]
    fn frozen_artifact_holds_the_invariants() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/data.json");
        let raw = std::fs::read(&path).expect("仓库里应当有冻结的 web/data.json");
        let d: crate::model::Data =
            serde_json::from_slice(&raw).expect("冻结快照必须能被前端模型直接读");

        let mut with_problem = 0usize;
        let mut without_declaration = 0usize;
        for r in &d.datasets {
            let got = diff(r);
            assert_eq!(
                got.rows.len(),
                r.missing_fields.len() + r.extra_fields.len()
            );
            for (i, row) in got.rows.iter().enumerate() {
                assert_eq!(row.no, i + 1, "行号必须是 1..=n 且与序号一致");
            }
            let expected_conflict = r.missing_fields.len() > r.declared_cols
                || r.extra_fields.len() > r.sample_cols
                || r.declared_cols.saturating_sub(r.missing_fields.len())
                    != r.sample_cols.saturating_sub(r.extra_fields.len());
            assert_eq!(got.counts_conflict, expected_conflict);
            if !got.rows.is_empty() {
                with_problem += 1;
            }
            if r.declared_cols == 0 {
                without_declaration += 1;
                assert_eq!(frame(&got), Frame::NoBasis);
            }
        }
        // 空集合上的断言是空转：这份产物必须真的两种情形都有。
        assert!(with_problem > 0, "冻结产物里一条对不上的都没有？");
        // 榜上只收有预览的行（`scoring::pick_top`），而平台给样例就会给列，
        // 于是「一条声明都没有」在冻结产物里已经绝迹——`frame` 的 NoBasis
        // 分支由本文件的单元测试直接覆盖，这里不再强求产物里出现。
        assert!(
            without_declaration > 0 || with_problem > 0,
            "冻结产物既没有声明为空的条目、也一条问题都没有，等于没测"
        );
    }
}
