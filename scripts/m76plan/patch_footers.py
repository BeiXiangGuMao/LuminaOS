#!/usr/bin/env python3
"""Post-process: patch footer instrText per section page-number format
(Roman for front matter, arabic for body) and strip empty <w:pgNumType/>."""
import re, shutil, sys, zipfile, os

DOCX = "/home/z/my-project/download/LuminaOS-M76-开发路径规划.docx"
TMP = "/tmp/docx_patch"

if os.path.exists(TMP):
    shutil.rmtree(TMP)
os.makedirs(TMP)

with zipfile.ZipFile(DOCX) as z:
    z.extractall(TMP)

doc_path = os.path.join(TMP, "word", "document.xml")
rels_path = os.path.join(TMP, "word", "_rels", "document.xml.rels")
with open(doc_path, encoding="utf-8") as f:
    doc = f.read()
with open(rels_path, encoding="utf-8") as f:
    rels = f.read()

# rId -> footer file map
rid_map = dict(re.findall(r'<Relationship[^>]*Id="([^"]+)"[^>]*Target="(footer\d+\.xml)"', rels))

# Walk sectPr blocks in order; capture pgNumType fmt + default footerReference
sect_fmts = []  # (footer_file, fmt)
for sect in re.findall(r"<w:sectPr.*?</w:sectPr>", doc, re.S):
    fmt_m = re.search(r'<w:pgNumType[^>]*w:fmt="([^"]+)"', sect)
    foot_m = re.search(r'<w:footerReference[^>]*w:type="default"[^>]*r:id="([^"]+)"', sect) or \
             re.search(r'<w:footerReference[^>]*r:id="([^"]+)"[^>]*w:type="default"', sect)
    if foot_m and foot_m.group(1) in rid_map:
        sect_fmts.append((rid_map[foot_m.group(1)], fmt_m.group(1) if fmt_m else None))

print("section footer formats:", sect_fmts)

patched = 0
for footer_file, fmt in sect_fmts:
    if not fmt:
        continue
    fpath = os.path.join(TMP, "word", footer_file)
    with open(fpath, encoding="utf-8") as f:
        fx = f.read()
    if fmt == "upperRoman":
        new = "PAGE \\* ROMAN \\* MERGEFORMAT"
    else:
        new = "PAGE \\* arabic \\* MERGEFORMAT"
    fx2, n = re.subn(
        r'(<w:instrText[^>]*>)\s*PAGE\s*(</w:instrText>)',
        r'\g<1>' + new.replace("\\", "\\\\") + r'\g<2>',
        fx)
    if n:
        with open(fpath, "w", encoding="utf-8") as f:
            f.write(fx2)
        patched += n
        print(f"patched {footer_file}: {n} field(s) -> {new}")

# Strip empty pgNumType (cover section artifact)
doc2, n_strip = re.subn(r"<w:pgNumType/>", "", doc)
if n_strip:
    with open(doc_path, "w", encoding="utf-8") as f:
        f.write(doc2)
    print(f"stripped {n_strip} empty pgNumType")

# Repack
out = DOCX
if os.path.exists(out):
    os.remove(out)
zf = zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED)
for root, _, files in os.walk(TMP):
    for name in files:
        full = os.path.join(root, name)
        arc = os.path.relpath(full, TMP)
        zf.write(full, arc)
zf.close()
print(f"repacked: {out} (fields patched: {patched})")
