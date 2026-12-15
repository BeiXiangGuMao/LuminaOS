#!/usr/bin/env bash
# restore-rust.sh —— Rust 工具链复原（镜像链 aliyun → rsproxy → USTC → TUNA → 官方，非 root）
# M59 三线批 DX 批次：仓库内自带版（镜像 504 揭雷实录随行——rsproxy
# 偶发 504 时自动换源重试；rustup 已在位则跳过安装步）。
# M67 续批阿里云加速：①探测链 aliyun 插首位——阿里云 rustup dist 域仅
#   同步滚动 channel（stable/beta/nightly 实测），历史 release channel
#   缺位时探测 404 自动落败换源下家（探测链本意即此，零手工干预）；
#   ②cargo crates.io sparse 阿里云换源随批（~/.cargo/config.toml 幂等
#   写入，既有 [source] 配置域零覆盖；LUMINA_CARGO_MIRROR=official 退役位）。
set -uo pipefail
export PATH="$HOME/.cargo/bin:$PATH"

TOOLCHAIN="${LUMINA_RUST_TOOLCHAIN:-1.99.0}"
# 显式镜像位（LUMINA_RUST_MIRROR=aliyun|rsproxy|ustc|tuna|official 或完整 URL——
# 置位即跳过自动探测链；缺省自动探测 aliyun → rsproxy → USTC → TUNA → 官方）。
pick_mirror() {
  case "${LUMINA_RUST_MIRROR:-}" in
    aliyun)   echo "https://mirrors.aliyun.com/rustup"; return 0 ;;
    rsproxy)  echo "https://rsproxy.cn"; return 0 ;;
    ustc)     echo "https://mirrors.ustc.edu.cn/rust-static"; return 0 ;;
    tuna)     echo "https://mirrors.tuna.tsinghua.edu.cn/rustup"; return 0 ;;
    official) echo "https://static.rust-lang.org"; return 0 ;;
    https://*|http://*) echo "$LUMINA_RUST_MIRROR"; return 0 ;;
  esac
  # 逐镜像探测 channel 清单可达性（90 s 界）——首个命中者胜出。
  # 探测序实测录（M67 续批，1.99.0 channel 域）：aliyun 404（缺历史
  # channel）→ rsproxy 200（610 ms）→ USTC 200（771 ms）→ TUNA 404 →
  # 官方 200（465 ms）——1.99.0 实际命中 rsproxy。
  for server in https://mirrors.aliyun.com/rustup https://rsproxy.cn https://mirrors.ustc.edu.cn/rust-static https://mirrors.tuna.tsinghua.edu.cn/rustup https://static.rust-lang.org; do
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

echo "[2/4] toolchain $TOOLCHAIN（minimal + rustfmt + clippy + none 目标）"
MIRROR="$(pick_mirror)" || MIRROR="https://static.rust-lang.org"
echo "      分发镜像：$MIRROR"
export RUSTUP_DIST_SERVER="$MIRROR"
export RUSTUP_UPDATE_ROOT="$MIRROR/rustup"
rustup toolchain install "$TOOLCHAIN" --profile minimal \
  --component rustfmt --component clippy \
  --target x86_64-unknown-none || exit 1
rustup default "$TOOLCHAIN"

# ---- [3/4] cargo crates.io 阿里云 sparse 换源（M67 续批——幂等写入 + 既有 [source] 域零覆盖） ----
echo "[3/4] cargo crates.io 换源（阿里云 sparse 索引——LUMINA_CARGO_MIRROR=official 退役官方域）"
if [ "${LUMINA_CARGO_MIRROR:-aliyun}" = "official" ]; then
  echo "      [skip] LUMINA_CARGO_MIRROR=official——保持 crates.io 官方域"
else
  CARGO_DIR="$HOME/.cargo"
  CARGO_CFG="$CARGO_DIR/config.toml"
  if [ ! -f "$CARGO_CFG" ] && [ -f "$CARGO_DIR/config" ]; then CARGO_CFG="$CARGO_DIR/config"; fi
  if grep -q 'replace-with *= *"aliyun"' "$CARGO_CFG" 2>/dev/null; then
    echo "      [skip] 阿里云 sparse 换源已在位（$CARGO_CFG）"
  elif [ -f "$CARGO_CFG" ] && grep -q '^\[source' "$CARGO_CFG"; then
    echo "      [warn] 既有 [source] 配置域不覆盖（$CARGO_CFG——手工合并或 LUMINA_CARGO_MIRROR=official 退役本步）"
  else
    mkdir -p "$CARGO_DIR"
    cat >> "$CARGO_CFG" <<'M67EOF'

# M67 续批：crates.io 阿里云 sparse 镜像加速（LUMINA_CARGO_MIRROR=official 可退役本块）
[source.crates-io]
replace-with = "aliyun"

[source.aliyun]
registry = "sparse+https://mirrors.aliyun.com/crates.io-index/"
M67EOF
    echo "      [ok] 阿里云 sparse 换源写入 $CARGO_CFG"
  fi
fi

echo "[4/4] 冒烟"
rustc --version && cargo --version && rustup target list --installed
echo "=== DONE ==="
