#!/usr/bin/env python3
"""提交前判重：工作区里这些改动，主干是不是已经有了。

为什么需要它：多个窗口并行开工时，另一个窗口可能已经做完并推送。此时提交只会
制造一份逐字节相同的补丁——PR 上多出一段重复 diff，合并时还要人工判断归属。
实际发生过一次：169 个文件当自己的活提交，结果与主干 f796314 / 20bc6af 逐字节
相同，两笔提交全部作废。

判据是 blob SHA，不是行数。行数会把「本地版本比主干旧」误判成「有独有内容」：
文档类改动本地少 153 行，看着像删改，其实只是本地还没拿到主干的追加。

退出码：0 有本地独有内容（可以提交）／1 全部主干已有（停手）／2 用法或环境错误。
"""

from __future__ import annotations

import subprocess
import sys
import tempfile
import textwrap
from pathlib import Path

DEFAULT_TRUNK = "refactor/raw-table"
_ROOT = None


def root():
    """当前目录所在仓库的根。status 输出的路径总相对仓库根，比对也必须以它为准。"""
    global _ROOT
    if _ROOT is None:
        p = subprocess.run(
            ["git", "rev-parse", "--show-toplevel"], capture_output=True, text=True
        )
        _ROOT = Path(p.stdout.strip()) if p.returncode == 0 else Path.cwd()
    return _ROOT


def git(args, cwd=None, binary=False):
    return subprocess.run(
        ["git", *args], cwd=cwd or root(), capture_output=True, text=not binary
    )


def usage():
    print("用法：python3 scripts/dup-check.py [选项] [路径...]")
    print()
    print("  --trunk=<name>  与哪个远端分支比对（默认 refactor/raw-table）")
    print("  --offline       不 fetch，直接用本地 origin/<name>")
    print("  --selftest      用临时仓库验证判据本身")
    print()
    print("不给路径时检查整个工作区；全部主干已有则退出 1。")


def fetch(name):
    p = git(["fetch", "-q", "origin", name])
    if p.returncode != 0:
        lines = (p.stderr or "").strip().splitlines()
        print(
            f"  ⚠ fetch 失败，改用本地 origin/{name}：{lines[-1] if lines else ''}",
            file=sys.stderr,
        )


def changes(pathspecs):
    """工作区相对 HEAD 的改动（含未跟踪）。rename 只取新路径。"""
    raw = git(["status", "--porcelain=v1", "-z", "--", *pathspecs], binary=True).stdout
    if not isinstance(raw, bytes):
        raw = raw.encode()
    out, parts, i = [], raw.split(b"\0"), 0
    while i < len(parts):
        entry = parts[i]
        if not entry:
            i += 1
            continue
        xy = entry[:2].decode()
        out.append((xy, entry[3:].decode()))
        i += 2 if (xy[0] in "RC" or xy[1] in "RC") else 1
    return out


def worktree_blob(path):
    p = git(["hash-object", "--", path])
    return p.stdout.strip() if p.returncode == 0 else None


def trunk_blob(ref, path):
    p = git(["rev-parse", f"{ref}:{path}"])
    return p.stdout.strip() if p.returncode == 0 else None


def head_blob(path):
    p = git(["rev-parse", f"HEAD:{path}"])
    return p.stdout.strip() if p.returncode == 0 else None


def check(pathspecs, name, offline):
    if not offline:
        fetch(name)
    ref = f"origin/{name}"
    probe = git(["rev-parse", "--verify", "-q", ref])
    if probe.returncode != 0:
        print(f"找不到 {ref}。先 git fetch，或用 --trunk=<name>。", file=sys.stderr)
        return 2
    head = probe.stdout.strip()[:7]

    entries = changes(pathspecs)
    if not entries:
        print(f"主干 {ref} @ {head}")
        print("工作区没有改动。")
        ahead = git(["rev-list", "--count", f"{ref}..HEAD"]).stdout.strip()
        if ahead and ahead != "0":
            print(f"  但 HEAD 领先主干 {ahead} 个提交，查是否已有同样补丁：")
            print(f"    git cherry -v {ref} HEAD    # 前缀 - 表示主干已有")
        return 0

    same, stale, own = [], [], []
    # 主干在本地 HEAD 之后改过哪些文件：这些文件本地再改，多半只是没同步。
    # 没有这条会误把「本地旧文案」当成「本地新工作」——实测 3 个过时文档
    # （SZ_APPKEY vs SZ_APP_KEY）就这样被判成独有内容，提交上去等于回退修正。
    behind = git(["rev-list", "--count", f"HEAD..{ref}"]).stdout.strip()
    trunk_moved = set()
    if behind != "0":
        trunk_moved = set(git(["diff", "--name-only", "HEAD", ref]).stdout.splitlines())

    for _, path in entries:
        wt, tr = worktree_blob(path), trunk_blob(ref, path)
        if wt is None and tr is not None:
            own.append((path, "本地删除，主干还有"))
        elif wt is not None and tr is None:
            own.append((path, "主干没有"))
        elif wt == tr:
            same.append(path)
        # 只有「本地 HEAD 里已经有这个文件」才可能是落后：本地在新建一个主干
        # 也有同名文件的新版本，那是自己的内容，不该被当成没同步。
        elif path in trunk_moved and head_blob(path) is not None:
            stale.append(path)
        else:
            own.append((path, "与主干不同"))

    print(f"主干 {ref} @ {head}（本地落后 {behind} 个提交）")
    print(
        f"  改动 {len(entries)} 个文件：主干已有 {len(same)}，"
        f"本地落后 {len(stale)}，本地独有 {len(own)}"
    )
    if own:
        for path, why in own[:10]:
            print(f"    + {path}  （{why}）")
        if len(own) > 10:
            print(f"    … 另有 {len(own) - 10} 个")
        print("结论：有本地独有内容，可以提交。")
        return 0
    if stale:
        for path in stale[:10]:
            print(f"    ! {path}  （主干后来改过它）")
        if len(stale) > 10:
            print(f"    … 另有 {len(stale) - 10} 个")
        print("结论：本地内容落后于主干，提交会把这些文件改回旧版。先同步再动手。")
        return 1
    for path in same[:5]:
        print(f"    = {path}")
    if len(same) > 5:
        print(f"    … 另有 {len(same) - 5} 个")
    print(f"结论：这 {len(same)} 个文件主干上都有同样内容，提交只会重复。停手。")
    return 1


def selftest():
    script = str(Path(__file__).resolve())
    failures = 0

    def case(name, expect, setup):
        nonlocal failures
        with tempfile.TemporaryDirectory() as tmp:
            d = Path(tmp)

            def g(*args):
                subprocess.run(["git", *args], cwd=d, check=True, capture_output=True)

            g("init", "-q", "-b", "main")
            g("config", "user.email", "t@example.invalid")
            g("config", "user.name", "t")
            (d / "base.txt").write_text("base\n")
            g("add", ".")
            g("commit", "-qm", "base")
            setup(g, d)
            p = subprocess.run(
                [sys.executable, script, "--offline", "--trunk=trunk"],
                cwd=d,
                capture_output=True,
                text=True,
            )
            ok = p.returncode == expect
            failures += 0 if ok else 1
            mark = "ok  " if ok else "FAIL"
            print(f"  {mark} {name}（期望退出 {expect}，实得 {p.returncode}）")
            if not ok:
                print(textwrap.indent(p.stdout + p.stderr, "      "))

    def trunk_has_a(g, d):
        """主干多一个 a.txt，本地回到没有它的那一版。"""
        (d / "a.txt").write_text("A\n")
        g("add", ".")
        g("commit", "-qm", "trunk adds a.txt")
        g("update-ref", "refs/remotes/origin/trunk", "HEAD")
        g("reset", "--hard", "HEAD~1")

    def s_same(g, d):
        trunk_has_a(g, d)
        (d / "a.txt").write_text("A\n")  # 未跟踪，但主干有逐字相同的一份

    def s_diff(g, d):
        trunk_has_a(g, d)
        (d / "a.txt").write_text("A2\n")

    def s_new(g, d):
        trunk_has_a(g, d)
        (d / "b.txt").write_text("B\n")

    def s_delete(g, d):
        (d / "a.txt").write_text("A\n")
        g("add", ".")
        g("commit", "-qm", "local has a")
        g("update-ref", "refs/remotes/origin/trunk", "HEAD")
        (d / "a.txt").unlink()

    def s_clean(g, d):
        trunk_has_a(g, d)

    def s_stale(g, d):
        """本地改过，但主干也改过同一文件——本地那份是旧的。"""
        (d / "a.txt").write_text("A\n")
        g("add", ".")
        g("commit", "-qm", "local adds a")
        (d / "a.txt").write_text("A2\n")
        g("add", ".")
        g("commit", "-qm", "trunk edits a")
        g("update-ref", "refs/remotes/origin/trunk", "HEAD")
        g("reset", "--hard", "HEAD~1")
        (d / "a.txt").write_text("A3\n")

    case("未跟踪文件与主干逐字相同 → 停手", 1, s_same)
    case("同路径内容不同 → 可提交", 0, s_diff)
    case("主干没有的新文件 → 可提交", 0, s_new)
    case("本地删除主干有的文件 → 可提交", 0, s_delete)
    case("工作区干净 → 0 并提示 cherry", 0, s_clean)
    case("本地内容落后主干 → 停手", 1, s_stale)

    print(f"\n自测：{'全绿' if failures == 0 else f'{failures} 项失败'}")
    return 0 if failures == 0 else 1


def main(argv):
    paths, name, offline = [], DEFAULT_TRUNK, False
    for arg in argv:
        if arg == "--offline":
            offline = True
        elif arg.startswith("--trunk="):
            name = arg.split("=", 1)[1]
        elif arg == "--selftest":
            return selftest()
        elif arg in ("-h", "--help"):
            usage()
            return 0
        elif arg.startswith("-"):
            print(f"未知选项：{arg}", file=sys.stderr)
            usage()
            return 2
        else:
            paths.append(arg)
    return check(paths or ["."], name, offline)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
