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

# ── 自测：证明这条规则不是摆设 ───────────────────────────────────
# 与项目既有规矩一致：没验过会红的门禁等于没有门禁。
selftest() {
  local tmp rc=0 out code
  tmp="$(mktemp -d)"
  # shellcheck disable=SC2064
  trap "rm -rf '$tmp'" RETURN

  mkdir -p "$tmp/docs/audit"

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

echo "文档易变事实检查（权威版本 v$VERSION，来自 .release-please-version）"
scan "$ROOT" "$VERSION"
