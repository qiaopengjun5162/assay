#!/usr/bin/env bash
# 报告文件名映射的跨端一致性门禁。
#
# 为什么需要这道门禁：`util::safe_id` 决定证据目录名和报告文件名，前端不依赖 core
# （core 带 ureq/rustls，进 wasm 不值当），于是 `model.rs::report_path` 把同一套
# 映射逐行复刻了一遍。改 core 的字符类或截断长度，后端产物照常生成、verify 全绿，
# 但页面上的 500 条报告链接会静默 404——浏览器只显示一个空页，没人会想到是
# 文件名规则分叉了。这道门禁把「两端规则逐字相同」变成 CI 里可判定的事实（D58）。
#
# 用法：
#   ./scripts/check-safe-id.sh             # 查本仓库
#   ./scripts/check-safe-id.sh --selftest  # 先证明检查器本身会红
#   ./scripts/check-safe-id.sh --root DIR  # 指定仓库根（自测用）
# 退出码：0 = 两端一致；1 = 规则漂移；2 = 解析不到规则（源码格式变了）。
set -euo pipefail
. "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/lib/py.sh"

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

exec python3 - "$@" <<'PY'
import re
import sys
import tempfile
from pathlib import Path

# (人话名字, 相对路径, 函数定位正则)。
SOURCES = [
    ("core 权威定义", "crates/judge/src/util.rs", r"pub fn safe_id\("),
    ("前端报告路径", "crates/web/src/model.rs", r"pub fn report_path\(&self\)"),
]

# 规则本体：字符映射 + 截断长度。去掉空白后逐字比对。
# 空白不能写死：`|c| {` 与 `})\n  .take(...)` 之间都有源码缩进。
RULE_PAT = r"\.map\(\|c\|\s*\{.*?\}\s*\)\s*\.take\(\s*\d+\s*\)"


class BadInput(Exception):
    """源码格式变了 / 文件不在了：检查器看不懂，不是门禁红。"""


def extract(root: Path, rel: str, fn_pattern: str, label: str) -> str:
    path = root / rel
    if not path.is_file():
        raise BadInput(f"{label} 的源文件不存在：{rel}")
    text = path.read_text(encoding="utf-8", errors="replace")
    fn = re.search(fn_pattern, text)
    if not fn:
        raise BadInput(f"{label} 里找不到函数定义（源码格式变了？）：{rel}")
    # 只看函数开头一段，免得误抓别处的 map/take。
    window = text[fn.start() : fn.start() + 600]
    rule = re.search(RULE_PAT, window, re.S)
    if not rule:
        raise BadInput(f"{label} 里找不到字符映射规则或截断长度（源码格式变了？）：{rel}")
    return re.sub(r"\s+", "", rule.group(0))


def check(root: Path) -> tuple[str, list[tuple[str, str, str]]]:
    values = [(label, rel, extract(root, rel, pat, label)) for label, rel, pat in SOURCES]
    return values[0][2], values


def scan(root: Path) -> int:
    try:
        authority, values = check(root)
    except BadInput as e:
        print(f"FAIL 输入不可读：{e}", file=sys.stderr)
        return 2

    print(f"报告文件名映射一致性：core 权威规则 = {authority}")
    for label, rel, value in values:
        mark = "OK  " if value == authority else "DIFF"
        print(f"  {mark} {label:<14} {rel:<34} {value}")
    if any(v != authority for _, _, v in values[1:]):
        print(
            "\n前端规则与 core 不一致。`util::safe_id` 是唯一权威定义："
            "改它必须同步 `model.rs::report_path`，否则报告链接会静默 404。",
            file=sys.stderr,
        )
        return 1
    print("  两端逐字一致。")
    return 0


# ── 自测：证明这道门禁真的会红 ────────────────────────────────────────
CORE_FIXTURE = '''pub fn safe_id(id: &str) -> String {
    id.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(64)
        .collect()
}
'''

WEB_FIXTURE = '''    pub fn report_path(&self) -> String {
        let name: String = self
            .id
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .take(64)
            .collect();
        format!("reports/{name}.md")
    }
'''

FIXTURE = {
    "crates/judge/src/util.rs": CORE_FIXTURE,
    "crates/web/src/model.rs": WEB_FIXTURE,
}


def write_fixture(root: Path, overrides: dict[str, str] | None = None) -> None:
    overrides = overrides or {}
    for rel, text in FIXTURE.items():
        path = root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(overrides.get(rel, text), encoding="utf-8")


def selftest() -> int:
    cases = [
        ("两端一致", {}, {}, 0),
        (
            "前端改了截断长度",
            {},
            {"crates/web/src/model.rs": WEB_FIXTURE.replace(".take(64)", ".take(32)")},
            1,
        ),
        (
            "前端改了字符类",
            {},
            {"crates/web/src/model.rs": WEB_FIXTURE.replace("c == '_'", "c == '+'")},
            1,
        ),
        (
            "前端改了替换字符",
            {},
            {"crates/web/src/model.rs": WEB_FIXTURE.replace("'_'", "'*'")},
            1,
        ),
        (
            "core 改了截断长度",
            {},
            {"crates/judge/src/util.rs": CORE_FIXTURE.replace(".take(64)", ".take(128)")},
            1,
        ),
        (
            "前端规则整段消失",
            {},
            {"crates/web/src/model.rs": '    pub fn report_path(&self) -> String {\n        format!("reports/{}.md", self.id)\n    }\n'},
            2,
        ),
        ("前端文件被删", {"crates/web/src/model.rs": None}, {}, 2),
    ]
    failed = 0
    with tempfile.TemporaryDirectory() as tmp:
        for i, (name, deleted, overrides, want_rc) in enumerate(cases):
            root = Path(tmp) / f"case{i}"
            write_fixture(root, overrides)
            for rel in deleted:
                (root / rel).unlink()
            # 预期内的 FAIL 与真红在流式输出里长得一样，先说明这一段是自测场景。
            if want_rc != 0:
                print(f"── 自测 {i + 1}/{len(cases)}：{name}（下面这行 FAIL 是预期内的）", file=sys.stderr)
            rc = scan(root)
            ok = rc == want_rc
            print(f"  {'PASS' if ok else 'FAIL'}  {name}：期望 rc={want_rc}，实际 rc={rc}")
            if not ok:
                failed += 1
    if failed:
        print(f"自测失败：{failed} / {len(cases)} 个场景没按预期反应", file=sys.stderr)
        return 1
    print(f"自测通过：{len(cases)} 个场景（含 {len(cases) - 1} 种破坏）都按预期反应")
    return 0


def main(argv: list[str]) -> int:
    root = Path(".")
    if "--root" in argv:
        root = Path(argv[argv.index("--root") + 1])
    root = root.resolve()
    if "--selftest" in argv:
        return selftest()
    return scan(root)


sys.exit(main(sys.argv[1:]))
PY
