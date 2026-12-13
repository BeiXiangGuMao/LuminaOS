#!/usr/bin/env bash
# iso-closure.sh —— ISO 工具链用户态闭包（M66 开工批 ISO 镜像批次）
#
# 无 root 域 xorriso + ISOLINUX 一次性复原：apt 闭包下载 + dpkg -x 解包 →
# lumina-build/runtime/iso-closure/extracted（与 rebuild-qemu-user.sh QEMU
# 闭包同谱——用户态 apt 目录覆盖 + 逐包超时重试 + 产物区源码树外）。
# xtask iso 三级探测链自动发现本闭包（LUMINA_ISO_CLOSURE 显式覆盖位随行）。
#
# 用法：bash scripts/iso-closure.sh          # xorriso + isolinux + syslinux-common
#       bash scripts/iso-closure.sh --only-isolinux   # 仅引导器文件（构建器走系统 genisoimage）
set -uo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BUILD_ROOT="${LUMINA_BUILD_ROOT:-$(cd "$REPO_ROOT/.." && pwd)/lumina-build}"
ROOT="$BUILD_ROOT/runtime/iso-closure"
DEBS="$ROOT/debs"
EXT="$ROOT/extracted"
APTDIR="${LUMINA_APT_DIR:-$BUILD_ROOT/runtime/apt}"
PKGS="${1:-xorriso isolinux syslinux-common}"

# 已就位快速跳过（幂等域——xorriso + isolinux.bin + c32 三件齐即收）。
if [ -x "$EXT/usr/bin/xorriso" ] && [ -s "$EXT/usr/lib/ISOLINUX/isolinux.bin" ] \
   && [ -s "$EXT/usr/lib/syslinux/modules/bios/mboot.c32" ]; then
  echo "[iso-closure] 闭包已在位：$EXT——跳过（$("$EXT/usr/bin/xorriso" --version 2>/dev/null | head -1 | cut -d' ' -f1-2 || echo xorriso)）"
  exit 0
fi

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
  echo "[warn] xorriso 缺位（--only-isolinux 形态属预期——构建器走系统 genisoimage/grub-mkrescue）"
  [ "$PKGS" = "xorriso isolinux syslinux-common" ] && RC=1
fi
ls "$EXT/usr/lib/ISOLINUX/isolinux.bin" >/dev/null 2>&1 && echo "isolinux.bin OK" || { echo "isolinux.bin 缺位"; RC=1; }
ls "$EXT/usr/lib/syslinux/modules/bios/mboot.c32" >/dev/null 2>&1 && echo "mboot.c32 OK" || { echo "mboot.c32 缺位"; RC=1; }
ls "$EXT/usr/lib/syslinux/modules/bios/ldlinux.c32" >/dev/null 2>&1 && echo "ldlinux.c32 OK"
ls "$EXT/usr/lib/syslinux/modules/bios/isohdpfx.bin" >/dev/null 2>&1 && echo "isohdpfx.bin OK（USB 引导形态随行）"
echo "=== DONE（xtask iso 自动发现本闭包；LUMINA_ISO_CLOSURE 显式覆盖位随行） ==="
exit "$RC"
