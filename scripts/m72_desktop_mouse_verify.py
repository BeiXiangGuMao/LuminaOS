#!/usr/bin/env python3
"""M72 实机鼠标修复 e2e 验证：QEMU PS/2 鼠标真件位移 → 桌面光标联动。

判因定谳承载（M72）：aux 消费泵原唯一消费面 = waycomp 会话环
drain_input——无客户端桌面（ap:0）accept 永久阻塞 → AUX_RING 溢出 →
光标死。修复 = 桌面常驻环 10ms 输入子拍轮询（desktop_input_poll：
aux 泵 + cursor_sprite_service 会话无关车道）。

用法: python3 m72_desktop_mouse_verify.py <kernel.bin> <initrd串> \
        <seabios> <qemudata> <qemu-bin> <out-log>

验证链（真件电气域——QEMU 默认 PS/2 鼠标经 input-send-event 注入
rel 位移 → i8042 第二通道 → IRQ12 → AUX_RING → 桌面子拍泵 → 光标
sprite 平面 → 合成盖章 → screendump 像素）:
  1. 串口：LUMINA-INPUT-DESKTOP-LANE + LUMINA-AUX-BOOT-EXPLORER +
     LUMINA-FASTBOOT-SERVICES-UP + BEAT 持续 + 零 panic；
  2. 注入前 screendump：光标在屏中心（种子白填充像素）；
  3. QMP rel 注入（x+300 / y-60，分 15 拍）→ 等拍 → screendump：
     a. 中心种子像素已恢复玻璃底（光标离开）；
     b. 目标位 (w/2+302, h/2-54) 白色箭头填充像素在场。
"""
import os
import re
import socket as socketmod
import subprocess
import sys
import time

kernel, initrd, seabios, qemudata, qemu, outlog = sys.argv[1:7]
sock = "/tmp/m72-mouse-qmp.sock"
shot0 = "/tmp/m72-mouse-pre.ppm"
shot1 = "/tmp/m72-mouse-post.ppm"
for f in (sock, shot0, shot1):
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
    # 等延后服务谱收口（aux_boot_settle 在步 5——fastboot 域约 6 拍后）。
    if not serial_wait(outlog, "LUMINA-FASTBOOT-SERVICES-UP", 60):
        print("FAIL: LUMINA-FASTBOOT-SERVICES-UP 未显形（服务谱未收口）")
        sys.exit(1)
    print("[serial] LUMINA-FASTBOOT-SERVICES-UP: OK")
    time.sleep(1.2)  # aux 使能后稳定窗
    # 注入前快照：光标在屏中心。
    send('{"execute":"screendump","arguments":{"filename":"%s"}}' % shot0)
    time.sleep(2.5)
    # QMP rel 注入：+300 x / -60 y（15 拍 × [+20, y-4]）。
    for _ in range(15):
        send('{"execute":"input-send-event","arguments":{"events":['
             '{"type":"rel","data":{"axis":"x","value":20}},'
             '{"type":"rel","data":{"axis":"y","value":-4}}]}}')
        time.sleep(0.12)
    time.sleep(1.5)  # 子拍泵 + 拍频时钟窗
    send('{"execute":"screendump","arguments":{"filename":"%s"}}' % shot1)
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
    "LUMINA-AUX-BOOT-EXPLORER",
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

# ---- 像素判定 ----
m = re.search(r"LUMINA-FB-VMSVGA.*?fw=(\d+)x(\d+).*?tgt=(\d+)x(\d+).*?src=(\S+)", log)
if m:
    tw, th = int(m.group(3)), int(m.group(4))
    print(f"[serial] adaptive: tgt={tw}x{th} src={m.group(5)}: OK")
else:
    print("[serial] adaptive evidence line: MISS")
    ok = False
w, h, px0 = read_ppm(shot0)
w1, h1, px1 = read_ppm(shot1)
print(f"[shot] pre={w}x{h} post={w1}x{h1}")
ok &= (w, h) == (w1, h1)
if m:
    ok &= (w, h) == (tw, th)
# 中心种子白填充像素（注入前）：(w/2+2, h/2+6)——mirror::cursor FILL
# 掩码 (lx4, ly8) 逐位核算位。
c0 = px_at(px0, w, w // 2 + 2, h // 2 + 6)
pre_white = near(c0, 0xFFFFFF)
print(f"[shot] pre cursor@center = {c0:#08x}: {'OK' if pre_white else 'FAIL'}")
ok &= pre_white
# 注入后：中心恢复玻璃底（非白）+ 目标位 (w/2+302, h/2-54) 白填充在场。
c1 = px_at(px1, w, w // 2 + 2, h // 2 + 6)
post_clear = not near(c1, 0xFFFFFF, tol=0x10)
print(f"[shot] post center-cleared = {c1:#08x}: {'OK' if post_clear else 'FAIL'}")
ok &= post_clear
c2 = px_at(px1, w, w // 2 + 302, h // 2 - 54)
post_white = near(c2, 0xFFFFFF)
print(f"[shot] post cursor@target ({w//2+302},{h//2-54}) = {c2:#08x}: {'OK' if post_white else 'FAIL'}")
ok &= post_white
print("VERDICT:", "PASS" if ok else "FAIL")
sys.exit(0 if ok else 1)
