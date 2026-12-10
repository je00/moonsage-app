// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。Windows 上要管理员的事（Z9c，moonsage 仓库 Z9 方案 D9、Z9c C5、C6）：UAC 起
// %ProgramFiles%\MoonSage\service\moonsage.exe --reply <号> <子命令…>，等它跑完取退出码，再读它写的回话文件
// %ProgramData%\MoonSage\replies\<号>.txt（只给提权的那个用户读）。参数和值由 privileged::Action::win_args 出、先核过；
// 这里只照 Windows 的规则加引号，不经 shell。
// 测试包（moonsage-e2e）里带 MOONSAGE_E2E_SUDO 起的 App 本身就是提权的（测试台用「最高权限」的计划任务起它）：直接起
// moonsage.exe，不弹 UAC，回话照样走文件。

use super::privileged::{Action, Outcome, outcome_win};
use super::tray_text::Text;
use std::ffi::OsStr;
use std::os::windows::ffi::{OsStrExt as _, OsStringExt as _};
use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};
use std::path::PathBuf;
use windows_sys::Win32::Foundation::{ERROR_CANCELLED, GetLastError, HANDLE};
use windows_sys::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoTaskMemFree,
};
use windows_sys::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
use windows_sys::Win32::UI::Shell::{
    FOLDERID_ProgramData, FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS,
    SHELLEXECUTEINFOW, SHGetKnownFolderPath, ShellExecuteExW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;
use windows_sys::core::GUID;

fn known_folder(id: &GUID, fallback: &str) -> PathBuf {
    let mut p: windows_sys::core::PWSTR = std::ptr::null_mut();
    let ok = unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT as u32, std::ptr::null_mut(), &mut p) } == 0;
    let out = if ok && !p.is_null() {
        let len = (0..).take_while(|&i| unsafe { *p.add(i) } != 0).count();
        PathBuf::from(std::ffi::OsString::from_wide(unsafe {
            std::slice::from_raw_parts(p, len)
        }))
    } else {
        PathBuf::from(fallback)
    };
    unsafe { CoTaskMemFree(p.cast()) };
    out
}

/// %ProgramFiles%\MoonSage\service（moonsaged.exe、moonsage.exe 在这里；位置从系统取，不读环境变量，同 Go 的 winpaths）。
pub fn service_dir() -> PathBuf {
    known_folder(&FOLDERID_ProgramFiles, r"C:\Program Files").join(r"MoonSage\service")
}

/// %ProgramData%\MoonSage\replies（moonsage 仓库 setup.Paths.Replies）。
fn replies_dir() -> PathBuf {
    known_folder(&FOLDERID_ProgramData, r"C:\ProgramData").join(r"MoonSage\replies")
}

/// 一个参数照 Windows 的命令行规则加引号（CommandLineToArgvW 的反过来，同派生特权服务 management.rs 的 windows_quote）。
pub(super) fn quote(value: &str) -> String {
    let mut out = String::from("\"");
    let mut slashes = 0usize;
    for c in value.chars() {
        if c == '\\' {
            slashes += 1;
            continue;
        }
        out.extend(std::iter::repeat_n(
            '\\',
            if c == '"' { slashes * 2 + 1 } else { slashes },
        ));
        slashes = 0;
        out.push(c);
    }
    out.extend(std::iter::repeat_n('\\', slashes * 2));
    out.push('"');
    out
}

/// 交给 moonsage.exe 的整行参数：--reply <号> 在最前面，后面是子命令（Z9c C5）。
pub(super) fn command_line(reply_id: &str, args: &[String]) -> String {
    std::iter::once("--reply")
        .chain(std::iter::once(reply_id))
        .chain(args.iter().map(String::as_str))
        .map(quote)
        .collect::<Vec<_>>()
        .join(" ")
}

/// 128 位随机号，小写十六进制（moonsage 的 winsec.ValidReplyID 认的样子）。
fn reply_id() -> Result<String, Text> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).map_err(|e| Text::with("moonsage.err.random", "error", e.to_string()))?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain([0]).collect()
}

/// UAC 起 exe，等它退出。Ok(None)：用户点了「否」；Ok(Some(退出码))：跑完了。
fn runas(exe: &std::path::Path, params: &str) -> Result<Option<u32>, Text> {
    let verb = wide(OsStr::new("runas"));
    let file = wide(exe.as_os_str());
    let parameters = wide(OsStr::new(params));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: verb.as_ptr(),
        lpFile: file.as_ptr(),
        lpParameters: parameters.as_ptr(),
        nShow: SW_HIDE,
        ..Default::default()
    };
    // ShellExecuteExW 可能把 runas 交给 COM 的外壳扩展
    unsafe {
        CoInitializeEx(
            std::ptr::null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        )
    };
    if unsafe { ShellExecuteExW(&mut info) } == 0 {
        let code = unsafe { GetLastError() };
        if code == ERROR_CANCELLED {
            return Ok(None);
        }
        return Err(
            Text::with("moonsage.privileged.startFailed", "program", exe.display().to_string())
                .and("error", std::io::Error::from_raw_os_error(code as i32).to_string()),
        );
    }
    if info.hProcess.is_null() {
        return Err(Text::plain("moonsage.privileged.win.uacNotStarted"));
    }
    let process = unsafe { OwnedHandle::from_raw_handle(info.hProcess) };
    unsafe { WaitForSingleObject(process.as_raw_handle() as HANDLE, INFINITE) };
    let mut code = 0u32;
    if unsafe { GetExitCodeProcess(process.as_raw_handle() as HANDLE, &mut code) } == 0 {
        return Err(Text::plain("moonsage.privileged.win.noExitCode"));
    }
    Ok(Some(code))
}

/// 测试包：App 本身是提权的，直接起，不弹 UAC。
#[cfg(feature = "moonsage-e2e")]
fn direct(exe: &std::path::Path, reply: &str, args: &[String]) -> Result<Option<u32>, Text> {
    use std::os::windows::process::CommandExt as _;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let st = std::process::Command::new(exe)
        .arg("--reply")
        .arg(reply)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| {
            Text::with("moonsage.privileged.startFailed", "program", exe.display().to_string())
                .and("error", e.to_string())
        })?;
    Ok(Some(st.code().unwrap_or(1) as u32))
}

/// 回话最多读这么多（moonsage.exe 存的不超过 64 KiB）。
const REPLY_MAX: u64 = 256 << 10;

/// 读回话文件（读完删不掉：只给读，不给删；moonsage.exe 下次跑时删 5 分钟以前的）。
fn read_reply(id: &str) -> Option<String> {
    read_reply_at(&replies_dir().join(format!("{id}.txt")))
}

/// 不跟链接地打开，核是普通文件、不是重解析点、属主是 SYSTEM 或 Administrators（moonsage.exe 提权建的）再读
/// （Z9c 第一轮审查低 3：安全本来靠 replies 目录只有 SY、BA 进得去，这里再核一道）。不对就当没有回话。
fn read_reply_at(path: &std::path::Path) -> Option<String> {
    use std::io::Read as _;
    use std::os::windows::fs::{MetadataExt as _, OpenOptionsExt as _};
    use windows_sys::Win32::Security::Authorization::SE_FILE_OBJECT;
    use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT};
    let f = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .ok()?;
    let m = f.metadata().ok()?;
    if !m.is_file() || m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return None;
    }
    if super::ctl_win::owned_by_admin(f.as_raw_handle() as HANDLE, SE_FILE_OBJECT) != Ok(true) {
        return None;
    }
    let mut b = Vec::new();
    f.take(REPLY_MAX).read_to_end(&mut b).ok()?;
    Some(String::from_utf8_lossy(&b).into_owned())
}

/// 弹 UAC、跑命令、取回话。带参数的先核，核不过不弹框。
pub fn run(action: &Action) -> Outcome {
    if let Err(e) = action.check() {
        return Outcome::Failed(e);
    }
    let args = match action.win_args() {
        Ok(a) => a,
        Err(e) => return Outcome::Failed(e),
    };
    let id = match reply_id() {
        Ok(id) => id,
        Err(e) => return Outcome::Failed(e),
    };
    let exe = super::privileged::moonsage_bin();
    if !exe.is_file() {
        return Outcome::Failed(Text::with(
            "moonsage.privileged.win.notInstalled",
            "program",
            exe.display().to_string(),
        ));
    }
    #[cfg(feature = "moonsage-e2e")]
    let ran = if std::env::var_os("MOONSAGE_E2E_SUDO").is_some() {
        direct(&exe, &id, &args)
    } else {
        runas(&exe, &command_line(&id, &args))
    };
    #[cfg(not(feature = "moonsage-e2e"))]
    let ran = runas(&exe, &command_line(&id, &args));
    match ran {
        Ok(None) => outcome_win(action, true, 0, None),
        Ok(Some(code)) => outcome_win(action, false, code, read_reply(&id).as_deref()),
        Err(e) => Outcome::Failed(e),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// 审查低 3：属主是 Administrators 的普通文件才读；属主换成本用户、符号链接都当没有回话。
    /// 设属主要提权（虚拟机上 WA1 那样跑）；没提权设不成就跳过。
    #[test]
    fn reply_needs_admin_owner() {
        use std::process::Command;
        let dir = std::env::temp_dir().join(format!("moonsage-reply-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("r.txt");
        std::fs::write(&file, "导入失败：端口不对").unwrap();
        let owner = |who: &str| {
            Command::new("icacls")
                .arg(&file)
                .args(["/setowner", who])
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false)
        };
        if !owner("*S-1-5-32-544") {
            eprintln!("设不了属主（没提权？）：跳过");
            return;
        }
        assert_eq!(read_reply_at(&file).as_deref(), Some("导入失败：端口不对"));
        let link = dir.join("link.txt");
        if std::os::windows::fs::symlink_file(&file, &link).is_ok() {
            assert_eq!(read_reply_at(&link), None, "符号链接要当没有");
        }
        let me = std::env::var("USERNAME").unwrap();
        assert!(owner(&me), "属主设回本用户");
        assert_eq!(read_reply_at(&file), None, "属主不是 SYSTEM、Administrators 要当没有");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn quoting() {
        assert_eq!(quote("path"), "\"path\"");
        assert_eq!(
            quote(r"C:\Users\张三\Downloads\a b-main.conf"),
            r#""C:\Users\张三\Downloads\a b-main.conf""#
        );
        assert_eq!(quote(r"C:\dir\"), r#""C:\dir\\""#);
        assert_eq!(quote(r#"a"b"#), r#""a\"b""#);
    }

    #[test]
    fn reply_comes_first() {
        let line = command_line(
            "0123456789abcdef0123456789abcdef",
            &["killswitch".into(), "pause".into(), "5".into()],
        );
        assert_eq!(
            line,
            r#""--reply" "0123456789abcdef0123456789abcdef" "killswitch" "pause" "5""#
        );
    }

    #[test]
    fn reply_id_shape() {
        let id = reply_id().unwrap_or_default();
        assert_eq!(id.len(), 32);
        assert!(id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
    }
}
