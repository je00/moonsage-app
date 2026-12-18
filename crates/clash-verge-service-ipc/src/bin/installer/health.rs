// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加
use super::*;
use std::net::{IpAddr, SocketAddr};
use std::process::{ExitStatus, Stdio};

#[derive(Serialize, Deserialize)]
pub(super) struct Baseline {
    owner: Option<String>,
    running: bool,
    mixed: Option<SocketAddr>,
    online: bool,
}

impl Baseline {
    pub(super) fn state_files(&self) -> Result<Vec<PathBuf>> {
        let paths = ipc::service_paths()?;
        let mut files = vec![paths.active_owner_path()];
        if let Some(key) = &self.owner {
            #[cfg(windows)]
            ensure!(key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit()));
            #[cfg(unix)]
            ensure!(key.parse::<u32>()?.to_string() == *key);
            files.push(paths.for_owner_key(key).desired_state_path());
        }
        Ok(files)
    }

    fn stopped(&self) -> Result<bool> {
        let files = self.state_files()?;
        let [active, desired] = files.as_slice() else {
            return Ok(false);
        };
        if active.try_exists()? || !desired.try_exists()? {
            return Ok(false);
        }
        let current: ipc::DesiredState = serde_json::from_reader(File::open(desired)?)?;
        Ok(!current.core_should_be_running)
    }

    pub(super) fn restore_intent(&self, layout: &Layout) -> Result<()> {
        let files = self.state_files()?;
        if let [active, desired] = files.as_slice() {
            restore_desired(active, desired, &layout.previous(active), &layout.previous(desired))?;
        }
        Ok(())
    }
}

// StopClash clears the active session. Never write authorization back, nor
// roll a newer user's request back to an earlier generation.
fn restore_desired(active: &Path, desired: &Path, saved_active: &Path, saved_desired: &Path) -> Result<()> {
    if !active.try_exists()?
        || !saved_active.try_exists()?
        || !saved_desired.try_exists()?
        || sha256(active)? != sha256(saved_active)?
    {
        return Ok(());
    }
    let saved: ipc::DesiredState = serde_json::from_reader(File::open(saved_desired)?)?;
    if desired.try_exists()?
        && let Ok(now) = serde_json::from_reader::<_, ipc::DesiredState>(File::open(desired)?)
        && now.generation >= saved.generation
    {
        return Ok(());
    }
    #[cfg(windows)]
    publish_staged_binary(&stage_binary(saved_desired, desired)?, desired)?;
    #[cfg(unix)]
    copy(saved_desired, desired, saved_desired.metadata()?.mode() & 0o777)?;
    #[cfg(unix)]
    File::open(desired.parent().unwrap())?.sync_all()?;
    Ok(())
}

// Never let an unresponsive candidate, launchctl or proxy consume the
// rollback budget. Do not copy configuration diagnostics into the worker log.
pub(super) fn probe(exe: &Path, args: &[&str], deadline: Instant) -> Result<()> {
    let status = run_until(exe, args, deadline)?;
    ensure!(status.success(), "{exe:?} {}: {status}", args[0]);
    Ok(())
}

fn run_until(exe: &Path, args: &[&str], deadline: Instant) -> Result<ExitStatus> {
    ensure!(Instant::now() < deadline, "{exe:?} timed out");
    let mut child = std::process::Command::new(exe)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    loop {
        if let Some(status) = child.try_wait()? {
            ensure!(Instant::now() < deadline, "{exe:?} timed out");
            return Ok(status);
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            bail!("{exe:?} timed out");
        }
        thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(target_os = "macos")]
pub(super) fn signature(path: &Path) -> Result<()> {
    probe(
        Path::new("/usr/bin/codesign"),
        &["--verify", "--strict", path.to_str().context("invalid path")?],
        Instant::now() + LIMIT,
    )
    .with_context(|| format!("signature verification failed: {path:?}"))
}

fn external(addr: SocketAddr, deadline: Instant) -> bool {
    // Only contact a local listener, even with a custom bind-address.
    if !addr.ip().is_loopback() && std::net::UdpSocket::bind((addr.ip(), 0)).is_err() {
        return false;
    }
    #[cfg(windows)]
    let Ok(curl) = shared::netsh_path().map(|p| p.with_file_name("curl.exe")) else {
        return false;
    };
    #[cfg(unix)]
    let curl = PathBuf::from("/usr/bin/curl");
    probe(
        &curl,
        &[
            "-q",
            "--fail",
            "--silent",
            "--max-time",
            "2",
            "--noproxy",
            "",
            "--proxy",
            &format!("http://{addr}"),
            "http://www.gstatic.com/generate_204",
        ],
        deadline,
    )
    .is_ok()
}

// The app serializes the three listener settings as top-level YAML scalars.
fn mixed_listener(yaml: &str) -> Option<SocketAddr> {
    let scalar = |name: &str| {
        yaml.lines().find_map(|line| {
            let (key, value) = line.split_once(':')?;
            (key.trim_end().trim_matches(['\'', '"']) == name).then(|| {
                value
                    .split('#')
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .trim_matches(['\'', '"'])
            })
        })
    };
    let port = scalar("mixed-port")?.parse::<u16>().ok().filter(|p| *p != 0)?;
    let ip = match scalar("bind-address").unwrap_or("*") {
        addr if scalar("allow-lan") != Some("true") || addr.eq_ignore_ascii_case("localhost") => {
            IpAddr::from([127, 0, 0, 1])
        }
        "" | "*" | "0.0.0.0" => IpAddr::from([127, 0, 0, 1]),
        "::" | "[::]" => IpAddr::from(std::net::Ipv6Addr::LOCALHOST),
        addr => addr.trim_matches(['[', ']']).parse().ok()?,
    };
    Some(SocketAddr::new(ip, port))
}

#[test]
fn mixed_listener_tracks_the_app_binding() {
    for (options, expected) in [
        ("bind-address: 192.168.1.2", "127.0.0.1:7897"),
        ("allow-lan: true\nbind-address: '*'", "127.0.0.1:7897"),
        ("allow-lan: true\nbind-address: 192.168.1.2", "192.168.1.2:7897"),
        ("allow-lan: true\nbind-address: '[::1]'", "[::1]:7897"),
    ] {
        let config = format!("  mixed-port: 1234\nmixed-port: 7897 # proxy\n{options}");
        assert_eq!(mixed_listener(&config), Some(expected.parse().unwrap()));
    }
}

pub(super) fn preflight(
    layout: &Layout,
    cores: &[CoreRequirement],
    status: Option<&ipc::InstallationStatus>,
) -> Result<Baseline> {
    let paths = ipc::service_paths()?;
    let mut base = Baseline {
        owner: None,
        running: status.is_some_and(|s| s.core_busy),
        mixed: None,
        online: false,
    };
    let mut config = None;
    if paths.active_owner_path().try_exists()? {
        let owner: ipc::ActiveOwnerState = serde_json::from_reader(File::open(paths.active_owner_path())?)?;
        ensure!(owner.owner_key == ipc::owner_key(&owner.identity));
        let home = paths.for_owner(&owner.identity);
        base.owner = Some(owner.owner_key);
        if home.desired_state_path().try_exists()? {
            let state: ipc::DesiredState = serde_json::from_reader(File::open(home.desired_state_path())?)?;
            base.running |= state.core_should_be_running;
            if base.running {
                let core = state
                    .last_clash_config
                    .context("missing active core configuration")?
                    .core_config;
                let dir = Path::new(&core.config_dir).canonicalize()?;
                let file = Path::new(&core.config_path).canonicalize()?;
                ensure!(
                    dir.starts_with(home.root().canonicalize()?) && file.parent() == Some(&dir),
                    "untrusted core configuration"
                );
                base.mixed = mixed_listener(&fs::read_to_string(&file)?);
                config = Some(core);
            }
        }
    }
    ensure!(
        !base.running || config.is_some(),
        "cannot recover a running core without desired state"
    );
    let mut candidates: Vec<_> = cores
        .iter()
        .map(|core| layout.candidate(Path::new(&core.name)))
        .collect();
    if let Some(cfg) = &config {
        let name = Path::new(&cfg.core_path)
            .file_name()
            .and_then(|s| s.to_str())
            .context("missing core name")?;
        ensure!(
            ipc::CORE_STEMS.iter().any(|stem| core_file_name(stem) == name),
            "unsupported active core"
        );
        if !cores.iter().any(|core| core.name == name) {
            candidates.push(layout.cores.join(name));
        }
    }
    for exe in candidates {
        probe(&exe, &["-v"], Instant::now() + LIMIT)?;
        if let Some(cfg) = &config {
            probe(
                &exe,
                &["-t", "-d", &cfg.config_dir, "-f", &cfg.config_path],
                Instant::now() + LIMIT,
            )?;
        } else {
            let path = layout.dir.join("probe.yaml");
            fs::write(&path, b"mode: rule\n")?;
            probe(
                &exe,
                &["-t", "-d", layout.dir.to_str().unwrap(), "-f", path.to_str().unwrap()],
                Instant::now() + LIMIT,
            )?;
        }
    }
    base.online = base.mixed.is_some_and(|port| external(port, Instant::now() + LIMIT));
    Ok(base)
}

#[cfg(target_os = "macos")]
fn loaded(deadline: Instant) -> Result<bool> {
    let status = run_until(
        Path::new("/bin/launchctl"),
        &["print", &launchd_service_target()],
        deadline,
    )?;
    match status.code() {
        Some(0) => Ok(true),
        Some(113) => Ok(false), // Could not find service
        _ => bail!("launchctl print failed: {status}"),
    }
}

#[cfg(target_os = "macos")]
pub(super) fn stop(deadline: Instant) -> Result<()> {
    if loaded(deadline)? {
        probe(
            Path::new("/bin/launchctl"),
            &["bootout", &launchd_service_target()],
            deadline,
        )?;
        while loaded(deadline)? {
            ensure!(Instant::now() < deadline, "service did not stop");
            thread::sleep(Duration::from_millis(25));
        }
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub(super) fn start(plist: &Path, deadline: Instant) -> Result<()> {
    let ctl = Path::new("/bin/launchctl");
    probe(ctl, &["enable", &launchd_service_target()], deadline)?;
    probe(ctl, &["bootstrap", "system", plist.to_str().unwrap()], deadline)
}

#[cfg(unix)]
fn core_alive() -> Result<()> {
    let record: serde_json::Value = serde_json::from_reader(File::open(ipc::service_paths()?.core_runtime_path())?)?;
    let pid = i32::try_from(record["pid"].as_u64().context("missing core pid")?)?;
    ensure!(
        pid > 1 && unsafe { platform_lib::kill(pid, 0) } == 0,
        "core is not running"
    );
    Ok(())
}

pub(super) fn wait(plan: &Plan, layout: &Layout, restore: bool, deadline: Instant) -> Result<()> {
    let cores = if restore { &plan.old_cores } else { &plan.cores };
    let service = ipc::management::sha256_file(&layout.target)?;
    ensure!(restore || service == plan.service, "unexpected service after switch");
    loop {
        let result = (|| {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let status = current::inspect_for(cores, remaining.min(Duration::from_secs(1)))?;
            ensure!(
                status
                    .protocol
                    .supports_client(ipc::ProtocolVersion::current(), ipc::MIN_REQUIRED_SERVICE_REVISION),
                "protocol is not ready"
            );
            ensure!(
                status.service_sha256 == service && (cores.is_empty() || status.satisfies(cores)),
                "wrong service or cores"
            );
            ensure!(
                restore || (!plan.restart_service || status.running_service_matches) && status.running_core_matches,
                "old process still running"
            );
            if plan.before.running && !plan.before.stopped()? {
                core_alive()?;
                ensure!(status.core_busy, "core not managed by service");
                ensure!(
                    reachable(
                        plan.before.online,
                        plan.before.online && plan.before.mixed.is_some_and(|p| external(p, deadline))
                    ),
                    "mixed port not reachable"
                );
            }
            Ok(())
        })();
        if result.is_ok() && Instant::now() < deadline {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return result.and_then(|()| anyhow::bail!("health check timed out"));
        }
        if deadline.saturating_duration_since(Instant::now()) <= Duration::from_millis(80) {
            return result.and_then(|()| anyhow::bail!("health check timed out"));
        }
        thread::sleep(Duration::from_millis(80));
    }
}

#[cfg(unix)]
#[test]
fn probe_has_a_hard_deadline() {
    let started = Instant::now();
    let result = run_until(Path::new("/bin/sleep"), &["4"], started + Duration::from_millis(50));
    assert!(result.unwrap_err().to_string().contains("timed out"));
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[test]
fn rollback_respects_session_and_generation() {
    let dir = crate::install_core_tests::scratch("rollback").unwrap();
    let [active, desired, owner, old] = ["active", "desired", "old-owner", "old-desired"].map(|name| dir.join(name));
    let state = |running, generation| {
        serde_json::to_vec(&ipc::DesiredState {
            core_should_be_running: running,
            generation,
            ..Default::default()
        })
        .unwrap()
    };
    fs::write(&owner, b"first").unwrap();
    fs::write(&old, state(true, 1)).unwrap();
    fs::write(&desired, state(false, 2)).unwrap();
    for session in [None, Some("second"), Some("first")] {
        if let Some(token) = session {
            fs::write(&active, token).unwrap();
        }
        restore_desired(&active, &desired, &owner, &old).unwrap();
        assert_eq!(fs::read_to_string(&active).ok().as_deref(), session);
        assert_eq!(fs::read(&desired).unwrap(), state(false, 2));
    }
    fs::remove_dir_all(&dir).unwrap();
}
