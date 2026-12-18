// SPDX-License-Identifier: GPL-3.0-only
// MoonSage: the PAC URL must outlive the UI process and its singleton server.
use crate::{
    config::{DEFAULT_PAC, IVerge, MixedPort},
    core::owner_identity,
    process::AsyncHandler,
    utils::{dirs, server},
};
use anyhow::{Context as _, Result, ensure};
use std::{
    fs::{File, TryLockError},
    io::Write as _,
    net::Ipv4Addr,
    process::{ExitCode, Stdio},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    process::{ChildStdin, Command},
    time::{sleep, timeout},
};
use warp::Filter as _;

const HELPER: &str = "--moonsage-pac";
const LIMIT: Duration = Duration::from_secs(5);
// Windows may spend tens of seconds starting a newly copied executable under load.
const LAUNCH_LIMIT: Duration = if cfg!(windows) { Duration::from_secs(60) } else { LIMIT };

pub(crate) struct Pending {
    pub port: Option<u16>,
    // EOF lets the helper check whether the OS write committed or rolled back.
    _pending: Option<ChildStdin>,
}

pub(crate) async fn prepare(verge: &IVerge) -> Result<Pending> {
    if verge.enable_system_proxy != Some(true)
        || verge.proxy_auto_config != Some(true)
        || !super::reattach::can_handoff()
    {
        return Ok(Pending {
            port: None,
            _pending: None,
        });
    }
    let script = verge
        .pac_file_content
        .as_deref()
        .unwrap_or(DEFAULT_PAC)
        .replace("%mixed-port%", &MixedPort::desired().await.to_string());
    if let Some(port) = server::recorded_pac_port()?
        && verify(port, &script).await.is_ok()
    {
        return Ok(Pending {
            port: Some(port),
            _pending: None,
        });
    }
    timeout(LAUNCH_LIMIT, launch(&script)).await?
}

async fn verify(port: u16, script: &str) -> Result<()> {
    let lock = File::open(dirs::app_home_dir()?.join(format!("pac-{port}.lock")))?;
    ensure!(matches!(lock.try_lock(), Err(TryLockError::WouldBlock)));
    let response = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(LIMIT)
        .build()?
        .get(format!("http://127.0.0.1:{port}/commands/pac"))
        .send()
        .await?;
    ensure!(response.status() == 200 && response.content_length() == Some(script.len() as u64));
    ensure!(response.bytes().await?.as_ref() == script.as_bytes());
    Ok(())
}

async fn launch(script: &str) -> Result<Pending> {
    let mut child = Command::new(std::env::current_exe()?)
        .arg(HELPER)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut input = child.stdin.take().context("missing PAC stdin")?;
    let mut output = child.stdout.take().context("missing PAC stdout")?;
    tokio::spawn(async move { child.wait().await });
    input.write_all(serde_json::to_string(script)?.as_bytes()).await?;
    input.write_all(b"\n").await?;
    let port = output.read_u16().await?;
    verify(port, script).await?;
    Ok(Pending {
        port: Some(port),
        _pending: Some(input),
    })
}

pub(crate) fn run_helper() -> Option<ExitCode> {
    if std::env::args_os().nth(1).as_deref() != Some(std::ffi::OsStr::new(HELPER)) {
        return None;
    }
    Some(match AsyncHandler::block_on(serve()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    })
}

#[cfg(windows)]
fn same_image(image: &std::path::Path, host: &std::path::Path) -> std::io::Result<bool> {
    use std::io::Read as _;

    let mut source = File::open(image)?;
    let mut cached = File::open(host)?;
    if source.metadata()?.len() != cached.metadata()?.len() {
        return Ok(false);
    }
    let mut expected = vec![0; 64 * 1024];
    let mut actual = vec![0; expected.len()];
    loop {
        let n = source.read(&mut expected)?;
        if n == 0 {
            return Ok(cached.read(&mut actual)? == 0);
        }
        cached.read_exact(&mut actual[..n])?;
        if expected[..n] != actual[..n] {
            return Ok(false);
        }
    }
}

#[cfg(windows)]
fn run_as_standard_user() -> Result<bool> {
    use deelevate::{PrivilegeLevel, Token};

    let token = Token::with_current_process()?;
    if token.privilege_level()? == PrivilegeLevel::NotPrivileged {
        // Restart Manager closes every process mapping the installed UI executable.
        // Use a private, replaceable image only after dropping elevation.
        if std::env::args_os().nth(2).as_deref() == Some(std::ffi::OsStr::new("--serve")) {
            return Ok(false);
        }
        let image = std::env::current_exe()?;
        let cache = ::dirs::cache_dir().context("no user cache")?.join(dirs::APP_ID);
        std::fs::create_dir_all(&cache)?;
        // The previous version may still be serving the old script during a change.
        for name in ["moonsage-pac.exe", "moonsage-pac-next.exe"] {
            let host = cache.join(name);
            let exists = host.try_exists()?;
            if !exists || !same_image(&image, &host)? {
                if exists && std::fs::remove_file(&host).is_err() {
                    continue;
                }
                let mut output = owner_identity::create_private_current_user_file(&host)?;
                std::io::copy(&mut File::open(&image)?, &mut output)?;
                drop(output);
                ensure!(same_image(&image, &host)?);
            }
            drop(std::process::Command::new(host).args([HELPER, "--serve"]).spawn()?);
            return Ok(true);
        }
        anyhow::bail!("previous PAC images are still in use");
    }
    // Keep the same account even if the app was launched from an elevated task.
    let user = token.as_medium_integrity_safer_token()?;
    ensure!(user.privilege_level()? == PrivilegeLevel::NotPrivileged);
    let mut command = deelevate::Command::with_environment_for_token(&user)?;
    command.set_argv(vec![std::env::current_exe()?.into_os_string(), HELPER.into()]);
    command.hide_window();
    command.spawn_as_user(&user)?;
    Ok(true)
}

async fn serve() -> Result<()> {
    #[cfg(unix)]
    ensure!(unsafe { libc::geteuid() } != 0);
    #[cfg(windows)]
    if run_as_standard_user()? {
        return Ok(());
    }
    let owner = owner_identity::current_owner_credentials()?;
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    let script: String = serde_json::from_str(&line)?;
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let port = listener.local_addr()?.port();
    let path = dirs::app_home_dir()?.join(format!("pac-{port}.lock"));
    let lock = server::open_instance_lock(&path)?;
    lock.try_lock()?;
    let pac = warp::get()
        .and(warp::path!("commands" / "pac"))
        .map(move || warp::reply::with_header(script.clone(), "Content-Type", "application/x-ns-proxy-autoconfig"));
    tokio::spawn(warp::serve(pac).incoming(listener).run());
    std::io::stdout().write_all(&port.to_be_bytes())?;
    std::io::stdout().flush()?;
    std::io::stdin().read_line(&mut line)?;

    // The app can exit between setting the system URL and publishing the new port.
    let url = format!("http://127.0.0.1:{port}/commands/pac");
    let mut failures = 0;
    #[cfg(windows)]
    let mut missing_since = None;
    while server::recorded_pac_port().ok().flatten() == Some(port)
        || sysproxy::Autoproxy::get_auto_proxy().is_ok_and(|pac| pac.enable && pac.url == url)
    {
        match timeout(LIMIT, clash_verge_service_ipc::get_status(&owner)).await {
            Ok(Ok(reply)) if reply.code == 0 => {
                if !reply
                    .data
                    .is_some_and(|s| s.is_active && s.desired_core_should_be_running)
                {
                    break;
                }
                failures = 0;
                #[cfg(windows)]
                {
                    missing_since = None;
                }
            }
            Ok(Ok(_)) => break,
            // The owner monitor keeps the system URL across a service replacement.
            #[cfg(windows)]
            _ if clash_verge_service_ipc::is_ipc_pipe_missing()
                && missing_since.get_or_insert_with(std::time::Instant::now).elapsed()
                    < crate::core::service::WINDOWS_PIPE_GRACE => {}
            _ if failures < 3 => failures += 1,
            _ => break,
        }
        sleep(Duration::from_secs(2)).await;
    }
    drop(lock);
    let _ = std::fs::remove_file(path);
    Ok(())
}
