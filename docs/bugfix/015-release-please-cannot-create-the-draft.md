# 015 · 发版链在 release 这一步连红两次：GitHub 对 `GITHUB_TOKEN` 的 workflow 强制

## 现象

2026-12-11 把 0.2.29 的发版链合完（#419 发版 PR squash 成 `70001b03`，#420 修尺子 squash 成
`2c09b072`，#421 同步 main 成 `ab9b3fba`），main 的 push 触发 release-please run 152
（id `48847975735`）失败，重跑一次（attempt 2，2026-12-12T03:18:16Z）同样失败：

```text
##[group]GITHUB_TOKEN Permissions
Contents: write
Metadata: read
PullRequests: write
##[endgroup]
❯ Found pull request #419: 'chore(refactor/raw-table): release 0.2.29'
✔ Creating 1 releases for pull #419
##[error]release-please failed: Resource not accessible by integration -
   https://docs.github.com/rest/releases/releases#create-a-release
```

远端既没有 tag 也没有 draft（`gh release list` 最新只到 v0.2.28），`release.yml` 只认
`release: published`，所以连点火对象都没有。按 `RELEASE_CHECKLIST.md` 2.2 人工补上
draft（12-11T17:21:32Z 建、12-12T08:13:58Z 发布）之后，**同一条规则又红在第二环**：
run `48951119839` 的 `release · 上传资产并发布` 连续两个 attempt 停在同一个端点

```text
Found release v0.2.29 (with id=479280460)
⚠️ Unexpected error fetching GitHub release for tag refs/tags/v0.2.29:
   HttpError: Resource not accessible by integration -
   https://docs.github.com/rest/releases/releases#update-a-release
```

那次 run 的 `verify` 与五个平台的 `build` 全绿、十个产物都在 artifact 里，
**只有把资产挂到 release 上的这一步过不去**——发出来的会是一个 0 资产的发布。

## 影响面

只影响发布动作本身，不影响任何已发出去的产物：0.2.28 及以前的 release、线上站点、
冻结产物都没被碰过。风险在另一侧——**文档原先把「合完发版 PR 就有 draft」写成既成事实**，
照旧清单走的人会卡在 `gh release list` 那一步；而 403 的错误行看着像权限配错了，
容易去改 `permissions:` 或去建 `RELEASE_PAT` secret（本仓库当前**没有任何 secret**，
2026-12-12 实测 `gh secret list` 空输出）。

## 根因

### 1. 一条写在 GitHub REST 文档里的规则，`create` 与 `update` 共用

[GitHub REST「REST API endpoints for releases」](https://docs.github.com/en/rest/releases/releases)
在 *Create a release* 与 *Update a release* 两节里各写了一条几乎相同的 note（逐字）：

> If the commit identified by `target_commitish` (or, when `target_commitish` is omitted,
> the latest commit on the default branch) **adds or modifies any file under
> `.github/workflows/` relative to the repository's default branch**, the authenticating
> token must be authorized to modify workflows. Otherwise, this endpoint returns 404 Not
> Found; some authentication paths surface **403 Resource not accessible by integration** instead.
>
> … **The `GITHUB_TOKEN` available to GitHub Actions cannot be authorized for this.**

翻成操作语言：**发版提交与默认分支 tip 之间只要落过改 `.github/workflows/**` 的提交，
`GITHUB_TOKEN` 建 release 和改 release 都必红**。它不是「权限没给够」：日志里
`Contents: write` 是真的，同一个 token 在同一条链上写 commit、建 ref、开 PR 全部成功
（run 151 id `48778799222` 12:03:35Z 建出发版 PR #419）。而最后一句把最常见的误修堵死了
——**给 job 加 `permissions: workflows: write` 也救不了**，这个 token 拿不到该授权。

> 本节是修正：上一版把它写成「target 是一个没有 ref 指着的 SHA 才触发」，那是从
> [cli/cli#9514](https://github.com/cli/cli/issues/9514) 的评论反推的，与文档口径不符，
> 而且解释不了第二环的 `update-a-release` 红（那次 tag 明明存在）。

### 2. 为什么会落进这个窗口

`#420` 是修「发版链自身的洞」的 PR（见 [014](014-release-please-missed-two-crates.md)），它必须改
`ci.yml` 的注释与 `scripts/`，又必须在 0.2.29 之前进主干。于是「发版 PR 合完 → 同步 main → 点火」之间夹进了
一笔改 workflow 的提交。`git log --format='%h %ad %s' 70001b03..origin/refactor/raw-table -- .github/workflows/`
实测只有一条：`2c09b072`（#420）。顺序没错，是**没人知道这段差异会被 GitHub 判**。

### 3. 对照组：v0.2.28 为什么是绿的

同一条 `release.yml`、同一个 `GITHUB_TOKEN`、同一份 `Contents: write`：

| 版本 | 发版提交 | 该提交之后第一笔改 workflow 的主干提交 | release job 改 release 的时刻 | 结果 |
|---|---|---|---|---|
| v0.2.28 | `f311f72d` 12-09 02:47:29Z | `ca894455` 12-10 06:13Z | 12-09 05:27:14Z | 10 资产上传成功 |
| v0.2.29 | `70001b03` 12-11 12:03Z | `2c09b072` 12-11 17:50Z | 12-12 08:22:41Z | 403 `update-a-release` |

v0.2.28 的 release job 跑起来时，主干 tip 与发版提交在 `.github/workflows/` 下逐字相同，
规则不触发；v0.2.29 差了一个 `ci.yml`。**窗口纪律因此不是风格偏好，而是一条能提前判定的
前置条件**：`git diff --name-only <发版提交> origin/<默认分支> -- .github/workflows/`
输出非空即命中。

### 4. 顺带纠正两条旧结论

- **「历史 draft 是人按 `CHANGELOG.md` 手写的」不成立。** 上一版拿「正文是 git-cliff 风格」
  当证据，而正文的风格是 `release.yml` 造成的：它在传资产前用 git-cliff 的 `--latest`
  **覆写** release 正文。0.2.29 实测——draft 正文首行是 `## [0.2.29]` 带一条 compare 链接与
  日期 `(2026-12-11)`（release-please 写进 `CHANGELOG.md` 的那段），发布并跑完 release job 之后
  变成 `## [0.2.29] - 2026-12-11` + 中文小标题。所以历史正文呈 git-cliff 风格恰好说明它也被
  这一步覆写过，推不出「是人写的」。
- **`created_at` 对不上日志这件事仍未解释，记为未验证。** v0.2.26 / 27 / 28 三个 draft 的
  `created_at` 都早于任何打了「Creating N releases」的 release-please run（分别早 3 分钟 /
  45 分钟 / 1 小时 43 分），且 `author.login` 是 `github-actions[bot]`（我用 PAT 建的 0.2.29
  draft 作者是我自己，说明署名这一列确实能区分创建方类型）。能确定的是「不是本地脚本建的」
  （`rg 'gh release|/releases' scripts/ Justfile` 无命中），不能确定的是「是哪一次 run 建的」。
  缺的是能对上作者会话的 audit log。**教训重复一遍：署名与时间戳都不够，结论必须能对上动作。**

## 修复

机制没改（没加权限、没加 secret），改的是判据与一处补救动作，全部实跑：

```text
gh release create v0.2.29 --target 70001b03 --draft --title v0.2.29 --notes-file /tmp/sec-029.md
  → draft，author=qiaopengjun5162
diff /tmp/sec-029.md /tmp/draft-029.md        → 只差一个行尾空行
just check-main                               → OK（main @ ab9b3fb，run 48847975722，20 job，含 mutants 判定）
gh release edit v0.2.29 --draft=false         → 点火，唯一一轮 event=release run 48951119839
  → attempt 1 / 2 红在 update-a-release（403）
gh release edit v0.2.29 --target 2c09b072     ← 把 target 挪到与默认分支 workflow 无差异的提交
gh run rerun 48951119839 --failed             → attempt 3 全绿，10 个资产由 CI 上传
bash scripts/verify-release.sh v0.2.29        → 五项全过（见下）
```

终检输出：资产数 10、五份 `.sha256` 行尾为 LF 且哈希一致、五个包各含一个二进制
（linux-amd64 4854680 / linux-arm64 4336600 / macos-amd64 4480192 / macos-arm64 3792672 /
windows `assay.exe` 3967488 字节）、macos-arm64 二进制实跑 `verify-evidence` 与
`verify-reports` 均 **500 / 500 一致**、`--source news:` 适配 4 条且一致性三项 0 命中。

**这条链的代价写清楚**：v0.2.29 的 `release.target_commitish` 是 `2c09b072`，不是发版提交
`70001b03`；tag 仍打在发版提交上，产物也是按 tag checkout 构建的，两者内容只差
docs / scripts / ci.yml。改 target 是为了让 CI 能把资产传上 release，不是重新定义版本内容。

**没有配 `RELEASE_PAT`**：`release-please.yml` 与 `release.yml` 都写着
`secrets.RELEASE_PAT || secrets.GITHUB_TOKEN`，放一个带 `workflow` scope 的 PAT 进仓库
secrets，本次两类 403 会一起消失、窗口纪律也不用人工守。没做的原因不是「不需要」，而是
**凭据进不进仓库是人的决定**；本轮先按文档判据走人工补救。重开条件见 D141。

## 防复发

1. **窗口纪律（人工守，无自动门禁）**：合发版 PR → 立刻同步 main → 确认 draft → 点火，
   中间不落改 `.github/workflows/**` 的提交。为什么没有自动门禁：GitHub 侧那条判定要看
   「target 与默认分支 tip 的差异」，而默认分支 tip 在发版窗口里还会动，本地跑出的结论
   不是权威的；能自动化的只有「发版提交到当前 tip 之间是否含 workflow 变化」这半截，
   命中时该做的是提示人去量 draft 在不在，硬拦会把合法的补发版路径堵死。挂在
   `docs/RELEASE_CHECKLIST.md` 2.2 节由发版的人逐条走。
2. **撞红之后先改 target，再 rerun**：`release.yml` 的 release job 红在 `update-a-release` 时，
   第一选择是 `gh release edit --target <默认分支 tip>` + `gh run rerun --failed`，
   让资产仍由 CI 传（保留构建与上传同源这条性质）。**别急着本地传**：本机拿不到 artifact
   也没关系，CI 拿得到。
3. **判据是「量到它在不在」，不是「机制应该已经建好了」**：同步 main 之后第一步
   `gh release list`；发布之后终检看资产数等于 10。
4. **别用署名或正文风格反推动作**（本条与 014 前一轮犯的错同类）：涉及「某个工具以前
   是否工作过」，必须把 `created_at` 与对应 run 的日志时刻对上；对不上就写「未验证」。

## 证据

- run 152 `48847975735`（attempt 1 + 2 同一错误）、run 151 `48778799222`（同 token 建 PR 成功）、
  run `48951119839`（attempt 1 / 2 红于 `update-a-release`，attempt 3 绿并上传 10 资产）。
- GitHub REST 文档 *Create a release* / *Update a release* 两段 note，含
  「The `GITHUB_TOKEN` available to GitHub Actions cannot be authorized for this」。
- `git diff --name-only 70001b03..origin/refactor/raw-table -- .github/workflows/` → `ci.yml`；
  `git log 70001b03..origin/refactor/raw-table -- .github/workflows/` → 仅 `2c09b072`；
  `git log f311f72d..origin/refactor/raw-table -- .github/workflows/` → 最早一笔是 12-10 的 `ca894455`。
- `gh api repos/qiaopengjun5162/assay/releases` 的 `created_at` / `target_commitish` /
  `author.login` / `assets` 四列（本文表格与 §4 数字）。
- `gh secret list -R qiaopengjun5162/assay` 空输出（2026-12-12）。
- 0.2.29 发布：tag `v0.2.29` → `70001b03`，10 资产，`verify-release.sh` 五项全过。
