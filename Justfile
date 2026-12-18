# 唯一入口：本地与 CI 跑同一套命令
set shell := ["bash", "-euo", "pipefail", "-c"]

# 产物目录。换一个就有干净的独立跑批：just out=out-smoke audit 8 200
out := "out-full"

default:
    @just --list

# 编译（core + cli）
build:
    cargo build --release -p assay-core -p assay

# 格式化（Rust + TOML）
fmt:
    cargo fmt --all
    git ls-files -z '*.toml' | xargs -0 taplo fmt

# 格式检查
fmt-check:
    cargo fmt --all -- --check
    git ls-files -z '*.toml' | xargs -0 taplo fmt --check

# 拼写检查（typos-cli）
typos:
    @command -v typos >/dev/null || { echo "未安装 typos：brew install typos-cli（或 cargo install typos-cli）"; exit 1; }
    typos

# 依赖审计（许可证 + 漏洞 + 供应链）
deny:
    cargo deny check

# 静态分析（core/cli/web，零容忍）
clippy:
    cargo clippy --all-targets --all-features --tests --benches -- -D warnings

# 生成 CHANGELOG（git-cliff 从 Conventional Commits 派生）
changelog:
    git cliff -o CHANGELOG.md

# 文档 lint
lint-docs:
    ./scripts/lint-docs.sh

# 文档 lint（只查改动）
lint-docs-changed:
    ./scripts/lint-docs.sh --changed

# core 与前端的判定阈值一致性（改任一边必跑）
check-thresholds:
    ./scripts/check-thresholds.sh

# 政策产物门禁：web/policy.json 必须等于当前代码导出的政策（D110）
check-policy:
    bash scripts/check-policy.sh

# 证据哈希字节序跨端一致：core 唯一定义，前端重算 / 复制命令 / 线上终检三份副本逐字比对
check-evidence-marker:
    ./scripts/check-evidence-marker.sh --selftest
    ./scripts/check-evidence-marker.sh

# 报告文件名映射跨端一致：core 的 safe_id 是权威，前端 report_path 是副本
check-safe-id:
    ./scripts/check-safe-id.sh --selftest
    ./scripts/check-safe-id.sh

# 文档里的三类易变事实必须等于产物：当前版本（.release-please-version）、快照
# 日期（web/data.json）、产物计数（dist 包 + docs/ARTIFACT_FACTS.json）。先跑
# --selftest：证明这条规则真的会红，而不是写完就没人验的空壳。
# 迁自 scripts/check-doc-facts.sh（三段判定原本各是一段内联 python3 heredoc）。
check-doc-facts:
    cargo run -q -p assay-gates -- check-doc-facts --selftest
    cargo run -q -p assay-gates -- check-doc-facts

# 出包后把包的事实记进 docs/ARTIFACT_FACTS.json（文档里的「N 个文件 / M 条证据」以它为准）
record-facts:
    cargo run -q -p assay-gates -- check-doc-facts --record

# 决策索引：开头那张表必须与正文逐条一致（新增/改动决策后先跑这个重写表）
decisions-index:
    cargo run -q -p assay-gates -- check-decisions --write

# 决策索引门禁的自测：表过期 / 表消失 / 编号重复 / 未登记空号，都要红
check-decisions-selftest:
    cargo run -q -p assay-gates -- check-decisions --selftest

# 决策索引门禁：开头那张表必须与正文逐条一致
check-decisions:
    cargo run -q -p assay-gates -- check-decisions

# 不变量与门禁对齐：AGENTS.md 每条不变量都必须在 invariants.toml 挂上凭据，
# 且凭据真的在 `just check` 的闸门里。没有门禁的条目要写清为什么、由谁人工守。
check-invariants:
    ./scripts/check-invariants.sh --selftest
    ./scripts/check-invariants.sh

# 架构边界：crate 依赖方向 / 纯判定模块不碰 IO / 前端不引用 core / Facts 只在 checks.rs 构造。
# 迁自 scripts/check-architecture.py（连同那层 28 行的 .sh 包装一起，见 D131）。
# 读 Cargo.toml 用的解析器是 crates/gates/src/toml_min.rs：不引 toml / toml_edit，
# 漏写法的风险靠单测 + --facts 对真实清单钉住，且读到没实现的写法一律退 2 不静默给绿。
check-arch:
    cargo run -q -p assay-gates -- check-architecture --selftest
    cargo run -q -p assay-gates -- check-architecture

# 前端分层：views 不许碰 web_sys / charts 与 format 不许碰 Leptos / ui 不许反向依赖 views。
# 迁自 scripts/check-web-layers.py（D129 的第一批后续，见 docs/PYTHON_PORT_PLAN_ZH.md）。
# 基线已清空：业务层再出现任何一处 web_sys 都当场红，报错里点名是哪个文件。
check-web-layers:
    cargo run -q -p assay-gates -- check-web-layers --selftest
    cargo run -q -p assay-gates -- check-web-layers

# 平台边界零容忍：platform/ 之外出现 web_sys、或裸摸 window / document 就红，并给该搬去的
# platform 出口。与 check-web-layers 分工：那边是分层基线（计数 / Leptos / 反向依赖），
# 这边是入口唯一性（连 `use web_sys::…` 之后的裸调用一起挡）。分工写在 boundary.rs 顶部。
# 两者共用同一份注释/字符串剥离（crates/gates/src/strip.rs）——两道门禁对同一个文件
# 给出不同答案，比一道都不给更坏。迁自 scripts/check-web-platform.sh 的内联 python。
check-web-platform:
    cargo run -q -p assay-gates -- check-web-platform --selftest
    cargo run -q -p assay-gates -- check-web-platform

# 变异测试：往源码里塞微小错误，考测试集抓不抓得住（覆盖率看不出这个）。
# 不进 check：约 11 分钟，比其余门禁慢两个数量级；CI 有独立 job 必须跑。
# 本机若单进程跑不满整轮（实测约 10 分钟会被中断）：just mutants --shards 2 --jobs 8
mutants *ARGS:
    ./scripts/check-mutants.sh {{ARGS}}

# 复用上次变异结果，只重新判定（调白名单或地板时用，不重编译）
mutants-report:
    ./scripts/check-mutants.sh --report

# 安装仓库 git 钩子（Conventional Commits）
hooks:
    ./scripts/install-git-hooks.sh

# 前端静态分析（wasm 目标）
clippy-wasm:
    cd crates/web && cargo clippy --target wasm32-unknown-unknown -- -D warnings

# 单元 + 集成测试（含 web 的复核命令纯函数；它 native 可跑，不必等 wasm）
# 必须与 CI 的 `rust` job 同集合：漏掉 `-p assay-api` 时本地 123 绿、CI 132 绿，
# 「本地过了」就成了假信号（api 的 9 条曾经只在 CI 跑）。
# `assay-judge` 在这份清单里：判定逻辑搬到它里面之后，core 的单测仍然调它，
# 但 judge 自己的 165 条（util 的公历往返 / hex 编码 / 阈值词表）只在这个包里。
# `-p assay-gates` 同理：它的单测守着 trunk 构建钩子（sw 指纹 / CSS 拼接），
# 漏掉就等于「改坏钩子只在 CI 才发现」，而那两条钩子每次 `just web` 都要跑。
test:
    cargo nextest run -p assay-judge -p assay-core -p assay -p assay-api -p assay-web -p assay-gates --all-features

# 测试 + 覆盖率（带地板；CI 的 coverage job 跑同一条命令）
coverage:
    ./scripts/coverage.sh

# 覆盖率 + HTML 报告（本地看哪个分支没测到）
coverage-html:
    ./scripts/coverage.sh --html

# 前端纯函数目录（charts / format / select）的行覆盖率地板：低于 95% 即红。
# 为什么只盯这三个目录：它们不碰 DOM、不碰 Leptos，是前端唯一能在 native 上便宜测完
# 的部分，也是「前端到底有没有被自动验证过」唯一可测的窗口；视图层另有浏览器走查兜底，
# 纯函数层没有借口。地板值与依据写在脚本头部，只许往上抬。
# 自带 --selftest：跌破地板 / 整目录消失 / 零可计行 / 空表都必须红，边界不许误杀。
web-coverage:
    ./scripts/web-coverage.sh

web-coverage-selftest:
    ./scripts/web-coverage.sh --selftest

# 首屏体积预算：wasm（逐个）/ css（合计）/ data.json 三项按 **gzip 传输体积**判定。
# 按压后而不是原始字节：手机上会不会白屏取决于链路上真传多少。data.json 的预算从
# `constants.rs` 解析，不在这里造第二套数字；产物缺失是 exit 2，不把「没有文件」当 0 字节。
# 读 `crates/web/dist`，跑前先 `just web`。
# --selftest 只喂假数字调判定函数（8 例），没有 dist 也能做。
web-budget:
    ./scripts/web-budget.sh

web-budget-selftest:
    ./scripts/web-budget.sh --selftest

# 证明门禁：拒绝 sorry/admit/native_decide，内核必须 PASS，且公理足迹只能在
# propext / Classical.choice / Quot.sound 之内——退出码 0 只说明内核认了，
# 不说明信任基没被扩张（native_decide 与自定义 axiom 都拿得到 0，见 D142）
proofs file="fixtures/expected.lean":
    cargo run --release -q -p assay -- check-proofs {{file}}

# 证据门禁：逐份重算 SHA-256，改一个字节就红（跑入库的站点证据，CI 可用）
verify-evidence:
    cargo run --release -q -p assay -- verify-evidence web/data.json web/evidence

# 报告门禁：报告里印的 SHA-256 必须等于证据文件重算结果（同一次抓取）
# 用错 --out 补报告会生成一批哈希指向别处的报告，每份看着完整、读者逐份核对全失败
verify-reports:
    cargo run --release -q -p assay -- verify-reports web/data.json web/reports web/evidence

# 产物清单：把站点产物（data.json / TopProofs.lean / evidence / reports）列成一份快照
# 产物没变时输出逐字节相同，所以它跟着产物一起提交；改完产物忘了重跑，check 会红
bundle:
    cargo run --release -q -p assay -- bundle-manifest --root web

# 产物清单门禁：双向闭包——缺失、孤儿、被改、清单被手改，四种都会红
# 与 verify-evidence 的分工：那个查「索引里的哈希对不对」（引用 → 文件），
# 这个查「目录里的文件集合对不对」（文件 → 清单），孤儿文件只有这里能发现
verify-bundle:
    cargo run --release -q -p assay -- verify-bundle --root web

# 分享卡片：从当批 web/data.json 重渲 1200×630 的 og.png。换批次后跑一次——
# 图上的数字和页面正文同一个来源，手抄的那份迟早停在上一批。
# `--check` 只验不写盘（PNG 里嵌的输入摘要 / 尺寸 / index.html 的 og: meta 三样），
# `--selftest` 证明它抓得住过期、无摘要、尺寸不对、meta 不同步四种坏卡。
# 不进 `just bundle`：清单刻意不收 og.png，重渲不该动一次整仓哈希。
og:
    ./scripts/og-render.sh

og-check:
    ./scripts/og-render.sh --check

og-selftest:
    ./scripts/og-render.sh --selftest

# 门禁负向自测：故意破坏产物，确认每道门禁真的会红（全在临时副本上做）。
# 附带覆盖对账：`just check` 里新挂一道门禁，却没说清它靠什么证明会红，直接红。
# --list 看登记表；--coverage 只做静态对账、不跑用例（秒回）。
gate-negative:
    ./scripts/gate-negative.sh

# 审计包自验（离线，不需要 gh）：对方下载回去的那个包到底可不可信。
# 三层：单文件哈希 / 文件集合双向闭包（缺 + 孤儿）/ MANIFEST.json 与 evidence 目录一一对应。
# 用法：just verify-package dist/assay-audit-2026-12-05.tar.gz
verify-package pkg:
    bash scripts/verify-release.sh --package {{pkg}}

# 审计包自验的负向自测：完整包 / 改一字节 / 孤儿文件 / 缺包，四种都要有明确反应。
# 造的是最小包，不碰 dist/ 里的真包。
verify-package-selftest:
    bash scripts/verify-release.sh --package-selftest

# 发布终检：把 tag 的全部资产下载回来验签、解压、跑本机二进制（省略 tag 取 latest）
verify-release tag="":
    ./scripts/verify-release.sh {{tag}}

# 发版 PR 核对：文件白名单 / 版本号四处一致 / 是否假发版（只动人眼判据，不碰网络数据）
# 发版 PR 的 ci 天然是红的（GITHUB_TOKEN 建 PR 要人工批准），所以合并前跑这条。
release-check pr:
    ./scripts/check-release-pr.sh {{pr}}

# 线上终检：验 github.io 活站是不是仓库最新版、抽一条证据重算哈希、资源是否可达
# 不进 check：依赖外网访问 github.io，交给交付前手动跑（可传自定义域名验镜像）
verify-live base="":
    ./scripts/verify-live.sh {{base}}

# 线上终检的负向自测：本地搭假站点，证明每处破坏都会让 verify-live 变红
# 纯本地、不访问外网；跟 gate-negative 同理——验工具本身有没有约束力
verify-live-negative:
    bash scripts/verify-live-negative.sh

# 复用演示：用公众号日报形状的 fixture 走同一套内核，证明换数据源零改动
# 不进 check：它是能力演示，不是门禁；产物写临时目录，不碰冻结快照。
reuse-demo:
    bash scripts/reuse-demo.sh

# 尺子演示：真实开放数据集一条命令跑完体检→聚合→检查项→封存→复核
# 不进 check：能力演示，产物写临时目录，不碰冻结快照。
ruler-demo:
    bash scripts/ruler-demo.sh

# 演示稿导出：docs/assay-pitch-2026-12-08.html → 同名 .pdf（纸面版）与 .pptx（逐页截图装订）。
# 参数：pdf / pptx / all（默认 all）。不进 check：一次性导出物不是门禁，
# 且要 Chrome 能把进程起起来（受限沙箱里会崩）；中间产物落 target/pitch-export/ 可删。
pitch-export *ARGS:
    bash scripts/export-pitch.sh {{ARGS}}

# 复用演示（新闻源）：直接吃 qunmind 的 PublicNewsItem 形状（snake_case / 无 id），
# id 由 assay 派生，上游不用改结构。不进 check：能力演示，产物写临时目录。
reuse-news:
    bash scripts/reuse-news.sh

# 公众号日报体检（生产路径）：读真实导出、出人话摘要，查不出问题也算成功。
# items 省略时读 out-news/items.json；`just news-check --export` 会先调 qunmind 导出。
news-check *ARGS:
    bash scripts/news-check.sh {{ARGS}}

# 发报门禁：0 可发 / 1 拦截（要人确认）/ 2 跑批不可信。
# 生产里用 `just news-check --export --gate` 一条龙；单独跑用于排查历史产物。
news-gate *ARGS:
    bash scripts/news-gate.sh {{ARGS}}

# 门禁清单：**顺序就是执行顺序**，且清单只有这一份——`scripts/gate-negative.sh`
# 与 `scripts/check-invariants.sh` 都读这里，别在别处再抄一遍。
gates := "fmt-check clippy typos check-thresholds check-policy check-evidence-marker check-safe-id check-doc-facts check-decisions-selftest check-decisions check-invariants check-arch check-web-layers check-web-platform check-unsafe check-pr-target check-pr-body test web-coverage web-budget check-doctest-selftest check-doctest check-rule-parity deny verify-evidence verify-reports verify-bundle og-check proofs gate-negative task-graph task-graph-web check-proxy-parity check-gate-doc check-links-selftest check-links check-audit-sources-selftest check-audit-sources check-style-selftest check-style check-help-docs-selftest check-help-docs clean-out-selftest check-readme-selftest check-readme check-cli-json-selftest check-cli-json merge-guard-selftest check-main-selftest check-terms-selftest check-terms check-claims-selftest check-claims check-headline-selftest check-headline verify-package-selftest offline-selftest wasm-offline-selftest verify-ui verify-ui-keys ui-geom ui-theme ui-zoom ui-print"

# 本地完整检查（提交前跑这个）。逐项打印耗时与预算，超预算点名但不判红——
# 慢不等于错，可是「慢到没人愿意跑」是真实的失败模式，所以要每次都看得见。
# 第一行的自测不算一道门禁（它验的是计时器本身：超预算会报警、停了会点名）。
# 末尾六道是浏览器门禁（`verify-ui` / `verify-ui-keys` / `ui-geom` / `ui-theme` /
# `ui-zoom` / `ui-print`）与 `web-budget`：都读 `crates/web/dist`，没构建过会 exit 2
# 并让你先跑 `just web`——不是红，是没准备好。
# 迁自 scripts/gate-timing.py（386 行）：预算表、超预算只警告、失败即停与 CI 摘要都逐字照搬，
# 耗时那一列两侧不可能相同（它是量出来的），对账口径与被否方案见 D154。
check:
    cargo run -q -p assay-gates -- gate-timing --selftest
    cargo run -q -p assay-gates -- gate-timing {{gates}}
    echo "全部通过"

# 跨平台子集：macOS / Linux / WSL 都能跑的那部分门禁，一条命令过一遍。
# 清单外的每一道都写了跳过理由（`bash scripts/check-local.sh --list`）；
# 新增门禁不给归类，这条命令会直接红——不会悄悄少跑一道。
# 道数别在这行抄：它随 gates 变，由 --list 现算（抄过一次，已经过期过）。
check-local *ARGS:
    bash scripts/check-local.sh {{ARGS}}

# 规则规格与实现的穷举对账：`lean/FiresSpec.lean` 是规则的独立描述，
# `checks::fires_core` 是实现，两侧在 640 组输入 × 10 条规则上逐条比。
# 门禁自带 --selftest（改结论 / 抽规则 / 空表 / 翻阈值边界，四种破坏都必须红），
# 所以 `--selftest` 走参数转发而不是另开一道配方：CI 的 lean job 跑的就是同一条命令。
# 迁自 scripts/check-rule-parity.py：形状校验的五条判据顺序、`<空>` 分支、
# `\x1c` 与 `\r` 的两套行口径、子进程输出的 universal newlines 都是判据本体，
# 26 例对账（真实树含 --selftest / 17 张形状差表 / 工具链结局 / 环境缺失 / 用法面）与两处刻意差异见 D150。
check-rule-parity *ARGS:
    cargo run -q -p assay-gates -- check-rule-parity {{ARGS}}

# 文档示例（doctest）：`cargo test` 不跑它们，`cargo test --doc` 跑 0 条也报 ok。
# 所以这里既跑示例、又数条数并设下限——空集合上的「通过」是假绿。
check-doctest:
    bash scripts/check-doctest.sh

check-doctest-selftest:
    bash scripts/check-doctest.sh --selftest

# 提交材料的数字核对：SUBMISSION 里每个「值得核」的数字都要标注来源，
# 能机核的当场比对（不一致退出码 1，缺产物退 2，两者绝不合并计数）。
# 迁自 scripts/check-claims.py；四处「不许顺手写对」、真实树上死掉的三条路与
# JSON 只走手写 `json_min` 的口径见 D139，判据本体在 crates/gates/src/claims.rs。
check-claims:
    cargo run -q -p assay-gates -- check-claims

# 负向自测：63 条样本逐行核对（真值取自原 python 实测），剥离等长 4 例，
# glob 计数 22 行实测，空树必须退 2 而不是退 0。
check-claims-selftest:
    cargo run -q -p assay-gates -- check-claims --selftest

# 头条数机核：README / 亮点页 / 边界表 / 三张 SVG 里那些「现在有多少」的数，
# 必须等于当前产物的实测值。真源当场算（web/data.json、TopProofs.lean、Justfile
# 的 gates、crates/**.rs……），脚本里不写死任何真值。口径见判据本体顶部注释。
# 与 check-claims 的分工：那份管「提交材料每个数字有没有出处」，这份管
# 「对外文档的数字有没有跟上当前批次」——后者是换批次与并进代码 PR 后必漏的那类。
# 迁自 scripts/check-headline.py；正则子集（rxmin）、四层对账与两处刻意差异见 D146，
# 判据本体在 crates/gates/src/headline.rs。
check-headline:
    cargo run -q -p assay-gates -- check-headline

# 负向自测：改错数会红、删整句锚点会红、空理由不放行、等式破坏会红、缺产物报环境。
check-headline-selftest:
    cargo run -q -p assay-gates -- check-headline --selftest

# 100 项任务图自检：ID 唯一、无环、同波不撞文件、每项有验收、文档不陈旧。
# 不联网；增量编译下 recipe 全程实测 0.4–1.0 秒（本轮第一次要链 assay-gates，7.7 秒）。
# 改了 tasks/task_graph.json 记得 `just task-graph-sync`。
# 迁自 scripts/task-graph.py（615 行）：七条实测差异、挂死修复与逐字节对账见 D155，
# 判据本体在 crates/gates/src/taskgraph.rs。
task-graph:
    cargo run -q -p assay-gates -- task-graph --check

# 重写 docs/TASK_GRAPH_100.md 与 docs/START_HERE_ZH.md 的两段生成块。
task-graph-sync:
    cargo run -q -p assay-gates -- task-graph --sync

# 只看进度与阻塞（图不合法时退 1：分母都不对时报绿等于给错数字背书）。
task-graph-status:
    cargo run -q -p assay-gates -- task-graph --status

# 第 N 波里还没完成的任务，打成可粘贴的交活单（加 --all 连已完成的一起出）。
task-graph-wave N *ARGS:
    cargo run -q -p assay-gates -- task-graph --wave {{N}} {{ARGS}}

# 指定几项的交活单，逗号分隔：`just task-graph-packet T006,T007`。
# 找不到的 ID 退 1（原先退 0：要一份不存在的交活单却拿到绿，等于没有这条判据）。
task-graph-packet IDS:
    cargo run -q -p assay-gates -- task-graph --packet {{IDS}}

# 前端 100 项任务图自检：ID 唯一、无环、同波不撞文件、每项有验收、文档不陈旧。
# 与 task-graph 同构。
# 原先**故意不进 `just check`**，理由写的是「塞进每次提交的门禁只会让人绕过整条闸门」——
# 那条理由属于 `just mutants`（慢两个数量级），这里不成立：本配方不联网，跑一次零点几秒。
# 而不进闸门的代价是实测出来的：`docs/START_HERE_ZH.md` 里那行前端进度「100 / 100，
# 剩 0 项」是手写的，真值 91 / 100、剩 9 项 doing，`just check` 却一路绿着。
# 现在第一页的前端进度已改成生成块（手改数字、整块换成手写都会红）。见 docs/bugfix/010。
# 迁自 scripts/web-task-graph.py（419 行）：为什么不并进上面那条、五条实测差异与
# 逐字节对账见 D155，判据本体在 crates/gates/src/webgraph.rs。
task-graph-web:
    cargo run -q -p assay-gates -- task-graph-web --check

# 重写 docs/WEB_TASK_GRAPH_100.md 与 docs/START_HERE_ZH.md 的前端进度生成块。
task-graph-web-sync:
    cargo run -q -p assay-gates -- task-graph-web --sync

# 只看前端进度与波次。
task-graph-web-status:
    cargo run -q -p assay-gates -- task-graph-web --status

# 实时取数代理（proxy/）与两个 Rust 适配器逐字对账：根地址 / Referer / User-Agent /
# 路径白名单双向，并扫「代理碰过字节」的禁项（JSON.parse / .json() / .text() /
# decodeURIComponent / caches）。不联网不编译，亚秒级（`node --check` 除外）。
# 为什么需要：代理与存证是同一种请求的两个出口，漂移了不会报错——代理照样 200、
# 页面照样出图，只是浏览器拿到的字节和证据包里的不是同一类东西。见 D123。
# 迁自 scripts/check-proxy-parity.py：白名单是 JS 正则字面量，匹配器用的是
# crates/gates/src/proxy.rs 里那个手写小子集，类外的写法一律退 2 不静默给答案（D132）。
check-proxy-parity:
    cargo run -q -p assay-gates -- check-proxy-parity --selftest
    cargo run -q -p assay-gates -- check-proxy-parity

# 代理**运行时**实测：Node 当 Workers 运行时，起本地代理打两个真实上游，逐条判
# 字节透传（SHA-256 逐字比）、X-Assay-* 头、no-store、CORS 白名单内外、OPTIONS 就地
# 204、405、白名单外 404、浙江三个端点（含编码保真：%2F 不解码）。
# 为什么不进 gates：要联网且依赖两个上游的可用性，对方抖一下整条就红；塞进闸门只会
# 让人绕过它。改完 proxy/src/index.js 或 live.rs 的取数计划后手动跑一次。
# 为什么需要：check-proxy-parity 只对账源码。2026-12-09 就是这么漏的——白名单拿拼了
# `/dopServer` 的 upstreamPath 去测，浙江三个端点永远 404，而对账门禁全绿。见 D123。
proxy-check:
    node scripts/proxy-local-check.mjs

# 实时链路的**浏览器端到端**实测：真浏览器打开详情页点「实时核验」，判「真的取到数 +
# 判完 + 印出与存证的指纹对账」。自动挑两个空闲端口、起代理 shim 与站点服务、用完清探针页。
# 为什么不进 gates：要联网（两个真实上游）、要 Chrome、要两个空闲端口。
# 为什么需要：取数段有 `just proxy-check`，判定链有 native 单测，但 wasm 里
# `live::fetch` → 判定 → 面板渲染这条链只有真浏览器能验。2026-12-09 首次实测就抓到
# 代理白名单（浙江永远 404）与 `?proxy=` 位置语义两处门禁看不见的问题。见 D126。
live-e2e:
    bash scripts/live-e2e-check.sh

# ARCHITECTURE 第 5a 节的「门禁全表」必须与上面 gates 逐名一致：标题项数、正文项数、
# 表格第二列的名字集合（双向）。不联网不编译，亚秒级。
# 为什么需要：那张表已经手写漂移了两轮（`check-policy` / `check-main-selftest` 早就进了
# gates，表里却没有；标题停在 54 项）。漂移不会让任何门禁红，只会让读者按表去找一道
# 不存在的门。迁自 scripts/check-gate-doc.py（见 D133）；自测先前只在脚本里备着、没人调用，
# 现在和 check-arch 一样接进同一条 recipe，否则「有自测」等于「没自测」。
check-gate-doc:
    cargo run -q -p assay-gates -- check-gate-doc --selftest
    cargo run -q -p assay-gates -- check-gate-doc

# 提交前判重：这些路径主干是不是已经有了。全部已有 → 退出 1（停手）。
# 要 fetch，所以不进 `just check`；只在「准备提交」这一刻手动跑一次：
#   just dup-check                     # 整个工作区
#   just dup-check crates/web docs/    # 只查这几处
# 判据是 blob SHA——169 个文件逐字节相同的重复提交，只有它能拦下。
# 迁自 scripts/dup-check.py（274 行）；与 python 版的唯一差异是 usage 首行，
# 对账口径与「照搬不修」的两处见 D151。
dup-check *PATHS:
    cargo run -q -p assay-gates -- dup-check {{PATHS}}

# 标 done 前的人工核查：这项 W0xx 的前端模块到底有没有人按限定路径引用。
# 不进 `just check`：它分不清「CSS 守卫模块（零 Rust 引用是设计意图）」与「组件未接线
# （零引用是缺陷）」，硬接进闸门会天天误报（见 docs/bugfix/008）。退出码恒 0，只出报告。
#   just probe-wiring                      # 扫全部任务，分两轨
#   just probe-wiring --only W034          # 只看某几项
#   just probe-wiring --explain            # 打命中行，确认判据本身没错
#   just probe-wiring --artifact --dist ../crates/web/dist
#       # 第二层：去 wasm 字节里搜该模块独有的 CSS 类名（worktree 里没有 dist，产物不入库）
# 迁自 scripts/probe-wiring.py（299 行）；判据逐字同，差异与退 2 路径见 D153。
probe-wiring *ARGS:
    cargo run -q -p assay-gates -- probe-wiring {{ARGS}}

# 术语门禁：「榜单 / 排名 / 打分 / 评分」不许出现在代码字符串与四份对外文档里。
# 定位就一句话——对照，不是判断；出现这几个词，后面写多少「不评好坏」都救不回来。
# 只扫读得到的东西：注释、mod tests、历史文档不算；词前最后一条边界之后的「不」放过。
# 迁自 scripts/check-terms.py；判据里两处反直觉的地方与「门禁扫到自己」的处置见 D134。
check-terms:
    cargo run -q -p assay-gates -- check-terms

# 负向自测：字符串里的词必须抓到；注释 / 测试代码 / 否定句 / 干净文档必须放过。
check-terms-selftest:
    cargo run -q -p assay-gates -- check-terms --selftest

# 文档死链：相对路径目标不存在、#锚点在本文件或目标 .md 里不存在。
# 只查相对链接与锚点；外链、代码块内、行内反引号内都不算。
# 迁自 scripts/check-links.py；slug 的 Unicode 保留判据、`--` 塌缩后的行号坐标、「根写错退 2」
# 这三处的口径与对账法见 D135。
check-links:
    cargo run -q -p assay-gates -- check-links

# 负向自测：9 份样本文件 17 条报错逐字对上（真值取自原 python 实测），24 条反例不误报，空树不凭空判出文件。
check-links-selftest:
    cargo run -q -p assay-gates -- check-links --selftest

# 政策调研笔记的凭据：清单 ↔ 磁盘快照 ↔ 笔记引用三方一致。
# 不联网（只核已落盘的东西自洽），所以能进 gates；抓取要联网，由
# `python3 scripts/fetch-audit-sources.py` 负责，不进门禁。
# 迁自 scripts/check-audit-sources.py：URL 字符类、报错文案与错误顺序都是判据本体，
# 四层对账（真树 / 25 棵变异树 / --selftest / 5 棵形状差）与「docstring 谎报退出码 2」见 D149。
check-audit-sources:
    cargo run -q -p assay-gates -- check-audit-sources

# 自测：8 组样本（干净 + 七类破坏），两侧文案逐字对上原 python 实测，不碰真产物。
check-audit-sources-selftest:
    cargo run -q -p assay-gates -- check-audit-sources --selftest

# 中文写作的四条字面规则（千分位 / 单位空格 / 全半角标点 / 字间空格），见 docs/WRITING_STYLE_ZH.md。
# 迁自 scripts/check-style.py：`\d` 认整个 Nd 类、列号按码点、豁免行号用 splitlines 口径
# 这三处与 Rust 直觉相反，手写匹配器与对账法见 D145。
# 先自测（14 组样本：四条抓得住、代码与 ID 不误伤），再扫全仓文档。
check-style-selftest:
    cargo run -q -p assay-gates -- check-style --selftest

check-style:
    cargo run -q -p assay-gates -- check-style

# 文档里让人敲的选项/子命令，CLI 里必须真的有，而且得属于那条子命令。
# 反方向只有「子命令没人提」判红（just 配方算覆盖）；选项级只提示不计错。
# 只统计「这一行确实在调 assay」的选项——cargo/git 的参数不算 CLI 漂移。
# 迁自 scripts/check-help-docs.py：九条模式原样搬进 rxmin（为此补了 `\w` `\b` 与正向前瞻），
# 四层对账（真实树 / 变异树 / 形状差 / 自测）与三处 `\w` 判据的合并见 D148。
check-help-docs:
    cargo run -q -p assay-gates -- check-help-docs

# 负向自测：四类破法（幽灵选项 / 幽灵子命令 / 选项错位 / 命令没人提）都会红。
# 在假帮助与假文档上跑，不编译、不依赖二进制，亚秒级。
check-help-docs-selftest:
    cargo run -q -p assay-gates -- check-help-docs --selftest

# 中间跑批目录清理：默认只打印清单，--yes 才真删，--keep 点名保留正式产物。
# 用法：just clean-out --keep out-hzdata-20261204
clean-out *ARGS:
    ./scripts/clean-out.sh {{ARGS}}

# 清理脚本自身的负向自测：dry-run 不动手 / --yes 只删 out-* / keep 生效 / 缺参数会拒。
# 在临时目录里造样本，不碰真实产物。
clean-out-selftest:
    ./scripts/clean-out.sh --selftest

# unsafe 与 lint allow 的登记表：零容忍不许有影子例外。
# 双向闭包：源码里有但没登记的会红，登记了但源码删了的也会红（防止表变成陈年垃圾）。
# 当前真实状态是 0 条；空表要能被信任，靠的是 --selftest 每次都证明规则会红。
check-unsafe:
    ./scripts/check-unsafe.sh --selftest
    ./scripts/check-unsafe.sh

# PR 的 base 必须是开发主干。本仓库有两条线（开发主干 refactor/raw-table / 部署边界 main），
# 两者都没有分支保护，而单人仓库里保护也挡不住 owner——「PR 合错分支」只能靠这道门禁挡。
# 只在 CI 的 pull_request 上有效：本地没有「这个 PR 要合到哪」这个事实，实跑就是跳过，
# 判定逻辑的可信度由 --selftest 的 4 组非法输入提供。
check-pr-target:
    ./scripts/check-pr-target.sh --selftest
    ./scripts/check-pr-target.sh

# PR 正文必须先说清「目标 / 路径 / 通过标准」：模板的说明在 HTML 注释里，原样提交会红。
# 本地没有正文这个事实，实跑只查模板（缺段就红）；判定逻辑由 --selftest 的 16 组样本提供，
# 真跑在 CI 的 pr-body job 里——正文只在 GitHub 上，本地永远拿不到。
check-pr-body:
    cargo run -q -p assay-gates -- check-pr-body --selftest
    cargo run -q -p assay-gates -- check-pr-body

# 合并前置：CI 没全绿就不许合。`gh pr merge` 只看冲突面、不看 checks，
# 于是「带着红合入」在单人仓库里是默认行为（#281 就是这样把 check-terms 的红
# 带进主干的）。这里是本地门禁；真正的把关是在合之前手动跑一次 `just pr-ready N`。
# 不进 `gates`：它需要 PR 号与网络，`just check` 里没有「合哪个 PR」这个事实。
pr-ready NUMBER:
    ./scripts/merge-guard.sh --pr {{NUMBER}}

# 负向自测：FAILURE / CANCELLED / 还在跑 / 一个 check 都没有 / 冲突 / 草稿 / base 选错，
# 七类都必须拦下；干净 PR 不许误杀。
merge-guard-selftest:
    ./scripts/merge-guard.sh --selftest

# 合入后核验：部署边界顶端那个提交，必须有一轮跑完且结论 success 的 ci push run。
# 为什么不进 `gates`：它要 gh 登录与网络，而 `just check` 里没有「看哪条线的顶端」这个事实——
# 合之前的那一关是 merge-guard，合之后的这一问是它（见 D113）。
check-main *ARGS:
    ./scripts/check-main-green.sh {{ARGS}}

# 负向自测：没问过（没有 run）/ 没跑完（queued、cancelled）/ 没跑过（没有判定 job）
# 都必须拦下；干净轮与「判定 skipped 的纯文档轮」不许误杀。
check-main-selftest:
    ./scripts/check-main-green.sh --selftest

# 合并：先过门禁，再合。只走 `gh pr merge` 等于没门禁——它不看 checks。
merge-pr NUMBER:
    ./scripts/merge-guard.sh --pr {{NUMBER}}
    gh pr merge {{NUMBER}} --squash --delete-branch

# README 里让人敲的命令，逐条真的执行（能离线跑的那些）。
# 跑不了的外网/慢/写正式产物的，逐条打印 SKIP 理由——不静默跳过。
# 门禁自己在临时目录里跑，--out 全部重定向，绝不写仓库。
check-readme:
    ./scripts/check-readme-commands.sh

# 这条门禁的负向自测：坏子命令 / 只剩 SKIP / 块内后半段出错，三种都必须红。
check-readme-selftest:
    ./scripts/check-readme-commands.sh --selftest

# `check --json` 的契约：stdout 是一个 JSON 文档，每阶段一条事件。
# 破了这条，编排方 json.loads(stdout) 会失败在「这次体检过没过」这个最要紧的问题上。
check-cli-json:
    bash scripts/check-cli-json.sh

# 负向自测：前面多一行人话 / 阶段缺 errors / 失败无人认领，三种都必须红。
check-cli-json-selftest:
    bash scripts/check-cli-json.sh --selftest

# 本地性能基准（可选，不进 check / CI）：先 --save 存基线，改动后 --check 比中位数。
# 毫秒级负载在 CI 上会随机抖动，所以这是本机自比工具，详见 docs/PERF_BASELINE.md。
bench *ARGS:
    bash scripts/bench-local.sh {{ARGS}}

# 无障碍复查（axe-core + WCAG 2.1 A/AA，八个视图）
# 不进 `check`（本地全量门禁只跑不依赖浏览器的部分），但 **CI 的 wasm job 会跑**。
# 改前端结构（地标 / 标题层级 / 表单控件）之后本地也跑一次，别等 CI 告诉你。
a11y *ARGS:
    bash scripts/a11y.sh {{ARGS}}

# 断网全链演练：把「会场没网」当既定场景跑一遍并留档（日志在 target/offline-rehearsal）。
# A 段：fixture 从零体检（不需要网络）；B 段：用既有快照打包 + 验包。
# 断网**不能**重新抓证据——这一条会写在结论里，不含糊成「全部能跑」。
offline-rehearsal *ARGS:
    ./scripts/offline-rehearsal.sh {{ARGS}}

# 断网演练的自测：先证明死代理真的挡住了出网（挡不住的「断网演练」是自欺）。
offline-selftest:
    ./scripts/offline-rehearsal.sh --selftest

# wasm 断网构建：trunk 的工具下载管不到 cargo 的 --offline，所以把代理指到死端口再建。
# 用法：just wasm-offline（约 20s） / just wasm-offline --compare（联网+断网各一次，比产物指纹）
wasm-offline *ARGS:
    ./scripts/build-wasm-offline.sh {{ARGS}}

# wasm 离线构建的自测：版本一致过 / 工具版本旧了红 / 没装工具给安装命令。
# 只查版本，不构建，进 just check。
wasm-offline-selftest:
    ./scripts/build-wasm-offline.sh --selftest

# 390px 窄屏回归：八个视图逐页截图并断言无横向溢出（溢出退出 1）。
# 不进 `check`（要浏览器），但 **CI 的 wasm job 会跑**。跑前先 `just web`。
# --selftest 是门禁负向自测：造一个 2000px 宽的页面，证明它真的会红。
ui-shots *ARGS:
    bash scripts/ui-shots.sh {{ARGS}}

# 200% 文字：八视图 × 两模式（字号 ×2 / 视口折半 + 2 倍像素比），判重叠、横向溢出、
# 文字被截。前两道视觉门都假定字号是 15px，字放大一倍后容器写死的高度、并排挤着的
# 标题与数字、ellipsis 兜着的长串才是出事的地方。进 `check`（实测 20s）。跑前先 `just web`；
# --selftest 给三条判据各造一个假例（固定高度截断 / 负外边距重叠 / 不换行溢出），
# 外加一个省略号截断的警告例和一个干净页做正向对照——「永远红」的门禁也一样没用。
ui-zoom *ARGS:
    bash scripts/ui-zoom.sh {{ARGS}}

# 双主题矩阵：八视图 × 亮/暗两套逐条判「对比度 / 主题生效 / 深色里还留着浅色硬编码」。
# 主题是两套皮肤——一套里量到的对比度不能替另一套作保，一条只在亮色下成立的令牌同样
# 不能。进 `check`（20 秒，要无头 Chrome 与构建好的 dist）。跑前先 `just web`。
# --selftest 给三条判据各造一个假例（浅灰字压白底 / 有 data-theme 没深色块 / 字色抄亮色值），
# 外加一个干净页做正向对照——「永远红」的门禁也一样没用。
ui-theme *ARGS:
    bash scripts/ui-theme.sh {{ARGS}}

# 打印产出校验：八视图 × 亮暗各打一份 PDF，逐条判「控件没上纸 / 白底黑字 /
# 折叠全展开 / 外链印 URL / 宽表没截断」。要 poppler（pdftotext / pdftoppm）。
# 进 `check`（实测 48s，是本地最慢的一道），CI 的 wasm job 也跑。
ui-print *ARGS:
    bash scripts/ui-print.sh {{ARGS}}

# 桌面布局几何回归：1280px 视口把八个视图关键元素的盒模型量成数字，与基线逐项比。
# 进 `check`（三档合计实测 27s，要浏览器 + 构建好的 dist），CI 的 wasm job 也跑。
# 跑前先 `just web`。
# 它管 `ui-shots` 看不见的那一类：不溢出、不报错、截图「看着差不多」，
# 但 max-width / 字号 / 内边距 / 行高 / 圆角被顺手改掉了。
# 判定半边（行 → JSON → 差异）在 `crates/gates/src/uigeom.rs`（原先是
# `scripts/ui-geom-diff.py`，见 D152）；这道 recipe 里 grep 不到 `cargo run -p assay-gates`
# 是因为 shell 还要起浏览器与静态服务器，真正的调用在 `scripts/ui-geom.sh` 里。
# 改对了要前进基线：just ui-geom --update（并在提交里说明为什么）。
ui-geom *ARGS:
    bash scripts/ui-geom.sh {{ARGS}}

# 真人走查：无头 Chrome 逐条点击真实入口（搜索 / 筛选 / 翻页 / 三种详情 / 上传自己的数据）
# 进 `check`（实测 5.7s，要无头 Chrome 与构建好的 dist），CI 的 wasm job 构建完 dist 后也跑一遍。
# 本地：just web && just verify-ui；连线上一起验：just verify-ui -- --live；
# --selftest 是门禁的负向自测（CI 里先跑它）。
verify-ui *ARGS:
    bash scripts/verify-ui.sh {{ARGS}}

# 纯键盘全流程：全程不碰鼠标，只用 Tab / Shift+Tab / Enter / Esc 走完
# 目录 → 详情 → 返回，每一步断言 activeElement。`verify-ui` 的每一条都是 `el.click()`，
# 那是指针事件，键盘路径断了它照旧全绿。
# 键位从 shortcuts.rs 的登记表读，不在这里另抄一份。
# 进 `check`（实测 13.4s，要无头 Chrome 与构建好的 dist），CI 的 wasm job 也跑。
# 跑前先 `just web`。
# --selftest 是门禁的负向自测：抹掉页面里的 tabindex，焦点落不到详情页的结论段，必须判红。
verify-ui-keys *ARGS:
    bash scripts/verify-ui-keys.sh {{ARGS}}

# 断网壳实测：装一次站点 → 503 断网重载 → 关监听断网重载，两段都必须仍能打开、
# 且明确标着「离线 · 存档，不是新数据」。离线是既定场景，但离线能不能开只有这里验。
# 不进 `check`（要浏览器 + 构建好的 dist），但 **CI 的 wasm job 会跑**。跑前先 `just web`。
# --selftest 是门禁的负向自测：站点里删掉 sw.js，必须判红。
verify-offline *ARGS:
    bash scripts/verify-offline.sh {{ARGS}}

# 1) 全量体检（真实网络，约 12 分钟；limit=0 表示全部）
audit threads="8" limit="0":
    cargo run --release -p assay -- --out {{out}} audit --threads {{threads}} --limit {{limit}}

# 2) 聚合榜单
report:
    cargo run --release -p assay -- --out {{out}} report

# 2b) 跑批历史：把这一轮的指标追加进 history/summary.json（同日重跑会替换，不重复画点）
#     日期取 {{out}}/run.json；没有 run.json（如补跑旧快照）就显式传：
#       just history 2026-11-14
history date="":
    cargo run --release -p assay -- --out {{out}} history {{ if date != "" { "--date " + date } else { "" } }}

# 检查项清单：阈值 / 权重 / 本批命中数（尺子本身也公开）
checks:
    cargo run --release -p assay -- --out {{out}} checks

# 确权预检卡与合规自查表：只列机器可验的事实与留白项，不打分、不给结论。
# 必须排在 export 之前——导出读它写进 data.json，页面在检查项页底部照印。
provenance:
    cargo run --release -p assay -- --out {{out}} provenance

# AI 解读评测台：拿已有解读文本，用生产的同一把尺子重判（不调模型、不触网）。
# 刻意不进 `check` 门禁：通过率随模型/提示词/样本批次变化，设硬阈值只会制造假红。
# 加 --json 供脚本消费：just eval-json
eval:
    cargo run --release -p assay -- --out {{out}} eval

eval-json:
    cargo run --release -p assay -- --out {{out}} eval --json

# 周度漂移对比：拿基线比本轮 summary.json（0 正常 / 1 漂移 / 2 跑批不可信）
drift:
    cargo run --release -p assay -- drift --current {{out}}/summary.json

# 审计包：打成可交付单文件。包内自带 VERIFY.md 与 shasum 清单，
# 对方解压后一条 `shasum -a 256 -c MANIFEST.sha256` 就能验，不需要装我们任何东西。
# 用法：just pack 2026-11-18 [commit] [gpg-key]
# 第三个参数给了就对该包做 detached 签名，产物是同目录的 `<包>.asc`；
# 不给就在包内明写「未签发」——哈希只证明没被改，不证明谁给的。
pack date commit="" sign="":
    cargo run --release -p assay -- --out {{out}} pack --captured-at {{date}} {{ if commit != "" { "--commit " + commit } else { "" } }} {{ if sign != "" { "--sign " + sign } else { "" } }}

# 周度巡检：全量体检 + 漂移判定（只预览，不写基线；写基线由 CI 的 PR 完成）
audit-weekly: (audit "8" "0")
    cargo run --release -p assay -- drift --current {{out}}/summary.json || true

# 3) 解释层：模型写人话，数字必须过护栏
explain top="500" threads="4":
    cargo run --release -p assay -- --out {{out}} explain --top {{top}} --threads {{threads}}

# 3b) 只验配置：端点 / 模型 / key / 代理，一条命令
probe:
    cargo run --release -p assay -- --out {{out}} explain --probe

# 4) 证据包：落盘接口原始响应并算哈希
evidence top="100" threads="4":
    cargo run --release -p assay -- --out {{out}} evidence --top {{top}} --threads {{threads}}

# 5) 生成 Lean 定理并跑内核
prove top="100":
    cargo run --release -p assay -- --out {{out}} prove --top {{top}}

# 6) 单数据集报告（前 N 名 → Markdown，随站点发布）
# evidence_dir 默认 web/evidence：重生成入库的那 500 份报告必须用入库证据，
# out-full/evidence 只有 11-14 的 100 份，拿它生成会让报告全丢哈希段，verify-reports 会红。
# 但 smoke 这类「本批自洽」的流程必须显式传本批的 <out>/evidence——
# 否则报告哈希指向冻结批次，verify-reports 同样会红（0/5 实测，2026-12-06）。
reports top="100" dest="web/reports" evidence_dir="web/evidence":
    cargo run --release -p assay -- --out {{out}} reports --top {{top}} --dest {{dest}} --evidence-dir {{evidence_dir}} --no-explain

# 7) 导出静态站数据（history 会被嵌进 data.json，前端据此画曲线）
export limit="500" dest="web/data.json" history="history/summary.json":
    cargo run --release -p assay -- --out {{out}} export --limit {{limit}} --dest {{dest}} --history {{history}}

# 7b) 数据分层：data.json 之外再产 index.json（全量）+ shards/（详情分片）
#     实测全量：index 7.3MB / shards 12MB（24 片，每片约 500KB）
#     —— 解决「初次加载全量详情」，但解决不了「历史累积进 git」，那是后端的事
export-split limit="500" dest="web/data.json" shards="24":
    cargo run --release -p assay -- --out {{out}} export --limit {{limit}} --dest {{dest}} --split --shards {{shards}}

# 7c) 独立字段基准：外部 CSV 字段清单 vs 证据里的样例表头（旁路，不改判定内核）
#     CSV 路径需显式传入——它是赛事目录的导出，不进仓库。
field-baseline csv out output="":
    cargo run --release -q -p assay -- field-baseline --csv {{csv}} --out {{out}} {{ if output == "" { "" } else { "--output " + output } }}

# 8) 构建 WASM 前端（trunk → crates/web/dist）
web:
    cd crates/web && trunk build --release

# 9) 查询后端（只读）。先起库：docker compose up -d db
#    证据仍是静态对象，这个服务只存索引，可随时清库重建。
api:
    cargo run -p assay-api

# 10) 把一次跑批灌进查询库（幂等，同一天重跑会覆盖）
#     用法：just api-ingest 2026-11-18          默认读 out-full
#           just api-ingest 2026-11-18 out-full
api-ingest date out="out-full":
    cargo run -p assay-api -- ingest --out {{out}} --captured-at {{date}}

# 查询后端真库端到端：自带临时 Postgres（独立端口，不动 5432），
# 灌库 → 起服务 → 验 12 项端点 → 自动清理。需要本机有 postgres 工具与 release 构建。
api-e2e:
    bash scripts/api-e2e.sh

# 全流水线：体检 → 榜单 → 历史 → 解释 → 证据 → 证明 → 报告 → 确权/合规 → 导出 → 产物清单 → 前端
# 清单必须排在导出/报告之后：它登记的是那些步骤的产物。
all: audit report history explain evidence prove reports provenance export bundle web
    echo "完成：just serve 预览"

# 小样本端到端自检（不覆盖正式产物）
# out 是位置参数，换目录重复跑用 `just smoke out-smoke-2`——别写 `just smoke out=xxx`：
# 本 Justfile 已有全局 out 变量，那样会展开成 `out=xxx` 双层前缀（2026-12-06 实测）。
# audit 拒绝在已有 done.txt 的目录上续跑，防的是拿旧 items 算新结论。
# reports 必须传本批的 {{out}}/evidence（默认那个 web/evidence 是冻结批次，哈希会对不上）。
smoke out="out-smoke":
    just out={{out}} audit 8 200
    just out={{out}} report
    just out={{out}} explain 3 2
    just out={{out}} evidence 5 2
    just out={{out}} prove 5
    just out={{out}} reports 5 {{out}}/reports {{out}}/evidence
    just out={{out}} export 50 {{out}}/data.json
    # 闭环：报告里印的哈希必须等于本批证据；这一步漏掉，前面 0/5 也不会被发现
    cargo run --release -q -p assay -- verify-reports {{out}}/data.json {{out}}/reports {{out}}/evidence
    echo "smoke 通过：{{out}}/ 下有榜单、解读、证据、证明、报告、前端数据，报告哈希逐份自洽"

# 篡改演示：改一位数字，让内核当场拒绝
# 优先 {{out}}/TopProofs.lean；没跑过整批时退回 web/TopProofs.lean——那是线上冻结的
# 4,970 条定理，评委在页面上看到的就是它。回退要在屏幕上说出来：台上不能演错文件。
tamper:
    @proof="{{out}}/TopProofs.lean"; \
    if [ ! -f "$proof" ]; then proof="web/TopProofs.lean"; echo "（{{out}} 下没有证明，改用线上冻结版 $proof）"; fi; \
    cargo run --release -p assay -- tamper --file "$proof"

# 本地预览（Rust 静态服务）
serve port="8080":
    cargo run --release -p assay -- serve --dir crates/web/dist --port {{port}}
