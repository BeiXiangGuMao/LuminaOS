#!/usr/bin/env python3
"""M81 六车道批桌面 e2e 验证：网络命令（ping 网关 ICMP 回声 + ifconfig
e1k0 四元）+ 编辑器 v5（Ctrl+Y redo + Ctrl+G goto 行域跳转）+ 文件管理器
v5（目录源拖放递归搬移 + Ask 覆盖确认通道〔"overwrite <name>? y/n"〕）。

用法: python3 m81_desk_v5_verify.py <kernel.bin> <initrd串> \
        <seabios> <qemudata> <qemu-bin> <disk.img> <out-log>

验证链（单引导——持久化域由 ISO boot-test + t239-t244 自检承载）:
  ① boot: DESKCON-READY + DESKFS-MOUNT ready=1 + FASTBOOT-SERVICES-UP
     （证据基线快照 = 自检域证据行计数——e2e 判据用增量面）;
  ② Dock slot0 → Terminal 开;
  ③ 网络命令链: `ping`（LUMINA-PING gw=10.0.2.2 ok=1 证据行 + 回显
     墨迹）+ `ifconfig`（e1k0 mac/ip/gw/link 四元回显墨迹）;
  ④ 编辑器 v5 redo 链: edit t81.txt → 键入 "abc" → Ctrl+Z ×2（回滚至
     "a"）→ **Ctrl+Y 前滚**〔LUMINA-DESKED-REDO——"a"→"ab"〕→ Ctrl+S
     → Esc 关窗;
  ⑤ 编辑器 v5 goto 链: edit t81g.txt → 四行（l1/l2/l3/l4）→ Ctrl+S
     → Esc → 重开 edit t81g.txt → **Ctrl+G → "3" → Enter**〔LUMINA-
     DESKED-GOTO row=3——光标迁行 3 行首 + 视口跟随〕→ Esc 关窗;
  ⑥ 树制备: mkdir t81d/t81sub/t81e + t81sub/x.txt（"subfile"）+
     t81y.txt（"newy"）+ t81e/t81y.txt（"oldy"——Ask 目标占用）;
  ⑦ 目录拖放: Files 窗按压 t81sub 行（字典序行 4）→ 拖 40px（≥10px
     阈值激活）→ 释放于 t81d 行〔LUMINA-DESKFS-DROP ok=1——目录源
     递归搬移〕;
  ⑧ Ask 覆盖确认: 按压 t81y.txt 行（行 5）→ 拖 80px → 释放于 t81e
     行 → **Ask 态显形**〔"overwrite t81y.txt?  y/n" accent 行〕→ 键
     'y'〔LUMINA-DESKFS-OVR op=y ok=1——force 覆写 + DROP ok=1〕;
  ⑨ Terminal 复顶: ls t81d（t81sub 墨迹）+ cat t81d/t81sub/x.txt
     （"subfile" 墨迹——目录递归搬移逐位直证）+ cat t81e/t81y.txt
     （"newy" 墨迹——Ask-y 覆写直证）。
"""
import os
import socket as socketmod
import subprocess
import sys
import time

kernel, initrd, seabios, qemudata, qemu, diskimg, outlog = sys.argv[1:8]
sock = "/tmp/m81-loop-qmp.sock"
shot_ping = "/tmp/m81-ping.ppm"
shot_ifcfg = "/tmp/m81-ifcfg.ppm"
shot_redo = "/tmp/m81-redo.ppm"
shot_goto = "/tmp/m81-goto.ppm"
shot_files0 = "/tmp/m81-files0.ppm"
shot_ask = "/tmp/m81-ask.ppm"
shot_ls = "/tmp/m81-ls.ppm"
shot_cat1 = "/tmp/m81-cat1.ppm"
shot_cat2 = "/tmp/m81-cat2.ppm"
# LFS1 数据盘：全零 1 MiB 重建（与 S8 拓扑同谱——首挂格式化路径）。
with open(diskimg, "wb") as f:
    f.write(b"\x00" * (1024 * 1024))
for f in (sock, shot_ping, shot_ifcfg, shot_redo, shot_goto, shot_files0,
          shot_ask, shot_ls, shot_cat1, shot_cat2):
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
    # M81-NET：e1000 → slirp（S8 n1 同谱——ping 网关 10.0.2.2 承载域）。
    "-device", "e1000,netdev=n1,mac=52:54:00:ab:cd:e1",
    "-netdev", "user,id=n1",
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
    # DROP 证据行 = `LUMINA-DESKFS-DROP n=<k> ok=<0|1>`——ok=1 成功族
    # 行级判读（M80 同谱）。
    n = 0
    try:
        with open(path, "rb") as f:
            for line in f.read().decode("utf-8", "replace").splitlines():
                if line.startswith("LUMINA-DESKFS-DROP") and line.endswith("ok=1"):
                    n += 1
    except FileNotFoundError:
        pass
    return n


def serial_ovr_yes_count(path):
    # OVR 证据行 = `LUMINA-DESKFS-OVR op=<a|y|n> ok=<0|1> n=<k>`——
    # op=y ok=1（force 覆写成功族）行级判读。
    n = 0
    try:
        with open(path, "rb") as f:
            for line in f.read().decode("utf-8", "replace").splitlines():
                if line.startswith("LUMINA-DESKFS-OVR op=y") and (
                    " ok=1" in line
                ):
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
    base_ping = serial_count(outlog, "LUMINA-PING gw=10.0.2.2 ok=1")
    base_redo = serial_count(outlog, "LUMINA-DESKED-REDO")
    base_goto = serial_count(outlog, "LUMINA-DESKED-GOTO")
    base_save = serial_count(outlog, "LUMINA-DESKED-SAVE")
    base_drop = serial_drop_ok_count(outlog)
    base_ovr = serial_ovr_yes_count(outlog)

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

    # ---- ② 网络命令链（ping → ifconfig） ----
    # ping 双发：首拍暖 ARP（命令域单拍无重试——首拍网关 MAC 未解析
    # 时 ok=0 属预期；第二拍命中 ok=1）。
    type_line("ping")
    time.sleep(2.5)
    type_line("ping")
    time.sleep(2.0)
    dump(shot_ping)  # ping 回显（icmp 网关回声行）
    type_line("ifconfig")
    time.sleep(1.6)
    dump(shot_ifcfg)  # e1k0 mac/ip/gw/link 四元回显

    # ---- ③ 编辑器 v5 redo 链（edit t81.txt → abc → Ctrl+Z×2 → Ctrl+Y） ----
    type_line("edit t81.txt")
    time.sleep(1.6)
    for k in ["a", "b", "c"]:
        keys([k])
        time.sleep(0.2)
    time.sleep(0.6)
    for _ in range(2):
        keys(["ctrl", "z"])  # Ctrl+Z → 撤销 ×2（"abc" → "a"）
        time.sleep(0.7)
    keys(["ctrl", "y"])  # Ctrl+Y → redo 前滚（"a" → "ab"）
    time.sleep(0.9)
    dump(shot_redo)  # redo 后（"ab" + 行号栏 + L1/1 指示）
    keys(["ctrl", "s"])
    time.sleep(1.2)
    keys(["esc"])
    time.sleep(1.2)

    # ---- ④ 编辑器 v5 goto 链（四行 → Ctrl+G → "3" → Enter） ----
    type_line("edit t81g.txt")
    time.sleep(1.6)
    for ln in ("l1", "l2", "l3", "l4"):
        for ch in ln:
            keys([ch])
            time.sleep(0.15)
        keys(["ret"])  # 编辑态 Enter = 分行
        time.sleep(0.25)
    time.sleep(0.6)
    keys(["ctrl", "s"])
    time.sleep(1.2)
    keys(["esc"])
    time.sleep(1.0)
    type_line("edit t81g.txt")  # 重开（装载四行缓冲）
    time.sleep(1.6)
    keys(["ctrl", "g"])  # Ctrl+G → goto 域（底注行编辑）
    time.sleep(0.6)
    keys(["3"])
    time.sleep(0.3)
    keys(["ret"])  # 跳转拍（GOTO row=3——光标迁行 3 行首 + 视口跟随）
    time.sleep(1.0)
    dump(shot_goto)  # goto 后（行位指示 L3/4 墨迹）
    keys(["esc"])
    time.sleep(0.5)
    keys(["esc"])
    time.sleep(1.2)

    # ---- ⑤ 树制备（t81d/t81sub/t81e + x.txt/t81y.txt 两域） ----
    type_line("mkdir t81d")
    type_line("mkdir t81sub")
    type_line("edit t81sub/x.txt")
    for k in ["s", "u", "b", "f", "i", "l", "e"]:
        keys([k])
        time.sleep(0.15)
    time.sleep(0.4)
    keys(["ctrl", "s"])
    time.sleep(1.0)
    keys(["esc"])
    time.sleep(1.0)
    type_line("edit t81y.txt")
    for k in ["n", "e", "w", "y"]:
        keys([k])
        time.sleep(0.15)
    time.sleep(0.4)
    keys(["ctrl", "s"])
    time.sleep(1.0)
    keys(["esc"])
    time.sleep(1.0)
    type_line("mkdir t81e")
    type_line("edit t81e/t81y.txt")
    for k in ["o", "l", "d", "y"]:
        keys([k])
        time.sleep(0.15)
    time.sleep(0.4)
    keys(["ctrl", "s"])
    time.sleep(1.0)
    keys(["esc"])
    time.sleep(1.0)

    # ---- ⑥ Files 窗：目录拖放 + Ask 覆盖确认 ----
    # 光标现位 slot0 (744,1028) → slot1 图标心 (840,1028)。
    rel(96, 0)
    time.sleep(1.0)
    btn(True)
    time.sleep(0.18)
    btn(False)
    time.sleep(1.8)
    dump(shot_files0)  # 根清单（字典序行 0-5）
    # 根清单字典序：行 0 t81.txt / 1 t81d / 2 t81e / 3 t81g.txt /
    #   4 t81sub / 5 t81y.txt。行 i 心 = (612, 274 + i*20)。
    # ⑥-a 目录拖放：行 4（t81sub）→ 拖 60px → 释放于行 1（t81d）。
    rel(-228, -674)  # (840,1028) → (612,354) = 行 4
    time.sleep(0.6)
    btn(True)
    time.sleep(0.4)
    rel(0, -60)  # → (612,294) = 行 1（曼哈顿 60 ≥ 10 → 激活）
    time.sleep(0.8)
    btn(False)  # 释放 → 目录源递归搬移（DROP ok=1）
    time.sleep(2.2)
    # ⑥-b Ask 覆盖：①-a 拖放后根清单 6→5 项（t81sub 已移入 t81d）
    # ——t81y.txt 现居行 4（心 612,354）。光标现位 (612,294)（t81d
    # 行心释放位）→ 下移 60px 至行 4 → 拖 40px → 释放于行 2（t81e）。
    rel(0, 60)  # → (612,354) = 行 4（t81y.txt 新位）
    time.sleep(0.6)
    btn(True)
    time.sleep(0.4)
    rel(0, -40)  # → (612,314) = 行 2（曼哈顿 40 ≥ 10 → 激活）
    time.sleep(0.8)
    btn(False)  # 释放 → 目标名占用 → Ask 态（overwrite t81y.txt? y/n）
    time.sleep(1.6)
    dump(shot_ask)  # Ask 态（accent 亮谱覆盖确认行墨迹）
    keys(["y"])  # y 拍 → force 覆写（OVR op=y ok=1 + DROP ok=1）
    time.sleep(2.0)

    # ---- ⑦ Terminal 复顶：ls t81d + cat 双读回（clear 清屏后输出独立可判） ----
    # 光标现位 (612,314) → slot0 图标心 (744,1028)。
    rel(132, 714)
    time.sleep(1.0)
    btn(True)
    time.sleep(0.18)
    btn(False)
    time.sleep(1.5)
    type_line("clear")
    time.sleep(0.8)
    type_line("ls t81d")
    time.sleep(1.6)
    dump(shot_ls)
    type_line("clear")
    time.sleep(0.8)
    type_line("cat t81d/t81sub/x.txt")
    time.sleep(1.6)
    dump(shot_cat1)
    type_line("clear")
    time.sleep(0.8)
    type_line("cat t81e/t81y.txt")
    time.sleep(1.6)
    dump(shot_cat2)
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

# (a) 串口证据增量（网络域 M81-NET）。
n_ping = serial_count(outlog, "LUMINA-PING gw=10.0.2.2 ok=1") - base_ping
c1 = n_ping >= 1
print(f"[ev] PING ok=1 +{n_ping} (>=1): {'OK' if c1 else 'FAIL'}")
ok &= c1

# (b) 串口证据增量（编辑器 v5——redo/goto）。
n_redo = serial_count(outlog, "LUMINA-DESKED-REDO") - base_redo
n_goto = serial_count(outlog, "LUMINA-DESKED-GOTO") - base_goto
n_save = serial_count(outlog, "LUMINA-DESKED-SAVE") - base_save
c2 = n_redo >= 1
c3 = n_goto >= 1
c4 = n_save >= 4  # t81 + t81g + x.txt + t81y + t81e/t81y（≥4）
print(f"[ev] REDO +{n_redo} (>=1): {'OK' if c2 else 'FAIL'}")
print(f"[ev] GOTO +{n_goto} (>=1): {'OK' if c3 else 'FAIL'}")
print(f"[ev] SAVE +{n_save} (>=4): {'OK' if c4 else 'FAIL'}")
ok &= c2 and c3 and c4

# (c) 串口证据增量（文件管理器 v5——目录拖放/Ask 通道）。
n_drop = serial_drop_ok_count(outlog) - base_drop
n_ovr = serial_ovr_yes_count(outlog) - base_ovr
c5 = n_drop >= 2  # 目录拖放 + Ask-y 覆写
c6 = n_ovr >= 1
print(f"[ev] DROP ok=1 +{n_drop} (>=2): {'OK' if c5 else 'FAIL'}")
print(f"[ev] OVR op=y ok=1 +{n_ovr} (>=1): {'OK' if c6 else 'FAIL'}")
ok &= c5 and c6

# (d) 像素面：ping / ifconfig 回显（Terminal 内容区 (216,144)-(744,440)）。
w0, h0, px0 = read_ppm(shot_ping)
ink_ping = ink_count(px0, w0, 216, 144, 744, 440)
c7 = ink_ping >= 90  # ping 命令回显 + icmp 网关回声行
print(f"[px] ping-echo ink={ink_ping} (>=90): {'OK' if c7 else 'FAIL'}")
ok &= c7
w1, h1, px1 = read_ppm(shot_ifcfg)
ink_ifcfg = ink_count(px1, w1, 216, 144, 744, 440)
c8 = ink_ifcfg >= 80  # e1k0 四元回显两行 + 命令回显
print(f"[px] ifconfig ink={ink_ifcfg} (>=80): {'OK' if c8 else 'FAIL'}")
ok &= c8

# (e) 像素面：编辑器 redo 后（"ab" + 行号栏）+ goto 后（L3/4 行位指示）。
w2, h2, px2 = read_ppm(shot_redo)
ink_redo = ink_count(px2, w2, 664, 428, 1200, 700)
c9 = ink_redo >= 20  # "ab" 文本 + 行号栏 + 头行墨迹
print(f"[px] editor-redo ink={ink_redo} (>=20): {'OK' if c9 else 'FAIL'}")
ok &= c9
w3, h3, px3 = read_ppm(shot_goto)
ink_goto = ink_count(px3, w3, 664, 380, 1200, 700)
c10 = ink_goto >= 40  # 四行 l1-l4 + L3/4 行位指示 + goto 域底注退役后
print(f"[px] editor-goto ink={ink_goto} (>=40): {'OK' if c10 else 'FAIL'}")
ok &= c10

# (f) 像素面：Ask 态覆盖确认行（Files 底注域 accent 亮谱——
#     "overwrite t81y.txt?  y/n"。Files 窗 y=160：底注行 =
#     cy+ch-18 = 160+48+336-18 = 526——文本带 (40,518)-(904,550)）。
w4, h4, px4 = read_ppm(shot_ask)
ink_ask = ink_count(px4, w4, 40, 518, 904, 550)
c11 = ink_ask >= 30  # accent 亮谱确认行（"overwrite t81y.txt?  y/n"）
print(f"[px] ask-line ink={ink_ask} (>=30): {'OK' if c11 else 'FAIL'}")
ok &= c11

# (g) 像素面：ls t81d + cat 双读回墨迹（Terminal 内容区）。
w5, h5, px5 = read_ppm(shot_ls)
ink_ls = ink_count(px5, w5, 216, 144, 744, 460)
c12 = ink_ls >= 60  # t81sub 行 + 回显
print(f"[px] ls t81d ink={ink_ls} (>=60): {'OK' if c12 else 'FAIL'}")
ok &= c12
w6, h6, px6 = read_ppm(shot_cat1)
ink_cat1 = ink_count(px6, w6, 216, 144, 744, 440)
c13 = ink_cat1 >= 60  # "subfile" 行输出 + 回显
print(f"[px] cat x.txt ink={ink_cat1} (>=60): {'OK' if c13 else 'FAIL'}")
ok &= c13
w7, h7, px7 = read_ppm(shot_cat2)
ink_cat2 = ink_count(px7, w7, 216, 144, 744, 440)
c14 = ink_cat2 >= 55  # "newy" 行输出 + 回显（Ask-y 覆写直证）
print(f"[px] cat t81y.txt ink={ink_cat2} (>=55): {'OK' if c14 else 'FAIL'}")
ok &= c14

print("== m81 desk-v5 e2e:", "PASS" if ok else "FAIL", "==")
sys.exit(0 if ok else 1)
