#!/usr/bin/env bash
# 不变量与门禁的对齐检查：`AGENTS.md` 里每条不变量，都必须在 `invariants.toml`
# 挂上凭据，且凭据真的挂在 `just check` 的闸门里。
#
# 为什么需要这道门禁：文档里的不变量只是声明。项目有过一次真实失真——
# 不变量 5 写着「证明 ⊆ 证据」，审计文档也写「有门禁复核」，但当时没有任何
# 检查在守它。声明与约束之间的缝，只有被机器逐条对齐过才补得上。
#
# 用法：
#   bash scripts/check-invariants.sh              # 检查本仓库
#   bash scripts/check-invariants.sh --selftest   # 先证明检查器本身会红
#   bash scripts/check-invariants.sh --root DIR   # 指定仓库根（自测用）
# 退出码：0 = 全部对齐；1 = 有不变量没被守住；2 = 输入缺失或格式变了。
set -euo pipefail
. "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/lib/py.sh"

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

exec python3 - "$@" <<'PY'
import re
import sys
import tempfile
from pathlib import Path

try:
    import tomllib
except ModuleNotFoundError:  # python < 3.11
    print("需要 python3.11+（tomllib）", file=sys.stderr)
    sys.exit(2)

KNOWN_KEYS = {"id", "title", "kind", "gates", "witness", "unique", "why", "review"}


class BadInput(Exception):
    """输入缺失或格式变了：这是脚本看不懂，不是门禁红。"""


def parse_agents(path: Path) -> dict[int, str]:
    """从 AGENTS.md 的「## 项目不变量」章节取出 (编号 → 粗体标题)。"""
    text = path.read_text(encoding="utf-8")
    m = re.search(r"^## 项目不变量\s*$", text, re.M)
    if not m:
        raise BadInput(f"{path} 里找不到「## 项目不变量」章节")
    body = text[m.end() :]
    nxt = re.search(r"^## ", body, re.M)
    if nxt:
        body = body[: nxt.start()]
    items: dict[int, str] = {}
    for line in body.splitlines():
        mm = re.match(r"^\s*(\d+)\.\s+\*\*(.+?)\*\*", line)
        if mm:
            items[int(mm.group(1))] = mm.group(2).strip()
    if not items:
        raise BadInput(f"{path} 的「项目不变量」章节里没解析出编号条目")
    return items


def check_deps(root: Path) -> set[str]:
    """`just check` 的门禁清单。

    清单现在写在 Justfile 的 `gates := "..."` 变量里（`check` 只负责把它交给
    计时脚本），所以先读变量；读不到再退回旧的 `check:` 依赖写法——负向自测
    用的小 Justfile 就是旧写法，两条路都得能解析。
    """
    text = (root / "Justfile").read_text(encoding="utf-8")
    m = re.search(r'^gates[ \t]*:=[ \t]*"([^"]+)"', text, re.M)
    if m:
        if not m.group(1).split():
            raise BadInput("Justfile 的 `gates` 变量是空的：空清单上的「全部通过」是假绿")
        return set(m.group(1).split())
    m = re.search(r"^check:[ \t]*(.+)$", text, re.M)
    if not m:
        raise BadInput("Justfile 里既没有 `gates := \"...\"`，也没有 `check:` 目标")
    return set(m.group(1).split())


def has_symbol(path: Path, sym: str) -> bool:
    """文件里是否出现这个标识符（按整词匹配，避免 `row` 命中 `rows`）。"""
    text = path.read_text(encoding="utf-8", errors="replace")
    return re.search(rf"(?<![A-Za-z0-9_]){re.escape(sym)}(?![A-Za-z0-9_])", text) is not None


def count_literal(root: Path, needle: str) -> list[str]:
    """字面量在 crates/ 下的 .rs 文件里哪些出现过（按文件去重）。"""
    hits = []
    for p in sorted((root / "crates").rglob("*.rs")):
        if "target" in p.parts:
            continue
        if needle in p.read_text(encoding="utf-8", errors="replace"):
            hits.append(str(p.relative_to(root)))
    return hits


def check(root: Path) -> tuple[list[str], list[tuple[int, str, str]], int, int]:
    """返回 (问题列表, 表格行, 自动条数, 人工条数)。"""
    agents = parse_agents(root / "AGENTS.md")
    toml_path = root / "invariants.toml"
    try:
        data = tomllib.loads(toml_path.read_text(encoding="utf-8"))
    except FileNotFoundError as e:
        raise BadInput(f"缺少 {toml_path}") from e
    except tomllib.TOMLDecodeError as e:
        raise BadInput(f"{toml_path} 不是合法 TOML：{e}") from e

    deps = check_deps(root)
    entries = data.get("invariant", [])
    max_manual = data.get("max_manual")
    if not isinstance(max_manual, int):
        raise BadInput("invariants.toml 缺 `max_manual`（整数）：没有上限就挡不住「没门禁」变默认")

    problems: list[str] = []
    rows: list[tuple[int, str, str]] = []

    # 1. 编号集合必须与 AGENTS.md 一致。
    ids = [e.get("id") for e in entries]
    dup = sorted({i for i in ids if ids.count(i) > 1}, key=str)
    if dup:
        problems.append(f"invariants.toml 有重复 id：{dup}")
    reg = {i for i in ids if isinstance(i, int)}
    for missing in sorted(set(agents) - reg):
        problems.append(f"不变量 {missing}「{agents[missing]}」在 AGENTS.md 里，却没登记门禁")
    for extra in sorted(reg - set(agents)):
        problems.append(f"invariants.toml 登记了 {extra}，但 AGENTS.md 的「项目不变量」里没有这一条")

    auto = manual = 0
    for e in entries:
        i = e.get("id")
        if not isinstance(i, int):
            problems.append(f"有条目缺整数 id：{e}")
            continue
        unknown = set(e) - KNOWN_KEYS
        if unknown:
            problems.append(f"不变量 {i} 有条目看不懂的键 {sorted(unknown)}（拼错？）")
        title = str(e.get("title", ""))
        if i in agents and title != agents[i]:
            problems.append(
                f"不变量 {i} 的标题与 AGENTS.md 不一致：\n"
                f"    AGENTS.md：{agents[i]}\n"
                f"    登记表  ：{title}"
            )
        kind = e.get("kind")
        if kind == "auto":
            auto += 1
            gates = e.get("gates", [])
            if not gates:
                problems.append(f"不变量 {i} 标了 auto 却没有 gates")
            for g in gates:
                if g not in deps:
                    problems.append(
                        f"不变量 {i} 的门禁 `{g}` 不在 `just check` 的依赖里：写了也没人跑它"
                    )
            witness = e.get("witness", [])
            if not witness:
                problems.append(f"不变量 {i} 标了 auto 却没有 witness（凭什么说它被守住？）")
            for w in witness:
                path_s, _, sym = w.partition("::")
                p = root / path_s
                if not p.is_file():
                    problems.append(f"不变量 {i} 的凭据文件不存在：{path_s}（门禁或测试被删了？）")
                elif sym and not has_symbol(p, sym):
                    problems.append(f"不变量 {i} 的凭据里找不到符号 `{sym}`：{path_s}")
            for needle in e.get("unique", []):
                hits = count_literal(root, needle)
                if len(hits) != 1:
                    problems.append(
                        f"不变量 {i} 要求 `{needle}` 只出现一次，实际 {len(hits)} 个文件有：{hits}"
                    )
            gate_text = " + ".join(gates) if gates else "（无）"
            rows.append((i, "auto", f"{gate_text} → {', '.join(e.get('witness', []))}"))
        elif kind == "manual":
            manual += 1
            for key in ("why", "review"):
                if not str(e.get(key, "")).strip():
                    problems.append(f"不变量 {i} 标了 manual，必须写 `{key}`：说清为什么自动化不了")
            rows.append((i, "manual", "人工守（无自动门禁）"))
        else:
            problems.append(f"不变量 {i} 的 kind 只能是 auto / manual，实际是 {kind!r}")

    if manual > max_manual:
        problems.append(
            f"没有自动门禁的不变量有 {manual} 条，超过上限 {max_manual}。"
            "要么补门禁，要么在 diff 里显式调大 max_manual 并说明理由"
        )
    return problems, rows, auto, manual


# ---------------------------------------------------------------- 自测

AUTO_ONLY = """
max_manual = 1

[[invariant]]
id = 1
title = "字段分类只有一处实现"
kind = "auto"
gates = ["test"]
witness = ["crates/core/src/x.rs::classify"]
unique = ["fn classify("]

[[invariant]]
id = 2
title = "基准日 `NOW_YMD` 是常量"
kind = "auto"
gates = ["check-thresholds"]
witness = ["crates/core/src/x.rs"]
unique = ["const NOW_YMD"]
"""

MANUAL_3 = """
[[invariant]]
id = 3
title = "样例级"
kind = "manual"
why = "措辞漂移不可机械判定"
review = "改文案时人工核对"
"""

MANUAL_4 = """
[[invariant]]
id = 4
title = "额外一条人工守的"
kind = "manual"
why = "同样不可机械判定"
review = "review 时人工核对"
"""

GOOD = AUTO_ONLY + MANUAL_3


def write_fixture(
    root: Path, invariants: str, agents_extra: str = "", extra_files: dict[str, str] | None = None
) -> None:
    (root / "crates/core/src").mkdir(parents=True, exist_ok=True)
    (root / "crates/core/src/x.rs").write_text(
        "pub fn classify(d: &i32) -> i32 { *d }\nconst NOW_YMD: i32 = 1;\n", encoding="utf-8"
    )
    for rel, body in (extra_files or {}).items():
        p = root / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(body, encoding="utf-8")
    (root / "Justfile").write_text(
        "check: fmt-check test check-thresholds\n    echo ok\n", encoding="utf-8"
    )
    (root / "AGENTS.md").write_text(
        "## 项目不变量\n\n"
        "1. **字段分类只有一处实现**：只有一处。\n"
        "2. **基准日 `NOW_YMD` 是常量**：保证复现。\n"
        "3. **样例级**：不是全量。\n" + agents_extra + "\n## 分层边界\n\n- 无关内容\n",
        encoding="utf-8",
    )
    (root / "invariants.toml").write_text(invariants, encoding="utf-8")


def selftest() -> int:
    """用合成仓库证明检查器会红。正向全绿只说明它跑得动，不说明它有约束力。"""
    dup_id = GOOD + "\n[[invariant]]\nid = 1\ntitle = \"字段分类只有一处实现\"\nkind = \"auto\"\n"
    cases = [
        ("正向基线", GOOD, "", {}, 0, None),
        ("少登记一条", AUTO_ONLY, "", {}, 1, "却没登记门禁"),
        ("标题漂移", GOOD.replace('title = "样例级"', 'title = "样例级别"'), "", {}, 1, "不一致"),
        ("门禁不在 check 里", GOOD.replace('gates = ["test"]', 'gates = ["smoke"]'), "", {}, 1, "不在 `just check`"),
        (
            "凭据文件被删",
            GOOD.replace('witness = ["crates/core/src/x.rs"]', 'witness = ["crates/core/src/gone.rs"]'),
            "",
            {},
            1,
            "凭据文件不存在",
        ),
        ("符号不存在", GOOD.replace("x.rs::classify", "x.rs::classify_v2"), "", {}, 1, "找不到符号 `classify_v2`"),
        (
            "实现被复制成第二份",
            GOOD,
            "",
            {"crates/core/src/y.rs": "fn classify(d: &i32) -> i32 { *d }\n"},
            1,
            "只出现一次",
        ),
        ("重复 id", dup_id, "", {}, 1, "重复 id"),
        ("人工上限被突破", GOOD + MANUAL_4, "4. **额外一条人工守的**：另一条。\n", {}, 1, "超过上限"),
    ]

    failed = 0
    with tempfile.TemporaryDirectory() as tmp:
        for idx, (name, spec, agents_extra, extra, want_rc, needle) in enumerate(cases):
            root = Path(tmp) / f"case{idx}"
            write_fixture(root, spec, agents_extra, extra)
            try:
                problems, _, _, _ = check(root)
            except BadInput as e:
                print(f"  FAIL  {name}：输入错误 {e}")
                failed += 1
                continue
            rc = 1 if problems else 0
            ok = rc == want_rc and (needle is None or any(needle in p for p in problems))
            print(f"  {'PASS' if ok else 'FAIL'}  {name}")
            if not ok:
                failed += 1
                print(f"        期望 rc={want_rc} 且报错含「{needle}」，实际 rc={rc}")
                for p in problems:
                    print(f"        {p}")
    if failed:
        print(f"自测失败：{failed} / {len(cases)} 个场景没按预期反应", file=sys.stderr)
        return 1
    print(f"自测通过：{len(cases)} 个场景（含 {len(cases) - 1} 种破坏）都按预期反应")
    return 0


def main(argv: list[str]) -> int:
    root = Path(".")
    if "--root" in argv:
        root = Path(argv[argv.index("--root") + 1])
    root = root.resolve()
    if "--selftest" in argv:
        return selftest()

    try:
        problems, rows, auto, manual = check(root)
    except BadInput as e:
        print(f"FAIL 输入不可读：{e}", file=sys.stderr)
        return 2

    width = max((len(f"{i}") for i, _, _ in rows), default=1)
    for i, kind, detail in rows:
        print(f"  不变量 {i:>{width}}  {kind:<6}  {detail}")

    if problems:
        print()
        for p in problems:
            print(f"FAIL {p}")
        print(f"\n== {len(problems)} 处不对齐", file=sys.stderr)
        return 1
    print(f"\n== 全部对齐：自动 {auto} 条 / 人工 {manual} 条（上限见 max_manual）")
    return 0


sys.exit(main(sys.argv[1:]))
PY
