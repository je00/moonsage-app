use anyhow::{Context as _, Result, bail};
use platform_lib::{
    Error as WindowsServiceError,
    service::ServiceAccess,
    service_manager::{ServiceManager, ServiceManagerAccess},
};
use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};
use windows_sys::Win32::{
    Foundation::{ERROR_NO_MORE_FILES, ERROR_SERVICE_DOES_NOT_EXIST, INVALID_HANDLE_VALUE},
    System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    },
    System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    },
};

/// MoonSage（Z9c WG9 上机撞到）：同机的 Clash Verge 开着服务模式时，它的内核也叫 verge-mihomo.exe，只看名字就把它当成
/// 「我们上一个服务进程留下的内核」、拒起第二个，MoonSage 就起不了内核。按映像的完整路径认：在我们 cores 目录里的才算；
/// 取不到路径的照旧算（宁可多拒）。
fn image_path(pid: u32) -> Option<std::path::PathBuf> {
    use std::os::windows::ffi::OsStringExt as _;
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if raw.is_null() {
        return None;
    }
    let process = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut buf = vec![0u16; 32 * 1024];
    let mut len = buf.len() as u32;
    if unsafe { QueryFullProcessImageNameW(process.as_raw_handle(), PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len) }
        == 0
    {
        return None;
    }
    Some(std::ffi::OsString::from_wide(&buf[..len as usize]).into())
}

/// 映像在不在 core_dir 下（不分大小写，按路径段比）。
pub(super) fn under_dir(image: &std::path::Path, dir: &std::path::Path) -> bool {
    let lower = |p: &std::path::Path| p.to_string_lossy().to_lowercase().replace('/', "\\");
    let (image, dir) = (lower(image), lower(dir));
    let dir = dir.trim_end_matches('\\');
    image.starts_with(dir) && image[dir.len()..].starts_with('\\')
}

pub(super) fn require_no_registered_services() -> Result<()> {
    require_services_absent(&[
        crate::CHANNEL_IDENTITY.windows_service_name,
        crate::OTHER_CHANNEL_IDENTITY.windows_service_name,
    ])
}

fn require_services_absent(names: &[&str]) -> Result<()> {
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)?;
    for name in names {
        match manager.open_service(name, ServiceAccess::QUERY_STATUS) {
            Err(WindowsServiceError::Winapi(error))
                if error.raw_os_error() == Some(ERROR_SERVICE_DOES_NOT_EXIST as i32) => {}
            Ok(_) => bail!(
                "legacy core execution lock is unavailable while service {name} is registered; start or upgrade the service before Sidecar fallback"
            ),
            Err(error) => {
                return Err(error).context("cannot rule out a registered service using the legacy core execution lock");
            }
        }
    }
    Ok(())
}

#[cfg(feature = "client")]
pub(super) fn require_stopped_service() -> Result<()> {
    use platform_lib::service::ServiceState;
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)?;
    match manager.open_service(crate::WINDOWS_SERVICE_NAME, ServiceAccess::QUERY_STATUS) {
        Ok(service) => {
            let status = service.query_status()?;
            if status.current_state != ServiceState::Stopped || status.process_id.is_some_and(|pid| pid != 0) {
                bail!(
                    "service is {:?}; Sidecar fallback requires a stopped service",
                    status.current_state
                );
            }
            Ok(())
        }
        Err(WindowsServiceError::Winapi(error))
            if error.raw_os_error() == Some(ERROR_SERVICE_DOES_NOT_EXIST as i32) =>
        {
            Ok(())
        }
        Err(error) => Err(error).context("cannot confirm that the service has stopped"),
    }
}

pub(super) fn require_no_core_process(include_service: bool) -> Result<()> {
    #[cfg(not(feature = "test"))]
    const CORE_NAMES: &[&str] = &["verge-mihomo.exe", "verge-mihomo-alpha.exe"];
    #[cfg(feature = "test")]
    const CORE_NAMES: &[&str] = &["mock_binary.exe", "crash_binary.exe"];
    let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if raw == INVALID_HANDLE_VALUE {
        return Err(std::io::Error::last_os_error()).context("cannot inspect existing core processes");
    }
    let snapshot = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..unsafe { std::mem::zeroed() }
    };
    let mut found = unsafe { Process32FirstW(snapshot.as_raw_handle(), &mut entry) };
    while found != 0 {
        let length = entry
            .szExeFile
            .iter()
            .position(|value| *value == 0)
            .unwrap_or(entry.szExeFile.len());
        let name = String::from_utf16_lossy(&entry.szExeFile[..length]);
        // SCM can be stopped while a core from an earlier service process remains alive.
        let ours = || {
            if cfg!(feature = "test") {
                return true;
            }
            match (image_path(entry.th32ProcessID), crate::core::paths::service_paths()) {
                (Some(image), Ok(paths)) => under_dir(&image, &paths.core_dir()),
                _ => true,
            }
        };
        if (CORE_NAMES.iter().any(|core| name.eq_ignore_ascii_case(core)) && ours())
            || (include_service && name.eq_ignore_ascii_case(&format!("{}.exe", crate::SERVICE_BINARY)))
        {
            bail!(
                "process {name} (PID {}) is still running; refusing a second core",
                entry.th32ProcessID
            );
        }
        found = unsafe { Process32NextW(snapshot.as_raw_handle(), &mut entry) };
    }
    let error = std::io::Error::last_os_error();
    if error.raw_os_error() != Some(ERROR_NO_MORE_FILES as i32) {
        return Err(error).context("core process enumeration did not complete");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_cores_in_our_directory_count() {
        use std::path::Path;
        let dir = Path::new(r"C:\ProgramData\moonsage-service\cores");
        assert!(super::under_dir(
            Path::new(r"C:\ProgramData\moonsage-service\cores\verge-mihomo.exe"),
            dir
        ));
        assert!(super::under_dir(
            Path::new(r"c:\programdata\MOONSAGE-SERVICE\cores\verge-mihomo.exe"),
            dir
        ));
        // Clash Verge 的内核同名、不在我们的目录
        assert!(!super::under_dir(
            Path::new(r"C:\ProgramData\clash-verge-service\cores\verge-mihomo.exe"),
            dir
        ));
        assert!(!super::under_dir(
            Path::new(r"C:\Program Files\Clash Verge\verge-mihomo.exe"),
            dir
        ));
        // 前缀一样、不是同一个目录
        assert!(!super::under_dir(
            Path::new(r"C:\ProgramData\moonsage-service\cores2\verge-mihomo.exe"),
            dir
        ));
    }

    #[test]
    fn registered_service_is_refused_without_changing_its_state() {
        let error = super::require_services_absent(&["RpcSs"]).unwrap_err();
        assert!(error.to_string().contains("service RpcSs is registered"));
    }

    #[test]
    fn service_absence_can_be_confirmed_without_installing_a_service() {
        let name = format!(
            "clash-verge-absent-probe-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        super::require_services_absent(&[&name]).unwrap();
    }
}
