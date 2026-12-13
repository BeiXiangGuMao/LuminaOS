#!/usr/bin/env bash
# M67 ISO boot-test 分域长轮转（30 轮上限，域绿即收口）
# 用法：LUMINA_ISO_BT_DOMAIN=bios bash scripts/m67_iso_loop.sh
export PATH="$HOME/.cargo/bin:$PATH"
cd /home/z/my-project
for i in $(seq 1 30); do
  echo "=== iso-bt 轮 $i @ $(date +%s) ==="
  LUMINA_ISO_BT_DOMAIN="${LUMINA_ISO_BT_DOMAIN:-bios}" cargo run -q -p xtask -- iso --boot-test
  rc=$?
  echo "=== iso-bt 轮 $i rc=$rc ==="
  [ $rc -eq 0 ] && break
done
