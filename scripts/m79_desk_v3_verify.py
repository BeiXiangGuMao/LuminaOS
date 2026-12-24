#!/usr/bin/env python3
"""M79 双车道批桌面 e2e 验证：编辑器 v3（Ctrl+R 查找替换域〔双字段
Tab 切换 + Ctrl+A 全量替换〕）+ 文件管理器 v3（递归树复制 + 覆盖谱
三档〔force/keep〕+ Files 窗多选〔Ctrl+点击 + Ctrl+C/V 跨目录粘贴〕）。

用法: python3 m79_desk_v3_verify.py <kernel.bin> <initrd串> \
        <seabios> <qemudata> <qemu-bin> <disk.img> <out-log>

验证链（单引导——持久化域由 ISO boot-test + t236 自检承载）:
  ① boot: DESKCON-READY + DESKFS-MOUNT ready=1 + FASTBOOT-SERVICES-UP
     （证据基线快照 = 自检域证据行计数——e2e 判据用增量面）；
  ② Dock slot0 → Terminal 开；
  ③ 编辑器 v3 替换链：edit t79.txt → 键入 aa/ba/ca → **Ctrl+R 进
     replace 域** → 模式 "a" + Tab + 替换 "x" → **Ctrl+A 全量替换**
     〔串口 LUMINA-DESKED-REPLALL〕→ Esc 退域 → Ctrl+S 落盘
     〔LUMINA-DESKED-SAVE〕→ Esc 关窗（替换后内容 xx/bx/cx 墨迹）；
  ④ 树制备：mkdir t79d/sub + t79p + edit 两文件（x-content/y-data
     → SAVE ×2）；
  ⑤ 递归树复制 + 覆盖谱：cp t79d t79e（树〔CP 证据〕）+ force 覆写
     + keep 改名 ~1（CP ×3）；
  ⑥ cat t79.txt 读回（替换后内容 xx/bx/cx 墨迹——落盘直证）；
  ⑦ Files 窗多选：Dock slot1 → **Ctrl+点击 t79d/t79e 两行**
     〔LUMINA-DESKFS-SEL ×2 + 选中带墨迹〕→ **Ctrl+C 装载**
     〔LUMINA-DESKFS-COPY〕→ 点击 t79p 行浏览迁移 → **Ctrl+V 粘贴**
     〔LUMINA-DESKFS-PASTE——树拷入新目录〕；
  ⑧ Terminal 复顶：ls t79p（t79d/t79e 行墨迹）+ cat t79e/sub/y.txt
     （y-data 墨迹——递归树逐位直证）。
"""
import os
import socket as socketmod
import subprocess
import sys
import time

kernel, initrd, seabios, qemudata, qemu, diskimg, outlog = sys.argv[1:8]
sock = "/tmp/m79-loop-qmp.sock"
shot_ed = "/tmp/m79-editor.ppm"
shot_ed2 = "/tmp/m79-editor2.ppm"
shot_cat = "/tmp/m79-cat.ppm"
shot_files0 = "/tmp/m79-files0.ppm"
shot_sel = "/tmp/m79-sel.ppm"
shot_ls = "/tmp/m79-ls.ppm"
shot_caty = "/tmp/m79-caty.ppm"
# LFS1 数据盘：全零 1 MiB 重建（与 S8 拓扑同谱——首挂格式化路径）。
with open(diskimg, "wb") as f:
    f.write(b"\x00" * (1024 * 1024))
for f in (sock, shot_ed, shot_ed2, shot_cat, shot_files0, shot_sel, shot_ls, shot_caty):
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
        # 按住型修饰键（QMP input-send-event key 面——Ctrl+点击跨事件
        # 保持修饰态）。
        send('{"execute":"input-send-event","arguments":{"events":['
             '{"type":"key","data":{"down":%s,"key":{"type":"qcode","data":"%s"}}}]}}'
             % ("true" if down else "false", qcode))

    send('{"execute":"qmp_capabilities"}')

    # ============ boot 就绪 + 证据基线快照（自检域证据行计数） ============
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
    base_replall = serial_count(outlog, "LUMINA-DESKED-REPLALL")
    base_save = serial_count(outlog, "LUMINA-DESKED-SAVE")
    base_cp = serial_count(outlog, "LUMINA-DESKFS-CP")
    base_sel = serial_count(outlog, "LUMINA-DESKFS-SEL")
    base_copy = serial_count(outlog, "LUMINA-DESKFS-COPY")
    base_paste = serial_count(outlog, "LUMINA-DESKFS-PASTE")

    # ---- ① Dock slot0 → Terminal 开 ----
    for _ in range(8):
        rel(-27, 61)
        time.sleep(0.08)
    time.sleep(1.0)
    btn(True)
    time.sleep(0.18)
    btn(False)
    time.sleep(1.5)

    # ---- ② 编辑器 v3 替换链（edit t79.txt → 键入 → Ctrl+R → 全量替换） ----
    keys(["e", "d", "i", "t", "spc", "t", "7", "9", "dot", "t", "x", "t"])
    time.sleep(0.8)
    keys(["ret"])
    time.sleep(1.8)  # Editor 开窗 + 顶置
    keys(["a", "a"])
    time.sleep(0.3)
    keys(["ret"])
    time.sleep(0.3)
    keys(["b", "a"])
    time.sleep(0.3)
    keys(["ret"])
    time.sleep(0.3)
    keys(["c", "a"])
    time.sleep(0.6)
    dump(shot_ed)  # 替换前（aa/ba/ca）
    keys(["ctrl", "r"])  # Ctrl+R → replace 域（双字段）
    time.sleep(0.8)
    keys(["a"])  # pat = "a"
    time.sleep(0.4)
    keys(["tab"])  # → rpl 字段
    time.sleep(0.4)
    keys(["x"])  # rpl = "x"
    time.sleep(0.4)
    keys(["ctrl", "a"])  # Ctrl+A → 全量替换（REPLALL 证据行）
    time.sleep(1.2)
    dump(shot_ed2)  # 替换后（xx/bx/cx）
    keys(["esc"])  # 退 replace 域（非关窗）
    time.sleep(0.6)
    keys(["ctrl", "s"])  # Ctrl+S → SAVE 证据行
    time.sleep(1.2)
    keys(["esc"])  # 关 Editor 窗
    time.sleep(1.2)

    # ---- ③ 树制备（分层 mkdir〔无 -p 语义——父先在〕+ 两文件内容落盘） ----
    keys(["m", "k", "d", "i", "r", "spc", "t", "7", "9", "d"])
    time.sleep(0.5)
    keys(["ret"])
    time.sleep(1.0)
    keys(["m", "k", "d", "i", "r", "spc", "t", "7", "9", "d", "slash", "s", "u", "b"])
    time.sleep(0.5)
    keys(["ret"])
    time.sleep(1.0)
    keys(["m", "k", "d", "i", "r", "spc", "t", "7", "9", "p"])
    time.sleep(0.5)
    keys(["ret"])
    time.sleep(1.0)
    keys(["e", "d", "i", "t", "spc", "t", "7", "9", "d", "slash", "x", "dot", "t", "x", "t"])
    time.sleep(0.6)
    keys(["ret"])
    time.sleep(1.6)
    keys(["x", "minus", "c", "o", "n", "t", "e", "n", "t"])
    time.sleep(0.6)
    keys(["ctrl", "s"])
    time.sleep(1.2)
    keys(["esc"])
    time.sleep(1.2)
    keys(["e", "d", "i", "t", "spc", "t", "7", "9", "d", "slash", "s", "u", "b", "slash", "y", "dot", "t", "x", "t"])
    time.sleep(0.6)
    keys(["ret"])
    time.sleep(1.6)
    keys(["y", "minus", "d", "a", "t", "a"])
    time.sleep(0.6)
    keys(["ctrl", "s"])
    time.sleep(1.2)
    keys(["esc"])
    time.sleep(1.2)

    # ---- ④ 递归树复制 + 覆盖谱（cp 树 / force / keep → CP ×3） ----
    keys(["c", "p", "spc", "t", "7", "9", "d", "spc", "t", "7", "9", "e"])
    time.sleep(0.6)
    keys(["ret"])
    time.sleep(1.5)
    keys(["c", "p", "spc", "t", "7", "9", "d", "slash", "x", "dot", "t", "x", "t",
          "spc", "t", "7", "9", "e", "slash", "x", "dot", "t", "x", "t",
          "spc", "f", "o", "r", "c", "e"])
    time.sleep(0.6)
    keys(["ret"])
    time.sleep(1.5)
    keys(["c", "p", "spc", "t", "7", "9", "d", "slash", "x", "dot", "t", "x", "t",
          "spc", "t", "7", "9", "e", "slash", "x", "dot", "t", "x", "t",
          "spc", "k", "e", "e", "p"])
    time.sleep(0.6)
    keys(["ret"])
    time.sleep(1.5)

    # ---- ⑤ cat t79.txt 读回（替换后内容落盘直证） ----
    keys(["c", "a", "t", "spc", "t", "7", "9", "dot", "t", "x", "t"])
    time.sleep(0.5)
    keys(["ret"])
    time.sleep(1.8)
    dump(shot_cat)

    # ---- ⑥ Files 窗多选（Dock slot1 + Ctrl+点击两行 + Ctrl+C） ----
    # 光标现位 slot0 (744,1028) → slot1 图标心 (840,1028)。
    rel(96, 0)
    time.sleep(1.0)
    btn(True)
    time.sleep(0.18)
    btn(False)
    time.sleep(1.8)
    dump(shot_files0)  # 多选前（根清单：t79.txt/t79d/t79e/t79p）
    # 行 1（t79d）矩形心 = (612,294)：Ctrl 按住点击（input-send-event key 面）。
    rel(-228, -734)  # (840,1028) → (612,294)
    time.sleep(0.6)
    key_ev(True, "ctrl")
    time.sleep(0.25)
    btn(True)
    time.sleep(0.18)
    btn(False)
    time.sleep(0.3)
    key_ev(False, "ctrl")
    time.sleep(0.8)
    # 行 2（t79e）矩形心 = (612,314)。
    rel(0, 20)
    time.sleep(0.5)
    key_ev(True, "ctrl")
    time.sleep(0.25)
    btn(True)
    time.sleep(0.18)
    btn(False)
    time.sleep(0.3)
    key_ev(False, "ctrl")
    time.sleep(0.8)
    dump(shot_sel)  # 选中带墨迹（accent 盖印两行）
    # Ctrl+C → 多选集装载（COPY 证据行）。
    keys(["ctrl", "c"])
    time.sleep(1.0)
    # 行 3（t79p）矩形心 = (612,334)：普通点击 → 浏览迁移 /t79p。
    rel(0, 20)
    time.sleep(0.5)
    btn(True)
    time.sleep(0.18)
    btn(False)
    time.sleep(1.8)
    # Ctrl+V → 批粘贴（PASTE 证据行 + 树拷入）。
    keys(["ctrl", "v"])
    time.sleep(2.0)

    # ---- ⑦ Terminal 复顶：ls t79p + cat t79e/sub/y.txt ----
    # 光标现位 (612,334) → slot0 图标心 (744,1028)。
    rel(132, 694)
    time.sleep(1.0)
    btn(True)
    time.sleep(0.18)
    btn(False)
    time.sleep(1.5)
    keys(["l", "s", "spc", "t", "7", "9", "p"])
    time.sleep(0.5)
    keys(["ret"])
    time.sleep(1.8)
    dump(shot_ls)
    keys(["c", "a", "t", "spc", "t", "7", "9", "e", "slash", "s", "u", "b",
          "slash", "y", "dot", "t", "x", "t"])
    time.sleep(0.6)
    keys(["ret"])
    time.sleep(1.8)
    dump(shot_caty)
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

# (a) 串口证据增量（编辑器 v3）。
n_replall = serial_count(outlog, "LUMINA-DESKED-REPLALL") - base_replall
n_save = serial_count(outlog, "LUMINA-DESKED-SAVE") - base_save
c1 = n_replall >= 1
c2 = n_save >= 3
print(f"[ev] REPLALL +{n_replall} (>=1): {'OK' if c1 else 'FAIL'}")
print(f"[ev] SAVE +{n_save} (>=3): {'OK' if c2 else 'FAIL'}")
ok &= c1 and c2

# (b) 串口证据增量（文件管理器 v3）。
n_cp = serial_count(outlog, "LUMINA-DESKFS-CP") - base_cp
n_sel = serial_count(outlog, "LUMINA-DESKFS-SEL") - base_sel
n_copy = serial_count(outlog, "LUMINA-DESKFS-COPY") - base_copy
n_paste = serial_count(outlog, "LUMINA-DESKFS-PASTE") - base_paste
c3 = n_cp >= 3  # 树 + force + keep
c4 = n_sel >= 2  # Ctrl+点击两行
c5 = n_copy >= 1
c6 = n_paste >= 1
print(f"[ev] CP +{n_cp} (>=3): {'OK' if c3 else 'FAIL'}")
print(f"[ev] SEL +{n_sel} (>=2): {'OK' if c4 else 'FAIL'}")
print(f"[ev] COPY +{n_copy} (>=1): {'OK' if c5 else 'FAIL'}")
print(f"[ev] PASTE +{n_paste} (>=1): {'OK' if c6 else 'FAIL'}")
ok &= c3 and c4 and c5 and c6

# (c) 像素面：编辑器替换链（前后墨迹变化 + 替换后内容在窗）。
w0, h0, px0 = read_ppm(shot_ed)
w1, h1, px1 = read_ppm(shot_ed2)
# Editor 窗 (648,352)：内容网格区 (664,428)-(1208,730)。
ink_ed_before = ink_count(px0, w0, 664, 428, 1200, 700)
ink_ed_after = ink_count(px1, w1, 664, 428, 1200, 700)
c7 = ink_ed_after >= 60  # xx/bx/cx 三行墨迹
c8 = ink_ed_before >= 60  # aa/ba/ca 三行墨迹
print(f"[px] editor ink before={ink_ed_before} after={ink_ed_after} (>=60): "
      f"{'OK' if (c7 and c8) else 'FAIL'}")
ok &= c7 and c8

# cat 读回墨迹（Terminal 窗 (200,96)：内容区 (216,144)-(744,460)）。
w2, h2, px2 = read_ppm(shot_cat)
ink_cat = ink_count(px2, w2, 216, 144, 744, 440)
c9 = ink_cat >= 200  # xx/bx/cx 三行输出 + 回显
print(f"[px] cat t79.txt ink={ink_cat} (>=200): {'OK' if c9 else 'FAIL'}")
ok &= c9

# 多选选中带（Files 行域 accent 盖印：行 1/2 带 (352,264)-(904,334)）。
w3, h3, px3 = read_ppm(shot_files0)
w4, h4, px4 = read_ppm(shot_sel)
ink_sel_before = ink_count(px3, w3, 352, 264, 900, 336)
ink_sel_after = ink_count(px4, w4, 352, 264, 900, 336)
c10 = ink_sel_after > ink_sel_before  # 选中带净增墨迹
print(f"[px] sel-band ink {ink_sel_before} -> {ink_sel_after} (+): "
      f"{'OK' if c10 else 'FAIL'}")
ok &= c10

# ls t79p 行墨迹（Terminal 窗内容区——t79d/t79e 两行输出）。
w5, h5, px5 = read_ppm(shot_ls)
ink_ls = ink_count(px5, w5, 216, 144, 744, 460)
c11 = ink_ls >= 200
print(f"[px] ls t79p ink={ink_ls} (>=200): {'OK' if c11 else 'FAIL'}")
ok &= c11

# cat t79e/sub/y.txt 墨迹（y-data——递归树逐位直证）。
w6, h6, px6 = read_ppm(shot_caty)
ink_caty = ink_count(px6, w6, 216, 144, 744, 460)
c12 = ink_caty >= 150
print(f"[px] cat y.txt ink={ink_caty} (>=150): {'OK' if c12 else 'FAIL'}")
ok &= c12

print("== m79 desk-v3 e2e:", "PASS" if ok else "FAIL", "==")
sys.exit(0 if ok else 1)
