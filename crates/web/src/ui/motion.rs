//! 动效令牌（W011）：CSS 是唯一来源，本模块是它的测试期对账门禁。
//!
//! 时长与缓动只写在 `style/tokens/motion.css` 里，这里不重新发明第二套字面量——
//! 测试读回那份 CSS、解析成表，与已知快照逐字比对，并断言三档时长严格递增、
//! reduced-motion 分支存在且把时长归零。手改 CSS 里任何一个时长，测试当场红。
//!
//! 所有实现都在 `#[cfg(test)]` 里：wasm 运行时没有文件系统，页面的动效仍由
//! CSS 变量负责；这个模块只做构建期校验，不进入线上产物。

#[cfg(test)]
mod tests {
    /// 动效令牌文件相对 `crates/web` 的路径。
    ///
    /// 运行时读盘而非 `include_str!`：后者编译期锁定内容，手改 CSS 后 cargo 不会
    /// 因依赖文件变化而重编，测试会拿旧快照给出假绿（W008 实测过的坑）。
    const MOTION_CSS_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/style/tokens/motion.css");

    /// 一条令牌：CSS 变量名（不含 `--`）到值的映射。
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct MotionToken<'a> {
        name: &'a str,
        value: &'a str,
    }

    /// 从 CSS 文本解析 `:root { --name: value; }` 的令牌。
    ///
    /// 只认 `--x: v;` 行：注释里的说明文字、keyframes 里的 `transform` 都自然跳过。
    fn parse_tokens(css: &str) -> Vec<MotionToken<'_>> {
        css.lines()
            .filter_map(|line| {
                let line = line.trim();
                let body = line.strip_prefix("--")?;
                let (name, rest) = body.split_once(':')?;
                let (value, _) = rest.split_once(';')?;
                Some(MotionToken {
                    name: name.trim(),
                    value: value.trim(),
                })
            })
            .collect()
    }

    fn read_css() -> String {
        std::fs::read_to_string(MOTION_CSS_PATH).expect("读取 style/tokens/motion.css 失败")
    }

    /// 把 `120ms` 这样的时长解析成毫秒数；小数（如 0.01ms）返回 None。
    fn duration_ms(value: &str) -> Option<u32> {
        let digits = value.strip_suffix("ms")?;
        digits.parse::<u32>().ok()
    }

    #[test]
    fn three_durations_strictly_increasing() {
        let css = read_css();
        let tokens = parse_tokens(&css);
        let durations: Vec<(&str, u32)> = tokens
            .iter()
            .filter_map(|t| duration_ms(t.value).map(|ms| (t.name, ms)))
            .collect();
        assert_eq!(
            durations.len(),
            3,
            "应恰好有三档时长令牌 --dur-1/2/3，实际 {durations:?}"
        );
        let names: Vec<&str> = durations.iter().map(|(n, _)| *n).collect();
        assert_eq!(
            names,
            ["dur-1", "dur-2", "dur-3"],
            "时长令牌命名: {names:?}"
        );
        for pair in durations.windows(2) {
            assert!(
                pair[0].1 < pair[1].1,
                "时长必须严格递增：{}={}ms 应小于 {}={}ms",
                pair[0].0,
                pair[0].1,
                pair[1].0,
                pair[1].1
            );
        }
    }

    #[test]
    fn css_values_match_known_snapshot() {
        // 唯一来源是 CSS；这张表是「已知值」快照，抓手改后忘了同步的情况。
        // 若确需改动效，改 CSS 后同步改这里——但必须同一次提交两处都改。
        let css = read_css();
        let tokens = parse_tokens(&css);
        let expected = [
            ("dur-1", "120ms"),
            ("dur-2", "180ms"),
            ("dur-3", "240ms"),
            ("ease-out", "cubic-bezier(0.16, 1, 0.3, 1)"),
            ("ease-in-out", "cubic-bezier(0.65, 0, 0.35, 1)"),
        ];
        for (name, value) in expected {
            let found = tokens.iter().find(|t| t.name == name);
            assert_eq!(
                found.map(|t| t.value),
                Some(value),
                "令牌 --{name} 应为 {value}，实际 {found:?}"
            );
        }
    }

    #[test]
    fn reduced_motion_zeroes_durations() {
        let css = read_css();
        assert!(
            css.contains("@media (prefers-reduced-motion: reduce)"),
            "motion.css 必须有 prefers-reduced-motion 分支"
        );
        // 分支内用 0.01ms 把动画/过渡压到瞬间到位（带 both 的元素跑到终止帧）。
        // 这里断言「归零级别」的时长确实出现，而不是原样保留 120ms 那几档。
        let reduced = css
            .split("@media (prefers-reduced-motion: reduce)")
            .nth(1)
            .expect("分支存在性已断言");
        assert!(
            reduced.contains("animation-duration: 0.01ms"),
            "减弱动效分支应把 animation-duration 归到 0.01ms"
        );
        assert!(
            reduced.contains("transition-duration: 0.01ms"),
            "减弱动效分支应把 transition-duration 归到 0.01ms"
        );
    }
}
