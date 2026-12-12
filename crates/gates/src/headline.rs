//! `check-headline` —— 头条数机核：文档里说「现在有多少」的那些数，必须等于当前产物的实测值。
//!
//! 迁自 `scripts/check-headline.py`（D146）。为什么需要它：2026-12-08 那轮对外材料对齐，
//! 靠人肉逐份读 `web/data.json` 才对出来（24,322→24,397、9,714→10,767、73,235→74,549、
//! 1,484→1,504、25,224→26,256）。`check-claims` 只核 `docs/SUBMISSION.md` 一份的**出处标注**，
//! `check-doc-facts` 只钉版本号与快照日期——首页那批大数散在二十多份文档与三张 SVG 里，
//! 换批次或并进来一个碰代码的 PR 之后，漏改任何一处都不会让门禁红。漏掉的后果不是
//! 「数字旧了」，是「读者怀疑全部」：一个数对不上，其余几十个一起失信。
//!
//! 四类判据，都可机器判：
//!
//! 1. **真源（facts）**：每个数当场从指定的 root 算，不抄进代码——产物取 `web/data.json`
//!    （summary + checks[].hits + mismatchKinds）、`web/TopProofs.lean`、`web/manifest.json`、
//!    `web/reports`、`web/evidence`、`docs/ARTIFACT_FACTS.json`；工程规模取 `crates/**.rs`
//!    的行数与文件数、`Justfile` 的 `gates` 清单、`crates/cli` 的 `Command` 枚举、
//!    `router.rs` 的 `Route` 枚举、`crates/core/src/lib.rs` 的 `pub mod`。
//!    **没有一条真源是硬编码的字面量**——写死真值等于把文档抄第二遍，抄的那份又会自己变旧。
//! 2. **锚点（ANCHORS）**：按文件写「这句话必须出现，且命名组里的数必须等于真源」。
//!    锚点在文件里一条都匹配不上也算红（`锚点丢失`）：只判「匹配到的要相等」，
//!    那么把整句删掉就等于通过，而被删掉的那份文档恰好不再被核。
//! 3. **通用单位词（GLOBALS）**：`条定理` / `条门禁` / `个测试用例` 这类上下文唯一的说法，
//!    范围内文档一律判，不逐处写锚点。新写一句话就自动被核。
//! 4. **口径等式（invariants）**：AGENTS.md 声明的关系在这里复核——报告数 == 证据数、
//!    证明 ⊆ 证据、`no-preview + preview-header-only == audited − withPreview`、
//!    `schemaMismatch == 列数不一致 + 字段集合不一致 + 仅命名不一致`、合计行数 == 各 crate 之和。
//!    等式比逐个核对更能暴露**算错的那一项**。
//!
//! 写法上的两个约定：
//!
//! - **确实要留在文档里的旧值**（历史批次实测、事故教学里那两个错数）在同一行加
//!   `<!--headline-ok: 理由-->`，理由非空且不少于 4 个字符才算放行。
//!   否则等于给任意数字开后门。
//! - 范围只含**对外口径文档**（[`SCOPE`]）。`docs/archive/`、`docs/bugfix/`、`docs/audit/`、
//!   `docs/DECISIONS.md`、`docs/HISTORY.md`、`docs/REUSE.md`、`CHANGELOG.md` 不进范围：
//!   它们是「写下那一刻的实测记录」，越旧越该保持原样，改它们才是造假。
//!
//! ## 从 python 搬过来时必须照搬的六件事
//!
//! 1. **模式原样保留**（`{NUM}` 由 [`NUM`] 展开），引擎是 [`crate::rxmin`]：一百多条模式
//!    各手写一份匹配器，判据与原模式之间就再也看不出对应关系，而这道门禁的价值恰恰是
//!    「锚点逐字钉住那句话」。
//! 2. **锚点零匹配判红**，不是「没匹配到就跳过」。
//! 3. **`covered` 区间屏蔽**：锚点已经逐字判过的区间，通用单位词不在同一位置重判一次。
//!    没这层屏蔽，`671 条定理 PASS`（另一个批次的真数）会被「N 条定理」拉去和浙江批对。
//! 4. **`buckets` 按位置归堆**：同一行常同时被锚点、通用单位词、RETIRED 三层命中，
//!    「N 处不合格」必须数的是位置，否则一句旧话报三条。
//! 5. **`headline-ok` 的理由按码点数算长度**（python 的 `len`），不是字节数。
//! 6. **退出码 0 / 1 / 2 分开**：缺产物（2）绝不与数字写错（1）合并计数——混在一起，
//!    读的人会以为文档在撒谎，而真正该做的是先出产物。
//!
//! ## 与 python 刻意不同的三处（都登记在 D146）
//!
//! - 真源读不到 / 形状不对时，本实现一律退 2 并给出一句话；python 的 `--facts` 只接
//!   `EnvError`，形状不对会抛 traceback（退 1）。两侧都非零，方向一致。
//! - `--root` 缺省取 cwd（与 `assay-gates` 其余子命令同），python 取脚本所在仓库根。
//! - 行号与列号走 [`crate::pyscan::Newlines`]，与 `check-style` 共用同一张换行表。

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use crate::json_min::{self, Json};
use crate::pyscan::{py_lstrip, py_read_text, py_read_text_lossy, py_split, Newlines};
use crate::rxmin::{escape_literal, Flags, Regex};

/// 参与机核的文档（对外口径）。范围外的文档写什么数字，本门禁看不见。
const SCOPE: [&str; 18] = [
    "README.md",
    "PROGRESS.md",
    "ROADMAP.md",
    "DESIGN.md",
    "AGENTS.md",
    "docs/highlights.md",
    "docs/highlights.svg",
    "docs/architecture.svg",
    "docs/architecture-modules.svg",
    "docs/ARCHITECTURE.md",
    "docs/BOUNDARIES_ZH.md",
    "docs/CAPABILITIES_ZH.md",
    "docs/DEMO_DAY_CARD_ZH.md",
    "docs/QA_POSITIONING_ZH.md",
    "docs/START_HERE_ZH.md",
    "docs/TEAM_DAY_ONE.md",
    "docs/PRODUCT_DEFINITION_ZH.md",
    "docs/RELEASE_CHECKLIST.md",
];

/// 同行放行标注；理由少于 4 个字符不算理由。
const OK_PATTERN: &str = r"<!--\s*headline-ok\s*:\s*(\S.*?)\s*-->";

/// 带千分位的计数（`24,397`）或不带的（`680`）。
const NUM: &str = r"\d[\d,]*";

/// 锚点：(文件, 模式)。命名组名即真源键；同一个键在一行里出现多次时用 `<key><序号>`，
/// 由 [`GROUP_ALIAS`] 折回真键。匹配到的文本必须等于实测值。
const ANCHORS: &[(&str, &str)] = &[
    // --- README.md：首页与工程规模 ---
    (
        "README.md",
        r"给浙江 (?P<audited>{NUM}) 个数据集做了一次测评",
    ),
    ("README.md", r"平台已增至 (?P<audited2>{NUM}) 条"),
    (
        "README.md",
        r"(?P<audited3>{NUM}) 体检 / (?P<lag90>{NUM}) 超 90 天未更新 / (?P<schema>{NUM}) 声明不符",
    ),
    ("README.md", r"读成「(?P<audited4>{NUM}) 条都验过了」"),
    (
        "README.md",
        r"\| \*\*(?P<audited5>{NUM})\*\* \| 纳入体检的数据集",
    ),
    (
        "README.md",
        r"\| \*\*(?P<lag902>{NUM})\*\*（(?P<lag90_pct>[\d.]+%)）",
    ),
    (
        "README.md",
        r"另有 \*\*(?P<all_empty>{NUM})\*\* 个数据集存在",
    ),
    (
        "README.md",
        r"列数不一致 \*\*(?P<mm_count4>{NUM})\*\* \+ 字段集合对不上 \*\*(?P<mm_field3>{NUM})\*\*",
    ),
    (
        "README.md",
        r"所以合在一处报、不单列一个更好看的数，这次 (?P<mm_naming3>{NUM}) 条",
    ),
    ("README.md", r"数据层 (?P<theorems>{NUM}) 条定理"),
    (
        "README.md",
        r"六个 crate 共 (?P<loc>{NUM}) 行、(?P<files>{NUM}) 个文件",
    ),
    ("README.md", r"其中前端 (?P<loc_web>{NUM}) 行"),
    ("README.md", r"(?P<tests>{NUM}) 条测试"),
    ("README.md", r"(?P<gates>{NUM}) 条门禁"),
    (
        "README.md",
        r"页面只露出 (?P<views>{NUM}) 个视图，但仓库里有 (?P<mods_core>{NUM}) 个 core 模块、(?P<cli_cmds>{NUM}) 个 CLI 子命令",
    ),
    (
        "README.md",
        r"(?P<cli_cmds2>{NUM}) 个命令分五组、(?P<mods_core2>{NUM}) 个模块分四层",
    ),
    (
        "README.md",
        r"证据 (?P<evidence>{NUM}) 份（目录里每一条都能点开自己重算），证明 (?P<proofs>{NUM}) 个",
    ),
    ("README.md", r"完成：(?P<audited6>{NUM}) 个数据集"),
    (
        "README.md",
        r"完成：(?P<evidence2>{NUM}) 名里 (?P<proofs2>{NUM}) 个可证数据集、(?P<theorems2>{NUM}) 条定理",
    ),
    ("README.md", r"完成：(?P<reports>{NUM}) 份 Markdown"),
    ("README.md", r"完成：\*\*(?P<explain>{NUM}) 条\*\*解读"),
    ("README.md", r"的全量体检（(?P<audited7>{NUM}) 条）"),
    ("README.md", r"\| (?P<audited8>{NUM}) 条体检明细"),
    (
        "README.md",
        r"\| (?P<theorems3>{NUM}) 条定理（(?P<proofs3>{NUM}) 个数据集）",
    ),
    ("README.md", r"前端数据（(?P<data_rows>{NUM}) 条明细）"),
    // --- docs/highlights.md：亮点页 ---
    (
        "docs/highlights.md",
        r"### 数据层：(?P<theorems4>{NUM}) 条定理",
    ),
    (
        "docs/highlights.md",
        r"\| `judge` \| (?P<loc_judge>{NUM}) \|",
    ),
    (
        "docs/highlights.md",
        r"\| `core` \| (?P<loc_core>{NUM}) \| (?P<mods_core3>{NUM}) 个模块",
    ),
    ("docs/highlights.md", r"\| `cli` \| (?P<loc_cli>{NUM}) \|"),
    ("docs/highlights.md", r"\| `api` \| (?P<loc_api>{NUM}) \|"),
    ("docs/highlights.md", r"\| `web` \| (?P<loc_web2>{NUM}) \|"),
    (
        "docs/highlights.md",
        r"\| `gates` \| (?P<loc_gates>{NUM}) \|",
    ),
    (
        "docs/highlights.md",
        r"合计 \*\*(?P<loc2>{NUM}) 行、(?P<files2>{NUM}) 个文件\*\*",
    ),
    (
        "docs/highlights.md",
        r"\*\*(?P<tests2>{NUM}) 条测试、(?P<gates2>{NUM}) 条门禁\*\*",
    ),
    (
        "docs/highlights.md",
        r"(?P<audited9>{NUM}) 条目录跑批 \+ (?P<evidence3>{NUM}) 份证据重算",
    ),
    (
        "docs/highlights.md",
        r"WASM，(?P<loc3>{NUM}) 行、(?P<tests3>{NUM}) 条测试",
    ),
    (
        "docs/highlights.md",
        r"xargs -0 wc -l \| tail -1   # (?P<loc4>{NUM})",
    ),
    (
        "docs/highlights.md",
        r"find crates -name '\*\.rs' \| wc -l\s+# (?P<files3>{NUM})",
    ),
    ("docs/highlights.md", r"grep -c '::'   # (?P<tests4>{NUM})"),
    (
        "docs/highlights.md",
        r"TopProofs\.lean  +# (?P<theorems5>{NUM})",
    ),
    (
        "docs/highlights.md",
        r"——(?P<audited10>{NUM}) 条目录全景 \+ (?P<evidence4>{NUM}) 条样例级深检",
    ),
    // --- docs/highlights.svg：亮点图（文字埋在 <text> 里，锚点靠相邻的句子）---
    (
        "docs/highlights.svg",
        r">(?P<loc5>{NUM})</text>\s*<text[^>]*>行 Rust · (?P<files4>{NUM}) 个文件",
    ),
    (
        "docs/highlights.svg",
        r"judge (?P<loc_judge>{NUM}) · core (?P<loc_core3>{NUM}) · cli (?P<loc_cli3>{NUM}) · api (?P<loc_api3>{NUM}) · web (?P<loc_web4>{NUM}) · gates (?P<loc_gates>{NUM})",
    ),
    (
        "docs/highlights.svg",
        r"最大的一个（(?P<loc_web5>{NUM}) 行）",
    ),
    (
        "docs/highlights.svg",
        r"(?P<tests5>{NUM}) 条测试 · (?P<gates3>{NUM}) 条门禁兜底",
    ),
    (
        "docs/highlights.svg",
        r"(?P<files5>{NUM}) 个文件、(?P<tests6>{NUM}) 条测试、(?P<gates4>{NUM}) 条门禁、",
    ),
    // --- docs/BOUNDARIES_ZH.md：边界与口径 ---
    ("docs/BOUNDARIES_ZH.md", r"(?P<audited11>{NUM}) 条目录条目"),
    (
        "docs/BOUNDARIES_ZH.md",
        r"\| 规范性 \| 0101 \| 1 条 \| (?P<no_desc2>{NUM}) \|",
    ),
    (
        "docs/BOUNDARIES_ZH.md",
        r"\| 完整性 \| 02 \| 2 条 \| (?P<all_empty>{NUM}) · (?P<empty_over30>{NUM}) \|",
    ),
    (
        "docs/BOUNDARIES_ZH.md",
        r"\| 一致性 \| 04 \| 3 条 \| (?P<mm_count2>{NUM}) · (?P<mm_field>{NUM}) · (?P<mm_naming>{NUM}) \|",
    ),
    (
        "docs/BOUNDARIES_ZH.md",
        r"\| 时效性 \| 05 \| 2 条 \| (?P<stopped>{NUM}) · (?P<overdue>{NUM}) \|",
    ),
    (
        "docs/BOUNDARIES_ZH.md",
        r"\| 可访问性 \| 06 \| 2 条 \| (?P<no_preview>{NUM}) · (?P<header_only>{NUM}) \|",
    ),
    (
        "docs/BOUNDARIES_ZH.md",
        r"整列全空的字段（权重 2），本批 (?P<all_empty2>{NUM}) 条",
    ),
    (
        "docs/BOUNDARIES_ZH.md",
        r"超过 30%（阈值 `EMPTY_RATE_HIGH`），本批 (?P<empty_over302>{NUM}) 条",
    ),
    (
        "docs/BOUNDARIES_ZH.md",
        r"声明列数 ≠ 样例列数（权重 3），本批 (?P<mm_count3>{NUM}) 条",
    ),
    (
        "docs/BOUNDARIES_ZH.md",
        r"部门前缀造成的\s*（权重 3），本批 (?P<mm_field2>{NUM}) 条",
    ),
    (
        "docs/BOUNDARIES_ZH.md",
        r"「房间数」\s*（权重 1），本批 (?P<mm_naming2>{NUM}) 条",
    ),
    ("docs/BOUNDARIES_ZH.md", r"三条之和 (?P<schema2>{NUM}) 就是"),
    (
        "docs/BOUNDARIES_ZH.md",
        r"「不再更新」，权重 1），本批 (?P<stopped2>{NUM}) 条；",
    ),
    (
        "docs/BOUNDARIES_ZH.md",
        r"\*\*的更新周期仍未更新（只标注，不计分），本批 (?P<overdue2>{NUM}) 条",
    ),
    (
        "docs/BOUNDARIES_ZH.md",
        r"会让 (?P<stopped3>{NUM}) 这个数凭空变大",
    ),
    (
        "docs/BOUNDARIES_ZH.md",
        r"一行数据都没有（只标注），本批 (?P<header_only2>{NUM}) 条",
    ),
    (
        "docs/BOUNDARIES_ZH.md",
        r"(?P<no_preview2>{NUM}) \+ (?P<header_only3>{NUM}) = (?P<nosample>{NUM}) = (?P<audited12>{NUM}) − (?P<with_preview>{NUM})",
    ),
    (
        "docs/BOUNDARIES_ZH.md",
        r"可访问性两条之和 = (?P<nosample2>{NUM}) = (?P<audited13>{NUM}) − (?P<with_preview2>{NUM})",
    ),
    (
        "docs/BOUNDARIES_ZH.md",
        r"本批体检了 (?P<audited14>{NUM}) 条",
    ),
    (
        "docs/BOUNDARIES_ZH.md",
        r"`allEmptyColumnDatasets`\s*(?P<all_empty3>{NUM})、",
    ),
    (
        "docs/BOUNDARIES_ZH.md",
        r"`emptyRateOver30` (?P<empty_over303>{NUM})、",
    ),
    (
        "docs/BOUNDARIES_ZH.md",
        r"`stoppedUpdate` (?P<stopped4>{NUM})、",
    ),
    (
        "docs/BOUNDARIES_ZH.md",
        r"`claimedCycleOverdue` (?P<overdue3>{NUM})、`noDescription` (?P<no_desc3>{NUM})",
    ),
    // --- docs/CAPABILITIES_ZH.md：能力清单 ---
    (
        "docs/CAPABILITIES_ZH.md",
        r"`crates/judge`（(?P<loc_judge2>{NUM}) 行）",
    ),
    (
        "docs/CAPABILITIES_ZH.md",
        r"`crates/gates`（(?P<loc_gates2>{NUM}) 行、(?P<files_gates>{NUM}) 个文件）",
    ),
    (
        "docs/CAPABILITIES_ZH.md",
        r"`crates/core` (?P<loc_core2>{NUM}) 行",
    ),
    (
        "docs/CAPABILITIES_ZH.md",
        r"`crates/cli`（(?P<loc_cli2>{NUM}) 行）",
    ),
    (
        "docs/CAPABILITIES_ZH.md",
        r"`crates/api`（(?P<loc_api2>{NUM}) 行）",
    ),
    (
        "docs/CAPABILITIES_ZH.md",
        r"`crates/web`（(?P<loc_web3>{NUM}) 行、(?P<files_web>{NUM}) 个文件）",
    ),
    (
        "docs/CAPABILITIES_ZH.md",
        r"命令行：(?P<cli_cmds3>{NUM}) 个子命令",
    ),
    (
        "docs/CAPABILITIES_ZH.md",
        r"# (?P<cli_cmds4>{NUM}) 个子命令",
    ),
    ("docs/CAPABILITIES_ZH.md", r"本批 (?P<audited14>{NUM}) 条"),
    (
        "docs/CAPABILITIES_ZH.md",
        r"站点只露出 (?P<views2>{NUM}) 个视图，而仓库里有 (?P<mods_core4>{NUM}) 个 core 模块、(?P<mods_judge2>{NUM}) 个 judge 模块、(?P<cli_cmds5>{NUM}) 个命令",
    ),
    (
        "docs/CAPABILITIES_ZH.md",
        r"## 三、核心模块：core (?P<mods_core5>{NUM}) 个、judge",
    ),
    (
        "docs/CAPABILITIES_ZH.md",
        r"pub mod' crates/core/src/lib\.rs\s+# (?P<mods_core6>{NUM}) 个模块",
    ),
    (
        "docs/CAPABILITIES_ZH.md",
        r"pub mod' crates/judge/src/lib\.rs\s+# (?P<mods_judge>{NUM}) 个模块",
    ),
    // --- docs/architecture-modules.svg ---
    (
        "docs/architecture-modules.svg",
        r"crates/core · (?P<loc_core4>{NUM}) 行 · (?P<mods_core7>{NUM}) 个模块",
    ),
    (
        "docs/architecture-modules.svg",
        r"crates/cli · (?P<loc_cli4>{NUM}) 行",
    ),
    (
        "docs/architecture-modules.svg",
        r"crates/web · (?P<loc_web6>{NUM}) 行",
    ),
    // --- docs/DEMO_DAY_CARD_ZH.md ---
    (
        "docs/DEMO_DAY_CARD_ZH.md",
        r"(?P<audited15>{NUM})（全量）/ (?P<schema2>{NUM})（字段对不上）/ (?P<lag903>{NUM})",
    ),
    (
        "docs/DEMO_DAY_CARD_ZH.md",
        r"跑完 \*\*(?P<audited16>{NUM})\*\* 个数据集，留下 \*\*(?P<evidence5>{NUM})\*\* 份",
    ),
    (
        "docs/DEMO_DAY_CARD_ZH.md",
        r"\*\*(?P<theorems6>{NUM})\*\* 条定理",
    ),
    (
        "docs/DEMO_DAY_CARD_ZH.md",
        r"(?P<audited17>{NUM}) 个数据集的体检报告",
    ),
    (
        "docs/DEMO_DAY_CARD_ZH.md",
        r"(?P<evidence6>{NUM}) 份原始响应证据 \+ (?P<proofs4>{NUM}) 个数据集的\s*(?P<theorems7>{NUM}) 条定理",
    ),
    (
        "docs/DEMO_DAY_CARD_ZH.md",
        r"未出证的 (?P<unproven>{NUM}) 条",
    ),
    (
        "docs/DEMO_DAY_CARD_ZH.md",
        r"目录给全貌：(?P<audited18>{NUM}) 条按问题分排序",
    ),
    (
        "docs/DEMO_DAY_CARD_ZH.md",
        r"本批 (?P<mm_ok>{NUM}) 条列数一致",
    ),
    // --- docs/QA_POSITIONING_ZH.md ---
    (
        "docs/QA_POSITIONING_ZH.md",
        r"开放平台（(?P<audited19>{NUM}) 条）",
    ),
    (
        "docs/QA_POSITIONING_ZH.md",
        r"交易所（(?P<hz_catalog>{NUM}) 条目录",
    ),
    (
        "docs/QA_POSITIONING_ZH.md",
        r"(?P<audited20>{NUM}) 条里有 (?P<schema3>{NUM}) 条声明列数",
    ),
    (
        "docs/QA_POSITIONING_ZH.md",
        r"`web/TopProofs\.lean`（(?P<theorems8>{NUM}) 条）",
    ),
    (
        "docs/QA_POSITIONING_ZH.md",
        r"内核把 (?P<theorems9>{NUM}) 条定理全过一遍",
    ),
    (
        "docs/QA_POSITIONING_ZH.md",
        r"当前 (?P<theorems10>{NUM}) 条定理覆盖 (?P<proofs5>{NUM}) 个数据集",
    ),
    (
        "docs/QA_POSITIONING_ZH.md",
        r"未出证的 (?P<unproven2>{NUM}) 条",
    ),
    (
        "docs/QA_POSITIONING_ZH.md",
        r"只有 (?P<proofs6>{NUM}) 条出定理",
    ),
    (
        "docs/QA_POSITIONING_ZH.md",
        r"(?P<audited21>{NUM}) 条按问题分排序",
    ),
    // --- PROGRESS.md / ROADMAP.md ---
    ("PROGRESS.md", r"100% \| (?P<audited22>{NUM}) 条全量"),
    (
        "PROGRESS.md",
        r"(?P<proofs7>{NUM}) 个可证数据集、(?P<theorems11>{NUM}) 条定理 PASS",
    ),
    ("PROGRESS.md", r"(?P<no_preview3>{NUM}) 条平台侧无样例"),
    ("PROGRESS.md", r"(?P<hz_catalog2>{NUM}) 条 / 239 页全量枚举"),
    (
        "PROGRESS.md",
        r"整列全空 (?P<all_empty5>{NUM}) / 说明过短 (?P<no_desc4>{NUM}) / 停更 (?P<stopped5>{NUM}) / 逾期 (?P<overdue4>{NUM}) / 空值率 >30% (?P<empty_over304>{NUM})",
    ),
    ("PROGRESS.md", r"(?P<theorems12>{NUM}) 条 / 45\.6 秒"),
    // 第二个平台那一批的定理数：真源是 `docs/ARTIFACT_FACTS.json`，不是浙江批的 `TopProofs.lean`。
    // 逐字钉住它，通用单位词就不会把这三处 `671` 误当成浙江批的旧值（见 `covered` 区间屏蔽）。
    (
        "PROGRESS.md",
        r"30 条深检、(?P<hz_theorems>{NUM}) 条定理 PASS",
    ),
    ("ROADMAP.md", r"(?P<hz_theorems2>{NUM}) 条定理 PASS"),
    ("ROADMAP.md", r"全量 (?P<audited23>{NUM}) 条确定性体检"),
    (
        "ROADMAP.md",
        r"(?P<proofs8>{NUM}) 个可证数据集 (?P<theorems13>{NUM}) 条 Lean 定理",
    ),
    ("ROADMAP.md", r"(?P<hz_catalog3>{NUM}) 条 /"),
];

/// 同键多次出现时的组名 → 真键；`None` 表示这一项交给等式判。
const GROUP_ALIAS: &[(&str, Option<&str>)] = &[
    ("audited2", Some("audited")),
    ("audited3", Some("audited")),
    ("audited4", Some("audited")),
    ("audited5", Some("audited")),
    ("audited6", Some("audited")),
    ("audited7", Some("audited")),
    ("audited8", Some("audited")),
    ("audited9", Some("audited")),
    ("audited10", Some("audited")),
    ("audited11", Some("audited")),
    ("audited12", Some("audited")),
    ("audited13", Some("audited")),
    ("audited14", Some("audited")),
    ("audited15", Some("audited")),
    ("audited16", Some("audited")),
    ("audited17", Some("audited")),
    ("audited18", Some("audited")),
    ("audited19", Some("audited")),
    ("audited20", Some("audited")),
    ("audited21", Some("audited")),
    ("audited22", Some("audited")),
    ("audited23", Some("audited")),
    ("lag902", Some("lag90")),
    ("lag903", Some("lag90")),
    ("schema2", Some("schema")),
    ("schema3", Some("schema")),
    ("all_empty2", Some("all_empty")),
    ("all_empty3", Some("all_empty")),
    ("all_empty4", Some("all_empty")),
    ("all_empty5", Some("all_empty")),
    ("no_desc4", Some("no_desc")),
    ("empty_over302", Some("empty_over30")),
    ("empty_over303", Some("empty_over30")),
    ("empty_over304", Some("empty_over30")),
    ("stopped2", Some("stopped")),
    ("stopped3", Some("stopped")),
    ("stopped4", Some("stopped")),
    ("stopped5", Some("stopped")),
    ("overdue2", Some("overdue")),
    ("overdue3", Some("overdue")),
    ("overdue4", Some("overdue")),
    ("no_preview2", Some("no_preview")),
    ("no_preview3", Some("no_preview")),
    ("header_only2", Some("header_only")),
    ("header_only3", Some("header_only")),
    ("mm_count2", Some("mm_count")),
    ("mm_count3", Some("mm_count")),
    ("mm_field2", Some("mm_field")),
    ("mm_naming2", Some("mm_naming")),
    ("mm_count4", Some("mm_count")),
    ("mm_field3", Some("mm_field")),
    ("mm_naming3", Some("mm_naming")),
    ("no_desc2", Some("no_desc")),
    ("no_desc3", Some("no_desc")),
    ("with_preview2", Some("with_preview")),
    ("theorems2", Some("theorems")),
    ("theorems3", Some("theorems")),
    ("theorems4", Some("theorems")),
    ("theorems5", Some("theorems")),
    ("theorems6", Some("theorems")),
    ("theorems7", Some("theorems")),
    ("theorems8", Some("theorems")),
    ("theorems9", Some("theorems")),
    ("theorems10", Some("theorems")),
    ("theorems11", Some("theorems")),
    ("theorems12", Some("theorems")),
    ("theorems13", Some("theorems")),
    ("proofs2", Some("proofs")),
    ("proofs3", Some("proofs")),
    ("proofs4", Some("proofs")),
    ("proofs5", Some("proofs")),
    ("proofs6", Some("proofs")),
    ("proofs7", Some("proofs")),
    ("proofs8", Some("proofs")),
    ("evidence2", Some("evidence")),
    ("evidence3", Some("evidence")),
    ("evidence4", Some("evidence")),
    ("evidence5", Some("evidence")),
    ("evidence6", Some("evidence")),
    ("explain", Some("evidence")),
    ("data_rows", Some("evidence")),
    ("reports", Some("reports")),
    ("loc2", Some("loc")),
    ("loc3", Some("loc")),
    ("loc4", Some("loc")),
    ("loc5", Some("loc")),
    ("files2", Some("files")),
    ("files3", Some("files")),
    ("files10", Some("files")),
    ("files4", Some("files")),
    ("files5", Some("files")),
    ("tests5", Some("tests")),
    ("tests6", Some("tests")),
    ("gates3", Some("gates")),
    ("gates4", Some("gates")),
    ("loc_core2", Some("loc_core")),
    ("loc_cli2", Some("loc_cli")),
    ("loc_api2", Some("loc_api")),
    ("loc_web2", Some("loc_web")),
    ("loc_web3", Some("loc_web")),
    ("loc_core3", Some("loc_core")),
    ("loc_core4", Some("loc_core")),
    ("loc_cli3", Some("loc_cli")),
    ("loc_cli4", Some("loc_cli")),
    ("loc_api3", Some("loc_api")),
    ("loc_judge2", Some("loc_judge")),
    ("loc_gates2", Some("loc_gates")),
    ("loc_web4", Some("loc_web")),
    ("loc_web5", Some("loc_web")),
    ("loc_web6", Some("loc_web")),
    ("mods_core2", Some("mods_core")),
    ("mods_core3", Some("mods_core")),
    ("mods_core4", Some("mods_core")),
    ("mods_core5", Some("mods_core")),
    ("mods_core6", Some("mods_core")),
    ("mods_core7", Some("mods_core")),
    ("mods_judge2", Some("mods_judge")),
    ("views2", Some("views")),
    ("cli_cmds2", Some("cli_cmds")),
    ("cli_cmds3", Some("cli_cmds")),
    ("cli_cmds4", Some("cli_cmds")),
    ("cli_cmds5", Some("cli_cmds")),
    ("hz_catalog2", Some("hz_catalog")),
    ("hz_catalog3", Some("hz_catalog")),
    ("hz_theorems2", Some("hz_theorems")),
    ("unproven2", Some("unproven")),
    ("gates2", Some("gates")),
    ("tests2", Some("tests")),
    ("tests3", Some("tests")),
    ("tests4", Some("tests")),
    // 等式项，交给 invariants 判。
    ("nosample", None),
    ("nosample2", None),
];

/// 派生百分比：组名 → (分子键, 分母键, 小数位)。
const PCT: &[(&str, &str, &str, usize)] = &[("lag90_pct", "lag90", "audited", 1)];

/// 通用单位词：(模式, 真源键)。上下文唯一，范围内新写一句也自动被核。
const GLOBALS: &[(&str, &str)] = &[
    (r"({NUM}) 条定理", "theorems"),
    (r"({NUM}) 条测试", "tests"),
    (r"({NUM}) 个测试用例", "tests"),
    (r"({NUM}) 个可证数据集", "proofs"),
    (r"({NUM}) 道门禁", "gates"),
    (r"({NUM}) 条门禁", "gates"),
    (r"未出证的 ({NUM}) 条", "unproven"),
];

/// 被取代的旧值：出现在范围内文档即红（同行有 headline-ok 除外）。
/// 只收「同一个事实的上一版」——历史批次的实测、事故教学里的错数不进这张表。
/// `gates` 的旧值刻意不进表：这张表按数字边界匹配、不看语境，而 `60` 在范围内有
/// 20 处与门禁数无关的命中（D60 决策编号、`60 dpi`、`60 秒`、`62→60 个文件` 的迁移
/// 实数、architecture.svg 的 `x="60"` 坐标），加进去会当场把那些位置染红。门禁数写错
/// 仍会被 GLOBALS 里「N 条门禁 / N 道门禁」那两条按语境抓住，只是报错文案不同。
const RETIRED: &[(&str, &[&str])] = &[
    ("audited", &["24,322", "24,395", "24,049"]),
    ("theorems", &["9,714", "10,731"]),
    ("tests", &["1,484", "1,494", "1,440", "1,589", "1,642"]),
    ("loc", &["73,235", "71,307", "78,291", "84,430"]),
    ("loc_web", &["41,300", "40,929", "43,740", "43,746"]),
    ("loc_core", &["25,224"]),
    ("loc_cli", &["5,495"]),
];

type Facts = BTreeMap<String, i64>;

/// `f"{int(v):,}"`。千分位只有一份实现（`json_min::group_thousands`）。
fn render(v: i64) -> String {
    json_min::group_thousands(v)
}

/// `f"{num / den * 100:.{digits}f}%"`：先做真除法再乘 100，舍入走 ties-to-even。
fn pct(num: i64, den: i64, digits: usize) -> String {
    format!(
        "{}%",
        json_min::fixed_half_even(num as f64 / den as f64 * 100.0, digits)
    )
}

fn alias_of(key: &str) -> Option<Option<&'static str>> {
    GROUP_ALIAS.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

fn pct_of(key: &str) -> Option<(&'static str, &'static str, usize)> {
    PCT.iter()
        .find(|(k, _, _, _)| *k == key)
        .map(|(_, n, d, digits)| (*n, *d, *digits))
}

// ── 真源 ──────────────────────────────────────────────────────────────────

/// `Path.read_text(encoding="utf-8", errors="replace")`，缺文件按环境问题报。
fn read_text(root: &Path, rel: &str) -> Result<String, String> {
    let p = root.join(rel);
    if !p.exists() {
        return Err(format!("真源文件不存在：{rel}"));
    }
    py_read_text_lossy(&p).map_err(|e| format!("读不了 {rel}：{e}"))
}

/// `json.loads(Path.read_text(encoding="utf-8"))`，解析失败同样归环境问题。
fn read_json(root: &Path, rel: &str) -> Result<Json, String> {
    let p = root.join(rel);
    if !p.exists() {
        return Err(format!("真源文件不存在：{rel}"));
    }
    let text = py_read_text(&p).map_err(|e| format!("读不了 {rel}：{e}"))?;
    json_min::parse(&text).map_err(|e| format!("读不了 {rel}：{e}"))
}

/// `rglob("*.rs")`：按名字收 `.rs` 文件，递归进子目录（软链按目标判类型）。
fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<std::fs::DirEntry> = rd.filter_map(Result::ok).collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let p = e.path();
        let is_dir = match e.file_type() {
            Ok(t) if t.is_symlink() => p.is_dir(),
            Ok(t) => t.is_dir(),
            Err(_) => false,
        };
        if is_dir {
            collect_rs(&p, out);
        } else if e.file_name().to_string_lossy().ends_with(".rs") {
            out.push(p);
        }
    }
}

fn has_rs(dir: &Path) -> bool {
    let mut out = Vec::new();
    collect_rs(dir, &mut out);
    !out.is_empty()
}

/// 文本模式的行数：`sum(1 for _ in fh)` 的口径——universal newlines 归一之后，
/// 数 `\n`，串尾没有换行时补一行，空文件 0 行。
fn count_lines(text: &str) -> i64 {
    if text.is_empty() {
        return 0;
    }
    let n = text.matches('\n').count() as i64;
    if text.ends_with('\n') {
        n
    } else {
        n + 1
    }
}

/// 一个 crate 的 `.rs` 行数与文件数（口径同 `find crates -name '*.rs'`）。
fn crate_stats(dir: &Path) -> Result<(i64, i64), String> {
    let mut files = Vec::new();
    collect_rs(dir, &mut files);
    let mut total = 0i64;
    for p in &files {
        let text = py_read_text_lossy(p).map_err(|e| format!("读不了 {}：{e}", p.display()))?;
        total += count_lines(&text);
    }
    Ok((total, files.len() as i64))
}

/// 测试用例数 = `#[test]` + `#[tokio::test]` 减去 `#[ignore]`。
///
/// 这把尺子与 `cargo nextest list --workspace --all-targets` 的实数逐位相同，
/// 却不需要装工具链——门禁要能在没编译过的工作树上跑。代价是它数的是标注而非跑出来的
/// 用例：将来若引入 `#[rstest]` 这类批量生成，它会先于 `just test` 失配，
/// 那时改这里并在 DECISIONS 记一笔。
///
/// `^\s*#\[test\]` 里的 `\s*` 能跨行，但每个 `#[test]` 只会被数一次（`^` 只在行首成立，
/// 命中之后下一个 `^` 在下一行），所以「逐行剥左侧空白再认前缀」与它等价。
fn test_count(root: &Path) -> Result<i64, String> {
    let mut files = Vec::new();
    collect_rs(&root.join("crates"), &mut files);
    let (mut attrs, mut ignored) = (0i64, 0i64);
    for p in &files {
        let text = py_read_text_lossy(p).map_err(|e| format!("读不了 {}：{e}", p.display()))?;
        for line in text.split('\n') {
            let t = py_lstrip(line);
            if t.starts_with("#[tokio::test]") || t.starts_with("#[test]") {
                attrs += 1;
            }
            if t.starts_with("#[ignore") {
                ignored += 1;
            }
        }
    }
    Ok(attrs - ignored)
}

/// 门禁条数：解析 `Justfile` 的 `gates` 变量。清单只有一份，别处都是副本。
fn gate_count(root: &Path) -> Result<i64, String> {
    let text = read_text(root, "Justfile")?;
    let re = Regex::compile(r#"^gates\s*:=\s*"([^"]+)""#, Flags::MULTILINE)?;
    let chs: Vec<char> = text.chars().collect();
    let m = re
        .find_from(&chs, 0)
        .ok_or_else(|| "Justfile 里找不到 `gates := \"...\"`".to_string())?;
    let list = re
        .group_string(&chs, &m, 1)
        .ok_or_else(|| "Justfile 的 gates 那一行没捕获到清单".to_string())?;
    Ok(py_split(&list).len() as i64)
}

/// CLI 子命令数 = `Command` 枚举变体数（`help` 由 clap 提供，不计）。
fn cli_command_count(root: &Path) -> Result<i64, String> {
    let text = read_text(root, "crates/cli/src/main.rs")?;
    let chs: Vec<char> = text.chars().collect();
    let body_re = Regex::compile(r"pub\(crate\) enum Command \{(.*?)\n\}", Flags::DOTALL)?;
    let m = body_re
        .find_from(&chs, 0)
        .ok_or_else(|| "crates/cli/src/main.rs 里找不到 `enum Command`".to_string())?;
    let body = body_re
        .group_string(&chs, &m, 1)
        .ok_or_else(|| "enum Command 没捕获到变体段".to_string())?;
    let variant = Regex::compile(r"^[ \t]{4}[A-Z][A-Za-z0-9]*[ \t]*[!,{]", Flags::MULTILINE)?;
    let body_chs: Vec<char> = body.chars().collect();
    Ok(variant.count(&body_chs) as i64)
}

/// 视图数 = `Route` 枚举去掉 `NotFound`（那是错误态，不是一个视图）。
fn view_count(root: &Path) -> Result<i64, String> {
    let text = read_text(root, "crates/web/src/state/router.rs")?;
    let chs: Vec<char> = text.chars().collect();
    let body_re = Regex::compile(r"enum Route \{(.*?)\n[ \t]*\}", Flags::DOTALL)?;
    let m = body_re
        .find_from(&chs, 0)
        .ok_or_else(|| "crates/web/src/state/router.rs 里找不到 `enum Route`".to_string())?;
    let body = body_re
        .group_string(&chs, &m, 1)
        .ok_or_else(|| "enum Route 没捕获到变体段".to_string())?;
    let name_re = Regex::compile(r"^[ \t]{4}([A-Z][A-Za-z0-9]*)", Flags::MULTILINE)?;
    let body_chs: Vec<char> = body.chars().collect();
    let mut n = 0i64;
    for m in name_re.find_all(&body_chs) {
        let name = name_re.group_string(&body_chs, &m, 1).unwrap_or_default();
        if name != "NotFound" {
            n += 1;
        }
    }
    Ok(n)
}

/// `len(re.findall(pat, text, re.M))`。
fn count_in(root: &Path, rel: &str, pattern: &str) -> Result<i64, String> {
    let text = read_text(root, rel)?;
    let chs: Vec<char> = text.chars().collect();
    let re = Regex::compile(pattern, Flags::MULTILINE)?;
    Ok(re.count(&chs) as i64)
}

/// `dir.glob("*.md")` 的条数：按名字收，含点开头的文件（pathlib 不排除隐藏文件）。
fn count_md(dir: &Path) -> i64 {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return 0;
    };
    rd.filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().ends_with(".md"))
        .count() as i64
}

fn count_dirs(dir: &Path) -> i64 {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return 0;
    };
    rd.filter_map(Result::ok)
        .filter(|e| e.path().is_dir())
        .count() as i64
}

fn key_of(v: &Json) -> String {
    v.py_str().unwrap_or_else(|_| v.type_name().to_string())
}

/// python 的假值：`or {}` 会把 `None` / `0` / `""` / `[]` / `{}` 都换成空表。
fn is_falsy(v: &Json) -> bool {
    match v {
        Json::Null => true,
        Json::Bool(b) => !*b,
        Json::Int(n) => *n == 0,
        Json::Float(f) => *f == 0.0,
        Json::Str(s) => s.is_empty(),
        Json::Array(a) => a.is_empty(),
        Json::Object(o) => o.is_empty(),
    }
}

/// `isinstance(v, int)`：`bool` 也算（python 里 `bool` 是 `int` 的子类）。
fn is_py_int(v: Option<&Json>) -> bool {
    matches!(v, Some(Json::Int(_)) | Some(Json::Bool(_)))
}

fn int_of(v: Option<&Json>, key: &str) -> Result<i64, String> {
    let v = v.ok_or_else(|| format!("真源算不出来（产物形状不对）：缺字段 {key}"))?;
    v.to_py_int()
        .map_err(|e| format!("真源算不出来（产物形状不对）：{key} 不是整数（{e}）"))
}

/// 算出当前真源。键名即锚点里的占位符，值统一为整数。
fn facts(root: &Path) -> Result<Facts, String> {
    let data = read_json(root, "web/data.json")?;
    let s = data
        .get("summary")
        .filter(|v| v.is_dict())
        .ok_or_else(|| "web/data.json 没有 summary 对象".to_string())?;

    // `{c.get("id"): c.get("hits") for c in checks if isinstance(c, dict)}`：后者覆盖前者。
    let mut checks: BTreeMap<String, Option<&Json>> = BTreeMap::new();
    if let Some(Json::Array(items)) = data.get("checks") {
        for c in items {
            if !c.is_dict() {
                continue;
            }
            let id = c.get("id").map_or_else(|| "None".to_string(), key_of);
            checks.insert(id, c.get("hits"));
        }
    }
    let empty = Json::Object(Vec::new());
    let kinds = match s.get("mismatchKinds") {
        Some(v) if !is_falsy(v) => v,
        _ => &empty,
    };
    if !is_py_int(checks.get("schema-count").copied().flatten()) || !is_py_int(kinds.get("一致"))
    {
        return Err("web/data.json 缺 checks[].hits 或 summary.mismatchKinds.一致".to_string());
    }

    let reports_dir = root.join("web").join("reports");
    let evidence_dir = root.join("web").join("evidence");
    if !reports_dir.is_dir() || !evidence_dir.is_dir() {
        return Err("web/reports 或 web/evidence 不在（先 `just web`）".to_string());
    }
    let mf = read_json(root, "web/manifest.json")?;
    if !matches!(mf.get("digest"), Some(Json::Str(_))) {
        return Err("web/manifest.json 缺 digest".to_string());
    }

    // crate 名单从 `crates/` 现场发现，不写死。写死的名单在拆出一个新 crate 之后
    // 会让 `loc` / `files` 静默少算一个，而「合计 == 各分项之和」那条等式照旧成立
    // ——分项也漏了它——于是门禁全绿，只有文档里的总数偏低。
    let crates_dir = root.join("crates");
    let rd = std::fs::read_dir(&crates_dir).map_err(|e| format!("读不了 crates/：{e}"))?;
    let mut names: Vec<String> = Vec::new();
    for e in rd.filter_map(Result::ok) {
        let p = e.path();
        if p.is_dir() && has_rs(&p) {
            names.push(e.file_name().to_string_lossy().into_owned());
        }
    }
    names.sort();
    let mut per: BTreeMap<String, (i64, i64)> = BTreeMap::new();
    let (mut loc, mut files) = (0i64, 0i64);
    for name in &names {
        let (n, f) = crate_stats(&crates_dir.join(name))?;
        per.insert(name.clone(), (n, f));
        loc += n;
        files += f;
    }

    let audited = int_of(s.get("audited"), "audited")?;
    let proofs = int_of(s.get("proofCount"), "proofCount")?;
    let artifact = read_json(root, "docs/ARTIFACT_FACTS.json")?;
    let pick = |crate_name: &str| per.get(crate_name).copied().unwrap_or((0, 0));

    let mut f: Facts = BTreeMap::new();
    f.insert("audited".into(), audited);
    f.insert(
        "with_preview".into(),
        int_of(s.get("withPreview"), "withPreview")?,
    );
    f.insert("proofs".into(), proofs);
    f.insert(
        "evidence".into(),
        int_of(s.get("evidenceCount"), "evidenceCount")?,
    );
    f.insert("reports".into(), count_md(&reports_dir));
    f.insert("evidence_dirs".into(), count_dirs(&evidence_dir));
    f.insert(
        "theorems".into(),
        count_in(root, "web/TopProofs.lean", r"^theorem ")?,
    );
    f.insert(
        "all_empty".into(),
        int_of(s.get("allEmptyColumnDatasets"), "allEmptyColumnDatasets")?,
    );
    f.insert(
        "empty_over30".into(),
        int_of(s.get("emptyRateOver30"), "emptyRateOver30")?,
    );
    f.insert(
        "stopped".into(),
        int_of(s.get("stoppedUpdate"), "stoppedUpdate")?,
    );
    f.insert(
        "schema".into(),
        int_of(s.get("schemaMismatch"), "schemaMismatch")?,
    );
    f.insert(
        "mm_count".into(),
        int_of(
            checks.get("schema-count").copied().flatten(),
            "schema-count",
        )?,
    );
    f.insert(
        "mm_field".into(),
        int_of(
            checks.get("schema-field-set").copied().flatten(),
            "schema-field-set",
        )?,
    );
    f.insert(
        "mm_naming".into(),
        int_of(
            checks.get("schema-naming-only").copied().flatten(),
            "schema-naming-only",
        )?,
    );
    f.insert("mm_ok".into(), int_of(kinds.get("一致"), "一致")?);
    f.insert(
        "no_preview".into(),
        int_of(checks.get("no-preview").copied().flatten(), "no-preview")?,
    );
    f.insert(
        "header_only".into(),
        int_of(
            checks.get("preview-header-only").copied().flatten(),
            "preview-header-only",
        )?,
    );
    f.insert(
        "overdue".into(),
        int_of(
            checks.get("overdue-claim").copied().flatten(),
            "overdue-claim",
        )?,
    );
    f.insert(
        "no_desc".into(),
        int_of(
            checks.get("desc-too-short").copied().flatten(),
            "desc-too-short",
        )?,
    );
    f.insert(
        "lag90".into(),
        int_of(s.get("lagOver90Days"), "lagOver90Days")?,
    );
    f.insert(
        "lag365".into(),
        int_of(s.get("lagOver365Days"), "lagOver365Days")?,
    );
    f.insert("unproven".into(), audited - proofs);
    f.insert("tests".into(), test_count(root)?);
    f.insert("gates".into(), gate_count(root)?);
    f.insert("loc".into(), loc);
    f.insert("files".into(), files);
    // crate 名单是现场发现的，所以这里用「没有就给 0」：某个 crate 一个 .rs 都没有时给 0，
    // 而不是崩成 KeyError。「缺 core」仍会报环境错误——`mods_core` / `cli_cmds` /
    // `views` 读的是具体文件，缺了照样退 2。
    f.insert("loc_core".into(), pick("core").0);
    f.insert("loc_cli".into(), pick("cli").0);
    f.insert("loc_api".into(), pick("api").0);
    f.insert("loc_web".into(), pick("web").0);
    f.insert("files_web".into(), pick("web").1);
    f.insert("loc_judge".into(), pick("judge").0);
    f.insert("files_judge".into(), pick("judge").1);
    // 构建期钩子那一个 crate 也在「全 Rust」那个数里：它不进产品运行链，
    // 但进「仓库里有多少 Rust」——把它排除在外就是把刚搬完的那一步从口径里抹掉。
    f.insert("loc_gates".into(), pick("gates").0);
    f.insert("files_gates".into(), pick("gates").1);
    f.insert(
        "mods_core".into(),
        count_in(root, "crates/core/src/lib.rs", r"^pub mod ")?,
    );
    // 与 `loc_judge` 同口径：crate 名单是现场发现的，没有 judge 就是 0，
    // 而不是去读一个不存在的文件报环境错误（自测的假树里就没有 judge）。
    f.insert(
        "mods_judge".into(),
        if per.contains_key("judge") {
            count_in(root, "crates/judge/src/lib.rs", r"^pub mod ")?
        } else {
            0
        },
    );
    f.insert("cli_cmds".into(), cli_command_count(root)?);
    f.insert("views".into(), view_count(root)?);
    f.insert(
        "hz_catalog".into(),
        int_of(artifact.get("catalogTotal"), "catalogTotal")?,
    );
    // 第二个平台（赛事受限接口 hzdata）那一批的实测，浙江批的 10,767 不是它的对照。
    f.insert(
        "hz_theorems".into(),
        int_of(artifact.get("theorems"), "theorems")?,
    );
    Ok(f)
}

/// 口径等式。返回 (描述, 是否成立)。
fn invariants(f: &Facts) -> Vec<(String, bool)> {
    let g = |k: &str| f.get(k).copied().unwrap_or(0);
    vec![
        (
            "报告数 == 证据数（出证据的都有报告）".to_string(),
            g("reports") == g("evidence"),
        ),
        (
            "证据目录数 == summary.evidenceCount".to_string(),
            g("evidence_dirs") == g("evidence"),
        ),
        (
            "证明 ⊆ 证据（proofCount ≤ evidenceCount）".to_string(),
            g("proofs") <= g("evidence"),
        ),
        (
            "无样例两条之和 == audited − withPreview".to_string(),
            g("no_preview") + g("header_only") == g("audited") - g("with_preview"),
        ),
        (
            "schemaMismatch == 列数不一致 + 字段集合不一致 + 仅命名不一致".to_string(),
            g("schema") == g("mm_count") + g("mm_field") + g("mm_naming"),
        ),
        (
            "unproven == audited − proofCount".to_string(),
            g("unproven") == g("audited") - g("proofs"),
        ),
        (
            "合计行数 == 各 crate 之和".to_string(),
            g("loc")
                == g("loc_core")
                    + g("loc_cli")
                    + g("loc_api")
                    + g("loc_web")
                    + g("loc_judge")
                    + g("loc_gates"),
        ),
    ]
}

// ── 判定 ──────────────────────────────────────────────────────────────

/// `{NUM}` 在判据表里原样留着，编译前才展开——这样表里的每一行都能逐字对上
/// python 的 `rf"…{NUM}…"`，对账时不用在脑子里做一次替换。
fn expand_num(pat: &str) -> String {
    pat.replace("{NUM}", NUM)
}

/// 一份范围内的文档：码点数组与换行表各算一次（`--list` 与问题清单都要行号）。
struct Doc {
    chs: Vec<char>,
    nl: Newlines,
}

impl Doc {
    fn new(text: &str) -> Self {
        let chs: Vec<char> = text.chars().collect();
        let nl = Newlines::of(&chs);
        Doc { chs, nl }
    }

    /// `text.count("\n", 0, pos) + 1`：只数 `pos` **之前**的换行。
    fn lineno(&self, pos: usize) -> usize {
        self.nl.line_col(pos).0
    }

    /// 这一行是否被 `headline-ok: 理由` 放行；理由按**码点数**算长度，少于 4 个不算理由。
    ///
    /// 行切片取的是 `rfind("\n", 0, pos) + 1` 到 `find("\n", pos)`：与 python 逐字同，
    /// 连「命中正好落在换行符上」这种边界也一致。
    fn allowed(&self, pos: usize, ok: &Regex) -> (bool, Option<String>) {
        let at = pos.min(self.chs.len());
        let start = self.chs[..at]
            .iter()
            .rposition(|c| *c == '\n')
            .map_or(0, |i| i + 1);
        let end = self.chs[at..]
            .iter()
            .position(|c| *c == '\n')
            .map_or(self.chs.len(), |i| at + i);
        let line: Vec<char> = self.chs[start..end].to_vec();
        let Some(m) = ok.find_from(&line, 0) else {
            return (false, None);
        };
        let reason = ok.group_string(&line, &m, 1).unwrap_or_default();
        (reason.chars().count() >= 4, Some(reason))
    }
}

/// 一条结论（`--list` 的一行）。
struct Row {
    rel: String,
    line: usize,
    key: String,
    verdict: String,
    ok: bool,
}

/// 一次核对的产物：结论、问题、环境问题三份分开——退出码 0 / 1 / 2 各走各的。
struct Checked {
    rows: Vec<Row>,
    problems: Vec<String>,
    env: Vec<String>,
}

/// 判据表打包成一份，`--selftest` 换掉四张表就能在假树上验机制。
struct Spec<'a> {
    scope: &'a [&'a str],
    anchors: &'a [(&'a str, &'a str)],
    globals: &'a [(&'a str, &'a str)],
    retired: &'a [(&'a str, &'a [&'a str])],
}

impl Spec<'static> {
    /// 真实树用的那四张表。
    fn real() -> Spec<'static> {
        Spec {
            scope: &SCOPE[..],
            anchors: ANCHORS,
            globals: GLOBALS,
            retired: RETIRED,
        }
    }
}

/// 按位置归堆：`loc` → 该位置上的问题清单（去重，保首次出现顺序）。
///
/// 「N 处不合格」数的是**位置**：同一行常同时被锚点、通用单位词、RETIRED 三层命中，
/// 一句旧话报三条，读的人会以为有七十件事要做。
struct Buckets {
    map: BTreeMap<String, Vec<String>>,
}

impl Buckets {
    fn problem(&mut self, loc: &str, msg: String) {
        let bucket = self.map.entry(loc.to_string()).or_default();
        if !bucket.contains(&msg) {
            bucket.push(msg);
        }
    }

    /// 文件与行号排序；不是 `文件:行` 的（等式、RETIRED、锚点丢失）排最后。
    fn ordered(&self) -> Vec<(String, Vec<String>)> {
        let mut out: Vec<(String, Vec<String>)> = self
            .map
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        out.sort_by_key(|(loc, _)| order_key(loc));
        out
    }
}

/// `re.match(r"^(.*?):(\d+)$", loc)` → `(0, 文件, 行号)`；否则 `(1, loc, 0)`。
///
/// 排序键直接用模式表达而不是手写「找最后一个冒号」：两者在 `a:12:34` 上同结果，
/// 但手写那版会在「冒号后面是全角数字」时给出一个 python 不会给的答案。
fn order_key(loc: &str) -> (u8, String, i64) {
    let chs: Vec<char> = loc.chars().collect();
    let Ok(re) = Regex::compile(r"^(.*?):(\d+)$", Flags::PLAIN) else {
        return (1, loc.to_string(), 0);
    };
    let Some(m) = re.find_from(&chs, 0) else {
        return (1, loc.to_string(), 0);
    };
    let file = re.group_string(&chs, &m, 1).unwrap_or_default();
    match re
        .group_string(&chs, &m, 2)
        .and_then(|s| s.parse::<i64>().ok())
    {
        Some(line) => (0, file, line),
        None => (1, loc.to_string(), 0),
    }
}

/// 把要读的文档一次读齐。
///
/// 顺序刻意照 python 的懒加载顺序（先锚点的文件、再范围）：缺文档那条问题在归堆里的
/// 位置才与基准逐字相同，而归堆内的顺序就是输出顺序。
fn preload(root: &Path, spec: &Spec, buckets: &mut Buckets) -> Vec<(String, Doc)> {
    let mut docs: Vec<(String, Doc)> = Vec::new();
    let mut want: Vec<&str> = spec.anchors.iter().map(|(rel, _)| *rel).collect();
    want.extend(spec.scope.iter().copied());
    for rel in want {
        if docs.iter().any(|(r, _)| r == rel) {
            continue;
        }
        let p = root.join(rel);
        let doc = if !p.exists() {
            buckets.problem(rel, "范围内的文档不存在".to_string());
            Doc::new("")
        } else {
            match py_read_text_lossy(&p) {
                Ok(t) => Doc::new(&t),
                Err(e) => {
                    buckets.problem(rel, format!("范围内的文档读不了：{e}"));
                    Doc::new("")
                }
            }
        };
        docs.push((rel.to_string(), doc));
    }
    docs
}

fn doc_index(docs: &[(String, Doc)], rel: &str) -> Option<usize> {
    docs.iter().position(|(r, _)| r == rel)
}

/// 核对一份仓库根：返回 `(结论, 问题, 环境问题)`。
fn check(root: &Path, spec: &Spec) -> Checked {
    let f = match facts(root) {
        Ok(f) => f,
        Err(e) => {
            return Checked {
                rows: Vec::new(),
                problems: Vec::new(),
                env: vec![e],
            }
        }
    };
    let ok_re = match Regex::compile(OK_PATTERN, Flags::PLAIN) {
        Ok(r) => r,
        Err(e) => {
            return Checked {
                rows: Vec::new(),
                problems: Vec::new(),
                env: vec![e],
            }
        }
    };
    let mut buckets = Buckets {
        map: BTreeMap::new(),
    };
    let docs = preload(root, spec, &mut buckets);
    let mut rows: Vec<Row> = Vec::new();
    // 锚点已经逐字判过的区间：通用单位词不在同一位置重判一次。
    let mut covered: HashMap<String, Vec<(usize, usize)>> = HashMap::new();
    let mut env: Vec<String> = Vec::new();

    // 1. 锚点：这句话必须出现，且命名组里的数必须等于真源。
    for (rel, pat) in spec.anchors {
        let re = match Regex::compile(&expand_num(pat), Flags::PLAIN) {
            Ok(r) => r,
            Err(e) => {
                env.push(e);
                return Checked {
                    rows,
                    problems: Vec::new(),
                    env,
                };
            }
        };
        let Some(idx) = doc_index(&docs, rel) else {
            continue;
        };
        let doc = &docs[idx].1;
        let hits = re.find_all(&doc.chs);
        if hits.is_empty() {
            // 零匹配判红：只判「匹配到的要相等」，把整句删掉就等于通过。
            let head: String = pat.chars().take(56).collect();
            buckets.problem(
                rel,
                format!(
                    "锚点丢失：`{head}` 一条都没匹配上（句子被删了或改了写法；门禁不能因为看不见就判通过）"
                ),
            );
            continue;
        }
        for m in &hits {
            covered
                .entry(rel.to_string())
                .or_default()
                .push((m.start, m.end));
            let line = doc.lineno(m.start);
            let (allowed, reason) = doc.allowed(m.start, &ok_re);
            if allowed {
                rows.push(Row {
                    rel: rel.to_string(),
                    line,
                    key: "放行".to_string(),
                    verdict: reason.unwrap_or_default(),
                    ok: true,
                });
                continue;
            }
            for (name, gi) in re.names() {
                let Some(got) = re.group_string(&doc.chs, m, *gi) else {
                    continue;
                };
                let (real, want) = match pct_of(name) {
                    Some((nk, dk, digits)) => {
                        let real = format!("{nk}_pct");
                        match (f.get(nk), f.get(dk)) {
                            (Some(n), Some(d)) if *d != 0 => (real, pct(*n, *d, digits)),
                            (Some(_), Some(_)) => {
                                buckets.problem(
                                    rel,
                                    format!("`{name}` 的分母 `{dk}` 是 0，算不出百分比"),
                                );
                                continue;
                            }
                            _ => {
                                buckets.problem(
                                    rel,
                                    format!("锚点引用了不存在的真源键 `{nk}` 或 `{dk}`"),
                                );
                                continue;
                            }
                        }
                    }
                    None => {
                        let real = match alias_of(name) {
                            // 等式项：这一项交给 invariants 判，不在这里核。
                            Some(None) => continue,
                            Some(Some(r)) => r,
                            None => name.as_str(),
                        };
                        match f.get(real) {
                            Some(v) => (real.to_string(), render(*v)),
                            None => {
                                buckets.problem(rel, format!("锚点引用了不存在的真源键 `{real}`"));
                                continue;
                            }
                        }
                    }
                };
                let good = got == want;
                rows.push(Row {
                    rel: rel.to_string(),
                    line,
                    key: real.clone(),
                    verdict: format!("{got} → {want}"),
                    ok: good,
                });
                if !good {
                    buckets.problem(
                        &format!("{rel}:{line}"),
                        format!("`{real}` 正文写 `{got}`，实测是 `{want}`"),
                    );
                }
            }
        }
    }

    // 2. 通用单位词：范围内一律判，不逐处写锚点。
    for rel in spec.scope {
        let Some(idx) = doc_index(&docs, rel) else {
            continue;
        };
        let doc = &docs[idx].1;
        let spans: Vec<(usize, usize)> = covered.get(*rel).cloned().unwrap_or_default();
        for (pat, key) in spec.globals {
            let re = match Regex::compile(&expand_num(pat), Flags::PLAIN) {
                Ok(r) => r,
                Err(e) => {
                    env.push(e);
                    return Checked {
                        rows,
                        problems: Vec::new(),
                        env,
                    };
                }
            };
            for m in re.find_all(&doc.chs) {
                if doc.allowed(m.start, &ok_re).0 {
                    continue;
                }
                let Some(gs) = re.group_start(&m, 1) else {
                    continue;
                };
                if spans.iter().any(|(s, e)| *s <= gs && gs < *e) {
                    continue;
                }
                let got = re.group_string(&doc.chs, &m, 1).unwrap_or_default();
                let whole = re.group_string(&doc.chs, &m, 0).unwrap_or_default();
                let Some(v) = f.get(*key) else {
                    buckets.problem(rel, format!("通用单位词引用了不存在的真源键 `{key}`"));
                    continue;
                };
                let want = render(*v);
                if got != want {
                    let line = doc.lineno(m.start);
                    buckets.problem(
                        &format!("{rel}:{line}"),
                        format!("`{whole}` 的 `{key}` 写 `{got}`，实测是 `{want}`"),
                    );
                }
            }
        }
    }

    // 3. 旧值表：同一个事实的上一版出现在范围内文档即红。
    for (key, stale) in spec.retired {
        let Some(v) = f.get(*key) else {
            buckets.problem("RETIRED", format!("旧值表引用了不存在的真源键 `{key}`"));
            continue;
        };
        let cur = render(*v);
        for val in stale.iter() {
            if *val == cur.as_str() {
                buckets.problem(
                    "RETIRED",
                    format!("`{key}` 的 `{val}` 已是当前值，从表里删掉"),
                );
                continue;
            }
            let pat = format!(r"(?<![\d,]){}(?![\d,])", escape_literal(val));
            let re = match Regex::compile(&pat, Flags::PLAIN) {
                Ok(r) => r,
                Err(e) => {
                    env.push(e);
                    return Checked {
                        rows,
                        problems: Vec::new(),
                        env,
                    };
                }
            };
            for rel in spec.scope {
                let Some(idx) = doc_index(&docs, rel) else {
                    continue;
                };
                let doc = &docs[idx].1;
                for m in re.find_all(&doc.chs) {
                    if doc.allowed(m.start, &ok_re).0 {
                        continue;
                    }
                    let line = doc.lineno(m.start);
                    buckets.problem(
                        &format!("{rel}:{line}"),
                        format!("还写着 `{val}`，那是 `{key}` 的旧值（当前 `{cur}`）"),
                    );
                }
            }
        }
    }

    // 4. 口径等式：比逐个核对更能暴露算错的那一项。
    for (desc, holds) in invariants(&f) {
        rows.push(Row {
            rel: "-".to_string(),
            line: 0,
            key: "等式".to_string(),
            verdict: desc.clone(),
            ok: holds,
        });
        if !holds {
            buckets.problem("口径等式", format!("不成立：{desc}（逐数看 `--facts`）"));
        }
    }

    let problems = buckets
        .ordered()
        .into_iter()
        .map(|(loc, msgs)| format!("{loc}：{}", msgs.join("；")))
        .collect();
    Checked {
        rows,
        problems,
        env,
    }
}

// ── 自测 ──────────────────────────────────────────────────────────────

/// 假树的 `web/data.json`。键与形状照 python 的 `FIXTURE`（`json.dumps` 默认的 `, ` / `: `
/// 分隔符也照搬），只把 `一致` 写成裸 UTF-8——`json_min` 两种都认，少一层 `\u` 转义。
const FIX_DATA: &str = r#"{"total": 1234, "summary": {"audited": 1234, "withPreview": 1000, "proofCount": 40, "evidenceCount": 50, "allEmptyColumnDatasets": 60, "emptyRateOver30": 70, "stoppedUpdate": 80, "schemaMismatch": 90, "lagOver90Days": 110, "lagOver365Days": 120, "mismatchKinds": {"一致": 900}}, "checks": [{"id": "schema-count", "hits": 55}, {"id": "schema-field-set", "hits": 25}, {"id": "schema-naming-only", "hits": 10}, {"id": "no-preview", "hits": 100}, {"id": "preview-header-only", "hits": 134}, {"id": "overdue-claim", "hits": 150}, {"id": "desc-too-short", "hits": 15}]}"#;

const FIX_ANCHORS: &[(&str, &str)] = &[
    (
        "FIX.md",
        r"共 (?P<audited>{NUM}) 条，(?P<theorems>\d+) 条定理",
    ),
    ("FIX.md", r"(?P<tests>\d+) 条测试、(?P<gates>\d+) 条门禁"),
    (
        "FIX.md",
        r"(?P<mods_core>\d+) 个模块、(?P<cli_cmds>\d+) 个子命令、(?P<views>\d+) 个视图",
    ),
    ("FIX.md", r"(?P<lag90_pct>[\d.]+%)"),
];

const FIX_GLOBALS: &[(&str, &str)] = &[
    (r"({NUM}) 条定理", "theorems"),
    (r"({NUM}) 条测试", "tests"),
];

const FIX_RETIRED: &[(&str, &[&str])] = &[("theorems", &["9,999"])];

/// 110 / 1234 = 8.9%，与 `FIX_ANCHORS` 里的 `lag90_pct` 对上。
/// 最后一句没锚点，专给「通用单位词」那一层验：它必须能抓住没逐字钉住的新句子。
const FIX_GOOD: &str = "共 1,234 条，2 条定理\n1 条测试、3 条门禁\n3 个模块、2 个子命令、2 个视图\n8.9%\n另一句没锚点的 2 条定理\n";

/// 造一棵假树验机制：改错数会红、删句子会红、空理由不放行、缺产物报环境。
fn selftest() -> u8 {
    let mut fails: Vec<String> = Vec::new();
    let root = crate::TempDir::new("headline");
    root.write("web/data.json", FIX_DATA);
    root.write(
        "web/TopProofs.lean",
        "theorem a : True := by trivial\ntheorem b : True := by trivial\n",
    );
    root.write(
        "web/manifest.json",
        &format!(r#"{{"digest": "{}", "entries": []}}"#, "d".repeat(64)),
    );
    root.write(
        "docs/ARTIFACT_FACTS.json",
        r#"{"catalogTotal": 777, "theorems": 671}"#,
    );
    root.write("Justfile", "gates := \"fmt clippy test\"\n");
    root.write(
        "crates/core/src/lib.rs",
        "pub mod a;\npub mod b;\npub mod c;\n",
    );
    root.write(
        "crates/cli/src/main.rs",
        "pub(crate) enum Command {\n    Audit,\n    Report,\n}\n",
    );
    root.write(
        "crates/core/src/lib_t.rs",
        "#[test]\nfn t1() {}\n#[test]\n#[ignore]\nfn t2() {}\n",
    );
    root.write(
        "crates/web/src/state/router.rs",
        "pub(crate) enum Route {\n    List,\n    Detail(String),\n    NotFound,\n}\n",
    );
    for i in 0..50 {
        root.write(&format!("web/reports/r{i}.md"), "x\n");
        std::fs::create_dir_all(root.join(&format!("web/evidence/e{i}")))
            .expect("建证据目录应成功");
    }

    let scope: &[&str] = &["FIX.md"];
    let spec = Spec {
        scope,
        anchors: FIX_ANCHORS,
        globals: FIX_GLOBALS,
        retired: FIX_RETIRED,
    };
    let run = |doc: &str| -> Checked {
        root.write("FIX.md", doc);
        check(&root.path, &spec)
    };

    // 1. 正例不误判。
    let c = run(FIX_GOOD);
    if !c.problems.is_empty() || !c.env.is_empty() {
        fails.push(format!("正例被误判：{:?} {:?}", c.problems, c.env));
    }

    // 2. 改错头条数。
    let c = run(&FIX_GOOD.replace("共 1,234 条", "共 1,235 条"));
    if !c.problems.iter().any(|p| p.contains("audited")) {
        fails.push("改错头条数没被抓到".to_string());
    }

    // 3. 通用单位词抓住无锚点句子里改错的定理数。
    let c = run(&FIX_GOOD.replace("另一句没锚点的 2 条定理", "另一句没锚点的 3 条定理"));
    if !c.problems.iter().any(|p| p.contains("的 `theorems` 写")) {
        fails.push("通用单位词没抓到无锚点句子里改错的定理数".to_string());
    }

    // 4. 删掉整句锚点。
    let c = run("什么数字都没有\n");
    if !c.problems.iter().any(|p| p.contains("锚点丢失")) {
        fails.push("删掉整句锚点没被判红".to_string());
    }

    // 5. 空理由的放行标注不算豁免。
    let c = run(&FIX_GOOD.replace(
        "共 1,234 条，2 条定理",
        "共 9,999 条，2 条定理<!--headline-ok: x -->",
    ));
    if !c.problems.iter().any(|p| p.contains("audited")) {
        fails.push("空理由的放行标注被当成了有效豁免".to_string());
    }

    // 6. 写了理由的放行生效。
    let c = run(&FIX_GOOD.replace(
        "共 1,234 条，2 条定理",
        "共 9,999 条，2 条定理<!--headline-ok: 上一批的实测值，保留作对照 -->",
    ));
    if c.problems.iter().any(|p| p.contains("audited")) {
        fails.push("写了理由的放行没生效".to_string());
    }

    // 7. 旧值表里的旧值。
    let c = run(&format!("{FIX_GOOD}旧批 9,999 条留着作对照\n"));
    if !c.problems.iter().any(|p| p.contains("旧值")) {
        fails.push("RETIRED 表里的旧值没被抓到".to_string());
    }

    // 8. 缺产物归环境，且不被误报成「文档写错」。
    std::fs::remove_file(root.join("web/data.json")).expect("删 data.json 应成功");
    let c = run(FIX_GOOD);
    if c.env.is_empty() {
        fails.push("真源缺失没被归为环境问题".to_string());
    }
    if c.problems.iter().any(|p| p.contains("正文写")) {
        fails.push("缺产物被误判成文档数字写错".to_string());
    }
    root.write("web/data.json", FIX_DATA);

    // 9. 等式：把 no-preview 改成对不上，必须红。
    let bad = FIX_DATA.replace(r#""hits": 100"#, r#""hits": 1"#);
    if bad == FIX_DATA {
        fails.push("自测样本没改到 no-preview 的 hits（判据表写歪了）".to_string());
    }
    root.write("web/data.json", &bad);
    let c = run(FIX_GOOD);
    if !c.problems.iter().any(|p| p.contains("等式")) {
        fails.push("口径等式被破坏没被判红".to_string());
    }

    for f in &fails {
        println!("  ✗ {f}");
    }
    if !fails.is_empty() {
        println!("自测失败：{} 条不对", fails.len());
        return 1;
    }
    println!("自测通过：改错数会红、删句子会红、空理由不放行、等式会红、缺产物单独报环境。");
    0
}

// ── 命令行 ────────────────────────────────────────────────────────────

/// `{k:<14}`：按码点补右，不按字节。`--facts` 的键全是 ASCII，但这条规矩与
/// `claims.rs` 的 `pad_left` 是同一族，写歪会让两列对不齐。
fn pad_right(s: &str, w: usize) -> String {
    let n = s.chars().count();
    let mut out = s.to_string();
    for _ in n..w {
        out.push(' ');
    }
    out
}

pub fn cli(argv: &[String]) -> u8 {
    let parsed = match crate::parse(argv, &["root"], &["selftest", "facts", "list"]) {
        Ok(p) => p,
        Err(err) => {
            eprintln!(
                "{err}\n  assay-gates check-headline [--root <仓库根>] [--list] [--selftest] [--facts]"
            );
            return 2;
        }
    };
    if parsed.has("selftest") {
        return selftest();
    }
    let given = crate::flag_path(&parsed, "root")
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let root = PathBuf::from(crate::links::resolve_root(&given));
    if parsed.has("facts") {
        return match facts(&root) {
            Ok(f) => {
                for (k, v) in &f {
                    println!("{} {}", pad_right(k, 14), render(*v));
                }
                0
            }
            Err(e) => {
                eprintln!("  ⚠ {e}");
                2
            }
        };
    }
    let c = check(&root, &Spec::real());
    if !c.env.is_empty() {
        for e in &c.env {
            eprintln!("  ⚠ {e}");
        }
        eprintln!("无法核对：真源缺失或读不了（这不是文档的问题）。");
        return 2;
    }
    if parsed.has("list") {
        for r in &c.rows {
            println!(
                "  {} {}:{} {} {}",
                if r.ok { "✓" } else { "✗" },
                r.rel,
                r.line,
                r.key,
                r.verdict
            );
        }
    }
    let ok = c.rows.iter().filter(|r| r.ok).count();
    println!(
        "头条数：{} 条结论（{} 条对上），{} 处不合格",
        c.rows.len(),
        ok,
        c.problems.len()
    );
    for p in &c.problems {
        println!("  ✗ {p}");
    }
    if !c.problems.is_empty() {
        println!(
            "改文档；确要留旧值的（历史批次实测、事故教学里那两个错数），\
             在同一行加 `<!--headline-ok: 理由-->`。"
        );
        return 1;
    }
    0
}

// ── 单元测试 ──────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cli_selftest_passes() {
        assert_eq!(
            selftest(),
            0,
            "自测必须全绿：它证明改错数会红、删句子会红、空理由不放行、等式会红、缺产物单独报环境"
        );
    }

    /// 判据表里的每一条模式都必须能被本仓库的正则子集编译。
    ///
    /// 这条不是形式主义：手写引擎的「支持范围」是逐条模式试出来的，少一条转义
    /// （比如 `\S`）就会在**运行时**才退 2，而那种红看起来像「产物没生成」。
    #[test]
    fn every_pattern_in_the_tables_compiles() {
        let mut n = 0usize;
        for (rel, pat) in ANCHORS {
            Regex::compile(&expand_num(pat), Flags::PLAIN)
                .unwrap_or_else(|e| panic!("{rel} 的锚点编译失败：{e}"));
            n += 1;
        }
        for (pat, key) in GLOBALS {
            Regex::compile(&expand_num(pat), Flags::PLAIN)
                .unwrap_or_else(|e| panic!("通用单位词 {key} 编译失败：{e}"));
            n += 1;
        }
        for (key, stale) in RETIRED {
            for val in stale.iter() {
                let pat = format!(r"(?<![\d,]){}(?![\d,])", escape_literal(val));
                Regex::compile(&pat, Flags::PLAIN)
                    .unwrap_or_else(|e| panic!("旧值 {key}/{val} 编译失败：{e}"));
                n += 1;
            }
        }
        Regex::compile(OK_PATTERN, Flags::PLAIN).expect("放行标注应当能编译");
        let retired_n: usize = RETIRED.iter().map(|(_, v)| v.len()).sum();
        assert_eq!(n, ANCHORS.len() + GLOBALS.len() + retired_n);
    }

    /// 锚点里的每个命名组都要能落到一个真源键（或登记在案的等式项）。
    ///
    /// 加锚点忘了登记别名时，真实树上会变成「锚点引用了不存在的真源键」，而自测的假树
    /// 用不到全部键——所以这条得在真实树上跑。
    #[test]
    fn every_named_group_resolves_to_a_fact_or_an_equation() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let f = facts(&root).expect("真实树的真源应当算得出来");
        for (rel, pat) in ANCHORS {
            let re = Regex::compile(&expand_num(pat), Flags::PLAIN).expect("锚点应当能编译");
            for (name, _) in re.names() {
                if pct_of(name).is_some() {
                    continue;
                }
                match alias_of(name) {
                    Some(None) => {}
                    Some(Some(real)) => assert!(
                        f.contains_key(real),
                        "{rel} 的 `{name}` 折到 `{real}`，真源里没有这个键"
                    ),
                    None => assert!(
                        f.contains_key(name),
                        "{rel} 的 `{name}` 在真源里不存在（要么改锚点，要么登记别名）"
                    ),
                }
            }
        }
    }

    /// 搬完不能把真树判红——「搬完更绿」最常见的形态是判据没跑起来。
    #[test]
    fn the_real_tree_is_clean() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let c = check(&root, &Spec::real());
        assert!(c.env.is_empty(), "真源应当都在：{:?}", c.env);
        assert!(
            c.problems.is_empty(),
            "真实树不该有不合格：{:?}",
            c.problems
        );
        assert!(
            c.rows.len() > 100,
            "锚点一条都没跑起来？rows={}",
            c.rows.len()
        );
    }

    #[test]
    fn order_key_puts_file_lines_first_and_sorts_by_line_number() {
        assert_eq!(order_key("README.md:12"), (0, "README.md".to_string(), 12));
        assert_eq!(order_key("a:12:34"), (0, "a:12".to_string(), 34));
        assert_eq!(order_key("RETIRED"), (1, "RETIRED".to_string(), 0));
        assert_eq!(order_key("口径等式"), (1, "口径等式".to_string(), 0));
        let mut b = Buckets {
            map: BTreeMap::new(),
        };
        b.problem("README.md:100", "后".to_string());
        b.problem("README.md:9", "前".to_string());
        b.problem("RETIRED", "尾".to_string());
        let locs: Vec<String> = b.ordered().into_iter().map(|(l, _)| l).collect();
        // 行号按整数排，不按字符串排（否则 `100` 会排在 `9` 前面）。
        assert_eq!(locs, vec!["README.md:9", "README.md:100", "RETIRED"]);
    }

    #[test]
    fn headline_ok_needs_four_code_points_on_the_same_line() {
        let ok = Regex::compile(OK_PATTERN, Flags::PLAIN).expect("应当编译");
        let long = Doc::new("共 1,234 条<!--headline-ok: 上一批的实测值 -->\n下一行\n");
        let (allowed, reason) = long.allowed(0, &ok);
        assert!(allowed);
        assert_eq!(reason.as_deref(), Some("上一批的实测值"));
        // 三个码点：按码点不够 4 个，按字节（9 个）就够——口径必须钉在码点上。
        let short = Doc::new("共 1,234 条<!--headline-ok: abc -->\n");
        assert!(!short.allowed(0, &ok).0);
        let two = Doc::new("共 1,234 条<!--headline-ok: 理由 -->\n");
        assert!(!two.allowed(0, &ok).0);
        // 标注在下一行不算：放行只认同行。
        let other = Doc::new("共 1,234 条\n<!--headline-ok: 上一批的实测值 -->\n");
        assert!(!other.allowed(0, &ok).0);
    }

    #[test]
    fn render_and_pct_match_the_python_formatting() {
        assert_eq!(render(24_397), "24,397");
        assert_eq!(render(680), "680");
        assert_eq!(render(0), "0");
        // 110 / 1234 = 8.914… → 8.9%（自测样本里那一条）。
        assert_eq!(pct(110, 1234, 1), "8.9%");
        // 真实树的那一条：13,974 / 24,397 = 57.277… → 57.3%。
        assert_eq!(pct(13_974, 24_397, 1), "57.3%");
    }

    #[test]
    fn expand_num_keeps_the_pattern_verbatim() {
        assert_eq!(
            expand_num(r"给浙江 (?P<audited>{NUM}) 个数据集"),
            r"给浙江 (?P<audited>\d[\d,]*) 个数据集"
        );
        // 没有占位符的模式原样回去（不插任何东西）。
        assert_eq!(expand_num(r"^theorem "), r"^theorem ");
    }
}
