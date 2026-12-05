#!/usr/bin/env python3
"""术语门禁：把「榜单 / 排名 / 打分 / 评分」挡在用户可见文案之外。

为什么需要它：定位话术就一句话——**对照，不是判断**。一旦文案里出现
「榜单」「排名」「打分」，读者立刻把它读成一个排行榜产品，后面写多少
「不评好坏」都救不回来。人的记性靠不住，所以要有一个能判死的脚本。

扫描范围（只扫**读得到**的东西，不扫注释和历史文档）：

1. `crates/**/*.rs` 里的字符串字面量——产物正文、页面文案都在这里。
   跳过 `//` `//!` `///` 注释、`/* */` 块注释、`mod tests { ... }`。
2. 对外交付文档：README、PITCH、产品定义、规格、答疑口径、提交说明、合规说明。
   理由：这些是外部读者真的会打开的文件。

不扫 `docs/DECISIONS.md`、`docs/PLAN.md`、`docs/audit/`：那是历史记录，
保留当时的「榜单」不算违例。也不扫 `docs/GLOSSARY_ZH.md`：它本身就是
把违禁说法列出来对照的表。`docs/COMMITMENTS_ZH.md` 同理——它的「反例」一栏
要引用违禁说法才说得清「弄坏会怎样」，扫它只会逼人把反例写成含糊话。

否定句不算违例：「不做排名」「不打分」「不再用榜单作定位」是在**声明不做**，
不是在用。规则是：同一行里词前面出现过否定词就放过。

用法：
  python3 scripts/check-terms.py           # 检查，有命中就退出码 1
  python3 scripts/check-terms.py --list     # 只列命中
  python3 scripts/check-terms.py --selftest # 造坏样本，断言扫描器抓得住

退出码：0 通过；1 有命中；2 环境问题。
"""

import pathlib
import re
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent

# 词 → 该怎么说。顺序即输出顺序。
TERMS = {
    "榜单": "数据集目录 / 目录条目",
    "排名": "（本项目不做排名）",
    "打分": "（本项目不打分）",
    "评分": "问题分（仅用于排序）",
}

# 同一个分句里出现过否定词，就认为是在「声明不做」，放过。
NEGATIONS = ("不", "非", "禁", "别", "勿", "没", "无")
# 分句边界：一个顿号/分号/竖线之后就是另一个意思了，不能拿前面的「不」保后面。
CLAUSE_BREAKS = ("，", "。", "；", "、", "|", "｜", "：")

# 对外交付文档。加文件前先问：外部读者真的会打开它吗？
CURRENT_DOCS = [
    "README.md",
    "docs/PITCH.md",
    "docs/SUBMISSION.md",
    # 边界页是「不评价」这句承诺的对外门面：它写歪了，前面所有话术都白搭。
    "docs/BOUNDARIES_ZH.md",
]

# 内部规格与交接文档（FINAL_SPEC_ZH / PRODUCT_DEFINITION_ZH / ARCHITECTURE / HANDOFF
# / REQUIREMENTS / TEAM_DAY_ONE）不扫：里面大量「原榜单改造成数据集目录」「去排名/打分」
# 这种**在描述旧名字怎么被改掉**的句子，正文改掉反而丢信息。它们由
# `docs/GLOSSARY_ZH.md` 第 4 节逐条列出。


def negated(line: str, at: int) -> bool:
    """同一个分句里、词之前出现过否定词吗。

    只看**分句内**：`不做榜单、排名、打分` 里「不」能保三个词；
    `我们不做榜单。评分是别人做的事` 里「不」不该保第二句。
    """
    clause = line[:at]
    for sep in CLAUSE_BREAKS:
        clause = clause.rsplit(sep, 1)[-1]
    return any(n in clause for n in NEGATIONS)


def hits_in_line(line: str, where: str, lineno: int):
    out = []
    for term in TERMS:
        start = 0
        while True:
            at = line.find(term, start)
            if at < 0:
                break
            if not negated(line, at):
                out.append((where, lineno, term))
            start = at + len(term)
    return out


def scan_rust_strings(path: pathlib.Path, shown: str | None = None):
    """只扫字符串字面量里的词：注释和测试代码里出现不算。"""
    out = []
    shown = shown or str(path)
    lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
    in_block = False
    expecting_test_mod = False
    tests_depth = 0  # >0 表示正处在 `mod tests { ... }` 里
    for i, raw in enumerate(lines, 1):
        line = raw
        stripped = line.strip()

        if in_block:
            if "*/" in line:
                in_block = False
            continue
        if stripped.startswith("/*") and "*/" not in stripped:
            in_block = True
            continue
        if stripped.startswith("/*") and "*/" in stripped:
            continue
        if stripped.startswith("//"):
            continue

        # `#[cfg(test)]` 后面那个 mod（不论叫什么）到匹配的右括号之间全部跳过。
        # 只认 `mod tests` 会漏掉 `mod route_regression`——app.rs 里就有，
        # 一漏就把测试用例里的说法当成产品文案报出来。
        if tests_depth:
            tests_depth += line.count("{") - line.count("}")
            continue
        if expecting_test_mod:
            if re.search(r"^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+", line):
                tests_depth = max(1, line.count("{") - line.count("}"))
                expecting_test_mod = False
                continue
            if stripped and not stripped.startswith("#"):
                expecting_test_mod = False
        if re.search(r"#\[cfg\(test\)\]", line):
            expecting_test_mod = True
            continue

        # 只看第一个引号之后的部分：前面的标识符（如 `board.rs`）不算文案。
        quote = min((p for p in (line.find('"'), line.find('r"')) if p >= 0), default=-1)
        if quote < 0:
            continue
        out.extend(hits_in_line(line[quote:], shown, i))
    return out


def scan_doc(path: pathlib.Path, shown: str | None = None):
    out = []
    shown = shown or str(path)
    for i, line in enumerate(path.read_text(encoding="utf-8", errors="replace").splitlines(), 1):
        out.extend(hits_in_line(line, shown, i))
    return out


def scan_all(root: pathlib.Path = ROOT):
    out = []
    for p in sorted(root.glob("crates/**/*.rs")):
        shown = str(p.relative_to(root)) if p.is_relative_to(root) else str(p)
        out.extend(scan_rust_strings(p, shown))
    for rel in CURRENT_DOCS:
        p = root / rel
        if p.exists():
            # 读绝对路径、显示相对路径：只传相对路径会读到当前工作目录的同名文件
            # ——自检里就踩过，临时目录的 README 没读到，读到了仓库根的那份。
            out.extend(scan_doc(p, rel))
    return out


def selftest() -> int:
    """扫描器自己也要能被判死：造坏样本必须抓得住，造好样本必须放过。"""
    fails = []
    with tempfile.TemporaryDirectory() as td:
        root = pathlib.Path(td)
        (root / "crates" / "core" / "src").mkdir(parents=True)

        bad = root / "crates" / "core" / "src" / "bad.rs"
        bad.write_text('fn f() { println!("# 榜单前 10 名"); }\n', encoding="utf-8")
        got = scan_all(root)
        if not [h for h in got if h[2] == "榜单"]:
            fails.append("字符串字面量里的「榜单」没被抓到")

        good = root / "crates" / "core" / "src" / "good.rs"
        good.write_text(
            '// 榜单：注释里出现不算违例\n'
            'fn f() { println!("# 数据集目录前 10 名"); }\n'
            '#[cfg(test)]\nmod tests { #[test] fn t() { let _ = "榜单"; } }\n',
            encoding="utf-8",
        )
        bad.unlink()
        got = scan_all(root)
        if got:
            fails.append(f"注释 / 测试代码里的词被误判：{got}")

        neg = root / "crates" / "core" / "src" / "neg.rs"
        neg.write_text('fn f() { println!("我们不排名，只对照"); }\n', encoding="utf-8")
        got = scan_all(root)
        if got:
            fails.append(f"否定句被误判：{got}")

        neg.unlink()
        (root / "README.md").write_text("这里写榜单\n", encoding="utf-8")
        got = scan_all(root)
        if not [h for h in got if h[2] == "榜单"]:
            fails.append("文档里的「榜单」没被抓到")

        (root / "README.md").write_text("这里写数据集目录\n", encoding="utf-8")
        if scan_all(root):
            fails.append("干净文档被误判")

    if fails:
        for f in fails:
            print(f"FAIL {f}")
        return 1
    print("OK 扫描器自检通过：字符串 / 文档抓得住，注释 / 测试 / 否定句放得过")
    return 0


def main(argv) -> int:
    if "--selftest" in argv:
        return selftest()
    if not ROOT.joinpath("crates").is_dir():
        print(f"找不到仓库根（{ROOT}）", file=sys.stderr)
        return 2

    hits = scan_all()
    if "--list" in argv or hits:
        for where, lineno, term in hits:
            print(f"{where}:{lineno}: 「{term}」→ 改成 {TERMS[term]}")
    if not hits:
        print(f"术语 OK：{len(TERMS)} 个词零命中（代码字符串 + {len(CURRENT_DOCS)} 份对外文档）")
        return 0
    print(f"\n共 {len(hits)} 处。要么改说法，要么把否定写清楚（「不做排名」）。", file=sys.stderr)
    return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
