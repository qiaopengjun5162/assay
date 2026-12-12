//! `check-pr-body` —— PR 正文必须先说清「目标 / 路径 / 通过标准」。
//!
//! 为什么需要它：模板写了三段，可模板约束不了任何人。实测今天没有任何一道门禁读 PR 正文
//! （`merge-guard.sh` / `check-main-green.sh` / `check-pr-target.sh` 都只看分支与 checks），
//! 于是「开工前先复述三件事」全靠自觉。模板里的说明一律放进 HTML 注释，就是为了让
//! 「原样提交的模板」在这道门禁下是红的：剥掉注释后三段皆空。
//!
//! ## 刻意不检查
//!
//! - 不查三段的**顺序**：读者关心的是三件事在不在，不是排在第几行。
//! - 不查**重复**：同一段写两遍不判红，判定只看第一处——重复是噪音，不是缺段。
//! - 不查**措辞**，也不查「通过标准」里有没有贴命令输出：那是评审人的事，门禁只保证
//!   这三段存在、且不是空的。
//!
//! ## 必须照搬的细节
//!
//! - **正文只在 GitHub 上**。本地没有这个事实：没有 `--body` / `--body-file` / `PR_BODY`
//!   就跳过退 0（与 `scripts/check-pr-target.sh` 同一口径），约束力由 `--selftest` 的反例
//!   提供。但在 CI 的 pull_request 里没拿到正文是**配置错**（`GITHUB_BASE_REF` 有值而
//!   `PR_BODY` 没设），退 2 而不是悄悄跳过——门禁静默失效比没有门禁更糟。
//! - **模板也要查**。`.github/PULL_REQUEST_TEMPLATE.md` 缺三段标题就在本地红：这是这道门禁
//!   唯一能在 `just check` 里真的拦住的东西（正文那半边在本地永远跳过）。
//! - 先剥 HTML 注释、再认代码围栏：注释里的 `## 目标` 不算标题，围栏里的示例也不算。
//! - 未勾选的复选框行整行不算内容：把模板别处的框搬进来充数等于没填。
//!
//! 退出码：0 通过或本地跳过 / 1 缺段或段空 / 2 用法或环境不对。

use std::io::Write;
use std::path::{Path, PathBuf};

/// 三段的段名。顺序即模板顺序，但判定不看顺序（见模块头）。
const SECTIONS: [&str; 3] = ["目标", "路径", "通过标准"];

/// 一段至少这么多个非空白字符才算写了东西。`TBD` / `待补` / `（请填写）` 都够不着。
const MIN_CHARS: usize = 12;

/// 模板相对仓库根的路径。
const TEMPLATE: &str = ".github/PULL_REQUEST_TEMPLATE.md";

pub fn cli(argv: &[String]) -> u8 {
    let parsed = match crate::parse(argv, &["root", "body", "body-file"], &["selftest"]) {
        Ok(p) => p,
        Err(err) => {
            eprintln!(
                "{err}\n  assay-gates check-pr-body [--root <仓库根>] [--body <正文>] \
                 [--body-file <路径>] [--selftest]"
            );
            return 2;
        }
    };
    if parsed.has("selftest") {
        return selftest();
    }
    let root = crate::flag_path(&parsed, "root")
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));

    let mut problems = check_template(&root);
    let body = match body_source(&parsed) {
        Ok(b) => b,
        Err(err) => {
            eprintln!("{err}");
            return 2;
        }
    };
    if let Some(text) = &body {
        problems.extend(check_body(text));
    }
    report(&problems, body.is_none())
}

/// 正文从哪来。`None` = 本地没有这个事实（跳过）；`Err` = 环境或配置不对。
fn body_source(parsed: &crate::Parsed) -> Result<Option<String>, String> {
    if let Some(text) = parsed.flags.get("body") {
        return Ok(Some(text.clone()));
    }
    if let Some(path) = crate::flag_path(parsed, "body-file") {
        let bytes = std::fs::read(&path)
            .map_err(|e| format!("读不到 --body-file {}：{e}", path.display()))?;
        return Ok(Some(String::from_utf8_lossy(&bytes).into_owned()));
    }
    if let Ok(text) = std::env::var("PR_BODY") {
        // 设了就算数，哪怕空串：空正文在 PR 上就该红，不能退化成「没这个事实」。
        return Ok(Some(text));
    }
    let in_pr_ci = std::env::var("GITHUB_BASE_REF")
        .map(|v| !v.is_empty())
        .unwrap_or(false);
    if in_pr_ci {
        return Err("在 CI 的 pull_request 里却没拿到 PR 正文：PR_BODY 没设。\
                     这道门禁在 PR 上必须真跑——静默跳过等于没有门禁。"
            .to_string());
    }
    Ok(None)
}

/// 越界清单：每条一句原因。空表表示合格。
pub fn check_body(body: &str) -> Vec<String> {
    let parsed = sections(body);
    let mut bad = Vec::new();
    for name in SECTIONS {
        match section_body(&parsed, name) {
            None => bad.push(format!(
                "正文缺「{name}」段：模板的说明在 HTML 注释里，原样提交等于没填"
            )),
            Some(text) => {
                let n = substance(text);
                if n < MIN_CHARS {
                    bad.push(format!(
                        "「{name}」段只有 {n} 个有效字符（至少 {MIN_CHARS}）：\
                         占位符、注释与未勾选的框都不算内容"
                    ));
                }
            }
        }
    }
    bad
}

/// 模板那一半：三段标题必须还在。模板正文是注释，所以只查标题、不查内容。
pub fn check_template(root: &Path) -> Vec<String> {
    let path = root.join(TEMPLATE);
    let Ok(bytes) = std::fs::read(&path) else {
        return vec![format!(
            "读不到 {TEMPLATE}：模板没了，这道门禁就只剩 CI 那半边"
        )];
    };
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let parsed = sections(&text);
    SECTIONS
        .iter()
        .filter(|name| section_body(&parsed, name).is_none())
        .map(|name| format!("{TEMPLATE} 里缺「{name}」段：模板与门禁分叉，PR 作者就看不到该填什么"))
        .collect()
}

/// 剥掉 HTML 注释（含跨行）。注释没闭合时原样留下后半段——宁可多认一段文字，
/// 也不把没闭合的注释后面的真内容全吞掉。
fn strip_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        match rest[start + 4..].find("-->") {
            Some(end) => rest = &rest[start + 4 + end + 3..],
            None => {
                out.push_str(&rest[start..]);
                return out;
            }
        }
    }
    out.push_str(rest);
    out
}

/// 围栏标记：三个反引号或三个波浪线开头。围栏内的行既不是标题也不是内容。
fn fence_char(trimmed: &str) -> Option<char> {
    if trimmed.starts_with("```") {
        Some('`')
    } else if trimmed.starts_with("~~~") {
        Some('~')
    } else {
        None
    }
}

/// ATX 标题的标题文字。`##目标` 不算标题（CommonMark 要求 `#` 后有空白），
/// `###` 这种纯装饰行也不算。
fn heading(line: &str) -> Option<String> {
    let hashes = line.chars().take_while(|c| *c == '#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let rest = &line[hashes..];
    if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let title = rest.trim().trim_end_matches('#').trim();
    if title.is_empty() {
        None
    } else {
        Some(title.to_string())
    }
}

/// 切成 `(标题文字, 该段正文)`。注释已剥、围栏内的行已跳过、换行已归一。
fn sections(text: &str) -> Vec<(String, String)> {
    let clean = strip_comments(&text.replace("\r\n", "\n"));
    let mut out: Vec<(String, String)> = Vec::new();
    let mut fence: Option<char> = None;
    let mut current: Option<usize> = None;
    for line in clean.lines() {
        let trimmed = line.trim();
        if let Some(mark) = fence_char(trimmed) {
            if fence == Some(mark) {
                fence = None;
            } else if fence.is_none() {
                fence = Some(mark);
            }
            continue;
        }
        if fence.is_some() {
            continue;
        }
        if let Some(title) = heading(trimmed) {
            out.push((title, String::new()));
            current = Some(out.len() - 1);
            continue;
        }
        if let Some(idx) = current {
            out[idx].1.push_str(line);
            out[idx].1.push('\n');
        }
    }
    out
}

/// 第一处标题以段名开头的段。标题带后缀说明（`## 目标（要解决什么）`）照样命中。
fn section_body<'a>(parsed: &'a [(String, String)], name: &str) -> Option<&'a str> {
    parsed
        .iter()
        .find(|(title, _)| title.starts_with(name))
        .map(|(_, body)| body.as_str())
}

/// 一段里「真的写了东西」的字符数：先剔除未勾选的复选框行，再数非空白字符。
fn substance(body: &str) -> usize {
    body.lines()
        .filter(|line| !is_unchecked_box(line))
        .flat_map(|line| line.chars())
        .filter(|c| !c.is_whitespace())
        .count()
}

/// `- [ ] …` / `* [ ] …` / 裸 `[ ] …`：没勾的框等于没填。
fn is_unchecked_box(line: &str) -> bool {
    let t = line.trim_start();
    let t = t
        .strip_prefix("- ")
        .or_else(|| t.strip_prefix("* "))
        .unwrap_or(t);
    t.starts_with("[ ]")
}

fn report(problems: &[String], skipped: bool) -> u8 {
    if problems.is_empty() {
        if skipped {
            println!(
                "跳过正文判定：本地没有 PR 正文这个事实（要 --body / --body-file / PR_BODY）。"
            );
            println!("模板三段齐；判定逻辑的反例见 --selftest，PR 上的真跑在 CI 里。");
        } else {
            println!("PR 正文三段齐（目标 / 路径 / 通过标准），每段都有实质内容。");
        }
        return 0;
    }
    let err = std::io::stderr();
    let mut err = err.lock();
    let _ = writeln!(err, "PR 正文不合格（{} 处）：", problems.len());
    for why in problems {
        let _ = writeln!(err, "  {why}");
    }
    let _ = writeln!(
        err,
        "\n模板在 {TEMPLATE}：三段各写清一件事，说明文字在 HTML 注释里，不会被当成已填内容。"
    );
    1
}

/// selftest 的一组样本：`(名字, 正文, 是否应当报, 说明)`。
type Scenario = (&'static str, String, bool, &'static str);

const GOAL: &str = "让 PR 正文先把目标、路径与通过标准说清楚";
const PATH: &str = "新增 crates/gates/src/prbody.rs，并接线五处";
const PASS: &str = "just check 全绿，缺段的 PR 在 CI 上判红";

/// 边界钉子：12 个非空白字符放过，11 个判红。
const EXACT_12: &str = "一二三四五六七八九十壹贰";
const EXACT_11: &str = "一二三四五六七八九十壹";

fn three(goal: &str, path: &str, pass: &str) -> String {
    format!("## 目标\n{goal}\n\n## 路径\n{path}\n\n## 通过标准\n{pass}\n")
}

/// 负向自测：造缺段、空段、占位符样本，证明「判红」真的有约束力；
/// 再拿真模板跑一遍，证明门禁在当前仓库上是绿的。
fn selftest() -> u8 {
    let cases: Vec<Scenario> = vec![
        ("三段齐全", three(GOAL, PATH, PASS), false, "每段都有实质内容"),
        (
            "缺「路径」段",
            format!("## 目标\n{GOAL}\n\n## 通过标准\n{PASS}\n"),
            true,
            "少一段就红",
        ),
        (
            "三段只剩模板注释",
            "## 目标\n<!-- 填什么 -->\n\n## 路径\n<!-- 填什么 -->\n\n## 通过标准\n<!-- 填什么 -->\n"
                .to_string(),
            true,
            "剥掉注释后三段皆空：原样提交的模板必须是红的",
        ),
        (
            "内容只有占位符",
            three("TBD", "待补", "（请填写）"),
            true,
            "占位符够不着 12 字",
        ),
        (
            "标题写在代码围栏里",
            format!("```md\n## 目标\n{GOAL}\n\n## 路径\n{PATH}\n\n## 通过标准\n{PASS}\n```\n"),
            true,
            "围栏里的示例不算标题",
        ),
        (
            "标题写在 HTML 注释里",
            format!("<!--\n## 目标\n{GOAL}\n## 路径\n{PATH}\n## 通过标准\n{PASS}\n-->\n"),
            true,
            "注释里的标题不算",
        ),
        (
            "标题带后缀说明",
            format!(
                "## 目标（要解决什么）\n{GOAL}\n\n## 路径（怎么走）\n{PATH}\n\n## 通过标准（做到哪算完）\n{PASS}\n"
            ),
            false,
            "段名后带说明不误判",
        ),
        (
            "未勾选复选框充数",
            three("- [ ] 未改统计口径\n- [ ] 产物一致\n", PATH, PASS),
            true,
            "没勾的框不算内容",
        ),
        (
            "CRLF 正文",
            three(GOAL, PATH, PASS).replace('\n', "\r\n"),
            false,
            "换行风格不影响判定",
        ),
        ("空正文", String::new(), true, "空正文缺三段"),
        (
            "重复段第二处为空",
            format!("{}\n## 目标\n\n", three(GOAL, PATH, PASS)),
            false,
            "只认第一处，不查重复（刻意不检查）",
        ),
        (
            "恰好 12 字",
            three(EXACT_12, PATH, PASS),
            false,
            "边界：12 个非空白字符放过",
        ),
        (
            "11 字",
            three(EXACT_11, PATH, PASS),
            true,
            "边界：11 个非空白字符判红",
        ),
    ];

    let mut failed = 0usize;
    let total = cases.len() + 3;
    for (name, body, should_report, why) in &cases {
        let reported = !check_body(body).is_empty();
        if reported == *should_report {
            println!("PASS {name}：{why}");
        } else {
            failed += 1;
            let want = if *should_report { "报" } else { "不报" };
            println!("FAIL {name}：期望{want}，实际 {body:?}");
        }
    }

    // 模板那一半：真模板必须绿，缺段的模板必须红，读不到模板也必须红。
    let tmp = crate::TempDir::new("prbody");
    let good =
        "## 目标\n<!-- 填什么 -->\n\n## 路径\n<!-- 填什么 -->\n\n## 通过标准\n<!-- 填什么 -->\n";
    let missing = "## 目标\n<!-- 填什么 -->\n\n## 路径\n<!-- 填什么 -->\n";
    tmp.write(TEMPLATE, good);
    let green_good = check_template(&tmp.path).is_empty();
    tmp.write(TEMPLATE, missing);
    let green_missing = check_template(&tmp.path).is_empty();
    let green_absent = check_template(&tmp.join("nope")).is_empty();
    for (name, green, should_be_green, why) in [
        (
            "模板三段齐",
            green_good,
            true,
            "只查标题，注释里的说明不算缺",
        ),
        (
            "模板缺「通过标准」",
            green_missing,
            false,
            "模板与门禁分叉要红",
        ),
        ("模板读不到", green_absent, false, "模板没了不能当绿"),
    ] {
        if green == should_be_green {
            println!("PASS {name}：{why}");
        } else {
            failed += 1;
            let want = if should_be_green { "绿" } else { "红" };
            println!("FAIL {name}：期望{want}，实际相反");
        }
    }

    println!("自测：{}/{} 通过", total - failed, total);
    if failed == 0 {
        0
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    #[test]
    fn every_scenario_behaves_as_declared() {
        assert_eq!(
            super::selftest(),
            0,
            "check-pr-body 的负向自测必须全过：有一组样本不按预期红/绿，\
             说明这道门禁的约束力只是看起来在"
        );
    }

    #[test]
    fn the_real_template_still_has_all_three_sections() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let problems = super::check_template(&root);
        assert!(
            problems.is_empty(),
            "真模板必须过这道门禁，否则 PR 作者看不到该填什么：{problems:?}"
        );
    }

    #[test]
    fn unchecked_boxes_do_not_count_as_content() {
        assert_eq!(super::substance("- [ ] 未勾选\n- [ ] 另一条\n"), 0);
        assert!(super::substance("- [x] 已跑对齐检查\n") > 0);
    }

    #[test]
    fn comments_are_stripped_before_counting() {
        let parsed = super::sections("## 目标\n<!-- 说明文字 -->\n");
        let body = super::section_body(&parsed, "目标").expect("标题在");
        assert_eq!(super::substance(body), 0, "注释里的字不能算成已填内容");
    }
}
