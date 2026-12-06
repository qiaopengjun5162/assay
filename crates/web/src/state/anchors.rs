//! 章节锚点：把详情页上的某一段变成能分享的地址。
//!
//! 现在能分享的只有**整页**：详情页的「复制这一页链接」复制的是当前地址，
//! 想让人看「证据包那一段」只能补一句「往下滚到证据」。判定规则页的 `?hl=`、
//! 证明页的 `?t=` 各自实现了「按查询参数滚到某个 id」——第三处再抄一遍，
//! 就是第三种写法、第三个会读错的地方。
//!
//! 这里把「章节」收成一张**白名单**，三条约定都由测试钉住：
//!
//! 1. **只认登记过的名字**。地址栏是手改得动的，`?s=<script>` 不该被拼进
//!    任何东西；认不出就当没写——回退页首，不 panic、不空白。
//! 2. **段落名就是 DOM id**。地址里的 `?s=evidence` 与页面上的 `id="evidence"`
//!    逐字一致，抄链接的人一眼能对上；多一层映射表只会多一处能改漏。
//! 3. **滚动照顾「减弱动效」**。系统开了这个偏好就不做平滑动画——
//!    平滑滚动本身是不适来源，而读者开了它就是想少动一点。
//!
//! 与行级锚点的分工：`?hl=<规则 id>` 与 `?t=<定理名>` 的取值来自数据
//! （core 的规则登记表、`TopProofs.lean` 里的定理名），没法预先写成白名单，
//! 那两处继续各用各的解析；共用的只有「滚到哪个 id」这一步。

use crate::shell::{
    hash_query_string, scroll_to_id_after_render, scroll_to_id_instant, urlencoding,
};

/// 详情页上可以在地址栏里点名的段落。
///
/// 顺序就是页面上的顺序——`ALL` 被用来做一致性自检，所以顺序也要有意义。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Section {
    /// 六维体检卡。
    Dims,
    /// 字段声明与实际列对不上的地方（只在确实对不上时渲染）。
    Mismatch,
    /// AI 解读（只在产物里带了解读时渲染）。
    Explain,
    /// 证据包：哈希、原始文件、浏览器内重算。
    Evidence,
    /// 证明入口。
    Proof,
}

impl Section {
    pub(crate) const ALL: [Section; 5] = [
        Section::Dims,
        Section::Mismatch,
        Section::Explain,
        Section::Evidence,
        Section::Proof,
    ];

    /// 地址栏里的名字，同时也是 DOM id。
    ///
    /// `evidence` 早在 W022 之前就是这个 id（首屏按钮「跳到证据」滚的就是它），
    /// 所以这里不许改成 `sec-evidence` 之类：改一次，旧链接就静默失效。
    pub(crate) fn key(self) -> &'static str {
        match self {
            Section::Dims => "dims",
            Section::Mismatch => "mismatch",
            Section::Explain => "explain",
            Section::Evidence => "evidence",
            Section::Proof => "proof",
        }
    }

    /// DOM id。与 `key` 同一份，不另设字段——两处各存一份就有改漏的可能。
    pub(crate) fn id(self) -> &'static str {
        self.key()
    }

    /// 给读者看的名字，用在链接的 `title` 与无障碍标签里。
    pub(crate) fn label(self) -> &'static str {
        match self {
            Section::Dims => "六维体检",
            Section::Mismatch => "字段对不上的地方",
            Section::Explain => "AI 解读",
            Section::Evidence => "证据包",
            Section::Proof => "证明",
        }
    }

    /// 白名单解析。大小写、编码过的值一律不认——`?s=Evidence` 与 `%45vidence`
    /// 看着像同一个东西，认下来只会让「为什么这条链接不滚」变成一道谜题。
    pub(crate) fn from_key(key: &str) -> Option<Section> {
        Section::ALL.into_iter().find(|s| s.key() == key)
    }

    /// 这一段的直链：`#/detail/<id>?s=<key>`。
    ///
    /// 数据集 id 要按 URL 编码（里面有 `+ / =`），段落名是白名单里的纯小写 ASCII，
    /// 不需要编码。
    pub(crate) fn href(self, dataset_id: &str) -> String {
        format!("#/detail/{}?s={}", urlencoding(dataset_id), self.key())
    }
}

/// 从查询串里取段落。缺键、空值、不在白名单里，一律 `None`（回退页首）。
///
/// 参数是「查询串」而不是「整个 hash」：调用方已经有一份 `hash_query_string()`，
/// 再从这里自己切一次 `?` 就会出现两条不一样的解析规则。
pub(crate) fn from_query(query: &str) -> Option<Section> {
    query
        .split('&')
        .find_map(|kv| {
            kv.split_once('=')
                .filter(|(k, _)| *k == "s")
                .map(|(_, v)| v)
        })
        .and_then(Section::from_key)
}

/// 滚到这一段。
///
/// 两件事必须一起做对：
///
/// - **等一帧**。视图是现渲染的，元素此刻还没进 DOM，立刻滚就是滚个空。
/// - **读 `prefers-reduced-motion`**。开了就换成瞬时定位；不做平滑动画
///   天然尊重这个偏好，也不必让读者去等一段他明确表示不想看的动画。
pub(crate) fn scroll_to(section: Section) {
    if reduced_motion() {
        scroll_to_id_instant(section.id());
    } else {
        scroll_to_id_after_render(section.id());
    }
}

/// 系统是否要求减弱动效。
///
/// 取不到就当作**没有**开：浏览器不支持 `matchMedia` 或是无 DOM 的测试环境时，
/// 按默认（有动画）走，比反过来「静默关掉所有滚动」更接近读者预期。
fn reduced_motion() -> bool {
    web_sys::window()
        .and_then(|w| w.match_media("(prefers-reduced-motion: reduce)").ok())
        .flatten()
        .is_some_and(|m| m.matches())
}

/// 页面载入时按 `?s=` 定位；没写或写错就什么都不做（停在页首）。
///
/// 抽成一个函数而不是让每个视图自己写 `if let`：三个视图各写一遍，
/// 就会出现「详情页认 `?s=`、别的页不认」这种没人能一眼看出来的差异。
pub(crate) fn jump_from_address_bar() {
    if let Some(section) = from_query(&hash_query_string()) {
        scroll_to(section);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 地址与段落必须双向一致：写出去能读回来，读回来还是同一段。
    ///
    /// 这条看起来只是「往返一致」，实际防的是两件真事：白名单漏登记一段
    /// （链接点了不滚）和两段共用同一个名字（点了滚到别处）。
    #[test]
    fn every_section_round_trips_through_the_address_bar() {
        for s in Section::ALL {
            let href = s.href("HuZoVx_QGmxtyEgbHu_Ulw%3D%3D");
            let query = href.split_once('?').expect("直链必须带查询串").1;
            assert_eq!(from_query(query), Some(s), "{href} 读不回 {s:?}");
        }
    }

    /// id 与地址里的名字是同一份，且五段互不重复。
    ///
    /// 两段同名时后一段永远不会被滚到，而页面上两段都在——这种错没有任何
    /// 视觉痕迹，只有点了链接的人知道「怎么滚错了」。
    #[test]
    fn ids_are_unique_and_equal_to_the_query_keys() {
        let mut seen = std::collections::BTreeSet::new();
        for s in Section::ALL {
            assert_eq!(s.id(), s.key(), "{s:?} 的 id 与地址名不一致");
            assert!(seen.insert(s.id()), "两段用了同一个 id：{}", s.id());
        }
        assert_eq!(seen.len(), Section::ALL.len());
    }

    /// 非法名字回退页首（`None`），**不 panic**。
    ///
    /// 地址栏是手改得动的：`?s=<script>`、`?s=Evidence`、`?s=evidence%20`
    /// 都只是「这一段不存在」，不是错误。页面必须照常可用。
    #[test]
    fn unknown_section_names_are_ignored_not_fatal() {
        for bad in [
            "",
            "s=",
            "s=Evidence",
            "s=evidence%20",
            "s=%45vidence",
            "s=<script>",
            "s=nope",
            "x=evidence",
            "evidence",
        ] {
            assert_eq!(from_query(bad), None, "{bad:?} 不该被认成某一段");
        }
    }

    /// 查询串里有别的键时不能看错：证明页的 `?t=`、判定规则页的 `?hl=`、
    /// 分页的 `?p=` 都可能同时出现。
    #[test]
    fn other_query_keys_do_not_leak_in() {
        assert_eq!(
            from_query("p=2&s=evidence&t=empty_1_2"),
            Some(Section::Evidence)
        );
        assert_eq!(from_query("s=proof&p=2"), Some(Section::Proof));
        // `s` 必须整键相等：`sx=` / `xs=` 都不是它。
        assert_eq!(from_query("sx=evidence"), None);
        assert_eq!(from_query("xs=evidence"), None);
    }

    /// 直链要落在详情页上，且把数据集 id 编进路径——id 里有 `+ / =`，
    /// 不编码会被浏览器当成路径分隔符。
    #[test]
    fn hrefs_point_at_the_detail_route_with_an_encoded_id() {
        let href = Section::Evidence.href("a+b/c=");
        let tail = href
            .strip_prefix("#/detail/")
            .unwrap_or_else(|| panic!("没落在详情页：{href}"));
        let (path, query) = tail.split_once('?').expect("直链必须带查询串");
        assert_eq!(path, "a%2Bb%2Fc%3D", "id 里的 + / = 没逐字符编码：{href}");
        assert_eq!(query, "s=evidence");
        // 反解回路由，确认它落在详情页而不是别的视图上。
        match crate::shell::parse_route(&href) {
            crate::shell::Route::Detail(id) => assert_eq!(id, "a+b/c="),
            other => panic!("直链没落在详情页：{other:?}"),
        }
    }

    /// 段落名是纯小写 ASCII：它是地址的一部分，混进大写或中文就得再引一套
    /// 编码规则，而地址栏里那条规则越少越不容易错。
    #[test]
    fn section_keys_are_plain_ascii() {
        for s in Section::ALL {
            assert!(
                s.key()
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
                "{s:?} 的名字里有非小写 ASCII 字符：{}",
                s.key()
            );
            assert!(!s.label().is_empty(), "{s:?} 没有给人看的名字");
        }
    }
}
