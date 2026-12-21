#!/usr/bin/env python3
"""M73 桌面窗口系统交互 e2e：Dock 点击开窗 → close 钮关闭 → 再开 → 拖拽 → 终验。

验证链（M73 窗口车道——PS/2 按钮/位移真件注入 → 桌面按钮车道）：
  1. 串口前置：INPUT-DESKTOP-LANE reactive=on + SERVICES-UP + 零 panic；
  2. 光标 → Dock 槽 0（terminal 图标心位）→ 点击 → Terminal 窗在场
     （活性点 FLUID_ACCENT 精确 + 内容域暗玻璃 + Dock 活性点亮）；
  3. 光标 → close 钮 → 点击 → 窗体域恢复底色（活性点熄 + Dock 点熄）；
  4. 再开 → 标题栏心位按下 → +120px 拖拽 → 释放 → 活性点随窗位移。

光标定位自校准：每阶段从串口 FB-SYNC 尾行实读光标位（canvas = 光标 -
热点 (2,2)），位移注入 = 目标位 - 实读位（精确整数分配——零过冲）。

用法: python3 m73_desktop_interact_verify.py <kernel> <initrd> <seabios> \
        <qemudata> <qemu> <out-log>
"""
import os
import re
import socket as socketmod
import subprocess
import sys
import time

kernel, initrd, seabios, qemudata, qemu, outlog = sys.argv[1:7]
sock = "/tmp/m73-ix-qmp.sock"
shots = [f"/tmp/m73-ix-{i}.ppm" for i in range(5)]
for f in [sock] + shots:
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
    "-vnc", "127.0.0.1:0",
    "-serial", "file:" + outlog,
    "-qmp", f"unix:{sock},server,nowait",
    "-device", "isa-debug-exit,iobase=0xf4,iosize=0x04",
    "-no-reboot", "-monitor", "none",
]
env = dict(os.environ)
env["LD_LIBRARY_PATH"] = os.path.dirname(qemu) + "/../lib/x86_64-linux-gnu"
proc = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env=env)


def read_ppm(path):
    data = open(path, "rb").read()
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
    return w, h, data[idx:]


def px_at(px, w, x, y):
    o = (y * w + x) * 3
    return (px[o] << 16) | (px[o + 1] << 8) | px[o + 2]


def near(c, want, tol=0x30):
    return all(abs(((c >> s) & 0xFF) - ((want >> s) & 0xFF)) <= tol for s in (0, 8, 16))


def serial_wait(path, needle, timeout_s=90):
    t0 = time.time()
    while time.time() - t0 < timeout_s:
        try:
            with open(path, "rb") as f:
                if needle in f.read().decode("utf-8", "replace"):
                    return True
        except FileNotFoundError:
            pass
        time.sleep(0.4)
    return False


def cursor_now():
    """串口尾行实读光标位（canvas + 热点 (2,2) = 光标位）。"""
    try:
        with open(outlog, "rb") as f:
            txt = f.read().decode("utf-8", "replace")
    except FileNotFoundError:
        return None
    ms = re.findall(r"LUMINA-FB-SYNC x=(-?\d+) y=(-?\d+) w=16", txt)
    if not ms:
        return None
    x, y = int(ms[-1][0]), int(ms[-1][1])
    return (x + 2, y + 2)


# 桌面几何镜像（kernel fluid_dock_geometry / DeskWinState 同谱——M75
# 对齐 M74 五槽 Dock：dock_w = 48 + 96×5；Terminal 窗出厂位 (200,96)）。
W, H = 1920, 1080
DOCK_W = 24 * 2 + 96 * 5
DOCK_X = (W - DOCK_W) // 2
DOCK_Y = H - 72 - 16
SLOT0 = DOCK_X + 24                 # terminal 图标左缘
ICON0 = (SLOT0 + 24, DOCK_Y + 36)   # 图标心位 (744,1028)
WIN_X, WIN_Y = 200, 96             # Terminal 窗出厂位（M74 四窗族）
WIN_W, WIN_H = 576, 400
DOT = (SLOT0 + 24, DOCK_Y + 62 + 3)  # Dock 活性点采样位（点阵行 1055..1059）

ok = True
qmp = None
win2 = (WIN_X + 120, WIN_Y)  # 拖拽后窗位预算（脚本内实读后刷新）
try:
    for _ in range(80):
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
        f.readline()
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

    def move_to(target, max_step=20):
        """精确位移注入：串口自校准 + 整数分配零过冲。"""
        cur = cursor_now() or (W // 2, H // 2)
        dx, dy = target[0] - cur[0], target[1] - cur[1]
        n = max(1, (max(abs(dx), abs(dy)) + max_step - 1) // max_step)
        qx, rx = divmod(dx, n)
        qy, ry = divmod(dy, n)
        for i in range(n):
            sx = qx + (1 if i < rx else 0)
            sy = qy + (1 if i < ry else 0)
            if sx == 0 and sy == 0:
                break
            send('{"execute":"input-send-event","arguments":{"events":['
                 '{"type":"rel","data":{"axis":"x","value":%d}},'
                 '{"type":"rel","data":{"axis":"y","value":%d}}]}}' % (sx, sy))
            time.sleep(0.06)
        time.sleep(0.35)
        return cursor_now()

    def btn(down):
        send('{"execute":"input-send-event","arguments":{"events":['
             '{"type":"btn","data":{"down":%s,"button":"left"}}]}}'
             % ("true" if down else "false"))
        time.sleep(0.3)

    def dump(i):
        send('{"execute":"screendump","arguments":{"filename":"%s"}}' % shots[i])
        time.sleep(2.2)

    def click(target):
        move_to(target)
        btn(True)
        btn(False)

    send('{"execute":"qmp_capabilities"}')
    if not serial_wait(outlog, "LUMINA-FASTBOOT-SERVICES-UP", 60):
        print("FAIL: LUMINA-FASTBOOT-SERVICES-UP 未显形")
        sys.exit(1)
    print("[serial] LUMINA-FASTBOOT-SERVICES-UP: OK")
    time.sleep(1.2)

    # ---- ① Dock 点击开窗 ----
    cur = cursor_now()
    print(f"[phase1] cursor@{cur} -> icon0{ICON0}")
    move_to(ICON0)
    btn(True)
    btn(False)
    time.sleep(0.8)
    dump(1)

    # ---- ② close 钮关闭（窗在出厂位——钮心 = 窗位 + (552, 18)）----
    close_btn = (WIN_X + WIN_W - 38 + 14, WIN_Y + 6 + 12)
    print(f"[phase2] cursor -> close-btn{close_btn}")
    move_to(close_btn)
    btn(True)
    btn(False)
    time.sleep(0.8)
    dump(2)

    # ---- ③ 再开 → 拖拽 +120px ----
    click(ICON0)
    time.sleep(0.8)
    title = (WIN_X + 288, WIN_Y + 18)
    cur = move_to(title)
    print(f"[phase3] press@{cur} (title bar)")
    btn(True)
    time.sleep(0.3)
    # +120px 分 6 步
    for _ in range(6):
        send('{"execute":"input-send-event","arguments":{"events":['
             '{"type":"rel","data":{"axis":"x","value":20}},'
             '{"type":"rel","data":{"axis":"y","value":0}}]}}')
        time.sleep(0.08)
    time.sleep(0.6)
    cur = cursor_now()
    btn(False)
    print(f"[phase3] release@{cur}")
    time.sleep(0.8)
    dump(3)
    # 拖拽后窗位 = 出厂位 + 实际拖拽量（串口实读差）。
    drag_dx = (cur[0] - title[0]) if cur else 120
    win2 = (WIN_X + drag_dx, WIN_Y)
    print(f"[phase3] window now at {win2} (drag_dx={drag_dx})")
    # ---- ④ 拖拽后 close 钮关闭（钮心 = 窗位 + (552, 18)）----
    close2 = (win2[0] + WIN_W - 38 + 14, win2[1] + 6 + 12)
    move_to(close2)
    btn(True)
    btn(False)
    time.sleep(0.8)
    dump(4)
finally:
    try:
        if qmp is not None:
            qmp.close()
    except Exception:
        pass
    proc.kill()
    proc.wait()

# ---- 串口判定 ----
log = open(outlog, "rb").read().decode("utf-8", "replace")
for needle in [
    "LUMINA-INPUT-DESKTOP-LANE poll_ms=10 reactive=on",
    "LUMINA-DESKTOP-BEAT",
]:
    hit = needle in log
    print(f"[serial] {needle}: {'OK' if hit else 'MISS'}")
    ok &= hit
bad = [n for n in ("KERNEL-PANIC", "LUMINA-FAULT", "rebind failed") if n in log]
if bad:
    print(f"[serial] 故障谱在场: {bad} → FAIL")
    ok = False
else:
    print("[serial] 零 panic/零故障谱: OK")

# ---- 像素判定 ----
w, h, px1 = read_ppm(shots[1])   # 开窗后
adot = (WIN_X + 16 + 4, WIN_Y + 14 + 4)
c = px_at(px1, w, adot[0], adot[1])
win_dot = near(c, 0x775CF0)
print(f"[win] open active-dot = {c:#08x}: {'OK' if win_dot else 'FAIL'}")
ok &= win_dot
content = px_at(px1, w, WIN_X + 300, WIN_Y + 200)
content_dark = ((content >> 16) & 0xFF) < 0x50 and (content & 0xFF) < 0x60
print(f"[win] content-dark = {content:#08x}: {'OK' if content_dark else 'FAIL'}")
ok &= content_dark
c = px_at(px1, w, DOT[0], DOT[1])
dock_on = near(c, 0x775CF0)
print(f"[dot] open dock-on = {c:#08x}: {'OK' if dock_on else 'FAIL'}")
ok &= dock_on

w2, h2, px2 = read_ppm(shots[2])  # 关闭后
c = px_at(px2, w2, adot[0], adot[1])
win_gone = not near(c, 0x775CF0, tol=0x50)
print(f"[win] closed-restore = {c:#08x}: {'OK' if win_gone else 'FAIL'}")
ok &= win_gone
c = px_at(px2, w2, DOT[0], DOT[1])
dock_off = not near(c, 0x775CF0, tol=0x50)
print(f"[dot] closed dock-off = {c:#08x}: {'OK' if dock_off else 'FAIL'}")
ok &= dock_off

w3, h3, px3 = read_ppm(shots[3])  # 拖拽后（再开窗）
c = px_at(px3, w3, adot[0], adot[1])
old_gone = not near(c, 0x775CF0, tol=0x50)
print(f"[drag] old-dot-restore = {c:#08x}: {'OK' if old_gone else 'FAIL'}")
ok &= old_gone
# 拖拽后新位活性点在场（win2 为串口实读推导的实际窗位）。
c = px_at(px3, w3, win2[0] + 20, win2[1] + 18)
drag_dot = near(c, 0x775CF0, tol=0x50)
print(f"[drag] new-dot@({win2[0] + 20},{win2[1] + 18}) = {c:#08x}: {'OK' if drag_dot else 'FAIL'}")
ok &= drag_dot

w4, h4, px4 = read_ppm(shots[4])  # 拖拽后关闭
c = px_at(px4, w4, win2[0] + 20, win2[1] + 18)
drag_restore = not near(c, 0x775CF0, tol=0x50)
print(f"[drag] final-restore = {c:#08x}: {'OK' if drag_restore else 'FAIL'}")
ok &= drag_restore
c = px_at(px4, w4, DOT[0], DOT[1])
final_dock_off = not near(c, 0x775CF0, tol=0x50)
print(f"[dot] final dock-off = {c:#08x}: {'OK' if final_dock_off else 'FAIL'}")
ok &= final_dock_off

print("VERDICT:", "PASS" if ok else "FAIL")
sys.exit(0 if ok else 1)
