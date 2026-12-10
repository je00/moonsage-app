// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。Linux 上提权命令的参数、跑哪个程序、结果判定（92，moonsage 仓库 docs/client/linux-desktop-方案.md
// E3）：纯函数，不分平台编、mac 上也测。真跑在 privileged_linux.rs（pkexec，参数是 argv、不经 shell，同 Windows 的 win_args）。
//
// - desktop-setup 跑 deb 里那份 moonsage（`/usr/lib/MoonSage/resources/moonsage/moonsage`，polkit 动作 io.github.je00.moonsage.setup）：
//   向导那一次 /usr/local/bin/moonsage 还没有，或是旧版（0.6.0 没有 desktop-setup）。别的一律
//   `/usr/local/bin/moonsage`（动作 io.github.je00.moonsage.run）。
// - pkexec 把被授权程序的退出码原样交回：126 是认证框上点了取消，127 是没认证代理或认证失败（moonsage 自己不用这两个，
//   moonsage 仓库 A13 钉着）；desktop-setup 的 3 是「第 2–6 步都做完了，只差批准」，不算失败。
#![cfg_attr(not(target_os = "linux"), allow(dead_code))] // 只有 Linux 调；纯函数，mac 上也测

use super::privileged::{Action, Outcome};
use super::tray_text::Text;

/// deb 里那份 moonsage：向导的 desktop-setup、不提权的 desktop-setup --check 都跑它。
pub const PKG_MOONSAGE: &str = "/usr/lib/MoonSage/resources/moonsage/moonsage";
/// 装好以后的 moonsage（安装脚本放的位置，同 macOS）。
pub const INSTALLED_MOONSAGE: &str = "/usr/local/bin/moonsage";
/// 装好的 moonsaged（安装脚本放的位置）；以用户身份跑它的 -version 读版本。
pub const INSTALLED_DAEMON: &str = "/usr/local/sbin/moonsaged";
/// pkexec 的位置（Ubuntu 24.04 上是单独的 pkexec 包，deb 的 Depends 带它）。
pub const PKEXEC: &str = "/usr/bin/pkexec";
/// deb 里的特权服务程序、上网内核（审查中 1：App 拿它们的 sha256 和特权服务装着的比）。
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub const DEB_SERVICE: &str = "/usr/bin/moonsage-service";
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub const DEB_CORE: &str = "/usr/bin/moonsage-mihomo";
/// desktop-setup 的「只差批准」（moonsage 仓库 setup.DesktopSetup 的退出码 3）。
pub const SETUP_PENDING: i32 = 3;

/// 这件事在 Linux 上跑哪个程序。
pub const fn linux_program(action: &Action) -> &'static str {
    match action {
        Action::DesktopSetup { .. } => PKG_MOONSAGE,
        _ => INSTALLED_MOONSAGE,
    }
}

impl Action {
    /// Linux 上交给 pkexec 的参数（程序后面那几个）：和 win_args 同一组子命令、同样核过的值，不经 shell。
    /// 导入面板下载的配置、装 App 带的 moonsaged 在 Linux 的 App 里不用（方案 E3：链接不收；装和升级归 desktop-setup），拒。
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))] // 只有 Linux 调；纯函数，mac 上也测
    pub fn linux_args(&self) -> Result<Vec<String>, Text> {
        match self {
            Self::DesktopSetup {
                front,
                name,
                panel,
                offline,
            } => {
                let mut v = vec!["desktop-setup".to_owned()];
                if let Some(f) = front {
                    v.extend(["--front".to_owned(), f.clone()]);
                }
                if let Some(n) = name {
                    v.extend(["--name".to_owned(), n.clone()]);
                }
                if let Some(p) = panel {
                    v.extend(["--panel".to_owned(), p.clone()]);
                }
                if *offline {
                    v.push("--offline".to_owned());
                }
                Ok(v)
            }
            Self::Import { .. } => Err(Text::plain("moonsage.privileged.linux.import")),
            Self::InstallBundle { .. } => Err(Text::plain("moonsage.privileged.linux.installBundle")),
            _ => self.win_args(),
        }
    }
}

/// pkexec 跑完，按退出码判结果。code 是 None：被信号打断。
#[cfg_attr(not(target_os = "linux"), allow(dead_code))] // 只有 Linux 调；纯函数，mac 上也测
pub fn outcome_linux(action: &Action, code: Option<i32>, stdout: &str, stderr: &str) -> Outcome {
    let setup = matches!(action, Action::DesktopSetup { .. });
    match code {
        Some(0) => Outcome::Done(if action.keeps_output() {
            stdout.to_owned()
        } else {
            String::new()
        }),
        Some(SETUP_PENDING) if setup => Outcome::Done(stdout.to_owned()),
        Some(126) => Outcome::Cancelled,
        Some(127) => Outcome::Failed(Text::with(
            "moonsage.privileged.linux.notAuthorized",
            "command",
            terminal_line(action),
        )),
        None => Outcome::Failed(Text::plain("moonsage.privileged.signal")),
        Some(c) => {
            let text = [stdout, stderr]
                .into_iter()
                .map(str::trim)
                .find(|t| !t.is_empty())
                .map(str::to_owned);
            Outcome::Failed(text.map_or_else(
                || Text::with("moonsage.privileged.exitCode", "code", c.to_string()),
                Text::raw,
            ))
        }
    }
}

/// 给用户抄到终端里的那条（程序加参数；参数都是核过白名单的，不含空格、引号）。
fn terminal_line(action: &Action) -> String {
    let mut line = linux_program(action).to_owned();
    for a in action.linux_args().unwrap_or_default() {
        line.push(' ');
        line.push_str(&a);
    }
    line
}

/// Linux 那半的离线题（92 B3 的离线部分）：不分平台，mac 上也跑。
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::super::privileged::*;
    use super::*;
    use crate::moonsage::tray_text::tests::render_in;

    fn setup(front: Option<&str>, name: Option<&str>) -> Action {
        Action::DesktopSetup {
            front: front.map(Into::into),
            name: name.map(Into::into),
            panel: None,
            offline: false,
        }
    }

    // E3：desktop-setup 跑 deb 里那份，别的跑装好的 /usr/local/bin/moonsage（polkit 的两个动作各注一个路径）
    #[test]
    fn program_per_action() {
        assert_eq!(linux_program(&setup(None, None)), PKG_MOONSAGE);
        assert_eq!(
            linux_program(&setup(Some("door.example.com"), Some("laptop"))),
            PKG_MOONSAGE
        );
        for a in [
            Action::Doctor,
            Action::Path(Pin::Udp),
            Action::Killswitch(Ks::Off),
            Action::EnrollNew,
            Action::EnrollCancel,
        ] {
            assert_eq!(linux_program(&a), INSTALLED_MOONSAGE, "{a:?}");
        }
    }

    // E3「desktop-setup 的接口」：参数只有 --front、--name；不带就是升级已装的
    #[test]
    fn desktop_setup_args_exact() {
        assert_eq!(setup(None, None).linux_args().unwrap(), ["desktop-setup"]);
        assert_eq!(
            setup(Some("door.example.com:8443"), Some("laptop-1"))
                .linux_args()
                .unwrap(),
            [
                "desktop-setup",
                "--front",
                "door.example.com:8443",
                "--name",
                "laptop-1"
            ]
        );
        assert_eq!(
            setup(Some("door.example.com"), None).linux_args().unwrap(),
            ["desktop-setup", "--front", "door.example.com"]
        );
        // 值照白名单核（同 enroll）：核不过不弹认证
        assert!(setup(Some("door.example.com/x"), None).check().is_err());
        assert!(setup(Some("door.example.com"), Some("a b")).check().is_err());
        assert!(setup(Some("$(id)"), None).check().is_err());
        assert_eq!(setup(Some("door.example.com"), Some("laptop")).check(), Ok(()));
    }

    // 别的几样和 Windows 的 win_args 同一组子命令
    #[test]
    fn same_subcommands_as_windows() {
        let k = Action::Killswitch(Ks::AllowAdd(KsAllow {
            domain: "www.example.com".into(),
            port: 53,
            proto: KsProto::Udp,
        }));
        for a in [
            Action::Path(Pin::Auto),
            Action::Link { up: true },
            Action::Doctor,
            Action::Home { yes: false },
            Action::EnrollNew,
            Action::EnrollCancel,
            Action::Killswitch(Ks::On),
            Action::Killswitch(Ks::Off),
            Action::Killswitch(Ks::Pause),
            k,
        ] {
            assert_eq!(a.linux_args().unwrap(), a.win_args().unwrap(), "{a:?}");
        }
        assert_eq!(
            Action::Killswitch(Ks::Pause).linux_args().unwrap(),
            ["killswitch", "pause", "5"]
        );
    }

    // E3：链接不收（新设备只走登记）；装和升级归 desktop-setup
    #[test]
    fn refused_on_linux() {
        let i = Action::Import {
            main_conf: "/home/alice/Downloads/tp-main.conf".into(),
            link_file: "/tmp/moonsage-link-1/link".into(),
            test_ca: None,
        };
        assert!(render_in("zh", &i.linux_args().unwrap_err()).contains("sudo moonsage import"));
        let b = Action::InstallBundle {
            sums_sha256: "0".repeat(64),
        };
        assert!(b.linux_args().is_err());
    }

    // E3：pkexec 的退出码。126 取消，127 没代理或认证失败（给终端里 sudo 的那条），desktop-setup 的 3 是做完了只差批准
    #[test]
    fn outcomes() {
        let s = setup(None, None);
        assert_eq!(
            outcome_linux(&s, Some(0), "都装好了\n", ""),
            Outcome::Done("都装好了\n".into())
        );
        assert_eq!(
            outcome_linux(&s, Some(SETUP_PENDING), "都装好了，只差批准\n", ""),
            Outcome::Done("都装好了，只差批准\n".into())
        );
        assert_eq!(
            outcome_linux(
                &s,
                Some(126),
                "",
                "Error executing command as another user: Request dismissed\n"
            ),
            Outcome::Cancelled
        );
        let Outcome::Failed(m) = outcome_linux(
            &s,
            Some(127),
            "",
            "Error executing command as another user: Not authorized\n",
        ) else {
            panic!("127 要算失败")
        };
        let m = render_in("zh", &m);
        assert!(m.contains("认证代理"), "{m}");
        assert!(
            m.contains("sudo /usr/lib/MoonSage/resources/moonsage/moonsage desktop-setup"),
            "{m}"
        );
        let Outcome::Failed(m) = outcome_linux(&Action::Killswitch(Ks::On), Some(127), "", "") else {
            panic!()
        };
        let m = render_in("zh", &m);
        assert!(m.contains("sudo /usr/local/bin/moonsage killswitch on"), "{m}");
        // desktop-setup 失败时第一行说是哪步，原样给用户看
        assert_eq!(
            outcome_linux(
                &s,
                Some(1),
                "moonsage desktop-setup：第 5 步（装特权服务）失败：exit status 1 坏了\n桌面用户 uid 1000\n",
                ""
            ),
            Outcome::Failed(Text::raw(
                "moonsage desktop-setup：第 5 步（装特权服务）失败：exit status 1 坏了\n桌面用户 uid 1000"
            ))
        );
        // 3 只对 desktop-setup 算成：别的命令退 3 是失败
        assert!(matches!(
            outcome_linux(&Action::Doctor, Some(3), "", "x\n"),
            Outcome::Failed(_)
        ));
        // 没输出的失败：报退出码
        let Outcome::Failed(m) = outcome_linux(&Action::Doctor, Some(1), "", "") else {
            panic!()
        };
        let m = render_in("zh", &m);
        assert!(m.contains('1'), "{m}");
        // 被信号打断
        assert!(matches!(
            outcome_linux(&Action::Doctor, None, "", ""),
            Outcome::Failed(_)
        ));
        // 登记的输出不带回 App（同 macOS）
        assert_eq!(
            outcome_linux(&Action::EnrollNew, Some(0), "登记码：x\n", ""),
            Outcome::Done(String::new())
        );
    }
}
