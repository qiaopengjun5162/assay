#!/usr/bin/env bash
# `check --json` 的契约门禁。
#
# 契约只有一句话：**stdout 是一个 JSON 文档**，每个阶段一条事件，失败挂在
# 那一阶段的 `errors` 上。破了这条，编排方 `json.loads(stdout)` 会失败在
# 「这次体检到底过没过」这个最要紧的问题上——而它看起来只是「脚本报错」。
#
# 用法：
#   bash scripts/check-cli-json.sh            # 真跑（fixture，离线）
#   bash scripts/check-cli-json.sh --selftest # 造坏样本，断言它真的会红
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# 与 README 门禁同一个二进制：那条已经负责「没构建就构建」，这里跟着用。
BIN="${ASSAY_BIN:-$ROOT/target/release/assay}"
FIXTURE="$ROOT/fixtures/zj-open-camera.json"

die() {
  echo "  ✗ $*" >&2
  exit 1
}

# 校验一个文档：形状、每阶段 errors、与退出码一致。
# $1 文档路径  $2 实际退出码  $3 stderr 路径
verify_doc() {
  python3 - "$1" "$2" "$3" <<'PY'
import json
import sys

doc_path, code, err_path = sys.argv[1], int(sys.argv[2]), sys.argv[3]
raw = open(doc_path, encoding="utf-8").read()
if not raw.strip():
    print(f"  ✗ stdout 是空的（退出码 {code}）：文档没出来，调用方无从判断", file=sys.stderr)
    sys.exit(1)
try:
    doc = json.loads(raw)
except json.JSONDecodeError as e:
    head = raw.strip().splitlines()[0][:80]
    print(f"  ✗ stdout 不是单个 JSON 文档：{e}", file=sys.stderr)
    print(f"    第一行是：{head!r}", file=sys.stderr)
    print("    常见原因：core 的进度行又直接 println! 了（应走 ui::progress）", file=sys.stderr)
    sys.exit(1)

if not isinstance(doc.get("stages"), list) or not doc["stages"]:
    print(f"  ✗ 文档缺 stages 或为空：{doc}", file=sys.stderr)
    sys.exit(1)

for s in doc["stages"]:
    if not isinstance(s.get("stage"), str) or not s["stage"]:
        print(f"  ✗ 有事件没有 stage 名：{s}", file=sys.stderr)
        sys.exit(1)
    if not isinstance(s.get("errors"), list):
        print(f"  ✗ 阶段 {s['stage']} 没有 errors 数组：{s}", file=sys.stderr)
        sys.exit(1)

expect_ok = code == 0
if doc.get("ok") is not expect_ok:
    print(f"  ✗ ok={doc.get('ok')} 与退出码 {code} 不一致", file=sys.stderr)
    sys.exit(1)

# 失败时错误必须落在某个阶段上，不能只体现在退出码里
if not expect_ok:
    named = [s["stage"] for s in doc["stages"] if s["errors"]]
    if not named:
        print("  ✗ 失败了却没有任何阶段的 errors 有内容：调用方只能猜", file=sys.stderr)
        sys.exit(1)
    print(f"  ✓ 失败时错误落在 {', '.join(named)} 上")

err = open(err_path, encoding="utf-8").read().strip()
if err:
    print(f"  ✗ JSON 模式下 stderr 不该有东西（会把调用方的日志搞乱）：{err[:120]!r}", file=sys.stderr)
    sys.exit(1)

print(f"  ✓ 单文档可解析：{len(doc['stages'])} 个阶段 "
      f"({', '.join(s['stage'] for s in doc['stages'])})，ok={doc['ok']}")
PY
}

selftest() {
  echo "check --json 契约 · 自测"
  local tmp rc=0
  tmp="$(mktemp -d)"
  # shellcheck disable=SC2064
  trap "rm -rf '$tmp'" RETURN

  printf '{"ok":true,"stages":[{"stage":"audit","errors":[]}]}' >"$tmp/good.json"
  : >"$tmp/empty.err"
  if verify_doc "$tmp/good.json" 0 "$tmp/empty.err" >/dev/null 2>&1; then
    echo "  ✓ 正例：单文档 + 每阶段 errors，通过"
  else
    echo "  ✗ 正例被误杀" >&2
    rc=1
  fi

  # 反例一：进度行污染（真出现过：core 的 println! 直接打到 stdout）
  { echo "目录: total=1 pages=1 threads=4";
    printf '{"ok":true,"stages":[{"stage":"audit","errors":[]}]}'; } >"$tmp/polluted.json"
  if verify_doc "$tmp/polluted.json" 0 "$tmp/empty.err" >/dev/null 2>&1; then
    echo "  ✗ 污染的输出被判通过（这条门禁等于没有）" >&2
    rc=1
  else
    echo "  ✓ 反例：前面多一行人话就判红"
  fi

  # 反例二：某个阶段漏了 errors 数组
  printf '{"ok":true,"stages":[{"stage":"audit"}]}' >"$tmp/no-errors.json"
  if verify_doc "$tmp/no-errors.json" 0 "$tmp/empty.err" >/dev/null 2>&1; then
    echo "  ✗ 缺 errors 的阶段被判通过" >&2
    rc=1
  else
    echo "  ✓ 反例：阶段缺 errors 判红"
  fi

  # 反例三：失败了却没有一个阶段认领错误
  printf '{"ok":false,"stages":[{"stage":"audit","errors":[]}]}' >"$tmp/silent-fail.json"
  if verify_doc "$tmp/silent-fail.json" 1 "$tmp/empty.err" >/dev/null 2>&1; then
    echo "  ✗ 失败但无人认领也被判通过" >&2
    rc=1
  else
    echo "  ✓ 反例：失败没有落脚点判红"
  fi

  if [[ "$rc" -eq 0 ]]; then
    echo "自测通过：三类破法都会红，也不会误杀正常文档。"
  fi
  return "$rc"
}

if [[ "${1:-}" == "--selftest" ]]; then
  selftest
  exit $?
fi

[[ -f "$FIXTURE" ]] || die "缺 fixture：$FIXTURE"
if [[ ! -x "$BIN" ]]; then
  echo "未找到 $BIN，先构建：cargo build --release -p assay"
  if ! (cd "$ROOT" && cargo build --release -q -p assay); then
    echo "构建失败：这条门禁要有可跑的二进制才有意义。拿到的是环境问题，不是「验过了」。" >&2
    exit 2
  fi
fi

work="$(mktemp -d)"
# shellcheck disable=SC2064
trap "rm -rf '$work'" RETURN

echo "check --json 契约"

# ① 正常路径：一条命令跑完 audit → aggregate → checks → provenance → evidence → verify
"$BIN" --source "$FIXTURE" --out "$work/ok" check --json \
  >"$work/ok.json" 2>"$work/ok.err"
code=$?
verify_doc "$work/ok.json" "$code" "$work/ok.err" || exit 1
[[ "$code" -eq 0 ]] || die "正常路径退出码 $code，期望 0"

# ② 失败路径：规则集不存在，错误必须落在 precheck 上，stdout 仍是完整文档
"$BIN" --source "$FIXTURE" --out "$work/bad" check --json --ruleset nope \
  >"$work/bad.json" 2>"$work/bad.err"
code=$?
verify_doc "$work/bad.json" "$code" "$work/bad.err" || exit 1
[[ "$code" -eq 1 ]] || die "失败路径退出码 $code，期望 1"

echo "契约成立：stdout 一个文档、每阶段一条事件、失败有落脚点。"
