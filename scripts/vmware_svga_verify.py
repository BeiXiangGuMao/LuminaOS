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
for needle in ["src=vmware-svga2", "LUMINA-BOOTPERF", "LUMINA-DESKTOP-BEAT", "LUMINA-INPUT-DESKTOP-LANE"]:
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
# ---- M72 流曜 face 采样镜像（main.rs fluid_* 同谱对账）----
#   色板：四停渐变 + 白纱玻璃（表 2-3 暗色表面谱）+ 曜紫/青强调。
BG_TOP, BG_VIOLET, BG_INDIGO, BG_BOT = 0x070918, 0x191238, 0x14264F, 0x0B1830
GLASS = 0xF2F5FF
ACCENT, CYAN = 0x775CF0, 0x2FE6C8
def blend(cur, rgb, a):
    a = max(0, min(255, a))
    def ch(c, n):
        return max(0, min(255, (c * (255 - a) + n * a + 127) // 255))
    return (ch((cur >> 16) & 0xFF, (rgb >> 16) & 0xFF) << 16) | \
           (ch((cur >> 8) & 0xFF, (rgb >> 8) & 0xFF) << 8) | ch(cur & 0xFF, rgb & 0xFF)
def bg_row(y, h):
    """M72 四停渐变行色镜像（main.rs fluid_bg_row 同谱：
    t = y*256//(h-1)；三段 0..85/85..171/171..256 线性插值）。"""
    if h <= 1:
        return BG_TOP
    yy = max(0, min(y, h - 1))
    t = yy * 256 // (h - 1)
    if t <= 85:
        top, bot, t2, span = BG_TOP, BG_VIOLET, t, 85
    elif t <= 171:
        top, bot, t2, span = BG_VIOLET, BG_INDIGO, t - 85, 86
    else:
        top, bot, t2, span = BG_INDIGO, BG_BOT, t - 171, 85
    def ch(a, b):
        return max(0, min(255, a + (b - a) * t2 // span))
    return (ch((top >> 16) & 0xFF, (bot >> 16) & 0xFF) << 16) | \
           (ch((top >> 8) & 0xFF, (bot >> 8) & 0xFF) << 8) | ch(top & 0xFF, bot & 0xFF)
def panel_base(y, h):
    return blend(bg_row(y, h), GLASS, 34)
def dock_base(y, h):
    return blend(bg_row(y, h), GLASS, 38)
def card_base(y, h):
    return blend(bg_row(y, h), GLASS, 48)
def near(c, want, tol=0x12):
    return all(abs(((c >> s) & 0xFF) - ((want >> s) & 0xFF)) <= tol for s in (0, 8, 16))
# 采样点几何（与 main.rs fluid_dock_geometry / paint_card 同谱推导）。
# M74-STREAM：Dock 五槽扩容（terminal/folder/record/network/close）。
dock_w = 24 * 2 + 96 * 5
dock_x, dock_y = (w - dock_w) // 2, h - 72 - 16
card_w = min(640, w - 32)
card_x = (w - card_w) // 2
card_ch = min(340, max(220, h - 48 - 72 - 16 - 64))
card_cy = max(h // 2 - card_ch // 2 - 40, 48 + 24)
# 强调线（Panel 下缘 y=46/47——x 中点 = 曜紫→青中点）。
def accent_x(x, width):
    t = x * 256 // (width - 1)
    return blend(ACCENT, CYAN, t * 255 // 256)
checks = [
    (f"panel({w//4},24)", get(w // 4, 24), panel_base(24, h)),
    (f"accent({w//2},46)", get(w // 2, 46), accent_x(w // 2, w)),
    (f"bg({w*15//16},{h//10})", get(w * 15 // 16, h // 10), bg_row(h // 10, h)),
    (f"bg({w//16},{h*2//5})", get(w // 16, h * 2 // 5), bg_row(h * 2 // 5, h)),
    (f"bg({w*7//8},{h*61//100})", get(w * 7 // 8, h * 61 // 100), bg_row(h * 61 // 100, h)),
    (f"dock({dock_x+8},{dock_y+36})", get(dock_x + 8, dock_y + 36), dock_base(dock_y + 36, h)),
    (f"card({card_x+10},{card_cy+206})", get(card_x + 10, card_cy + 206), card_base(card_cy + 206, h)),
]
for name, c, want in checks:
    good = near(c, want)
    print(f"[shot] {name} = {c:#08x} want≈{want:#08x}: {'OK' if good else 'FAIL'}")
    ok &= good
# M72 光标在屏中心（face bringup 种子——sprite 白色箭头可见性）。
# sprite 画布左上 = (w/2-2, h/2-2)〔热点 2,2〕；纯白填充像素 = 画布内
# (lx4, ly8)（FILL 掩码 0x1F00 逐位核算）→ 屏上 (w/2+2, h/2+6)。
cur_white = near(get(w // 2 + 2, h // 2 + 6), 0xFFFFFF, tol=0x30)
print(f"[shot] cursor@center white-fill ({w//2+2},{h//2+6}) = {get(w//2+2, h//2+6):#08x}: {'OK' if cur_white else 'FAIL'}")
ok &= cur_white
# Dock 图标在环（glyph 48 档——图标窗内前景像素非玻璃底色；图标窗
# = (slot, dock_y+12) 48×48——窗内扫描任意墨迹）。
icon_seen = False
# M74：slot0 terminal + slot4 network（新图标墨迹双锚——五槽两端）。
for si in (0, 4):
    slot_x = dock_x + 24 + si * 96
    for yy in range(dock_y + 12, dock_y + 60):
        for xx in range(slot_x + 4, slot_x + 44):
            c = get(xx, yy)
            if not near(c, dock_base(yy, h), tol=0x10):
                icon_seen = True
                break
        if icon_seen:
            break
    if icon_seen:
        break
print(f"[shot] dock glyph icon ink: {'OK' if icon_seen else 'FAIL'}")
ok &= icon_seen
# M73 投影景深：卡底投影带（card_cy+ch+3 居中列 = bg 上叠 α110 暗影）。
SHADOW = 0x00030510
sh_want = blend(bg_row(card_cy + card_ch + 3, h), SHADOW, 110)
sh_got = get(card_x + card_w // 2, card_cy + card_ch + 3)
sh_ok = near(sh_got, sh_want, tol=0x18)
print(f"[shot] card shadow base = {sh_got:#08x} want≈{sh_want:#08x}: {'OK' if sh_ok else 'FAIL'}")
ok &= sh_ok
# M73 Dock 活性点暗态基线（boot 期零开窗——点位 = Dock 玻璃底）。
dot_got = get(dock_x + 24 + 24, dock_y + 65)
dot_ok = near(dot_got, dock_base(dock_y + 65, h), tol=0x12)
print(f"[shot] dock active-dot idle = {dot_got:#08x} want≈{dock_base(dock_y + 65, h):#08x}: {'OK' if dot_ok else 'FAIL'}")
ok &= dot_ok

# 非黑占比
nb = sum(1 for i in range(0, min(len(px), w * h * 3), 3) if px[i] | px[i + 1] | px[i + 2])
tot = min(len(px), w * h * 3) // 3
ratio = nb / tot
print(f"[shot] non-black = {nb}/{tot} = {ratio:.1%}（黑屏病灶翻账证据；流曜壁纸/面板全域非黑）")
ok &= ratio > 0.9
print("VERDICT:", "PASS" if ok else "FAIL")
sys.exit(0 if ok else 1)
