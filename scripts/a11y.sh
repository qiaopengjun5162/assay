#!/usr/bin/env bash
# 无障碍复查：对八个视图跑 axe-core（WCAG 2.1 A/AA + best-practice）。
#
# **CI 的 wasm job 会跑这一关**（D53）：`ubuntu-latest` 自带 google-chrome，dist 在同一步
# 已经构建好，额外代价只是一次 ~100KB 的 axe.min.js 下载。原来「CI 没有浏览器」的前提
# 已经不成立，D42 把它定为「交付前本地门禁」的理由就此失效。
# 本地也跑，但那是为了早点知道，不是为了给 CI 减负。
#
# 用法：just a11y            （或 scripts/a11y.sh）
#       just a11y --selftest （先证明扫描抓得住一个已知违规，再相信它说出的 0）
#       CHROME=/path/to/chrome scripts/a11y.sh
# 退出码：0 = 八个视图 violations 均为 0；非 0 = 有违规或扫描没跑完。
set -euo pipefail

PORT="${PORT:-8098}"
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
const D = '%E5%AE%81%E6%B3%A2%E5%B8%82%E7%BB%9F%E8%AE%A1%E5%B1%80';  // 宁波市统计局
const MAP = {list:['/','榜单'],checks:['/#/checks','判定规则'],
  detail:['/#/detail/'+ID,'详情'],proof:['/#/proof/'+ID,'证明'],
  dept:['/#/dept/'+D,'部门'],depts:['/#/depts','部门索引'],
  proofs:['/#/proofs','证明索引'],compare:['/#/compare','对比']};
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
  const r = await doc.defaultView.axe.run(doc,{runOnly:{type:'tag',
    values:['wcag2a','wcag2aa','wcag21a','wcag21aa','best-practice']}});
  const out = ['===== '+name+' '+path, 'violations='+r.violations.length];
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
  [ -n "${SRV_PID:-}" ] && kill "$SRV_PID" 2>/dev/null || true
}
trap cleanup EXIT

python3 -m http.server "$PORT" --bind 127.0.0.1 --directory "$DIST" >/dev/null 2>&1 &
SRV_PID=$!
for _ in $(seq 40); do
  curl -s --max-time 2 -o /dev/null "http://127.0.0.1:$PORT/_a11y.html" && break
  sleep 0.25
done

fail=0

# 负向自测：先证明这套扫描抓得住一个已知违规，再相信它对八个视图说出的 0。
# 不加这一关，「violations=0」既可能是页面没问题，也可能是 axe 压根没跑起来。
if [ "${1:-}" == "--selftest" ]; then
  probe="$("$CHROME" --headless=new --no-sandbox --disable-gpu \
        --virtual-time-budget=30000 --window-size=1300,1200 \
        --dump-dom "http://127.0.0.1:$PORT/_a11y.html?r=list&probe=img-alt" 2>/dev/null \
        | sed -n '/<pre/,/<\/pre>/p' | sed 's/<[^>]*>//g')" || true
  if echo "$probe" | grep -q 'image-alt'; then
    echo "负向自测：注入无 alt 的 img 后 axe 报 image-alt ✅"
  else
    echo "负向自测失败：注入无 alt 的 img 之后 axe 没报 image-alt——扫描本身没在工作" >&2
    echo "$probe" | head -20 >&2
    exit 1
  fi
fi

for r in list checks detail proof dept depts proofs compare; do
  # `|| true` 不是「忽略错误」，是「不把退出码当判据」。桌面 Chrome 在 --dump-dom
  # 写完 stdout 之后会因 "Teardown watchdog expired" 以 2 退出（实测本机 100% 复现，
  # DOM 字节数完全正常）；`set -e` + `pipefail` 会把这个「写完才崩」当成失败，
  # 于是扫描在第一个或第二个视图后静默中断，而且 stdout 已经缓冲的内容一起丢掉。
  # 真正的判据是下面三条 grep，不是进程退出码。
  dom="$("$CHROME" --headless=new --no-sandbox --disable-gpu \
        --virtual-time-budget=30000 --window-size=1300,1200 \
        --dump-dom "http://127.0.0.1:$PORT/_a11y.html?r=$r" 2>/dev/null \
        | sed -n '/<pre/,/<\/pre>/p' | sed 's/<[^>]*>//g')" || true
  echo "$dom"
  if ! echo "$dom" | grep -q '^violations=0$'; then
    fail=1
  fi
  if ! echo "$dom" | grep -q '^stray_placeholders=0'; then
    echo "!! $r 渲染出未替换的占位符（Leptos 里把 {var} 写进了字符串字面量）" >&2
    fail=1
  fi
  if ! echo "$dom" | grep -q '===== DONE'; then
    echo "!! $r 没跑完（页面没渲染出内容或浏览器提前退出）" >&2
    fail=1
  fi
done

if [ "$fail" -ne 0 ]; then
  echo
  echo "❌ 有无障碍违规，见上。" >&2
  exit 1
fi
echo
echo "✅ 八个视图 violations=0，无渲染残留。incomplete 项要人工确认，不能当通过——"
echo "   四项的实测值见 docs/HANDOFF.md「incomplete 不等于通过」那张表（D54）。"
