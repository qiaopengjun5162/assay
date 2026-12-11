# 014 · 发版 PR 只抬了四个 crate 的版本，CI 的 `cargo check --locked` 当场红

## 现象

2026-12-11，release-please 自动开的发版 PR **#419**（`chore(refactor/raw-table): release 0.2.29`，
head `fa5945f7`）在 CI run 1303（id `48778884569`，attempt 2）里 `msrv · 1.88 真编一次`
失败（job id `149982578373`），命令是 `.github/workflows/ci.yml:278`：

```text
Run cargo +1.88.0 check --locked -p assay-judge -p assay-core -p assay -p assay-api --all-features
error: the lock file .../assay/Cargo.lock needs to be updated but --locked was passed to prevent this
Error: Process completed with exit code 101.
```

红的是**发版 PR**，不是功能 PR：同一主干上 #418 的 msrv 全绿（push run 1304 / PR run 1301）。
该 run 里其余 job 正常，mutants 8 片 `skipped`——那份「恰好判对」的来龙去脉见根因第 4 层。

## 影响面

`fa5945f7` 的 `Cargo.lock` 半新半旧：`assay` / `assay-core` / `assay-api` / `assay-web` 已是
0.2.29，`assay-gates`（第 138 行）与 `assay-judge`（第 146 行）还停在 0.2.28。

更麻烦的是**尺子当时说没问题**：`just release-check 419` 输出「结论：通过 … 可以合并」，
四条锁检查全 ✓。按尺子合并的人会把红带进主干——和 [001](001-red-pr-merged-check-terms.md)
同一形态：门禁看不见不等于没问题，而这里连门禁本身都漏了。

坏东西没出仓库：0.2.29 未合并、无 tag、无 draft。若合了，主干顶端会带着一个
`cargo metadata --locked` 都过不去的锁文件，之后所有 `--locked` 路径（CI、出包构建、
别人 clone 后复现）全红，而且没人知道是哪一笔弄的。

## 根因

三层，缺一不可：

1. **`.release-please-config.json` 的 `Cargo.lock` jsonpath 只登记四条。**
   本仓库用 `release-type: simple`（`release-type: rust` 跑不通的原因见 D36：虚拟 workspace +
   子 crate 全 `version.workspace = true`），版本名单靠 `extra-files` 手写，
   **新增 crate 不会自己长进去**。`assay-judge` 是 #402（`ca894455`）进的 lock，`assay-gates`
   是 #404（`0fc62901`）进的，两者都晚于 0.2.28（`e792e299`，2026-12-09）——所以 0.2.29 是这两个
   crate 进 lock 之后的**第一个**发版 PR。逐条核过 0.2.10–0.2.28 二十次 bump，当时 lock 里
   两者都不存在：**这不是回归，是首次触发。**
2. **`scripts/check-release-pr.sh` 抄了同一份落后名单**：`LOCK_PACKAGES=("assay" "assay-core"
   "assay-api" "assay-web")`。尺子和被审对象共享一份手写常量，等于没有尺子。同形态先例见
   [012](012-mutants-package-not-selected.md)（范围守卫查不出「登记了但包没被选中」）。
3. **`--locked` 判的是整个 workspace，不看 `-p`。** 那条命令的 `-p` 里根本没有 `assay-gates`，
   照样红——所以「把 `--locked` 的包名单收窄」不是出路，锁文件必须整份自洽。
4. **同一根因还有第三份写死名单**：`scripts/version-only-diff.py` 的
   `ASSAY_PACKAGES = {"assay", "assay-core", "assay-cli", "assay-api", "assay-web"}`
   （五个名字里那个 `assay-cli` 根本不存在，crate 目录是 `crates/cli`、包名叫 `assay`）。
   它在 #419 的第一轮**没有**造成后果：那时 release-please 压根没抬 judge/gates 的锁，
   diff 里出现的包全在名单内，「纯版本 bump → 跳过变异」判对了——错的原因和错的结果互相
   抵消（run 1303 的 mutants 确实是 `skipped`）。可 config 一补齐，发版 PR 的 lock diff
   就必然含六个包，这份名单会把每一次纯 bump 误判成「非 assay 包版本变化」，白跑
   8 片变异。第一个实测样本就是我补锁那一笔：run 1306（head `7fabc64b`）的 changes job
   输出「不是纯版本 bump，变异照跑：Cargo.lock 里非 assay 包的版本变化（assay-gates）」，
   8 片 in_progress。它的失效方向是「多跑」不是「放走」，所以不是漏判，但它是同一件事的
   第三次复现：**名单写死了，就不会跟着 workspace 长。**

`docs/RELEASE_CHECKLIST.md` 第 3 节早就写过「发版 PR 漏改 `Cargo.lock` → CI 的 `--locked`
直接失败」，但预言在文档里、登记动作在 config 里，中间没有任何东西连着——这正是
「写了散文 ≠ 有约束」的样本。

## 修复

- `.release-please-config.json`：补 `assay-judge` / `assay-gates` 两条 `toml` jsonpath，
  现六条与 workspace 成员一一对应。
- `scripts/check-release-pr.sh` 第 4 节：删掉写死名单，改成从**该 PR 头部提交**的 `Cargo.toml`
  现读 `workspace.members`，再逐个读 `<member>/Cargo.toml` 的 `[package] name` 得到包名单；
  读不到一律 `die_net` 退 2（「没量到」不许被读成「发版 PR 没问题」）。刻意不读本地工作树——
  本地可能停在别的分支，那会让尺子量的是另一份现实。
- `scripts/version-only-diff.py`：删掉 `ASSAY_PACKAGES`，允许变版本的包名改由 `--head`
  那一版的 `Cargo.toml` members 现读（纯函数 `workspace_package_names()` 推名字，真实读取在
  `main()` 里用 `git show`）。读不到名单就退 1（变异照跑）——与尺子退 2 同一立场：
  「没量到」永远走更严的那一侧。`.github/workflows/ci.yml` 的 changes job 注释同步改成
  「workspace 成员之外」，并去掉「8 例自测」这种会过期的计数。
- `AGENTS.md`「相关工程文件」加一条指向 `.release-please-config.json`，写清新增 crate 要补 jsonpath。
- `docs/RELEASE_CHECKLIST.md` §0 改成「每个 workspace 成员一条（当前六条）」，§2 判据 4 改成
  按 workspace 现读并注明「写死四个是根因的一半」；`docs/HANDOFF.md` 那条历史快照保留原话，
  只补「当时四条，2026-12-11 起六条」。

为什么在 config 与尺子这两层修，而不是让 CI 顺手 `cargo update` 补锁：`Cargo.lock` 是产物的一部分，
自动改锁会把「版本 bump」和「依赖漂移」混进同一笔提交，对照系就不干净了（同一立场见 D19）。

## 防复发

三道，加一道刻意不做：

1. **CI `msrv` job 的 `cargo +1.88.0 check --locked`** 是真判据，本次就是它在合并前拦下的。
2. **尺子自己推名单**（`check-release-pr.sh` 第 4 节）。验牙两向都做：
   - 有牙：新尺子跑 #419 → `exit 1`，报出 `Cargo.lock assay-judge = 0.2.28` 与
     `Cargo.lock assay-gates = 0.2.28`；同一 PR 用**改前**的尺子（`git show` 从 origin 取回原样跑）
     → `exit 0`「可以合并」。证明改尺子带来增量判定，不是换个姿势对上。
   - 不误伤：历史四条已合并的发版 PR #104 / #100 / #95 / #91 用新尺子复跑仍 `exit 0`，
     各自现读出当时的四个成员（`✓ 按 workspace 成员要核对 4 个包：assay-core assay assay-web assay-api`）——
     同一份脚本跨两个时代各自量对，证明名单真是从被审对象现读的，不是脚本里写死的。
   - 兼得「没量到 ≠ 没问题」：把推导用的 `members` 正则改成一个匹配不到的 pattern 后跑 #419，
     `exit 2` 报「根 `Cargo.toml` 里没读到 workspace members」，**不会退回「通过」**。
3. **跳过变异的那把尺子同样现读名单**（`version-only-diff.py`）。它的自测从 9 例增到
   11 例 judge + 3 例名单推导，钉住三个方向：新包进了 workspace 就该被认出来
   （`assay-gates` 变版本 = 纯 bump）、名字像 `assay` 却不在名单内照跑
   （`assay-fork`）、成员文件缺一份或根 `Cargo.toml` 没 members 就退回空集（= 照跑）。
4. **`AGENTS.md` 活指针**：新增 crate 时要动的地方带上 config 这一处。
5. **刻意不在主干侧再加一道自动门禁**（例如让 `check-arch` 核「members ↔ config jsonpath 一一对应」）。
   理由写在这：config 只被外部工具在发版那一步消费，不参与构建，把它塞进架构门禁会把
   「模块边界」和「发版载体登记」两件事混成一条判据；而 CI msrv + `just release-check` 已能在
   合并前拦住，本次缺的是**登记动作被人知道**，不是缺一道机器核对。
   重开条件：只要再出现一次「加了 crate、却在 msrv 之前没人发现」，这条决定作废，改做成机器门禁。
6. `RELEASE_CHECKLIST.md` 里那条预言现在有了落地文件与本条编号，不再只是散文。

## 证据

- run / job：run_number 1303 = id `48778884569`，attempt 2，conclusion `failure`；唯一失败 job
  = `msrv`（id `149982578373`）。#419 状态 OPEN，base `refactor/raw-table`。
- 本地复现（`.worktrees/pr419` @ `fa5945f7`）：

  ```text
  cargo metadata --locked                    → rc=101（与 CI 同因，秒级、不编译）
  cargo metadata --offline                   → 重算锁，diff 恰好两行：
                                               assay-gates / assay-judge 0.2.28 → 0.2.29
  cargo metadata --locked --offline          → rc=0
  cargo +1.88.0 metadata --locked --offline  → rc=0
  ```

  即缺的**只有这两条登记**，没有别的依赖漂移。
- 首次触发的核法：`git log --format=%h -20 -- .release-please-version` 逐个查当时 `Cargo.lock`，
  0.2.10–0.2.28 二十次都是 `judge=0 gates=0`，0.2.29 起为 1。
- 尺子实跑输出（改后，#419）：见「防复发」第 2 条，完整段落是
  `✓ 按 workspace 成员要核对 6 个包：assay-judge assay-core assay assay-web assay-api assay-gates`
  后跟两条 `✗`，`结论：不可合并（2 个阻塞问题，0 个提示）`，`rc=1`。
- 修 #419 的锁：在 `.worktrees/pr419` 用 `cargo metadata --offline` 现算那两行，以 `build(...)`
  前缀提交推到 release-please 分支（`build` 在 changelog-sections 里是 hidden，不污染下一条
  CHANGELOG），提交 `7fabc64b`。推完实测：**msrv job 转 pass**，新尺子重跑 #419 退 0（六条锁
  检查全 ✓）——同一把尺子先拦住后放行，两次都是真跑。
- 跳过变异那把尺子的新旧对账（`.worktrees/relfix419` 实跑，脚本用 `git show HEAD:...`
  取回改前那份）：

  ```text
  旧 --base fa5945f7 --head 7fabc64b          → rc=1「Cargo.lock 里非 assay 包的版本变化（assay-gates）」
  新 同参数                                     → rc=0「纯版本 bump，跳过变异：所有变更都是版本号」
  旧 / 新 --base fa5945f7^ --head fa5945f7     → 两边都 rc=0
  旧 / 新 --base e792e299^ --head e792e299     → 两边都 rc=0
  python3 scripts/version-only-diff.py --selftest → judge 用例 11/11、名单推导 3/3
  ```

  后两行是「不误伤」：历史上两次真实 bump 提交，改现读之后结论没变。只有补锁那一笔
  （lock 里第一次出现六个包）从 rc=1 翻成 rc=0。
- CI 侧的代价实测：run 1306 = id `48827485386`（head `7fabc64b`）`changes` success 且
  8 片 mutants `in_progress`——旧名单把纯 bump 判成非 bump 的那一轮正在烧 runner 配额；
  同 PR 改锁前的 run 1303 = id `48778884569` mutants 全是 `skipped`。
- PR：本条随尺子修复一并提交，PR 号见该 PR 正文。
