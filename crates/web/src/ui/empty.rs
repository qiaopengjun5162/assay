//! 零结果空状态：筛出 0 条时，页面不能只剩一片空白。
//!
//! 没有这一块的时候，筛到 0 条的页面是这样的：`#board` 里什么都没有，分页条
//! 也不渲染（`pager_nav` 在只有一页时返回 `None`）。读者能看到的只有上面那行
//! 「筛出 0 条」，很容易读成「这条数据不在目录里」甚至「网站坏了」——而真实
//! 原因只是条件叠得太紧。
//!
//! 三段文案各答一个问题：**为什么空**、**空是不是数据没了**、**接下来做什么**。
//! 写成常量而不是散在 `view!` 里，是因为渲染结果在 native 单测里拿不到，而这
//! 三句话恰恰是最容易写着写着就跑偏的地方：把「筛出 0 条」说成「没有数据」，
//! 性质就从「筛子太紧」变成了「平台没有这条」——一句话就把结论说反了。

use crate::shell::fmt_num;
use crate::ui::copy::board;
use crate::ui::copy::empty as text;
use leptos::prelude::*;

/// 第一段：为什么空。
pub(crate) const WHY_EMPTY: &str = text::WHY_EMPTY;

/// 第二段：空不等于数据没了。`{}` 处填目录条数——没有分母的「0」读起来像「没有」。
pub(crate) const NOT_LOST: &str = text::NOT_LOST;

/// 第三段：退路。按钮的文案（清除筛选）不写在这里，见组件。
pub(crate) const WAY_OUT: &str = text::WAY_OUT;

/// 只在「筛出 0 条」且「确实开着筛选」时显示。
///
/// 数据本身是空的（`data.json` 一条都没有）时也满足「0 条」，但那时候没有筛选
/// 可清，摆一个「清除筛选」按钮等于让人按一下、看着页面纹丝不动——那种情况该由
/// 上层自己说「这批数据是空的」，空状态不掺和。
pub(crate) fn should_show(total: usize, any_filter: bool) -> bool {
    total == 0 && any_filter
}

/// 把 `NOT_LOST` 里的 `{}` 换成条数。
///
/// 不再抄一遍格式串：`format!` 只吃字面量，常量传不进去；而为了让 `format!`
/// 能用就把这三句话再写一遍，等于文案有了两个来源——改一处忘一处时，页面上
/// 会出现两句不一样的话，没有任何测试会红。
pub(crate) fn not_lost(total: usize) -> String {
    NOT_LOST.replacen("{}", &fmt_num(total as u64), 1)
}

/// 空状态本体：替换整个目录列表，所以落在 `section.board` 里面。
///
/// 不加 `role="status"`：上面那行「筛出 0 条」已经在一个 live region 里，
/// 这里再挂一个，改一次筛选就读两遍——而屏幕阅读器用户恰恰是最依赖那行字的人。
#[component]
pub(crate) fn EmptyState(total: usize, on_clear: Callback<()>) -> impl IntoView {
    view! {
        <div class="empty">
            <p class="empty-why">{WHY_EMPTY}</p>
            <p class="empty-not-lost">{not_lost(total)}</p>
            <p class="empty-way-out">
                {WAY_OUT}
                <button class="linkbtn" on:click=move |_| on_clear.run(())>{board::CLEAR_FILTERS}</button>
            </p>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 三个常量就是页面上那三段，一条不多一条不少。
    #[test]
    fn three_lines_are_three_distinct_constants() {
        let lines = [WHY_EMPTY, NOT_LOST, WAY_OUT];
        assert_eq!(lines.len(), 3);
        for l in lines {
            assert!(!l.trim().is_empty(), "文案不能是空串");
            assert!(l.ends_with('。'), "每段都是完整的一句话：{l}");
        }
        assert_ne!(WHY_EMPTY, NOT_LOST);
        assert_ne!(NOT_LOST, WAY_OUT);
        assert_ne!(WHY_EMPTY, WAY_OUT);
    }

    /// 「筛出 0 条」与「数据没有了」是两件事。这组断言守的就是别把前者写成后者。
    #[test]
    fn copy_never_claims_the_data_is_gone() {
        for l in [WHY_EMPTY, NOT_LOST, WAY_OUT] {
            assert!(!l.contains("没有数据"), "空不等于数据没了：{l}");
            assert!(!l.contains("不存在"), "空不等于不存在：{l}");
        }
    }

    /// 只有「0 条 + 开着筛选」才出现。其余三种组合出现都是错的：
    /// 有数据时冒出来挡路，或者没筛选时给一个按了不起作用的按钮。
    #[test]
    fn zero_rows_with_a_filter_is_the_only_case() {
        assert!(should_show(0, true));
        assert!(!should_show(0, false), "没筛选就没有可清的东西");
        assert!(!should_show(25, true), "有数据时不许盖住列表");
        assert!(!should_show(1, false));
    }

    /// 第二段的数字来自 `{}` 那一处，且真的被替换掉了（漏替换会在页面上印出花括号）。
    #[test]
    fn not_lost_fills_the_count_into_the_same_constant() {
        assert_eq!(not_lost(500), NOT_LOST.replacen("{}", "500", 1));
        assert_eq!(not_lost(5000), NOT_LOST.replacen("{}", "5,000", 1));
        assert!(!not_lost(0).contains("{}"), "占位符必须被换掉");
        assert!(not_lost(0).contains('0'), "0 条也得印出数字，不能省成空");
    }
}
