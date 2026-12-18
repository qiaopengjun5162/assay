//! 100 项任务图的自检器 —— 计划本身也要能被判死。
//!
//! 为什么需要它：一份「100 个小任务」的清单最容易烂在两处。
//! 一是**假**：IDs 重复、依赖成环、验收写成「做完就行」；
//! 二是**不能并行**：同一波次里两个任务改同一个文件，派给两个 Agent 就是互相覆盖。
//! 所以这里把四件事写成机器可判的：
//!
//! 1. 100 个任务，ID 形如 T001..T100，唯一且不跳号
//! 2. 依赖必须存在、不许自指、不许成环；波次由依赖算出，不手写
//! 3. 同一波次内 `files` 两两不相交（这才是「可并行」的硬条件）
//! 4. 每项都有可执行验收；受外部条件阻塞的必须写清卡在哪
//!
//! 用法（Justfile 配方是入口，子命令是它的实现）：
//!
//! ```text
//!   just task-graph              # 校验 + 两份文档是否过期（CI/just 用这个）
//!   just task-graph-sync         # 重写生成块（任务图文档 + 第一页的进度）
//!   just task-graph-status       # 只看进度与阻塞（图不合法时退出 1）
//!   just task-graph-wave 1       # 第 1 波未完成任务的交活单
//!   just task-graph-packet T006,T007
//! ```
//!
//! 退出码：0 通过；1 有校验失败、文档过期或图算不出来；2 用法或参数问题。
//!
//! # 与 `scripts/task-graph.py` 的七条实测差异
//!
//! 逐字节对账在 `tests/` 侧的 harness 里做（真实树 + 变异树），下面这些是唯一允许的差：
//!
//! 1. **成环时不再挂死**。python 的 `longest_chain` 是「从最深那项沿依赖贪心走」，环落在
//!    贪心可达处时它原地打转：实测四棵环夹具里有一棵（T001 依赖自己）在 `--md` 与 `--check`
//!    两支跑 5 秒不退出，其余三棵能退（两棵的 `--md` 甚至退 0，两侧输出逐字节相同）。
//!    这不是「退码不同」，是**门禁根本不返回**：CI 只能等到 timeout。这里给贪心加访问集，
//!    环上的重复节点不再被无限追加。也就是说 `docs/TASK_GRAPH_100.md` 那句
//!    「下面每一条都能让 `just task-graph` 退出 1」对「依赖成环」这一条原先并不成立。
//!    挂死与夹具形状相关，不是「有环就挂」——写死成「四棵里三棵」就是抄了个没复验的数。
//!    见 D155。
//! 2. **参数解析比 python 严，且报错多一行用法**。原先 `args = set(argv[1:])` 加
//!    `if "--x" in args`，于是 `--check --bogus` 会忽略拼错的参数继续跑并退 0，
//!    `--status --bogus` 同理。现在走 `main::parse`：未知参数、开关带值、缺值一律退 2，
//!    并在首行之后多打一行用法（首行与原脚本逐字相同，缺值的两句提示也照搬）。
//!    值参的 `--k=v` 等号形能用——这是唯一一处「比原来宽松」，理由是同 `uigeom`：
//!    等号形只会把意图表达得更清楚，不可能让门禁给出更绿的答案。
//! 3. **渲染期的崩改成可读的错**。python 的渲染半边用 `t["k"]` 直接取键，缺键抛 KeyError、
//!    未知 area 抛 KeyError，退码是 1，但屏幕上是一整段 traceback。这里退码不变，话换成
//!    「T0xx 缺 size，无法渲染」。校验半边（`validate`）原本就用 `.get`，那份宽松照搬。
//! 4. **ID 格式与波次号只认 ASCII 数字**。`^T\d{3}$` 在 python 里 `\d` 含 Unicode 十进制数字，
//!    `--wave １` 的 `str.isdigit()` 也为真。这里收窄，全角一律红——与 D133 的同类收窄一致。
//! 5. **`--packet` 找不到任务是红的**。python 打一行「找不到这些任务：X」然后退 0；
//!    文案逐字照搬，退码改 1。要一份不存在的交活单却拿到绿，等于没有这条判据。
//! 6. **生成块里的指路命令换成 just 配方**，两处块标记也改成 `由 just task-graph-sync 生成`。
//!    脚本删掉之后，文档里不许再教一条跑不通的命令；这三处字面替换在对账时显式施加，
//!    不在代码里留任何 python 路径的副本。`--help`（以及一个参数都不给时打的那段）同属这一条：
//!    用法从四行 `python3 …` 换成五行 `just …`，退出码那句也跟着补了「或图算不出来」。
//! 7. **`deps` 写成字符串时报错更准，且 `--md` 更红**。python 的 `for d in t["deps"]` 会把字符串
//!    当可迭代对象逐字符找依赖，于是「T001」变成四个单字依赖，报的是四条「依赖不存在：T / 0 /
//!    0 / 1」；这里直接报「T0xx 的 deps 不是列表」。`--status` / `--check` / `--sync` 两侧同退 1
//!    （只是报文不同），但 `--md` 原本退 0 并出一整张图——那份图里的波次是根据误读算出来的。
//!
//! 对账实测结果（harness `target/tgcmp.rs`，纯 std 单文件 Rust，不进仓库）：55 例
//! = 真实树 9 例（四模式 + 三种波次/交活单口径 + 两次 --sync）+ 文档形状 6 例 + 参数形状 7 例
//! + 图变异 33 例（含缺图 / 缺文档）：
//!
//! - **41 例逐字节相同**（stdout / stderr / 退码三流，`--sync` 那几例连落盘字节也算）：
//!   真实树 9 例全在此列——`real-check` / `real-status` / `real-md` / 三种 wave·packet 口径 /
//!   两次 `--sync`（含块过期与第一页过期两种前置）；六类变异夹具（重复 ID、成环三支、
//!   同波撞文件、文档块过期三支、缺图三支、验收太短）也全在此列。
//! - **14 例落在上面七条之内**，逐条对上：差异 2 / 4 / 6 五条参数与帮助形态
//!   （`arg-bogus` `arg-eqwave` `arg-wave-none` `arg-wave-full` `arg-noargs`）、差异 1 两条
//!   挂死（`cycle-long` `cycle-long-md`，python 超时无输出 / Rust 退 1 报出环）、差异 3 六条
//!   traceback→人话（`no-deps-field` `no-accept` `bad-kind` `bad-size` `tasks-object` `bad-json`）、
//!   差异 5 一条（`packet-missing`）。
//! - **0 例意外差异**。方向全部是「更红」或「同退码报文更准」，唯一的反向放宽是等号形
//!   参数语法（差异 2 末句），它只落在 `--wave` / `--packet` 这两支出报告的支路。
//! - 交叉跑必红（两边块标记不同字），那是差异 6 的必然结果，不是缺陷。
//!
//! 上面这些数只在「当前这份图 + 当前这批夹具」上成立；换夹具就重跑 harness，别抄这里的数。
//!
//! 原先它是 615 行 python（web 那份 [`crate::webgraph`] 是 419 行），两份都在本批删掉。
//! 这两个数是当场 `len(readlines())` 测的：上一轮这里写的是 616 / 420，差一个就是没复验
//! 直接抄上去的——这类注释一旦写错就再也没人回头核。

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use crate::json_min::{fixed_half_even, py_repr_json, py_str_json, truthy, Json};
use crate::pyscan::{is_py_digit, py_read_text, py_strip};

const GRAPH_REL: &str = "tasks/task_graph.json";
const DOC_REL: &str = "docs/TASK_GRAPH_100.md";
const FIRST_REL: &str = "docs/START_HERE_ZH.md";

/// 生成块标记。`由 just task-graph-sync 生成` 这半句是对账差异 6 的一部分：标记本身也是
/// 比对内容，手改标记（而不是改块内文字）同样会让 `--check` 说「没有生成块标记」。
const BEGIN: &str = "<!-- TASKGRAPH:BEGIN 由 just task-graph-sync 生成，别手改这一段 -->";
const END: &str = "<!-- TASKGRAPH:END -->";
const FBEGIN: &str = "<!-- PROGRESS:BEGIN 由 just task-graph-sync 生成，别手改 -->";
const FEND: &str = "<!-- PROGRESS:END -->";

const EXPECTED: usize = 100;

/// `files` 允许的前缀。根目录那三个是「一个任务只动一个文件」的对象（弃用流程、命令实跑）。
const ALLOWED_PREFIXES: [&str; 10] = [
    "crates/",
    "docs/",
    "scripts/",
    "tasks/",
    "lean/",
    ".github/",
    ".config/",
    "Justfile",
    "CONTRIBUTING.md",
    "README.md",
];

/// 方向的中文名与展示顺序（JSON 里只存英文 key，避免两处写死顺序）。
/// 数组而不是 HashMap：`emit_md` 的十个方向小节按这张表的顺序渲染，顺序本身就是文档结构。
const AREAS: [(&str, &str); 10] = [
    ("facts", "事实来源"),
    ("rules", "判定与规则"),
    ("proof", "证明与证据"),
    ("artifacts", "产物与聚合"),
    ("site", "站点与交互"),
    ("cli", "命令与接口"),
    ("gates", "门禁与测试"),
    ("ops", "运维与可复现"),
    ("docs", "文档与口径"),
    ("trust", "信任闭环"),
];

/// 类型与规模的中文名。**插入序有意义**：`size_txt` 打的是「小 / 中 / 大」这个顺序，
/// 换成字典序或 HashMap 迭代序，生成块整段就变了，`--check` 会红在「已过期」上。
const KINDS: [(&str, &str); 5] = [
    ("gap", "补缺口"),
    ("harden", "加固"),
    ("gate", "新门禁"),
    ("verify", "求证据"),
    ("doc", "口径"),
];
const SIZES: [(&str, &str); 3] = [("S", "小"), ("M", "中"), ("L", "大")];

fn area_name(key: &str) -> Option<&'static str> {
    AREAS.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}
fn kind_name(key: &str) -> Option<&'static str> {
    KINDS.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}
fn size_name(key: &str) -> Option<&'static str> {
    SIZES.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

/// `^T\d{3}$`（收窄成 ASCII，见模块头差异 4）。
fn id_shape_ok(tid: &str) -> bool {
    let mut ch = tid.chars();
    ch.next() == Some('T') && ch.clone().count() == 3 && ch.all(|c| c.is_ascii_digit())
}

// ── 字段读法：校验半边宽松，渲染半边严格 ────────────────────────────────────
//
// python 自己就是这样两套：`validate` 里全是 `t.get(...)`（缺键也能把 15 类判据跑完），
// 渲染与统计里是 `t["..."]`（缺键当场 KeyError）。两套的差别不是风格，是「先把能说的都
// 说完，再决定要不要出图」和「不许出一张缺了格子的图」。这里原样保留这个分层。

/// 校验半边：`t.get(key)` 的字符串读法，对齐 `str(v)`——缺键是 `""`，其余按 `py_str_json`。
fn get_text(t: &Json, key: &str) -> String {
    match t.get(key) {
        None => String::new(),
        Some(Json::Str(s)) => s.clone(),
        Some(v) => py_str_json(Some(v)),
    }
}

/// 校验半边：`t.get(key)` 的 repr 读法（`{v!r}`），缺键打 `None`。
fn get_repr(t: &Json, key: &str) -> String {
    py_repr_json(t.get(key))
}

/// 校验半边：`t.get(key) or []` 拆成字符串表。非列表（含 `true` / `5` / `{}`）一律当空表——
/// python 对字符串会按字符迭代、对其它非标量抛 TypeError，那两种形状在这里都另有判据兜住
/// （`files` 不是列表 → 「没写 files」；`deps` 不是列表 → 见 [`strict_list`] 的同位报错）。
fn get_list(t: &Json, key: &str) -> Vec<String> {
    match t.get(key) {
        Some(Json::Array(items)) if truthy(t.get(key)) => {
            items.iter().map(|x| py_str_json(Some(x))).collect()
        }
        _ => Vec::new(),
    }
}

/// 渲染半边：`t["key"]`。缺键 = 错误（差异 3：python 抛 KeyError，退码同为 1）。
fn req_text(t: &Json, key: &str, tid: &str) -> Result<String, String> {
    match t.get(key) {
        None => Err(format!("{tid} 缺 {key}，无法渲染")),
        Some(Json::Str(s)) => Ok(s.clone()),
        Some(v) => Ok(py_str_json(Some(v))),
    }
}

/// 渲染半边：`t["key"]` 且必须是列表。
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

/// `t["id"]` 的读法：缺键给空串——校验会另报「ID 格式不对」，这里不重复判死。
fn id_of(t: &Json) -> String {
    get_text(t, "id")
}

fn status_of(t: &Json) -> String {
    get_text(t, "status")
}

/// 任务集合。`doc["tasks"]` 在 python 是直接取键（`main` 里那一句），所以缺 `tasks` 是错。
fn tasks_of(doc: &Json) -> Result<Vec<&Json>, String> {
    match doc.get("tasks") {
        Some(Json::Array(items)) => Ok(items.iter().collect()),
        Some(v) => Err(format!("任务图的 tasks 不是列表（拿到 {}）", v.type_name())),
        None => Err("任务图里没有 tasks".to_string()),
    }
}

fn frozen_of(doc: &Json) -> Vec<String> {
    get_list(doc, "frozen")
}

// ── 波次与依赖链 ────────────────────────────────────────────────────────────

/// 按依赖算波次，同时查环。返回 (id→波次, 错误)。
///
/// `max((visit(d) for d in deps), default=0)` 是**惰性但被 max 全量消费**的：每个依赖都必须
/// 走到，否则环就漏检了。这里的循环照搬那一句——`for d in deps { calc(self.visit(d)) }` 然后
/// 取最大，而不是 `deps.iter().map(visit).max()`（后者在借会上等价，但少一次显式的「全都得跑」）。
struct WaveCalc<'a> {
    by_id: HashMap<String, &'a Json>,
    deps: HashMap<String, Vec<String>>,
    wave: HashMap<String, i64>,
    stack: Vec<String>,
    on_stack: BTreeSet<String>,
    errors: Vec<String>,
}

impl<'a> WaveCalc<'a> {
    fn new(tasks: &[&'a Json]) -> Self {
        let mut by_id = HashMap::new();
        let mut deps = HashMap::new();
        let mut errors = Vec::new();
        for t in tasks {
            let tid = id_of(t);
            // `by_id[tid]["deps"]` 在 python 是直接取键：缺键或非列表都是 KeyError / TypeError。
            // 这里把形状问题当场说成一句（退码同为 1，见模块头差异 3）；`validate` 不查 deps
            // 有没有写，所以这句是「波次算不出来」的唯一出处。
            let list = match t.get("deps") {
                Some(Json::Array(items)) => items
                    .iter()
                    .map(|x| py_str_json(Some(x)))
                    .collect::<Vec<_>>(),
                None => {
                    if !by_id.contains_key(&tid) {
                        errors.push(format!("{tid} 没写 deps：无法算波次"));
                    }
                    Vec::new()
                }
                Some(v) => {
                    if !by_id.contains_key(&tid) {
                        errors.push(format!(
                            "{tid} 的 deps 不是列表（拿到 {}）：无法算波次",
                            v.type_name()
                        ));
                    }
                    Vec::new()
                }
            };
            deps.insert(tid.clone(), list);
            by_id.insert(tid.clone(), *t);
        }
        Self {
            by_id,
            deps,
            wave: HashMap::new(),
            stack: Vec::new(),
            on_stack: BTreeSet::new(),
            errors,
        }
    }

    fn visit(&mut self, tid: &str) -> i64 {
        if let Some(w) = self.wave.get(tid) {
            return *w;
        }
        if self.on_stack.contains(tid) {
            let at = self.stack.iter().position(|x| x == tid).unwrap_or(0);
            let mut cyc: Vec<String> = self.stack[at..].to_vec();
            cyc.push(tid.to_string());
            self.errors.push(format!("依赖成环：{}", cyc.join(" → ")));
            return 0;
        }
        self.on_stack.insert(tid.to_string());
        self.stack.push(tid.to_string());
        let mut w = 1i64;
        if let Some(list) = self.deps.get(tid).cloned() {
            for d in list {
                if !self.by_id.contains_key(&d) {
                    continue;
                }
                let dw = self.visit(&d);
                if dw + 1 > w {
                    w = dw + 1;
                }
            }
        }
        self.stack.pop();
        self.on_stack.remove(tid);
        self.wave.insert(tid.to_string(), w);
        w
    }
}

/// 波次表 + 环错误。等价于 python 的 `waves_of(tasks)`。
fn waves_of(tasks: &[&Json]) -> (HashMap<String, i64>, Vec<String>) {
    let mut calc = WaveCalc::new(tasks);
    for t in tasks {
        calc.visit(&id_of(t));
    }
    (calc.wave, calc.errors)
}

/// 最长依赖链：从波次最深的那项沿「最大波次的依赖」往回走。
///
/// 差异 1 的落点：`seen` 让这个贪心在环上**退出**而不是打转。环本来就会被 `waves_of` 判红，
/// 走到这里说明图上没有环，所以这条守卫在正常路径上永不触发——留着是因为「永不」是推断，
/// 而挂死的代价是整条 CI 等到超时，比多两行代码贵得多。
fn longest_chain(tasks: &[&Json], wave: &HashMap<String, i64>) -> Result<Vec<String>, String> {
    let mut by_id: HashMap<String, &Json> = HashMap::new();
    for t in tasks {
        by_id.insert(id_of(t), t);
    }
    if by_id.is_empty() {
        return Ok(Vec::new());
    }
    // `max(by_id, key=lambda t: (wave[t], t))`：先比波次再比 ID，**ID 也进键**，所以并列时
    // 取的是最大 ID（不是「先出现的那个」）。少了这半句，真实树上就会挑出另一条同样长但
    // 不同起点的链——生成块整段跟着变，`--check` 会红在「已过期」上。
    let mut end: Option<(i64, String)> = None;
    let mut seen_ids: BTreeSet<String> = BTreeSet::new();
    for t in tasks {
        let tid = id_of(t);
        if !seen_ids.insert(tid.clone()) {
            continue;
        }
        let Some(&w) = wave.get(&tid) else { continue };
        if end
            .as_ref()
            .is_none_or(|(bw, btid)| (w, &tid) > (*bw, btid))
        {
            end = Some((w, tid));
        }
    }
    let mut chain = Vec::new();
    let mut cur = match end {
        Some((_, t)) => t,
        None => return Ok(Vec::new()),
    };
    chain.push(cur.clone());
    let mut seen: BTreeSet<String> = BTreeSet::new();
    seen.insert(cur.clone());
    while let Some(t) = by_id.get(&cur) {
        let list = match t.get("deps") {
            Some(Json::Array(items)) => items
                .iter()
                .map(|x| py_str_json(Some(x)))
                .collect::<Vec<_>>(),
            // 缺键与「写了但不是列表」是两回事：后者若报「没写」会把人引向错的修法
            // （去补一个 `[]`，而不是去看那个字符串）。措辞与 `validate` 同形。
            Some(v) => {
                return Err(format!(
                    "{cur} 的 deps 不是列表（拿到 {}）：无法算最长依赖链",
                    v.type_name()
                ));
            }
            None => return Err(format!("{cur} 没写 deps，无法算最长依赖链")),
        };
        let deps: Vec<String> = list.into_iter().filter(|d| by_id.contains_key(d)).collect();
        if deps.is_empty() {
            break;
        }
        let mut best: Option<(i64, String)> = None;
        for d in &deps {
            let Some(dw) = wave.get(d) else { continue };
            match best {
                None => best = Some((*dw, d.clone())),
                Some((bw, _)) if *dw > bw => best = Some((*dw, d.clone())),
                _ => {}
            }
        }
        let Some((_, nxt)) = best else { break };
        if !seen.insert(nxt.clone()) {
            return Err(format!(
                "依赖成环，最长链算不出来：{} → {}",
                chain.join(" → "),
                nxt
            ));
        }
        cur = nxt;
        chain.push(cur.clone());
    }
    chain.reverse();
    Ok(chain)
}

// ── 校验 ────────────────────────────────────────────────────────────────────

/// 十五类判据，**顺序就是报错顺序**：两侧对账时先比条数再比逐字文本，顺序歪了整段 stderr
/// 都对不上，而「哪条先说」本身是有用的信息（ID 与任务数先说，因为后面的每一项都靠 ID）。
fn validate(doc: &Json) -> Vec<String> {
    let mut errors: Vec<String> = Vec::new();
    let tasks: Vec<&Json> = match doc.get("tasks") {
        Some(Json::Array(items)) => items.iter().collect(),
        _ => Vec::new(),
    };
    let frozen = frozen_of(doc);

    if tasks.len() != EXPECTED {
        errors.push(format!("任务数必须是 {EXPECTED}，当前 {}", tasks.len()));
    }

    let mut seen: BTreeSet<String> = BTreeSet::new();
    let ids: Vec<String> = tasks.iter().map(|t| get_text(t, "id")).collect();
    for tid in &ids {
        if !id_shape_ok(tid) {
            errors.push(format!(
                "ID 格式不对：{}（应为 T001..T100）",
                py_repr_json(Some(&Json::Str(tid.clone())))
            ));
        }
        if seen.contains(tid) {
            errors.push(format!("ID 重复：{tid}"));
        }
        seen.insert(tid.clone());
    }

    let expected_ids: Vec<String> = (1..=EXPECTED).map(|i| format!("T{i:03}")).collect();
    if ids != expected_ids {
        let missing: Vec<String> = expected_ids
            .iter()
            .filter(|i| !seen.contains(*i))
            .cloned()
            .collect();
        if missing.is_empty() {
            errors.push("ID 顺序不对：应按 T001..T100 升序排列".to_string());
        } else {
            errors.push(format!("ID 缺号：{}", missing.join(" ")));
        }
    }

    for t in &tasks {
        let tid = t
            .get("id")
            .map(|v| py_str_json(Some(v)))
            .unwrap_or_else(|| "?".to_string());
        for f in ["title", "why", "accept", "area", "kind", "size", "status"] {
            let filled = match t.get(f) {
                // `str(t.get(f, "")).strip()`：缺键 / 空串是空；`null` 打成 "None"、`0` 打成
                // "0"，在 python 里都算「填了」。这条判据只抓空白，不抓类型。
                None => false,
                Some(Json::Str(s)) => !py_strip(s).is_empty(),
                Some(v) => !py_strip(&py_str_json(Some(v))).is_empty(),
            };
            if !filled {
                errors.push(format!("{tid} 缺 {f}"));
            }
        }
        // `t.get("area") not in AREA_NAME`：只有字符串能命中，所以缺键、`null`、数字
        // 全是「未知」。python 对 list / dict 会抛 TypeError（unhashable），这里同样算未知。
        if !matches!(t.get("area"), Some(Json::Str(s)) if area_name(s).is_some()) {
            errors.push(format!("{} 的 area 未知：{}", tid, get_repr(t, "area")));
        }
        if !matches!(t.get("kind"), Some(Json::Str(s)) if kind_name(s).is_some()) {
            errors.push(format!("{} 的 kind 未知：{}", tid, get_repr(t, "kind")));
        }
        if !matches!(t.get("size"), Some(Json::Str(s)) if size_name(s).is_some()) {
            errors.push(format!("{} 的 size 未知：{}", tid, get_repr(t, "size")));
        }
        if !matches!(get_text(t, "status").as_str(), "todo" | "done") {
            errors.push(format!("{tid} 的 status 只能是 todo/done"));
        }
        let files = get_list(t, "files");
        if !truthy(t.get("files")) {
            errors.push(format!("{tid} 没写 files：并行时无法判断会不会撞"));
        }
        for p in &files {
            if !ALLOWED_PREFIXES.iter().any(|pre| p.starts_with(pre)) {
                errors.push(format!("{tid} 的文件路径越界：{p}"));
            }
        }
        if truthy(t.get("external")) && py_strip(&get_text(t, "externalWhy")).is_empty() {
            errors.push(format!("{tid} 标了 external 却没写 externalWhy"));
        }
        if get_text(t, "accept").chars().count() < 12 {
            errors.push(format!("{tid} 的验收太短，等于没写（<12 字）"));
        }
        // `steps` 是给「大」任务拆的中间检查点：大任务最容易卡住一天还说不清卡在哪。
        // 有就必须至少两步，且每步是一条能判「过没过」的话。`is not None` 而不是真值：
        // 显式写 `"steps": null` 就是「不拆」，写 `[]` 才是「拆了但没内容」。
        match t.get("steps") {
            None | Some(Json::Null) => {}
            Some(Json::Array(items)) if items.len() >= 2 => {
                for (i, s) in items.iter().enumerate() {
                    if py_strip(&py_str_json(Some(s))).chars().count() < 8 {
                        errors.push(format!(
                            "{tid} 的 steps 第 {} 步太短，看不出做没做完",
                            i + 1
                        ));
                    }
                }
            }
            Some(_) => {
                errors.push(format!("{tid} 的 steps 至少两步：一步到位的大任务等于没拆"));
            }
        }
    }

    let mut by_id: HashMap<String, &Json> = HashMap::new();
    for t in &tasks {
        by_id.insert(id_of(t), t);
    }
    for t in &tasks {
        let tid = id_of(t);
        for d in get_list(t, "deps") {
            if d == tid {
                errors.push(format!("{tid} 依赖自己"));
            } else if !by_id.contains_key(&d) {
                errors.push(format!("{tid} 依赖不存在的 {d}"));
            }
        }
    }

    let (wave, cyc) = waves_of(&tasks);
    errors.extend(cyc);

    // 同波次文件必须两两不相交，否则「并行」是假的。
    // `wave.get(t["id"], 1)` 的默认值 1 是给「没进波次表」的形状兜底（重复 ID 会走到）。
    let mut buckets: BTreeMap<i64, Vec<&Json>> = BTreeMap::new();
    for t in &tasks {
        let w = wave.get(&id_of(t)).copied().unwrap_or(1);
        buckets.entry(w).or_default().push(t);
    }
    for (w, group) in &buckets {
        let mut owner: HashMap<String, String> = HashMap::new();
        for t in group {
            let tid = id_of(t);
            for p in get_list(t, "files") {
                if let Some(prev) = owner.get(&p) {
                    if *prev != tid {
                        errors.push(format!(
                            "第 {w} 波里 {prev} 与 {tid} 都改 {p}——不能并行，让其中一个依赖另一个"
                        ));
                    }
                }
                owner.insert(p, tid.clone());
            }
        }
    }

    // 冻结产物一律不许碰。
    for t in &tasks {
        let tid = id_of(t);
        for p in get_list(t, "files") {
            for f in &frozen {
                let dir = f.trim_end_matches('/');
                if p == *f || p.starts_with(&format!("{dir}/")) {
                    errors.push(format!("{tid} 改了冻结产物 {p}"));
                }
            }
        }
    }

    errors
}

/// 汇总数字。`pct` 走 [`fixed_half_even`]：python 的 `round()` 是 ties-to-even，
/// `round(2.5) == 2`，标准库的 `2.5f64.round()` 给 3。
struct Stats {
    total: usize,
    done: usize,
    todo: usize,
    external: usize,
    pct: String,
    depth: i64,
    size: Vec<(&'static str, &'static str, usize)>,
}

fn stats(tasks: &[&Json], wave: &HashMap<String, i64>) -> Stats {
    let done = tasks.iter().filter(|t| status_of(t) == "done").count();
    let external = tasks.iter().filter(|t| truthy(t.get("external"))).count();
    let size: Vec<(&'static str, &'static str, usize)> = SIZES
        .iter()
        .map(|(k, name)| {
            let n = tasks.iter().filter(|t| get_text(t, "size") == *k).count();
            (*k, *name, n)
        })
        .collect();
    let pct = if tasks.is_empty() {
        "0".to_string()
    } else {
        fixed_half_even((done * 100) as f64 / tasks.len() as f64, 0)
    };
    Stats {
        total: tasks.len(),
        done,
        todo: tasks.len() - done,
        external,
        pct,
        depth: wave.values().copied().max().unwrap_or(0),
        size,
    }
}

// ── 渲染：生成块、进度行、交活单 ────────────────────────────────────────────

/// 生成块的正文（不含首尾标记）。`Err` 的两个来源：缺字段（差异 3）与算不出最长链（差异 1）。
fn emit_md(doc: &Json) -> Result<String, String> {
    let tasks = tasks_of(doc)?;
    let (wave, _) = waves_of(&tasks);
    let s = stats(&tasks, &wave);
    let size_txt = s
        .size
        .iter()
        .map(|(_, name, v)| format!("{name} {v}"))
        .collect::<Vec<_>>()
        .join(" / ");

    let mut out: Vec<String> = Vec::new();
    out.push("### 进度".to_string());
    out.push(String::new());
    out.push("| 指标 | 值 |".to_string());
    out.push("|---|---|".to_string());
    out.push(format!("| 任务总数 | {} |", s.total));
    out.push(format!("| 已完成 | {} |", s.done));
    out.push(format!("| 待办 | {} |", s.todo));
    out.push(format!("| 受外部条件阻塞 | {} |", s.external));
    out.push(format!("| 完成率 | {}% |", s.pct));
    out.push(format!("| 波次深度 | {} |", s.depth));
    out.push(format!("| 规模分布 | {size_txt} |"));
    out.push(String::new());

    // 剩余工作量单独成表。100 行的清单里，读的人真正要找的是「还剩哪些」——
    // 让他从 100 行里筛，等于没做这件事。
    let mut left: Vec<&Json> = tasks
        .iter()
        .copied()
        .filter(|t| status_of(t) != "done" && !truthy(t.get("external")))
        .collect();
    left.sort_by_key(|t| (wave.get(&id_of(t)).copied().unwrap_or(0), id_of(t)));
    out.push(format!("### 可派单的剩余任务（{} 项，按波次）", left.len()));
    out.push(String::new());
    out.push(
        "同一波的可以同时派给不同 Agent（`files` 已校验两两不相交）。每行 `files` 就是它的\
         所有权边界：**只碰这些文件**，碰别的就是撞车。"
            .to_string(),
    );
    out.push(String::new());
    out.push("| 波次 | ID | 任务 | 规模 | 碰哪些文件 | 验收 |".to_string());
    out.push("|---|---|---|---|---|---|".to_string());
    for t in &left {
        let tid = id_of(t);
        let title = req_text(t, "title", &tid)?;
        let accept = req_text(t, "accept", &tid)?;
        let size = size_name(&get_text(t, "size"))
            .ok_or_else(|| format!("{tid} 的 size 未知：{}，无法渲染", get_repr(t, "size")))?;
        let files = req_list(t, "files", &tid)?;
        let shown = files
            .iter()
            .map(|f| {
                let base = f.rsplit('/').next().unwrap_or(f);
                format!("`{base}`")
            })
            .collect::<Vec<_>>()
            .join(" ");
        let shown = if shown.is_empty() {
            "—".to_string()
        } else {
            shown
        };
        out.push(format!(
            "| {} | {tid} | {title} | {size} | {shown} | {accept} |",
            wave.get(&tid).copied().unwrap_or(0)
        ));
    }
    out.push(String::new());

    let mut wave_ids: BTreeMap<i64, Vec<String>> = BTreeMap::new();
    for t in &tasks {
        if status_of(t) != "done" {
            wave_ids
                .entry(wave.get(&id_of(t)).copied().unwrap_or(0))
                .or_default()
                .push(id_of(t));
        }
    }
    if !wave_ids.is_empty() {
        out.push("按波派单（只输出未完成的，可直接贴进另一个 Agent 的 prompt）：".to_string());
        out.push(String::new());
        for (w, ids) in &wave_ids {
            out.push(format!(
                "- 第 {w} 波 {} 项：`just task-graph-wave {w}`",
                ids.len()
            ));
        }
        out.push(String::new());
    }

    // 「此刻能开工」比「第几波」更实用：波次是拓扑分层，不等于现在就能做。
    // 依赖没完成的项，派出去只会让那个 Agent 等，还要重新解释背景。
    let done_ids: BTreeSet<String> = tasks
        .iter()
        .filter(|t| status_of(t) == "done")
        .map(|t| id_of(t))
        .collect();
    let ready: Vec<&Json> = tasks
        .iter()
        .copied()
        .filter(|t| {
            status_of(t) != "done" && get_list(t, "deps").iter().all(|d| done_ids.contains(d))
        })
        .collect();
    if !ready.is_empty() {
        let open_now: Vec<String> = ready
            .iter()
            .filter(|t| !truthy(t.get("external")))
            .map(|t| id_of(t))
            .collect();
        let blocked_now: Vec<String> = ready
            .iter()
            .filter(|t| truthy(t.get("external")))
            .map(|t| id_of(t))
            .collect();
        out.push(format!(
            "### 此刻就能开工（{} 项：依赖都已完成）",
            ready.len()
        ));
        out.push(String::new());
        let joined = open_now.join(" ");
        out.push(format!(
            "可派给 Agent 的：{}",
            if joined.is_empty() { "无" } else { &joined }
        ));
        if !blocked_now.is_empty() {
            out.push(String::new());
            out.push(format!(
                "卡在外部条件、只能先做准备的：{}",
                blocked_now.join(" ")
            ));
        }
        if !open_now.is_empty() {
            out.push(String::new());
            out.push(format!(
                "一条命令取它们的交货单：`just task-graph-packet {}`",
                open_now.join(",")
            ));
        }
        out.push(String::new());
    }

    out.push("### 波次（由依赖算出，不能手写）".to_string());
    out.push(String::new());
    out.push("同一波里的任务互不依赖、文件互不相交，可以同时派给不同 Agent。".to_string());
    out.push(String::new());
    out.push("| 波次 | 任务数 | 受阻 | 可并行 | 任务 |".to_string());
    out.push("|---|---|---|---|---|".to_string());
    let mut buckets: BTreeMap<i64, Vec<&Json>> = BTreeMap::new();
    for t in &tasks {
        buckets
            .entry(wave.get(&id_of(t)).copied().unwrap_or(0))
            .or_default()
            .push(t);
    }
    for (w, group) in &buckets {
        let ext = group.iter().filter(|t| truthy(t.get("external"))).count();
        let par = if group.len() > 1 {
            "是（文件已校验不撞）"
        } else {
            "—（单任务）"
        };
        let ids: Vec<String> = group.iter().map(|t| id_of(t)).collect();
        out.push(format!(
            "| {w} | {} | {ext} | {par} | {} |",
            group.len(),
            ids.join(" ")
        ));
    }
    out.push(String::new());

    let chain = longest_chain(&tasks, &wave)?;
    out.push(format!(
        "**最长依赖链**（{} 项，串行不可省）：{}",
        chain.len(),
        chain.join(" → ")
    ));
    out.push(String::new());

    for (key, name) in AREAS {
        let group: Vec<&Json> = tasks
            .iter()
            .copied()
            .filter(|t| get_text(t, "area") == key)
            .collect();
        if group.is_empty() {
            continue;
        }
        out.push(format!("### {name}（{key}，{} 项）", group.len()));
        out.push(String::new());
        out.push("| ID | 任务 | 类型 | 规模 | 依赖 | 验收 |".to_string());
        out.push("|---|---|---|---|---|---|".to_string());
        for t in &group {
            let tid = id_of(t);
            let title = req_text(t, "title", &tid)?;
            let accept = req_text(t, "accept", &tid)?;
            let dep = req_list(t, "deps", &tid)?.join(" ");
            let dep = if dep.is_empty() {
                "—".to_string()
            } else {
                dep
            };
            let kind = kind_name(&get_text(t, "kind"))
                .ok_or_else(|| format!("{tid} 的 kind 未知：{}，无法渲染", get_repr(t, "kind")))?;
            let size = size_name(&get_text(t, "size"))
                .ok_or_else(|| format!("{tid} 的 size 未知：{}，无法渲染", get_repr(t, "size")))?;
            let status = if status_of(t) == "done" { "✅ " } else { "" };
            out.push(format!(
                "| {tid} | {status}{title} | {kind} | {size} | {dep} | {accept} |"
            ));
        }
        out.push(String::new());
    }

    let ext: Vec<&Json> = tasks
        .iter()
        .copied()
        .filter(|t| truthy(t.get("external")))
        .collect();
    out.push(format!(
        "### 卡在外部条件（{} 项，Agent 不能独自关掉）",
        ext.len()
    ));
    out.push(String::new());
    out.push("| ID | 任务 | 卡在哪 |".to_string());
    out.push("|---|---|---|".to_string());
    for t in &ext {
        let tid = id_of(t);
        let title = req_text(t, "title", &tid)?;
        let why = req_text(t, "externalWhy", &tid)?;
        out.push(format!("| {tid} | {title} | {why} |"));
    }
    out.push(String::new());
    Ok(out.join("\n"))
}

/// 第一页（`docs/START_HERE_ZH.md`，给第一次打开仓库的 AI）里也有进度数字。
/// 那两个数字手抄一次就过期一次，而这份文档恰好是别人判断「还剩多少」的唯一依据——
/// 抄错的进度比没有进度更坏：下一个人会照着过期数字决定要不要开工。
///
/// 口径与 `--status` 完全一致（同一个 `stats()`），不另算一套——两处各自维护的进度迟早会
/// 一个把受阻算进待办、一个不算，然后没人知道该信哪个。
fn progress_block(doc: &Json) -> Result<String, String> {
    let tasks = tasks_of(doc)?;
    let (wave, _) = waves_of(&tasks);
    let s = stats(&tasks, &wave);
    let mut by_id: HashMap<String, &Json> = HashMap::new();
    for t in &tasks {
        by_id.insert(id_of(t), t);
    }
    // 依赖里没完成的项。`by_id[d]` 在 python 是直接取键，但那一步之前 validate 已经报过
    // 「依赖不存在的 X」；这里对不上的依赖按「未完成」算，方向是更红。
    let open_deps = |t: &&Json| -> Vec<String> {
        get_list(t, "deps")
            .into_iter()
            .filter(|d| by_id.get(d).map(|x| status_of(x) != "done").unwrap_or(true))
            .collect()
    };
    let left: Vec<&Json> = tasks
        .iter()
        .copied()
        .filter(|t| status_of(t) != "done")
        .collect();
    let ready: Vec<String> = left
        .iter()
        .filter(|t| !truthy(t.get("external")) && open_deps(t).is_empty())
        .map(|t| id_of(t))
        .collect();
    let stuck: Vec<String> = left
        .iter()
        .filter(|t| truthy(t.get("external")) && open_deps(t).is_empty())
        .map(|t| id_of(t))
        .collect();
    let ids = |xs: &[String]| -> String {
        if xs.is_empty() {
            "无".to_string()
        } else {
            xs.join(" ")
        }
    };
    let line = format!(
        "当前进度：**完成 {} / {}（{}%）**，待办 {}，受阻 {}；此刻可开工 {} 项 —— {}。\
         另 {} 项卡在外部条件（{}）。",
        s.done,
        s.total,
        s.pct,
        s.todo,
        s.external,
        ready.len(),
        ids(&ready),
        stuck.len(),
        ids(&stuck),
    );
    Ok(format!("{FBEGIN}\n{line}\n{FEND}"))
}

fn doc_block(doc: &Json) -> Result<String, String> {
    Ok(format!("{BEGIN}\n\n{}\n{END}", emit_md(doc)?))
}

/// `text[:text.index(b)] + block + text[text.index(e)+len(e):]`。
/// 任一端缺失返回 `None`（python 抛 ValueError，调用方各自给出退 1 的话）。
fn swap_block(text: &str, begin: &str, end: &str, block: &str) -> Option<String> {
    let b = text.find(begin)?;
    let e = text.find(end)?;
    Some(format!("{}{}{}", &text[..b], block, &text[e + end.len()..]))
}

fn check_doc(doc: &Json, doc_path: &Path, errors: &mut Vec<String>) {
    // 先算块再查文档：python 就是这个顺序，于是「生成块算不出来」（环、缺字段）会在
    // 这里变成一条校验错误，而不是让 `--check` 挂住或抛 traceback。
    let block = match doc_block(doc) {
        Ok(b) => b,
        Err(e) => {
            errors.push(format!("生成块算不出来：{e}"));
            return;
        }
    };
    if !doc_path.is_file() {
        errors.push(format!("缺 {DOC_REL}（先建骨架，再 --sync）"));
        return;
    }
    let text = match py_read_text(doc_path) {
        Ok(t) => t,
        Err(e) => {
            errors.push(format!("读不到 {DOC_REL}：{e}"));
            return;
        }
    };
    if !text.contains(BEGIN) || !text.contains(END) {
        errors.push("文档里没有 TASKGRAPH 生成块标记".to_string());
        return;
    }
    let cur = between(&text, BEGIN, END).unwrap_or_default();
    if py_strip(&cur) != py_strip(&block) {
        errors.push("文档里的生成块已过期，跑 `just task-graph-sync`".to_string());
    }
}

fn check_first(doc: &Json, first_path: &Path, errors: &mut Vec<String>) {
    // 第一页的进度块：缺标记 = 红（说明有人把生成块换成了手写），过期 = 红。
    if !first_path.is_file() {
        return;
    }
    let text = match py_read_text(first_path) {
        Ok(t) => t,
        Err(e) => {
            errors.push(format!("读不到 {FIRST_REL}：{e}"));
            return;
        }
    };
    if !text.contains(FBEGIN) || !text.contains(FEND) {
        errors.push(format!(
            "{FIRST_REL} 缺进度块标记：进度不许手写，把「当前进度」那一段换回 PROGRESS 生成块\
             再 --sync"
        ));
        return;
    }
    let block = match progress_block(doc) {
        Ok(b) => b,
        Err(e) => {
            errors.push(format!("进度块算不出来：{e}"));
            return;
        }
    };
    let cur = between(&text, FBEGIN, FEND).unwrap_or_default();
    if py_strip(&cur) != py_strip(&block) {
        errors.push(format!(
            "{FIRST_REL} 的进度块已过期，跑 `just task-graph-sync`"
        ));
    }
}

/// 把一个任务渲染成交货单：能整段贴进子 Agent 的 prompt，不用再解释背景。
/// 第二个返回项是「要的 ID 是否都存在」——不存在时 python 退 0，这里退 1（差异 5）。
fn emit_packet(
    tasks: &[&Json],
    want: &[String],
    wave: &HashMap<String, i64>,
) -> Result<(String, bool), String> {
    let mut by_id: HashMap<String, &Json> = HashMap::new();
    for t in tasks {
        by_id.insert(id_of(t), t);
    }
    let missing: Vec<String> = want
        .iter()
        .filter(|i| !by_id.contains_key(*i))
        .cloned()
        .collect();
    if !missing.is_empty() {
        return Ok((format!("找不到这些任务：{}", missing.join(" ")), false));
    }
    let mut out: Vec<String> = Vec::new();
    for tid in want {
        let t = match by_id.get(tid) {
            Some(t) => *t,
            None => continue,
        };
        let deps = req_list(t, "deps", tid)?;
        let dep_txt = if deps.is_empty() {
            "无（可直接开工）".to_string()
        } else {
            format!("{}（须先完成）", deps.join("、"))
        };
        out.push(format!("## {tid} {}", req_text(t, "title", tid)?));
        out.push(String::new());
        out.push(format!(
            "- 方向：{} / 类型：{} / 规模：{} / 波次：{}",
            area_name(&get_text(t, "area")).ok_or_else(|| {
                format!("{tid} 的 area 未知：{}，无法渲染", get_repr(t, "area"))
            })?,
            kind_name(&get_text(t, "kind")).ok_or_else(|| {
                format!("{tid} 的 kind 未知：{}，无法渲染", get_repr(t, "kind"))
            })?,
            size_name(&get_text(t, "size")).ok_or_else(|| {
                format!("{tid} 的 size 未知：{}，无法渲染", get_repr(t, "size"))
            })?,
            wave.get(tid).copied().unwrap_or(0)
        ));
        out.push(format!("- 为什么做：{}", req_text(t, "why", tid)?));
        let files = req_list(t, "files", tid)?;
        let listed: Vec<String> = files.iter().map(|p| format!("`{p}`")).collect();
        out.push(format!(
            "- 只许改这些文件（越界即退回）：{}",
            listed.join("、")
        ));
        out.push(format!("- 依赖：{dep_txt}"));
        out.push(format!("- 验收：{}", req_text(t, "accept", tid)?));
        if truthy(t.get("steps")) {
            out.push("- 中间检查点（做到哪算到哪，卡住时先说卡在第几步）：".to_string());
            if let Some(Json::Array(items)) = t.get("steps") {
                for (i, s) in items.iter().enumerate() {
                    out.push(format!("  {}. [ ] {}", i + 1, py_str_json(Some(s))));
                }
            }
        }
        out.push(
            "- 交活时贴：验收命令的真实输出 + `just check` 的最终一行（不接受「已完成」）"
                .to_string(),
        );
        if truthy(t.get("external")) {
            out.push(format!("- 外部阻塞：{}", req_text(t, "externalWhy", tid)?));
        }
        out.push(String::new());
    }
    Ok((out.join("\n"), true))
}

// ── 命令行 ──────────────────────────────────────────────────────────────────

/// 对应原脚本的模块 docstring（`--help` 打它）。用法那几行换成 just 配方是差异 6 的一部分：
/// 脚本删掉之后，帮助文本里不许再教一条跑不通的命令。
const HELP: &str = "\
100 项任务图的自检器 —— 计划本身也要能被判死。

为什么需要它：一份「100 个小任务」的清单最容易烂在两处。
一是**假**：IDs 重复、依赖成环、验收写成「做完就行」；
二是**不能并行**：同一波次里两个任务改同一个文件，派给两个 Agent 就是互相覆盖。
所以这里把四件事写成机器可判的：

  1. 100 个任务，ID 形如 T001..T100，唯一且不跳号
  2. 依赖必须存在、不许自指、不许成环；波次由依赖算出，不手写
  3. 同一波次内 `files` 两两不相交（这才是「可并行」的硬条件）
  4. 每项都有可执行验收；受外部条件阻塞的必须写清卡在哪

用法：
  just task-graph                    # 校验 + 两份文档是否过期（CI/just 用这个）
  just task-graph-sync               # 重写生成块（任务图文档 + 第一页的进度）
  just task-graph-status             # 只看进度与阻塞（图不合法时退出 1）
  just task-graph-wave 1             # 第 1 波未完成任务的交活单（--all 连已完成的一起打）
  just task-graph-packet T006,T007   # 指定任务的交活单

退出码：0 通过；1 有校验失败、文档过期或图算不出来；2 用法或参数问题。";

/// 把 `main::parse` 的通用「缺值」换成原脚本那句更有用的提示，其余报错原样返回。
///
/// 单独抽出来是为了能断言：这两句话只在 stderr 里出现，没有任何判定结果会因为它写错而变红，
/// 靠端到端对账以外的手段抓不到它。
fn hint_missing_value(err: &str) -> String {
    match err {
        "--wave 缺值" => "--wave 后面要跟波次号，如 --wave 1".to_string(),
        "--packet 缺值" => "--packet 后面要跟任务 ID，逗号分隔，如 T006,T007".to_string(),
        other => other.to_string(),
    }
}

/// 带值参数取**第一次出现**后面那个 token（等号形等价）。
///
/// 原脚本用 `argv.index("--wave")` 再取下一项，重复给同一个参数时只看第一处；
/// `main::parse` 返回的是 map，后写覆盖先写。照 map 走，`--wave 1 --wave 2` 两侧就不是
/// 同一波，`--packet A --packet B` 就不是同一份交活单——这不是文案差异，是答了另一个问题。
/// 存在性仍交给 `parsed.flags`（未知参数、缺值都在那里拦下），这里只对齐「取哪个值」。
fn first_value<'a>(argv: &'a [String], flag: &str) -> Option<&'a str> {
    let inline = format!("{flag}=");
    argv.iter().enumerate().find_map(|(i, a)| {
        if a == flag {
            argv.get(i + 1).map(String::as_str)
        } else {
            a.strip_prefix(&inline)
        }
    })
}

pub(crate) fn cli(argv: &[String]) -> u8 {
    let parsed = match crate::parse(
        argv,
        &["root", "wave", "packet"],
        &["check", "sync", "status", "md", "all", "help", "selftest"],
    ) {
        Ok(p) => p,
        Err(err) => {
            eprintln!("{}", hint_missing_value(&err));
            eprintln!(
                "  assay-gates task-graph [--root <仓库根>] \
                 [--check|--sync|--status|--md|--wave N [--all]|--packet IDS [--all]|--selftest]"
            );
            return 2;
        }
    };
    if parsed.has("help") {
        println!("{HELP}");
        return 0;
    }
    // 一个参数都不给：原脚本打 docstring 退 2（「你要跑哪一支」这件事没答案），照搬退码。
    if argv.is_empty() {
        println!("{HELP}");
        return 2;
    }
    if parsed.has("selftest") {
        return selftest();
    }
    let root = crate::flag_path(&parsed, "root")
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    // python 的 ROOT 来自 `Path(__file__).resolve()`，本就是归一过的绝对路径；报错与日志里
    // 带的是相对它的相对路径，这里不归一就会打出 `./docs/...` 这种两侧不同的形状。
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
    let tasks = match tasks_of(&doc) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let errors = validate(&doc);
    let (wave, _) = waves_of(&tasks);
    let s = stats(&tasks, &wave);

    if parsed.flags.contains_key("packet") {
        let v = first_value(argv, "--packet").unwrap_or_default();
        let ids: Vec<String> = v.split(',').map(str::to_string).collect();
        return match emit_packet(&tasks, &ids, &wave) {
            Ok((text, found)) => {
                println!("{text}");
                if found {
                    0
                } else {
                    1
                }
            }
            Err(e) => {
                eprintln!("{e}");
                1
            }
        };
    }

    if parsed.flags.contains_key("wave") {
        let Some(w) = wave_number(first_value(argv, "--wave").unwrap_or_default()) else {
            eprintln!("--wave 后面要跟波次号，如 --wave 1");
            return 2;
        };
        // 默认只输出**未完成**的：派给第二个 Agent 的应该是「还没做的」。
        // 原来把这一波全部（含 ✅）都打出来，接手的人会照着清单把做完的再做一遍，
        // 而且不会有人察觉——这正是「清单不更新就等于没有清单」。
        let group: Vec<String> = tasks
            .iter()
            .filter(|t| wave.get(&id_of(t)).copied() == Some(w))
            .filter(|t| parsed.has("all") || status_of(t) != "done")
            .map(|t| id_of(t))
            .collect();
        if group.is_empty() {
            let done_here = tasks
                .iter()
                .filter(|t| wave.get(&id_of(t)).copied() == Some(w) && status_of(t) == "done")
                .count();
            println!("第 {w} 波没有未完成的任务（这一波 {done_here} 项都已完成）");
            return 0;
        }
        return match emit_packet(&tasks, &group, &wave) {
            Ok((text, _)) => {
                println!("{text}");
                0
            }
            Err(e) => {
                eprintln!("{e}");
                1
            }
        };
    }

    if parsed.has("sync") {
        if !errors.is_empty() {
            eprintln!("先修校验错误，再同步文档：");
            for e in &errors {
                eprintln!("  ✗ {e}");
            }
            return 1;
        }
        let block = match doc_block(&doc) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("生成块算不出来：{e}");
                return 1;
            }
        };
        let text = match py_read_text(&doc_path) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("读不到 {DOC_REL}：{e}");
                return 1;
            }
        };
        let new = match swap_block(&text, BEGIN, END, &block) {
            Some(n) => n,
            None => {
                eprintln!("{DOC_REL} 里没有 TASKGRAPH 生成块标记，无从替换");
                return 1;
            }
        };
        if let Err(e) = std::fs::write(&doc_path, new) {
            eprintln!("写不了 {DOC_REL}：{e}");
            return 1;
        }
        if first_path.is_file() {
            let first = match py_read_text(&first_path) {
                Ok(t) => Some(t),
                Err(e) => {
                    eprintln!("读不到 {FIRST_REL}：{e}");
                    None
                }
            };
            if let Some(first) = first {
                if first.contains(FBEGIN) && first.contains(FEND) {
                    let pb = match progress_block(&doc) {
                        Ok(b) => b,
                        Err(e) => {
                            eprintln!("进度块算不出来：{e}");
                            return 1;
                        }
                    };
                    match swap_block(&first, FBEGIN, FEND, &pb) {
                        Some(n) => {
                            if let Err(e) = std::fs::write(&first_path, n) {
                                eprintln!("写不了 {FIRST_REL}：{e}");
                                return 1;
                            }
                            println!("已同步 {FIRST_REL}");
                        }
                        None => eprintln!("⚠ {FIRST_REL} 的进度块标记不完整，跳过（--check 会红）"),
                    }
                } else {
                    eprintln!("⚠ {FIRST_REL} 没有进度块标记，跳过（--check 会红）");
                }
            }
        }
        println!("已同步 {DOC_REL}");
        return 0;
    }

    if parsed.has("md") {
        return match emit_md(&doc) {
            Ok(text) => {
                println!("{text}");
                0
            }
            Err(e) => {
                eprintln!("{e}");
                1
            }
        };
    }

    if parsed.has("status") {
        // `--status` 也必须先过校验：图本身不合法时（ID 缺号、依赖成环、同波撞文件、
        // 任务数不是 100）算出来的「完成 N / M」没有意义——分母都不对，报绿等于
        // 给错数字背书。
        if !errors.is_empty() {
            eprintln!("任务图不合法，下面的进度不可信：");
            for e in &errors {
                eprintln!("  ✗ {e}");
            }
            return 1;
        }
        println!(
            "任务 {}：完成 {}（{}%），待办 {}，受阻 {}",
            s.total, s.done, s.pct, s.todo, s.external
        );
        let left: Vec<String> = tasks
            .iter()
            .filter(|t| status_of(t) != "done")
            .map(|t| id_of(t))
            .collect();
        println!("  还剩 {} 项 —— {}", left.len(), left.join(" "));
        let mut waves: Vec<i64> = tasks
            .iter()
            .filter_map(|t| wave.get(&id_of(t)).copied())
            .collect();
        waves.sort_unstable();
        waves.dedup();
        for w in waves {
            let group: Vec<String> = tasks
                .iter()
                .filter(|t| wave.get(&id_of(t)).copied() == Some(w) && status_of(t) != "done")
                .map(|t| id_of(t))
                .collect();
            if !group.is_empty() {
                println!(
                    "  第 {w} 波未完成：{} 项 —— {}",
                    group.len(),
                    group.join(" ")
                );
            }
        }
        // 这个数字的出处必须由它自己说出来。`status` 是人写的 todo/done，
        // `--check` 只校验取值合法，不校验「done 是否成立」；分母 `EXPECTED` 也是常量。
        // 所以完成率证明的是「清单没漏填」，不是「每项的执行结果真到位」。
        // 走 stderr：不污染上面几行的 stdout（别人可能在解析它）。
        eprintln!(
            "  ⚠ 计数来自 {GRAPH_REL} 的 status 字段（人工维护）：证明清单填满了，\
             不证明每一项的执行结果"
        );
        // 文档不必转述小节名：读者跑一次就知道去哪看。转述会写错，指路不会。
        eprintln!("  → 可开工 / 受阻明细见 --md");
        return 0;
    }

    if parsed.has("check") {
        let mut errs = errors.clone();
        check_doc(&doc, &doc_path, &mut errs);
        check_first(&doc, &first_path, &mut errs);
        if !errs.is_empty() {
            eprintln!("任务图校验失败：");
            for e in &errs {
                eprintln!("  ✗ {e}");
            }
            return 1;
        }
        println!(
            "任务图 OK：{} 项 / 完成 {} / 待办 {} / 受阻 {} / 波次 {} / 同波文件互不相交",
            s.total, s.done, s.todo, s.external, s.depth
        );
        return 0;
    }

    // 一个模式都没选（只给了 `--root` 这类修饰参数）：原脚本同样打 docstring 退 2。
    // 这里不能报「未知参数」——`--root` 是登记过的合法参数，说它未知是在撒谎。
    println!("{HELP}");
    2
}

/// `load()`：缺文件的话与 python 的 `sys.exit(f"找不到 {rel}")` 同（stderr 一行，退 1）。
fn load(root: &Path) -> Result<Json, String> {
    let path = root.join(GRAPH_REL);
    if !path.is_file() {
        return Err(format!("找不到 {GRAPH_REL}"));
    }
    let text = py_read_text(&path).map_err(|e| format!("读不到 {GRAPH_REL}：{e}"))?;
    crate::json_min::parse(&text).map_err(|e| format!("{GRAPH_REL} 不是合法 JSON：{e}"))
}

/// `argv[pos+1].isdigit()` 加 `int(...)`，但只认 ASCII（差异 4）。
fn wave_number(v: &str) -> Option<i64> {
    if v.is_empty() || !v.chars().all(is_py_digit) {
        return None;
    }
    v.parse().ok()
}

// ── 自测：造违规树，证明每一类判据都抓得住 ──────────────────────────────────

/// 一份 100 项的干净底本：ID 连续、无环、同波不撞文件、每项都有验收。
///
/// 波次刻意做成「90 项在第 1 波，T091←T090、T092←T091 排成一条链」：既有可并行的同波，
/// 也有一条能被 `longest_chain` 走到的链，还留了 10 项 todo 给剩余表与交活单。
fn base_graph() -> String {
    let mut ts: Vec<String> = Vec::new();
    for i in 1..=100usize {
        let area = AREAS[i % AREAS.len()].0;
        let kind = KINDS[i % KINDS.len()].0;
        let size = SIZES[i % SIZES.len()].0;
        let status = if i <= 90 { "done" } else { "todo" };
        let deps = match i {
            90 => "\"T089\"",
            91 => "\"T090\"",
            _ => "",
        };
        let extra = match i {
            99 => ",\"steps\":[\"第一步的话要够八字\",\"第二步的话也要够八字\"]",
            100 => ",\"external\":true,\"externalWhy\":\"要平台侧配合开接口\"",
            _ => "",
        };
        ts.push(format!(
            "{{\"id\":\"T{i:03}\",\"area\":\"{area}\",\"kind\":\"{kind}\",\"size\":\"{size}\",\
             \"status\":\"{status}\",\"title\":\"任务{i}\",\"why\":\"为什么要做这一项，写得够长\",\
             \"accept\":\"验收话术要长过十二个字才不会被判太短\",\
             \"files\":[\"crates/gates/src/t{i:03}.rs\"],\"deps\":[{deps}]{extra}}}"
        ));
    }
    // T090 有依赖，T091 依赖 T090：链是 T089 → T090 → T091（波次 1 → 2 → 3）。
    let mut out = String::from("{\"version\":1,\"frozen\":[\"web/reports\"],\"tasks\":[\n");
    out.push_str(&ts.join(",\n"));
    out.push_str("\n]}\n");
    out
}

/// 自测底本与变异的字面量。**变异目标统一用 `"…"` 转义而不是 `r#"…"#`**：
/// raw string 的终止符是第一处 `"#`，而 JSON 片段几乎总是以引号收尾，
/// `r#""k":"v""#` 的内容其实是 `"k":"v`（少一个引号）。这个坑在 `auditsrc::URL_PATTERN`
/// 的注释里已经记过一次，本轮自己又踩了一遍（见 D155）。
struct Case {
    name: &'static str,
    /// 对底本 JSON 做的字面替换（`None` = 不改）。
    tamper: Option<(&'static str, &'static str)>,
    /// 文档初始状态：`true` = 先跑一次 --sync 让块是对的。
    sync_first: bool,
    /// 第一页要不要带进度块标记。
    first_markers: bool,
    args: &'static [&'static str],
    want_rc: i32,
    want_in: &'static str,
    /// 这条用例断言的是「不会挂住」（python 在此死循环）。
    must_return: bool,
}

const CASES: &[Case] = &[
    Case {
        name: "干净图 --check",
        tamper: None,
        sync_first: true,
        first_markers: true,
        args: &["--check"],
        want_rc: 0,
        want_in: "任务图 OK：100 项 / 完成 90 / 待办 10 / 受阻 1 / 波次 3",
        must_return: false,
    },
    Case {
        name: "生成块过期",
        tamper: None,
        sync_first: false,
        first_markers: true,
        args: &["--check"],
        want_rc: 1,
        want_in: "生成块已过期",
        must_return: false,
    },
    Case {
        name: "第一页缺进度块标记",
        tamper: None,
        sync_first: true,
        first_markers: false,
        args: &["--check"],
        want_rc: 1,
        want_in: "缺进度块标记",
        must_return: false,
    },
    Case {
        name: "第一页进度块过期",
        tamper: Some(("\"status\":\"todo\"", "\"status\":\"done\"")),
        sync_first: true,
        first_markers: true,
        args: &["--check"],
        // 改完图不 --sync：任务数与 ID 都还是对的，只有两处块过期。
        want_rc: 1,
        want_in: "进度块已过期",
        must_return: false,
    },
    Case {
        name: "同波撞文件",
        tamper: Some((
            r#""files":["crates/gates/src/t007.rs"]"#,
            r#""files":["crates/gates/src/t006.rs"]"#,
        )),
        sync_first: true,
        first_markers: true,
        args: &["--check"],
        want_rc: 1,
        want_in: "不能并行，让其中一个依赖另一个",
        must_return: false,
    },
    Case {
        // 这条是 D155 的判据本体：环在贪心可达处，python 的 `--md` / `--check` 挂死。
        name: "依赖成环（不许挂死）",
        tamper: Some((r#""deps":["T089"]"#, r#""deps":["T091"]"#)),
        sync_first: true,
        first_markers: true,
        args: &["--md"],
        want_rc: 1,
        want_in: "依赖成环",
        must_return: true,
    },
    Case {
        name: "ID 缺号",
        tamper: Some(("\"id\":\"T042\"", "\"id\":\"T942\"")),
        sync_first: true,
        first_markers: true,
        args: &["--check"],
        want_rc: 1,
        want_in: "ID 缺号：T042",
        must_return: false,
    },
    Case {
        name: "验收太短",
        tamper: Some((
            "\"accept\":\"验收话术要长过十二个字才不会被判太短\"",
            "\"accept\":\"短\"",
        )),
        sync_first: true,
        first_markers: true,
        args: &["--status"],
        want_rc: 1,
        want_in: "的验收太短",
        must_return: false,
    },
    Case {
        name: "steps 只有一步",
        tamper: Some((
            r#""steps":["第一步的话要够八字","第二步的话也要够八字"]"#,
            r#""steps":["只有一步"]"#,
        )),
        sync_first: true,
        first_markers: true,
        args: &["--sync"],
        want_rc: 1,
        want_in: "steps 至少两步",
        must_return: false,
    },
    Case {
        name: "external 没写理由",
        tamper: Some((
            "\"externalWhy\":\"要平台侧配合开接口\"",
            "\"externalWhy\":\"\"",
        )),
        sync_first: true,
        first_markers: true,
        args: &["--check"],
        want_rc: 1,
        want_in: "标了 external 却没写 externalWhy",
        must_return: false,
    },
    Case {
        // 差异 7 的校验半边：python 把字符串逐字符当依赖，报四条「依赖不存在：T / 0 / 0 / 1」。
        name: "deps 不是列表（校验）",
        tamper: Some(("\"deps\":[]", "\"deps\":\"T001\"")),
        sync_first: true,
        first_markers: true,
        args: &["--status"],
        want_rc: 1,
        want_in: "的 deps 不是列表（拿到 str）",
        must_return: false,
    },
    Case {
        // 差异 7 的渲染半边：环/类型错落在最长链上时，python 这里退 0 并出一整张误读的图。
        name: "deps 不是列表在链尾（--md 更红）",
        tamper: Some(("\"deps\":[\"T090\"]", "\"deps\":\"T090\"")),
        sync_first: true,
        first_markers: true,
        args: &["--md"],
        want_rc: 1,
        want_in: "的 deps 不是列表（拿到 str）",
        must_return: false,
    },
    Case {
        name: "文件路径越界",
        tamper: Some((
            r#""files":["crates/gates/src/t003.rs"]"#,
            r#""files":["vendor/x.rs"]"#,
        )),
        sync_first: true,
        first_markers: true,
        args: &["--check"],
        want_rc: 1,
        want_in: "文件路径越界：vendor/x.rs",
        must_return: false,
    },
    Case {
        name: "碰了冻结产物",
        tamper: Some((
            r#""files":["crates/gates/src/t004.rs"]"#,
            r#""files":["web/reports/a.json"]"#,
        )),
        sync_first: true,
        first_markers: true,
        args: &["--check"],
        want_rc: 1,
        want_in: "改了冻结产物 web/reports/a.json",
        must_return: false,
    },
    Case {
        name: "area 未知",
        tamper: Some(("\"area\":\"gates\"", "\"area\":\"gatez\"")),
        sync_first: true,
        first_markers: true,
        args: &["--check"],
        want_rc: 1,
        want_in: "area 未知：'gatez'",
        must_return: false,
    },
    Case {
        name: "packet 找不到的任务",
        tamper: None,
        sync_first: true,
        first_markers: true,
        args: &["--packet", "T091,T999"],
        want_rc: 1,
        want_in: "找不到这些任务：T999",
        must_return: false,
    },
    Case {
        name: "wave 号不是数字",
        tamper: None,
        sync_first: true,
        first_markers: true,
        args: &["--wave", "x"],
        want_rc: 2,
        want_in: "--wave 后面要跟波次号",
        must_return: false,
    },
    Case {
        name: "第 1 波全完成",
        tamper: None,
        sync_first: true,
        first_markers: true,
        args: &["--wave", "3"],
        want_rc: 0,
        want_in: "T091",
        must_return: false,
    },
    Case {
        name: "未知参数",
        tamper: None,
        sync_first: true,
        first_markers: true,
        args: &["--nope"],
        want_rc: 2,
        want_in: "未知参数：--nope",
        must_return: false,
    },
];

fn selftest() -> u8 {
    let mut failures: Vec<String> = Vec::new();
    let base = base_graph();
    for case in CASES {
        let tmp = crate::TempDir::new("task-graph");
        let root = tmp.path.clone();
        std::fs::create_dir_all(root.join("tasks")).expect("建 tasks");
        std::fs::create_dir_all(root.join("docs")).expect("建 docs");
        std::fs::write(root.join(GRAPH_REL), &base).expect("写图");
        std::fs::write(
            root.join(DOC_REL),
            format!("# 任务图\n\n{BEGIN}\n\n旧的占位内容\n{END}\n"),
        )
        .expect("写任务图文档");
        let first_body = if case.first_markers {
            format!("第一页\n\n{FBEGIN}\n旧的进度\n{FEND}\n")
        } else {
            "第一页\n\n当前进度：**完成 0 / 0（0%）**（手写的）\n".to_string()
        };
        std::fs::write(root.join(FIRST_REL), first_body).expect("写第一页");

        if case.sync_first {
            let (rc, _, err) = run(root.as_path(), &["--sync"]);
            if rc != 0 {
                failures.push(format!("{}：预置 --sync 就失败了（rc {rc}）", case.name));
                failures.push(indent(&err));
                continue;
            }
        }
        // 变异加在 --sync 之后：这样「文档块是干净的」这个前提对每一条都成立，
        // 用例报的红只能来自它自己那一条判据，而不是「顺手也过期了」。
        if let Some((from, to)) = case.tamper {
            let json = std::fs::read_to_string(root.join(GRAPH_REL)).expect("读图");
            if !json.contains(from) {
                failures.push(format!("{}：底本里没有「{from}」，变异没生效", case.name));
                continue;
            }
            std::fs::write(root.join(GRAPH_REL), json.replace(from, to)).expect("写变异图");
        }
        let (rc, out, err) = run(root.as_path(), case.args);
        if case.must_return && rc == -9 {
            failures.push(format!(
                "{}：没在预算内退出（python 在这里死循环）",
                case.name
            ));
            continue;
        }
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
    let tmp = crate::TempDir::new("task-graph-parity");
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
        let block = between(&on_disk, BEGIN, END).unwrap_or_default();
        // 比的是块**内容**与 --md：两端标记去掉再比，否则永远不等。
        let inner = block
            .strip_prefix(BEGIN)
            .and_then(|s| s.strip_suffix(END))
            .unwrap_or_default();
        if rc_md != 0 {
            failures.push(format!("parity：--md 失败（rc {rc_md}）"));
        } else if py_strip(&md) != py_strip(inner) {
            failures.push("parity：--md 的输出与 --sync 落盘的块不是同一份渲染".to_string());
        }
    }

    if failures.is_empty() {
        println!(
            "task-graph 自测通过：{} 条判据全部抓得住（含「成环不挂死」）",
            CASES.len() + 1
        );
        0
    } else {
        println!("task-graph 自测失败：{} 条", failures.len());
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

fn between(text: &str, begin: &str, end: &str) -> Option<String> {
    let b = text.find(begin)?;
    let e = text.find(end)? + end.len();
    if e < b {
        return Some(String::new());
    }
    Some(text[b..e].to_string())
}

/// 起子进程跑自己：`--selftest` 要的是「命令行的真实退码与两段输出」，
/// 而 `println!` 在进程内截不住。输出走临时文件而不是管道——管道满时会把
/// 「写得慢」误判成「挂住」，而这条自测的判据恰恰是「有没有挂住」。
fn run(root: &Path, args: &[&str]) -> (i32, String, String) {
    match run_capped(root, args) {
        Ok(v) => v,
        Err(()) => (
            -9,
            String::new(),
            "挂住：超过预算没退出，已 kill".to_string(),
        ),
    }
}

fn run_capped(root: &Path, args: &[&str]) -> Result<(i32, String, String), ()> {
    use std::process::{Command, Stdio};
    let log = crate::TempDir::new("task-graph-log");
    let out_path = log.join("stdout");
    let err_path = log.join("stderr");
    let exe = std::env::current_exe().map_err(|_| ())?;
    let mut argv: Vec<String> = ["task-graph", "--root"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    argv.push(root.display().to_string());
    argv.extend(args.iter().map(|s| s.to_string()));
    let mut child = Command::new(exe)
        .args(&argv)
        .stdout(Stdio::from(
            std::fs::File::create(&out_path).map_err(|_| ())?,
        ))
        .stderr(Stdio::from(
            std::fs::File::create(&err_path).map_err(|_| ())?,
        ))
        .spawn()
        .map_err(|_| ())?;
    let started = std::time::Instant::now();
    let budget = std::time::Duration::from_secs(15);
    loop {
        match child.try_wait().map_err(|_| ())? {
            Some(st) => {
                break {
                    let code = st.code().unwrap_or(-1);
                    let out = std::fs::read_to_string(&out_path).unwrap_or_default();
                    let err = std::fs::read_to_string(&err_path).unwrap_or_default();
                    Ok((code, out, err))
                }
            }
            None => {
                if started.elapsed() > budget {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(());
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .expect("gates 应在 crates/ 下")
            .to_path_buf()
    }

    fn graph() -> Json {
        let text = py_read_text(&repo_root().join(GRAPH_REL)).expect("真实树应有任务图");
        crate::json_min::parse(&text).expect("真实树的任务图必须能解析")
    }

    /// 真实树全绿：图本身、两处生成块。这条是 `just task-graph` 的进程内副本——
    /// 不变量 17 要求每道门禁都有一条单测能在「判据被改坏」时当场红，而不只是命令行能跑。
    #[test]
    fn real_graph_and_both_blocks_are_clean() {
        let root = repo_root();
        let doc = graph();
        let tasks = tasks_of(&doc).expect("真实树有 tasks 列表");
        assert_eq!(tasks.len(), EXPECTED, "任务数就是 100，不是「大约一百」");
        let errors = validate(&doc);
        assert_eq!(errors, Vec::<String>::new(), "真实树不该有任何校验错误");
        let mut errs: Vec<String> = Vec::new();
        check_doc(&doc, &root.join(DOC_REL), &mut errs);
        check_first(&doc, &root.join(FIRST_REL), &mut errs);
        assert_eq!(errs, Vec::<String>::new(), "两份文档的生成块都必须是最新的");
    }

    /// 环 + 贪心：`waves_of` 报得出环，`longest_chain` **不进去**。
    ///
    /// python 在这一处是死循环（实测四棵环夹具里那棵自指环在 `--md` 与 `--check` 两支跑 5 秒不
    /// 退出，其余三棵能退），所以这条单测钉的不是「退码」，而是「这个函数会返回」。把它改成不带
    /// 访问集的贪心，这条测试会挂而不是红——挂住正是原脚本在 CI 里的表现，也是本批要消灭的东西。
    #[test]
    fn cycle_guard_returns_instead_of_spinning() {
        let doc = crate::json_min::parse(
            r#"{"tasks":[
                {"id":"T001","area":"facts","kind":"harden","size":"S","status":"done",
                 "title":"a","why":"w","accept":"aaaaaaaaaaaa","files":["crates/a.rs"],"deps":["T002"]},
                {"id":"T002","area":"facts","kind":"harden","size":"S","status":"done",
                 "title":"b","why":"w","accept":"aaaaaaaaaaaa","files":["crates/b.rs"],"deps":["T001"]}
            ]}"#,
        )
        .expect("样本应当解析");
        let tasks = tasks_of(&doc).expect("有 tasks");
        let (wave, cyc) = waves_of(&tasks);
        assert_eq!(cyc, vec!["依赖成环：T001 → T002 → T001".to_string()]);
        // 环上的两项都有波次（成环那一支返回 0，不阻断），贪心的起点因此能落在环上。
        assert!(wave.contains_key("T001") && wave.contains_key("T002"));
        let err = longest_chain(&tasks, &wave).expect_err("有环时必须报错而不是打转");
        assert!(err.contains("依赖成环"), "实际：{err}");
    }

    /// 完成率走 ties-to-even：`round(12.5) == 12`、`round(37.5) == 38`。
    /// 用 `f64::round()`（四舍五入）会给出 13 / 38，前一条当场红。
    #[test]
    fn percent_rounds_half_to_even_like_python() {
        let mk = |done: usize, total: usize| -> String {
            let mut items: Vec<Json> = Vec::new();
            for i in 1..=total {
                let status = if i <= done { "done" } else { "todo" };
                items.push(
                    crate::json_min::parse(&format!(
                        r#"{{"id":"T{i:03}","status":"{status}","size":"S","deps":[]}}"#
                    ))
                    .expect("样本应当解析"),
                );
            }
            let refs: Vec<&Json> = items.iter().collect();
            stats(&refs, &HashMap::new()).pct
        };
        assert_eq!(mk(1, 8), "12", "12.5 要舍到偶数");
        assert_eq!(mk(3, 8), "38", "37.5 同样舍到偶数");
        assert_eq!(mk(0, 0), "0", "空表不是除零");
    }

    /// 自测的每条变异都必须真的改到底本，且改完仍是合法 JSON。
    ///
    /// 这条盯的是自测自身：字面替换对不上时 `--selftest` 会「全绿」，而那意味着十几条判据
    /// 一条也没考过。真实教训来自本批第一次跑自测——两条用例的替换目标在底本里根本不存在。
    #[test]
    fn every_selftest_tamper_actually_applies() {
        let base = base_graph();
        let doc = crate::json_min::parse(&base).expect("底本必须是合法 JSON");
        assert_eq!(tasks_of(&doc).expect("底本有 tasks").len(), EXPECTED);
        for case in CASES {
            let Some((from, to)) = case.tamper else {
                continue;
            };
            assert!(
                base.contains(from),
                "{}：底本里没有「{from}」，这条用例形同虚设",
                case.name
            );
            let tampered = base.replace(from, to);
            crate::json_min::parse(&tampered)
                .unwrap_or_else(|e| panic!("{}：变异后不是合法 JSON：{e}", case.name));
        }
    }

    /// 底本的形状要钉住：90 项已完成、1 项受阻、波次深度 3。
    /// 这三件事支撑着 `--selftest` 里「干净图 --check」那句期望文案，底本一改文案就得跟着改。
    #[test]
    fn base_graph_has_the_shape_the_cases_assume() {
        let doc = crate::json_min::parse(&base_graph()).expect("底本必须合法");
        let tasks = tasks_of(&doc).expect("有 tasks");
        let (wave, cyc) = waves_of(&tasks);
        assert!(cyc.is_empty(), "底本不许成环：{cyc:?}");
        let s = stats(&tasks, &wave);
        assert_eq!((s.done, s.todo, s.external, s.depth), (90, 10, 1, 3));
        let chain = longest_chain(&tasks, &wave).expect("底本无环");
        assert_eq!(
            chain,
            vec!["T089".to_string(), "T090".into(), "T091".into()]
        );
    }

    /// 交活单里「找不到任务」的文案要逐字对上，退码是 1（差异 5：python 退 0）。
    #[test]
    fn packet_reports_missing_ids_and_exits_red() {
        let doc = crate::json_min::parse(&base_graph()).expect("底本必须合法");
        let tasks = tasks_of(&doc).expect("有 tasks");
        let (wave, _) = waves_of(&tasks);
        let ids: Vec<String> = ["T091", "T999"].iter().map(|s| s.to_string()).collect();
        let (text, found) = emit_packet(&tasks, &ids, &wave).expect("渲染不该失败");
        assert_eq!(text, "找不到这些任务：T999");
        assert!(!found, "缺任务时必须给出可判死的信号");
        let ids: Vec<String> = ["T091".to_string()].to_vec();
        let (text, found) = emit_packet(&tasks, &ids, &wave).expect("渲染不该失败");
        assert!(found);
        assert!(
            text.starts_with("## T091 任务91\n"),
            "实际开头：{}",
            &text[..24.min(text.len())]
        );
        assert!(text.contains("- 依赖：T090（须先完成）"), "实际：{text}");
    }

    /// 缺 `deps` 键：python 在 `by_id[tid]["deps"]` 抛 KeyError（退 1），这里说成人话（同退 1）。
    #[test]
    fn missing_deps_is_a_wave_error_not_a_silent_zero() {
        let doc = crate::json_min::parse(
            r#"{"tasks":[{"id":"T001","area":"facts","kind":"harden","size":"S",
                "status":"done","title":"a","why":"w","accept":"aaaaaaaaaaaa",
                "files":["crates/a.rs"]}]}"#,
        )
        .expect("样本应当解析");
        let errs = validate(&doc);
        assert!(
            errs.iter().any(|e| e == "T001 没写 deps：无法算波次"),
            "实际：{errs:?}"
        );
    }

    /// `--root` 之外的一切入口都要求图存在；缺图的话与 python 的 `sys.exit` 同文案、同退码。
    #[test]
    fn missing_graph_message_is_relative_to_root() {
        let err = load(Path::new("/definitely-not-a-repo")).expect_err("不该读到图");
        assert_eq!(err, format!("找不到 {GRAPH_REL}"));
    }

    /// 重复给同一个带值参数：原脚本 `argv.index` 只看第一处，而 `main::parse` 的 map 取最后一处。
    /// 取错就是答了另一个问题（两个波次、两份交活单），所以这里钉住「第一处优先」。
    #[test]
    fn duplicate_flags_resolve_to_the_first_occurrence() {
        let v = |s: &[&str]| -> Vec<String> { s.iter().map(|x| x.to_string()).collect() };
        assert_eq!(
            first_value(&v(&["--wave", "3", "--wave", "7"]), "--wave"),
            Some("3")
        );
        // 等号形出现在前面就取它，不必是裸 flag 后面那个 token
        assert_eq!(
            first_value(&v(&["--packet=T010", "--packet", "T020"]), "--packet"),
            Some("T010")
        );
        // 值本身长得像开关也照取（原脚本就是把 `--all` 当成 ID 列表）
        assert_eq!(
            first_value(&v(&["--packet", "--all"]), "--packet"),
            Some("--all")
        );
        assert_eq!(first_value(&v(&["--root", "x"]), "--wave"), None);
        // 末尾裸 flag 没有后继 token：不能退成「取了 x」
        assert_eq!(
            first_value(&v(&["--wave", "1", "--wave"]), "--wave"),
            Some("1")
        );
        assert_eq!(first_value(&v(&["--packet"]), "--packet"), None);
    }

    /// 缺值的两句提示必须与原脚本逐字相同；其余报错原样透传（多一行用法在调用处）。
    #[test]
    fn missing_value_hints_are_the_script_words() {
        assert_eq!(
            hint_missing_value("--wave 缺值"),
            "--wave 后面要跟波次号，如 --wave 1"
        );
        assert_eq!(
            hint_missing_value("--packet 缺值"),
            "--packet 后面要跟任务 ID，逗号分隔，如 T006,T007"
        );
        assert_eq!(hint_missing_value("--root 缺值"), "--root 缺值");
        assert_eq!(hint_missing_value("未知参数：--bogus"), "未知参数：--bogus");
    }
}
