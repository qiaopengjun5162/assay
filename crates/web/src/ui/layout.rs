//! 间距与栅格：`space.css` 是唯一来源，本模块是它的测试期对账门禁。
//!
//! 归 W010 所有。间距靠手感就是每次改版都重新对齐——四像素基准 + 有限档位，
//! 表格与卡片才能在同一根栅格上。但控件内部的紧凑 padding（按钮、表格单元格、
//! 徽标）有既定的实测值，不是 4 的倍数；它们单列 `--p-*` 族，不能塞进 `--s-*`
//! 栅格档，否则「间距全是 4 的倍数」这条规则就名存实亡。
//!
//! 所有实现都在 `#[cfg(test)]` 里：wasm 运行时没有文件系统，视图侧的间距
//! 仍由 CSS 变量负责；这个模块只做构建期校验，不进入线上产物。

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    const SPACE_CSS_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/style/tokens/space.css");
    const STYLE_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/style");

    fn read_space_css() -> String {
        std::fs::read_to_string(SPACE_CSS_PATH).expect("读取 style/tokens/space.css 失败")
    }

    /// 解析 `--name: value;` 形式的令牌。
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

    fn collect_css(dir: &Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
        let rd = match std::fs::read_dir(dir) {
            Ok(rd) => rd,
            Err(_) => return out,
        };
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() {
                out.extend(collect_css(&p));
            } else if p.extension().and_then(|e| e.to_str()) == Some("css") {
                out.push(p);
            }
        }
        out.sort();
        out
    }

    #[test]
    fn spacing_tokens_are_multiples_of_four() {
        // 栅格档 --s-1..--s-8 必须是 4 的倍数：这是 W010 的验收本身。
        let tokens = parse_tokens(&read_space_css());
        let grid: Vec<_> = tokens
            .iter()
            .filter(|(name, _)| name.starts_with("s-"))
            .collect();
        assert!(grid.len() >= 8, "栅格档至少 8 个，实际 {}", grid.len());
        for (name, value) in grid {
            let raw = value.strip_suffix("px").unwrap_or(value);
            let n: f64 = raw
                .parse()
                .unwrap_or_else(|_| panic!("--{name} 不是纯像素值: {value}"));
            assert!(
                (n % 4.0).abs() < f64::EPSILON,
                "栅格档 --{name}={value} 不是 4 的倍数"
            );
        }
    }

    #[test]
    fn compact_padding_token_name_matches_value() {
        // --p-* 是控件紧凑档：名字里的数字必须等于值，防止名值分叉后
        // 「--p-6 到底是 6px 还是 8px」变成猜。
        let tokens = parse_tokens(&read_space_css());
        let compact: Vec<_> = tokens
            .iter()
            .filter(|(name, _)| name.starts_with("p-"))
            .collect();
        assert!(!compact.is_empty(), "缺少紧凑 padding 令牌 --p-*");
        for (name, value) in compact {
            let raw = value.strip_suffix("px").unwrap_or(value);
            let stated = name.strip_prefix("p-").unwrap();
            assert_eq!(raw, stated, "令牌 --{name} 的名与值不一致：{value}");
        }
    }

    #[test]
    fn no_bare_padding_outside_token_file() {
        // 全站扫描：除令牌文件外，padding 的每一段值都必须是 var(--*)。
        // --s-*（栅格档）与 --p-*（紧凑档）都算令牌化，只有裸数值/裸关键字判红。
        // 多值简写逐段检查——`var(--p-6) 10px` 的第二段漏检等于门禁有洞。
        let token_file = Path::new(SPACE_CSS_PATH);
        let mut leaks = Vec::new();
        for path in collect_css(Path::new(STYLE_DIR)) {
            if path == token_file {
                continue;
            }
            let src = std::fs::read_to_string(&path).unwrap_or_default();
            for (i, line) in src.lines().enumerate() {
                let trimmed = line.trim_start();
                if trimmed.starts_with("/*") || trimmed.starts_with('*') {
                    continue;
                }
                for key in [
                    "padding:",
                    "padding-top:",
                    "padding-bottom:",
                    "padding-left:",
                    "padding-right:",
                ] {
                    let mut from = 0;
                    while let Some(rel) = line[from..].find(key) {
                        let pos = from + rel;
                        let tail = line[pos + key.len()..]
                            .split(';')
                            .next()
                            .unwrap_or("")
                            .trim();
                        for seg in tail.split_whitespace() {
                            if !seg.starts_with("var(--") {
                                leaks.push(format!(
                                    "{}:{}  {key} {tail}（裸段 {seg}）",
                                    path.display(),
                                    i + 1
                                ));
                                break;
                            }
                        }
                        from = pos + key.len();
                    }
                }
            }
        }
        assert!(
            leaks.is_empty(),
            "发现裸 padding（应全部走 var(--*)）：\n{}",
            leaks.join("\n")
        );
    }
}
