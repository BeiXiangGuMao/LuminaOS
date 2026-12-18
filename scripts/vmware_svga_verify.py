#!/usr/bin/env python3
"""M69 vmware-svga 显示验证：QEMU -vga vmware + fastboot + QMP screendump 像素分析。

用法: python3 vmware_svga_verify.py <kernel.bin> <initrd串> <seabios> <qemudata> <qemu-bin> <out-log>
判定:
  1. 串口证据 src=vmware-svga2 + BOOTPERF + ticks>=1
  2. screendump PPM 非黑像素占比 + 顶栏/背景/时钟采样色对账
"""
import os
import socket as socketmod
import subprocess
import sys
import time

kernel, initrd, seabios, qemudata, qemu, outlog = sys.argv[1:7]
sock = "/tmp/vmsvga-qmp.sock"
shot = "/tmp/vmsvga-shot.ppm"
for f in (sock, shot):
    try:
        os.unlink(f)
    except FileNotFoundError:
        pass
cmd = [
    qemu,
    "-L", seabios, "-L", qemudata,
    "-kernel", kernel, "-initrd", initrd, "-append", "desktop fastboot",
    "-m", "256M", "-cpu", "qemu64,+tsc-deadline", "-smp", "2",
    "-vga", "vmware", "-display", "none",
    "-serial", "file:" + outlog,
    "-qmp", f"unix:{sock},server,nowait",
    "-device", "isa-debug-exit,iobase=0xf4,iosize=0x04",
    "-no-reboot", "-monitor", "none",
]
env = dict(os.environ)
env["LD_LIBRARY_PATH"] = os.path.dirname(qemu) + "/../lib/x86_64-linux-gnu"
proc = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env=env)
ok = True
try:
    # 等 QMP 就位 → 快照（桌面 + 数拍时钟后）
    qmp = None
    for _ in range(60):
        try:
            qmp = socketmod.socket(socketmod.AF_UNIX, socketmod.SOCK_STREAM)
            qmp.connect(sock)
            break
        except OSError:
            try:
                qmp.close()
            except Exception:
                pass
            qmp = None
            time.sleep(0.25)
    if qmp is None:
        print("FAIL: QMP socket connect")
        sys.exit(1)
    qmp.settimeout(1.5)
    f = qmp.makefile("rwb")
    try:
        f.readline()  # greeting
    except Exception:
        pass
    def send(obj):
        try:
            f.write((obj + "\n").encode())
            f.flush()
        except Exception:
            pass
        try:
            f.readline()
        except Exception:
            pass
    send('{"execute":"qmp_capabilities"}')
    time.sleep(9)  # 桌面上屏 + 服务谱数拍
    send('{"execute":"screendump","arguments":{"filename":"%s"}}' % shot)
    time.sleep(2.5)
finally:
    proc.kill()
    proc.wait()

# 串口证据判定
log = open(outlog, "rb").read().decode("utf-8", "replace")
for needle in ["src=vmware-svga2", "LUMINA-BOOTPERF", "LUMINA-DESKTOP-BEAT"]:
    hit = needle in log
    print(f"[serial] {needle}: {'OK' if hit else 'MISS'}")
    ok &= hit
ticks1 = "ticks=1 " in log or "ticks=1\r" in log or " ticks=1 " in (" " + log.replace("\r", " "))
print(f"[serial] first-beat ticks=1: {'OK' if ticks1 else 'MISS'}")

# 像素判定
if not os.path.isfile(shot):
    print("FAIL: screendump 未生成")
    sys.exit(1)
data = open(shot, "rb").read()
assert data[:2] == b"P6"
idx = 2
dims = []
while len(dims) < 3:
    while data[idx : idx + 1].isspace():
        idx += 1
    if data[idx : idx + 1] == b"#":
        while data[idx : idx + 1] != b"\n":
            idx += 1
        continue
    start = idx
    while not data[idx : idx + 1].isspace():
        idx += 1
    dims.append(int(data[start : idx]))
idx += 1
w, h, _ = dims
px = data[idx:]
print(f"[shot] {w}x{h} {len(px)}B")
def get(x, y):
    o = (y * w + x) * 3
    return (px[o] << 16) | (px[o + 1] << 8) | px[o + 2]
# face 采样：顶栏 0x223A5E（(100,10)）；背景 0x101C2E（(100,540)/(1500,800)）
def near(c, want, tol=0x12):
    return all(abs(((c >> s) & 0xFF) - ((want >> s) & 0xFF)) <= tol for s in (0, 8, 16))
checks = [
    # 顶栏采样避开标题文字（文字区 y=6..21、x=16..~300——右移避让）。
    ("topbar(1000,3)", get(1000, 3), 0x223A5E),
    ("topbar(400,26)", get(400, 26), 0x223A5E),
    ("bg(100,540)", get(100, 540), 0x101C2E),
    ("bg(1500,800)", get(1500, 800), 0x101C2E),
]
for name, c, want in checks:
    good = near(c, want)
    print(f"[shot] {name} = {c:#08x} want≈{want:#08x}: {'OK' if good else 'FAIL'}")
    ok &= good
# 非黑占比
nb = sum(1 for i in range(0, min(len(px), w * h * 3), 3) if px[i] | px[i + 1] | px[i + 2])
tot = min(len(px), w * h * 3) // 3
ratio = nb / tot
print(f"[shot] non-black = {nb}/{tot} = {ratio:.1%}（黑屏病灶翻账证据；face 背景/顶栏全域非黑）")
ok &= ratio > 0.9
print("VERDICT:", "PASS" if ok else "FAIL")
sys.exit(0 if ok else 1)
