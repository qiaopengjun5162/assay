#!/usr/bin/env bash
# platform 边界门禁：`web_sys::` 与裸摸 `window` / `document` 只许出现在 `crates/web/src/platform/`。
#
# 为什么需要它：W005 已经把散在视图里的 `web_sys::` 搬进了 `platform/` 一个目录，但那是
# **手搬**，不是约束。半年后视图里会重新长出 `window().unwrap()`：每次都有当场理由
# （「就这一次取个尺寸」），而平台层带 native 降级、视图层不带——一旦绕过，页面在
# `cargo test` 里就渲染不出来，可是浏览器里看不出任何异常，没人会当场发现。
#
# 与 `scripts/check-web-layers.py` 的分工（两者都进 `just check`，不重叠）：
#
#   · check-web-layers.py —— **分层基线**。管三件事：业务层 `web_sys::` 的按文件计数与
#     空基线、charts/format 不许引 Leptos、ui 不许反向依赖 views。它是「越界了几处」的账，
#     口径是**计数**，为的是将来松口时能按文件放行。
#   · check-web-platform.sh（本脚本）—— **零容忍的入口唯一性**。web_sys 之外还管
#     **裸摸浏览器全局**：`window()` / `document.xxx()` / `navigator()` / `localStorage` 这类
#     不写 `web_sys::` 也照样越过平台层的写法（layers 的 token 是 `web_sys::`，抓不到它们，
#     因为那些调用往往前面只写一句 `use web_sys::...`）。命中时不只报文件，还给一句
#     「该搬去哪个 platform 模块」——报错要能直接照着做。
#
# 刻意不管：命名风格、CSS、注释里提到的模块名（注释与字符串里的 `web_sys` 不算）；
# `JsCast` / `dyn_into` 这类「事件类型转换」留在视图里（Leptos 事件签名本身就要求），
# 不当成越界——误报会训练人忽略门禁，比漏报更坏。同理放过 `set_timeout_with_handle`：
# 它是 Leptos 的再导出，native 下也活。
#
# 注释与字符串的剥离**复用** `scripts/check-web-layers.py::strip_noise`，不抄第二份：
# 两道门禁对同一个文件给出不同答案，比一道都不给更坏。
#
# 用法：
#   bash scripts/check-web-platform.sh              # 扫真实代码
#   bash scripts/check-web-platform.sh --selftest   # 负向自测：造越界样本，证明会红
#   bash scripts/check-web-platform.sh --root PATH  # 扫指定仓库（selftest 内部用）
#
# 退出码：0 边界成立；1 有越界（或自测有用例没按预期红/绿）；2 环境/参数问题。
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

export PATH="/opt/homebrew/bin:$PATH"
if ! command -v python3 >/dev/null 2>&1; then
  echo "缺少 python3（系统 /usr/bin/python3 是 3.9，脚本里的 `str | None` 会 TypeError）" >&2
  exit 2
fi
if [[ ! -f "$ROOT/scripts/check-web-layers.py" ]]; then
  echo "找不到 $ROOT/scripts/check-web-layers.py：剥离注释的实现从那里复用" >&2
  exit 2
fi

mode="--check"
root="$ROOT"
while (( $# )); do
  case "$1" in
    --selftest) mode="--selftest"; shift ;;
    --root) [[ $# -ge 2 ]] || { echo "--root 缺参数" >&2; exit 2; }; root="$2"; shift 2 ;;
    --root=*) root="${1#--root=}"; shift ;;
    -h|--help) sed -n '2,42p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "未知参数：$1" >&2; exit 2 ;;
  esac
done

exec python3 - "$ROOT" "$root" "$mode" <<'PY'
import importlib.util
import re
import sys
import tempfile
from pathlib import Path

scripts_dir = Path(sys.argv[1]) / "scripts"
root = Path(sys.argv[2]).resolve()
mode = sys.argv[3]

spec = importlib.util.spec_from_file_location("layers", scripts_dir / "check-web-layers.py")
layers = importlib.util.module_from_spec(spec)
spec.loader.exec_module(layers)          # 只为拿 strip_noise，导入时无副作用
strip_noise = layers.strip_noise
SRC_REL = "crates/web/src"
HOME = "platform/"

# 规则：(名字, 正则, 建议搬去的出口)。建议必须具体到模块的具名函数——
# 「搬去 platform/」是一句正确的废话，照着做还得再翻一遍目录。
RULES = [
    ("web_sys", re.compile(r"web_sys::"), None),           # 建议按符号另算
    ("window", re.compile(r"(?<![A-Za-z0-9_])window\s*\("), "platform::dom::window()"),
    ("document", re.compile(r"(?<![A-Za-z0-9_])document\b"), "platform::dom 的查询 / 量尺寸出口"),
    ("storage", re.compile(r"(?<![A-Za-z0-9_])(local_storage|localStorage|session_storage|sessionStorage)\s*\("), "platform::storage"),
    ("navigator", re.compile(r"(?<![A-Za-z0-9_])navigator\s*\("), "platform::clipboard（或 platform::url）"),
    ("location", re.compile(r"(?<![A-Za-z0-9_])location\s*\("), "platform::url"),
    ("frame", re.compile(r"(?<![A-Za-z0-9_])request_animation_frame\s*\("), "platform::raf"),
    ("console", re.compile(r"console::"), "platform::error"),
]

# `web_sys::X` 的 X → 该去哪个模块。表外的符号给一句通用的，不猜。
WEB_SYS_HOME_BY_SYMBOL = {
    "window": "platform::dom::window()",
    "document": "platform::dom",
    "Element": "platform::dom::Element",
    "HtmlElement": "platform::dom::Element",
    "Event": "platform::dom::Event",
    "FocusEvent": "platform::dom::FocusEvent",
    "KeyboardEvent": "platform::dom::KeyboardEvent",
    "PointerEvent": "platform::dom::PointerEvent",
    "Storage": "platform::storage",
    "Navigator": "platform::clipboard",
    "Location": "platform::url",
    "console": "platform::error",
    "Blob": "platform::download",
    "Url": "platform::download",
    "File": "platform::file",
    "FileList": "platform::file",
    "ServiceWorkerContainer": "platform::sw",
    "MediaQueryList": "platform::media",
    "FontFaceSet": "platform::fonts",
}
WEB_SYS_WORD = re.compile(r"web_sys::([A-Za-z_][A-Za-z0-9_]*)")

# 允许的前缀：这三种写法已经是「经由平台层」了。`web_sys::` 单列——它由 web_sys 那条
# 规则报，同一个调用不该再按 window/document 报第二遍（一行两报会让人以为有两处）。
QUALIFIED_SUFFIX = ("platform::", "shell::", "dom::", ".", "fn")

PATH_TAIL = re.compile(r"[A-Za-z0-9_:.]*$")


def suggestion_for(rule: str, code: str, at: int) -> str:
    if rule != "web_sys":
        return dict((n, s) for n, _, s in RULES)[rule]
    m = WEB_SYS_WORD.match(code, at)
    if m and m.group(1) in WEB_SYS_HOME_BY_SYMBOL:
        return WEB_SYS_HOME_BY_SYMBOL[m.group(1)]
    return "platform/ 里对应的具名出口（先看 platform/ 有没有现成的，别新造）"


def is_qualified(code: str, at: int) -> bool:
    """匹配位置之前是不是已经带了平台路径 / 是方法调用 / 是函数定义本身。

    `dom::window()` `crate::shell::window()` `m.window(…)` `fn window()` 都算已限定；
    真正要挡的是光秃秃的 `window()`——那才是在业务层直接摸浏览器全局。
    """
    tail = PATH_TAIL.search(code[:at].rstrip())
    prefix = tail.group(0) if tail else ""
    return any(prefix.endswith(s) for s in QUALIFIED_SUFFIX + ("web_sys::",))


def scan(root: Path) -> tuple[list[tuple[str, int, str, str]], int]:
    """返回 ([(文件, 行号, 规则, 建议)], 扫描文件数)。"""
    src = root / SRC_REL
    if not src.is_dir():
        raise FileNotFoundError(src)
    files = sorted(src.rglob("*.rs"))
    hits: list[tuple[str, int, str, str]] = []
    for path in files:
        rel = path.relative_to(src).as_posix()
        if rel.startswith(HOME):
            continue                                    # platform/ 就是这个 token 的家
        code = strip_noise(path.read_text(encoding="utf-8"))
        for rule, pattern, _ in RULES:
            for m in pattern.finditer(code):
                if rule != "web_sys" and is_qualified(code, m.start()):
                    continue
                line = code.count("\n", 0, m.start()) + 1
                hits.append((rel, line, rule, suggestion_for(rule, code, m.start())))
    return hits, len(files)


def report(root: Path) -> int:
    try:
        hits, scanned = scan(root)
    except FileNotFoundError as e:
        print(f"找不到前端源码目录 {e}：这次改动可能换了目录结构", file=sys.stderr)
        return 2
    if not hits:
        print(f"platform 边界成立：{scanned} 个文件里，platform/ 之外无 web_sys、无裸摸 window/document")
        return 0
    print(f"platform 边界被破坏（{len(hits)} 处，扫过 {scanned} 个文件）：", file=sys.stderr)
    for rel, line, rule, suggestion in hits:
        print(f"  crates/web/src/{rel}:{line}  [{rule}]", file=sys.stderr)
        print(f"    搬去 {suggestion}", file=sys.stderr)
    print(
        "\n业务层不直接摸浏览器：API 归 platform/，那一层带 native 降级，页面因此在 cargo test\n"
        "里能整页渲染。平台层确实没有现成出口时，先补 platform/ 再改调用点（W005）。",
        file=sys.stderr,
    )
    return 1


def selftest() -> int:
    """造样本证明「会红」也证明「不乱红」。不碰真实代码。

    每个场景从一份最小可通关的树开始，只改一处；判据是退出码，另加一条子串确认报的是
    对的那一处（报对了规则比「反正红了」有用）。
    """
    scenarios: list[tuple[str, object, int, str, int]] = []

    # want_n：期望命中处数。0 表示不该报；给数字是为了钉住「同一行不许两报」这类退化
    # （`web_sys::window()` 曾同时被 web_sys 与 window 两条规则各报一次，看着像两处）。
    def case(name, mutate, want_rc, want_sub="", want_n=None):
        scenarios.append((name, mutate, want_rc, want_sub, want_n if want_n is not None else want_rc))

    case("干净骨架", lambda r: None, 0)

    case(
        "views 里加一行 web_sys::（卡片验收那条）",
        lambda r: w(r, "views/mod.rs", "pub fn f() { let _ = web_sys::window(); }\n"),
        1,
        "platform::dom::window()",
        1,
    )
    case(
        "ui 里裸摸 document",
        lambda r: w(r, "ui/mod.rs", 'pub fn f() { let _ = document.get_element_by_id("x"); }\n'),
        1,
        "platform::dom",
    )
    case(
        "state 里裸调 window()",
        lambda r: w(r, "state/mod.rs", "pub fn f() { let _ = window().unwrap(); }\n"),
        1,
        "platform::dom::window()",
    )
    case(
        "views 里裸用 localStorage",
        lambda r: w(r, "views/mod.rs", 'pub fn f() { let _ = localStorage(); }\n'),
        1,
        "platform::storage",
    )
    case(
        "web_sys 的 Storage 给对建议",
        lambda r: w(r, "ui/mod.rs", "pub fn f() -> web_sys::Storage { todo!() }\n"),
        1,
        "platform::storage",
    )
    case(
        "platform/ 自己不受管",
        lambda r: w(r, "platform/mod.rs", "pub fn f() -> Option<web_sys::Window> { web_sys::window() }\n"),
        0,
    )
    case(
        "注释里的 web_sys 放过",
        lambda r: w(r, "views/mod.rs", "/// 这里本来用 web_sys::window()。\n/* 也是 web_sys::window() */\npub fn f() {}\n"),
        0,
    )
    case(
        "字符串里的 web_sys 放过",
        lambda r: w(r, "ui/mod.rs", 'pub const P: &str = "web_sys::window()";\n'),
        0,
    )
    case(
        "已经走 platform::dom::window() 放过",
        lambda r: w(r, "app.rs", "pub fn f() { let _ = platform::dom::window(); }\n"),
        0,
    )
    case(
        "已经走 shell::window() 放过",
        lambda r: w(r, "state/mod.rs", "pub fn f() { let _ = crate::shell::window(); }\n"),
        0,
    )
    case(
        "方法调用 window(…) 放过",
        lambda r: w(r, "ui/mod.rs", "pub fn f() { let _ = self.window(1.0); }\n"),
        0,
    )
    case(
        "函数定义 fn window 放过",
        lambda r: w(r, "shell.rs", "pub fn window() -> Option<u32> { None }\n"),
        0,
    )
    case(
        "set_timeout_with_handle 放过（Leptos 再导出）",
        lambda r: w(r, "ui/mod.rs", "pub fn f() { let _ = set_timeout_with_handle(); }\n"),
        0,
    )

    failed = 0
    for name, mutate, want_rc, want_sub, want_n in scenarios:
        with tempfile.TemporaryDirectory() as tmp:
            r = Path(tmp)
            for d in ("views", "ui", "state", "platform", "charts", "format"):
                w(r, f"{d}/mod.rs", "// 骨架\n")
            mutate(r)                                    # type: ignore[operator]
            hits, _ = scan(r)
            got_rc = 1 if hits else 0
            text = " ".join(f"{rel}:{ln}:{rule}:{sug}" for rel, ln, rule, sug in hits)
            ok = got_rc == want_rc and len(hits) == want_n and (not want_sub or want_sub in text)
            if ok:
                print(f"PASS {name}")
            else:
                failed += 1
                print(f"FAIL {name}：期望退出 {want_rc}、命中 {want_n} 处"
                      f"{f' 且报出 {want_sub!r}' if want_sub else ''}，实际退出 {got_rc}，命中 {hits}")

    # 最后一条是环境：源码目录不在时必须 exit 2，不能悄悄绿。
    missing = Path(tempfile.mkdtemp()) / "nope"
    try:
        scan(missing)
        failed += 1
        print("FAIL 源码目录缺失：没有抛 FileNotFoundError")
    except FileNotFoundError:
        print("PASS 源码目录缺失 → 环境问题（exit 2）")

    total = len(scenarios) + 1
    print(f"自测：{total - failed}/{total} 通过")
    return 1 if failed else 0


def w(root: Path, rel: str, text: str) -> None:
    p = root / SRC_REL / rel
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text(text, encoding="utf-8")


sys.exit(selftest() if mode == "--selftest" else report(root))
PY
