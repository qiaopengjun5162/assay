#!/usr/bin/env python3
"""前端分层门禁：把 AGENTS.md / WEB_TASK_GRAPH_100.md 里写的依赖方向变成机器判（W007）。

为什么需要它：依赖方向写进文档只挡得住第一次。视图层偶尔「就这一次」直接摸
`web_sys::window()`，纯函数层偶尔「临时」引一个 Leptos 信号——每次都有当场理由，
攒到后来，分层就只剩文档里的一句话。这道门禁让越界在提交时就红，不靠人记。

三条规则（来自 WEB_TASK_GRAPH_100.md「具体分三层」）：

1. **业务层不许碰 web_sys**：除 `platform/` 之外（`views/`、`ui/`、`state/`、
   `app.rs`、`shell.rs` 等）一律零容忍。浏览器 API 只许从 `platform/` 的具名函数
   进——那层带 native 降级，业务层因此在 `cargo test` 里能整页渲染。
   W005 之前这里是「按文件冻结计数」的基线；收口完成后基线已清空，
   剩下的机制只为一件事：哪天有人再加一处，报错里能点名是哪个文件。
2. **charts / format 不许碰 Leptos**：这两层是纯函数，必须能在 native 上便宜地测。
   一旦引 Leptos，它们就得连 wasm 一起编译，覆盖率门禁随之失效。当前干净，零容忍。
3. **ui 不许反向依赖 views**：`ui/` 是可复用组件，`views/` 是页面组装；反向引用
   会让「组件」绑死到具体页面，复用就不成立。当前干净，零容忍。

刻意不检查：命名风格、CSS 的 import 顺序、注释里提到的模块名。误报会训练人忽略
门禁，比漏报更坏。

用法：
  python3 scripts/check-web-layers.py                # 扫真实代码
  python3 scripts/check-web-layers.py --selftest     # 负向自测：造越界样本，证明会红
  python3 scripts/check-web-layers.py --root PATH    # 扫指定仓库（selftest 内部用）

退出码：0 边界成立；1 有越界；2 环境/参数问题（目录不在）。
"""

from __future__ import annotations

import argparse
import sys
import tempfile
from pathlib import Path

# 业务层里允许的 web_sys 处数：按文件冻结，不是按行号——行号会随无关改动漂移，
# 按行号冻结会变成「改个注释就红」的噪声源。表本身仍是「欠账登记」，不是额度：
# 数字只能降，不能升。
#
# W005 把 5 处全部搬进 `platform/` 之后，这张表**空了**：任何业务层文件再出现
# `web_sys::` 都会因为 `allowed = 0` 当场红，报错里点名是哪个文件。留空表而不删机制，
# 是为了保留「按文件点名」这句报错——W073 的门禁只判退出码，两者不冲突。
WEB_SYS_BASELINE: dict[str, int] = {}

# `web_sys` 唯一允许出现的目录（相对 crates/web/src）。
WEB_SYS_HOME = "platform/"

# 这三处目录是纯函数层：不许出现 Leptos 的任何入口。
PURE_DIRS = ("charts", "format")

# ui 反向依赖 views 的写法。两种都要挡：`crate::views` 是全路径，`views::` 是
# 经 `use crate::*` 之后的短路径。
UI_REVERSE_TOKENS = ("crate::views", "views::")

# web_sys 的判定 token。带 `::` 是为了不误伤注释里的泛指和变量名 web_sys_mod。
WEB_SYS_TOKEN = "web_sys::"

# Leptos 的判定 token：`leptos::` 覆盖路径调用，`use leptos` 覆盖整体导入。
LEPTOS_TOKENS = ("leptos::", "use leptos")


def strip_noise(src: str) -> str:
    """把注释与字符串/字符字面量的内容抹成空格，只留代码骨架，换行数不变。

    注释必须抹：`views/detail.rs` 顶部就用 `///` 解释过 web-sys 的用法，直接 grep
    会把说明文字判成越界。字符串也要抹：Rust 里真正的模块依赖是 `use` 与路径调用，
    出现在字符串里的 `views::board` 多半是日志文案或文档示例，不是依赖边。
    抹成空格而不是删除，才不会把两段代码拼在一起制造假 token。
    """
    out: list[str] = []
    i, n = 0, len(src)
    in_str = False
    in_char = False
    esc = False
    while i < n:
        c = src[i]
        nxt = src[i + 1] if i + 1 < n else ""
        if in_str:
            out.append("\n" if c == "\n" else " ")
            if esc:
                esc = False
            elif c == "\\":
                esc = True
            elif c == '"':
                in_str = False
            i += 1
            continue
        if in_char:
            out.append("\n" if c == "\n" else " ")
            if esc:
                esc = False
            elif c == "\\":
                esc = True
            elif c == "'":
                in_char = False
            i += 1
            continue
        if c == '"':
            in_str = True
            out.append(" ")
            i += 1
            continue
        if c == "'":
            #  Rust 的生命标注 'a 也是单引号：只有形如 'x' 且后面不是标识符才算字符字面量。
            if i + 2 < n and src[i + 2] == "'" and not src[i + 1].isalnum():
                in_char = True
                out.append(" ")
            else:
                out.append(c)
            i += 1
            continue
        if c == "/" and nxt == "/":
            while i < n and src[i] != "\n":
                out.append(" ")
                i += 1
            continue
        if c == "/" and nxt == "*":
            i += 2
            while i < n and not (src[i] == "*" and i + 1 < n and src[i + 1] == "/"):
                out.append("\n" if src[i] == "\n" else " ")
                i += 1
            i += 2
            continue
        out.append(c)
        i += 1
    return "".join(out)


def rust_files(root: Path) -> list[Path]:
    """列出前端源码的 .rs 文件；目录不在时返回空表，由调用方判环境问题。"""
    src = root / "crates/web/src"
    if not src.is_dir():
        return []
    return sorted(src.rglob("*.rs"))


def rel(path: Path, root: Path) -> str:
    """相对 crates/web/src 的路径：基线表用的是 views/detail.rs 这种短键。"""
    return path.relative_to(root / "crates/web/src").as_posix()


def check(root: Path) -> list[tuple[str, str]]:
    """返回所有越界：(相对路径, 原因)。空表表示边界成立。"""
    files = rust_files(root)
    if not files:
        return [("crates/web/src", "前端源码目录不在了：这次改动可能换了目录结构")]

    bad: list[tuple[str, str]] = []
    # 规则 1：业务层（除 platform/ 之外）不许出现 web_sys，按文件计数比对冻结基线。
    counts: dict[str, int] = {}
    for path in files:
        r = rel(path, root)
        if r.startswith(WEB_SYS_HOME):
            continue
        code = strip_noise(path.read_text(encoding="utf-8"))
        hits = code.count(WEB_SYS_TOKEN)
        if hits:
            counts[r] = hits
    for name, hits in sorted(counts.items()):
        allowed = WEB_SYS_BASELINE.get(name, 0)
        if hits > allowed:
            bad.append(
                (
                    name,
                    f"业务层出现 {hits} 处 web_sys::，冻结基线是 {allowed} 处；"
                    "浏览器 API 归 platform/（W005），不要从业务层直接摸",
                )
            )

    # 规则 2：纯函数层不许碰 Leptos。整目录零容忍——当前是干净的。
    for path in files:
        r = rel(path, root)
        if not any(r.startswith(d + "/") for d in PURE_DIRS):
            continue
        code = strip_noise(path.read_text(encoding="utf-8"))
        for token in LEPTOS_TOKENS:
            if token in code:
                bad.append(
                    (
                        r,
                        f"纯函数层出现 {token!r}；这一层必须能在 native 上测，"
                        "引 Leptos 会把它拖进 wasm 编译",
                    )
                )
                break

    # 规则 3：ui 不许反向依赖 views。
    for path in files:
        r = rel(path, root)
        if not r.startswith("ui/"):
            continue
        code = strip_noise(path.read_text(encoding="utf-8"))
        for token in UI_REVERSE_TOKENS:
            if token in code:
                bad.append(
                    (
                        r,
                        f"ui 组件反向引用了 views（{token!r}）；"
                        "组件不能绑死到具体页面，要依赖就往外提",
                    )
                )
                break
    return bad


def _write(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


def selftest() -> int:
    """用临时目录造样本，证明「判红」真的有约束力，且注释不会被误报。

    每个场景都从一份最小可通关的树开始，只改一处。selftest 不碰真实代码——
    门禁的第一步是证明自己会红，那一步不该依赖「今天代码恰好是干净的」。
    """
    src_rel = "crates/web/src"

    def fresh(root: Path) -> None:
        for d in ("views", "charts", "format", "ui", "state", "platform"):
            _write(root / src_rel / d / "mod.rs", "// 骨架\n")

    scenarios: list[tuple[str, object, bool, str]] = []

    def case(name: str, mutate: object, should_report: bool, expect: str) -> None:
        scenarios.append((name, mutate, should_report, expect))

    case("干净骨架", lambda r: None, False, "")

    # 越界样本 1：views 里新增 web_sys（基线已清空，任何一处都算越界）。
    case(
        "views 新增 web_sys",
        lambda r: _write(
            r / src_rel / "views/mod.rs",
            "pub fn f() { let _ = web_sys::window(); }\n",
        ),
        True,
        "业务层出现",
    )
    # 越界样本 1b：ui 是业务层，同样零容忍（W005 之前它根本不在扫描范围里）。
    case(
        "ui 新增 web_sys",
        lambda r: _write(
            r / src_rel / "ui/mod.rs",
            "pub fn f() { let _ = web_sys::document(); }\n",
        ),
        True,
        "业务层出现",
    )
    # 越界样本 1c：state 也是业务层。
    case(
        "state 新增 web_sys",
        lambda r: _write(
            r / src_rel / "state/mod.rs",
            "pub fn f() { let _ = web_sys::window(); }\n",
        ),
        True,
        "业务层出现",
    )
    # 合法样本：platform/ 就是 web_sys 的家，这里不该报。
    case(
        "platform 里的 web_sys 放过",
        lambda r: _write(
            r / src_rel / "platform/mod.rs",
            "pub fn window() -> Option<web_sys::Window> { web_sys::window() }\n",
        ),
        False,
        "",
    )
    # 越界样本 2：charts 里 use leptos。
    case(
        "charts 引入 leptos",
        lambda r: _write(
            r / src_rel / "charts/mod.rs",
            "use leptos::prelude::*;\n",
        ),
        True,
        "纯函数层出现",
    )
    # 越界样本 3：format 里走 leptos:: 路径。
    case(
        "format 调用 leptos",
        lambda r: _write(
            r / src_rel / "format/mod.rs",
            "pub fn f() { leptos::signal(1); }\n",
        ),
        True,
        "纯函数层出现",
    )
    # 越界样本 4：ui 反向依赖 views。
    case(
        "ui 反向依赖 views",
        lambda r: _write(
            r / src_rel / "ui/mod.rs",
            "use crate::views::board::Row;\n",
        ),
        True,
        "反向引用",
    )
    # 合法样本：注释里提到 web_sys 不算越界——误报会训练人忽略门禁。
    case(
        "注释提到 web_sys 放过",
        lambda r: _write(
            r / src_rel / "views/mod.rs",
            "/// 这里原本打算用 web_sys::window()，后来挪去 platform。\n"
            "/* 块注释里也有 web_sys::window() */\n"
            "pub fn f() {}\n",
        ),
        False,
        "",
    )
    # 合法样本：字符串里的 views:: 只是文案/路径标签，不是 Rust 模块依赖。
    case(
        "字符串里的 views:: 放过",
        lambda r: _write(
            r / src_rel / "ui/mod.rs",
            'pub const P: &str = "views::board";\n',
        ),
        False,
        "",
    )
    # 合法样本：views 依赖 Leptos 是设计文档写明的「组件层」边界，不是越界。
    # 任务验收文字里「在 views 里加 use leptos 判红」与文档和当前代码都冲突
    # （views 已有 4 处 use leptos，判红会让「当前代码退出 0」当场失败）。
    # 这里钉死正确口径：views + Leptos 合法；判红的是 charts/format + Leptos。
    case(
        "views 依赖 leptos 放过",
        lambda r: _write(
            r / src_rel / "views/mod.rs",
            "use leptos::prelude::*;\npub fn f() {}\n",
        ),
        False,
        "",
    )

    failed = 0
    for name, mutate, should_report, expect in scenarios:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            fresh(root)
            mutate(root)  # type: ignore[operator]
            violations = check(root)
            reported = any(expect in why for _, why in violations) if expect else bool(violations)
            ok = reported == should_report
            if not ok:
                failed += 1
                print(f"FAIL {name}：期望{'报' if should_report else '不报'}，实际 {violations}")
            else:
                print(f"PASS {name}")
    print(f"自测：{len(scenarios) - failed}/{len(scenarios)} 通过")
    return 1 if failed else 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--selftest", action="store_true", help="负向自测，造越界样本")
    parser.add_argument(
        "--root",
        default=str(Path(__file__).resolve().parent.parent),
        help="仓库根目录（默认脚本上级）",
    )
    args = parser.parse_args()

    if args.selftest:
        return selftest()

    root = Path(args.root).resolve()
    violations = check(root)
    if not violations:
        print(
            "前端分层边界成立：业务层无 web_sys（全在 platform/），"
            "charts/format 无 Leptos，ui 无反向依赖。"
        )
        return 0
    print(f"前端分层边界被破坏（{len(violations)} 处）：", file=sys.stderr)
    for where, why in violations:
        print(f"  {where}\n    {why}", file=sys.stderr)
    print(
        "\n规则写在 WEB_TASK_GRAPH_100.md「具体分三层」。如果这次是有意放开，"
        "先改本脚本的规则表/基线并在 PR 里写清为什么——不要为了让红灯变绿而删规则。",
        file=sys.stderr,
    )
    return 1


if __name__ == "__main__":
    sys.exit(main())
