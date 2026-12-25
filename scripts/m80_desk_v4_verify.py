#!/usr/bin/env python3
"""M80 双车道批桌面 e2e 验证：编辑器 v4（Ctrl+Z 撤销栈 + 字符级剪贴板
〔选区复制/光标处粘贴〕）+ 文件管理器 v4（Shift+点击范围选 + mv 覆盖
谱〔force/skip/keep〕+ 行拖放入目录）。

用法: python3 m80_desk_v4_verify.py <kernel.bin> <initrd串> \
        <seabios> <qemudata> <qemu-bin> <disk.img> <out-log>

验证链（单引导——持久化域由 ISO boot-test + t237/t238 自检承载）:
  ① boot: DESKCON-READY + DESKFS-MOUNT ready=1 + FASTBOOT-SERVICES-UP
     （证据基线快照 = 自检域证据行计数——e2e 判据用增量面）；
  ② Dock slot0 → Terminal 开；
  ③ 编辑器撤销链：edit t80.txt → 键入 "alpha" → **Ctrl+Z ×3**（回滚
     至 "al"——LUMINA-DESKED-UNDO ×3）→ Ctrl+S 落盘 → Esc 关窗；
  ④ 字符级剪贴板链：edit t80b.txt → 键入 "hello world" → **Shift+End
     选区** → **Ctrl+C 选区序列化**〔LUMINA-DESKED-CCLIP op=c b=11〕
     → Esc 清选区 → Home → **Ctrl+V 光标处插入**〔op=v〕→ Ctrl+S
     → Esc 关窗（内容 "hello worldhello world" 双倍直证）；
  ⑤ cat t80.txt / t80b.txt 读回墨迹（撤销后 "al" + 双倍内容）；
  ⑥ 树制备：mkdir t80d + 两文件落盘（f1-new/f2-old）；
  ⑦ mv 覆盖谱：缺省拒收〔"mv: exists"〕→ force 覆写〔MV #1〕→ 再制
     备 → skip〔"mv: skipped"〕→ keep〔MV #2——~1 改名〕；
  ⑧ Files 窗范围选：Dock slot1 → 点击 t80.txt 行（锚）→ **Shift+点击
     t80b.txt 行**〔LUMINA-DESKFS-RANGE items=2 + 选中带墨迹〕→ Esc；
  ⑨ 拖放：按压 t80drag.txt 行 → 上移 20px（≥10px 阈值激活）→ 释放于
     t80d 行〔LUMINA-DESKFS-DROP ok=1——移入目录〕；
  ⑩ Terminal 复顶：ls t80d（f2.txt/f2.txt~1/t80drag.txt 墨迹）+ cat
     t80d/t80drag.txt（"drag-me" 墨迹——拖放逐位直证）。
"""
import os
import socket as socketmod
import subprocess
import sys
import time

kernel, initrd, seabios, qemudata, qemu, diskimg, outlog = sys.argv[1:8]
sock = "/tmp/m80-loop-qmp.sock"
shot_ed = "/tmp/m80-editor.ppm"
shot_paste = "/tmp/m80-paste.ppm"
shot_cat1 = "/tmp/m80-cat1.ppm"
shot_cat2 = "/tmp/m80-cat2.ppm"
shot_files0 = "/tmp/m80-files0.ppm"
shot_range = "/tmp/m80-range.ppm"
shot_ls = "/tmp/m80-ls.ppm"
shot_catd = "/tmp/m80-catd.ppm"
# LFS1 数据盘：全零 1 MiB 重建（与 S8 拓扑同谱——首挂格式化路径）。
with open(diskimg, "wb") as f:
    f.write(b"\x00" * (1024 * 1024))
for f in (sock, shot_ed, shot_paste, shot_cat1, shot_cat2, shot_files0,
          shot_range, shot_ls, shot_catd):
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


def ink_count(px, w, x0, y0, x1, y1, bright=0x60):
    n = 0
    for yy in range(y0, y1):
        for xx in range(x0, x1):
            c = px_at(px, w, xx, yy)
            if ((c >> 16) & 0xFF) >= bright or ((c >> 8) & 0xFF) >= bright:
                n += 1
    return n


def serial_count(path, needle):
    try:
        with open(path, "rb") as f:
            return f.read().decode("utf-8", "replace").count(needle)
    except FileNotFoundError:
        return 0


def serial_wait_count(path, needle, want, timeout_s=90):
    t0 = time.time()
    while time.time() - t0 < timeout_s:
        if serial_count(path, needle) >= want:
            return True
        time.sleep(0.4)
    return False


def serial_drop_ok_count(path):
    # DROP 证据行 = `LUMINA-DESKFS-DROP n=<k> ok=<0|1>`——行级判读
    # （ok=1 成功族计数；子串直配缺 n=<k> 中段——首跑揭雷实录）。
    n = 0
    try:
        with open(path, "rb") as f:
            for line in f.read().decode("utf-8", "replace").splitlines():
                if line.startswith("LUMINA-DESKFS-DROP") and line.endswith("ok=1"):
                    n += 1
    except FileNotFoundError:
        pass
    return n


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

    def key_ev(down, qcode):
        # 按住型修饰键（QMP input-send-event key 面——Shift/Ctrl 跨事件
        # 保持修饰态）。
        send('{"execute":"input-send-event","arguments":{"events":['
             '{"type":"key","data":{"down":%s,"key":{"type":"qcode","data":"%s"}}}]}}'
             % ("true" if down else "false", qcode))

    send('{"execute":"qmp_capabilities"}')

    # ============ boot 就绪 + 证据基线快照 ============
    if not serial_wait_count(outlog, "LUMINA-DESKFS-MOUNT ready=1", 1, 60):
        print("FAIL: DESKFS-MOUNT ready=1 未显形（LFS1 挂载域缺席）")
        sys.exit(1)
    print("[boot] DESKFS-MOUNT ready=1: OK")
    if not serial_wait_count(outlog, "LUMINA-DESKCON-READY", 1, 30):
        print("FAIL: DESKCON-READY 未显形")
        sys.exit(1)
    print("[boot] DESKCON-READY: OK")
    if not serial_wait_count(outlog, "LUMINA-FASTBOOT-SERVICES-UP", 1, 60):
        print("FAIL: FASTBOOT-SERVICES-UP 未显形（延后服务谱未收口）")
        sys.exit(1)
    print("[boot] FASTBOOT-SERVICES-UP: OK")
    time.sleep(1.5)
    base_undo = serial_count(outlog, "LUMINA-DESKED-UNDO")
    base_cclip_c = serial_count(outlog, "LUMINA-DESKED-CCLIP op=c")
    base_cclip_v = serial_count(outlog, "LUMINA-DESKED-CCLIP op=v")
    base_save = serial_count(outlog, "LUMINA-DESKED-SAVE")
    base_range = serial_count(outlog, "LUMINA-DESKFS-RANGE")
    base_drop = serial_drop_ok_count(outlog)
    base_mv = serial_count(outlog, "LUMINA-DESKFS-MV")

    def type_line(s):
        for ch in s:
            if ch == " ":
                keys(["spc"])
            elif ch == ".":
                keys(["dot"])
            elif ch == "/":
                keys(["slash"])
            elif ch == "-":
                keys(["minus"])
            else:
                keys([ch])
            time.sleep(0.12)
        time.sleep(0.3)
        keys(["ret"])
        time.sleep(1.4)

    # ---- ① Dock slot0 → Terminal 开 ----
    for _ in range(8):
        rel(-27, 61)
        time.sleep(0.08)
    time.sleep(1.0)
    btn(True)
    time.sleep(0.18)
    btn(False)
    time.sleep(1.5)

    # ---- ② 编辑器撤销链（edit t80.txt → alpha → Ctrl+Z×3 → save） ----
    type_line("edit t80.txt")
    time.sleep(1.6)
    for k in ["a", "l", "p", "h", "a"]:
        keys([k])
        time.sleep(0.2)
    time.sleep(0.6)
    for _ in range(3):
        keys(["ctrl", "z"])  # Ctrl+Z → 撤销 ×3（"alpha" → "al"）
        time.sleep(0.7)
    dump(shot_ed)  # 撤销后（"al" + 行号栏）
    keys(["ctrl", "s"])
    time.sleep(1.2)
    keys(["esc"])
    time.sleep(1.2)

    # ---- ③ 字符级剪贴板链（选区复制 + 光标处粘贴） ----
    type_line("edit t80b.txt")
    time.sleep(1.6)
    for k in ["h", "e", "l", "l", "o", "spc", "w", "o", "r", "l", "d"]:
        keys([k])
        time.sleep(0.15)
    time.sleep(0.6)
    keys(["home"])  # 光标归行首（行尾 Shift+End 会零宽选区——b=0 雷）
    time.sleep(0.4)
    key_ev(True, "shift")
    time.sleep(0.25)
    keys(["end"])  # Shift+End → 行尾选区（"hello world" 11 B）
    time.sleep(0.5)
    key_ev(False, "shift")
    time.sleep(0.3)
    keys(["ctrl", "c"])  # 选区复制（CCLIP op=c b=11）
    time.sleep(0.8)
    keys(["esc"])  # 清选区（分层——非关窗）
    time.sleep(0.5)
    keys(["home"])
    time.sleep(0.4)
    keys(["ctrl", "v"])  # 光标处插入（CCLIP op=v——内容双倍）
    time.sleep(1.0)
    dump(shot_paste)  # 粘贴后（"hello worldhello world"）
    keys(["ctrl", "s"])
    time.sleep(1.2)
    keys(["esc"])
    time.sleep(1.2)

    # ---- ④ cat 读回（撤销 "al" + 双倍内容） ----
    type_line("cat t80.txt")
    time.sleep(1.6)
    dump(shot_cat1)
    type_line("cat t80b.txt")
    time.sleep(1.6)
    dump(shot_cat2)

    # ---- ⑤ 树制备 + mv 覆盖谱（refuse/force/skip/keep） ----
    type_line("mkdir t80d")
    type_line("edit t80d/f1.txt")
    for k in ["f", "1", "minus", "n", "e", "w"]:
        keys([k])
        time.sleep(0.15)
    time.sleep(0.4)
    keys(["ctrl", "s"])
    time.sleep(1.0)
    keys(["esc"])
    time.sleep(1.0)
    type_line("edit t80d/f2.txt")
    for k in ["f", "2", "minus", "o", "l", "d"]:
        keys([k])
        time.sleep(0.15)
    time.sleep(0.4)
    keys(["ctrl", "s"])
    time.sleep(1.0)
    keys(["esc"])
    time.sleep(1.0)
    type_line("mv t80d/f1.txt t80d/f2.txt")  # 缺省拒收（"mv: exists"）
    type_line("mv t80d/f1.txt t80d/f2.txt force")  # 覆写（MV #1）
    # 再制备 f1 + skip（保留目标）+ keep（~1 改名——MV #2）。
    type_line("edit t80d/f1.txt")
    for k in ["f", "1", "minus", "2", "n", "d"]:
        keys([k])
        time.sleep(0.15)
    time.sleep(0.4)
    keys(["ctrl", "s"])
    time.sleep(1.0)
    keys(["esc"])
    time.sleep(1.0)
    type_line("mv t80d/f1.txt t80d/f2.txt skip")  # "mv: skipped"
    type_line("mv t80d/f1.txt t80d/f2.txt keep")  # ~1 改名（MV #2）
    # 拖放源文件（根域）。
    type_line("edit t80drag.txt")
    for k in ["d", "r", "a", "g", "minus", "m", "e"]:
        keys([k])
        time.sleep(0.15)
    time.sleep(0.4)
    keys(["ctrl", "s"])
    time.sleep(1.0)
    keys(["esc"])
    time.sleep(1.0)

    # ---- ⑥ Files 窗：范围选 + 拖放 ----
    # 光标现位 slot0 (744,1028) → slot1 图标心 (840,1028)。
    rel(96, 0)
    time.sleep(1.0)
    btn(True)
    time.sleep(0.18)
    btn(False)
    time.sleep(1.8)
    dump(shot_files0)  # 范围选前（根清单）
    # 行 0（t80.txt）心 = (612,274)：普通点击 → 锚登记。
    rel(-228, -754)  # (840,1028) → (612,274)
    time.sleep(0.6)
    btn(True)
    time.sleep(0.18)
    btn(False)
    time.sleep(1.0)
    # 行 1（t80b.txt）心 = (612,294)：Shift+点击 → 范围选（RANGE 证据）。
    rel(0, 20)
    time.sleep(0.5)
    key_ev(True, "shift")
    time.sleep(0.25)
    btn(True)
    time.sleep(0.18)
    btn(False)
    time.sleep(0.3)
    key_ev(False, "shift")
    time.sleep(1.0)
    dump(shot_range)  # 范围选中带墨迹（行 0/1 accent 盖印）
    keys(["esc"])  # 清选区
    time.sleep(0.8)
    # 行 3（t80drag.txt）心 = (612,334)：按压 → 上移 20px（阈值激活）
    # → 释放于行 2（t80d 目录行——DROP ok=1）。
    rel(0, 40)  # → (612,334)
    time.sleep(0.6)
    btn(True)
    time.sleep(0.4)
    rel(0, -20)  # → (612,314) = t80d 行（曼哈顿 20 ≥ 10 → 激活）
    time.sleep(0.8)
    btn(False)  # 释放 → 拖放入目录
    time.sleep(2.0)

    # ---- ⑦ Terminal 复顶：ls t80d + cat t80d/t80drag.txt ----
    # 光标现位 (612,314) → slot0 图标心 (744,1028)。
    rel(132, 714)
    time.sleep(1.0)
    btn(True)
    time.sleep(0.18)
    btn(False)
    time.sleep(1.5)
    type_line("ls t80d")
    time.sleep(1.6)
    dump(shot_ls)
    type_line("cat t80d/t80drag.txt")
    time.sleep(1.6)
    dump(shot_catd)
finally:
    try:
        if qmp is not None:
            qmp.close()
    except Exception:
        pass
    proc.kill()
    proc.wait()

# ============ 判定 ============
ok = True

# (a) 串口证据增量（编辑器 v4）。
n_undo = serial_count(outlog, "LUMINA-DESKED-UNDO") - base_undo
n_cc = serial_count(outlog, "LUMINA-DESKED-CCLIP op=c") - base_cclip_c
n_cv = serial_count(outlog, "LUMINA-DESKED-CCLIP op=v") - base_cclip_v
n_save = serial_count(outlog, "LUMINA-DESKED-SAVE") - base_save
c1 = n_undo >= 3
c2 = n_cc >= 1
c3 = n_cv >= 1
c4 = n_save >= 4  # t80 + t80b + f1 + f2 + f1-2nd + t80drag（≥4）
print(f"[ev] UNDO +{n_undo} (>=3): {'OK' if c1 else 'FAIL'}")
print(f"[ev] CCLIP op=c +{n_cc} (>=1): {'OK' if c2 else 'FAIL'}")
print(f"[ev] CCLIP op=v +{n_cv} (>=1): {'OK' if c3 else 'FAIL'}")
print(f"[ev] SAVE +{n_save} (>=4): {'OK' if c4 else 'FAIL'}")
ok &= c1 and c2 and c3 and c4

# (b) 串口证据增量（文件管理器 v4）。
n_range = serial_count(outlog, "LUMINA-DESKFS-RANGE") - base_range
n_drop = serial_drop_ok_count(outlog) - base_drop
n_mv = serial_count(outlog, "LUMINA-DESKFS-MV") - base_mv
c5 = n_range >= 1
c6 = n_drop >= 1
c7 = n_mv >= 2  # force + keep
print(f"[ev] RANGE +{n_range} (>=1): {'OK' if c5 else 'FAIL'}")
print(f"[ev] DROP ok=1 +{n_drop} (>=1): {'OK' if c6 else 'FAIL'}")
print(f"[ev] MV +{n_mv} (>=2): {'OK' if c7 else 'FAIL'}")
ok &= c5 and c6 and c7

# (c) 像素面：编辑器撤销后（"al" + 行号栏墨迹）+ 粘贴后（双倍内容）。
w0, h0, px0 = read_ppm(shot_ed)
ink_ed_undo = ink_count(px0, w0, 664, 428, 1200, 700)
c8 = ink_ed_undo >= 20  # "al" 文本 + 行号栏 "1 " + 头行墨迹
print(f"[px] editor-undo ink={ink_ed_undo} (>=20): {'OK' if c8 else 'FAIL'}")
ok &= c8
w1, h1, px1 = read_ppm(shot_paste)
ink_ed_paste = ink_count(px1, w1, 664, 428, 1200, 700)
c9 = ink_ed_paste > ink_ed_undo  # 双倍内容（"hello worldhello world"）
print(f"[px] editor-paste ink={ink_ed_paste} (> {ink_ed_undo}): "
      f"{'OK' if c9 else 'FAIL'}")
ok &= c9

# (d) cat 读回墨迹（Terminal 窗 (200,96)：内容区 (216,144)-(744,460)）。
w2, h2, px2 = read_ppm(shot_cat1)
ink_cat1 = ink_count(px2, w2, 216, 144, 744, 440)
c10 = ink_cat1 >= 60  # "al" 行输出 + 回显
print(f"[px] cat t80.txt ink={ink_cat1} (>=60): {'OK' if c10 else 'FAIL'}")
ok &= c10
w3, h3, px3 = read_ppm(shot_cat2)
ink_cat2 = ink_count(px3, w3, 216, 144, 744, 440)
c11 = ink_cat2 >= 140  # 双倍行输出 + 回显
print(f"[px] cat t80b.txt ink={ink_cat2} (>=140): {'OK' if c11 else 'FAIL'}")
ok &= c11

# (e) 范围选中带（Files 行域 accent 盖印：行 0/1 带 (352,254)-(904,314)）。
w4, h4, px4 = read_ppm(shot_files0)
w5, h5, px5 = read_ppm(shot_range)
ink_sel_before = ink_count(px4, w4, 352, 254, 900, 314)
ink_sel_after = ink_count(px5, w5, 352, 254, 900, 314)
c12 = ink_sel_after > ink_sel_before  # 范围选中带净增墨迹
print(f"[px] range-band ink {ink_sel_before} -> {ink_sel_after} (+): "
      f"{'OK' if c12 else 'FAIL'}")
ok &= c12

# (f) ls t80d + cat t80d/t80drag.txt 墨迹（拖放逐位直证）。
w6, h6, px6 = read_ppm(shot_ls)
ink_ls = ink_count(px6, w6, 216, 144, 744, 460)
c13 = ink_ls >= 140  # f2.txt/f2.txt~1/t80drag.txt 三行 + 回显
print(f"[px] ls t80d ink={ink_ls} (>=140): {'OK' if c13 else 'FAIL'}")
ok &= c13
w7, h7, px7 = read_ppm(shot_catd)
ink_catd = ink_count(px7, w7, 216, 144, 744, 440)
c14 = ink_catd >= 90  # "drag-me" 行输出 + 回显
print(f"[px] cat t80drag.txt ink={ink_catd} (>=90): {'OK' if c14 else 'FAIL'}")
ok &= c14

print("== m80 desk-v4 e2e:", "PASS" if ok else "FAIL", "==")
sys.exit(0 if ok else 1)
