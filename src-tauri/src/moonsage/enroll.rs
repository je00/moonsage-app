// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。首次运行向导（Z8e，设计 7.4）：问 moonsaged 登记到哪了、向导的默认值、
// 导入那条路的订阅链接临时文件、测试包多信的那张 CA。要 root 的命令只在 privileged.rs 拼（Z8e 方案 决定 2）。

use super::ctl::{self, EnrollCode, EnrollStatus};
use super::poller::ErrorView;
use super::privileged::{check_name, check_path, moonsage_bin};
use super::tray_text::Text;
use serde::Serialize;
use std::io::Write as _;
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};

/// 向导要的现状：moonsage 命令装了没有、登记到哪了、二维码内容（只在等批准、没作废时有）。
#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
pub struct EnrollView {
    /// moonsage 命令装了没有（看 privileged::MOONSAGE_BIN 在不在；Z8g 把包打进 App 以后由向导装）
    pub installed: bool,
    /// moonsaged 装成服务了没有（launchd 配置在不在）：在、控制口又没有，是装好了只是没在跑，不是没装
    pub service_installed: bool,
    pub enroll: Option<EnrollStatus>,
    pub code: Option<EnrollCode>,
    pub error: Option<ErrorView>,
    /// App 带的 moonsaged（Z8g）：没装时向导第一页给「安装」按钮
    pub bundle: super::bundle::BundleView,
}

/// Linux 上 moonsaged 的 systemd 单元（moonsage 仓库 client/internal/setup 的 UnitMain）。
#[cfg(target_os = "linux")]
pub const SYSTEMD_UNIT: &str = "/etc/systemd/system/moonsage.service";

/// moonsaged 的 launchd 配置（moonsage 仓库 client/internal/setup 的 LaunchdLabel）。
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub const LAUNCHD_PLIST: &str = "/Library/LaunchDaemons/io.github.je00.moonsaged.plist";

/// 问一次 moonsaged（向导开着时每 2 秒一次；不进后台缓存，登记码不在内存里多留）。
pub fn view() -> EnrollView {
    #[cfg(target_os = "macos")]
    let installed = super::privileged::trusted_macos_program(&moonsage_bin());
    #[cfg(not(target_os = "macos"))]
    let installed = moonsage_bin().exists();
    // 服务装了没有：macOS 看 launchd 配置；Windows 看 SCM 里有没有 MoonSage（import、enroll 才注册，Z9c C1）
    #[cfg(target_os = "macos")]
    let service_installed = Path::new(LAUNCHD_PLIST).exists();
    // Linux（92）：安装脚本装的 systemd 单元
    #[cfg(target_os = "linux")]
    let service_installed = Path::new(SYSTEMD_UNIT).exists();
    #[cfg(windows)]
    let service_installed = super::ctl_win::service_registered();
    let bundle = super::bundle::view(super::poller::snapshot().status.map(|s| s.version).as_deref());
    match ctl::enroll(Path::new(ctl::SOCKET)) {
        Ok((enroll, code)) => EnrollView {
            installed,
            service_installed,
            enroll,
            code,
            error: None,
            bundle,
        },
        Err(e) => EnrollView {
            installed,
            service_installed,
            enroll: None,
            code: None,
            error: Some(ErrorView::from(&e)),
            bundle,
        },
    }
}

/// 向导的默认值。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
pub struct EnrollDefaults {
    pub name: String,
    /// 从本机已有的订阅里认出来的前门；认不出是 None，让用户填
    pub front: Option<String>,
}

/// 由主机名得设备名（同 Go 的 enroll.DefaultName）：别的字换成 -，开头不是字母数字的去掉，截到 64 个字。
pub fn default_name(host: &str) -> String {
    let mut s: String = host
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-') {
                c
            } else {
                '-'
            }
        })
        .collect();
    s = s.trim_start_matches(['-', '_', '.']).to_string();
    s.truncate(64);
    if check_name(&s).is_ok() {
        s
    } else {
        "moonsage-device".into()
    }
}

/// Windows 的计算机名（设备名默认取它）。
#[cfg(windows)]
pub fn local_host_name() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_default()
}

/// Linux（92）：主机名截到第一个点（同 hostname -s、moonsage 的默认设备名）。
#[cfg(target_os = "linux")]
pub fn local_host_name() -> String {
    std::fs::read_to_string("/proc/sys/kernel/hostname")
        .map(|h| h.trim().split('.').next().unwrap_or_default().to_string())
        .unwrap_or_default()
}

/// 「共享」里的电脑名（scutil --get LocalHostName）。
#[cfg(target_os = "macos")]
pub fn local_host_name() -> String {
    std::process::Command::new("/usr/sbin/scutil")
        .args(["--get", "LocalHostName"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

/// 从订阅地址里认前门：https://<主机>/<64 位小写十六进制>/clash-*.yaml（面板发的订阅就长这样）。
pub fn front_from_urls(urls: &[String]) -> Option<String> {
    urls.iter().find_map(|u| {
        let rest = u.strip_prefix("https://")?;
        let (host, path) = rest.split_once('/')?;
        let (tok, file) = path.split_once('/')?;
        let tok_ok = tok.len() == 64 && tok.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        let file_ok = file.starts_with("clash-") && file.ends_with(".yaml") && !file.contains('/');
        (tok_ok && file_ok && super::privileged::check_front(host).is_ok()).then(|| host.to_string())
    })
}

/// 一段文字里所有 https:// 开头的地址（读 Clash Verge 的 profiles.yaml 这类，不解析 YAML）。
pub fn urls_in(text: &str) -> Vec<String> {
    text.match_indices("https://")
        .map(|(i, _)| {
            text[i..]
                .split(|c: char| c.is_whitespace() || c == '"' || c == '\'')
                .next()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// 链接临时目录的名字：<临时目录>/moonsage-link-<进程号>-<纳秒>/link。
const LINK_DIR_PREFIX: &str = "moonsage-link-";

/// 订阅链接放进临时文件（决定 2：链接是秘密，不进命令行）：私有临时目录（0700）里一个 0600 的文件，一行。
/// macOS 上 moonsage import --link-file 读完就删；Windows 上提权的 moonsage.exe 不按路径删（Z9c 第一轮审查 M1），只有 App 删：
/// 跑完命令删（remove_link_file）；App 中途没了留下的，下次起来、下次写之前扫掉（sweep_link_dirs）。
#[cfg_attr(target_os = "linux", allow(dead_code))] // Linux 的 App 不收订阅链接（92 E3）
pub fn write_link_file(link: &str) -> Result<PathBuf, String> {
    let ok =
        link.starts_with("https://") && link.len() < 4096 && !link.chars().any(|c| c.is_whitespace() || c.is_control());
    if !ok {
        return Err(Text::plain("moonsage.enroll.badLink").render());
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    sweep_link_dirs(&std::env::temp_dir(), std::process::id());
    let dir = std::env::temp_dir().join(format!("{LINK_DIR_PREFIX}{}-{nanos}", std::process::id()));
    // Windows 上临时目录在用户自己的配置目录下，默认只有本人（和 SYSTEM、管理员）能进
    #[cfg(unix)]
    let db = {
        let mut b = std::fs::DirBuilder::new();
        b.mode(0o700);
        b
    };
    #[cfg(windows)]
    let db = std::fs::DirBuilder::new();
    db.create(&dir)
        .map_err(|e| Text::with("moonsage.enroll.tempDir", "error", e.to_string()).render())?;
    // 规整一遍（去掉 //、. 段）：TMPDIR 写得不规整时，moonsage 那边见了不规整的路径就拒（Z9e 复看 N6）
    let path = tidy_path(&dir.join("link"));
    let write = || -> std::io::Result<()> {
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create_new(true);
        #[cfg(unix)]
        o.mode(0o600);
        let mut f = o.open(&path)?;
        f.write_all(format!("{link}\n").as_bytes())?;
        f.sync_all()
    };
    if let Err(e) = write() {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(Text::with("moonsage.enroll.tempFile", "error", e.to_string()).render());
    }
    if let Err(e) = check_path(&path.to_string_lossy()) {
        remove_link_file(&path);
        return Err(e.render());
    }
    Ok(path)
}

/// 按组件重拼路径：去掉重复的 / 和 . 段（不解析 ..、不跟链接）。
#[cfg_attr(target_os = "linux", allow(dead_code))] // Linux 的 App 不收订阅链接（92 E3）
pub fn tidy_path(p: &Path) -> PathBuf {
    p.components().collect()
}

/// 删掉订阅链接的临时文件和它的目录（macOS 上 moonsage 读完已经删了文件，这里兜底；Windows 上就靠这里）。
pub fn remove_link_file(path: &Path) {
    let _ = std::fs::remove_file(path);
    if let Some(d) = path.parent() {
        let _ = std::fs::remove_dir(d);
    }
}

/// 扫掉 base 下别的进程（上一次 App 中途没了：被杀、崩了、注销）留下的链接临时目录，里面是带令牌的订阅链接（Z9c 第二轮审查
/// 低 1）。只认 moonsage-link-<进程号>-<纳秒> 这个样子的真目录（符号链接、联接点不跟），自己这个进程的不动（可能正用着）。
pub fn sweep_link_dirs(base: &Path, own_pid: u32) {
    let Ok(rd) = std::fs::read_dir(base) else {
        return;
    };
    for e in rd.flatten() {
        let name = e.file_name();
        let Some(rest) = name.to_str().and_then(|n| n.strip_prefix(LINK_DIR_PREFIX)) else {
            continue;
        };
        let Some((pid, nanos)) = rest.split_once('-') else {
            continue;
        };
        let Ok(pid) = pid.parse::<u32>() else {
            continue;
        };
        if pid == own_pid || nanos.parse::<u128>().is_err() {
            continue;
        }
        // file_type 不跟链接：联接点、符号链接都不算目录
        if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            remove_link_file(&e.path().join("link"));
        }
    }
}

/// 测试包（moonsage-e2e 特性）才有：~/moonsage-test/ca.pem 在，就把它交给 moonsage enroll、import 的 --test-ca-file
/// （测试机前门是自签证书）。正式包编不进这一段（决定 9）。
#[cfg(feature = "moonsage-e2e")]
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub fn test_ca() -> Option<String> {
    let p = PathBuf::from(std::env::var_os("HOME")?).join("moonsage-test/ca.pem");
    p.is_file().then(|| p.to_string_lossy().into_owned())
}

#[cfg(not(feature = "moonsage-e2e"))]
#[cfg_attr(target_os = "linux", allow(dead_code))] // Linux 的登记走 desktop-setup，不带测试 CA
pub const fn test_ca() -> Option<String> {
    None
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt as _;

    // 同 Go 的 enroll.DefaultName
    #[test]
    fn default_names() {
        for (host, want) in [
            ("Alices-MacBook-Pro", "Alices-MacBook-Pro"),
            ("Alice's MacBook Pro", "Alice-s-MacBook-Pro"),
            ("-x", "x"),
            ("中文名", "moonsage-device"),
            ("", "moonsage-device"),
        ] {
            assert_eq!(default_name(host), want, "{host:?}");
        }
        assert_eq!(default_name(&"a".repeat(70)), "a".repeat(64));
    }

    // 决定 3：前门域名从现有订阅预填（https://<主机>/<64 位十六进制>/clash-*.yaml），别的地址不认
    #[test]
    fn front_from_subscriptions() {
        let tok = "ab".repeat(32);
        let urls = vec![
            "https://example.com/sub.yaml".to_string(),
            format!("https://door.example.com/{tok}/clash-mac.yaml"),
        ];
        assert_eq!(front_from_urls(&urls), Some("door.example.com".into()));
        assert_eq!(
            front_from_urls(&[format!("https://door.moonsage.test:8443/{tok}/clash-x.yaml")]),
            Some("door.moonsage.test:8443".into())
        );
        for bad in [
            format!("http://door.example.com/{tok}/clash-mac.yaml"),
            format!("https://door.example.com/{}/clash-mac.yaml", "AB".repeat(32)),
            format!("https://door.example.com/{tok}/other.yaml"),
        ] {
            assert_eq!(front_from_urls(std::slice::from_ref(&bad)), None, "{bad}");
        }
    }

    // 决定 2：订阅链接走 0600 临时文件（目录 0700），只有一行 https；不合的拒
    #[test]
    fn link_temp_file() {
        let link = format!("https://www.moonsage.test/{}/clash-mac.yaml", "ab".repeat(32));
        let p = write_link_file(&link).unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), format!("{link}\n"));
        assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600);
        let dir = p.parent().unwrap();
        assert_eq!(std::fs::metadata(dir).unwrap().permissions().mode() & 0o777, 0o700);
        remove_link_file(&p);
        assert!(!dir.exists());
        for bad in [
            "http://a/b",
            "https://a/b\nhttps://c",
            "https://a b",
            "",
            &format!("https://{}", "a".repeat(5000)),
        ] {
            assert!(write_link_file(bad).is_err(), "{bad:?}");
        }
    }

    // 审查前自查：装好了（launchd 配置在）只是 moonsaged 停了，和没装分得开
    #[test]
    fn service_installed_is_the_launchd_plist() {
        assert_eq!(LAUNCHD_PLIST, "/Library/LaunchDaemons/io.github.je00.moonsaged.plist");
    }

    // 决定 9、审查 11-17 低：正式构建里没有测试 CA 那条路。CA 本身不编进任何包（测试包运行时才读
    // ~/moonsage-test/ca.pem），测试包独有的是这个路径：在编出来的程序里真去搜它的字节。这个测试程序和正式包是同一套
    // 特性开关编的（先调一次 test_ca()，它那一段一定链接进来）；带 moonsage-e2e 编的反过来要搜得到，证明真搜了。
    // 要搜的字串现拼，测试自己不带这串字。
    #[test]
    fn test_ca_path_only_in_e2e_build() {
        let got = std::hint::black_box(test_ca());
        if !cfg!(feature = "moonsage-e2e") {
            assert_eq!(got, None);
        }
        let needle = ["moonsage-test", "ca.pem"].join("/");
        let exe = std::fs::read(std::env::current_exe().unwrap()).unwrap();
        let found = exe.windows(needle.len()).any(|w| w == needle.as_bytes());
        assert_eq!(
            found,
            cfg!(feature = "moonsage-e2e"),
            "编出来的程序里{}测试 CA 的路径",
            if found { "有" } else { "没有" }
        );
    }
}

/// Z9c 第二轮审查低 1：扫掉别的进程留下的链接临时目录（不分平台，Windows 上也跑）。
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod sweep_tests {
    use super::*;

    // Z9e 复看 N6：临时目录写得不规整（// 、. 段）时拼出来的链接文件路径要规整过，moonsage 才认
    #[test]
    fn tidy_link_path() {
        assert_eq!(
            tidy_path(Path::new("/var//folders/./T/x/link")),
            PathBuf::from("/var/folders/T/x/link")
        );
        assert!(super::super::privileged::check_unix_path("/var//folders/x/link").is_err());
        // On Windows, tidy_path uses backslashes, so its output is not a Unix path.
        #[cfg(unix)]
        assert!(
            super::super::privileged::check_unix_path(
                &tidy_path(Path::new("/var//folders/./x/link")).to_string_lossy()
            )
            .is_ok()
        );
    }

    #[test]
    fn sweeps_only_other_runs() {
        let base = std::env::temp_dir().join(format!("moonsage-sweep-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let mk = |name: &str| {
            let d = base.join(name);
            std::fs::create_dir(&d).unwrap();
            std::fs::write(d.join("link"), "https://door.example.com/t/clash-a.yaml\n").unwrap();
            d
        };
        let old = mk("moonsage-link-4242-1700000000000000000");
        let mine = mk("moonsage-link-7-1700000000000000001");
        let other = mk("other-dir");
        let odd = mk("moonsage-link-x-1");
        sweep_link_dirs(&base, 7);
        assert!(!old.exists(), "别的进程留下的要扫掉");
        assert!(mine.join("link").exists(), "自己这个进程的不动");
        assert!(other.join("link").exists() && odd.join("link").exists(), "别的名字不动");
        // 符号链接（Windows 上换成联接点也一样）不跟：指向的目录里的 link 不动
        #[cfg(unix)]
        {
            let target = mk("target");
            std::os::unix::fs::symlink(&target, base.join("moonsage-link-4243-1")).unwrap();
            sweep_link_dirs(&base, 7);
            assert!(target.join("link").exists(), "不跟符号链接");
        }
        let _ = std::fs::remove_dir_all(&base);
    }
}
