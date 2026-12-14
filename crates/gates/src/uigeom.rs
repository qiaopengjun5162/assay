//! 布局几何快照的收集与比对（迁自 `scripts/ui-geom-diff.py`，790 行，见 D152）。
//!
//! 这一份是 `scripts/ui-geom.sh` 的**判定半边**：shell 负责从无头浏览器里把量取行捞出来
//! （`GEO|` / `VIEW=` / `SKIP=` / `ERROR=`），这里负责行 → JSON → 差异。浏览器发现、档位表、
//! 选择器清单、宽度豁免清单都留在 shell 侧——`width_free` 的唯一来源是 `ui-geom.sh` 的
//! `WIDTH_FREE`，随参数传进来并存进 JSON，本文件不另写一份（两份清单分叉时一边豁免、
//! 一边严格，量出来的是假红）。
//!
//! 五个入口都由 `ui-geom.sh` 调，不单独进 `just check` 的门禁清单：
//!
//! ```text
//! geom-collect   探针输出 → 一档快照 JSON
//! geom-diff      同一档的基线与实测逐项比对
//! geom-migrate   旧单档基线搬进多档容器
//! geom-update    只替换本次量到的档，其余档原样搬过去
//! geom-selftest  假数据证明 collect 收得下、diff 判得红、旧基线升得上去
//! ```
//!
//! 后两条原先是 shell 里两段 `importlib` 载入 `ui-geom-diff.py` 的内联 python——它们复用
//! `load_baseline` / `wrap` / `write_json`，所以删原脚本时必须一起搬，否则 shell 会 import
//! 一个不存在的文件（那条链路没有任何机器能提前发现：`--migrate` 只在换格式那天跑）。
//!
//! —— 三条「不比」的规则（每条都对应一次假红）——
//!
//! 1. **不比高度**。卡片高度 = 内容换行后的文字高度；数据集改名、摘要长两行、字体度量在
//!    macOS 与 Linux 间差 0.3px，都会让高度变。高度不是布局写坏了，是内容变了。真正的布局
//!    改动（padding / 字号 / 行高 / 圆角 / 边框）在别的字段上，一个都不会漏。
//! 2. **不比命中数**（`count`，只进诊断）。榜单多一条数据，`.board .row` 从 25 变 26，那也不是
//!    布局回归。但元素**从有到无**仍会被抓住：尺寸从 1124 掉到 0，宽度字段当场红。
//! 3. **不比行内元素的宽度**。`.chip` / `.brand` / `.sec-link` 的宽度就是文字宽度，换台机器
//!    字体不同就变；它们在 `width_free` 里，只比字号、内边距、圆角。
//!
//! 「同一档」的口径：版本、档位、视口、容差四项都从基线里读着比，任一不同就是换了一把尺子，
//! 退 2 而不是把两套数硬拉在一起。
//!
//! 跳过（`SKIP=`）：三档里有些视图 / 断点组合本来就量不到。它不该按「元素消失」判死，也不该
//! 静默放过：如实写进快照的 `skipped`，只有**基线量到、这次却跳过**（布局真塌了）或**基线跳过、
//! 这次量到**（布局变了，该前进基线）才算差异。
//!
//! `lh` 为 -1 表示 `line-height: normal`——那不是「0 行高」，是「由字体决定的未定值」，用 -1
//! 区分开：两边都是 -1 才算一致，一侧变号就说明有人把行高写死了。
//!
//! —— 与 python 的已知差异（逐条实测，见 D152）——
//!
//! 1. **原实现按 KeyError / TypeError / AttributeError 崩掉的形状**：`views` 是数组、字段缺失、
//!    容差是文本。python 抛 traceback（退 1），这里各给一条判据消息（也退 1）。退出码一致，
//!    只是这里红得可读。
//! 2. **JSON 语法错的报错文本**。python 打 `json.JSONDecodeError` 的原话
//!    （`Expecting value: line 1 column 1 (char 0)`），这里打 `json_min` 的话；退出码同为 2。
//!    `OSError` 那句按 CPython 的格式复刻（`[Errno 2] No such file or directory: '…'`），
//!    因为「没有基线」是这条门禁最常撞上的分支。
//! 3. **`--flag=value` 这里也认**（python 只认 `--flag value`）。调用方只有 shell，写不出这种形状。
//! 4. **`inf` / `nan` 的探针值判错**。python 的 `float("inf")` 收得下，`json.dumps` 于是写出
//!    非标准的 `Infinity`；这里判「不是数字」退 2。方向是更红。
//! 5. **原脚本的 `upgrade` 子命令没搬**：它在整个仓库里零调用者（只有自己的 USAGE 提过一次），
//!    而 shell 的 `--migrate` 走的是同一条 `load_baseline → wrap → write_json`，还多补了容差。
//!    「旧数据不丢」那条性质（写两次逐字节相同）留在 `geom-selftest` 里，照旧被考。
//! 6. **浮点的两条量级边界**（≥1e17 与 <1e-4 时 python 换科学计数）见 `json_min::json_dump_at`。
//!    几何值的量级是 0–5000 像素，跑不到。
//! 7. **子命令名进文案**：缺参数时 python 打 `collect 需要 --tier`，这里打
//!    `geom-collect 需要 --tier`，并在下一行补一条调用式（python 只打那一句）。同一个
//!    二进制里有二十来个入口共用一套报错格式，没前缀就不知道是哪道红。退码同为 2。
//! 8. **形状不对时不猜**。基线顶层 `views` 是个数组时，python 会把它当成空字典继续比，
//!    输出一句「实测有、基线没登记（--update 前请人工看一眼）」——那是一个会把人往
//!    「重写基线」上指的假结论；`width_free` 是个字符串时，python 按集合语义逐字符
//!    展开（`"abc"` → `{a, b, c}`），豁免清单被静默换掉，方向是**假绿**。两种形状这里
//!    都判错退 1。
//!
//! 退出码：0 通过 / 1 有超容差差异 / 2 用法、环境或尺子不对。

use std::path::Path;

use crate::json_min::{fixed_half_even, json_dump_value, Json};
use crate::links::{py_repr, py_repr_list};
use crate::pyscan::{py_read_text, py_split, py_splitlines, py_strip};

/// 一条 GEO 记录里的字段名，顺序与探针输出的列顺序一致。
const FIELDS: [&str; 12] = [
    "count", "w", "fs", "lh", "pt", "pr", "pb", "pl", "mt", "mb", "bt", "br",
];
/// 只有 `count` 存整数（探针打的也是整数），其余一律 `round(x, 1)`。
const INT_FIELDS: [&str; 1] = ["count"];
/// `count` 只用于诊断（「这个元素有没有」），不参与比对。
const DIAGNOSTIC_ONLY: [&str; 1] = ["count"];

const GEO_PREFIX: &str = "GEO|";
const VIEW_PREFIX: &str = "VIEW=";
const SKIP_PREFIX: &str = "SKIP=";
const ERROR_PREFIX: &str = "ERROR=";
const DONE_MARK: &str = "===== DONE";

/// 当前快照格式。1 = W006 的单档裸结构（顶层 `views`）；2 = W091 的多档容器。
/// 旧文件不会被拒，只在内存里升级——升级失败才算错。
const CURRENT_VERSION: i64 = 2;
const LEGACY_VERSION: i64 = 1;

/// 默认容差。真实跑批时 shell 每档各传一份（0.5 / 0.8 / 1.0），这个值只在没给时兜底。
const DEFAULT_TOLERANCE: f64 = 0.5;

/// 容差比较的浮点等值阈值（python 侧写死 `1e-9`）。
const TOL_EPS: f64 = 1e-9;

// ── 失败族 ──────────────────────────────────────────────────────────────────
//
// python 用三类异常 + 「没接住的 traceback」区分退出码，这里把它编进类型：
// 换语言时最容易丢的不是逻辑，是「哪一种坏法该退几」。

#[derive(Debug)]
enum Fail {
    /// 探针输出本身不合法（行错、列数不对、页面报错）。`collect` 侧退 2。
    Probe(String),
    /// 快照 / 基线结构不合法，或两把尺子不同。退 2。
    Snapshot(String),
    /// 读得动但形状认不出：python 在这里抛 KeyError / TypeError / AttributeError（退 1），
    /// 这里给一句话并**同样退 1**，让 shell 看到的红与迁移前是同一个红。
    Shape(String),
}

impl Fail {
    fn probe(msg: impl Into<String>) -> Self {
        Fail::Probe(msg.into())
    }

    fn snapshot(msg: impl Into<String>) -> Self {
        Fail::Snapshot(msg.into())
    }

    fn shape(msg: impl Into<String>) -> Self {
        Fail::Shape(msg.into())
    }

    /// 最终那一行的文本与退出码（python 的 `print(..., file=sys.stderr)` 已带 ❌ 的才加 ❌）。
    fn into_out(self) -> Out {
        match self {
            Fail::Probe(m) => Out::err(2, format!("❌ 探针输出不合法：{m}")),
            Fail::Snapshot(m) => Out::err(2, format!("❌ {m}")),
            Fail::Shape(m) => Out::err(1, format!("❌ {m}")),
        }
    }
}

type GResult<T> = Result<T, Fail>;

/// 一次命令的完整输出。攒成结构而不是直接 `println!`，是为了让 `geom-selftest` 能把
//  「命令层」那一组断言（换尺子要退 2）真的走一遍——原脚本用 `contextlib.redirect_stdout`
/// 干同一件事，靠的正是「输出」与「打印」可分。
struct Out {
    code: i32,
    stdout: Vec<String>,
    stderr: Vec<String>,
}

impl Out {
    fn ok(stdout: Vec<String>) -> Self {
        Self {
            code: 0,
            stdout,
            stderr: Vec::new(),
        }
    }

    fn err(code: i32, msg: impl Into<String>) -> Self {
        Self {
            code,
            stdout: Vec::new(),
            stderr: vec![msg.into()],
        }
    }

    fn fail(f: Fail) -> Self {
        f.into_out()
    }
}

// ── 最小件：python 眼里的值 ───────────────────────────────────────────────────

/// `str(v)`：标量按 python 的写法（`None` / `True` / `1124.0`），容器退回类型名。
/// 真实数据里这三个位置（version / viewport / tier）全是标量，容器只可能来自手改的基线。
fn show(v: &Json) -> String {
    v.py_str()
        .unwrap_or_else(|_| format!("<{}>", v.type_name()))
}

fn show_opt(v: Option<&Json>) -> String {
    match v {
        Some(v) => show(v),
        None => "None".to_string(),
    }
}

/// `repr(v)`。只有自测的失败文案与两条报错（`{version!r}` / `{tier!r}`）用它。
fn show_repr(v: &Json) -> String {
    match v {
        Json::Str(s) => py_repr(s),
        Json::Array(items) => py_repr_list(&items.iter().map(show_repr).collect::<Vec<String>>()),
        Json::Object(rows) => {
            let body: Vec<String> = rows
                .iter()
                .map(|(k, v)| format!("{}: {}", py_repr(k), show_repr(v)))
                .collect();
            format!("{{{}}}", body.join(", "))
        }
        other => show(other),
    }
}

fn show_repr_opt(v: Option<&Json>) -> String {
    match v {
        Some(v) => show_repr(v),
        None => "None".to_string(),
    }
}

/// `float(value)` 的可用子集：`str.strip()` 那一圈空白 + 十进制 / 科学计数 / inf / nan。
///
/// 两处刻意收窄，方向都是更红：下划线分隔的字面量（python 认 `float("1_0")==10.0`）不认；
/// 非有限的 `inf` / `nan` 不认（python 会收下并让 `json.dumps` 写出非标准的 `Infinity`）。
fn py_float(s: &str) -> Option<f64> {
    let t = py_strip(s);
    if t.is_empty() || t.contains('_') {
        return None;
    }
    t.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// `round(number, 1)`：十进制一位、平局取偶（`fixed_half_even` 与 CPython 同一条舍入方向），
/// 再回到最接近的双精度数——CPython 的 `round` 正是「按十进制正确舍入后取最近可表值」。
fn round1(v: f64) -> f64 {
    fixed_half_even(v, 1).parse::<f64>().unwrap_or(v)
}

/// 减法用的数值。python 在这里对 `str` 抛 TypeError（退 1），`Bool` 当 0 / 1 用（能算）。
fn as_number(v: &Json) -> GResult<f64> {
    match v {
        Json::Int(n) => Ok(*n as f64),
        Json::Float(f) => Ok(*f),
        Json::Bool(b) => Ok(if *b { 1.0 } else { 0.0 }),
        other => Err(Fail::shape(format!(
            "尺寸字段不是数字（拿到 {}），python 在这里抛 TypeError",
            other.type_name()
        ))),
    }
}

/// `float(...)` 用在容差上：文本值 python 也收（`float("0.5")`），这里同。
fn as_tolerance_value(v: &Json) -> GResult<f64> {
    match v {
        Json::Str(s) => py_float(s).ok_or_else(|| {
            Fail::shape(format!(
                "容差字段不是小数：{}，python 在这里抛 ValueError",
                py_repr(s)
            ))
        }),
        other => as_number(other),
    }
}

/// 本模块要用的那一片 python `==`：跨 `int` / `float` 比数值（`2 == 2.0` 为真），其余按类型。
///
/// 只用于「两把尺子是不是同一把」的四处比较，所以不复刻 `docfacts::py_eq` 的容器递归——
/// 那三处的值全是标量，容器来了也只会被判成「尺子不同」而退 2。
fn same_ruler(a: Option<&Json>, b: Option<&Json>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => match (x, y) {
            (Json::Int(p), Json::Float(q)) | (Json::Float(q), Json::Int(p)) => (*p as f64) == *q,
            _ => x == y,
        },
        _ => false,
    }
}

/// 取对象字段并当成表；缺字段给空表（python 的 `.get(k, {})`），值不是对象给形状错。
fn dict_rows<'a>(host: &'a Json, key: &str) -> GResult<&'a [(String, Json)]> {
    match host.get(key) {
        None => Ok(&[]),
        Some(Json::Object(rows)) => Ok(rows),
        Some(other) => Err(Fail::shape(format!(
            "{key} 不是对象（拿到 {}），python 在这里抛 TypeError",
            other.type_name()
        ))),
    }
}

/// `.get(k, {}) or {}`：`null` 与空表都算「没有跳过」，非空但不是对象才是形状错。
fn dict_rows_or_empty(host: &Json, key: &str) -> GResult<Vec<(String, Json)>> {
    match host.get(key) {
        None | Some(Json::Null) => Ok(Vec::new()),
        Some(Json::Object(rows)) => Ok(rows.clone()),
        Some(Json::Array(items)) if items.is_empty() => Ok(Vec::new()),
        Some(other) => Err(Fail::shape(format!(
            "{key} 不是对象（拿到 {}），python 在这里抛 TypeError",
            other.type_name()
        ))),
    }
}

/// `set(host.get(key, ()))` 的字符串集合：数组取元素，对象取键（python 的 `set(dict)` 同）。
fn string_set(host: &Json, key: &str) -> GResult<Vec<String>> {
    match host.get(key) {
        None => Ok(Vec::new()),
        Some(Json::Array(items)) => items
            .iter()
            .map(|v| {
                v.py_str()
                    .map_err(|_| Fail::shape(format!("{key} 里有非字符串元素")))
            })
            .collect(),
        Some(Json::Object(rows)) => Ok(rows.iter().map(|(k, _)| k.clone()).collect()),
        Some(other) => Err(Fail::shape(format!(
            "{key} 不是数组（拿到 {}），python 在这里抛 TypeError",
            other.type_name()
        ))),
    }
}

fn has_key(rows: &[(String, Json)], key: &str) -> bool {
    rows.iter().rev().any(|(k, _)| k == key)
}

fn lookup<'a>(rows: &'a [(String, Json)], key: &str) -> Option<&'a Json> {
    rows.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v)
}

/// `sorted(set(a) | set(b) | …)`：按码点序去重排序（UTF-8 字节序 = python 的 str 序）。
fn sorted_unique(names: impl IntoIterator<Item = impl Into<String>>) -> Vec<String> {
    let mut out: Vec<String> = names.into_iter().map(Into::into).collect();
    out.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
    out.dedup();
    out
}

fn join_and(names: &[String]) -> String {
    names.join("、")
}

/// `str(OSError)` 在 CPython 里的形状：`[Errno 2] No such file or directory: '…'`。
///
/// 复刻而不是打 Rust 的原话，是因为「没有基线」是这条门禁最常撞上的分支，那句话进了
/// 排障手册与 `check-local.sh` 的提示；换一种写法会让人以为报错本身变了。
fn py_os_error(path: &Path, err: &std::io::Error) -> String {
    let (errno, text) = match err.kind() {
        std::io::ErrorKind::NotFound => (2, "No such file or directory"),
        std::io::ErrorKind::PermissionDenied => (13, "Permission denied"),
        std::io::ErrorKind::IsADirectory => (21, "Is a directory"),
        _ => return err.to_string(),
    };
    format!(
        "[Errno {errno}] {text}: {}",
        py_repr(&path.display().to_string())
    )
}

// ── collect ─────────────────────────────────────────────────────────────────

/// 把探针输出转成**一档**快照：`{"version":2, "tier":…, "views":…, "skipped":…}`。
fn collect(
    text: &str,
    width_free: &[String],
    tier: &str,
    viewport: &str,
    tolerance: f64,
) -> GResult<Json> {
    let mut views: Vec<(String, Vec<(String, Json)>)> = Vec::new();
    let mut skipped: Vec<(String, String)> = Vec::new();
    let mut current: Option<usize> = None;
    let mut current_name = String::from("?");

    for raw in py_splitlines(text) {
        let line = py_strip(raw);
        if line.is_empty() || line == DONE_MARK {
            continue;
        }

        if let Some(rest) = line.strip_prefix(ERROR_PREFIX) {
            let _ = rest;
            // python 抛的是整行（`raise ProbeError(line)`），消息里带 ERROR= 前缀。
            return Err(Fail::probe(line));
        }

        if let Some(rest) = line.strip_prefix(SKIP_PREFIX) {
            // 视图级的跳过：出现在该视图的 VIEW= 之后、下一条 VIEW= 之前。
            // 跳过意味着这个视图一条 GEO 也不会来，把它从 views 里撤走（否则会剩一个
            // 空的视图，撞上下面「没有量到任何选择器」的检查）。
            let idx = match current {
                Some(i) => i,
                None => return Err(Fail::probe("SKIP 行出现在任何 VIEW= 之前")),
            };
            if views[idx].1.is_empty() {
                views.remove(idx);
                current = None;
            }
            // `split("|", 1)[-1]`：没有竖线时取到的是整段（这是原行为，照搬）。
            let reason = py_strip(match rest.split_once('|') {
                Some((_, tail)) => tail,
                None => rest,
            })
            .to_string();
            let reason = if reason.is_empty() {
                "未说明原因".to_string()
            } else {
                reason
            };
            match skipped.iter_mut().find(|(n, _)| *n == current_name) {
                Some(slot) => slot.1 = reason,
                None => skipped.push((current_name.clone(), reason)),
            }
            continue;
        }

        if let Some(rest) = line.strip_prefix(VIEW_PREFIX) {
            let name = py_strip(rest).to_string();
            if name.is_empty() {
                return Err(Fail::probe("VIEW= 后面没有名字"));
            }
            if has_key(
                &views
                    .iter()
                    .map(|(n, _)| (n.clone(), Json::Null))
                    .collect::<Vec<_>>(),
                &name,
            ) || skipped.iter().any(|(n, _)| *n == name)
            {
                return Err(Fail::probe(format!("视图 {name} 出现了两次（探针拼错了）")));
            }
            views.push((name.clone(), Vec::new()));
            current = Some(views.len() - 1);
            current_name = name;
            continue;
        }

        if line.starts_with(GEO_PREFIX) {
            let idx = match current {
                Some(i) => i,
                None => return Err(Fail::probe("GEO 行出现在任何 VIEW= 之前")),
            };
            let parts: Vec<&str> = line.split('|').collect();
            let expected = 2 + FIELDS.len();
            if parts.len() != expected {
                return Err(Fail::probe(format!(
                    "GEO 行应有 {expected} 列（GEO + 选择器 + {} 个值），实际 {} 列：{line}",
                    FIELDS.len(),
                    parts.len()
                )));
            }
            let selector = parts[1];
            if selector.is_empty() {
                return Err(Fail::probe("GEO 行的选择器是空的"));
            }
            if has_key(&views[idx].1, selector) {
                return Err(Fail::probe(format!(
                    "视图 {current_name} 里选择器 {selector} 出现两次"
                )));
            }
            let mut entry: Vec<(String, Json)> = Vec::with_capacity(FIELDS.len());
            for (field, value) in FIELDS.iter().zip(parts[2..].iter()) {
                let number = py_float(value).ok_or_else(|| {
                    Fail::probe(format!(
                        "{selector} 的 {field} 不是数字：{}",
                        py_repr(value)
                    ))
                })?;
                let v = if INT_FIELDS.contains(field) {
                    let t = number.trunc();
                    if !(t >= i64::MIN as f64 && t <= i64::MAX as f64) {
                        return Err(Fail::shape(format!("命中数超出整数范围：{number}")));
                    }
                    Json::Int(t as i64)
                } else {
                    Json::Float(round1(number))
                };
                entry.push(((*field).to_string(), v));
            }
            views[idx]
                .1
                .push((selector.to_string(), Json::Object(entry)));
            continue;
        }

        return Err(Fail::probe(format!("认不出的探针行：{line}")));
    }

    for (name, selects) in &views {
        if selects.is_empty() {
            // 只有 SKIP 行、没有 GEO 行的视图：名字进了 skipping，不该留在 views 里。
            return Err(Fail::probe(format!("视图 {name} 没有量到任何选择器")));
        }
    }

    let wf: Vec<Json> = sorted_unique(width_free.iter().cloned())
        .into_iter()
        .map(Json::Str)
        .collect();

    Ok(Json::Object(vec![
        ("version".to_string(), Json::Int(CURRENT_VERSION)),
        ("tier".to_string(), Json::Str(tier.to_string())),
        ("viewport".to_string(), Json::Str(viewport.to_string())),
        ("tolerance".to_string(), Json::Float(tolerance)),
        ("width_free".to_string(), Json::Array(wf)),
        (
            "skipped".to_string(),
            Json::Object(
                skipped
                    .into_iter()
                    .map(|(k, v)| (k, Json::Str(v)))
                    .collect(),
            ),
        ),
        (
            "views".to_string(),
            Json::Object(
                views
                    .into_iter()
                    .map(|(name, sel)| (name, Json::Object(sel.into_iter().collect())))
                    .collect(),
            ),
        ),
    ]))
}

// ── diff ────────────────────────────────────────────────────────────────────

/// 逐项比对同一档的两份快照，返回人类可读的差异列表。空列表 = 一致。
fn diff_snapshots(baseline: &Json, measured: &Json, tolerance: f64) -> GResult<Vec<String>> {
    let mut changes: Vec<String> = Vec::new();
    let base_views = dict_rows(baseline, "views")?;
    let meas_views = dict_rows(measured, "views")?;
    let base_skip = dict_rows_or_empty(baseline, "skipped")?;
    let meas_skip = dict_rows_or_empty(measured, "skipped")?;

    // 取并集而不是取一边：任一侧声明「这个元素的宽度不算」，就都不算。
    // 口径不一致时宁可少判，也不要在两边各按各的尺子量出假红。
    let mut width_free = string_set(baseline, "width_free")?;
    width_free.extend(string_set(measured, "width_free")?);

    let names = sorted_unique(
        base_views
            .iter()
            .chain(meas_views.iter())
            .chain(base_skip.iter())
            .chain(meas_skip.iter())
            .map(|(k, _)| k.clone()),
    );

    for name in names {
        if let Some(reason) = lookup(&meas_skip, &name) {
            // 本档量不到：基线也跳过才正常，否则是布局变了。
            if has_key(&base_skip, &name) {
                continue;
            }
            if has_key(base_views, &name) {
                changes.push(format!(
                    "视图 {name}：基线量到过，本档跳过（{}）——这一档少了它",
                    show(reason)
                ));
            } else {
                changes.push(format!(
                    "视图 {name}：实测跳过、基线没登记（{}），--update 前进",
                    show(reason)
                ));
            }
            continue;
        }
        if has_key(&base_skip, &name) {
            changes.push(format!(
                "视图 {name}：基线登记为跳过，现在量到了，--update 前进"
            ));
            continue;
        }

        let (base_sel, meas_sel) = match (lookup(base_views, &name), lookup(meas_views, &name)) {
            (Some(_), None) => {
                changes.push(format!(
                    "视图 {name}：基线有、实测没有（这个视图没被量到，门禁被削弱了）"
                ));
                continue;
            }
            (None, Some(_)) => {
                changes.push(format!(
                    "视图 {name}：实测有、基线没登记（--update 前请人工看一眼）"
                ));
                continue;
            }
            (Some(b), Some(m)) => (view_selectors(b, &name)?, view_selectors(m, &name)?),
            (None, None) => continue,
        };

        for selector in sorted_unique(
            base_sel
                .iter()
                .chain(meas_sel.iter())
                .map(|(k, _)| k.clone()),
        ) {
            let (base, meas) = match (lookup(&base_sel, &selector), lookup(&meas_sel, &selector)) {
                (Some(_), None) => {
                    changes.push(format!("{name} {selector}：基线有、实测没有（元素消失了）"));
                    continue;
                }
                (None, Some(_)) => {
                    changes.push(format!(
                        "{name} {selector}：实测有、基线没登记（新元素要登记进基线）"
                    ));
                    continue;
                }
                (Some(b), Some(m)) => (b, m),
                (None, None) => continue,
            };
            let base = field_map(base, &format!("{name} {selector}"))?;
            let meas = field_map(meas, &format!("{name} {selector}"))?;
            let skip_width = width_free.iter().any(|w| w == &selector);

            for field in FIELDS {
                if DIAGNOSTIC_ONLY.contains(&field) {
                    continue;
                }
                if field == "w" && skip_width {
                    continue;
                }
                let (b, m) = (
                    field_value(&base, field, &name, &selector)?,
                    field_value(&meas, field, &name, &selector)?,
                );
                let (bn, mn) = (as_number(&b)?, as_number(&m)?);
                let delta = mn - bn;
                if delta.abs() > tolerance {
                    changes.push(format!(
                        "{name} {selector} {field}：{} → {}（{}px）",
                        show(&b),
                        show(&m),
                        plus_fixed1(delta)
                    ));
                }
            }

            // 元素从有到无：尺寸全归零，上面的循环已经报了；这里补一条人话，
            // 免得读者对着一行 `w：1124.0 → 0.0` 猜发生了什么。
            let bcount_json = field_value(&base, "count", &name, &selector)?;
            let mcount_json = field_value(&meas, "count", &name, &selector)?;
            let (bcount, mcount) = (as_number(&bcount_json)?, as_number(&mcount_json)?);
            if bcount > 0.0 && mcount == 0.0 {
                changes.push(format!(
                    "{name} {selector}：这个元素不见了（命中 {} → 0）",
                    show(&bcount_json)
                ));
            }
        }
    }

    Ok(changes)
}

/// `f"{delta:+.1f}"`：定点一位、平局取偶，正数补 `+`，负号由 `fixed_half_even` 带着。
fn plus_fixed1(v: f64) -> String {
    let s = fixed_half_even(v, 1);
    if v.is_sign_negative() {
        s
    } else {
        format!("+{s}")
    }
}

fn view_selectors(v: &Json, name: &str) -> GResult<Vec<(String, Json)>> {
    match v {
        Json::Object(rows) => Ok(rows.clone()),
        other => Err(Fail::shape(format!(
            "视图 {name} 不是对象（拿到 {}），python 在这里抛 TypeError",
            other.type_name()
        ))),
    }
}

fn field_map(v: &Json, at: &str) -> GResult<Vec<(String, Json)>> {
    match v {
        Json::Object(rows) => Ok(rows.clone()),
        other => Err(Fail::shape(format!(
            "{at} 不是对象（拿到 {}），python 在这里抛 TypeError",
            other.type_name()
        ))),
    }
}

/// `base[field]`：缺字段是 KeyError（python 退 1），这里同样退 1 并说清缺哪个。
fn field_value(rows: &[(String, Json)], field: &str, name: &str, selector: &str) -> GResult<Json> {
    lookup(rows, field)
        .cloned()
        .ok_or_else(|| Fail::shape(format!("{name} {selector} 缺字段 {field}，快照不完整")))
}

// ── 基线容器：旧单档 → 多档 ────────────────────────────────────────────────────
//
// W091 之前基线只有一份 1280 的数，顶层就是 `views`。人类一条条确认过那些数字，换个文件
// 布局就把它们丢了，等于让下一次改动从零建立参照。所以旧结构不被拒绝：读的时候整段原样
// 搬进 `tiers["1280"]`，别的键一个不动。

/// `1280x900` → `1280`。档位键就是宽度，与 `ui-geom.sh` 的档位表同口径。
fn tier_of(viewport: Option<&Json>) -> GResult<String> {
    let text = show_opt(viewport);
    let head = py_strip(text.split('x').next().unwrap_or("")).to_string();
    // python 的 `str.isdigit()` 认整个 Nd 加一批上标；这里按 D133 的口径只认 ASCII，
    // 收窄的后果是「认不出宽度」→ 退 2，不会把两套数当成同一档。
    if head.is_empty() || !head.chars().all(|c| c.is_ascii_digit()) {
        return Err(Fail::snapshot(format!(
            "视口字段认不出宽度：{}",
            py_repr(&text)
        )));
    }
    Ok(head)
}

/// 读基线，返回 `(tiers, was_legacy)`。旧结构在内存里升级，磁盘不动。
fn load_baseline(path: &Path) -> GResult<(Vec<(String, Json)>, bool)> {
    let text = match py_read_text(path) {
        Ok(t) => t,
        Err(err) if err.kind() == std::io::ErrorKind::InvalidData => {
            return Err(Fail::shape(format!("基线不是 UTF-8：{}", path.display())))
        }
        Err(err) => {
            return Err(Fail::snapshot(format!(
                "读不到基线：{}",
                py_os_error(path, &err)
            )))
        }
    };
    let data =
        json_min_parse(&text).map_err(|err| Fail::snapshot(format!("基线不是合法 JSON：{err}")))?;
    if !data.is_dict() {
        return Err(Fail::snapshot("基线顶层必须是对象"));
    }

    if let Some(tiers) = data.get("tiers") {
        let rows = match tiers {
            Json::Object(rows) if !rows.is_empty() => rows.clone(),
            _ => return Err(Fail::snapshot("基线的 tiers 是非空对象才有意义")),
        };
        let version = data.get("version");
        if !same_ruler(version, Some(&Json::Int(CURRENT_VERSION))) {
            return Err(Fail::snapshot(format!(
                "基线 version={}，容器结构要 {CURRENT_VERSION}",
                show_repr_opt(version)
            )));
        }
        let mut out: Vec<(String, Json)> = Vec::with_capacity(rows.len());
        for (key, snap) in rows {
            let mut entries = match &snap {
                Json::Object(rows) if has_key(rows, "views") => rows.clone(),
                _ => return Err(Fail::snapshot(format!("基线档 {key} 缺 views"))),
            };
            set_default(&mut entries, "tier", Json::Str(key.clone()));
            set_default(&mut entries, "skipped", Json::Object(Vec::new()));
            out.push((key, Json::Object(entries)));
        }
        return Ok((out, false));
    }

    // 旧结构：顶层就是一份快照。
    if has_key_dict(&data, "views") {
        let version = data.get("version");
        let ok = match version {
            None => true,
            Some(Json::Int(v)) => *v == LEGACY_VERSION,
            Some(_) => false,
        };
        if !ok {
            return Err(Fail::snapshot(format!(
                "基线 version={}，既不是旧单档 {LEGACY_VERSION} 也不是容器 {CURRENT_VERSION}",
                show_repr_opt(version)
            )));
        }
        let key = tier_of(data.get("viewport"))?;
        let mut entries = match &data {
            Json::Object(rows) => rows.clone(),
            _ => unreachable!("前面已判过顶层是对象"),
        };
        set_default(&mut entries, "skipped", Json::Object(Vec::new()));
        set_value(&mut entries, "version", Json::Int(CURRENT_VERSION));
        set_value(&mut entries, "tier", Json::Str(key.clone()));
        return Ok((vec![(key, Json::Object(entries))], true));
    }

    Err(Fail::snapshot("基线既没有 tiers 也没有 views，认不出格式"))
}

fn has_key_dict(data: &Json, key: &str) -> bool {
    match data {
        Json::Object(rows) => has_key(rows, key),
        _ => false,
    }
}

/// `dict.setdefault(k, v)`：已有键（哪怕是 `null`）就不动。
fn set_default(rows: &mut Vec<(String, Json)>, key: &str, value: Json) {
    if !has_key(rows, key) {
        rows.push((key.to_string(), value));
    }
}

/// `dict[k] = v`：覆盖已有键并保位，没有就追加。
fn set_value(rows: &mut Vec<(String, Json)>, key: &str, value: Json) {
    match rows.iter_mut().find(|(k, _)| k == key) {
        Some(slot) => slot.1 = value,
        None => rows.push((key.to_string(), value)),
    }
}

fn wrap(tiers: Vec<(String, Json)>) -> Json {
    Json::Object(vec![
        ("version".to_string(), Json::Int(CURRENT_VERSION)),
        ("tiers".to_string(), Json::Object(tiers)),
    ])
}

fn json_min_parse(text: &str) -> Result<Json, String> {
    crate::json_min::parse(text)
}

/// `write_json`：建齐父目录、缩进两格、键排序、非 ASCII 原样、结尾一个换行。
fn write_json(value: &Json, path: &Path) -> GResult<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        if let Err(err) = std::fs::create_dir_all(parent) {
            return Err(Fail::shape(format!("建不了 {}：{err}", parent.display())));
        }
    }
    if let Err(err) = std::fs::write(path, json_dump_value(value)) {
        return Err(Fail::shape(format!("写不了 {}：{err}", path.display())));
    }
    Ok(())
}

fn read_measured(path: &Path) -> GResult<Json> {
    let text = py_read_text(path).map_err(|err| {
        if err.kind() == std::io::ErrorKind::InvalidData {
            Fail::shape(format!("比对输入不是 UTF-8：{}", path.display()))
        } else {
            Fail::snapshot(format!("读不到比对输入：{}", py_os_error(path, &err)))
        }
    })?;
    json_min_parse(&text).map_err(|err| Fail::snapshot(format!("读不到比对输入：{err}")))
}

// ── 四个命令层 ────────────────────────────────────────────────────────────────

fn run_collect(
    probe: &Path,
    out_path: &Path,
    tier: &str,
    viewport: &str,
    tolerance: f64,
    width_free: &[String],
) -> Out {
    let text = match py_read_text(probe) {
        Ok(t) => t,
        Err(err) if err.kind() == std::io::ErrorKind::InvalidData => {
            return Out::err(1, format!("❌ 探针输出不是 UTF-8：{}", probe.display()))
        }
        Err(err) => return Out::err(2, format!("读不到探针输出：{}", py_os_error(probe, &err))),
    };
    let data = match collect(&text, width_free, tier, viewport, tolerance) {
        Ok(d) => d,
        Err(f) => return Out::fail(f),
    };
    if let Err(f) = write_json(&data, out_path) {
        return Out::fail(f);
    }
    let views = match data.get("views") {
        Some(Json::Object(rows)) => rows.clone(),
        _ => Vec::new(),
    };
    let total: usize = views
        .iter()
        .map(|(_, v)| match v {
            Json::Object(rows) => rows.len(),
            _ => 0,
        })
        .sum();
    let skipped = match data.get("skipped") {
        Some(Json::Object(rows)) => rows.len(),
        _ => 0,
    };
    Out::ok(vec![format!(
        "收集完成：档 {tier}，{} 个视图 / {total} 条尺寸，跳过 {skipped} 个视图 → {}",
        views.len(),
        out_path.display()
    )])
}

fn run_diff(baseline: &Path, measured_path: &Path, tolerance: f64, loose: bool) -> Out {
    let measured = match read_measured(measured_path).and_then(|m| {
        if m.is_dict() {
            Ok(m)
        } else {
            Err(Fail::shape(
                "实测快照顶层不是对象，python 在这里抛 AttributeError",
            ))
        }
    }) {
        Ok(m) => m,
        Err(f) => return Out::fail(f),
    };
    let (tiers, was_legacy) = match load_baseline(baseline) {
        Ok(v) => v,
        Err(f) => return Out::fail(f),
    };

    let tier = match measured.get("tier") {
        Some(v) => show(v),
        None => String::new(),
    };
    if tier.is_empty() {
        return Out::err(2, "❌ 实测快照没有档位（tier 字段）");
    }
    let idx = match tiers.iter().position(|(k, _)| *k == tier) {
        Some(i) => i,
        None => {
            let keys = sorted_unique(tiers.iter().map(|(k, _)| k.clone()));
            let listed = if keys.is_empty() {
                "无".to_string()
            } else {
                join_and(&keys)
            };
            return Out::err(
                2,
                format!(
                    "❌ 基线里没有 {tier} 这一档（有：{listed}）：这一档还没建基线，\
先 bash scripts/ui-geom.sh --update --tier {tier}"
                ),
            );
        }
    };
    let base = match &tiers[idx].1 {
        Json::Object(rows) => rows.clone(),
        other => {
            return Out::fail(Fail::shape(format!(
                "基线档 {tier} 不是对象（拿到 {}）",
                other.type_name()
            )))
        }
    };

    if !same_ruler(lookup(&base, "version"), measured.get("version")) {
        return Out::err(
            2,
            format!(
                "❌ 两份快照的 version 不同（{} vs {}），格式变了要重新生成基线",
                show_opt(lookup(&base, "version")),
                show_opt(measured.get("version"))
            ),
        );
    }
    if !same_ruler(lookup(&base, "tier"), Some(&Json::Str(tier.clone()))) {
        return Out::err(
            2,
            format!(
                "❌ 基线档位记为 {}，实测是 {}",
                show_repr_opt(lookup(&base, "tier")),
                py_repr(&tier)
            ),
        );
    }
    if !same_ruler(lookup(&base, "viewport"), measured.get("viewport")) {
        return Out::err(
            2,
            format!(
                "❌ 视口不同（{} vs {}）：换尺子就要重新生成基线",
                show_opt(lookup(&base, "viewport")),
                show_opt(measured.get("viewport"))
            ),
        );
    }
    // 基线里记着这一档该用的容差；显式 --tolerance 是人工换尺子，放行但要把
    // 输出里的容差说清楚（下面每条差异都带着它）。
    let base_tol = match lookup(&base, "tolerance")
        .or_else(|| measured.get("tolerance"))
        .map(as_tolerance_value)
    {
        Some(Ok(v)) => v,
        Some(Err(f)) => return Out::fail(f),
        None => tolerance,
    };
    if !loose && (base_tol - tolerance).abs() > TOL_EPS {
        return Out::err(
            2,
            format!(
                "❌ 容差不同（基线 {} vs 本次 {}）：同一档要用同一把尺子；确认要换就加 --loose-tolerance",
                show_opt(lookup(&base, "tolerance")),
                show(&Json::Float(tolerance))
            ),
        );
    }

    let changes = match diff_snapshots(&Json::Object(base.clone()), &measured, tolerance) {
        Ok(c) => c,
        Err(f) => return Out::fail(f),
    };
    let skipped = match measured.get("skipped") {
        Some(Json::Object(rows)) => rows.len(),
        _ => 0,
    };
    let skip_note = if skipped > 0 {
        format!("，跳过 {skipped} 个视图")
    } else {
        String::new()
    };
    let stale = if was_legacy {
        "（基线是旧单档结构，跑一次 --update 换成容器）"
    } else {
        ""
    };
    let tol_text = show(&Json::Float(tolerance));
    if changes.is_empty() {
        let views = match lookup(&base, "views") {
            Some(Json::Object(rows)) => rows.clone(),
            _ => Vec::new(),
        };
        let total: usize = views
            .iter()
            .map(|(_, v)| match v {
                Json::Object(rows) => rows.len(),
                _ => 0,
            })
            .sum();
        return Out::ok(vec![format!(
            "✅ 档 {tier} 布局几何一致：{} 个视图 / {total} 条尺寸，视口 {}，容差 {tol_text}px{skip_note}{stale}",
            views.len(),
            show_opt(lookup(&base, "viewport"))
        )]);
    }
    let mut lines = vec![format!(
        "❌ 档 {tier} 有 {} 处超容差变化（容差 {tol_text}px{skip_note}）：",
        changes.len()
    )];
    lines.extend(changes.iter().map(|c| format!("  - {c}")));
    lines.push(String::new());
    lines.push(format!(
        "改对了就 bash scripts/ui-geom.sh --update --tier {tier} 重写这一档，并在提交里说明为什么。"
    ));
    lines.push("改坏了就改回去——基线只在人工确认过的形态上前进。".to_string());
    Out {
        code: 1,
        stdout: lines,
        stderr: Vec::new(),
    }
}

/// `--migrate`：读旧基线、补上档位表里的容差、写进多档容器。
fn run_migrate(baseline: &Path, out_path: &Path, pairs: &[(String, f64)]) -> Out {
    let (mut tiers, _) = match load_baseline(baseline) {
        Ok(v) => v,
        Err(f) => return Out::fail(f),
    };
    for (key, snap) in tiers.iter_mut() {
        let entries = match snap {
            Json::Object(rows) => rows,
            other => {
                return Out::fail(Fail::shape(format!(
                    "基线档 {key} 不是对象（拿到 {}）",
                    other.type_name()
                )))
            }
        };
        // 旧基线没记过容差：按当前档位表补上，别让 diff 拿默认值猜。
        if let Some((_, tol)) = pairs.iter().find(|(k, _)| k == key) {
            set_default(entries, "tolerance", Json::Float(*tol));
        }
        set_default(entries, "tier", Json::Str(key.clone()));
        set_default(entries, "skipped", Json::Object(Vec::new()));
    }
    if let Err(f) = write_json(&wrap(tiers.clone()), out_path) {
        return Out::fail(f);
    }
    let keys = sorted_unique(tiers.iter().map(|(k, _)| k.clone()));
    Out::ok(vec![format!(
        "迁移了 {} 档：{}",
        keys.len(),
        join_and(&keys)
    )])
}

/// `--update`：只替换本次量到的档，其余档原样搬过去。
///
/// `--update --tier 820` 不许把 1280 的人工确认值一起抹掉。基线在内存里先升级，落盘用
/// 临时文件再改名，写失败不留半个文件。
fn run_update(baseline: &Path, measured_dir: &Path, want: &[String]) -> Out {
    let mut tiers: Vec<(String, Json)> = if baseline.is_file() {
        match load_baseline(baseline) {
            Ok((t, _)) => t,
            Err(f) => return Out::fail(f),
        }
    } else {
        Vec::new()
    };
    let kept = tiers.len();
    for w in want {
        let path = measured_dir.join(format!("geom-{w}.json"));
        let snap = match read_measured(&path) {
            Ok(s) => s,
            Err(f) => return Out::fail(f),
        };
        set_value(&mut tiers, w, snap);
    }
    let name = baseline
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let parent = baseline.parent().unwrap_or(Path::new("."));
    let tmp = parent.join(format!("{name}.tmp"));
    if let Err(f) = write_json(&wrap(tiers.clone()), &tmp) {
        return Out::fail(f);
    }
    if let Err(err) = std::fs::rename(&tmp, baseline) {
        let _ = std::fs::remove_file(&tmp);
        return Out::err(1, format!("❌ 换不掉 {}：{err}", baseline.display()));
    }
    // 不去重：python 那里写的是 `'、'.join(sorted(want))`，传两遍 `--tier 1280` 就会看到
    // 两个 1280——那是一次用法错误，文案不该替它圆场。条数同理取 `want.len()`。
    let mut listed = want.to_vec();
    listed.sort();
    Out::ok(vec![
        format!(
            "已重写基线（{} 档：{}；保留 {kept} 档）：{}",
            want.len(),
            join_and(&listed),
            baseline.display()
        ),
        "提交前请逐条看一眼差异——基线只在人工确认过的形态上前进。".to_string(),
    ])
}

// ── CLI ─────────────────────────────────────────────────────────────────────

pub fn cli(op: &str, argv: &[String]) -> u8 {
    let (allowed, switches): (&[&str], &[&str]) = match op {
        "geom-collect" => (
            &[
                "probe",
                "out",
                "tier",
                "viewport",
                "tolerance",
                "width-free",
            ],
            &[],
        ),
        "geom-diff" => (&["baseline", "measured", "tolerance"], &["loose-tolerance"]),
        "geom-migrate" => (&["baseline", "out", "tier-tolerance"], &[]),
        "geom-update" => (&["baseline", "measured-dir", "tiers"], &[]),
        _ => (&[], &[]),
    };
    let parsed = match crate::parse(argv, allowed, switches) {
        Ok(p) => p,
        Err(err) => {
            eprintln!("{err}\n  {}", hint(op));
            return 2;
        }
    };
    let out = dispatch(op, &parsed);
    for line in out.stdout {
        println!("{line}");
    }
    for line in out.stderr {
        eprintln!("{line}");
    }
    out.code.max(0) as u8
}

fn dispatch(op: &str, parsed: &crate::Parsed) -> Out {
    let need = |names: &[&str]| -> Option<Out> {
        for key in names {
            if !parsed.flags.contains_key(*key) {
                return Some(Out::err(2, format!("{op} 需要 --{key}")));
            }
        }
        None
    };
    match op {
        "geom-selftest" => selftest(),
        "geom-collect" => {
            if let Some(bad) = need(&["probe", "out", "tier", "viewport"]) {
                return bad;
            }
            let tolerance = match tolerance_of(parsed) {
                Ok(t) => t,
                Err(out) => return out,
            };
            // `--width-free a,b`：逗号分隔，空段丢掉（python 侧写作
            // `tuple(s for s in v.split(",") if s)`）。按空白切会把四个选择器当成一个，
            // 于是「行内元素豁免宽度」整条静默失效——它只在字体度量漂移的那台机器上才红。
            let wf = match parsed.flags.get("width-free") {
                Some(v) => v
                    .split(',')
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
                    .collect::<Vec<String>>(),
                None => Vec::new(),
            };
            run_collect(
                Path::new(parsed.flags.get("probe").map(String::as_str).unwrap_or("")),
                Path::new(parsed.flags.get("out").map(String::as_str).unwrap_or("")),
                parsed.flags.get("tier").map(String::as_str).unwrap_or(""),
                parsed
                    .flags
                    .get("viewport")
                    .map(String::as_str)
                    .unwrap_or(""),
                tolerance,
                &wf,
            )
        }
        "geom-diff" => {
            if let Some(bad) = need(&["baseline", "measured"]) {
                return bad;
            }
            let tolerance = match tolerance_of(parsed) {
                Ok(t) => t,
                Err(out) => return out,
            };
            run_diff(
                Path::new(
                    parsed
                        .flags
                        .get("baseline")
                        .map(String::as_str)
                        .unwrap_or(""),
                ),
                Path::new(
                    parsed
                        .flags
                        .get("measured")
                        .map(String::as_str)
                        .unwrap_or(""),
                ),
                tolerance,
                parsed.has("loose-tolerance"),
            )
        }
        "geom-migrate" => {
            if let Some(bad) = need(&["baseline", "out"]) {
                return bad;
            }
            let mut pairs: Vec<(String, f64)> = Vec::new();
            if let Some(spec) = parsed.flags.get("tier-tolerance") {
                for item in py_split(spec) {
                    let Some((k, v)) = item.split_once(':') else {
                        return Out::err(2, format!("档位容差写法要 档:小数，拿到 {item}"));
                    };
                    match py_float(v) {
                        Some(f) => pairs.push((k.to_string(), f)),
                        None => return Out::err(2, format!("--tolerance 需要一个小数（{v}）")),
                    }
                }
            }
            run_migrate(
                Path::new(
                    parsed
                        .flags
                        .get("baseline")
                        .map(String::as_str)
                        .unwrap_or(""),
                ),
                Path::new(parsed.flags.get("out").map(String::as_str).unwrap_or("")),
                &pairs,
            )
        }
        "geom-update" => {
            if let Some(bad) = need(&["baseline", "measured-dir", "tiers"]) {
                return bad;
            }
            let want: Vec<String> =
                py_split(parsed.flags.get("tiers").map(String::as_str).unwrap_or(""))
                    .into_iter()
                    .map(String::from)
                    .collect();
            run_update(
                Path::new(
                    parsed
                        .flags
                        .get("baseline")
                        .map(String::as_str)
                        .unwrap_or(""),
                ),
                Path::new(
                    parsed
                        .flags
                        .get("measured-dir")
                        .map(String::as_str)
                        .unwrap_or(""),
                ),
                &want,
            )
        }
        other => Out::err(2, format!("❌ 未识别的几何子命令：{other}")),
    }
}

fn tolerance_of(parsed: &crate::Parsed) -> Result<f64, Out> {
    match parsed.flags.get("tolerance") {
        Some(v) => py_float(v).ok_or_else(|| Out::err(2, "--tolerance 需要一个小数")),
        None => Ok(DEFAULT_TOLERANCE),
    }
}

fn hint(op: &str) -> &'static str {
    match op {
        "geom-collect" => {
            "assay-gates geom-collect --probe <文件> --out <文件> --tier <档> --viewport <WxH> [--tolerance 0.5] [--width-free a,b]"
        }
        "geom-diff" => {
            "assay-gates geom-diff --baseline <文件> --measured <文件> [--tolerance 0.5] [--loose-tolerance]"
        }
        "geom-migrate" => {
            "assay-gates geom-migrate --baseline <旧文件> --out <新文件> [--tier-tolerance \"1280:0.5 820:0.8\"]"
        }
        "geom-update" => {
            "assay-gates geom-update --baseline <文件> --measured-dir <目录> --tiers \"1280 820\""
        }
        _ => "assay-gates geom-selftest",
    }
}

// ── selftest ────────────────────────────────────────────────────────────────
//
// 假数据刻意写成和真探针同一种形状：如果 `collect` 收的格式与 `ui-geom.sh` 打的输出漂了，
// 这里先红，而不是等到某天真跑起来才发现一条也读不到。（这段理由随原脚本一起搬过来。）

const PROBE_OK: &str = "\
VIEW=list
GEO|.wrap|1|1180.0|15.0|25.5|0.0|24.0|0.0|24.0|0.0|0.0|0.0|0.0
GEO|.topbar|1|1124.0|15.0|25.5|12.0|0.0|12.0|0.0|0.0|8.0|1.0|0.0
GEO|.chip|3|38.0|11.0|18.7|2.0|8.0|2.0|8.0|0.0|0.0|1.0|6.0
GEO|.deptcard|0|0.0|0.0|-1.0|0.0|0.0|0.0|0.0|0.0|0.0|0.0|0.0
===== DONE
VIEW=depts
GEO|.wrap|1|1180.0|15.0|25.5|0.0|24.0|0.0|24.0|0.0|0.0|0.0|0.0
GEO|.deptcard|12|273.5|15.0|25.5|12.0|12.0|12.0|12.0|0.0|0.0|1.0|10.0
===== DONE
";

// 窄档：`depts` 整页在 390 下还没做完，探针明确说跳过。
const PROBE_SKIP: &str = "\
VIEW=list
GEO|.wrap|1|342.0|15.0|25.5|0.0|12.0|0.0|12.0|0.0|0.0|0.0|0.0
===== DONE
VIEW=depts
SKIP=depts|窄屏下部门卡片整段收起
===== DONE
";

/// 七条「必须当场报错、不能安静漏一条」的坏探针。
const BAD_PROBES: [(&str, &str); 7] = [
    ("VIEW=list\nGEO|.wrap|1|1180.0\n", "列数不够"),
    (
        "VIEW=list\nGEO|.wrap|1|1180.0|15.0|25.5|0.0|24.0|0.0|24.0|0.0|0.0|0.0|0.0|0.0\n",
        "列数过多",
    ),
    ("GEO|.wrap|1|1|1|1|1|1|1|1|1|1|1|1\n", "GEO 在 VIEW 之前"),
    ("VIEW=list\nERROR=iframe 文档不可读\n", "页面报错"),
    ("VIEW=list\nGEO|.wrap|x|1|1|1|1|1|1|1|1|1|1|1\n", "非数字"),
    ("VIEW=list\n", "视图只有名字、一条也没量"),
    ("SKIP=list|早于任何视图\n", "SKIP 在 VIEW 之前"),
];

/// 自测用的豁免清单。真值只在 `ui-geom.sh` 的 `WIDTH_FREE` 里（唯一来源），这里取一项是为了
/// 考「豁免有没有进 JSON、宽度豁免生不生效」，不是考清单内容——抄一整份清单进来自测，
/// 就是给那条唯一来源偷偷添第二个副本。
fn width_free() -> Vec<String> {
    vec![".chip".to_string()]
}

fn sample(tier: &str, text: &str) -> Json {
    collect(
        text,
        &width_free(),
        tier,
        &format!("{tier}x900"),
        DEFAULT_TOLERANCE,
    )
    .expect("自测样本必须收得下")
}

fn jstr(s: &str) -> Json {
    Json::Str(s.to_string())
}

fn jlist<S: AsRef<str>>(items: &[S]) -> Json {
    Json::Array(items.iter().map(|s| jstr(s.as_ref())).collect())
}

/// 只有 `views` 一个键的实测快照——python 侧写作 `{"views": moved}`。
fn only_views(views: Json) -> Json {
    Json::Object(vec![("views".to_string(), views)])
}

/// `sorted(dict)`：键按码点序排好。视图名、跳过名、档位名三处都是这一件事。
fn sorted_names(rows: &[(String, Json)]) -> Json {
    jlist(&sorted_unique(rows.iter().map(|(k, _)| k.clone())))
}

/// 取对象层。自测路径都是照着样本写的，走到非对象上就是自测自己错了——这里直接 panic，
/// 而不是给出一个「期望 / 实际」都看不出错在哪里的空表。
fn rows_of(value: &Json) -> Vec<(String, Json)> {
    match value {
        Json::Object(rows) => rows.clone(),
        other => panic!("自测路径上的 {} 不是对象", other.type_name()),
    }
}

fn get_path<'a>(root: &'a Json, path: &[&str]) -> Option<&'a Json> {
    let (head, rest) = path.split_first()?;
    let child = root.get(head)?;
    if rest.is_empty() {
        Some(child)
    } else {
        get_path(child, rest)
    }
}

/// 取值；路径不通给 `Null`（python 那里是 KeyError，但自测的路径都是照着样本写的，
/// 真不通时报「期望 X，实际 None」比 panic 更好定位）。
fn fetch(root: &Json, path: &[&str]) -> Json {
    get_path(root, path).cloned().unwrap_or(Json::Null)
}

/// 深拷贝后改一格（python 侧写作 `json.loads(json.dumps(views))` 再赋值）。
fn set_path(root: &Json, path: &[&str], value: Json) -> Json {
    let mut out = root.clone();
    set_in(&mut out, path, value);
    out
}

fn set_in(node: &mut Json, path: &[&str], value: Json) {
    let (head, rest) = path.split_first().expect("自测路径不能是空的");
    let Json::Object(rows) = node else {
        panic!("自测路径上的 {head} 不是对象");
    };
    if rest.is_empty() {
        set_value(rows, head, value);
        return;
    }
    let Some(child) = rows
        .iter_mut()
        .find(|(k, _)| k == head)
        .map(|slot| &mut slot.1)
    else {
        panic!("自测路径少了键 {head}");
    };
    set_in(child, rest, value);
}

/// `del partial["depts"]` / `del missing["list"][".topbar"]`：沿路径走到倒数第二层，删掉最后一格。
///
/// 键不存在直接 panic：python 那里是 KeyError（自测会连同整条崩掉），而静默删失败会把
/// 「少一个视图判红」那组测成「两边都没这个视图」——假绿。
fn del_path(root: &Json, path: &[&str]) -> Json {
    let mut out = root.clone();
    let (last, parents) = path.split_last().expect("自测路径不能是空的");
    let mut node = &mut out;
    for key in parents {
        let Json::Object(rows) = node else {
            panic!("自测路径上的 {key} 不是对象");
        };
        let Some(child) = rows.iter_mut().find(|(k, _)| k == key).map(|s| &mut s.1) else {
            panic!("自测路径少了键 {key}");
        };
        node = child;
    }
    let Json::Object(rows) = node else {
        panic!("自测删除点不是对象");
    };
    let before = rows.len();
    rows.retain(|(k, _)| k != last);
    assert_eq!(rows.len(), before - 1, "自测删除点没有键 {last}");
    out
}

/// 自测用的相等：标量沿用 [`same_ruler`] 的 `int` / `float` 互比（python 的 `1124 == 1124.0`），
/// 容器比序列化后的字节。不另写一份递归深比较：`json_dump_value` 已经把键排好序，两份容器
/// 字节相同就是 python `==` 要说的那件事，而「旧基线的数一条不丢」本来就该是逐字节的事。
fn eq_side(a: &Json, b: &Json) -> bool {
    match (a, b) {
        (Json::Array(_), Json::Array(_)) | (Json::Object(_), Json::Object(_)) => {
            json_dump_value(a) == json_dump_value(b)
        }
        _ => same_ruler(Some(a), Some(b)),
    }
}

/// python 的 `check(label, got, want)`：不等就记一条「期望 …，实际 …」。
fn check(failures: &mut Vec<String>, label: &str, got: Json, want: Json) {
    if !eq_side(&got, &want) {
        failures.push(format!(
            "{label}：期望 {}，实际 {}",
            show_repr(&want),
            show_repr(&got)
        ));
    }
}

fn check_bytes(failures: &mut Vec<String>, label: &str, got: &[u8], want: &[u8]) {
    let to = |b: &[u8]| Json::Str(String::from_utf8_lossy(b).into_owned());
    check(failures, label, to(got), to(want));
}

fn diff_json(baseline: &Json, measured: &Json, tolerance: f64) -> Json {
    let changes = match diff_snapshots(baseline, measured, tolerance) {
        Ok(c) => c,
        Err(f) => panic!(
            "自测的两份快照不该有形状错：{}",
            f.into_out().stderr.join("\n")
        ),
    };
    Json::Array(changes.into_iter().map(Json::Str).collect())
}

fn changes_of(baseline: &Json, measured: &Json, tolerance: f64) -> Vec<String> {
    match diff_snapshots(baseline, measured, tolerance) {
        Ok(c) => c,
        Err(f) => panic!(
            "自测的两份快照不该有形状错：{}",
            f.into_out().stderr.join("\n")
        ),
    }
}

/// 第 13 组：走完整的命令层（解析参数 → `dispatch`）拿退出码，而不是直接调 `run_diff`。
/// python 那里是 `main(argv)`，同样包含参数解析——「换尺子要退 2」这条判据住在命令层，
/// 绕过入口的断言考不到它。
fn diff_exit(
    dir: &crate::TempDir,
    base_obj: &Json,
    meas_obj: &Json,
    tol: f64,
    loose: bool,
    key: &str,
) -> i32 {
    let b = dir.join("cmd-b.json");
    let m = dir.join("cmd-m.json");
    write_json(&wrap(vec![(key.to_string(), base_obj.clone())]), &b).expect("写临时基线应成功");
    write_json(meas_obj, &m).expect("写临时实测应成功");
    let mut argv: Vec<String> = vec![
        "--baseline".to_string(),
        b.display().to_string(),
        "--measured".to_string(),
        m.display().to_string(),
        "--tolerance".to_string(),
        show(&Json::Float(tol)),
    ];
    if loose {
        argv.push("--loose-tolerance".to_string());
    }
    let parsed = crate::parse(
        &argv,
        &["baseline", "measured", "tolerance"],
        &["loose-tolerance"],
    )
    .expect("自测拼的参数必须合法");
    dispatch("geom-diff", &parsed).code
}

fn selftest() -> Out {
    let mut failures: Vec<String> = Vec::new();
    let empty = || Json::Array(Vec::new());

    // 1. collect 收得下真探针的形状，且 -1 与 0 分得开。
    let snap = sample("1280", PROBE_OK);
    let views = fetch(&snap, &["views"]);
    check(
        &mut failures,
        "视图个数",
        sorted_names(&rows_of(&views)),
        jlist(&["depts", "list"]),
    );
    check(
        &mut failures,
        "list .topbar 宽度",
        fetch(&views, &["list", ".topbar", "w"]),
        Json::Float(1124.0),
    );
    check(
        &mut failures,
        "list .deptcard 命中数",
        fetch(&views, &["list", ".deptcard", "count"]),
        Json::Int(0),
    );
    check(
        &mut failures,
        "未定行高记 -1 而不是 0",
        fetch(&views, &["list", ".deptcard", "lh"]),
        Json::Float(-1.0),
    );
    check(
        &mut failures,
        "width_free 进了 JSON",
        fetch(&snap, &["width_free"]),
        jlist(&[".chip"]),
    );
    check(
        &mut failures,
        "档位进 JSON",
        fetch(&snap, &["tier"]),
        jstr("1280"),
    );

    let base = snap.clone();

    // 2. 行不合规要当场报错，不能安静地漏一条。
    for (bad, why) in BAD_PROBES {
        match collect(bad, &[], "", "", DEFAULT_TOLERANCE) {
            Err(Fail::Probe(_)) => {}
            Err(other) => failures.push(format!(
                "collect 拒绝「{why}」的方式不对（不是探针错）：{}",
                other.into_out().stderr.join("\n")
            )),
            Ok(_) => failures.push(format!("collect 应该拒绝「{why}」，却收下了")),
        }
    }

    // 3. 同一份数据自比必须干净。
    check(
        &mut failures,
        "自比无差异",
        diff_json(&base, &base, 0.5),
        empty(),
    );

    // 4. 改小 .wrap 的 max-width 要判红——这正是任务 accept 里那一条。
    let moved = set_path(&views, &["list", ".wrap", "w"], Json::Float(900.0));
    let changes = changes_of(&base, &only_views(moved), 0.5);
    check(
        &mut failures,
        "改小 .wrap 判红条数",
        Json::Int(changes.len() as i64),
        Json::Int(1),
    );
    if let Some(first) = changes.first() {
        if !first.contains('w') {
            failures.push(format!("差异没说清是哪个字段：{first}"));
        }
    }

    // 5. 行内元素的宽度变化不报（`.chip` 在 width_free 里），但它的内边距变化要报。
    let chip_w = set_path(&views, &["list", ".chip", "w"], Json::Float(999.0));
    check(
        &mut failures,
        "行内元素宽度不报",
        diff_json(&base, &only_views(chip_w), 0.5),
        empty(),
    );
    let chip_pad = set_path(&views, &["list", ".chip", "pl"], Json::Float(12.0));
    check(
        &mut failures,
        "行内元素内边距要报",
        Json::Int(changes_of(&base, &only_views(chip_pad), 0.5).len() as i64),
        Json::Int(1),
    );

    // 6. 命中数变化不报（数据多一条不是布局回归）……
    let gained = set_path(&views, &["list", ".chip", "count"], Json::Int(40));
    check(
        &mut failures,
        "命中数变化不报",
        diff_json(&base, &only_views(gained), 0.5),
        empty(),
    );
    // ……但元素整个消失要报，而且除了归零的尺寸还要有一个人话提示。
    let mut gone = views.clone();
    for field in FIELDS {
        set_in(&mut gone, &["list", ".topbar", field], Json::Int(0));
    }
    let changes = changes_of(&base, &only_views(gone), 0.5);
    if !changes.iter().any(|c| c.contains("不见了")) {
        let shown: Vec<String> = changes.iter().map(|c| py_repr(c)).collect();
        failures.push(format!("元素消失没有补人话提示：{}", py_repr_list(&shown)));
    }

    // 7. 容差之内放过、之外判红（0.4 放过、0.6 判红，容差 0.5）。
    let nudged = set_path(&views, &["list", ".wrap", "w"], Json::Float(1180.4));
    check(
        &mut failures,
        "容差内不报",
        diff_json(&base, &only_views(nudged.clone()), 0.5),
        empty(),
    );
    let nudged = set_path(&nudged, &["list", ".wrap", "w"], Json::Float(1180.6));
    check(
        &mut failures,
        "容差外报一条",
        Json::Int(changes_of(&base, &only_views(nudged), 0.5).len() as i64),
        Json::Int(1),
    );

    // 8. 视图或元素消失要判红：静默少量一个视图，等于悄悄放行它。
    let partial = del_path(&views, &["depts"]);
    check(
        &mut failures,
        "少一个视图判红",
        Json::Int(changes_of(&base, &only_views(partial), 0.5).len() as i64),
        Json::Int(1),
    );
    let missing = del_path(&views, &["list", ".topbar"]);
    check(
        &mut failures,
        "少一个选择器判红",
        Json::Int(changes_of(&base, &only_views(missing), 0.5).len() as i64),
        Json::Int(1),
    );
    let extra = set_path(
        &views,
        &["list", ".brand"],
        fetch(&views, &["list", ".topbar"]),
    );
    check(
        &mut failures,
        "多一个选择器判红",
        Json::Int(changes_of(&base, &only_views(extra), 0.5).len() as i64),
        Json::Int(1),
    );

    // 9. 跳过：两侧都跳过不报；基线量到过、现在跳过要报；基线跳过、现在量到要报。
    let skip_snap = sample("390", PROBE_SKIP);
    check(
        &mut failures,
        "跳过只记名字、不进 views",
        sorted_names(&rows_of(&fetch(&skip_snap, &["skipped"]))),
        jlist(&["depts"]),
    );
    check(
        &mut failures,
        "跳过原因原样保留",
        fetch(&skip_snap, &["skipped", "depts"]),
        jstr("窄屏下部门卡片整段收起"),
    );
    let both = Json::Object(vec![
        (
            "views".to_string(),
            Json::Object(vec![(
                "list".to_string(),
                fetch(&skip_snap, &["views", "list"]),
            )]),
        ),
        (
            "skipped".to_string(),
            Json::Object(vec![("depts".to_string(), jstr("窄屏下部门卡片整段收起"))]),
        ),
    ]);
    check(
        &mut failures,
        "两侧都跳过不报",
        diff_json(&both, &both, 0.5),
        empty(),
    );
    let was_measured = Json::Object(vec![
        ("views".to_string(), views.clone()),
        ("skipped".to_string(), Json::Object(Vec::new())),
    ]);
    let skips = changes_of(&was_measured, &skip_snap, 0.5);
    check(
        &mut failures,
        "基线量到过、本档跳过要报",
        Json::Bool(!skips.is_empty()),
        Json::Bool(true),
    );
    if !skips.iter().any(|c| c.contains("本档跳过")) {
        failures.push("跳过没有说清是这一档少了它".to_string());
    }
    if !changes_of(&skip_snap, &was_measured, 0.5)
        .iter()
        .any(|c| c.contains("现在量到了"))
    {
        failures.push("基线跳过、现在量到，没有提示前进基线".to_string());
    }

    // 10. 每档容差独立：同一处 1.2px 在 0.5 档红、在 1.5 档过。
    let wide = set_path(&views, &["list", ".wrap", "w"], Json::Float(1181.2));
    check(
        &mut failures,
        "0.5 档 1.2px 判红",
        Json::Int(changes_of(&base, &only_views(wide.clone()), 0.5).len() as i64),
        Json::Int(1),
    );
    check(
        &mut failures,
        "1.5 档 1.2px 放过",
        diff_json(&base, &only_views(wide), 1.5),
        empty(),
    );

    selftest_legacy(&mut failures, &views, &base);
    selftest_commands(&mut failures, &base);

    if failures.is_empty() {
        Out::ok(vec![
            "✅ 自测通过：collect 收得下探针输出与跳过；diff 判得出改小、消失与新增，\
且不会被行内宽度或数据条数带偏；每档容差独立；旧单档基线升级后一条不丢、可重复。"
                .to_string(),
        ])
    } else {
        let mut stderr: Vec<String> = failures.iter().map(|f| format!("❌ {f}")).collect();
        stderr.push(format!("❌ 自测失败：{} 项", failures.len()));
        Out {
            code: 1,
            stdout: Vec::new(),
            stderr,
        }
    }
}

/// 11–12 组：旧单档基线升得上去、数据一条不丢、认不出的结构要拒。
///
/// 单独一个函数是因为它要落临时文件（`load_baseline` 读的是路径而不是内存里的 dict），
/// 而 `TempDir` 的 `Drop` 必须发生在这一组断言之后。
fn selftest_legacy(failures: &mut Vec<String>, views: &Json, base: &Json) {
    let tmp = crate::TempDir::new("geom-legacy");
    let legacy = Json::Object(vec![
        ("version".to_string(), Json::Int(LEGACY_VERSION)),
        ("viewport".to_string(), jstr("1280x900")),
        ("width_free".to_string(), jlist(&[".chip"])),
        ("views".to_string(), views.clone()),
    ]);
    let old = tmp.join("b.json");
    write_json(&legacy, &old).expect("写旧基线应成功");
    let (tiers, was_legacy) = load_baseline(&old).expect("旧基线要升得上去");
    check(
        failures,
        "旧基线被认成 legacy",
        Json::Bool(was_legacy),
        Json::Bool(true),
    );
    check(
        failures,
        "旧基线只落在 1280 一档",
        sorted_names(&tiers),
        jlist(&["1280"]),
    );
    let snap = lookup(&tiers, "1280").cloned().expect("档位键就是 1280");
    check(
        failures,
        "旧基线的数一条不丢",
        fetch(&snap, &["views"]),
        views.clone(),
    );
    check(
        failures,
        "旧基线带上档位键",
        fetch(&snap, &["tier"]),
        jstr("1280"),
    );
    check(
        failures,
        "旧基线补上空 skipped",
        fetch(&snap, &["skipped"]),
        Json::Object(Vec::new()),
    );
    check(
        failures,
        "升级后版本是 2",
        fetch(&snap, &["version"]),
        Json::Int(CURRENT_VERSION),
    );

    let up = tmp.join("u.json");
    write_json(&wrap(tiers), &up).expect("写升级结果应成功");
    let first = std::fs::read(&up).expect("升级结果应读得回来");
    let (again, _) = load_baseline(&up).expect("升级结果要能再读一次");
    write_json(&wrap(again.clone()), &up).expect("重写升级结果应成功");
    check_bytes(
        failures,
        "升级幂等（第二次逐字节相同）",
        &std::fs::read(&up).expect("升级结果应再读一次"),
        &first,
    );
    let up_snap = lookup(&again, "1280").cloned().expect("档位键还是 1280");
    check(
        failures,
        "升级后的档仍能直接比",
        diff_json(&up_snap, base, 0.5),
        Json::Array(Vec::new()),
    );

    // 12. 认不出的结构要拒，不要猜。
    for (obj, why) in bad_baselines(views) {
        let bad = tmp.join("bad.json");
        write_json(&obj, &bad).expect("写坏基线应成功");
        match load_baseline(&bad) {
            Err(Fail::Snapshot(_)) => {}
            Err(other) => failures.push(format!(
                "load_baseline 拒绝「{why}」的方式不对（不是快照错）：{}",
                other.into_out().stderr.join("\n")
            )),
            Ok(_) => failures.push(format!("load_baseline 应该拒绝「{why}」，却收下了")),
        }
    }
}

fn bad_baselines(views: &Json) -> Vec<(Json, &'static str)> {
    vec![
        (
            Json::Object(vec![("tiers".to_string(), Json::Object(Vec::new()))]),
            "tiers 空对象",
        ),
        (
            Json::Object(vec![("zork".to_string(), Json::Int(1))]),
            "既没有 tiers 也没有 views",
        ),
        (
            Json::Object(vec![
                ("version".to_string(), Json::Int(CURRENT_VERSION)),
                ("views".to_string(), views.clone()),
            ]),
            "有 views 却顶着容器版本",
        ),
        (
            Json::Object(vec![
                ("version".to_string(), Json::Int(LEGACY_VERSION)),
                ("viewport".to_string(), jstr("宽 x 窄")),
                ("views".to_string(), views.clone()),
            ]),
            "视口没有宽度",
        ),
    ]
}

/// 13–14 组：命令层。换尺子（视口 / 档位 / 容差）要退出 2，不给硬拉在一起的余地。
fn selftest_commands(failures: &mut Vec<String>, base: &Json) {
    let tmp = crate::TempDir::new("geom-cmd");
    let exit = |tol: f64, loose: bool, key: &str, meas: Json| {
        Json::Int(i64::from(diff_exit(&tmp, base, &meas, tol, loose, key)))
    };
    check(
        failures,
        "同档同尺子退出 0",
        exit(0.5, false, "1280", base.clone()),
        Json::Int(0),
    );
    check(
        failures,
        "容差被改动退出 2",
        exit(2.0, false, "1280", base.clone()),
        Json::Int(2),
    );
    check(
        failures,
        "显式换容差放行",
        exit(2.0, true, "1280", base.clone()),
        Json::Int(0),
    );
    check(
        failures,
        "视口被改动退出 2",
        exit(
            0.5,
            false,
            "1280",
            set_path(base, &["viewport"], jstr("390x844")),
        ),
        Json::Int(2),
    );
    check(
        failures,
        "档位被改动退出 2",
        exit(0.5, false, "1280", set_path(base, &["tier"], jstr("820"))),
        Json::Int(2),
    );
    check(
        failures,
        "基线里没有这一档退出 2",
        exit(0.5, false, "820", base.clone()),
        Json::Int(2),
    );

    // 14. `--migrate` / `--update` 两组原脚本没有：它们当时住在 shell 的内联 python 里。
    //     搬进来就得补上——这两条判的是「换格式那天不许丢旧数据」与「只改一档时另一档
    //     不许被抹掉」，而真实树只在换档那一次撞到它们，等它撞不等于有人在守。
    let old = tmp.join("legacy.json");
    let legacy = Json::Object(vec![
        ("version".to_string(), Json::Int(LEGACY_VERSION)),
        ("viewport".to_string(), jstr("1280x900")),
        ("views".to_string(), fetch(base, &["views"])),
    ]);
    write_json(&legacy, &old).expect("写旧基线应成功");
    let migrated = tmp.join("tiers.json");
    let out = run_migrate(
        &old,
        &migrated,
        &[("1280".to_string(), 0.5), ("820".to_string(), 0.8)],
    );
    check(
        failures,
        "迁移退出 0",
        Json::Int(i64::from(out.code)),
        Json::Int(0),
    );
    check(
        failures,
        "迁移文案",
        jstr(&out.stdout.join("\n")),
        jstr("迁移了 1 档：1280"),
    );
    let (tiers, _) = load_baseline(&migrated).expect("迁移结果要读得回来");
    check(
        failures,
        "迁移补上档位表里的容差",
        fetch(
            &lookup(&tiers, "1280").cloned().unwrap_or(Json::Null),
            &["tolerance"],
        ),
        Json::Float(0.5),
    );

    let dir = tmp.join("measured");
    std::fs::create_dir_all(&dir).expect("建实测目录应成功");
    std::fs::write(
        dir.join("geom-820.json"),
        json_dump_value(&sample("820", PROBE_OK)),
    )
    .expect("写实测快照应成功");
    let out = run_update(&migrated, &dir, &["820".to_string()]);
    check(
        failures,
        "更新退出 0",
        Json::Int(i64::from(out.code)),
        Json::Int(0),
    );
    let head = out.stdout.first().cloned().unwrap_or_default();
    let advice = out.stdout.get(1).cloned().unwrap_or_default();
    check(
        failures,
        "更新文案说了替换哪一档、保留了哪几档",
        Json::Bool(
            head.starts_with("已重写基线（1 档：820；保留 1 档）：")
                && advice.starts_with("提交前请逐条看一眼差异"),
        ),
        Json::Bool(true),
    );
    let (tiers, _) = load_baseline(&migrated).expect("更新结果要读得回来");
    check(
        failures,
        "更新后两档都在",
        sorted_names(&tiers),
        jlist(&["1280", "820"]),
    );
    let kept = lookup(&tiers, "1280").cloned().unwrap_or(Json::Null);
    let fresh = lookup(&tiers, "820").cloned().unwrap_or(Json::Null);
    check(
        failures,
        "没重量的那一档原样留着",
        fetch(&kept, &["tolerance"]),
        Json::Float(0.5),
    );
    check(
        failures,
        "新档用的是量到的那一档",
        fetch(&fresh, &["viewport"]),
        jstr("820x900"),
    );
    check(
        failures,
        "不留临时文件",
        Json::Bool(!tmp.join("tiers.json.tmp").exists()),
        Json::Bool(true),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn repo_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .expect("gates 应在 crates/ 下")
            .to_path_buf()
    }

    /// `--selftest` 十四组必须真过。它红的时候 `just check` 里那一行也会红，但单测把
    /// 「哪一组挂了」直接打在断言消息里，而不是要人再去跑一遍命。
    #[test]
    fn the_cli_selftest_passes() {
        let out = selftest();
        assert_eq!(out.code, 0, "自测失败：{:?}", out.stderr);
        assert_eq!(out.stdout.len(), 1);
        assert!(
            out.stdout[0].starts_with("✅ 自测通过："),
            "成功文案变了：{}",
            out.stdout[0]
        );
    }

    /// 快照字节：`int` 与 `float` 在盘上必须还是两种东西。
    ///
    /// 这是本批唯一会静默改变基线的地方：Rust 的 `{}` 把 `1124.0` 写成 `1124`，
    /// 于是下一次 `--update` 把整份基线的尺寸从 float 改成 int——diff 照旧全绿（减法看不出
    /// 类型），而 `升级幂等` 以外的任何人拿 `jq` 对基线都会看到一片无关 diff。
    #[test]
    fn snapshot_keeps_int_and_float_apart_on_disk() {
        let text = json_dump_value(&sample("1280", PROBE_OK));
        assert!(text.contains("\"count\": 3,"), "命中数要写成整数：{text}");
        // `fs` 排在中间（后面还有键），`w` 是字典序最后一个键（python 那里末尾不带逗号）。
        // 两个位置都钉，是为了让「尾随逗号」这件事也只有一处解释。
        assert!(
            text.contains("\"fs\": 15.0,"),
            "尺寸要带 .0（python json.dumps 的形状）：{text}"
        );
        assert!(
            text.contains("\"w\": 1124.0\n"),
            "末位的尺寸也不能掉 .0：{text}"
        );
        assert!(text.contains("\"lh\": -1.0,"), "未定行高是 -1.0 而不是 -1");
        assert!(text.contains("\"tolerance\": 0.5,"));
        assert!(
            text.contains("\"viewport\": \"1280x900\""),
            "非 ASCII 与分隔符原样落盘"
        );
        assert!(text.ends_with("}\n"), "结尾恰好一个换行");
    }

    /// `f"{delta:+.1f}"`：符号、位数、平局取偶三件事只能在这一处对齐。
    ///
    /// 差异表里每个像素数都是它打印的；写成 Rust 的 `{:+.1}` 会在 `-0.04` 上给 `-0.0`、
    /// 在 `1.25` 上给 `+1.3`（rust 的 round half away from zero），与 python 差一个数字。
    #[test]
    fn delta_prints_like_the_python_format() {
        assert_eq!(plus_fixed1(0.6), "+0.6");
        assert_eq!(plus_fixed1(-280.0), "-280.0");
        assert_eq!(plus_fixed1(0.0), "+0.0");
        assert_eq!(plus_fixed1(-0.0), "-0.0", "负零不能丢符号");
        assert_eq!(plus_fixed1(1.25), "+1.2", "平局取偶");
        assert_eq!(plus_fixed1(-1.25), "-1.2");
        assert_eq!(plus_fixed1(2.5), "+2.5");
    }

    /// 差异行整句的形状（含全角冒号、箭头、括号与 `px`）。
    ///
    /// 排障手册与 PR 里引用的就是这一行；字段名、单位、分隔符任一处漂了，人拿着旧手册
    /// 对新输出就会对不上。只钉格式不钉数值，是为了换批不会把这个单测带红。
    #[test]
    fn change_line_is_the_prose_declared_in_docs() {
        let snap = sample("1280", PROBE_OK);
        let views = fetch(&snap, &["views"]);
        let moved = set_path(&views, &["list", ".wrap", "w"], Json::Float(900.0));
        let changes = changes_of(&snap, &only_views(moved), 0.5);
        assert_eq!(changes.len(), 1, "实际：{changes:?}");
        assert_eq!(changes[0], "list .wrap w：1180.0 → 900.0（-280.0px）");
    }

    /// 真实基线的逐字节往返：本批的硬对账目标，也是「产物字节对账」能站住的地方。
    ///
    /// 137,651 字节的 `crates/web/geometry-baseline.json` 由 python `json.dumps` 生成；
    /// 读进来再写出去必须逐字节相同，否则 `--update` 会把整份基线重写成另一种格式，
    /// 而 diff 本身仍然全绿——那种重写没人能从红绿看出来，只能从 diff 体量看出来。
    #[test]
    fn real_baseline_round_trips_byte_for_byte() {
        let path = repo_root().join("crates/web/geometry-baseline.json");
        let raw =
            std::fs::read(&path).unwrap_or_else(|err| panic!("读不到 {}: {err}", path.display()));
        let text = String::from_utf8(raw.clone()).expect("基线应是 UTF-8");
        let value = json_min_parse(&text).expect("基线应能被 json_min 读");
        let again = json_dump_value(&value).into_bytes();
        assert_eq!(again.len(), raw.len(), "往返字节数不同");
        assert_eq!(again, raw, "往返与入库基线逐字节不同");
    }
}
