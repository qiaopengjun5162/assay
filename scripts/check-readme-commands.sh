#!/usr/bin/env bash
# README 命令实跑门禁：README 里标成 bash 的代码块，逐条判断「能不能在门禁里真跑」。
#
# 为什么需要它：README 的三条命令是陌生人第一次接触的全部；跑不通就没人继续。
# 光有散文承诺不够——必须有一条命令能证明「README 写的命令真的还能跑」。
#
# 做法：
#   ① 只抽 ```bash / ```sh / ```shell 代码块。纯示例输出、目录树、HTTP 路径块不跑。
#   ② 能离线、能在临时目录跑的，真跑；跑不通就退出 1。
#   ③ 需要真实网络 / 下载包 / 全量 12 分钟 / LLM key / 会写正式产物的，进显式 SKIP
#      清单，逐条打印理由——不静默跳过，也不把 SKIP 说成通过。
#   ④ 所有产物写进 mktemp -d 的沙箱，并用 --out 重定向，绝不覆盖仓库里的
#      out-full/、out-hzdata-20261204/、web/data.json 等正式产物。
#   ⑤ 至少一条 assay 命令必须真跑通；若 README 里一条能跑的都不剩，直接报错，
#      拒绝「0 条通过 = 通过」这种假绿。
#
# 用法：
#   ./scripts/check-readme-commands.sh             # 默认：只打印结论行
#   ./scripts/check-readme-commands.sh --verbose   # 每条命令的完整输出
#   ./scripts/check-readme-commands.sh --selftest  # 造一份写错的 README，证明会红
#
# 退出码：0 = 能跑的 README 命令全过；1 = 有命令失败 / 自测失败；
#         2 = 环境问题（缺 README、缺二进制且构建失败、缺 python3）。
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SCRIPT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/$(basename "${BASH_SOURCE[0]}")"
BIN="$ROOT/target/release/assay"
README_PATH="${ASSAY_README:-$ROOT/README.md}"

VERBOSE=0
SELFTEST=0
for arg in "$@"; do
  case "$arg" in
    --verbose) VERBOSE=1 ;;
    --selftest) SELFTEST=1 ;;
    -h | --help)
      sed -n '2,23p' "$0" | sed 's/^# \{0,1\}//'
      exit 0
      ;;
    *)
      echo "未知参数：$arg（只支持 --verbose / --selftest / --help）" >&2
      exit 2
      ;;
  esac
done

# ── 抽出 README 里可执行的 shell 代码块 ──────────────────────────────
# 输出 TSV：块号 <TAB> README 行号 <TAB> 命令。
# 只认 bash/sh/shell 围栏；注释行与空行不算命令；行尾注释去掉。
extract_commands() {
  python3 - "$README_PATH" <<'PY'
import re
import sys

path = sys.argv[1]
with open(path, encoding="utf-8") as fh:
    lines = fh.read().splitlines()

in_fence = False
lang = ""
block = 0

for lineno, raw in enumerate(lines, 1):
    fence = re.match(r"^\s*```\s*([A-Za-z0-9_+-]*)\s*$", raw)
    if fence:
        if not in_fence:
            in_fence = True
            lang = fence.group(1).lower()
            if lang in ("bash", "sh", "shell"):
                block += 1
        else:
            in_fence = False
            lang = ""
        continue
    if not in_fence or lang not in ("bash", "sh", "shell"):
        continue
    cmd = raw.strip()
    if not cmd or cmd.startswith("#"):
        continue
    # 去掉行尾注释。README 里 # 只出现在注释中（URL 与引号内没有 #），
    # 因此「空白 + #」足矣；保守起见不处理无空白紧贴的 #。
    cmd = re.sub(r"\s+#.*$", "", cmd).rstrip()
    if cmd:
        print(f"{block}\t{lineno}\t{cmd}")
PY
}

# ── 单条命令的裁决 ──────────────────────────────────────────────────
# 结果写进三个全局变量：DEC_ACTION=run|skip，DEC_REASON=跳过理由，DEC_EXEC=实际执行的命令。
decide() {
  local cmd="$1"
  DEC_ACTION="skip"
  DEC_REASON=""
  DEC_EXEC="$cmd"

  case "$cmd" in
    # README 用 releases 下载的二进制复核；本仓库没有下载包，等价替换成本地构建的
    # 同一个二进制，参数逐字不变。这不是 SKIP：verify-* 是快命令，必须真跑。
    *"~/Downloads/assay verify-evidence"*)
      DEC_ACTION="run"
      DEC_EXEC="$(printf '%s' "$cmd" | sed "s#^~/Downloads/assay#$BIN#")"
      DEC_REASON="等价替换：下载的二进制 → 本地构建的 assay，参数不变"
      ;;
    *"~/Downloads/assay verify-reports"*)
      DEC_ACTION="run"
      DEC_EXEC="$(printf '%s' "$cmd" | sed "s#^~/Downloads/assay#$BIN#")"
      DEC_REASON="等价替换：下载的二进制 → 本地构建的 assay，参数不变"
      ;;
    # releases 压缩包：README 明说要在下载目录跑，仓库里没有这个包。
    "shasum -a 256 -c assay-macos-arm64.tar.gz.sha256" | "tar xzf assay-macos-arm64.tar.gz")
      DEC_REASON="需要从 releases 下载的 macOS 压缩包（仓库不含，下载需外网）"
      ;;
    # 审计包：dist/ 不入库。本地有包就在临时目录解压并校验 MANIFEST；
    # 没有包时下面会动态降级成 SKIP 并打印理由。
    "tar xzf assay-audit-"* | "shasum -a 256 -c MANIFEST.sha256")
      DEC_ACTION="run"
      DEC_REASON="在临时目录解压 dist/ 里现成的审计包并校验 MANIFEST（dist/ 不入库）"
      ;;
    # README 的尺子命令都用 --source hzdata:，要真实网络，且默认写 out-full / web/。
    # 本地 fixture 的 check 不在此列——它离线、快，落进沙箱后可以真跑。
    "./target/release/assay check "*"hzdata:"* | "assay check "*"hzdata:"*)
      DEC_REASON="需要真实网络（hzdata.coze.site）；--out 只能隔离产物、隔离不了网络"
      ;;
    "rustup target add "*)
      DEC_REASON="修改全局 Rust 工具链，不是仓库门禁该做的事"
      ;;
    "cargo install "*)
      DEC_REASON="联网安装第三方工具（trunk / nextest / deny / taplo / typos / just）"
      ;;
    "./scripts/install-git-hooks.sh"*)
      DEC_REASON="会写仓库 .git/hooks（core.hooksPath），污染工作区"
      ;;
    "just check")
      DEC_REASON="全量本地门禁（fmt/clippy/nextest/deny/lean/…），依赖多个外部工具且耗时长；已有拆分的独立门禁"
      ;;
    "just clippy-wasm")
      DEC_REASON="需要 wasm32 target 并编译 WebAssembly，耗时"
      ;;
    "just smoke")
      DEC_REASON="端到端小样本：需外网约 90 秒，写 out-smoke（README 自己标注）"
      ;;
    "just all")
      DEC_REASON="全量跑批：需外网约 14 分钟，写 out-full（README 自己标注）"
      ;;
    "just serve")
      DEC_REASON="启动常驻 HTTP 服务，门禁会挂住不退出"
      ;;
    "just audit "*)
      DEC_REASON="全量体检：需外网、约 12 分钟、写 out-full（README 自己标注不适合作门禁）"
      ;;
    "just report")
      DEC_REASON="依赖全量体检产物 out-full/items.jsonl，无法独立跑"
      ;;
    "just explain "*)
      DEC_REASON="需要 LLM key 与外网（README 自己标注）"
      ;;
    "just evidence "*)
      DEC_REASON="需外网抓取原始响应，并写证据目录"
      ;;
    "just prove "*)
      DEC_REASON="需要 Lean 4 内核与外网证据快照"
      ;;
    "just reports "*)
      DEC_REASON="依赖前序产物，并写 web/reports（正式产物）"
      ;;
    "just history" | "just history "*)
      DEC_REASON="会追加写 history/summary.json（正式产物）"
      ;;
    "just export "*)
      DEC_REASON="会写 web/data.json（正式产物）"
      ;;
    "just web")
      DEC_REASON="需要 trunk + wasm target，构建前端产物"
      ;;
    "just tamper")
      DEC_REASON="需要 Lean 内核与正式证明文件"
      ;;
    "just drift")
      DEC_REASON="需要基线与本轮 summary.json 两份正式产物"
      ;;
    "just pack "*)
      DEC_REASON="会写 dist/ 审计包（正式产物）"
      ;;
    "just "*)
      DEC_REASON="just 目标：重活 / 联网 / 写正式产物，不在 README 冒烟范围"
      ;;
    # 探针命令：要真实网络与 LLM key；块内其余行是示例输出（已被注释剥掉）。
    "assay explain --probe"* | "./target/release/assay explain --probe"*)
      DEC_REASON="需要真实网络与 LLM key；代码块里的其余行是示例输出，不是命令"
      ;;
    # 其余 assay 命令默认真跑——包括 README 未来的新命令。
    # 不认识的 assay 子命令会由 clap 拒绝、退出非 0，正好让门禁变红。
    "./target/release/assay "* | "assay "*)
      DEC_ACTION="run"
      DEC_EXEC="$(printf '%s' "$cmd" | sed "s#\./target/release/assay#$BIN#g")"
      ;;
    *)
      DEC_REASON="未识别的命令，保守跳过（有疑问就不跑，但一定打印出来）"
      ;;
  esac
}

# 把 --out 的值重定向进沙箱，避免覆盖仓库正式产物。支持 `--out X` 与 `--out=X`。
rewrite_out() {
  local cmd="$1" sandbox="$2"
  printf '%s' "$cmd" | sed -E "s#--out([[:space:]=]+)([^[:space:]]+)#--out\\1${sandbox}/\\2#g"
}

# ── 自测：造一份写错的 README，证明这条门禁真的会红 ────────────────
# 正例：合法命令必须通过（否则门禁把好命令也拦了）。
# 反例①：不存在的子命令必须让脚本退出 1。
# 反例②：一个只剩 SKIP 的 README 不能以「0 条通过」收工。
selftest() (
  set -uo pipefail
  local tmp rc=0 out code
  tmp="$(mktemp -d)"
  trap 'rm -rf "$tmp"' EXIT

  echo "README 命令实跑门禁 · 自测"

  # 正例：一条快命令 + 一条带相对 --out 的本地 fixture 命令。
  # 同时验证 --out 被改写进沙箱，仓库根不会冒出 out-selftest-keep。
  mkdir -p "$tmp/ok"
  cat >"$tmp/ok/README.md" <<'MD'
# 自测 README（合法）
```bash
./target/release/assay --help
./target/release/assay check --source fixtures/zj-open-camera.json --limit 1 --out out-selftest-keep
```
MD
  out="$(ASSAY_README="$tmp/ok/README.md" "$SCRIPT" 2>&1)"
  code=$?
  if [[ "$code" -eq 0 ]]; then
    echo "  ✓ 正例：合法命令实跑通过（rc=0）"
  else
    echo "  ✗ 正例失败（rc=$code，期望 0）——门禁把好命令也拦了" >&2
    printf '%s\n' "$out" | tail -12 | sed 's/^/      /' >&2
    rc=1
  fi
  if [[ -e "$ROOT/out-selftest-keep" ]]; then
    echo "  ✗ 正例把 --out 产物写进了仓库根：$ROOT/out-selftest-keep" >&2
    # 这是自测自己造出来的污染，清掉；正常路径下根本不会存在。
    rm -rf -- "$ROOT/out-selftest-keep"
    rc=1
  else
    echo "  ✓ 正例：--out 被重定向进临时目录，仓库根没有 out-selftest-keep"
  fi

  # 反例①：坏子命令。
  mkdir -p "$tmp/bad"
  cat >"$tmp/bad/README.md" <<'MD'
# 自测 README（故意写错子命令）
```bash
./target/release/assay definitely-not-a-real-subcommand
```
MD
  out="$(ASSAY_README="$tmp/bad/README.md" "$SCRIPT" 2>&1)"
  code=$?
  if [[ "$code" -eq 1 ]] && [[ "$out" == *"definitely-not-a-real-subcommand"* ]] && [[ "$out" == *"失败"* ]]; then
    echo "  ✓ 反例：不存在的子命令让脚本变红（rc=1，并指出是哪条）"
  else
    echo "  ✗ 反例没被拦住（rc=$code，期望 1 且输出含坏命令与「失败」）" >&2
    printf '%s\n' "$out" | tail -12 | sed 's/^/      /' >&2
    rc=1
  fi

  # 反例②：只剩 SKIP 的 README。必须拒绝「0 条通过 = 通过」。
  mkdir -p "$tmp/empty"
  cat >"$tmp/empty/README.md" <<'MD'
# 自测 README（全是慢命令）
```bash
just check
```
MD
  out="$(ASSAY_README="$tmp/empty/README.md" "$SCRIPT" 2>&1)"
  code=$?
  if [[ "$code" -eq 1 ]] && [[ "$out" == *"没有一条可实跑"* ]]; then
    echo "  ✓ 反例：README 只剩 SKIP 时拒绝假绿（rc=1）"
  else
    echo "  ✗ 只剩 SKIP 的 README 被当成通过了（rc=$code，期望 1）" >&2
    printf '%s\n' "$out" | tail -12 | sed 's/^/      /' >&2
    rc=1
  fi

  # 反例③：同一代码块里「好命令在前、坏命令在后」。
  # 门禁必须只判坏的那条，不许把前面已经跑通的行一起诬告——
  # 诬告的后果是人不再相信这块红灯，然后开始 --no-verify。
  mkdir -p "$tmp/block"
  cat >"$tmp/block/README.md" <<'MD'
# 自测 README（块内后半段写错）
```bash
./target/release/assay --help
./target/release/assay definitely-not-a-subcommand
```
MD
  out="$(ASSAY_README="$tmp/block/README.md" "$SCRIPT" 2>&1)"
  code=$?
  if [[ "$code" -eq 1 ]] \
    && [[ "$out" == *"本行 rc="* ]] \
    && [[ "$out" == *"已执行通过；同块在"* ]] \
    && [[ "$out" == *"1 通过 / 1 失败"* ]]; then
    echo "  ✓ 反例：块内后半段出错时只判坏的那条，前面跑通的行不被诬告"
  else
    echo "  ✗ 块内归因不对（rc=$code，期望 1；且需出现「本行 rc=」「已执行通过；同块在」「1 通过 / 1 失败」）" >&2
    printf '%s\n' "$out" | tail -16 | sed 's/^/      /' >&2
    rc=1
  fi

  if [[ "$rc" -ne 0 ]]; then
    echo "自测失败：这条门禁不可信。" >&2
  else
    echo "自测通过：规则会红、也不会误伤合法命令。"
  fi
  exit "$rc"
)

if [[ "$SELFTEST" -eq 1 ]]; then
  selftest
  exit $?
fi

# ── 正常模式 ────────────────────────────────────────────────────────
[[ -f "$README_PATH" ]] || { echo "缺少 $README_PATH，无法抽取 README 命令" >&2; exit 2; }
command -v python3 >/dev/null 2>&1 || { echo "缺少 python3，无法解析 README 代码块" >&2; exit 2; }

# 二进制：README 自己写「cargo build --release -p assay 后二进制在 target/release/assay」。
# 已经构建过就直接用；没有就按 README 构建。构建产物落在 target/（不入库）。
if [[ ! -x "$BIN" ]]; then
  echo "未找到 $BIN，按 README 构建：cargo build --release -p assay"
  if ! (cd "$ROOT" && cargo build --release -p assay); then
    echo "构建失败，无法验证 README 命令" >&2
    exit 2
  fi
fi

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
SANDBOX="$TMP/sandbox"
mkdir -p "$SANDBOX"
cp -R "$ROOT/fixtures" "$SANDBOX/fixtures"

# 抽命令
declare -a CMD=() CMD_LINE=() CMD_BLOCK=()
while IFS=$'\t' read -r b l c; do
  CMD+=("$c")
  CMD_LINE+=("$l")
  CMD_BLOCK+=("$b")
done < <(extract_commands)

N=${#CMD[@]}
if [[ "$N" -eq 0 ]]; then
  echo "README 里没有可执行的 bash 代码块——无法证明这些命令能跑" >&2
  exit 1
fi

max_block=0
for ((i = 0; i < N; i++)); do
  if [[ "${CMD_BLOCK[i]}" -gt "$max_block" ]]; then max_block=${CMD_BLOCK[i]}; fi
done
echo "README 命令实跑门禁"
echo "  源：$README_PATH（$N 条 bash 命令，$max_block 个代码块）"

# 首次裁决
declare -a A_ACT=() A_REASON=() A_EXEC=()
for ((i = 0; i < N; i++)); do
  decide "${CMD[i]}"
  A_ACT[i]="$DEC_ACTION"
  A_REASON[i]="$DEC_REASON"
  A_EXEC[i]="$DEC_EXEC"
done

# 审计包动态裁决：dist/ 不入库，缺包就把整块（tar + MANIFEST 依赖）降级并说明原因。
for ((i = 0; i < N; i++)); do
  [[ "${CMD[i]}" == *"assay-audit-"* ]] || continue
  arc="$(printf '%s' "${CMD[i]}" | grep -o 'assay-audit-[0-9][0-9-]*\.tar\.gz' | head -1)"
  if [[ -z "$arc" || ! -f "$ROOT/dist/$arc" ]]; then
    for ((j = 0; j < N; j++)); do
      if [[ "${CMD_BLOCK[j]}" == "${CMD_BLOCK[i]}" ]]; then
        A_ACT[j]="skip"
        A_REASON[j]="dist/ 不入库，缺少 ${arc:-审计包}，无法在临时目录验证审计包解压与 MANIFEST"
      fi
    done
  fi
done

# 若需要 web/ 下的冻结产物，复制进沙箱，绝不写仓库。
need_web=0
for ((i = 0; i < N; i++)); do
  [[ "${A_ACT[i]}" == "run" && "${CMD[i]}" == *"web/"* ]] && need_web=1
done
if [[ "$need_web" -eq 1 ]]; then
  cp -R "$ROOT/web" "$SANDBOX/web"
fi

# 预先把审计包拷进沙箱；上面已确认它存在。
for ((i = 0; i < N; i++)); do
  [[ "${A_ACT[i]}" == "run" && "${CMD[i]}" == *"assay-audit-"* ]] || continue
  arc="$(printf '%s' "${CMD[i]}" | grep -o 'assay-audit-[0-9][0-9-]*\.tar\.gz' | head -1)"
  [[ -n "$arc" && -f "$ROOT/dist/$arc" ]] && cp "$ROOT/dist/$arc" "$SANDBOX/"
done

# ── SKIP 清单：先打印，让读者知道哪几条没被验 ──────────────────────
skip_count=0
run_count=0
for ((i = 0; i < N; i++)); do
  if [[ "${A_ACT[i]}" == "skip" ]]; then skip_count=$((skip_count + 1)); else run_count=$((run_count + 1)); fi
done

echo
echo "未实跑（SKIP）——共 $skip_count 条，逐条给出理由："
for ((i = 0; i < N; i++)); do
  [[ "${A_ACT[i]}" == "skip" ]] || continue
  printf '  ✗ README:%s  %s\n' "${CMD_LINE[i]}" "${CMD[i]}"
  printf '      ↳ %s\n' "${A_REASON[i]}"
done
[[ "$skip_count" -eq 0 ]] && echo "  （无）"

# ── 真跑 README 命令 ────────────────────────────────────────────────
echo
echo "实跑 README 命令——共 $run_count 条："
readme_pass=0
readme_fail=0
# 同块前面的命令把块打断时，后面的行根本没跑——单列一类，不许算通过也不许算失败。
readme_unrun=0
declare -a BLOCK_DONE=()
for ((i = 0; i < N; i++)); do
  [[ "${A_ACT[i]}" == "run" ]] || continue
  b=${CMD_BLOCK[i]}
  [[ "${BLOCK_DONE[$b]:-0}" == "1" ]] && continue
  BLOCK_DONE[$b]=1

  # 同一代码块的可跑命令放进同一个脚本，保留 cd / 环境状态；
  # 块内被 SKIP 的命令不写进去，不影响独立的 verify 命令。
  script="$SANDBOX/block-$b.sh"
  {
    echo 'set -eo pipefail'
    for ((j = 0; j < N; j++)); do
      [[ "${CMD_BLOCK[j]}" == "$b" && "${A_ACT[j]}" == "run" ]] || continue
      # 每行前打一个只含行号的标记。`set -e` 在第一个失败处停下，
      # 于是日志里「最后一个标记」就是真正失败的那一行——
      # 没有它，一块里中途失败会把前面正确的行一起判死（诬告）。
      echo "echo __ASSAY_STEP__${CMD_LINE[j]}__"
      rewrite_out "${A_EXEC[j]}" "$SANDBOX"
      echo
    done
  } >"$script"

  log="$TMP/block-$b.log"
  (cd "$SANDBOX" && bash "$script") >"$log" 2>&1
  rc=$?
  if [[ "$rc" -eq 0 ]]; then
    for ((j = 0; j < N; j++)); do
      [[ "${CMD_BLOCK[j]}" == "$b" && "${A_ACT[j]}" == "run" ]] || continue
      note=""
      case "${CMD[j]}" in
        *"~/Downloads/assay "*) note="  （以本地构建的 assay 执行，参数不变）" ;;
        *"assay-audit-"* | "shasum -a 256 -c MANIFEST.sha256") note="  （审计包从 dist/ 暂存到临时目录）" ;;
      esac
      printf '  ✓ README:%s  %s%s\n' "${CMD_LINE[j]}" "${CMD[j]}" "$note"
      readme_pass=$((readme_pass + 1))
    done
    if [[ "$VERBOSE" -eq 1 ]]; then sed 's/^/      /' "$log"; fi
  else
    # 定位真正失败的那一行：`set -e` 在首个失败处退出，最后一个标记即元凶。
    culprit="$(grep -o '__ASSAY_STEP__[0-9][0-9]*__' "$log" | tail -1 | tr -dc '0-9')"
    if [[ -n "$culprit" ]]; then
      for ((j = 0; j < N; j++)); do
        [[ "${CMD_BLOCK[j]}" == "$b" && "${A_ACT[j]}" == "run" ]] || continue
        line="${CMD_LINE[j]}"
        if [[ "$line" -eq "$culprit" ]]; then
          printf '  ✗ README:%s  %s（本行 rc=%s）\n' "$line" "${CMD[j]}" "$rc"
          readme_fail=$((readme_fail + 1))
        elif [[ "$line" -lt "$culprit" ]]; then
          # `set -e` 保证：能走到标记 L，说明 L 之前的命令都返回了 0。
          printf '  ✓ README:%s  %s（已执行通过；同块在 README:%s 处中断）\n' \
            "$line" "${CMD[j]}" "$culprit"
          readme_pass=$((readme_pass + 1))
        else
          # 元凶后面的行根本没跑，不能算通过，也不能算失败。
          printf '  · README:%s  %s（未执行：同块在 README:%s 处已中断）\n' \
            "$line" "${CMD[j]}" "$culprit"
          readme_unrun=$((readme_unrun + 1))
        fi
      done
    else
      # 连标记都没打出来（脚本语法错等）：诚实地说整块没跑起来，不逐行栽赃。
      printf '  ✗ README 代码块 %s（整块未能执行，rc=%s）\n' "$b" "$rc"
      for ((j = 0; j < N; j++)); do
        [[ "${CMD_BLOCK[j]}" == "$b" && "${A_ACT[j]}" == "run" ]] || continue
        printf '      · README:%s  %s\n' "${CMD_LINE[j]}" "${CMD[j]}"
      done
      readme_fail=$((readme_fail + 1))
    fi
    grep -v '__ASSAY_STEP__' "$log" | sed -n '1,8p' | sed 's/^/      /'
  fi
done

# ── 探针：至少一条真的 assay 命令必须跑通 ──────────────────────────
echo
echo "assay 探针（证明二进制真的能用）："
probe_pass=0
probe_fail=0

probe_check() { # 名字 关键字 命令...
  local name="$1" needle="$2"
  shift 2
  local log="$TMP/probe-$(printf '%s' "$name" | tr ' /' '__').log" rc
  "$@" >"$log" 2>&1
  rc=$?
  if [[ "$rc" -eq 0 ]] && grep -qF -- "$needle" "$log"; then
    printf '  ✓ %s\n' "$name"
    if [[ "$VERBOSE" -eq 1 ]]; then sed 's/^/      /' "$log"; fi
    probe_pass=$((probe_pass + 1))
  else
    printf '  ✗ %s（rc=%s，期望 0 且输出含「%s」）\n' "$name" "$rc" "$needle"
    sed -n '1,8p' "$log" | sed 's/^/      /'
    probe_fail=$((probe_fail + 1))
  fi
}

probe_check "assay --help" "check" "$BIN" --help
probe_check "assay checks" "检查项" "$BIN" checks

# README 的 check 需要真实网络；这里用仓库内 fixture 走同一条 check 流水线，
# 并用相对 --out 落进沙箱，顺带证明产物隔离有效。不是冒充 README 的命令。
probe_check "assay check（本地 fixture，--out 进沙箱）" "检查项" \
  bash -c "cd '$SANDBOX' && '$BIN' check --source '$ROOT/fixtures/zj-open-camera.json' --limit 2 --out out-probe"
if [[ -f "$SANDBOX/out-probe/items.jsonl" ]]; then
  echo "  ✓ --out 产物落在沙箱：$(basename "$SANDBOX")/out-probe/items.jsonl"
  probe_pass=$((probe_pass + 1))
else
  echo "  ✗ --out 产物没有落在沙箱：$SANDBOX/out-probe/items.jsonl" >&2
  probe_fail=$((probe_fail + 1))
fi
if [[ -e "$ROOT/out-probe" ]]; then
  echo "  ✗ 探针把 out-probe 写进了仓库根——产物隔离失效" >&2
  probe_fail=$((probe_fail + 1))
fi

# ── 结论 ────────────────────────────────────────────────────────────
echo
echo "──────────────────────────────────────────────────────────"
echo "  README 实跑：$readme_pass 通过 / $readme_fail 失败 / $readme_unrun 未执行 / $skip_count 跳过"
echo "  assay 探针：$probe_pass 通过 / $probe_fail 失败"

fail_total=$((readme_fail + probe_fail))
if [[ "$fail_total" -ne 0 ]]; then
  echo "  README 里有命令跑不通，别让人照着敲。" >&2
  exit 1
fi

# 反假绿：README 若一条能跑的都不剩，不许把「0 条通过」当成通过。
if [[ "$run_count" -eq 0 ]]; then
  echo "  README 里没有一条可实跑的 assay 命令——拒绝以 0 条通过收工。" >&2
  exit 1
fi

echo "  结论：能离线实跑的 README 命令全部通过；SKIP 的条目已逐条写明原因。"
exit 0
