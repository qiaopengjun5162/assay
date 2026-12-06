//! 设计令牌（颜色）：CSS 是唯一来源，本模块是它的测试期对账门禁。
//!
//! 归 W008 所有。颜色值只在 `style/tokens/color.css` 里定义，这里不重新发明
//! 第二套字面量——测试读回那份 CSS、解析成表，与已知快照逐字比对。
//! 手改 CSS 里任何一个十六进制值，测试当场红：
//! 「同一个颜色有两种写法」在本项目里是被门禁禁止的，不是靠人记得同步。
//!
//! 所有实现都在 `#[cfg(test)]` 里：wasm 运行时没有文件系统，视图侧的颜色
//! 仍由 CSS 变量负责；这个模块只做构建期校验，不进入线上产物。

#[cfg(test)]
mod tests {
    /// 色彩令牌文件相对 `crates/web` 的路径。
    ///
    /// 用运行时读盘而非 `include_str!`：后者在编译期锁定内容，手改 CSS 后 cargo 不会
    /// 因为依赖文件变化而重编，测试会拿旧快照给出假绿。与 `footer.rs` / `constants.rs`
    /// 的读盘测试保持一致，改 CSS 的那一刻起门禁就是有效的。
    const COLOR_CSS_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/style/tokens/color.css");

    /// 一组令牌：CSS 变量名（不含 `--`）到值的映射。
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct ColorToken<'a> {
        name: &'a str,
        value: &'a str,
    }

    /// 从 CSS 文本里解析 `:root { --name: value; }` 的令牌。
    ///
    /// 只认形如 `--x: v;` 的行，注释与 `color-scheme` 这类无 `--` 前缀的声明自然跳过。
    /// 不引入正则依赖：逐行 trim + split_once 足够，且不会把注释里的示例当成令牌。
    fn parse_color_tokens(css: &str) -> Vec<ColorToken<'_>> {
        css.lines()
            .filter_map(|line| {
                let line = line.trim();
                let body = line.strip_prefix("--")?;
                let (name, rest) = body.split_once(':')?;
                let (value, _) = rest.split_once(';')?;
                Some(ColorToken {
                    name: name.trim(),
                    value: value.trim(),
                })
            })
            .collect()
    }

    fn read_color_css() -> String {
        std::fs::read_to_string(COLOR_CSS_PATH).expect("读取 style/tokens/color.css 失败")
    }

    #[test]
    fn tokens_parse_and_meet_minimum() {
        let css = read_color_css();
        let tokens = parse_color_tokens(&css);
        assert!(
            tokens.len() >= 24,
            "色彩令牌不少于 24 个，实际 {}",
            tokens.len()
        );
        // 每个值都得是非空、以 # 或 rgb( 开头——防止把注释里的字误当成令牌。
        for t in &tokens {
            assert!(
                t.value.starts_with('#') || t.value.starts_with("rgb("),
                "{t:?}"
            );
        }
    }

    #[test]
    fn css_value_and_rust_table_are_single_source() {
        // 唯一来源是 CSS；这张表是「已知值」的快照，专门抓手改后忘了同步的情况。
        // 若确需改色，改 CSS 后同步改这里——但必须是一次提交里两处都改，
        // 否则本测试就是那道让它当场红的门禁。
        let expected = [
            ("bg", "#f7f6f3"),
            ("bg-sunk", "#efeee9"),
            ("panel", "#ffffff"),
            ("ink", "#111319"),
            ("ink-2", "#333840"),
            ("muted", "#565d68"),
            ("line", "#e3dfd7"),
            ("line-strong", "#c6c0b4"),
            ("accent", "#1b3fd8"),
            ("bad", "#b3261e"),
            ("bad-bg", "#fbeceb"),
            ("bad-line", "#ecc3bf"),
            ("warn", "#7a4a00"),
            ("warn-bg", "#fdf3e2"),
            ("ok", "#0b6b3a"),
            ("ok-bg", "#ecf6f0"),
            ("band", "#121418"),
            ("band-ink", "#f4f5f7"),
            ("band-ink-2", "#c3c8d2"),
            ("band-line", "rgb(255 255 255 / 14%)"),
            ("chart-1", "#1b3fd8"),
            ("chart-2", "#b3261e"),
            ("chart-3", "#8b8f98"),
            ("chart-4", "#0b6b3a"),
            ("chart-5", "#a8761a"),
        ];
        let css = read_color_css();
        let got = parse_color_tokens(&css);
        assert_eq!(got.len(), expected.len(), "令牌数量漂移，检查 CSS 是否增删");
        for (name, value) in expected {
            let found = got.iter().find(|t| t.name == name);
            assert_eq!(
                found.map(|t| t.value),
                Some(value),
                "令牌 --{name} 的值与已知快照不一致——CSS 改了但 Rust 侧没同步"
            );
        }
    }
}
