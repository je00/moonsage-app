use crate::config::Config;
use crate::core::lightweight;
use crate::core::notify::NoticeStatus;
use crate::core::{CoreManager, handle};
use crate::utils;
use crate::utils::window_manager::WindowManager;
use anyhow::{Context as _, anyhow};
use clash_verge_logging::{Type, logging};
use parking_lot::Mutex;
use std::sync::mpsc::RecvTimeoutError;
use tokio::time::Duration;
#[cfg(target_os = "macos")]
use tokio::time::timeout;

#[cfg(target_os = "windows")]
const SESSION_ENDING_STOP_TIMEOUT: Duration = Duration::from_secs(2);
// TODO(macOS): a DNS script already running can outlast this and write after exit.
#[cfg(not(target_os = "windows"))]
const SESSION_ENDING_STOP_TIMEOUT: Duration = Duration::from_secs(3);

// Outlasts the script's own kill deadline.
#[cfg(target_os = "macos")]
const DNS_RESTORE_TIMEOUT: Duration =
    crate::utils::resolve::dns::DNS_SCRIPT_TIMEOUT.saturating_add(Duration::from_secs(1));
#[cfg(not(target_os = "macos"))]
const DNS_RESTORE_TIMEOUT: Duration = Duration::ZERO;

// MoonSage（Z8i）：停内核失败以后替服务关系统代理、拼管理员计划的上限（moonsage::exit_fallback）。
#[cfg(target_os = "macos")]
const PROXY_FALLBACK_TIMEOUT: Duration = crate::moonsage::exit_fallback::PROXY_TIMEOUT;
#[cfg(not(target_os = "macos"))]
const PROXY_FALLBACK_TIMEOUT: Duration = Duration::ZERO;
#[cfg(target_os = "macos")]
const ADMIN_PLAN_TIMEOUT: Duration = crate::moonsage::exit_fallback::PLAN_TIMEOUT;
#[cfg(not(target_os = "macos"))]
const ADMIN_PLAN_TIMEOUT: Duration = Duration::ZERO;

// Backstop for when the cleanup's own deadlines cannot fire.
const SESSION_ENDING_HARD_DEADLINE: Duration = SESSION_ENDING_STOP_TIMEOUT
    .saturating_add(PROXY_FALLBACK_TIMEOUT)
    .saturating_add(DNS_RESTORE_TIMEOUT)
    .saturating_add(ADMIN_PLAN_TIMEOUT)
    .saturating_add(Duration::from_secs(1));
// MoonSage（Z8i 审查低 5）：被要求退出时主线程最多占这么久，别再往上加
const _: () = assert!(SESSION_ENDING_HARD_DEADLINE.as_secs() <= 15);

/// MoonSage（Z8i）：停内核失败以后以当前用户改回代理、DNS 的一步。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub enum RestoreStep {
    Done,
    /// 失败了，原因不是权限（以 root 再跑一遍也一样）：只记日志
    Failed,
    /// 没有管理员权限写不了：退出时可以起管理员认证，启动时提议「修复」
    NeedsAdmin,
}

#[derive(Debug, Clone, Default)]
pub struct CleanupResult {
    pub all_success: bool,
    pub core_stopped: bool,
    /// Why the stop failed, for the cancelled-exit notice.
    pub stop_error: Option<String>,
}

/// MoonSage（Z8i）：服务已经没了（IPC 口不在）时停不了内核。上游这里清掉退出标志、弹通知，照样退出，靠后面的
/// 尽力清理再停一次，服务没了那一次也停不了，代理、DNS 都留着（z8-mac 实测）；改成就地改回再退。
const fn should_abort_exit_after_cleanup(core_stopped: bool, service_gone: bool) -> bool {
    !core_stopped && !service_gone
}

/// MoonSage（Z8i）：macOS 上特权服务的 IPC 口没人在听了（被卸了、被杀了留下旧的套接字文件）。
/// 连一下：文件不在、连上被拒都算没了；连得上、没权限连这些算在（照上游）。
#[cfg(target_os = "macos")]
fn service_ipc_gone() -> bool {
    matches!(
        std::os::unix::net::UnixStream::connect(clash_verge_service_ipc::IPC_PATH),
        Err(error) if matches!(error.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused)
    )
}
#[cfg(not(target_os = "macos"))]
const fn service_ipc_gone() -> bool {
    false
}

async fn run_exit_cleanup_transition<Stop, StopFuture, Ancillary, AncillaryFuture>(
    stop_core: Stop,
    ancillary_cleanup: Ancillary,
) -> CleanupResult
where
    Stop: FnOnce() -> StopFuture,
    StopFuture: std::future::Future<Output = bool>,
    Ancillary: FnOnce() -> AncillaryFuture,
    AncillaryFuture: std::future::Future<Output = bool>,
{
    if !stop_core().await {
        return CleanupResult::default();
    }
    CleanupResult {
        all_success: ancillary_cleanup().await,
        core_stopped: true,
        stop_error: None,
    }
}

async fn run_interactive_cleanup_transition<Stop, StopFuture, Ancillary, AncillaryFuture>(
    stop_core: Stop,
    ancillary_cleanup: Ancillary,
) -> CleanupResult
where
    Stop: FnOnce() -> StopFuture,
    StopFuture: std::future::Future<Output = bool>,
    Ancillary: FnOnce() -> AncillaryFuture,
    AncillaryFuture: std::future::Future<Output = bool>,
{
    run_exit_cleanup_transition(stop_core, ancillary_cleanup).await
}

/// MoonSage（Z8i）：这条退出拦不住，停内核失败也要接着把系统代理、DNS 改回去，不然用户断网。
/// 交互退出（`run_interactive_cleanup_transition`）照旧。
async fn run_session_ending_cleanup_transition<
    Stop,
    StopFuture,
    DeadlineFuture,
    ProxyFallback,
    ProxyFallbackFuture,
    RestoreDns,
    RestoreDnsFuture,
    ServiceGone,
    AdminFallback,
    AdminFallbackFuture,
>(
    stop_core: Stop,
    stop_deadline: DeadlineFuture,
    clear_proxy_after_failed_stop: ProxyFallback,
    restore_dns: RestoreDns,
    service_gone: ServiceGone,
    admin_fallback: AdminFallback,
) -> CleanupResult
where
    Stop: FnOnce() -> StopFuture,
    StopFuture: std::future::Future<Output = bool>,
    DeadlineFuture: std::future::Future<Output = ()>,
    ProxyFallback: FnOnce() -> ProxyFallbackFuture,
    ProxyFallbackFuture: std::future::Future<Output = RestoreStep>,
    RestoreDns: FnOnce() -> RestoreDnsFuture,
    RestoreDnsFuture: std::future::Future<Output = RestoreStep>,
    ServiceGone: FnOnce() -> bool,
    AdminFallback: FnOnce(bool, bool) -> AdminFallbackFuture,
    AdminFallbackFuture: std::future::Future<Output = ()>,
{
    let core_stopped = tokio::select! {
        biased;
        stopped = stop_core() => stopped,
        () = stop_deadline => false,
    };
    let (proxy, dns) = if core_stopped {
        // A stopped core already took the system proxy down with it.
        (RestoreStep::Done, restore_dns().await)
    } else {
        restore_after_failed_stop_with(clear_proxy_after_failed_stop, restore_dns, service_gone, admin_fallback).await
    };
    CleanupResult {
        all_success: core_stopped && proxy == RestoreStep::Done && dns == RestoreStep::Done,
        core_stopped,
        stop_error: None,
    }
}

/// MoonSage（Z8i）：停内核失败以后以当前用户关代理、改回 DNS。有一半是因为没有管理员权限才改不回、服务又确实没了，
/// 才起管理员认证（审查中 3：服务还在只是慢、原因不是权限都不起）；起的那一下只拼要管理员的那一半（中 2）。
async fn restore_after_failed_stop_with<Proxy, ProxyFuture, Dns, DnsFuture, Gone, Admin, AdminFuture>(
    clear_proxy: Proxy,
    restore_dns: Dns,
    service_gone: Gone,
    admin: Admin,
) -> (RestoreStep, RestoreStep)
where
    Proxy: FnOnce() -> ProxyFuture,
    ProxyFuture: std::future::Future<Output = RestoreStep>,
    Dns: FnOnce() -> DnsFuture,
    DnsFuture: std::future::Future<Output = RestoreStep>,
    Gone: FnOnce() -> bool,
    Admin: FnOnce(bool, bool) -> AdminFuture,
    AdminFuture: std::future::Future<Output = ()>,
{
    let proxy = clear_proxy().await;
    let dns = restore_dns().await;
    let (proxy_needs_admin, dns_needs_admin) = (proxy == RestoreStep::NeedsAdmin, dns == RestoreStep::NeedsAdmin);
    if (proxy_needs_admin || dns_needs_admin) && service_gone() {
        admin(proxy_needs_admin, dns_needs_admin).await;
    }
    (proxy, dns)
}

/// macOS 上服务模式的系统代理是服务写的、停内核时由服务关；服务没了就没人关，这里以当前用户关。
/// 别的系统停内核之前 App 自己先关了代理（本机那条路），停失败时没有要补的。
#[cfg(target_os = "macos")]
async fn clear_proxy_after_failed_stop() -> RestoreStep {
    crate::moonsage::exit_fallback::clear_proxy_step("Core stop failed").await
}
// 别的系统上没有要等的，照 restore_dns_after_core_stop 的样子留成 async（当回调传）
#[cfg(not(target_os = "macos"))]
#[allow(clippy::unused_async)]
async fn clear_proxy_after_failed_stop() -> RestoreStep {
    RestoreStep::Done
}

/// 被要求退出（和服务没了时的托盘「退出」）时改回 DNS。
#[cfg(target_os = "macos")]
async fn restore_dns_on_session_ending() -> RestoreStep {
    crate::moonsage::exit_fallback::restore_dns_step("Exit cleanup", DNS_RESTORE_TIMEOUT).await
}
#[cfg(not(target_os = "macos"))]
#[allow(clippy::unused_async)]
async fn restore_dns_on_session_ending() -> RestoreStep {
    RestoreStep::Done
}

/// 以当前用户改不回、要管理员：macOS 上起一次管理员认证（不等它，moonsage::exit_fallback）。
#[cfg(target_os = "macos")]
async fn admin_fallback_after_failed_cleanup(proxy: bool, dns: bool) {
    crate::moonsage::exit_fallback::escalate_on_exit(proxy, dns).await;
}
#[cfg(not(target_os = "macos"))]
#[allow(clippy::unused_async)]
async fn admin_fallback_after_failed_cleanup(_proxy: bool, _dns: bool) {}

async fn restore_dns_after_core_stop() -> bool {
    #[cfg(target_os = "macos")]
    match timeout(DNS_RESTORE_TIMEOUT, crate::utils::resolve::dns::restore_public_dns()).await {
        Ok(Ok(())) => {
            logging!(debug, Type::Window, "DNS设置已恢复");
            true
        }
        Ok(Err(err)) => {
            logging!(warn, Type::Window, "恢复DNS设置失败: {err:#}");
            false
        }
        Err(_) => {
            logging!(warn, Type::Window, "恢复DNS设置超时");
            false
        }
    }
    #[cfg(not(target_os = "macos"))]
    true
}

pub async fn open_or_close_dashboard() {
    if lightweight::is_in_lightweight_mode() {
        let _ = lightweight::exit_lightweight_mode().await;
        return;
    }

    let result = WindowManager::toggle_main_window().await;
    logging!(info, Type::Window, "Window toggle result: {result:?}");
}

pub async fn quit() {
    logging!(debug, Type::System, "启动退出流程");
    // 设置退出标志
    handle::Handle::global().set_is_exiting();

    Config::apply_all_and_save_file().await;

    let mut cleanup_result = clean_async().await;
    let service_gone = !cleanup_result.core_stopped && service_ipc_gone();
    if service_gone {
        logging!(
            warn,
            Type::System,
            "Core stop failed and the service IPC is gone; restoring the system proxy and DNS, then exiting"
        );
        let (proxy, dns) = restore_after_failed_stop_with(
            clear_proxy_after_failed_stop,
            restore_dns_on_session_ending,
            || true,
            admin_fallback_after_failed_cleanup,
        )
        .await;
        cleanup_result.all_success =
            proxy == RestoreStep::Done && dns == RestoreStep::Done && cleanup_result.all_success;
    }

    logging!(
        info,
        Type::System,
        "资源清理完成，退出代码: {}",
        if cleanup_result.all_success { 0 } else { 1 }
    );

    if should_abort_exit_after_cleanup(cleanup_result.core_stopped, service_gone) {
        handle::Handle::global().clear_is_exiting();
        // A failed stop may still have marked the core stopped, and exit cleanup skipped the DNS restore.
        // A core that kept running keeps its DNS, whatever an unapplied config draft says.
        #[cfg(target_os = "macos")]
        {
            let manager = CoreManager::global();
            let _lifecycle = manager.lifecycle_lock.lock().await;
            if matches!(
                *manager.get_running_mode(),
                crate::core::manager::RunningMode::NotRunning
            ) {
                crate::utils::resolve::dns::sync_public_dns().await;
            }
        }
        handle::Handle::notice(
            NoticeStatus::AppQuitCoreStopFailed,
            cleanup_result.stop_error.unwrap_or_default(),
        );
    }

    utils::server::shutdown_embedded_server();
    let app_handle = handle::Handle::app_handle();
    app_handle.exit(if cleanup_result.all_success { 0 } else { 1 });
}

pub async fn clean_async() -> CleanupResult {
    let stop_error = Mutex::new(None);
    let mut result = run_interactive_cleanup_transition(
        || async {
            logging!(debug, Type::System, "Stopping core for interactive quit or restart");
            match CoreManager::global().stop_core().await {
                Ok(()) => true,
                Err(error) => {
                    logging!(
                        warn,
                        Type::Window,
                        "Controlled core stop failed; interactive quit or restart must remain cancelled: {error:#}"
                    );
                    *stop_error.lock() = Some(format!("{error:#}"));
                    false
                }
            }
        },
        restore_dns_after_core_stop,
    )
    .await;
    result.stop_error = stop_error.into_inner();

    logging!(
        info,
        Type::System,
        "Interactive cleanup complete - core stopped: {}, all cleanup successful: {}",
        result.core_stopped,
        result.all_success
    );

    result
}

pub fn clean_session_ending_with_hard_deadline() -> Option<CleanupResult> {
    match run_with_hard_deadline(clean_session_ending_best_effort, SESSION_ENDING_HARD_DEADLINE) {
        Ok(result) => Some(result),
        Err(error) => {
            logging!(
                warn,
                Type::System,
                "Session-ending cleanup abandoned; exiting without it: {error:#}"
            );
            None
        }
    }
}

/// Avoids the app runtime, whose workers may wait on the blocked main thread.
fn run_with_hard_deadline<F, Fut, T>(cleanup: F, deadline: Duration) -> anyhow::Result<T>
where
    F: FnOnce() -> Fut + Send + 'static,
    Fut: std::future::Future<Output = T>,
    T: Send + 'static,
{
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("clash-verge-session-ending".into())
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(runtime) => runtime,
                Err(error) => {
                    let _ = sender.send(Err(error));
                    return;
                }
            };
            // Send first: dropping the runtime waits for blocking tasks.
            let _ = sender.send(Ok(runtime.block_on(cleanup())));
        })
        .context("failed to spawn the cleanup thread")?;
    match receiver.recv_timeout(deadline) {
        Ok(result) => result.context("failed to build the cleanup runtime"),
        Err(RecvTimeoutError::Timeout) => Err(anyhow!("still running after {} ms", deadline.as_millis())),
        Err(RecvTimeoutError::Disconnected) => Err(anyhow!("cleanup thread ended without a result")),
    }
}

async fn clean_session_ending_best_effort() -> CleanupResult {
    logging!(
        info,
        Type::System,
        "Starting bounded session-ending best-effort cleanup"
    );

    // launchd stops the service and its child. StopClash would also forget the active owner.
    #[cfg(target_os = "macos")]
    if crate::macos_power::powering_off()
        && matches!(
            *CoreManager::global().get_running_mode(),
            crate::core::manager::RunningMode::Service
        )
    {
        let (proxy, dns) = restore_after_failed_stop_with(
            clear_proxy_for_power_off,
            restore_dns_on_session_ending,
            service_ipc_gone,
            admin_fallback_after_failed_cleanup,
        )
        .await;
        return CleanupResult {
            all_success: proxy == RestoreStep::Done && dns == RestoreStep::Done,
            ..CleanupResult::default()
        };
    }

    let result = run_session_ending_cleanup_transition(
        || async {
                    let _ = handle::Handle::mihomo().clear_all_ws_connections();
                    match CoreManager::global().stop_core().await {
                Ok(()) => {
                                    true
                }
                Err(error) => {
                    logging!(
                        warn,
                        Type::Window,
                        "Session-ending best-effort core stop failed; OS or session exit is already in progress: {error:#}"
                    );
                    false
                }
            }
        },
        async move {
            tokio::time::sleep(SESSION_ENDING_STOP_TIMEOUT).await;
            logging!(
                warn,
                Type::Window,
                "Session-ending best-effort core stop timed out after {} seconds; OS or session exit is already in progress",
                SESSION_ENDING_STOP_TIMEOUT.as_secs()
            );
        },
        clear_proxy_after_failed_stop,
        restore_dns_on_session_ending,
        service_ipc_gone,
        admin_fallback_after_failed_cleanup,
    )
    .await;

    logging!(
        info,
        Type::System,
        "Session-ending best-effort cleanup finished - core stopped: {}, all cleanup successful: {}",
        result.core_stopped,
        result.all_success
    );

    result
}

#[cfg(target_os = "macos")]
async fn clear_proxy_for_power_off() -> RestoreStep {
    use crate::core::proxy_control;

    let clear = async {
        let _lifecycle = CoreManager::global().lifecycle_lock.lock().await;
        proxy_control::stop_guard().await;
        proxy_control::clear().await
    };
    match timeout(SESSION_ENDING_STOP_TIMEOUT, clear).await {
        Ok(Ok(())) => RestoreStep::Done,
        _ => clear_proxy_after_failed_stop().await,
    }
}

#[cfg(target_os = "macos")]
pub async fn hide() {
    use crate::core::lightweight::add_light_weight_timer;

    let enable_auto_light_weight_mode = Config::verge()
        .await
        .data_arc()
        .enable_auto_light_weight_mode
        .unwrap_or(false);

    if enable_auto_light_weight_mode {
        add_light_weight_timer().await;
    }

    if let Some(window) = WindowManager::get_main_window()
        && window.is_visible().unwrap_or(false)
    {
        let _ = window.hide();
    }
    handle::Handle::global().set_activation_policy_accessory();
}

#[cfg(test)]
mod tests {
    use super::{
        RestoreStep, run_interactive_cleanup_transition, run_session_ending_cleanup_transition, run_with_hard_deadline,
        should_abort_exit_after_cleanup,
    };
    use parking_lot::Mutex;
    use std::{
        future::pending,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
            mpsc,
        },
        task::Poll,
        time::Duration,
    };
    use tokio::sync::Barrier;

    struct CancellationProbe {
        cancelled: Arc<AtomicBool>,
        completed: Arc<AtomicBool>,
    }

    impl Drop for CancellationProbe {
        fn drop(&mut self) {
            if !self.completed.load(Ordering::Acquire) {
                self.cancelled.store(true, Ordering::Release);
            }
        }
    }

    #[test]
    fn exit_aborts_when_controlled_core_stop_fails() {
        assert!(should_abort_exit_after_cleanup(false, false));
        assert!(!should_abort_exit_after_cleanup(true, false));
    }

    // Z8i：服务没了就停不了内核，取消退出等于留着断网的代理：改回以后照样退
    #[test]
    fn exit_proceeds_when_the_service_is_gone() {
        assert!(!should_abort_exit_after_cleanup(false, true));
        assert!(!should_abort_exit_after_cleanup(true, true));
    }

    #[test]
    fn hard_deadline_returns_while_cleanup_blocks_its_thread() {
        let (release, blocked) = mpsc::channel::<()>();

        let result = run_with_hard_deadline(
            move || async move {
                let _ = blocked.recv();
            },
            Duration::from_millis(50),
        );

        assert!(matches!(result, Err(error) if error.to_string().starts_with("still running")));
        drop(release);
    }

    #[test]
    fn hard_deadline_cleanup_runs_its_own_timers() {
        let result = run_with_hard_deadline(
            || async {
                tokio::time::sleep(Duration::from_millis(10)).await;
                true
            },
            Duration::from_secs(5),
        );

        assert!(result.is_ok_and(|done| done));
    }

    #[tokio::test]
    async fn interactive_cleanup_awaits_barrier_controlled_stop_without_cancellation() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let stop_started = Arc::new(Barrier::new(2));
        let release_stop = Arc::new(Barrier::new(2));
        let stop_cancelled = Arc::new(AtomicBool::new(false));
        let stop_completed = Arc::new(AtomicBool::new(false));

        let mut cleanup = Box::pin(run_interactive_cleanup_transition(
            {
                let calls = Arc::clone(&calls);
                let stop_started = Arc::clone(&stop_started);
                let release_stop = Arc::clone(&release_stop);
                let stop_cancelled = Arc::clone(&stop_cancelled);
                let stop_completed = Arc::clone(&stop_completed);
                move || async move {
                    let _probe = CancellationProbe {
                        cancelled: stop_cancelled,
                        completed: Arc::clone(&stop_completed),
                    };
                    calls.lock().push("core_stop");
                    stop_started.wait().await;
                    release_stop.wait().await;
                    stop_completed.store(true, Ordering::Release);
                    true
                }
            },
            {
                let calls = Arc::clone(&calls);
                move || async move {
                    calls.lock().push("ancillary_cleanup");
                    true
                }
            },
        ));

        assert!(matches!(futures::poll!(cleanup.as_mut()), Poll::Pending));
        stop_started.wait().await;
        assert!(matches!(futures::poll!(cleanup.as_mut()), Poll::Pending));
        assert!(!stop_cancelled.load(Ordering::Acquire));
        assert_eq!(&*calls.lock(), &["core_stop"]);

        release_stop.wait().await;
        let result = cleanup.await;

        assert!(result.core_stopped);
        assert!(result.all_success);
        assert!(!stop_cancelled.load(Ordering::Acquire));
        assert_eq!(&*calls.lock(), &["core_stop", "ancillary_cleanup"]);
    }

    #[tokio::test]
    async fn interactive_cleanup_does_not_run_ancillary_cleanup_after_stop_failure() {
        let calls = Mutex::new(Vec::new());

        let result = run_interactive_cleanup_transition(
            || async {
                calls.lock().push("core_stop");
                false
            },
            || async {
                calls.lock().push("ancillary_cleanup");
                true
            },
        )
        .await;

        assert!(!result.core_stopped);
        assert!(!result.all_success);
        assert_eq!(&*calls.lock(), &["core_stop"]);
    }

    #[tokio::test]
    async fn session_ending_cleanup_may_cancel_stop_and_still_cleans_up_after_timeout() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let stop_started = Arc::new(Barrier::new(2));
        let deadline_started = Arc::new(Barrier::new(2));
        let release_deadline = Arc::new(Barrier::new(2));
        let stop_cancelled = Arc::new(AtomicBool::new(false));
        let stop_completed = Arc::new(AtomicBool::new(false));

        let mut cleanup = Box::pin(run_session_ending_cleanup_transition(
            {
                let calls = Arc::clone(&calls);
                let stop_started = Arc::clone(&stop_started);
                let stop_cancelled = Arc::clone(&stop_cancelled);
                let stop_completed = Arc::clone(&stop_completed);
                move || async move {
                    let _probe = CancellationProbe {
                        cancelled: stop_cancelled,
                        completed: stop_completed,
                    };
                    calls.lock().push("core_stop".to_owned());
                    stop_started.wait().await;
                    pending::<bool>().await
                }
            },
            {
                let deadline_started = Arc::clone(&deadline_started);
                let release_deadline = Arc::clone(&release_deadline);
                async move {
                    deadline_started.wait().await;
                    release_deadline.wait().await;
                }
            },
            {
                let calls = Arc::clone(&calls);
                move || async move {
                    calls.lock().push("proxy_fallback".to_owned());
                    RestoreStep::Done
                }
            },
            {
                let calls = Arc::clone(&calls);
                move || async move {
                    calls.lock().push("restore_dns".to_owned());
                    RestoreStep::Done
                }
            },
            || true,
            {
                let calls = Arc::clone(&calls);
                move |proxy: bool, dns: bool| async move {
                    calls.lock().push(format!("admin proxy={proxy} dns={dns}"));
                }
            },
        ));

        assert!(matches!(futures::poll!(cleanup.as_mut()), Poll::Pending));
        stop_started.wait().await;
        deadline_started.wait().await;
        assert!(matches!(futures::poll!(cleanup.as_mut()), Poll::Pending));
        assert!(!stop_cancelled.load(Ordering::Acquire));

        release_deadline.wait().await;
        let result = cleanup.await;

        assert!(!result.core_stopped);
        assert!(!result.all_success);
        assert!(stop_cancelled.load(Ordering::Acquire));
        assert_eq!(&*calls.lock(), &["core_stop", "proxy_fallback", "restore_dns"]);
    }

    /// Z8i：尽力清理只看各步的结果，按（停内核，以当前用户关代理，改回 DNS，服务没了）跑一遍，记下走了哪几步。
    async fn session_ending_with(
        stopped: bool,
        proxy: RestoreStep,
        dns: RestoreStep,
        gone: bool,
    ) -> (super::CleanupResult, Vec<String>) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let result = run_session_ending_cleanup_transition(
            {
                let calls = Arc::clone(&calls);
                move || async move {
                    calls.lock().push("core_stop".to_owned());
                    stopped
                }
            },
            pending::<()>(),
            {
                let calls = Arc::clone(&calls);
                move || async move {
                    calls.lock().push("proxy_fallback".to_owned());
                    proxy
                }
            },
            {
                let calls = Arc::clone(&calls);
                move || async move {
                    calls.lock().push("restore_dns".to_owned());
                    dns
                }
            },
            {
                let calls = Arc::clone(&calls);
                move || {
                    calls.lock().push("service_gone?".to_owned());
                    gone
                }
            },
            {
                let calls = Arc::clone(&calls);
                move |proxy: bool, dns: bool| async move {
                    calls.lock().push(format!("admin proxy={proxy} dns={dns}"));
                }
            },
        )
        .await;
        let calls = calls.lock().clone();
        (result, calls)
    }

    use RestoreStep::{Done, Failed, NeedsAdmin};

    // 服务先没了，停内核立刻失败（日志「IPC path unavailable」那次）：照样关代理、改回 DNS；都成了不起认证
    #[tokio::test]
    async fn session_ending_cleanup_restores_proxy_and_dns_after_stop_failure() {
        let (result, calls) = session_ending_with(false, Done, Done, true).await;
        assert!(!result.core_stopped);
        assert!(!result.all_success);
        assert_eq!(calls, ["core_stop", "proxy_fallback", "restore_dns"]);
    }

    // 关代理缺权限、服务没了：只拼代理那一半起认证
    #[tokio::test]
    async fn session_ending_cleanup_escalates_only_the_proxy_half() {
        let (result, calls) = session_ending_with(false, NeedsAdmin, Done, true).await;
        assert!(!result.all_success);
        assert_eq!(
            calls,
            [
                "core_stop",
                "proxy_fallback",
                "restore_dns",
                "service_gone?",
                "admin proxy=true dns=false"
            ]
        );
    }

    // 只有 DNS 缺权限：认证那一下不碰代理（审查中 2）
    #[tokio::test]
    async fn session_ending_cleanup_escalates_only_the_dns_half() {
        let (_, calls) = session_ending_with(false, Done, NeedsAdmin, true).await;
        assert_eq!(
            calls,
            [
                "core_stop",
                "proxy_fallback",
                "restore_dns",
                "service_gone?",
                "admin proxy=false dns=true"
            ]
        );
    }

    // 失败的原因不是权限：以 root 再跑一遍也一样，不起认证（审查中 3）
    #[tokio::test]
    async fn session_ending_cleanup_does_not_escalate_other_failures() {
        let (result, calls) = session_ending_with(false, Failed, Failed, true).await;
        assert!(!result.all_success);
        assert_eq!(calls, ["core_stop", "proxy_fallback", "restore_dns"]);
    }

    // 服务还在（只是停超时、出错）：不起认证（审查中 3）
    #[tokio::test]
    async fn session_ending_cleanup_does_not_escalate_while_the_service_is_there() {
        let (_, calls) = session_ending_with(false, NeedsAdmin, NeedsAdmin, false).await;
        assert_eq!(calls, ["core_stop", "proxy_fallback", "restore_dns", "service_gone?"]);
    }

    // 停下来了就不碰代理（内核那边已经关了），只改回 DNS；正常退出这条不变，DNS 缺权限也照上游不起认证
    #[tokio::test]
    async fn session_ending_cleanup_keeps_the_clean_stop_path() {
        let (result, calls) = session_ending_with(true, Done, Done, true).await;
        assert!(result.core_stopped);
        assert!(result.all_success);
        assert_eq!(calls, ["core_stop", "restore_dns"]);

        let (result, calls) = session_ending_with(true, Done, NeedsAdmin, true).await;
        assert!(result.core_stopped);
        assert!(!result.all_success);
        assert_eq!(calls, ["core_stop", "restore_dns"]);
    }

    // 托盘「退出」服务没了时走的同一步（quit() 里 service_gone 已核过，传 || true）
    #[tokio::test]
    async fn restore_after_failed_stop_runs_both_halves_then_escalates() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let (proxy, dns) = super::restore_after_failed_stop_with(
            {
                let calls = Arc::clone(&calls);
                move || async move {
                    calls.lock().push("proxy".to_owned());
                    NeedsAdmin
                }
            },
            {
                let calls = Arc::clone(&calls);
                move || async move {
                    calls.lock().push("dns".to_owned());
                    NeedsAdmin
                }
            },
            || true,
            {
                let calls = Arc::clone(&calls);
                move |proxy: bool, dns: bool| async move {
                    calls.lock().push(format!("admin proxy={proxy} dns={dns}"));
                }
            },
        )
        .await;
        assert_eq!((proxy, dns), (NeedsAdmin, NeedsAdmin));
        assert_eq!(&*calls.lock(), &["proxy", "dns", "admin proxy=true dns=true"]);
    }
}
