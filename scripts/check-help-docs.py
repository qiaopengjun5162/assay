#!/usr/bin/env python3
"""帮助文本与文档一致性门禁。

只守一个方向：**文档里让人敲的选项，CLI 里必须真的有**。
演示时按文档抄一条命令却报 `unexpected argument`，比文档缺一个可选参数坏得多。

反方向（CLI 有、文档没提）只打印提示，不计错：新参数先上代码、后补文档
是常态，把那个方向也判红只会逼人把 `--help` 抄一遍，文档反而更不可读。

提取来源：
  - `target/release/assay --help` 与每个子命令的 `--help`；二进制不存在时
    退化为 `cargo run -q -p assay -- ...`（允许编译）。
  - `README.md`、`docs/USER_GUIDE_ZH.md`（代码块与散文都扫）。

退出码：0 = 一致；1 = 文档提到 CLI 不存在的选项；2 = 文档缺失 / 帮助跑不起来。
"""

from __future__ import annotations

import argparse
import os
import re
import subprocess
import sys
from pathlib import Path

#: 长选项：以字母开头，避免把 `---`、`--`、`-->` 之类的排版符号当成选项。
OPTION = re.compile(r"(?<![\w-])--[A-Za-z][A-Za-z0-9_-]*")

#: 顶层帮助里的子命令行：两个空格缩进 + 小写命令名 + 至少两个空格 + 描述。
COMMAND_LINE = re.compile(r"^\s{2}([a-z][a-z0-9-]+)\s{2,}\S")

#: 需要与 CLI 对齐的文档。
DOCS = ("README.md", "docs/USER_GUIDE_ZH.md")

#: 一行是不是在**调用 assay**。第一版只按「有没有 --flag」扫，结果把
#: `cargo build --release`、`cargo install trunk --locked`、
#: `git rev-parse --short HEAD` 全当成了 CLI 漂移——4 条全是误报。
#: 只有这一行的命令词是 assay 时，行上的 `--flag` 才是 assay 的选项。
INVOCATION = re.compile(
    r"^\s*(?:\$\s+|>\s+|!\s+)?(?:\S*?/)?assay(?=\s|$)"
)

#: `cargo run -q -p assay -- check --id X` 这种写法也算调用 assay。
CARGO_RUN = re.compile(r"^\s*cargo\s+run\b.*\s--\s+assay\b")


def find_binary(root: Path) -> Path | None:
    """优先用已构建的 release 二进制；没有就让 cargo 现编。"""
    candidate = root / "target" / "release" / "assay"
    if candidate.is_file() and os.access(candidate, os.X_OK):
        return candidate
    return None


def run_help(binary: Path | None, root: Path, *args: str) -> str:
    """跑一次 `--help`，返回 stdout+stderr。帮助自身失败是环境问题（退出 2）。"""
    if binary is not None:
        cmd = [str(binary), *args]
    else:
        cmd = ["cargo", "run", "-q", "-p", "assay", "--", *args]
    completed = subprocess.run(cmd, cwd=root, capture_output=True, text=True)
    if completed.returncode != 0:
        raise RuntimeError(
            f"`{' '.join(cmd)}` 退出码 {completed.returncode}：\n"
            f"{completed.stderr.strip()}"
        )
    # clap 的 help 走 stdout；个别版本把错误提示写 stderr，合并更稳。
    return completed.stdout + completed.stderr


def subcommands(top_help: str) -> list[str]:
    """从顶层帮助的 Commands 段提取子命令名。"""
    names: list[str] = []
    in_commands = False
    for line in top_help.splitlines():
        if line.strip() == "Commands:":
            in_commands = True
            continue
        if in_commands:
            if not line.strip():
                break
            match = COMMAND_LINE.match(line)
            if match:
                names.append(match.group(1))
    return [n for n in names if n != "help"]


def is_assay_line(line: str) -> bool:
    """这一行是不是在调用 assay（而不是 cargo / git / rustup / just）。"""
    stripped = line.strip().lstrip("`").strip()
    return bool(INVOCATION.match(stripped) or CARGO_RUN.match(stripped))


def scan_doc(path: Path) -> list[tuple[int, str]]:
    """返回（行号, 选项名），只统计 assay 命令行上的选项。

    续行（行尾反斜杠）沿用上一行的判定：`assay check ...` 后面跟反斜杠的那行
    `--field-baseline <csv>` 属于同一条命令，必须一起算；而 `cargo build` 之后的续行
    的续行同理不算，否则 `--locked` 又会被误报。
    """
    hits: list[tuple[int, str]] = []
    continuing = False
    in_assay = False
    for lineno, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        if not continuing:
            in_assay = is_assay_line(line)
        if in_assay:
            for match in OPTION.finditer(line):
                hits.append((lineno, match.group(0)))
        continuing = line.rstrip().endswith("\\")
    return hits


def main() -> int:
    parser = argparse.ArgumentParser(add_help=True)
    parser.add_argument(
        "--root",
        default=None,
        help="仓库根，默认取脚本上一级目录",
    )
    parser.add_argument(
        "--verbose",
        action="store_true",
        help="把「CLI 有但文档未提」的选项全部列出（默认只列前 8 个）",
    )
    args = parser.parse_args()
    root = Path(args.root).resolve() if args.root else Path(__file__).resolve().parents[1]

    try:
        binary = find_binary(root)
        top_help = run_help(binary, root, "--help")
        commands = subcommands(top_help)
        cli_options = set(OPTION.findall(top_help))
        for cmd in commands:
            cli_options |= set(OPTION.findall(run_help(binary, root, cmd, "--help")))
    except RuntimeError as exc:
        print(f"无法读取 CLI 帮助：{exc}", file=sys.stderr)
        return 2

    doc_hits: list[tuple[str, int, str]] = []
    for rel in DOCS:
        path = root / rel
        if not path.exists():
            print(f"缺少文档：{rel}", file=sys.stderr)
            return 2
        for lineno, opt in scan_doc(path):
            doc_hits.append((rel, lineno, opt))

    doc_options = {opt for _, _, opt in doc_hits}
    broken = sorted(doc_options - cli_options)

    for rel, lineno, opt in doc_hits:
        if opt in broken:
            print(f"{rel}:{lineno}  {opt}  在 CLI 里不存在")

    cli_only = sorted(cli_options - doc_options)
    if cli_only:
        # 只报个数 + 前几个：每次 just check 刷 32 个参数名，人就不看了。
        # 要看全量用 `--verbose`。这个方向本来就不判红，噪声只会让门禁被忽略。
        shown = " ".join(cli_only[:8])
        more = "" if len(cli_only) <= 8 else f" …（共 {len(cli_only)} 个，--verbose 看全量）"
        print(f"提示（不计错）：CLI 有但文档未提 {len(cli_only)} 个：{shown}{more}")
        if args.verbose:
            print("  " + " ".join(cli_only))

    print(
        f"CLI 选项 {len(cli_options)} 个，文档提到 {len(doc_options)} 个，"
        f"失效 {len(broken)} 个"
    )
    return 1 if broken else 0


if __name__ == "__main__":
    sys.exit(main())
