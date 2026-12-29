# MoonSage 的修改说明（特权服务）

本目录是 clash-verge-service-ipc（https://github.com/clash-verge-rev/clash-verge-service-ipc ，GPL-3.0）v2.7.7（提交 3ed2970）的派生，由 MoonSage 项目修改，修改从 2026-11-17 开始。许可证照旧是 GPL-3.0，见本目录的 LICENSE。

改了什么：服务身份改成 MoonSage 自己的（launchd 标签、helper 包、套接字、状态目录、程序名、令牌文件、只许一个内核的锁），和 Clash Verge 的服务一样都不共用；残留检查只认我们自己的 helper；不再卸 Clash Verge 老版的 helper，也不再挪它老版服务留下的状态文件；拷进临时目录、要以 root 跑的安装程序、服务、内核，拷完去掉 macOS 的隔离标记；提权跑安装程序时不带调用方的环境变量（起 osascript 时清掉，root 那边再 env -i）。

## 改过的文件（对比 v2.7.7）

每个文件改了哪几行，见 git 历史（`git log -- crates/clash-verge-service-ipc/<文件>`）。

- Cargo.lock
- Cargo.toml
- resources/info.plist.tmpl
- resources/installer.nsi
- src/bin/install_service.rs
- src/bin/installer/current.rs（MoonSage 新加）
- src/bin/installer/health.rs（MoonSage 新加）
- src/bin/installer/linux_update.rs（MoonSage 新加）
- src/bin/installer/mac_job.rs（MoonSage 新加）
- src/bin/installer/rollback_tests.rs（MoonSage 新加）
- src/bin/installer/rollout.rs（MoonSage 新加）
- src/bin/installer/unix_update.rs（MoonSage 新加）
- src/bin/installer/win_files.rs（MoonSage 新加）
- src/bin/installer/win_job.rs（MoonSage 新加）
- src/bin/installer/win_update.rs（MoonSage 新加）
- src/bin/service.rs
- src/bin/shared/mod.rs
- src/bin/uninstall_service.rs
- src/channel.rs
- src/client/mod.rs
- src/core/auth.rs
- src/core/command.rs
- src/core/desired.rs
- src/core/installation.rs
- src/core/launch.rs（MoonSage 新加）
- src/core/maintenance.rs
- src/core/manager.rs
- src/core/mod.rs
- src/core/owner.rs
- src/core/paths.rs
- src/core/paths/windows.rs
- src/core/proxy.rs
- src/core/reattach.rs（MoonSage 新加）
- src/core/runtime.rs
- src/core/runtime_generation/staging.rs
- src/core/server.rs
- src/core/status.rs
- src/core/structure.rs
- src/execution.rs
- src/execution_windows.rs
- src/execution_windows_lock.rs
- src/lib.rs
- src/management.rs
- tests/test_installer_arguments.rs
- tests/test_owner_lifecycle.rs
