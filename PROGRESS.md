# Assay 进度

## 状态

已上线并冻结快照（体检 2026-12-08，证据复核 2026-12-08；两批动作，不是同一个日期，见 D26 / D61）。
站点是静态 WASM，无后端。
`just check`、`just clippy-wasm`、`just smoke` 全绿；CI 与 Pages 两阶段部署可用
（门禁条数与 job 名以 `.github/workflows/ci.yml` 为准，不在正文里手抄——抄一次就会过期一次）。
`AGENTS.md` 的不变量逐条挂在门禁上（`just check-invariants` 逐条核对登记、凭据与 `just check`
的依赖；自动 / 人工各几条以命令输出为准，人工条目写清为什么自动化不了）。

整体完成度（交付口径，不是产品化口径）：`█████████░` 94%
——差的是周度巡检恢复自动追加曲线的口径（现在仍判不可信）与第三方复算记录（要等外部的人），不是主干。

| 领域 | 进度 | 当前判断 |
|---|---|---|
| 取数与体检 | `██████████` 100% | 24,397 条全量，40 秒枚举 / 14.9 分钟跑完 / 网络与形状失败 0（1,968 条平台侧无样例） |
| 分类与评分 | `██████████` 100% | 五类分类 + 阈值与权重收在 `checks.rs` 一张表；10 条检查项连同命中数随 `data.json` 发布、站点可读，口径对齐 2,500 个部门全等 |
| 空值矩阵 | `██████████` 100% | 位图 + 列计数 + 空值率，单测覆盖 |
| Lean 证明 | `██████████` 100% | 498 个可证数据集、10,767 条定理 PASS，lean 内核校验通过；剩下 2 个样例是空行、凑不出可证的命题 |
| 证据包 | `██████████` 100% | 500 份原始响应 + SHA-256（入库 16MB），逐份重算通过 |
| 数字护栏 | `██████████` 100% | 500 条解读 500/500 通过；不合格重写一次后标 `rejected` |
| 单数据集报告 | `█████████░` 90% | 500 份 Markdown，集合与证据严格一致，哈希逐份可核对（`just verify-reports` 500/500）；顶部有回详情/证明的绝对链接（逐份核对）；**报告不嵌 `## AI 解读` 段**（生成用 `--no-explain`，解读只进网页，口径与已发布一致） |
| 前端 | `██████████` 100% | 八视图（榜单 / 判定规则 / 详情 / 证明 / 部门 / 部门索引 / 证明索引 / 批次对比）+ 部门榜可点进部门页 + 检查项清单 + 跑批曲线 + 浏览器内重算 SHA-256 + 复核命令与单条链接一键复制 + 分享卡片与 favicon；390px 窄视口无横向溢出；八视图 axe（WCAG 2.1 AA + best-practice）`violations=0`，地标 / 标题层级 / 控件名 / 键盘焦点 / 跳转链接齐备，门禁 `just a11y`；axe 的 `incomplete` 项已逐项量化（D54），其中环形图中心数字曾是真违规（墨迹 35.56 > 内半径 32，对比度 2.71–3.43），已修并由 `verify-ui` 的「墨迹不越内半径」断言守住。视觉依据是仓库根的 `DESIGN.md`：近黑仪器台（四级实体表面 / 发丝线 / 单一冰蓝强调 / 无无限循环动效），改颜色或加组件先读它 |
| 前端改造（100 项） | 见 `docs/WEB_TASK_GRAPH_100.md` | 展示重构单独立线：11 波依赖图，同波次 `files` 两两不相交由 `just task-graph` 机器校验（见 D102）；逐项状态与计数只在那边（`--sync` 生成）。**本表不抄百分比**——手抄计数没有门禁核对，读到的总是过期那一份（2026-12-06 抓到过一次：表上写 3 项，任务图已经 9 项） |
| 历史曲线 | `████░░░░░░` 40% | 日志（`history/summary.json`，git 内追加）+ 站点曲线已上线；**已有 11-14 / 12-08 两个点**，曲线可画；12-07 那一轮是旧代码短路的中间产物、从未发布，已从曲线移除（否则会画出 81.53% → 67.22% → 83.35% 的假 V 形），周度自动流程在 exit 2 时仍不追加（口径待定，见 HANDOFF） |
| 第二平台 | `████████░░` 80% | 赛事受限数据接口（hzdata）已接成第二个适配器：目录 23,897 条 / 239 页全量枚举、30 条深检、671 条定理 PASS；`audit` / `aggregate` / `export` 零改动。上海 2026-12-10 复测：**目录接口可 curl 直连**（10,768 条 / 1,077 页，免登录、无瑞数），挡的只是页面 HTML 与 `/zq/` 下的详情与样例行（瑞数一次性签名；浏览器过挑战能取到字段定义与样例行，但字节不可复现，见 D25）。江苏未复测 |
| CI / 工程 | `██████████` 100% | 门禁全绿，清单以 `ci.yml` 为准：fmt(Rust+TOML)、clippy、nextest、cargo-deny、变异测试分片 + 判定、wasm 构建（含无头 Chrome 走查与 axe 扫描）、lean、规则规格对账、覆盖率地板、msrv、密钥扫描、文档 lint + 拼写 |
| 文档 | `██████████` 100% | README / ARCHITECTURE / DECISIONS / HANDOFF / ROADMAP / 经验库 |

## 已验证证据（可复核）

- `just check` 全绿：fmt（Rust + TOML）、clippy、测试（nextest）、`cargo deny check`、`typos`、`check-proofs` PASS（含公理足迹审计）。
- `just clippy-wasm` 全绿。
- 口径对齐：用冻结 `items.jsonl` 重算 `summary.json`，标量与 2,500 个部门全等。
- 证明对齐：498 个可证数据集的 SHA-256 与顺序与改动前一致，`lean` PASS，10,767 条 / 45.6 秒。
- 规则规格对齐：`lean/FiresSpec.lean` 与 `checks::fires_core` 在 640 组输入 × 10 条规则上
  逐条一致（6,400 条结论），另有 18 条阈值边界结论（6 个真实阈值 × 恰好等于 / 多一天 /
  少一天）钉住 `checks::exceeds_days` 的唯一比较点；门禁 `just check-rule-parity`，自带
  「改结论 / 抽规则 / 空表 / 翻阈值边界」四种破坏的自测——证明不了「规则对」的话，
  前面那条「数据满足阈值」就只是半个结论。
- 工具链存证（D109）：`run.json` 的 `engine.toolchain` 记 `rustc -Vv` 首行（含 commit）、
  target、profile、实际生效的 rustflags、`Cargo.lock` 的 sha256 与锁定的 Lean 版本，
  全部构建期注入；`assay doctor` 将其读出，并提示 `-C target-cpu=native` 产物跨机器
  要重编。单测钉住「同一份二进制读到的身份逐字节一致」与「依赖集指纹不是 unknown」。
- 门禁自身的可信度（2026-12-06）：把 `git archive HEAD` 解到空目录再跑，同样 40 项全绿。
  之前素材里 15 个数字指向 `.gitignore` 的 `out-*/`，干净检出上必红，而 CI 不跑 `just check`，
  没人看得见；现在引用只落在入库产物上，「缺产物」与「数字写错」分退出码 2 / 1，
  负向用例造不出样本时也直接红，不再退化成「门禁不拦」。
- 变异门禁：`diff.rs` 的报告正文原先几乎没有断言（删字段、挪截断边界、换掉 `short()` 都全绿），
  实跑后补齐用例，51 个变异体 49 caught / 2 unviable / 0 missed。
- 变异门禁（第二批，`drift.rs`）：`Summary::has_metric` 是一张手写的 11 条 match 臂，
  而测试基准场景 `base()` 只填了其中 10 个指标，`emptyRateOver30` 那条永远走不到——
  删掉它，那个指标就从 `to_baseline_text` 盖出来的 `fields` 里悄悄消失，读侧闭包
  两边一起少、照样自洽。补 `every_metric_key_with_a_value_is_reported_by_name`
  （11 个指标全有值时必须逐个点名，空 summary 一个都不报）之后，该文件
  103 个变异体：97 caught / 2 missed（均在白名单：等价变异 + 待补的 0.005 边界）/
  4 unviable / **0 未登记**。
- 第二平台（赛事受限数据接口）：`crates/core/src/hzdata_source.rs` 一个文件接进
  `CatalogSource`，core 其余模块零改动。目录 23,897 条 / 239 页全量枚举，详情一次给
  `metadata` + `preview` 样例；`rows_from_raw` 从同一串原始字节解析回表格，保证
  「体检的表格」与「存证的快照」逐字同源。接口不给字段清单，声明取自样例表头
  （`DeclaredOrigin::SampleHeader`），schema 三项因此是重言式，报告按「样例级」口径写。
- CSV 直连 + AI 选择器 + 前端引导（2026-12-08，D120「先 A 后 B」）：业务侧 `assay check --csv` 把
  自己的表接进同一套判定内核——`csv_source.rs` 的 `CsvSource` 只实现那七个 `CatalogSource` 方法
  （外加显式声明自己是本地文件源，见 D136），
  快照走 `raw_table` 的同一份编解码（不变量 15），`source_contract` 把它纳入逐源契约核对、
  `rows_from_raw(preview_raw())` 与 `rows()` 逐字节一致；两种语义 `table`（整份一个数据集）/
  `catalog`（每行一个数据集，`--csv-*` 列映射）。CSV 解析收成唯一一处 `parse_csv`（`invariants.toml`
  的 `unique` 登记），裸路径不做后缀嗅探、走 `csv:` 显式前缀。AI 侧 `--provider` 把「已可插拔」
  讲成「点得动」：`config.rs` 新增 `Provider` 预设表替掉地址启发式，`Custom`/省略仍退回旧启发式、
  老配置不改坏；`explain --probe` 加印提供商；关掉 AI 后报告 / 证据 / 证明 / 数据集目录四件套一字不少。
  前端只把已有首屏引导升级成可照抄的 `--csv` 入口（不新增判定、不让 `crates/web` 依赖 `crates/core`），
  `check_web_independence` 绿、`just web-budget` 在预算内、`check-readme` 把两条 CSV 命令实跑进沙箱验通。
- 导出对齐：500 条、前 200 条关键字段 0 差异。
- 报告可复现：`just reports 100` 重生成与提交版本逐字节相同。
- 集合关系：`web/reports` 的 id 集合 == 证据集合（500/500）；证明是其中可证的 498 个（`proof ⊆ evidence`，实测成立）。
- 前端：榜单 500 行、搜索、详情六维、AI 解读、证据下载、证明页 PASS、报告下载 200 + `text/markdown`。
- 浏览器内复核：点按钮取原始字节重算 SHA-256 逐字符比对；复核命令用绝对 URL（`curl` 复制到任意机器能跑）+ 一键复制按钮，4 条纯函数单测进 `just test` 与 CI。
  哈希字节序在 core 只有一处定义（`EVIDENCE_SPLIT`），浏览器 / 命令 / 线上终检三份副本由
  `just check-evidence-marker` 逐字守着，7 场景自测含 6 种破坏（D57）。
- 报告文件名映射：`util::safe_id` 是唯一规则，前端 `report_path` 副本由
  `just check-safe-id` 逐字守着，同样是 7 场景自测含 6 种破坏（D58）。
- 选择口径：`scoring::pick_top` 是唯一实现，证据 / 报告 / 证明 / AI 解读四处调用；
  不变量 5 的 `unique` 禁止手写第二遍筛选，4 个边界单测覆盖过滤、排序、截断与同分稳定（D59）。
- 日期算法：`util::days_from_civil` 是唯一实现，页头时间戳与滞后天数共用；
  不变量 14 的 `unique` 禁止第二份，闰年 / 世纪往返测试 + 迁移前 golden 值钉住行为（D60）。
- 检查项口径对齐：`checks` 表 10 条的命中数与 `summary` 逐项相等
  （整列全空 4,836 / 说明过短 130 / 停更 9,043 / 逾期 2,867 / 空值率 >30% 894），
  `schemaMismatch` = 三个 schema 项之和（680）。抽表前后 500 行**逐字段零差异**、`summary` 全等。
- 日期口径：`generatedAt` 不再写死，改由 `run.json` → 证据时间推出，来源记录在 `generatedAtFrom`。
  实测这次冻结的两批动作在**同一天**：**12-08 08:02（体检）** 与 **12-08 08:21（证据存证）**，
  页头因此写「体检于」而不是「抓取于」。
- 发布工程化：双 workflow（`release-please` + `release`）已跑通，`actionlint` 通过；
  五平台矩阵 + 10 个资产 + 打包 smoke。**已发版**：首个正式 release `v0.2.1`
  （手工补齐资产），当前 `latest=v0.2.7`（10 资产全自动构建上传）。下载链接拉的
  macos-arm64 包 smoke：`assay 0.2.7`、两条产物门禁 500/500（2026-11-27 用
  `just verify-release v0.2.7` 全平台终检，10 资产哈希全对，另含第 ⑤ 步 news 实跑）。
  步骤见 `docs/RELEASE_CHECKLIST.md`，取舍见 D36。
- 按用户路径实测（2026-11-19，390px 视口）：榜单 / 详情 / 判定规则三页 `scrollWidth` 都是 390、
  无元素溢出（修前详情页 525、榜单 442，元凶是 `SHA-256` 长串不换行与两张宽表）；
  部门卡点击后下拉同步、榜单筛到该部门并写明「其余 N 个不在前 500 名内」；
  详情页「复制本条链接」可用，「在浏览器里重算 SHA-256」结果为「哈希一致」。

- 前端九道新门禁接进主干闸门（2026-12-08）：W073 platform 边界、W083 纯函数覆盖率地板、
  W085 首屏体积、W090 纯键盘全流程、W091 三档几何、W092 真人走查、W095 双主题矩阵、
  W096 200% 文字、W097 打印产出——五处一起对齐（`just check` 的 `gates`、`gate-negative`
  的覆盖登记、`gate-timing` 的预算、`check-local` 的跳过理由、CI 的 wasm job）。三张表逐项
  相等各有一个方向的门禁：`bash scripts/gate-negative.sh --coverage` 数到 53 道且一一对应，
  `python3 scripts/gate-timing.py --selftest`（该脚本已由 D154 搬进 `crates/gates/src/gatetiming.rs`，
  命令现在是 `just check` 的第一行）缺一条显式预算就红（原先靠默认值顶住的四项一并补上）。
- 首屏体积门禁第一次真跑就是红的：wasm 696,182 B / css 89,944 B，而预算定标时功能只有现在
  的一半（524,288 / 49,152）。按实测重新定标为 768 / 112 KiB，依据写进脚本头——它此前从没
  挂进 `just check`，二十余项改动全没被它拦过一次。
- 接通后的整轮代价（2026-12-08 实测）：53 项 / 246.8s，没有一项超预算；最慢的四道
  是 `ui-print` 30s / `ui-geom` 25s / `ui-zoom` 19s / `ui-verify` 类 15s，都在浏览器门禁那一段。
- 820 档 compare 五处 +15px 不是版式变了（2026-12-08）：经典滚动条把「这一页有多高」
  泄漏进了「正文有多宽」。compare 页在 820×1180 的 iframe 里 `scrollHeight=1182`，就差
  2px，滚则 `.wrap` 805、不滚 820，其余四个结构件一起差 15。证法：把量尺视口拉到
  820×3000（页面不滚），本机量到 `.wrap` 820 / 其余 764，与 CI 报的五条逐条相同。
  修在两处：源样式 `html { scrollbar-gutter: stable }`（**三档 144 条尺寸与原基线逐条一致，
  `--update` 一次没跑**，基线不动），门禁侧量之前把 `overflow-y` 钉成 `scroll`。
- 打印门禁在 CI 上第一次真正跑完（2026-12-08）：此前每一次都停在第 16 步几何，所以
  它自接进 CI 起从未执行过。跑起来后 ② 报 0.14%~0.46%（下限 0.3%），根因不是样式：
  runner 预装字体里 `fc-list :lang=zh` = 0，汉字有码位、有文本层，纸面却画不出字形；
  60 dpi 量 11px 小字，量到的是抗锯齿而不是笔画。修法：打印步骤装 `fonts-noto-cjk`、
  墨量改到 150 dpi 上量；**判据下限 0.3% 一处未改**，负向假例仍各自判红。
- 合并与线上终检（2026-12-08）：#305 → 主干 `515e555`（CI 12 项全 success，wasm 的
  第 16 步几何与第 20 步打印**都过**）；#311 主干 → `main` `3c7a395`，Pages 部署 success。
  `bash scripts/verify-live.sh` 四项全 OK：线上 SHA 与仓库冻结版逐字节一致；500 条榜单 /
  10 项检查 / 曲线 1 点；抽 `HuZoVx_QGmxtyEgbHu_Ulw==` 重算 `0edd12c6…41d6` 与页面一致；
  `reports/…md`、`favicon.svg`、`og.png` 均 200。
- 前端构建链去 Python（2026-12-10）：`crates/web/Trunk.toml` 的两段 post_build 内联
  python3 搬进新 crate `assay-gates`（949 行 / 19 条单测），`scripts/concat-css.py` 删除，
  `just web` 不再需要仓库外的解释器。迁移不是「读一遍代码觉得等价」：把主干的 python 钩子
  放回工作树跑一次 `just web` 留基线，换回 Rust 钩子再跑一次，整棵 `crates/web/dist` 的
  1,513 个文件逐文件 sha256 **完全一致**（缓存名 `d4a1fa90d9a2`、`main.css` 278,513 B /
  `cc958022…`、两行日志文案全同）；死代理 + `--offline` 重跑仍是同一个号。顺带修掉旧钩子
  「找不到 concat-css.py 就打印跳过并 `exit 0`」的静默回退。取舍与完整对账见 D129，
  已登记为不变量 17。**D12「仓库内不再有 Python 运行时依赖」当时只对 `just web` 成立**：
  当时 `just check` 里还剩 20 个 `.py`（8,952 行）；批次 3 已于 D150 收口，截至本行刷新是
  6 个 / 2,756 行（都不在 `just check` 里，是元工具与导出脚本），仍在按「先搬边 界判据」逐批移植。
- 批次 2 第一子批（2026-12-10）：`check-web-layers.py`（389 行）与 `check-web-platform.sh`
  （308 行，判定全在 shell 里内联的 python）一起搬进 `assay-gates` 的 `layers.rs` /
  `boundary.rs`，共用的 `strip_noise` 落在 `strip.rs`（必须同批：原先后者用 `importlib`
  复用前者的剥离实现）。gates 长成 2,309 行 / 6 文件 / 29 条单测；`just check` 门禁条数不变。
  对账没拿「两边都退 0」当证据——这两道在真实树上本来就是零命中。四层都过：
  `--selftest` 输出逐字同（11/11 与 15/15）、真实树 stdout/stderr/退出码同（111 个文件）、
  `--facts` 的 111 个剥离 sha256 全同、**变异树**（注入 6 条规则的红/放过两种形态）
  layers 5 处违规 / platform 24 处命中，两边报告逐字相同（两份 stderr 同 md5）。
  两处原本就不一致的行为（目录缺失时 layers 退 1 / platform 退 2）照搬不改，
  取舍与完整对账见 D130。
- 批次 2 第二子批（2026-12-10）：`check-architecture.py`（775 行 / 29,980 字节）连同那层
  28 行的 shell 包装搬进 `arch.rs`（1,406 行）。它要读 `Cargo.toml`，所以多了一个手写的
  TOML 小子集 `toml_min.rs`（498 行）——不直接引 `toml` crate：它已经在锁文件里（经
  `config` 传递），真正多付的是 `just web` 钩子热路径上 10 个编译单元。gates 现
  **4,218 行 / 8 文件 / 42 条单测**；`just check` 仍是 60 条门禁（替换而非新增）。<!--headline-ok: 迁移当时的实数，替换而非新增；第 61 道是之后新增的 check-audit-sources-->
  四层对账 0 项差异：`--selftest` 的 14 个场景逐字同、真实树 stdout / stderr / 退出码同、
  `--facts` 的 310 行逐字同（EDGE 6 / PURE 12 / WEB 111 / RS 181，WSPATH 零条也是比出来的）、
  **借 python 自己的 `selftest()` 现场造的 14 棵变异树**逐棵结论与事实表全同。
  真实树上第一次跑直接退 2：`toml_min` 不支持点号键，而每个 `crates/*/Cargo.toml` 的第 3 行
  就是 `version.workspace = true`；补上 `insert_path` 让表头段与键段汇到同一条写入路径
  （登记为不变量 17 的 `unique`）。搬完剩 **19 个 `.py` / 8,177 行**，批次 2 只剩
  `check-proxy-parity.py`。取舍见 D131。
- 批次 2 第三子批（2026-12-10，收口批次 2）：`check-proxy-parity.py`（488 行 / 19,296 字节）
  搬进 `proxy.rs`（1,897 行）。白名单在 JS 侧是正则字面量，所以又多一个手写的正则小子集（
  只支持字面字符 / 转义 / 锚点 / `.` / 字符类 / `* + ?` 及其惰性形，类外写法一律退 2，不引
  `regex`）；扫描的三个最小件 `is_word` / `skip_ws` / `match_token` 被 arch 与 proxy 各写过
  一份，收拢到 `strip.rs` 单点并登记为不变量 17 的 `unique`。gates 现
  **6,133 行 / 9 文件 / 53 条单测**；`just check` 仍是 60 条门禁<!--headline-ok: 同上，迁移当时的实数；第 61 道是之后新增的 check-audit-sources-->。四层对账 **0 项差异**（
  `--selftest` 逐字同、真实树 stdout / stderr / 退出码同、真实树 `--facts` 的 49 行逐字同、
  借 python 自己的 `selftest()` 现场造的 14 棵变异树逐棵结论与事实表全同）。这道门禁与
  前三个不一样：它的 `main()` 不读 `--root`，路径是模块常量，所以对账驱动多了一个只覆盖
  五个路径常量的 runner，判定本体一个字不碰。搬完剩 **18 个 `.py` / 7,689 行**，批次 2 收口。
  取舍见 D132。
- 批次 3 第一子批（2026-12-10）：两道读 Markdown 的门禁 `decisions-index.py`（285 行）与
  `check-gate-doc.py`（186 行）搬进 `decisions.rs`（722 行）/ `gatedoc.rs`（645 行），并新建
  一层共用的 `pyscan.rs`（220 行）对齐 Python 的文本语义（`str::lines()` 与 `splitlines()`、
  `char::is_whitespace()` 与 `isspace()`、`read_to_string` 与 `read_text` 看着一样、实际不同）。
  gates 现 **7,727 行 / 12 文件 / 75 条单测 / 八个子命令**；`just check` 仍是 61 条门禁<!--headline-ok: 迁移当时的实数，替换而非新增；第 62 道是之后 D135 新增的 check-links-selftest-->，
  其中**六道**跑在 `crates/gates` 上（四道边界扫描 + 两道文档门禁）。**五层**对账 0 项差异
  （逐字相同 79 项 / 登记在案的文本差异 3 项 / 只红不绿 1 项）：`--selftest` 逐字同、真实树同、
  `--facts` 的 135 + 125 行逐字同、变异样本完整违规文本同，第五层比 `--write` 的**落盘字节**
  （333,737 / 333,735 两档，替换与插入两条分支都真走到）。抓到唯一一条真 bug：python 的
  `read_text` 做 universal newlines，Rust 读原始字节，于是对一份本来正常的 CRLF 文档报「索引与
  正文不一致」——那是误判不是严判，由 `py_read_text` 修掉并钉一条单测。`\d` 只认 ASCII 是
  唯一被登记为「允许不同」的方向，harness 写死成「必须 python 绿 / Rust 红」，反向当场判死。
  `check-gate-doc` 这条 recipe 顺手补上 `--selftest`：python 版自测早就写好，从没被任何 recipe
  或 CI 调用过。本 PR **净减 2 个 `.py` / 468 行**（`python3` 调用点 262→250 处、62→60 个文件）；
  与之并行的 #408 同期加回两份审计凭据脚本，合并后余量 **18 个 / 7,795 行**——绝对数不在这里抄第二份，
  现测口径见 `docs/PYTHON_PORT_PLAN_ZH.md` 开头那四条命令。取舍见 D133。
- 批次 3 第二子批（2026-12-10）：术语门禁 `check-terms.py`（231 行）搬进 `terms.rs`（739 行）。
  gates 现 **8,500 行 / 13 文件 / 87 条单测 / 九个子命令**；`just check` 仍是 61 条门禁<!--headline-ok: 同上，迁移当时的实数；62 是 D135 那一批的事-->，
  其中**七道**跑在 `crates/gates` 上（四道边界扫描 + 三道文档门禁）。四层对账 0 项差异
  （`--selftest` 逐字同、真实树结论与 `--list` 同、`--facts` 的 207 行逐字同、19 棵变异树的
  完整违规文本同）。**它是批次 3 里第一道词表在被扫目录里的门禁**，搬进来当场判红自己 7 处，
  三种修法里只有「词面写 Unicode 转义」不是豁免（豁免 = 更松的允许差异，与 D133 方向相反）。
  这一子批抓到两件：① 原脚本 docstring 写着「『不』能保三个词」，而它自己的代码只会保第一个
  （词紧跟在分句边界之后时豁免段是空串），照搬行为不照搬叙述；② 上一轮自己写的「七个边界有
  顺序差异」根本不存在（python 穷举 55,987 个串 0 差异），那条单测断的是虚构行为——**编一条不存
  在的差异比不写测试更坏**。另记一条对账纪律的加强：拿故障注入（`rposition`→`position`）一试，
  真实树 + 19 棵变异树 + 自测全部仍绿，补一条 `甲，不，榜单` 才让三处同时红——**造了变异树也不等于
  有牙**。本 PR 净减 1 个 `.py` / 230 行（脚本 231 行，`gate-timing.py` 补了一行预算注释），
  `python3` 调用点净减 8 处 / 1 个文件；余量的**绝对数刻意不记**——#411 只改了
  `check-headline.py` 的注释就把基线抬了一行，绝对数是会自己过期的断言，要数就跑
  `docs/PYTHON_PORT_PLAN_ZH.md` 开头那四条命令。取舍见 D134。
- 批次 3 第三子批（2026-12-11）：死链门禁 `check-links.py`（321 行）搬进 `links.rs`（2,074 行）。
  gates 现 **10,614 行 / 14 文件 / 113 条单测 / 十个子命令**；`just check` 从 61 条变 **62 条**，
  多出来的是 `check-links-selftest`——它不是凑数：真实树 `113 个文件 / 227 条链接 / 0 条失效`，
  而 `](#...)` 形状的链接**一条都没有**、`slugs_of` 被调用 **0 次**，slug 层在真树上根本不跑，
  只有样本树钉得住。跑在 `crates/gates` 上的门禁到**八道**。四层对账 0 项差异（真实树 229 行
  facts 只有 `UNICODE` 一行不同、样本树 41 条链接 / 13 条 slug 行、13 棵手搭形状、空树只比退出码
  形状）。**唯一新增依赖** `unicode-general-category` 1.1.0（零子依赖；deny 1.6s 四项 ok、release
  产物 747,072 → 885,152 字节、冷编译 +0.53s）：slug 的保留集得按 Unicode 码点类别判，
  `char::is_alphanumeric()` 近似实测单向多留 14,343 个码点。本批最值得记的一件事：往 Rust 侧注入
  六个错实现，五个在 selftest / 单测 / 对账三层同时红，而「把整层 Unicode 判据换成 std 谓词」
  首跑在 selftest 与对账上**全绿**——差集是单向的，样本里没有一个字符落进那 14,343 个；补一条
  `U+208F`（两张表与基准 python 都当它未分配）的标题进去才咬住。本 PR 净减 1 个 `.py` / 320 行，
  `python3` 调用点净减 5 处。取舍与注入矩阵见 D135。
- 批次 3 第四子批（2026-12-11）：数字核对门禁 `check-claims.py`（523 行）搬进 `claims.rs`（2,547 行）
  加共用件 `json_min.rs`（801 行）。gates 现 **14,012 行 / 16 文件 / 142 条单测 / 十一个子命令**，
  工作区单测 1,716 → **1,745**；**门禁条数仍 62**——两条 recipe 在 python 时代就在 `gates` 清单里，
  本批是替换不是新增，但实测 CI 此前 `grep -c claims` = **0**，这道门禁第一次进 CI。**零新增依赖**
  （`cargo tree` 仍 13 个 crate，`Cargo.toml` 没动）：「JSON 怎么读」在这里定完——手写 `json_min`
  而不引 `serde_json`，理由是 D131 那笔账（多付的是编译单元不是依赖树），`check-audit-sources` 共用同一件。
  真实树上三条路全死（`path#theorems` 的数组语义、`%g` 打印、`\d` 的 Nd 分支各跑 0 次），所以判据证据
  只能来自合成样本：真树实测 46 令牌 / 30 标注 / 0 不一致 / facts 78 行。四层对账 0 项差异（真实树
  2 + 32 + 78 行逐字同、63 条样本其中 7 条 DIVERGENT 只比方向、6 棵手搭树、空树只比退出码形状）。
  注入八个错实现 **8/8 有牙**，其中「平局改成上行」**只有单测抓得住**——真树值全是整数、样本里也没有
  真平局，而 python 侧同样取偶，改错方向时基准两侧一起绿；那条单测因此是判据唯一的守门人，不是冗余。
  取舍、四处「不许顺手写对」与被否方案见 D139。
- 批次 3 第七子批（2026-12-13）：文档易变事实门禁 `check-doc-facts.sh`（752 行 shell，判定全在四段
  内联 `python3 - <<'PY'` 里）搬进 `docfacts.rs`（2,192 行）。gates 现 **21,080 行 / 21 文件 /
  196 条单测 / 十五个子命令**；**门禁条数仍 63**——recipe 名不变、CI 覆盖也不变（selftest + check 两步
  在 shell 时代就在 docs job 里，与 D139 那批「第一次进 CI」相反）。批次 2–3 以来**第一次给 gates
  加直接依赖**：`tar` + `flate2`（`Cargo.lock` 零新增包条目；代价实测 `cargo tree` 唯一 crate 11 → 22、debug +1.63 s、
  release +202,720 字节）。四类对账逐字：真实树**两种形态**（无包 / 有 880 KB 真包）stdout+stderr+退出码
  全等、变异树 31 例其中 30 例全等、`--selftest` 17 行输出（15 条 ✓）全等、`--record` 写出的 JSON `cmp` 字节一致；
  唯一差异是非法 JSON 那句解析文案（两侧同退 2，同 D139 的立场）。**真实树上第一段零命中**
  （`ver 命中 0 处`）：那次「防复发」把文档里写死的版本号全改成了「怎么查」，于是第一类事实今天没有
  东西可判——那一段的对齐证据只能来自变异树与自测，而移植期间自己写反的 `try_fold` 参数顺序也正是被
  自测第 ⑥ 例抓住的。正则宿主复用第六子批刚落地的 `rxmin`（D146）：初版自带的 201 行逐字符匹配器
  全删，换宿主后四类对账全部复跑、逐项同一，顺带修掉一处「`\d` 只认 ASCII」的收窄即假绿。取舍、
  四处「不许顺手写对」与被否方案见 D147。
- 发版链修洞（2026-12-11）：0.2.29 的发版 PR #419 被 CI 的 `cargo +1.88.0 check --locked` 退 101
  拦下——`Cargo.lock` 里 `assay-judge` / `assay-gates` 还停在 0.2.28。根因不在 CI，在三份手写名单：
  `.release-please-config.json` 的 jsonpath 只登记四个包，`scripts/check-release-pr.sh` 又抄了同一份，
  于是 `just release-check 419` 当时报「可以合并」——尺子和被审对象共享同一处缺失。这两个 crate 是
  #402 / #404 才进 lock 的，逐条核过 0.2.10–0.2.28 二十次 bump 都不存在，所以是**首次触发**不是回归。
  修三处：config 补两条 jsonpath（现六条，与 `members` 一一对应），尺子改成从**该 PR 头部提交**的
  `Cargo.toml` 现读 members → 各 crate 的 `[package] name`，读不到退 2。验牙两向都做：新尺子跑 #419
  退 1（两条 ✗），改前的尺子跑同一 PR 退 0；历史四条已合并发版 PR #104 / #100 / #95 / #91 复跑仍退 0，
  无误伤。第三份是 `scripts/version-only-diff.py`（判「纯版本 bump 就跳过变异」）：它写死了五个
  包名，`assay-cli` 不存在、judge / gates 不在列——config 一补齐，每次发版都会被它误判成非 bump
  而白跑 8 片变异。同法改成从 head 的 workspace 成员现读，读不到退 1（变异照跑）；自测 11 例
  judge + 3 例名单推导全过，补锁那一笔由退 1 翻成退 0，历史两次 bump 提交改前改后同退 0。
  本地取证用 `cargo metadata --locked`（rc=101，秒级）与 `cargo metadata --offline`（重算后
  diff 恰好那两行）——`--locked` 判整个 workspace，`-p` 里没 `assay-gates` 也照样红，所以「收窄 `-p`」
  不是出路。刻意**不**再加主干侧对齐门禁，理由与重开条件写在事故记录里。见 D140 与 `docs/bugfix/014`。
- 发版链第二环修洞（2026-12-12）：0.2.29 合完发版 PR #419 / #420 并同步 main 之后，**远端没有
  draft 也没有 tag**——release-please run 152 两个 attempt 都停在 `create-a-release` 的 403；人工
  补上 draft 并点火，`release.yml` 的 release job 又连两个 attempt 红在 `update-a-release`，
  `verify` 与五个 `build` 全绿、只有资产挂不上 release。两次撞的是**同一条 GitHub REST 规则**：
  target 提交相对**默认分支**改了 `.github/workflows/` 下的文件，令牌就必须被授权改 workflow，
  而 `GITHUB_TOKEN` 拿不到该授权——所以给 job 加 `workflows: write` 也无效（文档明说），也不是
  `permissions:` 写错（日志里 `Contents: write` 是真的，同一个 token 建 commit / 建 ref / 开 PR
  全成功）。本次命中是因为 #420 改 `ci.yml` 落在发版提交 `70001b03` 之后；对照组 v0.2.28 的发版
  提交之后第一笔改 workflow 的提交晚了一整天，同一个 job 同一个 token 就是绿的。修的是判据与
  一步补救，不改机制：`RELEASE_CHECKLIST.md` 新增 2.2 节（同步 main 后第一步 `gh release list`，
  并用 `git diff --name-only <发版提交> origin/<默认分支> -- .github/workflows/` 提前判命中），
  红在 `update-a-release` 时先 `gh release edit --target <默认分支 tip>` 再 `gh run rerun --failed`，
  让资产仍由 CI 传。0.2.29 据此发完：attempt 3 全绿，10 资产齐、五份 `.sha256` 哈希全对、
  macos-arm64 二进制实跑 `verify-evidence` / `verify-reports` 各 500 份一致、`--source news:` 4 条
  0 命中；代价是 `target_commitish` 记成 `2c09b072` 而非发版提交（tag 仍在 `70001b03`）。取证时
  又撤掉两条自己写错的前提：历史 release 正文呈 git-cliff 风格是 `release.yml` 用
  `git-cliff --latest` **覆写**正文所致，推不出「draft 是人手写的」；而 v0.2.26 / 27 / 28 三个
  draft 的 `created_at` 早于任何打了「Creating N releases」的 run 这件事**仍未解释**——
  「release-please 会自动建出 draft」至今没有被证据支持过。**没配 `RELEASE_PAT`**：一个带
  `workflow` scope 的 PAT 能一次消掉两类 403，但凭据进不进仓库是人的决定，重开条件写在 D141。
  见 D141 与 `docs/bugfix/015`。
- 批次 3 第五子批（2026-12-12）：中文写作门禁 `check-style.py`（376 行）搬进 `style.rs`（1,130 行）。
  gates 现 **15,739 行 / 18 文件 / 157 条单测 / 十三个子命令**，工作区单测 **1,774**；
  **门禁条数不变**——两条 recipe 在 python 时代就在 `gates` 清单里，但实测 CI 此前 `grep -c style` = **0**，
  这道门禁第一次进 CI。**零新增依赖**（`cargo tree` 仍 13 个 crate）。它是批次 3 里语义最密的一份：
  一条命中同时依赖列号口径（码点不是字节）、字符类别（`\d` 认整个 Nd 类，收窄即假绿）、
  两套「行」的定义（报错数 `\n`、豁免用 `splitlines()`，含 `\f` 的文档里豁免不掉）与剥离时的填充字符
  （空格 filler 会凭空造出 R4）。四层对账 0 项差异：真实树 42 份 0 处、变异树 15 份 74 处
  （报告 75 行 / `--list` 16 行 / `--fix` 20 行逐字同，且 `--fix` 后两棵树逐字节相同）、
  `--selftest` 14 组、空树只比退出码形状。**本批抓到一处二次复杂度**：`line_col` 每条命中从串首重数
  `\n`，200 KB / 4,000 处命中 debug 实测 6.41 s，而门禁无超时；改成换行表加二分后 1.24 s，口径不变。
  不变量 17 当场红过一次：`is_py_digit` 在 `pyscan.rs` 与 `style.rs` 撞名，两份语义相反，改名 `is_nd`
  并各登记一次。取舍与被否方案见 D145。
- 批次 3 第六子批（2026-12-12）：头条数门禁 `check-headline.py`（844 行）搬进 `headline.rs`（1,944 行）
  加正则子集 `rxmin.rs`（1,170 行）。gates 现 **18,884 行 / 20 文件 / 180 条单测 / 十四个子命令**，
  工作区单测 **1,797**；**门禁条数不变**——两条 recipe 在 python 时代就在 `gates` 清单里。
  **零新增依赖**（直接依赖仍是 `sha2` 与 `unicode-general-category`）。它是第一道判据落在**正则**上的
  门禁：锚点、通用单位词、旧值表与口径等式四层，为它手写 `rxmin.rs` 子集——不认的写法一律编译失败
  （退 2），不做「尽量匹配」。四层对账 0 项差异：真实树默认 / `--list` / `--facts` / `--selftest`
  四种模式的 stdout 与 stderr 逐字同，变异树两棵逐字同，形状差三棵逐字同；另两棵只差环境错误文案，
  记为刻意差异。**本批抓到一处性能回退**：旧值表那 360 趟全文档扫描因为模式以零宽断言开头而没有预筛，
  debug 真树 6.3 s；预筛跳过零宽断言后回到 1.9 s，release 0.36 s（原 python 0.28 s），结论集合不变。
  取舍、两处刻意差异与被否方案见 D146。
- 批次 3 第八子批（2026-12-12）：帮助与文档一致性门禁 `check-help-docs.py`（577 行）搬进
  `helpdocs.rs`（1,043 行）。gates 现 **22,266 行 / 22 文件 / 207 条单测 / 十六个子命令**，
  工作区单测 **1,825**；**门禁条数不变**——两条 recipe 在 python 时代就在 `gates` 清单里。
  **零新增依赖**（直接依赖仍是 `sha2` 与 `unicode-general-category`）。它是第一道要**起产品二进制**
  取 `--help` 的门禁（真实树真跑 30 次子进程，没有二进制时退化为 `cargo run -q -p assay`），
  也是第一道判据同时落在**正则与词字符属性**上的门禁：九条模式原样搬进 `rxmin`，为此补了
  `\w` `\b` 与正向前瞻——不认的写法仍一律编译失败（退 2）。四层对账 0 项差异：真实树 / 变异树 /
  形状差 / `--selftest` 共 11 棵用例，两侧 stdout、stderr 与退出码逐字同。
  **本批抓到一处口径分叉**：`\w` 该是类别 L\* ∪ N\* ∪ `{_}`，而 `char::is_alphanumeric()`
  比它多认 14,343 个码点（如 U+0345 与 U+208F），crate 里原先有四份判据（`rxmin` / `style` /
  `boundary` / `strip`），其中两份用的正是后者——并成 `links::py_is_word` 一份后取前者，
  五道门禁的真实树与自测输出逐字不变。性能实测：真树 python 0.17–0.27 s、release 0.10–0.12 s，
  `--selftest` 0.05 s → 不到 0.01 s。取舍、五处刻意不同与三处照搬不修见 D148。
- 批次 3 第九子批（2026-12-13）：政策来源凭据门禁 `check-audit-sources.py`（339 行）
  搬进 `auditsrc.rs`（1,096 行）。gates 现 **23,368 行 / 23 文件 / 218 条单测 / 十七个子命令**，
  工作区单测 **1,836**；`just check` 从 63 条变 **64 条**——`--selftest` 此前只在 CI 跑，本批把它
  拉进 `gates` 清单。**零新增依赖**（直接依赖仍是 `sha2` 与 `unicode-general-category`）：JSON 走
  `json_min`、URL 抽取走 `rxmin` 的 PLAIN 模式、换行与空白走 `pyscan`。它是批次 3 里唯一一道判据
  同时落在**JSON 语义、目录遍历与 Python `repr` 打印**上的门禁，顺带把 crate 里**四份** `repr`
  并成 `links::py_repr` 一份（`invariants.toml` 的 `unique` 钉住）。四层对账 30 棵用例：真实树与
  `--selftest` 逐字同，**25 棵变异树 25 / 25 逐字节同**（23 红 2 绿），5 棵形状差同退码而文案
  更可读，`bad-json` 只差解析器话术。**本批纠一处注释谎报**：原 docstring 写「2 = 文件读不到 /
  schema 不认」，实测两条都走 errs 退 1——本实现照实测而不是照注释。另有一处 `Path::file_name()`
  对 `a/../b` 断掉回退链的坑，真树全绿也能踩到，抓它的是一条单测。取舍、五件必须照搬与被否方案
  见 D149。
- 批次 3 第十子批（2026-12-13，批次 3 至此收口）：规则规格对账门禁 `check-rule-parity.py`（235 行）
  搬进 `ruleparity.rs`（945 行 / 12 条单测）。gates 现 **24,320 行 / 24 文件 / 230 条单测 / 十八个子命令**，
  工作区单测 **1,848**；`just check` 仍是 **64 道**——`--selftest` 走配方参数转发而不新增配方，
  覆盖登记表与 `gates` 清单因此不动。**零新增依赖**：三段子进程走 `std::process`，临时目录用 crate 里
  那个 `TempDir`，Python 文本语义走 `pyscan`。它是唯一一道**起别的语言工具链取真相**的门禁，也因此是
  唯一不能靠「喂一份表进去」对账的一道——seam 是 PATH 前置的假 `lake`，生产代码没开 `--table` 入口。
  26 例对账（分五组）：真实树与 `--selftest` 逐字同（实测 14–32 秒 / 8.6 秒），17 张形状差表里 `ok` 与 `crlf` 判过、
  其余按五条判据各自点名，3 例工具链结局与 2 例环境缺失退码相同。
  **本批抓到两处「看着像对齐」**：python 的 `subprocess.run(text=True)` 连子进程输出也做 universal
  newlines，Rust 的 lossy 解码不做，症状是「stderr 字节数相同（1,077）、行数 41 vs 23」，只看退出码
  两侧都是 1；以及比对脚本里一条 sed 在 BSD 下语法就错、`norm` 两侧都输出空流，于是「26 例全对」
  是一次空比对——补上负向验证（改一行必须报 DIFF）之后才算比过。它不在 `docs/PYTHON_PORT_PLAN_ZH.md` 的任何
  一行里（与 D149 那份同一个盲区），补登与取证方式写进排期表。取舍、四处活指针与被否方案见 D150。
- 批次 5 第一子批（2026-12-13）：提交前判重工具 `dup-check.py`（274 行）搬进 `dupcheck.rs`
  （502 行 / 4 条单测）。gates 现 **24,828 行 / 25 文件 / 234 条单测 / 十九个子命令**，工作区单测
  **1,852**；`just check` 仍是 **64 道**——它要 fetch，判的是「该不该提交」而不是「提交对不对」，因此不进
  `gates` 清单。**零新增依赖**：子进程走 `std::process`，临时目录自己造，`strip` / `splitlines` 走 `pyscan`；
  `scripts/*.py` 从 10 个 / 4,505 行降到 9 个 / 4,231 行，余下那九份都不在 `just check` 里。10 例对账：真树
  六组参数、`--selftest`（488 字节逐字同，六例全 ok）、fetch 失败路、落后主干（`--trunk=main`，落后 14 个
  提交，命中 stale 一例）——两侧 stdout ‖ stderr 与退出码逐字同，唯一差异是 usage 首行的程序名。
  **本批真正的产出是把原判据的两处洞实测复现**：`wt == tr` 排在删除判断之后，于是「新建的未跟踪目录」被判成
  「主干已有」并退 1（`git hash-object` 对目录退 128，porcelain `-z` 又把整目录折叠成一条）；`trunk_moved`
  取自不带 `-z` 的 `git diff --name-only`，`core.quotePath` 把中文路径转义成八进制，与 porcelain 的真名永远
  配不上，于是该判「本地落后」的场景被放行成「本地独有」——后者方向不安全。两条各钉一条单测钉住现状，修法留给
  单独一条 D。四处刻意不同、被否方案与活指针见 D151。
- 批次 4（2026-12-13）：布局几何门禁的判定半边 `ui-geom-diff.py`（790 行）搬进 `uigeom.rs`（2,163 行 /
  5 条单测），连同 shell 里两段 `importlib` 内联 python（migrate 21 行 / update 28 行）一起，原脚本删除。
  gates 现 **27,032 行 / 26 文件 / 239 条单测 / 二十四个子命令**，工作区单测 **1,857**；`just check` 仍是
  **64 道**——进清单的那一道叫 `ui-geom`，命令行仍是 `bash scripts/ui-geom.sh`，`geom-*` 五个入口是它的
  内部形态。不变量 17 这批把 `ui-geom` 加进它的 `gates`、四条符号加进 `witness`（一条指向 shell、三条指向
  单测），因为搬错的表现不是红，是「红得莫名其妙」——凭据得钉在格式与往返上，而不是只钉一条「退 0」。
  **它是第一道判据是数值而不是文本的门禁**，对账面因此比前几批多一层：除 stdout / stderr / 退出码外还比
  **落盘产物字节**。113 组对账（分五类）94 组逐字同，19 组差异全落在允许的两类里（18 组退码一致的文案 /
  traceback 差异，1 组是刻意翻红的判定——python 把字符串型 `width_free` 按字符集合展开，豁免清单被静默换掉，
  方向是假绿）。最阴的一条是 `1124.0`：python 的 `json.dumps` 给整数值浮点带 `.0`，Rust 的 `to_string()`
  不带，读进来两个数一样、diff 照旧全绿，下一次 `--update` 却把整份基线的尺寸悄悄改成 int——`Json::Int` /
  `Json::Float` 的分野必须从读带到写。为此把 docfacts 那件 `json_dump` 泛化成 `json_min::json_dump_value`，
  而不是抄第二份。性能：真树在 gate-timing 里记 29.9–44.1 秒（量测在浏览器里，两侧同价）、diff 0.037 秒→
  0.013 秒、`--selftest` 0.050 秒→0.019 秒，本批**不是提速批**，收益是判据进了 `just mutants` 与 clippy
  的射程。取舍、四件必须照搬与被否方案见 D152。
- 批次 5 第二子批（2026-12-13）：接线探针 `probe-wiring.py`（299 行）搬进 `probewiring.rs`
  （1,430 行 / 6 条单测 / `--selftest` 三十例）。gates 现 **28,525 行 / 27 文件 / 246 条单测 / 二十五个子命令**，
  工作区单测 **1,864**；仍是 **64 道**——它分不清「CSS 守卫模块零引用是设计意图」与「组件未接线是缺陷」，
  不进 `just check`。零新增依赖（正则走 `rxmin`、JSON 走 `json_min`，列宽走本批新增的 `pyscan::py_ljust` /
  `py_rjust`）；`scripts/*.py` 从 8 个 / 3,441 行降到 **7 个 / 3,142 行**。真树六例逐字节对账只剩同一行差异
  （python 写死「本轨 18 个」，Rust 现场算 17 / 17 / 0 / 1 / 17 / 17）。**两处方法论收获**：一是自测必须
  进程内跑——`cargo test` / nextest 下 `current_exe()` 拿到的是 libtest harness，它把 `--root` 当自己的选项，
  三十例整排退 101，于是把 `cli` 拆成 `cli` + `run(args, &mut Out)`，`Out` 是 stdout/stderr/缓冲三态输出汇；
  二是反向验证——把生产区过滤改成恒假恰好咬住 4 例、把 `count_bytes` 改成恒不命中恰好咬住 2 例，这才是
  「三十例不是凑数」的证据。**本批是减速批**（默认全量 python 643 ms → Rust 初版 2,722 ms → 现版 900 ms，
  靠逐行预筛 `::` 与 Horspool 压回来），剩下的差距根因在 `rxmin` 逐起点匹配（D146 已知代价），不折叠进本批。
  六处刻意不同、八处照搬不修、被否方案（含目录遍历与 `headline::collect_rs` 撞名被 `unique` 当场拦下）见 D153。
- 批次 5 第三子批（2026-12-13）：门禁计时器 `gate-timing.py`（386 行）搬进 `gatetiming.rs`
  （770 行 / 11 条单测 / `--selftest` 十五例）。gates 现 **29,338 行 / 28 文件 / 26 个子命令 / 257 条单测**，
  工作区单测 **1,875**；`scripts/*.py` 从 7 个 / 3,142 行降到 **6 个 / 2,756 行**，`scripts/ Justfile .github`
  里 `python3` 从 184 处降到 **178 处**。这一份和前面那些不同类：它是 `just check` 的**执行外壳**而非门禁，
  所以清单仍只在 `Justfile` 的 `gates`（**64 不动**）、计时器自己不进那份清单（不计时自己），也不新增配方。
  **对账多一层量测噪声**：耗时那一列两侧永远不可能逐字相同，故只允许一条归一（`[0-9]+\.[0-9]s → Ts`），
  且归一器与比对器自己先被证明会红（改一行必报 FAIL，14 例里 run-over / run-stop 两例的差异确由归一吸收）。
  **反向验证做了两侧**：Rust 侧 13 条注入——`--selftest` 咬住 6、只有单测咬住 5、只有逐字节对账咬住 2，
  **无人守 0 条**，注入后逐字节还原并重采重比；python 侧也真注一条（预算边界 `<=`→`<`）确认它同样报错退 1，
  于是 D154 记的理由是「少一处解释器依赖 + 判据与单测同树」，而不是「那边没人在守」——`assay-gates` 不在
  `check-mutants.py` 的 `MUTATE_PACKAGES` 里，本批的咬合只能手做注入。取舍、两处照搬不修与被否方案见 D154。
- 批次 5 的两道任务图（2026-12-14）：`task-graph.py`（615 行）与 `web-task-graph.py`（419 行）搬进
  `taskgraph.rs`（2,075 行 / 10 条单测 / `--selftest` 二十例）与 `webgraph.rs`（1,376 行 / 8 条单测 /
  `--selftest` 十六例），原脚本删除。gates 现 **32,847 行 / 30 文件 / 277 条单测 / 二十八个子命令**，
  工作区单测 **1,895**；`just check` 仍是 **64 道**——两道任务图本来就在闸门表里，本批只换实现。
  零新增依赖；`scripts/*.py` 从 **6 个 / 2,756 行** 降到 **4 个 / 1,722 行**，`Justfile` 里已不再
  调用 `python3 scripts/…`（余下的解释器依赖在 `scripts/*.sh` 的内联段与批次 5 末尾件里）。
  **本批修掉一个假承诺**：python 的 `longest_chain` 在环落在贪心可达处时原地打转，一棵「T001 依赖自己」
  的夹具在 `--md` 与 `--check` 两支跑 5 秒不退出——`docs/TASK_GRAPH_100.md` 那句「下面每一条都能让
  `just task-graph` 退出 1」对「依赖成环」原先并不成立，而门禁不返回时 CI 只能等到 timeout。
  对账 55 例（主侧）= 41 逐字节同 / 14 落在登记的七条之内 / 0 意外，45 例（web 侧）= 40 / 5 / 0；
  `--sync` 那几例连两份文档生成块的落盘字节一起比。取舍、七条 / 五条实测差异与被否方案见 D155。

## 阻塞项

无。第二平台需要人工探明接口，属于下一步而非阻塞。

## 测试覆盖率

`just coverage`（= `./scripts/coverage.sh`）一次测量两个数。**实测百分比、覆盖行数和测试数
会随每次改动漂移，一律以当次命令输出为准，不抄进文档**（AGENTS.md）；这里只记稳定的口径。

| 范围 | 地板 |
|---|---|
| 逻辑主体（core+cli） | 74% |
| 全量（含 api crate） | 72% |

分两个范围的原因：`crates/api` 原来从没进过分母（它自己只有 34%）。一个数字代表两种范围，
和「同一套材料三个覆盖率」是同一类错误，已摊开（D32）。

地板从 52 → 66 抬到 **74**（core+cli）——定地板时实测 76.88%，留约 3pp 吸收工具链差异；
全量地板 72。api 的 handler 要 Postgres，不为了刷数字在 CI 起库。

纯函数层（`lean` / `util` / `matrix` / `drift` / `aggregate` / `scoring` / `export` /
`guard`）覆盖率普遍在高位，逐文件的当前值见 `just coverage` 的逐文件表。

本轮补的是「有纯逻辑却没测」的两处：`explain` 24.8% → 66.1%（完整性判定、
响应形状、护栏五条路径靠注入假模型覆盖），`api` 41.2% → 54.9%（id 编码、
目录解析），`proof` 0% → 78.3%（把 Lean 执行注入，生成侧离线可测），
`guard` 57.3% → 高覆盖（`dataset_facts` 事实字典、周期标签、空值率取整）。

真正没测的只剩 IO 编排：`cli` 0%，以及 `api`/`explain` 里发 HTTP 的部分。
这几层的正确性靠产物门禁兜，不靠单测：`verify-evidence` 逐份重算 500 个哈希、
Lean 内核校验、口径对齐用冻结 golden 文件。

## 冻结说明

`just all` 会用当天数据重跑并刷新快照，数字会漂。路演或引用前不要执行，
除非确实要刷时点；刷新后要重跑 `docs/HANDOFF.md` 的对齐检查。
