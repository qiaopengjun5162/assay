#!/usr/bin/env bash
# 演示稿导出：docs/assay-pitch-2026-12-08.html  →  docs/assay-pitch-2026-12-08.{pdf,pptx}
#
#   bash scripts/export-pitch.sh pdf     # 白底纸面版（吃稿子自带的 @media print，17 页，文字可搜）
#   bash scripts/export-pitch.sh pptx    # 投屏原样（逐页 2x 截图装订成 16:9，文字不可编辑）
#   bash scripts/export-pitch.sh all     # 两份都出（默认）
#
# 口径全部动态解析，不写死页数：对外页 = section.page 里不带 internal / notes 的那些。
# 中间产物落在 target/pitch-export/（可随时删）；成稿落 docs/（要被 git 跟踪）。
# 一次性导出物，不进 just check。
set -euo pipefail

cd "$(git rev-parse --show-toplevel)"

CHROME="${CHROME:-/Applications/Google Chrome.app/Contents/MacOS/Google Chrome}"
SRC="docs/assay-pitch-2026-12-08.html"
OUT_PDF="docs/assay-pitch-2026-12-08.pdf"
OUT_PPTX="docs/assay-pitch-2026-12-08.pptx"
WORK="target/pitch-export"
MODE="${1:-all}"

[ -f "$SRC" ] || { echo "找不到源稿：$SRC" >&2; exit 1; }
[ -x "$CHROME" ] || { echo "找不到 Chrome：$CHROME（可用 CHROME=... 指定）" >&2; exit 1; }
mkdir -p "$WORK"

# 对外页位次（1-based，与 #pN 对应）
out_pages() {
  python3 - "$SRC" <<'PY'
import re
import sys

html = open(sys.argv[1], encoding="utf-8").read()
secs = re.findall(r'<section class="([^"]*)"', html)
keep = [str(i + 1) for i, c in enumerate(secs) if "internal" not in c and "notes" not in c]
print(" ".join(keep))
PY
}

PAGES="$(out_pages)"
EXPECTED="$(printf '%s\n' $PAGES | wc -l | tr -d ' ')"
echo "源稿：$SRC"
echo "对外页：$EXPECTED 页（位次 $PAGES）"

# 截图副本：只多一条隐藏计时角标 / 进度条，源稿不动
patch_copy() {
  local out="$WORK/pitch-nohud.html"
  python3 - "$SRC" "$out" <<'PY'
import sys

src, out = sys.argv[1], sys.argv[2]
html = open(src, encoding="utf-8").read()
patch = "<style>.hud, .bar { display: none !important; }</style>\n</body>"
if "</body>" not in html:
    raise SystemExit("源稿里没有 </body>，拒绝猜测插入点")
open(out, "w", encoding="utf-8").write(html.replace("</body>", patch, 1))
PY
  echo "$out"
}

export_pdf() {
  echo "-- PDF"
  local err="$WORK/pdf-err.log"
  # print-to-pdf 偶发静默失败（进程 0 退出、文件不在）：重试三次，以文件存在为判据
  for i in 1 2 3; do
    rm -f "$OUT_PDF"
    "$CHROME" --headless --no-sandbox --disable-gpu \
      --user-data-dir="$WORK/chrome-pdf" \
      --virtual-time-budget=8000 --no-pdf-header-footer \
      --print-to-pdf="$OUT_PDF" \
      "file://$PWD/$SRC" >/dev/null 2>"$err" || true
    [ -s "$OUT_PDF" ] && break
    echo "   第 $i 次未产出，重试" >&2
  done
  [ -s "$OUT_PDF" ] || { echo "PDF 导出失败，见 $err" >&2; exit 1; }

  local got
  got="$(pdfinfo "$OUT_PDF" 2>/dev/null | awk '/^Pages:/ {print $2}')"
  if [ "$got" != "$EXPECTED" ]; then
    echo "PDF 页数 $got ≠ 对外页 $EXPECTED，判失败（检查 @media print 里有没有页面被规则吃掉）" >&2
    exit 1
  fi
  echo "   $OUT_PDF  $got 页（对外 $EXPECTED 页）  $(du -h "$OUT_PDF" | cut -f1)"
}

export_pptx() {
  echo "-- PPTX"
  local patched shots
  patched="$(patch_copy)"
  shots="$WORK/shots"
  mkdir -p "$shots"

  # 换过页面编号时旧图会留在目录里，globs 会把它们一起装订进去
  for f in "$shots"/p*.png; do
    [ -e "$f" ] || continue
    n="$(basename "$f" .png)"; n="${n#p}"
    case " $PAGES " in
      *" $((10#$n)) "*) ;;
      *) rm -f "$f"; echo "   清掉残留 $f" ;;
    esac
  done

  local stale=0
  for n in $PAGES; do
    [ -s "$shots/$(printf 'p%02d.png' "$n")" ] || stale=1
  done
  # 源稿比截图新才重截：截图本身就是从源稿渲染的，比时间戳足够
  if [ "${FORCE_SHOTS:-0}" = "1" ] || [ "$stale" = "1" ] || [ "$SRC" -nt "$shots" ]; then
    echo "   逐页截图（2x，1080p 视口，关掉入场动画）"
    for n in $PAGES; do
      "$CHROME" --headless --no-sandbox --disable-gpu --hide-scrollbars \
        --user-data-dir="$WORK/chrome-shot" \
        --window-size=1920,1080 --force-device-scale-factor=2 \
        --force-prefers-reduced-motion --virtual-time-budget=6000 \
        --screenshot="$shots/$(printf 'p%02d.png' "$n")" \
        "file://$PWD/$patched#p$n" >/dev/null 2>&1
      printf '   p%02d\n' "$n"
    done
  else
    echo "   复用已有截图（FORCE_SHOTS=1 可强制重截）"
  fi

  local py=""
  for c in "${PPTX_PYTHON:-}" python3; do
    [ -n "$c" ] && "$c" -c 'import pptx' 2>/dev/null && { py="$c"; break; }
  done
  [ -n "$py" ] || {
    echo "缺 python-pptx：python3 -m venv /tmp/pptxenv && /tmp/pptxenv/bin/pip install python-pptx" >&2
    echo "然后用 PPTX_PYTHON=/tmp/pptxenv/bin/python 重跑" >&2
    exit 1
  }

  "$py" scripts/export-pitch-pptx.py "$shots" "$OUT_PPTX" "$EXPECTED"
}

rm -rf "$WORK"/chrome-* >/dev/null 2>&1 || true
case "$MODE" in
  pdf) export_pdf ;;
  pptx) export_pptx ;;
  all) export_pdf; export_pptx ;;
  *) echo "用法：bash scripts/export-pitch.sh [pdf|pptx|all]" >&2; exit 2 ;;
esac
rm -rf "$WORK"/chrome-* >/dev/null 2>&1 || true

echo "完成。成稿在 docs/：用 'git add docs/assay-pitch-2026-12-08.*' 纳入版本管理——"
echo "它们不进库就会被 checkout / clean 顺手清掉。"
