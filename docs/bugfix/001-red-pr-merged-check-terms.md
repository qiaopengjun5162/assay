# 001 · #281 带着红的 CI 合入主干

## 现象

2026-12-06 13:20（北京时间 21:20），PR #281「feat(web): W046 证明与数据互跳」合入
`refactor/raw-table`。合入时它的检查结果是：

```
rust · fmt / clippy / test / deny   FAILURE
docs · Markdown lint                CANCELLED
msrv / changes / rule-parity / 密钥扫描 / commits / mutants · 分片 0-7 / mutants · 判定
                                    CANCELLED
```

合并动作本身没报错，`gh pr merge` 只回答「有没有冲突」。40 分钟后，本地跑
`just check` 在 `check-terms` 停下：

```
crates/web/src/views/proof_links.rs:31: 「榜单」→ 改成 数据集目录 / 目录条目
```

红是怎么来的到此才被看见——它已经躺在主干上了。

## 影响面

- 主干上有 40 分钟跑不出绿门禁，期间任何从主干同步的分支都带着这条红。
- 更糟的是「绿」这个词开始失去意义：本地跑绿会撞上主干的红，看起来像自己的改动坏了。
- 未出仓库：主干不自动发布，`main` 上的线上站点未受影响。

## 根因

不是门禁漏扫。`scripts/check-terms.py`（2026-12-10 已搬进 `crates/gates/src/terms.rs`，见 D134）
的扫描范围明确包含 `crates/**/*.rs` 的字符串
字面量，`proof_links.rs` 在范围内；字符串是更早的 `f796314`（模块骨架重构）搬进
`views/` 时带来的，那次同样没有把这条红当阻塞。

真正的原因在合并这一步：**没有任何环节读 checks**。单人仓库里合 PR 就是一条
`gh pr merge`，它的判断依据只有 `mergeable`。CANCELLED 尤其骗人——它不是「没意见」，
是「没跑完」，而在 GitHub 的 UI 上两者都是一片灰。

## 修复

1. `crates/web/src/views/proof_links.rs`：`NO_PROOF_COPY` 里的「榜单」改成「数据集目录」
   （`2a13891`）。改说法，不给门禁开豁免。
2. `scripts/merge-guard.sh`：合并前读 `statusCheckRollup` 与 `mergeable`，七类情况一律拦下
   （FAILURE / CANCELLED / 还在跑 / 一个 check 都没有 / CONFLICTING / UNKNOWN / 草稿，
   外加 base 不是开发主干）。
3. `Justfile`：`just pr-ready N` 调它；`merge-guard-selftest` 挂进 `just check`。

## 防复发

- `just check` 里新增 `merge-guard-selftest`（九组输入，七组必须红，干净 PR 不误杀）。
- `scripts/gate-negative.sh` 的覆盖登记表新增一行，`--coverage` 会核对它还在不在。
- 纪律写进 `docs/START_HERE_ZH.md` 第 5 节第 ⑧ 步：合之前跑 `just pr-ready N`。
- 明知红要合，必须 `--force "理由"`，理由写进 PR 评论。

## 证据

- PR #281：`mergeCommit ec5f8f1`，检查结果见 `gh pr view 281 --json statusCheckRollup`。
- 修复提交 `2a13891`；门禁 `scripts/merge-guard.sh` 自测输出
  「自测通过：该拦的七类都拦下，干净 PR 不误杀」。

## 同日复发（#285）

修完本条不到两小时，PR #285（W031 分面筛选）又在 `rust · fmt / clippy / test / deny`
为 FAILURE、八个 mutants 分片还在跑的情况下被合入。这次合并用的是 merge commit 而不是
squash，合并后那一轮 CI 反而绿了——所以 PR 级那口红是瞬时的（**推理**：同一分支上三次
push 的 run 有两次是 cancelled，失败很可能来自被取消那轮的残留或当时盘满，
日志在写这条时还取不到，标未验证）。

复发说明一件事：**门禁存在 ≠ 门禁被走**。`just pr-ready` 只写了一处文档，没人念就不生效。
下一步要么把它挂进合并动作本身（`gh` alias / shell 函数），要么在 PR 模板顶部要求贴
`just pr-ready` 的输出——光有脚本，纪律还是靠记性。
