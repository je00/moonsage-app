#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-only
# MoonSage 新加，2026-11（92，moonsage 仓库 docs/client/linux-desktop-方案.md E4）：deb 的 prerm。
#
# 按 $1 分（审查一轮中 2、二轮低 4）：
#   upgrade、failed-upgrade、deconfigure：什么都不动（dpkg 升级也跑 prerm；特权服务和内核照跑，TUN 不断）。
#   remove：
#     1. /usr/local/bin/moonsage 不在：有断网保护的表 inet moonsage 就拒卸（退 1），提示手工删（这时表没有主人，删是持久的）；
#        没表往下卸。
#     2. 在：一律跑 moonsage killswitch off --offline（它自己判有没有事，没事退 0）。照退出码走（moonsage 仓库 102 定死的接口）：
#          0：关了或本来就关，往下卸；
#          2：用法错，只会是旧版 moonsage 不认 --offline（装回 0.6.0 以后再卸）：照第 1 条看表；
#          别的：拒卸（退 1），把它的话原样打出来。
#     3. 卸特权服务（它停内核、拿掉单元）。moonsaged 不卸，内网照通（要卸用 sudo moonsage uninstall）。
#   看不出有没有表（nft 问不了）：不猜，拒卸。
# 不删表、不碰 moonsaged 的状态文件：只删内核里的表、状态文件还开着的话，moonsaged 一拉起来、下次开机，表就回来（审查二轮阻断 1）。
# 下面几个路径只在题里换（App 仓库 deb_scripts_tests.rs），不读环境变量。
MOONSAGE=/usr/local/bin/moonsage
NFT=/usr/sbin/nft
SERVICE_UNINSTALL=/usr/bin/moonsage-service-uninstall

say() { printf 'MoonSage：%s\n' "$*" >&2; }

# 有表退 0、没表退 1、看不出退 2
table_state() {
  tables=$("$NFT" list tables 2>/dev/null) || return 2
  printf '%s\n' "$tables" | grep -qx 'table inet moonsage' && return 0
  return 1
}

# 表在（或看不出）就拒卸
refuse_if_table() {
  table_state
  case $? in
    1) return 0 ;;
    0)
      say "断网保护的表（nft 的 inet moonsage）还在，可它的主人 moonsage 不在或太旧，卸了 MoonSage 以后没人管它。"
      say "先手工删掉再卸：sudo nft delete table inet moonsage"
      ;;
    *) say "看不出断网保护的表在不在（nft list tables 失败），不卸。修好 nft 再卸，或先 sudo nft delete table inet moonsage" ;;
  esac
  exit 1
}

case "${1:-}" in
  remove) ;;
  *) exit 0 ;;
esac

if [ -x "$MOONSAGE" ]; then
  out=$("$MOONSAGE" killswitch off --offline 2>&1)
  rc=$?
  case $rc in
    0) ;;
    2) refuse_if_table ;;
    *)
      [ -n "$out" ] && printf '%s\n' "$out" >&2
      say "关不掉断网保护（moonsage killswitch off --offline 退 $rc），不卸：卸了以后表没人管，外网会一直断着。照上面的话处理完再卸。"
      exit 1
      ;;
  esac
  [ -n "$out" ] && printf '%s\n' "$out" >&2
else
  refuse_if_table
fi

"$SERVICE_UNINSTALL" || say "卸特权服务没成（$SERVICE_UNINSTALL），接着卸包；剩下的服务单元可以 sudo systemctl disable --now moonsage-service 再删"
exit 0
