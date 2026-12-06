//! 层级与阴影：`elevation.css` 是唯一来源，本模块是它的测试期对账门禁。
//!
//! 归 W012 所有。阴影只有说明「这层浮在内容上面」时才有用：四级必须按
//! 位移与模糊半径严格递增，否则「弹层」和「面板」在视觉上没有区别。
//! 深色模式不能靠换颜色（纯黑压在近黑画布上是脏斑），必须有自己的一套
//! 带色调阴影，这套也不许出现纯黑。
//!
//! 实现全在 `#[cfg(test)]`：wasm 运行时没有文件系统，线上阴影仍由 CSS
//! 变量负责；这里只做构建期校验，不进入产物。

#[cfg(test)]
mod tests {
    use std::path::Path;

    const ELEVATION_CSS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/style/tokens/elevation.css");
    const DARK_CSS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/style/tokens/theme-dark.css");

    /// 解析 `--name: value;`，只认行首 `--`，注释自然跳过。
    fn parse_tokens(css: &str) -> Vec<(String, String)> {
        css.lines()
            .filter_map(|line| {
                let line = line.trim();
                let body = line.strip_prefix("--")?;
                let (name, rest) = body.split_once(':')?;
                let (value, _) = rest.split_once(';')?;
                Some((name.trim().to_string(), value.trim().to_string()))
            })
            .collect()
    }

    fn shadow(tokens: &[(String, String)], n: u8) -> String {
        let name = format!("shadow-{n}");
        tokens
            .iter()
            .find(|(k, _)| k == &name)
            .unwrap_or_else(|| panic!("缺少阴影令牌 --{name}"))
            .1
            .clone()
    }

    /// 取阴影里的位移（第二个长度，如 `0 18px 44px` 的 18）与模糊半径（第三个）。
    /// 不用正则硬解析整个值：`-18px` 的负号是 spread，不是位移。
    fn offset_blur(value: &str) -> (f64, f64) {
        let nums: Vec<f64> = value
            .split_whitespace()
            .take_while(|t| !t.starts_with("rgb("))
            .filter_map(|t| {
                if t == "0" {
                    Some(0.0)
                } else {
                    t.strip_suffix("px")?.parse().ok()
                }
            })
            .collect();
        assert!(nums.len() >= 3, "阴影值格式异常: {value}");
        (nums[1], nums[2])
    }

    fn assert_ladder(css: &str, where_: &str) {
        let tokens = parse_tokens(css);
        let mut prev_offset = -1.0;
        let mut prev_blur = -1.0;
        for n in 1..=4 {
            let (off, blur) = offset_blur(&shadow(&tokens, n));
            assert!(
                off > prev_offset,
                "{where_} --shadow-{n} 位移 {off} 没有大于上一级 {prev_offset}"
            );
            assert!(
                blur > prev_blur,
                "{where_} --shadow-{n} 模糊 {blur} 没有大于上一级 {prev_blur}"
            );
            prev_offset = off;
            prev_blur = blur;
        }
    }

    #[test]
    fn light_shadows_are_strictly_increasing() {
        assert_ladder(&std::fs::read_to_string(ELEVATION_CSS).unwrap(), "浅色");
    }

    #[test]
    fn dark_shadows_are_strictly_increasing() {
        assert_ladder(&std::fs::read_to_string(DARK_CSS).unwrap(), "深色");
    }

    #[test]
    fn dark_shadows_are_not_pure_black() {
        // 纯黑压在近黑画布上只是脏斑，没有层级信息。带色调的深色才能读出
        // 「浮起来了」。只查 --shadow-*，不碰 --glow-*（那是氛围光晕）。
        let tokens = parse_tokens(&std::fs::read_to_string(DARK_CSS).unwrap());
        for n in 1..=4 {
            let v = shadow(&tokens, n);
            assert!(
                !v.contains("rgb(0 0 0") && !v.contains("rgba(0, 0, 0") && !v.contains("#000"),
                "深色 --shadow-{n} 用了纯黑：{v}"
            );
        }
    }

    #[test]
    fn token_file_has_no_bare_rgba() {
        // 令牌文件里不许再写字面 rgba()：同一层级两种写法必然分叉。
        // rgb(r g b / %) 是同一函数的现代语法，W008 起已全项目统一，不算裸 rgba。
        // 只扫 elevation.css：它是 W012 的令牌文件。theme-dark.css 里的
        // --bad-bg / --warn-line 等既有 rgba 属别的令牌语义，改它们会动视觉。
        for path in [ELEVATION_CSS] {
            let src = std::fs::read_to_string(Path::new(path)).unwrap();
            for (i, line) in src.lines().enumerate() {
                let t = line.trim_start();
                if t.starts_with("/*") || t.starts_with('*') {
                    continue;
                }
                assert!(
                    !line.contains("rgba("),
                    "{}:{} 出现裸 rgba()，令牌文件只许 rgb(r g b / %): {}",
                    path,
                    i + 1,
                    line.trim()
                );
            }
        }
    }
}
