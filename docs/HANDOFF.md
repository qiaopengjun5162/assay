# HANDOFF — 接手须知

> 给接手的 AI 或开发者。读完这份再动代码，能省掉大部分返工。
> 最后更新：2026-12-08（分支 `feat/full-refresh-1207` 已合入主干 `3a61c87b`（#361 换批）并同步到 `main`；当前 release 0.2.25）
>
> 这份文档的规矩：**过期的话不删，标日期和取代者**。删掉的是踩过的坑，
> 后来的人会照着旧结论再踩一次。

## 0. 项目位置

```
/Users/qiaopengjun/Code/Rust/assay
```

远程：`https://github.com/qiaopengjun5162/assay`

## 1. 当前状态（重要）

`main` 就是全 Rust 版本，已合并并上线（2026-11-15）。没有并行的旧版分支了。

已经验证过的事（不要重复怀疑，除非你有新证据）：

- `just check` **全绿**：fmt / clippy core+cli / typos / 单测 + doctest / cargo-deny /
  证据·报告·证明·产物清单四道复核 / **每道门禁的负向自测** / 不变量对齐 / 架构边界 /
  文档口径六类（links · style · help-docs · readme · cli-json · terms · claims）。
  具体条数与配方名以 Justfile 的 `gates` 变量为准（`check` 只是把它交给计时脚本），**别抄进文档**。
  （2026-11-20 这里写的是「fmt / clippy / 单测」三项，早已不是；日期见文首。）
- `just clippy-wasm` 全绿
- 口径对齐：用旧 `out-full/items.jsonl` 重算，`summary.json` 标量与 **2,500 个部门全部一致**
- 证明对齐：498 个可证数据集的 **SHA-256 与顺序全部一致**，`lean` PASS，10,767 条定理，45.6 秒
- 导出对齐：500 条、前 200 条关键字段 0 差异
- 前端：WASM 实测数据集目录 500 行、搜索过滤、详情六维、AI 解读、证据包、证明页 PASS、浏览器返回正常
- 检查项：`assay checks --items out-full/items.jsonl` 出 10 条（GB/T 36344 六维里五维，
  **准确性 0 条**——缺的是对照物，不是「留白」，见 `docs/BOUNDARIES_ZH.md`）
- 门禁有效性：`just gate-negative` **35 通过 / 0 失败**，并对 `just check` 的 64 道门禁
  逐道做覆盖对账（每道门禁必须登记「怎么证明它会红」，少登一道、多登一道都红）。
  （2026-11-20 这里写的是「11/11」；12-05 用例翻倍，并把覆盖对账做成了硬约束。）
  正向基线过；改证据 1 字节、删 1 份证据、改一位字节区间、改报告 SHA、证明塞 `sorry`、正文数字改错、
  删掉数字出处、改坏一条 doctest 后，各门禁均退出 1；`tamper` 自身退出 0
  （Lean 内核退出 1）、`drift` 三态 0/1/2 语义正确。全在临时副本上做，不碰冻结产物。
- 版本：**这里不写死 `latest`**。查 `gh release view --json tagName`；
  仓库里的版本源是 `.release-please-version`（2026-12-05 为 `0.2.16`）。
- 任务图：`tasks/task_graph.json` **100/100 done**（`python3 scripts/task-graph.py --status` 看现状；
  2026-12-06 实测：100 完成 / 0 待办 / 0 受阻）。
  先前记的三件「验收达标、实质未到位」现只剩两件，清单在
  `docs/START_HERE_ZH.md` 第 4 节 A 表：T075（曲线仍只有 1 个点）、
  T093（仍无真实第三方复算记录）。T003 已随第二平台改走 hzdata 落地（见 D105）。
  先前那 4 项「做完了但还在 PR 里」的（T001 / T002 / T019 / T098）已经全部合进主干。
  **T001 现在算做完了**：第二平台不再选数据要实名 key 的那家，目录与详情都走
  赛事受限数据接口（hzdata，23,897 条 / 239 页），不再有「一半」。
  「不许标 done」那条仍然有效：`--selftest` 全绿、模板字段齐全只证明机制可用，
  被**准备好**了不等于被**验证**了（这条翻过一次车，见 `docs/ENGINEERING_LESSONS_ZH.md`）。

### 并行分支快照（2026-12-05 晚）

**2026-12-06 凌晨更新：这张表的主要部分已经执行完毕。**
除 `#172`（已被主干自己的修复覆盖）与几条与本批无关的新 PR 外，表里的分支已全部合入主干，
按的就是本节的顺序。现在它还留着，是因为它记的是「怎么解冲突」——下次再撞同类分歧时用得着。

> 这一节一定会过期。读之前先探活：`git worktree list` + `git fetch && gh pr list`。
> 写它的理由很具体：**主干的任务图里不含下面这些已经做完、还躺在 PR 里的活**。
> 同一天里两个 AI 各写了一份第二平台适配器（当时 683 行 vs 870 行），就是因为谁都没读到
> 对方的进度。领活前先看这张表，比翻任务图快。
>
> 本批还合过两个 AI 各写一份第二平台适配器的分支（#171 / #169 / #174 / #166）。
> 适配器本身已按 D105 移除（不再接该平台），只留下其中两条字段口径决策，见 D90 / D96。

| PR | 分支 | 做完的事 | 冲突面 |
|---|---|---|---|
| #172 | `fix/ci-unblock` | 解 #163 的 fmt / mutants / wasm 三红 | **主干已自行落下同样三笔**（`47cc809`/`07e63f2`/`aaf2a7c`）→ 现在对本干试合会撞 4 处，只剩经验库那段有价值（见下） |
| #175 | `chore/gate-budgets` | 三条门禁预算按实测校准 + 一条排障经验 | 只动 `scripts/gate-timing.py` 与经验库 |
| #170 | `chore/t098-status` | 把 T098 的成果记进任务图 | 与 #167 同批 |
| #167 | `feat/ruleset-impact` | `compare_rulesets` + 7 个单测（T098） | 无 |
| #165 | `feat/weekly-history` | 周报 history 追加脚本（T075） | 无 |
| #164 | `docs/counterparty-verification` | 对手方记录模板（T093） | 无 |
| #168 | `docs/parallel-dev-lessons` | 并行开发经验 | 与经验库其他条目同文件 |
| #173 | `integrate/train-1205` | **预演列车**：9 个分支并入一棵树，40/40 全绿 | 测量仪，默认**不合** |

合并顺序（冲突面从小到大，**23:40 版**）：`#164 #165 #166 #168` → `#167 #170` → `#175`
→ `#171`+`#174` → `#169` 里那两条决策。**`#172` 不在这一批里**。

### 主干自己动了（同一天 23:25）

写上一版的时候 `refactor/raw-table` 停在 `1629a84`，当晚 23:25 前进到 `aaf2a7c`——
有人把 `#172` 那三件事（fmt / mutants / UI 选择器）**直接落在了主干上**。
于是判断反过来：主干现在 `just check` **40/40、206.5 秒全绿**；而 `#172` 对 `aaf2a7c` 试合
会撞 4 处（`.cargo/mutants.toml`、`explain.rs`、`verify-ui.sh`），只有
`docs/ENGINEERING_LESSONS_ZH.md` 能干净并入。**别整支合 `#172`**——它要留就只留经验库那一段。
`#171` 里也带着一份 `explain.rs` 的 fmt 修复，和主干撞在同一行（`};` vs `}`），取主干那份。

按新顺序在 `rehearsal/v2`（基于 `aaf2a7c`、不含 `#172`）重跑了一次：9 条分支零冲突，
只有 `chore/gate-budgets`（经验库并集）、第二平台那支（mutants 去重 + UI 取
`openRow`）、`feat/rule-parity`（决策顺延到 D96/D97）三处要人工解。结果 `just check`
**40/40 / 257.1 秒 / 630 个用例 / 任务图 97-100 / 决策 95 条 / 清单 `605880ea7037`**，
受阻项从 4 条降到 3 条——T001 的「匿名目录」那半合进来之后确实不再是阻塞项。

上一版在 `rehearsal/first-wave`（基于 `1629a84`、含 `#172`）上也走通过一次
（40/40、209.7 秒、620 个用例）。两次都记下来，是因为它们证明的不是同一件事：
第一次证明「顺序可执行」，第二次证明「主干移动之后顺序仍然可执行，只是少了一步」。

**最后：这批真的合完了（2026-12-06 凌晨）。** 实际落地的顺序与上面一致，只有两处出入：

- `#172` 没合（主干已自行落了同样三笔）；
- `#171` 合之前先把主干并回去，解掉 4 处（`mutants.toml` 留一份登记、`explain.rs` /
  `ui-shots.sh` 取主干、`verify-ui.sh` 取主干选择器 + 保留 `openRow` 守卫）；`#174` 重定向到主干后零冲突；
  `#169` 的两条决策顺延到 **D96/D97**，适配器与 `main.rs` 取 A 版。

合完的主干：`just check` **40/40**，任务图 **97/100**（只剩 T003 / T075 / T093 三件真受阻的事），
决策 **95 条**（D90–D97）。
> 2026-12-06 晚复核：任务图已到 **100/100**（0 待办 / 0 受阻），决策到 **D99**；
> 上面这三个数字是那批合完当时的实测，别当现状——现状跑
> `python3 scripts/task-graph.py --status` 与 `just check-decisions`。

再补一句：写完上面这段十分钟，主干又前进了（`ca4d976`，`ui-shots` 窄屏选择器的第二处修复）。
今晚主干动了三次，每一次都会让这类表多一行「已过时」——所以这张表是**清单，不是契约**：
读它的时候先 `git fetch`，冲突面以 `git merge-tree` 当场量的为准（见第 7 条）。

冲突固定解法（照抄，别临场想）：

| 冲突 | 解法 |
|---|---|
| `docs/DECISIONS.md` | 两份新条目并存，编号**顺延**到对方最大值之后，正文按降序排 |
| `scripts/verify-ui.sh`、`scripts/ui-shots.sh` | 取 `.board .row` + 会 `ck` 报错的 `openRow()`；对方的「结构自检」也留下 |
| `docs/ENGINEERING_LESSONS_ZH.md` | 两侧都在末尾追加条目，取并集（谁的先写看合并顺序，不必统一） |
| `docs/ENGINEERING_AGENT_GUARDAILS_ZH.md` | 两侧都是新增小节（「风险前置」vs「根因优先」），取并集 |
| `docs/START_HERE_ZH.md`、`docs/TASK_GRAPH_100.md`、决策索引表 | 一律不手工合：`task-graph.py --sync`、`just decisions-index` |

上面第 4–6 行不是我猜的，是在 `probe/mutants`（`#171`×`#172`）与 `probe/budgets`
（`#175`×`#172`）上各真合了一次量出来的。真正撞的是：

- `verify-ui.sh` 7 处 + `ui-shots.sh` 1 处——两条分支各自独立修了**同一个根因**
  （D92 vs `dd59667`），一个写 `.board .row`，另一个写 `.board div.row`；
- `.cargo/mutants.toml` 的 `aigc.rs` 被两边各登记一次（带两句不同注释）；
- 经验库末尾追加撞车（`#175` 的磁盘条 vs `#172` 的两条）。

三句话记住：

1. **`#169` 与 `#172` 的 fmt 不会冲突**：两边改的是同三份文件的同一处，
   git 能认出「已经改过」直接合上——别为了躲它去手工挑其中一个 cherry-pick。
2. **同一根因的两份修复，取会叫的那一份**：`openRow()` 找不到 `.rowlink` 时
   `ck(...false)` 直接判红；`clickRow()` 返回 bool 但调用方全忽略，链接缺失就静默不导航。
   合并不是取交集，是取更严的那个。选择器同理：`.board .row` 在夹层变化时仍能选中；
   `div.row` 包一层 `ul` 就静默匹配到 0 个，失败信息还会写成「页面没渲染出来」。
   今天首行到底长什么样，由 `verify-ui.sh` 末尾那段**结构自检**单独断言，两件事不要混。
3. **删完冲突标记立刻跑 `just lint-docs`**：标记行本身充当过空行，只删标记会让
   `###` 标题贴上上一段的末尾字，MD022 当场红。今天这个坑踩了三次。
4. **合完有三件事必须重算，不跑就一定红**：`task-graph.py --sync`（两张生成页）、
   `just decisions-index`（索引表）、`taplo fmt .cargo/mutants.toml`
   （新增条目会让整列注释重新对齐，不重排就停在 `fmt-check`）。
   另外 `check-claims` 原先要读 `out-full/` 与 `out-hzdata-20261204/` 这两份未入库产物，
   新工作树里得 `ln -s` 一下——那不是合并的问题，是环境缺件。
   （2026-12-06 已改：这两处引用搬进入库的 `web/` 与 `docs/ARTIFACT_FACTS.json`，
   干净检出直接跑绿，`ln -s` 那一步不再需要；见下方「数字自带出处」的补注。）
5. **解完冲突别用 grep 自查**：BSD grep 的 `\|` 交替会静默失效，
   `grep '<<<<<<<\|>>>>>>>'` 没有输出**不等于**没有标记。今天我就这样把一个还带
   `>>>>>>>` 的 `mutants.toml` 提交了，是 `taplo fmt --check` 抓出来的。
   自查用 `grep -E`，或者干脆直接跑那道会读它的门禁——门禁比眼睛可信。
6. **整块取一侧之前先看两侧差什么**：`mutants.toml` 的冲突块 b 侧是「老清单 + 已删模块」，
   主干刚加的 `aigc.rs` 不在里面；整块取 b 侧等于把主干的新登记删了，而且**不会红**
   （少测一个文件是静默的）。取完先 diff 两侧条目集合，再把缺的补回来。
7. **量冲突面不用建探针分支**：`git merge-tree --write-tree --name-only <主干> <分支>`
   直接打印会冲突的文件，不碰工作树、不留中间状态。今晚用它十秒钟重算了三次
   （主干每动一次就重算一次），比开工作树去试合便宜得多。

**编号纪律**：同一天里，我那两条决策的编号顺延了三次（90/91 → 92/93 → 94/95
→ 95/96），实跑时又顺延到 **D96/D97**（对方已经占了 D95）——连同正文
一起改号、再 `just decisions-index` 重算索引，共四步，每步都可能改错。结论：
别在建分支时抢号，把「顺延」当成合并步骤的一部分，比反复改稿便宜。

## 2. 已完成 / 待办

已完成（2026-12-08 · 演示前夜全量重跑最新批，代码为合入 D114 后的主干）：

- **为什么要重跑**：站点产物原来冻结在 11-14 那批（24,322 条）；演示前夜用当天全量
  数据重建全部产物，口径统一到 **24,397 条 / 2026-12-08T08:02:03+08:00**。
- **跑通了什么**：audit 14.9 分钟（目录枚举 40 秒、网络与形状失败 0、1,968 条平台侧
  无样例）→ report → history（11-14 / 12-08 两个点）→ evidence 500/500 → prove 498 个
  可证数据集、10,767 条定理 PASS → explain 500/500 → reports 500 → provenance → export
  （500 条：证据 500 / 证明 498 / 解读 500）→ bundle（1,505 项，聚合哈希 `9f7daefeafcb`）。
  `verify-bundle` / `verify-evidence` / `verify-reports` 分别 1,505 · 500/500 · 500/500 全绿。
- **样例覆盖率 83.35%**：本批 20,335 / 24,397，基线 19,830 / 24,322 = 81.53%，
  升 1.82pp。上一轮（12-07）跑出的 67.22% 是 audit 短路的中间产物：平台标志为 0 就
  不探测，而实测 3,706 个标志 0 的 id 里 3,576 个能取到数据行。D114 补上第二次探测后，
  「无样例」改为「标志为 0 **且** 实拿 0 行」，本轮的空样例是 1,968 条，不是 5,908。
- **drift 判定：漂移（exit 1）**。与 11-18 基线比，三处越过阈值：字段一致性问题占比
  5.28% → 2.79%（变好）、整列为空 16.35% → 19.82%、中位滞后 115 → 130 天。
  `baseline/summary.json` 保持 11-18 不动——按不变量 8，接受新常态要人拍板。
- **主干上那批 12-08 产物作废（这是本 PR 的主要理由）**：主干 #353 在 02:13 跑的那批
  24,295 条里 **20,045 条（82%）拿不到更新时间**，时效性维度基本失效——lagOver90 只有
  2,348（9.7%），与 11-18 基线的 13,665（56.2%）断层；它的 `baseline/summary.json`
  也不该前进到那份薄数据上。本轮 08:02 抓的同一平台有 24,397 条、缺更新时间的只有
  134 条，lagOver90 13,974（57.3%），与基线连贯。两批都能复现，差别是平台当时给不给
  `update_time`；选完整的那批，并把基线退回 11-18。
- **证明少 2 条**：498/500，`proofs_skipped.json` 里两条 reason 都是 `empty-sample`
  （样例行全空，凑不出可证的命题）。不是漏做。
- **详情页的证明段改成无条件渲染**：那 2 条恰好在本批榜的第 476 位，`verify-ui`
  翻到第 20 页点首行进详情，断「七段齐全 + 每段 tabindex=-1」时发现 `d-proof`
  整段不存在——证明段原来是 `proof.map(...)`，没定理就整段消失，
  `#/detail/<id>?s=d-proof` 与键盘锚点会跳空。改成没定理时也给段，写一句
  「这条没进证明覆盖榜（本批能证的 498 条）…不是漏做」，不摆 PASS、不给定理列表。
  单测 `a_dataset_without_a_proof_still_renders_the_proof_section` 盯住这一条。
  教训：门禁的固定段数是信息架构约束，容器不能跟着「有没有内容」条件渲染。
- **12-07 的点已从 history 移除**：那一轮从未发布（PR #352 一直未合），口径又是
  短路代码算的，留在曲线上会画出 81.53% → 67.22% → 83.35% 的假 V 形。
- **产物替换是手写的**：Justfile 没有「把 `out-*/evidence` 拷进 `web/evidence`」的配方，
  本轮是手工 `cp -R` 500 个目录 + 重生成 `web/reports`。下次整批刷新时先看这一条。
- **文档口径**：当前状态类文档（README / PROGRESS / ROADMAP / SUBMISSION / PITCH /
  DEMO_DAY_CARD / BOUNDARIES / REQUIREMENTS / USER_GUIDE / SUBMIT_COPY / TEAM_DAY_ONE）
  已同步到 12-08；历史文档（HISTORY / DECISIONS / docs/audit / PERF_BASELINE /
  DATA_COMPLIANCE）保留当时数字。本文件里带日期的历史小节也不回改。
  补注（同一天的后续实测）：上面那句「已同步」当时只对了一半——README 头条三数、
  BOUNDARIES 的命中数、PROGRESS 的检查项对账行、PITCH 系列仍停在 #365 那批（391 个可证 /
  4,970 条定理 / 20,337）。这类数**没有门禁**（`check-claims` 只扫 `docs/SUBMISSION.md`，
  `check-doc-facts` 只钉版本号），全靠人对账。判据只能是当场读入库产物：
  `python3 -c "import json;print(json.load(open('web/data.json'))['summary'])"`。
- **线上站点曾比主干晚 2 小时，必须再开一次主干→main 的同步 PR**：换批 PR #361 在
  01:34 合入主干（CI 20/20 全绿），但 Pages 只从 `main` 部署，而 `main` 没同步——
  线上 `data.json` 一直是 02:13 那批薄数据（24,295 / lag90 2,348 / 中位 165 天），
  与仓库文档对不上。01:41 开了 #362（`--base main --head refactor/raw-table`，
  用 `--merge` 保持同树）合入后 pages 部署，线上才核到 24,397 / 20,337 / 13,974 /
  680 / 498 / 1,254,141 B，与仓库 `web/data.json` 的 SHA-256 逐字节一致，抽查一条
  证据的 SHA-256 也一致。判据是 curl 线上 `data.json` 比 SHA-256，不是看主干 CI。
  另：`sw.js` 会把旧缓存留在浏览器里，演示前先硬刷新一次（Cmd+Shift+R）。

  ```bash
  curl -sO https://qiaopengjun5162.github.io/assay/data.json
  shasum -a 256 data.json web/data.json   # 两个哈希相同才算线上已换批
  ```

已完成（2026-12-05 · 可核对性建设：每个数字有出处、每条边界写清、空批次不装绿）：

- **数字自带出处**：`docs/SUBMISSION.md` 里 29 个数字加了机器可核标注，
  形如 `<!--claim: web/data.json#summary.audited-->`。`crates/gates/src/claims.rs` 每次
  `just check` 重算一遍，正文写 24,321 而来源是 24,397 就红。三种标注分工：
  机核 / 一次性实测（`claim-manual`）/ 不是我方的结果（`claim-skip`）。
  引用语法六种：`path#字段`、`a#k / b#k %`、`count:glob`、`dircount:glob`、
  `theorems:<.lean 文件>`、`where:<文件>#<数组>.<字段>=<值>`。
  （2026-12-06 改：原先 15 处引用指向 `out-full/`、`out-hzdata-20261204/`，那是
  `.gitignore` 的跑批目录——干净检出上必然缺，门禁恒红，且报出来的是一句
  「15 处不一致」，读的人只会以为文档在撒谎。现在全部落在入库产物上，且
  「产物没生成」与「数字写错」分成退出码 2 / 1 两条路。）
- **边界页** `docs/BOUNDARIES_ZH.md`：按 GB/T 36344 一维一节，每节固定三栏
  「算什么 / 不算什么 / 为什么这么切」。准确性那一维**空着**，并写明它缺的是
  「对照物」——不是「留白」（留白是机器判不了请你判断，两件事不能混）。
- **承诺清单** `docs/COMMITMENTS_ZH.md`：10 条承诺，每条后面跟一道门禁名和一条反例；
  另有 5 条「明确不承诺」（数据为真 / 长期可访问 / 覆盖全量明细 / 替人下结论 / 商业模式）。
- **空批次三层拒绝**（D76）：`audit` 目录 0 条、`aggregate` items 0 条、`read_items`
  坏行点名，全部归 `Error::Unusable` → **退出码 2**，且都在**写任何产物之前**拒。
  以前 0 条能算出一份「全 0 的 summary」并报 PASS——那是三类假绿里的第二类。
- **两模式结论同一处判定**（D77）：`verify-reports --json` 与文本模式共用一个布尔，
  不会出现「机器读着 ok、人眼看着红」。
- **doctest 有下限**（D78）：`scripts/check-doctest.sh` 数「几条示例真的跑了」，
  低于 6 条就红。0 条示例的「通过」比没有示例更坏。
- **证据交代三样**（D79）：每条证据多出 `detailRequest` / `previewRequest`
  （方法 + 绝对地址 + 请求体）、`fetchedAt`、`sealRanges`（封条输入里的字节区间）。
  适配器给不出请求地址时 `capture_one` **在建目录之前**就拒；
  `verify-evidence` 拿文件长度重算区间，改一位就报「字节区间与文件不符」
  （不再笼统说「缺文件」）。老产物没有这三样，复核不补、不猜、不判这一项。
- **产物原子写**（D80）：快照 / run.json / done.txt 走「临时文件 + rename」，
  `items.jsonl` 整批一次 rename；续跑账本以**实际行数**为准，末尾半行截掉并打印。
  以前中断在「写 items」与「写 done.txt」之间，续跑会写出重复行——不报错，只是多算一遍。
- **`--id-file` 批量单取**（D81）：一行一个 ID，空行/`#` 注释忽略，与 `--id` 叠加去重；
  一行两个 ID 报行号；**空文件报错**（当成「没限定」会退化成全量跑批）。
- **run.json 记全「怎么跑出来的」**（T036）：补 `resume` / `ids` / `engine`
  （`version` / `commit` / `checks` 规则指纹）。`commit` 由 `crates/core/build.rs`
  构建时注入，工作区脏时带 `-dirty`——用未提交代码跑出的产物必须能被认出来。
- **审计包能被重算**（D82）：包里多装 `items.jsonl` / `catalog_snapshot.json` /
  `run.json` / `verify.txt`。实测解包 → `shasum -c` 全 OK → `assay report`
  重算出的 `summary.json` 与包内那份逐字段一致。不进包的文件在 `NOT_PACKED` 里
  逐条写理由；产物目录里出现没登记的新文件，打包时当场打印。
- **混源守卫**（D83，D138）：`capture_top` 与 `audit` 续跑前都先读 `run.json` 的
  `platform` **与 `sourceKind`**，与当前适配器不一致就拒（在建目录之前）。忘了带
  `--source` 时，对方的「数据不存在」会被原样存成证据，哈希照样对得上——12-05
  实际踩到，靠 prove 的空证明侥幸拦下。源类型是 D136 之后才加的第二层：`fixture` /
  `csv` 的平台名是运行时给的，本地源可以叫成一个在线平台的名字；老批次没记
  `sourceKind` 时仍只比平台名。
- **风格门禁补标准号豁免**：`GB/T 36344-2018`、只写条款号的 `GB/T 36344 03`
  不再被当成「没分组的计数」。误报也是一种债，它训练人忽略红色（D73）。
- **续跑按 ID 跳过**（T054，D85）：跳过集合取自 `items.jsonl` 里已有的 `id`，
  不看「第几条」——目录顺序一变，按位置跳就会重复体检一批、漏掉另一批而条数照旧。
  换了 `--limit` / `--id-file` 的「续跑」直接 `Unusable`（否则是把两批拼成一个
  条数正常、内容混着的产物）。有测试钉着「一次跑完」与「断点后续跑」的
  `items.jsonl` 逐字节相同。
- **决策索引是生成的**（T087，D88）：`docs/DECISIONS.md` 开头那张表由正文
  `## D<n>` 渲染而来（`just decisions-index` 重写，`just check-decisions` 核对，
  已进 `just check`）。跳号不许补：D46 / D63 在任何历史版本里都不存在，
  重排会让所有「见 D83」指错地方，所以脚本里登记理由、未登记的空号直接红。
- **shell 补全从命令定义生成**（T060，D87）：`assay completions --shell bash|zsh|fish`。
  不另抄子命令表——抄一份就会安静地过期（新增子命令时补全缺一项，没人会察觉）。
  测试遍历 `Cli::command()` 的每个子命令逐个对账；不认识的 shell 报错退出 2，
  不安静地给一份空脚本。
- **两份产物可逐字段对照**（T094，D86）：`assay diff <A> <B>` 按 `id` 对位，
  报「只在一边的 ID / 每个字段变了几条（附例子）/ 一致率」。三态退出码
  0 一致 / 1 有差异 / 2 比不了（缺 `items.jsonl`、空产物、ID 重复）。
  两份空产物一律拒——它们逐字段完全一致，会报出 100% 一致率，
  和「门禁在零集合上通过」是同一种谎。输出里明写「只说变没变，不说谁对」。
- **文档计数分两段验**（D84）：`73 个文件 / 30 条证据` 这类数字原来只能对着 `dist/`
  里的包验，而 `dist/` 被 gitignore，CI 里没有 → docs job 一直红着（`exit 2`）。
  现在记录进 `docs/ARTIFACT_FACTS.json`（`just record-facts` 从包生成，连 sha256）：
  CI 验「文档 ↔ 记录」，出包机器验「记录 ↔ 真包」。没包时输出明写
  「⚠ 未与真包对账」，不假装两段都验了。自测加了 5 条（缺包、缺记录、记录被手改）。
- 决策记 **D74–D89**；写作规则见 `docs/WRITING_STYLE_ZH.md`。

已完成（2026-11-20 · 发布工程化 + 当时已发版 v0.2.2）：

- 新增 `.github/workflows/release-please.yml` + `release.yml`：前者开纯发版 PR，
  后者在 tag / 手动触发时构建 **5 平台**二进制（linux amd64/arm64、macOS intel/arm64、
  Windows amd64），每平台出包 + `.sha256`，共 **10 个资产**；资产齐了才把 draft 发出去。
- 打包 smoke 从压缩包里解出来跑 `--version/--help` + `verify-evidence` + `verify-reports`，
  验的是用户下载到的字节，不是 `target/` 里的。
- 配置：`.release-please-config.json`（`bootstrap-sha` = `6532b3a`，`release-type: simple`，
  `draft: true`）+ `.release-please-manifest.json`（当前 `0.2.3`）。`release-type: rust` **不能用**：
  它是虚拟 workspace（根 `Cargo.toml` 没有 `[package]`），子 crate 又用
  `version.workspace = true`，rust 策略会报 `value at path package.version is not tagged`。
  改用 `simple` + 单独的 `.release-please-version` 作版本源，根 `Cargo.toml` 与
  ROADMAP 的版本行带 `x-release-please-version` 标记，由 `generic` extra-files
  只改那一行；并用 `toml` extra-files 抬 `Cargo.lock` 里 assay 各包版本（**当时四条，2026-12-11 起六条**——
  漏登记 `assay-judge` / `assay-gates` 让 0.2.29 的发版 PR 被 CI 的 `--locked` 拒跑，见 `docs/bugfix/014`），
  才能守住 CI 的 `--locked`。⚠️ `version-file` **不能**指到 `Cargo.toml`：
  simple 策略的 DefaultUpdater 会把整个文件替换成一行（PR #37 的教训）。
- ⚠️ 本机调试 `release-please release-pr --local --local-path .` 会执行
  `git checkout main && git reset --hard origin/main`，**把未提交改动全清掉**（已踩过一次）。
  要验证配置先提交到分支、用 `--target-branch <分支>` 干跑，别在脏工作区上跑。
- ⚠️ 默认 `GITHUB_TOKEN` 建的 tag **不会触发** `release.yml`。发版必须按
  `docs/RELEASE_CHECKLIST.md` 人工点火；可选 `RELEASE_PAT` secret 走全自动。
  **已发版**：首个 `v0.2.1`；当前 `latest` 用 `gh release view --json tagName` 查
  （每次都是 10 资产全自动，不在此处写死版本号——写死过一次就假一次）。
  发版后 release-please 常开「假发版 PR」（CHANGELOG 汇总历史）。**判据是内容重复，
  不是行数**：看新增条目的 commit / issue 是否已归属更早版本；bot 单轮也可能只带
  1 条，按行数判断会误杀。关掉即可，理由见 D36 与 `docs/RELEASE_CHECKLIST.md` §2。
- Windows 侧 `.sha256` 必须 LF：`Out-File` 写 CRLF 会让 `shasum -c` 报
  `FAILED open or read`（v0.2.1 踩过）；已改 `WriteAllText` + LF 根治。
- 改 workflow 后必跑 `actionlint .github/workflows/*.yml`（本机已装）。

已完成（2026-11-15）：

- CI：rust（fmt/clippy/test/build）、wasm（trunk 构建 + clippy）、lean（内核校验）、密钥扫描
- Pages 两段式：分支只构建 artifact，`main` 才部署 `crates/web/dist`
- 线上已切到 WASM 版：500 行数据集目录、详情六维、AI 解读、证据下载、证明页 PASS、浏览器返回正常
- `docs/DECISIONS.md` 已补 D12–D15

已完成（2026-11-18）：

- CI 从 4 个 job 扩到 8 个：新增 `msrv`（1.88 真编）、`coverage`（地板 52%，2026-11-19 两次抬到 74）、
  `commit-lint`（Conventional Commits）、`docs`（markdownlint）
- `assay drift` + `audit.yml` 周度巡检，退出码三档（见 D19、`docs/audit/README.md`）
  首份基线 `baseline/summary.json`（24,322 条 / 样例覆盖率 81.53%）
- 改名残留清理完毕：环境变量改 `ASSAY_LLM_KEY` / `ASSAY_CONFIG`，旧名过渡期仍可读
- **`AUDIT_PAT` 未配置**，但不再算阻塞：`audit.yml` 已降级为用 `GITHUB_TOKEN` 开 issue
  （`GITHUB_TOKEN` 建的 PR 不触发 CI，会永远卡在「等待状态上报」，所以只能走 issue）。
  ⚠️ 本节曾写「漂移那一周会停在『检查 PR 凭据』并提示缺 secret」——那个步骤早已不存在，
  说法过期，2026-12-01 更正。

已完成（2026-12-01 · 周度巡检连续两次红灯的复盘）：

- 巡检 2026-11-23 与 11-30 两次都判「跑批不可信」（`drift` exit 2），**两周没人发现**：
  exit 2 那条路径原来只让 job 变红，什么都不留。已补一步「交付失败报告（跑批不可信）」，
  用 `GITHUB_TOKEN` 开 issue（有开着的就追加评论，不每周开一串）。
- **原因不是抓取坏了**：两次都是「详情失败 0 条」，所有请求都成功。
  是源头不再返回样例数据了。按 `areaType` 拆开，三周的数字是：

  | 日期 | 未知 | 省本级 | 市级 | 整体 |
  |---|---|---|---|---|
  | 11-14（基线） | 96.79% | 12.29% | 96.11% | 81.53% |
  | 11-23 | 85.32% | 12.20% | 96.11% | 73.02% |
  | 11-30 | 78.04% | 12.13% | 95.59% | 67.21% |

  省本级那 12% 是**常态**（基线当天就是 12.29%），不是退化——这一条曾经误导过一次判断。
  真正在掉的是「未知 `areaType`」那一组。11-23 → 11-30 丢掉的 1,500 条里 1,498 条是它，
  且高度集中在**温州**系部门（鹿城区大数据管理中心 83、温州市自然资源和规划局 64、
  市文广旅局 55、市数据局 48、龙湾/平阳/文成 各 40+），全部 `openType: A`。<!-- style-ignore: 列举收尾，「各」前的空格是刻意分隔 -->
  分布不像限流（限流会压在抓取时序的后段，实际是中段 2,048–18,000 之间），
  更像源头按地区关掉了数据预览。
- **没做的事**：没有动 `baseline/summary.json`。改基线等于把「源头变差」记成「正常」，
  要不要接受新常态得人拍板。
- ⚠️ 副作用：exit 2 时 `追加历史日志` 不跑（设计如此，坏掉的一轮不该进曲线），
  于是 `history/summary.json` 至今仍只有 11-14 一个点——**巡检一直红着，曲线就一直不动**。
  想让它显示「这几周是坏轮」，得先定口径（记 `null` 还是记 `status`），别顺手改。

已完成（2026-11-19 · 覆盖率口径摊开 + 前端白屏路径）：

- `scripts/coverage.sh` 改为一次测量报两个数：逻辑主体（core+cli）76.88% 地板 74、
  全量（含 api）73.81% 地板 72。原因写在脚本头部与 D32：`crates/api` 917 行
  从来没进过分母（它自己 34%），一个数字被当成整个项目的覆盖率在引用。
- `just test` 补上 `-p assay-api`——它原来只在 CI 跑，本地 `just test` 是 123 绿、
  CI 是 132 绿，「本地过了」是假信号。现在两边同为 **154**（core 118 / cli 2 / api 14 / web 20）。
- api 补 5 条不依赖数据库的测试：`read_run_meta` 的三种失败各自点名
  （读不到 / 不是合法 JSON / 缺哪个字段）、计数超出 i32 范围（顺带修了报错
  把「超出」说成「缺字段」）、`ApiError` 的 404 带原因、500 **不外泄**数据库原文。
- `crates/web/src/sort.rs`：排序从组件里抽成纯函数。原来 `partial_cmp().unwrap()`
  遇到 NaN 会让 WASM **整页白屏**；改用 `total_cmp` 并把 NaN 显式压到最后
  （「不知道」不是「最差」，不能抢榜首）。5 条单测，含同分保持输入顺序——
  首屏第一张卡是讲稿点名的，同分若随构建漂移就对不上。

已完成（2026-11-19 · 报告门禁 + 一批产物的已知差异）：

- 新增 `assay verify-reports`（`just verify-reports`，已进 `just check`）：报告里印的
  SHA-256 必须等于证据文件重算结果。防的是「用错 `--out` 补报告」——跨批次生成时
  每份报告看着都完整，读者逐份核对却全部失败。实测 **500/500 一致**；故意混入一份
  另一批次的报告，会红并说清「不是同一批抓取」。
- 2026-11-20：报告顶部加两行**绝对 URL 回链**（在线详情 / 在线证明，id 逐字节编码），
  证明页加「详情」面包屑和返回/看报告入口。`verify-reports` 同时核验回链：
  注入一处旧链接 → 499/500 并指出文件名。
  ⚠️ **重生成报告跑 `just reports 500`**：配方的 `evidence_dir` 参数默认
  `web/evidence`（入库证据），并传 `--no-explain`。直接调 CLI 会从
  `out-full/evidence`（只有 100 份）取证据，生成 500 份**没有哈希段**的空壳；
  `--no-explain` 是为了与已发布报告零差异（AI 解读只在网页，见下）。
  本批自洽的流程（如 `just smoke`）必须显式传本批 `out-<批>/evidence` 作第三个参数，
  否则报告哈希指向冻结批次，`verify-reports` 会红——2026-12-06 实测 0/5。
- **已知差异（不影响可核对性，赛前不修）**：
  - 500 份入库报告是 **11-18 批次**，**没有 `## AI 解读` 段**（那批没有
    `explanations.json`）；页面上有 500 条解读。报告本身仍含字段差异、样例、证据哈希。
  - 不能把两批拼起来补：`out-full`（11-14）与 11-18 的**数据事实完全一致**
    （declaredCols / sampleCols / emptyRate / hasPreview / sampleRows 零差异），
    但 **`score` 500 条全差**——评分口径在这之间变过。拼出来的报告会印一个与
    `data.json` 不同的分数，反而制造新的不一致。补齐只能整批重跑
    （audit 14.9 分钟 + 证据 500 + 证明 498 + 解读 500），赛前不做。

已完成（2026-11-19 · 产物与代码对齐）：

- 入库的 `web/data.json` 里 2,500 个部门仍用旧键名 `empty_avg`，而代码早已输出
  `emptyAvg`；前端靠 `alias` 兜住，所以一直没人发现。已重跑 `report` + `export` 对齐，
  并新增 `crates/core/tests/artifact_parity.rs`——拿入库产物与当前代码比键集合，
  注入一处漂移就会红（验过）。经验记入 `docs/ENGINEERING_LESSONS_ZH.md`。
- 待观察：`proc-macro-error2 v2.0.1`（经 `leptos_macro 0.7.9`）有 future-incompat
  （`pub use proc_macro` 将来变 hard error），上游问题，升级 leptos 才治得了。

已完成（2026-11-19 · 历史曲线 + 口径修正）：

- 新增 `crates/core/src/history.rs` + `assay history` + `history/summary.json`（D31）：
  每周追加一条**原始计数**，`export` 只读它并嵌进 `data.json`；站点两点以上画曲线，
  单点只报数字（单点画成横线会被读成「稳定」）。
- 站点新增「指标在变好还是变坏」区块（`crates/web/src/spark.rs`，坐标是纯函数带单测）。
- 顺手修掉一批**过期的定理数**：文档里广泛写着「100 条 / 2,355 定理」，实际入库的是
  **498 个可证数据集 / 10,767 条定理**（2,355 是 11-15 那次只跑了 100 条的旧值）。
- 修正不变量 5：报告集合 == 证据集合（500/500），证明是**子集**（498，`proof ⊆ evidence`），
  剩下 2 个平台只给表头、没有可证命题——原文写「三者集合必须一致」与实际不符。

已完成（2026-11-18 · 查询后端骨架）：

- 新增 `crates/api`：axum 0.8 + sqlx 0.8 + Postgres，四个**只读**端点
  （`/health`、`/v1/runs`、`/v1/datasets`、`/v1/datasets/{id}/history`）
- 边界：**证据不进库**。库里只有 `platform / run / dataset / observation`，
  服务挂了证据照样能离线验。理由见 `DECISIONS.md` D20
- 本地起法：`docker compose up -d db` → `just api`（或本机 postgres 建库，
  启动时自动跑 migrations）
- 实测过：4 个端点、分页夹紧、两个 404 分支、中文搜索、两次 run 的历史序列
- **真库端到端可复现**：`just api-e2e`（`scripts/api-e2e.sh`，2026-11-22 加）——
  自带临时 Postgres（独立随机端口，**不动本机 5432**），灌库 → 起服务 → 验 12 项 →
  自动清理。12/12 通过：24,322 条灌库与同日重灌幂等、票务行 7/92/35/9.0 与静态榜
  一致、`mismatch=true`=1284、`minEmpty=0.8`=441、history、404 带原因、非法 sort
  走 400 白名单、默认取较新 `captured_at`。**这一点很重要**：api 的 14 个单测全是
  纯函数（参数归一化 / 错误映射），handler 的真 SQL 路径此前只靠手工测试，没有门禁；
  现在一条命令可复现。脚本自身踩过三个坑并已修：服务与库共用端口、日志 ANSI 色码
  打断字符串断言（已 `NO_COLOR=1`）、python f-string 转义——排查这类"全链路连锁
  失败"先看 `/health` 与服务日志，别急着怀疑产品代码。
- **尚未做**：任务提交、审计包签发、账号体系。`assay-api` 的覆盖率门禁已补进
  `scripts/coverage.sh` 的第二个口径（全量含 api，地板 72），不再是缺口。

已完成（2026-11-18 · 灌库闭环）：

- `assay-api ingest`：把一次跑批灌进库，**CLI 而非 HTTP 写接口**（见 D21）
- 行来自 `export::index_rows`，与静态 `index.json` 同一个 `row()` 派生，有单测逐字段比对
- 整批一次传 JSON（`jsonb_to_recordset`）：**24,322 条 3.4 秒**，幂等（同日重跑 run_id 不变）
- 修掉一个真缺陷：`/v1/datasets` 取「最近一次」原来用 `max(id)`，而 upsert 冲突会消耗
  序列、id 顺序不等于日期顺序——重灌一次旧日期会让默认榜单悄悄退版本。改按 `captured_at`
- 顺带修：空库时原来返回 500（`fetch_one` 的 `RowNotFound`），现在是 404「还没跑过体检」
- 实测跨两周历史：造 3 条变化，`/history` 正确返回两点，分数 9.0 → 7.5、分类
  「列数不一致」→「字段集合不一致」都能看见

已完成（2026-11-18 · 审计包）：

- `assay pack --captured-at <日期> [--commit <SHA>]` → `dist/assay-audit-<日期>.tar.gz`。
  对外交付**要传 `--commit`**（`just pack 2026-11-18 $(git rev-parse --short HEAD)`），
  否则 `MANIFEST.json` 的 `commit` 是 null，拿到包的人不知道对应哪版代码；实测带 commit
  连打两次字节一致。
- 包内自带 `VERIFY.md` + 标准 shasum 格式的 `MANIFEST.sha256`：对方解压后
  `shasum -a 256 -c MANIFEST.sha256` 一条命令验完，**不需要装本工具**
- 实测 100 条证据：3.6 MB → **0.4 MB**，206 条校验全 OK
- 篡改演示：改一个字节 → 只报那一个 FAILED；改 `MANIFEST.json` 把 `sample`
  改成 `full` → 清单自身 FAILED（连「把样例说成全量」都能抓住）
- **可重现**：mtime/uid/gid 固定 0，两次打包 sha256 一致（`c6f4c23b…`），
  所以 `dist/` 不入库也不丢信息
- 两级哈希并存：单文件哈希证明「没被改」，组合指纹
  `H(detail ‖ --split-- ‖ preview)` 证明「两个响应来自同一次抓取」（D22）

现场离线预案（已实测 2026-11-15）：

```bash
# 联网时做一次（vendor 目录 200MB，不要进 git）
cargo vendor vendor

# cargo 配置（可临时用 --config，避免把绝对路径写进仓库）
cargo build --release --offline -p assay \
  --config 'source.crates-io.replace-with="vendored-sources"' \
  --config 'source.vendored-sources.directory="vendor"'
# 实测：30 秒完成，exit 0

# wasm 也要离线时：同样加 --offline，wasm32 目标提前装好
cargo build -p assay-web --target wasm32-unknown-unknown --release --offline ...
# 注意：trunk build 会去下载 wasm-bindgen CLI，离线前先装一次：
cargo install wasm-bindgen-cli --version <与 Cargo.lock 一致>
```

待办（非阻塞）：

1. ~~第二个平台~~ **已完成（改走赛事受限数据接口）**：原定上海，2026-11-18 实测被挡——
   `data.sh.gov.cn` 的 `/`、`/api/`、`/api/search` 全部 **HTTP 412** + 混淆 JS（瑞数类
   动态防护）；江苏 403/504；山东、北京的目录页是服务端渲染 HTML。
   **2026-12-10 复测纠正**：上面那句「全部 412」错在两处——`/api/`、`/api/search` 是当时
   **猜的路径**，真实前缀是 `/interface/idmp-api/gateway/...`；而且**目录接口不在瑞数范围内**，
   `es-search` curl 裸请求即可（10,768 条 / 1,077 页）。被挡的只是页面 HTML 与 `/zq/` 下的
   详情与样例行：浏览器过挑战后字段定义（`open_list_fields`）与样例行（接口 `sample_data`、
   产品 `data_set_senior_preview`）都拿得到，但每次挑战的字节都不同，**样例级数据可行、
   存证不可行**。见 `docs/audit/shanghai-open-data-2026-12-10.md` 与 D25。
   赛期改用赛事受限数据接口（hzdata），已落地成 `crates/core/src/hzdata_source.rs`：
   目录 23,897 条 / 239 页全量枚举，详情一次给 `metadata` + `preview` 样例，30 条深检
   跑出 671 条定理 PASS。接入只新增一个文件，`audit` / `aggregate` / `export` 零改动
   （D25 的边界成立）。
   已知边界：接口不给字段清单，声明取自样例表头（`DeclaredOrigin::SampleHeader`），
   schema 三项因此是重言式，报告按「样例级」口径写。
2. ~~证明从 100 扩到 500~~ **已完成**（2026-12-05 核对：`out-full/proofs.json` 是
   498 个可证数据集 / 10,767 条定理，证据包同为 500 份）。当时实测 63.9 s / 5,923 条 / 506K，
   见 ARCHITECTURE 第 8 节。剩下 2 个平台只给表头、没有可证命题，所以证明是**子集**
   （`proof ⊆ evidence`），不是三个集合必须相等。

待办（2026-12-06 复核：`tasks/task_graph.json` 100/100 done，0 待办 / 0 受阻）：
第二条线只剩两件事不占任务分母——曲线要等第 2 个数据点（T075）、第三方独立复算
要等别人愿意下场（T093）。第二平台已改走赛事受限数据接口并落地，见上面第 1 条。

一个已经踩过的坑，别再踩：
`CatalogSource` trait 已经就位，换平台只需新增一个实现（见待办 1）。

另一个已经踩过的坑：
**trunk 默认生成绝对路径**（`/assay-web-*.js`），项目站点在 `/assay/` 子路径下会 404、页面空白。
`Trunk.toml` 里 `public_url = "./"` 不能删。更多见 `docs/ENGINEERING_LESSONS_ZH.md`。

## 3. 必跑命令

```bash
just check        # 门禁清单只看 Justfile 的 `gates` 变量，逐项打印耗时与预算
                  # + cargo-deny + typos + 证据/报告/证明/产物清单复核 + 每道门禁的负向自测
                  # + 不变量对齐 + 架构边界 + 文档口径（链接/风格/帮助文档/README/CLI JSON/术语/数字出处），必须全绿
just check-invariants # AGENTS.md 的不变量 ↔ invariants.toml ↔ `just check` 的依赖，逐条对齐
just check-arch   # crate 依赖方向 / 纯判定模块无 IO / 前端不引用 core
just mutants      # 变异测试：往源码塞错，考测试集抓不抓得住（约 11 分钟，CI 独立 job）
just gate-negative # 单独跑负向自测：故意改字节/删证据/改哈希/塞 sorry/正文数字改错，确认门禁真的会红
just check-claims # 正文数字 ↔ 产物重算，逐条对账（`just check` 已含；单跑是改文档时用）
just check-doctest # 示例代码真跑了，且至少 6 条（`just check` 已含）
just clippy-wasm  # 前端也在门禁内
just lint-docs    # Markdown lint
just record-facts # 出包之后跑：把包的事实（文件/证据/数据集/定理 + sha256）记进
                  # docs/ARTIFACT_FACTS.json。不跑，本机 `just check` 会红在「记录与包不符」
just smoke        # 200 条端到端（联网，约 90 秒），产物进 out-smoke/，不覆盖正式产物
just all          # 全量（联网，约 14 分钟）
just drift        # 周度漂移对比：基线 vs 本轮 summary.json（0 正常 / 1 漂移 / 2 不可信）
just coverage     # 两数两地板：core+cli 74 / 全量含 api 72（实测值看命令输出，不抄进文档）
just serve        # 本地预览 crates/web/dist
```

首次克隆后必跑 `just hooks`（装 commit-msg 钩子）。

⚠️ **`just lint-docs` 不在 `just check` 里**，但 CI 的 `docs` job 会跑全量 md。
2026-12-05 它红着进了 CI（`DECISIONS` 六处列表缺空行、`PITCH` 三处引用块里有空行），
而本地 `just check` 全绿——**改了文档顺手跑一次 `just lint-docs`**。它没进 `just check`
是因为依赖 `npx` 拉 `markdownlint-cli2`，塞进去会让离线演练多一个网络前置。

单独跑：`just probe`（只验模型配置）、`just audit 8 0`、`just report`、`just checks`
（10 条检查项 + 本批命中数）、`just eval`（拿已有解读重判，不调模型）、`just explain 500`、
`just evidence 500`、`just prove 500`、`just reports 500`、`just export 500`、`just export-split`、
`just web`、`just tamper`、`just drift`、`just pack`、`just api`、`just api-ingest`。

查询后端（可选，不影响前面的静态链路）：

```bash
docker compose up -d db        # 或本机 postgres 建库，用 .env.example 里的 DATABASE_URL
just api                       # 启动时自动跑 migrations，监听 127.0.0.1:8081
curl localhost:8081/health

just api-ingest 2026-11-18     # 把 out-full 灌进库（幂等，同一天重跑会覆盖）
```

灌库是 CLI，不是 HTTP 接口（见 D21）。实测 24,322 条 **3.4 秒**，且重复 id 会在入口
被挡下并计数——一条脏数据不会让整批失败。

## 4. 硬规则

1. **口径不能悄悄改。** 分类（`scoring::classify`）、评分（`scoring::score`）、聚合、舍入
   都是对外口径。改了必须跑对齐检查，并在 `docs/DECISIONS.md` 记录为什么允许变化。
2. **禁止为了让测试过而改断言。** 先确认是实现错了还是口径本就该变。
3. **禁止编造运行结果。** 报告里的每个数字都要来自真实命令输出。跑不了就说跑不了。
4. **证明对象 = 存证对象。** `proof` 优先读 `evidence/<id>/preview.json`，不要改成现场重抓。
5. **哈希算原始字节。** 证据包用 `api::post_raw`；不要 `send_json` 后重新序列化再哈希。
6. **`proofs.json` 的 sha256 用 Python 兼容 JSON**（`[["a", "b"], ...]`，分隔符逗号+空格）。
   换成紧凑格式会让历史哈希全部漂移。
7. **基准日随批次**：从本批 `run.json` 的 `capturedAt` 读，不读系统时间；同一批重跑结论相同，换批次基准日跟着换。见 D101。
8. **模型不参与取数与算数。** 解释层输入只有事实字典；输出必须过 `guard::check`。
9. **任何 key 不进仓库/日志/聊天。** 本地走 `ASSAY_LLM_KEY` 或 Hermes 配置。
10. **不要引入 Python 运行时依赖。** 仓库目标是全 Rust；脚本只允许 bash（`ci/`）。
11. **前端只读。** WASM 只 GET `data.json`，不写、不调平台接口。
12. **CI 不访问政府网站。** 只用 `fixtures/` 与单测。
13. **新增 `crates/judge/src/*.rs` 与 `crates/core/src/*.rs` 必须显式决定去留**：进
    `.cargo/mutants.toml` 的 `examine_globs`，或在 `scripts/check-mutants.py` 的 `EXCLUDED`
    里写理由（≥ 12 字，
    要回答「漏掉这里会怎样」）。不决定就红——变异门禁守的是「测试集够不够硬」，
    新模块悄悄绕过它，等于给门禁开了个后门。2026-12-05 `ui.rs` 就是这么被拦下的。
14. **`just check` 不是全部 CI。** `lint-docs`（markdownlint）、`mutants`、`coverage`
    是独立 job；本地全绿不等于 CI 绿，反之亦然。改文档后跑 `just lint-docs`。

## 5. 代码地图

| 你要改… | 去这里 |
|---|---|
| 接口 / 重试 / 编码 | `crates/core/src/api.rs` |
| 体检逻辑 / 续跑 / 目录快照 | `crates/core/src/audit.rs` |
| 两份产物对照 | `crates/core/src/diff.rs` |
| 字段分类 / 评分 | `crates/judge/src/scoring.rs` |
| 空值统计 | `crates/judge/src/matrix.rs` |
| Lean 文本 | `crates/core/src/lean.rs` |
| 证明编排 / 调 lean | `crates/core/src/proof.rs` |
| 证据包 / 哈希 | `crates/core/src/evidence.rs` |
| 聚合 / 数据集目录 / 滞后天数 | `crates/core/src/aggregate.rs` |
| 检查项（GB/T 36344 十项） | `crates/judge/src/checks.rs`；边界与「算什么/不算什么」见 `docs/BOUNDARIES_ZH.md` |
| 规则规格 ↔ 实现对账 | `crates/gates/src/ruleparity.rs`（`just check-rule-parity [--selftest]`；规格在 `lean/FiresSpec.lean`，生成器 `lean/Parity.lean`，对照表不入库也不给注入口，判据与 26 例对账见 D150） |
| 正文数字的出处 | `crates/gates/src/claims.rs`（`just check-claims`，标注就在 `docs/SUBMISSION.md` 正文里；数值格式化与「JSON 怎么读」的口径见 D139） |
| 示例代码下限 | `scripts/check-doctest.sh`（0 条示例的「通过」也算红） |
| 术语 / 中文写作门禁 | `crates/gates/src/terms.rs`（`just check-terms`）、`crates/gates/src/style.rs`（`just check-style`，四条规则全文在 `docs/WRITING_STYLE_ZH.md`，取舍见 D145）、`docs/GLOSSARY_ZH.md` |
| 文档死链与锚点 | `crates/gates/src/links.rs`（`just check-links`，slug 口径与排除表见模块头，取舍见 D135） |
| 前端 JSON | `crates/core/src/export.rs` |
| 单数据集报告 | `crates/core/src/single.rs` |
| 解释层 / 重试 | `crates/core/src/explain.rs` |
| 数字护栏 | `crates/judge/src/guard.rs` |
| 周度漂移 / 阈值 | `crates/core/src/drift.rs`（口径见 `docs/audit/README.md`） |
| 命令入口 | `crates/cli/src/main.rs` |
| 前端视图 | `crates/web/src/app.rs` |
| 前端数据模型 | `crates/web/src/model.rs` |
| 前端样式 / 响应式断点 | `crates/web/style/`（入口 `main.css`，拆成 64 个层文件） |
| 分享卡片 / favicon | `web/og.png`、`web/favicon.svg`（`index.html` 里 copy-file） |
| 无障碍门禁 | `scripts/a11y.sh`（`just a11y`） |
| 390px 窄屏溢出回归 | `scripts/ui-shots.sh`（`just ui-shots`） |
| 三档布局几何回归（1280 / 820 / 390） | `scripts/ui-geom.sh`（`just ui-geom`，基线 `crates/web/geometry-baseline.json`，每档一份、各带容差；判定半边已在 `crates/gates/src/uigeom.rs`，见 D152） |
| 真实入口走查（点击 / 翻页 / 上传） | `scripts/verify-ui.sh`（`just verify-ui`，`--live` / `--selftest`） |
| 发版 PR / 二进制资产 | `.github/workflows/release-please.yml`、`release.yml`、`.release-please-{config,manifest}.json`、`docs/RELEASE_CHECKLIST.md` |

## 6. 环境坑

- **CI 的 mutants 慢**：本机 8 核 7~11 分钟，CI 4 核且 `--jobs 4`，2026-12-05 实测
  40 分钟仍在编译 → 原来被 timeout 砍成 `cancelled`，看着像「测试不过」，其实是没跑完。
  现在同分支只跑最新一轮（`concurrency`），timeout 放到 75 分钟（D89）。
- **代理**：本机访问 crates.io / GitHub 需 `HTTPS_PROXY=http://127.0.0.1:7890`。
  `cargo deny` 要拉 advisory 库，同样需要。
- **push**：除了代理，还得把 HTTP/2 关掉，否则大 push 常断在半路：
  `GIT_CONFIG_KEY_0=http.version GIT_CONFIG_VALUE_0=1 git push`。
- **shell**：本机跑命令统一写 `env -u GVM_ROOT /bin/zsh -c 'cd <repo> && …'`——
  不带上 `env -u` 会被 GVM 的 rust 版本劫持。带中文引号、`|`、反引号的内联脚本
  塞进 `zsh -c '…'` 会 parse error，先写到 `/tmp/*.py` 再执行。
- **heredoc**：批量改文件优先用 `python3 - <<'PY'`，别用带引号的 `sed`/`perl` 单行式。
- **trunk**：`~/.local/bin/trunk`（v0.22.1）。首次构建会下载 wasm-bindgen 0.2.130（需网络）。
- **Lean**：4.27.0（`lean-toolchain`），`lean` 必须在 PATH。
- **wasm 目标**：`rustup target add wasm32-unknown-unknown`。
- **`strip = true` 不能开**：会让 wasm-bindgen 读不到 `target_features` 段。
- **平台脏数据**：存在 `2025-07-30 09:70:21` 这类非法时间戳，必须校验时分秒后跳过。
- **平台分页**：只认 `current`/`size`；`page` 会被静默忽略。
- **接口 id**：base64，含 `+ / =`，必须逐字符编码。

## 7. 怎么证明你没改坏

```bash
# 口径：拿冻结的明细重算，逐字段对比
mkdir -p /tmp/dp-parity && cp out-full/items.jsonl out-full/catalog_snapshot.json /tmp/dp-parity/
./target/release/assay --out /tmp/dp-parity report
# 期望：/tmp/dp-parity/summary.json 与 out-full/summary.json 完全一致（标量 + byDept）
# 注意：明细为空时这里会 **rc=2 并拒绝写产物**（D76）。看到 summary.json 没生成，
# 先查 items.jsonl 是不是空的 / 有没有坏行，别以为是命令写错了。

# 检查项：本批 10 条各自命中多少（数字与 docs/BOUNDARIES_ZH.md 的表同一来源）
./target/release/assay checks --items out-full/items.jsonl

# 改了文档（尤其 SUBMISSION）之后：正文里的数字要重新对得上产物
just check-claims

# 证明：哈希与顺序（100 条，首条哈希与改动前一致，除非确实改了取数口径）
just prove 100

# 前端
just web && just serve   # 打开 8080，确认数据集目录 500 行、详情、证明页、返回键
```

### 按用户的路径走一遍（改前端后必做）

前三项可脚本化，后三项要在浏览器里实测 + 人眼看。

```bash
# 1) 七个入口的 index 都能取到
#    ⚠️ 这里只验「服务端认这个路径」，不验白屏——hash 段不会发给服务端，七个 URL
#    在 curl 眼里是同一个 index.html。真正的白屏检查是无头 Chrome 跑
#    scripts/verify-ui.sh（CI 已跑，见 D53），别拿这个循环的 200 当「前端没问题」。
for h in "" "#/checks" "#/depts" "#/proofs" \
         "#/detail/HuZoVx_QGmxtyEgbHu_Ulw%3D%3D" \
         "#/proof/HuZoVx_QGmxtyEgbHu_Ulw%3D%3D" \
         "#/dept/%E5%AE%81%E6%B3%A2%E5%B8%82%E7%BB%9F%E8%AE%A1%E5%B1%80"; do
  curl -s -o /dev/null -w "%{http_code} $h\n" "http://127.0.0.1:8080/$h"
done

# 2) 深链筛选：进 #/?dept=<部门名> 后列表要筛好，**下拉也必须显示该部门**
#    下拉靠 option 的 selected 同步；改回 prop:value 会被吞（options 还没渲染），
#    表现是列表筛好了、下拉仍写「全部部门」。

# 3) 移动端横向溢出：窄视口下 documentElement.scrollWidth 必须等于视口宽
#    真机口径 390px。桌面 Chrome 有 500px 最小窗口宽，别拿 --window-size=390 当手机。
#    用 iframe 固定 390 宽量：scrollWidth 应等于 390，且没有元素 right 超出视口。

# 4) 浏览器内重算：详情页点「在浏览器里重算 SHA-256」，结果必须是「哈希一致」
#    浏览器重算 / 页面印的命令 / verify-live 终检三处字节序由 check-evidence-marker
#    逐字守着（D57）。这里若是「不一致」，先跑 just check-evidence-marker 看是否是副本漂移。

# 5) 部门页口径：卡片上的 N（全量）和列表条数 M（榜上前 500）必须同时出现，
#    并写明「其余 N-M 条没进榜，不代表没问题」。只写 N 会被读成「藏了 N-M 条」。

# 6) 交叉引用闭环：证明页面包屑「数据集目录 / 详情 / 证明」→ 点「详情」回到判定现场；
#    「返回详情 / 新标签看报告 / 下载报告」三个入口都在；报告顶部两行回链的点开的 id
#    与当前条目一致（id 常带 + / =，编码错会落到「找不到这个数据集」）。
#    报告文件名走 safe_id；若链接 404 而 verify-reports 仍全绿，先跑 just check-safe-id：
#    前端 report_path 是 core 规则的副本，会静默分叉（D58）。
```

人眼两项：

- 手机宽度（≈390–500px）下：案例卡两栏要上下堆叠，8 张数字卡两列，页面不能左右晃。
- 分享出去：`index.html` 的 og: 标签要能在微信/Twitter 展开成卡片。卡片不许手改：`./scripts/og-render.sh` 从当批 `data.json` 重渲 `web/og.png`，`./scripts/og-render.sh --check` 验输入摘要 / 尺寸 / meta 三样；改文案就是改脚本里的模板再重渲。

### 无障碍复查（改前端结构后必做）

```bash
just web && just a11y
just a11y --selftest   # 先证明扫描抓得住一个已知违规，再相信它说出的 0
```

`--selftest` 往页面里注入一个没有 `alt` 的 `img`，要求 axe 报 `image-alt`。没有这一步，
`violations=0` 既可能是页面真的没问题，也可能是 axe 压根没跑起来——两种情况的输出一模一样。
CI 的 wasm job 跑的就是带自测的那一版。

### 真人走查（改交互或发版前必做）

```bash
just verify-ui              # 无头 Chrome 逐条点 18 项真实入口
just verify-ui -- --live    # 再把线上文案指纹与 data.json 对齐
just verify-ui -- --selftest  # 假站点必须判红
```

`a11y` 只证明「渲染出来了、无障碍规则过了」，证明不了「按钮按下去有用」——分页第一版
缺跳页下拉就是全绿之后靠点按钮才发现的（D42）。脚本把人点过的路径固化下来，断言读页面
文本，不读内部状态。

**两者都已在 CI 的 `wasm` job 里跑**（D53）。本地跑是为了早点知道，不是因为 CI 跑不了。

`scripts/a11y.sh` 会起一个临时静态服务，把八个视图塞进 iframe，用 axe-core 跑
WCAG 2.1 A/AA + best-practice，**任一视图 `violations != 0` 就非零退出**。axe 只下一次，
缓存在 `~/.cache/assay-axe/`。

同一支脚本还会扫**渲染残留**：页面上出现 `{share}` 这种没被替换的花括号就算失败。
Leptos 把 `{var}` 写进字符串字面量时编译不报错、页面也不报错，只有人眼能发现——
部门页的「占全量 {share}」就是这么被扫出来的。

**`incomplete` 不等于通过。** 它是「工具放弃判断」，不进退出码，所以下面这张表就是它的
全部防线——**别只看行数，要看量出来的数**。2026-12-01 逐项量化过（数值在本机 Chrome 上
按同一字体在 canvas 重画文字、扫真实墨迹得到）：

| 项 | 为什么判不了 | 实测 |
|---|---|---|
| 榜单 `.vs-arrow`（→） | 元素里只有一个非文字字符 | `#4d5462` / `#ffffff` = **7.61:1** |
| 榜单 `.donut-num`（环形图中心数字） | 底色是 `<path>`，算不出 | 见下，**曾是 2.71–3.43，已修** |
| 榜单 `.donut-cap`（"个数据集"） | 同上 | `#4d5462` / `#ffffff` = **7.61:1** |
| 详情 `pre.mono-block` | 背景被其他元素部分遮挡 | `#e8edf3` / `#0f1216` = **15.95:1** |

第三项原先是**真违规**：18px 粗体「24,322」的墨迹伸到距圆心 35.56，而环内半径只有 32，
数字的角压在扇区上，六种扇区色的对比度是 2.71–3.43，全部低于 4.5:1。现在内半径 36、
字号 16px，墨迹 31.57 < 36，余量 4.43。这条已由 `verify-ui.sh` 的
「环形图中心数字不压扇区」守着（D54）——**改这几处的字号或半径，它会红**。

⚠️ 做这类负向验证**不要手工改 `dist` 里的文件**：`index.html` 的 `<link>` 带 SRI
`integrity`，字节一变浏览器直接拒载整份样式表，页面变无样式而按类名查 DOM 的断言
一条都不会红。要验就改源码重建。

几个容易改回去的地方：

- `<main>` 包住视图、页头页脚在它外面；`main` 要带 `tabindex="-1"`，跳转链接才能把焦点送进去。
- 两处 `<nav>` 必须各有 `aria-label`（主导航 / 面包屑），否则地标重复。
- 下拉框和搜索框的 `aria-label` 去掉会立刻报 `select-name`（critical）。
- 标题层级不许跳级：案例卡曾是 `h3` 紧跟在 `h1` 后面。
- `pre` 有 `overflow-x: auto` 就必须 `tabindex="0"`，否则键盘滚不到右边。

## 8. 交付前检查清单

- [ ] `just check` 全绿（含 `cargo deny check`、`just check-claims`、`just check-doctest`）
- [ ] `just lint-docs` 全绿（**不在** `just check` 里，CI 的 `docs` job 单独跑它）
- [ ] 新加的门禁已在 `scripts/gate-negative.sh` 的登记表里写了「怎么证明它会红」——
      少登一道或多登一道，`just gate-negative` 都会红
- [ ] 文档里的「当前版本 / latest」没写死（`check-doc-facts` 守着）；正文数字有出处
      （`just check-claims` 守着）；改文档时别删过期结论，标日期和取代者
- [ ] `just clippy-wasm` 全绿
- [ ] `just smoke` 通过
- [ ] 口径对齐（若改了统计）
- [ ] `lean` PASS，`verify.txt` 为 PASS
- [ ] 前端八视图（数据集目录 / 判定规则 / 详情 / 证明 / 部门 / 部门索引 / 证明索引 / 批次对比）可访问，浏览器返回正常
- [ ] 窄视口（≈390px）无横向溢出，分享卡片能展开（见上一节）
- [ ] `just a11y` 八个视图 `violations=0`；`incomplete` 四项的实测值见上一节表格，变了要重新量
- [ ] `just verify-live` 通过：线上 github.io 与仓库冻结版逐字节一致、抽一条证据重算哈希对得上、报告与静态资源非 404（交付前对活站验一次，可传自定义域名验镜像）
- [ ] `just verify-live-negative` 通过：本地假站点上 8 项（正向基线 + 7 种破坏：data 被改 / 结构砍条 / 证据字节被改 / 证据文件消失 / 报告 404 / 资源取不到 / 站点不可达）都按预期反应，证明它不是橡皮图章
- [ ] `just verify-release <tag>` 通过：release 10 资产齐、哈希全对、包内二进制可用
- [ ] `web/reports` 覆盖导出的前 N 名；`proofs.json` 是其中有数据行的那部分（现为 500 / 498）
- [ ] 文档更新（README / ARCHITECTURE / DECISIONS 至少一处）
- [ ] 没有 key、没有 `out-full/` 大文件进 git
