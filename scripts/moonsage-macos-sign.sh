#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-only
# MoonSage 新加，2026-12。发布流水线 macOS 构建里签名、公证那几步（oss-ci-release-signing，moonsage 仓库
# docs/oss-ci-release-方案.md 第五节「macOS」的 1、2、3、5、6 步），给 .github/workflows/release.yml 调：
#
#   import             配了证书（IN_APPLE_CERTIFICATE 不为空）才做：七项 Secret 从 IN_APPLE_* 接进来判空；身份、团队号、
#                      公证的三项原名经 $GITHUB_ENV 写给后面几步；APPLE_API_PRIVATE_KEY 落成
#                      $RUNNER_TEMP/AuthKey_<APPLE_API_KEY>.p8；证书导入一个临时钥匙串给 sign-services 用。
#                      证书和口令不进 $GITHUB_ENV（进了同一 job 后面每一步都读得到，含传产物），只给 tauri-build。
#                      往 $GITHUB_OUTPUT 写 signed=true|false
#   tauri-build <参数…> pnpm tauri build <参数…>：SIGNED=true 时把 IN_APPLE_CERTIFICATE、IN_APPLE_CERTIFICATE_PASSWORD 换成
#                      原名给它（Tauri 自己导入证书、签名、公证），不然这两项一个都不设（空串 Tauri 也当成设了）
#   sign-services      签 App 自己编的三个特权服务二进制（src-tauri/resources/moonsage-service*），签完删临时钥匙串：
#                      tauri build 自己再导入一遍证书，两个钥匙串里同一个身份会让按名字选身份出歧义
#   verify-resources   src-tauri/resources 下的 Mach-O 要正好六个，每个都带 runtime 标志、TeamIdentifier 是 APPLE_TEAM_ID
#   verify-app <.app>  codesign --verify --deep --strict、spctl、stapler validate
#   notarize-dmg <dmg> notarytool 送公证并等结果，staple，再 validate
#   cleanup            删 .p8 和临时钥匙串（传产物之前 if: always() 调）
#
# 没配证书时只跑 import（写 signed=false），别的步骤在工作流里按 signed 跳过，tauri build 照 tauri.macos.conf.json 的
# signingIdentity "-" 出 ad-hoc 包。Secret 原名不进 job 级 env：没配的 Secret 展开成空串，Tauri 把空串也当成设了。
set -euo pipefail

die() { echo "::error::$*" >&2; exit 1; }
keychain() { echo "${RUNNER_TEMP:?}/moonsage-sign.keychain-db"; }

# 多行也安全地写进 $GITHUB_ENV
put_env() {
  local mark
  mark="MOONSAGE_EOF_$(openssl rand -hex 16)"
  { printf '%s<<%s\n' "$1" "$mark"; printf '%s\n' "$2"; printf '%s\n' "$mark"; } >>"${GITHUB_ENV:?}"
}

cmd_import() {
  if [ -z "${IN_APPLE_CERTIFICATE:-}" ]; then
    echo "没配 Apple 证书（APPLE_CERTIFICATE）：出 ad-hoc 签名、未公证的包"
    echo "signed=false" >>"${GITHUB_OUTPUT:?}"
    return
  fi
  local v
  for v in APPLE_CERTIFICATE_PASSWORD APPLE_SIGNING_IDENTITY APPLE_TEAM_ID APPLE_API_ISSUER APPLE_API_KEY \
    APPLE_API_PRIVATE_KEY; do
    local in="IN_$v"
    [ -n "${!in:-}" ] || die "配了 APPLE_CERTIFICATE，$v 却是空的：七项要一起配（见 MOONSAGE.md「发布」）"
  done
  [[ "$IN_APPLE_API_KEY" =~ ^[A-Za-z0-9]+$ ]] || die "APPLE_API_KEY 要是 App Store Connect 的密钥号（字母数字）"

  local p8="$RUNNER_TEMP/AuthKey_${IN_APPLE_API_KEY}.p8"
  (umask 077 && printf '%s\n' "$IN_APPLE_API_PRIVATE_KEY" >"$p8")
  for v in APPLE_SIGNING_IDENTITY APPLE_TEAM_ID APPLE_API_ISSUER APPLE_API_KEY; do
    local in="IN_$v"
    put_env "$v" "${!in}"
  done
  put_env APPLE_API_KEY_PATH "$p8"

  local kc pw p12
  kc=$(keychain)
  pw=$(openssl rand -hex 24)
  p12="$RUNNER_TEMP/moonsage-sign.p12"
  security create-keychain -p "$pw" "$kc"
  security set-keychain-settings -lut 3600 "$kc"
  security unlock-keychain -p "$pw" "$kc"
  (umask 077 && printf '%s' "$IN_APPLE_CERTIFICATE" | base64 --decode >"$p12")
  security import "$p12" -k "$kc" -P "$IN_APPLE_CERTIFICATE_PASSWORD" -T /usr/bin/codesign >/dev/null
  rm -f "$p12"
  security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$pw" "$kc" >/dev/null
  # 临时钥匙串排进搜索列表（codesign 按身份名找）
  local -a list=()
  while IFS= read -r line; do
    line=${line#"${line%%[![:space:]]*}"}
    list+=("${line//\"/}")
  done < <(security list-keychains -d user)
  security list-keychains -d user -s "$kc" "${list[@]}"
  grep -qF "$IN_APPLE_SIGNING_IDENTITY" <<<"$(security find-identity -v -p codesigning "$kc")" ||
    die "证书里没有身份 APPLE_SIGNING_IDENTITY"
  echo "signed=true" >>"${GITHUB_OUTPUT:?}"
}

cmd_tauri_build() {
  if [ "${SIGNED:-}" = true ]; then
    [ -n "${IN_APPLE_CERTIFICATE:-}" ] && [ -n "${IN_APPLE_CERTIFICATE_PASSWORD:-}" ] ||
      die "要签名却没拿到证书或口令：构建那一步的 env 要接 IN_APPLE_CERTIFICATE、IN_APPLE_CERTIFICATE_PASSWORD"
    # 按名字换回 Tauri 认的原名
    for name in APPLE_CERTIFICATE APPLE_CERTIFICATE_PASSWORD; do
      from="IN_$name"
      export "$name=${!from}"
    done
  else
    unset APPLE_CERTIFICATE APPLE_CERTIFICATE_PASSWORD
  fi
  unset IN_APPLE_CERTIFICATE IN_APPLE_CERTIFICATE_PASSWORD
  exec pnpm tauri build "$@"
}

cmd_sign_services() {
  local kc f
  kc=$(keychain)
  [ -f "$kc" ] || die "没有临时钥匙串：import 没跑或没配证书"
  for f in moonsage-service moonsage-service-install moonsage-service-uninstall; do
    f="src-tauri/resources/$f"
    [ -f "$f" ] || die "没有 ${f}：先 pnpm prebuild"
    codesign --force --options runtime --timestamp --keychain "$kc" --sign "${APPLE_SIGNING_IDENTITY:?}" "$f"
  done
  security delete-keychain "$kc"
}

cmd_verify_resources() {
  local n=0 bad=0 f info
  while IFS= read -r -d '' f; do
    [[ "$(file -b "$f")" == Mach-O* ]] || continue
    n=$((n + 1))
    if ! info=$(codesign -dv --verbose=2 "$f" 2>&1); then
      echo "::error::$f 没签名"
      bad=1
      continue
    fi
    if ! grep -Eq '^CodeDirectory .*flags=0x[0-9a-f]+\([^)]*runtime' <<<"$info"; then
      echo "::error::$f 没带 runtime 标志（公证不收）"
      bad=1
    fi
    if ! grep -qx "TeamIdentifier=${APPLE_TEAM_ID:?}" <<<"$info"; then
      echo "::error::$f 的 TeamIdentifier 不是 APPLE_TEAM_ID：$(grep '^TeamIdentifier=' <<<"$info" || echo 没有)"
      bad=1
    fi
    echo "${f}：$(grep -E '^(Identifier|TeamIdentifier)=' <<<"$info" | paste -sd' ' -)"
  done < <(find src-tauri/resources -type f -print0)
  [ "$n" = 6 ] || die "src-tauri/resources 下的 Mach-O 是 $n 个，要的是六个（三个特权服务，moonsaged 包里三个）"
  [ "$bad" = 0 ] || die "资源里的 Mach-O 签名不对，不送公证"
}

cmd_verify_app() {
  local app=${1:?用法：verify-app <MoonSage.app>}
  codesign --verify --deep --strict --verbose=2 "$app"
  spctl -a -vv "$app"
  xcrun stapler validate "$app"
}

cmd_notarize_dmg() {
  local dmg=${1:?用法：notarize-dmg <dmg>}
  xcrun notarytool submit "$dmg" --key "${APPLE_API_KEY_PATH:?}" --key-id "${APPLE_API_KEY:?}" \
    --issuer "${APPLE_API_ISSUER:?}" --wait
  xcrun stapler staple "$dmg"
  xcrun stapler validate "$dmg"
}

cmd_cleanup() {
  rm -f "${RUNNER_TEMP:?}"/AuthKey_*.p8 "$RUNNER_TEMP/moonsage-sign.p12"
  if [ -f "$(keychain)" ]; then security delete-keychain "$(keychain)" || true; fi
}

case "${1:-}" in
  import) cmd_import ;;
  tauri-build) shift; cmd_tauri_build "$@" ;;
  sign-services) cmd_sign_services ;;
  verify-resources) cmd_verify_resources ;;
  verify-app) cmd_verify_app "${2:-}" ;;
  notarize-dmg) cmd_notarize_dmg "${2:-}" ;;
  cleanup) cmd_cleanup ;;
  *) echo "用法见 $0 文件头" >&2; exit 2 ;;
esac
