#!/usr/bin/env bash
# env-setup.sh —— 开发环境一键复原（M59 三线批 DX 批次）
#
# 三步编排（全幂等——已在位域零动作快速跳过）：
#   [1/4] Rust 工具链（rust-toolchain.toml 锁定 1.99.0；镜像链自动换源）
#   [2/4] QEMU 用户态闭包（apt 97 deb 下载 + dpkg 解包 → lumina-build/runtime）
#   [3/4] busybox 静态介质（Alpine busybox-static 一次性获取）
#   [4/4] cargo xtask doctor 六域预检（LUMINA-DOCTOR-OK 终判）
#
# 用法：bash scripts/env-setup.sh（须 bash——BASH_SOURCE 取脚本位）；随后
# cargo run -p xtask -- smoke（退出码 33 = 冒烟通过）。
set -uo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# 产物区与源码树分离：默认取克隆位置的同级 lumina-build（重定根布局随行
# 相对化——任意克隆位置可用；LUMINA_BUILD_ROOT 覆盖位保留）。
BUILD_ROOT="${LUMINA_BUILD_ROOT:-$(cd "$HERE/../.." && pwd)/lumina-build}"

echo "=== [1/4] Rust 工具链 ==="
if command -v rustc >/dev/null 2>&1 && rustc --version 2>/dev/null | grep -q "1.99.0"; then
  echo "[skip] rustc 1.99.0 已在位（$(rustc --version)）"
else
  bash "$HERE/restore-rust.sh" || { echo "Rust 复原失败"; exit 1; }
fi
export PATH="$HOME/.cargo/bin:$PATH"

echo "=== [2/4] QEMU 用户态闭包 ==="
QEMU_BIN="$BUILD_ROOT/runtime/qemu-root/extracted/usr/bin/qemu-system-x86_64"
if [ -x "$QEMU_BIN" ] && "$QEMU_BIN" --version >/dev/null 2>&1; then
  echo "[skip] QEMU 已在位（$("$QEMU_BIN" --version 2>/dev/null | head -1)）"
else
  bash "$HERE/rebuild-qemu-user.sh" || { echo "QEMU 复原失败"; exit 1; }
fi

echo "=== [3/4] busybox 静态介质 ==="
BUSYBOX="$BUILD_ROOT/runtime/busybox/busybox"
if [ -s "$BUSYBOX" ]; then
  echo "[skip] busybox 已在位（$(wc -c <"$BUSYBOX") bytes）"
else
  sh "$HERE/busybox-fetch.sh" || { echo "busybox 获取失败"; exit 1; }
fi

echo "=== [4/4] 环境预检（doctor） ==="
(cd "$(dirname "$HERE")" && cargo run -q -p xtask -- doctor) && echo "ENV-READY" || {
  echo "环境预检未全绿——按上方修复提示处理后复跑 sh scripts/env-setup.sh"
  exit 1
}
