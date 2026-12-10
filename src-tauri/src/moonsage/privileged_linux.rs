// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。Linux 上要 root 的事（92，moonsage 仓库 docs/client/linux-desktop-方案.md E3）：
// `pkexec <moonsage> <参数…>`，参数是 argv、不经 shell（linux_privileged_args 出、先核过）。polkit 的两个动作（deb 带的
// /usr/share/polkit-1/actions/io.github.je00.moonsage.policy）都是 auth_admin，框里的话带这次要跑的整条命令。
// 不退到 sudo（App 没终端；上游 elevate() 退 sudo 那条在 Linux 上去掉了）。pkexec 自己清环境，起它时也不带 App 的环境变量。
// 测试包（moonsage-e2e）带 MOONSAGE_E2E_SUDO 起 App 时用 `sudo -n` 跑同一条（Lima 上没人点认证框），同 macOS。

use super::linux_privileged_args::{PKEXEC, linux_program, outcome_linux};
use super::privileged::{Action, Outcome, clean_command};
use super::tray_text::Text;

/// 弹认证、跑命令，等用户点完。带参数的先核，核不过不弹框。
pub fn run(action: &Action) -> Outcome {
    if let Err(e) = action.check() {
        return Outcome::Failed(e);
    }
    let args = match action.linux_args() {
        Ok(a) => a,
        Err(e) => return Outcome::Failed(e),
    };
    let program = linux_program(action);
    if !std::path::Path::new(program).is_file() {
        return Outcome::Failed(match action {
            Action::DesktopSetup { .. } => Text::with("moonsage.privileged.linux.noPackage", "program", program),
            _ => Text::with("moonsage.privileged.linux.notInstalled", "program", program),
        });
    }
    #[cfg(feature = "moonsage-e2e")]
    let mut cmd = if std::env::var_os("MOONSAGE_E2E_SUDO").is_some() {
        let mut c = clean_command("/usr/bin/sudo");
        c.arg("-n");
        c
    } else {
        clean_command(PKEXEC)
    };
    #[cfg(not(feature = "moonsage-e2e"))]
    let mut cmd = clean_command(PKEXEC);
    let output = cmd.arg(program).args(&args).output();
    if matches!(action, Action::DesktopSetup { .. }) {
        // 跑过（成没成都算）：设置块、向导下一次重新问 --check 和特权服务（审查低 6 的缓存）
        super::bundle::forget_linux_state();
    }
    match output {
        Ok(o) => outcome_linux(
            action,
            o.status.code(),
            &String::from_utf8_lossy(&o.stdout),
            &String::from_utf8_lossy(&o.stderr),
        ),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Outcome::Failed(Text::with("moonsage.privileged.linux.noPkexec", "program", PKEXEC))
        }
        Err(e) => Outcome::Failed(
            Text::with("moonsage.privileged.startFailed", "program", PKEXEC).and("error", e.to_string()),
        ),
    }
}
