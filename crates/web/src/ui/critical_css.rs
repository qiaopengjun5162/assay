//! 首屏关键样式（W087）：`index.html` 里那段内联 `<style id="critical">` 的对账。
//!
//! 样式表被拆成几十个文件后，首屏要等一串请求才上色——所以关键的那几条规则内联进
//! 页面。内联的代价是「同一件事有两个副本」，而副本最难的从来不是写，是**之后**：
//! 改源样式的人不会记得这里还有一份。所以这里不放「大概像」的判断，只有一条判据——
//!
//!   **内联块是正式样式表的子集，逐条相等。**
//!
//! 块里每段前的 `/*s:<相对路径>*/` 是出处：每条声明都得在那一份文件的同一个选择器底下
//! 原样存在（空白归一后比）。改源样式而不同步这里、或者在块里现编一个颜色/尺寸，单测
//! 当场红。与 `lean/FiresSpec.lean` 对实现字面量的做法同一个理由：规格侧刻意复制阈值，
//! 再用 parity 门禁钉住相等——引用实现的常量，规格就退化成「实现和自己相等」。
//!
//! 另外钉住三件容易无声坏掉的事：
//!
//! 1. **体积上限**：内联的东西每一字节都进了首屏 HTML，超了就从骨架保真度里砍，
//!    而不是让它慢慢长回一整份样式表。
//! 2. **不许依赖外部令牌**：块里 `var(--x)` 用到的令牌必须在块内定义过。少一个就是
//!    首帧拿到 `var()` 兜底（等于没有这条声明），而 `main.css` 一到又自己好了——
//!    这种错在浏览器里看不出来，只有对着源码数才数得到。
//! 3. **顺序与非阻塞加载**：内联必须排在首帧配色脚本之后（先定档再画第一笔）、
//!    `main.css` 之前，且在 `<head>` 里；`main.css` 自身改成 `media="print"` +
//!    `onload` 非阻塞，`<noscript>` 里留一份阻塞版本。

/// 内联关键样式的字节上限。4 KB 之内一条 TCP 往返都省得下来，再大就说明该留的没留、
/// 不该留的想全搬。
pub const MAX_BYTES: usize = 4096;

#[cfg(not(test))]
const _: () = {
    let _ = MAX_BYTES;
};

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = include_str!("../../index.html");
    const STYLE_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/style");

    /// 空白归一：内联块一行一条规则，源样式表是分行缩进的，比的是内容不是排版。
    ///
    /// 括号内侧的空白一并去掉——源样式把长值（渐变、字体栈）折行时，
    /// 折出来的正是 `linear-gradient(\n  90deg` 这一种，不归一会把排版当成内容。
    fn squash(s: &str) -> String {
        s.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .replace("( ", "(")
            .replace(" )", ")")
    }

    /// 取 `selector` 后面的大括号块（按大括号配平）。`charts::heatmap` 与 `ui::theme`
    /// 的测试同一个写法，不认缩进。
    fn block(css: &str, selector: &str) -> String {
        let mut from = 0usize;
        loop {
            let start = css[from..]
                .find(selector)
                .map(|i| i + from)
                .unwrap_or_else(|| panic!("源样式里没有选择器 {selector}"));
            let after = start + selector.len();
            let head = css[after..].find('{').unwrap_or(0);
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
                panic!("选择器 {selector} 的块没有闭合");
            }
            from = after;
        }
    }

    /// 内联块的正文本。
    fn critical() -> &'static str {
        let open = PAGE
            .find("<style id=\"critical\">")
            .expect("页面里没有内联关键样式块")
            + "<style id=\"critical\">".len();
        let close = PAGE[open..].find("</style>").expect("内联块没有闭合");
        &PAGE[open..open + close]
    }

    /// 一条内联规则：出处文件、外层 at-rule（如 `@media (...)`，没有就是空）、
    /// 选择器、声明正文。
    struct Rule {
        src: String,
        at: String,
        sel: String,
        body: String,
    }

    fn parse(sel_text: &str, src: &str, at: &str, out: &mut Vec<Rule>) {
        let mut i = 0usize;
        let bytes = sel_text.as_bytes();
        while i < bytes.len() {
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            let sel_at = i;
            let mut depth = 0usize;
            let mut body_at = None;
            while i < bytes.len() {
                match bytes[i] {
                    b'{' if depth == 0 => {
                        body_at = Some(i);
                        break;
                    }
                    b'{' => depth += 1,
                    b'}' => depth = depth.saturating_sub(1),
                    _ => {}
                }
                i += 1;
            }
            let Some(body_at) = body_at else { break };
            let sel = squash(&sel_text[sel_at..body_at]);
            let mut d = 1usize;
            let mut j = body_at + 1;
            while j < bytes.len() {
                match bytes[j] {
                    b'{' => d += 1,
                    b'}' => {
                        d -= 1;
                        if d == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
            assert!(d == 0, "内联规则 {sel} 没有闭合");
            let body = &sel_text[body_at + 1..j];
            if body.contains('{') {
                let nested = if at.is_empty() {
                    sel.clone()
                } else {
                    format!("{at} {sel}")
                };
                parse(body, src, &nested, out);
            } else {
                out.push(Rule {
                    src: src.to_string(),
                    at: at.to_string(),
                    sel,
                    body: squash(body),
                });
            }
            i = j + 1;
        }
    }

    /// 按 `/*s:<路径>*/` 切段并解析成规则。
    fn rules() -> Vec<Rule> {
        let css = critical();
        let mut out = Vec::new();
        let first = css.find("/*s:").unwrap_or(css.len());
        // 标记之前的内容没有出处，留给断言去抓。
        parse(&css[..first], "", "", &mut out);
        let mut rest = &css[first..];
        while let Some(open) = rest.find("/*s:") {
            let after = &rest[open + 4..];
            let close = after.find("*/").expect("出处标记没有闭合");
            let src = after[..close].trim();
            rest = &after[close + 2..];
            let end = rest.find("/*s:").unwrap_or(rest.len());
            parse(&rest[..end], src, "", &mut out);
            rest = &rest[end..];
        }
        assert!(!out.is_empty(), "内联块里没有规则");
        out
    }

    /// 每条声明都能在出处文件的同一个选择器下原样找到。
    ///
    /// 这是整条约束的落点：内联允许多一份，不允许说源样式没说的话。
    #[test]
    fn every_inline_declaration_exists_in_its_source() {
        for rule in rules() {
            assert!(!rule.src.is_empty(), "规则 {} 前面没有出处标记", rule.sel);
            let path = format!("{STYLE_DIR}/{}", rule.src);
            let css = squash(
                &std::fs::read_to_string(&path)
                    .unwrap_or_else(|e| panic!("读不到出处文件 {}：{e}", rule.src)),
            );
            let scope = if rule.at.is_empty() {
                css.clone()
            } else {
                block(&css, &rule.at)
            };
            let seen = block(&scope, &rule.sel);
            for decl in rule.body.split(';') {
                let decl = decl.trim();
                if decl.is_empty() {
                    continue;
                }
                assert!(
                    seen.contains(&format!("{decl};")),
                    "{} 的 `{decl};` 在出处 {} 的 {} 里没有——内联那份飘了",
                    rule.sel,
                    rule.src,
                    rule.sel
                );
            }
        }
    }

    /// 用的令牌必须自己带：内联块不能指望 `main.css` 先把值送过来。
    #[test]
    fn every_token_used_is_defined_inline() {
        let css = critical();
        let defined: Vec<&str> = css
            .match_indices("--")
            .filter_map(|(i, _)| {
                let tail = &css[i + 2..];
                let end = tail
                    .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
                    .unwrap_or(tail.len());
                let name = &tail[..end];
                let after = tail[end..].trim_start();
                after.starts_with(':').then_some(name)
            })
            .collect();
        for (i, _) in css.match_indices("var(--") {
            let tail = &css[i + "var(--".len()..];
            let end = tail.find(')').expect("var() 没有闭合");
            let name = &tail[..end];
            assert!(
                defined.contains(&name),
                "`var(--{name})` 在块里没有定义：首帧拿到的是空值"
            );
        }
    }

    /// 体积上限：超了就从保真度里砍，别让它长回一份样式表。
    #[test]
    fn the_block_stays_under_the_budget() {
        let len = critical().len();
        assert!(
            len <= MAX_BYTES,
            "内联关键样式 {len} 字节，超过上限 {MAX_BYTES}：把首屏之外的部分挪回 main.css"
        );
        // 下半区：内联了个空块也算绿，得能真的兜住首屏。
        assert!(len > 1500, "内联块只有 {len} 字节，撑不住首屏");
    }

    /// 只管站内相对路径，别把外链一起搬进首屏。
    #[test]
    fn the_block_has_no_external_urls() {
        let css = critical();
        assert!(!css.contains("http:"), "内联块里有外链");
        assert!(!css.contains("https:"), "内联块里有外链");
    }

    /// 顺序：首帧脚本 → 内联 → 样式表；且都在 `<head>` 里。
    #[test]
    fn the_block_sits_between_the_boot_script_and_the_stylesheet() {
        let head = PAGE.find("</head>").expect("页面没有 </head>");
        let boot = PAGE
            .find("prefers-color-scheme")
            .expect("页面里没有首帧配色脚本");
        let inline = PAGE.find("<style id=\"critical\">").expect("没有内联块");
        let sheet = PAGE.find("style/main.css").expect("页面里没有样式入口");
        assert!(
            boot < inline,
            "内联块必须排在首帧配色脚本之后：先定档再画第一笔"
        );
        assert!(
            inline < sheet,
            "内联块必须排在样式表之前，否则它不叫关键样式"
        );
        assert!(sheet < head, "样式入口跑出 <head> 了");
    }

    /// `main.css` 不再阻塞渲染，且脚本被拦时有阻塞退路、路径仍是相对的。
    #[test]
    fn the_stylesheet_loads_without_blocking_and_keeps_a_fallback() {
        let at = PAGE.find("rel=\"stylesheet\"").expect("没有样式表链接");
        let tag = &PAGE[at..PAGE[at..].find('>').expect("链接标签没有闭合") + at];
        assert!(
            tag.contains("href=\"./style/main.css\""),
            "样式表路径不是站内相对路径：子路径部署（public_url = \"./\"）会 404"
        );
        assert!(tag.contains("media=\"print\""), "样式表仍然阻塞渲染");
        assert!(
            tag.contains("onload=\"this.media='all'\""),
            "取了样式却不掰回 all，页面会一直是没样式的样子"
        );
        assert!(
            PAGE.contains("<noscript><link rel=\"stylesheet\" href=\"./style/main.css\" />"),
            "没有 noscript 退路：脚本被拦时首屏只有关键样式"
        );
    }

    /// 出处标记必须指到真实文件：指错了上面那条测试会「找不到选择器」而不是说清原因。
    #[test]
    fn the_source_markers_point_at_real_files() {
        for rule in rules() {
            let path = format!("{STYLE_DIR}/{}", rule.src);
            assert!(
                std::path::Path::new(&path).is_file(),
                "出处标记指向不存在的文件：{}",
                rule.src
            );
        }
    }
}
