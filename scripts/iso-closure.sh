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
# M67 续批阿里云加速：sources.list 阿里云换源（与 rebuild-qemu-user.sh 同谱
# 单一事实源——LUMINA_APT_MIRROR=official 退役官方域）。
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
    # M67 续批：缺省域直写阿里云（LUMINA_APT_MIRROR=official 时写官方域）。
    if [ "${LUMINA_APT_MIRROR:-aliyun}" != "official" ]; then
      echo "deb https://mirrors.aliyun.com/debian $DEB_REL main" > "$APTDIR/sources.list"
      echo "deb https://mirrors.aliyun.com/debian $DEB_REL-updates main" >> "$APTDIR/sources.list"
      echo "deb https://mirrors.aliyun.com/debian-security $DEB_REL-security main" >> "$APTDIR/sources.list"
    else
      echo "deb http://deb.debian.org/debian $DEB_REL main" > "$APTDIR/sources.list"
      echo "deb http://deb.debian.org/debian $DEB_REL-updates main" >> "$APTDIR/sources.list"
      echo "deb http://deb.debian.org/debian-security $DEB_REL-security main" >> "$APTDIR/sources.list"
    fi
  fi
  echo "      源清单就位："
  sed 's/^/        /' "$APTDIR/sources.list"
fi

# ---- 阿里云换源（M67 续批——与 rebuild-qemu-user.sh 同谱：scheme+host 整域重写，幂等） ----
if [ -s "$APTDIR/sources.list" ] && [ "${LUMINA_APT_MIRROR:-aliyun}" != "official" ]; then
  APT_MIRROR_HOST="${LUMINA_APT_MIRROR:-aliyun}"
  [ "$APT_MIRROR_HOST" = "aliyun" ] && APT_MIRROR_HOST="https://mirrors.aliyun.com"
  if ! grep -qF "$APT_MIRROR_HOST" "$APTDIR/sources.list"; then
    sed -i -E "s#https?://[^ /]*#$APT_MIRROR_HOST#g" "$APTDIR/sources.list"
    echo "[0/3] sources.list 阿里云换源生效：$APT_MIRROR_HOST（scheme+host 整域重写，路径随行）"
    sed 's/^/        /' "$APTDIR/sources.list"
  fi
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
# 并行逐包下载（M67 续批加速批——与 rebuild-qemu-user.sh 同谱：xargs -P 并发
# 域 + --print-uris 候选版本对齐单事实源 + Size/SHA256 双校验 + 在位即跳过 +
# curl -C - 断点续传 + 300 s 界 ×3 重试 + NoLocking 并行安全；
# LUMINA_APT_PARALLEL/LUMINA_APT_PKG_TIMEOUT 覆盖位随行；
# 揭雷翻账三域与 rebuild-qemu-user.sh 同账——截断残件落袋 + 跨境慢速域界不足 +
# 元数据错位雷〔apt-cache show 首块 ≠ 候选版本块——print-uris 单事实源根治〕）。
PARALLEL="${LUMINA_APT_PARALLEL:-8}"
PKG_TMO="${LUMINA_APT_PKG_TIMEOUT:-300}"
# 内联脚本内单引号定界符以环境变量传入（字面 ' 会提前终结外层单引号串）。
DQ="'"; export DQ
RES="$DEBS/.dl-results"
: > "$RES"
printf '%s\n' "${uniq_deps[@]}" | xargs -P "$PARALLEL" -I{} sh -c '
  uriline=$(apt-get "$@" download --print-uris "$0" 2>/dev/null | head -1)
  if [ -z "$uriline" ]; then
    # print-uris 静默空 = 目标 deb 已在 cwd（apt「已下载即跳过」域）——
    # dpkg-deb -c data 段全量走读校验（与 rebuild-qemu-user.sh 同谱翻账）
    f=$(ls -t "$0"_*.deb 2>/dev/null | head -1)
    if [ -n "$f" ] && dpkg-deb -c "$f" >/dev/null 2>&1; then
      echo "SKIP $0"; exit 0
    fi
    echo "FAIL $0"; exit 0
  fi
  uri=$(printf "%s" "$uriline" | cut -d"$DQ" -f2)
  meta=$(printf "%s" "$uriline" | cut -d"$DQ" -f3)
  fname=$(printf "%s" "$meta" | awk "{print \$1}")
  size=$(printf "%s" "$meta" | awk "{print \$2}")
  hash=$(printf "%s" "$meta" | awk "{print \$3}" | sed "s/^SHA256://")
  [ -n "$uri" ] && [ -n "$fname" ] || { echo "FAIL $0"; exit 0; }  # 虚拟包/已内建域——预期失败
  if [ -s "$fname" ] && { [ -z "$size" ] || [ "$(wc -c <"$fname")" = "$size" ]; } && { [ -z "$hash" ] || printf "%s  %s\n" "$hash" "$fname" | sha256sum -c - >/dev/null 2>&1; }; then
    echo "SKIP $0"; exit 0
  fi
  for try in 1 2 3; do
    timeout '"$PKG_TMO"' curl -fsSL --connect-timeout 20 --retry 3 -C - "$uri" -o "$fname" || { [ "$try" = "3" ] && rm -f "$fname"; continue; }
    if [ -s "$fname" ] && { [ -z "$size" ] || [ "$(wc -c <"$fname")" = "$size" ]; } && { [ -z "$hash" ] || printf "%s  %s\n" "$hash" "$fname" | sha256sum -c - >/dev/null 2>&1; }; then
      echo "OK $0"; exit 0
    fi
    rm -f "$fname"   # 校验不过残件清除——不落袋（与 rebuild-qemu-user.sh 同谱翻账）
  done
  echo "FAIL $0"
' {} "${APT_OPTS[@]}" >> "$RES"
ok=$(grep -c '^OK ' "$RES" || true); skip=$(grep -c '^SKIP ' "$RES" || true); fail=$(grep -c '^FAIL ' "$RES" || true)
rm -f "$RES"
echo "下载成功 $ok / 在位跳过 $skip / 失败 $fail（$PARALLEL 路并行 + print-uris + Size/SHA256/dpkg-deb 三重校验——失败多为虚拟包或已内建，属预期）"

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
