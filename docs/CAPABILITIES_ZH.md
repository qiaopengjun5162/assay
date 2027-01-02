# 能力全景：实现了什么，在哪能看到

> 为什么有这份文档：站点只露出 8 个视图，而仓库里有 48 个 core 模块、16 个 judge 模块、29 个命令、
> 一批 15 个产物条目。这三层不是同一件事——有的能力只在命令行，有的只在产物文件里。
> 这份文档把「实现 → 入口 → 怎么验」对齐，避免两种失真：
> 把没做的说成做了，把做了的说成没做。
>
> 数量随代码变，**不要从这里抄数字当结论**；文末给了每一条的重取命令。

![数验 Assay 能力全景：五条主线、三层可见性、可见性缺口](capabilities.svg)

## 一句话

五条主线：**取数 → 判定 → 存证 → 证明 → 发布**。
每条主线都有三种可见形态：命令行入口、批次产物、页面视图（第五节逐条对齐）。

---

## 一、页面：8 个视图（打开就能看）

| 路由 | 视图 | 你能做什么 |
|---|---|---|
| `#/` | 数据集目录 | 500 条筛选、排序、分页；首页 KPI |
| `#/detail/<id>` | 数据集详情 | 判定依据、**浏览器内重算证据 SHA-256**、AI 解读、报告下载 |
| `#/checks` | 判定规则 | 10 条规则的口径、维度、阈值、权重、命中数 |
| `#/depts` | 部门索引 | 按提供机构聚合 |
| `#/dept/<name>` | 部门详情 | 该部门的数据集与问题分布 |
| `#/proofs` | 证明索引 | 498 个可证数据集及其定理数 |
| `#/proof/<id>` | 证明详情 | 定理原文、核对方式 |
| `#/compare` | 批次对比 | 两批的指标变化（`?a=` / `?b=` 传快照日期） |

页面是纯静态 WASM：**断网可演示**，证据与报告都是本地文件。

## 二、命令行：29 个子命令

按「你在哪一步」分五组。真实命令名可直接 `assay <cmd> --help` 核对。

### 1. 跑批与结论

| 命令 | 做什么 | 主要产出 |
|---|---|---|
| `audit` | 全量体检：目录 → 详情 → 样例 | `catalog_snapshot.json` / `items.jsonl` / `run.json` |
| `report` | 聚合：汇总与榜单 | `summary.json` / `leaderboard.md` |
| `check` | 一条龙：体检 → 聚合 → 检查项 → 确权卡/合规表 → 封存 → 复核 | 上述全部 + `provenance.json` |
| `export` | 导出静态站数据 | `data.json`（可加 `--split` 出索引 + 分片） |
| `checks` | 列出 10 条检查项（人话 / 维度 / 阈值 / 权重，可附命中数） | stdout |
| `report-one` | 单数据集报告 | 一份 Markdown |
| `reports` | 批量报告（前 N 名） | `reports/*.md` |
| `history` | 把本轮指标追加进日志 | `history/summary.json` |

### 2. 证据与证明

| 命令 | 做什么 | 主要产出 |
|---|---|---|
| `evidence` | 落盘接口原始响应，逐份算 SHA-256 | `evidence/<id>/{detail,preview}.json` + `evidence.json` |
| `prove` | 生成 Lean 定理并跑内核校验 | `TopProofs.lean` / `proofs.json` / `proofs_skipped.json` |
| `check-proofs` | 证明门禁：拒绝 `sorry` / `admit` / `native_decide`，只接受内核 PASS 且公理足迹干净 | 退出码 + `verify.txt` |
| `tamper` | 篡改演示：把一条定理的计数 +1，确认内核会拒绝 | stdout |
| `eval` | AI 解读评测台：用生产同一把尺子重判已有解读 | stdout / `--json` |
| `explain` | 解释层：模型写人话，数字必须过护栏 | `explanations.json` |

### 3. 复核与校验

| 命令 | 做什么 | 判据 |
|---|---|---|
| `verify-evidence` | 逐份重算证据哈希，与索引比对 | 500 / 500 一致 |
| `verify-reports` | **报告里印的哈希**必须等于证据文件重算值 | 防「用错 `--out` 补报告」 |
| `bundle-manifest` | 把站点目录列成可按哈希判定的快照 | `manifest.json` |
| `verify-bundle` | 缺失 / 孤儿 / 被改 / 清单被手改，四向都查 | 四类都红 |
| `doctor` | 拿到一批产物先看「缺什么、能不能复核」 | 只读，缺必需件退出码 1 |
| `diff` | 两份产物逐字段对照 | 只说「变没变」，不说「谁对」 |

### 4. 合规与政策

| 命令 | 做什么 | 主要产出 |
|---|---|---|
| `policy-dump` | 导出当前判定政策（阈值 / 权重 / 规则表） | `policy.json` |
| `policy-replay` | 按候选政策对一批 `data.json` 重放，打印命中翻面 | stdout |
| `provenance` | 确权预检卡与合规自查表（`check` 里也会顺带跑） | `provenance.json` |
| `field-baseline` | 拿外部 CSV 的字段清单当「声明」，与样例表头对照 | `field_baseline.json` |
| `drift` | 周度漂移：两次 `summary.json` 比指标 | 退出码 0 / 1 / 2 |

### 5. 交付与运维

| 命令 | 做什么 | 主要产出 |
|---|---|---|
| `pack` | 打审计包（自带 `VERIFY.md` + shasum 清单） | `dist/assay-audit-*.tar.gz` |
| `kit` | 第三方复算最小包：原始字节 + 清单 + 复算说明，**不含二进制** | `dist/assay-kit-*.tar.gz` |
| `serve` | 本地静态服务（替代 `python -m http.server`） | `127.0.0.1:8080` |
| `completions` | 生成 shell 补全 | stdout |

## 三、核心模块：core 48 个、judge 16 个（按五层）

| 层 | 模块 | 说明 |
|---|---|---|
| ① 纯判定（`assay-judge`，禁 IO、编得到 wasm） | `checks` `scoring` `matrix` `guard` `bundle` `util` `admission` `policy` `measure` `fingerprint` | 同样输入必给同样答案；`just check-arch` 逐条扫符号 |
| ② 平台解析与判定输入（`assay-judge`） | `source` `zj` `hzdata` `model` `raw_table` `redact` | 平台响应 → `Dataset`；快照编解码与 PII 脱敏 |
| ③ 采集与存证（`assay-core`） | `api` `hzdata_source` `news_source` `fixture_source` `csv_source` `audit` `evidence` `pack` `config` `util` | 三源同接口；证据只存原始字节 |
| ④ 结论与产物（`assay-core`） | `aggregate` `export` `single` `proof` `lean` `field_baseline` `drift` `history` `diff` `toolchain` | 从明细到结论，再到可交付的静态产物 |
| ⑤ 合规与 AI（`assay-core`） | `provenance` `explain` `eval` `aigc` `ui` `split_overlap` `leakage_audit` `detector_gate` `data_rights` `bench_audit` `verifier_gates` `judge_power` `canary_guard` `vendor_preflight` `multi_preference` `contamination_audit` `stale_verdict` `judge_calibration` `pointer_bench` `row_verify` `bench_validity_audit` `sparse_marker` `ai4se_assurance` `provgauge_budget` `distill_source` `defense_scan_gate` | 确权/合规清单、解释层与护栏、解读评测 |

`crates/judge`（7,606 行）是纯判定层，不 import 文件、进程、网络与环境变量，编得到 wasm；
`crates/core` 30,769 行；`crates/cli`（6,028 行）只解析参数与编排；
`crates/api`（1,216 行）是只读查询服务；`crates/web`（43,921 行、111 个文件）是
Leptos → WASM 前端，零内部依赖——**前端比 core 还大**，因为视图、图表、虚拟列表、
无障碍全在这里；`crates/gates`（32,847 行、30 个文件）是构建与门禁期的二十八个子命令：前端
post_build 的两段钩子（CSS 拼接、service worker 指纹）与 `just check` 的四道
边界扫描（layers / platform / architecture / proxy），外加九道文档门禁（decisions 索引表 / gate-doc 门禁全表 / terms 对外术语 / links 死链与锚点 / claims 正文数字 / style 中文写作四条规则 / headline 对外文档头条数 / doc-facts 版本与快照日期 / help-docs 帮助与文档一致性）、一道 PR 正文门禁（pr-body：目标 / 路径 / 通过标准三段）、一道政策来源凭据门禁（audit-sources：清单 ↔ 磁盘快照 ↔ 笔记引用三方一致）与一道规则规格对账门禁（rule-parity：`lake build` → 现算对照表 → 与 `checks::fires_core` 逐条比），再加两道任务图自检（`task-graph` / `task-graph-web`：判 100 项计划本身的 ID 唯一、无环、同波不撞文件、每项有验收，并重写两份文档的生成块，见 D155），再加五个 `geom-*` 子命令——它们不是独立门禁，而是 `scripts/ui-geom.sh` 的判定半边（进 `just check` 的那一道叫 `ui-geom`：行 → JSON 快照 → 与入库基线逐项比，含 migrate / update 两条基线重写，见 D152）。另有两道**提交前手动工具**不在 `just check` 里：`dup-check` 按 blob SHA 判「这些改动主干是不是已经有了」，`probe-wiring` 查前端模块有没有被限定路径引用（分两轨打表，再去 dist 的 wasm 字节里搜独有 CSS 类名，见 D153）。比它们更外层的是 `gate-timing`：它不判任何东西，而是 `just check` 的**执行外壳**——`check` 把 `gates` 整串交给它，它挨个 `just <目标>` 跑并计时、超预算报警、失败即停并交出那道门禁的退出码；它自己不在那 64 道里（不计时自己），也不新增配方（见 D154）。原先它们分别是 `Trunk.toml` 里的
内联 python3、`scripts/` 下的一份 `.py` 与一份 shell 里内联的 python（两者靠
`importlib` 共用一份剥离实现）、`scripts/check-architecture.py` 加一层 shell 包装、
`scripts/check-proxy-parity.py`，以及 `scripts/decisions-index.py`、`scripts/check-gate-doc.py`、
`scripts/check-terms.py`、`scripts/check-links.py`、`scripts/check-claims.py`、
`scripts/check-style.py`、`scripts/check-headline.py`、`scripts/check-help-docs.py` 与
`scripts/check-audit-sources.py` 与 `scripts/check-rule-parity.py`，以及 `scripts/ui-geom-diff.py` 加
shell 里两段 `importlib` 内联 python，再加 `scripts/gate-timing.py`、`scripts/task-graph.py` 与 `scripts/web-task-graph.py`；
搬进来之后 `just web` 与这些门禁都不再需要仓库外的解释器（按调用点算是十九处都在 `Justfile` 里，
含计时器与两道任务图自检；`ui-geom` 的那一行在 `scripts/ui-geom.sh` 里，两个口径并列写清）——`just check`
其余门禁仍走 python3，口径见 `docs/PYTHON_PORT_PLAN_ZH.md`。

## 四、批次产物：一次跑批落下什么

一个完整批次（`out-<批次>/`）包含三类东西：

1. **可复核的原始字节**：`evidence/<id>/{detail,preview}.json`、`evidence.json`（逐条哈希）
2. **结论与索引**：`summary.json`、`items.jsonl`、`proofs.json`、`data.json`
3. **可交付物**：`reports/*.md`、`TopProofs.lean`、`provenance.json`、`verify.txt`

`doctor` 的职责就是回答「这一堆够不够复核」；`pack` 把它压成一个自带校验说明的包。

## 五、可见性对齐表（诚实清单）

同一件事在三种地方能不能看到，逐条列。**「仅产物」不是没做，是没上页面。**

| 能力 | 命令行 | 批次产物 | 页面 |
|---|---|---|---|
| 全量体检 | `audit` / `check` | `items.jsonl` | 目录页 + 首页 KPI |
| 字段分类与问题分 | 内嵌 `scoring` | `items.jsonl` | 详情页 |
| 10 条判定规则 | `checks` | `policy.json` | 规则页 `#/checks` |
| 证据存证与重算 | `evidence` | `evidence.json` | 详情页按钮（浏览器内重算） |
| Lean 证明 | `prove` | `TopProofs.lean` | 证明页 `#/proofs` |
| 单数据集报告 | `reports` / `report-one` | `reports/*.md` | 详情页下载 |
| AI 解读 | `explain` | `explanations.json` | 详情页 |
| 数字护栏 | 内嵌 `guard` | `status: rejected` | 不合格的不展示 |
| **确权预检卡** | `check` / `provenance` | `provenance.json` | 检查项页 `#/checks` 底部 |
| **合规自查表** | `check` / `provenance` | `provenance.json` | 检查项页 `#/checks` 底部 |
| **独立字段基准** | `field-baseline` | `field_baseline.json` | **仅产物** |
| **准入判定** | 内嵌 `admission` | `admission.json` | **仅产物** |
| AI 解读评测 | `eval` | stdout / JSON | **仅命令行** |
| 周度漂移 | `drift` | 退出码 + Markdown | **仅命令行 / PR** |
| 批次对比 | `diff` + `export` | 两批 `summary.json` | 对比页 `#/compare` |
| 历史曲线 | `history` | `history/summary.json` | 首页曲线 |
| 篡改演示 | `tamper` | stdout | 仅命令行 |
| 产物自检 | `doctor` | stdout | 仅命令行 |
| 审计包 / 复算包 | `pack` / `kit` | `dist/*.tar.gz` | 仅产物 |
| 产物清单门禁 | `bundle-manifest` | `manifest.json` | 门禁（不上页面） |

**确权卡与合规表的接线状态（2026-12-08 实测）**：

| 环节 | 状态 | 怎么核 |
|---|---|---|
| 产物生成（`check` / `provenance` 写 `provenance.json`） | 已有 | `ls out-<批次>/provenance.json`（`out-*` 不入库，只能本地核） |
| 导出（`export --provenance` → `data.json` 的 `provenance` 键） | 已支持 | `assay export --help \| grep provenance` |
| 前端渲染（`model.rs` + 检查项页底部） | 已接（两态实测） | `grep -n provenance crates/web/src/model.rs`；空态印「这批没生成清单」 |
| 本批的清单 | **已入库**（随 2026-12-08 批） | 读入库产物 `web/data.json` 的 `provenance`：两张表各 7 项，文案里的分母是本批 24,397 条 |

这条链现在整条通着：产物 → `export` → `data.json` → 页面两张表。
`provenance` 缺了写 `null`，页面直说「这批没生成清单」——不让整块消失，
消失会被读成「这批没有确权问题」。项、状态、依据链、免责声明全部原样照印，
措辞只在 `provenance.rs` 写一次；它是批次级字段，不进索引行白名单、也不进 `light_row`。
补这一步时不是只补 `provenance.json`：证据 / 报告 / 证明 / 结论四者按哈希绑定
（不变量 2），得整条链路一起重跑——12-08 批那次重跑就是这么做的。

## 六、能力样例：确权预检卡与合规自查表

下面是一份真实产物（`out-e2e-audit/provenance.json`）的结构与措辞，不是示意。

**确权预检卡**——7 项，三种状态：

| 状态 | 项 |
|---|---|
| `checked` | 是否标注来源 · 样例字段与声明字段是否一致 · 有无改动痕迹 · 登记前是否已完成自查 |
| `manual` | 是否有可比的原始数据基准 · 显著性 · 增值性 |

**合规自查表**——7 项：

| 状态 | 项 |
|---|---|
| `checked` | 是否标注来源 · 是否有防篡改封条 · 是否有授权声明 · 开放级别是否标注 |
| `manual` | 是否构成实质性替代 · 收集边界（不侵入/不干扰/不破坏/不损害） |
| `environment` | 拿不走 / 进不来 / 看不懂（由运营环境保障） |

「需人工判断」的项**不给结论**，只写清机器查到了什么、还缺什么。
这份清单的免责声明是产物里的第一行：

> 本清单只列机器可验的事实，判不了的一律留白标「需人工判断」；
> 不构成确权、合规或法律结论，不打分、不评级。

## 复核

```bash
assay --help                      # 29 个子命令（`help` 不计）
ls out-<批次>/                    # 一个批次的产物条目
sed -n '/^gates :=/,+1p' Justfile # 门禁清单（唯一来源，别抄数字）
grep -c '^pub mod' crates/core/src/lib.rs   # 48 个模块
grep -c '^pub mod' crates/judge/src/lib.rs  # 16 个模块
grep -rn 'Route::' crates/web/src/state/router.rs | head   # 页面路由
```
