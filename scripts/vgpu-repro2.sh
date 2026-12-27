#!/bin/bash
# M82 笔1 排障轮2：QEMU trace 全谱取证（设备读到的 ss 五元 + 命令流）
set -u
BR=/home/z/lumina-build
WS=/home/z/my-project
QEMU=$BR/runtime/qemu-root/extracted/usr/bin/qemu-system-x86_64
export QEMU_MODULE_DIR=$BR/runtime/qemu-root/extracted/usr/lib/x86_64-linux-gnu/qemu
export LD_LIBRARY_PATH=$BR/runtime/qemu-root/extracted/usr/lib/x86_64-linux-gnu
SEABIOS=$BR/runtime/qemu-root/extracted/usr/share/seabios
QBIOS=$BR/runtime/qemu-root/extracted/usr/share/qemu
KBIN=$BR/target/x86_64-unknown-none/release/lumina-kernel.bin
INITRD="$BR/runtime/busybox/busybox,$WS/artifacts/musl/busybox-dynamic,$WS/artifacts/musl/ld-musl-x86_64.so.1,$WS/artifacts/fonts/DejaVuSansMono.ttf"
TRACE=$BR/logs/vgpu-trace.log
SER=$BR/logs/vgpu-repro2-serial.log

rm -f "$TRACE" "$SER"
timeout 100 "$QEMU" \
  -L "$SEABIOS" -L "$QBIOS" \
  -kernel "$KBIN" -initrd "$INITRD" \
  -m 256M -cpu qemu64,+tsc-deadline -smp 2 \
  -display none -no-reboot -serial stdio \
  -device isa-debug-exit,iobase=0xf4,iosize=0x04 \
  -device virtio-net-pci,netdev=n0,disable-legacy=on \
  -netdev user,id=n0 \
  -device e1000,netdev=n1,mac=52:54:00:ab:cd:e1 \
  -netdev user,id=n1 \
  -device virtio-gpu-pci,xres=1920,yres=1080,disable-legacy=on \
  -trace enable=virtio_* -D "$TRACE" > "$SER" 2>&1
echo "=== QEMU 退出码 $? ==="
echo "=== 串口 vgpu 证据 ==="
grep -ao "LUMINA-VGPU-EARLY[^\"]\{0,36\}\|vgpu dump:[^\"]\{0,56\}" "$SER" | head -8
echo "=== trace virtio_gpu 命令流 ==="
grep -a virtio_gpu "$TRACE" | head -25
