#!/usr/bin/env bash
# 实时链路的**浏览器端到端**实测：真浏览器打开详情页、点「实时核验」，看它能不能
# 取到数、判完、印出与存证的指纹对账。
#
# 为什么需要它：取数段有 `just proxy-check`（Node 当 Workers 运行时），判定链有 927 条
# native 单测，但「wasm 里 `live::fetch` → 判定 → 面板渲染」这条链只有真浏览器能验。
# 2026-12-09 首次实测就抓到两处单测与门禁都看不见的东西：代理白名单拿拼了 base 的
# 路径去测（浙江永远 404），以及 `?proxy=` 的位置语义在文案里说不清（照着写会静默
# 不生效）。
#
# 为什么不进 `just check`：要联网（两个真实上游）、要 Chrome、要两个空闲端口；
# 塞进闸门只会让人绕过它。改完 `live.rs` / `detail_live.rs` / `proxy/src/index.js`
# 之后手动跑一次。
#
# 用法：just live-e2e        （等价于 bash scripts/live-e2e-check.sh）
# 退出码：0 = 面板真的取到数并印出指纹；非 0 = 有判据没过（上面会印逐条结果与面板全文）。
set -uo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DIST="$ROOT/crates/web/dist"
PROBE="_live-e2e-probe.html"

if [[ ! -f "$DIST/index.html" ]]; then
  echo "先在 $DIST 构建前端：just web" >&2
  exit 2
fi

# 找浏览器：和 verify-ui.sh / a11y.sh 同一套发现顺序，避免三处规则分叉。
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

# 端口动态挑：写死 8080 会在本机已有 `assay serve` 时连到别人的服务上
# （2026-12-09 踩过：curl 拿到 404，还以为是自己探针页没写对）。
free_port() {
  python3 -c "import socket;s=socket.socket();s.bind(('127.0.0.1',0));print(s.getsockname()[1]);s.close()"
}
SITE_PORT="$(free_port)"
PROXY_PORT="$(free_port)"

# id 从产物现读：写死一个 id 会在换批后变成一条永远 404 的假红。
ID="$(python3 -c "import json,sys;d=json.load(open(sys.argv[1]));print(d['datasets'][0]['id'])" "$ROOT/web/data.json" 2>/dev/null || true)"
if [[ -z "$ID" ]]; then
  echo "读不到 $ROOT/web/data.json 的第一条 id：实时端到端没法实测" >&2
  exit 2
fi

TMP="$(mktemp -d)"
SRV_PID=""
SHIM_PID=""
cleanup() {
  [[ -n "$SRV_PID" ]] && kill "$SRV_PID" 2>/dev/null
  [[ -n "$SHIM_PID" ]] && kill "$SHIM_PID" 2>/dev/null
  rm -f "$DIST/$PROBE"
  rm -rf "$TMP"
}
trap cleanup EXIT

cat > "$DIST/$PROBE" <<'HTML'
<!doctype html><meta charset="utf-8"><title>live e2e</title>
<body style="margin:0">
<iframe id="f" style="width:1300px;height:1100px;border:0"></iframe>
<pre id="o" style="font:12px/1.5 monospace;white-space:pre-wrap">WAIT</pre>
<script>
const f = document.getElementById('f');
const sleep = ms => new Promise(r => setTimeout(r, ms));
const out = [], bad = [];
const ck = (name, ok, detail) => {
  out.push((ok ? '  OK   ' : '  FAIL ') + name + (detail ? ' | ' + detail : ''));
  if (!ok) bad.push(name);
};
const ID = "__ID__";
const PROXY = "http://127.0.0.1:__PROXY_PORT__";
// `?proxy=` 必须写在 **hash 里**：`state::url::hash_query_string` 读的是 `#` 之后那截，
// 写成 `index.html?proxy=…#/detail/x` 读不到（页面会印「还没有配置实时代理地址」）。
f.src = "index.html#/detail/" + encodeURIComponent(ID) + "?proxy=" + encodeURIComponent(PROXY);
const doc = () => f.contentDocument;
async function until(fn, tries) {
  for (let i = 0; i < tries; i++) {
    try { if (fn()) return true; } catch (e) { /* iframe 还没文档 */ }
    await sleep(150);
  }
  return false;
}
function finish() {
  document.getElementById('o').textContent =
    out.join('\n') + '\n' + (bad.length ? 'RESULT=FAIL(' + bad.length + ')' : 'RESULT=PASS(' + out.length + ')');
}
(async () => {
  const hasBtn = await until(() => doc() && doc().querySelector('.live .btn'), 160);
  ck('详情页渲染出实时按钮', hasBtn, hasBtn ? '' : '找不到 .live .btn（页面没渲染 / 认不出源）');
  if (!hasBtn) { finish(); return; }
  const btn = doc().querySelector('.live .btn');
  ck('按钮文案非空', (btn.textContent || '').trim().length > 0, (btn.textContent || '').trim());
  const note = doc().querySelector('.live-proxy');
  ck('页面印出代理地址', !!note && (note.textContent || '').includes('127.0.0.1:__PROXY_PORT__'),
     note ? (note.textContent || '').trim().slice(0, 90) : '(无 .live-proxy)');
  const chip = doc().querySelector('.live .chip.warn');
  ck('「实时·未存证」徽标在场', !!chip, chip ? (chip.textContent || '').trim() : '(无)');
  btn.click();
  // 判据：必须真的取到数并判完（`.live-fp`）。`.live-bad` 一律算失败——
  // 这条实测验的是「链路通」，不是「失败时文案好看」。
  const got = await until(() => doc().querySelector('.live-fp') || doc().querySelector('.live-bad'), 240);
  const badEl = doc().querySelector('.live-bad');
  const fp = doc().querySelector('.live-fp');
  ck('取数与判定收口', got, got ? '' : '既没有 .live-fp 也没有 .live-bad');
  ck('取数成功（不是失败收口）', !!fp && !badEl,
     badEl ? '失败：' + (badEl.textContent || '').trim().slice(0, 200) : (fp ? '' : '没有 .live-fp'));
  if (fp) ck('印出实时指纹', (fp.textContent || '').includes('实时表格指纹'), (fp.textContent || '').trim().slice(0, 120));
  const panel = doc().querySelector('.live');
  out.push('  ---- 面板全文 ----');
  out.push((panel ? panel.textContent : '(无 .live)').replace(/\s+/g, ' ').trim().slice(0, 900));
  finish();
})();
</script>
HTML

# 占位符替换用 python：id 含 `+ / =`，sed 的分隔符与 `&` 都可能踩到。
python3 - "$DIST/$PROBE" "$ID" "$PROXY_PORT" <<'PY'
import pathlib
import sys

p = pathlib.Path(sys.argv[1])
s = p.read_text(encoding="utf-8")
s = s.replace("__ID__", sys.argv[2]).replace("__PROXY_PORT__", sys.argv[3])
p.write_text(s, encoding="utf-8")
PY

# 代理 shim：站点端口是动态挑的，必须把来源白名单传进去（否则 CORS 直接失败，
# 页面会把它报成「请求没发出去」，看着像上游挂了）。
ALLOWED_ORIGINS="http://127.0.0.1:$SITE_PORT" PORT="$PROXY_PORT" \
  node "$ROOT/scripts/live-e2e-shim.mjs" > "$TMP/shim.log" 2>&1 &
SHIM_PID=$!
python3 -m http.server "$SITE_PORT" --bind 127.0.0.1 --directory "$DIST" > "$TMP/serve.log" 2>&1 &
SRV_PID=$!

for _ in $(seq 1 40); do
  if curl -s -o /dev/null --max-time 2 "http://127.0.0.1:$SITE_PORT/$PROBE" &&
    curl -s -o /dev/null --max-time 5 "http://127.0.0.1:$PROXY_PORT/hz/api/tables?page=1&size=1"; then
    break
  fi
  sleep 0.25
done

echo "站点 http://127.0.0.1:$SITE_PORT · 代理 http://127.0.0.1:$PROXY_PORT · id $ID"
DOM="$("$CHROME" --headless=new --disable-gpu --no-sandbox \
  --virtual-time-budget=180000 --window-size=1400,1200 \
  --user-data-dir="$TMP/profile" \
  --dump-dom "http://127.0.0.1:$SITE_PORT/$PROBE" 2>/dev/null)"
REPORT="$(printf '%s' "$DOM" | sed -n '/<pre id="o"/,/<\/pre>/p' | sed 's/<[^>]*>//g')"
printf '%s\n' "$REPORT"

if printf '%s' "$REPORT" | grep -q 'RESULT=PASS'; then
  echo "实时链路浏览器端到端通过"
  exit 0
fi
echo "实时链路浏览器端到端失败（上面是逐条判据与面板全文）" >&2
[[ -s "$TMP/shim.log" ]] && { echo "--- 代理 shim 日志 ---" >&2; cat "$TMP/shim.log" >&2; }
exit 1
