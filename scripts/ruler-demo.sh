#!/usr/bin/env bash
# 尺子演示：拿一份真实开放数据集，一条命令跑完 体检→聚合→检查项→封存→复核。
#
# 数据源 = fixtures/zj-open-camera.json
#   取自浙江省公共数据开放平台「市归集_AI摄像头信息」（openType A，开放），
#   7 个声明字段 + 平台预览接口给的真实 5 行样例。未下载受限明细，无个人信息。
# 换数据源只需改 --source 指向另一份同形状 fixture，内核零改动——这就是「尺子」。
#
# 也可以直接用底层命令分步跑，check 只是把它们串成一条：
#   assay --out <dir> --source <fixture> check
#
# 用法：bash scripts/ruler-demo.sh
# 退出码：0 = 全链路跑通且封条复核一致；非 0 = 失败。
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

cargo build --release -q -p assay
BIN="$ROOT/target/release/assay"
FIXTURE="$ROOT/fixtures/zj-open-camera.json"
OUT="$(mktemp -d)"
trap 'rm -rf "$OUT"' EXIT

echo "════════════════════════════════════════════════════════════"
echo " 数验 assay · 一把别人能用的尺子"
echo " 数据源：浙江省公共数据开放平台真实开放数据集（AI摄像头信息）"
echo " 临时产物：$OUT"
echo "════════════════════════════════════════════════════════════"
echo
"$BIN" --out "$OUT" --source "$FIXTURE" check

echo
echo "════════════════════════════════════════════════════════════"
echo "  同一把尺子：换任何一份同形状数据都能跑，不用信我，自己复核。"
echo "════════════════════════════════════════════════════════════"
