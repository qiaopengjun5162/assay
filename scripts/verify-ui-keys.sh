#!/usr/bin/env bash
# 纯键盘全流程门禁（W090）：全程不碰鼠标，只用 Tab / Shift+Tab / Enter / Esc
# 从页首走到一条详情再退回目录，每一步断言 `document.activeElement`。
#
# 为什么需要它：`verify-ui.sh` 里的每一条都是 `el.click()`——那是**指针**事件，不经过
# 键盘。命令面板与快捷键上线之后（W064 / W067），键盘成了主路径之一，却没有任何门禁
# 走过它：Tab 序断在哪儿、Enter 进不进得去、进了详情还出不出得来，全凭临场发现。
#
# 光断言「页面渲染出来了」不够，这条门禁钉的是四件**只有真按下去才会发生**的事：
#
#   1. **Tab 到得了**：从页首一路 Tab 必须走到搜索框，再走到第一条结果。焦点在某处
#      打转（同一个元素反复回到手里）就是键盘陷阱，当场判红并列出环形路径。
#   2. **Enter 进得去**：焦点在结果链接上按 Enter 必须进详情，且**焦点要落在结论段**。
#      落点为空时人还在 `<body>` 上，屏幕阅读器也不播报「页面换了」。
#   3. **退得出来**：详情页 Shift+Tab 一步就到面包屑的「数据集目录」，Enter 回目录。
#   4. **Esc 知道自己在哪儿**：在搜索框里 Esc 退出去（焦点离开输入框）；在详情页
#      Esc 不把人弹走。
#
# 键位从登记表读（`crates/web/src/ui/shortcuts.rs` 的 `entries`，写法由
# `platform/keys.rs` 的 `Key::parse` 认），**不在这里抄第二份**——抄一份的下场是
# 表里加了键、门禁不知道，或者门禁按的键早被改名，两边都还绿着。
#
# 用法：
#   just web && just verify-ui-keys           # 本地 dist 全流程
#   just verify-ui-keys -- --selftest         # 负向自测：抹掉 tabindex 后必须判红
# 退出码：0 = 全流程走通；1 = 有断言失败（含键盘陷阱）；2 = 环境问题（没构建 / 没 Chrome / 表读不出来）。
#
# 不进 `just check`：要浏览器 + 构建好的 dist，和 `verify-ui` / `a11y` / `ui-shots` 同类；
# CI 由 wasm job 在构建之后单独跑一步。
set -uo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DIST="$ROOT/crates/web/dist"
MODE=walk

for arg in "$@"; do
  case "$arg" in
    --) ;;  # `just verify-ui-keys -- --selftest` 里的分隔符
    --selftest) MODE=selftest ;;
    *) echo "未识别的参数：$arg（可用 --selftest）" >&2; exit 2 ;;
  esac
done

[[ -f "$DIST/index.html" ]] || { echo "先在 $DIST 构建前端：just web" >&2; exit 2; }

# 找浏览器：与 verify-ui.sh / a11y.sh / verify-offline.sh 同一套顺序，规则不分叉。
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
trap 'rm -rf "$TMP" 2>/dev/null || true' EXIT

cat >"$TMP/drive.py" <<'PY'
#!/usr/bin/env python3
"""纯键盘走查驱动：起静态服务 → CDP 发真实按键 → 每一步断言 activeElement。

按的是真键（`Input.dispatchKeyEvent`），不是合成 `KeyboardEvent`：合成事件能证明我们
自己的 keydown 处理函数跑到了，证明不了浏览器的 Tab 序——而 Tab 序断了正是要抓的东西。

用法：python3 drive.py <chrome> <dist> <profile> <repo> <walk|selftest>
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

BAD = []

# 每一步之后拿来比对的描述。只取能认出元素的稳定部分（标签 / 类名 / 文本），
# 不带坐标：布局抖动不该让「同一个元素」看起来像另一个。
DESC = """(() => {
  const a = document.activeElement;
  if (!a) return 'null';
  const cls = (typeof a.className === 'string' ? a.className : '');
  const text = (a.textContent || '').replace(/\\s+/g, ' ').trim().slice(0, 24);
  return a.tagName + '.' + cls + (a.id ? '#' + a.id : '') + ' | ' + text;
})()"""


def ck(name, ok, detail=""):
    print(("  OK   " if ok else "  FAIL ") + name + ((" | " + str(detail)) if detail else ""), flush=True)
    if not ok:
        BAD.append(name)


def die(msg):
    print(f"❌ {msg}", file=sys.stderr)
    sys.exit(2)


# ── 键位：从登记表读 ─────────────────────────────────────────────────────
#
# 两张表各管一半，都只有一份：`shortcuts.rs` 的 entries 是「哪个键干什么」，
# `platform/keys.rs` 的 `Key::parse` 是「写法怎么落到物理键」。门禁只负责把写法翻成
# CDP 参数——翻不出来就是有人加了本门禁还不认识的键，直接环境错（2），不静默跳过。
KEY_TOKENS = {
    "?": ("?", "Slash", 191),
    "/": ("/", "Slash", 191),
    "Slash": ("/", "Slash", 191),
    "g": ("g", "KeyG", 71),
    "G": ("G", "KeyG", 71),
    "esc": ("Escape", "Escape", 27),
    "Escape": ("Escape", "Escape", 27),
}

# 主修饰键按平台取：mac 上按 ⌘，别的平台按 Ctrl（`Chord::from_event` 两支都认）。
PRIMARY = 4 if sys.platform == "darwin" else 2


def parse_table(repo):
    """从 `ui::shortcuts::registry()` 读登记表。返回 [(写法, 命令, 修饰键)]。"""
    src = open(os.path.join(repo, "crates/web/src/ui/shortcuts.rs"), encoding="utf-8").read()
    rows = re.findall(
        r'\(\s*"([^"]+)"\s*,\s*Command::(\w+)\s*,\s*Scope::(\w+)\s*\)', src
    )
    if not rows:
        die("在 shortcuts.rs 里读不到登记表（entries 的写法变了？）")
    parsed = []
    for spec, command, scope in rows:
        parts = [p.strip() for p in spec.split("+")]
        mods = 0
        for part in parts[:-1]:
            low = part.lower()
            if low in ("mod", "cmd", "ctrl", "meta", "command"):
                mods |= PRIMARY
            elif low == "shift":
                mods |= 8
            elif low in ("alt", "opt", "option"):
                mods |= 1
            else:
                die(f"登记表里的修饰键 `{part}` 门禁还不认识")
        token = parts[-1]
        if token not in KEY_TOKENS:
            die(f"登记表里的键 `{token}` 不在 keys.rs 的 Key::parse 里，门禁按不出来")
        key, code, vk = KEY_TOKENS[token]
        if token == "?" and not mods & 8:
            # 「?」不按 Shift 是打不出来的；这里不替它兜住，让门禁与真实键盘对齐。
            mods |= 8
        parsed.append((spec, command, mods, key, code, vk))
    return parsed


# ── 最小 WebSocket 客户端：CDP 只用文本帧，不引第三方库 ───────────────────
class WS:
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

    def ev(self, expr):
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

    def press(self, key, code, vk, mods=0, settle=0.1):
        """发一次真按键。

        **Tab 只能发 rawKeyDown**：再补一个 keyDown 会让默认行为跑两遍，一次 Tab 跳两格。
        两格一步在列表里看不出异常，最后的表现却是「Tab 永远踩不到那条链接」——
        焦点按奇数/偶数位跨过去，绕过目标继续走。Enter 反过来只认 keyDown
        （点链接是 keydown 的默认动作，rawKeyDown 不触发）。
        """
        kinds = ("rawKeyDown", "keyUp") if key == "Tab" else ("rawKeyDown", "keyDown", "keyUp")
        for kind in kinds:
            self.ws.call(
                "Input.dispatchKeyEvent",
                {
                    "type": kind,
                    "key": key,
                    "code": code,
                    "windowsVirtualKeyCode": vk,
                    "modifiers": mods,
                },
                session=self.s,
            )
        time.sleep(settle)

    def tab(self, back=False):
        self.press("Tab", "Tab", 9, 8 if back else 0, settle=0.06)

    def until(self, expr, label, tries=160):
        for _ in range(tries):
            try:
                if self.ev(expr):
                    return True
            except RuntimeError:
                pass  # 导航中执行上下文会短暂消失，不算错
            time.sleep(0.05)
        ck(label, False, "等不到，页面没渲染出来")
        return False


ROWS = "document.querySelectorAll('.board .row').length"


# 元素身份。**按节点标号，不按描述**：分面里几十个复选框的类名与文本本来就一样，
# 拿描述比对的话，第二个复选框出现就被判成「回到刚才那个」了。
IDENT = """(() => {
  const a = document.activeElement;
  if (!a) return 'null';
  if (!a.__key) { window.__keys = (window.__keys || 0) + 1; a.__key = 'e' + window.__keys; }
  return a.__key;
})()"""


def hops(page, hits_expr, label, cap, back=False):
    """一步一步按 Tab/Shift+Tab 直到 `hits_expr` 为真。

    判定顺序是「先看有没有打转，再看有没有超次数」：环形路径是陷阱的直接证据，
    比「走了 61 步」说明力强得多，所以环一出现就停。判「同一个元素」用节点身份，
    描述只用来给人看。
    """
    seen = {}
    for i in range(1, cap + 1):
        page.tab(back=back)
        if page.ev(hits_expr):
            return i
        ident = page.ev(IDENT)
        if ident in seen:
            ck(
                f"{label}：焦点没走到目标，在环里打转",
                False,
                f"第 {seen[ident]} 步与第 {i} 步是同一个元素：{page.ev(DESC)}",
            )
            return None
        seen[ident] = i
    ck(label, False, f"{cap} 步还没走到目标，最后停在 {page.ev(DESC)}")
    return None


def main():
    chrome, dist, profile, repo, mode = sys.argv[1:6]
    table = parse_table(repo)

    class Handler(http.server.SimpleHTTPRequestHandler):
        def log_message(self, *a):
            pass

    # 真站点会给 wasm 这个类型；不给的话 instantiateStreaming 退回 arrayBuffer，
    # 页面照样开，但验的就不是线上那条路。
    http.server.SimpleHTTPRequestHandler.extensions_map[".wasm"] = "application/wasm"
    srv = socketserver.ThreadingTCPServer(
        ("127.0.0.1", 0), functools.partial(Handler, directory=dist)
    )
    srv.daemon_threads = True
    threading.Thread(target=srv.serve_forever, daemon=True).start()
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
            die("DevTools 端点一直没起来")

        ws = WS(target["webSocketDebuggerUrl"])
        sid = ws.call("Target.attachToTarget", {"targetId": target["id"], "flatten": True})["sessionId"]
        page = Page(ws, sid)
        ws.call("Page.enable", session=sid)
        ws.call("Runtime.enable", session=sid)

        if mode == "selftest":
            # 负向自测：抹掉页面里所有 `tabindex`。
            # 详情七段的 `tabindex="-1"` 是「落点可以接焦点」的唯一前提，去掉之后
            # `focus()` 静默失败、焦点留在 `<body>`——症状正是本门禁第 ② 件事要抓的，
            # 而页面看上去一点没变。MutationObserver 一起挂，后来的重渲染也得挨刀。
            ws.call(
                "Page.addScriptToEvaluateOnNewDocument",
                {
                    "source": """
                    (() => {
                      // `strip` 要连**根自己**一起看：新节点是带着 tabindex 造出来再插进
                      // 文档的（Leptos 先建好再挂），插进来那一刻它不是任何选择器的后代，
                      // `querySelectorAll` 查不到它自己——只查后代会漏掉整棵新子树。
                      const strip = (root) => {
                        if (root.nodeType === 1 && root.hasAttribute('tabindex')) {
                          root.removeAttribute('tabindex');
                        }
                        for (const el of root.querySelectorAll('[tabindex]')) {
                          el.removeAttribute('tabindex');
                        }
                      };
                      const start = () => {
                        document.documentElement.dataset.keysStrip = '1';
                        strip(document);
                        new MutationObserver((ms) => {
                          for (const m of ms) {
                            if (m.type === 'attributes' && m.target.hasAttribute('tabindex')) {
                              m.target.removeAttribute('tabindex');
                            } else if (m.addedNodes) {
                              for (const n of m.addedNodes) {
                                if (n.nodeType === 1) strip(n);
                              }
                            }
                          }
                        }).observe(document.documentElement, {
                          attributes: true, attributeFilter: ['tabindex'], childList: true, subtree: true,
                        });
                      };
                      document.readyState === 'loading'
                        ? document.addEventListener('DOMContentLoaded', start)
                        : start();
                    })();
                    """
                },
                session=sid,
            )

        page.navigate(base + "#/")
        if not page.until(f"{ROWS} === 25", "目录首屏 25 行"):
            return finish()
        if mode == "selftest":
            # 自测的判据只有「抹掉了 tabindex 之后会红」成立，注入没跑起来时页面会
            # 一切照旧地全绿——那是**假绿**，必须单独钉住。
            ck(
                "自测脚本已注入（tabindex 已被抹掉）",
                page.ev("document.documentElement.dataset.keysStrip === '1'")
                and page.ev("document.querySelectorAll('[tabindex]').length") < 3,
                "marker=" + str(page.ev("document.documentElement.dataset.keysStrip"))
                + " 剩余=" + str(page.ev("document.querySelectorAll('[tabindex]').length")),
            )

        # ① 登记表里的每一条都要真的有用。按的是表里的写法，断言的是表里那句说明的
        #    后果——「登记了但没人实现」和「实现了但没登记」于是都红。
        for spec, command, mods, key, code, vk in table:
            page.ev("document.activeElement.blur()")
            if command == "Search":
                page.press(key, code, vk, mods, settle=0.25)
                ck(
                    f"按 {spec}：焦点到搜索框",
                    page.ev("document.activeElement.matches('.search')"),
                    page.ev(DESC),
                )
            elif command == "Help":
                page.press(key, code, vk, mods, settle=0.45)
                opened = page.ev("!!document.querySelector('dialog.modal[open]')")
                inside = page.ev("!!document.querySelector('dialog.modal[open]')?.contains(document.activeElement)")
                ck(f"按 {spec}：说明面板打开且焦点在里面", opened and inside,
                   "open=" + str(opened) + " 焦点=" + str(page.ev(DESC)))
                page.press("Escape", "Escape", 27, settle=0.45)
                ck(
                    f"按 Esc：说明面板关掉，焦点回到触发按钮",
                    not page.ev("!!document.querySelector('dialog.modal[open]')")
                    and page.ev("document.activeElement.id === 'shortcut-help-open'"),
                    page.ev(DESC),
                )
            elif command in ("First", "Last"):
                want = "document.querySelector('.rowlink')" if command == "First" else \
                       "[...document.querySelectorAll('.rowlink')].pop()"
                # 带主修饰键的那几条要在**输入框里**按：它们登记为 Always，正是为了
                # 「人正在打字还想去目录头」这一刻。单键的那几条则在框外按。
                typing = bool(mods & PRIMARY)
                if typing:
                    page.ev("document.querySelector('.search').focus()")
                page.press(key, code, vk, mods, settle=0.3)
                ck(
                    f"按 {spec}：焦点到{'第一条' if command == 'First' else '最后一条'}结果链接"
                    + ("（在搜索框里按也算）" if typing else ""),
                    page.ev(f"document.activeElement === {want}"),
                    page.ev(DESC),
                )
            elif command == "Close":
                page.ev("document.querySelector('.search').focus()")
                page.press(key, code, vk, mods, settle=0.25)
                ck(
                    f"按 {spec}：退出搜索框",
                    not page.ev("document.activeElement.matches('.search')"),
                    page.ev(DESC),
                )

        # ② 从页首 Tab 到搜索框。
        #
        #    两件事分开判：跳过链接必须是 Tab 序的**第一格**（读屏与键盘用户靠它跳过
        #    整条导航），然后从这里往后必须一路走得到搜索框。
        #
        #    「第一格」按 DOM 序数，不按「在空文档上按一下 Tab」：`blur()` 之后浏览器
        #    还记着上一次的焦点起点（实测落回分面复选框），刷新也会恢复上次焦点
        #    （Chrome 的行为）——两者都量不到真正的那一格。
        TABBABLES = ("[...document.querySelectorAll('a[href],button,input,select,textarea,"
                     "[tabindex]')].filter(e => e.tabIndex >= 0 && !e.disabled)")
        ck(
            "跳过链接是 Tab 序的第一格",
            page.ev(f"{TABBABLES}[0]?.matches('.skip') === true"),
            page.ev(f"{TABBABLES}[0]?.className"),
        )
        page.ev("document.querySelector('.skip').focus()")
        page.tab()
        ck("从跳过链接往下走得出第一格", not page.ev("document.activeElement.matches('body')"),
           page.ev(DESC))
        n = hops(page, "document.activeElement.matches('.search')", "Tab 到搜索框", 120)
        ck("Tab 能到搜索框", n is not None, f"{n} 步" if n else "")

        # ③ 输入：打字时焦点不许被抢走。
        # 「统计局」在本批（2026-12-07，500 行）命中 13 行——和 verify-ui 里问题分面的
        # `9,8,13,0` 是同一份快照。数字换了要跟着换，不然下面「Enter 回目录」会等一个
        # 永远不出现的行数。
        HITS = 13
        ws.call("Input.insertText", {"text": "统计局"})
        time.sleep(0.5)
        rows = page.ev(ROWS) or 0
        # 命中数跟着批次变（同一批里也不同），只钉「筛窄了、但不是筛空」。
        ck("打字把结果筛窄了", 0 < (rows or 0) < 25, f"{rows} 行")
        ck("打字过程中焦点还在搜索框", page.ev("document.activeElement.matches('.search')"),
           page.ev(DESC))

        # ④ Esc 退出输入框，`/` 再进来——两条都是登记表里的路，来回一趟。
        page.press("Escape", "Escape", 27, settle=0.25)
        ck("Esc 把焦点从搜索框放出来", not page.ev("document.activeElement.matches('.search')"),
           page.ev(DESC))
        page.press("/", "Slash", 191, settle=0.25)
        ck("`/` 回到搜索框", page.ev("document.activeElement.matches('.search')"), page.ev(DESC))

        # ⑤ 从搜索框 Tab 到第一条结果。这一段最容易断：分面、排序、导出条都排在中间，
        #    抽屉（W066）收起时如果还在截 Tab，焦点就永远出不了筛选区。
        n = hops(page, "document.activeElement.matches('.rowlink')", "Tab 到结果链接", 60)
        ck("Tab 能到结果链接", n is not None, f"{n} 步" if n else "")

        # ⑥ Enter 进详情，焦点落在结论段。
        page.press("Enter", "Enter", 13, settle=0.2)
        if page.until("!!document.querySelector('.detail-title')", "Enter 进详情"):
            ck("Enter 进了详情页", page.ev("location.hash.startsWith('#/detail/')"), page.ev("location.hash"))
            ck(
                "详情落点是结论段（不是还赖在 body 上）",
                page.ev("document.activeElement.id === 'd-verdict'"),
                page.ev(DESC),
            )
            ck("落点带 tabindex=-1", page.ev("document.querySelector('#d-verdict')?.getAttribute('tabindex') === '-1'"),
               page.ev("document.querySelector('#d-verdict')?.getAttribute('tabindex')"))

            # ⑦ 详情页上 Esc 不把人弹走：Esc 只管「退出输入框」，此刻不在输入里。
            page.press("Escape", "Escape", 27, settle=0.3)
            ck("详情页按 Esc 不离开这一页", page.ev("!!document.querySelector('.detail-title')"),
               page.ev("location.hash"))

            # ⑧ Shift+Tab 一步到面包屑的「数据集目录」，Enter 回目录。
            page.tab(back=True)
            ck(
                "Shift+Tab 一步到面包屑的返回链接",
                page.ev("document.activeElement.matches('.crumb a') && document.activeElement.getAttribute('href') === '#/'"),
                page.ev(DESC),
            )
            page.press("Enter", "Enter", 13, settle=0.2)
            # 回来时地址栏不会是干净的 `#/`：筛选还生效着，列表会把 `?q=` 补回去。
            # 所以判的是「回到目录 + 那一条还在」，不是「hash 等于 #/」。
            if page.until(f"location.hash.startsWith('#/') && {ROWS} === {rows}", "Enter 回目录"):
                ck("回到目录且筛出来的行还在", page.ev(f"{ROWS} === {rows}"), f"{page.ev(ROWS)} 行")
                ck("详情页已经卸载", not page.ev("!!document.querySelector('.detail-title')"), "")
                # ⑨ 回来之后键盘仍然可用：`/` 还认，焦点跟着走。
                page.press("/", "Slash", 191, settle=0.25)
                ck("回到目录后 `/` 仍能把焦点放进搜索框",
                   page.ev("document.activeElement.matches('.search')"), page.ev(DESC))
    except Exception as exc:  # noqa: BLE001 — 驱动异常要变成一条 FAIL 而不是栈
        ck("驱动异常", False, str(exc))
    finally:
        if ws:
            ws.close()
        proc.terminate()
        try:
            proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            proc.kill()
    return finish()


def finish():
    print()
    if not BAD:
        print("RESULT=PASS")
        return 0
    print(f"RESULT=FAIL({len(BAD)})")
    return 1


if __name__ == "__main__":
    sys.exit(main())
PY

echo "── 纯键盘：目录 → 详情 → 返回 ─────────────┐"
set +e
python3 "$TMP/drive.py" "$CHROME" "$DIST" "$TMP/profile" "$ROOT" "$MODE" 2>&1 | tee "$TMP/log.txt"
STATUS="${PIPESTATUS[0]}"
set -e
[[ "$STATUS" -eq 2 ]] && exit 2

if [[ "$MODE" == "selftest" ]]; then
  # 判「红得对」而不是「红了」：抹掉 tabindex 之后必须红在**落点**那一条上。
  # 红在别处说明门禁坏的是另一处（或者页面在自测之前就崩了），那也过不了。
  if [[ "$STATUS" -eq 1 ]] && grep -q 'FAIL 详情落点是结论段' "$TMP/log.txt"; then
    echo
    echo "✅ 负向自测：抹掉 tabindex 之后焦点落不到结论段，判红——门禁不是橡皮图章。"
    exit 0
  fi
  echo
  echo "❌ 负向自测失败：抹掉 tabindex 之后没有红在「详情落点」上。" >&2
  exit 1
fi

if [[ "$STATUS" -ne 0 ]]; then
  echo
  echo "❌ 键盘路径有断点：看上面哪一条 FAIL。别只信 verify-ui 的鼠标点击。" >&2
  exit 1
fi

echo
echo "✅ 纯键盘走通：Tab 到搜索 → 输入 → Tab 到结果 → Enter 进详情 → Shift+Tab / Esc 回。"
