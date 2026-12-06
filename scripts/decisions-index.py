#!/usr/bin/env python3
"""决策索引门禁：`docs/DECISIONS.md` 开头那张表必须与正文逐条一致。

为什么需要它：决策记录已经 80 多条，读的人不可能从头翻。索引一旦靠手抄，
新增一条就会漏一条，而「漏了哪条」没人会发现——它会安静地变成一张
「历史上曾经正确」的表。这和「补全清单手抄会过期」是同一类失效。

这张表因此是**生成的**：正文的 `## D<n> <一句话>` 是唯一事实，
表由它渲染出来。本脚本只做两件事：

1. `--write`：重新渲染并写回（新增 / 改动决策后跑一次，`just decisions-index`）；
2. 默认：核对现有表是否等于渲染结果，并检查三件结构事实——
   编号不重复、不跳号（跳号必须登记理由）、被取代的条目写明被谁取代。

编号跳号不是排版问题：文档里到处按号引用（「见 D83」），重排会让所有引用指错。
所以空号只能**保留并解释**，不能悄悄补上。

用法：
    python3 scripts/decisions-index.py                 # 核对
    python3 scripts/decisions-index.py --write         # 重写索引表
    python3 scripts/decisions-index.py --selftest      # 证明四类破法都会红

退出码：0 = 一致 / 1 = 不一致或有结构问题 / 2 = 环境问题（读不到文件）。
"""

from __future__ import annotations

import argparse
import re
import sys
import tempfile
from pathlib import Path

START = "<!-- decisions-index:start -->"
END = "<!-- decisions-index:end -->"

HEAD = re.compile(r"^## (D\d+)\s+(.+?)\s*$")
SUPERSEDED = re.compile(r"（已被\s*(D\d+)\s*取代）")
BLOCK = re.compile(re.escape(START) + r"(.*?)" + re.escape(END), re.S)

#: 从未落过笔的空号 → 理由。**不是删掉的**：这两个号在任何历史版本里都不存在
#: （`git log --all -S"## D46"` 无结果），当时按文章提纲排号，这两条提纲没写。
#: 保留空号而不重排，因为文档按号引用，重排会让所有「见 D83」指错地方。
GAPS: dict[int, str] = {
    46: "提纲里排过号、正文从未落笔（历史里不存在，不是删的）；保留空号避免引用位移",
    63: "同 D46：提纲排过号、从未落笔；保留空号避免引用位移（main 上一度用它记「基准日属于批次」，合入主干时改号 D101）",
}

NOTE = "（这张表由 `just check-decisions` 生成并核对，别手改：手改的索引会与正文悄悄分叉。）"


def read(path: Path) -> str:
    try:
        return path.read_text(encoding="utf-8")
    except OSError as exc:
        print(f"  读不了 {path}：{exc}", file=sys.stderr)
        sys.exit(2)


def entries(text: str) -> list[tuple[int, str, str]]:
    """从正文抽 (编号, 一句话, 状态)。状态只有「有效」和「被 D<n> 取代」两种。"""
    out: list[tuple[int, str, str]] = []
    for line in text.splitlines():
        m = HEAD.match(line)
        if not m:
            continue
        num = int(m.group(1)[1:])
        title = m.group(2).strip()
        sup = SUPERSEDED.search(title)
        if sup:
            out.append((num, title[: sup.start()].strip(), f"被 {sup.group(1)} 取代"))
        else:
            out.append((num, title, "有效"))
    return out


def render(rows: list[tuple[int, str, str]]) -> str:
    lines = [
        START,
        "",
        "| 编号 | 一句话 | 状态 |",
        "|---|---|---|",
    ]
    for num, title, status in sorted(rows, key=lambda r: r[0]):
        lines.append(f"| D{num} | {title} | {status} |")
    lines += ["", NOTE, END]
    return "\n".join(lines)


def structural(rows: list[tuple[int, str, str]], gaps: dict[int, str]) -> list[str]:
    """编号层面的问题：重复、跳号（未登记）、状态写法。"""
    problems: list[str] = []
    nums = [r[0] for r in rows]
    seen: set[int] = set()
    for n in nums:
        if n in seen:
            problems.append(
                f"编号 D{n} 出现了不止一次：同一个号指向两条决策，引用会指错"
            )
        seen.add(n)
    if nums:
        for n in range(1, max(nums) + 1):
            if n not in seen and n not in gaps:
                problems.append(
                    f"D{n} 缺号且没有登记理由——跳号会让「见 D{n}」指向不存在的地方；"
                    "要么补上正文，要么在脚本的 GAPS 里写明为什么空着"
                )
    for num, _, status in rows:
        if status != "有效" and not re.fullmatch(r"被 D\d+ 取代", status):
            problems.append(
                f"D{num} 的状态写成「{status}」，只认「有效」与「被 D<n> 取代」"
            )
    return problems


def replace_block(text: str, block: str) -> str:
    if BLOCK.search(text):
        return BLOCK.sub(lambda _: block, text, count=1)
    # 没有表：插在开头那段引用之后、第一条决策之前。
    lines = text.splitlines()
    for i, line in enumerate(lines):
        if HEAD.match(line):
            head = lines[:i]
            while head and not head[-1].strip():
                head.pop()
            return "\n".join([*head, "", block, "", *lines[i:]]) + "\n"
    return text.rstrip() + "\n\n" + block + "\n"


def check(path: Path, gaps: dict[int, str] | None = None) -> int:
    text = read(path)
    rows = entries(text)
    if not rows:
        print(
            "  正文里一条 `## D<n>` 都没找到：这不是「索引一致」，是读错了文件",
            file=sys.stderr,
        )
        return 1
    problems = structural(rows, GAPS if gaps is None else gaps)
    want = render(rows)
    m = BLOCK.search(text)
    if m is None:
        problems.append("开头没有索引表（或标记丢了）：读者只能从头翻 80 多条")
    elif m.group(0) != want:
        have = [ln for ln in m.group(1).splitlines() if ln.startswith("|")]
        want_rows = [ln for ln in want.splitlines() if ln.startswith("|")]
        stale = next(
            (
                f"表里是「{a}」，正文是「{b}」"
                for a, b in zip(have, want_rows)
                if a != b
            ),
            f"表里 {len(have)} 行，正文 {len(want_rows)} 行",
        )
        problems.append(f"索引表与正文不一致：{stale}")
    if problems:
        for p in problems:
            print(f"  ✗ {p}", file=sys.stderr)
        print(
            "  改法：just decisions-index（重写表）；结构问题按提示改正文。",
            file=sys.stderr,
        )
        return 1
    print(f"  ✓ {len(rows)} 条决策：索引与正文一致，编号不重复、不跳号。")
    return 0


def write(path: Path, gaps: dict[int, str] | None = None) -> int:
    text = read(path)
    rows = entries(text)
    if not rows:
        print("  正文里一条 `## D<n>` 都没找到，不写空表", file=sys.stderr)
        return 1
    problems = structural(rows, GAPS if gaps is None else gaps)
    if problems:
        for p in problems:
            print(f"  ✗ {p}", file=sys.stderr)
        print("  先修结构问题再写索引（否则表会把错的编号固化下来）。", file=sys.stderr)
        return 1
    new = replace_block(text, render(rows))
    path.write_text(new, encoding="utf-8")
    print(f"  ✓ 已写回索引：{len(rows)} 条")
    return 0


def selftest() -> int:
    rc = 0
    tmp = Path(tempfile.mkdtemp(prefix="assay-decisions-"))
    f = tmp / "DECISIONS.md"
    NO_GAPS: dict[int, str] = {}

    def seed(body: str) -> None:
        """写一份「表与正文一致」的文件；用例只在它上面做一处破坏。"""
        text = "# 决策记录\n\n> 只记当时为什么这么选。\n\n" + body
        f.write_text(replace_block(text, render(entries(text))), encoding="utf-8")

    def expect(
        name: str,
        want: int,
        gaps: dict[int, str] | None = None,
        contains: str = "",
        mutate=None,
    ) -> None:
        nonlocal rc
        if mutate:
            mutate()
        import contextlib
        import io

        buf = io.StringIO()
        err = io.StringIO()
        with contextlib.redirect_stdout(buf), contextlib.redirect_stderr(err):
            code = check(f, gaps)
        out = buf.getvalue() + err.getvalue()
        if code == want and (not contains or contains in out):
            print(f"  ✓ {name}")
        else:
            print(f"  ✗ {name}（退出码 {code}，期望 {want}）", file=sys.stderr)
            print("\n".join(out.splitlines()[:4]), file=sys.stderr)
            rc = 1

    # ① 干净：表与正文一致 → 过
    seed("## D2 第二条\n\n正文\n\n## D1 第一条\n\n正文\n")
    expect("正例：索引与正文一致，不报", 0)

    # ② 正文改了标题、表没跟着改 → 红，并指出是哪一行
    def stale() -> None:
        f.write_text(
            f.read_text(encoding="utf-8").replace("## D2 第二条", "## D2 第二条改了名"),
            encoding="utf-8",
        )

    expect("反例：改了标题没重写索引会红", 1, None, "不一致", stale)

    # ③ 表被整块删掉 → 红（「没有表」不等于「表是对的」）
    def drop() -> None:
        text = f.read_text(encoding="utf-8")
        f.write_text(
            re.sub(re.escape(START) + r".*?" + re.escape(END), "", text, flags=re.S),
            encoding="utf-8",
        )

    expect("反例：索引表被删掉会红", 1, None, "没有索引表", drop)

    # ④ 编号重复 → 红
    seed("## D1 第一条\n\n正文\n\n## D1 重复的一条\n\n正文\n")
    expect("反例：同一编号出现两次会红", 1, None, "不止一次")

    # ⑤ 未登记的空号 → 红，并指出号；登记了就不再红
    seed("## D3 第三条\n\n正文\n")
    expect("反例：跳号且没登记理由会红", 1, NO_GAPS, "D2 缺号")
    expect("正例：跳号登记了理由就不报", 0, {1: "用例登记", 2: "用例登记"})

    # ⑥ 被取代的条目 → 表里状态写成「被 D2 取代」
    seed("## D2 新做法\n\n正文\n\n## D1 旧做法（已被 D2 取代）\n\n正文\n")
    expect("正例：被取代的条目状态正确", 0)
    table = f.read_text(encoding="utf-8")
    if "| D1 | 旧做法 | 被 D2 取代 |" in table:
        print("  ✓ 被取代的条目在表里写明被谁取代")
    else:
        print("  ✗ 被取代的条目状态没写对", file=sys.stderr)
        rc = 1

    return rc


def main() -> int:
    ap = argparse.ArgumentParser(description="决策索引：生成与核对")
    ap.add_argument("--file", default="docs/DECISIONS.md")
    ap.add_argument("--write", action="store_true")
    ap.add_argument("--selftest", action="store_true")
    a = ap.parse_args()
    if a.selftest:
        print("决策索引 · 自测")
        if selftest() == 0:
            print("自测通过：表过期、表消失、重复编号、未登记空号都会红。")
            return 0
        print("自测失败：这道门禁不可信。", file=sys.stderr)
        return 1
    path = Path(a.file)
    return write(path) if a.write else check(path)


if __name__ == "__main__":
    sys.exit(main())
