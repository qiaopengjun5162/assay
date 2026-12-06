#!/usr/bin/env bash
# 清理中间跑批目录：默认只打印，不删。
#
# 为什么要有这个脚本：`out-*` 目录一天能堆十几个，人工 `rm -rf out-*` 迟早
# 把正式产物一起删掉——12-05 已经发生过一次（`mv` 中途失败后只剩 `.prev`，
# 正式目录没了，只能整条链重跑）。
#
# 规则：
#   1. 只碰 `out-*`，绝不碰 `out/`（它是另一个东西）、`web/`、`dist/`、`history/`；
#   2. 默认 dry-run，要真删必须显式 `--yes`；
#   3. 有 keep-list：正式产物目录永远不被删，且不靠人记——由参数传；
#   4. 自己是可被判死的：`--selftest` 在临时目录里造「该删的 / 该留的」，
#      逐条断言删后状态。断言不过就非零退出，进 `just check`。
#
# 用法：
#   ./scripts/clean-out.sh                          # 只列
#   ./scripts/clean-out.sh --keep out-hzdata-20261204
#   ./scripts/clean-out.sh --yes --keep out-hzdata-20261204
#   ./scripts/clean-out.sh --selftest
set -euo pipefail

DEFAULT_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ROOT="$DEFAULT_ROOT"

DRY=1
KEEP=()
SELFTEST=0

while [ $# -gt 0 ]; do
  case "$1" in
    --yes) DRY=0; shift ;;
    --root)
      [ $# -ge 2 ] || { echo "--root 后面要跟目录" >&2; exit 2; }
      ROOT="$2"; shift 2 ;;
    --keep)
      [ $# -ge 2 ] || { echo "--keep 后面要跟目录名" >&2; exit 2; }
      KEEP+=("$2"); shift 2 ;;
    --selftest) SELFTEST=1; shift ;;
    -h|--help) sed -n '2,21p' "$0"; exit 0 ;;
    *) echo "未知参数：$1" >&2; exit 2 ;;
  esac
done

[ -d "$ROOT" ] || { echo "根目录不存在：$ROOT" >&2; exit 2; }
cd "$ROOT"

if [ "$SELFTEST" -eq 1 ]; then
  # 自测永远在临时目录里跑，不碰真实产物。
  SANDBOX="$(mktemp -d)"
  trap 'rm -rf -- "$SANDBOX"' EXIT
  for d in out-doomed out-kept out; do mkdir -p "$SANDBOX/$d"; done
  # `out` 没有连字符：它不是跑批目录，必须活下来。
  # `web` / `history` 同理，只是这两个不在 find 的模式里，造出来只为断言不误伤。
  for d in web history; do mkdir -p "$SANDBOX/$d"; done

  fail=0
  check_gone() { [ -e "$SANDBOX/$1" ] && { echo "自测失败：$1 应被删除却还在" >&2; fail=1; }; return 0; }
  check_alive() { [ -e "$SANDBOX/$1" ] || { echo "自测失败：$1 应保留却没了" >&2; fail=1; }; return 0; }

  # 第一轮：dry-run 不许删任何东西。
  "$0" --root "$SANDBOX" --keep out-kept >/dev/null
  for d in out-doomed out-kept out web history; do check_alive "$d"; done

  # 第二轮：--yes 只删没点名的 out-*。
  "$0" --root "$SANDBOX" --yes --keep out-kept >/dev/null
  check_gone out-doomed
  check_alive out-kept
  check_alive out
  check_alive web
  check_alive history

  # 第三轮：不认识的参数必须拒绝，而不是当成目录名。
  if "$0" --root "$SANDBOX" --yes --keep >/dev/null 2>&1; then
    echo "自测失败：--keep 缺参数却返回 0" >&2
    fail=1
  fi

  if [ "$fail" -ne 0 ]; then exit 1; fi
  echo "clean-out 自测通过：dry-run 不动手 / --yes 只删白名单 / keep 生效 / 缺参数会拒"
  exit 0
fi

# 只匹配真正的跑批目录：out 开头 + 至少一个字符。`out` 本身不在内。
mapfile -t CANDIDATES < <(find . -maxdepth 1 -type d -name 'out-*' -print | sed 's|^\./||' | sort)

if [ ${#CANDIDATES[@]} -eq 0 ]; then
  echo "没有 out-* 目录，不用清理"
  exit 0
fi

is_kept() {
  local name="$1" k
  for k in "${KEEP[@]}"; do
    [ "$name" = "$k" ] && return 0
  done
  return 1
}

DELETE=()
KEPT=()
for d in "${CANDIDATES[@]}"; do
  if is_kept "$d"; then KEPT+=("$d"); else DELETE+=("$d"); fi
done

echo "待清理 ${#DELETE[@]} 个 / 保留 ${#KEPT[@]} 个"
for d in "${DELETE[@]}"; do
  printf '  删  %s  (%s)\n' "$d" "$(du -sh "$d" | cut -f1)"
done
for d in "${KEPT[@]}"; do
  printf '  留  %s\n' "$d"
done

if [ ${#DELETE[@]} -eq 0 ]; then
  echo "nothing to do"
  exit 0
fi

if [ "$DRY" -eq 1 ]; then
  echo
  echo "这是 dry-run。确认无误后加 --yes 真删；正式产物用 --keep 点名保留。"
  exit 0
fi

# 二次保险：真删前再确认每个目标都在白名单形状内（防手滑传入奇怪参数）。
for d in "${DELETE[@]}"; do
  case "$d" in
    out-*) ;;
    *) echo "拒绝删除不认识的路径：$d" >&2; exit 1 ;;
  esac
done

for d in "${DELETE[@]}"; do
  rm -rf -- "$d"
done
echo "已删除 ${#DELETE[@]} 个目录"
