//! 排版尺度（字号 / 行高）：`type.css` 是唯一来源，本模块是它的测试期对账门禁。
//!
//! 归 W009 所有。中文正文行高与西文不同，字号与行高都必须是单调阶梯，
//! 否则「比正文大一档」会变成猜。散落在视图里的裸 `font-size` 会让尺度
//! 分叉：同一个 14px 在两个文件里各写一遍，改一处不会编译报错，只会静默
//! 让某一页的层级和别处不同。
//!
//! 所有实现都在 `#[cfg(test)]` 里：wasm 运行时没有文件系统，视图侧的排版
//! 仍由 CSS 变量负责；这个模块只做构建期校验，不进入线上产物。

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    /// 令牌文件相对 `crates/web` 的路径。
    ///
    /// 运行时读盘而非 `include_str!`：后者在编译期锁定内容，手改 CSS 后 cargo
    /// 不会因依赖文件变化而重编，测试会拿旧快照给出假绿。与 W008 的 `tokens.rs`
    /// 保持一致，改 CSS 的那一刻起门禁就是有效的。
    const TYPE_CSS_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/style/tokens/type.css");
    const STYLE_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/style");

    /// 字号阶梯的固定档位名，顺序即从大到小检查时的「从小到大」。
    /// 不含 `clamp` 的两个响应式档（display / stat）——它们没有单一像素值，
    /// 但仍是令牌，不构成「裸数值」。
    const FS_LADDER: [&str; 7] = [
        "fs-11", "fs-12", "fs-13", "fs-15", "fs-17", "fs-20", "fs-26",
    ];

    fn read_type_css() -> String {
        std::fs::read_to_string(TYPE_CSS_PATH).expect("读取 style/tokens/type.css 失败")
    }

    /// 解析 `--name: value;` 形式的令牌，返回 (名字, 值)。
    /// 只认行首的 `--`，注释与 `font-family` 这类声明自然跳过。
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

    fn token_value<'a>(tokens: &'a [(String, String)], name: &str) -> Option<&'a str> {
        tokens
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    /// 从 `11px` / `1.62` 这类纯数值令牌里取出 f64。
    fn numeric(value: &str) -> Option<f64> {
        let v = value.strip_suffix("px").unwrap_or(value);
        v.parse::<f64>().ok()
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
    fn font_size_ladder_is_strictly_increasing() {
        let tokens = parse_tokens(&read_type_css());
        let mut prev = 0.0;
        for name in FS_LADDER {
            let raw = token_value(&tokens, name).unwrap_or_else(|| panic!("缺少字号令牌 --{name}"));
            let val = numeric(raw).unwrap_or_else(|| panic!("--{name} 不是纯数值: {raw}"));
            assert!(
                val > prev,
                "字号阶梯必须严格递增：--{name}={val} 没有大于上一档 {prev}"
            );
            prev = val;
        }
        // 两个响应式档也必须在表里，否则视图里引用会静默失效（CSS 变量未定义）
        for name in ["fs-display", "fs-stat"] {
            let raw = token_value(&tokens, name).unwrap_or_else(|| panic!("缺少 --{name}"));
            assert!(
                raw.starts_with("clamp("),
                "--{name} 应是 clamp 响应式值: {raw}"
            );
        }
    }

    /// 精确档的名与值必须一致：改了值不改名字，几何基线会红但测试
    /// 该先红——门禁要在离改动最近的地方报错。
    #[test]
    fn exact_font_tokens_match_their_names() {
        let tokens = parse_tokens(&read_type_css());
        let mut checked = 0;
        for (name, value) in &tokens {
            if let Some(px) = name.strip_prefix("fs-px-") {
                let expected = format!("{px}px");
                assert_eq!(
                    value, &expected,
                    "精确档 --{name} 名值不一致：值是 {value}，应为 {expected}"
                );
                checked += 1;
            }
        }
        assert!(checked >= 12, "精确档不应少于 12 个，实际 {checked}");
    }

    #[test]
    fn line_height_ladder_is_strictly_increasing() {
        let tokens = parse_tokens(&read_type_css());
        let ladder = ["lh-tight", "lh-snug", "lh-body"];
        let mut prev = 0.0;
        for name in ladder {
            let raw = token_value(&tokens, name).unwrap_or_else(|| panic!("缺少行高令牌 --{name}"));
            let val = numeric(raw).unwrap_or_else(|| panic!("--{name} 不是数值: {raw}"));
            assert!(
                val > prev,
                "行高阶梯必须严格递增：--{name}={val} 没有大于上一档 {prev}"
            );
            prev = val;
        }
        // 中文正文行高必须比西文常用的 1.5 大，否则等于没做中文适配。
        let body = numeric(token_value(&tokens, "lh-body").unwrap()).unwrap();
        assert!(
            body > 1.5,
            "中文正文行高 {body} 不大于 1.5，中文会挤成一片灰"
        );
    }

    #[test]
    fn no_bare_font_size_outside_token_file() {
        // 全站扫描：除令牌文件外，任何 `font-size:` 后都必须跟 `var(--fs-*)`。
        // 裸数值 / 裸 clamp 都判红——它们正是 W009 要收口的分叉来源。
        let token_file = Path::new(TYPE_CSS_PATH);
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
                if let Some(pos) = line.find("font-size:") {
                    let tail = line[pos + "font-size:".len()..].trim_start();
                    if !tail.starts_with("var(--fs-") {
                        leaks.push(format!("{}:{}  {tail}", path.display(), i + 1));
                    }
                }
            }
        }
        assert!(
            leaks.is_empty(),
            "发现裸字号（应全部走 var(--fs-*)）：\n{}",
            leaks.join("\n")
        );
    }

    #[test]
    fn headings_use_balance_wrap() {
        // 中文标题末尾落单字很难看；balance 让两行长度接近。
        // 至少主标题 + 章节标题 + 详情标题三处要开，防止有人改回去。
        let must_have = [
            "crates/web/style/views/board.css",
            "crates/web/style/layout/rhythm.css",
            "crates/web/style/views/detail.css",
        ];
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        for rel in must_have {
            let path = root.join(rel);
            let src = std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("读取 {rel} 失败"));
            assert!(
                src.contains("text-wrap: balance"),
                "{rel} 缺少 text-wrap: balance"
            );
        }
    }
}
