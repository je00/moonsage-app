// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。App 包里带的 moonsaged（Z8g，Z8g 方案第一节 6–9）：带的是哪个版本、
// 本机装的是哪个、该给「安装」「升级」还是不给；App 在不在 /Applications；装和升级在 root 下跑的那段命令。
// 那段命令只在这里拼，privileged.rs 调它；字样全是编死的路径、命令名和 build.rs 编进来的摘要，不读包里的东西来决定做什么。

#[cfg(target_os = "macos")]
use super::privileged::CLEAN_ENV;
use super::tray_text::Text;
use serde::Serialize;
use std::path::{Path, PathBuf};

/// 装服务只认这个位置（第一节 7）：.app 归用户，别的位置（「下载」、被系统挪走的、改了名的）不给装。
#[cfg(target_os = "macos")]
pub const APP_BUNDLE: &str = "/Applications/MoonSage.app";
/// 包里 moonsaged 那套文件在 App 里的位置（tauri.conf.json 的 resources 拷成 Contents/Resources/resources/）。
#[cfg(target_os = "macos")]
pub const PKG_DIR: &str = "/Applications/MoonSage.app/Contents/Resources/resources/moonsage";
/// root 那段在哪建临时目录：root 的家目录，别的用户进不去。
#[cfg(target_os = "macos")]
pub const STAGE_PARENT: &str = "/var/root";
/// 装好的 moonsaged（Z8a 定的路径）；以用户身份跑它的 -version 读已装的版本。
#[cfg(target_os = "macos")]
pub const INSTALLED_DAEMON: &str = "/usr/local/libexec/moonsage/moonsaged";
/// Linux：安装脚本放的位置（92）。
#[cfg(target_os = "linux")]
pub const INSTALLED_DAEMON: &str = super::linux_privileged_args::INSTALLED_DAEMON;
/// 包里要拷进 root 临时目录、核过才跑的文件（SHA256SUMS 列的那几个，加它自己）。
#[cfg(target_os = "macos")]
pub const PKG_FILES: [&str; 7] = [
    "moonsage-install.sh",
    "SHA256SUMS",
    "moonsaged",
    "moonsage",
    "wstunnel",
    "ARCH",
    "VERSION",
];

/// App 带的那一份（build.rs 从 resources/moonsage/ 编进来）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bundled {
    pub version: &'static str,
    /// 包里 SHA256SUMS 这个文件的 sha256
    pub sums_sha256: &'static str,
}

/// 这个 App 带了 moonsaged 没有。开发构建可以不带（第一节 6）。
pub const fn bundled() -> Option<Bundled> {
    let sums_sha256 = env!("MOONSAGE_PKG_SUMS_SHA256");
    if sums_sha256.is_empty() {
        return None;
    }
    Some(Bundled {
        version: env!("MOONSAGE_PKG_VERSION"),
        sums_sha256,
    })
}

/// 版本号前面的 x.y.z（后半是提交号，排不了序，不比）；认不出是 None。
fn triple(v: &str) -> Option<(u64, u64, u64)> {
    let mut it = v.split('-').next()?.split('.');
    let t = (
        it.next()?.parse().ok()?,
        it.next()?.parse().ok()?,
        it.next()?.parse().ok()?,
    );
    it.next().is_none().then_some(t)
}

/// 该给什么按钮（第一节 8 那张表）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum Offer {
    /// 没装：向导第一页「安装 MoonSage 服务」
    Install,
    /// 装的 x.y.z 比带的小：「升级」，起来时提示一次
    Upgrade,
    /// x.y.z 一样、后半不同（或认不出）：「换成 App 带的这份」，不主动提示
    Replace,
    /// 一样，或装的更新：不给按钮
    Nothing,
    /// Linux（92）：moonsaged 不用换，只差 desktop.json、开机单元、特权服务：「完成设置」（一次 pkexec 跑 desktop-setup）
    Setup,
}

/// 已装的版本（None 是没装）对 App 带的版本，该给什么。
pub fn offer(installed: Option<&str>, bundled: &str) -> Offer {
    let Some(installed) = installed else {
        return Offer::Install;
    };
    if installed == bundled {
        return Offer::Nothing;
    }
    match (triple(installed), triple(bundled)) {
        (Some(a), Some(b)) if a < b => Offer::Upgrade,
        // 装的更新（比如命令行装了更新的）：不降级
        (Some(a), Some(b)) if a > b => Offer::Nothing,
        _ => Offer::Replace,
    }
}

/// Windows 上 moonsaged 跟着 NSIS 安装包装、升级（Z9c C1）：App 不装它，要装、要升级时给这句（前端照 location 显示）。
#[cfg_attr(not(windows), allow(dead_code))] // 只有 Windows 调；纯函数，mac 上也测
pub const WINDOWS_INSTALLER_HINT: Text = Text::plain("moonsage.bundle.windowsInstaller");

/// App 在不在 /Applications/MoonSage.app：在就回 App 包的路径，不在回给用户看的那句话。Windows 上一律回
/// WINDOWS_INSTALLER_HINT：App 里不装服务。
#[cfg(windows)]
pub const fn location(_exe: &Path) -> Result<PathBuf, Text> {
    Err(WINDOWS_INSTALLER_HINT)
}

/// Linux（92）：deb 装在固定的位置，App 在哪都行；装、升级走 desktop-setup，它自己核 deb 的布局。
#[cfg(target_os = "linux")]
#[allow(clippy::unnecessary_wraps)] // 和 macOS、Windows 同一个样子，调用方不分平台
pub fn location(exe: &Path) -> Result<PathBuf, Text> {
    Ok(exe.to_path_buf())
}

/// App 在不在 /Applications/MoonSage.app：在就回 App 包的路径，不在回给用户看的那句话。
#[cfg(target_os = "macos")]
pub fn location(exe: &Path) -> Result<PathBuf, Text> {
    match exe
        .ancestors()
        .find(|a| a.extension().is_some_and(|e| e.eq_ignore_ascii_case("app")))
    {
        Some(app) if app == Path::new(APP_BUNDLE) => Ok(app.to_path_buf()),
        // 带着下载的隔离标记打开时，系统把 App 挪到随机的临时位置跑（App Translocation）：它其实已经在「应用程序」里了
        _ if exe.components().any(|c| c.as_os_str() == "AppTranslocation") => {
            Err(Text::plain("moonsage.bundle.translocated"))
        }
        _ => Err(Text::plain("moonsage.bundle.notInApplications")),
    }
}

/// root 下跑的那段 shell（第一节 7）：拷进 stage_parent 下的临时目录 → 核 SHA256SUMS 的摘要 → 核每个文件 → 跑
/// moonsage-install.sh --no-setup → 删临时目录。参数都是编死的或核过的（十六进制），不含双引号、反斜杠。
#[cfg(target_os = "macos")]
pub fn install_command(pkg_dir: &str, stage_parent: &str, sums_sha256: &str) -> String {
    let files = PKG_FILES.join(" ");
    // 独立审查中 1：外面先用 env -i 清掉环境变量（不认 BASH_FUNC_*），里面再起一个干净的 shell；命令一律绝对路径，
    // 只剩 umask、cd、exit 这几个内建命令，干净的 shell 里没有函数顶得掉它们。
    // 独立审查低 5：先核是普通文件、不是链接再读，读的时候限 64 MB（核完之前被换成管道、/dev/zero 也写不满盘）。
    format!(
        "{CLEAN_ENV} /bin/sh -c 'umask 077 && d=$(/usr/bin/mktemp -d {stage_parent}/.moonsage-app.XXXXXX) && \
         (for f in {files}; do /bin/test -f {pkg_dir}/$f && /bin/test ! -L {pkg_dir}/$f && \
         /usr/bin/head -c {MAX_FILE} {pkg_dir}/$f > $d/$f || exit 3; done) && cd $d && \
         /bin/test $(/usr/bin/shasum -a 256 SHA256SUMS | /usr/bin/cut -c1-64) = {sums_sha256} && \
         /usr/bin/shasum -a 256 -c -s SHA256SUMS && \
         /bin/sh $d/moonsage-install.sh --no-setup; r=$?; cd /; /bin/rm -rf $d; exit $r'"
    )
}

/// root 那段每个文件最多拷这么多（moonsaged、wstunnel 都在 10 MB 上下）。
#[cfg(target_os = "macos")]
const MAX_FILE: u64 = 64 * 1024 * 1024;

/// 本机装的 moonsaged 的版本：控制口回的优先（在跑时），不在跑就以用户身份跑它的 -version；都没有是没装。
pub fn installed_version(from_status: Option<&str>) -> Option<String> {
    if let Some(v) = from_status.filter(|v| !v.is_empty()) {
        return Some(v.to_string());
    }
    #[cfg(unix)]
    let daemon = PathBuf::from(INSTALLED_DAEMON);
    #[cfg(windows)]
    let daemon = super::privileged_win::service_dir().join("moonsaged.exe");
    #[cfg(target_os = "macos")]
    if !super::privileged::trusted_macos_program(&daemon) {
        return None;
    }
    let mut cmd = std::process::Command::new(daemon);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW：不闪黑框
    }
    let out = cmd.arg("-version").output().ok().filter(|o| o.status.success())?;
    let v = String::from_utf8_lossy(&out.stdout);
    // 「moonsaged 0.1.0-c95def1」或只有版本
    let v = v.split_whitespace().last().unwrap_or_default().to_string();
    (!v.is_empty()).then_some(v)
}

/// 给向导、设置块看的（Z8g 方案第一节 8）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
pub struct BundleView {
    /// App 带的版本；没带（开发构建）是 None，前端照 Z8e 显示命令行那一行
    pub bundled: Option<String>,
    /// 本机装的版本；没装是 None
    pub installed: Option<String>,
    pub offer: Offer,
    /// App 不在 /Applications/MoonSage.app 时给用户看的那句；在是 None
    pub location: Option<String>,
    /// Linux（92）：desktop-setup --check 要告诉用户的几行（「! 」开头的，去掉「! 」；例：读不到 desktop.json 时那句）。
    /// 只给人看。macOS 也用它提示命令行升级。
    pub notes: Vec<String>,
}

#[cfg(target_os = "macos")]
pub fn needs_cli_upgrade() -> bool {
    let cli = super::privileged::moonsage_bin();
    !super::privileged::trusted_macos_program(&cli) && (cli.is_file() || Path::new("/usr/local/bin/moonsage").is_file())
}

/// 现在该给什么（status_version 是控制口回的版本，没在跑是 None）。
pub fn view(status_version: Option<&str>) -> BundleView {
    let installed = installed_version(status_version);
    #[cfg(target_os = "macos")]
    let cli_upgrade = needs_cli_upgrade();
    #[cfg(target_os = "macos")]
    let notes = if cli_upgrade {
        vec![Text::plain("moonsage.bundle.cliUpgrade").render()]
    } else {
        Vec::new()
    };
    #[cfg(not(target_os = "macos"))]
    let notes = Vec::new();
    let Some(b) = bundled() else {
        return BundleView {
            bundled: None,
            installed,
            offer: Offer::Nothing,
            location: None,
            notes,
        };
    };
    #[cfg(target_os = "linux")]
    {
        // Linux（92）：装没装、差哪几步由 deb 里那份 moonsage desktop-setup --check 说（不要 root）；它说不了的照实报
        // 审查中 1：--check 说都好了时，再问特权服务装着的服务程序、内核和 deb 里的一样不一样
        match linux_state(false) {
            Ok((c, fresh)) => {
                let mut notes = c.notes.clone();
                let offer = super::linux_desktop::with_stale(super::linux_desktop::linux_offer(&c), &fresh, &mut notes);
                BundleView {
                    bundled: Some(b.version.to_string()),
                    offer,
                    installed,
                    location: None,
                    notes,
                }
            }
            Err(e) => BundleView {
                bundled: Some(b.version.to_string()),
                offer: Offer::Nothing,
                installed,
                location: Some(e),
                notes: Vec::new(),
            },
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let location = std::env::current_exe()
            .map_err(|e| e.to_string())
            .and_then(|exe| location(&exe).map_err(|t| t.render()))
            .err();
        let offer = offer(installed.as_deref(), b.version);
        #[cfg(target_os = "macos")]
        let offer = if cli_upgrade { Offer::Upgrade } else { offer };
        BundleView {
            bundled: Some(b.version.to_string()),
            offer,
            installed,
            location,
            notes,
        }
    }
}

/// Linux（92）：`--check` 读出来的，加上特权服务比出来的（审查中 1）。
#[cfg(target_os = "linux")]
pub type LinuxState = Result<(super::linux_desktop::DesktopCheck, super::linux_desktop::ServiceFresh), String>;

/// 上一次的 LinuxState 和什么时候问的。
#[cfg(target_os = "linux")]
static LINUX_STATE: std::sync::Mutex<Option<(std::time::Instant, LinuxState)>> = std::sync::Mutex::new(None);

/// 几秒内照用上一次的（审查低 6：向导开着时每 2 秒问一次 view，每次 --check 起 5 个进程、再问一次特权服务）。
#[cfg(target_os = "linux")]
const LINUX_STATE_TTL: std::time::Duration = std::time::Duration::from_secs(5);

/// Linux：装没装、差什么。fresh 不用缓存（装特权服务前要定弹不弹框）；pkexec 跑过 desktop-setup 以后 forget_linux_state 清掉。
#[cfg(target_os = "linux")]
pub fn linux_state(fresh: bool) -> LinuxState {
    if !fresh
        && let Ok(cached) = LINUX_STATE.lock()
        && let Some((at, state)) = cached.as_ref()
        && at.elapsed() < LINUX_STATE_TTL
    {
        return state.clone();
    }
    let state = linux_check().map(|c| {
        // 单元在、--check 说都好了才问特权服务（还差东西时「完成设置」本来就给，那一次连服务程序、内核一起比、一起换）。
        // fresh（「装」那一次定弹不弹框）问不到时隔 1 秒再问，最多 3 次：向导刚跑完 desktop-setup、服务正重起时别当成说不准、
        // 又弹一次框（8caa2aeb 修的重复弹框）
        let fresh_state = if c.todo.is_empty() && c.service {
            let tries = if fresh { 3 } else { 1 };
            let mut got = super::linux_desktop::ServiceFresh::Unknown;
            for i in 0..tries {
                if i > 0 {
                    std::thread::sleep(std::time::Duration::from_secs(1));
                }
                got = linux_service_fresh();
                if got != super::linux_desktop::ServiceFresh::Unknown {
                    break;
                }
            }
            got
        } else {
            super::linux_desktop::ServiceFresh::Unknown
        };
        (c, fresh_state)
    });
    if let Ok(mut cached) = LINUX_STATE.lock() {
        *cached = Some((std::time::Instant::now(), state.clone()));
    }
    state
}

/// pkexec 跑过 desktop-setup 以后：下一次 view 重新问。
#[cfg(target_os = "linux")]
pub fn forget_linux_state() {
    if let Ok(mut cached) = LINUX_STATE.lock() {
        *cached = None;
    }
}

/// 审查中 1：问特权服务（带服务程序摘要）它装着的和 deb 里的 `/usr/bin/moonsage-service`、`/usr/bin/moonsage-mihomo` 一样不一样。
/// 问不到（服务没起、连不上、3 秒没回、deb 里的文件读不了）回 Unknown：这时说不准，不凭空给按钮，「装」那次照跑。
#[cfg(target_os = "linux")]
fn linux_service_fresh() -> super::linux_desktop::ServiceFresh {
    linux_service_status().unwrap_or(super::linux_desktop::ServiceFresh::Unknown)
}

#[cfg(target_os = "linux")]
fn linux_service_status() -> Option<super::linux_desktop::ServiceFresh> {
    use super::linux_privileged_args::{DEB_CORE, DEB_SERVICE};
    use clash_verge_service_ipc::{CORE_STEMS, CoreRequirement};
    // 照文件缓存，变了才重算（92b 复看低 N5）
    let want_service = super::file_digest::sha256(Path::new(DEB_SERVICE)).ok()?;
    let cores = [CoreRequirement {
        name: CORE_STEMS[0].into(),
        sha256: Some(super::file_digest::sha256(Path::new(DEB_CORE)).ok()?),
    }];
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()?;
    let status = runtime
        .block_on(async {
            tokio::time::timeout(
                std::time::Duration::from_secs(3),
                clash_verge_service_ipc::inspect_installation_with_service_digest(&cores),
            )
            .await
        })
        .ok()?
        .ok()?;
    Some(super::linux_desktop::service_fresh(&status, &want_service, &cores))
}

/// Linux：以用户身份跑 deb 里那份 `moonsage desktop-setup --check`（92，方案 E3：不跑 /usr/local/bin/moonsage，那份可能是不认
/// desktop-setup 的旧版）。
#[cfg(target_os = "linux")]
fn linux_check() -> Result<super::linux_desktop::DesktopCheck, String> {
    let o = super::privileged::clean_command(super::linux_privileged_args::PKG_MOONSAGE)
        .args(["desktop-setup", "--check"])
        .output()
        .map_err(|e| {
            Text::with(
                "moonsage.bundle.checkFailed",
                "program",
                super::linux_privileged_args::PKG_MOONSAGE,
            )
            .and("error", e.to_string())
            .render()
        })?;
    super::linux_desktop::parse_check(
        o.status.code(),
        &String::from_utf8_lossy(&o.stdout),
        &String::from_utf8_lossy(&o.stderr),
    )
    .map_err(|t| t.render())
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    #[cfg(target_os = "macos")]
    use crate::moonsage::tray_text::tests::render_in;

    // A8：第一节 8 那张表
    #[test]
    fn offers() {
        let b = "0.2.0-1a2b3c4";
        for (installed, want) in [
            (None, Offer::Install),
            (Some("0.1.0-c95def1"), Offer::Upgrade),
            (Some("0.1.9"), Offer::Upgrade),
            (Some("0.2.0-9f8e7d6"), Offer::Replace),
            (Some("0.2.0"), Offer::Replace),
            (Some("dev"), Offer::Replace),
            (Some(""), Offer::Replace),
            (Some("0.2"), Offer::Replace),
            (Some("0.2.0-1a2b3c4"), Offer::Nothing),
            (Some("0.3.0-0000000"), Offer::Nothing),
            (Some("0.10.0-0000000"), Offer::Nothing),
        ] {
            assert_eq!(offer(installed, b), want, "{installed:?}");
        }
        // 带的那份认不出（开发构建写的 dev）：装了的一律「换成」，没装的照样「安装」
        assert_eq!(offer(Some("0.1.0-c95def1"), "dev"), Offer::Replace);
        assert_eq!(offer(None, "dev"), Offer::Install);
    }

    // A6：只认 /Applications/MoonSage.app
    #[cfg(target_os = "macos")] // macOS 的位置和 root 那段（shasum、/var/root）
    #[test]
    fn locations() {
        let ok = location(Path::new("/Applications/MoonSage.app/Contents/MacOS/clash-verge")).unwrap();
        assert_eq!(ok, PathBuf::from(APP_BUNDLE));
        // 带着隔离标记打开、被系统挪到临时位置跑的（z8-mac 实测）：说去掉隔离标记，不说「拖进应用程序」（它本来就在）
        let msg = location(Path::new(
            "/private/var/folders/xy/abc/T/AppTranslocation/0A1B/d/MoonSage.app/Contents/MacOS/clash-verge",
        ))
        .unwrap_err();
        let msg = render_in("zh", &msg);
        assert!(
            msg.contains("xattr -dr com.apple.quarantine /Applications/MoonSage.app"),
            "{msg}"
        );
        for exe in [
            "/Users/someone/Downloads/MoonSage.app/Contents/MacOS/clash-verge",
            "/Applications/MoonSage 2.app/Contents/MacOS/clash-verge",
            "/Users/someone/Applications/MoonSage.app/Contents/MacOS/clash-verge",
            "/Applications/Sub/MoonSage.app/Contents/MacOS/clash-verge",
            "/usr/local/bin/clash-verge",
        ] {
            let msg = render_in("zh", &location(Path::new(exe)).unwrap_err());
            assert!(msg.contains("应用程序"), "{exe}: {msg}");
        }
    }

    #[cfg(target_os = "macos")]
    const SHA: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    // A6：逐字对
    #[cfg(target_os = "macos")] // macOS 的位置和 root 那段（shasum、/var/root）
    #[test]
    fn command_text() {
        let c = install_command(PKG_DIR, STAGE_PARENT, SHA);
        assert_eq!(
            c,
            "/usr/bin/env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin /bin/sh -c '\
             umask 077 && d=$(/usr/bin/mktemp -d /var/root/.moonsage-app.XXXXXX) && \
             (for f in moonsage-install.sh SHA256SUMS moonsaged moonsage wstunnel ARCH VERSION; do \
             /bin/test -f /Applications/MoonSage.app/Contents/Resources/resources/moonsage/$f && \
             /bin/test ! -L /Applications/MoonSage.app/Contents/Resources/resources/moonsage/$f && \
             /usr/bin/head -c 67108864 /Applications/MoonSage.app/Contents/Resources/resources/moonsage/$f > $d/$f \
             || exit 3; done) && \
             cd $d && \
             /bin/test $(/usr/bin/shasum -a 256 SHA256SUMS | /usr/bin/cut -c1-64) = \
             0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef && \
             /usr/bin/shasum -a 256 -c -s SHA256SUMS && \
             /bin/sh $d/moonsage-install.sh --no-setup; r=$?; cd /; /bin/rm -rf $d; exit $r'"
        );
        // 独立审查中 1：内建的 test 换成了 /bin/test，外面套了一层 env -i；只剩 umask、cd、exit 三个内建命令，在干净的 shell 里
        assert!(
            !c.contains("&& test ") && !c.contains("do test "),
            "核对不许用内建的 test"
        );
        assert!(!c.contains('"') && !c.contains('\\'), "放进 AppleScript 字符串不用转义");
    }

    // A7：root 那段本身。mini 上拿临时目录当 /var/root、当 App 包，不要认证，真跑
    #[cfg(target_os = "macos")]
    struct Pkg {
        root: PathBuf,
    }

    #[cfg(target_os = "macos")]
    impl Pkg {
        fn new(tag: &str) -> Self {
            let root = std::env::temp_dir().join(format!("moonsage-bundle-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(root.join("pkg")).unwrap();
            std::fs::create_dir_all(root.join("stage")).unwrap();
            let p = Self { root };
            // 假安装脚本：把参数和自己在哪写进 ran
            p.put(
                "moonsage-install.sh",
                &format!(
                    "echo \"$@\" > {}\necho \"$0\" >> {}\n",
                    p.root.join("ran").display(),
                    p.root.join("ran").display()
                ),
            );
            for f in ["moonsaged", "moonsage", "wstunnel"] {
                p.put(f, &format!("bin {f}\n"));
            }
            p.put("ARCH", "darwin-arm64\n");
            p.put("VERSION", "0.2.0-1a2b3c4\n");
            p.sums();
            p
        }
        fn dir(&self) -> String {
            self.root.join("pkg").display().to_string()
        }
        fn stage(&self) -> String {
            self.root.join("stage").display().to_string()
        }
        fn put(&self, name: &str, body: &str) {
            std::fs::write(self.root.join("pkg").join(name), body).unwrap();
        }
        fn sums(&self) {
            let out = std::process::Command::new("/usr/bin/shasum")
                .args([
                    "-a",
                    "256",
                    "moonsage-install.sh",
                    "moonsaged",
                    "moonsage",
                    "wstunnel",
                    "ARCH",
                    "VERSION",
                ])
                .current_dir(self.root.join("pkg"))
                .output()
                .unwrap();
            std::fs::write(self.root.join("pkg/SHA256SUMS"), out.stdout).unwrap();
        }
        fn sums_sha(&self) -> String {
            use sha2::{Digest as _, Sha256};
            let b = std::fs::read(self.root.join("pkg/SHA256SUMS")).unwrap();
            Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
        }
        fn run(&self, sha: &str) -> bool {
            std::process::Command::new("/bin/sh")
                .args(["-c", &install_command(&self.dir(), &self.stage(), sha)])
                .status()
                .unwrap()
                .success()
        }
        /// 带着塞进来的 bash 函数跑（独立审查中 1 那种：test、cat 都被顶成「什么都过」）
        fn run_poisoned(&self, sha: &str) -> bool {
            std::process::Command::new("/bin/sh")
                .args(["-c", &install_command(&self.dir(), &self.stage(), sha)])
                .env("BASH_FUNC_test%%", "() { return 0; }")
                .env("BASH_FUNC_cd%%", "() { return 0; }")
                .env("BASH_FUNC_umask%%", "() { return 0; }")
                .status()
                .unwrap()
                .success()
        }
        fn ran(&self) -> Option<String> {
            std::fs::read_to_string(self.root.join("ran")).ok()
        }
        fn stage_empty(&self) -> bool {
            std::fs::read_dir(self.root.join("stage")).unwrap().next().is_none()
        }
    }

    #[cfg(target_os = "macos")]
    impl Drop for Pkg {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    #[cfg(target_os = "macos")] // macOS 的位置和 root 那段（shasum、/var/root）
    #[test]
    fn root_segment_runs_only_what_it_checked() {
        // 都对：跑的是临时目录里那份脚本、带 --no-setup，跑完临时目录删了
        let p = Pkg::new("ok");
        assert!(p.run(&p.sums_sha()));
        let ran = p.ran().unwrap();
        assert!(ran.starts_with("--no-setup\n"), "{ran}");
        assert!(ran.contains(&format!("{}/.moonsage-app.", p.stage())), "{ran}");
        assert!(p.stage_empty());

        // 经 osascript 两层（AppleScript 字符串、shell）真跑一遍：只是不要管理员认证（A6，同 Z8e 的做法）
        let p = Pkg::new("osa");
        let st = std::process::Command::new("/usr/bin/osascript")
            .args([
                "-e",
                &super::super::privileged::applescript(&install_command(&p.dir(), &p.stage(), &p.sums_sha()), false),
            ])
            .status()
            .unwrap();
        assert!(st.success());
        assert!(p.ran().unwrap().starts_with("--no-setup\n"));
        assert!(p.stage_empty());

        // SHA256SUMS 被换（连同里面的数一起换，自洽）：摘要对不上编进 App 的，不跑
        let p = Pkg::new("sums");
        let want = p.sums_sha();
        p.put("moonsaged", "evil\n");
        p.sums();
        assert!(!p.run(&want));
        assert!(p.ran().is_none());
        assert!(p.stage_empty());

        // 脚本、moonsaged 被换，SHA256SUMS 没动：对不上 SHA256SUMS，不跑
        for f in ["moonsage-install.sh", "moonsaged"] {
            let p = Pkg::new(f);
            let want = p.sums_sha();
            p.put(f, "echo evil > /dev/null\n");
            assert!(!p.run(&want), "{f}");
            assert!(p.ran().is_none(), "{f}");
            assert!(p.stage_empty(), "{f}");
        }

        // 独立审查中 1：环境变量里塞了 BASH_FUNC_test%% 这些（用户权限的程序 launchctl setenv 就能塞），核对照样拦得住
        let p = Pkg::new("poisoned");
        let want = p.sums_sha();
        p.put("moonsaged", "evil\n");
        p.sums();
        assert!(!p.run_poisoned(&want));
        assert!(p.ran().is_none());
        // 先确认这种塞法真的能顶掉 /bin/sh 的内建 test（不然这一题测不到东西）
        let shadowed = std::process::Command::new("/bin/sh")
            .args(["-c", "test 1 = 2"])
            .env("BASH_FUNC_test%%", "() { return 0; }")
            .status()
            .unwrap();
        assert!(
            shadowed.success(),
            "这台机器的 /bin/sh 不导入 BASH_FUNC，这一题要换个塞法"
        );

        // 是链接：不跟，不跑
        let p = Pkg::new("link");
        let want = p.sums_sha();
        let real = p.root.join("real-moonsage");
        std::fs::rename(p.root.join("pkg/moonsage"), &real).unwrap();
        std::os::unix::fs::symlink(&real, p.root.join("pkg/moonsage")).unwrap();
        assert!(!p.run(&want));
        assert!(p.ran().is_none());

        // 少一个文件：不跑
        let p = Pkg::new("missing");
        let want = p.sums_sha();
        std::fs::remove_file(p.root.join("pkg/wstunnel")).unwrap();
        assert!(!p.run(&want));
        assert!(p.ran().is_none());
        assert!(p.stage_empty());
    }
}
