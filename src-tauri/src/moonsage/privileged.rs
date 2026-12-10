// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。要 root 的事：钉线路、连接/断开、诊断、登记、导入。App 弹系统的管理员认证（macOS：osascript；
// Windows：UAC，Z9c，在 privileged_win.rs），跑 moonsage 命令。
// 拼命令只在这里。不带参数的几样只从枚举拼（主线 11-17）；登记、导入、断网保护的手写例外带用户填的东西（Z8e，主线 11-17
// 决定 2；Z8h）：每个值先按白名单字符集核（核不过就拒，不转义硬塞），再用单引号包住；订阅链接不进命令行，走 0600 临时文件。

use super::tray_text::Text;
use serde::{Deserialize, Serialize};
#[cfg(target_os = "macos")]
use std::os::unix::fs::MetadataExt as _;

#[cfg(windows)] // 只有 Windows 调（check_path、privileged_win）
pub use super::privileged_args::{check_win_path, outcome_win};

/// moonsage 命令装在哪（Z8a 定的路径）。
#[cfg(target_os = "macos")]
pub const MOONSAGE_BIN: &str = "/usr/local/libexec/moonsage/moonsage";
#[cfg(target_os = "linux")]
pub const MOONSAGE_BIN: &str = "/usr/local/bin/moonsage";

/// moonsage 命令装在哪：macOS 是 MOONSAGE_BIN，Windows 是 %ProgramFiles%\MoonSage\service\moonsage.exe（Z9a 定的位置）。
pub fn moonsage_bin() -> std::path::PathBuf {
    #[cfg(unix)]
    return MOONSAGE_BIN.into();
    #[cfg(windows)]
    return super::privileged_win::service_dir().join("moonsage.exe");
}

#[cfg(target_os = "macos")]
pub(super) fn trusted_macos_program(path: &std::path::Path) -> bool {
    if !path.is_absolute() {
        return false;
    }
    let mut entry = std::path::PathBuf::new();
    path.components().all(|part| {
        entry.push(part);
        std::fs::symlink_metadata(&entry).is_ok_and(|m| {
            let right_type = if entry == path { m.is_file() } else { m.is_dir() };
            right_type && m.uid() == 0 && m.mode() & 0o022 == 0
        }) && std::process::Command::new("/bin/ls")
            .env_clear()
            .env("LC_ALL", "C")
            .arg("-lde")
            .arg(&entry)
            .output()
            .is_ok_and(|out| {
                // With -e, ls appends one line per extended access control entry.
                out.status.success()
                    && out
                        .stdout
                        .strip_suffix(b"\n")
                        .is_some_and(|line| !line.contains(&b'\n'))
            })
    })
}

/// 线路：自动、只用 UDP、只用 TCP。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum Pin {
    Auto,
    Udp,
    Tcp,
}

/// 断网保护的手写例外走哪种协议。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum KsProto {
    Tcp,
    Udp,
}

/// 一条手写的直连例外（Z8h）：域名或 IPv4、端口、协议。
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, specta::Type)]
pub struct KsAllow {
    pub domain: String,
    pub port: u16,
    pub proto: KsProto,
}

/// App 的「临时直连」按钮只给 5 分钟（设计 6.4；方案 D7 允许 1–120，App 不收别的数）。
pub const KS_PAUSE_MINUTES: u8 = 5;

/// 断网保护要 root 的几样（Z8b 方案第六节：sudo moonsage killswitch …）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ks {
    On,
    Off,
    /// 临时直连 KS_PAUSE_MINUTES 分钟
    Pause,
    AllowAdd(KsAllow),
    AllowDel(KsAllow),
}

/// 要 root 的一件事。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Path(Pin),
    Link {
        up: bool,
    },
    Doctor,
    /// 回答「这是家里的网络吗？」（Z8d）：moonsage home 自己带上它这时看到的网关 MAC
    Home {
        yes: bool,
    },
    /// 登记这台（Z8e）：生成钥匙、装成待登记的服务，不等批准（App 自己问控制口）。Linux 上登记走 DesktopSetup（92）
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    EnrollStart {
        name: String,
        front: Option<String>,
        panel: String,
        /// 只给测试包：前门是自签证书时只信这张 CA（正式包里一直是 None）
        test_ca: Option<String>,
    },
    /// 作废手上的登记码，换新钥匙、新令牌
    EnrollNew,
    /// 撤销还没批准的登记
    EnrollCancel,
    ProfileImport {
        file: String,
        enrollment: bool,
    },
    /// 装或升级 App 带的 moonsaged（Z8g）：拷进 root 的临时目录、对着编进 App 的摘要核过，再跑安装脚本 --no-setup
    #[cfg_attr(target_os = "linux", allow(dead_code))] // Linux 上装、升级走 DesktopSetup（92）
    InstallBundle {
        /// 包里 SHA256SUMS 的 sha256（bundle::bundled() 的，64 位小写十六进制）
        sums_sha256: String,
    },
    /// 导入面板下载的配置（Z8a 的 import）：选的是 *-main.conf，旁边要有 *-backup1.conf；订阅链接在 link_file 里
    Import {
        main_conf: String,
        link_file: String,
        test_ca: Option<String>,
    },
    /// 断网保护：开、关、临时直连、加删手写例外（Z8h）
    Killswitch(Ks),
    /// Linux 电脑版向导那一次（92，moonsage 仓库 linux-desktop-方案.md E3）：deb 里那份 moonsage desktop-setup，装特权服务、
    /// 装或升级 moonsaged、新设备登记、写 desktop.json 和开机单元。新设备要 front（同 enroll）；装过的不带参数。
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    DesktopSetup {
        front: Option<String>,
        name: Option<String>,
        panel: Option<String>,
        offline: bool,
    },
}

/// 要 root 的命令只用这几个系统目录。
#[cfg(unix)]
pub const SAFE_PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin";

/// root 那边的第二层：先用它清掉环境变量再跑（独立审查中 1）。macOS 的 /bin/sh 是 bash 3.2，会从环境变量导入
/// `BASH_FUNC_test%%` 这类函数、先于内建命令；用户权限的程序能 `launchctl setenv` 塞进来，等用户点「安装」。
/// 绝对路径的命令不查函数，所以这一句本身不会被顶掉。
#[cfg(target_os = "macos")]
pub const CLEAN_ENV: &str = "/usr/bin/env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin";

/// 第一层：起 osascript（或测试包里的 sudo）时不带 App 继承来的环境变量，只给定死的 PATH、LANG（独立审查中 1）。
/// App 里要 root 的几处（这里、core/service.rs 卸特权服务）都从这里起。
#[cfg(unix)]
pub fn clean_command(program: &str) -> std::process::Command {
    let mut c = std::process::Command::new(program);
    c.env_clear().env("PATH", SAFE_PATH).env("LANG", "en_US.UTF-8");
    c
}

/// 给 osascript -e 的那句。命令里只有核过白名单的字样（没有双引号、反斜杠），放进 AppleScript 字符串不用转义；
/// 不改换行，诊断报告要原样。
#[cfg(target_os = "macos")]
pub fn applescript(shell: &str, admin: bool) -> String {
    let admin = if admin { " with administrator privileges" } else { "" };
    format!("do shell script \"{shell}\"{admin} without altering line endings")
}

/// 跑的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// 跑完了，输出照原样
    Done(String),
    /// 用户在认证框上点了取消：不算错，回到原来的选择
    Cancelled,
    /// 跑了但失败了：给人看的那句（moonsage 自己报的照原文）
    Failed(Text),
}

/// 设备名：同服务端的节点名规则（字母数字开头，字母、数字、点、下划线、连字符，最多 64 个字）。
pub fn check_name(s: &str) -> Result<(), Text> {
    let ok = !s.is_empty()
        && s.len() <= 64
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.' || b == b'-');
    if ok {
        Ok(())
    } else {
        Err(Text::plain("moonsage.privileged.check.name"))
    }
}

fn host_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 253
        && s.split('.').all(|l| {
            let b = l.as_bytes();
            !b.is_empty()
                && b.len() <= 63
                && b.iter()
                    .all(|&c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
                && b[0] != b'-'
                && b[b.len() - 1] != b'-'
        })
}

fn host_port_ok(s: &str) -> bool {
    match s.split_once(':') {
        None => host_ok(s),
        Some((h, p)) => {
            host_ok(h)
                && !p.is_empty()
                && p.len() <= 5
                && p.bytes().all(|b| b.is_ascii_digit())
                && !p.starts_with('0')
                && p.parse::<u32>().is_ok_and(|n| n <= 65535)
        }
    }
}

/// 前门：主机名[:端口]（小写字母、数字、点、连字符）。
pub fn check_front(s: &str) -> Result<(), Text> {
    if host_port_ok(s) {
        Ok(())
    } else {
        Err(Text::plain("moonsage.privileged.check.front"))
    }
}

/// 面板地址：只认 http(s)://主机[:端口]，后面最多一个 /。
pub fn check_panel(s: &str) -> Result<(), Text> {
    if s.is_empty() {
        return Ok(());
    }
    let rest = s.strip_prefix("http://").or_else(|| s.strip_prefix("https://"));
    match rest {
        Some(r) if host_port_ok(r.strip_suffix('/').unwrap_or(r)) => Ok(()),
        _ => Err(Text::plain("moonsage.privileged.check.panel")),
    }
}

/// 路径（这台机器上的写法）：macOS 照 check_unix_path，Windows 照 check_win_path。
pub fn check_path(s: &str) -> Result<(), Text> {
    #[cfg(unix)]
    return check_unix_path(s);
    #[cfg(windows)]
    return check_win_path(s);
}

/// macOS：绝对路径，只有字母、数字、空格和 _ . / + -，没有 ..（不含引号、换行、反斜杠：主线 11-17 决定 2）。
/// 也不许 `//`、`.` 段：moonsage 那边读链接文件时路径要是规整过的，不然拒（Z9e 复看 N6，两边说法一致）。
#[cfg_attr(not(unix), allow(dead_code))] // 只有 macOS 调；纯函数，Windows 上也测
pub fn check_unix_path(s: &str) -> Result<(), Text> {
    let ok = s.starts_with('/')
        && s.len() <= 1024
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b" _./+-".contains(&b))
        && !s.contains("//")
        && !s.split('/').skip(1).any(|seg| seg == ".." || seg == ".");
    if ok {
        Ok(())
    } else {
        Err(Text::plain("moonsage.privileged.check.unixPath"))
    }
}

/// 手写例外的地址：主机名（同前门，小写字母、数字、点、连字符）或 IPv4（Z8h）。是不是公网地址由 moonsaged 核。
pub fn check_ks_domain(s: &str) -> Result<(), Text> {
    if host_ok(s) {
        Ok(())
    } else {
        Err(Text::plain("moonsage.privileged.check.ksDomain"))
    }
}

/// 单引号包住（值已经核过，里面没有单引号）。
#[cfg(target_os = "macos")]
fn q(s: &str) -> String {
    format!("'{s}'")
}

impl Action {
    /// 跑之前核一遍：带用户参数的，每个值按白名单核；核不过就拒，不转义。
    pub fn check(&self) -> Result<(), Text> {
        match self {
            Self::EnrollStart {
                name,
                front,
                panel,
                test_ca,
            } => {
                check_name(name)?;
                front.as_deref().map_or(Ok(()), check_front)?;
                check_panel(panel)?;
                test_ca.as_deref().map_or(Ok(()), check_path)
            }
            Self::ProfileImport { file, .. } => {
                #[cfg(windows)]
                return check_win_path(file);
                #[cfg(unix)]
                {
                    // Preserve international filenames without widening the shell metacharacter allowlist.
                    let path_shape: String = file
                        .chars()
                        .map(|c| if !c.is_ascii() && c.is_alphanumeric() { 'x' } else { c })
                        .collect();
                    check_unix_path(&path_shape)
                }
            }
            Self::Import {
                main_conf,
                link_file,
                test_ca,
            } => {
                check_path(main_conf)?;
                if !main_conf.ends_with("-main.conf") || main_conf.len() <= "-main.conf".len() + 1 {
                    return Err(Text::plain("moonsage.privileged.check.mainConf"));
                }
                check_path(link_file)?;
                test_ca.as_deref().map_or(Ok(()), check_path)
            }
            Self::InstallBundle { sums_sha256 } => {
                if sums_sha256.len() == 64
                    && sums_sha256
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                {
                    Ok(())
                } else {
                    Err(Text::plain("moonsage.privileged.check.digest"))
                }
            }
            Self::DesktopSetup {
                front,
                name,
                panel,
                offline,
            } => {
                if *offline && front.is_some() {
                    return Err(Text::plain("moonsage.privileged.check.front"));
                }
                front.as_deref().map_or(Ok(()), check_front)?;
                panel.as_deref().map_or(Ok(()), check_panel)?;
                name.as_deref().map_or(Ok(()), check_name)
            }
            Self::Killswitch(Ks::AllowAdd(a) | Ks::AllowDel(a)) => {
                check_ks_domain(&a.domain)?;
                if a.port == 0 {
                    return Err(Text::plain("moonsage.privileged.check.port"));
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// 在 root 下跑的那条命令（测试逐字对它；真跑走 osascript_args）。
    #[cfg(all(test, target_os = "macos"))]
    pub fn shell_command(&self) -> String {
        self.shell_command_with(MOONSAGE_BIN)
    }

    /// 同 shell_command，命令换成 bin（测试里换成打印参数的脚本）。
    #[cfg(target_os = "macos")]
    pub fn shell_command_with(&self, bin: &str) -> String {
        // 装、升级 App 带的 moonsaged：不是 moonsage 的子命令，是 bundle 拼的那一段（Z8g 第一节 7）
        if let Self::InstallBundle { sums_sha256 } = self {
            return super::bundle::install_command(super::bundle::PKG_DIR, super::bundle::STAGE_PARENT, sums_sha256);
        }
        let args: String = match self {
            Self::Path(Pin::Auto) => "path auto".into(),
            Self::Path(Pin::Udp) => "path udp".into(),
            Self::Path(Pin::Tcp) => "path tcp".into(),
            Self::Link { up: true } => "link up".into(),
            Self::Link { up: false } => "link down".into(),
            Self::Doctor => "doctor".into(),
            Self::Home { yes: true } => "home yes".into(),
            Self::Home { yes: false } => "home no".into(),
            Self::EnrollStart {
                name,
                front,
                panel,
                test_ca,
            } => {
                let ca = test_ca
                    .as_deref()
                    .map(|c| format!(" --test-ca-file {}", q(c)))
                    .unwrap_or_default();
                let mode = front
                    .as_deref()
                    .map_or_else(|| "--offline".into(), |f| format!("--front {}", q(f)));
                let panel = if panel.is_empty() {
                    String::new()
                } else {
                    format!(" --panel {}", q(panel))
                };
                format!("enroll --name {} {mode}{panel}{ca} --no-wait", q(name))
            }
            // 上面已经回了
            Self::InstallBundle { .. } => String::new(),
            // 只在 Linux 上用（argv 走 linux_args）；这里照样拼出来，题里对得上
            Self::DesktopSetup { .. } => String::new(),
            Self::EnrollNew => "enroll --new --no-wait".into(),
            Self::EnrollCancel => "enroll cancel".into(),
            Self::ProfileImport { file, enrollment } => {
                let command = if *enrollment {
                    "enroll --profile"
                } else {
                    "profile import"
                };
                format!("{command} {}", q(file))
            }
            Self::Import {
                main_conf,
                link_file,
                test_ca,
            } => {
                let prefix = main_conf.strip_suffix("-main.conf").unwrap_or(main_conf);
                let ca = test_ca
                    .as_deref()
                    .map(|c| format!(" --test-ca-file {}", q(c)))
                    .unwrap_or_default();
                format!("import --from {} --link-file {}{ca}", q(prefix), q(link_file))
            }
            Self::Killswitch(ks) => match ks {
                Ks::On => "killswitch on".into(),
                Ks::Off => "killswitch off".into(),
                Ks::Pause => format!("killswitch pause {KS_PAUSE_MINUTES}"),
                Ks::AllowAdd(a) | Ks::AllowDel(a) => {
                    let verb = if matches!(ks, Ks::AllowAdd(_)) { "add" } else { "del" };
                    // 方案第六节：allow add|del <域名> <端口>[/udp]
                    let port = match a.proto {
                        KsProto::Tcp => a.port.to_string(),
                        KsProto::Udp => format!("{}/udp", a.port),
                    };
                    format!("killswitch allow {verb} {} {}", q(&a.domain), q(&port))
                }
            },
        };
        format!("{CLEAN_ENV} {bin} {args}")
    }

    /// 给 /usr/bin/osascript 的参数。
    #[cfg(target_os = "macos")]
    pub fn osascript_args(&self) -> Vec<String> {
        self.osascript_args_with(MOONSAGE_BIN, true)
    }

    /// 同 osascript_args；测试里换命令、不要管理员认证，真跑一遍两层。
    #[cfg(target_os = "macos")]
    pub fn osascript_args_with(&self, bin: &str, admin: bool) -> Vec<String> {
        vec!["-e".into(), applescript(&self.shell_command_with(bin), admin)]
    }
}

impl Action {
    /// 跑完要不要把输出带回 App：登记、导入的 App 用不着（码从控制口取），不带——Outcome 带 Debug，会进日志
    /// （审查 11-17）。
    pub(super) const fn keeps_output(&self) -> bool {
        !matches!(
            self,
            Self::EnrollStart { .. }
                | Self::EnrollNew
                | Self::EnrollCancel
                | Self::Import { .. }
                | Self::ProfileImport { .. }
        )
    }

    /// 这件事跑完的结果（同 outcome，登记、导入不带输出）。
    #[cfg(target_os = "macos")]
    pub fn outcome(&self, success: bool, stdout: &str, stderr: &str) -> Outcome {
        match outcome(success, stdout, stderr) {
            Outcome::Done(_) if !self.keeps_output() => Outcome::Done(String::new()),
            o => o,
        }
    }
}

/// osascript 跑完，按退出码和输出判结果。
#[cfg(target_os = "macos")]
pub fn outcome(success: bool, stdout: &str, stderr: &str) -> Outcome {
    if success {
        return Outcome::Done(stdout.to_owned());
    }
    if stderr.contains("(-128)") {
        return Outcome::Cancelled;
    }
    // osascript 的错：「0:120: execution error: <命令的 stderr> (<退出码>)」，只留中间那段
    let msg = stderr.trim();
    let msg = msg.split_once("execution error: ").map_or(msg, |(_, m)| m);
    let msg = msg.rsplit_once(" (").map_or(msg, |(m, _)| m);
    // 命令的报错自带换行（不改换行时原样留着），去掉
    Outcome::Failed(Text::raw(msg.trim()))
}

/// 弹认证、跑命令。会等到用户点完。带参数的先核，核不过不弹认证。
#[cfg(windows)]
pub fn run(action: Action) -> Outcome {
    super::privileged_win::run(&action)
}

/// 弹认证、跑命令。会等到用户点完。带参数的先核，核不过不弹认证。Linux：pkexec（92，privileged_linux.rs）。
#[cfg(target_os = "linux")]
pub fn run(action: Action) -> Outcome {
    super::privileged_linux::run(&action)
}

/// 弹认证、跑命令。会等到用户点完。带参数的先核，核不过不弹认证。
#[cfg(target_os = "macos")]
pub fn run(action: Action) -> Outcome {
    if let Err(e) = action.check() {
        return Outcome::Failed(e);
    }
    if !matches!(action, Action::InstallBundle { .. }) && !trusted_macos_program(&moonsage_bin()) {
        return Outcome::Failed(Text::plain("moonsage.bundle.cliUntrusted"));
    }
    // 只在测试包里有（Z8g）：测试虚拟机里没人点认证框，起 App 时带 MOONSAGE_E2E_SUDO=1 就用 sudo -n 跑同一条命令
    #[cfg(feature = "moonsage-e2e")]
    if std::env::var_os("MOONSAGE_E2E_SUDO").is_some() {
        let out = clean_command("/usr/bin/sudo")
            .args(["-n", "/bin/sh", "-c", &action.shell_command_with(MOONSAGE_BIN)])
            .output();
        return match out {
            Ok(o) => action.outcome(
                o.status.success(),
                &String::from_utf8_lossy(&o.stdout),
                &String::from_utf8_lossy(&o.stderr),
            ),
            Err(e) => Outcome::Failed(Text::raw(e.to_string())),
        };
    }
    let args = action.osascript_args();
    #[cfg(feature = "moonsage-e2e")]
    let args = with_e2e_admin(args);
    let out = clean_command("/usr/bin/osascript").args(args).output();
    match out {
        Ok(o) => action.outcome(
            o.status.success(),
            &String::from_utf8_lossy(&o.stdout),
            &String::from_utf8_lossy(&o.stderr),
        ),
        Err(e) => Outcome::Failed(Text::with("moonsage.privileged.osascript", "error", e.to_string())),
    }
}

/// 只在测试包里有（审查中 1 的实测）：带 MOONSAGE_E2E_ADMIN=<管理员>:<密码> 起 App 时，管理员认证照样走、只是不弹框
/// （AppleScript 的 user name … password …），虚拟机里拿它核「塞了 BASH_FUNC 以后点安装，核对照样拦得住」
#[cfg(all(target_os = "macos", feature = "moonsage-e2e"))]
fn with_e2e_admin(mut args: Vec<String>) -> Vec<String> {
    if let Some((user, pass)) = std::env::var("MOONSAGE_E2E_ADMIN")
        .ok()
        .and_then(|v| v.split_once(':').map(|(u, p)| (u.to_string(), p.to_string())))
        .filter(|(u, p)| {
            [u, p]
                .iter()
                .all(|x| !x.is_empty() && x.bytes().all(|b| b.is_ascii_alphanumeric()))
        })
    {
        args[1] = args[1].replace(
            " with administrator privileges",
            &format!(" user name \"{user}\" password \"{pass}\" with administrator privileges"),
        );
    }
    args
}

#[cfg(all(test, target_os = "macos"))]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    // Z8g A6：装、升级 App 带的 moonsaged：命令是 bundle::install_command 拼的那段，sha256 不是 64 位小写十六进制就拒
    #[test]
    fn install_bundle() {
        let sha = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let a = Action::InstallBundle {
            sums_sha256: sha.into(),
        };
        assert_eq!(a.check(), Ok(()));
        assert_eq!(
            a.shell_command(),
            super::super::bundle::install_command(
                super::super::bundle::PKG_DIR,
                super::super::bundle::STAGE_PARENT,
                sha
            )
        );
        let args = a.osascript_args();
        assert!(
            args[1].starts_with(
                "do shell script \"/usr/bin/env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin /bin/sh -c 'umask 077 && "
            ),
            "{}",
            args[1]
        );
        assert!(args[1].ends_with("\" with administrator privileges without altering line endings"));
        for bad in [
            "",
            "0123",
            &sha.to_uppercase(),
            &format!("{sha}0"),
            &format!("{}'; id", &sha[..60]),
        ] {
            let a = Action::InstallBundle {
                sums_sha256: bad.to_string(),
            };
            assert!(a.check().is_err(), "{bad}");
        }
    }

    // 独立审查中 1：起 osascript、sudo 时不带继承来的环境变量，只有定死的 PATH、LANG
    #[test]
    fn clean_command_drops_inherited_env() {
        let out = clean_command("/usr/bin/env")
            .env("BASH_FUNC_test%%", "() { return 0; }")
            .env_remove("NOTHING")
            .output()
            .unwrap();
        // 上面 env() 加的那个在 clean_command 之后加，会带上：先清后加。这里核的是清掉了继承来的
        let text = String::from_utf8_lossy(&out.stdout);
        let mut keys: Vec<&str> = text.lines().filter_map(|l| l.split_once('=').map(|(k, _)| k)).collect();
        keys.sort_unstable();
        assert_eq!(keys, ["BASH_FUNC_test%%", "LANG", "PATH"], "{text}");
        assert!(text.contains(&format!("PATH={SAFE_PATH}\n")));
        // 继承来的（cargo test 本身带着一堆 CARGO_*、HOME）一个都没有
        assert!(!text.contains("HOME=") && !text.contains("CARGO"), "{text}");
    }

    // A5：生成的命令逐字对
    #[test]
    fn commands() {
        assert_eq!(
            Action::Path(Pin::Udp).shell_command(),
            "/usr/bin/env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin /usr/local/libexec/moonsage/moonsage path udp"
        );
        assert_eq!(
            Action::Path(Pin::Tcp).shell_command(),
            "/usr/bin/env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin /usr/local/libexec/moonsage/moonsage path tcp"
        );
        assert_eq!(
            Action::Path(Pin::Auto).shell_command(),
            "/usr/bin/env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin /usr/local/libexec/moonsage/moonsage path auto"
        );
        assert_eq!(
            Action::Link { up: false }.shell_command(),
            "/usr/bin/env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin /usr/local/libexec/moonsage/moonsage link down"
        );
        assert_eq!(
            Action::Link { up: true }.shell_command(),
            "/usr/bin/env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin /usr/local/libexec/moonsage/moonsage link up"
        );
        assert_eq!(
            Action::Doctor.shell_command(),
            "/usr/bin/env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin /usr/local/libexec/moonsage/moonsage doctor"
        );
        // Z8d 验收题 7：在家的是 / 否，只有这两种
        assert_eq!(
            Action::Home { yes: true }.shell_command(),
            "/usr/bin/env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin /usr/local/libexec/moonsage/moonsage home yes"
        );
        assert_eq!(
            Action::Home { yes: false }.shell_command(),
            "/usr/bin/env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin /usr/local/libexec/moonsage/moonsage home no"
        );
    }

    #[test]
    fn osascript_args_exact() {
        assert_eq!(
            Action::Path(Pin::Tcp).osascript_args(),
            vec![
                "-e".to_string(),
                "do shell script \"/usr/bin/env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin /usr/local/libexec/moonsage/moonsage path tcp\" with administrator privileges without altering line endings"
                    .to_string(),
            ]
        );
    }

    // A5：枚举以外的值进不来（前端传字符串，反序列化就拒）
    #[test]
    fn unknown_pin_rejected() {
        assert!(serde_json::from_str::<Pin>("\"udp\"").is_ok());
        assert!(serde_json::from_str::<Pin>("\"udp; rm -rf /\"").is_err());
        assert!(serde_json::from_str::<Pin>("\"UDP\"").is_err());
    }

    #[test]
    fn outcomes() {
        assert_eq!(outcome(true, "线路：tcp\n", ""), Outcome::Done("线路：tcp\n".into()));
        // 认证框点了取消：osascript 报 -128
        assert_eq!(
            outcome(false, "", "0:43: execution error: User canceled. (-128)\n"),
            Outcome::Cancelled
        );
        assert_eq!(
            outcome(false, "", "0:120: execution error: moonsage：连不上 moonsaged (1)\n"),
            Outcome::Failed(Text::raw("moonsage：连不上 moonsaged"))
        );
        // 11-17 在 z8-mac 里 sudo 跑出来的真格式：命令的报错自带换行，「 (退出码)」在下一行
        assert_eq!(
            outcome(
                false,
                "",
                "0:110: execution error: /bin/sh: /usr/local/libexec/moonsage/moonsage: No such file or directory\n (127)\n"
            ),
            Outcome::Failed(Text::raw(
                "/bin/sh: /usr/local/libexec/moonsage/moonsage: No such file or directory"
            ))
        );
    }

    // Z8e 决定 2：带用户参数的几条，核过白名单再用单引号包住
    fn start(name: &str, front: &str, panel: &str) -> Action {
        Action::EnrollStart {
            name: name.into(),
            front: Some(front.into()),
            panel: panel.into(),
            test_ca: None,
        }
    }

    fn import(main_conf: &str) -> Action {
        Action::Import {
            main_conf: main_conf.into(),
            link_file: "/var/folders/x1/abc/T/moonsage-link-1/link".into(),
            test_ca: None,
        }
    }

    #[test]
    fn enroll_commands_exact() {
        let a = start("new-mac", "www.moonsage.test", "http://10.20.0.1:9080");
        assert_eq!(a.check(), Ok(()));
        assert_eq!(
            a.shell_command(),
            "/usr/bin/env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin /usr/local/libexec/moonsage/moonsage enroll --name 'new-mac' --front 'www.moonsage.test' --panel 'http://10.20.0.1:9080' --no-wait"
        );
        let with_ca = Action::EnrollStart {
            name: "new-mac".into(),
            front: Some("www.moonsage.test".into()),
            panel: "http://10.20.0.1:9080".into(),
            test_ca: Some("/Users/tester/z8e/ca.pem".into()),
        };
        assert!(
            with_ca
                .shell_command()
                .ends_with("--test-ca-file '/Users/tester/z8e/ca.pem' --no-wait")
        );
        assert_eq!(
            Action::EnrollNew.shell_command(),
            "/usr/bin/env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin /usr/local/libexec/moonsage/moonsage enroll --new --no-wait"
        );
        assert_eq!(
            Action::EnrollCancel.shell_command(),
            "/usr/bin/env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin /usr/local/libexec/moonsage/moonsage enroll cancel"
        );
        let i = import("/Users/alice/Downloads/mac-main.conf");
        assert_eq!(i.check(), Ok(()));
        assert_eq!(
            i.shell_command(),
            "/usr/bin/env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin /usr/local/libexec/moonsage/moonsage import --from '/Users/alice/Downloads/mac' --link-file '/var/folders/x1/abc/T/moonsage-link-1/link'"
        );
        // 订阅链接本身不在命令里，只有临时文件的路径
        assert!(!i.shell_command().contains("https://"));
    }

    /// 恶意输入（决定 2）：引号、反斜杠、$()、反引号、换行、分号、Unicode 引号……
    const EVIL: &[&str] = &[
        "'", "\"", "\\", "$(id)", "`id`", "\n", "\r", ";", "‘", "’", "“", "”", "|", "&", ">", "<", "\0", "*", "~", "#",
        " ", "..", "\t",
    ];

    #[test]
    fn whitelist_rejects() {
        for e in EVIL {
            // 设备名照服务端节点名规则，「a..b」本来就合法（点可以连着）；它在路径里才要拒
            if *e != ".." {
                assert!(
                    start(&format!("a{e}b"), "www.moonsage.test", "http://10.20.0.1:9080")
                        .check()
                        .is_err(),
                    "设备名 {e:?}"
                );
            }
            assert!(
                start("mac", &format!("www{e}.test"), "http://10.20.0.1:9080")
                    .check()
                    .is_err(),
                "前门 {e:?}"
            );
            assert!(
                start("mac", "www.moonsage.test", &format!("http://10.20.0.1{e}:9080"))
                    .check()
                    .is_err(),
                "面板 {e:?}"
            );
            let p = format!("/Users/m/a{e}b-main.conf");
            // 路径里空格可以有（下面真跑一遍证明它原样是一个参数）；文件名里的「a..b」不是往上走（整段是 .. 的下面另拒）；别的都拒
            if *e != " " && *e != ".." {
                assert!(import(&p).check().is_err(), "路径 {e:?}");
            }
        }
        for bad in ["", "-mac", "a".repeat(65).as_str(), "中文"] {
            assert!(
                start(bad, "www.moonsage.test", "http://10.20.0.1:9080")
                    .check()
                    .is_err(),
                "{bad:?}"
            );
        }
        for bad in [
            "https://www.moonsage.test",
            "WWW.MOONSAGE.TEST",
            "a.test:0",
            "a.test:99999",
            "a.test/x",
            "",
        ] {
            assert!(start("mac", bad, "http://10.20.0.1:9080").check().is_err(), "{bad:?}");
        }
        for bad in [
            "10.20.0.1:9080",
            "http://10.20.0.1:9080/x",
            "http://u@10.20.0.1",
            "javascript:x",
            "ftp://a",
        ] {
            assert!(start("mac", "www.moonsage.test", bad).check().is_err(), "{bad:?}");
        }
        for bad in [
            "Downloads/mac-main.conf",
            "/Users/m/mac.conf",
            "/Users/m/../etc/x-main.conf",
            "/Users/m/中文-main.conf",
            "/Users/m//mac-main.conf",
            "/Users/m/./mac-main.conf",
        ] {
            assert!(import(bad).check().is_err(), "{bad:?}");
        }
        let mut bad_link = import("/Users/m/mac-main.conf");
        if let Action::Import { link_file, .. } = &mut bad_link {
            *link_file = "relative/link".into();
        }
        assert!(bad_link.check().is_err());
    }

    // 决定 2：AppleScript 字符串、shell 两层真跑一遍（不要管理员认证）：每个值要么被拒，要么原样是一个参数
    #[cfg(target_os = "macos")]
    #[test]
    fn two_layers_pass_values_as_one_arg() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = std::env::temp_dir().join(format!("ms-argv-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bin = dir.join("argv");
        std::fs::write(&bin, "#!/bin/sh\nfor a in \"$@\"; do printf '[%s]\\n' \"$a\"; done\n").unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        let bin = bin.to_str().unwrap();
        let run = |a: &Action| -> Vec<String> {
            let out = std::process::Command::new("/usr/bin/osascript")
                .args(a.osascript_args_with(bin, false))
                .output()
                .unwrap();
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            // osascript 在结果后面再加一个换行：空行不是参数（参数都包在 [] 里）
            String::from_utf8_lossy(&out.stdout)
                .lines()
                .filter(|l| !l.is_empty())
                .map(|l| l.trim_matches(['[', ']']).to_string())
                .collect()
        };
        let mut cases = vec![
            start("new-mac", "www.moonsage.test", "http://10.20.0.1:9080"),
            import("/Users/m/My Downloads/mac 2-main.conf"),
            Action::Killswitch(Ks::On),
            Action::Killswitch(Ks::Off),
            Action::Killswitch(Ks::Pause),
            allow("www.moonsage.test", 2222, KsProto::Tcp, true),
            allow("203.0.113.10", 443, KsProto::Udp, false),
        ];
        for e in EVIL {
            cases.push(allow(&format!("www{e}.test"), 443, KsProto::Udp, true));
            cases.push(start(&format!("a{e}b"), "www.moonsage.test", "http://10.20.0.1:9080"));
            cases.push(start("mac", &format!("www{e}.test"), "http://10.20.0.1:9080"));
            cases.push(start("mac", "www.moonsage.test", &format!("http://10.20.0.1{e}:9080")));
            cases.push(import(&format!("/Users/m/a{e}b-main.conf")));
        }
        let mut ran = 0;
        for a in &cases {
            if a.check().is_err() {
                continue; // 拒了：根本到不了这两层
            }
            ran += 1;
            let got = run(a);
            match a {
                Action::EnrollStart { name, front, panel, .. } => {
                    assert_eq!(
                        got,
                        [
                            "enroll",
                            "--name",
                            name,
                            "--front",
                            front.as_deref().unwrap(),
                            "--panel",
                            panel,
                            "--no-wait"
                        ]
                    );
                }
                Action::Import {
                    main_conf, link_file, ..
                } => {
                    let prefix = main_conf.strip_suffix("-main.conf").unwrap();
                    assert_eq!(got, ["import", "--from", prefix, "--link-file", link_file]);
                }
                Action::Killswitch(Ks::On) => assert_eq!(got, ["killswitch", "on"]),
                Action::Killswitch(Ks::Off) => assert_eq!(got, ["killswitch", "off"]),
                Action::Killswitch(Ks::Pause) => assert_eq!(got, ["killswitch", "pause", "5"]),
                Action::Killswitch(ks @ (Ks::AllowAdd(a) | Ks::AllowDel(a))) => {
                    let verb = if matches!(ks, Ks::AllowAdd(_)) { "add" } else { "del" };
                    let port = match a.proto {
                        KsProto::Tcp => a.port.to_string(),
                        KsProto::Udp => format!("{}/udp", a.port),
                    };
                    assert_eq!(got, ["killswitch", "allow", verb, &a.domain, &port]);
                }
                _ => unreachable!(),
            }
        }
        assert!(ran >= 8, "至少真跑过合格的几条");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn allow(domain: &str, port: u16, proto: KsProto, add: bool) -> Action {
        let a = KsAllow {
            domain: domain.into(),
            port,
            proto,
        };
        Action::Killswitch(if add { Ks::AllowAdd(a) } else { Ks::AllowDel(a) })
    }

    // Z8h H2：断网保护的几条逐字对。命令行照 Z8b 方案第六节（cmd/moonsage/killswitch.go 还没写）：Z8b 合了对一遍
    #[test]
    fn killswitch_commands_exact() {
        let p = "/usr/bin/env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin /usr/local/libexec/moonsage/moonsage ";
        assert_eq!(Action::Killswitch(Ks::On).shell_command(), format!("{p}killswitch on"));
        assert_eq!(
            Action::Killswitch(Ks::Off).shell_command(),
            format!("{p}killswitch off")
        );
        // 临时直连只给 5 分钟，前端传不进别的数
        assert_eq!(
            Action::Killswitch(Ks::Pause).shell_command(),
            format!("{p}killswitch pause 5")
        );
        assert_eq!(
            allow("www.moonsage.test", 2222, KsProto::Tcp, true).shell_command(),
            format!("{p}killswitch allow add 'www.moonsage.test' '2222'")
        );
        assert_eq!(
            allow("203.0.113.10", 443, KsProto::Udp, false).shell_command(),
            format!("{p}killswitch allow del '203.0.113.10' '443/udp'")
        );
        assert_eq!(
            Action::Killswitch(Ks::Off).osascript_args()[1],
            format!(
                "do shell script \"{p}killswitch off\" with administrator privileges without altering line endings"
            )
        );
        for a in [
            Action::Killswitch(Ks::On),
            Action::Killswitch(Ks::Off),
            Action::Killswitch(Ks::Pause),
        ] {
            assert_eq!(a.check(), Ok(()));
        }
    }

    // Z8h H2：例外的地址照前门的主机名白名单核（IPv4 也是这几个字），端口 0 拒；协议、端口的范围由反序列化管
    #[test]
    fn killswitch_whitelist() {
        assert_eq!(allow("www.moonsage.test", 2222, KsProto::Tcp, true).check(), Ok(()));
        assert_eq!(allow("203.0.113.10", 443, KsProto::Udp, false).check(), Ok(()));
        for e in EVIL {
            assert!(
                allow(&format!("www{e}.test"), 443, KsProto::Udp, true).check().is_err(),
                "地址 {e:?}"
            );
        }
        for bad in [
            "",
            "WWW.MOONSAGE.TEST",
            "https://www.moonsage.test",
            "www.moonsage.test:443",
            "www.moonsage.test/x",
            "-a.test",
            "a-.test",
            "中文.test",
            "a".repeat(254).as_str(),
        ] {
            assert!(allow(bad, 443, KsProto::Tcp, true).check().is_err(), "{bad:?}");
            assert!(allow(bad, 443, KsProto::Tcp, false).check().is_err(), "{bad:?}");
        }
        assert!(allow("www.moonsage.test", 0, KsProto::Tcp, true).check().is_err());
        assert!(serde_json::from_str::<KsProto>("\"udp\"").is_ok());
        for bad in ["\"UDP\"", "\"icmp\"", "\"tcp; id\""] {
            assert!(serde_json::from_str::<KsProto>(bad).is_err(), "{bad}");
        }
        assert!(
            serde_json::from_str::<KsAllow>(r#"{"domain":"a.test","port":70000,"proto":"tcp"}"#).is_err(),
            "端口超过 65535"
        );
        assert!(serde_json::from_str::<KsAllow>(r#"{"domain":"a.test","port":-1,"proto":"tcp"}"#).is_err());
    }

    // 审查 11-17 低：登记、导入跑完，输出不带回 App（Outcome 带 Debug，会进日志；moonsage enroll 以前印过登记码）。
    // 诊断这类要输出的照旧带回。
    #[test]
    fn enroll_output_not_kept() {
        let out = "登记码：eyJmb3JtYXQiOiJtb29uc2FnZS1kZXZpY2UtdjEifQ\n";
        for a in [
            start("new-mac", "www.moonsage.test", "http://10.20.0.1:9080"),
            Action::EnrollNew,
            Action::EnrollCancel,
            import("/Users/tester/Downloads/mac-main.conf"),
        ] {
            assert_eq!(a.outcome(true, out, ""), Outcome::Done(String::new()), "{a:?}");
            assert_eq!(
                a.outcome(false, out, "0:120: execution error: moonsage enroll：要 root (1)\n"),
                Outcome::Failed(Text::raw("moonsage enroll：要 root"))
            );
        }
        assert_eq!(Action::Doctor.outcome(true, out, ""), Outcome::Done(out.into()));
    }
}
