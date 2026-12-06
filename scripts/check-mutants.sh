#!/usr/bin/env bash
# 变异测试门禁：考测试集本身够不够硬。
#
# 覆盖率能告诉你「这个文件没人测」，却完全看不出「每个分支都有一句
# `assert!(true)`」。变异测试反过来：往源码里塞一个微小错误，看测试会不会红。
# 不会红的地方，就是断言没扎到的地方。
#
# 实测（2026-11-29，371 个变异体）：首跑有 46 个存活 + 8 个超时。最刺眼的是
# `scoring::score`——把 `+=` 改成 `*=`、`>` 改成 `>=`、`*` 改成 `+` 全绿，因为唯一
# 那条 `score` 测试让所有扣分项同时触发并撞上封顶，单项全被总和的巧合掩盖。
#
# 用法：
#   ./scripts/check-mutants.sh            # 跑一遍并判定（约 7~11 分钟，8 核）
#   ./scripts/check-mutants.sh --report    # 复用上次结果，只判定
#   ./scripts/check-mutants.sh --selftest  # 证明每条判定都会红（秒级，不编译）
#   ./scripts/check-mutants.sh --jobs 4  # 限制并行（不传时 cargo-mutants 取核数）
#     ——这里不能写 `JOBS=4 ./scripts/check-mutants.sh`：脚本只把参数转交给 python，
#       根本不读 `JOBS`；要不用 `--jobs`，要不给 cargo-mutants 自己的 `CARGO_MUTANTS_JOBS`。
#   ./scripts/check-mutants.sh --shards 2  # 分两片依次跑再合并
#     ——本机对单个进程有约 10 分钟上限，整轮会被中断；分片是绕开它的办法。
#       CI 没有这个限制，一次跑完。
#   ./scripts/check-mutants.sh --shard-only 0/4   # CI 用：只跑第 0 片，不判定
#   ./scripts/check-mutants.sh --merge-from shards/mutants-shard-*/  # 合并各片再判定
#     ——CI 把 4 片放进 4 个 job 并行（单跑一轮在冷缓存下会撞 75 分钟超时），
#       合并那一步少一片直接失败：判定只看「并起来够不够硬」，它不会自己数片子。
#
# 不放进 `just check`：它比其余门禁慢两个数量级，塞进去会让人绕过整条闸门。
# CI 里是独立 job（必须），本地改判定逻辑或补测试后手动跑。
#
# 退出码：0 = 通过；1 = 有未登记的存活/分数不达标；2 = 环境或配置问题。
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

#   export 里 `--report` 之类不编译的用法不需要 cargo-mutants。
if ! command -v cargo-mutants >/dev/null 2>&1; then
  need_cargo=1
  for arg in "$@"; do
    case "$arg" in
      --report|--selftest|--static|--merge-from) need_cargo=0 ;;
    esac
  done
  if [ "$need_cargo" = 1 ]; then
    echo "需要 cargo-mutants：cargo install cargo-mutants --locked" >&2
    exit 2
  fi
fi

exec python3 "$ROOT/scripts/check-mutants.py" --root "$ROOT" "$@"
