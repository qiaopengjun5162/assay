#!/usr/bin/env python3
"""判「这次改动是不是纯版本 bump」：是则返回 0，否则返回 1。

release-please 的版本 PR 只动版本记账文件：根 `Cargo.toml` 的 version 行、
`Cargo.lock` 里 workspace 成员各包的 version 行、`.release-please-manifest.json`
与 `.release-please-version`。版本号是常量，不参与任何判定逻辑，因此这类
改动不可能改变 core 变异体的捕获结论（见 D112）——CI 的 changes 门禁据此
跳过变异分片，其余改动一律照跑。

判据是内容级、不是路径级：
  · 变更文件集合必须 ⊆ 四个版本记账文件，外加任意 `.md`（CHANGELOG / ROADMAP
    目录是 release-please 必改的，且 `.md` 在 CI 的 non_doc 口径里本来就不触发
    变异，这里保持一致）；
  · `Cargo.toml` 的每一行变更都必须是  version = "x.y.z"  形式（允许
    release-please 的 `# x-release-please-version` 行尾注释）；
  · `Cargo.lock` 的每一行变更都必须是 **workspace 成员包**的 version 行。那份名单
    从 `--head` 那一版的 `Cargo.toml` members 现读，脚本里**不持有写死的包名集合**——
    它是这次发版洞的第三份写死名单，见 D140 与 `docs/bugfix/014`。`name`、`checksum`
    以及依赖包的行变化一律拒绝。

反向要求：依赖升级、新增依赖、feature 开关必须返回 1（照跑变异）。那是
最该跑变异的情形——换依赖等于换代码形态，变异结论真可能变。自测里专门
钉了「serde_json 版本变化必须照跑」与「名字像 assay 但不在名单内也照跑」
两例：写死名单的失效方向只会是「多跑」，不会放走非版本改动。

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

# Cargo.lock 里允许变版本的包名**由 head 的 workspace 成员现读**（见
# `workspace_package_names`），这里不再持有名单。写死的那五个（里面还有一个不存在的
# `assay-cli`）漏了 `assay-judge`（#402）与 `assay-gates`（#404）：config 补齐、发版 PR
# 真的开始一起抬六个包之后，这份名单会把每一次纯 bump 判成「非 assay 包版本变化」，
# 白跑 8 片变异。补锁提交 `7fabc64b` 就是第一个实测样本（见 D140 与 docs/bugfix/014）。
MEMBERS_RE = re.compile(r"members\s*=\s*\[(.*?)\]", re.S)
STRING_RE = re.compile(r'"([^"]+)"')
PKG_NAME_RE = re.compile(r'^\s*name\s*=\s*"([^"]+)"', re.M)

NAME_RE = re.compile(r'^\s*name\s*=\s*"([^"]+)"\s*$')
VERSION_RE = re.compile(r'^\s*version\s*=\s*"[^"]*"\s*(?:#.*)?$')


def git(args: list[str]) -> str:
    return subprocess.run(
        ["git", *args], capture_output=True, text=True, check=True
    ).stdout


def changed_files(base: str, head: str) -> list[str]:
    out = git(["diff", "--name-only", base, head])
    return [line.strip() for line in out.splitlines() if line.strip()]


def judge(changed: list[str], diff: str, lock_packages: frozenset[str]) -> tuple[bool, str]:
    """纯函数：文件清单 + 统一 diff 文本 + 允许变版本的包名 → (是否纯版本 bump, 理由)。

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
                if cur_pkg not in lock_packages:
                    who = cur_pkg or "未知包"
                    return False, f"Cargo.lock 里变了版本的包不在 workspace 名单内（{who}）"
                continue
            return False, f"Cargo.lock 的变更不是版本行：{body.strip()[:80]}"
        # 调用方只 diff Cargo.toml / Cargo.lock；出现别的文件说明用法变了，保守拒绝。
        return False, f"预期之外的文件进入了 diff：{cur_file}"
    return True, "所有变更都是版本号"


def workspace_package_names(root_toml: str, member_tomls: dict[str, str]) -> set[str]:
    """从 workspace 根 `Cargo.toml` 的 members 与各成员的文件内容推出包名集合。

    纯函数（文本进、集合出），真实读取在 `main()` 里。**任何一处读不到就返回空集**：
    调用方据此走「没量到 → 变异照跑」，那是更红的方向，不会把非版本改动放过去。
    成员 `Cargo.toml` 里第一个顶层 `name =` 就是 `[package]` 的名字，`[[bin]]` 的
    同名条目在它之后，取第一个即可（与 `check-release-pr.sh` 的 `-m1` 同一口径）。
    """
    m = MEMBERS_RE.search(root_toml)
    if not m:
        return set()
    names: set[str] = set()
    for path in STRING_RE.findall(m.group(1)):
        text = member_tomls.get(path)
        if text is None:
            return set()
        nm = PKG_NAME_RE.search(text)
        if not nm:
            return set()
        names.add(nm.group(1))
    return names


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

LOCK_BUMP_NEW_PKG = """diff --git a/Cargo.lock b/Cargo.lock
index 3333333..4444444 100644
--- a/Cargo.lock
+++ b/Cargo.lock
@@ -143,7 +143,7 @@
 [[package]]
 name = "assay-gates"
-version = "0.2.28"
+version = "0.2.29"
"""

LOCK_BUMP_FOREIGN = """diff --git a/Cargo.lock b/Cargo.lock
index 3333333..4444444 100644
--- a/Cargo.lock
+++ b/Cargo.lock
@@ -143,7 +143,7 @@
 [[package]]
 name = "assay-fork"
-version = "0.9.0"
+version = "0.9.1"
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


ROOT_SAMPLE = """[workspace]
members = [
  "crates/judge",
  "crates/cli",
]
"""

MEMBER_SAMPLES = {
    "crates/judge": '[package]\nname = "assay-judge"\nversion.workspace = true\n',
    "crates/cli": '[package]\nname = "assay"\nversion.workspace = true\n\n[[bin]]\nname = "assay"\n',
}


def selftest() -> int:
    # 名单由调用方给：这里摆一份「当前 workspace 的六个包」，真实值由 main() 现读。
    lock_packages = frozenset(
        {
            "assay",
            "assay-core",
            "assay-api",
            "assay-web",
            "assay-judge",
            "assay-gates",
        }
    )
    cases = [
        (
            "纯版本 bump（Cargo.toml + Cargo.lock）",
            ["Cargo.toml", "Cargo.lock"],
            TOML_BUMP + LOCK_BUMP,
            True,
        ),
        ("只改 .release-please-version", [".release-please-version"], "", True),
        ("release PR 真实形状（带 CHANGELOG / ROADMAP）", *RELEASE_PR_SHAPE, True),
        ("新 crate 进了 workspace 就该被认出来（assay-gates 变版本）",
         ["Cargo.lock"], LOCK_BUMP_NEW_PKG, True),
        ("名字像 assay 但不在名单内（必须照跑）", ["Cargo.lock"], LOCK_BUMP_FOREIGN, False),
        ("依赖升级 serde_json（必须照跑）", ["Cargo.lock"], LOCK_DEP_UPGRADE, False),
        ("新增依赖（Cargo.toml 加一行）", ["Cargo.toml"], TOML_DEP_ADD, False),
        ("Cargo.lock 的 checksum 变化", ["Cargo.lock"], LOCK_CHECKSUM, False),
        ("Cargo.lock 的包名变化", ["Cargo.lock"], LOCK_NAME_CHANGE, False),
        ("混入源码改动", ["Cargo.toml", "crates/core/src/checks.rs"], TOML_BUMP, False),
        ("空改动", [], "", False),
    ]
    failed = 0
    for label, files, diff, want in cases:
        got, why = judge(files, diff, lock_packages)
        ok = got == want
        if not ok:
            failed += 1
        mark = "PASS" if ok else "FAIL"
        expect = "跳过" if want else "照跑"
        actual = "跳过" if got else "照跑"
        print(f"{mark} {label}（期望{expect}，实际{actual}）：{why}")
    print(f"judge 用例：{len(cases) - failed}/{len(cases)} 通过")

    # 名单推导：正常、缺文件、没有 members 三种形状各一条。缺任何一种都会让
    # 「发版 PR 白跑变异」或「非版本改动被放行」重新出现，所以三向都钉。
    derive_cases = [
        ("members 正常推出两个包", workspace_package_names(ROOT_SAMPLE, MEMBER_SAMPLES),
         {"assay-judge", "assay"}),
        ("少一份成员文件 → 空集（宁可照跑）",
         workspace_package_names(ROOT_SAMPLE, {"crates/judge": MEMBER_SAMPLES["crates/judge"]}),
         set()),
        ("根 Cargo.toml 没有 members → 空集",
         workspace_package_names("[workspace]\nexcluded = []\n", MEMBER_SAMPLES), set()),
    ]
    bad = 0
    for label, got, want in derive_cases:
        if got != want:
            bad += 1
            print(f"FAIL {label}：得到 {sorted(got)}，期望 {sorted(want)}")
    print(f"名单推导：{len(derive_cases) - bad}/{len(derive_cases)} 通过")
    return 0 if (failed == 0 and bad == 0) else 1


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
    # 名单从 head 那一版现读：本地工作树可能停在别的分支，写死的名单正是这次的坑。
    # 读不到就退 1（变异照跑）——这个脚本的「没量到」方向是更严，不是更松。
    try:
        root_toml = git(["show", f"{head}:Cargo.toml"])
        members = MEMBERS_RE.search(root_toml)
        member_paths = STRING_RE.findall(members.group(1)) if members else []
        member_tomls = {p: git(["show", f"{head}:{p}/Cargo.toml"]) for p in member_paths}
    except subprocess.CalledProcessError as err:
        print(f"读不到 workspace 成员（{err.stderr.strip()[:80]}），按「没量到」处理：变异照跑",
              file=sys.stderr)
        return 1
    lock_packages = frozenset(workspace_package_names(root_toml, member_tomls))
    if not lock_packages:
        print("没从 head 的 Cargo.toml 推出包名，按「没量到」处理：变异照跑", file=sys.stderr)
        return 1
    ok, why = judge(changed, diff, lock_packages)
    prefix = "纯版本 bump，跳过变异：" if ok else "不是纯版本 bump，变异照跑："
    print(prefix + why)
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
