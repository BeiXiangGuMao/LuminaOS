#!/usr/bin/env bash
# 用户报障复现实录：ISO 手跑（QEMU 默认单核）→ SMP 族败 + 卡死定性
# 用法：bash scripts/diag-smp-deadlock.sh <smp数> <标签>
set -u
export PATH="$HOME/.cargo/bin:$PATH"
SMP="${1:-1}"          # 1 = 用户手跑谱型（默认单核）；2 = 官方域对照
TAG="${2:-uni}"
ISO=/home/z/lumina-build/artifacts/image/lumina-os-v0.52.0.iso
QR=/home/z/lumina-build/runtime/qemu-root/extracted
QEMU="$QR/usr/bin/qemu-system-x86_64"
export LD_LIBRARY_PATH="$QR/usr/lib/x86_64-linux-gnu:$QR/lib/x86_64-linux-gnu"
SER=/home/z/lumina-build/logs/diag-${TAG}-serial.log

SMPARG=()
[ "$SMP" != "default" ] && SMPARG=(-smp "$SMP")

echo "=== 域 ${TAG}：-smp ${SMP} @ $(date +%s) ==="
timeout 900 "$QEMU" -L "$QR/usr/share/seabios" -L "$QR/usr/share/qemu" \
  -cdrom "$ISO" -boot d -m 256M "${SMPARG[@]}" \
  -display none -no-reboot -serial stdio > "$SER" 2> "/home/z/lumina-build/logs/diag-${TAG}-stderr.log"
rc=$?
echo "=== 域 ${TAG} rc=$rc @ $(date +%s) ==="
echo "--- smp 域行 ---"
strings "$SER" | grep -aE "smp:|boot: desktop|LUMINA-(SELFTEST|EXIT|CENSUS|DESKTOP|BOOTPERF|RUNTIME)" | head -20
echo "--- FAIL 行 ---"
strings "$SER" | grep -aE "\[FAIL\]" | sed 's/^\s*//' | head -20
echo "--- 尾部 8 行 ---"
strings "$SER" | tail -8 | sed 's/^\s*//'
