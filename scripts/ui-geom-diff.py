#!/usr/bin/env python3
"""布局几何快照的收集与比对（W006 / W091）。

子命令：

  collect --probe <探针输出> --out <measured.json> --tier <档> --viewport <WxH>
          --tolerance <px> [--width-free a,b]
      把 `ui-geom.sh` 从无头浏览器里量到的行转成**一档**的快照。

  diff --baseline <基线> --measured <实测> [--tolerance 0.5]
      逐项比对一档快照，有超容差差异就退出 1。

  upgrade --baseline <旧基线> --out <新基线>
      把 W091 之前的单档基线（顶层 `views`）升成三档容器里的 `1280` 一档，
      数据逐字节照搬。跑两次必须逐字节相同——它是「旧数据不许丢」的机械保证。

  selftest
      用假数据证明 collect 收得下、diff 判得红、旧基线升得上去。
      不碰浏览器，也不碰 dist——门禁的第一步是「门禁自己能被证明有约束力」，
      那一步不该被网络或渲染挡住。

量什么、为什么不量绝对位置与高度，写在 `scripts/ui-geom.sh` 的头部注释里。
这里只做机械事：行转 JSON、JSON 比差异、旧格式搬家。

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

「同一档」的口径（W091）：版本、档位、视口、容差四项都从基线里读着比，
任一不同就是换了一把尺子，退出 2 而不是把两套数硬拉在一起。

—— 跳过（W091）——

三档里有些视图 / 断点组合本来就量不到（窄屏把某块整段收起、平板下某页还没有
内容）。它不该按「元素消失」判死，也不该静默放过：量不到时探针发 `SKIP=<视图>|<原因>`，
如实写进快照的 `skipped`，比对时计入跳过数；只有**基线量到、这次却跳过**
（布局真的塌了）或**基线跳过、这次量到**（布局变了，该前进基线）才算差异。

容差 0.5px 而不是 0：盒模型小数来自 `line-height: 1.5 × 15px` 这类乘算，以及
字体度量取整。0.5px 吸收这类误差，又远小于任何一处真改坏（改 padding 至少整像素）。
窄档的百分比 / 网格轨道会把 0.1px 的取整放大成整像素，所以每档各带一份容差
（见 `ui-geom.sh` 的档位表），不是全局放宽。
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
SKIP_PREFIX = "SKIP="
ERROR_PREFIX = "ERROR="
DONE_MARK = "===== DONE"

# 当前快照格式。1 = W006 的单档裸结构（顶层 views）；2 = W091 的多档容器。
# 旧文件不会被拒，只在内存里升级——升级失败才算错。
CURRENT_VERSION = 2
LEGACY_VERSION = 1


class ProbeError(Exception):
    """探针输出本身不合法（行错、字段数不对、页面报错）。"""


class SnapshotError(Exception):
    """快照 / 基线结构不合法，或两把尺子不同。"""


def collect(text: str, width_free=(), tier: str = "", viewport: str = "",
            tolerance: float = 0.5) -> dict:
    """把探针输出转成 ``{"views": ..., "skipped": ...}`` 形式的一档快照。"""
    views: dict[str, dict] = {}
    skipped: dict[str, str] = {}
    current = None
    current_name = "?"

    for raw in text.splitlines():
        line = raw.strip()
        if not line or line == DONE_MARK:
            continue

        if line.startswith(ERROR_PREFIX):
            raise ProbeError(line)

        if line.startswith(SKIP_PREFIX):
            # 视图级的跳过：出现在该视图的 VIEW= 之后、下一条 VIEW= 之前。
            # 跳过意味着这个视图一条 GEO 也不会来，把它从 views 里撤走（否则会剩一个
            # 空的视图，撞上下面「没有量到任何选择器」的检查）。
            if current is None:
                raise ProbeError("SKIP 行出现在任何 VIEW= 之前")
            if not views[current_name]:
                del views[current_name]
                current = None
            reason = line[len(SKIP_PREFIX):].split("|", 1)[-1].strip()
            skipped[current_name] = reason or "未说明原因"
            continue

        if line.startswith(VIEW_PREFIX):
            name = line[len(VIEW_PREFIX):].strip()
            if not name:
                raise ProbeError("VIEW= 后面没有名字")
            if name in views or name in skipped:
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
            # 只有 SKIP 行、没有 GEO 行的视图：名字进了 skipping，不该留在 views 里。
            raise ProbeError(f"视图 {name} 没有量到任何选择器")

    # 既没量到也没说跳过的视图，探针根本没报——单独提示。
    return {
        "version": CURRENT_VERSION,
        "tier": tier,
        "viewport": viewport,
        "tolerance": tolerance,
        "width_free": sorted(set(width_free)),
        "skipped": skipped,
        "views": views,
    }


def diff(baseline: dict, measured: dict, tolerance: float) -> list[str]:
    """逐项比对同一档的两份快照，返回人类可读的差异列表。空列表 = 一致。"""
    changes: list[str] = []
    base_views = baseline.get("views", {})
    meas_views = measured.get("views", {})
    base_skip = baseline.get("skipped", {}) or {}
    meas_skip = measured.get("skipped", {}) or {}

    # 取并集而不是取一边：任一侧声明「这个元素的宽度不算」，就都不算。
    # 口径不一致时宁可少判，也不要在两边各按各的尺子量出假红。
    width_free = set(baseline.get("width_free", ())) | set(
        measured.get("width_free", ())
    )

    for name in sorted(set(base_views) | set(meas_views) | set(base_skip) | set(meas_skip)):
        if name in meas_skip:
            # 本档量不到：基线也跳过才正常，否则是布局变了。
            if name in base_skip:
                continue
            if name in base_views:
                changes.append(
                    f"视图 {name}：基线量到过，本档跳过（{meas_skip[name]}）——这一档少了它"
                )
            else:
                changes.append(
                    f"视图 {name}：实测跳过、基线没登记（{meas_skip[name]}），--update 前进"
                )
            continue
        if name in base_skip:
            changes.append(
                f"视图 {name}：基线登记为跳过，现在量到了，--update 前进"
            )
            continue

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


# ── 基线容器：旧单档 → 三档 ─────────────────────────────────────────────────
# W091 之前基线只有一份 1280 的数，顶层就是 `views`。人类一条条确认过那些数字，
# 换个文件布局就把它们丢了，等于让下一次改动从零建立参照。
# 所以旧结构不被拒绝：`upgrade` 把整段原样搬进 `tiers["1280"]`，别的键一个不动。

def tier_of(viewport: str) -> str:
    """`1280x900` → `1280`。档位键就是宽度，和 `ui-geom.sh` 的档位表同口径。"""
    width = str(viewport).split("x", 1)[0].strip()
    if not width.isdigit():
        raise SnapshotError(f"视口字段认不出宽度：{viewport!r}")
    return width


def load_baseline(path: Path) -> tuple[dict, bool]:
    """读基线，返回 `(tiers, was_legacy)`。旧结构在内存里升级，磁盘不动。"""
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except OSError as err:
        raise SnapshotError(f"读不到基线：{err}") from None
    except json.JSONDecodeError as err:
        raise SnapshotError(f"基线不是合法 JSON：{err}") from None

    if not isinstance(data, dict):
        raise SnapshotError("基线顶层必须是对象")

    if "tiers" in data:
        tiers = data["tiers"]
        if not isinstance(tiers, dict) or not tiers:
            raise SnapshotError("基线的 tiers 是非空对象才有意义")
        version = data.get("version")
        if version != CURRENT_VERSION:
            raise SnapshotError(
                f"基线 version={version!r}，容器结构要 {CURRENT_VERSION}"
            )
        for key, snap in tiers.items():
            if not isinstance(snap, dict) or "views" not in snap:
                raise SnapshotError(f"基线档 {key} 缺 views")
            snap.setdefault("tier", key)
            snap.setdefault("skipped", {})
        return tiers, False

    # 旧结构：顶层就是一份快照。
    if "views" in data:
        version = data.get("version")
        if version not in (None, LEGACY_VERSION):
            raise SnapshotError(
                f"基线 version={version!r}，既不是旧单档 {LEGACY_VERSION} 也不是容器 {CURRENT_VERSION}"
            )
        key = tier_of(data.get("viewport", ""))
        snap = dict(data)
        snap["version"] = CURRENT_VERSION
        snap["tier"] = key
        snap.setdefault("skipped", {})
        return {key: snap}, True

    raise SnapshotError("基线既没有 tiers 也没有 views，认不出格式")


def wrap(tiers: dict) -> dict:
    return {"version": CURRENT_VERSION, "tiers": tiers}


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

# 窄档：`depts` 整页在 390 下还没做完，探针明确说跳过。
PROBE_SKIP = """\
VIEW=list
GEO|.wrap|1|342.0|15.0|25.5|0.0|12.0|0.0|12.0|0.0|0.0|0.0|0.0
===== DONE
VIEW=depts
SKIP=depts|窄屏下部门卡片整段收起
===== DONE
"""

WIDTH_FREE = (".chip",)


def sample(tier="1280", text=PROBE_OK) -> dict:
    return collect(text, WIDTH_FREE, tier=tier, viewport=f"{tier}x900")


def selftest() -> int:
    failures: list[str] = []

    def check(label: str, got, want) -> None:
        if got != want:
            failures.append(f"{label}：期望 {want!r}，实际 {got!r}")

    # 1. collect 收得下真探针的形状，且 -1 与 0 分得开。
    snap = sample()
    views = snap["views"]
    check("视图个数", sorted(views), ["depts", "list"])
    check("list .topbar 宽度", views["list"][".topbar"]["w"], 1124.0)
    check("list .deptcard 命中数", views["list"][".deptcard"]["count"], 0)
    check("未定行高记 -1 而不是 0", views["list"][".deptcard"]["lh"], -1.0)
    check("width_free 进了 JSON", snap["width_free"], [".chip"])
    check("档位进 JSON", snap["tier"], "1280")

    base = snap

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
        ("VIEW=list\n", "视图只有名字、一条也没量"),
        ("SKIP=list|早于任何视图\n", "SKIP 在 VIEW 之前"),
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
    changes = diff(base, {"views": moved}, 0.5)
    check("改小 .wrap 判红条数", len(changes), 1)
    if changes and "w" not in changes[0]:
        failures.append(f"差异没说清是哪个字段：{changes[0]}")

    # 5. 行内元素的宽度变化不报（`.chip` 在 width_free 里），但它的内边距变化要报。
    chip_w = json.loads(json.dumps(views))
    chip_w["list"][".chip"]["w"] = 999.0
    check("行内元素宽度不报", diff(base, {"views": chip_w}, 0.5), [])
    chip_pad = json.loads(json.dumps(views))
    chip_pad["list"][".chip"]["pl"] = 12.0
    check(
        "行内元素内边距要报",
        len(diff(base, {"views": chip_pad}, 0.5)),
        1,
    )

    # 6. 命中数变化不报（数据多一条不是布局回归）……
    gained = json.loads(json.dumps(views))
    gained["list"][".chip"]["count"] = 40
    check("命中数变化不报", diff(base, {"views": gained}, 0.5), [])
    # ……但元素整个消失要报，而且除了归零的尺寸还要有一个人话提示。
    gone = json.loads(json.dumps(views))
    for field in FIELDS:
        gone["list"][".topbar"][field] = 0
    changes = diff(base, {"views": gone}, 0.5)
    if not any("不见了" in c for c in changes):
        failures.append(f"元素消失没有补人话提示：{changes}")

    # 7. 容差之内放过、之外判红（0.4 放过、0.6 判红，容差 0.5）。
    nudged = json.loads(json.dumps(views))
    nudged["list"][".wrap"]["w"] = 1180.4
    check("容差内不报", diff(base, {"views": nudged}, 0.5), [])
    nudged["list"][".wrap"]["w"] = 1180.6
    check("容差外报一条", len(diff(base, {"views": nudged}, 0.5)), 1)

    # 8. 视图或元素消失要判红：静默少量一个视图，等于悄悄放行它。
    partial = json.loads(json.dumps(views))
    del partial["depts"]
    check("少一个视图判红", len(diff(base, {"views": partial}, 0.5)), 1)

    missing = json.loads(json.dumps(views))
    del missing["list"][".topbar"]
    check("少一个选择器判红", len(diff(base, {"views": missing}, 0.5)), 1)

    extra = json.loads(json.dumps(views))
    extra["list"][".brand"] = dict(extra["list"][".topbar"])
    check("多一个选择器判红", len(diff(base, {"views": extra}, 0.5)), 1)

    # 9. 跳过：两侧都跳过不报；基线量到过、现在跳过要报；基线跳过、现在量到要报。
    skip_snap = sample("390", PROBE_SKIP)
    check("跳过只记名字、不进 views", sorted(skip_snap["skipped"]), ["depts"])
    check(
        "跳过原因原样保留",
        skip_snap["skipped"]["depts"],
        "窄屏下部门卡片整段收起",
    )
    both = {
        "views": {"list": skip_snap["views"]["list"]},
        "skipped": {"depts": "窄屏下部门卡片整段收起"},
    }
    now = dict(both)
    check("两侧都跳过不报", diff(both, now, 0.5), [])

    was_measured = {"views": views, "skipped": {}}
    skips = diff(was_measured, skip_snap, 0.5)
    check("基线量到过、本档跳过要报", bool(skips), True)
    if not any("本档跳过" in c for c in skips):
        failures.append("跳过没有说清是这一档少了它")
    if not any("现在量到了" in c for c in diff(skip_snap, was_measured, 0.5)):
        failures.append("基线跳过、现在量到，没有提示前进基线")

    # 10. 每档容差独立：同一处 1.2px 在 0.5 档红、在 1.5 档过。
    wide = json.loads(json.dumps(views))
    wide["list"][".wrap"]["w"] = 1181.2
    check("0.5 档 1.2px 判红", len(diff(base, {"views": wide}, 0.5)), 1)
    check("1.5 档 1.2px 放过", diff(base, {"views": wide}, 1.5), [])

    # 11. 旧单档基线升得上去，且数据一条不丢、逐字节可复现。
    legacy = {
        "version": 1,
        "viewport": "1280x900",
        "width_free": [".chip"],
        "views": views,
    }
    with __import__("tempfile").TemporaryDirectory() as tmp:
        old = Path(tmp) / "b.json"
        write_json(legacy, old)
        tiers, was_legacy = load_baseline(old)
        check("旧基线被认成 legacy", was_legacy, True)
        check("旧基线只落在 1280 一档", sorted(tiers), ["1280"])
        check("旧基线的数一条不丢", tiers["1280"]["views"], views)
        check("旧基线带上档位键", tiers["1280"]["tier"], "1280")
        check("旧基线补上空 skipped", tiers["1280"]["skipped"], {})
        check("升级后版本是 2", tiers["1280"]["version"], 2)

        up = Path(tmp) / "u.json"
        write_json(wrap(tiers), up)
        again = up.read_bytes()
        write_json(wrap(load_baseline(up)[0]), up)
        check("升级幂等（第二次逐字节相同）", up.read_bytes(), again)
        check("升级后的档仍能直接比", diff(load_baseline(up)[0]["1280"], base, 0.5), [])

        # 12. 认不出的结构要拒，不要猜。
        for obj, why in (
            ({"tiers": {}}, "tiers 空对象"),
            ({"zork": 1}, "既没有 tiers 也没有 views"),
            ({"version": 2, "views": views}, "有 views 却顶着容器版本"),
            ({"version": 1, "viewport": "宽x窄", "views": views}, "视口没有宽度"),
        ):
            bad = Path(tmp) / "bad.json"
            write_json(obj, bad)
            try:
                load_baseline(bad)
            except SnapshotError:
                pass
            else:
                failures.append(f"load_baseline 应该拒绝「{why}」，却收下了")

    # 13. 命令层：换尺子（视口 / 档位 / 容差）要退出 2，不给硬拉在一起的余地。
    with __import__("tempfile").TemporaryDirectory() as tmp:
        import contextlib
        import io

        def run_diff(base_obj, meas_obj, tol=0.5, loose=False, key="1280"):
            b = Path(tmp) / "b.json"
            m = Path(tmp) / "m.json"
            write_json(wrap({key: base_obj}), b)
            write_json(meas_obj, m)
            argv = ["diff", "--baseline", str(b), "--measured", str(m),
                    "--tolerance", str(tol)]
            if loose:
                argv.append("--loose-tolerance")
            with contextlib.redirect_stdout(io.StringIO()), \
                    contextlib.redirect_stderr(io.StringIO()):
                return main(argv)

        check("同档同尺子退出 0", run_diff(base, base), 0)
        check("容差被改动退出 2", run_diff(base, base, tol=2.0), 2)
        check("显式换容差放行", run_diff(base, base, tol=2.0, loose=True), 0)
        check(
            "视口被改动退出 2",
            run_diff(base, dict(base) | {"viewport": "390x844"}),
            2,
        )
        check(
            "档位被改动退出 2",
            run_diff(base, dict(base) | {"tier": "820"}),
            2,
        )
        check(
            "基线里没有这一档退出 2",
            run_diff(base, base, key="820"),
            2,
        )

    if failures:
        for line in failures:
            print(f"❌ {line}", file=sys.stderr)
        print(f"❌ 自测失败：{len(failures)} 项", file=sys.stderr)
        return 1
    print(
        "✅ 自测通过：collect 收得下探针输出与跳过；diff 判得出改小、消失与新增，"
        "且不会被行内宽度或数据条数带偏；每档容差独立；旧单档基线升级后一条不丢、可重复。"
    )
    return 0


# ── 入口 ────────────────────────────────────────────────────────────────────

USAGE = """\
用法：
  python3 scripts/ui-geom-diff.py collect --probe <文件> --out <文件> --tier <档> \
--viewport <WxH> [--tolerance 0.5] [--width-free a,b]
  python3 scripts/ui-geom-diff.py diff --baseline <文件> --measured <文件> \
[--tolerance 0.5] [--loose-tolerance]
  python3 scripts/ui-geom-diff.py upgrade --baseline <旧文件> --out <新文件>
  python3 scripts/ui-geom-diff.py selftest

退出码：0 通过；1 有差异；2 环境/参数问题。
"""

FLAGS = ("--loose-tolerance",)

TAKES_VALUE = (
    "--probe",
    "--out",
    "--baseline",
    "--measured",
    "--tolerance",
    "--width-free",
    "--tier",
    "--viewport",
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
        if flag in FLAGS:
            opts[flag[2:].replace("-", "_")] = True
            i += 1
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


def read_measured(path: Path) -> dict:
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as err:
        raise SnapshotError(f"读不到比对输入：{err}") from None


def cmd_diff(opts: dict) -> int:
    for key in ("baseline", "measured"):
        if key not in opts:
            print(f"diff 需要 --{key}", file=sys.stderr)
            return 2
    try:
        measured = read_measured(Path(opts["measured"]))
        tiers, was_legacy = load_baseline(Path(opts["baseline"]))
    except SnapshotError as err:
        print(f"❌ {err}", file=sys.stderr)
        return 2

    tier = str(measured.get("tier", ""))
    if not tier:
        print("❌ 实测快照没有档位（tier 字段）", file=sys.stderr)
        return 2
    if tier not in tiers:
        print(
            f"❌ 基线里没有 {tier} 这一档（有：{'、'.join(sorted(tiers)) or '无'}）："
            f"这一档还没建基线，先 bash scripts/ui-geom.sh --update --tier {tier}",
            file=sys.stderr,
        )
        return 2

    base = tiers[tier]
    if measured.get("version") != base.get("version"):
        print(
            f"❌ 两份快照的 version 不同（{base.get('version')} vs "
            f"{measured.get('version')}），格式变了要重新生成基线",
            file=sys.stderr,
        )
        return 2
    if base.get("tier") != tier:
        print(f"❌ 基线档位记为 {base.get('tier')!r}，实测是 {tier!r}", file=sys.stderr)
        return 2
    if base.get("viewport") != measured.get("viewport"):
        print(
            f"❌ 视口不同（{base.get('viewport')} vs {measured.get('viewport')}）："
            f"换尺子就要重新生成基线",
            file=sys.stderr,
        )
        return 2
    # 基线里记着这一档该用的容差；显式 --tolerance 是人工换尺子，放行但要把
    # 输出里的容差说清楚（下面每条差异都带着它）。
    if not opts.get("loose_tolerance") and abs(
        float(base.get("tolerance", measured.get("tolerance", opts["tolerance"])))
        - float(opts["tolerance"])
    ) > 1e-9:
        print(
            f"❌ 容差不同（基线 {base.get('tolerance')} vs 本次 {opts['tolerance']}）："
            f"同一档要用同一把尺子；确认要换就加 --loose-tolerance",
            file=sys.stderr,
        )
        return 2

    changes = diff(base, measured, opts["tolerance"])
    skipped = len(measured.get("skipped", {}) or {})
    skip_note = f"，跳过 {skipped} 个视图" if skipped else ""
    stale = "（基线是旧单档结构，跑一次 --update 换成容器）" if was_legacy else ""
    if not changes:
        views = base.get("views", {})
        total = sum(len(v) for v in views.values())
        print(
            f"✅ 档 {tier} 布局几何一致：{len(views)} 个视图 / {total} 条尺寸，"
            f"视口 {base.get('viewport')}，容差 {opts['tolerance']}px{skip_note}{stale}"
        )
        return 0
    print(
        f"❌ 档 {tier} 有 {len(changes)} 处超容差变化（容差 {opts['tolerance']}px{skip_note}）："
    )
    for line in changes:
        print(f"  - {line}")
    print()
    print(
        "改对了就 bash scripts/ui-geom.sh --update --tier "
        f"{tier} 重写这一档，并在提交里说明为什么。"
    )
    print("改坏了就改回去——基线只在人工确认过的形态上前进。")
    return 1


def cmd_collect(opts: dict) -> int:
    for key in ("probe", "out", "tier", "viewport"):
        if key not in opts:
            print(f"collect 需要 --{key}", file=sys.stderr)
            return 2
    try:
        text = Path(opts["probe"]).read_text(encoding="utf-8")
    except OSError as err:
        print(f"读不到探针输出：{err}", file=sys.stderr)
        return 2
    try:
        data = collect(
            text,
            opts.get("width_free", ()),
            tier=str(opts["tier"]),
            viewport=str(opts["viewport"]),
            tolerance=float(opts["tolerance"]),
        )
    except ProbeError as err:
        print(f"❌ 探针输出不合法：{err}", file=sys.stderr)
        return 2
    write_json(data, Path(opts["out"]))
    views = data["views"]
    total = sum(len(v) for v in views.values())
    skipped = len(data["skipped"])
    print(
        f"收集完成：档 {opts['tier']}，{len(views)} 个视图 / {total} 条尺寸，"
        f"跳过 {skipped} 个视图 → {opts['out']}"
    )
    return 0


def cmd_upgrade(opts: dict) -> int:
    for key in ("baseline", "out"):
        if key not in opts:
            print(f"upgrade 需要 --{key}", file=sys.stderr)
            return 2
    try:
        tiers, was_legacy = load_baseline(Path(opts["baseline"]))
    except SnapshotError as err:
        print(f"❌ {err}", file=sys.stderr)
        return 2
    write_json(wrap(tiers), Path(opts["out"]))
    if was_legacy:
        print(
            f"已升级成容器结构，旧数据原样落在 {('、'.join(sorted(tiers)))} 档：{opts['out']}"
        )
    else:
        print(f"已是容器结构，重写一遍（幂等）：{opts['out']}")
    return 0


def main(argv: list[str]) -> int:
    opts = parse_args(argv)

    if opts["command"] == "selftest":
        return selftest()
    if opts["command"] == "collect":
        return cmd_collect(opts)
    if opts["command"] == "diff":
        return cmd_diff(opts)
    if opts["command"] == "upgrade":
        return cmd_upgrade(opts)

    print(f"未识别的子命令：{opts['command']}", file=sys.stderr)
    print(USAGE, end="", file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
