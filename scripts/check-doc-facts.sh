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
#
# 退出码：0 = 一致 / 1 = 有失真 / 2 = 环境问题（取不到权威版本）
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
exit "$rc"
