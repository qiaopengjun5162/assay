#!/usr/bin/env bash
# 交付前「真人走一遍」门禁：在本地构建好的站点上，用无头 Chrome 逐条点击真实入口。
#
# 为什么需要它：单测 / CI / axe 扫描都只能证明「页面渲染出来了」，证明不了「按钮按下去有用」。
# 项目已经吃过一次亏——分页第一版没有「跳至 N 页」，所有自动化全绿，靠人点按钮才发现
# 从第 1 页根本去不了第 5 页（D39）。文章里那句「全绿之后仍要把每个真实入口亲手点一遍」
# 说的就是这件事：把人点过的路径固化下来，才不会每次都靠临场想起来。
#
# 用法：
#   just web && just verify-ui                 # 本地 dist，逐条点
#   just verify-ui -- --live                   # 再验线上 wasm 与本地逐字节一致
#   just verify-ui -- --selftest               # 负向自测：假站点必须被判红
# 退出码：0 = 每条真实入口都按预期响应；非 0 = 有入口坏了或线上不是刚点过的那份。
#
# 这不是 CI 门禁：CI 的 rust job 没有 Chrome，和 a11y.sh 同属交付前本地门禁。
set -uo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DIST="$ROOT/crates/web/dist"
PROBE="_ui-probe.html"
LIVE_BASE="${LIVE_BASE:-https://qiaopengjun5162.github.io/assay}"
MODE=local

for arg in "$@"; do
  case "$arg" in
    --) ;;  # just verify-ui -- --live 里的分隔符，不能当成未知参数
    --live) MODE=live ;;
    --selftest) MODE=selftest ;;
    *) echo "未识别的参数：$arg（可用 --live / --selftest）" >&2; exit 2 ;;
  esac
done

if [[ "$MODE" != "selftest" && ! -f "$DIST/index.html" ]]; then
  echo "先在 $DIST 构建前端：just web" >&2
  exit 2
fi

# 找浏览器：和 a11y.sh 同一套发现顺序，避免两处规则分叉。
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
SRV2_PID=""
SERVE_DIR="$DIST"
cleanup() {
  [[ -n "$SRV_PID" ]] && kill "$SRV_PID" 2>/dev/null
  [[ -n "$SRV_PID" ]] && wait "$SRV_PID" 2>/dev/null
  [[ -n "$SRV2_PID" ]] && kill "$SRV2_PID" 2>/dev/null
  [[ -n "$SRV2_PID" ]] && wait "$SRV2_PID" 2>/dev/null
  rm -f "$SERVE_DIR/$PROBE" "$DIST/$PROBE"
  rm -rf "$TMP"
}
trap cleanup EXIT

cat > "$TMP/$PROBE" <<'HTML'
<!doctype html><meta charset="utf-8"><title>UI walk-through</title>
<body style="margin:0">
<iframe id="f" style="width:1300px;height:1100px;border:0"></iframe>
<pre id="o" style="font:12px/1.5 monospace;white-space:pre-wrap">WAIT</pre>
<script>
const f = document.getElementById('f'), out = [], bad = [];
const sleep = ms => new Promise(r => setTimeout(r, ms));
const ck = (name, ok, detail) => {
  out.push((ok ? '  OK   ' : '  FAIL ') + name + (detail ? ' | ' + detail : ''));
  if (!ok) bad.push(name);
};
async function until(fn, label, tries = 80) {
  for (let i = 0; i < tries; i++) { if (fn()) return true; await sleep(150); }
  ck(label, false, '等不到目标元素，页面没渲染出来');
  return false;
}
const txt = doc => doc.querySelector('.pager-count')?.textContent.replace(/\s+/g, ' ').trim() || '(无分页条)';
// 行容器是 .row（表格里是 tr.row，早先是 div.row），名字与证明链接是它内部的 a.rowlink
// （见 shell.rs::row_parts 与 ui/table.rs）。选择器一律按类名，不按标签名——W026 把行
// 从 div 换成 tr 时，按标签写死的那几条断言集体失效，页面却是好的。
// 曾写成 '.board a.row'：T049 把行拆成 div+a 后，页面渲染正常，这里却一行都找不到，
// 门禁把健康页面判成白屏。修的时候内联断言也要一起改，否则只会红得更晚。
const rows = doc => [...doc.querySelectorAll('.board .row')];
const nums = doc => rows(doc).map(r => r.querySelector('.num')?.textContent || '?');

// 无头 Chrome 配 `--virtual-time-budget` 时，CSS 过渡的时间轴会停在 0：刚改过的属性
// 一直按「过渡起点」返回，等多久都不变（`getAnimations()` 里几百条 `currentTime=0`
// 的 transition，页面却早就换好属性了）。把过渡推到终点再量，才等价于真实浏览器里
// 那两百毫秒过去之后的状态；不推的话，密度三档、高亮字色这类「改完再量」的断言
// 全量到旧值，红得像功能坏了。
// 跳过 `::view-transition` 的伪元素动画：那是整页叠层，提前结束会让它一直挂在最上层。
// `finish()` 对无限循环的动画会抛，逐条 try。
function settle(doc) {
  for (const a of doc.getAnimations()) {
    if (a.effect && a.effect.pseudoElement) continue;
    try { a.finish(); } catch { /* 无限动画 */ }
  }
}

// 点的是行里的链接，不是行本身：路由挂在 .rowlink 的 on:click 上，点 div 屏幕上看不出区别，
// 下一个断言拿到的却是「还在首页」。找不到链接时直接判红，别静默点空。
async function openRow(doc, i = 0) {
  const a = rows(doc)[i]?.querySelector('.rowlink');
  if (!a) { ck('第 ' + (i + 1) + ' 行有可点链接', false, '没有 .rowlink'); return false; }
  a.click(); await sleep(600); return true;
}
async function click(doc, label) {
  const b = [...doc.querySelectorAll('.pgbtn')].find(x => x.textContent.includes(label) && !x.disabled);
  if (!b) { ck('点击「' + label + '」', false, '按钮不存在或被禁用'); return false; }
  b.click(); await sleep(450); return true;
}
async function jump(doc, page) {
  const sel = doc.querySelector('.pgjump select');
  if (!sel) { ck('跳至第 ' + page + ' 页', false, '没有跳页下拉'); return false; }
  sel.value = String(page);
  sel.dispatchEvent(new Event('change', { bubbles: true }));
  await sleep(450); return true;
}
async function route(w, doc, hash, ready, label) {
  w.location.hash = hash;
  if (!await until(() => ready(doc), label)) return false;
  await sleep(300);
  return true;
}

f.onload = async () => {
  let w = f.contentWindow, doc = f.contentDocument;
  try {
    // ① 榜单：搜索 → 清除 → 翻页 → 跳末页 → 进去详情 → 回来页码还在
    if (!await until(() => rows(doc).length === 25, '榜单首屏')) { done(); return; }
    // 样式表必须真的生效。trunk 给 <link> 挂了 SRI（integrity），手工改过 dist 里的
    // css 就会哈希对不上、整份表被浏览器拒载——页面变成无样式，但所有按类名查 DOM
    // 的断言照样全过。踩过一次：为了做负向验证改了 dist 的 css，结果量出来的是正文字体，
    // 得出一堆相反的结论。
    ck('样式表已加载', doc.styleSheets.length > 0 &&
       w.getComputedStyle(doc.body).backgroundColor !== 'rgba(0, 0, 0, 0)',
       'styleSheets=' + doc.styleSheets.length +
       ' body bg=' + w.getComputedStyle(doc.body).backgroundColor);
    ck('榜单首屏 25 行 / 20 页', rows(doc).length === 25 && txt(doc).includes('共 500 条'), txt(doc));

    // 跳过链接与焦点可见基线（W089）。这三条都是单测测不出来的：单测能证明标记
    // 顺序，证明不了第一下 Tab 真的落在它上面、落下来真的在视口里、main 拿到的环
    // 真的画得出来——后三件要浏览器点头。
    {
      const tabbables = [...doc.querySelectorAll(
        'a[href],button,summary,input,select,textarea,[tabindex]:not([tabindex="-1"])')]
        .filter(e => !e.disabled && e.getClientRects().length > 0);
      const first = tabbables[0];
      ck('第一条 Tab 落在跳过链接上', !!first && first.classList.contains('skip'),
         first ? (first.className || first.nodeName) : '没有可聚焦元素');
      const skip = doc.querySelector('a.skip');
      if (!skip) {
        ck('页面上有跳过链接', false, '没有 a.skip');
      } else {
        skip.focus();
        await sleep(120);
        // 焦点态必须整条露在视口里，且这条位置上的元素就是它：`top: -48px` 那种藏法
        // 漏了「落下来」时，读者的焦点就停在一个看不见的坐标上。
        const r = skip.getBoundingClientRect();
        const hit = doc.elementFromPoint(r.left + 4, r.top + 4);
        ck('焦点态整条落在视口里、没被顶栏压住',
           r.top >= 0 && r.bottom <= w.innerHeight && r.height > 0
             && !!hit && (hit === skip || skip.contains(hit)),
           'rect=' + [r.left, r.top, r.width, r.height].map(v => Math.round(v)).join(',') +
           ' vh=' + w.innerHeight + ' hit=' + (hit ? (hit.className || hit.nodeName) : 'null'));
        const hashBefore = w.location.hash;
        skip.click();
        await sleep(150);
        ck('点跳过链接后焦点落到 main', doc.activeElement === doc.querySelector('main'),
           doc.activeElement.className || doc.activeElement.nodeName);
        ck('跳过去不换 hash（不把读者送回目录）', w.location.hash === hashBefore,
           'hash=' + w.location.hash);
      }
      // 环本身：形状判据是虚线 + ≥2px，颜色只算亮度对比（≥3:1）——色盲读者与灰阶
      // 截图都不该丢掉「这里有环」这条信息。明暗两套各量一次，一套替不了另一套。
      //
      // 切主题走顶栏那三格而不是直接写 `data-theme`：应用自己会在下一拍按存储重挂
      // 属性，手写的那一个会被盖回去——盖回去之后两档量到的是同一套颜色，看着两绿。
      const lum = (c) => {
        const n = (c.match(/[\d.]+/g) || []).slice(0, 3).map(Number)
          .map(v => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; });
        return n.length === 3 ? 0.2126 * n[0] + 0.7152 * n[1] + 0.0722 * n[2] : null;
      };
      for (const theme of ['light', 'dark']) {
        const btn = doc.querySelector('.tswitch-btn[data-mode="' + theme + '"]');
        if (btn) btn.click();
        await sleep(250);
        const main = doc.querySelector('main');
        ck('主题真的切到了「' + theme + '」',
           doc.documentElement.getAttribute('data-theme') === theme,
           'data-theme=' + doc.documentElement.getAttribute('data-theme'));
        main.focus();
        await sleep(150);
        const st = w.getComputedStyle(main);
        const ringW = parseFloat(st.outlineWidth) || 0;
        const bg = w.getComputedStyle(doc.body).backgroundColor;
        const a = lum(st.outlineColor), b = lum(bg);
        const ratio = (a !== null && b !== null) ? (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05) : 0;
        ck('main 的焦点环在「' + theme + '」下是虚线且 ≥2px',
           st.outlineStyle === 'dashed' && ringW >= 2, st.outlineStyle + ' ' + st.outlineWidth);
        ck('main 的焦点环在「' + theme + '」下亮度对比 ≥3:1', ratio >= 3,
           ratio.toFixed(2) + ':1 ' + st.outlineColor + ' / ' + bg);
      }
      // 后面几段也按深色写，这里不切回去。
    }
    // live region 只能验「在不在」，播报行为要真机读屏才能确认。但删掉之后
    // 视觉上毫无变化——只有用读屏的人会发现，所以至少把它钉住。
    ck('分页计数是 live region',
       doc.querySelector('.pager-count[role="status"]') !== null, 'pager-count');

    // 配色三态（W013）：跟随系统 / 亮 / 暗。
    //
    // 断言的是「按下态、DOM 结论、本地存储三者同源」，不是「颜色变了」——只量颜色的话，
    // 按钮按下去什么都不记住也是绿的。三格必须恰好一格按下：两格同时亮着，读者
    // 分不出当前是哪一档。
    const ts = () => [...doc.querySelectorAll('.tswitch .tswitch-btn')];
    const pressedMode = () => ts().filter(b => b.getAttribute('aria-pressed') === 'true')
      .map(b => b.dataset.mode);
    const rootTheme = () => doc.documentElement.getAttribute('data-theme');
    const stored = () => { try { return w.localStorage.getItem('assay.v1.theme'); } catch { return null; } };
    const byMode = m => ts().find(b => b.dataset.mode === m);
    const state = () => 'theme=' + rootTheme() + ' pressed=' + pressedMode().join(',') +
      ' stored=' + stored();
    ck('顶栏有三格配色，恰好一格按下', ts().length === 3 && pressedMode().length === 1,
       ts().map(b => b.dataset.mode + (b.getAttribute('aria-pressed') === 'true' ? '✓' : ''))
         .join(' '));
    byMode('dark').click();
    await sleep(200);
    ck('点「暗」：结论与按下态一起落到 dark 并记住',
       rootTheme() === 'dark' && pressedMode()[0] === 'dark' && stored() === 'dark', state());
    byMode('light').click();
    await sleep(200);
    ck('点「亮」：即使系统是深色也压成 light',
       rootTheme() === 'light' && pressedMode()[0] === 'light' && stored() === 'light', state());
    // 刷新：偏好必须还在。只在内存里生效的开关，读者第二天打开就没了。
    //
    // 三个坑：刷新之后 `contentDocument` 会换成**另一个**文档，旧文档还能查到
    // 25 行（但它已经不在渲染里，量出来的全是 0，点击也不生效）；`onload` 挂着的话
    // 会把这一整套走查再跑一遍；换文档之后 `contentWindow` 也要重新取。
    //
    // 判据必须是「换了文档 **并且** 新文档渲染出来了」。旧文档里那 25 行还好端端在，
    // 只数行数的话，导航还没提交就通过了，接着整段都操作一份已经下线的 DOM——点击
    // 不生效、`location.hash` 看着也没变，红出来的地方离现场很远。
    //
    // 轮询里每轮补一个真实请求：无头 Chrome 的虚拟时钟在没有真实请求在飞时会**快进**，
    // 而 5.6MB 的 wasm 是真实 IO——轮询被快进完，页面还停在空壳上，判出来是「白屏」，
    // 实际只是没等够（首屏那条不闪，是因为它前面有 data.json 的请求压着时钟）。
    const before = f.contentDocument;
    f.onload = null;
    w.location.reload();
    let reloaded = false;
    for (let i = 0; i < 60; i++) {
      const n = f.contentDocument;
      if (n && n !== before && n.querySelectorAll('.board .row').length === 25) { reloaded = true; break; }
      await fetch('./index.html', { cache: 'no-store' }).catch(() => {});
      await sleep(150);
    }
    if (!reloaded) { ck('刷新后回到首页', false, f.contentDocument.querySelectorAll('.board .row').length + ' 行'); done(); return; }
    doc = f.contentDocument;
    w = f.contentWindow;
    ck('刷新后仍是「亮」', rootTheme() === 'light' && pressedMode()[0] === 'light', state());
    byMode('auto').click();
    await sleep(200);
    const sysDark = w.matchMedia('(prefers-color-scheme: dark)').matches;
    ck('「自动」跟系统走而不是跟上次的选择', pressedMode()[0] === 'auto'
       && rootTheme() === (sysDark ? 'dark' : 'light'), state() + ' system=' + (sysDark ? 'dark' : 'light'));
    // 断言回深色：这一套走查的其余部分（高亮、扇区墨色）是按深色写的。
    byMode('dark').click();
    await sleep(200);

    // 行密度三档（W027）：只改行高与内距，不改字号。
    //
    // 断言的是「量出来的行高真的按档变了」＋「档位落到 DOM 与本地存储」，不是
    // 「按钮按下去了」——一个没接上样式的开关，按下态照样能是对的。字号一起量，
    // 是因为这一项的全部主张就是「只动密度」：字号跟着变，读者回来就对不上原样。
    const ds = () => [...doc.querySelectorAll('.dswitch .dswitch-btn')];
    const byDensity = d => ds().find(b => b.dataset.density === d);
    const rootDensity = () => doc.documentElement.getAttribute('data-density');
    const storedDensity = () => { try { return w.localStorage.getItem('assay.v1.density'); } catch { return null; } };
    const rowHeight = () => (doc.querySelector('.dtable tbody tr.row') || { getBoundingClientRect: () => ({ height: NaN }) })
      .getBoundingClientRect().height;
    const nameFont = () => { const n = doc.querySelector('.dtable tbody tr.row .name'); return n ? w.getComputedStyle(n).fontSize : ''; };
    ck('顶栏有三格行密度，恰好一格按下',
       ds().length === 3 && ds().filter(b => b.getAttribute('aria-pressed') === 'true').length === 1,
       ds().map(b => b.dataset.density + (b.getAttribute('aria-pressed') === 'true' ? '✓' : '')).join(' '));
    // 开关不在顶栏时下面几句会全炸在 `undefined.click` 上，把这个块剩下的段一起带走；
    // 两句空的「省一步」不值得，直接按「有没有这一组」分叉。
    if (ds().length === 3) {
      // 主样式表是**非阻塞**加载的（首屏关键样式内联、主表 media=print 后由 onload 换 all，
      // 见 index.html 的 W087 注释）。刷新出来的新文档里主表还没生效时，三档量出来一模一样
      // ——一条都不红，因为「没变」也符合标准档的预期。等它真的挂上再量。
      // 判据取 `--row-pad` 有没有解析出来：只有 density.css 定义它，
      // 「表在 styleSheets 里」不等于「已经生效」——主表挂着 media=print 时它也在列表里。
      await until(() => w.getComputedStyle(doc.documentElement).getPropertyValue('--row-pad').trim() !== '',
                  '密度样式表已生效');
      // 等档位**真的落到格子的内距上**，而不是睡一个固定时长。
      // 虚拟时钟下定时器会先于一次样式重算到期（同一轮里量到的是上一档的原值，
      // 后面拼细节时又已经是新档），而 rAF 在没有合成器的无头 Chrome 里会整段不回调——
      // 一整轮走查就停在那两个 rAF 上，预算烧光后只剩半份报告。
      // 判据自洽：期望值取自 `--row-pad` 在这一档下的解析结果，不抄像素数。
      const td = () => doc.querySelector('.dtable tbody td');
      const tdPad = () => w.getComputedStyle(doc.documentElement).getPropertyValue('--row-pad').trim();
      // 先按一次、把过渡推到终点，再等判据成立：虚拟时钟下 `until` 的 150ms 一轮轮
      // 能瞬间烧完而样式一动不动，只靠等会等到天荒地老（见 `settle` 的注释）。
      const settleDensity = async (d) => {
        byDensity(d).click();
        await sleep(120);
        settle(doc);
        await sleep(60);
        await until(() => rootDensity() === d && tdPad() !== '' && !!td() &&
                          w.getComputedStyle(td()).paddingTop === tdPad(),
                    '密度档「' + d + '」生效');
      };
      // 基准也先推一次过渡再量：前面刚切过主题，格子可能正卡在过渡起点上。
      settle(doc);
      await sleep(60);
      const hStd = rowHeight();
      const fontStd = nameFont();
      await settleDensity('compact');
      const hCompact = rowHeight();
      ck('点「紧凑」：行变矮，档位落到 DOM 与存储',
         hCompact < hStd && rootDensity() === 'compact' && storedDensity() === 'compact'
         && byDensity('compact').getAttribute('aria-pressed') === 'true',
         'h=' + hCompact + ' 标准 ' + hStd + ' dom=' + rootDensity() + ' stored=' + storedDensity()
         + ' pad=' + w.getComputedStyle(doc.documentElement).getPropertyValue('--row-pad')
         + ' tdp=' + w.getComputedStyle(doc.querySelector('.dtable tbody td')).paddingTop
         + ' matched=' + doc.querySelectorAll('html[data-density] .dtable tbody td').length
         + ' dpb=' + w.getComputedStyle(doc.querySelector('.dtable tbody td')).paddingBlock
         + ' tables=' + doc.querySelectorAll('.dtable').length
         + ' where=' + (doc.querySelector('.dtable tbody td').closest('section,.drawer,dialog') || {className:'-'}).className
         + ' media=' + [...doc.styleSheets].map(s2 => s2.media.mediaText + (s2.href||'').slice(-18)).join(','));
      await settleDensity('roomy');
      const hRoomy = rowHeight();
      ck('点「宽松」：行变高', hRoomy > hStd, '紧凑 ' + hCompact + ' / 标准 ' + hStd + ' / 宽松 ' + hRoomy);
      ck('三档只动行高，字号不动', nameFont() === fontStd && hCompact < hStd && hStd < hRoomy,
         'font=' + fontStd + '→' + nameFont() + ' h=' + hCompact + '/' + hStd + '/' + hRoomy);
      await settleDensity('standard');
      ck('回到标准档：行高复原、存储跟着改',
         rootDensity() === 'standard' && Math.abs(rowHeight() - hStd) < 1 && storedDensity() === 'standard',
         'h=' + rowHeight() + ' 标准 ' + hStd + ' stored=' + storedDensity());
    }

    // 环形图中心那行数字必须整套落在环的洞里。
    // axe 只把它报成 incomplete（环是 <path>，它算不出数字底下是什么颜色），所以这条
    // 只能自己量：按同一套字体把文字在 canvas 上重画一遍，取真实墨迹的最远半径，
    // 再跟 path 里的内半径比。越界的后果是深色字压在深色扇区上——墨色 #14161a 叠在
    // 六种扇区色上只有 2.71–3.43，连大字号要求的 3:1 都不到。18px 时就是这个状态，
    // 当时没人发现，因为 axe 给的是 incomplete 而不是 violation。
    {
      const num = doc.querySelector('.donut-num');
      const arc = doc.querySelector('.donut path');
      if (!num || !arc) {
        ck('环形图中心数字不压扇区', false, '找不到 .donut-num 或扇区 path');
      } else {
        const st = w.getComputedStyle(num);
        const cv = doc.createElement('canvas'); cv.width = cv.height = 120;
        const g = cv.getContext('2d');
        g.font = st.fontStyle + ' ' + st.fontWeight + ' ' + st.fontSize + ' ' + st.fontFamily;
        g.textAlign = 'center'; g.textBaseline = 'alphabetic'; g.fillStyle = '#000';
        g.fillText(num.textContent, 60, 56);
        const px = g.getImageData(0, 0, 120, 120).data;
        let ink = 0;
        for (let y = 0; y < 120; y++) for (let x = 0; x < 120; x++) {
          if (px[(y * 120 + x) * 4 + 3] > 40) {
            ink = Math.max(ink, Math.hypot(x + 0.5 - 60, y + 0.5 - 60));
          }
        }
        // 内半径从 path 的圆弧命令里读（`A r_out r_out …` 之后是 `A r_in r_in …`），
        // 不写死数字：改了几何这里自动跟上。
        const radii = [...arc.getAttribute('d').matchAll(/A\s+([\d.]+)\s+([\d.]+)/g)].map(m => +m[2]);
        const rIn = radii.length ? Math.min(...radii) : NaN;
        ck('环形图中心数字不压扇区', ink > 0 && ink < rIn,
           '「' + num.textContent + '」墨迹最远 ' + ink.toFixed(2) + ' / 内半径 ' + rIn);
      }
    }

    // 门禁不写死任何一批的数字：搜索词、命中数、部门、证明条数都从 data.json 现算。
    // 写死「统计局命中 1 行」时，换一批数据命中 8 行，分面断言当场全红，
    // 看着像筛选坏了，其实是样本变了。
    const DATA = await (await fetch('data.json')).json();
    const ALL = DATA.datasets;
    const TERM = '统计';
    const hay = (r) => r.name + ' ' + r.dept + ' ' + ((r.explain || {}).text || '') + ' ' + ((r.explain || {}).why || '');
    const HIT = ALL.filter(r => hay(r).includes(TERM)).length;
    const input = doc.querySelector('input.search');
    input.value = TERM;
    input.dispatchEvent(new Event('input', { bubbles: true }));
    await sleep(500);
    const narrowed = rows(doc).length;
    ck('搜索框筛出更少行并显示命中数',
       narrowed > 0 && narrowed <= 25 && !!doc.querySelector('.filter-note'),
       '筛出 ' + narrowed + ' 行（全量命中 ' + HIT + '）');

    // 分面（W031）：格子上的数字必须是「这次命中里各有几条」，不是榜上的全量数。
    const probOpts = () => [...doc.querySelectorAll('.facet-problem .facet-opt')];
    const probNums = () => probOpts().map(el => el.querySelector('.facet-count').textContent.trim());
    // 四格必须逐格等于「命中里各有几条」，不是全量榜上的数。一条可以同时有几种问题，
    // 所以四格之和不等于命中数——按 kinds 逐格比，别用求和糊过去。
    // 顺序与 `facets::Problem::ALL` 一致：停更 / 空值高 / 整列空 / 字段不符。
    const hitsAll = ALL.filter(r => hay(r).includes(TERM));
    const kinds = [
      hitsAll.filter(r => r.stopped).length,
      hitsAll.filter(r => (r.emptyRate || 0) > 0.3).length,
      hitsAll.filter(r => (r.allEmptyCols || 0) > 0).length,
      hitsAll.filter(r => String(r.schemaKind || '').includes('不一致')).length,
    ];
    ck('问题分面计数跟着搜索走', probNums().join(',') === kinds.join(','),
       probNums().join(',') + ' 期望 ' + kinds.join(','));
    // 计数 0 的类型仍要显示（不然用户不知道「这个筛选项存在、只是这词没命中」），
    // 但必须禁用——能点却是空结果等于骗一次点击。
    const zeroIdx = probOpts()
      .map((el, i) => (+el.querySelector('.facet-count').textContent.replace(/,/g, '') ? -1 : i))
      .filter(i => i >= 0);
    ck('0 计数的问题类型仍显示但禁用',
       zeroIdx.every(i => probOpts()[i].querySelector('input').disabled)
         && probOpts().length - zeroIdx.length > 0
         && probOpts().filter((_, i) => !zeroIdx.includes(i))
              .every(el => !el.querySelector('input').disabled),
       probNums().join(' / '));
    // 搜索收窄的是数字，不是候选项。部门列表保持全量 148 个，只是只有一个格子有数——
    // 若把「搜到的行」兼作候选集，这里会只剩「宁波市统计局」一项，
    // 读者就没法在结果里换一个部门看了。
    const deptCells = () => [...doc.querySelectorAll('.facet-dept .facet-opt')];
    const cellNum = (el) => +(el.querySelector('.facet-count').textContent.replace(/,/g, '') || 0) || 0;
    ck('搜索没把没命中的部门从分面里删掉',
       deptCells().length > 1
         && deptCells().reduce((n, el) => n + cellNum(el), 0) === HIT,
       deptCells().length + ' 项，合计 ' + deptCells().reduce((n, el) => n + cellNum(el), 0));
    // 命中高亮：筛出来还不够，得标出「为什么这条在里面」。断言的是**每段 mark 的文字
    // 都属于查询词**，而不是「有 mark」——标错了位置（比如整行包一层）看着也像工作，
    // 但用户照样要自己再找一遍。
    const marks = [...doc.querySelectorAll('.row mark')];
    ck('搜到的词在行里被标出来',
       marks.length > 0 && marks.every(m => TERM.includes(m.textContent)),
       marks.length + ' 处：' + marks.map(m => m.textContent).join(' / '));
    // `<mark>` 的浏览器默认字色是黑的，不覆盖的话在深色主题里就是黑字压深底——
    // 命中还在，但看不清。断言字色跟着行内正文、底色确实有。
    if (marks.length) {
      // 两句话必须量在同一个主题下：切主题是一次异步更新，先量 mark、后量行，中间主题
      // 一翻，两边的 `--muted` 就不是一个值了——看上去像「高亮把字色改坏了」，其实是
      // 拍了两个瞬间。量完再看一眼 `data-theme`，翻过就重来一次；每次量之前先把过渡
      // 推到终点（过渡卡在起点时字色同样是旧的）。
      const themeNow = () => doc.documentElement.getAttribute('data-theme');
      const pick = () => {
        const t = themeNow();
        settle(doc);
        const mark = w.getComputedStyle(marks[0]).color;
        const host = w.getComputedStyle(marks[0].closest('.name, .meta')).color;
        return { mark, host, stable: t === themeNow() };
      };
      let m = pick();
      for (let i = 0; i < 5 && !m.stable; i++) { await sleep(80); m = pick(); }
      ck('高亮没把字色改成默认黑', m.mark === m.host, 'mark=' + m.mark + ' 行=' + m.host);
      ck('高亮有自己的底色', w.getComputedStyle(marks[0]).backgroundColor !== 'rgba(0, 0, 0, 0)',
         w.getComputedStyle(marks[0]).backgroundColor);
    }
    // 筛选进地址栏：把「搜什么」写进去，发给同事对方打开才是同一份名单。
    // 断言解码后的原文，而不是 `%E7%BB%9F…`——编码是对的、但编错了字符时，
    // 只比编码串会看不出来。
    ck('筛选命中数是 live region',
       doc.querySelector('.filter-note [role="status"]') !== null,
       doc.querySelector('.filter-note')?.textContent || '无 filter-note');
    ck('搜索词写进了地址栏', decodeURIComponent(w.location.hash).includes('q=' + TERM), w.location.hash);
    // 只出现在 AI 解读里的词（「停更」在名称、部门里一条都没有）：行里一个底纹也
    // 标不出来，所以必须给一句说明。不写这句，读者看到的是前 25 行全部「筛出来了
    // 但哪里都没高亮」，会以为筛选坏了。
    // 这个词必须只在解读里出现：名称、部门里一条都没有，才拿得到「行里没有底纹」。
    // 写死「停更」时，一批没跑解读就整个失效（0 行，断言红得像功能坏了）。
    const EXPLAIN_ONLY = (() => {
      const has = (t, hay) => hay.includes(t);
      for (const r of ALL) {
        const out = ((r.explain || {}).text || '') + ' ' + ((r.explain || {}).why || '');
        for (const m of out.matchAll(/[\u4e00-\u9fa5]{3,4}/g)) {
          const t = m[0];
          if (ALL.some(x => has(t, x.name + ' ' + x.dept))) continue;
          const n = ALL.filter(x => has(t, ((x.explain || {}).text || '') + ' ' + ((x.explain || {}).why || ''))).length;
          if (n >= 1 && n <= 24) return t;
        }
      }
      return null;
    })();
    input.value = EXPLAIN_ONLY || '';
    input.dispatchEvent(new Event('input', { bubbles: true }));
    await sleep(500);
    ck('只在解读里命中一个词（样本成立）', !!EXPLAIN_ONLY, String(EXPLAIN_ONLY));
    ck('只在解读里命中的词给出说明',
       rows(doc).length > 0
         && doc.querySelectorAll('.row mark').length === 0
         && doc.querySelectorAll('.row .hit-why').length === rows(doc).length,
       rows(doc).length + ' 行，说明 ' + doc.querySelectorAll('.row .hit-why').length + ' 处');
    input.value = '';
    input.dispatchEvent(new Event('input', { bubbles: true }));
    await sleep(500);
    ck('清除筛选恢复 25 行', rows(doc).length === 25, txt(doc));
    ck('清空搜索后地址栏也干净了', !/[?&]q=/.test(w.location.hash), w.location.hash);

    // 排序也进地址栏。排序不改行数，只看分段控件（W033）与 URL 对不对得上。
    // 这一块测的是「控件形态 + 两条真实入口」：鼠标点、左右方向键。方向键那半边
    // 是纯靠 native 单测盖不全的——单测验的是 `step` 的返回值，验不到把键接到
    // 视图上的 `on:keydown` 有没有接错事件名。
    const segGroup = () => doc.querySelector('.filters-row .seg');
    const segBtns = () => [...(segGroup() || doc).querySelectorAll('.seg-btn')];
    const segOn = () => segBtns()
      .filter(b => b.getAttribute('aria-pressed') === 'true')
      .map(b => b.dataset.key).join(',');
    ck('排序组是 role=group 且带组名',
       !!segGroup()
         && segGroup().getAttribute('role') === 'group'
         && segGroup().getAttribute('aria-label') === '排序方式',
       segGroup() ? segGroup().getAttribute('role') + '/' + segGroup().getAttribute('aria-label') : '没有 .seg');
    ck('排序是并排的三段', segBtns().length === 3, segBtns().length + ' 段');
    ck('默认选中第一段', segOn() === 'score', segOn() || '一格都没按下');
    // 整组只有一个 Tab 位：三格都能 Tab 到的话，想跳过排序得连按三下。
    ck('整组只有一个 Tab 位',
       segBtns().filter(b => b.tabIndex === 0).length === 1 && segBtns()[0].tabIndex === 0,
       segBtns().map(b => b.dataset.key + '=' + b.tabIndex).join(' '));
    segBtns()[2].click();
    await sleep(400);
    ck('排序写进地址栏', /[?&]sort=lag\b/.test(w.location.hash), w.location.hash);
    ck('按下态跟着换到第三段', segOn() === 'lag', segOn());
    // 合成 keydown 打在组上（`on:keydown` 是 DOM 监听器，能收到）：末段右键回绕
    // 到首段，值也跟着走——焦点搬不搬的细节由 `focus_key` 负责，这里只钉住值。
    segGroup().dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }));
    await sleep(400);
    ck('右方向键从末段回绕到首段', !/[?&]sort=/.test(w.location.hash) && segOn() === 'score',
       segOn() + ' hash=' + w.location.hash);
    segGroup().dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowLeft', bubbles: true }));
    await sleep(400);
    ck('左方向键从首段回绕到末段', /[?&]sort=lag\b/.test(w.location.hash) && segOn() === 'lag',
       segOn() + ' hash=' + w.location.hash);
    segBtns()[0].click();
    await sleep(400);
    ck('默认排序不写进地址栏', !/[?&]sort=/.test(w.location.hash), w.location.hash);

    // 分面（W031）：问题类型那组的复选框 → 地址栏 → 全新导航回来，状态要跟着 URL 走。
    // 少了 prop:checked 这一步，症状是「链接里明明写着 fpr=st，列表也筛了，
    // 但分面里一个都没勾」——读者会以为自己点错了。
    const hitOf = (t) => {
      const m = t.match(/筛出\s*([\d,]+)\s*条/);
      return m ? parseInt(m[1].replace(/,/g, ''), 10) : -1;
    };
    // 命中数只在 `.filter-note` 里；`txt()` 取的是分页条，扫不到那句。
    const noteHit = () => hitOf((doc.querySelector('.filter-note') || {}).textContent || '');
    const probBoxes = () => [...doc.querySelectorAll('.facet-problem .facet-opt input[type="checkbox"]')];
    probBoxes()[0].click(); await sleep(400);
    ck('勾「停更」写进地址栏', /[?&]fpr=st\b/.test(w.location.hash), w.location.hash);
    ck('勾「停更」后列表被筛', !!doc.querySelector('.filter-note'), txt(doc));
    const stHit = noteHit();
    w.location.hash = '#/?fpr=st,em'; await sleep(600);
    const pb = probBoxes();
    ck('带筛选的链接勾上了对应选项',
       pb.length === 4 && pb[0].checked && pb[1].checked && !pb[2].checked && !pb[3].checked,
       pb.map(x => x.checked).join(',') + ' hash=' + w.location.hash);
    // 注意断的是「总条数变少」，不是「首页行数变少」：筛完还剩 359 条时，
    // 首页照样是 25 行，按行数断会红得莫名其妙。
    const note = (doc.querySelector('.filter-note') || {}).textContent || '';
    const hit = parseInt(((note.match(/筛出\s*([\d,]+)\s*条/) || [0, '0'])[1]).replace(/,/g, ''), 10);
    ck('带筛选的链接命中的总数变少', hit > 0 && hit < 500, hit + ' 条 | ' + note);
    // 同组多选取或：再勾一类只是把候选集扩大，命中数不能让变小，也不该是两数相加。
    ck('同组多选取或：加选一类问题不会让命中变少',
       stHit > 0 && hit >= stHit, '停更 ' + stHit + ' → 停更或空值高 ' + hit);
    // 计数与候选是两件事：部门列表仍是全量，但格子只数「问题维通过的那几条」。
    const deptSum = deptCells().reduce((n, el) => n + cellNum(el), 0);
    ck('部门分面的数字加起来等于命中数', deptCells().length > 1 && deptSum === hit,
       deptCells().length + ' 项，合计 ' + deptSum + ' / 命中 ' + hit);
    const zeroCells = deptCells().filter(el => cellNum(el) === 0);
    ck('计数为 0 的部门仍显示但禁用',
       zeroCells.length > 0 && zeroCells.every(el => el.querySelector('input').disabled
         && el.getBoundingClientRect().height > 0),
       zeroCells.length + ' 个 0 计数 / 共 ' + deptCells().length);
    ck('有命中的部门可以点',
       deptCells().some(el => cellNum(el) > 0 && !el.querySelector('input').disabled), '');

    // 跨维度取且：再选一个部门，命中数就是那个格子上的数字，不是两维相加。
    // 重渲染会换掉节点，取消时要按名字重新找，不能拿旧的元素引用再点一次。
    const firstOk = deptCells().find(el => cellNum(el) > 0 && !el.querySelector('input').disabled);
    const want = cellNum(firstOk);
    const wantName = firstOk.querySelector('.facet-name').textContent;
    firstOk.querySelector('input').click(); await sleep(500);
    const afterDept = noteHit();
    ck('部门与问题取且：命中数等于该部门格子的数',
       afterDept === want && want <= hit,
       '格子 ' + want + ' / 实际 ' + afterDept + ' | ' + (doc.querySelector('.filter-note') || {}).textContent);
    const again = deptCells().find(el => el.querySelector('.facet-name').textContent === wantName);
    again.querySelector('input').click(); await sleep(500);
    ck('再点一次取消部门，回到只看问题类型', noteHit() === hit, noteHit() + ' / ' + hit);

    // 筛选状态下进详情再回来：列表和勾选框都得在，地址栏也要把筛选写回去。
    await openRow(doc, 0);
    ck('筛选状态下点进详情', !!doc.querySelector('.detail-title'),
       doc.querySelector('h1')?.textContent || '?');
    w.location.hash = '#/'; await sleep(600);
    ck('详情返回后筛选还在', !!doc.querySelector('.filter-note'), txt(doc));
    // 写回地址栏时逗号会被再编码一层（`fpr=st%2Cem`），两种写法都要认：
    // 只断未编码的那个逗号，会在“筛选其实还看着”的情况下报红。
    ck('详情返回后筛选写回地址栏', /[?&]fpr=st(,|%2C)em\b/.test(w.location.hash), w.location.hash);

    const clearBtn = [...doc.querySelectorAll('button.linkbtn')].find(x => x.textContent.includes('清除筛选'));
    clearBtn.click(); await sleep(400);
    ck('清除筛选把地址栏里的筛选键也清了',
       !/[?&](q|dept|st|em|mm|fdp|fpr)=/.test(w.location.hash), w.location.hash);
    ck('清除筛选后恢复 25 行', rows(doc).length === 25, rows(doc).length + ' 行');

    // 零结果空状态（W036）。筛到 0 条时这块原本是彻底空的：行没有、分页条也不渲染
    // （只有一页时 `pager_nav` 返回 `None`），读者面前一片空白，唯一提到「0」的
    // 是上面那行小字——很容易读成「网站坏了」。三段文案各答一题，逐字断言。
    // 清筛选会写地址栏，触发一次重建——上面取的 `input` 已经是旧节点，
    // 往旧节点上写 `value` 不会给到页面（症状就是这里一行都没筛）。用前重新查。
    const box = doc.querySelector('input.search');
    box.value = 'zzzz';
    box.dispatchEvent(new Event('input', { bubbles: true }));
    await sleep(500);
    const emptyText = (sel) => (doc.querySelector(sel) || {}).textContent || '';
    ck('筛出 0 条时列表区换成空状态，不是一片空白',
       rows(doc).length === 0 && !!doc.querySelector('.board .empty'), rows(doc).length + ' 行');
    ck('空状态第一段：为什么空',
       emptyText('.empty-why') === '这组筛选在目录里没命中任何一条。', emptyText('.empty-why'));
    // 第二段必须带目录总数：没有分母的「0」读起来就像「没有这条数据」。
    ck('空状态第二段：数据还在，并给出目录总数',
       /目录里\s*500\s*条还在/.test(emptyText('.empty-not-lost')), emptyText('.empty-not-lost'));
    ck('空状态第三段：给一条退路，带按钮',
       emptyText('.empty-way-out').includes('去掉一两个条件')
         && !!doc.querySelector('.empty-way-out button.linkbtn'), emptyText('.empty-way-out'));
    ck('零结果时不渲染分页条', !doc.querySelector('.pager'), txt(doc));
    doc.querySelector('.empty-way-out button.linkbtn').click();
    await sleep(500);
    ck('空状态里的清除筛选回到 25 行、空状态消失',
       rows(doc).length === 25 && !doc.querySelector('.empty'), rows(doc).length + ' 行');
    ck('空状态里的清除筛选把地址栏也清了',
       !/[?&](q|dept|st|em|mm|fdp|fpr)=/.test(w.location.hash), w.location.hash);

    await click(doc, '下一页');
    ck('榜单点下一页', txt(doc).includes('第 26-50 条') && nums(doc)[0] === '26',
       txt(doc) + ' 首行=' + nums(doc)[0]);
    await jump(doc, 20);
    ck('榜单跳到第 20 页', txt(doc).includes('第 476-500 条') && nums(doc)[0] === '476', txt(doc));
    ck('翻页后地址栏记下了页码', /[?&]p=20\b/.test(w.location.hash), w.location.hash);
    // 证明不是每行都有（证明 ⊆ 证据），先在本页找一条有证明的再进详情：
    // 挑到没有证明的行，`d-proof` 这一整段本来就不渲染，七段断言会假红。
    {
      const provedIdx = rows(doc).findIndex((r) => r.querySelector('[data-proof], .proofmark, .rowlink')
        && /证明/.test(r.textContent));
      await openRow(doc, provedIdx >= 0 ? provedIdx : 0);
      ck('榜单行里有带证明的（七段里的 d-proof 才有对象）', provedIdx >= 0, '本页 ' + rows(doc).length + ' 行');
    }
    ck('榜单行进详情', !!doc.querySelector('.detail-title') && !!doc.querySelector('#d-evidence'),
       doc.querySelector('h1')?.textContent || '?');
    // 详情页的信息架构（W039）：结论 → 凭据 → 原始材料，七段各有固定锚点。
    // 位置用 `compareDocumentPosition` 判，不数 `offsetTop`——视口高度与 sticky
    // 顶栏都会让绝对像素漂。
    {
      const order = ['d-verdict', 'd-dims', 'd-explain', 'd-schema', 'd-evidence', 'd-proof', 'd-raw'];
      const els = order.map((i) => doc.getElementById(i));
      ck('详情七段齐全且按结论 → 凭据 → 原材料排',
         els.every(Boolean) && els.slice(1).every((e, k) => !!(els[k].compareDocumentPosition(e) & 4)),
         order.join(' → '));
      ck('每段都带 tabindex=-1，锚点落下后焦点可以进去',
         els.every((e) => e && e.getAttribute('tabindex') === '-1'),
         els.map((e) => e && e.getAttribute('tabindex')).join(','));
      ck('维度卡带核对入口，指向声明对照或证据',
         [...doc.querySelectorAll('.dim-ev')].length === 5
           && [...doc.querySelectorAll('.dim-ev')].every((a) => /\?s=d-/.test(a.getAttribute('href') || '')),
         [...doc.querySelectorAll('.dim-ev')].map((a) => a.getAttribute('href')).join(' '));
      const raw = doc.getElementById('d-raw');
      ck('原始响应段列出两个落盘文件', !!raw && raw.querySelectorAll('a.raw-file').length === 2,
         raw ? raw.textContent.slice(0, 80) : '缺段');
    }

    // 浏览器内重算（W044）：点下去必须真的取回两份原始字节、算完、明说「哈希一致」。
    // 失败面板只在失败时出现；成功后按钮要回到可点状态——重试是幂等的，能再跑一遍。
    {
      const vb = doc.querySelector('#d-evidence .verify button.btn');
      ck('证据段有重算按钮', !!vb && vb.textContent.includes('重算'), vb ? vb.textContent : '无');
      if (vb) {
        vb.click();
        const ok = await until(() => !!doc.querySelector('#d-evidence .verify .chip.ok'), '重算结果', 140);
        const badge = doc.querySelector('#d-evidence .verify .chip.ok');
        ck('重算结果明说哈希一致并印出 64 位哈希',
           ok && badge.textContent.includes('哈希')
             && /^[0-9a-f]{64}$/.test((doc.querySelector('#d-evidence .verify .mono-sm') || {}).textContent || ''),
           (doc.querySelector('#d-evidence .verify') || {}).textContent || '没出结果');
        ck('重算成功后不出现失败面板', !doc.querySelector('#d-evidence .verify-fail'), '');
        ck('重算完按钮回到可点，能再跑一遍',
           !vb.disabled && vb.textContent.includes('重算'),
           'disabled=' + vb.disabled + ' 文案=' + vb.textContent);
        ck('证据段有带「复制」的按钮（走 platform 剪贴板）',
           [...doc.querySelectorAll('#d-evidence button.btn')].some(b => b.textContent.includes('复制')),
           [...doc.querySelectorAll('#d-evidence button.btn')].map(b => b.textContent).join(' / '));
      }
    }
    w.location.hash = '#/'; await sleep(500);
    ck('详情返回保留页码', txt(doc).includes('第 476-500 条'), txt(doc));
    ck('返回后页码也写回了地址栏', /[?&]p=20\b/.test(w.location.hash), w.location.hash);

    // 「把链接发给同事」：一次全新导航，只靠地址栏的 p 决定落在第几页。
    // 这条走的是和刷新 / 收藏 / 分享完全相同的路径，比重新点一遍按钮更有意义。
    w.location.hash = '#/?p=8'; await sleep(500);
    ck('带 p=8 的链接直接落到第 8 页', txt(doc).includes('第 176-200 条'),
       txt(doc) + ' hash=' + w.location.hash);

    // 详情页的部门标签是 `#/?dept=…` 的唯一生产点。本轮把部门从单选下拉改成了
    // 分面多选，读取路径变成 `Selection::parse`（仍然认老键，写回时换成 `fdp`），
    // 这条路必须还能走通——它没有单测，只靠这一条浏览器断言。
    w.location.hash = '#/'; await sleep(500);
    await openRow(doc, 0);
    const deptChip = doc.querySelector('a.chip[title="回目录，只看这个部门"]');
    ck('详情页有部门标签', !!deptChip, deptChip ? deptChip.textContent : '无');
    if (deptChip) {
      const chipDept = deptChip.textContent.trim();
      deptChip.click(); await sleep(600);
      ck('点部门标签跳回榜单并筛好',
         /[?&](dept|fdp)=/.test(w.location.hash) && !!doc.querySelector('.filter-note'), w.location.hash);
      // 换筛选必须回第 1 页。这条曾经挂着：在第 8 页点部门标签，地址栏留下一份
      // `?dept=X&p=8`，而那个部门可能一共才 3 条——页面被 clamp 到末页，
      // URL 却写着第 8 页，看着就是坏的。
      // 只剩几行时压根没有分页条，所以「第 1-N 条」不能当唯一依据：
      // 没有分页条本身也证明在第 1 页（一页装得下）。
      ck('换筛选回到第 1 页，不带残留页码',
         !/[?&]p=/.test(w.location.hash) &&
           (!doc.querySelector('.pager') || /第 1-[\d,]+ 条/.test(txt(doc))),
         txt(doc) + ' hash=' + w.location.hash);
      const pickedChips = [...doc.querySelectorAll('.facet-dept .facet-opt.on .facet-name')]
        .map(x => x.textContent.trim());
      ck('部门分面跟着选中',
         pickedChips.length === 1 && pickedChips[0] === chipDept,
         '选中=' + pickedChips.join(' / ') + ' 标签=' + chipDept);
      const clear2 = [...doc.querySelectorAll('button.linkbtn')].find(x => x.textContent.includes('清除筛选'));
      clear2.click(); await sleep(400);
      ck('部门筛选也能清掉', rows(doc).length === 25 && !/[?&](dept|fdp)=/.test(w.location.hash),
         rows(doc).length + ' 行 hash=' + w.location.hash);
    }

    // ② 部门索引：总条数从页面自己读（它印的是全目录的部门数，不在 data.json 的
    // 500 行里），页数跟着算——写死 2,500 / 100 页，目录一涨就红成「索引坏了」。
    if (await route(w, doc, '#/depts', d => d.querySelectorAll('.deptcard').length === 25, '部门索引')) {
      const mDept = txt(doc).match(/共\s*([\d,]+)\s*条/);
      const DEPTS = mDept ? +mDept[1].replace(/,/g, '') : NaN;
      ck('部门索引首页读到总条数', DEPTS > 25, txt(doc));
      await click(doc, '下一页');
      ck('部门索引点下一页', txt(doc).includes('第 26-50 条'), txt(doc));
      const DEPT_PAGES = Math.ceil(DEPTS / 25);
      await jump(doc, DEPT_PAGES);
      const next = [...doc.querySelectorAll('.pgbtn')].find(x => x.textContent.includes('下一页'));
      const from = (DEPT_PAGES - 1) * 25 + 1;
      ck('部门索引跳末页',
         txt(doc).includes('第 ' + from.toLocaleString('en-US') + '-' + DEPTS.toLocaleString('en-US') + ' 条')
           && next.disabled,
         txt(doc));
    }

    // ③ 证明索引：条数跟着产物走（`proof ⊆ evidence`，一批比一批少），
    // 末页行数与序号也现算：写死 391 / 16 页，换批就红成「索引坏了」。
    const PROOFS = DATA.summary.proofCount;
    const PROOF_PAGES = Math.max(1, Math.ceil(PROOFS / 25));
    const PROOF_LAST = PROOFS - (PROOF_PAGES - 1) * 25;
    // 序号列印的是证据榜上的全局名次（证明是证据的子集，位置不动）
    if (await route(w, doc, '#/proofs', d => d.querySelectorAll('.board .row').length === Math.min(25, PROOFS), '证明索引')) {
      ck('证明索引首页', txt(doc).includes('共 ' + PROOFS + ' 条') && nums(doc)[0] === '1', txt(doc));
      await jump(doc, PROOF_PAGES);
      ck('证明索引末页',
         rows(doc).length === PROOF_LAST && nums(doc).at(-1) === String(DATA.summary.evidenceCount),
         rows(doc).length + ' 行, ' + nums(doc)[0] + '..' + nums(doc).at(-1));
    }

    // ④ 单个部门：取榜上行数最多的那个部门（不写死慈溪市——本批榜上根本没有它）。
    // 一条都装不下时 `.pager-count` 不渲染（分页条不是必有），所以数量断言要看两档：
    // 有分页就比翻页后的行数与区间，单页就比「榜在、行数对」。
    const busiest = (() => {
      const n = new Map();
      for (const r of ALL) if (r.dept) n.set(r.dept, (n.get(r.dept) || 0) + 1);
      return [...n.entries()].sort((a, b) => b[1] - a[1])[0] || ['', 0];
    })();
    const [DN, DCNT] = busiest;
    const DPAGES = Math.max(1, Math.ceil(DCNT / 25));
    if (DN && await route(w, doc, '#/dept/' + encodeURIComponent(DN),
                          d => d.querySelectorAll('.board .row').length === Math.min(25, DCNT), '部门页')) {
      ck('部门页带着本部门自己的榜',
         !!doc.querySelector('.board') && rows(doc).length === Math.min(25, DCNT),
         rows(doc).length + ' 行 / ' + DCNT);
      if (DPAGES > 1) {
        await click(doc, '下一页');
        const rest = DCNT - 25;
        ck('部门页第二页只剩 ' + rest + ' 行',
           rows(doc).length === rest && txt(doc).includes('第 26-' + DCNT + ' 条'), txt(doc));
      } else {
        ck('单页装得下就不出分页条', !doc.querySelector('.pager-count'), txt(doc));
      }
    }

    // ⑤ 判定规则：10 条检查项 + 计分方式必须与 score() 一致
    if (await route(w, doc, '#/checks', d => d.querySelectorAll('.checktable tbody tr').length === 10, '判定规则')) {
      ck('判定规则 10 行', d10(doc) === 10, d10(doc) + ' 行');
      // 曾经按 `weight == 0` 判断「不计分」，于是空值率那项被印成「只标注」，
      // 而它按斜率最多贡献 3 分——同一行的 note 还写着「按空值率×6 计分」。
      // 两列互相打脸，页面自己没有任何东西会报错（D47）。
      const ruleCell = (id) => {
        const tr = [...doc.querySelectorAll('.checktable tbody tr')]
          .find(x => x.textContent.includes(id));
        return tr ? tr.lastElementChild.textContent.trim() : '(找不到 ' + id + ')';
      };
      ck('空值率按斜率计分，不是只标注', ruleCell('empty-rate-high') === '按斜率', ruleCell('empty-rate-high'));
      ck('逾期项确实只标注', ruleCell('overdue-claim') === '只标注', ruleCell('overdue-claim'));

      // 确权卡 / 合规表：批次级产物，`export` 读到就嵌进 data.json。
      // 冻结产物里没有这一档时，页面必须**明说**「这批没生成清单」——
      // 整块消失会被读成「这批没有确权问题」，而真实原因只是这一段还没跑。
      const provHead = [...doc.querySelectorAll('h2')]
        .find(x => x.textContent.includes('确权预检卡'));
      ck('检查项页底部有确权与合规清单区', !!provHead);
      if (provHead) {
        const sec = provHead.closest('section');
        const hasList = !!sec.querySelector('.boundary-item');
        const says = (sec.textContent || '').includes('这批没生成清单');
        ck('有清单就印项，没清单就说清为什么',
           hasList || says,
           hasList ? sec.querySelectorAll('.boundary-item').length + ' 项'
                   : (says ? '空态有解释' : '既没项也没解释'));
        if (hasList) {
          ck('免责声明逐字在表里（不构成结论）',
             (sec.textContent || '').includes('不构成确权、合规或法律结论'));
        }
      }
    }

    // ⑥ 机器证明详情：PASS 印章 + 原文里的真定理
    // W045 起这一页不只列结论摘要，而是把 `TopProofs.lean` 按真实行号排出来，
    // 定理名做成 `?t=<名字>` 的固定链接。所以断言要看那个链接而不是旧版的
    // `pre[aria-label="定理示例"]`——否则页面改好了、断言还停在旧结构上。
    if (await route(w, doc, '#/proof/' + encodeURIComponent('HuZoVx_QGmxtyEgbHu_Ulw=='),
                    d => !!d.querySelector('.pass-card'), '证明详情')) {
      const stamp = doc.querySelector('.pass-card .stamp');
      const theoremLink = doc.querySelector('.lean-lines .theorem');
      ck('证明详情 PASS + 真定理（名字是可点的固定链接）',
         !!stamp && !!theoremLink && (theoremLink.getAttribute('href') || '').includes('?t='),
         (stamp?.textContent || '?') + ' / 定理=' +
           (theoremLink?.textContent || '找不到 .lean-lines .theorem'));
    }

    // ⑦ 载入自己的 data.json / 恢复展板：真正的文件输入，不是改内部状态
    if (await route(w, doc, '#/', d => d.querySelectorAll('.board .row').length === 25, '回到榜单')) {
      // 用最小合法导出（model.rs 的 parse_uploaded_data 认这个形状），不走 1MB 的
      // 线上 data.json——无头 Chrome 的虚拟时钟会把等待快进，大文件读取来不及完成。
      const res = '{"datasets":[],"total":0}';
      // File / Event 必须从 iframe 自己的 realm 造：跨 realm 的对象赋给 input.files
      // 读回来长度也是 1，但 Leptos 绑在 iframe 文档上的监听收不到这个事件。
      const dt = new w.DataTransfer();
      dt.items.add(new w.File([res], 'mine.json', { type: 'application/json' }));
      const file = doc.querySelector('.load-btn input');
      file.files = dt.files;
      file.dispatchEvent(new w.Event('change', { bubbles: true }));
      // 先发一个**真实网络请求**再轮询。
      //
      // 这不是凑数：`--virtual-time-budget` 用的是 pause-if-network-fetches-pending
      // 策略——有真实请求在飞时虚拟时钟**暂停**，真实时间才会真的流逝，而
      // `File.text()` 正是靠真实异步完成的。少了这一下，轮询本身也可能被快进。
      await fetch('./index.html', { cache: 'no-store' }).catch(() => {});
      // 不等固定时长：无头 Chrome 的虚拟时钟会把 sleep 快进，而文件读取 + 解析是
      // 真实异步——写死 900ms 会偶尔判红（实测 20 次里挂 1 次）。轮询到条件成立，
      // 超时才判失败：门禁要么稳定绿，要么稳定红，红绿随机会让人直接绕过它。
      //
      // 轮询次数必须给足：Chrome 带 `--virtual-time-budget`，`setTimeout` 会被
      // **快进**，40 次 ×150ms 在虚拟时间里瞬间跑完，真实时间只过了几毫秒——
      // 而 `File.text()` 是真实异步 IO，回调还没轮到就被判红了（实测约 1/5 概率）。
      // 改成 400 次 ×30ms：虚拟时间总共 12s（预算 120s 装得下），轮询轮次多十倍，
      // 给真实 IO 的机会也多十倍。这里要的是「等得到」，不是「等得准」。
      const waitText = async (pred, tries = 400) => {
        for (let i = 0; i < tries; i++) { if (pred()) return true; await sleep(30); }
        return pred();
      };
      const loaded = await waitText(() =>
        (doc.querySelector('.top-meta')?.textContent || '').includes('你载入的 mine.json'));
      ck('载入我的 data.json', loaded && !!doc.querySelector('.load-notice'),
         (doc.querySelector('.top-meta')?.textContent || '?') +
         ' / error=' + (doc.querySelector('.load-error')?.textContent || '无') +
         ' / files=' + (file.files?.length || 0));
      // 坏文件（W025）：面板必须说清归哪一边、给下一步、诊断串里带文件名，
      // 并且**不许**出现重试按钮——重发同一份坏文件是原地打转。
      //
      // 唯一能把它调出来的入口就是这里：面板只在失败时挂载，不点这一下，
      // 「错误态」等于没验（这正是 D39 说的「自动化证明不了按钮按下去有用」）。
      const bad = new w.DataTransfer();
      bad.items.add(new w.File(['{"datasets":[{"id":"a"}]}'], 'broken.json', { type: 'application/json' }));
      file.files = bad.files;
      file.dispatchEvent(new w.Event('change', { bubbles: true }));
      const panelUp = await waitText(() => !!doc.querySelector('.load-error .errpanel-head'));
      const side = doc.querySelector('.load-error .errpanel-head .chip')?.textContent || '';
      const diag = doc.querySelector('.load-error .errpanel-pre')?.textContent || '';
      const btns = [...doc.querySelectorAll('.load-error .errpanel-actions button')].map(b => b.textContent);
      ck('坏文件给出「你的文件」面板且带诊断串',
         panelUp && side.includes('你的文件') && diag.includes('broken.json') &&
         !!doc.querySelector('.load-error[role="alert"] .errpanel-next'),
         side + ' / ' + diag.split('\n').slice(0, 3).join(' / '));
      ck('坏文件不给重试按钮（重发同一份没用）',
         panelUp && !btns.includes('重试'), '按钮=' + JSON.stringify(btns));
      doc.querySelector('.load-reset')?.click();
      const restored = await waitText(() =>
        doc.querySelector('.top-meta')?.textContent === '本站展板数据');
      ck('恢复展板', restored, doc.querySelector('.top-meta')?.textContent || '?');
    }
  // 结构自检：T049 把行从 a.row 拆成 div.row > a.rowlink 时，走查脚本没跟着改，
  // 页面渲染正常、门禁却报「白屏」，查了很久才定位不是产品坏而是门禁坏。
  // 这里直接断言真实页面的首行就是当前结构；结构再漂移时红在这里，
  // 一眼看出是「dom 结构变了」而不是「页面白屏了」。
  //
  // W026 又把 div.row 换成表格行 tr.row（列定义驱动，表头得是 th 才有 scope/aria-sort）。
  // 所以断言的是「行在表体里 + 名字仍是可点的 a.rowlink」，标签名收成 {TR}：
  // 再换容器时这里仍然只红一次，且红的原因写得出来。
  w.location.hash = '#/'; await sleep(500);
  const firstRow = doc.querySelector('.board tbody .row');
  ck('榜单行是表格行且内含 a.rowlink',
     !!firstRow && firstRow.tagName === 'TR' && !!firstRow.querySelector('a.rowlink'),
     firstRow ? firstRow.tagName + ' / link=' + !!firstRow.querySelector('a.rowlink') : '无行');

  // 导出当前筛选（W038）：按钮必须挂在表格上方的导出条里，说明里的条数必须等于
  // **筛出来的条数**（不是整批）。这里不点按钮——无头 Chrome 要另配下载目录才落盘，
  // 文件内容由 `export_csv` 的 native 单测盯（转义、BOM、行数）。
  // 这一条要防的仍是那次「导出全量」：两个数字对不上，说明按钮读的不是这一屏。
  const deptBox = doc.querySelector('.facet-dept .facet-opt input[type="checkbox"]');
  if (deptBox) { deptBox.click(); await sleep(400); }
  const hitN = (doc.querySelector('.filter-note [role="status"] b')?.textContent || '').trim();
  const expMatch = (doc.querySelector('.board-tools .coverage')?.textContent || '').match(/这 ([\d,]+) 条/);
  const expN = expMatch ? expMatch[1].replace(/,/g, '') : '';
  const expBtns = [...doc.querySelectorAll('.board-tools button')];
  ck('导出条在表格上方，条数等于筛出数',
     !!doc.querySelector('.board-tools') && !!hitN && !!expN && expN === hitN &&
       expBtns.length === 2 && expBtns.every(b => !b.disabled),
     '筛出=' + (hitN || '?') + ' / 说明=' + (expN || '无') + ' / 按钮=' + expBtns.length);
  if (deptBox) { deptBox.click(); await sleep(400); }

  // W035：三个读数（样本量 / 空值率 / 停更天数）要等宽、右对齐、列宽一致，
  // 缺值印破折号占位。断言一律按类名 `.cell-num` 写，不按 td 序号——
  // 列的增删只该红在这里的「三格」，不该让整段按 `td:nth-child(4)` 逐个失配。
  if (firstRow) {
    const reading = sel => [...doc.querySelectorAll('.row ' + sel)];
    const cells = [...firstRow.querySelectorAll('.cell-num')];
    const aligned = cells.every(c => w.getComputedStyle(c.closest('td')).textAlign === 'right');
    const mono = cells.every(c => /mono|Menlo|Consolas/i.test(w.getComputedStyle(c).fontFamily));
    const tab = cells.every(c => /tabular-nums/.test(w.getComputedStyle(c).fontVariantNumeric || ''));
    ck('三个读数是等宽数字且右对齐', cells.length === 3 && aligned && mono && tab,
       cells.length + ' 格 / 右对齐=' + aligned + ' 等宽=' + mono + ' tabular=' + tab);

    // 列宽固定：同一列跨行宽度一致，换内容不抽动。格子序号=列序（序号列占 0）。
    const COLS = { sample: 2, empty: 3, lag: 4 };
    const widths = Object.entries(COLS).map(([k, i]) => {
      const ws = rows(doc).slice(0, 5).map(r => {
        const td = r.querySelectorAll('td')[i];
        return td ? +td.getBoundingClientRect().width.toFixed(1) : 0;
      });
      return [k, Math.max(...ws) - Math.min(...ws)];
    });
    ck('读数三列跨行等宽', widths.every(([, d]) => d < 0.6),
       widths.map(([k, d]) => k + ' Δ=' + d.toFixed(1)).join(' '));

    // 缺值必须占位：这一批没有缺值，但「格子里是空串」与「印了破折号」要分得开。
    const blanks = cells.concat(reading('.cell-num')).filter(c => !c.textContent.trim());
    ck('读数格没有空串格', blanks.length === 0, blanks.length + ' 格为空');

    // 状态只用点和左侧描边，不整行变色：25 行整片染色时读者分不出哪行值得看。
    const flagged = doc.querySelectorAll('.row.bad, .row.warn').length;
    ck('行内状态是色块点',
       doc.querySelectorAll('.row .row-dot').length === flagged
         && doc.querySelectorAll('.row.bad .row-dot.bad').length > 0,
       '带点 ' + doc.querySelectorAll('.row .row-dot').length + ' / 有状态 ' + flagged);
    const bg = w.getComputedStyle(firstRow).backgroundColor;
    ck('整行不靠背景色表状态', bg === 'rgba(0, 0, 0, 0)', bg);

    // 窄屏：390px 下最右一列不许被压扁截断。表自己横滚（`.tablewrap`），
    // 页面不许跟着左右晃（后者归 ui-shots，这里只钉住「列还在、能滚到」）。
    f.style.width = '390px'; await sleep(500);
    const wrap = doc.querySelector('.board .tablewrap');
    const lastTd = rows(doc)[0]?.querySelectorAll('td');
    const lastW = lastTd ? +lastTd[lastTd.length - 1].getBoundingClientRect().width.toFixed(1) : 0;
    const pageW = doc.documentElement.scrollWidth;
    ck('390px 下最右一列不被截',
       lastW >= 280 && !!wrap && wrap.scrollWidth > wrap.clientWidth + 1,
       '末列=' + lastW + ' 表内滚=' + (wrap ? wrap.scrollWidth + '/' + wrap.clientWidth : '无容器'));
    ck('390px 下页面不横向溢出', pageW <= 391, 'scrollWidth=' + pageW);
    f.style.width = '1300px'; await sleep(300);
  } else {
    ck('三个读数是等宽数字且右对齐', false, '没有首行');
  }

  // ⑧ 批次对比页（W051）：并排两批、差值方向、同批提示、缺批引导。
  //
  // 线上那份产物只攒了一条历史，两批并排在真实数据上根本走不到；这里用一份只有
  // 三条历史的最小导出把「将来攒到两批之后」这一页先走一遍。三条里第一条体检条数
  // 是 0，专门用来走「零基没有百分比」那一格。
  if (await route(w, doc, '#/', d => d.querySelectorAll('.board .row').length === 25, '回到目录')) {
    const loadHistory = async (text) => {
      const dt = new w.DataTransfer();
      dt.items.add(new w.File([text], 'hist.json', { type: 'application/json' }));
      const file = doc.querySelector('.load-btn input');
      file.files = dt.files;
      file.dispatchEvent(new w.Event('change', { bubbles: true }));
      await fetch('./index.html', { cache: 'no-store' }).catch(() => {});
      for (let i = 0; i < 400; i++) {
        if ((doc.querySelector('.top-meta')?.textContent || '').includes('hist.json')) return true;
        await sleep(30);
      }
      return false;
    };
    const hist = (pts) => JSON.stringify({ datasets: [], total: 0, history: pts });
    const three = [
      { date: '2026-11-07', audited: 0, withPreview: 0, lagOver90: 0, mismatch: 0,
        allEmpty: 0, stopped: 0, emptyOver30: 0 },
      { date: '2026-11-14', audited: 100, withPreview: 80, lagOver90: 12, mismatch: 4,
        allEmpty: 3, stopped: 2, emptyOver30: 1 },
      { date: '2026-11-21', audited: 120, withPreview: 70, lagOver90: 9, mismatch: 4,
        allEmpty: 2, stopped: 2, emptyOver30: 0 },
    ];
    if (await loadHistory(hist(three))) {
      ck('载入带历史的导出', true, doc.querySelector('.top-meta')?.textContent || '?');
      w.location.hash = '#/compare';
      // 等选择器真的挂上，而不是睡一个固定时长：载入回执（`top-meta`）先落地、
      // 数据信号后到，中间这一空档里对比页看见的仍是「只有一批」，`#cmp-a` 还不存在，
      // 下面第一句读 `.value` 就是一个 null 上的 TypeError——整个走查会就此中断，
      // 后面的段一条都跑不到（表现为只有一行白屏）。
      if (!await until(() => !!doc.querySelector('#cmp-a') && !!doc.querySelector('#cmp-b'),
                       '对比页的两个批次选择')) { done(); return; }
      await sleep(300);

      // 顶栏那一项要亮着：新页没进导航的话，读者只能靠改地址栏找到它。
      const litNav = doc.querySelector('.top-nav a[aria-current="page"]');
      ck('顶栏「对比」亮着', !!litNav && litNav.textContent.trim() === '对比',
         litNav ? litNav.textContent : '一项都没亮');
      ck('对比页有面包屑与标题', !!doc.querySelector('.cmp') &&
         (doc.querySelector('.detail-title')?.textContent || '').includes('两批并排'),
         doc.querySelector('h1')?.textContent || '?');

      // 缺省两批：最新一条放 B、前一条放 A。七行指标全在。
      const rowsOf = () => [...doc.querySelectorAll('.cmptable tbody tr')];
      ck('缺省选到最近两批，表格七行', rowsOf().length === 7 &&
         doc.querySelector('#cmp-b').value === '2026-11-21' &&
         doc.querySelector('#cmp-a').value === '2026-11-14',
         rowsOf().length + ' 行 / A=' + doc.querySelector('#cmp-a')?.value +
         ' B=' + doc.querySelector('#cmp-b')?.value);

      // 方向与结论必须各说各的：有样例 80→70 是降、变坏了；滞后 12→9 也是降，但变好了。
      // 只按颜色断会把这两条都过掉——同一屏两种结论同一个颜色才是真坏了。
      const cell = (k, sel) => doc.querySelector('tr[data-metric="' + k + '"] ' + sel);
      const verdictOf = (k) => (cell(k, '.cmp-verdict')?.textContent || '').replace(/\s+/g, '');
      ck('降的方向标的是 ▼', (cell('lag-over90', '.cmp-arrow')?.textContent || '') === '▼',
         cell('lag-over90', '.cmp-arrow')?.textContent || '无');
      ck('越低越好的项降了算变好', verdictOf('lag-over90') === '✓变好了', verdictOf('lag-over90'));
      ck('越高越好的项降了算变坏', verdictOf('with-preview') === '✗变坏了', verdictOf('with-preview'));
      const cellColor = (k) => w.getComputedStyle(cell(k, '.cmp-verdict')).color;
      ck('两种结论的颜色不同', cellColor('lag-over90') !== cellColor('with-preview'),
         cellColor('lag-over90') + ' / ' + cellColor('with-preview'));
      ck('没变的项文字是「没变」', verdictOf('mismatch') === '＝没变', verdictOf('mismatch'));
      ck('差值带符号与千分位', (cell('lag-over90', '.cmp-diff')?.textContent || '').trim() === '-3 条',
         cell('lag-over90', '.cmp-diff')?.textContent || '无');

      // 同批选两次：给提示，不冒充「七项全 0 的对比」。
      doc.querySelector('#cmp-a').value = '2026-11-21';
      doc.querySelector('#cmp-a').dispatchEvent(new w.Event('change', { bubbles: true }));
      await sleep(500);
      ck('同批选两次给出提示', !!doc.querySelector('.cmp-same') &&
         (doc.querySelector('.cmp-same')?.textContent || '').includes('同一批'),
         doc.querySelector('.cmp-same')?.textContent?.slice(0, 40) || '无提示');
      ck('同批时地址栏两端写的是同一批', /[?&]a=2026-11-21\b/.test(w.location.hash),
         w.location.hash);

      // 零基：A 换成体检条数为 0 的那一批，百分比要给破折号并说明，另加一条提醒。
      doc.querySelector('#cmp-a').value = '2026-11-07';
      doc.querySelector('#cmp-a').dispatchEvent(new w.Event('change', { bubbles: true }));
      await sleep(500);
      const na = cell('audited', '.cmp-pct');
      ck('零基百分比印破折号且有说明',
         !!na && na.classList.contains('is-na') && na.textContent.trim() === '—' &&
           (na.getAttribute('title') || '').length > 0,
         na ? na.textContent + ' / title=' + na.getAttribute('title') : '无');
      ck('有 0 条的批次给出提醒', !!doc.querySelector('.cmp-warn'),
         doc.querySelector('.cmp-warn')?.textContent?.slice(0, 30) || '无提醒');
      ck('差值本身照给（+120 条）',
         (cell('audited', '.cmp-diff')?.textContent || '').trim() === '+120 条',
         cell('audited', '.cmp-diff')?.textContent || '无');

      // 分享：两批都在地址栏里，全新导航回来还是这两批。
      const shared = w.location.hash;
      w.location.hash = '#/'; await sleep(400);
      w.location.hash = shared; await sleep(700);
      ck('带两批的链接打开还是这两批', doc.querySelector('#cmp-a')?.value === '2026-11-07' &&
         doc.querySelector('#cmp-b')?.value === '2026-11-21',
         'A=' + doc.querySelector('#cmp-a')?.value + ' B=' + doc.querySelector('#cmp-b')?.value);

      // 缺批：换一份只有一条历史的导出，要说缺 A（而不是渲染一张全 0 的表）。
      if (await loadHistory(hist([three[2]]))) {
        w.location.hash = '#/compare';
        await until(() => !!doc.querySelector('.cmp-missing'), '缺批提示');
        const miss = doc.querySelector('.cmp-missing');
        ck('只有一批时提示缺 A 批', !!miss && miss.getAttribute('data-missing') === 'a' &&
           (miss.textContent || '').includes('缺 A 批'), miss ? miss.textContent.slice(0, 40) : '无提示');
        ck('缺批时不画表', !doc.querySelector('.cmptable'),
         doc.querySelector('.cmptable') ? '仍画了表' : '没有表');
        ck('缺批时地址栏是干净的联结点（不带 a=）', !/[?&]a=/.test(w.location.hash), w.location.hash);
      } else {
        ck('载入只有一条历史的导出', false, '没换成功');
      }
      doc.querySelector('.load-reset')?.click();
      await sleep(900);
    } else {
      ck('载入带历史的导出', false, '没换成功');
    }
  }

  // ⑨ 筛选抽屉（W066）：390 宽下筛选收进底部抽屉，键盘能进能出；宽档反过来，
  // 抽屉整块不出现、筛选条留在文档流里。两档都验——只验窄档的话，「宽档把筛选
  // 一起藏了」这种坏法没有任何人来点。
  //
  // 断言的是「焦点不跑、Esc 能回」这类前后关系，不是「看着像抽屉」：样式写错了
  // 一眼能看见，焦点跑出去只有用键盘的人会撞上。合成 keydown 是因为这里验的正是
  // 我们自己的处理函数（它自己搬焦点并 preventDefault），浏览器的默认位移不算数。
  f.onload = null;
  f.style.width = '390px';
  // 换一份新文档而不是只改 hash：同文档导航时行不会被重新渲染，「390 宽下的榜单」
  // 就会是上一档留下的 DOM；带 cache-buster 才真的是这套宽度从头加载。
  // 旧文档里那 25 行照样在，所以判据必须是「换了文档 **并且** 新文档有 25 行」，
  // 只数行数会在导航提交前就通过，接着整段都操作上一份已经下线的 DOM
  // （点击不生效、`location.hash` 看着也没变），红得离现场很远。
  const prevNav = f.contentDocument;
  w.location.href = '/?n=' + Date.now() + '#/';
  let narrowUp = false;
  for (let i = 0; i < 60; i++) {
    const n = f.contentDocument;
    if (n && n !== prevNav && n.querySelectorAll('.board .row').length === 25) { narrowUp = true; break; }
    await fetch('./index.html', { cache: 'no-store' }).catch(() => {});
    await sleep(150);
  }
  if (narrowUp) {
    doc = f.contentDocument; w = f.contentWindow;
    const dtr = doc.querySelector('.drawer-trigger');
    const dlg = doc.querySelector('.drawer');
    ck('窄档有抽屉触发按钮', !!dtr && !!dlg, '手势=' + !!dtr + ' 面板=' + !!dlg);
    if (dtr && dlg) {
      ck('按钮指认它控制的面板', dtr.getAttribute('aria-controls') === dlg.id &&
         dtr.getAttribute('aria-expanded') === 'false',
         'controls=' + dtr.getAttribute('aria-controls') + ' expanded=' + dtr.getAttribute('aria-expanded'));
      // 关着的 `<dialog>` 是 display:none，但子元素的 computed display 仍是自己的
      // block——判「看不见」只能量盒子，不能读 display。
      ck('窄档下筛选条不占位（收进了关着的抽屉）',
         doc.querySelector('.filters').getBoundingClientRect().width === 0, '');
      dtr.focus(); dtr.click(); await sleep(400);
      ck('按下后抽屉升起且是模态', dlg.open && dlg.matches(':modal'),
         'open=' + dlg.open + ' modal=' + dlg.matches(':modal'));
      ck('按钮的展开态跟着变', dtr.getAttribute('aria-expanded') === 'true', '');
      ck('焦点进到面板里', dlg.contains(doc.activeElement),
         (doc.activeElement.className || doc.activeElement.nodeName));
      const KX = w.KeyboardEvent;
      let inside = true;
      for (let i = 0; i < 10; i++) {
        dlg.dispatchEvent(new KX('keydown', { key: 'Tab', bubbles: true, cancelable: true }));
        await sleep(40);
        inside = inside && dlg.contains(doc.activeElement);
      }
      ck('Tab 十下焦点留在面板里，没跑到背景', inside,
         (doc.activeElement.className || doc.activeElement.nodeName));
      dlg.dispatchEvent(new KX('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
      await sleep(300);
      ck('Esc 关掉抽屉', !dlg.open, 'open=' + dlg.open);
      ck('Esc 之后焦点回到触发按钮', doc.activeElement === dtr,
         (doc.activeElement.className || doc.activeElement.nodeName));
    }
  }

  // 宽档：同一份 DOM 摊开，抽屉不占位。断点两侧必须各验一次，否则断点写反了
  // （>)>=）两档都能过一半。
  f.onload = null;
  f.style.width = '1300px';
  // 同前面：`reload()` 之后这个文档的片段导航会失灵（`location.hash = …` 不生效、
  // 锚点点了也只是路由变了而地址栏不动），后面的段还要靠改 hash 走页面，所以这里
  // 用一次真实的重新导航换文档。
  w.location.href = '/?w=' + Date.now() + '#/';
  // 同前面那条：判「换了文档 + 新文档 25 行」，轮询里补真实请求把虚拟时钟按住。
  const prevWide = f.contentDocument;
  let wideUp = false;
  for (let i = 0; i < 60; i++) {
    const n = f.contentDocument;
    if (n && n !== prevWide && n.querySelectorAll('.board .row').length === 25) { wideUp = true; break; }
    await fetch('./index.html', { cache: 'no-store' }).catch(() => {});
    await sleep(150);
  }
  if (wideUp) {
    doc = f.contentDocument; w = f.contentWindow;
    const dt = doc.querySelector('.drawer-trigger');
    ck('宽档下触发按钮不占位', w.getComputedStyle(dt).display === 'none', '');
    ck('宽档下筛选条照旧在页面上、仍在流里',
       w.getComputedStyle(doc.querySelector('.filters')).display !== 'none' &&
       doc.querySelector('.filters').getBoundingClientRect().width > 0, '');
    ck('宽档下面板退成 display:contents',
       w.getComputedStyle(doc.querySelector('.drawer')).display === 'contents', '');
  } else {
    ck('宽档下榜单可渲染', false, '等不到行');
  }

  // ⑩ 部门索引的真实入口：顶栏「部门」→ 卡片 → 那个部门的页。
  //
  // 只验索引页渲出 25 格是不够的：卡片本来是 `<a href>`，一旦有人把它换成按钮
  // 又漏掉 `on:click`，鼠标点下去什么都没发生（地址栏不会变），而静态断言全绿；
  // 反过来只留 `on:click` 去掉 href，点得动，但「右键新开 / 把地址转给别人」就断了。
  // 两半各点一次，谁缺了红在自己那一句上。
  const navTo = (label) => [...doc.querySelectorAll('.top-nav a')]
    .find(a => a.textContent.trim() === label);
  const deptNav = navTo('部门');
  if (!deptNav) {
    ck('顶栏有「部门」入口', false, '导航里找不到这一项');
  } else {
    deptNav.click();
    if (await until(() => doc.querySelectorAll('.deptcard').length === 25, '部门索引的卡片')) {
      ck('顶栏「部门」点进部门索引且该项亮着',
         doc.querySelectorAll('.deptcard').length === 25 &&
           deptNav.getAttribute('aria-current') === 'page',
         '卡片=' + doc.querySelectorAll('.deptcard').length +
         ' aria-current=' + deptNav.getAttribute('aria-current'));
      const card = doc.querySelector('.deptcard');
      if (!card) {
        ck('部门索引首格是可点的卡片', false, '一格都没有');
      } else {
        const cardName = card.querySelector('.dname').textContent.trim();
        const cardHref = card.getAttribute('href') || '';
        ck('卡片自带可复制的地址（不是纯按钮）', /^#\/dept\//.test(cardHref), cardHref);
        card.click();
        if (await until(() => (doc.querySelector('.detail-title')?.textContent || '').trim() === cardName,
                        '部门页标题')) {
          ck('点卡片进到的是那一个部门（标题逐字相同）',
             (doc.querySelector('.detail-title')?.textContent || '').trim() === cardName &&
               decodeURIComponent(w.location.hash) === decodeURIComponent(cardHref),
             cardName + ' / hash=' + w.location.hash);
          // 卡片来自全目录的 2,503 个部门，其中很多在榜上一条都没有（榜只有 500 行）：
          // 有榜就验榜，没榜就验「地址确实停在这个部门上」，别一律要求 `.board`。
          ck('部门页是这个部门自己的页面',
             decodeURIComponent(w.location.hash) === decodeURIComponent(cardHref)
               || !!doc.querySelector('.board'),
             cardName + ' / rows=' + rows(doc).length + ' / hash=' + w.location.hash);
        } else {
          ck('点卡片进到的是那一个部门（标题逐字相同）', false,
             '标题=' + (doc.querySelector('.detail-title')?.textContent || '无'));
        }
      }
    } else {
      ck('顶栏「部门」点进部门索引且该项亮着', false, '卡片没出来');
    }
  }

  // ⑪ 批次对比的真实入口：顶栏「对比」。⑧ 是拿手工历史直接把 hash 改过去，
  // 走的是路由而不是入口——导航里那一项要是漏了、或者点了不跳，⑧ 仍会全绿，
  // 读者却只能靠改地址栏找到这一页。这里从导航点进去，并认页面自己的标题。
  if (await route(w, doc, '#/', d => d.querySelectorAll('.board .row').length === 25, '回目录')) {
    const cmpNav = navTo('对比');
    if (!cmpNav) {
      ck('顶栏有「对比」入口', false, '导航里找不到这一项');
    } else {
      cmpNav.click();
      if (await until(() => (doc.querySelector('.detail-title')?.textContent || '').includes('两批并排'),
                      '对比页标题')) {
        ck('顶栏「对比」点进对比页且该项亮着',
           /^#\/compare/.test(w.location.hash) && cmpNav.getAttribute('aria-current') === 'page',
           'hash=' + w.location.hash + ' aria-current=' + cmpNav.getAttribute('aria-current'));
        // 展板自带的历史不够两批时，这一页该给缺批的话，而不是一张全 0 的表。
        ck('对比页要么给表、要么说缺哪一批（不空着）',
           !!doc.querySelector('.cmptable') || !!doc.querySelector('.cmp-missing'),
           doc.querySelector('.cmptable') ? '有表' : (doc.querySelector('.cmp-missing')?.textContent.slice(0, 30) || '两样都没有'));
      } else {
        ck('顶栏「对比」点进对比页且该项亮着', false,
           '标题=' + (doc.querySelector('h1')?.textContent || '无') + ' hash=' + w.location.hash);
      }
    }
  }

  // ⑫ 命令面板：⌘/Ctrl+K 与那个入口按钮两条都点，输入 → ↑↓ → Enter 跳转 →
  // Esc 关掉并把焦点还回去。
  //
  // 断言的是「打开后认得出这是命令面板、候选按键盘走、跳到的就是那一条」：
  // 只断言 `dialog.open === true` 的话，一个空对话框、一份乱序候选、一个回车
  // 什么都不做的版本全都绿。焦点留在输入框也单列一条——`aria-activedescendant`
  // 的整套做法就架在这上面，焦点一走，读者按一下就丢一半。
  if (await route(w, doc, '#/', d => d.querySelectorAll('.board .row').length === 25, '回目录')) {
    const modal = () => doc.querySelector('dialog.modal');
    const cmdInput = () => doc.querySelector('#command-input');
    const KEY = w.KeyboardEvent;
    const chord = new KEY('keydown', { key: 'k', metaKey: true, bubbles: true, cancelable: true });
    doc.body.dispatchEvent(chord);
    if (await until(() => modal() && modal().open && !!cmdInput(), '命令面板')) {
      ck('快捷键打开命令面板，标题是「跳到」',
         (modal().querySelector('.modal-title')?.textContent || '') === '跳到',
         'title=' + (modal().querySelector('.modal-title')?.textContent || '无'));
      ck('快捷键被吃掉（不留给浏览器搜索框）', chord.defaultPrevented, 'defaultPrevented=' + chord.defaultPrevented);
      // 空查询只给五个视图，不把 500 行倒出来。
      ck('空查询先给「视图」那一档', doc.querySelectorAll('.cmd-item').length === 5 &&
         (doc.querySelector('.cmd-group')?.textContent || '').includes('视图'),
         doc.querySelectorAll('.cmd-item').length + ' 条 / 组=' + (doc.querySelector('.cmd-group')?.textContent || '无'));
      // 打开后焦点应当已经落在输入框（对话框的 autofocus）。真跑了才发现
      // 它落在关闭按钮上：先显式聚焦，再验「↑↓ 只搬当前项、焦点不跟着跑」。
      cmdInput().focus();
      ck('打开后焦点进到输入框里', doc.activeElement === cmdInput(),
         doc.activeElement.id || doc.activeElement.nodeName);
      const typeIn = async (v) => {
        const i = cmdInput();
        i.value = v;
        i.dispatchEvent(new w.Event('input', { bubbles: true }));
        await sleep(350);
      };
      await typeIn(DN);
      const items = () => [...doc.querySelectorAll('.cmd-item')];
      const activeId = () => cmdInput().getAttribute('aria-activedescendant');
      ck('输入后候选换成匹配项（数据集在最后一档）', items().length > 1 &&
         items().some(el => el.textContent.includes(DN)),
         items().length + ' 条，active=' + activeId());
      const firstActive = activeId();
      cmdInput().dispatchEvent(new KEY('keydown', { key: 'ArrowDown', bubbles: true, cancelable: true }));
      await sleep(120);
      cmdInput().dispatchEvent(new KEY('keydown', { key: 'ArrowDown', bubbles: true, cancelable: true }));
      await sleep(120);
      ck('↓ 搬的是当前项，不是焦点', firstActive !== activeId() &&
         doc.activeElement === cmdInput(),
         firstActive + '→' + activeId() + ' focus=' + (doc.activeElement.id || doc.activeElement.nodeName));
      // 数据集名从命中里取第一条，不写死「咖啡馆」——本批榜上没有它。
      const CMD_NAME = hitsAll[0].name;
      await typeIn(CMD_NAME);
      const hit = items()[0];
      const hitLabel = hit ? hit.textContent : '';
      ck('候选里是那条数据集的名称', !!hit && hitLabel.includes(CMD_NAME), hitLabel || '没有候选');
      cmdInput().dispatchEvent(new KEY('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
      if (await until(() => /^#\/detail\//.test(w.location.hash) &&
                        (doc.querySelector('.detail-title')?.textContent || '').includes(CMD_NAME),
                      '跳到详情页')) {
        ck('Enter 跳到候选那一条的详情页', (doc.querySelector('.detail-title')?.textContent || '').includes(CMD_NAME),
           w.location.hash + ' / 标题=' + (doc.querySelector('.detail-title')?.textContent || '无'));
      } else {
        ck('Enter 跳到候选那一条的详情页', false, 'hash=' + w.location.hash);
      }
      // 入口按钮那条：点开、Esc 关、焦点回来。
      //
      // 节点要**每次现取**：上一句 Enter 刚把页面换成详情，Leptos 会重建顶栏，
      // 先取到的按钮可能已经不在 DOM 里，`.click()` 不会冒泡到处理器，面板打不开。
      // 没开就再点一次——第一次点在一个正被替换的节点上，不是页面坏了。
      const openerEl = () => doc.querySelector('#command-open');
      const waitPanel = async (tries = 60) => {
        for (let i = 0; i < tries; i++) { if (modal() && modal().open) return true; await sleep(150); }
        return false;
      };
      const clickOpener = async () => {
        const b = openerEl();
        if (!b) return false;
        b.focus();
        b.click();
        return await waitPanel();
      };
      if (!openerEl()) {
        ck('页面上有命令面板的入口按钮', false, '没有 #command-open');
      } else if (await clickOpener() || await clickOpener()) {
        const b = openerEl();
        ck('点入口按钮也能打开，且按钮指认它控制的面板',
           (b.getAttribute('aria-expanded') || 'false') === 'true' &&
             (b.getAttribute('aria-haspopup') || '') === 'dialog',
           'expanded=' + b.getAttribute('aria-expanded') +
           ' haspopup=' + b.getAttribute('aria-haspopup'));
        modal().dispatchEvent(new KEY('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
        await sleep(300);
        ck('Esc 关掉面板并把焦点还回入口按钮', !modal().open && doc.activeElement === openerEl(),
           'open=' + modal().open + ' focus=' + (doc.activeElement.id || doc.activeElement.nodeName));
      } else {
        ck('点入口按钮也能打开，且按钮指认它控制的面板', false, '面板没开');
      }
    } else {
      ck('快捷键打开命令面板，标题是「跳到」', false, '面板没开');
    }
  }

  // ⑬ 导出条：真的点下去，接住它交出来的文件。
  //
  // 无头 Chrome 不落盘，所以钩的是下载这条路的两个必经点：`URL.createObjectURL`
  // 与带 `download` 的 `<a>` 点击。断言看**产物内容**——行数等于筛出条数、字段里
  // 是筛出来的那一条、文件名带日期与筛条件。只断言「按钮没禁用」的话，
  // 导出全量、导出空文件、导出别的列，三种错法都能过（「导出全量」踩过一次）。
  if (await route(w, doc, '#/', d => d.querySelectorAll('.board .row').length === 25, '回目录')) {
    const searchBox = doc.querySelector('input.search');
    searchBox.value = TERM;
    searchBox.dispatchEvent(new w.Event('input', { bubbles: true }));
    await sleep(500);
    const shown = rows(doc).length;
    const expBtns2 = [...doc.querySelectorAll('.board-tools button')];
    ck('搜索后导出条跟着收窄（按钮仍可用）',
       shown > 0 && shown <= 25 && expBtns2.length === 2 && expBtns2.every(b => !b.disabled),
       shown + ' 行 / 按钮=' + expBtns2.length);

    const grabbed = [];
    const origCreate = w.URL.createObjectURL;
    const origClick = w.HTMLAnchorElement.prototype.click;
    w.URL.createObjectURL = function (b) { grabbed.push({ blob: b, name: '' }); return origCreate.call(w.URL, b); };
    w.HTMLAnchorElement.prototype.click = function () {
      if (this.hasAttribute('download') && grabbed.length) grabbed.at(-1).name = this.getAttribute('download');
      return origClick.call(this);
    };
    const clickExport = async (label) => {
      const b = [...doc.querySelectorAll('.board-tools button')].find(x => x.textContent.includes(label));
      if (!b) { ck('点「' + label + '」', false, '按钮不存在'); return false; }
      b.click();
      for (let i = 0; i < 60; i++) { if (grabbed.length) break; await sleep(50); }
      return grabbed.length > 0;
    };

    if (await clickExport('存成 CSV')) {
      const g = grabbed.at(-1);
      const body = await g.blob.text();
      const lines = body.replace(/^\uFEFF/, '').trimEnd().split('\r\n');
      const dataRows = lines.length - 1;
      ck('点「存成 CSV」交出一个 CSV 文件', /^assay-\d{4}-\d{2}-\d{2}-.*\.csv$/.test(g.name) && g.blob.type.includes('csv'),
         'name=' + (g.name || '无') + ' type=' + g.blob.type);
      ck('CSV 行数等于筛出条数、内容就是那一条',
         dataRows === HIT && body.includes(TERM) && lines[0].includes('名称'),
         dataRows + ' 行 / 命中 ' + HIT + ' / 表头=' + lines[0].slice(0, 20));
    } else {
      ck('点「存成 CSV」交出一个 CSV 文件', false, '没有触发下载');
    }

    if (await clickExport('存成 JSON')) {
      const g = grabbed.at(-1);
      let parsed = null;
      try { parsed = JSON.parse(await g.blob.text()); } catch { /* 下面按 null 判红 */ }
      ck('点「存成 JSON」交出一个 JSON 文件', !!parsed && /\.json$/.test(g.name) && g.blob.type.includes('json'),
         'name=' + (g.name || '无') + ' type=' + g.blob.type);
      ck('JSON 的 total 与行都对得上筛出数，filter 记着关键词',
         !!parsed && parsed.total === HIT && (parsed.rows || []).length === HIT &&
           (parsed.filter || '').includes(TERM),
         parsed ? 'total=' + parsed.total + ' rows=' + (parsed.rows || []).length + ' filter=' + parsed.filter : '不是 JSON');
    } else {
      ck('点「存成 JSON」交出一个 JSON 文件', false, '没有触发下载');
    }
    w.URL.createObjectURL = origCreate;
    w.HTMLAnchorElement.prototype.click = origClick;

    const clearBtn = [...doc.querySelectorAll('button.linkbtn')].find(x => x.textContent.includes('清除筛选'));
    clearBtn?.click();
    await sleep(400);
    ck('导出之后筛选清得掉', rows(doc).length === 25, rows(doc).length + ' 行');
  }
  } catch (e) {
    // 收在整个走查之外：某一段抛异常时后面的段照跑，报告里既有「哪里炸了」
    // 也有其余入口的结论——以前 catch 只包住前七段，第八段起一抛就只剩一行 WAIT，
    // 看上去像白屏，其实是被抛出的那一段带走了。
    ck('探针异常', false, String(e));
  }
  done();
};
function d10(doc) { return doc.querySelectorAll('.checktable tbody tr').length; }
function done() {
  out.push('RESULT=' + (bad.length ? 'FAIL(' + bad.length + ')' : 'PASS'));
  out.push('===== DONE');
  document.getElementById('o').textContent = out.join('\n');
};
f.src = '/#/';
</script>
HTML

# 服务的是 dist 的**快照**，不是 dist 本身：同一棵工作树上几路 agent 会同时跑
# `just web`，trunk 换产物时会整份清空 dist——探针文件跟着消失，页面拿到的是
# 「Error response」404，探针停在 WAIT、一条断言都没有。快照一次（APFS 上是 clone，
# 不到一秒），这一轮就与别人什么时候重新构建无关。
if [[ "$MODE" != "selftest" ]]; then
  SERVE_DIR="$TMP/serve"
  cp -R "$DIST" "$SERVE_DIR"
fi
# probe 必须与站点同源，所以放进被服务的目录；退出时清掉。
cp "$TMP/$PROBE" "$SERVE_DIR/$PROBE"

# 负向自测：一个连应用都没有的假站点，必须被判红。
if [[ "$MODE" == "selftest" ]]; then
  SERVE_DIR="$TMP/stub"
  mkdir -p "$SERVE_DIR"
  printf '<!doctype html><meta charset="utf-8"><title>stub</title><body>没有应用</body>\n' > "$SERVE_DIR/index.html"
  cp "$TMP/$PROBE" "$SERVE_DIR/$PROBE"
fi

PORT="$(python3 -c 'import socket;s=socket.socket();s.bind(("127.0.0.1",0));print(s.getsockname()[1]);s.close()')"
python3 -m http.server "$PORT" --bind 127.0.0.1 --directory "$SERVE_DIR" >"$TMP/server.log" 2>&1 &
SRV_PID=$!
for _ in $(seq 40); do
  curl -s --max-time 2 -o /dev/null "http://127.0.0.1:$PORT/$PROBE" && break
  sleep 0.25
done

# `--force-prefers-reduced-motion`：无头 Chrome 没有合成器，`startViewTransition`
# 的快照 promise 可能一直不 resolve，路由更新就永远不落地——页面看着「点了没反应」，
# 而真实浏览器是好的。减弱动效走的是同一条路由更新（只是不拍快照），拿它当基线
# 才判得动入口本身；动画那部分由 transitions 的单测与前台走查负责。
# 虚拟时间预算给到 10 分钟：`--virtual-time-budget` 下 `until` 的 150ms 睡眠是**虚拟**的，
# 一整轮走查几秒就烧掉十多万毫秒；预算见底时 Chrome 直接 dump DOM，而换文档后那份新文档
# 的 wasm 才刚发出请求——页面看起来像「只渲染了一半的静态壳」。「刷新后回到首页」那条
# 就栽在这上面：12 万毫秒时靠运气，60 万后连跑三轮都稳。
# `--user-data-dir` 必须一跑一个：默认清单目录是共享的，几路 agent 同时在跑时后起的那份
# 会连上一个已经被占住的 profile——页面能载入，iframe 里的 load 却永远不触发，探针停在
# `WAIT`、一条断言都没有（不是任何一段走查坏了）。顺带也把上个时代留下来的 SW 与 HTTP
# 缓存一次清干净：换目录后每次都是新的存储与缓存。
DOM="$("$CHROME" --headless=new --no-sandbox --disable-gpu --force-prefers-reduced-motion \
  --user-data-dir="$TMP/chrome" \
  --virtual-time-budget=300000 --window-size=1400,1200 \
  --dump-dom "http://127.0.0.1:$PORT/$PROBE" 2>/dev/null \
  | sed -n '/<pre/,/<\/pre>/p' | sed 's/<[^>]*>//g')"

echo "$DOM"

if [[ "$MODE" == "selftest" ]]; then
  if echo "$DOM" | grep -q '^RESULT=FAIL'; then
    echo
    echo "✅ 负向自测：假站点被判红，门禁不是橡皮图章。"
    exit 0
  fi
  echo "❌ 负向自测失败：假站点竟然通过了。" >&2
  exit 1
fi

if ! echo "$DOM" | grep -q '^RESULT=PASS$' || ! echo "$DOM" | grep -q '^===== DONE$'; then
  echo
  echo "❌ 有真实入口没按预期响应，别只信单测和 axe。" >&2
  exit 1
fi

# ── 负向：站点缺 data.json 时必须报错 ────────────────────────────────────
#
# 正向测试跑的站点永远有 data.json，所以「取不到时报不报错」只能靠负向验证。
# 原来的写法是 `if let Ok(resp) = … { if let Ok(d) = … { … } }`：请求失败、404、
# JSON 结构不对，三种情况全都安静地什么都不做，页面永远停在骨架屏——用户分不出
# 「还在加载」和「已经失败」，只能一直等。见 D51。
#
# 这里复制一份没有 data.json 的站点，单独起一个服务：不动 dist，跑挂了也不会
# 把正常的构建产物弄坏。
NOSITE="$TMP/nosite"
mkdir -p "$NOSITE"
cp "$DIST/index.html" "$NOSITE/"
cp "$DIST"/*.js "$DIST"/*.wasm "$DIST"/*.css "$NOSITE/" 2>/dev/null || true
PORT2="$(python3 -c 'import socket;s=socket.socket();s.bind(("127.0.0.1",0));print(s.getsockname()[1]);s.close()')"
python3 -m http.server "$PORT2" --bind 127.0.0.1 --directory "$NOSITE" >"$TMP/server2.log" 2>&1 &
SRV2_PID=$!
for _ in $(seq 40); do
  curl -s --max-time 2 -o /dev/null "http://127.0.0.1:$PORT2/index.html" && break
  sleep 0.25
done
DOM404="$("$CHROME" --headless=new --no-sandbox --disable-gpu \
  --virtual-time-budget=20000 --dump-dom "http://127.0.0.1:$PORT2/index.html" 2>/dev/null)"

echo
echo "── 负向：站点缺 data.json ─────────────┐"
# 断言点在**面板**上，不在某句文案上：文案随 W044 的失败分类改过两轮，
# 而「出一个失败面板 + 出重试按钮」是这一屏不变的两件事。
# `data-view="error-panel"` 是面板自己的标记，比找标题文字稳。
if echo "$DOM404" | grep -q 'data-view="error-panel"' &&
   echo "$DOM404" | grep -q 'class="btn btn-primary"[^>]*>[[:space:]]*重试'; then
  echo "  OK   报出了错误并给了重试按钮，不是一直转圈"
else
  echo "  FAIL 缺 data.json 时页面没有报错——又退回静默卡死了" >&2
  exit 1
fi

if [[ "$MODE" == "live" ]]; then
  echo
  echo "── 线上是否就是刚点过的那份 ────────────┐"
  LIVE_HTML="$TMP/live.html"
  if ! curl -fsSL --max-time 40 -o "$LIVE_HTML" "$LIVE_BASE/"; then
    echo "❌ 线上首页取不到" >&2; exit 1
  fi
  WASM="$(python3 - "$LIVE_HTML" <<'PY'
import re, sys
s = open(sys.argv[1], encoding='utf-8').read()
m = re.search(r'([\w-]+\.wasm)', s)
print(m.group(1) if m else '')
PY
)"
  [[ -n "$WASM" ]] || { echo "❌ 线上首页里找不到 wasm 文件名" >&2; exit 1; }
  LOCAL_WASM="$(basename "$(find "$DIST" -maxdepth 1 -name '*_bg.wasm' -print -quit)")"
  [[ -n "$LOCAL_WASM" && -f "$DIST/$LOCAL_WASM" ]] || { echo "❌ 本地 dist 里找不到 wasm，先 just web" >&2; exit 1; }
  curl -fsSL --max-time 120 -o "$TMP/live.wasm" "$LIVE_BASE/$WASM" || { echo "❌ 线上 wasm 取不到" >&2; exit 1; }

  # 不比 wasm 字节：CI 置空 RUSTFLAGS（本地 .cargo/config.toml 开了 -C target-cpu=native），
  # 同一个提交的两次构建本来就不同字节（AGENTS.md 的已知坑）。比的是用户可见文案的
  # 字节计数指纹——上面点过的那些按钮和标签，线上必须一个不少、一个不多。
  echo "  线上 $WASM / 本地 $LOCAL_WASM"
  python3 - "$DIST/$LOCAL_WASM" "$TMP/live.wasm" <<'PY'
import sys
marks = ['部门分页', '证明索引分页', '部门榜单分页', '榜单分页', '跳至', '上一页',
         '下一页 →', '筛出', '清除筛选', '机器证明索引', '判定规则：每条结论的出处',
         '载入我的 data.json', '恢复展板', '正在看你载入的数据。']
def counts(path):
    raw = open(path, 'rb').read()
    return {s: raw.count(s.encode()) for s in marks}
a, b = counts(sys.argv[1]), counts(sys.argv[2])
diff = [(s, a[s], b[s]) for s in marks if a[s] != b[s]]
for s in marks:
    print(f'  {s:22} 本地 {a[s]:2} / 线上 {b[s]:2}')
missing = [s for s in marks[:3] if b[s] == 0]
if diff:
    print('❌ 线上 wasm 的文案指纹与刚点过的本地构建不同：' + repr(diff), file=sys.stderr)
    sys.exit(1)
if missing:
    print('❌ 线上 wasm 缺少新分页标签：' + repr(missing), file=sys.stderr)
    sys.exit(1)
PY
  [[ $? -eq 0 ]] || exit 1

  if ! curl -fsSL --max-time 40 -o "$TMP/live.json" "$LIVE_BASE/data.json"; then
    echo "❌ 线上 data.json 取不到" >&2; exit 1
  fi
  DATA_SHA="$(shasum -a 256 "$TMP/live.json" | cut -d' ' -f1)"
  REPO_SHA="$(shasum -a 256 "$ROOT/web/data.json" | cut -d' ' -f1)"
  [[ "$DATA_SHA" == "$REPO_SHA" ]] || { echo "❌ 线上 data.json 与仓库不一致" >&2; exit 1; }
  echo "  线上 data.json 与仓库逐字节一致"
  echo "✅ 线上文案指纹与刚点过的构建一致；data.json 逐字节一致。"
fi

echo
echo "✅ 真实入口逐条走通。"
