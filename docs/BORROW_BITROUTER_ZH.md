# 从 BitRouter 借什么（吸收与落地计划）

来源：RustChinaConf 2026 闪电演讲《BitRouter：工作流驱动的 Agent 模型路由》（杨鸿奕 Archer，
BitRouterAI 联合创始人兼 CTO），视频 `BV1XXkqzSEkV`，12:02。项目文档 bitrouter.ai/docs。

结论先说：**能借的是「政策是审查过的产物」这一套纪律**，不是它的模型路由。Assay 的判定
是确定性的，不需要在线学习；但「改一条阈值凭什么算改好了」这件事，我们现在只有手，没有脚手架。

## 一、它说清了的四件事（据文档与演讲）

1. **优化单位是工作流，不是单次请求**。原话是「Every other gateway's unit of optimization is
   the request... BitRouter's unit is the workflow — the whole run, judged on whether it did
   the job you wanted」。
2. **第二循环 act → observe → evaluate → learn**，四步各是一个已交付的组件，不合并。
3. **policy 是版本化产物**：可编译、可审查、可回滚到某个 digest；发布策略是单独一次授权动作，
   不是顺手改配置。
4. **数字本地算，模型只写草案**：`optimize` 让模型起草 policy diff，但同时有确定性离线回退，
   「数字始终在本地计算」，够不够样本还明确降级到冷启动价目表并说明原因。

## 二、为什么这四条对 Assay 有分量

Assay 现在的形态：阈值与权重都是 `checks.rs` 里的字面量（不变量 10 要求只此一处），改动它
等于改动全部结论。今天改一个 `desc_len < 10`，会发生什么？

- `engine.checks` 指纹会变（`crates/core/src/audit.rs:565`），这是好事：批次能自证用的是哪版规则。
- 但**没有任何东西告诉你改完之后哪几条结论翻了面**。冻结批次的结论只能重跑整批才知道，
  而重跑要 35.9 分钟加网络，PR 里通常就只写「把 10 调到 12，理由见描述」。
- 评审者要看影响面，得自己 checkout 两边各跑一遍——没人这么干。

这就是 BitRouter 说的「优化单位是工作流」：单看一处阈值改动，是 request 视角；看它让多少条
数据集从过变成不过、是哪些条，才是 workflow 视角。

## 三、映射：哪些概念一一对应，哪些不搬

| 它的概念 | Assay 的对应物 | 现状 |
|---|---|---|
| policy（可编译、可审查的产物） | 阈值 / 权重 / 判定表 | 只有代码，无独立产物 |
| policy lock + digest 回滚 | `engine.checks` 指纹 | 指纹有，回滚没有 |
| 评测结果作为准入证据 | 无 | 空 |
| 数字本地算、模型写草案 | `guard.rs` 数字护栏 + AI 解读 | 护栏有，policy 草案没有 |
| 明确降级并说明原因 | 离线优先、`--offline` | 已有，做法正确 |
| 在线学到新路由 | — | 不搬：判定确定性，权重不做自动拟合 |

## 四、要落地的三件（按性价比排序，都不破不变量）

### 1. `policy.json`：把政策变成可发布产物 —— 已落地

`policy-dump` 把登记表导成 `web/policy.json`（阈值 + 权重 + 规则 + 指纹），随产物发布，
进 `manifest.json`；门禁 `check-policy` 要求它与代码逐字一致并自检指纹，
`gate-negative` 有一条「改了阈值不重导」的反例。阈值仍然只在 `checks.rs` 写一次，
产物是派生物。

### 2. `assay policy-replay`：改阈值必须附翻面清单 —— 已落地

对一批 `data.json` 按候选政策重放，逐规则报「过→不过 / 不过→过」的条数与样例。
判定走 `checks::fires_with`，不写第二套逻辑；同一政策重放翻面必须为 0（有测试钉住）。
实测：`descMin 10 → 100` 在这批 500 条上翻 318 条（18 → 336），样例点名到具体数据集。

### 3. AI 只写 policy diff 草案 —— 待做

模型读翻面清单起草「要不要采纳、改多少」，数字全部本地算完，模型不产出数字（沿用
`guard.rs` 的同一套原则）。采纳仍要人 publish——不做自动调参。

## 五、不搬的东西，以及为什么

- **在线学习/自适应权重**：Assay 的结论要对同一批重跑逐字相同（不变量 4）。学到会变的权重，
  就等于把「同一批同结论」这条地基换成浮动的。
- **请求级成本优化**：Assay 没有按次计费的调用面，抓取成本是常量级。
- **多模型路由**：我们的模型只做解释层，判定不经过它，路由收益远小于保持确定性。

## 六、与现有不变量的相容性检查

- 不变量 10（阈值只出现一次）：`policy.json` 是 `checks.rs` 的导出物，`check-invariants` 的
  `unique` 继续禁止第二处字面量；生成器与 `checks.rs` 之间加一致性测试（dump 两次逐字相同、
  改阈值 dump 必变）。
- 不变量 5（选择口径唯一）：replay 只对已选中的批次重算，不重新选。
- 不变量 8（基线只在漂移 PR 前进）：replay 输出可作为漂移 PR 的附证，不改基线写入时机。

## 七、做到什么算收尾

1. `policy.json` 进 `web/` 产物与清单，`verify-bundle` 覆盖它；
2. `policy replay` 有两种 policy 的 golden 测试，翻面计数与样例可复核；
3. 门禁：有 `engine.checks` 差异却无 replay 附件时红，且这个门禁在 `just check` 的依赖里；
4. 页面「判定规则」页加一栏「这批用的 policy 指纹」，与 `run.json` 对得上。
