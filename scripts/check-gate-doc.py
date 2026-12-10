#!/usr/bin/env python3
"""`docs/ARCHITECTURE.md` 第 5a 节的「门禁全表」必须与 Justfile 的 `gates` 逐名一致。

为什么需要它：那张表是读者了解「提交前要过哪些闸门」的唯一入口，而它已经**手写漂移
了两轮**——`check-policy` 与 `check-main-selftest` 早就进了 `gates`，表里却一直没有；
标题里的项数停在 54，实际是 57。漂移不会让任何门禁红：门禁照跑、`just check` 照绿，
只有读者按表去找一道不存在的门（或以为某道门没人跑）时才暴露。

同一类坑项目里已经修过三次：D30 阈值两处实现、D58 `safe_id` 两份、D60 日期算法两份，
外加 010 号事故（第一页手写「100 / 100」而生成块没人核）。共同点是**两份逐字相同的
东西不会编译报错**，所以只能交给机器对账。

它核三件事：

1. 标题里的项数（`## 5a. 门禁全表（just check N 项）`）等于 `len(gates)`；
2. 正文里「N 项逐项计时」的 N 也等于 `len(gates)`——同一个数写了两处，改一处就红；
3. 表格第二列反引号里的门禁名集合与 `gates` **双向**相等：gates 有而表里没有 =
   「这道门没写进文档」；表里有而 gates 没有 = 「文档许诺了一道不存在的门」。

只认表格第二列（门禁列）。「守什么」列与节内散文里也有反引号（`crates/web/dist`、
`scripts/gate-negative.sh`……），它们不是门禁名，扫进来只会逼人写豁免。

用法：
  python3 scripts/check-gate-doc.py            # 核对，有不一致就退出码 1
  python3 scripts/check-gate-doc.py --selftest # 造坏样本，断言抓得住

退出码：0 一致；1 不一致；2 环境问题（文件读不到 / 解析不出 gates）。
"""

from __future__ import annotations

import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
JUSTFILE = ROOT / "Justfile"
ARCH = ROOT / "docs" / "ARCHITECTURE.md"

GATES_RE = re.compile(r'^gates[ \t]*:=[ \t]*"([^"]+)"', re.M)
SECTION_RE = re.compile(r"^## 5a\..*?$(.*?)^## ", re.M | re.S)
TITLE_RE = re.compile(r"^## 5a\. 门禁全表（`just check` (\d+) 项）", re.M)
COUNT_RE = re.compile(r"`just check` 是提交前唯一一条闸门，(\d+) 项逐项计时")
NAME_RE = re.compile(r"`([^`]+)`")


def gates_from(justfile_text: str) -> list[str]:
    m = GATES_RE.search(justfile_text)
    return m.group(1).split() if m else []


def table_names(section: str) -> set[str]:
    """表格第二列（门禁列）里的反引号名字。"""
    names: set[str] = set()
    for line in section.splitlines():
        if not line.startswith("|"):
            continue
        cells = line.split("|")
        if len(cells) < 4:
            continue
        # cells[0] 是行首竖线左边的空串，cells[2] 是第二列。
        names.update(NAME_RE.findall(cells[2]))
    return names


def section_of(doc: str) -> str:
    m = SECTION_RE.search(doc)
    return m.group(1) if m else ""


def check(gates: list[str], doc: str) -> list[str]:
    errs: list[str] = []
    if not gates:
        errs.append('Justfile 里读不到 `gates := "..."`（或清单为空）')
        return errs

    tm = TITLE_RE.search(doc)
    if tm is None:
        errs.append(
            "ARCHITECTURE.md 里找不到「## 5a. 门禁全表（`just check` N 项）」这个标题"
        )
        return errs

    want = len(gates)
    if int(tm.group(1)) != want:
        errs.append(f"标题里的项数是 {tm.group(1)}，实际 gates 有 {want} 项")

    cm = COUNT_RE.search(doc)
    if cm is None:
        errs.append(
            "ARCHITECTURE.md 5a 正文里找不到「`just check` 是提交前唯一一条闸门，N 项逐项计时」"
        )
    elif int(cm.group(1)) != want:
        errs.append(f"正文里的项数是 {cm.group(1)}，实际 gates 有 {want} 项")

    listed = table_names(section_of(doc))
    missing = [g for g in gates if g not in listed]
    ghost = sorted(listed - set(gates))
    if missing:
        errs.append(f"表里漏了 {len(missing)} 道门禁：{' '.join(missing)}")
    if ghost:
        errs.append(
            f"表里有 gates 中不存在的门禁：{' '.join(ghost)}（文档许诺了一道不存在的门）"
        )
    return errs


def selftest() -> int:
    """门禁自己也要能被判死：干净样本放过，四类破坏都要红。"""
    gates = ["fmt-check", "clippy", "test", "task-graph-web"]
    good = (
        "## 5a. 门禁全表（`just check` 4 项）\n\n"
        "`just check` 是提交前唯一一条闸门，4 项逐项计时，判红只认退出码。\n\n"
        "| 段 | 门禁 | 守什么 |\n|---|---|---|\n"
        "| 格式与静态 | `fmt-check` `clippy` | 编译期能守的规矩 |\n"
        "| 测试与覆盖 | `test` `task-graph-web` | 单元与集成 |\n\n"
        "末端读 `crates/web/dist`，见 `scripts/gate-negative.sh`。\n\n"
        "## 6. 构建与部署\n"
    )
    fails: list[str] = []

    def expect(doc: str, want: str, label: str) -> None:
        got = check(gates, doc)
        if not any(want in e for e in got):
            fails.append(f"{label}：没抓到「{want}」，实际 {got[:2]}")

    if check(gates, good):
        fails.append(f"干净样本被误判：{check(gates, good)[:2]}")

    expect(
        good.replace("`just check` 4 项", "`just check` 3 项"),
        "标题里的项数",
        "标题数字漂移",
    )
    expect(
        good.replace("闸门，4 项逐项计时", "闸门，5 项逐项计时"),
        "正文里的项数",
        "正文数字漂移",
    )
    expect(good.replace(" `task-graph-web`", ""), "表里漏了", "漏一道门禁")
    expect(
        good.replace("| `test` ", "| `test` `ghost-gate` "), "不存在的门禁", "幽灵门禁"
    )
    expect(
        good.replace("## 5a. 门禁全表（`just check` 4 项）", "## 5a. 门禁全表"),
        "找不到",
        "标题被改坏",
    )

    # 散文里的反引号不是门禁名：干净样本里已经有 `crates/web/dist` 与
    # `scripts/gate-negative.sh`，上面没误判就说明第二列之外没被扫进来。
    if fails:
        for f in fails:
            print(f"  ✗ {f}", file=sys.stderr)
        return 1
    print(
        "  ✓ check-gate-doc 自测通过：干净样本放过，标题数字 / 正文数字 / 漏列 / 幽灵名字 / 标题丢失五类破坏全红"
    )
    return 0


def main() -> int:
    if "--selftest" in sys.argv[1:]:
        return selftest()
    for p in (JUSTFILE, ARCH):
        if not p.is_file():
            print(f"  读不了 {p.relative_to(ROOT)}", file=sys.stderr)
            return 2
    gates = gates_from(JUSTFILE.read_text(encoding="utf-8"))
    errs = check(gates, ARCH.read_text(encoding="utf-8"))
    if errs:
        for e in errs:
            print(f"  ✗ {e}", file=sys.stderr)
        print(
            "  改法：把表与项数改成与 Justfile 的 `gates` 一致（新增门禁五处登记见 5a 末尾）。",
            file=sys.stderr,
        )
        return 1
    print(
        f"  ✓ 门禁全表与 gates 一致：{len(gates)} 项，标题与正文的项数都对得上，无漏列、无幽灵名字。"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
