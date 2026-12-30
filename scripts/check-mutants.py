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
4. **取样范围没有漏洞**：`crates/judge/src` 与 `crates/core/src` 下每个文件
   都必须被显式决定
   ——要么在 `examine_globs` 里，要么在下面的 `EXCLUDED` 里写明理由。
   新增一个判定模块而不管它，门禁直接红。
   同时，**登记本身必须带理由**：只写文件名（或理由短到没有信息量）
   等于默认放行，下一个人照着抄一行就把门禁绕过去了。
5. **登记的包真的会被变异**：`examine_globs` 里每条路径所在的 crate 必须在
   `MUTATE_PACKAGES` 里。cargo-mutants 只对 `-p` 选中的包造变异体：登记了
   `crates/judge/src/*.rs` 而 `-p` 只给 `assay-core` 时，它**不报错也不警告**，
   只是安静地不碰那些文件——上面四条判定全部照旧成立，于是门禁全绿，
   而阈值与评分那两千多行一行都没被考过。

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
#: drift / history 的断言后 93.7%，同日修掉脏测试（testtmp）后回到诚实值 94.0%
#: （327/348）。2026-11-30 把产物清单 `bundle.rs` 纳入取样（+30 个变异体、28 个被杀）
#: 后为 94.4%（355/376）。
#: 地板取 90：低于实测、高于起点，下调必须是一个单独的、写明理由的 PR。
FLOOR = 90.0

#: 本轮存活变异体的总数上限（按条数，不按唯一键）。
#:
#: 2026-11-29 修掉脏测试后的实测值是 21，取 22：留 1 条余量给「同一变异在新文件里
#: 再出现一次」，再多就必须在 diff 里改这个数字，reviewer 会看见。
#:
#: 2026-12-06 改为 26（见 D100）。这个数**不是**「放宽」：22 对应的是 411 个变异体 /
#: 15 个模块上的数，此后取样扩到 900+ 个 / 17 个模块（aigc、diff、
#: proof、redact、field_baseline、admission、provenance、raw_table 陆续纳入），
#: 7 个新模块各自带进来一批存活。先把能杀的 51 条杀掉（77 → 26，杀死率 91.3% →
#: 97.1%），再把上限对齐到**实测存活的条数** 26（25 个唯一键，其中一条在两个位置
#: 各出现一次），不留余量：任何一条新存活都立刻红。注意这里是**条数**不是白名单
#: 行数——白名单按唯一键登记，两者差的那 1 条正是「同一变异在两处出现」。
#: 改这个数字必须同步改 D100，否则 review 只看到数字变了。
#:
#: 2026-12-07：`policy.rs` 并入后一度把上限抬到 30——方向错了。多出来的那几条并不
#: 是等价变异，而是断言不够：`validate_ids -> Ok(())` 之所以存活，是因为 `validate()`
#: 的两个分支都返回 `Err`，测试分辨不出是谁在拦。补齐用例后 policy.rs 只剩 1 条
#: （等价变异），全局存活回报 21 条，上限收回 26。
MAX_SURVIVORS = 26

#: cargo-mutants 结果目录（相对仓库根）。
OUT_DIR = "target/mutants"

#: 每个变异体的测试超时下限（秒）——**唯一出处**。
#:
#: 两个入口（CI 的单片、本地整轮）都从这一个常量取值，再传成 CLI 参数
#: `--minimum-test-timeout`。曾经只有 CI 入口传了它，本地入口漏掉，于是本地按
#: 「乘数 × 基线」自己算出 83 秒（另一片 73 秒）——同一个门禁在两个入口上量的
#: 是两把尺子，本地复跑也因此不能用来裁定 CI 的真假超时。见 D103。
#:
#: 这个数被调过四次，每次都有证据：
#:   20 秒 → 8 路并行下被基线放大成 38 秒/次，8 个「循环不前进」的变异体
#:           吃掉 5 分钟墙钟
#:   5 秒  → 假超时：drift 的算术变异明明「被杀死的」，只因测试跑了 6 秒
#:   15 秒 → 本地够、CI 不够：run 47,611,178,350 的 shard 4 独有 9 条超时，
#:           而 field_baseline 的 `delete !` 本地 1.67 秒就红了 7 条
#:   90 秒 → 见下
#
#: cargo-mutants 默认按「基线测试时间 × 5」自动定阈值，当前基线 8 秒
#: → 41 秒；而变异体那一步的 test 阶段实测正常就要 32~33 秒（编译变体
#: 之后还要链接 + 跑全量 lib 测试），余量只剩 25%，机器一忙就把**被测试
#: 抓住**的变异体记成 TIMEOUT。本轮实证：eval.rs 的
#: `delete match arm (true, false)` 在 CI 上是 50 秒 TIMEOUT，本地把这条
#: arm 删掉跑全量 `cargo test -p assay-core --lib`，1.17 秒内两个测试失败
#: ——它是 caught，不是挂起。真挂起的（guard::extract 那 8 条）照样会在
#: 90 秒被杀，单片多等约 4 分钟，仍远低于 40 分钟上限。
MIN_TEST_TIMEOUT = 90

#: 被变异的包（`cargo mutants -p` 的取值）。
#:
#: 判定逻辑拆到 `assay-judge` 之后这里必须跟着加。实测（2026-12-10，拆完 crate 的
#: 工作树）：`-p assay-core` 只有 543 个变异体、`crates/judge` **0 个**；两个包都选
#: 是 975 个、judge 432 个。那 432 个里装着阈值登记表（`checks.rs`）、字段分类与
#: 问题分（`scoring.rs`）、数字护栏（`guard.rs`）——也就是这道门禁存在的全部理由。
#:
#: 失配不会报错：cargo-mutants 不碰没选中的包，而取样范围守卫、杀死率、存活白名单
#: 都只看「跑出来的那些」，于是门禁一路绿。`package_problems` 逐条核对，不靠人记得。
MUTATE_PACKAGES = ("assay-core", "assay-judge")

#: 命令行里每个开关都只该出现一次：重复传参会让 cargo-mutants 直接报错退出，
#: 而分片 job 看到的是「这一片跑不完」，报错信息藏在日志里（D103 补充那次）。
FLAGS = ("--output", "--shard", "--jobs", "--minimum-test-timeout")

#: 白名单里每条必须带的原因分类前缀。
#:
#: 曾经有第四类「环境相关」，用来解释「同一提交在 macOS 上 22 条存活、Linux CI 上 30 条」。
#: 2026-11-29 查清了：不是平台差异，是 `export` / `pack` 的测试用固定名字的 `/tmp`
#: 目录，`cargo-mutants --jobs 4` 并行跑时互相 `remove_dir_all`，而 cargo-mutants
#: 把「测试失败」一律记成 caught——于是任意变异体（包括 drift 里纯函数的）都会
#: 随机看起来「被杀死了」。判定被噪声污染，白名单只能靠一整套补丁维持虚假一致。
#: 修掉（`crates/core/src/testtmp.rs`）之后跨平台结果一致，这一分类随之删除：
#: 现在**任何**条目在本轮结果里缺失都判过期，没有例外。
REASONS = ("等价变异", "只能靠超时", "待补")

#: 登记理由的最短长度（去掉空白后的字符数）。
#: 「只写文件名」和「理由写成‘重要’」都会让门禁退化成形式：下一个人照着
#: 抄一行，没人能判断这个去留决定是否成立。12 是下限而非目标——它只能拦
#: 「没写」，判断不了内容好坏，但足以让复制粘贴式的登记在 diff 里显形。
MIN_REASON_CHARS = 12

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
    "csv_source.rs": "文件型源适配器（同 fixture_source）：CSV 解析/列映射不产判定，正确性由 raw_table 变异门禁 + source_contract 逐字节同源守（不变量 15）",
    "config.rs": "环境变量与端点配置，由 `just probe` 守",
    "explain.rs": "调用模型服务，变异体会卡在超时；由 guard 门禁守输出",
    "single.rs": "单数据集报告渲染，由 verify-reports 在产物层守",
    "lean.rs": "起 lean 子进程，需要假二进制才能测；由 proofs 门禁守",
    "audit.rs": "快照读写，IO 为主；由 verify-evidence 守",
    "hzdata_source.rs": "网络 + 赛事 JSON 形状适配，变异体会卡在超时；由适配器单测与产物层守（同 api.rs）",
    "model.rs": "派生类型，几乎没有判定逻辑",
    "lib.rs": "crate 根：只有 `pub mod` 与重导出，没有判定逻辑",
    "testtmp.rs": "只在 `#[cfg(test)]` 下编译的临时目录分配器；是测试基础设施，不是被判定的逻辑",
    "ui.rs": "进度输出开关（进程级 AtomicBool）；它的效果是往 stdout 打一行，断言它得捕获 stdout，"
    "行为层由 check-cli-json 守「stdout 只有一个 JSON 文档」——变异体在那里会被抓住",
    "zj.rs": "浙江平台的响应字段路径（纯解析，不含 IO）：取错路径的表现是判定字段缺失、或停更与逾期判反，"
    "由本模块 8 条单测（含 dopSourceInfo 与目录分页的逐字比对）与实时 e2e 守；同 core 侧 hzdata_source / news_source 的处理",
    "hzdata.rs": "赛事接口的响应字段路径（纯解析，不含 IO）：同 zj.rs；由本模块 5 条单测、source_contract "
    "逐字节同源与产物层 verify-evidence / verify-reports 守",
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


def load_outcomes_file(path: Path) -> list[dict]:
    with path.open(encoding="utf-8") as fh:
        return json.load(fh).get("outcomes", [])


def resolve_shard_path(path: Path) -> Path:
    """把一个分片结果「位置」解析成 outcomes.json。

    目录有两种合法布局：`<dir>/mutants.out/outcomes.json`（本地跑出来的）和
    `<dir>/outcomes.json`（CI 上传 artifact 时被拍平了——`upload-artifact` 只给一个
    文件路径时，产物根目录就是那个文件的父目录）。两种都认，但只认这两种：
    找不到就报错并列出目录里到底有什么，免得下一个人对着「缺失」两个字猜。
    """
    if not path.is_dir():
        return path
    for candidate in (path / "mutants.out" / "outcomes.json", path / "outcomes.json"):
        if candidate.exists():
            return candidate
    raise FileNotFoundError(
        f"{path} 里没有 outcomes.json（找过 mutants.out/outcomes.json 与 outcomes.json），"
        f"目录内容：{[p.name for p in sorted(path.iterdir())]}"
    )


def merge_shard_outcomes(paths: list[Path]) -> list[dict]:
    """把多个分片的结局并成一份。

    少一片就报错，不静默合并：分片少一片 = 少了一批变异体，而判定只会看「并起来的
    结果够不够硬」——它不会发现「本来该有 4 片」。这就是分片方案唯一的新风险，
    所以在合并这一层挡住，而不是指望下面的人去数。
    """
    missing = [str(p) for p in paths if not p.exists()]
    if missing:
        raise FileNotFoundError("分片结果缺失：" + "、".join(missing))
    merged: list[dict] = []
    for p in paths:
        items = load_outcomes_file(p)
        if not items:
            raise ValueError(f"分片结果里没有结局：{p}")
        merged.extend(items)
    return merged


def parse_shard_spec(spec: str) -> tuple[int, int]:
    """`K/N`，K 是 0 起始的（cargo-mutants 的 `--shard k/N` 就是这个口径）。"""
    head, _, tail = spec.partition("/")
    if not head.isdigit() or not tail.isdigit():
        raise ValueError(f"--shard-only 要写成 K/N，收到：{spec}")
    k, n = int(head), int(tail)
    if n < 2 or not 0 <= k < n:
        raise ValueError(f"--shard-only 的 K/N 不合法：{spec}")
    return k, n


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


def reason_chars(text: str) -> int:
    """数去掉空白后的字符数。中文没有词间空格，英文理由也按字符数算。"""
    return sum(1 for ch in text if not ch.isspace())


def reason_problem(where: str, reason: str, detail: str) -> str | None:
    """返回一条登记理由问题；合规时返回 None。"""
    if not reason.strip():
        return f"{where}：登记缺理由（{detail}）"
    n = reason_chars(reason)
    if n < MIN_REASON_CHARS:
        return f"{where}：理由太短（{n} 字）（{detail}）"
    return None


def registration_reasons(root: Path, declared: list[str]) -> list[str]:
    """核对两处登记是否都写了理由：`EXCLUDED` 字典与 `.cargo/mutants.toml`。

    理由不是附注，它是「这个文件为什么可以不被变异测试盯」的唯一证据。
    没有理由的登记等于默认放行——多一行没有代价，门禁就成了摆设。
    这里故意只判长度，不判内容：机器看不懂「为什么」，但能把「没写」变成红。
    """
    problems: list[str] = []

    for name, reason in EXCLUDED.items():
        p = reason_problem(f"EXCLUDED[{name}]", reason, "EXCLUDED")
        if p:
            problems.append(p)

    config = root / ".cargo/mutants.toml"
    if not config.exists():
        # 缺文件由 in_scope 报，避免同一条问题说两遍。
        return problems

    lines = config.read_text(encoding="utf-8").splitlines()
    start = next(
        (i for i, raw in enumerate(lines) if re.match(r"\s*examine_globs\s*=", raw)),
        None,
    )
    if start is None:
        return problems

    # 数组可能是多行（本仓库当前写法）或单行；两种情况都要能定位理由。
    end = start
    if "]" not in lines[start]:
        while end + 1 < len(lines):
            end += 1
            if lines[end].strip().startswith("]"):
                break

    parsed: list[str] = []
    for lineno in range(start, min(end + 1, len(lines))):
        raw = lines[lineno]
        matches = list(re.finditer(r'"([^"]+)"', raw))
        for match in matches:
            path = match.group(1)
            parsed.append(path)
            # 同一行的尾随注释优先，其次接受紧邻上方那行独立注释。
            after = raw[match.end() :]
            reason = after.split("#", 1)[1].strip() if "#" in after else ""
            if not reason and lineno > 0:
                prev = lines[lineno - 1].strip()
                if prev.startswith("#"):
                    reason = prev.lstrip("#").strip()
            p = reason_problem(path, reason, f".cargo/mutants.toml:{lineno + 1}")
            if p:
                problems.append(p)

    if len(parsed) != len(declared):
        problems.append(
            f".cargo/mutants.toml：解析到 {len(parsed)} 条登记、toml 里有 "
            f"{len(declared)} 条：每条 examine_globs 必须单独占一行，"
            "理由写在行尾或紧邻上方，否则这道门禁自己也看不全"
        )
    return problems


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
    # 判定逻辑拆到 `crates/judge/src` 之后，“每个文件都必须有去留”要扫两个目录。
    # 只扫 core 的话，judge 里新增的模块会没人管——而那里现在装的是阈值与评分。
    actual = {
        p.name
        for d in ("crates/judge/src", "crates/core/src")
        for p in (root / d).glob("*.rs")
    }
    for name in sorted(actual - scoped - set(EXCLUDED)):
        problems.append(
            f"{name}（judge/src 或 core/src）既不在 examine_globs 也不在 EXCLUDED："
            "新模块要不要进变异门禁必须显式决定"
        )
    for name in sorted(scoped & set(EXCLUDED)):
        problems.append(f"{name} 同时出现在 examine_globs 和 EXCLUDED")
    for name in sorted(scoped - actual):
        problems.append(
            f"examine_globs 里的 {name} 不存在于 crates/judge/src 或 crates/core/src"
        )

    # 去留决定有了，还必须写清「为什么」。没有理由的登记 = 默认放行。
    problems.extend(registration_reasons(root, globs))
    # 登记了不等于会被变异：没选上的包，cargo-mutants 安静地跳过。
    problems.extend(package_problems(root, globs))
    return scoped, problems


def package_problems(root: Path, globs: list[str]) -> list[str]:
    """核对 `examine_globs` 里每条路径所在的 crate 都在 `MUTATE_PACKAGES` 里。

    这条与「取样范围有没有漏洞」是两件事：一个文件登记了、理由也写了，仍然可能
    因为 `-p` 没选上它所在的包而一行都没被变异。实测差 432 个变异体（543 → 975）。
    """
    problems: list[str] = []
    seen: dict[str, str | None] = {}
    for path in globs:
        parts = Path(path).parts
        if len(parts) < 3 or parts[0] != "crates":
            problems.append(
                f"{path} 不是 `crates/<crate>/src/...` 形状：没法确认它会被变异"
            )
            continue
        crate_dir = parts[1]
        if crate_dir in seen:
            continue
        manifest = root / "crates" / crate_dir / "Cargo.toml"
        if not manifest.exists():
            problems.append(
                f"{path} 所在的 crates/{crate_dir} 没有 Cargo.toml：没法确认它会被变异"
            )
            continue
        with manifest.open("rb") as fh:
            name = (tomllib.load(fh).get("package") or {}).get("name")
        seen[crate_dir] = name
        if name not in MUTATE_PACKAGES:
            problems.append(
                f"{path} 属于包 {name or '（读不到包名）'}，而它不在 MUTATE_PACKAGES"
                f"（{'、'.join(MUTATE_PACKAGES)}）里：cargo-mutants 不会碰它，这条登记等于没写"
            )
    return problems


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
            f"杀死率 {score:.1f}% 低于地板 {floor:.0f}%（{counts['caught']}/{scored}）"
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
    for key in stale[:10]:
        failures.append(f"白名单已过期（该变异体现在被杀死了，删掉这行）：{key}")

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
            # 上限是「正好等于就通过、多一条才红」——否则每次实测值一变，
            # 就会有人以为必须跟着改数字，而不是先问「为什么又多了一条」。
            "存活数正好等于上限",
            survivors,
            ok_counts,
            base,
            82.0,
            len(survivors),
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
            "# 评分类：分类与扣分都走这里\n"
            "examine_globs = [\n"
            '  "crates/core/src/scoring.rs",\n'
            "]\n",
            encoding="utf-8",
        )
        _, problems = in_scope(root)
        if not any("brand_new.rs" in p for p in problems):
            failures += 1
            print(f"  FAIL 取样覆盖：未发现未登记的 brand_new.rs（{problems}）")
        else:
            print("  OK   取样覆盖（新文件必须显式决定）")

        # 登记理由：只写文件名、理由过短，都要红。
        # 临时替换全局 EXCLUDED 会污染其他用例，测完原样恢复。
        saved = dict(EXCLUDED)
        try:
            EXCLUDED.clear()
            EXCLUDED["thin.rs"] = "重要"
            reasons = registration_reasons(root, ["crates/core/src/scoring.rs"])
            if not any("thin.rs" in p and "理由太短" in p for p in reasons):
                failures += 1
                print(f"  FAIL 登记理由：EXCLUDED 理由过短没被拦（{reasons}）")
            else:
                print("  OK   登记理由（EXCLUDED 过短要红）")

            # 条目只有路径、没有行尾或上方注释 → 红。
            (root / ".cargo/mutants.toml").write_text(
                'examine_globs = [\n  "crates/core/src/scoring.rs",\n]\n',
                encoding="utf-8",
            )
            reasons = registration_reasons(root, ["crates/core/src/scoring.rs"])
            if not any("scoring.rs" in p and "登记缺理由" in p for p in reasons):
                failures += 1
                print(f"  FAIL 登记理由：toml 条目缺注释没被拦（{reasons}）")
            else:
                print("  OK   登记理由（toml 条目缺注释要红）")
        finally:
            EXCLUDED.clear()
            EXCLUDED.update(saved)

        # 包覆盖：登记了某个包的文件却没把包选上 → 红。
        # cargo-mutants 不会报错，它只是不碰那个包——实测差 432 个变异体（543 → 975）。
        (root / "crates/judge/src").mkdir(parents=True)
        (root / "crates/core/Cargo.toml").write_text(
            '[package]\nname = "assay-core"\n', encoding="utf-8"
        )
        (root / "crates/judge/Cargo.toml").write_text(
            '[package]\nname = "assay-judge"\n', encoding="utf-8"
        )
        (root / "crates/judge/src/checks.rs").write_text("", encoding="utf-8")
        (root / ".cargo/mutants.toml").write_text(
            "examine_globs = [\n"
            '  "crates/core/src/scoring.rs",  # 字段分类与问题分：判错就是一个安静的错数字\n'
            '  "crates/judge/src/checks.rs",  # 阈值与权重登记表：只在这里出现一次\n'
            "]\n",
            encoding="utf-8",
        )
        global MUTATE_PACKAGES
        saved_pkgs = MUTATE_PACKAGES
        try:
            MUTATE_PACKAGES = ("assay-core",)
            _, problems = in_scope(root)
            if not any("assay-judge" in p and "MUTATE_PACKAGES" in p for p in problems):
                failures += 1
                print(f"  FAIL 包覆盖：没选上的包没有被拦（{problems}）")
            else:
                print("  OK   包覆盖（登记了却没选上的包要红）")
        finally:
            MUTATE_PACKAGES = saved_pkgs

        # 分片合并：并起来要跟单片同样判，少一片必须报错（不能静默把门禁缩小）。
        a = Path(tmp) / "shard0.json"
        b = Path(tmp) / "shard1.json"
        a.write_text(
            json.dumps(
                {
                    "outcomes": [
                        {
                            "summary": "CaughtMutant",
                            "scenario": {
                                "Mutant": {
                                    "name": "crates/core/src/a.rs:1:1: replace + with - in f"
                                }
                            },
                        }
                    ]
                }
            ),
            encoding="utf-8",
        )
        b.write_text(
            json.dumps(
                {
                    "outcomes": [
                        {
                            "summary": "MissedMutant",
                            "scenario": {
                                "Mutant": {
                                    "name": "crates/core/src/a.rs:2:1: delete ! in g"
                                }
                            },
                        }
                    ]
                }
            ),
            encoding="utf-8",
        )
        merged = merge_shard_outcomes([a, b])
        merged_survivors, merged_counts = aggregate(merged)
        expected = {"caught": 1, "missed": 1, "timeout": 0, "unviable": 0}
        if merged_counts != expected or merged_survivors != [
            "crates/core/src/a.rs: delete ! in g"
        ]:
            failures += 1
            print(
                f"  FAIL 分片合并：counts={merged_counts} survivors={merged_survivors}"
            )
        else:
            print("  OK   分片合并（两片的结局并成一份）")

        try:
            merge_shard_outcomes([a, Path(tmp) / "shard2-missing.json"])
        except FileNotFoundError:
            print("  OK   分片缺失（少一片直接报错）")
        else:
            failures += 1
            print("  FAIL 分片缺失：少一片没有报错")

        # 两个入口必须传同一个超时下限：曾经只有 CI 的单片入口传了，本地整轮漏掉，
        # 本地于是按「乘数 × 基线」自己算出 83 秒 / 73 秒——同一门禁，两把尺子（D103）。
        entries = (
            ("本地整轮", mutants_cmd("target/mutants", jobs="8"), None),
            (
                "CI 单片",
                shard_cmd(0, 8, "4"),
                "0/8",
            ),
        )
        for label, cmd, want_shard in entries:
            if "--minimum-test-timeout" in cmd:
                at = cmd.index("--minimum-test-timeout")
                got = cmd[at + 1] if at + 1 < len(cmd) else None
            else:
                got = None
            if want_shard is None:
                shard_ok = "--shard" not in cmd
            else:
                shard_ok = (
                    "--shard" in cmd and cmd[cmd.index("--shard") + 1] == want_shard
                )
            dup = [f for f in FLAGS if cmd.count(f) > 1]
            if dup:
                failures += 1
                print(
                    f"  FAIL 参数重复：{label} 里 {dup} 出现了不止一次 → {' '.join(cmd)}"
                )
                continue
            if got == str(MIN_TEST_TIMEOUT) and shard_ok:
                print(f"  OK   超时下限（{label}：--minimum-test-timeout {got}）")
            else:
                failures += 1
                print(
                    f"  FAIL 超时下限：{label} 没传同一个下限"
                    f"（got={got} shard_ok={shard_ok}）"
                )

        # 两个入口都要把两个包选上：只传 assay-core 时 judge 的变异体一个都不生成。
        for label, cmd, _ in entries:
            got_pkgs = [cmd[i + 1] for i, arg in enumerate(cmd) if arg == "-p"]
            if got_pkgs != list(MUTATE_PACKAGES):
                failures += 1
                print(
                    f"  FAIL 包选择：{label} 的 -p 是 {got_pkgs}，"
                    f"应为 {list(MUTATE_PACKAGES)}"
                )
            else:
                print(f"  OK   包选择（{label}：{' '.join(got_pkgs)}）")

        for bad in ("2/2", "0/1", "1", "a/4", "-1/4"):
            try:
                parse_shard_spec(bad)
            except ValueError:
                pass
            else:
                failures += 1
                print(f"  FAIL 分片编号：{bad} 没有被拒绝")

    if failures:
        print(f"\n自测失败：{failures} 个场景没有按预期反应", file=sys.stderr)
        return 1
    print("自测通过：门禁的每个判定都能红，键不随行号漂移")
    return 0


# ── 入口 ──────────────────────────────────────────────────────


def mutants_cmd(
    out_dir: str, shard: tuple[int, int] | None = None, jobs: str | None = None
) -> list[str]:
    """构造一次 cargo-mutants 调用。

    两个入口（CI 的单片、本地整轮）都走这里：超时下限只在那一个常量上定义，
    两边各拼一份命令的时候，本地那个悄悄少了 `--minimum-test-timeout`（D103）。
    """
    cmd = ["cargo", "mutants"]
    for pkg in MUTATE_PACKAGES:
        cmd += ["-p", pkg]
    cmd += ["--output", out_dir]
    if shard is not None:
        cmd += ["--shard", f"{shard[0]}/{shard[1]}"]
    cmd += ["--minimum-test-timeout", str(MIN_TEST_TIMEOUT)]
    if jobs:
        cmd += ["--jobs", jobs]
    return cmd


def shard_cmd(k: int, n: int, jobs: str) -> list[str]:
    """CI 的单片命令。单独成函数是为了让自测能直接断言它拼出来的参数。"""
    return mutants_cmd(f"target/mutants-shard{k}", shard=(k, n), jobs=jobs)


def run_one_shard(root: Path, k: int, n: int, jobs: str) -> int:
    """只跑一片，不判定。判定留给合并那一步——分片各自「看起来还行」没有意义。"""
    shard_out = f"target/mutants-shard{k}"
    (root / shard_out).parent.mkdir(parents=True, exist_ok=True)
    cmd = shard_cmd(k, n, jobs)
    print(f"运行：{' '.join(cmd)}（分片 {k}/{n}）", flush=True)
    completed = subprocess.run(cmd, cwd=root)
    # 0 全杀死 / 2 有存活 / 3 有超时——三种都是「跑完了」，是否可接受交给合并判定。
    if completed.returncode not in (0, 2, 3):
        print(
            f"cargo-mutants 退出码 {completed.returncode}：这一片结果不可信",
            file=sys.stderr,
        )
        return 2
    result = root / shard_out / "mutants.out" / "outcomes.json"
    if not result.exists():
        print(f"分片 {k} 没有产出结果：{result}", file=sys.stderr)
        return 2
    print(f"分片 {k}/{n} 跑完：{result}")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(add_help=True)
    parser.add_argument("--root", default=".")
    parser.add_argument("--selftest", action="store_true")
    parser.add_argument("--report", action="store_true", help="复用上次结果，不重跑")
    parser.add_argument(
        "--static",
        action="store_true",
        help="只做取样范围与登记理由的静态校验，不读变异结果（秒级）",
    )
    parser.add_argument("--jobs", default="", help="并行数，默认交给 cargo-mutants")
    parser.add_argument(
        "--shards",
        type=int,
        default=1,
        help="把变异体切成 N 片依次跑再合并。本机有单进程时长上限时用 2~3",
    )
    parser.add_argument(
        "--shard-only",
        default="",
        metavar="K/N",
        help="只跑第 K 片（0 起始）且不判定。给 CI 用：多个 job 各领一片，跑完再合并判定",
    )
    parser.add_argument(
        "--merge-from",
        nargs="+",
        default=[],
        metavar="路径",
        help="把各分片的结果（outcomes.json 或它所在的目录）并起来再判定。缺一片直接失败",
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

    if args.static:
        print(
            f"静态校验通过：{len(scope)} 个模块在闸门内，"
            f"{len(EXCLUDED)} 个显式排除且理由都够长。"
        )
        return 0

    out = root / OUT_DIR
    outcomes = out / "mutants.out" / "outcomes.json"

    if args.shard_only:
        try:
            k, n = parse_shard_spec(args.shard_only)
        except ValueError as exc:
            print(exc, file=sys.stderr)
            return 2
        return run_one_shard(root, k, n, args.jobs)

    if args.merge_from:
        try:
            paths = [resolve_shard_path(Path(p)) for p in args.merge_from]
            merged = merge_shard_outcomes(paths)
        except (FileNotFoundError, ValueError) as exc:
            print(f"合并分片结果失败：{exc}", file=sys.stderr)
            return 2
        outcomes.parent.mkdir(parents=True, exist_ok=True)
        with outcomes.open("w", encoding="utf-8") as fh:
            json.dump({"outcomes": merged}, fh)
        print(f"合并 {len(paths)} 片，共 {len(merged)} 条结局 → {outcomes}")
    elif not args.report:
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
                shard: tuple[int, int] | None = None
            else:
                shard_out = f"target/mutants-shard{k}"
                shard = (k, shards)
            # 与 CI 的单片入口共用同一条命令构造：超时下限只在那一个常量上定义。
            cmd = mutants_cmd(shard_out, shard=shard, jobs=args.jobs)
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
    allowed, format_problems = parse_allowlist(root / ".cargo/mutants-survivors.txt")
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
            # CI 日志不一定人人能看：同步发 annotation，失败清单在 checks 页可见。
            esc = f.replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")
            print(f"::error title=mutants 判定::{esc}")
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
