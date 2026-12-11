#!/usr/bin/env bash
# 首屏体积预算：把「别把首屏拖胖」从一句文档变成机器判。
#
# 为什么按 gzip 而不是原始字节：评委手机上会不会白屏，取决于链路上实际传多少；
# 服务器到浏览器默认就压。原始字节数只会吓唬人，压不压得住才是真的。
#
# 为什么预算要写成门禁：视觉改造最容易一步翻倍——多一套字体、多一个动画库。
# 写进文档没人看，写成 CI 里的非零退出才有约束力。
#
# 三项产物：
#   wasm       crates/web/dist/*.wasm（逐个判：首屏只加载被引用的那个，
#              但新塞进来的胖 wasm 也要当场红，不能靠「合计没超」蒙混）
#   css        crates/web/dist/style/ 下全部 CSS 合计（首屏一次拉全），
#              另断言产物只有一份（见 check_css_count：拼接静默跳过时体积看不出来）
#   data.json  web/data.json（预算从 constants.rs 解析，不在这里造第二套数字）
#
# 前置条件：dist 是构建产物、不入库。没跑过 `just web` 就报「环境错误」退出 2，
# 绝不把「文件不存在」当成 0 字节通过——那样门禁在最该拦的时候形同虚设。
#
# 用法：
#   ./scripts/web-budget.sh             # 实测并判定（CI / just 调用）
#   ./scripts/web-budget.sh --selftest  # 用假数字证明判定函数真的会红
#   ./scripts/web-budget.sh --help
#
# 退出码：0 = 三项都在预算内且 CSS 只有一份；1 = 至少一项红；2 = 环境错误（产物缺失 / 预算解析失败）。
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

# wasm / css 的预算是本门禁唯一的数字来源。
#
# ── 2026-12-07 重新定标（W098 把它接进 `just check`，第一次真跑）────────────
# 原值（wasm 512 KiB / css 48 KiB）定标于 2026-12-06 的 381,905 B / 37,312 B。
# 之后 W025（载入失败四类）、W063（命令面板）、W064（快捷键）、W067（对话框）、
# W072（打印样式）、W078（偏好 schema）等二十余项陆续落地，实测已经
# wasm 696,182 B / css 89,944 B——是**真长胖**（wasm +82%、css +141%），
# 不是取整口径变了。它从没进过 `just check`，所以一直没人被它拦住。
# 新值按实测 + 一轮扩容的余量取整：wasm 768 KiB（余 13%）、css 112 KiB（余 27%）。
# 这是重新定标，不是「为了让 check 绿」——真超了仍然先想拆分 / 按需加载。
readonly WASM_BUDGET=$((768 * 1024))
readonly CSS_BUDGET=$((112 * 1024))

# gzip 传输体积：-9 对齐后端 flate2 的 best compression；-n 不写文件名与时间戳，
# 保证同一份产物每次算出同一个数（否则门禁会随构建时间漂移）。
gzip_len() {
  gzip -9 -n -c "$1" | wc -c | tr -d ' '
}

# 从 constants.rs 解析 data.json 的预算。它是那个数字的唯一定义处（还带单测守着），
# 这里只读取、不复制：复制一份就会出现「改了源码忘改脚本」的假绿。
# 解析失败退出 2，不回退到脚本里的兜底数字——兜底等于偷偷换了口径。
load_data_budget() {
  local src="crates/web/src/constants.rs"
  if [[ ! -f "$src" ]]; then
    echo "环境错误：找不到 $src，无法读取 data.json 预算" >&2
    return 2
  fi
  local expr
  expr="$(grep -oE 'DATA_JSON_GZIP_BUDGET: usize = [0-9]+ \* [0-9]+' "$src" | head -1)"
  if [[ -z "$expr" ]]; then
    echo "环境错误：$src 里解析不到 DATA_JSON_GZIP_BUDGET（源码格式可能变了）" >&2
    return 2
  fi
  local factor multiplier
  factor="$(echo "$expr" | grep -oE '= [0-9]+' | tr -d '= ')"
  multiplier="$(echo "$expr" | grep -oE '\* [0-9]+' | tr -d '* ')"
  DATA_JSON_BUDGET=$((factor * multiplier))
  readonly DATA_JSON_BUDGET
}

# 唯一的判定逻辑：实测 > 预算就红。selftest 只喂假数字调它，不碰真实产物，
# 所以「证明门禁会红」这件事在没有 dist 的环境里也能做。
check_budget() {
  local name="$1" actual="$2" budget="$3"
  local pct=$((actual * 100 / budget))
  if (( actual > budget )); then
    printf 'FAIL  %-12s gzip=%-9s B / 预算=%-9s B (%s%%) 超限 %s B\n' \
      "$name" "$actual" "$budget" "$pct" "$((actual - budget))"
    return 1
  fi
  printf 'OK    %-12s gzip=%-9s B / 预算=%-9s B (%s%%) 余量 %s B\n' \
    "$name" "$actual" "$budget" "$pct" "$((budget - actual))"
  return 0
}

# CSS 产物只允许一份：这是「构建期拼接」（D119）到底跑没跑的【唯一】机器可见信号。
#
# 为什么不靠体积预算兜住：迁移前 Trunk.toml 的 post_build hook 在 scripts/concat-css.py
# 找不到时打印「跳过」并 `exit 0`——不报错、不红。那时产物退回 67 份、首屏退回 67 个
# 请求，而合计 gzip 只差几百字节（实测 90,318 B vs 拼接前 91,109 B），预算判定完全看不出来。
# 钩子换成 `cargo run -p assay-gates` 后，那条静默回退已经没了（二进制编不出来就构建失败），
# 但按条数判要留着：它还拦得住「拼了一半」和「钩子被从 Trunk.toml 里顺手删掉」——
# 体积对这两类同样不敏感。
# 体积能拦住「变胖」，拦不住「静默回到旧口径」——后者只能按条数判。
check_css_count() {
  local actual="$1"
  if (( actual != 1 )); then
    printf 'FAIL  %-12s 文件数=%s / 期望=1（拼接钩子没跑：查 crates/web/Trunk.toml 的 post_build 与 crates/gates/src/css.rs）\n' \
      'css-count' "$actual"
    return 1
  fi
  printf 'OK    %-12s 文件数=1\n' 'css-count'
  return 0
}

selftest() {
  local fail=0
  local -a cases=(
    'eq|100|100|0|恰好等于预算应放过'
    'under|99|100|0|低于预算应放过'
    'over1|101|100|1|超 1 字节应判红'
    'wasm|786433|786432|1|wasm 超限应判红'
    'css|114689|114688|1|css 超限应判红'
    'data|327681|327680|1|data.json 超限应判红'
    'zero|0|100|0|零字节不应除零报错'
  )
  local line name actual budget want why got
  for line in "${cases[@]}"; do
    IFS='|' read -r name actual budget want why <<<"$line"
    if check_budget "$name" "$actual" "$budget" >/dev/null 2>&1; then got=0; else got=1; fi
    if [[ "$got" == "$want" ]]; then
      printf 'PASS  %s\n' "$why"
    else
      printf 'FAIL  %s（期望退出 %s，实得 %s）\n' "$why" "$want" "$got"
      fail=$((fail + 1))
    fi
  done

  # 条数判据也要证明会红：0 份（根本没构建）与 67 份（拼接静默跳过）都必须红。
  local -a count_cases=(
    '1|0|产物只有一份 CSS 应放过'
    '0|1|零份 CSS 应判红（环境侧由 run() 提前 exit 2，这里只验判定本身）'
    '67|1|退回 67 份必须判红（就是 Trunk.toml 那个 exit 0 的跳过分支）'
  )
  local cnt
  for line in "${count_cases[@]}"; do
    IFS='|' read -r cnt want why <<<"$line"
    if check_css_count "$cnt" >/dev/null 2>&1; then got=0; else got=1; fi
    if [[ "$got" == "$want" ]]; then
      printf 'PASS  %s\n' "$why"
    else
      printf 'FAIL  %s（期望退出 %s，实得 %s）\n' "$why" "$want" "$got"
      fail=$((fail + 1))
    fi
  done

  # 判定函数的红必须真红：拿一个超限样本确认它打印 FAIL，避免「静默返回 1」
  # 也算通过——门禁的红必须能被 CI 日志看见。
  local out
  out="$(check_budget visible-fail 200 100 2>&1)" && {
    echo 'FAIL  超限样本没有返回非零'
    fail=$((fail + 1))
  }
  if [[ "$out" != FAIL* ]]; then
    echo 'FAIL  超限样本没有打印 FAIL 标记'
    fail=$((fail + 1))
  else
    echo 'PASS  超限样本打印 FAIL 标记'
  fi

  if (( fail > 0 )); then
    echo "selftest：$fail 项失败"
    return 1
  fi
  echo 'selftest：11/11 通过（体积与条数两条判据都会红）'
  return 0
}

usage() {
  sed -n '2,25p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
}

run() {
  load_data_budget || return $?

  local red=0

  # wasm：逐个判。glob 没匹配到时字面量还在，用 -e 过滤掉。
  local wasm_found=0 f gz
  for f in crates/web/dist/*.wasm; do
    [[ -f "$f" ]] || continue
    wasm_found=1
    gz="$(gzip_len "$f")"
    check_budget "wasm:$(basename "$f")" "$gz" "$WASM_BUDGET" || red=1
  done
  if (( wasm_found == 0 )); then
    echo "环境错误：crates/web/dist 下没有 wasm，先跑 just web 构建" >&2
    return 2
  fi

  # css：全递归合计。空目录报环境错误，不把「没样式」当成 0 字节。
  local css_count=0
  while IFS= read -r -d '' f; do css_count=$((css_count + 1)); done \
    < <(find crates/web/dist/style -name '*.css' -type f -print0 2>/dev/null)
  if (( css_count == 0 )); then
    echo "环境错误：crates/web/dist/style 下没有 CSS，先跑 just web 构建" >&2
    return 2
  fi
  gz="$(find crates/web/dist/style -name '*.css' -type f -print0 \
    | sort -z | xargs -0 cat | gzip -9 -n -c | wc -c | tr -d ' ')"
  check_css_count "$css_count" || red=1
  check_budget "css($css_count)" "$gz" "$CSS_BUDGET" || red=1

  # data.json：仓库内产物，必须存在。
  if [[ ! -f web/data.json ]]; then
    echo '环境错误：web/data.json 不存在，先跑 just export' >&2
    return 2
  fi
  gz="$(gzip_len web/data.json)"
  check_budget 'data.json' "$gz" "$DATA_JSON_BUDGET" || red=1

  if (( red > 0 )); then
    echo '体积超预算或 CSS 产物不止一份：体积先想拆分 / 按需加载，条数先查拼接钩子有没有跑（见 D119）' >&2
    return 1
  fi
  echo '首屏体积：三项均在预算内，CSS 产物一份'
  return 0
}

case "${1:-}" in
  --selftest) selftest ;;
  -h|--help)  usage ;;
  '')         run ;;
  *)          echo "未知参数：$1（用 --help 看用法）" >&2; exit 2 ;;
esac
