# Python → Rust 移植排期（构建期与门禁）

> 目标不是「仓库里没有 `.py`」，是**产品与构建链在一套 Rust 工具链里自洽**：
> 装齐 `rustup` + `trunk` + `just` 就能从干净 checkout 构建前端、跑完门禁，
> 不需要再猜「这台机器的 python 是 3.9 还是 3.12」。
> 已完成的第一步与对账方法见 `docs/DECISIONS.md` 的 D129；约束登记为 AGENTS.md 不变量 17。

## 现状（数字以命令输出为准，本文不抄第二份）

```bash
git ls-files '*.py' | wc -l                                  # 还剩多少个 Python 文件
git ls-files '*.py' | xargs wc -l | tail -1                   # 合计行数
grep -rl python3 scripts Justfile .github/workflows | wc -l   # 调用点分布在多少文件里
grep -rho python3 scripts Justfile .github/workflows | wc -l  # 调用次数
```

- **构建链**：`just web` 已不再需要仓库外的解释器（两段 trunk 钩子搬进 `crates/gates`）。
- **门禁链**：`just check` 里已有十九道的**判定主体**在 `crates/gates`（四道边界扫描 `check-web-layers` /
  `check-web-platform` / `check-architecture` / `check-proxy-parity`，九道文档门禁 `check-decisions` /
  `check-gate-doc` / `check-terms` / `check-links` / `check-claims` / `check-style` / `check-headline` /
  `check-doc-facts` / `check-help-docs`，一道 PR 正文门禁 `check-pr-body`，一道政策来源凭据门禁
  `check-audit-sources`，一道规则规格对账门禁 `check-rule-parity`，两道任务图自检 `task-graph` /
  `task-graph-web`，一道浏览器几何门禁 `ui-geom`）。
  计数口径是「判据跑在哪个二进制」，不是「`cargo run` 写在哪一行」：前十八道在 `Justfile` 里直接起
  gates，`ui-geom` 那一行在 `scripts/ui-geom.sh` 里——同一个脚本还要起无头浏览器与静态服务器，只有
  判定那半边（行 → JSON → 差异）是 Rust。拿「`Justfile` 里能 grep 到的子命令」去算仍是十八道，
  两种口径不要混着说（grep 到的还会多两条：`dup-check` 是提交前手动跑的判重工具，
  `probe-wiring` 退出码恒 0，两者都不在 `just check` 的 64 道里）。
  剩下的 Python 门禁条数与行数以上面那四条命令为准，本文不抄第二份，它们靠 `scripts/lib/py.sh` 钉 python ≥ 3.10。
- **产品运行时**：从来不需要 Python；`crates/web/sw.js` 是 service worker，平台只接受 JS。

## 分批顺序与判据

排批不按「哪个文件大」，按**判据错了会不会静默换结论**。Python 侧的代码不进
`just mutants`（变异测试只吃 Rust），也不进 clippy——一条判据写反了，唯一的发现方式
是有人恰好拿错样本跑一次。所以越靠近产物的越先搬。

| 批次 | 文件 | 判什么 | 为什么排这里 |
|---|---|---|---|
| 2 | ~~`check-architecture.py`~~、~~`check-web-layers.py`~~、~~`check-web-platform.sh`~~、~~`check-proxy-parity.py`~~ | crate 依赖方向、纯判定模块有无 IO、前端分层与 platform 边界、代理是否碰字节 | 这些是**边界本身**。写错不会报错，只会让越界提交安静通过。layers 与 platform 必须同批：后者用 `importlib` 复用前者的 `strip_noise`，分开搬等于把同一份判据拆成两种语言。`check-architecture.py` 不引 `toml` / `toml_edit`，改用手写 `crates/gates/src/toml_min.rs`（理由与被否方案见 D131）；`check-proxy-parity.py` 同理不引 `regex`，白名单是 JS 正则字面量，匹配器是 `crates/gates/src/proxy.rs` 里那个手写小子集，类外写法一律退 2（理由与被否方案见 D132）。**批次 2 已收口** |
| 3 | ~~`check-headline.py`~~、~~`check-claims.py`~~、~~`check-terms.py`~~、~~`check-style.py`~~、~~`check-links.py`~~、~~`check-help-docs.py`~~、~~`decisions-index.py`~~、~~`check-gate-doc.py`~~ | 对外文档里的数字、术语、死链、索引一致性 | 判据是 grep 字符串，行为可用「同一份文档上的结论集合」逐条对账，风险低于批次 2。第一子批（`decisions-index.py` + `check-gate-doc.py`）已收口：两道都靠 `crates/gates/src/pyscan.rs` 对齐 Python 的切行 / 空白 / 行锚 / 读盘换行语义（`str::lines()` 与 `char::is_whitespace()` 看着一样、实际不同），不引 `regex`；已知收窄是 `\d` 只认 ASCII，后果只可能是更红、不会假绿（理由与对账法见 D133）。第二子批（`check-terms.py` → `check-terms`）也已收口：它是第一道**词表本身在被扫目录里**的门禁，搬进来当场判红自己 7 处，处置与「原脚本自测与 docstring 有一处谎报」记在 D134。第三子批（`check-links.py` → `check-links`）也已收口：它是第一道判据落在 **Unicode 字符属性**上的门禁（GitHub slug 的保留集），为此新增唯一一条直接依赖 `unicode-general-category` 并补两张覆盖段——取舍、版本差与「注入六个错实现才测出对账缺牙」记在 D135。第四子批（`check-claims.py` → `check-claims`）也已收口：它是第一道判据落在 **数值格式化语义**上的门禁（千分位 / `:g` / 平局取偶），它是批次 3 里第二道「关键分支在真树上零命中」的门禁（D135 的锚点层是第一条），而且这次一次死三条——`path#theorems` 的数组语义、`%g` 那条打印、`\d` 的 Nd 分支在真树上各跑 0 次；「JSON 怎么读」的口径在这里定完（手写 `json_min.rs`，`gates` 依赖表没动），取舍与被否方案见 D139。第五子批（`check-style.py` → `check-style`）也已收口：它是第一道判据落在**中文排版规则**上的门禁（千分位 / 单位空格 / 半角标点 / 字间空格），也是第一道要同时对齐三个 Python 文本语义的门禁——围栏行的 lstrip、豁免行号与报错行号那两套「行」、等长剥离；`\d` 在这里**必须认整个 Nd 类**（与 D133 那条 ASCII 收窄方向相反，收窄即假绿），所以在 `pyscan::is_py_digit` 之外另立 `is_nd`；二次复杂度与实测、取舍与被否方案见 D145。第六子批（`check-headline.py` → `check-headline`）也已收口：它是第一道判据落在**正则**上的门禁（120 条锚点 + 旧值表 + 放行标注 + 单位词），为它手写了 `crates/gates/src/rxmin.rs` 正则子集——同样不引 `regex` crate（`gates` 依赖表没动），而子集**不认的写法一律编译失败**（退 2），不做「尽量匹配」：多认一种写法会静默多抓一处，少认一种会静默漏一处，两边都不报错。四层对账（真实树 / 变异树 / 形状差 / 自测）、两处刻意差异、性能实测与被否方案见 D146。第八子批（`check-help-docs.py` → `check-help-docs`）也已收口：它是第一道要**起产品二进制**取 `--help` 的门禁（真实树真跑 30 次子进程），也是第一道判据同时落在**正则与词字符属性**上的门禁——九条模式原样搬进 `rxmin`，为此补了 `\w` `\b` 与正向前瞻（不认的写法仍一律退 2）；`\w` 的口径（类别 L\* ∪ N\* ∪ `{_}`）与 `char::is_alphanumeric()` 差 14,343 个码点，crate 里原先有四份判据（`rxmin` / `style` / `boundary` / `strip`），本批并成 `links::py_is_word` 一份。四层对账 0 项差异（11 棵用例两侧 stdout / stderr / 退出码逐字同），五处刻意不同、三处照搬不修与性能实测见 D148。**批次 3 已收口**：表外那三份并行件的处置见下方逐条 |
| 4 | ~~`ui-geom-diff.py`~~ | 八视图 × 三档断点的盒尺寸与基线比对 | 要连基线文件一起读；输出是人看的差异表，搬错了表现为「红得莫名其妙」，可诊断。**批次 4 已收口**：判定的半边（行 → JSON → 差异）搬进 `crates/gates/src/uigeom.rs`，连同 shell 里那两段 `importlib` 内联 python（migrate / update 的基线重写）一起，原脚本删除。它是第一道**判据是数值而不是文本**的门禁，对账面因此比前几批多一层：不只比 stdout / stderr / 退出码，还比**落盘产物字节**（collect 出的实测 JSON、migrate 与 update 重写后的 137,651 字节基线）。Python 的 `json.dumps` 与 Rust 的 `to_string()` 在「整数值浮点」上打得不一样（`1124.0` vs `1124`），读进去看不出来、写回去基线就换了形状，所以 `Json::Int` / `Json::Float` 的分野必须从读带到写。五类对账 113 组：94 组逐字相同，19 组差异全部落在允许的两大类里（18 组是退出码一致的文案 / traceback 差异，1 组是刻意翻红的判定——python 把字符串型 `width_free` 当字符集合，会假绿）；真实树三份产物字节相同、端到端三档全绿、`--selftest` stdout 逐字相同。取舍与被否方案见 D152 |
| 5 | ~~`task-graph.py`~~、~~`web-task-graph.py`~~、~~`gate-timing.py`~~、`check-mutants.py`、~~`dup-check.py`~~、`version-only-diff.py`、~~`probe-wiring.py`~~ | 任务图、门禁预算、变异报告、重复内容 | 元工具：不参与产物的正确性，只参与工程效率。最后搬。**七份里已搬五份**（`dup-check.py` 由 D151、`probe-wiring.py` 由 D153、`gate-timing.py` 由 D154 先行）：本批两份进 `crates/gates/src/taskgraph.rs` 与 `crates/gates/src/webgraph.rs`，原脚本删除。它们是那七份里仅有的两道 `just check` 闸门（`gate-timing.py` 是跑闸门的外壳、自身不算一道；`check-mutants.py` 在 CI 独立 job；`dup-check.py` 与 `probe-wiring.py` 都不在闸门表里）——判错会拖住每一笔提交，所以先从表里挖出来。理由、七条 / 五条实测差异与挂死修复见 D155 |
| 6 | `export-pitch-pptx.py` | 导出 PPT | 一次性交付物，没有判据；如果没人再用，删掉比搬划算 |
| 7 | `scripts/` 与 `Justfile` 里的内联 `python3` | 散落在 shell 里的解析与断言 | 不单独立项，**随所在脚本一起搬**；否则同一个判据会一半 Rust 一半内联 python |

批次 3 期间并行进主干的三份不在原表里。**三份都已处置完**：

- `check-audit-sources.py`（政策调研笔记的凭据门禁，判「清单 ↔ 磁盘快照 ↔ 笔记引用」三方
  一致）已由 D149 搬进 `crates/gates/src/auditsrc.rs`，原脚本删除。这行此前写「已进
  `gates`」，而当时实测 `crates/gates/src` 里没有对应模块、`Justfile` 仍调 `python3`——文档自
  述不算证据；本轮才是真的。它排在批次 3 其余几份之后，因为多一层依赖——要读 JSON，
  而批次 3 的 `check-claims` 也要同一件。**「JSON 怎么读」的口径已在 D139 定完**：手写
  `crates/gates/src/json_min.rs`，不给 `gates` 引 `serde_json`——按 D131 那笔账算，真正多付的
  不是依赖树大小，是 `just web` 钩子热路径上的编译单元。两份共用同一件，收窄方向一律
  「更红」。
- `fetch-audit-sources.py`（联网抓取）**不进 `gates`**：那是 trunk `post_build` 钩子的宿主，把
  HTTP 客户端塞进它的依赖树等于每次构建都为此付费；候选落点是 `crates/cli` 的子命令。
- `check-rule-parity.py`（规则规格 ↔ 实现的穷举对账，`just check` 64 道之一）已由 D150 搬进
  `crates/gates/src/ruleparity.rs`，原脚本删除。**它是被「漏登」而不是被「排后」**：这张表按
  当时的文件清单排批，而它是后来才进主干的，于是没有任何一行提到过它。取证方式从本批改成
  这样：拿 `Justfile` 的 `gates` 清单逐条落到「这道跑的是哪个文件」，再比这张表——**拿排期表
  比对排期表看不见漏登**（同一个盲区让同一件事犯了两次，D149 那份也是这么冒出来的）。

批次 3 的 Python 门禁至此收口（原表八份加这三份并行件）。剩下的 Python 在批次 5–7；
批次 4 收完得不是「少了一道 Python 门禁」而是「少了一个 `.py`」——`ui-geom` 那道本来就要
浏览器与 HTTP 服务器，那部 shell 搬不动（进 `gates` 等于给每道门禁的依赖树加一个浏览器驱动）。

批次 2 的 `check-web-platform.sh` 没有 `.py` 后缀，但它的判定全在 shell 参数壳里内联的
`python3 - <<'PY'` heredoc——按文件名统计会漏算它，所以这里的计数口径是「判定逻辑用
什么语言写」，不是「文件扩展名是什么」。

同一个口径下，批次 3 的原表还漏了更极端的一份：`check-doc-facts.sh`（752 行 shell，判定在
四段内联 `python3 - <<'PY'` 里）。它没有 `.py` 后缀、也没进原表，但判的是「文档里的数字等于
产物」，与 `check-claims` 同族，所以按批次 3 收口——2026-12-12 搬进 `crates/gates/src/docfacts.rs`。
它是批次 2–3 以来**第一次给 `gates` 加直接依赖**（要读 `dist/*.tar.gz`，带 `tar` + `flate2`）：
前四批否掉 `toml` / `serde_json` / `regex` 的账是「所需子集几十行」，而 DEFLATE 不是子集、是一整套
压缩实现，且那两个 crate 正是 `core/src/pack.rs` 的写入方。实测代价与否决理由见 D147。

批次 5 已收五份：`dup-check.py`（D151）、`probe-wiring.py`（D153）、`gate-timing.py`（D154）、
`task-graph.py` 与 `web-task-graph.py`（D155）。
其中 `gate-timing.py` 与前面那些不同类：它不是元工具，而是 `just check` 的执行外壳，`check` 把 `gates` 整串交给
它、它挨个 `just <目标>` 跑并计时。它的对账因此多一层量测噪声——耗时那一列两侧永远不可能逐字相同，
所以上面第 3 条的「逐字比」在那一列换成一条归一（只归一 `[0-9]+\.[0-9]s`），并且比对器自己要先被
证明会红（改一行必报 FAIL）；14 例逐字节对账、十三例变异注入的归属与被否方案见 D154。剩下的
`check-mutants.py` / `version-only-diff.py` 逐批推。
上面那条「判据写反了唯一的发现方式是有人恰好拿错样本跑一次」对这一份并不成立：它的
`--selftest` 就是 `just check` 第一行，本批拿 `<=`→`<` 注进 python 侧实测同样报错退 1。所以 D154
记的理由是「少一处解释器依赖 + 判据与单测落进同一棵树」，不是「那边无人守」。
再往后那两份（D155）是批次 5 里仅有的两道闸门：移植前先修掉 `task-graph.py` 成环时 `--check`
根本不返回的挂死（一棵「T001 依赖自己」的夹具跑 5 秒不退，CI 只能等到 timeout），再把两份的
十五类 / 九类判据逐字节对账（主侧 55 例、web 侧 45 例，另比 `--sync` 的生成块落盘字节）。
本批之后 `Justfile` 已不再调用 `python3 scripts/…`：余下的解释器依赖在 `scripts/*.sh` 的内联段
与 `check-mutants.py` 这类批次 5 末尾件里。

批次 2–5 每批的收口动作：搬完就删 `scripts/` 里对应那份 `.py`，不留「以后可能用得上」的副本——
留一份等于留两套判据，而两套判据不会同时报错，只会给出两个答案。

## 每一步的对账（不可省略）

1. 先在主干实现上跑一次，把**判定结果**落成文件（不是截图，是可 diff 的文本 / JSON）。
2. 实现搬进 Rust，同一条命令、同一份输入再跑一次，比**结论集合**：
   产物类比字节，文档类比「哪些行被判、判成什么」，两者都必须逐条相同。
3. **真实树零命中不算对账通过**。扫文本边界的门禁在当前代码上本来就是绿的，
   「两边都绿」对两个都写错的实现同样成立。必须另造一棵**变异树**：拷一份源码树，
   往样本文件里逐条规则注入「该判红」与「该放过」两种形态（含限定路径、注释、字符
   字面量、跨行调用这些边角），再比两侧的完整报告——行号、规则分组序、建议文案、
   退出码全都要逐字相同。除变异树外还比 `--facts` 逐文件中间量表（剥离后的 sha16 +
   各规则观测量），它能在零命中时仍把 111 个文件的剥离实现逐个对上。
4. 差异只允许两类，且要在 PR 里写明：报错文案更准（例如从「跳过」改成失败），
   或原实现自身的 bug（要单独一条 commit 修，不混在移植里）。
5. 新实现必须带负向自测（`--selftest`）——原 python 有这条惯例，移植时不能丢，
   否则「搬完更绿」是假象：可能只是判据没跑起来。两边 `--selftest` 的输出也要逐字比。

## 什么时候算完成

- `just web` 与 `just check` 在任何一台只装了 Rust 工具链的机器上从零跑通；
- `scripts/lib/py.sh` 与 python 版本探测一并删除；
- 对外文案才允许从「`just web` 不再需要 python3」升级为 D12 原句「仓库内不再有
  Python 运行时依赖」。在那之前，任何文档、讲稿、PR 描述写后者都算虚报（不变量 17）。
