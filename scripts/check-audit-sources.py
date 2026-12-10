#!/usr/bin/env python3
"""核 `docs/audit/sources/` 的三方一致：清单 ↔ 磁盘快照 ↔ 笔记引用。

为什么需要它：28 份政策笔记的凭据从「只有 URL」变成「URL + 抓取日 + 原始字节 +
SHA-256」之后，凭据本身也需要有人守。四种情况都会让凭据悄悄失效，而且**都不会让
任何已有门禁红**：

1. 清单里有、磁盘上没有 —— 快照被删或没抓下来。引用还在，凭据没了。
2. 磁盘上有、清单里没有 —— 孤儿文件。可能是手工放进来的，也可能是清单被改过。
3. 两边哈希不同 —— 快照被改。凭据钉的是「我们读到的那一版」，改了就不是那一版了。
4. `digest` 与 `entries` 对不上 —— 清单被手改。聚合哈希是「这批凭据是哪一版」的身份。

这四条与不变量 12（`web/manifest.json` 的四种红）同构，只是对象不同：那边是发布
产物，这边是调研凭据。刻意不合并成一道——`verify-bundle` 扫的是 `web/`，把政策
快照塞进去会让「发布产物」与「调研笔记」混在一张清单里。

另外两条管的是**登记表本身**：

5. 笔记里出现的 URL 既不在 `fetch` 里、也不匹配任何 `exempt` —— 有人写了一篇新笔记，
   引了来源却忘了登记。这条是这道门禁最常触发的一条，也是它存在的核心理由：
   凭据的价值在于**没有漏**，而漏登记不会有任何报错。
6. `exempt` 的理由太短 —— 豁免必须有说服力。「不需要」三个字能豁免任何东西。

**不核**笔记里引用的原句是否逐字出现在快照里：笔记是转述（实测「建成100个以上」
原文无空格、「200余个参考应用场景」笔记写作「200 余个场景」），拿转述去搜原文会
逼人把笔记改成逐字抄录，那是把笔记降级成镜像。

本门禁**不联网**：它只核已落盘的东西自洽，所以能进 `just check`。抓取要联网，
由 `scripts/fetch-audit-sources.py` 负责，不进门禁。

用法：
  python3 scripts/check-audit-sources.py            # 核对，有不一致就退出码 1
  python3 scripts/check-audit-sources.py --selftest # 造坏样本，断言抓得住

退出码：0 一致；1 不一致；2 环境问题（文件读不到 / schema 不认）。
"""

from __future__ import annotations

import hashlib
import json
import pathlib
import re
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
AUDIT_DIR = ROOT / "docs" / "audit"
SRC_DIR = AUDIT_DIR / "sources"
REGISTRY = SRC_DIR / "registry.json"
MANIFEST = SRC_DIR / "manifest.json"
SNAPSHOTS = SRC_DIR / "snapshots"

REGISTRY_SCHEMA = "assay-audit-sources/v1"
MANIFEST_SCHEMA = "assay-audit-sources-manifest/v1"

# 豁免理由的最低长度（去空白后）。参照 `.cargo/mutants.toml` 的 EXCLUDED 做法：
# 理由太短等于没有理由，「不需要」三个字能豁免任何东西。
MIN_REASON_LEN = 20

# 字符类里同时有 " 和 '，所以用三引号原始字符串——双引号版本会被中间的 " 截断。
URL_RE = re.compile(r"""https?://[^\s)>\]"'`]+""")


def sha256_hex(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def aggregate_digest(entries: list[dict]) -> str:
    """与 `fetch-audit-sources.py` 逐字相同的算法。

    两份实现是有意的：门禁不能 import 抓取脚本（那会把联网逻辑拖进来），而口径
    必须一致。改算法时两边都要改，且 `--selftest` 的「清单被手改」那条会当场红。
    """
    h = hashlib.sha256()
    for e in sorted(entries, key=lambda x: x["url"]):
        h.update(f"{e['url']}\n{e['sha256']}\n{e['bytes']}\n".encode("utf-8"))
    return h.hexdigest()


def note_urls(audit_dir: pathlib.Path) -> dict[str, list[str]]:
    """笔记里出现的每个 URL → 引用它的笔记文件名。

    只扫 `docs/audit/*.md`（不含 `sources/` 子目录，那里的 json 不是笔记）。
    """
    out: dict[str, list[str]] = {}
    for f in sorted(audit_dir.glob("*.md")):
        for u in URL_RE.findall(f.read_text(encoding="utf-8")):
            out.setdefault(u, []).append(f.name)
    return out


def load(path: pathlib.Path) -> dict:
    return json.loads(path.read_text(encoding="utf-8"))


def check(src_dir: pathlib.Path, audit_dir: pathlib.Path) -> list[str]:
    """返回问题列表；空 = 一致。路径参数化是为了 `--selftest` 能造坏样本。"""
    errs: list[str] = []
    registry = src_dir / "registry.json"
    manifest_path = src_dir / "manifest.json"
    snapshots = src_dir / "snapshots"

    if not registry.exists():
        return [f"缺 {registry}"]
    if not manifest_path.exists():
        return [f"缺 {manifest_path}（跑 python3 scripts/fetch-audit-sources.py）"]

    try:
        reg = load(registry)
        man = load(manifest_path)
    except Exception as e:  # noqa: BLE001
        return [f"读不到清单：{e}"]

    if reg.get("schema") != REGISTRY_SCHEMA:
        errs.append(f"registry schema 不是 {REGISTRY_SCHEMA}：{reg.get('schema')!r}")
    if man.get("schema") != MANIFEST_SCHEMA:
        errs.append(f"manifest schema 不是 {MANIFEST_SCHEMA}：{man.get('schema')!r}")

    fetch: list[str] = reg.get("fetch") or []
    exempt: list[dict] = reg.get("exempt") or []
    entries: list[dict] = man.get("entries") or []

    # —— 登记表本身 ——
    if not fetch:
        errs.append("registry 的 fetch 是空的")
    dupes = {u for u in fetch if fetch.count(u) > 1}
    if dupes:
        errs.append(f"registry 的 fetch 有重复：{sorted(dupes)}")
    for ex in exempt:
        reason = (ex.get("reason") or "").strip()
        if len(reason.replace(" ", "")) < MIN_REASON_LEN:
            errs.append(
                f"豁免 {ex.get('match')!r} 的理由太短（{len(reason)} 字，下限 {MIN_REASON_LEN}）"
            )
        if not ex.get("match"):
            errs.append("有豁免条目没有 match")

    # —— 笔记引用的 URL 都要有交代 ——
    for url, notes in sorted(note_urls(audit_dir).items()):
        if url in fetch:
            continue
        if any(url.startswith(ex.get("match") or "\0") for ex in exempt):
            continue
        errs.append(
            f"笔记引用的 URL 既没登记也没豁免：{url}\n"
            f"    引用它的笔记：{', '.join(sorted(set(notes)))}\n"
            f"    要么加进 registry.json 的 fetch，要么加一条 exempt 并写清理由。"
        )

    # —— 清单 ↔ 磁盘 ——
    by_url = {e["url"]: e for e in entries}
    if len(by_url) != len(entries):
        errs.append("manifest 的 entries 里有重复 url")

    for e in entries:
        url = e.get("url", "?")
        if url not in fetch:
            errs.append(f"manifest 里有 registry 没登记的 URL：{url}")
        snap = src_dir / (e.get("snapshot") or "")
        if not snap.exists():
            errs.append(f"清单有、磁盘没有（缺失）：{e.get('snapshot')} ← {url}")
            continue
        data = snap.read_bytes()
        if len(data) != e.get("bytes"):
            errs.append(
                f"字节数对不上：{e.get('snapshot')} 磁盘 {len(data)} / 清单 {e.get('bytes')}"
            )
        got = sha256_hex(data)
        if got != e.get("sha256"):
            errs.append(
                f"哈希对不上（被改）：{e.get('snapshot')}\n"
                f"    磁盘 {got}\n    清单 {e.get('sha256')}"
            )

    listed = {(src_dir / (e.get("snapshot") or "")).resolve() for e in entries}
    if snapshots.is_dir():
        for f in sorted(snapshots.iterdir()):
            if f.resolve() not in listed:
                errs.append(f"磁盘有、清单没有（孤儿）：snapshots/{f.name}")

    # —— 登记了却没抓 ——
    for url in fetch:
        if url not in by_url:
            errs.append(f"registry 登记了但 manifest 里没有（没抓）：{url}")

    # —— 清单被手改 ——
    want = aggregate_digest(entries)
    if man.get("digest") != want:
        errs.append(
            f"digest 与 entries 对不上（清单被手改）：清单 {man.get('digest')} / 实算 {want}"
        )

    return errs


def selftest() -> int:
    """造坏样本，断言每一类问题都抓得住。"""
    good_reg = {
        "schema": REGISTRY_SCHEMA,
        "fetch": ["https://example.gov.cn/a.html"],
        "exempt": [
            {
                "match": "https://example.org/",
                "reason": "这是 selftest 造的豁免理由，够长。",
            }
        ],
    }
    good_man = {
        "schema": MANIFEST_SCHEMA,
        "entries": [
            {
                "url": "https://example.gov.cn/a.html",
                "snapshot": "snapshots/x.html",
                "status": 200,
                "contentType": "text/html",
                "bytes": 5,
                "sha256": sha256_hex(b"hello"),
            }
        ],
    }
    good_man["digest"] = aggregate_digest(good_man["entries"])

    cases: list[tuple[str, object]] = []

    def build(
        entries=None,
        reg=None,
        man=None,
        snap=b"hello",
        note="见 https://example.gov.cn/a.html\n",
    ):
        d = pathlib.Path(tempfile.mkdtemp())
        (d / "docs" / "audit" / "sources" / "snapshots").mkdir(parents=True)
        sdir = d / "docs" / "audit" / "sources"
        (sdir / "registry.json").write_text(
            json.dumps(reg or good_reg), encoding="utf-8"
        )
        m = (
            man
            if man is not None
            else dict(good_man, entries=entries or good_man["entries"])
        )
        if "digest" not in m:
            m["digest"] = aggregate_digest(m["entries"])
        (sdir / "manifest.json").write_text(json.dumps(m), encoding="utf-8")
        (sdir / "snapshots" / "x.html").write_bytes(snap)
        (d / "docs" / "audit" / "n.md").write_text(note, encoding="utf-8")
        return sdir, d / "docs" / "audit"

    cases.append(("干净样本必须通过", lambda: check(*build())))

    def missing():
        sdir, adir = build()
        (sdir / "snapshots" / "x.html").unlink()
        return check(sdir, adir)

    cases.append(("清单有磁盘没有（缺失）", missing))

    def orphan():
        sdir, adir = build()
        (sdir / "snapshots" / "y.html").write_bytes(b"orphan")
        return check(sdir, adir)

    cases.append(("磁盘有清单没有（孤儿）", orphan))

    def tampered():
        sdir, adir = build(snap=b"world")
        return check(sdir, adir)

    cases.append(("快照被改（哈希对不上）", tampered))

    def hand_edited():
        m = json.loads(json.dumps(good_man))
        m["entries"][0]["bytes"] = 6
        return check(*build(man=m))

    cases.append(("清单被手改（digest 对不上）", hand_edited))

    def unregistered():
        return check(*build(note="见 https://new.gov.cn/b.html\n"))

    cases.append(("笔记引了没登记的 URL", unregistered))

    def short_reason():
        reg = json.loads(json.dumps(good_reg))
        reg["exempt"][0]["reason"] = "不需要"
        return check(*build(reg=reg))

    cases.append(("豁免理由太短", short_reason))

    def not_fetched():
        reg = json.loads(json.dumps(good_reg))
        reg["fetch"].append("https://example.gov.cn/b.html")
        return check(*build(reg=reg))

    cases.append(("登记了但没抓", not_fetched))

    bad = 0
    for name, fn in cases:
        errs = fn()
        if name.startswith("干净"):
            ok = not errs
            detail = "无问题" if ok else f"竟然报了 {len(errs)} 条：{errs[:1]}"
        else:
            ok = bool(errs)
            detail = (
                f"抓到 {len(errs)} 条：{errs[0].splitlines()[0]}" if ok else "没抓到"
            )
        print(f"  {'✓' if ok else '✗'} {name} —— {detail}")
        if not ok:
            bad += 1

    print(f"\nselftest：{len(cases) - bad}/{len(cases)} 通过")
    return 1 if bad else 0


def main() -> int:
    if "--selftest" in sys.argv:
        return selftest()

    errs = check(SRC_DIR, AUDIT_DIR)
    if errs:
        print(f"政策来源凭据有 {len(errs)} 处不一致：\n")
        for e in errs:
            print(f"  ✗ {e}")
        return 1

    man = load(MANIFEST)
    total = sum(e["bytes"] for e in man["entries"])
    print(
        f"政策来源凭据一致：{len(man['entries'])} 条快照 / {total:,} 字节，"
        f"digest {man['digest'][:16]}…"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
