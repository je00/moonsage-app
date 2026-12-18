#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-only
# MoonSage 新加，2026-11（92，moonsage 仓库 docs/client/linux-desktop-方案.md E3「两次提权」第 1 次、E4）：deb 的 postinst。
# 只放文件（dpkg 放）、polkit 动作文件（dpkg 放，polkitd 自己会读）、systemctl daemon-reload。
# 不装 AmneziaWG（dpkg 这时锁着，装它要再跑包管理器）、不装特权服务、不装 moonsaged：新设备由向导设置，App 更新由已认证的 desktop-update 在 dpkg 解锁后继续设置。
# abort-remove（prerm 拒卸以后 dpkg 跑它）、abort-upgrade、abort-deconfigure：什么都不做。
# 下面两个路径只在题里换（App 仓库 deb_scripts_tests.rs），不读环境变量。
SYSTEMCTL=/usr/bin/systemctl
SYSTEMD_RUN=/run/systemd/system

case "${1:-}" in
  configure)
    # 没跑 systemd 的机器（编包的 WSL、容器）上跳过，不让装包失败
    if [ -d "$SYSTEMD_RUN" ]; then
      "$SYSTEMCTL" daemon-reload || true
    fi
    ;;
  *) ;;
esac
exit 0
