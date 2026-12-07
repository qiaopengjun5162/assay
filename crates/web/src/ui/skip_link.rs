//! 跳过导航：键盘用户的第一站，也是全站唯一一处「跳过链接」标记。
//!
//! 为什么单独一个文件：目录一页 25 行，加上筛选条与页码条有六十来个焦点，一行行
//! Tab 过去没人受得了。所以每页的第一下 Tab 必须落在这里，按下去直接到 `main`。
//! 这条链上有三个东西必须同源——`href`、目标元素的 `id`、点击后聚焦的那个 id：
//! 三处各写一份字面量时，改一处忘了另一处会得到「点了没反应」，而页面不报错、
//! 单测也只测到自己那份字面量，只有真按下去的人才会撞上。所以 id 收敛成
//! [`MAIN_ID`]，链接由 [`skip_href`] 生成。
//!
//! 两件刻意的事，改之前先看：
//!
//! 1. **它是真链接（`href="#main"`），但点击不换 hash**。`#main` 会被路由解析成
//!    「回目录」，读者一按就被送回首页，比不跳还糟；所以 `prevent_default` 之后
//!    程序化聚焦。
//! 2. **标记排在 `header` 之前**。只靠 CSS 藏起来不算：标记在后面时 Tab 顺序仍然
//!    先过整条顶栏（`ui/navigation.rs` 的顺序测试钉这一条）。
//!
//! 长什么样、落点在哪、焦点环怎么画全在 `style/base/a11y.css`——这个文件只摆标记，
//! 一个颜色和坐标都不写。组件是通用的（[`SkipLink`] 收 `target` 与 `label`），
//! 页骨架用默认值那一份（[`SiteSkipLink`]）；将来给长正文加「跳到本节」时换 props
//! 就行，不必再抄一遍点击处理。

use crate::platform::focus;
use leptos::prelude::*;

/// 主内容的 id，同时也是跳过链接的目标。
///
/// `main` 的 `id` 与链接的 `href` 都从这里取：这个名字在标记里出现两次，
/// 写两次字面量就等于给「跳过去」留一条会静默失配的路。
pub(crate) const MAIN_ID: &str = "main";

/// 跳过链接的 `href`。带 `#` 才是链接，`prevent_default` 之后 hash 不生效。
pub(crate) fn skip_href(target: &str) -> String {
    format!("#{target}")
}

/// 通用跳过链接：一个真链接 + 一个「聚焦目标」的点击处理。
///
/// `target` 必须是一个带 `tabindex="-1"` 的元素 id，否则跳完焦点仍留在原处，
/// 「跳到了这一段」对键盘用户等于没发生。
#[component]
pub(crate) fn SkipLink(
    /// 目标元素 id，默认主内容。
    #[prop(default = MAIN_ID)]
    target: &'static str,
    /// 链接文案里要写清跳到哪，读者按之前就该知道。
    #[prop(default = "跳到主要内容")]
    label: &'static str,
) -> impl IntoView {
    view! {
        <a class="skip" href=skip_href(target) on:click=move |e| {
            e.prevent_default();
            focus::focus_by_id(target);
        }>{label}</a>
    }
}

/// 页骨架用的那一份：跳到最后的主要内容。
///
/// 单独留一个名字而不是让骨架直接写 `<SkipLink />`，是为了让「骨架里那条」
/// 在 `rg` 里有一个能搜到的锚点——顺序测试和走查断的都是它。
#[component]
pub(crate) fn SiteSkipLink() -> impl IntoView {
    view! { <SkipLink /> }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 渲染整条链接再读回字符串（同 `ui/navigation.rs`：executor 接住就丢）。
    struct DropExecutor;

    impl leptos::task::CustomExecutor for DropExecutor {
        fn spawn(&self, _f: std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>) {}
        fn spawn_local(&self, _f: std::pin::Pin<Box<dyn std::future::Future<Output = ()>>>) {}
        fn poll_local(&self) {}
    }

    fn html<V: IntoView + 'static>(f: impl FnOnce() -> V) -> String {
        let _ = leptos::task::Executor::init_local_custom_executor(DropExecutor);
        Owner::new().with(|| f().into_view().to_html())
    }

    fn css(path: &str) -> String {
        std::fs::read_to_string(format!("{}/style/{path}", env!("CARGO_MANIFEST_DIR"))).unwrap()
    }

    /// `href` 里带 `#`：没有它浏览器当成相对路径，跳转就落空。
    #[test]
    fn href_is_a_fragment() {
        assert_eq!(skip_href("main"), "#main");
        assert_eq!(skip_href("sec-3"), "#sec-3");
    }

    /// 默认那一份必须指向 `main` 且带可见文案：只有图标或只有 `#` 的空链接，
    /// 读者按下去之前不知道会发生什么。
    #[test]
    fn default_link_points_at_main_and_says_where_it_goes() {
        let out = html(|| view! { <SiteSkipLink /> });
        assert!(out.contains("class=\"skip\""), "没有 skip 类：{out}");
        assert!(
            out.contains(&format!("href=\"#{MAIN_ID}\"")),
            "默认目标不是 main：{out}"
        );
        assert!(
            out.contains("跳到主要内容"),
            "链接没有文案，键盘用户不知道它去哪：{out}"
        );
    }

    /// 通用组件：换 `target` 要真的换 `href`，文案也跟着换——
    /// 复制粘贴一份改错一个字段，就是给读者一个指向别处的「跳到本节」。
    #[test]
    fn props_steer_target_and_label() {
        let out = html(|| view! { <SkipLink target="sec-3" label="跳到本节" /> });
        assert!(out.contains("href=\"#sec-3\""), "target 没生效：{out}");
        assert!(out.contains("跳到本节"), "label 没生效：{out}");
    }

    /// 焦点基线只写在一处。三种颜色的字面值、环的粗细、跳转落点以前散在
    /// `base/reset.css`、`components/interactions.css`、`layout/shell.css`
    /// 三份里，改一处另两处照样编译，只是同一种按钮开始长出三种描边。
    #[test]
    fn focus_baseline_lives_only_in_a11y_css() {
        for (path, banned) in [
            ("base/reset.css", ":focus-visible"),
            // shell.css 只留一句指向，不再自己写 main:focus。
            ("layout/shell.css", "main:focus"),
        ] {
            let text = css(path);
            // 注释里点名不算实现：只看是否还有以它开头的选择器行。
            assert!(
                !text.lines().any(|l| l.starts_with(banned)),
                "{path} 里还有一条 {banned} 规则，焦点基线分了两处"
            );
        }
        let a11y = css("base/a11y.css");
        assert!(
            a11y.contains("main:focus"),
            "焦点基线里没有 main 的落点环——跳过去之后看不见自己落在哪"
        );
    }

    /// 「不看色也看得见」要落在形状上：`main:focus` 必须是粗一档的虚线，
    /// 并且贴盒内侧画（正 offset 会让 main 比视口宽，横向滚出一条）。
    #[test]
    fn main_focus_ring_is_shaped_not_just_colored() {
        let a11y = css("base/a11y.css");
        let at = a11y
            .find("\nmain:focus {")
            .expect("没有 main:focus 规则块（注释里提到它不算，得有真规则）");
        let rule = &a11y[at..a11y[at..]
            .find('}')
            .map(|i| at + i)
            .expect("main:focus 没闭合")];
        assert!(
            rule.contains("dashed"),
            "main 的环不是虚线，只靠颜色区分：{rule}"
        );
        assert!(
            !rule.contains("outline: none"),
            "main:focus 又把环关掉了：{rule}"
        );
        assert!(
            rule.contains("outline-offset: calc(") || rule.contains("outline-offset: -"),
            "环没有贴盒内侧，会撑出横向滚动条：{rule}"
        );
        // 颜色一律走 var(...)：这里写死一个色值，暗色主题下就再也没人跟着改。
        for line in a11y.lines() {
            let t = line.trim();
            if t.starts_with("/*") || t.is_empty() || !t.contains(':') {
                continue;
            }
            assert!(
                !t.split(':').nth(1).unwrap_or_default().contains('#'),
                "a11y.css 里有字面色值，颜色该走 tokens：{line}"
            );
        }
    }
}
