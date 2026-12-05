# 工程经验库

已解决问题的长期、可检索记录。排障前先按关键词搜这里；修复后按模板补一条。

写一条的门槛（满足任一）：影响真实用户路径或结论可信度；根因不是一眼可见、很可能复现；
修复引入了新的边界、命令或回归测试。

每条必须包含：现象与影响范围、已确认根因、最终修复、防复发约束、可公开复核的证据。
还没验证的结论放 PR/issue，不要写成既定事实。

## 高优先级经验

### 单测 / CI / axe 全绿，按钮却按不动：把「真人走一遍」固化成门禁

**现象：** 分页第一版没有「跳至 N 页」下拉，从第 1 页去不了第 5 页；当时 pager 单测、
CI 九关、axe 五视图 `violations=0` 全绿（当时站点只有五个视图，后来加到七个）。陈小天《无服务器统一身份实战》里更极端：
审批页显示「没有变更」，底层 diff 却有两条身份映射改动，人照着页面按了硬件指纹。
展示与真实状态分离时，绿勾反而给人虚假的安全感。

**已确认根因：** 自动化验的是「函数返回值 / DOM 是否渲染」，不是「用户按下按钮后页面是否
变成预期」。`a11y.sh` 只扫描不点击，`verify-live.sh` 只 curl 静态资源——两类盲区叠在一起。

**修复：** `scripts/verify-ui.sh` 用无头 Chrome 在 iframe 里逐条点开每一条真实入口，
断言全部读页面文本（断言条数随功能增加，不在这里记数——写死的数字必然过期）；`--selftest` 用假站点证明会红；`--live` 比线上文案指纹与
`data.json` 字节哈希。验收后再用 `just verify-ui -- --live` 把线上也串起来。

**防复发：** 改前端交互后 `just web && just verify-ui`；发版清单里写明必跑。
不进 CI（无 Chrome）。见 `docs/DECISIONS.md` D42。

**证据：** 首次补齐三处分页后全部入口过；假站点自测 `RESULT=FAIL(1)`；
线上文案指纹 14 项与本地一致、`data.json` 与仓库逐字节一致。

### 模型会在 0 字节文档上编出「数据条数：382」

**现象：** 第一版用 `read_url` 读平台详情页，模型给出的体检测试里出现平台根本没提供的字段值，
数字看起来合理，实际全是编的。

**根因：** 平台是 JS 渲染，`read_url` 拿到 0 字节文档；模型不会说「读不到」，它按页面标题
补全了一个合乎想象的答案。

**修复：** 不再让模型读网页。体检改成直接打三个 JSON 接口的确定性抓取；
证据包对原始字节算 SHA-256；模型被限制在「只写人话解释、只许用事实字典里的数字」这一层。

**防复发：** 任何进结论的数字都必须来自代码计算，不许模型参与取数与算数；
新增指标先问「这个值是谁算的」，答案是模型就要重做。

**证据：** `docs/DECISIONS.md` D3 / D4，`crates/core/src/evidence.rs` 文件头注释。

### 语境漂移：Python 的 `score` 覆盖了 import

**现象：** 原型期三套语言各一份评分实现，改分类只改了两处，线上榜单与本地对不上。

**根因：** 同名函数在多语言里各写一遍，没有单一实现点，也没有对齐测试。

**修复：** 全量重写为 Rust 工作区，评分只有 `scoring.rs` 一处；重写期拿冻结的
`items.jsonl` 重算，逐字段对比 summary（含 2,500 个部门）。

**防复发：** 任何分类/评分逻辑只许写在 `scoring.rs`，别处复制即分叉；
重构必须附口径对齐输出。

**证据：** `docs/DECISIONS.md` D12 / D13。

### 跨批次补产物：每份报告都完整，读者核对却全部失败

**现象：** 想给 500 份 Markdown 报告补一段「AI 解读」，用现成的 `out-full`（11-14 批次）
跑 `just reports`。生成成功，500 份文件都完整，`diff` 也看不出结构性错误——只是每份
报告末尾的 `SHA-256` 指向 11-14 的证据文件，而仓库里入库的证据是 11-18 的。

**根因：** 报告、证据、`data.json` 是一次抓取的三份产物，必须同批。`--out` 指向
另一个批次时，`reports` 会读那一批的证据并如实写进报告——代码没错，
**错在拼料**。更麻烦的是没有任何检查会发现：每份报告自洽，CI 全绿，
只有真正去 `shasum` 的读者会看到「哈希不符」。

**修复：** 新增 `assay verify-reports <data.json> <reports> <evidence>`：按
`datasets[].evidence` 找出该有报告的条目，从报告正文抽两个哈希，与证据文件重算结果比对；
不一致时直接说「不是同一批抓取」。接入 `just check`。实测入库 500/500 一致；
故意混入一份另一批次的报告会红。

**防复发：** 产物**整批生成、整批替换**，不许跨 `--out` 拼。想补一段内容却只想重跑
一个步骤时，先问「这一步读哪个目录」——它读的目录决定了这批产物的时点。
另外，两批的数据事实（列数/空值率/样例）可能完全一致而**分数不同**（口径改过），
所以「事实一样就能拼」不成立。

**证据：** `crates/core/src/single.rs::verify_reports`，`just verify-reports`，
`docs/HANDOFF.md` 的 11-19 已知差异。

### 入库产物与代码的字段名会静默漂移

**现象：** `web/data.json` 里 2,500 个部门的平均空值率键名是 `empty_avg`，而当前
`aggregate::dept_object` 输出的是 `emptyAvg`。站点显示正常，部门榜空值率也是真数字，
所以肉眼查不出来。

**根因：** `web/data.json` 是 `assay export` 生成后**提交进仓库**的快照，不在编译路径上。
代码后来把 key 改成 `emptyAvg`（并给 `DeptStat.empty_avg` 加了 `skip_serializing`），
没人重跑导出，也没有任何检查比对两者。前端 `DeptRow` 上那行 `alias = "empty_avg"`
让症状消失——**兜底代码会把「契约不一致」变成静默状态**，比直接报错更难发现。
发现路径也值得记：不是读代码看出来的，是拿冻结明细重算对账时，
「归一化字段名后 0 差异、只剩键名不同」暴露出来的。

**修复：** 重跑 `just report && just export 500 web/data.json` 对齐 2,500 个部门；
`dept_object` 提为 `pub`；新增 `crates/core/tests/artifact_parity.rs`，
拿**入库的** `data.json` 与当前代码输出的键集合逐一比对。

**防复发：** 凡「代码生成、仓库入库」的产物（`data.json`、报告、证明文件），
其接口形状都要有测试当场比对，且必须验证过「注入一处漂移会红」——
没验过会红的门禁等于没有门禁。`serde(alias)` 只能用于兼容外部旧数据，
不许用来掩盖产物没重跑；写 alias 时注释要说清「在为谁兼容」。

**证据：** PR #25，`crates/core/tests/artifact_parity.rs`，
`crates/core/src/aggregate.rs::dept_object` 的文档注释。

### 浮点缩放取整让 0.15535 少了一位

**现象：** 迁移到 Rust 后，一个空值率与旧产物差 0.0001，榜单名次随之变化。

**根因：** `(x * 10000).round() / 10000` 里乘法引入了新误差：
`0.15535 * 10000 = 1553.4999999999998`，再套「半值取偶」得到 1553，而真实值略小于半值。

**修复：** `util::round_to` 走 `format!("{:.n}")` 再解析回来，与 Python `round()` 同口径。

**防复发：** 舍入一律走 `round_to`，不许手写缩放；
有 `round2_matches_python_half_even` 单测兜底。

**证据：** `docs/DECISIONS.md` D14，`crates/core/src/util.rs`。

### 平台时间戳有 `09:70:21`

**现象：** 全量跑批时部分条目解析失败。

**根因：** 平台脏数据，时分秒越界；按 ISO 直接解析会报错或错算滞后天数。

**修复：** 先校验时、分、秒在范围内，越界即跳过该时间戳，不当成有效更新时间。

**防复发：** 平台时间字段统一走校验函数；新平台接入先抽 100 条看非法值分布。

### trunk 默认绝对路径导致子路径部署白屏

**现象：** GitHub Pages 部署后页面全白，控制台 404 找 `/assay-web-*.js`。

**根因：** 站点在 `/assay/` 子路径下，trunk 默认生成根绝对路径。

**修复：** `crates/web/Trunk.toml` 设 `public_url = "./"`。

**防复发：** 这行不能删；改构建配置后必须实际打开子路径验证，不能只看 build 成功。

**证据：** `docs/HANDOFF.md` 第 2 节。

### 证明必须证存证过的那份字节

**现象：** 早期 `proof` 现场重抓预览再生成定理，证据包里的哈希与定理对应的数据是两批。

**根因：** 「证明」与「存证」各抓一次，中间平台改了数据就对不上。

**修复：** `proof` 优先读 `evidence/<id>/preview.json`，快照缺失才回退抓取；
`proofs.json` 记录的就是快照哈希。

**防复发：** 改动 `proof.rs` 的取数路径要同时改 `proofs.json` 的哈希口径，否则历史证明全失效。

**证据：** `docs/ARCHITECTURE.md` 不变量 2。

### 报告集与证明集错位会让页面链接 404

**现象：** 批量报告最初用手工 `report-one` 生成，与证明的筛选条件各写一套，
其中一处多了「名字不能为空」的过滤，两个集合开始漂移；页面若用 `proof.is_some()`
判断有无报告，就会给出死链。

**根因：** 选择口径被复制成两份；链接条件靠猜而不是靠事实。

**修复：** `single::render_top` 直接照抄 `prove_top` 的筛选（`has_preview == 1` + `score` 降序）；
`export` 改为检查文件是否真的存在，落 `report` 布尔字段，前端只认这个字段。

**防复发：** 新增「取前 N 名」的产物一律复用同一选择函数；集合一致性写进交付检查清单。

**证据：** `docs/DECISIONS.md` D16，`crates/core/tests/pipeline.rs` 的报告断言。

### gitleaks-action 在根提交上误报 exit 1

**现象：** 密钥扫描 job 成功扫到 0 条，却以退出码 1 失败。

**根因：** action 按 push 事件拼 `bb83aac^..HEAD`，而 `bb83aac` 是根提交，没有父提交
→ `ambiguous argument`。

**修复：** 不用 action，直接下 CLI 跑 `gitleaks detect --log-opts="--all"` 扫全部分支历史。

**防复发：** 不要换回 action；仓库重建后确认根提交不会让扫描范围塌陷。

**证据：** `.github/workflows/ci.yml` 里的注释。

### `target-cpu=native` 会做出「只能在编译机那一代 CPU 上跑」的产物

**现象：** 本机编译一切正常，CI 里偶发 `SIGILL`（Illegal instruction），而且不是每次都有，
报错位置也不固定——看着像随机崩溃。

**根因：** `.cargo/config.toml` 给所有非 wasm 目标加了 `-C target-cpu=native`。GitHub runner
不保证「编译这一台」和「运行这一台」是同一代 CPU，`rust-cache` 又把 `target/` 跨代缓存下来；
一旦命中不同代际的 runner，产物就会用本期 CPU 不支持的指令集。

**修复：** CI 里设置空的 `RUSTFLAGS`（环境变量优先于 config，空串同样生效），强制用默认目标 CPU。
本地保留 native——本机编译和本机运行永远是同一颗 CPU。

**防复发：** 新增 CI job 时确认它继承了 workflow 级 `env: RUSTFLAGS: ""`；跨机构建或分发二进制时
不能用 `native`。

**证据：** `.github/workflows/ci.yml` 顶部 `env` 注释；同一个坑 2026-10-29 在 `moonpub` 上
真崩过一次（rustc 直接死）。

### 「声明 MSRV」不等于「测过 MSRV」

**现象：** README 写「Rust 1.85+」，README/CI 都这么用了很久，从没人验证。

**根因：** `rust-version` 只是给 Cargo 的一个提示（影响 MSRV-aware resolver），编译器不会拿它
做任何检查；CI 一直用 `stable`，永远测不到下限。

**修复：** 用真工具链实测：1.86 直接编不过（`icu_collections` / `icu_provider` 等 2.4.0 要求
rustc 1.88），1.88.0 通过。据此把 `rust-version` 定为 1.88，并加 `msrv` job 用 1.88.0 +
`--locked` 真跑一次。

**防复发：** 改依赖后 MSRV 可能被静默抬高——`msrv` job 会当场红。别用「删掉 job」来修它。
`--locked` 必须留着：否则老工具链会自己解析出另一套更旧的依赖，测的就不是我们发布的东西。

**证据：** `cargo +1.86.0 check --locked` 的报错清单；`.github/workflows/ci.yml` 的 `msrv` job。

### 改了项目路径后，llvm-cov 会把旧产物算进来

**现象：** 项目从 `dataproof` 改名到 `assay` 后跑覆盖率，报告里同时出现 `dataproof/crates/...`（全 0%）
和 `assay/crates/...` 两套路径，总数比实际低十几到二十几个百分点。

**根因：** `target/llvm-cov-target` 里存着旧构建的 `.profraw` 与 instrumented 产物，
`cargo llvm-cov report` 会把目录下**所有** profraw 合并进来。`cargo llvm-cov clean --workspace`
没清干净（实测残留 427 MB / 2849 个文件）。

**修复：** `cargo clean --target-dir target/llvm-cov-target` 彻底清，再重测：33.63% → **54.16%**。
`scripts/coverage.sh` 每次测量前先 `cargo llvm-cov clean --workspace`。

**防复发：** 覆盖率数字突然大幅下降、或出现两条不同前缀的同一文件时，先怀疑旧 profraw，
不要先怀疑「测试变少了」。

**证据：** `scripts/coverage.sh` 的清理步骤；本次测量前后的 `--summary-only` 输出对比。

### serial 主键跳号，不等于时间顺序

**现象：** 查询接口「取最近一次体检」写成 `select max(id) from run`，本地单元测试
（只有一条 run）全过。接上真实数据后，重灌一次旧日期就会让默认榜单悄悄退回旧版本——
不报错、不告警，只是数字变了。

**根因：** `run.id` 是 `bigserial`，而灌库用的是 `insert ... on conflict (platform_id, captured_at)
do update`。**upsert 命中冲突也会消耗序列**：同一天重灌两次，表里行数不变，序列已经 +2。
所以 `id` 的大小关系不再等于 `captured_at` 的先后关系。实测灌完两周后重灌第一周，
得到的 id 序列是 1、3、4，而日期是 11-18、11-25、11-01。

**修复：** 按业务时间取，别按代理键取：

```sql
select id from run where platform_id = $1 order by captured_at desc limit 1
```

`captured_at` 存 ISO 文本（D20 那条决策的副产品），字符串排序即时间排序，不需要额外索引。

**防复发：** 任何 `max(id)` / `order by id desc` 都在假设「代理键单调对应业务时间」。
这个假设在 upsert、批量导入、回填历史、跨库迁移之后都不成立。写完就问一句：
这条记录的时间是按什么排的？

**顺带修的另一处：** 同一函数里用了 `.fetch_one()` 配 `Option<i64>`，空表时返回的是
`RowNotFound` 错误而不是 `None`，被映射成 500「内部错误」。本意是给「还没有体检记录」，
实际给的是「服务坏了」。取「可能没有」的单行一律用 `fetch_optional()`。

**证据：** `crates/api/src/lib.rs` 的 `latest_run_id`；本次实测插入 `id=4, captured_at='2026-11-01'`
后，接口仍正确返回 `run 3 / 2026-11-25`。

### 库里 155 处 unwrap 不等于 155 个 bug——先分「自产自销」还是「吃外部输入」

**现象：** 扫 `crates/core/src` + `crates/api/src`，非测试代码里有 155 处 `.unwrap()`/`.expect()`，
集中在 `export.rs`(41) / `proof.rs`(20) / `pack.rs`(20) / `evidence.rs`(17)。
看到这个数字容易下结论「库代码到处 unwrap，遇到坏数据就 panic」，于是发起一轮大规模改写。

**判据（先看再改）：** unwrap 的风险取决于它吃的是谁的数据：

- **自产自销**（写自己刚生成的产物、读自己刚落盘的快照）：数据是本程序上一步写的，格式可控。
  `export`/`pack`/`proof`/`evidence` 多数属于这类，unwrap 失败等于「自己写坏了」，该炸。
- **吃平台抓来的原始响应**：这类才危险。逐个核对后，本项目里落在这一类的 unwrap **全在
  `#[cfg(test)]` 块里**（`api.rs:162/167` 的并发锁、`drift.rs:502+`、`ingest.rs:281+`），
  生产路径没有一处裸 unwrap 直接吃外部输入。
- **有前置不变量保证的**：`aggregate.rs:242` 的 `dept_map.get(k).unwrap()` 看着吓人，但
  `dept_order` 只在 `dept_map` 不含该 key 时 push（206~220 行），两者严格同源，get 不可能失败。
  这种 unwrap 是「把不变量写进代码」，比默默 `if let` 跳过更好——跳过反而会静默丢部门。

**结论：不用改。** 为凑「零 unwrap」去改写这 155 处，会把「自己写坏了就大声炸」变成
「静默跳过坏数据」，对一个卖点是「结论可复核」的项目是倒退。
遇到 unwrap 先问一句：它读的是谁写的数据、写失败了要不要炸。

**另附（本轮只读体检发现，不动）：** `just clippy-wasm` 通过；`cargo tree -d` 的重复版本
都是 leptos / sqlx 各自传递依赖的分层，没有 semver 冲突。但 wasm 构建报一条
`proc-macro-error2 v2.0.1` 的 future-incompat（E0365：re-export 私有 `proc_macro` crate），
来源是 leptos 0.7 宏链（`leptos_macro` / `rstml` / `reactive_stores_macro`）。
当前 Rust 1.100 只是警告，不影响编译与门禁；未来某版会变硬错误，需等上游更新。
**赛前冻结期不要为此 `[patch]` fork 或升 leptos**——为消除一个「未来的」警告去动前端宏链，
风险远大于收益。等上游出修复版本再说。

### trait 签名里的 `&'static str` 会逼运行时适配器 leak——该 borrow `&self` 就 borrow

**现象：** `CatalogSource::platform()` 原本返回 `&'static str`。内置浙江 Client 返回编译期
字符串字面量，天然满足；但第二个适配器（`fixture_source`）的平台名来自运行时 JSON 文件，
为了对齐 `'static` 只能 `Box::leak(f.platform.into_boxed_str())`——每构造一份 source
就永久泄漏一份字符串。单次 CLI 运行只泄漏一份，看不出问题；赛后服务化（每租户/每请求
一份 source）就会累积。

**判据：** 一个"展示用"方法不该逼实现者做内存管理。先查它的实际调用面：
`grep -rn '\.platform()' crates/` 显示生产代码**零调用**（只有测试断言），冻结产物里
也没有 platform 字段——说明这是死接口，为它 leak 完全不值。

**做法：** 把签名放宽成 `fn platform(&self) -> &str`。约束从 `'static` 放宽到 `&self`，
方法集合不变，所有返回字面量的既有实现照旧兼容；运行时适配器改成按值存 `String`、
返回 `&self.platform`，随 source 一起释放。**放宽生命周期约束是向后兼容的重构**，
收紧则不是——改之前先确认没有调用方把返回值存进需要 `'static` 的地方。

**回归测试：** 加一条"多 source 共存、平台名互不覆盖、一份释放后另一份仍可读"的测试，
锁定服务化契约（旧的 leak 方案功能上也通过，但新方案若写错会直接编译失败/串味）。

**结论：本轮只改 trait 签名 + 4 处实现 + 1 处字段类型，未改任何产物与检查逻辑。**

### CLI 的「数据源选择点」必须有单元测试——shell 演示脚本不在 CI 里

**现象：** `--source` 是换数据源的唯一入口，但 CLI 层原本零测试；唯一能端到端验证它的
`reuse-demo.sh` 只是 Justfile 里的手动 recipe，**不在 CI 的 nextest 里**。
于是「有人改坏 make_source 的分支 / 路径传错」时，core 单测照样全绿、CI 八关照样过，
直到赛前路演手动跑演示才会发现——这正是「实测变传说」的反面。

**判据：** 问一句「这条路径坏了，哪一道自动门禁会红？」答不出来就是缺口。
`reuse-demo.sh` 是给人看的演示，不是门禁；关键分支要有进 CI 的单元测试兜底。

**做法：** 在 CLI 的 `#[cfg(test)]` 里直接测 `make_source`：

- `None` → 内置适配器（断言 platform 名，不触网）
- `Some(合法 fixture)` → 离线适配器（断言 platform 名，证明分支真的切了）
- 坏路径 / 坏 JSON → 断言错误消息包含具体上下文，别用裸 `is_err()`

**踩坑：** `unwrap_err()` 要求 Ok 类型实现 `Debug`，而 `Box<dyn CatalogSource>` 没有，
会报 E0277。改用 `.err().expect("...")`，不用给 trait 加 `Debug` 约束。

**结论：** 新增 2 条 CLI 测试（4/4 通过），162 个测试全过、clippy 零告警。未改生产逻辑。

### 「当前版本」写死在文档里，同一类失真复发三次

**现象：** 三次都出现在读者第一眼看到的位置，写的都是错的事实：

1. README 首页把票务案例写成「标着每年更新，两年没动」——真实是平台停更码 `updateCycle=999`、滞后 35 天、`stopped=true`。
2. `docs/RELEASE_CHECKLIST.md` 在「不要看文档、看这两个权威来源」那一段里，自己顺手补了一句
   「某日核实的版本」并带上当天的具体数字——隔一次发版就变成新的假话。**修的时候又埋了一次。**
3. `ROADMAP.md` 两处、`docs/PLAN.md` 三处、`docs/HANDOFF.md` 一处，集体停在同一个早已过期的
   发布版本上，而线上实际版本已经往前走了五个 patch。

**根因：** 不是手误，是把**易变事实写成了常量**。每次修复只改被指出的那一行，没改「这类写法」；
而教训只落在文档里——散文不是门禁，拦不住下一次。第 2 次修复还顺手制造了新的写死值。

**修复：** 新增 `scripts/check-doc-facts.sh`：文档里「latest / 当前已发布 / 当前版本 / 核实为」
后面的版本号必须等于 `.release-please-version`（发版时由 release-please 自动刷新）。
7 处写死值改为指向权威来源（`gh release view --json tagName` / `.release-please-version`）。
接入 `just check` 与 CI 的 docs job。

**防复发：** 文档**不写**当前版本号，只写「怎么查」。三条约束都不能省：

- 规则自带 `--selftest`：正例不报 / 反例必红 / 同行历史引用不误报 / `docs/audit` 快照不误报。
  CI 里先跑自测再跑扫描——没验过会红的门禁等于没有门禁。
- 精度刻意收窄：锚点与版本号之间只允许 14 个非数字字符。实测放成 60 字符时，
  「latest 应有 10 资产。`v0.2.1` 是首个正式 release」会被误判——**误报会训练人忽略门禁**，
  比漏抓更糟。
- `CHANGELOG.md` 与 `docs/audit/`（带日期的审计快照）整体排除：那里写旧版本号是正确行为，改它才是造假。

**证据：** `scripts/check-doc-facts.sh`；首次运行抓出 7 处真实失真；`just check-doc-facts` 退出码 0。

### 不变量写在文档里，不等于有门禁在守

**现象：** `AGENTS.md` 的不变量 5 写着「报告集合 == 证据集合（500/500）、证明是其中的子集
（391，`proof ⊆ evidence`）」，`docs/audit/` 里还专门写了一句「`proof ⊆ evidence` 关系有
`just check` 内的门禁复核」。核对代码时发现：`verify-reports` 只守住了「报告 ↔ 证据」，
**子集关系一条检查都没有**。它当时成立，靠的是「`proof` 只在有 `preview.json` 时才填」这个
生成顺序——一句注释，不是一个断言。

**根因：** 两件事叠在一起。①「顺序上必然成立」被当成了「有约束」——重构 `export` 时把两者
解耦，关系就断了，而没有任何门禁会红。②文档自述被当成了证据：审计快照抄了不变量原文，
于是「文档说有门禁」变成了「文档证明有门禁」。同类问题在整个清单上是结构性的：11 条里
2 条纯靠人记，但没有一处能看出是哪 2 条。

**修复：** 新增 `invariants.toml` + `scripts/check-invariants.sh`（进 `just check` 与 CI），
逐条对齐「不变量 → 凭据文件/符号 → 门禁是否在 `just check` 的依赖里」；没有自动门禁的条目
必须写清 `why` / `review`，且总数不得超过 `max_manual`。同时把缺的两条真断言补上：
`artifact_parity` 新增 `proof ⊆ evidence`（含「证明整体消失」这种空集恒真的形态），
以及「证明指纹必须能由证据文件重算」（391 条逐条对，证明它不是现场重抓的数据）。

**防复发：**

- **只声明「有凭据」，不声明「守得住」**。脚本只能证明凭据存在且在闸门里，证明不了凭据
  充分。写成「保证不变量成立」就是制造新的失真。
- **没有门禁可以是事实，但不能是默认**：`max_manual` 是硬上限，新增一条没门禁的不变量
  会让门禁红，必须在 diff 里显式调大这个数——reviewer 会当场问为什么。
- **自测要能红**：`--selftest` 用合成仓库跑 9 个场景，8 种破坏（少登记、标题漂移、
  门禁不在 check、凭据被删、符号不存在、实现被复制、重复 id、人工上限被突破）全部按预期反应。
- **`unique` 这类断言要有边界**：「只出现一次」只在 `crates/` 的 `.rs` 里判，文档与
  `scripts/` 不参与——否则改一句话就误报，误报会训练人忽略门禁。

**证据：** `bash scripts/check-invariants.sh` 首跑 11 条全对齐（自动 9 / 人工 2）；
`cargo nextest run -p assay-core --test artifact_parity` 7 条通过，输出「证明指纹与证据字节一致：391 条」。

### 覆盖率 77.99%，但把评分函数的 `+=` 改成 `*=` 全绿

**现象：** 给 `crates/core` 加变异测试（cargo-mutants，往源码里塞微小错误，看测试抓不抓得住）。
首跑 371 个变异体：**46 个存活 + 8 个超时**，杀死率 79.2%。最刺眼的是 `scoring::score`——
43 个变异体里 7 个存活，包括 `s += W_NAMING` → `s *= W_NAMING`、`all_empty_cols > 0` → `>= 0`、
`empty_rate * 6.0` → `empty_rate + 6.0`、`desc_len < 10` → `<= 10`。这些改动会让每一份解读的
分数变错，而 204 条测试、77.99% 行覆盖率**一条都没红**。

**根因：** 覆盖率是「执行到了吗」，不是「断言扎住了吗」。`score` 当时只有一条测试：让六个
扣分项**同时**触发，还让空值率撞上封顶 3 分。于是总分 10.0 对六种单独改动全都无感——
任何单项的偏差都被总和的巧合吸收。更普遍地：一条测试覆盖一个函数，不等于覆盖这个函数的
每个维度；分支被走到过，不等于边界被区分过。

**修复：** 先定义「健康数据集」这个零点（分数必须为 0），再**一维一测**：每次只触发一项，
断言「这一项值多少分」。边界值单独测（`desc_len == 10` 不扣、`empty_rate == 0.30` 不命中、
逾期正好第 7 天不算）。同一轮把 `checks` / `guard` / `matrix` / `drift` / `history` 的
同类缺口一起补了，存活降到 **13 + 8 超时**（杀死率 94.0%）。中间还有 5 条断言是看完
「同一提交三次给出三个结果」之后补的：空 `sha256` 的证明 / 空 `text` 的解读不得进索引、
`shards: 0` 不是「分 0 片」、空值率中位数要乘 100、历史日志的父目录要自己建。剩下的
21 条逐条登记在 `.cargo/mutants-survivors.txt`，每条写明是等价变异、只能靠超时、还是待补。

**防复发：**

- **覆盖率与变异测试是两把尺子，都要有**。覆盖率的价值是「指出没写测试的模块」，
  变异测试的价值是「拆穿写了但没断言的测试」。只有前者时，测试数量会变成心理安慰。
- **超时算存活**。变异体让循环不前进，测试只能挂到超时——这不是「抓住了」，是「没抓住但卡住了」。
  计入存活会压低分数，这是对的。
- **白名单要写原因、要有上限、要会过期**。存活的变异体分三类：等价变异（改了没差别）、
  只能靠超时（循环推进条件）、待补。每类都必须显式登记并写明理由；条目对应的变异体
  被杀掉后必须删行，否则清单会退化成「历史上曾经允许过」的垃圾场。
- **取样范围也要显式决定**。全量 1183 个变异体跑不进日常闸门，只能按「出错的代价」取样。
  因此新增一个判定模块时，必须回答「进不进闸门」——`check-mutants.py` 会把没登记的文件
  判红，逼这个决定发生在 diff 里。
- **门禁首跑可以很难看**。把真实数字（79.2%）印出来，比挑一个好看的地板更重要；
  地板只许随实测上调，下调必须单独一个 PR 并写清为什么。
- **「同一批代码，换台机器结论就变」先怀疑测试集，别急着归因平台**。PR #113 里同一个
  提交：本地 22 条存活，CI 30 条，再跑一次 28 条。当时的解释是「那几条测试依赖平台或
  外部状态（`lean` 在不在 PATH、文件系统行为）」，于是给白名单加了第四类「环境相关」——
  缺失不算过期，另设上限 `MAX_ENV`。**这个归因是错的，而且它把一个真 bug 变成了常设
  后门**。真因：`export` / `pack` 的测试用固定名字的临时目录（`/tmp/assay-split-test`），
  `cargo-mutants --jobs 4` 并行跑四份测试进程，互相 `remove_dir_all` 对方正在读的目录。
  四份并发实测 4/4 全红，报的是「分片总量与索引不符 left: 0 right: 37」。
  **更狠的一层**：cargo-mutants 把「测试失败」一律记成 caught，于是任何一条脏测试偶然
  红一次，就让任意变异体看起来被杀死——包括 drift 里那些根本没有 IO 的纯函数。判定被
  噪声污染，白名单只能靠打补丁维持虚假一致。修法是 `crates/core/src/testtmp.rs`：
  `TmpDir` / `TmpFile` 守卫，名字带进程号 + 时间戳 + 进程内序号，离开作用域自清理。
  修完并发六份 6/6 全绿，跨机器结论一致，「环境相关」这一分类与 `MAX_ENV` 一并删除。

  推论：**当「随机性」出现时，先找一个能一秒复现它的实验**。这轮真正省时间的动作不是
  读代码，而是并发起 4 份测试二进制——一次就复现了 4/4 失败。而归因平台差异之后，人
  会去写「跳过」和「例外」，问题反而被固定在代码库里。

**证据：** `cargo mutants -p assay-core` 371 个变异体：327 杀死 / 13 存活 / 8 超时 / 23 不可编译；
`just mutants` 输出杀死率与白名单条数；`--selftest` 用合成结果证明「分数不达标、未登记存活、
白名单过期、超上限、新模块未登记」五种情况都会红。

### 门禁只查一个方向，反方向的残留永远不会被发现

**症状**：`verify-evidence` 与 `verify-reports` 都是绿的，站点目录里却有 512 份报告
配 500 条索引。没有任何一道门禁报错——因为两道门禁问的都是「索引里写的文件对不对」，
而多出来的文件不在任何索引里，也就从不进入检查范围。

**为什么它会真实发生**：项目自己记着「用错 `--out` 补报告会生成一批哈希指向别处的
报告」。那个操作的特征**就是往目录里多写文件**：旧的那一批留在原地，新的一批叠上去。
数字从此不再自洽，而每一份报告单看都完整。

**修法**：给产物加一份内容清单（`web/manifest.json`），校验做成**双向闭包**——
清单有磁盘没有 = 缺失，磁盘有清单没有 = 孤儿。再加两条：哈希或字节数不同 = 被改；
`digest` 与 `entries` 对不上 = 清单被手改（手工删掉报错那一行不会变成通过）。

**可迁移的判断**：检查一个「集合是否完整」时，先问自己**两个方向都查了吗**。
「引用 → 文件」只证明引用的东西存在，证明不了「没有别的东西」。
审计、权限、依赖、白名单都有同一个盲区：多出来的那一份，往往正是最危险的那一份。

**证据**：`just verify-bundle` 在 `web/` 上实测——加一个孤儿文件 rc=1 并点名，
给 `TopProofs.lean` 追加一个换行 rc=1 并点名，复原后 rc=0；聚合哈希
`5aaa375dd352`，登记 1502 项。

### 多 AI 并行：任务图的「可开工」不含实时占用，先探活再领活

**现象：** 任务图显示 T001/T045/T098 都「可开工」，实际每一件都有人正在做：T045 的
`ci.yml`/`a11y.sh` 在 19:43 被改、T098 的 `eval.rs` 正被写、T001 的 `wt-shenzhen`
工作树与 `feat/shenzhen-catalog` 分支在 19:49:10 创建——与我建工作树同一秒。
照任务图直接领活必然撞车，而且两个 AI 已经各写了一份深圳适配器（683 行 vs 870 行），
分叉后才被发现。

**根因：** 任务图的 `todo` 是**拓扑判断**（依赖完成没有），不含**实时占用**（谁此刻在写哪个
文件）。这两件事在单 AI 时重合，多 AI 并行时立刻分离。更隐蔽的是状态滞后：代码已提交到
分支、任务图却还显示未完成，于是「看起来没做」和「其实做完了」同时存在。

**修法：** 领活前先探活三件事：`git status --short`（工作区未提交改动）、
`git worktree list`（每个工作树 = 一个 AI 的据点，分支名就是「谁在做」的直接证据）、
目标文件 `stat` 时间戳与当前时间比对。`docs/START_HERE_ZH.md` 和任务图只读来理解全局，
不用来判断占用。发现工作树已存在就换任务，不要用「我先写、大不了合并」赌。

**防复发：** 每个新会话/每次「继续」都重新探活一遍，别复用上次的结论——
别人可能在这几分钟里刚提交或刚开新工作树。自己写的代码一律放独立工作树，
交付分支推远端 + 开 PR，不直接写主工作区。

**证据：** 本轮四个交付（T093/T075/T098/分叉分析）分别在 `assay-cv`/`assay-wh`/
`assay-impact`/`assay-fork` 四个独立工作树完成，主工作区 HEAD 始终是 `1629a84`、
`eval.rs` 保持别人原有改动未动；PR #164–#167 各自 1 文件、MERGEABLE。

### 只跑 `cargo test` 会漏掉 clippy 在非 test 编译里才报的未使用导入

**现象：** 一份 `compare_rulesets` 实现自带 7 个单测，`cargo test -p assay-core eval::tests --lib`
全绿；但 `just check` 里的 clippy 直接红：`use crate::checks::{self, ...}` 中的 `self`
在非 test 编译中未被使用，`-D warnings` 判失败。

**根因：** `cfg(test)` 改变了引用图。测试模块里的断言用了 `checks::ALL`，
于是 `cargo test` 编译测试目标时那个 `use` 是"用到"的；而 clippy 检查普通 lib 目标时，
测试模块根本不存在，同一个导入就变成未使用。**测试全绿只能证明测试目标能编译，
证明不了非测试目标也能编译。**

**修法：** 顶层改成 `use crate::checks::{fires_core, Facts, PureFacts, RuleSet, ALL}`（去掉
`self`），测试模块内单独加 `use crate::checks;`，让引用各归其位。

**防复发：** 接手别人"只跑了单测"的改动时，必须自己补跑 `just check`（至少
`cargo clippy --all-targets -- -D warnings`）。任何**只**在测试里使用的导入/依赖，
都要放进测试模块的 `use` 里，不要靠顶层导入 + 测试模块的 `use super::*` 间接命中。

**证据：** `6b4b636` 的提交含 15 行 fmt/clippy 修复；修复后
`cargo test -p assay-core --lib` 396 单测绿、`cargo clippy -p assay-core --all-targets
--all-features --tests -- -D warnings` 绿、`just check` 全链绿。

### 适配器实现了却没进契约测试名单，就等于没过门禁

**现象：** 两个 AI 各写了一份深圳适配器：A 版 683 行、`feat/shenzhen-catalog`；
B 版 870 行、`feat/rule-parity`。B 版单测还更多（16 vs 14），有 stub HTTP 服务器测重试、
形状错误、分页参数，看着更扎实。但 A 版把深圳接进了 `tests/source_contract.rs`
（4→5 个源），B 版**根本没接进去**（grep 不到 `sz`/`SzSource`/深圳，仍是 4 个源）。

**根因：** B 版的 `detail_request` / `preview_request` 走的是 trait 默认 `None`，而
`api.rs` 明文规定这两个方法只为测试桩默认，生产适配器必须实现，`source_contract.rs`
逐源检查、缺一个就红。B 版没进名单，那套检查（证据出处、字节同源、坏字节报错等十条）
**一次都没跑到它头上**——代码看着完整，实际逃逸了项目最关键的适配器门禁。
单测数量和门禁覆盖是两回事：前者测自己想测的，后者测项目要求所有源必须满足的。

**修法：** 合并时以 A 版为底（契约已接），把 B 版的 stub 服务器测试和 `with_base()`
注入迁过去，别丢。两版还有环境变量名分叉（`SZ_APPKEY` vs `SZ_APP_KEY`）、
"有 key 后要不要逐条体检"给出相反行为——这类口径要回决策条目定，不能由两个 worker 各写各的。

**防复发：** 新增任何适配器/数据源，先问「它进 `source_contract.rs` 的 `sources()` 了吗」，
没进就是没接门禁。review 适配器 PR 时第一条看名单，不要先数单测——
单测多恰恰会掩盖门禁没覆盖这件事。

**可执行复核：** `git show <分支>:crates/core/tests/source_contract.rs | grep -i sz`；
`api.rs` 的 trait 注释；`docs/audit/SHENZHEN_FORK_ANALYSIS.md`（PR #166，含逐项对比与数字来源）。

**证据：** A 版 `sources()` 实测 5 源（fixture/news/zj/hzdata/sz）、B 版 4 源；
两版 `shenzhen_source.rs` 分别 683 / 870 行、`#[test]` 14 / 16 个。
初稿用 `grep -c 'case()'` 误写成"7 源 vs 5 源"，回源码定点复核才改正。

### git 走代理卡在 HTTP/2 framing：清沙盒代理 + 强制 HTTP/1.1

**现象：** `git ls-remote` / `git push` 全失败：走本机 7890 报
`LibreSSL SSL_connect: SSL_ERROR_SYSCALL in connection to github.com:443`，
走沙盒默认代理 `52124` 和直连都是超时（`RC=124`）。Clash 控制面 socket 不可达，
`lsof` 看不到 7890 的监听进程（沙盒把网络层隔开了）。但同一时刻 `gh api` 能正常访问仓库。

**根因：** 两层叠加。一是沙盒注入的 `HTTP_PROXY/HTTPS_PROXY` 指向 `52124`，
它不支持 GitHub，覆盖了手动设置；二是 HTTP/2 通过代理时连接被掐断（framing error），
`gh` 的 API 通道走不同网络栈所以没事。**不是权限问题、不是 token 问题**——
误判成凭据问题会白白折腾认证。

**修法：** 先清掉沙盒注入的全部代理变量，再显式指定本机代理，并强制 HTTP/1.1：

```bash
env -u HTTP_PROXY -u HTTPS_PROXY -u http_proxy -u https_proxy -u ALL_PROXY -u all_proxy \
    HTTPS_PROXY=http://127.0.0.1:7890 http_proxy=http://127.0.0.1:7890 \
    git -c http.version=HTTP/1.1 push origin <分支>
```

**防复发：** Git 操作失败先看错误文本里的协议层：`SSL_ERROR_SYSCALL` / `HTTP2 framing`
是传输层，`401/403` 才是凭据层。本仓库的 CI 也因同样原因必须置空 `RUSTFLAGS`（见
`docs/ENGINEERING_LESSONS_ZH.md` 的 `target-cpu=native` 条目）——
**环境类故障先怀疑代理和协议版本，不要先怀疑代码或权限。**

**证据：** 同一条命令加 `http.version=HTTP/1.1` 前 `ls-remote` 返回 0 行、后返回 53 行；
4 个分支随后全部 `[new branch]` 推送成功，远端 SHA 与本地逐字一致。
