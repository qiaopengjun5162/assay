# 010 · 第一页写着前端任务图「100 / 100，剩 0 项」，真值 91 / 100

## 现象

`docs/START_HERE_ZH.md` 是给「第一次打开这个仓库的 AI」的第一页。第 17 行写着：

```
> 上面这行是**后端任务图**（T001–T100）的计数。前端另有 100 项任务图（W001–W100，
> `tasks/web_task_graph.json`），当前 100 / 100，剩 0 项，……
```

而 `tasks/web_task_graph.json` 的真值是：

```
$ python3 scripts/web-task-graph.py --status
任务 100，已完成 91，待办 9，波次深度 11
```

九个未完成项全是 `doing`：W034 虚拟滚动 / W042 样例表渲染器 / W050 规则页阈值并排 /
W057 热力矩阵 / W058 瀑布图 / W059 散点图 / W060 每张图等价表格 / W061 提示框 /
W070 章节滚动导航。

同一时刻 `just check` 是绿的：`python3 scripts/web-task-graph.py --check` 退出 0，
`python3 scripts/task-graph.py --check` 退出 0。

## 影响面

- 失真的范围是**内部进度认知**：读第一页的 agent 会认为前端展示改造已经收完，
  于是不会再去看那九个 `doing`，也不会去核「标 done 的那些是不是真有页面产出」。
- **未出仓库**：实测 `README.md` / `docs/SUBMISSION.md` / `docs/PITCH*.md` /
  `docs/USER_GUIDE_ZH.md` / `docs/FINAL_SPEC_ZH.md` 里零处引用前端任务图的数字，
  对外口径没有引用过这个数。
- 但它把 `docs/bugfix/008` 的结论前提弄坏了。008 的「影响面」写的是：

  > `START_HERE_ZH.md:13` 那行「完成 100 / 100」是**后端任务图**（T001–T100）的计数，
  > 第 16 行紧接着写明「前端另有 100 项任务图（W001–W100）」**但不给它的完成数**。

  写 008 的时候那里确实没有前端完成数；后来有人补了一句「当前 100 / 100，剩 0 项」，
  补的是**手抄的**，而没有任何门禁核它——于是 008 的分析前提在无人察觉的情况下失效了。

## 根因

三层，缺任何一层都拦不住：

1. **那行数字不在任何生成块里。** `docs/START_HERE_ZH.md` 有两段进度：后端那段在
   `PROGRESS:BEGIN/END` 生成块内，由 `scripts/task-graph.py --sync` 写、`--check` 比对；
   前端那行是**手写的散文**，落在两个脚本的视野之外。
2. **`web-task-graph.py --check` 只比对 `docs/WEB_TASK_GRAPH_100.md`。** 它对
   `START_HERE_ZH.md` 一无所知，所以那行错了它也绿。
3. **`task-graph-web` 不在 `just check` 的 `gates` 里。** Justfile 给的理由是
   「把它塞进每次提交的门禁只会让人绕过整条闸门」——这条理由属于 `just mutants`
   （比其余门禁慢两个数量级），这里不成立：本配方不联网不编译，实测亚秒级。
   不进闸门 + 全仓零引用（`grep -rn task-graph-web` 只在 Justfile 里命中一次），
   等于这道门禁**从来没被跑过**。

另有一处独立的小假绿：`scripts/task-graph.py` 的 `--status` 分支先算了
`errors = validate(doc)`，却**不看 `errors` 就 `return 0`**。图本身不合法时
（任务数不是 100、ID 缺号、依赖成环、同波撞文件）分母已经不对，`--status` 照样报绿。

## 修复

- `scripts/web-task-graph.py`：加 `FIRST` / `FBEGIN` / `FEND` 与 `progress_block()`，
  口径与 `--status` 同源（同一次 `validate` 的结果）；`--sync` 写进
  `docs/START_HERE_ZH.md`，`--check` 比对它——**缺标记 = 红**（有人把生成块换成了手写）、
  **过期 = 红**（手抄错一位）。`swap()` 与 `doc_with_block()` 合并成一份实现。
- `docs/START_HERE_ZH.md`：手写那行换成 `WEBPROGRESS` 生成块，解释段改成
  「两块都由各自的脚本生成、逐字对齐 `tasks/*.json`，手改即红」。
- `Justfile`：`task-graph-web` 进 `gates`（56 项）；注释里写清原来那条理由错在哪、
  是怎么被实测推翻的。
- `scripts/task-graph.py`：`--status` 遇到 `errors` 非空时把错误打到 stderr 并 `return 1`，
  不再给错数字背书。
- `scripts/gate-negative.sh`：登记表加 `task-graph-web|local|…`，补两个负向探针
  ⑩c（手改数字）/ ⑩d（整块换成手写）。

## 防复发

- `just check` 的 `task-graph-web`：现在它核三样——`tasks/web_task_graph.json` 自身、
  `docs/WEB_TASK_GRAPH_100.md` 生成块、`docs/START_HERE_ZH.md` 的 `WEBPROGRESS` 生成块。
- 负向探针在 `scripts/gate-negative.sh`：⑩c 断言「前端进度块已过期」、⑩d 断言「缺少标记」，
  两者都要求退出码 1。**只验过期不验缺失不够**：把整块删掉写一句话，过期检查就再也看不到它——
  而那正是本事故的真实成因。
- 覆盖对账：gates 56 项 ↔ 登记表 56 项，逐名对齐（`gate-negative.sh --coverage` 守双向，
  少登或多登都红）。
- 为什么这一类还会再犯：任何「文档里出现一个可由命令算出的数字」的位置，都要问一句
  「哪道门禁核它」。`PROGRESS.md:25` 已经用「本表不抄百分比」躲过同一个坑，
  `START_HERE_ZH.md` 这一行漏了——**先例不能自动推广到每一个新位置**，
  所以判据交给 `gate-negative.sh` 的覆盖对账，而不是靠人记得。

## 证据

实测（`vendor/wt-judge`，分支 `feat/judge-crate`）：

```
$ python3 scripts/web-task-graph.py --check      # 修复前
任务图一致：100 项，波次深度 11                 # 绿，而 START_HERE_ZH.md:17 是错的

# 修复后三种破坏形态
① 手改前端进度数字（99 / 100）→ rc=1
   docs/START_HERE_ZH.md 的前端进度块已过期：跑 python3 scripts/web-task-graph.py --sync
② 整块换成手写（缺标记）→ rc=1
   docs/START_HERE_ZH.md 里缺少标记：<!-- WEBPROGRESS:BEGIN … -->
③ WEB_TASK_GRAPH_100.md 过期 → rc=1
   文档过期：跑 python3 scripts/web-task-graph.py --sync
④ 还原后 → rc=0

$ python3 scripts/task-graph.py --status        # 图少一项时
任务图不合法，下面的进度不可信：
  ✗ 任务数必须是 100，当前 99
  ✗ ID 缺号：T100
rc=1
```

静态对账：`gates` 56 项 / 登记表 56 项，差集两边都是空。

未验证：`gate-negative.sh` 全量（26 用例）没在本 worktree 跑——它前置要求
`target/release/assay`，而本轮只改了脚本与文档。⑩c / ⑩d 两个探针的**判据**
（退出码 + 日志关键字）已按 `run_expect` 的同一口径单独实测过，等价。
