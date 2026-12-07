//! 行密度三档：紧凑 / 标准 / 宽松（W027）。
//!
//! 500 行里有人要一屏看 40 条，有人要看得清。三档做成可记住的偏好，比替所有人
//! 选一个折中值更诚实——折中值对两头都不够用。
//!
//! 四条口径：
//!
//! 1. **只动行高与内距，不动字号**。字号一动，列宽、每行的字数、小标签的换行
//!    位置全跟着变；那已经是另一套排版，读者按过一次「紧凑」再点回来就对不上
//!    原来的样子。密度就是行与行之间的空气，只调这两样。
//! 2. **表格行与详情页的行共用同一组映射**。两处各自写一套内距时，在目录里选
//!    「宽松」、点进详情却还是老样子——档位看着生效，其实只生效了一半。
//!    映射只在 [`Density::row_pad`] 这一张表里，样式表 `components/density.css`
//!    按同一组值兑现，`tiers_match_the_stylesheet` 逐档对账。
//! 3. **认不得的值回标准档**。存储里的东西是上一个版本的代码写的，也可能是人手改的；
//!    页面绝不能因为一个字符串起不来，也不能停在半格行距上。
//! 4. **DOM 上落 `data-density`**。样式表只需一段 `html[data-density]` 前缀，
//!    不必给每一档各写一遍选择器；按下态与 DOM 是同一个值的两种投影，不存在
//!    「看着选中、量出来没变」。
//!
//! 归属：本文件是 W027 的全部实现（三档、映射、开关组件）。偏好的落盘与版本段
//! 归 `state::prefs`（W078）：那边把 `density` 登记成 schema 里的一个字段，
//! 这里只做「类型 ⇄ 规范写法」的翻译与 DOM 落地，键名不另抄一份。
//!
//! 默认档不写进存储：升级想换默认时，没主动选过的人才会跟着新默认走。

use crate::platform::dom;
use crate::state::prefs;
use leptos::prelude::*;

/// 偏好键（不带前缀）。完整键、版本段与校验都在 `state::prefs` 的 schema 里，
/// 这里只引它：键名抄一份，改名就会分叉。
pub const KEY: &str = prefs::DENSITY_KEY;

/// DOM 上的属性名。`html` 上只有这一个值，样式表认它。
pub const ATTR: &str = "data-density";

/// 组标签。读屏进入这一组时念的那句话，不写进视觉上。
pub const GROUP_LABEL: &str = "行密度（紧凑 / 标准 / 宽松）";

/// 一档密度。
///
/// 顺序即按钮顺序：标准在中间，左收右放，读者不用看字也知道两端各通向哪边。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Density {
    /// 一屏塞更多行，扫读用。
    Compact,
    /// 缺省。与没有这个功能之前逐像素同值（见 `standard_matches_the_old_geometry`）。
    Standard,
    /// 行与行拉开，逐条看用。
    Roomy,
}

/// 三档，顺序与按钮一致。
pub const DENSITIES: [Density; 3] = [Density::Compact, Density::Standard, Density::Roomy];

/// 缺省档。唯一一处「默认」——[`density`] 与 [`Density::coerce`] 都回落到它。
pub const DEFAULT: Density = Density::Standard;

impl Density {
    /// 落盘与 `data-density` 用的键。认回时的表就是这张，不另设字段。
    pub fn key(self) -> &'static str {
        match self {
            Density::Compact => "compact",
            Density::Standard => "standard",
            Density::Roomy => "roomy",
        }
    }

    /// 按钮上看得见的字。两个汉字，顶栏放得下。
    pub fn label(self) -> &'static str {
        match self {
            Density::Compact => "紧凑",
            Density::Standard => "标准",
            Density::Roomy => "宽松",
        }
    }

    /// 悬停 / 读屏补充说明：说的是「一行会怎样」，不是「字号会怎样」。
    pub fn title(self) -> &'static str {
        match self {
            Density::Compact => "一屏放更多行",
            Density::Standard => "默认行距",
            Density::Roomy => "行与行拉开一些",
        }
    }

    /// 行高的令牌名（`line-height` 用）。返回令牌名而不是像素值：
    /// 值只在 `tokens/type.css` 里定义一次，这里再抄一个 `1.62` 就多一份要同步的数。
    pub fn row_height(self) -> &'static str {
        match self {
            Density::Compact => "--lh-tight",
            Density::Standard => "--lh-snug",
            Density::Roomy => "--lh-body",
        }
    }

    /// 详情页那种 `<div>` 行的行高。
    ///
    /// 与 [`Self::row_height`] 分开是因为标准档在这里必须是 `inherit`：`.row` 原来
    /// 没有自己的行高，靠继承正文（`--lh-body`）；给它写 `--lh-snug` 会把行里的 chip
    /// 一起收紧，一屏看着比原来紧。两头的档才真的按行高收放。
    pub fn row_list_height(self) -> &'static str {
        match self {
            Density::Compact => "--lh-tight",
            Density::Standard => "inherit",
            Density::Roomy => "--lh-body",
        }
    }

    /// 表格格子的上下内距令牌名。
    pub fn row_pad(self) -> &'static str {
        match self {
            Density::Compact => "--p-6",
            Density::Standard => "--p-11",
            Density::Roomy => "--p-18",
        }
    }

    /// 详情页那种 `<div>` 行的上下内距令牌名。
    ///
    /// 与 [`Self::row_pad`] 同档不同值：格子本来就比整行窄一点（11 对 12），
    /// 拆成两条是为了标准档能逐字保下原来的 11 / 12，而不是把两处压成一个数
    /// 顺手改掉其中一处的既有几何。
    pub fn row_list_pad(self) -> &'static str {
        match self {
            Density::Compact => "--p-6",
            Density::Standard => "--s-3",
            Density::Roomy => "--p-18",
        }
    }

    /// 格子高度的下限令牌名。两头的档给 `auto`：紧凑要能压到 38px 以下，
    /// 宽松本来就会超过；标准留 38，与 `components/table.css` 的既有值一致。
    pub fn row_min(self) -> &'static str {
        match self {
            Density::Compact | Density::Roomy => "auto",
            Density::Standard => "--p-38",
        }
    }

    /// 认一个键。大小写敏感（写出去永远是小写，大写只可能来自人手改）。
    pub fn from_key(key: &str) -> Option<Density> {
        DENSITIES.into_iter().find(|d| d.key() == key)
    }

    /// 认一个键，认不得回标准档。
    pub fn coerce(key: &str) -> Density {
        Density::from_key(key).unwrap_or(DEFAULT)
    }

    /// 这一档该不该念成「已按下」。只跟当前值比，同一时刻恰好一档为 `"true"`。
    pub fn pressed(self, current: Density) -> &'static str {
        if self == current {
            "true"
        } else {
            "false"
        }
    }
}

/// 当前档位。没存过、存取不可用、值非法，一律标准档。
pub fn density() -> Density {
    Density::coerce(prefs::density())
}

/// 存下档位。`false` 表示这次没落盘（无痕窗口、配额满），当次会话照样生效。
pub fn set_density(d: Density) -> bool {
    prefs::set_density(d.key())
}

/// 把一档套到文档上。幂等：挂载与点选都会调，值相同。
///
/// 拿不到 `document` 就算了——native 单测走的就是这一条，不能因为没 DOM 就 panic。
pub fn apply(d: Density) {
    let Some(root) = dom::document().and_then(|d| d.document_element()) else {
        return;
    };
    if let Err(e) = root.set_attribute(ATTR, d.key()) {
        crate::platform::error::report("set_attribute(data-density)", &e);
    }
}

/// 落盘 + 立刻套用。落盘失败只是刷新后不记得，当次照样生效。
fn choose(cur: RwSignal<Density>, next: Density) {
    cur.set(next);
    set_density(next);
    apply(next);
}

/// 顶栏右端的三档开关。
///
/// 三个 `aria-pressed` 按钮而不是 `role="radio"`：不提交、没有表单语义，按下态
/// 读屏能直接念出来（与 `ui::theme::ThemeSwitch` 同一套理由）。
///
/// 挂载时先把偏好套上去。整套样式只引用两个令牌，重排的代价是一行的高度——
/// 比等一张表渲染完再套便宜，也不会让读者先看见一排挤着的行。
#[component]
pub fn DensitySwitch() -> impl IntoView {
    let cur = RwSignal::new(density());
    apply(cur.get_untracked());

    view! {
        <div class="dswitch" role="group" aria-label=GROUP_LABEL>
            {DENSITIES
                .into_iter()
                .map(|d| {
                    view! {
                        <button
                            class="dswitch-btn"
                            type="button"
                            data-density=d.key()
                            title=d.title()
                            aria-pressed=move || d.pressed(cur.get())
                            on:click=move |_| choose(cur, d)
                        >
                            {d.label()}
                        </button>
                    }
                })
                .collect_view()}
        </div>
    }
}

/// 只在单测里趟到的入口显式点名：改名会在这里当场编译失败，比留一条
/// `#[allow(dead_code)]` 省一次登记。
#[cfg(not(test))]
const _: () = {
    let _ = KEY;
    let _ = ATTR;
    let _ = GROUP_LABEL;
    let _ = DEFAULT;
    let _ = Density::row_pad;
    let _ = Density::row_height;
    let _ = Density::row_list_pad;
    let _ = Density::row_list_height;
    let _ = Density::row_min;
    let _ = Density::from_key;
    let _ = set_density;
};

#[cfg(test)]
mod tests {
    use super::*;

    const CSS: &str = include_str!("../../style/components/density.css");
    const TABLE_CSS: &str = include_str!("../../style/components/table.css");
    const BOARD_ROW_CSS: &str = include_str!("../../style/views/board-row.css");

    /// 取一个选择器后面的声明块，按大括号配平、不看缩进。
    ///
    /// 选择器后面紧跟的必须是 `{`（中间只许空白）才算命中：注释里也会提到选择器，
    /// 不然抓到的会是注释后面那一块的兄弟规则，而测试照样「通过」——量到的是别人的值。
    fn block(css: &str, selector: &str) -> String {
        let mut from = 0usize;
        loop {
            let at = css[from..]
                .find(selector)
                .map(|i| i + from)
                .unwrap_or_else(|| panic!("缺少选择器 {selector}"));
            let after = at + selector.len();
            let head = css[after..].find('{').unwrap_or(css.len() - after);
            if css[after..after + head].trim().is_empty() {
                let body = &css[after + head + 1..];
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
                panic!("{selector} 的块没有闭合");
            }
            from = after;
        }
    }

    fn decl(block: &str, var: &str) -> Option<String> {
        block.lines().map(str::trim).find_map(|l| {
            let rest = l.strip_prefix(&format!("{var}:"))?;
            Some(rest.trim().trim_end_matches(';').trim().to_string())
        })
    }

    /// 令牌名里的数字就是像素值（`--p-6` 是 6px）。
    fn pad_px(token: &str) -> u16 {
        token
            .rsplit('-')
            .next()
            .unwrap()
            .parse()
            .expect("令牌名尾段是数字")
    }

    /// 非法值与空串回标准档——存储里可能是上一版写的 `"cozy"`。
    #[test]
    fn unknown_keys_fall_back_to_standard() {
        for bad in ["", "cozy", "compact ", "COMPACT", "0"] {
            assert_eq!(
                Density::coerce(bad),
                Density::Standard,
                "坏值 {bad:?} 必须回标准档"
            );
        }
    }

    /// 三档的键必须互不相同，且能原样认回来：漏一个键，那一档就永远点不回来。
    #[test]
    fn keys_are_unique_and_round_trip() {
        let keys: Vec<&str> = DENSITIES.iter().map(|d| d.key()).collect();
        let mut uniq = keys.clone();
        uniq.sort_unstable();
        uniq.dedup();
        assert_eq!(uniq.len(), 3, "档位键重复：{keys:?}");
        for d in DENSITIES {
            assert_eq!(Density::from_key(d.key()), Some(d));
        }
    }

    /// 行高与内距的映射必须逐档唯一：两档落到同一个令牌，点它们就没区别。
    #[test]
    fn every_tier_maps_to_its_own_tokens() {
        let heights: Vec<&str> = DENSITIES.iter().map(|d| d.row_height()).collect();
        let list_heights: Vec<&str> = DENSITIES.iter().map(|d| d.row_list_height()).collect();
        let pads: Vec<&str> = DENSITIES.iter().map(|d| d.row_pad()).collect();
        let lists: Vec<&str> = DENSITIES.iter().map(|d| d.row_list_pad()).collect();
        for (name, set) in [
            ("行高", &heights),
            ("内距", &pads),
            ("详情行内距", &lists),
            ("详情行行高", &list_heights),
        ] {
            let mut u = set.clone();
            u.sort_unstable();
            u.dedup();
            assert_eq!(u.len(), 3, "{name}映射有重复：{set:?}");
        }
        assert!(
            pad_px(Density::Compact.row_pad()) < pad_px(Density::Roomy.row_pad()),
            "紧凑的表格内距必须比宽松小"
        );
        assert!(
            pad_px(Density::Compact.row_list_pad()) < pad_px(Density::Roomy.row_list_pad()),
            "紧凑的详情行内距必须比宽松小"
        );
    }

    /// 样式表必须逐档兑现 Rust 里的映射：两处各写一份时，改一边不会报错，
    /// 只会「这一段行高没变」——页面上看不出是漏了还是故意的。
    #[test]
    fn tiers_match_the_stylesheet() {
        for d in DENSITIES {
            let b = block(CSS, &format!("html[data-density=\"{}\"]", d.key()));
            assert_eq!(
                decl(&b, "--row-lh"),
                Some(format!("var({})", d.row_height())),
                "{} 档的行高令牌没兑现",
                d.key()
            );
            assert_eq!(
                decl(&b, "--row-list-lh"),
                Some(if d.row_list_height().starts_with("--") {
                    format!("var({})", d.row_list_height())
                } else {
                    d.row_list_height().to_string()
                }),
                "{} 档的详情行高没兑现",
                d.key()
            );
            assert_eq!(
                decl(&b, "--row-pad"),
                Some(format!("var({})", d.row_pad())),
                "{} 档的表格内距没兑现",
                d.key()
            );
            assert_eq!(
                decl(&b, "--row-list-pad"),
                Some(format!("var({})", d.row_list_pad())),
                "{} 档的详情行内距没兑现",
                d.key()
            );
            let want = if d.row_min() == "auto" {
                "auto".to_string()
            } else {
                format!("var({})", d.row_min())
            };
            assert_eq!(
                decl(&b, "--row-min"),
                Some(want),
                "{} 档的高度没兑现",
                d.key()
            );
        }
    }

    /// 标准档必须与没有这个功能之前逐字同值：不同值的话，一次改版就会把
    /// 所有没选过档位的人的表格悄悄挪一遍。
    #[test]
    fn standard_matches_the_old_geometry() {
        let td = block(TABLE_CSS, ".dtable tbody td");
        assert!(
            td.contains(&format!(
                "padding: var({}) var(--p-12)",
                Density::Standard.row_pad()
            )),
            "表格格子的上下内距变了：{td}"
        );
        assert!(
            td.contains(&format!("height: var({})", Density::Standard.row_min())),
            "格子高度的下限变了：{td}"
        );
        assert!(
            td.contains(&format!(
                "line-height: var({})",
                Density::Standard.row_height()
            )),
            "格子行高变了：{td}"
        );
        assert!(
            !block(BOARD_ROW_CSS, ".row").contains("line-height:"),
            "详情行自己有了行高，标准档的 inherit 就白写了"
        );
        let row = block(BOARD_ROW_CSS, ".row");
        assert!(
            row.contains(&format!(
                "padding: var({}) var(--s-4)",
                Density::Standard.row_list_pad()
            )),
            "详情行的上下内距变了：{row}"
        );
    }

    /// 文案里不许出现那四个词（目录相关文案的口径）。
    #[test]
    fn labels_avoid_the_four_words() {
        for d in DENSITIES {
            for s in [d.label(), d.title()] {
                for bad in ["榜单", "排名", "打分", "评分"] {
                    assert!(!s.contains(bad), "「{s}」里出现了「{bad}」");
                }
            }
        }
        for bad in ["榜单", "排名", "打分", "评分"] {
            assert!(!GROUP_LABEL.contains(bad));
        }
    }

    /// 恰好一档按下：两档同时 `"true"` 时读者分不出当前是哪一档。
    #[test]
    fn exactly_one_tier_is_pressed() {
        for cur in DENSITIES {
            let hit: Vec<Density> = DENSITIES
                .into_iter()
                .filter(|d| d.pressed(cur) == "true")
                .collect();
            assert_eq!(hit, vec![cur]);
        }
    }

    /// native 上没有存储：读回默认、写安静地失败，不许 panic。
    #[test]
    fn falls_back_to_standard_without_storage() {
        assert_eq!(density(), DEFAULT, "没有存储时必须是标准档");
        assert!(!set_density(Density::Roomy), "没有存储时写要安静地失败");
        assert_eq!(Density::coerce(""), density(), "空串与缺省必须同向");
    }

    /// 三档的写法与顺序必须与 `state::prefs` 的 schema 逐字一致：那边是落盘与
    /// 校验的唯一入口，这边是界面与样式表的唯一入口。两份写法错开时，按钮写进去
    /// 的值会被 `accept` 折成缺省——点哪一档都停在标准，而两边各自都「有测试」。
    #[test]
    fn keys_match_the_prefs_schema() {
        let mine: Vec<&str> = DENSITIES.iter().map(|d| d.key()).collect();
        assert_eq!(mine, prefs::DENSITIES, "档位写法与 schema 不一致");
        assert_eq!(
            DEFAULT.key(),
            prefs::DENSITY_DEFAULT,
            "缺省档与 schema 不一致"
        );
        assert_eq!(KEY, prefs::DENSITY_KEY, "偏好键与 schema 不一致");
    }
}
