#!/usr/bin/env bash
# 文档易变事实门禁：文档里「当前版本」这类断言必须等于真正的当前版本。
#
# 为什么需要它：同一类失真已经复发过三次，每次都是靠人偶然发现。
#   ① README 首页把票务案例写成「标着每年更新、两年没动」（真实是停更码 + 35 天）
#   ② docs/RELEASE_CHECKLIST.md 写「当前已发布 v0.2.7」，而 latest 早已是 v0.2.11
#   ③ docs/PLAN.md / docs/HANDOFF.md 仍写「latest=v0.2.7」，此时 latest 是 v0.2.12
# 教训写进文档挡不住第三次，因为散文不是门禁。这条规则把「当前版本」钉到
# `.release-please-version`（发版时由 release-please 同步刷新），写错就红。
#
# 只查「会过时」的断言，不查历史记录：
#   - 排除 CHANGELOG.md（发版历史，本来就该满是旧版本号）
#   - 排除 docs/audit/（带日期的审计快照，是当时的真相，改它才是造假）
#
# 用法：
#   ./scripts/check-doc-facts.sh            # 查本仓库
#   ./scripts/check-doc-facts.sh --selftest # 证明这条规则真的会红
#   ./scripts/check-doc-facts.sh --record   # 出包后把包的事实记进 docs/ARTIFACT_FACTS.json
#
# 退出码：0 = 一致 / 1 = 有失真 / 2 = 环境问题（取不到权威值）
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

# scan <root> <version>：返回 0 表示干净，1 表示发现失真。
# （python 崩溃之类的环境问题会以非 0/非 1 冒出，由调用方按「异常」处理。）
scan() {
  python3 - "$1" "$2" <<'PY'
import os
import re
import sys

root, version = sys.argv[1], sys.argv[2]

# 只查「对外承诺」的文档；内部历史记录不查。
TOP_FILES = ("README.md", "AGENTS.md", "CLAUDE.md", "ROADMAP.md")
# 这些目录整体排除：带日期的历史快照，写旧版本号是正确行为。
EXCLUDE = ("docs/audit",)
# 出现这些词，说明这一行在断言「现在是什么版本」。
ANCHORS = ("latest", "当前已发布", "当前版本", "当前发布", "核实为")

# 锚点与版本号之间只允许少量连接符（`=`、空格、反引号、是/为 之类）。
# 这个上限是刻意的：同一行里「首个正式 release 是 v0.2.1」这种永久成立的历史事实，
# 离锚点很远，不能被抓进来——宁可少抓，也不要制造误报让人开始忽略门禁。
GAP = r"[^\d\n]{0,14}?"
PATTERNS = [
    re.compile(re.escape(a) + GAP + r"v?(\d+\.\d+\.\d+)(?!\d)", re.IGNORECASE) for a in ANCHORS
]


def walk_docs():
    docs = os.path.join(root, "docs")
    for dirpath, dirnames, filenames in os.walk(docs):
        dirnames.sort()
        rel = os.path.relpath(dirpath, root).replace(os.sep, "/")
        if any(rel == d or rel.startswith(d + "/") for d in EXCLUDE):
            dirnames[:] = []
            continue
        for name in sorted(filenames):
            if name.endswith(".md") and name != "CHANGELOG.md":
                yield f"{rel}/{name}", os.path.join(dirpath, name)


def targets():
    for name in TOP_FILES:
        path = os.path.join(root, name)
        if os.path.isfile(path):
            yield name, path
    yield from walk_docs()


violations = []
checked = 0

for rel, path in targets():
    checked += 1
    try:
        with open(path, encoding="utf-8", errors="replace") as fh:
            lines = fh.readlines()
    except OSError as exc:
        print(f"  读不了 {rel}: {exc}", file=sys.stderr)
        continue
    for lineno, line in enumerate(lines, 1):
        seen = set()
        for pat in PATTERNS:
            m = pat.search(line)
            if not m:
                continue
            found = m.group(1)
            if found == version or found in seen:
                continue
            seen.add(found)
            violations.append((rel, lineno, found, line.strip()))

if violations:
    for rel, lineno, found, text in violations:
        print(f"  ✗ {rel}:{lineno}  写着 v{found}，实际是 v{version}")
        print(f"      {text[:120]}")
    print(f"\n  {len(violations)} 处失真 / 共查 {checked} 个文件。")
    print("  改法：不要写死具体版本号，改成指向权威来源，例如")
    print("        「当前 latest 见 `gh release view --json tagName`」或「见 .release-please-version」。")
    sys.exit(1)

print(f"  ✓ 共查 {checked} 个文件：所有「当前版本」断言都等于 v{version}。")
sys.exit(0)
PY
}

# ── 第二类事实：快照日期 ─────────────────────────────────────────
# 为什么需要它：D26 把「体检日」与「证据复核日」拆成两个名字，正是因为一个日期
# 曾被写死，页面与证据互相拆台。D26 之后问题换了个样子回来——`just export` 不传
# `--snapshot-date` 时会回落到证据众数，把「复核日」当成「体检日」写进页头，于是
# README 说 11-14、页面说 11-18。这不是数据错，是同一件事有了两个答案。
#
# 权威来源只有一个：`web/data.json`。体检日取 `generatedAt`，证据复核日取
# `datasets[].evidence.fetchedAt` 的众数（与 `export::snapshot_date_of_evidence` 同口径）。
#
# 锚点刻意收得很紧：只认「榜单对应 / 证据与证明对应 / 体检快照 / 冻结快照 / 体检于」，
# 且必须与日期同行。宁可少抓，也不制造误报——一条会被忽略的门禁等于没有。
scan_dates() {
  python3 - "$1" <<'PY'
import collections
import json
import os
import re
import sys

root = sys.argv[1]
data_path = os.path.join(root, "web", "data.json")
if not os.path.isfile(data_path):
    print("  找不到 web/data.json，无法确定体检日期", file=sys.stderr)
    sys.exit(2)

try:
    with open(data_path, encoding="utf-8") as fh:
        data = json.load(fh)
except (OSError, ValueError) as exc:
    print(f"  读不了 web/data.json：{exc}", file=sys.stderr)
    sys.exit(2)

audit_date = str(data.get("generatedAt") or "").strip()
if not audit_date:
    print("  web/data.json 缺 generatedAt，无法确定体检日期", file=sys.stderr)
    sys.exit(2)

counts = collections.Counter()
for row in data.get("datasets") or []:
    fetched = str((row.get("evidence") or {}).get("fetchedAt") or "")[:10]
    if re.fullmatch(r"\d{4}-\d{2}-\d{2}", fetched):
        counts[fetched] += 1
evidence_date = counts.most_common(1)[0][0] if counts else ""

# 锚点 → 它该对应的权威日期。同一个概念只能有一个答案。
ANCHORS = {
    "榜单对应": audit_date,
    "体检快照": audit_date,
    "冻结快照": audit_date,
    "体检于": audit_date,
    "证据与证明对应": evidence_date,
}
# 历史引用：讲过去某一轮的话，日期本来就该是旧的。
SKIP_WORDS = ("补跑", "旧快照", "历史", "当时")

GAP = r"[^\d\n]{0,12}?"
PATTERNS = [
    (anchor, want, re.compile(re.escape(anchor) + GAP + r"(\d{4}-\d{2}-\d{2})"))
    for anchor, want in ANCHORS.items()
    if want
]

TOP_FILES = ("README.md", "AGENTS.md", "CLAUDE.md", "ROADMAP.md", "PROGRESS.md")
EXCLUDE = ("docs/audit",)


def targets():
    for name in TOP_FILES:
        path = os.path.join(root, name)
        if os.path.isfile(path):
            yield name, path
    docs = os.path.join(root, "docs")
    for dirpath, dirnames, filenames in os.walk(docs):
        dirnames.sort()
        rel = os.path.relpath(dirpath, root).replace(os.sep, "/")
        if any(rel == d or rel.startswith(d + "/") for d in EXCLUDE):
            dirnames[:] = []
            continue
        for name in sorted(filenames):
            if name.endswith(".md") and name != "CHANGELOG.md":
                yield f"{rel}/{name}", os.path.join(dirpath, name)


violations = []
checked = 0

for rel, path in targets():
    checked += 1
    try:
        with open(path, encoding="utf-8", errors="replace") as fh:
            lines = fh.readlines()
    except OSError as exc:
        print(f"  读不了 {rel}: {exc}", file=sys.stderr)
        continue
    for lineno, line in enumerate(lines, 1):
        if any(w in line for w in SKIP_WORDS):
            continue
        for anchor, want, pat in PATTERNS:
            m = pat.search(line)
            if not m:
                continue
            found = m.group(1)
            if found == want:
                continue
            violations.append((rel, lineno, anchor, found, want, line.strip()))

if violations:
    for rel, lineno, anchor, found, want, text in violations:
        print(f"  ✗ {rel}:{lineno}  「{anchor}」写着 {found}，实际是 {want}")
        print(f"      {text[:120]}")
    print(f"\n  {len(violations)} 处日期失真 / 共查 {checked} 个文件。")
    print("  改法：日期不要手抄。体检日见 `web/data.json` 的 `generatedAt`，")
    print("        证据复核日见证据文件的 `fetchedAt`；两者是两批动作，别互相顶替（D26）。")
    sys.exit(1)

print(f"  ✓ 共查 {checked} 个文件：快照日期断言与产物一致（体检 {audit_date} / 证据复核 {evidence_date or '未知'}）。")
sys.exit(0)
PY
}

# ── 第三类事实：产物计数 ─────────────────────────────────────────
# 为什么需要它：`30 个数据集 / 671 条定理`、`73 个文件 / 30 条证据` 这些数字是
# 手抄进文档的。产物一变（换了批次、改了 top、加了字段），文档就开始撒谎，
# 而它撒的谎恰好落在「我们有多少条证明」这种最容易被追问的地方。
#
# 权威来源是 `dist/` 里的审计包，但 `dist/` 是构建产物、被 gitignore，CI 里没有。
# 所以这条事实本来就是两段链路，各在能验的地方验：
#   ① 文档 ↔ docs/ARTIFACT_FACTS.json   记录随仓库走，CI 与本机都验
#   ② 记录 ↔ dist/<包>（连 sha256）      只有出过包的机器上才有第二段可验
# 两段都成立才算真成立。只验①就宣布「计数对得上」，和「门禁在零集合上通过」
# 是同一种假绿；本机没包时输出的最后一行会写明「未对账②」，不假装两段都验了。
#
# `--record` 走同一段计数代码写记录：口径只有一份，检查器与记录器不会各自漂移
# （两份各自维护的计数逻辑，迟早会一个数目录条目、一个数文件）。
#
# 锚点收得很紧：只认两种形状，且必须连着单位。
# 宁可少抓几条，也不制造误报——会被忽略的门禁等于没有。
scan_counts() {
  python3 - "$1" "${2:-check}" <<'PY'
import datetime
import hashlib
import json
import os
import re
import sys
import tarfile

root, mode = sys.argv[1], sys.argv[2]
dist = os.path.join(root, "dist")
FACTS = os.path.join(root, "docs", "ARTIFACT_FACTS.json")
REQUIRED = (
    "pack",
    "sha256",
    "files",
    "evidence",
    "datasets",
    "theorems",
    "catalogTotal",
    "schemaMismatch",
    "allEmptyColumnDatasets",
    "stoppedUpdate",
    "emptyRateOver30",
)
# 能从包里重新数出来的字段。`pack` 是「跟哪一份对账」，不是被对账的值，别混进来 。
MEASURED = (
    "sha256",
    "files",
    "evidence",
    "datasets",
    "theorems",
    "catalogTotal",
    "schemaMismatch",
    "allEmptyColumnDatasets",
    "stoppedUpdate",
    "emptyRateOver30",
)


def die(msg):
    print(f"  {msg}", file=sys.stderr)
    sys.exit(2)


def packs():
    if not os.path.isdir(dist):
        return []
    return sorted(n for n in os.listdir(dist) if n.endswith(".tar.gz"))


def numbers(path, pkg):
    """数一个包里到底有多少东西。口径就是这里，别处不要再数第二遍。"""
    try:
        tf = tarfile.open(path)
    except (OSError, tarfile.TarError) as exc:
        die(f"打不开 {pkg}：{exc}")
    with tf:
        members = tf.getmembers()

        def read(name):
            hit = next((m for m in members if m.isfile() and m.name.endswith("/" + name)), None)
            if hit is None:
                return None
            fh = tf.extractfile(hit)
            return None if fh is None else fh.read()

        def as_json(name):
            raw = read(name)
            if raw is None:
                die(f"{pkg} 里没有 {name}，无法对账")
            try:
                return json.loads(raw.decode("utf-8"))
            except (UnicodeDecodeError, ValueError) as exc:
                die(f"{pkg} 里的 {name} 不是合法 JSON：{exc}")

        manifest = as_json("MANIFEST.json")
        proofs = as_json("proofs.json")
        run = as_json("run.json")
        summary = as_json("summary.json")
        lean = read("TopProofs.lean")
        if lean is None:
            die(f"{pkg} 里没有 TopProofs.lean，无法数定理")

        def scalar(obj, key, where):
            """包里的标量。缺了就是包不对，不能默认 0——0 是个合法的结论。"""
            if key not in obj:
                die(f"{pkg} 的 {where} 里没有 {key}，无法对账")
            return int(obj[key])

        return {
            "files": sum(1 for m in members if m.isfile()),
            "evidence": len(manifest.get("entries") or []),
            "datasets": len(proofs) if isinstance(proofs, list) else 0,
            "theorems": sum(
                1
                for line in lean.decode("utf-8", "replace").splitlines()
                if line.strip().startswith("theorem")
            ),
            # 下面五个是赛事批次的结论数：只存在包里，文档却天天引用。
            "catalogTotal": scalar(run, "catalogTotal", "run.json"),
            "schemaMismatch": scalar(summary, "schemaMismatch", "summary.json"),
            "allEmptyColumnDatasets": scalar(summary, "allEmptyColumnDatasets", "summary.json"),
            "stoppedUpdate": scalar(summary, "stoppedUpdate", "summary.json"),
            "emptyRateOver30": scalar(summary, "emptyRateOver30", "summary.json"),
        }


def digest(path):
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


if mode == "record":
    ps = packs()
    if not ps:
        die("dist/ 里没有审计包：先出包（assay pack），再来记录")
    pkg = ps[-1]
    path = os.path.join(dist, pkg)
    rec = {"pack": pkg, "sha256": digest(path)}
    rec.update(numbers(path, pkg))
    rec["recordedAt"] = datetime.date.today().isoformat()
    rec["note"] = (
        "文档里「N 个文件 / M 条证据」「N 个数据集 / M 条定理」这类数字以本文件为准。"
        "本文件由 `just record-facts` 从 dist/ 里最新的审计包生成，不要手改——"
        "手改等于把「文档有没有撒谎」换成「记录有没有撒谎」，而后者没人再查。"
    )
    os.makedirs(os.path.dirname(FACTS), exist_ok=True)
    with open(FACTS, "w", encoding="utf-8") as fh:
        json.dump(rec, fh, ensure_ascii=False, indent=2, sort_keys=True)
        fh.write("\n")
    print(
        f"  ✓ 已记录 {pkg}：{rec['files']} 文件 / {rec['evidence']} 证据 / "
        f"{rec['datasets']} 数据集 / {rec['theorems']} 定理（sha256 {rec['sha256'][:12]}…）"
    )
    print(f"    写入 {os.path.relpath(FACTS, root)}")
    sys.exit(0)


if not os.path.isfile(FACTS):
    die(
        "缺少 docs/ARTIFACT_FACTS.json，无法确定「N 个文件 / M 条证据」的权威值"
        "（生成：just record-facts）"
    )
try:
    with open(FACTS, encoding="utf-8") as fh:
        facts = json.load(fh)
except (OSError, ValueError) as exc:
    die(f"读不了 docs/ARTIFACT_FACTS.json：{exc}")
missing = [k for k in REQUIRED if facts.get(k) in (None, "")]
if missing:
    die(f"docs/ARTIFACT_FACTS.json 缺 {', '.join(missing)}")

pkg = facts["pack"]
path = os.path.join(dist, pkg)
cross_checked = False
if os.path.isfile(path):
    real = numbers(path, pkg)
    real["sha256"] = digest(path)
    diffs = [(k, facts[k], real[k]) for k in MEASURED if facts[k] != real[k]]
    if diffs:
        print(f"  ✗ {pkg} 与 docs/ARTIFACT_FACTS.json 不是一回事：", file=sys.stderr)
        for k, got, want in diffs:
            print(f"      记录写 {k}={got}，包里实际是 {want}", file=sys.stderr)
        print(
            "      改法：包换了就重记（just record-facts）；包没换就查那份记录是谁手改的。",
            file=sys.stderr,
        )
        sys.exit(1)
    want = real
    cross_checked = True
else:
    others = [p for p in packs() if p != pkg]
    if others:
        die(
            f"dist/ 里有 {', '.join(others)}，但记录写的是 {pkg}，"
            "无法确定文档该对哪一份（重记：just record-facts）"
        )
    want = facts
    print(
        f"  · 本机没有 dist/{pkg}：这一项只对账「文档 ↔ docs/ARTIFACT_FACTS.json」，"
        "未对账「记录 ↔ 真包」（CI 里就是这样）。"
    )
    print("    「记录 ↔ 真包」这一段只能在出过包的机器上验：跑 `just record-facts` 时会当场对账。")

files_total, evidence = want["files"], want["evidence"]
datasets, theorems = want["datasets"], want["theorems"]


# 只认「数字 + 完整单位」连在一起的形状。
PATTERNS = [
    (
        re.compile(r"(\d[\d,]*)\s*个文件\s*/\s*(\d[\d,]*)\s*条证据"),
        (files_total, evidence),
        ("个文件", "条证据"),
    ),
    (
        re.compile(r"(\d[\d,]*)\s*个数据集\s*/\s*(\d[\d,]*)\s*条定理"),
        (datasets, theorems),
        ("个数据集", "条定理"),
    ),
]

TOP_FILES = ("README.md", "AGENTS.md", "CLAUDE.md", "ROADMAP.md", "PROGRESS.md")
EXCLUDE = ("docs/audit",)


def targets():
    for name in TOP_FILES:
        p = os.path.join(root, name)
        if os.path.isfile(p):
            yield name, p
    docs = os.path.join(root, "docs")
    for dirpath, dirnames, filenames in os.walk(docs):
        dirnames.sort()
        rel = os.path.relpath(dirpath, root).replace(os.sep, "/")
        if any(rel == d or rel.startswith(d + "/") for d in EXCLUDE):
            dirnames[:] = []
            continue
        for name in sorted(filenames):
            if name.endswith(".md") and name != "CHANGELOG.md":
                yield f"{rel}/{name}", os.path.join(dirpath, name)


violations = []
checked = 0
for rel, doc in targets():
    checked += 1
    try:
        with open(doc, encoding="utf-8", errors="replace") as fh:
            lines = fh.readlines()
    except OSError as exc:
        print(f"  读不了 {rel}: {exc}", file=sys.stderr)
        continue
    for lineno, line in enumerate(lines, 1):
        for pat, want, units in PATTERNS:
            for m in pat.finditer(line):
                got = tuple(int(g.replace(",", "")) for g in m.groups())
                if got == want:
                    continue
                violations.append((rel, lineno, units, got, want, line.strip()))

if violations:
    def phrase(nums, units):
        return f"{nums[0]} {units[0]} / {nums[1]} {units[1]}"

    for rel, lineno, units, got, want, text in violations:
        print(f"  ✗ {rel}:{lineno}  写着「{phrase(got, units)}」，")
        print(f"      而 {pkg} 里实际是 {phrase(want, units)}")
        print(f"      {text[:110]}")
    print(f"\n  {len(violations)} 处计数失真 / 共查 {checked} 个文件。")
    print("  改法：数字不要手抄，改成「见 <产物>:<文件>」，或直接引用命令输出。")
    sys.exit(1)

source_desc = (
    f"{pkg}（并与 docs/ARTIFACT_FACTS.json 对过账）"
    if cross_checked
    else "docs/ARTIFACT_FACTS.json（⚠ 未与真包对账：本机没有 dist/ 里那一份）"
)
print(
    f"  ✓ 共查 {checked} 个文件：计数断言与 {source_desc} 一致"
    f"（{files_total} 文件 / {evidence} 证据 / {datasets} 数据集 / {theorems} 定理）。"
)
sys.exit(0)
PY
}


# ── 自测：证明这条规则不是摆设 ───────────────────────────────────
# 与项目既有规矩一致：没验过会红的门禁等于没有门禁。
selftest() {
  local tmp rc=0 out code
  tmp="$(mktemp -d)"
  # shellcheck disable=SC2064
  trap "rm -rf '$tmp'" RETURN

  mkdir -p "$tmp/docs/audit" "$tmp/web"
  cat >"$tmp/web/data.json" <<'JSON'
{"generatedAt":"2026-11-14","datasets":[{"evidence":{"fetchedAt":"2026-11-18T14:33:46+08:00"}}]}
JSON

  # 期望「干净」的用例：退出码必须是 0。若是脚本崩了（非 0），也算失败——
  # 否则「规则坏了」会被误读成「规则生效了」，这类假绿最危险。
  expect_clean() { # 名字 期望不出现在输出里的版本
    out="$(scan "$tmp" "9.9.9" 2>&1)"
    code=$?
    if [[ "$code" -eq 0 ]]; then
      echo "  ✓ $1"
    else
      echo "  ✗ $1（退出码 $code，期望 0）" >&2
      printf '%s\n' "$out" | head -4 | sed 's/^/      /' >&2
      rc=1
    fi
  }

  # ① 干净：断言等于当前版本 → 必须过
  printf '当前 latest=v9.9.9 已上线。\n' >"$tmp/README.md"
  expect_clean "正例：写对了不报"

  # ② 失真：断言是旧版本 → 必须红，且报出的必须是那个旧版本（不是别的错）
  printf '当前已发布 `v0.0.1`（10 资产）。\n' >"$tmp/README.md"
  out="$(scan "$tmp" "9.9.9" 2>&1)"
  code=$?
  if [[ "$code" -eq 1 ]] && [[ "$out" == *"v0.0.1"* ]]; then
    echo "  ✓ 反例：写旧版本会红，并指出具体是 v0.0.1"
  else
    echo "  ✗ 反例没被正确拦住（退出码 $code，期望 1 且报出 v0.0.1）——这条门禁形同虚设" >&2
    printf '%s\n' "$out" | head -4 | sed 's/^/      /' >&2
    rc=1
  fi

  # ③ 历史引用：同一行有锚点词，但版本号是「首个正式 release」这类永久事实 → 不该拦
  printf '两者应一致；latest 应有 10 资产。`v0.0.1` 是首个正式 release。\n' >"$tmp/README.md"
  expect_clean "历史引用：同行的旧版本号不误报"

  # ④ 历史快照：docs/audit 里的旧版本号 → 整体排除，不误报也不该改
  printf '当前 latest=v9.9.9。\n' >"$tmp/README.md"
  printf '复核对象：latest release `v0.0.1`。\n' >"$tmp/docs/audit/snap.md"
  expect_clean "历史快照：docs/audit 的旧版本号不误报"

  # ── 快照日期（第二类事实）──
  expect_dates() { # 名字 期望退出码
    out="$(scan_dates "$tmp" 2>&1)"
    code=$?
    if [[ "$code" -eq "$2" ]]; then
      echo "  ✓ $1"
    else
      echo "  ✗ $1（退出码 $code，期望 $2）" >&2
      printf '%s\n' "$out" | head -4 | sed 's/^/      /' >&2
      rc=1
    fi
  }

  # ⑤ 两个日期各就各位 → 必须过
  printf '榜单对应 2026-11-14 的全量体检；证据与证明对应 2026-11-18 的复核。\n' >"$tmp/README.md"
  expect_dates "正例：体检日与复核日各写对，不报" 0

  # ⑥ 把复核日当成体检日 → 必须红，并报出那个错日期。
  #    这正是 D26 修好又被 export 默认值带回来的事故形状。
  printf '榜单对应 2026-11-18 的全量体检。\n' >"$tmp/README.md"
  out="$(scan_dates "$tmp" 2>&1)"
  code=$?
  if [[ "$code" -eq 1 ]] && [[ "$out" == *"2026-11-18"* ]]; then
    echo "  ✓ 反例：拿复核日顶替体检日会红，并指出 2026-11-18"
  else
    echo "  ✗ 反例没被拦住（退出码 $code，期望 1 且报出 2026-11-18）" >&2
    printf '%s\n' "$out" | head -4 | sed 's/^/      /' >&2
    rc=1
  fi

  # ⑦ 讲历史那一轮的话 → 不该红（否则每次写复盘都会被拦）
  printf '榜单对应 2026-11-18，这是补跑旧快照那一轮。\n' >"$tmp/README.md"
  expect_dates "历史引用：带「补跑/旧快照」的旧日期不误报" 0

  # ⑧ 拿不到权威日期 → 退出码 2（环境问题，不是「通过」）
  rm -f "$tmp/web/data.json"
  expect_dates "缺 data.json：报环境问题（码 2），不假装通过" 2

  # ── 产物计数（第三类事实）──
  # 造一个只有 5 个成员的小包：2 条证据 / 2 个数据集 / 3 条定理。
  mkdir -p "$tmp/dist" "$tmp/pkg/fake-audit-2026-01-01"
  cat >"$tmp/pkg/fake-audit-2026-01-01/MANIFEST.json" <<'JSON'
{"capturedAt":"2026-01-01","entries":[{"id":"a"},{"id":"b"}]}
JSON
  printf '[{"id":"a"},{"id":"b"}]\n' >"$tmp/pkg/fake-audit-2026-01-01/proofs.json"
  printf 'theorem a : True := by trivial\ntheorem b : True := by trivial\ntheorem c : True := by trivial\n' \
    >"$tmp/pkg/fake-audit-2026-01-01/TopProofs.lean"
  printf 'x\n' >"$tmp/pkg/fake-audit-2026-01-01/VERIFY.md"
  printf '{"catalogTotal":3}\n' >"$tmp/pkg/fake-audit-2026-01-01/run.json"
  printf '{"audited":2,"schemaMismatch":1,"allEmptyColumnDatasets":1,"stoppedUpdate":0,"emptyRateOver30":0}\n' \
    >"$tmp/pkg/fake-audit-2026-01-01/summary.json"
  # COPYFILE_DISABLE=1：macOS 的 tar 会塞 `._*` 影子条目，文件数会翻倍，
  # 自测就会假红。我们自己的 pack 是 Rust 写的，不会带这些，所以这里也不带。
  ( cd "$tmp/pkg" && COPYFILE_DISABLE=1 tar czf "$tmp/dist/fake-audit-2026-01-01.tar.gz" \
    fake-audit-2026-01-01 )

  # 记录必须由包生成：--record 就是「记录 ↔ 真包」那一段对账的入口。
  out="$(scan_counts "$tmp" record 2>&1)"
  code=$?
  if [[ "$code" -eq 0 ]] && [[ -f "$tmp/docs/ARTIFACT_FACTS.json" ]]; then
    echo "  ✓ --record 从包生成记录（6 文件 / 2 证据 / 2 数据集 / 3 定理）"
  else
    echo "  ✗ --record 没能生成记录（退出码 $code）" >&2
    printf '%s\n' "$out" | head -4 | sed 's/^/      /' >&2
    rc=1
  fi

  expect_counts() { # 名字 期望退出码
    out="$(scan_counts "$tmp" 2>&1)"
    code=$?
    if [[ "$code" -eq "$2" ]]; then
      echo "  ✓ $1"
    else
      echo "  ✗ $1（退出码 $code，期望 $2）" >&2
      printf '%s\n' "$out" | head -4 | sed 's/^/      /' >&2
      rc=1
    fi
  }

  # ⑨ 写对了 → 过（包在，两段都验）
  printf '交付包 6 个文件 / 2 条证据；2 个数据集 / 3 条定理。\n' >"$tmp/README.md"
  expect_counts "正例：计数与审计包一致，不报" 0

  # ⑩ 手抄错了 → 红，并指出实际值
  printf '交付包 9 个文件 / 2 条证据。\n' >"$tmp/README.md"
  out="$(scan_counts "$tmp" 2>&1)"
  code=$?
  if [[ "$code" -eq 1 ]] && [[ "$out" == *"9"* ]] && [[ "$out" == *"6"* ]]; then
    echo "  ✓ 反例：手抄的计数会红，并同时给出文档值与实际值"
  else
    echo "  ✗ 反例没被拦住（退出码 $code，期望 1 且报出 9 与实际 6）" >&2
    printf '%s\n' "$out" | head -4 | sed 's/^/      /' >&2
    rc=1
  fi

  # ⑪ 没有包、记录在（CI 的真实处境）→ 过，但输出必须写明「记录 ↔ 真包」没验。
  #    这一条同时挡住两种退化：把缺包当「通过」不说，或者把缺包当「环境问题」整条红。
  printf '交付包 6 个文件 / 2 条证据；2 个数据集 / 3 条定理。\n' >"$tmp/README.md"
  mv "$tmp/dist" "$tmp/dist.off"
  out="$(scan_counts "$tmp" 2>&1)"
  code=$?
  if [[ "$code" -eq 0 ]] && [[ "$out" == *"未对账"* ]]; then
    echo "  ✓ 缺 dist：按记录对账，并明说「记录 ↔ 真包」这一段没验"
  else
    echo "  ✗ 缺 dist 时行为不对（退出码 $code，期望 0 且输出含「未对账」）" >&2
    printf '%s\n' "$out" | head -4 | sed 's/^/      /' >&2
    rc=1
  fi

  # ⑫ 缺包不是免死金牌：文档与记录不符，照样红
  printf '交付包 7 个文件 / 2 条证据。\n' >"$tmp/README.md"
  expect_counts "缺 dist 但文档与记录不符：照样红" 1
  mv "$tmp/dist.off" "$tmp/dist"

  # ⑬ 记录被手改（和包对不上）→ 必须红，且指出是哪个字段。
  #    挡的是「把记录改成跟手抄数字一致」那种自欺：那只是把谎言搬了个地方。
  printf '交付包 6 个文件 / 2 条证据。\n' >"$tmp/README.md"
  python3 - "$tmp/docs/ARTIFACT_FACTS.json" <<'PY'
import json
import sys

path = sys.argv[1]
with open(path, encoding="utf-8") as fh:
    facts = json.load(fh)
facts["files"] = 99
with open(path, "w", encoding="utf-8") as fh:
    json.dump(facts, fh)
PY
  out="$(scan_counts "$tmp" 2>&1)"
  code=$?
  if [[ "$code" -eq 1 ]] && [[ "$out" == *"files"* ]] && [[ "$out" == *"99"* ]]; then
    echo "  ✓ 反例：记录与包不符会红，并指出 files 记的是 99"
  else
    echo "  ✗ 手改的记录没被拦住（退出码 $code，期望 1 且报出 files=99）" >&2
    printf '%s\n' "$out" | head -4 | sed 's/^/      /' >&2
    rc=1
  fi

  # ⑭ 连记录都没有 → 环境问题（码 2），不许当成「文档写对了」
  rm -f "$tmp/docs/ARTIFACT_FACTS.json"
  expect_counts "缺记录：报环境问题（码 2），不假装通过" 2

  return "$rc"
}

if [[ "${1:-}" == "--selftest" ]]; then
  echo "文档事实门禁 · 自测"
  if selftest; then
    echo "自测通过：规则会红、也不会误伤历史快照。"
    exit 0
  fi
  echo "自测失败：这条门禁不可信。" >&2
  exit 1
fi

# 出包之后跑这个：把「那个包里到底有多少东西」写进 docs/ARTIFACT_FACTS.json。
# 用法与检查共用同一段计数代码，所以记录的口径不可能和检查的口径不一样。
if [[ "${1:-}" == "--record" ]]; then
  echo "记录产物事实（docs/ARTIFACT_FACTS.json）"
  scan_counts "$ROOT" record
  exit $?
fi

VERSION_FILE="$ROOT/.release-please-version"
if [[ ! -f "$VERSION_FILE" ]]; then
  echo "缺少 $VERSION_FILE，无法确定权威版本" >&2
  exit 2
fi
VERSION="$(tr -d '[:space:]' <"$VERSION_FILE")"
if [[ -z "$VERSION" ]]; then
  echo "$VERSION_FILE 是空的，无法确定权威版本" >&2
  exit 2
fi

echo "文档易变事实检查"
echo "  · 权威版本 v$VERSION（来自 .release-please-version）"
rc=0
scan "$ROOT" "$VERSION" || rc=$?
echo "  · 快照日期（来自 web/data.json）"
scan_dates "$ROOT" || rc=$?
echo "  · 产物计数（来自 docs/ARTIFACT_FACTS.json，本机有包时连包一起对账）"
scan_counts "$ROOT" || rc=$?
exit "$rc"
