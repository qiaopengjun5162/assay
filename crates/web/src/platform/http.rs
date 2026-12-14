//! 请求层：超时、中止、错误归类。
//!
//! 归 W080 所有。
//!
//! 原来取 `data.json` 只有 `send().await` + 一句原始异常：弱网下请求可以挂到天荒地老，
//! 页面就一直停在骨架上；而所有失败都被拼成同一句话，读者既不知道能不能靠重试解决，
//! 也不知道该去找谁。这里把三件事收成一条链：
//!
//! 1. **每个请求都有上限**（[`Policy::timeout_ms`]，按体积估算，见 [`timeout_ms`]）。
//!    到点就 abort，并归类成 [`Failure::Timeout`]——「挂了」与「慢了」在页面上是两件事。
//! 2. **超时和用户取消分开**。两者都用 `AbortController` 打断 fetch，但**谁**打断的由
//!    [`Cancel`] 与超时标志分别记：取消是读者的意图（别自动重试，重试等于无视他），
//!    超时是环境问题（可以重试）。只留一个「被 abort 了」的布尔，这两类就永远分不开，
//!    因为浏览器给的异常字面量一模一样（`AbortError`）。
//! 3. **归类决定能不能重试**（[`Failure::retryable`]），能重试的走指数退避
//!    （[`backoff_ms`]），并且退避途中也尊重取消。
//!
//! 三条口径：
//!
//! - 超时、退避、归类全是**纯函数**，bad case（零上限、负退避、已取消再取消）在 native
//!   上单测；真正的 fetch 才走 `web_sys`，而 `web_sys::` 只许出现在这一层（分层门禁）。
//! - 归类**先看谁打断的，再看异常原文**：check 顺序写反，取消会被报成网络错误，读者按
//!   提示重试却什么也没发生。
//! - 失败返回 [`Failure`] 而不是 `String`：可重试与否是判断，不是文案，调用方不能靠
//!   `contains("超时")` 去猜。

use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// 一次请求的基准上限（毫秒）。取 10s：本地/近端 1.1MB 的 `data.json` 通常 1s 内到，
/// 10s 够覆盖慢一点的移动网，又不至于让读者对着骨架屏发呆。
pub const TIMEOUT_BASE_MS: u64 = 10_000;

/// 每 KiB 追加的预算（毫秒）。体积越大给得越多——430KB 的 `TopProofs.lean` 与
/// 1.1MB 的 `data.json` 不该共用一个死数。
pub const TIMEOUT_PER_KIB_MS: u64 = 12;

/// 上限封顶（毫秒）。再大就该报错了，等 2 分钟和挂住没有区别。
pub const TIMEOUT_CAP_MS: u64 = 45_000;

/// 超时时长：基准 + 按体积追加，封顶。
///
/// `bytes == 0`（不知道多大、空文件）给基准值而不是 0——0 在 [`Policy`] 里是
/// 「不设闹钟」的意思，不能顺手让「体积未知」也变成无上限。
pub fn timeout_ms(bytes: usize) -> u64 {
    let per_kib = bytes.div_ceil(1024) as u64;
    TIMEOUT_BASE_MS
        .saturating_add(per_kib.saturating_mul(TIMEOUT_PER_KIB_MS))
        .min(TIMEOUT_CAP_MS)
}

/// 第 `attempt` 次失败后该歇多久（毫秒）。`attempt` 从 0 起，0 就是第一次失败。
///
/// 指数退避（base × 2^attempt）封顶。负数 base 收成 0：调用方写 `-1` 想表达
/// 「不等待」时不该溢出成天文数字，也不该 panic。
pub fn backoff_ms(attempt: u32, base_ms: i64, cap_ms: u64) -> u64 {
    let base = base_ms.max(0) as u64;
    base.saturating_mul(1u64 << attempt.min(32)).min(cap_ms)
}

/// 一次请求失败的原因。分类就是「下一步动作」，不是措辞分级。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// 读者/调用方主动取消。**不重试**：重试等于无视他这一次的意思。
    Cancelled,
    /// 到点没回应，附带等了多久。可重试。
    Timeout(u64),
    /// 请求没发出去（断网、`file://` 跨域限制、DNS）。可重试。
    Offline(String),
    /// 服务器回了非 2xx。
    Status(u16),
    /// 拿到了正文，但读不成要的东西（JSON 结构不对、字节不是 UTF-8）。不重试。
    Parse(String),
}

impl Failure {
    /// 读正文失败：`label` 是要的东西（「一份展板数据」），`err` 是解析器原话。
    pub fn parse(label: &str, err: &str) -> Self {
        Self::Parse(format!("拿到了内容但不是{label}：{err}"))
    }

    /// 能不能靠再发一次解决。这是判断，不是文案——调用方不许从句子里反推。
    ///
    /// 5xx 是服务端自己出错，晚一点再试有实质意义；4xx 里只有 408（服务端等不到我们）
    /// 与 429（限流）值得重试，其余 4xx（404 少文件、403 权限）重试一百次也一样。
    pub fn retryable(&self) -> bool {
        match self {
            Self::Offline(_) | Self::Timeout(_) => true,
            Self::Status(code) => *code == 408 || *code == 429 || (500..=599).contains(code),
            Self::Parse(_) | Self::Cancelled => false,
        }
    }

    /// 给人看的一句。与 `ui::copy` 里既有的三句同形（「请求没发出去」「服务器返回
    /// HTTP …」「拿到了内容但…」），读者在两个页面看到的是同一套说法。
    pub fn sentence(&self) -> String {
        match self {
            Self::Cancelled => "这一次请求被取消了（换了页面或重新发起），可以重新载入".into(),
            Self::Timeout(ms) => format!(
                "等了 {} 秒还没有回应（网速太慢或服务端卡住），可以重试",
                ms.div_ceil(1000).max(1)
            ),
            Self::Offline(err) => format!("请求没发出去（网络或跨域限制）：{err}"),
            Self::Status(404) => {
                "服务器返回 HTTP 404（多半是部署里缺这个文件，重试通常没用）".into()
            }
            Self::Status(408) => "服务器返回 HTTP 408（服务端等不到我们的请求，可以重试）".into(),
            Self::Status(429) => "服务器返回 HTTP 429（请求太密，歇一下再试有用）".into(),
            Self::Status(code) if (500..=599).contains(code) => {
                format!("服务器返回 HTTP {code}（服务端自己出错，可以等一下重试）")
            }
            Self::Status(code) => format!("服务器返回 HTTP {code}（请求本身有问题，重试通常没用）"),
            Self::Parse(err) => err.clone(),
        }
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.sentence())
    }
}

/// 被 abort 之后定分类。**顺序就是判据**：取消优先于超时（两件事同时发生时，读者的
/// 意图比墙钟更该被尊重），两者都不是才落到 `fallback`（网络错误或正文读不出）。
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "cancelled / timed_out 是 abort 后从 AbortController 与 Timer 读回的两个事实位；与文档里“顺序就是判据”的优先级一同构成一个三选一的分类，不存在开关控制实现分叉。"
)]
pub fn classify_failure(
    cancelled: bool,
    timed_out: bool,
    timeout_ms: u64,
    fallback: Failure,
) -> Failure {
    if cancelled {
        Failure::Cancelled
    } else if timed_out {
        Failure::Timeout(timeout_ms)
    } else {
        fallback
    }
}

/// 重试策略。
#[derive(Debug, Clone, Copy)]
pub struct Policy {
    /// 每次尝试的上限；0 = 不设闹钟（只给已知在后台、不挡页面的请求用）。
    pub timeout_ms: u64,
    /// 总共试几次（含第一次）。0 按 1 算。
    pub attempts: u32,
    /// 退避基准，负数按 0 算。
    pub backoff_base_ms: i64,
    /// 退避封顶；0 = 不等待。
    pub backoff_cap_ms: u64,
}

impl Default for Policy {
    /// 三次、各 10s、退避 400ms→800ms（封顶 4s）：最坏约 32s 收口，
    /// 读者按一次重试不会等到睡着。
    fn default() -> Self {
        Self {
            timeout_ms: TIMEOUT_BASE_MS,
            attempts: 3,
            backoff_base_ms: 400,
            backoff_cap_ms: 4_000,
        }
    }
}

impl Policy {
    /// 不设上限、只试一次：后台预取这类失败也无所谓的请求。
    pub fn lenient() -> Self {
        Self {
            timeout_ms: 0,
            attempts: 1,
            ..Self::default()
        }
    }

    /// 改尝试次数，0 收成 1。
    pub fn attempts(mut self, n: u32) -> Self {
        self.attempts = n.max(1);
        self
    }

    /// 改上限；0 = 不设闹钟。
    pub fn timeout_ms(mut self, ms: u64) -> Self {
        self.timeout_ms = ms;
        self
    }

    /// 改退避。
    pub fn backoff(mut self, base_ms: i64, cap_ms: u64) -> Self {
        self.backoff_base_ms = base_ms;
        self.backoff_cap_ms = cap_ms;
        self
    }
}

/// 取消令牌。clone 出来的是同一个取消：几个 await 点共用一份，任一处置位全体可见。
///
/// 不取消就只是「不会被取消」，不影响请求本身。取消是**粘性**的——一旦置位，
/// 之后的 `is_cancelled` 永远为真，第二次 `cancel()` 只是再做一次同样的动作
/// （`AbortController::abort` 本身幂等），不会把状态翻回去。
#[derive(Clone, Default)]
pub struct Cancel {
    inner: Rc<Inner>,
}

#[derive(Default)]
struct Inner {
    cancelled: Cell<bool>,
    /// 当前这次尝试的控制器。每次尝试换上新的；旧的自然失效。
    ///
    /// native 上也声明成 `AbortController`：类型在非 wasm 目标上照样能编译，
    /// 只是构造会 panic，所以只在 wasm 分支里 `new`。
    link: RefCell<Option<web_sys::AbortController>>,
}

impl Cancel {
    pub fn new() -> Self {
        Self::default()
    }

    /// 已经取消了吗。每个 await 点之前都要问一次——取消只保证「尽快」，不保证
    /// 请求已经断了。
    pub fn is_cancelled(&self) -> bool {
        self.inner.cancelled.get()
    }

    /// 取消。幂等：重复调只是再 abort 一次已经断掉的控制器。
    pub fn cancel(&self) {
        self.inner.cancelled.set(true);
        if let Some(ctrl) = self.inner.link.borrow().as_ref() {
            ctrl.abort();
        }
    }
}

/// 超时闹钟。`Drop` 一律撤掉——正常返回、报错、被取消三条路都要销掉，否则一个已经
/// 完成的请求会在 10 秒后 abort 一个别的控制器。
struct Timer {
    handle: Option<i32>,
}

impl Timer {
    /// 排一个 `ms` 之后跑的闹钟。`ms == 0`（不设上限）或不支持定时器的目标给一个
    /// 不响的槽——调用方不必为「有没有闹钟」分两种写法。
    #[cfg(target_arch = "wasm32")]
    fn arm(ms: u64, f: impl FnOnce() + 'static) -> Self {
        use wasm_bindgen::closure::Closure;
        use wasm_bindgen::JsCast;

        if ms == 0 {
            return Self { handle: None };
        }
        let Some(win) = web_sys::window() else {
            return Self { handle: None };
        };
        let cb = Closure::once_into_js(f);
        match win.set_timeout_with_callback_and_timeout_and_arguments_0(
            cb.unchecked_ref(),
            ms.min(i32::MAX as u64) as i32,
        ) {
            Ok(id) => Self { handle: Some(id) },
            // 排不上闹钟也照发：没有上限好过不发。
            Err(_) => Self { handle: None },
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn arm(_ms: u64, _f: impl FnOnce() + 'static) -> Self {
        Self { handle: None }
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        #[cfg(target_arch = "wasm32")]
        if let Some(id) = self.handle.take() {
            if let Some(win) = web_sys::window() {
                win.clear_timeout_with_handle(id);
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.handle = None;
        }
    }
}

/// 退避等待；中途被取消返回 `false`（调用方据此提前收口，不再发下一次）。
///
/// 切小片（50ms）轮询而不是「挂一个会被 abort 的 sleep」：取消时正在睡的 Promise
/// 不会自己 reject，切片最坏让取消晚 50ms 生效，对退避这种几百毫秒的尺度够用。
async fn wait(ms: u64, cancel: &Cancel) -> bool {
    let mut left = ms;
    while left > 0 {
        if cancel.is_cancelled() {
            return false;
        }
        let step = left.min(50);
        sleep_once(step).await;
        left -= step;
    }
    !cancel.is_cancelled()
}

#[cfg(not(target_arch = "wasm32"))]
async fn sleep_once(_ms: u64) {
    // native 上不等真墙钟：单测只验「试了几次、退避算了多少」，真等会让测试串成秒级。
}

#[cfg(target_arch = "wasm32")]
async fn sleep_once(ms: u64) {
    use wasm_bindgen::{JsCast, JsValue};
    use wasm_bindgen_futures::JsFuture;

    let promise = js_sys::Promise::new(&mut |resolve, _reject| {
        match web_sys::window() {
            Some(win) => {
                let _ = win.set_timeout_with_callback_and_timeout_and_arguments_0(
                    resolve.unchecked_ref(),
                    ms.min(i32::MAX as u64) as i32,
                );
            }
            // 没有 window（构建脚本里的字符串渲染）就地放行，别把整条链卡住。
            None => {
                let _ = resolve.call0(&JsValue::NULL);
            }
        }
    });
    let _ = JsFuture::from(promise).await;
}

/// 带退避重试地执行 `attempt_fn`。
///
/// 每次尝试前、每段退避中都问一次取消；不可重试的失败第一次就返回，不空烧次数。
pub async fn with_retry<T, F, Fut>(
    policy: Policy,
    cancel: &Cancel,
    mut attempt_fn: F,
) -> Result<T, Failure>
where
    F: FnMut(u32) -> Fut,
    Fut: std::future::Future<Output = Result<T, Failure>>,
{
    let attempts = policy.attempts.max(1);
    let mut last: Option<Failure> = None;
    for n in 0..attempts {
        if cancel.is_cancelled() {
            return Err(Failure::Cancelled);
        }
        match attempt_fn(n).await {
            Ok(v) => return Ok(v),
            Err(f) => {
                if !f.retryable() || n + 1 == attempts {
                    return Err(f);
                }
                let ms = backoff_ms(n, policy.backoff_base_ms, policy.backoff_cap_ms);
                last = Some(f);
                if !wait(ms, cancel).await {
                    return Err(Failure::Cancelled);
                }
            }
        }
    }
    // 循环至少跑一次，正常到不了这里；兜底用最后一次的因由，不给「成功」的假象。
    Err(last.unwrap_or(Failure::Cancelled))
}

/// 一次要发的请求：方法 + 地址 + 可选请求体。
///
/// 实时判定要发 POST（浙江平台的三个端点都是 POST，且要带 `Referer`——浏览器不许设
/// 那个头，所以走代理）。请求体**原样发出**，不解析、不重排：存证侧发的就是
/// `{"current":1,"size":10}` 这串字节，实时侧重排一次，两边拿到的就不是同一类响应。
#[derive(Debug, Clone, Copy)]
pub struct Wire<'a> {
    pub method: &'a str,
    pub url: &'a str,
    /// POST 的请求体；GET 为 `None`。
    pub body: Option<&'a str>,
}

impl<'a> Wire<'a> {
    #[must_use]
    pub const fn get(url: &'a str) -> Self {
        Self {
            method: "GET",
            url,
            body: None,
        }
    }

    #[must_use]
    pub const fn post(url: &'a str, body: &'a str) -> Self {
        Self {
            method: "POST",
            url,
            body: Some(body),
        }
    }
}

/// 取一次原始字节（不重试）。
///
/// native 上没有 fetch，返回一句「发不出去」——`cargo test` 里 `get_*` 仍能编译、
/// 仍走同一条归类链，只是必然以离线收口。
#[cfg(not(target_arch = "wasm32"))]
async fn once(_wire: Wire<'_>, _policy: &Policy, cancel: &Cancel) -> Result<Vec<u8>, Failure> {
    // native 上闹钟不会响，留一个空槽只是让两种目标的调用形状一致。
    let _timer = Timer::arm(_policy.timeout_ms, || {});
    if cancel.is_cancelled() {
        return Err(Failure::Cancelled);
    }
    Err(Failure::Offline("native 目标没有 fetch".into()))
}

/// 取一次原始字节（不重试）。
#[cfg(target_arch = "wasm32")]
async fn once(wire: Wire<'_>, policy: &Policy, cancel: &Cancel) -> Result<Vec<u8>, Failure> {
    if cancel.is_cancelled() {
        return Err(Failure::Cancelled);
    }
    let ctrl = web_sys::AbortController::new()
        .map_err(|e| Failure::Offline(format!("建不出 AbortController：{e:?}")))?;
    let timed_out = Rc::new(Cell::new(false));

    // 闹钟只做标记 + abort；分类留到异常落地后统一判，别在回调里决定文案。
    // 只为了 `Drop` 活着，别处不读它。
    let _timer = {
        let flag = timed_out.clone();
        let c = ctrl.clone();
        Timer::arm(policy.timeout_ms, move || {
            flag.set(true);
            c.abort();
        })
    };

    // 挂上去之后补问一次：`send` 之前就取消的话，fetch 得当场断。
    *cancel.inner.link.borrow_mut() = Some(ctrl.clone());
    if cancel.is_cancelled() {
        ctrl.abort();
    }

    // 顺序不能换：`abort_signal` 只在 `RequestBuilder` 上，而 `body()` 一调就把 builder
    // 收成已经烘好 options 的 `Request`，之后再挂信号就晚了——超时会变成「没设闹钟」。
    let builder = if wire.method == "POST" {
        gloo_net::http::Request::post(wire.url).header("Content-Type", "application/json")
    } else {
        gloo_net::http::Request::get(wire.url)
    }
    .abort_signal(Some(&ctrl.signal()));

    let sent = match wire.body {
        // 请求体**原样发出**，不重排、不重新序列化：代理与上游看到的必须是存证那批
        // 同一个 body，否则「实时拿到的字节」与「存证的字节」不是同一类东西。
        Some(body) => match builder.body(body) {
            Ok(req) => req.send().await,
            Err(e) => {
                return Err(classify_failure(
                    cancel.is_cancelled(),
                    timed_out.get(),
                    policy.timeout_ms,
                    Failure::Offline(format!("请求体发不出去：{e}")),
                ))
            }
        },
        None => builder.send().await,
    };
    let resp = match sent {
        Ok(resp) => resp,
        Err(e) => {
            return Err(classify_failure(
                cancel.is_cancelled(),
                timed_out.get(),
                policy.timeout_ms,
                Failure::Offline(e.to_string()),
            ))
        }
    };
    let status = resp.status();
    if !resp.ok() {
        return Err(Failure::Status(status));
    }
    resp.binary().await.map_err(|e| {
        classify_failure(
            cancel.is_cancelled(),
            timed_out.get(),
            policy.timeout_ms,
            Failure::parse("一份可读的正文", &e.to_string()),
        )
    })
}

/// 取原始字节（带超时、退避重试与取消）。
pub async fn send_bytes(
    wire: Wire<'_>,
    policy: Policy,
    cancel: &Cancel,
) -> Result<Vec<u8>, Failure> {
    with_retry(policy, cancel, |_n| once(wire, &policy, cancel)).await
}

/// 取原始字节（GET）。
pub async fn get_bytes(url: &str, policy: Policy, cancel: &Cancel) -> Result<Vec<u8>, Failure> {
    send_bytes(Wire::get(url), policy, cancel).await
}

/// 取原始字节（POST，JSON 请求体原样发出）。
pub async fn post_bytes(
    url: &str,
    body: &str,
    policy: Policy,
    cancel: &Cancel,
) -> Result<Vec<u8>, Failure> {
    send_bytes(Wire::post(url, body), policy, cancel).await
}

/// 取文本。
pub async fn get_text(url: &str, policy: Policy, cancel: &Cancel) -> Result<String, Failure> {
    let bytes = get_bytes(url, policy, cancel).await?;
    String::from_utf8(bytes).map_err(|e| Failure::parse("一段文本", &e.to_string()))
}

/// 取 JSON。`label` 是「一份展板数据」这种说法，进解析失败的句子。
pub async fn get_json<T: serde::de::DeserializeOwned>(
    url: &str,
    label: &str,
    policy: Policy,
    cancel: &Cancel,
) -> Result<T, Failure> {
    let bytes = get_bytes(url, policy, cancel).await?;
    serde_json::from_slice(&bytes).map_err(|e| Failure::parse(label, &e.to_string()))
}

// 二进制 crate（`main.rs` 不是 lib）：只被单测或后续调用方碰到的 pub 项会被判
// dead_code，编译期点名，别加 lint 例外（同 `platform/raf.rs` 的写法）。
// 两种 cfg 都要点名：`cargo test` 构建里同样会算 dead_code，`cfg(not(test))` 盖不住。
const _: () = {
    let _ = TIMEOUT_BASE_MS;
    let _ = TIMEOUT_PER_KIB_MS;
    let _ = TIMEOUT_CAP_MS;
    let _ = timeout_ms;
    let _ = backoff_ms;
    let _ = classify_failure;
    // 变体的「never constructed」只有构造一次才认得，点名两个只在 wasm 分支里造的。
    let _ = Failure::Timeout(0);
    let _ = Failure::Status(0);
    let _ = Failure::Cancelled;
    let _ = Failure::Offline;
    let _ = Failure::parse;
    let _ = Failure::retryable;
    let _ = Failure::sentence;
    let _ = Policy::lenient;
    let _ = Policy::attempts;
    let _ = Policy::timeout_ms;
    let _ = Policy::backoff;
    let _ = Cancel::new;
    let _ = Cancel::is_cancelled;
    let _ = Cancel::cancel;
    // native 上 `Timer` 走不到，类型点名一次免得被报「never constructed」。
    let _ = std::mem::size_of::<Timer>();
    let _ = get_text;
    let _ = get_json::<serde_json::Value>;
    let _ = get_bytes;
    let _ = post_bytes;
    let _ = send_bytes;
    let _ = Wire::get;
    let _ = Wire::post;
    // 三个字段同理：`Wire` 造得出来，但 `once` 的真实实现要等代理部署之后才读它们
    // （浏览器不许设 `Referer`，实时链路得走代理）。字段不点名会被 clippy 判死代码，
    // 而 native 的全量 clippy 只在本地 `just clippy` 跑（CI 只拿 web 的 wasm target）。
    let wire = Wire::post("u", "b");
    let _ = (wire.method, wire.url, wire.body);
    let _ = with_retry::<u8, fn(u32) -> std::future::Ready<Result<u8, Failure>>, _>;
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell as TestRefCell;
    use std::rc::Rc as TestRc;

    fn never() -> std::future::Ready<Result<(), Failure>> {
        std::future::ready(Ok(()))
    }

    /// native 上的 `block_on`：请求链是纯 async、退避在 native 上不等真墙钟，
    /// 一个空 waker 循环跑到底就够，不必为几行断言引一个 executor。
    fn block_on<F: std::future::Future>(fut: F) -> F::Output {
        use std::task::{Context, Poll, Waker};
        let mut fut = std::pin::pin!(fut);
        let waker = Waker::noop();
        let mut cx = Context::from_waker(waker);
        loop {
            if let Poll::Ready(out) = fut.as_mut().poll(&mut cx) {
                return out;
            }
        }
    }

    // ── 超时 ────────────────────────────────────────────────────

    /// 体积未知（0 字节）给基准值，不是 0——0 是「不设闹钟」，别让「不知道多大」
    /// 顺手变成无上限。
    #[test]
    fn zero_bytes_still_gets_a_deadline() {
        assert_eq!(
            timeout_ms(0),
            TIMEOUT_BASE_MS,
            "体积未知要给基准上限，不能退化成无上限"
        );
    }

    /// 预算随体积涨，但不是线性失控：封顶在 `TIMEOUT_CAP_MS`。
    #[test]
    fn budget_grows_with_size_and_stops_at_the_cap() {
        let small = timeout_ms(1024);
        let big = timeout_ms(2 * 1024 * 1024);
        assert!(small > TIMEOUT_BASE_MS, "1KiB 至少要多给一份追加预算");
        assert!(big <= TIMEOUT_CAP_MS, "再大也要封顶，等两分钟和挂住没区别");
        assert_eq!(
            timeout_ms(usize::MAX),
            TIMEOUT_CAP_MS,
            "极大体积不能溢出，只能落在封顶"
        );
    }

    // ── 退避 ────────────────────────────────────────────────────

    /// 第一次失败歇 base，之后翻倍。
    #[test]
    fn backoff_doubles_from_the_base() {
        assert_eq!(backoff_ms(0, 400, 4_000), 400, "第一次等待就是 base");
        assert_eq!(backoff_ms(1, 400, 4_000), 800, "第二次翻倍");
        assert_eq!(backoff_ms(2, 400, 4_000), 1_600, "第三次再翻倍");
    }

    /// 负 base 收成 0，不 panic 也不溢出。
    #[test]
    fn negative_base_waits_nothing() {
        for attempt in [0, 1, 5, 40] {
            assert_eq!(
                backoff_ms(attempt, -1, 4_000),
                0,
                "负 base 在 attempt={attempt} 时要收成 0"
            );
        }
    }

    /// 封顶生效；attempt 大到移位会爆的位数也不能溢出。
    #[test]
    fn backoff_is_capped_even_for_absurd_attempts() {
        assert_eq!(backoff_ms(4, 400, 4_000), 4_000, "封顶要生效");
        assert_eq!(backoff_ms(200, 400, 4_000), 4_000, "移位不能溢出");
        assert_eq!(backoff_ms(9, 400, 0), 0, "cap=0 就是不等待");
    }

    // ── 归类 ────────────────────────────────────────────────────

    /// 取消优先于超时：同时发生时按读者的意图算，重试等于无视他。
    #[test]
    fn cancel_outranks_timeout() {
        assert_eq!(
            classify_failure(true, true, 10_000, Failure::Offline("x".into())),
            Failure::Cancelled,
            "取消与超时同时为真时按取消算"
        );
        assert_eq!(
            classify_failure(false, true, 10_000, Failure::Offline("x".into())),
            Failure::Timeout(10_000),
            "只有超时时才算超时，且带上等了多久"
        );
        assert_eq!(
            classify_failure(false, false, 10_000, Failure::Offline("x".into())),
            Failure::Offline("x".into()),
            "都不是就落到原始因由，不能凭空造一个超时"
        );
    }

    /// 可重试与否按类别判：4xx 里只有 408/429 值得再发。
    #[test]
    fn retryable_only_for_transient_causes() {
        assert!(Failure::Offline("x".into()).retryable());
        assert!(Failure::Timeout(1).retryable());
        assert!(Failure::Status(408).retryable(), "408 是服务端等不到我们");
        assert!(Failure::Status(429).retryable(), "429 是限流，歇一下有用");
        assert!(Failure::Status(500).retryable());
        assert!(Failure::Status(599).retryable());
        assert!(!Failure::Status(404).retryable(), "少文件重试一百次也一样");
        assert!(!Failure::Status(403).retryable());
        assert!(!Failure::Status(200).retryable());
        assert!(!Failure::Status(600).retryable(), "600 不在 5xx 区间");
        assert!(!Failure::Parse("x".into()).retryable());
        assert!(!Failure::Cancelled.retryable(), "取消不自动重试");
    }

    /// 每类都有一句人话，且 404 与 503 的下一步动作必须说得不同。
    #[test]
    fn every_class_has_a_sentence_with_a_different_next_step() {
        let all = [
            Failure::Cancelled,
            Failure::Timeout(10_000),
            Failure::Offline("TypeError".into()),
            Failure::Status(404),
            Failure::Status(429),
            Failure::Status(503),
            Failure::Status(418),
            Failure::parse("一份展板数据", "expected value"),
        ];
        for f in &all {
            let s = f.sentence();
            assert!(!s.is_empty(), "{f:?} 要有一句人话");
            assert!(!s.contains("加载失败"), "{f:?} 别退回那句没有信息量的话");
        }
        assert!(
            Failure::Status(404).sentence() != Failure::Status(503).sentence(),
            "404 与 503 一个是部署缺文件、一个是服务端出错，句子不能一样"
        );
        assert!(
            Failure::Timeout(1_500).sentence().contains('2'),
            "不足一秒的等待要向上取整到 1 秒以上，不能印 0 秒"
        );
        assert!(
            Failure::parse("一份展板数据", "expected value")
                .sentence()
                .contains("一份展板数据"),
            "解析失败的句子要带上丢的是什么"
        );
    }

    // ── 取消 ────────────────────────────────────────────────────

    /// 已取消再取消：粘性，不翻回未取消，也不 panic。
    #[test]
    fn cancelling_twice_stays_cancelled() {
        let c = Cancel::new();
        assert!(!c.is_cancelled(), "刚建的令牌不该是已取消");
        c.cancel();
        assert!(c.is_cancelled());
        c.cancel();
        assert!(c.is_cancelled(), "第二次取消不能把状态翻回去");
    }

    /// clone 出来的是同一份取消：一处置位，另一处立刻看得见。
    #[test]
    fn clones_share_one_flag() {
        let a = Cancel::new();
        let b = a.clone();
        b.cancel();
        assert!(
            a.is_cancelled(),
            "取消要跨 clone 可见，否则 await 点各持一份各看各的"
        );
    }

    // ── 重试循环 ────────────────────────────────────────────────

    /// 不可重试的失败第一次就收口，不空烧次数。
    #[test]
    fn non_retryable_failure_stops_immediately() {
        let tries = TestRc::new(TestRefCell::new(0));
        let t = tries.clone();
        let c = Cancel::new();
        let policy = Policy::default();
        let out = block_on(with_retry(policy, &c, move |_n| {
            let t = t.clone();
            async move {
                *t.borrow_mut() += 1;
                Err::<(), _>(Failure::Status(404))
            }
        }));
        assert_eq!(out, Err(Failure::Status(404)));
        assert_eq!(*tries.borrow(), 1, "404 只该试一次");
    }

    /// 可重试的失败用完次数后把最后一个因由交出去，不吞成「成功」。
    #[test]
    fn retryable_failure_burns_the_budget_then_reports() {
        let tries = TestRc::new(TestRefCell::new(0));
        let t = tries.clone();
        let c = Cancel::new();
        let policy = Policy::default().attempts(3).backoff(0, 0);
        let out = block_on(with_retry(policy, &c, move |_n| {
            let t = t.clone();
            async move {
                *t.borrow_mut() += 1;
                Err::<(), _>(Failure::Timeout(10))
            }
        }));
        assert_eq!(out, Err(Failure::Timeout(10)), "要给回真实的因由");
        assert_eq!(*tries.borrow(), 3, "默认三次用完才收口");
    }

    /// 成功就立刻停，不再多发。
    #[test]
    fn success_short_circuits_the_loop() {
        let c = Cancel::new();
        let policy = Policy::default();
        let out = block_on(with_retry(policy, &c, |_n| never()));
        assert_eq!(out, Ok(()));
    }

    /// 已取消再进重试：一次都不发，直接报取消——不是网络错误。
    #[test]
    fn cancelled_token_neither_sends_nor_retries() {
        let tries = TestRc::new(TestRefCell::new(0));
        let t = tries.clone();
        let c = Cancel::new();
        c.cancel();
        let policy = Policy::default();
        let out = block_on(with_retry(policy, &c, move |_n| {
            let t = t.clone();
            async move {
                *t.borrow_mut() += 1;
                Ok::<(), Failure>(())
            }
        }));
        assert_eq!(out, Err(Failure::Cancelled));
        assert_eq!(*tries.borrow(), 0, "已取消就一次都别发");

        // 再取消一次也还是取消，不会翻回成功。
        c.cancel();
        assert!(c.is_cancelled());
    }

    /// 失败后在退避途中被取消：报取消，不再发下一次。
    #[test]
    fn cancel_during_backoff_stops_the_loop() {
        let tries = TestRc::new(TestRefCell::new(0));
        let t = tries.clone();
        let c = Cancel::new();
        let policy = Policy::default().attempts(5).backoff(400, 4_000);
        let token = c.clone();
        let out = block_on(with_retry(policy, &c, move |_n| {
            let t = t.clone();
            let token = token.clone();
            async move {
                *t.borrow_mut() += 1;
                token.cancel();
                Err::<(), _>(Failure::Timeout(10))
            }
        }));
        assert_eq!(out, Err(Failure::Cancelled), "退避途中取消要报取消");
        assert_eq!(*tries.borrow(), 1, "取消之后不许再发下一次");
    }

    // ── 策略 ────────────────────────────────────────────────────

    /// 0 次按 1 次算：没有「一次都不试」这种策略。
    #[test]
    fn zero_attempts_is_still_one_try() {
        assert_eq!(Policy::default().attempts(0).attempts, 1);
    }

    /// 宽松策略不设上限、只试一次——后台预取不该重试。
    #[test]
    fn lenient_policy_has_no_deadline_and_one_try() {
        let p = Policy::lenient();
        assert_eq!(p.timeout_ms, 0, "0 是「不设闹钟」");
        assert_eq!(p.attempts, 1);
    }
}
