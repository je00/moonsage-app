#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-only
# MoonSage 新加：在 Linux 编译环境（Ubuntu 24.04 或同等环境）里检查 x86_64 目标。
# 公开 CI 和可选的 WSL 检查机都用 git archive 准备独立的工作目录。
#
#   bash scripts/moonsage-check-linux.sh <目录> [1：特权服务那个 crate 也查]
#
# 每项一行「RESULT 过|红 <秒>s <名字>」给 moonsage-check.sh 收；有红退 1，环境不对退 2。跑完删掉 <目录>。
# MOONSAGE_LINUX_TARGET can keep a build outside the archive. Never share it across worktrees.
# 特权服务有两项依赖普通用户权限的测试，root 检查环境按下方参数跳过。
set -u
dir=${1:?用法：moonsage-check-linux.sh <目录> [1]}
crate=${2:-0}
[ -f /etc/profile.d/moonsage-build.sh ] && . /etc/profile.d/moonsage-build.sh
PATH="$HOME/.cargo/bin:$PATH"
export HUSKY=0
T=x86_64-unknown-linux-gnu
command -v cargo >/dev/null || { echo "RESULT 红 0s Linux 段：编译环境里没有 cargo"; exit 2; }
cd "$dir" || { echo "RESULT 红 0s Linux 段：进不了 $dir"; exit 2; }
export CARGO_TARGET_DIR="${MOONSAGE_LINUX_TARGET:-$PWD/target}"
trap 'cd / && rm -rf "$dir"' EXIT

# tauri 的构建脚本要 externalBin、resources、frontendDist 在：放占位，不下载
mkdir -p src-tauri/sidecar src-tauri/resources dist
[ -e dist/index.html ] || echo '<!doctype html>' >dist/index.html
for b in moonsage-service moonsage-service-install moonsage-service-uninstall moonsage-mihomo; do
  printf '#!/bin/sh\n' >"src-tauri/sidecar/$b-$T"
  chmod 755 "src-tauri/sidecar/$b-$T"
done

failed=0
step() {
  local name=$1 where=$2
  shift 2
  local t0 rc log
  t0=$(date +%s)
  log=$(mktemp)
  echo "== $name"
  (cd "$where" && "$@") >"$log" 2>&1
  rc=$?
  if [ "$rc" = 0 ]; then
    echo "RESULT 过 $(($(date +%s) - t0))s $name"
  else
    failed=1
    tail -n 40 "$log"
    echo "RESULT 红 $(($(date +%s) - t0))s ${name}（退出码 ${rc}）"
  fi
  rm -f "$log"
}

step "Linux clippy 正式特性" src-tauri cargo clippy --all-targets --target "$T" --keep-going -- -D warnings
step "Linux clippy 全部特性（含 moonsage-e2e）" src-tauri cargo clippy --all-targets --all-features --target "$T" --keep-going -- -D warnings
step "Linux cargo test --lib" src-tauri cargo test --lib --target "$T"
if [ "$crate" = 1 ]; then
  step "Linux 特权服务 clippy 正式通道" crates/clash-verge-service-ipc \
    cargo clippy --all-targets --features client,standalone,test,response --target "$T" -- -D warnings
  if [ -f MOONSAGE.md ]; then
    echo "== 特权服务的跳过项见 MOONSAGE.md「推 main 前的检查」"
  else
    echo "== 跳过两项依赖普通用户权限的测试（未包含私有开发说明 MOONSAGE.md）"
  fi
  step "Linux 特权服务 cargo test 正式通道" crates/clash-verge-service-ipc \
    cargo test --lib --bins --features client,standalone,test,response --target "$T" -- \
    --skip core::legacy_cleanup::tests::cleanup_does_not_remove_current_user_files_or_follow_symlinks \
    --skip management::tests::preparation_attests_staged_bytes_before_elevation
fi
exit "$failed"
