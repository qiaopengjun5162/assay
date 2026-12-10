#!/usr/bin/env python3
"""100 项任务图的自检器 —— 计划本身也要能被判死。

为什么需要它：一份「100 个小任务」的清单最容易烂在两处。
一是**假**：IDs 重复、依赖成环、验收写成「做完就行」；
二是**不能并行**：同一波次里两个任务改同一个文件，派给两个 Agent 就是互相覆盖。
所以这里把四件事写成机器可判的：

  1. 100 个任务，ID 形如 T001..T100，唯一且不跳号
  2. 依赖必须存在、不许自指、不许成环；波次由依赖算出，不手写
  3. 同一波次内 `files` 两两不相交（这才是「可并行」的硬条件）
  4. 每项都有可执行验收；受外部条件阻塞的必须写清卡在哪

用法：
  python3 scripts/task-graph.py --check    # 校验 + 两份文档是否过期（CI/just 用这个）
  python3 scripts/task-graph.py --sync     # 重写生成块（任务图文档 + 第一页的进度）
  python3 scripts/task-graph.py --status   # 只看进度与阻塞（图不合法时退出 1）
  python3 scripts/task-graph.py --md       # 只打印生成块

退出码：0 通过；1 有校验失败或文档过期；2 环境/参数问题。
"""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
GRAPH = ROOT / "tasks" / "task_graph.json"
DOC = ROOT / "docs" / "TASK_GRAPH_100.md"
BEGIN = "<!-- TASKGRAPH:BEGIN 由 scripts/task-graph.py 生成，别手改这一段 -->"
END = "<!-- TASKGRAPH:END -->"

#: 第一页（`docs/START_HERE_ZH.md`，给第一次打开仓库的 AI）里也有进度数字。
#: 那两个数字手抄一次就过期一次，而这份文档恰好是别人判断「还剩多少」的唯一依据——
#: 抄错的进度比没有进度更坏：下一个人会照着过期数字决定要不要开工。
#: 所以它也由本脚本生成，并且 `--check` 会比对：文档过期 = 红。
FIRST = ROOT / "docs" / "START_HERE_ZH.md"
FBEGIN = "<!-- PROGRESS:BEGIN 由 scripts/task-graph.py --sync 生成，别手改 -->"
FEND = "<!-- PROGRESS:END -->"

EXPECTED = 100
ID_RE = re.compile(r"^T\d{3}$")
ALLOWED_PREFIXES = (
    "crates/",
    "docs/",
    "scripts/",
    "tasks/",
    "lean/",
    ".github/",
    ".config/",
    "Justfile",
    # 根目录的对外文档也是「一个任务只动一个文件」的对象，
    # 例如 CONTRIBUTING.md（弃用流程）与 README.md（命令实跑）。
    "CONTRIBUTING.md",
    "README.md",
)

# 方向的中文名与展示顺序（JSON 里只存英文 key，避免两处写死顺序）
AREAS = [
    ("facts", "事实来源"),
    ("rules", "判定与规则"),
    ("proof", "证明与证据"),
    ("artifacts", "产物与聚合"),
    ("site", "站点与交互"),
    ("cli", "命令与接口"),
    ("gates", "门禁与测试"),
    ("ops", "运维与可复现"),
    ("docs", "文档与口径"),
    ("trust", "信任闭环"),
]
AREA_NAME = dict(AREAS)
KINDS = {
    "gap": "补缺口",
    "harden": "加固",
    "gate": "新门禁",
    "verify": "求证据",
    "doc": "口径",
}
SIZES = {"S": "小", "M": "中", "L": "大"}


def load() -> dict:
    if not GRAPH.is_file():
        sys.exit(f"找不到 {GRAPH.relative_to(ROOT)}")
    with GRAPH.open(encoding="utf-8") as f:
        return json.load(f)


def waves_of(tasks: list[dict]) -> tuple[dict[str, int], list[str]]:
    """按依赖算波次，同时查环。返回 (id→波次, 错误)。"""
    by_id = {t["id"]: t for t in tasks}
    wave: dict[str, int] = {}
    errors: list[str] = []
    stack: list[str] = []
    on_stack: set[str] = set()

    def visit(tid: str) -> int:
        if tid in wave:
            return wave[tid]
        if tid in on_stack:
            cyc = " → ".join(stack[stack.index(tid) :] + [tid])
            errors.append(f"依赖成环：{cyc}")
            return 0
        on_stack.add(tid)
        stack.append(tid)
        deps = [d for d in by_id[tid]["deps"] if d in by_id]
        w = 1 + max((visit(d) for d in deps), default=0)
        stack.pop()
        on_stack.discard(tid)
        wave[tid] = w
        return w

    for t in tasks:
        visit(t["id"])
    return wave, errors


def longest_chain(tasks: list[dict], wave: dict[str, int]) -> list[str]:
    by_id = {t["id"]: t for t in tasks}
    if not by_id:
        return []
    end = max(by_id, key=lambda t: (wave[t], t))
    chain = [end]
    cur = end
    while by_id[cur]["deps"]:
        deps = [d for d in by_id[cur]["deps"] if d in by_id]
        if not deps:
            break
        cur = max(deps, key=lambda d: wave[d])
        chain.append(cur)
    return list(reversed(chain))


def validate(doc: dict) -> list[str]:
    errors: list[str] = []
    tasks = doc.get("tasks") or []
    frozen = doc.get("frozen") or []

    if len(tasks) != EXPECTED:
        errors.append(f"任务数必须是 {EXPECTED}，当前 {len(tasks)}")

    seen: set[str] = set()
    ids = [t.get("id", "") for t in tasks]
    for tid in ids:
        if not ID_RE.match(tid):
            errors.append(f"ID 格式不对：{tid!r}（应为 T001..T100）")
        if tid in seen:
            errors.append(f"ID 重复：{tid}")
        seen.add(tid)

    expected_ids = [f"T{i:03d}" for i in range(1, EXPECTED + 1)]
    if ids != expected_ids:
        missing = [i for i in expected_ids if i not in seen]
        if missing:
            errors.append("ID 缺号：" + " ".join(missing))
        else:
            errors.append("ID 顺序不对：应按 T001..T100 升序排列")

    fields = ("title", "why", "accept", "area", "kind", "size", "status")
    for t in tasks:
        tid = t.get("id", "?")
        for f in fields:
            if not str(t.get(f, "")).strip():
                errors.append(f"{tid} 缺 {f}")
        if t.get("area") not in AREA_NAME:
            errors.append(f"{tid} 的 area 未知：{t.get('area')!r}")
        if t.get("kind") not in KINDS:
            errors.append(f"{tid} 的 kind 未知：{t.get('kind')!r}")
        if t.get("size") not in SIZES:
            errors.append(f"{tid} 的 size 未知：{t.get('size')!r}")
        if t.get("status") not in ("todo", "done"):
            errors.append(f"{tid} 的 status 只能是 todo/done")
        files = t.get("files") or []
        if not files:
            errors.append(f"{tid} 没写 files：并行时无法判断会不会撞")
        for p in files:
            if not p.startswith(ALLOWED_PREFIXES):
                errors.append(f"{tid} 的文件路径越界：{p}")
        if t.get("external"):
            if not str(t.get("externalWhy", "")).strip():
                errors.append(f"{tid} 标了 external 却没写 externalWhy")
        if len(str(t.get("accept", ""))) < 12:
            errors.append(f"{tid} 的验收太短，等于没写（<12 字）")
        # `steps` 是给「大」任务拆的中间检查点：大任务最容易卡住一天还说不清卡在哪。
        # 有就必须至少两步，且每步是一条能判「过没过」的话。
        steps = t.get("steps")
        if steps is not None:
            if not isinstance(steps, list) or len(steps) < 2:
                errors.append(f"{tid} 的 steps 至少两步：一步到位的大任务等于没拆")
            else:
                for i, s in enumerate(steps, 1):
                    if len(str(s).strip()) < 8:
                        errors.append(f"{tid} 的 steps 第 {i} 步太短，看不出做没做完")

    by_id = {t["id"]: t for t in tasks}
    for t in tasks:
        for d in t.get("deps") or []:
            if d == t["id"]:
                errors.append(f"{t['id']} 依赖自己")
            elif d not in by_id:
                errors.append(f"{t['id']} 依赖不存在的 {d}")

    wave, cyc = waves_of(tasks)
    errors.extend(cyc)

    # 同波次文件必须两两不相交，否则「并行」是假的
    buckets: dict[int, list[dict]] = {}
    for t in tasks:
        buckets.setdefault(wave.get(t["id"], 1), []).append(t)
    for w, group in sorted(buckets.items()):
        owner: dict[str, str] = {}
        for t in group:
            for p in t.get("files") or []:
                if p in owner and owner[p] != t["id"]:
                    errors.append(
                        f"第 {w} 波里 {owner[p]} 与 {t['id']} 都改 {p}——不能并行，"
                        f"让其中一个依赖另一个"
                    )
                owner[p] = t["id"]

    # 冻结产物一律不许碰
    for t in tasks:
        for p in t.get("files") or []:
            for f in frozen:
                if p == f or p.startswith(f.rstrip("/") + "/"):
                    errors.append(f"{t['id']} 改了冻结产物 {p}")

    return errors


def stats(tasks: list[dict], wave: dict[str, int]) -> dict:
    done = [t for t in tasks if t["status"] == "done"]
    ext = [t for t in tasks if t.get("external")]
    size = {k: sum(1 for t in tasks if t["size"] == k) for k in SIZES}
    return {
        "total": len(tasks),
        "done": len(done),
        "todo": len(tasks) - len(done),
        "external": len(ext),
        # 完成率只按「已完成 / 总数」算，不把受阻的 4 项挪出分母：
        # 分母一改，进度就变成了「我们挑着算的进度」。
        "pct": round(len(done) * 100 / len(tasks)) if tasks else 0,
        "depth": max(wave.values(), default=0),
        "size": size,
    }


def emit_md(doc: dict) -> str:
    tasks = doc["tasks"]
    wave, _ = waves_of(tasks)
    s = stats(tasks, wave)
    size_txt = " / ".join(f"{SIZES[k]} {v}" for k, v in s["size"].items())

    out: list[str] = []
    out.append("### 进度")
    out.append("")
    out.append("| 指标 | 值 |")
    out.append("|---|---|")
    out.append(f"| 任务总数 | {s['total']} |")
    out.append(f"| 已完成 | {s['done']} |")
    out.append(f"| 待办 | {s['todo']} |")
    out.append(f"| 受外部条件阻塞 | {s['external']} |")
    out.append(f"| 完成率 | {s['pct']}% |")
    out.append(f"| 波次深度 | {s['depth']} |")
    out.append(f"| 规模分布 | {size_txt} |")
    out.append("")

    # 剩余工作量单独成表。100 行的清单里，读的人真正要找的是「还剩哪些」——
    # 让他从 100 行里筛，等于没做这件事。
    left = [t for t in tasks if t["status"] != "done" and not t.get("external")]
    out.append(f"### 可派单的剩余任务（{len(left)} 项，按波次）")
    out.append("")
    out.append(
        "同一波的可以同时派给不同 Agent（`files` 已校验两两不相交）。"
        "每行 `files` 就是它的所有权边界：**只碰这些文件**，碰别的就是撞车。"
    )
    out.append("")
    out.append("| 波次 | ID | 任务 | 规模 | 碰哪些文件 | 验收 |")
    out.append("|---|---|---|---|---|---|")
    for t in sorted(left, key=lambda x: (wave[x["id"]], x["id"])):
        files = " ".join(f"`{f.split('/')[-1]}`" for f in t["files"]) or "—"
        out.append(
            f"| {wave[t['id']]} | {t['id']} | {t['title']} | {SIZES[t['size']]} | "
            f"{files} | {t['accept']} |"
        )
    out.append("")
    wave_ids: dict[int, list[str]] = {}
    for t in tasks:
        if t["status"] != "done":
            wave_ids.setdefault(wave[t["id"]], []).append(t["id"])
    if wave_ids:
        out.append("按波派单（只输出未完成的，可直接贴进另一个 Agent 的 prompt）：")
        out.append("")
        for w in sorted(wave_ids):
            out.append(
                f"- 第 {w} 波 {len(wave_ids[w])} 项："
                f"`python3 scripts/task-graph.py --wave {w}`"
            )
        out.append("")

    # 「此刻能开工」比「第几波」更实用：波次是拓扑分层，不等于现在就能做。
    # 依赖没完成的项，派出去只会让那个 Agent 等，还要重新解释背景。
    done_ids = {t["id"] for t in tasks if t["status"] == "done"}
    ready = [
        t
        for t in tasks
        if t["status"] != "done" and all(d in done_ids for d in (t.get("deps") or []))
    ]
    if ready:
        open_now = [t for t in ready if not t.get("external")]
        blocked_now = [t for t in ready if t.get("external")]
        out.append(f"### 此刻就能开工（{len(ready)} 项：依赖都已完成）")
        out.append("")
        out.append("可派给 Agent 的：" + (" ".join(t["id"] for t in open_now) or "无"))
        if blocked_now:
            out.append("")
            out.append(
                "卡在外部条件、只能先做准备的："
                + " ".join(t["id"] for t in blocked_now)
            )
        if open_now:
            out.append("")
            out.append(
                "一条命令取它们的交货单：`python3 scripts/task-graph.py --packet "
                + ",".join(t["id"] for t in open_now)
                + "`"
            )
        out.append("")

    out.append("### 波次（由依赖算出，不能手写）")
    out.append("")
    out.append("同一波里的任务互不依赖、文件互不相交，可以同时派给不同 Agent。")
    out.append("")
    out.append("| 波次 | 任务数 | 受阻 | 可并行 | 任务 |")
    out.append("|---|---|---|---|---|")
    buckets: dict[int, list[dict]] = {}
    for t in tasks:
        buckets.setdefault(wave[t["id"]], []).append(t)
    for w in sorted(buckets):
        group = buckets[w]
        ext = sum(1 for t in group if t.get("external"))
        par = "是（文件已校验不撞）" if len(group) > 1 else "—（单任务）"
        ids = " ".join(t["id"] for t in group)
        out.append(f"| {w} | {len(group)} | {ext} | {par} | {ids} |")
    out.append("")

    chain = longest_chain(tasks, wave)
    out.append(f"**最长依赖链**（{len(chain)} 项，串行不可省）：" + " → ".join(chain))
    out.append("")

    for key, name in AREAS:
        group = [t for t in tasks if t["area"] == key]
        if not group:
            continue
        out.append(f"### {name}（{key}，{len(group)} 项）")
        out.append("")
        out.append("| ID | 任务 | 类型 | 规模 | 依赖 | 验收 |")
        out.append("|---|---|---|---|---|---|")
        for t in group:
            dep = " ".join(t["deps"]) or "—"
            status = "✅ " if t["status"] == "done" else ""
            out.append(
                f"| {t['id']} | {status}{t['title']} | {KINDS[t['kind']]} | "
                f"{SIZES[t['size']]} | {dep} | {t['accept']} |"
            )
        out.append("")

    ext = [t for t in tasks if t.get("external")]
    out.append(f"### 卡在外部条件（{len(ext)} 项，Agent 不能独自关掉）")
    out.append("")
    out.append("| ID | 任务 | 卡在哪 |")
    out.append("|---|---|---|")
    for t in ext:
        out.append(f"| {t['id']} | {t['title']} | {t['externalWhy']} |")
    out.append("")
    return "\n".join(out)


def doc_block() -> str:
    doc = load()
    return f"{BEGIN}\n\n{emit_md(doc)}\n{END}"


def progress_block() -> str:
    """第一页那段「还剩多少」：一行说清完成率、可开工、卡在外部。

    口径与 `--status` 完全一致（同一个 `stats()`），不另算一套——
    两处各自维护的进度迟早会一个把受阻算进待办、一个不算，然后没人知道该信哪个。
    """
    tasks = load()["tasks"]
    by_id = {t["id"]: t for t in tasks}
    wave, _ = waves_of(tasks)
    s = stats(tasks, wave)

    def open_deps(t: dict) -> list[str]:
        return [d for d in t["deps"] if by_id[d]["status"] != "done"]

    left = [t for t in tasks if t["status"] != "done"]
    ready = [t["id"] for t in left if not t.get("external") and not open_deps(t)]
    stuck = [t["id"] for t in left if t.get("external") and not open_deps(t)]

    def ids(xs: list[str]) -> str:
        return " ".join(xs) if xs else "无"

    line = (
        f"当前进度：**完成 {s['done']} / {s['total']}（{s['pct']}%）**，"
        f"待办 {s['todo']}，受阻 {s['external']}；"
        f"此刻可开工 {len(ready)} 项 —— {ids(ready)}。"
        f"另 {len(stuck)} 项卡在外部条件（{ids(stuck)}）。"
    )
    return f"{FBEGIN}\n{line}\n{FEND}"


def swap_block(text: str, begin: str, end: str, block: str) -> str:
    return text[: text.index(begin)] + block + text[text.index(end) + len(end) :]


def check_doc(errors: list[str]) -> None:
    block = doc_block()
    if not DOC.is_file():
        errors.append(f"缺 {DOC.relative_to(ROOT)}（先建骨架，再 --sync）")
        return
    text = DOC.read_text(encoding="utf-8")
    if BEGIN not in text or END not in text:
        errors.append("文档里没有 TASKGRAPH 生成块标记")
        return
    cur = text[text.index(BEGIN) : text.index(END) + len(END)]
    if cur.strip() != block.strip():
        errors.append("文档里的生成块已过期，跑 `python3 scripts/task-graph.py --sync`")


def check_first(errors: list[str]) -> None:
    """第一页的进度块：缺标记 = 红（说明有人把生成块换成了手写），过期 = 红。"""
    if not FIRST.is_file():
        return
    text = FIRST.read_text(encoding="utf-8")
    if FBEGIN not in text or FEND not in text:
        errors.append(
            f"{FIRST.relative_to(ROOT)} 缺进度块标记：进度不许手写，"
            "把「当前进度」那一段换回 PROGRESS 生成块再 --sync"
        )
        return
    cur = text[text.index(FBEGIN) : text.index(FEND) + len(FEND)]
    if cur.strip() != progress_block().strip():
        errors.append(
            f"{FIRST.relative_to(ROOT)} 的进度块已过期，"
            "跑 `python3 scripts/task-graph.py --sync`"
        )


def emit_packet(tasks: list[dict], ids: list[str], wave: dict[str, int]) -> str:
    """把一个任务渲染成交货单：能整段贴进子 Agent 的 prompt，不用再解释背景。"""
    by_id = {t["id"]: t for t in tasks}
    missing = [i for i in ids if i not in by_id]
    if missing:
        return f"找不到这些任务：{' '.join(missing)}"
    out: list[str] = []
    for tid in ids:
        t = by_id[tid]
        deps = t["deps"] or []
        dep_txt = "、".join(deps) + "（须先完成）" if deps else "无（可直接开工）"
        out.append(f"## {tid} {t['title']}")
        out.append("")
        out.append(
            f"- 方向：{AREA_NAME[t['area']]} / 类型：{KINDS[t['kind']]} / "
            f"规模：{SIZES[t['size']]} / 波次：{wave[tid]}"
        )
        out.append(f"- 为什么做：{t['why']}")
        out.append(
            "- 只许改这些文件（越界即退回）：" + "、".join(f"`{p}`" for p in t["files"])
        )
        out.append(f"- 依赖：{dep_txt}")
        out.append(f"- 验收：{t['accept']}")
        if t.get("steps"):
            out.append("- 中间检查点（做到哪算到哪，卡住时先说卡在第几步）：")
            for i, s in enumerate(t["steps"], 1):
                out.append(f"  {i}. [ ] {s}")
        out.append(
            "- 交活时贴：验收命令的真实输出 + `just check` 的最终一行（不接受「已完成」）"
        )
        if t.get("external"):
            out.append(f"- 外部阻塞：{t['externalWhy']}")
        out.append("")
    return "\n".join(out)


def main(argv: list[str]) -> int:
    args = set(argv[1:])
    if not args or "--help" in args:
        print(__doc__)
        return 0 if args else 2

    doc = load()
    errors = validate(doc)
    wave, _ = waves_of(doc["tasks"])

    if "--packet" in args:
        pos = argv.index("--packet")
        if pos + 1 >= len(argv):
            print("--packet 后面要跟任务 ID，逗号分隔，如 T006,T007", file=sys.stderr)
            return 2
        print(emit_packet(doc["tasks"], argv[pos + 1].split(","), wave))
        return 0

    if "--wave" in args:
        pos = argv.index("--wave")
        if pos + 1 >= len(argv) or not argv[pos + 1].isdigit():
            print("--wave 后面要跟波次号，如 --wave 1", file=sys.stderr)
            return 2
        w = int(argv[pos + 1])
        # 默认只输出**未完成**的：派给第二个 Agent 的应该是「还没做的」。
        # 原来把这一波全部（含 ✅）都打出来，接手的人会照着清单把做完的再做一遍，
        # 而且不会有人察觉——这正是「清单不更新就等于没有清单」。
        group = [
            t["id"]
            for t in doc["tasks"]
            if wave[t["id"]] == w and ("--all" in args or t["status"] != "done")
        ]
        if not group:
            done_here = sum(
                1 for t in doc["tasks"] if wave[t["id"]] == w and t["status"] == "done"
            )
            print(f"第 {w} 波没有未完成的任务（这一波 {done_here} 项都已完成）")
            return 0
        print(emit_packet(doc["tasks"], group, wave))
        return 0

    if "--sync" in args:
        if errors:
            print("先修校验错误，再同步文档：", file=sys.stderr)
            for e in errors:
                print(f"  ✗ {e}", file=sys.stderr)
            return 1
        text = DOC.read_text(encoding="utf-8")
        new = swap_block(text, BEGIN, END, doc_block())
        DOC.write_text(new, encoding="utf-8")
        if FIRST.is_file():
            first = FIRST.read_text(encoding="utf-8")
            if FBEGIN in first and FEND in first:
                FIRST.write_text(
                    swap_block(first, FBEGIN, FEND, progress_block()), encoding="utf-8"
                )
                print(f"已同步 {FIRST.relative_to(ROOT)}")
            else:
                print(
                    f"⚠ {FIRST.relative_to(ROOT)} 没有进度块标记，跳过（--check 会红）",
                    file=sys.stderr,
                )
        print(f"已同步 {DOC.relative_to(ROOT)}")
        return 0

    if "--md" in args:
        print(emit_md(doc))
        return 0

    s = stats(doc["tasks"], wave)
    if "--status" in args:
        # `--status` 也必须先过校验：图本身不合法时（ID 缺号、依赖成环、同波撞文件、
        # 任务数不是 100）算出来的「完成 N / M」没有意义——分母都不对，报绿等于
        # 给错数字背书。原来这一支不看 `errors` 直接 return 0。
        if errors:
            print("任务图不合法，下面的进度不可信：", file=sys.stderr)
            for e in errors:
                print(f"  ✗ {e}", file=sys.stderr)
            return 1
        print(
            f"任务 {s['total']}：完成 {s['done']}（{s['pct']}%），待办 {s['todo']}，"
            f"受阻 {s['external']}"
        )
        left = [t for t in doc["tasks"] if t["status"] != "done"]
        print(f"  还剩 {len(left)} 项 —— {' '.join(t['id'] for t in left)}")
        for w in sorted({wave[t["id"]] for t in doc["tasks"]}):
            group = [
                t for t in doc["tasks"] if wave[t["id"]] == w and t["status"] != "done"
            ]
            if group:
                print(
                    f"  第 {w} 波未完成：{len(group)} 项 —— {' '.join(t['id'] for t in group)}"
                )
        # 这个数字的出处必须由它自己说出来。`status` 是人写的 todo/done，
        # `--check` 只校验取值合法，不校验「done 是否成立」；分母 `EXPECTED` 也是常量。
        # 所以完成率证明的是「清单没漏填」，不是「每项的执行结果真到位」。
        # 走 stderr：不污染上面两行的 stdout（别人可能在解析它）。
        print(
            f"  ⚠ 计数来自 {GRAPH.relative_to(ROOT)} 的 status 字段（人工维护）："
            "证明清单填满了，不证明每一项的执行结果",
            file=sys.stderr,
        )
        # 文档不必转述小节名：读者跑一次就知道去哪看。转述会写错，指路不会。
        print("  → 可开工 / 受阻明细见 --md", file=sys.stderr)
        return 0

    if "--check" in args:
        check_doc(errors)
        check_first(errors)
        if errors:
            print("任务图校验失败：", file=sys.stderr)
            for e in errors:
                print(f"  ✗ {e}", file=sys.stderr)
            return 1
        print(
            f"任务图 OK：{s['total']} 项 / 完成 {s['done']} / 待办 {s['todo']} / "
            f"受阻 {s['external']} / 波次 {s['depth']} / 同波文件互不相交"
        )
        return 0

    print(f"未知参数：{' '.join(sorted(args))}", file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv))
