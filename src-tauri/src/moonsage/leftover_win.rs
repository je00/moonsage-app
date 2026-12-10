// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。Windows 上次退出没改回的系统代理（Z9c，Z9 方案 D10、WG8）：App 正常退出、关机时上游先关代理再停
// 内核（Z9c 上机 cvx 核过关机那条）；被强杀时代理留着、指着我们的 mixed 口，外网就断了。Windows 的系统代理是按用户的
// （WinINet），改回不要管理员，所以不出 macOS 那个「修复」对话框：启动时（还没起内核、没设代理）认出来，等内核起来以后，
// App 没开「系统代理」就以当前用户改回、发一条通知；开着的话上游自己会重设，不用管。

use super::tray_text::Text;
use std::sync::atomic::{AtomicBool, Ordering};

static LEFT_AT_START: AtomicBool = AtomicBool::new(false);

/// 系统代理是不是指着本机的 port（纯函数，单元题测）：开着、地址是 127.0.0.1、localhost 或 [::1] 上的这个口；按协议分开写的
/// （http=…;https=…）有一项是就算。
pub fn proxy_is_ours(enable: u32, server: &str, port: u16) -> bool {
    if enable == 0 || port == 0 {
        return false;
    }
    server.split(';').map(str::trim).any(|item| {
        let addr = item.split_once('=').map_or(item, |(_, a)| a);
        let addr = addr.strip_prefix("http://").unwrap_or(addr);
        ["127.0.0.1", "localhost", "[::1]"]
            .iter()
            .any(|h| addr.eq_ignore_ascii_case(&format!("{h}:{port}")))
    })
}

fn read_proxy() -> Option<(u32, String)> {
    let k = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings")
        .ok()?;
    let enable: u32 = k.get_value("ProxyEnable").unwrap_or(0);
    let server: String = k.get_value("ProxyServer").unwrap_or_default();
    Some((enable, server))
}

async fn our_port() -> u16 {
    let v = crate::config::Config::verge().await.latest_arc().verge_mixed_port;
    match v {
        Some(p) => p,
        None => crate::config::Config::clash().await.latest_arc().get_mixed_port(),
    }
}

/// 起内核、设代理之前调（utils/resolve）：记下系统代理是不是还指着我们的口。Clash Verge 开着时不算（那是它的）。
pub async fn note_startup_state() {
    let port = our_port().await;
    let left = crate::process::AsyncHandler::spawn_blocking(move || {
        !super::migrate::clash_verge_running_now() && read_proxy().is_some_and(|(e, s)| proxy_is_ours(e, &s, port))
    })
    .await
    .unwrap_or(false);
    LEFT_AT_START.store(left, Ordering::Release);
}

/// 内核起来以后调：上次留下的代理，App 没开「系统代理」就改回、发通知；开着就交给上游（它已经按设置重设了）。
pub async fn clear_startup_leftovers() {
    use clash_verge_logging::{Type, logging};
    if !LEFT_AT_START.swap(false, Ordering::AcqRel) {
        return;
    }
    let enabled = crate::config::Config::verge()
        .await
        .latest_arc()
        .enable_system_proxy
        .unwrap_or(false);
    if enabled {
        logging!(
            info,
            Type::Setup,
            "The system proxy was left set at the last exit; System Proxy is on this time, so it was reset from the settings"
        );
        return;
    }
    match crate::core::proxy_control::clear_locally_after_failed_stop().await {
        Ok(()) => {
            logging!(info, Type::Setup, "Restored the system proxy left set at the last exit");
            crate::core::handle::Handle::notice(
                crate::core::notify::NoticeStatus::Info,
                Text::plain("moonsage.leftover.win.restored").render(),
            );
        }
        Err(e) => {
            logging!(
                warn,
                Type::Setup,
                "Cannot restore the system proxy left set at the last exit: {e:#}"
            );
            crate::core::handle::Handle::notice(
                crate::core::notify::NoticeStatus::Info,
                Text::plain("moonsage.leftover.win.notRestored").render(),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ours() {
        assert!(proxy_is_ours(1, "127.0.0.1:7897", 7897));
        assert!(proxy_is_ours(1, "http=127.0.0.1:7897;https=127.0.0.1:7897", 7897));
        assert!(proxy_is_ours(1, "LOCALHOST:7897", 7897));
        assert!(!proxy_is_ours(0, "127.0.0.1:7897", 7897));
        assert!(!proxy_is_ours(1, "127.0.0.1:7890", 7897));
        assert!(!proxy_is_ours(1, "10.0.0.1:7897", 7897));
        assert!(!proxy_is_ours(1, "127.0.0.1:78970", 7897));
        assert!(!proxy_is_ours(1, "", 7897));
    }
}
