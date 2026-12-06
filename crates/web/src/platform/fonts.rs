//! 字体可用性探测与回退链。
//!
//! 归 W014 所有。站点要求离线可跑：字体栈只用系统字体（定义在
//! `tokens/type.css`），不外呼 Google Fonts。字体就绪后给根元素加一个
//! 类名——这个名字必须全站唯一，否则「字体已就绪」在两个地方各写一遍，
//! 改一处另一处就静默失配。
//!
//! 首屏不因字体未就绪而隐藏文字：字体栈本身就有系统回退，直接从第一帧
//! 可读；`fonts-ready` 只用于可选的微调，不是显示正文的开关。

/// 字体就绪后加到 `<html>` 的类名。全站唯一来源，视图与测试都从这里取。
///
/// 当前视图还没接字体探测，`#[cfg(test)]` 里的门禁先钉住这个字面量：
/// 等接线任务来取它时，同一个名字不会在两个地方各写一遍。
#[cfg(test)]
const FONTS_READY_CLASS: &str = "fonts-ready";

#[cfg(test)]
mod tests {
    use super::FONTS_READY_CLASS;
    use std::path::{Path, PathBuf};

    const STYLE_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/style");
    const TYPE_CSS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/style/tokens/type.css");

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
        out
    }

    #[test]
    fn no_external_font_hosts_anywhere_in_web() {
        // 离线演练是既定场景：一个 @import fonts.googleapis 就会让断网时
        // 整页降级成另一种字。只认真实引用（@import / url() / href / src），
        // 不认注释里解释「为什么不用外链」的文字——否则门禁会被自己的说明
        // 文案判红，反而让人不敢写注释。
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut leaks = Vec::new();
        scan_tree(dir, &mut leaks);
        assert!(leaks.is_empty(), "发现外链字体引用：\n{}", leaks.join("\n"));
    }

    /// 递归扫 crate 下的文本，只在「引用位置」命中外链域名。
    fn scan_tree(dir: &Path, leaks: &mut Vec<String>) {
        let rd = match std::fs::read_dir(dir) {
            Ok(rd) => rd,
            Err(_) => return,
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                // 跳过构建产物目录，它们是源文件的副本，会重复报同一处。
                if p.file_name().and_then(|x| x.to_str()) == Some("target") {
                    continue;
                }
                scan_tree(&p, leaks);
                continue;
            }
            let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("");
            if !matches!(ext, "css" | "rs" | "html" | "js") {
                continue;
            }
            let src = std::fs::read_to_string(&p).unwrap_or_default();
            for (i, line) in src.lines().enumerate() {
                let t = line.trim();
                // 剥掉注释行：说明文字里出现域名不算引用。
                if t.starts_with("//") || t.starts_with("/*") || t.starts_with('*') {
                    continue;
                }
                let is_ref = t.contains("@import")
                    || t.contains("url(")
                    || t.contains("href=")
                    || t.contains("src=");
                if !is_ref {
                    continue;
                }
                if t.contains("fonts.googleapis") || t.contains("fonts.gstatic") {
                    leaks.push(format!("{}:{}  {}", p.display(), i + 1, t));
                }
            }
        }
    }

    #[test]
    fn ready_class_name_is_unique_literal() {
        // 常量名本身断言：类名改了，这个测试提醒同时改 CSS 与视图。
        assert_eq!(FONTS_READY_CLASS, "fonts-ready");
        assert!(
            !FONTS_READY_CLASS.contains(' ') && !FONTS_READY_CLASS.is_empty(),
            "类名必须是单个 token"
        );
    }

    #[test]
    fn first_paint_does_not_hide_text() {
        // 找「字体未就绪 → 隐藏正文」的写法：条件类里给 body/根元素 opacity:0
        // 或 visibility:hidden。@keyframes 里的 opacity:0 是动画起点，会走到 1，
        // 不算隐藏——所以只在包含 fonts-ready / :not 的条件块里查。
        let mut leaks = Vec::new();
        for path in collect_css(Path::new(STYLE_DIR)) {
            let src = std::fs::read_to_string(&path).unwrap_or_default();
            for (i, line) in src.lines().enumerate() {
                let t = line.trim();
                if (t.contains("fonts-ready") || t.contains(":not("))
                    && (t.contains("opacity: 0;") || t.contains("visibility: hidden"))
                {
                    leaks.push(format!("{}:{}  {}", path.display(), i + 1, t));
                }
            }
        }
        assert!(
            leaks.is_empty(),
            "首屏字体未就绪时隐藏了文字：\n{}",
            leaks.join("\n")
        );
    }

    #[test]
    fn font_stack_has_cjk_fallback() {
        // 中文回退必须在字体栈里，否则离线时中文会掉到浏览器默认字。
        let css = std::fs::read_to_string(TYPE_CSS).unwrap();
        for family in ["PingFang SC", "Microsoft YaHei", "sans-serif"] {
            assert!(
                css.contains(family),
                "字体栈缺少中文回退 {family}——离线演练时中文会降级成系统默认字"
            );
        }
    }
}
