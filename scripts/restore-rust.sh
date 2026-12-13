#!/usr/bin/env bash
# restore-rust.sh —— Rust 工具链复原（镜像链 rsproxy → TUNA → 官方，非 root）
# M59 三线批 DX 批次：仓库内自带版（镜像 504 揭雷实录随行——rsproxy
# 偶发 504 时自动换源重试；rustup 已在位则跳过安装步）。
set -uo pipefail
export PATH="$HOME/.cargo/bin:$PATH"

TOOLCHAIN="${LUMINA_RUST_TOOLCHAIN:-1.99.0}"
# 显式镜像位（LUMINA_RUST_MIRROR=rsproxy|ustc|tuna|official 或完整 URL——
# 置位即跳过自动探测链；缺省自动探测 rsproxy → TUNA → 官方）。
pick_mirror() {
  case "${LUMINA_RUST_MIRROR:-}" in
    rsproxy)  echo "https://rsproxy.cn"; return 0 ;;
    ustc)     echo "https://mirrors.ustc.edu.cn/rust-static"; return 0 ;;
    tuna)     echo "https://mirrors.tuna.tsinghua.edu.cn/rustup"; return 0 ;;
    official) echo "https://static.rust-lang.org"; return 0 ;;
    https://*|http://*) echo "$LUMINA_RUST_MIRROR"; return 0 ;;
  esac
  # 逐镜像探测 channel 清单可达性（90 s 界）——首个命中者胜出。
  for server in https://rsproxy.cn https://mirrors.tuna.tsinghua.edu.cn/rustup https://mirrors.ustc.edu.cn/rust-static https://static.rust-lang.org; do
    if timeout 90 curl -sSf -o /dev/null "$server/dist/channel-rust-$TOOLCHAIN.toml.sha256" 2>/dev/null; then
      echo "$server"
      return 0
    fi
  done
  return 1
}

if command -v rustup >/dev/null 2>&1; then
  echo "[skip] rustup 已在位"
else
  echo "[1/3] rustup-init 下载（镜像链探测）"
  MIRROR="$(pick_mirror)" || { echo "镜像链全败——网络域检查后重试"; exit 1; }
  echo "      命中镜像：$MIRROR"
  if [ "$MIRROR" = "https://rsproxy.cn" ]; then
    curl -sSf "$MIRROR/rustup-init.sh" -o /tmp/rustup-init.sh || exit 1
    sh /tmp/rustup-init.sh -y --profile minimal --default-toolchain none >/dev/null || exit 1
  else
    curl -sSf https://sh.rustup.rs -o /tmp/rustup-init.sh || exit 1
    RUSTUP_DIST_SERVER="$MIRROR" RUSTUP_UPDATE_ROOT="$MIRROR/rustup" \
      sh /tmp/rustup-init.sh -y --profile minimal --default-toolchain none >/dev/null || exit 1
  fi
fi

echo "[2/3] toolchain $TOOLCHAIN（minimal + rustfmt + clippy + none 目标）"
MIRROR="$(pick_mirror)" || MIRROR="https://static.rust-lang.org"
echo "      分发镜像：$MIRROR"
export RUSTUP_DIST_SERVER="$MIRROR"
export RUSTUP_UPDATE_ROOT="$MIRROR/rustup"
rustup toolchain install "$TOOLCHAIN" --profile minimal \
  --component rustfmt --component clippy \
  --target x86_64-unknown-none || exit 1
rustup default "$TOOLCHAIN"

echo "[3/3] 冒烟"
rustc --version && cargo --version && rustup target list --installed
echo "=== DONE ==="
