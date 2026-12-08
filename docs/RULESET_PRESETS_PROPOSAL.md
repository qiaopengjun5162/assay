# 预置规则集：设计与落地记录

> 状态：**已实现**（2026-12-03）。核心在 `crates/core/src/checks.rs` 的 `RuleSet`，
> CLI 用 `assay checks --ruleset <id>` 选择。本文保留设计依据与取舍，供后续维护。
> 已有规划见 `ROADMAP.md` §3 与 `docs/QA_POSITIONING_ZH.md` §4.6、D30。

## 1. 为什么需要它

当前检查项写死在 `crates/core/src/checks.rs` 一张表里（10 条，阈值/权重/维度/人话唯一来源）。
好处是确定性——同样输入必给同样答案；代价是**换规则必须改代码重编译**。

用户设想的"我给数据 + 给规则 → 通道处理 → 输出"，规则这一侧目前做不到。
完整的 `checks.yaml`（让用户写表达式）被刻意否决：表达式求值器会引入拼错字段名、未知算子、
配置与代码版本错位等失败，全在确定性路径上（D30）。

**预置规则集**是折中：我们打包几套经过验证的规则组合，用户**选**，不**写**。
既满足"不同场景不同规则"，又不开放任意表达式。

## 2. 与现有设计的关系（关键约束）

| 约束 | 具体要求 |
|---|---|
| 唯一来源 | 规则定义仍只在 `checks.rs`，预置集只是"选哪几条 + 哪些阈值档"的**索引**，不再开第二份规则定义 |
| 确定性 | 选定规则集后，同样输入仍然必给同样答案；规则集本身要版本化、可发布 |
| 冻结产物 | 线上 `web/data.json` 榜单基于当前默认规则集，**任何改动都不能改变它的计数** |
| 前端镜像 | 前端不依赖 core，阈值镜像由 `scripts/check-thresholds.sh` 守；新增档位必须同步 |
| 站点公开 | "尺子本身印出来"（QA §4.2）——每套规则集也要能导出给人看，不能藏在代码里 |

## 3. 方案设计

### 3.1 核心概念：`RuleSet`

```rust
// 概念草图，非最终代码
pub struct RuleSet {
    pub id: &'static str,           // "default" / "strict" / "minimal"
    pub version: &'static str,      // "1"
    pub checks: &'static [&'static Check],  // 引用 checks.rs 里已有的条目
    pub overrides: &'static [ThresholdOverride], // 可选：覆盖某些阈值（仍需同步前端镜像）
}
```

**关键**：`checks` 里是指向现有 `Check` 的引用，**不是复制**。杜绝"两份规则定义漂移"。

### 3.2 三套预置（已实现）

| 规则集 id | 包含 | 面向 | 检查项数 |
|---|---|---|---|
| `default` | 现有 10 条，权重阈值不变 | 榜单 / 现有用户 | 10 |
| `hard-facts` | 机械事实类：三种字段不一致、整列全空、无预览、只有表头 | 只想看客观硬事实 | 6 |
| `completeness` | 完整性 + 规范性：整列全空、空值率、说明过短 | 内容质量自检 | 3 |

`default` 保持字节级不变——这是冻结产物的红线。

### 3.2.1 一处重要的方案收敛：不做 `strict` 的阈值覆盖

提案初稿里 `strict` 是"全 10 条 + 更严阈值（`desc < 20`、`empty > 0.2`）"。**实现时主动放弃了这个设计**，原因不是做不了，是它会破坏本项目最看重的确定性根基：

1. `fires()` 是全项目唯一判定实现，阈值来自全局常量 `DESC_MIN` / `EMPTY_RATE_HIGH`。给某个规则集开阈值覆盖，等于开第二条判定路径——正是 D30 反复防的"多一处实现就多一处漂移"。
2. 检查项的 `title` / `note` 里**写死了**「不足 10 字」「超过 30%」的文案，且有单测钉住文案与常量一致（`prose_quotes_the_constants_it_is_checked_against`）。strict 换了阈值却沿用这些文案，页面就会说出不对的数字——正是 D47 记的那次翻车。
3. 前端 `constants.rs` 有阈值镜像，`check-thresholds.sh` 逐项比对。新增阈值要三处同步，收益是一套"更严但文案对不上"的规则，不值当。

所以最终规则集**只选检查项子集，不改任何阈值、不改任何文案**。要"更严"的用户，用 `hard-facts` / `completeness` 换检查维度；真要新阈值，走"改 `checks.rs` 常量 + 同步前端镜像 + 重跑冻结产物"的正式流程，而不是运行时覆盖。

这个收敛不影响核心诉求——用户设想的"给数据 + 选规则 → 出结果"，靠**选集**已经成立。

### 3.3 落地边界（实际改动）

**动过的地方**：

- `crates/core/src/checks.rs`：新增 `RuleSet` 枚举（用 `Kind` 引用现有项，不复制）、
  `parse` / `as_str` / `contains`、`tally_for(ruleset, facts)`；`tally()` 变成 `tally_for(Default)` 的薄包装；
- `crates/cli/src/main.rs` + `commands.rs`：`checks` 子命令加 `--ruleset <id>`，默认 `default`，
  未知值报错而非静默回退；
- `crates/cli/src/term.rs`：按规则集输出，JSON 每行带 `ruleset` 字段（防止调用方把子集当全表）。

**明确没动**：

- 没碰 `crates/web/src/constants.rs`、没碰 `check-thresholds.sh`——没有新阈值要同步；
- 没碰 `checks.rs` 里的 `ALL` / `fires()` / 任何常量、文案——判定逻辑一处实现不变；
- 没碰 `web/data.json`、报告、证据包、定理——冻结产物零改动（`git diff web/` 为空，500/500 证据复核通过）。

### 3.4 验证结果（已执行）

1. 单元测试：core 21 条 checks 测试全过；新增 4 条锁住 default 等价、解析严格、选集真的改变统计、`tally()` 行为不变。
2. 冻结产物门禁：`shipped_data_json_checks_match_registry` 绿；`verify-evidence` 500/500 一致。
3. 端到端：同一份 fixture 上 `default` 10 条 / `hard-facts` 6 条 / `completeness` 3 条检查项，
   未知规则集 `checks.yaml` 正确报错。
4. 编译门禁：`cargo fmt` / `clippy -D warnings` / 全量单测全绿。

## 4. 成本与风险

- **实际改动量**：4 个源码文件（core 的规则集定义 + CLI 三处接线），新增 4 条单测，未引入新依赖。
- **已消除的风险**：不做阈值覆盖 → 不动前端镜像、不动文案、不碰冻结产物，D30/D47 的坑一个没踩。
- **仍需人工判断的地方**：`hard-facts` / `completeness` 各保留哪些项，是产品口径而非技术问题；
  真有外部用户反馈时再调整，调整只改 `RuleSet::kinds()` 一处，不动判定实现。

## 5. 后续扩展的入口

- **加一套规则集**：在 `RuleSet` 枚举加变体、`as_str` / `parse` / `kinds` 各加一支，补一条单测。
- **要新阈值**：走正式流程——改 `checks.rs` 常量 + 同步 `crates/web/src/constants.rs` 镜像 +
  更新 title/note 文案 + 重跑冻结产物。**不要**在规则集里做运行时阈值覆盖（理由见 3.2.1）。
- **要真正的自定义规则**：那是个新项目（表达式求值器 + 版本化 + 失败面管理），
  D30 的结论没变——等真有外部作者提需求时再立项，别在确定性路径上试水。

## 6. 用户可见用法

```bash
assay checks --items out/items.jsonl --catalog out/catalog_snapshot.json              # default，10 条
assay checks --ruleset hard-facts  --items out/items.jsonl --catalog out/catalog_snapshot.json
assay checks --ruleset completeness --items out/items.jsonl --catalog out/catalog_snapshot.json
assay checks --ruleset hard-facts --json --items out/items.jsonl                       # JSON 带 ruleset 字段
```

换规则集不影响评分与排名——它改变的是"这次检查看哪几项"，不是"同一批数据排出不同名次"。
线上榜单始终用 `default`，与 10,767 条定理和 500 份证据同一口径。
