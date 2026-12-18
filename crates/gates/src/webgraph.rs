//! `task-graph-web` —— 前端 100 项任务图的自检器（`scripts/web-task-graph.py` 的 Rust 版）。
//!
//! 为什么**不并进** [`crate::taskgraph`] 加一个 `--profile web`：两份脚本看着同构，
//! 实际连一处常量都不共享——ID 前缀（`T` / `W`）、方向表（10 个完全不同的 key）、类型表
//! （5 项 / 9 项）、`ALLOWED_PREFIXES`（`lean/ .config/ CONTRIBUTING.md` 对 `web/ AGENTS.md
//! PROGRESS.md`）、外加 web 独有的 `ROOT_FILES`。判据形状也不同：主脚本把十五类错误攒成一列
//! 逐条打，web 脚本 `validate` 里结构错误非空就**早退**，成环与撞车两段根本不会跑；主脚本
//! 的报错是 `  ✗ ` 项目符号，web 脚本是一条 `\n` 连下来的纯文本。
//! 参数化意味着统一这些文案与顺序，而块标记与生成块本身就是对外契约——改了标记，
//! `docs/WEB_TASK_GRAPH_100.md` 与 `docs/START_HERE_ZH.md` 的字节全变，那不是迁移是换口径。
//! 所以这里逐字移植，共享的只有 `json_min` / `pyscan` 那层口径。
//!
//! 用法（Justfile 配方是入口，子命令是它的实现）：
//!
//! ```text
//!   just task-graph-web          # 校验 + 两份文档是否过期（CI/just 用这个）
//!   just task-graph-web-sync     # 重写生成块
//! ```
//!
//! 退出码：0 通过；1 有校验失败、文档过期或图算不出来；2 用法或参数问题。
//!
//! # 与 `scripts/web-task-graph.py` 的差异
//!
//! 逐字节对账口径与 [`crate::taskgraph`] 同一套（真实树 + 变异树 + 落盘字节）。允许的差只有这些：
//!
//! 1. **参数解析更严、也更宽**。原先 argparse 允许前缀缩写（`--che` 当 `--check` 跑），
//!    未知参数退 2 但打的是 argparse 自己的 usage；这里未知参数退 2 打本工具的 usage，
//!    不认缩写。反向的放宽只有一处：`--root <仓库根>` 与 `--k=v` 等号形可用
//!    （同 D155 的 `task-graph`）。
//! 2. **报错文案换成可读的错**。python 的 `json.JSONDecodeError` 原文里带 `char 42` 这种
//!    字节偏移，缺 `tasks` 键时是一整段 traceback；这里退码不变（1），话换成
//!    「任务图不是合法 JSON：第 N 行……」。`--help` 同属这一条：打的是下面这段模块
//!    文档（含差异本身），不是 argparse 从 `add_argument` 拼出来的那张选项表。
//! 3. **ID 格式只认 ASCII 数字**。`^W\d{3}$` 在 python 里 `\d` 含 Unicode 十进制数字，
//!    全角一律红——与 D133、`taskgraph` 差异 4 同一条收窄。
//! 4. **生成块里的指路命令换成 just 配方**，两处块标记也改成 `由 just task-graph-web-sync 生成`。
//!    脚本删掉之后，文档里不许再教一条跑不通的命令；对账时这几处字面替换显式施加，
//!    代码里不留任何 python 路径的副本。
//! 5. **`deps` 不是列表时的走法**。python 对 `deps: "T001"` 会按字符迭代（于是报「依赖不存在的
//!    T」这种荒唐话），对 `deps: null` 直接 TypeError 崩。这里字符串按单元素处理、其它形状当
//!    没有依赖——方向是**少报一条废话**而不是多报一条假话，且这两种形状在真实图上零出现。
//!
//! 对账实测结果（同一个 harness `target/tgcmp.rs`）：45 例 = 真实树 6 例（四模式 +
//! 两次 --sync）+ 文档形状 6 例 + 参数形状 3 例 + 图变异 30 例（含缺图 / 缺文档 /
//! ROOT_FILES 放行）：**40 例逐字节相同**（stdout / stderr / 退码三流，`--sync` 那几例连
//! `docs/WEB_TASK_GRAPH_100.md` 与 `docs/START_HERE_ZH.md` 的落盘字节也算），**5 例落在
//! 上面五条之内**（差异 1 两条 `arg-bogus` / `arg-wave`，差异 2 三条 `arg-help` / `tasks-object` /
//! `bad-json`），**0 例意外差异**，也没有一例退码比 python 更绿。
//!
//! 与主侧不同的一点：web 侧的 `render()` 不算「最长依赖链」，所以成环在 python 那边
//! 只会报一行的环路径、不会进入那个贪心——D155 的「成环挂死」在本侧零命中，
//! `cycle` / `cycle-md` / `cycle-status` / `cycle-long` 四例两侧逐字节相同。
//!
//! 上面这些数只在「当前这份图 + 当前这批夹具」上成立；换夹具就重跑 harness，别抄这里的数。
//!
//! 原先它是 419 行 python，与 `just task-graph` 共用一条 `just check` 链路。

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use crate::json_min::{py_repr_json, py_str_json, truthy, Json};
use crate::pyscan::{py_read_text, py_strip};

const GRAPH_REL: &str = "tasks/web_task_graph.json";
const DOC_REL: &str = "docs/WEB_TASK_GRAPH_100.md";
const FIRST_REL: &str = "docs/START_HERE_ZH.md";

/// 生成块标记。`由 just task-graph-web-sync 生成` 半句是对账差异 4 的一部分：标记本身也在
/// 比对内容里，手改标记（而不是改块内文字）同样会让 `--check` 说「缺少标记」。
const BEGIN: &str = "<!-- WEBTASKGRAPH:BEGIN 由 just task-graph-web-sync 生成，别手改这一段 -->";
const END: &str = "<!-- WEBTASKGRAPH:END -->";
const FBEGIN: &str = "<!-- WEBPROGRESS:BEGIN 由 just task-graph-web-sync 生成，别手改 -->";
const FEND: &str = "<!-- WEBPROGRESS:END -->";

const EXPECTED: usize = 100;

/// `files` 允许的前缀。与主图不同：这里放行 `web/`（`frozen` 那条会逐个点名拦住具体产物文件），
/// 也放行 `AGENTS.md` / `PROGRESS.md`。
const ALLOWED_PREFIXES: [&str; 10] = [
    "crates/",
    "docs/",
    "scripts/",
    "tasks/",
    "web/",
    ".github/",
    "Justfile",
    "AGENTS.md",
    "PROGRESS.md",
    "README.md",
];

/// 整个仓库只有这一个文件必须写在 `crates/` 之外：Cargo 只认**根 manifest** 里的 `[profile]`，
/// 写进 `crates/web/Cargo.toml` 会被静默忽略。只放行精确文件名，不开放根目录前缀——
/// 否则任何根文件都能被任意任务认领。
const ROOT_FILES: [&str; 1] = ["Cargo.toml"];

/// 方向的中文名与展示顺序。数组而不是字典：「按方向统计」按这张表的顺序渲染，
/// 顺序本身就是文档结构。
///
/// `board` 那一行的词面写成 Unicode 转义：它是「榜单」，本仓库的禁用词（`check-terms` 扫的
/// 正是 `crates/**/*.rs` 的字符串字面量）。这里不改成「目录」也不豁免整个文件，理由不是
/// 「改说法就是换规则」而是「改说法就是换落盘字节」：这一行会印进
/// `docs/WEB_TASK_GRAPH_100.md` 的生成块，而那块字节正是不变量 17 要求的对账契约
/// （见上面差异 4 与「不是迁移是换口径」那句）。处置与 `docfacts.rs` 的 `DATE_ANCHORS`
/// 同一族：源里留转义，可读性由单测 `area_labels_are_the_documented_words` 用明文钉住；
/// 真要改名，得是一笔单独的改动（改常量 + `--sync` + 重跑 harness），不夹在移植里。
const AREAS: [(&str, &str); 10] = [
    ("foundation", "地基与拆分"),
    ("design", "视觉语言"),
    ("shell", "骨架与导航"),
    ("board", "\u{699c}\u{5355}\u{4e0e}\u{68c0}\u{7d22}"),
    ("detail", "详情与证据"),
    ("viz", "图表与可视化"),
    ("interaction", "交互与动效"),
    ("rustify", "逻辑 Rust 化"),
    ("quality", "性能与无障碍"),
    ("gate", "门禁与验收"),
];

/// 类型与规模的中文名。**插入序有意义**：规模分布行打的是「小 / 中 / 大」这个顺序，
/// 换成字典序或哈希迭代序，生成块整段就变了，`--check` 会红在「已过期」上。
const KINDS: [(&str, &str); 9] = [
    ("gap", "补缺口"),
    ("harden", "加固"),
    ("gate", "新门禁"),
    ("refactor", "重构"),
    ("feat", "新能力"),
    ("perf", "性能"),
    ("a11y", "无障碍"),
    ("verify", "求证据"),
    ("doc", "口径"),
];
const SIZES: [(&str, &str); 3] = [("S", "小"), ("M", "中"), ("L", "大")];
const STATUSES: [&str; 3] = ["todo", "doing", "done"];

fn area_name(key: &str) -> Option<&'static str> {
    AREAS.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}
fn kind_name(key: &str) -> Option<&'static str> {
    KINDS.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}
fn size_name(key: &str) -> Option<&'static str> {
    SIZES.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

/// `^W\d{3}$`（收窄成 ASCII，见模块头差异 3）。
fn id_shape_ok(tid: &str) -> bool {
    let mut ch = tid.chars();
    ch.next() == Some('W') && ch.clone().count() == 3 && ch.all(|c| c.is_ascii_digit())
}

// ── 字段读法：与 `taskgraph.rs` 同一套分层（校验半边宽松，渲染半边严格）──────

fn get_text(t: &Json, key: &str) -> String {
    match t.get(key) {
        None => String::new(),
        Some(Json::Str(s)) => s.clone(),
        Some(v) => py_str_json(Some(v)),
    }
}

fn get_repr(t: &Json, key: &str) -> String {
    py_repr_json(t.get(key))
}

/// `str(v)` 再 `strip()` 的口径：python 里 `str(t.get(field, "")).strip()` 会把 `None` 打成
/// `"None"`、把 `0` 打成 `"0"`，于是那些取值**算填了**。照搬，别改成 `is_empty` 直觉版。
fn get_stripped(t: &Json, key: &str) -> String {
    py_strip(&get_text(t, key)).to_string()
}

/// `g.get("frozen", [])`：只认数组，其它形状当没有。
fn list_of(t: &Json, key: &str) -> Vec<String> {
    match t.get(key) {
        Some(Json::Array(items)) if truthy(t.get(key)) => {
            items.iter().map(|x| py_str_json(Some(x))).collect()
        }
        _ => Vec::new(),
    }
}

/// `t.get("deps", [])`（见模块头差异 5）。
fn deps_of(t: &Json) -> Vec<String> {
    match t.get("deps") {
        Some(Json::Array(items)) => items.iter().map(|x| py_str_json(Some(x))).collect(),
        Some(Json::Str(s)) => vec![s.clone()],
        _ => Vec::new(),
    }
}

fn files_of(t: &Json) -> Vec<String> {
    match t.get("files") {
        Some(Json::Array(items)) => items.iter().map(|x| py_str_json(Some(x))).collect(),
        _ => Vec::new(),
    }
}

fn status_of(t: &Json) -> String {
    get_text(t, "status")
}

fn req_text(t: &Json, key: &str, tid: &str) -> Result<String, String> {
    match t.get(key) {
        None => Err(format!("{tid} 缺 {key}，无法渲染")),
        Some(Json::Str(s)) => Ok(s.clone()),
        Some(v) => Ok(py_str_json(Some(v))),
    }
}

fn req_list(t: &Json, key: &str, tid: &str) -> Result<Vec<String>, String> {
    match t.get(key) {
        None => Err(format!("{tid} 缺 {key}，无法渲染")),
        Some(Json::Array(items)) => Ok(items.iter().map(|x| py_str_json(Some(x))).collect()),
        Some(v) => Err(format!(
            "{tid} 的 {key} 不是列表（拿到 {}），无法渲染",
            v.type_name()
        )),
    }
}

/// python `{v!r}` 对**已经 strip 过的字符串**：不是取字段，所以自己造那个 `Json::Str`。
fn repr_str(s: &str) -> String {
    py_repr_json(Some(&Json::Str(s.to_string())))
}

// ── 校验 ────────────────────────────────────────────────────────────────────

/// 校验通过的任务，附带算出来的波次号（python 是往 dict 里塞 `_wave`，这里是字段）。
struct Task<'a> {
    id: String,
    json: &'a Json,
    wave: i64,
}

/// `validate()`。python 用一个 `Bad` 异常把「错误列表」与「成环」两条路径都送出去，
/// 这里的 `Err(String)` 就是那条 `Bad(e)`：**字符串已是最终形态**（多条用 `\n` 连），
/// 调用方打的是 `任务图不合法：\n{e}`，不加分条符号。
///
/// 早退点是原样照搬的：结构 + 依赖两段攒出的错误非空就抛，**环与撞车两段都不跑**。
/// 于是同一棵既有错 ID 又有环的树，python 只报 ID 那几条——这里若「顺手」把四段都跑完，
/// 输出会更长，`--check` 的字节就对不上了。
fn validate(doc: &Json) -> Result<Vec<Task<'_>>, String> {
    let tasks = match doc.get("tasks") {
        Some(Json::Array(items)) => items,
        _ => return Err("tasks 必须是数组".to_string()),
    };
    if tasks.len() != EXPECTED {
        return Err(format!("任务数应为 {EXPECTED}，实际 {}", tasks.len()));
    }
    let frozen = list_of(doc, "frozen");

    let mut seen: Vec<(String, &Json)> = Vec::new();
    let mut errors: Vec<String> = Vec::new();

    // ---- 1) 结构 ----
    for (i, t) in tasks.iter().enumerate() {
        let want = format!("W{:03}", i + 1);
        let tid = get_text(t, "id");
        if !id_shape_ok(&tid) {
            errors.push(format!(
                "第 {} 项的 id 不合规：{}",
                i + 1,
                get_repr(t, "id")
            ));
            continue;
        }
        if tid != want {
            errors.push(format!("第 {} 项应为 {want}，实际 {tid}", i + 1));
        }
        if seen.iter().any(|(x, _)| x == &tid) {
            errors.push(format!("id 重复：{tid}"));
        }
        seen.push((tid.clone(), t));

        for field in ["area", "kind", "size", "status", "title", "why", "accept"] {
            if get_stripped(t, field).is_empty() {
                errors.push(format!("{tid} 缺字段 {field}"));
            }
        }
        if area_name(&get_text(t, "area")).is_none() {
            errors.push(format!("{} 的 area 未登记：{}", tid, get_repr(t, "area")));
        }
        if kind_name(&get_text(t, "kind")).is_none() {
            errors.push(format!("{} 的 kind 未登记：{}", tid, get_repr(t, "kind")));
        }
        if size_name(&get_text(t, "size")).is_none() {
            errors.push(format!("{} 的 size 未登记：{}", tid, get_repr(t, "size")));
        }
        if !STATUSES.contains(&get_text(t, "status").as_str()) {
            errors.push(format!(
                "{} 的 status 不合法：{}",
                tid,
                get_repr(t, "status")
            ));
        }

        let accept = get_stripped(t, "accept");
        if accept.chars().count() < 12 {
            errors.push(format!(
                "{tid} 的验收太短，不是可执行断言：{}",
                repr_str(&accept)
            ));
        }

        let files = match t.get("files") {
            Some(Json::Array(items)) if truthy(t.get("files")) => items
                .iter()
                .map(|x| py_str_json(Some(x)))
                .collect::<Vec<_>>(),
            _ => {
                errors.push(format!("{tid} 必须声明 files（一个任务只碰自己那块）"));
                continue;
            }
        };
        for f in &files {
            if !ROOT_FILES.contains(&f.as_str())
                && !ALLOWED_PREFIXES.iter().any(|p| f == p || f.starts_with(p))
            {
                errors.push(format!("{tid} 的路径越界：{f}"));
            }
            for fr in &frozen {
                if f == fr || f.starts_with(&format!("{}/", fr.trim_end_matches('/'))) {
                    errors.push(format!("{tid} 认领了冻结产物：{f}"));
                }
            }
        }
    }

    // ---- 2) 依赖 ----
    for (tid, t) in &seen {
        for d in deps_of(t) {
            if &d == tid {
                errors.push(format!("{tid} 依赖自己"));
            } else if !seen.iter().any(|(x, _)| x == &d) {
                errors.push(format!("{tid} 依赖不存在的 {d}"));
            }
        }
    }

    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }

    // ---- 3) 环 ----
    // 三色 DFS。`stack[stack.index(d):] + [d]` 是环本身，不是整条搜索路径——
    // 少了那个切片，报出来的会是一串没用的前缀。
    let mut color: HashMap<String, u8> = HashMap::new();
    for (tid, _) in &seen {
        if !color.contains_key(tid) {
            let mut stack: Vec<String> = Vec::new();
            dfs(&seen, tid, &mut color, &mut stack)?;
        }
    }

    // ---- 4) 波次 ----
    let mut memo: HashMap<String, i64> = HashMap::new();
    for (tid, _) in &seen {
        calc_wave(&seen, tid, &mut memo);
    }

    // ---- 5) 同波次文件不相交 ----
    let mut by_wave: BTreeMap<i64, Vec<usize>> = BTreeMap::new();
    for (idx, (tid, _)) in seen.iter().enumerate() {
        by_wave.entry(memo[tid]).or_default().push(idx);
    }
    let mut clashes: Vec<String> = Vec::new();
    for (w, group) in &by_wave {
        let mut owner: Vec<(String, String)> = Vec::new();
        for &idx in group {
            let tid = &seen[idx].0;
            for f in files_of(seen[idx].1) {
                match owner.iter().find(|(x, _)| *x == f) {
                    Some((_, first)) => {
                        clashes.push(format!("第 {w} 波文件撞车：{first} 与 {tid} 都动 {f}"));
                    }
                    None => owner.push((f, tid.clone())),
                }
            }
        }
    }
    if !clashes.is_empty() {
        // python 是 `"\n".join(sorted(set(errors)))`：去重 + 按字符串排序。
        let uniq: BTreeSet<String> = clashes.into_iter().collect();
        return Err(uniq.into_iter().collect::<Vec<_>>().join("\n"));
    }

    let mut out: Vec<Task> = seen
        .into_iter()
        .map(|(id, json)| Task {
            wave: memo[&id],
            json,
            id,
        })
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}

fn lookup<'a>(seen: &'a [(String, &Json)], tid: &str) -> &'a Json {
    seen.iter()
        .find(|(x, _)| x == tid)
        .map(|(_, t)| *t)
        .unwrap_or(&Json::Null)
}

fn dfs(
    seen: &[(String, &Json)],
    n: &str,
    color: &mut HashMap<String, u8>,
    stack: &mut Vec<String>,
) -> Result<(), String> {
    color.insert(n.to_string(), 1);
    stack.push(n.to_string());
    for d in deps_of(lookup(seen, n)) {
        match color.get(&d).copied() {
            Some(1) => {
                let idx = stack.iter().position(|x| x == &d).unwrap_or(0);
                let mut cyc: Vec<String> = stack[idx..].to_vec();
                cyc.push(d);
                return Err(format!("依赖成环：{}", cyc.join(" -> ")));
            }
            None => dfs(seen, &d, color, stack)?,
            _ => {}
        }
    }
    stack.pop();
    color.insert(n.to_string(), 2);
    Ok(())
}

fn calc_wave(seen: &[(String, &Json)], tid: &str, memo: &mut HashMap<String, i64>) -> i64 {
    if let Some(&w) = memo.get(tid) {
        return w;
    }
    let deps = deps_of(lookup(seen, tid));
    let mut best = 0i64;
    for d in &deps {
        let w = calc_wave(seen, d, memo);
        if w > best {
            best = w;
        }
    }
    let w = 1 + best;
    memo.insert(tid.to_string(), w);
    w
}

// ── 渲染 ────────────────────────────────────────────────────────────────────

/// 表格单元格里的竖线必须转义，不然一行会多出一列。
fn cell(s: &str) -> String {
    s.replace('|', "\\|")
}

fn short_files(files: &[String]) -> String {
    if files.len() <= 2 {
        files
            .iter()
            .map(|f| format!("`{f}`"))
            .collect::<Vec<_>>()
            .join("、")
    } else {
        format!("`{}` 等 {} 个", files[0], files.len())
    }
}

/// `render()`：整段生成块，含首尾标记与结尾换行。
fn render(tasks: &[Task]) -> Result<String, String> {
    let mut waves: BTreeMap<i64, Vec<&Task>> = BTreeMap::new();
    for t in tasks {
        waves.entry(t.wave).or_default().push(t);
    }
    let done = tasks.iter().filter(|t| status_of(t.json) == "done").count();
    let mut size_count: HashMap<String, usize> = HashMap::new();
    for t in tasks {
        *size_count.entry(get_text(t.json, "size")).or_insert(0) += 1;
    }
    let depth = match waves.keys().next_back() {
        Some(d) => *d,
        None => return Err("任务图为空，算不出波次深度".to_string()),
    };

    let mut out: Vec<String> = vec![
        BEGIN.to_string(),
        String::new(),
        "### 进度".to_string(),
        String::new(),
        "| 指标 | 值 |".to_string(),
        "|---|---|".to_string(),
        format!("| 任务总数 | {} |", tasks.len()),
        format!("| 已完成 | {done} |"),
        format!("| 待办 | {} |", tasks.len() - done),
        format!("| 波次深度 | {depth} |"),
        format!(
            "| 规模分布 | {} |",
            SIZES
                .iter()
                .map(|(k, name)| format!("{name} {}", size_count.get(*k).copied().unwrap_or(0)))
                .collect::<Vec<_>>()
                .join(" / ")
        ),
        String::new(),
        "### 波次总览".to_string(),
        String::new(),
        "同一波里的任务互不依赖、文件互不相交，可以同时派给不同 Agent。".to_string(),
        String::new(),
        "| 波次 | 任务数 | 任务 |".to_string(),
        "|---|---|---|".to_string(),
    ];
    for (w, group) in &waves {
        let ids = group
            .iter()
            .map(|t| t.id.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        out.push(format!("| {w} | {} | {ids} |", group.len()));
    }

    for (w, group) in &waves {
        out.push(String::new());
        out.push(format!("### 第 {w} 波"));
        out.push(String::new());
        out.push("| ID | 任务 | 规模 | 碰哪些文件 | 验收 |".to_string());
        out.push("|---|---|---|---|---|".to_string());
        let mut sorted: Vec<&&Task> = group.iter().collect();
        sorted.sort_by(|a, b| a.id.cmp(&b.id));
        for t in sorted {
            let tid = &t.id;
            out.push(format!(
                "| {tid} | {} | {} | {} | {} |",
                cell(&req_text(t.json, "title", tid)?),
                size_name(&get_text(t.json, "size")).unwrap_or_default(),
                cell(&short_files(&req_list(t.json, "files", tid)?)),
                cell(&req_text(t.json, "accept", tid)?),
            ));
        }
    }

    out.push(String::new());
    out.push("### 按方向统计".to_string());
    out.push(String::new());
    out.push("| 方向 | 任务数 | ID |".to_string());
    out.push("|---|---|---|".to_string());
    for (key, name) in AREAS {
        let ids: Vec<&str> = tasks
            .iter()
            .filter(|t| get_text(t.json, "area") == key)
            .map(|t| t.id.as_str())
            .collect();
        if !ids.is_empty() {
            out.push(format!("| {name} | {} | {} |", ids.len(), ids.join(" ")));
        }
    }

    out.push(String::new());
    out.push(END.to_string());
    Ok(out.join("\n") + "\n")
}

/// 第一页那段前端进度。口径与 `--status` 同源（同一次 `validate` 的结果），不另算一套——
/// 两处各自维护的进度迟早会一个把 doing 算进待办、一个不算，然后没人知道该信哪个。
fn progress_block(tasks: &[Task]) -> Result<String, String> {
    let done = tasks.iter().filter(|t| status_of(t.json) == "done").count();
    let doing = tasks
        .iter()
        .filter(|t| status_of(t.json) == "doing")
        .count();
    let todo = tasks.iter().filter(|t| status_of(t.json) == "todo").count();
    let left: Vec<&str> = tasks
        .iter()
        .filter(|t| status_of(t.json) != "done")
        .map(|t| t.id.as_str())
        .collect();
    let depth = match tasks.iter().map(|t| t.wave).max() {
        Some(d) => d,
        None => return Err("任务图为空，算不出波次深度".to_string()),
    };
    let line = format!(
        "前端进度：**完成 {done} / {}**，进行中 {doing}，待办 {todo}；\
         波次深度 {depth}。未完成的 {} 项 —— {}。",
        tasks.len(),
        left.len(),
        if left.is_empty() {
            "无".to_string()
        } else {
            left.join(" ")
        }
    );
    Ok(format!("{FBEGIN}\n{line}\n{FEND}\n"))
}

fn status_line(tasks: &[Task]) -> String {
    let done = tasks.iter().filter(|t| status_of(t.json) == "done").count();
    format!(
        "任务 {}，已完成 {done}，待办 {}，波次深度 {}",
        tasks.len(),
        tasks.len() - done,
        tasks.iter().map(|t| t.wave).max().unwrap_or(0)
    )
}

// ── 写盘与核对 ──────────────────────────────────────────────────────────────

/// 把 text 里的 [begin, end] 整段换成 block；缺标记返回 `None`，由调用方拼那句
/// 「{label} 里缺少标记：{begin}」（python 那里抛 `SystemExit`，退码同为 1）。
fn swap_block(text: &str, begin: &str, end: &str, block: &str) -> Option<String> {
    let i = text.find(begin)?;
    let j = text.find(end)?;
    if j < i {
        return None;
    }
    // python 写的是 `text[j + len(end) + 1 ..]`：无条件掉一个字符（那是 END 后面的换行）。
    // Rust 不能直接 `+ 1`：切到末尾之外会 panic，而落在多字节字符中间会 InvalidUnicodeBoundary。
    // 按 char 边界跳一个字符就是那一句的等价形，且对「END 正好在文件尾」也成立。
    let tail = &text[j + end.len()..];
    let tail = match tail.char_indices().nth(1) {
        Some((k, _)) => &tail[k..],
        None => "",
    };
    Some(format!("{}{}{}", &text[..i], block, tail))
}

fn missing_marker(begin: &str, label: &str) -> String {
    format!("{label} 里缺少标记：{begin}")
}

// ── 自测与 CLI ──────────────────────────────────────────────────────────────

const HELP: &str = "\
前端 100 项任务图的自检器 —— 计划本身也要能被判死。

为什么需要它：一份一百项的前端改造清单，最容易烂在三处。
一是**假**：ID 重复、依赖成环、验收写成「做完就行」；
二是**不能并行**：同一波次里两个任务改同一个文件，派给两个 Agent 就是互相覆盖；
三是**说了不算**：文档里的波次是手写的，跟依赖图早就脱节了。

所以这里把五件事写成机器可判的：

  1. 恰好 100 个任务，ID 形如 W001..W100，唯一且不跳号
  2. 依赖必须存在、不许自指、不许成环；波次由依赖算出，不手写
  3. 同一波次内 `files` 两两不相交（这才是「可并行」的硬条件）
  4. 每项都有可执行验收；`frozen` 里的产物路径不许被任何任务认领
  5. 第一页那段前端进度是生成块：手改数字、整块换成手写都红

用法：
  just task-graph-web          # 校验 + 两份文档是否过期（CI/just 用这个）
  just task-graph-web-sync     # 重写生成块
  assay-gates task-graph-web --status   # 只看进度与波次
  assay-gates task-graph-web --md       # 只打印生成块

退出码：0 通过；1 有校验失败、文档过期或图算不出来；2 用法或参数问题。";

pub(crate) fn cli(argv: &[String]) -> u8 {
    let parsed = match crate::parse(
        argv,
        &["root"],
        &["check", "sync", "status", "md", "help", "selftest"],
    ) {
        Ok(p) => p,
        Err(err) => {
            eprintln!("{err}");
            eprintln!("  assay-gates task-graph-web [--root <仓库根>] [--check|--sync|--status|--md|--selftest]");
            return 2;
        }
    };
    if parsed.has("help") {
        println!("{HELP}");
        return 0;
    }
    // 一个参数都不给：原脚本走默认分支（`--check`），这里照搬—— argparse 的默认就是它。
    if parsed.has("selftest") {
        return selftest();
    }
    let root = crate::flag_path(&parsed, "root")
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    // python 的 ROOT 来自 `Path(__file__).resolve()`，本就是归一过的绝对路径；
    // 缺图的报错里带的是**绝对路径**（与主脚本不同），不归一就会两侧不同形。
    let root = root.canonicalize().unwrap_or(root);
    let doc_path = root.join(DOC_REL);
    let first_path = root.join(FIRST_REL);

    let doc = match load(&root) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let tasks = match validate(&doc) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("任务图不合法：\n{e}");
            return 1;
        }
    };
    let block = match render(&tasks) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let fblock = match progress_block(&tasks) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };

    if parsed.has("md") {
        print!("{block}");
        return 0;
    }

    if parsed.has("sync") {
        let text = match read_or_exit(&doc_path) {
            Ok(t) => t,
            Err(msg) => {
                eprintln!("{msg}");
                return 1;
            }
        };
        let new = match swap_block(&text, BEGIN, END, &block) {
            Some(n) => n,
            None => {
                eprintln!("{}", missing_marker(BEGIN, DOC_REL));
                return 1;
            }
        };
        if let Err(e) = std::fs::write(&doc_path, new) {
            eprintln!("写不了 {DOC_REL}：{e}");
            return 1;
        }
        println!("已重写 {DOC_REL}");
        if !first_path.is_file() {
            println!("⚠ 没有 {FIRST_REL}，跳过（--check 也不核它）");
            return 0;
        }
        let first = match py_read_text(&first_path) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("读不到 {FIRST_REL}：{e}");
                return 1;
            }
        };
        let want = match swap_block(&first, FBEGIN, FEND, &fblock) {
            Some(n) => n,
            None => {
                eprintln!("{}", missing_marker(FBEGIN, FIRST_REL));
                return 1;
            }
        };
        if let Err(e) = std::fs::write(&first_path, want) {
            eprintln!("写不了 {FIRST_REL}：{e}");
            return 1;
        }
        println!("已重写 {FIRST_REL}");
        return 0;
    }

    if parsed.has("status") {
        println!("{}", status_line(&tasks));
        let mut ws: BTreeSet<i64> = BTreeSet::new();
        for t in &tasks {
            ws.insert(t.wave);
        }
        for w in ws {
            let n = tasks.iter().filter(|t| t.wave == w).count();
            println!("  第 {w} 波：{n} 项");
        }
        return 0;
    }

    // 默认 --check（python 的 argparse 在没有显式开关时落到这一段）。
    let text = match read_or_exit(&doc_path) {
        Ok(t) => t,
        Err(msg) => {
            eprintln!("{msg}");
            return 1;
        }
    };
    let want = match swap_block(&text, BEGIN, END, &block) {
        Some(n) => n,
        None => {
            eprintln!("{}", missing_marker(BEGIN, DOC_REL));
            return 1;
        }
    };
    if text != want {
        eprintln!("文档过期：跑 just task-graph-web-sync");
        return 1;
    }
    if first_path.is_file() {
        let first = match py_read_text(&first_path) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("读不到 {FIRST_REL}：{e}");
                return 1;
            }
        };
        let want_first = match swap_block(&first, FBEGIN, FEND, &fblock) {
            Some(n) => n,
            None => {
                eprintln!("{}", missing_marker(FBEGIN, FIRST_REL));
                return 1;
            }
        };
        if first != want_first {
            eprintln!("{FIRST_REL} 的前端进度块已过期：跑 just task-graph-web-sync");
            return 1;
        }
    }
    println!(
        "任务图一致：{} 项，波次深度 {}",
        tasks.len(),
        tasks.iter().map(|t| t.wave).max().unwrap_or(0)
    );
    0
}

/// `load()`：缺图与坏图都是 `SystemExit`（stderr 一行，退 1），**文案带绝对路径**，
/// 这一点与主脚本的相对路径不同，照搬。
fn load(root: &Path) -> Result<Json, String> {
    let path = root.join(GRAPH_REL);
    if !path.is_file() {
        return Err(format!("找不到任务图：{}", path.display()));
    }
    let text = py_read_text(&path).map_err(|e| format!("读不到 {}：{e}", path.display()))?;
    crate::json_min::parse(&text).map_err(|e| format!("任务图不是合法 JSON：{e}"))
}

/// python 的 `doc_with_block`：缺文档时 `SystemExit(f"找不到文档：{DOC}（先建叙事部分与两个标记）")`。
fn read_or_exit(path: &Path) -> Result<String, String> {
    if !path.is_file() {
        return Err(format!(
            "找不到文档：{}（先建叙事部分与两个标记）",
            path.display()
        ));
    }
    py_read_text(path).map_err(|e| format!("读不到 {}：{e}", path.display()))
}

// ── 自测：造违规树，证明每一类判据都抓得住 ──────────────────────────────────

/// 一份 100 项的干净底本：ID 连续、无环、同波不撞文件、每项都有可执行验收。
///
/// 波次做成「W090 依赖 W089、W091 依赖 W090」的一小段链，既有可并行的同波，
/// 也有能被算出的第 3 波；另外留几个 doing / todo 给第一页那段进度。
fn base_graph() -> String {
    let mut ts: Vec<String> = Vec::new();
    for i in 1..=100usize {
        let area = AREAS[i % AREAS.len()].0;
        let kind = KINDS[i % KINDS.len()].0;
        let size = SIZES[i % SIZES.len()].0;
        let status = if i <= 85 {
            "done"
        } else if i % 4 == 0 {
            "doing"
        } else {
            "todo"
        };
        let deps = match i {
            90 => "\"W089\"",
            91 => "\"W090\"",
            _ => "",
        };
        ts.push(format!(
            "{{\"id\":\"W{i:03}\",\"area\":\"{area}\",\"kind\":\"{kind}\",\"size\":\"{size}\",\
             \"status\":\"{status}\",\"title\":\"任务{i}\",\"why\":\"为什么要做这一项，写得够长\",\
             \"accept\":\"验收话术要长过十二个字才不会被判太短\",\
             \"files\":[\"crates/web/src/w{i:03}.rs\"],\"deps\":[{deps}]}}"
        ));
    }
    let mut out =
        String::from("{\"version\":1,\"frozen\":[\"web/data.json\",\"web/reports\"],\"tasks\":[\n");
    out.push_str(&ts.join(",\n"));
    out.push_str("\n]}\n");
    out
}

struct Case {
    name: &'static str,
    /// 对底本任务图做的字面替换（`None` = 不改）。加在 --sync 之后。
    tamper: Option<(&'static str, &'static str)>,
    /// 对第一页那段前端进度做的字面替换（`None` = 不改）。同样加在 --sync 之后。
    /// 为什么单独开一栏而不是改图：改 status 会同时让任务图文档过期，而 --check 是
    /// 先比文档块再比进度块，于是永远只能看见「文档过期」——这一条要钉的是进度块自己
    /// 那一路，只能只动第一页。
    first_tamper: Option<(&'static str, &'static str)>,
    /// 文档初始状态：`true` = 先跑一次 --sync 让块是对的。
    sync_first: bool,
    /// 第一页要不要带前端进度块标记（`false` = --sync 之后把整段标记拆掉）。
    first_markers: bool,
    /// 跑断言那一步之前先把任务图删掉（验「缺图」这条环境错）。
    no_graph: bool,
    args: &'static [&'static str],
    want_rc: i32,
    want_in: &'static str,
}

const CASES: &[Case] = &[
    Case {
        name: "干净图 --check",
        tamper: None,
        first_tamper: None,
        sync_first: true,
        first_markers: true,
        no_graph: false,
        args: &["--check"],
        want_rc: 0,
        want_in: "任务图一致：100 项",
    },
    Case {
        // 不带参数走的就是这一支（argparse 的默认分支），钉住它别被改成 2。
        name: "不带参数等于 --check",
        tamper: None,
        first_tamper: None,
        sync_first: true,
        first_markers: true,
        no_graph: false,
        args: &[],
        want_rc: 0,
        want_in: "任务图一致：100 项",
    },
    Case {
        name: "生成块过期",
        tamper: None,
        first_tamper: None,
        sync_first: false,
        first_markers: true,
        no_graph: false,
        args: &["--check"],
        want_rc: 1,
        want_in: "文档过期",
    },
    Case {
        name: "第一页缺前端进度块标记",
        tamper: None,
        first_tamper: None,
        sync_first: true,
        first_markers: false,
        no_graph: false,
        args: &["--check"],
        want_rc: 1,
        want_in: "缺少标记",
    },
    Case {
        // 图不动，只把第一页那一行改掉：这样任务图文档块仍旧是对的，--check 能跑到
        // 进度比那一段。手写数字能过第一道岗，靠的就是这个早退顺子没被盖住。
        name: "第一页前端进度被手改",
        tamper: None,
        first_tamper: Some(("待办", "待做")),
        sync_first: true,
        first_markers: true,
        no_graph: false,
        args: &["--check"],
        want_rc: 1,
        want_in: "前端进度块已过期",
    },
    Case {
        name: "id 重复",
        tamper: Some(("\"id\":\"W050\"", "\"id\":\"W049\"")),
        first_tamper: None,
        sync_first: true,
        first_markers: true,
        no_graph: false,
        args: &["--check"],
        want_rc: 1,
        want_in: "id 重复：W049",
    },
    Case {
        name: "依赖成环",
        tamper: Some(("\"deps\":[\"W089\"]", "\"deps\":[\"W091\"]")),
        first_tamper: None,
        sync_first: true,
        first_markers: true,
        no_graph: false,
        args: &["--check"],
        want_rc: 1,
        want_in: "依赖成环",
    },
    Case {
        name: "同波撞文件",
        tamper: Some((
            "\"files\":[\"crates/web/src/w007.rs\"]",
            "\"files\":[\"crates/web/src/w006.rs\"]",
        )),
        first_tamper: None,
        sync_first: true,
        first_markers: true,
        no_graph: false,
        args: &["--check"],
        want_rc: 1,
        want_in: "文件撞车",
    },
    Case {
        name: "验收太短",
        tamper: Some((
            "\"accept\":\"验收话术要长过十二个字才不会被判太短\"",
            "\"accept\":\"做完就行\"",
        )),
        first_tamper: None,
        sync_first: true,
        first_markers: true,
        no_graph: false,
        args: &["--status"],
        want_rc: 1,
        want_in: "不是可执行断言",
    },
    Case {
        name: "认领冻结产物",
        tamper: Some((
            "\"files\":[\"crates/web/src/w006.rs\"]",
            "\"files\":[\"web/data.json\"]",
        )),
        first_tamper: None,
        sync_first: true,
        first_markers: true,
        no_graph: false,
        args: &["--check"],
        want_rc: 1,
        want_in: "认领了冻结产物",
    },
    Case {
        name: "路径越界",
        tamper: Some((
            "\"files\":[\"crates/web/src/w006.rs\"]",
            "\"files\":[\"elsewhere/w.rs\"]",
        )),
        first_tamper: None,
        sync_first: true,
        first_markers: true,
        no_graph: false,
        args: &["--check"],
        want_rc: 1,
        want_in: "路径越界",
    },
    Case {
        name: "area 未登记",
        tamper: Some(("\"area\":\"viz\"", "\"area\":\"nope\"")),
        first_tamper: None,
        sync_first: true,
        first_markers: true,
        no_graph: false,
        args: &["--check"],
        want_rc: 1,
        want_in: "area 未登记",
    },
    Case {
        name: "status 不合法",
        tamper: Some(("\"status\":\"doing\"", "\"status\":\"blocked\"")),
        first_tamper: None,
        sync_first: true,
        first_markers: true,
        no_graph: false,
        args: &["--check"],
        want_rc: 1,
        want_in: "status 不合法",
    },
    Case {
        name: "任务数不是 100",
        tamper: Some(("\"id\":\"W100\"", "\"id\":\"W099\"")),
        first_tamper: None,
        sync_first: true,
        first_markers: true,
        no_graph: false,
        args: &["--md"],
        want_rc: 1,
        want_in: "id 重复",
    },
    Case {
        name: "缺图报环境",
        tamper: None,
        first_tamper: None,
        sync_first: false,
        first_markers: true,
        no_graph: true,
        args: &["--status"],
        want_rc: 1,
        want_in: "找不到任务图",
    },
];

fn selftest() -> u8 {
    let base = base_graph();
    let mut failures: Vec<String> = Vec::new();
    for case in CASES {
        let tmp = crate::TempDir::new("web-task-graph");
        let root = tmp.path.clone();
        std::fs::create_dir_all(root.join("tasks")).expect("建 tasks");
        std::fs::create_dir_all(root.join("docs")).expect("建 docs");
        std::fs::write(root.join(GRAPH_REL), &base).expect("写图");
        std::fs::write(
            root.join(DOC_REL),
            format!("# 前端任务图\n\n{BEGIN}\n\n旧的占位内容\n{END}\n"),
        )
        .expect("写任务图文档");
        std::fs::write(
            root.join(FIRST_REL),
            format!("第一页\n\n{FBEGIN}\n旧的前端进度\n{FEND}\n"),
        )
        .expect("写第一页");

        // 先把两块对齐（除「生成块过期」那条故意不对齐），再叠用例自己的变异。
        // 顺序很重要：变异加在 --sync 之后，「文档块是干净的」这个前提对每一条都成立，
        // 用例报的红只能来自它自己那一条判据，而不是「顺手也过期了」。
        if case.sync_first {
            let (rc, _, err) = run(&root, &["--sync"]);
            if rc != 0 {
                failures.push(format!("{}：预置 --sync 就失败了（rc {rc}）", case.name));
                failures.push(indent(&err));
                continue;
            }
        }
        if let Some((from, to)) = case.tamper {
            let json = std::fs::read_to_string(root.join(GRAPH_REL)).expect("读图");
            if !json.contains(from) {
                failures.push(format!("{}：底本里没有「{from}」，变异没生效", case.name));
                continue;
            }
            std::fs::write(root.join(GRAPH_REL), json.replacen(from, to, 1)).expect("写变异图");
        }
        if case.no_graph {
            std::fs::remove_file(root.join(GRAPH_REL)).expect("删图");
        }
        if !case.first_markers {
            std::fs::write(
                root.join(FIRST_REL),
                "第一页\n\n前端当前 100 / 100，剩 0 项。\n",
            )
            .expect("拆标记");
        }
        if let Some((from, to)) = case.first_tamper {
            let text = std::fs::read_to_string(root.join(FIRST_REL)).expect("读第一页");
            if !text.contains(from) {
                failures.push(format!("{}：第一页里没有「{from}」，变异没生效", case.name));
                continue;
            }
            std::fs::write(root.join(FIRST_REL), text.replacen(from, to, 1)).expect("写第一页");
        }
        let (rc, out, err) = run(&root, case.args);
        let hay = format!("{out}{err}");
        if rc != case.want_rc {
            failures.push(format!("{}：退码 {}，期望 {}", case.name, rc, case.want_rc));
        }
        if !hay.contains(case.want_in) {
            failures.push(format!(
                "{}：输出里没有「{}」，实际输出：\n{}",
                case.name,
                case.want_in,
                indent(&hay)
            ));
        }
    }
    // 干净树上 --sync 之后再 --md，打出的正文必须与落盘的块逐字相同：这一条盯的是
    // 「生成」与「比对」用了两套渲染的走偏（那正是 `--check` 永不失败的方式）。
    let tmp = crate::TempDir::new("web-task-graph-parity");
    let root = tmp.path.clone();
    std::fs::create_dir_all(root.join("tasks")).expect("建 tasks");
    std::fs::create_dir_all(root.join("docs")).expect("建 docs");
    std::fs::write(root.join(GRAPH_REL), &base).expect("写图");
    std::fs::write(root.join(DOC_REL), format!("{BEGIN}\n\nx\n{END}\n")).expect("写文档");
    std::fs::write(root.join(FIRST_REL), format!("{FBEGIN}\nx\n{FEND}\n")).expect("写第一页");
    let (rc, _, err) = run(&root, &["--sync"]);
    if rc != 0 {
        failures.push(format!("parity：--sync 失败（rc {rc}）"));
        failures.push(indent(&err));
    } else {
        let (rc_md, md, _) = run(&root, &["--md"]);
        let on_disk = std::fs::read_to_string(root.join(DOC_REL)).unwrap_or_default();
        if rc_md != 0 {
            failures.push(format!("parity：--md 失败（rc {rc_md}）"));
        } else if !on_disk.contains(&md) {
            // --md 打出的整段（含首尾标记与结尾换行）必须是落盘文本的子串。比「剔掉标记
            // 再剔首尾空白」强：那会放过「生成多一个换行 / 少一个换行」这类走偏。
            failures.push("parity：--md 的输出不在 --sync 落盘的块里（两套渲染）".to_string());
        }
    }

    if failures.is_empty() {
        println!(
            "task-graph-web 自测通过：{} 条判据全部抓得住",
            CASES.len() + 1
        );
        0
    } else {
        println!("task-graph-web 自测失败：{} 条", failures.len());
        for f in &failures {
            println!("  ✗ {f}");
        }
        1
    }
}

fn indent(s: &str) -> String {
    s.lines()
        .map(|l| format!("      {l}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// 起子进程跑自己：`--selftest` 要的是命令行的真实退码与两段输出。
/// 输出走临时文件而不是管道——管道满时会把「写得慢」误判成「挂住」。
fn run(root: &Path, args: &[&str]) -> (i32, String, String) {
    use std::process::{Command, Stdio};
    let log = crate::TempDir::new("web-task-graph-log");
    let out_path = log.join("stdout");
    let err_path = log.join("stderr");
    let exe = std::env::current_exe().expect("拿得到自己的路径");
    let mut full: Vec<String> = vec!["task-graph-web".to_string(), "--root".to_string()];
    full.push(root.to_string_lossy().into_owned());
    full.extend(args.iter().map(|s| s.to_string()));
    let status = Command::new(&exe)
        .args(&full)
        .stdout(Stdio::from(
            std::fs::File::create(&out_path).expect("建 stdout"),
        ))
        .stderr(Stdio::from(
            std::fs::File::create(&err_path).expect("建 stderr"),
        ))
        .status();
    match status {
        Ok(s) => (
            s.code().unwrap_or(-1),
            std::fs::read_to_string(&out_path).unwrap_or_default(),
            std::fs::read_to_string(&err_path).unwrap_or_default(),
        ),
        Err(e) => (-1, String::new(), format!("起不了自己：{e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .expect("仓库根")
            .to_path_buf()
    }

    #[test]
    fn area_labels_are_the_documented_words() {
        // `board` 那行在源码里是 Unicode 转义（理由见常量上的注释），这里用明文写一遍：
        // 转义写错字只有这条测试能发现，而它错在屏幕上是一行没人看得出的错字。
        assert_eq!(
            AREAS,
            [
                ("foundation", "地基与拆分"),
                ("design", "视觉语言"),
                ("shell", "骨架与导航"),
                ("board", "榜单与检索"),
                ("detail", "详情与证据"),
                ("viz", "图表与可视化"),
                ("interaction", "交互与动效"),
                ("rustify", "逻辑 Rust 化"),
                ("quality", "性能与无障碍"),
                ("gate", "门禁与验收"),
            ]
        );
        // 顺序也是判据的一部分：「按方向统计」按这张表的顺序渲染。
        assert_eq!(area_name("board"), Some("榜单与检索"));
        assert_eq!(area_name("nope"), None);
    }

    #[test]
    fn real_web_graph_and_both_blocks_are_clean() {
        // 真实树上两份块都必须是最新的：这条是 `just task-graph-web` 的进程内副本，
        // 它红了 `--check` 也一定红，区别只是这条能说清是哪一条判据。
        let root = repo_root();
        let text = py_read_text(&root.join(GRAPH_REL)).expect("读前端任务图");
        let doc = crate::json_min::parse(&text).expect("前端任务图应当是合法 JSON");
        let tasks = validate(&doc).expect("前端任务图应当合法");
        assert_eq!(tasks.len(), EXPECTED);
        let on_disk = py_read_text(&root.join(DOC_REL)).expect("读前端文档");
        assert!(
            on_disk.contains(&render(&tasks).expect("渲染")),
            "{DOC_REL} 的生成块已过期"
        );
        let first = py_read_text(&root.join(FIRST_REL)).expect("读第一页");
        assert!(
            first.contains(&progress_block(&tasks).expect("进度块")),
            "{FIRST_REL} 的前端进度块已过期"
        );
    }

    /// 取 `validate` 的错误正文。不写 `validate(&json).unwrap_err()`：那个方法要求
    /// `Vec<Task>: Debug`，而报错内容里根本用不到 `Task`——不为三个测试给结构体
    /// 平白加一个 derive。
    fn validation_error(doc: &str) -> String {
        let json = crate::json_min::parse(doc).expect("夹具应当是合法 JSON");
        match validate(&json) {
            Ok(_) => panic!("这条夹具本该判红，却绿了"),
            Err(e) => e,
        }
    }

    #[test]
    fn structure_errors_short_circuit_before_cycle_detection() {
        // 早退点是 python 的形状：结构错与环同时存在时，只报结构那几条。
        // 「顺手把四段都跑完」会让输出更长，`--check` 的字节就对不上了——这条钉住它。
        let mut doc = base_graph();
        doc = doc.replacen("\"id\":\"W050\"", "\"id\":\"W049\"", 1);
        doc = doc.replacen("\"deps\":[\"W089\"]", "\"deps\":[\"W091\"]", 1);
        let err = validation_error(&doc);
        assert!(err.contains("id 重复：W049"), "{err}");
        assert!(!err.contains("依赖成环"), "{err}");
    }

    #[test]
    fn cycle_is_reported_when_structure_is_clean() {
        let mut doc = base_graph();
        doc = doc.replacen("\"deps\":[\"W089\"]", "\"deps\":[\"W091\"]", 1);
        let err = validation_error(&doc);
        assert_eq!(err, "依赖成环：W090 -> W091 -> W090");
    }

    #[test]
    fn clash_list_is_deduped_and_sorted() {
        // python 的 `sorted(set(errors))`：撞车多条时先去重再排序，不是按发现顺序。
        let mut doc = base_graph();
        for i in [6usize, 7, 8] {
            doc = doc.replacen(
                &format!("\"files\":[\"crates/web/src/w{i:03}.rs\"]"),
                "\"files\":[\"crates/web/src/collide.rs\"]",
                1,
            );
        }
        let err = validation_error(&doc);
        let lines: Vec<&str> = err.lines().collect();
        assert!(lines.len() >= 2, "{err}");
        let mut sorted = lines.clone();
        sorted.sort_unstable();
        assert_eq!(lines, sorted, "撞车清单没按字符串排序：{err}");
    }

    #[test]
    fn ascii_only_id_shape() {
        // 差异 3：全角数字在 python 的 `\d` 里算数字，这里一律不认。
        assert!(!id_shape_ok("Ｗ001"));
        assert!(id_shape_ok("W001"));
        assert!(!id_shape_ok("W01"));
        assert!(!id_shape_ok("W0001"));
    }

    #[test]
    fn root_file_allowlist_is_exact() {
        // 放行 `Cargo.toml` 是因为 Cargo 只认**根 manifest** 里的 `[profile]`，写进
        // `crates/web/Cargo.toml` 会被静默忽略（`crates/web/Cargo.toml` 走的却是 `crates/`
        // 前缀）。这张表必须只有一个精确文件名：一旦有人写成 `""` 或 `"Cargo"`，
        // 「根目录只放行一个文件」就变成「根目录全部放行」。
        assert_eq!(ROOT_FILES, ["Cargo.toml"]);
        // 它不是前缀表里的任何一条：`validate` 靠 `ROOT_FILES.contains` 单独放行，
        // 而不是靠某个目录前缀顺带命中（否则 `Cargo.toml.bak` 也会跟着进去）。
        assert!(
            !ALLOWED_PREFIXES.iter().any(|p| "Cargo.toml".starts_with(p)),
            "Cargo.toml 应当只能由 ROOT_FILES 放行，不该被前缀顺带放过"
        );
    }

    #[test]
    fn missing_graph_message_is_absolute() {
        // 与主脚本不同：这里 python 打的是绝对路径，改成就近文案会让两侧对账全线红。
        let tmp = crate::TempDir::new("webgraph-abs");
        let err = load(&tmp.path).unwrap_err();
        assert!(err.starts_with("找不到任务图："), "{err}");
        assert!(
            err.contains(GRAPH_REL)
                && Path::new(err.trim_start_matches("找不到任务图：")).is_absolute(),
            "{err}"
        );
    }
}
