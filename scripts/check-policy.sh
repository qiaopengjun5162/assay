#!/usr/bin/env bash
# 政策产物门禁：`web/policy.json` 必须等于「现在这份代码导出来的政策」。
#
# 为什么要有它：policy 是 `checks.rs` 的派生物，能过期。阈值改了一个数而忘了
# 重导出，站点上印的还是旧标准——读者拿它对照结论，看到的是一份假口径，
# 而所有别的门禁都不会红（阈值两边一致、产物也都在）。
#
# 只比文本：dump 是确定性的（同输入同字节），不需要语义比较。
set -uo pipefail
cd "$(dirname "$0")/.." || exit 1

TARGET="web/policy.json"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

if [ ! -f "$TARGET" ]; then
  echo "FAIL 缺 $TARGET——跑一次：cargo run -q -p assay -- policy-dump --out $TARGET"
  exit 1
fi

cargo run -q -p assay -- policy-dump --out "$TMP/policy.json" >/dev/null || {
  echo "FAIL policy-dump 跑不过"
  exit 1
}

if ! diff -u "$TARGET" "$TMP/policy.json"; then
  echo "FAIL $TARGET 与代码不一致——改过阈值/权重就重导："
  echo "     cargo run -q -p assay -- policy-dump --out $TARGET && just bundle"
  exit 1
fi

# 自洽检查：格式号、规则集、指纹。手改过的文件在这里红。
cargo run -q -p assay -- policy-replay --data web/data.json --policy "$TARGET" >/dev/null || {
  rc=$?
  if [ "$rc" = 3 ]; then
    echo "FAIL $TARGET 校验不过（格式号 / 规则集 / 指纹）"
    exit 1
  fi
}
echo "PASS 政策产物与代码一致（$(python3 -c 'import json,sys;print(json.load(open(sys.argv[1]))["digest"])' "$TARGET")）"
