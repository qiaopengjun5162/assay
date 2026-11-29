#!/usr/bin/env python3
"""变异测试门禁的判定逻辑。

覆盖率回答「这行代码被执行过吗」，变异测试回答「断言抓得住错误吗」。
两者都要：前者便宜、能指向没写测试的模块；后者贵、但能拆穿「跑过了但没断言」。

这道门禁判四件事：

1. **分数地板**：杀死率不低于 `FLOOR`。只许上调——为了变绿而下调，
   等于把门禁变回装饰。
2. **没有未登记的存活**：每个存活的变异体都必须在
   `.cargo/mutants-survivors.txt` 里有一行，写清为什么允许它活着。
   新代码没断言 → 新增的存活不在白名单里 → 红。
3. **白名单不过期**：条目对应的变异体已经被杀死时必须删掉那行，
   否则清单会变成「历史上曾经允许过」的垃圾场。
4. **取样范围没有漏洞**：`crates/core/src` 下每个文件都必须被显式决定
   ——要么在 `examine_globs` 里，要么在下面的 `EXCLUDED` 里写明理由。
   新增一个判定模块而不管它，门禁直接红。

它证明的是「测试集在这批变异上够硬」，不是「测试集足够」。这句话很重要：
没被 cargo-mutants 造出来的错误，这道门禁一无所知。
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

# ── 阈值 ──────────────────────────────────────────────────────

#: 杀死率地板（百分比）。实测值写在旁边，只许上调。
#: 引入前 79.2%（补齐断言前）；2026-11-29 补齐 scoring / checks / guard / matrix /
#: drift / history 的断言后 93.7%（326/348）。地板取 90：低于实测、高于起点，
#: 下调必须是一个单独的、写明理由的 PR。
FLOOR = 90.0

#: 本轮存活变异体的总数上限（按条数，不按唯一键）。
#: 实测在 22~30 之间随平台与机器浮动（原因见「环境相关」那一类），
#: 所以取上沿 30；再往上就必须在 diff 里改这个数字，reviewer 会看见。
MAX_SURVIVORS = 30

#: cargo-mutants 结果目录（相对仓库根）。
OUT_DIR = "target/mutants"

#: 白名单里每条必须带的原因分类前缀。
#:
#: 「环境相关」是实测逼出来的：同一批变异体在 macOS 上被杀死、在 Linux CI 上存活
#: （PR #113 首跑：本地 22 条，CI 30 条）。原因是对应的那几条测试依赖平台或外部状态。
#: 这类条目**缺失时不算过期**——否则本地和 CI 会互判对方「白名单过期」。
#: 但它是一个缺陷标记，不是免罪符：上限 `MAX_ENV` 卡住，必须逐条降到 0。
REASONS = ("等价变异", "只能靠超时", "待补", "环境相关")
ENV_REASON = "环境相关"

#: 「环境相关」条目的上限（按唯一键）。写死是为了让它只能减少。
MAX_ENV = 7

#: 不在闸门内的 core 文件，以及为什么。
#: 键是文件名；理由要能回答「漏掉这里会怎样」。
EXCLUDED: dict[str, str] = {
    "aggregate.rs": "纯计数聚合；第二阶段纳入，先把 util 的等价变异甄别完再动",
    "util.rs": "round_to / safe_id 等工具，多数字面量边界属等价变异，需逐个甄别",
    "api.rs": "网络 + 分页，变异体会卡在超时；由 gate-negative.sh 在产物层守",
    "pack.rs": "tar 打包，IO 为主；由 verify-release.sh 在交付层守",
    "evidence.rs": "落盘与哈希，IO 为主；由 verify-evidence 逐份重算守",
    "news_source.rs": "上游 JSON 形状适配，由 news-check / news-gate 端到端守",
    "fixture_source.rs": "测试夹具读取，本身不产出判定",
    "config.rs": "环境变量与端点配置，由 `just probe` 守",
    "explain.rs": "调用模型服务，变异体会卡在超时；由 guard 门禁守输出",
    "single.rs": "单数据集报告渲染，由 verify-reports 在产物层守",
    "lean.rs": "起 lean 子进程，需要假二进制才能测；由 proofs 门禁守",
    "audit.rs": "快照读写，IO 为主；由 verify-evidence 守",
    "model.rs": "派生类型，几乎没有判定逻辑",
    "lib.rs": "crate 根：只有 `pub mod` 与重导出，没有判定逻辑",
}

MUTANT_NAME = re.compile(r"^(?P<file>[^:]+):\d+:\d+: (?P<desc>.+)$")


def mutant_key(name: str) -> str:
    """把 `file:line:col: 描述` 归一成稳定键。

    行号会随任何编辑漂移；拿行号做白名单的键，清单每隔几天就全过期，
    人只会无脑重刷一遍，白名单就失去意义了。
    """
    m = MUTANT_NAME.match(name)
    if not m:
        return name
    return f"{m.group('file')}: {m.group('desc')}"


def load_survivors(outcomes_path: Path) -> tuple[list[str], dict[str, int]]:
    """返回（存活键列表, 各类计数）。超时算存活：测试挂起不等于抓住了错误。"""
    with outcomes_path.open(encoding="utf-8") as fh:
        data = json.load(fh)
    return aggregate(data.get("outcomes", []))


def aggregate(items: list[dict]) -> tuple[list[str], dict[str, int]]:
    """把（可能是多个分片拼起来的）结局列表汇总成存活清单与计数。"""
    counts = {"caught": 0, "missed": 0, "timeout": 0, "unviable": 0}
    survivors: list[str] = []
    for item in items:
        summary = item.get("summary")
        scenario = item.get("scenario", {})
        if summary == "Baseline" or "Mutant" not in scenario:
            continue
        name = scenario["Mutant"]["name"]
        if summary == "CaughtMutant":
            counts["caught"] += 1
        elif summary == "MissedMutant":
            counts["missed"] += 1
            survivors.append(mutant_key(name))
        elif summary == "Timeout":
            counts["timeout"] += 1
            survivors.append(mutant_key(name))
        elif summary == "Unviable":
            counts["unviable"] += 1
    return sorted(survivors), counts


def parse_allowlist(path: Path) -> tuple[list[tuple[str, str]], list[str]]:
    """读白名单。格式：`<稳定键>  # <原因分类>：<说明>`。

    返回的是**列表**而不是字典：同一文件里同一函数可能有两处相同的变异
    （例如 `extract` 里两个 `i += 1`），它们的键完全一样，用字典会把两条并成一条，
    于是「又出现一条同样的存活」就检不出来了。
    """
    entries: list[tuple[str, str]] = []
    problems: list[str] = []
    if not path.exists():
        return entries, [f"白名单不存在：{path}"]
    for lineno, raw in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        if "  # " not in line:
            problems.append(f"{path.name}:{lineno} 缺少原因（格式：<键>  # <原因>）")
            continue
        key, reason = line.split("  # ", 1)
        key, reason = key.strip(), reason.strip()
        if not key:
            problems.append(f"{path.name}:{lineno} 键是空的")
            continue
        if not reason:
            problems.append(f"{path.name}:{lineno} 原因是空的")
            continue
        if not reason.startswith(REASONS):
            problems.append(
                f"{path.name}:{lineno} 原因要以 {' / '.join(REASONS)} 开头，"
                f"实际是「{reason[:20]}」"
            )
            continue
        entries.append((key, reason))
    return entries, problems


def in_scope(root: Path) -> tuple[set[str], list[str]]:
    """读 `.cargo/mutants.toml` 的 examine_globs，并核对每个 core 文件都有去留。"""
    config = root / ".cargo/mutants.toml"
    if not config.exists():
        return set(), [".cargo/mutants.toml 不存在：cargo-mutants 会跑全量"]
    with config.open("rb") as fh:
        data = tomllib.load(fh)
    globs = data.get("examine_globs") or []
    scoped = {Path(g).name for g in globs}

    problems: list[str] = []
    actual = {p.name for p in (root / "crates/core/src").glob("*.rs")}
    for name in sorted(actual - scoped - set(EXCLUDED)):
        problems.append(
            f"crates/core/src/{name} 既不在 examine_globs 也不在 EXCLUDED："
            "新模块要不要进变异门禁必须显式决定"
        )
    for name in sorted(scoped & set(EXCLUDED)):
        problems.append(f"crates/core/src/{name} 同时出现在 examine_globs 和 EXCLUDED")
    for name in sorted(scoped - actual):
        problems.append(f"examine_globs 里的 {name} 不存在于 crates/core/src")
    return scoped, problems


def _reason_of(allowed: list[tuple[str, str]], key: str) -> str:
    """取某条键的原因（同键多条时取第一条，它们本来就该写成同一个原因）。"""
    for k, r in allowed:
        if k == key:
            return r
    return ""


def judge(
    survivors: list[str],
    counts: dict[str, int],
    allowed: list[tuple[str, str]],
    floor: float,
    max_survivors: int,
) -> list[str]:
    """返回失败原因列表，空表示通过。纯函数，方便自测。"""
    failures: list[str] = []
    scored = counts["caught"] + counts["missed"] + counts["timeout"]
    if scored == 0:
        failures.append("一个变异体都没跑：检查 examine_globs 是否为空")
        return failures

    score = counts["caught"] * 100.0 / scored
    if score + 1e-9 < floor:
        failures.append(
            f"杀死率 {score:.1f}% 低于地板 {floor:.0f}%（"
            f"{counts['caught']}/{scored}）"
        )

    # 按**唯一键**比对，不按重数。
    #
    # 一开始用的是多重集，理由是「同一文件同一函数有两处相同的变异，不该被合并成一条」。
    # 实测推翻了它：同一条测试在不同机器上时灵时不灵，重数随之变化（同一批代码，
    # 本地 22 条、CI 30 条），多集比对会让两边互判对方「白名单过期」。
    # 现在只判「有没有出现新的**种类**」，重数交给总量上限兜住。
    allowed_keys = {k for k, _ in allowed}
    seen = set(survivors)

    unregistered = sorted(seen - allowed_keys)
    for key in unregistered[:10]:
        failures.append(f"未登记的存活变异体：{key}")
    if len(unregistered) > 10:
        failures.append(f"……另有 {len(unregistered) - 10} 条未登记")

    stale = sorted(allowed_keys - seen)
    # 「环境相关」的条目允许不在本轮结果里（换平台/换机器就可能被杀），
    # 但它们本身必须是「真的环境相关」——数量受 MAX_ENV 约束。
    stale = [k for k in stale if not _reason_of(allowed, k).startswith(ENV_REASON)]
    for key in stale[:10]:
        failures.append(f"白名单已过期（该变异体现在被杀死了，删掉这行）：{key}")

    env_entries = [k for k, r in allowed if r.startswith(ENV_REASON)]
    if len(env_entries) > MAX_ENV:
        failures.append(
            f"「环境相关」条目 {len(env_entries)} 条超过上限 {MAX_ENV}："
            "这类条目是缺陷标记（测试依赖平台或外部状态），不是免罪符"
        )

    if len(survivors) > max_survivors:
        failures.append(
            f"存活 {len(survivors)} 条超过上限 {max_survivors}："
            "又放过了一条，必须在 PR 里写明并同步改 MAX_SURVIVORS"
        )
    return failures


# ── 自测 ──────────────────────────────────────────────────────


def selftest() -> int:
    ok_counts = {"caught": 90, "missed": 10, "timeout": 0, "unviable": 5}
    base = [
        ("crates/core/src/a.rs: replace + with - in f", "等价变异：无符号类型"),
    ]
    survivors = ["crates/core/src/a.rs: replace + with - in f"]

    cases = [
        (
            "全部杀死、白名单空",
            [],
            {"caught": 100, "missed": 0, "timeout": 0, "unviable": 3},
            [],
            0.0,
            0,
            False,
        ),
        (
            "分数低于地板",
            [],
            {"caught": 50, "missed": 50, "timeout": 0, "unviable": 0},
            [],
            82.0,
            10,
            True,
        ),
        (
            "超时计为存活并拉低分数",
            ["crates/core/src/a.rs: delete ! in f"],
            {"caught": 80, "missed": 0, "timeout": 20, "unviable": 0},
            [("crates/core/src/a.rs: delete ! in f", "只能靠超时：循环不前进")],
            82.0,
            10,
            True,  # 80/100 = 80% < 82%
        ),
        (
            "未登记的存活",
            ["crates/core/src/b.rs: replace < with <= in g"],
            ok_counts,
            base,
            82.0,
            10,
            True,
        ),
        (
            "白名单内的存活",
            survivors,
            ok_counts,
            base,
            82.0,
            10,
            False,
        ),
        (
            # 同一变异文本在同一文件里出现两次（两个 `i += 1`），登记一次即可——
            # 我们守的是「有没有出现新的种类」，重数由总量上限兜住。
            "同一键出现两次只登记一次",
            survivors * 2,
            ok_counts,
            base,
            82.0,
            10,
            False,
        ),
        (
            "白名单过期",
            [],
            ok_counts,
            base,
            82.0,
            10,
            True,
        ),
        (
            # 换平台跑时「环境相关」的条目可能被杀掉，不该判过期——否则本地和 CI
            # 会互判对方「白名单过期」，谁也合不进去。
            "环境相关条目本轮缺失不算过期",
            [],
            ok_counts,
            [("crates/core/src/a.rs: replace + with - in f", "环境相关：平台差异")],
            82.0,
            10,
            False,
        ),
        (
            "白名单超过上限",
            survivors,
            ok_counts,
            base,
            82.0,
            0,
            True,
        ),
    ]

    failures = 0
    for name, surv, counts, allowed, floor, cap, should_fail in cases:
        got = judge(surv, counts, allowed, floor, cap)
        red = bool(got)
        if red != should_fail:
            failures += 1
            print(f"  FAIL {name}：期望{'报错' if should_fail else '通过'}")
            for line in got or ["（通过）"]:
                print(f"       {line}")
        else:
            print(f"  OK   {name}")

    # 键归一：行号漂移不该让白名单失效。
    shifted = mutant_key("crates/core/src/a.rs:999:3: replace + with - in f")
    if shifted != "crates/core/src/a.rs: replace + with - in f":
        failures += 1
        print(f"  FAIL 键归一：得到 {shifted}")
    else:
        print("  OK   键归一（丢掉行号）")

    # 白名单格式：缺原因、原因不以分类开头，都要报问题。
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / "survivors.txt"
        path.write_text(
            "crates/core/src/a.rs: replace + with - in f\n"
            "crates/core/src/a.rs: replace - with + in g  # 随便写写\n"
            "crates/core/src/a.rs: replace * with / in h  # 等价变异：整数溢出\n",
            encoding="utf-8",
        )
        allowed, problems = parse_allowlist(path)
        if len(allowed) != 1 or len(problems) != 2:
            failures += 1
            print(f"  FAIL 白名单格式：allowed={len(allowed)} problems={problems}")
        else:
            print("  OK   白名单格式（缺原因 / 分类不对都拦）")

        # 覆盖检查：新增 core 文件不登记去留 → 红。
        root = Path(tmp) / "repo"
        (root / "crates/core/src").mkdir(parents=True)
        (root / ".cargo").mkdir()
        (root / "crates/core/src/scoring.rs").write_text("", encoding="utf-8")
        (root / "crates/core/src/brand_new.rs").write_text("", encoding="utf-8")
        (root / ".cargo/mutants.toml").write_text(
            'examine_globs = ["crates/core/src/scoring.rs"]\n', encoding="utf-8"
        )
        _, problems = in_scope(root)
        if not any("brand_new.rs" in p for p in problems):
            failures += 1
            print(f"  FAIL 取样覆盖：未发现未登记的 brand_new.rs（{problems}）")
        else:
            print("  OK   取样覆盖（新文件必须显式决定）")

    if failures:
        print(f"\n自测失败：{failures} 个场景没有按预期反应", file=sys.stderr)
        return 1
    print("自测通过：门禁的每个判定都能红，键不随行号漂移")
    return 0


# ── 入口 ──────────────────────────────────────────────────────


def main() -> int:
    parser = argparse.ArgumentParser(add_help=True)
    parser.add_argument("--root", default=".")
    parser.add_argument("--selftest", action="store_true")
    parser.add_argument("--report", action="store_true", help="复用上次结果，不重跑")
    parser.add_argument("--jobs", default="", help="并行数，默认交给 cargo-mutants")
    parser.add_argument(
        "--shards",
        type=int,
        default=1,
        help="把变异体切成 N 片依次跑再合并。本机有单进程时长上限时用 2~3",
    )
    args = parser.parse_args()

    if args.selftest:
        return selftest()

    root = Path(args.root).resolve()
    scope, problems = in_scope(root)
    if problems:
        print("取样范围有问题：", file=sys.stderr)
        for p in problems:
            print(f"  {p}", file=sys.stderr)
        return 2

    out = root / OUT_DIR
    outcomes = out / "mutants.out" / "outcomes.json"

    if not args.report:
        # 全新 checkout 里没有 target/（本机早就有了，所以本地永远看不见这个问题）。
        # cargo-mutants 会先建 target/mutants，父目录不存在时直接报
        # `create output parent directory` 并以退出码 1 结束。
        (root / OUT_DIR).parent.mkdir(parents=True, exist_ok=True)
        # 分片是为了绕开「单个进程不能跑太久」的环境限制（本机实测约 10 分钟被中断）。
        # 每片仍是完整的一次 cargo-mutants，只跑其中 1/N 的变异体；跑完合并结局。
        shards = max(1, args.shards)
        merged: list[dict] = []
        # 注意：cargo-mutants 的 --shard 是 0 起始的（0/N … (N-1)/N）。
        for k in range(shards):
            if shards == 1:
                shard_out = OUT_DIR
                extra: list[str] = []
            else:
                shard_out = f"target/mutants-shard{k}"
                extra = ["--shard", f"{k}/{shards}"]
            cmd = [
                "cargo",
                "mutants",
                "-p",
                "assay-core",
                "--output",
                shard_out,
                *extra,
            ]
            if args.jobs:
                cmd += ["--jobs", args.jobs]
            print(
                f"运行：{' '.join(cmd)}（取样 {len(scope)} 个模块"
                + (f"，分片 {k}/{shards}" if shards > 1 else "")
                + "）",
                flush=True,
            )
            completed = subprocess.run(cmd, cwd=root)
            # cargo-mutants 用退出码区分结局：0 全杀死 / 2 有存活 / 3 有超时。
            # 这三种都是「跑完了、结果可判」，是否可接受交给下面的 judge。
            # 其余（4 参数或环境错误、5 基线构建失败、信号打断）才是真的不可信。
            if completed.returncode not in (0, 2, 3):
                print(
                    f"cargo-mutants 退出码 {completed.returncode}：这一片结果不可信",
                    file=sys.stderr,
                )
                return 2
            shard_json = root / shard_out / "mutants.out" / "outcomes.json"
            if not shard_json.exists():
                print(f"分片 {k} 没有产出结果：{shard_json}", file=sys.stderr)
                return 2
            with shard_json.open(encoding="utf-8") as fh:
                merged.extend(json.load(fh).get("outcomes", []))

        if shards > 1:
            outcomes.parent.mkdir(parents=True, exist_ok=True)
            with outcomes.open("w", encoding="utf-8") as fh:
                json.dump({"outcomes": merged}, fh)

    if not outcomes.exists():
        print(f"找不到结果文件：{outcomes}", file=sys.stderr)
        return 2

    survivors, counts = load_survivors(outcomes)
    allowed, format_problems = parse_allowlist(
        root / ".cargo/mutants-survivors.txt"
    )
    if format_problems:
        for p in format_problems:
            print(p, file=sys.stderr)
        return 2

    failures = judge(survivors, counts, allowed, FLOOR, MAX_SURVIVORS)
    scored = counts["caught"] + counts["missed"] + counts["timeout"]
    score = counts["caught"] * 100.0 / scored if scored else 0.0

    print()
    print(
        f"变异测试：{counts['caught']}/{scored} 杀死（{score:.1f}%，地板 {FLOOR:.0f}%）"
        f"，不可编译 {counts['unviable']}"
    )
    print(
        f"存活 {len(survivors)} 条（白名单 {len(allowed)} 条，上限 {MAX_SURVIVORS}）："
        f"错过 {counts['missed']} + 超时 {counts['timeout']}"
    )

    if failures:
        print("\n门禁失败：", file=sys.stderr)
        for f in failures:
            print(f"  {f}", file=sys.stderr)
        print(
            "\n补断言，或把这条登记进 .cargo/mutants-survivors.txt 并写清为什么。"
            "登记前先问一句：这个变异体活下来，会不会让某个结论悄悄变错？",
            file=sys.stderr,
        )
        return 1

    print("变异测试门禁通过。")
    return 0


if __name__ == "__main__":
    sys.exit(main())
