#!/usr/bin/env python3
"""M73 桌面展示截图：三窗全开（Terminal/Files/System）→ screendump×2。
用法: python3 m73_desktop_showcase.py <kernel> <initrd> <seabios> <qemudata> <qemu> <out-log> <main.png> <windows.png>
"""
import os
import re
import socket as socketmod
import subprocess
import sys
import time

kernel, initrd, seabios, qemudata, qemu, outlog, main_png, win_png = sys.argv[1:9]
sock = "/tmp/m73-sc-qmp.sock"
shot_main = "/tmp/m73-sc-main.ppm"
shot_win = "/tmp/m73-sc-win.ppm"
for f in (sock, shot_main, shot_win):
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
    try:
        with open(outlog, "rb") as f:
            txt = f.read().decode("utf-8", "replace")
    except FileNotFoundError:
        return None
    ms = re.findall(r"LUMINA-FB-SYNC x=(-?\d+) y=(-?\d+) w=16", txt)
    if not ms:
        return None
    return (int(ms[-1][0]) + 2, int(ms[-1][1]) + 2)


W, H = 1920, 1080
DOCK_X = (W - (24 * 2 + 96 * 4)) // 2
DOCK_Y = H - 88
try:
    qmp = None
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

    def move_to(target):
        cur = cursor_now() or (W // 2, H // 2)
        dx, dy = target[0] - cur[0], target[1] - cur[1]
        n = max(1, (max(abs(dx), abs(dy)) + 19) // 20)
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
        time.sleep(0.3)

    def click():
        send('{"execute":"input-send-event","arguments":{"events":['
             '{"type":"btn","data":{"down":true,"button":"left"}}]}}')
        time.sleep(0.3)
        send('{"execute":"input-send-event","arguments":{"events":['
             '{"type":"btn","data":{"down":false,"button":"left"}}]}}')
        time.sleep(0.5)

    send('{"execute":"qmp_capabilities"}')
    if not serial_wait(outlog, "LUMINA-FASTBOOT-SERVICES-UP", 60):
        print("FAIL: SERVICES-UP 未显形")
        sys.exit(1)
    time.sleep(1.5)
    # 主桌面（零窗）。
    send('{"execute":"screendump","arguments":{"filename":"%s"}}' % shot_main)
    time.sleep(2.5)
    # 三窗全开：点击 Dock 槽 0/1/2。
    for si in range(3):
        icon = (DOCK_X + 24 + si * 96 + 24, DOCK_Y + 36)
        move_to(icon)
        click()
        time.sleep(0.9)
    # 光标移到右上角清场。
    move_to((W - 60, 120))
    time.sleep(0.8)
    send('{"execute":"screendump","arguments":{"filename":"%s"}}' % shot_win)
    time.sleep(2.5)
    qmp.close()
finally:
    proc.kill()
    proc.wait()

subprocess.run(["python3", "-c", """
from PIL import Image
for src, dst in [("%s", "%s"), ("%s", "%s")]:
    img = Image.open(src).convert("RGB")
    img.save(dst)
    print("saved", dst)
""" % (shot_main, main_png, shot_win, win_png)], check=True)
print("DONE")
