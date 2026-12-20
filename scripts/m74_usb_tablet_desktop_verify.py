#!/usr/bin/env python3
"""M74-USBPTR 桌面 e2e 验证：QEMU usb-tablet 真件绝对指针 → 桌面光标联动
+ 流曜纵深四件套（tooltip 语义联动 / 弹簧悬停 / 活性点 / 窗口三态语义）。

用法: python3 m74_usb_tablet_desktop_verify.py <kernel.bin> <initrd串> \
        <seabios> <qemudata> <qemu-bin> <out-log>

验证链（M74 双车道承载面——USB 指针车道 × 流曜纵深批次）:
  1. 串口：LUMINA-INPUT-DESKTOP-LANE + xhci-tablet attach ok +
     LUMINA-FASTBOOT-SERVICES-UP + BEAT 持续 + 零 panic；
  2. 注入前 screendump：光标在屏中心（种子白填充像素）；
  3. QMP abs 注入（x=15982/y=31209 → 屏域 (936,1028) = Dock slot2
     "System" 图标中心，6 拍）→ screendump：
     a. 中心种子像素已恢复底色（光标离开）；
     b. 目标位 (938,1034) 白色箭头填充像素在场（绝对域光标寄存）；
     c. tooltip 墨迹：slot2 上方 18px 带出现文本像素（System——与
        注入前同域 diff ≥ 8 px）；
  4. QMP 左键按下/释放（slot2 点击 = dock_click_action 未开→开）→
     screendump：
     d. System 窗开启（标题文本墨迹 @ (458,234) 带内 diff ≥ 6 px）；
     e. Dock 活性点亮（slot2 点域 8×8 @ (932,1054) FLUID_ACCENT
        0x775CF0 谱）；
  5. 再注入移离（x=2000/y=200）→ screendump：
     f. tooltip 清除（恢复域 diff ≤ 2 px——语义联动退场域）。
"""
import os
import re
import socket as socketmod
import subprocess
import sys
import time

kernel, initrd, seabios, qemudata, qemu, outlog = sys.argv[1:7]
sock = "/tmp/m74-tab-qmp.sock"
shot0 = "/tmp/m74-tab-pre.ppm"
shot1 = "/tmp/m74-tab-hover.ppm"
shot2 = "/tmp/m74-tab-click.ppm"
shot3 = "/tmp/m74-tab-leave.ppm"
for f in (sock, shot0, shot1, shot2, shot3):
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
    # M74-USBPTR：xHCI 主控 + usb-tablet 真件（绝对指针 report 协议 6 B）。
    "-device", "nec-usb-xhci,id=xhci0",
    "-device", "usb-tablet,id=tablet0,port=1",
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

    send('{"execute":"qmp_capabilities"}')
    if not serial_wait(outlog, "LUMINA-FASTBOOT-SERVICES-UP", 60):
        print("FAIL: LUMINA-FASTBOOT-SERVICES-UP 未显形（服务谱未收口）")
        sys.exit(1)
    print("[serial] LUMINA-FASTBOOT-SERVICES-UP: OK")
    if not (
        serial_wait(outlog, "xhci-tablet: attach ok", 30)
        or serial_wait(outlog, "xhci-primary: tablet route bound", 30)
    ):
        print("FAIL: tablet 枚举缺席（attach ok / primary route bound 均未显形）")
        sys.exit(1)
    print("[serial] xhci-tablet attach (直连臂/主路由双谱): OK")
    time.sleep(1.5)  # 悬置 TRB 武装稳定窗
    # 注入前快照：光标在屏中心。
    send('{"execute":"screendump","arguments":{"filename":"%s"}}' % shot0)
    time.sleep(2.5)
    # QMP abs 注入 → Dock slot2 "System" 图标中心 (936,1028)。
    for _ in range(6):
        send('{"execute":"input-send-event","arguments":{"events":['
             '{"type":"abs","data":{"axis":"x","value":15982}},'
             '{"type":"abs","data":{"axis":"y","value":31209}}]}}')
        time.sleep(0.15)
    time.sleep(1.8)  # 子拍泵 + 弹簧步进 + tooltip 绘制窗
    send('{"execute":"screendump","arguments":{"filename":"%s"}}' % shot1)
    time.sleep(2.5)
    # QMP 左键按下/释放（slot2 点击 = 三态语义「未开→开」）。
    send('{"execute":"input-send-event","arguments":{"events":['
         '{"type":"btn","data":{"down":true,"button":"left"}}]}}')
    time.sleep(0.25)
    send('{"execute":"input-send-event","arguments":{"events":['
         '{"type":"btn","data":{"down":false,"button":"left"}}]}}')
    time.sleep(1.8)  # 窗绘制 + 活性点重绘窗
    send('{"execute":"screendump","arguments":{"filename":"%s"}}' % shot2)
    time.sleep(2.5)
    # QMP abs 注入 → 移离 Dock（tooltip 清除域）。
    for _ in range(4):
        send('{"execute":"input-send-event","arguments":{"events":['
             '{"type":"abs","data":{"axis":"x","value":2000}},'
             '{"type":"abs","data":{"axis":"y","value":200}}]}}')
        time.sleep(0.15)
    time.sleep(1.5)
    send('{"execute":"screendump","arguments":{"filename":"%s"}}' % shot3)
    time.sleep(2.5)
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
    "LUMINA-BOOTPERF",
    "LUMINA-DESKTOP-BEAT",
]:
    hit = needle in log
    print(f"[serial] {needle}: {'OK' if hit else 'MISS'}")
    ok &= hit
beats = re.findall(r"LUMINA-DESKTOP-BEAT n=(\d+)", log)
beat_last = int(beats[-1]) if beats else 0
print(f"[serial] BEAT lines={len(beats)} last_n={beat_last}: {'OK' if beat_last >= 6 else 'FAIL'}")
ok &= beat_last >= 6
bad = [n for n in ("KERNEL-PANIC", "LUMINA-FAULT", "rebind failed") if n in log]
if bad:
    print(f"[serial] 故障谱在场: {bad} → FAIL")
    ok = False
else:
    print("[serial] 零 panic/零故障谱: OK")

# ---- 像素判定（1920x1080 谱：dock_x=696/dock_y=992/slots[2]=912）----
w, h, px0 = read_ppm(shot0)
w1, h1, px1 = read_ppm(shot1)
w2, h2, px2 = read_ppm(shot2)
w3, h3, px3 = read_ppm(shot3)
print(f"[shot] pre={w}x{h} hover={w1}x{h1} click={w2}x{h2} leave={w3}x{h3}")
ok &= len({(w, h), (w1, h1), (w2, h2), (w3, h3)}) == 1
if (w, h) == (1920, 1080):
    # (a) 注入前：光标中心白填充。
    c0 = px_at(px0, w, w // 2 + 2, h // 2 + 6)
    pre_white = near(c0, 0xFFFFFF)
    print(f"[shot] pre cursor@center = {c0:#08x}: {'OK' if pre_white else 'FAIL'}")
    ok &= pre_white
    # (b) 注入后：中心恢复底色（光标离开）。
    c1 = px_at(px1, w, w // 2 + 2, h // 2 + 6)
    post_clear = not near(c1, 0xFFFFFF, tol=0x10)
    print(f"[shot] hover center-cleared = {c1:#08x}: {'OK' if post_clear else 'FAIL'}")
    ok &= post_clear
    # (c) 目标位白色箭头在场（绝对域光标寄存：abs (15982,31209) →
    #     usb_abs_to_screen → (936,1028)；白填充像素 = 画布内 (4,8)）。
    c2 = px_at(px1, w, 938, 1034)
    post_white = near(c2, 0xFFFFFF)
    print(f"[shot] hover cursor@slot2 (938,1034) = {c2:#08x}: {'OK' if post_white else 'FAIL'}")
    ok &= post_white
    # (d) tooltip 墨迹（slot2 上方 18px 带：x 912..960 / y 974..986——
    #     "System" 文本 vs 注入前纯底域 diff）。
    tip_ink = diff_count(px0, px1, w, 912, 974, 960, 986)
    tip_ok = tip_ink >= 8
    print(f"[shot] tooltip ink px={tip_ink}: {'OK' if tip_ok else 'FAIL'}")
    ok &= tip_ok
    # (e) System 窗开启（标题文本带 (458,234)..(458+48,246) diff）。
    win_ink = diff_count(px1, px2, w, 458, 234, 506, 246)
    win_ok = win_ink >= 6
    print(f"[shot] System window title ink px={win_ink}: {'OK' if win_ok else 'FAIL'}")
    ok &= win_ok
    # (f) Dock 活性点亮（slot2 点域中心 (936,1057) ≈ FLUID_ACCENT
    #     0x775CF0——顶置窗 8×8 大档）。
    dot = px_at(px2, w, 936, 1057)
    dot_ok = near(dot, 0x775CF0, tol=0x38)
    print(f"[shot] dock active-dot = {dot:#08x} want≈0x775cf0: {'OK' if dot_ok else 'FAIL'}")
    ok &= dot_ok
    # (g) 移离后 tooltip 清除（恢复域 diff ≤ 2——语义联动退场）。
    tip_gone = diff_count(px0, px3, w, 912, 974, 960, 986)
    tip_clear = tip_gone <= 2
    print(f"[shot] tooltip cleared px={tip_gone}: {'OK' if tip_clear else 'FAIL'}")
    ok &= tip_clear
else:
    print(f"[shot] 非预期几何 {w}x{h}（谱域 1920x1080）: FAIL")
    ok = False
print("VERDICT:", "PASS" if ok else "FAIL")
sys.exit(0 if ok else 1)
