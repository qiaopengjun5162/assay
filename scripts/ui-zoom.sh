#!/usr/bin/env bash
# 文字放大 200% 门禁：八个视图在「字大一倍」时不许重叠、不许横向溢出、不许被截（W096）。
#
# 为什么需要它：`ui-shots.sh` 量的是 390px 窄屏有没有横向滚动条，`ui-geom.sh` 量的是
# 1280px 下盒模型有没有被顺手改掉——两者都假定**字号是 15px**。而真实用户里有相当一部分
# 把系统字号 / 浏览器字号放大到 200% 再用：容器高度写死 `height: 28px`、标题与数字并排
# 挤在一个 flex 行里、`text-overflow: ellipsis` 兜着的长串，在这个尺度下会**盖住**、
# **溢出**、**截断**，而上面两道门全绿——因为它们的尺子没变。
#
# ── 两种「200%」，都要过 ────────────────────────────────────────────────
#
# 站点的字号全是 px（tokens/type.css 的 --fs-* 阶梯），所以这两件事不是一回事：
#
#   text2x   视口仍是 1280×900，把每个元素的计算字号 ×2（等价于「系统字号放大到 200%」）。
#            px 写死的容器不会跟着长，这正是卡片标题盖住数字的那条路。**主判据。**
#   zoom2x   视口缩到 640×900、设备像素比 2（等价于「浏览器缩放 200%」）。CSS 像素的
#            视口只剩一半宽，媒体查询随之收紧；px 字号不变，字在屏幕上看起来大了一倍。
#            它抓的是另一种：640 宽下才暴露的定宽 / 不换行。
#
# ── 三条判据（每条都能独立造假例，见 --selftest）──────────────────────────
#
#   1. 横向溢出：documentElement.scrollWidth 超过内容盒宽 —— 与 ui-shots.sh 同一口径，
#      1px 容差留给小数取整。
#   2. 文字被截：`overflow: hidden/clip` 的容器里，**字**已经出了盒子（按文字行片段的
#      边缘判，不按 scrollHeight —— 盒子比内边距矮几像素、字一个没少，不该判红）。
#      没有省略号的**硬截**是吞字，判红；`text-overflow: ellipsis` 是有标记的截断，只记
#      警告（全站几十处，当判据会做成常红），报成 `ellipsis=1` 好区分。
#      可滚的容器（auto/scroll）本来就会更长，不算截。
#   3. 重叠：两块**字**的行片段相交，交集超过较小者面积的三分之一。比的是文字节点而不是
#      元素盒子——盒子的内边距会把邻列的地盘也算进来（表头格里一枚排序箭头落在隔壁格
#      的 padding 里，就成了 100% 重叠，而两块字根本没碰上）。
#
# 判之前先裁两刀，否则量到的都是「坐标上还在、视觉上早没了」：
#   · 裁到元素自己的盒子（省略号截掉的字不再参与比对）；
#   · 裁到所有裁剪祖先的可见区（被滚动容器滚出去的行不在原地）。
# 祖先-后代天然重叠，跳过；同一个轴上有内层裁剪容器的，外层不重复判。
#
# ── 为什么量的是「叶子文字块」而不是所有元素 ─────────────────────────────
#
# 所有元素两两比是 O(n²) 且全是「父包着子」的重复命中。带直接文字节点的元素才是
# 「一块看得见的字」，重叠只对它有物理意义。图表里的 SVG 文字同样算——它的坐标写死在
# viewBox 里，字号一大最先糊成一片，正是要抓的那类（SVG 的 text 矩形是整行盒不是墨迹，
# 上下各收一成半再比）。
#
# ── 不做什么 ────────────────────────────────────────────────────────────
#
# 不求像素级间隔（「卡片之间该留 8px」是 ui-geom 的活），不判对比度（a11y 的活），
# 不刷新冻结产物。它只回答一个问题：字放大一倍，还有没有东西被压住 / 挤出去 / 截掉。
#
# 用法：
#   just web && bash scripts/ui-zoom.sh          # 七视图 × 两模式，断言 + 截图到 target/ui-zoom
#   bash scripts/ui-zoom.sh --selftest           # 负向自测：每条判据各造一个假例，必须红
#   bash scripts/ui-zoom.sh --out /tmp/z         # 指定截图目录
#   bash scripts/ui-zoom.sh --only detail        # 只跑一个视图（调样式时用）
# 退出码：0 = 十四次测量全部干净；1 = 有重叠 / 溢出 / 截断；2 = 环境或参数问题。
#
# 截图落盘：默认 target/ui-zoom（gitignored）。探针页 `_ui-zoom.html` 只存在于被服务的
# 目录、退出即删——同源读 iframe 的必要条件，与 ui-shots.sh / ui-geom.sh / a11y.sh 同类。
set -uo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DIST="$ROOT/crates/web/dist"
PROBE="_ui-zoom.html"

# 主视口 1280×900 沿用 ui-geom 的桌面基准（同一把尺子，换尺子要两个脚本一起换）；
# zoom2x 是它的**一半宽**——「200% 浏览器缩放」在 CSS 像素上就是这个意思。
VIEW_W=1280
VIEW_H=900
ZOOM_W=$((VIEW_W / 2))
ZOOM_DSF=2

# 交集面积超过较小者的三分之一才算重叠。取 0.34 而不是 0.1 的理由：
#   0.1~0.3 之间大量是「角标擦着边压上来、下划线贴着基线」这类设计好的擦边，逐条判红会
#   把门禁做成噪音；1/3 以上则是「一块字实实在在盖住另一块字」，读者必须跳读才能分开，
#   没有「本来就该长这样」的形态能解释。
OVERLAP_RATIO=0.34

MODE=normal
OUT=""
ONLY=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    --) shift ;;
    --selftest) MODE=selftest; shift ;;
    --only)
      [[ $# -ge 2 ]] || { echo "--only 需要一个视图名" >&2; exit 2; }
      ONLY="$2"; shift 2 ;;
    --out)
      [[ $# -ge 2 ]] || { echo "--out 需要一个目录参数" >&2; exit 2; }
      OUT="$2"; shift 2 ;;
    *) echo "未识别的参数：$1（可用 --selftest / --only <视图> / --out <目录>）" >&2; exit 2 ;;
  esac
done

if [[ "$MODE" != "selftest" && ! -f "$DIST/index.html" ]]; then
  echo "先在 $DIST 构建前端：just web" >&2
  exit 2
fi

# 浏览器发现顺序与 ui-shots.sh / ui-geom.sh / a11y.sh / verify-ui.sh 保持一致，避免五处分叉。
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
  rm -f "$DIST/$PROBE"
  [[ "$SERVE_DIR" != "$DIST" ]] && rm -f "$SERVE_DIR/$PROBE"
  rm -rf "$TMP"
}
trap cleanup EXIT

# ── 探针模板 ────────────────────────────────────────────────────────────────
# iframe 固定尺寸装应用（同源，所以能读 contentDocument），递归 setTimeout 轮询就绪
# 标记；`<pre>` 放到屏幕外只用来回传文本，`--screenshot` 截到的就只有 iframe 那一帧。
#
# 不套 requestAnimationFrame：无头 Chrome 配 --virtual-time-budget 时未必有真实合成帧，
# rAF 可能永不触发（ui-shots.sh 头部踩过）。就绪标记一出现布局就算完了，可以直接量。
#
# 结果用哨兵包住：dump-dom 把整份文档输出在一行上，BSD sed 的地址范围在起止同处一行时
# 会继续往后找，把 <script> 源码也当结果。用 awk 开关变量截取，不依赖范围地址。
BEGIN_MARK="===ZOOM-BEGIN==="
END_MARK="===ZOOM-END==="

# 带引号的 heredoc：模板里有反引号、`$` 和 `${}`，不带引号会被 bash 先展开一遍。
cat >"$TMP/probe.tmpl" <<'HTML'
<!doctype html><meta charset="utf-8"><title>200% text probe</title>
<style>
  html, body { margin: 0; height: 100%; overflow: hidden; }
  #f { display: block; border: 0; width: @@VIEW_W@@px; height: @@VIEW_H@@px; }
  #o { position: fixed; top: -9999px; left: 0; }
</style>
<iframe id="f" width="@@VIEW_W@@" height="@@VIEW_H@@" src="@@SRC@@"></iframe>
<pre id="o">===ZOOM-BEGIN===
waiting
===ZOOM-END===</pre>
<script>
var f = document.getElementById('f');
var o = document.getElementById('o');
var NAME = '@@NAME@@';
var MODE = '@@MODE@@';
var READY = '@@READY@@';
var RATIO = @@RATIO@@;
var out = [];
var tries = 0;
var MAX = 600;               // 600 × 50ms 的轮询窗口，够 1MB data.json 落地
function emit() { o.textContent = '===ZOOM-BEGIN===\n' + out.join('\n') + '\n===ZOOM-END==='; }

// 元素签名：标签 + 前两级类 + 文字前 16 字。类名是给人看的，文字是给定位用的——
// 光有 `.c-num` 无法知道是哪一行的数字，出问题时还得回去翻截图。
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

// 元素自己的**文字**片段：走非空白文本节点，用 Range 取行片段。
//
// 不用元素盒子比：盒子带着 padding，表头格子 11/12 的内边距会把邻列的位置也算成自己的
// 地盘，于是「隔壁列的排序箭头落在本格子盒里」就能判成 100% 重叠，而两块字根本没碰上。
// 只有字的行片段才是「一块看得见的字」。宽度/高度过小的碎片（行首标点、空段）丢掉。
function textFrags(doc, el) {
  var walk = doc.createTreeWalker(el, 4 /* SHOW_TEXT */, null);
  var keep = [], n;
  while ((n = walk.nextNode())) {
    if (!n.nodeValue || !n.nodeValue.replace(/\s+/g, '')) continue;
    var rg = doc.createRange();
    rg.selectNodeContents(n);
    var rs = rg.getClientRects();
    for (var i = 0; i < rs.length; i++) {
      if (rs[i].width <= 1 || rs[i].height <= 1) continue;
      // SVG 的 text 矩形是整行盒（上行高 + 下行高），不是墨迹：上下各收一成半。
      // 不收的话，圆心那两行字「行盒相交、墨迹不碰」会被判成五成重叠。
      var shrink = el.tagName === 'text' ? rs[i].height * 0.15 : 0;  // 'text' 只有 SVG 有
      // **拷成普通对象**：DOMRect 的 left/top/right/bottom 是派生只读取值，
      // 对它们赋值是静默无效的（width/height 可写、四个边界不可写）。直接拿着
      // getClientRects 的返回值去裁，裁完数字一点没变——第一次就是这么发现的。
      keep.push({
        left: rs[i].left, top: rs[i].top + shrink, right: rs[i].right,
        bottom: rs[i].bottom - shrink, width: rs[i].width, height: rs[i].height - shrink * 2,
      });
    }
  }
  return keep;
}
function areaOf(rs) {
  var a = 0;
  for (var i = 0; i < rs.length; i++) a += rs[i].width * rs[i].height;
  return a;
}

// 后代里有没有自己的裁剪/滚动容器（换个轴也算）。有就说明这一轴的越界归它管。
function innerScroller(el, axis, win) {
  var kids = el.querySelectorAll('*');
  for (var i = 0; i < kids.length; i++) {
    var v = win.getComputedStyle(kids[i]);
    if ((axis === 'x' ? v.overflowX : v.overflowY) !== 'visible') return true;
  }
  return false;
}

// 元素里所有文字的最右/最下边缘。只走非空白的文本节点，用 Range 取行片段——
// 段落自己的包围盒对「字有没有出去」没有意义，字的盒子才是。
// 只看右/下两个方向：抓的是「往后写不下」，不是「左边留白不对称」。
function textEdges(doc, el) {
  var rs = textFrags(doc, el);
  if (!rs.length) return null;
  var maxR = -1e9, maxB = -1e9;
  for (var i = 0; i < rs.length; i++) {
    if (rs[i].right > maxR) maxR = rs[i].right;
    if (rs[i].bottom > maxB) maxB = rs[i].bottom;
  }
  return { right: maxR, bottom: maxB };
}

// 把片段裁进所有裁剪祖先的可见区：被滚动容器滚出去的行、溢出面板的尾巴，几何上还在
// 原来的坐标上，视觉上早就不在那儿了。不裁的话，读屏里的「部门筛选项」会跟自己下面
// 几十像素外的表格行判成重叠。
function clipFrags(frags, el, win) {
  var out = frags.slice();
  // 元素自己就裁的话，越界的字已经看不见了（省略号就是这一种），先裁到自己。
  var own = win.getComputedStyle(el);
  var self = el.getBoundingClientRect();
  var boxL = self.left + el.clientLeft, boxT = self.top + el.clientTop;
  var boxR = boxL + el.clientWidth, boxB = boxT + el.clientHeight;
  var cutX = own.overflowX === 'hidden' || own.overflowX === 'clip';
  var cutY = own.overflowY === 'hidden' || own.overflowY === 'clip';
  if (cutX || cutY) {
    var keptSelf = [];
    for (var k = 0; k < out.length; k++) {
      var q = out[k];
      if (cutX) { q.left = Math.max(q.left, boxL); q.right = Math.min(q.right, boxR); }
      if (cutY) { q.top = Math.max(q.top, boxT); q.bottom = Math.min(q.bottom, boxB); }
      if (q.right - q.left > 1 && q.bottom - q.top > 1) {
        q.width = q.right - q.left; q.height = q.bottom - q.top;
        keptSelf.push(q);
      }
    }
    out = keptSelf;
    if (!out.length) return out;
  }
  var node = el.parentElement;
  while (node && node !== win.document.body) {
    var cs = win.getComputedStyle(node);
    if (cs.overflowX !== 'visible' || cs.overflowY !== 'visible') {
      var box = node.getBoundingClientRect();
      var kept = [];
      for (var i = 0; i < out.length; i++) {
        var r = out[i];
        var l = Math.max(r.left, box.left), t = Math.max(r.top, box.top);
        var rt = Math.min(r.right, box.right), b = Math.min(r.bottom, box.bottom);
        if (rt - l > 1 && b - t > 1) {
          kept.push({ left: l, top: t, right: rt, bottom: b, width: rt - l, height: b - t });
        }
      }
      out = kept;
      if (!out.length) return out;
    }
    node = node.parentElement;
  }
  return out;
}

// 带**自己的**文字节点的元素。纯容器（文字全在后代里）不参与重叠比对：
// 父包着子天然相交，比出来全是重复命中。
function textLeaves(doc, win) {
  var all = doc.querySelectorAll('body *');
  var keep = [];
  for (var i = 0; i < all.length; i++) {
    var el = all[i];
    var t = el.tagName;
    if (t === 'SCRIPT' || t === 'STYLE' || t === 'NOSCRIPT') continue;
    var own = '';
    for (var j = 0; j < el.childNodes.length; j++) {
      var n = el.childNodes[j];
      if (n.nodeType === 3) own += n.nodeValue;
    }
    if (!own.replace(/\s+/g, ' ').trim()) continue;
    if (!visible(el, win)) continue;
    keep.push(el);
  }
  return keep;
}

// 字号 ×2 / 行高 ×2：**先全部读、再全部写**。边读边写会让已经放大的祖先把子元素的
// 计算值也放大一遍，第二层就变成 4 倍。
//
// `body` 自己也在列表里：`body *` 只选后代，漏掉它的话 body 不会放大，而且后代全被
// 显式写死字号后 body 的放大也传不下去（第一次就是这么漏的）。
// 每个元素的原字号记在 `__zoomFs0` 上，供 measure 算「到底放大了几倍」。
function doubleText(doc, win) {
  var all = doc.querySelectorAll('body *');
  var items = [];
  var push = function (el) {
    var cs = win.getComputedStyle(el);
    var fs = parseFloat(cs.fontSize);
    var lh = parseFloat(cs.lineHeight);
    el.__zoomFs0 = fs;
    items.push([el, fs, lh]);
  };
  push(doc.body);
  for (var i = 0; i < all.length; i++) {
    // 环形图中心的两行字跳过：那张图本身按字号缩放（donut.css 用 em 定尺寸），
    // SVG 里的字号是用户单位，注入一次会被 viewBox 再缩放一次——一起放大就成了四倍。
    if (all[i].closest && all[i].closest('svg.donut')) continue;
    push(all[i]);
  }
  for (var k = 0; k < items.length; k++) {
    var el = items[k][0], fsv = items[k][1], lhv = items[k][2];
    if (isFinite(fsv) && fsv > 0) el.style.setProperty('font-size', (fsv * 2) + 'px', 'important');
    if (isFinite(lhv) && lhv > 0) el.style.setProperty('line-height', (lhv * 2) + 'px', 'important');
  }
}

// 「会被切掉」的轴：只有 hidden / clip。auto 与 scroll 是**可滚的**，内容比盒子长是
// 它的正常状态（筛选面板、表格横向容器都是），把它们算成截断，一页能报出几十条。
function cuts(cs, axis) {
  var v = axis === 'x' ? cs.overflowX : cs.overflowY;
  return v === 'hidden' || v === 'clip';
}

function measure(doc, win) {
  var de = doc.documentElement;
  out.push('VIEW=' + NAME, 'MODE=' + MODE);

  // 缩放生效的自证：拿一个**带字的叶子块**比放大前后的计算字号。对不上 2 倍就说明
  // 注入失效（或字号链换了单位），这一行先红——否则会安静地量出一堆 0 然后判绿。
  // 用叶子块而不是 body：body 的字号可以不动，只要后代各自被放大，字就还是大了。
  var sane = textLeaves(doc, win)[0] || doc.body;
  var fsAfter = parseFloat(win.getComputedStyle(sane).fontSize);
  var fsBefore = sane.__zoomFs0;
  out.push('SAMPLE_FS_BEFORE=' + (isFinite(fsBefore) ? fsBefore.toFixed(1) : '?')
    + ' AFTER=' + fsAfter.toFixed(1) + ' x' + (isFinite(fsBefore) && fsBefore > 0 ? (fsAfter / fsBefore).toFixed(2) : '?')
    + ' ON=' + tag(sane));
  if (MODE === 'text2x' && !(isFinite(fsBefore) && fsBefore > 0 && fsAfter / fsBefore >= 1.9)) {
    out.push('ERROR=字号没放大（' + tag(sane) + ' 放大前后 ' + fsBefore + '→' + fsAfter + 'px），缩放没生效');
  }

  // 一、横向溢出（与 ui-shots.sh 同口径：取 min(innerWidth, clientWidth)，1px 容差）。
  var sw = de.scrollWidth, iw = win.innerWidth, cw = de.clientWidth;
  var th = Math.min(iw, cw);
  var overflow = sw > th + 1;
  out.push('OVERFLOW=' + (overflow ? 1 : 0) + ' SW=' + sw + ' IW=' + iw + ' CW=' + cw + ' THRESH=' + th);
  if (overflow) {
    var offenders = [];
    var all = doc.querySelectorAll('body *');
    for (var i = 0; i < all.length; i++) {
      var r = all[i].getBoundingClientRect();
      if (r.right > th + 1 || r.left < -1) {
        offenders.push(tag(all[i]) + ' right=' + r.right.toFixed(1) + ' w=' + r.width.toFixed(1));
        if (offenders.length >= 5) break;
      }
    }
    out.push('OVERFLOW_BY=' + (offenders.length ? offenders.join(' | ') : '(根节点超宽但没有单个元素越界)'));
  }

  // 二、文字被截：overflow 是 hidden/clip 的容器，**字**已经出了盒子。
  //
  // 量的是字的边缘（Range 的行片段），不是 scrollHeight：`overflow: hidden` 的盒子里
  // 内容比盒子高 10px 但最后一个字的底边还在框内，那 10px 是内边距被挤出去，读者一个字
  // 都没少——按 scrollHeight 判会把这种也报成截断（`.stats` 就是），门禁就成了噪音。
  //
  // 两种截断分开记：没有省略号的**硬截**是吞字，判红；`text-overflow: ellipsis` 是
  // 设计里交代过的截断（有可见标记），只记 WARN——它一样不理想，但全站几十处，当判据
  // 会把门禁做成常红。硬截 count 进 CLIPS，省略号 count 进 ELLIPSIS。
  var clips = 0, ellipsis = 0;
  var clipAll = doc.querySelectorAll('body *');
  for (var c = 0; c < clipAll.length; c++) {
    var el = clipAll[c];
    var t = el.tagName;
    if (t === 'SCRIPT' || t === 'STYLE') continue;
    // 视觉隐藏的辅助件（sr-only 之类）只有 1px 宽，里面的字本来就看不见。
    if (el.clientWidth <= 2 || el.clientHeight <= 2) continue;
    var cs = win.getComputedStyle(el);
    // 里面还有自己的裁剪/滚动容器时，越界由那个容器负责（它会被单独量到），
    // 祖先这里量到的是「内容在容器里排到多远」，不是「字被谁切了」。
    var hxC = cuts(cs, 'x') && !innerScroller(el, 'x', win);
    var hyC = cuts(cs, 'y') && !innerScroller(el, 'y', win);
    if (!hxC && !hyC) continue;
    var edges = textEdges(doc, el);
    if (!edges) continue;
    var r = el.getBoundingClientRect();
    var hx = hxC && edges.right - r.right > 1.5;
    var hy = hyC && edges.bottom - r.bottom > 1.5;
    if (!hx && !hy) continue;
    var ell = cs.textOverflow === 'ellipsis' ? 1 : 0;
    if (ell) ellipsis++; else clips++;
    out.push('CLIP|' + (hx ? 'H' : '') + (hy ? 'V' : '') + '|ellipsis=' + ell
      + '|textRight=' + edges.right.toFixed(1) + ' boxRight=' + r.right.toFixed(1)
      + '|textBottom=' + edges.bottom.toFixed(1) + ' boxBottom=' + r.bottom.toFixed(1)
      + '|' + tag(el));
  }
  out.push('CLIPS=' + clips + ' ELLIPSIS=' + ellipsis);

  // 三、重叠：叶子文字块两两比，排除祖先-后代。
  //
  // 按**行长片段**（getClientRects）比，不按包围盒：一段会换行的行内文字，包围盒是从
  // 行首到最后一行的整块，会把同一行里排在它前后的邻居全都框进去。页脚五个链接里
  // 那个换了行的，第一次就是这样把它前面的四个全判成 100% 重叠。
  var leaves = textLeaves(doc, win)
    .map(function (el) { return { el: el, frags: clipFrags(textFrags(doc, el), el, win) }; })
    .filter(function (w) { return w.frags.length; });
  var overlaps = 0;
  var seen = {};
  for (var a = 0; a < leaves.length; a++) {
    var ra = leaves[a].frags;
    var areaA = areaOf(ra);
    for (var b = a + 1; b < leaves.length; b++) {
      var eb = leaves[b].el;
      if (leaves[a].el.contains(eb) || eb.contains(leaves[a].el)) continue;
      var rb = leaves[b].frags;
      var inter = 0;
      for (var i = 0; i < ra.length; i++) {
        for (var j = 0; j < rb.length; j++) {
          var ow = Math.min(ra[i].right, rb[j].right) - Math.max(ra[i].left, rb[j].left);
          var oh = Math.min(ra[i].bottom, rb[j].bottom) - Math.max(ra[i].top, rb[j].top);
          if (ow > 1 && oh > 1) inter += ow * oh;
        }
      }
      var small = Math.min(areaA, areaOf(rb));
      if (small <= 0 || inter <= 1) continue;
      var ratio = inter / small;
      if (ratio < RATIO) continue;
      // 同一对元素在多个祖先上重复出现时只报一次（签名排序去重）。
      var sa = tag(leaves[a].el), sb = tag(eb);
      var key = sa < sb ? sa + ' ~ ' + sb : sb + ' ~ ' + sa;
      if (seen[key]) continue;
      seen[key] = 1;
      overlaps++;
      out.push('OVERLAP|' + Math.round(ratio * 100) + '%|' + key);
      if (overlaps >= 8) break;
    }
    if (overlaps >= 8) break;
  }
  out.push('OVERLAPS=' + overlaps);
  out.push('===== DONE');
  emit();
}

function step() {
  tries++;
  var doc, win;
  try { doc = f.contentDocument; win = f.contentWindow; } catch (e) { doc = null; }
  if (!doc) {
    if (tries < MAX) { setTimeout(step, 50); }
    else { out.push('VIEW=' + NAME, 'MODE=' + MODE, 'ERROR=iframe 文档不可读（跨域？）', '===== DONE'); emit(); }
    return;
  }
  if (!doc.body || !doc.querySelector(READY)) {
    if (tries < MAX) { setTimeout(step, 50); }
    else { out.push('VIEW=' + NAME, 'MODE=' + MODE, 'ERROR=标记元素 ' + READY + ' 等不到（页面没渲染出来）', '===== DONE'); emit(); }
    return;
  }
  if (MODE === 'text2x') {
    doubleText(doc, win);
    // 放大后重新取一次就绪判断再量：字体是本地字体，布局在同一个任务里已经重排完，
    // 这里多等一帧定时器只为避免在样式重算中途读 rect。
    setTimeout(function () { guard(doc, win); }, 120);
    return;
  }
  guard(doc, win);
}

// 测量里抛异常时要留下话，不能停在 waiting：探针静默不动，看起来像「页面没渲染」，
// 排查方向会整个跑偏（第一次就是 win 在 textFrags 里没定义，七条判据全哑）。
function guard(doc, win) {
  try {
    measure(doc, win);
  } catch (e) {
    out.push('VIEW=' + NAME, 'MODE=' + MODE, 'ERROR=测量抛异常：' + e.message, '===== DONE');
    emit();
  }
}
f.addEventListener('load', step);
</script>
HTML

if [[ "$MODE" == "selftest" ]]; then
  SERVE_DIR="$TMP/site"
  mkdir -p "$SERVE_DIR"
  OUT="$TMP/shots"
else
  OUT="${OUT:-$ROOT/target/ui-zoom}"
fi
case "$OUT" in /*) ;; *) OUT="$PWD/$OUT" ;; esac
mkdir -p "$OUT"

# ── 自测用的假站点 ──────────────────────────────────────────────────────────
# 只在 --selftest 里用到：生成到临时站点目录，绝不写进 dist/。
#
# 每条假例只破坏一条判据，其余保持正常——红了就能对上它是哪一条；
# 另有一个干净页做正向对照，「永远红」的门禁同样是坏的。
# 视口沿用正跑的 1280×900、正文 20px（自测里放大到 40px），破坏都是确定的。
write_fixture() { # 文件名 正文
  cat >"$SERVE_DIR/$1" <<HTML
<!doctype html><meta charset="utf-8"><title>$1</title>
<style>
  body { margin: 8px; font-family: sans-serif; font-size: 20px; line-height: 1.4; }
  .box { width: 260px; }
  p { margin: 0; }
</style>
$2
HTML
}

write_fixtures() {
  write_fixture clean.html '
<p id="ready" class="box">两行字，各自在自己的段落里。</p>
<p class="box">放大以后也放得下。</p>'

  # ① 固定高度：20px 的字装进 26px 高的盒子里，字大一倍就只剩半行（垂直截断）。
  write_fixture clip.html '
<div id="ready" class="box" style="height:26px;overflow:hidden">固定高度的盒子，字一放大就只剩半行。</div>'

  # ② 重叠：负上外边距把第二段抬到第一段上，两块字直接压住。
  #     段落外边距先归零：默认 1em 的上外边距会和负值做折叠（40 + (-30) = 10），
  #     折叠之后反而不相交——第一次就是这么写成「不重叠」的。
  write_fixture overlap.html '
<p id="ready" class="box">上面这一行字</p>
<p class="box" style="margin-top:-30px">下面这一行也压上来</p>'

  # ③ 横向溢出：不换行的长串撑破视口（40px × 80 字 ≫ 1280），视口装不下就是横向滚动条。
  write_fixture overflow.html '
<div id="ready" style="white-space:nowrap">不换行的很长很长很长很长很长很长很长很长很长很长很长很长很长很长很长很长很长很长很长很长很长的字</div>'

  # ④ 省略号截断：ellipsis 兜着，字一样看不全。
  write_fixture ellipsis.html '
<div id="ready" class="box" style="white-space:nowrap;overflow:hidden;text-overflow:ellipsis">这一行被省略号截掉了后半截，读者看不全</div>'
}

if [[ "$MODE" == "selftest" ]]; then
  SERVE_DIR="$TMP/site"
  mkdir -p "$SERVE_DIR"
  # 自测不依赖应用产物，也就不会因为「今天没构建」被挡在外面。
  write_fixtures
  OUT="$TMP/shots"
else
  OUT="${OUT:-$ROOT/target/ui-zoom}"
fi
case "$OUT" in /*) ;; *) OUT="$PWD/$OUT" ;; esac
mkdir -p "$OUT"

write_probe() { # name src ready mode w h
  sed -e "s|@@SRC@@|$2|g" -e "s|@@READY@@|$3|g" -e "s|@@NAME@@|$1|g" \
    -e "s|@@MODE@@|$4|g" -e "s|@@VIEW_W@@|$5|g" -e "s|@@VIEW_H@@|$6|g" \
    -e "s|@@RATIO@@|$OVERLAP_RATIO|g" \
    "$TMP/probe.tmpl" >"$SERVE_DIR/$PROBE"
}

PORT="$(python3 -c 'import socket;s=socket.socket();s.bind(("127.0.0.1",0));print(s.getsockname()[1]);s.close()')"
python3 -m http.server "$PORT" --bind 127.0.0.1 --directory "$SERVE_DIR" >"$TMP/server.log" 2>&1 &
SRV_PID=$!
for _ in $(seq 40); do
  curl -s --max-time 2 -o /dev/null "http://127.0.0.1:$PORT/$PROBE" && break
  sleep 0.25
done

# 一次 Chrome 同时产出 dump-dom（判定）与 PNG（截图），两者来自同一帧。
#
# `--disable-features=OverlayScrollbar` 与 ui-shots.sh / ui-geom.sh 同一理由：macOS 的
# 覆盖式滚动条不占布局宽度，CI 的经典滚动条占 15px。不统一，本地和 CI 量的是两把尺子。
# zoom2x 另加 `--force-device-scale-factor=2`：CSS 像素视口减半、输出像素加倍，
# 这才是「浏览器缩放 200%」，而不是「窗口拖窄一半」。
shoot() { # name src ready mode
  local view="$1" mode="$4" png="$OUT/$1-$4.png" w="$VIEW_W" h="$VIEW_H" dsf=1
  if [[ "$mode" == "zoom2x" ]]; then w="$ZOOM_W"; dsf="$ZOOM_DSF"; fi
  write_probe "$view" "$2" "$3" "$mode" "$w" "$h"
  "$CHROME" --headless=new --no-sandbox --disable-gpu \
    --disable-features=OverlayScrollbar --force-device-scale-factor="$dsf" \
    --virtual-time-budget=30000 --window-size="$w,$h" \
    --screenshot="$png" --dump-dom \
    "http://127.0.0.1:$PORT/$PROBE" 2>/dev/null \
    | sed 's/<[^>]*>//g' \
    | awk -v b="$BEGIN_MARK" -v e="$END_MARK" '$0==b{f=1;next} $0==e{f=0} f'
  # 截图尺寸是证据的一部分：窗口尺寸没生效的图不能当「放大后长这样」。
  if [[ -s "$png" ]] && file "$png" | grep -q "$((w * dsf)) x $((h * dsf))"; then
    echo "SHOT=$png $((w * dsf))x$((h * dsf))"
  else
    echo "SHOT_BAD=$png 不存在或不是 $((w * dsf))x$((h * dsf))"
  fi
}

# judge <输出>：只回判定词 PASS / FAIL，判据逐条对上。空结果、没跑完都算 FAIL
# （量不到就是没验过，不是「没事」）。
judge() { # dom
  local dom="$1"
  echo "$dom" | grep -q '===== DONE' || { echo "FAIL"; return; }
  echo "$dom" | grep -q '^ERROR=' && { echo "FAIL"; return; }
  echo "$dom" | grep -q '^OVERFLOW=1 ' && { echo "FAIL"; return; }
  echo "$dom" | grep -q '^CLIPS=0 ELLIPSIS=' || { echo "FAIL"; return; }
  echo "$dom" | grep -q '^OVERLAPS=0$' || { echo "FAIL"; return; }
  echo "PASS"
}

# ── 负向自测 ────────────────────────────────────────────────────────────────
# 每个假例跑一次，判定词与「红在哪条判据上」一起看：
#   · 只看 PASS/FAIL 的话，一条永远红的门禁也能自测通过；
#   · 只看「有没有红」的话，一条把什么都判成截断的门禁也能通过。
# 干净页放在最前面做正向对照：它红了说明判据在误杀，后面几条全都不作数。
if [[ "$MODE" == "selftest" ]]; then
  echo "== 负向自测：四条判据各一个假例，外带一个干净对照 =="
  echo
  rc=0
  run_case() { # 名字 文件 -> 把探针输出打到 stdout
    shoot "$1" "/$2" "#ready" text2x
  }
  # expect <名字> <dom> <期望判定> <应命中的行正则|-> <说明>
  expect() {
    local name="$1" dom="$2" want="$3" pat="$4" why="$5" verdict
    verdict="$(judge "$dom")"
    echo "── $name（期望 $want，判据：$why）"
    echo "$dom" | grep -E '^(OVERFLOW|OVERFLOW_BY|CLIP|CLIPS|OVERLAP|OVERLAPS|ERROR|SAMPLE_FS)' | sed 's/^/   /'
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

  d="$(run_case clean clean.html)"
  expect clean "$d" PASS '^OVERFLOW=0 ' "什么都没坏"
  d="$(run_case clip clip.html)"
  expect clip "$d" FAIL '^CLIP\|V' "固定高度把字切了（CLIP|V）"
  d="$(run_case overlap overlap.html)"
  expect overlap "$d" FAIL '^OVERLAP\|' "两块字压在一起（OVERLAP）"
  d="$(run_case overflow overflow.html)"
  expect overflow "$d" FAIL '^OVERFLOW=1 ' "定宽长串顶破视口（OVERFLOW）"
  d="$(run_case ellipsis ellipsis.html)"
  expect ellipsis "$d" PASS '^CLIP\|H.*ellipsis=1' "省略号截断只记警告"

  if [[ "$rc" -eq 0 ]]; then
    echo "✅ 负向自测：四条判据各自都有约束力，干净页不误杀。"
    exit 0
  fi
  echo "❌ 负向自测失败：有判据判不出来，门禁是橡皮图章。" >&2
  exit 1
fi

# ── 正跑 ────────────────────────────────────────────────────────────────────
echo "== 200% 文字 × 七视图：无重叠 / 无横向溢出 / 无截断 =="
echo "截图目录：$OUT"
echo

fail=0
warn=0
matched=""
# 视图顺序与 src / 就绪标记照抄 ui-shots.sh 与 ui-geom.sh（同一份 Route 枚举、同一套
# 已被验证「等得到」的标记），只在这里多一列视图名，族谱仍是 shell.rs。
while IFS='|' read -r v src ready; do
  [[ -z "$v" || "$v" == \#* ]] && continue
  [[ -n "$ONLY" && "$v" != "$ONLY" ]] && continue
  matched=1
  for mode in text2x zoom2x; do
    echo "── $v / $mode ──────────────────────────────"
    dom="$(shoot "$v" "$src" "$ready" "$mode")"
    shot_line="$(echo "$dom" | grep '^SHOT' || true)"
    echo "$dom" | grep -v '^SHOT'
    verdict="$(judge "$dom")"
    warn=$((warn + $(echo "$dom" | sed -n 's/^CLIPS=[0-9]* ELLIPSIS=\([0-9]*\)$/\1/p' | head -1 || echo 0)))
    [[ "$shot_line" == SHOT_BAD=* ]] && { echo "  ❌ 截图异常：$shot_line" >&2; fail=1; }
    if [[ "$verdict" == "PASS" ]]; then
      echo "  ✅ $v/$mode 干净"
    else
      fail=1
      echo "  ❌ $v/$mode：$(echo "$dom" | grep -oE '^(OVERFLOW=1|CLIPS=[1-9]|OVERLAPS=[1-9]|ERROR=.*)' | tr '\n' ' ')" >&2
    fi
    echo
  done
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
  echo "❌ 200% 文字下有重叠 / 横向溢出 / 截断，见上（截图在 $OUT）。" >&2
  exit 1
fi
echo "✅ ${ONLY:-八个视图}在文字 200% 与缩放 200% 下均无重叠、无横向溢出、无硬截；截图在 $OUT。"
# 省略号是设计里交代过的截断：不判红，但它也是「字没看全」，得让人知道有多少处。
# 写成 if 而不是 `[[ ]] && echo`：后者在 warn=0 时成为脚本最后一条命令，退出码会
# 跟着 `[[ ]]` 变成 1——全绿却报失败。
if [[ "$warn" -gt 0 ]]; then
  echo "   另有 $warn 处省略号截断（警告，不判红）。"
fi