#!/usr/bin/env python3
"""M76 六合一批桌面 e2e 验证：控制台纵深（历史/Tab 补全）+ 文件面命令
（mkdir/cat + CWD）+ 系统控制（reboot）+ Editor 首割（键入/Ctrl+S 落盘/
Esc 关窗）+ Files 窗文件管理器（浏览/点击域）+ **LFS1 持久化闭环**（编
辑 → 保存 → 8042 复位 → 二次引导 → cat 读回逐位存续）。

用法: python3 m76_deskfs_loop_verify.py <kernel.bin> <initrd串> \
        <seabios> <qemudata> <qemu-bin> <disk.img> <out-log>

验证链（两次引导单进程——8042 复位脉冲真复位）:
  ① boot1: DESKFS-MOUNT ready=1（盘首挂）+ DESKCON-READY；
  ② Dock slot0 → Terminal 开（活性点）→ mkdir t76（串口 n=1）；
  ③ edit t76.txt → Editor 开（n=2）→ 键入 lfs1/persist → Ctrl+S →
     串口 LUMINA-DESKED-SAVE n=1 + 编辑器内容墨迹；
  ④ Esc → Editor 关 → 键入 reboot（串口 n=3）→ 8042 复位脉冲；
  ⑤ boot2: DESKFS-MOUNT ready=1 第二次（盘原样打开——持久化前提）+
     DESKCON-READY 复现 + BEAT 复流；
  ⑥ ca + Tab → 补全 cat → t76.txt + ret → cat n=1 + 输出墨迹（盘上
     内容逐位存续直证——闭环收口）；
  ⑦ ↑（历史导航）→ ret → cat n=2（命令历史 e2e）；
  ⑧ Dock slot1 → Files 窗开（文件管理器头行 ink）→ 点击 t76 目录行
     → CWD 浏览迁移（dir /t76 头行 diff）→ 点击 .. 行 → 回根。
"""
import os
import socket as socketmod
import subprocess
import sys
import time

kernel, initrd, seabios, qemudata, qemu, diskimg, outlog = sys.argv[1:8]
sock = "/tmp/m76-loop-qmp.sock"
shot_term = "/tmp/m76-term.ppm"
shot_ed = "/tmp/m76-editor.ppm"
shot_ed2 = "/tmp/m76-editor2.ppm"
shot_cat = "/tmp/m76-cat.ppm"
shot_hist = "/tmp/m76-hist.ppm"
shot_files = "/tmp/m76-files.ppm"
shot_brow = "/tmp/m76-browse.ppm"
shot_up = "/tmp/m76-up.ppm"
# LFS1 数据盘：全零 1 MiB 重建（与 S8 拓扑同谱——首挂格式化路径）。
with open(diskimg, "wb") as f:
    f.write(b"\x00" * (1024 * 1024))
for f in (sock, shot_term, shot_ed, shot_ed2, shot_cat, shot_hist, shot_files, shot_brow, shot_up):
    try:
        os.unlink(f)
    except FileNotFoundError:
        pass
# 注意：**无 -no-reboot**——8042 复位脉冲需 QEMU 真复位（二次引导域）。
cmd = [
    qemu,
    "-L", seabios, "-L", qemudata,
    "-kernel", kernel, "-initrd", initrd, "-append", "desktop fastboot",
    "-m", "256M", "-cpu", "qemu64,+tsc-deadline", "-smp", "2",
    "-vga", "vmware",
    "-drive", f"file={diskimg},format=raw,if=ide,index=1,media=disk",
    "-vnc", "127.0.0.1:0",
    "-serial", "file:" + outlog,
    "-qmp", f"unix:{sock},server,nowait",
    "-monitor", "none",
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
    n = 0
    for yy in range(y0, y1):
        for xx in range(x0, x1):
            c = px_at(px, w, xx, yy)
            if ((c >> 16) & 0xFF) >= bright or ((c >> 8) & 0xFF) >= bright:
                n += 1
    return n


def diff_count(px_a, px_b, w, x0, y0, x1, y1):
    n = 0
    for yy in range(y0, y1):
        for xx in range(x0, x1):
            if px_at(px_a, w, xx, yy) != px_at(px_b, w, xx, yy):
                n += 1
    return n


def serial_wait_count(path, needle, want, timeout_s=90):
    t0 = time.time()
    while time.time() - t0 < timeout_s:
        try:
            with open(path, "rb") as f:
                if f.read().decode("utf-8", "replace").count(needle) >= want:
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

    # ============ boot 1 ============
    if not serial_wait_count(outlog, "LUMINA-DESKFS-MOUNT ready=1", 1, 60):
        print("FAIL: boot1 DESKFS-MOUNT ready=1 未显形（LFS1 挂载域缺席）")
        sys.exit(1)
    print("[boot1] DESKFS-MOUNT ready=1: OK")
    if not serial_wait_count(outlog, "LUMINA-DESKCON-READY", 1, 30):
        print("FAIL: boot1 DESKCON-READY 未显形")
        sys.exit(1)
    print("[boot1] DESKCON-READY: OK")
    # 延后服务谱收口先行（aux 车道 boot_face_services 武装前点击会丢
    # ——M75 e2e 同谱纪律）。
    if not serial_wait_count(outlog, "LUMINA-FASTBOOT-SERVICES-UP", 1, 60):
        print("FAIL: boot1 FASTBOOT-SERVICES-UP 未显形（延后服务谱未收口）")
        sys.exit(1)
    print("[boot1] FASTBOOT-SERVICES-UP: OK")
    time.sleep(1.5)

    # ---- ① Dock slot0 → Terminal 开 ----
    for _ in range(8):
        rel(-27, 61)
        time.sleep(0.08)
    time.sleep(1.0)
    btn(True)
    time.sleep(0.18)
    btn(False)
    time.sleep(1.5)
    dump(shot_term)

    # ---- ② mkdir t76 ----
    keys(["m", "k", "d", "i", "r", "spc", "t", "7", "6"])
    time.sleep(0.6)
    keys(["ret"])
    time.sleep(1.2)

    # ---- ③ edit t76.txt → Editor 开 + 键入 + Ctrl+S ----
    keys(["e", "d", "i", "t", "spc", "t", "7", "6", "dot", "t", "x", "t"])
    time.sleep(0.8)
    keys(["ret"])
    time.sleep(1.8)  # Editor 开窗 + 顶置（焦点迁移）
    dump(shot_ed)
    keys(["l", "f", "s", "1"])
    time.sleep(0.3)
    keys(["ret"])
    time.sleep(0.3)
    keys(["p", "e", "r", "s", "i", "s", "t"])
    time.sleep(0.8)
    dump(shot_ed2)
    keys(["ctrl", "s"])  # Ctrl+S → LUMINA-DESKED-SAVE
    time.sleep(1.5)

    # ---- ④ Esc → Editor 关 → reboot 命令（8042 复位） ----
    keys(["esc"])
    time.sleep(1.2)
    keys(["r", "e", "b", "o", "o", "t"])
    time.sleep(0.6)
    keys(["ret"])
    time.sleep(1.0)  # 证据行先行 → 脉冲复位

    # ============ boot 2（同进程二次引导） ============
    if not serial_wait_count(outlog, "LUMINA-DESKFS-MOUNT ready=1", 2, 90):
        print("FAIL: boot2 DESKFS-MOUNT ready=1 第二次未显形（持久化前提缺席）")
        sys.exit(1)
    print("[boot2] DESKFS-MOUNT ready=1 (2nd): OK")
    if not serial_wait_count(outlog, "LUMINA-DESKCON-READY", 2, 30):
        print("FAIL: boot2 DESKCON-READY 复现未达")
        sys.exit(1)
    print("[boot2] DESKCON-READY (2nd): OK")
    if not serial_wait_count(outlog, "LUMINA-FASTBOOT-SERVICES-UP", 2, 60):
        print("FAIL: boot2 FASTBOOT-SERVICES-UP 复现未达")
        sys.exit(1)
    print("[boot2] FASTBOOT-SERVICES-UP (2nd): OK")
    time.sleep(1.5)

    # 光标复位种子（中心）→ Dock slot0 → Terminal 开。
    for _ in range(8):
        rel(-27, 61)
        time.sleep(0.08)
    time.sleep(1.0)
    btn(True)
    time.sleep(0.18)
    btn(False)
    time.sleep(1.5)

    # ---- ⑤ ca + Tab（补全）→ t76.txt → cat 读回（闭环收口） ----
    keys(["c", "a"])
    time.sleep(0.4)
    keys(["tab"])  # → "cat "（唯一候选替换）
    time.sleep(0.5)
    keys(["t", "7", "6", "dot", "t", "x", "t"])
    time.sleep(0.6)
    dump(shot_cat)  # 补全后输入行（cat t76.txt）
    keys(["ret"])
    time.sleep(1.8)
    dump(shot_hist)  # cat 输出（lfs1/persist 两行——盘上存续直证）

    # ---- ⑥ ↑（历史导航）→ ret → cat 再执行 ----
    keys(["up"])
    time.sleep(0.8)
    keys(["ret"])
    time.sleep(1.8)

    # ---- ⑦ Dock slot1 → Files 窗（文件管理器） ----
    # 光标现位 (744,1028) → slot1 图标心 (840,1028)。
    rel(96, 0)
    time.sleep(1.0)
    btn(True)
    time.sleep(0.18)
    btn(False)
    time.sleep(1.8)
    dump(shot_files)

    # ---- ⑧ 点击 t76 目录行（浏览迁移）→ 点击 .. 行（回根） ----
    # Files 窗出厂位 (312,160)：行 0 矩形心 = (340+272, 264+10) = (612,274)。
    rel(-228, -754)  # (840,1028) → (612,274)
    time.sleep(0.6)
    btn(True)
    time.sleep(0.18)
    btn(False)
    time.sleep(1.8)
    dump(shot_brow)
    # .. 行（/t76 域）矩形心 = (612,274)。
    btn(True)
    time.sleep(0.18)
    btn(False)
    time.sleep(1.8)
    dump(shot_up)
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
for needle, desc in [
    ("LUMINA-DESKCON mkdir n=1", "mkdir 命令派发（boot1）"),
    ("LUMINA-DESKCON edit n=2", "edit 命令派发（Editor 开窗）"),
    ("LUMINA-DESKED-SAVE n=1", "编辑器 Ctrl+S 落盘"),
    ("LUMINA-DESKCON reboot n=3", "reboot 命令派发（8042 复位）"),
    ("LUMINA-DESKCON cat n=1", "cat 命令派发（boot2——Tab 补全链）"),
    ("LUMINA-DESKCON cat n=2", "cat 再派发（↑ 历史导航链）"),
]:
    hit = needle in log
    print(f"[serial] {needle} ({desc}): {'OK' if hit else 'MISS'}")
    ok &= hit
mounts = log.count("LUMINA-DESKFS-MOUNT ready=1")
mount_ok = mounts >= 2
print(f"[serial] DESKFS-MOUNT ready=1 ×{mounts} (双引导挂载): {'OK' if mount_ok else 'FAIL'}")
ok &= mount_ok
beats = log.count("LUMINA-DESKTOP-BEAT")
beat_ok = beats >= 40
print(f"[serial] BEAT ×{beats} (双引导活体): {'OK' if beat_ok else 'FAIL'}")
ok &= beat_ok
bad = [n for n in ("KERNEL-PANIC", "LUMINA-FAULT", "rebind failed") if n in log]
if bad:
    print(f"[serial] 故障谱在场: {bad} → FAIL")
    ok = False
else:
    print("[serial] 零 panic/零故障谱: OK")

# ---- 像素判定 ----
# 桌面几何镜像（kernel 同谱）：Dock 五槽 dock_w=528；Terminal (200,96)
# Editor (648,352)；Files (312,160)。
W, H = 1920, 1080
ED_CX, ED_CY = 648 + 16, 352 + 48  # Editor 内容区
ED_HEAD = (ED_CX + 8, ED_CY + 4, ED_CX + 320, ED_CY + 22)
ED_BODY = (ED_CX + 8, ED_CY + 28, ED_CX + 200, ED_CY + 92)
CON_CX, CON_CY = 200 + 16, 96 + 48
CON_BAND = (CON_CX + 8, CON_CY + 40, CON_CX + 430, CON_CY + 130)
CON_INPUT = (CON_CX + 8, CON_CY + 40, CON_CX + 300, CON_CY + 64)
FL_CX, FL_CY = 312 + 16, 160 + 48
FL_HEAD = (FL_CX + 8, FL_CY + 8, FL_CX + 340, FL_CY + 24)
FL_ROWS = (FL_CX + 8, FL_CY + 50, FL_CX + 340, FL_CY + 90)

w1, h1, px1 = read_ppm(shot_term)  # boot1 Terminal 开
w_e, h_e, px_e = read_ppm(shot_ed)  # Editor 开（空白 + 路径头行）
ed_head = ink_count(px_e, w_e, *ED_HEAD)
ed_head_ok = ed_head >= 10
print(f"[editor] path header ink px={ed_head}: {'OK' if ed_head_ok else 'FAIL'}")
ok &= ed_head_ok
w_e2, h_e2, px_e2 = read_ppm(shot_ed2)  # Editor 键入后
ed_ink = diff_count(px_e, px_e2, w_e, *ED_BODY)
ed_body_ok = ed_ink >= 20
print(f"[editor] typed ink diff px={ed_ink}: {'OK' if ed_body_ok else 'FAIL'}")
ok &= ed_body_ok

w_c, h_c, px_c = read_ppm(shot_cat)  # boot2 补全输入行
w_h, h_h, px_h = read_ppm(shot_hist)  # cat 输出
cat_ink = diff_count(px_c, px_h, w_c, *CON_BAND)
cat_ok = cat_ink >= 30
print(f"[console] cat output ink diff px={cat_ink}: {'OK' if cat_ok else 'FAIL'}")
ok &= cat_ok

w_f, h_f, px_f = read_ppm(shot_files)  # Files 窗开（根清单）
files_head = ink_count(px_f, w_f, *FL_HEAD)
files_ok = files_head >= 10
print(f"[files] lfs1 header ink px={files_head}: {'OK' if files_ok else 'FAIL'}")
ok &= files_ok
files_rows = ink_count(px_f, w_f, *FL_ROWS)
rows_ok = files_rows >= 10
print(f"[files] t76 row ink px={files_rows}: {'OK' if rows_ok else 'FAIL'}")
ok &= rows_ok

w_b, h_b, px_b = read_ppm(shot_brow)  # 浏览迁移（/t76）
brow_diff = diff_count(px_f, px_b, w_f, *FL_HEAD)
brow_ok = brow_diff >= 10
print(f"[files] browse cd diff px={brow_diff}: {'OK' if brow_ok else 'FAIL'}")
ok &= brow_ok
w_u, h_u, px_u = read_ppm(shot_up)  # .. 回根
up_diff = diff_count(px_b, px_u, w_b, *FL_HEAD)
up_ok = up_diff >= 10
print(f"[files] browse up diff px={up_diff}: {'OK' if up_ok else 'FAIL'}")
ok &= up_ok

print("VERDICT:", "PASS" if ok else "FAIL")
