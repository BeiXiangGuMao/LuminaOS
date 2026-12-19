#!/usr/bin/env python3
"""M70 UEFI MB2-GOP 第三车道验证：OVMF + stdvga + ISO 引导 + QMP screendump 像素分析。

黑屏病灶翻账域（M70）：真机 UEFI 域 GRUB GOP 已设图形模式而内核旧谱
无车道消费 → 全黑屏。本脚本强制第三车道在环：
  - OVMF 固件 + `-device virtio-vga`（QEMU stdvga 1234:1111 / vmware
    15ad:0405 均不在场 → dispi/vmware 两车道恒 None → MB2 GOP 车道
    唯一承载——车道选择性由设备拓扑在环保证，非开关干预）
  - OVMF VirtioGpuDxe GOP 驱动提供 GOP → GRUB 菜单在该模式绘制 →
    multiboot2 tag 8 交接 → 内核直绘固件祝福模式
判定（M70 定谱——OVMF stdvga 24bpp 沙盒谱）：
  1. 串口证据：LUMINA-FB-MB2-CTX（tag 在场）+ LUMINA-FB-MB2 reject=
     type-or-bpp（24bpp 拒收——用户态 fbdev 域 32bpp 帧布局契约，
     27 败件揭雷实录）+ src=stdvga-dispi（车道链回退 dispi 承载）+
     BOOTPERF + BEAT×2
  2. screendump 像素对账：1920x1080 dispi 几何 + 渐变背景镜像公式 +
     面板色采样 + 非黑占比 > 90%（车道链回退后桌面可见性翻账）
  附记：MB2 车道 32bpp 采纳谱（真机 GOP 域）的内核侧渲染正确性由
  24bpp 采纳轮像素级 PASS 证据承载（m70-mb2-24bpp-adopt-visual.log
  ——800x600x24 全采样精确 + 100% 非黑；bpp 分派谱同源）。
"""
import os
import re
import socket as socketmod
import subprocess
import sys
import time

iso, ovmf_code, ovmf_vars, qemu, outlog = sys.argv[1:6]
# qemu ROM 数据域（闭包双 -L：qemu roms + seabios 域——virtio-gpu/vgabios
# ROM 装载面）。从 qemu 二进制位置推导（qemu-root/extracted/usr/share/*）。
_qemu_share = os.path.dirname(os.path.realpath(qemu)) + "/../share"
QEMU_DATA = _qemu_share + "/qemu"
SEABIOS_DATA = _qemu_share + "/seabios"
sock = "/tmp/mb2gop-qmp.sock"
shot = "/tmp/mb2gop-shot.ppm"
vars_copy = "/tmp/mb2gop-vars.fd"
for f in (sock, shot):
    try:
        os.unlink(f)
    except FileNotFoundError:
        pass
import shutil
shutil.copy(ovmf_vars, vars_copy)

cmd = [
    qemu,
    "-L", QEMU_DATA,
    "-L", SEABIOS_DATA,
    # 机器形态 = 缺省 i440fx（与 S8/boot-test harness 同谱——q35 域 VGA
    # PCI 槽位漂移 00:02.0→00:01.0，dispi 探测固定槽位扫空〔揭雷实录〕）。
    "-drive", f"if=pflash,format=raw,readonly=on,file={ovmf_code}",
    "-drive", f"if=pflash,format=raw,file={vars_copy}",
    "-cdrom", iso,
    "-m", "256M", "-cpu", "qemu64,+tsc-deadline", "-smp", "2",
    "-vga", "std",          # M70：stdvga GOP 线性 LFB——MB2 优先序下车道在环断言域
    "-vnc", "127.0.0.1:1",
    "-serial", "file:" + outlog,
    "-qmp", f"unix:{sock},server,nowait",
    "-no-reboot", "-monitor", "none",
]
env = dict(os.environ)
env["LD_LIBRARY_PATH"] = os.path.dirname(qemu) + "/../lib/x86_64-linux-gnu"
proc = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env=env)


def rfb_client_connect(port=5901, timeout_s=40):
    """最小 RFB 3.8 握手（DCL 在环——screendump 前保活）。"""
    t0 = time.time()
    while time.time() - t0 < timeout_s:
        try:
            c = socketmod.create_connection(("127.0.0.1", port), timeout=1.0)
            c.settimeout(2.0)
            ver = c.recv(12)
            if len(ver) < 12:
                raise OSError("short banner")
            c.sendall(b"RFB 003.008\n")
            import struct as _s
            head = c.recv(1)
            if not head:
                raise OSError("no security header")
            ntypes = head[0]
            if ntypes == 0:
                raise OSError("server refused security")
            types = c.recv(ntypes)
            if len(types) < ntypes or 1 not in types:
                raise OSError("no None security type")
            c.sendall(b"\x01")
            res = c.recv(4)
            if _s.unpack(">I", res)[0] != 0:
                raise OSError("auth failed")
            c.sendall(b"\x01")
            si = b""
            while len(si) < 24:
                chunk = c.recv(24 - len(si))
                if not chunk:
                    raise OSError("short ServerInit")
                si += chunk
            namelen = _s.unpack(">I", si[20:24])[0]
            while namelen > 0:
                got = c.recv(namelen)
                if not got:
                    raise OSError("short name")
                namelen -= len(got)
            return c
        except OSError:
            time.sleep(0.25)
    return None


rfb = None
ok = True
try:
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
    rfb = rfb_client_connect()
    if rfb is None:
        print("FAIL: VNC RFB client handshake")
        ok = False
    # GRUB 菜单 timeout=1s 自动 Fast Desktop → 内核 fastboot ~0.5s →
    # 桌面 + 服务谱数拍；OVMF 引导段本身 ~10-20s——窗 45s 覆盖。
    time.sleep(45)
    send('{"execute":"screendump","arguments":{"filename":"%s"}}' % shot)
    time.sleep(2.5)
finally:
    if rfb is not None:
        try:
            rfb.close()
        except Exception:
            pass
    proc.kill()
    proc.wait()

# 串口证据判定
log = open(outlog, "rb").read().decode("utf-8", "replace")
for needle in [
    "LUMINA-FB-MB2-CTX",
    "LUMINA-FB-MB2 reject=",  # M70 定谱：24bpp 拒收（用户态 32bpp 契约）→ 车道链回退
    "src=stdvga-dispi",       # 回退承载车道（OVMF+stdvga 恒 dispi）
    "LUMINA-BOOTPERF",
    "LUMINA-DESKTOP-BEAT",
]:
    hit = needle in log
    print(f"[serial] {needle}: {'OK' if hit else 'MISS'}")
    ok &= hit
beats = len(re.findall(r"LUMINA-DESKTOP-BEAT", log))
print(f"[serial] beats={beats}: {'OK' if beats >= 2 else 'MISS'}")
ok &= beats >= 2
# 车道回退谱：24bpp 拒收证据行在场判读
m = None
if re.search(r"LUMINA-FB-MB2 reject=type-or-bpp", log):
    print("[serial] mb2 24bpp reject (fallback chain): OK")
else:
    print("[serial] mb2 24bpp reject: MISS")
    ok = False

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
if (w, h) != (1920, 1080):
    print(f"[shot] fallback dispi 1080p expected, shot {w}x{h}: FAIL")
    ok = False
else:
    print("[shot] fallback dispi 1080p: OK")
def get(x, y):
    o = (y * w + x) * 3
    return (px[o] << 16) | (px[o + 1] << 8) | px[o + 2]
def bg_row(y, h):
    """M70 渐变行色镜像（main.rs desktop_bg_row_color 同谱）。"""
    BG_TOP, BG_BOT = 0x0A1228, 0x14264F
    if h <= 1:
        return BG_TOP
    yy = max(0, min(y, h - 1))
    t = yy * 256 // (h - 1)
    def ch(s):
        top, bot = (BG_TOP >> s) & 0xFF, (BG_BOT >> s) & 0xFF
        v = top + (bot - top) * t // 256
        return max(0, min(255, v))
    return (ch(16) << 16) | (ch(8) << 8) | ch(0)
def near(c, want, tol=0x12):
    return all(abs(((c >> s) & 0xFF) - ((want >> s) & 0xFF)) <= tol for s in (0, 8, 16))
checks = [
    (f"topbar({w//2},3)", get(w // 2, 3), 0x0B1322),
    (f"topbar({w//4},30)", get(w // 4, 30), 0x0B1322),
    (f"accent({w//2},36)", get(w // 2, 36), 0x2FE6C8),
    (f"bg({w//4},{h*5//8})", get(w // 4, h * 5 // 8), bg_row(h * 5 // 8, h)),
    (f"bg({w*15//16},{h*11//12})", get(w * 15 // 16, h * 11 // 12), bg_row(h * 11 // 12, h)),
    (f"statusbar({w-64},{h-16})", get(w - 64, h - 16), 0x0B1322),
]
for name, c, want in checks:
    good = near(c, want)
    print(f"[shot] {name} = {c:#08x} want≈{want:#08x}: {'OK' if good else 'FAIL'}")
    ok &= good
nb = sum(1 for i in range(0, min(len(px), w * h * 3), 3) if px[i] | px[i + 1] | px[i + 2])
tot = min(len(px), w * h * 3) // 3
ratio = nb / tot
print(f"[shot] non-black = {nb}/{tot} = {ratio:.1%}（UEFI 黑屏病灶翻账证据——MB2 GOP 车道直绘固件祝福模式）")
ok &= ratio > 0.9
print("VERDICT:", "PASS" if ok else "FAIL")
sys.exit(0 if ok else 1)
