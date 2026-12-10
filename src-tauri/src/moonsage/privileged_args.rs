// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。Windows 上提权命令的参数、路径核对、结果判定（Z9c，moonsage 仓库 Z9 方案 D9、Z9c C5、C6）：纯函数，
// 不分平台编、mac 上也测。从 privileged.rs 挪出来（Z9c 第一轮审查低 7：方案 C14，新代码放新文件，不往已登记的大文件里加）；
// privileged.rs 照旧 pub use check_win_path、outcome_win。

use super::privileged::{Action, KS_PAUSE_MINUTES, Ks, KsProto, Outcome, Pin};
use super::tray_text::Text;

/// Windows（Z9c，方案 D9）：盘符开头的绝对路径（C:\…），不许 \\?\、\\.\、UNC（\\服务器\…）、正斜杠、引号、
/// 控制字符、通配符、..。不经 shell，参数照 Windows 的规则加引号交给 moonsage.exe（privileged_win::quote）；中文用户名的
/// 下载目录照用。
#[cfg_attr(not(windows), allow(dead_code))] // 只有 Windows 调；纯函数，mac 上也测
pub fn check_win_path(s: &str) -> Result<(), Text> {
    let b = s.as_bytes();
    let ok = b.len() >= 4
        && s.chars().count() <= 260
        && b[0].is_ascii_alphabetic()
        && b[1] == b':'
        && b[2] == b'\\'
        && !s.chars().any(|c| c.is_control() || "\"/*?<>|".contains(c))
        && !s[2..].contains(':')
        && !s.split('\\').any(|seg| seg == ".." || seg == ".");
    if ok {
        Ok(())
    } else {
        Err(Text::plain("moonsage.privileged.check.winPath"))
    }
}

impl Action {
    /// Windows 上交给 moonsage.exe 的参数（Z9c，方案 D9）：和 shell_command_with 拼的是同一组子命令、同样核过的值，不经
    /// shell（privileged_win 照 Windows 的规则加引号）。装 App 带的 moonsaged 在 Windows 上归安装包（C1），这里拒。
    #[cfg_attr(not(windows), allow(dead_code))] // 只有 Windows 调；纯函数，mac 上也测
    pub fn win_args(&self) -> Result<Vec<String>, Text> {
        let s = |x: &str| x.to_owned();
        Ok(match self {
            Self::Path(Pin::Auto) => vec![s("path"), s("auto")],
            Self::Path(Pin::Udp) => vec![s("path"), s("udp")],
            Self::Path(Pin::Tcp) => vec![s("path"), s("tcp")],
            Self::Link { up } => vec![s("link"), s(if *up { "up" } else { "down" })],
            Self::Doctor => vec![s("doctor")],
            Self::Home { yes } => vec![s("home"), s(if *yes { "yes" } else { "no" })],
            Self::EnrollStart {
                name,
                front,
                panel,
                test_ca,
            } => {
                let mut v = vec![s("enroll"), s("--name"), name.clone()];
                if let Some(f) = front {
                    v.extend([s("--front"), f.clone()]);
                } else {
                    v.push(s("--offline"));
                }
                if !panel.is_empty() {
                    v.extend([s("--panel"), panel.clone()]);
                }
                if let Some(c) = test_ca {
                    v.extend([s("--test-ca-file"), c.clone()]);
                }
                v.push(s("--no-wait"));
                v
            }
            Self::EnrollNew => vec![s("enroll"), s("--new"), s("--no-wait")],
            Self::EnrollCancel => vec![s("enroll"), s("cancel")],
            Self::ProfileImport { file, enrollment } => {
                if *enrollment {
                    vec![s("enroll"), s("--profile"), file.clone()]
                } else {
                    vec![s("profile"), s("import"), file.clone()]
                }
            }
            Self::InstallBundle { .. } => {
                return Err(super::bundle::WINDOWS_INSTALLER_HINT);
            }
            Self::DesktopSetup { .. } => return Err(Text::plain("moonsage.privileged.desktopSetupLinuxOnly")),
            Self::Import {
                main_conf,
                link_file,
                test_ca,
            } => {
                let prefix = main_conf.strip_suffix("-main.conf").unwrap_or(main_conf);
                let mut v = vec![s("import"), s("--from"), s(prefix), s("--link-file"), link_file.clone()];
                if let Some(c) = test_ca {
                    v.extend([s("--test-ca-file"), c.clone()]);
                }
                v
            }
            Self::Killswitch(ks) => match ks {
                Ks::On => vec![s("killswitch"), s("on")],
                Ks::Off => vec![s("killswitch"), s("off")],
                Ks::Pause => vec![s("killswitch"), s("pause"), KS_PAUSE_MINUTES.to_string()],
                Ks::AllowAdd(a) | Ks::AllowDel(a) => {
                    let verb = if matches!(ks, Ks::AllowAdd(_)) { "add" } else { "del" };
                    let port = match a.proto {
                        KsProto::Tcp => a.port.to_string(),
                        KsProto::Udp => format!("{}/udp", a.port),
                    };
                    vec![s("killswitch"), s("allow"), s(verb), a.domain.clone(), port]
                }
            },
        })
    }
}

/// 退出码 0、要看输出、却读不到回话时显示的话。
pub const NO_REPLY_DONE: Text = Text::plain("moonsage.privileged.win.noReplyDone");

/// Windows：UAC 起的 moonsage.exe 跑完，按退出码和回话文件判结果（Z9c C5、C6）。cancelled 是用户在 UAC 框上点了「否」
/// （ShellExecuteExW 回 1223）；reply 是回话文件的内容，读不到（换了账户提权）是 None。
#[cfg_attr(not(windows), allow(dead_code))] // 只有 Windows 调；纯函数，mac 上也测
pub fn outcome_win(action: &Action, cancelled: bool, code: u32, reply: Option<&str>) -> Outcome {
    if cancelled {
        return Outcome::Cancelled;
    }
    let reply = reply.map(str::trim_end);
    if code == 0 {
        return Outcome::Done(match reply {
            _ if !action.keeps_output() => String::new(),
            Some(r) => r.to_owned(),
            // 换了别的管理员账户提权：做成了，但回话只给提权的那个账户读（Z9c 第一轮审查低 4：原来给一份空报告、不说为什么）
            None => NO_REPLY_DONE.render(),
        });
    }
    Outcome::Failed(match reply.map(str::trim).filter(|r| !r.is_empty()) {
        Some(r) => Text::raw(r),
        None => Text::with("moonsage.privileged.win.exitNoReply", "code", code.to_string()),
    })
}

/// Windows 那半的离线题（Z9c WA2）：不分平台，mac 上也跑。
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::super::privileged::*;
    use super::*;
    use crate::moonsage::tray_text::tests::render_in;

    #[test]
    fn win_args_exact() {
        let a = Action::EnrollStart {
            name: "desk-1".into(),
            front: Some("door.example.com:8443".into()),
            panel: "http://10.20.0.1:9080".into(),
            test_ca: Some(r"C:\Users\张三\Downloads\ca.pem".into()),
        };
        assert_eq!(
            a.win_args().unwrap(),
            [
                "enroll",
                "--name",
                "desk-1",
                "--front",
                "door.example.com:8443",
                "--panel",
                "http://10.20.0.1:9080",
                "--test-ca-file",
                r"C:\Users\张三\Downloads\ca.pem",
                "--no-wait"
            ]
        );
        let i = Action::Import {
            main_conf: r"C:\Users\a\Downloads\sk-awg-main.conf".into(),
            link_file: r"C:\Users\a\AppData\Local\Temp\link.txt".into(),
            test_ca: None,
        };
        assert_eq!(
            i.win_args().unwrap(),
            [
                "import",
                "--from",
                r"C:\Users\a\Downloads\sk-awg",
                "--link-file",
                r"C:\Users\a\AppData\Local\Temp\link.txt"
            ]
        );
        let k = Action::Killswitch(Ks::AllowAdd(KsAllow {
            domain: "www.example.com".into(),
            port: 53,
            proto: KsProto::Udp,
        }));
        assert_eq!(
            k.win_args().unwrap(),
            ["killswitch", "allow", "add", "www.example.com", "53/udp"]
        );
        assert_eq!(
            Action::Killswitch(Ks::Pause).win_args().unwrap(),
            ["killswitch", "pause", "5"]
        );
        assert_eq!(Action::Path(Pin::Tcp).win_args().unwrap(), ["path", "tcp"]);
        assert_eq!(
            Action::InstallBundle {
                sums_sha256: "0".repeat(64)
            }
            .win_args()
            .unwrap_err(),
            super::super::bundle::WINDOWS_INSTALLER_HINT
        );
    }

    #[test]
    fn win_paths() {
        for ok in [
            r"C:\Users\a\Downloads\sk-awg-main.conf",
            r"D:\下载\家里 1-main.conf",
            r"C:\Users\张三\AppData\Local\Temp\link.txt",
        ] {
            assert_eq!(check_win_path(ok), Ok(()), "{ok}");
        }
        for bad in [
            "",
            "C:",
            r"\\server\share\a-main.conf",
            r"\\?\C:\a-main.conf",
            r"\\.\pipe\x",
            "C:/Users/a-main.conf",
            r"C:\a\..\Windows\x",
            r#"C:\a"b"#,
            r"C:\a*b",
            "C:\\a\nb",
            r"relative\a-main.conf",
            r"C:\a:stream",
        ] {
            assert!(check_win_path(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn win_outcomes() {
        let doctor = Action::Doctor;
        assert_eq!(outcome_win(&doctor, true, 0, None), Outcome::Cancelled);
        assert_eq!(
            outcome_win(&doctor, false, 0, Some("报告\n")),
            Outcome::Done("报告".into())
        );
        let enroll = Action::EnrollNew;
        assert_eq!(
            outcome_win(&enroll, false, 0, Some("登记码 123")),
            Outcome::Done(String::new())
        );
        assert_eq!(
            outcome_win(&enroll, false, 1, Some("moonsage enroll：还没装\n")),
            Outcome::Failed(Text::raw("moonsage enroll：还没装"))
        );
        // 审查低 4：做成了但读不到回话（换了账户提权）：要说清，不给空报告；登记、导入本来就不带输出，照旧空
        // 那句照 App 的语言翻，测试不碰全进程的语言：中英哪份都算（别的语言回英文）
        let Outcome::Done(m) = outcome_win(&doctor, false, 0, None) else {
            panic!("退 0 要算做完了")
        };
        assert!(
            ["zh", "en"].iter().any(|lang| m == render_in(lang, &NO_REPLY_DONE)),
            "{m}"
        );
        assert_eq!(outcome_win(&enroll, false, 0, None), Outcome::Done(String::new()));
        match outcome_win(&doctor, false, 2, None) {
            Outcome::Failed(m) => {
                let m = render_in("zh", &m);
                assert!(m.contains("退出码 2") && m.contains("别的管理员账户"), "{m}");
            }
            o => panic!("{o:?}"),
        }
    }
}
