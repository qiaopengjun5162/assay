#!/usr/bin/env bash
# 分享卡片（1200×630）随当批数据重生成。
#
# 为什么需要它：`web/og.png` 曾经是一张手放的图，上面印着「浙江 24,322」和
# 「7 个字段 / 92 列」。换一批数据以后，页面正文都跟着变了，只有这张卡片还停在
# 上一批——而它恰恰是别人**只看得到、看不到正文**的那一面。数字必须从当批
# `data.json` 里取，不能靠人手抄。
#
# 数字口径（三条都来自 `data.json`，与页面正文同一个来源）：
#   audited        summary.audited      数据集数
#   withPreview    summary.withPreview  拿到样例（表头 + 5 行）的条数
#   schemaMismatch summary.schemaMismatch 字段清单对不上的条数
#   lagOver90Days  summary.lagOver90Days  超 90 天没更新的条数
#   generatedAt    体检日（批次时点，不读系统时间）
#
# 拿不到数据时**不出一张空白图**：卡片降级成兜底版，明写「本批数字暂缺」和原因，
# 仍然是一张能转发的图（footer 的验真话术照旧）。兜底卡的输入摘要和正常卡不同，
# 所以 `--check` 会在数据补上后立刻报「需重生成」，不会让兜底卡悄悄留在站上。
#
# 可重复性：同输入 → 同字节（同一台机器实测逐字节相同）。PNG 里嵌一个 tEXt 块
# `Assay-Og-Input=<sha256>`，摘要覆盖卡片用到的**每一个字段**加模板版本与尺寸。
# 这样「这张图是哪批数据渲的」可校验，且不必为了验证覆盖已有图：
#   ./scripts/og-render.sh --check   # 只验，不写盘：摘要 / 尺寸 / meta 三样
#   ./scripts/og-render.sh --twice   # 渲两次比 sha256，留一条可重复的证据
#
# 与 `web/manifest.json` 的关系：清单刻意不收 og.png（换张图会让整仓哈希动，
# 见 crates/cli/src/gates.rs 的 scan_bundle 注释），所以重渲后 `just verify-bundle`
# 照常绿；反过来，这里也**不**去碰清单。注意 `just bundle` 会重算 data.json 的
# 哈希，所以顺序是：先出图，再 bundle/verify-bundle。
#
# 尺寸与 meta 同步：`crates/web/index.html` 的 og:image:width/height 与 og:image
# 路径由 `--check` 逐条比对。改了尺寸却忘了改 meta，卡片在微信里会被裁掉半边。
#
# 用法：
#   ./scripts/og-render.sh                 # 渲染到 web/og.png
#   ./scripts/og-render.sh --check         # 只校验（CI / 提交前）
#   ./scripts/og-render.sh --data out-x/data.json --out /tmp/og.png
#
# 退出码：0 = 成功/校验通过；1 = 校验不过（需重生成）；2 = 环境问题（没 Chrome、
# 参数不对、渲出来的尺寸不对）。
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DATA="$ROOT/web/data.json"
OUT="$ROOT/web/og.png"
META="$ROOT/crates/web/index.html"

W=1200
H=630
MODE=render

while [[ $# -gt 0 ]]; do
  case "$1" in
    --) shift ;;
    --check) MODE=check; shift ;;
    --twice) MODE=twice; shift ;;
    --selftest) MODE=selftest; shift ;;
    --data)
      [[ $# -ge 2 ]] || { echo "--data 需要一个文件参数" >&2; exit 2; }
      DATA="$2"; shift 2 ;;
    --out)
      [[ $# -ge 2 ]] || { echo "--out 需要一个文件参数" >&2; exit 2; }
      OUT="$2"; shift 2 ;;
    --meta)
      [[ $# -ge 2 ]] || { echo "--meta 需要一个文件参数" >&2; exit 2; }
      META="$2"; shift 2 ;;
    -h|--help) sed -n '2,40p' "$0"; exit 0 ;;
    *) echo "未识别的参数：$1" >&2; exit 2 ;;
  esac
done

# 浏览器发现顺序与 ui-shots.sh / ui-geom.sh / ui-zoom.sh 一致，免得四处各写一套。
if [[ -z "${CHROME:-}" ]]; then
  for c in \
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
    "$(command -v google-chrome || true)" \
    "$(command -v chromium || true)" \
    "$(command -v chromium-browser || true)"; do
    [[ -n "$c" && -x "$c" ]] && CHROME="$c" && break
  done
fi
[[ -n "${CHROME:-}" ]] || { echo "没找到 Chrome/Chromium，用 CHROME=... 指定" >&2; exit 2; }

WORK="$(mktemp -d "${TMPDIR:-/tmp}/assay-og.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT

# ── 负向自测 ────────────────────────────────────────────────────────────────
# `--check` 自己也会假绿：摘要字段少写一个、尺寸判断写成「文件在就行」，
# 输出的绿和真的绿一模一样。这五条各问一句「门禁对它有没有反应」，全在 $WORK
# 里做，不碰 web/ 的冻结产物。缺一条不红，这道门禁就只是安慰。
if [[ "$MODE" == selftest ]]; then
  T="$WORK/selftest"
  mkdir -p "$T"
  python3 - "$T" "$W" "$H" <<'PY'
import json, sys
from pathlib import Path

d, w, h = Path(sys.argv[1]), int(sys.argv[2]), int(sys.argv[3])
# 形状必须与真 data.json 一致（summary + generatedAt + source），否则走的是兜底分支，
# 兜底摘要本来就不含数字——那样「数字变了要重生成」这一条会假绿。
summary = {"audited": 1000, "withPreview": 900, "schemaMismatch": 10, "lagOver90Days": 20}
good = {"generatedAt": "2026-01-01", "source": "自测平台（example.test）", "summary": summary}
(d / "good.json").write_text(json.dumps(good, ensure_ascii=False), encoding="utf-8")
(d / "changed.json").write_text(
    json.dumps(dict(good, summary=dict(summary, audited=999)), ensure_ascii=False), encoding="utf-8")
meta = ('<meta property="og:image" content="https://example.test/og.png" />\n'
        f'<meta property="og:image:width" content="{w}" />\n'
        f'<meta property="og:image:height" content="{h}" />\n'
        '<link data-trunk rel="copy-file" href="../../web/og.png" />\n')
(d / "meta-good.html").write_text(meta, encoding="utf-8")
(d / "meta-wide.html").write_text(meta.replace(f'content="{w}"', 'content="1000"'), encoding="utf-8")
PY

  bash "$0" --data "$T/good.json" --out "$T/card.png" --meta "$T/meta-good.html" >"$T/render.log" 2>&1 \
    || { echo "SELFTEST=FAIL 自测卡本身就渲不出来："; sed 's/^/  /' "$T/render.log"; exit 1; }

  fail=0
  prob() { # 名字 期望退出码 期望命中词 命令...
    local name="$1" want="$2" needle="$3" log
    shift 3
    log="$T/$name.log"
    local rc=0
    "$@" >"$log" 2>&1 || rc=$?
    if [[ "$rc" -eq "$want" ]] && grep -qF -- "$needle" "$log"; then
      echo "PASS $name（退出码 $rc，命中「$needle」）"
    else
      echo "FAIL $name（退出码 $rc，期望 $want；应命中「$needle」）"
      sed 's/^/     /' "$log"
      fail=1
    fi
  }

  prob "干净卡应通过" 0 "摘要与当批数据一致" \
    bash "$0" --check --data "$T/good.json" --out "$T/card.png" --meta "$T/meta-good.html"
  prob "数字变了应报过期" 1 "卡片过期" \
    bash "$0" --check --data "$T/changed.json" --out "$T/card.png" --meta "$T/meta-good.html"

  # 手放的图（没有摘要块）：这正是这道门禁存在的理由，必须认出来。
  python3 - "$T/card.png" "$T/bare.png" <<'PY'
import sys
raw = open(sys.argv[1], "rb").read()
pos, out = 8, raw[:8]
while pos + 8 <= len(raw):
    ln = int.from_bytes(raw[pos:pos + 4], "big")
    if raw[pos + 4:pos + 8] != b"tEXt":
        out += raw[pos:pos + 12 + ln]
    pos += 12 + ln
open(sys.argv[2], "wb").write(out)
PY
  prob "没有摘要块的图应红" 1 "没有 Assay-Og-Input" \
    bash "$0" --check --data "$T/good.json" --out "$T/bare.png" --meta "$T/meta-good.html"

  # 尺寸被改小：IHDR 改宽高并重算 CRC，图仍然能解，只是不是 1200×630。
  python3 - "$T/card.png" "$T/small.png" <<'PY'
import struct, sys, zlib
raw = bytearray(open(sys.argv[1], "rb").read())
at = raw.index(b"IHDR")
raw[at + 4:at + 8] = struct.pack(">I", 600)
raw[at + 8:at + 12] = struct.pack(">I", 315)
crc = zlib.crc32(bytes(raw[at:at + 13]))
raw[at + 13:at + 17] = struct.pack(">I", crc)
open(sys.argv[2], "wb").write(raw)
PY
  prob "尺寸不对应红" 1 "尺寸不是" \
    bash "$0" --check --data "$T/good.json" --out "$T/small.png" --meta "$T/meta-good.html"

  prob "meta 宽高与图不同步应红" 1 "meta 与图不同步" \
    bash "$0" --check --data "$T/good.json" --out "$T/card.png" --meta "$T/meta-wide.html"

  [[ "$fail" -eq 0 ]] && { echo "SELFTEST=PASS"; exit 0; }
  echo "SELFTEST=FAIL"; exit 1
fi

# ── 取数 ────────────────────────────────────────────────────────────────────
# 只认 data.json 里的 summary 与 generatedAt。缺文件、坏 JSON、summary 少字段
# 都算「拿不到数据」，走兜底——宁可卡片说「暂缺」，也不要印上一批的旧数。
python3 - "$DATA" "$W" "$H" > "$WORK/inputs.json" <<'PY'
import json, sys
from pathlib import Path

data, w, h = Path(sys.argv[1]), int(sys.argv[2]), int(sys.argv[3])
FIELDS = ("audited", "withPreview", "schemaMismatch", "lagOver90Days")


def fallback(why):
    return {"ok": False, "why": why, "w": w, "h": h}


try:
    doc = json.loads(data.read_text(encoding="utf-8"))
    summary = doc["summary"]
    nums = {k: summary[k] for k in FIELDS}
    if not all(isinstance(v, int) and v >= 0 for v in nums.values()):
        raise ValueError("summary 里有非整数计数")
    date = doc["generatedAt"]
    if not isinstance(date, str) or len(date) != 10:
        raise ValueError("generatedAt 不是 YYYY-MM-DD")
except FileNotFoundError:
    out = fallback(f"没找到 {data}")
except (KeyError, ValueError, TypeError) as e:
    out = fallback(f"读不出汇总数字（{e}）")
else:
    # 平台名去掉括注里的域名，卡片上只留机构名，太长会把标题挤下去。
    source = str(doc.get("source") or doc.get("history", [{}])[0].get("platform") or "")
    source = source.split("（")[0].split("(")[0].strip()
    out = {"ok": True, "date": date, "source": source, "w": w, "h": h, **nums}
print(json.dumps(out, ensure_ascii=False, sort_keys=True))
PY

# 摘要 = 模板版本 + 尺寸 + 全部输入字段。模板改了也要重渲，所以版本进摘要。
TEMPLATE=3
DIGEST="$(python3 - "$WORK/inputs.json" "$TEMPLATE" <<'PY'
import hashlib, json, sys
payload = json.dumps(json.loads(open(sys.argv[1]).read()), ensure_ascii=False, sort_keys=True)
print(hashlib.sha256(f"assay-og/{sys.argv[2]}|{payload}".encode()).hexdigest())
PY
)"

inputs() { python3 -c "import json,sys;d=json.load(open(sys.argv[1]));print(d[sys.argv[2]])" "$WORK/inputs.json" "$1"; }
OK="$(inputs ok)"
BYTES="$(wc -c < "$WORK/inputs.json" | tr -d ' ')"

# ── 校验模式 ────────────────────────────────────────────────────────────────
# 三样都要过：图在、图里嵌的摘要 == 现在算出来的摘要、尺寸与 meta 对得上。
# 摘要不同 = 数据或模板变过，图已经过期。
if [[ "$MODE" == check ]]; then
  rc=0
  [[ -s "$OUT" ]] || { echo "FAIL 没有 $OUT，先跑一遍渲染" >&2; exit 1; }

  want="$(python3 - "$OUT" <<'PY'
import sys, zlib
raw = open(sys.argv[1], "rb").read()
pos, found = 8, ""
while pos + 8 <= len(raw):
    ln = int.from_bytes(raw[pos:pos + 4], "big")
    typ = raw[pos + 4:pos + 8]
    body = raw[pos + 8:pos + 8 + ln]
    if typ == b"tEXt" and body.startswith(b"Assay-Og-Input\0"):
        found = body.split(b"\0", 1)[1].decode()
    pos += 12 + ln
print(found)
PY
)"
  if [[ -z "$want" ]]; then
    echo "FAIL $OUT 里没有 Assay-Og-Input 摘要（手放的图或旧脚本的产物）"; rc=1
  elif [[ "$want" != "$DIGEST" ]]; then
    echo "FAIL 卡片过期：图上记的是 $want，现在算出来是 $DIGEST"
    rc=1
  else
    echo "OK   摘要与当批数据一致（$DIGEST）"
  fi

  size="$(file -b "$OUT")"
  if [[ "$size" == *"$W x $H"* ]]; then
    echo "OK   尺寸 $W×$H"
  else
    echo "FAIL 尺寸不是 $W×$H：$size"; rc=1
  fi

  # meta 同步：路径要指向 og.png，宽高要与本脚本渲的尺寸逐字相同。
  # `index.html` 缺文件也算红——没有 meta，图再对也展不开成卡片。
  if [[ ! -f "$META" ]]; then
    echo "FAIL 没有 $META"; rc=1
  else
    for pat in \
      "property=\"og:image\"[^>]*content=\"[^\"]*og\.png\"" \
      "property=\"og:image:width\" content=\"$W\"" \
      "property=\"og:image:height\" content=\"$H\"" \
      'rel="copy-file" href="../../web/og\.png"'; do
      if tr '\n' ' ' < "$META" | grep -Eq "$pat"; then
        echo "OK   meta：${pat:0:34}…"
      else
        echo "FAIL meta 与图不同步：$META 里找不到 $pat"; rc=1
      fi
    done
  fi

  [[ "$OK" == "True" ]] || echo "NOTE 当批数据取不到，现版本是兜底卡（数据回来后 --check 会报过期）"
  exit "$rc"
fi

# ── 渲染 ────────────────────────────────────────────────────────────────────
python3 - "$WORK/inputs.json" "$DIGEST" "$W" "$H" > "$WORK/card.html" <<'PY'
import html, json, sys

inp = json.load(open(sys.argv[1]))
digest, w, h = sys.argv[2], int(sys.argv[3]), int(sys.argv[4])
esc = lambda s: html.escape(str(s), quote=True)
fmt = lambda n: f"{n:,}"

if inp["ok"]:
    stats = [
        ("数据集数", inp["audited"]),
        ("拿到样例", inp["withPreview"]),
        ("字段清单对不上", inp["schemaMismatch"]),
        ("超 90 天没更新", inp["lagOver90Days"]),
    ]
    lead = f"{fmt(inp['audited'])} 个开放数据集，一条条验过"
    date = f"体检日 {inp['date']}"
    platform = inp["source"] or "公共数据开放平台"
else:
    # 兜底卡也要像一张卡：标题自己断行（不然末字会被挤成孤字），中间用一块
    # 浅红说明「缺什么、下一步做什么」，正好填掉数字卡那一排的位置。
    lead = "本批数字暂缺<br>先出一张兜底卡"
    stats = []
    date = "体检日 —"
    platform = "公共数据开放平台"

stats_html = "".join(
    f'<div class="stat"><div class="k">{esc(k)}</div>'
    f'<div class="v">{esc(fmt(v))}</div></div>'
    for k, v in stats
)
why = "" if inp["ok"] else (
    '<div class="fallback">'
    f'<b>没读到本批 data.json 的汇总数字</b>'
    f'<p>{esc(inp["why"])}</p>'
    "<p>导出补齐后重跑 <code>./scripts/og-render.sh</code>，卡片上的数字会跟着换。</p>"
    "</div>"
)
mid = f'<div class="stats">{stats_html}</div>' if inp["ok"] else why
stamp = digest[:12]

print(f"""<!doctype html>
<html lang="zh-CN"><head><meta charset="utf-8"><style>
  :root {{
    /* 令牌值抄自 crates/web/style/tokens/color.css：暖纸底、单色墨、唯一红只给「不一致」。 */
    --bg: #f7f6f3; --ink: #111319; --ink-2: #333840; --muted: #565d68;
    --line: #e3dfd7; --bad: #b3261e; --bad-bg: #fbeceb; --bad-line: #ecc3bf;
  }}
  * {{ box-sizing: border-box; margin: 0; }}
  html, body {{ width: {w}px; height: {h}px; }}
  body {{
    background: var(--bg); color: var(--ink); padding: 56px 64px 44px;
    display: flex; flex-direction: column;
    font-family: "PingFang SC", "Noto Sans SC", "Hiragino Sans GB", system-ui, sans-serif;
    -webkit-font-smoothing: antialiased;
  }}
  .brand {{ display: flex; align-items: baseline; gap: 14px; font-size: 21px; letter-spacing: .02em; }}
  .brand b {{ color: var(--bad); font-weight: 700; }}
  .brand span {{ color: var(--ink-2); }}
  .brand i {{ font-style: normal; color: var(--muted); font-size: 17px; }}
  h1 {{ margin-top: 42px; font-size: 62px; line-height: 1.18; letter-spacing: -.01em; max-width: 960px; }}
  .stats {{ margin-top: auto; display: flex; gap: 18px; }}
  .stat {{
    flex: 1; background: #fff; border: 1px solid var(--line); border-radius: 14px;
    padding: 18px 20px 20px;
  }}
  .stat .k {{ font-size: 16px; color: var(--muted); }}
  .stat .v {{ font-size: 40px; font-weight: 700; font-variant-numeric: tabular-nums; margin-top: 6px; }}
  .stat:first-child .v {{ color: var(--ink); }}
  .stat:nth-child(3) .v {{ color: var(--bad); }}
  .fallback {{ margin-top: auto; background: var(--bad-bg); border: 1px solid var(--bad-line);
    border-radius: 14px; padding: 28px 30px; color: var(--bad); font-size: 19px; line-height: 1.7; }}
  .fallback b {{ display: block; font-size: 24px; margin-bottom: 10px; }}
  .fallback p {{ margin-top: 6px; }}
  .fallback code {{ font-size: 17px; background: #fff; border: 1px solid var(--bad-line);
    border-radius: 6px; padding: 1px 6px; }}
  footer {{
    margin-top: 26px; padding-top: 18px; border-top: 1px solid var(--line);
    display: flex; justify-content: space-between; align-items: baseline;
    font-size: 16px; color: var(--muted);
  }}
  footer b {{ color: var(--ink); font-weight: 700; }}
  .right {{ text-align: right; }}
</style></head>
<body>
  <div class="brand"><b>数验</b><span>Assay</span><i>· {esc(platform)}</i></div>
  <h1>{lead}</h1>
  {mid}
  <footer>
    <div>{esc(date)} · 样例级体检（表头 + 5 行）· <b>每条结论你都能自己验</b></div>
    <div class="right">证据逐字节存盘 · SHA-256 可重算<br>输入摘要 {esc(stamp)}</div>
  </footer>
</body></html>""")
PY

render() { # outfile
  local png="$1"
  "$CHROME" --headless=new --no-sandbox --disable-gpu \
    --hide-scrollbars --force-device-scale-factor=1 --font-render-hinting=none \
    --virtual-time-budget=5000 --window-size="$W,$H" \
    --user-data-dir="$WORK/profile" \
    --screenshot="$png" "file://$WORK/card.html" >/dev/null 2>&1
  [[ -s "$png" ]] || { echo "渲染失败：$png 是空的（Chrome 起不来？）" >&2; return 2; }
  # 尺寸是证据的一部分：窗口参数没生效就得当场停，不能把一张 800×600 的图签收。
  local got
  got="$(file -b "$png")"
  [[ "$got" == *"$W x $H"* ]] || { echo "渲出来的不是 $W×$H：$got" >&2; return 2; }
}

# 嵌摘要：在 IHDR 之后插一个 tEXt 块，CRC 按 PNG 规范重算。只加一小块，
# 像素不动，所以「同输入同字节」仍然成立（两次渲染都在同一处插入同一条）。
seal() { # png digest
  python3 - "$1" "$2" <<'PY'
import struct, sys, zlib
path, digest = sys.argv[1], sys.argv[2]
raw = open(path, "rb").read()
assert raw[:8] == b"\x89PNG\r\n\x1a\n", "不是 PNG"
pos = 8
while pos + 8 <= len(raw):
    ln = int.from_bytes(raw[pos:pos + 4], "big")
    if raw[pos + 4:pos + 8] == b"IHDR":
        at = pos + 12 + ln
        break
    pos += 12 + ln
else:
    raise SystemExit("PNG 里没有 IHDR")
body = b"Assay-Og-Input\0" + digest.encode()
chunk = struct.pack(">I", len(body)) + b"tEXt" + body + struct.pack(">I", zlib.crc32(b"tEXt" + body))
open(path, "wb").write(raw[:at] + chunk + raw[at:])
PY
}

render "$WORK/og.png"
seal "$WORK/og.png" "$DIGEST"

if [[ "$MODE" == twice ]]; then
  render "$WORK/og2.png"
  seal "$WORK/og2.png" "$DIGEST"
  a="$(shasum -a 256 "$WORK/og.png" | cut -d' ' -f1)"
  b="$(shasum -a 256 "$WORK/og2.png" | cut -d' ' -f1)"
  if [[ "$a" == "$b" ]]; then
    echo "REPEAT=identical sha256=$a"
  else
    echo "REPEAT=different $a != $b"; exit 1
  fi
fi

mkdir -p "$(dirname "$OUT")"
mv "$WORK/og.png" "$OUT"

echo "DATA=$DATA"
if [[ "$OK" == "True" ]]; then
  echo "AUDITED=$(inputs audited) WITH_PREVIEW=$(inputs withPreview) MISMATCH=$(inputs schemaMismatch) LAG90=$(inputs lagOver90Days) DATE=$(inputs date)"
  echo "SOURCE=$(inputs source)"
else
  echo "FALLBACK=1 WHY=$(inputs why)"
fi
echo "OUT=$OUT SIZE=${W}x${H} BYTES=$(wc -c < "$OUT" | tr -d ' ') DIGEST=$DIGEST"
echo "SHA256=$(shasum -a 256 "$OUT" | cut -d' ' -f1)"
echo "接着跑：just bundle && just verify-bundle（清单不收 og.png，但别让 data.json 的哈希停在旧值上）"
