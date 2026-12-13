# 016 · 抬头行中文化后 ui-zoom 八视图全红：顶栏在 200% 文字下溢出压住下一行

## 现象

2026-12-12 00:36（UTC+8），`just ui-zoom` 退出码 1，八个视图的 **text2x** 模式全部报同一条重叠：

```
OVERLAP|57%|a"数据集目录" ~ b"证明"
OVERLAPS=1
  ❌ list/text2x：OVERLAPS=1
```

zoom2x（视口缩到 640、DPR 2）八视图全干净。`a"数据集目录"` 是顶栏主导航的第一个链接，
`b"证明"` 是顶栏之下那条抬头口径行里的标签。

## 影响面

- 这一轮把抬头状态行从全大写英文换成中文口径行（A 档），`just check` 的前端门禁就红了。
- **未出仓库**：改动只在工作树，`web/` 冻结产物未被触及（`git status --short web/ history/ baseline/` 为空，
  `just verify-bundle` 报「产物清单一致：9f7daefeafcb（登记 1505 项）」）。
- 真实读者影响：把系统字号放大到 200% 的人，顶栏五个导航链接会被挤成五根竖排的字柱，
  从 56px 的顶栏里溢出去，压住下面那一行（抬头行，或没有抬头行时的首屏正文）。

## 根因

三件事叠一起，前两件是既有缺陷，第三件解释了「为什么它以前是绿的」：

1. **顶栏定高**：`crates/web/style/layout/topbar.css` 的 `.topbar { height: var(--topbar-h) }` 是 56px，
   而吸顶背景条 `.topbar::before` 在 ≥821px 下是 `position: fixed; height: var(--topbar-h)`——
   它跟不住一个变高的顶栏，所以顶栏不能靠长高来容纳放不下的东西。
2. **导航链接可以折行**：`.top-nav a` 没写 `white-space`，默认允许在字之间折。文字 ×2 之后
   五个链接被挤成竖排字柱，从 56px 里溢出去，压到下一行。
3. **门禁的重叠比按较小者面积归一**：`scripts/ui-zoom.sh` 的判据是 `交集 ÷ min(两块文字的总面积)`，
   阈值 `OVERLAP_RATIO=0.34`。旧抬头行是等宽英文 `<b>RECORDS</b>`（约 107px 宽），
   交集占比约 **0.32**，正好卡在阈值之下；换成中文 `<b>证明</b>`（约 44px 宽）后升到 **0.57** → 翻红。
   也就是说：**缺陷是既有的，门禁只是被更窄的标签推过了阈值。**

第 3 条是对照实测出来的，不是推理：`git stash push` → `just web` →
`bash scripts/ui-zoom.sh --only list --out /tmp/ui-zoom-clean` 在干净树（HEAD `c189b13d`）上
报 `OVERLAPS=0`，而同一张截图 `/tmp/ui-zoom-clean/list-text2x.png` 里，导航的竖排字柱
明明白白盖在 `RECORDS` 上。

## 修复

`crates/web/style/layout/topbar.css`：

- `.top-nav` 加 `overflow-x: auto`——放不下时由导航自己横向滚（`auto` 是可滚容器，门禁不判成截断）。
- `.top-nav a` 加 `white-space: nowrap; flex: 0 0 auto`——链接保持一行，不折成字柱。

为什么在这一层修，而不是让顶栏长高：顶栏的吸顶背景条在宽屏是 fixed 的 56px，跟不住变高的顶栏，
长高会让第二行导航落在没有背景条的区域上，滚动时内容从它下面穿过去仍然可读——
那正是这一轮刚在顶栏上删掉 `backdrop-filter` 要避免的形态。

1x 下五个链接一行放得下，盒子与几何基线一字不差（`just ui-geom` 1280 / 820 / 390 三档一致）。
`DESIGN.md` 的「顶栏 `.topbar`」节补了这条口径。

## 防复发

- 门禁已在 `just check` 里：`just ui-zoom`（text2x 是主判据，八视图 × 两模式）。修后全绿。
- **自动化不了的**：这条缺陷之所以能长期绿着，是因为重叠比按较小者面积归一——宽标签会把真重叠
  稀释到阈值以下。要根治得给 `ui-zoom.sh` 补一条不归一的判据（绝对交集面积，或对定高容器单独量
  「内容溢出容器盒」），本次**没有做**：改判据会牵动全站既有擦边形态（角标、下划线、SVG 文字），
  需要单独评估，不能顺手改。
- 纪律：改顶栏这类定高容器里的文字时，跑 `just web && just ui-zoom`，别只看 `verify-ui` / `ui-geom`
  ——它们量的都是 15px 字号下的盒子。

## 证据

- 红：`just ui-zoom` exit 1，八视图 text2x 均为 `OVERLAP|57%|a"数据集目录" ~ b"证明"`
  （截图 `target/ui-zoom/list-text2x.png`）。
- 干净树对照：`git stash push` → `just web` → `bash scripts/ui-zoom.sh --only list --out /tmp/ui-zoom-clean`
  → `OVERLAPS=0`，但截图里重叠可见。
- 修后：`just ui-zoom` exit 0（八视图 × 两模式，45 处省略号警告不判红）；`just ui-geom` 三档一致；
  `just verify-ui` / `verify-ui-keys` / `ui-theme` / `ui-print` / `web-budget` / `clippy-wasm` 全绿；
  `cargo test -p assay-web` 936 passed。
- 未验证：CI 上的 `ui-zoom`（本轮只在前台本地跑）。
