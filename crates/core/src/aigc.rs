//! 生成合成内容的**隐式**标识。
//!
//! 依据：《人工智能生成合成内容标识办法》（2025-09-01 施行）与强制国标
//! 《网络安全技术 人工智能生成合成内容标识方法》。两份都要求两件事：
//!
//! - **显式标识**：给人看，文字提示「这是 AI 生成的」；
//! - **隐式标识**：给机器读，写在元数据里，至少要说清「哪一段、谁提供的」。
//!
//! 本仓库的显式标识早就有了——报告里那个「## AI 解读」标题就是文字提示，
//! 页面上也带「AI 解读」徽标。缺的是隐式那一半：**文字一旦离开
//! `explanations.json`（被复制进报告、被贴进文档、被转给别人），
//! 就没有任何东西说明它是生成的**。
//!
//! ## 内容编号为什么用哈希，不用流水号
//!
//! 流水号只能证明「我发过一条」，证明不了「你手上这条就是我发的那条」——
//! 而后者才是这个编号存在的理由。这里的内容编号是**正文文本的 SHA-256**：
//! 读者把这段文字重新算一遍，对得上就是原文，对不上就是被改过。
//! 与仓库其他地方「每条结论你都能自己验」同一个口径，也省掉了
//! 「编号发号器」这种东西。
//!
//! 注意算的是**去掉首尾空白后**的正文：复制一段话时首尾空白基本不可控，
//! 把空白算进编号会让「原样复制」也验不过——那这个编号就成了负担。
//!
//! ## 标识长什么样
//!
//! 落在 Markdown 里是一段 HTML 注释：渲染时看不见，源文件里完整存在，
//! 也不会破坏「报告里印的 SHA-256」那些行（它们靠字符串查找定位）。
//!
//! ```text
//! <!-- aigc-implicit
//! kind: ai-generated-text
//! provider: 秦托邦智能体工坊
//! content-id: sha256:...
//! -->
//! ```

use crate::evidence::hex;
use sha2::{Digest, Sha256};

/// 服务提供者名称。标识办法要求写「名称或编码」。
///
/// 换运营主体时改这里——它是产物里唯一写死的主体信息，别让它和真实主体
/// 悄悄不一致（挂了别人的名字，比不挂更难解释）。
pub const PROVIDER: &str = "秦托邦智能体工坊";

/// 内容种类。目前只有解释层一种生成合成内容；以后加别的就在这儿加常量。
pub const KIND_EXPLANATION: &str = "ai-generated-text";

/// 注释块的起始标记。解析与生成都认这一个字面量。
pub const MARKER: &str = "<!-- aigc-implicit";

/// 正文的内容编号：`sha256:` + 64 位小写十六进制。
pub fn content_id_of(text: &str) -> String {
    let digest = Sha256::digest(text.trim().as_bytes());
    format!("sha256:{}", hex(&digest))
}

/// 一条隐式标识的三个必填字段。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Label {
    pub kind: String,
    pub provider: String,
    pub content_id: String,
}

impl Label {
    pub fn new(kind: &str, content_id: &str) -> Self {
        Self {
            kind: kind.to_string(),
            provider: PROVIDER.to_string(),
            content_id: content_id.to_string(),
        }
    }
}

/// 渲染成 Markdown 注释块（结尾带换行）。
pub fn label_block(label: &Label) -> String {
    format!(
        "{MARKER}\nkind: {}\nprovider: {}\ncontent-id: {}\n-->\n",
        label.kind, label.provider, label.content_id
    )
}

/// 从一段 Markdown 里读回隐式标识。三个字段缺一就当没有——半截标识比没有更糟：
/// 它看起来像「已标识」，实际说不清是哪一段。
pub fn parse_label(md: &str) -> Option<Label> {
    let start = md.find(MARKER)? + MARKER.len();
    let rest = md.get(start..)?;
    let end = rest.find("-->")?;
    let body = rest.get(..end)?;
    let field = |name: &str| -> Option<String> {
        body.lines()
            .find_map(|l| {
                l.strip_prefix(name)?
                    .trim()
                    .strip_prefix(':')
                    .map(str::trim)
            })
            .map(str::to_string)
            .filter(|v| !v.is_empty())
    };
    Some(Label {
        kind: field("kind")?,
        provider: field("provider")?,
        content_id: field("content-id")?,
    })
}

/// 校验「标识里写的编号」确实是「这段正文」的编号。
///
/// 返回 `Err` 时给出人话：改了正文没改编号、或编号根本不合形状。
pub fn verify(text: &str, label: &Label) -> Result<(), String> {
    let want = content_id_of(text);
    if !label.content_id.starts_with("sha256:") || label.content_id.len() != "sha256:".len() + 64 {
        return Err(format!("内容编号形状不对：{}", label.content_id));
    }
    if label.content_id != want {
        return Err(format!(
            "内容编号与正文不符：标识写 {}，正文算出 {want}",
            label.content_id
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "样例空值率偏高，取用时先确认字段含义。建议先联系提供部门补说明。";

    #[test]
    fn label_roundtrips_through_markdown() {
        let id = content_id_of(TEXT);
        let md = format!(
            "## AI 解读\n\n{TEXT}\n\n{}",
            label_block(&Label::new(KIND_EXPLANATION, &id))
        );
        let got = parse_label(&md).expect("刚写进去的标识必须读得回来");
        assert_eq!(got.kind, KIND_EXPLANATION);
        assert_eq!(got.provider, PROVIDER);
        assert_eq!(got.content_id, id);
        assert!(verify(TEXT, &got).is_ok(), "原样正文必须验得过");
    }

    #[test]
    fn content_id_ignores_surrounding_whitespace() {
        // 复制一段话时首尾空白不可控。把空白算进编号，「原样复制」也会验不过。
        let a = content_id_of(TEXT);
        let b = content_id_of(&format!("\n\n  {TEXT}  \n"));
        assert_eq!(a, b);
    }

    #[test]
    fn edited_text_breaks_the_content_id() {
        let id = content_id_of(TEXT);
        let label = Label::new(KIND_EXPLANATION, &id);
        let edited = TEXT.replace("联系提供部门", "直接忽略");
        let err = verify(&edited, &label).unwrap_err();
        assert!(err.contains("不符"), "错误信息要说清对不上：{err}");
    }

    #[test]
    fn malformed_content_id_is_named_as_such() {
        // 两条反例各违反一个条件：只测 "42"（前缀错且长度错）抓不住把 `||`
        // 改成 `&&` 的变异——那时「前缀对、长度错」会被当成形状合法，
        // 落到下一条检查报「不符」。错误信息必须点名「形状不对」，
        // 才守得住「说清错在哪」这个承诺（变异测试实测抓到过）。
        for bad in ["42", "sha256:42"] {
            let label = Label::new(KIND_EXPLANATION, bad);
            let err = verify(TEXT, &label).unwrap_err();
            assert!(err.contains("形状不对"), "编号 {bad} 的错误信息：{err}");
        }
    }

    /// 「前缀对」与「长度对」是两个条件，不能合成一个。
    ///
    /// 判形状用的是 `!starts_with("sha256:") || len != 66`。把 `||` 写成 `&&`，
    /// 则「长度刚好 66 但前缀不是 sha256:」这一种会绕过形状检查，直接掉进
    /// 「与正文不符」——两种错误的处置不一样：形状不对说明这条编号根本不是我们
    /// 发的（要查谁写的），不符说明正文被改过（要查改了什么）。合成一条就是把
    /// 这两种事故混成一个说法。
    #[test]
    fn a_right_length_id_with_the_wrong_prefix_is_a_shape_error() {
        // 长度正好等于「sha256: + 64 位」，但前缀不是 sha256:
        let want_len = "sha256:".len() + 64;
        let impostor = "x".repeat(want_len);
        assert_eq!(impostor.len(), want_len);
        let err = verify(TEXT, &Label::new(KIND_EXPLANATION, &impostor)).unwrap_err();
        assert!(
            err.contains("形状不对"),
            "前缀不对就是形状不对，不能报成「与正文不符」：{err}"
        );

        // 反过来：前缀对、长度不对，也必须是形状错误。
        let short = format!("sha256:{}", "0".repeat(63));
        let err = verify(TEXT, &Label::new(KIND_EXPLANATION, &short)).unwrap_err();
        assert!(err.contains("形状不对"), "{err}");

        // 前缀对、长度也对，只是值不同 —— 这一种才是「与正文不符」。
        let wrong = format!("sha256:{}", "0".repeat(64));
        let err = verify(TEXT, &Label::new(KIND_EXPLANATION, &wrong)).unwrap_err();
        assert!(err.contains("不符"), "{err}");
    }

    #[test]
    fn half_a_label_reads_as_no_label() {
        // 少 provider：读出来是 None，而不是一个看起来完整、其实缺字段的标识。
        let md = format!(
            "{MARKER}\nkind: {KIND_EXPLANATION}\ncontent-id: sha256:{}\n-->\n",
            "0".repeat(64)
        );
        assert!(parse_label(&md).is_none());
        assert!(parse_label("没有任何标识的报告").is_none());
        // 有起始标记没结束标记：同样当没有，别把后面整篇都吃掉
        assert!(parse_label(&format!("{MARKER}\nkind: x\n")).is_none());
    }
}
