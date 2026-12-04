# AI 解读评测台提案（实现说明）

> 状态：**已实现**（2026-12-04）。本文先记 purpose / goal / approach 与边界，
> 实现完成后补上命令与验证结果。这是视频 B 档「AI 两阶段流程」唯一的剩余项：
> 护栏（`guard::check`）早就落进生产，但一直没有一个独立工具可以**批量量一段 AI 输出**，
> 并把量法本身钉住。

## 1. Purpose（为什么做）

`QA_POSITIONING_ZH.md` §7 已写明定位：**不是让 AI 算结果再对比**（那会污染「模型远离算数」的根基），
而是**拿 AI 当被测对象、用同一把尺子量它**。

现在的状态有一处不对称：

- 生产时（`explain`）每写一条解读，都用 `guard::check` 逐数字核对，不合格重写、再不合格标 `rejected`；
- 但你手上拿到一段**别人写的**解读文本，没有一个工具能回答「按我们的尺子，这句合格吗、哪几个数字越界了」。

没有这个工具，「模型写得好不好」只能靠人肉看，或者改提示词后整批重跑 `explain`（要调模型、要 key、要几分钟）。
评测台把这个能力变成一条离线命令：**给一组文本 + 事实，秒级给出判定与失败原因分布**。

## 2. Goal（做到什么）

1. 一条命令 `assay eval` 离线读 `explanations.json`，用**与生产完全同一把尺子**重判每条，输出：
   - 通过 / 拒绝 / 错误三档计数；
   - 失败原因分布：数字越界、引用超量（>3）、截断、空输出；
   - 每条的逐项判定（可选 `--json`，供脚本消费）。
2. **不调用模型、不触网、不读 key**——评测的是「已有文本」，不是「重新生成」。
3. **不碰判定内核、不碰冻结产物**：`guard::check` / `dataset_facts` / `is_complete` 一个数都不改；
   `web/` 下的榜单、证据、证明、报告一字不动；`just check` 的产物门禁照旧全绿。

## 3. Approach（怎么做）

### 3.1 先抽公共函数，杜绝第二把尺子

生产路径里三件事散在 `explain.rs` / `aggregate.rs` / `guard.rs`，评测台要复用，不能抄：

| 判定环节 | 现成函数 | 处理 |
|---|---|---|
| 事实字典（模型能看到哪些数） | `guard::dataset_facts` | 已公开，直接复用 |
| 部门名 / 滞后天数怎么取 | `explain` 内联 + `aggregate::lag_days/load_catalog` | 抽 `facts_for(d, &lags)` 到 `explain.rs` 公开，`explain` 与 `eval` 都调它 |
| 文本是否写完整（截断） | `explain::is_complete`（私有） | 提为 `pub`，评测台直接调 |
| 数字护栏（唯一判定） | `guard::check` | 已公开，直接复用 |

抽取是**纯搬运**：`explain` 的行为逐字不变，加一个单测断言「抽前抽后同一份 facts」。
任何一处改了阈值，生产与评测台一起变，不存在「两套口径各自漂移」。

### 3.2 core 新增 `eval` 模块（纯函数层）

```
EvalInput  { id, name, text, status }        // 从 explanations.json 映射
FactsMap   HashMap<String, Vec<(&'static str, String)>>
Verdict    Pass | IllegalNumber(Vec<String>) | TooManyNumbers(usize) | Truncated | Empty | Error(String)
EvalRow    { id, name, recorded, verdict }
EvalReport { total, pass, rejected, error, by_reason: BTreeMap<String,usize>, rows }
```

判定顺序与生产 `run_one_with` **严格一致**（先看空、再看完整、最后过护栏），
顺序写反会把「截断且越界」的文本算成不同类别，失败分布就对不上。

`eval::evaluate(inputs, facts_map) -> EvalReport` 是纯函数，不读文件、不调模型，单测可完全注入。

### 3.3 CLI 挂 `assay eval`

```
assay eval [--file <explanations.json>] [--items <items.jsonl>] [--catalog <catalog_snapshot.json>] [--json]
```

默认从 `--out`（`out-full`）拼路径，与其余子命令一致。逐条按 id 查 facts；
id 查不到（例如换了一批数据）算 `Error`，不静默跳过——与 `verify-evidence` 的严格口径一致。

### 3.4 不进 `just check`，不设阈值门禁

与性能基线同一判断：评测台的通过率会随模型、提示词、样本批次变化，
把它设成 CI 的硬门禁只会制造假红（今天 500/500，换个模型就掉到 480/500，不代表退化）。
定位是**按需运行的分析工具**，结果进 JSON 供人判断，不进阻断链路。

## 4. 边界与取舍

- **不评「说得好不好」**：只评「数字有没有越界、文本有没有写完整」。文笔、语气、是否有洞察，不评——
  那正是「能算才算」原则里算不了的部分，明确写「不评价」。
- **不重新生成**：要对比新模型，先跑 `assay explain` 产出新 `explanations.json`，再用 `assay eval` 量。
  两步分开，生成与判定不耦合，避免「既当运动员又当裁判」。
- **不开放自定义规则**：和预置规则集（D30）同一取舍，判定实现只有 `guard::check` 一处。
- **不做 Web 页面**：CLI 足够；页面加入口意味着前端要镜像判定逻辑，破坏「尺子只有一处」。

## 5. 验证规约

1. **纯函数单测**：六类 verdict 全覆盖；判定顺序（空→完整→护栏）钉住；`--json` 字段稳定。
2. **一致性单测**：`facts_for` 抽取前后同一输入产出同一 facts；`explain` 现有测试全绿。
3. **变异门禁**：`eval.rs` 纳入 `.cargo/mutants.toml` 的 `examine_globs`（它是判定逻辑，
   漏掉和 `guard` / `checks` 一样危险）。首轮实测 33 个变异体有 6 条存活，全是测试缺口：
   `Verdict::detail` 四类返回值没有逐类断言、`agrees_with_recorded` 的 `&&` 边界没有交叉用例。
   **补测试杀死，不放进白名单**——白名单是给「等价变异 / 只能靠超时」用的，测试缺口不是豁免理由。
4. **冻结产物零改动**：`verify-evidence` 500/500、`verify-reports` 500/500、`verify-bundle` 一致。
5. **门禁全绿**：`just check` + `just clippy-wasm`。
6. **实测**：对入库 500 条解读跑一遍，记录结果与耗时；若与 `explanations.json` 里的 `passed/total`
   一致，写进 QA 文档作为「同一把尺子」的实证。
