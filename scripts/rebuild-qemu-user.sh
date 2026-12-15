#!/usr/bin/env bash
# rebuild-qemu-user.sh —— 非 root QEMU 用户态闭包复原（用户态 apt 目录覆盖）
# M59 三线批 DX 批次：仓库内自带版 + sources.list 自动引导——缺源文件即从
# /etc/apt/sources.list.d/*.sources 转 legacy 行格式，沙盒冷启动零手工前置。
# M66 通用化全量收口：宿主绝对路径域退役——APTDIR 缺省随产物根派生
# （<克隆位置同级>/lumina-build/runtime/apt），任意用户/任意克隆位置可用。
# 产物区纪律：全部落在 lumina-build/runtime/qemu-root/（源码树外）。
# M67 续批阿里云加速：sources.list 阿里云换源（缺省
# https://mirrors.aliyun.com/debian——scheme+host 整域重写路径随行，幂等；
# 自引导终极回退域直写阿里云；LUMINA_APT_MIRROR=official 退役官方域）。
set -uo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# 产物区与源码树分离：默认取克隆位置的同级 lumina-build（重定根布局随行
# 相对化——任意克隆位置可用；LUMINA_BUILD_ROOT 覆盖位保留）。
BUILD_ROOT="${LUMINA_BUILD_ROOT:-$(cd "$REPO_ROOT/.." && pwd)/lumina-build}"
ROOT="$BUILD_ROOT/runtime/qemu-root"
DEBS="$ROOT/debs"
EXT="$ROOT/extracted"
APTDIR="${LUMINA_APT_DIR:-$BUILD_ROOT/runtime/apt}"
# 包参数位（缺省 qemu-system-x86——xHCI/AHCI/USB 全谱拓扑承载；
# LUMINA_QEMU_PKG 环境位同义。加装第二包：bash rebuild-qemu-user.sh <pkg>）。
PKG="${1:-${LUMINA_QEMU_PKG:-qemu-system-x86}}"

mkdir -p "$DEBS" "$EXT" "$APTDIR/lists/partial" "$APTDIR/cache/archives/partial"

# sources.list 自动引导（legacy 行格式——Dir::Etc::SourceList 解析域）。
# 揭雷翻账：逐文件过滤仅收 URI 含 debian 域的源（deb.debian.org /
# security.debian.org / 各镜像站 debian 路径）——第三方源（如 nodesource）
# 非根 apt 闭包缺钥必 FAIL，混入即全门阻断。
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
    # 终极回退：Debian 系通用域（宿主发行版探测——trixie/bookworm/bullseye
    # 由 /etc/debian_version 读出，非 Debian 系落 trixie 缺省域单事实源）。
    # M67 续批：缺省域直写阿里云（LUMINA_APT_MIRROR=official 时写官方域）。
    DEB_REL="$(cat /etc/debian_version 2>/dev/null | awk -F/ '{print $1}' | grep -E '^(trixie|bookworm|bullseye|sid)$' || echo trixie)"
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

# ---- 阿里云换源（M67 续批加速批——覆盖既有清单域；官方退役位 LUMINA_APT_MIRROR=official） ----
# scheme+host 整域重写、路径随行：deb.debian.org/debian 与
# security.debian.org/debian-security 双档案域一体命中；阿里云域在位零
# 改动（幂等）。实测录：trixie Release 62 ms 对官方域显著加速。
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

echo "[1/3] apt-get update（用户态目录覆盖）"
apt-get "${APT_OPTS[@]}" update -qq && echo "update OK" || { echo "update FAIL"; exit 1; }

echo "[2/3] 计算依赖闭包并逐包下载 $PKG"
mapfile -t deps < <(apt-cache "${APT_OPTS[@]}" depends --recurse --no-recommends --no-suggests \
  --no-conflicts --no-breaks --no-replaces --no-enhances "$PKG" 2>/dev/null \
  | grep -E '^[a-zA-Z0-9]' | sed 's/:amd64//' | sort -u)
echo "闭包条目数: ${#deps[@]}"

cd "$DEBS" || exit 1
# 并行逐包下载（M67 续批加速批——xargs -P 并发域，与换域加速同批交付；
# Debug::NoLocking 域并行安全；LUMINA_APT_PARALLEL 覆盖位缺省 8 路）。
# 首割揭雷翻账三域（M67 并行实录）：
# ①qemu-system-x86 10 MB 主包 60 s 界被杀后截断残件落袋，dpkg -x 解包失败
#   qemu 二进制缺位/segfault——Size/SHA256 双校验 + 残件清除收口；
# ②跨境慢速域实测单连接 42.8 kB/s——10 MB 主包 4 分钟，90 s 界三重试全败
#   ——界放宽至 300 s（×3 重试，LUMINA_APT_PKG_TIMEOUT 覆盖位）+ curl -C -
#   断点续传（残件保留续传域——timeout 截杀不再从零重下）；
# ③元数据错位雷（libc6/libssl3t64/libzstd1/login.defs/openssl-provider-legacy/
#   passwd 六包 main+security 双版本域——apt-cache show 首块 ≠ 候选版本块，
#   Size/MD5 校验恒败 FAIL）：改用 apt-get download --print-uris 候选版本
#   对齐单事实源（uri+fname+size+SHA256 一次拿全）+ curl 直下。
PARALLEL="${LUMINA_APT_PARALLEL:-8}"
PKG_TMO="${LUMINA_APT_PKG_TIMEOUT:-300}"
# 内联脚本内单引号定界符以环境变量传入（字面 ' 会提前终结外层单引号串——bash -n 揭雷）
DQ="'"; export DQ
RES="$DEBS/.dl-results"
: > "$RES"
printf '%s\n' "${deps[@]}" | xargs -P "$PARALLEL" -I{} sh -c '
  uriline=$(apt-get "$@" download --print-uris "$0" 2>/dev/null | head -1)
  if [ -z "$uriline" ]; then
    # print-uris 静默空 = 目标 deb 已在 cwd（apt「已下载即跳过」域——debs 目录
    # 实测定位）——在位件 dpkg-deb -c data 段全量走读校验（截断件必拒，
    # qemu 残件雷域翻账）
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
    rm -f "$fname"   # 校验不过残件清除——不落袋
  done
  echo "FAIL $0"
' {} "${APT_OPTS[@]}" >> "$RES"
ok=$(grep -c '^OK ' "$RES" || true); skip=$(grep -c '^SKIP ' "$RES" || true); fail=$(grep -c '^FAIL ' "$RES" || true)
rm -f "$RES"
echo "下载成功 $ok / 在位跳过 $skip / 失败 $fail（$PARALLEL 路并行 + print-uris + Size/SHA256/dpkg-deb 三重校验——失败多为虚拟包或已内建，属预期）"
ls ./*.deb 2>/dev/null | wc -l | xargs echo "deb 实数:"

echo "[3/3] dpkg -x 解包至 $EXT"
for deb in ./*.deb; do dpkg -x "$deb" "$EXT" 2>/dev/null || echo "  解包失败(跳过): $deb"; done

echo "=== 冒烟 ==="
QLIB="$EXT/usr/lib/x86_64-linux-gnu:$EXT/lib/x86_64-linux-gnu"
LD_LIBRARY_PATH="$QLIB" "$EXT/usr/bin/qemu-system-x86_64" --version || echo "qemu --version FAIL"
ls "$EXT/usr/share/seabios/bios-256k.bin" 2>/dev/null && echo "seabios OK"
echo "=== DONE ==="
