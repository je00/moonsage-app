use anyhow::{Context as _, bail, ensure};
use clash_verge_logging::{Type, logging};
use serde_yaml_ng::{Mapping, Value};
use std::{
    io::Read as _,
    os::unix::process::CommandExt as _,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

pub(crate) const DNS_STATE_FILE: &str = ".original_dns.txt";
pub(crate) const DNS_BACKUP_DIR: &str = ".original_dns";
// Any address routed into TUN works, since dns-hijack answers it; the value only matters if left behind.
pub(crate) const PLACEHOLDER_DNS: &str = "114.114.114.114";
// Scripts run under lifecycle_lock, and networksetup waits for other preference writers without a limit.
pub(crate) const DNS_SCRIPT_TIMEOUT: Duration = Duration::from_secs(5);

static DNS_LOCK: Mutex<()> = Mutex::const_new(());

/// MoonSage（Z8i）：networksetup 没有管理员权限时的退出码（上游 sysproxy 在 macOS 26.6.1 上见过），
/// unset_dns.sh 照它整体退出。
const DNS_NEEDS_ADMIN_EXIT: i32 = 14;

/// MoonSage（Z8i）：改回 DNS 要管理员权限（unset_dns.sh 退 14）。退出时、启动时据此才起或才提议管理员认证。
#[derive(Debug)]
pub(crate) struct DnsNeedsAdmin;

impl std::fmt::Display for DnsNeedsAdmin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("restoring DNS requires admin privileges")
    }
}

impl std::error::Error for DnsNeedsAdmin {}

pub(crate) fn needs_admin(error: &anyhow::Error) -> bool {
    error
        .chain()
        .any(|cause| cause.downcast_ref::<DnsNeedsAdmin>().is_some())
}

fn dns_state_dir() -> anyhow::Result<PathBuf> {
    // The DNS scripts persist their backups relative to their working directory.
    let dir = crate::utils::dirs::app_home_dir()?;
    std::fs::create_dir_all(&dir).with_context(|| format!("failed to create DNS state directory {}", dir.display()))?;
    Ok(dir)
}

fn restore_dns_state_dir(resource_dir: &Path, state_dir: PathBuf) -> PathBuf {
    if resource_dir.join(DNS_STATE_FILE).exists() || resource_dir.join(DNS_BACKUP_DIR).exists() {
        resource_dir.to_path_buf()
    } else {
        state_dir
    }
}

// Without the placeholder, a LAN resolver is reached outside TUN and fake-ip is bypassed.
fn needs_public_dns(config: &Mapping) -> bool {
    let section = |name: &str| config.get(name).and_then(Value::as_mapping);
    let enabled = |name: &str| {
        section(name)
            .and_then(|map| map.get("enable"))
            .and_then(Value::as_bool)
            .unwrap_or(false)
    };
    enabled("tun")
        && enabled("dns")
        && section("dns")
            .and_then(|dns| dns.get("enhanced-mode"))
            .and_then(Value::as_str)
            == Some("fake-ip")
}

/// Sets the placeholder DNS while the running config needs it, and restores the system DNS otherwise.
pub async fn sync_public_dns() {
    use crate::{
        config::Config,
        core::{CoreManager, handle::Handle, manager::RunningMode},
    };

    let _guard = DNS_LOCK.lock().await;
    // Exit cleanup restores DNS on its own budget; a sync queued behind it must not undo that.
    if Handle::global().is_exiting() {
        return;
    }
    let core_running = !matches!(*CoreManager::global().get_running_mode(), RunningMode::NotRunning);
    let runtime = Config::runtime().await.latest_arc();
    if core_running && runtime.config.as_ref().is_some_and(needs_public_dns) {
        set_public_dns().await;
    } else {
        let _ = unset_public_dns().await;
    }
}

pub async fn restore_public_dns() -> anyhow::Result<()> {
    let _guard = DNS_LOCK.lock().await;
    unset_public_dns().await
}

/// MoonSage（Z8j）：等 DNS 锁，最多 wait（复审低 7：外层只限拿锁这段，脚本自己有 DNS_SCRIPT_TIMEOUT）。
async fn dns_lock_within(wait: Duration) -> anyhow::Result<tokio::sync::MutexGuard<'static, ()>> {
    tokio::time::timeout(wait, DNS_LOCK.lock())
        .await
        .map_err(|_| anyhow::anyhow!("timed out after {} ms waiting for another DNS change", wait.as_millis()))
}

/// MoonSage（Z8j）：改回 DNS，等锁最多 lock_wait（退出时、启动收尾用）。
pub(crate) async fn restore_public_dns_within(lock_wait: Duration) -> anyhow::Result<()> {
    let _guard = dns_lock_within(lock_wait).await?;
    unset_public_dns().await
}

/// MoonSage（Z8j）：内核没在跑才改回 DNS（启动收尾、「修复」以后用）。在 DNS 锁里核，和 sync_public_dns 设占位值排开：
/// 核完到改回之间内核起来了，它设占位值要等这把锁。核到内核在跑回 Ok(false)，什么都不改。等锁最多 lock_wait。
pub(crate) async fn restore_public_dns_unless_core_running(lock_wait: Duration) -> anyhow::Result<bool> {
    use crate::core::{CoreManager, manager::RunningMode};
    let _guard = dns_lock_within(lock_wait).await?;
    if !matches!(*CoreManager::global().get_running_mode(), RunningMode::NotRunning) {
        return Ok(false);
    }
    unset_public_dns().await.map(|()| true)
}

async fn set_public_dns() {
    logging!(debug, Type::Config, "try to set system dns");
    let result = async {
        let script = crate::utils::dirs::app_resources_dir()?.join("set_dns.sh");
        run_dns_script(&script, dns_state_dir()?).await
    }
    .await;
    match result {
        Ok(()) => logging!(info, Type::Config, "set system dns successfully"),
        Err(err) => logging!(error, Type::Config, "set system dns failed: {err:#}"),
    }
}

/// MoonSage（Z8i）：改回 DNS 的脚本和它的工作目录，给退出时的管理员兜底（moonsage::exit_fallback）用。
pub(crate) fn restore_paths() -> anyhow::Result<(PathBuf, PathBuf)> {
    let resource_dir = crate::utils::dirs::app_resources_dir()?;
    let state_dir = restore_dns_state_dir(&resource_dir, dns_state_dir()?);
    Ok((resource_dir.join("unset_dns.sh"), state_dir))
}

async fn unset_public_dns() -> anyhow::Result<()> {
    logging!(debug, Type::Config, "try to unset system dns");
    let result = async {
        let resource_dir = crate::utils::dirs::app_resources_dir()?;
        let state_dir = restore_dns_state_dir(&resource_dir, dns_state_dir()?);
        run_dns_script(&resource_dir.join("unset_dns.sh"), state_dir).await
    }
    .await;
    match &result {
        Ok(()) => logging!(info, Type::Config, "unset system dns successfully"),
        Err(err) => logging!(error, Type::Config, "unset system dns failed: {err:#}"),
    }
    result
}

/// On timeout the script's whole process group is killed, so no networksetup it started writes late.
async fn run_dns_script(script: &Path, dir: PathBuf) -> anyhow::Result<()> {
    ensure!(script.exists(), "DNS script not found: {}", script.display());
    let mut child = Command::new("bash")
        .arg(script)
        .arg(PLACEHOLDER_DNS)
        .current_dir(dir)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .with_context(|| format!("failed to run {}", script.display()))?;
    crate::process::AsyncHandler::spawn_blocking(move || {
        let deadline = Instant::now() + DNS_SCRIPT_TIMEOUT;
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if Instant::now() >= deadline {
                unsafe { libc::killpg(libc::pid_t::try_from(child.id())?, libc::SIGKILL) };
                child.wait()?;
                bail!("timed out after {} s", DNS_SCRIPT_TIMEOUT.as_secs());
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let mut stderr = String::new();
        if let Some(mut pipe) = child.stderr.take() {
            pipe.read_to_string(&mut stderr)?;
        }
        // MoonSage（Z8i）：unset_dns.sh 没有管理员权限写不了时退 14
        if status.code() == Some(DNS_NEEDS_ADMIN_EXIT) {
            return Err(anyhow::Error::new(DnsNeedsAdmin).context(format!("exit code 14: {}", stderr.trim())));
        }
        ensure!(
            status.success(),
            "exit code {}: {}",
            status.code().unwrap_or(-1),
            stderr.trim()
        );
        Ok(())
    })
    .await
    .context("DNS script task failed")?
}

#[cfg(test)]
mod tests {

    #[test]
    #[allow(clippy::expect_used)]
    fn restore_dns_state_dir_defaults_to_app_data_but_honors_legacy_file() {
        use super::restore_dns_state_dir;

        let root = std::env::temp_dir().join(format!("clash-verge-dns-{}", nanoid::nanoid!()));
        let resource_dir = root.join("resources");
        let state_dir = root.join("app-data");
        std::fs::create_dir_all(&resource_dir).expect("create test resource directory");

        assert_eq!(restore_dns_state_dir(&resource_dir, state_dir.clone()), state_dir);

        std::fs::write(resource_dir.join(".original_dns.txt"), "empty").expect("create legacy DNS state");
        assert_eq!(restore_dns_state_dir(&resource_dir, state_dir.clone()), resource_dir);

        // A migrated legacy backup whose restore failed must still be retried there.
        std::fs::remove_file(resource_dir.join(".original_dns.txt")).expect("remove legacy DNS state");
        std::fs::create_dir(resource_dir.join(".original_dns")).expect("create migrated DNS state");
        assert_eq!(restore_dns_state_dir(&resource_dir, state_dir), resource_dir);

        std::fs::remove_dir_all(root).expect("remove test directory");
    }
}
