// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。Windows 上连 moonsaged 的控制口（Z9c，moonsage 仓库 Z9 方案 D3）：命名管道，一问一行、一答一行，
// 协议和 macOS 的 Unix 套接字一样（ctl.rs）。连之前、连上以后各核一样：
//   - 按 SECURITY_IDENTIFICATION 级别连：默认的匿名级，服务端取不到身份，什么命令都会被拒；
//   - 管道的属主是 SYSTEM 或 Administrators（同 Go 的 ctl.dial）；
//   - 管道另一头的进程是 SCM 登记的 MoonSage 服务、账户是 LocalSystem：防假冒的 moonsaged 骗走登记码。
// 桌面会话里没提权的 App 读得到服务的配置和进程号（新注册的服务默认给交互登录用户读，Z9c 上机 e5）。
// 读写在另一条线程里做、等 timeout，到点 CancelSynchronousIo（同步的管道句柄不认超时）。

use super::ctl::{CtlError, io_error, read_reply};
use super::tray_text::Text;
use std::ffi::OsStr;
use std::fs::File;
use std::io::Write as _;
use std::os::windows::ffi::OsStrExt as _;
use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};
use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_PIPE_BUSY, GetLastError, HANDLE, INVALID_HANDLE_VALUE, LocalFree,
};
use windows_sys::Win32::Security::Authorization::{GetSecurityInfo, SE_KERNEL_OBJECT, SE_OBJECT_TYPE};
use windows_sys::Win32::Security::{
    IsWellKnownSid, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, WinBuiltinAdministratorsSid,
    WinLocalSystemSid,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_GENERIC_READ, FILE_GENERIC_WRITE, OPEN_EXISTING, SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT,
};
use windows_sys::Win32::System::IO::CancelSynchronousIo;
use windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId;
use windows_sys::Win32::System::Services::{
    CloseServiceHandle, OpenSCManagerW, OpenServiceW, QUERY_SERVICE_CONFIGW, QueryServiceConfigW, QueryServiceStatusEx,
    SC_HANDLE, SC_MANAGER_CONNECT, SC_STATUS_PROCESS_INFO, SERVICE_QUERY_CONFIG, SERVICE_QUERY_STATUS,
    SERVICE_STATUS_PROCESS,
};

/// moonsaged 在 SCM 里的服务名（moonsage 仓库 winsec.ServiceName）。
const SERVICE: &str = "MoonSage";

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain([0]).collect()
}

/// 连上、写一问、读一答，全程最多 timeout。
pub(super) fn exchange(pipe: &Path, req: &str, timeout: Duration) -> Result<String, CtlError> {
    let deadline = Instant::now() + timeout;
    let handle = open(pipe, deadline)?;
    check_owner(&handle)?;
    check_server(&handle)?;
    let mut file = File::from(handle);
    let req = req.to_owned();
    let (tx, rx) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        let r = file
            .write_all(req.as_bytes())
            .map_err(|e| io_error(&e))
            .and_then(|()| read_reply(&file));
        let _ = tx.send(r);
    });
    let left = deadline.saturating_duration_since(Instant::now());
    match rx.recv_timeout(left) {
        Ok(r) => r,
        Err(_) => {
            // 卡在同步读写里：取消它，线程跟着出来、句柄跟着关
            unsafe { CancelSynchronousIo(worker.as_raw_handle() as HANDLE) };
            Err(CtlError::NoReply)
        }
    }
}

fn open(pipe: &Path, deadline: Instant) -> Result<OwnedHandle, CtlError> {
    let name = wide(pipe.as_os_str());
    loop {
        let h = unsafe {
            CreateFileW(
                name.as_ptr(),
                FILE_GENERIC_READ | FILE_GENERIC_WRITE,
                0,
                std::ptr::null(),
                OPEN_EXISTING,
                SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                std::ptr::null_mut(),
            )
        };
        if h != INVALID_HANDLE_VALUE {
            return Ok(unsafe { OwnedHandle::from_raw_handle(h) });
        }
        let code = unsafe { GetLastError() };
        if code == ERROR_PIPE_BUSY && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        return Err(open_error(code));
    }
}

/// 打开管道失败的系统错误码换成给人看的那几种。
pub(super) const fn open_error(code: u32) -> CtlError {
    match code {
        ERROR_FILE_NOT_FOUND => CtlError::NotRunning,
        ERROR_ACCESS_DENIED => CtlError::NoPermission,
        ERROR_PIPE_BUSY => CtlError::NoReply,
        _ => CtlError::NotRunning,
    }
}

/// 句柄指的对象（管道、文件）属主是不是 SYSTEM 或 Administrators；读不了属主回错误码。回话文件也用（privileged_win.rs）。
pub(super) fn owned_by_admin(h: HANDLE, kind: SE_OBJECT_TYPE) -> Result<bool, u32> {
    let mut owner: PSID = std::ptr::null_mut();
    let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    let rc = unsafe {
        GetSecurityInfo(
            h,
            kind,
            OWNER_SECURITY_INFORMATION,
            &mut owner,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut sd,
        )
    };
    if rc != 0 {
        return Err(rc);
    }
    let ok = unsafe {
        IsWellKnownSid(owner, WinLocalSystemSid) != 0 || IsWellKnownSid(owner, WinBuiltinAdministratorsSid) != 0
    };
    unsafe { LocalFree(sd) };
    Ok(ok)
}

fn check_owner(h: &OwnedHandle) -> Result<(), CtlError> {
    match owned_by_admin(h.as_raw_handle() as HANDLE, SE_KERNEL_OBJECT) {
        Ok(true) => Ok(()),
        Ok(false) => Err(not_service(Text::plain("moonsage.err.ctl.win.pipeOwner"))),
        Err(rc) => Err(not_service(Text::with(
            "moonsage.err.ctl.win.pipeOwnerUnreadable",
            "code",
            rc.to_string(),
        ))),
    }
}

fn not_service(why: Text) -> CtlError {
    CtlError::NotService(why.render())
}

struct Sc(SC_HANDLE);

impl Drop for Sc {
    fn drop(&mut self) {
        unsafe { CloseServiceHandle(self.0) };
    }
}

/// SCM 里有没有 MoonSage 服务（向导的「服务装了没有」；import、enroll 才注册，Z9c C1）。
pub(super) fn service_registered() -> bool {
    let scm = unsafe { OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_CONNECT) };
    if scm.is_null() {
        return false;
    }
    let scm = Sc(scm);
    let name = wide(OsStr::new(SERVICE));
    let svc = unsafe { OpenServiceW(scm.0, name.as_ptr(), SERVICE_QUERY_STATUS) };
    if svc.is_null() {
        return false;
    }
    drop(Sc(svc));
    true
}

/// 管道另一头的进程号要等于 SCM 里 MoonSage 服务的进程号，服务的账户要是 LocalSystem。
fn check_server(h: &OwnedHandle) -> Result<(), CtlError> {
    let mut pid = 0u32;
    if unsafe { GetNamedPipeServerProcessId(h.as_raw_handle() as HANDLE, &mut pid) } == 0 {
        return Err(not_service(Text::plain("moonsage.err.ctl.win.pipePid")));
    }
    let scm = unsafe { OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_CONNECT) };
    if scm.is_null() {
        return Err(not_service(Text::plain("moonsage.err.ctl.win.scm")));
    }
    let scm = Sc(scm);
    let name = wide(OsStr::new(SERVICE));
    let svc = unsafe { OpenServiceW(scm.0, name.as_ptr(), SERVICE_QUERY_STATUS | SERVICE_QUERY_CONFIG) };
    if svc.is_null() {
        return Err(not_service(Text::with(
            "moonsage.err.ctl.win.noService",
            "service",
            SERVICE,
        )));
    }
    let svc = Sc(svc);
    let mut st = SERVICE_STATUS_PROCESS::default();
    let mut need = 0u32;
    if unsafe {
        QueryServiceStatusEx(
            svc.0,
            SC_STATUS_PROCESS_INFO,
            (&raw mut st).cast(),
            size_of::<SERVICE_STATUS_PROCESS>() as u32,
            &mut need,
        )
    } == 0
    {
        return Err(not_service(Text::plain("moonsage.err.ctl.win.status")));
    }
    let account = service_account(&svc)?;
    service_matches(pid, st.dwProcessId, &account).map_err(not_service)
}

fn service_account(svc: &Sc) -> Result<String, CtlError> {
    let mut need = 0u32;
    unsafe { QueryServiceConfigW(svc.0, std::ptr::null_mut(), 0, &mut need) };
    // 按 u64 对齐分配（QUERY_SERVICE_CONFIGW 里有指针）
    let mut buf = vec![0u64; (need as usize).div_ceil(8).max(1)];
    let cfg = buf.as_mut_ptr().cast::<QUERY_SERVICE_CONFIGW>();
    if unsafe { QueryServiceConfigW(svc.0, cfg, (buf.len() * 8) as u32, &mut need) } == 0 {
        return Err(not_service(Text::plain("moonsage.err.ctl.win.config")));
    }
    let p = unsafe { (*cfg).lpServiceStartName };
    if p.is_null() {
        return Ok(String::new());
    }
    let len = (0..).take_while(|&i| unsafe { *p.add(i) } != 0).count();
    Ok(String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, len) }))
}

/// 纯判断（单元题测）：进程号对得上、账户是 LocalSystem。
pub(super) fn service_matches(pipe_pid: u32, service_pid: u32, account: &str) -> Result<(), Text> {
    if service_pid == 0 {
        return Err(Text::with("moonsage.err.ctl.win.notRunning", "service", SERVICE));
    }
    if pipe_pid != service_pid {
        return Err(Text::with("moonsage.err.ctl.win.pidMismatch", "service", SERVICE)
            .and("pipePid", pipe_pid.to_string())
            .and("servicePid", service_pid.to_string()));
    }
    let a = account.trim();
    if !(a.eq_ignore_ascii_case("LocalSystem") || a.eq_ignore_ascii_case(r"NT AUTHORITY\SYSTEM")) {
        return Err(Text::with("moonsage.err.ctl.win.account", "service", SERVICE).and("account", a));
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn server_must_be_the_service() {
        assert!(service_matches(42, 42, "LocalSystem").is_ok());
        assert!(service_matches(42, 42, r"nt authority\system").is_ok());
        let e = service_matches(42, 43, "LocalSystem").unwrap_err();
        assert_eq!(e.key, "moonsage.err.ctl.win.pidMismatch");
        assert!(e.args.contains(&("pipePid", "42".to_owned())), "{e:?}");
        assert_eq!(
            service_matches(42, 0, "LocalSystem").unwrap_err().key,
            "moonsage.err.ctl.win.notRunning"
        );
        assert_eq!(
            service_matches(42, 42, r".\moonsage").unwrap_err().key,
            "moonsage.err.ctl.win.account"
        );
    }

    #[test]
    fn open_errors() {
        assert_eq!(open_error(ERROR_FILE_NOT_FOUND), CtlError::NotRunning);
        assert_eq!(open_error(ERROR_ACCESS_DENIED), CtlError::NoPermission);
        assert_eq!(open_error(ERROR_PIPE_BUSY), CtlError::NoReply);
    }
}
