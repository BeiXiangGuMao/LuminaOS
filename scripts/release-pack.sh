#!/usr/bin/env bash
# release-pack.sh — 定版打包通用版（M65 续批通用化收口：逐版本
# release-pack-v0XXX.sh 复制件退役单文件承载——版本号双参位；M66 开工批
# 六资产升格：ISO 光盘镜像随包入列）
# 用法：V=v0.52.0 SUMMARY_EPOCH=<epoch> sh scripts/release-pack.sh
#   （SUMMARY_EPOCH = 本轮 ci-summary-epoch-<E>.md 报告短码；
#     LUMINA_BUILD_DIR 显式产物根覆盖位随行——缺省取克隆位置同级
#     lumina-build，与 .cargo/config.toml target-dir 同域）
# src  = git archive $V（前缀 lumina-os-$V/，tag 干净快照）
# art  = xtask 门禁日志（S1–S8 绿灯实录）+ boot-smoke 冒烟日志 + ci-summary 报告
# iso  = lumina-os-$V.iso（cargo xtask iso 产物——六资产位，缺位 fail-visible）
# SHA  = SHA256SUMS（art/src/NOTES/iso 四件）+ 镜像包第五资产 + ISO 第六资产随 Release 上传
set -euo pipefail

V="${V:?用法：V=v0.52.0 SUMMARY_EPOCH=<epoch> sh scripts/release-pack.sh}"
SUMMARY_EPOCH="${SUMMARY_EPOCH:?SUMMARY_EPOCH 缺位——本轮 ci-summary 报告短码}"
OS="$(cd "$(dirname "$0")/.." && pwd)"
BUILD_ROOT="${LUMINA_BUILD_DIR:-$(dirname "$OS")/lumina-build}"
OUT="$BUILD_ROOT/artifacts/release-$V"

mkdir -p "$OUT/artifacts/logs"
cd "$OS"

# ① src 包：tag 干净快照
git archive --prefix="lumina-os-$V/" --format=tar.gz -o "$OUT/src.tar.gz" "$V"
echo "[src] $(du -h "$OUT/src.tar.gz" | cut -f1)"

# ② artifacts 包：门禁日志 + 冒烟日志 + ci-summary
A="$OUT/artifacts"
for f in "$BUILD_ROOT"/logs/S*.log "$BUILD_ROOT"/logs/boot-smoke.log; do
  [ -f "$f" ] && cp "$f" "$A/logs/"
done
cp "$BUILD_ROOT/reports/ci-summary-epoch-$SUMMARY_EPOCH.md" "$A/ci-summary.md"
tar -czf "$OUT/artifacts.tar.gz" -C "$A" logs ci-summary.md
echo "[art] $(du -h "$OUT/artifacts.tar.gz" | cut -f1)"

# ③ RELEASE_NOTES 副本 + ISO 六资产位
cp "$OS/releases/RELEASE_NOTES-$V.md" "$OUT/"
ISO="$BUILD_ROOT/artifacts/image/lumina-os-$V.iso"
if [ -s "$ISO" ]; then
  cp "$ISO" "$OUT/"
  echo "[iso] $(du -h "$OUT/lumina-os-$V.iso" | cut -f1)"
else
  echo "[FAIL] ISO 缺位：$ISO——cargo run -p xtask -- iso 先行（六资产纪律）"
  exit 1
fi
cd "$OUT"
sha256sum "artifacts.tar.gz" "src.tar.gz" "RELEASE_NOTES-$V.md" "lumina-os-$V.iso" > "SHA256SUMS"
echo "[sha]" && cat "SHA256SUMS"
echo "== pack done: $OUT =="
