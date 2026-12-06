#!/usr/bin/env bash
# 发布终检：把一个 tag 的全部资产下载回来验签、解压、并跑本机二进制。
#
# RELEASE_CHECKLIST 第 4 节要求「必须是 10 个资产」，但旧命令只验 macos-arm64 一个，
# 其余靠 workflow 自检那句话带过。这道脚本补上维护者视角的完整终检：
# 5 平台 × (包 + .sha256) 一个不漏，且验的是 GitHub 上用户真能下载到的字节。
#
# 用法：bash scripts/verify-release.sh [tag]    省略 tag 则取 latest
# 需要 gh CLI 已登录；国内网络若下载失败，先 export HTTPS_PROXY=http://127.0.0.1:7890
# 退出码：0 = 10 资产全对且包内二进制跑得过门禁；非 0 = 有缺失/哈希不符/二进制跑不动。
# 自 0.2.6 起多一道 ⑤：用包内二进制跑 --source news:，验「这一版新增的功能」没坏。
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
REPO="qiaopengjun5162/assay"
PLATFORMS=(linux-amd64 linux-arm64 macos-amd64 macos-arm64 windows-amd64)
EXPECTED=$(( ${#PLATFORMS[@]} * 2 ))

# ── 审计包自验（离线）────────────────────────────────────────────
# 为什么单开一条：用户真正下载回去的是 `assay-audit-*.tar.gz`，而以前的「整包验」
# 只验了仓库里冻结的 `web/data.json` + `web/evidence`——那是我们自己机器上的产物，
# 不是对方手里那个包。包里的 MANIFEST.json / MANIFEST.sha256 从来没人验过。
#
# 验什么（四层，缺一层都能造假）：
#   ① 每个文件与 MANIFEST.sha256 逐字节一致（单文件哈希）；
#   ② 文件集合双向闭包：清单里有而包里没有 → 缺；包里有而清单没列 → 孤儿；
#   ③ MANIFEST.json 的 entries 与 evidence/ 目录一一对应，且它列的文件真实存在。
#   ④ 谁给的：同目录的 `<包>.asc` 存在就用 gpg 验 detached 签名。
# 第 ③ 层管的是「结构」：只有第 ① 层，把两条别人的响应拼进同一个目录也照样全对。
# 第 ④ 层管的是「来源」：前三层全绿也只说明包自洽——任何人都能重新打一个自洽的包。
#   签名文件在包外（签完再改包就废了），所以这一层看的是 dist/ 里那个 .asc。
verify_package() {
  local pkg="$1" work top rc=0
  if [[ ! -f "$pkg" ]]; then
    echo "找不到审计包：$pkg" >&2
    echo "用法：bash scripts/verify-release.sh --package dist/assay-audit-YYYY-MM-DD.tar.gz" >&2
    return 2
  fi
  work="$(mktemp -d)"
  # shellcheck disable=SC2064
  trap "rm -rf '$work'" RETURN

  # COPYFILE_DISABLE=1：macOS 解包会塞 `._*` 影子文件，那会把 ② 的「孤儿」判定
  # 搞出一堆误报。包是我们自己的 Rust 代码打的，本身不带这些。
  if ! COPYFILE_DISABLE=1 tar xzf "$pkg" -C "$work" 2>"$work/tar.log"; then
    echo "解包失败：$pkg" >&2
    sed 's/^/  /' "$work/tar.log" >&2
    return 2
  fi
  top="$(find "$work" -mindepth 1 -maxdepth 1 -type d | head -1)"
  if [[ -z "$top" ]]; then
    echo "包里没有顶层目录，形状不对：$pkg" >&2
    return 2
  fi

  echo "审计包自验：$(basename "$pkg")"
  echo "  顶层目录 $(basename "$top")"

  echo "── ① 单文件哈希（MANIFEST.sha256）"
  if ( cd "$top" && shasum -a 256 -c MANIFEST.sha256 >"$work/check.log" 2>&1 ); then
    printf '  ✓ %s 个文件与清单逐字节一致\n' "$(grep -c ': OK$' "$work/check.log")"
  else
    echo "  ✗ 有文件与清单不符（改过、或写盘时被截断）：" >&2
    grep -v ': OK$' "$work/check.log" | head -8 | sed 's/^/    /' >&2
    rc=1
  fi

  echo "── ② 文件集合双向闭包（缺失 / 孤儿）"
  python3 - "$top" <<'PY' || rc=1
import os
import sys

top = sys.argv[1]
listed = {}
with open(os.path.join(top, "MANIFEST.sha256"), encoding="utf-8") as fh:
    for raw in fh:
        line = raw.rstrip("\n")
        if not line.strip():
            continue
        digest, rel = line.split("  ", 1)
        listed[rel] = digest

actual = set()
for dirpath, _, files in os.walk(top):
    for name in files:
        rel = os.path.relpath(os.path.join(dirpath, name), top).replace(os.sep, "/")
        actual.add(rel)

missing = sorted(set(listed) - actual)
orphan = sorted(actual - set(listed) - {"MANIFEST.sha256"})

if missing or orphan:
    for rel in missing:
        print(f"  ✗ 清单里有、包里没有：{rel}")
    for rel in orphan:
        print(f"  ✗ 包里有、清单没列（孤儿）：{rel}")
    print("  这两类都是「清单不能代表这个包」，等价于不可验。")
    sys.exit(1)

print(f"  ✓ 清单 {len(listed)} 条 == 包里除清单外的 {len(actual) - 1} 个文件")
PY

  echo "── ③ MANIFEST.json 结构（证据条目 ↔ evidence/ 目录）"
  python3 - "$top" <<'PY' || rc=1
import json
import os
import sys

top = sys.argv[1]
path = os.path.join(top, "MANIFEST.json")
if not os.path.isfile(path):
    print("  ✗ 包里缺 MANIFEST.json：无法把证据条目与文件对应起来")
    sys.exit(1)
try:
    with open(path, encoding="utf-8") as fh:
        manifest = json.load(fh)
except (OSError, ValueError) as exc:
    print(f"  ✗ MANIFEST.json 读不了：{exc}")
    sys.exit(1)

entries = manifest.get("entries") or []
if not entries:
    print("  ✗ MANIFEST.json 里 entries 是空的——一个没有证据的审计包不该存在")
    sys.exit(1)

bad = []
for e in entries:
    eid = str(e.get("id") or "").strip()
    if not eid:
        bad.append("有条目缺 id")
        continue
    digest = str(e.get("sha256") or "")
    if len(digest) != 64 or any(c not in "0123456789abcdef" for c in digest):
        bad.append(f"{eid}: 组合指纹不是 64 位小写十六进制")
    files = e.get("files") or []
    if not files:
        bad.append(f"{eid}: 没列任何证据文件")
    for rel in files:
        if not os.path.isfile(os.path.join(top, rel)):
            bad.append(f"{eid}: 列了 {rel}，包里没有")

evdir = os.path.join(top, "evidence")
dirs = set()
if os.path.isdir(evdir):
    dirs = {d for d in os.listdir(evdir) if os.path.isdir(os.path.join(evdir, d))}
# 目录名走的是 safe_id（`+ / =` 换成 `_`），不是原始 id，清单里也没有单独的
# 映射字段：拿 id 去比目录，只要批次里有带 `=` 的接口 id（base64 形态很常见），
# 「目录缺失」和「孤儿目录」就会整批一起报，而包其实是好的。从条目自己列的
# files 里取父目录名来对账，跟布局同源，也不会因为以后换目录名再错一次。
ids = {os.path.basename(os.path.dirname(str(rel))) for e in entries for rel in (e.get("files") or [])}
ids.discard("")

for eid in sorted(ids - dirs):
    bad.append(f"entries 里有 {eid}，但 evidence/ 下没有它的目录")
for eid in sorted(dirs - ids):
    bad.append(f"evidence/ 下有 {eid}，但 entries 里没有它（孤儿证据目录）")

if bad:
    for msg in bad[:10]:
        print(f"  ✗ {msg}")
    print(f"  {len(bad)} 处结构问题：清单说的和包里的不是同一批证据。")
    sys.exit(1)

print(f"  ✓ {len(entries)} 条证据与 evidence/ 下 {len(dirs)} 个目录一一对应；文件全部存在")
PY

  # ④ 谁给的。前三层都只回答「包没被改」，答不了「谁做的」——任何人都能
  # 重新打一个同样自洽的包，哈希照样全对。签名文件在包外（签完再改包就废了），
  # 所以这一层看的是 `dist/xxx.tar.gz.asc` 在不在、对不对得上。
  echo "── ④ 谁给的（detached 签名）"
  local sig="$pkg.asc"
  if [[ -f "$sig" ]]; then
    if command -v gpg >/dev/null 2>&1; then
      if gpg --verify "$sig" "$pkg" >"$work/gpg.log" 2>&1; then
        printf '  ✓ 验签通过：%s\n' "$(sed -n 's/^gpg: *using .* key //p' "$work/gpg.log" | head -1)"
      else
        echo "  ✗ 验签失败：.asc 与这个包对不上（包被改过，或 .asc 来自另一个包）：" >&2
        tail -3 "$work/gpg.log" | sed 's/^/    /' >&2
        rc=1
      fi
    else
      echo "  ? 本机没有 gpg，跳过验签（包随附了 $(basename "$sig")，换台装了 gpg 的机器验）"
    fi
  elif [[ "${REQUIRE_SIGNATURE:-0}" == "1" ]]; then
    echo "  ✗ 要求签名，但找不到 $sig —— 这一层等于没有" >&2
    rc=1
  else
    echo "  ~ 未随附签名：这包能证明「没被改」，证明不了「谁给的」（要来源保证就加 --require-signature）"
  fi

  if [[ "$rc" -eq 0 ]]; then
    echo "✅ 这个包可以交出去：字节对得上、清单闭合、结构自洽。"
  else
    echo "❌ 审计包不可信，别发给对方（理由见上）。" >&2
  fi
  return "$rc"
}
# 构造一个最小可验的包，用来证明上面三层真的会红。
package_selftest() {
  local tmp rc=0 code
  tmp="$(mktemp -d)"
  # shellcheck disable=SC2064
  trap "rm -rf '$tmp'" RETURN

  build() { # build <目录> [--orphan] [--tamper]
    local dir="$1" mode="${2:-}"
    rm -rf "$dir"
    mkdir -p "$dir/evidence/aaaaaaaa__"
    printf '{"a":1}\n' >"$dir/evidence/aaaaaaaa__/detail.json"
    printf '{"p":1}\n' >"$dir/evidence/aaaaaaaa__/preview.json"
    printf '{"audited":1}\n' >"$dir/summary.json"
    printf 'theorem t : 1 = 1 := by decide\n' >"$dir/TopProofs.lean"
    python3 - "$dir" <<'PY'
import hashlib
import json
import os
import sys

d = sys.argv[1]
files = ["evidence/aaaaaaaa__/detail.json", "evidence/aaaaaaaa__/preview.json"]
combo = hashlib.sha256
h = combo()
for rel in files:
    with open(os.path.join(d, rel), "rb") as fh:
        h.update(fh.read())
    h.update(b"\x00SPLIT\x00")
manifest = {
    "capturedAt": "2026-01-01",
    "commit": "deadbee",
    "entries": [
        {"id": "aaaaaaaa==", "safe": "aaaaaaaa__", "name": "自测样本", "files": files, "sha256": h.hexdigest()}
    ],
}
with open(os.path.join(d, "MANIFEST.json"), "w", encoding="utf-8") as fh:
    json.dump(manifest, fh, ensure_ascii=False, indent=2)
    fh.write("\n")
PY
    printf '# 自测包\n' >"$dir/VERIFY.md"
    ( cd "$dir" && shasum -a 256 MANIFEST.json VERIFY.md summary.json TopProofs.lean \
      evidence/aaaaaaaa__/detail.json evidence/aaaaaaaa__/preview.json >MANIFEST.sha256 )
    if [[ "$mode" == "--orphan" ]]; then
      printf '多余的一份\n' >"$dir/orphan.txt"
    fi
    if [[ "$mode" == "--tamper" ]]; then
      # 改一个字节，但**不**更新清单：这正是「交付后被改过」的形状。
      printf '{"audited":2}\n' >"$dir/summary.json"
    fi
    # 打包也要关掉影子文件，否则 macOS 上 ② 会报一堆 ._ 孤儿。
    ( cd "$tmp" && COPYFILE_DISABLE=1 tar czf "$dir.tar.gz" "$(basename "$dir")" )
  }

  echo "审计包自验 · 自测"

  build "$tmp/pkg-ok"
  if verify_package "$tmp/pkg-ok.tar.gz" >"$tmp/ok.log" 2>&1; then
    echo "  ✓ 正例：完整包通过（前三层都过）"
  else
    echo "  ✗ 正例被误杀，输出如下：" >&2
    sed 's/^/      /' "$tmp/ok.log" | tail -8 >&2
    rc=1
  fi

  # ④ 的两条：没签名要明写但不判红；要求签名时没 .asc 要判红。
  # 「随附了 .asc 但包被改」这条不在这里测——那需要本机有一把私钥，
  # 自测不该挑机器条件，交给交付前用真包手动验一次。
  if verify_package "$tmp/pkg-ok.tar.gz" >"$tmp/nosig.log" 2>&1 \
    && grep -q "未随附签名" "$tmp/nosig.log"; then
    echo "  ✓ 无签名：不判红，但明写「未随附签名」（否则哈希全绿会被当成来源可信）"
  else
    echo "  ✗ 无签名时没说清：读者会把「没被改」当成「谁给的」" >&2
    sed 's/^/      /' "$tmp/nosig.log" | tail -6 >&2
    rc=1
  fi

  ( export REQUIRE_SIGNATURE=1; verify_package "$tmp/pkg-ok.tar.gz" ) >"$tmp/reqsig.log" 2>&1
  code=$?
  if [[ "$code" -eq 1 ]] && grep -q "要求签名" "$tmp/reqsig.log"; then
    echo "  ✓ --require-signature：没有 .asc 就判红"
  else
    echo "  ✗ 要求签名时没判红（rc=$code，期望 1）" >&2
    sed 's/^/      /' "$tmp/reqsig.log" | tail -6 >&2
    rc=1
  fi

  build "$tmp/pkg-tamper" --tamper
  verify_package "$tmp/pkg-tamper.tar.gz" >"$tmp/tamper.log" 2>&1
  code=$?
  if [[ "$code" -eq 1 ]] && grep -q "summary.json" "$tmp/tamper.log"; then
    echo "  ✓ 反例：改一个字节后判红，并点名 summary.json"
  else
    echo "  ✗ 改字节没被拦住（rc=$code，期望 1 且点名 summary.json）" >&2
    sed 's/^/      /' "$tmp/tamper.log" | tail -8 >&2
    rc=1
  fi

  build "$tmp/pkg-orphan" --orphan
  verify_package "$tmp/pkg-orphan.tar.gz" >"$tmp/orphan.log" 2>&1
  code=$?
  if [[ "$code" -eq 1 ]] && grep -q "orphan.txt" "$tmp/orphan.log"; then
    echo "  ✓ 反例：多出来的文件被判为孤儿并点名"
  else
    echo "  ✗ 孤儿文件没被抓（rc=$code，期望 1 且点名 orphan.txt）" >&2
    sed 's/^/      /' "$tmp/orphan.log" | tail -8 >&2
    rc=1
  fi

  verify_package "$tmp/no-such-package.tar.gz" >"$tmp/missing.log" 2>&1
  code=$?
  if [[ "$code" -eq 2 ]] && grep -q "找不到审计包" "$tmp/missing.log"; then
    echo "  ✓ 缺包：报环境问题（码 2），不当成「验过了」"
  else
    echo "  ✗ 缺包时退出码不对（rc=$code，期望 2）" >&2
    rc=1
  fi

  [[ "$rc" -eq 0 ]] && echo "自测通过：前四层该红的都红，也不会误杀完整包。"
  return "$rc"
}

if [[ "${1:-}" == "--package" ]]; then
  shift
  pkg="${1:-}"
  shift || true
  # `--require-signature`：交付前对自家产物的要求——没有 .asc 就判红。
  # 对外人默认不要求：不是所有交付都做过签名，硬判红会让人干脆不跑这道检查。
  if [[ "${1:-}" == "--require-signature" ]]; then
    REQUIRE_SIGNATURE=1
  fi
  verify_package "$pkg"
  exit $?
fi
if [[ "${1:-}" == "--package-selftest" ]]; then
  package_selftest
  exit $?
fi

TAG="${1:-$(gh release view --json tagName --jq .tagName)}"
if [[ -z "$TAG" ]]; then
  echo "拿不到 tag，检查 gh 登录状态" >&2
  exit 2
fi

# gh api 也会抖（实测返回 EOF），和下面的下载一样要重试；否则脚本在
# 网络最不稳的那一刻直接退出，反而让人以为 release 有问题。
META=""
for i in 1 2 3; do
  if META="$(gh api "repos/$REPO/releases/tags/$TAG" 2>/dev/null)" && [[ -n "$META" ]]; then
    break
  fi
  META=""
  sleep 2
done
if [[ -z "$META" ]]; then
  echo "读不到 release 元数据（重试 3 次仍失败），检查网络与 gh 登录" >&2
  exit 2
fi

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
cd "$TMP"

echo "发布终检：$TAG"
echo "── ① 资产数量与状态 ─────────────────────"
READY="$(printf '%s' "$META" | jq -r '.draft == false and .prerelease == false')"
N="$(printf '%s' "$META" | jq -r '.assets | length')"
printf '  draft/prerelease 已发布: %s\n' "$READY"
printf '  资产数: %s（期望 %s）\n' "$N" "$EXPECTED"
if [[ "$READY" != "true" || "$N" -ne "$EXPECTED" ]]; then
  echo "资产不齐或还是草稿，终止。" >&2
  exit 1
fi
for a in "${PLATFORMS[@]}"; do
  ext=tar.gz
  [[ "$a" == windows-* ]] && ext=zip
  printf '%s' "$META" | jq -e --arg n "assay-$a.$ext" '.assets | any(.name == $n)' >/dev/null \
    || { echo "  缺 assay-$a.$ext" >&2; exit 1; }
  printf '%s' "$META" | jq -e --arg n "assay-$a.$ext.sha256" '.assets | any(.name == $n)' >/dev/null \
    || { echo "  缺 assay-$a.$ext.sha256" >&2; exit 1; }
done
echo "  10 个都在。"

echo "── ② 下载 + 逐份验签 ────────────────────"
# 下载有两条通道，**curl CDN 优先、gh api 兜底**：
#   github.com/<repo>/releases/download/... 走 release CDN，快（26 秒/包）但某些代理节点
#     会间歇返回 502；实测多数包能下全，重试几次即可。
#   api.github.com 的 asset 通道绕开 CDN 的 502，但下大文件(~1.6M)会静默截断，
#     必须靠下面的 size 校验识别，且套 timeout 防止卡死。
# 两条通道都做「字节数 == 元数据 size」校验，任何截断/半包都会被判失败并重试。
# 串行 + 重试三次。**别给 curl 加 --http1.1**：实测 HTTP/2 26 秒下完、HTTP/1.1 60 秒才一半。
asset_field() {
  printf '%s' "$META" | jq -r --arg n "$1" --arg f "$2" '.assets[] | select(.name == $n)[$f]'
}
# 完整性校验必须按元数据里的 size 比字节数：gh api 下大文件（~1.6M）实测会
# 中途静默截断成 893K 却仍返回 0，单看「文件非空」会把它当成成功，后面才报哈希不符。
complete() {
  local dest="$1" want="$2" got
  [[ -s "$dest" ]] || return 1
  got="$(wc -c < "$dest" | tr -d ' ')"
  [[ "$got" == "$want" ]]
}
download() {
  local name="$1" dest="$2" id url want i
  id="$(asset_field "$name" id)"
  want="$(asset_field "$name" size)"
  # 通道一：curl release CDN（快，但代理可能间歇 502）
  url="https://github.com/$REPO/releases/download/$TAG/$name"
  for i in 1 2 3; do
    curl -fsSL --max-time 60 -o "$dest" "$url" 2>/dev/null
    if complete "$dest" "$want"; then
      return 0
    fi
    rm -f "$dest"
  done
  # 通道二：gh api asset（绕开 CDN 的 502；下大文件会静默截断，靠 size 校验拦，
  # 且套 90 秒硬超时防止像实测那样卡在 893K 耗 8 分钟）
  if [[ -n "$id" && "$id" != "null" ]]; then
    for i in 1 2 3; do
      timeout 90 gh api -H "Accept: application/octet-stream" "repos/$REPO/releases/assets/$id" \
        >"$dest" 2>/dev/null
      if complete "$dest" "$want"; then
        return 0
      fi
      rm -f "$dest"
      sleep 2
    done
  fi
  return 1
}
fail=0
for a in "${PLATFORMS[@]}"; do
  ext=tar.gz
  [[ "$a" == windows-* ]] && ext=zip
  base="assay-$a.$ext"
  for f in "$base" "$base.sha256"; do
    if ! download "$f" "$f"; then
      printf '  FAIL %-42s 下载失败/字节数不符（两通道各重试 3 次）\n' "$f"
      fail=$((fail + 1))
    fi
  done
done
for a in "${PLATFORMS[@]}"; do
  ext=tar.gz
  [[ "$a" == windows-* ]] && ext=zip
  f="assay-$a.$ext.sha256"
  [[ -s "$f" ]] || { printf '  FAIL %-42s 文件缺失\n' "$f"; fail=$((fail + 1)); continue; }
  # Windows 曾因 PowerShell Out-File 写出 CRLF 让 shasum -c 报 FAILED open or read；
  # 单独查一次行尾，免得哈希对了却栽在不可见字符上。
  if python3 -c "import sys;sys.exit(b'\r' in open(sys.argv[1],'rb').read())" "$f"; then
    printf '  OK   %-42s LF 行尾\n' "$f"
  else
    printf '  FAIL %-42s CRLF 行尾（shasum -c 会误报）\n' "$f"
    fail=$((fail + 1))
  fi
  if shasum -a 256 -c "$f" >/dev/null 2>&1; then
    printf '  OK   %-42s 哈希一致\n' "$f"
  else
    printf '  FAIL %-42s 哈希不符\n' "$f"
    fail=$((fail + 1))
  fi
done

echo "── ③ 解压：每个包应有且只有一个二进制 ────"
for a in "${PLATFORMS[@]}"; do
  ext=tar.gz
  bin=assay
  [[ "$a" == windows-* ]] && { ext=zip; bin=assay.exe; }
  if [[ ! -s "assay-$a.$ext" ]]; then
    printf '  FAIL %-16s 包未下载，跳过解压\n' "$a"
    fail=$((fail + 1))
    continue
  fi
  mkdir -p "$a"
  if [[ "$ext" == zip ]]; then
    python3 -c "import zipfile,sys;zipfile.ZipFile(sys.argv[1]).extractall(sys.argv[2])" "assay-$a.zip" "$a"
  else
    tar xzf "assay-$a.tar.gz" -C "$a"
  fi
  # .exe 是 PE 文件，在非 Windows 主机上没有 Unix 执行位；只要求存在且非空。
  if [[ -s "$a/$bin" ]] && { [[ "$a" == windows-* ]] || [[ -x "$a/$bin" ]]; }; then
    printf '  OK   %-16s %s (%s 字节)\n' "$a" "$bin" "$(wc -c < "$a/$bin" | tr -d ' ')"
  else
    printf '  FAIL %-16s 包内没有可执行的 %s\n' "$a" "$bin"
    fail=$((fail + 1))
  fi
done

echo "── ④ 本机二进制实跑复核 ──────────────────"
os="$(uname -s)"
arch="$(uname -m)"
case "$os:$arch" in
  Darwin:arm64)   local_platform=macos-arm64 ;;
  Darwin:x86_64)  local_platform=macos-amd64 ;;
  Linux:x86_64)   local_platform=linux-amd64 ;;
  Linux:aarch64)  local_platform=linux-arm64 ;;
  *)              local_platform="" ;;
esac
if [[ -z "$local_platform" ]]; then
  echo "  跳过（$os/$arch 不在自动实跑清单里，手动跑包内二进制）"
else
  BIN="$TMP/$local_platform/assay"
  ver="$("$BIN" --version 2>&1)"
  printf '  %s: %s\n' "$local_platform" "$ver"
  expected_ver="${TAG#v}"
  [[ "$ver" == *"$expected_ver"* ]] || { echo "  版本号与 tag 不符（期望 $expected_ver）"; fail=$((fail + 1)); }
  for gate in verify-evidence verify-reports; do
    if [[ "$gate" == verify-evidence ]]; then
      out="$("$BIN" "$gate" "$ROOT/web/data.json" "$ROOT/web/evidence" 2>&1)"
    else
      out="$("$BIN" "$gate" "$ROOT/web/data.json" "$ROOT/web/reports" "$ROOT/web/evidence" 2>&1)"
    fi
    echo "  $gate: $(printf '%s' "$out" | tail -1)"
    printf '%s' "$out" | grep -q "500 / 500 份一致" || { echo "  门禁没过"; fail=$((fail + 1)); }
  done
fi

echo "── ⑤ 新功能实跑：--source news: ──────────"
# ④ 只验旧路径（浙江 500 份证据 / 报告），对「这一版新增了什么」是瞎的：#75 的
# news: 适配器自 0.2.6 才进包，用户下完最想跑的正是它。拿仓库里的
# fixtures/qunmind-items.json（上游原样数组：snake_case、无 id、Option 字段，4 条）
# 跑一遍 audit + checks，验三件事：
#   1. 认出来源 —— run.json.platform 含 qunmind（不强绑全串，见 #75 的教训）
#   2. 派生 id 没丢条 —— catalogTotal 与 items.jsonl 行数一致
#   3. 尺子没歪 —— 一致性三项 0 命中（#77 之前这里会 4/4 全中，是拿 Option 当承诺）
if [[ -n "$local_platform" ]]; then
  ver_ok="$(python3 - "${expected_ver:-}" <<'PY'
import sys
def parts(v):
    return tuple(int(x) for x in v.split("-")[0].split("."))
try:
    ok = parts(sys.argv[1]) >= (0, 2, 6)
except (ValueError, IndexError):
    ok = False
print("yes" if ok else "no")
PY
)"
  if [[ "$ver_ok" != "yes" ]]; then
    printf '  跳过（%s < 0.2.6，news: 适配器尚未入包）\n' "${expected_ver:-版本未知}"
  else
    NEWS_OUT="$TMP/news-smoke"
    mkdir -p "$NEWS_OUT"
    if "$BIN" --out "$NEWS_OUT" --source "news:$ROOT/fixtures/qunmind-items.json" \
        audit --threads 2 >"$NEWS_OUT/audit.log" 2>&1; then
      "$BIN" checks --items "$NEWS_OUT/items.jsonl" \
        --catalog "$NEWS_OUT/catalog_snapshot.json" >"$NEWS_OUT/checks.txt" 2>&1 || true
      if python3 - "$NEWS_OUT" <<'PY'
import json, os, sys
out = sys.argv[1]
run = json.load(open(os.path.join(out, "run.json"), encoding="utf-8"))
items = [l for l in open(os.path.join(out, "items.jsonl"), encoding="utf-8") if l.strip()]
ok = True
def check(cond, msg):
    global ok
    print(("  OK   " if cond else "  FAIL ") + msg)
    ok = ok and bool(cond)
plat = run.get("platform") or ""
check("qunmind" in plat, f"来源识别：platform={plat!r}")
check(run.get("catalogTotal") == 4 and len(items) == 4,
      f"条数：catalogTotal={run.get('catalogTotal')} items.jsonl={len(items)}")
hits = {}
for line in open(os.path.join(out, "checks.txt"), encoding="utf-8"):
    f = line.split()
    if len(f) >= 3 and "/" in f[2]:
        hits[f[0]] = f[2]
want = f"0/{len(items)}"
bad = {k: hits.get(k) for k in ("schema-count", "schema-field-set", "schema-naming-only")
       if hits.get(k) != want}
check(not bad, "一致性三项 0 命中" if not bad else f"一致性三项有命中：{bad}")
sys.exit(0 if ok else 1)
PY
      then
        :
      else
        echo "  新功能实跑没过（--source news:）"
        fail=$((fail + 1))
      fi
    else
      printf '  FAIL %-16s 跑不起来（--source news:）\n' "news:"
      sed -n '1,5p' "$NEWS_OUT/audit.log" | sed 's/^/       /'
      fail=$((fail + 1))
    fi
  fi
fi

echo "──────────────────────────────────────────"
if [[ "$fail" -ne 0 ]]; then
  echo "  $fail 项不通过，别把这个 release 发出去。" >&2
  exit 1
fi
echo "  10 资产齐、哈希全对、包内二进制可用。"
