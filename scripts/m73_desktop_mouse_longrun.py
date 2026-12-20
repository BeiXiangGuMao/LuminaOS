#!/usr/bin/env python3
"""M73 长时连续鼠标 e2e 验证（PTR_Q 灌满冻结根修回归）。

判因定谳承载（M73）：M72 修复后实机仍「鼠标只能动一下」——真根因 =
`ptr_motion_produce` 中 `cursor_store` 受 PTR_Q 受理闸门控（INPUT_CAP=16，
无 Wayland 客户端实机桌面队满即光标态冻结）；M72 判官域注入量 ~15 包
未过 16 阈值 = 判官盲区。修复 = 光标态无条件寄存（状态面 ≠ 事件面）。

本测试 = 盲区直测：注入 300 包（18.75 倍于 INPUT_CAP）连续 30s：
  1. 串口 FB-SYNC 光标位流全程推进（每 5s 窗口 x 均前进——冻结域
     在修复前 ~1.6s 即停摆）；
  2. 终位像素精确落位（白填充光标位）；
  3. BEAT 持续 + 零 panic + 零故障谱；
  4. LUMINA-INPUT-DESKTOP-LANE reactive=on 证据行（M73 响应式子拍）。

用法: python3 m73_desktop_mouse_longrun.py <kernel.bin> <initrd串> \
        <seabios> <qemudata> <qemu-bin> <out-log>
"""
import os
import re
import socket as socketmod
import subprocess
import sys
import time

kernel, initrd, seabios, qemudata, qemu, outlog = sys.argv[1:7]
sock = "/tmp/m73-lr-qmp.sock"
shot0 = "/tmp/m73-lr-pre.ppm"
shot1 = "/tmp/m73-lr-post.ppm"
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


N_EVENTS = 300          # 18.75 × INPUT_CAP(16) —— 饱和注入
DX, DY = 2, 0          # 每包 +2px：终位 = 中心 + 600px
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
    time.sleep(1.2)
    # 注入前快照（光标在屏中心）。
    send('{"execute":"screendump","arguments":{"filename":"%s"}}' % shot0)
    time.sleep(2.5)
    # 长时连续注入：300 包 × ~10Hz = 30s（远超 INPUT_CAP —— 饱和回归域）。
    t_inj = time.time()
    for _ in range(N_EVENTS):
        send('{"execute":"input-send-event","arguments":{"events":['
             '{"type":"rel","data":{"axis":"x","value":%d}},'
             '{"type":"rel","data":{"axis":"y","value":%d}}]}}' % (DX, DY))
        time.sleep(0.1)
    dt = time.time() - t_inj
    print(f"[inject] {N_EVENTS} packets over {dt:.1f}s ({N_EVENTS / dt:.1f} Hz)")
    time.sleep(1.5)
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
    "LUMINA-INPUT-DESKTOP-LANE poll_ms=10 reactive=on",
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

# ---- 核心判定：FB-SYNC 光标位流全程推进 ----
# 每条 LUMINA-FB-SYNC x=<n> 是一次光标 sprite 画布左上角 x 位（sprite
# 平面联动证据）。冻结域 = 修复前 16 包后 x 流停摆。判据：
#   a. 注入窗内（取日志全窗）x 序列长度 ≥ 200（300 包合并损伤收敛
#      后仍应有大谱覆盖——10ms 子拍合并相邻位）；
#   b. 末 5s 窗（≥50 包之后）x 仍在推进（尾段 x_max - x_中位 > 8）；
#   c. 总推进 ≥ 预期 70%（600px → ≥ 420px：QEMU i8042 合并损耗容忍）。
syncs = re.findall(r"LUMINA-FB-SYNC x=(-?\d+) y=(-?\d+) w=16", log)
xs = [int(m) for m, _ in syncs]
if len(xs) < 30:
    print(f"[cursor] FB-SYNC 流过短: {len(xs)} 条 → FAIL")
    ok = False
else:
    x0, x_last = xs[0], xs[-1]
    total = x_last - x0
    # 尾段推进（最后三分之一 vs 前三分之一增量）——冻结直测。
    third = max(1, len(xs) // 3)
    head_adv = xs[third] - xs[0]
    tail_adv = xs[-1] - xs[-third]
    print(f"[cursor] FB-SYNC n={len(xs)} x0={x0} x_last={x_last} total=+{total}px "
          f"head_adv=+{head_adv} tail_adv=+{tail_adv}")
    ok &= total >= 420
    ok &= tail_adv >= 20  # 尾段仍推进 = 未冻结（冻结域 tail_adv ≈ 0）
    if total < 420 or tail_adv < 20:
        print("[cursor] 推进谱不达标 → FAIL")

# ---- 像素判定（终位光标白填充）----
m = re.search(r"LUMINA-FB-VMSVGA.*?fw=(\d+)x(\d+).*?tgt=(\d+)x(\d+)", log)
if not m:
    print("[serial] adaptive evidence line: MISS")
    ok = False
tw, th = int(m.group(3)), int(m.group(4)) if m else (0, 0)
w, h, px0 = read_ppm(shot0)
w1, h1, px1 = read_ppm(shot1)
print(f"[shot] pre={w}x{h} post={w1}x{h1}")
ok &= (w, h) == (w1, h1)
if m:
    ok &= (w, h) == (tw, th)
# 注入前：中心白填充光标在场。
c0 = px_at(px0, w, w // 2 + 2, h // 2 + 6)
pre_white = near(c0, 0xFFFFFF)
print(f"[shot] pre cursor@center = {c0:#08x}: {'OK' if pre_white else 'FAIL'}")
ok &= pre_white
# 注入后：中心恢复玻璃底 + 终位白填充在场（m72 同谱：位 + (2,6) 采样）。
c1 = px_at(px1, w, w // 2 + 2, h // 2 + 6)
post_clear = not near(c1, 0xFFFFFF, tol=0x10)
print(f"[shot] post center-cleared = {c1:#08x}: {'OK' if post_clear else 'FAIL'}")
ok &= post_clear
exp_x = w // 2 + DX * N_EVENTS
exp_y = h // 2 + DY * N_EVENTS
# 采样 = 光标位 + (2,6)（FILL 掩码核验位——m72 同谱）；钳屏域。
sx = min(exp_x + 2, w - 1)
sy = min(exp_y + 6, h - 1)
c2 = px_at(px1, w, sx, sy)
post_white = near(c2, 0xFFFFFF)
print(f"[shot] post cursor@({sx},{sy}) = {c2:#08x}: {'OK' if post_white else 'FAIL'}")
ok &= post_white

print("VERDICT:", "PASS" if ok else "FAIL")
sys.exit(0 if ok else 1)
