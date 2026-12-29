// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。和 moonsaged 说话只在这个模块：连控制口、算托盘四态、提权跑 moonsage 命令、解析诊断报告。
// 前端只走 services/cmds.ts，托盘只调这里的接口（Z8c 方案第一节 3、第四节）。

pub mod autocfg;
pub mod bundle;
pub mod controller_secret;
pub(crate) mod core_heal;
pub(crate) mod core_liveness;
pub mod ctl;
#[cfg(windows)]
pub(crate) mod ctl_win;
#[cfg(all(test, unix))]
mod deb_scripts_tests;
pub mod devices;
pub mod doctor;
pub mod enroll;
#[cfg(target_os = "macos")]
pub mod exit_fallback;
#[cfg(unix)]
pub mod file_digest;
pub mod guard;
pub mod killswitch;
#[cfg(windows)]
pub mod leftover_win;
pub mod linux_apart;
pub mod linux_desktop;
pub mod linux_privileged_args;
#[cfg(any(target_os = "linux", all(test, unix)))]
pub(crate) mod linux_update;
pub mod migrate;
pub(crate) mod pac_handoff;
pub mod poller;
pub mod privileged;
mod privileged_args;
#[cfg(target_os = "linux")]
mod privileged_linux;
#[cfg(windows)]
mod privileged_win;
pub(crate) mod reattach;
#[cfg(test)]
mod reattach_tests;
pub mod refresh;
mod service_update;
pub mod settings;
pub mod tray_icon;
pub mod tray_ks;
pub mod tray_menu;
#[cfg(all(target_os = "macos", feature = "moonsage-e2e"))]
pub mod tray_probe;
pub mod tray_state;
pub mod tray_text;
#[cfg(target_os = "linux")]
pub mod tun_watch_linux;
pub mod update_sources;
#[cfg(all(target_os = "macos", feature = "moonsage-e2e"))]
pub mod window_probe;
pub mod window_theme;
