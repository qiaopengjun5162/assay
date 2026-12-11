#!/usr/bin/env python3
"""头条数机核：文档里说「现在有多少」的那些数，必须等于当前产物的实测值。

为什么需要它：2026-12-08 那轮对外材料对齐，靠人肉逐份读 `web/data.json` 才对出来
（24,322→24,397、9,714→10,767、73,235→74,549、1,484→1,504、25,224→26,256）。
`check-claims` 只核 `docs/SUBMISSION.md` 一份的**出处标注**，`check-doc-facts` 只钉
版本号与快照日期——首页那批大数散在二十多份文档与三张 SVG 里，换批次或并进来一个
碰代码的 PR 之后，漏改任何一处都不会让门禁红。漏掉的后果不是「数字旧了」，是
「读者怀疑全部」：一个数对不上，其余几十个一起失信。

四类判据，都可机器判：

1. **真源（facts）**：每个数当场从指定的 root 算，不抄进脚本——产物取
   `web/data.json`（summary + checks[].hits + mismatchKinds）、`web/TopProofs.lean`、
   `web/manifest.json`、`web/reports`、`web/evidence`、`docs/ARTIFACT_FACTS.json`；
   工程规模取 `crates/**.rs` 的行数与文件数、`Justfile` 的 `gates` 清单、
   `crates/cli` 的 `Command` 枚举、`router.rs` 的 `Route` 枚举、
   `crates/core/src/lib.rs` 的 `pub mod`。**没有一条真源是硬编码的字面量**——
   写死真值等于把文档抄第二遍，抄的那份又会自己变旧。
2. **锚点（ANCHORS）**：按文件写「这句话必须出现，且命名组里的数必须等于真源」。
   锚点在文件里一条都匹配不上也算红（`锚点丢失`）：只判「匹配到的要相等」，
   那么把整句删掉就等于通过，而被删掉的那份文档恰好不再被核。
3. **通用单位词（GLOBALS）**：`条定理` / `条门禁` / `个测试用例` 这类上下文唯一的
   说法，范围内文档一律判，不逐处写锚点。新写一句话就自动被核。
4. **口径等式（invariants）**：AGENTS.md 声明的关系在这里复核——报告数 == 证据数、
   证明 ⊆ 证据、`no-preview + preview-header-only == audited − withPreview`、
   `schemaMismatch == 列数不一致 + 字段集合不一致 + 仅命名不一致`、
   合计行数 == 各 crate 之和。等式比逐个核对更能暴露**算错的那一项**。

写法上的两个约定：

- **确实要留在文档里的旧值**（历史批次实测、事故教学里那两个错数）在同一行加
  `<!--headline-ok: 理由-->`，理由非空才算放行。否则等于给任意数字开后门。
- 范围只含**对外口径文档**（SCOPE）。`docs/archive/`、`docs/bugfix/`、`docs/audit/`、
  `docs/DECISIONS.md`、`docs/HISTORY.md`、`docs/REUSE.md`、`CHANGELOG.md` 不进范围：
  它们是「写下那一刻的实测记录」，越旧越该保持原样，改它们才是造假。

用法：
  python3 scripts/check-headline.py            # 核对并报告
  python3 scripts/check-headline.py --list     # 列出每条锚点/等式的结论
  python3 scripts/check-headline.py --facts    # 只打印当前算出来的真源
  python3 scripts/check-headline.py --selftest # 造坏样本，断言抓得住

退出码：0 全对；1 有数字对不上 / 锚点丢失 / 等式不成立；2 环境问题（真源缺失、
读不了、范围内文档不存在）。**缺产物与数字写错必须分开报**：混在一个计数里，
读的人会以为文档在撒谎，而真正该做的是先出产物。
"""

import json
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parents[1]

#: 参与机核的文档（对外口径）。范围外的文档写什么数字，本门禁看不见。
SCOPE = [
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
]

#: 同行放行标注；理由少于 4 字不算理由。
OK = re.compile(r"<!--\s*headline-ok\s*:\s*(\S.*?)\s*-->")

#: 带千分位的计数（`24,397`）或不带的（`680`）。
NUM = r"\d[\d,]*"


class EnvError(RuntimeError):
    """真源不在：这是「产物没生成」，不是「文档写错了」。"""


# ---------------------------------------------------------------- 真源


def _read(root: pathlib.Path, rel: str) -> str:
    p = root / rel
    if not p.exists():
        raise EnvError(f"真源文件不存在：{rel}")
    return p.read_text(encoding="utf-8", errors="replace")


def _json(root: pathlib.Path, rel: str):
    p = root / rel
    if not p.exists():
        raise EnvError(f"真源文件不存在：{rel}")
    try:
        return json.loads(p.read_text(encoding="utf-8"))
    except json.JSONDecodeError as exc:
        raise EnvError(f"读不了 {rel}：{exc}") from exc


def crate_stats(root: pathlib.Path, crate: str):
    """一个 crate 的 .rs 行数与文件数（口径同 `find crates -name '*.rs'`）。"""
    total = files = 0
    for p in (root / "crates" / crate).rglob("*.rs"):
        files += 1
        with p.open(encoding="utf-8", errors="replace") as fh:
            total += sum(1 for _ in fh)
    return total, files


def test_count(root: pathlib.Path) -> int:
    """测试用例数 = `#[test]` + `#[tokio::test]` 减去 `#[ignore]`。

    这把尺子与 `cargo nextest list --workspace --all-targets` 的实数逐位相同
    （实测 1,504），却不需要装工具链——门禁要能在没编译过的工作树上跑。
    代价是它数的是标注而非跑出来的用例：将来若引入 `#[rstest]` 这类批量生成，
    它会先于 `just test` 失配，那时改这里并在 DECISIONS 记一笔。
    """
    attrs = ignored = 0
    for p in (root / "crates").rglob("*.rs"):
        txt = p.read_text(encoding="utf-8", errors="replace")
        attrs += len(re.findall(r"^\s*#\[tokio::test\]|^\s*#\[test\]", txt, re.M))
        ignored += len(re.findall(r"^\s*#\[ignore", txt, re.M))
    return attrs - ignored


def gate_count(root: pathlib.Path) -> int:
    """门禁条数：解析 `Justfile` 的 `gates` 变量。清单只有一份，别处都是副本。"""
    m = re.search(r'^gates\s*:=\s*"([^"]+)"', _read(root, "Justfile"), re.M)
    if not m:
        raise EnvError('Justfile 里找不到 `gates := "..."`')
    return len(m.group(1).split())


def cli_command_count(root: pathlib.Path) -> int:
    """CLI 子命令数 = `Command` 枚举变体数（`help` 由 clap 提供，不计）。"""
    m = re.search(
        r"pub\(crate\) enum Command \{(.*?)\n\}", _read(root, "crates/cli/src/main.rs"), re.S
    )
    if not m:
        raise EnvError("crates/cli/src/main.rs 里找不到 `enum Command`")
    return len(re.findall(r"^[ \t]{4}[A-Z][A-Za-z0-9]*[ \t]*[!,{]", m.group(1), re.M))


def view_count(root: pathlib.Path) -> int:
    """视图数 = `Route` 枚举去掉 `NotFound`（那是错误态，不是一个视图）。"""
    m = re.search(
        r"enum Route \{(.*?)\n[ \t]*\}", _read(root, "crates/web/src/state/router.rs"), re.S
    )
    if not m:
        raise EnvError("crates/web/src/state/router.rs 里找不到 `enum Route`")
    names = re.findall(r"^[ \t]{4}([A-Z][A-Za-z0-9]*)", m.group(1), re.M)
    return len([n for n in names if n != "NotFound"])


def facts(root: pathlib.Path = ROOT) -> dict:
    """算出当前真源。键名即锚点里的占位符，值统一为 int。"""
    data = _json(root, "web/data.json")
    s = data.get("summary")
    if not isinstance(s, dict):
        raise EnvError("web/data.json 没有 summary 对象")
    checks = {
        c.get("id"): c.get("hits") for c in data.get("checks", []) if isinstance(c, dict)
    }
    kinds = s.get("mismatchKinds") or {}
    if not isinstance(checks.get("schema-count"), int) or not isinstance(kinds.get("一致"), int):
        raise EnvError("web/data.json 缺 checks[].hits 或 summary.mismatchKinds.一致")
    reports_dir, evidence_dir = root / "web" / "reports", root / "web" / "evidence"
    if not reports_dir.is_dir() or not evidence_dir.is_dir():
        raise EnvError("web/reports 或 web/evidence 不在（先 `just web`）")
    mf = _json(root, "web/manifest.json")
    if not isinstance(mf.get("digest"), str):
        raise EnvError("web/manifest.json 缺 digest")
    per, loc, files = {}, 0, 0
    # crate 名单从 `crates/` 现场发现，不写死。写死的名单在拆出一个新 crate 之后
    # 会让 `loc` / `files` 静默少算一个，而「合计 == 各分项之和」那条等式照旧成立
    # ——分项也漏了它——于是门禁全绿，只有文档里的总数偏低。判定链拆进
    # `assay-judge` 就是先例：写死四个 crate 时，7,511 行 / 17 个文件不在任何数里。
    for crate in sorted(
        p.name
        for p in (root / "crates").iterdir()
        if p.is_dir() and next(p.rglob("*.rs"), None) is not None
    ):
        n, f = crate_stats(root, crate)
        per[crate] = (n, f)
        loc += n
        files += f
    audited = int(s["audited"])
    return {
        "audited": audited,
        "with_preview": int(s["withPreview"]),
        "proofs": int(s["proofCount"]),
        "evidence": int(s["evidenceCount"]),
        "reports": len(list(reports_dir.glob("*.md"))),
        "evidence_dirs": len([p for p in evidence_dir.iterdir() if p.is_dir()]),
        "theorems": len(re.findall(r"^theorem ", _read(root, "web/TopProofs.lean"), re.M)),
        "all_empty": int(s["allEmptyColumnDatasets"]),
        "empty_over30": int(s["emptyRateOver30"]),
        "stopped": int(s["stoppedUpdate"]),
        "schema": int(s["schemaMismatch"]),
        "mm_count": int(checks["schema-count"]),
        "mm_field": int(checks["schema-field-set"]),
        "mm_naming": int(checks["schema-naming-only"]),
        "mm_ok": int(kinds["一致"]),
        "no_preview": int(checks["no-preview"]),
        "header_only": int(checks["preview-header-only"]),
        "overdue": int(checks["overdue-claim"]),
        "no_desc": int(checks["desc-too-short"]),
        "lag90": int(s["lagOver90Days"]),
        "lag365": int(s["lagOver365Days"]),
        "unproven": audited - int(s["proofCount"]),
        "tests": test_count(root),
        "gates": gate_count(root),
        "loc": loc,
        "files": files,
        # crate 名单是现场发现的，所以这里用 `.get`：某个 crate 一个 .rs 都没有时给 0，
        # 而不是崩成 KeyError。「缺 core」仍会报环境错误——`mods_core` / `cli_cmds` /
        # `views` 读的是具体文件，缺了照样 exit 2。
        "loc_core": per.get("core", (0, 0))[0],
        "loc_cli": per.get("cli", (0, 0))[0],
        "loc_api": per.get("api", (0, 0))[0],
        "loc_web": per.get("web", (0, 0))[0],
        "files_web": per.get("web", (0, 0))[1],
        "loc_judge": per.get("judge", (0, 0))[0],
        "files_judge": per.get("judge", (0, 0))[1],
        # 构建期钩子那一个 crate 也在「全 Rust」那个数里：它不进产品运行链，
        # 但进「仓库里有多少 Rust」——把它排除在外就是把刚搬完的那一步从口径里抹掉。
        "loc_gates": per.get("gates", (0, 0))[0],
        "files_gates": per.get("gates", (0, 0))[1],
        "mods_core": len(re.findall(r"^pub mod ", _read(root, "crates/core/src/lib.rs"), re.M)),
        # 与 `loc_judge` 同口径：crate 名单是现场发现的，没有 judge 就是 0，
        # 而不是去读一个不存在的文件报环境错误（自测的假树里就没有 judge）。
        "mods_judge": (
            len(re.findall(r"^pub mod ", _read(root, "crates/judge/src/lib.rs"), re.M))
            if "judge" in per
            else 0
        ),
        "cli_cmds": cli_command_count(root),
        "views": view_count(root),
        "hz_catalog": int(_json(root, "docs/ARTIFACT_FACTS.json")["catalogTotal"]),
        # 第二个平台（赛事受限接口 hzdata）那一批的实测，浙江批的 10,767 不是它的对照。
        "hz_theorems": int(_json(root, "docs/ARTIFACT_FACTS.json")["theorems"]),
    }


def render(v) -> str:
    return f"{int(v):,}"


def pct(num: int, den: int, digits: int = 1) -> str:
    return f"{num / den * 100:.{digits}f}%"


# ---------------------------------------------------------------- 判据表

#: 锚点：(文件, 正则)。命名组名即真源键；同一个键在一行里出现多次时用
#: `<key><序号>`，由 GROUP_ALIAS 折回真键。匹配到的文本必须等于实测值。
ANCHORS = [
    # --- README.md：首页与工程规模 ---
    ("README.md", rf"给浙江 (?P<audited>{NUM}) 个数据集做了一次测评"),
    ("README.md", rf"平台已增至 (?P<audited2>{NUM}) 条"),
    ("README.md", rf"(?P<audited3>{NUM}) 体检 / (?P<lag90>{NUM}) 超 90 天未更新 / (?P<schema>{NUM}) 声明不符"),
    ("README.md", rf"读成「(?P<audited4>{NUM}) 条都验过了」"),
    ("README.md", rf"\| \*\*(?P<audited5>{NUM})\*\* \| 纳入体检的数据集"),
    ("README.md", rf"\| \*\*(?P<lag902>{NUM})\*\*（(?P<lag90_pct>[\d.]+%)）"),
    ("README.md", rf"另有 \*\*(?P<all_empty>{NUM})\*\* 个数据集存在"),
    ("README.md", rf"列数不一致 \*\*(?P<mm_count4>{NUM})\*\* \+ 字段集合对不上 \*\*(?P<mm_field3>{NUM})\*\*"),
    ("README.md", rf"所以合在一处报、不单列一个更好看的数，这次 (?P<mm_naming3>{NUM}) 条"),
    ("README.md", rf"数据层 (?P<theorems>{NUM}) 条定理"),
    ("README.md", rf"六个 crate 共 (?P<loc>{NUM}) 行、(?P<files>{NUM}) 个文件"),
    ("README.md", rf"其中前端 (?P<loc_web>{NUM}) 行"),
    ("README.md", rf"(?P<tests>{NUM}) 条测试"),
    ("README.md", rf"(?P<gates>{NUM}) 条门禁"),
    ("README.md", rf"页面只露出 (?P<views>{NUM}) 个视图，但仓库里有 (?P<mods_core>{NUM}) 个 core 模块、(?P<cli_cmds>{NUM}) 个 CLI 子命令"),
    ("README.md", rf"(?P<cli_cmds2>{NUM}) 个命令分五组、(?P<mods_core2>{NUM}) 个模块分四层"),
    ("README.md", rf"证据 (?P<evidence>{NUM}) 份（目录里每一条都能点开自己重算），证明 (?P<proofs>{NUM}) 个"),
    ("README.md", rf"完成：(?P<audited6>{NUM}) 个数据集"),
    ("README.md", rf"完成：(?P<evidence2>{NUM}) 名里 (?P<proofs2>{NUM}) 个可证数据集、(?P<theorems2>{NUM}) 条定理"),
    ("README.md", rf"完成：(?P<reports>{NUM}) 份 Markdown"),
    ("README.md", rf"完成：\*\*(?P<explain>{NUM}) 条\*\*解读"),
    ("README.md", rf"的全量体检（(?P<audited7>{NUM}) 条）"),
    ("README.md", rf"\| (?P<audited8>{NUM}) 条体检明细"),
    ("README.md", rf"\| (?P<theorems3>{NUM}) 条定理（(?P<proofs3>{NUM}) 个数据集）"),
    ("README.md", rf"前端数据（(?P<data_rows>{NUM}) 条明细）"),
    # --- docs/highlights.md：亮点页 ---
    ("docs/highlights.md", rf"### 数据层：(?P<theorems4>{NUM}) 条定理"),
    ("docs/highlights.md", rf"\| `judge` \| (?P<loc_judge>{NUM}) \|"),
    ("docs/highlights.md", rf"\| `core` \| (?P<loc_core>{NUM}) \| (?P<mods_core3>{NUM}) 个模块"),
    ("docs/highlights.md", rf"\| `cli` \| (?P<loc_cli>{NUM}) \|"),
    ("docs/highlights.md", rf"\| `api` \| (?P<loc_api>{NUM}) \|"),
    ("docs/highlights.md", rf"\| `web` \| (?P<loc_web2>{NUM}) \|"),
    ("docs/highlights.md", rf"\| `gates` \| (?P<loc_gates>{NUM}) \|"),
    ("docs/highlights.md", rf"合计 \*\*(?P<loc2>{NUM}) 行、(?P<files2>{NUM}) 个文件\*\*"),
    ("docs/highlights.md", rf"\*\*(?P<tests2>{NUM}) 条测试、(?P<gates2>{NUM}) 条门禁\*\*"),
    ("docs/highlights.md", rf"(?P<audited9>{NUM}) 条目录跑批 \+ (?P<evidence3>{NUM}) 份证据重算"),
    ("docs/highlights.md", rf"WASM，(?P<loc3>{NUM}) 行、(?P<tests3>{NUM}) 条测试"),
    ("docs/highlights.md", rf"xargs -0 wc -l \| tail -1   # (?P<loc4>{NUM})"),
    ("docs/highlights.md", rf"find crates -name '\*\.rs' \| wc -l\s+# (?P<files3>{NUM})"),
    ("docs/highlights.md", rf"grep -c '::'   # (?P<tests4>{NUM})"),
    ("docs/highlights.md", rf"TopProofs\.lean  +# (?P<theorems5>{NUM})"),
    ("docs/highlights.md", rf"——(?P<audited10>{NUM}) 条目录全景 \+ (?P<evidence4>{NUM}) 条样例级深检"),
    # --- docs/highlights.svg：亮点图（文字埋在 <text> 里，锚点靠相邻的句子）---
    ("docs/highlights.svg", rf">(?P<loc5>{NUM})</text>\s*<text[^>]*>行 Rust · (?P<files4>{NUM}) 个文件"),
    ("docs/highlights.svg", rf"judge (?P<loc_judge>{NUM}) · core (?P<loc_core3>{NUM}) · "
     rf"cli (?P<loc_cli3>{NUM}) · api (?P<loc_api3>{NUM}) · web (?P<loc_web4>{NUM}) · "
     rf"gates (?P<loc_gates>{NUM})"),
    ("docs/highlights.svg", rf"最大的一个（(?P<loc_web5>{NUM}) 行）"),
    ("docs/highlights.svg", rf"(?P<tests5>{NUM}) 条测试 · (?P<gates3>{NUM}) 条门禁兜底"),
    ("docs/highlights.svg", rf"(?P<files5>{NUM}) 个文件、(?P<tests6>{NUM}) 条测试、(?P<gates4>{NUM}) 条门禁、"),
    # --- docs/BOUNDARIES_ZH.md：边界与口径 ---
    ("docs/BOUNDARIES_ZH.md", rf"(?P<audited11>{NUM}) 条目录条目"),
    ("docs/BOUNDARIES_ZH.md", rf"\| 规范性 \| 0101 \| 1 条 \| (?P<no_desc2>{NUM}) \|"),
    ("docs/BOUNDARIES_ZH.md", rf"\| 完整性 \| 02 \| 2 条 \| (?P<all_empty>{NUM}) · (?P<empty_over30>{NUM}) \|"),
    ("docs/BOUNDARIES_ZH.md", rf"\| 一致性 \| 04 \| 3 条 \| (?P<mm_count2>{NUM}) · (?P<mm_field>{NUM}) · (?P<mm_naming>{NUM}) \|"),
    ("docs/BOUNDARIES_ZH.md", rf"\| 时效性 \| 05 \| 2 条 \| (?P<stopped>{NUM}) · (?P<overdue>{NUM}) \|"),
    ("docs/BOUNDARIES_ZH.md", rf"\| 可访问性 \| 06 \| 2 条 \| (?P<no_preview>{NUM}) · (?P<header_only>{NUM}) \|"),
    ("docs/BOUNDARIES_ZH.md", rf"整列全空的字段（权重 2），本批 (?P<all_empty2>{NUM}) 条"),
    ("docs/BOUNDARIES_ZH.md", rf"超过 30%（阈值 `EMPTY_RATE_HIGH`），本批 (?P<empty_over302>{NUM}) 条"),
    ("docs/BOUNDARIES_ZH.md", rf"声明列数 ≠ 样例列数（权重 3），本批 (?P<mm_count3>{NUM}) 条"),
    ("docs/BOUNDARIES_ZH.md", rf"部门前缀造成的\s*（权重 3），本批 (?P<mm_field2>{NUM}) 条"),
    ("docs/BOUNDARIES_ZH.md", rf"「房间数」\s*（权重 1），本批 (?P<mm_naming2>{NUM}) 条"),
    ("docs/BOUNDARIES_ZH.md", rf"三条之和 (?P<schema2>{NUM}) 就是"),
    ("docs/BOUNDARIES_ZH.md", rf"「不再更新」，权重 1），本批 (?P<stopped2>{NUM}) 条；"),
    ("docs/BOUNDARIES_ZH.md", rf"\*\*的更新周期仍未更新（只标注，不计分），本批 (?P<overdue2>{NUM}) 条"),
    ("docs/BOUNDARIES_ZH.md", rf"会让 (?P<stopped3>{NUM}) 这个数凭空变大"),
    ("docs/BOUNDARIES_ZH.md", rf"一行数据都没有（只标注），本批 (?P<header_only2>{NUM}) 条"),
    ("docs/BOUNDARIES_ZH.md", rf"(?P<no_preview2>{NUM}) \+ (?P<header_only3>{NUM}) = (?P<nosample>{NUM}) = (?P<audited12>{NUM}) − (?P<with_preview>{NUM})"),
    ("docs/BOUNDARIES_ZH.md", rf"可访问性两条之和 = (?P<nosample2>{NUM}) = (?P<audited13>{NUM}) − (?P<with_preview2>{NUM})"),
    ("docs/BOUNDARIES_ZH.md", rf"本批体检了 (?P<audited14>{NUM}) 条"),
    ("docs/BOUNDARIES_ZH.md", rf"`allEmptyColumnDatasets`\s*(?P<all_empty3>{NUM})、"),
    ("docs/BOUNDARIES_ZH.md", rf"`emptyRateOver30` (?P<empty_over303>{NUM})、"),
    ("docs/BOUNDARIES_ZH.md", rf"`stoppedUpdate` (?P<stopped4>{NUM})、"),
    ("docs/BOUNDARIES_ZH.md", rf"`claimedCycleOverdue` (?P<overdue3>{NUM})、`noDescription` (?P<no_desc3>{NUM})"),
    # --- docs/CAPABILITIES_ZH.md：能力清单 ---
    ("docs/CAPABILITIES_ZH.md", rf"`crates/judge`（(?P<loc_judge2>{NUM}) 行）"),
    ("docs/CAPABILITIES_ZH.md", rf"`crates/gates`（(?P<loc_gates2>{NUM}) 行、(?P<files_gates>{NUM}) 个文件）"),
    ("docs/CAPABILITIES_ZH.md", rf"`crates/core` (?P<loc_core2>{NUM}) 行"),
    ("docs/CAPABILITIES_ZH.md", rf"`crates/cli`（(?P<loc_cli2>{NUM}) 行）"),
    ("docs/CAPABILITIES_ZH.md", rf"`crates/api`（(?P<loc_api2>{NUM}) 行）"),
    ("docs/CAPABILITIES_ZH.md", rf"`crates/web`（(?P<loc_web3>{NUM}) 行、(?P<files_web>{NUM}) 个文件）"),
    ("docs/CAPABILITIES_ZH.md", rf"命令行：(?P<cli_cmds3>{NUM}) 个子命令"),
    ("docs/CAPABILITIES_ZH.md", rf"# (?P<cli_cmds4>{NUM}) 个子命令"),
    ("docs/CAPABILITIES_ZH.md", rf"本批 (?P<audited14>{NUM}) 条"),
    ("docs/CAPABILITIES_ZH.md", rf"站点只露出 (?P<views2>{NUM}) 个视图，而仓库里有 (?P<mods_core4>{NUM}) 个 core 模块、"
     rf"(?P<mods_judge2>{NUM}) 个 judge 模块、(?P<cli_cmds5>{NUM}) 个命令"),
    ("docs/CAPABILITIES_ZH.md", rf"## 三、核心模块：core (?P<mods_core5>{NUM}) 个、judge"),
    ("docs/CAPABILITIES_ZH.md", rf"pub mod' crates/core/src/lib\.rs\s+# (?P<mods_core6>{NUM}) 个模块"),
    ("docs/CAPABILITIES_ZH.md", rf"pub mod' crates/judge/src/lib\.rs\s+# (?P<mods_judge>{NUM}) 个模块"),
    # --- docs/architecture-modules.svg ---
    ("docs/architecture-modules.svg", rf"crates/core · (?P<loc_core4>{NUM}) 行 · (?P<mods_core7>{NUM}) 个模块"),
    ("docs/architecture-modules.svg", rf"crates/cli · (?P<loc_cli4>{NUM}) 行"),
    ("docs/architecture-modules.svg", rf"crates/web · (?P<loc_web6>{NUM}) 行"),
    # --- docs/DEMO_DAY_CARD_ZH.md ---
    ("docs/DEMO_DAY_CARD_ZH.md", rf"(?P<audited15>{NUM})（全量）/ (?P<schema2>{NUM})（字段对不上）/ (?P<lag903>{NUM})"),
    ("docs/DEMO_DAY_CARD_ZH.md", rf"跑完 \*\*(?P<audited16>{NUM})\*\* 个数据集，留下 \*\*(?P<evidence5>{NUM})\*\* 份"),
    ("docs/DEMO_DAY_CARD_ZH.md", rf"\*\*(?P<theorems6>{NUM})\*\* 条定理"),
    ("docs/DEMO_DAY_CARD_ZH.md", rf"(?P<audited17>{NUM}) 个数据集的体检报告"),
    ("docs/DEMO_DAY_CARD_ZH.md", rf"(?P<evidence6>{NUM}) 份原始响应证据 \+ (?P<proofs4>{NUM}) 个数据集的\s*(?P<theorems7>{NUM}) 条定理"),
    ("docs/DEMO_DAY_CARD_ZH.md", rf"未出证的 (?P<unproven>{NUM}) 条"),
    ("docs/DEMO_DAY_CARD_ZH.md", rf"目录给全貌：(?P<audited18>{NUM}) 条按问题分排序"),
    ("docs/DEMO_DAY_CARD_ZH.md", rf"本批 (?P<mm_ok>{NUM}) 条列数一致"),
    # --- docs/QA_POSITIONING_ZH.md ---
    ("docs/QA_POSITIONING_ZH.md", rf"开放平台（(?P<audited19>{NUM}) 条）"),
    ("docs/QA_POSITIONING_ZH.md", rf"交易所（(?P<hz_catalog>{NUM}) 条目录"),
    ("docs/QA_POSITIONING_ZH.md", rf"(?P<audited20>{NUM}) 条里有 (?P<schema3>{NUM}) 条声明列数"),
    ("docs/QA_POSITIONING_ZH.md", rf"`web/TopProofs\.lean`（(?P<theorems8>{NUM}) 条）"),
    ("docs/QA_POSITIONING_ZH.md", rf"内核把 (?P<theorems9>{NUM}) 条定理全过一遍"),
    ("docs/QA_POSITIONING_ZH.md", rf"当前 (?P<theorems10>{NUM}) 条定理覆盖 (?P<proofs5>{NUM}) 个数据集"),
    ("docs/QA_POSITIONING_ZH.md", rf"未出证的 (?P<unproven2>{NUM}) 条"),
    ("docs/QA_POSITIONING_ZH.md", rf"只有 (?P<proofs6>{NUM}) 条出定理"),
    ("docs/QA_POSITIONING_ZH.md", rf"(?P<audited21>{NUM}) 条按问题分排序"),
    # --- PROGRESS.md / ROADMAP.md ---
    ("PROGRESS.md", rf"100% \| (?P<audited22>{NUM}) 条全量"),
    ("PROGRESS.md", rf"(?P<proofs7>{NUM}) 个可证数据集、(?P<theorems11>{NUM}) 条定理 PASS"),
    ("PROGRESS.md", rf"(?P<no_preview3>{NUM}) 条平台侧无样例"),
    ("PROGRESS.md", rf"(?P<hz_catalog2>{NUM}) 条 / 239 页全量枚举"),
    ("PROGRESS.md", rf"整列全空 (?P<all_empty5>{NUM}) / 说明过短 (?P<no_desc4>{NUM}) / 停更 (?P<stopped5>{NUM}) / 逾期 (?P<overdue4>{NUM}) / 空值率 >30% (?P<empty_over304>{NUM})"),
    ("PROGRESS.md", rf"(?P<theorems12>{NUM}) 条 / 45\.6 秒"),
    # 第二个平台那一批的定理数：真源是 `docs/ARTIFACT_FACTS.json`，不是浙江批的 `TopProofs.lean`。
    # 逐字钉住它，通用单位词就不会把这三处 `671` 误当成浙江批的旧值（见下面的区间屏蔽）。
    ("PROGRESS.md", rf"30 条深检、(?P<hz_theorems>{NUM}) 条定理 PASS"),
    ("ROADMAP.md", rf"(?P<hz_theorems2>{NUM}) 条定理 PASS"),
    ("ROADMAP.md", rf"全量 (?P<audited23>{NUM}) 条确定性体检"),
    ("ROADMAP.md", rf"(?P<proofs8>{NUM}) 个可证数据集 (?P<theorems13>{NUM}) 条 Lean 定理"),
    ("ROADMAP.md", rf"(?P<hz_catalog3>{NUM}) 条 /"),
]

#: 同键多次出现时的组名 → 真键。
GROUP_ALIAS = {
    "audited2": "audited", "audited3": "audited", "audited4": "audited",
    "audited5": "audited", "audited6": "audited", "audited7": "audited",
    "audited8": "audited", "audited9": "audited", "audited10": "audited",
    "audited11": "audited", "audited12": "audited", "audited13": "audited",
    "audited14": "audited", "audited15": "audited", "audited16": "audited",
    "audited17": "audited", "audited18": "audited", "audited19": "audited",
    "audited20": "audited", "audited21": "audited", "audited22": "audited",
    "audited23": "audited",
    "lag902": "lag90", "lag903": "lag90",
    "schema2": "schema", "schema3": "schema",
    "all_empty2": "all_empty", "all_empty3": "all_empty",
    "all_empty4": "all_empty", "all_empty5": "all_empty",
    "no_desc4": "no_desc",
    "empty_over302": "empty_over30", "empty_over303": "empty_over30",
    "empty_over304": "empty_over30",
    "stopped2": "stopped", "stopped3": "stopped", "stopped4": "stopped",
    "stopped5": "stopped",
    "overdue2": "overdue", "overdue3": "overdue", "overdue4": "overdue",
    "no_preview2": "no_preview", "no_preview3": "no_preview",
    "header_only2": "header_only", "header_only3": "header_only",
    "mm_count2": "mm_count", "mm_count3": "mm_count",
    "mm_field2": "mm_field", "mm_naming2": "mm_naming",
    "mm_count4": "mm_count", "mm_field3": "mm_field", "mm_naming3": "mm_naming",
    "no_desc2": "no_desc", "no_desc3": "no_desc", "with_preview2": "with_preview",
    "theorems2": "theorems", "theorems3": "theorems", "theorems4": "theorems",
    "theorems5": "theorems", "theorems6": "theorems", "theorems7": "theorems",
    "theorems8": "theorems", "theorems9": "theorems", "theorems10": "theorems",
    "theorems11": "theorems", "theorems12": "theorems", "theorems13": "theorems",
    "proofs2": "proofs", "proofs3": "proofs", "proofs4": "proofs",
    "proofs5": "proofs", "proofs6": "proofs", "proofs7": "proofs", "proofs8": "proofs",
    "evidence2": "evidence", "evidence3": "evidence", "evidence4": "evidence",
    "evidence5": "evidence", "evidence6": "evidence",
    "explain": "evidence", "data_rows": "evidence", "reports": "reports",
    "loc2": "loc", "loc3": "loc", "loc4": "loc", "loc5": "loc",
    "files2": "files", "files3": "files", "files10": "files",
    "files4": "files", "files5": "files",
    "tests5": "tests", "tests6": "tests",
    "gates3": "gates", "gates4": "gates",
    "loc_core2": "loc_core", "loc_cli2": "loc_cli", "loc_api2": "loc_api",
    "loc_web2": "loc_web", "loc_web3": "loc_web",
    "loc_core3": "loc_core", "loc_core4": "loc_core",
    "loc_cli3": "loc_cli", "loc_cli4": "loc_cli",
    "loc_api3": "loc_api",
    "loc_judge2": "loc_judge",
    "loc_gates2": "loc_gates",
    "loc_web4": "loc_web", "loc_web5": "loc_web", "loc_web6": "loc_web",
    "mods_core2": "mods_core", "mods_core3": "mods_core",
    "mods_core4": "mods_core", "mods_core5": "mods_core",
    "mods_core6": "mods_core", "mods_core7": "mods_core",
    "mods_judge2": "mods_judge",
    "views2": "views",
    "cli_cmds2": "cli_cmds", "cli_cmds3": "cli_cmds", "cli_cmds4": "cli_cmds",
    "cli_cmds5": "cli_cmds",
    "hz_catalog2": "hz_catalog", "hz_catalog3": "hz_catalog",
    "hz_theorems2": "hz_theorems",
    "unproven2": "unproven",
    "gates2": "gates", "tests2": "tests", "tests3": "tests", "tests4": "tests",
    "nosample": None, "nosample2": None,  # 等式项，交给 INVARIANTS 判
}

#: 派生百分比：组名 → (分子键, 分母键, 小数位)。
PCT = {"lag90_pct": ("lag90", "audited", 1)}

#: 通用单位词：(正则, 真源键)。上下文唯一，范围内新写一句也自动被核。
GLOBALS = [
    (rf"({NUM}) 条定理", "theorems"),
    (rf"({NUM}) 条测试", "tests"),
    (rf"({NUM}) 个测试用例", "tests"),
    (rf"({NUM}) 个可证数据集", "proofs"),
    (rf"({NUM}) 道门禁", "gates"),
    (rf"({NUM}) 条门禁", "gates"),
    (rf"未出证的 ({NUM}) 条", "unproven"),
]

#: 被取代的旧值：出现在范围内文档即红（同行有 headline-ok 除外）。
#: 只收「同一个事实的上一版」——历史批次的实测、事故教学里的错数不进这张表。
#: `gates` 的旧值刻意不进表：这张表按数字边界匹配、不看语境，而 `60` 在范围内有
#: 20 处与门禁数无关的命中（D60 决策编号、`60 dpi`、`60 秒`、`62→60 个文件` 的迁移
#: 实数、architecture.svg 的 `x="60"` 坐标），加进去会当场把那些位置染红。这个数随
#: 文档改动漂移：2026-12-10 主干实测 20 处，用 `check(retired={"gates": ["60"]})` 复算。
#: 门禁数写错仍会被 GLOBALS 里「N 条门禁 / N 道门禁」那两条按语境抓住，只是报错文案不同。
RETIRED = {
    "audited": ["24,322", "24,395", "24,049"],
    "theorems": ["9,714", "10,731"],
    "tests": ["1,484", "1,494", "1,440", "1,589", "1,642"],
    "loc": ["73,235", "71,307", "78,291", "84,430"],
    "loc_web": ["41,300", "40,929", "43,740", "43,746"],
    "loc_core": ["25,224"],
    "loc_cli": ["5,495"],
}


def invariants(F: dict):
    return [
        ("报告数 == 证据数（出证据的都有报告）", F["reports"] == F["evidence"]),
        ("证据目录数 == summary.evidenceCount", F["evidence_dirs"] == F["evidence"]),
        ("证明 ⊆ 证据（proofCount ≤ evidenceCount）", F["proofs"] <= F["evidence"]),
        (
            "无样例两条之和 == audited − withPreview",
            F["no_preview"] + F["header_only"] == F["audited"] - F["with_preview"],
        ),
        (
            "schemaMismatch == 列数不一致 + 字段集合不一致 + 仅命名不一致",
            F["schema"] == F["mm_count"] + F["mm_field"] + F["mm_naming"],
        ),
        ("unproven == audited − proofCount", F["unproven"] == F["audited"] - F["proofs"]),
        (
            "合计行数 == 各 crate 之和",
            F["loc"]
            == F["loc_core"]
            + F["loc_cli"]
            + F["loc_api"]
            + F["loc_web"]
            + F["loc_judge"]
            + F["loc_gates"],
        ),
    ]


# ---------------------------------------------------------------- 判定


def check(root=ROOT, scope=None, anchors=None, globls=None, retired=None):
    """返回 (rows, problems, env)。problems 走退出码 1，env 走退出码 2。"""
    scope = SCOPE if scope is None else scope
    anchors = ANCHORS if anchors is None else anchors
    globls = GLOBALS if globls is None else globls
    retired = RETIRED if retired is None else retired
    try:
        F = facts(root)
    except EnvError as exc:
        return [], [], [str(exc)]
    except (KeyError, TypeError, ValueError) as exc:
        return [], [], [f"真源算不出来（产物形状不对）：{exc}"]

    rows, env = [], []
    texts = {}
    #: 锚点已经逐字判过的区间：通用单位词不再在同一位置重判一次。
    # 没这层屏蔽，`671 条定理 PASS`（另一个批次的真数）会被「N 条定理」
    # 这条通用规则拉去和浙江批对，只能靠加 `headline-ok` 逐处压住。
    covered = {}
    #: 按位置归堆：同一行常同时被锚点、通用单位词、RETIRED 三层命中，
    # 「N 处不合格」必须数的是位置，否则一句旧话报三条，读的人以为有七十件事要做。
    buckets: dict = {}

    def problem(loc, msg):
        bucket = buckets.setdefault(loc, [])
        if msg not in bucket:
            bucket.append(msg)

    def load(rel):
        if rel not in texts:
            p = root / rel
            if not p.exists():
                problem(rel, "范围内的文档不存在")
                texts[rel] = ""
            else:
                texts[rel] = p.read_text(encoding="utf-8", errors="replace")
        return texts[rel]

    def lineno(text, pos):
        return text.count("\n", 0, pos) + 1

    def allowed(text, pos):
        """这一行是否被 `headline-ok: 理由` 放行；理由太短不算。"""
        start = text.rfind("\n", 0, pos) + 1
        end = text.find("\n", pos)
        line = text[start : len(text) if end < 0 else end]
        m = OK.search(line)
        return (len(m.group(1)) >= 4, m.group(1)) if m else (False, None)

    for rel, pat in anchors:
        text = load(rel)
        hits = list(re.finditer(pat, text))
        if not hits:
            problem(
                rel,
                f"锚点丢失：`{pat[:56]}` 一条都没匹配上"
                "（句子被删了或改了写法；门禁不能因为看不见就判通过）",
            )
            continue
        for h in hits:
            covered.setdefault(rel, []).append((h.start(), h.end()))
            ok, reason = allowed(text, h.start())
            if ok:
                rows.append((rel, lineno(text, h.start()), "放行", reason, True))
                continue
            for key, got in h.groupdict().items():
                if got is None:
                    continue
                if key in PCT:
                    nk, dk, digits = PCT[key]
                    real, want = f"{nk}_pct", pct(F[nk], F[dk], digits)
                else:
                    real = GROUP_ALIAS.get(key, key)
                    if real is None:
                        continue
                    if real not in F:
                        problem(rel, f"锚点引用了不存在的真源键 `{real}`")
                        continue
                    want = render(F[real])
                good = got == want
                rows.append((rel, lineno(text, h.start()), real, f"{got} → {want}", good))
                if not good:
                    problem(
                        f"{rel}:{lineno(text, h.start())}",
                        f"`{real}` 正文写 `{got}`，实测是 `{want}`",
                    )

    for rel in scope:
        text = load(rel)
        spans = covered.get(rel, [])
        for pat, key in globls:
            for h in re.finditer(pat, text):
                if allowed(text, h.start())[0]:
                    continue
                if any(s <= h.start(1) < e for s, e in spans):
                    continue
                got = h.group(1)
                want = render(F[key])
                if got != want:
                    problem(
                        f"{rel}:{lineno(text, h.start())}",
                        f"`{h.group(0)}` 的 `{key}` 写 `{got}`，实测是 `{want}`",
                    )

    for key, stale in retired.items():
        for val in stale:
            if val == render(F[key]):
                problem("RETIRED", f"`{key}` 的 `{val}` 已是当前值，从表里删掉")
                continue
            for rel in scope:
                text = load(rel)
                for m in re.finditer(rf"(?<![\d,]){re.escape(val)}(?![\d,])", text):
                    if allowed(text, m.start())[0]:
                        continue
                    problem(
                        f"{rel}:{lineno(text, m.start())}",
                        f"还写着 `{val}`，那是 `{key}` 的旧值（当前 `{render(F[key])}`）",
                    )

    for desc, holds in invariants(F):
        rows.append(("-", 0, "等式", desc, holds))
        if not holds:
            problem("口径等式", f"不成立：{desc}（逐数看 `--facts`）")

    problems = [f"{loc}：{'；'.join(msgs)}" for loc, msgs in _ordered(buckets)]
    return rows, problems, env


def _ordered(buckets):
    """文件与行号排序；不是 `文件:行` 的（等式、RETIRED、锚点丢失）排最后。"""

    def key(loc):
        m = re.match(r"^(.*?):(\d+)$", loc)
        return (0, m.group(1), int(m.group(2))) if m else (1, loc, 0)

    return sorted(buckets.items(), key=lambda kv: key(kv[0]))


# ---------------------------------------------------------------- 自测


FIXTURE = {
    "web/data.json": json.dumps(
        {
            "total": 1234,
            "summary": {
                "audited": 1234,
                "withPreview": 1000,
                "proofCount": 40,
                "evidenceCount": 50,
                "allEmptyColumnDatasets": 60,
                "emptyRateOver30": 70,
                "stoppedUpdate": 80,
                "schemaMismatch": 90,
                "lagOver90Days": 110,
                "lagOver365Days": 120,
                "mismatchKinds": {"一致": 900},
            },
            "checks": [
                {"id": "schema-count", "hits": 55},
                {"id": "schema-field-set", "hits": 25},
                {"id": "schema-naming-only", "hits": 10},
                {"id": "no-preview", "hits": 100},
                {"id": "preview-header-only", "hits": 134},
                {"id": "overdue-claim", "hits": 150},
                {"id": "desc-too-short", "hits": 15},
            ],
        }
    ),
    "web/TopProofs.lean": "theorem a : True := by trivial\ntheorem b : True := by trivial\n",
    "web/manifest.json": json.dumps({"digest": "d" * 64, "entries": []}),
    "docs/ARTIFACT_FACTS.json": json.dumps({"catalogTotal": 777, "theorems": 671}),
    "Justfile": 'gates := "fmt clippy test"\n',
    "crates/core/src/lib.rs": "pub mod a;\npub mod b;\npub mod c;\n",
    "crates/cli/src/main.rs": "pub(crate) enum Command {\n    Audit,\n    Report,\n}\n",
    "crates/core/src/lib_t.rs": "#[test]\nfn t1() {}\n#[test]\n#[ignore]\nfn t2() {}\n",
    "crates/web/src/state/router.rs": (
        "pub(crate) enum Route {\n    List,\n    Detail(String),\n    NotFound,\n}\n"
    ),
}

FIX_ANCHORS = [
    ("FIX.md", rf"共 (?P<audited>{NUM}) 条，(?P<theorems>\d+) 条定理"),
    ("FIX.md", rf"(?P<tests>\d+) 条测试、(?P<gates>\d+) 条门禁"),
    ("FIX.md", rf"(?P<mods_core>\d+) 个模块、(?P<cli_cmds>\d+) 个子命令、(?P<views>\d+) 个视图"),
    ("FIX.md", rf"(?P<lag90_pct>[\d.]+%)"),
]

FIX_GLOBALS = [(rf"({NUM}) 条定理", "theorems"), (rf"({NUM}) 条测试", "tests")]

#: 110 / 1234 = 8.9%，与 FIX_ANCHORS 里的 `lag90_pct` 对上。
#: 最后一句没锚点，专给「通用单位词」层验：它必须能抓住没逐字钉住的新句子。
FIX_GOOD = (
    "共 1,234 条，2 条定理\n1 条测试、3 条门禁\n"
    "3 个模块、2 个子命令、2 个视图\n8.9%\n另一句没锚点的 2 条定理\n"
)


def selftest() -> int:
    """造一棵假树验机制：改错数会红、删句子会红、空理由不放行、缺产物报环境。"""
    import tempfile

    fails = []
    with tempfile.TemporaryDirectory() as td:
        root = pathlib.Path(td)
        for rel, content in FIXTURE.items():
            p = root / rel
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_text(content, encoding="utf-8")
        for d in ("web/reports", "web/evidence"):
            (root / d).mkdir(parents=True, exist_ok=True)
        for i in range(50):
            (root / "web/reports" / f"r{i}.md").write_text("x\n", encoding="utf-8")
            (root / "web/evidence" / f"e{i}").mkdir(exist_ok=True)

        def run(doc: str):
            (root / "FIX.md").write_text(doc, encoding="utf-8")
            return check(
                root,
                scope=["FIX.md"],
                anchors=FIX_ANCHORS,
                globls=FIX_GLOBALS,
                retired={"theorems": ["9,999"]},
            )

        _, probs, env = run(FIX_GOOD)
        if probs or env:
            fails.append(f"正例被误判：{probs} {env}")

        _, probs, _ = run(FIX_GOOD.replace("共 1,234 条", "共 1,235 条"))
        if not any("audited" in p for p in probs):
            fails.append("改错头条数没被抓到")

        _, probs, _ = run(FIX_GOOD.replace("另一句没锚点的 2 条定理", "另一句没锚点的 3 条定理"))
        if not any("的 `theorems` 写" in p for p in probs):
            fails.append("通用单位词没抓到无锚点句子里改错的定理数")

        _, probs, _ = run("什么数字都没有\n")
        if not any("锚点丢失" in p for p in probs):
            fails.append("删掉整句锚点没被判红")

        _, probs, _ = run(
            FIX_GOOD.replace(
                "共 1,234 条，2 条定理",
                "共 9,999 条，2 条定理<!--headline-ok: x -->",
            )
        )
        if not any("audited" in p for p in probs):
            fails.append("空理由的放行标注被当成了有效豁免")

        _, probs, _ = run(
            FIX_GOOD.replace(
                "共 1,234 条，2 条定理",
                "共 9,999 条，2 条定理<!--headline-ok: 上一批的实测值，保留作对照 -->",
            )
        )
        if any("audited" in p for p in probs):
            fails.append("写了理由的放行没生效")

        _, probs, _ = run(FIX_GOOD + "旧批 9,999 条留着作对照\n")
        if not any("旧值" in p for p in probs):
            fails.append("RETIRED 表里的旧值没被抓到")
        (root / "web/data.json").unlink()
        _, probs, env = run(FIX_GOOD)
        if not env:
            fails.append("真源缺失没被归为环境问题")
        if any("正文写" in p for p in probs):
            fails.append("缺产物被误判成文档数字写错")
        (root / "web/data.json").write_text(FIXTURE["web/data.json"], encoding="utf-8")
        # 等式：把 no-preview 改成对不上，必须红
        bad = json.loads(FIXTURE["web/data.json"])
        bad["checks"] = [dict(c) for c in bad["checks"]]
        for c in bad["checks"]:
            if c["id"] == "no-preview":
                c["hits"] = 1
        (root / "web/data.json").write_text(json.dumps(bad), encoding="utf-8")
        _, probs, _ = run(FIX_GOOD)
        if not any("等式" in p for p in probs):
            fails.append("口径等式被破坏没被判红")
    for f in fails:
        print(f"  ✗ {f}")
    if fails:
        print(f"自测失败：{len(fails)} 条不对")
        return 1
    print("自测通过：改错数会红、删句子会红、空理由不放行、等式会红、缺产物单独报环境。")
    return 0


def main(argv) -> int:
    if "--selftest" in argv:
        return selftest()
    if "--facts" in argv:
        try:
            for k, v in sorted(facts().items()):
                print(f"{k:<14} {render(v)}")
        except EnvError as exc:
            print(f"  ⚠ {exc}", file=sys.stderr)
            return 2
        return 0
    rows, problems, env = check()
    if env:
        for e in env:
            print(f"  ⚠ {e}", file=sys.stderr)
        print("无法核对：真源缺失或读不了（这不是文档的问题）。", file=sys.stderr)
        return 2
    if "--list" in argv:
        for rel, line, key, verdict, ok in rows:
            print(f"  {'✓' if ok else '✗'} {rel}:{line} {key} {verdict}")
    print(
        f"头条数：{len(rows)} 条结论（{sum(1 for r in rows if r[4])} 条对上），"
        f"{len(problems)} 处不合格"
    )
    for p in problems:
        print(f"  ✗ {p}")
    if problems:
        print(
            "改文档；确要留旧值的（历史批次实测、事故教学里那两个错数），"
            "在同一行加 `<!--headline-ok: 理由-->`。"
        )
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
