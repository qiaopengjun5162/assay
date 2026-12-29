# 可验证家族共享契约（SDD 规格）

> 状态：规格先行，未改任何项目代码。方法论同一句：**结论必须能被验证，验证必须能失败。**
> 家族成员：assay（数据集测评）、factseal（事实核查/判定闸门）、
> kite-x402-reconciler（x402 结算对账）、yucun（物品寄存保管链），
> moonpub 发布回执同族（见第 6 节，待其回执格式单独盘点后接入）。
> 整合原则：**不抽库、只对齐字段**。各项目原生哈希规则保留，
> 共享的是一层信封字段与失败语义，任何人拿到回执都能用同一逻辑复核。

## 1. 现状对照（2026-12-29 盘点，源码为准）

| 维度 | assay | factseal | kite-x402-reconciler | yucun |
|---|---|---|---|---|
| 产物 | evidence.json 索引 + detail/preview 原始字节 | receipt JSON（CLI/MCP 共用）+ 审计链 | ValidationReport + policy provenance | movement 行 + evidence 行（Postgres） |
| 核心字段 | id/name/fetched_at/detail_bytes/preview_bytes/sha256/seal_algo/files/redaction/detail_request/preview_request/seal_ranges | operation{op,amount_cents,contains_pii,channel}/verdict/decision/seal{algo,sha256}/proven/assumed/not_covered | checked/errors/warnings/issues[{index,code,severity,message}]/policy{digest,gate,source}；记录 success/errorReason/errorMessage/payer/transaction/network/amount/resource/timestamp/nonce | seq/type/from_state/to_state/to_location/operator/evidence_sha256[]/prev_hash/occurred_at/hash；evidence{type,file_key,sha256,captured_at} |
| 哈希输入 | sha256(detail ‖ `\n--split--\n` ‖ preview)，脱敏后字节，不经 JSON 重序列化 | sha256(`factseal-gate/v1\|op=..\|amount_cents=..\|pii=0/1`)，不含 channel，三端同封签 | sha256(policy canonical JSON 字节)，写作 `sha256:<hex>`，shasum 可复算 | sha256(`prev\|item\|seq\|type\|from\|to\|loc\|epoch_ms\|排序后证据哈希`)，数据库生成列计算 |
| 算法版本 | seal_algo=`v1` 写进产物；缺失按 v1；未知版本报错不退回 | seal.algo=`v1`；verify_tagged 同语义（移植 assay 教训） | digest 前缀 `sha256:` 即算法声明；无版本字段 | 无版本字段；规则在 SQL 函数 `yucun_movement_hash` |
| 时间戳 | capturedAt/fetched_at（ISO 8601） | 收据本身无时间戳；evidence.json 有 generated_at | 记录 timestamp（RFC 3339，可选）；报告无生成时间 | occurred_at/captured_at/created_at（timestamptz）；哈希内用 epoch 毫秒 |
| 链 | 无（索引批量复核） | 审计链 seq/prev_seal/action/seal，首条 prev=GENESIS（借鉴 yucun） | 无（nonce 防重放、tx hash 归一化去重） | 哈希链 seq/prev_hash/hash，首条 prev=GENESIS，结构验证与内容重算分层 |
| 签名 | 无（哈希封条） | Ed25519 服务层签名（公钥/签名 hex），核心零依赖 | 无（policy digest 只命名规则，非认证） | 无（物理封条 seal_no + 封条照证据） |
| 校验方式 | verify_index 重读文件重算；区间 seal_ranges 防「文件没全进哈希」；listed=0 不算通过 | verify/verify_tagged 重算常量时间比较；链 verify 返回第一个断点 | validate_all 产出 findings；policy apply 后计数由同一构造器重算 | verify_structure 查连续性；`yucun_verify_chain` 重算内容哈希，返回 seq/ok/reason |
| 失败语义 | 缺文件/哈希不符/区间不符分原因上报；未知算法整批中止并点名 | 未知算法 Err；链断点分型（Empty/SeqGap/BrokenPrev/SealMismatch 等） | FailOn 阈值 none<error<warning；CLI 只能收紧不能放松已审阈值；无 tx hash 的成功记录显式警告不静默跳过 | 断点分型（Empty/FirstSeqWrong/SeqGap/BrokenPrev/EmptyHash）；证据类型不足在领域层拒绝并点名缺哪类 |

已有的跨项目移植（说明家族本来就在互相借）：factseal 审计链借 yucun
哈希链、封签版本语义借 assay；assay 证据字节序「唯一权威定义」与
factseal canonical_op「唯一权威」是同一条纪律。

主要分叉（本契约要对齐的）：

- 时间戳有无与格式不一（factseal 收据、kite 报告无生成时间）。
- 结论字段各叫各的：verdict/decision、errors/warnings 计数、ok/reason。
- 「已证明/假设/不覆盖」三栏只有 factseal 有，其余项目边界靠文档。
- 哈希写法不一：裸 hex 与 `sha256:<hex>` 并存；版本声明有无不一。
- 出处字段不一：assay 有请求出处，kite 有 policy 出处，yucun 有经手人。

## 2. 共享信封（最小公共字段集）

每份对外产物（证据包、回执、闸门报告）在原生字段之外，
应能映射出以下信封。字段名 snake_case，时间 RFC 3339 带时区。

| 字段 | 必填 | 语义 |
|---|---|---|
| contract | 是 | 固定 `verifiable-family/v1`；未知值校验报错 |
| kind | 是 | `evidence` / `receipt` / `gate` 三契约之一 |
| project | 是 | 产出项目名，如 `assay` |
| subject | 是 | `{id, name?}` 被判定/存证的对象 |
| issued_at | 是 | 产物生成时间，RFC 3339 |
| verdict | 是 | `{status, reasons[]}`；status 见第 5 节词表 |
| seal | 是 | `{algo, rule, sha256}`，见第 3 节 |
| proven / assumed / not_covered | 是 | 三栏边界，借 factseal；无内容写空数组不省略 |
| provenance | 否 | 出处：source / policy_digest / policy_source / operator 等 |
| chain | 否 | `{seq, prev}`；首条 prev 固定 `GENESIS` |
| gate | 否 | `{fail_on, errors, warnings, violated}`，见第 4 节 |
| signature | 否 | `{algo, public_key, value}`；有签名时必填三件 |
| payload | 否 | 重算封条所需的最小输入（或其存放位置引用） |
| extensions | 否 | 项目专有字段，按项目名分命名空间，不进公共集 |

## 3. 证据包契约（kind=evidence）

- 原始字节优先：哈希算在落盘字节上，不经 JSON 重序列化（assay 不变量）。
- seal.algo 是版本声明，当前 `v1`；缺失只允许老产物按 v1，
  未知版本**报错**，不退回、不猜（assay/factseal 既有语义升为家族规则）。
- seal.rule 声明哈希输入的拼法，当前登记四条，新增规则先登记再使用：
  `assay-evidence-v1`、`factseal-canonical-op-v1`、
  `kite-policy-digest-v1`、`yucun-movement-v1`（拼法见第 1 节对照表）。
- seal.sha256 为 64 位小写 hex；kite 的 `sha256:<hex>` 写法在信封层
  允许，校验时剥前缀后比对，新产物推荐裸 hex + algo 字段。
- 证据缺失不等于通过：索引为空、文件缺失、区间不符都判失败并分原因
  （assay listed=0 不通过、yucun Empty 断点，升为家族规则）。
- 链式证据（yucun/factseal）额外满足：seq 从 1 连续、prev 首尾相接、
  首条 prev=GENESIS；结构验证与内容重算分开报，第一个断点点名。

## 4. 回执与闸门契约（kind=receipt / gate）

- 回执必须自带判定输入的封条：同一输入在任何端（CLI/MCP/Web）
  得到同一封签，来源渠道不进哈希（factseal canonical_op 纪律）。
- 闸门阈值词表 `none < error < warning`（kite FailOn）：
  violated 当且仅当 findings 达到阈值；计数必须由同一构造器
  从 findings 列表派生，不许手写计数与列表不一致。
- 阈值只能收紧不能放松：已评审/已提交的阈值是下限，
  单次调用的覆盖若放松必须拒绝并说明（kite resolve 语义升为家族规则；
  与「不手改基线、不放松闸门」同一条）。
- 被抑制/跳过的 finding 必须显式计数上报，不静默消失
  （kite silenced、无 tx hash 警告；assay skip 分原因计数）。
- 判定结论与证据分开：verdict 说结论，seal/provenance 说凭什么，
  proven/assumed/not_covered 说边界到哪。

## 5. verdict.status 词表

`pass` / `fail`（校验类）、`allow` / `block` / `review`（闸门判定类）。
项目原生词（如 factseal decision 大写、yucun ok 布尔）在 extensions
保留原样，信封层映射到词表，不改原生输出。

## 6. 各项目扩展点与接入顺序

| 项目 | 已满足 | 接入时补 |
|---|---|---|
| assay | seal_algo 版本语义、缺失判失败、出处字段 | 信封映射；proven 三栏；issued_at 已有 capturedAt 可映射 |
| factseal | 三栏、canonical 封签、审计链、Ed25519 签名 | 收据补 issued_at；subject 映射 |
| kite-x402-reconciler | policy provenance、FailOn 语义、silenced 计数 | 报告补 issued_at 与 verdict；digest 剥前缀映射 |
| yucun | 哈希链、证据类型策略、断点分型 | 导出信封 JSON；seal.rule/algo 声明；三栏 |
| moonpub | 回执台账、dry-run/合规闸门（据整合地图） | 先盘点回执格式再登记 rule，不在本规格臆测字段 |

接入顺序建议：先 yucun/factseal 导出信封（字段最齐），
再 kite 报告，最后 assay 索引。任一项目接入都不改原生格式，
只加一层映射导出，老产物照常可验。

## 7. 验收

- 同一校验逻辑验四项目样例：`verify_family_receipts.py`
  对 `family-receipts.sample.json` 四份样例（每项目一份，
  按各自原生规则构造）全部 PASS；
  `--selftest` 逐份篡改 payload，篡改必须全部被抓住。
- 未知 contract/algo/rule、缺必填字段、链首 prev 非 GENESIS、
  gate.violated 与阈值不自洽，校验一律失败（fail-closed）。
- 本规格不改判定口径、不改基线、不放松任何闸门；
  样例为构造数据，不含真实用户数据与密钥。

运行：

```bash
python3 docs/sdd/verify_family_receipts.py --selftest \
  docs/sdd/family-receipts.sample.json
```

诚实边界：样例证明的是「信封 + 四条原生哈希规则可被同一逻辑复核」，
不证明各项目已产出信封格式——那是第 6 节的后续接入工作，
每项接入各自走 SDD 与 CI。
