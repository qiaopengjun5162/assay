# 回归事故记录

一条事故一份文件，命名 `<序号>-<slug>.md`。这里记的不是「经验」而是**具体那一笔**：
哪次合并、哪条门禁、哪个退出码、怎么发现、谁在什么时候修。经验库
（`docs/ENGINEERING_LESSONS_ZH.md`）收的是跨事故的长期约束，这里收的是可复核的过程。

为什么单独一处：经验条目写在事故发生的当天最准，但事后只留一句「要小心」，
下一个 agent 无法判断那条约束是从哪来的、还算不算数。分开以后，经验可以引用事故，
事故不会被改写成经验后消失。

## 什么时候必须写

满足任一条就写：

- 门禁亮了但改动还是合进了主干（或反之）。
- 跑批 / 交付被环境（磁盘、代理、工具版本）打断。
- 测试红了但其实没问题，或者绿了但其实有洞。
- 修复动了不变量、口径、阈值或判据。

## 每份必须写清

1. **现象与影响面**：谁在什么命令下看到什么，退出码多少，影响哪个产物或哪条结论。
2. **已确认根因**：能指到具体文件行、具体命令、具体 CI job。不确定的写「推理」。
3. **修复**：改了哪个文件，加了哪道门禁或哪条自测。
4. **防复发**：新门禁在 `just check` 的哪一项、负向探针在哪、或者为什么自动化不了。
5. **证据**：PR / commit / run id / 实跑输出。没有实跑的就标「未验证」。

模板见本目录 `_template.md`。

## 索引

| 序号 | 事故 | 根因一句话 | 防复发 |
|---|---|---|---|
| [001](001-red-pr-merged-check-terms.md) | #281 带着红的 CI 合入主干 | `gh pr merge` 不看 checks，红灯没人拦 | `just pr-ready N`（`scripts/merge-guard.sh`） |
| [002](002-disk-full-mimics-gate-failure.md) | 门禁报 `No space left on device` | 二十多个 worktree 各留一份 `target/`，累计 60G | AGENTS.md 的「跑批前先看磁盘」+ 收尾删 `target/` |
| [003](003-wallclock-assert-flakes-under-load.md) | 100 ms 墙钟断言在并行编译下假红 | 用墙钟当判据，机器忙一直是别人的问题 | 单独跑确认真值；预算只在证明口径错时才动 |
| [004](004-concurrent-gates-fake-failures.md) | 两道门禁在同一棵树上并发跑 | 造坏样本改共享文件，两侧互相覆盖 | `gate-negative` 加 PID 互斥锁，超时退 2 |
| [005](005-tag-name-assertions-break-on-markup-change.md) | 本地全绿、CI 走查红 | 结构断言写在标签名上，行容器一换就失配 | 断言按类名 + 改结构必须自带走查结果 |
| [006](006-gate-grep-pipe-sigpipe-false-red.md) | 无障碍门禁报「渲染出未替换的占位符」，其实 18 档的 `stray_placeholders` 全是 0 | `echo "$dom" \| grep -q` 在 `pipefail` 下被 SIGPIPE（141）判成不匹配 | 判据读文件不读管道 + 日志逐档印 `dom_bytes` |
| [007](007-catalog-degradation-thins-lag-sample.md) | 一批 82% 的条目没有 `updateTime`，滞后中位数 115 → 165 天却「看着变好」 | 平台目录接口降级时返回「页数条数都对、只有字段空掉」，`aggregate` 把算不出天数的条目 `continue` 掉，分母悄悄缩了 5 倍 | `summary` 出 `lagSampleCount/Pct`、`drift` 第三条不可信闸门、覆盖率 < 90% 当场警告 |
| [008](008-done-without-wiring.md) | 前端任务图 100/100 全 done，但九个模块（6315 行）在页面上没有产出，另带动辄 14.4 KB gzip 的样式表等不到 DOM | 验收条款写了「单元格有可见数字」「点可键盘聚焦」这类页面要求，但没有一条落成可执行命令；`const _: fn()` 引用块又抹掉了「没人调」这条唯一的机器可见信号。九个里有五个（W057 / W058 / W059 / W060 / W070）**连 `view!` 都没写**，只按 CSS 规格备好了数据与几何函数 | 标 done 前三层：去 `dist` 的 wasm 里搜该模块独有类名（配阳性对照）→ 数 `#[component]` / `impl IntoView` / `view!` 分清「缺接线」还是「缺渲染层」→ 配合 `just probe-wiring`；根治是往验收里补「在 X 视图渲染，`verify-ui` 扫得到」 |
| [009](009-release-notes-have-a-second-truth-source.md) | `#385` 把 `CHANGELOG.md` 的 0.2.27 段改成 3 条，`#386` 同步 main 后建出的 draft 发布说明仍是 246 条，4 分钟后又开出 0.2.28 假发版 PR | release 正文的**来源不单一**：v0.2.27 那次它不读改后的 CHANGELOG（246 vs 3），v0.2.28 那次却与 `main` 顶端逐字一致——机制未定；另有一条仍成立：tag 不前移则锚点停在上一版，每推一次 main 就重算一遍 | `RELEASE_CHECKLIST.md` 2.1 节：同步后对 `gh release view --json body` 与 CHANGELOG 段做**逐字 diff**（不是比条目数，0.2.28 去重前后都是 4 条会假绿），差到内容才用 `--notes-file` 覆盖再点火 |
| [010](010-start-here-web-progress-handwritten.md) | 第一页写着前端任务图「100 / 100，剩 0 项」，真值 91 / 100、剩 9 项 doing，而 `just check` 一路绿 | 三层：那行是**手写散文**不在任何生成块里；`web-task-graph.py --check` 只比对 `WEB_TASK_GRAPH_100.md`；`task-graph-web` 不在 `gates` 里且全仓零引用（给的理由「塞进闸门只会让人绕过整条闸门」是从 `just mutants` 抄的，这里不成立）。另：`task-graph.py --status` 算了 `errors` 却不看就 return 0 | 第一页前端进度改成 `WEBPROGRESS` 生成块，`task-graph-web` 进 `gates`（56 项）；负向探针两个——手改数字 / 整块换成 手写（只验过期不验缺失不够，后者正是真实成因） |
| [011](011-gate-registration-missed-and-table-drift.md) | 新增两道门禁只登记了三处，`just check` 其实会红；ARCHITECTURE 5a「门禁全表」停在 54 项、表里缺 4 个名字 | 「新增一道门要同时进五处」只写在散文里、无人核；五处里只有 `gate-timing --selftest` 与 `check-local --dry-run` 会在漏登记时变红，而两者都不在 `gates` 里；5a 那张表是手抄的，`gates` 增删不会让它红 | 新增 `scripts/check-gate-doc.py`（5a 的标题项数 / 正文项数 / 表格名单与 `gates` 双向对账；现已搬进 `crates/gates/src/gatedoc.rs`，见 D133），并按五处登记它自己；判据改成「接线完成 = `just check` 绿」而不是「新门禁单跑绿」 |
| [012](012-mutants-package-not-selected.md) | PR #402 的 mutants 8 片 + 判定 job 在 7~25 秒内集体红；顺查发现判定链搬进 judge 后 **432 个变异体从未生成**（`-p assay-core` 543 个、judge 0 个；两个包都选 975 个、judge 432 个） | 范围守卫 `in_scope()` 按**文件名**核对，查不出「登记了但所在包没被 `-p` 选中」；cargo-mutants 不碰没选中的包且**不报错不警告**，而杀死率 / 存活上限 / 白名单只看跑出来的那些，四条判定照旧成立 | `MUTATE_PACKAGES` 常量 + `package_problems()` 接进 `in_scope()`（`--static` 秒级红），自测补「登记了却没选上的包要红」与「两个入口的 `-p` 都要带全」两例；白名单 9 条 `crates/core/src/…` 键同步改 `crates/judge/src/…` |
| [013](013-local-source-warned-as-api-degradation.md) | 本地文件源（news / fixture / csv）的「缺 updateTime」警告被归因成「目录接口降级」，把排查方向指向一个不存在的接口 | 那条警告（阈值 90%）出自 007 的在线降级现场，对不请求任何接口的本地源不成立；`run.json` 当时没有「这批是哪种源」这个事实 | 源契约加 `SourceKind`（默认 `RemoteApi`，三个本地适配器显式覆盖）+ `run.json` 记 `sourceKind`，`update_time_warning` 三档措辞由单测与契约测试钉住；四处注入全红；同一份 `sourceKind` 顺带收掉开跑前守卫与混源守卫两处（D137 / D138） |
| [014](014-release-please-missed-two-crates.md) | 发版 PR #419（0.2.29）的 `cargo +1.88.0 check --locked` 退 101，而 `just release-check 419` 说「可以合并」 | `.release-please-config.json` 的 `Cargo.lock` jsonpath 只登记四条（`assay-judge` / `assay-gates` 晚于 0.2.28 才进 lock，这是首次触发），而尺子抄了同一份写死名单——`--locked` 判整个 workspace，不看 `-p` | config 补两条 jsonpath；尺子改成从 PR 头部提交的 workspace 成员现读包名（读不到退 2），验牙两向：新尺子拦下 #419（旧尺子放行）、历史四条发版 PR 仍 `exit 0`；AGENTS.md 加活指针，刻意不加主干侧门禁（理由与重开条件写在 014） |
| [015](015-release-please-cannot-create-the-draft.md) | 发版 PR 合完没有 draft 也没有 tag（`create-a-release` 403），人工补 draft 点火后 `release.yml` 又连红两次（`update-a-release` 403） | GitHub REST 文档同一条 note 管着建与改：target 提交相对**默认分支**改了 `.github/workflows/` 下的文件，令牌就必须被授权改 workflow，而 `GITHUB_TOKEN` 拿不到该授权——加 `workflows: write` 也无效（本次命中：#420 的 `ci.yml` 落在发版提交之后） | 窗口纪律 + 提前判定（`git diff --name-only <发版提交> origin/<默认分支> -- .github/workflows/` 非空即命中）；红在 `update-a-release` 就 `gh release edit --target <默认分支 tip>` + `gh run rerun --failed`，让资产仍由 CI 传（`RELEASE_CHECKLIST.md` 2.2、D141） |
| [016](016-topbar-nav-overflow-at-200pct-text.md) | 抬头行中文化后 `just ui-zoom` 八视图 text2x 全红（`OVERLAP 57%`、导航「数据集目录」压住抬头行的「证明」） | 顶栏定高 56px、导航链接可折行：200% 文字下五个链接成竖排字柱，从顶栏溢出压住下一行；门禁重叠比按**较小者面积**归一，旧行宽标签把真重叠稀释到 0.34 之下，所以长期绿着 | `.top-nav` 放不下时自己横向滚 + `.top-nav a` 不折行；`just ui-zoom` 已在 `just check` 里；判据本身未改（改会牵动全站擦边形态，需单独评估） |
| [017](017-toolchain-bump-reds-trunk.md) | 主干同一提交 2026-12-23 全绿、12-24 起连红五天，五个 PR 全被分支保护拦下 | `channel = "stable"` 不钉版本：clippy 1.101 新 lint 覆盖 `bool::then`，wasm 又贴着体积预算、代码生成略变大就越线 1,170 B | `then_some` 改一行 + index.html 显式开 wasm-opt -Oz（gzip 787,602 B → 530,792 B），预算不动；主干红先查同提交历史轮次 |
