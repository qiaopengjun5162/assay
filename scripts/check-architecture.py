#!/usr/bin/env python3
"""架构边界门禁的判定逻辑。

bash 入口负责退出码，判定放在这里——因为要读 TOML（`tomllib`），
和 `check-thresholds.sh` / `check-invariants.sh` 的分工一致。

只回答三个能一票否决的问题：

1. **crate 依赖方向**：`core` 不依赖任何内部 crate；`cli` / `api` 只依赖 `core`；
   `web` 不依赖任何内部 crate（它刻意不共享 core 的类型，阈值靠
   `check-thresholds.sh` 从两边文本对齐）。
2. **纯判定模块不碰 IO**：`matrix` / `scoring` / `guard` / `util` / `checks`
   的源码（去掉注释后）不得出现文件、进程、网络、环境变量、标准 IO 的路径。
   这些模块是「同样输入给同样答案」的前提，一旦能读盘或读环境，结论就不再可复现。
3. **前端不引用 core 的符号**：避免绕过依赖声明直接 `extern crate`。

刻意不检查：命名风格、注释质量、依赖版本、`unsafe` 用量。那些不是边界问题，
混进来只会让这道门禁变成又一个「改一行文案就红」的噪声源。
"""

from __future__ import annotations

import argparse
import shutil
import sys
import tempfile
import tomllib
from pathlib import Path
from typing import Callable

# ── 规则数据 ──────────────────────────────────────────────────

#: 允许的内部依赖边。键是 crate 目录，值是它能依赖的 crate 目录集合。
ALLOWED_EDGES: dict[str, set[str]] = {
    "crates/core": set(),
    "crates/cli": {"crates/core"},
    "crates/web": set(),
    "crates/api": {"crates/core"},
}

#: 必须是纯函数的模块（文件名去扩展名），值与理由一起打印，红的时候人能看懂。
PURE_MODULES: dict[str, str] = {
    "matrix": "矩阵解析",
    "scoring": "字段分类与问题分（不变量 1）",
    "guard": "解释层数字护栏",
    "util": "纯工具",
    "checks": "阈值与权重登记表（不变量 10）",
    "bundle": "产物清单与闭包判定（不变量 12）",
}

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
        src = root / "crates/core/src" / f"{module}.rs"
        if not src.exists():
            bad.append((str(src), f"{why}：文件不在了，登记表该更新"))
            continue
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
                        f"引用了 {token}：前端刻意不依赖 core，"
                        "阈值请用 scripts/check-thresholds.sh 对齐两处文本",
                    )
                )
    return bad


def run(root: Path) -> list[Violation]:
    violations: list[Violation] = []
    violations += check_layering(root)
    violations += check_pure_modules(root)
    violations += check_web_independence(root)
    return violations


# ── 自测 ──────────────────────────────────────────────────────


def _write(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


def _fixture(root: Path) -> None:
    """一个边界成立的迷你仓库。"""
    _write(
        root / "Cargo.toml",
        '[workspace]\nmembers = ["crates/core", "crates/web"]\n',
    )
    _write(
        root / "crates/core/Cargo.toml",
        '[package]\nname = "assay-core"\nversion = "0.0.0"\n',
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
    for module in PURE_MODULES:
        _write(root / f"crates/core/src/{module}.rs", "pub fn f() -> u8 { 1 }\n")
    # 注释里提到 ureq 是正当的：核心 crate 确实带网络依赖，文档要解释这件事。
    _write(
        root / "crates/core/src/checks.rs",
        "//! core 带 ureq 等网络依赖，前端因此不共享本 crate。\n"
        "pub fn f() -> u8 { 1 }\n",
    )
    # 字符串字面量里的 `//` 不能被当成注释截断。
    _write(
        root / "crates/core/src/scoring.rs",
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
        "纯函数模块读文件",
        lambda r: _write(
            r / "crates/core/src/scoring.rs",
            'pub fn f() -> String { std::fs::read_to_string("x").unwrap() }\n',
        ),
        True,
        "std::fs",
    )
    case(
        "纯函数模块起子进程",
        lambda r: _write(
            r / "crates/core/src/guard.rs",
            'pub fn f() { std::process::Command::new("lean"); }\n',
        ),
        True,
        "std::process",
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
    print(f"自测通过：{len(scenarios)} 个场景（含 {len(scenarios) - 1} 种越界）都按预期反应")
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
            f"{len(PURE_MODULES)} 个纯判定模块、前端独立性。"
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
