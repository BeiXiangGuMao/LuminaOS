#!/usr/bin/env python3
"""M75 交付域证据打包：PPM 快照转 PNG + 证据日志归集（download/ 交付域）。"""
import os
import shutil
import sys

DL = "/home/z/my-project/download"
LOGS = "/home/z/lumina-build/logs"
os.makedirs(DL, exist_ok=True)

# ① PNG：e2e 关键快照（PIL 转换）。
from PIL import Image

def png(src, dst):
    img = Image.open(src)
    img.save(dst, "PNG", optimize=True)
    print(f"[png] {dst} ({os.path.getsize(dst)} B)")

png("/tmp/m75-con-open.ppm", f"{DL}/m75-desktop-deskcon-open.png")
png("/tmp/m75-con-help.ppm", f"{DL}/m75-desktop-deskcon-help.png")
png("/tmp/m75-con-hover.ppm", f"{DL}/m75-desktop-close-hover.png")

# ② 证据日志（串口全文 + bootperf + 温复位）。
pairs = [
    ("/tmp/m75-deskcon-r4.log", "m75-deskcon-e2e.log"),
    ("/tmp/m75-usbtab-r1.log", "m75-usbtablet-e2e.log"),
    ("/tmp/m75-interact-r1.log", "m75-window-interact-e2e.log"),
    ("/tmp/m75-vmware-r1.log", "m75-vmware-pixel.log"),
    (f"{LOGS}/iso-boottest-bios.log", "iso-boottest-bios.log"),
    (f"{LOGS}/iso-bootperf-bios.log", "iso-bootperf-bios.log"),
    (f"{LOGS}/iso-boottest-efi.log", "iso-boottest-efi.log"),
    (f"{LOGS}/iso-bootperf-efi.log", "iso-bootperf-efi.log"),
    (f"{LOGS}/warmreset-m69b-1797875924.log", "warmreset-m75.log"),
]
for src, dst in pairs:
    if os.path.isfile(src):
        shutil.copy2(src, f"{DL}/{dst}")
        print(f"[log] {dst} ({os.path.getsize(src)} B)")
    else:
        print(f"[miss] {src}")

# ③ ISO + sha256。
img_dir = "/home/z/lumina-build/artifacts/image"
shutil.copy2(f"{img_dir}/lumina-os-v0.56.0.iso", f"{DL}/lumina-os-v0.56.0.iso")
shutil.copy2(f"{img_dir}/lumina-os-v0.56.0.iso.sha256", f"{DL}/lumina-os-v0.56.0.iso.sha256")
print("[iso] lumina-os-v0.56.0.iso", os.path.getsize(f"{DL}/lumina-os-v0.56.0.iso"), "B")
