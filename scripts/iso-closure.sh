#!/usr/bin/env bash
# iso-closure.sh —— ISO 工具链用户态闭包（M66 开工批 → M67 双固件升格）
#
# 无 root 域 BIOS+UEFI 引导件全谱一次性复原：apt 闭包下载 + dpkg -x 解包 →
# lumina-build/runtime/iso-closure/extracted（与 rebuild-qemu-user.sh QEMU
# 闭包同谱——用户态 apt 目录覆盖 + 逐包超时重试 + 产物区源码树外）。
# M67 装载面：xorriso + isolinux + syslinux-common（BIOS ISOLINUX 域）
# + grub-common/grub-pc-bin/grub-efi-amd64-bin（grub-mkimage x86_64-efi
# UEFI 域）+ mtools（efiboot.img FAT ESP）+ ovmf（boot-test UEFI 域固件）。
# xtask iso 自动发现本闭包（LUMINA_ISO_CLOSURE 显式覆盖位随行）；
# env-setup [iso] 段直接调用本件（完整即幂等跳过——单一事实源探针）。
#
# 用法：bash scripts/iso-closure.sh                       # BIOS+UEFI 全谱
set -uo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BUILD_ROOT="${LUMINA_BUILD_ROOT:-$(cd "$REPO_ROOT/.." && pwd)/lumina-build}"
ROOT="$BUILD_ROOT/runtime/iso-closure"
DEBS="$ROOT/debs"
EXT="$ROOT/extracted"
APTDIR="${LUMINA_APT_DIR:-$BUILD_ROOT/runtime/apt}"
PKGS="xorriso isolinux syslinux-common grub-common grub-pc-bin grub-efi-amd64-bin ovmf mtools"

# 完整性探针（M67 全谱域——逐件系统 PATH/闭包双面判读；缺一件即回填）：
# xorriso + isolinux.bin + c32 三件 + isohdpfx + grub-mkimage + x86_64-efi
# multiboot.mod + mtools 三件 + OVMF 固件。
probe_piece() {
  # $1 = 闭包路径；$2 = 系统路径（command -v 可执行判读或文件路径）
  if [ -n "$2" ]; then command -v "$2" >/dev/null 2>&1 && return 0; fi
  [ -e "$1" ] && return 0
  return 1
}
C32DIR=""
for c in "$EXT/usr/lib/syslinux/modules/bios" "/usr/lib/syslinux/modules/bios" "/usr/lib/syslinux/bios"; do
  [ -d "$c" ] && C32DIR="$c" && break
done
ISO_COMPLETE=1
probe_piece "$EXT/usr/bin/xorriso" xorriso || ISO_COMPLETE=0
[ -s "$EXT/usr/lib/ISOLINUX/isolinux.bin" ] || [ -s "/usr/lib/ISOLINUX/isolinux.bin" ] || [ -s "/usr/lib/syslinux/bios/isolinux.bin" ] || ISO_COMPLETE=0
[ -n "$C32DIR" ] || ISO_COMPLETE=0
for f in ldlinux.c32 mboot.c32 libcom32.c32 isohdpfx.bin; do
  [ -s "$C32DIR/$f" ] || ISO_COMPLETE=0
done
GRUB_COMPLETE=0
if probe_piece "$EXT/usr/bin/grub-mkimage" grub-mkimage; then
  MDIR=""
  for c in "$EXT/usr/lib/grub/x86_64-efi" "/usr/lib/grub/x86_64-efi"; do
    [ -d "$c" ] && MDIR="$c" && break
  done
  [ -n "$MDIR" ] && [ -s "$MDIR/multiboot.mod" ] && [ -s "$MDIR/iso9660.mod" ] && GRUB_COMPLETE=1
fi
[ "$GRUB_COMPLETE" = "1" ] || ISO_COMPLETE=0
probe_piece "$EXT/usr/bin/mformat" mformat || ISO_COMPLETE=0
probe_piece "$EXT/usr/bin/mmd" mmd || ISO_COMPLETE=0
probe_piece "$EXT/usr/bin/mcopy" mcopy || ISO_COMPLETE=0
OV_FOUND=0
for o in "$EXT/usr/OVMF/OVMF.fd" "$EXT/usr/share/OVMF/OVMF.fd" "$EXT/usr/share/ovmf/OVMF.fd" \
         "/usr/OVMF/OVMF.fd" "/usr/share/OVMF/OVMF.fd" "/usr/share/ovmf/OVMF.fd" \
         "/usr/OVMF/OVMF_CODE_4M.fd" "/usr/share/OVMF/OVMF_CODE_4M.fd" "/usr/share/ovmf/OVMF_CODE.fd"; do
  [ -s "$o" ] && OV_FOUND=1 && break
done
[ "$OV_FOUND" = "1" ] || ISO_COMPLETE=0

if [ "$ISO_COMPLETE" = "1" ]; then
  echo "[iso-closure] 闭包全谱已在位（BIOS+UEFI 双域逐件判读过）——跳过：$EXT"
  exit 0
fi
echo "[iso-closure] 闭包缺件——全谱回填（BIOS+UEFI 双域，幂等域）"

mkdir -p "$DEBS" "$EXT" "$APTDIR/lists/partial" "$APTDIR/cache/archives/partial"

# sources.list 自动引导（legacy 行格式——与 rebuild-qemu-user.sh 同谱；
# 逐文件过滤仅收 URI 含 debian 域的源——第三方源非根 apt 闭包缺钥必 FAIL）。
if [ ! -s "$APTDIR/sources.list" ]; then
  echo "[0/3] sources.list 缺位——自动引导（deb822 → legacy 行格式，Debian 域过滤）"
  {
    for f in /etc/apt/sources.list.d/*.sources; do
      [ -f "$f" ] || continue
      grep -qE '^URIs:.*debian' "$f" || continue
      grep -hE '^URIs:|^Suites:|^Components:' "$f"
    done \
      | awk '
        /^URIs:/       {uri=$2}
        /^Suites:/     {split($0, a, ": +"); n=split(a[2], s, " ");
                        for (i=1; i<=n; i++) suite[i]=s[i]}
        /^Components:/ {split($0, a, ": +"); comps=a[2];
                        for (i=1; i in suite; i++) print "deb " uri " " suite[i] " " comps;
                        delete suite}
      '
  } > "$APTDIR/sources.list"
  if [ ! -s "$APTDIR/sources.list" ]; then
    DEB_REL="$(cat /etc/debian_version 2>/dev/null | awk -F/ '{print $1}' | grep -E '^(trixie|bookworm|bullseye|sid)$' || echo trixie)"
    echo "deb http://deb.debian.org/debian $DEB_REL main" > "$APTDIR/sources.list"
    echo "deb http://deb.debian.org/debian $DEB_REL-updates main" >> "$APTDIR/sources.list"
    echo "deb http://deb.debian.org/debian-security $DEB_REL-security main" >> "$APTDIR/sources.list"
  fi
  echo "      源清单就位："
  sed 's/^/        /' "$APTDIR/sources.list"
fi

APT_OPTS=(
  -o "Dir::State::Lists=$APTDIR/lists"
  -o "Dir::Cache=$APTDIR/cache"
  -o "Dir::Cache::archives=$APTDIR/cache/archives"
  -o "Dir::Etc::SourceList=$APTDIR/sources.list"
  -o "Dir::Etc::SourceParts=-"
  -o "Acquire::http::Enable-Offload=0"
  -o "Acquire::Retries=3"
  -o "Timeout=30"
  -o "Debug::NoLocking=1"
)

echo "[1/3] apt-get update（用户态目录覆盖——与 QEMU 闭包共享源域）"
apt-get "${APT_OPTS[@]}" update -qq && echo "update OK" || { echo "update FAIL"; exit 1; }

echo "[2/3] 依赖闭包下载：$PKGS"
cd "$DEBS" || exit 1
ALL_DEPS=""
for pkg in $PKGS; do
  mapfile -t deps < <(apt-cache "${APT_OPTS[@]}" depends --recurse --no-recommends --no-suggests \
    --no-conflicts --no-breaks --no-replaces --no-enhances "$pkg" 2>/dev/null \
    | grep -E '^[a-zA-Z0-9]' | sed 's/:amd64//' | sort -u)
  ALL_DEPS="$ALL_DEPS ${deps[*]}"
done
mapfile -t uniq_deps < <(printf '%s\n' $ALL_DEPS | sort -u)
echo "闭包条目数: ${#uniq_deps[@]}"
ok=0; fail=0
for p in "${uniq_deps[@]}"; do
  good=0
  for try in 1 2; do
    if timeout 60 apt-get "${APT_OPTS[@]}" download "$p" >/dev/null 2>&1; then good=1; break; fi
  done
  if [ "$good" = "1" ]; then ok=$((ok+1)); else fail=$((fail+1)); fi
done
echo "下载成功 $ok / 失败 $fail（失败多为虚拟包或已内建，属预期）"

echo "[3/3] dpkg -x 解包至 $EXT"
for deb in ./*.deb; do dpkg -x "$deb" "$EXT" 2>/dev/null || echo "  解包失败(跳过): $deb"; done

echo "=== 冒烟 ==="
RC=0
XO="$EXT/usr/bin/xorriso"
if [ -x "$XO" ]; then
  LD_LIBRARY_PATH="$EXT/usr/lib/x86_64-linux-gnu:$EXT/lib/x86_64-linux-gnu" "$XO" --version | head -1
else
  echo "[warn] xorriso 缺位（系统域在位属预期——构建器走系统 xorriso）"
  RC=1
fi
ls "$EXT/usr/lib/ISOLINUX/isolinux.bin" >/dev/null 2>&1 && echo "isolinux.bin OK" || { echo "isolinux.bin 缺位"; RC=1; }
ls "$EXT/usr/lib/syslinux/modules/bios/mboot.c32" >/dev/null 2>&1 && echo "mboot.c32 OK" || { echo "mboot.c32 缺位"; RC=1; }
ls "$EXT/usr/lib/syslinux/modules/bios/ldlinux.c32" >/dev/null 2>&1 && echo "ldlinux.c32 OK"
ls "$EXT/usr/lib/syslinux/modules/bios/isohdpfx.bin" >/dev/null 2>&1 && echo "isohdpfx.bin OK（USB BIOS 引导形态随行）"
GM="$EXT/usr/bin/grub-mkimage"
if [ -x "$GM" ]; then
  echo "grub-mkimage OK（$($GM --version 2>/dev/null | head -1)）"
  [ -s "$EXT/usr/lib/grub/x86_64-efi/multiboot.mod" ] && echo "x86_64-efi multiboot.mod OK（UEFI multiboot1 装载域）" || { echo "x86_64-efi multiboot.mod 缺位"; RC=1; }
else
  echo "[warn] grub-mkimage 缺位（系统域在位属预期——UEFI 域走系统件）"
fi
for m in mformat mmd mcopy; do
  command -v "$m" >/dev/null 2>&1 && echo "$m OK（系统域）" || { [ -x "$EXT/usr/bin/$m" ] && echo "$m OK（闭包域）" || { echo "$m 缺位"; RC=1; }; }
done
OV=""
for o in "$EXT/usr/OVMF/OVMF.fd" "$EXT/usr/share/OVMF/OVMF.fd" "$EXT/usr/share/ovmf/OVMF.fd" "/usr/OVMF/OVMF.fd" "/usr/share/OVMF/OVMF.fd" "/usr/share/ovmf/OVMF.fd"; do
  [ -s "$o" ] && OV="$o" && break
done
if [ -n "$OV" ]; then echo "OVMF OK（$OV——UEFI boot-test 域承载）"; else echo "[warn] OVMF 固件缺位（boot-test UEFI 域将显式跳过）"; fi
echo "=== DONE（xtask iso 自动发现本闭包；LUMINA_ISO_CLOSURE 显式覆盖位随行） ==="
exit "$RC"
