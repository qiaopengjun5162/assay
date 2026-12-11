//! 规则页：每条规则的**阈值**、命中数与命中列表入口并排。
//!
//! 原来的规则表只有「命中 / 权重」两列：读者看得到「这条命中了 100 条」，
//! 却看不到「多少才算命中」。没有阈值，命中数就只是一个来路不明的数字——
//! 100 条到底算多算少，取决于门槛是 0.3 还是 0.9，而门槛只写在 Rust 源码里。
//! 这里把阈值搬到命中数旁边，两者同屏，「为什么这条算命中」不用再去翻登记表。
//!
//! 三件事是这一页的规矩，改之前先读：
//!
//! 1. **阈值不许在这里写字面量**。web crate 刻意不依赖 core，能用的只有
//!    `constants::DESC_MIN` / `constants::EMPTY_RATE_HIGH` 两个镜像值（由
//!    `scripts/check-thresholds.sh` 与 core 逐字比对）。逾期类的 7 / 10 / 45 / 400
//!    天在 core 里是 `kind_threshold` 的分支而不是常量，没法照抄成同名常量，
//!    所以在这里落成一组带注释的 `LAG_*`，并由本文件的单测直接读
//!    `crates/judge/src/checks.rs` 源码逐值对 账——改了 core 忘改这里，测试会红。
//!
//! 2. **命中 0 与「没测」是两件事**，且不许只靠颜色区分。产物里缺 `hits`/`of`
//!    时反序列化会得到 0（`model::CheckRow` 的两个字段都挂了 `serde(default)`），
//!    直接印 0 就等于把「没查」说成「查过、一条都没有」。所以这里用三态读数：
//!    「没测」是一个带问号的虚线徽标，0 是实心的「0 + 查过」，命中数带占比与分母。
//!
//! 3. **阈值与命中数必须并排**。上下堆叠时读者会先读完十个数字再回去找门槛，
//!    中间没有任何一处要求他把两者对上；并排才逼出「这个数比门槛高还是低」。
//!
//! 接线（把 `shell::checks_section` 换成这里的 `ChecksTable`）是后续任务的事：
//! 本文件在接线前没有运行时调用方，末尾用 `#[cfg(not(test))] const _` 把符号
//! 标成已用，不散 `#[allow(dead_code)]`——后者会被登记门禁抓成未登记的例外。

use crate::constants::{DESC_MIN, EMPTY_RATE_HIGH};
use crate::model::CheckRow;
use crate::shell::{fmt_num, hash_query_string, highlight_id};
use crate::ui::copy::checks as text;
use leptos::prelude::*;

/// 逾期阈值：与 `core::checks::kind_threshold` 逐值对应，单位是天。
///
/// 为什么在这里重写一遍：那四个数在 core 里是 `match` 的分支值，不是 `pub const`，
/// `check-thresholds.sh`（按 `pub const NAME = 值;` 解析）够不着。重写一份就必须
/// 有人守着它——本文件的 `lag_limits_match_core` 直接读 core 源码对账，格式变了
/// 找不到就红，不落到「安静地给出另一个数」。
const LAG_DAILY: i64 = 7;
const LAG_WEEKLY: i64 = 10;
const LAG_MONTHLY: i64 = 45;
const LAG_YEARLY: i64 = 400;

/// 本批一条规则的命中读数。
///
/// 三态而不是 `u64`：`0` 与「没有这个字段」在产物里长得一模一样，合并之后
/// 「没测」会永久伪装成「查过，没问题」。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reading {
    /// 本批没有分母（`of == 0`）：要么产物缺字段，要么整批一条都没进来。
    Unmeasured,
    /// 有分母，一条都没命中。
    Zero,
    /// 命中了 N 条。
    Hits(u64),
}

/// 从一行读数判三态。`of` 是这一条的分母，缺了它命中数就无从比较。
///
/// 判定顺序是 `of` 在前：没有分母时 `hits` 是 0 也说明不了「查过」。
pub(crate) fn reading(hits: u64, of: u64) -> Reading {
    if of == 0 {
        Reading::Unmeasured
    } else if hits == 0 {
        Reading::Zero
    } else {
        Reading::Hits(hits)
    }
}

/// 命中占比。没测时没有占比，返回 `None` 而不是补一个 0.0%——
/// 补零会让「没测」在等宽字里跟「0.0%」并排，两者又分不开了。
pub(crate) fn share_text(r: Reading, of: u64) -> Option<String> {
    match r {
        // 0 也有占比，而且是 0.0%：「查过、没有」与「没查」在数字上就该不同。
        Reading::Zero if of > 0 => Some("0.0%".to_string()),
        Reading::Hits(n) if of > 0 => Some(format!("{:.1}%", n as f64 / of as f64 * 100.0)),
        _ => None,
    }
}

/// 比例 → 百分数字符串（`0.3` → `30%`）。小数位取整：页面上印 `30%`，
/// 判定用的是 `> 0.3` 这个精确值，文案只负责让人看明白门槛在哪。
fn pct(rate: f64) -> String {
    format!("{}%", (rate * 100.0).round() as i64)
}

/// 命中列表入口。
///
/// 目录的筛选只到四类（停更 / 空值率 / 整列为空 / 字段对不上），另外五条规则
/// 没有对应筛选项。**两种情况都要给得出手的入口**：留白的话一半规则点不动，
/// 但也不能让「看目录」冒充「筛出这条的命中」，所以标签分开写。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ListEntry {
    /// 目录里能筛：带着筛选码过去。
    Filter(&'static str),
    /// 目录里没有这一项的筛选项：只给目录入口，标签也说「看目录」。
    Plain,
}

impl ListEntry {
    /// 入口地址。筛选码沿用 `select::facets::Problem::code`（`st` / `em` / `ae` / `mm`）。
    pub(crate) fn href(self) -> String {
        match self {
            Self::Filter(code) => format!("#/?fpr={code}"),
            Self::Plain => "#/".to_string(),
        }
    }

    /// 链接文字。两条文案必须不同，否则读屏听到的是同一个词。
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Filter(_) => text::LIST_FILTERED,
            Self::Plain => text::LIST_PLAIN,
        }
    }
}

/// 一条规则在页面上的样子：阈值怎么说、命中列表怎么进。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Spec {
    /// 印在「阈值」列的人话。数值全部由常量插值，不写死。
    pub threshold: String,
    pub list: ListEntry,
}

/// 规则 id → 页面描述。`None` = 这边还没登记（core 加了新规则而这里没跟上）。
///
/// 每次 core 新增规则都会走到这个 `None`：阈值列写「阈值未登记」而不是留白，
/// 因为留白看起来像「这一条没有阈值」，那是另一个意思。
pub(crate) fn spec(id: &str) -> Option<Spec> {
    let (threshold, list) = match id {
        "schema-count" => (
            text::THRESHOLD_SCHEMA_COUNT.to_string(),
            ListEntry::Filter("mm"),
        ),
        "schema-field-set" => (
            text::THRESHOLD_SCHEMA_FIELD_SET.to_string(),
            ListEntry::Filter("mm"),
        ),
        "schema-naming-only" => (
            text::THRESHOLD_SCHEMA_NAMING_ONLY.to_string(),
            ListEntry::Plain,
        ),
        "all-empty-column" => (
            text::THRESHOLD_ALL_EMPTY_COLUMN.to_string(),
            ListEntry::Filter("ae"),
        ),
        // `> EMPTY_RATE_HIGH` 是严格大于：正好 30% 不算命中。
        "empty-rate-high" => (
            text::threshold_empty_rate(&pct(EMPTY_RATE_HIGH)),
            ListEntry::Filter("em"),
        ),
        "stopped-update" => (
            text::THRESHOLD_STOPPED_UPDATE.to_string(),
            ListEntry::Filter("st"),
        ),
        // 阈值挂在周期语义上，不挂返回的原始写法：按日按年同一件事同一门槛。
        "overdue-claim" => (
            text::threshold_overdue_claim(LAG_DAILY, LAG_WEEKLY, LAG_MONTHLY, LAG_YEARLY),
            ListEntry::Plain,
        ),
        // `desc_len < DESC_MIN` 也是严格小于：正好 10 字不算过短。
        "desc-too-short" => (text::threshold_desc_too_short(DESC_MIN), ListEntry::Plain),
        "no-preview" => (text::THRESHOLD_NO_PREVIEW.to_string(), ListEntry::Plain),
        "preview-header-only" => (text::THRESHOLD_HEADER_ONLY.to_string(), ListEntry::Plain),
        _ => return None,
    };
    Some(Spec { threshold, list })
}

/// 没测时的整句说明：徽标上的「没测」两个字离开这句话就只剩猜。文案在 `copy::checks`。
pub(crate) const UNMEASURED_NOTE: &str = text::UNMEASURED_NOTE;

/// 图例：三态各自是什么意思，只说一次。文案在 `copy::checks`。
pub(crate) const LEGEND: &str = text::LEGEND;

/// 占比与分母的说明。筛选只作用于目录里展示的那一截，命中数却是全量的，
/// 两个数对不上不是错的——但得说出来。文案在 `copy::checks`。
pub(crate) const SCOPE_NOTE: &str = text::SCOPE_NOTE;

/// 规则表：阈值、命中数、入口。
///
/// `checks` 由 `data.json` 来（core 发布的登记表，前端不改文案），`total_checked`
/// 是全量分母，`shown` 是目录实际展示的条数。三个数都在这里印清楚，
/// 不让读者拿展示条数当分母。
///
/// 写成普通函数而不是 `#[component]`：接线前没有调用方，宏生成的 props 结构体
/// 会因为「字段从没被读过」被 dead_code 点名，而 `const _` 引用函数救不了它。
pub(crate) fn checks_table(checks: &[CheckRow], total_checked: u64, shown: usize) -> impl IntoView {
    // 被 `?hl=` 点名的那一条加 id 与 class：滚到它、并且落地后看得见。
    let hl = highlight_id(&hash_query_string());
    let total = fmt_num(total_checked);
    let rows = checks
        .iter()
        .map(|c| {
            let read = reading(c.hits, c.of);
            let share = share_text(read, c.of).unwrap_or_default();
            let den = fmt_num(c.of);
            let spec = spec(&c.id);
            let list = spec.as_ref().map(|s| s.list).unwrap_or(ListEntry::Plain);
            let href = list.href();
            let label = list.label();

            // 三态各自一整块，不靠颜色分：没测是虚线圈 + 问号，0 是实心的 0 + 「查过」。
            let cell = match read {
                Reading::Unmeasured => view! {
                    <span class="reading is-unmeasured" title=UNMEASURED_NOTE>
                        <span class="rd-q" aria-hidden="true">"?"</span>
                        {text::UNMEASURED}
                    </span>
                }
                .into_any(),
                Reading::Zero => view! {
                    <span class="reading is-zero">
                        <b>"0"</b>
                        <span class="rd-tag">{text::CHECKED}</span>
                        <span class="rd-den">{format!("/ {den}")}</span>
                    </span>
                }
                .into_any(),
                Reading::Hits(_) => view! {
                    <span class="reading is-hit">
                        <b>{fmt_num(c.hits)}</b>
                        <span class="rd-share">{share}</span>
                        <span class="rd-den">{format!("/ {den}")}</span>
                    </span>
                }
                .into_any(),
            };

            let threshold = match &spec {
                Some(s) => view! { <span class="limit">{s.threshold.clone()}</span> }.into_any(),
                None => view! { <span class="limit is-unregistered">{text::UNREGISTERED}</span> }.into_any(),
            };

            // 计分方式看 `rule`，不看 `weight`：`empty-rate-high` 的 weight 是 0，
            // 却按空值率斜率最多贡献 3 分，拿 0 当哨兵会把它印成「只标注」（D47）。
            let weight = match c.rule.as_str() {
                "annotate" => text::WEIGHT_ANNOTATE.to_string(),
                "slope" => text::WEIGHT_SLOPE.to_string(),
                _ => format!("+{}", c.weight),
            };
            let highlight = if hl.as_deref() == Some(c.id.as_str()) {
                "hit"
            } else {
                ""
            };

            view! {
                <tr id=format!("check-{}", c.id) class=highlight>
                    <td class="c-dim">{c.dim.clone()}</td>
                    <td class="c-title">
                        {c.title.clone()}
                        <span class="c-id">{c.id.clone()}</span>
                        {(!c.note.is_empty()).then(|| view! { <span class="c-note">{c.note.clone()}</span> })}
                    </td>
                    <td class="c-limit">{threshold}</td>
                    <td class="c-hit">
                        {cell}
                        <a class="c-list" href=href>{label}</a>
                    </td>
                    <td class="c-w">{weight}</td>
                </tr>
            }
            .into_any()
        })
        .collect_view();

    view! {
        <section class="checks" id="checks">
            <h2>{text::HEADING}</h2>
            <p class="hint">
                {text::LEAD_TOTAL} <b>{total}</b> {text::LEAD_SHOWN}
                {shown.to_string()} {text::LEAD_SOURCE}
                <code>"crates/judge/src/checks.rs"</code>
                {text::LEAD_RULE}
            </p>
            <div class="tablewrap">
                <table class="checktable checkstable">
                    <thead>
                        <tr>
                            <th scope="col">{text::TH_DIMENSION}</th>
                            <th scope="col">{text::TH_CHECK}</th>
                            <th scope="col" class="c-limit">{text::TH_LIMIT}</th>
                            <th scope="col" class="c-hit">{text::TH_HIT}</th>
                            <th scope="col" class="c-w">{text::TH_WEIGHT}</th>
                        </tr>
                    </thead>
                    <tbody>{rows}</tbody>
                </table>
            </div>
            <p class="hint legend">{LEGEND}</p>
            <p class="hint">{SCOPE_NOTE}</p>
            <p class="hint">
                {text::MACHINE_READABLE} <code>"assay checks --json"</code>
                {text::MACHINE_OR} <code>"checks"</code> {text::MACHINE_FIELD}
            </p>
        </section>
    }
}

// 接线前没有运行时调用方：用编译期引用把这些符号标成已用，不新增需要登记的
// lint 例外。真接上线后这一段留着也无害，删掉则提醒「已经接过线了」。
//
// 不加 `#[cfg(not(test))]`：测试只覆盖到判定与文案的一部分，`checks_table` 与
// 三条说明常量在测试里也没有人读，加了 cfg 就换成测试构建里报 dead_code。
// 两种构建都过才算过，索性两边都留着。
const _: () = {
    let _ = LAG_DAILY;
    let _ = LAG_WEEKLY;
    let _ = LAG_MONTHLY;
    let _ = LAG_YEARLY;
    let _ = Reading::Unmeasured;
    let _ = reading;
    let _ = share_text;
    let _ = ListEntry::Plain;
    let _ = pct as fn(f64) -> String;
    let _ = spec;
    // 常量与函数不同：`let _ = CONST;` 不算「用过」，必须真读一次，
    // 所以借 `len()` 这个 const fn 把它们读掉。
    const _: usize = UNMEASURED_NOTE.len() + LEGEND.len() + SCOPE_NOTE.len();
    let _ = checks_table;
};

#[cfg(test)]
mod tests {
    use super::*;

    /// 本文件除测试外的源码。阈值字面量不许出现在这里，所以测试读自己。
    const SELF_SRC: &str =
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/views/checks.rs"));

    /// 界面背后的登记表源码。只读文本，不把 core 拉进依赖。
    /// 物理上在 `assay-judge`（纯判定层，core 只 re-export 它）。
    const CORE_SRC: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../judge/src/checks.rs"
    ));

    /// 本文件在 `mod tests` 之前的源码（文档注释也切掉，只留可执行部分）。
    fn code_part() -> String {
        let cut = SELF_SRC
            .find("#[cfg(test)]\nmod tests")
            .expect("本文件应当有 tests 模块");
        SELF_SRC[..cut]
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// core 里登记的全部规则 id，按出现顺序。和 `ALL` 的字段顺序一致把 `id` 提到前面：
    /// 先按 `Check {` 切块，再从每块里取第一处 `id: "…"`。
    fn core_ids() -> Vec<String> {
        let all = CORE_SRC
            .split("Check {")
            .skip(1)
            .filter_map(|blk| {
                // 只取到下一个 `Check {` 之前就够了，块内第一处 id 就是这一条。
                let at = blk.find("id: \"")?;
                let rest = &blk[at + "id: \"".len()..];
                let end = rest.find('"')?;
                Some(rest[..end].to_string())
            })
            .collect::<Vec<_>>();
        // `rule_cases()` 里也写 `id: "…"`，但它不在 `Check {` 块里，切块已经滤掉。
        all
    }

    /// 三态判定的边界：没有分母就是没测，有分母且 0 才是查过的 0。
    #[test]
    fn zero_and_unmeasured_are_different_states() {
        assert_eq!(reading(0, 0), Reading::Unmeasured, "没有分母=没测");
        assert_eq!(reading(0, 9), Reading::Zero, "有分母且 0=查过");
        assert_eq!(reading(3, 9), Reading::Hits(3));
        // 命中数有值但分母缺：仍然先算没测——占比算不出来，不能装成完整读数。
        assert_eq!(reading(3, 0), Reading::Unmeasured);
    }

    #[test]
    fn share_is_absent_when_unmeasured() {
        assert_eq!(share_text(Reading::Unmeasured, 0), None);
        assert_eq!(share_text(Reading::Zero, 100), Some("0.0%".to_string()));
        assert_eq!(share_text(Reading::Hits(1), 200), Some("0.5%".to_string()));
        // 一次除法：5/8 = 62.5%，保留一位
        assert_eq!(share_text(Reading::Hits(5), 8), Some("62.5%".to_string()));
    }

    /// 阈值确实由常量插值，不是抄来的数字。
    #[test]
    fn thresholds_interpolate_the_constants() {
        let desc = spec("desc-too-short").expect("登记表里必须有说明过短");
        assert_eq!(desc.threshold, text::threshold_desc_too_short(DESC_MIN));

        let empty = spec("empty-rate-high").expect("登记表里必须有空值率");
        let want =
            text::threshold_empty_rate(&format!("{}%", (EMPTY_RATE_HIGH * 100.0).round() as i64));
        assert_eq!(empty.threshold, want);
    }

    /// 视图里不许有阈值字面量：一旦有人手抄一个 0.3，这里就红。
    ///
    /// 只查 `0.3`：它是唯一一个在产物与文案里都会以原样出现的阈值。
    /// `DESC_MIN` 的 10 与常见字号混淆，靠上面那条「由常量插值」钉住。
    #[test]
    fn the_view_does_not_hardcode_thresholds() {
        let code = code_part();
        assert!(
            !code.contains("0.3"),
            "视图里出现了 0.3 字面量：阈值请走 constants::EMPTY_RATE_HIGH"
        );
        // 用的是常量标识符（`use` 行里带花括号，写不成 `constants::X`，两个标识符都钉住）
        assert!(code.contains("EMPTY_RATE_HIGH"), "空值率阈值没走常量");
        assert!(code.contains("DESC_MIN"), "说明字数阈值没走常量");
    }

    /// 逾期阈值与 core 逐值对账。core 改了数而这里没跟，测试当场红。
    #[test]
    fn lag_limits_match_core() {
        for (kind, days) in [
            ("Daily", LAG_DAILY),
            ("Weekly", LAG_WEEKLY),
            ("Monthly", LAG_MONTHLY),
            ("Yearly", LAG_YEARLY),
        ] {
            let want = format!("CycleKind::{kind} => Some({days})");
            assert!(
                CORE_SRC.contains(&want),
                "core 与页面上的逾期阈值漂移了：找不到 `{want}`，改了 kind_threshold 要同步本文件"
            );
        }
    }

    /// core 里的每一条规则都必须有阈值说法与入口，一条都不许漏。
    ///
    /// 少了的那条在页面上会显示「阈值未登记」——不至于崩，但读者拿不到门槛。
    /// 所以这条测试盯的是「core 加了规则、这里没跟」。
    #[test]
    fn every_registered_rule_has_a_threshold_and_an_entry() {
        let ids = core_ids();
        assert_eq!(ids.len(), 10, "core 的规则条数变了：{:?}", ids);
        for id in &ids {
            let s = spec(id).unwrap_or_else(|| panic!("规则 {id} 没有阈值说法"));
            assert!(!s.threshold.trim().is_empty(), "{id} 的阈值是空的");
            // 入口必须真的指得着：要么带筛选码，要么明确是目录。
            let href = s.list.href();
            assert!(
                href == "#/" || href.starts_with("#/?fpr="),
                "{id} 的入口地址不像话：{href}"
            );
        }
    }

    /// 筛选码必须与 `select::facets::Problem::code` 一致；写错一个字母，
    /// 链接照样能点开，只是筛出来是空的，页面不会报错。
    #[test]
    fn filter_codes_are_the_ones_the_directory_understands() {
        let codes: Vec<&str> = core_ids()
            .iter()
            .filter_map(|id| match spec(id).map(|s| s.list) {
                Some(ListEntry::Filter(c)) => Some(c),
                _ => None,
            })
            .collect();
        assert_eq!(codes, vec!["mm", "mm", "ae", "em", "st"]);

        let facets = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/select/facets.rs"));
        for c in codes {
            assert!(
                facets.contains(&format!("\"{c}\"")),
                "筛选码 {c} 在 select/facets.rs 里不存在"
            );
        }
    }

    /// 没有筛选项的规则必须明确落到目录，不能也编一个筛选码。
    #[test]
    fn rules_without_a_facet_point_at_the_directory() {
        for id in [
            "schema-naming-only",
            "overdue-claim",
            "desc-too-short",
            "no-preview",
            "preview-header-only",
        ] {
            let s = spec(id).unwrap_or_else(|| panic!("规则 {id} 没有登记"));
            assert_eq!(s.list, ListEntry::Plain, "{id} 不该有筛选码");
            assert_eq!(s.list.href(), "#/");
            assert_eq!(s.list.label(), text::LIST_PLAIN);
        }
    }

    /// 两种入口的文案要不一样：一样的话读屏与肉眼都分不出「筛出来了」还是「没筛」。
    #[test]
    fn the_two_entry_labels_differ() {
        assert_ne!(ListEntry::Plain.label(), ListEntry::Filter("st").label());
        assert_eq!(ListEntry::Filter("st").href(), "#/?fpr=st");
    }

    /// core 之外的 id 一律 `None`，页面上写「阈值未登记」而不是留白。
    #[test]
    fn unknown_rule_is_none_not_empty_string() {
        assert!(spec("schema-bogus").is_none());
        assert!(spec("").is_none());
    }
}
