# 架构说明（ARCHITECTURE）

> 读这份文档的顺序：先看第 1 节的分层，再看第 3 节的模块契约，
> 最后看第 5 节的不变量——那几条是改动时最容易踩坏的。
>
> 图形版两张，分工不同，不要互相替代，都直接嵌在下面（编辑器里能看，不用另开文件）：
> 模块分层图 [`architecture-modules.svg`](architecture-modules.svg)（1600×1010，可直接插入 PPT），
> 首页用的流程概念图 [`architecture.svg`](architecture.svg)（1000×620）。
> 位图与 PDF 在 `out-submission/05-architecture.png` 与 `.pdf`，那是 **2026-12-04 提交版**，
> 里面的行数与目录数停在当时（数据源和 SVG 后来都又更新过）——要当前数字以内嵌的 SVG 为准。

## 1. 分层与依赖方向

![数验 Assay 模块架构：输入层三个适配器 → crates/core 四层模块 → cli/api/web 单向依赖，四条纯度边界由 just check-arch 机核](architecture-modules.svg)

同一套事实的另一种切法：首页那张流程概念图，讲的是取数 → 判定 → 存证 → 证明 → 发布这条链，
不讲模块边界，两者不可替换。

![数验 Assay 流水线概念图：Rust 采集 → 确定性规则判定 → 证据包与 Lean 定理 → 静态前端](architecture.svg)

下面这份 ASCII 图是文字版，把每层里装了什么写清楚；逐条能否机核见第 3 节，
模块粒度与四条纯度边界见上面第一张图，不是示意；`check-arch` 另有第五条规则（前端与 CI 不直连上游平台，见 D143），那张图不画它。

```
┌──────────────────────────────────────────────────────────────┐
│  crates/web   Leptos CSR + WASM                              │
│  只读 data.json / index.json / shards/* / evidence/* /        │
│  reports/* / TopProofs.lean，不发写请求                       │
└───────────────────────────▲──────────────────────────────────┘
                            │ 静态文件（Pages）或 GET /v1/*
┌───────────────────────────┴──────────────────────────────────┐
│  crates/api   只读查询服务（axum + sqlx/Postgres）            │
│  /health /v1/runs /v1/datasets /v1/datasets/{id}/history      │
│  ingest（CLI）：读 out-*/ 产物灌库，不开 HTTP 写接口            │
│  **只存索引，不存证据**：证据仍是静态对象，服务挂了也能验       │
└───────────────────────────▲──────────────────────────────────┘
                            │
┌───────────────────────────┴──────────────────────────────────┐
│  crates/cli   assay <audit|report|explain|evidence|      │
│            prove|reports|report-one|export|serve|tamper|drift>│
└───────────────────────────▲──────────────────────────────────┘
                            │ 直接调用库函数
┌───────────────────────────┴──────────────────────────────────┐
│  crates/core                                                  │
│                                                               │
│  以下纯函数全部 re-export 自 crates/judge，下游路径不变：      │
│    checks / scoring / matrix / guard / bundle / raw_table /   │
│    redact / policy / admission / model / util（日期、舍入）    │
│    lean     Lean 文本生成（纯文本拼接，仍在 core）              │
│    drift    两次体检的指标对比与三档判定（读盘，仍在 core）     │
│    util     只剩 now_iso8601（读系统时钟）与 parallel_fill     │
│             （起线程）——两者都上不了 wasm                       │
│                                                               │
│  IO 层（显式接收路径与客户端，便于固定快照测试）                │
│    api      平台接口                                          │
│    audit    并发体检                                          │
│    evidence 原始响应存证                                      │
│    proof    快照 → 定理 → 调 lean                             │
│    aggregate 聚合                                             │
│    export   前端数据（含 --split 分层）                        │
│    explain  模型调用 + 护栏                                   │
│    single   单数据集报告渲染                                  │
│    config   key 读取                                          │
└───────────────────────────▲──────────────────────────────────┘
                            │ 唯一内部依赖
┌───────────────────────────┴──────────────────────────────────┐
│  crates/judge   纯判定层（无 IO / 无网络 / 无时钟 / 无线程）     │
│  依赖只有 serde / serde_json / sha2 / thiserror               │
│  **能编到 wasm32-unknown-unknown**：浏览器实时批次现场跑的就是它  │
└──────────────────────────────────────────────────────────────┘
```

依赖只能向下：`web → cli → core → judge`、`api → core → judge`。judge 不依赖任何
内部 crate；core 不依赖 cli/web/api；纯函数不 import IO 层。见 D122。

构建期与门禁期还有一个**不在产品依赖图里**的 crate：`crates/gates`（32,847 行、30 个文件，
`publish = false`，除 workspace 已有的 `sha2` 外只多 `unicode-general-category` 一条，以及
`check-doc-facts` 要读审计包而带上的 `tar` + `flate2`——两者版本与 `crates/core` 逐字相同，
`Cargo.lock` 里**零新增包条目**，代价是 11 个编译单元，实测见 D147）。
二十八个子命令：`sw-fingerprint` 与 `css-concat` 被 `crates/web/Trunk.toml` 的两段
`post_build` 钩子调用（原先那是两段内联 python3，所以 `just web` 得要求仓库外装了解释器）；
`check-web-layers` 与 `check-web-platform` 是 `just check` 的两道前端边界扫描（原先一份
`.py` 加一份 shell 里内联的 python，后者用 `importlib` 复用前者的 `strip_noise`，搬进来后
这份复用由 `strip.rs` 单点承载）；`check-architecture` 是架构边界门禁（原先是
`scripts/check-architecture.py` 加一层 shell 包装，它读 `Cargo.toml`，所以这个 crate 里
多了一个只支持所需子集的手写解析器 `toml_min.rs`，读到没实现的写法一律退 2，不静默给绿）；
`check-proxy-parity` 是代理与两个 Rust 适配器的字面量对账（原先是
`scripts/check-proxy-parity.py`，白名单在 JS 侧是正则字面量，所以又多一个只支持所需子集的
手写匹配器，类外的写法一律退 2）；`check-decisions` / `check-gate-doc` / `check-terms` /
`check-links` / `check-claims` / `check-style` / `check-headline` / `check-doc-facts` /
`check-help-docs` 是九道文档门禁
（前两道重写 / 核对 `docs/DECISIONS.md` 开头那张索引表与上面 5a 表的对账本体；`check-terms` 扫
`crates/**/*.rs` 的字符串字面量与四份对外文档里的违禁词，它是第一道**词表本身就在被扫目录里**
的门禁，所以词面写成 Unicode 转义，理由与否掉的方案见 D134；`check-links` 查相对路径目标与
`#锚点` 还在不在，它是第一道判据落在 **Unicode 字符属性**上的门禁——GitHub slug 的保留集要按
码点类别判，std 没有这个谓词（`char::is_alphanumeric()` 不认组合标记，会把不同标题塌缩成同一个
slug），所以按类别判再补两张版本差覆盖段，取舍与注入实测见 D135；`check-claims` 核
`docs/SUBMISSION.md` 里每个数字有没有交代、能机核的当场从**入库产物**重算比对，它是第一道
判据落在**数值格式化语义**上的门禁——`f"{int(v):,}"` 的千分位、`f"{a}/{b}"` 的**不带**分组、
`f"{v:g}"` 的六位有效与平局取偶，任何一条写歪都会让正文与来源各打一个数，见 D139；`check-style` 核
中文写作的四条数字与标点规则——千分位、数字与英文单位之间的空格、汉字后的半角标点、汉字之间的
空格，它是第一道判据落在**中文排版规则**上的门禁，也是第一道要同时对齐三个 Python 文本语义的
门禁（围栏行的 lstrip、豁免行号与报错行号那两套「行」、等长剥离），`\d` 在这里必须认整个 Nd 类
（收窄即假绿），取舍、二次复杂度与对账见 D145；`check-headline` 核对外文档里的头条数是否等于当前产物的实测（锚点 / 通用单位词 / 旧值表 / 口径等式四层），它是第一道判据落在**正则**上的门禁，为此手写 `rxmin.rs` 子集——不认的写法一律编译失败（退 2）而不是尽量匹配，取舍、四层对账与被否方案见 D146；
`check-doc-facts` 核文档里写死的三类易变事实是否等于权威值（当前版本 / 快照日期 / 产物计数），
它是第一道判定嵌在 shell 里的门禁——752 行 shell 包着四段内联 `python3 - <<'PY'`，按文件后缀统计
看不见它（见 D147）。它也是第一批要**读 gzip + tar** 的门禁：`--record` 得数出审计包里的文件数与
清单，所以走 `tar` + `flate2` 而不是 shell 调 `tar -tzf` 再解析一套输出格式——那两个 crate 正是
`core/src/pack.rs` 的写入方，读自己写的东西不该换口径。JSON 的读法沿用 D139 定完的 `json_min`，
但那边只解析不打印，所以 `--record` 的写入端在 docfacts 里另有一件 `json_dump`，逐字节复刻
python 的 `json.dump(indent=2, sort_keys=True, ensure_ascii=False)`（`cmp` 取证），登记在
不变量 17 的 `unique` 里）。`check-help-docs` 核文档里印的选项 / 子命令 / recipe 与 CLI 实际 `--help` 是否还一致（四类判红 + 一类只提示），它是第一道要**起产品二进制**取帮助的门禁（真实树真跑 30 次子进程），也是第一道判据同时落在**正则与词字符属性**上的门禁——九条模式原样搬进 `rxmin`，为此补了 `\w` `\b` 与正向前瞻，取舍、五处刻意不同与四层对账见 D148）。`check-pr-body` 核 PR 正文的「目标 / 路径 / 通过标准」三段，缺段或空段即红；本地没有正文这个事实，实跑只查模板（见 D144）。`check-audit-sources` 核政策调研凭据的三方一致：登记清单、磁盘快照（逐字节 SHA-256）、笔记里引用的 URL，外加豁免理由长度与 manifest 登记（见 D57 / D40 同族，只不过扫的是 `docs/audit/sources/`）；原先是 `scripts/check-audit-sources.py`，它是批次 3 里唯一一道判据同时落在**JSON 语义、目录遍历与 Python `repr` 打印**上的门禁，原脚本的 docstring 谎报退出码（写 2，实测走 errs 退 1），本实现照实测，六道判据、五件必须照搬与四层对账见 D149。`check-rule-parity` 串的是规格 ↔ 实现的穷举对账（`lake build` → 现算对照表并校形状 → `cargo test --test rule_parity`）；原先是 `scripts/check-rule-parity.py`，它是唯一一道**起别的语言工具链取真相**的门禁（也是唯一不给对照表留注入口的一道：对账靠 PATH 前置的假 `lake`，而不是开一个 `--table`），四件必须照搬的都落在 Python 的文本语义上——`splitlines()` 的行边界（`\x1c` 既是空白也是断行）、读表归一换行而落表留原字节、子进程输出也要过 universal newlines（这一步症状是「字节数相同、行数不同」）、`print` 补的那个换行，26 例对账与两处刻意差异见 D150。最后五个 `geom-*` **不是独立门禁**，而是 `scripts/ui-geom.sh` 的判定半边（进 `just check` 的那一道叫 `ui-geom`，命令行仍是 `bash scripts/ui-geom.sh`）：shell 从无头浏览器里量盒尺寸，这里把 `GEO|` 行 → JSON 快照 → 与入库基线逐项比，另带 migrate / update 两条基线重写（原先是 shell 里两段 `importlib` 内联 python）。它是第一道**判据是数值而不是文本**的门禁，也是第一道要把基线文件**读进来再写回去**的一道：为此把 docfacts 那件 `json_dump` 泛化成 `json_min::json_dump_value`（多收一个按深度缩进的参数），而不是抄第二份——python 的 `json.dumps` 给整数值浮点带 `.0`，Rust 的 `to_string()` 不带，读着同值、写回去基线就换了形状，而 diff 照旧全绿（见 D152）。档位表 / 选择器清单 / 宽度豁免清单仍在 shell 侧随参数传进来，它们与判定逻辑是两件事，合成一份就会分叉。最后两道 `task-graph` / `task-graph-web` 是两张 100 项任务图的自检器（迁自 615 行与 419 行 python）：它们同在 `just check` 里，但形态与上面几道不同——除了判图本身，还重写 `docs/TASK_GRAPH_100.md`、`docs/WEB_TASK_GRAPH_100.md` 与 `docs/START_HERE_ZH.md` 里的生成块，所以**块标记字符串本身就是对外契约**（手改标记会让 `--check` 红在「缺少标记」上，而不是红在图上）。两份不并成一个带 `--profile` 的模块：两张图连一处常量都不共享，且判据形状不同（主侧把十五类错误攒成一列逐条打，web 侧结构错误非空就早退）。七条 / 五条实测差异、主侧 `--check` 遇环挂死的修复与逐字节对账见 D155。
这几道搬进来时多了一个共用件 `pyscan.rs`：它们判的是「Python 眼里的行与空白」，而
Rust 的 `str::lines()` / `char::is_whitespace()` 看着一样、实际不同（前者不认 `\f \u2028`，
后者不算 `\x1c-\x1f`），所以切行 / 去空白 / 行首行尾锚点 / 读盘的 universal newlines 各只允许
一份，登记在不变量 17 的 `unique` 里。「什么算词字符」原先也在这里（`strip::is_word`），
2026-12-12 由 D148 并进 `links::py_is_word`——python `\w` 是类别 L\* ∪ N\* ∪ `{_}`，
`char::is_alphanumeric()` 比它多认 14,343 个码点，四份判据并成一份后取的是前者；
`skip_ws` / `match_token` 这两个扫描最小件仍在 `strip.rs` 单点提供，`terms` 也用它们，读盘则用
`py_read_text_lossy`（那个门禁在 python 侧是 `errors="replace"`，与文档门禁的 strict 不同口径）。
`check-claims` 另外带一件手写的 `json_min.rs`：它的引用指向 `.json` 产物，而 gates 的依赖表
**不引 serde_json**（13 个 crate 一条没加，理由与否掉的方案见 D139），所以只实现 `json.loads`
所需的那个子集，读到没写的写法一律记「引用解析失败」判红，不当成「字段不存在」、也不静默给绿。
里面的 `skip_json_ws` 与 `strip::skip_ws` 是**两条不同语义**（前者只认 JSON 语法的四个空白字符，
后者认 Unicode 全宽），名字刻意分开——登记在 `unique` 里的那条签名会把撞名当场拦下来，这一批就
被拦过一次。
它不进产品二进制、不被任何 crate import。别和
`crates/cli/src/gates.rs` 混：后者是 `just check` 红灯的唯一发出处，前者是构建与门禁工具。
`dup-check` 不在上面这几道里——它是提交前手动跑的判重工具：按 blob SHA 判工作区这些改动主干
是不是已经有了，全部已有或本地落后就退 1，让「重复提交」当场停手；要 fetch，所以不进
`just check`。迁自 `scripts/dup-check.py`，与 python 版唯一差异是 usage 首行，见 D151。
`probe-wiring` 与它同类，也是提交前手动跑的探针而不是闸门：第一层在前端源码里找「零限定路径引用」的模块
（按有没有 `#[component]` 分两轨），第二层拿候选去 dist 的 wasm 字节里搜独有 CSS 类名，把「换了实现」与
「真没做」分开。它不进 `just check` 的原因写在 USAGE 里——分不清「CSS 守卫模块零引用是设计意图」与「组件
未接线是缺陷」，硬接会天天误报。迁自 `scripts/probe-wiring.py`，退出码恒 0 这条照搬；六处刻意不同、八处
照搬不修，以及「自测为什么必须进程内跑」（`cargo test` 下 `current_exe()` 是 libtest harness，子进程方案会让
三十例整排退 101）见 D153。
`gate-timing` 与上面两道不同类：它不是元工具，而是 `just check` 的**执行外壳**——`check` 把 `gates`
整串交给它，它挨个 `just <目标>` 跑并计时，超预算只报警不判红（慢不等于错），某道红了就停在那里
交出它的退出码，空清单退 2（「空集合上的全部通过」是假绿）。迁自 `scripts/gate-timing.py`（386 行）：
清单解析复用 `gatedoc::gates_from` 而不是写第三份，判定顺序、「恰好等于预算算 ok」与 f-string 的
码点列宽逐字照搬；耗时那一列是量出来的、两侧不可能相同，所以 14 例对账只允许一条归一（那个小数列），
13 条变异注入的去向与三处刻意不同见 D154。
见 D129 与其后续条目（D130 / D131 / D132 / D133 / D134 / D135 / D139 / D144 / D145 / D146 / D147 / D148 / D149 / D150 / D151 / D152 / D153 / D154 / D155）。

实时模式另有一条**不在依赖链里**的支路：浏览器取数走 `proxy/`（Cloudflare Workers），
判定仍在浏览器里跑（`crates/judge` 编到 wasm），存证批次照旧由 `crates/core` 直连上游。
两者是同一种请求的两个出口，所以白名单与请求头必须逐字一致（见 3.14 与 D123）。

## 2. 数据流

```
平台接口
  │  api.rs（3 个端点，重试 3 次）
  ▼
audit.rs ──► out/items.jsonl            每条 = 一个 Dataset
         └─► out/catalog_snapshot.json  目录全量（补 updateTime）
                    │
                    ├─► aggregate.rs ──► summary.json / leaderboard*.md
                    │
                    ├─► explain.rs ────► explanations.json（护栏结果）
                    │
                    ├─► evidence.rs ───► evidence/<id>/{detail,preview}.json
                    │                     evidence.json（SHA-256 索引）
                    │
                    └─► proof.rs ──────► TopProofs.lean（10,767 条定理 / 498 个数据集）
                                          │ lean（外部进程）
                                          ▼
                                        verify.txt + proofs.json
                    │
                    ▼
              export.rs ──► web/data.json
                                 │
                                 ▼
                        crates/web（trunk）──► crates/web/dist
```

关键点：**证明读的是 evidence 里已落盘的 `preview.json`**，不是重新抓取。
只有证据包不存在时才回退到实时抓取，并在 `proofs.json` 里标 `source: "snapshot" | "live"`。

实时模式是另一条支路，不进产物：

```
浏览器（crates/web，wasm）
  │  fetch → proxy/（/zj/… 或 /hz/…）
  ▼
上游平台接口 ──► 原始字节（本次请求，未落盘）
  │
  ├─► crates/judge 判定链（现场跑，不写盘）
  └─► proof::fingerprint（表格指纹）──► 与 web/data.json 里的 proof.sha256 对账
```

与存证批次只差两处：字节不落盘、哈希不进门禁。所以页面必须能一眼分清「实时·未存证」
与「已存证·可复核」——整响应哈希不可复现（上游的访问计数会动），能对账的只有表格指纹。
见 D123。

## 3. 模块契约

### 3.1 `api.rs`

```rust
pub const BASE: &str = "https://data.zjzwfw.gov.cn/dopServer";
pub fn enc(id: &str) -> String;           // + / = 逐个编码
pub fn preview_rows(v: &Value) -> Vec<Vec<String>>;  // 第一行是表头

pub struct Client;
impl Client {
    pub fn catalog_page(&self, current: usize) -> Result<(total, pages, Vec<CatalogRecord>)>;
    pub fn catalog_all(&self, threads: usize) -> Result<Vec<CatalogRecord>>; // 保序
    pub fn detail(&self, id: &str) -> Result<Value>;
    pub fn preview(&self, id: &str, size: usize) -> Result<Value>;
    pub fn post_raw(&self, path: &str, body: &Value) -> Result<Vec<u8>>; // 存证用
}
```

- 分页参数必须是 `current` / `size`；`page` 会被服务端静默忽略并返回第一页。
- 失败重试 3 次，退避 300/600/900 ms。
- `post_raw` 是给证据包用的：哈希必须算在原始字节上，不能算二次序列化结果。

### 3.2 `audit.rs`

```rust
pub struct AuditOptions { pub threads: usize, pub limit: usize, pub out_dir: String }
pub fn audit(opts, client) -> Result<AuditOutcome>;
pub fn read_items(path: &str) -> Result<Vec<Dataset>>;  // 跳过坏行
```

- `done.txt` 记录已完成条数，用于续跑（跳过按 ID 判，见下）；结果按索引写回，最后顺序落盘。
- `run.json` 记「这批是怎么跑出来的」（T036）：`platform` / `catalogTotal` / `limit` /
  `threads` / `resume` / `ids`（不单取时写 `null`，不写空数组）+ `engine`：
  `version`（`CARGO_PKG_VERSION`）、`commit`（`build.rs` 构建时注入，工作区有未提交
  改动时带 `-dirty` 后缀，拿不到 git 时写 `unknown`）、`checks`（规则表指纹：
  阈值 / 权重 / 计分方式或顺序任一处变化，这个值就变）、`toolchain`（编译器身份，
  D109：`rustc` 取 `-Vv` 首行含 commit、`target` 是编译目标 triple、`profile`、
  `rustflags` 是实际生效的代码生成参数、`lockSha256` 是 `Cargo.lock` 的哈希、
  `lean` 是证明用的 Lean 版本；全部构建期注入，运行时不回问本机工具链）。
- `sourceKind`（D136）：`remote-api` / `local-file`，取自 `CatalogSource::source_kind()`
  （默认 `RemoteApi`，`news` / `fixture` / `csv` 三个本地适配器显式覆盖成 `LocalFile`）。
  聚合阶段靠它决定「大批缺 `updateTime`」往哪个方向归因：本地源没有目录接口可降级，缺的是
  条目自己的时间字段；在线源保持原措辞。老批次没记这个字段时如实说「分不清」，不替它猜。
  另外两处也按它分支：开跑前守卫的成因与出路（D137）、混源守卫（D138）。
- **落盘是原子的**（T035，D80）：`catalog_snapshot.json` / `run.json` / `done.txt` 走
  「同目录临时文件 + rename」；`items.jsonl` 是「旧内容 + 新批次」写进临时文件后
  **一次 rename 提交**。中断只会得到「上一批」或「这一批」，不会得到半批 + 重复行。
- 续跑以**实际行数**为准：`done.txt` 只是账本缓存。上一轮在「写 items」与「写 done.txt」
  之间被杀时，行数会多于账本；下次开跑按行数修正并说出来。末尾没写完的半行会被截掉
  （它不是记录，留着会让读取层拒绝整批）。
- **续跑按 ID 跳过，不按「第几条」**（T054，D85）：目录顺序在两次请求之间会变
  （接口按更新时间排序、中途有增量），按位置跳过会重复体检一批、漏掉另一批，
  而条数看起来仍对得上。跳过集合来自 `items.jsonl` 里已有的 `id`；序号接着账本编号，
  所以「一次跑完」与「断点后续跑」的 `items.jsonl` 逐字节相同（有测试钉着）。
- **续跑只许续同一批**：开跑前读 `run.json`，`platform` / `sourceKind`（D138）/ `limit` /
  `ids` 与当前不一致就报 `Unusable` 并点名两边各是多少——硬续会把两批拼成一个
  条数正常、内容混着的产物。
  与 D83 的混源守卫同一条道理：事实在 `run.json` 里，所以必须在**写入之前**查。
- **必须同时写 `catalog_snapshot.json`**——否则新环境跑 `report` 时滞后天数全空。
- 分类用的 `missing_fields` / `extra_fields` 保持声明顺序与表头顺序（与旧产物一致）。

### 3.3 `scoring.rs`

```rust
pub fn classify(d: &Dataset) -> SchemaKind;  // 五类，见 REQUIREMENTS 4.1
pub fn score(d: &Dataset) -> f64;            // 仅排序
// 「停更」的写法表在 checks::CYCLE_TABLE，判定只有 checks::is_stopped_cycle 一处；
// 这里原来有 STOPPED_CYCLES 三字符串副本，前端还有第二份，已合并（D66）。
```

唯一口径来源。任何地方要判断「字段是否一致」，都调这里，不要自己写比较。
权重不在这里写死，全部取自 `checks` 登记表。

### 3.3a `checks.rs`

```rust
pub const ALL: &[Check];                       // id / 人话 / 维度 / 权重 / 阈值
pub fn fires(c: &Check, f: &Facts) -> bool;    // 命中判定，只有这一处实现
pub fn tally(facts: impl Iterator<Item = Facts>) -> Vec<(&Check, usize)>;
pub fn schema_mismatch(f: &Facts) -> bool;     // = summary.schemaMismatch 的口径
```

阈值与权重的唯一来源。`desc_len < 10`、空值率 `> 30%`、滞后 `> 90 / 365` 天、
停更词表这些数字只在这里出现；`scoring` / `aggregate` / `export` / 前端全部引用它。
这张表还会随 `export` 发布进 `data.json` 的 `checks` 字段，站点原样印出来——
「尺子」本身也要能被检查。见 D30。

**`rule`（`Fixed` / `Slope` / `Annotate`）与 `weight` 是两件事。** `weight == 0`
不等于「不计分」：`empty-rate-high` 的 weight 就是 0，但它按空值率斜率最多贡献 3 分。
页面原来拿 0 当哨兵，把它印成「只标注」，与同一行的 note 打架——没有任何测试会红（D47）。
现在 `rule` 随 `CheckRow` 导出发给前端，判断计不计分只看它。
`weight` 只在 `Fixed` 时有意义；`Slope` 的斜率与上限写在 note 里，且有测试绑住
（改 `EMPTY_SLOPE` / `EMPTY_CAP` 忘改文案会红）。

### 3.4 `lean.rs` / `proof.rs`

```rust
// lean.rs：纯文本生成
pub fn count_empty_theorem(dataset: usize, col: usize, count: usize) -> String;
pub fn rows_block(name, dataset, rows, ncols, rate_percent) -> String;
pub fn module(blocks: &[String], theorems: &[String]) -> String;

// proof.rs：编排
pub fn prove_top(items, top, out_dir, client) -> Result<ProofOutcome>;
```

定理形如：

```lean
theorem empty_0_3 : countEmpty rows_0 3 = 2 := by decide
```

- 数据以 `List (List Nat)` 嵌入，1 = 空值。
- `proofs.json` 的 `sha256` 是**样例行**的哈希，格式必须与
  `json.dumps(rows, ensure_ascii=False)` 一致（分隔符带空格），否则历史哈希全变。
- 定理数 = 每个数据集列数之和（当前 10,767，覆盖 498 个可证数据集）。

### 3.4.1 规则规格：`lean/FiresSpec.lean`

上面的定理证「这批数据满足阈值」，规则本身是前提——`fires_core` 把 `>` 写成 `>=`，
定理照样全过。规则的独立描述在 `lean/FiresSpec.lean`：十个分支只写 Bool 语义，
不引用 Rust。`lean/Parity.lean` 在纯事实域的全部 640 组输入上求值
（5 类 schema × 2^7 个 Bool / 边界取值，× 10 条规则 = 6,400 条结论），
`crates/core/tests/rule_parity.rs` 用 `checks::fires_core` 逐条重算，不一致就打印反例。

`just check-rule-parity` 串起三段（`lake build` → 生成对照表 → 对账），
`--selftest` 用「改一条结论 / 抽一条规则 / 空表 / 翻一条阈值边界」四种破坏证明门禁会红；
CI 是独立的 `rule-parity` job。对照表不入库：它唯一合法的来源是规格的现算结果。
规格侧刻意复制 `DESC_MIN = 10`——规格若引用实现的常量，就退化成「实现和自己相等」。

「逐条重算」之外还有三道**覆盖**断言（`rule_parity.rs`）：每条规则都必须出现在表里；
每条规则都必须覆盖全部 640 组输入（重复行或漏行即红）；每条规则都必须出现**两种结论**——
否则规格退化成常量，6,400 条全一致也证明不了什么。这是「检测测试本身」的对应物：
只证明「对的表能过」等于没证明，得先证明这张表不是空壳。当前实测 10 条规则无一单边
（最少的一条也是 160 : 480）。

另有一张**阈值边界表**（`Parity.lean` 输出的 `-- lag --` 段）：主表的 `overdue` /
`empty_rate_high` 是薄壳算好的 Bool，阈值本身不在域内——`fires_core` 把 `>` 写成 `>=`
时，如果薄壳正好也写错，6,400 条会一起对得上。逾期判定（7 / 10 / 45 / 400，来自
`kind_threshold`）与滞后分桶（90 / 365，`LAG_WARN_DAYS` / `LAG_LONG_DAYS`）共用一个
比较点 `checks::exceeds_days`，规格侧 `lagExceeds` 在 6 个阈值 × 3 个见证点
（`limit-1 / limit / limit+1`）上逐条对账（18 条）；`>` 写成 `>=` 会有 6 条当场翻面。
`empty_rate` 的 `0.3` 不进这张表：f64 比较在 Lean 侧没有可判定的离散语义，
那份边界由 `checks.rs` 的单测（`0.0 / 0.3 / 0.30001 / 1.0`）钉住。

### 3.5 `evidence.rs`

```rust
pub fn capture_top(items, top, out_dir, client, threads) -> Result<EvidenceOutcome>;
pub fn hex(bytes: &[u8]) -> String;

// CLI: assay verify-evidence <索引> <证据目录>
// 索引支持 evidence.json（items[]）与 data.json（datasets[].evidence），逐份重算哈希比对
```

- 每条存 `detail.json`、`preview.json`（原始字节，不做任何转换）。
- SHA-256 = `sha256(detail || EVIDENCE_SPLIT || preview)`；分隔符的**唯一定义**是
  `evidence.rs::EVIDENCE_SPLIT`，落盘 / 复核 / 测试都走 `evidence_sha256()`。
- 前端重算、印给评委的命令、线上终检各持一份字面量副本，由
  `scripts/check-evidence-marker.sh` 守它们与 core 逐字一致（进 `just check`，见 D57）。
- 目录名 = `safe_id(id)`：只保留字母数字与 `- _`，长度 ≤ 64。
  唯一定义在 `util::safe_id`；前端 `model.rs::report_path` 持一份规则副本，
  由 `scripts/check-safe-id.sh` 守逐字一致（进 `just check`，见 D58）。
- 线程并发，索引按原顺序落盘。
- **每条证据交代三样**（D79）：从哪来、什么时候、取了哪一段。
  - `detailRequest` / `previewRequest`：`{method, url, body}`。POST 必须连请求体一起记，
    只记 URL 等于让复核方猜参数。地址里**不许出现 key**——`tests/source_contract.rs`
    对四个注册源逐条检查（方法只能是 GET/POST、地址必须是绝对地址、不许带 `key=`）。
  - `fetchedAt`：ISO8601，抓取当时的时间。
  - `sealRanges`：`{detail: [start, end), preview: [start, end)}`，指这两段字节在封条输入里的位置。
    **记区间而不是只记长度**：长度相同的两段可以内容不同，区间能回答「哈希覆盖的是
    整个文件，还是只覆盖了前 N 字节」。`verify-evidence` 拿文件实际长度重算，对不上就点名。
  - 适配器给不出请求地址时 `capture_one` **直接拒绝**（在落盘之前）：宁可抓不到，
    也不要一份只有哈希、说不清从哪来的证据。
- 老产物没有这三个字段（那时只记哈希和长度）。复核**不补、不猜、不判这一项**——
  给历史证据编一个地址，比缺字段更坏。
- `verify-evidence` 是这个哈希的**逆操作**，进 `just check` 与 CI：改证据里一个字节就红。
  网站详情页把等价命令（`shasum -a 256`）直接印在证据面板上，评委不用装任何东西就能自己验。

### 3.5a `bundle.rs`

```rust
pub struct Entry { path: String, sha256: String, bytes: u64 }
pub struct Manifest { format: u32, digest: String, entries: Vec<Entry> }

pub fn build(entries: Vec<Entry>) -> Manifest;      // 归一路径 → 排序 → 算聚合哈希
pub fn check(manifest: &Manifest, actual: &[Entry]) -> Check;

// CLI: assay bundle-manifest --root web   写 web/manifest.json
// CLI: assay verify-bundle --root web     双向闭包校验，进 just check
```

- 聚合哈希 = 按路径排序后逐行 `path\tsha256\n` 再取 SHA-256。**分隔符不能省**：
  没有它，`ab|c` 与 `a|bc` 会拼出同一串。
- `check` 报四种问题：缺失、孤儿（磁盘有清单没有）、被改（哈希或字节数不同）、
  清单自洽失败（`digest` 与 `entries` 对不上，即清单被手改）。前两种是**双向闭包**——
  `verify-evidence` 只覆盖「引用 → 文件」一个方向，孤儿文件只有这里看得见。
- 范围固定：`data.json`、`TopProofs.lean`、`evidence/**`、`reports/**`。清单不登记自己
  （哈希不收敛），不登记 favicon / og.png（换图会让整仓哈希动，淹没真信号）。
  代价是这两张图不在双向闭包里，于是各有另一条约束：`og.png` 由 `scripts/og-render.sh`
  从当批 `data.json` 重渲，PNG 里嵌着输入摘要，`og-check` 对不上就红（手放的图没有摘要，
  同样红）；`favicon.svg` 只靠 diff 里看得见。
- 纯函数：扫描目录在 CLI，判定在 core。所以它进 `check-arch` 的纯模块清单，
  也进变异测试的取样范围。

### 3.6 `aggregate.rs`

```rust
pub type Ymd = (i64, i64, i64);
pub fn base_date_of(run_json_path: &str) -> Result<Ymd>;  // 本批 run.json 的 capturedAt
pub fn lag_days(update_time: &str, base: Ymd) -> Option<i64>;
pub fn aggregate(items_path, catalog_path, out_dir) -> Result<Value>;
```

基准日不再写死在仓库里：每批 `run.json` 记下自己的 `capturedAt`，同一批重跑逐字可复现，
换批就换基准日。拿不到就报错，不猜一个日期。见 D101。

- 排序并列时按首次出现顺序（复刻 Python `Counter.most_common` / 稳定排序）。
- 所有比例保留 4 位小数，`round_to` 用格式化实现，与 Python `round` 同口径。
- `days_between` 调 `util::days_from_civil`——公历算法只有这一份实现，
  页头时间戳用的是同一个函数（不变量 14 / D60）。
- 时间戳必须校验时分秒；平台存在 `09:70:21` 这类脏值，Python 会拒绝，Rust 也要拒绝。
- **`emptyRateP90` 的下标是 `floor(0.9n)`**（`p90_index`），不是相邻秩 `ceil(0.9n)-1`：
  两者只在 n 是 10 的倍数时差一格，而已发布的 `summary.json` 全用前者，
  换定义会让新旧数字不可比。doc 与测试都把这个当约束（D45）。
- `emptyRateMedian` 是漂移判定的输入（差 5pp 判 Drifted），所以 `median` 的边界
  （空 → `null`、偶数取中间两个平均）有独立单测，不靠上层集成测试顺带覆盖。

### 3.7 `guard.rs` / `explain.rs`

```rust
pub fn check(text: &str, facts: &[(&str, String)], max_numbers: usize) -> (bool, Vec<String>);
pub fn dataset_facts(d: &Dataset, lag: Option<i64>, dept: &str) -> Vec<(&'static str, String)>;
```

- 数字归一：去千分位、去尾零；比例同时接受 `0.6667` 与 `66.67%`。
- 全文最多 3 个数字；空输出、结尾不完整（不以 `。！？”` 结尾）、数字越界都算不合格。
- 不合格重试 1 次；仍不合格标 `rejected`，前端不展示。
- 模型看不到原始数据，只能看 `dataset_facts`。

### 3.8 `single.rs`

```rust
pub fn render(d: &Dataset, lag, ev, rows, explain) -> String;
pub fn render_top(items, top, out_dir, dest, explanations) -> Result<RenderOutcome>;
pub fn load_explanations(out_dir) -> HashMap<String, String>;
```

- 一条数据集一页 Markdown：字段差异、原始样例、证据哈希、通过护栏的 AI 解读。
- `render_top`、证据落盘、证明生成、AI 解读都调用 `scoring::pick_top`
  （`has_preview == 1` + `score` 降序 + 截前 N），这四份产物因此挑中同一批数据集；
  文件名走 `util::safe_id`，前端用同一映射拼链接。见 D59。
- 只收 `status == "pass"` 的解读，与页面同口径。

### 3.8a `aigc.rs`

```rust
pub fn content_id_of(text: &str) -> String;   // sha256:<64 hex>
pub fn label_block(label: &Label) -> String;  // Markdown HTML 注释块
pub fn parse_label(md: &str) -> Option<Label>;
pub fn verify(text: &str, label: &Label) -> Result<(), String>;
```

- 生成合成内容的**隐式标识**（《人工智能生成合成内容标识办法》2025-09-01 施行）：
  显式标识是「## AI 解读」这个标题，隐式标识是正文后面的注释块
  （`kind` / `provider` / `content-id`），渲染时看不见、源文件里在。
- **内容编号用正文的 SHA-256，不用流水号**：流水号只能证明「我发过一条」，
  证明不了「你手上这条就是我发的那条」。算的是去首尾空白后的正文——复制一段话时
  首尾空白不可控，算进去会让「原样复制」也验不过。
- 只有真的含 AI 正文的报告才盖章。给确定性算出来的数字盖「AI 生成」章是虚假标识，
  比不标更糟（`report_without_ai_text_has_no_label` 钉住这一条）。
- 解释层每条 `pass` 的正文在 `explain.rs` 里补 `content_id`，与落盘的那份正文同源。

### 3.9 `export.rs`

```rust
pub fn export(opts: &ExportOptions) -> Result<ExportOutcome>;
```

- 输出单文件 JSON，字段名 camelCase，与前端 `model.rs` 一一对应。
- summary 里补 `proofCount` / `evidenceCount` / `explainCount`。
- 按 `score` 降序（**稳定**排序，同分保持 `items.jsonl` 顺序；缺 `score` 按 0 算，
  见 D48），`limit` 截断。排序只有 `sort_by_score_desc()` 一处实现，
  `index_rows` 与 `export` 共用。
- `reports_dir` 下存在 `safe_id`.md 的行输出 `report: true`，前端据此渲染下载链接。

### 3.10 `drift.rs`

```rust
pub fn compare(baseline: &Summary, current: &Summary, th: &Thresholds) -> DriftReport;
```

- 纯函数：只吃两份 `summary.json`，不碰网络、不碰文件。读写在 `cli` 层。
- 先判**这一轮数据可不可信**再看指标：`withPreview / audited`（**样例覆盖率**，
  不是抓取成功率，见 D56）跌 >5pp，或目录条目减 >20%，直接判 `Suspect`，
  其余指标一概不作数。
- 再逐项比指标，超阈值记 `Drifted`，否则 `Healthy`。`audited` 数量变化只记录不告警。
- 结论映射成退出码：`Healthy → 0`、`Drifted → 1`、`Suspect → 2`。
- 基线快照里保留 `commit` 与 `capturedAt`，报告能追到「跟哪一次跑的比」。

### 3.10a `history.rs`

```rust
pub struct Point { date, audited, with_preview, lag_over90, mismatch, all_empty, stopped, empty_over30 }
pub fn from_summary(date: &str, summary: &Value) -> Option<Point>;
pub fn merge(existing: Vec<Point>, new: Point) -> Vec<Point>;
pub fn append(path: &str, point: Point) -> Result<Vec<Point>>;
```

- 只收**原始计数**：问题分随权重变，进了曲线就没法回答「你们是不是调过权重」（D31）。
- `from_summary` 缺任何字段返回 `None`，调用方整条不记——补 0 会在曲线上画出假的好消息。
- `merge` 同日期**替换**（重跑修正当天的数，不画两个点），按日期升序，只留最近 260 条。
- 日志是 git 里的 `history/summary.json`；`export` 只读它并嵌进 `data.json` 的 `history`，
  写入只发生在 `assay history` 一处。日志坏了让导出失败，不静默当空。
- **一份日志只记一个源**：`append` 拒绝把另一个源的点写进来（两个源的计数画在同一条
  曲线上，涨跌是两种东西相减）。多源靠多份日志：`export --other-history` 可重复，按源名
  分组嵌进 `data.json` / `index.json` 的 `histories`；与本批同源或读不出源名的日志整份
  跳过并说清，不猜。见 D127。

### 3.11 `crates/web`

- Leptos 0.7 CSR，trunk 打包；hash 路由：`#/`、`#/detail/<urlencoded id>`、`#/proof/<id>`、
  `#/checks`、`#/dept/<urlencoded 部门名>`，新增两个全量索引 `#/depts`（全部部门）、
  `#/proofs`（全部可证条目）。顶栏四个入口：榜单 / 部门索引 / 证明索引 / 判定规则。
- 源码按「谁能碰浏览器」分四层，由机器核对，不靠记：
  - `platform/` 是**唯一**允许 `web_sys::`、裸 `window()` / `document()` / `localStorage`
    的地方。`check-web-platform`（自带 `--selftest`）零容忍，命中时点名该搬去哪个
    platform 模块；平台层每一处都带 native 降级，所以业务层整页能在 `cargo test` 里渲染。
    `check-web-layers` 另管三条：业务层零 `web_sys::`（按文件冻结的基线已清空）、
    `charts` / `format` 不许引 Leptos、`ui` 不许反向依赖 `views`。
  - `views/` 只做页面组装；`ui/` 是无状态展示件（顶栏、页脚、面包屑、表、抽屉……），
    不反向依赖 `views`；`state/` 放地址、偏好、锚点与路由；`charts` / `format` / `select` /
    `domain` 是纯函数；`shell.rs` 只做转发，`app.rs` 只留组合根（持全局信号、按路由分派）。
  - 依赖严格单向 `app → views → ui/state → shell/纯函数 → platform`，无环；跨模块函数
    用 `pub(crate)`。测试随被测函数走。见 D43、D58。
- 路由只有 `state/router.rs` 一张 `ROUTES` 表：解析按表由上往下试，拼接回表里查段名。
  `Route::place` 是穷尽匹配，给变体加地址漏了就编译不过——「加了视图忘了路由」从
  「靠人记得」变成「跑不起来」。认不出来的路径回 `Route::NotFound`，不落回目录：
  落回目录会让读者以为地址有效、只是内容不对，之后照那个形状再写一遍还是错。
- 骨架在 `ui/navigation.rs`（`PageShell`）：`header` / `nav` / `main` / `footer` 四个
  landmark 与跳过链接。跳过链接是页面上第一个可 Tab 的东西，且它是一个真链接
  （`href="#main"`）但点击不换 hash——`#main` 会被路由解析成「回目录」，一按 Tab
  就被送回首页，比不跳还糟。面包屑不进骨架，它得跟着各视图的 `<h1>` 走。
- 断点只有 `platform/media.rs` 一个数（`COMPACT_MAX = 720`，闭区间）。业务层写
  `compact_now()` / `watch_compact()`，不自己拼 `(max-width: …)`、也不自己比宽度；
  订阅可注销，同一查询只挂一条 DOM 监听，最后一个订阅者走掉就摘除。native 与拿不到
  `matchMedia` 时按**宽档**兜底：宽档是摊开的那一档，最坏只是窄屏上挤，内容还都在。
- 过渡在 `platform/view_transition.rs`：`plan()` 是纯函数，三份输入四种结论，降级分
  `SamePage`（只有参数变）/ `ReducedMotion` / `NoSupport`，三种都立刻改 DOM——动效不是
  功能，不能为它让翻页慢一帧甚至不翻。`switch()` 保证 `update` 恰好跑一次：过渡照常
  发起而回调没被调时，只有不经过 `on:click` 的导航会停在原地。
- 令牌的**取值**仍然只有 CSS 一份（`style/tokens/*.css` 与各视图样式）；Rust 侧持的是
  逻辑要用的**数字与关系**，再用三处测试把 CSS 那份钉住：`ui/critical_css.rs` 把首屏
  内联的每条声明按 `/*s:路径*/` 出处回查源样式表里同一个选择器，`ui/density.rs` 的三档
  内距与 `components/density.css` 逐档对账，`platform/media.rs` 用 `include_str!` 把
  `facets.css` 的断点读进来比。判据是「内联块必须是被引样式表的子集，逐条相等」，
  与 `FiresSpec.lean` 对 `fires_core` 的关系同一个理由——引用实现的常量，规格就退化成
  「实现和自己相等」。为什么这样切、代价是什么见 D107。
- 数据只读 `data.json`；不做任何写操作、不调平台接口。
- 八个视图：榜单（搜索/部门/排序/三个筛选，每页 25 条分页）、详情（六维体检卡 + 字段差异 +
  AI 解读 + 证据 + 证明入口 + 报告下载）、证明（PASS、哈希、`TopProofs.lean` 原文按行号排版
  与定理名深链接、下载）、判定规则
  （10 条检查项与全量命中数）、部门（全量统计 + 本部门榜上条目分页）、部门索引 `#/depts`
  （全量 2,500 个部门，分页）、证明索引 `#/proofs`（全部可证条目，分页）、批次对比
  `#/compare?a=…&b=…`（两批七项计数并排，差值方向与「变好了／变坏了／没变」由纯函数判，
  方向与结论是两个独立信号，不只靠颜色）。选择键是 `源名@日期`，身份未知（老日志）时
  **就是日期**——与多源之前的口径逐字相同，已发出去的分享链接不会被废掉。对比页吃
  `Data::all_history()`（本批 `history` 加其它源的 `histories`，本批优先、身份未知不并入
  任何源），不新增口径；跨源时结论列只给方向（升 / 降 / 持平），不给好坏——两个平台没有
  先后。见 D127。
- 分页的页数、区间、页码条是 `crates/web/src/pager.rs` 里的纯函数，native 可测
  （`just test` 覆盖 web）。三处列表共用同一套：榜单 500 条、部门索引 2,500 个、证明索引
  498 条。行号用**全局名次**，页码信号提升到根组件——从详情页返回时视图会重建，信号留在
  局部就会把读者送回第 1 页（D39 / D41）。
- 页码同时写进地址栏：`#/?p=20`、`#/depts?dp=3`、`#/proofs?pp=16`、`#/dept/<名>?gp=2`。
  四个键互不干扰，因为四份页码各活各的；`p=1` 时删掉该键，第 1 页就是「不带参数」。
  写回用 `history.replaceState` 而不是改 `location.hash`：后者会触发 `hashchange` →
  重新解析路由 → 视图重建，滚动位置丢，而且每翻一页往历史里塞一条。见 D49。
- 榜单的筛选与排序也进地址栏：`q`（关键词，编码后写）/ `dept`（部门名）/ `sort`
  （`score` / `empty` / `lag`，`score` 是缺省不写）/ `st`、`em`、`mm`（三个勾选框，写 `1`）。
  六个信号同样提到根组件（`board::Filters`），理由和页码一样：视图随路由重建，
  局部信号一重建就回默认。**URL 里写了的键才覆盖内存值**——从详情页回到干净的 `#/`
  时读不到，要保住筛选再补写回去。写回走 `shell::merge_query`（纯函数，native 可测），
  一次构造、一次 `replaceState`。见 D50。
- 三个筛选复选框必须同时绑 `prop:checked`：只绑 `on:change` 的话，从 `#/?st=1` 进来
  会「列表筛好了、框却是空的」。部门下拉用 `<option selected>` 早就绕过了同一个坑。
- 从 URL 读筛选（`Filters::adopt`）会顺带把页码重置到 1——除了 URL 自己写了 `p` 的情况。
  「换了筛选却停在第 8 页」在只有 3 条的部门上看起来就是坏的。见 D50。
- `parse_route` 先把 `?query` 整段剥掉再做路径匹配。原来各分支自己 `split('?')`，
  而 `depts` / `proofs` / `checks` 拿的是精确相等——`#/depts?dp=2` 会一路滑到 `Route::List`，
  症状是「点了部门页的下一页，页面跳回榜单」，而链接看着完全正常。
- 首屏「点这里，现场验一条」与详情页「跳到证据，当场重算」只做路由切换 + 滚动到
  `#d-evidence` 锚点，不碰证据链；验证按钮的行为不变。详情页七段的锚点统一带 `d-`
  前缀（`d-verdict` / `d-dims` / `d-explain` / `d-schema` / `d-evidence` / `d-proof` /
  `d-raw`），旧链接里的裸名字仍由 `state::anchors` 的 `LEGACY` 认。见 D106。
- 变了的东西要说出来：`.pager-count` 与榜单的筛选命中数（`.filter-note` 里的
  `<span role="status">`）是 live region，改动后会播报。筛选那处只包数字、不包
  「清除筛选」按钮——整段包进去会把按钮文本一起读出来。见 D52。
- 取不到 `data.json` 要明确报错，不能停在骨架屏。三种失败分开说（请求发不出去 /
  非 2xx / 不是展板数据），并给「重试」按钮。`verify-ui.sh` 用一份**没有** `data.json`
  的临时站点做负向验证——正向测试永远证明不了「失败时会怎样」。见 D51。
- 浏览器前进/后退通过 `hashchange` 监听同步。`scripts/verify-ui.sh`（`just verify-ui`）
  在无头 Chrome 里逐条点真实入口；`scripts/a11y.sh`（`just a11y`）跑 axe-core 扫八个视图；
  `scripts/ui-shots.sh`（`just ui-shots`）在 390×844 断言八视图无横向溢出；
  `scripts/ui-geom.sh`（`just ui-geom`）在 1280×900 / 820×1180 / 390×844 三档各自
  把八视图关键元素的盒模型与 `crates/web/geometry-baseline.json` 逐项比（W006/W091）。
  **CI 的 wasm job 四关都跑**——`ubuntu-latest` 自带 `google-chrome`，dist 也已经在同一步
  构建好，代价只是多几十秒（D53）。四关各管一件事：`a11y` 只扫描不点击、证明不了按钮
  有用；`ui-shots` 只看窄屏会不会溢出；`ui-geom` 只看盒模型有没有被顺手改掉——容器查询
  上线后一个视图至少三套布局，只量一档等于只验了三分之一。

  几何基线只记由 CSS 算出来的量（宽度、内边距、外边距、字号、行高、圆角、边框），
  不记高度与命中数，行内元素的宽度也不比——否则数据集改个名、或换一台机器字体不同，
  就会红一片，而那种红与「布局真写坏了」长得一模一样。门禁一旦红在噪音上，几天后
  就没人看输出了。每档各带一份容差（桌面 0.5 / 平板 0.8 / 窄屏 1.0，越窄的档百分比
  轨道取整越明显），遇到「这一档本来就没有这块内容」时如实记跳过并计数，不按缺失判死。
  改对了要前进基线（`just ui-geom --update --tier <档>`），并在提交里说明为什么。

### 3.12 `crates/api`

```text
assay-api                                    # 起服务（等价于 assay-api serve）
assay-api ingest --out out-full --captured-at 2026-11-18 [--commit SHA]
just api-e2e                                 # 真库端到端自测（自带临时 Postgres，自动清理）

GET /health
GET /v1/runs?platform=zj
GET /v1/datasets?run=&q=&dept=&sort=score|empty|lag&stopped=&mismatch=&minEmpty=&page=&size=
GET /v1/datasets/{ext_id}/history
```

- **对外只读**。没有 HTTP 写接口、没有账号、没有任务队列。加写接口之前先想清楚：
  写进来的东西要不要也进证据链？如果要，先设计签名。
- **唯一的写路径是 `ingest` CLI**，不监听端口。理由见 D21：写库只需要一个人，
  查询才需要服务；而且 CLI 能在 CI 里跑，服务挂了不影响跑批。
- **不存证据**。原始响应、哈希、Lean 证明都是静态对象；库里只有
  `platform / run / dataset / observation` 四张表。证据要是依赖服务在线才能验，
  「可复核」就退化成「相信我们」。
- `ingest` 的行来自 `export::index_rows`——与静态 `index.json` 同一个 `row()` 派生，
  所以接口和静态站不会对同一条数据给出不同分数。有单测逐字段比对两侧。
- `DatasetRow` 的字段集与 `web/index.json` 单行**完全一致**：前端从读静态文件切成
  调接口时，只需改 fetch，`Row` 结构体不动。有一条单测锁住字段名。
- 过滤条件全部走可空参数（`$2 is null or ...`），排序键是三个固定字符串的
  `match` 白名单。**不做动态拼 SQL**——这是全项目唯一可能被注入的地方，
  而它换来的灵活性这里用不上。参数归一化（空搜索词、页码、页大小、非法下限）
  是纯函数，在 CI 里跑，不需要 Postgres。
- `captured_at` 存 ISO 文本（`YYYY-MM-DD`）而不是 `date`：ISO 日期按字符串排序
  即按时间排序，为此引一个时间库不值得——`chrono` 已被 RUSTSEC-2026-0543 判
  unmaintained，core 里的公历换算本来就是自己写的（`util::days_from_civil`）。
- **「最近一次 run」按 `captured_at` 取，不用 `max(id)`**：`run.id` 是 serial，
  同一天重灌（upsert 冲突）也会消耗序列，所以 id 顺序不等于日期顺序。按 id 取会让
  重灌一次旧日期之后，接口默认返回的榜单悄悄退版本。
- 启动时自动跑 `migrations/`。单实例、无状态、可随时重建，这是「零运维」
  在后端仍然保留的那部分。

### 3.13 `crates/cli`

入口只做三件事：定义参数、构造数据源、把子命令交出去。原 `main.rs` 1,298 行，
把 clap 定义、19 个子命令、六道门禁、终端表格和 HTTP 服务挤在一起（D44）。

| 文件 | 职责 | 边界 |
|---|---|---|
| `main.rs` | `Cli` / `Command`（clap）、`main`、`make_source` | 唯一知道「有几种数据源」的地方 |
| `commands.rs` | 19 个分支的编排 + 读 summary / 写文件 / 日期 | 判定不在这里，只做路径拼接与输出格式 |
| `gates.rs` | 产物清单 / 证据 / 报告 / 证明四道校验 + 篡改自测 | **凡是返回 `i32` 的都在这里**，`just check` 的红灯只从这一处发出 |
| `term.rs` | 检查项表格：`pad` / `width` 按显示宽度对齐 | 中文双宽，算法有单测；表格歪了没有门禁能抓 |
| `serve.rs` | 本地静态服务 | `canonicalize` + `starts_with(root)` 双层防穿越 |

- 退出码就是门禁语义（0 通过 / 1 不通过 / 2 跑批不可信），所以校验函数返回 `i32`
  而不是 `Result`：折成 `Err` 再统一打印会丢掉「哪一条红」。
- `serve` 只监听 `127.0.0.1`，用途是看 `just web` 的产物，不是生产服务。
- 新增子命令时改三处：`Command` 枚举、`run` 的分支、以及（若涉及判定）core 里的实现。
  参数即使与全局 `--out` 同名也要改名——clap 按 id 合并，同名会让子命令字段被全局默认值覆盖（`--dest` 就是这么来的）。

### 3.14 `proxy/`（实时取数代理，不在依赖链里）

它不是 Rust crate，也不进任何一条依赖方向：独立部署的 Cloudflare Workers，浏览器实时
模式取数时唯一的出口。存证批次**不走它**（存证由 `crates/core` 的 `api.rs` 直连上游）。

| 文件 | 职责 | 边界 |
|---|---|---|
| `src/index.js` | 字节透传 + 代设 `Referer` / `User-Agent` / `Content-Type` + 补 CORS 头 | 不读响应体、不重序列化、不缓存、不重试、不做判定 |
| `wrangler.toml` | 部署配置与 `ALLOWED_ORIGINS` | 允许来源与 JS 的 `DEFAULT_ORIGINS` 必须同一份 |

- **为什么需要它**：浏览器发不出 `Referer` 与 `User-Agent`（forbidden header），两个
  上游也都不回 CORS 头（实测见 D122）。没有它，实时模式只能当转述者。
- **路径白名单**：`/zj/<浙江平台路径>` 与 `/hz/<hzdata 路径>`，两张表之外一律 404——
  开放转发等于把 Worker 变成任意 HTTP 出口。
- **字节纪律**：请求体 `request.body` 原样转发、响应体 `upstream.body` 原样返回；
  `Accept-Encoding: identity`（Workers 默认会协商压缩并自动解压，而存证的是未压缩
  字节）；路径用 `url.pathname` 原样取，**不许** `decodeURIComponent`——`api::enc` 编出
  的 `%2B` / `%2F` / `%3D` 必须原样到上游。见不变量 16 与 D123。
- **可比口径**：整响应字节**不可复现**（上游的 `visitsCount` 会被我们自己的请求推高），
  实时与存证可比的是**表格指纹** `proof::fingerprint`。页面上不许出现「实时算的 SHA-256
  等于存证的 SHA-256」。
- **门禁**：`check-proxy-parity`（`crates/gates/src/proxy.rs`）把白名单与两个 Rust 适配器的
  `BASE` / 端点 / `Referer` / `User-Agent` 逐字对账，并扫「代理碰过字节」的禁项。漂移不会报错——
  代理照样 200、页面照样出图，只是两边拿到的不是同一类字节。

## 4. 产物契约

| 文件 | 生产者 | 消费者 | 稳定性 |
|---|---|---|---|
| `items.jsonl` | audit | aggregate / export / evidence / proof | 可重建 |
| `catalog_snapshot.json` | audit | aggregate / export / explain | 可重建；**带 `schema`（`assay-catalog/v1`），未知版本读即报错** |
| `summary.json` | aggregate | export / data/ 快照 | **口径敏感** |
| `explanations.json` | explain | export | 需 API |
| `evidence.json` | evidence | export / proof | **哈希敏感** |
| `proofs.json` | proof | export | **哈希敏感** |
| `proofs_skipped.json` | proof | doctor / 人 | 可重生成；**全量账**，四格之和必须等于 `audited` |
| `TopProofs.lean` | proof | lean | 可重生成 |
| `proofs/<safe_id>.lean` | proof | lean（单数据集复核） | 可重生成；**合并入口仍是 `TopProofs.lean`** |
| `proofs/index.json` | proof | check-proofs 目录模式 / 人 | 可重生成 |
| `reports/<safe_id>.md` | single | 浏览器 / Pages | 可重生成 |
| `web/data.json` | export | 前端 | 可重生成；顶层 `format` 是行契约版本，前端拒收比自己新的（D108） |
| `web/manifest.json` | bundle-manifest | verify-bundle / 人 | **批次身份**：产物变一个字节它就变 |
| `index.json` | export（`--split`） | 前端列表页 | 可重生成，**字段集≈未来 API 的 DTO**；`format` 跟 `data.json` 走 |
| `shards/NN.json` | export（`--split`） | 前端详情页 | 可重生成，按需加载 |
| `crates/web/dist` | trunk | 浏览器 / Pages | 可重生成 |
| `baseline/summary.json` | drift（`--write-baseline`） | drift | **对照系，只随 PR 合并前进** |
| `docs/audit/latest.md` | drift（`--md-out`） | 周度巡检 PR 正文 | 可重生成 |
| `dist/assay-audit-<日期>.tar.gz` | pack | 交付给买方 / 评审 | **可重现：同输入字节一致**，含 `MANIFEST.sha256` |
| `dist/assay-audit-<日期>.tar.gz.asc` | pack `--sign` | 与包一起交付 | detached 签名（包外）；缺它就只有「没被改」这一层 |

**为什么要有 `--split`（2026-11-18 实测，那一批全量 24,322 条，当前批次是 24,397 条<!--headline-ok: 本段体积与条数都是 2026-11-18 那一批的实测，不是当前批次-->）：
`data.json` 只带 500 条（732 KB）；全量索引 `index.json` 是 **7.3 MB**（每行 276 字节），详情分片合计 **12 MB**。
共用一份单文件意味着首屏要拉 19 MB，分层后首屏只拉索引（gzip 后约 1.5 MB），
详情按片 500 KB 懒加载。

**证明分片为什么不取代合并入口（T022）**：`proofs/<safe_id>.lean` 让人只挑一个
数据集单独 `lean` 一遍，不必先啃 10,767 条定理的合并文件。但它不能成为唯一的交付
形式——「这批证了什么」必须有一个**单文件**能回答，否则「证了 498 个」就退化成
「目录里有 498 个文件，你自己数」。于是两条约束同时成立：

- 分片保留**全局编号** `k`（`def rows_7` 与 `theorem empty_7_0` 同在一份分片里），
  所以分片是合并入口的字节子集，定理名逐字对得上，不做任何重映射；
- 落盘之后按**磁盘字节**比较「分片定理多重集 == 合并入口定理多重集」，不等就写
  `FAIL` 并不跑 Lean——这是生成缺陷，不是数据问题，不能让它混进 `verify.txt`。

分片不进审计包：合并入口已含全部定理，分片是派生便捷件，多打一遍只会让包翻倍。
上一批遗留在 `proofs/` 的 `.lean` 会在本次生成前清掉——否则「30 份全通过」会被
读成「上一批的 500 份也还证着」。

**`check-proofs` 传目录（T023）**：传产物目录或 `proofs/` 目录，就按
`proofs/index.json` 逐片跑内核并汇总，三种情况各报各的——

- 清单版本认不得 → 直接失败（不退回旧版本读，否则新产物会被旧程序静默放行）；
- 清单里登记了、磁盘上没有 → 点名那一片（缺片不算通过）；
- 磁盘上有、清单里没登记 → 点名那个孤儿（「多证了几个数据集」比缺片更危险）。

一片都不红时才比「分片定理多重集 == `TopProofs.lean`」：缺片或内核拒绝时集合
当然对不上，再报一条「不一致」只会把真正的原因埋到第二行。

这一半的判定可以离线测（D117）：起内核那一步收在 `lean::LeanRunner`（`RealLean` 是全仓
唯一的真实现），门禁侧用假内核覆盖「一片红算不算整体红 / 没装 lean 与内核拒绝是否分开 / 合并
入口多一条」，真 lean 只留给产物侧——规则与产物分开验，才不需要每台机器都装 elan。

**公理足迹审计（D142）**：退出码 0 只说明内核认了，不说明信任基没被扩张——`native_decide`
把判定外包给编译器（足迹里多出 `Lean.ofReduceBool` / `Lean.trustCompiler`），自定义 `axiom`
是自己造的前提，两者都拿得到退出码 0。所以门禁把模块原文与逐条 `#print axioms` 一起从标准
输入喂给内核（`lean --stdin`：同一次运行既判退出码又读 stdout），每条定理的公理只能是
`propext` / `Classical.choice` / `Quot.sound`，读不到某条定理的足迹同样判红。逐条审计有上限
（`AXIOM_AUDIT_MAX_THEOREMS = 256`）：实测给合并入口的 10,767 条定理逐条追加 `#print axioms`
会让 lean 以 `Stack overflow detected. Aborting.` 退出（退出码 134，中止前只写出 9,715 行报告），
所以只审「跑内核的那一次」——单文件与每个分片（实测一份 23 条的分片 0.25 秒 → 1.7 秒）；合并
入口在目录模式里本来就不跑内核，审计靠 `shards_cover_merged` 的整行定理语句比对传递。

**「没进证明」也是一笔账（T030）**：`proofs.json` 里只有证成了的条目，于是
「N 个可证」背后那几百条为什么不可证没人说得清，最容易被读成挑着证。所以另立
`proofs_skipped.json`（不改 `proofs.json` 的裸数组契约，理由见 D68），四格之和
必须等于全量：

```text
全量 = 平台没给样例 + 被 --top 截断 + 纳入证明（= 生成定理 + 按原因跳过）
```

账不平比内核拒绝更该红——内核至少会报错，账不平只会安静地把「没交代的那几条」藏起来。
“没给样例”在进循环**之前**数：`pick_top` 先把它过滤掉了，在循环里数只会数到 0。
「空表」（解析出 0 行或 0 列）与「只有表头」分开记：线上实测前者多半是适配器与快照
对不上，后者才是平台没给记录。

**但分层解决不了历史**：每周存一份全量是 19 MB，只存索引也要 7.3 MB，一年 380 MB 进 git。
「时间序列」这件事静态托管天生装不下——它是后续引入查询后端的硬理由，
而不是「项目变大了所以要后端」这种模糊说法。

**审计包（`assay pack`）**：把一次跑批的产物压成单个 `.tar.gz`，包内自带 `VERIFY.md`
与标准 `shasum` 格式的 `MANIFEST.sha256`。买方解压后一条系统命令验完全部文件，
不需要安装本工具——这是 `SUBMISSION.md` 第一优先的落地物。

包里有两级哈希，**不要混为一谈**：

- **单文件哈希**（`MANIFEST.sha256`）：证明「这个文件没被改」。
- **组合指纹**（`MANIFEST.json` 的 `entries[].sha256` = `H(detail ‖ "\n--split--\n" ‖ preview)`）：
  证明「同一条数据的两个响应来自同一次抓取」。单文件哈希证明不了这件事——把别人家的
  两个响应拼在一起，单文件哈希照样全对。

这两级都只回答「**没被改**」，答不了「**谁给的**」——任何人都能重新打一个同样自洽的包，
哈希照样全对。所以 `pack --sign <GPG 密钥>` 会对整包做 detached 签名，产物是同目录的
`dist/assay-audit-<日期>.tar.gz.asc`；不签名时，包内 `MANIFEST.json` 的 `signature.state`
写 `unsigned`、`VERIFY.md` 里明写「本包未签发」，不让人把「哈希全绿」误当成「来源可信」。

签名在**包外**是必须的：签完再改包就破坏签名，所以签名文件不可能装进包里，包里写的
只是一份声明（`signature.sigFile` 指哪个文件、`gpg --verify` 怎么跑）。校验侧对应地
是 `verify-release.sh --package` 的第 ④ 层：同目录有 `.asc` 就验，交付前可用
`--require-signature` 把「没有签名」判成红。

包是**可重现**的：mtime/uid/gid 全固定 0，文件顺序排序，两次打包字节一致
（实测 `c6f4c23b…`）。所以包哈希本身也能当批次指纹，不入库也不会丢信息。
加了签名不影响这一点：`.asc` 是对包字节的签名，同样的包 + 同样的密钥签名结果稳定。

## 5. 不变量（改动时最容易踩坏）

1. **字段分类只有一处实现**：`scoring::classify`。任何地方复制这段逻辑都会分叉。
2. **证明对象 = 存证对象**：`proof` 必须优先读 `evidence/<id>/preview.json`。
3. **哈希算在原始字节上**：证据包用 `post_raw`，不要 `send_json` 后重新序列化。
4. **`proofs.json` 的 sha256 用 Python 兼容 JSON**（分隔符逗号+空格），否则历史哈希漂移。
5. **基准日随批次**：从本批 `run.json` 的 `capturedAt` 读，不读系统时间；同一批重跑结论相同，换批次基准日跟着换。见 D101。
6. **模型不参与取数、不参与算数**：解释层的输入只有事实字典，输出必须过 `guard::check`。
7. **前端零写入**：WASM 只 GET，不 POST；断网也要能看已加载的数据。
8. **CI 不访问政府网站**：CI 只跑单测与黄金文件（`fixtures/expected.lean`）。
9. **基线只在漂移 PR 合并时前进**：`baseline/summary.json` 代表「上次人工确认过的常态」。
   跑批被判不可信（退出码 2）时绝不写基线——脏数据一进对照系，之后所有漂移判断全废。

## 5a. 门禁全表（`just check` 64 项）

`just check` 是提交前唯一一条闸门，64 项逐项计时，判红只认退出码。下面的分组只是
阅读顺序，不是权重——任何一项红都相等地红。这张表由 `crates/gates/src/gatedoc.rs`
（`just check-gate-doc`）与 Justfile 的 `gates` 变量逐名对账（项数与名单都核），手改即红。

| 段 | 门禁 | 守什么 |
|---|---|---|
| 格式与静态 | `fmt-check` `clippy` `typos` `check-thresholds` `check-policy` `check-evidence-marker` `check-safe-id` `check-proxy-parity` `check-doc-facts` `check-decisions-selftest` `check-decisions` `check-invariants` `check-arch` `check-web-layers` `check-web-platform` `check-unsafe` `check-pr-target` `check-pr-body` | 编译期能守的规矩：口径单点、不变量登记、分层与平台边界、代理白名单与适配器逐字对齐、例外登记、PR base 与正文三段 |
| 测试与覆盖 | `test` `web-coverage` `web-budget` `check-doctest-selftest` `check-doctest` `check-rule-parity` | 单元与集成、纯函数覆盖地板、首屏体积、文档示例、规则规格对账 |
| 产物与证据 | `deny` `verify-evidence` `verify-reports` `verify-bundle` `og-check` `proofs` | 依赖许可、哈希与报告、清单缺失 / 孤儿 / 被改、分享卡、定理 |
| 计划与文档 | `gate-negative` `task-graph` `check-gate-doc` `task-graph-web` `check-links-selftest` `check-links` `check-audit-sources-selftest` `check-audit-sources` `check-style-selftest` `check-style` `check-help-docs-selftest` `check-help-docs` `clean-out-selftest` `check-readme-selftest` `check-readme` `check-cli-json-selftest` `check-cli-json` `merge-guard-selftest` `check-main-selftest` `check-terms-selftest` `check-terms` `check-claims-selftest` `check-claims` `check-headline-selftest` `check-headline` `verify-package-selftest` | 门禁自己的负向自测、两张任务图、本表与 gates 的对账、死链、政策来源凭据、写作口径、帮助与 README 不陈旧、术语、提交材料里的数字、对外文档的头条数 |
| 离线与浏览器 | `offline-selftest` `wasm-offline-selftest` `verify-ui` `verify-ui-keys` `ui-geom` `ui-theme` `ui-zoom` `ui-print` | 断网可用、41 条真实入口、纯键盘、三档几何、双主题、200% 缩放、纸面判据 |

末端七项读 `crates/web/dist`（六道浏览器门禁与 `web-budget`），没构建过会退 2 并让你
先跑 `just web`——那是「没准备好」，不是红。

**新增一道门要同时进五处，少一处就是一道不存在的门**：

1. `Justfile` 的 `gates` 清单——`just check` 的依赖只从这一行读；
2. `scripts/gate-negative.sh` 的 `GATES` 表——它给每道门造一个反例并断言会红，`--coverage` 要求 100% 登记；
3. `crates/gates/src/gatetiming.rs` 的 `BUDGETS`——缺一条显式预算，计时器自己的 `--selftest` 就红（原先在 `scripts/gate-timing.py`，见 D154）；
4. `scripts/check-local.sh`——进不了跨平台子集的写明理由（要浏览器 / 要构建好的产物）；
5. `.github/workflows/ci.yml` 的对应 job——CI 是唯一替别人发现「本地没跑」的地方。

不登记也能跑的门禁等于一次性的手命令：下一笔 PR 从主干 rebase 时，谁也不知道它该在。

## 6. 构建与部署

```bash
cargo build --release -p assay-core -p assay   # CLI
cd crates/web && trunk build --release                 # WASM → crates/web/dist
```

- GitHub Pages：`pages.yml` 在 CI 里装 trunk、构建 dist、上传 artifact、部署。
- 本地预览：`assay serve --dir crates/web/dist --port 8080`（Rust 静态服务，替代 `python -m http.server`）。
- 离线演示：`dist/` 里已含 `data.json`、`evidence/`、`TopProofs.lean`，不依赖网络。

## 7. 失败模式与处置

| 失败 | 表现 | 处置 |
|---|---|---|
| 平台接口变更 | 目录总数异常 / 详情 404 | 检查 `catalog_page` 的字段路径；快照产物不受影响 |
| 详情失败 | `detailError` 非空 | 计入失败数，继续跑，不中断整批 |
| 预览无数据 | `hasPreview == 1` 但无行 | 记 `sampleRows = 0`，分类为「无样例」 |
| Lean 未安装 | `require_lean` 报错 | 提示安装 elan；CI 单独装 |
| Lean 校验失败 | `verify.txt` 写 FAIL | 命令退出码 1，禁止发布 |
| 模型 key 缺失 | `explain` 报错 | 设置 `ASSAY_LLM_KEY`；先跑 `explain --probe` 看端点与来源 |
| 换了渠道后所有调用失败 | `--probe` 显示端点不对 / 协议不对 | 设 `ASSAY_LLM_BASE`；带 `/anthropic` 才走 messages，其余按 OpenAI 兼容 |
| 模型编数字 | 护栏 `rejected` | 重写一次；仍不合格不展示，产物里保留 `illegal` 供审计 |
| 数字漂移 | `summary.json` 与 `data/` 快照不一致 | 说明重跑了新快照；引用前确认时点 |

## 8. 扩展点

- **换平台**：`api.rs` 的 `CatalogSource` 是唯一入口，且跨边界的只有归一化数据
  （`DatasetMeta` + `Vec<Vec<String>>` 表格 + 两份原始字节）。新平台要写七个方法：
  目录分页 / 目录全量 / `meta` / `rows` / `rows_from_raw` / `detail_raw` / `preview_raw`。
  本地文件源还要显式覆盖 `source_kind()`（默认 `RemoteApi`，见 D136）——不覆盖，聚合阶段
  与开跑前守卫都会把「条目没带时间字段」说成「目录接口降级」（D137）。
  **不要在 `meta`、`rows` 之外把平台原始 JSON 递出去**——那等于让 `audit` 重新认识
  一家平台的结构，抽象就白抽了。`tests/pipeline.rs` 里的 `FixtureSource` 只返回
  字段名和行、完全不带任何平台的 JSON，它跑通就说明下游确实没耦合（D25）。
  第二个外部平台（赛事受限数据接口，2026-12-05）就是这条边界的外部检验：`hzdata_source.rs`
  把目录与详情归一化成 `CatalogRecord`，`audit` 一行没改；目录实抓 23,897 条 / 239 页，
  详情一次给 metadata + preview 样例，`rows_from_raw` 从同一串原始字节解析回表格，
  保证「体检的表格」与「存证的快照」逐字同源。它不给字段清单，声明只能取自样例表头
  （`DeclaredOrigin::SampleHeader`），schema 三项因此是重言式——报告按「样例级」口径写，
  不把它当成「字段全对」的发现（T003）。接法是 `--source hzdata:`（与其他源一样的前缀
  路由，`make_source` 是唯一认源名单的地方）。
- **喂自己的表**：`csv_source.rs` 的 `CsvSource` 是文件型源的新成员（继 `fixture_source.rs` 之后），
  同样只实现那七个方法（外加显式声明 `LocalFile`）、跨边界只出归一化数据 + 原始字节。CSV 解析只有一个私有 `parse_csv`，
  存证快照走 `raw_table` 的 `encode`/`parse`，与 `fixture`/`news` 同一份格式契约，
  `rows_from_raw(preview_raw())` 与 `rows()` 逐字节同源（不变量 15）。两种语义：`table`
  （整份 CSV = 一个数据集，表头行即 `DeclaredOrigin::SampleHeader` 的声明，schema 三条按重言式
  如实标注）与 `catalog`（每行 = 一个数据集，靠 `--csv-*` 列映射喂超期 / 停更 / 说明太短）。
  接法是 `--source csv:<path>` 及其简写 `--csv <path>`（与 `news:`/`hzdata:` 同层的前缀路由，
  `make_source` 仍是唯一认源名单的地方，不做后缀嗅探）；纯 CLI/core，不碰 `crates/web`（见 D120）。
- **加指标**：在 `Dataset` 增加字段 → `audit` 计算 → `aggregate` 统计 → `export` 透出 → 前端展示。
- **扩证明**：`prove --top N`。实测（2026-11-18，M2 Pro，D23）：
  500 条 → 4,970 定理 / 19.7 s / 421K，其中 **391 个数据集可证**——另 109 个平台只返回表头、
  没有数据行，`body.is_empty()` 直接跳过。抓 500 份证据另需 46 秒、14 MB。
  **扩证明必须同时扩证据包**，否则前 100 之外的定理会依赖现场抓取，破坏
  「证明对象 = 存证对象」。500 份 16 MB（2026-12-08 批实测），Pages 与仓库都吃得下；全量 24,397 份约 780 MB，
  那才该进对象存储（D20）。
- **接交易所门禁**：把 `threshold` 做成配置，`prove` 的输出作为准入证据。
