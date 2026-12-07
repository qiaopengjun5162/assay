//! 章节滚动导航：读到哪儿、还能往下多少。
//!
//! 归 W070 所有。这里只放**纯判定**：当前章是哪一段、导航该不该出现、点击时
//! 该平滑还是瞬时。DOM 与事件交给接线任务——把浏览器 API 放在这里会让判定
//! 没法在 native 下测，而这三条恰好都是最容易写错的边界。
//!
//! 章节集合来自 `state::anchors::Section` 的白名单，这里不另造一份名字：
//! 地址栏 `?s=`、DOM id、导航链接三者必须是同一个字符串。

// 四条判定都还没有运行时调用方（视图接线尚未落地），整模块豁免；理由见
// `scripts/unsafe-allow-registry.txt`。
#![allow(dead_code)]

use crate::state::anchors::Section;

/// 少于三段就不显示导航：两段的页面一眼看全，侧栏只会挤占正文宽度。
pub fn should_show(section_count: usize) -> bool {
    section_count >= 3
}

/// 按滚动位置判定当前章。
///
/// `offsets` 是各章在文档里的顶端 Y，必须与 `sections` 同序、单调不减。
/// 取「顶端已经越过滚动线」的最后一章；一章都没越过就返回 0（页首）。
/// 用 0.01 像素的容差避免浮点抖动让刚滚到的那章在两章之间来回跳；容差必须是
/// 亚像素级，否则一整像素内的滚动就会提前把下一章点亮。
pub fn active_index(sections: &[Section], offsets: &[f64], scroll_y: f64) -> usize {
    if sections.is_empty() || offsets.len() != sections.len() {
        return 0;
    }
    let line = scroll_y + 0.01;
    let mut active = 0;
    for (i, &top) in offsets.iter().enumerate() {
        if top <= line {
            active = i;
        } else {
            break;
        }
    }
    active
}

/// 点击章节链接时的滚动方式。`true` 表示系统要求减弱动效，必须瞬时定位。
///
/// 返回的是策略名而不是副作用：测试能断言「开了减弱动效就绝不平滑」，
/// 而真正的滚动由 `state::anchors::scroll_to` 执行，两处不会各写一套判断。
pub fn scroll_mode(reduced_motion: bool) -> &'static str {
    if reduced_motion {
        "instant"
    } else {
        "smooth"
    }
}

/// 给一章生成导航链接。直接复用锚点白名单的 `href`，不在这里拼字符串。
pub fn href(section: Section, dataset_id: &str) -> String {
    section.href(dataset_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCROLLSPY_CSS: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/style/components/scrollspy.css"
    );
    const MAIN_CSS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/style/main.css");
    const MOTION_CSS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/style/tokens/motion.css");

    #[test]
    fn short_pages_do_not_show_navigation() {
        assert!(!should_show(0));
        assert!(!should_show(2));
        assert!(should_show(3));
        assert!(should_show(Section::ALL.len()));
    }

    #[test]
    fn active_section_follows_scroll_position() {
        // 七章依次落在 0 / 400 / 900 / 1600 / 2400 / 3200 / 4000，每章前后各判一次。
        let offsets = [0.0, 400.0, 900.0, 1600.0, 2400.0, 3200.0, 4000.0];
        let sections = Section::ALL;
        for (y, want) in [
            (0.0, 0),
            (399.0, 0),
            (400.0, 1),
            (899.0, 1),
            (900.0, 2),
            (1600.0, 3),
            (2399.0, 3),
            (2400.0, 4),
            (3200.0, 5),
            (3999.0, 5),
            (4000.0, 6),
            (9999.0, 6),
        ] {
            assert_eq!(active_index(&sections, &offsets, y), want, "scroll_y={y}");
        }
    }

    #[test]
    fn malformed_offsets_fall_back_to_first_section() {
        assert_eq!(active_index(&Section::ALL, &[10.0], 500.0), 0);
        assert_eq!(active_index(&[], &[], 500.0), 0);
    }

    #[test]
    fn reduced_motion_never_uses_smooth_scroll() {
        assert_eq!(scroll_mode(true), "instant");
        assert_eq!(scroll_mode(false), "smooth");
    }

    #[test]
    fn links_come_from_the_anchor_whitelist() {
        let evidence_href = href(Section::Evidence, "abc+1/=");
        assert_eq!(evidence_href, "#/detail/abc%2B1%2F%3D?s=d-evidence");
        for section in Section::ALL {
            assert_eq!(
                href(section, "x"),
                format!("#/detail/x?s={}", section.key()),
                "导航链接必须和地址栏锚点逐字一致"
            );
        }
    }

    #[test]
    fn css_honors_reduced_motion_and_is_imported() {
        let css = std::fs::read_to_string(SCROLLSPY_CSS).expect("读取 scrollspy.css 失败");
        assert!(
            css.contains(".scrollspy a[aria-current=\"true\"]"),
            "缺少当前章高亮"
        );
        assert!(
            css.contains("@media (prefers-reduced-motion: reduce)"),
            "导航自身的过渡也必须尊重减弱动效"
        );
        let main = std::fs::read_to_string(MAIN_CSS).expect("读取 main.css 失败");
        assert!(
            main.contains("./components/scrollspy.css"),
            "样式表没接进 main.css"
        );
        let motion = std::fs::read_to_string(MOTION_CSS).expect("读取 motion.css 失败");
        assert!(
            motion.contains("scroll-behavior: auto"),
            "平滑滚动必须由全局减弱动效规则压住，不能在导航里另写一份"
        );
    }
}
