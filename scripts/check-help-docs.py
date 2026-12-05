#!/usr/bin/env python3
"""帮助文本与文档一致性门禁。

守三个方向，各有一条真实破法（`--selftest` 会逐条造一遍）：

1. **文档教了不存在的选项** → 红。
   演示时按文档抄一条命令却报 `unexpected argument`，比文档缺一个可选参数坏得多。

2. **文档教了不存在的子命令** → 红。
   `assay report-one` 改名成 `assay report` 之后，文档里那行示例会静默失效；
   选项名错了至少还有 clap 兜着，子命令名错了往往只剩一句「没找到命令」。

3. **CLI 有子命令、文档一次都没提** → 红。
   这是反方向里唯一值得判红的一格：子命令是**入口**，不是可选项。
   一个新入口没人知道，等于没做。选项级的反方向（CLI 有参数、文档没提）
   仍只提示不计错——那会逼人把 `--help` 抄一遍，文档反而更不可读。

提取来源：
  - `target/release/assay --help` 与每个子命令的 `--help`；二进制不存在时
    退化为 `cargo run -q -p assay -- ...`（允许编译）。
  - `README.md`、`docs/USER_GUIDE_ZH.md`（代码块与散文都扫）。

退出码：0 = 一致；1 = 有漂移；2 = 文档缺失 / 帮助跑不起来（环境问题，不给结论）。
"""

from __future__ import annotations

import argparse
import os
import re
import subprocess
import sys
import tempfile
from dataclasses import dataclass, field
from pathlib import Path

#: 长选项：以字母开头，避免把 `---`、`--`、`-->` 之类的排版符号当成选项。
OPTION = re.compile(r"(?<![\w-])--[A-Za-z][A-Za-z0-9_-]*")

#: 顶层帮助里的子命令行：两个空格缩进 + 小写命令名 + 至少两个空格 + 描述。
COMMAND_LINE = re.compile(r"^\s{2}([a-z][a-z0-9-]+)\s{2,}\S")

#: Options 段里带值的选项：`--out <OUT>` / `-o, --out <OUT>`。
VALUED_OPTION = re.compile(r"(--[A-Za-z][A-Za-z0-9_-]*)\s+<[^>]+>")

#: 子命令候选必须是纯 ASCII 小写词。中文散文里的 `assay 会正确报「字段对不上」`
#: 也会命中 INVOCATION（assay 后面确实跟了空格），但那个词是中文，不算子命令。
SUBCOMMAND_WORD = re.compile(r"^[a-z][a-z0-9-]*$")

#: 需要与 CLI 对齐的文档。
DOCS = ("README.md", "docs/USER_GUIDE_ZH.md")

#: justfile 里的配方。README 大量用 `just tamper` / `just drift` / `just pack`
#: 这种包装入口，而不是裸 `assay <子命令>`。只看文档会把这些命令判成「没人知道」，
#: 而用户其实照 `just <名字>` 就能跑到——docstring 里那三条规则说的是「有没有入口」，
#: 所以同名配方也算覆盖。`_` 开头的是内部配方，用户碰不到，不算。
#:
#: 配方可以带参数（`reports n="100":`），所以名字和冒号之间允许别的字符；
#: `:=` 是赋值（`set shell := [...]`），靠「冒号后必须到行尾/注释」排除。
RECIPE = re.compile(r"^([a-z][a-z0-9-]*)(?:[^:\n]*):(?:\s*#.*)?$", re.MULTILINE)

#: 文档里裸写的复合命令名（`check-proofs`、`verify-bundle`）。
#: 退出码表里就是这么写的：「`verify-evidence` / `verify-reports` / `check-proofs`
#: 发现不一致」——没有 `assay` 前缀，但读者确实看到了这个命令。
#: 只认**带连字符**的词：`report`、`check`、`history` 这些是普通英文单词，
#: 按裸词统计会把整篇散文都算成「提到了子命令」。
COMPOUND = re.compile(r"(?<![\w-])([a-z][a-z0-9]*-[a-z][a-z0-9-]*)(?![\w-])")

#: 一行是不是在**调用 assay**。第一版只按「有没有 --flag」扫，结果把
#: `cargo build --release`、`cargo install trunk --locked`、
#: `git rev-parse --short HEAD` 全当成了 CLI 漂移——4 条全是误报。
#: 只有这一行的命令词是 assay 时，行上的 `--flag` 才是 assay 的选项。
INVOCATION = re.compile(r"^\s*(?:\$\s+|>\s+|!\s+)?(?:\S*?/)?assay(?=\s|$)")

#: `cargo run -q -p assay -- check --id X` 这种写法也算调用 assay。
#: 旧版写的是 `.*\s--\s+assay`，而真实写法是 `-p assay -- <子命令>`，
#: 那条规则从没匹配上过（一个哑规则比没有更坏：它让人以为覆盖到了）。
CARGO_RUN = re.compile(r"cargo\s+run\b.*?\s(?:-p|--package)\s+assay\s+--\s+")

#: 任意位置的 `assay` 词。子命令判定用**宽**扫描：散文里
#: 「用 `assay serve --dir ...` 起个静态服务」也算提到了 serve，
#: 只有行首代码行才算的话，大部分命令会被误判成「文档没提」。
#: 选项判定仍用窄扫描（INVOCATION），因为 `cargo build --release`
#: 那种误报的代价更高。
#:
#: `(?![-\w])` 挡的是产物名：`assay-audit-2026-11-18.tar.gz` 里的 `assay`
#: 不是命令调用。少了这一条，那种写法后面的第一个小写词（示例里是 `gpg`）
#: 会被当成子命令——一次假红，而且只在加了 `.asc` 后缀之后才冒出来。
ASSAY_WORD = re.compile(r"(?<![\w-])assay\b(?![-\w])")

#: 文档里 `assay` 之后紧跟这些东西时，不是一条可执行示例（是一条说明）。
NOT_A_COMMAND = {"--help", "-h", "--version", "-V"}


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
    """从顶层帮助的 Commands 段提取子命令名（`help` 不算）。"""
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


def valued_options(top_help: str) -> set[str]:
    """顶层带值的选项（`--out <OUT>`）。

    用来在文档行里「跳过选项的值」：`assay --out out-mine audit` 的第一个非选项
    token 是 `out-mine`（值是产物目录），不能把它当成子命令。写死一张表会随
    `main.rs` 加全局参数而失效，所以从帮助里现读。
    """
    return set(VALUED_OPTION.findall(top_help))


def is_assay_line(line: str) -> bool:
    """这一行是不是在调用 assay（而不是 cargo / git / rustup / just）。"""
    stripped = line.strip().lstrip("`").strip()
    return bool(INVOCATION.match(stripped) or CARGO_RUN.search(stripped))


def first_word(segment: str, valued: set[str]) -> str | None:
    """取一段命令文本里的第一个「非选项」词，即子命令位置。

    跳过开头的选项：带值的选项连它的值一起跳过（`--out out-mine audit` → audit），
    `--flag` 形式的布尔项只跳自己。不是纯 ASCII 小写的词（中文散文、`<占位符>`）
    直接判为「没有子命令」——`assay 会正确报「字段对不上」` 不该被当成命令。
    """
    # `assay check --source a | assay report` 这种用竖线写两条命令的散文，
    # 分词时不能把 `|` 粘在词上。
    tokens = segment.replace("|", " ").split()
    index = 0
    while index < len(tokens):
        token = tokens[index]
        if token.startswith("-"):
            index += 2 if token in valued else 1
            continue
        word = token.strip("`'\"").rstrip(",.;:）)")
        if SUBCOMMAND_WORD.match(word):
            return word
        return None
    return None


def doc_subcommands(line: str, valued: set[str], known: set[str]) -> list[str]:
    """一条文档行上出现的子命令（可能不止一个）。

    一行里凡是有 `assay` 就切一段出来判一次：`先跑 assay check 再跑 assay report`
    两个都算提到；`cargo run -q -p assay -- beta` 也算一处。
    另外把裸写的**复合**命令名（`check-proofs`）也算上，但只认 CLI 真的有的名字——
    不查 `known` 的话，`human-in-the-loop` 这种普通连字符词会被当成子命令。
    """
    segments = [line[m.end() :] for m in CARGO_RUN.finditer(line)]
    segments += [line[m.end() :] for m in ASSAY_WORD.finditer(line)]
    found: list[str] = []
    for segment in segments:
        sub = first_word(segment, valued)
        if sub and sub not in NOT_A_COMMAND and sub not in found:
            found.append(sub)
    for match in COMPOUND.finditer(line):
        sub = match.group(1)
        if sub in known and sub not in found:
            found.append(sub)
    return found


def scan_lines(
    lines: list[str], valued: set[str], known: set[str]
) -> tuple[list[tuple[int, str]], list[tuple[int, str]]]:
    """返回（行号, 选项）与（行号, 子命令）两份清单。

    选项只认 assay 命令行（窄扫描）；子命令认任意位置的 `assay <word>`（宽扫描）。
    续行（行尾反斜杠）沿用上一行的判定：`assay check ...` 后面跟反斜杠的那行
    `--field-baseline <csv>` 属于同一条命令，必须一起算；而 `cargo build` 之后的
    续行同理不算，否则 `--locked` 又会被误报。
    """
    options: list[tuple[int, str]] = []
    commands: list[tuple[int, str]] = []
    continuing = False
    in_assay = False
    for lineno, line in enumerate(lines, 1):
        if not continuing:
            in_assay = is_assay_line(line)
        if in_assay:
            for match in OPTION.finditer(line):
                options.append((lineno, match.group(0)))
        for sub in doc_subcommands(line, valued, known):
            commands.append((lineno, sub))
        continuing = line.rstrip().endswith("\\")
    return options, commands


#: justfile 的两个常见写法。仓库里是 `Justfile`（大写 J），macOS 的文件系统
#: 大小写不敏感，所以本地写 `justfile` 也能读到——**Linux CI 上读不到**，
#: 配方集合会变空，`tamper`/`drift`/`pack` 全被判成「没人知道」。这个坑只在
#: 推上去之后才炸，所以这里两个名字都试。
JUSTFILE_NAMES = ("Justfile", "justfile")


def just_recipes(root: Path) -> set[str]:
    """justfile 里对外的配方名（`_` 开头与注释行不算）。"""
    for name in JUSTFILE_NAMES:
        path = root / name
        if path.is_file():
            return set(RECIPE.findall(path.read_text(encoding="utf-8")))
    return set()


def scan_doc(
    path: Path, valued: set[str], known: set[str]
) -> tuple[list[tuple[int, str]], list[tuple[int, str]]]:
    """扫一份文档，返回（行号, 选项）与（行号, 子命令）。"""
    return scan_lines(path.read_text(encoding="utf-8").splitlines(), valued, known)


def misplaced_options(
    hits: list[tuple[int, str]],
    subs_by_line: dict[int, list[str]],
    options_by_command: dict[str, set[str]],
) -> list[tuple[int, str, str]]:
    """（行号, 选项, 子命令）：CLI 里确实有这个选项，但不是**这条**子命令的。

    只查「选项在别处存在」是不够的：`--dir` 是 `serve` 的选项，写成
    `assay report-one --dir x` 照样报 `unexpected argument`，而旧版门禁会放行。
    所以按 `--help` 逐个子命令建表，用这一行上的子命令去查。

    拿不准的行不判：
      - 行上没有子命令（续行、`assay --help` 这类）；
      - 行上有多个子命令（`assay check … | assay report` 这种叙述），
        只要有一个子命令收这个选项就算过；
      - 这一行写的子命令本身不存在（已在 broken_subcommands 里报过，别报两遍）。
    """
    problems: list[tuple[int, str, str]] = []
    for lineno, option in hits:
        subs = subs_by_line.get(lineno, [])
        known_subs = [s for s in subs if s in options_by_command]
        if not subs or len(known_subs) != len(subs):
            continue
        if any(option in options_by_command[s] for s in known_subs):
            continue
        problems.append((lineno, option, "/".join(known_subs)))
    return problems


@dataclass
class Report:
    """四个方向的比对结果。字段名即结论，不另设布尔开关。"""

    cli_options: set[str] = field(default_factory=set)
    cli_subcommands: set[str] = field(default_factory=set)
    doc_options: set[str] = field(default_factory=set)
    doc_subcommands: set[str] = field(default_factory=set)
    just_recipes: set[str] = field(default_factory=set)
    misplaced: list[tuple[int, str, str]] = field(default_factory=list)

    @property
    def broken_options(self) -> list[str]:
        return sorted(self.doc_options - self.cli_options)

    @property
    def broken_subcommands(self) -> list[str]:
        return sorted(self.doc_subcommands - self.cli_subcommands)

    @property
    def missing_subcommands(self) -> list[str]:
        # just 配方是「另一个入口」：文档里 `just tamper` 一句同样让人找到路。
        return sorted(self.cli_subcommands - self.doc_subcommands - self.just_recipes)

    @property
    def cli_only_options(self) -> list[str]:
        return sorted(self.cli_options - self.doc_options)

    def ok(self) -> bool:
        return not (
            self.broken_options
            or self.broken_subcommands
            or self.missing_subcommands
            or self.misplaced
        )


def read_both_justfile_names() -> set[tuple[str, int]]:
    """两个文件名各造一个目录，确认都能读出配方。

    仓库里是 `Justfile`（大写 J），macOS 大小写不敏感所以在本地怎么写都能命中；
    同一个脚本上 Linux CI 只认写死的那个名字。用临时目录把两种拼写都试一遍，
    免得这个坑只在推上去之后才炸。
    """
    found: set[tuple[str, int]] = set()
    with tempfile.TemporaryDirectory() as tmp:
        # 每个名字一个独立子目录：macOS 的文件系统大小写不敏感，
        # `Justfile` 与 `justfile` 若放在同一目录里会撞成同一个 inode。
        for index, name in enumerate(JUSTFILE_NAMES):
            room = Path(tmp) / f"case{index}"
            room.mkdir()
            (room / name).write_text("alpha:\n    echo hi\n", encoding="utf-8")
            recipes = just_recipes(room)
            if recipes:
                found.add((name, len(recipes)))
    return found


def selftest() -> int:
    """在假帮助 / 假文档上把四类破法各造一遍，不碰真二进制。"""
    fake_help = """\
Usage: assay [OPTIONS] <COMMAND>

Commands:
  alpha            第一个子命令
  beta             第二个子命令
  gamma            第三个子命令，文档与 just 都没有

Options:
      --out <OUT>        产物目录
      --source <SOURCE>  数据源
  -h, --help             Print help
"""
    fake_just = """\
# alpha: 注释里的东西不是配方
beta:
    ./target/release/assay beta --out out-full

_hidden:
    ./target/release/assay beta
"""
    valued = valued_options(fake_help)
    subs = subcommands(fake_help)
    global_options = set(OPTION.findall(fake_help))
    # 假的逐子命令表：--limit 只有 alpha 收，beta 不收。
    options_by_command = {
        "": global_options,
        "alpha": global_options | {"--limit"},
        "beta": set(global_options),
        "gamma": set(global_options),
    }
    cli_options = set().union(*options_by_command.values())
    recipes = set(RECIPE.findall(fake_just))

    def check(doc: str) -> Report:
        options, commands = scan_lines(doc.splitlines(), valued, set(subs))
        subs_by_line: dict[int, list[str]] = {}
        for lineno, sub in commands:
            subs_by_line.setdefault(lineno, []).append(sub)
        return Report(
            cli_options=cli_options,
            cli_subcommands=set(subs),
            doc_options={opt for _, opt in options},
            doc_subcommands={sub for _, sub in commands},
            just_recipes=recipes,
            misplaced=misplaced_options(options, subs_by_line, options_by_command),
        )

    good = """\
```bash
./assay --out out-mine --source mydata.json alpha --limit 3
./assay beta out-mine/items.jsonl
```

> 承诺多了、实际没给， assay 会正确报「字段对不上」——中文散文不该被当成命令。
"""
    cases = [
        (
            "正例：两条真命令 + 一句中文散文，没有失效的选项或子命令",
            (check(good).broken_options, check(good).broken_subcommands),
            ([], []),
        ),
        (
            "反例：文档写了不存在的选项 --nope",
            check(good + "\n./assay alpha --nope\n").broken_options,
            ["--nope"],
        ),
        (
            "反例：文档写了不存在的子命令 gama",
            check(good + "\n./assay gama --limit 3\n").broken_subcommands,
            ["gama"],
        ),
        (
            "反例：CLI 有 gamma，文档没提、just 也没包，判缺失",
            check("./assay alpha --limit 3\n").missing_subcommands,
            ["gamma"],
        ),
        (
            "正例：`--out` 的值不会被当成子命令",
            check("./assay --out out-mine alpha\n").doc_subcommands,
            {"alpha"},
        ),
        (
            "正例：`cargo run -q -p assay --` 也认得出子命令",
            check("cargo run -q -p assay -- beta --limit 1\n").doc_subcommands,
            {"beta"},
        ),
        (
            "正例：just 里有同名配方算覆盖（beta 于是不算缺失）",
            check("./assay alpha --limit 3\n").missing_subcommands,
            ["gamma"],
        ),
        (
            "正例：注释行与 `_` 开头的内部配方都不算对外入口",
            recipes,
            {"beta"},
        ),
        (
            "反例：`--limit` 只有 alpha 收，写成 `assay beta --limit` 判错位",
            check("./assay beta --limit 3\n").misplaced,
            [(1, "--limit", "beta")],
        ),
        (
            "正例：同一个选项写在收它的子命令上，不算错位",
            check("./assay alpha --limit 3\n").misplaced,
            [],
        ),
        (
            "正例：续行上的选项不误报（那行没有 assay 词，判不了就不判）",
            check("./assay alpha \\\n  --limit 3\n").misplaced,
            [],
        ),
        (
            "正例：`Justfile` 与 `justfile` 两个名字都读得到",
            read_both_justfile_names(),
            {("Justfile", 1), ("justfile", 1)},
        ),
        (
            "正例：产物名 assay-audit-… 不算命令（后面的 gpg 也不该被子命令捡走）",
            check("产物在 `dist/assay-audit-2026-11-18.tar.gz.asc`，对方 gpg --verify a b\n").doc_subcommands,
            set(),
        ),
    ]

    failed = 0
    for title, got, want in cases:
        if got == want:
            print(f"  ✓ {title}")
        else:
            failed += 1
            print(f"  ✗ {title}\n      期望 {want!r}\n      实际 {got!r}")
    if failed:
        print(f"自测失败：{failed} 条不对")
        return 1
    print(f"自测通过：{len(cases)} 条，四类破法都会红，正例不误杀。")
    return 0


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
    parser.add_argument(
        "--selftest",
        action="store_true",
        help="在假帮助 / 假文档上验证四类破法都会红（不依赖二进制）",
    )
    args = parser.parse_args()

    if args.selftest:
        return selftest()

    root = Path(args.root).resolve() if args.root else Path(__file__).resolve().parents[1]

    try:
        binary = find_binary(root)
        top_help = run_help(binary, root, "--help")
        commands = subcommands(top_help)
        valued = valued_options(top_help)
        # 逐个子命令记一份选项表：只查「选项在 CLI 某处存在」会漏掉
        # `assay report-one --dir x` 这种「选项是真的，但不属于这条命令」的写法。
        global_options = set(OPTION.findall(top_help))
        options_by_command: dict[str, set[str]] = {"": global_options}
        for cmd in commands:
            options_by_command[cmd] = global_options | set(
                OPTION.findall(run_help(binary, root, cmd, "--help"))
            )
        cli_options = set().union(*options_by_command.values())
    except RuntimeError as exc:
        print(f"无法读取 CLI 帮助：{exc}", file=sys.stderr)
        return 2

    doc_hits: list[tuple[str, int, str]] = []
    doc_commands: list[tuple[str, int, str]] = []
    misplaced: list[tuple[int, str, str]] = []
    for rel in DOCS:
        path = root / rel
        if not path.exists():
            print(f"缺少文档：{rel}", file=sys.stderr)
            return 2
        options, subs = scan_doc(path, valued, set(commands))
        subs_by_line: dict[int, list[str]] = {}
        for lineno, sub in subs:
            subs_by_line.setdefault(lineno, []).append(sub)
        doc_hits.extend((rel, lineno, opt) for lineno, opt in options)
        doc_commands.extend((rel, lineno, sub) for lineno, sub in subs)
        for lineno, opt, sub in misplaced_options(options, subs_by_line, options_by_command):
            misplaced.append((lineno, opt, sub))
            print(f"{rel}:{lineno}  {opt}  不是 `assay {sub}` 的选项（写错命令了？）")

    report = Report(
        cli_options=cli_options,
        cli_subcommands=set(commands),
        doc_options={opt for _, _, opt in doc_hits},
        doc_subcommands={sub for _, _, sub in doc_commands},
        just_recipes=just_recipes(root),
        misplaced=misplaced,
    )

    for rel, lineno, opt in doc_hits:
        if opt in report.broken_options:
            print(f"{rel}:{lineno}  {opt}  在 CLI 里不存在")
    for rel, lineno, sub in doc_commands:
        if sub in report.broken_subcommands:
            print(f"{rel}:{lineno}  assay {sub}  不是 CLI 的子命令（改名了？）")
    if report.missing_subcommands:
        shown = " ".join(report.missing_subcommands)
        print(f"CLI 子命令没在任何对外文档或 just 配方里出现过：{shown}")
        print("  在 README 或 docs/USER_GUIDE_ZH.md 里给一条能照抄的最小示例即可。")

    if report.cli_only_options:
        # 只报个数 + 前几个：每次 just check 刷 32 个参数名，人就不看了。
        # 要看全量用 `--verbose`。这个方向本来就不判红，噪声只会让门禁被忽略。
        shown = " ".join(report.cli_only_options[:8])
        more = (
            ""
            if len(report.cli_only_options) <= 8
            else f" …（共 {len(report.cli_only_options)} 个，--verbose 看全量）"
        )
        print(f"提示（不计错）：CLI 有但文档未提 {len(report.cli_only_options)} 个：{shown}{more}")
        if args.verbose:
            print("  " + " ".join(report.cli_only_options))

    print(
        f"选项：CLI {len(report.cli_options)} 个 / 文档 {len(report.doc_options)} 个 / "
        f"失效 {len(report.broken_options)} 个 / 错位 {len(report.misplaced)} 个；"
        f"子命令：CLI {len(report.cli_subcommands)} 个 / 文档 {len(report.doc_subcommands)} 个 / "
        f"多 {len(report.broken_subcommands)} 个 / 少 {len(report.missing_subcommands)} 个"
    )
    return 0 if report.ok() else 1


if __name__ == "__main__":
    sys.exit(main())
