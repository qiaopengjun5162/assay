#!/usr/bin/env python3
"""架构边界门禁的判定逻辑。

bash 入口负责退出码，判定放在这里——因为要读 TOML（`tomllib`），
和 `check-thresholds.sh` / `check-invariants.sh` 的分工一致。

只回答四个能一票否决的问题：

1. **crate 依赖方向**：`core` 不依赖任何内部 crate；`cli` / `api` 只依赖 `core`；
   `web` 不依赖任何内部 crate（它刻意不共享 core 的类型，阈值靠
   `check-thresholds.sh` 从两边文本对齐）。
2. **纯判定模块不碰 IO**：`matrix` / `scoring` / `guard` / `util` / `checks`
   的源码（去掉注释后）不得出现文件、进程、网络、环境变量、标准 IO 的路径。
   这些模块是「同样输入给同样答案」的前提，一旦能读盘或读环境，结论就不再可复现。
3. **前端不引用 core 的符号**：避免绕过依赖声明直接 `extern crate`。
4. **`Facts` 只在 checks.rs 构造**：判定吃的是 `PureFacts`，而它只能由 `Facts`
   派生。若别处手拼事实，同一份数据会因代码分支不同得到不同结论，且没有编译错误。
   测试代码（`#[cfg(test)]` / `mod tests`）除外。

刻意不检查：命名风格、注释质量、依赖版本、`unsafe` 用量。那些不是边界问题，
混进来只会让这道门禁变成又一个「改一行文案就红」的噪声源。
"""

from __future__ import annotations

import argparse
import bisect
import re
import shutil
import sys
import tempfile
import tomllib
from pathlib import Path
from typing import Callable

# ── 规则数据 ──────────────────────────────────────────────────

#: 允许的内部依赖边。键是 crate 目录，值是它能依赖的 crate 目录集合。
#:
#: `judge` 是纯判定层（字段分类 / 阈值 / 问题分 / 清单闭包 / 脱敏），不引
#: ureq / tar / flate2，所以能编到 `wasm32-unknown-unknown`——浏览器实时判定
#: 要现场跑完整条判定链，而 `core` 带着阻塞式 HTTP 与 `std::thread`，编不进去。
#: `core` 整体 re-export `judge` 的模块，所以下游路径一个都没变。
ALLOWED_EDGES: dict[str, set[str]] = {
    "crates/judge": set(),
    "crates/core": {"crates/judge"},
    "crates/cli": {"crates/core"},
    # 前端依赖 judge（纯判定子集）：实时模式要在浏览器里现场跑判定链与表格指纹，
    # 前端另写一遍不会编译报错，只会让同一个平台在两条链上给出不同结论——
    # 而产物门禁验的全是存证那一侧，验不到实时侧。
    # 仍**不许**依赖 core（带 ureq / std::thread，编不到 wasm），见 check_web_independence。
    "crates/web": {"crates/judge"},
    "crates/api": {"crates/core"},
    # 门禁与构建期工具（D12 的兑现位）。**不许依赖 core**：它判的是仓库自身的文档与
    # 产物，一旦能 import 判定链，「口径只有一处实现」就会被第二个消费方稀释——
    # 真要读口径，读产物（summary.json / data.json），别读源码里的常量。
    "crates/gates": set(),
}

#: 必须是纯函数的模块（文件名去扩展名），值与理由一起打印，红的时候人能看懂。
#: 物理上住在 `crates/judge/src/`（`core` 只 re-export）。
PURE_MODULES: dict[str, str] = {
    "matrix": "矩阵解析",
    "scoring": "字段分类与问题分（不变量 1）",
    "guard": "解释层数字护栏",
    "util": "纯工具",
    "checks": "阈值与权重登记表（不变量 10）",
    "bundle": "产物清单与闭包判定（不变量 12）",
    # 指纹搬进来是因为实时模式要在浏览器里当场算它（整响应字节不可复现，
    # 实时与存证唯一可比的口径就是这张表，见 D123）。它引 `sha2` 与 `serde_json`，
    # 两者都编得到 wasm；真正的风险是格式被改，所以纯度门禁之外还有 golden 测试。
    "fingerprint": "样例表格指纹（不变量 2）",
    # 平台响应 → 判定输入的纯解析。实时模式要在浏览器里解析同一份响应，与存证走
    # 同一份实现——两套解析不会报错，只会让同一个平台在两条链上给出不同结论。
    # 取数（根地址 / 端点 / Referer / User-Agent）刻意不搬：它们由
    # `scripts/check-proxy-parity.py` 与代理白名单逐字对账，留在 `assay-core`。
    "source": "源契约与跨平台纯函数（CatalogSource / DatasetMeta / 拼页 / 单元格口径）",
    "zj": "浙江平台响应形状",
    "hzdata": "赛事 hzdata 响应形状",
    # 判定输入 → `Dataset` 的测量（空值率 / 整列全空 / 缺失与多余字段 / 声明来源优先级）。
    # 搬进来是因为实时模式要在浏览器里对同一条数据算出同一份条目：前端另写一遍
    # 不会编译报错，只会让同一个平台在两条链上给出不同结论，而产物门禁只看存证那一侧。
    "measure": "样例表 → 判定字段（不变量 1 / 10 的同一份实现）",
}

#: 纯函数模块的源码目录。`core/src/util.rs` 只剩 `now_iso8601` 与
#: `parallel_fill`（两者都上不了 wasm），但仍要在纯模块清单里被扫一遍。
PURE_MODULE_DIRS = ("crates/judge/src", "crates/core/src")

#: 纯函数模块里不允许出现的路径。匹配的是源码，不含注释与字符串。
FORBIDDEN_IN_PURE = (
    "std::fs",
    "std::process",
    "std::net",
    "std::env",
    "std::io",
    "ureq",
)

DEP_TABLES = {"dependencies", "dev-dependencies", "build-dependencies"}

#: 判定事实的唯一构造入口所在文件。`fires_core` 只吃 `PureFacts`，而
#: `PureFacts` 只能由 `Facts` 派生——所以 `Facts` 的构造必须收敛到这一处，
#: 否则同一批数据在不同调用路径上会被喂进不同的事实习，结论不再由数据决定。
FACTS_HOME = "crates/judge/src/checks.rs"

#: 已登记的只读消费点：它们只是调用唯一构造入口 `Facts::of`，把数据集原样
#: 交给 `schema_mismatch` / `fires`，没有手拼任何字段。按「文件 + 去掉首尾
#: 空白后的整行」登记：行号漂移不会误伤，但新增一处调用不会被这句话盖住。
#: 新增消费点要么改成在 checks.rs 内取事实，要么在此登记并写清为什么安全。
FACTS_REGISTERED_CALLS: dict[str, frozenset[str]] = {
    "crates/core/src/aggregate.rs": frozenset(
        {
            ".filter(|i| crate::checks::schema_mismatch(&crate::checks::Facts::of(i)))",
            "if crate::checks::schema_mismatch(&crate::checks::Facts::of(i)) {",
        }
    ),
    "crates/cli/src/commands.rs": frozenset({"let facts = checks::Facts::of(d);"}),
    # 唯一一条「没有基准日」的退路：整批都没有更新时间时才走这里，交出去的
    # 就是数据集本身，没有手拼任何字段。只要有更新时间就必走 `with_catalog`，
    # 而那条分支拿不到本批 `run.json` 会直接报错（不变量 4）。
    "crates/cli/src/term.rs": frozenset({"_ => checks::Facts::of(d),"}),
}

#: 命中即判「在 checks.rs 之外构造事实」。`\b` 让 `PureFacts {`、`HardFacts`
#: 这类同后缀的标识符不被误伤。
FACTS_PATTERNS = (
    (re.compile(r"\bFacts\s*::\s*of\b"), "调用了 `Facts::of`"),
    (re.compile(r"\bFacts\s*\{"), "写了 `Facts { ... }` 字面量"),
)

# `.worktrees` 是并行开发时挂在主仓库里的独立 checkout：它有自己的 git 状态，
# 里面的代码归那个分支管，不算本仓库的边界。漏掉它会在主工作区跑门禁时把
# 别人分支的越界代码算到自己头上——CI 全新 checkout 不受影响，只有本地会红。
EXCLUDED_DIR_PARTS = {
    "target",
    "dist",
    "vendor",
    ".workbuddy",
    ".git",
    "node_modules",
    ".worktrees",
}

Violation = tuple[str, str]  # (位置, 人话说明)


def strip_comments(src: str) -> str:
    """去掉行注释，保留字符串字面量。

    要处理这一步是因为 `checks.rs` 的模块文档里正当地提到了 `ureq`——
    直接 grep 会把一句解释判成越界。误报会训练人忽略门禁，比漏报更坏。
    """
    out: list[str] = []
    i, n = 0, len(src)
    in_str = False
    esc = False
    while i < n:
        c = src[i]
        if in_str:
            out.append(c)
            if esc:
                esc = False
            elif c == "\\":
                esc = True
            elif c == '"':
                in_str = False
            i += 1
            continue
        if c == '"':
            in_str = True
            out.append(c)
            i += 1
            continue
        if c == "/" and i + 1 < n and src[i + 1] == "/":
            while i < n and src[i] != "\n":
                i += 1
            continue
        out.append(c)
        i += 1
    return "".join(out)


def collect_dep_tables(node: object, out: list[dict]) -> None:
    """递归收集所有 `[dependencies]` 类表（含 target 限定与 build 依赖）。"""
    if isinstance(node, dict):
        for key, value in node.items():
            if key in DEP_TABLES and isinstance(value, dict):
                out.append(value)
            else:
                collect_dep_tables(value, out)


def crate_dirs(root: Path) -> dict[str, str]:
    """crate 目录 → 包名。包名和目录名不一致（`crates/cli` 叫 `assay`），
    依赖表里写的是包名，必须两边都认。"""
    mapping: dict[str, str] = {}
    for cargo in sorted(root.glob("crates/*/Cargo.toml")):
        with cargo.open("rb") as fh:
            data = tomllib.load(fh)
        name = data.get("package", {}).get("name")
        if not name:
            continue
        mapping[str(cargo.parent.relative_to(root))] = str(name)
    return mapping


def workspace_dep_paths(root: Path) -> dict[str, str]:
    """`[workspace.dependencies]` 里带 path 的条目。不读的话，
    `foo = { workspace = true }` 这种写法会绕过依赖方向检查。"""
    cargo = root / "Cargo.toml"
    if not cargo.exists():
        return {}
    with cargo.open("rb") as fh:
        data = tomllib.load(fh)
    deps = data.get("workspace", {}).get("dependencies", {})
    return {
        name: spec["path"]
        for name, spec in deps.items()
        if isinstance(spec, dict) and "path" in spec
    }


def check_layering(root: Path) -> list[Violation]:
    dirs = crate_dirs(root)
    if not dirs:
        return [("crates/*/Cargo.toml", "一个 crate 都没读到：目录结构可能变了")]
    name_to_dir = {name: d for d, name in dirs.items()}
    ws_paths = workspace_dep_paths(root)
    bad: list[Violation] = []

    for crate_dir, _pkg in dirs.items():
        cargo = root / crate_dir / "Cargo.toml"
        with cargo.open("rb") as fh:
            data = tomllib.load(fh)
        tables: list[dict] = []
        collect_dep_tables(data, tables)

        declared: set[str] = set()
        for table in tables:
            for dep_name, spec in table.items():
                target = None
                if isinstance(spec, dict):
                    if "path" in spec:
                        # 依赖表里的 path 相对于本 crate 目录。
                        target = Path(crate_dir) / spec["path"]
                    elif spec.get("workspace") is True and dep_name in ws_paths:
                        # `[workspace.dependencies]` 里的 path 相对于仓库根——
                        # 按 crate 目录拼会得到 crates/web/crates/core 这种假路径，
                        # 方向检查就被绕过去了（这条是自测抓出来的）。
                        target = Path(ws_paths[dep_name])
                if target is None:
                    continue
                resolved = _normalize(target)
                if resolved in dirs:
                    declared.add(resolved)

        allowed = ALLOWED_EDGES.get(crate_dir)
        if allowed is None:
            bad.append(
                (
                    crate_dir,
                    "不在层规则表里：新增 crate 必须在 check-architecture.py 的 "
                    "ALLOWED_EDGES 里登记它能依赖谁",
                )
            )
            continue
        for dep in sorted(declared - allowed):
            bad.append(
                (
                    f"{crate_dir}/Cargo.toml",
                    f"依赖了 {dep}；允许的是 {sorted(allowed) or '（无内部依赖）'}",
                )
            )
    return bad


def _normalize(path: Path) -> str:
    """把 `crates/cli/../core` 归一成 `crates/core`。"""
    parts: list[str] = []
    for part in path.parts:
        if part == "..":
            if parts:
                parts.pop()
        elif part not in (".", ""):
            parts.append(part)
    return "/".join(parts)


def check_pure_modules(root: Path) -> list[Violation]:
    bad: list[Violation] = []
    for module, why in PURE_MODULES.items():
        # 每个纯模块在两个目录里最多各有一份：`judge` 是实现，`core` 可能是
        # 留在本地的尾巴（`util` 就是这样）。两份都扫，缺了任何一份都不算红——
        # 只在一个目录里找的话，`core/src/util.rs` 那个尾巴就没人守了。
        found = [root / d / f"{module}.rs" for d in PURE_MODULE_DIRS]
        found = [p for p in found if p.exists()]
        if not found:
            bad.append(
                (
                    f"crates/{{judge,core}}/src/{module}.rs",
                    f"{why}：文件不在了，登记表该更新",
                )
            )
            continue
        for src in found:
            code = strip_comments(src.read_text(encoding="utf-8"))
            for token in FORBIDDEN_IN_PURE:
                if token in code:
                    bad.append((str(src.relative_to(root)), f"{why} 里出现了 {token}"))
    return bad


def check_web_independence(root: Path) -> list[Violation]:
    bad: list[Violation] = []
    web_src = root / "crates/web/src"
    if not web_src.exists():
        return [("crates/web/src", "前端目录不在了：目录结构可能变了")]
    for rs in sorted(web_src.rglob("*.rs")):
        code = strip_comments(rs.read_text(encoding="utf-8"))
        for token in ("assay_core", "assay-core"):
            if token in code:
                bad.append(
                    (
                        str(rs.relative_to(root)),
                        f"引用了 {token}：前端刻意不依赖 core"
                        "（core 带 ureq / std::thread，编不到 wasm）。"
                        "判定与阈值请从 assay-judge 取——ALLOWED_EDGES 只放行那一条边。",
                    )
                )
    return bad


def sanitize_rust(src: str) -> str:
    """把注释、字符串、字符字面量的内容替换成空格，保留换行与代码骨架。

    只用于「数括号 / 找 token」：字符串里一个 `{` 或注释里的 `Facts::of`
    不该被当证据。`'a` 这种生命周期没有闭合引号，单独放过，避免吞掉后文。
    """
    out = list(src)
    n = len(src)

    def blank(a: int, b: int) -> None:
        for p in range(a, min(b, n)):
            if src[p] != "\n":
                out[p] = " "

    i = 0
    while i < n:
        c = src[i]
        if c == "/" and i + 1 < n and src[i + 1] == "/":
            j = i
            while j < n and src[j] != "\n":
                j += 1
            blank(i, j)
            i = j
        elif c == "/" and i + 1 < n and src[i + 1] == "*":
            depth = 1
            j = i + 2
            while j < n and depth:
                if src[j] == "/" and j + 1 < n and src[j + 1] == "*":
                    depth += 1
                    j += 2
                elif src[j] == "*" and j + 1 < n and src[j + 1] == "/":
                    depth -= 1
                    j += 2
                else:
                    j += 1
            blank(i, j)
            i = j
        elif c == "r" and i + 1 < n and src[i + 1] in '#"':
            j = i + 1
            hashes = 0
            while j < n and src[j] == "#":
                hashes += 1
                j += 1
            if j < n and src[j] == '"':
                term = '"' + "#" * hashes
                k = src.find(term, j + 1)
                k = n if k == -1 else k + len(term)
                blank(i, k)
                i = k
            else:
                i += 1
        elif c == '"':
            j = i + 1
            while j < n:
                if src[j] == "\\":
                    j += 2
                elif src[j] == '"':
                    j += 1
                    break
                else:
                    j += 1
            blank(i, j)
            i = j
        elif c == "'":
            j = i + 1
            if j < n and src[j] == "\\":
                j += 2
                while j < n and src[j] != "'":
                    j += 1
                j += 1
            elif j + 1 < n and src[j + 1] == "'":
                j += 2
            else:
                i += 1
                continue
            blank(i, j)
            i = j
        else:
            i += 1
    return "".join(out)


def _brace_match(code: str, open_idx: int) -> int:
    depth = 0
    for k in range(open_idx, len(code)):
        if code[k] == "{":
            depth += 1
        elif code[k] == "}":
            depth -= 1
            if depth == 0:
                return k
    return len(code) - 1


def _test_line_mask(code: str) -> list[bool]:
    """标出测试代码所在的行：`#[cfg(test)]` 标注的项与 `mod tests { ... }` 整块。

    测试里造 `Facts` 是正当的（要喂边界用例），门禁只管生产路径。
    """
    n = len(code)
    char_mask = bytearray(n)
    for m in re.finditer(r"\bmod\s+tests\s*\{", code):
        end = _brace_match(code, m.end() - 1)
        char_mask[m.start() : end + 1] = b"\x01" * (end + 1 - m.start())
    for m in re.finditer(r"#\s*\[\s*cfg\s*\(\s*test\s*\)\s*\]", code):
        j = m.end()
        while j < n and code[j].isspace():
            j += 1
        semi = code.find(";", j)
        brace = code.find("{", j)
        if brace == -1 or (semi != -1 and semi < brace):
            # `#[cfg(test)] use ...;` 这类没有函数体的项，只覆盖到分号。
            end = semi if semi != -1 else j
        else:
            end = _brace_match(code, brace)
        char_mask[m.start() : end + 1] = b"\x01" * (end + 1 - m.start())

    starts = [0]
    for idx, ch in enumerate(code):
        if ch == "\n":
            starts.append(idx + 1)
    line_mask = [False] * (len(starts) + 1)
    for idx, flag in enumerate(char_mask):
        if flag:
            line_mask[bisect.bisect_right(starts, idx)] = True
    return line_mask


def _is_excluded_rs(rel: str) -> bool:
    parts = rel.split("/")
    # 只要路径里任何一段目录名命中排除表就跳过（`dist` 同时覆盖 crates/web/dist）。
    return any(p in EXCLUDED_DIR_PARTS or p.startswith("out-") for p in parts[:-1])


def check_facts_construction(root: Path) -> list[Violation]:
    """`Facts` 只能由 checks.rs 构造；其它文件只准消费已登记的那几处。

    证据给到「文件:行号」和原样一行，红的时候能直接跳过去看。
    """
    bad: list[Violation] = []
    for rs in sorted(root.rglob("*.rs")):
        rel = rs.relative_to(root).as_posix()
        if _is_excluded_rs(rel) or rel == FACTS_HOME:
            continue
        # 集成测试整文件都是测试代码，构造事实是它的本分。
        if rel.startswith("tests/") or "/tests/" in rel:
            continue
        src = rs.read_text(encoding="utf-8")
        code = sanitize_rust(src)
        code_lines = code.splitlines()
        src_lines = src.splitlines()
        mask = _test_line_mask(code)
        allowed = FACTS_REGISTERED_CALLS.get(rel, frozenset())
        for lineno, code_line in enumerate(code_lines, start=1):
            if lineno < len(mask) and mask[lineno]:
                continue
            for pattern, why in FACTS_PATTERNS:
                if not pattern.search(code_line):
                    continue
                original = (
                    src_lines[lineno - 1].strip() if lineno - 1 < len(src_lines) else ""
                )
                if original in allowed:
                    continue
                bad.append(
                    (
                        f"{rel}:{lineno}",
                        f"{why}——`Facts` 的构造只允许在 {FACTS_HOME}，"
                        "否则判定就不再由数据决定，而是由这段手拼代码决定",
                    )
                )
    return bad


def run(root: Path) -> list[Violation]:
    violations: list[Violation] = []
    violations += check_layering(root)
    violations += check_pure_modules(root)
    violations += check_web_independence(root)
    violations += check_facts_construction(root)
    return violations


# ── 自测 ──────────────────────────────────────────────────────


def _write(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


def _fixture(root: Path) -> None:
    """一个边界成立的迷你仓库。"""
    _write(
        root / "Cargo.toml",
        '[workspace]\nmembers = ["crates/judge", "crates/core", "crates/web"]\n',
    )
    _write(
        root / "crates/judge/Cargo.toml",
        '[package]\nname = "assay-judge"\nversion = "0.0.0"\n',
    )
    _write(
        root / "crates/core/Cargo.toml",
        '[package]\nname = "assay-core"\nversion = "0.0.0"\n'
        '[dependencies]\nassay-judge = { path = "../judge" }\n',
    )
    _write(
        root / "crates/cli/Cargo.toml",
        '[package]\nname = "assay"\nversion = "0.0.0"\n'
        '[dependencies]\nassay-core = { path = "../core" }\n',
    )
    _write(
        root / "crates/web/Cargo.toml",
        '[package]\nname = "assay-web"\nversion = "0.0.0"\n',
    )
    _write(
        root / "crates/api/Cargo.toml",
        '[package]\nname = "assay-api"\nversion = "0.0.0"\n'
        '[dependencies]\nassay-core = { path = "../core" }\n',
    )
    # 纯判定模块住在 judge；core 只 re-export（真实仓库里 core/src/util.rs 还留
    # 了两个上不了 wasm 的函数，所以两个目录都摆一份，验证两处都被扫到）。
    for module in PURE_MODULES:
        _write(root / f"crates/judge/src/{module}.rs", "pub fn f() -> u8 { 1 }\n")
    _write(root / "crates/core/src/util.rs", "pub fn f() -> u8 { 1 }\n")
    # 注释里提到 ureq 是正当的：核心 crate 确实带网络依赖，文档要解释这件事。
    _write(
        root / "crates/judge/src/checks.rs",
        "//! core 带 ureq 等网络依赖，前端因此不共享本 crate。\n"
        "pub fn f() -> u8 { 1 }\n",
    )
    # 字符串字面量里的 `//` 不能被当成注释截断。
    _write(
        root / "crates/judge/src/scoring.rs",
        'pub fn f() -> &\'static str { "https://example.com/x" }\n',
    )
    _write(root / "crates/web/src/app.rs", "pub fn view() -> u8 { 0 }\n")


def _snapshot(src: Path, dst: Path) -> None:
    shutil.copytree(src, dst, dirs_exist_ok=True)


def selftest() -> int:
    scenarios: list[tuple[str, Callable[[Path], object], bool, str]] = []

    def case(name: str, mutate, should_report: bool, expect: str):
        scenarios.append((name, mutate, should_report, expect))

    case("边界成立", lambda r: None, False, "")
    case(
        "core 反向依赖 cli",
        lambda r: _write(
            r / "crates/core/Cargo.toml",
            '[package]\nname = "assay-core"\nversion = "0.0.0"\n'
            '[dependencies]\nassay = { path = "../cli" }\n',
        ),
        True,
        "依赖了 crates/cli",
    )
    case(
        "前端依赖 core",
        lambda r: _write(
            r / "crates/web/Cargo.toml",
            '[package]\nname = "assay-web"\nversion = "0.0.0"\n'
            '[dependencies]\nassay-core = { path = "../core" }\n',
        ),
        True,
        "依赖了 crates/core",
    )
    case(
        "通过 workspace 依赖绕过方向检查",
        lambda r: (
            _write(
                r / "Cargo.toml",
                '[workspace]\nmembers = ["crates/core", "crates/web"]\n'
                '[workspace.dependencies]\nassay-core = { path = "crates/core" }\n',
            ),
            _write(
                r / "crates/web/Cargo.toml",
                '[package]\nname = "assay-web"\nversion = "0.0.0"\n'
                "[dependencies]\nassay-core = { workspace = true }\n",
            ),
        ),
        True,
        "依赖了 crates/core",
    )
    case(
        "judge 反向依赖 core",
        lambda r: _write(
            r / "crates/judge/Cargo.toml",
            '[package]\nname = "assay-judge"\nversion = "0.0.0"\n'
            '[dependencies]\nassay-core = { path = "../core" }\n',
        ),
        True,
        "依赖了 crates/core",
    )
    case(
        "纯函数模块读文件",
        lambda r: _write(
            r / "crates/judge/src/scoring.rs",
            'pub fn f() -> String { std::fs::read_to_string("x").unwrap() }\n',
        ),
        True,
        "std::fs",
    )
    case(
        "纯函数模块起子进程",
        lambda r: _write(
            r / "crates/judge/src/guard.rs",
            'pub fn f() { std::process::Command::new("lean"); }\n',
        ),
        True,
        "std::process",
    )
    case(
        "core 里留下的纯模块尾巴读文件",
        lambda r: _write(
            r / "crates/core/src/util.rs",
            'pub fn f() -> String { std::fs::read_to_string("x").unwrap() }\n',
        ),
        True,
        "std::fs",
    )
    case(
        "前端直接引用 core 符号",
        lambda r: _write(
            r / "crates/web/src/app.rs",
            "pub fn view() -> u8 { assay_core::scoring::score(&Default::default()) as u8 }\n",
        ),
        True,
        "assay_core",
    )
    case(
        "新增 crate 没登记层规则",
        lambda r: _write(
            r / "crates/extra/Cargo.toml",
            '[package]\nname = "assay-extra"\nversion = "0.0.0"\n'
            '[dependencies]\nassay-core = { path = "../core" }\n',
        ),
        True,
        "不在层规则表里",
    )
    case(
        "非 checks.rs 手拼 Facts 字面量",
        lambda r: _write(
            r / "crates/judge/src/scoring.rs",
            "pub fn f(d: &D) -> F { Facts { d, update_time: None } }\n",
        ),
        True,
        "Facts",
    )
    case(
        "非 checks.rs 调用 Facts::of",
        lambda r: _write(
            r / "crates/judge/src/guard.rs",
            "pub fn f(d: &D) { let _ = crate::checks::Facts::of(d); }\n",
        ),
        True,
        "Facts::of",
    )
    case(
        "测试块里造 Facts 合法",
        lambda r: _write(
            r / "crates/core/src/aggregate.rs",
            "#[cfg(test)]\nmod tests {\n"
            "    fn t(d: &D) { let _ = crate::checks::Facts::of(d); }\n"
            "}\n",
        ),
        False,
        "",
    )
    case(
        "嵌套 worktree 里的越界代码不算边界破坏",
        lambda r: _write(
            r / ".worktrees/w085/crates/core/src/aggregate.rs",
            "pub fn f(d: &D) { let _ = crate::checks::Facts::of(d); }\n",
        ),
        False,
        "",
    )

    failures = 0
    with tempfile.TemporaryDirectory(prefix="assay-arch-") as tmp:
        base = Path(tmp) / "base"
        _fixture(base)
        for name, mutate, should_report, expect in scenarios:
            work = Path(tmp) / ("w-" + str(len(name)) + "-" + name.encode().hex()[:12])
            _snapshot(base, work)
            mutate(work)
            violations = run(work)
            text = "\n".join(f"{where}: {why}" for where, why in violations)
            red = bool(violations)
            ok = red == should_report and (not should_report or expect in text)
            print(f"  {'OK  ' if ok else 'FAIL'} {name}")
            if not ok:
                failures += 1
                print(f"       期望{'报错' if should_report else '通过'}，实际：")
                for line in text.splitlines() or ["（无违规）"]:
                    print(f"       {line}")

    if failures:
        print(f"\n自测失败：{failures} 个场景没有按预期反应", file=sys.stderr)
        return 1
    print(
        f"自测通过：{len(scenarios)} 个场景（含 {len(scenarios) - 1} 种越界）都按预期反应"
    )
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(add_help=True)
    parser.add_argument("--root", default=".")
    parser.add_argument("--selftest", action="store_true")
    args = parser.parse_args()

    if args.selftest:
        return selftest()

    root = Path(args.root).resolve()
    violations = run(root)
    if not violations:
        print(
            f"架构边界成立：{len(ALLOWED_EDGES)} 个 crate 的依赖方向、"
            f"{len(PURE_MODULES)} 个纯判定模块、前端独立性、Facts 构造入口。"
        )
        return 0

    print(f"架构边界被破坏（{len(violations)} 处）：", file=sys.stderr)
    for where, why in violations:
        print(f"  {where}\n    {why}", file=sys.stderr)
    print(
        "\n边界写在 AGENTS.md「分层边界」。如果这次是有意放开，"
        "先改 check-architecture.py 的规则表并在 PR 里写清为什么——"
        "不要为了让红灯变绿而删掉规则。",
        file=sys.stderr,
    )
    return 1


if __name__ == "__main__":
    sys.exit(main())
