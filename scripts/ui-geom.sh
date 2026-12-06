#!/usr/bin/env bash
# 布局几何快照门禁：把每个视图关键元素的盒模型量成数字存基线，改坏一处 padding
# 也能当场判红，且不需要图像解码依赖（W006）。
#
# 为什么需要它：视觉回归不能靠人眼。`ui-shots.sh` 只回答一个问题——「390px 下会不会
# 冒出横向滚动条」，它看不见 `max-width` 从 1180 改成 1080、看不见标题字号掉了 2px、
# 看不见卡片圆角从 10 变成 0。这些都不溢出、不报错、截图也「看着差不多」，
# 正是「顺手调一下 CSS」最容易弄坏的地方。
#
# ── 量什么、不量什么（本脚本最重要的决定）────────────────────────────────
#
# 量：width / height / padding 四边 / margin 上下 / font-size / line-height /
#     border-top-width / border-top-left-radius——即**盒模型与排版尺寸**。
#
# 不量绝对位置（x / y）：榜单「往下第 8 行」在哪，由这批数据有多少条决定。
# 数据集多一条，全部 y 都变，基线得跟着改——那种门禁每周红十次，改到后来
# 没人看输出，直接 `--update` 了事。那时它保护不了任何东西。
#
# 不量 scrollHeight / documentHeight：同理，内容长度一变就变。
#
# ── 为什么用 1280 而不是 390 ─────────────────────────────────────────────
#
# 390 是 `ui-shots.sh` 的地盘（窄屏有没有溢出）。几何基线要的是**桌面布局**：
# 1180 的 max-width、六维卡片的网格列数、表格的行高，这些在 390 下全被
# media query 改写成另一套值，量到的不是同一批东西。两个脚本各管一个视口，
# 分工写在各自头部，不重叠。
#
# ── 容差与跨平台 ────────────────────────────────────────────────────────
#
# 基线在 macOS 上生成、在 Linux CI 上比对，所以只记录**由 CSS 算出来的数**：
# `max-width`、`padding`、`font-size`、数值型 `line-height` 在两种系统上逐字符一致。
# 会掺进字体度量的值（`line-height: normal`）记为 -1，而不是某个平台的实测值——
# 记实测值就是在比两套字体，不是比两套 CSS。
#
# 用法：
#   just web && bash scripts/ui-geom.sh              # 比对基线，有差异退出 1
#   bash scripts/ui-geom.sh --update                 # 重写基线（人工确认过才许提交）
#   bash scripts/ui-geom.sh --selftest               # 负向自测：证明判红有约束力
#   bash scripts/ui-geom.sh --out /tmp/geom.json     # 实测存到别处，不动基线
#
# 退出码：0 一致；1 有超容差差异；2 环境/参数问题（没构建 dist、没有 Chrome）。
#
# 探针页 `_ui-geom.html` 只在被服务的目录里短暂存在，退出即删——同源读 iframe
# 的必要条件，与 ui-shots.sh / a11y.sh / verify-ui.sh 完全同类。
set -uo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DIST="$ROOT/crates/web/dist"
BASELINE="$ROOT/crates/web/geometry-baseline.json"
DIFF="$ROOT/scripts/ui-geom-diff.py"
PROBE="_ui-geom.html"

# 桌面基准视口。改这里等于换一把尺子，必须同时重新生成基线。
VIEW_W=1280
VIEW_H=900

MODE=normal
OUT=""
TOLERANCE="0.5"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --) shift ;;
    --selftest) MODE=selftest; shift ;;
    --update) MODE=update; shift ;;
    --out)
      [[ $# -ge 2 ]] || { echo "--out 需要一个文件参数" >&2; exit 2; }
      OUT="$2"; shift 2 ;;
    --tolerance)
      [[ $# -ge 2 ]] || { echo "--tolerance 需要一个小数" >&2; exit 2; }
      TOLERANCE="$2"; shift 2 ;;
    *) echo "未识别的参数：$1（可用 --update / --selftest / --out <文件> / --tolerance <px>）" >&2; exit 2 ;;
  esac
done

# 自测是纯逻辑：不碰 dist、不碰 Chrome。门禁的第一步是证明「判红」有约束力，
# 那一步不该被「今天没构建」这种环境问题挡在外面。
if [[ "$MODE" == "selftest" ]]; then
  exec python3 "$DIFF" selftest
fi

if [[ ! -f "$DIST/index.html" ]]; then
  echo "先在 $DIST 构建前端：just web" >&2
  exit 2
fi

# 浏览器发现顺序与 ui-shots.sh / a11y.sh / verify-ui.sh 保持一致，避免四处规则分叉。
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

# ── 量哪些元素 ──────────────────────────────────────────────────────────────
# 一份清单跨所有视图量。命不中的记 count=0，这本身是条正面断言：
# 「`.deptcard` 不该出现在榜单上」。它在榜单上冒出来，说明视图渲染串了。
#
# 清单只放**结构件**（顶栏、容器、卡片、行、表格）。不放 `.hint` 这类到处都有的
# 小字：它们一条都不缺地量进来，只会让差异输出变长，不会多抓一个 bug。
SELECTORS=(
  ".topbar"
  ".brand"
  ".top-nav"
  ".wrap"
  ".board"
  ".board .row"
  ".facets"
  ".chip"
  ".detail-title"
  ".dims"
  ".dim"
  ".panel"
  ".sec-link"
  ".pass-card"
  ".deptcard"
  ".checktable"
  "footer.site"
  ".foot-scope"
)

SEL_JS=""
for s in "${SELECTORS[@]}"; do SEL_JS="$SEL_JS'$s',"; done
SEL_JS="[${SEL_JS%,}]"

# ── 哪些元素的宽度不比 ────────────────────────────────────────────────────
# 行内 / inline-flex 元素的宽度就是文字宽度。macOS 与 Linux CI 的字体度量不同，
# 同一个 `.chip` 一边 38.0px、另一边 39.6px，这不是布局改坏，是换了一台机器。
# 它们的字号、内边距、圆角照样比——那些是 CSS 写的，两边逐字符一致。
#
# 用「豁免清单」而不是「白名单」：新加元素默认按严格口径比宽度，要放松得显式
# 写在这里。反过来（默认不比、白名单才比）会让漏登记的元素静默失去保护。
WIDTH_FREE=(".chip" ".brand" ".sec-link" ".top-nav")

# 清单以逗号分隔传给 collect，存进基线 JSON——比对时读 JSON 里的这一份，
# 不在 python 里再写一遍。两份清单分叉时，一边豁免、一边严格，会量出假红。
WF_CSV="$(printf '%s,' "${WIDTH_FREE[@]}")"
WF_CSV="${WF_CSV%,}"

TMP="$(mktemp -d)"
SRV_PID=""
cleanup() {
  [[ -n "$SRV_PID" ]] && kill "$SRV_PID" 2>/dev/null
  [[ -n "$SRV_PID" ]] && wait "$SRV_PID" 2>/dev/null
  rm -f "$DIST/$PROBE"
  rm -rf "$TMP"
}
trap cleanup EXIT

# ── 探针模板 ────────────────────────────────────────────────────────────────
# 与 ui-shots.sh 同一套手法：iframe 固定尺寸装应用（同源，所以能读 contentDocument），
# 递归 setTimeout 轮询就绪标记，`<pre>` 放屏幕外只用来回传文本。
#
# 不套 requestAnimationFrame：无头 Chrome 配 --virtual-time-budget 时未必有真实
# 合成帧，rAF 回调可能永不触发，探针会一直停在 waiting。就绪标记一出现，布局
# 就已经算完了，可以直接量。
BEGIN_MARK="===GEO-BEGIN==="
END_MARK="===GEO-END==="

# 用**带引号**的 heredoc：模板里有反引号和 `$`，不带引号会被 bash 当命令替换
# 执行——第一次跑就报过 `normal: command not found`，而那一行只是 JS 注释。
# 视口值改成占位符，由 write_probe 填。
#
# `<pre>` 内容用哨兵包起来：dump-dom 把整个文档输出在一行上，而 BSD sed 的地址
# 范围 `/<pre/,/<\/pre>/` 在起止地址同处一行时会**继续往后找下一个结束地址**，
# 把 `<script>` 里的 JS 源码也当成结果。ui-shots.sh 用同样的写法，多余的行只污染
# 屏幕输出、不会让断言失败；这里 collect 是严格解析，必须干净。
# 用 awk 的开关变量截取哨兵之间的行，不依赖任何范围地址。
cat > "$TMP/probe.tmpl" <<'HTML'
<!doctype html><meta charset="utf-8"><title>layout geometry probe</title>
<style>
  html, body { margin: 0; height: 100%; overflow: hidden; }
  #f { display: block; border: 0; width: @@VIEW_W@@px; height: @@VIEW_H@@px; }
  #o { position: fixed; top: -9999px; left: 0; }
</style>
<iframe id="f" width="@@VIEW_W@@" height="@@VIEW_H@@" src="@@SRC@@"></iframe>
<pre id="o">===GEO-BEGIN===
waiting
===GEO-END===
</pre>
<script>
var f = document.getElementById('f');
var o = document.getElementById('o');
var NAME = '@@NAME@@';
var READY = '@@READY@@';
var SEL = __SEL__;
var out = [];
var tries = 0;
var MAX = 600;              // 600 × 50ms 的轮询窗口，够 1MB data.json 落地
function emit() { o.textContent = '===GEO-BEGIN===\n' + out.join('\n') + '\n===GEO-END==='; }

// px 一律取一位小数；`normal` 这类「由字体决定」的值记 -1，而不是某个平台的
// 实测值——记实测值就是在比两套字体，不是比两套 CSS。
function num(v) {
  var n = parseFloat(v);
  return isFinite(n) ? Math.round(n * 10) / 10 : -1;
}

function measure(doc, win) {
  out.push('VIEW=' + NAME);
  for (var i = 0; i < SEL.length; i++) {
    var s = SEL[i];
    var list = doc.querySelectorAll(s);
    var n = list.length;
    var el = n ? list[0] : null;
    if (!el) {
      // count=0 时尺寸全是 0：没有元素就谈不上盒子，写 -1 会被读成「未定」。
      out.push('GEO|' + s + '|0|0|0|0|0|0|0|0|0|0|0|0');
      continue;
    }
    var r = el.getBoundingClientRect();
    var cs = win.getComputedStyle(el);
    // 不量高度：高度是内容换行后的文字高度，数据集改个名它就变（见 ui-geom-diff.py
    // 头部「三条不比」）。宽度的豁免由 WIDTH_FREE 决定，但依然照量——
    // 记下来是为了看 JSON 时知道它现在多宽，只是不参与比对。
    out.push('GEO|' + s + '|' + n
      + '|' + num(r.width)
      + '|' + num(cs.fontSize) + '|' + num(cs.lineHeight)
      + '|' + num(cs.paddingTop) + '|' + num(cs.paddingRight)
      + '|' + num(cs.paddingBottom) + '|' + num(cs.paddingLeft)
      + '|' + num(cs.marginTop) + '|' + num(cs.marginBottom)
      + '|' + num(cs.borderTopWidth) + '|' + num(cs.borderTopLeftRadius));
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
  measure(doc, win);
}
f.addEventListener('load', step);
</script>
HTML

# 占位符替换：@@SEL@@ 是 JS 数组字面量，用 sed 而不是 bash 的 ${var//}——
# 替换串里有引号和方括号，参数展开会把它们当模式处理。
write_probe() { # name src ready
  sed -e "s|@@SRC@@|$2|g" -e "s|@@READY@@|$3|g" -e "s|@@NAME@@|$1|g" \
      -e "s|@@VIEW_W@@|$VIEW_W|g" -e "s|@@VIEW_H@@|$VIEW_H|g" \
      -e "s|__SEL__|$SEL_JS|g" \
      "$TMP/probe.tmpl" > "$DIST/$PROBE"
}

PORT="$(python3 -c 'import socket;s=socket.socket();s.bind(("127.0.0.1",0));print(s.getsockname()[1]);s.close()')"
python3 -m http.server "$PORT" --bind 127.0.0.1 --directory "$DIST" >"$TMP/server.log" 2>&1 &
SRV_PID=$!
for _ in $(seq 40); do
  curl -s --max-time 2 -o /dev/null "http://127.0.0.1:$PORT/index.html" && break
  sleep 0.25
done

PROBE_OUT="$TMP/probe.txt"
: > "$PROBE_OUT"

# `--disable-features=OverlayScrollbar` 与 ui-shots.sh 同一理由：macOS 的覆盖式
# 滚动条不占布局宽度，CI 的 Linux 经典滚动条占 15px。不统一，`.wrap` 的可用宽度
# 在两边不一样，量出来的盒宽会相差 15px——而那和 CSS 改坏长得一模一样。
shoot() { # view src ready
  local view="$1"
  write_probe "$view" "$2" "$3"
  "$CHROME" --headless=new --no-sandbox --disable-gpu \
    --disable-features=OverlayScrollbar \
    --virtual-time-budget=30000 --window-size="$VIEW_W,$VIEW_H" \
    --dump-dom "http://127.0.0.1:$PORT/$PROBE" 2>/dev/null \
    | sed 's/<[^>]*>//g' \
    | awk -v b="$BEGIN_MARK" -v e="$END_MARK" '$0==b{f=1;next} $0==e{f=0} f' >> "$PROBE_OUT"
}

echo "== 1280×900 逐视图量盒模型 =="
# 顺序按 shell.rs 的 Route 枚举，与 ui-shots.sh 一致。
# 就绪标记沿用 ui-shots.sh 的那一套：那些选择器已经被它验证过「页面真的渲染到这里了」，
# 换一套等于把「等得到」这件事重新赌一次。
while IFS='|' read -r v src ready; do
  [[ -z "$v" || "$v" == \#* ]] && continue
  echo "  · $v"
  shoot "$v" "$src" "$ready"
done <<'ROWS'
list|/#/|.board div.row a.rowlink
detail|/#/detail/HuZoVx_QGmxtyEgbHu_Ulw%3D%3D|.detail-title
proof|/#/proof/HuZoVx_QGmxtyEgbHu_Ulw%3D%3D|.pass-card
dept|/#/dept/%E5%AE%81%E6%B3%A2%E5%B8%82%E7%BB%9F%E8%AE%A1%E5%B1%80|.board div.row a.rowlink
depts|/#/depts|.deptcard
proofs|/#/proofs|.board div.row a.rowlink
checks|/#/checks|.checktable tbody tr
ROWS
echo

if ! grep -q '===== DONE' "$PROBE_OUT"; then
  echo "❌ 探针一条结果都没拿到，见 $TMP/server.log（浏览器可能提前退出）" >&2
  cat "$PROBE_OUT" >&2
  exit 2
fi
if grep -q '^ERROR=' "$PROBE_OUT"; then
  echo "❌ 有视图没量到：" >&2
  grep '^ERROR=' "$PROBE_OUT" >&2
  exit 2
fi

MEASURED="$TMP/measured.json"
python3 "$DIFF" collect --probe "$PROBE_OUT" --out "$MEASURED" --width-free "$WF_CSV" || exit 2

# JSON 里补上版本与视口：换了尺子却没换基线，是最容易悄悄发生的事。
# 只加两个键，`width_free` 与 `views` 原样保留——不能重新拼一个 dict 把它们丢掉。
python3 - "$MEASURED" "$VIEW_W" "$VIEW_H" <<'PY'
import json, sys
path, w, h = sys.argv[1], sys.argv[2], sys.argv[3]
data = json.load(open(path, encoding="utf-8"))
data["version"] = 1
data["viewport"] = f"{w}x{h}"
json.dump(data, open(path, "w", encoding="utf-8"), ensure_ascii=False, indent=2, sort_keys=True)
open(path, "a", encoding="utf-8").write("\n")
PY

if [[ "$MODE" == "update" ]]; then
  TARGET="${OUT:-$BASELINE}"
  cp "$MEASURED" "$TARGET"
  echo "已重写基线：$TARGET"
  echo "提交前请逐条看一眼差异——基线只在人工确认过的形态上前进。"
  exit 0
fi

TARGET="${OUT:-$MEASURED}"
if [[ "$TARGET" != "$MEASURED" ]]; then
  cp "$MEASURED" "$TARGET"
  echo "实测已存到：$TARGET"
fi

if [[ ! -f "$BASELINE" ]]; then
  echo "❌ 没有基线：$BASELINE" >&2
  echo "   第一次跑用 bash scripts/ui-geom.sh --update 生成，并随提交一起提交。" >&2
  exit 2
fi

python3 "$DIFF" diff --baseline "$BASELINE" --measured "$MEASURED" --tolerance "$TOLERANCE"
