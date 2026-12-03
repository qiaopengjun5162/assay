#!/usr/bin/env bash
# 本地性能基准：回答「这次重构有没有把 CLI 明显拖慢」。
#
# 为什么不进 CI：本项目可离线跑的工作负载都是毫秒级（实测 4 条 fixture 的 audit
# 0.00–0.44s、500 份证据复核约 0.08–0.19s）。CI 机器的调度抖动比信号还大，
# 设固定毫秒阈值会随机飘红——那正是本项目花大力气修掉的 CI 抖动问题。
# 所以它是**本地可选工具**：自己跑、自己跟自己的基线比，不当门禁。
#
# 用法：
#   bash scripts/bench-local.sh            # 跑一轮，打印实测耗时
#   bash scripts/bench-local.sh --save     # 跑一轮，把中位数存为本地基线
#   bash scripts/bench-local.sh --check    # 跑一轮，和中位数基线比，超阈值退出 1
#
# 环境变量：
#   BENCH_ROUNDS    每档重复次数（默认 7，取中位数抹掉单次抖动）
#   BENCH_TOLERANCE --check 允许的劣化倍数（默认 1.5，即慢 50% 以内算通过）
#   BASELINE_FILE   基线文件（默认 .bench-baseline，本地、已 gitignore）
#
# 退出码：--check 时 0=在容差内，1=明显变慢；其余情况 0=跑通，非 0=命令失败。
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

ROUNDS="${BENCH_ROUNDS:-7}"
TOLERANCE="${BENCH_TOLERANCE:-1.5}"
BASELINE="${BASELINE_FILE:-$ROOT/.bench-baseline}"
BIN="$ROOT/target/release/assay"
FIXTURE="$ROOT/fixtures/daily-news.json"
INDEX="$ROOT/web/data.json"
EVIDENCE="$ROOT/web/evidence"

MODE="${1:-run}"
case "$MODE" in
  run|--save|--check) ;;
  *) echo "用法：$0 [run|--save|--check]" >&2; exit 2 ;;
esac

if [[ ! -x "$BIN" ]]; then
  echo "未找到 release 二进制，先编译：cargo build --release -p assay" >&2
  exit 2
fi

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

echo "本地性能基准：每档跑 $ROUNDS 次取中位数（单位 ms，仅同机对比有意义）"
echo "  说明：这是可选工具，不进 CI 门禁——毫秒级负载在 CI 上会随机抖动。"
echo

# 两档工作负载都用 python 的 perf_counter 计时（macOS 无 GNU time，保证可移植）。
# audit：离线 4 条 fixture，测取数→分类→聚合端到端。
# verify：500 份证据逐份重算 SHA-256，测稳定的 CPU 密集段。
results="$(python3 - "$ROUNDS" "$BIN" "$TMP" "$FIXTURE" "$INDEX" "$EVIDENCE" <<'PY'
import statistics, subprocess, sys, time

rounds = int(sys.argv[1])
binary, tmp, fixture, index, evidence = sys.argv[2:7]
workloads = {
    "audit": [binary, "--out", f"{tmp}/audit", "--source", fixture,
              "audit", "--threads", "2"],
    "verify": [binary, "verify-evidence", index, evidence, "--out", f"{tmp}/verify"],
}
for name, cmd in workloads.items():
    samples = []
    for _ in range(rounds):
        t0 = time.perf_counter()
        subprocess.run(cmd, check=True, stdout=subprocess.DEVNULL,
                       stderr=subprocess.DEVNULL)
        samples.append((time.perf_counter() - t0) * 1000.0)
    med, lo, hi = statistics.median(samples), min(samples), max(samples)
    print(f"{name} {med:.1f} {lo:.1f} {hi:.1f}")
    print(f"  {name:<8} 中位数 {med:8.1f} ms   (min {lo:.1f} / max {hi:.1f})",
          file=sys.stderr)
PY
)"

case "$MODE" in
  --save)
    printf '# 本地性能基线（%s）\n' "$(date '+%Y-%m-%d')" > "$BASELINE"
    echo "$results" | awk '{print $1, $2}' >> "$BASELINE"
    echo
    echo "已保存基线：$BASELINE"
    ;;
  --check)
    if [[ ! -f "$BASELINE" ]]; then
      echo "没有基线文件 $BASELINE，先跑 --save" >&2
      exit 2
    fi
    echo
    echo "与本地基线对比（容差 ${TOLERANCE}×）："
    echo "$results" | awk '{print $1, $2}' > "$TMP/current"
    python3 - "$TMP/current" "$BASELINE" "$TOLERANCE" <<'PY'
import sys

current, baseline, tolerance = sys.argv[1], sys.argv[2], float(sys.argv[3])
base = {}
for line in open(baseline, encoding="utf-8"):
    parts = line.split()
    if len(parts) == 2 and parts[0] in ("audit", "verify"):
        base[parts[0]] = float(parts[1])
rc = 0
for line in open(current, encoding="utf-8"):
    name, med = line.split()
    med = float(med)
    if name not in base:
        print(f"  {name}: 基线里没有这一档，跳过")
        continue
    ratio = med / base[name]
    ok = ratio <= tolerance
    mark = "✓" if ok else "✗ 明显变慢"
    print(f"  {name}: {med:.1f}ms / 基线 {base[name]:.1f}ms = {ratio:.2f}×  {mark}")
    if not ok:
        rc = 1
sys.exit(rc)
PY
    ;;
esac
