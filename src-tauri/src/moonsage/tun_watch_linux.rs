// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。Linux 上盯着别的 mihomo 的虚拟网卡（92，moonsage 仓库 docs/client/linux-desktop-方案.md E6，审查二轮中 6）：
// 两个 mihomo 的 TUN 一起开会抢路由。拒开的条件是「有别的 mihomo 的 TUN 网卡在」（认法在 linux_apart::tun_peers），不是见到
// Clash Verge 的进程（它关着 TUN、内核还在跑时，端口错开以后并不撞）。
// - 开 TUN 前看一次（feat/config.rs 的 patch_verge 调 refuse_if_peer）：在就拒、照实说；
// - 开着 TUN 时一直盯着（poller 每 2 秒调 tick）：我们先起、Clash Verge 后起又开了 TUN 那种，App 里的提示、系统通知、托盘那一行、
//   「内网」页的状态卡都报出来。不替用户关它的 TUN、不杀它的进程。

use super::linux_apart::{Link, our_device, tun_peers};
use super::tray_text::Text;
use crate::config::Config;
use crate::process::AsyncHandler;
use clash_verge_logging::{Type, logging};
use parking_lot::RwLock;

/// 这会儿看到的别的 mihomo 的 TUN（我们的 TUN 开着时才看；关着是空）。
static CONFLICT: RwLock<Vec<String>> = RwLock::new(Vec::new());

/// 给人看的那句（App 里的提示、拒开时的报错用同一句）。
pub fn conflict_msg(names: &[String]) -> String {
    Text::with(
        "moonsage.tray.tun.conflict",
        "names",
        names.join(&Text::plain("moonsage.listSep").render()),
    )
    .render()
}

/// 读本机的网卡：/sys/class/net 下每张，tun_flags 在就是 tun 设备；地址从 `ip -4 -o addr show` 取（读不到就当没地址）。
pub fn links() -> Vec<Link> {
    let mut out: Vec<Link> = std::fs::read_dir("/sys/class/net")
        .map(|rd| {
            rd.filter_map(Result::ok)
                .map(|e| {
                    let name = e.file_name().to_string_lossy().into_owned();
                    Link {
                        tun: e.path().join("tun_flags").exists(),
                        name,
                        v4: Vec::new(),
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let addrs = super::privileged::clean_command("ip")
        .args(["-4", "-o", "addr", "show"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    // 「5: Mihomo    inet 198.18.0.1/30 brd 198.18.0.3 scope global Mihomo\       valid_lft forever …」
    for line in addrs.lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() < 4 || f[2] != "inet" {
            continue;
        }
        let Some(ip) = f[3].split('/').next().and_then(|a| a.parse().ok()) else {
            continue;
        };
        if let Some(l) = out.iter_mut().find(|l| l.name == f[1]) {
            l.v4.push(ip);
        }
    }
    out
}

/// 现在有没有别的 mihomo 的 TUN（不管我们的开没开）。我们自己那张按这次合成配置里 tun.device 的实际值认（审查低 1）。
pub async fn peers_now() -> Vec<String> {
    let ours = Config::runtime()
        .await
        .latest_arc()
        .config
        .as_ref()
        .and_then(our_device);
    AsyncHandler::spawn_blocking(move || tun_peers(&links(), ours.as_deref()))
        .await
        .unwrap_or_default()
}

/// 最近一次看到的（「内网」页状态卡、托盘那一行用）。
pub fn current() -> Vec<String> {
    CONFLICT.read().clone()
}

/// 开 TUN 前问：有别的 mihomo 的 TUN 就拒。
pub async fn refuse_if_peer() -> anyhow::Result<()> {
    let peers = peers_now().await;
    if peers.is_empty() {
        return Ok(());
    }
    *CONFLICT.write() = peers.clone();
    let msg = conflict_msg(&peers);
    // 托盘、快捷键开的不弹报错（上游只记日志），这里给一条 App 里的提示
    crate::core::handle::Handle::notice(crate::core::notify::NoticeStatus::Info, msg.clone());
    anyhow::bail!("{msg}")
}

/// poller 每 2 秒调：我们的 TUN 开着时看一次，新冒出来的报一次（App 里的提示加系统通知），没了就清掉。
pub async fn tick() {
    let on = Config::verge().await.latest_arc().enable_tun_mode.unwrap_or(false);
    let now = if on { peers_now().await } else { Vec::new() };
    let before = std::mem::replace(&mut *CONFLICT.write(), now.clone());
    if now.is_empty() || now == before {
        return;
    }
    let msg = conflict_msg(&now);
    logging!(warn, Type::Core, "{msg}");
    crate::core::handle::Handle::notice(crate::core::notify::NoticeStatus::Info, msg.clone());
    use tauri_plugin_notification::NotificationExt as _;
    if let Err(e) = crate::core::handle::Handle::app_handle()
        .notification()
        .builder()
        .title("MoonSage")
        .body(msg)
        .show()
    {
        logging!(warn, Type::Core, "System notification was not sent: {e}");
    }
}
