#!/usr/bin/env bash
# 守「判定阈值只有一份定义」：judge 里定义，web 只能 re-export。
#
# 原来这道门禁比对两份字面量（web 不依赖 core，只能拿副本）。实时模式起 web 依赖
# `assay-judge`（纯判定层，无 IO，编得到 wasm），副本失去了存在的理由——而「两份文本
# 相等」本来就比「只有一份定义」弱：改一处忘另一处要等门禁跑完才知道，且比的是文本，
# `0.30` 与 `0.3` 的写法差异还要额外归一才不误报。
#
# 现在它红的是相反的事：**web 侧又出现了第二份字面量定义**。
# 数值漂移不会编译失败，只会让页面和报告给出两个互相打脸的数字——项目已经吃过这个亏
# （见 `crates/judge/src/checks.rs` 模块文档与 D30）。
#
# 用法：bash scripts/check-thresholds.sh
# 退出码：0 = 只有一份定义；1 = web 侧出现副本或缺 re-export；2 = 解析不到常量。
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

python3 - <<'PY'
import re
import sys
from pathlib import Path

JUDGE_CHECKS = Path("crates/judge/src/checks.rs")
WEB_CONST = Path("crates/web/src/constants.rs")

#: 阈值在 judge 里的写法。改了格式要同步这里，否则这道门禁会以「解析不到」退出 2。
JUDGE_DEFINE_PAT = r"pub const {NAME}[^=]*=\s*([0-9.]+)\s*;"
#: web 侧的第二份字面量定义——**不该存在**。
WEB_DEFINE_PAT = r"pub const {NAME}[^=]*=\s*[0-9.]+\s*;"
#: web 侧应当只有 re-export。两种写法都认：单条与花括号批量。
WEB_REEXPORT_PAT = (
    r"pub use\s+assay_judge::checks::(?:\{([^}]*)\}|([A-Za-z_][A-Za-z0-9_]*))\s*;"
)

try:
    checks = JUDGE_CHECKS.read_text(encoding="utf-8")
    web = WEB_CONST.read_text(encoding="utf-8")
except OSError as e:
    print(f"读源码失败：{e}", file=sys.stderr)
    sys.exit(2)


def judge_value(name: str) -> str:
    m = re.search(JUDGE_DEFINE_PAT.format(NAME=re.escape(name)), checks)
    if not m:
        print(f"解析失败：judge 源码里找不到常量 {name}（写法可能变了）", file=sys.stderr)
        sys.exit(2)
    return m.group(1).strip()


def web_reexported() -> set[str]:
    out: set[str] = set()
    for group, single in re.findall(WEB_REEXPORT_PAT, web):
        if single:
            out.add(single)
        else:
            out.update(part.strip() for part in group.split(",") if part.strip())
    return out


reexported = web_reexported()
bad = 0
print("阈值唯一来源：judge 定义，web 只能 re-export")
for name in ("DESC_MIN", "EMPTY_RATE_HIGH"):
    value = judge_value(name)
    duplicated = re.search(WEB_DEFINE_PAT.format(NAME=re.escape(name)), web)
    has_reexport = name in reexported
    ok = not duplicated and has_reexport
    detail = "re-export" if has_reexport else "缺 re-export"
    if duplicated:
        detail += "，却又写了一份字面量"
    print(f"  {'OK  ' if ok else 'FAIL'} {name:18} judge={value}  web={detail}")
    if not ok:
        bad += 1

# `STOPPED_CYCLES` 不再比对：那对常量连着两份实现，比的是「两份列表是否一字不差」，
# 而真正要保证的是「同一条数据在页面和报告里结论一样」。现在停更只在 judge 判一次
# （`checks::CYCLE_TABLE` + `is_stopped_cycle`），导出成 `Row.stopped` 一个布尔值，
# 前端直接读——没有第二份实现，也就没有可漂移的东西。见 docs/DECISIONS.md D66。

if bad:
    print(
        f"\n{bad} 项不满足「只有一份定义」。阈值写在 `crates/judge/src/checks.rs`，"
        "`crates/web/src/constants.rs` 只能\n`pub use assay_judge::checks::{...}`——"
        "再写一份字面量，页面与报告就会对同一条数据给出两个互相打脸的数字（D30）。",
        file=sys.stderr,
    )
    sys.exit(1)

print("  全部一致。")
PY
