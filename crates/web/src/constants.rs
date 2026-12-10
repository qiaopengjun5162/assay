//! 前端判定阈值的唯一来源。
//!
//! `DESC_MIN` / `EMPTY_RATE_HIGH` **不再是副本**：自实时模式起 web 依赖
//! `assay-judge`（纯判定层，无 IO，编得到 wasm），两个阈值直接 re-export，
//! 与 `crates/judge/src/checks.rs` 是同一个常量。
//!
//! 副本存在的唯一理由是「web 不能依赖 core」——那条理由随 judge 一起消失了。
//! 而「两份文本相等」本来就比「只有一份定义」弱：改一处忘另一处要等门禁跑完才知道，
//! 且门禁比的是文本，`0.30` 与 `0.3` 的写法差异还要额外归一才不误报。
//!
//! 历史事故：阈值曾散在四个文件，首页说 1,234 条「说明过短」、详情页把同一条
//! 显示成「有说明」，两份数字出自同一份数据却互相打脸，且没有任何测试会红。
//! 见 `crates/judge/src/checks.rs` 模块文档与 D30。
//!
//! 门禁没有撤掉，只是换了守的东西：`scripts/check-thresholds.sh` 现在红的是
//! **web 侧又出现第二份字面量定义**。

/// 说明文字少于这么多字算「说明过短」。与 `checks::DESC_MIN` 是同一个常量，不是副本。
pub use assay_judge::checks::DESC_MIN;

/// 空值率高于这个比例算「偏高」。与 `checks::EMPTY_RATE_HIGH` 是同一个常量，不是副本。
pub use assay_judge::checks::EMPTY_RATE_HIGH;

// 「停更」不再在前端判：`core::checks::CYCLE_TABLE` 是唯一来源，
// 导出时算成 `Row.stopped` 一个布尔值。这里原来有一份三字符串镜像，
// 和 core 那份比的是「列表一样不一样」——真正该保证的是「结论一样」，
// 而两份实现永远做不到这一点，所以镜像连同比对项一起删了。

/// `web/data.json` 的**传输**体积预算（gzip 后）。
///
/// 为什么按 gzip 而不是原始字节：评委手机上会不会白屏，取决于链路上实际要传多少；
/// 服务器到浏览器默认就压。2026-12-05 实测：原文 1,114,537 B → gzip 195,636 B（17.6%）。
///
/// 配额 320 KiB。2026-12-08 加了 500 条解读（每条约 90 字）后 gzip 从 140 KiB 长到
/// 249 KiB——文案层是榜单的一部分，不能算「意外膨胀」。真超了，正确的动作是
/// 上分片（`just export --split`），**不是**改这个数。
// 只被测试用：它是门禁的阈值，不是页面运行时读的数。挂 `cfg(test)` 是为了
// 不在 wasm 产物里留一个没人用的常量（dead_code 会被 clippy 点名）。
#[cfg(test)]
pub const DATA_JSON_GZIP_BUDGET: usize = 320 * 1024;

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

/// 阈值只钉取值，不比两份文本。
///
/// 原来这两条测试（`web_thresholds_are_verbatim_copies_of_core` /
/// `every_threshold_names_its_core_counterpart`）读两份源码文本比字面量。web 改成
/// `pub use` 之后「副本漂移」在编译期就不可能发生，它们会退化成「断言两个恒等的
/// 东西相等」——看着像在防什么，其实防不住任何东西。
///
/// 剩下真正会被改坏的是**取值本身**（有人顺手把 10 改成 8），所以这里钉绝对值；
/// 「两边是同一个常量」由 `pub use` 保证，不需要测试。
#[cfg(test)]
mod threshold_parity {
    use super::*;

    #[test]
    fn thresholds_keep_their_documented_values() {
        assert_eq!(DESC_MIN, 10, "说明字数阈值被改了");
        assert!(
            (EMPTY_RATE_HIGH - 0.3).abs() < f64::EPSILON,
            "空值率阈值被改了：{}",
            EMPTY_RATE_HIGH
        );
    }
}
