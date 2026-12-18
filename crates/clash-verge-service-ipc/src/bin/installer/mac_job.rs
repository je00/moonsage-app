// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加
use super::*;
use std::os::unix::fs::OpenOptionsExt;
use std::time::{SystemTime, UNIX_EPOCH};

// Shared with the moonsaged installer. The recovery plist itself is the
// transaction marker, so no launch order dependency on either new binary.
const LOCK: &str = "/private/var/db/io.github.je00.moonsage.update.lock";
const JOB: &str = "io.github.je00.moonsage.update";
pub(super) const GUARD: &str = "/Library/LaunchDaemons/io.github.je00.moonsage.rollback.plist";

pub(super) fn lock(worker: bool) -> Result<File> {
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .mode(0o600)
        .custom_flags(platform_lib::O_NOFOLLOW)
        .open(LOCK)?;
    if worker {
        file.lock()?
    } else {
        file.try_lock().context("another layer is switching")?
    }
    Ok(file)
}

pub(super) fn available() -> Result<()> {
    ensure!(
        !Path::new(GUARD).try_exists()?,
        "previous switch needs recovery: {GUARD}"
    );
    let target = format!("system/{JOB}");
    let job = std::process::Command::new("/bin/launchctl")
        .args(["print", &target])
        .output()?;
    if job.status.success() {
        let state = String::from_utf8_lossy(&job.stdout);
        ensure!(exited(&state), "another update job is pending");
        run_command("/bin/launchctl", &["bootout", &target], false)?;
    } else {
        classify_launchd_service_probe(job.status.code(), &String::from_utf8_lossy(&job.stderr))?;
    }
    Ok(())
}

fn exited(job: &str) -> bool {
    // launchd also prints a last exit field for a pending first run.
    let mut fields = job.lines().filter_map(|line| line.trim().split_once(" = "));
    fields.clone().find(|(key, _)| *key == "state") == Some(("state", "not running"))
        && fields.any(|(key, value)| {
            matches!(key, "last exit code" | "last terminating signal") && !matches!(value, "" | "(never exited)")
        })
}

#[test]
fn only_retire_finished_jobs() {
    assert!(!exited("state = not running\nlast exit code = (never exited)"));
    assert!(!exited("state = running\nlast exit code = 0"));
    assert!(exited("state = not running\nlast exit code = 2"));
    assert!(exited("state = not running\nlast terminating signal = Killed: 9"));
}

fn plist(layout: &Layout, id: &str) -> String {
    let label = if id == "recover" {
        "io.github.je00.moonsage.rollback"
    } else {
        JOB
    };
    let dir = layout.dir.display();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>Label</key><string>{label}</string>
<key>ProgramArguments</key><array><string>{dir}/worker</string><string>--mac-job</string><string>{id}</string></array>
<key>RunAtLoad</key><true/>
<key>StandardOutPath</key><string>{dir}/update.log</string>
<key>StandardErrorPath</key><string>{dir}/update.log</string>
</dict></plist>
"#
    )
}

pub(super) fn arm(layout: &Layout) -> Result<()> {
    publish_unit_file(Path::new(GUARD), &plist(layout, "recover"))
}

pub(super) fn submit(layout: &Layout, plan: &Plan) -> Result<String> {
    let id = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos().to_string();
    let exe = layout.dir.join("worker");
    copy(&std::env::current_exe()?, &exe, 0o700)?;
    health::signature(&exe)?;
    let request = layout.dir.join(format!("pending-{id}"));
    let mut file = File::create(request)?;
    serde_json::to_writer(&mut file, plan)?;
    file.sync_all()?;
    let job = Path::new("/private/var/db/io.github.je00.moonsage.update.plist");
    publish_unit_file(job, &plist(layout, &id))?;
    let result = run_command("/bin/launchctl", &["bootstrap", "system", job.to_str().unwrap()], false);
    let _ = fs::remove_file(job);
    result?;
    Ok(id)
}

pub(super) fn worker(layout: &Layout, id: &str) -> Result<i32> {
    ensure!(
        std::env::current_exe()? == layout.dir.join("worker"),
        "unexpected worker executable"
    );
    let recover = id == "recover";
    if recover {
        ensure!(
            fs::read_to_string(GUARD)? == plist(layout, "recover"),
            "wrong recovery job"
        );
    } else {
        id.parse::<u128>()?;
        ensure!(!Path::new(GUARD).try_exists()?, "recovery already pending");
        // A second launch of this job cannot apply the same request again.
        fs::rename(
            layout.dir.join(format!("pending-{id}")),
            layout.dir.join("request.json"),
        )?;
    }
    let plan: Plan = serde_json::from_reader(File::open(layout.dir.join("request.json"))?)?;
    let result = rollout(
        recover,
        || plan.arm(layout),
        |restore, deadline| plan.switch(layout, restore, deadline),
        &mut std::io::stderr(),
    );
    if !recover {
        let path = layout.dir.join(format!("result-{id}"));
        fs::write(path, result.to_string())?;
    }
    Ok(result)
}

pub(super) fn wait(layout: &Layout, id: &str) -> Result<i32> {
    let path = layout.dir.join(format!("result-{id}"));
    let log = layout.dir.join("update.log");
    let deadline = Instant::now() + Duration::from_secs(60);
    while Instant::now() < deadline {
        if let Ok(text) = fs::read_to_string(&path)
            && let Ok(code) = text.parse::<i32>()
        {
            let _ = fs::remove_file(path);
            let note = match code {
                0 => "Update healthy",
                1 => "Preflight failed, installation unchanged",
                2 => "Update failed, previous version restored",
                _ => "Rollback failed, recovery job retained",
            };
            eprintln!("{note}. See {}", log.display());
            return Ok(code);
        }
        thread::sleep(Duration::from_millis(100));
    }
    eprintln!("No result from launchd, see {}", log.display());
    Ok(3)
}
