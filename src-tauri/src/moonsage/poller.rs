// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。后台每 2 秒问一次 moonsaged，留最新一份给托盘和前端（前端取缓存，不另起一路去问）。
// 切换中时每 0.5 秒换一帧托盘图标；临时直连中每帧算一次菜单栏图标旁的倒计时（Z8k，变了才写）。

use super::ctl::{self, CtlError, Status};
use super::privileged::Pin;
use super::tray_ks;
use super::tray_menu;
use super::tray_state::{Tracker, TrayState};
use super::tray_text::Text;
use crate::config::Config;
use crate::core::tray::Tray;
use crate::process::AsyncHandler;
use clash_verge_logging::{Type, logging_error};
use parking_lot::RwLock;
use serde::Serialize;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// 一帧多长；每 POLL_TICKS 帧问一次控制口（2 秒）。
const FRAME: Duration = Duration::from_millis(500);
const POLL_TICKS: u32 = 4;

/// 出错给前端看的：种类和那句话。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
pub struct ErrorView {
    pub kind: String,
    pub message: String,
}

impl From<&CtlError> for ErrorView {
    fn from(e: &CtlError) -> Self {
        Self {
            kind: e.kind().into(),
            message: e.message(),
        }
    }
}

/// 最近一次问到的。
#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
pub struct Snapshot {
    pub status: Option<Status>,
    pub error: Option<ErrorView>,
    pub tray: TrayState,
    /// 有可选更新时，标识本次内核启动。更新完成后旧提示随内核失效。
    pub service_update: Option<String>,
    /// 问的时刻，毫秒
    pub at: f64,
}

static LATEST: RwLock<Option<Snapshot>> = RwLock::new(None);
static FLASH_FRAME: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicBool = AtomicBool::new(false);
static POKED: AtomicBool = AtomicBool::new(false);

pub(crate) fn now_ms() -> f64 {
    chrono::Utc::now().timestamp_millis() as f64
}

fn snapshot_empty() -> Snapshot {
    Snapshot {
        status: None,
        error: None,
        tray: TrayState::Down,
        service_update: None,
        at: now_ms(),
    }
}

/// 最新一份；还没问过时是「断开、没有现状」。
pub fn snapshot() -> Snapshot {
    let mut snap = LATEST.read().clone().unwrap_or_else(snapshot_empty);
    snap.service_update = super::service_update::current();
    snap
}

/// 托盘该画的状态和这一帧（切换中交替用）。
pub fn tray_frame() -> (TrayState, bool) {
    (snapshot().tray, FLASH_FRAME.load(Ordering::Relaxed))
}

/// 下一帧就问一次，不等满 2 秒（钉了线路、连接/断开以后用）。
pub fn poke() {
    POKED.store(true, Ordering::Relaxed);
}

/// 起后台轮询（只起一次）。托盘建好以后调。
pub fn start() {
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    AsyncHandler::spawn(|| async move {
        #[cfg(target_os = "macos")]
        if super::bundle::needs_cli_upgrade() {
            crate::core::handle::Handle::notice(
                crate::core::notify::NoticeStatus::Info,
                Text::plain("moonsage.bundle.cliUpgrade").render(),
            );
        }
        let mut tracker = Tracker::new();
        let mut tick: u32 = 0;
        let mut last: Option<TrayState> = None;
        let mut shown_menu: Option<(Text, Option<Pin>, tray_ks::Menu)> = None;
        let mut shown_tip: Option<Option<String>> = None;
        let mut shown_title: Option<String> = None;
        loop {
            if tick.is_multiple_of(POLL_TICKS) || POKED.swap(false, Ordering::Relaxed) {
                let snap = poll_once(&mut tracker).await;
                // Z8d：同一拍问 App 合配置要的几样，变了自动配置、保底层跟着变
                match AsyncHandler::spawn_blocking(|| ctl::app(Path::new(ctl::SOCKET))).await {
                    Ok(Ok(a)) => super::autocfg::on_app(a).await,
                    // 问不到：在家名字一律当没有（审查中 1）
                    _ => super::autocfg::on_app_unreachable(),
                }
                // 92 E6：Linux 上我们的 TUN 开着时看有没有别的 mihomo 的虚拟网卡
                #[cfg(target_os = "linux")]
                super::tun_watch_linux::tick().await;
                let menu = (
                    tray_menu::status_label_now(&snap),
                    tray_menu::checked_pin(&snap),
                    // Z8k：断网保护那两项（勾、灰不灰、几点恢复）变了也重画：设置页、命令行改的，临时直连到点的
                    tray_ks::menu(&snap, tray_ks::busy()),
                );
                // 图标、菜单的字或勾变了才重画
                if last != Some(snap.tray) || shown_menu.as_ref() != Some(&menu) {
                    last = Some(snap.tray);
                    shown_menu = Some(menu);
                    Tray::global().update_menu_and_icon().await;
                }
                // Z8h：托盘提示里断网保护那一句变了才重写（提示平常只在上游改设置时重写）
                let tip = super::killswitch::tray_tip(&snap);
                if shown_tip.as_ref() != Some(&tip) {
                    shown_tip = Some(tip);
                    logging_error!(Type::Tray, Tray::global().update_tooltip().await);
                }
            }
            // Z8k：临时直连的倒计时，每帧（0.5 秒）按快照里的到点时刻和墙上时间算，字变了才写
            #[cfg(windows)]
            {
                // Z9c C8：Windows 托盘没有标题，倒计时在提示文字的第一行（core/tray 的 update_tooltip 拼）
                let want = tray_ks::countdown(&snapshot(), now_ms());
                if want.is_none() && shown_title.is_some() {
                    poke();
                }
                if want != shown_title {
                    shown_title = want;
                    logging_error!(Type::Tray, Tray::global().update_tooltip().await);
                }
            }
            // 92 E9：Linux 的托盘不画图标旁的字，倒计时在菜单那一项里：字变了重画菜单
            #[cfg(target_os = "linux")]
            {
                let want = tray_ks::countdown(&snapshot(), now_ms());
                if want.is_none() && shown_title.is_some() {
                    poke();
                }
                if want != shown_title {
                    shown_title = want;
                    // 只改那一项的字，不重建整份菜单（重建会把正开着的菜单关掉）
                    tray_menu::refresh_ks_countdown(&snapshot());
                }
            }
            // enable_tray_speed、set_title 只在 macOS 有（cfg! 在 Windows 上编不过，Z9c 头一次编 Windows 撞上）
            #[cfg(target_os = "macos")]
            {
                let snap = snapshot();
                let want = tray_ks::countdown(&snap, now_ms());
                // 本地算到点了、status 还说临时直连：下一帧就问，不等满 2 秒
                if want.is_none() && shown_title.is_some() {
                    poke();
                }
                if want != shown_title {
                    // 上游的「托盘显示速率」开着时标题归它写（setAttributedTitle），倒计时不抢；菜单里照样有几点恢复
                    let speed = Config::verge().await.latest_arc().enable_tray_speed.unwrap_or(false);
                    if !speed {
                        set_title(want.as_deref());
                    }
                    shown_title = want;
                }
            }
            // 测试包：把托盘「内网」一组和 title 写进文件、照文件点（tray_probe.rs；正式包没有）
            #[cfg(all(target_os = "macos", feature = "moonsage-e2e"))]
            super::tray_probe::tick();
            if last == Some(TrayState::Switching) {
                FLASH_FRAME.fetch_xor(true, Ordering::Relaxed);
                let verge = Config::verge().await.data_arc();
                logging_error!(Type::Tray, Tray::global().update_icon(&verge).await);
            }
            tick = tick.wrapping_add(1);
            tokio::time::sleep(FRAME).await;
        }
    });
}

/// 菜单栏图标旁的字（macOS 的 tray title）；None 清掉。
#[cfg(target_os = "macos")]
fn set_title(title: Option<&str>) {
    let app = crate::core::handle::Handle::app_handle();
    if let Some(tray) = app.tray_by_id(crate::core::tray::TRAY_ID) {
        logging_error!(Type::Tray, tray.set_title(title));
    }
}

async fn poll_once(tracker: &mut Tracker) -> Snapshot {
    let got: Result<Status, CtlError> = AsyncHandler::spawn_blocking(|| ctl::status(Path::new(ctl::SOCKET)))
        .await
        .unwrap_or(Err(CtlError::NoReply));
    let at = now_ms();
    let tray = tracker.observe(got.as_ref(), at);
    let mut latest = LATEST.write();
    let next = match got {
        Ok(s) => Snapshot {
            status: Some(s),
            error: None,
            tray,
            service_update: None,
            at,
        },
        // 连不上只有一次（托盘还没变灰）：前端也先留着上一份，和托盘一致
        Err(_) if tray != TrayState::Down && latest.as_ref().is_some_and(|l| l.status.is_some()) => {
            let mut keep = latest.clone().unwrap_or_else(snapshot_empty);
            keep.at = at;
            keep
        }
        Err(e) => Snapshot {
            status: None,
            error: Some(ErrorView::from(&e)),
            tray,
            service_update: None,
            at,
        },
    };
    *latest = Some(next.clone());
    drop(latest);
    next
}
