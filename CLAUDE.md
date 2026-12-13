# CLAUDE.md · 数验 Assay

给在这个仓库里工作的 AI Agent 的项目说明。全局通用规则见 `~/.claude/CLAUDE.md`，
这里只写本项目**独有的**边界与验证方式。

**先读 `AGENTS.md`**：仓库地图、分层边界、项目不变量、常用验证、平台已知坑都在那里，
本文件不重复它——重复一份就多一份会分叉的口径。它那份「新增或改动文件前先读」之外，
按任务加读 `docs/TASK_GRAPH_100.md`（100 件任务的进度与可派单的剩余任务）与
`docs/TEAM_DAY_ONE.md`（第一天怎么上手、能领什么活）；改统计、证明、证据、导出之前
再加读 `docs/ARCHITECTURE.md` 与 `docs/DECISIONS.md`。

## 项目一句话

给政府开放数据做确定性体检，把「第 N 列恰好 K 条空值」写成 Lean 定理交给内核穷举验证，
并用 SHA-256 钉住抓取时点的原始响应。模型只在解释层出现。

## 硬约束（违反即返工）

前四条在 `AGENTS.md` 的项目不变量里有机器门禁逐条守着，这里只留指路、不复制正文；
后七条要么刚补上门禁，要么只能人工守，所以写清「谁在守」。

1. **口径只有一处实现** → 不变量 1（`scoring::classify` / `scoring::score`）。
2. **证明对象 = 存证对象** → 不变量 2。
3. **哈希只算原始字节** → 不变量 3。
4. **基准日随批次** → 不变量 4。
5. **模型不参与取数与算数**：解释层只喂事实字典，输出必须过 `guard::check`
   （调用点在 `crates/core/src/explain.rs` 与 `eval.rs`）。没有门禁能证明「每个模型输出
   都过了」——改解释层时人工核对调用链。
6. **禁止编造运行结果**：报告里每个数字都要来自真实命令输出；跑不了就说跑不了。
   门禁查不出「这个数是不是编的」，只能人工守。
7. **禁止为了让测试过而改断言**：先判断是实现错了还是口径本就该变；口径真变了要记
   `docs/DECISIONS.md`。同样只能人工守。
8. **前端只读同源静态产物**：实时取数只走 `proxy/` 代理——浙江平台三个端点是 POST，
   且要带浏览器发不出的 `Referer`；前端源码里不许出现上游域名 → 不变量 18
   （`check-arch` 规则 5）。
9. **CI 不访问政府网站**：只用 `fixtures/` 与假平台（`crates/core/tests/pipeline.rs`）
   → 不变量 18 扫 `.github/workflows`。
10. **产品运行时不含 Python**：门禁与构建期的 Python 正按不变量 17 迁往 `crates/gates`，
    **新门禁优先写 Rust**，不要再往 `scripts/` 里加 `.py`。
11. **任何 key 不进仓库 / 日志 / 聊天**：本地走 `ASSAY_LLM_KEY` 或 Hermes 配置。
    CI 有 `secret-scan`（gitleaks 扫全历史）守；`just check` 里没有这一道，本地靠人工。

## 常用命令

`AGENTS.md`「常用验证」是主清单（`just check` / `check-invariants` / `check-arch` /
前端八道…）。这里只补它没列的：

```bash
just typos            # 拼写检查
just deny             # 依赖审计（许可证 + 漏洞），白名单在 deny.toml
just verify-evidence  # 逐份重算证据的 SHA-256，改一字节就红
just changelog        # 由 Conventional Commits 生成 CHANGELOG.md
just all              # 全量（联网）；耗时以当次实测为准，别抄
just serve            # 本地预览
```

首次克隆后跑 `just hooks` 安装 commit-msg 钩子（Conventional Commits 校验）。
