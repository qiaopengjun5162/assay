#!/usr/bin/env bash
# 打印产出校验（W097）：逐视图真的打一份 PDF，再从纸面上把五条判据数出来。
#
# 为什么需要它：打印样式（W072）改完之后，没有人会再按一次打印预览——它是全站唯一
# 「只在第三种介质上才成立」的样式，屏幕上怎么翻都看不出问题。能固化的人工检查就该
# 固化成门禁：这里用无头 Chrome 真打印，判的是**纸面上有什么**，不是「CSS 里写了什么」。
#
# 五条判据，每条都对应一个 W072 修掉、也可能被后来的改动重新弄坏的病：
#
#   1. 控件不上纸   `button / input / select / textarea` 的可见文本不许出现在 PDF 里。
#                   唯一的例外是可排序表头（`button.dtable-sort`）——列名长在按钮里，
#                   藏了按钮整列就无名，所以它的文本必须**在**纸上。
#   2. 深色也白底   亮、暗两套主题各打一遍，逐页量灰度：背景均值接近白、暗像素是少数。
#                   屏幕上深色的页面打出来若还是黑的，纸面就是一整块墨。
#   3. 折叠全展开   `<details>` 收起的内容必须出现在 PDF 文本里。页面上没有长表时
#                   （冻结批次的表都在 12 列以内），往 DOM 里注入一个收起的探针
#                   `<details>`，让这条判据始终有活样本，而不是「没样本就算过」。
#   4. 外链印 URL   `href` 不以 `#` 开头的、打印时可见的链接，纸面上必须跟着
#                   `（URL）`；站内 hash 链接反而必须**不印**——纸上输不进 `#/detail/…`。
#   5. 宽表不截断   打印媒体下表格不许横向溢出（真溢出时右边的列直接掉出纸外），
#                   且每张表的最后一个单元格文本必须出现在 PDF 里。
#
# 另外记页数：详情页四页（W072 的实测值），任一视图页数暴涨说明分页规则被改坏了。
#
# 做法：静态服务 dist → CDP 驱动无头 Chrome（`Network.setBypassServiceWorker`，否则
# 第二次加载起 index.html 被 service worker 缓存收走，自测的假样式根本不生效）→
# `Emulation.setEmulatedMedia(print)` → 取 DOM 事实 → `Page.printToPDF` →
# `pdftotext` 取文本、`pdftoppm -gray` 取每页灰度。
# 有文本的地方用文本判，有像素的地方用像素判，两条证据都打出来。
#
# 每个视图 × 两套主题各一份 PDF；退出即删（`--keep` 保留）。
#
# ── 每条判据都能独立造假例（见 --selftest）────────────────────────────────
#
#   A 控件上纸    `button,input{display:inline-block!important}` → 判据 1 红
#   B 深色不白底  `html,body{background:#111!important;color:#eee!important}` → 判据 2 红
#   C 截断+收起+不印地址
#                 min-width 顶回 1600px / `details:not([open])>*{display:none}` /
#                 `a[href]::after{content:""}` → 判据 3、4、5 红
# 另加一次干净站点做正向对照：「永远红」的门禁和永远绿的一样坏。
#
# 用法：
#   just web && bash scripts/ui-print.sh                 # 八视图 × 两主题
#   bash scripts/ui-print.sh --only list,detail          # 只跑两个视图（调样式时用）
#   bash scripts/ui-print.sh --keep                      # 留下 PDF 逐页看
#   bash scripts/ui-print.sh --selftest                  # 负向自测：三条假例必须红
# 退出码：0 = 十条判据全绿；1 = 有判据红；2 = 环境问题（没构建 / 没 Chrome / 没 poppler）。
set -uo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DIST="$ROOT/crates/web/dist"
MODE=normal
ONLY=""
KEEP=0
OUT=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --) shift ;;
    --selftest) MODE=selftest; shift ;;
    --keep) KEEP=1; shift ;;
    --only)
      [[ $# -ge 2 ]] || { echo "--only 需要一个逗号分隔的视图名" >&2; exit 2; }
      ONLY="$2"; shift 2 ;;
    --out)
      [[ $# -ge 2 ]] || { echo "--out 需要一个目录参数" >&2; exit 2; }
      OUT="$2"; shift 2 ;;
    *) echo "未识别的参数：$1（可用 --only / --out / --keep / --selftest）" >&2; exit 2 ;;
  esac
done

[[ -f "$DIST/index.html" ]] || { echo "先在 $DIST 构建前端：just web" >&2; exit 2; }
for tool in pdftotext pdftoppm pdftoppm pdfinfo; do
  command -v "$tool" >/dev/null || { echo "缺 $tool（brew install poppler）" >&2; exit 2; }
done

# 浏览器发现顺序与 a11y.sh / ui-shots.sh / ui-theme.sh 保持一致。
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

# 中文字体是这把尺子的量程，先报一句。缺了它，PDF 的**文本层**照样抽得出汉字
# （③④⑤ 全绿），纸面上却一个字都画不出来，只剩拉丁字母与边框——② 只会报
# 「暗像素 0.18%」，看起来像样式坏了。macOS 的字体走 CoreText、没有 fc-list，跳过。
if command -v fc-list >/dev/null 2>&1; then
  zh_fonts="$(fc-list :lang=zh 2>/dev/null | wc -l | tr -d ' ')"
  echo "中文字体：${zh_fonts:-0} 个（fc-list :lang=zh）"
  if [[ "${zh_fonts:-0}" -eq 0 ]]; then
    echo "  注意：这台机器没有中文字体，汉字在纸上会是空白，② 会异常偏低。" \
         "Linux 上装 fonts-noto-cjk；这不是样式坏了。"
  fi
fi

TMP="$(mktemp -d)"
cleanup() {
  if [[ "$KEEP" -eq 1 && -n "${OUT:-}" ]]; then
    echo "PDF 留在 $OUT"
  elif [[ -n "${OUT:-}" ]]; then
    rm -rf "$OUT"
  fi
  rm -rf "$TMP"
}
trap cleanup EXIT

# ── 驱动 ────────────────────────────────────────────────────────────────────
# 一个进程里做完「起服务 → 打开视图 → 换主题 → 打印 → 取证据」，中间不落中间状态。
cat >"$TMP/drive.py" <<'PY'
#!/usr/bin/env python3
"""打印产出证据采集 + 判据。

用法：drive.py <chrome> <站点目录> <PDF 目录> <view:src:ready,...>
退出码：0 = 全部判据通过；1 = 有判据红；2 = 驱动自身跑不完（渲染不出来）。
"""

import base64
import functools
import http.server
import json
import os
import re
import socket
import socketserver
import struct
import subprocess
import sys
import threading
import time
import urllib.request

# 页数上限。实测：list 10 / detail 4 / proofs 4 / depts 3 / dept 5（本批最大的部门 21 条），
# 余量给到 ~1.3~2 倍。超上限说明分页规则坏了（某个 break-inside 失效、或内容被重复渲染），
# 纸面从「四页结论」变成「一叠废纸」。上限按实测值定，换批后数据变了要人看一眼再动。
MAX_PAGES = {"list": 16, "detail": 7, "proof": 4, "dept": 6, "depts": 6, "proofs": 7, "checks": 4, "compare": 3}

# 探针：页面上没有长表时用它证「收起的 details 也会印出来」。token 足够独特，
# 撞不上正文。样式跟着主题走，不额外加色。
PROBE = """
<details class="print-probe" id="print-probe">
  <summary>打印折叠探针</summary>
  <p>PRINTDETAILSTOKEN</p>
</details>
"""

BAD = []


def ck(name, ok, detail=""):
    if not ok:
        BAD.append(name)
    print(("  PASS " if ok else "  FAIL ") + name + ((" | " + str(detail)) if detail else ""), flush=True)


def norm(s):
    return re.sub(r"\s+", " ", s or "").strip()


def compact(s):
    return re.sub(r"\s+", "", s or "")


class WS:
    """最小 WebSocket 客户端：CDP 只用文本帧，不引第三方库。"""

    def __init__(self, url):
        _, rest = url.split("://", 1)
        host_port, path = rest.split("/", 1)
        host, port = host_port.split(":")
        self.sock = socket.create_connection((host, int(port)), timeout=60)
        key = base64.b64encode(os.urandom(16)).decode()
        self.sock.sendall(
            (
                f"GET /{path} HTTP/1.1\r\nHost: {host_port}\r\nUpgrade: websocket\r\n"
                f"Connection: Upgrade\r\nSec-WebSocket-Key: {key}\r\n"
                "Sec-WebSocket-Version: 13\r\n\r\n"
            ).encode()
        )
        head = b""
        while b"\r\n\r\n" not in head:
            chunk = self.sock.recv(1)
            if not chunk:
                raise RuntimeError("WS 握手被断开")
            head += chunk
        if b"101" not in head.split(b"\r\n")[0]:
            raise RuntimeError(f"WS 握手失败：{head.split(b'\r\n')[0]!r}")
        self.buf = b""
        self.next_id = 0

    def send(self, obj):
        data = json.dumps(obj).encode()
        head = bytearray([0x81])
        n = len(data)
        if n < 126:
            head.append(0x80 | n)
        elif n < 65536:
            head.append(0x80 | 126)
            head += struct.pack(">H", n)
        else:
            head.append(0x80 | 127)
            head += struct.pack(">Q", n)
        mask = os.urandom(4)
        head += mask
        self.sock.sendall(bytes(head) + bytes(b ^ mask[i % 4] for i, b in enumerate(data)))

    def _read(self, n):
        while len(self.buf) < n:
            chunk = self.sock.recv(1 << 16)
            if not chunk:
                raise RuntimeError("WS 连接关闭")
            self.buf += chunk
        out, self.buf = self.buf[:n], self.buf[n:]
        return out

    def recv(self):
        while True:
            b0, b1 = self._read(2)
            opcode, n = b0 & 0x0F, b1 & 0x7F
            if n == 126:
                n = struct.unpack(">H", self._read(2))[0]
            elif n == 127:
                n = struct.unpack(">Q", self._read(8))[0]
            payload = self._read(n)
            if opcode == 0x1:
                return json.loads(payload)
            if opcode == 0x8:
                raise RuntimeError("WS 关闭帧")

    def call(self, method, params=None, session=None):
        self.next_id += 1
        msg = {"id": self.next_id, "method": method, "params": params or {}}
        if session:
            msg["sessionId"] = session
        self.send(msg)
        while True:
            reply = self.recv()
            if reply.get("id") == self.next_id:
                if "error" in reply:
                    raise RuntimeError(f"{method}: {reply['error']}")
                return reply.get("result", {})

    def close(self):
        try:
            self.sock.close()
        except OSError:
            pass


class Page:
    def __init__(self, ws, session):
        self.ws, self.s = ws, session

    def ev(self, expr):
        res = self.ws.call(
            "Runtime.evaluate",
            {"expression": expr, "returnByValue": True, "awaitPromise": True},
            session=self.s,
        )
        if res.get("exceptionDetails"):
            raise RuntimeError(str(res["exceptionDetails"].get("exception", {}).get("description")))
        return res.get("result", {}).get("value")

    def nav(self, url):
        self.ws.call("Page.navigate", {"url": url}, session=self.s)

    def wait(self, expr, tries=240):
        for _ in range(tries):
            try:
                if self.ev(expr):
                    return True
            except RuntimeError:
                pass  # 导航中执行上下文会短暂消失，不算错
            time.sleep(0.15)
        return False


def serve(root):
    class Handler(http.server.SimpleHTTPRequestHandler):
        def log_message(self, *a):
            pass

    http.server.SimpleHTTPRequestHandler.extensions_map[".wasm"] = "application/wasm"

    class Srv(socketserver.ThreadingTCPServer):
        daemon_threads = True

        def handle_error(self, request, client_address):
            # Chrome 收尾时会主动断开连接、导航被顶掉时也会——那不是门禁输出，
            # 逐条打 traceback 会把判据行淹掉。其他异常照常抛。
            if sys.exc_info()[0] in (BrokenPipeError, ConnectionResetError):
                return
            super().handle_error(request, client_address)

    srv = Srv(("127.0.0.1", 0), functools.partial(Handler, directory=root))
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    return srv


# 取 DOM 事实的脚本。**只在打印媒体下取**（display 依 `@media print` 算），
# 这正是「纸上会怎样」的那个值，而不是屏幕上的。
FACTS = """(() => {
  const norm = s => (s || '').replace(/\\s+/g, ' ').trim();
  const shownBy = el => getComputedStyle(el).display !== 'none'
    && getComputedStyle(el).visibility !== 'hidden'
    && el.getClientRects().length > 0;
  const controls = [...document.querySelectorAll('button, input, select, textarea')];
  const shown = [], hidden = [];
  for (const c of controls) {
    const txt = (c.innerText || c.value || c.placeholder || '').trim();
    if (!txt) continue;
    (shownBy(c) ? shown : hidden).push({ tag: c.tagName, sort: c.classList.contains('dtable-sort'), txt });
  }
  // 正文文本（去掉控件自身），供「隐藏控件的文字只是巧合出现在正文里」时脱敏。
  const clone = document.body.cloneNode(true);
  clone.querySelectorAll('button, input, select, textarea').forEach(e => e.remove());
  const bodyText = clone.textContent;

  const details = [...document.querySelectorAll('details')].map(d => ({
    open: d.open,
    shown: shownBy(d),
    bodyShown: [...d.children].filter(c => c.tagName !== 'SUMMARY').filter(shownBy).length,
    txt: [...d.children].filter(c => c.tagName !== 'SUMMARY').map(c => c.textContent).join(' ').slice(0, 120),
  }));

  const links = [...document.querySelectorAll('a[href]')]
    .filter(shownBy)
    .map(a => ({ href: a.getAttribute('href'), external: !a.getAttribute('href').startsWith('#') }));

  const tables = [...document.querySelectorAll('table')].map((t, i) => {
    const wrap = t.closest('.dtable-wrap, .tablewrap, .board, .preview-table') || t.parentElement;
    const lastRow = [...t.querySelectorAll('tbody tr')].pop();
    const cells = lastRow ? [...lastRow.querySelectorAll('td')] : [];
    return {
      i, cls: t.className, shown: shownBy(t),
      overflow: wrap.scrollWidth - wrap.clientWidth,
      sw: wrap.scrollWidth, cw: wrap.clientWidth,
      first: cells.length ? cells[0].innerText.trim() : '',
      last: cells.length ? cells[cells.length - 1].innerText.trim() : '',
    };
  });
  return JSON.stringify({ shown, hidden, bodyText, details, links, tables });
})()"""


def gray_stats(pdf, pages):
    """逐页灰度：均值、暗像素占比。pdftoppm 出 PGM（P5），自己解，不引 PIL。

    150 dpi 而不是 60：11px 的小字在 60 dpi 下只剩七像素高，笔画被抗锯齿摊
    成中间灰，能落到 96 以下的像素极少——笔画粗细与 hinting 一差（macOS 的
    字体 ↔ CI 的 Linux 字体），同一份产物就量出 1.1% 对 0.14%，差八倍。判据
    要的是「纸上有黑字」，量的却成了字体渲染。150 dpi 下笔画有实心的核，再
    往上（300）几乎不再变，两个平台量的是同一件事。
    """
    out = []
    for p in range(1, pages + 1):
        stem = str(pdf.with_suffix("")) + f".p{p}"
        subprocess.run(["pdftoppm", "-gray", "-r", "150", "-f", str(p), "-l", str(p), str(pdf), stem],
                       check=True, capture_output=True)
        pgm = next(iter(sorted(pdf.parent.glob(pdf.stem + f".p{p}*.pgm"))), None)
        if pgm is None:
            out.append(None)
            continue
        raw = pgm.read_bytes()
        parts = raw.split(b"\n", 3)
        if len(parts) < 4 or parts[0] != b"P5":
            out.append(None)
            continue
        data = parts[3]
        total = len(data) or 1
        out.append((sum(data) / total, sum(1 for v in data if v < 96) / total))
        pgm.unlink()
    return out


def main():
    chrome, site, outdir, views_arg = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4]
    views = [v.split(":") for v in views_arg.split(",") if v]
    out = __import__("pathlib").Path(outdir)
    out.mkdir(parents=True, exist_ok=True)

    srv = serve(site)
    base = f"http://127.0.0.1:{srv.server_address[1]}/"
    d = socket.socket()
    d.bind(("127.0.0.1", 0))
    dport = d.getsockname()[1]
    d.close()
    profile = f"{outdir}/profile"

    proc = subprocess.Popen(
        [
            chrome, "--headless=new", "--no-sandbox", "--disable-gpu",
            f"--remote-debugging-port={dport}", f"--user-data-dir={profile}",
            "--window-size=1280,900", "--no-first-run", "--no-default-browser-check",
            "about:blank",
        ],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )

    ws = None
    try:
        target = None
        for _ in range(300):
            try:
                with urllib.request.urlopen(f"http://127.0.0.1:{dport}/json/list", timeout=1) as r:
                    target = next((t for t in json.load(r) if t.get("type") == "page"), None)
                if target:
                    break
            except OSError:
                pass
            time.sleep(0.1)
        if not target:
            ck("连上浏览器", False, "DevTools 端点一直没起来")
            return 2

        ws = WS(target["webSocketDebuggerUrl"])
        sid = ws.call("Target.attachToTarget", {"targetId": target["id"], "flatten": True})["sessionId"]
        pg = Page(ws, sid)
        for dom in ("Page.enable", "Runtime.enable", "Network.enable"):
            ws.call(dom, session=sid)
        # service worker 会缓存优先地拿 index.html，自测改在 index.html 上的假样式
        # 会被上一份缓存盖掉——单跑绿、连跑红正是这么来的。
        ws.call("Network.setBypassServiceWorker", {"bypass": True}, session=sid)

        pg.nav(base)
        if not pg.wait("!!location.origin"):
            ck("打开站点", False)
            return 2

        for view, src, ready in views:
            for theme in ("light", "dark"):
                label = f"{view}/{theme}"
                print(f"── {label} ──", flush=True)
                pg.ev(f"localStorage.setItem('assay.v1.theme', {theme!r})")
                # 先落到 about:blank 再打开目标：同址 hash 导航不会重载，上一轮的 DOM
                # （连同注入的探针）会留在文档里，判据就数到自己上一轮的残骸。
                pg.nav("about:blank")
                pg.wait("document.readyState === 'complete'", tries=20)
                pg.nav(base + src)
                if not pg.wait(f"document.readyState === 'complete' && !!document.querySelector({ready!r})"):
                    rows = pg.ev("document.querySelectorAll('.board .row').length")
                    ck(f"{label} 渲染", False, "等不到 " + ready + f"，.board .row={rows}")
                    continue
                # 主题必须真的落到 `<html>` 上：主题没生效时 ② 会拿两遍亮色自证清白。
                th = pg.ev("document.documentElement.getAttribute('data-theme')")
                ck(f"{label} 主题生效", th == theme, f"data-theme={th!r}")
                # 探针挂在正文末尾：存在就留着（真 details 也一起判）。
                pg.ev(
                    "(() => { const w = document.querySelector('.wrap') || document.body;"
                    " const d = document.createElement('div');"
                    " d.innerHTML = " + repr(PROBE) + "; w.appendChild(d); return 1; })()"
                )
                ws.call("Emulation.setEmulatedMedia", {"media": "print"}, session=sid)
                time.sleep(0.25)
                facts = json.loads(pg.ev(FACTS))

                pdf = out / f"{view}-{theme}.pdf"
                res = ws.call(
                    "Page.printToPDF",
                    {
                        "printBackground": True, "preferCSSPageSize": True,
                        "paperWidth": 8.27, "paperHeight": 11.69,
                        "marginTop": 0, "marginBottom": 0, "marginLeft": 0, "marginRight": 0,
                    },
                    session=sid,
                )
                pdf.write_bytes(base64.b64decode(res["data"]))
                info = subprocess.run(["pdfinfo", str(pdf)], capture_output=True, text=True).stdout
                pages = int(re.search(r"^Pages:\s+(\d+)", info, re.M).group(1))
                text = subprocess.run(["pdftotext", str(pdf), "-"], capture_output=True, text=True).stdout
                flat, comp = norm(text), compact(text)
                # `→` `≥` `（` 这类符号的**字形**有没有、pdftotext 提不提得出来，随平台
                # 字体与 poppler 版本变：同一份 PDF，本地提取得到、CI 上提取不到。
                # 比对时去掉它们再试一次——被裁掉的整行连汉字数字都不在纸上，
                # 这一层回退救不回来，所以它不会把「真截断」放过。
                def sq(s):
                    return "".join(ch for ch in s if ch.isalnum() or ch in ".%")

                squeezed = sq(text)

                # 「这段文字印到纸上了吗」：整串能连起来最好；连不起来时退一步，
                # 任一段连续 win 个字符出现在纸面上就算印到了。纸面折行与字体子集
                # 都可能切一刀——一行被 `break-all` 折开、或某个字的 ToUnicode 没
                # 映射上，整串就对不上，但内容明明在纸上。只给 ⑤ 的末列用：数据性
                # 单元格里这么长的一段不会在别处重现，而地址不行（见 ④）。
                def on_paper(x, win=8):
                    x = compact(x)
                    if not x:
                        return True
                    if x in comp or sq(x) in squeezed:
                        return True
                    n = min(win, len(x))
                    return any(
                        x[i:i + n] in comp or sq(x[i:i + n]) in squeezed
                        for i in range(len(x) - n + 1)
                    )

                print(f"  PAGES={pages} PDF={pdf}", flush=True)

                # ① 控件不上纸。可排序表头是唯一例外，且它必须**在**纸上。
                sort_btns = [c for c in facts["shown"] if c["sort"]]
                intruders = [c for c in facts["shown"] if not c["sort"]]
                body_flat = norm(facts["bodyText"])
                leaked = [c for c in facts["hidden"] if norm(c["txt"]) and norm(c["txt"]) not in body_flat and norm(c["txt"]) in flat]
                if intruders or leaked:
                    first = (intruders + leaked)[0]
                    ck(f"{label} ① 控件不上纸", False,
                       f"「{first['txt'][:40]}」({first['tag']}) 印在纸上；共 {len(intruders) + len(leaked)} 处")
                else:
                    miss = [c for c in sort_btns if norm(c["txt"]) not in flat]
                    ck(f"{label} ① 控件不上纸", not miss,
                       f"可排序表头 {len(sort_btns)} 个，缺文本：{[m['txt'][:20] for m in miss]}" if miss
                       else f"其余控件 {len(facts['hidden'])} 个都没上纸，可排序表头 {len(sort_btns)} 个留着")

                # ② 白底黑字：背景均值接近白，暗像素是少数但不是 0（有字）。
                # 下限 0.3% 在 150 dpi 下留了五倍余量（实测最稀的一页 1.7%），
                # 而「字被压成半透明」（打印把入场动画重跑一遍那类故障，51% 灰）
                # 一个像素都到不了 96，仍然判红。
                stats = gray_stats(pdf, pages)
                worst = min((s[0] for s in stats if s), default=0)
                dark_fracs = [s[1] for s in stats if s]
                ink = sum(dark_fracs) / (len(dark_fracs) or 1)
                most_ink = max(dark_fracs, default=0)
                ok_bg = worst >= 235 and ink >= 0.003 and most_ink <= 0.30
                ck(f"{label} ② 白底黑字", ok_bg,
                   f"最暗页均值 {worst:.0f}（要 ≥235）、暗像素均值 {ink * 100:.2f}%（要 0.3%~30%）、单页最多 {most_ink * 100:.2f}%（要 ≤30%）"
                   + ("" if ok_bg else "；逐页暗像素：" + str([round(x * 100, 2) for x in dark_fracs])))

                # ③ 折叠全展开：每条 details 的正文都得在 PDF 文本里。
                det = facts["details"]
                folded = [d for d in det if not d["bodyShown"] or (d["txt"] and norm(d["txt"]) not in flat)]
                ck(f"{label} ③ 折叠全展开", not folded,
                   f"{len(det)} 条 details 里 {len(folded)} 条没展开"
                   + (f"（如「{folded[0]['txt'][:30]}」）" if folded else ""))

                # ④ 外链印地址、站内 hash 链接不印。
                # 地址只看**开头** 12 个字符：`::after` 里写了 `word-break: break-all`，
                # 尾巴可在任意字符间折行，整串拼不回来；开头既能认出是哪条地址（
                # `reports/…`、`https://…`），又短到一次折行不会把它劈开。
                # 不能拿「任意 12 字符窗口」放水：数据集 id 在证据路径里也出现，
                # 地址根本没印也能撮上。全角括号只是装饰，不参与判定。
                ext = [l for l in facts["links"] if l["external"]]
                hsh = [l for l in facts["links"] if not l["external"]]

                def addr_on_paper(h):
                    return h[:12] in comp or sq(h[:12]) in squeezed

                miss_url = [l["href"] for l in ext if not addr_on_paper(l["href"])]
                leak_hsh = [l["href"] for l in hsh if f"（{l['href']}" in comp or f"({l['href']}" in comp]
                if miss_url:
                    # 失败时把纸面上近似的那几行打出来：分得清「字形没提取到」与
                    # 「整段被分页裁掉」——前者是尺子，后者是样式。
                    tail = miss_url[0].split("/")[-1][:8]
                    print("  INFO PDF 里含「" + tail + "」的行："
                          + str([ln.strip() for ln in text.splitlines() if tail in ln][:3]), flush=True)
                if not ext and not hsh:
                    ck(f"{label} ④ 链接地址", True, "页面上没有可见链接")
                else:
                    ck(f"{label} ④ 链接地址", not miss_url and not leak_hsh,
                       f"外链 {len(ext)} 条缺 {len(miss_url)}：{miss_url[:2]}；hash {len(hsh)} 条印出了 {len(leak_hsh)}：{leak_hsh[:2]}"
                       if (miss_url or leak_hsh) else f"外链 {len(ext)} 条都印了地址，hash {len(hsh)} 条都没印")

                # ⑤ 宽表不截断：打印媒体下不许横向溢出，末列文本必须在纸上。
                # 只判打印时看得见的表：藏起来的那张（列表页的规则表挂在 howto 下）印不上纸，
                # 把它的末列一起要求就是误伤。
                tabs = [t for t in facts["tables"] if t["shown"]]
                if not tabs:
                    ck(f"{label} ⑤ 宽表不截断", True, "打印时没有可见表格")
                else:
                    over = [t for t in tabs if t["overflow"] > 1]
                    # 单元格里的文字会换行成好几个块（屏幕上正是被 nowrap+ellipsis 截掉的那几段），
                    # 逐行判在不在纸上，比整块比对稳——整块会被相邻列的阅读顺序打散。
                    def lost(t):
                        # 按「去掉空白后」比：`<span>缺</span><span>声明里…</span>` 的
                        # innerText 没有空格，PDF 里渲染出来有——比原文会假红。
                        lines = [compact(x) for x in (t["last"] or "").splitlines() if norm(x)]

                        # 判「整列消失」而不是「每一块都在」：表格跨页时最后一行常坐
                        # 在页边界上，行高差一两个像素就有一块被切到下一页——那是
                        # 分页，不是截断（页数由 ⑥ 管）。横向被挤出纸外时一块都印不
                        # 出来，所以「一块都不在」才是真截断。
                        return [] if any(on_paper(x) for x in lines) else lines

                    cut = [(t, lost(t)) for t in tabs if lost(t)]
                    ck(f"{label} ⑤ 宽表不截断", not over and not cut,
                       (f"溢出 {len(over)} 张（如 .{over[0]['cls'].split()[0]} {over[0]['sw']}>{over[0]['cw']}）" if over else "")
                       + (f" 末列文本丢失 {len(cut)} 张（如「{cut[0][1][0][:20]}」）" if cut else ""))
                    if cut and cut[0][1]:
                        head = "".join(ch for ch in cut[0][1][0] if ch.isalnum())[:6]
                        print("  INFO PDF 末列附近的行："
                              + str([ln.strip() for ln in text.splitlines() if head and head in compact(ln)][:3]), flush=True)
                    if not over and not cut:
                        print(f"  INFO 表格 {len(tabs)} 张，末列各行文本都在纸上（如「{norm(tabs[0]['last'])[:24]}」）")

                # ⑥ 页数：暴涨说明分页规则被改坏。
                limit = MAX_PAGES.get(view, 8)
                ck(f"{label} ⑥ 页数", pages <= limit, f"{pages} 页（上限 {limit}）")
    except Exception as exc:  # noqa: BLE001 - 任何异常落成一条 FAIL，不留半截绿
        ck("运行没抛异常", False, f"{type(exc).__name__}: {exc}")
    finally:
        if ws:
            ws.close()
        proc.terminate()
        try:
            proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            proc.kill()
        try:
            srv.shutdown()
            srv.server_close()
        except Exception:  # noqa: BLE001 - 上面可能已经关过
            pass

    print("RESULT=" + (f"FAIL({len(BAD)})" if BAD else "PASS"), flush=True)
    return 0 if not BAD else 1


if __name__ == "__main__":
    sys.exit(main())
PY

# 视图表与 Route 枚举同序（ui-shots / ui-theme 用的是同一张表，改一处要一起改）。
# 详情页取的是有 4 列声明、3 列样例、带逐列对照的那一条：纸面上有结论也有表。
# compare 的就绪标记不是 `.cmp`：那个根容器在数据到手前就渲染，等到的是「缺批」
# 空态（完整表格与空态的页数、末列文本都不一样）——见 ui-geom.sh 里的同名注释。
VIEWS_ALL='list:/#/:.board .row a.rowlink
detail:/#/detail/HuZoVx_QGmxtyEgbHu_Ulw%3D%3D:.detail-title
proof:/#/proof/HuZoVx_QGmxtyEgbHu_Ulw%3D%3D:.pass-card
dept:/#/dept/%E9%87%91%E5%8D%8E%E5%B8%82%E7%94%9F%E6%80%81%E7%8E%AF%E5%A2%83%E5%B1%80:.board .row a.rowlink
depts:/#/depts:.deptcard
proofs:/#/proofs:.board .row a.rowlink
checks:/#/checks:.checktable tbody tr
compare:/#/compare:#cmp-a option'

pick_rows() { # 用 --only 过滤；未知视图名当场红，不静默少跑
  local want="${1:-}"
  [[ -z "$want" ]] && { printf '%s\n' "$VIEWS_ALL"; return 0; }
  local row name
  while IFS= read -r row; do
    name="${row%%:*}"
    if [[ ",$want," == *",$name,"* ]]; then
      printf '%s\n' "$row"
    fi
  done <<<"$VIEWS_ALL"
}

run_site() { # 站点目录 → 打印并判定（stdout 原样透传，返回值即判定）
  local site="$1" dir="$2" rows
  rows="$(pick_rows "$ONLY")"
  [[ -n "$rows" ]] || { echo "视图名不认识：$ONLY" >&2; return 2; }
  local arg="" row
  while IFS= read -r row; do
    arg="${arg:+$arg,}$row"
  done <<<"$rows"
  python3 "$TMP/drive.py" "$CHROME" "$site" "$dir" "$arg"
}

OUT="${OUT:-$ROOT/target/ui-print}"
case "$OUT" in /*) ;; *) OUT="$PWD/$OUT" ;; esac

if [[ "$MODE" != selftest ]]; then
  echo "== 打印产出：$(pick_rows "$ONLY" | wc -l | tr -d ' ') 视图 × 亮暗两套 =="
  run_site "$DIST" "$OUT"
  exit $?
fi

# ── 负向自测 ────────────────────────────────────────────────────────────────
# 每条假例只破坏自己的判据，其余保持正常；另有干净站点做正向对照。
# 判定「红在预期的那条判据上」，不是「只要有红就算数」——否则一道永远红的门禁也能过自测。
echo "== 负向自测：干净站点 + 三种假样式 =="
ONLY="${ONLY:-list,detail}"

fake_site() { # 名称 + 追加到 </head> 前的假样式
  local name="$1" css="$2"
  local site="$TMP/$name"
  cp -R "$DIST" "$site"
  python3 - "$site/index.html" "$css" <<'PY'
import sys
path, css = sys.argv[1], sys.argv[2]
html = open(path, encoding="utf-8").read()
open(path, "w", encoding="utf-8").write(html.replace("</head>", f"<style>{css}</style></head>", 1))
PY
  printf '%s\n' "$site"
}

expect_red() { # 名称 + 期望出现的判据名 + 站点
  local name="$1" needle="$2" site="$3" log="$TMP/$1.log" rc
  run_site "$site" "$TMP/out-$name" >"$log" 2>&1
  rc=$?
  if [[ "$rc" -eq 1 ]] && grep -q "FAIL .*$needle" "$log"; then
    grep -E "^(RESULT|  FAIL)" "$log" | sed 's/^/  /'
    echo "  ✅ $name：判红在「$needle」上"
  else
    grep -E "^(RESULT|  FAIL)" "$log" | sed 's/^/  /'
    echo "  ❌ $name：期望 rc=1 且红在「$needle」，实际 rc=$rc" >&2
    return 1
  fi
}

fail=0
echo "── 正向对照：干净站点必须绿 ──"
if run_site "$DIST" "$TMP/out-clean" >"$TMP/clean.log" 2>&1; then
  echo "  ✅ 干净站点全绿（不是永远红）"
else
  grep -E '^  FAIL' "$TMP/clean.log" | sed 's/^/  /'
  echo "  ❌ 干净站点都过不去，自测没有正向对照" >&2
  fail=1
fi

echo "── 假例 A：控件全部印上纸 ──"
expect_red controls-print ① "$(fake_site controls 'button,input,select,textarea{display:inline-block!important}')" || fail=1

echo "── 假例 B：深色主题原样打成黑底 ──"
expect_red dark-paper ② "$(fake_site dark 'html,body{background:#111!important;color:#eee!important}')" || fail=1

echo "── 假例 C：折叠不展开 + 外链不印 + 宽表顶宽被截 ──"
expect_red clipped-collapsed ⑤ "$(fake_site clipped 'details:not([open])>*:not(summary){display:none!important}
a[href]:not([href^="#"]):after{content:""!important}
.dtable,.checktable{min-width:1600px!important;width:1600px!important}')" || fail=1
# 同一份假例顺带确认 ③④ 也红：一条假例同时破坏三条判据时，三条都要报出来。
for n in ③ ④; do
  if grep -q "FAIL .*$n" "$TMP/clipped-collapsed.log"; then
    echo "  ✅ clipped-collapsed：判据 $n 也红了"
  else
    echo "  ❌ clipped-collapsed：判据 $n 没红（假例没打到点上）" >&2
    fail=1
  fi
done

if [[ "$fail" -ne 0 ]]; then
  echo "❌ 负向自测失败：有假例没被判红，或干净站点被误杀。" >&2
  exit 1
fi
echo "✅ 自测通过：三条假例各自判红在对应判据上，干净站点不误杀。"
