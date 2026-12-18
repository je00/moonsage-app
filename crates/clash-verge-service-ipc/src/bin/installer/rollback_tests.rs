// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加
use super::rollout::{LIMIT, reachable, rollout};
use anyhow::{bail, ensure};
use std::time::{Duration, Instant};

#[test]
fn service_update_contract() {
    for (case, code, switches) in [
        ("rejected", 1, vec![]),
        ("healthy", 0, vec![false]),
        ("timeout", 2, vec![false, true]),
        ("restore failed", 3, vec![false, true]),
        ("boot", 2, vec![true]),
        ("offline", 0, vec![false]),
    ] {
        let mut seen = Vec::new();
        let mut armed = case == "boot";
        let mut backup = armed;
        let mut log = Vec::new();
        let result = rollout(
            armed,
            || {
                assert_ne!(case, "boot");
                ensure!(case != "rejected", "invalid signature");
                backup = true;
                armed = true;
                Ok(true)
            },
            |restore, deadline| {
                seen.push(restore);
                let left = deadline.duration_since(Instant::now());
                let limit = if case == "boot" {
                    Duration::from_secs(120)
                } else {
                    LIMIT
                };
                assert!(left <= limit && left > limit - Duration::from_secs(1));
                if restore {
                    ensure!(case != "restore failed", "old service did not respond");
                } else if !reachable(case != "offline", case == "healthy") {
                    bail!("mixed port timed out");
                }
                Ok(())
            },
            &mut log,
        );
        assert_eq!((result, seen), (code, switches), "{case}");
        assert_eq!(backup, case != "rejected");
        assert_eq!(armed, backup);
        if result != 0 {
            assert!(!log.is_empty());
        }
        if result == 3 {
            assert!(String::from_utf8(log).unwrap().contains("old service did not respond"));
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn service_never_stops_without_moonsaged() {
    use std::cell::Cell;
    for (lost_on, code, stops, retained) in [(1, 1, 0, false), (2, 3, 1, true)] {
        let marker = Cell::new(false);
        let checks = Cell::new(0);
        let mut changes = 0;
        let result = super::unix_update::linux::guarded_rollout(
            || {
                marker.set(true);
                Ok(true)
            },
            || {
                marker.set(false);
                Ok(())
            },
            |_| {
                checks.set(checks.get() + 1);
                ensure!(checks.get() != lost_on, "moonsaged stopped");
                Ok(())
            },
            |_, _| {
                changes += 1;
                bail!("bad service");
            },
            &mut Vec::new(),
        );
        assert_eq!((result, changes, marker.get()), (code, stops, retained));
    }
}

#[test]
fn windows_rollback_keeps_the_wfp_path() -> anyhow::Result<()> {
    use super::{install_core_tests::scratch, sha256, win_files::replace};
    use std::fs;

    for case in ["reject", "timeout", "boot", "healthy"] {
        let root = scratch(case)?;
        let live = root.join("cores/verge-mihomo.exe");
        let next = live.with_extension("exe.next");
        let previous = live.with_file_name(".old-verge-mihomo.exe.old");
        fs::write(&live, b"old")?;
        fs::write(&next, b"candidate")?;
        let old = Some(sha256(&live)?);
        let switch = |restore, _| {
            replace(&live, &next, old, restore)?;
            if !restore {
                assert_eq!(fs::read(&live)?, b"candidate");
                assert_eq!(fs::read(&previous)?, b"old");
                ensure!(case != "timeout", "mixed port timed out");
            }
            Ok(())
        };
        if case == "boot" {
            fs::rename(&live, &previous)?;
        }
        let code = rollout(
            case == "boot",
            || {
                ensure!(case != "reject", "bad configuration");
                Ok(true)
            },
            switch,
            &mut Vec::new(),
        );
        assert_eq!(
            code,
            match case {
                "healthy" => 0,
                "reject" => 1,
                _ => 2,
            }
        );
        if case == "healthy" {
            assert_eq!(fs::read(&previous)?, b"old");
        } else {
            assert_eq!(fs::read(&live)?, b"old");
            if case == "reject" {
                assert!(!previous.exists());
            } else {
                replace(&live, &next, old, true)?;
                assert_eq!(fs::read(&live)?, b"old");
            }
        }
        fs::remove_dir_all(root)?;
    }
    Ok(())
}
