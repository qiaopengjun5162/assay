//! 章节锚点：把详情页上的某一段变成能分享的地址。
//!
//! 现在能分享的只有**整页**：详情页的「复制这一页链接」复制的是当前地址，
//! 想让人看「证据包那一段」只能补一句「往下滚到证据」。判定规则页的 `?hl=`、
//! 证明页的 `?t=` 各自实现了「按查询参数滚到某个 id」——第三处再抄一遍，
//! 就是第三种写法、第三个会读错的地方。
//!
//! 这里把「章节」收成一张**白名单**，四条约定都由测试钉住：
//!
//! 1. **只认登记过的名字**。地址栏是手改得动的，`?s=<script>` 不该被拼进
//!    任何东西；认不出就当没写——回退页首，不 panic、不空白。
//! 2. **段落名就是 DOM id**。地址里的 `?s=d-evidence` 与页面上的 `id="d-evidence"`
//!    逐字一致，抄链接的人一眼能对上；多一层映射表只会多一处能改漏。
//! 3. **滚动照顾「减弱动效」**。系统开了这个偏好就不做平滑动画——
//!    平滑滚动本身是不适来源，而读者开了它就是想少动一点。
//! 4. **焦点跟着落点走**。只滚不聚焦，用键盘的人跳完仍从页首继续 Tab，
//!    「跳到了这一段」对他们等于没发生。所以落点元素带 `tabindex="-1"`，
//!    滚到位之后把焦点送过去（`preventScroll`：位置已经由滚动决定，
//!    别再让浏览器按自己的方式重算一次）。
//!
//! 名字统一带 `d-` 前缀（`d-verdict` / `d-schema` / `d-raw`）：这七段只出现在
//! 详情页上，前缀让地址栏里一眼认得出是哪一段。旧链接里的 `?s=evidence`
//! 这类裸名字仍然认（见 `LEGACY`）——W022 之前就有人把这种地址发出去了，
//! 改名不能把它们变成静默失效的死链。
//!
//! 与行级锚点的分工：`?hl=<规则 id>` 与 `?t=<定理名>` 的取值来自数据
//! （core 的规则登记表、`TopProofs.lean` 里的定理名），没法预先写成白名单，
//! 那两处继续各用各的解析；共用的只有「滚到哪个 id」这一步。

use crate::shell::{
    hash_query_string, scroll_to_id_after_render, scroll_to_id_instant, urlencoding,
};

/// 详情页上可以在地址栏里点名的段落。
///
/// 顺序就是页面上的顺序——**顺序本身就是结论**：先结论，再凭据，最后原始材料。
/// `ALL` 被用来做一致性自检与章节导航，所以这个顺序也真的在用。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Section {
    /// 抬头与结论卡：名称、部门、结论句、体检时间、证据入口。
    Verdict,
    /// 六维体检卡。
    Dims,
    /// AI 解读。
    Explain,
    /// 声明字段与实际列的逐列对照。
    Mismatch,
    /// 证据包：哈希、原始文件、浏览器内重算。
    Evidence,
    /// 证明入口与定理跳转。
    Proof,
    /// 原始响应：证据里落盘的那两个 JSON。
    Raw,
}

/// 旧地址里的段落名。只出不进：写新链接一律用 `key()`，这些名字留着是为了
/// 让已经发出去的 `?s=evidence` 还能落在同一段上。
///
/// 值必须与新名字指向同一段；两段共用一个旧名时后一段永远滚不到。
const LEGACY: [(&str, Section); 5] = [
    ("dims", Section::Dims),
    ("mismatch", Section::Mismatch),
    ("explain", Section::Explain),
    ("evidence", Section::Evidence),
    ("proof", Section::Proof),
];

impl Section {
    pub(crate) const ALL: [Section; 7] = [
        Section::Verdict,
        Section::Dims,
        Section::Explain,
        Section::Mismatch,
        Section::Evidence,
        Section::Proof,
        Section::Raw,
    ];

    /// 地址栏里的名字，同时也是 DOM id。
    ///
    /// 前缀 `d-` 是 W039 定的：同一页七段，地址栏里要一眼认出是哪一段。
    /// 裸名字（`evidence` 等）继续由 `LEGACY` 认，改名不会让旧链接静默失效。
    pub(crate) fn key(self) -> &'static str {
        match self {
            Section::Verdict => "d-verdict",
            Section::Dims => "d-dims",
            Section::Explain => "d-explain",
            Section::Mismatch => "d-schema",
            Section::Evidence => "d-evidence",
            Section::Proof => "d-proof",
            Section::Raw => "d-raw",
        }
    }

    /// DOM id。与 `key` 同一份，不另设字段——两处各存一份就有改漏的可能。
    pub(crate) fn id(self) -> &'static str {
        self.key()
    }

    /// 给读者看的名字，用在链接的 `title` 与无障碍标签里。
    pub(crate) fn label(self) -> &'static str {
        match self {
            Section::Verdict => "结论",
            Section::Dims => "六维体检",
            Section::Explain => "AI 解读",
            Section::Mismatch => "声明字段与实际列",
            Section::Evidence => "证据包",
            Section::Proof => "证明",
            Section::Raw => "原始响应",
        }
    }

    /// 白名单解析。大小写、编码过的值一律不认——`?s=Evidence` 与 `%45vidence`
    /// 看着像同一个东西，认下来只会让「为什么这条链接不滚」变成一道谜题。
    ///
    /// 先认现行名字、再认旧名字：两者没有一个重合（现行名字都带 `d-` 前缀），
    /// 所以这个顺序不会改掉任何一条的归属。
    pub(crate) fn from_key(key: &str) -> Option<Section> {
        Section::ALL
            .into_iter()
            .find(|s| s.key() == key)
            .or_else(|| {
                LEGACY
                    .into_iter()
                    .find(|(legacy, _)| *legacy == key)
                    .map(|(_, s)| s)
            })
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

/// 滚到这一段，并把焦点送到落点。
///
/// 三件事必须一起做对：
///
/// - **等一帧**。视图是现渲染的，元素此刻还没进 DOM，立刻滚就是滚个空。
/// - **读 `prefers-reduced-motion`**。开了就换成瞬时定位；不做平滑动画
///   天然尊重这个偏好，也不必让读者去等一段他明确表示不想看的动画。
/// - **把焦点放上去**。理由见文件头第 4 条。
pub(crate) fn scroll_to(section: Section) {
    if reduced_motion() {
        scroll_to_id_instant(section.id());
    } else {
        scroll_to_id_after_render(section.id());
    }
    focus_after_render(section.id());
}

/// 等一帧再把焦点放到落点元素上。
///
/// `prevent_scroll`：滚到哪由 [`scroll_to`] 决定，聚焦若再按自己的规则滚一次，
/// 两段动画会互相打断。落点元素必须带 `tabindex="-1"`——普通 `<section>` 不可聚焦。
fn focus_after_render(id: &str) {
    use wasm_bindgen::prelude::*;
    let id = id.to_string();
    let cb = Closure::<dyn FnMut()>::new(move || {
        let el = crate::shell::window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id(&id))
            .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok());
        if let Some(el) = el {
            let opts = web_sys::FocusOptions::new();
            opts.set_prevent_scroll(true);
            let _ = el.focus_with_options(&opts);
        }
    });
    if let Some(w) = crate::shell::window() {
        let _ =
            w.set_timeout_with_callback_and_timeout_and_arguments_0(cb.as_ref().unchecked_ref(), 0);
    }
    cb.forget();
}

/// 系统是否要求减弱动效。
///
/// 取不到就当作**没有**开：浏览器不支持 `matchMedia` 或是无 DOM 的测试环境时，
/// 按默认（有动画）走，比反过来「静默关掉所有滚动」更接近读者预期。
fn reduced_motion() -> bool {
    crate::shell::window()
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

    /// id 与地址里的名字是同一份，且七段互不重复。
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

    /// 页面顺序是「结论 → 凭据 → 原始材料」：`ALL` 的顺序就是这个主张，
    /// 顺序错了导航跟着错，而且没有任何编译错会提醒。
    #[test]
    fn section_order_is_conclusion_then_basis_then_raw_material() {
        let order: Vec<&str> = Section::ALL.iter().map(|s| s.key()).collect();
        assert_eq!(
            order,
            vec![
                "d-verdict",
                "d-dims",
                "d-explain",
                "d-schema",
                "d-evidence",
                "d-proof",
                "d-raw"
            ],
            "顺序变了就要连锚点、走查和文档一起改"
        );
        // 结论必须排在所有凭据之前，原始材料必须在最后。
        let at = |k: &str| order.iter().position(|x| *x == k).unwrap();
        assert!(at("d-verdict") < at("d-dims") && at("d-dims") < at("d-schema"));
        assert!(at("d-schema") < at("d-evidence") && at("d-evidence") < at("d-raw"));
    }

    /// 旧名字继续认，且与新名字指向同一段——改名不能把发出去的链接变成死链。
    #[test]
    fn legacy_names_still_land_on_their_section() {
        for (legacy, section) in LEGACY {
            assert_eq!(
                from_query(&format!("s={legacy}")),
                Some(section),
                "{legacy}"
            );
            assert_ne!(legacy, section.key(), "{legacy} 与现行名字重了");
            // 现行名字里不能有旧名字：有的话 `from_key` 的顺序就成了判据。
            assert!(
                !Section::ALL.iter().any(|s| s.key() == legacy),
                "{legacy} 已经是现行名字，`LEGACY` 里不该再写一遍"
            );
        }
        assert_eq!(from_query("s=evidence"), Some(Section::Evidence));
    }

    /// 非法名字回退页首（`None`），**不 panic**。
    ///
    /// 地址栏是手改得动的：`?s=<script>`、`?s=Evidence`、`?s=d-evidence%20`
    /// 都只是「这一段不存在」，不是错误。页面必须照常可用。
    #[test]
    fn unknown_section_names_are_ignored_not_fatal() {
        for bad in [
            "",
            "s=",
            "s=Evidence",
            "s=d-evidence%20",
            "s=%45vidence",
            "s=<script>",
            "s=nope",
            "x=d-evidence",
            "d-evidence",
        ] {
            assert_eq!(from_query(bad), None, "{bad:?} 不该被认成某一段");
        }
    }

    /// 查询串里有别的键时不能看错：证明页的 `?t=`、判定规则页的 `?hl=`、
    /// 分页的 `?p=` 都可能同时出现。
    #[test]
    fn other_query_keys_do_not_leak_in() {
        assert_eq!(
            from_query("p=2&s=d-evidence&t=empty_1_2"),
            Some(Section::Evidence)
        );
        assert_eq!(from_query("s=d-proof&p=2"), Some(Section::Proof));
        // `s` 必须整键相等：`sx=` / `xs=` 都不是它。
        assert_eq!(from_query("sx=d-evidence"), None);
        assert_eq!(from_query("xs=d-evidence"), None);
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
        assert_eq!(query, "s=d-evidence");
        // 反解回路由，确认它落在详情页而不是别的视图上。
        match crate::shell::parse_route(&href) {
            crate::shell::Route::Detail(id) => assert_eq!(id, "a+b/c="),
            other => panic!("直链没落在详情页：{other:?}"),
        }
    }

    /// 段落名是纯小写 ASCII：它是地址的一部分，混进大写或中文就得再引一套
    /// 编码规则，而地址栏里那条规则越少越不容易错。`d-` 前缀同样钉在这里。
    #[test]
    fn section_keys_are_prefixed_plain_ascii() {
        for s in Section::ALL {
            assert!(
                s.key()
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
                "{s:?} 的名字里有非小写 ASCII 字符：{}",
                s.key()
            );
            assert!(
                s.key().starts_with("d-"),
                "{s:?} 没带详情页前缀：{}",
                s.key()
            );
            assert!(!s.label().is_empty(), "{s:?} 没有给人看的名字");
            // 标签是读屏念出来的那句话，不能只是 id 的复读。
            assert_ne!(s.label(), s.key(), "{s:?} 的标签只是个 id");
        }
    }
}
