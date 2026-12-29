// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加
use crate::config::{Config, MixedPort};
use crate::core::runstate::OwnerRecoveryReason;
use crate::core::{CoreManager, handle::Handle, manager::RunningMode, service};
use crate::utils::{dirs, server};
use anyhow::{Context as _, Result, ensure};
use clash_verge_logging::{Type, logging};
use clash_verge_service_ipc::{self as ipc, OwnerCredentials, ReattachRequest, StartClashRequest};
use serde::{Deserialize, Serialize};
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

const RECORD: &str = "core-handoff.json";

struct AttachAttempts {
    first: AtomicBool,
    retry: AtomicBool,
}

impl AttachAttempts {
    const fn new() -> Self {
        Self {
            first: AtomicBool::new(true),
            retry: AtomicBool::new(false),
        }
    }

    fn recover(&self, reason: OwnerRecoveryReason) {
        self.retry
            .store(reason == OwnerRecoveryReason::TransportFailure, Ordering::Release);
    }

    fn take_first_start(&self) -> Option<bool> {
        let first = self.first.swap(false, Ordering::AcqRel);
        let retry = self.retry.swap(false, Ordering::AcqRel);
        (first || retry).then_some(first)
    }
}

static ATTEMPTS: AttachAttempts = AttachAttempts::new();

pub(crate) fn after_owner_loss(reason: OwnerRecoveryReason) {
    ATTEMPTS.recover(reason);
}

pub(crate) fn retry() {
    after_owner_loss(OwnerRecoveryReason::TransportFailure);
}

static UPDATED: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Reason {
    Update,
    Restart,
    KeepAlive,
}

#[derive(Serialize, Deserialize)]
struct Handoff {
    timestamp: i64,
    reason: Reason,
    config_sha256: String,
}

pub(crate) fn installed() {
    UPDATED.store(true, Ordering::Release);
}

pub(crate) fn restart_reason() -> Reason {
    if UPDATED.load(Ordering::Acquire) {
        Reason::Update
    } else {
        Reason::Restart
    }
}

pub(crate) fn can_handoff() -> bool {
    matches!(*CoreManager::global().get_running_mode(), RunningMode::Service)
        && service::active_config_digest().is_some()
}

fn save_handoff(reason: Reason, config_sha256: String) -> Result<()> {
    let home = dirs::app_home_dir()?;
    let path = home.join(RECORD);
    let tmp = home.join(format!(".{RECORD}.{}", std::process::id()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    let record = Handoff {
        timestamp: chrono::Utc::now().timestamp(),
        reason,
        config_sha256,
    };
    serde_json::to_writer(options.open(&tmp)?, &record)?;
    std::fs::rename(tmp, path)?;
    Ok(())
}

pub(crate) fn record_handoff(reason: Reason) {
    if let Some(digest) = service::active_config_digest()
        && let Err(error) = save_handoff(reason, digest)
    {
        logging!(warn, Type::Service, "Could not record core handoff: {error}");
    }
}

pub(crate) async fn handoff(reason: Reason) -> bool {
    let _life = CoreManager::global().lifecycle_lock.lock().await;
    if !can_handoff() {
        return false;
    }
    record_handoff(reason);
    server::shutdown_embedded_server();
    logging!(info, Type::Service, "Keeping the service core running for {reason:?}");
    match reason {
        Reason::KeepAlive => Handle::app_handle().exit(0),
        Reason::Restart | Reason::Update => Handle::app_handle().restart(),
    }
    true
}

pub(crate) async fn quit_keep_alive() {
    if !can_handoff() || Handle::global().is_exiting() {
        return;
    }
    Handle::global().set_is_exiting();
    Config::apply_all_and_save_file().await;
    if !handoff(Reason::KeepAlive).await {
        Handle::global().clear_is_exiting();
    }
}

// The elevated installer can run outside the interactive desktop session.
// Only administrators and SYSTEM may signal this per-process event.
#[cfg(windows)]
fn listen_for_upgrade() -> Result<()> {
    use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};
    use windows_sys::Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError, LocalFree, WAIT_OBJECT_0},
        Security::{
            Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1},
            SECURITY_ATTRIBUTES,
        },
        System::Threading::{CreateEventW, INFINITE, WaitForSingleObject},
    };
    let name: Vec<u16> = format!("Global\\io.github.je00.moonsage.Update.{}\0", std::process::id())
        .encode_utf16()
        .collect();
    let mut attrs = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        ..Default::default()
    };
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            windows_sys::w!("D:P(A;;0x2;;;BA)(A;;0x2;;;SY)"),
            SDDL_REVISION_1,
            &mut attrs.lpSecurityDescriptor,
            std::ptr::null_mut(),
        )
    } == 0
    {
        return Err(std::io::Error::last_os_error().into());
    }
    let raw = unsafe { CreateEventW(&attrs, 0, 0, name.as_ptr()) };
    let error = unsafe { GetLastError() };
    unsafe {
        LocalFree(attrs.lpSecurityDescriptor);
    }
    if raw.is_null() {
        return Err(std::io::Error::from_raw_os_error(error as i32).into());
    }
    let event = unsafe { OwnedHandle::from_raw_handle(raw) };
    ensure!(error != ERROR_ALREADY_EXISTS, "upgrade event already exists");
    std::thread::Builder::new()
        .name("upgrade-handoff".into())
        .spawn(move || {
            while unsafe { WaitForSingleObject(event.as_raw_handle(), INFINITE) } == WAIT_OBJECT_0 {
                crate::process::AsyncHandler::spawn(quit_keep_alive);
            }
        })?;
    Ok(())
}

#[cfg(target_os = "macos")]
mod remote_upgrade {
    use super::{Type, logging, quit_keep_alive, service};
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    use tokio::signal::unix::{SignalKind, signal};

    // launchctl asuser opens the bundle as its owner. The root worker accepts
    // this acknowledgement only from the process running the swapped image.
    const SOCKET: &str = "/var/run/io.github.je00.moonsage.upgrade.sock";

    pub(super) fn require_reattach() -> bool {
        std::env::args_os().nth(1).is_some_and(|a| a == "--moonsage-reattach")
    }

    pub(super) async fn ready(pid: u32) {
        // macOS drops LOCAL_PEERPID on disconnect. Wait for the worker to
        // inspect the sender and close its end before releasing the stream.
        let notify = async {
            let mut socket = tokio::net::UnixStream::connect(SOCKET).await?;
            socket.write_u32(pid).await?;
            socket.read(&mut [0]).await
        };
        let _ = tokio::time::timeout(std::time::Duration::from_secs(5), notify).await;
    }

    pub(super) fn listen() {
        crate::process::AsyncHandler::spawn(|| async {
            let Ok(mut requests) = signal(SignalKind::user_defined1()) else {
                logging!(warn, Type::Service, "Installer handoff unavailable");
                return;
            };
            while requests.recv().await.is_some() {
                quit_keep_alive().await;
            }
        });
        // There is no session to reattach after an ordinary quit.
        if std::env::args_os().nth(1).is_some_and(|a| a == "--moonsage-start") {
            crate::process::AsyncHandler::spawn(|| async {
                for _ in 0..200 {
                    if service::active_config_digest().is_some() {
                        ready(0).await;
                        return;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                }
            });
        }
    }
}

// The startup port probe runs before CoreManager starts the service or sidecar.
pub(crate) fn prepare_startup() {
    #[cfg(target_os = "macos")]
    {
        static LISTENER: std::sync::Once = std::sync::Once::new();
        LISTENER.call_once(remote_upgrade::listen);
    }
    #[cfg(windows)]
    {
        static LISTENER: std::sync::Once = std::sync::Once::new();
        LISTENER.call_once(|| {
            if let Err(error) = listen_for_upgrade() {
                logging!(warn, Type::Service, "Installer handoff unavailable: {error}");
            }
        });
    }
    if let Ok(path) = dirs::ipc_path() {
        let _ = Handle::mihomo().update_socket_path(path.to_string_lossy());
    }
    if let Ok(home) = dirs::app_home_dir() {
        let path = home.join(RECORD);
        if let Ok(bytes) = std::fs::read(&path) {
            let _ = std::fs::remove_file(path);
            if let Ok(record) = serde_json::from_slice::<Handoff>(&bytes)
                && (0..=300).contains(&(chrono::Utc::now().timestamp().saturating_sub(record.timestamp)))
            {
                logging!(info, Type::Service, "Recent core handoff: {:?}", record.reason);
            }
        }
    }
}

#[derive(PartialEq, Eq)]
pub(crate) enum ServiceStart {
    Started,
    Reattached,
    ConfigChanged,
}

pub(crate) async fn try_reattach(owner: &OwnerCredentials, start: &StartClashRequest) -> Option<ServiceStart> {
    let first_start = ATTEMPTS.take_first_start()?;
    #[cfg(not(target_os = "macos"))]
    let _ = first_start;
    match attach(owner, start).await {
        Ok(result) => {
            let changed =
                result.unconfirmed_config_sha256.is_some() || start.runtime.config_sha256() != result.config_sha256;
            super::core_liveness::reattached(result.unconfirmed_config_sha256.as_deref());
            service::activate_service_session(
                result.session.generation,
                start.proposed_session_token.clone(),
                result.config_sha256,
            )
            .await;
            #[cfg(target_os = "macos")]
            if first_start && remote_upgrade::require_reattach() {
                // Applying a new runtime here can fall back to replacing the
                // core. Keep its live configuration until a later user action.
                if changed {
                    logging!(
                        info,
                        Type::Service,
                        "Preserving the live configuration during remote upgrade"
                    );
                }
                remote_upgrade::ready(result.core_pid).await;
                return Some(ServiceStart::Reattached);
            }
            Some(if changed {
                ServiceStart::ConfigChanged
            } else {
                ServiceStart::Reattached
            })
        }
        Err(error) => {
            // Normal startup would replace the running core and break every
            // connection. Leave it untouched for the worker to restore the app.
            #[cfg(target_os = "macos")]
            if first_start && remote_upgrade::require_reattach() {
                logging!(error, Type::Service, "Remote upgrade could not reattach: {error}");
                std::process::exit(1);
            }
            logging!(debug, Type::Service, "Continuing with normal core start: {error}");
            None
        }
    }
}

async fn attach(owner: &OwnerCredentials, start: &StartClashRequest) -> Result<ipc::ReattachResult> {
    let status = ipc::get_status(owner).await?;
    ensure!(status.code == 0);
    let status = status.data.context("missing owner status")?;
    ensure!(status.is_active && status.desired_core_should_be_running);
    let core_pid = status.core_pid.context("no live core")?;
    let core_sha256 = status.core_sha256.context("missing core digest")?;
    let name = Path::new(&start.runtime.core_path)
        .file_name()
        .context("no core name")?;
    // Compare the running image with the approved copy. The new app may bundle a pending update.
    let requirements = [ipc::CoreRequirement {
        name: name.to_string_lossy().into_owned(),
        sha256: Some(core_sha256.clone()),
    }];
    let installation = ipc::inspect_installation(&requirements).await?;
    ensure!(installation.protocol.supports_reattach() && installation.satisfies(&requirements));
    let request = ReattachRequest {
        proposed_session_token: start.proposed_session_token.clone(),
        core_pid,
        core_sha256,
    };
    let reply = ipc::reattach(owner, &request).await?;
    ensure!(reply.code == 0);
    let result = reply.data.context("missing reattach result")?;
    ensure!(result.core_pid == core_pid && result.core_ipc_path == ipc::mihomo_ipc_path(&owner.identity));
    Handle::mihomo().update_socket_path(&result.core_ipc_path)?;
    #[cfg(windows)]
    let port = probe_windows_port(MixedPort::desired().await, || async {
        Ok(Handle::mihomo().get_base_config().await?.mixed_port)
    })
    .await?;
    #[cfg(not(windows))]
    let port = Handle::mihomo().get_base_config().await?.mixed_port;
    #[cfg(not(windows))]
    ensure!(port != 0 && port == MixedPort::desired().await);
    logging!(
        info,
        Type::Service,
        "Reattached to core PID {core_pid}, mixed port {port}"
    );
    Ok(result)
}

// Reattach has already committed the new owner session. Only the read on the
// core's named pipe can be repeated without rotating that session again.
#[cfg(any(windows, test))]
pub(super) async fn probe_windows_port<F>(desired: u16, mut probe: impl FnMut() -> F + Send) -> Result<u16>
where
    F: Future<Output = Result<u16>> + Send,
{
    use crate::utils::retry::{RetryError, RetryPolicy, retry};
    use std::{num::NonZeroUsize, time::Duration};

    let policy = RetryPolicy::fixed(NonZeroUsize::MIN.saturating_add(2), Duration::from_millis(150));
    let read = retry(policy, |_| {
        let attempt = probe();
        async move { attempt.await.map_err(RetryError::Retry) }
    });
    let port = tokio::time::timeout(Duration::from_secs(2), read).await??;
    ensure!(port != 0 && port == desired);
    Ok(port)
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn proxy_matches(sys: &sysproxy::Sysproxy, auto: &sysproxy::Autoproxy) -> Result<bool> {
    use sysproxy::{Autoproxy, Sysproxy};
    let current = Sysproxy::get_system_proxy()?;
    let pac = Autoproxy::get_auto_proxy()?;
    #[cfg(target_os = "windows")]
    let global_matches = !sys.enable || {
        use winreg::{RegKey, enums};
        // sysproxy reads only one entry from a per-protocol list, but writes a single global endpoint.
        let settings = RegKey::predef(enums::HKEY_CURRENT_USER).open_subkey_with_flags(
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Internet Settings",
            enums::KEY_QUERY_VALUE,
        )?;
        let server: String = settings.get_value("ProxyServer")?;
        server == format!("{}:{}", sys.host, sys.port) && current.bypass == sys.bypass
    };
    #[cfg(not(target_os = "windows"))]
    let global_matches = !sys.enable || current == *sys;
    #[cfg(target_os = "linux")]
    if sys.enable {
        for endpoint in [Sysproxy::get_http()?, Sysproxy::get_https()?, Sysproxy::get_socks()?] {
            if endpoint.host != sys.host || endpoint.port != sys.port {
                return Ok(false);
            }
        }
    }
    Ok(current.enable == sys.enable && global_matches && pac.enable == auto.enable && (!auto.enable || pac == *auto))
}

#[cfg(test)]
mod recovery_tests {
    use super::*;
    #[test]
    fn transport_recovery_never_repeats_remote_upgrade_semantics() {
        let attempts = AttachAttempts::new();
        assert_eq!(attempts.take_first_start(), Some(true));
        assert_eq!(attempts.take_first_start(), None);
        attempts.recover(OwnerRecoveryReason::SameOwnerFailure);
        assert_eq!(attempts.take_first_start(), None);
        attempts.recover(OwnerRecoveryReason::TransportFailure);
        assert_eq!(attempts.take_first_start(), Some(false));
        assert_eq!(attempts.take_first_start(), None);
    }
}
