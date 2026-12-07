#!/usr/bin/env bash
# 双主题矩阵门禁：八个视图 × 亮/暗两套，逐条判「对比度 / 主题生效 / 深色里还留着浅色硬编码」（W095）。
#
# 为什么需要它：深色主题上线时逐页看过一遍，之后就没人再看。主题不是「一个开关」，
# 它是**两套皮肤**——读者点下「暗」的那一帧，与亮色那一帧是同一套 DOM、同一套版式，
# 只有令牌换了。所以扫描也得扫两遍：一套里量到的对比度不能替另一套作保（深底上过 AA
# 的灰搬到亮底上可能只剩 3:1，反过来也一样），一条只在亮色下成立的令牌同样不能。
# `a11y.sh` 虽然也带两档，但它只有九个状态、且只回答「有没有 WCAG 违规」；这一道要的是
# 矩阵：**每个视图都得在两套里各自干净**，另外还要抓住两种 axe 看不见的病：
#
#   1. **主题没生效**：`data-theme` 写上了、令牌没跟着换（选择器拼错、`@media` 兜底段
#      顶掉了硬选的一档、构建时把深色块裁掉）。这时页面还是亮色的，axe 照样报 0
#      violations——扫描的是「一套皮肤」，读者以为换肤坏了，门禁却是绿的。
#   2. **深色下仍用浅色硬编码**：散落在各层的 `#fff` / `#f7f6f3`（theme-dark.css 第 5
#      节的例外表就是为它们存在的）。字还看得见（黑底黑字才看不见），只是深色页上
#      留一块白，或者一条浅到消失的线。axe 不判「这条颜色该跟着主题走」。
#
# ── 每条判据都能独立造假例（见 --selftest）────────────────────────────────
#
#   对比度    axe-core wcag2a/aa + wcag21a/aa + best-practice，violations 必须为 0；
#             另记 color-contrast 条数，好让自测对上「红在哪条判据上」。
#   主题生效  同一份 DOM 先亮后暗：`--bg / --panel / --ink / --muted / --accent` 五个令牌
#             必须整组换掉、body 的实底必须等于 `--bg`、`color-scheme` 必须跟着翻。
#             三个条件任一不成立就是 THEME_EFFECTIVE=0。
#   浅色硬编码 逐元素比对两次计算的 `color / background-color / border-top-color`：
#             深色下仍等于**某个亮色令牌值**（而该令牌的深色值不是它），就是硬编码。
#
# 只比「令牌里本来就有的颜色」，所以一条都不是口味问题：那把值抄进样式表时绕过了令牌，
# 深色主题按定义管不到它。
#
# 判据之外沿用 ui-shots 的同一条口径：每个视图、每个主题都不许横向溢出
# （documentElement.scrollWidth 超过内容盒宽，1px 容差）。
#
# ── 不做什么 ─────────────────────────────────────────────────────────────
#
# 不判字号 / 盒模型 / 重叠（ui-geom、ui-zoom 的活），不点交互（verify-ui 的活），
# 不刷新冻结产物。它只回答一个问题：两套皮肤、八个视图，有没有一处读不清、没换色、
# 或还在拿浅色的值。
#
# 用法：
#   just web && bash scripts/ui-theme.sh        # 八视图 × 两主题，退出 1 即有发现
#   bash scripts/ui-theme.sh --selftest         # 负向自测：三条判据各一个假例，必须红
#   bash scripts/ui-theme.sh --only detail      # 只跑一个视图（调配色时用）
# 退出码：0 = 十六次测量全部干净；1 = 有违规 / 主题没生效 / 有浅色硬编码；2 = 环境或参数问题。
# 探针页 `__ui-theme.html` 与 axe 副本只存在于被服务的目录、退出即删——同源读 iframe 的
# 必要条件，与 a11y.sh / ui-shots.sh / ui-zoom.sh 同类。前缀用 `__` 是刻意的：站点的
# service worker 把带 `/__` 的路径放行直连（sw.js 的探针约定），否则第二次加载起 axe
# 会被缓存优先策略接住、`<script>` 直接 onerror——同一份脚本单跑绿、连跑红就是这么来的。
set -uo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DIST="$ROOT/crates/web/dist"
PROBE="__ui-theme.html"
AXE_NAME="__axe.min.js"
AXE_CACHE="${XDG_CACHE_HOME:-$HOME/.cache}/assay-axe"
AXE_VER="4.10.2"

# 视口沿用 ui-geom / ui-zoom 的桌面基准（同一把尺子，换尺子要几个脚本一起换）。
VIEW_W=1280
VIEW_H=900

ONLY=""
MODE=normal
while [[ $# -gt 0 ]]; do
  case "$1" in
    --) shift ;;
    --selftest) MODE=selftest; shift ;;
    --only)
      [[ $# -ge 2 ]] || { echo "--only 需要一个视图名" >&2; exit 2; }
      ONLY="$2"; shift 2 ;;
    *) echo "未识别的参数：$1（可用 --selftest / --only <视图>）" >&2; exit 2 ;;
  esac
done

if [[ "$MODE" != "selftest" && ! -f "$DIST/index.html" ]]; then
  echo "先在 $DIST 构建前端：just web" >&2
  exit 2
fi

# 浏览器发现顺序与 a11y.sh / ui-shots.sh / ui-geom.sh / ui-zoom.sh 保持一致，避免五处分叉。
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

# axe-core 只下一次，缓存在本地（与 a11y.sh 同一份缓存与版本：两边量到的必须是同一把尺子）。
mkdir -p "$AXE_CACHE"
if [[ ! -s "$AXE_CACHE/axe.min.js" ]]; then
  echo "下载 axe-core $AXE_VER → $AXE_CACHE"
  curl -sSL --max-time 60 -o "$AXE_CACHE/axe.min.js" \
    "https://cdn.jsdelivr.net/npm/axe-core@$AXE_VER/axe.min.js" || true
fi
[[ -s "$AXE_CACHE/axe.min.js" ]] || { echo "取不到 axe-core：$AXE_CACHE/axe.min.js" >&2; exit 2; }

TMP="$(mktemp -d)"
SRV_PID=""
SERVE_DIR="$DIST"
cleanup() {
  [[ -n "$SRV_PID" ]] && kill "$SRV_PID" 2>/dev/null
  [[ -n "$SRV_PID" ]] && wait "$SRV_PID" 2>/dev/null
  rm -f "$DIST/$PROBE" "$DIST/$AXE_NAME"
  [[ "$SERVE_DIR" != "$DIST" ]] && rm -f "$SERVE_DIR/$PROBE" "$SERVE_DIR/$AXE_NAME"
  rm -rf "$TMP"
}
trap cleanup EXIT

# ── 探针模板 ────────────────────────────────────────────────────────────────
# iframe 固定 1280×900 装应用（同源，所以能读 contentDocument），就绪标记靠递归
# setTimeout 轮询；`<pre>` 放到屏幕外只用来回传文本。
#
# 不套 requestAnimationFrame：无头 Chrome 配 --virtual-time-budget 时未必有真实合成帧，
# rAF 可能永不触发（ui-shots.sh 头部踩过）。
#
# 结果用哨兵包住：dump-dom 把整份文档输出在一行上，BSD sed 的地址范围在起止同处一行时
# 会继续往后找，把 <script> 源码也当结果。用 awk 开关变量截取，不依赖范围地址。
BEGIN_MARK="===THEME-BEGIN==="
END_MARK="===THEME-END==="

# 带引号的 heredoc：模板里有反引号、`$` 和 `${}`，不带引号会被 bash 先展开一遍。
cat >"$TMP/probe.tmpl" <<'HTML'
<!doctype html><meta charset="utf-8"><title>theme matrix probe</title>
<style>
  html, body { margin: 0; height: 100%; overflow: hidden; }
  #f { display: block; border: 0; width: @@VIEW_W@@px; height: @@VIEW_H@@px; }
  #o { position: fixed; top: -9999px; left: 0; }
</style>
<iframe id="f" width="@@VIEW_W@@" height="@@VIEW_H@@" src="@@SRC@@"></iframe>
<pre id="o">===THEME-BEGIN===
waiting
===THEME-END===</pre>
<script>
var f = document.getElementById('f');
var o = document.getElementById('o');
var NAME = '@@NAME@@';
var READY = '@@READY@@';
var VIEW_W = @@VIEW_W@@;
// 必须整组换掉的令牌。挑的是「页面骨架」那一组：底色、面板、三级墨、强调色。
// 图表五色不在这里——它们由图表自己的调色板管，且深色下允许与亮色撞值（chart-3 就是）。
var TOKENS = ['--bg', '--panel', '--ink', '--muted', '--accent'];
// 允许「不跟着主题走」的令牌：--band-* 是常驻深底上的墨（pre / lean 块），两套同值。
var FLAT_TOKENS = ['--band', '--band-ink', '--band-ink-2'];
var out = [];
var tries = 0;
var MAX = 600;              // 600 × 50ms 的轮询窗口，够 1MB data.json 落地
var AXE = '/@@AXE_NAME@@';
function emit() { o.textContent = '===THEME-BEGIN===\n' + out.join('\n') + '\n===THEME-END==='; }

// 元素签名：标签 + 前两级类 + 文字前 16 字。类名给人看，文字给定位用。
function tag(el) {
  var s = el.tagName.toLowerCase();
  if (el.id) s += '#' + el.id;
  if (el.className && typeof el.className === 'string') {
    var cls = el.className.trim().split(/\s+/).slice(0, 2).join('.');
    if (cls) s += '.' + cls;
  }
  var t = (el.textContent || '').replace(/\s+/g, ' ').trim().slice(0, 16);
  if (t) s += '"' + t.replace(/\|/g, '/') + '"';
  return s;
}

function visible(el, win) {
  var cs = win.getComputedStyle(el);
  if (cs.display === 'none' || cs.visibility === 'hidden') return false;
  if (parseFloat(cs.opacity) === 0) return false;
  var r = el.getBoundingClientRect();
  return r.width > 0.5 && r.height > 0.5;
}

// 颜色归一成 `r,g,b`。计算值本来就是 `rgb(a, b, c)` / `rgba(...)`，令牌的原始写法是
// 十六进制——两边都得先过这一道才能比。带 alpha 的原样带上第四个分量，于是
// `rgba(255,255,255,0.06)` 不会和 `#ffffff` 混为一谈（它是叠加色，本来就该变）。
function rgb(s) {
  if (!s) return '';
  s = s.trim().toLowerCase();
  var m = s.match(/^rgba?\(([^)]+)\)$/);
  if (m) {
    var p = m[1].split(/[\s,\/]+/).filter(function (x) { return x; });
    return p.slice(0, 3).map(function (x) { return Math.round(parseFloat(x)); }).join(',')
      + (p.length > 3 && parseFloat(p[3]) < 1 ? '|' + p[3] : '');
  }
  var h = s.match(/^#([0-9a-f]{3,8})$/);
  if (h) {
    var v = h[1];
    if (v.length === 3 || v.length === 4) v = v.split('').map(function (c) { return c + c; }).join('');
    var r = parseInt(v.slice(0, 2), 16), g = parseInt(v.slice(2, 4), 16), b = parseInt(v.slice(4, 6), 16);
    if (![r, g, b].every(function (n) { return isFinite(n); })) return '';
    var a = v.length === 8 ? (parseInt(v.slice(6, 8), 16) / 255) : 1;
    return r + ',' + g + ',' + b + (a < 1 ? '|' + a.toFixed(3) : '');
  }
  return '';
}

// WCAG 相对亮度（sRGB 线性化），只给「这块底亮不亮」一个客观数。
function luminance(c) {
  var p = c.split(',').map(function (x) { return parseInt(x, 10) / 255; });
  var f = function (v) { return v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4); };
  return 0.2126 * f(p[0]) + 0.7152 * f(p[1]) + 0.0722 * f(p[2]);
}

function token(el, name) { return rgb(el.ownerDocument.defaultView.getComputedStyle(el).getPropertyValue(name)); }

// 一个主题下的快照：逐元素的三个颜色属性。元素列表只取一次（两份快照必须一一对应），
// 隐含元素（::before 网格铺层）不在里面，它由 body 实底那条判据间接管着。
function snapshot(doc, win, els) {
  var rows = [];
  for (var i = 0; i < els.length; i++) {
    var cs = win.getComputedStyle(els[i]);
    rows.push([rgb(cs.color), rgb(cs.backgroundColor), rgb(cs.borderTopColor)]);
  }
  return rows;
}

// 页面实际的实底：从 body 往上找第一个不透明的背景（body 通常是透明的，底色在 html 上）。
function solidBg(doc, win) {
  var n = doc.body;
  while (n) {
    var c = rgb(win.getComputedStyle(n).backgroundColor);
    if (c && c.indexOf('|') < 0) return c;
    n = n.parentElement;
  }
  return '';
}

function overflow(win, doc) {
  var de = doc.documentElement;
  var th = Math.min(win.innerWidth, de.clientWidth);
  return { bad: de.scrollWidth > th + 1, sw: de.scrollWidth, th: th };
}

// ── 一次主题下的全套测量 ─────────────────────────────────────────────────────
// axe 跑整套 tag（与 a11y.sh 同一份口径），contrast 条数单独记——自测要靠它对上判据。
async function pass(doc, win, theme) {
  doc.documentElement.setAttribute('data-theme', theme);
  await new Promise(function (r) { setTimeout(r, 80); });
  // 颜色走的是过渡；--virtual-time-budget 下这些过渡帧一步都不走，不推到底会量到
  // **上一档**的颜色（a11y.sh 实测过：light 档量出深色的强调色）。
  for (var a of doc.getAnimations()) { try { a.finish(); } catch (e) {} }
  await new Promise(function (r) { setTimeout(r, 60); });
  var r = await win.axe.run(doc, { runOnly: { type: 'tag',
    values: ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'best-practice'] } });
  var res = { theme: theme, violations: r.violations.length, contrast: 0,
    over: overflow(win, doc), rows: null };
  for (var v of r.violations) {
    if (v.id === 'color-contrast') res.contrast += v.nodes.length;
    out.push('  [' + theme + '] ' + v.id + ' x' + v.nodes.length + ': ' + v.help);
    for (var n of v.nodes.slice(0, 2)) {
      out.push('    target=' + n.target.join(' ') + ' html=' + (n.html || '').slice(0, 100));
    }
  }
  return res;
}

async function measure(doc, win) {
  var de = doc.documentElement;
  var els = Array.prototype.slice.call(doc.querySelectorAll('body *'));
  out.push('VIEW=' + NAME);

  // 令牌必须两套都读得到：读不到深色那份，后面的比对全是空转（`flat` 假例就是这么造的）。
  var lightTok = {}, darkTok = {};
  var keep = doc.documentElement.getAttribute('data-theme');
  var settled = {};

  de.setAttribute('data-theme', 'light');
  await new Promise(function (r) { setTimeout(r, 40); });
  for (var t of TOKENS) lightTok[t] = rgb(win.getComputedStyle(de).getPropertyValue(t));
  settled.light = { bg: solidBg(doc, win), scheme: win.getComputedStyle(de).colorScheme };
  de.setAttribute('data-theme', 'dark');
  await new Promise(function (r) { setTimeout(r, 40); });
  for (var t2 of TOKENS) darkTok[t2] = rgb(win.getComputedStyle(de).getPropertyValue(t2));
  settled.dark = { bg: solidBg(doc, win), scheme: win.getComputedStyle(de).colorScheme };
  if (keep) de.setAttribute('data-theme', keep);

  // ── 判据一：对比度（每个主题各自一遍）────────────────────────────────────
  var axeKey = await new Promise(function (res, rej) {
    var s = doc.createElement('script');
    s.src = AXE; s.onload = function () { res(); }; s.onerror = rej;
    doc.head.appendChild(s);
  }).then(function () { return true; }).catch(function () { return false; });
  if (!axeKey) {
    out.push('ERROR=axe 注入失败（' + AXE + '）', '===== DONE');
    emit();
    return;
  }
  await new Promise(function (r) { setTimeout(r, 300); });
  var lightRes = await pass(doc, win, 'light');
  var lightRows = snapshot(doc, win, els);
  var darkRes = await pass(doc, win, 'dark');
  var darkRows = snapshot(doc, win, els);

  for (var one of [lightRes, darkRes]) {
    out.push('THEME=' + one.theme.toUpperCase()
      + ' violations=' + one.violations + ' contrast=' + one.contrast
      + ' overflow=' + (one.over.bad ? 1 : 0)
      + ' sw=' + one.over.sw + ' th=' + one.over.th);
  }

  // ── 判据二：主题生效 ────────────────────────────────────────────────────
  // 三个条件缺一不可：令牌整组换了、页面实底等于该主题的 --bg、color-scheme 翻了。
  // 只看「令牌变了」不够——变了但底色没跟上，页面还是上一档的样子。
  var changed = 0, flat = [];
  for (var k of TOKENS) {
    if (!lightTok[k] || !darkTok[k]) { flat.push(k + '=空'); continue; }
    if (lightTok[k] !== darkTok[k]) changed++;
  }
  var okScheme = /dark/.test(settled.dark.scheme) && /light/.test(settled.light.scheme);
  var okBg = settled.light.bg === lightTok['--bg'] && settled.dark.bg === darkTok['--bg'];
  var effective = changed === TOKENS.length && okScheme && okBg;
  out.push('THEME_EFFECTIVE=' + (effective ? 1 : 0) + ' changed=' + changed + '/' + TOKENS.length
    + ' scheme=' + (okScheme ? 'ok' : settled.light.scheme + '→' + settled.dark.scheme)
    + ' bg=' + (okBg ? 'ok' : settled.light.bg + '→' + settled.dark.bg)
    + (flat.length ? ' 空令牌=' + flat.join(',') : ''));
  if (!effective) {
    if (changed !== TOKENS.length) {
      var same = TOKENS.filter(function (t) { return lightTok[t] && lightTok[t] === darkTok[t]; });
      out.push('!! data-theme 换了但令牌没换：' + same.join(',')
        + '（选择器没匹配上？深色块被 @media 兜底段顶掉了？）');
    }
    if (!okBg) out.push('!! 页面实底没等于 --bg：亮 ' + settled.light.bg + ' vs 暗 ' + settled.dark.bg);
  }

  // ── 判据三：深色下仍用亮色硬编码 ──────────────────────────────────────────
  // 只认「一个亮色令牌的值、且该令牌的深色值不是它、而且这个元素两档计算值一字未变」。
  // 三条同时成立才判：值恰好等于某个令牌用意是「它本该走令牌」；两档未变说明不是
  // 跟着主题走出来的；字面量独一无二到撞上的概率可以忽略。
  var lightOnly = {};
  for (var tk of TOKENS.concat(FLAT_TOKENS)) {
    if (lightTok[tk] && lightTok[tk] !== darkTok[tk]) lightOnly[lightTok[tk]] = tk;
  }
  var props = ['color', 'background-color', 'border-top-color'];
  var hard = [];
  for (var i = 0; i < els.length; i++) {
    if (!visible(els[i], win)) continue;
    for (var p = 0; p < 3; p++) {
      var lv = lightRows[i][p], dv = darkRows[i][p];
      if (!lv || lv !== dv) continue;
      if (!lightOnly[lv]) continue;
      hard.push(tag(els[i]) + ' ' + props[p] + '=' + lv + '（亮色令牌 ' + lightOnly[lv]
        + '，深色是 ' + darkTok[lightOnly[lv]] + '）');
      break;
    }
  }
  // 另一条只**记录**不判：深色页上还有多少块亮实底（亮度 > 0.45，面积 ≥ 2500px²，
  // 不含 SVG 图形）。它不算判据，因为不少亮底是对的——`--ink` 反转的跳转条、`--ok`
  // 那颗 LED 都一样亮。留着这个数是为了让「深色页上整片白」在评语里看得见。
  var blocks = 0;
  for (var j = 0; j < els.length; j++) {
    var b = darkRows[j][1];
    if (!b || b.indexOf('|') >= 0) continue;
    if (els[j] instanceof win.SVGElement) continue;
    if (!visible(els[j], win)) continue;
    var r = els[j].getBoundingClientRect();
    if (r.width * r.height < 2500) continue;
    if (luminance(b) > 0.45) blocks++;
  }
  out.push('LIGHT_BLOCKS=' + blocks);
  out.push('HARDCODED=' + hard.length);
  for (var h of hard.slice(0, 8)) out.push('  · ' + h);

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
  if (!doc.body || !doc.querySelector(READY)) {
    if (tries < MAX) { setTimeout(step, 50); }
    else { out.push('VIEW=' + NAME, 'ERROR=标记元素 ' + READY + ' 等不到（页面没渲染出来）', '===== DONE'); emit(); }
    return;
  }
  guard(doc, win);
}

// 测量里抛异常时要留下话，不能停在 waiting：探针静默不动，看起来像「页面没渲染」。
function guard(doc, win) {
  measure(doc, win).catch(function (e) {
    out.push('VIEW=' + NAME, 'ERROR=测量抛异常：' + e.message, '===== DONE');
    emit();
  });
}
f.addEventListener('load', step);
</script>
HTML

write_probe() { # name src ready
  sed -e "s|@@SRC@@|$2|g" -e "s|@@READY@@|$3|g" -e "s|@@NAME@@|$1|g" \
    -e "s|@@VIEW_W@@|$VIEW_W|g" -e "s|@@VIEW_H@@|$VIEW_H|g" -e "s|@@AXE_NAME@@|$AXE_NAME|g" \
    "$TMP/probe.tmpl" >"$SERVE_DIR/$PROBE"
}

# ── 自测用的假站点 ──────────────────────────────────────────────────────────
# 只在 --selftest 里用到：生成到临时站点目录，绝不写进 dist/。
# 每条假例只破坏一条判据，其余保持正常——红了就能对上它是哪一条；
# 另有一个干净页做正向对照，「永远红」的门禁同样是坏的。
#
# 页面骨架带上 lang / title / main / h1：axe 的 best-practice 会因缺它们报违规，
# 那是**夹具**的毛病，不是判据的结论。令牌值抄真站在用的那一组。
write_fixture() { # 文件名 主题块 正文
  cat >"$SERVE_DIR/$1" <<HTML
<!doctype html><html lang="zh-CN"><meta charset="utf-8"><title>$1</title>
<style>
  :root { --bg: #f7f6f3; --panel: #ffffff; --ink: #111319; --muted: #565d68; --accent: #1b3fd8; color-scheme: light; }
  $2
  body { margin: 0; background: var(--bg); color: var(--ink); font: 16px/1.5 sans-serif; }
  main { padding: 16px; }
  h1 { font-size: 24px; margin: 0 0 8px; }
  p { margin: 0; max-width: 40em; }
</style>
<main>
<h1 id="ready">双主题夹具</h1>
$3
</main>
</html>
HTML
}

DARK_BLOCK='html[data-theme="dark"] { --bg: #010102; --panel: #0b0c0e; --ink: #f2f3f5; --muted: #8b9099; --accent: #7aa2ff; color-scheme: dark; }'

write_fixtures() {
  # ① 对照：两套都干净，颜色全走令牌。
  write_fixture clean.html "$DARK_BLOCK" \
    '<p>正文在亮底与暗底上都过 AA，跟着令牌走。</p>'

  # ② 对比度不够：浅灰字压白底，2.3:1。深色块照给，坏的是亮色那一档。
  write_fixture contrast.html "$DARK_BLOCK" \
    '<p style="color:#aaaaaa">这一行在亮底上对比度不够，应该被 axe 判 red。</p>'

  # ③ 主题没生效：只有 :root，没有深色块——data-theme 写上去了，令牌一个没换。
  write_fixture flat.html '' \
    '<p>这一页没有深色块，写 data-theme 也换不了色。</p>'

  # ④ 深色下仍用亮色硬编码：字色写死成亮色 --muted 的值，两档计算值一字未变。
  write_fixture hardcoded.html "$DARK_BLOCK" \
    '<p style="color:#565d68">这一行的灰色是抄来的亮色值，深底上颜色不变。</p>'
}

# judge <输出>：只回判定词 PASS / FAIL。空结果、没跑完都算 FAIL（量不到就是没验过）。
judge() {
  local dom="$1"
  echo "$dom" | grep -q '===== DONE' || { echo "FAIL"; return; }
  echo "$dom" | grep -q '^ERROR=' && { echo "FAIL"; return; }
  echo "$dom" | grep -q '^THEME=LIGHT violations=0 contrast=0 overflow=0 ' || { echo "FAIL"; return; }
  echo "$dom" | grep -q '^THEME=DARK violations=0 contrast=0 overflow=0 ' || { echo "FAIL"; return; }
  echo "$dom" | grep -q '^THEME_EFFECTIVE=1 ' || { echo "FAIL"; return; }
  echo "$dom" | grep -q '^HARDCODED=0$' || { echo "FAIL"; return; }
  echo "PASS"
}

if [[ "$MODE" == "selftest" ]]; then
  SERVE_DIR="$TMP/site"
  mkdir -p "$SERVE_DIR"
  cp "$AXE_CACHE/axe.min.js" "$SERVE_DIR/$AXE_NAME"
  write_fixtures
fi

PORT="$(python3 -c 'import socket;s=socket.socket();s.bind(("127.0.0.1",0));print(s.getsockname()[1]);s.close()')"
python3 -m http.server "$PORT" --bind 127.0.0.1 --directory "$SERVE_DIR" >"$TMP/server.log" 2>&1 &
SRV_PID=$!
for _ in $(seq 40); do
  curl -s --max-time 2 -o /dev/null "http://127.0.0.1:$PORT/$PROBE" && break
  sleep 0.25
done

# 一次 Chrome 跑完一个页面的两套主题。`--disable-features=OverlayScrollbar` 与
# ui-shots / ui-geom / ui-zoom 同一理由：macOS 的覆盖式滚动条不占布局宽度，CI 的
# 经典滚动条占 15px；不统一，本地和 CI 量的是两把尺子。
run() { # name src ready
  write_probe "$1" "$2" "$3"
  "$CHROME" --headless=new --no-sandbox --disable-gpu \
    --disable-features=OverlayScrollbar \
    --virtual-time-budget=30000 --window-size="$VIEW_W,$VIEW_H" \
    --dump-dom "http://127.0.0.1:$PORT/$PROBE" 2>/dev/null \
    | sed 's/<[^>]*>//g' \
    | awk -v b="$BEGIN_MARK" -v e="$END_MARK" '$0==b{f=1;next} $0==e{f=0} f'
}

# ── 负向自测 ────────────────────────────────────────────────────────────────
# 每个假例跑一次，判定词与「红在哪条判据上」一起看：
#   · 只看 PASS/FAIL 的话，一条永远红的门禁也能自测通过；
#   · 只看「有没有红」的话，一条把什么都判成坏的门禁也能通过。
# 干净页放在最前面做正向对照：它红了说明判据在误杀，后面几条全都不作数。
if [[ "$MODE" == "selftest" ]]; then
  echo "== 负向自测：三条判据各一个假例，外带一个干净对照 =="
  echo
  rc=0
  # expect <名字> <dom> <期望判定> <应命中的行正则|-> <说明>
  expect() {
    local name="$1" dom="$2" want="$3" pat="$4" why="$5" verdict
    verdict="$(judge "$dom")"
    echo "── $name（期望 $want，判据：$why）"
    echo "$dom" | grep -E '^(THEME=|THEME_EFFECTIVE|HARDCODED|  ·|!!|ERROR|  \[)' | sed 's/^/   /'
    if [[ "$verdict" != "$want" ]]; then
      echo "   ❌ 期望 $want，实际 $verdict" >&2
      rc=1
    elif [[ "$pat" != "-" ]] && ! echo "$dom" | grep -qE "$pat"; then
      echo "   ❌ 判成 $want 了，但红的地方对不上（要 $pat）" >&2
      rc=1
    else
      echo "   ✅ 判成 $verdict，红在 $why 上"
    fi
    echo
  }

  d="$(run clean /clean.html '#ready')"
  expect clean "$d" PASS '^HARDCODED=0$' "什么都没坏"
  d="$(run contrast /contrast.html '#ready')"
  expect contrast "$d" FAIL '^THEME=LIGHT .*contrast=[1-9]' "亮底浅灰字对比度不够（THEME=LIGHT contrast）"
  d="$(run flat /flat.html '#ready')"
  expect flat "$d" FAIL '^THEME_EFFECTIVE=0 ' "换了 data-theme 令牌不动（THEME_EFFECTIVE=0）"
  d="$(run hardcoded /hardcoded.html '#ready')"
  expect hardcoded "$d" FAIL '^HARDCODED=[1-9]' "深色下仍用亮色硬编码（HARDCODED）"

  if [[ "$rc" -eq 0 ]]; then
    echo "✅ 负向自测：三条判据各自都有约束力，干净页两套都不误杀。"
    exit 0
  fi
  echo "❌ 负向自测失败：有判据判不出来，门禁是橡皮图章。" >&2
  exit 1
fi

# ── 正跑 ────────────────────────────────────────────────────────────────────
cp "$AXE_CACHE/axe.min.js" "$DIST/$AXE_NAME"
echo "== 双主题矩阵 × 八视图：两套各自的对比度 / 主题是否生效 / 深色里有没有浅色硬编码 =="
echo

fail=0
matched=""
# 视图顺序与 src / 就绪标记照抄 ui-shots.sh 与 ui-geom.sh（同一份 Route 枚举、同一套
# 已被验证「等得到」的标记），只在这里多一列视图名，族谱仍是 shell.rs。
while IFS='|' read -r v src ready; do
  [[ -z "$v" || "$v" == \#* ]] && continue
  [[ -n "$ONLY" && "$v" != "$ONLY" ]] && continue
  matched=1
  echo "── $v ──────────────────────────────────"
  dom="$(run "$v" "$src" "$ready")"
  echo "$dom" | grep -Ev '^===== ' | sed 's/^/  /'
  verdict="$(judge "$dom")"
  if [[ "$verdict" == "PASS" ]]; then
    echo "  ✅ $v 两套主题均干净"
  else
    fail=1
    echo "  ❌ $v：$(echo "$dom" | grep -oE '^(THEME=(LIGHT|DARK) .*|THEME_EFFECTIVE=0.*|HARDCODED=[1-9].*|ERROR=.*)' | tr '\n' ' ')" >&2
  fi
  echo
done <<'ROWS'
list|/#/|.board .row a.rowlink
detail|/#/detail/HuZoVx_QGmxtyEgbHu_Ulw%3D%3D|.detail-title
proof|/#/proof/HuZoVx_QGmxtyEgbHu_Ulw%3D%3D|.pass-card
dept|/#/dept/%E9%87%91%E5%8D%8E%E5%B8%82%E7%94%9F%E6%80%81%E7%8E%AF%E5%A2%83%E5%B1%80|.board .row a.rowlink
depts|/#/depts|.deptcard
proofs|/#/proofs|.board .row a.rowlink
checks|/#/checks|.checktable tbody tr
# 不是 `.cmp`：根容器在数据到手前就渲染，等到的是「缺批」空态（见 ui-geom.sh 同名注释）。
compare|/#/compare|#cmp-a option
ROWS

if [[ -n "$ONLY" && -z "$matched" ]]; then
  echo "--only $ONLY 没有匹配到视图（可用：list detail proof dept depts proofs checks compare）" >&2
  exit 2
fi

if [[ "$fail" -ne 0 ]]; then
  echo "❌ 双主题矩阵有发现，见上。" >&2
  exit 1
fi
echo "✅ ${ONLY:-八个视图} × 亮暗两套：violations=0、主题均生效、无浅色硬编码、无横向溢出。"
