#!/usr/bin/env python3
"""提交材料的数字核对：每个数字都要说清「从哪来」，能机核的就当场核。

为什么需要它：`docs/SUBMISSION.md` 里的数字是名誉。抄错一个，整份材料就失信——
读者没法只怀疑一个数，他会怀疑全部。人工逐个核对做不到每天做，所以把它写成门禁。

规则（三条，都可机器判）：

1. **每个「值得核」的数字后面必须跟一个标注**，紧跟在数字后面（HTML 注释，渲染不可见）：
   - `<!--claim: <引用>-->` —— 有机器来源，脚本当场比对；不一致 → 退出 1
   - `<!--claim-manual: <出处与理由>-->` —— 一次性实测，没有落盘产物，只能写明出处
   - `<!--claim-skip: <理由>-->` —— 不是我们的结果（引用别人的错例、HTTP 状态码等）
2. **什么算「值得核」**：≥100 的计数、任何百分数、任何 `a/b` 比值、任何「万/亿」量级。
   一两位的计数不强制（`5 行样例`、`30 条抽样`）——写错了旁人一眼看得出，
   强制标注只会把文档塞满注释，换不来可信度。这条边界写在下面 `NEEDS_MARK`。
3. **五种引用写法**（够用为止，不做表达式求值——确定性路径上不开放新语法）：
   - `path#dotted.key`：读 JSON 的字段；`#len` 取数组长度；`#theorems` 取
     `sum(entries[].cols)`（定理数 = 各数据集列数之和，见 ARCHITECTURE 第 175 行）
   - `theorems:<path.lean>`：数 `.lean` 文件里的 `theorem` 声明行。数真身，不数摘要——
     `web/TopProofs.lean` 是随站点发的产物本身，`proofs.json#theorems` 只是它的一个汇总数
   - `where:<文件>#<数组>.<元素字段>=<值>`：数数组里字段等于该值的条数（只做等值过滤）
   - `a#k / b#k`：比值；末尾加 `%` 就是百分数（保留一位小数）
   - `count:<glob>` / `dircount:<glob>`：文件数 / 目录数
   - `manual:` / `skip:`：不机核，但必须写理由

4. **来源必须随仓库走，或者明说是一次性的**。指向 `out-*/` 这类跑批目录的引用，
   在干净检出上必然不存在（那是 .gitignore 的产物），门禁就变成「谁本机有产物谁算过」。
   能用入库产物（`web/`、`docs/ARTIFACT_FACTS.json`）的就用入库产物；
   确实只有一次性的，写 `claim-manual:` 并把出处写到能复查。

为什么不用「一张 CLAIMS.json 表把所有数字列出来」：那样表和正文会各走各的——
正文改一个数、表里没改，门禁照样绿。标注必须贴在数字身上才锁得住。

用法：
  python3 scripts/check-claims.py            # 核对并报告
  python3 scripts/check-claims.py --list     # 只列每条标注的核对结果
  python3 scripts/check-claims.py --selftest # 造坏样本，断言抓得住

退出码：0 全部有交代且机核通过；1 有数字没标注 / 机核不一致 / 引用写法坏了；
2 环境问题——**引用指向的文件不在就属于这一类**。缺产物与「数字写错」必须分开报：
混在一个计数里，读的人只会以为文档在撒谎。
"""

import glob
import json
import pathlib
import re
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parents[1]
DOC = "docs/SUBMISSION.md"

#: 标注。三种前缀，后两种必须带理由（非空）。
MARK = re.compile(r"<!--\s*claim(-manual|-skip)?\s*:\s*(.+?)\s*-->")

#: 「值得核」的四种形状，合成一个正则：同一位置优先认更具体的写法
#: （`500/500` 是比值，不是两个计数；`81.5%` 是百分数，不是 `5`）。
TOKEN = re.compile(
    r"\d+(?:\.\d+)?%"
    r"|\d[\d,]*\s*/\s*\d[\d,]*"
    r"|\d+(?:\.\d+)?\s*[万亿]"
    r"|\d{1,3}(?:,\d{3})+"
    r"|\d{3,}"
)


def strip_code(text: str) -> str:
    """抹掉代码块与行内代码（等长空白，行号列号不变）。"""
    out = []
    in_fence = False
    for raw in text.splitlines(keepends=True):
        if raw.lstrip().startswith("```"):
            in_fence = not in_fence
            out.append(
                " " * len(raw.rstrip("\n")) + ("\n" if raw.endswith("\n") else "")
            )
            continue
        if in_fence:
            out.append(
                " " * len(raw.rstrip("\n")) + ("\n" if raw.endswith("\n") else "")
            )
            continue
        out.append(re.sub(r"`[^`\n]*`", lambda m: " " * len(m.group(0)), raw))
    return "".join(out)


def is_year(text: str, start: int, end: int) -> bool:
    """1900–2099 的四位数、后面不是数字，就当它是年份。

    `2026-12-04`、`〔2026〕25 号` 都是日期与文号，不是计数。代价是
    「2,026 条」这种四位数计数会被放过——四位数写错了也还能读，认了。
    """
    raw = text[start:end]
    if len(raw) != 4 or not raw.isdigit():
        return False
    n = int(raw)
    if not (1900 <= n <= 2099):
        return False
    nxt = text[end : end + 1]
    return not nxt.isdigit()


#: 明显不是「我们的数字」的三种：URL 里的、`SHA-256` 这类标识符尾巴里的、
#: `12/04` 这类月/日（右边以 0 开头就是日期，`28/30` 不是）。
URL = re.compile(r"https?://[^\s)>\]]+")
DATE_RATIO = re.compile(r"\d{1,2}/0\d")


def is_ignored(text: str, start: int, end: int) -> bool:
    """这些数字不要求交代：它们不是本项目的结果。"""
    if any(m.start() <= start and end <= m.end() for m in URL.finditer(text)):
        return True
    if start >= 2 and text[start - 1] == "-" and text[start - 2].isalpha():
        return True  # `SHA-256` 的 256
    return bool(DATE_RATIO.fullmatch(text[start:end]))


def tail_token(body: str, end: int):
    """标注指向的令牌 = 同一行里、标注左边**最后一条**数字。

    不要求紧贴（`24,322 个数据集<!--claim…-->` 也认），但必须是最近的——
    一条标注只交代一个数，且它左边的数就是它交代的那个。隔了行不算：
    跨行「最近」会随排版漂移，锚点就不实了。
    """
    line_start = body.rfind("\n", 0, end) + 1
    prefix = body[line_start:end]
    found = None
    for m in TOKEN.finditer(prefix):
        if is_year(prefix, m.start(), m.end()) or is_ignored(
            prefix, m.start(), m.end()
        ):
            continue
        found = m
    if found is None:
        return None
    return line_start + found.start(), found.group(0)


class MissingSource(ValueError):
    """引用指向的文件不在：这是「产物没生成」，不是「文档写错了」。

    两者混在同一个 problems 计数里，读者看到的是「15 处不一致」，然后开始怀疑
    文档里的每个数。缺产物要单独报、单独给退出码，并且不许顺带宣布通过。
    """


#: Lean 定理声明的行首形状。
THEOREM = re.compile(r"^\s*theorem\s", re.MULTILINE)


def count_theorems(path: str) -> int:
    """数一个 .lean 文件里真实存在多少条 `theorem` 声明。"""
    p = ROOT / path
    if not p.exists():
        raise MissingSource(f"来源文件不存在：{path}")
    return len(THEOREM.findall(p.read_text(encoding="utf-8")))


def count_where(ref: str) -> int:
    """数数组里某个字段等于给定值的条数：`<文件>#<数组>.<元素字段>=<值>`。

    只支持等值过滤，不是表达式求值。文档里真正需要的是「500 条里有多少条
    status 是 pass」这种句式；一旦开放表达式，门禁自己就没人读得懂了。
    """
    path, _, rest = ref.partition("#")
    left, sep, want = rest.partition("=")
    array_key, _, item_key = left.partition(".")
    if not (sep and array_key and item_key and want):
        raise ValueError(f"where: 要写成 `<文件>#<数组>.<元素字段>=<值>`：{ref}")
    p = ROOT / path
    if not p.exists():
        raise MissingSource(f"来源文件不存在：{path}")
    cur = json.loads(p.read_text(encoding="utf-8"))
    items = cur.get(array_key) if isinstance(cur, dict) else None
    if not isinstance(items, list):
        raise ValueError(f"{path}#{array_key} 不是数组")
    hits = 0
    for item in items:
        v = item
        for part in item_key.split("."):
            v = v.get(part) if isinstance(v, dict) else None
            if v is None:
                break
        if v is not None and str(v) == want:
            hits += 1
    return hits


def read_json_ref(ref: str):
    path, _, key = ref.partition("#")
    if not key:
        raise ValueError(f"引用缺 `#字段`：{ref}")
    p = ROOT / path
    if not p.exists():
        raise MissingSource(f"来源文件不存在：{path}")
    cur = json.loads(p.read_text(encoding="utf-8"))
    # `#theorems` 的历史语义只对「顶层是数组」的证明清单成立：按各数据集列数之和算。
    # 顶层是对象时它就是普通字段（`docs/ARTIFACT_FACTS.json` 里记的 671 就是定理数）。
    if key == "theorems" and isinstance(cur, list):
        return sum(int(x["cols"]) for x in cur)
    for part in key.split("."):
        if isinstance(cur, dict) and part in cur:
            cur = cur[part]
        elif isinstance(cur, list) and part == "len":
            cur = len(cur)
        elif isinstance(cur, list) and part.isdigit():
            cur = cur[int(part)]
        else:
            raise ValueError(f"{path}#{key} 解析不了（卡在 `{part}`）")
    return cur


def resolve_number(ref: str):
    ref = ref.strip()
    if ref.startswith("count:"):
        return len(
            [
                p
                for p in glob.glob(str(ROOT / ref[6:].strip()))
                if pathlib.Path(p).is_file()
            ]
        )
    if ref.startswith("dircount:"):
        return len(
            [
                p
                for p in glob.glob(str(ROOT / ref[9:].strip()))
                if pathlib.Path(p).is_dir()
            ]
        )
    if ref.startswith("theorems:"):
        return count_theorems(ref[len("theorems:") :].strip())
    if ref.startswith("where:"):
        return count_where(ref[len("where:") :].strip())
    return read_json_ref(ref)


def expected_text(arg: str):
    """把引用算成「正文里应该写成的样子」。"""
    pct = arg.strip().endswith("%")
    body = arg.strip().rstrip("%").strip() if pct else arg.strip()
    if " / " in body:
        left, right = body.split(" / ")
        a, b = resolve_number(left), resolve_number(right)
        if pct:
            if b == 0:
                raise ValueError(f"比值的分母是 0：{arg}")
            return f"{a / b * 100:.1f}%"
        return f"{a}/{b}"
    v = resolve_number(body)
    if pct:
        raise ValueError(f"百分数要写成 `a#k / b#k %`：{arg}")
    if isinstance(v, bool) or not isinstance(v, (int, float)):
        raise ValueError(f"{body} 不是数字（拿到 {type(v).__name__}）")
    return f"{int(v):,}" if float(v).is_integer() else f"{v:g}"


def normalize(s: str) -> str:
    """比比值时忽略空格：`30 / 30` 与 `30/30` 是同一个数。"""
    return re.sub(r"\s+", "", s)


def check_doc(path: pathlib.Path):
    """返回 (findings, problems, missing)。

    findings 是每条的结论；problems 是退出码 1 的原因；missing 是「本机没这份
    产物」（退出码 2）——它们不是文档的错，不能和 problems 挤在一个计数里。
    """
    raw = path.read_text(encoding="utf-8")
    body = strip_code(raw)
    findings = []
    problems = []
    missing = []
    covered = []

    # 标注本身是 HTML 注释，正文渲染时看不见，但里面的字仍在源文件里。
    # 理由文字常要引用数字（「23,897 ÷ 100 向上取整」），不跳过就会被当成没交代。
    marks = list(MARK.finditer(body))
    marker_spans = [(m.start(), m.end()) for m in marks]

    for m in marks:
        kind = (m.group(1) or "").lstrip("-") or "claim"
        arg = m.group(2).strip()
        tok = tail_token(body, m.start())
        line = body.count("\n", 0, m.start()) + 1
        if tok is None:
            problems.append(f"{path.name}:{line} 标注前面没有数字（`{arg}`）")
            continue
        start, text = tok
        covered.append((start, m.end()))
        if kind in ("manual", "skip"):
            if len(arg) < 4:
                problems.append(
                    f"{path.name}:{line} `{kind}` 必须写清理由（现在只有 `{arg}`）"
                )
            findings.append((line, text, kind, arg, "有交代（不机核）", True))
            continue
        try:
            want = expected_text(arg)
        except MissingSource as e:
            missing.append(f"{path.name}:{line} {e}")
            findings.append((line, text, kind, arg, "本机缺产物", False))
            continue
        except (ValueError, KeyError, json.JSONDecodeError) as e:
            problems.append(f"{path.name}:{line} 引用解析失败：{e}")
            findings.append((line, text, kind, arg, "引用坏了", False))
            continue
        ok = normalize(text) == normalize(want)
        findings.append((line, text, kind, arg, f"应为 {want}", ok))
        if not ok:
            problems.append(
                f"{path.name}:{line} 数字对不上：正文写 `{text}`，来源是 `{want}`"
            )

    # 没被任何标注覆盖的数字：一律算没交代。
    for m in TOKEN.finditer(body):
        if is_year(body, m.start(), m.end()) or is_ignored(body, m.start(), m.end()):
            continue
        if any(s <= m.start() < e for s, e in covered):
            continue
        if any(s <= m.start() < e for s, e in marker_spans):
            continue
        line = body.count("\n", 0, m.start()) + 1
        problems.append(
            f"{path.name}:{line} 数字 `{m.group(0)}` 没有标注："
            "补 `<!--claim: 来源-->` / `<!--claim-manual: 出处-->` / `<!--claim-skip: 理由-->`"
        )
    return findings, problems, missing


def selftest() -> int:
    """门禁自己也要能被判死：改坏一个数字必须红，少一个标注也必须红。"""
    fails = []

    def run_full(doc_text: str, files: dict[str, str]):
        with tempfile.TemporaryDirectory() as td:
            root = pathlib.Path(td)
            for rel, content in files.items():
                p = root / rel
                p.parent.mkdir(parents=True, exist_ok=True)
                p.write_text(content, encoding="utf-8")
            doc = root / "SUB.md"
            doc.write_text(doc_text, encoding="utf-8")
            global ROOT
            old = ROOT
            ROOT = root
            try:
                return check_doc(doc)
            finally:
                ROOT = old

    def run(doc_text: str, files: dict[str, str]):
        """只关心「过没过」：缺产物也并进 problems（自测样本里本来就没有产物）。"""
        findings, problems, missing = run_full(doc_text, files)
        return findings, problems + missing

    src = {
        "data.json": json.dumps({"summary": {"audited": 24322, "withPreview": 19830}})
    }

    _, probs = run("共 24,322 条<!--claim: data.json#summary.audited-->\n", src)
    if probs:
        fails.append(f"正例被误判：{probs}")

    _, probs = run(
        "共 24,322 条<!--claim: data.json#summary.audited-->，"
        "有样例 19,830 条<!--claim: data.json#summary.withPreview-->\n",
        src,
    )
    if probs:
        fails.append(f"一行两条标注被误判：{probs}")

    _, probs = run("共 24,321 条<!--claim: data.json#summary.audited-->\n", src)
    if not any("对不上" in p for p in probs):
        fails.append("数字与来源不一致没被判红")

    _, probs = run("共 24322 条<!--claim: data.json#summary.audited-->\n", src)
    if not any("对不上" in p for p in probs):
        fails.append("正文忘了千分位也被当成一致")

    _, probs = run("共 24,322 条。\n", src)
    if not any("没有标注" in p for p in probs):
        fails.append("没标注的数字没被抓到")

    _, probs = run("共 24,322 条<!--claim-manual: 2026-11-14 跑批日志-->\n", src)
    if probs:
        fails.append(f"manual 标注被误判：{probs}")

    # 缺产物不是「数字写错」：必须单独分类，否则读者会把 15 处缺产物读成 15 处造假。
    _, probs, missing = run_full(
        "共 24,322 条<!--claim: gone.json#summary.audited-->\n", src
    )
    if not missing:
        fails.append("引用指向不存在的文件没被归为缺产物")
    if any("对不上" in p for p in probs):
        fails.append("缺产物被误判成了数字对不上")

    lean = {
        "p.lean": "".join(f"theorem t{i} : True := by trivial\n" for i in range(120))
    }
    _, probs = run("120 条定理<!--claim: theorems:p.lean-->\n", lean)
    if probs:
        fails.append(f"theorems: 正例被误判：{probs}")

    _, probs = run("121 条定理<!--claim: theorems:p.lean-->\n", lean)
    if not any("对不上" in p for p in probs):
        fails.append("theorems: 数与文件不符没被判红")

    rows = {
        "d.json": json.dumps(
            {
                "list": [
                    {"s": {"status": "pass"}},
                    {"s": {"status": "pass"}},
                    {"s": {"status": "fail"}},
                ]
            }
        )
    }
    _, probs = run(
        "2 / 3 通过<!--claim: where:d.json#list.s.status=pass / d.json#list.len-->\n",
        rows,
    )
    if probs:
        fails.append(f"where: 正例被误判：{probs}")

    _, probs = run(
        "3 / 3 通过<!--claim: where:d.json#list.s.status=pass / d.json#list.len-->\n",
        rows,
    )
    if not any("对不上" in p for p in probs):
        fails.append("where: 过滤条数算错没被判红")

    _, probs = run("共 24,322 条<!--claim-manual: 无-->\n", src)
    if not any("必须写清理由" in p for p in probs):
        fails.append("manual 空理由没被抓到")

    _, probs = run(
        "有样例 81.5%<!--claim: data.json#summary.withPreview / data.json#summary.audited %-->\n",
        src,
    )
    if probs:
        fails.append(f"百分数正例被误判：{probs}")

    _, probs = run(
        "有样例 81.4%<!--claim: data.json#summary.withPreview / data.json#summary.audited %-->\n",
        src,
    )
    if not any("对不上" in p for p in probs):
        fails.append("百分数算错没被判红")

    _, probs = run(
        "封条 30 / 30 一致<!--claim: data.json#summary.withPreview / data.json#summary.audited-->\n",
        src,
    )
    if not any("对不上" in p for p in probs):
        fails.append("比值 `30 / 30` 与来源不符没被判红")

    _, probs = run("日期 2026-12-04，文号〔2026〕25 号。\n", src)
    if any("没有标注" in p for p in probs):
        fails.append("年份被误当成计数")

    _, probs = run("```bash\n assay check --limit 500\n```\n", src)
    if probs:
        fails.append(f"代码块里的数字被误判：{probs}")

    _, probs = run("这不是我们的数<!--claim-skip: 引用别人的 HTTP 状态码-->\n", src)
    if not any("前面没有数字" in p for p in probs):
        fails.append("标注前面没数字没被抓到")

    failed = [f for f in fails]
    for f in failed:
        print(f"  ✗ {f}")
    if failed:
        print(f"自测失败：{len(failed)} 条不对")
        return 1
    print("自测通过：不一致会红、缺标注会红、缺产物单独报、年份与代码块不误伤。")
    return 0


def main(argv) -> int:
    if "--selftest" in argv:
        return selftest()
    doc = ROOT / DOC
    if not doc.exists():
        print(f"找不到 {DOC}", file=sys.stderr)
        return 2
    findings, problems, missing = check_doc(doc)
    machine = [f for f in findings if f[2] == "claim"]
    manual = [f for f in findings if f[2] == "manual"]
    skip = [f for f in findings if f[2] == "skip"]
    if "--list" in argv:
        for line, text, kind, arg, verdict, ok in findings:
            mark = "✓" if ok else "✗"
            print(f"  {mark} {line:>4}  {text:<12} {kind:<7} {verdict:<16} {arg}")
    # 「不一致」只数真不一致的：缺产物另起一行报，不能挤进同一个计数里
    # （一个词同时回答「文档对不对」和「产物在不在」，读的人必定读反）。
    bad = [f for f in machine if not f[5] and f[4] != "本机缺产物"]
    print(
        f"数字标注：机核 {len(machine)} 条（{len(bad)} 条不一致）"
        f" / 一次性实测 {len(manual)} 条 / 非我方结果 {len(skip)} 条"
    )
    if problems:
        for p in problems:
            print(f"  ✗ {p}")
    if missing:
        for m in missing:
            print(f"  ⚠ {m}")
        print(
            f"缺产物：{len(missing)} 处引用指向本机不存在的文件。"
            "先出产物（just full / just pack）再来核；不要为此去改文档里的数字。"
        )
        return 2
    if problems:
        print(f"不合格：{len(problems)} 处")
        return 1
    print(f"全部有交代：{len(findings)} 条标注，机核的全对。")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
