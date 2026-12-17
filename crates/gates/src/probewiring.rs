//! `probe-wiring` —— 人工核查：模块在页面上到底有没有调用方。
//!
//! 迁自 `scripts/probe-wiring.py`（299 行）。用在「把一项 W0xx 从 doing 改成 done 之前」。
//! 默认扫**全部**任务而不只 done 的：否则改之前那项还在 doing，正好扫不到自己。
//!
//! 它不是 `just check` 的一环（原因见 `docs/bugfix/008` 的「防复发」）：这道工具分不清
//! 「CSS 守卫模块（零 Rust 引用是设计意图）」和「组件未接线（零引用是缺陷）」，硬接进
//! 门禁会天天误报。所以分两轨出，第一轨可直接信，第二轨得人工看一眼。
//!
//! 判据是**限定路径**（`ui::virtual_list`），不是裸标识符。第一版用裸符号名，
//! `data` / `scope` / `fallback` 这类常见词让 `charts/a11y.rs` 的 `pub fn data` 在 172 个
//! 文件里都「命中」，判据等于没判。
//!
//! **零引用不等于没做**，所以本工具只是第一层。本项目大量图表走的是 `charts/mod.rs` 里的
//! 几何函数（`donut_arc` / `bar_pct` / `history_series`）加视图里手写的 SVG，组件名与页面
//! 上的图本来就不是一对一：`Donut` 组件零调用，但环形图在页面上（W054 真 done）；`heatmap`
//! 零调用，页面上也就真没有热力图（W057 假 done）。两者在第一层判据里长得一模一样。分开它们
//! 要靠第二层 `--artifact`：去构建产物的 wasm 字节里搜该模块独有的 CSS 类名。产物是代码与页面
//! 唯一的交汇点，而且 LTO 已经把没人调的 Rust 剪干净了，所以「类名在 wasm 里 0 命中」是真的
//! 没渲染，不是没优化。
//!
//! **未接线还分两种成本**，靠「渲染层」列分：数 `#[component]` / `impl IntoView` / `view!`
//! 三个信号。有渲染层的是接一根线（W034/W042/W050/W061）；全 0 的是连渲染层都没写，只按 CSS
//! 规格备好了数据与几何函数，要补一整层（W057/W058/W059/W060/W070）。把后者当前者会低估工作量，
//! 当废弃实现会误删它的样式契约。但本列**不能自己完成判断**：第二轨的模块大量是 0/0/0，而其中
//! 大部分本来就不该有渲染层（CSS 守卫靠 `@font-face` / CSS 变量生效，工具层不画 DOM，真 done
//! 的那几个是视图改用手写 SVG）。分开「设计如此」与「缺活」靠的是 accept 要不要页面可见，不是
//! 计数。这一列的价值是把「要先写 view!」从「接一根线」里拆出来，省掉误估工作量。
//!
//! 退出码与 python 侧同口径：**报告恒为 0**（它是给人看的，不是闸门），只有用法或环境不对
//! 才退 2。python 在遇到缺失字段 / 坏 JSON 时会抛 traceback 退 1，这里退 2 并说明是哪一项——
//! 差异登记在 `docs/DECISIONS.md` 对应的那条 D 里。

use crate::json_min::{self, Json};
use crate::pyscan::{py_ljust, py_rjust, py_strip};
use crate::rxmin::{escape_literal, Flags, Regex};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};

/// 组合根：没有外部调用方是设计使然。
const SKIP_NAMES: [&str; 3] = ["mod.rs", "main.rs", "app.rs"];
/// 骨架任务：验收就是「把模块建全」，零调用方是它的目标状态。
const SKIP_TASKS: [&str; 1] = ["W002"];

/// 一条输出的落点。
enum Dest {
    Stdout,
    Stderr,
    Buf(Vec<u8>),
}

impl Dest {
    fn line(&mut self, s: &str) {
        match self {
            Dest::Stdout => println!("{s}"),
            Dest::Stderr => eprintln!("{s}"),
            Dest::Buf(b) => {
                b.extend_from_slice(s.as_bytes());
                b.push(b'\n');
            }
        }
    }
}

/// 输出去向：真跑写 stdout / stderr，自测写内存缓冲。
///
/// 为什么把流注入进来而不是就地 `println!`：这道工具的结论**全在输出上**（退出码恒 0），
/// 自测必须同时考「哪几行出现了」与「哪几行不许出现」。用子进程考的话，在 `cargo test` /
/// `nextest` 下 `std::env::current_exe()` 拿到的是 libtest harness，它不认 `probe-wiring`：
/// 30 例整排退成 harness 自己的用法错误，「全绿」会变成「全错得很一致」。进程内跑还顺带快
/// 两个数量级（不必起 30 个进程）。代价写清楚：`main` 的分发臂不在本自测覆盖范围内，
/// 那条由 `main.rs` 的用例考（未知子命令退 2）。
pub struct Out {
    to: Dest,
    err_to: Dest,
}

impl Out {
    /// 真跑：两条流各走各的（结论走 stdout，用法与环境错误走 stderr，对齐 python）。
    fn std_streams() -> Out {
        Out {
            to: Dest::Stdout,
            err_to: Dest::Stderr,
        }
    }

    /// 自测：两条流都进内存，跑完用 [`Out::captured`] 取回。
    fn buffered() -> Out {
        Out {
            to: Dest::Buf(Vec::new()),
            err_to: Dest::Buf(Vec::new()),
        }
    }

    /// python 侧一行 `print(...)` 的对应物：末尾自动带换行，空行就是 `line("")`。
    fn line(&mut self, s: &str) {
        self.to.line(s);
    }

    /// python 侧 `print(..., file=sys.stderr)`。
    fn err(&mut self, s: &str) {
        self.err_to.line(s);
    }

    /// stdout 在前、stderr 在后——与子进程方案里 `stdout ‖ stderr` 的对账口径同一条。
    fn captured(&self) -> String {
        let mut s = match &self.to {
            Dest::Buf(b) => String::from_utf8_lossy(b).into_owned(),
            _ => String::new(),
        };
        if let Dest::Buf(b) = &self.err_to {
            s.push_str(&String::from_utf8_lossy(b));
        }
        s
    }
}

/// python 的 `re.search(pat, line)`：在行内任意位置命中。
fn search(re: &Regex, chs: &[char]) -> bool {
    re.find_from(chs, 0).is_some()
}

/// python 的 `re.match(pat, line)`：**必须**从行首命中。
///
/// 这两条在本模块不能合并成一条：`COMMENT_LINE` / `MOD_DECL` / `REEXPORT` 用 `.match`
/// （缩进后的 `// use …` 才算注释，行中间出现的 `mod x;` 不算），而 `CFG_TEST` /
/// `FAKE_START` 用 `.search`（`#[cfg(test)]` 常带属性前缀、`const _: fn()` 常在 `mod tests`
/// 里缩进）。写成一条会让「函数体里的一行 `use`」被当成模块声明而被剔出生产区。
fn matched(re: &Regex, chs: &[char]) -> bool {
    re.find_from(chs, 0).is_some_and(|m| m.start == 0)
}

/// 编译一次、逐行复用的模式集。编译失败即退 2，绝不静默把模式当普通文本。
struct Pats {
    fake_start: Regex,
    cfg_test: Regex,
    cfg_not_test: Regex,
    comment_line: Regex,
    mod_decl: Regex,
    reexport: Regex,
    component: Regex,
    into_view: Regex,
    view_macro: Regex,
    cls: Regex,
}

impl Pats {
    fn compile() -> Result<Pats, String> {
        let one = |p: &str| Regex::compile(p, Flags::PLAIN).map_err(|e| format!("{p}: {e}"));
        Ok(Pats {
            fake_start: one(r"const\s+_\s*:")?,
            cfg_test: one(r"#\[cfg\(test\)\]")?,
            cfg_not_test: one(r"#\[cfg\(not\(test\)\)\]")?,
            comment_line: one(r"^\s*(//|/\*|\*)")?,
            mod_decl: one(r"^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+\s*;")?,
            reexport: one(r"^\s*pub(?:\([^)]*\))?\s+use\s+")?,
            component: one(r"#\[component\]")?,
            into_view: one(r"impl\s+IntoView")?,
            view_macro: one(r"view!\s*\{")?,
            cls: one(r"\.([a-z][a-z0-9_-]{3,})")?,
        })
    }
}

/// 一个源文件：绝对路径、相对 `crates/web/src` 的名字、整篇字符、按 `\n` 切好的行、生产区行号。
struct Src {
    abs: PathBuf,
    rel: String,
    chars: Vec<char>,
    lines: Vec<Vec<char>>,
    prod: HashSet<usize>,
    /// 逐行「这一行含 `::` 吗」。不是微优化而是预筛：两条命中式都含字面量 `::`，
    /// 不含它的行不可能中任何一条。`rxmin` 的匹配机是逐起点试的，比 CPython 的 `re`
    /// 慢几倍，不预筛这份报告在 Rust 侧反而比 python 慢（实测见 D153）。
    dc: Vec<bool>,
}

/// 生产区行号（1 起）：排除测试区与文件末尾的编译期引用块。
///
/// 两处必须逐字照搬的 Python 行为：
///
/// 1. `in_test` 一旦为真就**不复位**——`#[cfg(test)]` 之后的全部内容都不算生产区，包括那个
///    模块结束之后又出现的真代码。这是原脚本的口径（它把「文件末尾的测试」当默认排版），改掉
///    它会让一批只有测试引用的模块被判成「已接线」。
/// 2. `const _: fn() = {…}` 这种「编译期引用块」要按大括号深度跳到块尾，且 `#[cfg(not(test))]`
///    那一行**只跳过自身**（`continue`），既不置 `in_fake` 也不清 `in_test`。
fn prod_lines(lines: &[Vec<char>], p: &Pats) -> HashSet<usize> {
    let mut out = HashSet::new();
    let mut in_fake = false;
    let mut in_test = false;
    let mut depth: i64 = 0;
    for (idx, line) in lines.iter().enumerate() {
        let i = idx + 1;
        if search(&p.cfg_test, line) {
            in_test = true;
        }
        if search(&p.cfg_not_test, line) {
            continue;
        }
        let braces = |l: &[char]| -> i64 {
            let open = l.iter().filter(|c| **c == '{').count() as i64;
            let close = l.iter().filter(|c| **c == '}').count() as i64;
            open - close
        };
        if search(&p.fake_start, line) {
            in_fake = true;
            depth = braces(line);
            if depth <= 0 {
                in_fake = false;
            }
            continue;
        }
        if in_fake {
            depth += braces(line);
            if depth <= 0 {
                in_fake = false;
            }
            continue;
        }
        if !in_test && !matched(&p.comment_line, line) {
            if matched(&p.mod_decl, line) || matched(&p.reexport, line) {
                continue;
            }
            out.insert(i);
        }
    }
    out
}

/// 三个渲染层信号：`(#[component], impl IntoView, view!)` 的出现次数。
///
/// 为什么要这一列：零引用有两种成因，修法和成本完全不同。一种是组件写好了但视图里没调
/// （接一根线的事），另一种是**根本没有渲染层**，只有按 CSS 规格写好的数据与几何函数（要补
/// 一整层 `view!`）。`charts/heatmap.rs` 的 `tone()` 返回 `Tone::L1`，`Tone::class()` 产出
/// `heatmap__cell--l1`，与 `heatmap.css` 逐字对得上——样式和数据都写完了，但没有任何 `view!`
/// 把 struct 画出来。当成「只差接线」会严重低估工作量，当成「废弃实现」会误删别人照着写好的
/// 设计契约。见 `docs/bugfix/008`。
fn layer_counts(chs: &[char], p: &Pats) -> (usize, usize, usize) {
    (
        p.component.find_all(chs).len(),
        p.into_view.find_all(chs).len(),
        p.view_macro.find_all(chs).len(),
    )
}

/// `crates/web/src/ui/virtual_list.rs` → `ui::virtual_list`。
///
/// 三步都是 Python 的对象语义，不是风格：`relative_to` 要求前缀（调用方已筛过），
/// `with_suffix("")` 只摘**最后**一个扩展名（`a.b.rs` → `a.b`，而 `.hidden` 因为 pathlib 认它
/// 没有后缀而原样保留），`parts` 少于 2 段返回 `None`——`src` 根下的单文件（`shell.rs` /
/// `model.rs`）没有父目录限定，判它们「零限定路径引用」只会得到一堆假阳性。
fn module_path(rel: &str) -> Option<String> {
    let rest = rel.strip_prefix("crates/web/src/")?;
    let mut parts: Vec<&str> = rest.split('/').collect();
    if let Some(last) = parts.last_mut() {
        if let Some(dot) = last.rfind('.') {
            if dot > 0 {
                *last = &last[..dot];
            }
        }
    }
    if parts.len() < 2 {
        return None;
    }
    Some(parts.join("::"))
}

/// `SRC.rglob("*.rs")` 的**遍历顺序**：本目录条目（readdir 顺序）先出，再按 DFS 前序进子目录。
///
/// 不是「反正顺序无所谓」：`--explain` 打的是每个模块的前三条命中，而命中是按这里的顺序收集的，
/// 换一个顺序就换一份输出。Python 用的是 `os.scandir`，Rust 用的是 `read_dir`，两者都是同一目录的
/// getdents 顺序，所以同一次运行里两侧一致（不排序，一排序就必然不一致）。符号链接目录不进，
/// 对齐 python 的 `entry.is_dir() and not entry.is_symlink()`。
///
/// **与 `headline::collect_rs` 是两个不同概念**，初版叫同一个名字被 `check-invariants` 的
/// `unique` 当场拦下（那是预期行为，不是误报）：那边数 `.rs` 的**个数**，顺序无关，所以下面这三件事
/// 它可以不一样——它排序、把软链目录当普通目录进、读不到目录时静默返回；这边三者都是判据（排序会换
/// 一份输出，进软链目录会多扫一批命中，静默返回会把「环境不对」报成「没有未接线模块」）。
/// 合并成一份只会把这三条差异之一藏进另一个实现里。
fn rglob_rs(dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    let mut subdirs = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        // `metadata()` 跟随符号链接，与 python 的 `entry.is_dir()` 同；`symlink_metadata()` 用来认出它本身是不是链接。
        let Ok(md) = path.metadata() else { continue };
        let is_link = path
            .symlink_metadata()
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false);
        if md.is_dir() {
            if !is_link {
                subdirs.push(path);
            }
        } else if md.is_file()
            && path
                .file_name()
                .is_some_and(|n| n.to_string_lossy().ends_with(".rs"))
        {
            out.push(path);
        }
    }
    for d in subdirs {
        rglob_rs(&d, out)?;
    }
    Ok(())
}

/// 一项任务里的一个候选模块。
#[derive(Debug, Clone)]
struct Row {
    tid: String,
    status: String,
    rel: String,
    mp: String,
    has_comp: bool,
    layer: (usize, usize, usize),
}

/// 取字符串字段；缺失或类型不对都给 `Err`（python 那里是 `KeyError` / `TypeError` traceback）。
fn str_field(v: &Json, key: &str) -> Result<String, String> {
    match v.get(key) {
        Some(Json::Str(s)) => Ok(s.clone()),
        Some(other) => Err(format!("字段 {key} 不是字符串（是 {}）", other.type_name())),
        None => Err(format!("任务缺字段 {key}")),
    }
}

/// `files` 数组；缺字段按空数组（python 的 `t.get("files", [])`），类型不对退 2。
fn files_field(v: &Json) -> Result<Vec<String>, String> {
    match v.get("files") {
        None => Ok(Vec::new()),
        Some(Json::Array(items)) => items
            .iter()
            .map(|i| match i {
                Json::Str(s) => Ok(s.clone()),
                other => Err(format!("files 里有非字符串（{}）", other.type_name())),
            })
            .collect(),
        Some(other) => Err(format!("files 不是数组（是 {}）", other.type_name())),
    }
}

/// 加载 `crates/web/src` 与任务图。
struct Tree {
    root: PathBuf,
    files: Vec<Src>,
    tasks: Vec<Json>,
    pats: Pats,
}

fn load(root: &Path) -> Result<Tree, String> {
    let pats = Pats::compile()?;
    let src = root.join("crates/web/src");
    let graph_path = root.join("tasks/web_task_graph.json");
    let mut paths = Vec::new();
    if let Err(e) = rglob_rs(&src, &mut paths) {
        return Err(format!("读 {} 失败：{e}", src.display()));
    }
    let mut files = Vec::with_capacity(paths.len());
    for abs in paths {
        let text = py_read(&abs)?;
        // Python 侧是 `text.split("\n")`，**不是** `splitlines()`：`\v \f \x85 \u2028` 都不切行。
        // 用 py_splitlines 会把含 `\f` 的文件多切几行，行号随之整体错位。
        let chars: Vec<char> = text.chars().collect();
        let lines: Vec<Vec<char>> = text.split('\n').map(|l| l.chars().collect()).collect();
        let prod = prod_lines(&lines, &pats);
        // 预筛逐行算一次：`::` 是 p1 与 p2 共同的字面量（escape_literal 只给元字符加反斜杠，
        // 不引入分支），行里没有它两条都不中。拿 `line.windows(2)` 而不是拼回字符串再
        // `contains("::")`：后者每行多一次分配。
        let dc: Vec<bool> = lines
            .iter()
            .map(|l| l.windows(2).any(|w| w[0] == ':' && w[1] == ':'))
            .collect();
        let rel = abs
            .strip_prefix(src.as_path())
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|_| abs.to_string_lossy().to_string());
        files.push(Src {
            abs,
            rel,
            chars,
            lines,
            prod,
            dc,
        });
    }
    let raw = py_read(&graph_path).map_err(|e| format!("读任务图失败：{e}"))?;
    let graph = json_min::parse(&raw).map_err(|e| format!("任务图不是合法 JSON：{e}"))?;
    // python：`graph["tasks"] if isinstance(graph, dict) and "tasks" in graph else graph`
    let tasks = match &graph {
        Json::Object(_) => match graph.get("tasks") {
            Some(Json::Array(items)) => items.clone(),
            Some(other) => return Err(format!("tasks 字段不是数组（是 {}）", other.type_name())),
            None => return Err("任务图是对象但没有 tasks 键".to_string()),
        },
        Json::Array(items) => items.clone(),
        other => {
            return Err(format!(
                "任务图顶层不是对象也不是数组（是 {}）",
                other.type_name()
            ))
        }
    };
    Ok(Tree {
        root: root.to_path_buf(),
        files,
        tasks,
        pats,
    })
}

fn py_read(path: &Path) -> Result<String, String> {
    crate::pyscan::py_read_text(path).map_err(|e| format!("{}：{e}", path.display()))
}

impl Tree {
    /// 扫一遍：返回零限定路径引用的模块清单，外加 `--explain` 时逐条打出的命中行。
    fn scan(
        &self,
        only: Option<&BTreeSet<String>>,
        explain: bool,
        out: &mut Out,
    ) -> Result<Vec<Row>, String> {
        let mut rows = Vec::new();
        for t in &self.tasks {
            let tid = str_field(t, "id")?;
            // 不按 status 过滤：这条工具的主用法是「标 done 之前查一下」，那一刻这项还是
            // doing，过滤掉它等于让工具在唯一需要它的时刻失明。
            if SKIP_TASKS.contains(&tid.as_str()) || only.is_some_and(|o| !o.contains(&tid)) {
                continue;
            }
            for rel in files_field(t)? {
                if !rel.starts_with("crates/web/src/") || !rel.ends_with(".rs") {
                    continue;
                }
                let abs = self.root.join(&rel);
                let Some(idx) = self.files.iter().position(|f| f.abs == abs) else {
                    continue;
                };
                let name = abs
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                if SKIP_NAMES.contains(&name.as_str()) {
                    continue;
                }
                let Some(mp) = module_path(&rel) else {
                    continue;
                };
                let me = &self.files[idx];
                // 整篇字符直接取：拼回时丢掉 `\n` 会让 `view!\n{` 与 `view!{` 变得无法区分，
                // 而 `\s` 在两侧的含义不一样。
                let joined: &[char] = &me.chars;
                // 有没有 `#[component]` 决定它进哪一轨，而不是要不要看它：只看有组件的会漏
                // W060（返回 `Table` 数据模型的普通函数）和 W050（`checks_table` 刻意避开宏），
                // 全部硬判又会把 typography / elevation / palette / scrollspy 这四个 CSS 守卫
                // 报成死代码——它们的验收在样式表里，本来就不该有 Rust 调用方。
                let has_comp = search(&self.pats.component, joined);
                let layer = layer_counts(joined, &self.pats);
                // 查限定路径：必须带父目录前缀，否则 `use crate::ui::copy::detail_schema`
                // 会被当成 `views::detail_schema` 的接线证据（两者只是同名）。
                let (parent, tail) = match mp.rsplit_once("::") {
                    Some((a, b)) => (a, b),
                    None => continue,
                };
                let (ep, et) = (escape_literal(parent), escape_literal(tail));
                let p1 = Regex::compile(&format!("{ep}(?:::\\w+)*::{et}\\b"), Flags::PLAIN)
                    .map_err(|e| format!("p1：{e}"))?;
                let p2 = Regex::compile(
                    &format!("{ep}::\\{{[^}}]*\\b{et}\\b[^}}]*\\}}"),
                    Flags::PLAIN,
                )
                .map_err(|e| format!("p2：{e}"))?;
                let mut hits: Vec<String> = Vec::new();
                for (qi, other) in self.files.iter().enumerate() {
                    if qi == idx {
                        continue;
                    }
                    for (li, line) in other.lines.iter().enumerate() {
                        let i = li + 1;
                        // 预筛先走（一次数组下标比一次 HashSet 查找便宜），生产区判断的语义不变。
                        if !other.dc[li] {
                            continue;
                        }
                        if !other.prod.contains(&i) {
                            continue;
                        }
                        if search(&p1, line) || search(&p2, line) {
                            let text: String = line.iter().collect();
                            let cut: String = py_strip(&text).chars().take(70).collect();
                            hits.push(format!("{}:{}  {cut}", other.rel, i));
                            break;
                        }
                    }
                }
                if hits.is_empty() {
                    let status = str_field(t, "status")?;
                    rows.push(Row {
                        tid: tid.clone(),
                        status,
                        rel,
                        mp,
                        has_comp,
                        layer,
                    });
                } else if explain {
                    for h in hits.iter().take(3) {
                        out.line(&format!("  [{tid}] {rel} HIT {h}"));
                    }
                }
            }
        }
        Ok(rows)
    }

    /// 一轨的表格。列宽是 Python 的 f-string 口径（码点），标题与尾注原样照搬。
    fn emit(title: &str, items: &[&Row], note: &str, out: &mut Out) {
        out.line(&format!("\n{title}"));
        out.line(&format!(
            "{}{}{}{}{}",
            py_ljust("任务", 6),
            py_ljust("状态", 7),
            py_ljust("模块", 30),
            py_ljust("限定路径", 24),
            py_ljust("渲染层 c/i/v", 14)
        ));
        out.line(&"-".repeat(84));
        for r in items {
            let short = r.rel.replace("crates/web/src/", "");
            // 全 0 = 没有渲染层，接线之前得先写 view!
            let mark = format!("{}/{}/{}", r.layer.0, r.layer.1, r.layer.2)
                + if r.layer.0 == 0 && r.layer.1 == 0 && r.layer.2 == 0 {
                    "  ← 无渲染层"
                } else {
                    ""
                };
            out.line(&format!(
                "{}{}{}{}{}",
                py_ljust(&r.tid, 6),
                py_ljust(&r.status, 7),
                py_ljust(&short, 30),
                py_ljust(&r.mp, 24),
                py_ljust(&mark, 14)
            ));
        }
        if items.is_empty() {
            out.line("  (无)");
        }
        out.line(&format!("  {note}"));
    }

    fn report(&self, rows: &[Row], out: &mut Out) {
        let hard: Vec<&Row> = rows.iter().filter(|r| r.has_comp).collect();
        let soft: Vec<&Row> = rows.iter().filter(|r| !r.has_comp).collect();
        Self::emit(
            "第一轨——带 #[component] 且零限定路径引用（可直接判定未接线）：",
            &hard,
            "组件没人调就不会渲染，这一轨没有合法例外。",
            out,
        );
        // 逐行拼而不是字符串续行：Python 那份每行开头恰好两个空格，靠转义空格写很容易被
        // rustfmt 或下一次编辑吃掉，逐格对账时就变成一片 DIFF。
        let body = [
            "本列只回答「有没有渲染层」，**不回答「该不该有」**——全 0 有两种成因，",
            "  只能靠读 accept 分开（实测：本轨 {N} 个全是 0/0/0，其中大部分是设计意图）。",
            "  accept 要求页面可见而计数全 0 = 缺渲染层，要补的是一整层 view!，不是接线",
            "  （本轮实测五项：heatmap / waterfall / scatter / a11y / scrollspy）。它们的",
            "  样式表就是渲染契约，类名与 Tone::class() / density_class() 逐字对得上，",
            "  删 CSS 等于扔掉已写完的一半设计。",
            "  accept 本来就在样式表或纯函数里的，0/0/0 是意图，不是缺口：CSS 守卫",
            "  （tokens / typography / layout / motion / elevation / palette / fonts 靠",
            "  @font-face 与 CSS 变量生效）、工具层（select::highlight / state::router）、",
            "  以及图在页上但视图换了手写的真 done（charts/donut / bars / axis / scale）。",
            "  拿 Rust 引用或本列判这三类是死代码，都会错。见 docs/bugfix/008。",
        ]
        .join("\n")
        // python 版这里写死「本轨 18 个」，是 2026-12-08 那一轮的实测数；本批真实树给出的是
        // 17 个。写死的计数在报告里就是第二个真源（同 `docs/bugfix/010` 那条），所以改成现场算。
        .replace("{N}", &soft.len().to_string());
        Self::emit(
            "第二轨——不带组件且零限定路径引用（拿着 accept 再看渲染层列）：",
            &soft,
            &body,
            out,
        );
        out.line(&format!(
            "\n合计：{} 个模块零限定路径引用（第一轨 {}，第二轨 {}）。其中状态为 done 的才是要处理的假完成。",
            rows.len(),
            hard.len(),
            soft.len()
        ));
    }
}

/// `bytes.count(sub)`：非重叠计数。空 needle 时 Python 给 `len+1`，这里同样显式处理——
/// 类名正则保证非空，但「空 needle 返回 0」与 Python 反向，写死成同一条口径省得日后踩。
///
/// 走 Horspool 而不是逐格比：`--artifact` 要在一个 6 MB 的 wasm 里逐个搜上千个类名，
/// 逐格比是「轮数 × 整个产物」（实测 14.5 s）；跳跃表把平均窗口推到针面长度量级。
/// 两边结果集合必须相同（只看「零命中 / 非零」），所以单测里钉了重叠、多出现、末位命中三种形状。
fn count_bytes(hay: &[u8], needle: &[u8]) -> usize {
    if needle.is_empty() {
        return hay.len() + 1;
    }
    let m = needle.len();
    if m > hay.len() {
        return 0;
    }
    // 坏字符表：取 needle 前 m-1 格里每个字符到末尾的距离，没出现过的给 m。
    let mut shift = [m; 256];
    for i in 0..m - 1 {
        shift[needle[i] as usize] = m - 1 - i;
    }
    let mut n = 0usize;
    let mut i = 0usize;
    while i + m <= hay.len() {
        if &hay[i..i + m] == needle {
            n += 1;
            i += m; // 非重叠：命中后整段跳过（python `bytes.count` 同口径）
        } else {
            i += shift[hay[i + m - 1] as usize].max(1);
        }
    }
    n
}

impl Tree {
    /// 第二层：拿第一层的候选去构建产物里对一次，把「换实现」和「真没做」分开。
    ///
    /// 为什么不拿全量任务扫：这一层慢（要读 5 MB wasm）而且只对「源码里看着像没接」的模块有
    /// 信息量——已接线的没必要再核。
    fn artifact(&self, rows: &[Row], dist: &Path, out: &mut Out) -> Result<(), String> {
        // `sorted(glob.glob(str(dist / "*.wasm")))`：只取该目录一层，按**全路径字符串**排序，取第一个。
        let mut wasm: Vec<PathBuf> = Vec::new();
        if let Ok(rd) = std::fs::read_dir(dist) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_file()
                    && p.file_name()
                        .is_some_and(|n| n.to_string_lossy().ends_with(".wasm"))
                {
                    wasm.push(p);
                }
            }
        }
        wasm.sort();
        if wasm.is_empty() {
            // 两条 print 而不是拼接：python 那份的第二行是由两个相邻字符串字面量**无分隔**
            // 拼成的（完整一句占一行），看着像换行其实没换。凭印象拆成两行就会对不上。
            out.line(&format!(
                "\n第二层——产物核对：没找到 {}/*.wasm。",
                dist.display()
            ));
            out.line(
                "  这一层判的是最终产物，得先 just web（dist 不入库）；\
                 在 worktree 里跑可以加 --dist <另一个树的 crates/web/dist>。",
            );
            return Ok(());
        }
        let pick = &wasm[0];
        let blob = std::fs::read(pick).map_err(|e| format!("读 {} 失败：{e}", pick.display()))?;
        let name = pick
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        out.line(&format!(
            "\n第二层——产物核对（{name}，{} B）",
            json_min::group_thousands(blob.len() as i64)
        ));
        out.line(&format!(
            "{}{}{}{}  判读",
            py_ljust("任务", 6),
            py_ljust("样式表", 30),
            py_rjust("类名", 5),
            py_rjust("零命中", 7)
        ));
        out.line(&"-".repeat(78));
        let mut by_id: BTreeMap<String, &Json> = BTreeMap::new();
        for t in &self.tasks {
            if let Ok(id) = str_field(t, "id") {
                // 后出现的覆盖：python 的 `{t["id"]: t for t in tasks}` 就是这个行为，
                // 真仓任务图 id 唯一，但「唯一」是数据现状而不是判据。
                by_id.insert(id, t);
            }
        }
        let suspects: BTreeSet<&str> = rows.iter().map(|r| r.tid.as_str()).collect();
        for tid in suspects {
            let Some(t) = by_id.get(tid) else { continue };
            for f in files_field(t)? {
                if !f.ends_with(".css") {
                    continue;
                }
                // files 里存的是完整仓径，不能再拼 crates/web。
                let css = self.root.join(&f);
                if !css.exists() {
                    out.line(&format!(
                        "{}{}{}{}  样式表不存在",
                        py_ljust(tid, 6),
                        py_ljust(&f, 30),
                        py_rjust("-", 5),
                        py_rjust("-", 7)
                    ));
                    continue;
                }
                let text = py_read(&css)?;
                let chs: Vec<char> = text.chars().collect();
                let mut cls: BTreeSet<String> = BTreeSet::new();
                for m in self.pats.cls.find_all(&chs) {
                    if let Some(g) = self.pats.cls.group_string(&chs, &m, 1) {
                        cls.insert(g);
                    }
                }
                let cls: Vec<String> = cls.into_iter().collect();
                let dead = cls
                    .iter()
                    .filter(|c| count_bytes(&blob, c.as_bytes()) == 0)
                    .count();
                let rel = f.replace("style/", "");
                let verdict = if cls.is_empty() {
                    "无类名可判"
                } else if dead == cls.len() {
                    "整表无 DOM 产出——页面上真没这个东西"
                } else if dead > 0 {
                    &format!("部分死（{}/{}），不算整表", dead, cls.len())
                } else {
                    "类名都在——源码零引用但页面有，是换了实现"
                };
                out.line(&format!(
                    "{}{}{}{}  {verdict}",
                    py_ljust(tid, 6),
                    py_ljust(&rel, 30),
                    py_rjust(&cls.len().to_string(), 5),
                    py_rjust(&dead.to_string(), 7)
                ));
            }
        }
        out.line(
            &[
                "  读法：「整表无 DOM 产出」是硬结论；「类名都在」推翻了第一层的零引用判定。",
                "  拿 0 命中下结论前先确产物是新的：随便选一个已上线模块的类名核一下应有命中，",
                "  否则可能只是 dist 没重建。",
            ]
            .join("\n"),
        );
        Ok(())
    }
}

const USAGE: &str = "\
用法：
  assay-gates probe-wiring [--root <仓库根>] [--only <W0xx,...>] [--explain]
                           [--artifact] [--dist <产物目录>] [--selftest]

用在「把一项 W0xx 从 doing 改成 done 之前」：查前端模块有没有被别的模块按
**限定路径**引用。默认扫全部任务（不只 done 的）——改之前那项还是 doing，
按 status 过滤会让工具在唯一需要它的时刻失明。

--only      只看列出的任务（逗号分隔）。
--explain   额外打印每个模块的前三条命中行，用来确认判据本身没错。
--artifact  第二层：去 dist 的 wasm 字节里搜该模块独有的 CSS 类名，把「换了实现」
            与「真没做」分开。worktree 里没有 dist（产物不入库），拿另一个已构建
            工作树的 dist 核是常态用法，故配 --dist。
--root      仓库根，默认 cwd。python 版取的是脚本所在目录的上一级，见 D153。
--selftest  造三十例假树跑一遍判据（python 版没有这一项）：全过退 0，有失败退 1。

退出码恒为 0：这是给人看的报告，不是闸门。它不进 `just check`——分不清
「CSS 守卫模块（零引用是设计意图）」与「组件未接线（零引用是缺陷）」，硬接会天天误报。
用法或环境不对（缺字段、坏 JSON、模式编不出来）退 2。";

/// 自测的一例：一棵假仓库树 + 一组参数 + 对输出的包含 / 不包含断言。
///
/// 断言打在子串而不是整份输出：本工具的退出码恒为 0，「退出码对」本身不能当结论；
/// 而整份输出会随措辞变，钉住关键子串既拦得住判据回归，又不会在改文案时假红。
/// 逐字节对账另有一轮（对真仓、对 python），两件事各管一段。
struct Case {
    name: &'static str,
    /// (相对仓库根的路径, 内容)
    files: Vec<(String, String)>,
    args: Vec<String>,
    rc: u8,
    /// (子串, 是否要求命中)
    expect: Vec<(&'static str, bool)>,
}

/// 假任务图：只写本工具读得到的三个字段，外层形状与真仓一致（`{"version", "tasks": […]}`）。
fn graph_json(tasks: &[(&str, &str, &[&str])]) -> String {
    let mut items = Vec::new();
    for (id, status, files) in tasks {
        let fs = files
            .iter()
            .map(|f| format!("\"{f}\""))
            .collect::<Vec<_>>()
            .join(", ");
        items.push(format!(
            "{{\"id\": \"{id}\", \"status\": \"{status}\", \"files\": [{fs}]}}"
        ));
    }
    format!("{{\"version\": 1, \"tasks\": [{}]}}", items.join(", "))
}

/// 正常路径的一例：给定任务与文件，另外自动补上任务图，退出码按 0 断言。
fn case(
    name: &'static str,
    tasks: &[(&str, &str, &[&str])],
    files: &[(&str, &str)],
    args: &[&str],
    expect: &[(&'static str, bool)],
) -> Case {
    let mut v: Vec<(String, String)> = files
        .iter()
        .map(|(p, t)| (p.to_string(), t.to_string()))
        .collect();
    v.push(("tasks/web_task_graph.json".to_string(), graph_json(tasks)));
    Case {
        name,
        files: v,
        args: args.iter().map(|s| s.to_string()).collect(),
        rc: 0,
        expect: expect.to_vec(),
    }
}

/// 环境 / 用法错的一例：任务图由调用方自己写（要的就是它坏得刚好好认）。
fn raw_case(
    name: &'static str,
    files: &[(&str, &str)],
    args: &[&str],
    rc: u8,
    expect: &[(&'static str, bool)],
) -> Case {
    Case {
        name,
        files: files
            .iter()
            .map(|(p, t)| (p.to_string(), t.to_string()))
            .collect(),
        args: args.iter().map(|s| s.to_string()).collect(),
        rc,
        expect: expect.to_vec(),
    }
}

impl Case {
    /// 三十例：十三条判据分支（含两个豁免与两条「不进判据」）、两个参数开关、
    /// 七种 `--artifact` 形态、七条退 2 路径，再加一条考「status 只在真要进清单时才读」。
    ///
    /// 每条都对应一段真实会错的地方，不是凑数：「注释里的路径」「`const _:` 引用块」
    /// 「`#[cfg(test)]` 之后」这三类如果没被剔出生产区，一个只在测试里被用的模块会判成
    /// 「已接线」——那正是 `docs/bugfix/008` 里九个假 done 能一直过关的机制。
    fn all() -> Vec<Case> {
        // 带组件、有渲染层的候选：`ui::w`（父 `ui`、尾 `w`）。
        let cand = "crates/web/src/ui/w.rs";
        let comp = "#[component]\npub fn w() -> View { view! { <div/> } }\n";
        // 不带组件、也没有渲染层的候选：走第二轨并打上「无渲染层」。
        let heat = "crates/web/src/charts/heatmap.rs";
        let data = "pub fn tone(v: i64) -> Tone { let _ = v; Tone::L1 }\n";
        let css = "crates/web/style/heatmap.css";
        let css_body = ".heatmap__cell--l1 { color: red; }\n.heatmap__box { margin: 0; }\n";
        let wired = "crates/web/src/views/board.rs";
        vec![
            case(
                "带组件且零引用 → 第一轨，渲染层计数非全 0",
                &[("W034", "doing", &[cand])],
                &[(cand, comp), ("crates/web/src/app.rs", "fn other() {}\n")],
                &[],
                &[
                    ("ui/w.rs", true),
                    ("ui::w", true),
                    ("doing", true),
                    ("1/0/1", true),
                    ("无渲染层", false),
                ],
            ),
            case(
                "被限定路径引用 → 不进清单",
                &[("W034", "doing", &[cand])],
                &[(cand, comp), (wired, "use crate::ui::w::Widget;\n")],
                &[],
                &[("合计：0 ", true), ("ui/w.rs", false)],
            ),
            case(
                "注释里的引用不算接线",
                &[("W034", "doing", &[cand])],
                &[(cand, comp), (wired, "// use crate::ui::w::Widget;\n")],
                &[],
                &[("合计：1 ", true)],
            ),
            case(
                "pub use 重导出不算接线",
                &[("W034", "doing", &[cand])],
                &[(cand, comp), (wired, "pub use crate::ui::w::Widget;\n")],
                &[],
                &[("合计：1 ", true)],
            ),
            case(
                "#[cfg(test)] 之后整段不算生产区",
                &[("W034", "doing", &[cand])],
                &[
                    (cand, comp),
                    (
                        wired,
                        "#[cfg(test)]\nmod tests {\n    fn t() { let _ = crate::ui::w::Widget; }\n}\n",
                    ),
                ],
                &[],
                &[("合计：1 ", true)],
            ),
            case(
                "const _: fn() 编译期引用块整块剔除",
                &[("W034", "doing", &[cand])],
                &[
                    (cand, comp),
                    (
                        wired,
                        "#[cfg(not(test))]\nconst _: fn() = || {\n    let _ = core::mem::size_of::<crate::ui::w::Widget>();\n};\n",
                    ),
                ],
                &[],
                &[("合计：1 ", true)],
            ),
            case(
                "大括号分支 use crate::ui::{w, …} 算接线",
                &[("W034", "doing", &[cand])],
                &[(cand, comp), (wired, "use crate::ui::{w, other};\n")],
                &[],
                &[("合计：0 ", true)],
            ),
            case(
                "只同名而父目录不同不算接线；无渲染层要打上标记",
                &[("W060", "done", &[heat])],
                &[(heat, data), ("crates/web/src/ui/copy.rs", "use crate::ui::copy::detail_schema;\n")],
                &[],
                &[
                    ("charts::heatmap", true),
                    ("0/0/0  ← 无渲染层", true),
                    ("合计：1 ", true),
                ],
            ),
            case(
                "src 根下的单文件不判（没有父目录限定）",
                &[("W001", "done", &["crates/web/src/shell.rs"])],
                &[("crates/web/src/shell.rs", comp)],
                &[],
                &[("合计：0 ", true), ("shell.rs", false)],
            ),
            case(
                "组合根文件名豁免 mod.rs，同目录的普通模块照判",
                &[("W003", "done", &[cand])],
                &[("crates/web/src/ui/mod.rs", comp), (cand, comp)],
                &[],
                &[("合计：1 ", true), ("ui/mod.rs", false), ("ui/w.rs", true)],
            ),
            case(
                "骨架任务 W002 豁免",
                &[("W002", "done", &[cand])],
                &[(cand, comp)],
                &[],
                &[("合计：0 ", true)],
            ),
            case(
                "--only 只看列出的任务",
                &[("W034", "doing", &[cand]), ("W050", "doing", &[heat])],
                &[(cand, comp), (heat, data)],
                &["--only", "W050"],
                &[("W050", true), ("W034", false), ("合计：1 ", true)],
            ),
            case(
                "--explain 打命中行，且命中项仍不进清单",
                &[("W034", "doing", &[cand])],
                &[(cand, comp), (wired, "use crate::ui::w::Widget;\n")],
                &["--explain"],
                &[
                    ("[W034] crates/web/src/ui/w.rs HIT", true),
                    ("views/board.rs:1", true),
                    ("合计：0 ", true),
                ],
            ),
            case(
                "非 .rs 与非 src 路径不进判据",
                &[(
                    "W099",
                    "done",
                    &[
                        "crates/web/style/w.css",
                        "crates/core/src/lib.rs",
                        "crates/web/src/ui/w.py",
                    ],
                )],
                &[(cand, comp)],
                &[],
                &[("合计：0 ", true)],
            ),
            case(
                "任务里写了磁盘上不存在的文件 → 不算候选",
                &[("W098", "done", &["crates/web/src/ui/ghost.rs"])],
                &[(cand, comp)],
                &[],
                &[("合计：0 ", true), ("ghost", false)],
            ),
            case(
                "--artifact：没有 wasm 产物时报路径不崩，且不拆行",
                &[("W034", "done", &[cand])],
                &[(cand, comp)],
                // `--dist` 写相对路径是故意的：python 侧 `Path(arg)` 也按 cwd 解，两侧都不拼 root。
                // 进程内跑时 cwd 是单测的工作目录而不是临时树，所求不存在——这正好是要考的那一路；
                // 但因此本例**不考**「相对路径落在哪」，只考取不到 wasm 时的措辞与不拆行。
                &["--artifact", "--dist", "empty-dist"],
                &[
                    ("没找到 empty-dist/*.wasm。", true),
                    ("这一层判的是最终产物，得先 just web（dist 不入库）；在 worktree", true),
                ],
            ),
            case(
                "--artifact：类名全不在产物里 = 整表无 DOM 产出",
                &[("W057", "done", &[heat, css])],
                &[
                    (heat, data),
                    (css, css_body),
                    ("crates/web/dist/pkg.wasm", "binary blob without names"),
                ],
                &["--artifact"],
                &[("整表无 DOM 产出——页面上真没这个东西", true)],
            ),
            case(
                "--artifact：类名都在 → 推翻了第一层的零引用",
                &[("W054", "done", &[heat, css])],
                &[
                    (heat, data),
                    (css, css_body),
                    (
                        "crates/web/dist/pkg.wasm",
                        "…heatmap__cell--l1…heatmap__box…",
                    ),
                ],
                &["--artifact"],
                &[("类名都在——源码零引用但页面有，是换了实现", true)],
            ),
            case(
                "--artifact：部分死不算整表",
                &[("W055", "done", &[heat, css])],
                &[
                    (heat, data),
                    (css, css_body),
                    ("crates/web/dist/pkg.wasm", "只有 heatmap__box 这一个"),
                ],
                &["--artifact"],
                &[("部分死（1/2），不算整表", true)],
            ),
            case(
                "--artifact：样式表里没有类名 → 无类名可判",
                &[("W056", "done", &[heat, css])],
                &[
                    (heat, data),
                    (css, ":root {\n  --accent: #000;\n}\n"),
                    ("crates/web/dist/pkg.wasm", "x"),
                ],
                &["--artifact"],
                &[("无类名可判", true)],
            ),
            case(
                "--artifact：样式表登记了但磁盘没有",
                &[(
                    "W058",
                    "done",
                    &["crates/web/src/ui/missing.rs", css],
                )],
                &[("crates/web/src/ui/missing.rs", data), ("crates/web/dist/pkg.wasm", "x")],
                &["--artifact"],
                &[("样式表不存在", true)],
            ),
            case(
                "--artifact 只扫第一层的候选，已接线的任务不上表",
                &[
                    ("W034", "doing", &[cand, "crates/web/style/a.css"]),
                    ("W057", "done", &[heat, css]),
                ],
                &[
                    (cand, comp),
                    (wired, "use crate::ui::w::Widget;\n"),
                    ("crates/web/style/a.css", ".alpha-box {}\n"),
                    (heat, data),
                    (css, css_body),
                    ("crates/web/dist/pkg.wasm", ""),
                ],
                &["--artifact"],
                &[("W034", false), ("alpha-box", false), ("W057", true), ("heatmap.css", true)],
            ),
            raw_case(
                "任务图不是合法 JSON → 退 2",
                &[
                    (cand, comp),
                    ("tasks/web_task_graph.json", "{ not json }"),
                ],
                &[],
                2,
                &[("任务图不是合法 JSON", true)],
            ),
            raw_case(
                "顶层是对象但没有 tasks 键 → 退 2",
                &[
                    (cand, comp),
                    ("tasks/web_task_graph.json", "{\"version\": 1}"),
                ],
                &[],
                2,
                &[("没有 tasks 键", true)],
            ),
            raw_case(
                "任务缺 id → 退 2",
                &[
                    (cand, comp),
                    ("tasks/web_task_graph.json", "{\"tasks\": [{\"status\": \"done\"}]}"),
                ],
                &[],
                2,
                &[("任务缺字段 id", true)],
            ),
            raw_case(
                "status 只在真要进清单时才读",
                &[(
                    cand,
                    comp,
                ),
                    (wired, "use crate::ui::w::Widget;\n"),
                    (
                        "tasks/web_task_graph.json",
                        "{\"tasks\": [{\"id\": \"W034\", \"files\": [\"crates/web/src/ui/w.rs\"]}]}",
                    ),
                ],
                &[],
                0,
                &[("合计：0 ", true)],
            ),
            raw_case(
                "files 不是数组 → 退 2",
                &[
                    (cand, comp),
                    (
                        "tasks/web_task_graph.json",
                        "{\"tasks\": [{\"id\": \"W1\", \"status\": \"done\", \"files\": \"x\"}]}",
                    ),
                ],
                &[],
                2,
                &[("files 不是数组", true)],
            ),
            raw_case(
                "未知参数 → 退 2（python 那边是静默忽略）",
                &[(cand, comp)],
                &["--bogus", "W034"],
                2,
                &[("未知参数", true)],
            ),
            raw_case(
                "源码目录不存在 → 退 2",
                &[("tasks/web_task_graph.json", "{\"tasks\": []}")],
                &[],
                2,
                &[("失败", true)],
            ),
            raw_case(
                "任务图整个缺失 → 退 2",
                &[(cand, comp)],
                &[],
                2,
                &[("读任务图失败", true)],
            ),
        ]
    }
}

/// 跑一例：造临时树 → **进程内**调用 `run` → 拿回退出码与合并输出。
///
/// 不起子进程：`cargo test` / `nextest` 下 `current_exe()` 是 libtest harness，它不认
/// `probe-wiring`，30 例会整排退成 harness 的用法错误（见 [`Out`] 的说明）。真跑时
/// （`just probe-wiring --selftest`）走的是同一个 `run`，两边不会分叉。
/// 仍然要 `--root` 指临时树：`run` 默认取 cwd，而单测的 cwd 是真仓，不指过去就会扫真数据。
fn run_case(idx: usize, case: &Case) -> (u8, String) {
    let tmp = crate::TempDir::new(&format!("pw-{idx}"));
    for (rel, text) in &case.files {
        tmp.write(rel, text);
    }
    let mut args: Vec<String> = vec![
        "--root".to_string(),
        tmp.path.to_string_lossy().into_owned(),
    ];
    args.extend(case.args.iter().cloned());
    let mut out = Out::buffered();
    let rc = run(&args, &mut out);
    (rc, out.captured())
}

fn selftest() -> u8 {
    let cases = Case::all();
    let mut failures = 0usize;
    for (idx, c) in cases.iter().enumerate() {
        let (rc, text) = run_case(idx, c);
        let mut bad: Vec<String> = Vec::new();
        if rc != c.rc {
            bad.push(format!("退出码期望 {}，实得 {rc}", c.rc));
        }
        for (needle, want) in &c.expect {
            if text.contains(*needle) != *want {
                bad.push(format!(
                    "{}「{needle}」",
                    if *want {
                        "输出应含"
                    } else {
                        "输出不应含"
                    }
                ));
            }
        }
        if bad.is_empty() {
            println!("  OK   {}", c.name);
        } else {
            failures += 1;
            println!("  FAIL {}", c.name);
            for b in &bad {
                println!("       {b}");
            }
            // 失败时打完整输出：这类工具的错几乎总是「某行本该出现却没出现」，
            // 只打断言不打下文的话，下一个读的人还得自己重跑一遍。
            for line in text.lines() {
                println!("       │ {line}");
            }
        }
    }
    println!();
    if failures > 0 {
        eprintln!("自测失败：{failures} 例没有按预期反应");
        return 1;
    }
    println!("自测通过：{} 例", cases.len());
    0
}

pub fn cli(args: &[String]) -> u8 {
    let mut out = Out::std_streams();
    run(args, &mut out)
}

/// 把「写到哪」和「做什么」分开：`cli` 只负责接 stdout / stderr，真正跑一遍的是这里。
/// 分开之后自测可以拿同一份代码、只换个缓冲，不必为了考输出去起子进程。
fn run(args: &[String], out: &mut Out) -> u8 {
    let parsed = match crate::parse(
        args,
        &["root", "only", "dist"],
        &["artifact", "explain", "selftest"],
    ) {
        Ok(p) => p,
        Err(err) => {
            out.err(&format!("{err}\n{USAGE}"));
            return 2;
        }
    };
    if parsed.has("selftest") {
        return selftest();
    }
    let given = crate::flag_path(&parsed, "root")
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let root = PathBuf::from(crate::links::resolve_root(&given));
    let tree = match load(&root) {
        Ok(t) => t,
        Err(e) => {
            out.err(&format!("  ⚠ {e}"));
            return 2;
        }
    };
    let only = crate::flag_path(&parsed, "only").map(|v| {
        v.to_string_lossy()
            .split(',')
            .map(|s| s.to_string())
            .collect::<BTreeSet<String>>()
    });
    let rows = match tree.scan(only.as_ref(), parsed.has("explain"), out) {
        Ok(r) => r,
        Err(e) => {
            out.err(&format!("  ⚠ {e}"));
            return 2;
        }
    };
    tree.report(&rows, out);
    if parsed.has("artifact") {
        let dist =
            crate::flag_path(&parsed, "dist").unwrap_or_else(|| root.join("crates/web/dist"));
        if let Err(e) = tree.artifact(&rows, &dist, out) {
            out.err(&format!("  ⚠ {e}"));
            return 2;
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_path_covers_prefix_suffix_and_depth() {
        assert_eq!(
            module_path("crates/web/src/ui/virtual_list.rs").as_deref(),
            Some("ui::virtual_list")
        );
        assert_eq!(
            module_path("crates/web/src/a/b/c.rs").as_deref(),
            Some("a::b::c")
        );
        // src 根下的单文件没有父目录限定 → 不判。
        assert_eq!(module_path("crates/web/src/shell.rs"), None);
        // 不是 crates/web/src 前缀 → relative_to 会抛，这里给 None（调用方已先筛过）。
        assert_eq!(module_path("crates/core/src/x.rs"), None);
    }

    #[test]
    fn count_bytes_is_non_overlapping_like_python() {
        assert_eq!(count_bytes(b"aaaa", b"aa"), 2);
        assert_eq!(count_bytes(b"abc", b"d"), 0);
        assert_eq!(count_bytes(b"", b"x"), 0);
        // python 的 b"abc".count(b"") == 4，空 needle 不是真实调用路径，但口径要写明。
        assert_eq!(count_bytes(b"abc", b""), 4);
        // Horspool 的三个坑点：重叠只计一次、针内重复字符不能跳过头、尾位命中也要算。
        assert_eq!(count_bytes(&[b'a'; 70], b"aaa"), 23);
        assert_eq!(count_bytes(b"xabcabc", b"abc"), 2);
        assert_eq!(count_bytes(b"ababaca", b"aca"), 1);
        assert_eq!(count_bytes(b"mississippi", b"ssi"), 2);
        assert_eq!(count_bytes(b"mississippi", b"ss"), 2);
        assert_eq!(count_bytes(b"mississippi", b"i"), 4);
        // 单字节针（m-1 == 0，表全给 1）与整串就是针的两端。
        assert_eq!(count_bytes(b"abcabc", b"abc"), 2);
    }

    /// 跳跃表写错时的症状是「少一次命中」，而那正是 `--artifact` 最怕的方向（把死类名说成活，
    /// 或把活的报成死）。人工举例子覆盖不到「针内字符出现在尾部之后」这类形状，所以拿改动前
    /// 那版逐格比当对照，在一段固定种子伪随机串上把长度 1..=4 的真实子串逐一比一遍——
    /// 不引任何测试 crate，也不靠随机失败重现。
    #[test]
    fn horspool_matches_the_naive_scan() {
        fn naive(hay: &[u8], needle: &[u8]) -> usize {
            if needle.is_empty() {
                return hay.len() + 1;
            }
            let mut n = 0usize;
            let mut i = 0usize;
            while i + needle.len() <= hay.len() {
                if &hay[i..i + needle.len()] == needle {
                    n += 1;
                    i += needle.len();
                } else {
                    i += 1;
                }
            }
            n
        }
        let mut state: u64 = 0x2545_F491_4F6C_DD1D;
        let mut rnd = || -> u64 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        // 字母表故意小（重得厉害），这样针里会有多个同字符、也容易出现「尾部之后又出现」的跳错形状。
        let hay: Vec<u8> = (0..512).map(|_| b"aabaca "[rnd() as usize % 7]).collect();
        for m in 1..=4usize {
            for start in 0..=hay.len() - m {
                let needle = &hay[start..start + m];
                assert_eq!(
                    count_bytes(&hay, needle),
                    naive(&hay, needle),
                    "针取自 {start}，长 {m}：{}",
                    String::from_utf8_lossy(needle)
                );
            }
            // 产物里根本不存在的针（走整段跳跃那条路）。
            for c in b'x'..=b'z' {
                let needle = vec![c; m];
                assert_eq!(count_bytes(&hay, &needle), 0, "针 {}", c as char);
            }
        }
    }

    /// 生产区行集的四个剔除点。逐行枚举而不是只看「包含哪些」：Python 的
    /// `in_test` 一旦置位就不复位，把那个模块之后的真代码也一并剔了。
    #[test]
    fn prod_lines_drops_decl_reexport_comment_and_test_tail() {
        let p = Pats::compile().expect("模式应当全部可编");
        let text = "mod w;\n\
                    pub use crate::ui::w::Widget;\n\
                    // use crate::ui::w::X;\n\
                    fn a() {}\n\
                    #[cfg(test)]\n\
                    fn b() {}\n";
        let lines: Vec<Vec<char>> = text.split('\n').map(|l| l.chars().collect()).collect();
        let prod = prod_lines(&lines, &p);
        assert_eq!(prod, HashSet::from([4]));
    }

    /// `const _: fn()` 按大括号深度整块跳；`#[cfg(not(test))]` 只跳过自身那一行。
    #[test]
    fn prod_lines_eats_fake_block_but_only_one_line_for_cfg_not_test() {
        let p = Pats::compile().expect("模式应当全部可编");
        let text = "const _: fn() = || {\n\
                    \x20   let _ = crate::ui::w::Widget;\n\
                    };\n\
                    fn c() {}\n\
                    #[cfg(not(test))]\n\
                    fn d() {}\n";
        let lines: Vec<Vec<char>> = text.split('\n').map(|l| l.chars().collect()).collect();
        let prod = prod_lines(&lines, &p);
        // 第 7 行不是意外：python 用的是 `text.split("\n")`，文件末尾那个换行会多切出一个
        // **空元素**，它不是注释也不是 `mod` 声明，于是一律算生产区。无害（没人拿空行当
        // 引用证据），但它是两侧共有的口径，所以这里按实际形状写，而不是把样例末尾的 `\n` 去掉。
        assert_eq!(prod, HashSet::from([4, 6, 7]));
        // 同行开合的引用块（`const _: fn() = || { … };`）也得整行跳掉：depth 直接回 0。
        let one_line = "const _: fn() = || { let _ = crate::ui::w::Widget; };\nfn e() {}\n";
        let lines: Vec<Vec<char>> = one_line.split('\n').map(|l| l.chars().collect()).collect();
        assert_eq!(prod_lines(&lines, &p), HashSet::from([2, 3]));
    }

    #[test]
    fn selftest_cases_all_behave() {
        assert_eq!(
            selftest(),
            0,
            "probe-wiring 的自测必须全过：它不进 `just check`、退出码又恒为 0，\
             判据失效时没有任何东西会替它报错，只有这些断言能证明它还在判它声称判的东西"
        );
    }
}
