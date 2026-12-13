#!/usr/bin/env python3
"""逐项计时跑 `just check` 的各道门禁，打印耗时并对超预算的项报警。

为什么需要这个：门禁一变慢，人就会开始绕过它——先是「这次先不跑完整的」，
然后是「本地的门禁不用当真，CI 会跑」。而这种绕过在提交记录里看不出来。
所以时长必须是**每次跑都看得见的数字**，而不是某次 calibration 留下的传说。

做法：`just check` 不再用依赖语法（依赖语法没法逐项计时），改成把门禁清单
（Justfile 里的 `gates := "..."` 变量）作为参数交给本脚本，由本脚本挨个
`just <目标>` 跑并计时。清单仍然只有一份，就在 Justfile 里；
`scripts/gate-negative.sh` 与 `scripts/check-invariants.sh` 都从同一个变量读。

预算怎么来的：首次全量实测的耗时 × 3（向上取整到便于阅读的数）。
留三倍余量是因为门禁时长受机器冷热、增量/全量编译影响很大；
预算的作用是抓「数量级变化」，不是抓「慢了 10%」。

退出码：0 = 全部门禁通过（超预算只警告，不判红——慢不等于错）；
        其他 = 某道门禁的退出码（停在它那里，后续不再跑）。

用法：
  python3 scripts/gate-timing.py "fmt-check clippy test"   # 逐项计时
  python3 scripts/gate-timing.py --selftest                # 负向自测
  python3 scripts/gate-timing.py --plan "fmt-check test"   # 只看清单与预算
"""

from __future__ import annotations

import os
import re
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

# 每项预算（秒）。键是 just 配方名；没登记的项用 DEFAULT_BUDGET。
#
# 数值 = 2026-12-05 本机全量实测 × 3（向上取整到便于阅读的数），且不低于 10s。
# 实测那轮 clippy / test 被另一个分支的半成品编译错误挡住，没量到真实值，
# 这两项按「冷缓存、增量编译不了」的经验给 300s / 300s——它们本来也该是
# 唯一会超过一分钟的门禁。改预算要有理由：先看 CI 摘要里的实测列，别凭手感调。
BUDGET_S: dict[str, int] = {
    # < 1s 实测：给 10s 下限，扛住冷启动与磁盘抖动
    "typos": 10,
    "check-thresholds": 10,
    # 两次 cargo run（dump + 校验）：冷缓存要重新编译 assay，给 60s。
    "check-policy": 60,
    "check-evidence-marker": 10,
    "check-safe-id": 10,
    # 决策索引的核对与自测：同样走 assay-gates，实测 < 0.7s（含一次已增量的 cargo run）。
    "check-decisions-selftest": 10,
    "check-decisions": 10,
    "check-invariants": 10,
    "check-invariants-selftest": 10,
    # 中文写作门禁：迁进 assay-gates 后同样走 cargo run；14 组自测样本纯内存、不读盘，
    # 真树那趟要读 docs/*.md 与 README（40 多份）。实测都在 1s 内（含一次已增量的 cargo run），
    # 给 10s 下限——真正可能超时的是本轮第一次 `cargo run` 要编 assay-gates，那一下与
    # check-arch / check-web-layers / check-claims 共享同一个成品，谁先到谁付。
    "check-style-selftest": 10,
    "check-style": 10,
    # 读 28 个快照（17 MB，SHA-256 逐份重算）并扫 31 份笔记里的 URL：二进制直跑 0.05s，
    # 原 python 0.06s（两边都付在哈希上，本批不是提速批），自测造 8 棵临时树 0.02s。
    # 预算记的是配方墙钟，含 `cargo run -q` 那层（实测 0.9–2.7s）；给 10s 下限——本轮第一次
    # `cargo run` 要编 assay-gates（那一下与 check-arch / check-claims 共享同一个成品）。
    # 原脚本 docstring 里写的是「24 个 / 791 KB / 27 份」，那是旧批次的数字，搬迁时重新实测过一遍。
    "check-audit-sources-selftest": 10,
    "check-audit-sources": 10,
    # 迁进 assay-gates 后同样走 cargo run：真树要起 30 次 `assay --help` 子进程（1 个顶层 +
    # 29 个子命令），实测 release 0.10–0.12s，原 python 0.17–0.27s；自测在假帮助与假文档上跑，
    # 纯内存，release 实测 < 0.01s，原 python 0.05s。给 10s 下限——真正可能超时的是本轮第一次
    # `cargo run` 要编 assay-gates，以及没有 release 二进制时退化出的 `cargo run -q -p assay`
    # （那一下要编整个 CLI；CI 的 docs job 里它与 check-policy / check-readme 共享同一个成品）。
    "check-help-docs-selftest": 10,
    "check-help-docs": 10,
    # 术语门禁：同样走 assay-gates，实测 0.3s / 0.7s（扫 111 个 .rs + 4 份文档）。
    "check-terms-selftest": 10,
    "check-terms": 10,
    # 材料数字门禁：63 条自测样本要现搭临时树，真树那趟要 glob 全仓并数证据 / 报告目录
    # 的 1500 个文件。静止机器上直接跑 debug 二进制实测：真树 0.73s / selftest 0.19s，
    # 原 python 是 1.4s / 0.15s——真树快一倍，selftest 慢 0.04s。下面量到的是 recipe 全程
    # （just check 实测 1.0s / 0.4s），多出来的是 cargo run 的新鲜度检查那一下。
    # 曾在并行负载下记过一组 2.7–3.5s / 1.5–1.8s 的「搬迁后变慢」，同条件复测不成立，已改写。
    "check-claims-selftest": 10,
    "check-claims": 10,
    # 真源当场算（扫 crates/**.rs 与 web/ 产物）：原 python 实测 0.28s / 0.08s；迁进 assay-gates
    # 后直接跑 debug 二进制实测真树 1.9s / selftest 0.03s，release 二进制 0.36s——比 python 慢的
    # 那截是旧值表那 360 趟全文档扫描（模式以零宽断言开头时没有预筛，6.3s），预筛修好后回到
    # 亚秒级（D146）。下面量到的是 recipe 全程（含一次已增量的 cargo run）：1.90s / 0.28s。
    # 统一给 10s 下限，扛住冷启动与磁盘抖动。
    "check-headline-selftest": 10,
    "check-headline": 10,
    "task-graph": 10,
    # 前端那张 100 项任务图：同一套静态自检，外加第一页的进度块比对。实测 < 1s。
    "task-graph-web": 10,
    # 代理白名单与两个 Rust 适配器逐字对账 + 13 组自测样本，纯读文件；装了 node
    # 再加一次 `node --check`。实测 < 2s。
    "check-proxy-parity": 10,
    # 只读 Justfile 与 ARCHITECTURE 的一节，纯集合比对（现在是 assay-gates 的两个子命令）。
    # 实测 < 0.2s；真正可能超时的是本轮第一次 `cargo run` 要编译 assay-gates，
    # 那一下与 check-arch / check-web-layers 共享同一个成品，谁先到谁付。
    "check-gate-doc": 10,
    "check-links-selftest": 10,
    "check-links": 10,
    "offline-selftest": 10,
    "clean-out-selftest": 10,
    "clean-out": 10,
    "check-unsafe": 10,
    "check-decisions-index": 10,
    # 纯静态扫描：一层目录依赖 / 一处 base 判定 / 一次 PNG 摘要比对 / 一组假输入。
    # 实测都在 1s 内（0.08–0.51s），统一给 10s 下限；og-check 要读整张 78KB PNG，给 15s。
    "check-web-layers": 10,
    "check-pr-target": 10,
    # 纯判断 + 16 组内存样本，不起 gh、不读网络；真跑只读模板一个文件。
    "check-pr-body": 10,
    "merge-guard-selftest": 10,
    # 纯判断 + 造 12 份内存快照，不起 gh、不起子进程
    "check-main-selftest": 10,
    "og-check": 15,
    # 1–10s 实测（× 3）。`check-doc-facts` 迁进 Rust：判据本体两侧同量级
    # （旧 shell 1.49–2.04s / 新二进制直调 1.35–1.70s，同一棵树各跑 3 轮，差在读 77 份
    # 文档 + 数一个 880KB 的包），但 recipe 走 `cargo run` 实测 1.4–4.9s——多出来的是
    # cargo 的 freshness 检查，不是判据。预算 15s 因此不动，留的正是这段编译检查余量。
    "check-doc-facts": 15,
    "check-arch": 15,
    "check-web-platform": 10,
    "check-doctest": 15,
    "check-doctest-selftest": 15,
    "check-cli-json": 10,
    "check-cli-json-selftest": 10,
    "wasm-offline-selftest": 15,
    # 首屏体积：只读 dist 里现成的文件做 gzip（wasm 5.6MB 一档），实测 0.2s；
    # 0.5s 是冷盘抖动，给它二十倍仍不到 5 秒的目标。
    "web-budget": 10,
    # 41 条真实入口逐条点，实测 5.7s（含一次负向：站点缺 data.json）。
    "verify-ui": 20,
    # 纯键盘全流程，每一步要等焦点落定，实测 13.4s；比 verify-ui 慢一倍是正常的。
    "verify-ui-keys": 45,
    # 八视图 × 三档盒模型，实测 27.2s（1280 + 820 + 390 各一轮）。
    "ui-geom": 90,
    "ui-zoom": 50,
    # 十六次 axe 扫描（八视图 × 亮暗），实测 20.2s；与 ui-zoom 同一量级。
    "ui-theme": 40,
    # 十六份 PDF（八视图 × 亮暗）+ 逐页灰度，实测 48s；分页/像素比 axe 贵，给三倍。
    "ui-print": 150,
    "verify-package-selftest": 20,
    "check-readme": 20,
    "check-readme-selftest": 30,
    "check-mutants": 60,
    # > 10s 实测（× 3）
    "verify-evidence": 90,
    # 这三项都要逐份读 500 个证据目录 / 1502 条清单，跟 verify-evidence 同一量级：
    # 实测 45.6–47.5s（2026-12-05，三次全量跑一致），原来给的 10s 一直在报警。
    "verify-reports": 150,
    "verify-bundle": 150,
    "proofs": 150,
    "gate-negative": 90,
    # 预算被 `lake build` 主导（冷缓存要把 Lean 那棵树整编一遍），迁进 assay-gates 后这一下不变：
    # 真树实测 14.3s（2026-12-13，`just check` 里的那次）、单独跑 31.8s（含 `cargo run` 那一下
    # 编译与半冷缓存）、--selftest 8.6s；180 继续算的是冷缓存那一次。
    "check-rule-parity": 180,
    "deny": 210,
    "lint-docs": 60,
    "fmt-check": 30,
    "bundle": 60,
    # 没量到真实值（见上面注释）
    "clippy": 300,
    "clippy-wasm": 300,
    "test": 300,
    # 前端纯函数目录覆盖率：要整轮重编 assay-web（含 llvm 插桩）再跑 568 条测试，
    # 本机热缓存约 30s、冷缓存到两分钟。它是 `test` 的同量级，不是亚秒门禁。
    "web-coverage": 240,
}
# 没登记的项按这个算：宁可宽一点，别让新门禁第一天就天天报警。
DEFAULT_BUDGET = 120


def gates_from_justfile() -> list[str]:
    """读 Justfile 里的门禁清单。

    与 `gate-negative.sh` / `check-invariants.sh` 读的是同一个变量：三张表
    （清单 / 负向登记 / 预算）靠同一个来源才能逐项对得上。用默认预算顶住的项
    不算登记——`--selftest` 会把它们点出来，否则「预算是多少」就退回传说。
    """
    text = (ROOT / "Justfile").read_text(encoding="utf-8")
    m = re.search(r'^gates[ \t]*:=[ \t]*"([^"]+)"', text, re.M)
    if not m:
        return []
    return m.group(1).split()


def budget_of(target: str) -> int:
    return BUDGET_S.get(target, DEFAULT_BUDGET)


def verdict(seconds: float, budget: int, rc: int = 0) -> str:
    """单项判定：先看这道门禁过没过，再说慢不慢。

    这句以前只答「慢不慢」，于是失败的门禁在日志里写成 `ok`，下一行才说「停在 X」。
    一行红字配一个 ok，读的人会把它当成绿的——门禁的输出把红写成绿，比没门禁更危险。
    """
    if rc != 0:
        return "fail"
    return "ok" if seconds <= budget else "超预算"


def render_row(
    index: int, total: int, target: str, seconds: float, budget: int, rc: int = 0
) -> str:
    return (
        f"[{index:2d}/{total}] {seconds:7.1f}s / 预算 {budget:4d}s  "
        f"{verdict(seconds, budget, rc):<7s}{target}"
    )


def summary_markdown(
    rows: list[tuple[str, float, int, int]],
    elapsed: float,
    budget: int,
    failed: str | None,
) -> str:
    """CI 摘要（GitHub Actions 会把它渲染到 job 页面）。"""
    over = [(t, s, b) for t, s, b, rc in rows if rc == 0 and s > b]
    lines = [
        "### 门禁耗时",
        "",
        f"共 {len(rows)} 项，总时长 **{elapsed:.1f}s**，预算 {budget}s"
        f"（{'超预算' if elapsed > budget else '在预算内'}）。",
        "",
        "| # | 门禁 | 耗时 | 预算 | 判定 |",
        "|---|---|---|---|---|",
    ]
    for i, (t, s, b, rc) in enumerate(rows, 1):
        lines.append(f"| {i} | `{t}` | {s:.1f}s | {b}s | {verdict(s, b, rc)} |")
    if over:
        lines += [
            "",
            "**超预算项：**" + "、".join(f"`{t}` {s:.1f}s/{b}s" for t, s, b in over),
        ]
    if failed:
        lines += ["", f"**停在 `{failed}`**，后续门禁未跑。"]
    return "\n".join(lines) + "\n"


def write_step_summary(text: str) -> None:
    """只在 CI 里写；本地跑不产生任何文件。"""
    dest = os.environ.get("GITHUB_STEP_SUMMARY")
    if not dest:
        return
    try:
        with open(dest, "a", encoding="utf-8") as fh:
            fh.write(text)
    except OSError as exc:  # 摘要写不进去不该让门禁结果失真
        print(f"  （写 CI 摘要失败：{exc}）", file=sys.stderr)


def run(gates: list[str]) -> int:
    if not gates:
        print(
            "没有门禁可跑：check 清单为空。空清单上的「全部通过」是假绿。",
            file=sys.stderr,
        )
        return 2
    total_budget = sum(budget_of(g) for g in gates)
    print(f"门禁计时：{len(gates)} 项，预算合计 {total_budget}s")
    rows: list[tuple[str, float, int, int]] = []
    started = time.monotonic()
    failed: str | None = None
    code = 0
    for i, gate in enumerate(gates, 1):
        t0 = time.monotonic()
        rc = subprocess.call(["just", gate], cwd=ROOT)
        spent = time.monotonic() - t0
        b = budget_of(gate)
        rows.append((gate, spent, b, rc))
        print(render_row(i, len(gates), gate, spent, b, rc))
        if spent > b:
            print(
                f"  ⚠ {gate} 用了 {spent:.1f}s，超过预算 {b}s：要么这次机器慢，要么它真的变重了",
                file=sys.stderr,
            )
        if rc != 0:
            failed, code = gate, rc
            break
    elapsed = time.monotonic() - started
    over = [t for t, s, b, rc in rows if rc == 0 and s > b]
    tail = f"停在 {failed}，后续未跑" if failed else "全部通过"
    print(
        f"总时长 {elapsed:.1f}s / 预算 {total_budget}s；{len(rows)}/{len(gates)} 项；{tail}"
    )
    if over:
        print(
            f"超预算：{'、'.join(over)}（慢不判红，但要在 CI 摘要里看得见）",
            file=sys.stderr,
        )
    write_step_summary(summary_markdown(rows, elapsed, total_budget, failed))
    return code


def selftest() -> int:
    """负向自测：把「超预算必须说出来」「停了必须点名」变成可判定的断言。"""
    problems: list[str] = []

    def expect(name: str, got, want) -> None:
        if got != want:
            problems.append(f"{name}：期望 {want!r}，实际 {got!r}")

    expect("刚好等于预算算 ok", verdict(10.0, 10), "ok")
    expect("超一点算超预算", verdict(10.4, 10), "超预算")
    expect("失败的项判 fail", verdict(1.0, 10, 1), "fail")
    expect("失败且超预算也判 fail", verdict(99.0, 10, 1), "fail")
    expect("没登记的项有默认预算", budget_of("某个新门禁"), DEFAULT_BUDGET)
    expect("登记过的项用登记值", budget_of("test"), BUDGET_S["test"])

    # 三张表必须逐项相等：清单里每一道都要有显式预算。
    # 缺一条就是「预算回到了传说」，而预算恰恰是这门禁唯一要守的东西。
    gates = gates_from_justfile()
    if not gates:
        problems.append("Justfile 里读不到 gates 清单（或清单为空）")
    missing = [g for g in gates if g not in BUDGET_S]
    if missing:
        problems.append("这些门禁没有显式预算，只剩默认值：" + "、".join(missing))

    rows = [("fast", 1.0, 10, 0), ("slow", 99.0, 10, 0)]
    md = summary_markdown(rows, 100.0, 20, None)
    if "`slow`" not in md or "超预算项" not in md:
        problems.append("摘要里没点名超预算的项")
    if "**50.0s**" not in md and "100.0s" not in md:
        problems.append("摘要里没有总时长")
    md_fail = summary_markdown(rows[:1], 1.0, 20, "slow")
    if "停在 `slow`" not in md_fail:
        problems.append("摘要里没写停在哪一项")
    row = render_row(1, 2, "x", 3.0, 10)
    if "ok" not in row or "x" not in row:
        problems.append(f"单项行格式不对：{row!r}")
    red = render_row(2, 2, "x", 3.0, 10, 1)
    if "fail" not in red or " ok " in red:
        problems.append(f"失败的门禁没在行内判红：{red!r}")
    md_red = summary_markdown([("x", 3.0, 10, 1)], 3.0, 20, "x")
    if "| fail |" not in md_red:
        problems.append(f"失败的门禁在摘要里没判红：{md_red!r}")

    if problems:
        for p in problems:
            print(f"✗ {p}", file=sys.stderr)
        return 1
    print("gate-timing 自测通过：失败判红、超预算会报警、停了会点名、总时长进摘要")
    return 0


def plan(gates: list[str]) -> int:
    total = 0
    for g in gates:
        b = budget_of(g)
        total += b
        print(
            f"  {g:28s} 预算 {b:4d}s{'（未登记，用默认值）' if g not in BUDGET_S else ''}"
        )
    print(f"  合计 {total}s，共 {len(gates)} 项")
    return 0


def main(argv: list[str]) -> int:
    if not argv:
        print(__doc__)
        return 2
    if argv[0] == "--selftest":
        return selftest()
    if argv[0] == "--plan":
        return plan(_split(argv[1:]))
    if argv[0] in ("-h", "--help"):
        print(__doc__)
        return 0
    return run(_split(argv))


def _split(args: list[str]) -> list[str]:
    """既接受 `"a b c"` 一个参数，也接受 `a b c` 多个参数。"""
    out: list[str] = []
    for a in args:
        out.extend(a.split())
    return out


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
