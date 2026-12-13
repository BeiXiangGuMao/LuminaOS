#!/usr/bin/env bash
# rebuild-qemu-user.sh —— 非 root QEMU 用户态闭包复原（用户态 apt 目录覆盖）
# M59 三线批 DX 批次：仓库内自带版 + sources.list 自动引导——缺源文件即从
# /etc/apt/sources.list.d/*.sources 转 legacy 行格式，沙盒冷启动零手工前置。
# M66 通用化全量收口：宿主绝对路径域退役——APTDIR 缺省随产物根派生
# （<克隆位置同级>/lumina-build/runtime/apt），任意用户/任意克隆位置可用。
# 产物区纪律：全部落在 lumina-build/runtime/qemu-root/（源码树外）。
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

echo "[1/3] apt-get update（用户态目录覆盖）"
apt-get "${APT_OPTS[@]}" update -qq && echo "update OK" || { echo "update FAIL"; exit 1; }

echo "[2/3] 计算依赖闭包并逐包下载 $PKG"
mapfile -t deps < <(apt-cache "${APT_OPTS[@]}" depends --recurse --no-recommends --no-suggests \
  --no-conflicts --no-breaks --no-replaces --no-enhances "$PKG" 2>/dev/null \
  | grep -E '^[a-zA-Z0-9]' | sed 's/:amd64//' | sort -u)
echo "闭包条目数: ${#deps[@]}"

cd "$DEBS" || exit 1
ok=0; fail=0
for p in "${deps[@]}"; do
  # 每包 60 s 超时 + 双重试（沙盒慢速域卡死揭雷随行——M59 复原实录）。
  good=0
  for try in 1 2; do
    if timeout 60 apt-get "${APT_OPTS[@]}" download "$p" >/dev/null 2>&1; then good=1; break; fi
  done
  if [ "$good" = "1" ]; then ok=$((ok+1)); else fail=$((fail+1)); fi
done
echo "下载成功 $ok / 失败 $fail（失败多为虚拟包或已内建，属预期）"
ls ./*.deb 2>/dev/null | wc -l | xargs echo "deb 实数:"

echo "[3/3] dpkg -x 解包至 $EXT"
for deb in ./*.deb; do dpkg -x "$deb" "$EXT" 2>/dev/null || echo "  解包失败(跳过): $deb"; done

echo "=== 冒烟 ==="
QLIB="$EXT/usr/lib/x86_64-linux-gnu:$EXT/lib/x86_64-linux-gnu"
LD_LIBRARY_PATH="$QLIB" "$EXT/usr/bin/qemu-system-x86_64" --version || echo "qemu --version FAIL"
ls "$EXT/usr/share/seabios/bios-256k.bin" 2>/dev/null && echo "seabios OK"
echo "=== DONE ==="
