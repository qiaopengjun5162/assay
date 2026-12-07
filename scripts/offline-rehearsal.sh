#!/usr/bin/env bash
# 断网全链演练：把「会场没网」当成既定场景，事先跑一遍，并且留档。
#
# 为什么分成两段：`pack` 需要 `evidence.json`，而证据只能现场从平台抓。
# 所以「断网」能做的事分两类，混在一起讲会得出错误结论：
#   A. 从零体检（不需要网络）：fixture → audit → 报告 → 检查项；
#   B. 用既有快照打包（不需要网络）：已有 out 目录 → pack → 验包。
# 断网时**不能**做的是重新抓证据；这一点必须写在结论里，不许含糊成「全部能跑」。
#
# 关键前提：代理指向死端口（127.0.0.1:9）真的能挡住网络。这一点本身会被自测验证——
# 如果它挡不住，整个「断网演练」就是自欺。
#
# 用法：
#   ./scripts/offline-rehearsal.sh                        # 默认用 out-hzdata-20261204 当快照
#   ./scripts/offline-rehearsal.sh --snapshot out-xxx
#   ./scripts/offline-rehearsal.sh --selftest             # 只验「死代理确实挡住网络」
# 退出码：0 = 两段都成功；1 = 某一段失败；2 = 环境问题（缺快照 / 缺二进制）
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="$ROOT/target/release/assay"
SNAPSHOT="$ROOT/out-hzdata-20261204"
LOG_DIR="$ROOT/target/offline-rehearsal"

# 死端口：TCP 9 是 discard，本机通常没服务在听。任何真实出网都会立刻失败。
DEAD="http://127.0.0.1:9"
offline_env() {
  env http_proxy="$DEAD" https_proxy="$DEAD" HTTP_PROXY="$DEAD" HTTPS_PROXY="$DEAD" \
    all_proxy="$DEAD" ALL_PROXY="$DEAD" no_proxy="" NO_PROXY="" "$@"
}

# 自测：证明死代理真的挡住了网络。挡不住就不该声称这是「断网演练」。
probe_blocked() {
  offline_env python3 - <<'PY'
import sys
import urllib.request

try:
    urllib.request.urlopen("https://github.com", timeout=4)
except Exception as exc:  # noqa: BLE001 - 任何失败都算「被挡住」
    print(f"  ✓ 出网被挡住：{type(exc).__name__}")
    sys.exit(0)
print("  ✗ 死代理没能挡住网络——这次「断网演练」是假的")
sys.exit(1)
PY
}

selftest() {
  echo "断网演练 · 自测"
  local rc=0
  if ! probe_blocked; then rc=1; fi
  if [ "$rc" -eq 0 ]; then
    echo "自测通过：「断网」确实是断的。"
  else
    echo "自测失败：无法制造断网环境，先修代理设置再谈演练。" >&2
  fi
  return "$rc"
}

while [ $# -gt 0 ]; do
  case "$1" in
    --snapshot)
      SNAPSHOT="$2"
      shift 2
      ;;
    --selftest)
      selftest
      exit $?
      ;;
    -h | --help)
      sed -n '2,22p' "$0"
      exit 0
      ;;
    *)
      echo "未知参数：$1" >&2
      exit 2
      ;;
  esac
done

if [ ! -x "$BIN" ]; then
  echo "找不到 $BIN；先 cargo build --release -p assay" >&2
  exit 2
fi
# 默认快照按「B 段真能跑」来挑：需要一个含 proofs.json 的完整 out 目录。
# 写死某个批次名会在批次换掉后静默指向不存在的目录，那条验收条件
# （`bash scripts/offline-rehearsal.sh` 退出 0）就跟着变成一句假话；报错里举的
# 例子也不能再写一个没人产出过的目录名。显式 --snapshot 仍然优先，且不改判据：
# 传一个缺 proofs.json 的快照照样跑 A 段、把 B 段的缺口如实报出来。
if [ ! -d "$SNAPSHOT" ]; then
  for d in $(ls -dt "$ROOT"/out-* 2>/dev/null); do
    if [ -f "$d/proofs.json" ] && [ -f "$d/items.jsonl" ] && [ -f "$d/evidence.json" ]; then
      SNAPSHOT="$d"
      break
    fi
  done
fi
if [ ! -d "$SNAPSHOT" ] || [ ! -f "$SNAPSHOT/items.jsonl" ] || [ ! -f "$SNAPSHOT/evidence.json" ]; then
  echo "快照目录不完整：$SNAPSHOT（需要 items.jsonl 与 evidence.json）" >&2
  echo "用 --snapshot 指一个跑完整的 out 目录（例如 just smoke 产出的 out-smoke）" >&2
  exit 2
fi

mkdir -p "$LOG_DIR"
LOG="$LOG_DIR/$(date +%Y%m%d-%H%M%S).log"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

# 所有输出同时上屏与进日志：事后能拿这份日志说明「演练真的跑过」。
exec > >(tee -a "$LOG") 2>&1

echo "断网全链演练（$(date '+%Y-%m-%d %H:%M:%S')）"
echo "  二进制：$BIN"
echo "  快照：$SNAPSHOT"
echo "  断网方式：http(s)_proxy/all_proxy → $DEAD"
echo

rc=0

echo "══ A. 断网从零体检（fixture，不需要网络）══════════"
if offline_env "$BIN" --out "$TMP/a" check --source fixtures/zj-open-camera.json --no-evidence; then
  audited="$(python3 -c "import json,sys;print(json.load(open(sys.argv[1])).get('audited',0))" "$TMP/a/summary.json" 2>/dev/null || echo 0)"
  if [ "${audited:-0}" -gt 0 ]; then
    echo "  ✓ 体检完成：audited=$audited（>0，不是空转）"
  else
    echo "  ✗ 跑完了但 audited=0：这是空转，不能算跑通" >&2
    rc=1
  fi
else
  echo "  ✗ 断网体检失败" >&2
  rc=1
fi

echo
echo "══ B. 断网用既有快照打包（不重新抓证据）══════════"
PKG="$TMP/assay-audit-rehearsal.tar.gz"
if offline_env "$BIN" --out "$SNAPSHOT" pack --dest "$PKG"; then
  echo "  ✓ 打包成功：$PKG"
  if offline_env bash "$ROOT/scripts/verify-release.sh" --package "$PKG"; then
    echo "  ✓ 包自验通过（单文件哈希 / 双向闭包 / 结构）"
  else
    echo "  ✗ 包自验失败——打出来的包自己都不认" >&2
    rc=1
  fi
else
  echo "  ✗ 断网打包失败" >&2
  rc=1
fi

echo
echo "══ 结论 ════════════════════════════════════════════"
if [ "$rc" -eq 0 ]; then
  echo "  断网能做：从零体检（fixture）→ 用既有快照打包 → 验包，全程无网络调用。"
  echo "  断网不能做：重新抓证据（evidence 需要访问平台）。这一条不是缺陷，是事实。"
else
  echo "  演练未通过，见上面标 ✗ 的步骤。" >&2
fi
echo "  日志留档：$LOG"
exit "$rc"
