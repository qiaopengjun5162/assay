//! 复核命令的纯字符串逻辑，以及浏览器重算失败的分类。刻意不依赖 Leptos / web-sys，
//! 这样能在 native 下单测——命令少一个字符，评委就验不了；失败少一句话，
//! 读者就不知道下一步做什么。

use crate::platform::clipboard::CopyError;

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

/// 重算走到第几步。
///
/// 失败必须点名**哪一步、哪个文件**：只说「重算失败」，读者分不清是文件没了、
/// 字节读不出来，还是字节读到了但哈希不同——三件事的下一步动作完全不同，
/// 塌成一句话等于把判断工作原样退回给读者。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Detail,
    Preview,
}

impl Step {
    /// 这一步取的是哪个文件。名字与证据清单里的文件名逐字一致。
    pub const fn file_name(self) -> &'static str {
        match self {
            Step::Detail => "detail.json",
            Step::Preview => "preview.json",
        }
    }

    /// 第几步（从 1 数）。序号让「先重试还是先换机器」有先后可言。
    pub const fn ordinal(self) -> u8 {
        match self {
            Step::Detail => 1,
            Step::Preview => 2,
        }
    }

    pub fn label(self) -> String {
        format!("第 {} 步：取 {}", self.ordinal(), self.file_name())
    }
}

/// 比对哈希那一步的固定名字。它不是取数步骤，所以没有文件参数。
pub const MISMATCH_STEP: &str = "第 3 步：比对哈希";

/// 两侧哈希各印前多少位。
///
/// 12 位十六进制 = 48 bit，人眼扫一眼就能判「同不同」，又短到能塞进一行；
/// 印全 64 位会折成两行，两句一模一样的长串反而看不出差别在哪一位。
pub const FINGERPRINT_LEN: usize = 12;

/// 取哈希的前 [`FINGERPRINT_LEN`] 位，后面加省略号；短于这个长度的原样返回。
pub fn fingerprint(hash: &str) -> String {
    let head: String = hash.chars().take(FINGERPRINT_LEN).collect();
    if head.chars().count() < hash.chars().count() {
        format!("{head}…")
    } else {
        head
    }
}

/// 路径末段。整串 `evidence/<id>/detail.json` 在窄屏会折行，末段才是文件名。
pub fn file_name(path: &str) -> String {
    let tail = path.rsplit('/').next().unwrap_or(path);
    if tail.is_empty() {
        "（未登记文件）".to_string()
    } else {
        tail.to_string()
    }
}

/// 浏览器重算的失败。四类，各自的下一步动作不同，所以是四个变体而不是一句「失败」。
///
/// - [`VerifyFailure::NotFound`]：清单里的文件在站点上不存在（404 / 410，或清单本身
///   凑不齐两个文件）。多半是这批证据没发布全。
/// - [`VerifyFailure::Unreadable`]：文件在，但字节没读全（传输中断、5xx、读 body 出错）。
///   这是**这次请求**的问题，重试有意义。
/// - [`VerifyFailure::Mismatch`]：字节读到了，哈希与索引不同。带两侧前 12 位——
///   读者要据此判断是缓存、是拼错，还是这份证据被动过。
/// - [`VerifyFailure::Clipboard`]：重算之外的那条退路（复制命令）写不进剪贴板。
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum VerifyFailure {
    NotFound {
        step: Step,
        file: String,
        why: String,
    },
    Unreadable {
        step: Step,
        file: String,
        why: String,
    },
    Mismatch {
        expected: String,
        actual: String,
    },
    Clipboard(CopyError),
}

impl VerifyFailure {
    /// 文件不存在。`why` 照登原始原因（`HTTP 404` / 「只登记了 1 个文件」）。
    pub fn missing(step: Step, path: &str, why: impl Into<String>) -> Self {
        VerifyFailure::NotFound {
            step,
            file: file_name(path),
            why: why.into(),
        }
    }

    /// 文件在但字节读不出来。`why` 照登原文，不改写成「加载失败」。
    pub fn unreadable(step: Step, path: &str, why: impl Into<String>) -> Self {
        VerifyFailure::Unreadable {
            step,
            file: file_name(path),
            why: why.into(),
        }
    }

    /// HTTP 状态码分类：404 / 410 是「没有这个文件」，其余非 2xx 是「读不出来」。
    ///
    /// 这两种不能合并：404 重试一百次也还是 404，却值得去看发布；
    /// 5xx 往往重试一次就好。
    pub fn from_status(step: Step, path: &str, status: u16) -> Self {
        match status {
            404 | 410 => VerifyFailure::missing(step, path, format!("HTTP {status}")),
            _ => VerifyFailure::unreadable(step, path, format!("HTTP {status}")),
        }
    }

    /// 清单本身就不合形状（不是两个文件）。算「找不到」，因为缺的正是那份文件。
    pub fn from_file_count(count: usize, files: &[String]) -> Self {
        let path = files.first().map(String::as_str).unwrap_or("");
        VerifyFailure::missing(
            Step::Detail,
            path,
            format!("证据条目只登记了 {count} 个文件，凑不齐 detail.json 与 preview.json"),
        )
    }

    /// 哈希不同。两串都只留前 [`FINGERPRINT_LEN`] 位。
    pub fn mismatch(expected: &str, actual: &str) -> Self {
        VerifyFailure::Mismatch {
            expected: fingerprint(expected),
            actual: fingerprint(actual),
        }
    }

    /// 复制命令失败。`CopyError` 已经分好了「没有剪贴板」与「这次被拒」。
    pub fn clipboard(e: CopyError) -> Self {
        VerifyFailure::Clipboard(e)
    }

    /// 步骤名。指纹不同那一步没有文件可取，用固定名字。
    pub fn step_label(&self) -> String {
        match self {
            VerifyFailure::NotFound { step, .. } | VerifyFailure::Unreadable { step, .. } => {
                step.label()
            }
            VerifyFailure::Mismatch { .. } => MISMATCH_STEP.to_string(),
            VerifyFailure::Clipboard(_) => "复制命令".to_string(),
        }
    }

    /// 出事的文件名（比对那步是两份一起）。
    pub fn file_label(&self) -> String {
        match self {
            VerifyFailure::NotFound { file, .. } | VerifyFailure::Unreadable { file, .. } => {
                file.clone()
            }
            VerifyFailure::Mismatch { .. } => format!(
                "{} + {}",
                Step::Detail.file_name(),
                Step::Preview.file_name()
            ),
            VerifyFailure::Clipboard(_) => "复核命令".to_string(),
        }
    }

    /// 徽标上的短句。红只留给「不一致」，其余降级成警告色。
    pub fn chip(&self) -> &'static str {
        match self {
            VerifyFailure::NotFound { .. } => "文件不在",
            VerifyFailure::Unreadable { .. } => "读不到字节",
            VerifyFailure::Mismatch { .. } => "哈希不同",
            VerifyFailure::Clipboard(_) => "剪贴板不可用",
        }
    }

    /// 徽标配色：只有 `bad`（红）表示「声明与实际不一致」。
    pub fn tone(&self) -> &'static str {
        match self {
            VerifyFailure::Mismatch { .. } => "bad",
            _ => "warn",
        }
    }

    /// 出了什么事，一句话。原文原因照登，别改写成「加载失败」。
    pub fn headline(&self) -> String {
        match self {
            VerifyFailure::NotFound { file, why, .. } => {
                format!("没有这个文件：「{file}」（{why}）")
            }
            VerifyFailure::Unreadable { file, why, .. } => {
                format!("取到了「{file}」，但字节没读全（{why}）")
            }
            VerifyFailure::Mismatch { expected, actual } => format!(
                "索引记的是 {expected}，浏览器算出来的是 {actual}——两侧前 {FINGERPRINT_LEN} 位就不同"
            ),
            VerifyFailure::Clipboard(e) => format!("复制命令没成功：{e}"),
        }
    }

    /// 下一步做什么。每条都要能当场照做，不写「请稍后再试」。
    pub fn next_action(&self) -> String {
        match self {
            VerifyFailure::NotFound { .. } => {
                "先刷新页面再试一次；还不行就是这批证据没发布全或清单不全，改用下面的命令核对，并把这个文件名一并转告。"
                    .to_string()
            }
            VerifyFailure::Unreadable { .. } => {
                "点「重试」把这一步重新取一遍；一直失败就用下面的命令在终端里核对，别在页面上反复点。"
                    .to_string()
            }
            VerifyFailure::Mismatch { .. } => {
                "先点「重试」排除半份缓存；仍不同就是这份证据与索引对不上，用下面的命令复算完整哈希再据实报告。"
                    .to_string()
            }
            VerifyFailure::Clipboard(CopyError::Unavailable) => {
                "再点一次也一样：手动选中下面那段命令复制即可，剪贴板按钮在这台环境用不了。"
                    .to_string()
            }
            VerifyFailure::Clipboard(CopyError::Refused) => {
                "多半是页面失焦或被拒了一次：先点回页面，再点一次「复制命令」。".to_string()
            }
        }
    }

    /// 重试有没有意义。剪贴板失败不是重算失败，重试按钮属于重算那一路。
    pub fn retryable(&self) -> bool {
        !matches!(self, VerifyFailure::Clipboard(_))
    }
}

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

    /// 四类失败每条都要能说清「哪一步、哪个文件、下一步做什么」。
    ///
    /// 塌成一句「重算失败」是这次任务要治的病：读者分不出是文件没了还是被改过，
    /// 只能自己猜，而猜错方向的动作（反复重试 404）看不出是白费。
    #[test]
    fn every_failure_names_a_step_a_file_and_a_next_action() {
        let path = "evidence/abc/detail.json";
        let all = [
            VerifyFailure::from_status(Step::Detail, path, 404),
            VerifyFailure::from_status(Step::Preview, "evidence/abc/preview.json", 500),
            VerifyFailure::mismatch(&"a".repeat(64), &"b".repeat(64)),
            VerifyFailure::clipboard(CopyError::Unavailable),
        ];
        let mut steps = Vec::new();
        let mut files = Vec::new();
        let mut nexts = Vec::new();
        for f in &all {
            let step = f.step_label();
            let file = f.file_label();
            let next = f.next_action();
            assert!(!step.is_empty(), "缺步骤名：{f:?}");
            assert!(!file.is_empty(), "缺文件名：{f:?}");
            assert!(!f.headline().is_empty(), "缺现象说明：{f:?}");
            assert!(next.chars().count() >= 12, "下一步太短，照做不了：{next}");
            assert!(!f.chip().is_empty(), "徽标没字：{f:?}");
            steps.push(step);
            files.push(file);
            nexts.push(next);
        }
        // 步骤名与下一步都不能重复：重复等于又塌回一句话。
        for i in 0..all.len() {
            for j in (i + 1)..all.len() {
                assert_ne!(steps[i], steps[j], "两类失败的步骤名撞了");
                assert_ne!(nexts[i], nexts[j], "两类失败的下一步撞了");
            }
        }
        // 取数失败必须点名是哪个文件，而不是「证据文件」这种统称。
        assert_eq!(files[0], "detail.json");
        assert_eq!(files[1], "preview.json");
        assert_eq!(files[2], "detail.json + preview.json");
    }

    /// 404 / 410 与 5xx 分属两类：前者要去看发布，后者重试一次常常就好。
    #[test]
    fn missing_files_and_broken_reads_are_different_classes() {
        for code in [404u16, 410] {
            let f = VerifyFailure::from_status(Step::Detail, "evidence/a/detail.json", code);
            assert!(
                matches!(f, VerifyFailure::NotFound { .. }),
                "{code} 该算找不到"
            );
            assert!(f.headline().contains("没有这个文件"), "{}", f.headline());
            assert!(f.headline().contains("detail.json"), "{}", f.headline());
        }
        for code in [500u16, 502, 503, 429] {
            let f = VerifyFailure::from_status(Step::Preview, "evidence/a/preview.json", code);
            assert!(
                matches!(f, VerifyFailure::Unreadable { .. }),
                "{code} 该算读不到"
            );
            assert!(f.headline().contains("没读全"), "{}", f.headline());
            assert!(f.headline().contains("preview.json"), "{}", f.headline());
        }
    }

    /// 两侧指纹各 12 位：印全 64 位会折行，两句长串反而看不出差在哪。
    #[test]
    fn mismatch_shows_both_fingerprints_and_the_step() {
        let expected = "3f9a1c0d2e4b".to_string() + &"0".repeat(52);
        let actual = "0be1cafe9988".to_string() + &"1".repeat(52);
        let f = VerifyFailure::mismatch(&expected, &actual);
        let text = format!("{} {} {}", f.step_label(), f.file_label(), f.headline());
        assert_eq!(f.step_label(), MISMATCH_STEP);
        assert!(text.contains("3f9a1c0d2e4b"), "缺索引侧指纹：{text}");
        assert!(text.contains("0be1cafe9988"), "缺浏览器侧指纹：{text}");
        assert!(!text.contains(&"0".repeat(52)), "不该印全哈希：{text}");
        assert_eq!(f.tone(), "bad", "不一致才是红的唯一一处");
        assert!(f.headline().contains("12 位"), "{}", f.headline());
    }

    #[test]
    fn fingerprint_cuts_at_twelve_and_keeps_short_input() {
        assert_eq!(fingerprint(&"ab".repeat(32)), "abababababab…");
        assert_eq!(fingerprint("deadbeef0123"), "deadbeef0123");
        assert_eq!(fingerprint("abc"), "abc");
        // 恰好 12 位：没有可省的尾部，就不加省略号。
        assert_eq!(fingerprint("deadbeef0123"), "deadbeef0123");
    }

    /// 只有剪贴板失败不给「重试」：重试的是重算，剪贴板得重按复制。
    #[test]
    fn only_recompute_failures_are_retryable() {
        assert!(VerifyFailure::from_status(Step::Detail, "a/detail.json", 404).retryable());
        assert!(VerifyFailure::from_status(Step::Detail, "a/detail.json", 500).retryable());
        assert!(VerifyFailure::mismatch("a", "b").retryable());
        assert!(!VerifyFailure::clipboard(CopyError::Refused).retryable());
        assert!(!VerifyFailure::clipboard(CopyError::Unavailable).retryable());
    }

    /// 剪贴板失败的两种原因要分开说：一个换法复制，一个再点一次。
    #[test]
    fn clipboard_failures_give_different_way_out() {
        let none = VerifyFailure::clipboard(CopyError::Unavailable);
        let refused = VerifyFailure::clipboard(CopyError::Refused);
        assert!(
            none.next_action().contains("手动选中"),
            "{}",
            none.next_action()
        );
        assert!(
            refused.next_action().contains("再点一次"),
            "{}",
            refused.next_action()
        );
        assert!(none.headline().contains("剪贴板"), "{}", none.headline());
        assert!(
            refused.headline().contains("被浏览器拒绝"),
            "{}",
            refused.headline()
        );
    }

    /// 清单不合形状（只登记了 1 个文件）也算「找不到」，并把障碍写清楚。
    #[test]
    fn file_count_problem_is_a_missing_file() {
        let files = vec!["evidence/a/detail.json".to_string()];
        let f = VerifyFailure::from_file_count(files.len(), &files);
        assert!(matches!(
            f,
            VerifyFailure::NotFound {
                step: Step::Detail,
                ..
            }
        ));
        assert!(
            f.headline().contains("只登记了 1 个文件"),
            "{}",
            f.headline()
        );
        assert_eq!(f.file_label(), "detail.json");
        // 清单空着也得有话说，不能印一个空文件名。
        let empty = VerifyFailure::from_file_count(0, &[]);
        assert_eq!(empty.file_label(), "（未登记文件）");
    }

    /// 路径只取末段：整串 `evidence/<id>/detail.json` 在窄屏折三行。
    #[test]
    fn file_name_takes_the_last_segment() {
        assert_eq!(file_name("evidence/abc_=/preview.json"), "preview.json");
        assert_eq!(file_name("detail.json"), "detail.json");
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
