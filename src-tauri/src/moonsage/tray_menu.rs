// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。托盘菜单里的「内网」一组：一行状态、「内网线路」子菜单（自动、只用 UDP、只用 TCP），
// 断网保护的勾选和临时直连（Z8k，tray_ks.rs）。设计「电脑界面」托盘那一行、Z7 设计稿 MenuBar。
// 文字走 i18n（Z8k 起，原来只有中文）：键在 crates/clash-verge-i18n/locales/moonsage/，不往上游的语言文件里加（每月合上游少冲突）。
// 状态那一行连不上时的那句是 moonsaged 客户端给的原文（ctl.rs 的 CtlError::message），不翻。

use super::poller::{self, Snapshot};
use super::privileged::{self, Action, Outcome, Pin};
use super::tray_ks;
use super::tray_state::TrayState;
use super::tray_text::Text;
use crate::process::AsyncHandler;
use anyhow::Result;
use clash_verge_logging::{Type, logging};
use tauri::menu::{CheckMenuItem, IsMenuItem, MenuItem, Submenu};
use tauri::{AppHandle, Wry};

/// Linux（92 E9）：「临时直连中……」那一项的句柄。倒计时每秒只改它的字：整份菜单重建会把正开着的菜单关掉（Lima z92 上
/// 撞到：临时直连时托盘菜单点不开）。
#[cfg(target_os = "linux")]
static KS_EXTRA: parking_lot::Mutex<Option<MenuItem<Wry>>> = parking_lot::Mutex::new(None);

/// Linux：照快照把临时直连那一项的字（带倒计时）写上；没有那一项什么都不做。
#[cfg(target_os = "linux")]
pub fn refresh_ks_countdown(snap: &Snapshot) {
    let m = tray_ks::with_countdown(
        tray_ks::menu(snap, tray_ks::busy()),
        tray_ks::countdown(snap, poller::now_ms()).as_deref(),
    );
    if let (Some(item), Some((text, _))) = (KS_EXTRA.lock().as_ref(), &m.extra)
        && let Err(e) = item.set_text(text.render())
    {
        logging!(warn, Type::Tray, "Cannot update the tray countdown: {e}");
    }
}

const KEEP_ALIVE_ID: &str = "moonsage_quit_keep_alive";

pub fn quit_keep_alive(app: &AppHandle) -> Result<MenuItem<Wry>> {
    Ok(MenuItem::with_id(
        app,
        KEEP_ALIVE_ID,
        Text::plain("moonsage.tray.quitKeepAlive").render(),
        super::reattach::can_handoff(),
        None::<&str>,
    )?)
}

pub const STATUS_ID: &str = "moonsage_status";
pub const PIN_AUTO_ID: &str = "moonsage_pin_auto";
pub const PIN_UDP_ID: &str = "moonsage_pin_udp";
pub const PIN_TCP_ID: &str = "moonsage_pin_tcp";
const LINE_ID: &str = "moonsage_line";

/// 状态那一行。
/// 托盘「内网」那一行此刻该写什么：Linux 上别的 mihomo 的虚拟网卡也开着时先说这个（92 E6），别的照 status_label。
pub fn status_label_now(s: &Snapshot) -> Text {
    #[cfg(target_os = "linux")]
    {
        let peers = super::tun_watch_linux::current();
        if !peers.is_empty() {
            return Text::with(
                "moonsage.tray.intranet.tunConflict",
                "names",
                peers.join(&Text::plain("moonsage.listSep").render()),
            );
        }
    }
    status_label(s)
}

pub fn status_label(s: &Snapshot) -> Text {
    if let Some(e) = &s.error {
        return Text::with("moonsage.tray.intranet.error", "message", e.message.clone());
    }
    let Some(st) = &s.status else {
        return Text::plain("moonsage.tray.intranet.notYet");
    };
    if st.link_down {
        return Text::plain("moonsage.tray.intranet.linkDown");
    }
    if st.enroll.is_some() {
        return Text::plain("moonsage.tray.intranet.enroll");
    }
    if !st.iface_busy.is_empty() {
        // 网卡没起来、因为地址被占（Z9e）：断开，带出 moonsaged 给的原因（原文，不翻）
        return Text::with("moonsage.tray.intranet.ifaceBusy", "why", st.iface_busy.clone());
    }
    match s.tray {
        TrayState::Down => Text::plain("moonsage.tray.intranet.down"),
        TrayState::Switching => Text::plain("moonsage.tray.intranet.switching"),
        TrayState::Tcp => Text::plain("moonsage.tray.intranet.tcp"),
        TrayState::Udp if st.udp_entry.is_empty() => Text::plain("moonsage.tray.intranet.udp"),
        TrayState::Udp => Text::with("moonsage.tray.intranet.udpEntry", "entry", st.udp_entry.clone()),
    }
}

/// 「内网线路」子菜单里哪一项打勾；没有现状时都不勾、都点不了。
pub fn checked_pin(s: &Snapshot) -> Option<Pin> {
    match s.status.as_ref()?.pin.as_str() {
        "auto" => Some(Pin::Auto),
        "udp" => Some(Pin::Udp),
        "tcp" => Some(Pin::Tcp),
        _ => None,
    }
}

/// 这一组的几项，按顺序放进托盘菜单。
pub struct Group {
    status: MenuItem<Wry>,
    line: Submenu<Wry>,
    ks: Option<CheckMenuItem<Wry>>,
    ks_extra: Option<MenuItem<Wry>>,
}

impl Group {
    pub fn items(&self) -> Vec<&dyn IsMenuItem<Wry>> {
        let mut v: Vec<&dyn IsMenuItem<Wry>> = vec![&self.status, &self.line];
        if let Some(k) = &self.ks {
            v.push(k);
        }
        if let Some(e) = &self.ks_extra {
            v.push(e);
        }
        v
    }
}

/// 建这一组：状态一行（点不了）、「内网线路」子菜单；macOS 上再加断网保护的勾选和临时直连（别的平台没有断网保护）。
pub fn build(app: &AppHandle) -> Result<Group> {
    let snap = poller::snapshot();
    let status = MenuItem::with_id(app, STATUS_ID, status_label_now(&snap).render(), false, None::<&str>)?;
    let pin = checked_pin(&snap);
    let enabled = pin.is_some();
    let item = |id: &str, key: &'static str, p: Pin| {
        CheckMenuItem::with_id(
            app,
            id,
            Text::plain(key).render(),
            enabled,
            pin == Some(p),
            None::<&str>,
        )
    };
    let auto = item(PIN_AUTO_ID, "moonsage.tray.line.auto", Pin::Auto)?;
    let udp = item(PIN_UDP_ID, "moonsage.tray.line.udp", Pin::Udp)?;
    let tcp = item(PIN_TCP_ID, "moonsage.tray.line.tcp", Pin::Tcp)?;
    let line = Submenu::with_id_and_items(
        app,
        LINE_ID,
        Text::plain("moonsage.tray.line.title").render(),
        true,
        &[&auto, &udp, &tcp],
    )?;
    let (mut ks, mut ks_extra) = (None, None);
    // Z9c：Windows 上也有断网保护（Z9b），托盘照 macOS 给开关和临时直连；Linux 电脑版也有（92，倒计时进菜单字里）
    if cfg!(any(target_os = "macos", windows, target_os = "linux")) {
        let m = tray_ks::menu(&snap, tray_ks::busy());
        #[cfg(target_os = "linux")]
        let m = tray_ks::with_countdown(m, tray_ks::countdown(&snap, poller::now_ms()).as_deref());
        let t = &m.toggle;
        ks = Some(CheckMenuItem::with_id(
            app,
            tray_ks::TOGGLE_ID,
            t.text.render(),
            t.enabled,
            t.checked,
            None::<&str>,
        )?);
        if let Some((text, _)) = &m.extra {
            ks_extra = Some(MenuItem::with_id(
                app,
                tray_ks::EXTRA_ID,
                text.render(),
                t.enabled,
                None::<&str>,
            )?);
        }
    }
    #[cfg(target_os = "linux")]
    {
        *KS_EXTRA.lock() = ks_extra.clone();
    }
    #[cfg(all(target_os = "macos", feature = "moonsage-e2e"))]
    {
        *super::tray_probe::ITEMS.lock() = Some(super::tray_probe::Items {
            status: status.clone(),
            ks: ks.clone(),
            ks_extra: ks_extra.clone(),
        });
    }
    Ok(Group {
        status,
        line,
        ks,
        ks_extra,
    })
}

/// 点了这一组里的一项：是就处理、回 true。钉线路要管理员认证，在后台等用户点完。
pub fn handle(id: &str) -> bool {
    let pin = match id {
        PIN_AUTO_ID => Pin::Auto,
        PIN_UDP_ID => Pin::Udp,
        PIN_TCP_ID => Pin::Tcp,
        KEEP_ALIVE_ID => {
            AsyncHandler::spawn(super::reattach::quit_keep_alive);
            return true;
        }
        STATUS_ID => return true,
        _ => return tray_ks::handle(id),
    };
    AsyncHandler::spawn(move || async move {
        let out = AsyncHandler::spawn_blocking(move || privileged::run(Action::Path(pin))).await;
        match out {
            Ok(Outcome::Done(_)) => poller::poke(),
            Ok(Outcome::Cancelled) => {}
            Ok(Outcome::Failed(e)) => logging!(warn, Type::Tray, "Pinning the line failed: {}", e.render()),
            Err(e) => logging!(warn, Type::Tray, "Pinning the line did not run: {e}"),
        }
        // 不管成没成，菜单的勾回到 moonsaged 说的样子
        crate::core::tray::Tray::global().update_menu_and_icon().await;
    });
    true
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::moonsage::ctl::Status;
    use crate::moonsage::poller::ErrorView;
    use crate::moonsage::tray_text::tests::render_in;

    fn zh(s: &Snapshot) -> String {
        render_in("zh", &status_label(s))
    }

    fn snap(tray: TrayState, pin: &str, entry: &str) -> Snapshot {
        Snapshot {
            service_update: None,
            status: Some(Status {
                pin: pin.into(),
                udp_entry: entry.into(),
                ..Status::default()
            }),
            error: None,
            tray,
            at: 0.0,
        }
    }

    // 托盘菜单的结构：状态一行的字、勾在哪
    #[test]
    fn labels() {
        assert_eq!(zh(&snap(TrayState::Udp, "auto", "主入口")), "内网：已连接 · UDP 主入口");
        assert_eq!(zh(&snap(TrayState::Udp, "auto", "")), "内网：已连接 · UDP");
        assert_eq!(
            zh(&snap(TrayState::Tcp, "auto", "主入口")),
            "内网：已连接 · TCP 备用线路"
        );
        assert_eq!(zh(&snap(TrayState::Switching, "auto", "")), "内网：正在切换线路");
        assert_eq!(zh(&snap(TrayState::Down, "auto", "")), "内网：断开");
        let mut manual = snap(TrayState::Down, "auto", "主入口");
        if let Some(s) = manual.status.as_mut() {
            s.link_down = true;
        }
        assert_eq!(zh(&manual), "内网：手动断开了");
        // Z9e：网卡没起来（地址被占）：断开，带出原因
        let mut busy = snap(TrayState::Down, "auto", "主入口");
        if let Some(s) = busy.status.as_mut() {
            s.down = true;
            s.iface_busy = "10.99.0.2 被网卡 awgA 占着".into();
        }
        assert_eq!(zh(&busy), "内网：断开（10.99.0.2 被网卡 awgA 占着）");
        assert_eq!(
            render_in("en", &status_label(&busy)),
            "Intranet: down (10.99.0.2 被网卡 awgA 占着)"
        );
        let err = Snapshot {
            service_update: None,
            status: None,
            error: Some(ErrorView {
                kind: "not_running".into(),
                message: "moonsaged 没装或没在跑".into(),
            }),
            tray: TrayState::Down,
            at: 0.0,
        };
        assert_eq!(zh(&err), "内网：moonsaged 没装或没在跑");
        // 英文一份
        assert_eq!(
            render_in("en", &status_label(&snap(TrayState::Udp, "auto", "主入口"))),
            "Intranet: connected · UDP 主入口"
        );
        assert_eq!(render_in("en", &status_label(&err)), "Intranet: moonsaged 没装或没在跑");
    }

    #[test]
    fn pin_checks() {
        assert_eq!(checked_pin(&snap(TrayState::Udp, "auto", "")), Some(Pin::Auto));
        assert_eq!(checked_pin(&snap(TrayState::Tcp, "tcp", "")), Some(Pin::Tcp));
        assert_eq!(checked_pin(&snap(TrayState::Udp, "", "")), None);
        let none = Snapshot {
            service_update: None,
            status: None,
            error: None,
            tray: TrayState::Down,
            at: 0.0,
        };
        assert_eq!(checked_pin(&none), None);
    }

    #[test]
    fn unknown_ids_are_not_ours() {
        assert!(!handle("tray_dashboard"));
        assert!(handle(STATUS_ID));
    }
}
