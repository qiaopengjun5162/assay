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

/// 平台用这几种写法表达「停更」。对应 `scoring::STOPPED_CYCLES`。
///
/// 不要从 `cycle_label() == "停更"` 反推——那等于把判定建立在展示文案上，
/// 改一句翻译就会让筛选器和评分悄悄分叉。
pub const STOPPED_CYCLES: [&str; 3] = ["-1", "999", "不更新"];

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
pub const DATA_JSON_GZIP_BUDGET: usize = 240 * 1024;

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
