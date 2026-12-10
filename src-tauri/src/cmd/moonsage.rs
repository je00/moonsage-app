// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。「内网」页用的命令。只转给 crate::moonsage，自己不连套接字、不拼命令（Z8c 方案第四节）。

use super::{CmdResult, CommandFailure};
use crate::moonsage::{
    autocfg,
    bundle::{self, BundleView, Offer},
    ctl::{self, LogLine},
    devices::{self, DevicesProbe, DevicesView, OpenKind},
    doctor::{self, Report},
    enroll::{self, EnrollDefaults, EnrollView},
    migrate::{self, ImportOffer, ImportResult},
    poller::{self, Snapshot},
    privileged::{self, Action, Ks, KsAllow, Outcome, Pin},
    tray_text::Text,
};
use crate::process::AsyncHandler;
use std::path::Path;

/// 最近一次问到的现状（后台每 2 秒问一次，这里只取缓存，不去问）。
#[tauri::command]
#[specta::specta]
pub fn moonsage_snapshot() -> Snapshot {
    poller::snapshot()
}

/// Linux（92 E6）：我们的虚拟网卡开着时看到的别的 mihomo 的虚拟网卡（多半是 Clash Verge 的），「内网」页状态卡报出来；
/// 别的平台、没有时是空。只取后台每 2 秒看一次的结果。
#[tauri::command]
#[specta::specta]
#[allow(clippy::missing_const_for_fn)] // Linux 上读后台的那一份，不是 const；别的平台一直是空
pub fn moonsage_tun_conflict() -> Vec<String> {
    #[cfg(target_os = "linux")]
    return crate::moonsage::tun_watch_linux::current();
    #[cfg(not(target_os = "linux"))]
    Vec::new()
}

/// 最近的日志：after 之后最多 n 行。
#[tauri::command]
#[specta::specta]
pub async fn moonsage_logs(n: u32, after: f64) -> CmdResult<Vec<LogLine>> {
    let after = after.max(0.0) as u64;
    AsyncHandler::spawn_blocking(move || ctl::logs(Path::new(ctl::SOCKET), i64::from(n), after))
        .await
        .map_err(CommandFailure::plain)?
        .map_err(|e| CommandFailure::plain(e.message()))
}

/// 「设备」页签取设备（Z8f）：probe 定这一轮探谁，name 是选中的、要探的那台。判断都在 moonsaged 里。
#[tauri::command]
#[specta::specta]
pub async fn moonsage_devices(probe: DevicesProbe, name: String) -> CmdResult<DevicesView> {
    AsyncHandler::spawn_blocking(move || devices::fetch(Path::new(ctl::SOCKET), probe, &name))
        .await
        .map_err(CommandFailure::plain)?
        .map_err(|e| CommandFailure::plain(e.message()))
}

/// 置顶、取消置顶（admin 组能改，主线 11-18 定；不弹认证）。
#[tauri::command]
#[specta::specta]
pub async fn moonsage_devices_star(name: String, on: bool) -> CmdResult<String> {
    AsyncHandler::spawn_blocking(move || devices::star(Path::new(ctl::SOCKET), &name, on))
        .await
        .map_err(CommandFailure::plain)?
        .map_err(|e| CommandFailure::plain(e.message()))
}

/// 选中设备的「打开网页 / 远程桌面 / 屏幕共享」：地址先核成 IPv4、在最近一次取到的设备列表里（本机可访问的），再拼，
/// 不把别的字样交给 open（Z8f 独立审查低 5）。
/// 等 open 的结果：没有程序认 rdp:// 时 macOS 的 open 退出码不是 0，要告诉用户装什么（z8-mac 里实测）。
#[tauri::command]
#[specta::specta]
pub async fn moonsage_open_device(kind: OpenKind, address: String) -> CmdResult {
    let url = devices::open_url(kind, &address)
        .ok_or_else(|| CommandFailure::plain(Text::plain("moonsage.err.device.badAddress").render()))?;
    AsyncHandler::spawn_blocking(move || open::that(url))
        .await
        .map_err(CommandFailure::plain)?
        .map_err(|_| CommandFailure::plain(devices::open_failed(kind).render()))
}

/// 弹管理员认证跑一件要 root 的事。true 是做了，false 是用户点了取消。
async fn privileged_run(action: Action) -> CmdResult<Option<String>> {
    match AsyncHandler::spawn_blocking(move || privileged::run(action))
        .await
        .map_err(CommandFailure::plain)?
    {
        Outcome::Done(out) => {
            poller::poke();
            Ok(Some(out))
        }
        Outcome::Cancelled => Ok(None),
        Outcome::Failed(e) => Err(CommandFailure::plain(e.render())),
    }
}

/// 钉线路（三段选择）。
#[tauri::command]
#[specta::specta]
pub async fn moonsage_set_pin(pin: Pin) -> CmdResult<bool> {
    Ok(privileged_run(Action::Path(pin)).await?.is_some())
}

/// 连接、断开内网。
#[tauri::command]
#[specta::specta]
pub async fn moonsage_set_link(up: bool) -> CmdResult<bool> {
    Ok(privileged_run(Action::Link { up }).await?.is_some())
}

/// 诊断：跑 sudo moonsage doctor，解析成勾叉。None 是用户点了取消。
#[tauri::command]
#[specta::specta]
pub async fn moonsage_doctor() -> CmdResult<Option<Report>> {
    let Some(raw) = privileged_run(Action::Doctor).await? else {
        return Ok(None);
    };
    doctor::parse(&raw).map(Some).ok_or_else(|| {
        CommandFailure::plain(
            Text::with(
                "moonsage.err.doctor.unreadable",
                "line",
                raw.lines().next().unwrap_or(""),
            )
            .render(),
        )
    })
}

/// 自动配置下锁住的，回那句话（Z8d 方案第一节 7）。上游被拦的命令开头调它。
pub fn moonsage_locked(a: autocfg::Action<'_>) -> CmdResult {
    autocfg::check(a).map_err(|m| super::coded_error("MOONSAGE_LOCKED", m))
}

/// 设置页「MoonSage」块和各处的锁要看的（Z8d）。不带订阅地址。
#[derive(Debug, Clone, PartialEq, serde::Serialize, specta::Type)]
pub struct ConfigView {
    /// 开关的位置
    pub auto_config: bool,
    /// 自动配置在起作用（开着、取到过档案）：各处照它上锁
    pub locked: bool,
    /// 取到过档案没有
    pub has_facts: bool,
    pub has_subscription: bool,
    pub node: String,
    /// 档案上次刷新，毫秒
    pub profile_refreshed: Option<f64>,
    /// 本机订阅的 uid
    pub subscription_uid: Option<String>,
    /// 本机订阅上一次下失败的时刻，毫秒；下成了是 None
    pub subscription_failed_at: Option<f64>,
    /// 现在开得了虚拟网卡（特权服务可用）；开不了时自动配置不开它，设置块写原因
    pub tun_capable: bool,
    /// 内网保底的网段、网卡、VPS 地址、前门名字，给订阅页的保底卡和虚拟网卡对话框看
    pub awg_cidrs: Vec<String>,
    pub interface: String,
    pub vps: Vec<String>,
    pub front_domains: Vec<String>,
}

#[tauri::command]
#[specta::specta]
pub fn moonsage_config_view() -> ConfigView {
    let s = crate::moonsage::settings::get();
    let live = autocfg::live();
    let f = autocfg::facts().unwrap_or_default();
    ConfigView {
        auto_config: s.auto_config,
        locked: autocfg::auto_on(),
        has_facts: s.facts.is_some(),
        has_subscription: f.has_subscription,
        node: live.as_ref().map(|a| a.node.clone()).unwrap_or_default(),
        profile_refreshed: live.as_ref().and_then(|a| a.profile_refreshed),
        subscription_uid: s.subscription_uid,
        subscription_failed_at: autocfg::subscription_failed_at(),
        tun_capable: autocfg::tun_capable(),
        awg_cidrs: f.awg_cidrs,
        interface: f.iface,
        vps: f.vps,
        front_domains: f.front_domains,
    }
}

/// 设置页「自动配置」开关（切换的确认框在前端）。
#[tauri::command]
#[specta::specta]
pub async fn moonsage_set_auto_config(on: bool) -> CmdResult {
    autocfg::set_auto(on)
        .await
        // 下订阅的错带着订阅地址（有令牌），会出现在前端的提示上：掩掉（审查低 3）
        .map_err(|e| {
            super::coded_error(
                "MOONSAGE_AUTO_CONFIG_FAILED",
                crate::utils::help::mask_err(&format!("{e:#}")),
            )
        })
}

/// 手动配置下存虚拟网卡、DNS 覆写之前问一句：拿掉了哪些内网要用的（第一节 6），没有是空的。
#[tauri::command]
#[specta::specta]
pub fn moonsage_reminders(tun: Option<crate::ipc::YamlMapping>, dns: Option<crate::ipc::YamlMapping>) -> Vec<String> {
    let Some(f) = autocfg::facts() else {
        return Vec::new();
    };
    crate::moonsage::guard::reminders(tun.as_ref().map(|m| &m.0), dns.as_ref().map(|m| &m.0), &f)
        .iter()
        .map(Text::render)
        .collect()
}

// ---- 断网保护（Z8h，Z8h 方案）：现状随 moonsage_snapshot 来，这几条弹管理员认证跑 moonsage killswitch ----

/// 开、关断网保护（开也用来提前结束临时直连）。false 是用户点了取消。
#[tauri::command]
#[specta::specta]
pub async fn moonsage_killswitch_set(on: bool) -> CmdResult<bool> {
    let ks = if on { Ks::On } else { Ks::Off };
    Ok(privileged_run(Action::Killswitch(ks)).await?.is_some())
}

/// 临时直连 5 分钟（分钟数写死在 privileged::KS_PAUSE_MINUTES）。
#[tauri::command]
#[specta::specta]
pub async fn moonsage_killswitch_pause() -> CmdResult<bool> {
    Ok(privileged_run(Action::Killswitch(Ks::Pause)).await?.is_some())
}

/// 加、删一条手写的直连例外：值先按白名单核（privileged::Action::check），核不过不弹认证。
#[tauri::command]
#[specta::specta]
pub async fn moonsage_killswitch_allow(add: bool, rule: KsAllow) -> CmdResult<bool> {
    let ks = if add { Ks::AllowAdd(rule) } else { Ks::AllowDel(rule) };
    Ok(privileged_run(Action::Killswitch(ks)).await?.is_some())
}

/// 托盘点「断网保护」要先拦（没装系统服务）时记的待办：前端取到就在设置页弹确认框，取一次就清（Z8k，Z8k 方案）。
#[tauri::command]
#[specta::specta]
pub fn moonsage_killswitch_tray_confirm() -> bool {
    crate::moonsage::tray_ks::take_confirm()
}

/// 回答「这是家里的网络吗？」：弹管理员认证跑 moonsage home yes|no。false 是用户点了取消。
#[tauri::command]
#[specta::specta]
pub async fn moonsage_home_answer(yes: bool) -> CmdResult<bool> {
    Ok(privileged_run(Action::Home { yes }).await?.is_some())
}

// ---- 首次运行向导（Z8e，Z8e 方案）----

/// 向导要的现状：命令装了没有、登记到哪了、二维码内容（只在等批准、没作废时有）。向导开着时每 2 秒问一次。
#[tauri::command]
#[specta::specta]
pub async fn moonsage_enroll_view() -> CmdResult<EnrollView> {
    AsyncHandler::spawn_blocking(enroll::view)
        .await
        .map_err(CommandFailure::plain)
}

/// 向导的默认值：设备名取电脑名；前门从本机已有的订阅里认（本 App 的、Clash Verge 的），认不出让用户填。
#[tauri::command]
#[specta::specta]
pub async fn moonsage_enroll_defaults() -> EnrollDefaults {
    let mut urls: Vec<String> = crate::config::Config::profiles()
        .await
        .latest_arc()
        .items
        .iter()
        .flatten()
        .filter_map(|i| i.url.as_ref().map(ToString::to_string))
        .collect();
    urls.extend(
        AsyncHandler::spawn_blocking(migrate::subscription_urls)
            .await
            .unwrap_or_default(),
    );
    let host = AsyncHandler::spawn_blocking(enroll::local_host_name)
        .await
        .unwrap_or_default();
    EnrollDefaults {
        name: enroll::default_name(&host),
        front: enroll::front_from_urls(&urls),
    }
}

/// 登记这台：弹管理员认证跑 moonsage enroll（装成待登记的服务、生成钥匙）。false 是用户点了取消。
#[tauri::command]
#[specta::specta]
pub async fn moonsage_enroll_start(name: String, front: Option<String>, panel: String) -> CmdResult<bool> {
    // Linux uses the package's desktop-setup to install the service and start enrollment in one elevation.
    #[cfg(target_os = "linux")]
    let action = {
        Action::DesktopSetup {
            offline: front.is_none(),
            front,
            name: Some(name),
            panel: (!panel.is_empty()).then_some(panel),
        }
    };
    #[cfg(not(target_os = "linux"))]
    let action = Action::EnrollStart {
        name,
        front,
        panel,
        test_ca: enroll::test_ca(),
    };
    let r = privileged_run(action).await?;
    #[cfg(target_os = "linux")]
    if r.is_some() {
        refresh_service_state().await;
    }
    Ok(r.is_some())
}

/// 重新生成登记码（旧的作废）。
#[tauri::command]
#[specta::specta]
pub async fn moonsage_enroll_renew() -> CmdResult<bool> {
    Ok(privileged_run(Action::EnrollNew).await?.is_some())
}

/// 撤销还没批准的登记。
#[tauri::command]
#[specta::specta]
pub async fn moonsage_enroll_cancel() -> CmdResult<bool> {
    Ok(privileged_run(Action::EnrollCancel).await?.is_some())
}

/// Import an authenticated file for a pending enrollment or an installed device.
#[tauri::command]
#[specta::specta]
pub async fn moonsage_profile_import(file: String, enrollment: bool) -> CmdResult<bool> {
    let imported = privileged_run(Action::ProfileImport { file, enrollment })
        .await?
        .is_some();
    if imported {
        poller::poke();
    }
    Ok(imported)
}

/// 导入面板下载的配置：main_conf 是选的 *-main.conf，link 是订阅链接（写进 0600 临时文件，不进命令行）。
#[tauri::command]
#[specta::specta]
pub async fn moonsage_import(main_conf: String, link: String) -> CmdResult<bool> {
    // Linux 的 App 不收订阅链接（92 E3）：不写临时文件，直接照 linux_args 的话拒
    #[cfg(target_os = "linux")]
    {
        let _ = link;
        let a = Action::Import {
            main_conf,
            link_file: String::new(),
            test_ca: None,
        };
        Err(CommandFailure::plain(
            a.linux_args().err().map(|t| t.render()).unwrap_or_default(),
        ))
    }
    #[cfg(not(target_os = "linux"))]
    {
        let file = enroll::write_link_file(link.trim()).map_err(CommandFailure::plain)?;
        let action = Action::Import {
            main_conf,
            link_file: file.to_string_lossy().into_owned(),
            test_ca: enroll::test_ca(),
        };
        let r = privileged_run(action).await;
        enroll::remove_link_file(&file);
        Ok(r?.is_some())
    }
}

/// App 带的 moonsaged（Z8g）：带的、装的版本，该给「安装」「升级」还是不给，App 在不在「应用程序」里。
#[tauri::command]
#[specta::specta]
pub async fn moonsage_bundle_view() -> BundleView {
    let running = poller::snapshot().status.map(|s| s.version);
    AsyncHandler::spawn_blocking(move || bundle::view(running.as_deref()))
        .await
        .unwrap_or(BundleView {
            bundled: None,
            installed: None,
            offer: Offer::Nothing,
            location: None,
            notes: Vec::new(),
        })
}

/// 装、升级 App 带的 moonsaged：弹管理员认证，root 那段核过才跑安装脚本 --no-setup（Z8g 方案第一节 7）。
/// false 是用户在认证框上点了取消。
#[tauri::command]
#[specta::specta]
pub async fn moonsage_install_bundle() -> CmdResult<bool> {
    let b =
        bundle::bundled().ok_or_else(|| CommandFailure::plain(Text::plain("moonsage.err.bundle.missing").render()))?;
    let exe = std::env::current_exe().map_err(CommandFailure::plain)?;
    bundle::location(&exe).map_err(|t| CommandFailure::plain(t.render()))?;
    // Linux（92 E3）：装过 moonsaged 的机器一次 pkexec 跑 desktop-setup：升级、补 desktop.json、开机单元、特权服务。
    // 新设备要前门：走向导登记那一页（moonsage_enroll_start）
    #[cfg(target_os = "linux")]
    let action = {
        let _ = b;
        Action::DesktopSetup {
            front: None,
            name: None,
            panel: None,
            offline: false,
        }
    };
    #[cfg(not(target_os = "linux"))]
    let action = Action::InstallBundle {
        sums_sha256: b.sums_sha256.into(),
    };
    let r = privileged_run(action).await?;
    poller::poke();
    // Linux：desktop-setup 装好了特权服务，App 这边重新认一次（不然还当没装、虚拟网卡开不了）
    #[cfg(target_os = "linux")]
    if r.is_some() {
        refresh_service_state().await;
    }
    Ok(r.is_some())
}

/// Linux（92）：desktop-setup 跑完以后让 App 重新探一次特权服务（同上游装完服务以后那一步），失败只记日志。
#[cfg(target_os = "linux")]
async fn refresh_service_state() {
    if let Err(e) = crate::core::service::SERVICE_MANAGER.refresh().await {
        clash_verge_logging::logging!(
            warn,
            clash_verge_logging::Type::Service,
            "Probing the privileged service after desktop-setup: {e:#}"
        );
    }
}

/// App 起来时问一次：装的 moonsaged 比 App 带的旧、这个版本还没提示过，就回 App 带的版本（前端出一条提示）并记下。
#[tauri::command]
#[specta::specta]
pub async fn moonsage_upgrade_prompt() -> Option<String> {
    let v = moonsage_bundle_view().await;
    let bundled = v.bundled.filter(|_| v.offer == Offer::Upgrade)?;
    if crate::moonsage::settings::get().upgrade_prompted.as_deref() == Some(bundled.as_str()) {
        return None;
    }
    let _ = crate::moonsage::settings::update(|s| s.upgrade_prompted = Some(bundled.clone()));
    Some(bundled)
}

/// 从 Clash Verge 导入：找没找到、导过没有、它设没设开机自启、开着没有（Z8g 第一节 10、决定 6）。
#[tauri::command]
#[specta::specta]
pub async fn moonsage_clash_verge_offer() -> ImportOffer {
    AsyncHandler::spawn_blocking(migrate::offer)
        .await
        .unwrap_or(ImportOffer {
            found: false,
            imported_before: false,
            autostart_on: false,
            autostart_kept: false,
            running: false,
        })
}

/// 从 Clash Verge 导入订阅和设置（只读它的目录）；turn_off_autostart 是导入卡上那个默认勾着的选项（决定 6）。
#[tauri::command]
#[specta::specta]
pub async fn moonsage_clash_verge_import(turn_off_autostart: bool) -> CmdResult<ImportResult> {
    migrate::run(turn_off_autostart).await.map_err(CommandFailure::plain)
}

/// 恢复 Clash Verge 的开机自启（把留底的那份挪回去）。
#[tauri::command]
#[specta::specta]
pub async fn moonsage_clash_verge_autostart_restore() -> CmdResult<bool> {
    AsyncHandler::spawn_blocking(migrate::restore_autostart)
        .await
        .map_err(CommandFailure::plain)?
        .map_err(CommandFailure::plain)
}

/// 向导点了「以后再说」：不再自动进向导。
#[tauri::command]
#[specta::specta]
pub fn moonsage_wizard_dismiss() -> CmdResult {
    crate::moonsage::settings::update(|s| s.wizard_dismissed = true)
        .map(|_| ())
        .map_err(|e| CommandFailure::plain(format!("{e:#}")))
}

/// 点过「以后再说」没有。
#[tauri::command]
#[specta::specta]
pub fn moonsage_wizard_dismissed() -> bool {
    crate::moonsage::settings::get().wizard_dismissed
}

/// Z8i：上次退出没改回的系统代理、DNS，以当前用户改不回、要管理员（启动收尾留下的，Z8i 方案）。
/// 前端据此出「修复」对话框；启动时 App 自己不弹认证框。
#[derive(Debug, Clone, Copy, serde::Serialize, specta::Type)]
pub struct LeftoverView {
    pub proxy: bool,
    pub dns: bool,
}

#[cfg(target_os = "macos")]
fn leftover_pending() -> Option<LeftoverView> {
    crate::moonsage::exit_fallback::pending().map(|f| LeftoverView {
        proxy: f.proxy,
        dns: f.dns,
    })
}
#[cfg(not(target_os = "macos"))]
const fn leftover_pending() -> Option<LeftoverView> {
    None
}

#[tauri::command]
#[specta::specta]
#[cfg_attr(not(target_os = "macos"), allow(clippy::missing_const_for_fn))]
pub fn moonsage_leftover_view() -> Option<LeftoverView> {
    leftover_pending()
}

/// 「修复」的结果（Z8i 方案第四节）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))] // 只有 macOS 的修复框出这些（Windows 不出，Z9c）
pub enum LeftoverFix {
    /// 要改的都改回了
    Fixed,
    /// 改回了一半，另一半还在（Z8j）
    Partial,
    /// 认证跑完了，要改的一样都没改回（Z8j）
    NotFixed,
    /// 有一步写失败（root 那段退 4），要改的一样都没改回（Z8j）
    WriteFailed,
    /// 认证框点了取消（还能再点）
    Cancelled,
    /// 自己的内核或 Clash Verge 在跑，不用修，没弹框
    NotNeeded,
    /// 认证点完时有内核在跑，root 那段什么都没改
    Skipped,
    /// 自动改不了（拼不出 root 那段），请到系统设置里手动改；left 写是哪几半（Z8j）
    Manual,
}

/// 「修复」报给界面的：结果，加上这次改回了哪几半、还剩哪几半（认证跑完以后以当前用户重读的现状，Z8j）。
#[derive(Debug, Clone, Copy, serde::Serialize, specta::Type)]
pub struct LeftoverFixResult {
    pub outcome: LeftoverFix,
    pub fixed: LeftoverView,
    pub left: LeftoverView,
}

#[cfg(target_os = "macos")]
async fn leftover_fix() -> Result<LeftoverFixResult, String> {
    use crate::moonsage::exit_fallback::{Fix, FixOutcome};
    let view = |f: Fix| LeftoverView {
        proxy: f.proxy,
        dns: f.dns,
    };
    let report = crate::moonsage::exit_fallback::fix_pending().await?;
    Ok(LeftoverFixResult {
        outcome: match report.outcome {
            FixOutcome::Fixed => LeftoverFix::Fixed,
            FixOutcome::Partial => LeftoverFix::Partial,
            FixOutcome::NotFixed => LeftoverFix::NotFixed,
            FixOutcome::WriteFailed => LeftoverFix::WriteFailed,
            FixOutcome::Cancelled => LeftoverFix::Cancelled,
            FixOutcome::NotNeeded => LeftoverFix::NotNeeded,
            FixOutcome::Skipped => LeftoverFix::Skipped,
            FixOutcome::Manual => LeftoverFix::Manual,
        },
        fixed: view(report.fixed),
        left: view(report.left),
    })
}
#[cfg(not(target_os = "macos"))]
#[allow(clippy::unused_async)]
async fn leftover_fix() -> Result<LeftoverFixResult, String> {
    let none = LeftoverView {
        proxy: false,
        dns: false,
    };
    Ok(LeftoverFixResult {
        outcome: LeftoverFix::NotNeeded,
        fixed: none,
        left: none,
    })
}

/// 「修复」：先核内核和 Clash Verge 在不在跑，再起管理员认证（框上写 MoonSage 要改回什么）并等它。
#[tauri::command]
#[specta::specta]
pub async fn moonsage_leftover_fix() -> CmdResult<LeftoverFixResult> {
    leftover_fix().await.map_err(CommandFailure::plain)
}

/// 「以后再说」：这次运行不再提。
#[tauri::command]
#[specta::specta]
#[cfg_attr(not(target_os = "macos"), allow(clippy::missing_const_for_fn))]
pub fn moonsage_leftover_dismiss() {
    #[cfg(target_os = "macos")]
    crate::moonsage::exit_fallback::dismiss();
}
