#!/usr/bin/env python3
"""文档死链检查：把「改个文件名，读者点进去 404」从人记变成可判定。

只查两类会真的让人点不开的问题：

1. **相对路径**指向的文件/目录不存在；
2. `#锚点` 在本文件或目标 `.md` 里没有对应标题（按 GitHub 的 slug 规则）。

刻意忽略：`http(s)://` 外链、`mailto:` 等外部 scheme、代码块（``` 围栏）
与行内反引号里的内容——那些不是文档里的引用。图片链接按文件存在性同样检查。

输出：`文件:行号  链接 → 原因`，末尾一行汇总。有失效退出 1，干净退出 0。
用法：`python3 scripts/check-links.py [--root .]`
"""

from __future__ import annotations

import argparse
import os
import re
import sys
import unicodedata
from pathlib import Path
from urllib.parse import unquote

# ── 排除表 ────────────────────────────────────────────────────

#: 目录名命中即整棵子树跳过。
EXCLUDE_DIR_NAMES = {
    "target",
    "dist",          # 含 crates/web/dist
    "vendor",
    ".workbuddy",
    ".git",
    ".hg",
    ".svn",
    "node_modules",
}

#: 以这些前缀开头的目录也跳过（out-full / out-gate-* 等批次产物）。
EXCLUDE_DIR_PREFIXES = ("out-",)

#: 按仓库相对路径前缀排除的目录（web/reports、web/evidence）。
EXCLUDE_REL_PREFIXES = ("web/reports/", "web/evidence/")

#: 这些文件名不当作文档扫描。
EXCLUDE_FILES = {"CHANGELOG.md"}

#: 不算内部链接的 scheme。
EXTERNAL_SCHEMES = (
    "http://",
    "https://",
    "mailto:",
    "tel:",
    "ftp://",
    "data:",
    "javascript:",
    "file:",
)

# ── 正则 ──────────────────────────────────────────────────────

FENCE = re.compile(r"^(\s*)(```+|~~~+)")
INLINE_CODE = re.compile(r"(`+)(.+?)\1")
ATX_HEADING = re.compile(r"^\s{0,3}(#{1,6})\s+(.*?)\s*$")
INLINE_LINK = re.compile(r"(!?)\[([^\]]*)\]\(([^)]*)\)")
IMAGE_LINK = re.compile(r"!\[([^\]]*)\]\(([^)]*)\)")
REF_DEF = re.compile(r"^\s{0,3}\[([^\]]+)\]:\s*(\S+)")
HTML_COMMENT = re.compile(r"<!--.*?-->", re.DOTALL)
HTML_ANCHOR = re.compile(r"""(?:id|name)\s*=\s*["']([^"']+)["']""")

Warning = tuple[str, int, str, str]  # (文件, 行号, 链接, 原因)


def _is_excluded_file(rel: str) -> bool:
    parts = rel.split("/")
    if parts[-1] in EXCLUDE_FILES:
        return True
    if any(p in EXCLUDE_DIR_NAMES or p.startswith(EXCLUDE_DIR_PREFIXES) for p in parts[:-1]):
        return True
    return any(rel.startswith(prefix) for prefix in EXCLUDE_REL_PREFIXES)


def _is_excluded_dir(rel_dir: str) -> bool:
    if not rel_dir:
        return False
    parts = rel_dir.split("/")
    if any(p in EXCLUDE_DIR_NAMES or p.startswith(EXCLUDE_DIR_PREFIXES) for p in parts):
        return True
    return any((rel_dir + "/").startswith(prefix) for prefix in EXCLUDE_REL_PREFIXES)


def iter_markdown(root: Path) -> list[tuple[Path, str]]:
    out: list[tuple[Path, str]] = []
    for dirpath, dirnames, filenames in os.walk(root):
        rel_dir = os.path.relpath(dirpath, root).replace(os.sep, "/")
        rel_dir = "" if rel_dir == "." else rel_dir
        dirnames[:] = sorted(d for d in dirnames if not _is_excluded_dir(f"{rel_dir}/{d}".strip("/")))
        for name in sorted(filenames):
            if not name.lower().endswith(".md"):
                continue
            rel = f"{rel_dir}/{name}" if rel_dir else name
            if _is_excluded_file(rel):
                continue
            out.append((root / rel, rel))
    return out


def _strip_inline_code(line: str) -> str:
    return INLINE_CODE.sub(lambda m: " " * len(m.group(0)), line)


def _strip_html_comments(text: str) -> str:
    return HTML_COMMENT.sub(lambda m: " " * len(m.group(0)), text)


def read_lines(path: Path) -> tuple[str, list[tuple[int, str]]]:
    """返回原文与「可解析行」。围栏代码块整行清空，行内反引号内容清空。"""
    text = _strip_html_comments(path.read_text(encoding="utf-8", errors="replace"))
    out: list[tuple[int, str]] = []
    fence: str | None = None
    for lineno, line in enumerate(text.splitlines(), start=1):
        m = FENCE.match(line)
        if fence is None:
            if m:
                fence = m.group(2)[0] * 3
                out.append((lineno, ""))
                continue
            out.append((lineno, _strip_inline_code(line)))
        else:
            if m and m.group(2).startswith(fence):
                fence = None
            out.append((lineno, ""))
    return text, out


def github_slug(text: str) -> str:
    """GitHub 标题 slug：去 markdown 装饰、小写、去标点、空格换 `-`、保留中文。

    近似而非逐字节复刻 GitHub：目标是判定「文档里写的锚点是否能落到某个标题」，
    宁可放过边界写法，也不要把一个真实可点的锚点判死。
    """
    text = re.sub(r"!?\[([^\]]*)\]\([^)]*\)", r"\1", text)
    text = text.replace("`", "")
    text = text.lower()
    kept: list[str] = []
    for ch in text:
        if ch.isalnum() or ch in ("-", "_", " "):
            kept.append(ch)
        elif unicodedata.category(ch).startswith("M"):
            # 保留组合音标（某些语言标题会用到）
            kept.append(ch)
        # 其余标点、符号、emoji 一律丢掉
    return "".join(kept).replace(" ", "-")


def slugs_of(path: Path, cache: dict[Path, set[str]]) -> set[str]:
    if path in cache:
        return cache[path]
    slugs: set[str] = set()
    seen: dict[str, int] = {}
    text, lines = read_lines(path)
    for _lineno, line in lines:
        m = ATX_HEADING.match(line)
        if not m:
            continue
        raw = re.sub(r"\s+#+\s*$", "", m.group(2))
        base = github_slug(raw)
        if not base:
            continue
        if base in seen:
            seen[base] += 1
            slugs.add(f"{base}-{seen[base]}")
        else:
            seen[base] = 0
            slugs.add(base)
    # 手写 HTML 锚点也算数（<a id="x"> / <a name="x">）
    for m in HTML_ANCHOR.finditer(text):
        slugs.add(m.group(1))
    cache[path] = slugs
    return slugs


def _split_target(inner: str) -> str:
    inner = inner.strip()
    if inner.startswith("<") and inner.endswith(">"):
        return inner[1:-1].strip()
    # `path "title"`：取第一个非空白片段
    m = re.match(r"^(\S+)", inner)
    return m.group(1) if m else inner


def links_in(lines: list[tuple[int, str]]) -> list[tuple[int, str]]:
    found: list[tuple[int, str]] = []

    def add(lineno: int, target: str) -> None:
        if target and (lineno, target) not in found:
            found.append((lineno, target))

    for lineno, line in lines:
        if not line:
            continue
        # 图片先单独登记（检查文件是否存在），再从行里抹掉，
        # 否则 `[![alt](img)](target)` 这种嵌套写法会漏掉外层链接。
        for m in IMAGE_LINK.finditer(line):
            add(lineno, _split_target(m.group(2)))
        stripped = IMAGE_LINK.sub(lambda m: m.group(1) or " ", line)
        for m in INLINE_LINK.finditer(stripped):
            add(lineno, _split_target(m.group(3)))
        m = REF_DEF.match(line)
        if m:
            add(lineno, m.group(2))
    return found


def resolve_target(root: Path, md_path: Path, target: str) -> tuple[Path | None, str]:
    """把链接拆成（目标路径, 锚点）。外部链接返回 (None, "")。"""
    lowered = target.lower()
    if lowered.startswith(EXTERNAL_SCHEMES) or lowered.startswith("#"):
        return None, ""
    if "://" in target and not lowered.startswith("/"):
        # 未列出的 scheme（如 ssh://），不属于仓库内文档链接
        return None, ""
    path_part, sep, anchor = target.partition("#")
    path_part = path_part.split("?", 1)[0]
    if not path_part:
        return md_path, anchor if sep else ""
    decoded = unquote(path_part)
    if decoded.startswith("/"):
        dest = root / decoded.lstrip("/")
    else:
        dest = md_path.parent / decoded
    return Path(os.path.normpath(str(dest))), anchor if sep else ""


def _exists_exact(path: Path, root: Path) -> bool:
    """大小写敏感的存在性判断。

    macOS 默认文件系统不区分大小写，`docs/decisions.md` 会「存在」但推到
    Linux CI 上就是 404。逐段对照目录项，把这种平台差异提前抓出来。
    """
    if not path.exists():
        return False
    try:
        rel = path.relative_to(root)
    except ValueError:
        return True  # 指向仓库外（`../..`），只能按本机结果放过
    current = root
    for part in rel.parts:
        try:
            names = {entry.name for entry in current.iterdir()}
        except OSError:
            return True
        if part not in names:
            return False
        current = current / part
    return True


def check(root: Path) -> tuple[int, int, list[Warning]]:
    files = iter_markdown(root)
    slug_cache: dict[Path, set[str]] = {}
    warnings: list[Warning] = []
    total_links = 0

    for md_path, rel in files:
        _text, lines = read_lines(md_path)
        for lineno, target in links_in(lines):
            total_links += 1
            if not target or target == "#":
                continue
            lowered = target.lower()
            if lowered.startswith(EXTERNAL_SCHEMES):
                continue
            # 纯锚点必须在这里判：`resolve_target` 对 `#x` 返回 (None, ...)，
            # 若先按 `dest is None` 跳过，同文件锚点就永远不会被检查——
            # 第一版正是如此，探针 `[x](#nowhere)` 一条都没报。
            if target.startswith("#"):
                if target == "#":
                    continue
                anchor = unquote(target[1:])
                if anchor.lower() in {s.lower() for s in slugs_of(md_path, slug_cache)}:
                    continue
                warnings.append((rel, lineno, target, f"本文件没有锚点 #{anchor}"))
                continue

            dest, anchor = resolve_target(root, md_path, target)
            if dest is None:
                continue  # 外部 scheme

            if not _exists_exact(dest, root):
                kind = "目录" if target.rstrip().endswith("/") else "文件"
                warnings.append((rel, lineno, target, f"相对路径目标{kind}不存在（大小写敏感）"))
                continue

            if anchor and dest.is_file() and dest.suffix.lower() == ".md":
                if unquote(anchor).lower() not in {
                    s.lower() for s in slugs_of(dest, slug_cache)
                }:
                    warnings.append((rel, lineno, target, f"目标文件里没有锚点 #{anchor}"))
            # 非 .md 目标上的 #anchor 语义由目标文件自己决定，无法离线判定，放过。

    warnings.sort(key=lambda w: (w[0], w[1], w[2]))
    return len(files), total_links, warnings


def main() -> int:
    parser = argparse.ArgumentParser(add_help=True)
    parser.add_argument("--root", default=".")
    args = parser.parse_args()
    root = Path(args.root).resolve()

    files, total_links, warnings = check(root)
    for rel, lineno, target, reason in warnings:
        print(f"{rel}:{lineno}  {target} → {reason}")
    print(f"共查 {files} 个文件，{total_links} 条链接，{len(warnings)} 条失效")
    return 1 if warnings else 0


if __name__ == "__main__":
    sys.exit(main())
