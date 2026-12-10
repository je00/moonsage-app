#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-only
# MoonSage 新加，2026-11（92 审查低 8，moonsage 仓库 docs/client/linux-desktop-方案.md E4）：deb 的 postrm。
# 只在 purge 时清特权服务的状态目录 /var/lib/moonsage-service（期望状态、运行配置的副本、日志、active-owner.json；
# 卸载程序只删 bin/、cores/）。不清的话重装 deb、跑完设置以后，特权服务会照旧状态开机就起内核。
# remove、upgrade、failed-upgrade、abort-*、disappear：什么都不动。
# 只删真目录：是链接、不在都不删；--one-file-system 不跨进别的挂载。moonsaged 的东西（/etc/moonsage 等）不碰。
# 特权服务还在跑（prerm 里卸载程序失败了、照样卸了包）就不删（92b 复看低 N4）：不然把服务程序、内核从跑着的服务底下删掉，
# 留下一个下次开机起不来的单元。打一行说怎么手动收。没跑 systemd 的机器上当它不在跑。
# 下面几个路径只在题里换（App 仓库 deb_scripts_tests.rs），不读环境变量。
STATE=/var/lib/moonsage-service
RM=/bin/rm
SYSTEMCTL=/usr/bin/systemctl
SYSTEMD_RUN=/run/systemd/system

say() { printf 'MoonSage：%s\n' "$*" >&2; }

service_running() {
  [ -d "$SYSTEMD_RUN" ] || return 1
  "$SYSTEMCTL" is-active --quiet moonsage-service.service
}

case "${1:-}" in
  purge)
    if [ -d "$STATE" ] && [ ! -L "$STATE" ]; then
      if service_running; then
        say "特权服务 moonsage-service 还在跑，没删 $STATE。要收干净：sudo systemctl disable --now moonsage-service，sudo rm -f /etc/systemd/system/moonsage-service.service，sudo systemctl daemon-reload，再 sudo rm -rf --one-file-system $STATE"
      else
        "$RM" -rf --one-file-system "$STATE" || true
      fi
    fi
    ;;
  *) ;;
esac
exit 0
