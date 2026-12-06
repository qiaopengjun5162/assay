# 前端 100 项任务图

一句话：**这份清单不是排期表，是一张能被机器判死的依赖图。**

每项自带可执行验收，同一波次里的任务互不依赖、且不碰同一个文件——
这是「可以同时派给多个 Agent」的硬条件，不是一句口号。

它自己也会红：`python3 scripts/web-task-graph.py --check` 会校验 ID、依赖、环、
同波文件冲突、验收长度、冻结产物，以及这份文档里的生成块是否过期。

## 为什么不沿用 `docs/TASK_GRAPH_100.md`

那份图管的是「事实、证明、产物」这条主线，已经全部完成。前端展示是另一条线：
它的问题不是缺功能，而是**没有分层、没有组件库、没有设计令牌**，
于是每加一个视图就多一份重复的样式、多一处只能靠人眼判断的排布。

所以这张图的第一波不是画界面，是拆文件——**不先把文件所有权分开，一百个任务改的是同一批文件**。

## 现状：一套自洽但已经到顶的界面

`crates/web` 现在是一套完整的 Leptos 客户端渲染应用，7 个视图、手写 hash 路由、
纯 Rust 的图表几何，外加三道真浏览器门禁（移动端溢出、无障碍扫描、真人走查路径）。
它的问题不在有没有，而在形状：

| 改造前的问题 | 后果 |
|---|---|
| `style.css` 一个文件 661 行（W001 已拆成 `style/` 下 64 个层文件） | 任何两个任务同时改样式必撞车 |
| 视图、组件、格式化平铺在同一层（W002 已建出 `ui/ charts/ platform/ select/ state/ format/ domain/ views/` 骨架） | 依赖方向只能靠自觉，改一处要通读一遍 |
| 阈值、文案、格式都散在视图里 | 同一个数在页面上有两种写法，且没有测试会红 |
| 只有浅色主题、系统字体、手写 hover | 看起来像「一个内部工具页」，不像产品 |
| 图表是几何函数直接拼 SVG | 没有轴、没有提示框、没有等价数据表 |

## 视觉方向：不做仪表盘模板

目标不是「再换一套皮」，而是让人一屏之内明白三件事：**结论是什么、证据在哪、我能不能自己验**。
参考的是三类已经证明过自己的东西，只借方法，不抄外观：

- **编辑式数据叙事**（The Pudding、NYT Upshot）：一句大字号结论，一行小字号口径，证据往下排。
  现在的页面把结论和脚注写成同一个字号，读者不知道先读哪。
- **开发者工具的密度**（Linear、Vercel 控制台）：紧凑表格、键盘优先、状态用点而不用整行变色。
  这是唯一能在一屏里放下 40 行数据的排版方式。
- **终端级数据密度**（Bloomberg、Observable）：一张图带轴、带区间、悬停即读数。
  不是「画个好看的图」，是「这张图能当证据用」。

落到规则上是六条，后面每个任务都能对回其中一条：

1. **每屏一个主张**：先结论，再证据，最后解读。顺序就是信息架构。
2. **数字是主角**：等宽数字、单位小一号、小数点对齐。不是把所有数字加粗。
3. **强调色只给「不一致」**：其余用灰阶。整页只有一种红时，红才有意义。
4. **动效只解释因果**：120 到 240 毫秒，且必须能被 `prefers-reduced-motion` 一次关掉。
5. **密度可调，不做卡片瀑布**：同一批数据在紧凑和舒适两档下都成立。
6. **离线可跑**：字体、图标、图表全部内置，不引任何外链资源。

深色模式不是附加题。一个要投影到会场大屏、又要深夜改数据的工具，
只有一套浅色皮肤等于只服务一半场景。

## Rust 化边界：前端只做调用

「把逻辑都迁到 Rust」听起来像口号，落地只有一条可检验的定义：

> **除了 `platform/` 一个目录，没有任何文件出现 `web_sys::`。**

这条规则的价值不在于洁癖，而在于它把「哪些代码需要浏览器」变成一个可 grep 的事实。
有了它，格式化、检索、排序、图表几何、路由解析都能在 native 上跑测试，
不需要起浏览器，也不需要等 wasm 编译。

具体分三层：

- **纯函数层**（`format`、`select`、`charts`、`domain`）：不碰 Leptos、不碰 `web_sys`。
  这一层是唯一能便宜地测到 90% 覆盖率的部分，所以它是覆盖率门禁的对象。
- **组件层**（`ui`、`views`）：只依赖 Leptos 与纯函数层，读写信号，不直接操作 DOM。
- **平台层**（`platform`）：唯一允许 `web_sys` 的地方。剪贴板、本地存储、文件读取、
  下载、键盘、媒体查询、请求、Service Worker 全部在这里收口，对外只暴露窄接口。

CSS 不可能全部搬进 Rust——浏览器最终要读的是样式表。所以 CSS 的边界这样切：
**颜色、字号、间距、动效、层级这五类令牌以 Rust 为准**（由 `ui/tokens.rs` 生成 CSS 变量，
两侧不一致时测试当场红），**布局与绘制留给 CSS**。这样「同一个红」只有一个定义。

## 怎么用这份图

- 只碰自己 `files` 里列的文件。越界就是并行协作里唯一的真冲突源。
- 依赖只写真实的先后关系；波次由脚本算出，不手写、不调整。
- 验收是命令或断言。「已完成」不是验收，是宣称。
- 同一波的任务可以同时派给不同 Agent，因为文件已校验两两不相交。
- 波次靠后的任务不是更难的，而是**依赖更深的**：第 7 到 11 波基本是一条串行链。

这张图故意**不进 `just check`**：它校验的是计划，不是代码。
把它塞进每次提交的门禁，只会让人学会绕过整条闸门。

<!-- WEBTASKGRAPH:BEGIN 由 scripts/web-task-graph.py 生成，别手改这一段 -->

### 进度

| 指标 | 值 |
|---|---|
| 任务总数 | 100 |
| 已完成 | 72 |
| 待办 | 28 |
| 波次深度 | 11 |
| 规模分布 | 小 48 / 中 41 / 大 11 |

### 波次总览

同一波里的任务互不依赖、文件互不相交，可以同时派给不同 Agent。

| 波次 | 任务数 | 任务 |
|---|---|---|
| 1 | 2 | W001 W002 |
| 2 | 18 | W003 W004 W006 W007 W008 W015 W019 W022 W026 W028 W031 W041 W042 W052 W074 W082 W084 W086 |
| 3 | 35 | W005 W009 W010 W011 W012 W017 W018 W029 W030 W032 W033 W034 W036 W037 W040 W043 W045 W047 W050 W053 W054 W055 W056 W057 W058 W059 W061 W062 W070 W075 W076 W077 W083 W085 W093 |
| 4 | 22 | W013 W014 W016 W020 W021 W024 W025 W035 W038 W039 W044 W046 W049 W060 W064 W067 W068 W069 W073 W079 W080 W088 |
| 5 | 13 | W023 W027 W048 W065 W066 W072 W078 W087 W089 W090 W091 W095 W096 |
| 6 | 4 | W051 W071 W094 W097 |
| 7 | 1 | W063 |
| 8 | 2 | W081 W092 |
| 9 | 1 | W098 |
| 10 | 1 | W099 |
| 11 | 1 | W100 |

### 第 1 波

| ID | 任务 | 规模 | 碰哪些文件 | 验收 |
|---|---|---|---|---|
| W001 | 样式表拆成 64 个所有权文件 | 大 | `crates/web/style.css` 等 66 个 | just web 成功；crates/web/style/main.css 只含 @import 与注释；crates/web/style.css 已删除；just ui-shots 七视图无横向溢出 |
| W002 | Rust 模块骨架一次建全 | 大 | `crates/web/src/main.rs` 等 98 个 | cargo check -p assay-web --target wasm32-unknown-unknown 退出 0；find crates/web/src -name '*.rs' \| wc -l 不少于 95；每个新文件第一行是文档注释 |

### 第 2 波

| ID | 任务 | 规模 | 碰哪些文件 | 验收 |
|---|---|---|---|---|
| W003 | 三个视图搬进 views 目录 | 中 | `crates/web/src/views/board.rs` 等 10 个 | cargo test -p assay-web 全绿；git diff -M 显示三份文件相似度均高于 90%；crates/web/src/board.rs 等三个旧路径不存在 |
| W004 | 纯函数离开 shell.rs | 中 | `crates/web/src/shell.rs` 等 3 个 | cargo test -p assay-web 全绿；shell.rs 里 fn decode / fn urlencoding / fn merge_query / fn fmt_num 各 0 处命中（只留 pub(crate) use 转发）；fmt_num 的千分位、999→1,000 边界、零各有单测；shell.rs 由 1,158 行降到 950 以内（400 行的目标随组件搬迁转给 W026 / W035 / W081） |
| W006 | 布局几何快照门禁 | 中 | `scripts/ui-geom.sh` 等 3 个 | bash scripts/ui-geom.sh --selftest 退出 0；把 .wrap 的 max-width 改小后 bash scripts/ui-geom.sh 退出 1 |
| W007 | 前端分层门禁 | 中 | `scripts/check-web-layers.py`、`Justfile` | python3 scripts/check-web-layers.py --selftest 退出 0；just check-web-layers 在当前代码上退出 0；在 views 里加一行 use leptos 后的越界用例判红 |
| W008 | 色彩令牌单一来源 | 中 | `crates/web/src/ui/tokens.rs`、`crates/web/style/tokens/color.css` | cargo test -p assay-web tokens 全绿；手改 color.css 里一个十六进制后同一测试红；令牌数不少于 24 个 |
| W015 | 内联 SVG 图标系统 | 中 | `crates/web/src/ui/icon.rs`、`crates/web/style/components/icon.css` | 每个图标返回带 aria-hidden 的 svg；单测断言图标不少于 12 个且 path 无重复；图标默认继承 currentColor |
| W019 | 面包屑与标题层级 | 小 | `crates/web/src/ui/breadcrumb.rs`、`crates/web/style/components/breadcrumb.css` | 面包屑最后一级是当前页且不带链接；每级用 ol/li 结构；单测断言从路由反推的面包屑层级 |
| W022 | 通用深链接锚点 | 小 | `crates/web/src/state/anchors.rs` | 单测：任意白名单 section 名与 URL 往返一致；非法名回退页首且不 panic；锚点滚动尊重 reduced-motion |
| W026 | 数据表组件与分页器合一 | 大 | `crates/web/src/ui/table.rs` 等 3 个 | 表头粘性且带 aria-sort；列定义到单元格数量的映射有单测；分页器成为表格的一部分，pager.rs 不再被视图直接引用 |
| W028 | 纯 Rust 搜索索引 | 中 | `crates/web/src/select/index.rs` | 单测：中文二元组与英文前缀都能命中；500 行建索引耗时在上限内；空查询返回空结果而非全量 |
| W031 | 分面筛选 | 大 | `crates/web/src/select/facets.rs`、`crates/web/style/components/facets.css` | 单测：同维度多选为或、跨维度为与、计数随其他维度联动；计数为 0 的选项仍显示但禁用；筛选结果数与榜单总数各自可断言 |
| W041 | 声明字段与实际列对照 | 中 | `crates/web/src/views/detail_schema.rs`、`crates/web/style/views/schema.css` | 缺失列与多余列各用独立标记；声明列数为 0 时渲染说明而不是空表；单测覆盖三列以上的对齐 |
| W042 | 样例表渲染器 | 中 | `crates/web/src/ui/preview_table.rs`、`crates/web/style/components/preview-table.css` | 空单元格渲染为可见占位符；整列为空时列头带标记；单测覆盖全空列与单行样例 |
| W052 | 刻度与坐标轴基础 | 中 | `crates/web/src/charts/scale.rs` 等 3 个 | 单测：nice ticks 在 0、负值、极大值下标签不重叠；对数刻度拒绝 0 与负值；轴标签数量有上限 |
| W074 | 文案字典 | 中 | `crates/web/src/ui/i18n.rs` | 单测：所有键的中文文案非空且无前后空格；缺键返回键名而非 panic；重复值可被列出 |
| W082 | 上传校验定位到字段 | 小 | `crates/web/src/domain/validate.rs` | 错误信息包含字段路径（单测）；缺字段、错类型、空数组各有专用文案；不合法输入不改变当前数据 |
| W084 | 阈值口径保持单点 | 小 | `crates/web/src/constants.rs` | bash scripts/check-thresholds.sh 退出 0；constants.rs 仍是前端唯一阈值出处；新增阈值有注释指向 core 对应常量 |
| W086 | release 构建体积优化 | 小 | `Cargo.toml`、`crates/web/Trunk.toml` | `cargo clean --target wasm32-unknown-unknown` 后 `just web` 成功，wasm gzip 由 461,822 B 降到 353,461 B（实测，降幅两成以上）；release 档的 opt-level / 基准线不受影响（命令行仍是 3）；Trunk.toml 没有开启 strip；public_url 仍为 `./`，CI 的「资产必须是相对路径」仍绿 |

### 第 3 波

| ID | 任务 | 规模 | 碰哪些文件 | 验收 |
|---|---|---|---|---|
| W005 | web_sys 只许出现在 platform 层 | 大 | `crates/web/src/platform/dom.rs` 等 8 个 | grep -rn 'web_sys::' crates/web/src --include=*.rs \| grep -v 'src/platform/' 为空；cargo test -p assay-web 全绿；上传与恢复展板两条路径仍可用 |
| W009 | 排版尺度与中文行高 | 小 | `crates/web/src/ui/typography.rs`、`crates/web/style/tokens/type.css` | 单测断言字号与行高阶梯单调递增；grep -rn 'font-size:' crates/web/style 里没有裸数值（除令牌文件）；标题启用 text-wrap: balance |
| W010 | 间距与栅格 | 小 | `crates/web/src/ui/layout.rs`、`crates/web/style/tokens/space.css` | 间距值全部是 4 的倍数（单测遍历令牌断言）；grep -rn 'padding: [0-9]' crates/web/style 返回空 |
| W011 | 动效令牌与减弱动效 | 小 | `crates/web/src/ui/motion.rs`、`crates/web/style/tokens/motion.css` | motion.css 含 prefers-reduced-motion 分支并把所有时长令牌归零；单测断言三档时长严格递增 |
| W012 | 层级与阴影 | 小 | `crates/web/src/ui/elevation.rs`、`crates/web/style/tokens/elevation.css` | 四级阴影按高度单调递增（单测断言模糊半径与位移）；深色模式不出现纯黑阴影；grep 令牌文件不含裸 rgba |
| W017 | 顶栏与当前路由高亮 | 小 | `crates/web/src/ui/topbar.rs`、`crates/web/style/layout/topbar.css` | 当前路由的链接带 aria-current=page（单测断言映射）；顶栏在滚动时保持可见；just ui-shots 无横向溢出 |
| W018 | 页脚：口径、时间与复现命令 | 小 | `crates/web/src/ui/footer.rs`、`crates/web/style/layout/footer.css` | 页脚含生成时间、数据来源、一条可复制的校验命令；时间不是硬编码字符串而是取 data.json 字段；单测断言三段文案常量 |
| W029 | 相关性排序 | 小 | `crates/web/src/select/rank.rs` | 单测：名称命中排在部门命中之前，部门命中排在说明之前；同分保持原始顺序；空关键词时顺序等于默认排序 |
| W030 | 命中高亮 | 小 | `crates/web/src/select/highlight.rs`、`crates/web/style/components/mark.css` | 单测：多段命中合并、区间不重叠、空查询零段；返回结构而非拼好的 HTML 字符串；高亮不超过三段 |
| W032 | 筛选状态编码进 URL | 中 | `crates/web/src/state/url.rs` | 单测：筛选、排序、分页三项往返一致；未知键被忽略而不是报错；超长值截断并保留可解析性 |
| W033 | 分段排序控件 | 小 | `crates/web/src/ui/segmented.rs` 等 4 个 | 左右方向键切换且 aria-pressed 与状态一致；单测覆盖 NaN 与缺失值排末位；旧 sort.rs 的测试全部迁移并通过；sort.rs 只剩 pub(crate) use crate::select::sort::*; 一处转发（视图侧 crate::sort:: 不改也能编，删转发留给 W036） |
| W034 | 虚拟滚动 | 大 | `crates/web/src/ui/virtual_list.rs` 等 3 个 | 1000 行时 DOM 行节点不超过可见数加缓冲（单测断言上限）；键盘焦点跨窗口滚动不丢；滚动帧率在本地基准内 |
| W036 | 零结果空状态 | 小 | `crates/web/src/ui/empty.rs` 等 4 个 | 零结果时出现清除筛选入口，点击后 URL 同步清空；单测断言空状态三段文案来自常量；有数据时不渲染空状态节点；顺带把视图里的 crate::sort:: 改成 crate::select::sort::，删掉 sort.rs 转发与 main.rs 的 mod sort |
| W037 | KPI 条组件化 | 中 | `crates/web/src/ui/kpi.rs` 等 3 个 | 六个 KPI 复用同一组件；数值走格式化模块而非就地拼接（单测断言调用）；KPI 条在窄容器下自动折行不溢出；views/dashboard.rs 里不再就地拼百分比（grep '{:.1}%' 为 0），数值与标签一律走 format::num 与 ui::kpi |
| W040 | 结论卡只下两种判断 | 小 | `crates/web/src/ui/verdict.rs`、`crates/web/style/components/verdict.css` | 结论只出现「符合声明」与「不符合声明」两种；单测断言不存在评价性措辞常量；结论卡带一条可点的证据链接 |
| W043 | 证据时间线 | 中 | `crates/web/src/ui/timeline.rs` 等 4 个 | 时间线按时间排序（单测）；哈希可一键复制；每个节点键盘可达且有可读名称 |
| W045 | 证明页排版 | 中 | `crates/web/src/views/proof.rs`、`crates/web/style/views/proof.css` | 代码块可复制且有行号；定理名高亮且可深链接；just check-rule-parity 仍绿 |
| W047 | AI 解读区块的边界标注 | 小 | `crates/web/src/views/detail_explain.rs`、`crates/web/style/views/explain.css` | 标注文案来自常量且有单测；解读缺失时显示「本条没有解读」；解读文本不参与任何计数 |
| W050 | 规则页：阈值与命中数并排 | 中 | `crates/web/src/views/checks.rs`、`crates/web/style/views/checks.css` | 阈值全部来自 constants.rs（grep 视图文件里的字面量 0.3 为空）；?hl= 高亮仍可用；每条规则有可点的命中列表入口 |
| W053 | 历史折线图重构 | 大 | `crates/web/src/charts/line.rs` 等 3 个 | 单点与空数据不崩；鼠标与键盘都能读到点值；逐点值与原始计数逐个对得上；spark.rs 删除后无残留引用 |
| W054 | 问题构成环形图 | 中 | `crates/web/src/charts/donut.rs`、`crates/web/style/charts/donut.css` | 单测：切片和为一圈无缝隙、零总量渲染空环；图例点击可切换切片；扇区有可读名称 |
| W055 | 部门横向条形图 | 小 | `crates/web/src/charts/bars.rs`、`crates/web/style/charts/bars.css` | 条长与数值成比例（单测断言比例）；标签右对齐到同一条基线；超过十二条时显示截断说明 |
| W056 | 空值率分布直方图 | 中 | `crates/web/src/charts/histogram.rs` | 缺失值单独成桶且不计入分母（单测）；桶边界左闭右开；桶数随样本量调整但有上限 |
| W057 | 部门与问题类型热力矩阵 | 中 | `crates/web/src/charts/heatmap.rs`、`crates/web/style/charts/heatmap.css` | 每个单元格有可见数字与可读名称；色阶在明暗两主题下对比度均不低于 4.5；空单元格与零值可区分 |
| W058 | 问题构成瀑布图 | 中 | `crates/web/src/charts/waterfall.rs`、`crates/web/style/charts/waterfall.css` | 台阶累计值与终止值一致（单测）；负向台阶与正向台阶用不同方向；每级有可读标签 |
| W059 | 空值率与滞后散点图 | 中 | `crates/web/src/charts/scatter.rs`、`crates/web/style/charts/scatter.css` | 500 个点渲染不卡顿；重叠点用透明度表达密度而非抖动；点可键盘聚焦并读出两个坐标 |
| W061 | 图表提示框 | 中 | `crates/web/src/ui/tooltip.rs` 等 3 个 | Escape 与焦点移出都能关闭；定位被钳制在容器内（单测）；触摸长按可读值 |
| W062 | 色盲安全色板 | 小 | `crates/web/src/ui/palette.rs`、`crates/web/style/charts/palette.css` | 单测用固定模拟矩阵断言六个序列色两两可区分；深色模式有独立色板；颜色不是唯一编码（同时有形状或标签） |
| W070 | 章节滚动导航 | 小 | `crates/web/src/ui/scrollspy.rs`、`crates/web/style/components/scrollspy.css` | 当前章节高亮与 URL 锚点同步；点击平滑滚动且尊重减弱动效；章节少于三段时不显示导航 |
| W075 | 视图里的中文字面量清零 | 中 | `crates/web/src/ui/copy.rs` | views 目录里匹配中文字符串字面量为 0（注释与文档注释除外）；快照测试引用 copy.rs 的常量；cargo test 全绿 |
| W076 | 数字与日期格式化收口 | 小 | `crates/web/src/format/num.rs`、`crates/web/src/format/date.rs` | format::num 新增 pct 与 pct_or_dash（分母 0 与 NaN 印「—」，不印成 0），format::date 提供批次日期与相对天数、不带时区偏移；单测覆盖千分位、999→1,000 边界、零、超大数、分母 0、缺失日期；本任务只动 format/，视图侧换调用随 W037（首页）与 W039（详情） |
| W077 | 文本截断按字素簇 | 小 | `crates/web/src/format/text.rs` | 单测：组合字符与 emoji 不被切断；全角字符计两列宽；截断后长度不超过列宽上限 |
| W083 | 纯函数目录覆盖率门禁 | 小 | `scripts/web-coverage.sh` | bash scripts/web-coverage.sh 输出三个目录行覆盖率均不低于 90%；低于地板时退出 1；--selftest 证明地板真会红 |
| W085 | 首屏体积预算 | 小 | `scripts/web-budget.sh` | 脚本对 wasm、css、data.json 的 gzip 体积各设上限并在超限时退出 1；--selftest 用假数字证明会红；输出实测值便于更新预算 |
| W093 | 断网仍可打开 | 中 | `crates/web/src/platform/sw.rs` 等 4 个 | 断网后刷新仍能打开榜单与详情；缓存版本随构建号变化；bash scripts/offline-rehearsal.sh 退出 0 |

### 第 4 波

| ID | 任务 | 规模 | 碰哪些文件 | 验收 |
|---|---|---|---|---|
| W013 | 深色模式与三态切换 | 中 | `crates/web/src/ui/theme.rs` 等 4 个 | 单测覆盖 auto 到 light 到 dark 到 auto 的循环与非法值回退；无 localStorage 时默认 auto；切换后 data-theme 与 aria-pressed 同步 |
| W014 | 字体回退链与零外链 | 小 | `crates/web/src/platform/fonts.rs`、`crates/web/style/base/fonts.css` | grep -rn 'fonts.googleapis\\|fonts.gstatic' crates/web 返回空；字体就绪后加 fonts-ready 类（类名常量唯一，有单测）；首屏不因字体未就绪而隐藏文字 |
| W016 | 应用骨架组件化 | 中 | `crates/web/src/ui/navigation.rs` 等 3 个 | app.rs 行数少于 220；页面顶层是 header、nav、main、footer 四个 landmark；cargo test -p assay-web route 全绿 |
| W020 | 阅读节奏与行宽 | 小 | `crates/web/style/layout/rhythm.css` | 正文栏宽落在 66 到 78 个字符之间；段落与区块的垂直节奏只用间距令牌；grep -c '!important' 为 0 |
| W021 | 容器查询替代视口断点 | 小 | `crates/web/style/layout/responsive.css` | 响应式改用容器查询，grep -c '@media (max-width' 为 0；just ui-shots 在 390 宽无横向溢出；三档容器宽度各有断言 |
| W024 | 骨架屏贴合真实布局 | 小 | `crates/web/src/ui/skeleton.rs`、`crates/web/style/components/skeleton.css` | 骨架的列数与真实表格列数一致（单测比对常量）；减弱动效下无闪烁动画；加载前后容器高度差小于 8 像素 |
| W025 | 错误面板与可读的失败 | 小 | `crates/web/src/ui/error_panel.rs`、`crates/web/style/views/error.css` | 面板带 role=alert 与一个可执行的下一步动作；错误分四类且文案常量唯一（单测）；不改动已有数据信号 |
| W035 | 榜单行：三个数字对齐 | 中 | `crates/web/src/ui/dataset_row.rs`、`crates/web/style/views/board-row.css` | 三个数值列使用等宽数字并右对齐；行内状态只用色块加点，不靠整行变色；just ui-shots 无横向溢出 |
| W038 | 导出当前筛选为 CSV 与 JSON | 中 | `crates/web/src/domain/export_csv.rs`、`crates/web/src/platform/download.rs` | 单测：字段含逗号、引号、换行时转义正确；文件名含批次日期；导出条数等于当前筛选后条数 |
| W039 | 详情页信息架构重排 | 大 | `crates/web/src/views/detail.rs`、`crates/web/style/views/detail.css` | 首屏可见结论与证据入口；区块顺序固定且用章节锚点标注；cargo test -p assay-web detail 全绿；detail.rs 里不再出现就地百分比拼接（grep '{:.1}%' 为 0），改调 format::num |
| W044 | 浏览器重算失败的定位 | 中 | `crates/web/src/verify.rs` 等 3 个 | 失败信息包含步骤名与文件名；四个既有文案常量仍被视图引用（现有快照测试绿）；复制命令走 platform 层 |
| W046 | 证明与数据互跳 | 小 | `crates/web/src/views/proof_links.rs`、`crates/web/style/views/proof-links.css` | 每条定理可跳到对应数据集行；没有可证命题时显示既定说明而非空白；单测断言链接 id 与行 id 一致 |
| W049 | 部门索引页 | 小 | `crates/web/src/views/depts.rs`、`crates/web/style/views/depts.css` | 部门卡可键盘进入；排序与首页口径一致（停更数降序）；空部门不渲染卡片但有说明 |
| W060 | 每张图都有等价表格 | 中 | `crates/web/src/charts/a11y.rs`、`crates/web/style/charts/a11y.css` | 每张图都关联一份可读表格（视觉隐藏但可聚焦）；just a11y 七视图 0 violations；表格数值与图形同源 |
| W064 | 快捷键系统 | 中 | `crates/web/src/platform/keys.rs` 等 3 个 | 问号打开帮助面板；输入框聚焦时不触发单键快捷键；单测覆盖修饰键归一化与冲突检测 |
| W067 | 模态对话框 | 中 | `crates/web/src/ui/modal.rs`、`crates/web/style/components/modal.css` | 焦点陷阱与初始焦点正确；Escape 关闭并归还焦点；优先使用原生 dialog 元素 |
| W068 | 交互三态一致 | 小 | `crates/web/style/components/interactions.css` | 所有可点击元素都有 hover、active、focus-visible 三态；减弱动效下过渡全部关闭；grep 到三态选择器各不少于三条 |
| W069 | 视图切换过渡 | 小 | `crates/web/src/platform/view_transition.rs`、`crates/web/style/layout/transitions.css` | 支持时淡入且时长走动效令牌；不支持时立即切换且不白屏；能力探测失败不 panic（单测） |
| W073 | platform 边界门禁 | 小 | `scripts/check-web-platform.sh`、`Justfile` | bash scripts/check-web-platform.sh --selftest 退出 0；在 views 下临时加一行 web_sys:: 后脚本退出 1；just check-web-platform 通过 |
| W079 | 媒体查询封装 | 小 | `crates/web/src/platform/media.rs` | grep -rn match_media 在 platform 之外为 0；监听可注销且重复注册不叠加（单测）；不支持时返回默认值 |
| W080 | 请求层：超时、中止、错误归类 | 中 | `crates/web/src/platform/http.rs` | 请求带超时与取消；错误分为网络、状态码、解析三类（单测）；加载失败文案与现有页面一致 |
| W088 | 分享卡片随数据重生成 | 小 | `scripts/og-render.sh`、`web/og.png` | 脚本用无头浏览器输出 1200×630 的 png；卡片上的数字来自当批 data.json；just bundle 后 just verify-bundle 绿 |

### 第 5 波

| ID | 任务 | 规模 | 碰哪些文件 | 验收 |
|---|---|---|---|---|
| W023 | 未知路由与 404 视图 | 小 | `crates/web/src/views/notfound.rs` 等 3 个 | 访问 #/nope 渲染 404 视图且不显示榜单数据；单测断言 parse_route 对未知路径返回 NotFound；404 页有一键回榜单 |
| W027 | 行密度三档 | 小 | `crates/web/src/ui/density.rs`、`crates/web/style/components/density.css` | 三档切换写入偏好并刷新后保持；单测断言档位到行高令牌的映射唯一；表格与详情页共用同一映射 |
| W048 | 部门页 | 中 | `crates/web/src/views/dept.rs`、`crates/web/style/views/dept.css` | 部门内数据集复用榜单行组件；部门名做 URL 编码往返；just ui-shots 无横向溢出 |
| W065 | Toast 通知 | 小 | `crates/web/src/ui/toast.rs`、`crates/web/style/components/toast.css` | role=status 且不抢焦点；同时最多三条，超出排队；悬停可暂停消失计时 |
| W066 | 移动端筛选抽屉 | 中 | `crates/web/src/ui/drawer.rs`、`crates/web/style/components/drawer.css` | 窄容器下筛选进入抽屉；关闭后焦点回到触发按钮；展开时背景 inert |
| W072 | 打印样式重构 | 小 | `crates/web/style/print.css` | 打印时隐藏交互控件且展开折叠内容；外链 URL 以文字形式印出；打印样式只有一个 @media print 入口 |
| W078 | 偏好持久化与隐私说明 | 小 | `crates/web/src/state/prefs.rs` | 存储键带版本前缀；损坏值回退默认且不 panic（单测）；页脚有清空本地偏好的入口 |
| W087 | 首屏关键样式内联 | 中 | `crates/web/index.html` | 内联关键样式不超过 4 KB；无非关键样式阻塞渲染；public_url 与分享卡片标签未被破坏；首屏无样式闪烁 |
| W089 | 无障碍基线复位 | 小 | `crates/web/src/ui/skip_link.rs`、`crates/web/style/base/a11y.css` | just a11y 七视图 violations 均为 0；首个 Tab 命中跳转链接；焦点环在明暗两主题下都可见 |
| W090 | 纯键盘全流程门禁 | 中 | `scripts/verify-ui-keys.sh` | 从顶栏 Tab 到表格、分页、详情、返回全流程无键盘陷阱；--selftest 证明去掉 tabindex 后会红；退出码 0 |
| W091 | 几何基线覆盖三档断点 | 小 | `scripts/ui-geom.sh` 等 3 个 | 七视图乘三档宽度全量建基线；改动一处间距后脚本退出 1；--selftest 仍绿 |
| W095 | 双主题矩阵门禁 | 小 | `scripts/ui-theme.sh` | 两主题乘七视图 axe 扫描 0 violations 且无横向溢出；--selftest 证明故意调低对比度后会红 |
| W096 | 文字放大 200% 不重叠 | 小 | `scripts/ui-zoom.sh` | 200% 文字缩放下七视图无重叠与溢出；截图落 target 目录；--selftest 证明固定高度容器会红 |

### 第 6 波

| ID | 任务 | 规模 | 碰哪些文件 | 验收 |
|---|---|---|---|---|
| W051 | 批次对比页 | 大 | `crates/web/src/views/compare.rs` 等 4 个 | 两个批次的七项计数并排显示并给出差值方向；只有一条历史时显示引导而非全零；路由可直达且可分享 |
| W071 | 统一复制反馈组件 | 小 | `crates/web/src/ui/copy_button.rs` | 复制成功与失败都走 Toast；按钮状态 700 毫秒内还原；单测断言三种状态文案来自常量且互不重复 |
| W094 | 可安装清单 | 小 | `web/app.webmanifest`、`crates/web/index.html` | 清单含 name、short_name、start_url、display 与两个尺寸图标；start_url 用相对路径以适配子目录部署；just bundle 与 just verify-bundle 绿 |
| W097 | 打印产出校验 | 小 | `scripts/ui-print.sh` | 详情页打印不超过两页；榜单打印不含交互控件；--selftest 证明正文溢出时会红 |

### 第 7 波

| ID | 任务 | 规模 | 碰哪些文件 | 验收 |
|---|---|---|---|---|
| W063 | 命令面板 | 大 | `crates/web/src/ui/command.rs` 等 3 个 | Cmd/Ctrl+K 打开与 Escape 关闭；输入后可跳数据集、视图、规则三类目标；纯键盘能完成一次完整跳转 |

### 第 8 波

| ID | 任务 | 规模 | 碰哪些文件 | 验收 |
|---|---|---|---|---|
| W081 | 路由定义只剩一处 | 中 | `crates/web/src/state/router.rs` 等 3 个 | kind_name 与 ALL_KINDS 由枚举派生；单测断言枚举数量与 ALL_KINDS 长度一致；七视图回归表全绿 |
| W092 | 真人走查覆盖新入口 | 中 | `scripts/verify-ui.sh` | 新增命令面板跳转、批次对比、导出三条真实入口；bash scripts/verify-ui.sh 退出 0；--selftest 仍能判红 |

### 第 9 波

| ID | 任务 | 规模 | 碰哪些文件 | 验收 |
|---|---|---|---|---|
| W098 | 新门禁接进 just check | 大 | `Justfile` 等 7 个 | just check 全绿；scripts/gate-negative.sh 覆盖每个新门禁且全部判红成功；python3 scripts/gate-timing.py --selftest 退出 0；CI wasm job 跑通 |

### 第 10 波

| ID | 任务 | 规模 | 碰哪些文件 | 验收 |
|---|---|---|---|---|
| W099 | 架构与决策文档同步 | 中 | `docs/ARCHITECTURE.md` 等 3 个 | just lint-docs 绿；python3 scripts/check-style.py 退出 0；docs/DECISIONS.md 新增一条记录设计令牌进 Rust 的取舍 |

### 第 11 波

| ID | 任务 | 规模 | 碰哪些文件 | 验收 |
|---|---|---|---|---|
| W100 | 新界面交付演练 | 中 | `scripts/demo-onstage.sh` | bash scripts/demo-onstage.sh --dry-run 退出 0；演练日志落 target 目录；七视图在演练中逐一打开且无失败步骤 |

### 按方向统计

| 方向 | 任务数 | ID |
|---|---|---|
| 地基与拆分 | 7 | W001 W002 W003 W004 W005 W006 W007 |
| 视觉语言 | 8 | W008 W009 W010 W011 W012 W013 W014 W015 |
| 骨架与导航 | 10 | W016 W017 W018 W019 W020 W021 W022 W023 W024 W025 |
| 榜单与检索 | 13 | W026 W027 W028 W029 W030 W031 W032 W033 W034 W035 W036 W037 W038 |
| 详情与证据 | 13 | W039 W040 W041 W042 W043 W044 W045 W046 W047 W048 W049 W050 W051 |
| 图表与可视化 | 11 | W052 W053 W054 W055 W056 W057 W058 W059 W060 W061 W062 |
| 交互与动效 | 10 | W063 W064 W065 W066 W067 W068 W069 W070 W071 W072 |
| 逻辑 Rust 化 | 12 | W073 W074 W075 W076 W077 W078 W079 W080 W081 W082 W083 W084 |
| 性能与无障碍 | 13 | W085 W086 W087 W088 W089 W090 W091 W092 W093 W094 W095 W096 W097 |
| 门禁与验收 | 3 | W098 W099 W100 |

<!-- WEBTASKGRAPH:END -->

## 串行尾巴：为什么最后几波只有一两个任务

第 7 到 11 波基本是一条链：命令面板、路由收口、走查脚本、门禁接线、文档、演练。
它不是设计失误，是两个真实的单点：

- **组合根只有一个文件**。`app.rs` 天然是单点：命令面板要挂载、对比页要加路由、
  404 要拦截未知路径，都绕不开它。所以这几项只能排队。
  W081 把路由收敛成「枚举派生一切」之后，这条链才断掉。
- **门禁接线必须是最后一步**。新门禁要先存在、要被负向自测证明过会红，才能进 `just check`；
  否则第一个红的就是整条闸门。

如果要把这条尾巴压短，正确的做法不是拆 `app.rs` 成更多文件，而是让路由表从枚举派生、
让浮层由组件自己注册——那正是 W081 和 W063 想做的事。

## 自检

```bash
python3 scripts/web-task-graph.py --status   # 进度与波次
python3 scripts/web-task-graph.py --check    # 校验 + 文档是否过期
python3 scripts/web-task-graph.py --sync     # 重写上面的生成块
```
