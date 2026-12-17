# 008 · 前端任务图 100/100 全 done，但九个模块在页面上没有产出

## 现象

盘点 `crates/web` 时想回答一个问题：任务图标上「已完成 100」是不是真的。
`python3 scripts/web-task-graph.py --check` 报的是「100 项，波次深度 11」，全绿；
核心图 `scripts/task-graph.py --check` 也报「完成 100 / 待办 0」。

实测有九个标 done 的模块在页面上没有产出。判据分两层：先看限定路径引用，
再去构建产物 `crates/web/dist` 的 wasm 字节里搜它的 CSS 类名与文案：

| 任务 | 模块 | 行数 | accept 要不要页面可见 | 产物证据 |
|---|---|---|---|---|
| W034 虚拟滚动 | `ui/virtual_list.rs` | 1071 | 要（DOM 行节点上限、焦点不丢） | `VirtualList` 零外部引用 |
| W042 样例表渲染器 | `ui/preview_table.rs` | 829 | 要（空单元格占位符可见） | `pt-*` 15 个类名全 0 命中 |
| W050 规则页阈值并排 | `views/checks.rs` | 508 | 要（阈值与命中数同屏） | `checks_table` 零引用 |
| W057 部门×问题热力矩阵 | `charts/heatmap.rs` | 733 | 要（单元格有可见数字、对比度 ≥ 4.5） | `heatmap` 在 wasm 里 0 命中 |
| W058 问题构成瀑布图 | `charts/waterfall.rs` | 653 | 要（正负台阶方向不同） | `waterfall` 0 命中 |
| W059 空值率×滞后散点图 | `charts/scatter.rs` | 943 | 要（500 点渲染、点可键盘聚焦） | `scatter` 0 命中 |
| W060 每图配等价表格 | `charts/a11y.rs` | 897 | 要（图有等价表格） | 六个 `*_table` 零引用 |
| W061 图表提示框 | `ui/tooltip.rs` | 532 | 要（悬停/长按出提示） | `tip-*` 6 个类名全 0 命中 |
| W070 章节滚动导航 | `ui/scrollspy.rs` | 149 | 要（高亮与锚点同步） | `scrollspy` 0 命中，`ui/` 外零引用 |

九项合计 **6315 行**。它们都在文件末尾用一组 `const _: fn() = || { let _ = X; }`
把符号点名一次，让 clippy 的 `dead_code` 不报警——
**编译干净、门禁全绿、页面上没有这些东西**。

反面对比，三类看起来像但**不是**假 done：

- **W054 环形图 / W055 柱状 / W056 直方 / W053 历史折线**：`charts/donut.rs` 的
  `Donut` 组件确实零调用，但 `views/dashboard.rs:76` 走的是 `charts::donut_arc(...)`
  加手写 `<svg class="donut">`，功能在页面上（wasm 里 `donut` 4 命中、`spark` 6 命中）。
  换实现不是没做完。
- **W052 刻度与坐标轴基础**：accept 是「单测：nice ticks 在 0、负值、极大值下不重叠」
  三句全是函数行为，不要求渲染。它是基础设施任务，不能按页面判。
- **typography / elevation / palette / tokens 等 CSS 守卫模块**：零 Rust 引用是设计意图，
  它们的验收在样式表里。

## 影响面

- 失真的范围是**内部进度认知**，没漏到对外口径：实测 `README.md`、`docs/SUBMISSION.md`、
  `docs/PITCH*.md` 里都没有引用过「前端 100 项完成」这个数——`START_HERE_ZH.md:13` 那行
  「完成 100 / 100」是**后端任务图**（T001–T100）的计数，第 16 行紧接着写明
  「前端另有 100 项任务图（W001–W100）」但不给它的完成数。受影响的只有
  `docs/WEB_TASK_GRAPH_100.md` 自己的汇总（100 → 91）与「W0xx 已收完」这个前提。
- 讽刺的是同一个文件第 83 行已经写了规矩：**「已完成」不是验收，是宣称**。
  规矩在文档里，但没有任何一道门禁去对一次「宣称与页面上有没有这个东西」。
- 真实的产品缺口比数字重要：W060 说「每张图都有等价表格」，而 `charts/a11y.rs` 的
  六个表格构造函数零调用方——页面上图有、等价表格没有。这条对外文档没说，
  但它是 `a11y` 这类扫描型门禁的结构性盲区：它们扫的是渲染出来的 DOM，
  没渲染的东西不在扫描域里，永远绿。
- 未发出去的坏东西：无。这些模块本来就没上线，用户看到的一直是旧行为。
- 但有一个真实代价被低估了：**首屏 CSS 里有 14,442 B（gzip）在为渲染不出来的东西买单**。
  （它的性质不是「该清的垃圾」，而是「已写完两层、缺中间一层的设计投入」，见下文
  「判错的第三处」；这句只讲当下体积，不构成删它的理由。）
  产物 `crates/web/dist/style/` 实测，这些样式表的类名在 wasm 里一个都不存在：

  | 样式表 | 原始 | gzip | 归属 |
  |---|---|---|---|
  | `charts/heatmap.css` | 6,710 | 2,802 | W057 |
  | `charts/scatter.css` | 6,371 | 2,571 | W059 |
  | `components/preview-table.css` | 5,529 | 2,502 | W042 |
  | `charts/waterfall.css` | 3,962 | 1,880 | W058 |
  | `charts/a11y.css` | 3,526 | 1,769 | W060 |
  | `components/tooltip.css` | 2,688 | 1,566 | W061 |
  | `components/scrollspy.css` | 1,222 | 748 | W070 |
  | `charts/axis.css` | 1,095 | 604 | W052（保持 done，算「实现换了一半」） |
  | 合计 | 31,103 | **14,442** | |

  它们全部被 `style/main.css:49-58` 逐条 `@import`，且确实进了产物：
  `crates/web/dist/style/charts/` 下实测到 a11y / axis / bars / donut / heatmap / histogram /
  line / palette / scatter / waterfall 十张 CSS。占当前 css 产物 91,109 B 的 **15.9%**、
  css 预算 114,688 B 的 **12.6%**。

## 根因

**验收条款写得出来，但没有任何命令去执行它。**逐条读这九项的 `accept`：

- W034：「1000 行时 DOM 行节点不超过可见数加缓冲（单测断言上限）；键盘焦点跨窗口滚动不丢」
- W042：「空单元格渲染为可见占位符；整列为空时列头带标记」
- W057：「每个单元格有可见数字与可读名称；色阶在明暗两主题下对比度均不低于 4.5」
- W059：「500 个点渲染不卡顿；重叠点用透明度表达密度而非抖动；点可键盘聚焦并读出两个坐标」
- W070：「当前章节高亮与 URL 锚点同步；点击平滑滚动且尊重减弱动效」
- W050 / W058 / W060 / W061 同形

注意它们**都**写了页面可见的要求，比「组件已实现」强得多。但没有一条落成了可执行的命令：
括号里写了「单测」的那半句能跑，「得渲染出来才看得见」的那半句哪道门禁都不查——
`verify-ui` 的入口清单里没这些类名（实测 grep `heatmap` / `waterfall` / `scatter` 在三道
浏览器门禁脚本里零命中），`a11y` / `ui-theme` 扫的是渲染出的 DOM。
所以一项任务可以在组件零调用方的状态下「满足」全部验收、标 done、过所有门禁。

链条上第二环：`const _: fn()` 这套假引用块把这个洞封死了。它本来就是为了让
`dead_code` 闭嘴而写的，于是「没有人调它」这条唯一的机器可见信号也被抹掉了。
登记门禁 `scripts/unsafe-allow-registry.txt` 抓的是 `allow(dead_code)`，
而这里用的是编译期引用，不在它的视野内。

第三环是**注释自述不可信**。三个模块的文件头写着「接线（W039）之前没有运行时调用方」，
顺着这句话能推出「W039 是接线任务」——但 W039 的标题是「详情页信息架构重排」，
验收里没有接线条款，它的 `deps` 反倒包含 W041 / W042。注释描述的是一个没兑现的计划。

## 修复

`tasks/web_task_graph.json` 里九项 `status: done → doing`，分两步：提交 `512a6ecb` 先改
W034 / W042 / W050 / W060 / W061 五项，本次用产物判据补 W057 / W058 / W059 / W070 四项。
`scripts/web-task-graph.py --sync` 重写 `docs/WEB_TASK_GRAPH_100.md` 的生成块
（已完成 100 → 91，待办 0 → 9）。不改验收条款、不删代码、不动 `const _` 引用块，
也不从 `main.css` 里摘掉那八张样式表。摘 CSS 看着能立刻省 14.4 KB，但它是渲染层的
设计规格（见「判错的第三处」）——摘掉后接回来要连类名契约一起重写，省下的字节是
拿返工换的。这几件事都是后续的功能决策，不是这次的止血。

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

那一轮净结果是五项 doing，但成员换掉一个。判据从「读注释」换成「实测符号」才对得上；
本轮再往前一步，从「实测符号」换成「实测产物」，才把「页面上有没有这个图」分开。
但产物判据到不了「该补的是哪一层」——那要靠第三层，见下。

### 判错的第三处：把「缺渲染层」读成「缺接线」

九项定性完之后我给出一条建议：「那三项的组件已经写好了，缺的只是一根线」。
**这句是错的**，而且错得会误导排期。逐个模块数三个渲染层信号
（`#[component]` / `impl IntoView` / `view!`）后，九项分成两类：

| 类 | 任务 | 模块 | 三个计数 |
|---|---|---|---|
| **A 有渲染层，只差调用** | W034 | `ui/virtual_list.rs` | 2 / 2 / 4 |
| | W042 | `ui/preview_table.rs` | 1 / 2 / 11 |
| | W050 | `views/checks.rs` | 1 / 1 / 8 |
| | W061 | `ui/tooltip.rs` | 2 / 4 / 14 |
| **B 根本没有渲染层** | W057 | `charts/heatmap.rs` | **0 / 0 / 0** |
| | W058 | `charts/waterfall.rs` | 0 / 0 / 0 |
| | W059 | `charts/scatter.rs` | 0 / 0 / 0 |
| | W060 | `charts/a11y.rs` | 0 / 0 / 0 |
| | W070 | `ui/scrollspy.rs` | 0 / 0 / 0 |

B 类只有按 CSS 规格写好的数据与几何函数：`heatmap.rs` 是 `tone()` → `Tone` →
`Tone::class()`，`scatter.rs` 是 `density_class()`，`waterfall.rs` 是 `build()` /
`layout()`，`scrollspy.rs` 是 `should_show()` / `active_index()` / `href()`。
它们与样式表是一对一的设计契约，实测逐字对得上：

```rust
// charts/heatmap.rs:121  Tone::class()
Self::Missing => "heatmap__cell--missing",
Self::L1      => "heatmap__cell--l1",      // heatmap.css 里 .heatmap__cell--l1 … --l5 全在

// charts/scatter.rs:211  density_class()
0 | 1  => "chart-scatter__pt--d1",
4..=7  => "chart-scatter__pt--d3",         // scatter.css 25 个类名，含 __pt--no-lag / __swatch / __rail / __slot
```

所以那八张「死样式表」不是遗留垃圾，**是渲染层的规格说明书**：数据层与样式层已按
同一份规格各写完一半，缺的是中间的 `view!`。摘掉 CSS 等于把已投入的一半设计扔掉，
接回来时不但要写渲染，还要重新设计一遍类名契约。

这条也顺带推翻了我同期另一句建议——「按『被否掉的实验不留树』撤掉 `scatter.rs` /
`heatmap.rs` / `waterfall.rs` 那批」：这三个模块正是本轮刚判为「必须接上」的
W059 / W057 / W058 的实现本体，撤掉等于把刚转 doing 的三项变成从零重写。
真正可以按「不留树」处置的，只有功能已经由手写实现上线、且 accept 已满足的那批
（W054 `Donut`、W055 `BarRow`、W056 `Bin`、W053 `line.rs`）——而且它们同样没有
`view!`，废弃的是数据模型 struct 而非渲染层，撤之前得先确认 `charts/mod.rs` 的
几何函数没在引用它们。

**这一列不能自己完成判断。**实测第二轨 18 个模块全是 `0/0/0`，而其中大部分本来
就不该有渲染层：CSS 守卫（`tokens` / `typography` / `layout` / `motion` /
`elevation` / `palette` / `fonts` 靠 `@font-face` 与 CSS 变量生效）、工具层
（`select::highlight` / `state::router`），以及图在页上但视图改用手写的真 done
（`charts/donut` / `bars` / `axis` / `scale`）。分开「设计如此」与「缺活」靠的还是
accept 要不要页面可见，不是计数。这一列的价值只有一处：把「要先写一整层 `view!`」
从「接一根线」里拆出来，别让排期按错的量级拍。

## 防复发

想过做成自动门禁：**标 done 的任务，其 `files` 里的 `.rs` 模块必须有外部生产引用**。
写了探测工具（当时是 `scripts/probe-wiring.py`，现迁进 `crates/gates/src/probewiring.rs`，
`just probe-wiring` 调用；不在 `just check` 的依赖里，只出报告，见 D153），
试跑四轮才把判据收敛，中间每轮都有一种假象：

| 判据版本 | 报出数 | 错在哪 |
|---|---|---|
| 裸标识符匹配 pub 项 | 41 | `data` / `scope` / `fallback` 是常见词，`charts/a11y.rs` 的 `pub fn data` 在 172 个文件里「命中」 |
| pub 项全部零引用才算死 | 0 | 上一轮已把五项改成 doing，`done` 过滤把它们全跳过了 |
| 限定路径 + 排除注释 | 10 | `ui/typography` / `elevation` / `palette` / `scrollspy` 是 **CSS 守卫模块**，验收是「样式表里有这个类名」，本来就不该有 Rust 调用方 |
| 限定路径 + 要求有 `#[component]` | 4 | 前置条件太窄，漏掉 W060（返回 `Table` 数据模型的普通函数）与 W050（刻意避开宏）；且排除 `pub use` 会漏掉 `state/router` 这种经 `shell.rs` 中转的活模块 |

**没有接进 `just check`**，因为最后这版仍不能机器区分「CSS 守卫（零引用是设计意图）」
和「组件未接线（零引用是缺陷）」。要接就得配一份带理由的豁免表随代码演进维护，
而豁免表一腐烂，门禁就把真漏网的那项一起放过去。`check-web-layers.py`（已搬进
`crates/gates/src/layers.rs`）的注释里写着这条判据：**误报会训练人忽略门禁，比漏报更坏**。

所以这条由人工守，时机和动作写清楚：

- **谁**：把任何 W0xx 从 doing 改成 done 的人。
- **什么时候**：改 status 之前。
- **做什么**：`just probe-wiring`，看自己这项有没有出现在报告里；
  出现了就去视图目录 `rg` 一眼组件名，确认真的渲染出来了再标 done。
- **判据的正确形态**：查**限定路径**（`views::detail_schema`、`charts::a11y`）而不是组件名，
  并且要区分同名——`ui/copy.rs` 里也有一个叫 `detail_schema` 的文案模块，
  `use crate::ui::copy::{..., detail_schema}` 不是 `views::detail_schema` 的接线证据。

真正的结构性修法（未做，需要功能决策）：给这九项的验收各补一条
「在 <某个视图> 里渲染，`verify-ui` 扫得到 <某个类名>」。有了这条，
接线就进了走查门禁的视野，不需要新工具。

## 证据

- 提交：`512a6ecb`（五项回 doing）与本次修正提交，分支 `chore/wiring-truth`，
  基线 `origin/refactor/raw-table` @ `8d40deb8`。
- 实测数字见上表；`checks_table` 外部引用 0、`PreviewTable` / `VirtualList` / `Tooltip`
  只出现在各自文件的定义行 + `const _` 块 + 单测里。
- 假引用块位置：`ui/virtual_list.rs:510`、`ui/preview_table.rs:488`、`charts/a11y.rs:866`、
  `ui/tooltip.rs:326`。
- 未验证：这九项接上线之后首屏 wasm 会长多少。当前 711,488 B / 预算 786,432 B（90%），
  余量 73 KB；实测确认 **LTO 只剪得动 Rust 代码**（`a11y.rs` 生产区 15 条中文文案在
  wasm 里 0 命中，阳性对照 `copy.rs` 57 条命中 41 条），所以未接线的 wasm 代价确实接近零；
  但 CSS 不走 LTO，死样式表是逐字进产物的，那部分代价已经在付了（见上面影响面表）。

### 第二层判据：产物字节搜索，以及它为什么必需

第一轮只看了符号引用，得到的是 `Donut`（W054）、`Waterfall`（W058）、`Scatter`（W059）、
`BarRow`（W055）、`Bin`（W056）这批零引用组件类——它们全部属于 `charts/`，形式上完全
一样，要么一起改要么一起不改。但一起改会再造一批 W041 那样的误判。

区分它们靠的是产物，不是源码。去 `crates/web/dist` 的 wasm（5,753,445 B，已构建）
里搜各模块的 CSS 类名：

```
chart-        0     ← 前缀都不存在，排除「动态拼接」这种假象
donut         4     ← W054 的环形图在页面上，只是手写
spark         6     ← W053 的历史趋势在页面上
kpi          35     ← 阳性对照
heatmap / waterfall / scatter / matrix / scrollspy → 均 0
```

于是同一批零引用拆成两类，判据从「组件有没有被调」变成「**accept 要不要页面可见**」：

- W054 / W055 / W056 / W053：组件没被调，但图在页面上（走 `charts::donut_arc` 等
  几何函数 + 手写 SVG）。功能完成，换实现不算假 done。
- W057 / W058 / W059 / W070：accept 写的是「单元格有可见数字」、「500 个点渲染不卡顿」、
  「点可键盘聚焦」、「当前章节高亮与 URL 锚点同步」——这些在没有 DOM 的前提下根本无法
  被满足。产物里 0 痕迹，即验收从未真实执行过。这四项转 doing。
- W052：accept 三句全是单测条款（「nice ticks 在 0、负值、极大值下标签不重叠」），
  `why` 写的是「先抽成纯函数，图才有共同语言」。它是基础设施任务，保持 done；
  但 `charts/axis.css` 随之白挂在产物里，归入上面那张 CSS 表。

这一步的意义：**单靠源码引用判不了「功能在不在」**，因为本项目大量图表是手写 SVG +
共享几何函数，组件名与页面上的图本来就不是一对一。产物字节是两者唯一的交汇点。
把这条加进人工清单：标 done 前除了 `rg` 组件名，还要去 dist 的 wasm 里搜一个
**该模块独有的类名或文案**，并且同时找一个已上线的模块做阳性对照（否则 0 命中
可能只是产物没构建）。工具：`just probe-wiring --artifact --dist <主工作树>/crates/web/dist`。

第二层也有它自己的假象，本轮不拿它改任何 status：`base/fonts.css`（W014）报「整表无
DOM 产出」，但字体类样式的生效路径是 `@font-face` 与 CSS 变量，本来就不靠类名被引用。
它跟 token 类模块（W008–W012、W062）一样：两层判据都不适用，因为它们的验收在样式表本身。
反过来 `tokens/motion.css` 报「类名都在」，刚好推翻了第一层对它的零引用判定——
这一层当反例用比当结论用划算。
