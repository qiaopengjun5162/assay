#!/usr/bin/env bash
# 合并前置门禁：CI 没全绿就不许合。
#
# 为什么需要它：2026-12-06 的 #281 是带着红的 `rust · fmt / clippy / test / deny`
# 合进主干的，`docs · Markdown lint` 那一轮还是 cancelled。`gh pr merge` 只看
# 「GitHub 说能不能合」（冲突面），**不看 checks**；门禁因此形同虚设，等下一个
# PR 从主干 rebase 时才轮到它替上一笔还债：`check-terms` 在主干上亮了一条
# 「榜单」，「榜单」是这次定位话术里最不该出现的词。
#
# 这道门禁把「能不能合」拆成可以逐条判死的事实，而不是一句「看着都绿了」：
#
#   1. 所有 check 的 conclusion 必须是 SUCCESS（或是明确允许跳过的 SKIPPED）；
#      FAILURE / CANCELLED / TIMED_OUT / ACTION_REQUIRED / STALE 一律拦下——
#      cancelled 尤其危险，它不是「没意见」，是「没跑完」。
#   2. `mergeable` 必须是 MERGEABLE（CONFLICTING 就是有冲突，UNKNOWN 是 GitHub
#      还没算完，等一会儿再问，不要当成能合）。
#   3. base 必须是开发主干 `refactor/raw-table`；唯一例外是 `main`，那是部署边界，
#      只接受主干 → main 的发布同步（见 docs/START_HERE_ZH.md 第 2 节）。
#   4. 草稿不许合。
#
# 用法：
#   ./scripts/merge-guard.sh --pr 281        # 查一个 PR（联网）
#   ./scripts/merge-guard.sh --json f.json   # 查一份已保存的 rollup（自测/离线）
#   ./scripts/merge-guard.sh --selftest      # 先证明它自己会红
#   ./scripts/merge-guard.sh --pr 281 --force "理由"   # 明知红还合，理由必填
# 退出码：0 = 可以合；1 = 拦下；2 = 环境问题（gh 不在、没登录、JSON 坏了）。
set -euo pipefail
. "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/lib/py.sh"

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

exec python3 - "$@" <<'PY'
import json
import subprocess
import sys
import time
import tempfile
from pathlib import Path

TRUNK = "refactor/raw-table"
DEPLOY = "main"
BAD = {
    "FAILURE",
    "CANCELLED",
    "TIMED_OUT",
    "ACTION_REQUIRED",
    "STALE",
    "STARTUP_FAILURE",
}
OK = {"SUCCESS", "SKIPPED", "NEUTRAL"}


class Env(Exception):
    """环境问题：拿不到数据，不是「PR 有问题」。"""


def fetch(pr: str) -> dict:
    """取 PR 状态。GraphQL 会偶发 EOF，重试三次；三次都失败才算环境问题。"""
    # `headRefName` 必须在这个列表里：`judge()` 靠它认「往 main 合的发布同步」。
    # 漏掉时 `pr.get("headRefName")` 恒为空，任何 base=main 的 PR 都会被
    # 报成 `head 是 ''`——#334（0.2.22 发布同步）实测被误拦一次。
    fields = (
        "number,title,isDraft,baseRefName,headRefName,mergeable,"
        "mergeStateStatus,statusCheckRollup"
    )
    last = ""
    for attempt in range(3):
        try:
            out = subprocess.run(
                ["gh", "pr", "view", pr, "--json", fields],
                capture_output=True,
                text=True,
                check=True,
            ).stdout
            return json.loads(out)
        except FileNotFoundError as exc:
            raise Env("找不到 gh：装 GitHub CLI 或改用 --json") from exc
        except subprocess.CalledProcessError as exc:
            last = exc.stderr.strip()
        except json.JSONDecodeError as exc:
            last = f"返回不是 JSON：{exc}"
        if attempt < 2:
            time.sleep(2 + attempt * 3)
    raise Env(f"gh pr view {pr} 连续三次失败：{last}")


def load(path: str) -> dict:
    try:
        return json.loads(Path(path).read_text())
    except OSError as exc:
        raise Env(f"读不到 {path}：{exc}") from exc
    except json.JSONDecodeError as exc:
        raise Env(f"{path} 不是合法 JSON：{exc}") from exc


def judge(pr: dict) -> list[str]:
    """返回拦下的理由；空列表就是能合。"""
    reasons: list[str] = []

    base = pr.get("baseRefName") or ""
    if base not in (TRUNK, DEPLOY):
        reasons.append(f"base 是 {base!r}，必须是 {TRUNK}（发布同步才允许 {DEPLOY}）")
    if base == DEPLOY:
        head = pr.get("headRefName") or ""
        if head != TRUNK:
            reasons.append(f"往 {DEPLOY} 合只接受 {TRUNK} → {DEPLOY} 的发布同步，这次 head 是 {head!r}")

    if pr.get("isDraft"):
        reasons.append("PR 还是草稿")

    mergeable = pr.get("mergeable")
    if mergeable == "CONFLICTING":
        reasons.append("mergeable = CONFLICTING：有冲突，先解")
    elif mergeable == "UNKNOWN":
        reasons.append("mergeable = UNKNOWN：GitHub 还没算完，等一会儿再问")
    elif mergeable != "MERGEABLE":
        reasons.append(f"mergeable = {mergeable!r}，不认识的状态也拦")

    checks = pr.get("statusCheckRollup") or []
    if not checks:
        reasons.append("一个 check 都没有——没跑过的 PR 不算绿")

    for check in checks:
        name = check.get("name") or check.get("context") or "?"
        conclusion = check.get("conclusion")
        state = check.get("state")
        if conclusion is None and state is None:
            reasons.append(f"{name}：没有结论（还在跑？）")
            continue
        verdict = conclusion or state
        if verdict in BAD:
            reasons.append(f"{name}：{verdict}")
        elif verdict not in OK:
            reasons.append(f"{name}：{verdict} 不在允许集合里")
    return reasons


def report(pr: dict, reasons: list[str], force: str | None) -> int:
    title = pr.get("title", "(无标题)")
    num = pr.get("number", "?")
    if not reasons:
        print(f"可以合 · #{num} {title}")
        return 0
    if force:
        print(f"明知故犯 · #{num} {title}（理由：{force}）")
        for reason in reasons:
            print(f"  ! {reason}")
        return 0
    print(f"拦下 · #{num} {title}")
    for reason in reasons:
        print(f"  ! {reason}")
    print("确认要合就加 --force \"理由\"，并把理由写进 PR 评论。")
    return 1


FIXTURE_CLEAN = {
    "number": 1,
    "title": "干净 PR",
    "isDraft": False,
    "baseRefName": TRUNK,
    # 自测的 fixture 必须跟 `fetch()` 的真实字段一致。少了这个键，
    # 「base=main + head=主干应放行」那条用例会因 head 为空而碰巧红成
    # 期望值，bug 于是逃过自测（实测过一次）。
    "headRefName": TRUNK,
    "mergeable": "MERGEABLE",
    "statusCheckRollup": [
        {"name": "rust", "conclusion": "SUCCESS"},
        {"name": "docs", "conclusion": "SUCCESS"},
    ],
}


def twist(**kwargs) -> dict:
    pr = json.loads(json.dumps(FIXTURE_CLEAN))
    pr.update(kwargs)
    return pr


def selftest() -> int:
    """先证明它自己会红，再证明它不会误杀。"""
    cases = [
        ("干净 PR", FIXTURE_CLEAN, 0),
        (
            "带着 FAILURE 合",
            twist(statusCheckRollup=[{"name": "rust", "conclusion": "FAILURE"}]),
            1,
        ),
        (
            "被 cancelled 当成跑过",
            twist(statusCheckRollup=[{"name": "docs", "conclusion": "CANCELLED"}]),
            1,
        ),
        (
            "还有 check 在跑",
            twist(
                statusCheckRollup=[
                    {"name": "rust", "conclusion": "SUCCESS"},
                    {"name": "wasm", "conclusion": None, "state": None},
                ]
            ),
            1,
        ),
        ("一个 check 都没有", twist(statusCheckRollup=[]), 1),
        ("有冲突", twist(mergeable="CONFLICTING"), 1),
        ("还没算完", twist(mergeable="UNKNOWN"), 1),
        # 发布同步：base=main、head=主干，其余全绿就该放行。
        ("发布同步（base=main，head=主干）", twist(baseRefName=DEPLOY), 0),
        (
            "base=main 但 head 不是主干",
            twist(baseRefName=DEPLOY, headRefName="fix/something"),
            1,
        ),
        ("base 既不是主干也不是 main", twist(baseRefName="release/x"), 1),
        ("草稿", twist(isDraft=True), 1),
    ]

    failed = 0
    with tempfile.TemporaryDirectory() as tmp:
        for name, fixture, want in cases:
            path = Path(tmp) / "pr.json"
            path.write_text(json.dumps(fixture))
            rc = report(load(str(path)), judge(load(str(path))), None)
            got = 0 if rc == 0 else 1
            mark = "✓" if got == want else "✗"
            print(f"  {mark} {name}：期望退出 {want}，实得 {rc}")
            if got != want:
                failed += 1
    if failed:
        print(f"自测失败：{failed} 例不符")
        return 1
    print(f"自测通过：{len(cases)} 类用例全部符合期望（该拦的拦下，该放的放行）。")
    return 0


def main(argv: list[str]) -> int:
    if not argv:
        print(__doc__.strip() if __doc__ else "用法：--pr N | --json FILE | --selftest")
        return 2

    force = None
    if "--force" in argv:
        i = argv.index("--force")
        if i + 1 >= len(argv):
            raise Env("--force 后面要跟一句理由")
        force = argv[i + 1]

    if "--selftest" in argv:
        return selftest()

    if "--json" in argv:
        pr = load(argv[argv.index("--json") + 1])
    elif "--pr" in argv:
        pr = fetch(argv[argv.index("--pr") + 1])
    else:
        raise Env("要么 --pr N，要么 --json FILE，要么 --selftest")

    return report(pr, judge(pr), force)


try:
    sys.exit(main(sys.argv[1:]))
except Env as exc:
    print(f"环境问题：{exc}")
    sys.exit(2)
PY
