//! 内联 SVG 图标：零外链，随文字着色。
//!
//! 为什么不引图标库：图标字体与远程字体/CDN 都是**外链**——离线打开、内网演示、
//! 或者对方只存了单页 HTML 时，图标全部变成方框。而且外链字体还得为「这一页用了
//! 哪几个图标」付整包体积。写成常量返回内联 SVG，才有三件确定的事：
//! 离线可用、`currentColor` 跟着文字颜色走、读屏能整块跳过（`aria-hidden`）。
//!
//! 为什么路径要写死在一张表里：图标是装饰，但「同一件事用两个图标」会让人以为
//! 是两种东西（复制按钮一个用方框、一个用剪贴板）。表还让测试能一次查完
//! 「名字有没有重复」「路径有没有搬家时被复制串了」。

use leptos::prelude::*;

/// 一个图标：名字 + 24×24 视框里的 `d` 数据。
pub(crate) struct Icon {
    pub name: &'static str,
    pub path: &'static str,
}

/// 全部图标。这张表就是唯一出处：`markup` 查它，测试遍历它。
///
/// 统一按描边（stroke）画：线宽 2、圆头、`fill="none"`。混进一个实心图标，
/// 一行里就会显得比别的重一档，看起来像被选中了。
const ICONS: &[Icon] = &[
    Icon {
        name: "chevron-right",
        path: "M9 18l6-6-6-6",
    },
    Icon {
        name: "chevron-down",
        path: "M6 9l6 6 6-6",
    },
    Icon {
        name: "arrow-left",
        path: "M19 12H5M12 19l-7-7 7-7",
    },
    Icon {
        name: "arrow-right",
        path: "M5 12h14M12 5l7 7-7 7",
    },
    Icon {
        name: "external-link",
        path: "M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6M15 3h6v6M10 14L21 3",
    },
    Icon {
        name: "copy",
        path: "M9 9h11a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H9a2 2 0 0 1-2-2v-9a2 2 0 0 1 2-2zM5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1",
    },
    Icon {
        name: "check",
        path: "M20 6L9 17l-5-5",
    },
    Icon {
        name: "close",
        path: "M18 6L6 18M6 6l12 12",
    },
    Icon {
        name: "search",
        path: "M11 19a8 8 0 1 0 0-16 8 8 0 0 0 0 16zM21 21l-4.35-4.35",
    },
    Icon {
        name: "download",
        path: "M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4M7 10l5 5 5-5M12 15V3",
    },
    Icon {
        name: "alert",
        path: "M10.29 3.86L1.82 18a2 2 0 0 0 1.71 3h16.94a2 2 0 0 0 1.71-3L13.71 3.86a2 2 0 0 0-3.42 0zM12 9v4M12 17h.01",
    },
    Icon {
        name: "info",
        path: "M12 22a10 10 0 1 0 0-20 10 10 0 0 0 0 20zM12 16v-4M12 8h.01",
    },
    Icon {
        name: "clock",
        path: "M12 22a10 10 0 1 0 0-20 10 10 0 0 0 0 20zM12 6v6l4 2",
    },
    Icon {
        name: "shield-check",
        path: "M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10zM9 12l2 2 4-4",
    },
    Icon {
        name: "file-text",
        path: "M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8zM14 2v6h6M16 13H8M16 17H8M10 9H8",
    },
    Icon {
        name: "bar-chart",
        path: "M12 20V10M18 20V4M6 20v-6",
    },
];

/// 名字查不到时画的形状：一个点。
///
/// 不 panic 也不留空：空 SVG 会让版式看起来「图标没加载」，一个点则明确是
/// 「有东西但没这个图标」——名字拼错时肉眼能立刻发现，而不是当作样式问题查半天。
const MISSING: &str = "M12 12h.01";

/// 一段完整的 `<svg>`。名字查不到时退化成占位点。
///
/// 字符串由本文件拼出、只含表里的常量，不含用户输入，所以可以放心交给
/// `inner_html`——这也是为什么这里不引 `leptos::svg` 的逐节点写法：
/// 每个图标都手写一遍 `<svg>` 属性，改一处线宽要改十六处。
pub(crate) fn markup(name: &str) -> String {
    let d = ICONS
        .iter()
        .find(|i| i.name == name)
        .map_or(MISSING, |i| i.path);
    format!(
        r#"<svg viewBox="0 0 24 24" aria-hidden="true" focusable="false" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="{d}"/></svg>"#
    )
}

/// 内联图标组件。尺寸由 CSS 的 `.icon` 定（`1em`），颜色继承文字。
#[component]
pub(crate) fn Icon(name: &'static str) -> impl IntoView {
    view! { <span class="icon" inner_html=markup(name) /> }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 少于十二个就意味着「图标系统」还没建起来，视图只好继续用字符画箭头。
    #[test]
    fn at_least_twelve_icons() {
        assert!(
            ICONS.len() >= 12,
            "只登记了 {} 个图标，不够覆盖导航/状态/动作三类",
            ICONS.len()
        );
    }

    /// 名字是查找键：重复了后面那个永远取不到。
    #[test]
    fn names_are_unique_and_plain_ascii() {
        let mut seen = std::collections::BTreeSet::new();
        for i in ICONS {
            assert!(
                !i.name.is_empty() && i.name.chars().all(|c| c.is_ascii_lowercase() || c == '-'),
                "图标名 {:?} 不是小写连字符写法",
                i.name
            );
            assert!(seen.insert(i.name), "图标名 {} 出现了两次", i.name);
        }
    }

    /// 路径重复说明有人复制了一个图标忘了改形状：两个名字画同一个图，
    /// 页面上就变成「两种不同的东西长得一样」。
    #[test]
    fn paths_are_unique() {
        let mut seen = std::collections::BTreeMap::new();
        for i in ICONS {
            if let Some(prev) = seen.insert(i.path, i.name) {
                panic!("{} 与 {prev} 的路径逐字相同，复制时没改形状", i.name);
            }
        }
    }

    /// 装饰性图标必须对读屏隐身：否则读屏会念出一串没有语义的图形。
    #[test]
    fn markup_hides_from_screen_readers() {
        for i in ICONS {
            let m = markup(i.name);
            assert!(
                m.contains(r#"aria-hidden="true""#),
                "{} 的 svg 没有 aria-hidden",
                i.name
            );
            assert!(
                m.contains(r#"focusable="false""#),
                "{} 的 svg 能被 Tab 聚焦（IE/旧 Edge 的 svg 默认可聚焦）",
                i.name
            );
        }
    }

    /// 颜色只能来自 `currentColor`：写死颜色的话，深色模式与状态色都传不进来。
    #[test]
    fn markup_inherits_text_color() {
        let m = markup("chevron-right");
        assert!(
            m.contains(r#"stroke="currentColor""#),
            "描边不是 currentColor"
        );
        assert!(m.contains(r#"fill="none""#), "描边图标不该带填充色");
        for bad in [r##"stroke="#"##, r##"fill="#"##, "rgb(", "rgba("] {
            assert!(!m.contains(bad), "图标里写死了颜色：{bad}");
        }
    }

    /// 名字拼错要有东西可看、且不 panic —— 白屏最难查。
    #[test]
    fn unknown_icon_still_renders_a_shape() {
        let m = markup("no-such-icon");
        assert!(m.starts_with("<svg"), "缺图标时没返回 svg：{m}");
        assert!(m.contains(MISSING), "缺图标时应画占位点");
    }
}
