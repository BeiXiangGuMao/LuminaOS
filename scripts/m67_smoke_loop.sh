#!/usr/bin/env bash
# M67 smoke 三轮轮转（MB2 内核 S8 域实录）
export PATH="$HOME/.cargo/bin:$PATH"
cd /home/z/my-project
for i in 1 2 3; do
  echo "=== smoke 轮 $i @ $(date +%s) ==="
  cargo run -q -p xtask -- smoke
  rc=$?
  echo "=== smoke 轮 $i rc=$rc ==="
  [ $rc -eq 0 ] && break
done
