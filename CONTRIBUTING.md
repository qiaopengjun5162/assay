# 贡献指南

## 环境

```bash
rustup target add wasm32-unknown-unknown
cargo install cargo-nextest cargo-deny taplo-cli typos-cli just
cargo install cargo-llvm-cov        # 覆盖率门禁要用
# 规则规格对账（just check-rule-parity）要用 Lean；工具链由仓库根 lean-toolchain 固定：
curl -sSfL https://raw.githubusercontent.com/leanprover/elan/master/elan-init.sh | sh -s -- -y
./scripts/install-git-hooks.sh     # Conventional Commits 校验
mise install                        # 装 hk（shared-hooks 提交前格式化，版本见 mise.toml）
```

本机访问 crates.io 需代理：`export HTTPS_PROXY=http://127.0.0.1:7890`。

需要 **Rust 1.88+**（实际下限，`icu_*` 依赖要求；CI 会用 1.88.0 真跑一次），
以及 elan（Lean 4，`just check-rule-parity` 用）。

## 提交前必须全绿

```bash
just check        # fmt(Rust+TOML) + clippy + nextest + cargo-deny + 证明门禁 + 规则对账
just clippy-wasm  # 前端也在门禁内
just coverage     # 两组行覆盖率地板：core+cli 74% / 全量含 api 72%（实测值看命令输出）
```

`just check` 红了不要提交，也不要为了让测试过而改断言——先判断是实现错了还是口径本就该变。
覆盖率地板红了也别调低地板：补测试，或者明确说明为什么这段测不了。

## 口径改动

`scoring::classify` / `scoring::score` 是唯一口径来源。改了要：

1. 跑 `docs/HANDOFF.md` 第 7 节的口径对齐，确认 2,500 个部门逐字段无差异（或差异已解释）
2. 在 `docs/DECISIONS.md` 记一条，写明为什么允许变化

## 破坏性变更与弃用

对外命令、参数、产物字段、退出码都是**承诺**。照着旧文档敲的人不该当场失败。
下面三件事必须同时做到，缺一件就等于把成本转给了下游。

### 1. 弃用期：至少两个 minor 版本

- 先「保留可用 + 打警告」，再「移除」。
- 弃用期从**该版本发布日**算，不是从 PR 合并日算——用户拿到的是发布出去的字节。
- 紧急情况（安全漏洞、错误结论）可以一步移除，但必须在 `CHANGELOG.md` 里
  写明 `BREAKING` 与理由，且 PR 描述里要有这一段。

### 2. 告警文案：写清「换成什么」

弃用时的 stderr 必须包含三件事，缺一不可：

```
警告：--evidence 已弃用，本版仍可用，下个 minor 移除。
      改用 --prove（语义相同：封存证据后接着出 Lean 证明）。
      见 docs/CHANGELOG 的 v0.3.0 条目。
```

- 第一句说**是什么**在弃用、**什么时候**没了；
- 第二句说**换成什么**（不说替代方案的弃用等于让人去猜）；
- 第三句给**去哪查**。

不许出现「已过时」「请自行调整」这类没有下一步的句子。

### 3. CHANGELOG 标注

`git cliff` 从 Conventional Commits 派生，所以规则是双重的：

- 提交里要带 `!`：`feat(cli)!: 移除 --evidence`；
- `CHANGELOG.md` 的对应版本段落里必须能看到 `BREAKING CHANGE:` 一行，
  以及「迁移方式」一小段。

### 走一遍的假想案例（写完照着做，不是作文）

假设要移除 `--evidence`（已被 `--prove` 覆盖）：

1. **v0.3.0**：`--evidence` 仍然接受，但一进命令就打印上面那段三句警告；
   `just check-help-docs` 扫的文档里把它标成「已弃用，v0.4.0 移除」。
2. **v0.3.x**：每发一版都把警告里的版本号改对（不写死「下个版本」，写具体版本）。
3. **v0.4.0**：移除参数。此时传 `--evidence` 得到的是
   `错误：--evidence 已在 v0.4.0 移除，改用 --prove。见 CHANGELOG v0.4.0`——
   而不是 clap 默认的 `unexpected argument`。默认报错等于让人自己考古。
4. 提交为 `feat(cli)!: 移除 --evidence，改用 --prove`，CHANGELOG 里有
   `BREAKING CHANGE: --evidence 已于 v0.3.0 起弃用，v0.4.0 移除。`

这条流程检查不了「有没有做对」，但能检查「有没有这三件事」：
`just check-help-docs` 会拦住「文档让人敲一个 CLI 里不存在的选项」，
另一半（弃用告警是否写了替代方案）只能靠 review 时对着上面三句看。

## 不得破坏的不变量

完整清单在 `docs/ARCHITECTURE.md` 第 5 节。最常踩的三条：

- 证明对象 = 存证对象：`proof` 优先读 `evidence/<id>/preview.json`，不现场重抓
- 哈希算原始字节：证据包走 `api::post_raw`
- 前端只读：WASM 只 GET 静态文件

## 提交信息

Conventional Commits，英文，钩子会拦。类型：`feat` `fix` `docs` `refactor` `test` `chore` `perf` `ci`。

```
feat(reports): 生成前 100 名单数据集报告并随站点发布
```

## 不提交的东西

`out-full/`、`out-smoke/`、`vendor/`、`crates/web/dist/`、任何形式的 key。

## 遇到问题

先搜 `docs/ENGINEERING_LESSONS_ZH.md`——踩过的坑都记在那里。
