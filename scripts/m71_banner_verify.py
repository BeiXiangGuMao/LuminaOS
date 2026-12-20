#!/usr/bin/env python3
"""M71 fail-visible 横幅验证：-vga none 强制三车道整拒 → 横幅车道在环。

谱型：无任何 VGA 设备（无 stdvga 1234:1111 / 无 vmware 15ad:0405 /
MB1 -kernel 域无 MB2 tag）→ bring_up_chain None →
display_fail_banner("fastboot") 横幅车道：
  ① LUMINA-FB-BANNER 串口证据行在场；
  ② banner_draw_mb2 无 MB2 上下文静默退位（无 panic）；
  ③ banner_draw_vga 0xB8000 直写（VGA 缺位域 = RAM 写无风险）；
  ④ 内核继续引导不挂死（fastboot 服务谱 + BEAT 心跳）。
"""
import os, subprocess, sys, time

kernel = "/home/z/lumina-build/target/x86_64-unknown-none/release/lumina-kernel.bin"
initrd = ("/home/z/lumina-build/runtime/busybox/busybox,"
          "/home/z/my-project/artifacts/musl/busybox-dynamic,"
          "/home/z/my-project/artifacts/musl/ld-musl-x86_64.so.1,"
          "/home/z/my-project/artifacts/fonts/DejaVuSansMono.ttf")
seabios = "/home/z/lumina-build/runtime/qemu-root/extracted/usr/share/seabios"
qemudata = "/home/z/lumina-build/runtime/qemu-root/extracted/usr/share/qemu"
qemu = "/home/z/lumina-build/runtime/qemu-root/extracted/usr/bin/qemu-system-x86_64"
outlog = "/tmp/m71-banner-verify.log"

cmd = [qemu, "-L", seabios, "-L", qemudata,
       "-kernel", kernel, "-initrd", initrd, "-append", "desktop fastboot",
       "-m", "256M", "-cpu", "qemu64,+tsc-deadline", "-smp", "2",
       "-vga", "none",
       "-serial", "file:" + outlog,
       "-device", "isa-debug-exit,iobase=0xf4,iosize=0x04",
       "-no-reboot", "-monitor", "none", "-display", "none"]
env = dict(os.environ)
env["LD_LIBRARY_PATH"] = os.path.dirname(qemu) + "/../lib/x86_64-linux-gnu"
proc = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env=env)
time.sleep(25)
proc.kill()
proc.wait()

log = open(outlog, "rb").read().decode("utf-8", "replace")
ok = True
for needle, name in [
    ("LUMINA-FB-BANNER phase=fastboot", "banner serial evidence"),
    ("LUMINA-FASTBOOT-FB bringup=FAIL", "fastboot fail-visible line"),
    ("LUMINA-BOOTPERF", "bootperf continues"),
    ("LUMINA-DESKTOP-BEAT", "desktop beat alive"),
]:
    hit = needle in log
    print(f"[serial] {name}: {'OK' if hit else 'MISS'}")
    ok &= hit
print("VERDICT:", "PASS" if ok else "FAIL")
sys.exit(0 if ok else 1)
