#!/usr/bin/env bash
# unsafe 与 lint-allow 的双向登记门禁。
#
# 为什么需要这道门禁：`clippy -- -D warnings` 与「零 unsafe」听上去是硬约束，
# 但只要有人写一行 `#[allow(clippy::too_many_arguments)]` 或一段 `unsafe {}`，
# 约束就出现了没人知道的例外。例外本身不一定是错，凭空出现的例外才是问题的源头——
# 下一个人照着抄，门禁就退化成形式。这道门禁把每个例外钉在登记表上：
# 新增未登记 → 红；登记了但源码已删 → 也红（否则表会变成「历史上曾经允许过」的垃圾场）。
#
# 扫什么：
#   crates/ 下所有 .rs 文件。
#   unsafe：整行出现独立单词 `unsafe`（块 / fn / impl / trait / extern 都算）。
#   allow ：整行出现 `#[allow(...)]` 或 `#![allow(...)]`。
#   以 `//` 开头的整行注释不参与匹配（避免文档里提到 unsafe 就被要求登记）；
#   但代码行里的行尾注释和字符串字面量仍会被匹配——宁可多登记一次，不漏。
#
# 登记表格式（scripts/unsafe-allow-registry.txt，制表符分隔）：
#   crates/<路径>:<去首尾空白的源码行><TAB><三问理由>
#
# 「理由」不是一句话，是三个必须回答的问题（顺序固定、各出现一次）：
#   必须例外:<为什么这段代码不能写成安全形式>
#   拿掉会怎样:<删掉这条例外或这段代码会发生什么>
#   安全前提:<在什么前提下它成立，谁负责保证>
# 理由只写「待接线」的时候，审查恰好停在最需要人判断的地方：下一个人仍然不知道拿掉
# 它会付出什么代价、它在什么条件下才成立。只数长度拦得住「没写」，拦不住
# 「写得像理由」——三问把「看起来写了」推到「确实答了」。
#
# 用法：
#   ./scripts/check-unsafe.sh              # 只报「N 条已登记」与是否红
#   ./scripts/check-unsafe.sh --verbose    # 逐条列出 路径 / 内容 / 理由
#   ./scripts/check-unsafe.sh --selftest   # 在临时目录造假源码树，先证明检查器会红
#   ./scripts/check-unsafe.sh --root DIR   # 指定仓库根（自测用）
# 退出码：0 = 登记与源码一一对应；1 = 有未登记 / 过期 / 理由不合格（太短或三问不全）；
#         2 = 输入格式坏了。
set -euo pipefail
. "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/lib/py.sh"

SELF="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/$(basename "${BASH_SOURCE[0]}")"
DEFAULT_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export SELF DEFAULT_ROOT

exec python3 - "$@" <<'PY'
from __future__ import annotations

import argparse
import os
import re
import subprocess
import sys
import tempfile
from collections import Counter
from pathlib import Path

SCAN_DIR = "crates"
REGISTRY_REL = "scripts/unsafe-allow-registry.txt"

# 以 `//` 开头的整行注释跳过；其余行按构造特征匹配。
UNSAFE_RE = re.compile(r"\bunsafe\b")
ALLOW_RE = re.compile(r"#!?\[allow\b")

# 理由的最短长度（去掉空白后的字符数），与 scripts/check-mutants.py 的
# MIN_REASON_CHARS 对齐：拦得住「没写」和复制粘贴，拦不住「写得烂」——
# 但那已经需要人读了，脚本只负责强制把话写出来。
MIN_REASON_CHARS = 12

# 三问骨架：顺序固定，各出现一次，每问至少 SECTION_MIN_CHARS 个非空白字符。
# 顺序固定是为了让登记表能被扫读；出现两次几乎一定是复制粘贴后漏改了后半段。
# 标记用半角冒号：`check-style` 只扫 docs/*.md 的中文标点，这里不归它管，
# 而半角冒号在源码、配置、命令行里都不会因输入法切换而变成另一个字符。
SECTIONS: tuple[tuple[str, str], ...] = (
    ("必须例外", "为什么这段代码不能写成安全形式"),
    ("拿掉会怎样", "删掉这条例外或这段代码会发生什么"),
    ("安全前提", "在什么前提下它成立，谁负责保证"),
)
SECTION_MIN_CHARS = 8


class BadInput(Exception):
    """登记表格式坏了：是输入问题，不是库存问题。"""


def strip_line(raw: str) -> str:
    return raw.strip()


def is_comment_only(stripped: str) -> bool:
    return stripped.startswith("//")


def scan_sources(root: Path) -> list[tuple[str, int, str, str]]:
    """返回 [(相对路径, 行号, 去空白内容, 类别)]。"""
    hits: list[tuple[str, int, str, str]] = []
    base = root / SCAN_DIR
    if not base.is_dir():
        raise BadInput(f"找不到扫描目录：{base}")
    for path in sorted(base.rglob("*.rs")):
        if "target" in path.parts:
            continue
        rel = path.relative_to(root).as_posix()
        try:
            lines = path.read_text(encoding="utf-8").splitlines()
        except UnicodeDecodeError as exc:
            raise BadInput(f"{rel}: 不是 UTF-8 文本（{exc}）") from exc
        for lineno, raw in enumerate(lines, start=1):
            text = strip_line(raw)
            if not text or is_comment_only(text):
                continue
            if UNSAFE_RE.search(text):
                hits.append((rel, lineno, text, "unsafe"))
            elif ALLOW_RE.search(text):
                hits.append((rel, lineno, text, "allow"))
    return hits


def parse_registry(root: Path) -> list[tuple[str, str, str, int]]:
    """返回 [(相对路径, 内容, 理由, 行号)]。"""
    path = root / REGISTRY_REL
    if not path.is_file():
        raise BadInput(f"找不到登记表：{path}")
    entries: list[tuple[str, str, str, int]] = []
    for lineno, raw in enumerate(path.read_text(encoding="utf-8").splitlines(), start=1):
        if not raw.strip() or raw.lstrip().startswith("#"):
            continue
        if "\t" not in raw:
            raise BadInput(f"{REGISTRY_REL}:{lineno}: 缺少制表符（应为 路径:内容<TAB>理由）")
        left, reason = raw.split("\t", 1)
        if ":" not in left:
            raise BadInput(f"{REGISTRY_REL}:{lineno}: 缺少「路径:内容」分隔的冒号")
        rel, content = left.split(":", 1)
        entries.append((rel.strip(), strip_line(content), reason.strip(), lineno))
    return entries


def key(rel: str, content: str) -> tuple[str, str]:
    return (rel, content)


def review_reason(reason: str) -> list[str]:
    """理由是否把三问都答了。返回问题列表（空表 = 合格）。

    先判「各出现一次」，再判顺序，最后才判每问的长度：位置都不齐的时候
    再报长度，只会让人一次改三处、每改一处又冒出新的红。
    """
    markers = [f"{label}:" for label, _ in SECTIONS]
    positions: list[int] = []
    problems: list[str] = []

    for (label, hint), marker in zip(SECTIONS, markers):
        hits = [i for i in range(len(reason)) if reason.startswith(marker, i)]
        if not hits:
            problems.append(f"缺少「{marker}」——{hint}")
            positions.append(-1)
            continue
        if len(hits) > 1:
            problems.append(f"「{marker}」出现 {len(hits)} 次——复制粘贴时漏改了后半段？")
        positions.append(hits[0])

    if problems:
        return problems
    if positions != sorted(positions):
        return [f"三问顺序不对，应为 {' → '.join(markers)}"]

    for idx, ((_, _hint), start) in enumerate(zip(SECTIONS, positions)):
        body_start = start + len(markers[idx])
        body_end = positions[idx + 1] if idx + 1 < len(positions) else len(reason)
        chars = len(re.sub(r"\s", "", reason[body_start:body_end]))
        if chars < SECTION_MIN_CHARS:
            problems.append(
                f"「{markers[idx]}」只答了 {chars} 个字符，至少 {SECTION_MIN_CHARS} 个"
            )
    return problems


def check(root: Path) -> tuple[list[str], list[tuple[str, str, str]], list[tuple[str, int, str, str]]]:
    """返回 (问题列表, 已登记明细, 未登记明细)。"""
    sources = scan_sources(root)
    entries = parse_registry(root)
    problems: list[str] = []

    source_counts: Counter[tuple[str, str]] = Counter(key(rel, text) for rel, _, text, _ in sources)
    registry_counts: Counter[tuple[str, str]] = Counter(key(rel, content) for rel, content, _, _ in entries)

    unregistered: list[tuple[str, int, str, str]] = []
    for rel, lineno, text, kind in sources:
        k = key(rel, text)
        if registry_counts[k] <= 0:
            unregistered.append((rel, lineno, text, kind))
        else:
            registry_counts[k] -= 1  # 按出现次数消耗，重复行必须登记重复次

    expired = [k for k, n in registry_counts.items() if n > 0]

    for rel, content, reason, lineno in entries:
        chars = len(re.sub(r"\s", "", reason))
        if chars < MIN_REASON_CHARS:
            problems.append(
                f"{REGISTRY_REL}:{lineno}: 理由太短（{chars} < {MIN_REASON_CHARS}）：{content}"
            )
            continue  # 太短时不再报三问：一次只让人改一层
        for problem in review_reason(reason):
            problems.append(f"{REGISTRY_REL}:{lineno}: {problem}：{content}")

    for rel, lineno, text, kind in unregistered:
        problems.append(f"未登记 {kind}：{rel}:{lineno}: {text}")
    for rel, content in expired:
        problems.append(f"登记已过期（源码里已不存在）：{rel}: {content}")

    registered = [(rel, content, reason) for rel, content, reason, _ in entries]
    return problems, registered, unregistered


def self_test() -> int:
    """在临时目录造假源码树，验证红/绿两个方向。绝不读真实源码。"""
    script = os.environ.get("SELF")
    if not script:
        print("自测失败：缺少 SELF 环境变量", file=sys.stderr)
        return 2

    def run(root: Path) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            ["bash", script, "--root", str(root)],
            capture_output=True,
            text=True,
            env=os.environ.copy(),
        )

    def write(root: Path, rel: str, body: str) -> None:
        p = root / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(body, encoding="utf-8")

    failures: list[str] = []

    # 场景 1：源码有 unsafe + allow，登记表为空 → 必须红。
    with tempfile.TemporaryDirectory() as td:
        root = Path(td)
        write(root, "crates/demo/src/lib.rs",
              "pub fn f(p: *const u8) -> u8 {\n"
              "    unsafe { *p }\n"
              "}\n"
              "#[allow(dead_code)]\n"
              "fn g() {}\n")
        write(root, REGISTRY_REL, "# 空表\n")
        r = run(root)
        if r.returncode != 1:
            failures.append(f"场景1（应红）退出码={r.returncode}，期望 1\n{r.stdout}{r.stderr}")

    # 场景 2：两条都登记且三问答全 → 必须绿。
    with tempfile.TemporaryDirectory() as td:
        root = Path(td)
        write(root, "crates/demo/src/lib.rs",
              "pub fn f(p: *const u8) -> u8 {\n"
              "    unsafe { *p }\n"
              "}\n"
              "#[allow(dead_code)]\n"
              "fn g() {}\n")
        write(root, REGISTRY_REL,
              "crates/demo/src/lib.rs:unsafe { *p }\t"
              "必须例外:FFI 边界解引用裸指针，安全形式表达不了调用方的前置条件  "
              "拿掉会怎样:调用方要在每个调用点重写同一段判空，重复且更容易漏  "
              "安全前提:入参已由调用方按契约判空，审查时逐条核对\n"
              "crates/demo/src/lib.rs:#[allow(dead_code)]\t"
              "必须例外:接线前的公开辅助函数还没有运行时调用方  "
              "拿掉会怎样:clippy 判死代码，要么删掉 API 要么到处补零散豁免  "
              "安全前提:函数是纯判定、只被单测调用，接线任务合并时删掉本行\n")
        r = run(root)
        if r.returncode != 0:
            failures.append(f"场景2（应绿）退出码={r.returncode}，期望 0\n{r.stdout}{r.stderr}")

    # 场景 3：登记表里有源码已删的条目 → 必须红（防陈年垃圾）。
    with tempfile.TemporaryDirectory() as td:
        root = Path(td)
        write(root, "crates/demo/src/lib.rs", "pub fn f() {}\n")
        write(root, REGISTRY_REL,
              "crates/demo/src/gone.rs:unsafe { x }\t"
              "必须例外:这条登记对应的源码已经删除，留着会让人以为它还在  "
              "拿掉会怎样:登记表会积成「历史上曾经允许过」的垃圾场  "
              "安全前提:check-unsafe 每次比对源码与登记表时把它清掉\n")
        r = run(root)
        if r.returncode != 1:
            failures.append(f"场景3（过期条目应红）退出码={r.returncode}，期望 1\n{r.stdout}{r.stderr}")

    # 场景 4：理由过短 → 必须红（「重要」等于没写）。
    with tempfile.TemporaryDirectory() as td:
        root = Path(td)
        write(root, "crates/demo/src/lib.rs", "#[allow(dead_code)]\nfn g() {}\n")
        write(root, REGISTRY_REL,
              "crates/demo/src/lib.rs:#[allow(dead_code)]\t重要\n")
        r = run(root)
        if r.returncode != 1:
            failures.append(f"场景4（短理由应红）退出码={r.returncode}，期望 1\n{r.stdout}{r.stderr}")

    # 场景 5：同一行内容出现两次但只登记一次 → 必须红（按出现次数比对）。
    with tempfile.TemporaryDirectory() as td:
        root = Path(td)
        write(root, "crates/demo/src/lib.rs",
              "#[allow(dead_code)]\nfn a() {}\n#[allow(dead_code)]\nfn b() {}\n")
        write(root, REGISTRY_REL,
              "crates/demo/src/lib.rs:#[allow(dead_code)]\t"
              "必须例外:同一个 lint 例外被两个函数共用，登记一次只覆盖一次  "
              "拿掉会怎样:第二个函数会以未登记条目出现，门禁照样红  "
              "安全前提:按出现次数逐条登记，这里故意少写一条给门禁抓\n")
        r = run(root)
        if r.returncode != 1:
            failures.append(f"场景5（重复行只登记一次应红）退出码={r.returncode}，期望 1\n{r.stdout}{r.stderr}")

    # 场景 6：理由够长但只答了一问 → 必须红（旧的「够长就行」在这里失守）。
    with tempfile.TemporaryDirectory() as td:
        root = Path(td)
        write(root, "crates/demo/src/lib.rs", "#[allow(dead_code)]\nfn g() {}\n")
        write(root, REGISTRY_REL,
              "crates/demo/src/lib.rs:#[allow(dead_code)]\t"
              "必须例外:这段代码没有安全的等价写法，只能保留例外本身\n")
        r = run(root)
        if r.returncode != 1:
            failures.append(f"场景6（三问缺两问应红）退出码={r.returncode}，期望 1\n{r.stdout}{r.stderr}")

    # 场景 7：三问都在，但有一问答得太短 → 必须红（答了不等于答对）。
    with tempfile.TemporaryDirectory() as td:
        root = Path(td)
        write(root, "crates/demo/src/lib.rs", "#[allow(dead_code)]\nfn g() {}\n")
        write(root, REGISTRY_REL,
              "crates/demo/src/lib.rs:#[allow(dead_code)]\t"
              "必须例外:这段代码只能保留例外写法  "
              "拿掉会怎样:编译会失败  "
              "安全前提:审查时逐条核对并留下记录\n")
        r = run(root)
        if r.returncode != 1:
            failures.append(f"场景7（某问太短应红）退出码={r.returncode}，期望 1\n{r.stdout}{r.stderr}")

    # 场景 8：同一问出现两次 → 必须红（复制粘贴后漏改了后半段）。
    with tempfile.TemporaryDirectory() as td:
        root = Path(td)
        write(root, "crates/demo/src/lib.rs", "#[allow(dead_code)]\nfn g() {}\n")
        write(root, REGISTRY_REL,
              "crates/demo/src/lib.rs:#[allow(dead_code)]\t"
              "必须例外:这段代码只能保留例外写法  "
              "拿掉会怎样:编译会失败并被迫删掉 API  "
              "安全前提:审查时逐条核对  "
              "拿掉会怎样:复制粘贴时漏改了后半段\n")
        r = run(root)
        if r.returncode != 1:
            failures.append(f"场景8（同一问重复应红）退出码={r.returncode}，期望 1\n{r.stdout}{r.stderr}")

    if failures:
        print("[x] 自测失败：")
        for f in failures:
            print("  - " + f.replace("\n", "\n    "))
        return 1
    print("[ok] 自测通过：未登记会红、三问答全会绿、过期会红、理由太短会红、"
          "重复行漏登会红、三问缺一 / 某问太短 / 某问重复会红")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description="unsafe / allow 双向登记门禁")
    parser.add_argument("--root", default=os.environ.get("DEFAULT_ROOT", "."))
    parser.add_argument("--verbose", action="store_true", help="逐条列出已登记条目")
    parser.add_argument("--selftest", action="store_true", help="在临时目录自测，不碰真实源码")
    args = parser.parse_args()

    if args.selftest:
        return self_test()

    root = Path(args.root).resolve()
    try:
        problems, registered, unregistered = check(root)
    except BadInput as exc:
        print(f"[x] 输入错误：{exc}", file=sys.stderr)
        return 2

    if args.verbose:
        if registered:
            print("已登记条目：")
            for rel, content, reason in registered:
                print(f"  {rel}: {content}")
                print(f"      理由：{reason}")
        else:
            print("已登记条目：无")

    unsafe_n = sum(1 for r, c, _ in registered if UNSAFE_RE.search(c))
    allow_n = len(registered) - unsafe_n
    print(f"{len(registered)} 条已登记（unsafe {unsafe_n} / allow {allow_n}）；"
          f"源码未登记 {len(unregistered)} 条。")

    if problems:
        print("[x] 门禁红：")
        for p in problems:
            print("  - " + p)
        return 1

    print("[ok] 登记表与源码一一对应。")
    return 0


if __name__ == "__main__":
    sys.exit(main())
PY
