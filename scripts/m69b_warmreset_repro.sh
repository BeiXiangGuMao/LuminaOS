#!/usr/bin/env bash
# m69b_warmreset_repro.sh —— 温复位 .bss 残留复现/验证轮（M69b 批）
#
# 用户实机报障（VMware）：KERNEL-PANIC at main.rs:281:5 "kernel heap
# rebind failed"。根因假设：内核 = objcopy 裸映像 + MB1 kludge 头
# bss_end_addr=0（加载器不清 .bss）——实机温复位（三重故障/reset 后
# 软复位 RAM 保留）二次引导时 ALLOC.cursor 残留非零 → rebind 拒绝。
# QEMU 冷启恒零 RAM 故从未显形；本脚本用 QMP system_reset 在桌面常驻
# 域中途复位，复刻实机谱型：
#   轮 A（修复前内核）预期第二引导 = "kernel heap rebind failed" panic
#   轮 B（修复后内核）预期第二引导正常进桌面（BEAT 流恢复）
#
# 用法：bash scripts/m69b_warmreset_repro.sh <label>
set -u
LABEL="${1:-m69b}"
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/.." && pwd)"
BR="$(cd "$ROOT/.." && pwd)/lumina-build"
QEMU_BIN="$BR/runtime/qemu-root/extracted/usr/bin/qemu-system-x86_64"
QLIB="$BR/runtime/qemu-root/extracted/usr/lib/x86_64-linux-gnu:$BR/runtime/qemu-root/extracted/lib/x86_64-linux-gnu"
SEABIOS="$BR/runtime/qemu-root/extracted/usr/share/seabios"
QBIOS="$BR/runtime/qemu-root/extracted/usr/share/qemu"
KBIN="$BR/target/x86_64-unknown-none/release/lumina-kernel.bin"
INITRD="$BR/runtime/busybox/busybox,$ROOT/artifacts/musl/busybox-dynamic,$ROOT/artifacts/musl/ld-musl-x86_64.so.1,$ROOT/artifacts/fonts/DejaVuSansMono.ttf"
LOG="$BR/logs/warmreset-$LABEL-$(date +%s).log"
QMP_SOCK="/tmp/lumina-qmp-wr.sock"
RUN_SECS="${RUN_SECS:-7}"      # 复位前运行时长（fastboot 桌面 + 数拍 BEAT）
POST_SECS="${POST_SECS:-9}"    # 复位后观察时长
SMP="${SMP:-2}"                  # M69b 参数化：单核域实测位（-smp 1）
VGA="${VGA:-std}"               # M69b 参数化：显示车道（std=dispi 首道 / vmware=SVGA II）

[ -x "$QEMU_BIN" ] || { echo "QEMU 缺位：$QEMU_BIN"; exit 1; }
[ -s "$KBIN" ] || { echo "内核映像缺位：$KBIN"; exit 1; }
rm -f "$QMP_SOCK"

echo "=== warmreset repro [$LABEL] log=$LOG ==="
LD_LIBRARY_PATH="$QLIB" "$QEMU_BIN" \
  -L "$SEABIOS" -L "$QBIOS" \
  -kernel "$KBIN" -initrd "$INITRD" -append "desktop fastboot" \
  -m 256M -cpu qemu64,+tsc-deadline -smp "$SMP" -vga "$VGA" \
  -display none -serial file:"$LOG" \
  -qmp unix:"$QMP_SOCK",server,nowait &
QPID=$!

# 等 QMP socket 就位
for _ in $(seq 1 50); do [ -S "$QMP_SOCK" ] && break; sleep 0.2; done

# 复位前运行窗（桌面入场 + BEAT 数拍——ALLOC.cursor 早已非零）
sleep "$RUN_SECS"

python3 - "$QMP_SOCK" <<'EOF'
import json, socket, sys
s = socket.socket(socket.AF_UNIX)
s.connect(sys.argv[1])
f = s.makefile("rw")
f.readline()
def cmd(d):
    f.write(json.dumps(d) + "\n"); f.flush()
    while True:
        r = json.loads(f.readline())
        if "return" in r or "error" in r:
            return r
cmd({"execute": "qmp_capabilities"})
print("[qmp] system_reset →", cmd({"execute": "system_reset"}))
EOF

sleep "$POST_SECS"
kill -9 $QPID 2>/dev/null
wait $QPID 2>/dev/null

echo "=== 判读 ==="
BOOT_N=$(grep -ci "lumina os lumina-kernel" "$LOG")
VMSVGA_N=$(grep -c "LUMINA-FB-VMSVGA" "$LOG")
echo "vmsvga-lane=$VMSVGA_N"
PANIC_N=$(grep -c "KERNEL-PANIC" "$LOG")
REBIND_N=$(grep -c "kernel heap rebind failed" "$LOG")
BEAT_N=$(grep -c "LUMINA-DESKTOP-BEAT" "$LOG")
SELFTEST_ON=$(grep -c "LUMINA-FASTBOOT-ON" "$LOG")
echo "boot-count=$BOOT_N fastboot-on=$SELFTEST_ON panic=$PANIC_N rebind-panic=$REBIND_N beats=$BEAT_N"
if [ "$REBIND_N" -ge 1 ]; then
  echo ">>> 复现：第二引导撞 rebind panic（.bss 残留实锤）"
  grep -n -m2 -B1 -A1 "kernel heap rebind failed" "$LOG"
  exit 33
fi
if [ "$BOOT_N" -ge 2 ] && [ "$PANIC_N" -eq 0 ]; then
  echo ">>> 通过：二次引导干净进桌面（.bss 自清生效）"
  exit 0
fi
echo ">>> 谱型异常（boot=$BOOT_N panic=$PANIC_N）——人工判读 $LOG"
exit 1
