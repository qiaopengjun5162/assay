#!/usr/bin/env bash
# 390px 截图回归：八个视图各开一个 390×844 视口，截图 + 断言「无横向溢出」。
#
# 为什么需要它：站点第一次「看起来没有横向滚动」是人工在浏览器里拖窄看出来的。
# 那种检查只发生过一次，之后任何人改一行 CSS 都没人再验——这正是「全绿之后仍要
# 真人走一遍」的反面：能固化的人工检查就该固化成门禁。这里把「拖到 390」固化成
# 可重复的断言，并顺手留下八张截图，出问题时有图可看。
#
# 八个视图以 crates/web/src/shell.rs 的 `Route` 枚举为准（不是猜的）：
#   List / Detail / Proof / Dept / Depts / Proofs / Checks
#   → #/ · #/detail/<id> · #/proof/<id> · #/dept/<名> · #/depts · #/proofs · #/checks · #/compare
#
# 做法（复用 a11y.sh / verify-ui.sh 同一套无头 Chrome + python http.server，不引新依赖）：
#   探针页 iframe 固定 390×844，把应用装进 iframe（同源，所以能读 contentDocument），
#   轮询到该视图的标记元素出现后，量 documentElement.scrollWidth 与视口宽比较。
#   截图与 dump-dom 在同一次 Chrome 启动里完成，图就是被断言的那一帧。
#
# 用法：
#   just web && ./scripts/ui-shots.sh              # 八视图断言 + 截图到 target/ui-shots
#   ./scripts/ui-shots.sh --out /tmp/shots         # 指定截图目录
#   ./scripts/ui-shots.sh --selftest               # 负向自测：故意溢出必须判红
# 退出码：0 = 八视图均无横向溢出；1 = 有视图溢出；2 = 环境/参数问题（如没构建 dist）。
#
# 截图落盘：默认 target/ui-shots（gitignored），--out 可改。绝不写进 web/ 或仓库根。
# 探针页 _ui-shots.html 是临时文件，只存在于被服务的目录、退出即删——这是同源读取
# 的必要条件，和 a11y.sh 的 _a11y.html、verify-ui.sh 的 _ui-probe.html 完全同类。
set -uo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DIST="$ROOT/crates/web/dist"
PROBE="_ui-shots.html"
BAD="_overflowing.html"

MODE=normal
OUT=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    --) shift ;;
    --selftest) MODE=selftest; shift ;;
    --out)
      [[ $# -ge 2 ]] || { echo "--out 需要一个目录参数" >&2; exit 2; }
      OUT="$2"; shift 2 ;;
    *) echo "未识别的参数：$1（可用 --out <目录> / --selftest）" >&2; exit 2 ;;
  esac
done

if [[ "$MODE" != "selftest" && ! -f "$DIST/index.html" ]]; then
  echo "先在 $DIST 构建前端：just web" >&2
  exit 2
fi

# 浏览器发现顺序与 a11y.sh / verify-ui.sh 保持一致，避免三处规则分叉。
if [[ -z "${CHROME:-}" ]]; then
  for c in \
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
    "$(command -v google-chrome || true)" \
    "$(command -v chromium || true)" \
    "$(command -v chromium-browser || true)"; do
    [[ -n "$c" && -x "$c" ]] && CHROME="$c" && break
  done
fi
[[ -n "${CHROME:-}" ]] || { echo "没找到 Chrome/Chromium，用 CHROME=... 指定" >&2; exit 2; }

TMP="$(mktemp -d)"
SRV_PID=""
SERVE_DIR="$DIST"
cleanup() {
  [[ -n "$SRV_PID" ]] && kill "$SRV_PID" 2>/dev/null
  [[ -n "$SRV_PID" ]] && wait "$SRV_PID" 2>/dev/null
  rm -f "$SERVE_DIR/$PROBE" "$DIST/$PROBE"
  [[ "$SERVE_DIR" != "$DIST" ]] && rm -f "$SERVE_DIR/$BAD" "$SERVE_DIR/$PROBE"
  rm -rf "$TMP"
}
trap cleanup EXIT

# ── 探针模板 ────────────────────────────────────────────────────────────────
# 390×844 的 iframe，外层 overflow:hidden 保证外层不产生任何滚动条。`<pre>` 放到
# 屏幕外（top:-9999px），这样 --screenshot 截到的只有 iframe 那一帧应用画面。
#
# 为什么要「每视图一个源文件、iframe 的 src 写死在 HTML 里」：
#   之前把 iframe.src 交给 JS 赋值 + `await sleep()` 轮询，结果无头 Chrome 的虚拟
#   时钟会把 sleep 快进、iframe 的异步取数还没回来 dump 就发生了，八视图里只有最快
#   的 proofs 侥幸通过。改成 src 内联 + 递归 setTimeout 轮询后稳定命中（实测 iter=2
#   拿到）。虚拟时钟快进的是定时器，不是真实网络 IO——递归轮询让每轮之间留出真实
#   时间，数据才来得及落进 DOM。
#
# 断言阈值取 min(innerWidth, clientWidth)：
#   - innerWidth 是窗口宽（含滚动条占位）；
#   - clientWidth 是内容盒宽（不含滚动条），它才是决定「会不会冒出横向滚动条」的那个数。
# 正常情况下两者都等于 390；取 min 是为了即使将来无头 Chrome 改成占位式滚动条，
# 门禁也还是对着内容盒判断，而不是被滚动条宽度放过去。
# 1px 容差：布局会出现小数（如 389.6），scrollWidth 取整后多出 1px 是取整误差，
# 不是溢出；超过 1px 才算真溢出。
cat > "$TMP/probe.tmpl" <<'HTML'
<!doctype html><meta charset="utf-8"><title>390px overflow probe</title>
<style>
  html, body { margin: 0; height: 100%; overflow: hidden; }
  #f { display: block; border: 0; width: 390px; height: 844px; }
  #o { position: fixed; top: -9999px; left: 0; }
</style>
<iframe id="f" width="390" height="844" src="@@SRC@@"></iframe>
<pre id="o">waiting
</pre>
<script>
var f = document.getElementById('f');
var o = document.getElementById('o');
var NAME = '@@NAME@@';
var READY = '@@READY@@';
var out = [];
var tries = 0;
var MAX = 600;              // 600 × 50ms(虚拟) 的轮询窗口，够 1MB data.json 落地
function emit() { o.textContent = out.join('\n'); }
function tag(el) {
  var s = el.tagName.toLowerCase();
  if (el.id) s += '#' + el.id;
  if (el.className && typeof el.className === 'string') {
    s += '.' + el.className.trim().split(/\s+/).slice(0, 2).join('.');
  }
  return s;
}
function measure(doc, win) {
  var de = doc.documentElement;
  var sw = de.scrollWidth;
  var iw = win.innerWidth;
  var cw = de.clientWidth;
  var th = Math.min(iw, cw);
  var overflow = sw > th + 1;
  out.push('VIEW=' + NAME);
  out.push('SW=' + sw + ' IW=' + iw + ' CW=' + cw + ' THRESH=' + th);
  out.push('OVERFLOW=' + (overflow ? 1 : 0));
  if (overflow) {
    var off = [];
    var all = doc.querySelectorAll('body *');
    for (var i = 0; i < all.length; i++) {
      var r = all[i].getBoundingClientRect();
      if (r.right > th + 1 || r.left < -1) {
        off.push(tag(all[i]) + ' right=' + r.right.toFixed(1) + ' w=' + r.width.toFixed(1));
        if (off.length >= 6) break;
      }
    }
    out.push('OFFENDERS=' + (off.length ? off.join(' | ') : '(root 超宽但没找到单元素，可能是 margin/负定位)'));
  } else {
    out.push('OFFENDERS=(none)');
  }
  out.push('===== DONE');
  emit();
}
function step() {
  tries++;
  var doc, win;
  try { doc = f.contentDocument; win = f.contentWindow; } catch (e) { doc = null; }
  if (!doc) {
    if (tries < MAX) { setTimeout(step, 50); }
    else { out.push('VIEW=' + NAME, 'ERROR=iframe 文档不可读（跨域？）', '===== DONE'); emit(); }
    return;
  }
  if (!doc.querySelector(READY)) {
    if (tries < MAX) { setTimeout(step, 50); }
    else { out.push('VIEW=' + NAME, 'ERROR=标记元素 ' + READY + ' 等不到（页面没渲染出来）', '===== DONE'); emit(); }
    return;
  }
  // 直接测量，不套 requestAnimationFrame：无头 Chrome 配 --virtual-time-budget 时
  // 未必有真实合成帧，rAF 回调可能永远不触发，探针就会一直停在 waiting。
  // 此时就绪标记已经出现在 DOM 里、文档也已完成布局，可以直接量。
  measure(doc, win);
}
f.addEventListener('load', step);
</script>
HTML

# 负向自测用的「故意横向溢出」页面：一个 2000px 宽的 div。
OVERFLOW_HTML="$TMP/$BAD"
cat > "$OVERFLOW_HTML" <<'HTML'
<!doctype html><meta charset="utf-8"><title>deliberately overflowing</title>
<body style="margin:0">
<div id="too-wide" style="width:2000px;height:120px;background:#c00;color:#fff">2000px wide</div>
</body>
HTML

if [[ "$MODE" == "selftest" ]]; then
  # 自测不依赖应用：用一个只含探针 + 溢出页的临时站点，证明「判红」这一段有约束力。
  SERVE_DIR="$TMP/site"
  mkdir -p "$SERVE_DIR"
  cp "$OVERFLOW_HTML" "$SERVE_DIR/$BAD"
  OUT="$TMP/shots"
else
  OUT="${OUT:-$ROOT/target/ui-shots}"
fi
case "$OUT" in /*) ;; *) OUT="$PWD/$OUT" ;; esac
mkdir -p "$OUT"

# 按视图把占位符替换成真实的 iframe src / 就绪标记，写到被服务的目录。
write_probe() { # name src ready
  local body
  body="$(cat "$TMP/probe.tmpl")"
  body="${body//@@SRC@@/$2}"
  body="${body//@@READY@@/$3}"
  body="${body//@@NAME@@/$1}"
  printf '%s\n' "$body" > "$SERVE_DIR/$PROBE"
}

PORT="$(python3 -c 'import socket;s=socket.socket();s.bind(("127.0.0.1",0));print(s.getsockname()[1]);s.close()')"
python3 -m http.server "$PORT" --bind 127.0.0.1 --directory "$SERVE_DIR" >"$TMP/server.log" 2>&1 &
SRV_PID=$!
for _ in $(seq 40); do
  curl -s --max-time 2 -o /dev/null "http://127.0.0.1:$PORT/$PROBE" && break
  sleep 0.25
done

# 跑一个视图：一次 Chrome 同时产出 dump-dom（测量结果）与 PNG（截图）。
# 两个产物来自同一帧——截图不会和断言各看各的。
#
# `--disable-features=OverlayScrollbar` 不是随便加的：macOS 的滚动条是覆盖式的，
# 不占布局宽度（clientWidth == 390 == 100vw），而 CI 的 Linux 与真实 Windows 是经典
# 滚动条，占 15px（clientWidth == 375 但 100vw 仍是 390）。于是「用 100vw 做出的通栏
# 出血」在本地永远看不出问题，在别人机器上多出一条横向滚动条——实测过一次，见
# views/board.css 首屏那段。强制经典滚动条后，本地和 CI 量的是同一把尺子。
shoot() { # view src ready -> 打印探针输出 + SHOT 行
  local view="$1" png="$OUT/$1.png"
  write_probe "$view" "$2" "$3"
  "$CHROME" --headless=new --no-sandbox --disable-gpu \
    --disable-features=OverlayScrollbar \
    --virtual-time-budget=30000 --window-size=390,844 \
    --screenshot="$png" --dump-dom \
    "http://127.0.0.1:$PORT/$PROBE" 2>/dev/null \
    | sed -n '/<pre/,/<\/pre>/p' | sed 's/<[^>]*>//g'
  # 截图必须是 390×844：尺寸错了说明 --window-size 没生效，图不能当证据。
  if [[ -s "$png" ]] && file "$png" | grep -q '390 x 844'; then
    echo "SHOT=$png 390x844"
  else
    echo "SHOT_BAD=$png 不存在或不是 390x844"
  fi
}

if [[ "$MODE" == "selftest" ]]; then
  echo "===== 负向自测：故意溢出 2000px 的页面 ====="
  dom="$(shoot selftest "/$BAD" "body")"
  echo "$dom"
  echo
  if echo "$dom" | grep -q '^OVERFLOW=1$' \
     && echo "$dom" | grep -q '^OFFENDERS=.*too-wide' \
     && echo "$dom" | grep -q 'SHOT=.*390x844'; then
    echo "✅ 负向自测：2000px 宽的 div 被判红，门禁不是橡皮图章。"
    exit 0
  fi
  echo "❌ 负向自测失败：故意溢出的页面竟然没被判红（或截图尺寸不对）。" >&2
  exit 1
fi

# ── 夹具从数据里取，不写死某一批 ─────────────────────────────────────────────
# 部门页、详情页、证明页的地址都要带一个**这一批真有**的键：部门名、数据集 id。
# 写死成某一批的具体值，换一批数据就变成「标记元素等不到」——页面渲染的是「缺批」
# 空态，看上去像页面坏了，其实是夹具过期了（实测：dept 写死「宁波市统计局」，
# 2026-12-07 那批 500 行里没有这个部门，八视图只有它红，其余七个全绿）。
#
# 取值全部来自**将被服务的那份** data.json，和页面读的是同一个文件：
#   - 部门：`summary.byDept` 有键，且 `datasets` 里至少有一行。只有键没有行时页面
#     渲染 EMPTY 面板，同样没有 `.board`。取行数最多的那个，同数按名字排，
#     保证同一批数据每次取到同一个。
#   - 详情 / 证明：优先取预览真有样例行的行（详情页七段才齐全）；证明再要求
#     `proof` 非空——证明页的 `.pass-card` 只在有证明时才渲染。
# 取不到退出 2：夹具的输入没了是环境问题，不是「页面溢出」，两者不能混成一个红。
pick_fixtures() { # -> 第一行给人看，第二行是 DEPT<TAB>ID<TAB>PROOF_ID（已编码）
  python3 - "$SERVE_DIR/data.json" <<'PY'
import json, sys, urllib.parse

path = sys.argv[1]
try:
    with open(path, encoding='utf-8') as f:
        d = json.load(f)
except (OSError, ValueError) as e:
    sys.exit(f"读不动 {path}：{e}——ui-shots 的夹具无从取")

rows = d.get('datasets') or []
by_dept = (d.get('summary') or {}).get('byDept') or {}
per_dept = {}
for r in rows:
    k = r.get('dept')
    if k:
        per_dept[k] = per_dept.get(k, 0) + 1

depts = [k for k in by_dept if per_dept.get(k)]
if not depts:
    sys.exit("data.json 里没有『byDept 有键且 datasets 有行』的部门——部门页夹具无从取")
dept = sorted(depts, key=lambda k: (-per_dept[k], k))[0]

sampled = lambda r: (r.get('sampleRows') or 0) > 0
detail = next((r['id'] for r in rows if r.get('id') and sampled(r)), None)
proof = next((r['id'] for r in rows if r.get('id') and sampled(r) and r.get('proof')), None)
if not detail or not proof:
    sys.exit("data.json 里找不到『有样例行』的行——详情/证明页夹具无从取")

quote = lambda s: urllib.parse.quote(s, safe='')
print(f"夹具取自 data.json：部门 {dept}（{per_dept[dept]} 行）· 详情/证明 {detail}")
print('\t'.join(quote(x) for x in (dept, detail, proof)))
PY
}

if ! fixtures="$(pick_fixtures)"; then
  exit 2
fi
FIT_TSV="$(printf '%s\n' "$fixtures" | sed -n 2p)"
IFS=$'\t' read -r FIT_DEPT FIT_DETAIL FIT_PROOF <<< "$FIT_TSV"

echo "== 390×844 逐视图：无横向溢出 + 截图 =="
echo "截图目录：$OUT"
echo "$(printf '%s\n' "$fixtures" | sed -n 1p)"
echo
fail=0
# 顺序按 Route 枚举：榜单 / 详情 / 证明 / 部门 / 部门索引 / 证明索引 / 判定规则。
# 每行：视图名 | iframe src | 就绪标记选择器
# src 里的 @@DEPT@@ / @@DETAIL@@ / @@PROOF@@ 是占位符，开跑前换成这一批真有的部门名
# 与数据集 id（见上面的 pick_fixtures）——写死某一批的值，换批就会红在夹具上。
# T049 把榜单行从 a.row 拆成 div.row > a.rowlink。就绪标记用精确结构而非
# `.board .row`：后者连旧的 a.row 也能命中，结构再漂移时门禁会静默失准。
# 不用子选择器 `>`：它经过 HTML 注入会被转义成 &gt;，querySelector 认不出来。
while IFS='|' read -r v src ready; do
  [[ -z "$v" || "$v" == \#* ]] && continue
  src="${src//@@DEPT@@/$FIT_DEPT}"
  src="${src//@@DETAIL@@/$FIT_DETAIL}"
  src="${src//@@PROOF@@/$FIT_PROOF}"
  dom="$(shoot "$v" "$src" "$ready")"
  echo "── $v ──────────────────────────────"
  echo "$dom" | grep -v '^SHOT'
  shot_line="$(echo "$dom" | grep '^SHOT')"
  if [[ "$shot_line" == SHOT_BAD=* ]]; then
    echo "  ❌ 截图异常：$shot_line" >&2
    fail=1
  elif [[ -n "$shot_line" ]]; then
    echo "  $shot_line"
  fi
  if ! echo "$dom" | grep -q '===== DONE'; then
    echo "  ❌ $v 没跑完（页面没渲染出内容，或浏览器提前退出）" >&2
    fail=1
    continue
  fi
  if echo "$dom" | grep -q '^OVERFLOW=1$'; then
    echo "  ❌ $v 在 390px 下横向溢出：$(echo "$dom" | grep '^SW=') | $(echo "$dom" | grep '^OFFENDERS=')" >&2
    fail=1
  elif ! echo "$dom" | grep -q '^OVERFLOW=0$'; then
    echo "  ❌ $v 没有给出 OVERFLOW 判定：$(echo "$dom" | grep '^ERROR=' || echo '(无错误行)')" >&2
    fail=1
  fi
  echo
done <<'ROWS'
list|/#/|.board .row a.rowlink
detail|/#/detail/@@DETAIL@@|.detail-title
proof|/#/proof/@@PROOF@@|.pass-card
dept|/#/dept/@@DEPT@@|.board .row a.rowlink
depts|/#/depts|.deptcard
proofs|/#/proofs|.board .row a.rowlink
checks|/#/checks|.checktable tbody tr
# 不是 `.cmp`：根容器在数据到手前就渲染，等到的是「缺批」空态（见 ui-geom.sh 同名注释）。
compare|/#/compare|#cmp-a option
ROWS

if [[ "$fail" -ne 0 ]]; then
  echo "❌ 有视图在 390px 下横向溢出（或截图/渲染异常），见上。截图在 $OUT。" >&2
  exit 1
fi
echo "✅ 八个视图在 390×844 下均无横向溢出；截图在 $OUT。"
