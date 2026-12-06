#!/usr/bin/env bash
# 周报 cron：把这一轮跑批的七个原始计数追加进 history/summary.json。
#
# 为什么单独有这个脚本：`assay audit` 只覆盖当轮 summary.json，不写历史；
# 而曲线要跨轮累积才画得出来（只有 1 个点等于没有曲线）。本脚本把「记一笔」
# 做成 cron 可直接调用的一步：巡检跑完后再调它，不靠人记得第二步。
# 接线（在哪个 recipe 之后调）由调度配置的所有者做，本文件不碰 Justfile。
#
# 退出码（区分「没记上」的原因，cron 才能分别处理）：
#   0 = 记上了（同日重跑是替换，不是第二个点）
#   1 = CLI 拒绝记：产物缺指标 / 日期非法 / 历史日志坏——别拿假数据补曲线
#   2 = 用法错：参数缺失、二进制没编译
#
# 用法：
#   ./scripts/weekly-history.sh [--out <跑批目录>] [--date YYYY-MM-DD] [--log <历史日志>]
#   ./scripts/weekly-history.sh --selftest          # 临时目录里验幂等与退出码
# cron 里在跑批之后调一次即可；传 --out 指向当轮产物目录。
#
# 环境变量：
#   ASSAY_BIN   指定 assay 可执行文件（默认 target/release/assay）
#
# 注意：**不传 --date 时日期取自 <out>/run.json 的 capturedAt**，不是今天——
# 补跑旧快照时两者不同，用今天会把曲线横轴画错。日志坏掉时脚本报错退出，
# 绝不把坏文件当空历史覆盖写回（那等于删掉全部历史）。
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ASSAY_BIN="${ASSAY_BIN:-$ROOT/target/release/assay}"

usage() { awk 'NR>1 && /^#/ {sub(/^# ?/, ""); print; next} NR>1 {exit}' "${BASH_SOURCE[0]}"; }
[[ "${1:-}" == "-h" || "${1:-}" == "--help" ]] && { usage; exit 0; }

# 和 news-check.sh 同一惯例：显式 ASSAY_BIN 优先，否则找不到就就地编一份。
# cron 首次部署时二进制可能还没编，直接报错会让周报永久缺一个点。
ensure_bin() {
  if [ ! -x "$ASSAY_BIN" ]; then
    echo "没找到 assay 可执行文件，先编一份（cargo build --release -p assay）…" >&2
    (cd "$ROOT" && cargo build --release -q -p assay) || return 2
  fi
}

OUT=""          # 跑批产物目录（空 = 用 out-full，和 Justfile 的 out 变量一致）
DATE=""         # 采集日期（空 = 从 run.json 推）
LOG=""          # 历史日志（空 = 用 history/summary.json）
SELFTEST=0

while [ $# -gt 0 ]; do
  case "$1" in
    --out)   [ $# -ge 2 ] || { echo "--out 后面要跟跑批目录" >&2; exit 2; }; OUT="$2"; shift 2 ;;
    --date)  [ $# -ge 2 ] || { echo "--date 后面要跟 YYYY-MM-DD" >&2; exit 2; }; DATE="$2"; shift 2 ;;
    --log)   [ $# -ge 2 ] || { echo "--log 后面要跟历史日志路径" >&2; exit 2; }; LOG="$2"; shift 2 ;;
    --selftest) SELFTEST=1; shift ;;
    *) echo "未知参数：$1" >&2; exit 2 ;;
  esac
done

if [ "$SELFTEST" -eq 1 ]; then
  # 自测永远在临时目录，不碰真实 history/summary.json。
  # 用真实的 assay CLI 跑，验的是「脚本 → CLI → core::history」整条链，不是桩。
  ensure_bin || exit 2
  SANDBOX="$(mktemp -d)"
  trap 'rm -rf -- "$SANDBOX"' EXIT
  # 造一份七个字段齐全的跑批产物；日期由 run.json 的 capturedAt 给。
  # platform 必须有：CLI 的 history 按源分开攒，缺它会报「说不清这一轮的源」，
  # 自测就会变成「脚本明明对，fixture 却过期」的假红（与 verify-ui 那次同类）。
  mkdir -p "$SANDBOX/out"
  cat > "$SANDBOX/out/summary.json" <<'JSON'
{"audited":30,"withPreview":28,"lagOver90Days":3,"schemaMismatch":1,
 "allEmptyColumnDatasets":2,"stoppedUpdate":4,"emptyRateOver30":0}
JSON
  cat > "$SANDBOX/out/run.json" <<'JSON'
{"capturedAt":"2026-11-14T09:00:00+08:00","platform":"selftest-fixture"}
JSON

  fail=0
  check() { "$@" || { echo "自测失败：$*" >&2; fail=1; }; }
  points() { python3 -c 'import json,sys;print(len(json.load(open(sys.argv[1]))))' "$1"; }

  # 第一次：1 点。
  check "$0" --out "$SANDBOX/out" --log "$SANDBOX/h.json"
  [ "$(points "$SANDBOX/h.json")" = 1 ] || { echo "自测失败：首次应 1 点" >&2; fail=1; }
  # 同日期第二次：仍 1 点（幂等）。
  check "$0" --out "$SANDBOX/out" --log "$SANDBOX/h.json"
  [ "$(points "$SANDBOX/h.json")" = 1 ] || { echo "自测失败：同日重跑不该产生第 2 点" >&2; fail=1; }
  # 换日期：2 点，且日期取显式值而非今天。
  check "$0" --out "$SANDBOX/out" --log "$SANDBOX/h.json" --date 2026-11-21
  [ "$(points "$SANDBOX/h.json")" = 2 ] || { echo "自测失败：换日期应新增 1 点" >&2; fail=1; }
  python3 -c 'import json,sys; d=json.load(open(sys.argv[1])); assert [p["date"] for p in d]==["2026-11-14","2026-11-21"], d' "$SANDBOX/h.json" \
    || { echo "自测失败：日期应来自 run.json / --date，不是今天" >&2; fail=1; }

  # 缺 summary.json：退出码必须是 1，且不能写出历史日志。
  mkdir -p "$SANDBOX/no-summary"
  if "$0" --out "$SANDBOX/no-summary" --log "$SANDBOX/should-not-exist.json" >/dev/null 2>&1; then
    echo "自测失败：缺产物却返回 0" >&2; fail=1
  fi
  [ -e "$SANDBOX/should-not-exist.json" ] && { echo "自测失败：缺产物却写了日志" >&2; fail=1; }

  # 坏历史日志：必须报错退出，不能静默清空重写。
  printf '{ not json' > "$SANDBOX/bad.json"
  if "$0" --out "$SANDBOX/out" --log "$SANDBOX/bad.json" >/dev/null 2>&1; then
    echo "自测失败：坏日志却返回 0" >&2; fail=1
  fi
  grep -q 'not json' "$SANDBOX/bad.json" || { echo "自测失败：坏日志被覆盖了" >&2; fail=1; }

  # 用法错：参数缺值必须是 2。
  if "$0" --out >/dev/null 2>&1; then echo "自测失败：--out 缺值却返回 0" >&2; fail=1; fi

  if [ "$fail" -ne 0 ]; then exit 1; fi
  echo "weekly-history 自测通过：首次 1 点 / 同日幂等 / 换日期 +1 / 缺产物与坏日志都报错 / 用法错拒收"
  exit 0
fi

# 正式路径：产物目录、二进制都得在。
OUT="${OUT:-$ROOT/out-full}"
LOG="${LOG:-$ROOT/history/summary.json}"
[ -d "$OUT" ] || { echo "跑批目录不存在：$OUT（先跑审计，或用 --out 指定）" >&2; exit 1; }
[ -f "$OUT/summary.json" ] || { echo "缺 $OUT/summary.json：这一轮没产出，不记历史" >&2; exit 1; }
ensure_bin || exit 2

ARGS=(--out "$OUT" history --log "$LOG")
[ -n "$DATE" ] && ARGS+=(--date "$DATE")

# CLI 的错误（缺指标 / 日期非法 / 日志坏）原样透传，退出码 1；不再包一层吞掉。
"$ASSAY_BIN" "${ARGS[@]}"
