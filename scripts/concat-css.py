#!/usr/bin/env python3
"""构建时 CSS 拼接：把 67 个 @import 文件合成单份 main.css。

为什么要它：浏览器加载 main.css 后必须逐条解析 @import → 发 66 个请求 → 等响应
→ 再解析。GitHub Pages 有 HTTP/2 多路复用，不会串行等，但 66 次请求头的开销和
67 次 CSS 解析器初始化仍然可观——拼接成一份后只剩一次请求、一次解析。

源文件保持拆分（所有权与可读性不变），只有 dist 产物被拼接。

用法：
    python3 scripts/concat-css.py <style_dir> <output_file>

参数：
    style_dir: 包含 main.css 和各子目录的样式源目录
    output_file: 输出路径（通常是 dist/style/main.css）
"""

import pathlib
import re
import sys

IMPORT_RE = re.compile(r'@import\s+(?:url\()?["\']?([^"\')\s;]+)["\']?\s*\)?\s*;')


def resolve_and_concat(style_dir: pathlib.Path, entry: str = "main.css") -> str:
    """递归解析 @import 并拼接为单份 CSS 文本。

    保留注释（文件头注释是所有权标记），但去掉 @import 语句本身。
    每段前加出处注释 `/* ── from: tokens/color.css ── */`，方便调试时定位。
    """
    style_dir = style_dir.resolve()
    base = style_dir / entry
    if not base.is_file():
        sys.exit(f"找不到入口文件：{base}")

    # 为每个文件加出处标记
    seen: set[pathlib.Path] = set()
    parts: list[str] = []

    def process_with_header(path: pathlib.Path):
        if path in seen:
            return
        seen.add(path)
        text = path.read_text(encoding="utf-8")
        rel = path.relative_to(style_dir).as_posix()
        # 入口文件不加出处标记（它就是 main.css 本身）
        if rel != entry:
            parts.append(f"/* ── {rel} ── */\n")
        has_import = False
        for line in text.splitlines(keepends=True):
            m = IMPORT_RE.search(line)
            if m:
                has_import = True
                ref = m.group(1)
                target = (path.parent / ref).resolve()
                if not target.is_file():
                    print(f"  ⚠ @import 目标不存在：{target}", file=sys.stderr)
                    continue
                process_with_header(target)
            else:
                parts.append(line)
        if has_import and rel != entry:
            # 子文件之间加空行分隔（可读性）
            parts.append("\n")

    process_with_header(base)
    return "".join(parts)


def main():
    if len(sys.argv) < 3:
        print(f"用法: {sys.argv[0]} <style_dir> <output_file>", file=sys.stderr)
        sys.exit(2)

    style_dir = pathlib.Path(sys.argv[1])
    output = pathlib.Path(sys.argv[2])

    if not style_dir.is_dir():
        sys.exit(f"目录不存在：{style_dir}")

    result = resolve_and_concat(style_dir)

    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(result, encoding="utf-8")

    # 统计
    n_files = len([p for p in style_dir.rglob("*.css") if p.is_file()])
    out_size = len(result.encode("utf-8"))
    print(f"拼接完成：{n_files} 个源文件 → {output.name}（{out_size:,} 字节）")


if __name__ == "__main__":
    main()
