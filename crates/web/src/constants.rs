//! 前端判定阈值的唯一来源。
//!
//! 这些值必须与 `crates/core/src/checks.rs` / `scoring.rs` 对应常量**逐字相等**。
//! web crate 刻意不依赖 core（core 带着 ureq 等网络依赖，拉进 wasm 会撑大产物），
//! 所以没法 `use assay_core::checks::*`；代价就是要有 `scripts/check-thresholds.sh`
//! 这道门禁，逐项比对两边，改一处忘另一边就当场红。
//!
//! 历史事故：阈值曾散在四个文件，首页说 1,234 条「说明过短」、详情页把同一条
//! 显示成「有说明」，两份数字出自同一份数据却互相打脸，且没有任何测试会红。
//! 见 `crates/core/src/checks.rs` 模块文档与 D30。

/// 说明文字少于这么多字算「说明过短」。对应 `checks::DESC_MIN`。
pub const DESC_MIN: usize = 10;

/// 空值率高于这个比例算「偏高」。对应 `checks::EMPTY_RATE_HIGH`。
pub const EMPTY_RATE_HIGH: f64 = 0.3;

// 「停更」不再在前端判：`core::checks::CYCLE_TABLE` 是唯一来源，
// 导出时算成 `Row.stopped` 一个布尔值。这里原来有一份三字符串镜像，
// 和 core 那份比的是「列表一样不一样」——真正该保证的是「结论一样」，
// 而两份实现永远做不到这一点，所以镜像连同比对项一起删了。

/// `web/data.json` 的**传输**体积预算（gzip 后）。
///
/// 为什么按 gzip 而不是原始字节：评委手机上会不会白屏，取决于链路上实际要传多少；
/// 服务器到浏览器默认就压。2026-12-05 实测：原文 1,114,537 B → gzip 195,636 B（17.6%）。
///
/// 配额 240 KiB 留了约 25% 余量：榜单再加一轮跑批、或证明对象从 391 涨到 500，
/// 都还装得下。真超了，正确的动作是上分片（`just export --split`），**不是**改这个数。
// 只被测试用：它是门禁的阈值，不是页面运行时读的数。挂 `cfg(test)` 是为了
// 不在 wasm 产物里留一个没人用的常量（dead_code 会被 clippy 点名）。
#[cfg(test)]
// 240 KiB → 192 KiB：导出改成只收有预览的行（`pick_top`），榜从 500 行里的
// 380 条可验变成 500 条全可验、但字段变窄，实测 gzip 从 ~230 KiB 降到 ~137 KiB。
// 预算留着 1.4 倍余量，同时满足「不许松到实测的 1.5 倍以上」。
pub const DATA_JSON_GZIP_BUDGET: usize = 192 * 1024;

/// 超预算就别上线：首屏白屏比「多显示几条」更伤。
#[cfg(test)]
#[must_use]
pub fn within_data_budget(gzip_bytes: usize) -> bool {
    gzip_bytes <= DATA_JSON_GZIP_BUDGET
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gzip_len(path: &std::path::Path) -> usize {
        use std::io::Write;
        let raw = std::fs::read(path).unwrap();
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        enc.write_all(&raw).unwrap();
        enc.finish().unwrap().len()
    }

    /// 线上真在用的那份 `data.json` 必须装得进预算。
    #[test]
    fn shipped_data_json_fits_the_transfer_budget() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/data.json");
        let gz = gzip_len(&path);
        assert!(
            within_data_budget(gz),
            "web/data.json gzip 后 {gz} B，超预算 {DATA_JSON_GZIP_BUDGET} B：先看 --split，别改这个数"
        );
        // 预算不许留成摆设：余量超过实测 50% 就等于没有预算，改大一点也照样绿
        assert!(
            DATA_JSON_GZIP_BUDGET <= gz * 3 / 2,
            "预算 {DATA_JSON_GZIP_BUDGET} B 相对实测 {gz} B 太松，拦不住人"
        );
    }

    /// 边界：正好等于预算算过，多一个字节就红。
    #[test]
    fn budget_boundary_rejects_one_byte_over() {
        assert!(within_data_budget(DATA_JSON_GZIP_BUDGET));
        assert!(!within_data_budget(DATA_JSON_GZIP_BUDGET + 1));
    }
}

/// W084：把「前端阈值与 core 逐字相等」这件事在 crate 内也钉一遍。
///
/// `scripts/check-thresholds.sh` 已经是 CI 门禁，但它读的是源码文本、跑在 shell 里；
/// 这里用同一份源文件再判一次，是为了让「阈值漂移」在 `cargo test` 阶段就红，
/// 而不是等 CI 跑到那道 shell 门禁。两份检查故意用不同的解析方式——同一段正则
/// 抄两遍，改错了会一起错。
#[cfg(test)]
mod threshold_parity {
    const CORE_CHECKS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../core/src/checks.rs");
    const WEB_CONST: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/constants.rs");

    fn read(path: &str) -> String {
        std::fs::read_to_string(path).unwrap_or_else(|e| panic!("读取 {path} 失败：{e}"))
    }

    /// 取 `pub const NAME … = VALUE;` 的右值。不用正则：这里只看两份源码文本，
    /// 逐字比对比「数值归一」更严——0.30 与 0.3 在两处写法不同就该改回一致。
    fn literal(text: &str, name: &str) -> String {
        let marker = format!("pub const {name}");
        let start = text
            .find(&marker)
            .unwrap_or_else(|| panic!("源码里找不到常量 {name}"));
        let rest = &text[start..];
        let eq = rest.find('=').expect("常量声明里没有等号");
        let semi = rest[eq + 1..].find(';').expect("常量声明里没有分号");
        rest[eq + 1..eq + 1 + semi].trim().to_string()
    }

    /// 常量上方紧挨着的文档注释。
    fn preceding_doc(text: &str, name: &str) -> String {
        let marker = format!("pub const {name}");
        let pos = text.find(&marker).expect("常量不存在");
        text[..pos]
            .lines()
            .rev()
            .take_while(|l| l.trim_start().starts_with("///"))
            .map(|l| l.trim())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn web_thresholds_are_verbatim_copies_of_core() {
        let core = read(CORE_CHECKS);
        let web = read(WEB_CONST);
        for name in ["DESC_MIN", "EMPTY_RATE_HIGH"] {
            assert_eq!(
                literal(&web, name),
                literal(&core, name),
                "前端 {name} 与 core 的写法漂移了：改一处必须同时改另一处"
            );
        }
    }

    #[test]
    fn every_threshold_names_its_core_counterpart() {
        let web = read(WEB_CONST);
        for name in ["DESC_MIN", "EMPTY_RATE_HIGH"] {
            let doc = preceding_doc(&web, name);
            assert!(
                doc.contains("checks::") || doc.contains("core"),
                "{name} 的注释没指向 core 对应常量：{doc}"
            );
        }
    }
}
