# 017 工具链升版让主干同一提交由绿转红（clippy 新 lint + wasm 体积超限）

## 现象

主干 `refactor/raw-table` 顶端 `1f422a4` 在 2026-12-23 的定时轮
（run 51455732114）全绿，2026-12-24 起同一定时轮（run 51679495266）
连红五天，代码一字未改。红的只有两个 job：

- `rust · fmt / clippy / test / deny` 死在 Clippy 一步，退出码 101；
  其余步骤（fmt、任务图、死链、数字核对等）在 Clippy 之前全绿，
  nextest 与 deny 被跳过。
- `wasm · Leptos 前端构建` 死在「首屏体积预算」一步，退出码 1；
  其后的浏览器走查等步骤全部被跳过。

连带 #452、#454–#457 五个 PR 全部带着同两条红，被分支保护拦下，
其中纯文档 PR 也不例外。

## 影响面

未出仓库：没有坏产物发出去。影响的是合并通道——主干红着，
任何 PR 都合不进去，且 wasm job 后半段的浏览器门禁连着五天
没有真跑过（跳过不等于通过）。

## 根因

两条红同一个源头：`rust-toolchain.toml` 写的是 `channel = "stable"`，
CI 的 `dtolnay/rust-toolchain@stable` 也不钉版本，工具链升到
1.101 后同一棵树换了判据。

- Clippy 1.101 的 `unnecessary_lazy_evaluations` 新增覆盖
  `bool::then`：`crates/core/src/history.rs` 的 `lag_ratio` 用
  `(self.audited > 0).then(|| …)` 包一个纯算术表达式，
  `-D warnings` 下直接红。分母为零时浮点除法不 panic，
  改 `then_some` 语义不变。
- wasm 体积本来就贴着预算：trunk 只跑 wasm-bindgen、没开
  wasm-opt，产物带约 5 MB 的 name 段，gzip 实测 787,602 B，
  超 786,432 B（768 KiB）预算 1,170 B。升版前同一提交在
  预算内，代码生成略变大就越线——贴线本身才是病，
  预算数字没有问题，不动。

与基线冻结、巡检失败（#435 / #451）无关：那是 audit 通道，
这两条红在 ci 通道，纯文档 PR 上同样出现。

## 修复

- `crates/core/src/history.rs`：`then(|| …)` 改 `then_some(…)`，
  一行，行数与测试数不变，头条数不受影响。
- `crates/web/index.html`：显式加
  `<link data-trunk rel="rust" data-wasm-opt="z" />`，
  让 trunk 在 wasm-bindgen 之后跑 wasm-opt -Oz。
  实测 gzip 787,602 B → 530,792 B（预算的 67%），
  预算一字不改。代价是 trunk 多下载一个 wasm-opt 工具，
  与 wasm-bindgen 同类；离线构建前先联网跑一次填缓存。

为什么不在下游兜：抬预算是把贴线合法化，下次升版照样红；
钉旧工具链是冻结判据，clippy 新 lint 抓的正是真问题。

## 防复发

两道门禁本来就在 CI 里，这次是它们真红了、没人修，
不是没门禁。防的是「主干红五天没人知道」：定时轮已经在跑，
缺的是有人看。合并通道被红堵住时，先查同提交历史轮次
绿没绿过——绿过又没改代码，先怀疑工具链与外部判据，
不要先怀疑这批 PR。

## 证据

- 绿轮 run 51455732114（2026-12-23）、首红 run 51679495266
  （2026-12-24），同一 head `1f422a4`。
- 本地复现：`cargo clippy -p assay-judge -p assay-core -p assay
  -p assay-api -p assay-gates --all-targets --all-features
  -- -D warnings` 在改前报 `history.rs:80` 一处，改后全过。
- 本地 `trunk build --release` + `scripts/web-budget.sh`：
  改前 wasm 超限 1,170 B，改后三项全在预算内。
