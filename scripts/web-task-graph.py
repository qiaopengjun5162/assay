#!/usr/bin/env python3
"""前端 100 项任务图的自检器 —— 计划本身也要能被判死。

和 `scripts/task-graph.py` 同一个思路，只是对象换成了 `crates/web`：
一份一百项的前端改造清单，最容易烂在三处。

  一是**假**：ID 重复、依赖成环、验收写成「做完就行」；
  二是**不能并行**：同一波次里两个任务改同一个文件，派给两个 Agent 就是互相覆盖；
  三是**说了不算**：文档里的波次是手写的，跟依赖图早就脱节了。

所以这里把四件事写成机器可判的：

  1. 恰好 100 个任务，ID 形如 W001..W100，唯一且不跳号
  2. 依赖必须存在、不许自指、不许成环；波次由依赖算出，不手写
  3. 同一波次内 `files` 两两不相交（这才是「可并行」的硬条件）
  4. 每项都有可执行验收；`frozen` 里的产物路径不许被任何任务认领
  5. 第一页那段前端进度是生成块：手改数字、整块换成手写都红

用法：
  python3 scripts/web-task-graph.py --check    # 校验 + 两份文档是否过期
  python3 scripts/web-task-graph.py --sync     # 重写两份生成块
  python3 scripts/web-task-graph.py --status   # 只看进度与波次
  python3 scripts/web-task-graph.py --md       # 只打印生成块

退出码：0 通过；1 有校验失败或文档过期；2 环境/参数问题。
"""

from __future__ import annotations

import argparse
import json
import sys
from collections import defaultdict, deque
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
GRAPH = ROOT / "tasks" / "web_task_graph.json"
DOC = ROOT / "docs" / "WEB_TASK_GRAPH_100.md"
BEGIN = "<!-- WEBTASKGRAPH:BEGIN 由 scripts/web-task-graph.py 生成，别手改这一段 -->"
END = "<!-- WEBTASKGRAPH:END -->"

#: 第一页（`docs/START_HERE_ZH.md`）里那段前端进度。
#: 它原先是**手写的**「当前 100 / 100，剩 0 项」，真值却是 91 / 100、剩 9 项 doing。
#: `--check` 只比对 `docs/WEB_TASK_GRAPH_100.md` 的生成块，手写那行不在任何门禁的
#: 视野里——`just check` 一路绿着，第一页给读者的却是错数字。见 docs/bugfix/010。
FIRST = ROOT / "docs" / "START_HERE_ZH.md"
FBEGIN = "<!-- WEBPROGRESS:BEGIN 由 scripts/web-task-graph.py --sync 生成，别手改 -->"
FEND = "<!-- WEBPROGRESS:END -->"

EXPECTED = 100
ID_RE = __import__("re").compile(r"^W\d{3}$")
ALLOWED_PREFIXES = (
    "crates/",
    "docs/",
    "scripts/",
    "tasks/",
    "web/",
    ".github/",
    "Justfile",
    "AGENTS.md",
    "PROGRESS.md",
    "README.md",
)

# 整个仓库只有这一个文件必须写在 crates/ 之外：Cargo 只认**根 manifest** 里的
# `[profile]`，写进 `crates/web/Cargo.toml` 会被静默忽略（连警告都不一定看得见）。
# W086 的 wasm 体积档就落在这里；放行它是为了不让「所有权边界」把唯一正确的写法排除在外。
# 只放行精确文件名，不开放根目录前缀——否则任何根文件都能被任意任务认领。
ROOT_FILES = ("Cargo.toml",)

# 方向的中文名与展示顺序（JSON 里只存英文 key，避免两处写死顺序）
AREAS = [
    ("foundation", "地基与拆分"),
    ("design", "视觉语言"),
    ("shell", "骨架与导航"),
    ("board", "榜单与检索"),
    ("detail", "详情与证据"),
    ("viz", "图表与可视化"),
    ("interaction", "交互与动效"),
    ("rustify", "逻辑 Rust 化"),
    ("quality", "性能与无障碍"),
    ("gate", "门禁与验收"),
]
AREA_NAME = dict(AREAS)
KINDS = {
    "gap": "补缺口",
    "harden": "加固",
    "gate": "新门禁",
    "refactor": "重构",
    "feat": "新能力",
    "perf": "性能",
    "a11y": "无障碍",
    "verify": "求证据",
    "doc": "口径",
}
SIZES = {"S": "小", "M": "中", "L": "大"}


class Bad(Exception):
    """校验失败。消息直接进报告，不吞。"""


def load() -> dict:
    if not GRAPH.is_file():
        raise SystemExit(f"找不到任务图：{GRAPH}")
    try:
        return json.loads(GRAPH.read_text(encoding="utf-8"))
    except json.JSONDecodeError as e:
        raise SystemExit(f"任务图不是合法 JSON：{e}")


def validate(g: dict) -> list[dict]:
    tasks = g.get("tasks")
    if not isinstance(tasks, list):
        raise Bad("tasks 必须是数组")
    if len(tasks) != EXPECTED:
        raise Bad(f"任务数应为 {EXPECTED}，实际 {len(tasks)}")

    frozen = [str(p) for p in g.get("frozen", [])]
    seen: dict[str, dict] = {}
    errors: list[str] = []

    # ---- 1) 结构 ----
    for i, t in enumerate(tasks, 1):
        want = f"W{i:03d}"
        tid = t.get("id", "")
        if not ID_RE.match(tid):
            errors.append(f"第 {i} 项的 id 不合规：{tid!r}")
            continue
        if tid != want:
            errors.append(f"第 {i} 项应为 {want}，实际 {tid}")
        if tid in seen:
            errors.append(f"id 重复：{tid}")
        seen[tid] = t

        for field in ("area", "kind", "size", "status", "title", "why", "accept"):
            if not str(t.get(field, "")).strip():
                errors.append(f"{tid} 缺字段 {field}")
        if t.get("area") not in AREA_NAME:
            errors.append(f"{tid} 的 area 未登记：{t.get('area')!r}")
        if t.get("kind") not in KINDS:
            errors.append(f"{tid} 的 kind 未登记：{t.get('kind')!r}")
        if t.get("size") not in SIZES:
            errors.append(f"{tid} 的 size 未登记：{t.get('size')!r}")
        if t.get("status") not in ("todo", "doing", "done"):
            errors.append(f"{tid} 的 status 不合法：{t.get('status')!r}")

        accept = str(t.get("accept", "")).strip()
        if len(accept) < 12:
            errors.append(f"{tid} 的验收太短，不是可执行断言：{accept!r}")

        files = t.get("files")
        if not isinstance(files, list) or not files:
            errors.append(f"{tid} 必须声明 files（一个任务只碰自己那块）")
            continue
        for f in files:
            if f not in ROOT_FILES and not any(
                f == p or f.startswith(p) for p in ALLOWED_PREFIXES
            ):
                errors.append(f"{tid} 的路径越界：{f}")
            for fr in frozen:
                if f == fr or f.startswith(fr.rstrip("/") + "/"):
                    errors.append(f"{tid} 认领了冻结产物：{f}")

    # ---- 2) 依赖 ----
    for tid, t in seen.items():
        for d in t.get("deps", []):
            if d == tid:
                errors.append(f"{tid} 依赖自己")
            elif d not in seen:
                errors.append(f"{tid} 依赖不存在的 {d}")

    if errors:
        raise Bad("\n".join(errors))

    # ---- 3) 环 ----
    color: dict[str, int] = {}

    def dfs(n: str, stack: list[str]) -> None:
        color[n] = 1
        stack.append(n)
        for d in seen[n].get("deps", []):
            if color.get(d) == 1:
                cyc = " -> ".join(stack[stack.index(d) :] + [d])
                raise Bad(f"依赖成环：{cyc}")
            if color.get(d) is None:
                dfs(d, stack)
        stack.pop()
        color[n] = 2

    for tid in seen:
        if color.get(tid) is None:
            dfs(tid, [])

    # ---- 4) 波次 ----
    memo: dict[str, int] = {}

    def wave(tid: str) -> int:
        if tid in memo:
            return memo[tid]
        deps = seen[tid].get("deps", [])
        w = 1 if not deps else 1 + max(wave(d) for d in deps)
        memo[tid] = w
        return w

    for tid in seen:
        t = seen[tid]
        t["_wave"] = wave(tid)

    # ---- 5) 同波次文件不相交 ----
    by_wave: dict[int, list[dict]] = defaultdict(list)
    for t in seen.values():
        by_wave[t["_wave"]].append(t)

    for w, group in sorted(by_wave.items()):
        owner: dict[str, str] = {}
        for t in group:
            for f in t["files"]:
                if f in owner:
                    errors.append(
                        f"第 {w} 波文件撞车：{owner[f]} 与 {t['id']} 都动 {f}"
                    )
                else:
                    owner[f] = t["id"]

    if errors:
        raise Bad("\n".join(sorted(set(errors))))

    return sorted(seen.values(), key=lambda t: t["id"])


def status_mark(t: dict) -> str:
    return {"todo": "待办", "doing": "进行中", "done": "已完成"}[t["status"]]


def short_files(files: list[str]) -> str:
    if len(files) <= 2:
        return "、".join(f"`{f}`" for f in files)
    return f"`{files[0]}` 等 {len(files)} 个"


def cell(s: str) -> str:
    """表格单元格里的竖线必须转义，不然一行会多出一列。"""
    return s.replace("|", "\\|")


def render(tasks: list[dict]) -> str:
    waves: dict[int, list[dict]] = defaultdict(list)
    for t in tasks:
        waves[t["_wave"]].append(t)

    done = sum(1 for t in tasks if t["status"] == "done")
    size_count = defaultdict(int)
    for t in tasks:
        size_count[t["size"]] += 1
    depth = max(waves)

    out: list[str] = [BEGIN, "", "### 进度", ""]
    out += ["| 指标 | 值 |", "|---|---|"]
    out.append(f"| 任务总数 | {len(tasks)} |")
    out.append(f"| 已完成 | {done} |")
    out.append(f"| 待办 | {len(tasks) - done} |")
    out.append(f"| 波次深度 | {depth} |")
    out.append(
        "| 规模分布 | "
        + " / ".join(f"{SIZES[k]} {size_count[k]}" for k in ("S", "M", "L"))
        + " |"
    )
    out += ["", "### 波次总览", ""]
    out += ["同一波里的任务互不依赖、文件互不相交，可以同时派给不同 Agent。", ""]
    out += ["| 波次 | 任务数 | 任务 |", "|---|---|---|"]
    for w in sorted(waves):
        ids = " ".join(t["id"] for t in waves[w])
        out.append(f"| {w} | {len(waves[w])} | {ids} |")

    for w in sorted(waves):
        out += ["", f"### 第 {w} 波", ""]
        out += ["| ID | 任务 | 规模 | 碰哪些文件 | 验收 |", "|---|---|---|---|---|"]
        for t in sorted(waves[w], key=lambda x: x["id"]):
            out.append(
                "| {id} | {title} | {size} | {files} | {accept} |".format(
                    id=t["id"],
                    title=cell(t["title"]),
                    size=SIZES[t["size"]],
                    files=cell(short_files(t["files"])),
                    accept=cell(t["accept"]),
                )
            )

    out += ["", "### 按方向统计", ""]
    out += ["| 方向 | 任务数 | ID |", "|---|---|---|"]
    for key, name in AREAS:
        ids = [t["id"] for t in tasks if t["area"] == key]
        if ids:
            out.append(f"| {name} | {len(ids)} | {' '.join(ids)} |")

    out += ["", END]
    return "\n".join(out) + "\n"


def progress_block(tasks: list[dict]) -> str:
    """第一页那段前端进度。

    口径与 `--status` 同源（同一次 `validate` 的结果），不另算一套——两处各自维护的
    进度迟早会一个把 doing 算进待办、一个不算，然后没人知道该信哪个。

    为什么必须生成而不是手写：手抄的「100 / 100，剩 0 项」在真值是 91 / 100 时
    照常写在那里，而没有任何门禁核它。`PROGRESS.md` 已经用「本表不抄百分比」躲过
    同一个坑，这一行漏了。
    """
    done = sum(1 for t in tasks if t["status"] == "done")
    doing = sum(1 for t in tasks if t["status"] == "doing")
    todo = sum(1 for t in tasks if t["status"] == "todo")
    left = [t["id"] for t in tasks if t["status"] != "done"]
    depth = max(t["_wave"] for t in tasks)

    line = (
        f"前端进度：**完成 {done} / {len(tasks)}**，进行中 {doing}，待办 {todo}；"
        f"波次深度 {depth}。未完成的 {len(left)} 项 —— {' '.join(left) if left else '无'}。"
    )
    return f"{FBEGIN}\n{line}\n{FEND}\n"


def swap(text: str, begin: str, end: str, block: str, label: str) -> str:
    """把 text 里的 [begin, end] 整段换成 block；缺标记就报给调用方。"""
    i, j = text.find(begin), text.find(end)
    if i < 0 or j < 0 or j < i:
        raise SystemExit(f"{label} 里缺少标记：{begin}")
    return text[:i] + block + text[j + len(end) + 1 :]


def doc_with_block(block: str) -> str:
    if not DOC.is_file():
        raise SystemExit(f"找不到文档：{DOC}（先建叙事部分与两个标记）")
    text = DOC.read_text(encoding="utf-8")
    return swap(text, BEGIN, END, block, f"{DOC.relative_to(ROOT)}")


def first_with_block(block: str) -> str | None:
    """第一页不存在则返回 None（不把它当失败：没有第一页的 checkout 不该红）。"""
    if not FIRST.is_file():
        return None
    text = FIRST.read_text(encoding="utf-8")
    return swap(text, FBEGIN, FEND, block, f"{FIRST.relative_to(ROOT)}")


def main() -> int:
    ap = argparse.ArgumentParser(description="前端 100 项任务图自检")
    ap.add_argument("--check", action="store_true", help="校验并检查文档是否过期")
    ap.add_argument("--sync", action="store_true", help="重写生成块")
    ap.add_argument("--status", action="store_true", help="只打进度")
    ap.add_argument("--md", action="store_true", help="只打生成块")
    args = ap.parse_args()

    g = load()
    try:
        tasks = validate(g)
    except Bad as e:
        print(f"任务图不合法：\n{e}", file=sys.stderr)
        return 1

    block = render(tasks)
    fblock = progress_block(tasks)

    if args.md:
        print(block, end="")
        return 0

    if args.sync:
        DOC.write_text(doc_with_block(block), encoding="utf-8")
        print(f"已重写 {DOC.relative_to(ROOT)}")
        want_first = first_with_block(fblock)
        if want_first is None:
            print(f"⚠ 没有 {FIRST.relative_to(ROOT)}，跳过（--check 也不核它）")
        else:
            FIRST.write_text(want_first, encoding="utf-8")
            print(f"已重写 {FIRST.relative_to(ROOT)}")
        return 0

    if args.status:
        done = sum(1 for t in tasks if t["status"] == "done")
        print(
            f"任务 {len(tasks)}，已完成 {done}，待办 {len(tasks) - done}，波次深度 {max(t['_wave'] for t in tasks)}"
        )
        for w in sorted({t["_wave"] for t in tasks}):
            ids = [t["id"] for t in tasks if t["_wave"] == w]
            print(f"  第 {w} 波：{len(ids)} 项")
        return 0

    # 默认 --check
    try:
        want = doc_with_block(block)
    except SystemExit as e:
        print(str(e), file=sys.stderr)
        return 1
    if DOC.read_text(encoding="utf-8") != want:
        print("文档过期：跑 python3 scripts/web-task-graph.py --sync", file=sys.stderr)
        return 1
    # 第一页的前端进度：缺标记 = 红（有人把生成块换成了手写），过期 = 红（手抄错一位）。
    # 两种都要红：008 当时记的是「第 16 行不给它的完成数」，而现在那里有一行手写的
    # 「100 / 100，剩 0 项」——没有门禁的时候，手写数字就是这样长出来的。
    try:
        want_first = first_with_block(fblock)
    except SystemExit as e:
        print(str(e), file=sys.stderr)
        return 1
    if want_first is not None and FIRST.read_text(encoding="utf-8") != want_first:
        print(
            f"{FIRST.relative_to(ROOT)} 的前端进度块已过期："
            "跑 python3 scripts/web-task-graph.py --sync",
            file=sys.stderr,
        )
        return 1
    print(f"任务图一致：{len(tasks)} 项，波次深度 {max(t['_wave'] for t in tasks)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
