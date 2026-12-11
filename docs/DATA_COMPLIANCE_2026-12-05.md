# 数据合规说明（第五元素 AI × 数据创新赛 · Day 4 提交物）

> 依据：赛制 PDF 第 7 页「Day 4 提交：数据合规说明，需说明数据来源、使用方案与边界、隐私保护、授权范围、算法风险、成果归属、安全管理措施等」。
> 评分对应：第 10 页「安全、合规与责任 10 分——数据来源、权限、隐私和 AI 风险是否得到合理处理」。
> 立场：**只写做了什么、证据在哪、什么留给人判断**。本说明不构成法律意见，也不代表平台或主办方立场。

---

## 1. 数据来源

| 项 | 内容 |
|---|---|
| 工具底座（冻结快照） | 浙江省公共数据开放平台公开接口 `data.zjzwfw.gov.cn/dopServer`，24,322 条目录 + 500 份证据，体检日 2026-11-14、证据复核日 2026-11-18（已冻结，见 `docs/archive/DELIVERY_2026-12-04.md`） |
| 本次赛事新结果 | 赛事提供的受限开放数据目录接口 `https://hzdata.coze.site/api/tables?page=N&size=100`，单条 `GET /api/tables/{sourceCode}`。目录 23,897 条 / 239 页，本次抽样 30 条详情，2026-12-04/05 现场新跑，非旧产物 |
| 证据标注 | `out-hzdata-20261204/evidence.json` 的 `source` / `api` 字段直接取适配器的 `platform()` / `api_label()`，不再写死旧平台；`leaderboard.md` 头部印「数据来源 + 下载日期 + 免责声明」 |
| 不做什么 | 不申请受限明细、不下载原始文件、不绕过任何访问限制、不识别自然人、不还原脱敏值 |

### 代码定位（数据来源）

| 本说明的说法 | 代码位置（文件与行号） | 复核命令 |
|---|---|---|
| 工具底座：浙江公开接口 | `crates/core/src/api.rs:12`（`BASE`）、`:193`（目录）、`:223`、`:230`（详情/样例） | `rg -n "dataQueryPage" crates/core/src/api.rs` |
| 赛事新结果：目录分页 + 单条详情 | `crates/core/src/hzdata_source.rs:7-12`（接口说明）、`:48`（`PER_PAGE=100`）、`:118`（`catalog_page`）、`:136`（`detail_json`） | `rg -n "PER_PAGE" crates/core/src/hzdata_source.rs` |
| 证据 `source` / `api` 取适配器，不写死旧平台 | `crates/core/src/evidence.rs:65-72`；回归测试 `:268-286` | `cargo test -p assay-core evidence_source_comes_from_adapter_not_hardcoded` |
| 报告头：数据来源 + 下载日期 + 免责声明 | `crates/core/src/aggregate.rs:389-397` | `rg -n "不代表平台/主办方立场" crates/core/src/aggregate.rs` |
| 不申请受限明细、不识别自然人 | 适配器只有只读方法：`crates/core/src/hzdata_source.rs` 的 `catalog_page` / `detail_json` / `detail_raw` / `preview_raw`；脱敏边界见 `crates/judge/src/redact.rs` 模块文档 | `rg -n "upload" crates/core/src/hzdata_source.rs`（应为空）；`rg -n "识别自然人" crates --glob "*.rs"`（应为空） |

## 2. 使用方案与边界

- **用途**：计算确定性事实标记（声明列数 vs 样例列数、整列全空、空值率、停更标注等 10 项），生成可复核的产品包。不做排名、不评好坏、不判真伪。
- **边界**：只看平台自身公布的元数据 + 最多 5 行样例，**不是全量明细**；无权威源可比对，因此不评价数据准确性。
- **链接**：产物在 `out-hzdata-20261204/`；复核入口 `assay verify-evidence out-hzdata-20261204/evidence.json out-hzdata-20261204/evidence`（本次 30/30 一致）。
- **范围外**：不做睡眠数据交易、不做安全工具、不碰"拿不走/进不来/看不懂"的政务云环境保障事项（继承交易所老师原话与规格第 6 节）。

### 代码定位（使用方案与边界）

| 本说明的说法 | 代码位置（文件与行号） | 复核命令 |
|---|---|---|
| 10 项确定性检查 | `crates/judge/src/checks.rs:633-725`（`ALL`）、`:750-752`（唯一判定 `fires_core`） | `rg -n "pub const ALL" crates/judge/src/checks.rs` |
| 不做排名、不评好坏、不判真伪；问题分只排序 | `crates/judge/src/scoring.rs:103-129`（`score` 仅排序键）、`crates/judge/src/checks.rs:274-278`（`Fixed` / `Slope` / `Annotate`）、`crates/core/src/provenance.rs:407-417`（无 `score` / `grade` 输出测试） | `cargo test -p assay-core no_scores_or_verdicts_anywhere` |
| 只看元数据 + 最多 5 行样例 | `crates/core/src/hzdata_source.rs:10-12`（详情一次给元数据与样例）、`:170-171`（`rows` 原样透传）、`crates/judge/src/hzdata.rs:79`（`preview_rows`）；行数由平台返回，代码不补行 | `rg -n "pub fn preview_rows" crates/judge/src/hzdata.rs` |
| 复核入口 `verify-evidence` 30/30 | `crates/cli/src/gates.rs:146-170`、`crates/core/src/evidence.rs:180-207` | `cargo test -p assay-core evidence` |

## 3. 隐私保护

- **落盘前脱敏**：身份证、手机号、姓名、地址四类按**表头关键词**识别，命中整格替换为非空占位符；证据哈希算的是**脱敏后字节**，复核的也是脱敏后快照。规则版本与命中数写进每条 `evidence.json`。
- **英文表头同样处理**：`pii-v2` 起，`trans_engineer_phone` / `trans_engineer_name` 这类英文列名也命中（`pii-v1` 只认中文，整列漏过）；JSON 对象里键名命中敏感词的字符串值同样整值替换。单写 `name` 的键不碰——分不清人名还是数据集名。
- **误伤已修**：实测旧做法按 11/18 位全文扫描会误伤设备编码 `984835512014696448`、报警号占位 `19999999999`、统一社会信用代码 `91330283595359441D`；现改为只信表头声明的敏感列——宁可漏，不可误伤。
- **实测**：赛事 30 条中 13 条生成了脱敏报告；公开下载区不含 B 类受限数据原始样例。
- **选样**：冒烟优先 A 类与标题不含个人信息的 B 类。

### 代码定位（隐私保护）

| 本说明的说法 | 代码位置（文件与行号） | 复核命令 |
|---|---|---|
| 四类 PII 按表头关键词识别，整格替换 | `crates/judge/src/redact.rs:160-172`（表头定位）、`:178-212`（中英两套口径）、`:266-293`（整格替换） | `rg -n "fn table_sensitive_columns" crates/judge/src/redact.rs` |
| 哈希算脱敏后字节，复核脱敏后快照 | `crates/core/src/evidence.rs:88-100`（先 `redact_bytes`，再 `evidence_sha256`） | `rg -n "redact_bytes" crates/core/src/evidence.rs` |
| 规则版本与命中数进 `evidence.json` | `crates/judge/src/redact.rs:61`（`pii-v2`）、`:71-78`（`RedactReport`）；`crates/core/src/evidence.rs:114` | `python3 -c "import json;d=json.load(open('out-hzdata-20261204/evidence.json'));print(d['items'][0]['redaction'])"` |
| 英文表头也脱（`trans_engineer_phone` 这类列） | `crates/judge/src/redact.rs:195-212`（`classify_english`）、`:117-157`（JSON 对象键同口径）；`pii-v1` 只认中文，这两列会整列漏过 | `cargo test -p assay-judge english_person_columns_are_masked` |
| 误伤已修：设备编码/报警号/信用代码不脱 | `crates/judge/src/redact.rs:323-341` | `cargo test -p assay-judge device_codes_are_not_mistaken_for_pii` |
| 元数据列名不误判为人名（`table_english_name` / `field_name`） | `crates/judge/src/redact.rs:415-427` | `cargo test -p assay-judge metadata_names_are_not_mistaken_for_people` |
| 30 条中 13 条生成脱敏报告 | 产物 `out-hzdata-20261204/evidence.json`（未入库，缺失需重跑） | `python3 -c "import json;d=json.load(open('out-hzdata-20261204/evidence.json'));print(sum(1 for x in d['items'] if x.get('redaction')), len(d['items']))"` → `13 30` |

## 4. 授权范围

- **工具只记录声明，不判合规**：`provenance.json` 的「是否有授权声明」一项，只写"调用方声明有/未提供授权声明"，并明确"未提供授权声明——机器查不到，不代表没有授权"。
- **需人工判断的留白**：授权路径是否合法、是否构成实质性替代、显著性/增值性是否满足衍生数据条件——四项标 `manual`，不由机器下结论。
- **政策依据链**：最高法 263 号（有授权 + 合理范围 + 不替代 = 合法）、发改数据规〔2025〕27 号第 6 条（鼓励其他经营主体再开发）。待授权主体资格与授权文本由人提供后再判断。
- **红线**：赛后与运营机构合作不得以合作开发方式让第三方变相获取运营权（杭州分享中的「最大的坑」），本工具不为此提供任何规避路径。

### 代码定位（授权范围）

| 本说明的说法 | 代码位置（文件与行号） | 复核命令 |
|---|---|---|
| 只记录声明，不判合规 | `crates/core/src/provenance.rs:235-246`（`compliance-authorization`） | `rg -n "compliance-authorization" crates/core/src/provenance.rs` |
| 四项留白标 `manual` | `crates/core/src/provenance.rs:178-193`（显著性/增值性）、`:255-270`（实质性替代/收集边界）；测试 `:364-392` | `cargo test -p assay-core leaves_manual_fields_blank_instead_of_concluding` |
| 确权卡 7 项、合规表 7 项 | `crates/core/src/provenance.rs:122-207`、`:209-280`；测试 `:452-457` | `cargo test -p assay-core empty_batch_still_produces_full_structure` |
| 依据链 A/B/C 文案常量 | `crates/core/src/provenance.rs:322-328`（`basis_notes`） | `rg -n "fn basis_notes" crates/core/src/provenance.rs` |
| `provenance.json` 落盘 | `crates/cli/src/commands.rs:259-261` | `rg -n "provenance.json" crates/cli/src/commands.rs` |

## 5. 算法风险

- **不让 AI 算数**：10 条检查项、命中数与权重全部来自确定性规则（`crates/core/src/checks.rs` 的 `ALL` 表 + 唯一 `fires_core()`）；AI 只能在解释层写人话。
- **解释层护栏**：模型只看事实字典，拿不到原始数据；输出每个数字都要在事实里找得到，最多引用 3 个数字，不合格重写一次，仍不合格标 `rejected` 不上页面。生产与评测台共用 `guard::check`（`assay eval` 可离线批量重判已有文本）。
- **形式化边界**：Lean 只证「从快照算出的计数没算错」，**不证数据为真、不证规则合理、不证合规**；规则阈值是人的判断。
- **风控残留**：模型仍可能写出语义偏差但数字合规的解释——护栏只挡数字越界，不挡语义失真；因此解释只作导读，结论以事实与报告为准。
- **无训练使用**：本次抓取的样例与元数据不用于训练任何模型，只用于本次确定性计算。

### 代码定位（算法风险）

| 本说明的说法 | 代码位置（文件与行号） | 复核命令 |
|---|---|---|
| 10 条检查项 + 唯一 `fires_core` | `crates/core/src/checks.rs:244-336`、`:361-374`；唯一性测试 `:603-611` | `cargo test -p assay-core ids_and_kinds_are_unique` |
| 解释层：事实字典 + 数字护栏 | `crates/core/src/guard.rs:61-108`（`dataset_facts`）、`:123-135`（`check`）；`crates/core/src/explain.rs:19`（`MAX_EXPLANATION_NUMBERS=3`）、`:226`（调用） | `cargo test -p assay-core guard` |
| 生产与评测台同一把尺子 | `crates/core/src/eval.rs:11-12`（复用 `is_complete` / `check`）、`:72-79`（`judge`）、`:145`（`evaluate`） | `rg -n "use crate::guard" crates/core/src/eval.rs` |
| Lean 证明优先读快照 | `crates/core/src/proof.rs:1-4`（读 `preview.json`）、`:159-171`（`load_rows` 先读快照）、`:194-198`（表格指纹）；边界文案 `crates/core/src/pack.rs:381` | `rg -n "fn load_rows" crates/core/src/proof.rs` |
| 「只证快照」是产物口径，不是代码强制 | **未实现门禁**：`load_rows` 读不到快照会回退 `client.rows` 实时取（`crates/core/src/proof.rs:170`）；`proofs.json` 用 `source` 区分 `snapshot` / `live`（`:92-95`）。缺一道拒绝 `source=live` 的证明门禁 | `python3 -c "import json;print(sorted({x.get('source') for x in json.load(open('out-hzdata-20261204/proofs.json'))}))"` → `['snapshot']`（冻结产物当前全是快照，但代码不阻止 live） |
| 不证数据为真 / 规则合理 / 合规 | 代码只生成空值计数定理：`crates/core/src/proof.rs:70-80`、`crates/core/src/lean.rs:9-11` | `rg -n "count_empty_theorem" crates/core/src/lean.rs` |
| 无训练使用 | **无可执行代码（不需要实现）**：这是「不做」的承诺，仓库没有训练管线 | `rg -n "训练" crates --glob "*.rs"`（应为空） |

## 6. 成果归属

- **参赛者完成**：项目代码、规则、证明、报告与本次新结果由参赛者完成；成果不代表平台/主办方立场（已印在产物头部）。
- **上游权利保留**：原始目录、元数据与样例的权利归原平台及数据提供方；本工具只做事实标注与可复核封装，不主张对原始数据的任何权利。
- **开源**：代码 MIT 许可（`LICENSE`），仓库 `github.com/qiaopengjun5162/assay`；不含任何受限原始数据。
- **确权预检卡**：`provenance.json` 列 7 项逐项事实，显著性/增值性等 4 项留白，**不给"是/否衍生数据"结论**——那是登记/司法机关的判断。

### 代码定位（成果归属）

| 本说明的说法 | 代码位置（文件与行号） | 复核命令 |
|---|---|---|
| 参赛者完成 + 不代表平台，印在产物头 | `crates/core/src/aggregate.rs:389-397` | `rg -n "成果由参赛者完成" crates/core/src/aggregate.rs` |
| 上游权利保留 | **无代码可指（法律声明）**：工具只读平台，不回写 | `rg -n "upload" crates/core/src/hzdata_source.rs crates/core/src/api.rs`（应为空） |
| 代码 MIT | `LICENSE:1` | `head -1 LICENSE` |
| 确权卡 7 项 + 4 留白，不给「是/否衍生」 | `crates/core/src/provenance.rs:122-207`、`:95-96`；测试 `:364-392`、`:407-417` | `cargo test -p assay-core provenance` |

## 7. 安全管理措施

- **最小权限**：只调用公开目录接口与单条详情接口；不申请、不下载、不传播受限原始文件。
- **限速与稳定**：抓取限速、并发可控；实时优先 + 快照回退（现场方案，见 `docs/FINAL_SPEC_ZH.md`）。
- **完整性**：证据逐份 SHA-256，索引哈希算脱敏后字节；`verify-evidence` / `verify-reports` 可逐份重算；产物清单 `MANIFEST.sha256` 登记 1502 项，改任一字节即可被发现。
- **可审计**：`run.json` 记录平台、目录总量、抽样数、并发数、抓取时间；规则集指纹 `ruleset_fingerprint()` 把阈值/权重/判定分支算进 SHA-256，进封条。
- **不做的事**：不包装成安全工具、不说用了区块链或隐私计算、不做账号体系或权限中心。

### 代码定位（安全管理措施）

| 本说明的说法 | 代码位置（文件与行号） | 复核命令 |
|---|---|---|
| 只调用公开目录/详情接口 | `crates/core/src/hzdata_source.rs:9-11`、`:108`、`:126`、`:171`、`:175` | `rg -n "fn detail_raw" crates/core/src/hzdata_source.rs` |
| 并发可控 | `crates/core/src/audit.rs:23`（`threads`）、`:135`（写进 `run.json`）、`:146`（`parallel_fill`） | `rg -n "parallel_fill" crates/core/src/audit.rs` |
| 抓取限速 | **未实现**：只有失败重试退避（`crates/core/src/api.rs:158`、`:185`；`crates/core/src/hzdata_source.rs:97`），没有请求间隔/令牌桶 | `rg -n "sleep" crates/core/src/api.rs crates/core/src/hzdata_source.rs` |
| 实时优先 + 快照回退 | **未实现**（现场方案）：CLI 没有「实时失败 → 自动读本地快照」分支；`report` / `export` 读 `catalog_snapshot.json` 与证据，`check` 仍走实时接口 | `rg -n "fallback" crates/core/src crates/cli/src`（只有配置文案，无抓取回退） |
| 证据逐份 SHA-256 + `verify-evidence` / `verify-reports` | `crates/core/src/evidence.rs:32-38`、`:180-207`；`crates/core/src/single.rs:283`；CLI `crates/cli/src/gates.rs:146-201` | `cargo test -p assay-core evidence` |
| 产物清单 1502 项 + `verify-bundle` | 站点清单 `web/manifest.json`（1502 条，`format=1`）；`crates/core/src/bundle.rs:136-149`、`:164-175`、`:178-236`；CLI `crates/cli/src/main.rs:190` | `python3 -c "import json;print(len(json.load(open('web/manifest.json'))['entries']))"` → `1502`；`just verify-bundle` |
| `run.json` + 规则指纹 | `crates/core/src/audit.rs:127-137`；`crates/core/src/admission.rs:38-53` | `cat out-hzdata-20261204/run.json`；`rg -n "fn ruleset_fingerprint" crates/core/src/admission.rs` |
| 不做安全工具 / 区块链 / 隐私计算 | **无代码可指（不做项）** | `rg -n "区块链" crates --glob "*.rs"`（应为空） |

> 关于「MANIFEST.sha256 登记 1502 项」：1502 对应站点产物清单 `web/manifest.json` 的条目数（`verify-bundle` 校验它）。审计包内的 `MANIFEST.sha256` 是另一份清单，行数随包内容变化（`dist/` 当前两个包分别为 206 / 68 行），两者不要混用。

---

## 复核入口

```bash
assay verify-evidence out-hzdata-20261204/evidence.json out-hzdata-20261204/evidence
assay verify-reports  out-hzdata-20261204/summary.json out-hzdata-20261204/reports out-hzdata-20261204/evidence
just verify-bundle
```

> 本说明是**事实清单与措施说明**，不是合规认定。凡机器判不了的，已明确留白交人判断。

## 怎么复核这份对照表

行号会随重构漂移，命令不会。下面五条任选，先确认表没撒谎：

| # | 复核什么 | 命令 |
|---|---|---|
| 1 | 关键符号真的存在 | `rg -n "pub fn redact_bytes" crates/judge/src/redact.rs`、`rg -n "pub const ALL" crates/judge/src/checks.rs`、`rg -n "fn ruleset_fingerprint" crates/judge/src/admission.rs` |
| 2 | 对应测试真的能跑 | `cargo test -p assay-judge redact`、`cargo test -p assay-core provenance`、`cargo test -p assay-judge guard` |
| 3 | 站点产物清单条目 = 1502 | `python3 -c "import json;print(len(json.load(open('web/manifest.json'))['entries']))"` |
| 4 | 赛事批次脱敏数与来源字段 | `python3 -c "import json;d=json.load(open('out-hzdata-20261204/evidence.json'));print(d['source']);print(sum(1 for x in d['items'] if x.get('redaction')), len(d['items']))"`（需该产物；不入库，缺失按第 1 节重跑） |
| 5 | 产物清单门禁 | `just verify-bundle` |

若某条命令跑不通，先改表，不要改结论：本说明的结论只有一句——**我们只交事实、证据与可复核入口，不替任何人下合规或权属结论**。
