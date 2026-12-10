#!/usr/bin/env python3
"""实时取数代理的对账门禁：`proxy/src/index.js` ↔ 两个 Rust 适配器。

为什么需要它：代理与存证是**同一种请求的两个出口**。`crates/core/src/api.rs` 与
`crates/core/src/hzdata_source.rs` 里写死了 `BASE` / 端点路径 / `Referer` /
`User-Agent`，存证时真正发出去的就是这些；代理必须逐字一致，否则浏览器拿到的字节
和证据包里的字节**不是同一类东西**，「实时 vs 已存证」的双轨对比无从谈起。

而且这种漂移不会报错：代理照样 200，页面照样出图，只是结论悄悄不可比。
项目里同一类事故已经有过四处（D30 阈值两处实现、D57 哈希字节序三份副本、
D58 safe_id 两份、D60 日期算法两份），所以这里同样交给机器守。

它核四件事：

1. **常量逐字一致**：两个 `origin` / `base` / `referer` / `User-Agent`。
2. **路径白名单双向**：Rust 侧每个真实端点都必须能被 JS 白名单匹配（漏了 =
   实时模式取不到）；白名单外的路径必须被拒（宽了 = 开放转发，SSRF）。
3. **字节透传纪律**（禁项扫描，跳过注释）：代理不许读响应体、不许解码路径、
   不许缓存。`JSON.parse` / `.json()` / `.text()` / `decodeURIComponent` 任一出现
   就是「代理碰过字节」的机器可见证据——不变量 3 说哈希只算原始字节。
4. **CORS 配置**：`wrangler.toml` 的 `ALLOWED_ORIGINS` 与 JS 的 `DEFAULT_ORIGINS`
   是同一份，别处再抄一遍。

用法：
  python3 scripts/check-proxy-parity.py            # 检查，有不一致就退出码 1
  python3 scripts/check-proxy-parity.py --selftest # 造坏样本，断言抓得住

退出码：0 通过；1 有不一致；2 环境问题。
"""

from __future__ import annotations

import pathlib
import re
import shutil
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
PROXY = ROOT / "proxy" / "src" / "index.js"
WRANGLER = ROOT / "proxy" / "wrangler.toml"
API_RS = ROOT / "crates" / "core" / "src" / "api.rs"
HZ_RS = ROOT / "crates" / "core" / "src" / "hzdata_source.rs"

# 允许的页面来源必须两处一致。
DEFAULT_ORIGINS_KEY = "DEFAULT_ORIGINS"

# Rust 侧真实调用的端点（`{}` 表示 id 段）。必须全部被 JS 白名单接受。
RUST_ENDPOINTS = {
    "zj": [
        "/dataCatalog/dataQueryPage",
        "/dataCatalog/catalogDetail/{}",
        "/dataCatalog/catalogDataPreview/{}",
    ],
    "hz": [
        "/api/tables",
        "/api/tables/{}",
    ],
}

# 白名单必须拒掉的路径（防开放转发）。第一组是真实存在的邻近端点，
# 第二组是路径穿越与越权尝试。
MUST_REJECT = {
    "zj": [
        "/dataCatalog/categoryQueryPage",  # 平台另一个接口（total 差一条，见记忆）
        "/dataCatalog/dataQueryPageX",
        "/dopServer/dataCatalog/dataQueryPage",  # base 重复拼接
        "/dataCatalog/catalogDetail/a/b",  # 多一段
        "/admin",
        "/",
    ],
    "hz": [
        "/api/tablesx",
        "/api/tables/a/b",
        "/api/admin",
        "/",
    ],
}

# 字节透传纪律：出现即说明代理碰过字节或破坏了 `api::enc` 的编码。
FORBIDDEN = [
    (r"\bJSON\.parse\b", "读响应体（JSON.parse）——代理碰过字节"),
    (r"\bJSON\.stringify\b", "重序列化（JSON.stringify）——代理改过字节"),
    (r"\.json\s*\(\s*\)", "读响应体（.json()）——代理碰过字节"),
    (r"\.text\s*\(\s*\)", "读响应体（.text()）——代理碰过字节"),
    (r"\.arrayBuffer\s*\(\s*\)", "读响应体（.arrayBuffer()）——代理碰过字节"),
    (r"\bdecodeURIComponent\b", "解码路径——会破坏 api::enc 的 %2B/%2F/%3D"),
    (r"\bdecodeURI\b", "解码路径——会破坏 api::enc 的 %2B/%2F/%3D"),
    (r"\bcaches\.", "用了 Workers 缓存——实时语义要求每次都取最新"),
    (
        r"\.test\(\s*upstreamPath\s*\)",
        "白名单拿拼了 base 的 upstreamPath 去测——正则按不含 base 的端点字面量写，"
        "带 base 的源（浙江）会永远 404（2026-12-09 本地实测抓到的真 bug，当时本门禁全绿）",
    ),
]

# 必须出现的两处（实时语义与字节一致性的机器可见证据）。
REQUIRED = [
    (
        r"identity",
        "缺 Accept-Encoding: identity——上游可能返回压缩字节，与存证的未压缩字节对不上",
    ),
    (r"no-store", "缺 Cache-Control: no-store——实时语义要求不缓存"),
]


def strip_js_comments(text: str) -> str:
    """去掉 `//` 行注释与 `/* */` 块注释。禁项扫描不能被注释里的「不解析 JSON」误伤。"""
    out = []
    i, n = 0, len(text)
    while i < n:
        if text.startswith("//", i):
            j = text.find("\n", i)
            i = n if j < 0 else j
        elif text.startswith("/*", i):
            j = text.find("*/", i + 2)
            i = n if j < 0 else j + 2
        elif text[i] in "\"'`":
            q = text[i]
            j = i + 1
            while j < n and text[j] != q:
                j += 2 if text[j] == "\\" else 1
            out.append(text[i : j + 1])
            i = j + 1
        else:
            out.append(text[i])
            i += 1
    return "".join(out)


def js_block(text: str, name: str) -> str:
    """取 `const ZJ = { ... };` 这一个对象字面量的文本。"""
    m = re.search(rf"\bconst\s+{name}\s*=\s*\{{(.*?)\n\}};", text, re.S)
    return m.group(1) if m else ""


def js_field(block: str, key: str) -> str | None:
    m = re.search(rf'\b{key}:\s*"([^"]*)"', block)
    return m.group(1) if m else None


def js_paths(block: str) -> list[str]:
    """取 `paths: [ ... ]` 里的正则源码串。

    正则字面量内部的 `/` 一定被写成 `\\/`，所以按「反斜杠转义的任意字符或非斜杠」
    逐个吃掉；直接用 `[^/]` 会把 `[^\\/]` 从中间切断。
    """
    m = re.search(r"\bpaths:\s*\[(.*?)\]\s*,", block, re.S)
    if not m:
        return []
    return [lit[1:-1] for lit in re.findall(r"/(?:\\.|[^/\\\n])+/", m.group(1))]


def js_list(text: str, name: str) -> list[str]:
    m = re.search(rf"\bconst\s+{name}\s*=\s*\[(.*?)\];", text, re.S)
    if not m:
        return []
    return re.findall(r'"([^"]*)"', m.group(1))


def rust_const(text: str, name: str) -> str | None:
    m = re.search(rf'\bconst\s+{name}\s*:\s*&str\s*=\s*"([^"]*)"', text)
    return m.group(1) if m else None


def rust_ua(text: str) -> str | None:
    m = re.search(r'\.user_agent\("([^"]*)"\)', text)
    return m.group(1) if m else None


def rust_referer(text: str) -> str | None:
    m = re.search(r'\.set\("Referer",\s*"([^"]*)"\)', text)
    return m.group(1) if m else None


def check(root: pathlib.Path) -> list[str]:
    errs: list[str] = []

    proxy_p = root / "proxy" / "src" / "index.js"
    wrangler_p = root / "proxy" / "wrangler.toml"
    api_p = root / "crates" / "core" / "src" / "api.rs"
    hz_p = root / "crates" / "core" / "src" / "hzdata_source.rs"

    for p in (proxy_p, wrangler_p, api_p, hz_p):
        if not p.is_file():
            errs.append(f"缺文件 {p.relative_to(root)}")
    if errs:
        return errs

    js = proxy_p.read_text(encoding="utf-8")
    code = strip_js_comments(js)
    api = api_p.read_text(encoding="utf-8")
    hz = hz_p.read_text(encoding="utf-8")

    zj, hzblk = js_block(code, "ZJ"), js_block(code, "HZ")

    # ── 1. 常量逐字一致 ────────────────────────────────────────────────
    api_base = rust_const(api, "BASE")
    hz_base = rust_const(hz, "BASE")
    zj_origin, zj_base = js_field(zj, "origin"), js_field(zj, "base")
    hz_origin, hz_base2 = js_field(hzblk, "origin"), js_field(hzblk, "base")

    if None in (api_base, zj_origin, zj_base):
        errs.append("取不到 ZJ 的 origin/base 或 api.rs 的 BASE")
    elif f"{zj_origin}{zj_base}" != api_base:
        errs.append(f"ZJ 根地址漂移：JS {zj_origin}{zj_base} ≠ api.rs BASE {api_base}")

    if None in (hz_base, hz_origin, hz_base2):
        errs.append("取不到 HZ 的 origin/base 或 hzdata_source.rs 的 BASE")
    elif f"{hz_origin}{hz_base2}" != hz_base:
        errs.append(
            f"HZ 根地址漂移：JS {hz_origin}{hz_base2} ≠ hzdata_source.rs BASE {hz_base}"
        )

    api_ref = rust_referer(api)
    zj_ref = js_field(zj, "referer")
    if api_ref and zj_ref != api_ref:
        errs.append(f"Referer 漂移：JS {zj_ref!r} ≠ api.rs {api_ref!r}")

    # 浏览器发不出 Referer / User-Agent，所以这两个必须由代理代设，且两边一致。
    ua_m = re.search(r'\bconst\s+UPSTREAM_UA\s*=\s*"([^"]*)"', code)
    js_ua = ua_m.group(1) if ua_m else None
    for label, src, got in (
        ("api.rs", api, rust_ua(api)),
        ("hzdata_source.rs", hz, rust_ua(hz)),
    ):
        if got and js_ua != got:
            errs.append(f"User-Agent 漂移：JS {js_ua!r} ≠ {label} {got!r}")

    # ── 2. 路径白名单双向 ──────────────────────────────────────────────
    for key, block in (("zj", zj), ("hz", hzblk)):
        pats = js_paths(block)
        if not pats:
            errs.append(f"{key} 没解析出 paths 白名单")
            continue
        try:
            res = [re.compile(p) for p in pats]
        except re.error as e:
            errs.append(f"{key} 的 paths 里有非法正则：{e}")
            continue
        for ep in RUST_ENDPOINTS[key]:
            sample = ep.replace("{}", "05azA69gM5LYZEhkgZlOYA%3D%3D")
            if not any(r.match(sample) for r in res):
                errs.append(f"{key} 白名单漏了 Rust 真实端点 {ep}（实时模式取不到）")
        for bad in MUST_REJECT[key]:
            if any(r.match(bad) for r in res):
                errs.append(f"{key} 白名单放过了不该放的路径 {bad}（开放转发风险）")

    # ── 3. 字节透传纪律 ────────────────────────────────────────────────
    for pat, why in FORBIDDEN:
        for m in re.finditer(pat, code):
            line = code[: m.start()].count("\n") + 1
            errs.append(f"proxy/src/index.js:{line} {why}")
    for pat, why in REQUIRED:
        if not re.search(pat, code):
            errs.append(why)

    # ── 4. CORS 配置 ───────────────────────────────────────────────────
    js_origins = js_list(code, DEFAULT_ORIGINS_KEY)
    wm = re.search(
        r'^\s*ALLOWED_ORIGINS\s*=\s*"([^"]*)"',
        wrangler_p.read_text(encoding="utf-8"),
        re.M,
    )
    toml_origins = (
        [s.strip() for s in wm.group(1).split(",") if s.strip()] if wm else []
    )
    if not js_origins:
        errs.append(f"proxy/src/index.js 里取不到 {DEFAULT_ORIGINS_KEY}")
    if not toml_origins:
        errs.append("wrangler.toml 里取不到 ALLOWED_ORIGINS")
    if js_origins and toml_origins and js_origins != toml_origins:
        errs.append(
            f"允许来源两处不一致：JS {js_origins} ≠ wrangler.toml {toml_origins}"
            "（改一处就够，另一处会静默失效）"
        )

    # ── 5. JS 语法 ──────────────────────────────────────────────────
    # 正则字面量里的 `/` 未转义（`[^/]`）会当场终止字面量，整份文件语法错。
    # 本脚本把它当正则编译时会报「非法正则」，但那只盖得住正则这一类；
    # `node --check` 盖全部。没装 node 就跳过并说清楚——跳过不等于守住了。
    node = shutil.which("node")
    if node is None:
        print("  （没装 node：JS 语法检查跳过，这一项本轮没人守）", file=sys.stderr)
    else:
        r = subprocess.run(
            [node, "--check", str(proxy_p)],
            capture_output=True,
            text=True,
        )
        if r.returncode != 0:
            errs.append(
                f"proxy/src/index.js 语法错：{(r.stderr or r.stdout).strip()[:300]}"
            )

    return errs


def selftest() -> int:
    """门禁自己也要能被判死：造坏样本必须抓得住，干净样本必须放过。"""
    fails: list[str] = []
    api_src = API_RS.read_text(encoding="utf-8")
    hz_src = HZ_RS.read_text(encoding="utf-8")
    good_js = PROXY.read_text(encoding="utf-8")
    good_toml = WRANGLER.read_text(encoding="utf-8")

    def build(td: str, js: str, toml: str) -> pathlib.Path:
        root = pathlib.Path(td)
        (root / "proxy" / "src").mkdir(parents=True)
        (root / "crates" / "core" / "src").mkdir(parents=True)
        (root / "proxy" / "src" / "index.js").write_text(js, encoding="utf-8")
        (root / "proxy" / "wrangler.toml").write_text(toml, encoding="utf-8")
        (root / "crates" / "core" / "src" / "api.rs").write_text(
            api_src, encoding="utf-8"
        )
        (root / "crates" / "core" / "src" / "hzdata_source.rs").write_text(
            hz_src, encoding="utf-8"
        )
        return root

    def expect(td: str, js: str, toml: str, want: str) -> None:
        got = check(build(td, js, toml))
        if not any(want in e for e in got):
            fails.append(f"没抓到「{want}」，实际：{got[:3]}")

    # 0. 干净样本必须放过
    with tempfile.TemporaryDirectory() as td:
        got = check(build(td, good_js, good_toml))
        if got:
            fails.append(f"干净样本被误判：{got[:3]}")

    # 1. Referer 漂移
    with tempfile.TemporaryDirectory() as td:
        expect(
            td,
            good_js.replace(
                'referer: "https://data.zjzwfw.gov.cn/dopServer/"',
                'referer: "https://example.test/"',
            ),
            good_toml,
            "Referer 漂移",
        )
    # 2. User-Agent 漂移
    with tempfile.TemporaryDirectory() as td:
        expect(
            td,
            good_js.replace(
                'const UPSTREAM_UA = "Mozilla/5.0 assay/0.2"',
                'const UPSTREAM_UA = "Cloudflare-Workers"',
            ),
            good_toml,
            "User-Agent 漂移",
        )
    # 3. 根地址漂移
    with tempfile.TemporaryDirectory() as td:
        expect(
            td,
            good_js.replace('base: "/dopServer"', 'base: "/dopServerV2"'),
            good_toml,
            "根地址漂移",
        )
    # 4. 白名单漏端点
    with tempfile.TemporaryDirectory() as td:
        expect(
            td,
            good_js.replace(r"/^\/dataCatalog\/catalogDetail\/[^\/]+$/,", ""),
            good_toml,
            "漏了 Rust 真实端点",
        )
    # 5. 白名单放行不该放的（hz 的 paths 是单行写的，不能带行首缩进做锚）
    with tempfile.TemporaryDirectory() as td:
        expect(
            td,
            good_js.replace(r"/^\/api\/tables\/[^\/]+$/", r"/^\/api\/.*$/"),
            good_toml,
            "放过了不该放的路径",
        )
    # 6. 代理读响应体
    with tempfile.TemporaryDirectory() as td:
        expect(
            td,
            good_js.replace("upstream.body", "await upstream.json()"),
            good_toml,
            "读响应体",
        )
    # 7. 代理解码路径
    with tempfile.TemporaryDirectory() as td:
        expect(
            td,
            good_js.replace(
                "const url = new URL(request.url);",
                "const url = new URL(decodeURIComponent(request.url));",
            ),
            good_toml,
            "解码路径",
        )
    # 8. 缓存
    with tempfile.TemporaryDirectory() as td:
        expect(
            td,
            good_js.replace(
                'out.set("Cache-Control", "no-store, no-cache, must-revalidate");',
                "await caches.default.put(request, upstream);",
            ),
            good_toml,
            "缓存",
        )
    # 9. 缺 Accept-Encoding: identity
    with tempfile.TemporaryDirectory() as td:
        expect(
            td,
            good_js.replace('h.set("Accept-Encoding", "identity");', ""),
            good_toml,
            "identity",
        )
    # 10. CORS 两处不一致
    with tempfile.TemporaryDirectory() as td:
        expect(
            td,
            good_js,
            good_toml.replace("https://qiaopengjun5162.github.io", "https://evil.test"),
            "允许来源两处不一致",
        )
    # 11. 注释里的禁词不许误报（真实源码满是「不解析 JSON」这类注释）
    with tempfile.TemporaryDirectory() as td:
        got = check(
            build(
                td,
                good_js + "\n// JSON.parse 与 decodeURIComponent 只是注释\n",
                good_toml,
            )
        )
        if got:
            fails.append(f"注释里的禁词被误报：{got[:3]}")
    # 12. 正则字面量里的 `/` 未转义（本轮真踩过：`[^/]` 让整份文件语法错）。
    #     关键字用「非法正则」而不是「语法错」：前者不依赖 node，CI 里没装 node 也抓得到。
    with tempfile.TemporaryDirectory() as td:
        expect(
            td,
            good_js.replace(r"[^\/]+$/", r"[^/]+$/", 1),
            good_toml,
            "非法正则",
        )

    # 13. 白名单拿拼了 base 的路径去测。2026-12-09 的真 bug：浙江三个端点永远 404，
    #     而本门禁当时全绿——它对账的是正则字面量与端点列表，验不到「拼上 base 之后
    #     还能不能匹配」。只禁 `.test(upstreamPath)` 这一种写法：写得更绕（先赋给
    #     别的变量再测）这条抓不到，那种只能靠 `just proxy-check` 的运行时实测。
    with tempfile.TemporaryDirectory() as td:
        expect(
            td,
            good_js.replace("re.test(rest)", "re.test(upstreamPath)"),
            good_toml,
            "拼了 base",
        )

    if fails:
        print("check-proxy-parity 自测失败：", file=sys.stderr)
        for f in fails:
            print(f"  ✗ {f}", file=sys.stderr)
        return 1
    print("check-proxy-parity 自测通过：14 组样本（1 干净 + 12 破坏 + 1 注释不误报）")
    return 0


def main(argv: list[str]) -> int:
    if "--selftest" in argv:
        return selftest()
    if not PROXY.is_file():
        print(f"找不到 {PROXY.relative_to(ROOT)}", file=sys.stderr)
        return 2

    errs = check(ROOT)
    if not errs:
        print(
            "代理对账 OK：两个源的根地址 / Referer / User-Agent 逐字一致，"
            "白名单覆盖 5 个真实端点且拒掉 10 个越权路径，字节透传纪律无违例"
        )
        return 0
    print("代理与 Rust 适配器不一致：", file=sys.stderr)
    for e in errs:
        print(f"  ✗ {e}", file=sys.stderr)
    return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
