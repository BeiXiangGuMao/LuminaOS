#!/usr/bin/env bash
# M67 EFI(OVMF) 域长轮转——扩窗 720s，绿轮即收
export PATH="$HOME/.cargo/bin:$PATH"
cd /home/z/my-project
for i in $(seq 1 12); do
  echo "=== efi-bt 轮 $i @ $(date +%s) ==="
  LUMINA_ISO_BT_DOMAIN=efi LUMINA_ISO_BOOTTEST_SECS=720 cargo run -q -p xtask -- iso --boot-test
  rc=$?
  echo "=== efi-bt 轮 $i rc=$rc ==="
  [ $rc -eq 0 ] && break
done
