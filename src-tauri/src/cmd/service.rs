use super::{CmdResult, proxy_aware_coded_error};
use crate::{
    constants::timing,
    core::{
        CoreManager,
        manager::RunningMode,
        runstate::{RUN_STATE, RunStateEnv, RunStateStore},
        service::{SERVICE_MANAGER, ServiceStatus, request_runtime_provider_sync},
    },
};

#[derive(Debug, PartialEq, Eq, serde::Serialize, specta::Type)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum ServiceInstallOutcome {
    Installed,
    #[cfg_attr(not(any(windows, test)), allow(dead_code))]
    Sidecar {
        reason: String,
    },
}

async fn execute_service_operation_sync(status: ServiceStatus, error_code: &str) -> CmdResult<ServiceInstallOutcome> {
    let manager = CoreManager::global();
    let result = {
        let _lifecycle = manager.lifecycle_lock.lock().await;
        let stops_core = matches!(
            &status,
            ServiceStatus::ReinstallRequired | ServiceStatus::ForceReinstallRequired
        );
        run_service_operation(
            &RUN_STATE,
            async {
                if stops_core {
                    manager.controlled_stop_core_inner().await?;
                }
                Ok(())
            },
            SERVICE_MANAGER.handle_service_status(status),
            crate::moonsage::core_heal::stopped,
        )
        .await
    };
    #[cfg(windows)]
    return finish_service_installation(result, error_code, |reason| async move {
        manager.continue_with_sidecar(Some(&reason)).await
    })
    .await;

    #[cfg(not(windows))]
    result
        .map(|()| ServiceInstallOutcome::Installed)
        .map_err(|error| proxy_aware_coded_error(&error, error_code))
}

/// Must run under the lifecycle lock, so that a later user stop cancels the recovery it schedules.
async fn run_service_operation<E: RunStateEnv>(
    store: &RunStateStore<E>,
    stop_core: impl Future<Output = anyhow::Result<()>>,
    operation: impl Future<Output = anyhow::Result<()>>,
    heal: impl FnOnce(),
) -> anyhow::Result<()> {
    let previous = *store.mode_arc();
    let stopped = stop_core.await;
    let may_heal = match previous {
        RunningMode::NotRunning => false,
        // Owner-loss recovery has already decided whether to restart after a failed Service stop.
        RunningMode::Service => stopped.is_ok(),
        RunningMode::Sidecar => true,
    };
    let result = match stopped {
        Ok(()) => operation.await,
        Err(error) => Err(error),
    };
    let state = store.state();
    // Not `service_usable`: another operation in flight only delays the recovery.
    if result.is_err() && may_heal && state.mode == RunningMode::NotRunning && state.service_ready() {
        heal();
    }
    result
}

#[cfg(any(windows, test))]
async fn finish_service_installation<Fallback, FallbackFuture>(
    installation: anyhow::Result<()>,
    error_code: &str,
    fallback: Fallback,
) -> CmdResult<ServiceInstallOutcome>
where
    Fallback: FnOnce(String) -> FallbackFuture,
    FallbackFuture: std::future::Future<Output = anyhow::Result<()>>,
{
    let Err(error) = installation else {
        return Ok(ServiceInstallOutcome::Installed);
    };
    let Some(failure) = error.downcast_ref::<clash_verge_service_ipc::management::InstallationVerificationError>()
    else {
        return Err(proxy_aware_coded_error(&error, error_code));
    };
    let reasons = failure
        .status
        .cores
        .iter()
        .filter_map(|core| match &core.availability {
            clash_verge_service_ipc::CoreAvailability::Rejected { reason } => Some(format!("{}: {reason}", core.name)),
            _ => None,
        })
        .collect::<Vec<_>>();
    if reasons.is_empty() {
        return Err(proxy_aware_coded_error(&error, error_code));
    }
    let reason = reasons.join("\n");
    fallback(reason.clone())
        .await
        .map_err(|error| proxy_aware_coded_error(&error, "SERVICE_SIDECAR_FAILED"))?;
    Ok(ServiceInstallOutcome::Sidecar { reason })
}

#[tauri::command]
#[specta::specta]
pub async fn install_service() -> CmdResult<ServiceInstallOutcome> {
    execute_service_operation_sync(ServiceStatus::InstallRequired, "SERVICE_INSTALL_FAILED").await
}

#[tauri::command]
#[specta::specta]
pub async fn uninstall_service() -> CmdResult {
    CoreManager::global()
        .uninstall_service_and_start_sidecar()
        .await
        .map_err(|error| proxy_aware_coded_error(&error, "SERVICE_UNINSTALL_FAILED"))
}

#[tauri::command]
#[specta::specta]
pub async fn reinstall_service() -> CmdResult<ServiceInstallOutcome> {
    execute_service_operation_sync(ServiceStatus::ReinstallRequired, "SERVICE_REINSTALL_FAILED").await
}

#[tauri::command]
#[specta::specta]
pub async fn repair_service() -> CmdResult<ServiceInstallOutcome> {
    execute_service_operation_sync(ServiceStatus::ForceReinstallRequired, "SERVICE_REPAIR_FAILED").await
}

#[tauri::command]
#[specta::specta]
pub async fn continue_with_sidecar() -> CmdResult {
    crate::core::CoreManager::global()
        .continue_with_sidecar(None)
        .await
        .map_err(|error| proxy_aware_coded_error(&error, "SERVICE_SIDECAR_FAILED"))
}

#[tauri::command]
#[specta::specta]
pub fn get_sidecar_failure() -> crate::core::notification::SidecarFailureSnapshot {
    crate::core::notification::sidecar_failure_snapshot()
}

#[tauri::command]
#[specta::specta]
pub fn take_service_fallback_notice() -> Option<crate::core::service::ServiceFallbackNotice> {
    crate::core::service::take_service_fallback_notice()
}

#[tauri::command]
#[specta::specta]
pub fn get_core_startup_error() -> Option<crate::core::manager::CoreFailure> {
    crate::core::CoreManager::global().get_startup_error()
}

#[tauri::command]
#[specta::specta]
pub fn take_service_repair_notice() -> bool {
    crate::core::service::take_service_repair_notice()
}

#[tauri::command]
#[specta::specta]
pub fn take_service_owner_notice() -> Option<String> {
    crate::core::service::take_service_owner_notice()
}

#[tauri::command]
#[specta::specta]
pub fn sync_runtime_providers() {
    if matches!(*CoreManager::global().get_running_mode(), RunningMode::Service) {
        request_runtime_provider_sync(timing::RUNTIME_PROVIDER_SETTLE);
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, reason = "tests assert by panicking")]
mod tests {
    use super::{ServiceInstallOutcome, finish_service_installation, run_service_operation};
    use crate::core::{
        manager::RunningMode,
        runstate::{FakeEnv, PendingAction, RunStateStore},
    };
    use clash_verge_service_ipc::{
        CoreAvailability, CoreInspection, InstallationStatus, ProtocolInfo, management::InstallationVerificationError,
    };
    use std::cell::Cell;

    #[tokio::test]
    async fn failed_operation_heals_only_the_core_it_stopped() {
        use RunningMode::{NotRunning, Service, Sidecar};
        let ready = || FakeEnv::new().service_ready();
        // (machine, mode before, stop succeeds, core is down after the stop, operation succeeds, heals)
        for (name, env, before, stop_ok, down, operation_ok, heals) in [
            ("cancelled", ready(), Service, true, true, false, true),
            ("cancelled from sidecar", ready(), Sidecar, true, true, false, true),
            ("succeeded", ready(), Service, true, true, true, false),
            ("already stopped", ready(), NotRunning, true, true, false, false),
            ("core kept running", ready(), Service, true, false, false, false),
            (
                "unreachable",
                FakeEnv::new().service_unreachable(),
                Service,
                true,
                true,
                false,
                false,
            ),
            (
                "mismatch",
                FakeEnv::new().service_version_mismatch(),
                Service,
                true,
                true,
                false,
                false,
            ),
            ("not installed", FakeEnv::new(), Service, true, true, false, false),
            ("sidecar exit unconfirmed", ready(), Sidecar, false, true, true, true),
            ("stop refused", ready(), Service, false, false, true, false),
            // Owner-loss recovery decides here: a displaced core belongs to someone else.
            ("displaced", ready(), Service, false, true, true, false),
        ] {
            let store = RunStateStore::new(if operation_ok {
                env
            } else {
                env.privileged_operations_fail("cancelled")
            });
            store.observe_current_health().await;
            if before != NotRunning {
                store.core_started(before);
            }
            let healed = Cell::new(false);
            let result = run_service_operation(
                &store,
                async {
                    if down {
                        store.core_stopped();
                    }
                    anyhow::ensure!(stop_ok, "stop failed");
                    Ok(())
                },
                async {
                    store.request_action(PendingAction::ForceReinstall);
                    store.perform(PendingAction::ForceReinstall).await
                },
                || healed.set(true),
            )
            .await;

            assert_eq!(result.is_ok(), stop_ok && operation_ok, "{name}");
            assert_eq!(healed.get(), heals, "{name}");
            assert_eq!(store.env().privileged_actions().is_empty(), !stop_ok, "{name}");
        }
    }

    #[tokio::test]
    async fn rejected_installation_reports_sidecar_only_after_successful_continuation() {
        let reason = "core path C:\\ is writable by Everyone";
        for (availability, fallback_ready) in [
            (None, false),
            (Some(CoreAvailability::Missing), false),
            (Some(CoreAvailability::DigestMismatch), false),
            (Some(CoreAvailability::Rejected { reason: reason.into() }), false),
            (Some(CoreAvailability::Rejected { reason: reason.into() }), true),
        ] {
            let fallback_called = Cell::new(false);
            let rejected = matches!(&availability, Some(CoreAvailability::Rejected { .. }));
            let error = match availability {
                Some(availability) => anyhow::Error::new(InstallationVerificationError {
                    status: InstallationStatus {
                        running_service_matches: true,
                        running_core_matches: true,
                        service_sha256: String::new(),
                        protocol: ProtocolInfo::current(),
                        cores: vec![CoreInspection {
                            name: "verge-mihomo.exe".into(),
                            availability,
                        }],
                        core_busy: false,
                    },
                }),
                None => anyhow::anyhow!("{reason}"),
            }
            .context("install service failed");
            let result = finish_service_installation(Err(error), "SERVICE_INSTALL_FAILED", |_| async {
                fallback_called.set(true);
                anyhow::ensure!(fallback_ready, "another core is running");
                Ok(())
            })
            .await;

            assert_eq!(fallback_called.get(), rejected);
            if rejected && fallback_ready {
                assert_eq!(
                    result,
                    Ok(ServiceInstallOutcome::Sidecar {
                        reason: format!("verge-mihomo.exe: {reason}")
                    })
                );
            } else {
                let error = result.expect_err("an unavailable fallback must remain an error");
                assert_eq!(
                    error.code.as_deref(),
                    Some(if rejected {
                        "SERVICE_SIDECAR_FAILED"
                    } else {
                        "SERVICE_INSTALL_FAILED"
                    })
                );
                if rejected {
                    assert!(error.detail.contains("another core is running"));
                }
            }
        }
    }
}
