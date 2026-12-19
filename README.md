# 数验 Assay

[![CI](https://github.com/qiaopengjun5162/assay/actions/workflows/ci.yml/badge.svg)](https://github.com/qiaopengjun5162/assay/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

> ## 面向 AI 的高质量数据集测评工具
>
> **数验 Assay = 可信数据体检台**：体检 → 存证 → 证明 → 确权自查，一条链走完，每一步都能被别人重算。
>
> 给浙江 24,397 个数据集做了一次测评（2026-12-08 快照；平台已增至 24,397 条，下次整批重跑刷新）：页面写着 7 个字段，实际给你 92 列，其中 46 列整列是空的；平台自己标了停更。
> 不评好坏，只回答「它说的和它给的是不是一回事」——每条你自己能验，不用信我。

名字里的「验」是**你自己能验**，不是我替你判真伪。

**打开测评结果 → https://qiaopengjun5162.github.io/assay/**　不用注册、不用装东西。
本地跑：`just serve` → http://127.0.0.1:8080

📖 **第一次来？** 看 [使用指南](docs/USER_GUIDE_ZH.md)——网站怎么看、怎么用自己的数据跑同一套检查、结果怎么读。

想离线复核？[下载现成二进制（免装 Rust）→ releases/latest](https://github.com/qiaopengjun5162/assay/releases/latest)
（Linux / macOS / Windows 五平台，每个带 `.sha256`）。复核用的是**本仓库入库的产物**
（`web/data.json`、`web/evidence/`、`web/reports/`），所以先 clone 仓库；下载目录和仓库
目录不同，下面两步要分别在各自的目录里跑，别混在一起：

```bash
# ① 在下载目录：.sha256 里记的是压缩包名，必须和压缩包放在一起才能验
shasum -a 256 -c assay-macos-arm64.tar.gz.sha256
tar xzf assay-macos-arm64.tar.gz                     # 解出 assay 二进制

# ② 回到仓库根目录：用刚解出的二进制复核入库产物（web/ 在这里）
~/Downloads/assay verify-evidence web/data.json web/evidence
~/Downloads/assay verify-reports web/data.json web/reports web/evidence

# 给 CI 用：加 --json 只输出一个文档，退出码与文本模式完全一致（两种结论不会打架）
~/Downloads/assay verify-reports web/data.json web/reports web/evidence --json
```

把 `macos-arm64` 换成你的平台，`~/Downloads` 换成实际下载目录。两条门禁都输出
`500 / 500 份一致`，即离线复核通过——不需要信网页，也不需要联网。

**这两条验的是哪一段，说清楚**：验的是入库的 **500 条样例**（证据字节、报告里印的哈希）。
首页那三个全量聚合数（24,397 体检 / 13,974 超 90 天未更新 / 680 声明不符）不在这两条的范围内——
它们由 `just audit` 重跑得出，全量明细（`out-full/`，8.6 MB）不入库，**这三个数没有门禁**：
要核就当场读入库产物 `web/data.json` 的 `summary`（首页那几格印的就是它，逐字同源）。
`docs/ARTIFACT_FACTS.json` 记的是赛事那批（30 个数据集 / 73 个文件）的计数，由
`check-claims` 逐条机核，不是这三个。别把「500/500 一致」读成「24,397 条都验过了」。
要接进自己的流水线就在 `verify-evidence` 后面加 `--json`：stdout 只出一个文档，
带 `listed` / `matched` / `bad` / `ok` 和逐条结果，退出码与文本模式完全一致
（`ok: false` 与退出码 1 说的同一件事，脚本不用解析人话）。
Windows 下是 `.zip`：先 `certutil -hashfile assay-windows-amd64.zip SHA256` 与发布页的
`.sha256` 对一下，解压得 `assay.exe`，再在仓库根目录跑上面两条 verify（把 `~/Downloads/assay`
换成 `assay.exe` 的完整路径）。

---

## 30 秒看懂

目录里真实的一条，不是我编的例子：

**票务线上交易明细信息** · 南浔区文旅集团

| 平台页面上写着 | 实际点开拿到的 |
|---|---|
| 7 个字段 | **92 列** |
| 应该有人维护 | 其中 **46 列整列是空的** |
| 正常更新 | 平台自己标了 **停更** |

这类问题人工抽查覆盖不了，也不能让模型「读一遍页面」判断——实测模型会在 0 字节的文档上
编出「数据条数：382」。

所以这里只做一件事：**回答「它说的和它给的是不是一回事」，而且每条你自己能验。**

## 三个数字

| 数字 | 含义 |
|---|---|
| **24,397** | 纳入体检的数据集，全量枚举，不是抽样 |
| **13,974**（57.3%）| 超过 90 天没更新；更新滞后中位数 130 天 |
| **680** | 字段清单和实际数据对不上。构成可相加核对：列数不一致 **669** + 字段集合对不上 **8**。另有一类「只是名字差了部门前缀」，不算数据问题（平台的命名习惯），同样属于「和声明不一致」，所以合在一处报、不单列一个更好看的数，这次 3 条；另有 **4,836** 个数据集存在「整列全空」的列 |

## 凭什么信这份结果

不看代码也能验的三条：

1. **证据是原件，不是我的转述。** 每份数据的接口原始响应逐字节存盘、算 SHA-256；
   详情页有按钮，点了浏览器当场把文件取回来重算一遍，对不上就说明证据被动过。
   浏览器、页面印出的复核命令与线上终检用的是同一套字节序，CI 有门禁逐字核对。
2. **结论是数学题，不是我的话。** 「第 3 列恰好有 12 条空值」写成一条定理，交给 Lean 4
   内核穷举验算。改任何一位数字，内核立即报错。
3. **AI 只负责说人话。** 模型拿不到原始数据，只能看事实字典；输出里每个数字都要和事实
   逐个比对，写错就重写，仍不合格标记 `rejected`、页面不显示。

## 三个硬亮点（一张图）

![数验 Assay 三个硬亮点：形式化验证两层、全 Rust 一条工具链、静态托管 0 元/月](docs/highlights.svg)

1. **形式化验证是两层，不是一层。** 数据层 10,767 条定理（`grep -c '^theorem' web/TopProofs.lean`），每条钉一个数据集的数值命题，
   改一位数字 `lake build` 就失败；规则层另写一份**不 import 实现常量**的独立规格
   （`lean/FiresSpec.lean`），与 `checks::fires_core` 在 640 组输入 × 10 条规则上
   逐条对账出 6,400 条结论，另有 18 条阈值边界（7 / 10 / 45 / 400 / 90 / 365 天，
   恰好等于 / 多一天 / 少一天）钉住「>」的唯一实现。**边界：证的是这批数据结论与
   规则规格，不是整个软件正确。**
2. **全 Rust，一条工具链走到底。** judge / core / cli / api / web / gates 六个 crate 共 112,402 行、203 个文件，
   其中前端 43,921 行、**六个里最大的一个**（111 个模块：视图、图表、虚拟列表、无障碍全在里面），
   而它是 Leptos 编译的 WASM——没有一行 TypeScript、没有 `node_modules`；
   1,895 条测试（`cargo nextest list --workspace --all-targets` 实数）、64 条门禁（`Justfile` 的 `gates` 实数）、
   零 `unsafe` 代码（登记表 4 条：两条 `#[allow(dead_code)]`、一条宏展开逼出的 clippy 豁免、
   一条是预算表里那个名字含 unsafe 一词的门禁名；登记后要答「为什么必须例外」三问）。
3. **成本可核算。** GitHub Pages 静态托管，0 元/月；数据库和 LLM 都是可选项，不配
   `ASSAY_LLM_KEY` 也能完整跑批；没有按次计费的环节，断网也能演示。

这三个卖点也能被推翻：每个数字都附了重取命令，见 [docs/highlights.md](docs/highlights.md)。
图可直接插 PPT（`docs/highlights.svg`，1600×1010）。

## 能力全景（一张图）

![数验 Assay 能力全景：五条主线、三层可见性、可见性缺口](docs/capabilities.svg)

页面只露出 8 个视图，但仓库里有 25 个 core 模块、29 个 CLI 子命令、一次跑批留下 15 类产物。
图里逐列对齐「命令 / 产物 / 页面」三种形态，并把**实现了但页面上看不到的**单独列出来
（独立字段基准、准入判定——目前只在 `field_baseline.json` / `admission.json` 这类产物里）。
确权预检卡与合规自查表已接到检查项页底部：`check` 写 `provenance.json`，
`export --provenance` 嵌进 `data.json`，页面原样印；缺清单时页面明说「这批没生成清单」，
不让整块消失——消失会被读成「这批没有确权问题」。

逐条说明与重取命令见 [docs/CAPABILITIES_ZH.md](docs/CAPABILITIES_ZH.md)
（29 个命令分五组、25 个模块分四层、可见性对齐表、确权卡与合规表的真实措辞）。

## 边界（写在最前面，避免误解）

- **不评价准确性**：没有权威数据源可比，评了就是编。
- **样例级**：完整性来自表头 + 5 行样例，不是全量 2.26 亿行。
- **证明证的是推导，不是数据真伪**：快照用 SHA-256 钉住时点，平台数据本身是否真实不在证明范围内。
- **覆盖是前 500 名**：证据 500 份（目录里每一条都能点开自己重算），证明 498 个——
  剩下 2 个数据集的样例是空行，凑不出可证的命题（D116 之后选材认「实拿到行」，缺的
  不再是「只给了表头」的那 109 个）。全量存证约 780 MB，不进 git。

六维里**哪一维算、哪一维不算、为什么不算**，逐条写在 [边界页](docs/BOUNDARIES_ZH.md)；
这一页的每个数字都附了重算命令，对不上就是对不上。

## 自己跑一遍

需要 Rust（`cargo build --release -p assay` 后二进制在 `target/release/assay`）：

```bash
# 批量：赛事接口抽样 30 条，跑完体检→检查项→确权卡/合规表→封存→复核
./target/release/assay check --source hzdata: --limit 30

# 加独立字段基准（赛事目录导出的字段清单 CSV）：把「声明 vs 实际」变成真对照
./target/release/assay check --source hzdata: --limit 30 --field-baseline <csv>

# 单份：只查一个 sourceCode（输入 C）
./target/release/assay check --source hzdata: --id S330000TAB0220210528000532
```

**手上只有一张 CSV**（业务最常见）：不用先转 JSON、也不用接在线接口，`--csv` 直接吃仓库里的示例表，跑的是同一套检查项。

```bash
# 整份 CSV = 一个数据集（默认 table 模式，表头当声明字段）
./target/release/assay --out out-csv check --csv fixtures/csv-table-demo.csv

# 一行一个数据集（目录）：用 --csv-* 把列名指认给它
./target/release/assay --out out-csv-catalog check --csv fixtures/csv-catalog-demo.csv --csv-mode catalog --csv-id code --csv-name title --csv-time updated --csv-dept dept --csv-cycle cycle --csv-desc summary
```

`--csv` 是 `--source csv:<路径>` 的简写。跑完接 `assay export --out <目录> --dest data.json`，就能在浏览器顶栏点「载入我的 data.json」看你这批结果——判定始终在本机，不上传。

拿到别人的一批产物想先看「缺什么、能不能复核」，用 `assay doctor --out <产物目录>`：
只读、不改文件，缺必需件退出码 1，能跑但结论会变弱的（缺目录快照、证明来自实时抓取）
逐条列出来——它需要一个现成的产物目录，所以不放在上面这段可直接照抄的命令里。

只想让对方复算**一条**结论，用 `assay kit --out <产物目录> --dest <目录>`：包里只有原始字节
（`raw/<id>/{detail,preview}.json`）、`seals.txt`（合成封条）、标准 shasum 清单和一份
`RECOMPUTE.md`，**不含二进制**。对方用系统自带的 `shasum` 就能把每条封条自己算一遍，
不用装 Rust、也不用读我们的代码。索引与磁盘字节对不上时它直接拒绝出包，不会打一个
「看起来完整」的包。

---

<details>
<summary><b>工程细节</b>：技术栈 / 命令 / 目录 / 约定（给开发者，普通读者到此为止）</summary>

## 技术栈

**一个 Rust 工作区**：采集、规则、证明生成、静态导出都在 Rust；前端是 Leptos + WASM；
验证器是 Lean 4 内核；模型只在「写人话解释」这一层出现，且输出受数字护栏约束。

比赛：第五元素 · 杭州 2026 AI × 数据创新赛｜赛道 03 AI 基础设施与可信数据

## 现状

| 项 | 状态 |
|---|---|
| 数据接口核验 | 完成：24,397 个数据集，8 线程 26 秒全量枚举，免登录 |
| 全量体检 | 完成：11.7 分钟，0 条详情失败 |
| 证据包 | 完成：**500 份**原始响应（目录里每一条都有），逐份重算 SHA-256 通过 |
| Lean 证明 | 完成：500 名里 498 个可证数据集、10,767 条定理，内核 PASS，全部基于已存证快照 |
| 单数据集报告 | 完成：500 份 Markdown，页面上可直接下载 |
| AI 解释层 | 完成：**500 条**解读（目录里全部），数字护栏 500/500 通过；首轮越界数字自动重写 |
| 前端 | 完成：Leptos + WASM，数据集目录 / 判定规则 / 详情 / 证明 / 部门 / 部门索引 / 证明索引 / 批次对比八视图，刷新可直达，手机可直接看 |
| 工程门禁 | 完成：fmt(Rust+TOML) / clippy / nextest / cargo-deny / lean / 密钥扫描 / 文档 lint |
| 周度巡检 | 完成：每周一全量体检，指标漂移自动开 PR（基线 + 报告），并往 `history/summary.json` 追加一条指标 |
| 语言构成 | Rust 全量（CLI / 库 / WASM 前端 / 构建钩子）；线上为 WASM 版。仓库内仍有 Python 写的文档类门禁，正在逐批搬进 `crates/gates` |

## 快速开始

```bash
# 0) 环境：Rust 1.88+、Lean 4（elan）、trunk
rustup target add wasm32-unknown-unknown
cargo install trunk --locked        # 或下载预编译二进制
cargo install cargo-nextest cargo-deny taplo-cli typos-cli just
./scripts/install-git-hooks.sh      # Conventional Commits 校验

# 1) 本地完整检查（不联网）：格式 + clippy + 测试 + 依赖审计 + 拼写 + 证明门禁
just check
just clippy-wasm

# 2) 小样本端到端自检（联网，约 90 秒）：200 条 → 数据集目录 → 解读 → 证据 → 证明
just smoke

# 3) 全量跑批（联网，约 14 分钟）
just all

# 4) 本地预览
just serve
```

拆开跑（`all` 就是这八步）：

```bash
just audit 8 0      # 1) 体检：线程数 8，0 = 全部
just report         # 2) 聚合 → summary.json / leaderboard.md（数据集目录）
just explain 500    # 3) 解释层（需要 LLM key；先跑 just probe 验证配置）
just evidence 100   # 4) 证据包：原始响应 + SHA-256
just prove 100      # 5) 生成定理并跑 Lean 内核
just reports 100    # 6) 单数据集报告 → web/reports/*.md
just history        # 6b) 跑批历史：把本轮指标追加进 history/summary.json（补跑旧快照用 just history 2026-12-08）
just export 500     # 7) 导出 web/data.json（history 一并嵌进站点的曲线数据）
just web            # 8) 构建 WASM 前端 → crates/web/dist
just tamper         # 篡改演示：内核必须拒绝
just drift          # 周度漂移对比：拿基线比本轮 summary.json
just pack 2026-12-08  # 审计包：打成交付用单文件（含 shasum 清单）
```

`out-full/` 不入库（全量明细 8.7 MB），换目录跑批用变量覆盖：`just out=out-smoke audit 8 200`。

**审计包**（`just pack <日期> [commit] [gpg-key]`）产出 `dist/assay-audit-<日期>.tar.gz`，包内自带
`VERIFY.md` 与标准 `MANIFEST.sha256`。对方解压后一条命令验完全部文件，不需要装本工具。
**对外交付时把 commit 带上**（`just pack 2026-12-08 $(git rev-parse --short HEAD)`），
清单里的 `commit` 字段就钉住了这包对应哪版代码；不传也能打，只是追溯信息留空：

```bash
tar xzf assay-audit-2026-12-08.tar.gz && cd assay-audit-2026-12-08
shasum -a 256 -c MANIFEST.sha256
```

**哈希证明「没被改」，证明不了「谁给的」。** 要来源保证，给第三个参数传 GPG 密钥：

```bash
just pack 2026-12-08 $(git rev-parse --short HEAD) "$(git config user.email)"
```

产物是同目录的 `dist/assay-audit-<日期>.tar.gz.asc`，对方 `gpg --verify <.asc> <.tar.gz>`
看到 `Good signature` 才说明这包出自那把密钥。**两个文件要一起发**——只发包不 `.asc`，等于没签。
不传密钥时包内 `MANIFEST.json` 的 `signature.state` 写的是 `unsigned`，`VERIFY.md` 里也明写
「本包未签发」，不会让人把「哈希全绿」误当成「来源可信」。

同样输入两次打包字节一致，所以包本身可以当批次指纹；`dist/` 因此不入库。

周度巡检由 `.github/workflows/audit.yml` 每周一自动跑一遍全量体检，指标漂移就开 PR
（基线 + 报告），口径与阈值见 [docs/audit/README.md](docs/audit/README.md)。
同一趟会往 `history/summary.json` 追加一条**原始计数**（不记问题分：权重一改分数就不可比），
站点在两点以上时画成曲线，见 [D31](docs/DECISIONS.md)。

> **快照已冻结**：体检快照对应 2026-12-08 的全量体检（24,397 条）；
> 证据与证明对应 2026-12-08 的 500 条原始响应复核。
> 两个日期属于两批动作，页头「体检于」指前者，证据卡里的「抓取时间」指后者
> （见 [D26](docs/DECISIONS.md)）。
> `just all` 会用当天数据重跑，数字会漂移；路演/引用前不要执行，除非确实要刷新时点。

## 架构（一张图）

![数验 Assay 模块架构：四层依赖、机器核对的纯度边界、未来扩展点](docs/architecture-modules.svg)

图上四层与「纯判定 6 个模块」不是示意，而是逐条对应
`crates/gates/src/arch.rs` 的 `PURE_MODULES` 与 `ALLOWED_EDGES`：
依赖方向、纯度、一个概念一处实现，都由 `just check-arch` / `just check-invariants` 机核，
改代码不改图会被门禁抓住。文字版契约见 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)。

## 目录结构

```
assay/
├── Cargo.toml               # workspace：judge / core / cli / api / web / gates
├── Justfile                 # 唯一入口，本地与 CI 跑同一套命令
├── crates/
│   ├── judge/               # 纯判定层（无 IO）：16 个模块 checks / scoring / matrix /
│   │                        #   guard / bundle / util / measure / raw_table，零内部依赖
│   ├── core/                # 库：25 个模块，按四层组织（见图），re-export judge
│   │   ├── ① 纯判定（无 IO）   已搬进 `judge/`，core 侧 re-export
│   │   ├── ② 采集与存证       api(trait) / hzdata·news·fixture_source / audit /
│   │   │                      evidence / redact / pack / raw_table / model / config
│   │   ├── ③ 结论与产物       aggregate / export / single / proof·lean / policy /
│   │   │                      admission / field_baseline / drift / history / diff / toolchain
│   │   └── ④ 合规与 AI        provenance / explain / eval / aigc / ui
│   ├── cli/                 # 二进制 assay（audit/proof/verify/policy/eval/kit…）
│   ├── api/                 # 只读查询（axum + sqlx/Postgres），依赖 core
│   ├── web/                 # Leptos + WASM 前端（trunk 打包），零内部依赖
│   └── gates/               # 构建期钩子与边界门禁（CSS 拼接 / sw 指纹 / 三道扫描），谁都不依赖
├── web/                     # 数据产物：data.json / policy.json / evidence/ / reports/ / TopProofs.lean
├── data/                    # 聚合结果快照（可离线核对）
├── fixtures/                # 黄金文件（CI 用，不联网）
├── ci/                      # 证明门禁脚本
└── docs/                    # 架构、需求、决策、路演稿
```

## 关键约定

**指标口径**：对齐 GB/T 36344-2018 六维（规范性、完整性、准确性、一致性、时效性、可访问性）。
只实现可自动计算的维度；准确性明确写「不评价」。

**字段一致性分三类**（第一版最大的坑）：

| 分类 | 含义 | 是否算问题 |
|---|---|---|
| 列数不一致 | 声明 9 列、样例 8 列 | 是 |
| 字段集合不一致 | 列数相同、名字对不上且非前缀 | 是 |
| 仅命名不一致 | 声明名 = 部门前缀 + 样例名 | 否 |

**问题分只用于排序**，不是科学指标；权重写在 `scoring.rs` 里，可对着代码复核。

**模型的位置**：只在解释层。它拿不到原始数据，只能看事实字典；输出里的每个数字都要和事实
逐个比对，最多 3 个；不合格重写一次，仍不合格标记 `rejected`、页面不展示。
**关掉大模型，可复核四件套——报告、证据、证明、数据集目录——一字不少**：解释层是独立子命令，主管道零 AI 也出全套。

**LLM key / 端点 / 模型**：从环境变量或本机 Hermes 配置读，不打印、不入库。

| 变量 | 作用 | 例 |
|---|---|---|
| `ASSAY_LLM_KEY` | key | `sk-...` |
| `ASSAY_LLM_BASE` | 端点 | `https://platform.yeta.ai/v1` |
| `ASSAY_LLM_MODEL` | 模型名 | `deepseek-v4.1-flash` |
| `ASSAY_LLM_PROXY` | 代理 | `socks5h://127.0.0.1:7890` |

不设就走配置文件里的值，再不行才用兜底值。端点带 `/anthropic` 按 Anthropic messages 发，
其余按 OpenAI 兼容发——换渠道不用改代码。也可以 `assay explain --provider <名称>` 直接选提供商（`anthropic` / `openai` / `deepseek` / `openrouter` / `ollama` / `custom`），它只填默认端点与协议；`ASSAY_LLM_BASE` 等环境变量仍可覆盖端点。`custom` 或不给 `--provider` 时退回上面那句地址启发式，老配置一字不改照样跑。

配置对不对，一条命令就能验（只发一次请求，不跑批）：

```bash
assay explain --probe
# 提供商 auto
# 端点   https://platform.yeta.ai/v1/chat/completions
# 模型   deepseek-v4.1-flash
# 协议   openai-chat
# key    <已隐藏，来源：本机配置文件 ~/.hermes/profiles/ai/config.yaml>
# 代理   直连
# 响应   "可以"  1.9s
```

旧名 `DATAPROOF_LLM_KEY` 在过渡期仍可用（读到时会在 stderr 提示一次）。

## 产物

| 文件 | 内容 |
|---|---|
| `out-full/items.jsonl` | 24,397 条体检明细（不进 git，可重建） |
| `out-full/summary.json` | 聚合结论 + 2,500 个部门维度 |
| `out-full/leaderboard.md` | 数据集目录前 50 条（文件名沿用历史产物名） |
| `out-full/leaderboard_dept.md` | 按部门分组的目录前 25 条 |
| `out-full/explanations.json` | 500 条 AI 解读 + 护栏结果 |
| `out-full/evidence.json` | 500 份证据包索引（含 SHA-256） |
| `out-full/proofs.json` | 498 个可证数据集的定理元信息 |
| `out-full/TopProofs.lean` | 10,767 条定理（498 个数据集），`lean` 退出码 0 |
| `web/data.json` | 前端数据（500 条明细） |
| `web/reports/*.md` | 前 500 名单数据集报告（字段差异、原始样例、证据哈希）；入库这批**不含 AI 解读段**，解读在详情页 |
| `crates/web/dist/` | 打包后的静态站 |

## 文档

- [docs/START_HERE_ZH.md](docs/START_HERE_ZH.md) — **第一页**：给第一次打开仓库的 AI/接手的人——先读什么、做到哪了、还剩什么、怎么接着做
- [docs/TEAM_DAY_ONE.md](docs/TEAM_DAY_ONE.md) — 新队友第一天怎么加入（10 分钟上手，先读这个）
- [docs/REQUIREMENTS.md](docs/REQUIREMENTS.md) — 需求、范围、验收标准、指标定义
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) — 分层、数据流、模块契约、不变量
- [docs/DECISIONS.md](docs/DECISIONS.md) — 关键技术决策与理由
- [docs/PITCH.md](docs/PITCH.md) — 6 分钟路演稿
- [docs/DEMO_DAY_CARD_ZH.md](docs/DEMO_DAY_CARD_ZH.md) — 赛前作战卡：上台前 60 秒速查、质疑秒回、五句不能说、应急降级
- [docs/QA_POSITIONING_ZH.md](docs/QA_POSITIONING_ZH.md) — 对外答疑与定位：常见质疑怎么答、技术概念大白话、边界与路线判断
- [docs/BOUNDARIES_ZH.md](docs/BOUNDARIES_ZH.md) — 边界页：五维怎么算、准确性为什么不评，每个数字都附重算命令
- [docs/COMMITMENTS_ZH.md](docs/COMMITMENTS_ZH.md) — 公开承诺清单：每条承诺后面跟一条能执行的反例检查
- [docs/APPEALS_ZH.md](docs/APPEALS_ZH.md) — 误判申诉：什么算判错、要带什么、多久回、改法不许动历史产物
- [docs/VERIFY_WITHOUT_RUST_ZH.md](docs/VERIFY_WITHOUT_RUST_ZH.md) — 不装 Rust 也能验：三条系统命令 + 期望输出 + 它们证明不了什么
- [docs/SUBMISSION.md](docs/SUBMISSION.md) — 一页版提交材料
- [docs/HANDOFF.md](docs/HANDOFF.md) — 给接手的 AI/开发者的工作规则
- [crates/core/examples/README.md](crates/core/examples/README.md) — 两个可运行示例：把内核接到你自己的数据上

## 数据来源

浙江省公共数据开放平台 `data.zjzwfw.gov.cn`：

```
POST /dopServer/dataCatalog/dataQueryPage            目录（current/size 分页）
POST /dopServer/dataCatalog/catalogDetail/{id}       字段定义
POST /dopServer/dataCatalog/catalogDataPreview/{id}  表头 + 5 行样例
```

全部免登录。体检枚举 2026-12-08，证据复核 2026-12-08。平台接口可能变更，
快照落盘后不依赖实时接口。

---

</details>

## License

MIT © 2026 Paxon Qiao
