#!/usr/bin/env python3
"""抓 `docs/audit/` 调研笔记引用的**一手来源**，落盘原始字节并算 SHA-256。

为什么需要它：28 份政策笔记记的是「一手来源原文 + 我们的判读」，纪律已经很严
（转写不是原文、只收官网一手、案例数字不是我方实测），但**凭据是缺的**——只有 URL，
没有抓取日、没有原文字节、没有哈希。URL 会失效、会改版，只记 URL 等于只记「我当年
在那儿看过」，复核方无法确认「我们读到的是哪一版」。这份脚本把那个版本钉下来。

口径与不变量 3「哈希只算原始字节」同一条：存的是响应体的**原始字节**，不解码、
不转码、不重新序列化。快照不是数据集体检的证据包（那在 `web/evidence/`，受
`verify-bundle` 管），而是调研笔记的凭据，两者不混。

## 快照不可覆盖

同一 URL 重抓发现字节变了，脚本**报错停下**，不静默写新版本。网站改版不是错误，
「凭据悄悄换了一版」才是——那正是这份表要防的事。人工确认笔记仍适用后，
改 `manifest.json` 里那一条的 `sha256` / `bytes` / `fetchedAt` 再重跑。

## 分工

- `docs/audit/sources/registry.json`（人工维护）：**该抓哪些 URL**、**哪些豁免、为什么**。
  笔记里的 38 个 URL 只有 26 个是可抓的政策原文来源，其余是平台接口、内网地址、
  隧道示例、内部飞书文档、本项目自己的站点与动态榜单页——无脑全抓会把
  `127.0.0.1:8765` 当来源。
- 本脚本产出 `manifest.json`（HTTP 状态、content-type、字节数、SHA-256、快照路径）。
  真值不在 registry 里，也不在脚本里：脚本当场算。
- 门禁是 `just check-audit-sources`（原 `scripts/check-audit-sources.py`，已由 D149 搬进
  `crates/gates/src/auditsrc.rs`），核「清单 ↔ 磁盘 ↔ 笔记引用」三方一致。
  它**不联网**，所以能进 `just check`；本脚本要联网，不进。两边的 `aggregate_digest` 仍是
  两份同算法（门禁不 import 抓取脚本），改算法时连 `crates/gates/src/auditsrc.rs` 的
  `aggregate_digest_matches_measured_python` 一起改。

用法：
  python3 scripts/fetch-audit-sources.py            # 抓取并写 manifest
  python3 scripts/fetch-audit-sources.py --dry-run  # 只列要抓什么，不落盘

退出码：0 成功；1 有 URL 抓失败或字节与清单不符；2 环境问题（registry 读不到）。
"""

from __future__ import annotations

import argparse
import datetime as dt
import hashlib
import json
import pathlib
import re
import sys
import time
import urllib.error
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parent.parent
SRC_DIR = ROOT / "docs" / "audit" / "sources"
REGISTRY = SRC_DIR / "registry.json"
MANIFEST = SRC_DIR / "manifest.json"
SNAPSHOTS = SRC_DIR / "snapshots"

REGISTRY_SCHEMA = "assay-audit-sources/v1"
MANIFEST_SCHEMA = "assay-audit-sources-manifest/v1"

TIMEOUT = 30
RETRIES = 3
# 与 `crates/core/src/api.rs` 的 `Client` 同一套口吻：政府站点会拒默认的 Python UA。
USER_AGENT = "Mozilla/5.0 assay-audit-sources/0.2"

# content-type → 扩展名。只认得这几种；认不出的落 `.bin`，不猜。
EXT_BY_CT = {
    "text/html": ".html",
    "application/xhtml+xml": ".html",
    "application/pdf": ".pdf",
    "application/json": ".json",
    "text/plain": ".txt",
}


def sha256_hex(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def url_key(url: str) -> str:
    """快照文件名的主键：URL 的 SHA-256 前 16 位。

    用 URL 而不是内容做主键，是为了让「同一 URL 的两个版本」互相顶掉而不是并存——
    并存会让清单里出现两条同 URL 的记录，而「这条笔记引用的是哪一版」就没人答得上。
    内容哈希照样记在 manifest 里，门禁核的是它。
    """
    return sha256_hex(url.encode("utf-8"))[:16]


def ext_for(content_type: str, url: str) -> str:
    ct = content_type.split(";")[0].strip().lower()
    if ct in EXT_BY_CT:
        return EXT_BY_CT[ct]
    tail = url.rsplit("/", 1)[-1]
    m = re.search(r"\.([A-Za-z0-9]{1,5})$", tail)
    return f".{m.group(1).lower()}" if m else ".bin"


def fetch(url: str) -> tuple[int, str, bytes]:
    """返回 (HTTP 状态, content-type, 原始字节)。跟随重定向，不解码。"""
    last = "未知错误"
    for attempt in range(RETRIES):
        req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
        try:
            with urllib.request.urlopen(req, timeout=TIMEOUT) as resp:
                return resp.status, resp.headers.get("Content-Type", ""), resp.read()
        except urllib.error.HTTPError as e:
            # 4xx/5xx 也是「这一版」的真相：记下来，别当网络抖动吞掉。
            body = e.read() if e.fp is not None else b""
            return e.code, e.headers.get("Content-Type", "") if e.headers else "", body
        except Exception as e:  # noqa: BLE001 - 网络层什么都可能抛，末次原样报出
            last = f"{type(e).__name__}: {e}"
        time.sleep(0.3 * (attempt + 1))
    raise RuntimeError(f"{url}: {last}")


def aggregate_digest(entries: list[dict]) -> str:
    """清单的聚合哈希：条目按 url 排序后逐条喂进 SHA-256。

    与 `web/manifest.json` 同一个思路——「这批凭据是哪一版」有一个身份。
    顺序必须固定：不排序的话，同样的条目换个顺序就是另一个身份。
    """
    h = hashlib.sha256()
    for e in sorted(entries, key=lambda x: x["url"]):
        h.update(f"{e['url']}\n{e['sha256']}\n{e['bytes']}\n".encode("utf-8"))
    return h.hexdigest()


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--dry-run", action="store_true", help="只列要抓什么，不落盘")
    args = ap.parse_args()

    try:
        reg = json.loads(REGISTRY.read_text(encoding="utf-8"))
    except Exception as e:  # noqa: BLE001
        print(f"读不到 {REGISTRY.relative_to(ROOT)}：{e}", file=sys.stderr)
        return 2

    if reg.get("schema") != REGISTRY_SCHEMA:
        print(
            f"registry schema 不是 {REGISTRY_SCHEMA}：{reg.get('schema')!r}",
            file=sys.stderr,
        )
        return 2

    urls: list[str] = reg.get("fetch") or []
    if not urls:
        print("registry 的 fetch 是空的", file=sys.stderr)
        return 2

    old: dict[str, dict] = {}
    if MANIFEST.exists():
        old = {
            e["url"]: e
            for e in json.loads(MANIFEST.read_text(encoding="utf-8")).get("entries", [])
        }

    if args.dry_run:
        print(f"要抓 {len(urls)} 条：")
        for u in urls:
            mark = "（清单里已有）" if u in old else "（新增）"
            print(f"  {mark} {u}")
        return 0

    SNAPSHOTS.mkdir(parents=True, exist_ok=True)
    entries: list[dict] = []
    problems: list[str] = []

    for i, url in enumerate(urls, 1):
        try:
            status, ct, body = fetch(url)
        except RuntimeError as e:
            problems.append(f"抓取失败：{e}")
            print(f"[{i}/{len(urls)}] ✗ {url}\n    {e}")
            continue

        digest = sha256_hex(body)
        ext = ext_for(ct, url)
        rel = f"snapshots/{url_key(url)}{ext}"
        path = SRC_DIR / rel

        prev = old.get(url)
        if prev and prev.get("sha256") != digest:
            problems.append(
                f"字节与清单不符（快照不可覆盖）：{url}\n"
                f"    清单 sha256={prev.get('sha256')} bytes={prev.get('bytes')}\n"
                f"    本次 sha256={digest} bytes={len(body)}\n"
                f"    确认笔记仍适用后，手工改 manifest.json 里这一条再重跑。"
            )
            print(f"[{i}/{len(urls)}] ✗ {url}\n    字节变了，停下（详见末尾）")
            continue

        path.write_bytes(body)
        entries.append(
            {
                "url": url,
                "snapshot": rel,
                "status": status,
                "contentType": ct,
                "bytes": len(body),
                "sha256": digest,
                "fetchedAt": dt.datetime.now(dt.timezone.utc).strftime(
                    "%Y-%m-%dT%H:%M:%SZ"
                ),
            }
        )
        print(f"[{i}/{len(urls)}] ✓ {status} {len(body):>8} B  {rel}")

    if problems:
        print("\n有问题，未写 manifest：", file=sys.stderr)
        for p in problems:
            print(f"  - {p}", file=sys.stderr)
        return 1

    manifest = {
        "schema": MANIFEST_SCHEMA,
        "generatedAt": dt.datetime.now(dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "entries": sorted(entries, key=lambda x: x["url"]),
    }
    manifest["digest"] = aggregate_digest(manifest["entries"])
    MANIFEST.write_text(
        json.dumps(manifest, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )

    total = sum(e["bytes"] for e in entries)
    print(
        f"\n抓完 {len(entries)} 条，共 {total:,} 字节，digest {manifest['digest'][:16]}…"
    )
    print(f"清单：{MANIFEST.relative_to(ROOT)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
