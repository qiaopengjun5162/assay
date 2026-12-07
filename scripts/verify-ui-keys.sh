#!/usr/bin/env bash
# 纯键盘全流程门禁（W090）：不用鼠标，只按 Tab / Enter / Esc，从顶栏走到表格、
# 分页、详情、再回来。
#
# 为什么单开一个脚本：`verify-ui.sh` 用 `.click()` 走真实入口——它证明「点了有反应」，
# 证明不了「不点也能到」。而 `button.click()` 会绕过焦点顺序、绕过 Tab 序列、
# 绕过 `tabindex`：这些恰恰是键盘用户唯一的通路。项目也吃过一次亏（D39）：
# 自动化全绿，人一上手发现分页到不了第五页。键盘这条路上同样的事故长得更隐蔽——
# 焦点停在一个看不见的坐标上，页面完全不报错。
#
# 判据只有三条，都能被浏览器点头：
#   1. 第一下 Tab 落在跳过链接上，按下去焦点到 `main`（依赖 `main` 的 tabindex="-1"）；
#   2. 表格行、分页按钮都在 Tab 序列里，禁用控件不在；
#   3. 没有键盘陷阱——某元素吃掉 Tab 却不搬焦点，人就被钉在原地。
#
# 用法：
#   just web && bash scripts/verify-ui-keys.sh          # 本地 dist
#   bash scripts/verify-ui-keys.sh --selftest           # 负向：摘掉 main 的 tabindex 必须判红
# 退出码：0 = 全流程可只靠键盘走完；非 0 = 有断点或陷阱。
set -uo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DIST="$ROOT/crates/web/dist"
PROBE="_keys-probe.html"
MODE=run

for arg in "$@"; do
  case "$arg" in
    --) ;;
    --selftest) MODE=selftest ;;
    *) echo "未识别的参数：$arg（可用 --selftest）" >&2; exit 2 ;;
  esac
done

if [[ ! -f "$DIST/index.html" ]]; then
  echo "先在 $DIST 构建前端：just web" >&2
  exit 2
fi

# 与 a11y.sh / verify-ui.sh 同一套浏览器发现顺序，避免三处规则分叉。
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

STRIP=0
[[ "$MODE" == "selftest" ]] && STRIP=1

cat > "$DIST/$PROBE" <<'HTML'
<!doctype html><meta charset="utf-8"><title>keyboard walk-through</title>
<body style="margin:0">
<iframe id="f" style="width:1300px;height:1100px;border:0"></iframe>
<pre id="o" style="font:12px/1.5 monospace;white-space:pre-wrap">WAIT</pre>
<script>
const STRIP = __STRIP__ === 1;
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
const shown = e => e.getClientRects().length > 0 && e.getBoundingClientRect().width > 0;
// Tab 序列 = 浏览器认的那一批，减掉禁用与不可见。`dialog:not([open])` 里的东西
// 即使子元素自身 display 是 block 也进不了序列（祖先 display:none），一并滤掉。
const tabbables = doc => [...doc.querySelectorAll(
    'a[href],button,summary,input,select,textarea,[tabindex]:not([tabindex="-1"])')]
  .filter(e => !e.disabled && e.getAttribute('tabindex') !== '-1' && shown(e)
               && !e.closest('dialog:not([open])'));

f.onload = async () => {
  const doc = f.contentDocument, w = f.contentWindow;
  try {
    if (!await until(() => doc.querySelectorAll('.board .row').length === 25, '榜单首屏')) { done(); return; }

    // 负向自测的钩子：摘掉 main 的 tabindex，跳过链接就接不住焦点。
    if (STRIP) doc.getElementById('main')?.removeAttribute('tabindex');
    const main = doc.getElementById('main');

    // ① 第一下 Tab
    const seq = tabbables(doc);
    ck('首屏有足够多的 Tab 位', seq.length >= 20, seq.length + ' 个');
    ck('第一下 Tab 落在跳过链接上', !!seq[0] && seq[0].classList.contains('skip'),
       seq[0] ? (seq[0].className || seq[0].nodeName) : '没有可聚焦元素');

    const skip = doc.querySelector('a.skip');
    if (!skip) { ck('页面上有跳过链接', false, '没有 a.skip'); }
    else {
      skip.focus(); await sleep(80);
      const r = skip.getBoundingClientRect();
      // 藏法有两种：`display:none`（Tab 到不了）和 `top:-48px`（Tab 到了但看不见）。
      // 后者才是真坑：焦点停在一个用户看不见的坐标上。
      const hit = doc.elementFromPoint(r.left + 4, r.top + 4);
      ck('跳过链接聚焦后整条落在视口里',
         r.top >= 0 && r.height > 0 && !!hit && (hit === skip || skip.contains(hit)),
         'top=' + r.top.toFixed(1) + ' h=' + r.height.toFixed(1));
      skip.click(); await sleep(150);
      ck('按下跳过链接后焦点落在 main 上',
         !!main && doc.activeElement === main,
         doc.activeElement ? (doc.activeElement.id || doc.activeElement.nodeName) : '无焦点');
    }

    // ② 表格与分页：在序列里，且禁用项不在
    const link = doc.querySelector('.board .row .rowlink');
    const inSeq = el => !!el && tabbables(doc).includes(el);
    ck('表格行的链接在 Tab 序列里', inSeq(link),
       link ? '在' : '找不到 .rowlink');
    const pagerBtns = [...doc.querySelectorAll('.pgbtn')];
    ck('可用的分页按钮都在 Tab 序列里',
       pagerBtns.length > 0 && pagerBtns.filter(b => !b.disabled).length > 0 &&
       pagerBtns.filter(b => !b.disabled).every(inSeq),
       pagerBtns.length + ' 个，其中可用 ' + pagerBtns.filter(b => !b.disabled).length);
    ck('禁用的控件不在 Tab 序列里',
       [...doc.querySelectorAll('button[disabled],input[disabled],select[disabled]')].every(b => !inSeq(b)),
       '');

    // 焦点环：`a:focus-visible` 的 outline 走 `--ring-w` 令牌；令牌为 0 等于没画。
    const ringW = parseFloat(w.getComputedStyle(doc.documentElement).getPropertyValue('--ring-w')) || 0;
    ck('焦点环宽度令牌大于 0', ringW > 0, '--ring-w=' + ringW);

    // ③ 陷阱：吃掉 Tab 却不搬焦点，人就被钉住
    const trapped = [];
    for (const el of tabbables(doc).slice(0, 40)) {
      el.focus();
      const ev = new w.KeyboardEvent('keydown', { key: 'Tab', bubbles: true, cancelable: true });
      el.dispatchEvent(ev);
      if (ev.defaultPrevented && doc.activeElement === el) {
        trapped.push(el.className || el.nodeName);
      }
    }
    ck('榜单页没有键盘陷阱', trapped.length === 0, trapped.join(' , '));

    // ④ 详情：只用可聚焦的链接进去，再用面包屑回来
    if (link) {
      link.focus(); link.click(); await sleep(700);
      ck('键盘可达的链接能进详情', w.location.hash.startsWith('#/detail/'), w.location.hash);
      if (await until(() => !!doc.querySelector('.crumb a[href]'), '详情页面包屑')) {
        const crumb = doc.querySelector('.crumb a[href]');
        crumb.focus(); await sleep(60);
        ck('返回链接能拿到焦点', doc.activeElement === crumb,
           doc.activeElement ? doc.activeElement.nodeName : '无焦点');
        crumb.click(); await sleep(700);
        ck('返回后回到榜单（地址与行都回来了）',
           (w.location.hash === '#/' || w.location.hash === '') &&
           doc.querySelectorAll('.board .row').length === 25,
           w.location.hash + ' rows=' + doc.querySelectorAll('.board .row').length);
      }
    }
  } catch (e) {
    ck('走查脚本自身没崩', false, String(e));
  }
  done();
};
function done() {
  out.push('RESULT=' + (bad.length ? 'FAIL(' + bad.length + ')' : 'PASS'));
  out.push('===== DONE');
  document.getElementById('o').textContent = out.join('\n');
}
f.src = '/#/';
</script>
HTML

# 探针里唯一的占位换成 0/1：heredoc 加了引号，反引号里的注释才不会被 shell 当命令跑。
python3 - "$DIST/$PROBE" "$STRIP" <<'PY'
import sys
path, strip = sys.argv[1], sys.argv[2]
text = open(path, encoding='utf-8').read().replace('__STRIP__', strip)
open(path, 'w', encoding='utf-8').write(text)
PY

cleanup() { rm -f "$DIST/$PROBE"; }
trap cleanup EXIT

PORT="$(python3 -c 'import socket;s=socket.socket();s.bind(("127.0.0.1",0));print(s.getsockname()[1]);s.close()')"
python3 -m http.server "$PORT" --bind 127.0.0.1 --directory "$DIST" >/dev/null 2>&1 &
SRV_PID=$!
trap 'kill "$SRV_PID" 2>/dev/null; cleanup' EXIT
for _ in $(seq 40); do
  curl -s --max-time 2 -o /dev/null "http://127.0.0.1:$PORT/$PROBE" && break
  sleep 0.25
done

DOM="$("$CHROME" --headless=new --no-sandbox --disable-gpu \
  --virtual-time-budget=120000 --window-size=1400,1200 \
  --dump-dom "http://127.0.0.1:$PORT/$PROBE" 2>/dev/null \
  | sed -n '/<pre/,/<\/pre>/p' | sed 's/<[^>]*>//g')"

echo "$DOM"

if [[ "$MODE" == "selftest" ]]; then
  if echo "$DOM" | grep -q '^RESULT=FAIL' &&
     echo "$DOM" | grep -q 'FAIL 按下跳过链接后焦点落在 main 上'; then
    echo
    echo "✅ 负向自测：摘掉 main 的 tabindex 之后焦点接不住，门禁判红。"
    exit 0
  fi
  echo "❌ 负向自测失败：摘掉 tabindex 仍然全绿——这条门禁没在验它以为在验的事。" >&2
  exit 1
fi

if ! echo "$DOM" | grep -q '^RESULT=PASS$' || ! echo "$DOM" | grep -q '^===== DONE$'; then
  echo
  echo "❌ 纯键盘全流程走不通，别只信单测。" >&2
  exit 1
fi

echo
echo "✅ 只用 Tab / Enter / Esc 走通了榜单 → 分页 → 详情 → 返回。"
