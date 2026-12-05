#!/usr/bin/env bash
# wasm 离线构建：证明「断网当天也能把前端构建出来」，并且产物与联网时一致。
#
# 为什么需要它：trunk 除了 cargo 依赖，还会去找 wasm-bindgen 这个**外部工具**。
# `cargo build` 的 `--offline` 管不到这一步，断网当天就卡在「downloading
# wasm-bindgen」上。现场演示要是赶上会场网络不通，前端就出不来。
#
# 怎么做（两步，缺一不可）：
#   ① 版本对齐：wasm-bindgen 命令行工具的版本必须等于 Cargo.lock 里 crate 的版本。
#      不一致时 trunk 会报错，但报错信息埋在长日志里；这里先查，并直接给出修的命令。
#   ② 真断网：把 http_proxy / https_proxy / all_proxy 全指向一个死端口（127.0.0.1:9），
#      再跑 `trunk build --release --offline`。任何一次真实网络调用都会立刻失败——
#      这比只看 `--offline` 标志强：那个标志只管 cargo，管不到 trunk 自己的工具下载。
#
# 用法：
#   ./scripts/build-wasm-offline.sh              # 版本检查 + 真断网构建 + 打印产物指纹
#   ./scripts/build-wasm-offline.sh --compare    # 先联网构建、再断网构建，比对产物指纹
#   ./scripts/build-wasm-offline.sh --selftest   # 版本检查的负向自测（不构建）
# 退出码：0 = 成功且版本对齐；1 = 版本不一致或构建失败；2 = 环境问题（缺工具）。
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WEB="$ROOT/crates/web"
# 路径与工具名都在函数里惰性取值：顶层提前展开会让 --selftest 的 env 覆盖失效，
# 自测就会拿真实的 Cargo.lock 去比，于是「正例通过、反例也通过」，白测一场。

# 读 Cargo.lock 里 wasm-bindgen 的版本。
lock_version() {
  python3 - "${WASM_LOCK:-$ROOT/Cargo.lock}" <<'PY'
import sys
import tomllib

path = sys.argv[1]
try:
    with open(path, "rb") as fh:
        data = tomllib.load(fh)
except (OSError, tomllib.TOMLDecodeError) as exc:
    print(f"读不了 {path}：{exc}", file=sys.stderr)
    raise SystemExit(2)

for pkg in data.get("package", []):
    if pkg.get("name") == "wasm-bindgen":
        print(pkg.get("version", ""))
        raise SystemExit(0)
print("", file=sys.stderr)
raise SystemExit(2)
PY
}

# 读命令行工具的版本（`wasm-bindgen 0.2.100` 形式的第二列）。
tool_version() {
  "${WASM_BINDGEN:-wasm-bindgen}" --version 2>/dev/null | awk '{print $2}'
}

# 版本对齐检查。返回 0 = 对齐；1 = 不一致；2 = 取不到某一侧（环境问题）。
check_versions() {
  local want have
  want="$(lock_version)" || {
    echo "取不到 Cargo.lock 里 wasm-bindgen 的版本" >&2
    return 2
  }
  have="$(tool_version)"
  if [[ -z "$have" ]]; then
    echo "找不到命令行工具 wasm-bindgen（${WASM_BINDGEN:-wasm-bindgen}）" >&2
    echo "装一条与 crate 版本相同的：" >&2
    echo "  cargo install wasm-bindgen-cli --version $want --locked" >&2
    return 2
  fi
  if [[ "$want" != "$have" ]]; then
    echo "版本不一致：Cargo.lock 里是 ${want}，装的是 ${have}" >&2
    echo "trunk 会因此构建失败（报错埋在长日志里，很容易误判成『离线模式不支持』）。" >&2
    echo "修：cargo install wasm-bindgen-cli --version ${want} --locked" >&2
    return 1
  fi
  echo "  ✓ wasm-bindgen ${want}：命令行工具与 Cargo.lock 一致"
  return 0
}

# dist 的指纹：把所有文件的 sha256 排序后一起哈希。
# 不逐个比文件，是为了让「多一个 / 少一个文件」也算不同。
dist_fingerprint() {
  python3 - "$WEB/dist" <<'PY'
import hashlib
import os
import sys

root = sys.argv[1]
if not os.path.isdir(root):
    print("（dist 不存在）")
    raise SystemExit(0)
h = hashlib.sha256()
for dirpath, dirnames, filenames in os.walk(root):
    dirnames.sort()
    for name in sorted(filenames):
        full = os.path.join(dirpath, name)
        rel = os.path.relpath(full, root).replace(os.sep, "/")
        h.update(rel.encode())
        with open(full, "rb") as fh:
            h.update(fh.read())
print(h.hexdigest())
PY
}

offline_build() {
  # 死端口：任何真实网络调用都会立刻失败。这是「真断网」的关键一步。
  ( cd "$WEB" && \
    http_proxy="http://127.0.0.1:9" https_proxy="http://127.0.0.1:9" \
    HTTP_PROXY="http://127.0.0.1:9" HTTPS_PROXY="http://127.0.0.1:9" \
    all_proxy="http://127.0.0.1:9" ALL_PROXY="http://127.0.0.1:9" \
    no_proxy="" NO_PROXY="" \
    trunk build --release --offline )
}

online_build() {
  ( cd "$WEB" && trunk build --release )
}

selftest() {
  local tmp rc=0 code
  tmp="$(mktemp -d)"
  # shellcheck disable=SC2064
  trap "rm -rf '$tmp'" RETURN

  cat >"$tmp/good.lock" <<'LOCK'
[[package]]
name = "wasm-bindgen"
version = "0.2.100"

[[package]]
name = "other"
version = "9.9.9"
LOCK

  cat >"$tmp/bindgen-ok" <<'SH'
#!/bin/sh
echo "wasm-bindgen 0.2.100"
SH

  cat >"$tmp/bindgen-old" <<'SH'
#!/bin/sh
echo "wasm-bindgen 0.2.95"
SH
  chmod +x "$tmp/bindgen-ok" "$tmp/bindgen-old"

  echo "wasm 离线构建 · 自测"

  code=0
  WASM_LOCK="$tmp/good.lock" WASM_BINDGEN="$tmp/bindgen-ok" check_versions >/dev/null 2>&1 || code=$?
  if [[ "$code" -eq 0 ]]; then
    echo "  ✓ 正例：版本一致时通过"
  else
    echo "  ✗ 正例被判红（rc=$code）——门禁会误杀正常环境" >&2
    rc=1
  fi

  WASM_LOCK="$tmp/good.lock" WASM_BINDGEN="$tmp/bindgen-old" check_versions >"$tmp/old.log" 2>&1
  code=$?
  if [[ "$code" -eq 1 ]] && grep -q "0.2.95" "$tmp/old.log" && grep -q "0.2.100" "$tmp/old.log"; then
    echo "  ✓ 反例：工具版本旧了会红，并同时报出两个版本号"
  else
    echo "  ✗ 版本不一致没被拦住（rc=$code，期望 1 且两个版本号都出现）" >&2
    sed 's/^/      /' "$tmp/old.log" | tail -4 >&2
    rc=1
  fi

  WASM_LOCK="$tmp/good.lock" WASM_BINDGEN="$tmp/no-such-tool" check_versions >"$tmp/miss.log" 2>&1
  code=$?
  if [[ "$code" -eq 2 ]] && grep -q "cargo install wasm-bindgen-cli" "$tmp/miss.log"; then
    echo "  ✓ 反例：没装工具时报环境问题（码 2），并给出安装命令"
  else
    echo "  ✗ 缺工具时反应不对（rc=$code，期望 2 且给出安装命令）" >&2
    rc=1
  fi

  [[ "$rc" -eq 0 ]] && echo "自测通过：版本检查会红、也不会误杀。"
  return "$rc"
}

MODE="offline"
case "${1:-}" in
  --selftest) MODE="selftest" ;;
  --compare) MODE="compare" ;;
  "") ;;
  *) echo "未知参数：$1" >&2; exit 2 ;;
esac

if [[ "$MODE" == "selftest" ]]; then
  selftest
  exit $?
fi

command -v trunk >/dev/null 2>&1 || {
  echo "找不到 trunk；装：cargo install trunk --locked" >&2
  exit 2
}

echo "wasm 离线构建"
echo "── ① 版本对齐"
check_versions
rc=$?
if [[ "$rc" -ne 0 ]]; then
  exit "$rc"
fi

echo "── ② 构建"
if [[ "$MODE" == "compare" ]]; then
  echo "  先联网构建一次，作为对照"
  online_build >/tmp/wasm-online.log 2>&1 || {
    echo "联网构建失败，见 /tmp/wasm-online.log" >&2
    exit 1
  }
  online_fp="$(dist_fingerprint)"
  echo "  联网产物指纹 ${online_fp}"
  echo "  再断网构建（代理指向死端口）"
  offline_build >/tmp/wasm-offline.log 2>&1 || {
    echo "断网构建失败，见 /tmp/wasm-offline.log" >&2
    tail -12 /tmp/wasm-offline.log >&2
    exit 1
  }
  offline_fp="$(dist_fingerprint)"
  echo "  断网产物指纹 ${offline_fp}"
  if [[ "$online_fp" != "$offline_fp" ]]; then
    echo "  ✗ 两次产物不一致：断网构建出来的不是同一个站点" >&2
    exit 1
  fi
  echo "  ✓ 断网与联网产物逐字节一致"
else
  offline_build >/tmp/wasm-offline.log 2>&1 || {
    echo "断网构建失败，见 /tmp/wasm-offline.log" >&2
    tail -12 /tmp/wasm-offline.log >&2
    exit 1
  }
  echo "  ✓ 断网构建成功（代理指向 127.0.0.1:9，任何网络调用都会失败）"
  echo "  产物指纹 $(dist_fingerprint)"
fi

echo "✅ 断网当天也能构建前端；要一并证明与联网结果一致，跑 --compare。"
