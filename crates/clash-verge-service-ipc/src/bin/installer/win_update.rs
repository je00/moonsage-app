// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加
use super::rollout::{LIMIT, reachable, rollout};
use super::*;
use anyhow::{Result, ensure};
use clash_verge_service_ipc::{self as ipc, CoreRequirement};
use platform_lib::{
    Error as ServiceError,
    service::{ServiceAccess, ServiceState},
    service_manager::{ServiceManager, ServiceManagerAccess},
};
use serde::{Deserialize, Serialize};
use std::{ffi::OsStr, fs, io::Write, thread};

#[path = "health.rs"]
mod health;
#[path = "win_job.rs"]
mod job;
pub(super) use job::worker;

pub(super) struct Layout {
    dir: PathBuf,
    pub(super) target: PathBuf,
    pub(super) cores: PathBuf,
}

impl Layout {
    pub(super) fn new() -> Result<Self> {
        let dir = ipc::prepare_service_install_directory()?;
        Ok(Self {
            target: dir.join(format!("{}.exe", ipc::SERVICE_BINARY)),
            dir,
            cores: ipc::prepare_core_install_directory()?,
        })
    }
    fn marker(&self) -> PathBuf {
        self.dir.join("switching.json")
    }
    fn request(&self) -> PathBuf {
        self.dir.join("upgrade.json")
    }
    pub(super) fn idle(&self) -> Result<()> {
        ensure!(
            !self.marker().try_exists()? && !self.request().try_exists()?,
            "another update is pending"
        );
        Ok(())
    }
    fn candidate(&self, name: &Path) -> PathBuf {
        self.cores.join(name).with_added_extension(ipc::CORE_STAGING_EXTENSION)
    }
    fn previous(&self, path: &Path) -> PathBuf {
        self.dir
            .join(format!(".old-{}", path.file_name().unwrap().to_string_lossy()))
    }
}

#[derive(Serialize, Deserialize)]
struct Plan {
    restart_service: bool,
    service: String,
    old_service: String,
    cores: Vec<CoreRequirement>,
    old_cores: Vec<CoreRequirement>,
    before: health::Baseline,
    submitter: u32,
}

fn valid_core(name: &str) -> bool {
    ipc::CORE_STEMS.iter().any(|stem| core_file_name(stem) == name)
}

pub(super) fn submit(
    layout: &Layout,
    options: InstallOptions,
    gate: ipc::ServiceRepairGate,
    configured: bool,
) -> Result<()> {
    let source = if options.install_service {
        bundled_service_binary()?
    } else {
        layout.target.clone()
    };
    let old_service = ipc::management::sha256_file(&layout.target)?;
    let service = ipc::management::sha256_file(&source)?;
    let cores = current::requirements(&options.cores)?;
    let mut names = std::collections::HashSet::new();
    for c in &cores {
        ensure!(
            valid_core(&c.name) && names.insert(&c.name),
            "unsupported or duplicate core"
        )
    }
    let status = current::inspect(&cores).ok();
    let update = status.as_ref().map(|s| current::choose(s, &cores, &service));
    let restart_service =
        !configured || old_service != service || matches!(update, None | Some(current::Update::Service));
    ensure!(
        !restart_service || options.install_service,
        "cannot change only the core without a compatible running service"
    );
    if !restart_service
        && (cores.is_empty()
            || matches!(update, Some(current::Update::Skip))
                && installed_payload_matches(&source, &layout.target, &options.cores, &layout.cores)?)
    {
        println!("Running service and cores are current");
        return Ok(());
    }
    if old_service != service {
        let staged = stage_binary(&source, &layout.target)?;
        ensure!(ipc::management::sha256_file(&staged)? == service);
        health::probe(&staged, &["-version"], Instant::now() + LIMIT)?;
    }
    let mut old_cores = Vec::new();
    for core in &options.cores {
        let live = layout.cores.join(&core.name);
        let staged = stage_binary(&core.source, &live)?;
        ensure!(
            Some(sha256(&staged)?) == core.sha256,
            "core digest changed after validation"
        );
        propagate_source_modified_time(&staged, &core.source.metadata()?)?;
        if live.try_exists()? {
            old_cores.push(CoreRequirement {
                name: core.name.to_str().context("invalid core")?.into(),
                sha256: Some(ipc::management::sha256_file(&live)?),
            });
        }
    }
    let before = health::preflight(layout, &cores, status.as_ref())?;
    let plan = Plan {
        restart_service,
        old_service,
        service,
        cores,
        old_cores,
        before,
        submitter: std::process::id(),
    };
    job::submit(layout, &plan, gate)
}

fn daemon_ready(manager: &ServiceManager) -> Result<()> {
    match manager.open_service("MoonSage", ServiceAccess::QUERY_STATUS) {
        Ok(daemon) => ensure!(
            daemon.query_status()?.current_state == ServiceState::Running,
            "moonsaged is down"
        ),
        Err(ServiceError::Winapi(err)) if err.raw_os_error() == Some(1060) => (),
        Err(err) => return Err(err.into()),
    }
    Ok(())
}

fn stop(manager: &ServiceManager, mut deadline: Instant) -> Result<()> {
    let service = manager.open_service(
        ipc::WINDOWS_SERVICE_NAME,
        ServiceAccess::QUERY_STATUS | ServiceAccess::STOP,
    )?;
    // SCM can still report Running after it has accepted STOP. Sending a
    // second STOP while the IPC supervisor drains can fail with 1061.
    let mut requested = false;
    loop {
        match service.query_status()?.current_state {
            ServiceState::Stopped => return Ok(()),
            // The boot recovery task can run before the daemon is ready.
            ServiceState::Running if !requested && daemon_ready(manager).is_ok() => {
                ensure!(Instant::now() < deadline, "timed out waiting for daemon readiness");
                match service.stop() {
                    Ok(_) => {
                        requested = true;
                        // An accepted STOP cannot be cancelled at the readiness deadline.
                        deadline = Instant::now() + Duration::from_secs(20);
                    }
                    Err(ServiceError::Winapi(e)) if matches!(e.raw_os_error(), Some(1061 | 1062)) => (),
                    Err(err) => return Err(err.into()),
                }
            }
            _ => (),
        }
        ensure!(Instant::now() < deadline, "timed out waiting for service stop");
        thread::sleep(Duration::from_millis(60));
    }
}

pub(super) fn start(manager: &ServiceManager, target: &Path) -> Result<()> {
    let service = manager.open_service(
        ipc::WINDOWS_SERVICE_NAME,
        ServiceAccess::QUERY_CONFIG | ServiceAccess::CHANGE_CONFIG | ServiceAccess::START,
    )?;
    let info = windows_info(target);
    if !windows_config_matches(&service, &info)? {
        service.change_config(&info)?;
        configure_windows_service_recovery(&service)?;
    }
    service.start(&Vec::<&OsStr>::new())?;
    Ok(())
}

type ImageChange = (PathBuf, Option<[u8; 32]>, [u8; 32]);

impl Plan {
    fn changes(&self, layout: &Layout) -> Result<Vec<ImageChange>> {
        let mut changes = Vec::new();
        if self.service != self.old_service {
            changes.push((
                layout.target.clone(),
                Some(parse_sha256_hex(&self.old_service)?),
                parse_sha256_hex(&self.service)?,
            ));
        }
        for core in &self.cores {
            ensure!(valid_core(&core.name));
            let old = self
                .old_cores
                .iter()
                .find(|entry| entry.name == core.name)
                .and_then(|c| c.sha256.as_deref());
            if old != core.sha256.as_deref() {
                let digest = parse_sha256_hex(core.sha256.as_deref().context("missing core digest")?)?;
                changes.push((
                    layout.cores.join(&core.name),
                    old.map(parse_sha256_hex).transpose()?,
                    digest,
                ));
            }
        }
        Ok(changes)
    }
    fn arm(&self, layout: &Layout) -> Result<bool> {
        use std::os::windows::ffi::OsStrExt as _;
        use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

        for (live, old, new) in self.changes(layout)? {
            ensure!(sha256(&live.with_added_extension(ipc::CORE_STAGING_EXTENSION))? == new);
            ensure!(live.try_exists()?.then(|| sha256(&live)).transpose()? == old);
        }
        for path in self.before.state_files()? {
            let previous = layout.previous(&path);
            if path.try_exists()? {
                publish_staged_binary(&stage_binary(&path, &previous)?, &previous)?;
            } else {
                remove_ordinary_file_if_exists(&previous)?;
            }
        }
        // All payloads and state backups are staged on this volume already.
        // Reserve space for the runtime record, log and recovery result.
        let dir: Vec<_> = layout.dir.as_os_str().encode_wide().chain([0]).collect();
        let mut free = 0;
        if unsafe { GetDiskFreeSpaceExW(dir.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) } == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        ensure!(free >= 8 << 20, "insufficient space for service startup");
        daemon_ready(&ServiceManager::local_computer(
            None::<&str>,
            ServiceManagerAccess::CONNECT,
        )?)?;
        publish_staged_binary(&layout.request(), &layout.marker())?;
        Ok(true)
    }
    fn switch(&self, layout: &Layout, restore: bool, mut deadline: Instant) -> Result<()> {
        let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)?;
        if self.restart_service {
            stop(&manager, deadline)?;
            deadline = deadline.max(Instant::now() + LIMIT);
        }
        for (live, old, _) in self.changes(layout)? {
            win_files::replace(
                &live,
                &live.with_added_extension(ipc::CORE_STAGING_EXTENSION),
                old,
                restore,
            )?;
        }
        if restore {
            self.before.restore_intent(layout)?;
        }
        if self.restart_service {
            start(&manager, &layout.target)?;
        } else {
            let required = if restore { &self.old_cores } else { &self.cores };
            if !required.is_empty() {
                current::refresh_core(required, &self.service, deadline)?;
            }
        }
        health::wait(self, layout, restore, deadline)?;
        fs::remove_file(layout.marker())?;
        Ok(())
    }
}

fn core_alive() -> Result<()> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::{
        Foundation::FILETIME,
        System::Threading::{
            GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
        },
    };
    let paths = ipc::service_paths()?;
    let record: serde_json::Value = serde_json::from_reader(File::open(paths.core_runtime_path())?)?;
    let pid = u32::try_from(record["pid"].as_u64().context("missing core PID")?)?;
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    ensure!(!handle.is_null(), "core is not running");
    let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
    let [mut creation, mut exit, mut kernel, mut user] = [FILETIME::default(); 4];
    ensure!(unsafe { GetProcessTimes(handle.as_raw_handle(), &mut creation, &mut exit, &mut kernel, &mut user) } != 0);
    let started = (u64::from(creation.dwHighDateTime) << 32) | u64::from(creation.dwLowDateTime);
    ensure!(record["identity"]["started_at"].as_u64() == Some(started) && exit.dwHighDateTime == 0);
    let mut path = vec![0u16; 32768];
    let mut len = path.len() as u32;
    ensure!(unsafe { QueryFullProcessImageNameW(handle.as_raw_handle(), 0, path.as_mut_ptr(), &mut len) } != 0);
    let exe = PathBuf::from(String::from_utf16(&path[..len as usize])?).canonicalize()?;
    ensure!(
        exe.parent() == Some(paths.core_dir().canonicalize()?.as_path())
            && exe.file_name().and_then(OsStr::to_str).is_some_and(valid_core),
        "unexpected active core path"
    );
    Ok(())
}
