# 009 · 改了 `CHANGELOG.md`，对外发布说明还是 246 条

## 现象

2026-12-08 21:57，`#386` 把主干同步进 main。四分钟之内：

- release-please 建出 draft `v0.2.27`，正文实测 **246 条**条目（37,998 字节），
  而 `#385`（`5c75738`）刚把仓库 `CHANGELOG.md` 的 0.2.27 段改成 **3 条**；
- 同一个 run 接着开出 PR `#387 chore(refactor/raw-table): release 0.2.28`，
  仓库自己的脚本判它假发版。

```
$ ./scripts/check-release-pr.sh 387 | tail -4
  ✗ 52 条新增条目已在历史版本发布过，又被算进 0.2.28 —— 内容重复，是假发版
    例：#183→0.2.26 #195→0.2.26 #237→0.2.26
结论：不可合并（1 个阻塞问题，0 个提示）。
```

## 影响面

对外发布说明（GitHub Releases 页）与仓库里的 `CHANGELOG.md` **不是同一份文本**。
照 draft 直接发布，读者看到的是「0.2.27 改了 246 件事」，而这一轮真正改了行为的
`#383`（目录降级在开跑前拦下、滞后指标带分母）一个字不提。

当前没有对外后果：draft 未发布，`v0.2.27` 的 tag 不存在（`git ls-remote --tags origin 'v0.2.27*'` 为空）。
发布记录以 `gh release view --json tagName` 为准，本文件不写「现在到哪一版」。

## 根因

1. release-please 生成 release 正文用的是**它自己按 commits 算出的 notes**，锚点是仓库里
   **最新的 tag**（`v0.2.26`），**不读 `CHANGELOG.md`**。`#385` 改的是文件，不是它的输入。
2. 双线时序放大了这一点：`#382` 的 release 提交先合主干、再由 `#386` 同步进 main，
   而 `release-please.yml` 只在 push main 时触发 —— 同步之前 `v0.2.27` 的 tag 根本不存在。
   tag 不前移，锚点就停在 `v0.2.26`，于是同一批内容在**四个地方各存一份**：
   `0.2.26` 段、`#382` 造出的 `0.2.27` 段、draft 正文、`#387` 的 `0.2.28` 段。
3. 推论（已被 `#387` 证实）：只要 `v0.2.27` 的 tag 没建出来，这个窗口里**每推一次 main
   就可能再开一个假发版 PR**。`RELEASE_CHECKLIST.md` 第 2 节写的是「有时会开出」，
   实际是「一定会，且会重复」。
4. 发布后又量到第三条：tag 落在**版本提交** `41986108`，不是 main 顶端 `9ca42bd0`，
   两者内容树差 6 个文件（`CHANGELOG.md` + 三份 docs + 两个 `scripts/export-pitch*`）。
   原因是 `#384` / `#385` 在发版提交**之后**才进主干——发版提交不是同步时的主干顶端，
   checklist 第 3 节那条「全树 diff 期望为空」本来就不成立（v0.2.23 那次成立是因为它恰好为空）。

## 修复

- 关掉 `#387`，判定与触发链写进 PR 评论（区分它和 `#382`：那次是**误合并**，这次是**窗口在产垃圾**）。
- `gh release edit v0.2.27 --draft --notes-file <CHANGELOG 的 0.2.27 段>`：draft 正文换成
  改后的 17 行，实测条目数 246 → 3，仍是 draft，不建 tag。
- 人工点火：`gh release edit v0.2.27 --draft=false --latest`（14:13:53Z），tag `v0.2.27` 指向
  `41986108`，`event=release` 的 release.yml run 已点火。**没重打 tag**：差异全在 docs 与
  一次性导出脚本，`crates/` `web/` `lean/` `Cargo*` `fixtures/` 零差异，即产物与部署线是同一份代码；
  重打要删已发布的 tag，代价大于收益。
- 不动 release-please 配置。`draft: true` 是刻意的「人工点火」，正文错误的根治点是**发布前核对**，
  不是让机器人自己发出去。

## 防复发

- `docs/RELEASE_CHECKLIST.md` 第 2 节补一条硬判据：同步 main 之后先比
  `gh release view vX.Y.Z` 正文的条目数与 `CHANGELOG.md` 对应段，不一致就用 `--notes-file` 覆盖，
  **再**进入第 3 节点火；第 3 节的命令序列里同一步显式列出。
- 为什么不做成自动门禁：判据落在 GitHub 的 release 对象上，要 gh、要网络、要「draft 已存在」这个
  前提，而它一个版本只用一次。`check-release-pr.sh` 已经覆盖「PR 内容重复」那一半（有历史 PR 回归表），
  draft 正文这一半由人在点火前核对；写进 checklist 比养一道只在发版日才跑的 CI 更守得住。
- 断根动作是**发布 tag**（`gh release edit v0.2.27 --draft=false`）：锚点前移后不再从 `v0.2.26` 重算。
  这一步有对外后果，由 owner 拍板，不由 agent 代做。
- 第 3 节的「全树 diff 为空」判据收窄：差异不得落在 `crates/` `web/` `lean/` `Cargo*` `fixtures/`
  之内；只在 docs 与一次性脚本内就是「同一份代码」，可接受。命中代码路径 = tag 与部署线不同码，必须重打。

## 证据

- run `48075868707`（release-please on main tip `9ca42bd0`）：`completed success`。
- draft `v0.2.27`：`createdAt=2026-12-08T13:57:55Z`、`targetCommitish=41986108`、
  改写前正文有 246 条条目、37,998 字节；改写后 3 条。
- `#387`：CLOSED，评论见 <https://github.com/qiaopengjun5162/assay/pull/387#issuecomment-7519398701>。
- 发布后：`git ls-remote --tags origin v0.2.27` = `41986108`；
  `git diff --name-status 'v0.2.27^{tree}' origin/main` 六行，`grep -E '^(crates/|web/|lean/|Cargo|fixtures/)'`
  无命中（实测已跑）。
- 同步后的线上终检：`bash scripts/verify-live.sh` 四步全 OK，线上 `data.json`
  SHA-256 `b2126c98…` == 仓库冻结版（直连会在 672 KB 处超时，必须带代理；
  无代理报的是「取不到」，属环境不属判据）。

## 2026-12-09 复测：上面的根因第 1 条站不住，机制未定

v0.2.28 走了同一条路（发版 PR 合主干 → 改 `CHANGELOG.md` → 同步 main → release-please 建 draft），
量到的结论相反：

| 量 | 实测 |
|---|---|
| 发版提交 `f311f72d` 上 0.2.28 段 | 4 条，含重复的 `6422d4b`，**无** `check-headline` |
| `main` 顶端 `818ac0b2` 上同一段 | 4 条，已去重，**含**手写补记的 `check-headline` |
| draft `v0.2.28` 正文 | 与 `main` 顶端那段逐字一致，只差一个行尾空行 |

关键在于那条 `check-headline`：draft 里写的是
`**gates:** 新增 check-headline —— 对外文档的头条数必须等于当前产物实测 ([#394]) ([e0b4c30])`，
而 #394 的提交与 PR 标题逐字是「`chore(gates): 新增 check-headline 机核对外文档头条数，并修掉它抓出的错数`」——
**两个句子不一样**，前者只存在于我手写进 `CHANGELOG.md` 的文本里。按本文第 30 行
「用 commits 算出的 notes」，那句话根本不该长那样。

而本次又把 v0.2.27 那侧重量：`git show 9ca42bd0:CHANGELOG.md` 的 0.2.27 段实测 **3 条**，
draft 是 246 条——**又与「读 `main` 顶端」矛盾**。两个版本两个方向，本文不能再声称知道它读哪一份。

能站住的是那句改写后的结论：**release 正文来源不单一、机制未定**；因此第 44 行「不动 release-please 配置」
的处置不变——根治手段从来不是相信机器人算得对，而是**点火前逐字核对**。
本文第 30 行「不读 `CHANGELOG.md`」当作已否定的旧推断读，不要据此安排修法。

## 复测换掉一条判据（比机制有用）

`RELEASE_CHECKLIST.md` 2.1 节原本让「比条目数」。0.2.28 就是个反例：去重前后都是 **4 条**
（删一条重复 `product` 的同时补进一条 `check-headline`），**只比数会假绿**。
已改成 `diff /tmp/sec.md /tmp/draft.md`（尾部多一个空行可接受），
`docs/bugfix/README.md` 索引表第 42 行同步改了。

不受影响的结论仍成立：tag 不前移就会反复开假发版 PR——本次 `#400 release 0.2.29` 又是同一形状
（53 条早在 0.2.26 发过），已带 `check-release-pr.sh` 输出关掉；`v0.2.28` 于 05:19Z 发布，锚点前移。
