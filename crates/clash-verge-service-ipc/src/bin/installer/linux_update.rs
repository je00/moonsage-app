// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加
use super::*;
use std::os::unix::fs::PermissionsExt;

const SYSTEMCTL: &str = "/usr/bin/systemctl";
const GUARD: &str = "/etc/systemd/system/sysinit.target.wants/moonsage-desktop-rollback.service";

impl Layout {
    fn new() -> Result<Self> {
        let bin = ipc::prepare_service_install_directory()?;
        let dir = bin.join("update");
        if !dir.try_exists()? {
            fs::create_dir(&dir)?;
        }
        let meta = dir.symlink_metadata()?;
        ensure!(
            meta.is_dir() && meta.uid() == 0 && meta.mode() & 0o022 == 0,
            "unsafe update directory"
        );
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
        Ok(Self {
            dir,
            target: bin.join(ipc::SERVICE_BINARY),
            cores: ipc::prepare_core_install_directory()?,
            unit: Path::new("/etc/systemd/system").join(format!("{}.service", ipc::SERVICE_SLUG)),
        })
    }
    fn marker(&self) -> PathBuf {
        self.dir.join("switching")
    }
    fn commit(&self) -> Result<()> {
        fs::remove_file(self.marker())?;
        File::open(&self.dir)?.sync_all()?;
        Ok(())
    }
}

// desktop-job runs under systemd, holding the common update lock. Its boot
// recovery unit must precede both services and the early nftables loader.
pub(super) fn arm(layout: &Layout, plan: &Plan) -> Result<()> {
    ensure!(Path::new(GUARD).try_exists()?, "run moonsage desktop-setup first");
    copy(&std::env::current_exe()?, &layout.dir.join("worker"), 0o700)?;
    let pending = layout.dir.join("plan.tmp");
    let mut f = File::create(&pending)?;
    serde_json::to_writer(&mut f, plan)?;
    f.sync_all()?;
    File::open(layout.dir.parent().unwrap())?.sync_all()?;
    fs::rename(pending, layout.marker())?;
    File::open(&layout.dir)?.sync_all()?;
    Ok(())
}

fn prepare(layout: &Layout, mut options: InstallOptions) -> Result<Option<Plan>> {
    ensure!(!layout.marker().try_exists()?, "unfinished upgrade needs recovery");
    if options.cores.is_empty() {
        options.cores = bundled_core_requests()?;
    }
    let cores = current::requirements(&options.cores)?;
    let mut names = std::collections::HashSet::new();
    for core in &cores {
        ensure!(
            ipc::CORE_STEMS.contains(&core.name.as_str()) && names.insert(&core.name),
            "unsupported or duplicate core"
        );
    }
    let source = if options.install_service {
        bundled_service_binary()?
    } else {
        layout.target.clone()
    };
    let service = ipc::management::sha256_file(&source)?;
    let status = current::inspect(&cores).ok();
    let change = status.as_ref().map(|s| current::choose(s, &cores, &service));
    let unit = if options.install_service {
        Some(current::unit(&layout.target, &resolve_service_group_name()?))
    } else {
        None
    };
    let restart = matches!(change, None | Some(current::Update::Service))
        || unit
            .as_ref()
            .is_some_and(|text| !ordinary_content_matches(&layout.unit, text))
        || !std::process::Command::new(SYSTEMCTL)
            .args(["show", "-p", "NeedDaemonReload", "--value", ipc::SERVICE_SLUG])
            .output()
            .is_ok_and(|out| out.status.success() && out.stdout == b"no\n");
    ensure!(
        options.install_service || !restart,
        "service needs repair before a core-only update"
    );
    if !restart
        && matches!(change, Some(current::Update::Skip))
        && installed_payload_matches(&source, &layout.target, &options.cores, &layout.cores)?
    {
        return Ok(None);
    }
    ensure!(
        Path::new(GUARD).try_exists()?,
        "use moonsage desktop-setup to update a running installation"
    );
    let candidate = layout.dir.join("candidate");
    if candidate.try_exists()? {
        fs::remove_dir_all(&candidate)?;
    }
    fs::create_dir(&candidate)?;
    if restart {
        let staged = layout.candidate(&layout.target);
        copy(&source, &staged, 0o550)?;
        ensure!(
            ipc::management::sha256_file(&staged)? == service,
            "service digest changed"
        );
        health::probe(&staged, &["-version"], Instant::now() + LIMIT)?;
        publish_unit_file(&layout.candidate(&layout.unit), &unit.context("missing unit")?)?;
    }
    prepare_cores(layout, &options.cores, restart, service, cores, status.as_ref()).map(Some)
}

fn systemctl(args: &[&str], deadline: Instant) -> Result<()> {
    health::probe(Path::new(SYSTEMCTL), args, deadline)
}

impl Plan {
    fn publish(&self, layout: &Layout, restore: bool) -> Result<()> {
        for path in self.files(layout)? {
            let core = path.starts_with(&layout.cores);
            if !restore && !core && !self.restart_service {
                continue;
            }
            let src = if restore {
                layout.previous(&path)
            } else {
                layout.candidate(&path)
            };
            if !src.try_exists()? {
                ensure!(restore, "missing candidate {path:?}");
                remove_ordinary_file_if_exists(&path)?;
            } else if path == layout.unit {
                publish_unit_file(&path, &fs::read_to_string(src)?)?;
            } else if restore {
                copy(&src, &path, src.metadata()?.mode() & 0o777)?;
            } else if !protected_file(&path, 0o550) || sha256(&src)? != sha256(&path)? {
                publish_staged_binary(&src, &path)?;
            }
            File::open(path.parent().unwrap())?.sync_all()?;
        }
        if restore {
            self.before.restore_intent(layout)?;
        }
        Ok(())
    }

    fn switch(&self, layout: &Layout, restore: bool, deadline: Instant) -> Result<()> {
        let restart = self.restart_service || restore;
        if restart {
            systemctl(&["stop", ipc::SERVICE_SLUG], deadline)?;
        }
        self.publish(layout, restore)?;
        if restart {
            systemctl(&["daemon-reload"], deadline)?;
            systemctl(&["reset-failed", ipc::SERVICE_SLUG], deadline)?;
            systemctl(&["start", ipc::SERVICE_SLUG], deadline)?;
        } else {
            current::refresh_core(&self.cores, &self.service, deadline)?;
        }
        health::wait(self, layout, restore, deadline)?;
        layout.commit()
    }
}

// Losing moonsaged before the first mutation is a rejected preflight. A
// rollback must also leave the service alone while its peer is down.
pub(crate) fn guarded_rollout(
    arm: impl FnOnce() -> Result<bool>,
    disarm: impl FnOnce() -> Result<()>,
    daemon: impl Fn(Instant) -> Result<()>,
    mut switch: impl FnMut(bool, Instant) -> Result<()>,
    log: &mut impl Write,
) -> i32 {
    rollout(
        false,
        || {
            if !arm()? {
                return Ok(false);
            }
            if let Err(err) = daemon(Instant::now() + LIMIT) {
                disarm()?;
                return Err(err);
            }
            Ok(true)
        },
        |restore, deadline| {
            if restore {
                daemon(deadline)?;
            }
            switch(restore, deadline)
        },
        log,
    )
}

pub(crate) fn install(options: InstallOptions) -> Result<()> {
    let layout = Layout::new()?;
    let Some(plan) = prepare(&layout, options)? else {
        return Ok(());
    };
    let code = guarded_rollout(
        || plan.arm(&layout),
        || layout.commit(),
        |deadline| systemctl(&["is-active", "--quiet", "moonsage.service"], deadline),
        |restore, deadline| plan.switch(&layout, restore, deadline),
        &mut std::io::stderr(),
    );
    ensure!(code == 0, "service upgrade failed ({code})");
    Ok(())
}

// At early boot systemd has already queued the regular units. Restore before
// their first ExecStart, then let the caller reload systemd's unit cache.
pub(crate) fn recover() -> Result<()> {
    let layout = Layout::new()?;
    ensure!(std::env::current_exe()? == layout.dir.join("worker") && Path::new(GUARD).try_exists()?);
    let plan: Plan = serde_json::from_reader(File::open(layout.marker())?)?;
    plan.publish(&layout, true)?;
    layout.commit()
}
