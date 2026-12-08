#!/usr/bin/env bash
# 证据哈希字节序的跨端一致性门禁。
#
# 为什么需要这道门禁：core 里 `EVIDENCE_SPLIT` 是唯一权威定义，但 web crate 刻意
# 不依赖 core（core 带 ureq/rustls，拉进 wasm 会撑大产物），所以浏览器重算、
# 复制给评委的命令、线上终检三处只能各持一份字面量副本。副本漂移不会编译失败：
# `verify-evidence` 照样绿，而浏览器和终检会把 500 条证据全判成「被动过」——
# 路演现场「在浏览器里重算」那一步会当场翻车。这道门禁把「四端逐字相同」
# 变成 CI 里可判定的事实。见 docs/DECISIONS.md D57。
#
# 用法：
#   ./scripts/check-evidence-marker.sh             # 查本仓库
#   ./scripts/check-evidence-marker.sh --selftest  # 先证明检查器本身会红
#   ./scripts/check-evidence-marker.sh --root DIR  # 指定仓库根（自测用）
# 退出码：0 = 四端一致；1 = 有副本漂移；2 = 解析不到字面量（源码格式变了）。
set -euo pipefail
. "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/lib/py.sh"

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

exec python3 - "$@" <<'PY'
import re
import sys
import tempfile
from pathlib import Path

# (人话名字, 相对路径, 定位正则)。
# 正则刻意带上下文（如 `; cat preview.json`）：verify.rs 的测试断言里
# 也写着 `printf '...'`，只抓 `printf` 会拿测试文本当实现，制造假绿。
SOURCES = [
    (
        "core 权威定义",
        "crates/core/src/evidence.rs",
        r'pub const EVIDENCE_SPLIT[^=]*=\s*b"([^"]*)";',
    ),
    (
        "浏览器重算",
        "crates/web/src/views/detail.rs",
        r'extend_from_slice\(b"([^"]*)"\)',
    ),
    (
        "复制给评委的命令",
        "crates/web/src/verify.rs",
        r"printf '([^']*)'; cat preview\.json",
    ),
    (
        "线上终检",
        "scripts/verify-live.sh",
        r"printf '([^']*)'; cat ",
    ),
]


class BadInput(Exception):
    """源码格式变了 / 文件不在了：检查器看不懂，不是门禁红。"""


def extract(root: Path, rel: str, pattern: str, label: str) -> str:
    path = root / rel
    if not path.is_file():
        raise BadInput(f"{label} 的源文件不存在：{rel}")
    text = path.read_text(encoding="utf-8", errors="replace")
    m = re.search(pattern, text)
    if not m:
        raise BadInput(f"{label} 里找不到分隔符字面量（源码格式变了？）：{rel}")
    return m.group(1)


def check(root: Path) -> tuple[str, list[tuple[str, str, str]], list[tuple[str, str, str]]]:
    values = [(label, rel, extract(root, rel, pat, label)) for label, rel, pat in SOURCES]
    authority = values[0][2]
    bad = [(label, rel, v) for label, rel, v in values[1:] if v != authority]
    return authority, values, bad


def scan(root: Path) -> int:
    try:
        authority, values, bad = check(root)
    except BadInput as e:
        print(f"FAIL 输入不可读：{e}", file=sys.stderr)
        return 2

    print(f"证据哈希字节序一致性：core 权威值 = {authority!r}")
    for label, rel, value in values:
        mark = "OK  " if value == authority else "DIFF"
        print(f"  {mark} {label:<16} {rel:<38} {value!r}")

    if bad:
        print(
            f"\n{len(bad)} 处与 core 不一致。core 的 `EVIDENCE_SPLIT` 是唯一权威定义；"
            "改它必须同步浏览器重算、复制命令与线上终检三处，否则浏览器会把全部证据判成「被动过」。",
            file=sys.stderr,
        )
        return 1
    print("  四端逐字一致。")
    return 0


# ── 自测：证明这道门禁真的会红 ────────────────────────────────────────
# 项目规矩：没验过会红的门禁等于没有门禁。
FIXTURE = {
    "crates/core/src/evidence.rs": 'pub const EVIDENCE_SPLIT: &[u8] = b"\\n--split--\\n";\n',
    "crates/web/src/views/detail.rs": 'buf.extend_from_slice(b"\\n--split--\\n");\n',
    "crates/web/src/verify.rs": "(cat detail.json; printf '\\n--split--\\n'; cat preview.json) | shasum -a 256\n",
    "scripts/verify-live.sh": "printf '\\n--split--\\n'; cat \"$dest\"\n",
}


def write_fixture(root: Path, overrides: dict[str, str] | None = None) -> None:
    overrides = overrides or {}
    for rel, text in FIXTURE.items():
        path = root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(overrides.get(rel, text), encoding="utf-8")


def selftest() -> int:
    cases = [
        ("四端一致", {}, {}, 0),
        (
            "core 改了分隔符",
            {},
            {"crates/core/src/evidence.rs": 'pub const EVIDENCE_SPLIT: &[u8] = b"\\n==HEAD==\\n";\n'},
            1,
        ),
        (
            "浏览器重算漂移",
            {},
            {"crates/web/src/views/detail.rs": 'buf.extend_from_slice(b"\\n--WRONG--\\n");\n'},
            1,
        ),
        (
            "复制命令漂移",
            {},
            {"crates/web/src/verify.rs": "(cat detail.json; printf '\\n--NO--\\n'; cat preview.json) | shasum -a 256\n"},
            1,
        ),
        (
            "线上终检漂移",
            {},
            {"scripts/verify-live.sh": "printf '\\n--BAD--\\n'; cat \"$dest\"\n"},
            1,
        ),
        (
            "副本字面量被删",
            {},
            {"crates/web/src/views/detail.rs": "buf.extend_from_slice(&marker);\n"},
            2,
        ),
        (
            "副本文件被删",
            {"crates/web/src/verify.rs": None},
            {},
            2,
        ),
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
