#!/usr/bin/env python3
"""中文写作的四条数字/标点规则，机器可查。

规则全文在 `docs/WRITING_STYLE_ZH.md`，这里只做执行。四条都不是审美偏好，
每条都对应一次「同一个数被写成两种样子，人和机器都要多读一遍」的事故：

  R1 千分位    五位及以上计数用半角逗号分组：24,322（不是 24322）
  R2 单位空格  数字与英文单位之间留一个空格：8.7 MB（不是 8.7MB）；% 紧跟
  R3 中文标点  汉字后面用全角，半角只留给代码、路径、数字、英文
  R4 字间空格  汉字之间不留空格：集中在（不是「集中 在」）

R4 的边界要说清：它只报「汉字+空格+汉字」这一种形状，报出来之后**该不该删仍由人
判断**——「数据来源 浙江省」是产品真实渲染的文案、「文成 各 40+」是列举收尾、
「信息技术 数据质量评价指标」是国标正式名称，三者与真正的打散在正则眼里一模一样。
机器分不出来就不替人分，用 `style-ignore` 写明理由豁免，这也正是「机器负责验证、
人负责定义什么值得验证」的分工。

查什么 / 不查什么：
  - 代码块、行内代码、URL 不查（那里的半角是对的）。
  - 含字母的数字串不查（ID、哈希、commit），`S330000TAB...` 里的数字不是计数。
  - 表格分隔线、链接目标不查。

用法：
  python3 scripts/check-style.py            # 列全部违规，退出码 1 表示有
  python3 scripts/check-style.py --list     # 同上，但只打文件:行，不展开片段
  python3 scripts/check-style.py --selftest # 证明四条规则抓得住、且不误伤

退出码：0 = 干净；1 = 有违规；2 = 文档缺失（环境问题）。
"""

from __future__ import annotations

import argparse
import re
import sys
from dataclasses import dataclass
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

#: 要检查的文档。全仓的对外中文文档都在这里；历史记录类（DISCUSSION_LOG）
#: 也不放过——「旧文档可以随便写」正是口径漂移的起点。
DOCS = sorted((ROOT / "docs").glob("*.md")) + [ROOT / "README.md"]

#: 汉字区间。够用即可，不追求完整 Unicode 汉字表。
HAN = r"[\u4e00-\u9fff]"

#: R1：五位及以上、没有被逗号分组、前后都不是字母数字（排除 ID / 哈希 / 日期）。
#:
#: `(?!-\d)` 挡的是**标准号**：`GB/T 36344-2018` 里的 36344 是编号不是计数，
#: 自动加逗号会把它变成 `36,344-2018`——一个不存在的标准号。编号、端口、版本号
#: 都属这类「标识符」，不是数量；脚本只能挡住有固定形状的那部分，剩下的靠人看 diff。
BIG_NUMBER = re.compile(r"(?<![\w,.\-])(\d{5,})(?![\w,\-])")

#: 标准号整段，用来跳过其中的数字（见 `scan_text` 的 `inside_standard_no`）。
#:
#: 光靠 `BIG_NUMBER` 的 `(?!-\d)` 不够：它只认「编号后面紧跟 -年份」的形状，
#: `GB/T 36344 六维`（写条款号、不写年份）照样被判成没分组的计数。
STANDARD_NO = re.compile(
    r"(?:\bGB|\bDB\d{2}|\bISO|\bIEC|\bRFC)(?:\s*/\s*T)?\s*\d[\d.\-]*"
)

#: R2：数字紧跟英文单位。中文单位（条/个/天）按中文排版习惯留不留空格都行，不查。
UNIT_TIGHT = re.compile(r"(?<=\d)(ms|s|MB|GB|KB|TB|B)(?![\w])")

#: R3：汉字后紧跟半角逗号/分号/冒号/左括号，或半角右括号前是汉字。
HALF_PUNCT = re.compile(HAN + r"([,;:(])")
HALF_CLOSE = re.compile(HAN + r"\)")

#: R4：汉字之间夹了空格。中文不用空格分词，这里出现的空格多半是编辑工具在长行上
#: 断字留下的——实测同一份政策文件名在 4 个文件里空在 4 个不同位置，原文不可能这样。
#: 不匹配 `汉字 空格 数字/英文`：那是中文排版的正确做法（`640 组`、`GB/T 36344`）。
CJK_SPACE_CJK = re.compile(HAN + r" +" + HAN)

#: 行内豁免：`<!-- style-ignore: 理由 -->`。只有**这一行**豁免，且必须写理由。
#: 为什么要有这个口子：`n=19830`（数学下标）、`50218`（端口号）确实不该加千分位，
#: 而脚本没有能力判断「这是不是标识符」。硬报会逼人把整条规则关掉——那样连
#: 真正的 24322 也放过去了。让它能「写明理由地例外」，规则才活得下去。
STYLE_IGNORE = re.compile(r"<!--\s*style-ignore\s*[:：]\s*\S.*?-->")


@dataclass
class Finding:
    path: Path
    line: int
    col: int
    rule: str
    text: str
    hint: str


#: R3 自动修用的映射：中文语境里的半角 → 全角。
WIDE = {",": "，", ";": "；", ":": "：", "(": "（", ")": "）"}


def index_of(text: str, line: int, col: int) -> int:
    """（行, 列）→ 整串下标。列从 1 开始，行也从 1 开始。"""
    index = 0
    for _ in range(line - 1):
        index = text.index("\n", index) + 1
    return index + col - 1


def fix_text(text: str) -> tuple[str, int]:
    """按四条规则改写一份文档，返回（新文本, 改动处数）。

    只改**能证明无歧义**的地方：R2 在数字与单位之间插一个空格；R1 只重写纯计数
    字面量（ID / 哈希 / 代码已被 `strip_code` 排除）；R3 只换汉字后面那一个标点，
    不动括号里的内容；R4 只删两个汉字之间的空格。从后往前改，这样前面的坐标不会
    因为长度变化而失效。
    """
    findings = scan_text(text)
    changed = 0
    for line, col, rule, frag, _ in sorted(
        findings, key=lambda f: (f[0], f[1]), reverse=True
    ):
        index = index_of(text, line, col)
        if rule == "R1":
            text = text[:index] + f"{int(frag):,}" + text[index + len(frag) :]
        elif rule == "R2":
            text = text[:index] + " " + text[index:]
        elif rule == "R3":
            text = text[:index] + WIDE[text[index]] + text[index + 1 :]
        else:
            # R4：frag 就是那条间隔里的空格串，删掉即可。
            text = text[:index] + text[index + len(frag) :]
        changed += 1
    return text, changed


def strip_code(text: str, filler: str = " ") -> str:
    """把代码块与行内代码抹成等长填充，保留行号与列号。

    直接删掉会让后面的行整体前移，报错的行号就对不上了——报错行号错了，
    人就得自己在文件里再找一遍，这条门禁会很快被忽略。

    `filler` 默认是空格（R1–R3 用）。但 R4 检测的就是**空格**：若也抹成空格，
    ``汉字`code`汉字`` 会变成「汉字　　　汉字」，凭空造出一条假阳性——所以 R4 用
    `strip_code(text, "\\x00")`，代码边界变成不可匹配的哨兵，而长度不变。
    """
    out = []
    in_fence = False
    for raw in text.splitlines(keepends=True):
        if raw.lstrip().startswith("```"):
            in_fence = not in_fence
            out.append(
                filler * len(raw.rstrip("\n")) + ("\n" if raw.endswith("\n") else "")
            )
            continue
        if in_fence:
            out.append(
                filler * len(raw.rstrip("\n")) + ("\n" if raw.endswith("\n") else "")
            )
            continue
        # 行内代码：`...`，允许成对出现多次
        out.append(re.sub(r"`[^`\n]*`", lambda m: filler * len(m.group(0)), raw))
    return "".join(out)


def scan_text(text: str) -> list[tuple[int, int, str, str, str]]:
    """返回（行, 列, 规则, 片段, 建议）。不碰文件系统，自测直接用。"""
    body = strip_code(text)
    # R4 在 masked 上扫：行内代码是 \x00 而不是空格，代码边界不会伪装成字间空格。
    # masked 与 body 等长，所以 line_col 与 standard_spans 的坐标都能直接复用。
    masked = strip_code(text, "\x00")
    findings: list[tuple[int, int, str, str, str]] = []

    # 标准号里的数字是**编号**，不是计数：`GB/T 36344-2018`、`GB/T 36344 六维`
    # 都不该加千分位。`BIG_NUMBER` 的 `(?!-\d)` 只挡得住带年份的写法，
    # 挡不住「GB/T 36344 六维」这种——`--fix` 曾因此把 4 份文档里的标准号
    # 改成 `GB/T 36,344-2018`（一个不存在的标准号），所以这里按前缀整段跳过。
    standard_spans = [m.span() for m in STANDARD_NO.finditer(body)]

    def inside_standard_no(at: int) -> bool:
        return any(s <= at < e for s, e in standard_spans)

    def line_col(index: int) -> tuple[int, int]:
        line = body.count("\n", 0, index) + 1
        col = index - (body.rfind("\n", 0, index) + 1) + 1
        return line, col

    for m in BIG_NUMBER.finditer(body):
        if inside_standard_no(m.start()):
            continue
        digits = m.group(1)
        line, col = line_col(m.start())
        findings.append((line, col, "R1", digits, f"{int(digits):,}"))

    for m in UNIT_TIGHT.finditer(body):
        line, col = line_col(m.start())
        unit = m.group(1)
        findings.append((line, col, "R2", f"{unit}", f"数字与 {unit} 之间空一格"))

    for m in HALF_PUNCT.finditer(body):
        # 列号指向**标点本身**（匹配从汉字开始，所以 +1），修的时候正好替换它。
        line, col = line_col(m.start() + 1)
        findings.append((line, col, "R3", m.group(1), "换成全角"))
    for m in HALF_CLOSE.finditer(body):
        line, col = line_col(m.start() + 1)
        findings.append((line, col, "R3", ")", "换成全角）"))

    for m in CJK_SPACE_CJK.finditer(masked):
        # 列号指向**空格**本身（匹配从第一个汉字开始）；frag 是汉字间那串空格，
        # 修的时候正好整段删掉。
        gaps = m.group(0)[1:-1]
        line, col = line_col(m.start() + 1)
        findings.append((line, col, "R4", gaps, "删掉空格"))

    # 行内豁免最后过一遍：`<!-- style-ignore: 理由 -->` 只免掉它所在的那一行。
    ignored = {
        lineno
        for lineno, line in enumerate(body.splitlines(), 1)
        if STYLE_IGNORE.search(line)
    }
    if ignored:
        findings = [f for f in findings if f[0] not in ignored]

    findings.sort()
    return findings


def selftest() -> int:
    """四条规则各抓一条，几种合法写法各放过一条。"""
    good = """\
仓库里 24,322 条，8.7 MB，389 个数据集（含 500 份证据），91.2% 有样例。
`cargo build --release` 与 `S330000TAB0220210528000532` 里的数字不算计数。
提交 f1a9c3e 改了 web/data.json，端口 8080。
"""
    bad_big = "总共 24322 条数据。\n"
    bad_unit = "包体积 8.7MB，耗时 1200ms。\n"
    bad_punct = "他说:这样不对,下次改;另(见下)。\n"
    cases = [
        ("正例：三千分位、单位带空格、全角标点都不报", scan_text(good), []),
        ("R1：五位以上没分组", [f[3] for f in scan_text(bad_big)], ["24322"]),
        ("R1：四位数不要求分组", [f[3] for f in scan_text("共 1234 条。\n")], []),
        (
            # 标准号的数字是编号不是计数。这条例子的由来：`--fix` 曾把 4 份文档里的
            # `GB/T 36344-2018` 改成 `GB/T 36,344-2018`，而当时的规则只挡得住带年份的写法。
            "R1：标准号里的数字放过（写年份与写条款号两种）",
            [
                f[3]
                for f in scan_text(
                    "对齐 GB/T 36344-2018 六维；条款 GB/T 36344 03 是空白；日期按 ISO 8601。\n"
                )
            ],
            [],
        ),
        (
            "R1：但紧挨着标准号的普通计数照样报",
            [f[3] for f in scan_text("本次 36344 条。\n")],
            ["36344"],
        ),
        (
            "R2：数字紧跟英文单位（两处）",
            sorted(f[3] for f in scan_text(bad_unit)),
            ["MB", "ms"],
        ),
        ("R2：百分比紧跟不报", [f[3] for f in scan_text("覆盖率 81.53%。\n")], []),
        (
            "R3：汉字后的半角冒号/逗号/分号/左右括号各报一次",
            sorted(f[3] for f in scan_text(bad_punct)),
            sorted([":", ",", ";", "(", ")"]),
        ),
        (
            "R4：汉字间夹空格（单空格与多空格各报一次，frag 就是那串空格）",
            [f[3] for f in scan_text("集中在 一起；每项标  真实抓取。\n")],
            [" ", "  "],
        ),
        (
            "正例：行内代码两侧的空格不算字间空格",
            [f[3] for f in scan_text("用 `checked` 判断，汉字`code`汉字不算。\n")],
            [],
        ),
        (
            "正例：汉字与数字/英文之间的空格是中文排版正确写法，不报",
            [f[3] for f in scan_text("共 640 组输入，对齐 GB/T 36344 六维。\n")],
            [],
        ),
        (
            "正例：代码块里的半角标点与裸数字放过",
            [f[3] for f in scan_text("```bash\necho 24322; ls\n```\n")],
            [],
        ),
        (
            "正例：行内代码里的参数与数字放过",
            [f[3] for f in scan_text("跑 `assay check --limit 500` 即可。\n")],
            [],
        ),
        (
            "正例：style-ignore 只免掉本行，下一行照旧报",
            [
                f[3]
                for f in scan_text(
                    "端口 50218 不通<!-- style-ignore: 端口号是标识符 -->\n共 24322 条。\n"
                )
            ],
            ["24322"],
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
    print(f"自测通过：{len(cases)} 条，四条规则抓得住，代码与 ID 不误伤。")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(add_help=True)
    parser.add_argument("--list", action="store_true", help="只列文件:行，不展开片段")
    parser.add_argument(
        "--fix", action="store_true", help="就地改写无歧义的部分，然后重扫"
    )
    parser.add_argument("--selftest", action="store_true", help="自测（不读仓库）")
    args = parser.parse_args()

    if args.selftest:
        return selftest()

    missing = [p for p in DOCS if not p.exists()]
    if missing:
        for p in missing:
            print(f"缺少文档：{p}", file=sys.stderr)
        return 2

    if args.fix:
        touched = 0
        for path in DOCS:
            text = path.read_text(encoding="utf-8")
            new, changed = fix_text(text)
            if changed:
                path.write_text(new, encoding="utf-8")
                print(f"  改了 {path.relative_to(ROOT).as_posix()}：{changed} 处")
                touched += changed
        print(f"自动改写 {touched} 处；剩下的（如果有）需要人看")

    total = 0
    per_rule = {"R1": 0, "R2": 0, "R3": 0, "R4": 0}
    files_hit = 0
    for path in DOCS:
        findings = scan_text(path.read_text(encoding="utf-8"))
        if not findings:
            continue
        files_hit += 1
        rel = path.relative_to(ROOT).as_posix()
        if args.list:
            print(
                f"{rel}: {len(findings)} 处（"
                + "/".join(
                    f"{rule}{sum(1 for f in findings if f[2] == rule)}"
                    for rule in per_rule
                )
                + "）"
            )
        for line, col, rule, text, hint in findings:
            per_rule[rule] += 1
            total += 1
            if not args.list:
                print(f"{rel}:{line}:{col}  {rule}  {text!r} → {hint}")
    print(
        f"共查 {len(DOCS)} 份文档，命中 {files_hit} 份 / {total} 处"
        f"（R1 千分位 {per_rule['R1']}、R2 单位 {per_rule['R2']}、R3 标点 {per_rule['R3']}"
        f"、R4 字间空格 {per_rule['R4']}）"
    )
    return 1 if total else 0


if __name__ == "__main__":
    sys.exit(main())
