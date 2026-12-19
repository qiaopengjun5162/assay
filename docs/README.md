# docs 文档地图

> 这里是 `docs/` 的一页目录。**不知道看哪份时先看这一页**，不要从文件名猜。
> 四类状态，读之前先看标签：
>
> - **口径**：对外说法、数字、边界以此为准，改动要走 PR 并同步引用。
> - **规则**：人和 Agent 都要遵守的约束，违反了门禁会红。
> - **记录**：只追加不改口径的历史（决策、事故、性能、进度），读它是为了不重复犯错。
> - **归档**：赛事期一次性物料，内容停在当时，不再维护；现行口径回上面三类找。
>
> 维护原则：**同一件事只在一处写全，其余地方给链接**。合并时宁可搬整段，不要摘要——
> 摘要会把「为什么」丢掉，而口径漂移几乎都从「为什么」消失开始。

## 五条阅读路径（按目的选一条，别通读）

| 你想 | 依次读 | 大约 |
|---|---|---|
| 第一次打开这个仓库 | 本页 → [`START_HERE_ZH.md`](START_HERE_ZH.md) → 仓库根 `README.md` | 10 分钟 |
| 接手一件活 | [`HANDOFF.md`](HANDOFF.md) → [`ARCHITECTURE.md`](ARCHITECTURE.md) 第 1–3 节 → [`invariants.toml`](../invariants.toml) | 40 分钟 |
| 准备上台讲 | [`PITCH.md`](PITCH.md)（含 5 分钟硬砍版）→ [`DEMO_DAY_CARD_ZH.md`](DEMO_DAY_CARD_ZH.md) → [`QA_POSITIONING_ZH.md`](QA_POSITIONING_ZH.md) | 30 分钟 |
| 被追问「凭什么」 | [`highlights.md`](highlights.md) → [`CAPABILITIES_ZH.md`](CAPABILITIES_ZH.md) → [`BOUNDARIES_ZH.md`](BOUNDARIES_ZH.md) → [`VERIFY_WITHOUT_RUST_ZH.md`](VERIFY_WITHOUT_RUST_ZH.md) | 25 分钟 |
| 要改判定逻辑 | [`DECISIONS.md`](DECISIONS.md) 里相关编号 → [`CONTRIBUTING_RULES.md`](CONTRIBUTING_RULES.md) → [`ENGINEERING_LESSONS_ZH.md`](ENGINEERING_LESSONS_ZH.md) 搜关键词 | 看改什么 |

## 一、上手与协作

| 文档 | 状态 | 讲什么 |
|---|---|---|
| [`START_HERE_ZH.md`](START_HERE_ZH.md) | 口径 | 第一页：这是什么、做到哪了、还剩什么、怎么接手。流水线图内嵌在这里 |
| [`TEAM_DAY_ONE.md`](TEAM_DAY_ONE.md) | 口径 | 新队友第一天怎么加入：环境、代理、第一条命令 |
| [`CONTRIBUTING_RULES.md`](CONTRIBUTING_RULES.md) | 规则 | 加一条检查项的六步流程，每步的守门人 |
| [`ENGINEERING_AGENT_GUARDAILS_ZH.md`](ENGINEERING_AGENT_GUARDAILS_ZH.md) | 规则 | 分支、提交、文档先行、PR、生产边界的元规则 |
| [`WRITING_STYLE_ZH.md`](WRITING_STYLE_ZH.md) | 规则 | 中文写作四条数字与标点规则，`just check-style` 逐条执行 |

## 二、对外口径：定位、亮点、边界

对外只认这一组。README、站点、路演稿说的话，都能在这里找到出处。

| 文档 | 状态 | 讲什么 |
|---|---|---|
| [`highlights.md`](highlights.md) | 口径 | 三个硬亮点（形式化验证 / 全 Rust / 成本可核算）。亮点图内嵌在这里 |
| [`CAPABILITIES_ZH.md`](CAPABILITIES_ZH.md) | 口径 | 能力全景：命令、产物、页面三层对齐。能力图内嵌在这里 |
| [`BOUNDARIES_ZH.md`](BOUNDARIES_ZH.md) | 口径 | 五维在算，第六维为什么空着：准确性的边界 |
| [`GLOSSARY_ZH.md`](GLOSSARY_ZH.md) | 口径 | 术语表，对外文案用词统一 |
| [`COMMITMENTS_ZH.md`](COMMITMENTS_ZH.md) | 口径 | 公开承诺清单：说出口就要做到的那些 |
| [`APPEALS_ZH.md`](APPEALS_ZH.md) | 口径 | 误判申诉通道：被动方怎么反驳一条结论 |
| [`PRODUCT_DEFINITION_ZH.md`](PRODUCT_DEFINITION_ZH.md) | 口径 | 产品定义最终版：做什么、不做什么 |
| [`FINAL_SPEC_ZH.md`](FINAL_SPEC_ZH.md) | 口径 | 收敛定稿的规格：接口、产物、判据 |
| [`REQUIREMENTS.md`](REQUIREMENTS.md) | 口径 | 需求说明与验收标准 |
| [`PROJECT_LOGIC_AND_ARCHITECTURE_ZH.md`](PROJECT_LOGIC_AND_ARCHITECTURE_ZH.md) | 口径 | 项目逻辑与架构的最终梳理（面向评审的综合叙述） |
| [`USER_GUIDE_ZH.md`](USER_GUIDE_ZH.md) | 口径 | 使用指南：装、跑、看、导出 |
| [`VERIFY_WITHOUT_RUST_ZH.md`](VERIFY_WITHOUT_RUST_ZH.md) | 口径 | 不装 Rust 也能验这份包：三条独立校验路径 |
| [`PROOF_STATUS_ZH.md`](PROOF_STATUS_ZH.md) | 口径 | 证明状态账本：这批证了什么、怎么自己数一遍、这些数不能说明什么 |
| [`SUBMISSION.md`](SUBMISSION.md) | 口径 | 项目说明（对外提交版） |
| [`QA_POSITIONING_ZH.md`](QA_POSITIONING_ZH.md) | 口径 | 对外答疑与项目定位：被问到时的标准答法 |
| [`REUSE.md`](REUSE.md) | 口径 | 复用：从参赛作品到能干活的 Agent |
| [`RULER_DEMO_ZH.md`](RULER_DEMO_ZH.md) | 口径 | 一把别人能用的尺子：新增能力说明 |
| [`AI_EVAL_PROPOSAL.md`](AI_EVAL_PROPOSAL.md) | 口径 | AI 解读评测台提案（实现说明） |
| [`RULESET_PRESETS_PROPOSAL.md`](RULESET_PRESETS_PROPOSAL.md) | 口径 | 预置规则集的设计与落地记录 |

## 三、架构与工程

| 文档 | 状态 | 讲什么 |
|---|---|---|
| [`ARCHITECTURE.md`](ARCHITECTURE.md) | 口径 | 分层、模块契约、不变量。模块架构图与流程概念图都内嵌在第 1 节 |
| [`DECISIONS.md`](DECISIONS.md) | 记录 | 决策记录（D1 起编号），改口径前必读对应条目 |
| [`ENGINEERING_LESSONS_ZH.md`](ENGINEERING_LESSONS_ZH.md) | 记录 | 工程经验库，排障前先搜这里 |
| [`PERF_BASELINE.md`](PERF_BASELINE.md) | 记录 | 本地性能基准与复测方法 |
| [`SUPPLY_CHAIN.md`](SUPPLY_CHAIN.md) | 规则 | 供应链策略：依赖、审计、可复现构建 |
| [`HANDOFF.md`](HANDOFF.md) | 记录 | 接手须知，第 7 节是统计口径的对齐检查 |
| [`OPS_HANDOFF_ZH.md`](OPS_HANDOFF_ZH.md) | 记录 | 公众号日报体检的上线交接单 |
| [`SCHEDULING.md`](SCHEDULING.md) | 口径 | 接调度：让体检站在日报发送之前说话 |

## 四、赛事与路演

| 文档 | 状态 | 讲什么 |
|---|---|---|
| [`PITCH.md`](PITCH.md) | 口径 | **唯一台本**：5 分钟硬砍版 + 6 分钟主体 + 七个必答 + 彩排降级 + 10 页骨架 |
| [`DEMO_DAY_CARD_ZH.md`](DEMO_DAY_CARD_ZH.md) | 口径 | 赛前作战卡，打印这一页；只放上台前要扫的 |
| [`DATA_COMPLIANCE_2026-12-05.md`](DATA_COMPLIANCE_2026-12-05.md) | 口径 | 数据合规说明（Day 4 提交物） |

投屏成品不在这里，见下面「图表与成品」。

## 五、计划、进度、发布

| 文档 | 状态 | 讲什么 |
|---|---|---|
| [`PLAN.md`](PLAN.md) | 记录 | 项目计划与阶段划分 |
| [`HISTORY.md`](HISTORY.md) | 记录 | 项目演进史：每个阶段换了什么判断 |
| [`TASK_GRAPH_100.md`](TASK_GRAPH_100.md) | 记录 | 后端 100 件任务的依赖图（T001–T100） |
| [`WEB_TASK_GRAPH_100.md`](WEB_TASK_GRAPH_100.md) | 记录 | 前端 100 项任务图（W001–W100），与后端分开算 |
| [`RELEASE_CHECKLIST.md`](RELEASE_CHECKLIST.md) | 规则 | 发版检查清单，逐条勾 |

## 六、图表与成品（不是 Markdown，但和文档同级重要）

| 文件 | 用在哪 |
|---|---|
| [`architecture-modules.svg`](architecture-modules.svg) | 模块分层图 1600×1010，`ARCHITECTURE.md` 内嵌，也可直接插 PPT |
| [`architecture.svg`](architecture.svg) | 首页流程概念图 1000×620，`ARCHITECTURE.md` 与 `START_HERE_ZH.md` 内嵌 |
| [`highlights.svg`](highlights.svg) | 三亮点图，`highlights.md` 内嵌，README 也用这张 |
| [`capabilities.svg`](capabilities.svg) | 能力全景图，`CAPABILITIES_ZH.md` 内嵌 |
| [`assay-pitch-2026-12-08.html`](assay-pitch-2026-12-08.html) | 投屏源稿：双击即开、←/→ 翻页、T 计时、P 打印，离线可用 |
| [`assay-pitch-2026-12-08.pdf`](assay-pitch-2026-12-08.pdf) | 纸面成稿，文字可搜索可复制 |
| [`assay-pitch-2026-12-08.pptx`](assay-pitch-2026-12-08.pptx) | 投屏成稿，每页整幅图 |
| [`assay-poster-track3-27.png`](assay-poster-track3-27.png) | 拉票海报，源头是 [`assay-poster-track3-27.html`](assay-poster-track3-27.html) |
| [`qr-repo.png`](qr-repo.png) | 仓库二维码，海报与稿子底部都用它 |

改稿后出 PDF/PPTX：`just pitch-export`（脚本 `scripts/export-pitch.sh` 与
`scripts/export-pitch-pptx.py`）。源稿改一个字，三份成品要一起重出，
否则 PDF 与讲稿会各说各的。

## 七、归档（`archive/`）：赛事期一次性物料

这 14 份**性质都是「当天填的表、当天发的文」**，内容停在当时，不再维护；
要引用其中的数字，先回上面第二、四节找现行口径。

| 文件 | 当时是什么 |
|---|---|
| [`archive/REGISTRATION.md`](archive/REGISTRATION.md) | 报名填表速查（11-25 截止） |
| [`archive/GALLERY_SUBMISSION_ZH.md`](archive/GALLERY_SUBMISSION_ZH.md) | Gallery 提交清单（表单，不是交文件） |
| [`archive/SUBMIT_COPY_ZH.md`](archive/SUBMIT_COPY_ZH.md) | 项目提交文案（粘贴用） |
| [`archive/MATERIALS_AUDIT_2026-12-04.md`](archive/MATERIALS_AUDIT_2026-12-04.md) | 资料利用核查报告 |
| [`archive/FIFTH_ELEMENT_PLAN_2026-12-04.md`](archive/FIFTH_ELEMENT_PLAN_2026-12-04.md) | 赛道三执行方案 |
| [`archive/DELIVERY_2026-12-04.md`](archive/DELIVERY_2026-12-04.md) | 交付记录 |
| [`archive/PROJECT_PROFILE_ZH.md`](archive/PROJECT_PROFILE_ZH.md) | 项目画像 |
| [`archive/APPLICATION_AND_PLAN_ZH.md`](archive/APPLICATION_AND_PLAN_ZH.md) | 应用层设计 + 开发计划 |
| [`archive/EXPLAIN_AND_PLAN_ZH.md`](archive/EXPLAIN_AND_PLAN_ZH.md) | 讲清楚这份项目 + 实施清单 |
| [`archive/DISCUSSION_LOG_2026-12-03.md`](archive/DISCUSSION_LOG_2026-12-03.md) | 讨论纪要（12-03） |
| [`archive/DISCUSSION_LOG_2026-12-04.md`](archive/DISCUSSION_LOG_2026-12-04.md) | 讨论纪要（12-04 晚） |
| [`archive/COUNTERPARTY_VERIFICATION.md`](archive/COUNTERPARTY_VERIFICATION.md) | 对手方验证记录 |
| [`archive/BORROW_BITROUTER_ZH.md`](archive/BORROW_BITROUTER_ZH.md) | 从 BitRouter 借什么 |
| [`archive/CHEAP_GENERATION_EXPENSIVE_VERIFICATION_ZH.md`](archive/CHEAP_GENERATION_EXPENSIVE_VERIFICATION_ZH.md) | 生成便宜、验证贵：密码学证明能不能判真假 |

判据：**只在那一天有用、之后不再改、也不再被现行文档当作口径引用**。三条都成立才归档；
有一条不成立就留在根目录维护。

## 八、两个子目录

| 目录 | 是什么 |
|---|---|
| [`audit/`](audit/README.md) | 外部材料核查：国标对照、可信空间案例、合规地图。索引在 `audit/README.md` |
| [`bugfix/`](bugfix/README.md) | 回归事故记录，一条一份，含根因与防复发；索引与模板都在目录里 |

## 新增文档前先问三句

1. 这件事已经在某份文档里写了一半吗？是的话**并进去**，别开第二份。
2. 它会被谁在什么时候读？答不上来就别建——建了也没人找到。
3. 它属于哪一类（口径 / 规则 / 记录 / 归档）？定不下来说明边界没想清。

三个都答完，再回到本页加一行。**加文件不改这一页，等于没加**。
