#!/usr/bin/env bash
# 断网壳实测（W093）：装一次站点 → 把网掐掉 → 看它还能不能打开。
#
# 为什么要有它：service worker 的全部价值只在「网断了」那一刻成立，而那一刻恰好
# 是所有普通门禁都不在跑的时段。单测钉得住占位符、缓存名、@import 抓取这些静态
# 事实，钉不住「断网刷新到底给不给页面」——那只能真断网跑一遍。
#
# 断网两段，一段比一段狠：
#   A. 网关式失败：服务器在，但一律回 503。模拟会场 wifi「连上了但不通」。
#   B. 彻底不通：把监听关掉，后续连接直接被拒。模拟真的没网。
# 两段都要求：条目照常渲染、状态条明确写着「离线 / 存档 / 不是新数据」。
# 白屏不算过，装成新数据也不算过。
#
# 为什么用 CDP 而不是 `--dump-dom`：dump 是在 load 那一刻吐 DOM，而要等的东西
# （worker 安装、缓存落盘、两次断网重载）全在 load 之后。也试过用挂住的子资源去拖
# load：隐藏的图会被推迟加载、deferred 脚本会提前失败，成败取决于浏览器心情。
# 现在每一步都是「导航 → 轮询条件 → 取值」，稳定，取值本身也打出来当证据。
#
# 用法：
#   just web && bash scripts/verify-offline.sh     # 在本地 dist 上实测
#   bash scripts/verify-offline.sh --selftest      # 负向：删掉 sw.js 必须判红
# 退出码：0 = 断网仍可打开且状态明确；1 = 有断言失败；2 = 环境问题（没构建 / 没 Chrome）。
set -uo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DIST="$ROOT/crates/web/dist"
MODE=live

for arg in "$@"; do
  case "$arg" in
    --selftest) MODE=selftest ;;
    *) echo "未识别的参数：$arg（可用 --selftest）" >&2; exit 2 ;;
  esac
done

if [[ ! -f "$DIST/index.html" ]]; then
  echo "先在 $DIST 构建前端：just web" >&2
  exit 2
fi
if [[ ! -f "$DIST/sw.js" ]]; then
  echo "dist 里没有 sw.js：trunk 的 post_build 钩子没跑（检查 Trunk.toml）" >&2
  exit 2
fi
if grep -q '__ASSAY_BUILD__' "$DIST/sw.js"; then
  echo "dist/sw.js 里还留着 __ASSAY_BUILD__：钩子没替换构建号，缓存永远不会失效" >&2
  exit 2
fi

# 找浏览器：和 verify-ui.sh / a11y.sh 同一套顺序。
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
trap 'rm -rf "$TMP"' EXIT

cat >"$TMP/drive.py" <<'PY'
#!/usr/bin/env python3
"""断网壳实测驱动：起静态服务 → CDP 驱动无头 Chrome → 断网后断言页面还在。

服务开在同一进程里，断网直接改状态：503 = 「连上了但不通」，关监听 = 彻底不通。
用法：python3 drive.py <chrome> <站点目录> <profile 目录>
退出码：0 = 全部断言通过；1 = 有断言失败。
"""

import base64
import functools
import http.server
import json
import os
import pathlib
import socket
import socketserver
import struct
import subprocess
import sys
import threading
import time
import urllib.request

BAD = []
STATE = {"offline": False}


def ck(name, ok, detail=""):
    if not ok:
        BAD.append(name)
    print(("  OK   " if ok else "  FAIL ") + name + ((" | " + str(detail)) if detail else ""), flush=True)


def serve(root):
    class Handler(http.server.SimpleHTTPRequestHandler):
        def log_message(self, *a):
            pass

        def do_GET(self):
            if STATE["offline"]:
                # 503 而不是空响应：worker 把非 2xx 当失败，这条路径才走得到缓存。
                self.send_response(503)
                self.send_header("Retry-After", "1")
                self.send_header("Content-Length", "0")
                self.end_headers()
                return
            return super().do_GET()

    # 真站点会给 wasm 这个类型；不给的话 instantiateStreaming 会退回 arrayBuffer，
    # 页面照样能开，但验的就不是线上那条路径了。
    http.server.SimpleHTTPRequestHandler.extensions_map[".wasm"] = "application/wasm"
    srv = socketserver.ThreadingTCPServer(("127.0.0.1", 0), functools.partial(Handler, directory=root))
    srv.daemon_threads = True
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    return srv


class WS:
    """最小 WebSocket 客户端：CDP 只用文本帧，不引第三方库。"""

    def __init__(self, url):
        _, rest = url.split("://", 1)
        host_port, path = rest.split("/", 1)
        host, port = host_port.split(":")
        self.sock = socket.create_connection((host, int(port)), timeout=30)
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

    def evaluate(self, expr):
        res = self.ws.call(
            "Runtime.evaluate",
            {"expression": expr, "returnByValue": True, "awaitPromise": True},
            session=self.s,
        )
        if res.get("exceptionDetails"):
            raise RuntimeError(str(res["exceptionDetails"].get("exception", {}).get("description")))
        return res.get("result", {}).get("value")

    def navigate(self, url):
        self.ws.call("Page.navigate", {"url": url}, session=self.s)

    def reload(self):
        self.ws.call("Page.reload", {"ignoreCache": False}, session=self.s)

    def wait(self, expr, label, tries=120):
        for _ in range(tries):
            try:
                if self.evaluate(expr):
                    return True
            except RuntimeError:
                pass  # 导航中执行上下文会短暂消失，不算错
            time.sleep(0.15)
        ck(label, False, "等不到，页面没渲染出来")
        return False


READY = "document.querySelectorAll('.board .row').length"
NOTE = "document.querySelector('#assay-offline-note')?.textContent || ''"
OFFLINE_ATTR = "document.documentElement.getAttribute('data-assay-offline')"


def main():
    chrome, root, profile = sys.argv[1], sys.argv[2], sys.argv[3]
    sw_file = pathlib.Path(root) / "sw.js"
    original_sw = sw_file.read_bytes() if sw_file.exists() else b""
    srv = serve(root)
    base = f"http://127.0.0.1:{srv.server_address[1]}/"
    dev = socket.socket()
    dev.bind(("127.0.0.1", 0))
    dport = dev.getsockname()[1]
    dev.close()

    proc = subprocess.Popen(
        [
            chrome, "--headless=new", "--no-sandbox", "--disable-gpu",
            f"--remote-debugging-port={dport}", f"--user-data-dir={profile}",
            "--window-size=1400,1200", "--no-first-run", "--no-default-browser-check",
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
            return 1

        ws = WS(target["webSocketDebuggerUrl"])
        sid = ws.call("Target.attachToTarget", {"targetId": target["id"], "flatten": True})["sessionId"]
        page = Page(ws, sid)
        ws.call("Page.enable", session=sid)
        ws.call("Runtime.enable", session=sid)

        # ① 正常网络下先让站点装一次 worker。
        page.navigate(base)
        if not page.wait(READY + " > 0", "首屏"):
            return 1
        if not page.wait("!!navigator.serviceWorker.controller", "worker 接管页面"):
            return 1
        ck("worker 从站点根接管",
           str(page.evaluate("navigator.serviceWorker.controller.scriptURL")).endswith("/sw.js"),
           page.evaluate("navigator.serviceWorker.controller.scriptURL"))

        # ② 缓存名 = 前缀 + 12 位构建号；壳、样式子表、数据都在里面。
        names = page.evaluate("caches.keys()")
        ck("缓存名带构建号",
           any(n.startswith("assay-shell-") and len(n) == len("assay-shell-") + 12 for n in names), names)
        shell = next((n for n in names if n.startswith("assay-shell-")), "")
        keys = page.evaluate(
            "caches.open(%r).then(c => c.keys()).then(rs => rs.map(r => new URL(r.url).pathname))" % shell
        )
        ck("壳与样式已预缓存",
           any(k.endswith("/index.html") for k in keys) and any(k.endswith("/style/main.css") for k in keys),
           f"{len(keys)} 条缓存")
        # CSS 已在构建时拼接为单份 main.css，不再有 @import 子文件。
        ck("样式只有拼接后的 main.css（无子文件残留）",
           not any("/style/" in k and not k.endswith("/style/main.css") and k.endswith(".css") for k in keys))
        ck("数据已预缓存", any(k.endswith("/data.json") for k in keys))

        href = page.evaluate("document.querySelector('.board .rowlink')?.getAttribute('href') || ''")

        # ③ A 段：服务器在，但一律 503。
        STATE["offline"] = True
        page.reload()
        if page.wait(READY + " > 0", "503 后重载"):
            ck("503：条目仍然渲染", page.evaluate(READY) == 25, page.evaluate(READY))
            note = page.evaluate(NOTE)
            ck("503：有离线状态条", "存档" in note and "不是新数据" in note, note or "(无)")
            ck("503：html 带存档标记", page.evaluate(OFFLINE_ATTR) == "1")
            ck("503：样式还在", page.evaluate("document.styleSheets.length") > 0)

        # ④ 断网时进详情：会场上要讲的那条，事先点开过就得能再打开。
        if href:
            page.evaluate(f"location.hash = {href!r}")
            if page.wait("!!document.querySelector('.detail-title')", "503 详情"):
                ck("503：详情仍能打开", True,
                   page.evaluate("document.querySelector('.detail-title').textContent.slice(0, 20)"))
            page.evaluate("location.hash = '#/'")
            time.sleep(0.4)

        # ⑤ 版本号策略：换一次构建号（= 换一次产物），旧缓存必须被清掉。
        # 只钉住「缓存名里有占位符」是不够的：真正要验的是失效动作有没有发生。
        STATE["offline"] = False
        old_tag = shell.rsplit("-", 1)[-1]
        new_tag = "feedface0000" if old_tag != "feedface0000" else "0badc0de0000"
        text = sw_file.read_text(encoding="utf-8")
        sw_file.write_text(
            text.replace(f"const BUILD = '{old_tag}';", f"const BUILD = '{new_tag}';"), encoding="utf-8"
        )
        page.reload()
        names = []
        for _ in range(100):
            names = page.evaluate("caches.keys()")
            # 新缓存出现在 install，旧缓存清掉在 activate；两步都要等到，
            # 只看到新缓存就断言等于抢跑。
            if any(n.endswith("-" + new_tag) for n in names) and not any(
                n.endswith("-" + old_tag) for n in names
            ):
                break
            time.sleep(0.2)
        ck("换了构建号后新缓存出现", any(n.endswith("-" + new_tag) for n in names), names)
        ck(f"旧缓存被删掉（{old_tag} 已不在）", not any(n.endswith("-" + old_tag) for n in names), names)
        ck("换版本后页面仍然正常", bool(page.wait(READY + " > 0", "换版本后重载")))

        # ⑥ B 段：关监听，后续连接直接被拒——真的没网。
        srv.shutdown()
        srv.server_close()
        time.sleep(0.5)
        page.reload()
        if page.wait(READY + " > 0", "断网后重载"):
            ck("断网：条目仍然渲染", page.evaluate(READY) == 25, page.evaluate(READY))
            note = page.evaluate(NOTE)
            ck("断网：有离线状态条", "存档" in note and "不是新数据" in note, note or "(无)")
            ck("断网：html 带存档标记", page.evaluate(OFFLINE_ATTR) == "1")
            ck("断网：样式还在", page.evaluate("document.styleSheets.length") > 0)
    except Exception as exc:  # noqa: BLE001 - 任何异常都落成一条 FAIL，不留半截绿
        ck("运行没抛异常", False, f"{type(exc).__name__}: {exc}")
    finally:
        if ws:
            ws.close()
        # 演练里改过站点上的 sw.js（换构建号），跑完还原，dist 不留手改痕迹。
        if original_sw and sw_file.exists():
            sw_file.write_bytes(original_sw)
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

# 负向自测：把 sw.js 拿掉，必须判红——否则这道门禁只是一张合格证。
SITE="$DIST"
if [[ "$MODE" == selftest ]]; then
  SITE="$TMP/site"
  cp -R "$DIST" "$SITE"
  rm -f "$SITE/sw.js"
  echo "断网壳 · 负向自测（站点里没有 sw.js）"
fi

echo "断网壳实测"
python3 "$TMP/drive.py" "$CHROME" "$SITE" "$TMP/profile"
rc=$?

if [[ "$MODE" == selftest ]]; then
  if [[ "$rc" -eq 1 ]]; then
    echo
    echo "✅ 负向自测：没有 sw.js 的站点被判红。"
    exit 0
  fi
  echo "❌ 负向自测失败：没有 sw.js 竟然也过了。" >&2
  exit 1
fi

if [[ "$rc" -ne 0 ]]; then
  echo
  echo "❌ 断网没能打开页面，或者状态没标出来。" >&2
  exit 1
fi

echo
echo "✅ 断网（503 与连接被拒）都能打开，且明确标着「离线 · 存档，不是新数据」；换构建号后旧缓存被清掉。"
