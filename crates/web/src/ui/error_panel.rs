//! 载入失败面板：说清是谁的问题、下一步做什么，并给一串能整段复制出去的诊断。
//!
//! 归 W025 所有。
//!
//! **为什么不能只有一行红字加原始异常**：现实里的「载入失败」是四件不同的事——
//! 你选的文件没读出来、文件读到了但不是 `data.json`、请求根本没发出去、服务器有
//! 回应但给的不是数据。四种塌成一句话之后，读者只知道「失败了」，于是只会做同一
//! 件事：刷新重试。而文件本身坏的那种，重试一百次还是同一份坏文件。
//!
//! 所以骨架固定成「归哪一边 → 出了什么事 → 下一步」：
//!
//! - [`Side`] 只有两档，正是任务要求的分界：**你的文件**与**网络或服务端**。
//!   它决定标题那枚徽标的颜色，也决定给不给重试按钮——环境问题重试有实质意义，
//!   文件问题重试只是让读者原地打转。
//! - 四类 [`Failure`] 各带一句自己的下一步。句子是常量、native 单测逐条钉住，
//!   视图里绝不再写第二份：同一条建议写两遍，改一处忘一处时页面会出现两句不一样
//!   的话，而没有任何门禁会红。
//! - 诊断串（[`Failure::diagnostics`]）带**文件名**与**请求地址**：只贴一句「载入
//!   失败」给同事，对方还得反过来问三句才可能复现。
//! - 原始错误折在 `<details>` 里，不丢。人话是我们挑出来的解释，原文才是现场——
//!   解释错了的时候，只有原文能把它纠正回来。
//!
//! 分类**不靠猜文案**：站点那一路的失败本来就带着 `platform::http::Failure`
//! （请求层已经分好超时 / 断网 / 状态码 / 正文读不成），这里只做「翻译成读者视角」，
//! 不重复判定。

use crate::platform::clipboard::{self, CopyError};
use crate::platform::http;
use leptos::prelude::*;

/// 站点自己那份数据的文件名。它也是诊断串里「文件」一栏的固定值。
pub const SITE_FILE: &str = "data.json";

/// 选完文件、还没读到内容就失败时，文件名可能根本取不到。
pub const UNKNOWN_FILE: &str = "（选中的文件，名字没取到）";

/// 两边的标题。第一枚徽标印的就是它——读者先知道「该动手的是谁」，再读细节。
pub const SIDE_YOURS: &str = "你的文件有问题";
pub const SIDE_ENV: &str = "网络或服务端的问题";

// ---------------------------------------------------------------------------
// 四句话组：标题 / 出了什么事 / 下一步。四组互不相同，靠单测钉住。
// ---------------------------------------------------------------------------

/// 文件读不出来：**内容还没被看过**，所以不能替它下「文件坏了」的结论。
pub const T_UNREADABLE: &str = "这个文件没读出来";
pub const W_UNREADABLE: &str = "浏览器在「把文件读成文本」这一步就断了。选完之后文件被移走、改名，或者系统不给这个位置读，都会这样；文件内容本身还没被看过。";
pub const N_UNREADABLE: &str = "再点一次「载入我的 data.json」重选这个文件。还是不行就先确认它还在原处、后缀是 .json，并且挪到桌面再试一次。";

/// 文件读到了但过不了校验：要改的是文件，重试没有意义。
pub const T_INVALID: &str = "文件读到了，但不是能用的 data.json";
pub const W_INVALID: &str = "内容读到了，可过不了校验：要么 JSON 语法坏了，要么字段名与类型对不上。站内只负责报告，不改你的文件。";
pub const N_INVALID: &str =
    "按下面诊断里点名的字段改这一份，或者用 assay export 重新导出一份再载入。";

/// 请求没发出去 / 没有回应：与文件无关，站点数据一点没动。
pub const T_UNREACHABLE: &str = "请求没发到服务器";
pub const W_UNREACHABLE: &str = "请求没有发出去，或者一直没有回应。断网、代理挂掉、跨域限制都会这样，跟你手上有没有文件无关；页面上的旧数据一个字都没动。";
pub const N_UNREACHABLE: &str =
    "点「重试」。连试三次都不行，先确认这台机器能打开别的网页，再回来看诊断里那个地址。";

/// 服务器有回应但给的不是数据：分「过一会儿能好」与「重试白搭」两种下一步。
pub const T_REFUSED: &str = "服务器回了，但给的不是数据";
pub const W_REFUSED: &str = "有回应，可给的不是这份数据。常见是部署里缺这个文件、地址被重定向到一张错误页，或者服务端自己出错。";
/// 5xx / 408 / 429：过一会儿再试有实质意义。
pub const N_REFUSED_RETRY: &str = "点「重试」。服务端自己出错或者限流时，隔一会儿再试通常就好了。";
/// 404 这类：重试一百次也是同一个 404。
pub const N_REFUSED_STUCK: &str = "重试基本没用：多半是部署里缺这个文件。要看站内数据就点「恢复展板」，自己那一批请在本机用 assay 跑。";

/// 动作与标签。
pub const RETRY: &str = "重试";
pub const COPY_DIAG: &str = "复制诊断串";
pub const COPIED: &str = "已复制，可以直接贴给别人";
/// 折叠条的说明。**诊断串本身就是折叠内容**：剪贴板不可用时（非安全上下文）读者
/// 得能自己拖选，所以它不能只活在剪贴板里。原文是这串的最后一行，不另开一块。
pub const RAW_LABEL: &str = "诊断串与原始错误（可拖选复制）";
pub const FILE_LABEL: &str = "文件";
pub const URL_LABEL: &str = "请求地址";
pub const PAGE_LABEL: &str = "页面";
/// 诊断串的第一行。贴进聊天窗口时，对方先看见这是什么东西。
pub const DIAG_TITLE: &str = "数与验 · 载入失败诊断";
/// 调查现场时最缺的往往就是原文；截短到一条聊天消息装得下，也不至于被截成半句。
pub const MAX_RAW_CHARS: usize = 400;

/// 浏览器有时只给一个拒绝、不给原因（`File.text()` 就是这样），原文栏只能给这句，
/// 不能留白——留白会被读成「没有原文」。
pub const RAW_EMPTY: &str = "（浏览器没有给出原因，只有这一次拒绝）";

/// 复制没成功时的那句。两种失败各说一句，不塌成「复制失败」。
pub fn copy_failed(e: CopyError) -> String {
    match e {
        CopyError::Unavailable => format!("复制没成功：{e}。下面那段可以按住拖选，自己复制。"),
        CopyError::Refused => format!("复制没成功：{e}。再点一次这个按钮通常就好了。"),
    }
}

/// 面板徽标上的那一档：问题落在谁身上。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// 读者的文件。重试只是让人原地打转，得动手改东西。
    Yours,
    /// 网络或服务端。同一份文件重发一次可能就好了。
    Env,
}

impl Side {
    /// 徽标文字。
    pub const fn label(self) -> &'static str {
        match self {
            Side::Yours => SIDE_YOURS,
            Side::Env => SIDE_ENV,
        }
    }

    /// 落在类名上的色调。红只给「你的文件」——那是要动手改的一边；
    /// 环境问题染成警告色，红留给「这份东西确实不对」。
    pub const fn tone(self) -> &'static str {
        match self {
            Side::Yours => "bad",
            Side::Env => "warn",
        }
    }
}

/// 一次载入失败。四个变体就是四种下一步，不是四种措辞。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// 选中的文件读不出来（被移走、没权限、浏览器不给读）。内容没看过。
    FileUnreadable { file: String, raw: String },
    /// 文件读到了，但解析或字段校验不过。
    FileInvalid { file: String, raw: String },
    /// 请求没发出去，或者没等到回应（断网、代理、跨域、超时、取消）。
    Unreachable { url: String, raw: String },
    /// 服务器有回应，但给的不是数据：非 2xx，或者正文读不成。`status` 为 `None`
    /// 表示压根没有状态码（拿到了字节，但不是 `data.json`）。
    ServerRefused {
        url: String,
        status: Option<u16>,
        raw: String,
    },
}

impl Failure {
    /// 选中的文件读不出来。`file` 多半取得到（读者刚选过），取不到给 [`UNKNOWN_FILE`]。
    pub fn unreadable(file: &str, raw: String) -> Self {
        Self::FileUnreadable {
            file: non_empty(file),
            raw,
        }
    }

    /// 文件读到了，但过不了校验。`detail` 是解析器或校验器给出的那一句。
    pub fn invalid(file: &str, detail: String) -> Self {
        Self::FileInvalid {
            file: non_empty(file),
            raw: detail,
        }
    }

    /// 把请求层的分类翻成读者视角。
    ///
    /// 只在三处改写：断网 / 超时 / 取消并成「没发到」一类（下一步都是重试，
    /// 读者分不清也没意义），非 2xx 与正文读不成并进「服务器回了但不是数据」。
    /// `status` 原样带着，重试有没有用交给 [`Failure::retryable`] 判，不在这条链上丢。
    pub fn from_http(f: &http::Failure, url: &str) -> Self {
        match f {
            http::Failure::Status(code) => Self::ServerRefused {
                url: url.to_string(),
                status: Some(*code),
                raw: f.sentence(),
            },
            http::Failure::Parse(msg) => Self::ServerRefused {
                url: url.to_string(),
                status: None,
                raw: msg.clone(),
            },
            http::Failure::Offline(_) | http::Failure::Timeout(_) | http::Failure::Cancelled => {
                Self::Unreachable {
                    url: url.to_string(),
                    raw: f.sentence(),
                }
            }
        }
    }

    /// 归哪一边。
    pub const fn side(&self) -> Side {
        match self {
            Self::FileUnreadable { .. } | Self::FileInvalid { .. } => Side::Yours,
            Self::Unreachable { .. } | Self::ServerRefused { .. } => Side::Env,
        }
    }

    /// 标题：一句话说清出了什么事。
    pub const fn title(&self) -> &'static str {
        match self {
            Self::FileUnreadable { .. } => T_UNREADABLE,
            Self::FileInvalid { .. } => T_INVALID,
            Self::Unreachable { .. } => T_UNREACHABLE,
            Self::ServerRefused { .. } => T_REFUSED,
        }
    }

    /// 细节：这一类的机制，不带变量。
    pub const fn what(&self) -> &'static str {
        match self {
            Self::FileUnreadable { .. } => W_UNREADABLE,
            Self::FileInvalid { .. } => W_INVALID,
            Self::Unreachable { .. } => W_UNREACHABLE,
            Self::ServerRefused { .. } => W_REFUSED,
        }
    }

    /// 下一步。只在这一处分支，视图照抄。
    pub const fn next_step(&self) -> &'static str {
        match self {
            Self::FileUnreadable { .. } => N_UNREADABLE,
            Self::FileInvalid { .. } => N_INVALID,
            Self::Unreachable { .. } => N_UNREACHABLE,
            Self::ServerRefused { status, .. } => match status {
                Some(code) if retryable_status(*code) => N_REFUSED_RETRY,
                Some(_) => N_REFUSED_STUCK,
                // 没有状态码说明有回应、只是正文不对：下一次可能就是对的页面。
                None => N_REFUSED_RETRY,
            },
        }
    }

    /// 再发一次有没有意义。取消、字段错没有；5xx / 408 / 429 有。
    pub const fn retryable(&self) -> bool {
        match self {
            // 重选一次文件也算重试，只是按的是另一个按钮。
            Self::FileUnreadable { .. } => true,
            Self::Unreachable { .. } => true,
            Self::FileInvalid { .. } => false,
            Self::ServerRefused { status, .. } => match status {
                Some(code) => retryable_status(*code),
                None => true,
            },
        }
    }

    /// 涉及的文件名。站点那一路恒为 [`SITE_FILE`]——它也是读者最需要看见的名字。
    pub fn file(&self) -> &str {
        match self {
            Self::FileUnreadable { file, .. } | Self::FileInvalid { file, .. } => file,
            Self::Unreachable { .. } | Self::ServerRefused { .. } => SITE_FILE,
        }
    }

    /// 出事时请求的地址。文件那两路没有请求，给空串（面板与诊断串都会跳过它）。
    pub fn url(&self) -> &str {
        match self {
            Self::Unreachable { url, .. } | Self::ServerRefused { url, .. } => url,
            Self::FileUnreadable { .. } | Self::FileInvalid { .. } => "",
        }
    }

    /// 原始错误的原文（已压平换行、截到 [`MAX_RAW_CHARS`]）。
    pub fn raw(&self) -> String {
        let raw = match self {
            Self::FileUnreadable { raw, .. }
            | Self::FileInvalid { raw, .. }
            | Self::Unreachable { raw, .. }
            | Self::ServerRefused { raw, .. } => raw,
        };
        let flat = clip(raw);
        if flat.is_empty() {
            // 浏览器对 `File.text()` 只给一个拒绝、不给原因：原文栏空着会被读成
            // 「没有原文」，其实是没有原文可给。给一句占位，别留白。
            RAW_EMPTY.to_string()
        } else {
            flat
        }
    }

    /// 可整段复制的诊断串。
    ///
    /// 顺序是「谁的、哪个文件、哪个地址、哪一页、原文」：类别打头，读者和接手的人
    /// 都先知道这件事归哪一边。`page` 由调用方给（地址栏），纯函数不碰浏览器。
    pub fn diagnostics(&self, page: &str) -> String {
        let mut out = String::from(DIAG_TITLE);
        out.push_str("\n类别：");
        out.push_str(self.side().label());
        out.push_str(" / ");
        out.push_str(self.title());

        out.push('\n');
        out.push_str(FILE_LABEL);
        out.push('：');
        out.push_str(self.file());

        if !self.url().is_empty() {
            out.push('\n');
            out.push_str(URL_LABEL);
            out.push('：');
            out.push_str(self.url());
        }
        if !page.is_empty() {
            out.push('\n');
            out.push_str(PAGE_LABEL);
            out.push('：');
            out.push_str(page);
        }

        out.push('\n');
        // 短标签「原始错误」与折叠条的 `RAW_LABEL` 分开：那一条要说明「折叠」。
        out.push_str("原始错误：");
        out.push_str(&self.raw());
        out
    }
}

/// 408（服务端等不到我们）、429（限流）、5xx（服务端自己出错）值得再发一次；
/// 其余 4xx（404 少文件、403 权限）重试一百次也一样。与 `http::Failure::retryable`
/// 是同一套判断——那边按变体分，这边只剩状态码，规则写在一个函数里免得两处漂移。
const fn retryable_status(code: u16) -> bool {
    code == 408 || code == 429 || code >= 500
}

/// 空串换成占位：印出「文件：」后面什么都没有，读者会以为文件名被截了。
fn non_empty(s: &str) -> String {
    if s.trim().is_empty() {
        UNKNOWN_FILE.to_string()
    } else {
        s.to_string()
    }
}

/// 压平换行、截到上限。浏览器的异常原文偶尔带一整段栈，原样进面板就是一面墙。
fn clip(raw: &str) -> String {
    let flat = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= MAX_RAW_CHARS {
        flat
    } else {
        let head: String = flat.chars().take(MAX_RAW_CHARS).collect();
        format!("{head}…")
    }
}

/// 面板本体。
///
/// 根节点同时带 `load-error`：`verify-ui` 的历史断言读的就是这个类名，换名字等于
/// 让一条真实入口走查静默失效。
///
/// `retry` 为 `None` 时不渲染按钮（用户文件那两类的下一步是「重新选一次文件」，
/// 只有站点那一路才给重试）。
#[component]
pub fn ErrorPanel(
    failure: Failure,
    /// 站点那一路才给重试；用户文件那两路的下一步是重新选文件。
    #[prop(optional)]
    retry: Option<Callback<()>>,
    /// 出错那一刻的页面地址，进诊断串。
    #[prop(into)]
    page: String,
) -> impl IntoView {
    let copied = RwSignal::new(false);
    let copy_err = RwSignal::new(String::new());

    let file = failure.file().to_string();
    let url = failure.url().to_string();
    let diag = failure.diagnostics(&page);
    let for_copy = diag.clone();

    let copy = move |_| {
        let text = for_copy.clone();
        leptos::task::spawn_local(async move {
            match clipboard::write_text(&text).await {
                Ok(()) => {
                    copied.set(true);
                    copy_err.set(String::new());
                }
                Err(e) => {
                    copied.set(false);
                    copy_err.set(copy_failed(e));
                }
            }
        });
    };

    let side = failure.side();
    let panel = format!("load-error errpanel {}", side.tone());
    let chip = format!("chip {}", side.tone());
    let title = failure.title();
    let what = failure.what();
    let next = failure.next_step();

    view! {
        // `role=alert` 放在根上：整块是同一件事，拆成两段会让读屏先念一半。
        <section class=panel role="alert" data-view="error-panel">
            <p class="errpanel-head">
                <span class=chip>{side.label()}</span>
                <span class="errpanel-title">{title}</span>
            </p>
            <p class="errpanel-what">{what}</p>
            <p class="errpanel-where">
                <span class="errpanel-label">{FILE_LABEL}</span>
                <code>{file}</code>
                {(!url.is_empty()).then(|| view! {
                    <span class="errpanel-label">{URL_LABEL}</span>
                    <code>{url}</code>
                })}
            </p>
            <p class="errpanel-next">{next}</p>
            <p class="errpanel-actions">
                {retry.map(|cb| view! {
                    <button type="button" class="btn btn-primary" on:click=move |_| cb.run(())>
                        {RETRY}
                    </button>
                })}
                <button type="button" class="btn" on:click=copy>{COPY_DIAG}</button>
                {move || copied.get().then(|| view! { <span class="chip ok">{COPIED}</span> })}
            </p>
            {move || {
                let e = copy_err.get();
                (!e.is_empty()).then(|| view! { <p class="errpanel-copyfail">{e}</p> })
            }}
            // 诊断串整段挂在折叠里：剪贴板不可用时它得能用手拖选，所以不能只活在
            // 剪贴板里。原文是这串的最后一行，从头到尾是一份可以整段贴出去的东西。
            <details class="errpanel-raw">
                <summary>{RAW_LABEL}</summary>
                <pre class="errpanel-pre">{diag}</pre>
            </details>
        </section>
    }
}

#[cfg(not(test))]
const _: () = {
    let _ = std::mem::size_of::<Failure>();
    let _ = std::mem::size_of::<Side>();
    // 只有单测在读它；wasm 构建里没有调用点，`-D warnings` 会判 dead_code。
    let _ = Failure::retryable;
};

#[cfg(test)]
mod tests {
    use super::*;

    fn bad_url() -> Failure {
        Failure::Unreachable {
            url: "https://example.test/assay/data.json".into(),
            raw: "TypeError: Failed to fetch".into(),
        }
    }

    fn status(code: u16) -> Failure {
        Failure::from_http(
            &http::Failure::Status(code),
            "https://example.test/assay/data.json",
        )
    }

    /// 四种失败必须分成两档，且每档两类——这是整个面板的存在理由。
    #[test]
    fn the_four_failures_split_two_and_two_across_the_two_sides() {
        let all = [
            Failure::unreadable("mine.json", "NotReadableError".into()),
            Failure::invalid("mine.json", "缺字段 datasets".into()),
            bad_url(),
            status(500),
        ];
        let yours = all.iter().filter(|f| f.side() == Side::Yours).count();
        let env = all.iter().filter(|f| f.side() == Side::Env).count();
        assert_eq!(
            (yours, env),
            (2, 2),
            "两档各两类；塌成一类时读者又会滑回「一律重试」"
        );
        assert_ne!(Side::Yours.tone(), Side::Env.tone(), "两档的颜色必须不同");
    }

    /// 四句标题 / 细节 / 下一步各自互不相同，且都是完整句子。
    #[test]
    fn every_class_has_its_own_three_lines() {
        let all = [
            Failure::unreadable("mine.json", "x".into()),
            Failure::invalid("mine.json", "x".into()),
            bad_url(),
            status(500),
        ];
        for pair in all.windows(2) {
            assert_ne!(pair[0].title(), pair[1].title());
            assert_ne!(pair[0].what(), pair[1].what());
        }
        for f in &all {
            assert!(!f.title().trim().is_empty());
            assert!(f.what().ends_with('。'), "细节是整句：{}", f.what());
            assert!(
                f.next_step().ends_with('。'),
                "下一步是整句：{}",
                f.next_step()
            );
            assert!(
                f.next_step().starts_with(['点', '再', '按', '重']),
                "下一步得是可照做的动作，不是一个名词：{}",
                f.next_step()
            );
        }
    }

    /// 重试只在有意义时才算数：文件坏了、404 都没有。
    #[test]
    fn retry_is_offered_only_where_it_can_help() {
        assert!(
            Failure::unreadable("a.json", "x".into()).retryable(),
            "重选文件也是重试"
        );
        assert!(!Failure::invalid("a.json", "x".into()).retryable());
        assert!(bad_url().retryable());
        assert!(status(500).retryable());
        assert!(status(429).retryable());
        assert!(status(408).retryable());
        assert!(!status(404).retryable(), "404 重试一百次也是 404");
        assert!(!status(403).retryable());
        assert!(
            Failure::from_http(&http::Failure::Cancelled, "u").retryable(),
            "取消之后重新载入是有意义的"
        );
    }

    /// 下一步跟着「重试有没有用」走，不共用一句。
    #[test]
    fn the_stuck_and_the_transient_get_different_advice() {
        assert_eq!(status(503).next_step(), N_REFUSED_RETRY);
        assert_eq!(status(404).next_step(), N_REFUSED_STUCK);
        assert_ne!(status(404).next_step(), status(503).next_step());
        // 没有状态码（给了字节但不是 data.json）按可重试说。
        let body = Failure::from_http(&http::Failure::Parse("不是 JSON".into()), "u");
        assert_eq!(body.next_step(), N_REFUSED_RETRY);
    }

    /// 请求层的分类不许在翻译时丢掉：断网 / 超时 / 取消落一处，状态码原样留着。
    #[test]
    fn the_request_layer_classification_is_kept() {
        let offline = Failure::from_http(&http::Failure::Offline("没网".into()), "u");
        let timeout = Failure::from_http(&http::Failure::Timeout(10_000), "u");
        assert_eq!(offline.side(), Side::Env);
        assert!(matches!(offline, Failure::Unreachable { .. }));
        assert!(matches!(timeout, Failure::Unreachable { .. }));

        let not_found = status(404);
        assert_eq!(not_found.file(), SITE_FILE);
        // 原文来自请求层自己的句子，不是这里另编一句。
        assert!(not_found.raw().contains("404"), "{}", not_found.raw());
    }

    /// 诊断串必须带文件名与请求地址，否则贴出去对方还得反问。
    #[test]
    fn diagnostics_carry_the_file_name_and_the_request_url() {
        let f = status(500);
        let text = f.diagnostics("https://example.test/assay/#/");
        assert!(text.starts_with(DIAG_TITLE), "{text}");
        assert!(
            text.contains("https://example.test/assay/data.json"),
            "{text}"
        );
        assert!(text.contains("请求地址"), "{text}");
        assert!(
            text.contains("https://example.test/assay/#/"),
            "页面地址也要在：{text}"
        );
        assert!(
            text.contains("服务器回了"),
            "要带类别，别让人只看见一串 URL：{text}"
        );
        assert!(text.contains("500"), "原文要带状态码：{text}");
        // 站点那一路的文件名恒为 data.json，读者一眼看得出说的是哪个文件。
        assert!(text.contains("data.json"));

        // 用户文件那一路：文件名来自读者选的，没有请求就不印空的地址标签。
        let mine = Failure::invalid("mine.json", "缺字段 datasets".into());
        let text = mine.diagnostics("https://example.test/assay/#/");
        assert!(text.contains("mine.json"), "{text}");
        assert!(!text.contains("请求地址"), "文件那一路没有请求：{text}");
        assert!(text.contains("缺字段 datasets"));
    }

    /// 取不到文件名时给占位，不许出现「文件：」后面空的。
    #[test]
    fn a_missing_file_name_gets_a_placeholder() {
        let f = Failure::unreadable("   ", "NotReadableError".into());
        assert_eq!(f.file(), UNKNOWN_FILE);
        assert!(f.diagnostics("").contains(UNKNOWN_FILE));
    }

    /// 原文按上限截断并压平换行，长栈不会把面板撑成一面墙。
    #[test]
    fn long_raw_text_is_flattened_and_clipped() {
        let long = format!("第一行\n第二行\n{}", "长".repeat(MAX_RAW_CHARS));
        let f = Failure::unreadable("a.json", long);
        let raw = f.raw();
        assert!(!raw.contains('\n'), "换行要压平");
        assert_eq!(
            raw.chars().count(),
            MAX_RAW_CHARS + 1,
            "截到上限再加一个省略号"
        );
        assert!(raw.ends_with('…'));

        // 短原文不动。
        assert_eq!(Failure::invalid("a.json", " 短 ".into()).raw(), "短");
    }

    /// 复制失败的两句话不同：一种要换环境，一种再点一次就行。
    #[test]
    fn copy_failure_advice_differs_by_cause() {
        let no_api = copy_failed(CopyError::Unavailable);
        let refused = copy_failed(CopyError::Refused);
        assert_ne!(no_api, refused);
        assert!(no_api.contains("拖选"), "{no_api}");
        assert!(refused.contains("再点一次"), "{refused}");
        // 「下面那段可以拖选」得有东西可拖：折叠条本身也点明可拖选。
        assert!(
            RAW_LABEL.contains("拖选"),
            "承诺了拖选，就得有一条写着能拖选的块：{RAW_LABEL}"
        );
    }
}
