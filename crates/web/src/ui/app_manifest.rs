//! 可安装清单：`web/app.webmanifest` 与它引用的两张图标的对账。
//!
//! 清单管的东西页面上一律看不出来：清单 404、字段名写成 `shortName`、图标尺寸和清单
//! 写的不一致、`index.html` 少一行 `copy-file`——Chrome 全都不报错，只是安静地不给
//! 安装入口，或者把图标在主屏上糊成一团。
//!
//! `just verify-bundle` 已经管了「文件在不在、字节有没有被改」：`web/manifest.json`
//! 逐条登记 `app.webmanifest`、`icon-192.png`、`icon-512.png` 的哈希。它没管的是
//! 「说的和磁盘上的是不是同一件事」：
//!
//! 1. **清单自身**：`name` / `short_name` / `start_url` / `display` 都在，`display`
//!    是 `standalone`，不是 `browser`（后者装上主屏还带地址栏，读者以为装错了）。
//! 2. **图标真的那么大**：清单写 `192x192`，PNG 的 IHDR 里就得是 192。手放错一张
//!    别的尺寸的图，浏览器会自己缩放，看起来一样，直到主屏上糊。
//! 3. **`index.html` 三句话还在**：`rel="manifest"` 指到这份清单，清单与两张图标
//!    各有一行 `data-trunk rel="copy-file"`。少了 copy-file，仓库里文件在、哈希对、
//!    `just verify-bundle` 全绿，dist 里却没有，线上就是 404——trunk 不报错，因为它
//!    压根不知道这个链接指向什么。
//!
//! 另一条单独钉住的是**相对路径**：站部署在 GitHub Pages 的 `/assay/` 子路径下，
//! `start_url` 写成 `/` 装出来的图标打开的是域名根。这类错在本地 `trunk serve` 下
//! 完全看不出来（那里 `/` 就是本站）。
//!
//! 本模块没有非测试代码：清单是静态文件，页面运行时不需要读它，硬造一个被 wasm 侧
//! 引用的常量只会多一处要跟着改的副本。

#[cfg(test)]
mod tests {
    use serde_json::Value;

    /// 仓库根的 `web/`：crate 在 `crates/web`，清单与图标同这一批产物放在一起。
    const WEB: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/");

    const PAGE: &str = include_str!("../../index.html");

    fn manifest() -> Value {
        let raw = std::fs::read_to_string(format!("{WEB}app.webmanifest"))
            .expect("web/app.webmanifest 读不到：清单没提交？");
        serde_json::from_str(&raw).expect("web/app.webmanifest 不是合法 JSON")
    }

    /// PNG 的 IHDR：宽高各 4 字节大端，紧跟 8 字节签名与 4 字节长度 + 4 字节类型。
    fn png_size(bytes: &[u8]) -> (u32, u32) {
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n", "不是 PNG");
        assert_eq!(&bytes[12..16], b"IHDR", "第一个块不是 IHDR");
        let w = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
        let h = u32::from_be_bytes(bytes[20..24].try_into().unwrap());
        (w, h)
    }

    /// `sizes` 写成 `WxH`，这里拆回去；格式不对直接红，别在比较时静默当成 0。
    fn parse_size(s: &str) -> (u32, u32) {
        let (w, h) = s
            .split_once('x')
            .unwrap_or_else(|| panic!("sizes 不是 WxH：{s}"));
        (
            w.parse()
                .unwrap_or_else(|_| panic!("sizes 的宽不是数字：{s}")),
            h.parse()
                .unwrap_or_else(|_| panic!("sizes 的高不是数字：{s}")),
        )
    }

    /// 站内相对路径：不以 `/` 开头、不带协议。子路径部署全靠这一条。
    fn is_relative(url: &str) -> bool {
        !url.starts_with('/') && !url.contains("://")
    }

    /// 安装入口要的那几个字段一个都不能少。
    #[test]
    fn manifest_declares_the_install_contract() {
        let m = manifest();
        for key in [
            "name",
            "short_name",
            "start_url",
            "display",
            "scope",
            "lang",
        ] {
            let v = m
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("清单缺 {key}"));
            assert!(!v.trim().is_empty(), "{key} 是空的");
        }
        assert_eq!(m["display"], "standalone");
        assert_eq!(m["lang"], "zh-CN");
        // 子路径部署的命门：`/assay/` 下装出来的东西只在该子路径里算数。
        for key in ["start_url", "scope"] {
            let url = m[key].as_str().unwrap();
            assert!(is_relative(url), "{key} 不是相对路径：{url}");
        }
        // 主屏标签短一点才不被截断成省略号；12 个字符是 iOS 与 Android 都完整的量级。
        let short = m["short_name"].as_str().unwrap();
        assert!(
            short.chars().count() <= 12,
            "short_name 在主屏上会被截断：{short}"
        );
        // 与 `copy::board` / `segmented` 同一份禁词：读者会立刻读成排行榜产品。
        for text in [m["name"].as_str().unwrap(), short] {
            for banned in ["榜单", "排名", "打分", "评分"] {
                assert!(
                    !text.contains(banned),
                    "「{banned}」出现在清单文案「{text}」里"
                );
            }
        }
    }

    /// 两档图标缺一档 Chrome 就不认可安装：192 是桌面/通知，512 是手机启动屏。
    #[test]
    fn exactly_the_two_sizes_chrome_needs_are_declared() {
        let m = manifest();
        let icons = m["icons"].as_array().expect("清单缺 icons");
        assert_eq!(icons.len(), 2, "图标必须是 192 与 512 两档");
        let mut got: Vec<(u32, u32)> = icons
            .iter()
            .map(|i| {
                assert_eq!(i["type"], "image/png", "图标类型要写全，否则识别不了");
                assert!(
                    is_relative(i["src"].as_str().unwrap()),
                    "图标路径必须是相对路径：{}",
                    i["src"]
                );
                parse_size(i["sizes"].as_str().expect("图标缺 sizes"))
            })
            .collect();
        got.sort();
        assert_eq!(got, vec![(192, 192), (512, 512)]);
    }

    /// 清单写的尺寸 == PNG 头里真实的宽高。差一档浏览器会自己缩放，
    /// 表现是主屏图标糊，而不是报错——所以只能在这里数。
    #[test]
    fn every_icon_on_disk_is_the_size_the_manifest_promises() {
        let m = manifest();
        for icon in m["icons"].as_array().unwrap() {
            let src = icon["src"].as_str().unwrap().trim_start_matches("./");
            let path = format!("{WEB}{src}");
            let bytes = std::fs::read(&path).unwrap_or_else(|_| panic!("读不到图标 {path}"));
            assert!(
                !bytes.is_empty() && bytes.len() < 64 * 1024,
                "{path} 的体积不正常：{} 字节",
                bytes.len()
            );
            let declared = parse_size(icon["sizes"].as_str().unwrap());
            assert_eq!(
                png_size(&bytes),
                declared,
                "{src} 的宽高与清单写的 {} 不符",
                icon["sizes"]
            );
        }
    }

    /// 页面侧三句话：`rel="manifest"` 指到这份清单，清单和两张图标各有一行 copy-file。
    ///
    /// copy-file 这一半最容易漏，而且漏了以后 `just verify-bundle` 照样绿——文件还在
    /// 仓库里，哈希也对，只是不进 dist。线上只表现为「不能安装」。
    #[test]
    fn the_page_links_the_manifest_and_ships_every_file() {
        assert!(
            PAGE.contains(r#"rel="manifest""#),
            "index.html 没有 rel=\"manifest\""
        );
        assert!(
            PAGE.contains(r#"href="./app.webmanifest""#),
            "清单链接必须是相对路径 ./app.webmanifest"
        );
        for file in ["app.webmanifest", "icon-192.png", "icon-512.png"] {
            let needle = format!(r#"data-trunk rel="copy-file" href="../../web/{file}""#);
            assert!(
                PAGE.contains(&needle),
                "index.html 少了 {file} 的 copy-file"
            );
        }
    }
}
