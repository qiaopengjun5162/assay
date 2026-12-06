//! 分页：纯函数，能在 native 下单测。
//!
//! 实现留在这里，**入口搬到 `ui::table`**（视图只 import 表格，不直接引本模块）：
//! 页码夹取、列宽、顺序三件事一个入口，表格与分页条才不至于各有一套边界规则。
//! 本模块对外只经 `ui::table` 的 `pub use` 暴露，别处不要写 `crate::pager::`。
//!
//! 三处列表共用同一套算法：目录（前 500 名）、部门索引（2,500 个部门）、
//! 证明索引（391 条）。三个数差三个量级，所以「一页 25 条、多页收窗口」这两条
//! 规则不能各写一份——部门索引 100 页，目录 20 页，收窗口的阈值对两者都成立。
//!
//! 分页的错几乎都是「差一」型：末页少一条、跨页重复一条、页码越界返回空表。
//! 这类错在浏览器里要翻到第 20 页才看得见，抽成纯函数就能当场证完——
//! 「所有页首尾相接，正好覆盖原列表一次」，见 `every_row_lands_on_exactly_one_page`。
//!
//! 口径提醒：分页切的只是**已发布的行**，不改任何统计分母。
//! 全量 24,322 仍是 `Data::total` 与检查项命中数的分母，两个数在页面上分开写。

/// 每页条数。
///
/// 取 25 的两个理由：一行约 64px，25 行约一屏半——翻页时不必长滚；
/// 500 条正好切成 20 页，页码条在手机上也不会挤成两行。
pub const PAGE_SIZE: usize = 25;

/// 页码条上最多直接放几个数字。超过就不铺开，改成窗口 + 跳页下拉。
///
/// 500 条按 25 一条切出来正好 20 页：全铺开是 20 个按钮，1080px 的容器放不下，
/// 手机上会折成三行。所以「少页全铺、多页收窗口」——读者仍然能一把跳到任意页，
/// 靠的是下面那个跳页下拉，不是靠数按钮。
pub const MAX_NUMBERS: usize = 8;

/// 总页数。0 条 = **0 页**，不是 1 页——「第 1 页 / 共 0 页」是自相矛盾的，
/// 而且会让「没有结果」看起来像「有结果只是没显示」。
pub fn page_count(total: usize) -> usize {
    total.div_ceil(PAGE_SIZE)
}

/// 把任意页码夹进 `[1, 页数]`。
///
/// 夹而不报错：榜单会随筛选变短，读者停在 12 页时把筛选放宽到只剩 3 页，
/// 该看到末页而不是一片空白。0 页时返回 1（页码从 1 起，没有第 0 页）。
pub fn clamp_page(page: usize, total: usize) -> usize {
    let pages = page_count(total);
    page.clamp(1, pages.max(1))
}

/// 该页对应的半开区间 `[start, end)`；`start == end` 表示这页没有数据。
pub fn bounds(total: usize, page: usize) -> (usize, usize) {
    let p = clamp_page(page, total);
    let start = (p - 1).saturating_mul(PAGE_SIZE).min(total);
    (start, (start + PAGE_SIZE).min(total))
}

/// 取某一页：返回「这一页首行的全局下标」和该页切片。
///
/// 下标和切片由同一个 `bounds` 给出，不允许调用点各算一遍——行首序号写在
/// `start + i`、切片却从别处切，就是「页码跳到第 2 页、序号还从 1 开始」的来历。
pub fn slice<T>(items: &[T], page: usize) -> (usize, &[T]) {
    let (start, end) = bounds(items.len(), page);
    (start, &items[start..end])
}

/// 页码条：少页全铺；多页只留首页、末页、当前页左右各一页，断开处插 `None` 当省略号。
///
/// 窗口化之后必须配跳页下拉（见 `needs_jump`），否则从第 1 页根本去不了第 5 页
/// ——只能一页页点「下一页」。这是窗口化最容易漏掉的一半。
pub fn page_links(page: usize, pages: usize) -> Vec<Option<usize>> {
    if pages == 0 {
        return Vec::new();
    }
    let cur = page.clamp(1, pages);
    if pages <= MAX_NUMBERS {
        return (1..=pages).map(Some).collect();
    }
    let mut keep = vec![1, pages, cur];
    if cur > 1 {
        keep.push(cur - 1);
    }
    if cur < pages {
        keep.push(cur + 1);
    }
    keep.sort_unstable();
    keep.dedup();

    let mut out = Vec::with_capacity(keep.len() + 2);
    for (i, &p) in keep.iter().enumerate() {
        if i > 0 && p > keep[i - 1] + 1 {
            out.push(None);
        }
        out.push(Some(p));
    }
    out
}

/// 页码条收成窗口时，必须给一个能直达任意页的入口。
pub fn needs_jump(pages: usize) -> bool {
    pages > MAX_NUMBERS
}

// ---------------------------------------------------------------------------
// 三种「没有数据」的态：空数据 / 读取失败 / 页码越界。
//
// 三者都说「没有」，但**原因不同、下一步动作也不同**。把它们都写成「0 条」或干脆
// 不显示，读者只会得到同一个错误结论：「这里没问题」。而「0 条」本身从来不是结论，
// 可能是筛得太窄、可能是这一批本就没有、也可能根本没读到——这三种必须分开说。
//
// 文案抽成纯函数放在这里：页面上写的就是测试里断言的那一句，不会各写一份然后分叉。
// ---------------------------------------------------------------------------

/// 空态：确实读到了数据，但这一屏没有任何行。
///
/// 返回 `(标题, 说明)`。说明里**必须**带「不代表」这个限定语——「0 条」不能读成
/// 「数据没问题」。调用方把两段一起渲染即可，不要自己再拼一句结论。
pub fn empty_state_notice() -> (&'static str, &'static str) {
    (
        "这里没有可显示的数据",
        "这一屏没有任何记录。没有数据不代表数据没问题——可能是筛选太窄、这一批本就没有，\
         也可能是取数时就为空；请先确认筛选条件和数据来源，再下结论。",
    )
}

/// 读取失败：**根本没读到**，与「读到了但没有」是两码事。
///
/// `detail` 是具体原因（网络、HTTP 状态、JSON 结构……）。带上它读者才知道能不能
/// 靠重试解决、该去找谁；只写一句「加载失败」等于没说。句子里显式保留
/// 「没读到，不是没有」——这是这一态唯一要防的误读。
pub fn load_failed_notice(detail: &str) -> String {
    format!("没读到，不是没有：{detail}。这不是「还在加载」，是这一次真的没读到。")
}

/// 页码越界：请求的页 > 实际页数时，给一条**可执行**的信息（共几页、实际显示哪页）。
///
/// 在范围内返回 `None`，调用方不必自己再判一遍。`total == 0`（0 页）时，任何页号都
/// 算越界并返回 `Some`：「`?p=3` 落在一个空目录上」必须显示「共 0 页」，
/// 而不是被静默夹成第 1 页、看起来像有内容。
pub fn out_of_range_notice(page: usize, total: usize) -> Option<String> {
    let pages = page_count(total);
    if (1..=pages).contains(&page) {
        return None;
    }
    if pages == 0 {
        return Some(format!(
            "页码超出范围：你要第 {page} 页，实际共 0 页（没有任何数据；空不等于没问题）。"
        ));
    }
    let shown = page.clamp(1, pages);
    Some(format!(
        "页码超出范围：你要第 {page} 页，实际共 {pages} 页；已为你显示第 {shown} 页。"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 榜单现实规模：500 条发布行。
    const BOARD: usize = 500;

    #[test]
    fn page_count_rounds_up_not_down() {
        assert_eq!(page_count(0), 0, "空榜没有页");
        assert_eq!(page_count(1), 1);
        assert_eq!(page_count(PAGE_SIZE), 1, "正好一页不能算两页");
        assert_eq!(page_count(PAGE_SIZE + 1), 2, "多一条也要多一页");
        assert_eq!(page_count(BOARD), 20);
    }

    #[test]
    fn every_row_lands_on_exactly_one_page() {
        // 这才是分页的核心不变量：把所有页拼起来 == 原列表，不重不漏。
        // 只测 500 一条不够——末页短、整页、单条三种形态都得覆盖。
        for total in [0usize, 1, 24, 25, 26, 49, 50, 51, BOARD, BOARD + 1] {
            let mut seen = vec![0usize; total];
            for p in 1..=page_count(total) {
                let (start, end) = bounds(total, p);
                assert!(
                    start <= end && end <= total,
                    "区间越界：total={total} p={p}"
                );
                for slot in seen.iter_mut().take(end).skip(start) {
                    *slot += 1;
                }
            }
            assert!(
                seen.iter().all(|&n| n == 1),
                "total={total} 有行没覆盖到或被两页同时收下：{seen:?}"
            );
        }
    }

    #[test]
    fn slice_reports_the_global_index_of_its_first_row() {
        // 行首序号靠 start，切片靠同一个 start：两处必须同源。
        let items: Vec<usize> = (0..500).collect();
        let (start, here) = slice(&items, 2);
        assert_eq!(start, 25, "第 2 页首行的全局序号是 26，下标是 25");
        assert_eq!(here.len(), PAGE_SIZE);
        assert_eq!(here[0], 25, "切片首元素必须就是 start 那个");
        // 末页短于整页，且不从别处补
        let (start, here) = slice(&items, 20);
        assert_eq!((start, here.len()), (475, 25));
        // 空列表：0 页，任何时候都切出一段空的
        let (start, here) = slice::<usize>(&[], 3);
        assert_eq!((start, here.len()), (0, 0));
    }

    #[test]
    fn slices_concatenate_back_to_the_original_list() {
        for total in [0usize, 1, 25, 26, 391, BOARD] {
            let items: Vec<usize> = (0..total).collect();
            let mut joined = Vec::new();
            for p in 1..=page_count(total) {
                let (start, here) = slice(&items, p);
                assert_eq!(
                    start,
                    joined.len(),
                    "total={total} p={p} 的起点接不上前一页"
                );
                joined.extend_from_slice(here);
            }
            assert_eq!(joined, items, "total={total} 拼不回原列表");
        }
    }

    #[test]
    fn last_page_is_short_and_not_padded() {
        let (start, end) = bounds(26, 2);
        assert_eq!((start, end), (25, 26), "末页只放剩下的那条，不补齐 25 条");
        let (start, end) = bounds(BOARD, 20);
        assert_eq!((start, end), (475, 500));
    }

    #[test]
    fn page_below_one_and_past_end_are_clamped() {
        // 0 页不是「第 0 页」，而是第 1 页当然为空
        assert_eq!(bounds(0, 1), (0, 0));
        assert_eq!(clamp_page(0, BOARD), 1);
        // 停在第 12 页时把筛选收窄到 30 条：应落到第 2 页，而不是空白
        assert_eq!(clamp_page(12, 30), 2);
        assert_eq!(clamp_page(99, BOARD), 20);
    }

    #[test]
    fn empty_list_has_zero_pages_and_no_links() {
        assert_eq!(bounds(0, 1), (0, 0));
        assert!(page_links(1, 0).is_empty(), "没有页就没有页码条");
    }

    #[test]
    fn page_links_keep_first_and_last() {
        let links = page_links(10, 20);
        assert_eq!(links.first(), Some(&Some(1)));
        assert_eq!(links.last(), Some(&Some(20)));
        // 首页与当前页之间断开 → 中间一个省略号
        assert_eq!(
            links,
            vec![Some(1), None, Some(9), Some(10), Some(11), None, Some(20)]
        );
    }

    #[test]
    fn page_links_have_no_gap_when_pages_are_few() {
        // 5 页全展开，一个省略号都不该有
        assert_eq!(
            page_links(3, 5),
            vec![Some(1), Some(2), Some(3), Some(4), Some(5)]
        );
        // 阈值本身也算「少页」，照样全铺
        let eight: Vec<Option<usize>> = (1..=MAX_NUMBERS).map(Some).collect();
        assert_eq!(page_links(1, MAX_NUMBERS), eight);
        assert_eq!(page_links(MAX_NUMBERS, MAX_NUMBERS), eight);
    }

    #[test]
    fn page_links_window_hides_the_middle_but_keeps_the_ends() {
        // 20 页、停在第 1 页：能点 1、2、末页；中间的页靠跳页下拉去
        assert_eq!(page_links(1, 20), vec![Some(1), Some(2), None, Some(20)]);
        // 停在第 10 页：两侧各留一页，首末页可达
        assert_eq!(
            page_links(10, 20),
            vec![Some(1), None, Some(9), Some(10), Some(11), None, Some(20)]
        );
        assert!(needs_jump(20), "收成窗口就必须给跳页入口");
        assert!(!needs_jump(MAX_NUMBERS), "全铺开时不需要多余的下拉");
    }

    #[test]
    fn page_links_mark_the_current_page_exactly_once() {
        for (cur, pages) in [(1, 20), (2, 20), (19, 20), (20, 20), (1, 1), (3, 4)] {
            let marks = page_links(cur, pages)
                .into_iter()
                .filter(|l| *l == Some(cur))
                .count();
            assert_eq!(marks, 1, "当前页 {cur}/{pages} 应恰好出现一次");
        }
    }

    /// 空态文案不能把「0 条」说成「没问题」。
    #[test]
    fn empty_state_never_reads_as_all_clear() {
        let (title, body) = empty_state_notice();
        let text = format!("{title}{body}");
        assert!(
            text.contains("不代表"),
            "空态必须带「不代表」限定语，否则会被读成结论：{text}"
        );
        for lie in ["一切正常", "无异常", "可以放心"] {
            assert!(
                !text.contains(lie),
                "空态出现了把「空」读成结论的措辞「{lie}」：{text}"
            );
        }
    }

    /// 读取失败必须说「没读到」，而不是「没有」。
    #[test]
    fn load_failure_says_not_read_not_absent() {
        let text = load_failed_notice("服务器返回 HTTP 404");
        assert!(text.contains("没读到"), "失败态没说清没读到：{text}");
        assert!(
            text.contains("不是没有"),
            "失败态必须区分「没读到」和「没有」：{text}"
        );
        assert!(
            text.contains("HTTP 404"),
            "要带上具体原因，读者才知道能不能重试：{text}"
        );
        assert!(!text.contains("一切正常"), "失败态不能显得一切正常：{text}");
    }

    /// 页码越界要报「共几页、实际显示哪页」，在范围内则不打扰。
    #[test]
    fn out_of_range_page_is_reported_with_total_pages() {
        // 500 条 = 20 页，第 21 页越界
        let msg = out_of_range_notice(21, 500).expect("越界必须给文案");
        assert!(msg.contains("页码超出范围"), "{msg}");
        assert!(
            msg.contains("共 20 页"),
            "必须报出总页数，读者才知道能翻到哪：{msg}"
        );
        // 在范围内：不显示越界提示
        assert_eq!(out_of_range_notice(20, 500), None);
        assert_eq!(out_of_range_notice(1, 500), None);
        // 空目录（0 页）：任何页号都越界，且必须说出「共 0 页」
        let msg = out_of_range_notice(3, 0).expect("空目录上任何页都越界");
        assert!(msg.contains("共 0 页"), "{msg}");
        assert!(msg.contains("页码超出范围"), "{msg}");
        // 0 页没有第 1 页：p=1 也要如实报越界，而不是假装有内容
        assert!(
            out_of_range_notice(1, 0).is_some(),
            "0 页时第 1 页同样越界，不能静默夹成「有数据」"
        );
    }
}
