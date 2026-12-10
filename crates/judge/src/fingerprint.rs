//! 样例表格指纹：证明命题里印的那个 `sha256`。
//!
//! 为什么搬到这里：实时模式要在浏览器里当场算它——页面现场抓到的字节要和存证的
//! `preview.json` 对账，而它原先住在 `assay-core` 的 `proof.rs`，`core` 带着 `ureq`
//! 与 `std::thread`，编不到 `wasm32-unknown-unknown`。判定链已经搬进本 crate，
//! 指纹是判定链的输出之一，必须跟着走（见 D122）。
//!
//! 格式是**历史包袱，一个字符都不能改**：`proofs.json` 与 `web/data.json` 里已经
//! 印着按这个格式算出来的哈希（见 `docs/ARCHITECTURE.md` 第 5 节第 4 条）。它是
//! Python `json.dumps(rows, ensure_ascii=False)` 的形状——分隔符是「逗号 + 空格」，
//! 不是紧凑 JSON。把分隔符改成紧凑的不会让任何编译或现有测试红，只会让全部历史
//! 指纹当场失配，而失配的表现是「证明与证据对不上」，排查起来像数据问题。

use crate::util::hex;
use sha2::{Digest, Sha256};

/// 与 Python `json.dumps(rows, ensure_ascii=False)` 同格式：分隔符带空格。
///
/// 单元格用 `serde_json::to_string` 转义，所以引号与反斜杠按 JSON 规则处理；
/// 非 ASCII 原样输出（`ensure_ascii=False`）。
pub fn python_json(rows: &[Vec<String>]) -> String {
    let parts: Vec<String> = rows
        .iter()
        .map(|r| {
            let cells: Vec<String> = r
                .iter()
                .map(|c| serde_json::to_string(c).unwrap_or_else(|_| "\"\"".into()))
                .collect();
            format!("[{}]", cells.join(", "))
        })
        .collect();
    format!("[{}]", parts.join(", "))
}

/// 证明命题里用的**样例指纹**：对解析后的表格做一次规范化序列化再哈希。
///
/// 注意它和证据的 `sha256` 不是一回事：证据哈希算的是平台原始响应字节，
/// 这里的指纹算的是从那些字节解析出来的表格。两者绑在一起才能证明
/// 「证的是已落盘的那份 `preview.json`」——指纹能由证据文件重算出来，
/// 就说明证明不是拿现场重抓的数据生成的（见 `AGENTS.md` 不变量 2）。
///
/// 实时模式里它是**唯一可对账的口径**：上游响应里的访问计数会被我们自己的请求
/// 推高，整响应字节不可复现（见 D122），能逐字节对上的只有这张表。
pub fn fingerprint(rows: &[Vec<String>]) -> String {
    let mut h = Sha256::new();
    h.update(python_json(rows).as_bytes());
    hex(&h.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows() -> Vec<Vec<String>> {
        vec![
            vec!["部门".into(), "说明".into()],
            vec!["民宗委".into(), "含\"引号\"与\\反斜杠".into()],
        ]
    }

    /// 格式必须逐字等于 Python `json.dumps(..., ensure_ascii=False)`：
    /// 逗号后一个空格、方括号内侧无空格、非 ASCII 不转义。
    #[test]
    fn python_json_matches_python_dumps_shape() {
        assert_eq!(
            python_json(&rows()),
            r#"[["部门", "说明"], ["民宗委", "含\"引号\"与\\反斜杠"]]"#
        );
    }

    /// 空表与单行表也要有确定形状：证明里有「没有数据行」的样例。
    #[test]
    fn python_json_of_empty_and_header_only() {
        assert_eq!(python_json(&[]), "[]");
        assert_eq!(python_json(&[vec!["a".into()]]), r#"[["a"]]"#);
    }

    /// 指纹对内容敏感，否则「证明对象 = 存证对象」那条断言就是空转。
    #[test]
    fn fingerprint_changes_with_one_cell() {
        let a = vec![vec!["部门".to_string()], vec!["民宗委".to_string()]];
        let mut b = a.clone();
        b[1][0].push('。');
        assert_ne!(fingerprint(&a), fingerprint(&b), "改一个字符指纹却没变");
    }

    /// 同一个输入必须给同一个答案（纯判定层的最低要求）。
    #[test]
    fn fingerprint_is_deterministic() {
        assert_eq!(fingerprint(&rows()), fingerprint(&rows()));
        assert_eq!(fingerprint(&rows()).len(), 64, "SHA-256 十六进制 64 位");
    }

    /// golden：钉住「逗号 + 空格」这个格式。
    ///
    /// 换成紧凑 JSON（`[["a","b"]]`）会让全部历史指纹失配，而失配的表现是
    /// 「证明与证据对不上」——看起来像数据问题，不像格式问题。所以这里给一个
    /// 独立的期望值，而不是拿 `fingerprint` 自己算一遍再比。
    #[test]
    fn fingerprint_golden_pins_the_separator_format() {
        let t = vec![vec!["a".into(), "b".into()], vec!["c".into()]];
        // sha256('[["a", "b"], ["c"]]')，由 Python 现算，不拿本函数自证
        assert_eq!(
            fingerprint(&t),
            "3aafec9ce63065d49bda3bb397224d730d9c3e9d8c7ac2d8148be4e779c96917"
        );
    }

    /// 与已发布产物逐字对账：这张表是 `web/evidence/05azA69gM5LYZEhkgZlOYA__/preview.json`
    /// 解析出来的 6 行（表头 + 5 行样例），`web/data.json` 里它的 `proof.sha256` 是
    /// `a8960342…`。实时模式在浏览器里对同一份响应算出的指纹必须等于这个值——
    /// 这条测试就是「实时与存证可比」的可执行基准。
    ///
    /// 表格内容变了（上游真的更新了样例）这里会红，那是真信号，由人判断。
    #[test]
    fn fingerprint_of_shipped_sample_table_matches_data_json() {
        let t: Vec<Vec<String>> = vec![
            vec![
                "主键",
                "分类代码",
                "分类名称",
                "创建人",
                "创建时间",
                "修改人",
                "修改时间",
                "备注",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            vec!["27", "HW27", "含锑废物", "", "1582166050000", "", "", ""]
                .into_iter()
                .map(String::from)
                .collect(),
            vec![
                "6",
                "HW06",
                "废有机溶剂与含有机溶剂废物",
                "",
                "1582166050000",
                "",
                "",
                "",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            vec!["43", "HW47", "含钡废物", "", "1582166050000", "", "", ""]
                .into_iter()
                .map(String::from)
                .collect(),
            vec![
                "33",
                "HW33",
                "无机氰化物废物",
                "",
                "1582166050000",
                "",
                "",
                "",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            vec!["36", "HW36", "石棉废物", "", "1582166050000", "", "", ""]
                .into_iter()
                .map(String::from)
                .collect(),
        ];
        assert_eq!(
            fingerprint(&t),
            "a8960342e9df3ac86e857a8aa50744dc46fccdd73a57c48b7776d14d66005286"
        );
    }
}
