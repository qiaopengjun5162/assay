#!/usr/bin/env bash
# 无障碍复查：对八个视图 + 一个错误态跑 axe-core（WCAG 2.1 A/AA + best-practice）。
#
# **CI 的 wasm job 会跑这一关**（D53）：`ubuntu-latest` 自带 google-chrome，dist 在同一步
# 已经构建好，额外代价只是一次 ~100KB 的 axe.min.js 下载。原来「CI 没有浏览器」的前提
# 已经不成立，D42 把它定为「交付前本地门禁」的理由就此失效。
# 本地也跑，但那是为了早点知道，不是为了给 CI 减负。
#
# 用法：just a11y            （或 scripts/a11y.sh）
#       just a11y --selftest （先证明扫描抓得住一个已知违规，再相信它说出的 0）
#       CHROME=/path/to/chrome scripts/a11y.sh
# 退出码：0 = 九个状态 violations 均为 0；非 0 = 有违规或扫描没跑完。
set -euo pipefail

# 端口默认随机取一个空闲的（与 ui-geom / ui-theme / ui-zoom / verify-ui 同一手法）。
#
# 原来写死 8098，2026-12-09 踩过：前一天遗留的一个孤儿 `python3 -m http.server 8098`
# 占着端口，本脚本的服务器绑不上就静默退出，而就绪检查只看 curl 的退出码（**404 也是
# 0**），于是它对着别人的服务器「就绪」了，接着 18 档扫描全部去取一份不存在的
# `_a11y.html`，报出 18 条假红（dom_bytes=1、「渲染出未替换的占位符」）。判据读的是
# 页面，页面压根没加载。显式给了 PORT 时仍要过下面那道就绪检查。
PORT="${PORT:-$(python3 -c 'import socket;s=socket.socket();s.bind(("127.0.0.1",0));print(s.getsockname()[1]);s.close()')}"
DIST="$(cd "$(dirname "$0")/.." && pwd)/crates/web/dist"
AXE_CACHE="${XDG_CACHE_HOME:-$HOME/.cache}/assay-axe"
AXE_VER="4.10.2"

if [ ! -f "$DIST/index.html" ]; then
  echo "先构建前端：just web" >&2
  exit 2
fi

# 1) 找浏览器。桌面 Chrome headless 有 500px 最小窗口宽，这里只扫桌面宽度。
if [ -z "${CHROME:-}" ]; then
  for c in \
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
    "$(command -v google-chrome || true)" \
    "$(command -v chromium || true)" \
    "$(command -v chromium-browser || true)"; do
    [ -n "$c" ] && [ -x "$c" ] && CHROME="$c" && break
  done
fi
[ -n "${CHROME:-}" ] || { echo "没找到 Chrome/Chromium，用 CHROME=... 指定" >&2; exit 2; }

# 2) axe-core 只下一次，缓存在本地
mkdir -p "$AXE_CACHE"
if [ ! -s "$AXE_CACHE/axe.min.js" ]; then
  echo "下载 axe-core $AXE_VER → $AXE_CACHE"
  curl -sSL --max-time 60 -o "$AXE_CACHE/axe.min.js" \
    "https://cdn.jsdelivr.net/npm/axe-core@$AXE_VER/axe.min.js"
fi
cp "$AXE_CACHE/axe.min.js" "$DIST/_axe.min.js"

# 3) 探针页：把 app 放进 iframe 里跑，axe 在 iframe 文档上执行（同源）
cat > "$DIST/_a11y.html" <<'HTML'
<!doctype html><meta charset="utf-8"><title>a11y</title>
<body style="margin:0">
<iframe id="f" style="width:1200px;height:900px;border:0"></iframe>
<pre id="o" style="font:12px/1.5 monospace;white-space:pre-wrap"></pre>
<script>
const ID = 'HuZoVx_QGmxtyEgbHu_Ulw%3D%3D';
const D = '%E7%9C%81%E4%BA%A4%E9%80%9A%E8%BF%90%E8%BE%93%E5%8E%85';  // 省交通运输厅
const MAP = {list:['/','目录'],checks:['/#/checks','判定规则'],
  detail:['/#/detail/'+ID,'详情'],proof:['/#/proof/'+ID,'证明'],
  dept:['/#/dept/'+D,'部门'],depts:['/#/depts','部门索引'],
  proofs:['/#/proofs','证明索引'],compare:['/#/compare','对比'],
  // 错误态不是一条路由，得先造一次失败才挂得出来（见下面的探针）。
  error:['/#/','错误面板']};
const [path,name] = MAP[new URLSearchParams(location.search).get('r')||'list'];
const f = document.getElementById('f');
const sleep = ms => new Promise(r => setTimeout(r,ms));
f.onload = async () => {
  const doc = f.contentDocument;
  for (let i=0;i<40;i++){ await sleep(250); if (doc.querySelector('h1')) break; }
  // 入场动画未结束时不要扫。`motion.css` 的 assay-rise 是 0.52s、`.deptboard` /
  // `.board` 还各带 0.3~0.37s 延迟；在此之前元素 opacity ≈ 0，axe 会把薄到读
  // 不出来的透明文字量成 color-contrast 违规（一次 25 处），还会把动画中间帧
  // 算不出的 253 个节点报成 incomplete。这些都与配色无关，纯粹是「尺子没等机器
  // 稳」。一次性把动画推到终点，让量到的是静止态——与 prefers-reduced-motion 下
  // 用户看到的帧同一帧。
  for (const a of doc.getAnimations()) { try { a.finish(); } catch (e) {} }
  await sleep(50);
  // 配色（W013）：亮暗两套都得扫。一套里量到的对比度不能替另一套作保——深底上
  // 过 AA 的灰搬到亮底上可能只剩 3:1，反过来也一样。直接写 data-theme 把页面钉在
  // 某一档：这与读者点下那一格之后的静止帧是同一帧，不必去点按钮。
  // 不写 `theme` 参数时保持页面自己的解析结果（缺省跟随系统）。
  const theme = new URLSearchParams(location.search).get('theme');
  if (theme === 'light' || theme === 'dark') {
    doc.documentElement.setAttribute('data-theme', theme);
    await sleep(60);
    // 换色走的是 color / background 的过渡，`--virtual-time-budget` 下这些过渡帧
    // 一步都不走：不推到底就会量到**上一档**的颜色（实测 light 档量出 #7aa2ff，
    // 那是深色的强调色，报出一整页假违规）。上面那次 finish 发生在换色之前，
    // 所以这里必须再推一次。
    for (const a of doc.getAnimations()) { try { a.finish(); } catch (e) {} }
    await sleep(60);
  }
  await new Promise((res,rej)=>{const s=doc.createElement('script');
    s.src='/_axe.min.js'; s.onload=res; s.onerror=rej; doc.head.appendChild(s);});
  await sleep(400);
  // 负向探针：往页面里塞一个没有 alt 的 img。axe 必须报 image-alt，
  // 否则说明这整套扫描（iframe + 注入 axe + dump-dom 取结果）根本没在工作。
  // 页面本身一个 <img> 都没有，所以只能注入——「删掉一个 alt」在这个 app 上
  // 等价于「加一个缺 alt 的 img」，验的是同一件事：扫描器认得出这个错。
  if (new URLSearchParams(location.search).get('probe') === 'img-alt') {
    const img = doc.createElement('img');
    img.src = '/favicon.svg';
    img.id = 'a11y-probe-img';
    doc.body.appendChild(img);
  }
  // 对话框探针（W067）：关着的 <dialog> 是 display:none，axe 会直接跳过——
  // 不打开就等于没扫。所以先点开演示入口，**扫打开态**，并当场核两件人眼以外
  // 才算得清的事：
  //   1. 焦点跑不出框：Tab 走满一圈、Shift+Tab 再倒着走，每一步都必须还在 dialog 里，
  //      且确实换过落点（原地不动也可能是陷阱没生效）。
  //   2. Esc 关掉后焦点回到触发者。留在 <body> 上就是「读者得从头 Tab」。
  // 用合成的 keydown 而不是真人按键：这里验的正是我们自己的处理函数（它们
  // 自己搬焦点并 preventDefault），浏览器默认的 Tab 位移在这套扫描里不存在。
  const KX = doc.defaultView.KeyboardEvent;
  const press = (shift) => dlg.dispatchEvent(new KX('keydown',{key:'Tab',shiftKey:shift,bubbles:true}));
  const focusable = (n) => n ? (n.id || n.className || n.nodeName) : 'null';
  let trap = 'n/a';
  let restore = 'n/a';
  let aria = 'n/a';
  let modalViolations = [];
  const trig = doc.getElementById('modal-demo-trigger');
  let dlg = null;
  if (trig) {
    trig.focus();
    trig.click();
    await sleep(150);
    dlg = doc.querySelector('dialog[open]');
    if (!dlg) {
      trap = 'not-open';
      aria = 'not-open';
    } else {
      const labelled = dlg.getAttribute('aria-labelledby');
      aria = (dlg.getAttribute('aria-modal') === 'true' && labelled && doc.getElementById(labelled))
        ? 'ok' : 'missing';
      const seen = new Set([focusable(doc.activeElement)]);
      let inside = dlg.contains(doc.activeElement);
      for (let i = 0; i < 8; i++) {
        press(false);
        await sleep(8);
        inside = inside && dlg.contains(doc.activeElement);
        seen.add(focusable(doc.activeElement));
      }
      for (let i = 0; i < 5; i++) {
        press(true);
        await sleep(8);
        inside = inside && dlg.contains(doc.activeElement);
        seen.add(focusable(doc.activeElement));
      }
      trap = (inside && seen.size > 1) ? 'ok' : 'escaped:' + focusable(doc.activeElement);
      const mr = await doc.defaultView.axe.run(dlg,{runOnly:{type:'tag',
        values:['wcag2a','wcag2aa','wcag21a','wcag21aa','best-practice']}});
      modalViolations = mr.violations;
      dlg.dispatchEvent(new KX('keydown',{key:'Escape',bubbles:true}));
      await sleep(80);
      restore = (!doc.querySelector('dialog[open]') && doc.activeElement === trig) ? 'ok'
        : 'lost:' + focusable(doc.activeElement);
    }
  }

  // 错误面板探针（W025）：面板只在失败时挂载，不上传就打开这一档，扫到的是
  // 一页正常目录——「错误态」等于没验。用一份缺 name 的最小坏文件调出它，
  // 再展开折叠的诊断串：`<pre>` 平时是 display:none，axe 会直接跳过。
  // File / DataTransfer 必须从 iframe 自己的 realm 造，跨 realm 的事件收不到。
  // 面板有没有挂出来也进输出：`--dump-dom` 只导顶层文档，iframe 里的东西在
  // 结果里看不见，不记一行就分不出「扫过错误面板」和「扫了一页正常目录」。
  //
  // 这个探针失败时必须自己说清卡在哪一步。第一版只输出一个 `panel=missing`，
  // 而它同时覆盖五种情况：没有文件输入框、`files` 赋值被拒、change 没被接收、
  // 解析还没跑完、面板挂出来了但缺头行——本地全绿、CI 报 missing 时，这个词
  // 一个都排除不了，只能靠猜。所以每一步都留痕。
  let panel = 'n/a';
  if (new URLSearchParams(location.search).get('r') === 'error') {
    const W = doc.defaultView;
    const inp = doc.querySelector('.load-btn input');
    if (!inp) {
      panel = 'missing:no-input';
    } else {
      // 数一遍观察窗口里新增的节点：0 说明 change 根本没被接收（处理器没绑上）；
      // 有增长但没等到面板，说明处理器跑过、只是没走到挂载那一步。
      let added = 0;
      const mo = new W.MutationObserver(ms => {
        for (const m of ms) added += m.addedNodes.length;
      });
      mo.observe(doc.body, { childList: true, subtree: true });
      const dt = new W.DataTransfer();
      dt.items.add(new W.File(['{"datasets":[{"id":"a"}]}'], 'broken.json',
        { type: 'application/json' }));
      inp.files = dt.files;
      inp.dispatchEvent(new W.Event('change', { bubbles: true }));
      // 12 秒虚拟时间：原来是 6 秒，而 release 构建的解析 + 首屏重排在慢机器上
      // 接近上限，卡边的时候红的是时间而不是行为。
      let el = null;
      for (let i = 0; i < 400; i++) { await sleep(30); el = doc.querySelector('.load-error'); if (el) break; }
      mo.disconnect();
      if (!el) {
        panel = 'missing:no-panel(inp=1,files=' + inp.files.length + ',added=' + added + ')';
      } else {
        const raw = doc.querySelector('.errpanel-raw');
        if (raw) raw.open = true;
        await sleep(80);
        panel = (raw && doc.querySelector('.load-error .errpanel-head'))
          ? 'ok' : 'missing:no-head(raw=' + (raw ? 1 : 0) + ')';
      }
    }
  }

  // 主题切换会重新起一遍颜色过渡（topbar 的 `color`），关对话框也会留下正在跑的
  // 过渡帧。扫描前再推一次终点：不推的话 light 档会间歇量到中间色，报出一批
  // 页面本身并不存在的对比度违规。
  for (const a of doc.getAnimations()) { try { a.finish(); } catch (e) {} }
  await sleep(60);

  const r = await doc.defaultView.axe.run(doc,{runOnly:{type:'tag',
    values:['wcag2a','wcag2aa','wcag21a','wcag21aa','best-practice']}});
  // 框内那一遍的违规并进总数：`violations` 是硬判据，不能只报页面那一遍。
  r.violations = r.violations.concat(modalViolations);
  const out = ['===== '+name+' '+path+' ['+(theme||'系统')+']', 'violations='+r.violations.length,
    'focus_trap='+trap, 'focus_restore='+restore, 'dialog_aria='+aria, 'panel='+panel];
  for (const v of r.violations){
    out.push('- ['+v.impact+'] '+v.id+': '+v.help+' ('+v.nodes.length+' 处)');
    for (const n of v.nodes.slice(0,3)){
      out.push('    target='+n.target.join(' '));
      out.push('    html='+(n.html||'').slice(0,140));
    }
  }
  for (const v of r.incomplete){
    out.push('~ [incomplete] '+v.id+' x'+v.nodes.length);
    for (const n of v.nodes.slice(0,3)) out.push('    target='+n.target.join(' '));
  }
  // 渲染残留：Leptos 里写成 "占全量 {share}" 会把花括号原样输出，
  // 编译不报错、页面也不报错，只有人眼能发现。这里扫一遍。
  const stray = doc.body.innerText.match(/\{[a-zA-Z_][\w.]*\}/g) || [];
  out.push('stray_placeholders='+stray.length+(stray.length?' '+JSON.stringify(stray.slice(0,3)):''));
  out.push('===== DONE');
  document.getElementById('o').textContent = out.join('\n');
};
f.src = path;
</script>
HTML

cleanup() {
  rm -f "$DIST/_a11y.html" "$DIST/_axe.min.js"
  if [ -n "${domf:-}" ]; then rm -f "$domf"; fi
  if [ -n "${probef:-}" ]; then rm -f "$probef"; fi
  if [ -n "${SRV_PID:-}" ]; then kill "$SRV_PID" 2>/dev/null || true; fi
  return 0
}
trap cleanup EXIT

python3 -m http.server "$PORT" --bind 127.0.0.1 --directory "$DIST" >/dev/null 2>&1 &
SRV_PID=$!

# 就绪要同时成立两件事：自己那个服务器进程还活着，且探针页真的取到了。
# `-f` 让 4xx/5xx 变成非零——只看退出码会把「别人的服务器回了 404」当成就绪（见上面
# PORT 那段）。起不来就按**环境错误**退出 2，不接着扫：扫不到页面时报出来的「违规」
# 与页面无关，混进判据里只会让人去改页面。
ready=0
for _ in $(seq 40); do
  if kill -0 "$SRV_PID" 2>/dev/null \
     && curl -sf --max-time 2 -o /dev/null "http://127.0.0.1:$PORT/_a11y.html"; then
    ready=1
    break
  fi
  sleep 0.25
done
if [ "$ready" -ne 1 ]; then
  echo "环境错误：127.0.0.1:$PORT 上没有本脚本的服务器（端口被占，或服务器起不来）。" >&2
  echo "  占用者：$(lsof -nP -iTCP:"$PORT" -sTCP:LISTEN 2>/dev/null | tail -n +2 || true)" >&2
  echo "  换端口重跑：PORT=<空闲端口> just a11y；或先结束那个进程。" >&2
  exit 2
fi

fail=0

# 判据一律读文件、不读管道。`echo "$dom" | grep -q` 在 pipefail 下有个坑：grep 命中后
# 立刻退出，echo 还在往管道里写剩下的字节，收到 SIGPIPE（日志里的 `echo: write error:
# Broken pipe`），整条管道于是被判成失败——文本越大越容易撞上。2026-12-08 的 #354 就是
# 这样被误判成「checks（light）渲染出未替换的占位符」，而紧挨着的下一档是
# stray_placeholders=0。判据读文件，字节再多也不会破管；正则原样不动。
domf="$(mktemp)"
probef="$(mktemp)"
# 这里**不要再** `trap ... EXIT`：第二个 trap 会覆盖 `cleanup`，于是服务器没人杀、
# 注入进 dist 的 `_a11y.html` / `_axe.min.js` 没人删——正是它留下孤儿进程占住 8098、
# 让下一轮整场扫描对着别人的服务器跑的原因。两个临时文件交给 `cleanup` 一起收。

# 负向自测：先证明这套扫描抓得住一个已知违规，再相信它对九个状态说出的 0。
# 不加这一关，「violations=0」既可能是页面没问题，也可能是 axe 压根没跑起来。
if [ "${1:-}" == "--selftest" ]; then
  probe="$("$CHROME" --headless=new --no-sandbox --disable-gpu \
        --virtual-time-budget=30000 --window-size=1300,1200 \
        --dump-dom "http://127.0.0.1:$PORT/_a11y.html?r=list&probe=img-alt" 2>/dev/null \
        | sed -n '/<pre/,/<\/pre>/p' | sed 's/<[^>]*>//g')" || true
  printf '%s\n' "$probe" > "$probef"
  if grep -q 'image-alt' "$probef"; then
    echo "负向自测：注入无 alt 的 img 后 axe 报 image-alt ✅"
  else
    echo "负向自测失败：注入无 alt 的 img 之后 axe 没报 image-alt——扫描本身没在工作" >&2
    head -20 "$probef" >&2
    exit 1
  fi
fi

for r in list checks detail proof dept depts proofs compare error; do
 for t in light dark; do
  # `|| true` 不是「忽略错误」，是「不把退出码当判据」。桌面 Chrome 在 --dump-dom
  # 写完 stdout 之后会因 "Teardown watchdog expired" 以 2 退出（实测本机 100% 复现，
  # DOM 字节数完全正常）；`set -e` + `pipefail` 会把这个「写完才崩」当成失败，
  # 于是扫描在第一个或第二个视图后静默中断，而且 stdout 已经缓冲的内容一起丢掉。
  # 真正的判据是下面三条 grep，不是进程退出码。
  dom="$("$CHROME" --headless=new --no-sandbox --disable-gpu \
        --virtual-time-budget=30000 --window-size=1300,1200 \
        --dump-dom "http://127.0.0.1:$PORT/_a11y.html?r=$r&theme=$t" 2>/dev/null \
        | sed -n '/<pre/,/<\/pre>/p' | sed 's/<[^>]*>//g')" || true
  echo "$dom"
  printf '%s\n' "$dom" > "$domf"
  echo "dom_bytes=$(wc -c < "$domf")"
  if ! grep -q '^violations=0$' "$domf"; then
    fail=1
  fi
  if ! grep -q '^stray_placeholders=0' "$domf"; then
    echo "!! $r（$t）渲染出未替换的占位符（Leptos 里把 {var} 写进了字符串字面量）" >&2
    fail=1
  fi
  if ! grep -q '===== DONE' "$domf"; then
    echo "!! $r（$t）没跑完（页面没渲染出内容或浏览器提前退出）" >&2
    fail=1
  fi
  # 错误态：面板没挂出来就说明这一档扫的是别的页面，等于没验。
  if [ "$r" = "error" ] && ! grep -q '^panel=ok$' "$domf"; then
    echo "!! $r（$t）面板没有挂出来：$(grep '^panel=' "$domf" || true)" >&2
    fail=1
  fi
  # 对话框：焦点陷阱、归还、aria 三条都必须是 ok。缺入口（not-open）也算红——
  # 那说明组件没挂进页面，这一轮等于没验。
  for probe in focus_trap focus_restore dialog_aria; do
    if ! grep -q "^$probe=ok$" "$domf"; then
      echo "!! $r（$t）$probe 不是 ok：$(grep "^$probe=" "$domf" || true)" >&2
      fail=1
    fi
  done
 done
done

if [ "$fail" -ne 0 ]; then
  echo
  echo "❌ 有无障碍违规，见上。" >&2
  exit 1
fi
echo
echo "✅ 九个状态 × 亮暗两套 violations=0，无渲染残留。incomplete 项要人工确认，不能当通过——"
echo "   四项的实测值见 docs/HANDOFF.md「incomplete 不等于通过」那张表（D54）。"
