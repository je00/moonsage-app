// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加
use anyhow::Result;
use std::{
    io::Write,
    time::{Duration, Instant},
};
pub(crate) const LIMIT: Duration = Duration::from_secs(if cfg!(windows) { 12 } else { 10 });

pub(crate) fn reachable(before: bool, after: bool) -> bool {
    !before || after
}

pub(crate) fn rollout(
    recover: bool,
    prepare: impl FnOnce() -> Result<bool>,
    mut switch: impl FnMut(bool, Instant) -> Result<()>,
    log: &mut impl Write,
) -> i32 {
    if recover {
        let _ = writeln!(log, "Interrupted switch: restoring the previous installation");
    } else {
        match prepare() {
            Ok(false) => return 0,
            Err(error) => {
                let _ = writeln!(log, "Preflight failed before switching: {error:#}");
                return 1;
            }
            Ok(true) => {}
        }
        match switch(false, Instant::now() + LIMIT) {
            Ok(()) => {
                let _ = writeln!(log, "Updated service and core passed health checks");
                return 0;
            }
            Err(error) => {
                let _ = writeln!(log, "Switch failed, rolling back: {error:#}");
            }
        }
    }
    // Restore immediately on boot, allowing networking to come up afterwards.
    let limit = if recover { Duration::from_secs(120) } else { LIMIT };
    match switch(true, Instant::now() + limit) {
        Ok(()) => {
            let _ = writeln!(log, "Previous installation restored and healthy");
            2
        }
        Err(error) => {
            let _ = writeln!(log, "Rollback failed, recovery job retained: {error:#}");
            3
        }
    }
}
