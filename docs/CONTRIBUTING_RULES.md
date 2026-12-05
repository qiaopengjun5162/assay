# 加一条检查项：六步，每步都有人守门

> 写给下一轮改规则的人（也包括三个月后的我）。
>
> 新规则最容易烂在「半条」上：阈值改了、判定没加；判定加了、正反例没写；
> 正反例写了、默认规则集没带它——线上永远不跑，而页面上它还在列表里。
> 这六步的每一步都对应一条**会红的**检查，不是「建议」。
>
> 演练记录见第 8 节：真的按这份清单加过一条 `desc-missing` 规则，
> 每一步漏掉时哪条测试红、报了什么，都抄在下面。演练后已回滚。

## 0. 先想清楚三件事

1. **它判的是什么事实？** 一句话说不清就别加。检查项只输出「命中 / 未命中」，
   不输出「质量好不好」。
2. **事实从哪来？** 只能来自 `Facts`（`checks.rs` 里唯一的取事实入口）。
   如果要在 `Facts` 里加字段，先问：现有字段能不能表达？能表达就别加。
3. **命中之后算多少分？** `Fixed`（命中即加 `weight`）、`Slope`（按连续量计）、
   `Annotate`（只标注，不进问题分）。选错这一类，页面上的「这一行值多少分」
   就会和真实计分不一致，而且**不会报错**（D47）。

## 第 1 步：登记表 + 判定分支

改 `crates/core/src/checks.rs`：

- `ALL` 末尾加一条 `Check { id, title, dim, weight, note, kind, rule }`
- `Kind` 加一个变体
- **两处** `match` 各补一支：生产的 `fires_core`（`checks.rs:463`）和
  测试里的参照实现 `legacy_fires`（`checks.rs:677` 附近，重构前的分支原样保留）

**守门人**：`cargo build -p assay-core` → 漏了任何一处是编译错误
`E0004: non-exhaustive patterns`。这是硬门禁，绕不过去。

> 为什么测试里那份参照实现也要改：它是「重构前后行为逐位相同」的对照物，
> 不跟着改，`pure_core_matches_legacy_branches` 会拿旧行为比新行为，永远不一致。

## 第 2 步：正例 + 反例

在 `rule_cases()` 里为这条 id 写**两行**：一行 `want=true`、一行 `want=false`。

**守门人**：`cargo test -p assay-core --lib every_rule_has_a_positive_and_a_negative_case`
→ 缺正例时报「只验『不误报』会漏掉整条规则从不触发」，缺反例时报
「只验『该报就报』等于没测边界」。

## 第 3 步：进默认规则集

`RuleSet` 的 `default` 是一张显式 id 列表（不是「ALL 里全都有」）。
新 id 不加进去，线上跑批就不会执行这条规则——页面却仍然列着它。

**守门人**：`cargo test -p assay-core --lib default_ruleset_is_the_whole_table`
→ 报 `default` 与 `ALL` 的 id 集合不一致。

## 第 4 步：权重与一句话口径

- 新增权重常量（如 `W_DESC_MISSING`），不要写裸数字
- 更新 `thresholds_are_the_documented_values` 里的权重和期望值
- `note` 要能解释「为什么是这个权重 / 为什么不计分 / 阈值多少」

**守门人**：`cargo test -p assay-core --lib thresholds_are_the_documented_values`
→ 权重和变了但期望值没改就红；`rule_weight_and_prose_agree` 再查一遍
`Fixed` 必须权重 >0、`Annotate` 必须权重 =0（防止「加 0 分」被印成「只标注」）。

## 第 5 步：计数独立

`tally()` 的数会进产物与页面。`tally_counts_each_check_independently` 逐条
构造「只命中这一项」的数据，确认计数不串。

**守门人**：`cargo test -p assay-core --lib tally_counts_each_check_independently`
→ 新规则没在这个测试的期望表里，数目对不上就红。

## 第 6 步：产物与文案

1. 重跑 `export`，让 `web/data.json` 的 `checks` 段带上新 id
2. 改文档里的「N 条检查项」（`README`、`docs/RULER_DEMO_ZH.md`、
   `docs/DATA_COMPLIANCE_2026-12-05.md`、`docs/RULESET_PRESETS_PROPOSAL.md` 等）

**守门人**：`cargo test -p assay-core --test artifact_parity shipped_data_json_checks_match_registry`
→ 入库的 `web/data.json` 与 `checks::ALL` 的 id/顺序不一致就红，报
「产物没重跑」。文档里的数字靠 `bash scripts/check-doc-facts.sh` 与人工 review。

## 附：新判定**模块**（新文件）额外一步

如果新规则带来了新文件（比如新的解析器），必须把它登记进
`.cargo/mutants.toml` 的 `examine_globs`。`scripts/check-mutants.sh` 会核对
「`crates/core/src` 下每个文件都已被显式决定」，不登记直接红（D62）。
**改 `checks.rs` 本身不需要**：它已经在名单里。

## 8. 演练记录（2026-12-05，已回滚）

按上面六步加了一条 `desc-missing`（说明完全为空，与「说明过短」分开），
然后故意漏步，记录谁先红：

| 漏掉哪一步 | 结果 |
|---|---|
| 漏第 1 步的任一 `match` 分支 | 编译失败：`E0004: non-exhaustive patterns: checks::Kind::DescMissing not covered`（第一次演练只补了生产那一处，就死在这里） |
| 漏第 2 步 | `every_rule_has_a_positive_and_a_negative_case` 红：`desc-missing 没有正例：只验「不误报」会漏掉整条规则从不触发` |
| 漏第 3 步 | `default_ruleset_is_the_whole_table` 红（这条最容易漏，因为规则「能跑」，只是默认不跑） |
| 漏第 4 步 | `thresholds_are_the_documented_values` 红（权重和从 12 变 13） |
| 漏第 5 步 | `tally_counts_each_check_independently` 红 |
| 漏第 6 步 | `shipped_data_json_checks_match_registry` 红；文档数字靠 review |

**演练结论**：六步里五步有机器守门，只有第 6 步的「文档数字」需要人盯——
所以第 6 步写了两件事（产物 + 文案），产物那半是有门禁的，文案那半没有。
这条差距记在这里，不做假承诺。
