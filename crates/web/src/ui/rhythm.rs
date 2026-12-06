//! 阅读节奏：`space.css` 的栏宽令牌与 `rhythm.css` 的垂直节奏是唯一来源，
//! 本模块是它们的测试期对账门禁。
//!
//! 归 W020 所有。中文正文一行 90 多字会「串行」，栏宽必须落在 66–78 字符；
//! 段落与区块的上下留白只能用间距令牌，否则同一段文字在两个视图里松紧不同。
//!
//! 实现全在 `#[cfg(test)]`：wasm 运行时没有文件系统，线上排版由 CSS 变量
//! 负责；这里只做构建期校验，不进入产物。

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    const SPACE_CSS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/style/tokens/space.css");
    const RHYTHM_CSS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/style/layout/rhythm.css");
    const STYLE_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/style");

    fn token_value(css: &str, name: &str) -> Option<String> {
        css.lines().map(str::trim).find_map(|line| {
            let body = line.strip_prefix("--")?;
            let (n, rest) = body.split_once(':')?;
            if n.trim() == name {
                let (v, _) = rest.split_once(';')?;
                Some(v.trim().to_string())
            } else {
                None
            }
        })
    }

    fn collect_css(dir: &Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
        let rd = match std::fs::read_dir(dir) {
            Ok(rd) => rd,
            Err(_) => return out,
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                out.extend(collect_css(&p));
            } else if p.extension().and_then(|x| x.to_str()) == Some("css") {
                out.push(p);
            }
        }
        out.sort();
        out
    }

    #[test]
    fn prose_measure_is_between_66_and_78_ch() {
        let css = std::fs::read_to_string(SPACE_CSS).unwrap();
        let raw = token_value(&css, "prose").expect("缺少 --prose 栏宽令牌");
        let ch = raw
            .strip_suffix("ch")
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or_else(|| panic!("--prose 必须是 Nch，实际 {raw}"));
        assert!(
            (66.0..=78.0).contains(&ch),
            "正文栏宽 {ch}ch 不在 66–78 字符区间——太短频繁换行，太长读到行尾会串行"
        );
    }

    #[test]
    fn rhythm_vertical_spacing_uses_tokens_only() {
        // 区块标题与滚动提示的 margin 必须走 --s-*：裸数值会让「上大下小」
        // 这条节奏规则在另一个视图里被写成一个稍有差别的数。
        let src = std::fs::read_to_string(RHYTHM_CSS).unwrap();
        for (i, line) in src.lines().enumerate() {
            let t = line.trim();
            if t.starts_with("/*") || t.starts_with('*') || t.starts_with("//") {
                continue;
            }
            for key in [
                "margin:",
                "margin-top:",
                "margin-bottom:",
                "padding:",
                "gap:",
            ] {
                if let Some(pos) = t.find(key) {
                    let tail = t[pos + key.len()..].trim_start();
                    for seg in tail.split_whitespace() {
                        let seg = seg.trim_end_matches(';');
                        assert!(
                            seg == "0" || seg.starts_with("var(--s-") || seg == "auto",
                            "{}:{} 出现裸间距 {seg}（应走 --s-*）",
                            RHYTHM_CSS,
                            i + 1
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn screen_styles_have_no_important() {
        // 两处白名单是功能必需，不是偷懒：
        //  - print.css：@media print 要压住屏幕色的背景/边框，不用 !important 打印出来是黑的
        //  - tokens/motion.css：prefers-reduced-motion 要压住带 [data-theme] 前缀的动画声明
        // 屏幕常规样式里出现 !important 才说明优先级失控，需要改选择器而不是加权重。
        let allow = ["print.css", "motion.css"];
        let mut leaks = Vec::new();
        for path in collect_css(Path::new(STYLE_DIR)) {
            let name = path.file_name().and_then(|x| x.to_str()).unwrap_or("");
            if allow.contains(&name) {
                continue;
            }
            let src = std::fs::read_to_string(&path).unwrap_or_default();
            for (i, line) in src.lines().enumerate() {
                if line.contains("!important") {
                    leaks.push(format!("{}:{}", path.display(), i + 1));
                }
            }
        }
        assert!(
            leaks.is_empty(),
            "屏幕样式出现 !important（应改选择器而非加权）：\n{}",
            leaks.join("\n")
        );
    }
}
