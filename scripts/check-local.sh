#!/usr/bin/env bash
# 跨平台子集：macOS / Linux / WSL 上都能跑的那部分门禁，一条命令过一遍。
#
# 为什么要有这个子集：项目的门禁大多在 macOS 上写、在 macOS 上验，而 Windows
# 的 CRLF 已经坑过一次发版（见 `.gitattributes` 与 OPS_HANDOFF 第 10 节）。与其事到
# 临头在 Windows 上逐条试哪道门禁会炸，不如现在就把「哪些能在三平台跑」写成一张
# 清单——清单外的每一道都必须写明为什么不在。
#
# 判据不是「我觉得它能跑」，而是：只用 bash / python3 / cargo，**不读平台专有路径、
# 不联网、不依赖 Lean / Chrome / gh / tar 的影子文件行为**。
#
# 用法：
#   bash scripts/check-local.sh            # 跑子集（逐项打印耗时）
#   bash scripts/check-local.sh --list     # 只看清单：哪些跑、哪些跳过、为什么
#   bash scripts/check-local.sh --dry-run  # 只打印将要执行的命令
#   bash scripts/check-local.sh --selftest # 负向自测：未归类的门禁必须红
#
# 退出码：0 = 子集全绿；1 = 某道门禁失败；2 = 有门禁没归类（新增门禁必须表态）。
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

# 在子集里跑的。顺序与 Justfile 的 `gates` 一致，方便两边对照。
ALLOW=(
  fmt-check typos check-thresholds check-evidence-marker check-safe-id
  check-doc-facts check-decisions-selftest check-decisions check-invariants
  check-arch check-web-layers check-web-platform check-unsafe test check-doctest-selftest check-doctest
  verify-evidence verify-reports verify-bundle
  task-graph task-graph-web check-proxy-parity check-gate-doc check-links-selftest check-links check-audit-sources-selftest check-audit-sources check-style-selftest check-style
  check-help-docs-selftest check-help-docs clean-out-selftest
  check-readme-selftest check-readme
  check-cli-json-selftest check-cli-json check-terms-selftest check-terms
  check-claims-selftest check-claims
  check-headline-selftest check-headline
  merge-guard-selftest check-main-selftest check-pr-target check-pr-body
)

# 不进的，以及为什么。理由必须能当场验证，不写「以后再说」。
declare -A SKIP=(
  [clippy]="要编整个 workspace，本机按 300s 预算给；留给 CI 的独立 job，别在本地占这一分钟"
  [check-policy]="要 cargo run 编出 CLI 才能 dump 政策再逐字节比，编译成本同 clippy；just check 与 CI 都在跑它"
  [deny]="要联网拉 RustSec advisory 库，国内直连会挂在 HTTP2 framing；CI 里跑"
  [proofs]="要 Lean 4 内核（~/.elan），Windows / 服务器都不保证有，缺了是 exit 2 不是绿"
  [check-rule-parity]="同样要 lake 与 Lean 内核；没有 Lean 时它 exit 2，不是通过（CI 有独立 lean job）"
  [gate-negative]="靠 tar 与 sed 的细节做破坏性用例；macOS 的 ._ 影子条目与 Linux 行为不同，先只在 CI 里跑"
  [verify-package-selftest]="同上要 tar；打包/解包在 macOS 与 Linux 上文件数就不一样"
  [offline-selftest]="靠 unshare/网络命名空间断网，macOS 没有，三平台行为不可比"
  [wasm-offline-selftest]="要 wasm32-unknown-unknown target 与模型缓存，新环境得先装一轮"
  [og-check]="要无头 Chrome；本机由 just check 跑，CI 在视觉 job 里跑，子集里不再多开一档"
  [ui-zoom]="要无头 Chrome 与构建好的 dist（just web），三平台都能跑但不在子集里重复建一遍前端"
  [ui-theme]="同上：要无头 Chrome、构建好的 dist 与 axe 缓存，同一理由不进子集"
  [ui-print]="要无头 Chrome、构建好的 dist 与 poppler，还要逐页渲染灰度，同一理由不进子集"
  [ui-geom]="同上：要无头 Chrome 与构建好的 dist；基线在仓库里，量不出盒模型就没法比"
  [verify-ui]="同上：41 条真实入口要无头 Chrome 逐条点，前提是先 just web 构建"
  [verify-ui-keys]="同上：纯键盘走查要无头 Chrome 与构建好的 dist"
  [web-budget]="判的是构建产物（wasm / CSS 的 gzip 体积），子集里没有 dist 就没有可量的东西"
  [web-coverage]="要 cargo-llvm-cov 并整轮重编 assay-web（llvm 插桩），子集里跑会把它变成分钟级；CI 的 coverage job 跑同一条命令"
)

# 从 Justfile 读门禁清单。与 gate-negative / check-invariants 同一份来源。
justfile_gates() {
  python3 - "$ROOT/Justfile" <<'PY'
import re
import sys

text = open(sys.argv[1], encoding="utf-8").read()
m = re.search(r'^gates[ \t]*:=[ \t]*"([^"]+)"', text, re.M)
if not m:
    sys.exit("Justfile 里找不到 gates := \"...\"")
print("\n".join(m.group(1).split()))
PY
}

# 归类结果：0 = 全部有归属，2 = 有遗漏。**纯判断**，好让 --selftest 直接喂假清单。
classify() {
  local missing=0 g
  for g in "$@"; do
    if [[ -n "${SKIP[$g]:-}" ]]; then
      continue
    fi
    local hit=0 a
    for a in "${ALLOW[@]}"; do
      [[ "$a" == "$g" ]] && hit=1 && break
    done
    if [[ $hit -eq 0 ]]; then
      printf '未归类：%s —— 新门禁必须表态：进子集（ALLOW）还是写明理由跳过（SKIP）\n' "$g" >&2
      missing=1
    fi
  done
  return $((missing))
}

# 清单里的名字必须真的在 `gates` 里：写错或已被删掉的名字，会让子集悄悄少跑一道。
check_registry() {
  local g bad=0
  for g in "${ALLOW[@]}" "${!SKIP[@]}"; do
    if ! grep -qx "$g" <<<"$1"; then
      printf '清单里的 %s 不在 Justfile 的 gates 里（改了名或被删了）\n' "$g" >&2
      bad=1
    fi
  done
  return $bad
}

list() {
  local gates="$1" g
  printf '子集（%d 道）：\n' "${#ALLOW[@]}"
  for g in "${ALLOW[@]}"; do printf '  ✓ %s\n' "$g"; done
  printf '跳过（%d 道，各有理由）：\n' "${#SKIP[@]}"
  for g in "${!SKIP[@]}"; do printf '  · %s —— %s\n' "$g" "${SKIP[$g]}"; done
  printf '清单外：\n'
  for g in $gates; do
    if [[ -n "${SKIP[$g]:-}" ]]; then
      continue
    fi
    local hit=0 a
    for a in "${ALLOW[@]}"; do
      if [[ "$a" == "$g" ]]; then
        hit=1
        break
      fi
    done
    if [[ $hit -eq 0 ]]; then
      printf '  ! %s（未归类）\n' "$g"
    fi
  done
  return 0
}

selftest() {
  local rc=0
  # 正向：两道都归类了 → 0
  if ! classify typos test; then
    echo "✗ 已归类的门禁被判成未归类" >&2
    rc=1
  fi
  # 负向：冒出一道没归类的 → 必须非 0
  if classify typos 一个新门禁 2>/dev/null; then
    echo "✗ 未归类的门禁没有报错" >&2
    rc=1
  fi
  # 负向：清单里写了一个 gates 里不存在的名字 → 必须非 0
  if check_registry "typos test" 2>/dev/null; then
    echo "✗ 清单里的幽灵名字没有被发现" >&2
    rc=1
  fi
  if [[ $rc -eq 0 ]]; then
    echo "check-local 自测通过：未归类会红、幽灵名字会红、已归类放行"
  fi
  return $rc
}

main() {
  local gates
  gates="$(justfile_gates)"

  case "${1:-}" in
    --selftest) selftest; return $? ;;
    --list) list "$gates"; return $? ;;
    --dry-run)
      classify $gates
      check_registry "$gates"
      local g
      for g in "${ALLOW[@]}"; do printf 'just %s\n' "$g"; done
      return 0
      ;;
    "") ;;
    *) echo "未知参数：$1（可用 --list / --dry-run / --selftest）" >&2; return 2 ;;
  esac

  classify $gates
  check_registry "$gates"

  printf '跨平台子集：%d 道（跳过 %d 道，理由见 --list）\n' "${#ALLOW[@]}" "${#SKIP[@]}"
  local g t0 rc=0
  for g in "${ALLOW[@]}"; do
    t0=$SECONDS
    if just "$g"; then
      printf '  ✓ %-26s %3ds\n' "$g" "$((SECONDS - t0))"
    else
      printf '  ✗ %-26s %3ds\n' "$g" "$((SECONDS - t0))" >&2
      rc=1
      break
    fi
  done
  if [[ $rc -eq 0 ]]; then
    printf '子集全绿（%d 道）。完整门禁用 just check；被跳过的 %d 道靠 CI。\n' \
      "${#ALLOW[@]}" "${#SKIP[@]}"
  fi
  return $rc
}

main "$@"
