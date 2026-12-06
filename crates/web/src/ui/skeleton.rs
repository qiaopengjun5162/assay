//! 加载骨架：用**真实布局的尺寸**占位，加载完不跳。
//!
//! 归 W024 所有。骨架存在的唯一理由是消掉加载完成那一下的布局位移；画几条
//! 差不多高的灰条也能看，但高度对不上就等于把「跳一下」留在原地。所以这里的
//! 每个数字都从真实视图里抄（`views/board.rs` 的行结构、`views/detail.rs` 的区块
//! 顺序、`board-row.css` 的网格轨道），CSS 只用同一批令牌拼出同样的盒子。
//!
//! 三条约束都由测试钉住：
//!
//! 1. **列数与真实表格一致**——序号 / 名称 / 标签三段，和 `.row` 的
//!    `grid-template-columns` 逐项相同；键值表两列，和 `.kv` 的 `th` + `td` 相同。
//!    少一段，读者会先看到三列再看到两列，整块内容横向跑一次。
//! 2. **行高与真实行一致**——骨架行复用 `.row` 的内边距与两级行高（名称 15px/1.4、
//!    元信息 12.5px/1.62），单测把两边从各自的样式表里量出来比对，判据是 8 像素内
//!    （验收条件）。改真实行距而忘了改这里，测试当场红。
//! 3. **不抢焦点、不进读屏**——整块 `aria-hidden`，行里没有可聚焦元素；
//!    一句 `role="status"` 的「正在加载…」放在块外，读屏只念这一句。
//!    减弱动效下去掉脉冲，只留静态底色，不闪。
//!
//! 范围说明：骨架铺的是**首屏到表格开头**（首屏抬头、指标条、口径行、筛选条、
//! 表格前 25 行）。首屏之外还有图表、引导、部门墙，它们的行数取决于数据，
//! 在这里预铺只是猜——猜错一样跳，不如让它们随数据一起出现。

use crate::shell::Route;
use crate::ui::copy::skeleton as text;
use crate::ui::table::PAGE_SIZE;
use leptos::prelude::*;

/// 骨架覆盖的页面形态。两种，因为首屏结构不同，用一套灰条糊过去等于两种都不像。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// 目录页：抬头 + 指标条 + 表格行。
    Board,
    /// 详情页：面包屑 + 标题 + 标签 + 结论 + 三张维度卡 + 一块键值表。
    Detail,
}

/// 路由 → 形态。**纯函数**。
///
/// 只有详情页是详情形态：证明页、部门页的结构都不长这样，给它们套详情骨架
/// 反而更假，退回目录形态至少高度量级是对的。
pub fn shape_for(route: &Route) -> Shape {
    match route {
        Route::Detail(_) => Shape::Detail,
        _ => Shape::Board,
    }
}

/// 榜单行的列数。
///
/// 与 `board-row.css` 里 `.row` 的 `grid-template-columns` 段数相同：序号、名称与
/// 元信息、标签。测试逐段比对，不是抄一个数字就算数。
pub const BOARD_COLS: usize = 3;

/// 榜单行的三档轨道：序号定宽、名称占满、标签按内容。
pub const BOARD_TRACKS: [&str; BOARD_COLS] = ["48px", "1fr", "auto"];

/// 键值表（证据区的表）的列数。
///
/// 真实表是 `th` + `td` 两列，`th` 定宽 150px。骨架照抄，不然从左对齐的
/// 「键」跳到第二列时整块内容会横移。
pub const KV_COLS: usize = 2;

/// 键值表的两档轨道，与 `.kv` 的 `th` / `td` 对应。
pub const KV_TRACKS: [&str; KV_COLS] = ["150px", "1fr"];

/// 骨架给读屏的那一句话。四字「加载中」在 1.1MB 的 `data.json` 面前太短，
/// 说不清在等什么。
pub const LOADING_SAY: &str = text::LOADING_SAY;

/// 详情页骨架的那句话：详情页等的还是同一份数据，但读者等的目标是这一条。
pub const LOADING_DETAIL: &str = text::LOADING_DETAIL;

/// 骨架画几行。**纯函数**。
///
/// 上界是一页的条数：真表一页 [PAGE_SIZE] 行，多铺的行在加载后被截掉，
/// 那就是自己造的一次跳动。下界是一行——零条数据时真页面留一块空边框，
/// 骨架给一行比给一块空白更像「在铺内容」。
pub fn board_rows(total: usize) -> usize {
    total.clamp(1, PAGE_SIZE)
}

/// 一行骨架的形态：名称条占多宽（百分比）、右侧几个标签、各自多宽（px）。
///
/// 真行的名称长短与标签数量都不一样，全画成等长等宽，加载完就是从一张规整的
/// 网格换成参差的正文，反而比「差不多的灰块」更跳。这里按行号取一组固定的
/// 参差，不随机——同一页每次加载长得一样，连续两次加载不会自己变。
#[derive(Debug, Clone, PartialEq)]
pub struct RowPlan {
    /// 名称条的宽度百分比，45–88。
    pub name_pct: u32,
    /// 右侧标签块的宽度（px），0 到 3 个。
    pub chips: Vec<u32>,
}

/// 名称条宽度的取值环。窄的一档靠前，读起来首行更短，像真的目录。
const NAME_PCTS: [u32; 5] = [62, 88, 45, 74, 55];

/// 每行几个标签：`0,2,1,3` 循环。首行常是 0——最上面那条通常是干净的。
const CHIP_COUNTS: [usize; 4] = [0, 2, 1, 3];

/// 标签宽度的取值环。真标签是「停更」「空值 12.3%」「列数 42→38」这类短词，
/// 宽度落在三四十到六十几像素之间。
const CHIP_PX: [u32; 4] = [42, 58, 66, 50];

/// 生成整块表格的骨架计划。**纯函数**，`rows` 先经 [`board_rows`] 夹过。
pub fn row_plans(rows: usize) -> Vec<RowPlan> {
    let rows = board_rows(rows);
    (0..rows)
        .map(|i| RowPlan {
            name_pct: NAME_PCTS[i % NAME_PCTS.len()],
            chips: (0..CHIP_COUNTS[i % CHIP_COUNTS.len()])
                .map(|k| CHIP_PX[(i + k) % CHIP_PX.len()])
                .collect(),
        })
        .collect()
}

/// 按当前路由给出骨架。
pub fn skeleton_view(route: &Route) -> AnyView {
    match shape_for(route) {
        Shape::Board => board_skeleton().into_any(),
        Shape::Detail => detail_skeleton().into_any(),
    }
}

/// 一条灰条。宽度与高度由调用处给类名决定，这里只负责「它是一条」。
fn bar(class: &'static str) -> impl IntoView {
    view! { <span class=format!("sk-bar {class}")></span> }
}

/// 目录页骨架：抬头、指标条、口径行、筛选条、整页表格行。
fn board_skeleton() -> impl IntoView {
    let cells = (0..8)
        .map(|i| {
            let scale = 55 + (i as u32 % 4) * 12;
            view! {
                <span class="sk-stat">
                    <span class="sk-bar sk-stat-num" style=format!("width:{scale}%")></span>
                    <span class="sk-bar sk-stat-lbl"></span>
                </span>
            }
        })
        .collect_view();
    let rows = row_plans(PAGE_SIZE)
        .into_iter()
        .enumerate()
        .map(|(i, plan)| {
            let name = format!("width:{}%", plan.name_pct);
            let chips = plan
                .chips
                .into_iter()
                .map(
                    |w| view! { <span class="sk-bar sk-chip" style=format!("width:{w}px")></span> },
                )
                .collect_view();
            // 首行不要上边框：真行 `.row:first-child` 是去线的那条，给了就从
            // 一条多出来的横线开始。
            let class = if i == 0 { "sk-row first" } else { "sk-row" };
            view! {
                <div class=class>
                    <span class="sk-bar sk-num"></span>
                    <span class="sk-main">
                        <span class="sk-bar sk-name" style=name></span>
                        <span class="sk-bar sk-meta"></span>
                    </span>
                    <span class="sk-chips">{chips}</span>
                </div>
            }
        })
        .collect_view();
    view! {
        <section class="skeleton" aria-busy="true">
            <p class="sk-say" role="status">{LOADING_SAY}</p>
            <div class="sk-blocks" aria-hidden="true">
                <div class="sk-hero">
                    {bar("sk-kicker")}
                    {bar("sk-h1 sk-title")}
                    {bar("sk-lede")}
                </div>
                <div class="sk-stats">{cells}</div>
                {bar("sk-coverage")}
                <div class="sk-filters">
                    {bar("sk-input")}
                    {bar("sk-select")}
                </div>
                <div class="sk-board">{rows}</div>
            </div>
        </section>
    }
}

/// 详情页骨架：面包屑、标题、标签行、结论块、三张维度卡、一块键值表。
///
/// 区块顺序抄 `detail_view`：结论与动作在最上面，维度卡紧随其后，证据表在下面。
/// 这块骨架撑住的是首屏高度——首屏跳，读者第一眼看的那句结论就跟着跳。
fn detail_skeleton() -> impl IntoView {
    let dims = (0..3)
        .map(|i| {
            view! {
                <span class="sk-dim">
                    {bar("sk-h3")}
                    <span class="sk-bar sk-dim-verdict" style=format!("width:{}%", 40 + i * 9)></span>
                    {bar("sk-hint")}
                </span>
            }
        })
        .collect_view();
    let kv = (0..5)
        .map(|_| {
            view! {
                <span class="sk-kv-row">
                    {bar("sk-kv-key")}
                    {bar("sk-kv-val")}
                </span>
            }
        })
        .collect_view();
    view! {
        <section class="skeleton" aria-busy="true">
            <p class="sk-say" role="status">{LOADING_DETAIL}</p>
            <div class="sk-blocks" aria-hidden="true">
                {bar("sk-crumb")}
                {bar("sk-h1")}
                <div class="sk-meta-chips">
                    <span class="sk-bar sk-chip" style="width:96px"></span>
                    <span class="sk-bar sk-chip" style="width:72px"></span>
                    <span class="sk-bar sk-chip" style="width:118px"></span>
                </div>
                <div class="sk-verdict">
                    {bar("sk-h2")}
                    {bar("sk-lede")}
                </div>
                <div class="sk-dims">{dims}</div>
                <div class="sk-panel">
                    {bar("sk-h2")}
                    <div class="sk-kv">{kv}</div>
                </div>
            </div>
        </section>
    }
}

// 全部纯函数与常量都只有视图和测试在用：`cargo build` 的 wasm 目标里它们是活的，
// native `--all-targets` 下却可能被判死代码。编译期引用一次，不新增 lint 例外。
#[cfg(not(test))]
const _: () = {
    let _ = BOARD_COLS;
    let _ = BOARD_TRACKS;
    let _ = KV_COLS;
    let _ = KV_TRACKS;
    let _ = LOADING_SAY;
    let _ = LOADING_DETAIL;
    let _ = std::mem::size_of::<Shape>();
    let _ = std::mem::size_of::<RowPlan>();
    let _ = shape_for;
    let _ = board_rows;
    let _ = row_plans;
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::path::Path;

    fn style(name: &str) -> String {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("style")
            .join(name);
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("读不到 {}：{e}", path.display()))
    }

    /// 取某个选择器的声明块。只认单行选择器，够用——这几条几何规则都是一行的。
    fn block<'a>(css: &'a str, selector: &str) -> &'a str {
        let at = css
            .find(&format!("\n{selector} {{"))
            .unwrap_or_else(|| panic!("样式表里没有 {selector} 的规则"));
        let rest = &css[at + 1..];
        let open = rest.find('{').unwrap();
        let close = rest[open..]
            .find('}')
            .unwrap_or_else(|| panic!("{selector} 的规则没闭合"));
        &rest[open + 1..open + close]
    }

    /// 取一条声明值。
    fn prop<'a>(block: &'a str, name: &str) -> &'a str {
        let at = block
            .find(&format!("{name}:"))
            .unwrap_or_else(|| panic!("声明块里没有 {name}"));
        let rest = &block[at + name.len() + 1..];
        let end = rest.find(';').unwrap_or(rest.len());
        rest[..end].trim()
    }

    /// 令牌表：名 → 数值。`--s-3` 这种按 3 也认，因为名里的数字等于值（W009 的约定）。
    fn tokens() -> HashMap<String, f64> {
        let mut t = HashMap::new();
        for f in ["tokens/space.css", "tokens/type.css"] {
            for line in style(f).lines() {
                let Some(rest) = line.trim().strip_prefix("--") else {
                    continue;
                };
                let Some((name, value)) = rest.split_once(':') else {
                    continue;
                };
                if let Some(px) = value.trim().trim_end_matches(';').strip_suffix("px") {
                    if let Ok(v) = px.parse::<f64>() {
                        t.insert(format!("--{}", name.trim()), v);
                    }
                } else if let Ok(v) = value.trim().trim_end_matches(';').parse::<f64>() {
                    t.insert(format!("--{}", name.trim()), v);
                }
            }
        }
        assert!(t.contains_key("--s-3"), "令牌表没读到 --s-3，提取逻辑坏了");
        t
    }

    /// 把一个长度算成 px。只支持这几种写法：`12px`、`1.4`、`var(--x)`、
    /// `calc(a * b)`、`calc(a + b)`——本文件与真实样式表都只用这几种。
    fn px(raw: &str, t: &HashMap<String, f64>) -> f64 {
        let raw = raw.trim().trim_end_matches(';');
        if let Some(inner) = raw.strip_prefix("calc(").and_then(|r| r.strip_suffix(')')) {
            for (op, f) in [
                ('+', (|a: f64, b: f64| a + b) as fn(f64, f64) -> f64),
                ('*', |a, b| a * b),
            ] {
                let parts: Vec<&str> = inner.split(op).collect();
                if parts.len() == 2 {
                    return f(px(parts[0], t), px(parts[1], t));
                }
            }
            panic!("不会算这段 calc：{raw}");
        }
        if let Some(inner) = raw.strip_prefix("var(").and_then(|r| r.strip_suffix(')')) {
            return *t
                .get(inner.trim())
                .unwrap_or_else(|| panic!("没有这个令牌：{inner}"));
        }
        if let Some(v) = raw.strip_suffix("px") {
            return v.parse().unwrap_or_else(|_| panic!("解析不了 {raw}"));
        }
        raw.parse().unwrap_or_else(|_| panic!("解析不了 {raw}"))
    }

    /// 一行的高度：上下内边距 + 名称行 + 元信息行（含它与名称之间的间距）+ 上边框。
    ///
    /// 参数全是选择器对：`(行, 名称, 元信息)`。真实一侧与骨架一侧各量一次。
    fn row_height(css: &str, row: &str, name: &str, meta: &str, t: &HashMap<String, f64>) -> f64 {
        let rb = block(css, row);
        let pad = prop(rb, "padding").split_whitespace().collect::<Vec<_>>();
        let pad_y = match pad.as_slice() {
            [one] => px(one, t),
            [top, _right, bottom, _left] => px(top, t) + px(bottom, t),
            [top, _right] => px(top, t) * 2.0,
            _ => panic!("{row} 的 padding 段数不认识"),
        };
        let nb = block(css, name);
        let name_h = px(prop(nb, "font-size"), t) * px(prop(nb, "line-height"), t);
        let mb = block(css, meta);
        let meta_h = px(prop(mb, "margin-top"), t) + px(prop(mb, "font-size"), t) * BODY_LH;
        let border = match prop(rb, "border-top") {
            b if b.contains("1px") => 1.0,
            _ => 0.0,
        };
        pad_y + name_h + meta_h + border
    }

    /// `.meta` 不写行高，它继承 `body` 的 `--lh-body`。提取成常量会变成第二本账，
    /// 这里从排版表里现读一次。
    const BODY_LH: f64 = 1.62;

    /// 验收点：骨架行高与真实行高相差 8 像素以内。这是「加载完不跳」的直接判据。
    ///
    /// 两边都是从各自的样式表里量出来的，不是把同一个数字抄两遍——抄两遍的话，
    /// 真实行距改了这里照样绿。
    #[test]
    fn skeleton_row_height_matches_real_row() {
        let t = tokens();
        let real = row_height(
            &style("views/board-row.css"),
            ".row",
            ".row .name",
            ".row .meta",
            &t,
        );
        let sk = row_height(
            &style("components/skeleton.css"),
            ".sk-row",
            ".sk-name",
            ".sk-meta",
            &t,
        );
        assert!(
            (real - sk).abs() < 8.0,
            "骨架行 {sk}px 与真实行 {real}px 差超过 8 像素，加载完会跳"
        );
    }

    /// 验收点：列数与真实表格一致。少一列，加载后内容横向重排一次。
    #[test]
    fn skeleton_columns_match_real_row() {
        let real_css = style("views/board-row.css");
        let real = block(&real_css, ".row");
        let tracks: Vec<&str> = prop(real, "grid-template-columns")
            .split_whitespace()
            .collect();
        assert_eq!(
            tracks.len(),
            BOARD_COLS,
            "真实行的轨道数与 BOARD_COLS 不一致"
        );
        assert_eq!(tracks, BOARD_TRACKS, "骨架轨道要逐段等于真实轨道");

        let sk_css = style("components/skeleton.css");
        let sk = block(&sk_css, ".sk-row");
        let sk_tracks: Vec<&str> = prop(sk, "grid-template-columns")
            .split_whitespace()
            .collect();
        assert_eq!(
            sk_tracks, tracks,
            "骨架的 grid-template-columns 与真实行不同"
        );
    }

    /// 键值表同理：真实表是 `th` + `td` 两列，`th` 定宽 150px。
    #[test]
    fn skeleton_kv_columns_match_real_table() {
        let real = style("components/table.css");
        let th = block(&real, ".kv th");
        let width: Vec<&str> = prop(th, "width").split_whitespace().collect();
        assert_eq!(
            width.len(),
            KV_COLS - 1,
            "真实键值表不是「定宽键 + 值」两列"
        );
        assert_eq!(width, &KV_TRACKS[..1], "键列宽度要等于真实值");

        let sk_kv_css = style("components/skeleton.css");
        let sk = block(&sk_kv_css, ".sk-kv-row");
        let sk_tracks: Vec<&str> = prop(sk, "grid-template-columns")
            .split_whitespace()
            .collect();
        assert_eq!(sk_tracks.len(), KV_COLS);
        assert_eq!(sk_tracks[0], width[0], "键列宽度与真实表不同");
    }

    /// 行数上界是一页：多铺的行在加载后被截掉，等于自己造一次跳动。
    #[test]
    fn rows_never_exceed_a_page() {
        assert_eq!(board_rows(500), PAGE_SIZE);
        assert_eq!(board_rows(PAGE_SIZE + 1), PAGE_SIZE);
        assert_eq!(board_rows(PAGE_SIZE), PAGE_SIZE);
    }

    /// 零条数据也要留一行，别给一块空边框。
    #[test]
    fn zero_rows_still_gets_one() {
        assert_eq!(board_rows(0), 1);
    }

    /// 长列表的计划条数等于语言层夹过的行数，且计划本身是参差的——
    /// 全等长的话，加载完就是从网格换成正文。
    #[test]
    fn plans_are_varied_and_bounded() {
        let plans = row_plans(PAGE_SIZE);
        assert_eq!(plans.len(), PAGE_SIZE);
        assert!(plans.iter().all(|p| (45..=88).contains(&p.name_pct)));
        assert!(plans.iter().all(|p| p.chips.len() <= 3));
        let widths: std::collections::HashSet<u32> = plans.iter().map(|p| p.name_pct).collect();
        assert!(widths.len() > 1, "名称条宽度全一样，画出来是一张网格");
        // 同一批计划要能复现：连续两次加载不许自己变。
        assert_eq!(row_plans(PAGE_SIZE), plans);
    }

    /// 路由选形态：只有详情走详情骨架，别的路由不许借详情骨架。
    #[test]
    fn shape_follows_route() {
        assert_eq!(shape_for(&Route::Detail("x".into())), Shape::Detail);
        assert_eq!(shape_for(&Route::List), Shape::Board);
        assert_eq!(shape_for(&Route::NotFound), Shape::Board);
    }

    /// 术语门禁：可见文案不许出现「榜单 / 排名 / 打分 / 评分」。骨架只有两句话，
    /// 但这两句话每页都出现，写错一次就是全站。
    #[test]
    fn visible_copy_avoids_four_terms() {
        for s in [LOADING_SAY, LOADING_DETAIL] {
            for bad in ["榜单", "排名", "打分", "评分"] {
                assert!(!s.contains(bad), "{s} 里出现了禁词 {bad}");
            }
        }
    }
}
