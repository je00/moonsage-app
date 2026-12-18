// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-12。启动后的更新提示和 Linux「完成设置」共用服务、内核摘要检查。
use super::tray_text::Text;
use crate::core::{CoreManager, manager::RunningMode, runstate::RUN_STATE};
use crate::process::AsyncHandler;
use clash_verge_logging::{Type, logging};
use clash_verge_service_ipc::{self as ipc, CoreAvailability, CoreRequirement, InstallationStatus};
use std::sync::{
    Arc, LazyLock,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

/// 比较特权服务与安装包，兼容的旧构建也可以有更新。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServiceFresh {
    /// 特权服务回了话，服务程序、内核、协议版本都和包里的一样
    Same,
    /// 不一样：给人看的那句，要「完成设置」
    Stale(Text),
    /// 没问（--check 还差别的）或问不到（服务没起、连不上、超时）：说不准
    Unknown,
}

pub fn service_fresh(status: &InstallationStatus, want_service: &str, cores: &[CoreRequirement]) -> ServiceFresh {
    if !status.service_sha256.eq_ignore_ascii_case(want_service) {
        return ServiceFresh::Stale(Text::plain("moonsage.linuxDesktop.stale.service"));
    }
    for want in cores {
        let ready = status
            .cores
            .iter()
            .any(|c| c.name == want.name && c.availability == CoreAvailability::Ready);
        if !ready {
            return ServiceFresh::Stale(Text::with(
                "moonsage.linuxDesktop.stale.core",
                "core",
                want.name.clone(),
            ));
        }
    }
    if status.protocol.build_version != ipc::VERSION || !status.satisfies(cores) {
        return ServiceFresh::Stale(Text::plain("moonsage.linuxDesktop.stale.version"));
    }
    ServiceFresh::Same
}

fn bundled_digests() -> anyhow::Result<(String, CoreRequirement)> {
    #[cfg(target_os = "linux")]
    let (service, core) = {
        use super::linux_privileged_args::{DEB_CORE, DEB_SERVICE};
        (
            std::path::PathBuf::from(DEB_SERVICE),
            std::path::PathBuf::from(DEB_CORE),
        )
    };
    let name = format!("{}{}", ipc::CORE_STEMS[0], std::env::consts::EXE_SUFFIX);
    #[cfg(not(target_os = "linux"))]
    let (service, core) = (
        crate::utils::dirs::service_path()?,
        std::env::current_exe()?.with_file_name(&name),
    );
    #[cfg(unix)]
    use super::file_digest::sha256;
    #[cfg(windows)]
    use ipc::management::sha256_file as sha256;
    Ok((
        sha256(&service)?,
        CoreRequirement {
            name,
            sha256: Some(sha256(&core)?),
        },
    ))
}

pub async fn inspect() -> ServiceFresh {
    let Ok(Ok((want, core))) = AsyncHandler::spawn_blocking(bundled_digests).await else {
        return ServiceFresh::Unknown;
    };
    let cores = [core];
    match tokio::time::timeout(
        Duration::from_secs(3),
        ipc::inspect_installation_with_service_digest(&cores),
    )
    .await
    {
        Ok(Ok(status)) => service_fresh(&status, &want, &cores),
        _ => ServiceFresh::Unknown,
    }
}

async fn update_available() -> bool {
    match inspect().await {
        ServiceFresh::Same => false,
        ServiceFresh::Stale(_) => true,
        // 摘要读不到时，只有服务明确报告了另一个兼容构建才提示。
        ServiceFresh::Unknown => matches!(
            tokio::time::timeout(Duration::from_secs(3), ipc::get_version()).await,
            Ok(Ok(reply)) if reply.code == 0 && reply.data.as_ref().is_some_and(|info|
                info.build_version != ipc::VERSION &&
                info.supports_client(ipc::ProtocolVersion::current(), ipc::MIN_REQUIRED_SERVICE_REVISION))
        ),
    }
}

// 每次内核启动只查一次。切换期间旧任务即使晚到，也只能写原来那一轮的结果。
#[derive(Default)]
struct Probe {
    generation: u64,
    available: Arc<AtomicBool>,
}

impl Probe {
    fn for_core(&mut self, generation: u64, start: impl FnOnce(Arc<AtomicBool>)) -> Option<String> {
        if self.generation != generation {
            self.generation = generation;
            self.available = Arc::default();
            start(Arc::clone(&self.available));
        }
        self.available.load(Ordering::Acquire).then(|| generation.to_string())
    }
}

// 窗口可能在两次轮询之间重建。读快照时对照正在运行的内核，不返回安装前的提示。
pub(super) fn current() -> Option<String> {
    static PROBE: LazyLock<parking_lot::Mutex<Probe>> = LazyLock::new(Default::default);
    let state = RUN_STATE.state();
    if !state.service_usable() || !matches!(state.mode, RunningMode::Service) {
        return None;
    }
    let mut probe = PROBE.lock();
    let generation = CoreManager::global().current_core_readiness_generation()?;
    probe.for_core(generation, |available| {
        AsyncHandler::spawn(move || async move {
            if update_available().await {
                available.store(true, Ordering::Release);
                logging!(
                    info,
                    Type::Service,
                    "{}",
                    Text::plain("moonsage.serviceUpdate.available").render()
                );
            }
        });
    })
}

#[cfg(test)]
mod tests {
    use super::{Arc, AtomicBool, Ordering, Probe};

    #[test]
    fn reopening_the_window_after_restart_cannot_reuse_an_old_update() {
        let mut probe = Probe::default();
        let found = |result: Arc<AtomicBool>| result.store(true, Ordering::Release);
        assert_eq!(probe.for_core(3, found).as_deref(), Some("3"));
        assert_eq!(probe.for_core(3, |_| unreachable!()).as_deref(), Some("3"));
        assert_eq!(probe.for_core(7, |_| {}), None);
        let pending = Arc::clone(&probe.available);
        assert_eq!(probe.for_core(11, |_| {}), None);
        found(pending);
        assert_eq!(probe.for_core(11, |_| unreachable!()), None);
        assert_eq!(probe.for_core(15, found).as_deref(), Some("15"));
    }
}
