#!/usr/bin/env python3
"""判「这次改动是不是纯版本 bump」：是则返回 0，否则返回 1。

release-please 的版本 PR 只动版本记账文件：根 `Cargo.toml` 的 version 行、
`Cargo.lock` 里 assay* 各包的 version 行、`.release-please-manifest.json`
与 `.release-please-version`。版本号是常量，不参与任何判定逻辑，因此这类
改动不可能改变 core 变异体的捕获结论（见 D112）——CI 的 changes 门禁据此
跳过变异分片，其余改动一律照跑。

判据是内容级、不是路径级：
  · 变更文件集合必须 ⊆ 四个版本记账文件，外加任意 `.md`（CHANGELOG / ROADMAP
    目录是 release-please 必改的，且 `.md` 在 CI 的 non_doc 口径里本来就不触发
    变异，这里保持一致）；
  · `Cargo.toml` 的每一行变更都必须是  version = "x.y.z"  形式（允许
    release-please 的 `# x-release-please-version` 行尾注释）；
  · `Cargo.lock` 的每一行变更都必须是 assay* 包（assay / assay-core /
    assay-cli / assay-api / assay-web）的 version 行——`name`、`checksum`
    以及任何非 assay 包的行变化一律拒绝。

反向要求：依赖升级、新增依赖、feature 开关必须返回 1（照跑变异）。那是
最该跑变异的情形——换依赖等于换代码形态，变异结论真可能变。自测里专门
钉了「serde_json 版本变化必须照跑」这一例。

用法：
    python3 scripts/version-only-diff.py --base <rev> --head <rev>
    python3 scripts/version-only-diff.py --selftest
"""

from __future__ import annotations

import re
import subprocess
import sys

# 版本记账文件的完整白名单。集合之外出现任何一个文件都直接拒绝。
VERSION_FILES = {
    "Cargo.toml",
    "Cargo.lock",
    ".release-please-manifest.json",
    ".release-please-version",
}

# workspace 内会被 release-please 一起 bump 的包名（Cargo.lock 的 assay* 条目）。
ASSAY_PACKAGES = {"assay", "assay-core", "assay-cli", "assay-api", "assay-web"}

NAME_RE = re.compile(r'^\s*name\s*=\s*"([^"]+)"\s*$')
VERSION_RE = re.compile(r'^\s*version\s*=\s*"[^"]*"\s*(?:#.*)?$')


def git(args: list[str]) -> str:
    return subprocess.run(
        ["git", *args], capture_output=True, text=True, check=True
    ).stdout


def changed_files(base: str, head: str) -> list[str]:
    out = git(["diff", "--name-only", base, head])
    return [line.strip() for line in out.splitlines() if line.strip()]


def judge(changed: list[str], diff: str) -> tuple[bool, str]:
    """纯函数：文件清单 + 统一 diff 文本 → (是否纯版本 bump, 理由)。

    不自带任何 IO，selftest 直接喂样例文本；这样判据本身可以被逐例钉住，
    不必依赖真实仓库状态。
    """
    if not changed:
        return False, "没有文件变化"
    # `.md` 不参与判定：CI 的 non_doc 口径已经过滤掉它们（D104），release-please
    # 也必改 CHANGELOG.md / ROADMAP.md。这里允许任意 .md，不收窄成具体两个文件——
    # 收窄了下次 release-please 换文件名又是静默假红。
    outside = sorted(f for f in set(changed) - VERSION_FILES if not f.endswith(".md"))
    if outside:
        shown = ", ".join(outside[:5])
        more = f"（共 {len(outside)} 个）" if len(outside) > 5 else ""
        return False, f"版本记账文件之外还有改动：{shown}{more}"
    if "Cargo.toml" not in changed and "Cargo.lock" not in changed:
        # 只有 .release-please-* ：它们本身就是版本记录，内容任意都放行。
        return True, "只改了 .release-please-* 版本记录文件"

    cur_file = ""
    cur_pkg = ""  # Cargo.lock 当前 [[package]] 的 name（含上下文行跟踪）
    for raw in diff.splitlines():
        if raw.startswith("diff --git "):
            cur_file = raw.split(" b/", 1)[-1].strip()
            cur_pkg = ""
            continue
        if raw.startswith("@@"):
            cur_pkg = ""
            continue
        if raw.startswith(("index ", "--- ", "+++ ")):
            continue
        if not raw:
            continue
        tag, body = raw[0], raw[1:]
        if tag == " ":
            # 上下文行也参与 package 名跟踪：hunk 里 ` name = "assay"` 决定了
            # 紧随其后的 -/+ version 行属于哪个包。
            m = NAME_RE.match(body)
            if m:
                cur_pkg = m.group(1)
            continue
        if tag not in "+-":
            continue
        if cur_file == "Cargo.toml":
            if not VERSION_RE.match(body):
                return False, f"Cargo.toml 的变更不是版本行：{body.strip()[:80]}"
            continue
        if cur_file == "Cargo.lock":
            if NAME_RE.match(body):
                return False, "Cargo.lock 的包名（name）发生了变化"
            if VERSION_RE.match(body):
                if cur_pkg not in ASSAY_PACKAGES:
                    who = cur_pkg or "未知包"
                    return False, f"Cargo.lock 里非 assay 包的版本变化（{who}）"
                continue
            return False, f"Cargo.lock 的变更不是 assay 包的版本行：{body.strip()[:80]}"
        # 调用方只 diff Cargo.toml / Cargo.lock；出现别的文件说明用法变了，保守拒绝。
        return False, f"预期之外的文件进入了 diff：{cur_file}"
    return True, "所有变更都是版本号"


# —— selftest 样例 ——

TOML_BUMP = """diff --git a/Cargo.toml b/Cargo.toml
index 1111111..2222222 100644
--- a/Cargo.toml
+++ b/Cargo.toml
@@ -8,7 +8,7 @@
 [workspace.package]
-version = "0.2.21"
+version = "0.2.22"
"""

LOCK_BUMP = """diff --git a/Cargo.lock b/Cargo.lock
index 3333333..4444444 100644
--- a/Cargo.lock
+++ b/Cargo.lock
@@ -1,7 +1,7 @@
 [[package]]
 name = "assay"
-version = "0.2.21"
+version = "0.2.22"
"""

LOCK_DEP_UPGRADE = """diff --git a/Cargo.lock b/Cargo.lock
index 3333333..4444444 100644
--- a/Cargo.lock
+++ b/Cargo.lock
@@ -20,7 +20,7 @@
 [[package]]
 name = "serde_json"
-version = "1.0.154"
+version = "1.0.157"
"""

TOML_DEP_ADD = """diff --git a/Cargo.toml b/Cargo.toml
--- a/Cargo.toml
+++ b/Cargo.toml
@@ -30,3 +30,4 @@
 [workspace.dependencies]
 serde = { version = "1", features = ["derive"] }
+base64 = "0.22"
"""

LOCK_CHECKSUM = """diff --git a/Cargo.lock b/Cargo.lock
--- a/Cargo.lock
+++ b/Cargo.lock
@@ -1,7 +1,7 @@
 [[package]]
 name = "assay"
 version = "0.2.22"
-checksum = "aaaa"
+checksum = "bbbb"
"""

LOCK_NAME_CHANGE = """diff --git a/Cargo.lock b/Cargo.lock
--- a/Cargo.lock
+++ b/Cargo.lock
@@ -1,7 +1,7 @@
 [[package]]
-name = "assay-core"
+name = "assay-core-renamed"
 version = "0.2.22"
"""

# release-please 在 Cargo.toml 的 version 行尾留 `# x-release-please-version` 标记。
TOML_BUMP_COMMENT = """diff --git a/Cargo.toml b/Cargo.toml
index 1111111..2222222 100644
--- a/Cargo.toml
+++ b/Cargo.toml
@@ -8,7 +8,7 @@
 [workspace.package]
-version = "0.2.21" # x-release-please-version
+version = "0.2.22" # x-release-please-version
"""

# #315 的真实形状：release-please 的版本 PR 带 CHANGELOG / ROADMAP 两份 .md。
RELEASE_PR_SHAPE = (
    [
        ".release-please-manifest.json",
        ".release-please-version",
        "CHANGELOG.md",
        "Cargo.lock",
        "Cargo.toml",
        "ROADMAP.md",
    ],
    TOML_BUMP_COMMENT + LOCK_BUMP,
)


def selftest() -> int:
    cases = [
        (
            "纯版本 bump（Cargo.toml + Cargo.lock）",
            ["Cargo.toml", "Cargo.lock"],
            TOML_BUMP + LOCK_BUMP,
            True,
        ),
        ("只改 .release-please-version", [".release-please-version"], "", True),
        ("release PR 真实形状（带 CHANGELOG / ROADMAP）", *RELEASE_PR_SHAPE, True),
        ("依赖升级 serde_json（必须照跑）", ["Cargo.lock"], LOCK_DEP_UPGRADE, False),
        ("新增依赖（Cargo.toml 加一行）", ["Cargo.toml"], TOML_DEP_ADD, False),
        ("Cargo.lock 的 checksum 变化", ["Cargo.lock"], LOCK_CHECKSUM, False),
        ("Cargo.lock 的包名变化", ["Cargo.lock"], LOCK_NAME_CHANGE, False),
        ("混入源码改动", ["Cargo.toml", "crates/core/src/checks.rs"], TOML_BUMP, False),
        ("空改动", [], "", False),
    ]
    failed = 0
    for label, files, diff, want in cases:
        got, why = judge(files, diff)
        ok = got == want
        if not ok:
            failed += 1
        mark = "PASS" if ok else "FAIL"
        expect = "跳过" if want else "照跑"
        actual = "跳过" if got else "照跑"
        print(f"{mark} {label}（期望{expect}，实际{actual}）：{why}")
    print(f"selftest：{len(cases) - failed}/{len(cases)} 通过")
    return 0 if failed == 0 else 1


def main(argv: list[str]) -> int:
    if "--selftest" in argv:
        return selftest()
    base = ""
    head = ""
    args = argv[:]
    while args:
        arg = args.pop(0)
        if arg == "--base" and args:
            base = args.pop(0)
        elif arg == "--head" and args:
            head = args.pop(0)
        else:
            print(f"未知或不完整参数：{arg}", file=sys.stderr)
            return 2
    if not base or not head:
        print(
            "用法：version-only-diff.py --base <rev> --head <rev> | --selftest",
            file=sys.stderr,
        )
        return 2
    changed = changed_files(base, head)
    diff = git(["diff", base, head, "--", "Cargo.toml", "Cargo.lock"])
    ok, why = judge(changed, diff)
    prefix = "纯版本 bump，跳过变异：" if ok else "不是纯版本 bump，变异照跑："
    print(prefix + why)
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
