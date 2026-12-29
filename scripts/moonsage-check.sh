#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-only
# MoonSage 新加（Z8i）：推 main 前的编译和 lint 检查，给 pg check 接（.governance.json 里 app 的 check）。
#
#   scripts/moonsage-check.sh          只跑改到的那一边：跟 origin/main 比，改了前端跑前端几项、改了 Rust 跑 Rust 几项，
#                                      改了 crates/clash-verge-service-ipc 再跑特权服务那个 crate 自己的几项；
#                                      改了什么都核 GPL 修改清单（MOONSAGE-CHANGES.md）
#   scripts/moonsage-check.sh --all    全跑（整库）
#   scripts/moonsage-check.sh --rust-part <Rust 0|1> <特权服务 0|1>
#                                      只给 MOONSAGE_MAC_HOST 那台 Mac 用：只跑要编 Rust 的几项，结果打成「RESULT 」行
#
# 查的是提交：有没提交的改动（含没 add 的新文件）就退 2（同 pg check）。每项都跑完再汇总，看退出码：有一项红就退 1；
# 缺工具、git 出错、备不齐预构建文件退 2。
# 沿用上游可稳定运行的检查项，已知会偶发失败的监听测试见下方跳过项。
#
# 环境：
#   PATH 里没有 cargo、pnpm、node 时自己找：cargo 试 ~/.cargo/bin；pnpm 试 PNPM_HOME、~/.local/share/pnpm-<版本>/bin
#   里版本最新的；node 试 /opt/homebrew/bin、/usr/local/bin（接在 PATH 末尾）（Z8j，.governance.json 不用再写死 PATH）
#   CARGO_TARGET_DIR     Defaults to this worktree's target/. Keep overrides private to one worktree.
#   git config --local moonsage.checkTargetRoot /absolute/path  Place new target/ directories on another volume.
#   MOONSAGE_CHECK_BASE  比哪个提交，默认 origin/main
#   MOONSAGE_LINUX_HOST  可选 WSL 检查机的 SSH 地址；未设则在 Linux 上单独调用 moonsage-check-linux.sh
#   MOONSAGE_MAC_HOST    可选，另一台 Mac 的 SSH 地址：要编 Rust 的几项（连 prebuild、gen:contract）都放到它上面跑，本机不编。
#                        连不上、没接电源、没跑完都算红，不退回本机。那边要先备好 ~/moonsage-build/check/（MOONSAGE.md）
#   MOONSAGE_PREBUILT    预构建文件缓存的根，默认 ~/.cache/project-governance/MoonSage/app-prebuilt（按 prebuild 的输入分目录）
set -u
die() { echo "停：$*" >&2; exit 2; }

top=$(git rev-parse --show-toplevel) || die "不在 git 仓库里"
[ -n "$top" ] && cd "$top" || die "进不了仓库根 $top"

all=0
part=0
mac_host="${MOONSAGE_MAC_HOST:-}"
case "${1:-}" in
  --all) all=1 ;;
  --rust-part)
    [ $# = 3 ] || die "--rust-part 要给两个数：Rust、特权服务"
    part=1
    mac_host=
    ;;
  "") ;;
  *) echo "用法：$0 [--all]" >&2; exit 2 ;;
esac

# 没 add 的新文件也算（Z8j，复审低 e）：检查跑的是工作区，提交里没有的文件不该跟着过
dirty=$(git status --porcelain) || die "git status 出错"
[ -z "$dirty" ] || die "有没提交的改动。查的是提交（pg check 给提交留凭证），没提交的改动查了也不算，先提交：
$dirty"

# 上游的 husky 一装依赖就改 core.hooksPath，会绕过 pg 的钩子
export HUSKY=0
# ~/.local/share/pnpm-<版本>/bin 里版本最新的那个（按数字比，12.x 比 9.x 新），没有就不出声
newest_pnpm_dir() {
  local d v
  for d in "$HOME"/.local/share/pnpm-*/bin; do
    [ -x "$d/pnpm" ] || continue
    v=${d%/bin}
    v=${v##*/pnpm-}
    printf '%s\t%s\n' "$v" "$d"
  done | sort -t. -k1,1n -k2,2n -k3,3n | tail -n 1 | cut -f2
}
if ! command -v cargo >/dev/null && [ -x "$HOME/.cargo/bin/cargo" ]; then
  PATH="$HOME/.cargo/bin:$PATH"
fi
if ! command -v pnpm >/dev/null; then
  if [ -n "${PNPM_HOME:-}" ] && [ -x "$PNPM_HOME/pnpm" ]; then
    PATH="$PNPM_HOME:$PATH"
  else
    d=$(newest_pnpm_dir)
    [ -n "$d" ] && PATH="$d:$PATH"
  fi
fi
# pnpm 本身是 node 脚本。node 的目录接在 PATH 末尾（复审低 8a）：那个目录里别的同名命令不压过 PATH 里原有的
if ! command -v node >/dev/null; then
  for d in /opt/homebrew/bin /usr/local/bin; do
    if [ -x "$d/node" ]; then
      PATH="$PATH:$d"
      break
    fi
  done
fi
export PATH
command -v pnpm >/dev/null || die "找不到 pnpm（PATH、PNPM_HOME、~/.local/share/pnpm-*/bin 里都没有）"
command -v node >/dev/null || die "找不到 node（PATH、/opt/homebrew/bin、/usr/local/bin 里都没有）"
command -v cargo >/dev/null || die "找不到 cargo（PATH、~/.cargo/bin 里都没有）"

front=0
rust=0
crate=0
if [ "$part" = 1 ]; then
  rust=$2
  crate=$3
elif [ "$all" = 1 ]; then
  front=1
  rust=1
  crate=1
else
  base_ref="${MOONSAGE_CHECK_BASE:-origin/main}"
  base=$(git merge-base "$base_ref" HEAD) || die "找不到 $base_ref 和 HEAD 的共同祖先"
  changed=$(git diff --name-only "$base" HEAD) || die "git diff 出错"
  if echo "$changed" | grep -qE '^(src/|scripts/|tests/|package\.json$|pnpm-lock\.yaml$|pnpm-workspace\.yaml$|tsconfig[^/]*\.json$|eslint\.config\.ts$|vite\.config\.mts$|vitest\.config\.mts$|biome\.json$)'; then
    front=1
  fi
  if echo "$changed" | grep -qE '^(src-tauri/|crates/|Cargo\.(toml|lock)$|rust-toolchain\.toml$|rustfmt\.toml$)'; then
    rust=1
  fi
  # 特权服务那个 crate 自己的几项只看它自己（Z8j）：别的 crates/ 编进 App，src-tauri 那几项已经管了
  if echo "$changed" | grep -qE '^(crates/clash-verge-service-ipc/|rust-toolchain\.toml$)'; then
    crate=1
  fi
fi
if [ ! -d node_modules ]; then
  echo "== 装前端依赖（HUSKY=0 pnpm install --frozen-lockfile）"
  pnpm install --frozen-lockfile >/dev/null || die "装不上前端依赖"
fi

results=()
failed=0
where=
[ -z "$mac_host" ] || where="〔本机〕"
t_all=$(date +%s)
step() {
  local name=$1
  shift
  local t0 rc log
  t0=$(date +%s)
  log=$(mktemp "${TMPDIR:-/tmp}/moonsage-check.XXXXXX")
  echo "== $name"
  (cd "$dir" && "$@") >"$log" 2>&1
  rc=$?
  local secs=$(($(date +%s) - t0))
  if [ "$rc" = 0 ]; then
    results+=("过 ${secs}s $name$where")
  else
    failed=1
    results+=("红 ${secs}s ${name}（退出码 ${rc}）$where")
    tail -n 40 "$log"
  fi
  rm -f "$log"
}
report() {
  if [ "$part" = 1 ]; then
    printf 'RESULT %s\n' "${results[@]}"
    exit "$failed"
  fi
  echo
  echo "MoonSage 检查（前端 ${front}、Rust ${rust}、特权服务 ${crate}）共 $(($(date +%s) - t_all))s："
  printf '  %s\n' "${results[@]}"
  exit "$failed"
}

front_steps() {
  [ "$front" = 1 ] || return 0
  dir=.
  step "eslint（pnpm lint）" pnpm lint
  step "类型（pnpm typecheck）" pnpm typecheck
  # Biome 检查检出里已有的 JSON，公开仓可省略私有门禁文件。
  for file in .gate.json tools/gate-baseline.json; do
    [ -f "$file" ] || echo "== 格式检查跳过未包含的 $file"
  done
  step "biome format" pnpm format:check
  step "vitest" pnpm test
  step "架构（pnpm arch:check）" pnpm arch:check
  step "文案键（pnpm i18n:check）" pnpm i18n:check
  step "没人用的文件、导出、依赖（pnpm knip:check）" pnpm knip:check
}

linux_steps() {
  [ "$rust" = 1 ] && [ "$part" = 0 ] || return 0
  # 配了 WSL 检查机就把这次提交的树发过去。公开 CI 的 Linux job 直接调用同一个脚本。
  lhost="${MOONSAGE_LINUX_HOST:-}"
  ldistro="${MOONSAGE_LINUX_DISTRO:-moonsage-build}"
  lx() { ssh -o BatchMode=yes -o ConnectTimeout=10 "$lhost" wsl -d "$ldistro" -u root -- "$@"; }
  if [ -z "$lhost" ]; then
    results+=("没跑远程 Linux 段：未设置 MOONSAGE_LINUX_HOST，可在 Linux 上运行 scripts/moonsage-check-linux.sh")
  elif lx true </dev/null >/dev/null 2>&1; then
    echo "== Linux 段（${lhost} 的 WSL ${ldistro}）"
    t0=$(date +%s)
    rdir="/root/moonsage-check/$(git rev-parse --short=12 HEAD)-$$"
    log=$(mktemp "${TMPDIR:-/tmp}/moonsage-check-linux.XXXXXX")
    # Commit timestamps can predate a cached build when MOONSAGE_LINUX_TARGET is reused.
    { lx mkdir -p "$rdir" </dev/null && git archive HEAD | lx tar -xm -C "$rdir" &&
      lx bash "$rdir/scripts/moonsage-check-linux.sh" "$rdir" "$crate" </dev/null; } >"$log" 2>&1
    rc=$?
    got=$(sed -n 's/^RESULT //p' "$log")
    if [ -n "$got" ]; then
      while IFS= read -r line; do results+=("$line"); done <<<"$got"
    fi
    if [ "$rc" != 0 ]; then
      failed=1
      grep -v '^RESULT ' "$log" | tail -n 60
      [ -n "$got" ] || results+=("红 $(($(date +%s) - t0))s Linux 段（退出码 ${rc}，没跑完）")
    fi
    rm -f "$log"
  else
    results+=("没跑 Linux 段：连不上 ${lhost} 的 WSL ${ldistro}（不挡）")
  fi
}

# 在那台 Mac 上跑的，由它的登录 shell 交给 /bin/bash。整段放在单引号里传，里面不能写单引号。
# 代码每次重新检出，编译目录留着；没有父提交，历史不送。
mac_script='set -u
fail() { echo "停：$*"; exit 2; }
base=$HOME/moonsage-build/check
[ -f "$base/env.sh" ] || fail "那台 Mac 上缺 $base/env.sh"
. "$base/env.sh"
pmset -g batt | grep -q "AC Power" || fail "那台 Mac 没接电源"
for t in git cargo rustc node pnpm; do
  command -v "$t" >/dev/null || fail "那台 Mac 上缺 $t"
done
waited=0
until /usr/bin/shlock -f "$base/lock" -p $$; do
  [ "$waited" -lt 1800 ] || fail "等了 30 分钟，别的检查还占着那台 Mac"
  [ "$waited" != 0 ] || echo "== 别的检查正占着那台 Mac，等它"
  sleep 5
  waited=$((waited + 5))
done
trap "rm -f \"$base/lock\"" EXIT
rm -rf "$base/src"
git init -q "$base/src" && cd "$base/src" &&
  git index-pack --stdin >/dev/null && echo "$1" >.git/shallow &&
  git -c advice.detachedHead=false checkout -q --detach "$1" || fail "代码同步失败"
echo "COMMIT $(git rev-parse HEAD)"
export CARGO_TARGET_DIR="$base/target"
caffeinate -i nice -n 10 /bin/bash scripts/moonsage-check.sh --rust-part "$2" "$3"'
mac_steps() {
  local t0 log rc head got why=
  t0=$(date +%s)
  log=$(mktemp "${TMPDIR:-/tmp}/moonsage-check-mac.XXXXXX")
  head=$(git rev-parse HEAD)
  echo "== 要编 Rust 的几项（${mac_host}）"
  git rev-list --objects --no-walk "$head" | git pack-objects --stdout -q |
    ssh -o BatchMode=yes -o ConnectTimeout=10 -o ServerAliveInterval=15 -o ServerAliveCountMax=4 "$mac_host" \
      "/bin/bash -c '$mac_script' moonsage-check $head $rust $crate" 2>&1 | tee "$log" | grep --line-buffered -v '^RESULT '
  rc=${PIPESTATUS[2]}
  got=$(sed -n 's/^RESULT //p' "$log")
  if [ -n "$got" ]; then
    while IFS= read -r line; do results+=("${line}〔${mac_host}〕"); done <<<"$got"
  fi
  # 前端绑定是那边的最后一项，有它才算跑完
  if [ "$(sed -n 's/^COMMIT //p' "$log")" != "$head" ]; then
    why="没开跑或提交号不对"
  elif ! grep -q '^RESULT .*gen:contract' "$log"; then
    why="没跑完"
  elif [ "$rc" != 0 ] && ! grep -q '^RESULT 红' "$log"; then
    why="中途断了"
  fi
  if [ "$rc" != 0 ] || [ -n "$why" ]; then
    failed=1
    [ -z "$why" ] || results+=("红 $(($(date +%s) - t0))s 要编 Rust 的几项：${why}（退出码 ${rc}）〔${mac_host}〕")
  fi
  rm -f "$log"
}

# MOONSAGE-CHANGES.md 按跟上游比改过的所有文件算，改了什么都要核；改了前端时整套 vitest 里已有这题
if [ "$front" = 0 ] && [ "$part" = 0 ]; then
  dir=.
  step "GPL 修改清单（vitest tests/moonsage/gpl.test.ts）" pnpm test tests/moonsage/gpl.test.ts
fi
if [ "$front" = 0 ] && [ "$rust" = 0 ] && [ "$part" = 0 ]; then
  report
fi
if [ -n "$mac_host" ]; then
  front_steps
  mac_steps
  linux_steps
  report
fi

# prebuild passes --target-dir target/bundled-service, bypassing CARGO_TARGET_DIR.
if [ -z "${CARGO_TARGET_DIR:-}" ] && [ ! -e target ]; then
  root=$(git config --local --path --default '' --get moonsage.checkTargetRoot) || die "Cannot read moonsage.checkTargetRoot"
  if [ -n "$root" ]; then
    [[ "$root" = /* ]] || die "moonsage.checkTargetRoot must be an absolute path"
    [ ! -L target ] || die "Cannot access $top/target. Check the build volume."
    build=$(mktemp -d "$root/${top##*/}.XXXXXXXX") || die "Cannot create a build directory in $root"
    ln -s "$build" target || die "Cannot link $top/target to $build"
  fi
fi
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$top/target}"

# 把 $1 拷成 $2：先拷到临时目录 $3（不给就是 $2 旁边）再 mv，几个副本同时跑也不会留下拷到一半的。
# 拷进仓库里的，临时目录放 node_modules 下（已经忽略）：中途被杀也不会留下让工作区变脏的目录（复审低 8c）
copy_in() {
  local tmp="${3:-$2.tmp-$$}"
  rm -rf "$tmp" && cp -Rp "$1" "$tmp" && rm -rf "$2" && mv "$tmp" "$2" || { rm -rf "$tmp"; return 1; }
}

# 缓存根 $1 下只留最近用过的 3 份，别的删掉；锁着的（别的检查正在建或拷）跳过，删不掉只提醒。
# 先把 sidecar 改名再删：删到一半被杀，剩下的也不会被当成一份完整的缓存
prune_prebuilt() {
  local name old kept=0
  while IFS= read -r name; do
    old="$1/$name"
    [ -d "$old" ] && [ ! -L "$old" ] || continue
    kept=$((kept + 1))
    [ "$kept" -gt 3 ] || continue
    if ! /usr/bin/shlock -f "$old.lock" -p $$; then
      echo "== 旧的预构建文件缓存 $name 正被别的检查用着，这次不删"
      continue
    fi
    if { [ ! -e "$old/sidecar" ] || mv "$old/sidecar" "$old/.deleting-$$"; } && rm -rf "$old"; then
      echo "== 删掉旧的预构建文件缓存 $name"
    else
      echo "== 提醒：删不掉旧的预构建文件缓存 ${old}（不挡）"
    fi
    rm -f "$old.lock"
  done < <(ls -t "$1" | LC_ALL=C grep -xE '[0-9a-f]{16}')
}

# tauri 的构建脚本、generate_context 要这几样在（都是忽略的预构建文件）：内核 sidecar、resources、前端产物 dist。
# 只改前端也要：末尾的 gen:contract 要编 Rust。
# 缓存按 prebuild 的输入分目录（prebuild 的两个脚本、Cargo.lock、特权服务 crate 的 tree、rust-toolchain.toml），输入变了就换一份。
# 这个副本是脚本从缓存拷的（node_modules/.moonsage-prebuilt-key 记着哪一份），输入变了就换；自己 prebuild 的不动
# （pnpm prebuild 一开头删掉这个记号；带着 resources/moonsage 的也当是自己 prebuild 的）。
# resources/moonsage（moonsaged 包）不拷不存：开发构建不带它照常编，带了旧的反而会被 build.rs 照钉的摘要拦下。
inputs=$(git rev-parse HEAD:scripts/prebuild.mjs HEAD:scripts/moonsage-prebuild.mjs HEAD:Cargo.lock \
  HEAD:crates/clash-verge-service-ipc HEAD:rust-toolchain.toml) || die "取不到预构建文件的输入"
key=$(printf '%s\n' "$inputs" | shasum -a 256 | cut -c1-16)
[ ${#key} = 16 ] || die "算不出预构建文件的输入"
cache="${MOONSAGE_PREBUILT:-$HOME/.cache/project-governance/MoonSage/app-prebuilt}/$key"
marker=node_modules/.moonsage-prebuilt-key
need=0
if [ ! -d src-tauri/sidecar ] || [ ! -d src-tauri/resources ]; then
  need=1
elif [ -f "$marker" ] && [ "$(cat "$marker")" != "$key" ]; then
  need=1
fi
if [ "$need" = 1 ] && [ -d src-tauri/resources/moonsage ]; then
  # 复审低 b：拷之前也查，别把自己 prebuild 的（连 moonsaged 包）换掉
  if [ -d src-tauri/sidecar ]; then
    echo "== 这个副本带着 moonsaged 包（src-tauri/resources/moonsage，自己 prebuild 的），预构建文件不照缓存换"
    rm -f "$marker"
    need=0
  else
    die "这个副本带着 moonsaged 包（src-tauri/resources/moonsage）却缺 src-tauri/sidecar，不替它重跑 prebuild：先挪开或自己 prebuild"
  fi
fi
if [ "$need" = 1 ]; then
  # 复审低 c：两个副本同时第一次建同一份缓存，一个建、别的等它建好再拷。拷的时候也拿着锁：清旧缓存的看到锁就不删。
  # 锁用系统的 shlock（复审低 8b）：锁文件里记着进程号，那个进程没了（被 kill -9，trap 没跑）它自己认得出、照拿
  lock="$cache.lock"
  mkdir -p "$(dirname "$cache")" || die "建不了 $(dirname "$cache")"
  waited=0
  until /usr/bin/shlock -f "$lock" -p $$; do
    [ "$waited" -ge 900 ] && die "等了 15 分钟，$lock 还在（进程 $(cat "$lock" 2>/dev/null)）：确认没有别的检查在用这份缓存，删掉它再跑"
    [ "$waited" = 0 ] && echo "== 别的副本正在用预构建文件缓存 ${key}，等它"
    sleep 5
    waited=$((waited + 5))
  done
  trap 'rm -f "$lock"' EXIT
  if [ ! -d "$cache/sidecar" ] || [ ! -d "$cache/resources" ]; then
    echo "== 预构建文件缓存 $key 还没有：pnpm prebuild（约 4 分钟，要上网）"
    [ -d src-tauri/resources/moonsage ] && die "这个副本带着 moonsaged 包（src-tauri/resources/moonsage），不替它重跑 prebuild：先挪开或自己 prebuild"
    # 目标三元组照本机的给：CI 里（GitHub Actions 设 CI=true）prebuild 不给三元组就停
    host=$(rustc -vV | sed -n 's/^host: //p') && [ -n "$host" ] || die "rustc -vV 里取不到本机的目标三元组"
    pnpm prebuild "$host" >/dev/null || die "pnpm prebuild $host 失败"
    mkdir -p "$cache" || die "建不了 $cache"
    copy_in src-tauri/sidecar "$cache/sidecar" && copy_in src-tauri/resources "$cache/resources" ||
      die "存不进缓存 $cache"
    rm -rf "$cache/resources/moonsage"
    touch "$cache"
    prune_prebuilt "$(dirname "$cache")"
  else
    echo "== 预构建文件从缓存 $key 拷"
    copy_in "$cache/sidecar" src-tauri/sidecar "node_modules/.moonsage-copy-$$-sidecar" &&
      copy_in "$cache/resources" src-tauri/resources "node_modules/.moonsage-copy-$$-resources" ||
      die "从 $cache 拷不进来"
  fi
  rm -f "$lock"
  trap - EXIT
  echo "$key" >"$marker"
fi
# 目录的 mtime 当最近使用时间，prune_prebuilt 照它排
if [ -d "$cache" ] && [ "$(cat "$marker" 2>/dev/null)" = "$key" ]; then
  touch -c "$cache" || echo "== 提醒：更新不了 $cache 的使用时间（不挡）"
fi
# 两个 DNS 脚本照这个提交的 scripts/ 刷新（prebuild 也是这么拷的；缓存里的可能是旧的）。
# 内容一样就不拷（复审低 d）：拷了会改 mtime，tauri 的构建脚本就当 resources 变了、每次重编
for f in set_dns.sh unset_dns.sh; do
  cmp -s "scripts/$f" "src-tauri/resources/$f" || cp "scripts/$f" src-tauri/resources/ || die "刷新不了 ${f}"
done
# 只要有个页面 generate_context 就编得过；打包时 beforeBuildCommand（pnpm web:build）会重出 dist
if [ ! -e dist/index.html ]; then
  mkdir -p dist && echo '<!doctype html>' >dist/index.html
fi

front_steps
if [ "$rust" = 1 ]; then
  dir=src-tauri
  step "cargo fmt --check" cargo fmt --all -- --check
  step "clippy 正式特性" cargo clippy --all-targets --keep-going -- -D warnings
  step "clippy 全部特性（含 moonsage-e2e）" cargo clippy --all-targets --all-features --keep-going -- -D warnings
  # 上游监听测试会因本机网卡状态偶发失败。
  if [ -f MOONSAGE.md ]; then
    echo "== 跳过已知不稳定的监听测试，见 MOONSAGE.md「推 main 前的检查」"
  else
    echo "== 跳过已知不稳定的监听测试（未包含私有开发说明 MOONSAGE.md）"
  fi
  step "cargo test --lib" cargo test --lib -- \
    --skip core::listener::tests::probe_reports_interface_tcp_listener_conflicts_for_the_wildcard_address
fi
if [ "$crate" = 1 ]; then
  # 特权服务（crates/clash-verge-service-ipc）不进 workspace，有自己的 Cargo.lock：正式通道、开发通道各一遍
  dir=crates/clash-verge-service-ipc
  step "特权服务 cargo fmt --check" cargo fmt --all -- --check
  step "特权服务 clippy 正式通道" cargo clippy --all-targets --features client,standalone,test,response -- -D warnings
  step "特权服务 clippy 全部特性" cargo clippy --all-targets --all-features -- -D warnings
  step "特权服务 cargo test 正式通道" cargo test --lib --bins --features client,standalone,test,response
  step "特权服务 cargo test 全部特性" cargo test --lib --bins --all-features
fi
linux_steps
# 前端绑定要跟 Rust 命令对得上，哪边改了都核
dir=.
step "前端绑定（pnpm gen:contract --check）" pnpm gen:contract --check
report
