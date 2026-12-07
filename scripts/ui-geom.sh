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
# ── 三档断点（W091）──────────────────────────────────────────────────────
#
# 容器查询上线后，同一个视图在 1280 / 820 / 390 下是**三套不同的布局**：列数、
# 内距、字号、显隐各走各的断点。只量 1280 等于只验了三分之一——窄屏那两套
# 恰恰是改一个 `padding` 最容易压字、最容易叠在一起的地方。
#
# 每档各有一份基线、各有一份容差，互不借用：
#
#   1280×900   容差 0.5  桌面：全量落地值都是 CSS 写死的整数，0.5 只吸收乘法取整
#   820×1180   容差 0.8  平板：网格轨道按百分比摊开，取整误差能到 0.7px
#   390×844    容差 1.0  窄屏：几乎全部是 flex / 百分比，1px 内是取整而不是改动
#
# 容差不是「宽了就随便」：窄档想再放宽，优先把那个元素加进 WIDTH_FREE（宽度本来
# 就该按文字算），而不是把整档调到 2px——那样 1px 边框的增删就再也测不出来。
#
# ── 某一档量不到时：SKIP，不判死（W091）──────────────────────────────────
#
# 有些视图 / 断点组合本来就没有可量的东西（窄屏整段收起、平板下该页还没内容）。
# 就绪标记等不到时探针发 `SKIP=<视图>|<原因>`：这一档记为跳过、计数并打印，
# 不按「元素消失」判死。但也**不是静默放过**——基线量到过、这次却跳过，仍是红；
# 基线跳过、这次量到了，也仍是红（该前进基线）。
#
# ── 容差与跨平台 ────────────────────────────────────────────────────────
#
# 基线在 macOS 上生成、在 Linux CI 上比对，所以只记录**由 CSS 算出来的数**：
# `max-width`、`padding`、`font-size`、数值型 `line-height` 在两种系统上逐字符一致。
# 会掺进字体度量的值（`line-height: normal`）记为 -1，而不是某个平台的实测值——
# 记实测值就是在比两套字体，不是比两套 CSS。
#
# 宽度里还有一处会「翻转」的噪声：经典滚动条占 15px 布局宽度，而这一页滚不滚取决于
# 内容高度——高度由字体度量决定，于是同一个 compare 页在 macOS 上刚越过视口、在 Linux
# 上刚没越过，`.wrap` 就一边 805 一边 820，其余四个结构件一起差 15。修在源样式里
# （`html { scrollbar-gutter: stable }`，见 `style/base/reset.css`），量尺不必知道这件事；
# 这里记一笔，免得下次看到五个宽度齐差 15 就去 `--update`——那只是把抖动刻进参照系。
#
# ── 基线文件（W091 起是多档容器）────────────────────────────────────────
#
# `crates/web/geometry-baseline.json` 现在是 `{"version":2,"tiers":{...}}`，
# 每档一份快照。旧的一档裸结构（顶层 views）**不会被丢掉也不会被拒**：读的时候
# 按它的 `viewport` 当 1280 一档在内存里升级，`--migrate` 把它原样搬进容器。
# 人类一条条确认过的数字，换个文件布局就丢，等于让下一次改动从零建立参照。
#
# 用法：
#   just web && bash scripts/ui-geom.sh                        # 三档全比，有差异退出 1
#   bash scripts/ui-geom.sh --tier 820                         # 只比一档
#   bash scripts/ui-geom.sh --update                           # 三档全部重写基线
#   bash scripts/ui-geom.sh --update --tier 820                # 只前进一档，其余原样
#   bash scripts/ui-geom.sh --selftest                         # 负向自测：证明判红有约束力
#   bash scripts/ui-geom.sh --migrate                          # 旧单档基线升级成容器（不量）
#   bash scripts/ui-geom.sh --out /tmp/geom                    # 实测存到别处，不动基线
#
# 退出码：0 一致；1 有超容差差异；2 环境/参数问题（没构建 dist、没有 Chrome、
# 某一档还没建基线）。
#
# 探针页 `_ui-geom.html` 只在被服务的目录里短暂存在，退出即删——同源读 iframe
# 的必要条件，与 ui-shots.sh / a11y.sh / verify-ui.sh 完全同类。
set -uo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DIST="$ROOT/crates/web/dist"
BASELINE="$ROOT/crates/web/geometry-baseline.json"
DIFF="$ROOT/scripts/ui-geom-diff.py"
PROBE="_ui-geom.html"

# 档位表：`宽|高|容差`。键就是宽度（与基线 JSON 的 tiers 键同口径）。
# 改这里等于换一把尺子，必须同时重新生成该档基线。
TIERS=(
  "1280|900|0.5"
  "820|1180|0.8"
  "390|844|1.0"
)
TIER_KEYS=()
for t in "${TIERS[@]}"; do TIER_KEYS+=("${t%%|*}"); done

MODE=normal
OUT=""
WANT_TIERS=()
TOLERANCE_OVERRIDE=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --) shift ;;
    --selftest) MODE=selftest; shift ;;
    --update) MODE=update; shift ;;
    --migrate) MODE=migrate; shift ;;
    --out)
      [[ $# -ge 2 ]] || { echo "--out 需要一个文件或目录参数" >&2; exit 2; }
      OUT="$2"; shift 2 ;;
    --tier)
      [[ $# -ge 2 ]] || { echo "--tier 需要 1280 / 820 / 390 / all" >&2; exit 2; }
      if [[ "$2" == "all" ]]; then
        WANT_TIERS=("${TIER_KEYS[@]}")
      else
        [[ " ${TIER_KEYS[*]} " == *" $2 "* ]] || {
          echo "没有档 $2（可用的：${TIER_KEYS[*]} / all）" >&2; exit 2; }
        WANT_TIERS+=("$2")
      fi
      shift 2 ;;
    --tolerance)
      [[ $# -ge 2 ]] || { echo "--tolerance 需要一个小数" >&2; exit 2; }
      TOLERANCE_OVERRIDE="$2"; shift 2 ;;
    *) echo "未识别的参数：$1（可用 --update / --migrate / --selftest / --tier <档> / --out <路径> / --tolerance <px>）" >&2; exit 2 ;;
  esac
done

[[ ${#WANT_TIERS[@]} -eq 0 ]] && WANT_TIERS=("${TIER_KEYS[@]}")
# 同一档重复 --tier 只留一个，免得量两遍、diff 两遍。
DEDUP=()
for w in "${WANT_TIERS[@]}"; do
  [[ "${DEDUP[*]:-}" == *" $w "* ]] || DEDUP+=("$w")
done
WANT_TIERS=("${DEDUP[@]}")

tier_geo() { # 档 → "宽|高|容差"
  local w="$1" t
  for t in "${TIERS[@]}"; do
    [[ "${t%%|*}" == "$w" ]] && { echo "$t"; return 0; }
  done
  return 1
}

# 自测是纯逻辑：不碰 dist、不碰 Chrome。门禁的第一步是证明「判红」有约束力，
# 那一步不该被「今天没构建」这种环境问题挡在外面。
if [[ "$MODE" == "selftest" ]]; then
  exec python3 "$DIFF" selftest
fi

# 迁移是纯数据操作：只读旧基线、写出容器，不量。旧基线不存在时什么都不做——
# 第一份基线本来就是脚本生成的容器结构。
if [[ "$MODE" == "migrate" ]]; then
  [[ -f "$BASELINE" ]] || { echo "没有基线可迁移：$BASELINE" >&2; exit 2; }
  TMPM="$(mktemp -d)"
  trap 'rm -rf "$TMPM"' EXIT
  TOL_PAIRS=""
  for t in "${TIERS[@]}"; do TOL_PAIRS="$TOL_PAIRS ${t%%|*}:${t##*|}"; done
  python3 - "$BASELINE" "$TMPM/b.json" "$DIFF" "${TOL_PAIRS# }" <<'PY' || exit 2
import importlib.util
import sys
from pathlib import Path

src, dst, diffpy = Path(sys.argv[1]), Path(sys.argv[2]), Path(sys.argv[3])
pairs = dict(p.split(":", 1) for p in sys.argv[4].split())

spec = importlib.util.spec_from_file_location("geomdiff", str(diffpy))
geomdiff = importlib.util.module_from_spec(spec)
spec.loader.exec_module(geomdiff)

tiers = geomdiff.load_baseline(src)[0]
for key, snap in tiers.items():
    # 旧基线没记过容差：按当前档位表补上，别让 diff 拿默认值猜。
    if key in pairs:
        snap.setdefault("tolerance", float(pairs[key]))
    snap.setdefault("tier", key)
    snap.setdefault("skipped", {})
geomdiff.write_json(geomdiff.wrap(tiers), dst)
print(f"迁移了 {len(tiers)} 档：{'、'.join(sorted(tiers))}")
PY
  cp "$TMPM/b.json" "$BASELINE"
  echo "已迁移：$BASELINE（旧数据原样保留在各自档，其余档待 --update 生成）"
  exit 0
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
# 一份清单跨所有视图、所有档量。命不中的记 count=0，这本身是条正面断言：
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
# 视口值改成占位符，由 write_probe 填（每档一次）。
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
var MAX = 400;              // 400 × 50ms 的轮询窗口，够 1MB data.json 落地
function emit() { o.textContent = '===GEO-BEGIN===\n' + out.join('\n') + '\n===GEO-END==='; }

// px 一律取一位小数；`normal` 这类「由字体决定」的值记 -1，而不是某个平台的
// 实测值——记实测值就是在比两套字体，不是比两套 CSS。
function num(v) {
  var n = parseFloat(v);
  return isFinite(n) ? Math.round(n * 10) / 10 : -1;
}

function measure(doc, win) {
  out.push('VIEW=' + NAME);
  // 量之前把竖向滚动条钉在「有」：经典滚动条占 15px，而「这一页要不要滚」
  // 只由内容高度与视口高度相差多少决定。compare 页实测 scrollHeight=1182、
  // 视口 1180——就差 2px；换一套字体（macOS ↔ CI 的 Linux）内容矮一点点
  // 就不滚了，`.wrap` 在 805 与 820 之间跳，与「CSS 把宽度改坏」长得一模一样。
  // 宽度该反映版式，不该反映这 2px。基线里的 805 / 375 本来也都是「有滚动条」
  // 时的值，钉住之后两个平台量的是同一件事。
  doc.documentElement.style.overflowY = 'scroll';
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

// 就绪标记等不到 → SKIP（这一档没这个视图，不判死）；文档读不到 → ERROR
// （跨域或页面整个没起来，那是环境/构建问题，必须停）。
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
    else {
      out.push('VIEW=' + NAME,
        'SKIP=' + NAME + '|就绪标记 ' + READY + ' 在 ' + Math.round(MAX * 0.05) + 's 内没出现',
        '===== DONE');
      emit();
    }
    return;
  }
  measure(doc, win);
}
f.addEventListener('load', step);
</script>
HTML

# 占位符替换：__SEL__ 是 JS 数组字面量，用 sed 而不是 bash 的 ${var//}——
# 替换串里有引号和方括号，参数展开会把它们当模式处理。
write_probe() { # name src ready w h
  sed -e "s|@@SRC@@|$2|g" -e "s|@@READY@@|$3|g" -e "s|@@NAME@@|$1|g" \
      -e "s|@@VIEW_W@@|$4|g" -e "s|@@VIEW_H@@|$5|g" \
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

# 顺序按 shell.rs 的 Route 枚举，与 ui-shots.sh 一致。
# 就绪标记沿用 ui-shots.sh 的那一套：那些选择器已经被它验证过「页面真的渲染到这里了」，
# 换一套等于把「等得到」这件事重新赌一次。
VIEW_ROWS='
list|/#/|.board .row a.rowlink
detail|/#/detail/HuZoVx_QGmxtyEgbHu_Ulw%3D%3D|.detail-title
proof|/#/proof/HuZoVx_QGmxtyEgbHu_Ulw%3D%3D|.pass-card
dept|/#/dept/%E9%87%91%E5%8D%8E%E5%B8%82%E7%94%9F%E6%80%81%E7%8E%AF%E5%A2%83%E5%B1%80|.board .row a.rowlink
depts|/#/depts|.deptcard
proofs|/#/proofs|.board .row a.rowlink
checks|/#/checks|.checktable tbody tr
compare|/#/compare|#cmp-a option
'

# compare 的就绪标记不是 `.cmp`：那个根容器在数据到手之前就渲染了（此时显示「缺批」
# 空态）。空态比完整表格短一百多像素，820 档下刚好不再需要垂直滚动条，`.wrap` 就
# 从 805 变成 820——与「CSS 把宽度改坏」长得一模一样。CI 机器慢，稳定量到空态；
# 本地机器快，稳定量到完整态，于是同一份代码本地恒绿、CI 恒红。`#cmp-a option`
# 要等历史批次解析完才出现，量到的才是这一页真正的布局。

# `--disable-features=OverlayScrollbar` 与 ui-shots.sh 同一理由：macOS 的覆盖式
# 滚动条不占布局宽度，CI 的 Linux 经典滚动条占 15px。不统一，`.wrap` 的可用宽度
# 在两边不一样，量出来的盒宽会相差 15px——而那和 CSS 改坏长得一模一样。
shoot() { # probe_out view src ready w h
  local pout="$1"
  write_probe "$2" "$3" "$4" "$5" "$6"
  "$CHROME" --headless=new --no-sandbox --disable-gpu \
    --disable-features=OverlayScrollbar \
    --virtual-time-budget=30000 --window-size="$5,$6" \
    --dump-dom "http://127.0.0.1:$PORT/$PROBE" 2>/dev/null \
    | sed 's/<[^>]*>//g' \
    | awk -v b="$BEGIN_MARK" -v e="$END_MARK" '$0==b{f=1;next} $0==e{f=0} f' >> "$pout"
}

MEASURED_ALL="$TMP/measured"
mkdir -p "$MEASURED_ALL"

RC=0
SUMMARY=""
SKIP_TOTAL=0
ERROR_HITS=0
MISSING_BASE=""

for w in "${WANT_TIERS[@]}"; do
  geo="$(tier_geo "$w")" || { echo "档 $w 不在档位表里" >&2; exit 2; }
  VIEW_W="${geo%%|*}"
  rest="${geo#*|}"
  VIEW_H="${rest%%|*}"
  TOLERANCE="${rest#*|}"
  LOOSE=""
  # 显式 --tolerance 是人工换尺子：告诉 diff 别拿基线里记的容差去卡。
  [[ -n "$TOLERANCE_OVERRIDE" ]] && TOLERANCE="$TOLERANCE_OVERRIDE" && LOOSE="--loose-tolerance"

  PROBE_OUT="$MEASURED_ALL/probe-$w.txt"
  : > "$PROBE_OUT"

  echo "== 档 ${VIEW_W}×${VIEW_H}（容差 ${TOLERANCE}px）逐视图量盒模型 =="
  while IFS='|' read -r v src ready; do
    [[ -z "$v" || "$v" == \#* ]] && continue
    echo "  · $v"
    shoot "$PROBE_OUT" "$v" "$src" "$ready" "$VIEW_W" "$VIEW_H"
  done <<< "$VIEW_ROWS"
  echo

  if ! grep -q '===== DONE' "$PROBE_OUT"; then
    echo "❌ 档 $w 探针一条结果都没拿到，见 $TMP/server.log（浏览器可能提前退出）" >&2
    cat "$PROBE_OUT" >&2
    exit 2
  fi
  if grep -q '^ERROR=' "$PROBE_OUT"; then
    echo "❌ 档 $w 有视图没量到：" >&2
    grep '^ERROR=' "$PROBE_OUT" >&2
    ERROR_HITS=1
    continue
  fi

  MEASURED="$MEASURED_ALL/geom-$w.json"
  python3 "$DIFF" collect --probe "$PROBE_OUT" --out "$MEASURED" \
    --tier "$w" --viewport "${VIEW_W}x${VIEW_H}" --tolerance "$TOLERANCE" \
    --width-free "$WF_CSV" || exit 2

  SKIPPED="$(python3 -c 'import json,sys;print(len(json.load(open(sys.argv[1]))["skipped"]))' "$MEASURED")"
  SKIP_TOTAL=$((SKIP_TOTAL + SKIPPED))
  [[ "$SKIPPED" -gt 0 ]] && echo "  ⏭  档 $w 跳过 $SKIPPED 个视图（本档没有可量的内容）" && echo

  if [[ "$MODE" == "update" ]]; then
    SUMMARY="$SUMMARY 档 $w：已写入实测\n"
    continue
  fi

  if [[ ! -f "$BASELINE" ]]; then
    echo "❌ 没有基线：$BASELINE" >&2
    echo "   第一次跑用 bash scripts/ui-geom.sh --update 生成，并随提交一起提交。" >&2
    exit 2
  fi

  python3 "$DIFF" diff --baseline "$BASELINE" --measured "$MEASURED" \
    --tolerance "$TOLERANCE" $LOOSE
  code=$?
  if [[ "$code" -eq 2 ]]; then
    MISSING_BASE="$MISSING_BASE $w"
    RC=2
  elif [[ "$code" -ne 0 ]]; then
    RC=1
  else
    SUMMARY="$SUMMARY 档 $w：一致\n"
  fi
  echo
done

if [[ "$MODE" == "update" ]]; then
  if [[ "$ERROR_HITS" -eq 1 ]]; then
    echo "❌ 有视图量不到，这次不写基线。" >&2
    exit 2
  fi
  # 只替换本次量到的档，其余档原样搬过去：`--update --tier 820` 不许把 1280 的
  # 人工确认值一起抹掉。基线在内存里先升级，落盘用临时文件再 mv，写失败不留半个文件。
  python3 - "$BASELINE" "$MEASURED_ALL" "$ROOT" "${WANT_TIERS[@]}" <<'PY' || exit 2
import importlib.util
import json
import os
import sys
from pathlib import Path

base_path, measured_dir, root = Path(sys.argv[1]), Path(sys.argv[2]), Path(sys.argv[3])
want = sys.argv[4:]

spec = importlib.util.spec_from_file_location(
    "geomdiff", str(root / "scripts" / "ui-geom-diff.py")
)
geomdiff = importlib.util.module_from_spec(spec)
spec.loader.exec_module(geomdiff)

tiers = geomdiff.load_baseline(base_path)[0] if base_path.is_file() else {}
kept = len(tiers)
for w in want:
    tiers[w] = json.loads((measured_dir / f"geom-{w}.json").read_text(encoding="utf-8"))

tmp = base_path.parent / (base_path.name + ".tmp")
geomdiff.write_json(geomdiff.wrap(tiers), tmp)
os.replace(tmp, base_path)
print(
    f"已重写基线（{len(want)} 档：{'、'.join(sorted(want))}；保留 {kept} 档）：{base_path}"
)
print("提交前请逐条看一眼差异——基线只在人工确认过的形态上前进。")
PY
  printf "%b" "$SUMMARY"
  echo "跳过视图合计：$SKIP_TOTAL"
  exit 0
fi

if [[ -n "$OUT" ]]; then
  if [[ ${#WANT_TIERS[@]} -eq 1 ]]; then
    cp "$MEASURED_ALL/geom-${WANT_TIERS[0]}.json" "$OUT"
    echo "实测已存到：$OUT"
  else
    mkdir -p "$OUT"
    cp "$MEASURED_ALL"/geom-*.json "$OUT/"
    echo "实测已存到目录：$OUT"
  fi
  echo
fi
printf "%b" "$SUMMARY"
echo "跳过视图合计：$SKIP_TOTAL（跳过是「这一档没有它」，不是通融；基线量到过就会红）"
echo
if [[ "$ERROR_HITS" -eq 1 ]]; then
  echo "❌ 有视图量不到，先修环境/构建再看几何差异。" >&2
  exit 2
fi
if [[ -n "$MISSING_BASE" ]]; then
  echo "❌ 还没建基线的档：$MISSING_BASE" >&2
  echo "   先 bash scripts/ui-geom.sh --update --tier <档>，确认后随提交一起提交。" >&2
  exit 2
fi
exit "$RC"
