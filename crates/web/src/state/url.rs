//! 筛选与分页状态编进地址栏。
//!
//! W004 把原本长在 `shell.rs` 里的 URL 编解码搬到这里。分两截：
//! `decode` / `urlencoding` / `query_*` / `merge_query` 是纯函数，native 可测；
//! `hash_query_*` / `set_*_in_hash` 是它们唯一被允许碰浏览器的几个出口。
//! W032 会在这层之上加筛选与排序的键，W005 会把 `web_sys::` 的部分挪进
//! `platform::url`——届时这个文件只剩纯函数。
//!
//! 一条贯穿全文件的规矩：**「没写」不等于「写了空值」**。`None` 表示地址栏里
//! 根本没有这个键，`Some("")` 表示写了但值是空的。两者混为一谈时，「从详情页
//! 回到干净的 `#/`」会把内存里的筛选悄悄清掉。

/// 把 `%XX` 还原成字节。**纯函数**；畸形输入退化成原样输出，不 panic。
///
/// `shell::parse_route` 解 id 时也调它，所以是 `pub(crate)` 而不是模块私有。
pub(crate) fn decode(s: &str) -> String {
    // hash 里的 id 是 encodeURIComponent 过的，只处理 %XX 就够。
    //
    // 逐**字节**取值而不是 `&s[i + 1..i + 3]`：字符串切片要落在 UTF-8 字符边界上，
    // 而地址栏是人手改得动的地方——`#/?q=%中` 这种畸形输入里 `%` 后面紧跟中文首字节，
    // 切片会直接 panic，整个页面白屏。取两个字节再自己解十六进制，坏输入就退化成
    // 原样输出，最差是搜索不到东西。
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if let (Some(hi), Some(lo)) = (bytes.get(i + 1), bytes.get(i + 2)) {
                if let Some(v) = hex_pair(*hi, *lo) {
                    out.push(v);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// 两个 ASCII 十六进制字符 → 一个字节。不是合法十六进制就返回 `None`。
fn hex_pair(hi: u8, lo: u8) -> Option<u8> {
    fn nibble(b: u8) -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        }
    }
    Some(nibble(hi)? << 4 | nibble(lo)?)
}

pub(crate) fn urlencoding(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            other => format!("%{other:02X}"),
        })
        .collect()
}

/// 从一段 query 里取某个键的值（已解码）。**纯函数**，可在 native 下单测。
///
/// `None` 与 `Some("")` 不是一回事：前者是「地址栏没写这个键」，后者是
/// 「写了但值是空的」。筛选调用方一般把两者当同一件事处理，但「没写」要能
/// 与内存里的当前值区分开——否则从详情页回到干净的 `#/` 时会把筛选清空。
pub(crate) fn query_value(query: &str, key: &str) -> Option<String> {
    query.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=')?;
        (k == key).then(|| decode(v))
    })
}

/// 从一段 query 里读一个开关：写 `1` 为真，其余（含没写）为假。**纯函数**。
///
/// 只认 `1`，不认 `true` / `yes` / `on`：地址栏里写的都是我们自己写进去的，
/// 多认几种拼写只会让「为什么这个链接勾上了、那个没勾上」变成一门要记的方言。
pub(crate) fn query_flag(query: &str, key: &str) -> bool {
    matches!(query_value(query, key).as_deref(), Some("1"))
}

/// 当前地址栏里 `?` 之后那一段；没有 query 就是空串。
///
/// 三个「从 hash 取键」的入口都走它，省得各自再写一遍 `split_once('?')`——
/// 那种重复不会有编译错误，只会让某天新增的键在其中一个入口上悄悄失效。
pub(crate) fn hash_query_string() -> String {
    web_sys::window()
        .and_then(|w| w.location().hash().ok())
        .and_then(|h| h.split_once('?').map(|(_, q)| q.to_string()))
        .unwrap_or_default()
}

/// 从一段 query 里取某个键的页码。**纯函数**，可在 native 下单测。
///
/// 只接受 >= 1 的整数：`p=0`、`p=abc`、`p=-1` 都当作「没写」，让调用方退回第 1 页。
/// 这不是在替 `clamp_page` 干活——页码越界（`p=999`）照样交给它夹到末页，
/// 这里只区分「有没有一个能用的页码」。
pub(crate) fn query_page(query: &str, key: &str) -> Option<usize> {
    query.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=')?;
        if k != key {
            return None;
        }
        v.trim().parse::<usize>().ok().filter(|p| *p >= 1)
    })
}

/// 当前 hash 里这个键的页码。`None` = 地址栏没写，调用方用第 1 页。
pub(crate) fn hash_query_page(key: &str) -> Option<usize> {
    query_page(&hash_query_string(), key)
}

/// 在 `hash` 上替换或删除若干查询键，返回新的 hash。**纯函数**，native 可测。
///
/// `pairs` 里的值是**未编码**的原值（中文、空格都行），编码在这里做——调用方
/// 只关心「这个筛选是什么值」，不该各自记得先 `encodeURIComponent`。
/// 值是 `None` 表示删掉该键；删空了连 `?` 一起去掉，不留 `#/?` 这种半截尾巴。
///
/// 已有但不在这批里的键**原样保留**：写筛选时不能把页码扔了，翻页时也不能把
/// 筛选扔了。两边都调这一个函数，就不会出现「翻个页筛选没了」这类互相踩。
pub(crate) fn merge_query(hash: &str, pairs: &[(&str, Option<&str>)]) -> String {
    let (path, query) = match hash.split_once('?') {
        Some((p, q)) => (p, q),
        None => (hash, ""),
    };
    let mut kept: Vec<String> = query
        .split('&')
        .filter(|kv| !kv.is_empty())
        .filter(|kv| {
            let k = kv.split_once('=').map(|(k, _)| k).unwrap_or(kv);
            !pairs.iter().any(|(pk, _)| *pk == k)
        })
        .map(str::to_string)
        .collect();
    for (k, v) in pairs {
        if let Some(v) = v {
            kept.push(format!("{k}={}", urlencoding(v)));
        }
    }
    if kept.is_empty() {
        path.to_string()
    } else {
        format!("{path}?{}", kept.join("&"))
    }
}

/// 把若干键一次性写回地址栏；值为 `None` 表示**删掉**该键。
///
/// 一次写完而不是每个键调一次：`replaceState` 调七次也能用，但每调一次浏览器
/// 都要重算当前历史项，中途任何一次失败都会留下「写了一半」的地址栏——一半新、
/// 一半旧，刷新后是个谁也没选过的筛选组合。一次构造、一次替换，要么全有要么全无。
///
/// **用 `replaceState` 而不是 `location.hash = …`**，两个理由都不是洁癖：
/// 改 hash 会触发 `hashchange` → 重新解析路由 → 视图重建，刚滚到标题的位置又丢了；
/// 而且每改一次往浏览历史里塞一条，按「后退」只退回上一次筛选，而不是退回上一屏。
///
/// 空值是**删键**而不是写 `k=`：缺省值写出来只是噪音，删掉之后「刷新回到默认视图」
/// 和「默认视图的 URL 不带参数」是同一件事，旧链接也照常工作。
pub(crate) fn set_query_in_hash(pairs: &[(&str, Option<String>)]) {
    let Some(w) = web_sys::window() else {
        return;
    };
    let hash = w.location().hash().unwrap_or_default();
    let borrowed: Vec<(&str, Option<&str>)> =
        pairs.iter().map(|(k, v)| (*k, v.as_deref())).collect();
    replace_hash(&w, &merge_query(&hash, &borrowed));
}

/// 把页码写进地址栏：`#/?p=3`、`#/depts?dp=2`，保留同视图的其他键。
/// `page == 1` 时删键——第 1 页是缺省值，写出来只是噪音。
pub(crate) fn set_page_in_hash(key: &str, page: usize) {
    let value = (page > 1).then(|| page.to_string());
    set_query_in_hash(&[(key, value)]);
}

/// `replaceState` 的薄封装。失败就算了：地址栏没更新不影响这一页渲染，
/// 不该因为浏览器拒绝改 URL 就让翻页按钮失效。
fn replace_hash(w: &web_sys::Window, hash: &str) {
    if let Ok(history) = w.history() {
        let _ = history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(hash));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_page_reads_only_usable_page_numbers() {
        assert_eq!(query_page("p=7", "p"), Some(7));
        assert_eq!(query_page("dept=x&p=7", "p"), Some(7), "多参数里挑自己的");
        assert_eq!(query_page("dp=3&p=7", "p"), Some(7), "不能把 dp 当成 p");
        // 没有、写错、越界前置条件：都当「没写」，由调用方决定缺省
        assert_eq!(query_page("", "p"), None);
        assert_eq!(query_page("q=7", "p"), None);
        assert_eq!(query_page("p=abc", "p"), None);
        assert_eq!(query_page("p=0", "p"), None, "页码从 1 起，0 等于没写");
        assert_eq!(query_page("p=", "p"), None);
        // 越界不在这里判：夹取是 pager::clamp_page 的活
        assert_eq!(query_page("p=999", "p"), Some(999));
    }

    /// 写回地址栏的核心：替换自己的键、留着别人的键、`None` 删键。
    ///
    /// 这一组全是「安静地错」的类型——写错了页面照样能开，只是翻个页筛选没了、
    /// 或者筛选写进去了但页码被顺手清掉。没有单测，只能靠人一个个点。
    #[test]
    fn merge_query_only_touches_the_keys_it_was_given() {
        assert_eq!(
            merge_query("#/?dept=x&p=3", &[("q", Some("a"))]),
            "#/?dept=x&p=3&q=a",
            "写筛选不能把部门与页码扔了"
        );
        assert_eq!(
            merge_query("#/?q=a&p=3", &[("q", Some("b"))]),
            "#/?p=3&q=b",
            "同一个键要替换，不是叠一份"
        );
    }

    #[test]
    fn merge_query_none_removes_the_key() {
        assert_eq!(merge_query("#/?q=a&dept=x", &[("q", None)]), "#/?dept=x");
        assert_eq!(
            merge_query("#/?q=a", &[("q", None)]),
            "#/",
            "删空了连问号一起去掉，不留 `#/?` 这种半截尾巴"
        );
    }

    /// 值里带中文和空格时，必须编码之后再写进 URL。
    /// 不编码的后果不是报错，而是链接发出去对方打开搜不到东西——`&` 更糟，
    /// 它会把一个值劈成两个参数。
    #[test]
    fn merge_query_encodes_values() {
        assert_eq!(
            merge_query("#/", &[("dept", Some("宁波市统计局"))]),
            "#/?dept=%E5%AE%81%E6%B3%A2%E5%B8%82%E7%BB%9F%E8%AE%A1%E5%B1%80"
        );
        assert_eq!(merge_query("#/", &[("q", Some("a&b=c"))]), "#/?q=a%26b%3Dc");
    }

    /// `decode` 以前用 `&s[i + 1..i + 3]` 切片，要求落在 UTF-8 字符边界上。
    /// `#/?q=%中` 这种畸形输入里 `%` 后面紧跟中文首字节，切片直接 panic——
    /// 地址栏是人手改得动的地方，等于给了个白屏入口。
    #[test]
    fn decode_survives_a_percent_followed_by_multibyte_text() {
        assert_eq!(query_value("q=%中", "q").as_deref(), Some("%中"));
        assert_eq!(query_value("q=%E4%B8%AD", "q").as_deref(), Some("中"));
        assert_eq!(query_value("q=%zz", "q").as_deref(), Some("%zz"));
        assert_eq!(query_value("q=100%", "q").as_deref(), Some("100%"));
    }

    /// 开关只认 `1`。写 `true` / `yes` 一律当没开——多认几种拼写只会让
    /// 「为什么这个链接勾上了、那个没勾上」变成一门要记的方言。
    #[test]
    fn query_flag_only_accepts_one() {
        assert!(query_flag("st=1", "st"));
        assert!(!query_flag("st=0", "st"));
        assert!(!query_flag("st=true", "st"));
        assert!(!query_flag("em=1", "st"), "不能把别的键当成自己的");
        assert!(!query_flag("", "st"));
    }

    /// 「没写」与「写了空值」必须分得开：合并时删一个空值键，
    /// 不能顺手把它的邻居也当成空值处理掉。
    #[test]
    fn empty_value_is_not_the_same_as_absent() {
        assert_eq!(query_value("q=", "q").as_deref(), Some(""));
        assert_eq!(query_value("", "q"), None);
        assert_eq!(merge_query("#/?q=&dept=x", &[("q", None)]), "#/?dept=x");
    }
}
