#!/usr/bin/env bash
# m84_iso_domain_compare.sh —— ISO 域基线对照（排障批④）
# 复刻 xtask iso_boot_test 的 QEMU 谱（BIOS：-boot d + 串口键入 lumina；
# EFI：-bios OVMF 单件 + grub 自启），对给定 ISO 抓取全谱串口 →
# 输出 [FAIL] 名单与 SELFTEST 行。
# 用法：bash scripts/m84_iso_domain_compare.sh <iso> <out.log> [bios|efi]
set -u
ISO="$1"
OUT="$2"
DOMAIN="${3:-bios}"
QEMU=~/bin/qemu-system-x86_64
BIOSS="-L /home/z/lumina-build/runtime/qemu-root/extracted/usr/share/seabios -L /home/z/lumina-build/runtime/qemu-root/extracted/usr/share/qemu"
RUN=/home/z/lumina-build/runtime
FW=""
BOOTARGS="-boot d"
SERIALIN=( sleep 8; printf 'lumina\n'; sleep 400 )
if [ "$DOMAIN" = efi ]; then
  FW="-bios /home/z/lumina-build/runtime/iso-closure/extracted/usr/share/ovmf/OVMF.fd"
  BOOTARGS=""
fi
export QEMU_MODULE_DIR=/home/z/lumina-build/runtime/qemu-root/extracted/usr/lib/x86_64-linux-gnu/qemu
# 键入观察者（单管道域：菜单显形 → 键选经同一 stdin 进 QEMU）
# - EFI：GRUB「Fast Desktop」显形 → 下移+回车选 Full Self-Test（harness 同谱）
# - BIOS：ISOLINUX「boot:」显形 → 键入 lumina
(
  for i in $(seq 1 700); do
    if [ "$DOMAIN" = efi ]; then
      MATCH="Fast Desktop"; KEYS='\x1b[B\r'
    else
      MATCH="boot:"; KEYS='lumina\r'
    fi
    if rg -aq "$MATCH" "$OUT" 2>/dev/null; then
      printf "$KEYS"   # 1s 菜单窗竞速——命中即发零延迟（harness 同谱）
      break
    fi
    sleep 0.15
  done
  sleep 400
) | timeout 300 "$QEMU" $BIOSS $FW \
  -drive file="$ISO",format=raw,if=ide,index=0,media=cdrom,readonly=on $BOOTARGS \
  -drive file=$RUN/disk.img,format=raw,if=ide,index=1,media=disk \
  -drive file=$RUN/swap.img,format=raw,if=ide,index=2,media=disk \
  -device ich9-ahci,id=ahci0 \
  -drive file=$RUN/sata-test.img,format=raw,if=none,id=drvsata,media=disk \
  -device ide-hd,drive=drvsata,bus=ahci0.0,cyls=8192,heads=1,secs=1 \
  -drive file=$RUN/sata-test2.img,format=raw,if=none,id=drvsata2,media=disk \
  -device ide-hd,drive=drvsata2,bus=ahci0.1,cyls=8192,heads=1,secs=1 \
  -m 256M -cpu qemu64,+tsc-deadline -smp 2 -display none -no-reboot \
  -serial stdio \
  -device isa-debug-exit,iobase=0xf4,iosize=0x04 \
  -device virtio-net-pci,netdev=n0,disable-legacy=on -netdev user,id=n0 \
  -device e1000,netdev=n1,mac=52:54:00:ab:cd:e1 -netdev user,id=n1 \
  -device virtio-gpu-pci,xres=1920,yres=1080,disable-legacy=on \
  -device nec-usb-xhci,id=xhci0 \
  > "$OUT" 2>/tmp/iso-qemu-err.log
echo "=== [FAIL] 名单 ==="
grep -a "\[FAIL\]" "$OUT" | sort | uniq -c || true
echo "=== SELFTEST 行 ==="
grep -a "SELFTEST" "$OUT" | tail -2
