# 002 · 磁盘打满被当成门禁失败

## 现象

2026-12-06 晚，`.worktrees/w056` 里跑 `just check`，第 24 项 `gate-negative` 连报：

```
/var/folders/.../bundle-missing: No space left on device
备份失败：crates/web/src/constants.rs
error: recipe `gate-negative` failed on line 161 with exit code 2
[24/42] 6.6s   fail  gate-negative
```

门禁自己的名字还在屏幕上，读者第一反应是「这道门禁红了」。真实情况是**机器写不出文件**：
`gate-negative` 靠复制产物造坏样本，盘满就没得复制。

当时 `df -h /System/Volumes/Data`：926G 盘只剩 1.9G，容量 100%。

## 影响面

- 跑批中途失败，但不落产物、不落日志，`bundle-missing.log` 都没写出来，事后只能靠屏幕。
- 判定方向被带偏：盘满会同时弄红好几道互不相干的门禁，看着像大面积回归。
- 未影响已入库产物：仓库里的文件都在，写不进去而已。

## 根因

二十多个并行 worktree 各自一份 `target/`。实测分布（`du -sh` 排序）：

```
25G   target（主工作树）
60G   vendor/*/target + .worktrees/*/target（22 份）
```

`vendor/` 与 `.worktrees/` 是并行协作的产物，本身不入库，但**它们里面的 `target/`
不会被任何东西回收**：worktree 用完就闲置，编译产物留着，越攒越多，直到盘满。

## 修复

1. 删掉全部 `vendor/*/target` 与已合并分支的 `.worktrees/*/target`，
   合并完的 worktree 直接 `git worktree remove`。释放 61G（1.9G → 61G 可用）。
2. `AGENTS.md` 新增「跑批前先看磁盘」与收尾清理条款：`target/` 永远可重建，
   `web/`、`web/evidence/`、`out-full/` 不可重建。

## 防复发

自动化不了（清理时机取决于机器状态，与改动无关），所以写成流程条款由人守：

- 长跑 / 全量门禁之前先 `df -h /System/Volumes/Data`，可用低于 10G 先清。
- 合并完的 worktree 立刻 `git worktree remove`，不留闲置 checkout。
- 判「门禁红了」之前先看一眼错误行：`No space left on device` / `Connection refused`
  这类是环境，不是判据。

**推理但未验证**：`gate-negative` 失败时会先删临时目录再回报，盘满时连清理都可能失败，
所以它的退出码 2 与「产物坏了」的退出码 1 在宿主机层可以混起来。要证实用一次受控填盘
（`mkfile` 占满）复现，还没做。

## 证据

- 原始输出：`[24/42] 6.6s / 预算 90s fail gate-negative`，`error: recipe 'gate-negative'
  failed on line 161 with exit code 2`。
- 清理前后 `df -h`：`1.9Gi Avail / 100%` → `61Gi Avail / 94%`。
