# 发版检查清单

> 目标不是「无人值守自动发版」，而是**任何一次发版都能被核对**：版本号从哪来、
> 资产是谁编的、下载下来能不能跑、失败时怎么退。配置见
> `.release-please-config.json`、`.release-please-manifest.json` 与两条 workflow。

## 0. 版本号口径

**当前版本不要看文档，看这两个权威来源**：

```bash
gh api repos/qiaopengjun5162/assay/releases/latest --jq .tag_name   # latest tag
cat .release-please-version                                        # 源码版本
```

两者应一致；latest 应有 10 资产。`v0.2.1` 是首个正式 release（首次发版踩过 Windows
CRLF 坑，资产已人工补齐）。ROADMAP 早期写的 `v0.1.0` 是作废的旧计划，**不要再按它打 tag**。

release-please 从 `bootstrap-sha`（`6532b3a`，全 Rust 工作区那一版）之后扫描
Conventional Commits，自己算出下一个版本号并开 PR。发布以**那个 PR 写版本号为准**，
不手工挑一个顺眼的数字。

用的是 `release-type: simple`，版本源是单独的 `.release-please-version`（只有一行数字）。
**不能把 `version-file` 指到 `Cargo.toml`**：simple 策略用 DefaultUpdater 更新版本文件，
会把整个文件替换成一行，实测发版 PR 差点把 workspace 清单清空（PR #37 已关）。
根 `Cargo.toml` 与 ROADMAP 的版本行都带 `x-release-please-version` 标记，由 `generic`
extra-files 只改那一行；`Cargo.lock` 里每个 workspace 成员的包靠 `toml` extra-files 同步
（当前六条：`assay` / `assay-core` / `assay-judge` / `assay-api` / `assay-web` / `assay-gates`）。
**新增 crate 必须同时加一条 jsonpath**：那个清单不会跟着 workspace 长，少一条就是发版 PR
只抬一部分版本，而 `cargo check --locked` 对半新半旧的锁文件直接拒跑（0.2.29 实测，见
`docs/bugfix/014`）。rust 策略处理不了虚拟 workspace + `version.workspace = true`，原因见 D36。

仓库设置：`Settings → Actions → General → Workflow permissions` 要勾上
**Allow GitHub Actions to create and approve pull requests**，否则 release-please
会建好分支却在开 PR 时报 “GitHub Actions is not permitted to create or approve
pull requests”。已用 API 打开（`can_approve_pull_request_reviews=true`），
默认的 workflow 权限仍保持 `read`，写权限由 workflow 自己声明。
核对命令：

```bash
gh api repos/qiaopengjun5162/assay/actions/permissions/workflow \
  --jq '{default_workflow_permissions, can_approve_pull_request_reviews}'
```

`release-please` 配置的 `"draft": true`：发版 PR 合并后先生成**草稿 release**，
草稿不计入 `latest`，`releases/latest/download/...` 在构建期间仍指向上一版可用资产。

## 0.5 让发版 PR 真正有 CI（配置交接单）

> 2026-11-29 核实的现状：`gh secret list` 为空（**`RELEASE_PAT` 没配**）、
> `branches/main/protection` 返回 404（**无分支保护**）、rulesets 数量为 0。
> 当前账号对仓库有 admin 权限，所以两件事技术上都能由人直接改配置。
>
> **2026-12-19 更正：下面那条「先开保护会断链」的警告是错的，已按 MoonPub 实测推翻。**
> MoonPub 的 `release-please.yml` 同样用默认 `GITHUB_TOKEN`（没配 `RELEASE_PAT`），
> `main` 开了 5 个 required check + `enforce_admins=true`，而它的发版 PR #517
>（`chore(main): release 0.4.61`，作者 `github-actions[bot]`）5 个检查全 success 并成功合入——
> 说明 GITHUB_TOKEN 建的发版 PR 在配置正确的 workflow 下**会触发 ci、能过必过检查**。
> assay 已于 2026-12-19 给 `main` 和 `refactor/raw-table` 开了 12 个必过 check。
> 当时的证据边界：assay 自己**没有开放的发版 PR**（release-please 另因缺 PAT 连续失败），
> 所以「assay 的发版 PR 能过这 12 项」尚未在自己仓库实测到；下次真实发版时按下面第 ② 步复核一次。

**发版链与分支保护可以共存，前提仍是发版 PR 的 ci 真的跑。** 合之前仍要跑
`just release-check <num>`（第 2 节），它查的是发版 PR 内容，和 ci 的必过检查不重叠。
判断顺序：**① 配 `RELEASE_PAT`（可选，见下）→ ② 验证发版 PR 的 ci 真的跑 → ③ 保护已在，无需再开。**

### ① 配 `RELEASE_PAT`（需要你在 GitHub 网页上生成 token，我没法代劳）

GitHub 官方推荐 fine-grained token；最小化授权即可（`workflows` 是触发 workflow 必需的）：

1. 头像 → **Settings** → **Developer settings** → **Personal access tokens** →
   **Fine-grained tokens** → **Generate new token**
2. Resource owner 选 `qiaopengjun5162`；Repository access 选 **Only select repositories**
   → 只勾 `assay`
3. Repository permissions 勾三项（其余保持默认）：

   | 权限 | 值 | 用途 |
   |---|---|---|
   | `Contents` | Read and write | release-please 改版本文件、建 tag |
   | `Pull requests` | Read and write | 开 / 更新发版 PR |
   | `Workflows` | Read and write | 让 PAT 建的事件能触发 workflow |

4. Expiration 建议 90 天（到期前轮换）；名字写 `assay-release-please`
5. 生成后复制 token，**不要贴进聊天、不要写进文件、不要进 shell history**
6. 交互式写入 secret（执行后会提示粘贴，终端不回显）：

   ```bash
   gh secret set RELEASE_PAT --repo qiaopengjun5162/assay
   gh secret list --repo qiaopengjun5162/assay   # 应出现 RELEASE_PAT（只显示名字）
   ```

### ② 验证发版 PR 的 ci 真的跑了

配完 PAT 不会立刻有 PR 可看——release-please 只在有新的 `feat` / `fix` 合入 main 后
才开或更新发版 PR。所以验证要等下一次真实合入，然后：

```bash
gh pr list --state open --search "release in:title"          # 找到发版 PR 号
gh run list --event pull_request --limit 3 \
  --json databaseId,conclusion,headBranch \
  --jq '.[] | "\(.databaseId) \(.conclusion) \(.headBranch)"'
gh api repos/qiaopengjun5162/assay/actions/runs/<run_id>/jobs --jq '.total_count'
```

判据：**`conclusion=success` 且 `total_count > 0`**。如果还是 `action_required` /
`failure` 且 `total_count=0`，说明 PAT 没生效，此时**不要开分支保护**。

同时，合并前仍要跑 `just release-check <num>`（第 2 节）——它是发版 PR 内容的门禁，
和 ci 查的东西不重叠。

### ③ 之后再开分支保护

确认第 ② 步为真后，可用下面任一方式：

- **网页**：`Settings → Branches → Add branch ruleset`，Target 选默认分支，
  勾 `Require status checks to pass`，把 `rust · fmt / clippy / test / deny`、
  `wasm · Leptos 前端构建`、`lean · 证明内核校验` 加进去
- **API**（等价操作，有 admin 权限时可直接跑）：

  ```bash
  cat > /tmp/assay-protection.json <<'JSON'
  {
    "required_status_checks": {
      "strict": true,
      "contexts": [
        "rust · fmt / clippy / test / deny",
        "wasm · Leptos 前端构建",
        "lean · 证明内核校验"
      ]
    },
    "enforce_admins": false,
    "required_pull_request_reviews": null,
    "restrictions": null
  }
  JSON
  jq empty /tmp/assay-protection.json        # 先验 JSON 语法，别拿坏 payload 打生产配置
  gh api -X PUT repos/qiaopengjun5162/assay/branches/main/protection \
    -H "Accept: application/vnd.github+json" \
    --input /tmp/assay-protection.json
  rm /tmp/assay-protection.json
  ```

  `enforce_admins: false` 是故意的：留一条 admin 手动越过的口子，防止 release-please
  或紧急修复被机制彻底锁死。要更严再改成 `true`，但先确认第 ② 步已真绿。

**回滚**（如果发版链被卡住，第一件事是撤保护，不是改 release-please 配置）：

```bash
gh api -X DELETE repos/qiaopengjun5162/assay/branches/main/protection
```

### 不配 PAT 时的保守做法

只开「禁止直接推 main / 必须走 PR」，**不要**设 required status checks。这样发版链不会断，
代价是人工 PR 的 ci 红着也能合并——此时第 2 节的 `just release-check <num>` 仍是
发版 PR 唯一可靠的门禁。

## 1. 发版前

```bash
just check              # fmt / clippy / nextest / deny / typos / 证据+报告+证明门禁 / 门禁负向自测
just clippy-wasm
just lint-docs
./scripts/coverage.sh   # 两个地板：74（core+cli）/ 72（全量）
just web && just verify-ui -- --live   # 逐条点真实入口 + 线上文案指纹对齐
```

另外确认：

- 线上八个视图可访问，`just a11y` 八个视图 `violations=0`；
- `just verify-ui -- --selftest` 有输出 `RESULT=FAIL`，证明走查门禁不是橡皮图章；
- `verify-evidence` 与 `verify-reports` 都是 500/500；
- 没有 key、没有 `out-full/` 大文件进 git。

## 2. 发版 PR

release-please 在每次推 `main` 后自动开 / 更新发版 PR。PR 的 base 跟随仓库默认分支
（当前是开发主干），所以标题形如 `chore(<主干名>): release x.y.z`，而不是 `chore(main): …`。
**合并前先跑这一条**，把下面所有人眼判据变成断言：

```bash
just release-check <num>        # 等价于 ./scripts/check-release-pr.sh <num>
```

退出码 0 才合并；1 表示有阻塞问题（会逐条打出证据）；2 表示网络/参数问题（不是发版的问题）。

它查六件事：

1. 标题里能读出 `x.y.z`；
2. 改动文件只落在 `.release-please-manifest.json` / `.release-please-version` /
   `CHANGELOG.md` / `Cargo.toml` / `Cargo.lock` / `ROADMAP.md` 六个之内——出现 `src/`
   或 `crates/` 就说明这不是纯发版 PR；
3. `Cargo.toml` 增删各不超过 1 行，且改的确实是 `version` 行（整文件替换 = `version-file`
   配错，曾差点清空 workspace 清单，见 PR #37）；
4. 版本号在 `.release-please-version`、manifest、`Cargo.toml`、`ROADMAP.md` 四处，再加
   `Cargo.lock` 里**每一个 workspace 成员**（当前六个）。要查的包名从该 PR 头部提交的
   `Cargo.toml` 现读，**脚本里没有写死的名单**——写死四个是 0.2.29 那次红的一半根因（另
   一半是 config 少登记两条，见 `docs/bugfix/014`）；漏 `Cargo.lock` 会让 CI 的 `--locked` 立刻红；
5. 版本号必须高于 `latest`（版本号不可重用，这是假发版最硬的判据）；
6. 新增 CHANGELOG 条目引用的 PR 号，逐个查它在 `origin/main` 的 CHANGELOG 里是否已归属
   更早的版本——命中即内容重复。

想看细节时仍然可以直接看 diff：

```bash
gh pr diff <num> --name-only
gh pr diff <num> -- CHANGELOG.md | grep '^+'
```

`Cargo.toml` 出现 `@@ -1,32 +1 @@` 这种整文件替换、或出现 `src/`，立刻关 PR，不要合并。

**假发版 PR**：合并发版 PR 之后、把草稿发布出去之前，release-please 找不到锚点，
有时会开出一个内容重复的 PR。判据是**新增的 CHANGELOG 条目是否已经在历史版本里出现过**，
而不是行数——行数只是表象。上面第 5、6 条就是这两层：版本号推进是硬判据，内容重复是本质判据。

2026-11-25 的 #71 是典型案例：`release 0.2.6`，新增条目里 `#56` 已在 v0.2.4 发布过。
注意那个 PR 刚创建时只增了 1 行，两小时后被 release-please 更新成 82 行——**「行数少=真」
这个旧判据在任何一个时刻都可能骗人**，所以现在只认内容重复。关掉即可，**不要合并**；
关之前确认 `gh release view` 的 latest 正确、CHANGELOG 里该条目已有归属版本。

脚本本身拿历史 PR 回归过，不是写完就交：

| PR | 状态 | 期望 | 实际 |
|---|---|---|---|
| #104 / #100 / #95 / #91 | MERGED | 通过 | 全部 `exit=0` |
| #97 / #92 / #88 / #71 | CLOSED（假发版） | 拦住 | 全部 `exit=1` |

2026-12-11 把「要查哪些包」从写死的四个改成按 workspace 现读后，上面四行全部复跑：
`exit=0` 不变，新读的名单是当时那一版的四个包——**改尺子没有误伤历史**。同一轮拿 #419
（0.2.29）验牙：改前四条锁检查全 ✓、坏锁被放行；改后拦住 `assay-judge` 与 `assay-gates`
两条 0.2.28。

### 2.1 点火前逐字对一次 draft 正文：它读哪一份，两次实测相反

release-please 建 release 时的 notes 从哪一份来，**机制未定**——同一仓库两次量到相反结果：

| 版本 | 仓库 `CHANGELOG.md` 的对应段 | draft 正文 | 像读文件吗 |
|---|---|---|---|
| v0.2.27 | `main@9ca42bd0` 实测 **3 条** | **246 条** | 不像 |
| v0.2.28 | `main@818ac0b2` 实测 4 条（已去重、含手写补记） | 逐字一致，只差一个行尾空行 | 像 |

v0.2.28 这侧的证据很硬：draft 里有 `**gates:** 新增 check-headline —— 对外文档的头条数……`，
这句话只存在于 `#399` 手写进 `CHANGELOG.md` 的文本里（它挂的提交是 `chore(gates)`，按
「用 commits 算」根本不该出现），而发版提交 `f311f72d` 上那一段仍是去重前的旧版——
**既不是 commits，也不是 tag 那一版的文件**。别再声称知道它读哪一份，
证据与推论见 `docs/bugfix/009` 的复测小节。

判据因此只有一条，与机制无关：**同步 main 之后、发布之前，逐字比一次正文**。

还有一个连带后果：**tag 没建出来，锚点就不前移**，于是同一个窗口里每推一次 main
都会重算一遍、再开一个假发版 PR（`#387` 在同步后 4 分钟出现，52 条重复）。
「关一次就完」不成立，断根是发布 tag（第 3 节）。

同步 main 之后、发布之前，先对一次正文（`VER=0.2.27` 这样传）：

```bash
VER=x.y.z
# 取 CHANGELOG.md 里属于本版的那一段（含标题行）
sec() { awk -v v="## [$VER]" 'index($0, v)==1 {f=1} f && NR>1 && /^## \[/ && index($0, v)!=1 {exit} f' CHANGELOG.md; }

sec > /tmp/sec.md
gh release view v$VER --json body --jq .body > /tmp/draft.md

# 判据是逐字 diff，不是条目数：v0.2.28 去重前后都是 4 条（删一条重复的同时补了一条
# check-headline），只比数会假绿。尾部多一个空行是 release-please 自己加的，可接受。
diff /tmp/sec.md /tmp/draft.md

# 差到内容才覆盖（仍是 draft，不建 tag）
gh release edit v$VER --draft --notes-file /tmp/sec.md
```

### 2.2 draft 不一定建得出来：先量「target 与默认分支之间的 workflow 差异」

上一节的前提是「draft 已经在那儿了」。**这个前提会整条失效**：0.2.29 的 release-please
run 152（id `48847975735`）两个 attempt 都停在

```text
release-please failed: Resource not accessible by integration -
https://docs.github.com/rest/releases/releases#create-a-release
```

远端于是既没有 tag 也没有 draft，`release.yml` 没有点火对象，发版一步都走不动。第一步仍然
是量，别信「机制应该已经建好了」：

```bash
gh release list --limit 3        # 期望第一行是 vX.Y.Z 且带 Draft
```

不在，**别去改 `permissions:`**——日志里 `Contents: write` 是实打实给到的，同一个 token 建
commit、建 ref、开 PR 全成功。命中的是 GitHub REST 文档写在 *Create a release* 与
*Update a release* 两节、字面几乎相同的那条 note：

> If the commit identified by `target_commitish` … adds or modifies any file under
> `.github/workflows/` **relative to the repository's default branch**, the authenticating
> token must be authorized to modify workflows. … **The `GITHUB_TOKEN` available to GitHub
> Actions cannot be authorized for this.**

翻成操作语言：**发版提交与默认分支 tip 之间只要落过改 `.github/workflows/**` 的提交，
`GITHUB_TOKEN` 建 release 和改 release 都必红，给 job 加 `workflows: write` 也没用**（文档
明说这个 token 拿不到该授权）。命中与否一条命令可判，输出非空即命中：

```bash
DEF="$(gh repo view --json defaultBranchRef --jq .defaultBranchRef.name)"
git diff --name-only "$REL" "origin/$DEF" -- .github/workflows/
```

0.2.29 命中的是 `.github/workflows/ci.yml`（#420 在发版提交之后合进主干）。对照组 v0.2.28：
它的发版提交 `f311f72d`（12-09 02:47Z）之后第一笔改 workflow 的主干提交是 12-10 的
`ca894455`，所以 12-09 05:27Z `release.yml` 用同一个 token 改同一条 release 是绿的。
**窗口纪律因此不是风格偏好，而是一条能提前判定的前置条件。**

三条出路，按代价排序：

1. **让窗口干净**（零配置，首选）：合发版 PR → 立刻同步 main → 确认 draft → 点火，
   中间不合改 workflow 的 PR。
2. **把 target 挪到 workflow 无差异的提交，再让 CI 自己传**（draft 已在、`release.yml` 的
   release job 红在 `update-a-release` 时用这条）：

   ```bash
   gh release edit vX.Y.Z --target "$(git rev-parse origin/$DEF)"  # tag 不动，只改 target
   gh run rerun <release run id> --failed                          # 这次 Contents: write 就够
   ```

   0.2.29 实测：`--target 2c09b072` 之后第三个 attempt 全绿，10 个资产由 CI 上传
   （`scripts/verify-release.sh v0.2.29` 五项全过）。**代价是 `target_commitish` 不再等于
   发版提交**——tag 仍打在发版提交上、产物也按 tag checkout 构建，但读 release 元数据的人
   会看到另一个 SHA，所以这条要在发版记录里写明，不许悄悄用。
3. **人工建 draft**（连 draft 都没有时），`REL` 取主干上那笔发版提交：

   ```bash
   VER=x.y.z
   REL="$(gh pr view <发版PR号> --json mergeCommit --jq .mergeCommit.oid)"
   sec() { awk -v v="## [$VER]" 'index($0,v)==1{f=1} f && NR>1 && /^## \[/ && index($0,v)!=1{exit} f'; }
   git show "$REL:CHANGELOG.md" | sec > /tmp/sec.md
   gh release create v$VER --target "$REL" --draft --title v$VER --notes-file /tmp/sec.md
   ```

   建完点火之后**必须紧跟出路 2 的两步**：建 draft 用的是 PAT（能被授权改 workflow，所以建
   得出来），但 `release.yml` 里跑的是 `GITHUB_TOKEN`，`update-a-release` 撞的还是 2.2 那条
   规则——0.2.29 第一、二个 attempt 正是这样红的，结果是一个 0 资产的发布。

结构性修法（本次没做，因为它要人往仓库里放凭据）：`release-please.yml` 与 `release.yml`
都写着 `secrets.RELEASE_PAT || secrets.GITHUB_TOKEN`，配一个带 `workflow` scope 的 PAT 进
仓库 secrets，上面两类 403 一起消失，窗口纪律也不用再人工守。当晚 `gh secret list` 为空，
「凭据进不进仓库」是人的决定，不是 agent 的。

顺带一条被 0.2.29 改写的认识：**线上正文不是 draft 那份**。`release.yml` 在传资产前会用
git-cliff 的 `--latest` 覆写正文（实测：draft 正文首行是 `## [0.2.29]` 带一条 compare 链接与
日期 `(2026-12-11)`，发布后变成 `## [0.2.29] - 2026-12-11` + 中文小标题）。所以 2.1 的逐字 diff
判的是 **draft 阶段**，历史几个 release 线上正文呈 git-cliff 风格也是这一步造成的，不能拿它
当「draft 是手写的」的证据。人工建的 draft 正文是自己写进去的，2.1 对它不再是独立验证，
独立判据往后挪到 §4（10 个资产）与 `scripts/verify-release.sh`（拿发布出去的字节重算）。
draft 阶段仍不该有 tag（tag 在 `--draft=false` 那一刻才落），§3 的 `git ls-remote --tags` 判据不变。

## 3. 点火（关键，容易漏）

`release.yml` 只认 `release: published` 与 `workflow_dispatch` 两个触发源（D118）。
tag 自己不会点火：release-please 用 `GITHUB_TOKEN` 建 tag，GitHub 规定这类事件
不再触发其它 workflow。走 2.2 的人工建法时 tag 由 PAT 在发布那一刻建，同样只出一轮
`event=release`——`release.yml` 不听 tag push（D118），0.2.29 实测唯一一轮 run
`48951119839`。但人工建的 draft **不会自己变绿**：`release.yml` 的 release job 改同一条
release 时撞的是 2.2 那条规则，必须紧跟 `gh release edit --target` + `gh run rerun --failed`
（0.2.29 的前两个 attempt 就是红在 `update-a-release` 上）。所以发版 PR 合并后，点火动作只有一个——**把草稿发布出去**：

```bash
gh release list --limit 3                     # 确认 vX.Y.Z 以 Draft 出现
                                              # 发布前逐字对一次正文，命令见 2.1（它读哪一份未定）
gh release edit vX.Y.Z --draft=false          # 发布 = 点火（event=release）
git ls-remote --tags origin | grep vX.Y.Z     # 确认 tag 存在
git diff --stat "vX.Y.Z^{commit}" origin/main # 期望只差 docs；差到代码路径就得重打 tag
gh run watch <id> --exit-status               # 唯一一轮：五平台 + 资产自检
```

tag 打在 release-please 在**主干**上的版本提交，不是 main 的合并提交本身；判据是
**代码树一致**，不是「同一个 sha」。v0.2.23 实测：tag 在 `70a0a6c`、main 在 `db008ee`，全树 diff 为空。

但「全树 diff 为空」只在**发版提交恰好是同步时的主干顶端**时成立。更常见的是发版提交之后
主干又进了提交：v0.2.27 实测差 6 个文件（`CHANGELOG.md` + 三份 docs + 两个导出脚本）。
所以判据是：**差异不得落在 `crates/` `web/` `lean/` `Cargo*` `fixtures/` 之内**——
只在 docs 与一次性脚本内就是「同一份代码」，发布资产仍等于部署线；命中代码路径才是真问题（tag 与
部署线不同码），必须重打 tag。查一句：

```bash
git diff --name-only "vX.Y.Z^{tree}" origin/main | grep -E '^(crates/|web/|lean/|Cargo|fixtures/)'  # 期望无输出
```

预期只有**一轮** `event=release` 的 run。2026-12-07 之前的版本还监听 `push: tags`，
发布时（PAT 建 tag）两轮并行抢同一个 macOS runner 池，push 那轮的 `build · macos-arm64`
被挤掉、整轮记 `failure`——资产其实由另一轮传齐了，但 Actions 页上留了个红叉，
五个平台还白构建一遍（v0.2.23 实测）。触发源收敛后就看不到两轮了；若又看到，
说明 workflow 被改回去了。

兜底重跑（workflow 曾被禁用、或想对同一 tag 再出一轮）：

```bash
gh workflow run release.yml --ref vX.Y.Z
```

`concurrency: release-<tag>` 让重复触发排队而不是并行，同一 tag 不会两轮同时在跑。

若给仓库配了 `RELEASE_PAT` secret，release-please 用 PAT 建 tag 会额外点火一次
`push`——现在没有那个监听者了，这条路径不会再产生第二轮。PAT 的代价是权限更大，
别为了省两条命令盲目开。

### 点火前：main 顶端那个提交必须被完整地问过

草稿一旦发布，`latest` 立刻指向它——`releases/latest/download/...` 从此给用户
推这一版。如果这个 tag 提交本身是坏的（比如发版 PR 漏改 `Cargo.lock`，
构建用 `--locked` 直接失败），状态会是「已发布的 release + 0 资产」，
比不发更糟。所以点火前先跑：

```bash
just check-main          # 等价于 ./scripts/check-main-green.sh
```

它只认 `main` 顶端**这个提交**上的一轮 `ci` push run，查四件：这一轮存在、
已经 `completed`、`conclusion=success`、里面挂着 `mutants · 判定`。缺一件退出 1；
**PR 上的 ci 不算**（那是 merge ref 的另一个提交），**cancelled 也不算**——它不是
「没意见」，是「没跑完」，用 `gh run rerun <id>` 重跑同一轮，别等夜里那轮定时
调度（它验证的是另一个时点）。退出 2 是「没量到」（gh 没登录 / 网络不通），
不能当成通过。

```bash
./scripts/check-main-green.sh --sha <sha>    # 查某个具体提交
./scripts/check-main-green.sh --selftest     # 先证明它自己会红（12 例）
```

**别拿发版 PR 上的 ci 当门禁**。release-please 用 `GITHUB_TOKEN` 建 PR，
GitHub 对这类 PR 的 workflow 默认要求人工批准，状态是 `action_required`；
没批准就合并，run 会在分支被删时取消，显示成 `failure`（且没有任何 job）。
看着吓人，其实什么都没跑。2026-11-26 的 #76 就是这样：排队 1 小时 7 分后
被执行「取消」，`gh run view` 只给一句「workflow file issue」。

发版 PR 真正该跑的门禁只有一条：`just release-check <num>`（第 2 节）。它不需要
workflow 被触发，因此不受上面这个限制；它查的也正是发版 PR 唯一会改坏的东西。

真正的门禁有三道，顺序是：main push 的 `ci` → 点火后 `release.yml` 的
`verify · 发版提交必须过门禁`（fmt / clippy / nextest / 两份产物门禁）→
`scripts/verify-release.sh` 拿发布出去的字节重跑一遍。第一道就是 `just check-main`
在读的那一轮；它绿了才有点火的资格。

## 4. 终检（必须是 10 个资产）

5 平台 ×（二进制包 + `.sha256`）：`linux-amd64`、`linux-arm64`、`macos-amd64`、
`macos-arm64`、`windows-amd64`。

```bash
gh release view vX.Y.Z \
  --json tagName,isDraft,isPrerelease,assets \
  --jq '{tag:.tagName,draft:.isDraft,pre:.isPrerelease,n:(.assets|length)}'
```

期望 `draft=false`、`pre=false`、`n=10`。workflow 里已经用 `shasum -a 256 -c`
逐个自检过；下载后仍要在自己机器上再验一次。**别只验一个平台就算完**——旧清单
只给了 macos-arm64 一条命令，其余 9 个靠 workflow 自检那句话带过，等于没验。
一条命令跑完整终检：

```bash
bash scripts/verify-release.sh vX.Y.Z   # 或 just verify-release vX.Y.Z
# 国内网络下载失败时：export HTTPS_PROXY=http://127.0.0.1:7890
```

它做五件事：① 核对 10 个资产齐、非草稿；② 全部下载回来逐份 `shasum -c`，
并单独查 `.sha256` 行尾是不是 LF（CRLF 会让 shasum 误报）；③ 逐包解压，
确认有且只有预期的那个二进制；④ 用匹配本机架构的那个二进制，在仓库根目录
跑 `verify-evidence` 与 `verify-reports`——验的是**用户拿到的那个字节**还能不能
复核 500 份证据与报告；⑤ 从 v0.2.6 起，再用这个二进制跑一遍
`--source news:fixtures/qunmind-items.json` → `audit` → `checks`。

第 ⑤ 步是补一个漏：前四步只摸浙江那 500 份冻结快照，**对「这一版新增了什么」是瞎的**。
v0.2.6 新增的 `news:` 适配器恰恰是用户下载后最想跑的功能，旧资产全对也可能功能是坏的。
它只断言三件不怕重构的事：`run.json.platform` 认出来源（含 `qunmind`，不强绑全串）、
`catalogTotal` 与 `items.jsonl` 行数一致（派生 id 没丢条）、一致性三项 0 命中
（若哪天又变成 4/4 全中，说明尺子退回了「拿 Option 当承诺」的老路，见 #77）。

2026-11-21 对 v0.2.3 实测（发版后第一次真跑）：10 资产齐、5 份哈希全对且全 LF、
5 个包内二进制齐全、macos-arm64 实跑 `assay 0.2.3` 两条门禁均 500/500。
2026-11-26 对 v0.2.6：同上全过，另加第 ⑤ 步 4 条上游原样条目、一致性 0 命中。
2026-11-27 对 v0.2.7：同上全过（含内核 `catalog_all` 缺页修复随包发布），第 ⑤ 步三项 OK。

下载要**串行 + 重试三次**，两个极端都不能走：并发 10 个 curl 会在代理下撞
HTTP/2 framing 错误静默丢文件；强制 `--http1.1` 则同一个包 60 秒才下到一半
（默认 HTTP/2 26 秒下完）。`gh api` 取元数据也要重试——实测返回过 EOF，
没重试会让脚本在网络最抖的那一刻误报「release 有问题」。

只想快速看一个平台时，手工路径仍然是：

```bash
curl -sSLO https://github.com/qiaopengjun5162/assay/releases/download/vX.Y.Z/assay-macos-arm64.tar.gz
curl -sSLO https://github.com/qiaopengjun5162/assay/releases/download/vX.Y.Z/assay-macos-arm64.tar.gz.sha256
shasum -a 256 -c assay-macos-arm64.tar.gz.sha256
tar xzf assay-macos-arm64.tar.gz
./assay --version
```

最后两条门禁要在仓库根目录跑，用的是入库的静态产物。

## 5. 确认站点真的更新了（别用 grep 判版本）

release 发完不代表网页也换了。`pages.yml` 是另一条独立流程：
推 `main` 且改到 `crates/web/**`、`web/data.json` 等路径才触发，
在同一次 push 里先 build 再 deploy。判**线上是否更新**只有一条可靠链路：

```bash
# 1) pages 工作流成功，且部署的 commit 就是这次前端改动所在的 commit
gh run list --workflow pages.yml --limit 3 \
  --json databaseId,status,conclusion,headBranch
gh run view <run_id> --log | grep pages_build_version   # 应为目标 commit sha

# 2) 下载那次构建的 artifact，拿到它的 index.html 和 wasm
gh api repos/qiaopengjun5162/assay/actions/runs/<run_id>/artifacts \
  --jq '.artifacts[] | "\(.id) \(.name)"'
# artifact 是 tar 套 zip：gh api .../actions/artifacts/<id>/zip 解出 artifact.tar，
# 再 tar -xf 才见到 index.html 与 *.wasm

# 3) 线上 index 与 artifact index 逐字节比，再比 wasm 的 sha256
curl -sS "https://qiaopengjun5162.github.io/assay/index.html?cb=$(date +%s)" -o /tmp/live-index.html
diff /tmp/live-index.html <解压目录>/index.html        # 无差异即线上=本次构建
shasum -a 256 /tmp/live.wasm <解压目录>/*_bg.wasm        # 两个哈希必须相同
```

`just verify-ui -- --live` 是更省事的另一条：本地 `just web` 后，先把 18 项真实入口
逐条点完，再比线上 wasm 的**用户可见文案字节计数指纹**与 `data.json` 的逐字节哈希。
它**不拿本地 wasm 与线上比 sha256**——本地 `.cargo/config.toml` 开了 `-C target-cpu=native`、
CI 置空 `RUSTFLAGS`，同一提交两次构建字节本就不同；只有上面「artifact ↔ 线上」那组
才可以做逐字节比较。

三个会让人误判「站点没更新」的坑，都踩过：

- **中文文案在 `.wasm` 里，不在 `.js` 胶水层**。grep 新按钮文案要查
  `*_bg.wasm`，grep `.js` 必然 0 命中——别据此判定线上还是旧版。
- **下 wasm 别用短超时**。`curl --max-time 15` 下 1.7 MB wasm 会中途截断，
  看起来像「新文案命中 0」。用代理 `curl -sL --max-time 120` 下完并**比对
  sha256**，不能只看文件非空或 grep 结果。
- **缓存响应头会误导**。`age`、`x-cache` 只能辅助看缓存，不能当结论：
  曾见 `last-modified` 对得上部署时刻、`age=0`、`x-cache=MISS`，看起来
  「不是缓存问题」，其实 wasm 早就更新了，是我下载截断造成的假警报。
  只认三者齐：`last-modified` 对得上 pages 部署时刻、index 与 artifact
  一致、wasm 哈希一致。

## 6. 构建失败怎么办

先分清是哪一种，处置完全相反：

**构建失败**（`gh run view <run> --json jobs` 里有 build 是 `failure`）：资产本身是坏的。
撤掉空壳 `gh release delete vX.Y.Z --yes --cleanup-tag`，修好根因后用**新版本号**重发，
不要给同一个 tag 重传资产——那会让 tag 与代码版本对不上。

**资产自检失败**（build 全绿、末尾 release job 红在「资产自检」这步，日志是
`shasum: ... : FAILED open or read`）：资产本身是好的，只是某个 `.sha256` 行尾不对。
首次发版踩过：Windows 的 `.sha256` 被 PowerShell `Out-File` 写成 CRLF，`shasum -c`
把行尾的 `\r` 当文件名。临时处置：从 artifact 下载 10 个文件，`perl -pi -e 's/\r\n/\n/g'`
修正后本地 5 个 sha256 全过，再手动 `gh release upload`；workflow 已改用
`WriteAllText` + LF 根治（见 D36 第 7 条）。

**上传失败**（build 全绿、只有末尾 release job 红，日志是
`Resource not accessible by integration`）：资产是好的，只是 workflow 的 token
无权更新 bot 建的那个 release。从这次 run 的 artifact 手动补：

```bash
gh api repos/qiaopengjun5162/assay/actions/runs/<run_id>/artifacts \
  --jq '.artifacts[] | "\(.id) \(.name)"'
```

下载用 `gh run download <run_id> -D <dir>` 一次拿全 5 个 artifact，再把文件平铺。
上传**逐个单独一条命令**：`gh release upload` 传大包走代理会被 SIGTERM（实测），
更稳的是 `curl --proxy http://127.0.0.1:7890 --data-binary @<file>` 直接 POST 到
release 的 `upload_url?name=<file>`（带 `Authorization: Bearer <token>`）；
单个包超时返回 408 就重试那一个，其余不受影响。
用 `shasum -a 256 -c` 自检后再上传（若修过 CRLF，用修过的那份）。
若仍报权限错，说明该 release 归 bot 所有——配 `RELEASE_PAT` 后重跑末段，
或由仓库管理员手工上传。

## 7. 不做的

- 不在 PR CI 里访问政府网站（D6）；发布构建只用冻结产物。
- 不把 key、token 或 `out-full/` 打进资产包。
- 不为了让 `latest` 好看而先发布后构建：空壳 release 会让所有下载链接 404。
- 不在脏工作区上跑 `release-please release-pr --local --local-path .`：它会
  `git checkout main && git reset --hard origin/main`，把未提交改动清掉。
  要验证配置，先提交到分支再用 `--target-branch <分支>` 干跑。
