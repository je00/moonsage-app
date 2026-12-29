// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加
use super::{manager::CORE_MANAGER, runtime::read_core_runtime_record};
use crate::{CoreRequirement, management::sha256_file, service_paths};
use anyhow::{Context as _, Result, ensure};
use std::{path::Path, sync::OnceLock};

#[derive(PartialEq, Eq)]
struct Launch {
    binary: String,
    settings: String,
}

static STARTED: OnceLock<Launch> = OnceLock::new();

#[cfg(target_os = "macos")]
fn settings() -> Result<String> {
    let installed = Path::new("/Library/LaunchDaemons").join(format!("{}.plist", crate::MACOS_SERVICE_ID));
    // The installer moves the same settings outside the boot scan during
    // a trial. A power loss must only launch the independent recovery job.
    if !installed.try_exists()?
        && Path::new("/Library/LaunchDaemons/io.github.je00.moonsage.rollback.plist").try_exists()?
    {
        return sha256_file(&Path::new("/private/var/db").join(format!("{}.trial.plist", crate::MACOS_SERVICE_ID)));
    }
    sha256_file(&installed)
}

#[cfg(target_os = "linux")]
fn settings() -> Result<String> {
    sha256_file(&Path::new("/etc/systemd/system").join(format!("{}.service", crate::SERVICE_SLUG)))
}

#[cfg(windows)]
fn settings() -> Result<String> {
    use platform_lib::{
        service::ServiceAccess,
        service_manager::{ServiceManager, ServiceManagerAccess},
    };
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)?;
    let service = manager.open_service(crate::WINDOWS_SERVICE_NAME, ServiceAccess::QUERY_CONFIG)?;
    Ok(format!(
        "{:?} {:?} {} {}",
        service.query_config()?,
        service.get_failure_actions()?,
        service.get_failure_actions_on_non_crash_failures()?,
        crate::management::windows_delayed_start(&service)?
    ))
}

fn snapshot() -> Result<Launch> {
    let exe = std::env::current_exe()?;
    ensure!(std::env::args_os().len() == 1);
    #[cfg(target_os = "macos")]
    let expected = Path::new("/Library/PrivilegedHelperTools")
        .join(format!("{}.bundle/Contents/MacOS", crate::MACOS_SERVICE_ID))
        .join(crate::SERVICE_BINARY);
    #[cfg(not(target_os = "macos"))]
    let expected =
        service_paths()?
            .install_dir()
            .join(format!("{}{}", crate::SERVICE_BINARY, std::env::consts::EXE_SUFFIX));
    ensure!(exe.canonicalize()? == expected.canonicalize()?);
    #[cfg(target_os = "linux")]
    let exe = std::path::PathBuf::from("/proc/self/exe");
    Ok(Launch {
        binary: sha256_file(&exe)?,
        settings: settings()?,
    })
}

// Capture before accepting any requests. An inspection may be the first one
// after an atomic rename, so lazily caching the disk image there is unsafe.
pub(super) fn record() {
    if let Ok(launch) = snapshot() {
        let _ = STARTED.set(launch);
    }
}

pub(super) fn matches(installed: &str) -> bool {
    STARTED
        .get()
        .is_some_and(|start| start.binary == installed && settings().is_ok_and(|now| now == start.settings))
}

// Compare only the requested core. A different, independently installed
// channel must not cause the currently selected one to restart.
pub(super) async fn running_core_matches(requirements: &[CoreRequirement], managed: bool) -> Result<bool> {
    let manager = CORE_MANAGER.lock().await;
    let Some((pid, config)) = manager.running_core_config().await else {
        return Ok(!managed);
    };
    let config = config.core_config;
    let name = Path::new(&config.core_path).file_name().context("missing core name")?;
    let Some(required) = requirements.iter().find(|r| name == std::ffi::OsStr::new(&r.name)) else {
        return Ok(true);
    };
    let Some(record) = read_core_runtime_record().await? else {
        return Ok(false);
    };
    if pid != record.pid
        || record.ipc_path != config.core_ipc_path
        || record.core_sha256.is_none()
        || record.core_sha256 != required.sha256
    {
        return Ok(false);
    }
    let Some(applied) = manager.config_digests.lock().await.applied.clone() else {
        return Ok(false);
    };
    let path = config.config_path;
    drop(manager);
    let sum = tokio::task::spawn_blocking(move || sha256_file(Path::new(&path))).await??;
    Ok(applied == sum && super::process::process_identity(pid)?.as_ref() == Some(&record.identity))
}

// The installer's repair gate serializes publications. Ignore markers for
// replaced children and expired requests left behind by a crashed installer.
pub(super) async fn wait_for_refresh(child: Option<u32>) {
    let Ok(paths) = service_paths() else {
        return std::future::pending().await;
    };
    let marker = paths.install_dir().join("refresh-core");
    loop {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        if marker.try_exists().unwrap_or(false)
            && let Ok(when) = marker.metadata().and_then(|m| m.modified())
            && when.elapsed().is_ok_and(|age| age.as_secs() < 12)
            && let Ok(request) = std::fs::read_to_string(&marker)
            && let Ok(pid) = request.parse::<u32>()
            && child == Some(pid)
            && std::fs::remove_file(&marker).is_ok()
        {
            return;
        }
    }
}
