# AGENTS.md

数验 Assay 是纯 Rust 工作区：对公共开放数据做确定性体检，用 Lean 4 定理证明数值结论，
用原始响应 + SHA-256 存证。前端是 Leptos + WASM 静态站，没有后端。

本文件写项目-specific 的架构边界和排障规则。通用的分支、提交、文档先行、PR、生产边界等
元规则见 [docs/ENGINEERING_AGENT_GUARDAILS_ZH.md](docs/ENGINEERING_AGENT_GUARDAILS_ZH.md)。

新增或改动文件前先读：

- `docs/README.md`（文档地图：四类状态、五条阅读路径）
- `docs/START_HERE_ZH.md`（第一页：这是什么、做到哪了、还剩什么）
- 本文件
- `CLAUDE.md`
- `docs/ENGINEERING_LESSONS_ZH.md`（排障前必搜）
- 目标模块对应的文档或 `docs/ARCHITECTURE.md` 章节

相关工程文件：

- `.github/PULL_REQUEST_TEMPLATE.md`：PR 模板（含口径与凭据检查）
- `.github/CODEOWNERS`：owner 规则
- `.markdownlint-cli2.yaml` + `scripts/lint-docs.sh`：文档 lint
- `.githooks/commit-msg` + `scripts/install-git-hooks.sh`：Conventional Commits 检查
- `_typos.toml`：拼写检查豁免
- `.release-please-config.json`：发版版本号的载体清单（根 `Cargo.toml`、`ROADMAP.md`，加上
  `Cargo.lock` 里**每个 workspace 成员**一条 jsonpath）。新增 crate 要补一条，否则发版 PR
  只抬一部分版本，CI 的 `cargo check --locked` 当场红（见 `docs/bugfix/014`）。两把发版尺子
  （`scripts/check-release-pr.sh`、`scripts/version-only-diff.py`）都不再抄名单，一律从
  workspace 成员现读，见 D140
- `docs/ENGINEERING_LESSONS_ZH.md`：工程经验库
- `docs/PYTHON_PORT_PLAN_ZH.md`：Python → Rust 的移植排期（批次顺序与逐批对账方法）
- `docs/bugfix/`：回归事故记录（一条事故一份，含根因与防复发，索引在 `README.md`）

## 仓库地图

先看这张表再 `rg`。放着不看就全仓搜，会搜进 `vendor/` 里二十多个并行 checkout。

| 路径 | 是什么 | 改它的风险 |
|---|---|---|
| `crates/judge/` | 纯判定层：`scoring` / `checks` / `matrix` / `guard` / `bundle` / `raw_table` / `redact` / `policy` / `admission` + 纯 `util` | 不碰 IO，所以能编到 wasm；口径唯一实现，改动要配额对与 D 条目 |
| `crates/core/` | 取数、哈希、证据、聚合、导出；整体 re-export `judge` 的模块 | 下游路径 `assay_core::{checks, scoring, …}` 不变，但物理文件在 judge——搜代码要搜两个目录 |
| `crates/cli/` | 参数解析与编排 | 只解析与调用，业务落 core |
| `crates/api/` | 只读查询后端 | 依赖 core，反向不成立 |
| `crates/gates/` | 构建期钩子与边界门禁（从 `scripts/` 迁走的 Python） | 不依赖 core；改的是产物生成步骤，字节变了就是换结论 |
| `proxy/` | Cloudflare Workers 字节透传代理：补浏览器发不出的 `Referer` / `User-Agent` + 加 CORS | **不许碰字节**（不变量 16）；白名单与两个适配器逐字对齐（`check-proxy-parity` 守） |
| `crates/web/src/charts`、`select`、`format`、`util` 类 | 前端纯函数层 | 必须 native 可单测，不碰 DOM |
| `crates/web/src/views`、`ui`、`shell.rs` | Leptos 视图与组件 | 只读同源静态产物；实时取数只走 `proxy/`（不变量 18）；字段同步 `export.rs`/`model.rs` |
| `crates/web/style/` | 按所有权拆开的样式表 | 只用自己的文件；颜色与间距一律 token |
| `web/`、`web/evidence/`、`web/reports/`、`out-full/` | 冻结产物 | 刷新即换结论，不是「顺便跑一下」 |
| `lean/` | 定理与规则规格 | 证明坏了等于产品坏了 |
| `vendor/`、`.worktrees/` | 并行 checkout，**不是仓库内容** | 别在里面提交；`target/` 可随时删 |
| `docs/` | 决策、经验、交接、事故 | 改口径先读 `DECISIONS.md` |

## 合并纪律

- 合之前跑 `just pr-ready <PR号>`（`scripts/merge-guard.sh`）。`gh pr merge` 只看
  有没有冲突，**不看 checks**：2026-12-06 的 #281 就是这样带着红合进主干的
  （见 `docs/bugfix/001`）。
- 明知红要合，`--force "理由"`，理由写进 PR 评论；否则下一笔 PR 会替它还债。
- 主干上的红要么当时修，要么在 PR 里写明为什么允许红。「除此之外全绿」会把所有绿一起贬值。

## 被否掉的实验不留树

改写法的候选方案（尤其性能类）被否掉后，**用最后的判定在当前工作树上撤掉**，
把实测数字与否掉的理由写进 `docs/`（性能类进 `docs/PERF_BASELINE.md` 或事故记录），
不要留一半代码、也不要留一条「以后再接」的注释。

判据：`git status` 里没有和当前假设无关的改动；下一个 agent 不必猜「这段是活的还是死的」。

## 跑批与环境

- 长跑 / 全量门禁之前先看磁盘：`df -h /System/Volumes/Data`，可用低于 10G 先清。
  `target/` 一律可重建；`web/`、`web/evidence/`、`out-full/` 不可重建
  （见 `docs/bugfix/002`）。
- 合并完的 worktree 立刻 `git worktree remove`，不留闲置 checkout 和它的 `target/`。
- 判「门禁红了」之前先看错误行：`No space left on device`、`Connection refused`、
  `deny` 无输出停住，都是环境不是判据。

## 沟通

- 默认中文。
- 先验证真实状态，再更新进度或下结论；不要只信文档自述。
- 改动后同步更新相关的 README / ARCHITECTURE / DECISIONS / HANDOFF / PROGRESS。
- 不要读取、打印或提交真实凭据。

## 项目不变量

> 每条都登记在 [`invariants.toml`](invariants.toml)，`just check-invariants` 逐条核对
> 「凭据文件还在、符号还在、门禁在 `just check` 的依赖里」。没有自动门禁的条目必须写清
> 为什么自动化不了、由谁人工守，且总数不超过 `max_manual`（当前 2 条）。
> **新增不变量不登记，门禁直接红**——声明不等于约束，这条链路是唯一让它俩对齐的地方。

1. **字段分类只有一处实现**（`scoring::classify`）。复制到别处必分叉。
2. **证明对象 = 存证对象**：证的是已落盘并算过哈希的 `preview.json`，不是现场重抓的新数据。
3. **哈希只算原始字节**，走 `api::post_raw`。字节序（detail ‖ 分隔符 ‖ preview）的
   唯一定义在 `evidence.rs::EVIDENCE_SPLIT`；浏览器重算、复制命令、线上终检三份副本
   由 `check-evidence-marker` 守逐字一致，见 D57。
4. **基准日取自本批 `run.json`，不是仓库常量**：读 `capturedAt`，保证同一批重跑结论逐字相同；换批次基准日跟着换，不读系统时间，也不退回写死的常量。见 D101。
   本条只管**存证批次**。实时侧没有批次，基准日是读者点「实时核验」那一天的本地日期
   （`platform::clock::today`，全站唯一读系统日期处，判定链不读时钟），见 D128。
5. **报告、证明、证据同一选择口径**（`has_preview == 1` + `score` 降序 + 截前 N）。
   唯一实现是 `scoring::pick_top`，证据 / 报告 / 证明 / AI 解读四处调用它，
   `check-invariants` 的 `unique` 禁止再写第二遍筛选。**报告集合 == 证据集合**（500/500）；
   **证明是其中的子集**（498，`proof ⊆ evidence`）——差的 2 个样例是空行、
   凑不出可证的命题。这三个关系有实测脚本可复核；
   别把「证明少」当成漏做，也别让报告多出证据没有的行。
   `aggregate` 的全量榜单不筛不截，是另一回事。见 D16 / D23 / D59。
6. **准确性明确不评价**：没有权威源，评了就是编。
7. **样例级**：完整性来自表头 + 5 行样例，不是全量 2.26 亿行；文案不许说成全量。
8. **基线只在漂移 PR 合并时前进**：`baseline/summary.json` 是「上次人工确认过的常态」。
   跑批被判不可信（`assay drift` 退出码 2）时绝不写基线——脏数据进对照系，之后所有对比全废。
   见 `docs/DECISIONS.md` D19。
9. **榜单行只有一个来源**（`export::row` → `light_row`）：静态 `index.json`、灌库写入的
   `observation`、接口返回的 `DatasetRow` 三者必须逐字段同形。有单测跨两侧比对，
   改名或加字段会当场红。见 `docs/DECISIONS.md` D21。
10. **阈值与权重只在 `checks.rs` 出现一次**：`desc_len < 10`、空值率 `> 30%`、
    滞后 `> 90/365` 天、停更词表都在那张登记表里。`scoring` / `aggregate` /
    `export` / 前端全部引用它，别再写字面量。判定函数 `fires()` 也只有一处实现——
    同一个概念有两种算法时（历史上 `schemaMismatch` 有 1,284 和 1,256 两个数），
    错的那一处不会报错，只会安静地给出另一个答案。见 D30。
11. **历史曲线只记原始计数，不记问题分**：`history/summary.json` 里的字段是七个计数，
    权重一变分数就不可比，分数进曲线等于把两把尺子画在一张图上。缺字段的那一轮整条不记
    （补 0 会画出假的「降到 0」）。见 D31。
12. **发布产物与清单一一对应**：`web/manifest.json` 逐条登记产物（路径 + `sha256` +
    字节数），排序后算一个聚合哈希，那个哈希就是「这批产物是哪一版」的身份。
    四种情况都红：清单有磁盘没有（缺失）、磁盘有清单没有（孤儿）、两边哈希不同（被改）、
    `digest` 与 `entries` 对不上（清单被手改）。**`verify-evidence` 只查「引用 → 文件」
    一个方向**，孤儿文件只有这道门禁看得见——用错 `--out` 补报告正是往目录里多写文件。
    见 D40。
13. **文件名映射只有一处规则**：证据目录名与报告文件名的 `safe_id` 映射只有
    `util::safe_id` 一份实现；前端 `report_path` 因刻意不依赖 core 而持一份副本，
    由 `check-safe-id` 守逐字一致。规则分叉时产物照常生成、所有 verify 全绿，
    页面上的报告链接却会静默 404。见 D58。
14. **公历日期算法只有一处实现**：`util::days_from_civil` 是唯一实现，
    `civil_from_days`（页头时间戳）与 `aggregate::days_between`（滞后天数）都调它。
    这套 Hinnant 算法曾在两处逐字复刻，改一处不会编译报错，产物门禁也只看结果集合。
    `check-invariants` 的 `unique` 禁止第二份，闰年 / 世纪边界有往返测试，
    `days_between` 有迁移前 golden 值钉住行为。见 D60。
15. **CSV 解析与快照编解码各只有一处实现**：业务侧 CSV 直连（`csv_source`）的
    `parse_csv` 与存证快照的 `raw_table::encode` 各只有 `raw_table.rs` / `csv_source.rs`
    一份；`fixture` / `news` / `csv` 三个本地源都复用同一份 `raw_table` 契约，
    `rows_from_raw(preview_raw())` 必须与 `rows()` 逐字节相同（`source_contract` 守）。
    再来一份 CSV 解析器或快照编码会让「证明的对象」与「存证的对象」悄悄分叉。
16. **实时取数代理不碰字节**：`proxy/src/index.js` 只做字节透传——不解析、不重序列化、
    不缓存、不解码路径。浏览器现场算哈希的对象正是它转过来的那串字节，代理碰过一次，
    实时算的哈希就没有意义。禁项（`JSON.parse` / `JSON.stringify` / `.json()` /
    `.text()` / `decodeURIComponent` / `caches.`）由 `check-proxy-parity` 扫，注释里
    的出现不算；它同时核代理与两个适配器的根地址 / `Referer` / `User-Agent` / 路径
    白名单逐字一致。见 D123。
17. **门禁与构建期步骤用 Rust，迁移必须逐字节对账**：`scripts/` 与 `crates/web/Trunk.toml` 里的
    Python 正逐步搬进 `crates/gates`（已搬：sw 构建指纹、CSS 拼接、`check-web-layers` 与
    `check-web-platform` 两道前端边界扫描、`check-architecture` 架构边界、`check-proxy-parity`
    代理白名单对账、`decisions-index` 决策索引与 `check-gate-doc` 门禁全表、`check-terms`
    对外术语、`check-links` 死链与锚点、`check-claims` 提交材料的数字、`check-style` 中文写作、
    `check-headline` 对外文档的头条数、`check-doc-facts` 文档里写死的三类易变事实、
    `check-help-docs` 帮助与文档一致性、`check-pr-body` PR 正文三段、
    `check-audit-sources` 政策来源凭据、`check-rule-parity` 规则规格对账、`dup-check` 提交前判重、
    `ui-geom` 的判定半边、`probe-wiring` 接线探针、`task-graph` 与 `task-graph-web` 两张任务图自检，
    见 D129 与其后续
    D130 / D131 / D132 / D133 / D134 / D135 / D139 / D144 / D145 / D146 / D147 / D148 / D149 / D150 /
    D151 / D152 / D153 / D154 / D155；拼接本身的动机见 D119）。
    批次顺序与每批的对账动作在 `docs/PYTHON_PORT_PLAN_ZH.md`——接下一批前先读它，
    不要自己重新排一遍优先级。
    每搬一步，先跑主干旧实现留基线，再比**字节与判据文本**：产物字节相同才算「只换语言」，
    日志文案相同才算「没换对外契约」——`gate-negative.sh`、`web-budget.sh`、`assay-gates check-headline`
    判的都是 grep 字符串。没对账就动，「换语言」和「换行为」会混成一次提交，红的时候不知道改哪半。
    **对账必须造一棵有命中的树**：`check-web-layers` / `check-web-platform` / `check-architecture`
    三道在真实树上都是零命中，「两边都绿」对两个都写错的实现同样成立——只有注入样本后再比
    完整报告（行号、规则分组序、建议文案）才看得出分叉。
    但**造了变异树也不等于有牙**：D134 那边真实树 + 19 棵变异树 + 自测，对一个「取最早边界」
    的错实现全部放过。收口前拿一个故意写错的实现跑一遍自己的对账，红不了就是表格没用。
    判据落在**字符属性**上时还多一条：样本字符必须落在两侧判据的**差集**里。差集往往是单向的
    （D135：std 的 `is_alphanumeric()` 比基准多认 14,343 个码点，一个都不少），随机挑几个中文
    字符两侧照判一样，删掉整层判据也全绿——得专门塞一条「只有错的那侧会认」的码点进样本。
    架构那道不引 `toml` crate：读 `Cargo.toml` 走 `crates/gates/src/toml_min.rs`，它只支持所需子集，
    读到没实现的写法一律退 2。扩展它要同时补单测——解析漏一种写法，方向检查只会少几条边，不会报错。
    代理那道同理不引 `regex`：白名单是 JS 正则字面量，匹配器是 `crates/gates/src/proxy.rs` 里
    那个手写小子集，类外的写法（分组、反向引用、字符类里的缩写…）一律退 2 不静默当「不匹配」。
    **D12「仓库内不再有 Python 运行时依赖」目前只对 `just web` 与已搬的这几道门禁成立**：
    余量**不在这里抄数**（抄一份就多一份会过期的账）：条数与行数以
    `docs/PYTHON_PORT_PLAN_ZH.md` 开头那四条命令的当场输出为准。因此对外文案只许写「`just web` 不再需要 python3」，
    不许写「仓库已无 Python 依赖」。
18. **上游平台只由存证侧与代理访问**：`data.zjzwfw.gov.cn` 与 `hzdata.coze.site` 只许出现在
    `crates/core`（存证侧取数）与 `proxy/`（实时取数代理）；`crates/web` 与 `.github/workflows`
    里一个都不许有，由 `check-arch` 的规则 5 扫（`.rs` 剥行注释后扫字符串，其余后缀扫原文）。
    前端直连的后果不是「多一次请求」：浏览器发不出 `Referer`，取到的是另一类响应，现场算的
    哈希就不再是代理转过来的那串字节（不变量 16 的前提）；CI 直连则让门禁结果取决于对方服务
    当天好不好，「同一提交重跑结论相同」没了。两处今天零命中，约束力全在负向自测的三组场景上。
    见 D143。

## 分层边界

> 由 `just check-arch` 机器核对（`crates/gates/src/arch.rs`）。
> 它能证明的是「边界没被越过」，不能证明「分层设计得好」。

- 纯判定模块（`matrix` / `scoring` / `guard` / `util` / `checks` / `bundle`）不 import 文件、
  进程、网络、环境变量与标准 IO——同样输入必须给同样答案。`lean` 不在这份清单里：它要起
  `lean` 子进程，那是它的职责；除此之外它也不读盘。
- `crates/judge` 不依赖任何内部 crate；`core` / `web` 依赖它，反向不成立。它存在的理由是
  浏览器：实时模式下页面要现场跑完整条判定链，而 `core` 带着 `ureq`（阻塞式 HTTP）与
  `std::thread`（`parallel_fill`），两者都编不到 `wasm32-unknown-unknown`。
  `core/src/util.rs` 只剩 `now_iso8601`（`SystemTime::now()` 在 wasm 上 panic）与
  `parallel_fill`（wasm 没线程），其余纯函数全在 `judge::util` 并 re-export 回来。
- IO 通过 `CatalogSource` trait 与显式路径参数注入，CI 用 `tests/pipeline.rs` 的假平台。
- `crates/cli/src/main.rs` 只解析参数、编排调用；业务逻辑落在 core。
- `crates/web` 只读同源静态产物（GET）；实时模式要向上游取数时只走 `proxy/` 代理
  （浙江平台三个端点是 POST，且要带浏览器发不出的 `Referer`），请求体原样发出、不重排。
  源码里不许出现上游域名（不变量 18）。新增前端字段时同步 `export.rs` 与 `model.rs`。
- `crates/api` 依赖 core，反向不成立。它对外**只读**；唯一的写路径是 `ingest` CLI，
  不监听端口——写库只需要一个人，查询才需要服务。
- `crates/gates` 谁都不依赖（用 workspace 已有的 `sha2`，外加 `unicode-general-category`——
  死链门禁算 GitHub slug 要按 Unicode 码点类别判保留集，std 没有这个谓词，见 D135）。
  它是构建期工具，要看口径就读产物（`summary.json` / `data.json`），不许 import `core` 里的常量——
  一旦能 import，「口径只有一处实现」就会被第二个消费方稀释。

## 常用验证

```bash
just check            # fmt + clippy（整个 workspace，`--all-targets --all-features`）+ 全量单测（judge/core/cli/api/web/gates 六个 crate）+ 证据/报告门禁 + 证明门禁 + 不变量对齐 + 架构边界 + 文档头条数 + 末尾八道前端门禁（体积预算 / 走查 / 纯键盘 / 几何 / 主题 / 缩放 / 打印，读 crates/web/dist，先 just web）
just check-main       # 合入后核验：main 顶端那个提交有没有跑完且结论 success 的 ci push run（要 gh + 网络，不进 just check）
just check-invariants # 只跑不变量对齐（AGENTS.md ↔ invariants.toml ↔ just check 的依赖）
just check-arch       # 只跑架构边界（crate 依赖方向 / 纯判定模块无 IO / 前端不依赖 core / 前端与 CI 不直连上游）
just check-headline    # 对外文档的头条数与工程规模必须等于当前产物实测；真源当场算，脚本里不写死真值（与 check-claims 的分工见 Justfile 注释）
just check-rule-parity # 规则规格（lean/FiresSpec.lean）与 checks::fires_core 逐组合对账（640 组输入 × 10 条规则 + 18 条阈值边界）；`--selftest` 走同一配方转发，CI 跑两种参数
just bundle           # 重算 web/manifest.json（导出与报告之后跑，跟产物一起提交）
just verify-bundle    # 产物清单门禁：缺失 / 孤儿 / 被改 / 清单被手改
just clippy-wasm      # 前端也在门禁内
just coverage         # 两组数（逻辑主体 / 含 api）与各自地板，实测值以命令输出为准，别抄进文档
just mutants          # 变异测试：往源码里塞错，考测试集抓不抓得住（约 11 分钟）
just lint-docs
just smoke            # 联网，200 条，产物进 out-smoke/

# 前端门禁单跑（`just check` 里也有，单独跑用于定位；都要先 just web）
just web && just verify-ui   # 41 条真实入口逐条点
just verify-ui-keys          # 纯键盘：Tab / Shift+Tab / Enter / Esc，每步断言 activeElement
just ui-geom                 # 布局几何：八视图 × 三档断点，与各档基线比
just ui-zoom                 # 文字 200% 下不重叠、不溢出、不硬截
just ui-theme                # 双主题矩阵：对比度 / 主题真生效 / 深色里没有浅色硬编码
just ui-print                # 打印产出：五条纸面判据（要 poppler）
just web-budget              # 首屏体积：wasm / css / data.json 的 gzip 传输体积；另断言 CSS 产物只有一份（构建期拼接静默跳过时体积看不出来，见 D119）
```

`just check` 不包含 `just mutants`：它比其余门禁慢两个数量级，塞进去只会让人绕过整条闸门。
CI 里它是独立 job（必须跑）。本地改了判定逻辑或补了测试后手动跑一次，
`just mutants-report` 可以复用上次结果只重新判定。

规则有两层证明，别混为一谈：`TopProofs.lean` 证「这批数据满足阈值」，规则是前提；
`lean/FiresSpec.lean` 是规则「应该是什么」的独立描述，`just check-rule-parity` 让它在
640 组输入 × 10 条规则上与 `checks::fires_core` 逐条对账（6,400 条结论）。主表的
`overdue` / `empty_rate_high` 是薄壳算好的 Bool，阈值写反时两侧会一起对上——
所以另有一张阈值边界表（`Parity.lean` 的 `-- lag --` 段）：6 个真实阈值
（逾期 7 / 10 / 45 / 400，滞后 90 / 365）× 恰好等于 / 多一天 / 少一天 = 18 条，
钉住 `checks::exceeds_days` 的唯一比较点。`empty_rate` 的 `0.3` 不进表（f64 在
Lean 侧没有可判定的离散语义），那份边界由 `checks.rs` 单测钉住。
规格侧刻意复制了阈值字面量——规格若引用实现的常量，就退化成「实现和自己相等」。

`verify-evidence` 查「`data.json` 记的哈希 == 证据文件」，`verify-reports` 查
「**报告里印的**哈希 == 证据文件」——后者防的是「用错 `--out` 补报告」：
跨批次生成时每份报告看着都完整，读者逐份核对却全部失败。

改动统计口径时额外跑 `docs/HANDOFF.md` 第 7 节的对齐检查。

## 平台与环境的已知坑

- **代理**：crates.io / GitHub 需 `HTTPS_PROXY=http://127.0.0.1:7890`。
  **`cargo deny check` 无代理时是静默挂死**：实测 75 秒 0 字节输出（直连丢包，TCP 一直等），
  带代理 3.3 秒过。`just check` 停在这里时屏幕上看不出任何差别——预算只警告、不杀进程，
  没有超时能把它打断。判据：停在 `deny` 且 CPU 空闲、无输出 → 先怀疑网络，不是 `deny.toml`。
- **CI 必须置空 `RUSTFLAGS`**：`.cargo/config.toml` 有 `-C target-cpu=native`，
  异代 runner 上产物会 SIGILL。见 `docs/ENGINEERING_LESSONS_ZH.md` 与 ci.yml 顶部注释。
- **trunk 必须保留 `public_url = "./"`**：GitHub Pages 在 `/assay/` 子路径，绝对路径会 404 白屏。
- **`strip = true` 不能开**：wasm-bindgen 读不到 `target_features` 段。
- **IDE 的后台格式化会污染 rebase / checkout 之后的工作树**：实测 `_typos.toml` 与
  `invariants.toml` 的 TOML 数组缩进被悄悄从 2 空格改成 4 空格，而 `taplo fmt --check` 认 2 空格。
  `fmt-check` 在 `gates` 里排得很前，它跑的时候文件还是干净的——改动是跑完之后才出现的，所以
  「全绿」与「工作树脏」可以同时成立。rebase 或大合并之后先看 `git status`，与本次改动无关的
  `.toml` 一律 `git checkout HEAD --` 撤掉再提交。
- **平台脏数据**：存在 `2025-07-30 09:70:21` 这类非法时间戳，校验时分秒后跳过。
- **平台分页**：只认 `current`/`size`；`page` 被静默忽略并返回第一页。
- **接口 id** 含 `+ / =`，逐字符编码；落盘文件名走 `util::safe_id`。
- **发版窗口不能夹改 workflow 的提交**：GitHub REST 文档在 *Create a release* 与 *Update a
  release* 两节写了同一条规则：target 提交相对**默认分支**改了 `.github/workflows/` 下的文件，
  令牌就必须被授权改 workflow，而 `GITHUB_TOKEN` 拿不到该授权——命中就退 403
  `Resource not accessible by integration`。不是 `permissions:` 写错（日志里 `Contents: write`
  是真的），**加 `workflows: write` 也无效**（文档明说这个 token 无法被授权）。所以合发版 PR 后
  **立刻**同步 main、确认 draft、点火；已经夹进了改 workflow 的提交就按
  `docs/RELEASE_CHECKLIST.md` 2.2 走（人工建 draft，红在 `update-a-release` 时
  `gh release edit --target <默认分支 tip>` + `gh run rerun --failed`），见 D141 与 `docs/bugfix/015`。

完整清单见 `docs/ENGINEERING_LESSONS_ZH.md`。

## 被刻意关掉的东西

关掉不等于不存在：每一条都要写清重开条件，否则下一个 agent 会把「没跑」当「不用跑」。

| 关掉的 | 为什么 | 什么时候重开 |
|---|---|---|
| `just mutants` 不进 `just check` | 比其余门禁慢两个数量级，塞进闸门只会让人整条绕过 | 永远不进；CI 里是独立必跑 job，本地改了判定逻辑或补测试后手动跑一次 |
| 产品不刷新冻结产物（不跑 `just all`） | 时点冻结，重跑等于换结论 | 任务明确要求换时点时；跑完要同步 README 与 `check-doc-facts` |
| 要浏览器又只验「截图里看得见的东西」的门禁不进 `just check`（`ui-shots` 390px 溢出、`a11y` axe 扫描、`verify-offline` 断网壳）；走查 / 键盘 / 几何 / 缩放 / 主题 / 打印 / 首屏体积这七类已经在里面——它们判的是「入口点得通」「焦点走得到」「盒模型没被顺手改小」「纸面不出控件」，改错时能被本地拦住 | 这三道要么只出图像、要么要装站点：判据在截图与已部署产物上，本地重复跑收益低 | CI 的 wasm job 全跑；改布局或配色后本地手动补 `ui-shots` 与 `a11y` |
| 平台脏行（非法时间戳等）跳过而不修数据 | 数据是别人的，改了就不可复核 | 平台自己修好；我方只跟着改校验的空洞条件 |
