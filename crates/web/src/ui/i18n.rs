//! 文案字典：中文文案的键值表。
//!
//! 为什么要有一张表：同一个概念散在十个视图里各写一遍，就会出现「加载中」与
//! 「正在加载」两种写法，而没有任何测试会觉得这算错——两种写法的页面各自都通顺。
//! 收进一张表之后，「这个概念用哪个词」变成一次决定，漏词与不一致才有东西可判。
//!
//! 键的写法：`域.概念`，全小写 ASCII，只用 `.` 连。域是文案所在的层次
//! （`nav` 导航、`crumb` 面包屑、`state` 状态、`action` 动作），概念是它要说的事。
//!
//! 字典只管**文案**，不管排版：值里不放 HTML，也不带前后空格。间距由样式给，
//! 文案里塞空格会让「复制出来的说法」和「页面上看到的」不是同一串字符。
//!
//! 收口范围：这个文件只提供「词从哪来」。视图里换掉中文字面量是 W075 的事，
//! 那一步做完之后，「字典里有、页面上没用」和「页面上有、字典里没有」才都可判。

use std::borrow::Cow;

/// 一张表：键 → 中文文案。键不重复由 `keys_are_unique` 守。
const TEXTS: &[(&str, &str)] = &[
    // ---------- 导航 ----------
    ("nav.breadcrumb", "面包屑"),
    ("crumb.root", "数据集目录"),
    ("crumb.detail", "数据集详情"),
    ("crumb.proof", "证明"),
    ("crumb.proofs", "机器证明索引"),
    ("crumb.checks", "判定规则"),
    ("crumb.compare", "两批对比"),
    ("crumb.depts", "全部部门"),
    ("crumb.dept", "部门"),
    ("crumb.notfound", "页面不存在"),
    // ---------- 状态 ----------
    // 「加载中」是选定的那一种说法：另一写法「正在加载」不进表，视图里再出现就是漏词。
    ("state.loading", "加载中"),
    ("state.not_read", "没读到"),
    ("state.empty", "没有结果"),
    ("action.retry", "重试"),
];

/// 取文案。缺键返回**键名本身**，不 panic。
///
/// 为什么缺键不报错：键名写错在页面上会显示成 `crumb.rooot`，一眼能认出漏了哪一条，
/// 整页仍然可用；而 panic 在 wasm 里是把页面白屏，读者连「哪里漏了」都看不到。
/// 键名最终能不能漏，由 W075 的「视图里不许有中文字面量」那道门禁回答，
/// 这里不替它做判断。
pub(crate) fn t(key: &str) -> Cow<'static, str> {
    match TEXTS.iter().find(|(k, _)| *k == key) {
        Some((_, v)) => Cow::Borrowed(*v),
        None => Cow::Owned(key.to_string()),
    }
}

/// 文案重复：两条键指向同一串文字时，说明「同一个概念有了两个名字」。
///
/// 与 W075 的分工：那道门禁只能看见「视图里有没有字面量」，看不见「两条字面量
/// 是不是同一句话」。这正是历史上「加载中 / 正在加载」活下来的原因。
///
/// `cfg(test)` 是故意的：生产代码里没有任何地方该遍历这张表——用得上的是 `t`，
/// 留一个没人用的遍历入口在产物里，只会诱使后来的人「顺手」再抄一份。
#[cfg(test)]
pub(crate) fn duplicates() -> Vec<(&'static str, &'static str)> {
    let mut dup = Vec::new();
    for (i, (k1, v1)) in TEXTS.iter().enumerate() {
        for (k2, v2) in &TEXTS[i + 1..] {
            if v1 == v2 {
                dup.push((*k1, *k2));
            }
        }
    }
    dup
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 空串与前后空格都会让「页面上看到的」和「复制出来的」不一样。
    #[test]
    fn every_value_is_trimmed_and_not_empty() {
        for (k, v) in TEXTS {
            assert!(!v.is_empty(), "键 {k} 的文案是空的");
            assert_eq!(*v, v.trim(), "键 {k} 的文案带前后空格：{v:?}");
            assert!(
                !v.contains('<') && !v.contains('&'),
                "键 {k} 的文案里混进了标记：{v:?}——文案不是 HTML"
            );
        }
    }

    /// 键名是地址：拼错一个字母就静默拿不到词，所以格式统一由机器判。
    #[test]
    fn keys_are_namespaced_and_plain_ascii() {
        let mut seen = std::collections::BTreeSet::new();
        for (k, _) in TEXTS {
            assert!(
                k.contains('.'),
                "键 {k} 没分域（应为 `域.概念`）——不分域就分不清它归谁"
            );
            assert!(
                k.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '_'),
                "键 {k} 里有非小写 ASCII 字符：键要能从报错信息里一眼对照回代码"
            );
            assert!(seen.insert(*k), "键 {k} 出现了两次——后一条永远取不到");
        }
    }

    /// 缺键要把键名透出来，让读者在页面上就能认出漏了哪一条。
    #[test]
    fn missing_key_returns_the_key_itself() {
        assert_eq!(t("crumb.root"), "数据集目录");
        assert_eq!(t("crumb.rooot").as_ref(), "crumb.rooot");
        assert_eq!(t("").as_ref(), "");
    }

    /// 同一个概念有两个名字时这里必须红：这正是「加载中 / 正在加载」的入口。
    #[test]
    fn no_value_is_reused() {
        let dup = duplicates();
        assert!(
            dup.is_empty(),
            "这些键的文案逐字相同，说明同一个概念有两个名字：{dup:?}"
        );
    }
}
