#!/usr/bin/env bash
# 合入后核验：部署边界顶端的那个提交，必须有一轮**跑完且结论为 success** 的 ci push run。
#
# 为什么需要它：2026-12-07 的 #320 是在 PR 的 ci run 被 concurrency 取消的状态下合进
# `main` 的，而 `main` 的 push run 也在同一组里被取消——于是那一版在两条线上**没有
# 任何一轮 ci 验证过**。没有人报错：在人不盯着看的时候，「没有 run」和「run 绿了」
# 长得一模一样。`merge-guard.sh` 会把 CANCELLED 判红，但它只在**合之前**被手动调用，
# 而 `gh pr merge` 本身不看 checks。这道脚本补的是合之后那一问：
# **这个提交，到底有没有人完整地问过？**
#
# 判据（缺一即红）：
#   ① 这个 sha 至少有一轮 `ci` 的 push run。PR 的 merge ref 是另一个提交，不算——
#      「PR 上跑过」不等于「合进去的这个提交跑过」；
#   ② 这一轮已经 completed。queued / in_progress 都不是「问过」，是「还在问」；
#   ③ conclusion = success。cancelled 不是「没意见」，是「没跑完」；
#   ④ 这一轮里有 `mutants · 判定` 这个 job。workflow 被改小、判定被摘掉也拦——
#      「整轮全绿」可能是「最深的那道门禁根本没挂上去」。
#
# 用法：
#   ./scripts/check-main-green.sh                    # 查 main 顶端（最常用）
#   ./scripts/check-main-green.sh --ref <branch>     # 任何分支的顶端
#   ./scripts/check-main-green.sh --sha <sha>        # 指定提交
#   ./scripts/check-main-green.sh --json snap.json   # 离线：喂一份快照（CI / 自测）
#   ./scripts/check-main-green.sh --selftest         # 先证明它会红
#
# 退出码：0 = 这个提交被完整地问过；1 = 没问过 / 没跑完 / 没跑过；
#         2 = 环境问题（gh 不在、没登录、取不到、快照坏了）——2 不等于 1：
#             「没量到」不能当成「不通过」，也不能当成「通过」。
#
# 什么时候跑：同步 PR 合入之后、点火发版之前各一次（docs/RELEASE_CHECKLIST.md 第 3 节）。
set -euo pipefail
. "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/lib/py.sh"

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

exec python3 - "$@" <<'PY'
import json
import subprocess
import sys
import time
from pathlib import Path

WORKFLOW = "ci"
REQUIRED_JOB = "mutants · 判定"
NOTE = {
    "cancelled": "cancelled 不是「没意见」，是「没跑完」；同一轮重跑：gh run rerun <id>",
    "timed_out": "timed_out 同样不是结论，是没跑完",
    "startup_failure": "startup_failure 连 job 都没起来，等于没问",
    "action_required": "action_required 是「等人点批准」，不是通过",
}


class Env(Exception):
    """环境问题：拿不到数据，不是「这个提交有问题」。"""


def gh(args: list[str]) -> str:
    last = ""
    for attempt in range(3):
        try:
            return subprocess.run(
                ["gh", *args], capture_output=True, text=True, check=True
            ).stdout
        except FileNotFoundError as exc:
            raise Env("找不到 gh：装 GitHub CLI，或改用 --json 喂快照") from exc
        except subprocess.CalledProcessError as exc:
            last = (exc.stderr or "").strip()
        if attempt < 2:
            time.sleep(2 + attempt * 3)
    raise Env(f"gh 连续三次失败：{last}")


def api(path: str) -> dict:
    out = gh(["api", path])
    try:
        return json.loads(out)
    except json.JSONDecodeError as exc:
        raise Env(f"gh api {path} 返回的不是 JSON：{exc}") from exc


def live(ref: str, sha: str) -> dict:
    """拉一份与 --json 同形的快照。只认 `ci` 的 push run。"""
    repo = gh(["repo", "view", "--json", "nameWithOwner", "--jq", ".nameWithOwner"]).strip()
    if not sha:
        sha = gh(["api", f"repos/{repo}/commits/{ref}", "--jq", ".sha"]).strip()
    payload = api(f"repos/{repo}/actions/runs?head_sha={sha}&event=push&per_page=100")
    runs = [r for r in payload.get("workflow_runs", []) if (r.get("name") or "") == WORKFLOW]
    jobs: dict[str, list] = {}
    if runs:
        run = pick(runs)
        got = api(f"repos/{repo}/actions/runs/{run['id']}/jobs?per_page=100")
        jobs[str(run["id"])] = got.get("jobs", [])
    return {"ref": ref or sha, "sha": sha, "runs": runs, "jobs": jobs}


def load(path: str) -> dict:
    try:
        return json.loads(Path(path).read_text())
    except OSError as exc:
        raise Env(f"读不到 {path}：{exc}") from exc
    except json.JSONDecodeError as exc:
        raise Env(f"{path} 不是合法 JSON：{exc}") from exc


def pick(runs: list[dict]) -> dict:
    """同一 sha 可能有多轮（重跑 / 重触发）：取最新的一次尝试。"""
    return max(
        runs,
        key=lambda r: (r.get("run_attempt") or 1, r.get("created_at") or "", r.get("id") or 0),
    )


def judge(snap: dict) -> list[str]:
    """返回拦下的理由；空列表就是「这个提交被完整地问过」。"""
    for key in ("sha", "runs", "jobs"):
        if key not in snap:
            raise Env(f"快照缺字段 {key!r}——不是「通过」，是没数据可判")

    sha = snap["sha"] or ""
    runs = snap["runs"] or []
    if not runs:
        return ["这个提交没有任何 ci push run —— 从没被问过，不是「没意见」"]

    reasons: list[str] = []
    run = pick(runs)
    rid = run.get("id")

    if run.get("head_sha") and run["head_sha"] != sha:
        reasons.append(f"取到的 run 属于 {run['head_sha'][:7]}，不是 {sha[:7]}")

    status = run.get("status")
    if status != "completed":
        reasons.append(f"ci run {rid} 还是 {status}：没跑完之前，「绿」只是一句愿望")
    else:
        conclusion = run.get("conclusion")
        if conclusion != "success":
            note = NOTE.get(conclusion or "", "")
            reasons.append(f"ci run {rid} 的结论是 {conclusion}" + (f"（{note}）" if note else ""))

    # 没跑完的轮次里，判定 job 可能还没建出来——那不是「摘掉了」，已经由上面那条说清，
    # 别再叠一句把「还没轮到」说成「不在」。
    if status == "completed":
        names = [j.get("name") or "" for j in (snap["jobs"].get(str(rid)) or [])]
        if not any(n.startswith(REQUIRED_JOB) for n in names):
            reasons.append(f"这一轮里没有「{REQUIRED_JOB}」这个 job —— 判定被摘掉或没挂上，等于没问过")
    return reasons


def report(snap: dict, reasons: list[str], quiet: bool = False) -> int:
    sha = snap.get("sha") or "?"
    ref = snap.get("ref") or "?"
    runs = snap.get("runs") or []
    if not quiet:
        print(f"合入后核验：{ref} @ {sha[:7]}")
        if not runs:
            print("  ci run   无")
        else:
            run = pick(runs)
            jobs = snap.get("jobs", {}).get(str(run.get("id"))) or []
            print(f"  ci run   {run.get('id')}（attempt {run.get('run_attempt') or 1}，{run.get('event')}）")
            print(f"  结论     {run.get('status')} · {run.get('conclusion')}")
            print(f"  job      {len(jobs)} 个")
    if not reasons:
        if not quiet:
            print("  OK   这一版被完整地问过：整轮结束了、结论 success、判定在。")
        return 0
    if not quiet:
        for reason in reasons:
            print(f"  FAIL {reason}")
        print("  这一提交不能当作已核验的版本引用；修法见 docs/RELEASE_CHECKLIST.md 第 3 节。")
    return 1


def snap(runs: list[dict], jobs: dict[str, list] | None = None, sha: str = "a" * 40, ref: str = "main") -> dict:
    return {"ref": ref, "sha": sha, "runs": runs, "jobs": jobs or {}}


def mkrun(**kw) -> dict:
    base = {
        "id": 1,
        "name": WORKFLOW,
        "event": "push",
        "head_sha": "a" * 40,
        "status": "completed",
        "conclusion": "success",
        "run_attempt": 1,
        "created_at": "2026-12-07T11:00:00Z",
    }
    base.update(kw)
    return base


def mkjob(name: str, conclusion: str) -> dict:
    return {"name": name, "conclusion": conclusion}


GOOD_JOBS = {
    "1": [
        mkjob("rust · fmt / clippy / test / deny", "success"),
        mkjob("mutants · 判定（合并各片结果）", "success"),
    ]
}


def selftest() -> int:
    """先证明它会红，再证明它不会误杀。"""
    cases = [
        ("干净轮", snap([mkrun()], GOOD_JOBS), 0),
        ("被 cancelled 的一轮（#320 的形状）", snap([mkrun(conclusion="cancelled")], GOOD_JOBS), 1),
        ("超时被砍", snap([mkrun(conclusion="timed_out")], GOOD_JOBS), 1),
        ("有 job 真失败", snap([mkrun(conclusion="failure")], GOOD_JOBS), 1),
        ("还在排队", snap([mkrun(status="queued", conclusion=None)], GOOD_JOBS), 1),
        ("还在跑", snap([mkrun(status="in_progress", conclusion=None)], GOOD_JOBS), 1),
        ("这个提交没有任何 run", snap([]), 1),
        (
            "整轮全绿但没有判定 job（workflow 被改小）",
            snap([mkrun()], {"1": [mkjob("rust · fmt / clippy / test / deny", "success")]}),
            1,
        ),
        (
            "纯文档轮：判定 skipped，整轮仍 success",
            snap([mkrun()], {"1": [mkjob("rust · fmt / clippy / test / deny", "success"),
                                    mkjob("mutants · 判定（合并各片结果）", "skipped")]}),
            0,
        ),
        (
            "同一提交两轮：新的那轮 cancelled",
            snap(
                [mkrun(id=9, created_at="2026-12-07T10:00:00Z"),
                 mkrun(id=10, created_at="2026-12-07T12:00:00Z", conclusion="cancelled")],
                GOOD_JOBS,
            ),
            1,
        ),
        ("取到的 run 属于别的提交", snap([mkrun(head_sha="b" * 40)], GOOD_JOBS), 1),
        ("快照缺 runs（坏数据）", {"sha": "a" * 40, "jobs": {}}, 2),
    ]

    failed = 0
    for name, fixture, want in cases:
        try:
            rc = report(fixture, judge(fixture), quiet=True)
        except Env:
            rc = 2
        got = 0 if rc == 0 else rc
        mark = "✓" if got == want else "✗"
        print(f"  {mark} {name}：期望退出 {want}，实得 {got}")
        if got != want:
            failed += 1
    if failed:
        print(f"自测失败：{failed} 例不符")
        return 1
    print("自测通过：没问过 / 没跑完 / 没跑过 / 判定不在，四类都拦得下；干净轮不误杀。")
    return 0


def main(argv: list[str]) -> int:
    ref, sha, path = "main", "", None
    if "--selftest" in argv:
        return selftest()
    for flag in ("--ref", "--sha", "--json"):
        if flag in argv:
            i = argv.index(flag)
            if i + 1 >= len(argv):
                raise Env(f"{flag} 后面要跟一个值")
            if flag == "--ref":
                ref = argv[i + 1]
            elif flag == "--sha":
                sha = argv[i + 1]
            else:
                path = argv[i + 1]
    if path:
        fixture = load(path)
        return report(fixture, judge(fixture))
    fixture = live(ref, sha)
    return report(fixture, judge(fixture))


try:
    sys.exit(main(sys.argv[1:]))
except Env as exc:
    print(f"环境问题：{exc}")
    sys.exit(2)
PY
