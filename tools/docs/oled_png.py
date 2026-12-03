#!/usr/bin/env python3
"""Turn the OLED screens written by `oled_gallery` (64 lines of ./#) into PNGs.

usage: uv run --with pillow python tools/docs/oled_png.py <dir with .txt> <output dir>
Each 128 x 64 screen becomes a 4x image with a thin bezel, white on black like the panel.
"""
import pathlib, sys
from PIL import Image

src, dst = map(pathlib.Path, sys.argv[1:3])
dst.mkdir(parents=True, exist_ok=True)
S, PAD = 4, 10
for f in sorted(src.glob("*.txt")):
    rows = f.read_text().splitlines()[:64]
    im = Image.new("RGB", (128, 64), (4, 6, 10))
    for y, r in enumerate(rows):
        for x, c in enumerate(r[:128]):
            if c == "#":
                im.putpixel((x, y), (236, 242, 255))
    out = Image.new("RGB", (128 * S + 2 * PAD, 64 * S + 2 * PAD), (22, 26, 36))
    out.paste(im.resize((128 * S, 64 * S), Image.NEAREST), (PAD, PAD))
    out.save(dst / f"{f.stem}.png", optimize=True)
    print(f.stem)
