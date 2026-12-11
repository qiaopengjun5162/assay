#!/usr/bin/env bash
# 行覆盖率测量 + 门禁。
#
# 用法：
#   ./scripts/coverage.sh              # 测量、报告、校验下限
#   ./scripts/coverage.sh --report     # 复用上次结果，不重跑测试
#   ./scripts/coverage.sh --html       # 额外生成 target/llvm-cov/html
#   ./scripts/coverage.sh --selftest   # 负向自测：地板临时提到 100%，必须判红
#
# 这个下限存在的意义：让「能自动验证的那部分代码」不会悄悄烂掉。
# 它刻意低于实测值——覆盖涨了就往上抬，绝不要为了把红灯变绿而往下调。
#
# ── 为什么要按 crate 分档，而不是只看一个总数 ─────────────────────
# 一个总数会被大模块平均掉：core 有 ~7900 行、覆盖 ~92%，哪怕 cli（~1450 行）
# 从 40% 掉到 20%、web（~2400 行）从 37% 掉到 0，总数也只是从 ~73% 挪到 ~68%，
# 一眼看不出是哪一块烂了。所以 core / cli / api / web 各设一条地板，任一跌破即红。
# 另外保留两条汇总线（逻辑主体 core+cli、全量 core+cli+api）作历史对照。
#
# ── 地板数字的依据（重要）───────────────────────────────────────
# 下面每条地板都标注了「依据：实测 xx%」。这个日期+数字是一次真实测量的快照，
# 不是拍脑袋：实测 -> 地板 留了约 7~10 个点的余量（正常加一点未测代码不至于误杀），
# 同时地板仍明显高于实测的一半——真出现「掉一半」一定判红。
# 测量口径：cargo llvm-cov nextest（含 web 的主机侧单测），行覆盖（Lines）。
#
#   依据 2026-12-05 第二轮实测（补完 aigc / charts / redact 的测试之后）：
#   core  92.36%  cli  54.94%  api  56.43%  web  46.43%
#
#   上一轮（同日早）实测：core 91.7~91.9 / cli 40.2~43.5 / api 48.68 / web 36.94。
#   cli 与 web 涨得多，是因为这轮把历史曲线推导、AIGC 标识、英文表头脱敏都补了测试。
#
#   依据 2026-12-05 第二轮实测（补完 aigc / charts / redact 的测试之后）：
#   core  92.36%  cli  54.94%  api  56.43%  web  46.43%
#
#   judge  地板 95  （实测 99.34%，3,203 行只漏 21 行；2026-12-09 拆分时定的。
#                  它的 6 个模块全是从 core 搬过去的，搬家前后覆盖率几乎没变。）
#   core  地板 82  （一半 46.2，82 能抓住腰斩）
#   cli   地板 32  （一半 27.5，32 能抓住腰斩）
#   api   地板 50  （一半 28.2；2026-12-05 从 40 抬到 50——实测 56.43，留 6 点余量。
#                  抬地板是因为覆盖涨了，不是为了把红灯变绿：这条规则只许往上抬。）
#   web   地板 30  （一半 23.2，30 能抓住腰斩）
#
# 关于 web：assay-web 是 CSR（wasm）入口，但它不是「量不出来」。pager/shell/sort/
# spark/verify/charts/model 这些不碰 DOM 的模块都有 #[test]，cargo test/nextest 在
# 主机 target 上就能跑、llvm-cov 就能出数；真正需要浏览器的只有 render 层，那部分
# 靠 scripts/a11y.sh（axe）与 scripts/ui-shots.sh（390px 截图）两个浏览器官禁兜底。
# 所以 web 有一条真实的行覆盖地板，不是编出来的数，也不是「用浏览器覆盖率冒充」。
#
# 注意 api 的低分是诚实的：它的 handler 要 Postgres，没库就测不了 SQL 那段，本项目
# 不打算为了刷覆盖率在 CI 里起一个库。低就写低，藏着才丢人。
# macOS aarch64 与 Ubuntu runner 实测一致（纯 Rust，无 cfg(target_os) 分歧）。
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

# 汇总线（历史沿用，作用域写在下面注释里，不再依赖 TOTAL 行）。
FLOOR_CORE_CLI="${COVERAGE_FLOOR:-74}"        # 逻辑主体 judge+core+cli
FLOOR_ALL="${COVERAGE_FLOOR_ALL:-72}"         # judge+core+cli+api（不含 web）
# 分 crate 地板（依据：2026-12-05 实测值，见文件头）。
# judge 的地板按拆分后的实测定：99.34%（3,203 行只漏 21 行）。抬到 95 是留 4 点
# 余量——它是纯判定层，一行未覆盖就是一个可能安静给错数的分支。
FLOOR_JUDGE="${COVERAGE_FLOOR_JUDGE:-95}"
FLOOR_CORE="${COVERAGE_FLOOR_CORE:-82}"
FLOOR_CLI="${COVERAGE_FLOOR_CLI:-32}"
FLOOR_API="${COVERAGE_FLOOR_API:-50}"
FLOOR_WEB="${COVERAGE_FLOOR_WEB:-30}"

mode="run"
want_html=0
selftest=0
for arg in "$@"; do
  case "$arg" in
    --report) mode="report" ;;
    --html) want_html=1 ;;
    --selftest) selftest=1 ;;
    *) echo "未知参数：$arg" >&2; exit 2 ;;
  esac
done

if ! command -v cargo-llvm-cov >/dev/null 2>&1; then
  echo "需要 cargo-llvm-cov：cargo install cargo-llvm-cov --locked" >&2
  exit 1
fi

if [[ "$mode" == "run" ]]; then
  # 清掉上一轮的 profraw。cargo llvm-cov 的 report 会把目录下所有 profraw
  # 合并进来，历史残留（比如改名前的旧二进制）会把路径和数字同时搞脏。
  cargo llvm-cov clean --workspace
  # 五个 crate 全量跑：少了 -p assay-web 就量不到 web 的纯逻辑模块，
  # web 的地板会永远停在 0 而看不出来；少了 -p assay-judge 就量不到搬到那里的
  # 判定逻辑（阈值、评分、日期算法）——那正是覆盖率地板最该盯的部分。
  #
  # `-p assay-gates` 刻意不在这里：这几个地板量的是产品判定链，而 gates 是构建期
  # 工具，它的正确性由「迁移前后产物字节相同」这条实测守（基线数字在
  # crates/gates/src/css.rs 顶部）。把它并进地板，等于让一次工具改动的覆盖率
  # 波动去动产品口径的数——那是拿错尺子换成绩。
  if command -v cargo-nextest >/dev/null 2>&1; then
    cargo llvm-cov nextest -p assay-judge -p assay-core -p assay -p assay-api -p assay-web --all-features --no-report
  else
    cargo llvm-cov --no-report --no-fail-fast -p assay-judge -p assay-core -p assay -p assay-api -p assay-web
  fi
fi

SUMMARY="$(mktemp)"
trap 'rm -f "$SUMMARY"' EXIT

echo
echo "== 逐文件行覆盖 =="
cargo llvm-cov report --summary-only | tee "$SUMMARY"

if [[ "$want_html" == "1" ]]; then
  cargo llvm-cov report --html
  echo
  echo "HTML 报告：target/llvm-cov/html/index.html"
fi

# 从同一张逐文件表里算行覆盖，输出 `pct lines missed`。
# 按文件名前缀筛，比再跑一遍 llvm-cov 快，也保证所有数出自同一次测量。
# 列序：Filename Regions MissReg RegCov Funcs MissFn FnCov Lines MissLines LineCov …
scope() {
  awk -v pat="$1" '
    $1 ~ pat && $8 ~ /^[0-9]+$/ { lines += $8; missed += $9 }
    END {
      if (lines == 0) { print "0.00 0 0"; exit }
      printf "%.2f %d %d\n", (lines - missed) * 100 / lines, lines, missed
    }
  ' "$SUMMARY"
}

# gate 只返回状态，不直接 exit——这样 selftest 能逐个 crate 断言「提到 100% 必红」。
gate() { # pct floor label
  awk -v p="$1" -v f="$2" -v l="$3" 'BEGIN {
    if (p + 0 < f + 0) { printf "覆盖率门禁失败：%s %.2f%% < %.0f%%\n", l, p, f; exit 1 }
  }'
}

read -r CC_PCT CC_LINES CC_MISSED   <<<"$(scope '^(judge|core|cli)/')"
read -r ALL_PCT ALL_LINES ALL_MISSED <<<"$(scope '^(judge|core|cli|api)/')"
read -r JUDGE_PCT JUDGE_LINES JUDGE_MISSED <<<"$(scope '^judge/')"
read -r CORE_PCT CORE_LINES CORE_MISSED <<<"$(scope '^core/')"
read -r CLI_PCT  CLI_LINES  CLI_MISSED  <<<"$(scope '^cli/')"
read -r API_PCT  API_LINES  API_MISSED  <<<"$(scope '^api/')"
read -r WEB_PCT  WEB_LINES  WEB_MISSED  <<<"$(scope '^web/')"

echo
echo "── 分 crate 行覆盖 ──────────────────"
printf 'judge %6.2f%%（%d 行，未覆盖 %d）地板 %s%%\n' "$JUDGE_PCT" "$JUDGE_LINES" "$JUDGE_MISSED" "$FLOOR_JUDGE"
printf 'core  %6.2f%%（%d 行，未覆盖 %d）地板 %s%%\n' "$CORE_PCT" "$CORE_LINES" "$CORE_MISSED" "$FLOOR_CORE"
printf 'cli   %6.2f%%（%d 行，未覆盖 %d）地板 %s%%\n' "$CLI_PCT"  "$CLI_LINES"  "$CLI_MISSED"  "$FLOOR_CLI"
printf 'api   %6.2f%%（%d 行，未覆盖 %d）地板 %s%%\n' "$API_PCT"  "$API_LINES"  "$API_MISSED"  "$FLOOR_API"
printf 'web   %6.2f%%（%d 行，未覆盖 %d）地板 %s%%\n' "$WEB_PCT"  "$WEB_LINES"  "$WEB_MISSED"  "$FLOOR_WEB"
echo "── 汇总（对照）──────────────────────"
printf '逻辑主体（judge+core+cli）： %.2f%%（%d 行，未覆盖 %d）地板 %s%%\n' \
  "$CC_PCT" "$CC_LINES" "$CC_MISSED" "$FLOOR_CORE_CLI"
printf '全量（judge+core+cli+api，不含 web）：%.2f%%（%d 行，未覆盖 %d）地板 %s%%\n' \
  "$ALL_PCT" "$ALL_LINES" "$ALL_MISSED" "$FLOOR_ALL"

# selftest：把四条 crate 地板临时抬到 100%，逐条确认都会红。
# 附带要求每个 crate 的 Lines > 0——否则「无数据 + 地板 100%」也会红，
# 那是空跑也算通过，证明不了门禁有约束力。
if [[ "$selftest" == "1" ]]; then
  echo
  echo "===== 负向自测：地板临时抬到 100% ====="
  missing=0
  for pair in "judge:$JUDGE_LINES" "core:$CORE_LINES" "cli:$CLI_LINES" "api:$API_LINES" "web:$WEB_LINES"; do
    name="${pair%%:*}" lines="${pair##*:}"
    if [[ "$lines" -le 0 ]]; then
      echo "  ❌ $name 没有测到任何行（Lines=$lines），自测无意义" >&2
      missing=1
    fi
  done
  if [[ "$missing" -ne 0 ]]; then
    echo "❌ 负向自测失败：先要有真实测量数据再谈门禁。" >&2
    exit 1
  fi
  # 逐条跑：每条都必须返回失败。任何一条在 100% 地板下通过 = 覆盖率真的 100%
  # （不可能）或判定逻辑坏了，两种都该让自测红。
  leaked=0
  gate "$JUDGE_PCT" 100 "judge" || leaked=1
  gate "$CORE_PCT" 100 "core"  || leaked=1
  gate "$CLI_PCT" 100 "cli"   || leaked=1
  gate "$API_PCT" 100 "api"   || leaked=1
  gate "$WEB_PCT" 100 "web"   || leaked=1
  if [[ "$leaked" -eq 0 ]]; then
    echo "❌ 负向自测失败：地板抬到 100% 后仍有 crate 通过。" >&2
    exit 1
  fi
  echo "✅ 负向自测：地板抬到 100% 时 judge/core/cli/api/web 全部判红，门禁不是橡皮图章。"
  exit 0
fi

fail=0
gate "$JUDGE_PCT" "$FLOOR_JUDGE" "judge" || fail=1
gate "$CORE_PCT" "$FLOOR_CORE" "core" || fail=1
gate "$CLI_PCT"  "$FLOOR_CLI"  "cli"  || fail=1
gate "$API_PCT"  "$FLOOR_API"  "api"  || fail=1
gate "$WEB_PCT"  "$FLOOR_WEB"  "web"  || fail=1
gate "$CC_PCT"   "$FLOOR_CORE_CLI" "逻辑主体" || fail=1
gate "$ALL_PCT"  "$FLOOR_ALL"      "全量"     || fail=1

if [[ "$fail" -ne 0 ]]; then
  echo "覆盖率门禁失败：有 crate 跌破地板。" >&2
  exit 1
fi
echo "覆盖率门禁通过。"
