#!/usr/bin/env python3
"""M69/M69b/M70 vmware-svga 显示验证：QEMU -vga vmware + fastboot + QMP screendump 像素分析。

用法: python3 vmware_svga_verify.py <kernel.bin> <initrd串> <seabios> <qemudata> <qemu-bin> <out-log>
判定:
  1. 串口证据 src=vmware-svga2 + BOOTPERF + ticks>=1 + LUMINA-FB-VMSVGA 自适应证据行
  2. screendump 像素对账——几何自适应（M69b）：屏宽高从串口证据行解析
     （tgt=WxH），采样点按实际几何推导；非黑占比 + 采样色双判据。
     M70 桌面改版：渐变背景镜像公式（bg_row）+ 面板色 0x0B1322 +
     青绿强调线采样点随行对账。
  3. M69b 双段式 setmode：QEMU vmsvga 表面重建怪癖（fw == 初态表面 →
     单段永不重建）→ 挂 -vnc 监听（DCL 注册 → gui 定时器在环 →
     1080p→fw 两段各自重建表面）。无 -display none（无 DCL 无定时器）。
"""
import os
import re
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
    "-vga", "vmware",
    "-vnc", "127.0.0.1:0",  # M69b：DCL 注册 → gui 定时器在环（双段 setmode 表面重建域）
    "-serial", "file:" + outlog,
    "-qmp", f"unix:{sock},server,nowait",
    "-device", "isa-debug-exit,iobase=0xf4,iosize=0x04",
    "-no-reboot", "-monitor", "none",
]
env = dict(os.environ)
env["LD_LIBRARY_PATH"] = os.path.dirname(qemu) + "/../lib/x86_64-linux-gnu"
proc = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env=env)


def rfb_client_connect(port=5900, timeout_s=20):
    """最小 RFB 3.8 握手（QEMU VNC DCL 域驱动——客户端在环 → vnc_refresh
    30Hz 调 graphic_hw_update → vmsvga 双段式 setmode 的表面重建拍在环；
    无客户端域 vnc_refresh 直接 idle（3000ms）不驱动设备更新——揭雷实录）。
    握手完成即客户端入 vd->clients，本脚本保持连接至 screendump 之后。"""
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
            # RFB 3.8：u8 类型数 N + N 个 u8 类型（0 = 失败 + u32 原因）
            head = c.recv(1)
            if not head:
                raise OSError("no security header")
            ntypes = head[0]
            if ntypes == 0:
                raise OSError("server refused security")
            types = c.recv(ntypes)
            if len(types) < ntypes or 1 not in types:
                raise OSError("no None security type")
            c.sendall(b"\x01")  # 选 None
            res = c.recv(4)
            if _s.unpack(">I", res)[0] != 0:
                raise OSError("auth failed")
            c.sendall(b"\x01")  # ClientInit shared=1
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
            time.sleep(0.2)
    return None


rfb = None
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
    # M69b：VNC 客户端在环（vnc_refresh → graphic_hw_update 30Hz——
    # 双段式 setmode 表面重建拍驱动；无客户端域设备更新恒缺位）。
    rfb = rfb_client_connect()
    if rfb is None:
        print("FAIL: VNC RFB client handshake")
        ok = False
    time.sleep(9)  # 桌面上屏 + 服务谱数拍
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
for needle in ["src=vmware-svga2", "LUMINA-BOOTPERF", "LUMINA-DESKTOP-BEAT"]:
    hit = needle in log
    print(f"[serial] {needle}: {'OK' if hit else 'MISS'}")
    ok &= hit
ticks1 = "ticks=1 " in log or "ticks=1\r" in log or " ticks=1 " in (" " + log.replace("\r", " "))
print(f"[serial] first-beat ticks=1: {'OK' if ticks1 else 'MISS'}")
ok &= ticks1
# M69b 自适应证据行：tgt=WxH + src 车道标签
m = re.search(r"LUMINA-FB-VMSVGA.*?fw=(\d+)x(\d+).*?tgt=(\d+)x(\d+).*?src=(\S+)", log)
if m:
    fw_w, fw_h, tw, th, src = m.groups()
    print(f"[serial] adaptive: fw={fw_w}x{fw_h} tgt={tw}x{th} src={src}: OK")
    if src == "fw-native":
        print(f"[serial] fw-native lane adopted: OK")
else:
    print("[serial] adaptive evidence line: MISS")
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
if m:
    print(f"[shot] serial-tgt={tw}x{th} vs shot {w}x{h}: {'OK' if (w, h) == (int(tw), int(th)) else 'FAIL'}")
    ok &= (w, h) == (int(tw), int(th))
def get(x, y):
    o = (y * w + x) * 3
    return (px[o] << 16) | (px[o + 1] << 8) | px[o + 2]
# face 采样（M70 改版——渐变镜像公式同谱对账）：
#   顶栏面板 y<36：(w/2, 3) + (w/4, 30) → 0x0B1322
#   顶栏下缘强调线 y=36,37：(w/2, 36) → 0x2FE6C8
#   渐变背景：(w/4, h*5//8) + (w*15//16, h*11//12) → bg_row(y,h)〔避开底栏〕
#   底栏面板：(w/2, h-16) → 0x0B1322（避开文字行 y=h-24..h-9）
def bg_row(y, h):
    """M70 渐变行色镜像（main.rs desktop_bg_row_color 同谱：
    t = y*256//(h-1)，逐通道线性插值 0x0A1228→0x14264F）。"""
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
# 非黑占比
nb = sum(1 for i in range(0, min(len(px), w * h * 3), 3) if px[i] | px[i + 1] | px[i + 2])
tot = min(len(px), w * h * 3) // 3
ratio = nb / tot
print(f"[shot] non-black = {nb}/{tot} = {ratio:.1%}（黑屏病灶翻账证据；渐变背景/面板全域非黑）")
ok &= ratio > 0.9
print("VERDICT:", "PASS" if ok else "FAIL")
sys.exit(0 if ok else 1)
