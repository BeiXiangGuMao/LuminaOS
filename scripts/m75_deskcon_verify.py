#!/usr/bin/env python3
"""M75-DESKCON/STREAM 桌面 e2e 验证：桌面交互控制台（PS/2 键盘 → 行编辑
器 → 命令派发 → 控制台会话墨迹）+ 焦点铬语/收钮悬停态（M75 三车道承
载面）。

用法: python3 m75_deskcon_verify.py <kernel.bin> <initrd串> \
        <seabios> <qemudata> <qemu-bin> <out-log>

验证链（M75 三车道——功能〔控制台〕× 性能〔静息门控〕× 美化〔焦点
铬/收钮悬停〕）:
  1. 串口：LUMINA-FASTBOOT-SERVICES-UP + LUMINA-DESKCON-READY +
     BEAT 持续 + 零 panic；
  2. PS/2 rel 注入 → Dock slot0（terminal 图标心位）→ 点击 →
     Terminal 窗开启 + 顶置聚焦：
     a. 活性点 0x775CF0 谱在场（Dock 槽 + 窗标题栏双锚）；
     b. 控制台欢迎横幅墨迹（内容区首行带 ≥ 30 px）；
     c. 提示符墨迹（输入行动态取色 ≥ 10 px）；
     d. 焦点铬语：顶置标题亮谱墨迹 ≥ 20 px；
  3. QMP send-key 注入 h,e,l,p + ret → 控制台命令派发：
     e. 串口 LUMINA-DESKCON help n=1 证据行；
     f. 回显 + help 输出双行墨迹（内容区带 diff ≥ 20 px）；
  4. QMP send-key 注入 v,e,r + ret → 命令谱复证：
     g. 串口 LUMINA-DESKCON ver n=2 证据行 + 输出行墨迹在场；
  5. rel 注入 → Terminal close 钮 → 悬停态：
     h. 收钮域暖红谱盖印（diff ≥ 8 px）+ 窗保持开（活性点在位）；
  6. rel 注入移离 → 悬停退场：
     i. 收钮域恢复（diff ≥ 8 px）+ 活性点仍在位。
"""
import os
import socket as socketmod
import subprocess
import sys
import time

kernel, initrd, seabios, qemudata, qemu, outlog = sys.argv[1:7]
sock = "/tmp/m75-con-qmp.sock"
shot1 = "/tmp/m75-con-open.ppm"
shot2 = "/tmp/m75-con-help.ppm"
shot3 = "/tmp/m75-con-ver.ppm"
shot4 = "/tmp/m75-con-hover.ppm"
shot5 = "/tmp/m75-con-leave.ppm"
for f in (sock, shot1, shot2, shot3, shot4, shot5):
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


def ink_count(px, w, x0, y0, x1, y1, bright=0x60):
    """亮墨像素计数（暗玻璃底上的文本墨迹——亮度三分量阈值）。"""
    n = 0
    for yy in range(y0, y1):
        for xx in range(x0, x1):
            c = px_at(px, w, xx, yy)
            if ((c >> 16) & 0xFF) >= bright or ((c >> 8) & 0xFF) >= bright:
                n += 1
    return n


def diff_count(px_a, px_b, w, x0, y0, x1, y1):
    """两快照同域相异像素计数（确定性底 diff 判据——零色算）。"""
    n = 0
    for yy in range(y0, y1):
        for xx in range(x0, x1):
            if px_at(px_a, w, xx, yy) != px_at(px_b, w, xx, yy):
                n += 1
    return n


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


# 桌面几何镜像（kernel fluid_dock_geometry / DeskWinState 同谱——M74
# 五槽 Dock：dock_w = 48 + 96×5 = 528，slot0 图标心位 (744,1028)）。
W, H = 1920, 1080
DOCK_W = 24 * 2 + 96 * 5
DOCK_X = (W - DOCK_W) // 2
DOCK_Y = H - 72 - 16
ICON0 = (DOCK_X + 24 + 24, DOCK_Y + 36)  # slot0 terminal 图标心位 (744,1028)
WIN_X, WIN_Y = 200, 96                   # Terminal 窗出厂位（M74 四窗族）
DOT_DOCK = (DOCK_X + 24 + 24, DOCK_Y + 62 + 3)
DOT_WIN = (WIN_X + 16 + 4, WIN_Y + 14 + 4)
# 内容区几何（cx=216/cy=144——行 18px 网格。M76 升谱：help 输出两行
# 后全环行位下移——命令带扩至 5 行窗（行 2..6——ver/cat 等后续命令
# 输出行恒在带内）。
CON_CX, CON_CY = WIN_X + 16, WIN_Y + 48
BAND_BANNER = (CON_CX + 12 - 4, CON_CY + 12 - 4, CON_CX + 320, CON_CY + 12 + 12)
BAND_PROMPT = (CON_CX + 8, CON_CY + 44, CON_CX + 100, CON_CY + 64)
BAND_CMD = (CON_CX + 8, CON_CY + 44, CON_CX + 420, CON_CY + 130)
TITLE_BAND = (WIN_X + 30, WIN_Y + 8, WIN_X + 220, WIN_Y + 22)
CLOSE_RECT = (WIN_X + 576 - 38, WIN_Y + 6, WIN_X + 576 - 10, WIN_Y + 30)

ok = True
qmp = None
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

    def dump(path):
        send('{"execute":"screendump","arguments":{"filename":"%s"}}' % path)
        time.sleep(2.5)

    def rel(dx, dy):
        send('{"execute":"input-send-event","arguments":{"events":['
             '{"type":"rel","data":{"axis":"x","value":%d}},'
             '{"type":"rel","data":{"axis":"y","value":%d}}]}}' % (dx, dy))

    def btn(down):
        send('{"execute":"input-send-event","arguments":{"events":['
             '{"type":"btn","data":{"down":%s,"button":"left"}}]}}'
             % ("true" if down else "false"))

    def keys(ks):
        arr = ",".join('{"type":"qcode","data":"%s"}' % k for k in ks)
        send('{"execute":"send-key","arguments":{"keys":[%s]}}' % arr)

    send('{"execute":"qmp_capabilities"}')
    if not serial_wait(outlog, "LUMINA-FASTBOOT-SERVICES-UP", 60):
        print("FAIL: LUMINA-FASTBOOT-SERVICES-UP 未显形（服务谱未收口）")
        sys.exit(1)
    print("[serial] LUMINA-FASTBOOT-SERVICES-UP: OK")
    if not serial_wait(outlog, "LUMINA-DESKCON-READY", 30):
        print("FAIL: LUMINA-DESKCON-READY 未显形（控制台车道缺席）")
        sys.exit(1)
    print("[serial] LUMINA-DESKCON-READY: OK")
    time.sleep(1.2)

    # ---- ① 光标 → Dock slot0 → 点击开 Terminal（顶置聚焦） ----
    # 中心种子 (960,540) → 图标心位 (744,1028)：dx=-216/dy=+488 分步。
    for _ in range(8):
        rel(-27, 61)
        time.sleep(0.08)
    time.sleep(1.0)
    btn(True)
    time.sleep(0.18)  # 按住窗：跨子拍拍沿（10ms 子拍沿检测必达）
    btn(False)
    time.sleep(1.5)
    dump(shot1)

    # ---- ② send-key 注入 help 命令 ----
    keys(["h", "e", "l", "p"])
    time.sleep(0.8)
    keys(["ret"])
    time.sleep(1.8)
    dump(shot2)

    # ---- ③ send-key 注入 ver 命令 ----
    keys(["v", "e", "r"])
    time.sleep(0.8)
    keys(["ret"])
    time.sleep(1.8)
    dump(shot3)

    # ---- ④ 光标 → Terminal close 钮（悬停态） ----
    # 光标现位 (744,1028) → 钮心 (752,114)：dx=+8/dy=-914 分步。
    for _ in range(14):
        rel(1, -65)
        time.sleep(0.06)
    time.sleep(1.2)
    dump(shot4)

    # ---- ⑤ 移离（悬停退场） ----
    for _ in range(4):
        rel(20, 40)
        time.sleep(0.08)
    time.sleep(1.2)
    dump(shot5)
finally:
    try:
        if qmp is not None:
            qmp.close()
    except Exception:
        pass
    proc.kill()
    proc.wait()

# ---- 串口证据判定 ----
log = open(outlog, "rb").read().decode("utf-8", "replace")
for needle in [
    "LUMINA-INPUT-DESKTOP-LANE",
    "LUMINA-DESKCON-READY",
    "LUMINA-DESKCON help n=1",
    "LUMINA-DESKCON ver n=2",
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
w1, h1, px1 = read_ppm(shot1)  # Terminal 开窗 + 顶置聚焦
c = px_at(px1, w1, DOT_WIN[0], DOT_WIN[1])
win_dot = near(c, 0x775CF0)
print(f"[win] open active-dot = {c:#08x}: {'OK' if win_dot else 'FAIL'}")
ok &= win_dot
c = px_at(px1, w1, DOT_DOCK[0], DOT_DOCK[1])
dock_on = near(c, 0x775CF0)
print(f"[dot] open dock-on = {c:#08x}: {'OK' if dock_on else 'FAIL'}")
ok &= dock_on
banner_ink = ink_count(px1, w1, *BAND_BANNER)
banner_ok = banner_ink >= 30
print(f"[con] banner ink px={banner_ink}: {'OK' if banner_ok else 'FAIL'}")
ok &= banner_ok
prompt_ink = ink_count(px1, w1, *BAND_PROMPT)
prompt_ok = prompt_ink >= 10
print(f"[con] prompt ink px={prompt_ink}: {'OK' if prompt_ok else 'FAIL'}")
ok &= prompt_ok
title_ink = ink_count(px1, w1, *TITLE_BAND)
title_ok = title_ink >= 20
print(f"[win] focus title ink px={title_ink}: {'OK' if title_ok else 'FAIL'}")
ok &= title_ok

w2, h2, px2 = read_ppm(shot2)  # help 命令后
cmd_ink = diff_count(px1, px2, w1, *BAND_CMD)
cmd_ok = cmd_ink >= 20
print(f"[con] help cmd ink diff px={cmd_ink}: {'OK' if cmd_ok else 'FAIL'}")
ok &= cmd_ok

w3, h3, px3 = read_ppm(shot3)  # ver 命令后
ver_ink = diff_count(px2, px3, w2, *BAND_CMD)
ver_ok = ver_ink >= 10
print(f"[con] ver cmd ink diff px={ver_ink}: {'OK' if ver_ok else 'FAIL'}")
ok &= ver_ok

w4, h4, px4 = read_ppm(shot4)  # close 钮悬停
hover_ink = diff_count(px3, px4, w3, *CLOSE_RECT)
hover_ok = hover_ink >= 8
print(f"[win] close-hover tint px={hover_ink}: {'OK' if hover_ok else 'FAIL'}")
ok &= hover_ok
c = px_at(px4, w4, DOT_WIN[0], DOT_WIN[1])
still_open = near(c, 0x775CF0)
print(f"[win] hover keeps-open dot = {c:#08x}: {'OK' if still_open else 'FAIL'}")
ok &= still_open

w5, h5, px5 = read_ppm(shot5)  # 移离后
leave_ink = diff_count(px4, px5, w4, *CLOSE_RECT)
leave_ok = leave_ink >= 8
print(f"[win] close-hover leave px={leave_ink}: {'OK' if leave_ok else 'FAIL'}")
ok &= leave_ok
c = px_at(px5, w5, DOT_WIN[0], DOT_WIN[1])
final_open = near(c, 0x775CF0)
print(f"[win] leave keeps-open dot = {c:#08x}: {'OK' if final_open else 'FAIL'}")
ok &= final_open

print("VERDICT:", "PASS" if ok else "FAIL")
