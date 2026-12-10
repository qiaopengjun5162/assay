#!/usr/bin/env bash
# 前端纯函数目录的行覆盖率地板（W083）。
#
# 为什么只盯 charts / format / select：这三个目录是前端的纯函数层——不碰 DOM、
# 不碰 Leptos（`check-web-layers` 守着这条边界），所以能在 native 上便宜地测完，
# 也是「前端到底有没有被自动验证过」唯一可测的窗口。视图层要靠浏览器走查兜底，
# 纯函数层没有借口：一个 `match` 少写一支、一条 early return 没人走，编译照样过，
# 页面在某个边角输入下算错，只有这类门禁看得见。没有地板时，覆盖率全靠自觉，
# 而自觉在「赶时间」面前从来不够。
#
# 为什么三个目录分开算，不合并成一个数：合并会被最大的目录平均掉。charts 有
# ~3200 行、select 有 ~1000 行，charts 掉 10 个点也只把总数拉低 7 个点，看一眼
# 分不出来是哪一块烂了。三个地板各自判定，跌哪块点哪块。
#
# ── 地板数字怎么来的 ────────────────────────────────────────────────
# 默认地板取 95：三条都低于当前实测，留 3~4 个点的余量（仍在「新加一段没测的
# 代码就红」的量级上），同时明显高于卡片要求的 90——地板若只贴 90，真掉 5 个点
# 也还是绿的。实测值**不写进本文档正文**，看每次运行的输出行；抬高地板时按输出
# 里的实测值抬。规则只有一条：**只许往上抬**，不许为了让红灯变绿而下调。
# 每条地板可用 WEB_COVERAGE_FLOOR_<目录> 覆盖（selftest 与临时排查用）。
#
# ── 测量口径 ────────────────────────────────────────────────────────
# `cargo llvm-cov nextest -p assay-web`，行覆盖（Lines），只算 crates/web/src 下
# 真实存在的源文件。作用域收在 assay-web 一个 crate 里，且逐行核对
# `crates/web/src/<路径>` 是否存在——否则复用的整仓覆盖率表里，别的 crate 的
# `select/`、`format/` 会混进分母。目录在表里一行都没有算 1（目录改名了，地板
# 清单过期，必须当场红）；有行但一行都不可计算 2（测量没跑到），不算通过：
# 空集合上的「100%」是假绿。
#
# 用法：
#   ./scripts/web-coverage.sh             # 测量 + 判定（默认地板）
#   ./scripts/web-coverage.sh --report    # 复用上次测量结果，不重跑测试
#   ./scripts/web-coverage.sh --selftest  # 负向自测：证明地板真会红
#
# 退出码：0 = 三个目录都不低于地板；1 = 有目录跌破地板（或测试没过）；
#         2 = 环境/测量问题（缺 cargo-llvm-cov、没有可复用的数据、目录量不到行）。
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

# 唯一的地板清单：目录名。每条地板从 WEB_COVERAGE_FLOOR_<大写目录> 取。
DIRS=(charts format select)
DEFAULT_FLOOR="${WEB_COVERAGE_FLOOR:-95}"

mode="run"
for arg in "$@"; do
  case "$arg" in
    --report) mode="report" ;;
    --selftest) mode="selftest" ;;
    *) echo "未知参数：$arg" >&2; exit 2 ;;
  esac
done

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
SUMMARY="$WORK/summary.txt"
TABLE="$WORK/table.txt"

floor_of() { # 目录 → 地板（按目录可覆盖；缺省用 DEFAULT_FLOOR）
  local var="WEB_COVERAGE_FLOOR_$(printf '%s' "$1" | tr '[:lower:]' '[:upper:]')"
  # 整体地板每次调用时现读：`WEB_COVERAGE_FLOOR=100` 前缀在一次调用上就得生效。
  printf '%s' "${!var:-${WEB_COVERAGE_FLOOR:-$DEFAULT_FLOOR}}"
}

# 只留本 crate 真实存在的源文件行，数列 8/9 必须是整数（Lines / MissedLines）。
# 用 `crates/web/src/<路径>` 是否存在当筛子，比按路径前缀猜可靠。
#
# 报告里的文件名基准不是固定的：它取「这一轮被测文件们的公共前缀」。只测 assay-web
# 时是 `charts/a11y.rs`；判定链拆进 `assay-judge` 并成为 web 的依赖之后，judge 的文件
# 也进了报告，公共前缀退到 `crates/`，web 的行变成 `web/src/charts/a11y.rs`（换个版本
# 还可能是 `crates/web/src/...`）。拿原样名字去拼 `crates/web/src/` 必然落空，整张表会
# 被清空——而空表的报错是「测量没跑到」，指向错方向。所以先归一，再核存在。
filter_table() { # 输入表 → 清洗后的表（文件名列已归一到 crates/web/src 下的相对路径）
  # 管道最后一圈 `read` 必然失败（EOF），`set -e` 会当场把脚本带走——
  # 不兜住的话，调用处拿不到任何判定结果，只在某些行序下发作。
  awk 'NR > 2 && $8 ~ /^[0-9]+$/ && $9 ~ /^[0-9]+$/' "$1" |
    while read -r line; do
      name="${line%%[[:space:]]*}"
      # `*web/src/` 不匹配时原样返回，所以老基准（`charts/a11y.rs`）照样能用；
      # judge 的行（`judge/src/...`）不含 `web/src/`，落到存在性检查上被丢掉。
      rel="${name#*web/src/}"
      [[ -f "crates/web/src/$rel" ]] || continue
      printf '%s%s\n' "$rel" "${line#"$name"}"
    done || true
}

# 判定整张表。只看内部变量，不碰 cargo——所以 selftest 能拿假表直接考它。
# 返回 0 通过 / 1 跌破地板 / 2 数据不可判。
judge() { # 表文件
  local table="$1" dir lines missed n pct floor fail=0 bad=0 rows=0
  # 数的是数据行，不是文本行：调用方可能给的是带表头的原始表。
  rows="$(awk '$8 ~ /^[0-9]+$/ && $9 ~ /^[0-9]+$/ { r++ } END { printf "%d\n", r + 0 }' "$table")"
  if [[ "$rows" -eq 0 ]]; then
    echo "FAIL 表里一条数据行都没有：测量没跑到，或被 clean 掉了" >&2
    return 2
  fi
  echo "── 纯函数目录行覆盖 ──────────────────────"
  for dir in "${DIRS[@]}"; do
    read -r n lines missed < <(
      awk -v d="$dir" 'index($1, d "/") == 1 { l += $8; m += $9; n++ } END { printf "%d %d %d\n", n, l, m }' "$table"
    )
    floor="$(floor_of "$dir")"
    if [[ "$n" -eq 0 ]]; then
      printf '%-7s %8s（表里没有这个目录）地板 %s%%\n' "$dir" "—" "$floor"
      echo "  ❌ $dir 在覆盖率表里一行都没有：目录改名了，还是测量跑的是别的 crate？" >&2
      fail=1
      continue
    fi
    if [[ "$lines" -eq 0 ]]; then
      printf '%-7s %8s（%d 个文件，0 行）地板 %s%%\n' "$dir" "—" "$n" "$floor"
      echo "  ❌ $dir 一个可计行都没量到（只有声明？测量没跑到？）" >&2
      bad=1
      continue
    fi
    pct="$(awk -v l="$lines" -v m="$missed" 'BEGIN { printf "%.2f", (l - m) * 100 / l }')"
    printf '%-7s %7.2f%%（%5d 行，未覆盖 %d）地板 %s%%\n' "$dir" "$pct" "$lines" "$missed" "$floor"
    if awk -v p="$pct" -v f="$floor" 'BEGIN { exit !(p + 0 < f + 0) }'; then
      echo "  ❌ $dir 低于地板：$pct% < $floor%" >&2
      fail=1
    fi
  done
  if [[ "$bad" -eq 1 ]]; then return 2; fi
  [[ "$fail" -eq 0 ]] || return 1
  return 0
}

measure() {
  if ! command -v cargo-llvm-cov >/dev/null 2>&1; then
    echo "需要 cargo-llvm-cov：cargo install cargo-llvm-cov --locked" >&2
    return 2
  fi
  # 目标目录缺 CACHEDIR.TAG 时 `cargo clean` 会直接拒绝清理（「防止误删无关文件」），
  # 于是上一轮的产物原封不动地留着——接着就是增量缓存对不上的那串
  # 「failed to move dependency graph」。这个目录整体可重建，缺标记就整个删掉。
  if [[ -d target/llvm-cov-target && ! -f target/llvm-cov-target/CACHEDIR.TAG ]]; then
    echo "target/llvm-cov-target 缺 CACHEDIR.TAG，整目录重建" >&2
    rm -rf target/llvm-cov-target
  fi
  # 清掉上一轮 profraw：report 会把目录下所有 profraw 合并进来，残留会把数搞脏。
  cargo llvm-cov clean --workspace
  # 插桩构建关掉增量：cov 的 incremental 目录在中断/并发后很容易半坏，
  # 报出来是「failed to move dependency graph … No such file or directory」，
  # 看着像代码红了，其实是缓存。多花几十秒换掉这一整类假红。
  export CARGO_INCREMENTAL=0
  if command -v cargo-nextest >/dev/null 2>&1; then
    cargo llvm-cov nextest -p assay-web --all-features --no-report
  else
    cargo llvm-cov --no-report --no-fail-fast -p assay-web
  fi
}

# 跑一次测量再出表；测量失败（测试红了）就没必要判定。
collect() {
  measure || {
    echo "测量阶段失败：测试没过，覆盖率不可判（看上面的失败用例）" >&2
    return 1
  }
  cargo llvm-cov report --summary-only >"$SUMMARY"
  filter_table "$SUMMARY" >"$TABLE"
}

run_gate() {
  if [[ "$mode" == "report" ]]; then
    cargo llvm-cov report --summary-only >"$SUMMARY" 2>/dev/null || {
      echo "没有可复用的测量数据：先跑一次不带 --report 的" >&2
      exit 2
    }
    filter_table "$SUMMARY" >"$TABLE"
  else
    collect || exit 1
  fi
  judge "$TABLE" || exit $?
  echo "纯函数目录覆盖率门禁通过（地板 ${DEFAULT_FLOOR}%）。"
}

# ── 自测 ────────────────────────────────────────────────────────────
# 造的是**表**不是源码：判定逻辑（逐目录求和、边界、空集、环境）全都在假表上考，
# 最后再拿一次真实测量收口，确认「真数据 + 地板 100%」也一定红——只考假表的
# 自测，证明不了它读得懂 llvm-cov 的输出。

row() { # 文件名 行数 未覆盖行数
  local pct
  pct="$(awk -v l="$2" -v m="$3" 'BEGIN { printf "%.2f", (l - m) * 100 / l }')"
  printf '%-32s %6d %6d %8s%% %6d %6d %8s%% %6d %6d %8s%% %6d %6d -\n' \
    "$1" 0 0 "100.00" 0 0 "100.00" "$2" "$3" "$pct" 0 0
}

header() {
  printf 'Filename Regions Missed Regions Cover Functions Missed Functions Executed '
  printf 'Lines Missed Lines Cover Branches Missed Branches Cover\n'
  printf -- '----------------------------------------------------------------\n'
}

# 三行表：参数是三个目录的「行数 未覆盖」。传空串表示这个目录整行不出现。
table() { # charts_l charts_m format_l format_m select_l select_m
  header
  [[ -n "$1" ]] && row charts/bars.rs "$1" "$2"
  [[ -n "$3" ]] && row format/num.rs "$3" "$4"
  [[ -n "$5" ]] && row select/rank.rs "$5" "$6"
  return 0
}

selftest() {
  local name want log rc fails=0
  echo "===== 负向自测：拿假表考判定逻辑 ====="

  case_run() { # 名字 期望码 变量赋值（可为空） -- 表参数...
    name="$1" want="$2"
    shift 3
    log="$WORK/selftest.log"
    # 每条用例在子 shell 里跑，WEB_COVERAGE_FLOOR_* 不串到下一例。
    ( table "$@" >"$WORK/selftest.txt"; judge "$WORK/selftest.txt" ) >"$log" 2>&1 && rc=0 || rc=$?
    if [[ "$rc" -eq "$want" ]]; then
      printf '  PASS %-34s rc=%s\n' "$name" "$rc"
    else
      printf '  FAIL %-34s rc=%s（期望 %s）\n' "$name" "$rc" "$want"
      sed 's/^/       /' "$log"
      fails=$((fails + 1))
    fi
  }

  case_run "三目录 99% ≥ 地板 95" 0 -- 100 1 100 1 100 1
  case_run "charts 94% < 95，必须红" 1 -- 100 6 100 1 100 1
  case_run "charts 恰在 95% 边界（不低于）" 0 -- 100 5 100 1 100 1
  case_run "select 整目录从表里消失，必须红" 1 -- 100 1 100 1 "" ""
  case_run "format 有行但一行没覆盖" 1 -- 100 1 100 100 100 1
  case_run "format 零可计行 → 环境问题" 2 -- 100 1 0 0 100 1
  case_run "空表（只有表头）→ 环境问题" 2 -- "" "" "" "" "" ""

  # 逐目录地板：只抬 charts 一条，另两条仍在地板上。
  # 用 export 不用前缀赋值——`VAR=x table` 只作用于 table，后面的 judge 看不到。
  log="$WORK/selftest.log"
  ( export WEB_COVERAGE_FLOOR_CHARTS=100
    table 100 1 100 1 100 1 >"$WORK/selftest.txt"
    judge "$WORK/selftest.txt" ) >"$log" 2>&1 && rc=0 || rc=$?
  if [[ "$rc" -eq 1 ]]; then
    printf '  PASS %-34s rc=%s\n' "单条地板抬到 100%，必须红" "$rc"
  else
    printf '  FAIL %-34s rc=%s（期望 1）\n' "单条地板抬到 100%，必须红" "$rc"
    sed 's/^/       /' "$log"
    fails=$((fails + 1))
  fi

  # filter_table：路径基准归一。判定链拆进 judge 之后，llvm-cov 报告里 web 的行从
  # `charts/a11y.rs` 变成 `web/src/charts/a11y.rs`——两种形状都必须认成 crates/web/src
  # 下的文件，judge 的行必须被丢掉。归一后判定照旧绿。
  echo "===== filter_table：路径基准归一 ====="
  {
    header
    row "charts/bars.rs" 100 1
    row "web/src/charts/line.rs" 100 1
    row "crates/web/src/format/num.rs" 100 1
    row "web/src/select/rank.rs" 100 1
    row "judge/src/checks.rs" 100 1
  } >"$WORK/prefix.txt"
  filter_table "$WORK/prefix.txt" >"$WORK/prefix.table"
  got="$(awk '{ printf "%s ", $1 }' "$WORK/prefix.table")"
  want="charts/bars.rs charts/line.rs format/num.rs select/rank.rs "
  if [[ "$got" == "$want" ]]; then
    printf '  PASS %-34s %s\n' "两种基准都归一，judge 的行被丢" "$got"
  else
    printf '  FAIL %-34s\n       期望：%s\n       实际：%s\n' \
      "两种基准都归一，judge 的行被丢" "$want" "$got"
    fails=$((fails + 1))
  fi
  rc=0
  judge "$WORK/prefix.table" >"$WORK/prefix.log" 2>&1 || rc=$?
  if [[ "$rc" -eq 0 ]]; then
    printf '  PASS %-34s rc=%s\n' "归一后的表照常判绿" "$rc"
  else
    printf '  FAIL %-34s rc=%s（期望 0）\n' "归一后的表照常判绿" "$rc"
    sed 's/^/       /' "$WORK/prefix.log"
    fails=$((fails + 1))
  fi

  # 收口：真实测量数据。缺 llvm-cov 时明说跳过，不假装验过。
  echo "===== 真实数据：地板抬到 100% 必须红 ====="
  real_ok=1
  if ! command -v cargo-llvm-cov >/dev/null 2>&1; then
    echo "  SKIP 缺 cargo-llvm-cov，真实数据这一半没验（判定逻辑上面已逐条考过）"
    real_ok=0
  elif cargo llvm-cov report --summary-only >"$SUMMARY" 2>/dev/null && [[ -s "$SUMMARY" ]]; then
    echo "  （复用已有测量数据）"
  elif measure >/dev/null; then
    cargo llvm-cov report --summary-only >"$SUMMARY"
  else
    echo "  SKIP 测量失败，真实数据这一半没验" >&2
    real_ok=0
  fi
  if [[ "$real_ok" -eq 1 ]]; then
    filter_table "$SUMMARY" >"$TABLE"
    if [[ "$(wc -l <"$TABLE" | tr -d ' ')" -eq 0 ]]; then
      echo "  ❌ 真实表里清洗后一行不剩，自测无意义" >&2
      fails=$((fails + 1))
    else
      rc=0
      WEB_COVERAGE_FLOOR=100 judge "$TABLE" >"$WORK/real.log" 2>&1 || rc=$?
      if [[ "$rc" -eq 1 ]]; then
        grep -E '^  ❌' "$WORK/real.log" | sed 's/^/  /'
        echo "  PASS 真实数据在地板 100% 下判红"
      else
        echo "  FAIL 真实数据在地板 100% 下没红（rc=$rc）" >&2
        sed 's/^/       /' "$WORK/real.log"
        fails=$((fails + 1))
      fi
    fi
  fi

  echo "──────────────────────────────────────────"
  if [[ "$fails" -ne 0 ]]; then
    echo "❌ 负向自测失败：$fails 条用例没按预期。门禁不可信。" >&2
    exit 1
  fi
  echo "✅ 负向自测通过：跌破地板、整目录消失、零可计行、空表都会红，边界不误杀。"
  # selftest 判定本身用的是 100% 地板，退出码固定 0；真实地板另跑一次不带参数的命令。
  exit 0
}

if [[ "$mode" == "selftest" ]]; then
  selftest
fi
run_gate
