// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加
use super::CoreInstallRequest;
use anyhow::{Context as _, Result, bail, ensure};
use clash_verge_service_ipc::{self as ipc, CoreRequirement, InstallationStatus};
#[cfg(any(unix, test))]
use std::path::Path;
use std::time::{Duration, Instant};

pub(super) fn requirements(cores: &[CoreInstallRequest]) -> Result<Vec<CoreRequirement>> {
    cores
        .iter()
        .map(|core| {
            Ok(CoreRequirement {
                name: core.name.to_str().context("invalid core name")?.to_owned(),
                sha256: Some(
                    core.sha256
                        .context("missing core digest")?
                        .iter()
                        .map(|b| format!("{b:02x}"))
                        .collect(),
                ),
            })
        })
        .collect()
}

pub(super) fn inspect(required: &[CoreRequirement]) -> Result<InstallationStatus> {
    inspect_for(required, Duration::from_secs(3))
}

pub(super) fn inspect_for(required: &[CoreRequirement], timeout: Duration) -> Result<InstallationStatus> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            tokio::time::timeout(timeout, ipc::inspect_installation_with_service_digest(required)).await?
        })
}

#[derive(Debug, Eq, PartialEq)]
pub(super) enum Update {
    Service,
    Core,
    Skip,
}

pub(super) fn choose(status: &InstallationStatus, required: &[CoreRequirement], service: &str) -> Update {
    if !status.running_service_matches {
        return Update::Service;
    }
    choose_payload(status, required, service)
}

fn choose_payload(status: &InstallationStatus, required: &[CoreRequirement], service: &str) -> Update {
    if status.service_sha256 != service
        || !status
            .protocol
            .supports_client(ipc::ProtocolVersion::current(), ipc::MIN_REQUIRED_SERVICE_REVISION)
    {
        Update::Service
    } else if !status.satisfies(required) || !status.running_core_matches {
        Update::Core
    } else {
        Update::Skip
    }
}

// Only the privileged installer can publish to the private service directory.
// The watchdog acts on its own child handle, never on a PID supplied by a caller.
pub(super) fn refresh_core(required: &[CoreRequirement], service: &str, deadline: Instant) -> Result<()> {
    let paths = ipc::service_paths()?;
    let marker = ipc::prepare_service_install_directory()?.join("refresh-core");
    let mut requested = false;
    let result = (|| {
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let status = match inspect_for(required, remaining) {
                Ok(status) => status,
                Err(_) if cfg!(windows) && Instant::now() < deadline => {
                    // At boot the recovery job can start before the service IPC.
                    std::thread::sleep(Duration::from_millis(200));
                    continue;
                }
                Err(err) => return Err(err),
            };
            // A pre-transaction macOS service reads only the permanent plist.
            // Check its launch settings again as soon as that file is back.
            #[cfg(target_os = "macos")]
            let update = choose_payload(&status, required, service);
            #[cfg(not(target_os = "macos"))]
            let update = choose(&status, required, service);
            match update {
                Update::Skip => return Ok(()),
                Update::Service => bail!("service changed while updating the core"),
                Update::Core => {}
            }
            ensure!(
                status.satisfies(required),
                "published core did not match the requested digest"
            );
            if !requested && let Some(pid) = refresh_pid(paths.core_runtime_path())? {
                let tmp = marker.with_extension("next");
                std::fs::write(&tmp, pid.to_string())?;
                std::fs::rename(tmp, &marker)?;
                requested = true;
            }
            ensure!(Instant::now() < deadline, "core did not load the new image");
            std::thread::sleep(Duration::from_millis(200));
        }
    })();
    if requested {
        let _ = std::fs::remove_file(marker);
    }
    result
}

// The watchdog removes the record while backing off after a failed launch.
// Keep polling until the replacement starts or the rollout deadline expires.
fn refresh_pid(path: &std::path::Path) -> Result<Option<u64>> {
    let bytes = match std::fs::read(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        other => other?,
    };
    let record: serde_json::Value = serde_json::from_slice(&bytes)?;
    Ok(Some(record["pid"].as_u64().context("missing core PID")?))
}

#[test]
fn watchdog_backoff_has_no_process_to_refresh() -> Result<()> {
    let dir = super::install_core_tests::scratch("watchdog")?;
    let path = dir.join("runtime.json");
    assert_eq!(refresh_pid(&path)?, None);
    std::fs::write(&path, b"{}")?;
    assert!(refresh_pid(&path).is_err());
    std::fs::write(&path, br#"{"pid":42}"#)?;
    assert_eq!(refresh_pid(&path)?, Some(42));
    std::fs::remove_dir_all(dir)?;
    Ok(())
}

#[cfg(any(target_os = "macos", test))]
pub(super) fn launchd_matches(job: &str, plist: &Path, target: &Path, group: &str) -> bool {
    // A respawn after replacement can still inherit launchd's cached job.
    let field = |name: &str| {
        job.lines()
            .filter_map(|line| line.trim().split_once(" = "))
            .find_map(|(k, v)| (k == name).then_some(v))
            .unwrap_or_default()
    };
    let property = |name: &str| field("properties").split(" | ").any(|value| value == name);
    field("state") == "running"
        && Path::new(field("path")) == plist
        && Path::new(field("program")) == target
        && field("group") == group
        && field("minimum runtime") == "10"
        && field("exit timeout") == "5"
        && field("spawn type").starts_with("daemon (")
        && property("keepalive")
        && property("runatload")
}

#[cfg(target_os = "linux")]
pub(super) fn unit(target: &Path, group: &str) -> String {
    format!(
        include_str!("../../../resources/systemd_service_unit.tmpl"),
        exec_start = target.to_string_lossy(),
        group = group,
        runtime_directory = ipc::SERVICE_SLUG
    )
}

#[cfg(target_os = "linux")]
pub(super) fn check_linux() -> Result<bool> {
    let mut args = std::env::args_os().skip(1);
    let Some(mode) = args.next() else { return Ok(false) };
    if mode != "--check-service" && mode != "--check-unit" {
        return Ok(false);
    }
    let gid = args.next().context("missing group")?.to_string_lossy().parse()?;
    ensure!(args.next().is_none());
    let group = super::lookup_group_name(gid, 4096)?.context("unknown group")?;
    let target = ipc::service_paths()?.install_dir().join(ipc::SERVICE_BINARY);
    let file = Path::new("/etc/systemd/system").join(format!("{}.service", ipc::SERVICE_SLUG));
    ensure!(super::ordinary_content_matches(&file, &unit(&target, &group)));
    if mode == "--check-service" {
        let service = super::bundled_service_binary()?;
        let core = ipc::CORE_STEMS[0];
        let required = [CoreRequirement {
            name: core.into(),
            sha256: Some(ipc::management::sha256_file(&service.with_file_name(core))?),
        }];
        ensure!(
            choose(
                &inspect(&required)?,
                &required,
                &ipc::management::sha256_file(&service)?
            ) == Update::Skip
        );
    }
    println!("current");
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cached_job_must_match_the_requested_group() {
        let job = "state = running\npath = /plist\nprogram = /service\ngroup = staff\nminimum runtime = 10\nexit timeout = 5\nspawn type = daemon (3)\nproperties = keepalive | runatload | inferred program";
        let matches = |g| launchd_matches(job, Path::new("/plist"), Path::new("/service"), g);
        assert!(matches("staff"));
        assert!(!matches("other"));
        assert!(!launchd_matches(
            &job.replace("exit timeout = 5", "exit timeout = 60"),
            Path::new("/plist"),
            Path::new("/service"),
            "staff",
        ));
    }

    #[test]
    fn matching_files_cannot_mask_an_old_process() {
        let required = [CoreRequirement {
            name: "core".into(),
            sha256: Some("new".into()),
        }];
        let mut status = InstallationStatus {
            service_sha256: "new".into(),
            running_service_matches: true,
            running_core_matches: true,
            protocol: ipc::ProtocolInfo::current(),
            cores: vec![ipc::CoreInspection {
                name: "core".into(),
                availability: ipc::CoreAvailability::Ready,
            }],
            core_busy: true,
        };
        assert_eq!(choose(&status, &required, "new"), Update::Skip);
        assert_eq!(choose(&status, &required, "other"), Update::Service);
        status.running_core_matches = false;
        assert_eq!(choose(&status, &required, "new"), Update::Core);
        status.running_service_matches = false;
        assert_eq!(choose(&status, &required, "new"), Update::Service);
    }
}
