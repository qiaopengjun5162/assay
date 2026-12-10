# 数验 Assay · 供应链策略

> 这份文档回答 `cargo-deny` 答不出的问题：每条规则**为什么**存在、例外为什么可以接受、出事谁改。
> 机器能判的部分以 `deny.toml` + `cargo deny check` 为准；本文只补「为什么」和「怎么复核」，不替代配置。
>
> 基线日期：**2026-12-05**（`deny.toml` 与 `Cargo.lock` 当日状态）。
> 数字来源：`cargo metadata --locked --offline`（349 个包，与 `Cargo.lock` 的 `[[package]]` 数一致）
> 与 `cargo deny check` 实跑输出；不是手抄，也不是估算。

## 0. 现状速览

| 项 | 实测值（2026-12-05） | 依据 / 复核 |
|---|---|---|
| 工作区 crate | 4（`assay-core` / `assay` / `assay-api` / `assay-web`） | `Cargo.toml` 的 `[workspace] members`；`cargo metadata` 的 `workspace_members` |
| `Cargo.lock` 包条目 | 349 | `grep -c '^\[\[package\]\]' Cargo.lock` |
| 第三方包总数 | 345 | `cargo metadata` 里 `source` 非本工作区的包 |
| 直接第三方依赖（按 crate 去重） | 20 | 4 个成员的 `deps` 并集，去掉工作区内部 path 依赖 |
| 间接第三方依赖 | 325（345 − 20） | 同上 |
| git 依赖 | 0 | `cargo metadata` 的 `source` 全部是 crates.io registry |
| `openssl` / `openssl-sys` | 0 | `cargo tree -i openssl-sys` 应报 not found |
| `cargo deny check` | `advisories ok, bans ok, licenses ok, sources ok` | `cargo deny check`（本机 2026-12-05 实跑） |

**复核一条命令**：

```bash
# 本机已有 registry 缓存时用 --offline；新环境去掉 --offline 让 cargo 拉索引
cargo metadata --format-version 1 --locked --offline \
  | python3 -c 'import json,sys; m=json.load(sys.stdin); print("packages", len(m["packages"]), "members", len(m["workspace_members"]))'
cargo deny check
```

### 0.1 直接依赖（20 个）

> 统计口径：4 个工作区成员的**直接**第三方依赖，同一个 crate 只算一次。
> 版本取自当前 `Cargo.lock`。

| crate | 版本 | 许可证 |
|---|---|---|
| `axum` | 0.8.9 | MIT |
| `clap` | 4.6.7 | MIT OR Apache-2.0 |
| `console_error_panic_hook` | 0.1.7 | Apache-2.0/MIT |
| `flate2` | 1.1.11 | MIT OR Apache-2.0 |
| `gloo-net` | 0.6.0 | MIT OR Apache-2.0 |
| `leptos` | 0.7.8 | MIT |
| `serde` | 1.0.229 | MIT OR Apache-2.0 |
| `serde_json` | 1.0.154 | MIT OR Apache-2.0 |
| `sha2` | 0.10.9 | MIT OR Apache-2.0 |
| `sqlx` | 0.8.6 | MIT OR Apache-2.0 |
| `tar` | 0.4.46 | MIT OR Apache-2.0 |
| `thiserror` | 2.0.12 | MIT OR Apache-2.0 |
| `tokio` | 1.54.1 | MIT |
| `tower-http` | 0.6.11 | MIT |
| `tracing` | 0.1.44 | MIT |
| `tracing-subscriber` | 0.3.23 | MIT |
| `ureq` | 2.12.1 | MIT OR Apache-2.0 |
| `wasm-bindgen` | 0.2.130 | MIT OR Apache-2.0 |
| `wasm-bindgen-futures` | 0.4.80 | MIT OR Apache-2.0 |
| `web-sys` | 0.3.107 | MIT OR Apache-2.0 |

复核某个 crate 是谁带进来的：

```bash
cargo tree -i <crate>
```

### 0.2 许可证分布（345 个第三方包，按 crate 计数）

> 同一表达式里出现 `OR` 的，只要有一个可选分支在 `deny.toml` 白名单里，`cargo-deny` 就判通过；
> 出现 `AND` 的，所有分支都必须允许。斜杠写法（`MIT/Apache-2.0`）是 SPDX 的旧式 `OR`，
> `cargo-deny` 仍能解析——这也是 `licenses ok` 的原因之一。

| 包数 | 许可证表达式 |
|---:|---|
| 180 | `MIT OR Apache-2.0` |
| 69 | `MIT` |
| 26 | `Apache-2.0 OR MIT` |
| 18 | `Unicode-3.0` |
| 12 | `MIT/Apache-2.0` |
| 7 | `Zlib` |
| 4 | `Unlicense OR MIT` |
| 3 | `(MIT OR Apache-2.0) AND Unicode-3.0` |
| 3 | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` |
| 2 | `Apache-2.0 OR BSL-1.0 OR MIT` |
| 2 | `Apache-2.0/MIT` |
| 2 | `BSD-2-Clause OR Apache-2.0 OR MIT` |
| 2 | `CDLA-Permissive-2.0` |
| 2 | `ISC` |
| 2 | `Unlicense/MIT` |
| 1 | `0BSD OR MIT OR Apache-2.0` |
| 1 | `Apache-2.0` |
| 1 | `Apache-2.0 AND ISC` |
| 1 | `Apache-2.0 OR BSL-1.0` |
| 1 | `Apache-2.0 OR ISC OR MIT` |
| 1 | `BSD-3-Clause` |
| 1 | `BSL-1.0` |
| 1 | `MIT AND BSD-3-Clause` |
| 1 | `MIT OR Apache-2.0 OR LGPL-2.1-or-later` |
| 1 | `MIT OR Zlib OR Apache-2.0` |
| 1 | `Zlib OR Apache-2.0 OR MIT` |

复核：

```bash
cargo metadata --format-version 1 --locked --offline \
  | python3 -c '
import json,sys,collections
m=json.load(sys.stdin); members=set(m["workspace_members"])
c=collections.Counter(p.get("license") or "NO-LICENSE-FIELD"
                      for p in m["packages"] if p["id"] not in members)
for k,v in sorted(c.items(), key=lambda x:(-x[1], str(x[0]))): print(v,k)
print("total", sum(c.values()))
'
```

---

## 1. `deny.toml` 逐条对照

> 原则：**`deny.toml` 里有、这里就有；这里写了、`deny.toml` 里必须能指到。**
> 位置格式 `deny.toml:行号` 以 2026-12-05 的文件为准。

### 1.1 `[graph]` 依赖图范围

| 配置项 | 位置 | 现值 | 为什么这么设 | 复核 |
|---|---|---|---|---|
| `targets` | `deny.toml:25-33` | `[]`（空，示例被注释） | 不裁剪目标，所有 target 都参与检查。单平台项目若只留一个 target，会把别的平台专属依赖藏起来 | `cargo deny check` 输出里不应出现「target 被跳过」的提示 |
| `exclude` | `deny.toml:41` | 未启用（注释） | 不做整棵子树的强制剪枝；剪枝是重锤，会把整条传递链一起藏掉 | 直接读 `deny.toml:41` |
| `all-features` | `deny.toml:45` | `false` | 默认不启用全部 feature；要查全 feature 时在命令行显式加 `--all-features`，避免 CI 与本地口径不一致 | `cargo deny check --all-features` |
| `no-default-features` | `deny.toml:48` | `false` | 同上：不静默关默认 feature，默认按 `Cargo.toml` 的真实构建口径走 | 直接读 `deny.toml:48` |
| `features` | `deny.toml:51` | 未启用（注释） | 不在配置文件里固定 feature 集合，避免与命令行冲突 | 直接读 `deny.toml:51` |

### 1.2 `[output]` 输出

| 配置项 | 位置 | 现值 | 为什么这么设 | 复核 |
|---|---|---|---|---|
| `feature-depth` | `deny.toml:60` | `1` | 诊断里带 feature 边时只展开一层；依赖图很大，展开太深全是噪音，真正要看的 crate 反而找不到 | `cargo deny check` 的诊断输出 |

### 1.3 `[advisories]` 安全公告

| 配置项 | 位置 | 现值 | 为什么这么设 | 复核 |
|---|---|---|---|---|
| `ignore` | `deny.toml:72-87` | `[]`（空） | **只写「现在真的命中、且确实可接受」的项**。历史上有两条 `unmaintained`（`paste`、`proc-macro-error2`），RustSec 后来改了受影响范围，检查已不命中；留着只会让人误以为「有两条警告被压住」，且真问题回来时也会被「已经忽略过」掩盖。看到 `warning[advisory-not-detected]` 就该删对应 ignore | `cargo deny check advisories` |
| `db-path` | `deny.toml:67` | 默认（注释） | 用 `$CARGO_HOME/advisory-dbs`；不写死本机路径，换机器不用改配置 | `echo $CARGO_HOME/advisory-dbs` |
| `db-urls` | `deny.toml:69` | 默认（注释） | 用官方 RustSec 库；不引第三方镜像，避免「数据库来源不可信」 | `cargo deny check advisories` |
| `git-fetch-with-cli` | `deny.toml:92` | 默认（注释） | 默认用内置 git 库；只有特殊认证需求才切到命令行 git | 直接读 `deny.toml:92` |

**政策边界（`deny.toml` 未显式写，属本项目约定）**：`ignore` 只允许用于 `unmaintained`；
`vulnerability` 与 `unsound` **一律不放行**，出问题必须真修。依据见 `docs/DECISIONS.md` D17。
当前 `ignore` 为空，所以这条边界还没有被任何例外用到。

### 1.4 `[licenses]` 许可证

| 配置项 | 位置 | 现值 | 为什么这么设 | 复核 |
|---|---|---|---|---|
| `allow` | `deny.toml:101-112` | 8 条，见下节 | 只放行依赖树里真实出现、且是 OSI 认可自由许可证的项；不放行 GPL/AGPL | `cargo deny check licenses` |
| `confidence-threshold` | `deny.toml:117` | `0.8` | 从许可证正文识别时要求较高相似度；太低会把「像 MIT」的文本误判成 MIT | `cargo deny check licenses` |
| `exceptions` | `deny.toml:120-124` | `[]`（空） | 不做按 crate 的许可证例外；当前没有需要单独放行的 crate | 直接读 `deny.toml:120-124` |
| `[[licenses.clarify]]` | `deny.toml:129-142` | 未启用（注释） | 目前所有 crate 的许可证元数据都够用，不需要人工澄清；一旦有 crate 缺元数据，再按「crate + SPDX 表达式 + license-files 哈希」补 | `cargo deny check licenses` |

**为什么是这 8 条**：`MIT` / `Apache-2.0` / `Unicode-3.0` 是项目自身与 Rust 生态的基线；
`Zlib` / `ISC` / `BSD-3-Clause` / `BSL-1.0` / `CDLA-Permissive-2.0` 全部来自 TLS / 前端依赖链的
**传递依赖**（`ring`、`slotmap`、`konst`、`webpki-roots` 等），没有一条是本项目直接选的。
卡住它们等于卡住 `ureq` / `leptos` 的整条链，收益为零。依据见 `docs/DECISIONS.md` D17。

### 1.5 `[licenses.private]` 私有 crate

| 配置项 | 位置 | 现值 | 为什么这么设 | 复核 |
|---|---|---|---|---|
| `ignore` | `deny.toml:149` | `false` | 不豁免未发布的工作区 crate；本仓库 6 个 crate 都按正常许可证检查，避免「自研代码不查」的口子 | `cargo deny check licenses` |
| `registries` | `deny.toml:153-155` | `[]`（空） | 没有私有 registry；不写不存在的地址，免得读者以为有内部源 | 直接读 `deny.toml:153-155` |

### 1.6 `[bans]` 禁用与重复

| 配置项 | 位置 | 现值 | 为什么这么设 | 复核 |
|---|---|---|---|---|
| `multiple-versions` | `deny.toml:162` | `warn` | 重复版本先告警不阻断：当前确实有 `thiserror 1/2`、`hashbrown` 多版本等传递重复，强行 deny 会让每次升级都红；但告警必须被看见 | `cargo deny check bans` |
| `wildcards` | `deny.toml:164` | `allow` | 允许 `*` 版本要求；当前直接依赖都是显式 semver，workspace 内是 path 依赖，没有真正裸 `*` | `grep -rn '\*"' crates/*/Cargo.toml` |
| `highlight` | `deny.toml:170` | `all` | 重复版本诊断同时高亮「最低版本」与「最短路径」，排查时两种线索都要 | `cargo deny check bans` |
| `workspace-default-features` | `deny.toml:174` | `allow` | 不限制工作区成员的 default feature；本仓库自己的 crate 由 clippy/测试把关 | `cargo deny check bans` |
| `external-default-features` | `deny.toml:178` | `allow` | 不限制外部 crate 的 default feature；`ureq`/`leptos` 的默认 feature 是正常用法 | `cargo deny check bans` |
| `allow` | `deny.toml:180-183` | `[]`（空） | 没有「白名单才能用」的 crate | 直接读 `deny.toml:180-183` |
| `deny` | `deny.toml:185-191` | `[]`（空） | **当前没有硬禁的 crate**；`openssl-sys` 不是靠这条禁的，见第 3 节 | `cargo deny check bans` |
| `[[bans.features]]` | `deny.toml:196-214` | 未启用（注释） | 不做按 crate 的 feature 黑/白名单；当前没有「必须只开 rustls、不许开 openssl」这类硬约束 | 直接读 `deny.toml:196-214` |
| `skip` | `deny.toml:217-220` | `[]`（空） | 不跳过任何重复版本检测；跳过一个就等于对它永久闭嘴 | 直接读 `deny.toml:217-220` |
| `skip-tree` | `deny.toml:225-228` | `[]`（空） | 不做整棵子树的重复豁免；理由同上，而且 `skip-tree` 还会连带藏掉传递依赖 | 直接读 `deny.toml:225-228` |

**2026-12-05 实测的重复版本告警**（`warn`，不阻断）：
`convert_case` ×2、`getrandom` ×2、`hashbrown` ×3、`redox_syscall` ×2、`syn` ×2、
`thiserror` ×2（1.0.69 / 2.0.12）、`thiserror-impl` ×2、`windows-sys` ×3、
`windows-targets` ×2，以及各 `windows_*` 目标 crate ×2。

### 1.7 `[sources]` 来源

| 配置项 | 位置 | 现值 | 为什么这么设 | 复核 |
|---|---|---|---|---|
| `unknown-registry` | `deny.toml:236` | `warn` | 非 crates.io registry **告警不阻断**。当前没有第二来源；若未来接内部 registry，先看到告警再决定是否放行 | `cargo deny check sources` |
| `unknown-git` | `deny.toml:239` | `warn` | git 依赖**告警不阻断**，且 `allow-git = []`。注意：这是「告警」不是「硬禁」，见第 3 节 | `cargo deny check sources` |
| `allow-registry` | `deny.toml:242` | `["https://github.com/rust-lang/crates.io-index"]` | 只认 crates.io 官方索引；代码来源单一，审计面最小 | `cargo deny check sources` |
| `allow-git` | `deny.toml:244` | `[]` | 不允许任何 git 源；当前也没有 git 依赖，配置与事实一致 | `cargo tree --prefix none \| grep 'git+'` 应无输出 |
| `[sources.allow-org] github` | `deny.toml:248` | `[]` | 不允许按 GitHub 组织批量放行 git 源；逐 URL 放行比按组织放行更难被滥用 | 直接读 `deny.toml:246-252` |
| `[sources.allow-org] gitlab` | `deny.toml:250` | `[]` | 同上 | 同上 |
| `[sources.allow-org] bitbucket` | `deny.toml:252` | `[]` | 同上 | 同上 |

---

## 2. 许可证白名单（逐条理由）

> 这张表是 `deny.toml:[licenses].allow` 的人话版。**允许 = 出现在 allow 列表**；
> 不在这个列表里的许可证，即使没有依赖选中它，也按「不允许」处理。

| 许可证标识 | 是否允许 | 理由 | `deny.toml` 位置 |
|---|---|---|---|
| `MIT` | ✅ 允许 | 宽松许可，保留版权声明即可；Rust 生态最常见的双许可之一 | `deny.toml:102` |
| `Apache-2.0` | ✅ 允许 | 宽松许可，含专利授权；与 MIT 并列的生态基线 | `deny.toml:103` |
| `Unicode-3.0` | ✅ 允许 | Unicode 数据文件（`icu_*`、`unicode-*`）的标准许可，OSI 认可 | `deny.toml:104` |
| `Zlib` | ✅ 允许 | 宽松许可；来自 `ring` / `miniz_oxide` 等传递依赖 | `deny.toml:107` |
| `ISC` | ✅ 允许 | 宽松许可；来自 TLS / WebPKI 链 | `deny.toml:108` |
| `BSD-3-Clause` | ✅ 允许 | 宽松许可；来自 `ring` 等传递依赖 | `deny.toml:109` |
| `BSL-1.0` | ✅ 允许 | Boost Software License，OSI 认可；来自 `konst` 等传递依赖 | `deny.toml:110` |
| `CDLA-Permissive-2.0` | ✅ 允许 | 数据许可，OSI 认可；来自数据/字典类传递依赖 | `deny.toml:111` |
| `GPL-2.0` / `GPL-3.0` | ❌ 不允许 | 强 copyleft，会传染整个分发物；不在 allow 列表 | — |
| `AGPL-3.0` | ❌ 不允许 | 网络使用也触发 copyleft，风险最高；不在 allow 列表 | — |
| `LGPL-2.1-or-later` | ❌ 不允许（但当前未选中） | 依赖树里只以 `MIT OR Apache-2.0 OR LGPL-2.1-or-later` 的**可选分支**出现，实际选的是 MIT/Apache；allow 列表不放行 LGPL 本身 | — |
| `0BSD` | ⚠️ 未单列（当前未选中） | 只以 `0BSD OR MIT OR Apache-2.0` 出现，由 MIT/Apache 分支满足；不单独放进全局 allow | — |
| `Unlicense` | ⚠️ 未单列（当前未选中） | 只以 `Unlicense OR MIT` / `Unlicense/MIT` 出现，由 MIT 分支满足 | — |
| `BSD-2-Clause` | ⚠️ 未单列（当前未选中） | 只以 `BSD-2-Clause OR Apache-2.0 OR MIT` 出现，由 Apache/MIT 分支满足 | — |
| `LLVM-exception` | ⚠️ 未单列（当前未选中） | 只以 `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` 出现，由 Apache/MIT 分支满足 | — |

**为什么这些「未单列」也能过**：`cargo-deny` 对 SPDX 表达式做逻辑判断——
`A OR B` 只要有一个分支被允许就通过，`A AND B` 要求两个都被允许。
所以 `0BSD OR MIT OR Apache-2.0` 不会因为 `0BSD` 不在 allow 里而失败。
**这不算例外**，因为最终被使用的分支仍是白名单内的许可证。

复核：

```bash
cargo deny check licenses
# 想只看某个 crate 的许可证来源：
cargo tree -i <crate> --format '{p} {l}'
```

---

## 3. 禁用项与例外

### 3.1 禁用 / 限制项

| 项 | 当前状态 | 依据 | 说明 |
|---|---|---|---|
| git 依赖 | **告警，未硬禁** | `deny.toml:239` `unknown-git = "warn"`；`deny.toml:244` `allow-git = []` | 引入 git 依赖会告警但**不会失败**。当前依赖树 0 个 git 源，所以规则没有实际触发。想硬禁就把 `unknown-git` 改成 `"deny"` |
| 非 crates.io registry | **告警，未硬禁** | `deny.toml:236` `unknown-registry = "warn"`；`deny.toml:242` | 同上；当前只有 crates.io |
| `openssl` / `openssl-sys` | **未显式禁，但事实不存在** | `bans.deny = []`；TLS 走 `rustls`（`ureq` 默认 rustls、`sqlx` 开 `tls-rustls`） | 不是靠 `bans.deny` 禁的，是靠特性选择避免的。换成 `native-tls` / `openssl` 特性会把它带进来；CI 的 `cargo deny check` 不会单独拦它（许可证仍可能通过），所以加依赖时要人工看 `cargo tree` |
| 裸 `*` 版本要求 | **允许** | `deny.toml:164` `wildcards = "allow"` | 当前没有真正裸 `*`；若新增，先确认是否必要 |
| 重复版本 | **告警** | `deny.toml:162` `multiple-versions = "warn"` | 见 1.6 的实测列表 |

复核：

```bash
cargo tree -i openssl-sys          # 期望：package ID specification `openssl-sys` did not match any packages
cargo tree --prefix none | grep 'git+' || echo "no git deps"
cargo deny check sources bans
```

### 3.2 例外

**当前无例外。**

| 例外清单 | 现值 | 结论 |
|---|---|---|
| `[advisories].ignore` | `[]` | 无安全公告例外 |
| `[licenses].exceptions` | `[]` | 无按 crate 的许可证例外 |
| `[bans].allow` | `[]` | 无强制白名单 |
| `[bans].deny` | `[]` | 无硬禁 crate |
| `[bans].skip` / `skip-tree` | `[]` / `[]` | 无重复版本豁免 |

> 历史说明：D17 曾经为 `paste`、`proc-macro-error2` 两条 `unmaintained` 公告加过 `ignore`。
> RustSec 后续调整受影响范围后，这两条已不再命中，因此当前 `ignore` 为空。
> 两个 crate 仍在依赖树里（编译期宏依赖），但不在运行时二进制里；若哪天重新命中，
> 再按「crate + advisory ID + 影响面 + 复核条件」重新登记，而不是提前留一条空 ignore。

复核：

```bash
cargo deny check advisories
# 如果输出 warning[advisory-not-detected]，说明某条 ignore 已失效，应删除
```

---

## 4. 升级节奏与 CI

### 4.1 现状：没有自动升级机器人

`.github/` 下**没有** `dependabot.yml`，也没有 Renovate 配置。依赖升级目前是**手动**动作：

- `cargo update` **不在 CI 里**；CI 用 `--locked`，锁文件不动。
- `cargo update` 只在本地或专门的「依赖升级」PR 里跑，跑完必须带 `Cargo.lock` 一起提交。

复核：

```bash
ls .github/dependabot.yml .github/renovate.json 2>/dev/null || echo "no dependency bot"
grep -n -- '--locked' .github/workflows/ci.yml
```

### 4.2 建议节奏

| 频率 | 动作 | 目的 |
|---|---|---|
| 每周一次（建议与 `audit` 周检同日） | `cargo update --dry-run` 看有哪些可升；只处理 patch / 安全相关 | 不让依赖漂太久，diff 小到能看懂 |
| 每月一次 | 实际执行 `cargo update`，提交 `Cargo.lock`，跑 `cargo deny check` + 全量测试 | 把「可升级」变成「已升级并验证」 |
| 收到 RustSec 高危公告时 | 立即 `cargo update -p <crate>`，必要时改特性或换依赖 | `vulnerability` / `unsound` 不放行，必须真修 |
| Rust / MSRV 升级时 | 同步看 `Cargo.lock` 与 `rust-version` | MSRV 声明见 `Cargo.toml` 的 `rust-version`，CI 的 msrv job 会真跑 |

### 4.3 `cargo deny check` 在 CI 的哪一步

| 项 | 位置 | 说明 |
|---|---|---|
| workflow | `.github/workflows/ci.yml` | 触发：`push` 到 `main`、`pull_request`、`workflow_dispatch` |
| job | `ci.yml:22-23` `rust · fmt / clippy / test / deny` | 与 fmt / clippy / test 同一个 job |
| 步骤 | `ci.yml:91-92`「依赖审计（许可证 + 漏洞）」 | 在 Test 之后、证据复核之前执行 `cargo deny check` |
| 本地等价 | `Justfile:34-35` `deny:` → `cargo deny check` | `just deny` 与 CI 同一条命令 |

复核：

```bash
sed -n '88,93p' .github/workflows/ci.yml
just deny
```

### 4.4 失败时谁处理

| 失败类型 | 先做什么 | 谁处理 |
|---|---|---|
| `failed to fetch advisory database` / 网络错误 | **先判断是不是网络**，套代理重跑；不要先改 `deny.toml` | PR 作者 / 本机操作者；口径见 `docs/OPS_HANDOFF_ZH.md:205-206` |
| 许可证失败 | `cargo tree -i <crate>` 找引入链；确认是 OSI 自由许可证才加 `allow`，否则换依赖 | PR 作者；`deny.toml` owner 见 `CODEOWNERS`（`@qiaopengjun5162`） |
| `vulnerability` / `unsound` | 必须升级/替换，不能靠 `ignore` 压 | PR 作者 + owner |
| `unmaintained` | 先评估是否只在编译期；确需放行才加 `ignore` 并写理由/复核条件 | owner |
| 重复版本告警 | 只在升级 PR 里顺手收敛；不为了消警告强行降级 | PR 作者 |

---

## 5. 变更流程（改 `deny.toml` 时照这个走）

1. **先看证据**：`cargo deny check <类别>` 拿到具体 crate / advisory / license。
2. **再找来源**：`cargo tree -i <crate>` 看是谁带进来的；能换上游就别加例外。
3. **最小放行**：许可证优先用 `licenses.exceptions` 按 `crate + 版本` 精确放行；
   不要为了一个 crate 把整个许可证加进全局 `allow`。
4. **写清理由**：`deny.toml` 的注释里写「为什么、影响面、什么条件下删」；
   本文件同步更新对应表格。
5. **证明会红**：如果加的是例外，先在本地确认没有它时 `cargo deny check` 真的红
   （否则这条例外可能根本没生效）。
6. **删过期项**：看到 `warning[advisory-not-detected]` 就删对应 `ignore`，不要留着当装饰。

复核：`cargo deny check && git diff deny.toml`

---

## 附录：2026-12-05 实测记录

```text
$ cargo metadata --format-version 1 --locked --offline
→ packages: 349 / workspace members: 4 / third-party: 345
→ direct third-party (unique): 20 / indirect: 325

$ cargo deny check
warning[duplicate]: convert_case ×2, getrandom ×2, hashbrown ×3, redox_syscall ×2,
                   syn ×2, thiserror ×2, thiserror-impl ×2, windows-sys ×3,
                   windows-targets ×2, windows_* ×2 …
advisories ok, bans ok, licenses ok, sources ok
```

> 说明：`cargo deny check` 的 `advisories` 部分需要本地 advisory DB；
> 首次运行会联网拉 RustSec，离线环境可能失败。失败时先看是不是网络问题，
> 不要因为拉不到库就改 `deny.toml`（口径见 `docs/OPS_HANDOFF_ZH.md:205-206`）。
