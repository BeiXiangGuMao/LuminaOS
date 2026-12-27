#!/bin/bash
# M82 笔1 排障：-d guest_errors 实测（QEMU 设备侧自陈读值）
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
LOG=$BR/logs/vgpu-guest-errors.log
SER=$BR/logs/vgpu-repro-serial.log

rm -f "$LOG" "$SER"
timeout 105 "$QEMU" \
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
  -d guest_errors -D "$LOG" > "$SER" 2>&1
echo "=== QEMU 退出码 $? ==="
echo "=== 串口 vgpu 证据 ==="
grep -ao "LUMINA-VGPU-EARLY[^\"]\{0,40\}\|vgpu: [^\"]\{0,50\}\|vgpu dump:[^\"]\{0,56\}\|LUMINA-T245-[A-Z0-9]\{1,4\}[^\"]\{0,50\}" "$SER" | head -20
echo "=== QEMU guest_errors ==="
cat "$LOG" 2>/dev/null | head -30
