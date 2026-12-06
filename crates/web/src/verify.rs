//! 复核命令的纯字符串逻辑。刻意不依赖 Leptos / web-sys，
//! 这样能在 native 下单测——命令少一个字符，评委就验不了。

/// 把站点内的相对路径拼成绝对 URL。
///
/// 页面印出的命令会被评委复制到自己的电脑上跑。`curl -O evidence/...` 没有主机，
/// 干净环境下必然 `Could not resolve host`；开着代理时更糟，会拿到一张错误页
/// 假装成功。所以命令里必须是绝对地址。
///
/// `base` 取页头地址：`location.origin()` + `location.pathname()`，
/// 形如 `https://user.github.io/assay/`（结尾斜杠）或本地 `http://localhost:8080/`。
pub fn absolute_url(base: &str, file: &str) -> String {
    let base = base.trim_end_matches('/');
    let file = file.trim_start_matches('/');
    format!("{base}/{file}")
}

/// 生成一条可复制到任意机器执行的 SHA-256 复核命令。
///
/// 字节序必须与 core 的 `evidence::EVIDENCE_SPLIT` 一致：detail ‖ 分隔符 ‖ preview。
/// 下面的 `printf` 字面量是**副本**，由 `scripts/check-evidence-marker.sh` 守逐字一致（D57）。
/// 文件格式不对（不足两个路径 / 没有目录）时返回空串，页面不显示空命令。
pub fn verify_command(base: &str, files: &[String]) -> String {
    if files.len() < 2 {
        return String::new();
    }
    let Some((dir, _)) = files.first().and_then(|f| f.rsplit_once('/')) else {
        return String::new();
    };
    let detail = files
        .first()
        .map(|f| absolute_url(base, f))
        .unwrap_or_default();
    let preview = files
        .get(1)
        .map(|f| absolute_url(base, f))
        .unwrap_or_default();
    format!(
        r#"mkdir -p {dir} && cd {dir} && curl -O {detail} && curl -O {preview}
(cat detail.json; printf '\n--split--\n'; cat preview.json) | shasum -a 256"#
    )
}

/// 浏览器内重算的按钮与结果徽标文案。
///
/// 为什么抽成常量而不是写在 `detail.rs` 的视图里：徽标读起来像在替数据下结论
/// （「一致」），而它其实只说了一件事——**哈希对得上**。文案散落在视图里时，
/// 改一处、另一处还是老话，页面上就会出现「这块说一致、那块说没问题」的分叉，
/// 而没有任何测试会发现它。所以文案只有这一份，详情页引用它。
pub const BTN_IDLE: &str = "在浏览器里重算 SHA-256";
pub const BTN_RUNNING: &str = "正在重算…";
/// 成功只承诺「哈希一致」，不许暗示「数据没问题」。
pub const BADGE_MATCH: &str = "哈希一致";
pub const BADGE_MISMATCH: &str = "哈希不一致，这份证据被动过";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_path_becomes_absolute() {
        assert_eq!(
            absolute_url(
                "https://qiaopengjun5162.github.io/assay/",
                "evidence/a/detail.json"
            ),
            "https://qiaopengjun5162.github.io/assay/evidence/a/detail.json"
        );
    }

    #[test]
    fn base_without_trailing_slash_also_works() {
        assert_eq!(
            absolute_url("http://localhost:8080", "/evidence/a/preview.json"),
            "http://localhost:8080/evidence/a/preview.json"
        );
    }

    #[test]
    fn command_uses_absolute_urls_and_keeps_split_marker() {
        let files: Vec<String> = [
            "evidence/HuZoVx_QGmxtyEgbHu_Ulw__/detail.json",
            "evidence/HuZoVx_QGmxtyEgbHu_Ulw__/preview.json",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let cmd = verify_command("https://example.github.io/assay/", &files);
        assert!(
            cmd.contains("curl -O https://example.github.io/assay/evidence/HuZoVx_QGmxtyEgbHu_Ulw__/detail.json"),
            "命令里必须是绝对 URL，不能是相对的 evidence/...：{cmd}"
        );
        assert!(
            !cmd.contains("-O evidence/"),
            "相对 URL 会 curl 失败：{cmd}"
        );
        assert!(
            cmd.contains("printf '\\n--split--\\n'"),
            "分隔符丢了：{cmd}"
        );
        assert!(cmd.contains("shasum -a 256"), "少了哈希命令：{cmd}");
        assert!(cmd.starts_with("mkdir -p evidence/HuZoVx_QGmxtyEgbHu_Ulw__ && cd "));
    }

    #[test]
    fn malformed_files_produce_no_command() {
        assert_eq!(verify_command("https://x.io/", &[]), "");
        // 没有目录层级时抽不出工作目录，宁可不显示也不给一条会跑坏的命令
        let one = vec!["detail.json".to_string()];
        assert_eq!(verify_command("https://x.io/", &one), "");
    }

    /// 徽标与按钮文案只有一份：详情页必须引用常量，不许把中文再抄一遍。
    ///
    /// 抄一遍不会编译失败，只会让「改一处、另一处还是老话」安静地发生——
    /// 而重算徽标恰好是最容易被读成「数据没问题」的那句话，说错就得改两处。
    #[test]
    fn badge_wording_comes_from_one_constant() {
        // 路径写死是故意的：这道测试防的就是「把详情页搬走，然后常量没人引用了」
        // ——路径不对时 include_str! 直接编译失败，比断言变红更早。
        let page = include_str!("views/detail.rs");
        assert!(page.contains("BADGE_MATCH"), "详情页没引用成功徽标常量");
        assert!(page.contains("BADGE_MISMATCH"), "详情页没引用失败徽标常量");
        assert!(page.contains("BTN_IDLE"), "按钮文案也要引用常量");
        assert!(
            !page.contains(r#"<span class="chip ok">"一致"</span>"#),
            "详情页还在手写「一致」徽标：两处文案会各走各的"
        );
        assert!(
            !page.contains("在浏览器里重算 SHA-256"),
            "按钮文案被抄成了字面量"
        );

        // 成功只承诺「哈希一致」。少这两个字，读者就会把它读成「数据没问题」。
        assert!(
            BADGE_MATCH.contains("哈希"),
            "成功徽标必须点明是哈希一致：{BADGE_MATCH}"
        );
        assert!(BADGE_MISMATCH.contains("哈希"), "{BADGE_MISMATCH}");
        assert!(
            !BADGE_MATCH.contains("没问题") && !BADGE_MATCH.contains("真实"),
            "徽标不许越界承诺数据本身：{BADGE_MATCH}"
        );
    }
}
