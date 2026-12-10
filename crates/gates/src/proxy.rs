//! 实时取数代理的对账门禁：`proxy/src/index.js` ↔ 两个 Rust 适配器（不变量 16）。
//!
//! 迁自 `scripts/check-proxy-parity.py`（488 行）。为什么需要它：代理与存证是**同一种请求
//! 的两个出口**。`crates/core/src/api.rs` 与 `crates/core/src/hzdata_source.rs` 里写死了
//! `BASE` / 端点路径 / `Referer` / `User-Agent`，存证时真正发出去的就是这些；代理必须逐字
//! 一致，否则浏览器拿到的字节和证据包里的字节不是同一类东西，「实时 vs 已存证」的双轨对比
//! 无从谈起。而且这种漂移不会报错：代理照样 200，页面照样出图，只是结论悄悄不可比。同类
//! 事故项目里已有四处（D30 阈值两处实现、D57 哈希字节序三份副本、D58 safe_id 两份、
//! D60 日期算法两份），所以同样交给机器守。见 D123。
//!
//! 核四件事，一条都没减：
//!
//! 1. **常量逐字一致**：两个 `origin` / `base` / `referer` / `User-Agent`。
//! 2. **路径白名单双向**：Rust 侧每个真实端点都必须被 JS 白名单匹配（漏了 = 实时模式取不
//!    到）；白名单外的路径必须被拒（宽了 = 开放转发，SSRF）。
//! 3. **字节透传纪律**（禁项扫描，跳过注释）：代理不许读响应体、不许解码路径、不许缓存。
//!    `JSON.parse` / `.json()` / `.text()` / `decodeURIComponent` 任一出现就是「代理碰过
//!    字节」的机器可见证据——不变量 3 说哈希只算原始字节。
//! 4. **CORS 配置**：`wrangler.toml` 的 `ALLOWED_ORIGINS` 与 JS 的 `DEFAULT_ORIGINS` 是
//!    同一份，别处再抄一遍。
//!
//! 再加一条 JS 语法实测（装了 `node` 才跑，没装就在 stderr 说明「这一项本轮没人守」——
//! 跳过不等于守住了）。
//!
//! 退出码：0 通过；1 有不一致；2 跑不动 / 看不懂。与 python 的差别只有「跑不动」那一档：
//! python 遇到异常退 1 并打 traceback，这里退 2，让「环境不对」和「判据红」是两个码。
//!
//! ## 没引 `regex` crate（沿 D129 / D131 的依赖立场）
//!
//! gates 的直接依赖仍然只有 workspace 已有的 `sha2`。这里需要的是**编译并匹配 JS 正则字面
//! 量**，看着正是 `regex` 的活，但硬引不行：
//!
//! - 白名单只有五条，写法全在同一类里（`^`、`$`、字面量、`\/`、`[^\/]+`）。手写的
//!   [`Pat`] 覆盖这一类，并对**类外的写法一律判「看不懂」→ 退 2**，绝不静默当成「不匹配」。
//!   这比 `regex` 更安全：`regex` 会把 `(?<=x)` 直接编译掉，而本门禁不知道它改了什么语义。
//! - `regex` 的 `\b` 不支持 Unicode 逐字符回看，python 的 `\b` 按 Unicode 词字符判；两侧
//!   本来就得自己写边界判断，引 crate 省不掉这一段。
//!
//! ## 两处和直觉不一样的地方（照搬 python，不改口径）
//!
//! - **禁项的行号是「剥离后」的行号**。[`strip_js_comments`] 把块注释整段删掉（含其中的换
//!   行），所以报错里的 `proxy/src/index.js:176` 可能小于真实行号（真实树上实测差 44 行）。
//!   改它等于换判据，四层对账当场就会红，所以这里复刻并把它标出来，不当成已修好。
//! - **匹配语义取 `re.match`（只在串首开始），而 JS 运行时用的是 `re.test`（首尾都不锚）**。
//!   当前五条白名单都以 `^` 开头，两者等价；哪天写一条不带 `^` 的，本门禁看到的会比代理
//!   实际放行的更窄——那条 pattern 会同时被 [`MUST_REJECT`] 的越权样本问倒，不至于静默。

use std::path::{Path, PathBuf};
use std::process::Command;

// 扫描的三个最小件住在 `strip.rs`（与 `arch.rs` 共用）：词字符的定义一旦分叉，
// 两道门禁的 `\b` 就不是同一个 `\b` 了。
use crate::strip::{is_word, match_token, skip_ws};

const PROXY_REL: &str = "proxy/src/index.js";
const WRANGLER_REL: &str = "proxy/wrangler.toml";
const API_REL: &str = "crates/core/src/api.rs";
const HZ_REL: &str = "crates/core/src/hzdata_source.rs";

/// 允许的页面来源必须两处一致；这个是 JS 侧那个常量的名字。
const ORIGINS_KEY: &str = "DEFAULT_ORIGINS";

/// Rust 侧真实调用的端点（`{}` 表示 id 段）。必须全部被 JS 白名单接受。
const RUST_ENDPOINTS: &[(&str, &[&str])] = &[
    (
        "zj",
        &[
            "/dataCatalog/dataQueryPage",
            "/dataCatalog/catalogDetail/{}",
            "/dataCatalog/catalogDataPreview/{}",
        ],
    ),
    ("hz", &["/api/tables", "/api/tables/{}"]),
];

/// 白名单必须拒掉的路径（防开放转发）。第一组是真实存在的邻近端点，
/// 第二组是路径穿越与越权尝试。
const MUST_REJECT: &[(&str, &[&str])] = &[
    (
        "zj",
        &[
            "/dataCatalog/categoryQueryPage", // 平台另一个接口（total 差一条，见记忆）
            "/dataCatalog/dataQueryPageX",
            "/dopServer/dataCatalog/dataQueryPage", // base 重复拼接
            "/dataCatalog/catalogDetail/a/b",       // 多一段
            "/admin",
            "/",
        ],
    ),
    (
        "hz",
        &["/api/tablesx", "/api/tables/a/b", "/api/admin", "/"],
    ),
];

/// `{}` 段用的样本 id：真实接口回过的一串 base64 风格 id，含 `%3D`，
/// 用来同时验「编码保真」与「`[^\/]+` 不吃斜杠」。
const ID_SAMPLE: &str = "05azA69gM5LYZEhkgZlOYA%3D%3D";

/// 禁项的判定形态。四种覆盖 python 侧那九条正则的全部差异——差异不是风格问题：
/// `\bdecodeURI\b` 之所以抓不到 `decodeURIComponent`，靠的就是尾部那个词边界。
enum Ban {
    /// `\b<字面量>\b`：两端都要词边界。
    Word(&'static str),
    /// `\b<字面量>`：只要头部边界（字面量自带结尾的点号，尾部没有 `\b`）。
    WordThen(&'static str),
    /// `\.<名字>\s*\(\s*\)`：空参调用，起点是那个点号。
    EmptyCall(&'static str),
    /// `\.<名字>\(\s*<实参名>\s*\)`：只禁固定写法（`.test(upstreamPath)`）。
    CallWithArg(&'static str, &'static str),
}

struct Forbidden {
    ban: Ban,
    why: &'static str,
}

/// 字节透传纪律：出现即说明代理碰过字节或破坏了 `api::enc` 的编码。
/// 顺序即输出顺序——报错顺序变了会让人以为「上次报的那条消失了」。
const FORBIDDEN: &[Forbidden] = &[
    Forbidden {
        ban: Ban::Word("JSON.parse"),
        why: "读响应体（JSON.parse）——代理碰过字节",
    },
    Forbidden {
        ban: Ban::Word("JSON.stringify"),
        why: "重序列化（JSON.stringify）——代理改过字节",
    },
    Forbidden {
        ban: Ban::EmptyCall("json"),
        why: "读响应体（.json()）——代理碰过字节",
    },
    Forbidden {
        ban: Ban::EmptyCall("text"),
        why: "读响应体（.text()）——代理碰过字节",
    },
    Forbidden {
        ban: Ban::EmptyCall("arrayBuffer"),
        why: "读响应体（.arrayBuffer()）——代理碰过字节",
    },
    Forbidden {
        ban: Ban::Word("decodeURIComponent"),
        why: "解码路径——会破坏 api::enc 的 %2B/%2F/%3D",
    },
    Forbidden {
        ban: Ban::Word("decodeURI"),
        why: "解码路径——会破坏 api::enc 的 %2B/%2F/%3D",
    },
    Forbidden {
        ban: Ban::WordThen("caches."),
        why: "用了 Workers 缓存——实时语义要求每次都取最新",
    },
    Forbidden {
        ban: Ban::CallWithArg("test", "upstreamPath"),
        why: "白名单拿拼了 base 的 upstreamPath 去测——正则按不含 base 的端点字面量写，\
              带 base 的源（浙江）会永远 404（2026-12-09 本地实测抓到的真 bug，当时本门禁全绿）",
    },
];

/// 必须出现的两处（实时语义与字节一致性的机器可见证据）。
const REQUIRED: &[(&str, &str)] = &[
    (
        "identity",
        "缺 Accept-Encoding: identity——上游可能返回压缩字节，与存证的未压缩字节对不上",
    ),
    ("no-store", "缺 Cache-Control: no-store——实时语义要求不缓存"),
];

pub fn cli(argv: &[String]) -> u8 {
    let parsed = match crate::parse(argv, &["root"], &["selftest", "facts"]) {
        Ok(p) => p,
        Err(err) => {
            eprintln!(
                "{err}\n  assay-gates check-proxy-parity [--root <仓库根>] [--selftest] [--facts]"
            );
            return 2;
        }
    };
    if parsed.has("selftest") {
        return selftest();
    }
    let root = crate::flag_path(&parsed, "root")
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    // python 在进 check 之前先单独挡这一条：缺代理源码是「跑不动」，不是「判据红」。
    if !root.join(PROXY_REL).is_file() {
        eprintln!("找不到 {PROXY_REL}");
        return 2;
    }
    match check(&root) {
        Ok(errs) => {
            if parsed.has("facts") {
                facts(&root);
                return 0;
            }
            report(&errs)
        }
        Err(err) => {
            eprintln!("{err}");
            2
        }
    }
}

fn report(errs: &[String]) -> u8 {
    if errs.is_empty() {
        println!(
            "代理对账 OK：两个源的根地址 / Referer / User-Agent 逐字一致，白名单覆盖 5 个真实\
             端点且拒掉 10 个越权路径，字节透传纪律无违例"
        );
        return 0;
    }
    eprintln!("代理与 Rust 适配器不一致：");
    for e in errs {
        eprintln!("  ✗ {e}");
    }
    1
}

/// 判定清单：每条是一行报错原文，空表表示对账成立。
///
/// `Err` 只用于「本门禁读不懂这份源码」（文件不是 UTF-8、白名单里出现手写匹配器覆盖不到的
/// 正则构造）。那种情况一律退 2，不在判据里给绿——看不懂就说看不懂。
pub fn check(root: &Path) -> Result<Vec<String>, String> {
    let mut errs: Vec<String> = Vec::new();

    let mut missing: Vec<String> = Vec::new();
    for rel in [PROXY_REL, WRANGLER_REL, API_REL, HZ_REL] {
        if !root.join(rel).is_file() {
            missing.push(format!("缺文件 {rel}"));
        }
    }
    if !missing.is_empty() {
        return Ok(missing);
    }

    let js = read(root, PROXY_REL)?;
    let code = strip_js_comments(&js);
    let code = code.chars().collect::<Vec<char>>();
    let api = read(root, API_REL)?;
    let hz = read(root, HZ_REL)?;

    let zj = js_block(&code, "ZJ");
    let hzblk = js_block(&code, "HZ");

    // ── 1. 常量逐字一致 ────────────────────────────────────────────────
    let api_base = rust_const(&api, "BASE");
    let hz_base = rust_const(&hz, "BASE");
    let zj_origin = js_field(&zj, "origin");
    let zj_base = js_field(&zj, "base");
    let hz_origin = js_field(&hzblk, "origin");
    let hz_base2 = js_field(&hzblk, "base");

    if zj_origin.is_none() || zj_base.is_none() || api_base.is_none() {
        errs.push("取不到 ZJ 的 origin/base 或 api.rs 的 BASE".to_string());
    } else {
        let joined = format!(
            "{}{}",
            zj_origin.as_deref().unwrap_or_default(),
            zj_base.as_deref().unwrap_or_default()
        );
        if joined != api_base.as_deref().unwrap_or_default() {
            errs.push(format!(
                "ZJ 根地址漂移：JS {joined} ≠ api.rs BASE {}",
                api_base.as_deref().unwrap_or_default()
            ));
        }
    }

    if hz_base.is_none() || hz_origin.is_none() || hz_base2.is_none() {
        errs.push("取不到 HZ 的 origin/base 或 hzdata_source.rs 的 BASE".to_string());
    } else {
        let joined = format!(
            "{}{}",
            hz_origin.as_deref().unwrap_or_default(),
            hz_base2.as_deref().unwrap_or_default()
        );
        if joined != hz_base.as_deref().unwrap_or_default() {
            errs.push(format!(
                "HZ 根地址漂移：JS {joined} ≠ hzdata_source.rs BASE {}",
                hz_base.as_deref().unwrap_or_default()
            ));
        }
    }

    let api_ref = rust_referer(&api);
    let zj_ref = js_field(&zj, "referer");
    // `if api_ref and` —— python 那边空串也是假，不拿它去比（逐字复刻，不当成可修）。
    if api_ref.as_deref().is_some_and(|s| !s.is_empty()) && zj_ref.as_deref() != api_ref.as_deref()
    {
        errs.push(format!(
            "Referer 漂移：JS {} ≠ api.rs {}",
            py_repr(zj_ref.as_deref()),
            py_repr(api_ref.as_deref())
        ));
    }

    // 浏览器发不出 Referer / User-Agent，所以这两个必须由代理代设，且两边一致。
    let js_ua = const_string(&code, "UPSTREAM_UA");
    for (label, src) in [("api.rs", &api), ("hzdata_source.rs", &hz)] {
        if let Some(got) = rust_ua(src) {
            if got.is_empty() {
                continue;
            }
            if js_ua.as_deref() != Some(got.as_str()) {
                errs.push(format!(
                    "User-Agent 漂移：JS {} ≠ {label} {}",
                    py_repr(js_ua.as_deref()),
                    py_repr(Some(got.as_str()))
                ));
            }
        }
    }

    // ── 2. 路径白名单双向 ──────────────────────────────────────────────
    for (key, block) in [("zj", &zj), ("hz", &hzblk)] {
        let pats = js_paths(block);
        if pats.is_empty() {
            errs.push(format!("{key} 没解析出 paths 白名单"));
            continue;
        }
        // 连同 pattern 原文一起存：回溯超预算那条报错要点名是哪一条。
        let mut compiled: Vec<(String, Vec<Item>)> = Vec::with_capacity(pats.len());
        let mut bad: Option<String> = None;
        for p in &pats {
            match compile(p) {
                Ok(items) => compiled.push((p.clone(), items)),
                Err(PatErr::Invalid(msg)) => {
                    bad = Some(format!("{key} 的 paths 里有非法正则：{msg}"));
                    break;
                }
                Err(PatErr::Unsupported(what, at)) => {
                    return Err(format!(
                        "{key} 的 paths 里有本门禁看不懂的正则（{what}，位置 {at}）：\
                         `{p}`——请改写法或扩 `crates/gates/src/proxy.rs` 的匹配器，\
                         不要让它静默给出答案"
                    ));
                }
            }
        }
        if let Some(msg) = bad {
            errs.push(msg);
            continue;
        }
        for ep in endpoints_of(key) {
            let sample = ep.replace("{}", ID_SAMPLE);
            let mut hit = false;
            for (src, it) in &compiled {
                if is_match(src, it, &sample)? {
                    hit = true;
                    break;
                }
            }
            if !hit {
                errs.push(format!(
                    "{key} 白名单漏了 Rust 真实端点 {ep}（实时模式取不到）"
                ));
            }
        }
        for bad_path in rejects_of(key) {
            let mut hit = false;
            for (src, it) in &compiled {
                if is_match(src, it, bad_path)? {
                    hit = true;
                    break;
                }
            }
            if hit {
                errs.push(format!(
                    "{key} 白名单放过了不该放的路径 {bad_path}（开放转发风险）"
                ));
            }
        }
    }

    // ── 3. 字节透传纪律 ────────────────────────────────────────────────
    for f in FORBIDDEN {
        for at in ban_positions(&code, &f.ban) {
            let line = code[..at].iter().filter(|c| **c == '\n').count() + 1;
            errs.push(format!("{PROXY_REL}:{line} {}", f.why));
        }
    }
    let joined_code: String = code.iter().collect();
    for (token, why) in REQUIRED {
        if !joined_code.contains(token) {
            errs.push((*why).to_string());
        }
    }

    // ── 4. CORS 配置 ───────────────────────────────────────────────────
    let js_origins = js_list(&code, ORIGINS_KEY);
    let wrangler = read(root, WRANGLER_REL)?;
    let toml_origins = wrangler_origins(&wrangler);
    if js_origins.is_empty() {
        errs.push(format!("{PROXY_REL} 里取不到 {ORIGINS_KEY}"));
    }
    if toml_origins.is_empty() {
        errs.push("wrangler.toml 里取不到 ALLOWED_ORIGINS".to_string());
    }
    if !js_origins.is_empty() && !toml_origins.is_empty() && js_origins != toml_origins {
        errs.push(format!(
            "允许来源两处不一致：JS {} ≠ wrangler.toml {}\
             （改一处就够，另一处会静默失效）",
            py_list(&js_origins),
            py_list(&toml_origins)
        ));
    }

    // ── 5. JS 语法 ──────────────────────────────────────────────────
    // 正则字面量写坏、括号不配对，整份 Worker 就跑不起来。`node --check` 盖全部语法，
    // 本脚本的「非法正则」只盖得住正则这一类。没装 node 就跳过并说清楚——跳过不等于守住。
    match run_node_check(&root.join(PROXY_REL)) {
        NodeCheck::Absent => {
            eprintln!("  （没装 node：JS 语法检查跳过，这一项本轮没人守）");
        }
        NodeCheck::Failed(msg) => {
            errs.push(format!("{PROXY_REL} 语法错：{}", truncate_chars(&msg, 300)));
        }
        NodeCheck::Passed => {}
        NodeCheck::Unusable(err) => return Err(err),
    }

    Ok(errs)
}

fn endpoints_of(key: &str) -> &'static [&'static str] {
    RUST_ENDPOINTS
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, v)| *v)
        .unwrap_or_default()
}

fn rejects_of(key: &str) -> &'static [&'static str] {
    MUST_REJECT
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, v)| *v)
        .unwrap_or_default()
}

fn read(root: &Path, rel: &str) -> Result<String, String> {
    let path = root.join(rel);
    let bytes = std::fs::read(&path).map_err(|e| format!("读 {rel} 失败：{e}"))?;
    String::from_utf8(bytes).map_err(|_| format!("{rel} 不是 UTF-8，本门禁读不了"))
}

/// python 的 `str[:300]` 按**字符**切，Rust 的 `&s[..300]` 按字节切会 panic。
/// node 的报错会把源码那一行原样打出来，而本仓的注释满是中文，必须按字符截。
fn truncate_chars(text: &str, n: usize) -> String {
    text.chars().take(n).collect()
}

/// python 的 f-string `{x!r}`：`None` 打成 `None`，字符串带引号。
/// 报错里带引号是为了让「空串」和「取不到」在肉眼层面也分开。
fn py_repr(value: Option<&str>) -> String {
    match value {
        None => "None".to_string(),
        Some(s) => {
            let quote = if s.contains('\'') && !s.contains('"') {
                '"'
            } else {
                '\''
            };
            let mut out = String::new();
            out.push(quote);
            for c in s.chars() {
                match c {
                    '\\' => out.push_str("\\\\"),
                    '\n' => out.push_str("\\n"),
                    '\r' => out.push_str("\\r"),
                    '\t' => out.push_str("\\t"),
                    c if c == quote => {
                        out.push('\\');
                        out.push(c);
                    }
                    c => out.push(c),
                }
            }
            out.push(quote);
            out
        }
    }
}

/// python 的 list repr：`['a', 'b']`。允许来源不一致那条报错要把两侧原样打出来。
fn py_list(items: &[String]) -> String {
    let inner: Vec<String> = items.iter().map(|s| py_repr(Some(s.as_str()))).collect();
    format!("[{}]", inner.join(", "))
}

enum NodeCheck {
    Passed,
    Failed(String),
    Absent,
    Unusable(String),
}

/// 用 node 当 JS 语法器。`shutil.which("node")` 的等价物是「起得来就算有」：
/// 起不来且是 NotFound → 按没装处理（和 python 一样只提示跳过），其它失败原因退 2。
fn run_node_check(path: &Path) -> NodeCheck {
    let out = match Command::new("node")
        .args(["--check", &path.to_string_lossy()])
        .output()
    {
        Ok(out) => out,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return NodeCheck::Absent,
        Err(err) => return NodeCheck::Unusable(format!("跑 node --check 失败：{err}")),
    };
    if out.status.success() {
        return NodeCheck::Passed;
    }
    let raw = String::from_utf8_lossy(&out.stderr).to_string();
    // python 是 `(r.stderr or r.stdout).strip()`：`or` 看的是**未 trim** 的空串，
    // 纯空白stderr 依然走 stderr 那一支。先 trim 再判空会把这种情形换到 stdout。
    let raw = if raw.is_empty() {
        String::from_utf8_lossy(&out.stdout).to_string()
    } else {
        raw
    };
    NodeCheck::Failed(raw.trim().to_string())
}

/// 去掉 `//` 行注释与 `/* */` 块注释。**注释整段删掉，含其中的换行**，
/// 所以结果比原文短、行数也少——禁项的行号因此是剥离后的行号（模块头写了这件事）。
///
/// 字符串里的 `//` 不会被当注释：分支顺序是先判引号再……不，先判 `//`。真正挡住它的是
/// 「遇到引号就整段吃到闭合引号」这条：URL 里的 `https://` 在字符串内部，走到那个位置时
/// 进的是字符串分支，不是注释分支。反过来，注释里的 `'` 也不会开字符串。
///
/// 未闭合的块注释会把剩下的内容（连同换行）全部吃掉；未闭合的字符串则原样保留到结尾。
/// 两条都是 python 的既有行为，逐字复刻，不「顺手修好」。
pub(crate) fn strip_js_comments(text: &str) -> String {
    let src: Vec<char> = text.chars().collect();
    let mut out: Vec<char> = Vec::with_capacity(src.len());
    let mut i = 0usize;
    let n = src.len();
    while i < n {
        if starts_with(&src, i, "//") {
            // 跳到行首的换行（换行本身留给下一轮 append）。
            match (i..n).position(|k| src[k] == '\n').map(|k| k + i) {
                Some(j) => i = j,
                None => break,
            }
        } else if starts_with(&src, i, "/*") {
            match find_pair(&src, i + 2, '*', '/') {
                Some(j) => i = j + 2,
                None => break,
            }
        } else if src[i] == '"' || src[i] == '\'' || src[i] == '`' {
            let q = src[i];
            let mut j = i + 1;
            while j < n && src[j] != q {
                j += if src[j] == '\\' { 2 } else { 1 };
            }
            out.extend(src[i..n.min(j + 1)].iter().copied());
            i = j + 1;
        } else {
            out.push(src[i]);
            i += 1;
        }
    }
    out.into_iter().collect()
}

fn starts_with(code: &[char], at: usize, token: &str) -> bool {
    let t: Vec<char> = token.chars().collect();
    code.len() >= at + t.len() && code[at..at + t.len()] == t[..]
}

fn find_pair(code: &[char], from: usize, a: char, b: char) -> Option<usize> {
    let mut i = from;
    while i + 1 < code.len() {
        if code[i] == a && code[i + 1] == b {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// `\s+`：至少一个，返回之后的下标。
fn skip_ws1(code: &[char], mut i: usize) -> Option<usize> {
    let before = i;
    i = skip_ws(code, i);
    (i > before).then_some(i)
}

/// 在 `code[from..]` 里找 `NAME`，要求左侧是词边界。返回起点与终点。
///
/// `from` 是调用方的游标：`js_field` / `const_string` 这些都要「这次试不成就从下一个
/// 同名位置重来」（python 的 `re.search` 语义），起点不动就会原地打转。
fn find_word_from(code: &[char], from: usize, name: &str) -> Option<(usize, usize)> {
    let t: Vec<char> = name.chars().collect();
    let mut i = from;
    while i + t.len() <= code.len() {
        if code[i] == t[0] && code[i..i + t.len()] == t[..] && (i == 0 || !is_word(code[i - 1])) {
            return Some((i, i + t.len()));
        }
        i += 1;
    }
    None
}

/// 取 `const ZJ = { ... };` 这一个对象字面量的**内部**文本。
///
/// python 用的是 `\bconst\s+ZJ\s*=\s*\{(.*?)\n\};`：惰性匹配到第一个行首的 `};`，捕获组
/// 不含那个换行。取不到就给空串（于是后面的字段全取不到，报错落在「取不到 origin/base」）。
///
/// 一个候选不匹配时要从 `const` 之后继续找下一个，不能就此放弃——python 的 `re.search`
/// 会扫描全串，第一个 `const` 可能是 `const ROUTES`。
fn js_block(code: &[char], name: &str) -> Vec<char> {
    let mut from = 0usize;
    while let Some((_cs, ce)) = find_word_from(code, from, "const") {
        from = ce;
        let Some(after_ws) = skip_ws1(code, ce) else {
            continue;
        };
        // `name` 前面已经有 `\s+` 兜住左边界；右边界靠紧随其后的 `\s*=` 保证——
        // `const ZJX = {` 匹配到这里时下一个字符是 `X`，`match_token("=")` 必然失败。
        let Some((_ms, ne)) = match_at(code, after_ws, name) else {
            continue;
        };
        let Some(after_eq) = match_token(code, skip_ws(code, ne), "=") else {
            continue;
        };
        let Some(after_brace) = match_token(code, skip_ws(code, after_eq), "{") else {
            continue;
        };
        return match find_line_end_at(code, after_brace) {
            Some(end) => code[after_brace..end].to_vec(),
            None => Vec::new(),
        };
    }
    Vec::new()
}

/// 在 `at` 处要求出现 `name`，返回起点与之后的下标。
fn match_at(code: &[char], at: usize, name: &str) -> Option<(usize, usize)> {
    if starts_with(code, at, name) {
        Some((at, at + name.chars().count()))
    } else {
        None
    }
}

/// 从 `from` 起找第一个**位于行首**的 `};`，返回它前面那个换行的下标（= 捕获组的末尾）。
fn find_line_end_at(code: &[char], from: usize) -> Option<usize> {
    let mut i = from;
    while i < code.len() {
        if code[i] == '\n' && code.get(i + 1) == Some(&'}') && code.get(i + 2) == Some(&';') {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// `\b<key>:\s*"([^"]*)"`：对象块里的一个字符串字段。
///
/// 找不到闭合引号时**继续找下一个同名键**，而不是直接判「取不到」——python 的
/// `re.search` 是这个语义（整次尝试失败后从下一个位置重来）。
fn js_field(block: &[char], key: &str) -> Option<String> {
    let mut from = 0usize;
    while let Some((_s, ke)) = find_word_from(block, from, key) {
        from = ke;
        let Some(colon) = match_token(block, ke, ":") else {
            continue;
        };
        let Some(quote) = match_token(block, skip_ws(block, colon), "\"") else {
            continue;
        };
        let mut j = quote;
        while j < block.len() && block[j] != '"' {
            j += 1;
        }
        if j < block.len() {
            return Some(block[quote..j].iter().collect());
        }
    }
    None
}

/// `\bconst\s+<name>\s*=\s*"([^"]*)"`。
fn const_string(code: &[char], name: &str) -> Option<String> {
    let mut from = 0usize;
    while let Some((_s, ce)) = find_word_from(code, from, "const") {
        from = ce;
        let Some(after_ws) = skip_ws1(code, ce) else {
            continue;
        };
        let Some((_ms, ne)) = match_at(code, after_ws, name) else {
            continue;
        };
        let Some(after_eq) = match_token(code, skip_ws(code, ne), "=") else {
            continue;
        };
        let Some(quote) = match_token(code, skip_ws(code, after_eq), "\"") else {
            continue;
        };
        let mut j = quote;
        while j < code.len() && code[j] != '"' {
            j += 1;
        }
        if j < code.len() {
            return Some(code[quote..j].iter().collect());
        }
    }
    None
}

/// `\bconst\s+<name>\s*=\s*\[(.*?)\];` 里的 `"..."` 列表。取不到给空表。
fn js_list(code: &[char], name: &str) -> Vec<String> {
    let mut from = 0usize;
    while let Some((_s, ce)) = find_word_from(code, from, "const") {
        from = ce;
        let Some(after_ws) = skip_ws1(code, ce) else {
            continue;
        };
        let Some((_ms, ne)) = match_at(code, after_ws, name) else {
            continue;
        };
        let Some(after_eq) = match_token(code, skip_ws(code, ne), "=") else {
            continue;
        };
        let Some(open) = match_token(code, skip_ws(code, after_eq), "[") else {
            continue;
        };
        // 惰性到第一个紧跟 `;` 的 `]`（python 的 `\];` 之间不许有空白）。
        let Some(close) = find_next(code, open, ']').filter(|&k| code.get(k + 1) == Some(&';'))
        else {
            continue;
        };
        return quoted_strings(&code[open..close]);
    }
    Vec::new()
}

fn find_next(code: &[char], from: usize, c: char) -> Option<usize> {
    (from..code.len()).find(|&i| code[i] == c)
}

/// `"([^"]*)"` 的全部命中。
fn quoted_strings(src: &[char]) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < src.len() {
        if src[i] == '"' {
            if let Some(end) = find_next(src, i + 1, '"') {
                out.push(src[i + 1..end].iter().collect());
                i = end + 1;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// `\bpaths:\s*\[(.*?)\]\s*,` 里的正则字面量源码（去掉两侧的 `/`）。
///
/// 字面量的切法照抄 python 的 `/(?:\\.|[^/\\\n])+/`：**类里的 `/` 也算终止符**。按 JS 语法
/// `[^/]` 是合法的（字符类内的斜杠不终止字面量，实测 `node --check` 退 0），所以这条切法
/// 对写得不加转义的白名单会切坏——切坏的结果是「非法正则」报错，不是放过，所以门禁仍然是
/// 红的。真实树上五条都写了 `\/`，切得对。这是 python 侧的既有口径，逐字搬，不顺手改。
fn js_paths(block: &[char]) -> Vec<String> {
    let Some((_s, pe)) = find_word_from(block, 0, "paths") else {
        return Vec::new();
    };
    let Some(bracket) = match_token(block, pe, ":") else {
        return Vec::new();
    };
    let Some(open) = match_token(block, skip_ws(block, bracket), "[") else {
        return Vec::new();
    };
    // 惰性到第一个「`]` 后跟任意空白再跟 `,`」。
    let mut close = None;
    let mut i = open;
    while i < block.len() {
        if block[i] == ']' {
            let after = skip_ws(block, i + 1);
            if block.get(after) == Some(&',') {
                close = Some(i);
                break;
            }
        }
        i += 1;
    }
    let Some(close) = close else {
        return Vec::new();
    };
    regex_literals(&block[open..close])
}

/// 从 `src` 里按 `/(?:\\.|[^/\\\n])+/` 取出全部字面量的内部串。
fn regex_literals(src: &[char]) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < src.len() {
        if src[i] != '/' {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        let mut filled = false;
        loop {
            if j >= src.len() {
                break;
            }
            if src[j] == '\\' {
                // `\\.` 的 `.` 不吃换行。
                if j + 1 < src.len() && src[j + 1] != '\n' {
                    j += 2;
                    filled = true;
                    continue;
                }
                break;
            }
            if src[j] == '/' || src[j] == '\n' {
                break;
            }
            j += 1;
            filled = true;
        }
        if filled && src.get(j) == Some(&'/') {
            out.push(src[i + 1..j].iter().collect());
            i = j + 1;
        } else {
            i += 1;
        }
    }
    out
}

/// `^\s*ALLOWED_ORIGINS\s*=\s*"([^"]*)"`（python 的 `re.M`），再按逗号切开去空。
fn wrangler_origins(text: &str) -> Vec<String> {
    let code: Vec<char> = text.chars().collect();
    let mut i = 0usize;
    while i < code.len() {
        let line_start = i == 0 || code[i - 1] == '\n';
        if line_start {
            if let Some(value) = match_allowed(&code, i) {
                return value
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect();
            }
        }
        i += 1;
    }
    Vec::new()
}

fn match_allowed(code: &[char], at: usize) -> Option<String> {
    let mut i = skip_ws(code, at);
    i = match_token(code, i, "ALLOWED_ORIGINS")?;
    i = match_token(code, skip_ws(code, i), "=")?;
    i = match_token(code, skip_ws(code, i), "\"")?;
    let end = find_next(code, i, '"')?;
    Some(code[i..end].iter().collect())
}

/// `\bconst\s+<name>\s*:\s*&str\s*=\s*"([^"]*)"`。
fn rust_const(text: &str, name: &str) -> Option<String> {
    let code: Vec<char> = text.chars().collect();
    let mut from = 0usize;
    while let Some((_s, ce)) = find_word_from(&code, from, "const") {
        from = ce;
        let Some(after_ws) = skip_ws1(&code, ce) else {
            continue;
        };
        let Some((_ms, ne)) = match_at(&code, after_ws, name) else {
            continue;
        };
        let Some(colon) = match_token(&code, skip_ws(&code, ne), ":") else {
            continue;
        };
        let Some(ty) = match_token(&code, skip_ws(&code, colon), "&str") else {
            continue;
        };
        let Some(after_eq) = match_token(&code, skip_ws(&code, ty), "=") else {
            continue;
        };
        let Some(quote) = match_token(&code, skip_ws(&code, after_eq), "\"") else {
            continue;
        };
        if let Some(end) = find_next(&code, quote, '"') {
            return Some(code[quote..end].iter().collect());
        }
    }
    None
}

/// `\.user_agent\("([^"]*)"\)` 的首个命中。尾部那个 `)` 是判据的一部分：
/// 只到引号就收会把 `// .user_agent("没写完` 这种残句也算成命中。
fn rust_ua(text: &str) -> Option<String> {
    quoted_after(text, ".user_agent(\"", ')')
}

/// `\.set\("Referer",\s*"([^"]*)"` 的首个命中（逗号后允许空白，不允许别的）。
fn rust_referer(text: &str) -> Option<String> {
    let code: Vec<char> = text.chars().collect();
    let mut i = 0usize;
    while i < code.len() {
        if starts_with(&code, i, r#".set("Referer","#) {
            let quote = i + r#".set("Referer","#.chars().count();
            let quote = skip_ws(&code, quote);
            if code.get(quote) == Some(&'"') {
                if let Some(end) = find_next(&code, quote + 1, '"') {
                    return Some(code[quote + 1..end].iter().collect());
                }
            }
        }
        i += 1;
    }
    None
}

/// 在 `code` 里找 `prefix` 之后的第一段双引号内容，要求紧跟 `close`。
fn quoted_after(text: &str, prefix: &str, close: char) -> Option<String> {
    let code: Vec<char> = text.chars().collect();
    let p: Vec<char> = prefix.chars().collect();
    let mut i = 0usize;
    while i + p.len() <= code.len() {
        if code[i..i + p.len()] == p[..] {
            let start = i + p.len();
            if let Some(end) = find_next(&code, start, '"') {
                if code.get(end + 1) == Some(&close) {
                    return Some(code[start..end].iter().collect());
                }
            }
        }
        i += 1;
    }
    None
}

/// 禁项在剥离后源码里的全部命中起点（python `re.finditer` 的 `m.start()`）。
fn ban_positions(code: &[char], ban: &Ban) -> Vec<usize> {
    match ban {
        Ban::Word(lit) => word_positions(code, lit, true),
        Ban::WordThen(lit) => word_positions(code, lit, false),
        Ban::EmptyCall(name) => {
            let mut out = Vec::new();
            let mut i = 0usize;
            while i < code.len() {
                if code[i] == '.' {
                    if let Some(dot) = match_token(code, i, &format!(".{name}")) {
                        let after = skip_ws(code, dot);
                        if code.get(after) == Some(&'(') {
                            let after = skip_ws(code, after + 1);
                            if code.get(after) == Some(&')') {
                                out.push(i);
                            }
                        }
                    }
                }
                i += 1;
            }
            out
        }
        Ban::CallWithArg(name, arg) => {
            let mut out = Vec::new();
            let mut i = 0usize;
            while i < code.len() {
                if code[i] == '.' {
                    let head = format!(".{name}(");
                    if let Some(dot) = match_token(code, i, &head) {
                        let after = skip_ws(code, dot);
                        if starts_with(code, after, arg) {
                            let after = after + arg.chars().count();
                            let after = skip_ws(code, after);
                            if code.get(after) == Some(&')') {
                                out.push(i);
                            }
                        }
                    }
                }
                i += 1;
            }
            out
        }
    }
}

/// 找字面量的出现位置。`lit` 内含 `.` 时按字面匹配（python 那边写的是 `\.`）。
fn word_positions(code: &[char], lit: &str, trailing_boundary: bool) -> Vec<usize> {
    let t: Vec<char> = lit.chars().collect();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i + t.len() <= code.len() {
        let left_ok = i == 0 || !is_word(code[i - 1]);
        if left_ok && code[i..i + t.len()] == t[..] {
            let after = i + t.len();
            let right_ok = !trailing_boundary || code.get(after).is_none_or(|c| !is_word(*c));
            if right_ok {
                out.push(i);
            }
        }
        i += 1;
    }
    out
}

// ── 手写的小正则 ─────────────────────────────────────────────────────────
//
// 只需要覆盖白名单实际用到的那一类：`^`、`$`、字面量、`\/`、`.`、`[^X]`、`+`、`*`、`?`。
// 类外的写法一律 `Unsupported` → 退 2，让「门禁读不懂」和「判据绿」是两个答案。

#[derive(Clone, Debug, PartialEq, Eq)]
enum Atom {
    /// `^`：只在串首成立（python 的 `re.match` 本来也锚在串首）。
    Start,
    /// `$`：串尾，或紧接唯一一个换行。
    End,
    /// `.`：除换行的任意字符。
    Any,
    Ch(char),
    Class {
        negated: bool,
        items: Vec<ClassItem>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ClassItem {
    Single(char),
    Range(char, char),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rep {
    Once,
    Star,
    Plus,
    Opt,
}

#[derive(Clone, Debug)]
struct Item {
    atom: Atom,
    rep: Rep,
}

#[derive(Debug)]
enum PatErr {
    /// 这份 pattern 本身就是错的（python 的 `re.error` 等价物）→ 判据红。
    Invalid(String),
    /// python 能编译、本匹配器不覆盖的构造 → 退 2，逼人来扩匹配器。
    Unsupported(&'static str, usize),
}

/// 回溯步数上限。真实五条远用不到；它只挡一种情况：有人写出 `(a*)*b` 这类指数型
/// pattern，让门禁在 CI 里挂死。挂死和给绿一样坏，所以宁可报错退出。
const STEP_BUDGET: usize = 200_000;

/// 把 pattern 源码编成一条 item 序列。
///
/// 量词总是在 atom 之后一起吃掉，所以循环顶部看到的 `*` `+` `?` 只能是「前面没东西可重复」
/// （`*abc`、`a**`），python 报的就是 `nothing to repeat at position N`。
fn compile(src: &str) -> Result<Vec<Item>, PatErr> {
    let code: Vec<char> = src.chars().collect();
    let mut items: Vec<Item> = Vec::new();
    let mut i = 0usize;
    while i < code.len() {
        if matches!(code[i], '*' | '+' | '?') {
            return Err(PatErr::Invalid(format!(
                "nothing to repeat at position {i}"
            )));
        }
        let atom = match code[i] {
            '^' => {
                i += 1;
                Atom::Start
            }
            '$' => {
                i += 1;
                Atom::End
            }
            '.' => {
                i += 1;
                Atom::Any
            }
            '[' => parse_class(&code, &mut i)?,
            '(' | ')' | '|' | '{' | '}' => {
                return Err(PatErr::Unsupported(
                    "分组 / 选择 / 计数量词不在小匹配器里",
                    i,
                ));
            }
            '\\' => {
                let Some(next) = code.get(i + 1).copied() else {
                    return Err(PatErr::Invalid(format!(
                        "bad escape (end of pattern) at position {i}"
                    )));
                };
                match escape_char(next) {
                    Some(c) => {
                        i += 2;
                        Atom::Ch(c)
                    }
                    None => {
                        return Err(PatErr::Unsupported(
                            "\\d \\w \\s 这类字符类缩写不在小匹配器里",
                            i,
                        ));
                    }
                }
            }
            c => {
                i += 1;
                Atom::Ch(c)
            }
        };
        // 量词紧跟 atom；锚点带量词（`^*`）python 也是「nothing to repeat」。
        let mut rep = Rep::Once;
        if let Some(&q @ ('*' | '+' | '?')) = code.get(i) {
            if matches!(atom, Atom::Start | Atom::End) {
                return Err(PatErr::Invalid(format!(
                    "nothing to repeat at position {i}"
                )));
            }
            i += 1;
            // 惰性标记 `*?` / `+?` / `??`：布尔判定与贪婪性无关（能不能匹配上不变），
            // 所以吃掉它、不另开一档，但也不装作没见过。
            if code.get(i) == Some(&'?') {
                i += 1;
            }
            rep = match q {
                '*' => Rep::Star,
                '+' => Rep::Plus,
                _ => Rep::Opt,
            };
        }
        items.push(Item { atom, rep });
    }
    Ok(items)
}

/// `\X` 的解释。`None` = 缩写类（`\d` `\w` `\s` `\b` ……本匹配器不懂）。非字母后的反斜杠
/// 按字面处理（`\/` → `/`），和 python 一致：python 只对字母类缩写有语义。
fn escape_char(next: char) -> Option<char> {
    match next {
        'n' => Some('\n'),
        'r' => Some('\r'),
        't' => Some('\t'),
        'f' => Some('\u{000c}'),
        'v' => Some('\u{000b}'),
        '0' => Some('\0'),
        c if c.is_alphanumeric() || c == '_' => None,
        c => Some(c),
    }
}

/// 解析 `[...]`，`i` 进来时指向 `[`，出去时指向 `]` 之后。
///
/// 未闭合的尾巴对齐 python：报的是那个没闭合的 `[` 的下标（嵌套时也报最外层，
/// `a[b[c` → position 1）。
fn parse_class(code: &[char], i: &mut usize) -> Result<Atom, PatErr> {
    let start = *i;
    let mut j = *i + 1;
    let negated = code.get(j) == Some(&'^');
    if negated {
        j += 1;
    }
    let mut items: Vec<ClassItem> = Vec::new();
    // 类内首位的 `]` 按字面算（python 与 JS 同）。
    if code.get(j) == Some(&']') {
        items.push(ClassItem::Single(']'));
        j += 1;
    }
    loop {
        let Some(c) = code.get(j).copied() else {
            return Err(PatErr::Invalid(format!(
                "unterminated character set at position {start}"
            )));
        };
        if c == ']' {
            j += 1;
            break;
        }
        let Some(lo) = class_char(code, &mut j)? else {
            return Err(PatErr::Unsupported(
                "\\d \\w \\s 这类字符类缩写不在小匹配器里",
                j,
            ));
        };
        // `a-z`；`-` 处在类尾（后面就是 `]` 或串尾）时按字面算。
        let is_range = code.get(j) == Some(&'-')
            && code.get(j + 1).is_some_and(|&c| c != ']')
            && code.get(j + 1).is_some();
        if is_range {
            j += 1;
            // `a-\d` 这种缩写端同样「看不懂」；写成 `.ok_or(lo)?` 那种类型对齐的 hack
            // 会把「读不懂」悄悄变成一个范围端点。
            let hi = match class_char(code, &mut j)? {
                Some(c) => c,
                None => {
                    return Err(PatErr::Unsupported(
                        "字符类端点用了 \\d \\w \\s 这类缩写，不在小匹配器里",
                        j,
                    ));
                }
            };
            items.push(ClassItem::Range(lo, hi));
        } else {
            items.push(ClassItem::Single(lo));
        }
    }
    *i = j;
    Ok(Atom::Class { negated, items })
}

/// 类里的一个字符。`Ok(None)` = `\d` 这类缩写；`Err(Unsupported)` 同上但已定位置；
/// 吃到串尾交给调用方报「unterminated character set」。
fn class_char(code: &[char], j: &mut usize) -> Result<Option<char>, PatErr> {
    let c = *code
        .get(*j)
        .ok_or_else(|| PatErr::Invalid("unterminated character set".to_string()))?;
    if c != '\\' {
        *j += 1;
        return Ok(Some(c));
    }
    let next = *code
        .get(*j + 1)
        .ok_or_else(|| PatErr::Invalid("unterminated character set".to_string()))?;
    *j += 2;
    Ok(escape_char(next))
}

fn atom_matches(atom: &Atom, c: char) -> bool {
    match atom {
        Atom::Ch(want) => *want == c,
        Atom::Any => c != '\n',
        Atom::Class { negated, items } => {
            let inside = items.iter().any(|it| match it {
                ClassItem::Single(ch) => *ch == c,
                ClassItem::Range(a, b) => *a <= c && c <= *b,
            });
            inside != *negated
        }
        // 锚点不走这条路径。
        Atom::Start | Atom::End => false,
    }
}

/// python `re.match(pat, text)`：必须从串首开始，但不必吃满整串。
///
/// `Err` 只有一种来源：回溯超预算。它必须一路传到退出码，不能被当成「不匹配」——
/// 当成不匹配就会报「白名单漏了端点」，把一个看不懂说成一个结论。
fn is_match(pat: &str, items: &[Item], text: &str) -> Result<bool, String> {
    let code: Vec<char> = text.chars().collect();
    let mut st = State {
        steps: 0usize,
        exhausted: false,
    };
    let hit = walk(items, 0, &code, 0, &mut st);
    if st.exhausted {
        return Err(format!(
            "白名单正则 `{pat}` 回溯超过 {STEP_BUDGET} 步，本门禁不敢给答案"
        ));
    }
    Ok(hit)
}

struct State {
    steps: usize,
    exhausted: bool,
}

fn walk(items: &[Item], i: usize, text: &[char], t: usize, st: &mut State) -> bool {
    st.steps += 1;
    if st.steps > STEP_BUDGET {
        st.exhausted = true;
        return false;
    }
    if i == items.len() {
        return true;
    }
    let it = &items[i];
    match it.atom {
        Atom::Start => t == 0 && walk(items, i + 1, text, t, st),
        Atom::End => {
            let at_end = t == text.len() || (t + 1 == text.len() && text[t] == '\n');
            at_end && walk(items, i + 1, text, t, st)
        }
        Atom::Any | Atom::Ch(_) | Atom::Class { .. } => match it.rep {
            Rep::Once => {
                text.get(t).is_some_and(|c| atom_matches(&it.atom, *c))
                    && walk(items, i + 1, text, t + 1, st)
            }
            Rep::Opt => {
                // 先试「吃一个」（贪婪），再试「不吃」。
                (text.get(t).is_some_and(|c| atom_matches(&it.atom, *c))
                    && walk(items, i + 1, text, t + 1, st))
                    || walk(items, i + 1, text, t, st)
            }
            Rep::Plus | Rep::Star => {
                let mut far = t;
                while text.get(far).is_some_and(|c| atom_matches(&it.atom, *c)) {
                    far += 1;
                }
                // 先试吃满再逐个回退；`*` 允许退到 0 次，`+` 至少一次。
                let low = if it.rep == Rep::Star { t } else { t + 1 };
                (low..=far).rev().any(|k| walk(items, i + 1, text, k, st))
            }
        },
    }
}

/// `--facts`：把「喂给判据的中间量」逐行打出来。
///
/// 真实树上这道门禁是零命中的，只看退出码等于什么都没比。这张表把剥离结果、两处提取到的
/// 字段、每条白名单的切法、五个端点与十个越权路径的逐条判定、九个禁项的命中行号全部摊开，
/// 迁移期的对账（`.workbuddy/proxy-compare.py`）拿它和 python 侧同一份表逐字比。
fn facts(root: &Path) {
    let Ok(Some(rows)) = facts_rows(root) else {
        return;
    };
    for row in rows {
        println!("{row}");
    }
}

fn facts_rows(root: &Path) -> Result<Option<Vec<String>>, String> {
    if !root.join(PROXY_REL).is_file() {
        return Ok(None);
    }
    let js = read(root, PROXY_REL)?;
    let stripped = strip_js_comments(&js);
    let code: Vec<char> = stripped.chars().collect();
    let orig: Vec<char> = js.chars().collect();
    let nl = |v: &[char]| v.iter().filter(|c| **c == '\n').count();
    let mut out: Vec<String> = Vec::new();
    out.push(format!(
        "STRIP\t{}\t{}\t{}\t{}",
        code.len(),
        nl(&code),
        nl(&orig),
        crate::strip::sha16(&stripped)
    ));

    let api = read(root, API_REL)?;
    let hz = read(root, HZ_REL)?;
    out.push(format!("RUST\tapi\tBASE\t{}", opt(api_base(&api))));
    out.push(format!("RUST\tapi\tREFERER\t{}", opt(rust_referer(&api))));
    out.push(format!("RUST\tapi\tUA\t{}", opt(rust_ua(&api))));
    out.push(format!("RUST\thz\tBASE\t{}", opt(rust_const(&hz, "BASE"))));
    out.push(format!("RUST\thz\tUA\t{}", opt(rust_ua(&hz))));

    let zj = js_block(&code, "ZJ");
    let hzblk = js_block(&code, "HZ");
    out.push(format!(
        "JS\tUA\t{}",
        opt(const_string(&code, "UPSTREAM_UA"))
    ));
    for (key, block) in [("zj", &zj), ("hz", &hzblk)] {
        out.push(format!(
            "BLOCK\t{key}\t{}",
            crate::strip::sha16(&block_text(block))
        ));
        for field in ["origin", "base", "referer"] {
            out.push(format!(
                "FIELD\t{key}\t{field}\t{}",
                opt(js_field(block, field))
            ));
        }
        let pats = js_paths(block);
        if pats.is_empty() {
            out.push(format!("PATHS\t{key}\t<none>"));
        }
        let mut bad: Option<String> = None;
        let mut compiled: Vec<(String, Vec<Item>)> = Vec::new();
        for (n, p) in pats.iter().enumerate() {
            match compile(p) {
                Ok(items) => {
                    out.push(format!("PATH\t{key}\t{n}\t{p}"));
                    compiled.push((p.clone(), items));
                }
                Err(PatErr::Invalid(msg)) => {
                    bad = Some(msg);
                    break;
                }
                Err(PatErr::Unsupported(what, at)) => {
                    out.push(format!("PATHUNSUPPORTED\t{key}\t{at}\t{what}"));
                    return Ok(Some(out));
                }
            }
        }
        if let Some(msg) = bad {
            out.push(format!("PATHERR\t{key}\t{msg}"));
            continue;
        }
        for (kind, list) in [("EP", endpoints_of(key)), ("REJ", rejects_of(key))] {
            for probe in list {
                let sample = probe.replace("{}", ID_SAMPLE);
                let mut hit = false;
                for (p, it) in &compiled {
                    if is_match(p, it, &sample)? {
                        hit = true;
                        break;
                    }
                }
                out.push(format!("MATCH\t{key}\t{kind}\t{probe}\t{}", u8::from(hit)));
            }
        }
    }

    for (n, f) in FORBIDDEN.iter().enumerate() {
        let lines: Vec<String> = ban_positions(&code, &f.ban)
            .iter()
            .map(|&at| (code[..at].iter().filter(|c| **c == '\n').count() + 1).to_string())
            .collect();
        out.push(format!("FORBID\t{n}\t{}", lines.join(",")));
    }
    let joined: String = code.iter().collect();
    for (token, _) in REQUIRED {
        out.push(format!(
            "REQUIRE\t{token}\t{}",
            u8::from(joined.contains(token))
        ));
    }

    out.push(format!(
        "ORIGINS\tjs\t{}",
        if js_list(&code, ORIGINS_KEY).is_empty() {
            "<none>".to_string()
        } else {
            js_list(&code, ORIGINS_KEY).join("|")
        }
    ));
    let wrangler = read(root, WRANGLER_REL)?;
    out.push(format!(
        "ORIGINS\ttoml\t{}",
        if wrangler_origins(&wrangler).is_empty() {
            "<none>".to_string()
        } else {
            wrangler_origins(&wrangler).join("|")
        }
    ));
    match run_node_check(&root.join(PROXY_REL)) {
        NodeCheck::Passed => out.push("NODE\tok".to_string()),
        NodeCheck::Absent => out.push("NODE\tabsent".to_string()),
        NodeCheck::Failed(msg) => {
            out.push(format!("NODE\tfail\t{}", truncate_chars(msg.trim(), 300)))
        }
        NodeCheck::Unusable(err) => out.push(format!("NODE\tunusable\t{err}")),
    }
    Ok(Some(out))
}

fn api_base(api: &str) -> Option<String> {
    rust_const(api, "BASE")
}

fn block_text(block: &[char]) -> String {
    block.iter().collect()
}

fn opt(value: Option<String>) -> String {
    match value {
        None => "<none>".to_string(),
        Some(v) if v.is_empty() => "<empty>".to_string(),
        Some(v) => v,
    }
}

/// 门禁自己也要能被判死：造坏样本必须抓得住，干净样本必须放过。
///
/// 样本树直接建在真实仓库的源码之上（读 `api.rs` / `hzdata_source.rs` 当底本），
/// 所以「代理与适配器一致」这件事在自测里也是被同一份判据看着的。
fn selftest() -> u8 {
    let root = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let read = |rel: &str| -> Result<String, String> {
        std::fs::read_to_string(root.join(rel)).map_err(|e| format!("读 {rel} 失败：{e}"))
    };
    // 四个文件逐个报第一个读不到的：python 那边是 `read_text()` 抛异常直接退，
    // 这里退 2 并把原因写清（模块头的「跑不动 ≠ 判据红」）。
    let (api_src, hz_src, good_js, good_toml) = match (
        read(API_REL),
        read(HZ_REL),
        read(PROXY_REL),
        read(WRANGLER_REL),
    ) {
        (Ok(api), Ok(hz), Ok(js), Ok(toml)) => (api, hz, js, toml),
        (a, h, j, t) => {
            for err in [a.err(), h.err(), j.err(), t.err()].into_iter().flatten() {
                eprintln!("自测读不到仓库源码，先确认在仓库根跑：{err}");
            }
            return 2;
        }
    };

    let mut fails: Vec<String> = Vec::new();
    let expect = |js: &str, toml: &str, want: &str, fails: &mut Vec<String>| {
        let tree = Tree::new(&api_src, &hz_src, js, toml);
        let got = check(tree.root()).unwrap_or_default();
        if !got.iter().any(|e| e.contains(want)) {
            fails.push(format!("没抓到「{want}」，实际：{}", py_list(&head3(&got))));
        }
    };
    let expect_clean = |js: String, toml: &str, label: &str, fails: &mut Vec<String>| {
        let tree = Tree::new(&api_src, &hz_src, &js, toml);
        let got = check(tree.root()).unwrap_or_default();
        if !got.is_empty() {
            fails.push(format!("{label}：{}", py_list(&head3(&got))));
        }
    };

    // 0. 干净样本必须放过
    expect_clean(good_js.clone(), &good_toml, "干净样本被误判", &mut fails);

    // 1. Referer 漂移
    let case1 = good_js.replace(
        r#"referer: "https://data.zjzwfw.gov.cn/dopServer/""#,
        r#"referer: "https://example.test/""#,
    );
    expect(&case1, &good_toml, "Referer 漂移", &mut fails);

    // 2. User-Agent 漂移
    let case2 = good_js.replace(
        r#"const UPSTREAM_UA = "Mozilla/5.0 assay/0.2""#,
        r#"const UPSTREAM_UA = "Cloudflare-Workers""#,
    );
    expect(&case2, &good_toml, "User-Agent 漂移", &mut fails);

    // 3. 根地址漂移
    let case3 = good_js.replace(r#"base: "/dopServer""#, r#"base: "/dopServerV2""#);
    expect(&case3, &good_toml, "根地址漂移", &mut fails);

    // 4. 白名单漏端点
    let case4 = good_js.replace(r"/^\/dataCatalog\/catalogDetail\/[^\/]+$/,", "");
    expect(&case4, &good_toml, "漏了 Rust 真实端点", &mut fails);

    // 5. 白名单放行不该放的（hz 的 paths 是单行写的，不能带行首缩进做锚）
    let case5 = good_js.replace(r"/^\/api\/tables\/[^\/]+$/", r"/^\/api\/.*$/");
    expect(&case5, &good_toml, "放过了不该放的路径", &mut fails);

    // 6. 代理读响应体
    let case6 = good_js.replace("upstream.body", "await upstream.json()");
    expect(&case6, &good_toml, "读响应体", &mut fails);

    // 7. 代理解码路径
    let case7 = good_js.replace(
        "const url = new URL(request.url);",
        "const url = new URL(decodeURIComponent(request.url));",
    );
    expect(&case7, &good_toml, "解码路径", &mut fails);

    // 8. 缓存
    let case8 = good_js.replace(
        r#"out.set("Cache-Control", "no-store, no-cache, must-revalidate");"#,
        "await caches.default.put(request, upstream);",
    );
    expect(&case8, &good_toml, "缓存", &mut fails);

    // 9. 缺 Accept-Encoding: identity
    let case9 = good_js.replace(r#"h.set("Accept-Encoding", "identity");"#, "");
    expect(&case9, &good_toml, "identity", &mut fails);

    // 10. CORS 两处不一致
    let case10 = good_toml.replace("https://qiaopengjun5162.github.io", "https://evil.test");
    expect(&good_js, &case10, "允许来源两处不一致", &mut fails);

    // 11. 注释里的禁词不许误报（真实源码满是「不解析 JSON」这类句子）
    expect_clean(
        format!("{good_js}\n// JSON.parse 与 decodeURIComponent 只是注释\n"),
        &good_toml,
        "注释里的禁词被误报",
        &mut fails,
    );

    // 12. 正则字面量里的 `/` 未转义（本轮真踩过）。关键字用「非法正则」而不是「语法错」：
    //     前者不依赖 node，CI 里没装 node 也抓得到。
    let case12 = good_js.replacen(r"[^\/]+$/", r"[^/]+$/", 1);
    expect(&case12, &good_toml, "非法正则", &mut fails);

    // 13. 白名单拿拼了 base 的路径去测。2026-12-09 的真 bug：浙江三个端点永远 404，
    //     而本门禁当时全绿——它对账的是正则字面量与端点列表，验不到「拼上 base 之后
    //     还能不能匹配」。只禁 `.test(upstreamPath)` 这一种写法：写得更绕（先赋给
    //     别的变量再测）这条抓不到，那种只能靠 `just proxy-check` 的运行时实测。
    let case13 = good_js.replace("re.test(rest)", "re.test(upstreamPath)");
    expect(&case13, &good_toml, "拼了 base", &mut fails);

    if !fails.is_empty() {
        eprintln!("check-proxy-parity 自测失败：");
        for f in &fails {
            eprintln!("  ✗ {f}");
        }
        return 1;
    }
    println!("check-proxy-parity 自测通过：14 组样本（1 干净 + 12 破坏 + 1 注释不误报）");
    0
}

fn head3(items: &[String]) -> Vec<String> {
    items.iter().take(3).cloned().collect()
}

/// 一棵最小可判定的样本树：四个文件，路径布局和真仓库一致。
struct Tree {
    td: crate::TempDir,
}

impl Tree {
    fn new(api: &str, hz: &str, js: &str, toml: &str) -> Self {
        let td = crate::TempDir::new("proxy");
        td.write(API_REL, api);
        td.write(HZ_REL, hz);
        td.write(PROXY_REL, js);
        td.write(WRANGLER_REL, toml);
        Self { td }
    }

    fn root(&self) -> &Path {
        &self.td.path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(text: &str) -> Vec<char> {
        text.chars().collect()
    }

    /// 剥离的四条行为，每条都直接决定报错里的行号与命中位置。
    #[test]
    fn strip_js_comments_keeps_strings_and_eats_block_newlines() {
        // 行注释：内容删掉，换行留下（所以下一行的行号不变）。
        assert_eq!(strip_js_comments("a // b\n c"), "a \n c");
        // 块注释整段删掉，**连同其中的换行**——这正是报错行号会小于真实行号的原因。
        assert_eq!(strip_js_comments("a\n/* x\ny */b"), "a\nb");
        // 字符串里的 `//` 不是注释：URL 原样留着。
        assert_eq!(
            strip_js_comments(r#"const u = "https://x.test/"; // tail"#),
            r#"const u = "https://x.test/"; "#
        );
        // 字符串里的 `'` 不开新字符串；反引号同样成对吃掉。
        assert_eq!(strip_js_comments("'a\\'b' x"), "'a\\'b' x");
        assert_eq!(strip_js_comments("`t\nm` x"), "`t\nm` x");
        // 未闭合的块注释吃掉剩下的全部（含换行）。
        assert_eq!(strip_js_comments("a/* b\nc"), "a");
        // 未闭合的字符串原样留到结尾。
        assert_eq!(strip_js_comments("a \"b\nc"), "a \"b\nc");
    }

    /// 九条禁项逐条要在「只出现一次」的文本上开火，且不越界误伤。
    ///
    /// 这条测试是不变量 16 的 witness：它钉住的是「每条禁项真的抓得住」，
    /// 而不是「这条字符串写在表里」。`decodeURI` 与 `decodeURIComponent` 那一对
    /// 尤其容易写反——尾部词边界漏掉时，`decodeURI` 会跟着 `decodeURIComponent` 一起开火。
    #[test]
    fn every_forbidden_rule_fires_on_the_text_it_names() {
        let cases: &[(&str, &Ban, bool)] = &[
            ("const x = JSON.parse(s);", &Ban::Word("JSON.parse"), true),
            ("JSON.parseX", &Ban::Word("JSON.parse"), false),
            ("aJSON.parse", &Ban::Word("JSON.parse"), false),
            ("JSON.stringify(o)", &Ban::Word("JSON.stringify"), true),
            (".json()", &Ban::EmptyCall("json"), true),
            (".json ( )", &Ban::EmptyCall("json"), true),
            (".json(x)", &Ban::EmptyCall("json"), false),
            (".text()", &Ban::EmptyCall("text"), true),
            (".arrayBuffer()", &Ban::EmptyCall("arrayBuffer"), true),
            (
                "decodeURIComponent(u)",
                &Ban::Word("decodeURIComponent"),
                true,
            ),
            ("decodeURIComponent(u)", &Ban::Word("decodeURI"), false),
            ("decodeURI(u)", &Ban::Word("decodeURI"), true),
            ("caches.default.put(a,b)", &Ban::WordThen("caches."), true),
            ("mycaches.x", &Ban::WordThen("caches."), false),
            (
                "re.test(upstreamPath)",
                &Ban::CallWithArg("test", "upstreamPath"),
                true,
            ),
            (
                "re.test( upstreamPath )",
                &Ban::CallWithArg("test", "upstreamPath"),
                true,
            ),
            (
                "re.test(rest)",
                &Ban::CallWithArg("test", "upstreamPath"),
                false,
            ),
        ];
        for (text, ban, want) in cases {
            let code = chars(text);
            let got = ban_positions(&code, ban);
            assert_eq!(!got.is_empty(), *want, "禁项判错：{text:?} → {got:?}");
        }
    }

    /// 小匹配器要能吃下真实白名单的全部写法，并给出与 JS 运行时一致的判定结果。
    #[test]
    fn matches_the_whitelist_subset() {
        let cases: &[(&str, &str, bool)] = &[
            (
                r"^\/dataCatalog\/dataQueryPage$",
                "/dataCatalog/dataQueryPage",
                true,
            ),
            (
                r"^\/dataCatalog\/dataQueryPage$",
                "/dataCatalog/dataQueryPageX",
                false,
            ),
            (
                r"^\/dataCatalog\/catalogDetail\/[^\/]+$",
                "/dataCatalog/catalogDetail/05azA69gM5LYZEhkgZlOYA%3D%3D",
                true,
            ),
            (
                r"^\/dataCatalog\/catalogDetail\/[^\/]+$",
                "/dataCatalog/catalogDetail/a/b",
                false,
            ),
            (
                r"^\/dataCatalog\/catalogDetail\/[^\/]+$",
                "/dataCatalog/categoryQueryPage",
                false,
            ),
            (r"^\/api\/tables$", "/api/tables", true),
            (r"^\/api\/tables$", "/api/tablesx", false),
            (r"^\/api\/.*$", "/api/tables/a/b", true),
            (r"^\/api\/.*$", "/admin", false),
            (r"^\/api\/tables\/[^\/]+$", "/api/tablesx", false),
            // 点号不吃换行，`$` 允许末尾唯一一个换行（python re.match 的语义）。
            (r"^a.c$", "abc", true),
            (r"^a.c$", "a\nc", false),
            (r"^abc$", "abc\n", true),
            // 量词与类里的转义。
            (r"^ab?c$", "ac", true),
            (r"^ab*c$", "abbbc", true),
            (r"^ab+c$", "ac", false),
            (r"^[\]]x$", "]x", true),
            (r"^[^a-z]+$", "XYZ", true),
            (r"^[^a-z]+$", "xy", false),
        ];
        for (src, text, want) in cases {
            let items = compile(src).unwrap_or_else(|e| panic!("编译失败 {src}: {e:?}"));
            let got = is_match(src, &items, text).expect("不该超预算");
            assert_eq!(got, *want, "匹配判错：{src} vs {text}");
        }
    }

    /// 没闭合的字符类要报 python 同款的那句话（位置 = 未闭合的 `[` 下标）。
    ///
    /// 这条是真实踩到的形态：白名单里写 `[^/]` 时，字面量切法会把它切在类中间，
    /// 于是提取出 `^\/dataCatalog\/catalogDetail\/[^` 这种半截 pattern。
    #[test]
    fn reports_unterminated_class_like_python() {
        for (src, pos) in [
            (r"^\/dataCatalog\/catalogDetail\/[^", 31usize),
            ("abc[def", 3),
            ("a[b[c", 1),
            ("x[", 1),
            ("[a-", 0),
        ] {
            match compile(src) {
                Err(PatErr::Invalid(msg)) => assert_eq!(
                    msg,
                    format!("unterminated character set at position {pos}"),
                    "尾巴要和 python 逐字一致：{src}"
                ),
                other => panic!("应当报未闭合字符类：{src} → {other:?}"),
            }
        }
    }

    /// 覆盖不到的构造一律「看不懂」，不许静默给一个答案。
    #[test]
    fn unsupported_constructs_are_refused_not_guessed() {
        for src in [r"^(a|b)$", r"^\d+$", r"^[a-z]{2,3}$", r"a(?<=b)c"] {
            assert!(
                matches!(compile(src), Err(PatErr::Unsupported(..))),
                "这类写法应当退 2：{src}"
            );
        }
    }

    #[test]
    fn literal_slash_inside_regex_is_not_swallowed_by_the_extractor() {
        // 字面量切法：转义的 `\/` 不算终止符，未转义的 `/` 才算。
        let src = chars(r#"[ /^\/api\/tables$/, /^\/api\/tables\/[^\/]+$/ ]"#);
        let got = regex_literals(&src);
        assert_eq!(
            got,
            vec![
                r"^\/api\/tables$".to_string(),
                r"^\/api\/tables\/[^\/]+$".to_string()
            ]
        );
        // 换行终止一次尝试（字面量不跨行），所以跨行的 `/...` 不会被吃掉。
        let cross = chars("/abc\n/def/");
        assert_eq!(regex_literals(&cross), vec!["def".to_string()]);
    }

    #[test]
    fn extracts_fields_lists_and_blocks() {
        let code = chars(
            "const ZJ = {\n  origin: \"https://a.test\",\n  base: \"/b\",\n  paths: [/^\\/c$/],\n};\n",
        );
        let block = js_block(&code, "ZJ");
        assert_eq!(
            js_field(&block, "origin").as_deref(),
            Some("https://a.test")
        );
        assert_eq!(js_field(&block, "base").as_deref(), Some("/b"));
        // `referer: null` 取不到（python 同样给 None）。
        assert_eq!(js_field(&block, "referer"), None);
        assert_eq!(js_paths(&block), vec![r"^\/c$".to_string()]);
        // 第一个 const 不是要找的那个，必须继续往后扫。
        // 收尾的 `};` 必须在行首（python 的 `\n\};` 写死），否则整块取不到。
        let two =
            chars("const ROUTES = { zj: ZJ };\nconst HZ = {\n  origin: \"https://h.test\",\n};\n");
        let hz = js_block(&two, "HZ");
        assert_eq!(js_field(&hz, "origin").as_deref(), Some("https://h.test"));
        assert_eq!(
            js_list(&chars("const O = [\n \"a\",\n \"b\",\n];\n"), "O"),
            vec!["a".to_string(), "b".to_string()]
        );
        assert_eq!(
            const_string(&chars(r#"const UPSTREAM_UA = "ua/1";"#), "UPSTREAM_UA").as_deref(),
            Some("ua/1")
        );
    }

    #[test]
    fn reads_rust_side_literals_and_toml_list() {
        let rs = chars_pub_const();
        assert_eq!(rust_const(&rs, "BASE").as_deref(), Some("https://x.test/y"));
        assert_eq!(rust_referer(&rs).as_deref(), Some("https://x.test/y/"));
        assert_eq!(rust_ua(&rs).as_deref(), Some("Mozilla/5.0 assay/0.2"));
        // `pub const` 也要吃到（`\bconst` 的左边界是空格）。
        let hz = "pub const BASE: &str = \"https://h.test\";\n.client().user_agent(\"ua\");";
        assert_eq!(rust_const(hz, "BASE").as_deref(), Some("https://h.test"));
        assert_eq!(rust_ua(hz).as_deref(), Some("ua"));
        let toml = "[vars]\n  ALLOWED_ORIGINS = \"https://a.test ,https://b.test\"\n";
        assert_eq!(
            wrangler_origins(toml),
            vec!["https://a.test".to_string(), "https://b.test".to_string()]
        );
        // 键名带前缀不算（`X_ALLOWED_ORIGINS`）。
        assert!(wrangler_origins("X_ALLOWED_ORIGINS = \"a\"").is_empty());
    }

    fn chars_pub_const() -> String {
        "pub const BASE: &str = \"https://x.test/y\";\n\
         .user_agent(\"Mozilla/5.0 assay/0.2\")\n\
         .set(\"Referer\", \"https://x.test/y/\")\n"
            .to_string()
    }

    /// python repr 的引号选择：报错里 `'None'`、`''`（空串）、`None` 三者必须分得开。
    #[test]
    fn repr_matches_python() {
        assert_eq!(py_repr(None), "None");
        assert_eq!(py_repr(Some("")), "''");
        assert_eq!(py_repr(Some("a\"b")), "'a\"b'");
        assert_eq!(py_repr(Some("a'b")), "\"a'b\"");
        assert_eq!(py_repr(Some("a\\b")), "'a\\\\b'");
        assert_eq!(py_list(&["a".to_string(), "b".to_string()]), "['a', 'b']");
    }

    /// 真实仓库的树必须判绿——`--selftest` 的样本底本就是它，红了说明底本变了。
    #[test]
    fn real_tree_is_consistent() {
        let root = repo_root();
        let errs = check(&root).expect("真实树应当读得懂");
        assert_eq!(errs, Vec::<String>::new(), "真实树应当零命中：{errs:?}");
    }

    /// 真实白名单五条、端点五个、越权十个：这些数写死在通过语里，改表时必须一起改。
    #[test]
    fn table_sizes_match_the_published_wording() {
        let eps: usize = RUST_ENDPOINTS.iter().map(|(_, v)| v.len()).sum();
        let rejects: usize = MUST_REJECT.iter().map(|(_, v)| v.len()).sum();
        assert_eq!(eps, 5, "通过语里写的是「覆盖 5 个真实端点」");
        assert_eq!(rejects, 10, "通过语里写的是「拒掉 10 个越权路径」");
        assert_eq!(FORBIDDEN.len(), 9);
        assert_eq!(REQUIRED.len(), 2);
    }

    fn repo_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .expect("gates 应在 crates/ 下")
            .to_path_buf()
    }
}
