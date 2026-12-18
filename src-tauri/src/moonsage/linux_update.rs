// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加
use super::linux_privileged_args::PKG_MOONSAGE;

pub(super) const COMMAND: [&str; 2] = [PKG_MOONSAGE, "desktop-update"];

#[cfg(target_os = "linux")]
pub(crate) fn install(signature: &str, bytes: &[u8]) -> anyhow::Result<()> {
    use super::{linux_privileged_args::PKEXEC, privileged::clean_command};
    use anyhow::{Context as _, ensure};
    use std::{io::Write as _, process::Stdio};

    // No user-writable filename crosses the privilege boundary. The helper
    // verifies the private copy against its built-in release key.
    let mut child = clean_command(PKEXEC)
        .args(COMMAND)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;
    let sent = (|| -> std::io::Result<()> {
        let mut pipe = child.stdin.take().ok_or(std::io::ErrorKind::BrokenPipe)?;
        writeln!(pipe, "{}", signature.trim())?;
        pipe.write_all(bytes)
    })();
    let output = child.wait_with_output()?;
    ensure!(
        output.status.success(),
        "MoonSage desktop update failed ({}): {}",
        output.status,
        String::from_utf8_lossy(&output.stderr).trim()
    );
    sent.context("could not send the signed desktop update")?;
    super::bundle::forget_linux_state();
    Ok(())
}
