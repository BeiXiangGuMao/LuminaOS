#!/usr/bin/env bash
# smoke-run.sh —— 冒烟参数化壳（M65 通用化续批：取代每里程碑 smoke-mXX-once.sh
# 复制件——单文件承载全里程碑口径）。
#
# 职责：cargo run -p xtask -- smoke 的一次会话封装——标签化日志落位 +
# serial-arc 归档索引回显 + 归因分级提取（ROTATION-POOL/NEW-FAIL/BOOT-CRASH
# 机判分级零人工判读）。
#
# 用法：
#   sh scripts/smoke-run.sh --label m65              # 单轮（run1）
#   sh scripts/smoke-run.sh --label m65 --round 2    # 指定轮次
#   sh scripts/smoke-run.sh --label m65 --rounds 3   # 连跑三轮（轮转实录域）
#   sh scripts/smoke-run.sh --label m65 --full-serial  # 失败时全串口转储保留
set -eu

HERE="$(cd "$(dirname "$0")" && pwd)"
BUILD_ROOT="${LUMINA_BUILD_ROOT:-$(cd "$HERE/../.." && pwd)/lumina-build}"
LOGS="$BUILD_ROOT/logs"
export PATH="$HOME/.cargo/bin:$PATH"

LABEL="m"
ROUND=""
ROUNDS=1
FULL_SERIAL=""
while [ $# -gt 0 ]; do
  case "$1" in
    --label) LABEL="$2"; shift 2 ;;
    --round) ROUND="$2"; shift 2 ;;
    --rounds) ROUNDS="$2"; shift 2 ;;
    --full-serial) FULL_SERIAL="1"; shift ;;
    *) echo "未知参数：$1（可用 --label / --round / --rounds / --full-serial）"; exit 2 ;;
  esac
done
mkdir -p "$LOGS"

START="${ROUND:-1}"
END=$((START + ROUNDS - 1))
rc_final=0
for r in $(seq "$START" "$END"); do
  LOG="$LOGS/smoke-$LABEL-run$r.log"
  echo "=== smoke $LABEL run$r → $LOG ==="
  set +e
  (cd "$HERE/.." && cargo run -q -p xtask -- smoke) > "$LOG" 2>&1
  rc=$?
  set -e
  # 归因分级提取（serial-arc 最后一行索引——机判零人工）
  ARC_LINE="$(tail -n 1 "$LOGS/serial-arc.txt" 2>/dev/null || true)"
  GRADE="$(printf '%s' "$ARC_LINE" | sed -n 's/.*grade=\([^(]*\).*/\1/p')"
  echo "--- run$r exit=$rc grade=${GRADE:-未知} ---"
  grep -E "^\[S8-smoke\] 归因分级" "$LOG" | tail -1 || true
  if [ "$rc" -ne 0 ] && [ -n "$FULL_SERIAL" ]; then
    echo "--- run$r 失败串口保留：$LOGS/S8-serial-fail.log ---"
  fi
  [ "$rc" -eq 0 ] || rc_final=$rc
done
echo "=== smoke-run DONE（final exit=$rc_final——退出码 33 = 冒烟全绿） ==="
exit "$rc_final"
