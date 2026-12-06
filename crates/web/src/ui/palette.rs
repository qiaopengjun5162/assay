//! 色板：色盲安全的分类配色。
//!
//! 归 W062 所有。颜色值只在 `style/charts/palette.css` 里定义，本模块是它的
//! 测试期对账门禁：读回 CSS，用固定的三种色觉模拟矩阵算六色两两距离。
//!
//! 所有实现都在 `#[cfg(test)]` 里：wasm 运行时没有文件系统，图表侧的颜色由 CSS
//! 变量负责；这个模块只做构建期校验，不进入线上产物。用运行时读盘而非
//! `include_str!`——后者在编译期锁定内容，手改 CSS 后 cargo 不会重编，测试会
//! 拿旧快照给出假绿。

#[cfg(test)]
mod tests {
    const PALETTE_CSS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/style/charts/palette.css");
    const MAIN_CSS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/style/main.css");

    /// 任意两色在模拟后的 sRGB 空间里的最小距离（0–255 标度）。
    ///
    /// 25 是实测下来的分水岭：Okabe-Ito 原版六色的 tritanopia 最小距离是 29.9，
    /// 把第 5 色蓝改深后是 41.9；深色六色最紧的一对是 29.1。低于 25 时两种颜色
    /// 在色觉异常下几乎糊成一块，只能靠旁边的图例猜——那就不叫可区分。
    const MIN_PAIR_DISTANCE: f64 = 25.0;

    /// Machado et al. 2009 的严重度 1.0  matrices，按线性 RGB 相乘。
    /// 固定写死而不是运行时算：门禁要的是「同一把尺子量每次改动」。
    type Matrix = [[f64; 3]; 3];
    const PROTANOPIA: Matrix = [
        [0.152286, 1.052583, -0.204868],
        [0.114503, 0.786281, 0.099216],
        [-0.003882, -0.048116, 1.051998],
    ];
    const DEUTERANOPIA: Matrix = [
        [0.367322, 0.860646, -0.227968],
        [0.280085, 0.672501, 0.047413],
        [-0.011820, 0.042940, 0.968881],
    ];
    const TRITANOPIA: Matrix = [
        [1.255528, -0.076749, -0.178779],
        [-0.078411, 0.930809, 0.147602],
        [0.004733, 0.691367, 0.303900],
    ];

    /// 从 CSS 文本里取一个选择器块的内部文本（大括号配对，不靠正则）。
    /// 只用于读自己那份 palette.css，不解析整个 CSS 语法。
    fn block(css: &str, selector: &str) -> String {
        let start = css
            .find(selector)
            .unwrap_or_else(|| panic!("palette.css 缺少选择器 {selector}"));
        let rest = &css[start + selector.len()..];
        let open = rest
            .find('{')
            .unwrap_or_else(|| panic!("选择器 {selector} 后没有左大括号"));
        let body = &rest[open + 1..];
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

    /// 解析块内 `--series-N: #rrggbb;` 形式的令牌，按 N 排序返回。
    fn parse_series(body: &str) -> Vec<(u8, [u8; 3])> {
        let mut out = Vec::new();
        for line in body.lines() {
            let line = line.trim();
            let Some(rest) = line.strip_prefix("--series-") else {
                continue;
            };
            let Some((num, value)) = rest.split_once(':') else {
                continue;
            };
            // `--series-mark-1` 也以下缀开头，但序号位不是数字，自然跳过。
            let Ok(n) = num.trim().parse::<u8>() else {
                continue;
            };
            let value = value.trim().trim_end_matches(';').trim();
            let Some(hex) = value.strip_prefix('#') else {
                continue;
            };
            if hex.len() != 6 {
                continue;
            }
            let ch = |a: usize, b: usize| {
                u8::from_str_radix(&hex[a..b], 16)
                    .unwrap_or_else(|_| panic!("色值 {value} 不是十六进制"))
            };
            out.push((n, [ch(0, 2), ch(2, 4), ch(4, 6)]));
        }
        out.sort_by_key(|x| x.0);
        out
    }

    fn parse_marks(body: &str) -> Vec<(u8, String)> {
        let mut out = Vec::new();
        for line in body.lines() {
            let line = line.trim();
            let Some(rest) = line.strip_prefix("--series-mark-") else {
                continue;
            };
            let Some((num, value)) = rest.split_once(':') else {
                continue;
            };
            if let Ok(n) = num.trim().parse::<u8>() {
                out.push((n, value.trim().trim_end_matches(';').trim().to_string()));
            }
        }
        out.sort_by_key(|x| x.0);
        out
    }

    fn read_css() -> String {
        std::fs::read_to_string(PALETTE_CSS).expect("读取 style/charts/palette.css 失败")
    }

    fn to_linear(c: u8) -> f64 {
        let c = f64::from(c) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    fn to_srgb(c: f64) -> f64 {
        let c = c.clamp(0.0, 1.0);
        if c <= 0.0031308 {
            12.92 * c
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        }
        .clamp(0.0, 1.0)
            * 255.0
    }

    fn simulated(rgb: [u8; 3], matrix: &Matrix) -> [f64; 3] {
        let lin = rgb.map(to_linear);
        let mut out = [0.0; 3];
        for row in 0..3 {
            out[row] = to_srgb((0..3).map(|col| matrix[row][col] * lin[col]).sum());
        }
        out
    }

    fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
        (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
    }

    fn assert_pairwise_distinguishable(colors: &[([u8; 3], u8)], label: &str) {
        for (name, matrix) in [
            ("protanopia", PROTANOPIA),
            ("deuteranopia", DEUTERANOPIA),
            ("tritanopia", TRITANOPIA),
        ] {
            let sims: Vec<[f64; 3]> = colors
                .iter()
                .map(|(rgb, _)| simulated(*rgb, &matrix))
                .collect();
            for i in 0..sims.len() {
                for j in (i + 1)..sims.len() {
                    let d = distance(sims[i], sims[j]);
                    assert!(
                        d >= MIN_PAIR_DISTANCE,
                        "{label} / {name}：系列 {} 与 {} 模拟后距离 {d:.1} < {MIN_PAIR_DISTANCE:.0}，色觉异常下会并成一团",
                        colors[i].1,
                        colors[j].1
                    );
                }
            }
        }
    }

    fn light_colors(css: &str) -> Vec<([u8; 3], u8)> {
        parse_series(&block(css, ":root"))
            .into_iter()
            .map(|(n, rgb)| (rgb, n))
            .collect()
    }

    fn manual_dark_colors(css: &str) -> Vec<([u8; 3], u8)> {
        parse_series(&block(css, "html[data-theme=\"dark\"]"))
            .into_iter()
            .map(|(n, rgb)| (rgb, n))
            .collect()
    }

    fn system_dark_colors(css: &str) -> Vec<([u8; 3], u8)> {
        let media = block(css, "@media (prefers-color-scheme: dark)");
        // 兜底分支的落点选择器：加了 `:not([data-theme="light"])`，硬选亮色的人
        // 才不会被深色系统顶掉（见 theme-dark.css 第 1 段）。
        parse_series(&block(&media, "html:not([data-theme=\"light\"])"))
            .into_iter()
            .map(|(n, rgb)| (rgb, n))
            .collect()
    }

    #[test]
    fn six_series_colors_exist_in_every_theme() {
        let css = read_css();
        for (label, colors) in [
            ("浅色", light_colors(&css)),
            ("系统深色", system_dark_colors(&css)),
            ("手动深色", manual_dark_colors(&css)),
        ] {
            let numbers: Vec<u8> = colors.iter().map(|(_, n)| *n).collect();
            assert_eq!(
                numbers,
                vec![1, 2, 3, 4, 5, 6],
                "{label}系列编号必须是 1..6"
            );
        }
    }

    #[test]
    fn light_palette_is_colorblind_safe() {
        assert_pairwise_distinguishable(&light_colors(&read_css()), "浅色");
    }

    #[test]
    fn dark_palette_is_independent_and_colorblind_safe() {
        let css = read_css();
        let light = light_colors(&css);
        let manual = manual_dark_colors(&css);
        let system = system_dark_colors(&css);

        // 两套深色触发方式必须给出同一组色，不能一个跟着系统、一个跟着手动
        // 就悄悄漂移（同一张图在切换偏好时变色，等于没有色板）。
        assert_eq!(manual, system, "手动深色与系统深色的色板漂移了");

        // 「独立色板」的硬约束：六个位置至少五个不同，且不能整组照抄浅色。
        let same = light
            .iter()
            .zip(&manual)
            .filter(|(a, b)| a.0 == b.0)
            .count();
        assert!(
            same <= 1,
            "深色色板照抄浅色（{same}/6 相同），深底上会亮得刺眼"
        );
        assert_pairwise_distinguishable(&manual, "深色");
    }

    #[test]
    fn color_is_not_the_only_encoding() {
        let css = read_css();
        let marks = parse_marks(&block(&css, ":root"));
        let numbers: Vec<u8> = marks.iter().map(|(n, _)| *n).collect();
        assert_eq!(numbers, vec![1, 2, 3, 4, 5, 6], "六个系列都要有形状记号");
        let values: Vec<&str> = marks.iter().map(|(_, v)| v.as_str()).collect();
        for (i, value) in values.iter().enumerate() {
            assert!(!value.is_empty(), "系列 {} 的形状记号不能为空", i + 1);
            assert!(
                values[i + 1..].iter().all(|other| other != value),
                "形状记号 {value} 重复——颜色之外还得靠它区分系列"
            );
        }
    }

    #[test]
    fn palette_stylesheet_is_imported() {
        let main = std::fs::read_to_string(MAIN_CSS).expect("读取 style/main.css 失败");
        assert!(
            main.contains("./charts/palette.css"),
            "palette.css 没接进 main.css，色板写了也没人用"
        );
    }
}
