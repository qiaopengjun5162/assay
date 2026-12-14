//! 相关性排序：命中落在名称、部门、说明里，权重完全不同。
//!
//! 归 W029 所有。
//!
//! **为什么需要它**：W028 把说明（AI 解读正文）也建进索引之后，搜「停更」命中的
//! 是三百多行——它们全都只在说明里提到这个词（真实产物里名称含「停更」的是 0 条）。
//! 平权排序会把「部门就叫统计局」的那些行和「说明里顺口提了统计局」的那些行混在
//! 一起，用户翻三屏才找到自己认识的那一条。
//!
//! 只有三档：名称 3 / 部门 2 / 说明 1。不再细分命中次数、词元覆盖率、命中位置——
//! 每多一档细分，就得在页面上解释一次「为什么这条排在前面」，而用户要的只是
//! 「我要找的那条在前几屏」。三档是一句话能说清的：**名称里写着 > 部门是它 >
//! 说明里提过**。
//!
//! 同档保持传入顺序；传入顺序是索引的建表顺序（产物里的行序），也就是没搜关键词时
//! 用户看到的顺序。所以「空关键词 = 默认顺序」不需要额外代码——它只是没被排过序。

use super::index::Hit;

/// 按相关度给出命中行的顺序：名称命中 → 部门命中 → 说明命中，同档保持输入顺序。
pub fn order(hits: &[Hit]) -> Vec<usize> {
    let mut ranked: Vec<&Hit> = hits.iter().collect();
    // `sort_by_key` 是稳定排序：同档的两条不会互换位置。
    ranked.sort_by_key(|h| std::cmp::Reverse(weight(h)));
    ranked.into_iter().map(|h| h.doc).collect()
}

/// 一行里最强的那个字段。三处都中，算名称。
fn weight(hit: &Hit) -> u8 {
    let f = hit.fields;
    if f.name {
        3
    } else if f.dept {
        2
    } else if f.note {
        1
    } else {
        // 索引只把命中的行返回出来，理论上到不了这里。给 0 而不是 panic：
        // 排错顺序比整页白屏好。
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::select::index::Fields;

    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "测试 helper：三个 bool 就是 `Fields { name, dept, note }` 的三个字段；写 helper 的初衷就是把测试里的 `Hit { doc: 0, fields: Fields { name: false, dept: true, note: false } }` 缩成一行，换成 builder 反而把测试可读性弄差。"
    )]
    fn hit(doc: usize, name: bool, dept: bool, note: bool) -> Hit {
        Hit {
            doc,
            fields: Fields { name, dept, note },
        }
    }

    #[test]
    fn a_name_hit_comes_before_a_department_hit() {
        let hits = [hit(0, false, true, false), hit(1, true, false, false)];
        assert_eq!(order(&hits), vec![1, 0]);
    }

    #[test]
    fn a_department_hit_comes_before_a_note_hit() {
        let hits = [hit(0, false, false, true), hit(1, false, true, false)];
        assert_eq!(order(&hits), vec![1, 0]);
    }

    #[test]
    fn the_strongest_field_decides_a_row_that_hit_several() {
        // 2 号三处都中，按名称那一档排：压过只有部门的 1 号，也压过只有说明的 0 号。
        let hits = [
            hit(0, false, false, true),
            hit(1, false, true, false),
            hit(2, true, true, true),
        ];
        assert_eq!(order(&hits), vec![2, 1, 0]);
    }

    #[test]
    fn ties_keep_the_input_order() {
        // 输入顺序 3、1、0 都是部门档：输出必须原样保持这个相对次序，
        // 按行号重排（0、1、3）是另一件事——那会打乱建表顺序。
        let hits = [
            hit(3, false, true, false),
            hit(1, false, true, false),
            hit(2, true, false, false),
            hit(0, false, true, false),
        ];
        assert_eq!(order(&hits), vec![2, 3, 1, 0]);
    }

    #[test]
    fn everything_in_one_tier_keeps_the_input_order() {
        // 空关键词时调用方根本不建索引（顺序 = 默认行序）；这里是它的等价情形：
        // 全部同档，order 就是原样抄一遍。
        let hits: Vec<Hit> = (0..5).map(|doc| hit(doc, false, false, true)).collect();
        assert_eq!(order(&hits), (0..5).collect::<Vec<_>>());
    }

    #[test]
    fn no_hits_stay_empty() {
        assert!(order(&[]).is_empty());
    }
}
