// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加
use super::*;
use std::process::{Command, Stdio};

// The daemon installer uses the same task name. Never replace an existing task.
fn task(verb: &str, args: &[&str]) -> Result<()> {
    let status = Command::new(shared::netsh_path()?.with_file_name("schtasks.exe"))
        .args([verb, "/TN", "MoonSage-ComponentUpdate"])
        .args(args)
        .stdin(Stdio::null())
        .status()?;
    ensure!(status.success(), "component update task {verb} failed: {status}");
    Ok(())
}

fn result(layout: &Layout, plan: &Plan) -> PathBuf {
    layout.dir.join(format!("result-{}", plan.submitter))
}

pub(super) fn submit(layout: &Layout, plan: &Plan, gate: ipc::ServiceRepairGate) -> Result<()> {
    let worker = layout.dir.join("update-worker.exe");
    publish_staged_binary(&stage_binary(&std::env::current_exe()?, &worker)?, &worker)?;
    let action = format!(
        "\"{}\" --component-worker",
        worker.to_str().context("invalid worker path")?
    );
    let done = result(layout, plan);
    remove_ordinary_file_if_exists(&done)?;
    let pending = layout.request().with_extension("tmp");
    remove_ordinary_file_if_exists(&pending)?;
    let mut f = File::create_new(&pending)?;
    f.write_all(&serde_json::to_vec(plan)?)?;
    f.sync_all()?;
    drop(f);
    task("/Create", &["/SC", "ONSTART", "/RU", "SYSTEM", "/TR", &action])?;
    publish_staged_binary(&pending, &layout.request())?;
    drop(gate);
    task("/Run", &[])?;
    let deadline = Instant::now() + Duration::from_secs(180);
    while !done.try_exists()? {
        ensure!(Instant::now() < deadline, "update still supervised by Task Scheduler");
        thread::sleep(Duration::from_millis(100));
    }
    let outcome = fs::read_to_string(&done)?;
    let _ = fs::remove_file(done);
    ensure!(
        outcome == "0",
        "{}",
        fs::read_to_string(layout.dir.join("upgrade.log"))?
    );
    Ok(())
}

pub(crate) fn worker() -> Result<()> {
    use windows_sys::Win32::System::SystemInformation::GetTickCount64;
    let _gate = enter_repair_gate()?;
    let layout = Layout::new()?;
    ensure!(std::env::current_exe()?.canonicalize()? == layout.dir.join("update-worker.exe").canonicalize()?);
    let recover = layout.marker().try_exists()?;
    if !recover
        && (!layout.request().try_exists()?
            || layout.request().metadata()?.modified()?.elapsed()?
                >= Duration::from_millis(unsafe { GetTickCount64() }))
    {
        remove_ordinary_file_if_exists(&layout.request())?;
        return task("/Delete", &["/F"]);
    }
    let file = if recover { layout.marker() } else { layout.request() };
    let plan: Plan = serde_json::from_reader(File::open(file)?)?;
    let mut log = Vec::new();
    let code = rollout(
        recover,
        || plan.arm(&layout),
        |restore, deadline| plan.switch(&layout, restore, deadline),
        &mut log,
    );
    if !layout.marker().try_exists()? {
        remove_ordinary_file_if_exists(&layout.request())?;
        for core in &plan.cores {
            if valid_core(&core.name) {
                let _ = fs::remove_file(layout.candidate(Path::new(&core.name)));
                if code == 0 && !plan.old_cores.iter().any(|c| c.name == core.name) {
                    allow_core_through_firewall(&layout.cores.join(&core.name));
                }
            }
        }
        task("/Delete", &["/F"])?;
    }
    fs::write(layout.dir.join("upgrade.log"), log)?;
    let done = result(&layout, &plan);
    fs::write(done.with_extension("tmp"), code.to_string())?;
    publish_staged_binary(&done.with_extension("tmp"), &done)?;
    ensure!(code == 0, "component switch failed");
    Ok(())
}
