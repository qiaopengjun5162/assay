#!/usr/bin/env python3
"""人工核查：模块在页面上到底有没有调用方。

用在「把一项 W0xx 从 doing 改成 done 之前」。默认扫**全部**任务而不只 done 的：
否则改之前那项还在 doing，正好扫不到自己。

不是 `just check` 的一环（原因见 `docs/bugfix/008` 的「防复发」）：它分不清
「CSS 守卫模块（零 Rust 引用是设计意图）」和「组件未接线（零引用是缺陷）」，
硬接进门禁会天天误报。所以分两轨出，第一轨可直接信，第二轨得人工看一眼。

判据是**限定路径**（`ui::virtual_list`），不是裸标识符。第一版用裸符号名，
`data` / `scope` / `fallback` 这类常见词让 `charts/a11y.rs` 的 `pub fn data`
在 172 个文件里都「命中」，判据等于没判。

**零引用不等于没做**，所以本脚本只是第一层。本项目大量图表走的是 `charts/mod.rs`
里的几何函数（`donut_arc` / `bar_pct` / `history_series`）加视图里手写的 SVG，
组件名与页面上的图本来就不是一对一：`Donut` 组件零调用，但环形图在页面上（W054 真 done）；
`heatmap` 零调用，页面上也就真没有热力图（W057 假 done）。两者在第一层判据里长得一模一样。
分开它们要靠第二层 `--artifact`：去构建产物的 wasm 字节里搜该模块独有的 CSS 类名。
产物是代码与页面唯一的交汇点，而且 LTO 已经把没人调的 Rust 剪干净了，
所以「类名在 wasm 里 0 命中」是真的没渲染，不是没优化。

**未接线还分两种成本**，靠「渲染层」列分：数 `#[component]` / `impl IntoView` /
`view!` 三个信号。有渲染层的是接一根线（W034/W042/W050/W061）；全 0 的是连渲染层
都没写，只按 CSS 规格备好了数据与几何函数，要补一整层（W057/W058/W059/W060/W070）。
把后者当前者会低估工作量，当废弃实现会误删它的样式契约。

但本列**不能自己完成判断**：第二轨 18 个模块全部是 0/0/0，而其中大部分本来就不该
有渲染层（CSS 守卫靠 `@font-face` / CSS 变量生效，工具层不画 DOM，真 done 的那几个
是视图改用手写 SVG）。分开「设计如此」与「缺活」靠的是 accept 要不要页面可见，
不是计数。这一列的价值是把「要先写 view!」从「接一根线」里拆出来，省掉误估工作量。

用法：
  python3 scripts/probe-wiring.py              # 扫全部，分两轨
  python3 scripts/probe-wiring.py --only W034  # 只看某几项（逗号分隔）
  python3 scripts/probe-wiring.py --artifact   # 第二层：去 dist 产物里核类名
  python3 scripts/probe-wiring.py --artifact --dist ../../crates/web/dist
      # worktree 里没有 dist（产物不入库），拿主工作树已构建的那份核
  python3 scripts/probe-wiring.py --explain    # 打印命中行，用于确认判据本身没错

退出码恒为 0：这是给人看的报告，不是闸门。
"""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "crates/web/src"
GRAPH = ROOT / "tasks/web_task_graph.json"

# 组合根：没有外部调用方是设计使然。
SKIP_NAMES = {"mod.rs", "main.rs", "app.rs"}
# 骨架任务：验收就是「把模块建全」，零调用方是它的目标状态。
SKIP_TASKS = {"W002"}

FAKE_START = re.compile(r"const\s+_\s*:")
CFG_TEST = re.compile(r"#\[cfg\(test\)\]")
CFG_NOT_TEST = re.compile(r"#\[cfg\(not\(test\)\)\]")
# 整行注释（含 doc 注释）。路径引用写在注释里不算接线。
COMMENT_LINE = re.compile(r"^\s*(//|/\*|\*)")
# 模块声明与重导出：「建了模块」不等于「有人调」，它们不能当接线证据。
MOD_DECL = re.compile(r"^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+\s*;")
REEXPORT = re.compile(r"^\s*pub(?:\([^)]*\))?\s+use\s+")
# 只有定义了 Leptos 组件的模块才适用「接线」判据。
# typography / elevation / palette / scrollspy 这类 CSS 守卫模块，它的验收是
# 「样式表里有这个类名」，本来就不该有 Rust 调用方——拿 Rust 引用判它必错。
COMPONENT = re.compile(r"#\[component\]")
INTO_VIEW = re.compile(r"impl\s+IntoView")
VIEW_MACRO = re.compile(r"view!\s*\{")


def layer_counts(text):
    """数三个渲染层信号：(#[component], impl IntoView, view!)。

    为什么需要这一列：零引用有两种成因，修法和成本完全不同。一种是组件写好了
    但视图里没调（接一根线的事），另一种是**根本没有渲染层**，只有按 CSS 规格
    写好的数据与几何函数（要补一整层 view!）。2026-12-08 本轮就在此踩过：
    `charts/heatmap.rs` 的 `tone()` 返回 `Tone::L1`，`Tone::class()` 产出
    `heatmap__cell--l1`，与 `heatmap.css` 逐字对得上——样式和数据都写完了，
    但没有任何 `view!` 把 struct 画出来。把它当成「只差接线」会严重低估工作量，
    把它当成「废弃实现」会误删别人照着写好的设计契约。见 `docs/bugfix/008`。
    """
    return (
        len(COMPONENT.findall(text)),
        len(INTO_VIEW.findall(text)),
        len(VIEW_MACRO.findall(text)),
    )


def prod_lines(text: str) -> set[int]:
    """生产区行号：排除测试区与文件末尾的编译期引用块。"""
    out: set[int] = set()
    in_fake = False
    in_test = False
    depth = 0
    for i, line in enumerate(text.split("\n"), 1):
        if CFG_TEST.search(line):
            in_test = True
        if CFG_NOT_TEST.search(line):
            continue
        if FAKE_START.search(line):
            in_fake = True
            depth = line.count("{") - line.count("}")
            if depth <= 0:
                in_fake = False
            continue
        if in_fake:
            depth += line.count("{") - line.count("}")
            if depth <= 0:
                in_fake = False
            continue
        if not in_test and not COMMENT_LINE.match(line):
            if MOD_DECL.match(line) or REEXPORT.match(line):
                continue
            out.add(i)
    return out


def module_path(rel: str) -> str | None:
    """crates/web/src/ui/virtual_list.rs -> ui::virtual_list"""
    p = Path(rel).relative_to("crates/web/src")
    parts = list(p.with_suffix("").parts)
    if len(parts) < 2:
        return None  # src 根下的单文件（shell.rs / model.rs）没有父目录限定
    return "::".join(parts)


def main() -> int:
    files = {p: p.read_text() for p in SRC.rglob("*.rs")}
    prod = {p: prod_lines(t) for p, t in files.items()}

    graph = json.loads(GRAPH.read_text())
    tasks = graph["tasks"] if isinstance(graph, dict) and "tasks" in graph else graph

    rows = []
    only = None
    if "--only" in sys.argv:
        k = sys.argv.index("--only")
        if k + 1 < len(sys.argv):
            only = set(sys.argv[k + 1].split(","))
    for t in tasks:
        # 不按 status 过滤：这条工具的主用法是「标 done 之前查一下」，
        # 那一刻这项还是 doing，过滤掉它等于让工具在唯一需要它的时刻失明。
        if t["id"] in SKIP_TASKS or (only and t["id"] not in only):
            continue
        for rel in t.get("files", []):
            if not rel.startswith("crates/web/src/") or not rel.endswith(".rs"):
                continue
            p = ROOT / rel
            if p.name in SKIP_NAMES or p not in files:
                continue
            mp = module_path(rel)
            if mp is None:
                continue
            # 模块有没有 `#[component]` 决它进哪一轨，而不是要不要看它。
            # 只看有组件的会漏 W060（返回 `Table` 数据模型的普通函数）和
            # W050（`checks_table` 刻意避开宏，同文件 190 行写了原因）；
            # 全部硬判又会把 typography / elevation / palette / scrollspy 这四个
            # CSS 守卫报成死代码——它们的验收在样式表里，本来就不该有 Rust 调用方。
            has_comp = bool(COMPONENT.search(files[p]))
            layer = layer_counts(files[p])
            # 查限定路径：必须带父目录前缀，否则 `use crate::ui::copy::detail_schema`
            # 会被当成 `views::detail_schema` 的接线证据（两者只是同名）。
            parent, tail = mp.rsplit("::", 1)
            ep, et = re.escape(parent), re.escape(tail)
            p1 = re.compile(ep + r"(?:::\w+)*::" + et + r"\b")
            p2 = re.compile(ep + r"::\{[^}]*\b" + et + r"\b[^}]*\}")
            hits = []
            for q, text in files.items():
                if q == p:
                    continue
                keep = prod[q]
                for i, line in enumerate(text.split("\n"), 1):
                    if i in keep and (p1.search(line) or p2.search(line)):
                        hits.append(f"{q.relative_to(SRC)}:{i}  {line.strip()[:70]}")
                        break
            if not hits:
                rows.append((t["id"], t["status"], rel, mp, has_comp, layer))
            elif "--explain" in sys.argv:
                for h in hits[:3]:
                    print(f"  [{t['id']}] {rel} HIT {h}")

    def emit(title: str, items, note: str):
        print(f"\n{title}")
        print(f"{'任务':<6}{'状态':<7}{'模块':<30}{'限定路径':<24}{'渲染层 c/i/v':<14}")
        print("-" * 84)
        for tid, st, rel, mp, _c, layer in items:
            short = rel.replace("crates/web/src/", "")
            # 全 0 = 没有渲染层，接线之前得先写 view!
            mark = f"{layer[0]}/{layer[1]}/{layer[2]}" + (
                "" if any(layer) else "  ← 无渲染层"
            )
            print(f"{tid:<6}{st:<7}{short:<30}{mp:<24}{mark:<14}")
        if not items:
            print("  (无)")
        print(f"  {note}")

    hard = [r for r in rows if r[4]]
    soft = [r for r in rows if not r[4]]
    emit(
        "第一轨——带 #[component] 且零限定路径引用（可直接判定未接线）：",
        hard,
        "组件没人调就不会渲染，这一轨没有合法例外。",
    )
    emit(
        "第二轨——不带组件且零限定路径引用（拿着 accept 再看渲染层列）：",
        soft,
        "本列只回答「有没有渲染层」，**不回答「该不该有」**——全 0 有两种成因，\n"
        "  只能靠读 accept 分开（实测：本轨 18 个全是 0/0/0，其中大部分是设计意图）。\n"
        "  accept 要求页面可见而计数全 0 = 缺渲染层，要补的是一整层 view!，不是接线\n"
        "  （本轮实测五项：heatmap / waterfall / scatter / a11y / scrollspy）。它们的\n"
        "  样式表就是渲染契约，类名与 Tone::class() / density_class() 逐字对得上，\n"
        "  删 CSS 等于扔掉已写完的一半设计。\n"
        "  accept 本来就在样式表或纯函数里的，0/0/0 是意图，不是缺口：CSS 守卫\n"
        "  （tokens / typography / layout / motion / elevation / palette / fonts 靠\n"
        "  @font-face 与 CSS 变量生效）、工具层（select::highlight / state::router）、\n"
        "  以及图在页上但视图换了手写的真 done（charts/donut / bars / axis / scale）。\n"
        "  拿 Rust 引用或本列判这三类是死代码，都会错。见 docs/bugfix/008。",
    )
    print(
        f"\n合计：{len(rows)} 个模块零限定路径引用（第一轨 {len(hard)}，第二轨 {len(soft)}）。"
        "其中状态为 done 的才是要处理的假完成。"
    )

    if "--artifact" in sys.argv:
        artifact_report(
            {tid for tid, _st, _rel, _mp, _c, _l in rows},
            {t["id"]: t for t in tasks},
            dist_arg(),
        )
    return 0


def dist_arg():
    """--dist PATH：worktree 里没有构建产物，拿另一个工作树的 dist 核是常态用法。"""
    if "--dist" in sys.argv:
        i = sys.argv.index("--dist")
        if i + 1 < len(sys.argv):
            return Path(sys.argv[i + 1])
    return ROOT / "crates/web/dist"


def artifact_report(suspects, by_id, dist):
    """第二层：拿上面的候选去构建产物里对一次，把「换实现」和「真没做」分开。

    为什么不拿全量任务扫：这一层慢（要读 5 MB wasm）而且只对「源码里看着像没接」
    的模块有信息量——已接线的没必要再核。
    """
    import glob

    wasm = sorted(glob.glob(str(dist / "*.wasm")))
    if not wasm:
        print(
            f"\n第二层——产物核对：没找到 {dist}/*.wasm。\n"
            "  这一层判的是最终产物，得先 just web（dist 不入库）；"
            "在 worktree 里跑可以加 --dist <另一个树的 crates/web/dist>。"
        )
        return
    blob = Path(wasm[0]).read_bytes()
    print(f"\n第二层——产物核对（{Path(wasm[0]).name}，{len(blob):,} B）")
    print(f"{'任务':<6}{'样式表':<30}{'类名':>5}{'零命中':>7}  判读")
    print("-" * 78)
    for tid in sorted(suspects):
        t = by_id.get(tid)
        if not t:
            continue
        for f in t.get("files", []):
            if not f.endswith(".css"):
                continue
            css = ROOT / f  # files 里存的是完整仓径，不能再拼 crates/web
            if not css.exists():
                print(f"{tid:<6}{f:<30}{'-':>5}{'-':>7}  样式表不存在")
                continue
            text = css.read_text()
            cls = sorted({c for c in re.findall(r"\.([a-z][a-z0-9_-]{3,})", text)})
            dead = [c for c in cls if blob.count(c.encode()) == 0]
            rel = f.replace("style/", "")
            if not cls:
                verdict = "无类名可判"
            elif len(dead) == len(cls):
                verdict = "整表无 DOM 产出——页面上真没这个东西"
            elif dead:
                verdict = f"部分死（{len(dead)}/{len(cls)}），不算整表"
            else:
                verdict = "类名都在——源码零引用但页面有，是换了实现"
            print(f"{tid:<6}{rel:<30}{len(cls):>5}{len(dead):>7}  {verdict}")
    print(
        "  读法：「整表无 DOM 产出」是硬结论；「类名都在」推翻了第一层的零引用判定。\n"
        "  拿 0 命中下结论前先确产物是新的：随便选一个已上线模块的类名核一下应有命中，"
        "\n  否则可能只是 dist 没重建。",
    )


if __name__ == "__main__":
    sys.exit(main())
