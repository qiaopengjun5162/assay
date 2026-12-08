//! 路由：一张表同时管「hash → 视图」与「视图 → hash」。
//!
//! 归 W081 所有。此前路由在三处各写一遍——枚举、`kind_name`、`ALL_KINDS`，再加上
//! 各视图手里 `format!("#/detail/{}")` 那种反向拼接。新增一个视图要改好几处，
//! 漏一处不报错：少的是入口，或者是「点进去 404、但链接本身看着正常」。
//!
//! 现在只有 [`ROUTES`] 一张表：**解析按表由上往下试，拼接回表里查段名**。
//! 视图变体与表项的对应关系写在 [`Route::place`] 里，那是一段穷尽匹配——给
//! `Route` 加变体而不给它地址，编译就过不去。所以「加了视图忘了路由」这件事
//! 从「靠人记得」变成「跑不起来」。
//!
//! 三条口径值得记：
//!
//! - 认不出来的路径回 [`Route::NotFound`]，不落回目录、也不 panic。落回目录会让
//!   读者以为地址是有效的、只是内容不对，之后他照那个形状再写一遍，还是错。
//! - 前缀带 `/` 的形状（`dept/`）一定在末尾把参数整段接走，它不会被同前缀的
//!   整段形状（`depts`）吃掉——两者差一个斜杠，这是有测试钉着的性质，不是巧合。
//! - 参数为空（`#/dept/`）仍然进视图：地址里确实点名了「部门」这一页，
//!   「哪个部门」由视图说。这与 `#/dept`（连斜杠都没有）不同，后者是 404。
//!
//! 纯函数，不碰浏览器：native 下可单测，地址栏的读取仍在 `app.rs` 的调用方。

use crate::state::url::{decode, urlencoding};

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Route {
    List,
    Detail(String),
    Proof(String),
    Dept(String),
    Depts,
    Proofs,
    Checks,
    /// 批次对比（`#/compare?a=…&b=…`）。两批的参数走查询串：日期只有数字与连字符，
    /// 不必占路径段，也让「只有一页」的路由不用再学带参数的形式。
    Compare,
    /// 认不出来的路径。视图在 `views/notfound.rs`。
    NotFound,
}

/// 一个表项的路径形状。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Shape {
    /// 整段精确相等。`Exact("")` 是首页（`#`、`#/`、`#/?p=20`）。
    Exact(&'static str),
    /// 前缀 + 一整段参数。参数可以为空串（`#/dept/` 仍是部门页）。
    Param(&'static str),
}

struct Spec {
    shape: Shape,
    /// 参数 → 视图。无参形状忽略入参。
    build: fn(&str) -> Route,
}

/// 全部路由，**只此一张表**。
///
/// 带参数的形状排在前面：它们以 `/` 收尾，与同前缀的整段形状（`proof/` 与
/// `proofs`）靠这个斜杠区分。首页放最后——空路径谁也吃不掉，但读表时它当兜底
/// 更顺眼。
const ROUTES: &[Spec] = &[
    Spec {
        shape: Shape::Param("detail/"),
        build: |s| Route::Detail(s.to_string()),
    },
    Spec {
        shape: Shape::Param("proof/"),
        build: |s| Route::Proof(s.to_string()),
    },
    Spec {
        // 部门名里有中文和空格，链接里是 encodeURIComponent 过的。
        shape: Shape::Param("dept/"),
        build: |s| Route::Dept(s.to_string()),
    },
    Spec {
        shape: Shape::Exact("checks"),
        build: |_| Route::Checks,
    },
    Spec {
        // `compare` 的两批在查询串里，缺参数也照样放行：「缺 A 批」那句话该由
        // 视图说，路由替它拒绝的话读者只会看到 404。
        shape: Shape::Exact("compare"),
        build: |_| Route::Compare,
    },
    Spec {
        shape: Shape::Exact("depts"),
        build: |_| Route::Depts,
    },
    Spec {
        shape: Shape::Exact("proofs"),
        build: |_| Route::Proofs,
    },
    Spec {
        shape: Shape::Exact(""),
        build: |_| Route::List,
    },
];

/// 只读别名：地址能解析进来，但 `route_to_hash` 永远只拼规范地址。
///
/// `views/dashboard.rs` 渲染的是 `#/depts`——**文件名与路由名不同字**，读者按
/// 文件名敲 `#/dashboard` 会落到 404。别名把这种「按文件名猜」的旧地址接住，
/// 但**只进不出**：它不进 `ROUTES`（那张表的覆盖门禁要求一个视图一行），
/// `place()` 不认它，所以「一个视图一个地址」不被破坏，也不多出第二个规范地址。
const ALIASES: &[(&str, Route)] = &[("dashboard", Route::Depts)];

impl Spec {
    /// 表里的段名，拼接时用它（而不是调用方手里另抄的一份）。
    fn seg(&self) -> &'static str {
        match self.shape {
            Shape::Exact(s) | Shape::Param(s) => s,
        }
    }
}

impl Route {
    /// 这一条在表里的位置，以及它携带的参数（无参视图给空串）。
    ///
    /// **穷尽匹配**：新增视图忘了写这一支，编译直接失败——「有视图没地址」
    /// 溜不过去。写在这里的另一半好处是拼接不必再知道任何前缀字面量。
    fn place(&self) -> (Shape, &str) {
        match self {
            Route::List => (Shape::Exact(""), ""),
            Route::Detail(id) => (Shape::Param("detail/"), id),
            Route::Proof(id) => (Shape::Param("proof/"), id),
            Route::Dept(name) => (Shape::Param("dept/"), name),
            Route::Depts => (Shape::Exact("depts"), ""),
            Route::Proofs => (Shape::Exact("proofs"), ""),
            Route::Checks => (Shape::Exact("checks"), ""),
            Route::Compare => (Shape::Exact("compare"), ""),
            // 404 没有自己的地址：地址栏里留着的那条错链接才是它的出处，拼不出
            // 一个更好的来。退回首页地址，调用方拿到的东西总能打开。
            Route::NotFound => (Shape::Exact(""), ""),
        }
    }
}

/// hash → 视图。纯函数，输入是手改得动的地址栏，所以什么都不许 panic。
///
/// 先剥 `#` 与前导 `/`，再把整段查询串切掉：原来是各分支自己 `split('?')`，
/// 而 `depts` / `proofs` / `checks` 三个分支拿的是**精确相等**——`#/depts?dp=2`
/// 不等于 `"depts"`，一路滑到末尾变成列表页。症状是「点了部门页的下一页，
/// 页面跳回目录」，而链接看着完全正常。剥一次就够，不给下一个分支留同样的坑。
pub(crate) fn parse_route(hash: &str) -> Route {
    let h = hash.trim_start_matches('#').trim_start_matches('/');
    let path = h.split('?').next().unwrap_or("");
    // 别名先查：它只是把「按文件名猜的旧地址」接住，最终仍落到表里那条规范视图。
    if let Some((_, route)) = ALIASES.iter().find(|(from, _)| *from == path) {
        return route.clone();
    }
    for spec in ROUTES {
        let raw = match spec.shape {
            Shape::Exact(seg) if path == seg => Some(""),
            Shape::Param(prefix) => path.strip_prefix(prefix),
            Shape::Exact(_) => None,
        };
        if let Some(raw) = raw {
            return (spec.build)(&decode(raw));
        }
    }
    Route::NotFound
}

/// 视图 → hash。参数在这里编码一次（`/` 会变成 `%2F`，所以带斜杠的 id 也撕不开
/// 路径段），解码只在 [`parse_route`] 里做，两边不各编各的。
pub(crate) fn route_to_hash(route: &Route) -> String {
    let (shape, param) = route.place();
    // 段名从表里取：表是唯一权威，`place` 与表万一走岔，拼出来跟着表走。
    let Some(spec) = ROUTES.iter().find(|s| s.shape == shape) else {
        // 表里没有这一行：不 panic。地址栏总能打开，退回首页。
        return "#/".to_string();
    };
    let seg = spec.seg();
    // 空段就是首页；它同时也是 404 的退路。
    if seg.is_empty() {
        return "#/".to_string();
    }
    match spec.shape {
        Shape::Exact(_) => format!("#/{seg}"),
        Shape::Param(_) => format!("#/{seg}{}", urlencoding(param)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// 每条路由的样例（含一个需要编码的 id）。表项与这一组必须互相覆盖：
    /// 少了表项就是「视图没有地址」，多出表项就是「地址指向不存在的视图」。
    fn samples() -> Vec<Route> {
        vec![
            Route::List,
            Route::Detail("ds-42".into()),
            Route::Detail("a/b c+=".into()),
            Route::Proof("prf-7".into()),
            Route::Dept("宁波市统计局".into()),
            Route::Depts,
            Route::Proofs,
            Route::Checks,
            Route::Compare,
        ]
    }

    /// 用例表：一条真实地址 + 它应有的视图。覆盖全部十种结尾形态。
    struct Case {
        hash: &'static str,
        want: Route,
        note: &'static str,
    }

    fn cases() -> Vec<Case> {
        vec![
            Case {
                hash: "#/",
                want: Route::List,
                note: "目录首页",
            },
            Case {
                hash: "#/detail/abc",
                want: Route::Detail("abc".into()),
                note: "详情页带 id",
            },
            Case {
                hash: "#/proof/abc",
                want: Route::Proof("abc".into()),
                note: "单条证明带 id",
            },
            Case {
                hash: "#/dept/foo",
                want: Route::Dept("foo".into()),
                note: "部门页带部门名",
            },
            Case {
                hash: "#/depts",
                want: Route::Depts,
                note: "部门索引",
            },
            Case {
                hash: "#/proofs",
                want: Route::Proofs,
                note: "证明索引",
            },
            Case {
                hash: "#/checks",
                want: Route::Checks,
                note: "判定规则",
            },
            Case {
                hash: "#/compare?a=2026-11-14&b=2026-11-21",
                want: Route::Compare,
                note: "批次对比带两批",
            },
            Case {
                hash: "#/nope",
                want: Route::NotFound,
                note: "认不出来的路径落到 404，不再冒充目录",
            },
        ]
    }

    /// 视图种类名，从**表里的段**派生，不再手写第二份。
    fn kind_of(shape: &Shape) -> &'static str {
        match shape {
            Shape::Exact("") => "list",
            Shape::Exact(seg) | Shape::Param(seg) => seg.trim_end_matches('/'),
        }
    }

    #[test]
    fn each_view_parses_to_its_own_route() {
        for c in cases() {
            assert_eq!(
                parse_route(c.hash),
                c.want,
                "{}（{}）解析错了",
                c.hash,
                c.note
            );
        }
    }

    /// 覆盖门禁一：每个视图都在表里有一行。加了视图没加地址 → 红。
    #[test]
    fn every_route_has_a_spec_and_every_spec_has_a_route() {
        let registered: BTreeSet<Shape> = ROUTES.iter().map(|s| s.shape).collect();
        let used: BTreeSet<Shape> = samples().iter().map(|r| r.place().0).collect();
        let missing: Vec<&'static str> = registered.difference(&used).map(kind_of).collect();
        assert!(
            missing.is_empty(),
            "表里有这些段，却没有任何视图用它（多出来的入口）：{missing:?}"
        );
        let absent: Vec<&'static str> = used.difference(&registered).map(kind_of).collect();
        assert!(
            absent.is_empty(),
            "这些视图没有表项（新增视图必须加一行 Spec）：{absent:?}"
        );
    }

    /// 覆盖门禁二：段名与种类不重复。两行同段时，后一行永远解析不到。
    #[test]
    fn table_segments_and_kinds_are_unique() {
        let segs: BTreeSet<&str> = ROUTES.iter().map(|s| s.seg()).collect();
        assert_eq!(segs.len(), ROUTES.len(), "表里有重复的段名");
        let kinds: BTreeSet<&str> = ROUTES.iter().map(|s| kind_of(&s.shape)).collect();
        assert_eq!(kinds.len(), ROUTES.len(), "表里有两行同类视图");
    }

    /// 每种视图在用例表里都有断言，且用例里的视图都已登记（双向）。
    ///
    /// 404 没有自己的段（它退回首页地址），所以它的种类在这里单算一次：
    /// 表里其余九行都从段名派生，不再有手写的第三份清单。
    #[test]
    fn every_view_kind_has_a_route_case() {
        let covered: BTreeSet<&str> = cases()
            .iter()
            .map(|c| match c.want {
                Route::NotFound => "notfound",
                _ => kind_of(&c.want.place().0),
            })
            .collect();
        let mut registered: BTreeSet<&str> = ROUTES.iter().map(|s| kind_of(&s.shape)).collect();
        registered.insert("notfound");
        let missing: Vec<&str> = registered.difference(&covered).copied().collect();
        assert!(
            missing.is_empty(),
            "这些视图还没有路由断言（新增视图必须补一条 Case）：{missing:?}"
        );
        let unknown: Vec<&str> = covered.difference(&registered).copied().collect();
        assert!(
            unknown.is_empty(),
            "用例里出现未登记的视图种类：{unknown:?}"
        );
    }

    /// 往返：每条视图拼出去再解析回来还是它自己。参数带 `+ / =`、空格、中文都要过。
    #[test]
    fn every_route_round_trips_through_its_address() {
        for r in samples() {
            let hash = route_to_hash(&r);
            assert_eq!(parse_route(&hash), r, "{r:?} 拼成 {hash} 之后解析不回来");
        }
        // 带斜杠的 id 会被编码成 %2F，不能撕开路径段。
        assert_eq!(
            route_to_hash(&Route::Detail("a/b".into())),
            "#/detail/a%2Fb"
        );
    }

    /// 参数里的空格与中文编码一次就够，编码两次会让 id 与数据对不上。
    #[test]
    fn parameters_are_encoded_exactly_once() {
        assert_eq!(
            route_to_hash(&Route::Dept("宁波市统计局".into())),
            "#/dept/%E5%AE%81%E6%B3%A2%E5%B8%82%E7%BB%9F%E8%AE%A1%E5%B1%80"
        );
        assert_eq!(
            route_to_hash(&Route::Detail("a b".into())),
            "#/detail/a%20b"
        );
    }

    /// 无参视图的地址是死的，别处抄字面量也不会错——这里钉住就是钉住那个形状。
    #[test]
    fn index_routes_render_their_own_address() {
        assert_eq!(route_to_hash(&Route::List), "#/");
        assert_eq!(route_to_hash(&Route::Depts), "#/depts");
        assert_eq!(route_to_hash(&Route::Proofs), "#/proofs");
        assert_eq!(route_to_hash(&Route::Checks), "#/checks");
        assert_eq!(route_to_hash(&Route::Compare), "#/compare");
    }

    /// 按文件名猜的旧地址（`#/dashboard`）接住到部门索引，但**只进不出**：
    /// 拼回去仍是规范地址 `#/depts`，别名不产生第二个地址。
    #[test]
    fn file_name_guess_alias_parses_but_never_renders() {
        assert_eq!(parse_route("#/dashboard"), Route::Depts);
        assert_eq!(parse_route("#/dashboard?dp=2"), Route::Depts);
        // 只进不出：规范地址只有一条。
        assert_eq!(route_to_hash(&Route::Depts), "#/depts");
        // 别名是精确整段，不连带吃掉别的形状。
        assert_eq!(parse_route("#/dashboards"), Route::NotFound);
        assert_eq!(parse_route("#/dashboard/"), Route::NotFound);
    }

    /// 404 没有自己的地址，退回首页——总得能打开点什么。
    #[test]
    fn not_found_renders_the_home_address_instead_of_panicking() {
        assert_eq!(route_to_hash(&Route::NotFound), "#/");
    }

    /// 带参形状以 `/` 收尾，不会被同前缀的整段形状吃掉。
    #[test]
    fn parameter_routes_are_not_eaten_by_their_same_prefix_index() {
        assert_eq!(parse_route("#/dept/foo"), Route::Dept("foo".into()));
        assert_eq!(parse_route("#/proof/foo"), Route::Proof("foo".into()));
        assert_eq!(parse_route("#/depts"), Route::Depts);
        assert_eq!(parse_route("#/proofs"), Route::Proofs);
    }

    /// 未知路由明确落到 404，**只有空路径**才是首页。
    #[test]
    fn only_empty_path_goes_home_unknown_paths_become_not_found() {
        for hash in ["", "#", "#/", "#//", "#/?p=20", "#/?q=%E5%85%AC%E5%AE%89"] {
            assert_eq!(parse_route(hash), Route::List, "{hash} 是首页");
        }
        for hash in [
            "#/nope", "#/dept", "#/detail", "#/proof", "#/depts/", "#/404",
        ] {
            assert_eq!(parse_route(hash), Route::NotFound, "{hash} 应进 404 视图");
        }
    }

    /// 前缀在、参数为空时保留空串：仍是那一页，不升级成列表、也不 panic。
    #[test]
    fn empty_parameters_stay_on_their_page() {
        assert_eq!(parse_route("#/detail/"), Route::Detail(String::new()));
        assert_eq!(parse_route("#/proof/"), Route::Proof(String::new()));
        assert_eq!(parse_route("#/dept/"), Route::Dept(String::new()));
    }

    /// 查询串不改变视图。页号与筛选进地址栏全靠这条。
    #[test]
    fn query_string_does_not_change_the_view() {
        assert_eq!(parse_route("#/dept/foo?x=1"), Route::Dept("foo".into()));
        assert_eq!(parse_route("#/detail/abc?p=3"), Route::Detail("abc".into()));
        assert_eq!(parse_route("#/depts?dp=2"), Route::Depts);
        assert_eq!(parse_route("#/proofs?pp=16"), Route::Proofs);
        assert_eq!(parse_route("#/checks?x=1"), Route::Checks);
        assert_eq!(parse_route("#/compare?a=2026-11-14"), Route::Compare);
        assert_eq!(parse_route("#/?p=20"), Route::List);
    }

    /// 部门名里的 `%20` 要解成空格，不能留一串 %E5…
    #[test]
    fn encoded_dept_name_is_decoded() {
        assert_eq!(
            parse_route("#/dept/%E5%AE%81%E6%B3%A2%E5%B8%82%E7%BB%9F%E8%AE%A1%E5%B1%80"),
            Route::Dept("宁波市统计局".into())
        );
        assert_eq!(
            parse_route("#/dept/foo%20bar"),
            Route::Dept("foo bar".into())
        );
    }

    /// 畸形的百分号编码不能让地址栏变成白屏入口：要么解出来，要么原样留着。
    #[test]
    fn malformed_percent_escapes_do_not_panic() {
        assert_eq!(parse_route("#/detail/%"), Route::Detail("%".into()));
        assert_eq!(parse_route("#/detail/%中"), Route::Detail("%中".into()));
        assert_eq!(parse_route("#/dept/%zz"), Route::Dept("%zz".into()));
        // 手改地址栏能打出来的怪形状，全都不许 panic。
        for hash in [
            "#/detail/%E5",
            "#//detail//x",
            "#/dept/%",
            "#/?",
            "#/???",
            "#!/x",
        ] {
            let _ = parse_route(hash);
        }
    }
}
