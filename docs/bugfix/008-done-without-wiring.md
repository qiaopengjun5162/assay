# 008 · 前端任务图 100/100 全 done，但五个模块在页面上没有调用方

## 现象

盘点 `crates/web` 时想回答一个问题：任务图标上「已完成 100」是不是真的。
`python3 scripts/web-task-graph.py --check` 报的是「100 项，波次深度 11」，全绿；
核心图 `scripts/task-graph.py --check` 也报「完成 100 / 待办 0」。

但按符号实测，有五个模块的**全部**入口在 `crates/web/src` 的生产区里零调用方：

| 任务 | 模块 | 行数 | 零引用的入口 |
|---|---|---|---|
| W034 虚拟滚动 | `ui/virtual_list.rs` | 1071 | `VirtualList` / `Metrics` / `clamp_window` / `row_at` |
| W042 样例表渲染器 | `ui/preview_table.rs` | 829 | `PreviewTable` / `Sample::build` |
| W050 规则页阈值并排 | `views/checks.rs` | 508 | `checks_table` |
| W060 每图配等价表格 | `charts/a11y.rs` | 897 | `bar_table` / `histogram_table` / `matrix_table` / `waterfall_table` / `scatter_table` / `line_table` |
| W061 图表提示框 | `ui/tooltip.rs` | 532 | `Tooltip` / `TooltipLayer` |

合计 3837 行。它们都在文件末尾用一组 `const _: fn() = || { let _ = X; }` 把符号点名一次，
让 clippy 的 `dead_code` 不报警——**编译干净、门禁全绿、页面上没有这些东西**。

## 影响面

- 失真的范围是**内部进度认知**，没漏到对外口径：实测 `README.md`、`docs/SUBMISSION.md`、
  `docs/PITCH*.md` 里都没有引用过「前端 100 项完成」这个数——`START_HERE_ZH.md:13` 那行
  「完成 100 / 100」是**后端任务图**（T001–T100）的计数，第 16 行紧接着写明
  「前端另有 100 项任务图（W001–W100）」但不给它的完成数。受影响的只有
  `docs/WEB_TASK_GRAPH_100.md` 自己的汇总（100 → 95）与「W0xx 已收完」这个前提。
- 讽刺的是同一个文件第 83 行已经写了规矩：**「已完成」不是验收，是宣称**。
  规矩在文档里，但没有任何一道门禁去对一次「宣称与页面上有没有这个东西」。
- 真实的产品缺口比数字重要：W060 说「每张图都有等价表格」，而 `charts/a11y.rs` 的
  六个表格构造函数零调用方——页面上图有、等价表格没有。这条对外文档没说，
  但它是 `a11y` 这类扫描型门禁的结构性盲区：它们扫的是渲染出来的 DOM，
  没渲染的东西不在扫描域里，永远绿。
- 未发出去的坏东西：无。这些模块本来就没上线，用户看到的一直是旧行为。

## 根因

**验收条款里没有「接线」这一项。**逐条读这五项的 `acceptance`：

- W034：「1000 行时 DOM 行节点不超过可见数加缓冲（单测断言上限）；键盘焦点跨窗口滚动不丢」
- W041：「缺失列与多余列各用独立标记；声明列数为 0 时渲染说明而不是空表」
- W042 / W050 / W060 / W061 同形

写的全是**组件内部**的行为断言，没有一条是「它在某个视图里被渲染」。
所以一项任务可以在组件零调用方的状态下满足全部验收、标 done、过所有门禁。

链条上第二环：`const _: fn()` 这套假引用块把这个洞封死了。它本来就是为了让
`dead_code` 闭嘴而写的，于是「没有人调它」这条唯一的机器可见信号也被抹掉了。
登记门禁 `scripts/unsafe-allow-registry.txt` 抓的是 `allow(dead_code)`，
而这里用的是编译期引用，不在它的视野内。

第三环是**注释自述不可信**。三个模块的文件头写着「接线（W039）之前没有运行时调用方」，
顺着这句话能推出「W039 是接线任务」——但 W039 的标题是「详情页信息架构重排」，
验收里没有接线条款，它的 `deps` 反倒包含 W041 / W042。注释描述的是一个没兑现的计划。

## 修复

`tasks/web_task_graph.json` 里这五项 `status: done → doing`，`scripts/web-task-graph.py --sync`
重写 `docs/WEB_TASK_GRAPH_100.md` 的生成块（已完成 100 → 95，待办 0 → 5）。
不改验收条款、不删代码、不动 `const _` 引用块——那三件事是后续的功能决策，不是这次的止血。

### 核对过程中自己判错的一项

第一轮把范围报成四项，第二轮加到五项（补了 W041 `views/detail_schema.rs`），
**而 W041 是错的**：依据是文件头那句「接线（W039 重排详情页时把现在的散文块换成
`<SchemaCompare />`）之前没有运行时调用方」。实测它已经接上了——

```
crates/web/src/views/detail.rs:17   use crate::views::detail_schema::SchemaCompare;
crates/web/src/views/detail.rs:355  <SchemaCompare row=r.clone() />
```

同时补进来了真正漏掉的 W050。W050 第一轮扫描漏掉的原因很具体：它的入口
`checks_table` **刻意不写 `#[component]`**（同文件 190 行注释：宏生成的 props 结构体会被
`dead_code` 点名，而 `const _` 引用救不了它），所以「按有没有 `#[component]` 找组件」
这一步直接跳过了它。

净结果仍是五项 doing，但成员换掉一个。判据从「读注释」换成「实测符号」才对得上。

## 防复发

想过做成自动门禁：**标 done 的任务，其 `files` 里的 `.rs` 模块必须有外部生产引用**。
写了探测脚本 `scripts/probe-wiring.py`（不在 `just check` 的依赖里，只出报告），
试跑四轮才把判据收敛，中间每轮都有一种假象：

| 判据版本 | 报出数 | 错在哪 |
|---|---|---|
| 裸标识符匹配 pub 项 | 41 | `data` / `scope` / `fallback` 是常见词，`charts/a11y.rs` 的 `pub fn data` 在 172 个文件里「命中」 |
| pub 项全部零引用才算死 | 0 | 上一轮已把五项改成 doing，`done` 过滤把它们全跳过了 |
| 限定路径 + 排除注释 | 10 | `ui/typography` / `elevation` / `palette` / `scrollspy` 是 **CSS 守卫模块**，验收是「样式表里有这个类名」，本来就不该有 Rust 调用方 |
| 限定路径 + 要求有 `#[component]` | 4 | 前置条件太窄，漏掉 W060（返回 `Table` 数据模型的普通函数）与 W050（刻意避开宏）；且排除 `pub use` 会漏掉 `state/router` 这种经 `shell.rs` 中转的活模块 |

**没有接进 `just check`**，因为最后这版仍不能机器区分「CSS 守卫（零引用是设计意图）」
和「组件未接线（零引用是缺陷）」。要接就得配一份带理由的豁免表随代码演进维护，
而豁免表一腐烂，门禁就把真漏网的那项一起放过去。`check-web-layers.py` 的注释里写着这条判据：
**误报会训练人忽略门禁，比漏报更坏**。

所以这条由人工守，时机和动作写清楚：

- **谁**：把任何 W0xx 从 doing 改成 done 的人。
- **什么时候**：改 status 之前。
- **做什么**：`python3 scripts/probe-wiring.py`，看自己这项有没有出现在报告里；
  出现了就去视图目录 `rg` 一眼组件名，确认真的渲染出来了再标 done。
- **判据的正确形态**：查**限定路径**（`views::detail_schema`、`charts::a11y`）而不是组件名，
  并且要区分同名——`ui/copy.rs` 里也有一个叫 `detail_schema` 的文案模块，
  `use crate::ui::copy::{..., detail_schema}` 不是 `views::detail_schema` 的接线证据。

真正的结构性修法（未做，需要功能决策）：给这五项的验收各补一条
「在 <某个视图> 里渲染，`verify-ui` 扫得到 <某个类名>」。有了这条，
接线就进了走查门禁的视野，不需要新工具。

## 证据

- 提交：`512a6ecb`（五项回 doing）与本次修正提交，分支 `chore/wiring-truth`，
  基线 `origin/refactor/raw-table` @ `8d40deb8`。
- 实测数字见上表；`checks_table` 外部引用 0、`PreviewTable` / `VirtualList` / `Tooltip`
  只出现在各自文件的定义行 + `const _` 块 + 单测里。
- 假引用块位置：`ui/virtual_list.rs:510`、`ui/preview_table.rs:488`、`charts/a11y.rs:866`、
  `ui/tooltip.rs:326`。
- 未验证：这五项接上线之后首屏 wasm 会长多少。当前 711,488 B / 预算 786,432 B（90%），
  余量 73 KB；实测确认 LTO 已把这些死代码剪掉（`a11y.rs` 生产区 15 条中文文案在
  `crates/web/dist` 的 wasm 里 0 命中，阳性对照 `copy.rs` 57 条命中 41 条），
  所以**未接线状态不占体积**，接线后才会计入。

### 顺带带出的线索（本轮**未核实**，因此没动 status）

用同一把尺子量 `crates/web/src/charts/` 的入口类型，又出来一批零外部引用的组件类：
`Donut`（W054）、`Waterfall`（W058）、`Scatter`（W059）、`BarRow`（W055）、
`Bin`（W056），以及 `line.rs` 里的 `Cursor` / `Anchor` / `Run`。

具体到一个例子：环形图在页面上是有的，但 `views/dashboard.rs:76` 走的是
`charts::donut_arc(...)`（`charts/mod.rs` 里的函数）加上手写的 `<svg class="donut">`，
而 `charts/donut.rs` 的 `Donut` 组件没被调用。这看起来就是 AGENTS.md
「被否掉的实验不留树」那条：候选实现被手写版取代了，但代码还挂在树里、任务还标着 done。

**没按这个改 status**，因为上一轮刚在 W041 上栽过：拿部分证据改状态会造新的误判。
要定这几项，得先逐个确认图表到底是「模块整体没接」还是「接了但走了 `mod.rs` 的
统一入口」——后者在页面上有图，只是不用那个组件名。这一步留给后续，判据工具已经在了：
`python3 scripts/probe-wiring.py --only W054,W058,W059`。
