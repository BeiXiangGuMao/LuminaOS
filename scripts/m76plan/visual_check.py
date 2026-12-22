#!/usr/bin/env python3
"""Programmatic visual verification of rendered pages:
- blank/near-blank page detection
- cover dark-block color sampling (GO-1: bg 1A2330, accent D4875A)
- ink coverage per page
"""
from PIL import Image
import glob, sys

pages = sorted(glob.glob("/tmp/render/page-*.jpg"))
if not pages:
    print("NO PAGES"); sys.exit(1)

print(f"total pages: {len(pages)}")
issues = []
for p in pages:
    im = Image.open(p).convert("RGB")
    w, h = im.size
    px = im.load()
    # sample grid for stats
    total = 0; ink = 0
    dark = 0; orange = 0
    for y in range(0, h, 4):
        for x in range(0, w, 4):
            r, g, b = px[x, y]
            total += 1
            if r + g + b < 600:  # non-white-ish
                ink += 1
                if r < 60 and g < 70 and b < 90 and b > r:  # dark navy-ish
                    dark += 1
                if 180 < r < 240 and 110 < g < 165 and 60 < b < 120:  # accent orange-ish
                    orange += 1
    ink_ratio = ink / total
    name = p.split("/")[-1]
    tag = ""
    if ink_ratio < 0.005:
        tag = "NEAR-BLANK!"
        issues.append(name)
    print(f"{name}: ink={ink_ratio:.3f} darkNavy={dark/total:.3f} accent={orange/total:.4f}{tag}")

# Cover-specific: expect page-01 dominated by dark navy in upper half + orange divider
im = Image.open(pages[0]).convert("RGB")
w, h = im.size
px = im.load()
upper_dark = 0; upper_total = 0
for y in range(int(h*0.05), int(h*0.40), 2):
    for x in range(int(w*0.1), int(w*0.9), 2):
        r, g, b = px[x, y]
        upper_total += 1
        if r < 70 and g < 80 and b < 100:
            upper_dark += 1
print(f"cover upper dark-block ratio: {upper_dark/upper_total:.3f} (expect > 0.85)")
if upper_dark / upper_total < 0.85:
    issues.append("cover-dark-block-missing")

print("\nRESULT:", "ISSUES: " + ", ".join(issues) if issues else "ALL VISUAL CHECKS PASSED")
