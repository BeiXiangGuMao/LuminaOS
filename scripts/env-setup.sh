#!/usr/bin/env bash
# env-setup.sh —— 开发环境一键复原（M59 三线批 DX 批次 → M65 通用化续批升格 → M66 七段升格 → M67 阿里云加速）
#
# 七段幂等流水（已在位域零动作快速跳过；段级自愈——media/iso 缺件自动回填）：
#   [auth]   凭据在位自检（/tmp/gh_token 缺位时自 .git/config 静默回装
#            ——零回显零外传，仅回装既有凭据；无凭据域可整批跳过）
#   [rust]   Rust 工具链（rust-toolchain.toml 锁定；镜像链自动换源 aliyun
#            →rsproxy→USTC→TUNA→官方 + LUMINA_RUST_MIRROR/--mirror 显式位；
#            cargo crates.io 阿里云 sparse 换源随行〔LUMINA_CARGO_MIRROR=official 退役〕）
#   [qemu]   QEMU 用户态闭包（apt 97 deb 闭包 + dpkg 解包 → lumina-build/
#            runtime/qemu-root；sources.list 自引导 + 阿里云换源
#            〔LUMINA_APT_MIRROR=official 退役〕+ 逐包超时重试）
#   [wrapper]qemu shim（~/bin/qemu-system-x86_64——LD_LIBRARY_PATH 就位
#            的手跑壳；xtask 三级 fallback 不依赖本段）
#   [media]  真件介质四件（busybox 静态获取〔阿里云 alpine 主源 + 官方 CDN
#            回落，BUSYBOX_MIRROR 覆盖位〕+ 动态链/解释器/矢量字体
#            在位核验——缺件 fail-visible 提示回填源）
#   [iso]    ISO 工具链（BIOS+UEFI 双域全谱完整性探针——缺件即
#            scripts/iso-closure.sh 用户态闭包自动回填〔xorriso +
#            ISOLINUX + grub EFI 三件套 + mtools + OVMF〕，xtask iso 随行）
#   [check]  cargo xtask doctor 七域预检（LUMINA-DOCTOR-OK 终判）
#
# 用法：
#   bash scripts/env-setup.sh                          # 全七段
#   bash scripts/env-setup.sh --only rust,qemu         # 段级选择
#   bash scripts/env-setup.sh --mirror ustc            # 镜像位（rust 段；rustup 域）
#   bash scripts/env-setup.sh --label m65              # 日志名标签
# 阿里云加速环境位（M67 续批——均缺省阿里云；official 退役官方域）：
#   LUMINA_RUST_MIRROR=aliyun|rsproxy|ustc|tuna|official   # rustup dist 域
#   LUMINA_CARGO_MIRROR=aliyun|official                    # crates.io sparse 域
#   LUMINA_APT_MIRROR=aliyun|official|<镜像根 URL>          # apt deb 域（qemu/iso 闭包共享）
#   BUSYBOX_MIRROR=<alpine 镜像根 URL>                      # alpine apk 域（缺省阿里云，回落官方 CDN）
# 随后：sh scripts/smoke-run.sh --label m65（cargo run -p xtask -- smoke
# 参数化壳；退出码 33 = 冒烟通过）。
set -uo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# 产物区与源码树分离：默认取克隆位置的同级 lumina-build（重定根布局随行
# 相对化——任意克隆位置可用；LUMINA_BUILD_ROOT 覆盖位保留）。
BUILD_ROOT="${LUMINA_BUILD_ROOT:-$(cd "$HERE/../.." && pwd)/lumina-build}"
LOGS="$BUILD_ROOT/logs"

# ---- 参数面（--only / --mirror / --label） ----
ONLY=""
LABEL="env"
while [ $# -gt 0 ]; do
  case "$1" in
    --only)   ONLY="$2"; shift 2 ;;
    --mirror) export LUMINA_RUST_MIRROR="$2"; shift 2 ;;
    --label)  LABEL="$2"; shift 2 ;;
    *) echo "未知参数：$1（可用 --only / --mirror / --label）"; exit 2 ;;
  esac
done

mkdir -p "$LOGS"
export PATH="$HOME/.cargo/bin:$PATH"
LOG_FILE="$LOGS/env-setup-$LABEL-$(date +%s).log"
exec > >(tee -a "$LOG_FILE") 2>&1
echo "=== env-setup（M66 通用化全量收口七段幂等流水）——日志 $LOG_FILE ==="

want() {
  # 段级选择判读（--only 缺省全要；段名 auth/rust/qemu/wrapper/media/iso/check）
  [ -z "$ONLY" ] && return 0
  case ",$ONLY," in
    *",$1,"*) return 0 ;;
    *) return 1 ;;
  esac
}

# ---- [auth] 凭据在位 ----
if want auth; then
  echo "=== [auth] 凭据在位自检 ==="
  if [ -s /tmp/gh_token ]; then
    echo "[skip] /tmp/gh_token 在位（长度 $(wc -c </tmp/gh_token)——内容零回显）"
  elif git -C "$HERE" config remote.origin.url 2>/dev/null | grep -q "x-access-token:"; then
    # 静默回装：git 远端 URL 内嵌凭据 → /tmp/gh_token（600；内容零回显）。
    url="$(git -C "$HERE" config remote.origin.url)"
    tok="${url#*x-access-token:}"
    tok="${tok%%@github.com*}"
    printf '%s' "$tok" > /tmp/gh_token
    chmod 600 /tmp/gh_token
    echo "[ok] /tmp/gh_token 静默回装（长度 ${#tok}——内容零回显）"
  else
    echo "[warn] 凭据缺位且远端无内嵌形态——推送域操作前手工就位 /tmp/gh_token"
  fi
fi

# ---- [rust] 工具链 ----
if want rust; then
  echo "=== [1/6] Rust 工具链 ==="
  if command -v rustc >/dev/null 2>&1 && rustc --version 2>/dev/null | grep -q "1.99.0"; then
    echo "[skip] rustc 1.99.0 已在位（$(rustc --version)）"
  else
    bash "$HERE/restore-rust.sh" || { echo "Rust 复原失败"; exit 1; }
  fi
  export PATH="$HOME/.cargo/bin:$PATH"
fi

# ---- [qemu] 用户态闭包 ----
if want qemu; then
  echo "=== [2/6] QEMU 用户态闭包 ==="
  QEMU_BIN="$BUILD_ROOT/runtime/qemu-root/extracted/usr/bin/qemu-system-x86_64"
  if [ -x "$QEMU_BIN" ] && "$QEMU_BIN" --version >/dev/null 2>&1; then
    echo "[skip] QEMU 已在位（$("$QEMU_BIN" --version 2>/dev/null | head -1)）"
  else
    bash "$HERE/rebuild-qemu-user.sh" || { echo "QEMU 复原失败"; exit 1; }
  fi
fi

# ---- [wrapper] qemu shim ----
if want wrapper; then
  echo "=== [3/6] qemu shim（~/bin 手跑壳） ==="
  QEMU_BIN="$BUILD_ROOT/runtime/qemu-root/extracted/usr/bin/qemu-system-x86_64"
  QLIB="$BUILD_ROOT/runtime/qemu-root/extracted/usr/lib/x86_64-linux-gnu:$BUILD_ROOT/runtime/qemu-root/extracted/lib/x86_64-linux-gnu"
  mkdir -p "$HOME/bin"
  SHIM="$HOME/bin/qemu-system-x86_64"
  if [ -x "$QEMU_BIN" ]; then
    printf '#!/bin/sh\nLD_LIBRARY_PATH="%s" exec "%s" "$@"\n' "$QLIB" "$QEMU_BIN" > "$SHIM"
    chmod +x "$SHIM"
    "$SHIM" --version >/dev/null 2>&1 && echo "[ok] shim 就位：$SHIM（$("$SHIM" --version 2>/dev/null | head -1)）" \
      || echo "[warn] shim 自检未过——xtask 三级 fallback 不依赖本段"
  else
    echo "[skip] QEMU 闭包缺位——先跑 qemu 段再复跑本段"
  fi
fi

# ---- [media] 真件介质四件 ----
if want media; then
  echo "=== [4/6] 真件介质 ==="
  BUSYBOX="$BUILD_ROOT/runtime/busybox/busybox"
  if [ -s "$BUSYBOX" ]; then
    echo "[skip] busybox 静态介质在位（$(wc -c <"$BUSYBOX") bytes）"
  else
    sh "$HERE/busybox-fetch.sh" || { echo "busybox 获取失败"; exit 1; }
  fi
  # 动态链/解释器/矢量字体（artifacts 库内介质——缺件 fail-visible 提示回填源）
  ARTIFACTS="$(cd "$HERE/.." && pwd)/artifacts"
  OK_MEDIA=1
  for f in "$ARTIFACTS/musl/busybox-dynamic" "$ARTIFACTS/musl/ld-musl-x86_64.so.1" "$ARTIFACTS/fonts/DejaVuSansMono.ttf"; do
    if [ -s "$f" ]; then
      echo "[ok] $(basename "$f") 在位（$(wc -c <"$f") bytes）"
    else
      echo "[FAIL] 介质缺位：$f（回填源：Alpine musl apk / DejaVu 字体包——artifacts 库随仓分发）"
      OK_MEDIA=0
    fi
  done
  [ "$OK_MEDIA" = "1" ] || { echo "真件介质缺件——回填后复跑"; exit 1; }
fi

# ---- [iso] ISO 工具链（M66 开工批 → M67 双固件升格——BIOS+UEFI 全谱） ----
if want iso; then
  echo "=== [5/6] ISO 工具链（完整性探针——BIOS+UEFI 双域全谱） ==="
  # M67 翻账：旧「任一工具在位即跳过」探针放过 grub-mkrescue 半残域
  # （实机揭雷——ISOLINUX/xorriso 全缺域链落 grub-mkrescue：normal.mod
  # 缺失 rescue 态 + 零 UEFI 引导件）。探针单一事实源委托 iso-closure
  # （全谱逐件判读，完整即幂等跳过，缺件即回填 xorriso+ISOLINUX+grub
  # EFI 三件套+mtools+OVMF）。
  bash "$HERE/iso-closure.sh" || { echo "ISO 工具链闭包复原失败"; exit 1; }
fi

# ---- [check] 环境预检 ----
if want check; then
  echo "=== [6/6] 环境预检（doctor 七域） ==="
  (cd "$(dirname "$HERE")" && cargo run -q -p xtask -- doctor) && echo "ENV-READY" || {
    echo "环境预检未全绿——按上方修复提示处理后复跑 sh scripts/env-setup.sh"
    exit 1
  }
fi

echo "=== DONE（日志 $LOG_FILE） ==="
