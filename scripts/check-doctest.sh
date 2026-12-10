#!/usr/bin/env bash
# doctest 门禁：文档里的示例代码必须真的能编、能跑。
#
# 为什么单独一条：`cargo test` 不跑 doc 示例，`cargo test --doc` 又太安静——
# 现在它跑 0 条也报 `ok`。一条在**空集合**上「通过」的门禁比没有更坏：
# 它让人以为示例被验过了。所以这里多做一件事——**数示例条数并设下限**。
#
# 用法：
#   bash scripts/check-doctest.sh            # 真跑（要编译，约 2 秒）
#   bash scripts/check-doctest.sh --selftest # 只验解析与下限逻辑，不编译
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

#: 示例条数下限。加示例不必改这里；但如果哪天示例被删到 0，
#: 门禁必须红——「0 条通过」正是本项目反复防的那类假绿。
FLOOR="${DOCTEST_FLOOR:-6}"

die() {
  echo "  ✗ $*" >&2
  exit 1
}

# 从 cargo 输出里数出「通过了几条示例」。
# 多包时每个包各印一行 `test result:`，所以是**求和**，不是取最后一行——判定链拆进
# assay-judge 之后文档示例跟着模块搬了家（core 2 条、judge 6 条），取最后一行会随包
# 顺序在 2 与 6 之间跳，下限判定就成了掷骰子。
# 没有任何 result 行时输出空串（而不是 0）：「解析不到」与「跑到 0 条」是两件事。
# $1 输出文件
count_passed() {
  local lines
  lines="$(sed -n 's/^test result: ok\. \([0-9][0-9]*\) passed.*/\1/p' "$1")"
  [[ -n "$lines" ]] || return 0
  printf '%s\n' "$lines" | awk '{ n += $1 } END { printf "%d\n", n + 0 }'
}

# 判定一份 cargo 输出 + 退出码。抽成函数是为了 selftest 能喂假输出。
# $1 输出文件  $2 退出码
judge() {
  local out="$1" rc="$2" n
  if [[ "$rc" -ne 0 ]]; then
    fail_lines="$(grep -E '^(error|failures:)' -A2 "$out" | head -6 | sed 's/^/    /')"
    echo "  ✗ 示例跑不过（cargo 退出码 $rc）：" >&2
    [[ -n "$fail_lines" ]] && printf '%s\n' "$fail_lines" >&2
    return 1
  fi
  n="$(count_passed "$out")"
  if [[ -z "$n" ]]; then
    echo "  ✗ 输出里没有 'test result: ok. N passed'：解析不到条数就不能判通过" >&2
    return 1
  fi
  if [[ "$n" -lt "$FLOOR" ]]; then
    echo "  ✗ 只有 $n 条示例（下限 $FLOOR）：门禁在近乎空的集合上「通过」等于没验" >&2
    return 1
  fi
  echo "  ✓ $n 条示例全部通过（下限 $FLOOR）"
  return 0
}

selftest() {
  echo "doctest 门禁 · 自测"
  local tmp rc=0
  tmp="$(mktemp -d)"
  # shellcheck disable=SC2064
  trap "rm -rf '$tmp'" RETURN

  printf 'running 6 tests\n......\ntest result: ok. 6 passed; 0 failed; 0 ignored\n' >"$tmp/ok.txt"
  if judge "$tmp/ok.txt" 0 >/dev/null 2>&1; then
    echo "  ✓ 正例：6 条通过（等于下限）"
  else
    echo "  ✗ 正例被误杀" >&2
    rc=1
  fi

  # 反例一：零集合「通过」——本项目最在意的那种假绿
  printf 'running 0 tests\n\ntest result: ok. 0 passed; 0 failed; 0 ignored\n' >"$tmp/zero.txt"
  if judge "$tmp/zero.txt" 0 >/dev/null 2>&1; then
    echo "  ✗ 0 条示例被判通过（这条门禁等于没有）" >&2
    rc=1
  else
    echo "  ✓ 反例：0 条示例判红"
  fi

  # 反例二：示例编译失败
  printf 'error[E0425]: cannot find value `x`\n' >"$tmp/bad.txt"
  if judge "$tmp/bad.txt" 101 >/dev/null 2>&1; then
    echo "  ✗ 示例编译失败被判通过" >&2
    rc=1
  else
    echo "  ✓ 反例：示例编译失败判红"
  fi

  # 反例三：输出格式变了，数不出条数
  printf 'running 6 tests\ntest result: everything is fine\n' >"$tmp/shape.txt"
  if judge "$tmp/shape.txt" 0 >/dev/null 2>&1; then
    echo "  ✗ 数不出条数却被判通过" >&2
    rc=1
  else
    echo "  ✓ 反例：数不出条数判红（解析失效不静默）"
  fi

  # 反例四：多包各印一行，条数必须求和——只取最后一行会把 2 + 4 读成 4。
  printf 'test result: ok. 2 passed; 0 failed\ntest result: ok. 4 passed; 0 failed\n' >"$tmp/sum-ok.txt"
  if judge "$tmp/sum-ok.txt" 0 >/dev/null 2>&1; then
    echo "  ✓ 正例：两个包 2 + 4 = 6 条（等于下限）"
  else
    echo "  ✗ 多包求和被误杀" >&2
    rc=1
  fi

  printf 'test result: ok. 2 passed; 0 failed\ntest result: ok. 2 passed; 0 failed\n' >"$tmp/sum-low.txt"
  if judge "$tmp/sum-low.txt" 0 >/dev/null 2>&1; then
    echo "  ✗ 多包求和后仍低于下限却被判通过" >&2
    rc=1
  else
    echo "  ✓ 反例：两个包 2 + 2 = 4 条判红"
  fi

  if [[ "$rc" -eq 0 ]]; then
    echo "自测通过：零集合、编译失败、格式漂移、多包漏加都会红。"
  fi
  return "$rc"
}

if [[ "${1:-}" == "--selftest" ]]; then
  selftest
  exit $?
fi

out="$(mktemp)"
# shellcheck disable=SC2064
trap "rm -f '$out'" EXIT

echo "doctest（文档示例）"
# 两个包都要跑：判定链拆进 assay-judge 之后，文档示例跟着模块搬了家——core 只剩
# 2 条、judge 有 6 条。只测 core 的话门禁会在 2 条上「通过」，而下限 6 存在的意义
# 正是防这种近乎空的集合。
(cd "$ROOT" && cargo test --doc -p assay-core -p assay-judge --all-features) >"$out" 2>&1
judge "$out" $?
