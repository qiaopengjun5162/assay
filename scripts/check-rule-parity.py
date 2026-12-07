#!/usr/bin/env python3
"""规则规格 ↔ 实现的穷举对账。

为什么要有这道门禁：`TopProofs.lean` 证的是「这批数据满足阈值」，规则是给定的。
`checks::fires_core` 如果把 `>` 写成 `>=`，定理照样全过——定理与实现用的是同一份
代码。`lean/FiresSpec.lean` 是规则「应该是什么」的**独立**描述，本脚本负责让它和
Rust 实现逐组合对账：

1. `lake build`：规格本身要过类型检查（含边界定理，拒绝 sorry）；
2. `lake env lean --run Parity.lean`：生成两段对照——640 组输入 × 10 条规则
   = 6,400 条结论，另加 6 个真实阈值 × 3 个见证点 = 18 条阈值边界结论；
3. `cargo test --test rule_parity -- --ignored`：Rust 侧逐行重算并比对。

两段各管一类错：主表看规则组合（`fires_core` 把哪条写反了），阈值边界表看
「> 还是 >=」（主表里 `overdue` / `empty_rate_high` 是薄壳算好的 Bool，
阈值本身不在域内，写错了 6,400 条会一起对得上）。

对账表**不入库**：入库的表会变成可以手改的第三个真相，而它唯一合法的来源是
规格的现算结果。

`--selftest` 证明这道门禁真的会红：改一条结论、抽掉一条规则、给一张空表，
三种都必须失败——只证明「对的表能过」等于没证明。

退出码：0 = 规格与实现逐条一致；1 = 有不一致 / 门禁形同虚设；2 = 环境问题
（缺 lake / cargo）。
"""

from __future__ import annotations

import argparse
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import NoReturn

ROOT = Path(__file__).resolve().parent.parent
LEAN_DIR = ROOT / "lean"
TABLE_ENV = "ASSAY_RULE_PARITY_TABLE"
HEADER = "schema,all_empty_cols,empty_rate_high,desc_len,has_preview,sample_rows,stopped,overdue,kind,verdict"
LAG_MARKER = "-- lag --"
LAG_HEADER = "days,limit,verdict"
EXPECTED_ROWS = 6_400
EXPECTED_LAG_ROWS = 18


def fail(msg: str, code: int = 1) -> NoReturn:
    print(f"FAIL {msg}", file=sys.stderr)
    raise SystemExit(code)


def need(tool: str, hint: str) -> str:
    path = shutil.which(tool)
    if path is None:
        fail(f"找不到 {tool}（{hint}）——这是环境问题，不是结论", 2)
    return path


def run(
    cmd: list[str], cwd: Path, env: dict[str, str] | None = None
) -> subprocess.CompletedProcess:
    return subprocess.run(cmd, cwd=cwd, env=env, capture_output=True, text=True)


def build_spec() -> None:
    """`lake build`：类型检查规格与生成器。证明不过（含 sorry）这里就红。"""
    lake = need(
        "lake",
        "装 elan：https://github.com/leanprover/elan，工具链由仓库根 lean-toolchain 指定",
    )
    r = run([lake, "build"], LEAN_DIR)
    if r.returncode != 0:
        print(r.stdout, file=sys.stderr)
        print(r.stderr, file=sys.stderr)
        fail("lake build 失败：规格或边界定理没通过")


def generate_table(dest: Path) -> None:
    lake = need("lake", "装 elan：https://github.com/leanprover/elan")
    with open(dest, "w", encoding="utf-8") as out:
        r = subprocess.run(
            [lake, "env", "lean", "--run", "Parity.lean"],
            cwd=LEAN_DIR,
            stdout=out,
            stderr=subprocess.PIPE,
            text=True,
        )
    if r.returncode != 0:
        print(r.stderr, file=sys.stderr)
        fail("生成对照表失败")
    rows = dest.read_text(encoding="utf-8").splitlines()
    try:
        marker_at = rows.index(LAG_MARKER)
    except ValueError:
        fail(f"对照表缺 `{LAG_MARKER}` 段：阈值边界（7/10/45/400/90/365）没有对账")
    main_rows, lag_rows = rows[:marker_at], rows[marker_at + 1 :]
    if not main_rows or main_rows[0].strip() != HEADER:
        fail(f"对照表表头不对：{main_rows[0] if main_rows else '<空>'}")
    if len(main_rows) - 1 != EXPECTED_ROWS:
        fail(
            f"对照表 {len(main_rows) - 1} 行，期望 {EXPECTED_ROWS}——域改了却没同步两边"
        )
    if not lag_rows or lag_rows[0].strip() != LAG_HEADER:
        fail(f"阈值边界段表头不对：{lag_rows[0] if lag_rows else '<空>'}")
    if len(lag_rows) - 1 != EXPECTED_LAG_ROWS:
        fail(
            f"阈值边界段 {len(lag_rows) - 1} 行，期望 {EXPECTED_LAG_ROWS}"
            "——阈值集合或见证点改了却没同步两边"
        )


def compare(table: Path) -> subprocess.CompletedProcess:
    cargo = need("cargo", "装 Rust 工具链")
    env = dict(os.environ)
    env[TABLE_ENV] = str(table)
    return run(
        [
            cargo,
            "test",
            "-p",
            "assay-core",
            "--test",
            "rule_parity",
            "--",
            "--ignored",
            "--nocapture",
        ],
        ROOT,
        env,
    )


def expect_pass(table: Path) -> None:
    r = compare(table)
    if r.returncode != 0:
        print(r.stdout, file=sys.stderr)
        print(r.stderr, file=sys.stderr)
        fail("规格与实现不一致（或测试没能跑起来）")


def expect_red(label: str, table: Path, needle: str) -> None:
    r = compare(table)
    out = r.stdout + r.stderr
    if r.returncode == 0:
        fail(f"自测失效：{label} 应该让对账失败，但它通过了")
    if needle not in out:
        fail(
            f"自测失效：{label} 失败了，但不是以预期理由（找不到「{needle}」）\n{out[:2000]}"
        )
    print(f"  PASS {label} → 红，且指出了原因")


def selftest(table: Path) -> None:
    # ① 正的必须过（否则下面的「负」没有意义）。
    expect_pass(table)
    print(f"  PASS 正面基线：{EXPECTED_ROWS} + {EXPECTED_LAG_ROWS} 条逐条一致")

    rows = table.read_text(encoding="utf-8").splitlines()

    # ② 改一条结论：把某一行最后一段 true/false 翻过来。
    flipped = list(rows)
    for i, line in enumerate(flipped[1:], start=1):
        parts = line.rsplit(",", 1)
        verdict = parts[1].strip()
        parts[1] = "false" if verdict == "true" else "true"
        flipped[i] = ",".join(parts)
        break
    bad = table.with_name("table-flipped.csv")
    bad.write_text("\n".join(flipped) + "\n", encoding="utf-8")
    expect_red("改掉一条结论", bad, "不一致")

    # ③ 抽掉一条规则：行数不足，必须点名「域变了」而不是悄悄少比 10%。
    dropped = [
        line
        for line in rows
        if not line.endswith(",no-preview,true")
        and not line.endswith(",no-preview,false")
    ]
    bad = table.with_name("table-dropped.csv")
    bad.write_text("\n".join(dropped) + "\n", encoding="utf-8")
    expect_red("抽掉一条规则", bad, "覆盖")

    # ④ 两段都只剩表头：空集合上的「一致」是最典型的假绿。
    bad = table.with_name("table-empty.csv")
    bad.write_text(
        HEADER + "\n" + LAG_MARKER + "\n" + LAG_HEADER + "\n", encoding="utf-8"
    )
    expect_red("空表", bad, "行")

    # ⑤ 翻掉一条阈值边界结论：「恰好等于不算超过」写反了。
    lag_at = rows.index(LAG_MARKER)
    flips = list(rows)
    for i in range(lag_at + 2, len(flips)):  # 跳过 marker 与表头
        parts = flips[i].rsplit(",", 1)
        parts[1] = "true" if parts[1].strip() == "false" else "false"
        flips[i] = ",".join(parts)
        break
    bad = table.with_name("table-lag-flipped.csv")
    bad.write_text("\n".join(flips) + "\n", encoding="utf-8")
    expect_red("翻掉一条阈值边界结论", bad, "阈值边界")


def main() -> int:
    ap = argparse.ArgumentParser(description="规格 ↔ 实现穷举对账")
    ap.add_argument(
        "--selftest",
        action="store_true",
        help="证明这道门禁真的会红（改结论 / 抽规则 / 空表）",
    )
    args = ap.parse_args()

    build_spec()
    print("lake build：规格与边界定理通过")

    with tempfile.TemporaryDirectory(prefix="rule-parity-") as tmp:
        table = Path(tmp) / "table.csv"
        generate_table(table)
        print(f"对照表：{EXPECTED_ROWS} 行（640 组输入 × 10 条规则）")
        print(f"阈值边界：{EXPECTED_LAG_ROWS} 行（6 个阈值 × 3 个见证点）")

        if args.selftest:
            selftest(table)
            print("selftest PASS：四种破坏都让门禁变红")
            return 0

        expect_pass(table)

    print(f"PASS 规格 ↔ 实现逐条一致：{EXPECTED_ROWS} + {EXPECTED_LAG_ROWS} 条结论")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
