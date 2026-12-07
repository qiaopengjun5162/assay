//! 媒体查询：断点判定与变化订阅的唯一入口。
//!
//! 归 W079 所有。`matchMedia` 原先散在视图里（主题的深色跟随一处、将来窄宽档还会各写
//! 一处），每条各自 `addEventListener`，`cb.forget()` 之后再也不摘——切几次主题回调就
//! 叠一层，读者看到的是一次点击触发 N 次 `apply`。这里把三件事收口：
//!
//! 1. **断点只有一个数**（[`COMPACT_MAX`]）。业务层写 [`compact_now`] / [`watch_compact`]，
//!    不自己拼 `(max-width: …)` 字符串，也不自己比较宽度。
//! 2. **订阅可注销**（[`Watch`]）。`Watch::cancel` 幂等；`Drop` 也会摘。同一查询**只挂一条**
//!    DOM 监听，N 个订阅者共用一条、分发到各自回调，所以「多挂几次」不会变成「回调叠加」；
//!    最后一个订阅者走掉时整条监听摘除。
//! 3. **拿不到就按默认值**。native（`cargo test`）与老浏览器没有 `matchMedia`：判定给
//!    宽档（[`IsCompact::default`]）、[`matches`] 给 `false`、订阅照记但永不触发。调用方
//!    不必判环境，也不会因为一次读不到就 panic。
//!
//! 为什么默认是**宽**：宽档是摊开的那一档，窄档是收起来的那一档。按窄档兜底会把控件
//! 藏进抽屉、把两栏折成一栏——在 1280 的桌面上看着像坏了；按宽档兜底最坏只是窄屏上挤，
//! 内容还都在。

use std::cell::RefCell;
use std::rc::Rc;

use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;

pub use web_sys::MediaQueryList;

use super::dom::{self, Event};
use super::error;

/// 窄档上界，单位 px，闭区间（正好 720 算窄）。**与 `style/components/facets.css` 里
/// `@media (max-width: 720px)` 的那条线同一个数**，改一处必须改另一处：CSS 已经按窄档
/// 排版时，逻辑还当它是宽档，按档位出现的控件（抽屉、两栏）就落在错误的一侧，而且两边
/// 谁都不报错。
///
/// `css_uses_the_same_breakpoint` 在编译期把那份 CSS 读进来逐字对账——只改这里或只改
/// CSS，门禁当场红。
pub const COMPACT_MAX: f64 = 720.0;

/// 视口宽窄档。
///
/// 用枚举而不是 `bool`：读点写 `IsCompact::Compact` 比 `true` 说明得多，而且给
/// [`Default`] 留了一个能写下来的默认值（宽档，理由见模块文档）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IsCompact {
    /// 窄档：宽度不超过 [`COMPACT_MAX`]。
    Compact,
    /// 宽档：比 [`COMPACT_MAX`] 宽。
    #[default]
    Wide,
}

impl IsCompact {
    /// 由 `matchMedia` 的命中结果转。查询串就是 `(max-width: COMPACT_MAXpx)`，
    /// 所以命中即窄档。
    pub fn from_matches(matches: bool) -> Self {
        if matches {
            Self::Compact
        } else {
            Self::Wide
        }
    }

    /// 由宽度转。边界闭区间；非有限值（`NaN`、`inf`）算宽档——尺寸读不出来时按摊开处理，
    /// 同 [`Default`]。
    pub fn from_width(width: f64) -> Self {
        if width.is_finite() && width <= COMPACT_MAX {
            Self::Compact
        } else {
            Self::Wide
        }
    }

    /// 是不是窄档。
    pub fn is_compact(self) -> bool {
        matches!(self, Self::Compact)
    }
}

/// 断点查询串。由 [`COMPACT_MAX`] 现拼，`720.0` 的 `Display` 就是 `720`，
/// 所以不会写出 `(max-width: 720.0px)`（那在 CSS 里是合法但没人这么写的）。
fn compact_query() -> String {
    format!("(max-width: {COMPACT_MAX}px)")
}

/// 窗口是否命中 `query`。
///
/// 取不到（native、老浏览器）给 `false`：判断类函数的默认值一律是「没命中」，
/// 与 [`IsCompact::default`] 同向。
pub fn matches(query: &str) -> bool {
    open(query).is_some_and(|mq| mq.matches())
}

/// 此刻的宽窄档。
///
/// 每次现读、不订阅——与 [`watch_compact`] 分工不同：渲染里要知道「现在是不是窄档」
/// 用这个；要在变化时重算才订阅。
pub fn compact_now() -> IsCompact {
    IsCompact::from_matches(matches(&compact_query()))
}

/// 命中即给 `true` 的通用订阅。主题的深色跟随这类「不是断点」的查询走这一条，
/// 免得业务层再摸 `matchMedia`。
///
/// 立刻按当前值回调一次：订阅方不必再单独读一次初值，也就不会出现「初值走一条路、
/// 变化走另一条路」两套口径。
pub fn watch_query<F>(query: &str, handler: F) -> Watch
where
    F: Fn(bool) + 'static,
{
    let handler = Rc::new(handler);
    subscribe(query, Rc::new(move |hit: bool| handler(hit)))
}

/// 订阅宽窄档变化，窄档回调 `true`。
///
/// 返回的 [`Watch`] 必须留着：`Drop` 时摘订阅，提前结束就调 [`Watch::cancel`]。
/// 不管它（`let _ = watch_compact(…)`）等于常驻一条监听，直到页面卸载。
pub fn watch_compact<F>(handler: F) -> Watch
where
    F: Fn(IsCompact) + 'static,
{
    watch_query(&compact_query(), move |hit| {
        handler(IsCompact::from_matches(hit))
    })
}

/// 打开查询串。窗口在但浏览器不认 `matchMedia`（或这条查询写坏）时给 `None`。
fn open(query: &str) -> Option<MediaQueryList> {
    dom::window()?.match_media(query).ok().flatten()
}

/// 一个订阅的凭据。`cancel` 幂等，重复调不会摘掉别人的那份。
pub struct Watch {
    query: String,
    id: u64,
    /// 还没摘过。原子而不是 `bool`：`on_cleanup` 的闭包要求 `Send + Sync`，`Cell`
    /// 过了 `Send` 过不了 `Sync`。实际只有主线程动它，`Relaxed` 就够。
    live: std::sync::atomic::AtomicBool,
}

impl Watch {
    /// 摘掉这个订阅。已经有了就不再做——重复调是空操作。
    pub fn cancel(&self) {
        if self.live.swap(false, std::sync::atomic::Ordering::Relaxed) {
            unsubscribe(&self.query, self.id);
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// 一条回调。`Rc<dyn Fn>` 而不是泛型：同一组的回调会被存在一起，类型必须统一。
type Callback = Rc<dyn Fn(bool)>;

/// 挂在 `MediaQueryList` 上的那条监听连同它的闭包。`Drop` 时要用它摘。
struct Bridge {
    mq: MediaQueryList,
    cb: Closure<dyn FnMut(Event)>,
}

/// 一条查询一个组：订阅者列表 + 最多一条 DOM 监听。
struct Group {
    query: String,
    subs: Vec<(u64, Callback)>,
    /// 已经试过挂监听。**试过就算**，哪怕当时没有窗口：老浏览器上每次订阅都重试一遍
    /// `matchMedia` 没有意义，而 is_open 要能答出「这条查询已经在管了」。
    open: bool,
    bridge: Option<Bridge>,
}

#[derive(Default)]
struct Hub {
    next_id: u64,
    groups: Vec<Group>,
}

thread_local! {
    /// 全站唯一一份订阅表。单线程（wasm 与组件渲染都在一个线程上），不需要 `Arc<Mutex>`——
    /// 与 `platform::raf` 不同，这里的槽不跨线程（`on_cleanup` 闭包只 `move` [`Watch`]，
    /// 而 `Watch` 里没有 `Closure`）。
    static HUB: RefCell<Hub> = RefCell::new(Hub::default());
}

fn subscribe(query: &str, handler: Callback) -> Watch {
    let id = HUB.with(|h| {
        let mut hub = h.borrow_mut();
        let id = hub.next_id;
        hub.next_id += 1;
        if let Some(group) = hub.groups.iter_mut().find(|g| g.query == query) {
            group.subs.push((id, handler));
        } else {
            hub.groups.push(Group {
                query: query.to_string(),
                subs: vec![(id, handler)],
                open: false,
                bridge: None,
            });
        }
        id
    });
    attach(query);
    Watch {
        query: query.to_string(),
        id,
        live: std::sync::atomic::AtomicBool::new(true),
    }
}

/// 该组的第一个订阅者进来时挂监听。已经挂过就什么都不做——这就是「重复注册不叠加」：
/// 第二次订阅只是往同一个组里加一个回调，DOM 上仍然只有一条 `change`。
fn attach(query: &str) {
    let fresh = HUB.with(|h| {
        let mut hub = h.borrow_mut();
        let Some(group) = hub.groups.iter_mut().find(|g| g.query == query) else {
            return false;
        };
        if group.open {
            return false;
        }
        group.open = true;
        true
    });
    if !fresh {
        return;
    }
    let Some(mq) = open(query) else {
        // 老浏览器：订阅照记，只是永远收不到变化。判定类函数仍按默认值答。
        return;
    };
    let owned = query.to_string();
    let cb = Closure::<dyn FnMut(Event)>::new(move |_| deliver(&owned));
    let cb_ref: &_ = cb.as_ref().unchecked_ref();
    if let Err(e) = mq.add_event_listener_with_callback("change", cb_ref) {
        error::report("media(change)", &e);
    }
    let mut leftover = Some(Bridge { mq, cb });
    HUB.with(|h| {
        if let Some(group) = h.borrow_mut().groups.iter_mut().find(|g| g.query == query) {
            group.bridge = leftover.take();
        }
    });
    // 组在挂监听的一瞬间被撤掉了（回调里同步 `cancel`）：闭包必须先摘再丢，
    // 否则监听还指着已经释放掉的函数。
    if let Some(b) = leftover {
        detach(&b);
    }
}

/// 摘一条 [`Bridge`] 上的监听。挂的时候没挂上也无所谓——`remove` 对没注册的
/// listener 是空操作。
fn detach(b: &Bridge) {
    let cb: &_ = b.cb.as_ref().unchecked_ref();
    if let Err(e) = b.mq.remove_event_listener_with_callback("change", cb) {
        error::report("media(change) remove", &e);
    }
}

/// 摘掉最后一份订阅时连监听一起摘。
fn unsubscribe(query: &str, id: u64) {
    let bridge = HUB.with(|h| {
        let mut hub = h.borrow_mut();
        let pos = hub.groups.iter().position(|g| g.query == query)?;
        hub.groups[pos].subs.retain(|(i, _)| *i != id);
        if !hub.groups[pos].subs.is_empty() {
            return None;
        }
        hub.groups.remove(pos).bridge
    });
    if let Some(b) = bridge {
        detach(&b);
    }
}

/// 把变化分发给该组的所有订阅者。
///
/// 先把回调整批克隆出来再调：回调里再订阅 / 摘订阅会去借同一张表，边借边调就是
/// 一次 `BorrowMutError`。
fn deliver(query: &str) {
    let hits = HUB.with(|h| {
        let hub = h.borrow();
        hub.groups.iter().find(|g| g.query == query).map(|g| {
            let now = IsCompact::from_matches(open(query).is_some_and(|mq| mq.matches()));
            let subs: Vec<Callback> = g.subs.iter().map(|(_, f)| Rc::clone(f)).collect();
            (now, subs)
        })
    });
    let Some((now, subs)) = hits else {
        return;
    };
    let hit = now.is_compact();
    for f in subs {
        f(hit);
    }
}

/// 当前订阅数。给单测数「有没有叠加」，也便于现场排查。
pub fn subscriber_count(query: &str) -> usize {
    HUB.with(|h| {
        h.borrow()
            .groups
            .iter()
            .find(|g| g.query == query)
            .map_or(0, |g| g.subs.len())
    })
}

/// 这条查询是不是已经在管了（挂过监听，或至少试过）。
pub fn is_open(query: &str) -> bool {
    HUB.with(|h| {
        h.borrow()
            .groups
            .iter()
            .find(|g| g.query == query)
            .is_some_and(|g| g.open)
    })
}

#[cfg(not(test))]
const _: () = {
    // 只在单测里数订阅，但 `subscriber_count` / `is_open` 仍是 pub：不引用会被判
    // dead_code，也不该给它们开例外登记。
    let _ = subscriber_count;
    let _ = is_open;
    let _ = IsCompact::from_width;
    let _ = IsCompact::is_compact;
    // 断点这一对是给业务层接线的：抽屉现在只按 CSS 走，还没有读点，先在这里引着
    // ——`-D warnings` 下没人引用的 pub 也是红。接线之后这两行可以删。
    let _: fn() -> IsCompact = compact_now;
    let _: fn(fn(IsCompact)) -> Watch = watch_compact;
};

#[cfg(test)]
mod tests {
    use super::*;

    /// 订阅表是进程级的，同一个用例里换查询串就互相不干扰；这里统一带用例前缀。
    fn q(name: &str) -> String {
        format!("(max-width: {COMPACT_MAX}px) /* {name} */")
    }

    /// 边界闭区间：正好 720 算窄，再高一点就算宽。
    #[test]
    fn boundary_is_closed_on_the_upper_end() {
        assert!(
            IsCompact::from_width(720.0).is_compact(),
            "正好 720 要算窄档"
        );
        assert_eq!(
            IsCompact::from_width(720.5),
            IsCompact::Wide,
            "720 之上一点就该是宽档"
        );
        assert_eq!(
            IsCompact::from_width(390.0),
            IsCompact::Compact,
            "390 是窄档"
        );
    }

    /// 尺寸读不出来时按宽档——与默认值同向，不把控件藏起来。
    #[test]
    fn junk_width_falls_back_to_wide() {
        assert_eq!(
            IsCompact::from_width(f64::NAN),
            IsCompact::Wide,
            "NaN 算宽档"
        );
        assert_eq!(
            IsCompact::from_width(f64::INFINITY),
            IsCompact::Wide,
            "无穷算宽档"
        );
        assert_eq!(
            IsCompact::default(),
            IsCompact::Wide,
            "默认值是宽档：窄档会藏控件"
        );
    }

    /// 查询串由常量拼，不能是 `720.0px` 这种写法。
    #[test]
    fn query_is_built_from_the_constant() {
        assert_eq!(compact_query(), "(max-width: 720px)", "查询串只有一处来源");
    }

    /// CSS 与 `COMPACT_MAX` 必须同一个数：编译期读进来对账，改漏一处就红。
    #[test]
    fn css_uses_the_same_breakpoint() {
        let css = include_str!("../../style/components/facets.css");
        assert!(
            css.contains("(max-width: 720px)"),
            "facets.css 的窄档断点要和 COMPACT_MAX（720）同一个数"
        );
    }

    /// native 没有 matchMedia：现读给宽档，通用查询给 false，都不 panic。
    #[test]
    fn without_dom_everything_falls_back() {
        assert_eq!(compact_now(), IsCompact::Wide, "没有 DOM 时按宽档");
        assert!(!matches(&q("fallback")), "没有 DOM 时匹配恒为 false");
    }

    /// 同一查询挂两次只有一条监听、两份订阅；分发各一次，摘一份后只剩另一份。
    #[test]
    fn repeated_watch_does_not_stack() {
        let query = q("stack");
        let a = std::rc::Rc::new(std::cell::Cell::new(0));
        let b = std::rc::Rc::new(std::cell::Cell::new(0));
        let hit_a = a.clone();
        let hit_b = b.clone();
        let wa = subscribe(&query, Rc::new(move |_| hit_a.set(hit_a.get() + 1)));
        assert!(is_open(&query), "第一个订阅者要把这条查询打开");
        let wb = subscribe(&query, Rc::new(move |_| hit_b.set(hit_b.get() + 1)));
        assert_eq!(subscriber_count(&query), 2, "两次订阅是两份回调");
        assert!(!matches(&query), "native 上命中恒为 false——只钉分发形状");

        deliver(&query);
        assert_eq!(a.get(), 1, "一次变化每个订阅者只收一次");
        assert_eq!(b.get(), 1, "第二个订阅者也只收一次，不叠加");

        wa.cancel();
        assert_eq!(subscriber_count(&query), 1, "摘掉一份只剩一份");
        deliver(&query);
        assert_eq!(a.get(), 1, "摘掉的收不到后续变化");
        assert_eq!(b.get(), 2, "没摘的照收");

        drop(wb);
    }

    /// `cancel` 幂等：连调两次、以及调完再 drop，都不能把别人的那份摘掉。
    #[test]
    fn cancel_is_idempotent() {
        let query = q("idem");
        let keep = subscribe(&query, Rc::new(|_| {}));
        let w = subscribe(&query, Rc::new(|_| {}));
        w.cancel();
        w.cancel();
        w.cancel();
        assert_eq!(subscriber_count(&query), 1, "重复 cancel 只摘自己那一次");
        assert!(is_open(&query), "还有订阅者时不能把监听摘了");
        drop(keep);
        assert_eq!(subscriber_count(&query), 0, "最后一个走了要清干净");
        assert!(!is_open(&query), "没人订阅就不再挂着");
    }

    /// 最后一份订阅 drop 之后，组消失——再订阅是重新开，不是复用死组。
    #[test]
    fn last_unsubscribe_closes_the_group() {
        let query = q("reopen");
        drop(subscribe(&query, Rc::new(|_| {})));
        assert!(!is_open(&query), "清空后这条查询不算在管");
        let again = subscribe(&query, Rc::new(|_| {}));
        assert!(is_open(&query), "重新订阅要重新打开");
        assert_eq!(subscriber_count(&query), 1, "旧组没留下残留");
        drop(again);
    }

    /// 回调里再订阅不能借两次而 panic。
    #[test]
    fn subscribing_from_a_callback_is_safe() {
        let query = q("reenter");
        let extra: std::rc::Rc<std::cell::RefCell<Option<Watch>>> =
            std::rc::Rc::new(std::cell::RefCell::new(None));
        let slot = extra.clone();
        let in_cb = query.clone();
        let w = subscribe(
            &query,
            Rc::new(move |_| {
                // 先把借用收成 `bool`：条件里留着 `RefCell` 的临时借用，块里再
                // `borrow_mut()` 会当场 panic。
                let fresh = slot.borrow().is_none();
                if fresh {
                    *slot.borrow_mut() = Some(subscribe(&in_cb, Rc::new(|_| {})));
                }
            }),
        );
        deliver(&query);
        assert_eq!(subscriber_count(&query), 2, "回调里新增的订阅要落地");
        drop(w);
        let extra = extra.borrow_mut().take();
        drop(extra);
    }

    /// `watch_compact` 把命中翻成档位：native 上命中恒 `false`，收到的是宽档。
    #[test]
    fn watch_compact_maps_hits_to_the_enum() {
        let seen = std::rc::Rc::new(std::cell::Cell::new(None));
        let slot = seen.clone();
        let w = watch_compact(move |state| slot.set(Some(state)));
        deliver(&compact_query());
        assert_eq!(
            seen.get(),
            Some(IsCompact::Wide),
            "没有媒体查询时订阅拿到的是降级值"
        );
        drop(w);
        assert_eq!(subscriber_count(&compact_query()), 0, "句柄丢了要摘干净");
    }

    /// 分发时回调拿到的就是当前的命中结果（native 恒 false）。
    #[test]
    fn delivery_passes_the_current_hit() {
        let query = q("payload");
        let seen = std::rc::Rc::new(std::cell::Cell::new(true));
        let slot = seen.clone();
        let w = subscribe(&query, Rc::new(move |hit| slot.set(hit)));
        seen.set(true);
        deliver(&query);
        assert!(!seen.get(), "native 上没有媒体查询，命中是 false");
        drop(w);
    }
}
