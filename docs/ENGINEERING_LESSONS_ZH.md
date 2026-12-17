# 工程经验库

已解决问题的长期、可检索记录。排障前先按关键词搜这里；修复后按模板补一条。

写一条的门槛（满足任一）：影响真实用户路径或结论可信度；根因不是一眼可见、很可能复现；
修复引入了新的边界、命令或回归测试。

每条必须包含：现象与影响范围、已确认根因、最终修复、防复发约束、可公开复核的证据。
还没验证的结论放 PR/issue，不要写成既定事实。

设计动因也收在这里（同一套「看着对、其实会漂」的防复发逻辑）：它解释的是
**为什么某处故意写成两份 / 故意不做**，这类决定若不写下来，下一个 AI 会「顺手统一」
或「顺手补上」，把验证链悄悄退化。

## 高优先级经验

### 机器负责验证，人负责定义什么值得验证

**现象：** 这个文件里有一条反直觉的例外：`lean/FiresSpec.lean` 的 `DESC_MIN = 10`
与 `checks.rs` 的阈值字面量重复；项目同时明确写「不评价准确性」「没有权威源可比」。
按「阈值只在一处」的不变量看，两处都像是该修的坏味道。

**已确认根因：** 两种「重复 / 留白」都是刻意的，根因是验证的边界。
机器只能验证「实现符合给定规格」：规格若引用实现常量，就退化成「实现和自己相等」，
`by decide` 全过也什么都没证明——所以规格必须独立写第二份字面量，由
`just check-rule-parity` 在 640 组输入 × 10 条规则上逐条对账（6,400 条结论）把两份钉在一起。
反过来，「数据本身真不真」没有权威源可判定，机器给不出结论；人若硬给一个「准确性分」，
机器只会忠实执行一个编造的定义。所以那条线不是漏做，是**人划定的停止线**：
哈希只证明「没被改」，Lean 只证明「计数没算错」，两者都不声称证明「数据是真的」。

**防复发：** 改动判定逻辑时，先问「这是改规格（人的决定）还是改实现（bug）」：
改规格要写清理由并让对账两侧一起动，不许只改一边让它变绿；
有人提「加个准确性评分 / 权威度打分」时，先回到这条边界，别把「人该定义的」
塞给机器假装算出来。新增不变量登记进 `invariants.toml` 时同理——声明不等于约束，
门禁才是约束。

**证据：** `just check-rule-parity` 实跑输出「PASS 规格 ↔ 实现逐条一致：6400 条结论」；
`lean/FiresSpec.lean` 文件头第 15–20 行写明第二份字面量的理由；
`AGENTS.md` 不变量 6「准确性明确不评价」与不变量 10「阈值只在 checks.rs 出现一次」
及其例外。

### 主干从来没跑过 CI：门禁的「跳过」被当成了「通过」

**现象：** #209 / #215 / #216 三个互不相关的 PR 全红在同一个 job `mutants · 判定`，
报 6 条「白名单已过期」+ 2 条「未登记存活」。三个 PR 都没动 `crates/core`。

**已确认根因：** 两层叠在一起。
① `.github/workflows/ci.yml` 的 `push.branches` 只写了 `main`，而所有 PR 都往
`refactor/raw-table` 合——**主干合并之后从来没有一轮 CI**。门禁只在 PR 的 merge ref 上
跑一次；那一轮被 concurrency 取消、或者带着红合入之后，再没有任何轮次会重新问一遍。
② 纯文档轮把 mutants 判成跳过本身是合理的，但连续几十轮跳过之后，代码态就成了
「没人验过的状态」。白名单里 6 条要么指向已经搬走的代码（某个已删适配器的退避算术
搬进了 `retry_delay()`），要么已被新断言杀死（`proof.rs` 三条）。
逃掉的缺陷不是「测试没抓住」，是「没人再问」。

**修复：** `push.branches` 补上 `refactor/raw-table`；加 `schedule`（每天 UTC 18:00）
并在 changes 里对 schedule / workflow_dispatch 一律给 `mutants=true`；删掉 6 条失效登记；
`admission::demo_thresholds` 补「演示阈值不能是空表」的断言（空表时「来源 = demo /
标题 / 指纹」三条断言全过，只因为报告里根本没有行）。

**防复发：** 白名单过期保持硬红；**新增主干分支必须同步进 `push.branches`**——
那是唯一让「主干现在过不过」有人问的地方。

**同一道门禁抓到的第一个缺陷（同日，第二次逃逸）：** 收拢这批改动的合并列车 #220
按「取一侧」解冲突，把一个 4 空格缩进的 `.cargo/mutants.toml` 带进了主干（TOML 要求
2 空格，`.editorconfig` 里写着）。这不是新错误，是**同一个文件在合并时又被打回坏的那
一侧**；抓住它的是主干 push 轮 47,619,251,097 的「Format（TOML）」。修复：整份取干净的
一侧，不手工重排。结论：解冲突时「看起来对」不算判据，只有门禁算。

**证据：** run 47,611,178,350（#215）的判定日志；主干分支上只有 PR 轮的记录，
没有主干自己的轮。主干第一次自己的 push 轮是 47,619,251,097（抓出上面那个缩进）。

### 变异门禁把「已经被抓住」的变异体记成超时

**现象：** `field_baseline.rs:136 delete !` 被判存活，而同一段代码本地全量单测
1.67 秒就红了 7 条。

**已确认根因：** cargo-mutants 按基线自动把超时定到 40 秒；同一台 runner 上 4 个
变异体作业并行编译，测试时长被拖到 40 秒。证据：8 片里**只有 shard 4** 出现超时
（9 条），其余七片 0 条。超时是**负载**的读数，不是「断言没扎到」的读数。
更深一层：`field_baseline` 有一批测试还在用固定的 `std::env::temp_dir()` 名字，
4 个测试进程同时删同一个目录，任意变异体都会被撞成假「杀死」或假超时。

**修复：** 两条一起做才成立。① `.cargo/mutants.toml` 的 `timeout_multiplier` 5 → 10：
实测最慢的「杀死」是 `scoring.rs::score` 的 51.5 秒，而当时的片上限是 52 秒——余量
0.5 秒，随时翻面；提到 10 后上限约 104 秒。② 那些固定目录改用 `testtmp::TmpDir`
（进程号 + 时间戳 + 序号）。下限 `minimum_test_timeout` 保持 15：它只兜「空载基线过小」，
真正起作用的是乘数。

**防复发：** 下次看到「某片独有一批超时」，先查负载、基线与临时目录命名，不要先改
白名单——把超时登记成「只能靠超时」会把一次负载抖动固化成一条永久豁免。

**证据：** shard 4 日志 `Auto-set test timeout to 40s` 与 9 条 `TIMEOUT`；
同时段其余片 0 条；`scoring.rs::score` 的 51.5 秒与 52 秒上限来自同一次分片产物。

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

**同一根因在 smoke 里复发（2026-12-06）：** `just smoke` 的 `reports` 步骤沿用了
「重生成入库报告」的配方，硬编码 `--evidence-dir web/evidence`（冻结批次），
而同一次 smoke 的 `evidence` 步骤产物在本批 `out-smoke/evidence`。结果是 smoke 跑完
全绿、5 份报告看着都完整，拿本批证据跑 `verify-reports` 却是 **0/5**（1 份哈希不同、
4 份没写哈希段——那 4 个 id 在冻结批次里不存在）；拿 `web/evidence` 验也只有 1/5，
因为只有一条 id 恰好两批重合。修法：`reports` 配方把证据目录改成可选参数
（默认仍是 `web/evidence`，入库报告行为不变），`smoke` 显式传本批目录，并在末尾加
`verify-reports` 闭环。`smoke` 的 `out` 也参数化了——旧目录有 `done.txt` 时 audit
会拒绝续跑（防拿旧 items 算新结论），换目录即可重跑，不必删旧产物。

**防复发：** 一个配方同时服务「冻结批次」和「本批自洽」两种用途时，证据来源不能写死；
判断标准是「这个流程的产物要不要跟同一次跑的其他产物对账」。smoke 叫「端到端自检」
却不对账报告哈希，等于自检漏了一环——每个自称 end-to-end 的流程至少要有一条
「产物彼此对得上」的检查。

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

**外部佐证（native 依赖不止 CPU 指令集）：** Rustup maintainer 李根在 RustChinaConf 2026 演讲
（BV11TkBzgEoR）提到，Rustup 下载站长期使用 `libcurl + OpenSSL`，OpenSSL 上游更新曾导致线上 CI
崩溃，后迁移到纯 Rust 的 `rustls + reqwest`——维护节奏更快，也少了一类平台相关的隐式依赖。
这说明「native C 库依赖」的 CI 风险不只在 `-C target-cpu=native`，TLS 库同样常见；引入新的
native 依赖时按同一类风险审视。（本库 `target-cpu=native` / 下述 MSRV 两条都是本项目实测，
此处只作外部认知框架补充，不是本项目已复现的故障。）

**证据：** `.github/workflows/ci.yml` 顶部 `env` 注释；同一个坑 2026-10-29 在 `moonpub` 上
真崩过一次（rustc 直接死）。

### 「声明 MSRV」不等于「测过 MSRV」，「装了 MSRV」也不等于「用了 MSRV」

**现象：** README 写「Rust 1.85+」，README/CI 都这么用了很久，从没人验证。

**根因：** `rust-version` 只是给 Cargo 的一个提示（影响 MSRV-aware resolver），编译器不会拿它
做任何检查；CI 一直用 `stable`，永远测不到下限。

**修复：** 用真工具链实测：1.86 直接编不过（`icu_collections` / `icu_provider` 等 2.4.0 要求
rustc 1.88），1.88.0 通过。据此把 `rust-version` 定为 1.88，并加 `msrv` job 用 1.88.0 +
`--locked` 真跑一次。

**防复发：** 改依赖后 MSRV 可能被静默抬高——`msrv` job 会当场红。别用「删掉 job」来修它。
`--locked` 必须留着：否则老工具链会自己解析出另一套更旧的依赖，测的就不是我们发布的东西。

**证据：** `cargo +1.86.0 check --locked` 的报错清单；`.github/workflows/ci.yml` 的 `msrv` job。

**2026-12-08 追加：装了 MSRV 也不等于用了 MSRV。** 上面加的 `msrv` job 用
`dtolnay/rust-toolchain@master` 装 1.88.0 并 `rustup default 1.88.0`，命令却是裸的
`cargo check --locked`。实测（CI run 48,006,822,993 的 job 日志）rustup 自报：
`toolchain 'stable-...' is currently in use (overridden by '.../rust-toolchain.toml')`。
根因是 active toolchain 由多级 override 动态决定，仓库根 `rust-toolchain.toml`（`channel = "stable"`）
优先级高于 `rustup default`——名字叫「1.88 真编一次」的 job 一直在 stable 上编。本机复现同构：
设 `rustup default 1.88.0` 后，仓库根 `rustc --version` 仍是 stable，只有 `cd /tmp` 才是 1.88.0。
**修复：** 命令改成 `cargo +1.88.0 check --locked`（`+toolchain` 是 override 链最高优先级，
压过 `rust-toolchain.toml`），并在 job 上方留注释记录根因。**防复发：** 判断「job 真用了某版本」
不能只看装了什么，要看 `rustup show active-toolchain` / `rustc --version` 的实际解析结果；
知识来源见 RustChinaConf 2026 李根《揭秘 Rustup》讲的 active toolchain 五级 override。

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

**证据：** `crates/gates/src/docfacts.rs`（2026-12-12 起判定从 `scripts/check-doc-facts.sh` 迁进 Rust，三段逻辑与退出码契约不变）；首次运行抓出 7 处真实失真；`just check-doc-facts` 退出码 0。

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

### 门禁停在红上，上一行却写着 `ok`

`just check` 停在 `deny`，但那一行是：

```
[17/40]    70.9s / 预算  210s  ok     deny
总时长 105.4s / 预算 2015s；17/40 项；停在 deny，后续未跑
```

**根因**：那行 `ok` 回答的是「耗时是否超预算」，不是「这道门禁过没过」。两件事挤在
一个词里，读的人自然只看后面那个 `ok`。我当场把它读成「deny 过了，是别的东西红」，
去查了一遍网络才发现是 deny 自己没拉到 advisory 库。

**修法**：`verdict()` 先看退出码，失败一律 `fail`（耗时超不超预算另说），CI 摘要表里
同一列也跟着改；负向自测补两条断言——失败的门禁在行里必须是 `fail`、在摘要表里必须是
`| fail |`，且不许同时出现 `ok`。

**可迁移的判断**：**给机器看的状态和给人看的措辞要分开**。一行里同时出现「失败」和
`ok`，比没有这行更糟——它训练人去相信自己想看的那半句。凡是「慢/快」「大/小」
「超没超预算」这类**副判定**占用了主判定的位置，最后都会有人读反。

### 门禁红先排环境：磁盘满会伪装成「编译失败」

**现象：** 全量门禁停在 `proofs`，外层只说 `recipe 'proofs' failed on line 133`。
往前翻到日志第 2610 行才看见真话：
`error: failed to write bytecode to .../assay_core-*.rcgu.bc: No space left on device (os error 28)`。
一个磁盘问题，被 cargo 包装成「编译失败」，再被门禁包装成「证明门禁红」。

**根因：** 同一仓库开了 4 个 worktree，每个一份 `target/`
（主树 29G + 3.9G + 5.5G + 2.7G ≈ 41G），APFS 只剩 1.5G。cargo 写增量字节码时
返回 `os error 28`，和代码一个字符的关系都没有。

**修法：** `df -h` 一眼定性；把已经落地、结论已经用完的预演工作树
`cargo clean`（本例 642.5MiB），macOS 随后回收可清除空间到 13G，原命令立刻通过。
不需要改任何代码——**先确认「这份红是不是代码的红」**。

**防复发：** ① 门禁失败的输出先往下找第一条 `error:`，别只看最外层那一行 recipe 名；
② 见到 `os error 28` / `No space left` / `killed`，先查磁盘与内存，再怀疑代码；
③ 每个 worktree 都是一份独立的 `target/`，开工作树要算进磁盘预算，
预演类工作树用完就 `cargo clean`（分支留着，产物是再生品）。

**证据：** 同一份代码，`just check` 前两次停在 `proofs`（磁盘 1.5G），
clean 掉 642.5MiB 后第三次 `40/40 项；全部通过`（620 tests / 6400 行对照 / 500-500）。

### 多 AI 并行：任务图的「可开工」不含实时占用，先探活再领活

**现象：** 任务图显示 T001/T045/T098 都「可开工」，实际每一件都有人正在做：T045 的
`ci.yml`/`a11y.sh` 在 19:43 被改、T098 的 `eval.rs` 正被写、T001 的第二平台工作树
工作树与对应分支在 19:49:10 创建——与我建工作树同一秒。
照任务图直接领活必然撞车，而且两个 AI 已经各写了一份第二平台适配器（683 行 vs 870 行），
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

### `just fmt` 会重写整份 TOML：共享工作树里别人的编辑被静默吞掉

**现象：** `_typos.toml` 一天里坏过两次。第一次是尾部多出一整段重复的
`"vendor/",` 后跟 `]`，TOML 语法直接非法；第二次是一个刚提交好的收敛改动（删掉一条
`extend-words` 白名单）在提交后又被改回原样，缩进也从 2 空格变 4 空格。两次都不是
手改的。

**已确认根因：** `Justfile` 的 `fmt` recipe 是 `cargo fmt --all` + `taplo fmt`，而仓库
**没有 `.taplo.toml`**——`taplo fmt` 于是用默认配置整体重排：缩进改成 4 空格、键序
重排、数组元素重排。任何一个会话在共享工作树里跑一次 `just fmt`（或编辑器开着
taplo 语言服务、格式化 on save），就会把**整份** TOML 按它的格式重写，包括别人
刚写进去、还没提交的行。`cargo fmt` 只碰 Rust 文件，所以这个风险只落在 TOML 上，
更不容易被联想到。

**修法：** 本轮的做法是——所有 TOML 编辑一律在独立 worktree 里做，提交前用
`python3 -c "import tomllib; tomllib.load(open('_typos.toml','rb'))"` 验证语法，
用 `git diff <file>` 逐行核对内容而不是只看「文件有改动」。发现被撞坏就
`git checkout -- <file>` 回到 HEAD 重做，不要在有伪改动的文件上继续叠补丁——
`SearchReplace` 会因 `original_text` 匹配不上而失败，那个失败本身就是撞车的信号。

**防复发：** 要根治得给 `taplo` 一份 `.taplo.toml` 固定 `indent_string = "  "` 与
`reorder_keys = false`，让「格式化」只做幂等的最小调整；或者把 `taplo fmt` 从
`just fmt` 里拆出去，改成只在提交前对**本次改动的** TOML 跑。判断标准：一个格式化
命令如果会改动它没被要求改的文件，它就不该出现在多会话共享的 `just` recipe 里。

**证据（2026-12-06）：** ① `Justfile:15-17` 的 `fmt` recipe 与仓库根无 `.taplo.toml`；
② 一次 `git diff _typos.toml` 显示缩进 `2 → 4` 空格、数组元素重排、已删除的白名单
行重新出现；③ 同一文件在另一轮里出现重复的 `"vendor/",` + `]` 尾块导致 TOML 非法；
④ 该文件在主干上的正确版本是 `extend-words = { flate = "flate", fpr = "fpr" }`（2 空格），
经 `git show origin/main:_typos.toml` 逐字复核。

### 「搬文件」比想象中贵：任务图的 files 管不住写死的路径

**现象：** W003 把 `board.rs` / `dashboard.rs` / `detail.rs` 搬进 `views/`，三份文件
`git diff -M` 相似度 100%，`cargo test` 也过了——但两处隔着模块的引用当场红：
`verify.rs` 里一句 `include_str!("detail.rs")` 编译失败，`check-evidence-marker.sh`
报「源文件不存在」。前者靠编译器拦下，后者如果没跑 `just check` 会一路绿到提交，
证据字节序的四端一致性门禁就静默失效了。

**根因：** 任务图的 `files` 记的是「本任务会改哪些文件」，不是「哪些文件提到了我」。
路径以字符串形式出现在别的文件里时（`include_str!`、检查脚本的表项、文档链接），
依赖方向是反向的：被搬的文件改了位置，踩雷的是拿着旧路径的那些文件——
它们不在任务清单里，也不在编译器能看到的依赖图里。

**修法：** 搬文件之前先 grep 旧路径的「不带扩展名的模块名」，范围不止源码：
`verify.rs`、`scripts/*.sh`、`scripts/*.py` 都要查。搬完立刻跑整条 `just check`，
而不是只跑 `cargo test`——字符串路径的断裂只有跑过那道门禁才会出声。

**防复发：** 任务图里凡「移动 / 重命名」的条目，`files` 必须把引用方一起列上；
`check-evidence-marker.sh` 这类「四端一致」门禁天然容易掉队，它的自测
（假文件 + 篡改夹具）也要跟着改路径，否则自测会假装还覆盖着。

**证据：** W003 实测：`cargo test -p assay-web` 107 项全绿，`verify.rs` 的
`include_str!` 是唯一被编译器抓住的；`check-evidence-marker.sh` 由 `just check`
第 5 项拦下（它自带的四种破坏自测因此也没能跑）。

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

**现象：** 两个 AI 各写了一份第二平台适配器：A 版 683 行（把新源接进了契约测试）；
B 版 870 行（没接）。B 版单测还更多（16 vs 14），有 stub HTTP 服务器测重试、
形状错误、分页参数，看着更扎实。但 A 版把新源接进了 `tests/source_contract.rs`
（4→5 个源），B 版**根本没接进去**（grep 不到新源名，仍是 4 个源）。

**根因：** B 版的 `detail_request` / `preview_request` 走的是 trait 默认 `None`，而
`api.rs` 明文规定这两个方法只为测试桩默认，生产适配器必须实现，`source_contract.rs`
逐源检查、缺一个就红。B 版没进名单，那套检查（证据出处、字节同源、坏字节报错等十条）
**一次都没跑到它头上**——代码看着完整，实际逃逸了项目最关键的适配器门禁。
单测数量和门禁覆盖是两回事：前者测自己想测的，后者测项目要求所有源必须满足的。

**修法：** 合并时以 A 版为底（契约已接），把 B 版的 stub 服务器测试和 `with_base()`
注入迁过去，别丢。两版还有环境变量名分叉（同一个 key 两种拼写）、
"有 key 后要不要逐条体检"给出相反行为——这类口径要回决策条目定，不能由两个 worker 各写各的。

**防复发：** 新增任何适配器/数据源，先问「它进 `source_contract.rs` 的 `sources()` 了吗」，
没进就是没接门禁。review 适配器 PR 时第一条看名单，不要先数单测——
单测多恰恰会掩盖门禁没覆盖这件事。

**可执行复核：** `git show <分支>:crates/core/tests/source_contract.rs | grep -i sz`；
`api.rs` 的 trait 注释；`docs/audit/SHENZHEN_FORK_ANALYSIS.md`（PR #166，含逐项对比与数字来源）。

**证据：** A 版 `sources()` 实测 5 源（fixture/news/zj/hzdata/sz）、B 版 4 源；
两版实现分别 683 / 870 行、`#[test]` 14 / 16 个（两份实现后按 D105 移除）。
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

### 用 `--jq` 取值判断「存在与否」，错误对象会被当成存在

**现象：** 查远端是否已有同名分支，写的是
`gh api /repos/.../branches/$b --jq '.name'`，拿到输出就判「已存在」；
结果 4 条分支全被判成"远端已存在"，差点放弃推送或改成覆盖式的危险操作。

**根因：** 分支不存在时 API 返回的是 404 错误对象 `{"message":"Branch not found","status":404}`，
它不是分支对象，但 `--jq '.name'` 对任何对象求值都会成功（缺字段返回 `null`，
非空字符串），于是 `[ -n "$r" ]` 恒真。**命令退出码被 `2>/dev/null` 和管道吞掉，
jq 的 `null` 输出又看起来像"有结果"**——工具"没报错"不等于"查到了你要的东西"。

**修法：** 判断存在性不要只取一个字段，要校验返回值的**形状**：
用 `/git/ref/heads/<分支>` 取 `.object.sha`，再用 `[[ "$sha" =~ ^[0-9a-f]{40}$ ]]`
确认是 40 位十六进制；或者直接看 `gh` 的退出码（404 会非 0，别把它重定向掉）。
凡是「有则返回值、无则报错」的查询，都要显式处理报错分支，不能假设输出即结果。

**防复发：** 写脚本判断远端/API 资源存在性时，先拿一个**确定不存在**的名字试一次，
看脚本会不会误判成存在。这是这类 bug 最快的自检——比读 API 文档还快。
同样适用于 `grep` 计数：本轮另一处把 `grep -c 'case()'` 当成契约源数，数出
"7 源 vs 5 源"，实际是 5 vs 4。**取数和判空都要回到数据源定点核对。**

**证据：** 同一批 4 条分支，用 `/branches/$b --jq '.name'` 全判"已存在"，
改用 `/git/ref/heads/$b` + 40 位 hex 校验后全判"不存在"，随后 `git push` 返回
`[new branch]` × 4，证实第二次判断正确。

### 门禁长期「全绿」可能是它根本没执行到——把本地门禁搬进 CI 会撕开这个口子

**现象：** PR #163（149 文件）卡了一天，CI 三项红：rust 的 fmt、mutants 的
「aigc.rs 既不在 examine_globs 也不在 EXCLUDED」、wasm 的 verify-ui「榜单首屏等不到
目标元素」。逐项量化后全是真问题：fmt 是 5 处未格式化；aigc.rs 的 `verify` 判的是
「文字有没有被改过」，属高代价判定逻辑却没登记进变异门禁；verify-ui 的选择器
`.board a.row` 从 #118 起就写错——实际 DOM 是 `<div class="row">` 套 `<a class="rowlink">`，
页面好好渲染 25 行，选择器永远匹配 0 个。首屏一失败就 `done(); return`，
**后面 45 条真实入口断言（搜索/筛选/翻页/进详情/返回保留页码）一条都没跑到**。

**根因：** verify-ui 原本只是「交付前本地门禁」，不在 CI 里，脚本写错也没人发现。
把它搬进 CI 才暴露。风险螺旋的第一步不是修，是**量化根因**：区分环境噪声和真缺陷——
本地 `cargo fmt --check` 和 `bash scripts/verify-ui.sh` 都复现了 CI 的红，
证明不是 GitHub runner 的问题。

**修法：** 按风险优先级逐项修，一项一个提交：`97a9ea3` 补 rustfmt；
`24eb811` 把 aigc.rs 纳入 `examine_globs`（判反就是把篡改说成原文，必须受门禁约束）；
`85cea44` 选择器改 `.board div.row`、点行改点 `a.rowlink`（href 挂在内层 `a` 上，
点外层 div 不导航）。修完 verify-ui 从 `FAIL(1)` 变 `RESULT=PASS`，45 条全绿，
负向自测仍绿（假站点被判红）——证明门禁既不再空转、也不是橡皮图章。

**防复发：** ① 把长期没进 CI 的门禁搬进 CI 时，预期它会红——这是**发现存量缺陷**的机会，
不是要迁就它把它关掉；② 任何「等不到元素就 return」的脚本，等于后面所有断言都没跑，
写这类提前返回时要让日志明确说「后续 N 条未执行」；③ 选择器必须与渲染源码同源，
DOM 结构重构后要回头找所有依赖类的脚本；④ 一个失败先复现再判断归属，
不要在 CI 上红了就改 CI。

**证据：** PR #163 CI run `47516255512` 的三项失败日志；本地复现 `FMT_RC=1` /
`verify-ui RC=1`（修复后 `RC=0`、45 条 OK）；`check-mutants.py --report` 的
「取样范围」提示消失。修复分支 `fix/ci-unblock`，三个小提交各自只解决一项。

### 两个 AI 修同一个 bug：不要二选一，要取两份的并集

**现象：** 我在隔离 worktree 修完 #163 的 verify-ui 红，复核时发现另一路 AI 正在主工作区
做几乎相同的修复（三个文件高度重叠，均未提交）。第一反应是「谁先提交谁赢」——
但那要么制造两份冲突修复，要么丢掉对方做得更好的部分。

**根因：** 并行开发的重复劳动一旦发生，人的本能是抢先落地或让对方撤手。
可两份独立写出的修复，往往是**从不同角度补同一个洞**：我的选择器更严格
（`div.row` + `clickRow()` helper），对方却多了一条 DOM 结构自检断言，
还标对了来源（T049 / `shell.rs::row_view`）。二选一必然有损失。

**修法：** 先客观列两份 diff，按「骨架 / 独有增量」分类，而不是按「谁写的」分类。
保留结构更干净的一份作骨架，逐项吸收对方的独有增量——本例把对方的来源标注
（`b801edc`）和结构自检断言（`1a5d532`）并进来，各自单独提交。
合并后**必须重跑全流程**：新增断言实测命中 `DIV / link=true`，47 条 OK、`RESULT=PASS`，
负向自测仍判红。不能假设「两份各自绿，合起来就绿」。

**防复发：** ① 重复劳动发生后先 diff 再决策，别凭「谁先看到」判断归属；
② 默认「合并」优于「二选一」，对方的断言常补的是你的盲区；
③ 用 worktree 隔离时，主工作区的未提交改动是别人的，只能读、不能碰；
④ 合并的事实要在 PR 里主动声明——藏着不报，下一个 AI 还会再修第三遍。

**证据：** PR #172，合并提交 `b801edc` / `1a5d532`；正向 verify-ui 47 条 OK /
`RESULT=PASS`，负向 `--selftest` 判红。主工作区 HEAD 全程未动。

### 写下「回头找所有副本」不等于真的找了：同一根因的脚本要全仓 grep 才算修完

**现象：** 上一条经验里我明明写了防复发第③条「DOM 结构重构后要回头找所有依赖类的脚本」，
转头就自己违反：只修了 `verify-ui.sh`，漏了 `ui-shots.sh` 视图表里同样三处
`.board a.row`。结果 PR #172 的 wasm job 里，前 11 步（含我修的「真实入口走查」）全绿，
第 12 步「390px 窄屏不溢出」才红——list / dept / proofs 三个视图报
「标记元素 `.board a.row` 等不到（页面没渲染出来）」。页面渲染得好好的，
错误文案却把人往「页面坏了」的方向带，和 verify-ui 的假象一模一样。

**根因：** 同一个根因往往在多个脚本里复制了同一段假设。本地只跑了与改动直接相关的
`verify-ui.sh`，没跑同属 wasm job 的 `ui-shots.sh`——**「我改的那道门禁绿了」
被我当成「整条 job 绿了」**。我的验证覆盖面和 CI 的验证覆盖面不一致，
这个差额正是漏网的副本。

**修法：** ① 修完一个共享假设（选择器、路径、字段名、口径），立刻全仓 grep 同一字面量，
本例 `grep -rn '\.board a\.row'` 找出全部三处，一处不剩；② 验证要对齐 CI job 的**步骤清单**，
不是只跑自己改的那一条——从 job API 读步骤状态，绿到哪一步、红在哪一步一目了然；
③ 修 `ui-shots.sh` 时确认这里只拿元素做「渲染完成标记」、不点击，所以只需改选择器，
不必照搬 verify-ui 的 `rowlink` 点击逻辑——**副本要同步的是假设，不是实现**。

**防复发：** 防复发条款本身也要能被验证。写「回头找所有副本」时，附上可执行的命令
（`grep -rn <旧字面量>`），否则下次仍会凭记忆以为自己找过了。CI 红要先定位到**具体步骤**
再动手——本例若跳到「修 verify-ui」上重复改一遍，只会白费力气，真正红的是另一道门禁。

**证据：** PR #172 run `47527083148` 的 wasm job 步骤明细（step 10 走查 success /
step 12 窄屏 failure）；日志三处 `ERROR=标记元素 .board a.row 等不到`；
修复提交 `dd59667`（`.board div.row`，三视图）。本机磁盘一度仅剩 2Gi，
`ui-shots.sh` 正向验证被系统 SIGTERM，改由 CI 复核——验证失败也要如实记录原因。

### 判 CI 状态以 job API 为准，`statusCheckRollup` 会抖动

**现象：** 同一个 PR、同一个 head、同一个 run，隔几分钟查 `gh pr view --json
statusCheckRollup`，wasm 一项从 SUCCESS 变成 FAILURE；PR head OID 也曾显示旧 SHA。
若据此下结论，会错误地告诉别人「这项绿了」——实测 job API 显示它一直是真红。

**根因：** rollup 是 GitHub 的**聚合视图**，有短时缓存与并发更新延迟；
job API（`/actions/runs/<id>/jobs`、`/actions/jobs/<id>`）才是各 job 与步骤的真实结论。
本例 #178 的 wasm 在 rollup 里几度 SUCCESS，job API 里 step 10 始终 failure
（`FAIL 榜单首屏 | 等不到目标元素`）。head SHA 同理——`gh pr view` 可能给旧值，
API 直查 `/git/ref/heads/<b>` 或 `/pulls/<n>` 才准。

**防复发：** 凡是要「下结论 / 贴证据 / 评论告知别人」的 CI 判断，一律查两层 API——
先 `/actions/runs/<id>/jobs` 拿各 job 的 `conclusion`，再对失败的 job
查 `/actions/jobs/<id>` 的 steps 定位具体失败步骤，必要时下载 job 日志取真实 error 行。
`gh pr view --json statusCheckRollup` 只用于快速浏览，**不用于举证**。
跑门禁前也要先 `git status -sb` 确认当前 HEAD 与分支——本日曾忘了 worktree 停在
不含修复的分支，把「跑错分支的报错」误当成修复失败。

**证据：** PR #178 run `47533526726`、head `d0d4a02` 全程未变，rollup 里 wasm
时绿时红，job `145715807375` 的 step 10 恒为 failure；更正评论 `7440354984`。

### 「这次改了什么」的基线，可能根本不是你以为的那个

**现象：** 把 `refactor/raw-table` 当主干用，每次往它推一个 squash 合并，CI 都判成
「有 110 个非文档改动」，`mutants` 照跑 75 分钟。而那次合并其实只动了 3 个文档。
`changes` job 打印的基线是 `HEAD^1 (ce86eb4)`——`ce86eb4` 是 **`main` 的尖端**，
不是这条分支的上一个提交。

**根因：** 这条分支上有一个指向 `main` 的开着的 PR（#163）。于是每次推送到
`refactor/raw-table`，触发的都不是 `push` 事件，而是 **PR #163 的 `pull_request` 事件**
（`head=refactor/raw-table`、`base=main`）。它检出的 merge ref 的第一个父提交就是 `main`，
所以 `HEAD^1..HEAD` 等于「这条分支相对 `main` 的全部差异」（166 个文件），
而不是「这次合并改了什么」（3 个文件）。`pull_request.base.sha` 同理也是 `main`。

**修法：** 判「这次改了什么」只有三种基线，各自成立的条件要写清：
① `push` 事件的 `event.before`（一次推多个提交时它才是全量，且要校验它是 HEAD 的祖先）；
② 合并提交的第一个父提交（squash / merge 合并都成立）；
③ 上面两条都拿不到时 → **按「要跑」处理**，判不出来不等于放行。
基线 SHA 必须打进日志——这次就是靠 `基线：HEAD^1 (ce86eb4)` 这一行才定位到根因的。

**防复发：** ① 依赖 diff 做「跳过 / 必跑」的门禁，口径失真时的默认行为必须是**跑**；
② 把一条长期分支当主干前，先看它有没有指向**别的 base** 的 open PR——有，就说明它的事件
不是 `push`，`before` 永远不会出现；③ 日志里只写「跳过/照跑」不写基线，等于让下一个
人从头复盘事件载荷。

**证据：** run `47551270293` 的 `changes` 日志 `基线：HEAD^1 (ce86eb4)；改动 166 个文件`；
同一时刻 `gh api .../commits/<head>` 显示该合并提交的真实父提交是 `d7df820`；
`gh pr view 163` 显示 `refactor/raw-table -> main` 为 OPEN。修复前该场景被判 RUN，
纯文档 PR（#186）修复后判 SKIP、整轮 4 分钟内绿。

**2026-12-06 补记（D99）：上面的基线只对「一次推一个提交」成立。** 修法 ②取的是
`target^1`，即 PR 头提交的父提交。一次推多个提交时（本机攒了 4 个再推），只有
最后那个被算进 diff：`d536a42..c214f5f` 这一推里有「补 drift 的变异断言」和
「check-claims 排版」两个代码提交，末条 `c214f5f` 只改 `PROGRESS.md`，于是 `changes`
判 `mutants=false`，那两个代码提交在同一推里一起被跳过。而变异门禁跑的是整棵树，
被跳过的那一轮本来会覆盖它们——「省机」变成了「漏判」。

改判整个 PR 的差异（`github.event.pull_request.base.sha`），纯文档 PR 照旧跳过；
push 到 `main` 仍用 `event.before`（本仓库的 `on.push` 只监听 `main`，所以
feature 分支上的推送根本不会产生 `push` 事件）。

还有一句比基线更要紧：**skipped 不等于通过，但 GitHub 把 skipped 的必需检查算作通过**。
状态栏只有一个灰对勾，照常能让分支保护放行；「跳过不等于通过」只写在 job 日志与
step summary 里，而没人会去点开一个灰色的对勾读它。所以这类门禁的判定结果必须是
「真的跑了」，不能是「没东西可跑」。

### 门禁验的对象不在仓库里，它就只在你那台机器上存在

**现象：** `just check` 停在 `[37/40] 0.2s / 预算 10s fail check-claims`，报 15 处
`来源文件不存在`，全是 `out-full/…`、`out-hzdata-20261204/…`。CI 那边全绿——因为
**CI 根本不跑 `just check`**（只有 rust / msrv / coverage / mutants / wasm / lean /
docs 等独立 job），所以「本机要能跑通」这句话从来没有第二个人验证过。

**根因：** `docs/SUBMISSION.md` 的 15 个数字用 `<!--claim: out-full/summary.json#…-->`
交代来源，而 `out-*/` 是 `.gitignore` 的跑批目录。作者的判断是「本机有产物就算验过」，
但入库的只有**引用**，没有被引用的对象。更糟的是报法：「15 处不一致」把「产物不在」
说成了「数字不对」——读者会去改文档，而不是去生成产物。

还有一层：主干上留着两个指向仓库外的软链（`out-full -> ../../out-full`），是 rehearsal
合并时 `git add -A` 带进来的本机便利做法。它把「目录不存在」变成「悬空软链」，报错
更像数据问题；而 `.gitignore` 里的 `out-*/` 带尾斜杠只认目录，软链永远以未跟踪状态
挂着，下一次 `git add -A` 又能把它带回主干。

**修法（7a36295）：** ① 引用只能落在入库产物（`web/data.json`、`web/TopProofs.lean`、
`web/evidence/`、`docs/ARTIFACT_FACTS.json`），确实一次性的写 `claim-manual:` 并写明
出处；② 「缺产物」单独报、退出码 2，不与「数字不一致」共用同一个计数；③ `.gitignore`
用 `out-*` 而不是 `out-*/`；④ 清掉那两个软链。**4,970 条定理改成直接数
`web/TopProofs.lean` 里的 `theorem` 行**——数真身比读 `proofs.json` 的汇总数更硬，
顺手把「汇总数写错了也没人知道」这个洞堵上。

**可迁移的判断：** 问一句「**这条门禁在别人刚 clone 的目录里跑，会红吗**」。会红而你没红，
说明你验的不是仓库，是你的工作目录。第二个判断：一条报错如果能同时解释成「数据坏了」
和「环境缺东西」，它一定会被读成前者——因为前者更像「值得修的问题」。所以这两种失败
必须用不同的措辞、不同的退出码，哪怕结论都是「不许过」。

**证据：** 修复前把 `git archive HEAD` 解到空目录跑 `check-claims` → 15 处
`来源文件不存在`、rc=1；修复后同一棵树 → 20 条机核全对、0 处缺产物、rc=0。
`check-doc-facts` 在没有 `dist/` 的树上按记录对账，并明说「未对账记录 ↔ 真包」，
不假装两段都验了。

### `just check` 在拿不到网的机器上会永久停住：不报错，也不超时

**现象：** 在无代理环境跑 `cargo deny check`，75 秒**一个字节输出都没有**，被我自己的
`alarm 75` 掐掉（rc=142）；同一条命令带 `HTTPS_PROXY=http://127.0.0.1:7890` 是 3.3 秒
`rc=0`（`advisories ok, bans ok, licenses ok, sources ok`）。满速全绿那一轮里它是
`[17/40] 3.3s / 预算 210s ok deny`。

**根因：** `cargo deny` 启动第一件事是读 RustSec 的 advisory 数据库，走 crates.io / GitHub。
本机只有 HTTP 代理能出网，直连是**黑洞**（包被丢，不回 RST），于是 TCP 一直等；这段时间它
什么都不打印。而门禁的形状让这件事更难认：`crates/gates/src/gatetiming.rs`（原先是
`scripts/gate-timing.py`，见 D154）的预算只**警告**不杀进程
（「慢不等于错」是故意的设计），所以没有任何超时能把挂起打断——`just check` 就停在那里，
屏幕上最后一行还是上一道门禁的 `ok`。

**修法：** 本机跑 `just check` / `just deny` 时带上 `HTTPS_PROXY`。CI 不需要（runner 直连出网）。
判据先看三件事：停在 `deny`、CPU 空闲、连续多少秒无输出——三条都成立就怀疑网络，
不要先去翻 `deny.toml`。

**可迁移的判断：** 「没输出地停住」和「正在算」在终端上是同一幅画面。**有预算计时而没有
强制超时，等于没有预算**：读者分不清「这道慢」和「这道死了」。凡是要先联网的外部门禁
（`cargo-deny` / `trunk` / `typos` 拉词表）都可能这样，因为它们的第一个动作不是读仓库。

**证据：** 上面两条耗时是在同一台机器、同一个 `Cargo.lock`、相邻两分钟里测的；
唯一变量是 `HTTPS_PROXY` 有没有设。

### 脚本的可执行位不在 blob 内容里：用 trees API 建树会静默丢 `100755`

**现象：** 把八片变异测试的 CI 改动用 git trees API 拼成提交后，四个分片 job 全部
`Permission denied`，退出码 126，秒退——日志里没有编译错误，只有“跑不起来”。

**根因：** git 的 mode（`100644` / `100755`）与文件内容分开存。用 API 建树时没给 `.sh` 指定
mode，一律按 `100644` 建，于是 `check-mutants.sh` 落库后失去可执行位。**内容逐字相同，`git diff`
也看不出差别**，因为差异不在内容里。

**修复：** 凡是经 API 建的树，对 `*.sh` 显式 `mode: "100755"`；建完用 `git ls-tree` 核对
权限位，而不是只核对文件名。

**防复发：** 提交后跑一句 `git ls-tree -r HEAD -- '*.sh' | grep -v 100755`，非空就说明有脚本
丢了执行位。这条不依赖人记得，依赖命令。

**证据：** 2026-12-06 分片 job 以 126 全红；补 mode 重建提交后同一批 job 全部 success。

### 仓库的默认分支，不一定是团队的主干

**现象：** 团队五天的交付都在 `refactor/raw-table` 上，但外部访问者打开仓库看到的是 `main`：
四个赛事模块（`admission` / `redact` / `provenance` / `hzdata_source`）在 `main` 上**零命中**，
文档也少一大截。评审只会读到赛前的底座。

**根因：** “合进自己的主干”与“别人能看到”是两件事。默认分支由仓库设置决定，不由提交量决定；
`refactor/raw-table` 领先 `main` 203 个提交，而把它合进 `main` 的 PR 一直开着没合。

**修复：** 对外前一天核对两件事：`gh api repos/<owner>/<repo> --jq .default_branch`，
以及 `git rev-list --count origin/main..origin/<trunk>`。三条路选一：合主干进默认分支、
把默认分支改成主干、或在 README 顶部钉死“请看哪条分支”。

**防复发：** 把“默认分支 == 主干”写进发布清单；只要它不成立，任何对外链接都要显式带分支。

**证据：** 2026-12-06 用 `gh api` 与 `git ls-tree` 实测：默认分支 `main`，落后 203 个提交，
四个模块零命中，`docs/` 只有 29 份而主干 48 份以上。

### 工作树放哪，由每道门禁的排除清单决定

**现象：** 为并行开发把 git worktree 建在仓库的 `target/` 下，在那个树里跑不变量门禁，
它报“检查了 0 个文件”而不是报错——一个在空集合上的“全部通过”。

**根因：** `check-invariants` 的 `count_literal` 遍历 `<root>/crates/**/*.rs`，并跳过**路径分段**
里含 `target` 的文件。工作树建在 `target/` 下时，`crates/` 的绝对路径每一段都带着 `target`，
于是所有文件被跳过。别的门禁排除清单不同：`check-links` 跳过 `target`、`vendor` 与 `out-` 前缀，
所以放 `vendor/` 不污染链接门禁。**同一个位置，对一道门禁是真空，对另一道是噪声。**

**修复：** 先读每道门禁的排除列表，再选工作树位置；当前仓库的安全位置是 `vendor/wt-*`。
判断方法很直接：在树里跑一次门禁，看它报的**文件数**，数不对就是被跳过了。

**防复发：** 任何“0 个文件 / 0 条命中”的结果都要当成可疑，先确认扫描范围，再当成通过。

**证据：** `scripts/check-invariants.sh` 第 87 行 `if "target" in p.parts`；
`crates/gates/src/links.rs` 的排除表（`EXCLUDE_DIR_NAMES` / `EXCLUDE_DIR_PREFIXES`）含 `target`、`vendor` 与 `out-` 前缀。

### 结论能复现，输入不能复现：只把产物入库，等于只保住了一半

**现象：** 审计包能逐份重算哈希、能重算出 `summary.json`，但生成它的那份外部字段清单
（赛事目录导出的 CSV）已不存在；于是「28/30 字段对不上」这条最有力的结论，
后来的人**没法用仓库里的东西重跑一遍**。

**根因：** 把外部输入当成了「一次性的中间物」，只把结果入库。而哈希只钉住**已有产物**，
它不能把输入变回来。`field_baseline.json` 里记了 `sourceCsv` 的绝对路径，但路径不等于文件——
记下路径反而让人以为输入有归档。

**修复：** 已把这件事写进 `docs/archive/DELIVERY_2026-12-04.md`：明说仓库里是结果不是输入，
并写清重跑必须先重新导出字段清单；不挂基准时三条 schema 规则恒 0 命中，那不是「没问题」。

**防复发：** 每交一份结论，问一句「**别人只有仓库，能不能重跑出这个数**」。
答案是否，就必须把输入与产物一起归档（进包或进 `fixtures/`），而不是只记一个路径。
数据源在聊天软件临时目录、下载目录这类会被清理的地方时，先拷进仓库再跑。

**证据：** 2026-12-06 实测：`sourceCsv` 指向的微信临时目录文件已不存在；
赛事目录记录只有 16 个元数据键、无字段清单；详情接口无 `columnList`；`rawJsonFile` 路径直接 404。

### 多个会话共用一个工作树时，分支会在你提交前被切走

**现象：** 在同一目录里跑门禁 → `git add` → `git commit`，打算提交的是自己的一份文档改动，
`git log` 却发现 HEAD 已经不在原来的分支上，提交落在另一个会话的分支里；那个分支有远端、
正准备推。更早一次，提交预览里多出了一个自己没碰过的文件——因为那里的工作区本来就不止一个人。

**根因：** 多个 AI 共用一个工作树时，`git switch` 是**进程级共享状态**。没有人「故意」切分支：
另一个会话为了做自己的活切了一下，你的下一条 `git commit` 就跟着走了。文件系统上看不出异常——
文件都在、编译能过，只有分支指针换了。

**修复与防复发：** ① 把 `git branch --show-current` 与 `git status --short` 当成提交前检查的一部分；
看到不认识的未跟踪文件就先停下。② 发现落错分支且该分支还没推时，先 `git branch <保存名> <sha>`
钉住提交，再在确认**没有已跟踪改动**的前提下 `reset --hard <远端 sha>` 把对方分支还原——
`reset --hard` 不动未跟踪文件，所以不会吃掉对方正在写的新文件。③ 需要换分支的改动，
用 `git worktree add` 开独立目录，不要在人人都用的树里 switch。

**证据：** 2026-12-06 实测：一次 `git commit` 落到了 `docs/readme-mismatch-breakdown`（远端分支已存在、
我的提交尚未推送），按上述两步还原后对方分支回到原 tip，我的提交保存在独立分支上，
对方两个未跟踪文件完好。

### 测试调的是固有方法，生产走的是 trait：那一层薄薄的转发就成了盲区

**现象：** 真实 CI 上变异判定红：887 个变异体里 55 个错过 + 10 个超时，其中 **26 个集中在
一个已移除的第二平台适配器**（该源后按 D105 删除）——而这个文件**有**本机 stub 的
`stub()` 起一个只回固定响应的 TcpListener），断言过表单字段、翻页顺序、重试次数。

**根因：** 那些用例全部调**固有方法**（`src.catalog_all(1)`），而生产用的是
`impl CatalogSource for <你的适配器>` 里的那层转发。`platform` / `api_label` / `catalog_page` /
`catalog_all` / `detail_raw` / `preview_raw` 各自只写一行转发——把其中
任意一行换成 `Ok(vec![])`、`"xyzzy"` 或 `Ok(Default::default())`，测试集全绿，产品把
「这一批」标成别的平台、把样例字节换成空数组、把目录换成一条默认记录。
**「有测试」和「测的是线上那条路」是两件事**，编译器不会告诉你哪个函数被调过。

**修法（本轮）：** 用例从 trait 进——`CatalogSource::catalog_page(&src, 1)`、`meta`、`detail_raw`、
`preview_raw`——断言的仍是同一个本机 stub：总数/页数/条数、返回的字节与 URL 里的
`rows=1` / `rows=5`、没 key 时 `meta` 在发请求之前就停下、有 key 时表头取自样例第一行。
顺手把藏在 `thread::sleep` 实参里的退避抽成 `retry_delay(attempt)`（300/600/900），
`*` 写成 `/` 时重试会变得更急，现在当场红。

**可迁移的判断：** 被测函数如果只是「转发一层」，先问「线上调的是哪一层」。用
`grep` 数一下测试里出现的是 `Type::method` 还是 `Trait::method(&x, …)`；两者只差一个
`impl` 块，但只有后者是产品路径。

**证据：** 同一台机器、同一条命令（单文件取样配置）：改前 26 条未登记存活；改后
97 个变异体 / 94 caught / 3 unviable / **0 missed**。

### 短于 64 字节的响应被当成空串：`get(..64)` 越界返回 `None`

**现象：** 补「`<?xml` 也要认成 HTML/XML」的用例时，`<?xml version="1.0"?><root/>` 报
`数据响应不是合法 JSON`——嗅探根本没生效。而同一套逻辑里 66 字节的
`<!DOCTYPE html>…` 一直是对的。

**根因：** `head.trim_start().get(..64).unwrap_or("")`。`get` 拿到的是**越界区间**，
返回 `None` → `unwrap_or("")` → 嗅探值是空串 → 三个 `starts_with` 全不成立。
于是**越长越灵、越短越盲**：`<html>403 Forbidden</html>`（27 字节）正好是「resId 的斜杠
没换下划线」时平台给的那种短错误页，它掉进了 JSON 解析失败的报错里，排查方向整个跑偏。

**修法：** `let sniff = trimmed.get(..64).unwrap_or(trimmed).to_ascii_lowercase();`
越界就整段用，不再退化成空串。用例从 1 条扩到 3 条（22 / 27 / 33 字节）。
（这条经验写于某个已按 D105 移除的适配器；`get(..N).unwrap_or("")` 的坑与具体平台无关。）

**可迁移的判断：** `slice.get(..N).unwrap_or("")` 在输入比 N 短时**不是零代价**：它把
「短输入」变成「空输入」。任何 `get(..N)` 后接 `unwrap_or` 的地方都要问一句「短的那一侧
会怎样」，尤其是嗅探 / 前缀判断这类「样本越长越容易命中」的代码。

### 警告里的条数只打印到 stdout：改坏了也没人知道

**现象：** 同一轮变异判定在 `export.rs::keep_only_this_batch` 上活了 5 个：`-`→`+`、
`>`→`<` / `==` / `>=`、以及删掉一个 `!`。这函数明明有端到端用例（浙江的历史点不许嵌进
别家批次的 `data.json`）。

**根因：** 取舍结果只有一半进了返回值（`Vec<Point>`），另一半——「排除了几条」——只活在
`ui::progress` 打到终端的那句话里。测试能断言「嵌不嵌」，断言不了「说了几条」「该不该说」。
而 `ui.rs` 自己的注释写着「结论一律走返回值，别让人去 grep 终端」，这条规矩在函数内部
被绕过了。

**修法：** 返回 `BatchHistory { kept, notice: Option<String> }`：文案在函数里生成、在调用处
打印。条数、是否警告、文案里的数字都变成可断言的输出。

**可迁移的判断：** 一个警告如果带着**数量**，那个数量就是结论；只打印出来的结论等于没写。

### `100vw` 通栏出血：macOS 全绿，Linux/Windows 多出一条横向滚动条

**现象：** 视觉重做把首屏深色区与顶栏背景做成通栏，用
`::before { left: 50%; width: 100vw; transform: translateX(-50%) }` 铺满视口。本地
`just ui-shots` 七视图 `OVERFLOW=0`、390/1440 截图逐张看过都正常；推到 PR 后 CI 的
wasm job 在「390px 窄屏不溢出」这一步红，七个视图**全部**如此：
`SW=383 IW=390 CW=375` —— 把 375 宽的可见区量成了 383 宽的文档。真实 Windows/Linux
用户会看见一条横向滚动条，页面能左右拖 8px。

**根因：** `100vw` 算的是「可见宽度 + 经典滚动条宽度」。Linux/Windows 的经典滚动条占
15px 布局宽度，所以 `clientWidth = 375` 而 `100vw = 390`；居中铺 100vw 的装饰层左右
各多出 7.5px，左侧溢出不产生滚动，右侧那 7.5px 就是那条滚动条。macOS 用覆盖式滚动条，
`clientWidth == 100vw == 390`，同一个 bug 在本地**量不出来**——门禁两侧量的不是同一把尺子。

**修法：** 不让出血产生「可滚动溢出」，只让它产生「墨迹溢出」。首屏是纯色带，改
`box-shadow: 0 0 0 100vmax var(--band)` + `clip-path: inset(0 -100vmax)`：阴影扩散属于
墨迹溢出、不参与 scrollWidth，`clip-path` 再把这份墨迹在上下方向裁回元素自身高度。
顶栏要 `backdrop-filter`，阴影复制不了背景采样，于是分两段：`≤820px` 用负 `--gutter`
出血（`.wrap` 的左右留白就是元素到屏幕边缘的全部距离，真实盒子、正好贴边）；
`≥821px` 改用 `position: fixed; left: 0; right: 0`——fixed 的包含块是视口，`left/right: 0`
就是**可见宽度**（不含滚动条），而顶栏本身吸在 `top: 0` 一动不动，两层重合看不出来。
门禁侧同步：`scripts/ui-shots.sh` 加 `--disable-features=OverlayScrollbar`，本地强制
经典滚动条（实测该开关把 macOS 上的 `clientWidth` 从 390 变成 375），和 CI 量同一把尺子。

**证据：** 机制级复现（同一页、经典滚动条、`CW=485`）：旧的 100vw 出血 `SW=493`（溢出 8px），
新的阴影出血 `SW=485`（不溢出）；改后本地 `just ui-shots` 七视图 `SW=375 CW=375`，
与 CI 报错时的那组数值同尺度，CI 复跑同绿。

**可迁移的判断：** 用视口单位做布局的量，先问「这东西在经典滚动条下还成立吗」；
本地门禁若与 CI 的操作系统不同，它验的是「我这台机器上没坏」。

### 820 档宽度差 15px：滚动条把「这一页有多高」泄漏进了「正文有多宽」

**现象：** #303 的 wasm job 只红在「布局几何」：820×1180 的 compare 视图五个结构件同时
+15px（`.wrap` 805 → 820，`.detail-title` / `.foot-scope` / `.topbar` / `footer.site`
749 → 764），其余尺寸一分不差。同一份代码在本地 macOS 上跑 `ui-geom.sh` 三档全绿。

**根因：** 经典滚动条占布局宽度，而「这一页滚不滚」取决于内容高度，内容高度又取决于本机
字体度量：compare 页在 macOS 上刚好越过 1180、在 Linux 上刚好没越过，于是滚动条一边在、
一边不在。15px 沟槽不是布局改动，却被当成宽度量进了基线。这不是新问题——W027 加行密度时
页面变高、滚动条冒出，基线整体 +15 前进过一次（46d4b5e）；**那次改的是基线，不是原因**，
所以它又回来了。

**证据（先证明，再改）：** 把量尺的视口拉到 820×3000（页面不再滚动），本地 macOS 量到
`.wrap` 820 / 其余 764——与 CI 报的那组数逐条相同。这 5 条差异与平台字体无关，只由
「滚不滚」这一个开关决定。

**修法：** 让沟槽常驻：`html { scrollbar-gutter: stable }`。宽度从此只由 CSS 决定，与这一页
有多高无关；覆盖式滚动条（macOS / 移动端默认）本来就不占宽度，对它们零像素变化。同一条
规则也进了 `index.html` 的首屏内联块——首帧就要有它，否则 `main.css` 到位那一瞬正文会
横跳 15px（正好用满 4 KB 预算，下一次往里加声明会先被预算挡住，这是该有的顺序）。

**为什么没有 `--update --tier 820`：** 基线指的是「人工确认过的形态」，而这里形态没变。
重录只是把尺子的抖动刻进参照系，换一台机器、换一份数据高度还会再抖一次。改完后本地三档
与**原基线**逐条一致，一条数字都没动。

**可迁移的判断：** 一个门禁数在 A 机器稳定、在 B 机器稳定地差一个常数，先找**两边不同且会
翻转的开关**（滚动条、字体回退、取整），再问「这个开关该不该进入测量对象」。把它固化成
常量，比每次改基线便宜；反过来（红了就前进基线）会让基线慢慢变成「上一次跑出来的样子」，
而不是「确认过的样子」。

### 例外理由只数长度，会稳定退化成格式检查

**现象：** `scripts/check-unsafe.sh` 原来只要求「理由去掉空白后不少于 12 个字符」。五条
`allow(dead_code)` 全部达标，但其中三条对应的模块早已接线（`format/text.rs`、`format/num.rs`、
`views/proof_links.rs`）——理由本身没错，只是它描述的是几个月前的状态。门禁全绿，
例外清单却在说旧话。

**已确认根因：** 长度是「有人想过」的代理指标，它拦得住「没写」，拦不住「写的是去年的
情况」。只要格式能被复制粘贴满足，人就会用复制粘贴满足它；理由的第一句一旦过期，
后两句通常从来没写过。登记表变成「历史上曾经允许过」的清单，正是从这一步开始的。

**修法：** 把「理由」拆成三个必须按顺序回答的问题：`必须例外:`（为什么不能写成安全
形式）、`拿掉会怎样:`（删掉它谁付代价）、`安全前提:`（什么前提下成立、谁负责保证、
何时删）。每问至少 8 个非空白字符、各出现一次、顺序固定；缺一问、某问太短、同一问
重复各有一条自测（`--selftest` 从 5 个场景扩到 8 个）。改完当天重答五条：三条的第二问
答「什么也不会发生」，于是源码里的 `allow` 与登记行一起删掉；`toast.rs` 的整模块豁免
缩到只剩 `pending_len` 一个方法，顺手删掉从未被调用的 `clear()`；最后只剩
`scrollspy.rs` 一条整模块豁免（四条判定确实还没有视图调用方）。

**证据：** `./scripts/check-unsafe.sh --verbose` 输出「2 条已登记（unsafe 0 / allow 2）」（改前
5 条）；`just clippy-wasm` 绿，证明删掉的 `allow` 确实没人需要；`--selftest` 8 个场景全过；
`just web-coverage` 877 个测试全过，三个纯函数目录的覆盖率地板不变。

**可迁移的判断：** 凡是「必须解释才放行」的门禁，先问它校验的是**存在**还是**强度**。
只校验存在（写没写、够不够长、含不含关键词）的，会被人用最短的合规文本满足；
把「谁付代价、什么条件下失效」拆成独立问题，去年的答案才会自己现形——它答不上第二问。

### 外部「最佳实践」不是改动清单：先对照，再决定不动

**现象：** 连看四条 Rust 工程分享——阿里云用 Pingora 重写安全网关（生产复盘）、
南大 BrewFS 面向 AI Agent 的分布式文件系统（在研）、小龙书自研 QUIC 网关的协议构建
与生产治理（生产复盘）、Rustup  maintainer 拆解十年基础设施演进——里面的工程纪律
高度重合：禁 unwrap、把防御做成全链路不靠人、关键口径只有一处实现、层间用 trait 解耦、
基准随批次不写死、存证对象等于证明对象、先 profile 再优化、AI 只扩大检查面不做实现。
逐条对照 assay 的建议后，**没有一条需要改代码**：大部分已落地且更严，剩下几条是场景差异。

**根因：** 外部分享讲的是它自己踩过的失败，把它当通用清单会跳过最关键的一步——
「这条建议在我的场景里防的是哪个失败？」同一个词在不同系统里的正确做法可能相反：
在线网关要扛住突发流量不能 panic，离线体检要的是坏数据必须显形。最典型的是
「禁 unwrap」：视频把它当铁律，本文件前文「155 处 unwrap」那条早把用法分成
自产自销 / 吃外部输入 / 有前置不变量三类，结论是盲禁会把「写坏了大声炸」
换成「静默跳过坏数据」——不是遗漏，是权衡后的否决。

**修法：** 不改代码，只把对照结论留在这里。外部来源的价值是**校准**而不是**待办**：
四个完全独立的来源（两条工业界生产网关复盘、一条学术界在研系统、一个服役十年的
基础设施）与 assay 得出相同信条——前三条是**横截面**的佐证，第四条是**时间维度**的：
活了十一年的项目靠动态解析、原子替换、内容寻址和逐块还技术债活下来，正是「约束写进
结构、不靠人记」在长期演进里的样子。说明这些反直觉取舍不是闭门造车；同时逐条写明
哪些「已到位且更严」、哪些「场景不适用」，下一个人就不必重做这轮对照。

**防复发：**

- 有人拿「大厂 / 论文都这么做」要求改项目时，先问三句：它防的是哪个失败？
  我的场景有没有这个失败？现有门禁是否已经覆盖？
- 区分「同频」与「照抄」：信条同频不等于实现照搬；承认外部说得对，
  不等于承认自己没做。
- 「场景不适用」要写清不适用在哪，不能只写「不一样」——否则同一条建议
  下次还会再戳一次。
- 「AI 扩大检查面」不等于「让 AI 写实现」：QUIC 那条把裸指针释放顺序、回调覆盖、
  多段 heap 差分交给 AI 穷举，但协议栈选型和根因判断仍由人拍板。assay 的
  `mutants` / `gate-negative` 就是这条信条的机器版本——门禁确定性由人工负向探针保证，
  不拿模型输出当门禁本身。照搬工具链会把这条边界抹掉。

**证据：** 2026-12-07 实测：四条视频本地转写（BrewFS 116 段、Pingora 788 段、
QUIC 网关 593 段、Rustup 598 段，均 0 段低置信）后逐条对照。对照所依据的项目现状均有仓库内凭据：边界见
`docs/START_HERE_ZH.md` 第 0 节；唯一实现见 `AGENTS.md` 不变量 1/4/5/10/14；
门禁见 `just check` 的依赖清单与 `just gate-negative` 反例自检；unwrap 判断与
依赖冻结判断见本文件前文「155 处 unwrap」条的结论及「另附（本轮只读体检发现，不动）」。
「对照判定」为推理，视频转写与项目现状核对为实测，均标注日期。

**可迁移的判断：** 外部最佳实践是**校准器**，不是**待办清单**。先证明这里有同一个
失败，再谈改法；顺序反了，就会把别人治病的药当成自己的补品。「别人这么做」
只能说明它对自己的场景成立——它既不能证明你没做，也不能证明你该做。

### PR 标题会被 squash 变成提交标题：commits 门禁读的是提交，不是 PR

**现象：** 一个门禁全绿的发布同步 PR 合并之后，**下一个**推到主干的 PR 在
`commits · Conventional Commits` 上报红，而它自己那条 PR 上的同一检查是绿的；
红的那条提交与它无关，是上一次合并留在 main 侧的历史。实测两次同名的检查
同时出现：`run 47846186097`（`pull_request` 事件）SUCCESS、`run 47846171558`
（`push` 事件）FAILURE，日志里点名的是

```
不合规 a8071818：release: 0.2.22 上 main（含 #315 版本落定） (#334)
```

**已确认根因：** 两层叠出来的。`gh pr merge --merge --admin` 撞上 GraphQL EOF，
实际落地成 **squash**（`git cat-file -p a807181` 的父提交行数为 1，而同仓
的 #330、#320、#316 都是双父）——squash 拿 **PR 标题**当提交标题，而那个标题
`release: 0.2.22 上 main` 的 `release` 不在类型白名单里。`check-commits.sh`
用 `git rev-list --no-merges "$BASE"..HEAD` 只读提交标题，从不读 PR 元数据；
`pull_request` 事件拿 `base.sha` 当 BASE，`push` 事件拿 `github.event.before`——
跨线同步把 main 侧那段历史带进 push 的范围，于是别人的标题在你这里变红。
它会自愈，但自愈的条件是「下一次 push 的 before 越过那个提交」，不是「有人修好了」。

**修法：** 标题按提交的标准写（`chore(release): 0.2.23 上 main`），合并方式
显式指定、走 REST 而不让 CLI 猜：
`gh api -X PUT .../pulls/342/merge -f merge_method=merge` → `db008ee` 双父。

**防复发：**

- **PR 标题就是候选提交标题**。写「release: …」「更新文档」之前先问一句：
  如果仓库用 squash 合并，这一行会永久留在 `git log` 里。
- 「这个 PR 的 commits 绿了」不等于「下一次 push 会绿」：两条事件走不同 BASE，
  push 侧会把已经进主干的历史重新扫一遍。
- 合并方式不能只接受「命令没报错」：`--admin` 加网络抖动会让 merge 静默变
  squash。事后用父提交数核对（1 = squash，2 = merge），别用 `gh pr view`
  的字段推断。
- 提交锚点带 PR 号（`(#334)`）就是 squash 的指纹：见到它先怀疑合并方式，
  别去代码里找问题。

**证据：** 2026-12-07 实测：`a807181` parents=1（squash）、`db008ee` parents=2
（merge）；本地 `scripts/check-commits.sh origin/main` 11 条全合规——
本地绿而 CI 红，差的是 BASE，不是代码；两条 run 的结论见上。

**可迁移的判断：** 一道门禁「读产物 A」，人却只在源头 B 上操作时，先问 A 是谁写的。
标题、文件名、提交信息都一样：写的人按自己的用途写，门禁按自己的规则读，中间
那道转换（squash、重命名、打包）不留痕，红点就落在下游的无辜者身上。

### 注入一个错之后测试仍然绿：另一条规则接住了，你什么都没证明

**现象：** 给一个从没被测过的门禁函数（`check-proofs` 的目录模式，要起 `lean` 进程）写第一
条测试，用的是假内核。为证明这条测试**有牙**，往被测逻辑里注入一个错——「内核拒绝的那一片
不置红」——按预期它应该立刻变红。它没有：测试照样通过。

**根因：** 一个输入同时踩中两条规则。被拒的那一片没被收进 `texts`，于是「分片定理集合必须
等于合并入口」这条**纯文本**规则也对不上了，它把整体置了红；而测试断言的是「整体红」，第二条
规则的红被当成了第一条的证明。**「测试绿」只说明「没有任何一条规则漏掉这个错」，不说明「你
刚改的那条规则在起作用」。** 这类假绿比没测试更危险：它给一行永远写错的 `fail = 0` 盖了章。

**修法：** 把被注入的那条规则隔离成唯一可能的失败来源——让测试数据里的合并入口只包含会通过
的那一片，于是「集合不一致」永不触发，红只可能来自内核裁决。再注入，才红
（`片越过了内核却被当成通过`）。结论行那条纯函数同样处理：把 `fail == 0` 改成 `fail >= 0`，
断言「有失败项时不许说合并入口一致」立刻红。

**可迁移的判断：** 验证一条测试有没有牙只能靠注入 + 观察，而观察要问的不是「红没红」，是
「红的是不是我以为的那一处」。两条规则能作用于同一份输入时，先让其中一条不可能触发，再注入；
做不到就不要宣称这条测试守住了那条规则。

**证据：** 两次注入（`fail = 1` → `0`；`fail == 0` → `fail >= 0`）前后各跑一遍
`cargo test -p assay --bins gate_tests`：第一次注入原样通过（假绿），隔离后变红；第二次注入
直接让第二处断言失败。结论写进 D117。

## 两端各自全绿，集合却不是同一个

**现象：** 刷新一批数据后，`verify-evidence` 报「380 / 380 一致」、`verify-reports` 同样
380 / 380，两条都绿；可榜单有 500 行，其中 120 行点进去七段里缺四段。

**原因：** 证据 / 报告 / 证明都按 `scoring::pick_top` 收（`has_preview == 1` + 分数降序），
只有 `export` 把全部 `items` 直接映射成行、只按分数截前 N。两个集合本来就不是同一个，
而所有门禁只查「引用 → 文件」一个方向：引用少了不报，文件多了也不报。
`debug_assert_eq!(total, rows.len())` 这条断言还明文写着「导出不筛」，于是没人怀疑。

**可迁移的判断：** 「A == B 一致」这类绿，必须先问是**哪两个集合**相等。只校验单向包含
的门禁，对「多出来的那一侧」永远是瞎的；发现集合口径有分歧时，先统一选择口径
（唯一实现），再让门禁去比对两侧的**基数**，别只比引用。

## 平台标志是信号不是事实：把「且」实现成短路，脏数据会伪装成源头故障

**现象：** 2026-12-07 周度巡检红灯（issue #332）：样例覆盖率 81.53% → 25.86%，
`assay drift` 判跑批不可信。`run.json` 里 `failures.empty=3707 / network=0 / shape=0`，
issue 正文据此写「源头不再返回样例」。但实测 3706 个被判 empty 的 id，
**3576 个（96.5%）调预览接口能拿到完整的 1 表头 + 5 数据行**，只有 130 个真没数据，
0 个网络错误。不是源头坏了，是判定错了。

**根因：** 需求 §4.5 写的是「`hasPreviewData == 1` **且**预览接口返回表头 → 可预览」，
两个条件都要满足。`audit_one` 却在 `has_preview != 1` 时直接 `return FailKind::Empty`，
根本不调 `client.rows()`——把 AND 短路成了第一个条件。而平台的 `hasPreviewData`
标志大面积误报 0（可能是改版后不再维护），于是有样例的数据被整批判空。
`git blame` 显示这行从 11-15 就在，过去标志准的时候一直是「隐性正确」，
标志一偏就暴露——**测试里那条 `no_preview_is_counted_as_empty` 用的桩源无论什么
模式都返回表头，恰好把这条短路盖得严严实实。**

**修法：** 标志照实记、实拿照实取，两者分开。
`audit_one` 不再因标志为 0 提前返回，而是照常试一次预览：拿到数据行就按实拿填
`sampleRows` / `emptyRate`，`hasPreview` 仍是平台说的话（0）；只有预览也取不到才判 empty。
前端「可访问性」一格同步改成以 `sampleRows` 为准——否则会出现「无样例」却印着 5 行
的自相矛盾。测试补一条「标志 0 但实拿有行不算 empty」的回归，并把桩源的 `rows()`
改成按模式返回（真无样例时返回空），让旧测试不再假通过。

**当时刻意不改的：** `checks.rs` 的两条登记规则与 `scoring::score` 的扣分——`no-preview`
与 `preview-header-only` 是"问题分"维度，和"这次有没有拿到样例"不是同一个概念；
榜单选材走 `pick_top`（`has_preview == 1`）是"可验证性"维度。这次只修"抓取判定"。

**但这个"不改"第二天就被推翻了（D114）：** 只修抓取、不改判定，等于把一个新状态
（`hasPreview = 0 && sampleRows > 0`）放行进了系统，而检查项与扣分继续按标志把它算成
「无样例」——统计、详情页、检查页各说各话，而 `cargo test` 与 `check-rule-parity` 全绿，
因为实现和规格两侧一起停在旧口径，对账发现不了"两侧一起写错"。

补的方式是**加第二个条件**，不是**换判据**：`no-preview` = `hasPreview == 0 && sampleRows == 0`。
当时担心的「两条规则命中重叠」没有发生——`preview-header-only` 仍要求 `hasPreview == 1`，
两条仍按标志互斥。重叠风险来自「把判据换成只按 `sampleRows` 判」，那才是这一条否掉的写法。
与 D30 也不冲突：权重仍只在登记表里，改的是 `fires` 的判据，`score` 跟随它。
`pick_top` 仍不动——它换的是榜单批次，必须单独跑全量重出产物。

**防复发：**

- **外部标志是信号，不是事实。** 凡是「平台声明 X」的字段，都要有一个「实际是否
  如此」的独立观察点；拿声明去代替观察，声明一漂移整套结论跟着漂。
- **需求里的 AND 要看实现有没有两个动作。** 写成 `if a { return } ; b()` 就是短路，
  不是 AND。代码评审遇到「A 且 B」的条件，逐字找 A 和 B 各对应哪一次调用。
- **桩源不能给所有分支返回同一个值。** 那会让「这条分支到底有没有被走到」永远
  查不出来——失败分类的测试必须让每类失败长不一样。
- **别急着改门禁阈值或基线。** 红灯先分清「源头变了」还是「判定错了」：这次
  `network=0` 却 `empty=3707`，光看日志像源头问题，实测两次接口才查出是标志误报。
  为了变绿去改基线，等于把误判记成正常。

**证据：** 2026-12-07 实测：全量 3706 个 id 逐个探测（8 线程、带重试），
明细 `empty_verify_detail.jsonl`；8 线程 / 1 线程对照各抓 100 条，empty 都是 79，
排除限流；200 条小样本覆盖率 100%（165 个标志为 0 的全部拿到数据）。
判定为实测，根因归因为推理（基于需求原文与 git blame）。

> **可复核性欠账（2026-12-08 补记）：** 上面那份明细 `empty_verify_detail.jsonl`
> 没有随批提交，全仓不存在；3576 / 3706 这个数字因此**不能由仓库内产物复核**，
> 只能重跑一次 3706 个 id 的探测才能复现。D114 的判定不依赖它——规则只用「平台标志」
> 与「实拿行数」两个字段，仍被 `check-rule-parity` 的 6400 条结论覆盖。

## 拆 crate 之后，门禁的测量范围与路径基准不会自己跟着走

**现象：** 2026-12-09 第一次在 `feat/judge-crate` 上跑整条 `just check`，前 21 项全绿之后连着两道红：`web-coverage` 报「表里一条数据行都没有：测量没跑到，或被 clean 掉了」，`check-doctest` 报「只有 2 条示例（下限 6）」。两条都不是被测对象坏了——934 条前端单测当时全过，覆盖率表也真的量出来了。

**原因：** 判定链拆进 `assay-judge`（D122–D125）之后，有两处「门禁自己的输入」跟着变了，而门禁没跟着改：

1. `assay-web` 依赖 judge 之后，`cargo llvm-cov` 的报告把 judge 的文件也算了进来。报告里的文件名取的是**这一轮被测文件的公共前缀**，公共前缀从 `crates/web/src/` 退到 `crates/`，web 的行于是变成 `web/src/charts/a11y.rs`。`web-coverage.sh` 的 `filter_table` 拿原样名字去拼 `crates/web/src/` 判存在，整张表被清空——而空表的报错文案写的是「测量没跑到」，指向的是环境。
2. 文档示例跟着模块搬了家：core 剩 2 条、judge 6 条，而门禁只跑 `-p assay-core`，于是在 2 条上「通过」——正是它自己设下限要防的那种假绿。

**修法：**

- `filter_table` 先归一（剥掉 `*web/src/` 前缀）再核存在，老基准与新基准都认，judge 的行照旧被丢掉；自测补一条证明两种形状都归一、judge 的行被丢、归一后判定照旧绿。
- `check-doctest.sh` 改成 `-p assay-core -p assay-judge`，`count_passed` 从「取最后一行」改成**求和**（多包各印一行），并保留「没有任何 result 行 → 解析不到条数」与「跑到 0 条」是两件事的区分；自测加 2 + 4 = 6 与 2 + 2 = 4 两例。

**顺带证伪了一条怀疑：** 我一开始以为是 `just fmt` 里的 taplo 把超 80 列的中文注释折行、在词中间插了空格（`.cargo/mutants.toml` 里有 5 处汉字之间夹了空格，而主干是 0 处）。实测把空格去掉之后 `taplo fmt --check` 直接 rc=0——taplo 根本不折注释，那 5 处是手改注释时带进去的。**怀疑格式化器时先做一次可逆实验**，别照着记忆里的结论改。

**可迁移的判断：**

- 拆 crate、加依赖之后，凡是把**外部工具输出的路径或包名**写进判定的门禁都要重新看一眼：路径基准会随「被测集合的公共前缀」变，条数会随「示例搬去哪个包」变。
- 判据是**门禁报错文案指向的方向**：「测量没跑到」「只有 N 条」这类文案描述的是门禁自己的输入，不是被测对象。先证伪尺子再动被测物。
- **负例的破坏样本造不出来时必须当场判红。** `gate-negative.sh` 的 `threshold-drift` 就是这么哑掉的：它替换 `pub const DESC_MIN: usize = 10;`，而 web 早已改成 re-export，python 抛了「样本不成立」却没人看它的退出码，门禁接着在**没被破坏**的文件上跑出 rc=0。修法两条：样本换成新语义（web 侧再写一份字面量 / 撤掉 re-export），并且把 `python3` 的失败接到 `bad` 上——造不出样本与门禁没红是同一类假绿。

**证据：** `just web-coverage` 实测 charts 98.96%（3,761 行）、format 99.15%（235 行）、select 97.78%（992 行），地板 95%；`just check-doctest` 实测 8 条（core 2 + judge 6），下限 6；两条自测全绿。`just gate-negative` 30 通过 / 0 失败（新增 `threshold-duplicated` 与 `threshold-no-reexport` 两条）。

### 2026-12-10：同一条道理又中了四次，最严重的一次是门禁在空转

PR #402 推上去之后 CI 的 mutants 8 个分片与判定 job 在 7~25 秒内集体红，退出码 2 —— 不是变异存活，是**取样范围自检**。顺着它往下查，查出四处「门禁自己的输入没跟着走」：

1. **`check-headline` 把 crate 名单写死成 `("core", "cli", "api", "web")`。** 拆出 judge 之后 `loc` / `files` 静默少算 7,511 行 / 17 个文件，而「合计 == 各分项之和」那条等式**照旧成立**——分项也漏了它，所以等式查不出。修法：crate 名单从 `crates/` 现场发现（判据是「目录下有 `.rs`」而不是「有 Cargo.toml」——自测的假树里没有 manifest），并补 `loc_judge` / `files_judge` / `mods_judge` 三条真源。

2. **`check-mutants` 的范围守卫报 5 个模块「既不在 examine_globs 也不在 EXCLUDED」。** 这是**它该红的**：搬进 judge 的 `measure` / `fingerprint` / `source` / `zj` / `hzdata` 没人表态。分片秒红 + 退出码 2 就是这条的指纹，别当变异存活去补测试。

3. **存活白名单的键带路径，模块一搬家整批过期。** `.cargo/mutants-survivors.txt` 里 `checks.rs` / `guard.rs` / `policy.rs` 的 9 条键仍是 `crates/core/src/...`，而这三个模块已在 judge。过期条目是硬红，所以得先改路径，才轮到「谁活下来」。

4. **最严重的一条：命令里写死 `-p assay-core`，judge 的变异体一个都没生成。** 实测（`cargo mutants --list`，秒级、不编译）：

   | 命令 | 变异体总数 | 其中 `crates/judge` |
   |---|---|---|
   | `-p assay-core` | 543 | **0** |
   | `-p assay-core -p assay-judge` | 975 | 432 |

   那 432 个里装着阈值登记表 `checks.rs`、字段分类与问题分 `scoring.rs`、数字护栏 `guard.rs`——也就是这道门禁存在的全部理由。**失配不报错也不警告**：cargo-mutants 不碰没选中的包，而取样范围守卫、杀死率、存活白名单都只看「跑出来的那些」，于是四条判定全部照旧成立、门禁一路绿。修法：`MUTATE_PACKAGES` 常量 + `package_problems()` 逐条核对「`examine_globs` 里的路径属于哪个包、那个包在不在被选中的集合里」；自测补「登记了却没选上的包要红」与「两个入口的 `-p` 都要带全」两例。

**可迁移的判断（补）：**

- **登记 ≠ 会被执行。** 登记表只证明「人表态过」，不证明「工具真的碰了它」。凡是用 `-p` / `--package` / 目录名单 / include 路径划范围的工具，都要有一处核「登记的每个对象都在被选中的集合里」；否则登记表越长，错觉越深。
- **白名单与基线里的路径是隐式依赖。** 模块搬家要同时改白名单键，否则过期条目硬红——而过期报错的措辞指向的是清单，不是搬家这件事。
- **「等式成立」不能证明「范围对」。** `loc == 各分项之和` 在分项也漏了同一个 crate 时照样成立；自洽的等式只能防内部矛盾，防不了整块缺失。
- **先看门禁的退出码与文案形状，再决定改什么。** 这次 8 个分片 7~25 秒红、退出码 2、判定 job 10 秒红，一眼可判是范围自检而非变异存活；把变异跑完才发现 `-p` 写死，就要多等一轮。

**证据（2026-12-10）：** `cargo mutants -p assay-core --list | wc -l` = 543、`grep -c crates/judge` = 0；`-p assay-core -p assay-judge` 分别为 975 / 432。`./scripts/check-mutants.sh --static` 报「22 个模块在闸门内，20 个显式排除且理由都够长」；`--selftest` 21 例全绿（含新增的包覆盖与包选择两例）。CI run 48,470,879,481：mutants 8 片 + 判定 job 全红（分片耗时 7 / 8 / 9 / 10 / 11 / 13 / 17 / 25 秒，判定 job 10 秒），其余 job 全绿。

## 改完 PR 正文再 rerun，判的还是旧正文：payload 是快照，不是现查

**现象：** 2026-12-13 PR #424 的 pr-body job 红在「正文缺三段」。按主干新模板把正文补齐成
「目标 / 路径 / 通过标准」之后 `gh run rerun <run> --failed`，21 秒判完仍是红，报错一字未改；
而同一份正文本地 `check-pr-body --body-file` rc=0，网页上正文也确实改好了。

**已确认根因：** 判据的输入不是「PR 此刻的正文」，而是**这一轮 run 创建时的事件 payload**——
`ci.yml` 的 pr-body job 取 `github.event.pull_request.body` 写成文件再喂给门禁。`rerun` 只新建
job attempt，payload 沿用原快照。而 `on: pull_request:` 没写 `types`，GitHub 默认只含
`opened / synchronize / reopened`，**不含 `edited`**：只改正文不推提交，连新一轮都不会起。
两件事叠起来就是「改对了却没人重判」。全仓只有这一道以 PR 元数据为输入，其余 job 取的是
`base.sha` / `before` 那类不随编辑变的字段。

**影响范围：** 不止卡一次判红。为了重取 payload 用了 `gh pr close --comment` + `gh pr reopen`
触发 `reopened`，代价是**同一个 head SHA 上并存两个 check suite**（run `49005097059` 与
`49008272814`）：`statusCheckRollup` 从 21 条变成 42 条，每个名字各一份，旧 suite 那条 FAILURE
不会被新 suite 的 SUCCESS 顶掉。`scripts/merge-guard.sh` 遍历全部记录**取最差**，于是被一条
已作废的红永久拦住；同一时刻 GitHub 自己的判定取最新，`mergeStateStatus` 是 CLEAN、
`mergeable` 是 MERGEABLE。**「门禁拦下」与「检查项已绿」可以同时为真**，差别只在取数语义。

**最终修复：** 让 head SHA 前进（amend 后 `push --force-with-lease`，内容不变），旧 suite 随非
head 提交掉出 rollup，pr-ready 自然过。不去改 `merge-guard.sh` 的取最差语义：改成「同名取最新」
是**放宽判据**，而「什么情况下旧的失败可以忽略」必须单独立项想清楚，不能借一次误报顺手改掉——
那正是「判据只允许更红」要防的动作。

**防复发约束：**

- 改完 PR 正文要拿到新判定只有两条路：推一次提交（`synchronize`）或 close+reopen（`reopened`）。
  `gh run rerun` 不算，它换 attempt 不换 payload。
- pr-ready 拦下而 CI 面板看着全绿时，先按名字数 rollup：出现双份就是撞上了同 SHA 双 suite，
  再决定动 head SHA，而不是先怀疑门禁判错。
- 这种误报**不要用 `--force` 消化**。`--force` 的语义是「明知有真红，我承担这笔债」，拿它记一笔
  假红等于把这条豁免的信用花掉，下一笔真该 force 时没人信。写理由进评论前先分清是哪种。

**证据：** run `49005097059` 的 pr-body job 两次 attempt 均 FAILURE（日志尾部同为「正文缺三段」）；
close+reopen 触发的 run `49008272814` 同名 job `150740948270` SUCCESS，整轮全绿（含 mutants 8 分片）。
此后 `gh pr view 424 --json headRefOid,statusCheckRollup,mergeStateStatus` 给出 head `35a6c75a`、
rollup 42 条记录（21 个名字各两条，仅 pr-body 一红一绿）、`mergeStateStatus: CLEAN`。
