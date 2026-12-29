// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加
use super::*;
use anyhow::{Result, ensure};
use clash_verge_service_ipc::{self as ipc, CoreRequirement};
use serde::{Deserialize, Serialize};
#[cfg(target_os = "linux")]
use std::io::Write;
use std::{fs, os::unix::fs::MetadataExt, thread};

#[path = "health.rs"]
mod health;
#[cfg(target_os = "macos")]
#[path = "mac_job.rs"]
mod job;
#[cfg(target_os = "linux")]
#[path = "linux_update.rs"]
pub(super) mod linux;

// During the trial, only the recovery job can run at boot.
#[cfg(target_os = "macos")]
const TRIAL: &str = "/private/var/db/io.github.je00.moonsage.service.trial.plist";
use super::rollout::{LIMIT, reachable, rollout};

struct Layout {
    dir: PathBuf,
    target: PathBuf,
    unit: PathBuf,
    #[cfg(target_os = "macos")]
    info: PathBuf,
    cores: PathBuf,
}

#[cfg(target_os = "macos")]
fn prepare_bundle(helpers: &Path, uid: u32, gid: u32) -> Result<PathBuf> {
    let bundle = helpers.join(format!("{}.bundle", ipc::MACOS_SERVICE_ID));
    let contents = bundle.join("Contents");
    // A Mac that never had a privileged helper lacks the helpers directory itself.
    for path in [helpers, &bundle, &contents, &contents.join("MacOS")] {
        prepare_directory(path, 0o755, uid, gid)?;
    }
    Ok(contents)
}

#[cfg(target_os = "macos")]
fn prepare_directory(path: &Path, mode: u32, uid: u32, gid: u32) -> Result<()> {
    if !path.try_exists()? {
        fs::create_dir(path)?;
        std::os::unix::fs::chown(path, Some(uid), Some(gid))?;
        set_macos_permissions(path, mode)?;
    }
    let meta = path.symlink_metadata()?;
    ensure!(
        meta.is_dir() && meta.uid() == uid && meta.mode() & 0o022 == 0,
        "unprotected directory {path:?}"
    );
    Ok(())
}

impl Layout {
    #[cfg(target_os = "macos")]
    fn new() -> Result<Self> {
        let dir = ipc::prepare_service_install_directory()?.join("update");
        let contents = prepare_bundle(Path::new("/Library/PrivilegedHelperTools"), 0, 0)?;
        prepare_directory(&dir, 0o700, 0, 0)?;
        Ok(Self {
            dir,
            target: contents.join("MacOS").join(ipc::SERVICE_BINARY),
            unit: Path::new("/Library/LaunchDaemons").join(format!("{}.plist", ipc::MACOS_SERVICE_ID)),
            info: contents.join("Info.plist"),
            cores: ipc::prepare_core_install_directory()?,
        })
    }
    fn candidate(&self, path: &Path) -> PathBuf {
        // Adjacent Info.plist makes codesign treat standalone executables
        // as a bundle on the next upgrade.
        #[cfg(target_os = "macos")]
        let name = if path == self.info {
            std::ffi::OsStr::new("bundle.plist")
        } else {
            path.file_name().unwrap()
        };
        #[cfg(target_os = "linux")]
        let name = path.file_name().unwrap();
        self.dir.join("candidate").join(name)
    }
    fn previous(&self, path: &Path) -> PathBuf {
        self.dir.join("previous").join(path.file_name().unwrap())
    }
    #[cfg(target_os = "macos")]
    fn plists(&self, group_name: &str) -> (String, String) {
        (
            format!(
                include_str!("../../../resources/launchd.plist.tmpl"),
                group_name = group_name,
                service_id = ipc::MACOS_SERVICE_ID,
                app_bundle_id = ipc::MACOS_APP_BUNDLE_ID,
                service_binary = self.target.to_string_lossy()
            ),
            format!(
                include_str!("../../../resources/info.plist.tmpl"),
                display_name = ipc::SERVICE_DISPLAY_NAME,
                service_id = ipc::MACOS_SERVICE_ID
            ),
        )
    }
}

#[derive(Serialize, Deserialize)]
struct Plan {
    restart_service: bool,
    service: String,
    cores: Vec<CoreRequirement>,
    old_cores: Vec<CoreRequirement>,
    before: health::Baseline,
}

// A first install has no known-good image. Keep the original installer and
// its longer first-start timeout, under the same lock as upgrades.
#[cfg(target_os = "macos")]
fn first_install(layout: &Layout, options: &InstallOptions) -> Result<()> {
    if !options.install_service {
        return install_service_cores(&options.cores);
    }
    let (plist, info) = layout.plists(&resolve_service_group_name()?);
    let staged = stage_binary(&bundled_service_binary()?, &layout.target)?;
    health::signature(&staged)?;
    shared::repair_active_owner_state()?;
    install_service_cores(&options.cores)?;
    publish_staged_binary(&staged, &layout.target)?;
    publish_unit_file(&layout.info, &info)?;
    publish_unit_file(&layout.unit, &plist)?;
    set_macos_owner(&layout.unit)?;
    set_macos_permissions(&layout.target, 0o544)?;
    set_macos_owner_recursive(layout.info.parent().unwrap())?;
    run_command("/bin/launchctl", &["enable", &launchd_service_target()], options.debug)?;
    run_command(
        "/bin/launchctl",
        &["bootstrap", "system", layout.unit.to_str().unwrap()],
        options.debug,
    )?;
    wait_for_service_ready()
}

#[cfg(target_os = "macos")]
pub(super) fn install() -> Result<i32> {
    ensure!(unsafe { platform_lib::geteuid() } == 0, "root required");
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let worker = args.first().is_some_and(|arg| arg == "--mac-job");
    let lock = job::lock(worker)?;
    let gate = enter_repair_gate()?;
    let layout = Layout::new()?;
    if worker {
        return job::worker(&layout, args.get(1).and_then(|s| s.to_str()).context("missing job ID")?);
    }
    job::available()?;
    let mut options = parse_install_arguments(args.into_iter())?;
    prepare_requested_cores(&mut options.cores)?;
    let (loaded, job) = probe_launchd_service(options.debug)?;
    if loaded == LaunchdInstallPlan::SkipBootout && !layout.target.try_exists()? {
        first_install(&layout, &options)?;
        return Ok(0);
    }
    if options.cores.is_empty() {
        options.cores = bundled_core_requests()?;
    }
    let Some(plan) = prepare(&layout, options, &job)? else {
        println!("Running service and cores are current");
        return Ok(0);
    };
    let id = job::submit(&layout, &plan)?;
    drop(gate);
    drop(lock);
    job::wait(&layout, &id)
}

#[cfg(target_os = "macos")]
fn prepare(layout: &Layout, options: InstallOptions, job: &str) -> Result<Option<Plan>> {
    let source = if options.install_service {
        bundled_service_binary()?
    } else {
        layout.target.clone()
    };
    let service = ipc::management::sha256_file(&source)?;
    let cores = current::requirements(&options.cores)?;
    let mut names = std::collections::HashSet::new();
    for core in &cores {
        ensure!(
            ipc::CORE_STEMS.contains(&core.name.as_str()) && names.insert(&core.name),
            "unsupported or duplicate core"
        );
    }
    let status = current::inspect(&cores).ok();
    let update = status.as_ref().map(|s| current::choose(s, &cores, &service));
    let mut restart_service = matches!(update, Some(current::Update::Service) | None);
    let mut templates = None;
    if options.install_service {
        let group = resolve_service_group_name()?;
        let (plist, info) = layout.plists(&group);
        let matches = |path| current::launchd_matches(job, path, &layout.target, &group);
        restart_service |= !(matches(&layout.unit) || matches(Path::new(TRIAL)))
            || !protected_file(&layout.target, 0o544)
            || !ordinary_content_matches(&layout.unit, &plist)
            || !ordinary_content_matches(&layout.info, &info);
        templates = Some((plist, info));
    } else {
        ensure!(
            !restart_service,
            "cannot update only the core without a compatible running service"
        );
    }
    if !restart_service
        && (cores.is_empty()
            || matches!(update, Some(current::Update::Skip))
                && installed_payload_matches(&source, &layout.target, &options.cores, &layout.cores)?)
    {
        return Ok(None);
    }
    let candidate = layout.dir.join("candidate");
    if candidate.try_exists()? {
        fs::remove_dir_all(&candidate)?;
    }
    fs::create_dir(&candidate)?;
    if restart_service {
        let (plist, info) = templates.context("missing service configuration")?;
        let staged = layout.candidate(&layout.target);
        copy(&source, &staged, 0o544)?;
        ensure!(
            ipc::management::sha256_file(&staged)? == service,
            "service digest changed"
        );
        health::signature(&staged)?;
        health::probe(&staged, &["-version"], Instant::now() + LIMIT)?;
        publish_unit_file(&layout.candidate(&layout.info), &info)?;
        publish_unit_file(&layout.candidate(&layout.unit), &plist)?;
    }
    prepare_cores(layout, &options.cores, restart_service, service, cores, status.as_ref()).map(Some)
}

fn prepare_cores(
    layout: &Layout,
    requests: &[CoreInstallRequest],
    restart_service: bool,
    service: String,
    cores: Vec<CoreRequirement>,
    status: Option<&ipc::InstallationStatus>,
) -> Result<Plan> {
    let mut old_cores = Vec::new();
    for core in requests {
        let live = layout.cores.join(&core.name);
        let staged = layout.candidate(&live);
        copy(&core.source, &staged, 0o550)?;
        ensure!(Some(sha256(&staged)?) == core.sha256, "staged core digest changed");
        #[cfg(target_os = "macos")]
        health::signature(&staged)?;
        if live.try_exists()? {
            old_cores.push(CoreRequirement {
                name: core.name.to_string_lossy().into_owned(),
                sha256: Some(ipc::management::sha256_file(&live)?),
            });
        }
    }
    let before = health::preflight(layout, &cores, status)?;
    Ok(Plan {
        restart_service,
        service,
        cores,
        old_cores,
        before,
    })
}

fn copy(source: &Path, target: &Path, mode: u32) -> Result<()> {
    let meta = source.symlink_metadata()?;
    ensure!(meta.is_file(), "not an ordinary file {source:?}");
    let tmp = stage_binary(source, target)?;
    propagate_source_modified_time(&tmp, &meta)?;
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&tmp, fs::Permissions::from_mode(mode))?;
    #[cfg(target_os = "macos")]
    set_macos_owner(&tmp)?;
    publish_staged_binary(&tmp, target)
}

impl Plan {
    fn files(&self, layout: &Layout) -> Result<Vec<PathBuf>> {
        let mut files = vec![layout.target.clone()];
        #[cfg(target_os = "macos")]
        files.push(layout.info.clone());
        for core in &self.cores {
            ensure!(ipc::CORE_STEMS.contains(&core.name.as_str()));
            files.push(layout.cores.join(&core.name));
        }
        files.push(layout.unit.clone());
        Ok(files)
    }

    fn arm(&self, layout: &Layout) -> Result<bool> {
        let mut files = self.files(layout)?;
        files.extend(self.before.state_files()?);
        let mut total = 8 << 20;
        let volume = layout.dir.metadata()?.dev();
        for path in &files {
            ensure!(
                path.parent().unwrap().metadata()?.dev() == volume,
                "cross-volume switch: {path:?}"
            );
            if path.try_exists()? {
                let meta = path.symlink_metadata()?;
                ensure!(
                    meta.is_file() && meta.uid() == 0 && meta.mode() & 0o022 == 0,
                    "unsafe backup source {path:?}"
                );
                total += meta.len() * 2;
            }
        }
        ensure!(available_space(&layout.dir)? > total, "insufficient rollback space");
        let prev = layout.dir.join("previous");
        if prev.try_exists()? {
            fs::remove_dir_all(&prev)?;
        }
        fs::create_dir(&prev)?;
        for path in files {
            if path.try_exists()? {
                copy(&path, &layout.previous(&path), path.metadata()?.mode() & 0o777)?;
            }
        }
        File::open(prev)?.sync_all()?;
        File::open(&layout.dir)?.sync_all()?;
        #[cfg(target_os = "macos")]
        job::arm(layout)?;
        #[cfg(target_os = "linux")]
        linux::arm(layout, self)?;
        Ok(true)
    }

    #[cfg(target_os = "macos")]
    fn switch(&self, layout: &Layout, restore: bool, deadline: Instant) -> Result<()> {
        let launch_dir = File::open(layout.unit.parent().unwrap())?;
        launch_dir.sync_all()?;
        let trial = Path::new(TRIAL);
        if !restore {
            // RunAtLoad provides no ordering between the service and the recovery job.
            // Keep the trial off the boot path even for core-only changes.
            if self.restart_service {
                publish_staged_binary(&layout.candidate(&layout.unit), trial)?;
                fs::remove_file(&layout.unit)?;
            } else {
                fs::rename(&layout.unit, trial)?;
            }
            launch_dir.sync_all()?;
        }
        let restart = self.restart_service || restore;
        let files = self.files(layout)?;
        if restart {
            health::stop(deadline)?;
        }
        for path in files {
            if restore {
                let old = layout.previous(&path);
                if old.try_exists()? {
                    copy(&old, &path, old.metadata()?.mode() & 0o777)?;
                } else {
                    remove_ordinary_file_if_exists(&path)?;
                }
            } else if path.starts_with(&layout.cores)
                || self.restart_service && (path == layout.target || path == layout.info)
            {
                let staged = layout.candidate(&path);
                if !path.try_exists()?
                    || sha256(&staged)? != sha256(&path)?
                    || !protected_file(&path, staged.metadata()?.mode() & 0o777)
                {
                    publish_staged_binary(&staged, &path)?;
                }
            }
            File::open(path.parent().unwrap())?.sync_all()?;
        }
        if restore {
            self.before.restore_intent(layout)?;
            remove_ordinary_file_if_exists(trial)?;
        }
        if restart {
            health::start(if restore { &layout.unit } else { trial }, deadline)?;
        } else {
            current::refresh_core(&self.cores, &self.service, deadline)?;
        }
        health::wait(self, layout, restore, deadline)?;
        if !restore {
            fs::rename(trial, &layout.unit)?;
            launch_dir.sync_all()?;
            if !self.restart_service {
                let status = current::inspect_for(&self.cores, deadline.saturating_duration_since(Instant::now()))?;
                ensure!(
                    current::choose(&status, &self.cores, &self.service) == current::Update::Skip,
                    "running service or core changed during core update"
                );
            }
        }
        fs::remove_file(job::GUARD)?;
        if let Err(error) = launch_dir.sync_all() {
            eprintln!("Could not sync removal of recovery job: {error}");
        }
        Ok(())
    }
}

fn available_space(dir: &Path) -> Result<u64> {
    let dir = std::ffi::CString::new(dir.as_os_str().as_encoded_bytes())?;
    let mut stats = std::mem::MaybeUninit::<platform_lib::statvfs>::uninit();
    // statvfs fills the structure only on success.
    if unsafe { platform_lib::statvfs(dir.as_ptr(), stats.as_mut_ptr()) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let stats = unsafe { stats.assume_init() };
    #[cfg(target_os = "macos")]
    let blocks = u64::from(stats.f_bavail);
    #[cfg(target_os = "linux")]
    let blocks = stats.f_bavail;
    Ok(blocks.saturating_mul(stats.f_frsize))
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn helper_directory_is_created_or_verified() -> Result<()> {
        let root = std::env::temp_dir().join(format!("installer-helper-tools-{}", std::process::id()));
        fs::create_dir(&root)?;
        let owner = root.metadata()?;
        let (uid, gid) = (owner.uid(), owner.gid());

        let missing = root.join("missing");
        let contents = prepare_bundle(&missing, uid, gid)?;
        assert!(contents.join("MacOS").is_dir());
        let meta = missing.symlink_metadata()?;
        assert_eq!((meta.uid(), meta.gid(), meta.mode() & 0o7777), (uid, gid, 0o755));

        // An existing mode, sticky bit included, must stay untouched.
        set_macos_permissions(&missing, 0o1755)?;
        prepare_bundle(&missing, uid, gid)?;
        assert_eq!(missing.symlink_metadata()?.mode() & 0o7777, 0o1755);
        assert!(prepare_bundle(&missing, uid + 1, gid).is_err());

        let writable = root.join("writable");
        fs::create_dir(&writable)?;
        set_macos_permissions(&writable, 0o775)?;
        assert!(prepare_bundle(&writable, uid, gid).is_err());
        assert_eq!(writable.symlink_metadata()?.mode() & 0o7777, 0o775);
        assert_eq!(fs::read_dir(&writable)?.count(), 0);

        let link = root.join("link");
        symlink(&missing, &link)?;
        assert!(prepare_bundle(&link, uid, gid).is_err());

        fs::remove_dir_all(root)?;
        Ok(())
    }
}
