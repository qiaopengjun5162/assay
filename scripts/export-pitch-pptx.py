#!/usr/bin/env python3
"""把逐页截图装订成 16:9 的 pptx（每页整幅图）。

    export-pitch-pptx.py <shots_dir> <out.pptx> <expected_count>

按文件名排序（p01.png, p02.png, ...），一页一图，不做任何裁剪或缩放比例变化。
生成后读回自证：页数 == 图数 == expected_count。
图片版：投屏与 PDF 看着一样，但文字不能在 PowerPoint 里改——改内容请改 HTML 重跑。
"""

import sys
from pathlib import Path

from pptx import Presentation
from pptx.util import Inches

SHAPE_PICTURE = 13


def build(shots_dir: Path, out: Path, expected: int) -> None:
    shots = sorted(shots_dir.glob("p*.png"))
    if len(shots) != expected:
        raise SystemExit(
            f"截图 {len(shots)} 张 ≠ 对外页 {expected} 页：先跑 scripts/export-pitch.sh"
        )

    prs = Presentation()
    # 16:9：1920×1080 在 144dpi 下正好 13.3333×7.5 in
    prs.slide_width = Inches(13.3333)
    prs.slide_height = Inches(7.5)
    blank = prs.slide_layouts[6]

    for shot in shots:
        slide = prs.slides.add_slide(blank)
        slide.shapes.add_picture(
            str(shot), 0, 0, width=prs.slide_width, height=prs.slide_height
        )

    props = prs.core_properties
    props.title = "数验 Assay — 演示稿"
    props.subject = "赛道 3 · 项目号 27"
    props.author = "assay"
    props.comments = "每页整幅截图，不可编辑；源稿 docs/assay-pitch-2026-12-08.html，改后重跑 just pitch-export"

    out.parent.mkdir(parents=True, exist_ok=True)
    prs.save(str(out))

    chk = Presentation(str(out))
    pages = len(chk.slides)
    pics = sum(
        1 for s in chk.slides for sh in s.shapes if sh.shape_type == SHAPE_PICTURE
    )
    if pages != expected or pics != expected:
        raise SystemExit(f"读回不一致：{pages} 页 / {pics} 图 / 期望 {expected}")
    size = out.stat().st_size / 1024 / 1024
    print(f"   {out}  {pages} 页 / {pics} 图 / {size:.1f} MB")


if __name__ == "__main__":
    if len(sys.argv) != 4:
        raise SystemExit(__doc__)
    build(Path(sys.argv[1]), Path(sys.argv[2]), int(sys.argv[3]))
