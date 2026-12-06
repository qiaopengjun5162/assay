# 004 · 两道门禁在同一棵树上并发跑，互相替对方造假失败

## 现象

2026-12-06 深夜，四个 agent 在主工作树里各跑一次 `just check`。`gate-negative` 报：

```
  check-doc-facts          rc=0, 期望 1       FAIL
  check-arch               rc=0, 期望 1       FAIL
  24 通过 / 2 失败
有门禁对破坏没有反应，或者有门禁没登记覆盖方式——别信它。
```

两条都被说成「对破坏没有反应」。同一个脚本单跑，26 通过 / 0 失败。
三个 agent 各自独立报告了同一现象，并且都描述成「等对方跑完就绿了」。

## 影响面

- 并行窗口里几乎必红，且红的样子专门骗人：它指控的是**门禁坏了**，实际是工作树被抢。
- 每次误判都要重跑一整轮（3–8 分钟），并发越多人越容易撞。
- 最坏的影响不是慢，是「gate-negative 又假红」变成常识以后，真红也被当成假红。

## 根因

`gate-negative` 造坏样本的方式是：备份真实文件 → 改坏 → 跑门禁 → 还原。改的是
**工作树里共享的路径**（`ARCHITECTURE.md`、`docs/SUBMISSION.md`、`crates/core/src/lib.rs` 等）。

两个人同时跑：

1. A 备份 `ARCHITECTURE.md`（原始内容），B 也备份（如果 B 晚一步，拍到的是 A 改坏的版本）；
2. A 跑完还原成原始，B 此刻还在等自己的门禁输出；
3. B 那一步读到的是已经还原过的文件 → 门禁不红 → 判定「对破坏没有反应」。

`core/lib.rs` 的 `_gate_negative_probe` 残留也是同一原因：一方被中断，另一方替它还原。

## 修复

`scripts/gate-negative.sh` 开头加 `mkdir` 互斥锁（`$ROOT/.git/assay-gate-negative.lock`）：

- 锁里写 PID，持有者进程不在了就当陈旧锁收走（`kill -0` 探活），不会因为一次 Ctrl-C 永久堵死；
- 正常等待上限 `ASSAY_GATE_LOCK_TIMEOUT`（默认 600 秒），超时退 **2**（环境问题），
  不是 1——超时不是「门禁坏了」；
- `trap` 一并删锁，异常退出也不留。

锁按仓库根算，所以不同 worktree 各有一把，互不排队（它们的文件本来就不共享）。

## 防复发

- 锁在造坏样本之前拿，覆盖全部改文件的门禁用例；后加的用例自动受保护（不需要记得加锁）。
- 等待时第一行就打印「等待另一份 gate-negative 让出工作树（pid N）」，
  看到这行就知道是排队不是卡死。
- **别在门禁跑着的时候改工作树里的文件**：`restore_all` 会把备份照原样盖回去，
  备份是在你改之前拍的，于是你的编辑静默消失（本轮编辑 `START_HERE_ZH.md` 就是这样丢的，
  改完不留痕、不留冲突提示）。重新编辑前先看 `pgrep -f 'just check'` 是否为空。
- 自动化不了的：锁只保护 `gate-negative` 自己，其他并发（编译抢 CPU 让墙钟用例超时、
  `taplo fmt` 扫到别人的 TOML）还得靠空窗期重跑，见事故 003。

## 证据

- 失败输出：`check-doc-facts rc=0, 期望 1 FAIL` / `check-arch rc=0, 期望 1 FAIL` /
  `24 通过 / 2 失败`。
- 空窗期单跑：`26 通过 / 0 失败`。
- 三个并行 agent 的独立报告：`deleg_21fa0019/task-1.log`、`task-2.log` 的「踩到的坑」段。
- 锁的实测（修复后）：先占锁 8 秒再放，被测那一份的第一行是
  「等待另一份 gate-negative 让出工作树（pid 14682）…」，锁释放后自己跑完
  `26 通过 / 0 失败`、末行「每道门禁都真的会红，且没有一道漏登记」；
  同一份脚本并发两份（间隔 1 秒）也是 26/0 对 26/0。
- 陈旧锁：锁内 PID 指向已退出进程时被自动收走（`kill -0` 探活），不会永久堵死。

## 补记（当晚 00:16）：锁本身在链接工作树里把每个人都堵了

修复上线后，凡是 `git worktree add vendor/wt-*` 起来的工作树（本项目常规做法，
最多同时开四个），`gate-negative` 一律等满 600 秒后 `exit 2`，输出还是那句
「等待另一份 gate-negative 让出工作树（**pid ?**）」。

根因不在并发，在锁的路径：链接工作树里 `$ROOT/.git` 是一个 66 字节的**文件**
（内容是 `gitdir: …/worktrees/wt-w033`），`mkdir "$ROOT/.git/assay-gate-negative.lock"`
每次都 ENOTDIR 失败；而 `mkdir` 失败在原逻辑里**只可能**意味着「有人持有锁」，
于是每 2 秒重试一次，直到超时。`pid ?` 就是提示——那条路径里永远读不到 `pid`
文件。

判据：`ls -ld .git` 印出文件而不是目录，`ls .git/assay-…` 报 `Not a directory`。

改法：锁放 `git rev-parse --absolute-git-dir` 里。主树仍是 `$ROOT/.git`（行为不变），
链接工作树拿到的是 `.git/worktrees/<name>`——既是真目录，也天然按工作树分开记锁。
实测（`vendor/wt-lock`）：acquire 印出
`/Users/…/.git/worktrees/wt-lock/assay-gate-negative.lock`，写入 PID 正常。

教训与 004 正文同源：**「等锁」和「锁路径根本建不出来」长得一模一样**，
而后者每 2 秒重试、600 秒放弃、还印一个空 PID，读起来就像有人在跑。
一条失败信息只有一种解释时，环境里的第二种解释就会伪装成它。
