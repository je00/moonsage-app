use crate::core::notify::NoticeStatus;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::Result;

use crate::{
    config::Config,
    core::{
        CoreManager, Timer,
        handle::Handle,
        hotkey::Hotkey,
        logger,
        manager::CoreFailure,
        service::{SERVICE_MANAGER, ServiceManager},
        tray::Tray,
    },
    core::{
        auto_backup::AutoBackupManager,
        lightweight::{auto_lightweight_boot, silent_lightweight_boot},
    },
    feat,
    process::AsyncHandler,
    utils::{init, server, window_manager::WindowManager},
};
use clash_verge_logging::{Type, logging, logging_error};

#[cfg(target_os = "macos")]
pub mod dns;
mod scheme;
pub(crate) mod window;
mod window_script;

static RESOLVE_DONE: AtomicBool = AtomicBool::new(false);

pub(crate) fn init_work_dir_and_logger() -> anyhow::Result<()> {
    AsyncHandler::block_on(async {
        init_work_config().await;
        logging!(info, Type::Setup, "Initializing logger");
        logger::init().await?;
        Ok(())
    })
}

pub(crate) fn resolve_setup_sync() {
    AsyncHandler::spawn(|| async {
        AsyncHandler::spawn_blocking(init_scheme);
        AsyncHandler::spawn_blocking(server::embed_server);
        #[cfg(target_os = "linux")]
        AsyncHandler::spawn_blocking(watch_linux_theme_changed);
    });
}

pub(crate) fn resolve_setup_async() {
    AsyncHandler::spawn(resolve_setup);
}

#[tracing::instrument(skip_all, level = "info")]
async fn resolve_setup() {
    logging!(info, Type::ClashVergeRev, "Version: {}", env!("CARGO_PKG_VERSION"));
    // MoonSage（Z8i）：还没起内核，先记下上次改的 DNS 改回了没有（启动收尾的 clear_startup_leftovers 用）
    #[cfg(target_os = "macos")]
    crate::moonsage::exit_fallback::note_startup_state().await;
    #[cfg(windows)]
    crate::moonsage::leftover_win::note_startup_state().await;
    // MoonSage（Z9c 第二轮审查低 1）：上一次中途没了留下的订阅链接临时文件，起来先扫掉
    crate::moonsage::enroll::sweep_link_dirs(&std::env::temp_dir(), std::process::id());

    // Migrate before windows or timers can change the loaded config.
    logging_error!(Type::Setup, init::migrate_short_update_intervals().await);
    // MoonSage：先问一次 moonsaged 再做第一次合成（建窗口前的配置初始化就会合成一次），第一次就有内网保底
    crate::moonsage::autocfg::prime().await;

    #[cfg(target_os = "macos")]
    resolve_dock_show().await;
    init_startup_script().await;
    let service_restoring = init_service_manager().await;
    let config_initialized = open_ui(
        service_restoring,
        async {
            let initialized = init_verge_config_before_window().await;
            // MoonSage（92b 复看低 N3）：Linux 上外部控制开着、密钥是空或默认值：起内核以前换成随机的
            #[cfg(target_os = "linux")]
            crate::moonsage::controller_secret::ensure_on_startup().await;
            initialized
        },
        init_window(),
        async {
            init_tray().await;
            refresh_tray_menu().await;
            // Later it would close a window opened from this tray.
            silent_lightweight_boot().await;
        },
        SERVICE_MANAGER.wait_restored(),
    )
    .await;
    feat::reconcile_startup_tun_availability().await;
    init_resources().await;
    if let Err(e) = init::init_dns_config().await {
        logging!(warn, Type::Setup, "DNS config initialization failed: {}", e);
    }
    if config_initialized {
        init_verge_config().await;
    }
    Config::verify_config_initialization().await;

    // Live before the core starts, so a service appearing mid-start is not missed.
    #[cfg(target_os = "macos")]
    crate::core::network_watch::start();

    let core_init = AsyncHandler::spawn(|| async {
        init_core_manager().await;
    });

    let _ = futures::join!(
        core_init,
        async {
            if !service_restoring {
                init_tray().await;
            }
            // MoonSage：托盘建好后开始问 moonsaged。它会重载配置，所以要等到服务状态已知
            crate::moonsage::poller::start();
        },
        init_timer(),
        init_hotkey(),
        async {
            init_auto_lightweight_boot().await;
            if !service_restoring {
                silent_lightweight_boot().await;
            }
        },
        init_auto_backup(),
        init_silent_updater(),
    );

    crate::moonsage::autocfg::after_startup(); // MoonSage：内核起来后对一次账
    // MoonSage（Z8i）：内核没起来、上次退出没改回的代理或 DNS 再改一次
    #[cfg(target_os = "macos")]
    crate::moonsage::exit_fallback::clear_startup_leftovers().await;
    #[cfg(windows)]
    crate::moonsage::leftover_win::clear_startup_leftovers().await;
    Handle::refresh_clash();
    refresh_tray_menu().await;
    resolve_done();
}

/// The window and tray must not wait for a service that is still restoring its core.
/// Everything after this reads the service status and must.
async fn open_ui<T>(
    service_restoring: bool,
    before_window: impl Future<Output = T>,
    window: impl Future<Output = ()>,
    tray: impl Future<Output = ()>,
    restored: impl Future<Output = ()>,
) -> T {
    let prepared = before_window.await;
    window.await;
    if service_restoring {
        tray.await;
        restored.await;
    }
    prepared
}

pub async fn resolve_reset_async() -> Result<(), anyhow::Error> {
    CoreManager::global().stop_core().await?;

    #[cfg(target_os = "macos")]
    {
        use dns::restore_public_dns;
        restore_public_dns().await?;
    }

    Ok(())
}

fn init_scheme() {
    logging_error!(Type::Setup, init::init_scheme());
}

pub(crate) async fn resolve_scheme(param: &str) {
    logging_error!(Type::Setup, scheme::resolve_scheme(param).await);
}

#[cfg(target_os = "linux")]
fn watch_linux_theme_changed() {
    match dark_light::subscribe() {
        Ok(watcher) => {
            for mode in watcher.iter() {
                use crate::core::notification;

                let theme = match mode {
                    dark_light::Mode::Light => tauri::Theme::Light,
                    dark_light::Mode::Dark => tauri::Theme::Dark,
                    dark_light::Mode::Unspecified => tauri::Theme::Light, // fallback to light
                };
                notification::NotificationSystem::send_event(
                    Handle::app_handle().clone(),
                    notification::FrontendEvent::ThemeChanged { theme },
                );
            }
        }
        Err(e) => {
            logging_error!(Type::Setup, "Fail to watch linux theme changed: {}", e);
        }
    }
}

async fn init_resources() {
    logging_error!(Type::Setup, init::init_resources().await);
}

async fn init_startup_script() {
    logging_error!(Type::Setup, init::startup_script().await);
}

async fn init_timer() {
    logging_error!(Type::Setup, Timer::global().init().await);
}

async fn init_hotkey() {
    let skip_register_hotkeys = !Config::verge().await.latest_arc().enable_global_hotkey.unwrap_or(true);
    logging_error!(Type::Setup, Hotkey::global().init(skip_register_hotkeys).await);
}

async fn init_auto_lightweight_boot() {
    logging_error!(Type::Setup, auto_lightweight_boot().await);
}

async fn init_auto_backup() {
    logging_error!(Type::Setup, AutoBackupManager::global().init().await);
}

async fn init_silent_updater() {
    use crate::core::SilentUpdater;
    use crate::core::handle::Handle;

    logging!(debug, Type::Setup, "Initializing silent updater...");

    let app_handle = Handle::app_handle();

    // Install cached updates before starting background checks.
    if SilentUpdater::global().try_install_on_startup(app_handle).await {
        logging!(info, Type::Setup, "Update installed at startup, restarting...");
        feat::restart_app().await;
    }

    let app_handle = app_handle.clone();
    tokio::spawn(async move {
        SilentUpdater::global().start_background_check(app_handle).await;
    });

    logging!(info, Type::Setup, "Silent updater initialized");
}

// Upstream has no session-end signal support on Linux; see crates/clash-verge-signal.
#[cfg(target_os = "linux")]
pub(crate) fn init_signal() {
    logging!(debug, Type::Setup, "Initializing signal handlers...");
    clash_verge_signal::register(feat::quit);
}

async fn init_work_config() {
    logging_error!(Type::Setup, init::init_config().await);
}

async fn init_tray() {
    logging_error!(Type::Setup, Tray::global().init().await);
}

async fn init_verge_config() {
    logging_error!(Type::Setup, Config::init_runtime_config().await);
}

async fn init_verge_config_before_window() -> bool {
    let result = Config::init_config_before_window().await;
    let success = result.is_ok();
    logging_error!(Type::Setup, result);
    success
}

async fn init_service_manager() -> bool {
    clash_verge_service_ipc::set_config(Some(ServiceManager::config())).await;

    SERVICE_MANAGER.detect_startup_status().await
}

async fn init_core_manager() -> bool {
    match CoreManager::global().init().await {
        Ok(initialized) => initialized,
        Err(error) => {
            logging!(error, Type::Setup, "core manager initialization failed: {error:#}");
            CoreManager::global().record_startup_error(CoreFailure::StartFailed(format!("{error:#}")));
            Handle::notice(NoticeStatus::CoreStartError, "");
            false
        }
    }
}

async fn refresh_tray_menu() {
    logging_error!(Type::Setup, Tray::global().update_part().await);
}

async fn init_window() {
    let is_silent_start = Config::verge().await.data_arc().enable_silent_start.unwrap_or(false);
    WindowManager::create_window(!is_silent_start).await;
}

#[cfg(target_os = "macos")]
async fn resolve_dock_show() {
    let is_silent_start = Config::verge().await.data_arc().enable_silent_start.unwrap_or(false);
    if is_silent_start {
        Handle::global().set_activation_policy_accessory();
    }
}

fn resolve_done() {
    RESOLVE_DONE.store(true, Ordering::Release);
}

pub(crate) fn is_resolve_done() -> bool {
    RESOLVE_DONE.load(Ordering::Acquire)
}

#[cfg(test)]
mod tests {
    use super::open_ui;
    use crate::core::runstate::{FakeEnv, RunStateStore};
    use parking_lot::Mutex;
    use std::time::Duration;

    #[tokio::test(start_paused = true)]
    async fn the_window_and_tray_open_while_the_service_restores_its_core() {
        let store = RunStateStore::new(FakeEnv::new().service_unreachable());
        let opened = Mutex::new(Vec::new());
        let startup = open_ui(
            true,
            async {},
            async { opened.lock().push("window") },
            async { opened.lock().push("tray") },
            async {
                let _ = store.await_ready(61, Duration::from_millis(500)).await;
            },
        );

        let still_waiting = tokio::time::timeout(Duration::from_secs(1), startup).await.is_err();

        assert!(still_waiting, "config and the core must wait for the service");
        assert_eq!(*opened.lock(), ["window", "tray"]);
        assert!(!store.state().service_needs_attention());
    }
}
