#!/usr/bin/env bash
# 门禁：PR 合到哪条分支，必须是合法的那一条。
#
# 本仓库有两条线（见 docs/START_HERE_ZH.md 的「这个仓库有两条线」）：
#   refactor/raw-table —— 开发主干，GitHub 默认分支
#   main              —— 部署边界，线上站点从它发布
#
# 两者都没有分支保护，而在单人仓库里分支保护本来就挡不住 owner（admin 可绕过），
# 所以「PR 的 base 选错」只能靠这道门禁挡。已经因此出过事：2026-12-06 一次改动
# 绕开主干直接合进 main，同一条口径在两条线上各存一份，最后要专门做一次合并
# 去收拢（见 docs/DECISIONS.md D63）。
#
# 合法组合只有三种：
#   base = refactor/raw-table                          → 普通开发 PR（head 任意）
#   base = main, head = refactor/raw-table             → 主干同步到部署线
#   base = main, head = release-please--branches--main → release-please 的发版 PR
#
# 用法：
#   ./scripts/check-pr-target.sh              # 读 GITHUB_BASE_REF / GITHUB_HEAD_REF
#   ./scripts/check-pr-target.sh --selftest   # 反例自证：7 组输入里 4 组必须红
#
# 退出码：0 = 合法（或不在 PR 环境）；1 = 不合法；2 = 自测失败。
set -uo pipefail

DEV_TRUNK="refactor/raw-table"
DEPLOY_BRANCH="main"
RELEASE_BOT="release-please--branches--main"

# 判定：0 合法 / 1 不合法。原因打到 stdout，调用方决定显示还是吞掉。
verdict() {
  local base="$1" head="$2"
  case "$base" in
    "$DEV_TRUNK")
      return 0
      ;;
    "$DEPLOY_BRANCH")
      case "$head" in
        "$DEV_TRUNK" | "$RELEASE_BOT")
          return 0
          ;;
        *)
          cat <<EOF
✗ base=main 只接受两种 PR：
    head=refactor/raw-table             （开发主干同步到部署线）
    head=$RELEASE_BOT  （release-please 的发版 PR）
  实际 head=${head:-（空）}
  普通开发 PR 请把 base 改成 refactor/raw-table。
EOF
          return 1
          ;;
      esac
      ;;
    "")
      echo "✗ 读不到 base 分支（GITHUB_BASE_REF 为空）。"
      return 1
      ;;
    *)
      cat <<EOF
✗ base=$base 不是本仓库的分支。本仓库只有两条：
    refactor/raw-table  （开发主干，所有 PR 往这里合）
    main                （部署边界，只接受主干同步 PR）
EOF
      return 1
      ;;
  esac
}

selftest() {
  local fail=0
  check() {
    local want="$1" base="$2" head="$3" why="$4" got
    verdict "$base" "$head" >/dev/null 2>&1
    got=$?
    if [ "$got" -eq "$want" ]; then
      printf '  ok    %s\n' "$why"
    else
      printf '  FAIL  %s（期望 %s，实际 %s）\n' "$why" "$want" "$got"
      fail=1
    fi
  }

  echo "自测：7 组输入（3 合法 / 4 非法）"
  check 0 "$DEV_TRUNK" "feat/anything" "主干上接普通功能 PR"
  check 0 "$DEV_TRUNK" "" "主干上接 PR（head 读不到也放行，base 已是主干）"
  check 0 "$DEPLOY_BRANCH" "$DEV_TRUNK" "主干同步到部署线"
  check 0 "$DEPLOY_BRANCH" "$RELEASE_BOT" "release-please 的发版 PR"
  check 1 "$DEPLOY_BRANCH" "feat/x" "base=main 但 head 是普通功能分支"
  check 1 "$DEPLOY_BRANCH" "fix/verify-badge-single-source" "同上，fix 前缀"
  check 1 "dev" "feat/x" "base 是不存在的分支"

  if [ "$fail" -ne 0 ]; then
    echo "✗ 自测失败：判定函数没有按预期区分合法与非法"
    return 2
  fi
  echo "自测通过：合法 3 组放行，非法 4 组全部拒绝"
  return 0
}

if [ "${1:-}" = "--selftest" ]; then
  selftest
  exit $?
fi

base="${GITHUB_BASE_REF:-}"
head="${GITHUB_HEAD_REF:-}"

# 本地没有「这个 PR 要合到哪」这个事实：GITHUB_BASE_REF 只在 CI 的 pull_request
# 里存在。本地实跑就是跳过——这不是「空集合上通过」，反例由 --selftest 提供。
if [ -z "$base" ]; then
  echo "跳过：不在 CI 的 pull_request 环境（GITHUB_BASE_REF 为空）。"
  echo "这道门禁只在 PR 上有意义；本地自证见 ./scripts/check-pr-target.sh --selftest"
  exit 0
fi

if verdict "$base" "$head"; then
  echo "OK：base=$base head=${head:-（空）}"
  exit 0
fi

echo "分支口径见 docs/START_HERE_ZH.md 的「这个仓库有两条线，别认错」"
exit 1
