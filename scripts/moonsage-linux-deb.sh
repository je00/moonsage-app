#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-only
# MoonSage 新加（92，moonsage 仓库 docs/client/linux-desktop-方案.md E7）：打 Linux 桌面 App 的 deb。
# 在 Ubuntu 24.04（glibc 2.39：WSL 检查机的发行版 moonsage-build，或发布流水线的 ubuntu-24.04、ubuntu-24.04-arm）上、
# App 仓库根目录跑，出本机架构的包（amd64 或 arm64，按 dpkg --print-architecture 取，oss-ci-release-signing）：
#
#   scripts/moonsage-linux-deb.sh <moonsaged 包 moonsage-linux-<amd64|arm64>-<版本>.tar.gz> <输出目录> [给 tauri build 的参数…]
#
# 1. MOONSAGE_PKG=<包> pnpm prebuild：mihomo 照钉的 linux-<架构>、moonsaged 包照 src-tauri/moonsage-bundle.json 钉的数核过才放进去；
# 2. pnpm tauri build --bundles deb（正式构建，build.rs 不带 moonsaged 就停）；多给的参数接在后面（流水线给 --config、-- --locked）；
# 3. 包名改成 moonsage：Tauri 只从产品名推包名（MoonSage → moon-sage），产品名又定了 /usr/lib/MoonSage/resources/ 这条
#    desktop-setup 写死的路径，不能动；顺带去掉 Tauri 自己再加一遍的重复 Depends。只改 control，文件一个不动；
# 4. 出 <输出目录>/MoonSage_<App 版本>_<amd64|arm64>.deb 和 .sha256。
# 构建目录用 CARGO_TARGET_DIR（不设就是 ~/target-release）。
set -eu
[ $# -ge 2 ] || { echo "用法：$0 <moonsaged 包 tar.gz> <输出目录> [给 tauri build 的参数…]" >&2; exit 2; }
pkg=$(cd "$(dirname "$1")" && pwd -P)/$(basename "$1")
out=$(mkdir -p "$2" && cd "$2" && pwd -P)
shift 2
[ -f "$pkg" ] || { echo "没有 $pkg" >&2; exit 2; }
arch=$(dpkg --print-architecture)
case "$arch" in
  amd64) T=x86_64-unknown-linux-gnu ;;
  arm64) T=aarch64-unknown-linux-gnu ;;
  *) echo "只出 amd64、arm64 的 deb，这台是 $arch" >&2; exit 2 ;;
esac
cd "$(dirname "$0")/.."
export HUSKY=0 CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/target-release}"

rm -rf src-tauri/sidecar src-tauri/resources node_modules/.moonsage-prebuilt-key
MOONSAGE_PKG="$pkg" pnpm prebuild "$T"
pnpm tauri build --target "$T" --bundles deb "$@"

src=$(ls "$CARGO_TARGET_DIR/$T/release/bundle/deb/"*_"$arch".deb)
[ "$(echo "$src" | wc -l)" = 1 ] || { echo "deb 目录里不止一个包：$src" >&2; exit 1; }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
dpkg-deb -R "$src" "$work/root"
ctl="$work/root/DEBIAN/control"
sed -i 's/^Package: .*/Package: moonsage/' "$ctl"
deps=$(sed -n 's/^Depends: //p' "$ctl" | tr ',' '\n' | sed 's/^ *//;s/ *$//' | awk 'NF && !seen[$0]++' | paste -sd, - | sed 's/,/, /g')
sed -i "s/^Depends: .*/Depends: $deps/" "$ctl"
mkdir -p "$out"
name=$(basename "$src")
dpkg-deb --root-owner-group -Zxz -b "$work/root" "$out/$name" >/dev/null
(cd "$out" && sha256sum "$name" | tee "$name.sha256")
dpkg-deb -f "$out/$name" Package Version Architecture Depends
