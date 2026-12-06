#!/usr/bin/env python3
"""布局几何快照的收集与比对（W006）。

三个子命令：

  collect --probe <探针输出> --out <measured.json> [--width-free a,b]
      把 `ui-geom.sh` 从无头浏览器里量到的行转成 JSON。

  diff --baseline <基线> --measured <实测> [--tolerance 0.5]
      逐项比对，有超容差差异就退出 1。

  selftest
      用假数据证明 collect 收得下、diff 判得红。不碰浏览器，也不碰 dist——
      门禁的第一步是「门禁自己能被证明有约束力」，那一步不该被网络或渲染挡住。

量什么、为什么不量绝对位置与高度，写在 `scripts/ui-geom.sh` 的头部注释里。
这里只做两件机械事：行转 JSON、JSON 比差异。

—— 三条「不比」的规则（每条都对应一次假红）——

1. **不比高度**。卡片高度 = 内容换行后的文字高度；数据集改名、摘要长两行、
   字体度量在 macOS 与 Linux 间差 0.3px，都会让高度变。高度不是布局写坏了，
   是内容变了。真正的布局改动（padding / 字号 / 行高 / 圆角 / 边框）在别的
   字段上，一个都不会漏。

2. **不比命中数**。榜单多一条数据，`.board .row` 从 25 变 26。那也不是布局回归。
   但元素**从有到无**仍会被抓住：它的尺寸会从 1124 掉到 0，宽度字段当场红。

3. **不比行内元素的宽度**。`.chip` / `.brand` / `.sec-link` 的宽度就是文字宽度，
   换台机器字体不同就变。它们在 `width_free` 清单里，只比字号、内边距、圆角。
   清单由 `ui-geom.sh` 传进来并存进 JSON——唯一来源留在 shell 侧，这里不另写一份。

容差 0.5px 而不是 0：盒模型小数来自 `line-height: 1.5 × 15px` 这类乘算，以及
字体度量取整。0.5px 吸收这类误差，又远小于任何一处真改坏（改 padding 至少整像素）。
别往上调：调到 1px 时，1px 边框的增删就测不出来了，而那正是「看着差不多」的地方。
"""

import json
import sys
from pathlib import Path

# 一条 GEO 记录里的字段名，顺序与探针输出的列顺序一致。
# count 只用于诊断（「这个元素有没有」），不参与比对。
# lh 为 -1 表示 `line-height: normal`——那不是「0 行高」，是「由字体决定的未定值」，
# 用 -1 区分开：两边都是 -1 才算一致，一侧变号就说明有人把行高写死了。
FIELDS = ("count", "w", "fs", "lh", "pt", "pr", "pb", "pl", "mt", "mb", "bt", "br")
INT_FIELDS = {"count"}
DIAGNOSTIC_ONLY = {"count"}
GEO_PREFIX = "GEO|"
VIEW_PREFIX = "VIEW="
ERROR_PREFIX = "ERROR="
DONE_MARK = "===== DONE"


class ProbeError(Exception):
    """探针输出本身不合法（行错、字段数不对、页面报错）。"""


def collect(text: str, width_free=()) -> dict:
    """把探针输出转成 `{"width_free": [...], "views": {view: {selector: {...}}}}`。"""
    views: dict[str, dict] = {}
    current = None
    current_name = "?"

    for raw in text.splitlines():
        line = raw.strip()
        if not line or line == DONE_MARK:
            continue

        if line.startswith(ERROR_PREFIX):
            raise ProbeError(line)

        if line.startswith(VIEW_PREFIX):
            name = line[len(VIEW_PREFIX) :].strip()
            if not name:
                raise ProbeError("VIEW= 后面没有名字")
            if name in views:
                raise ProbeError(f"视图 {name} 出现了两次（探针拼错了）")
            current = views[name] = {}
            current_name = name
            continue

        if line.startswith(GEO_PREFIX):
            if current is None:
                raise ProbeError("GEO 行出现在任何 VIEW= 之前")
            parts = line.split("|")
            expected = 2 + len(FIELDS)
            if len(parts) != expected:
                raise ProbeError(
                    f"GEO 行应有 {expected} 列（GEO + 选择器 + {len(FIELDS)} 个值），"
                    f"实际 {len(parts)} 列：{line}"
                )
            selector = parts[1]
            if not selector:
                raise ProbeError("GEO 行的选择器是空的")
            if selector in current:
                raise ProbeError(f"视图 {current_name} 里选择器 {selector} 出现两次")
            entry = {}
            for field, value in zip(FIELDS, parts[2:]):
                try:
                    number = float(value)
                except ValueError:
                    raise ProbeError(
                        f"{selector} 的 {field} 不是数字：{value!r}"
                    ) from None
                entry[field] = int(number) if field in INT_FIELDS else round(number, 1)
            current[selector] = entry
            continue

        raise ProbeError(f"认不出的探针行：{line}")

    for name, selects in views.items():
        if not selects:
            raise ProbeError(f"视图 {name} 没有量到任何选择器")

    return {"width_free": sorted(set(width_free)), "views": views}


def diff(baseline: dict, measured: dict, tolerance: float) -> list[str]:
    """逐项比对，返回人类可读的差异列表。空列表 = 一致。"""
    changes: list[str] = []
    base_views = baseline.get("views", {})
    meas_views = measured.get("views", {})

    # 取并集而不是取一边：任一侧声明「这个元素的宽度不算」，就都不算。
    # 口径不一致时宁可少判，也不要在两边各按各的尺子量出假红。
    width_free = set(baseline.get("width_free", ())) | set(
        measured.get("width_free", ())
    )

    for name in sorted(set(base_views) | set(meas_views)):
        if name not in meas_views:
            changes.append(
                f"视图 {name}：基线有、实测没有（这个视图没被量到，门禁被削弱了）"
            )
            continue
        if name not in base_views:
            changes.append(
                f"视图 {name}：实测有、基线没登记（--update 前请人工看一眼）"
            )
            continue

        base_sel = base_views[name]
        meas_sel = meas_views[name]
        for selector in sorted(set(base_sel) | set(meas_sel)):
            if selector not in meas_sel:
                changes.append(f"{name} {selector}：基线有、实测没有（元素消失了）")
                continue
            if selector not in base_sel:
                changes.append(
                    f"{name} {selector}：实测有、基线没登记（新元素要登记进基线）"
                )
                continue

            base = base_sel[selector]
            meas = meas_sel[selector]
            skip_width = selector in width_free

            for field in FIELDS:
                if field in DIAGNOSTIC_ONLY:
                    continue
                if field == "w" and skip_width:
                    continue
                delta = meas[field] - base[field]
                if abs(delta) > tolerance:
                    changes.append(
                        f"{name} {selector} {field}：{base[field]} → {meas[field]}"
                        f"（{delta:+.1f}px）"
                    )

            # 元素从有到无：尺寸全归零，上面的循环已经报了；这里补一条人话，
            # 免得读者对着一行 `w：1124.0 → 0.0` 猜发生了什么。
            if base["count"] > 0 and meas["count"] == 0:
                changes.append(
                    f"{name} {selector}：这个元素不见了（命中 {base['count']} → 0）"
                )

    return changes


def write_json(obj: dict, path: Path) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        json.dumps(obj, ensure_ascii=False, indent=2, sort_keys=True) + "\n",
        encoding="utf-8",
    )


# ── selftest ────────────────────────────────────────────────────────────────
# 假数据刻意写成和真探针同一种形状：如果 collect 的格式和 ui-geom.sh 的输出漂了，
# 这里先红，而不是等到某天真跑起来才发现一条也读不到。

PROBE_OK = """\
VIEW=list
GEO|.wrap|1|1180.0|15.0|25.5|0.0|24.0|0.0|24.0|0.0|0.0|0.0|0.0
GEO|.topbar|1|1124.0|15.0|25.5|12.0|0.0|12.0|0.0|0.0|8.0|1.0|0.0
GEO|.chip|3|38.0|11.0|18.7|2.0|8.0|2.0|8.0|0.0|0.0|1.0|6.0
GEO|.deptcard|0|0.0|0.0|-1.0|0.0|0.0|0.0|0.0|0.0|0.0|0.0|0.0
===== DONE
VIEW=depts
GEO|.wrap|1|1180.0|15.0|25.5|0.0|24.0|0.0|24.0|0.0|0.0|0.0|0.0
GEO|.deptcard|12|273.5|15.0|25.5|12.0|12.0|12.0|12.0|0.0|0.0|1.0|10.0
===== DONE
"""

WIDTH_FREE = (".chip",)


def sample_views() -> dict:
    return collect(PROBE_OK, WIDTH_FREE)["views"]


def selftest() -> int:
    failures: list[str] = []

    def check(label: str, got, want) -> None:
        if got != want:
            failures.append(f"{label}：期望 {want!r}，实际 {got!r}")

    # 1. collect 收得下真探针的形状，且 -1 与 0 分得开。
    views = sample_views()
    check("视图个数", sorted(views), ["depts", "list"])
    check("list .topbar 宽度", views["list"][".topbar"]["w"], 1124.0)
    check("list .deptcard 命中数", views["list"][".deptcard"]["count"], 0)
    check("未定行高记 -1 而不是 0", views["list"][".deptcard"]["lh"], -1.0)
    check(
        "width_free 进了 JSON", collect(PROBE_OK, WIDTH_FREE)["width_free"], [".chip"]
    )

    base = {"width_free": sorted(WIDTH_FREE), "views": views}

    # 2. 行不合规要当场报错，不能安静地漏一条。
    for bad, why in (
        ("VIEW=list\nGEO|.wrap|1|1180.0\n", "列数不够"),
        (
            "VIEW=list\nGEO|.wrap|1|1180.0|15.0|25.5|0.0|24.0|0.0|24.0|0.0|0.0|0.0|0.0|0.0\n",
            "列数过多",
        ),
        ("GEO|.wrap|1|1|1|1|1|1|1|1|1|1|1|1\n", "GEO 在 VIEW 之前"),
        ("VIEW=list\nERROR=iframe 文档不可读\n", "页面报错"),
        ("VIEW=list\nGEO|.wrap|x|1|1|1|1|1|1|1|1|1|1|1\n", "非数字"),
    ):
        try:
            collect(bad)
        except ProbeError:
            pass
        else:
            failures.append(f"collect 应该拒绝「{why}」，却收下了")

    # 3. 同一份数据自比必须干净。
    check("自比无差异", diff(base, base, 0.5), [])

    # 4. 改小 .wrap 的 max-width 要判红——这正是任务 accept 里那一条。
    moved = json.loads(json.dumps(views))
    moved["list"][".wrap"]["w"] = 900.0
    changes = diff(base, {"width_free": sorted(WIDTH_FREE), "views": moved}, 0.5)
    check("改小 .wrap 判红条数", len(changes), 1)
    if changes and "w" not in changes[0]:
        failures.append(f"差异没说清是哪个字段：{changes[0]}")

    # 5. 行内元素的宽度变化不报（`.chip` 在 width_free 里），但它的内边距变化要报。
    chip_w = json.loads(json.dumps(views))
    chip_w["list"][".chip"]["w"] = 999.0
    check(
        "行内元素宽度不报",
        diff(base, {"width_free": sorted(WIDTH_FREE), "views": chip_w}, 0.5),
        [],
    )
    chip_pad = json.loads(json.dumps(views))
    chip_pad["list"][".chip"]["pl"] = 12.0
    check(
        "行内元素内边距要报",
        len(diff(base, {"width_free": sorted(WIDTH_FREE), "views": chip_pad}, 0.5)),
        1,
    )

    # 6. 命中数变化不报（数据多一条不是布局回归）……
    gained = json.loads(json.dumps(views))
    gained["list"][".chip"]["count"] = 40
    check(
        "命中数变化不报",
        diff(base, {"width_free": sorted(WIDTH_FREE), "views": gained}, 0.5),
        [],
    )
    # ……但元素整个消失要报，而且除了归零的尺寸还要有一个人话提示。
    gone = json.loads(json.dumps(views))
    for field in FIELDS:
        gone["list"][".topbar"][field] = 0
    changes = diff(base, {"width_free": sorted(WIDTH_FREE), "views": gone}, 0.5)
    if not any("不见了" in c for c in changes):
        failures.append(f"元素消失没有补人话提示：{changes}")

    # 7. 容差之内放过、之外判红（0.4 放过、0.6 判红，容差 0.5）。
    nudged = json.loads(json.dumps(views))
    nudged["list"][".wrap"]["w"] = 1180.4
    check(
        "容差内不报",
        diff(base, {"width_free": sorted(WIDTH_FREE), "views": nudged}, 0.5),
        [],
    )
    nudged["list"][".wrap"]["w"] = 1180.6
    check(
        "容差外报一条",
        len(diff(base, {"width_free": sorted(WIDTH_FREE), "views": nudged}, 0.5)),
        1,
    )

    # 8. 视图或元素消失要判红：静默少量一个视图，等于悄悄放行它。
    partial = json.loads(json.dumps(views))
    del partial["depts"]
    check(
        "少一个视图判红",
        len(diff(base, {"width_free": sorted(WIDTH_FREE), "views": partial}, 0.5)),
        1,
    )

    missing = json.loads(json.dumps(views))
    del missing["list"][".topbar"]
    check(
        "少一个选择器判红",
        len(diff(base, {"width_free": sorted(WIDTH_FREE), "views": missing}, 0.5)),
        1,
    )

    extra = json.loads(json.dumps(views))
    extra["list"][".brand"] = dict(extra["list"][".topbar"])
    check(
        "多一个选择器判红",
        len(diff(base, {"width_free": sorted(WIDTH_FREE), "views": extra}, 0.5)),
        1,
    )

    if failures:
        for line in failures:
            print(f"❌ {line}", file=sys.stderr)
        print(f"❌ 自测失败：{len(failures)} 项", file=sys.stderr)
        return 1
    print(
        "✅ 自测通过：collect 收得下探针输出；diff 判得出改小、消失与新增，"
        "且不会被行内宽度或数据条数带偏。"
    )
    return 0


# ── 入口 ────────────────────────────────────────────────────────────────────

USAGE = """\
用法：
  python3 scripts/ui-geom-diff.py collect --probe <文件> --out <文件> [--width-free a,b]
  python3 scripts/ui-geom-diff.py diff --baseline <文件> --measured <文件> [--tolerance 0.5]
  python3 scripts/ui-geom-diff.py selftest

退出码：0 通过；1 有差异；2 环境/参数问题。
"""

TAKES_VALUE = (
    "--probe",
    "--out",
    "--baseline",
    "--measured",
    "--tolerance",
    "--width-free",
)


def parse_args(argv: list[str]) -> dict:
    if not argv or argv[0] in ("-h", "--help"):
        print(USAGE, end="")
        raise SystemExit(2)
    command, rest = argv[0], argv[1:]
    opts = {"command": command, "tolerance": 0.5}
    i = 0
    while i < len(rest):
        flag = rest[i]
        if flag in TAKES_VALUE:
            if i + 1 >= len(rest):
                print(f"{flag} 需要一个参数", file=sys.stderr)
                raise SystemExit(2)
            opts[flag[2:].replace("-", "_")] = rest[i + 1]
            i += 2
            continue
        print(f"未识别的参数：{flag}", file=sys.stderr)
        raise SystemExit(2)
    if isinstance(opts["tolerance"], str):
        try:
            opts["tolerance"] = float(opts["tolerance"])
        except ValueError:
            print("--tolerance 需要一个小数", file=sys.stderr)
            raise SystemExit(2) from None
    if "width_free" in opts:
        opts["width_free"] = tuple(s for s in opts["width_free"].split(",") if s)
    return opts


def main(argv: list[str]) -> int:
    opts = parse_args(argv)

    if opts["command"] == "selftest":
        return selftest()

    if opts["command"] == "collect":
        for key in ("probe", "out"):
            if key not in opts:
                print(f"collect 需要 --{key}", file=sys.stderr)
                return 2
        try:
            text = Path(opts["probe"]).read_text(encoding="utf-8")
        except OSError as err:
            print(f"读不到探针输出：{err}", file=sys.stderr)
            return 2
        try:
            data = collect(text, opts.get("width_free", ()))
        except ProbeError as err:
            print(f"❌ 探针输出不合法：{err}", file=sys.stderr)
            return 2
        write_json(data, Path(opts["out"]))
        views = data["views"]
        total = sum(len(v) for v in views.values())
        print(f"收集完成：{len(views)} 个视图 / {total} 条尺寸 → {opts['out']}")
        return 0

    if opts["command"] == "diff":
        for key in ("baseline", "measured"):
            if key not in opts:
                print(f"diff 需要 --{key}", file=sys.stderr)
                return 2
        try:
            baseline = json.loads(Path(opts["baseline"]).read_text(encoding="utf-8"))
            measured = json.loads(Path(opts["measured"]).read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError) as err:
            print(f"读不到比对输入：{err}", file=sys.stderr)
            return 2
        if baseline.get("version") != measured.get("version"):
            print(
                f"❌ 两份快照的 version 不同"
                f"（{baseline.get('version')} vs {measured.get('version')}），"
                "格式变了要重新生成基线",
                file=sys.stderr,
            )
            return 2
        if baseline.get("viewport") != measured.get("viewport"):
            print(
                f"❌ 视口不同（{baseline.get('viewport')} vs {measured.get('viewport')}）："
                "换尺子就要重新生成基线",
                file=sys.stderr,
            )
            return 2
        changes = diff(baseline, measured, opts["tolerance"])
        if not changes:
            views = baseline.get("views", {})
            total = sum(len(v) for v in views.values())
            print(
                f"✅ 布局几何一致：{len(views)} 个视图 / {total} 条尺寸，"
                f"视口 {baseline.get('viewport')}，容差 {opts['tolerance']}px"
            )
            return 0
        print(
            f"❌ 布局几何有 {len(changes)} 处超容差变化（容差 {opts['tolerance']}px）："
        )
        for line in changes:
            print(f"  - {line}")
        print()
        print(
            "改对了就 bash scripts/ui-geom.sh --update 重写基线，并在提交里说明为什么。"
        )
        print("改坏了就改回去——基线只在人工确认过的形态上前进。")
        return 1

    print(f"未识别的子命令：{opts['command']}", file=sys.stderr)
    print(USAGE, end="", file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
