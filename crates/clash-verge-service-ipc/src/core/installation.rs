use crate::core::runtime_generation::approved_core_copy;
use crate::core::trusted_core_location::require_trusted_core_location;
use crate::core::{
    desired::{load_active_owner, load_owner_desired_state},
    manager::CORE_MANAGER,
    paths::service_paths,
};
use crate::{CoreAvailability, CoreInspection, CoreRequirement, InstallationStatus, ProtocolInfo};
use std::path::Path;

#[cfg_attr(all(target_os = "linux", not(test)), allow(dead_code))] // Linux 上服务端拆成 busy + report 调
pub(super) async fn inspect(
    requirements: &[CoreRequirement],
    include_service_digest: bool,
) -> anyhow::Result<InstallationStatus> {
    let occupancy = occupancy().await?;
    report(requirements, include_service_digest, occupancy).await
}

pub(super) struct Occupancy {
    /// This service runs, restores or still reserves a core.
    managed: bool,
    /// Also true while someone else, such as an App Sidecar, reserves core execution.
    busy: bool,
}

/// 内核忙不忙（在恢复、在跑、有人占着执行守卫）。调用方拿着生命周期锁问。
pub(super) async fn occupancy() -> anyhow::Result<Occupancy> {
    let recovering = match load_active_owner().await? {
        Some(owner) => load_owner_desired_state(&owner.owner_key).await?.core_should_be_running,
        None => false,
    };
    let managed = recovering || CORE_MANAGER.lock().await.occupies_execution().await;
    Ok(Occupancy {
        managed,
        busy: managed || crate::execution::CoreExecutionGuard::is_held()?,
    })
}

/// 算摘要、拼回答。MoonSage（92b 复看低 N5）：Linux 上服务端在锁外调它，摘要按文件缓存（`digest`）。
pub(super) async fn report(
    requirements: &[CoreRequirement],
    include_service_digest: bool,
    occupancy: Occupancy,
) -> anyhow::Result<InstallationStatus> {
    anyhow::ensure!(requirements.len() <= 2, "at most two cores can be inspected");
    let running_core_matches = include_service_digest
        && super::launch::running_core_matches(requirements, occupancy.managed)
            .await
            .unwrap_or(false);
    let requirements = requirements.to_vec();
    tokio::task::spawn_blocking(move || {
        let directory = service_paths()?.core_dir();
        let cores = requirements
            .iter()
            .map(|required| {
                let availability = inspect_core(&directory, required);
                CoreInspection {
                    name: required.name.clone(),
                    availability,
                }
            })
            .collect();
        let service_sha256 = if include_service_digest {
            digest(&std::env::current_exe()?)?
        } else {
            String::new()
        };
        Ok(InstallationStatus {
            running_service_matches: include_service_digest && super::launch::matches(&service_sha256),
            running_core_matches,
            service_sha256,
            protocol: ProtocolInfo::current(),
            cores,
            core_busy: occupancy.busy,
        })
    })
    .await?
}

fn inspect_core(directory: &Path, required: &CoreRequirement) -> CoreAvailability {
    // MoonSage（92）：名字照 CORE_STEMS（Linux 上是 moonsage-mihomo）
    let allowed = crate::CORE_STEMS.map(|stem| format!("{stem}{}", std::env::consts::EXE_SUFFIX));
    if !allowed.contains(&required.name) {
        return CoreAvailability::Rejected {
            reason: "unsupported core name".into(),
        };
    }
    let requested = directory.join(&required.name);
    if matches!(std::fs::symlink_metadata(&requested), Err(error) if error.kind() == std::io::ErrorKind::NotFound) {
        return CoreAvailability::Missing;
    }
    let result = (|| -> anyhow::Result<CoreAvailability> {
        let approved = approved_core_copy(directory, &requested)?;
        require_trusted_core_location(&approved)?;
        if let Some(expected) = &required.sha256 {
            anyhow::ensure!(
                expected.len() == 64 && expected.bytes().all(|c| c.is_ascii_hexdigit()),
                "invalid SHA-256"
            );
            if digest(&approved)? != expected.to_ascii_lowercase() {
                return Ok(CoreAvailability::DigestMismatch);
            }
        }
        Ok(CoreAvailability::Ready)
    })();
    result.unwrap_or_else(|error| CoreAvailability::Rejected {
        reason: error.to_string(),
    })
}

/// 文件的 sha256。MoonSage（92b 复看低 N5）：Linux 上 App 的设置页开着时每几秒问一次，服务程序、内核几十 MB；照文件的
/// 设备号、inode、大小、修改时间、ctime 缓存，变了才重算（ctime 普通用户改不了；服务程序、cores 都是 root 的）。别的平台照旧每次算。
fn digest(path: &Path) -> anyhow::Result<String> {
    #[cfg(target_os = "linux")]
    return file_digest::cached(path);
    #[cfg(not(target_os = "linux"))]
    crate::management::sha256_file(path)
}

#[cfg(unix)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))] // 只有 Linux 用；unix 上都测
pub(crate) mod file_digest {
    use std::os::unix::fs::MetadataExt as _;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    struct Key {
        dev: u64,
        ino: u64,
        len: u64,
        mtime: (i64, i64),
        ctime: (i64, i64),
    }

    fn key(path: &Path) -> std::io::Result<Key> {
        let m = std::fs::metadata(path)?;
        Ok(Key {
            dev: m.dev(),
            ino: m.ino(),
            len: m.len(),
            mtime: (m.mtime(), m.mtime_nsec()),
            ctime: (m.ctime(), m.ctime_nsec()),
        })
    }

    static CACHE: Mutex<Vec<(PathBuf, Key, String)>> = Mutex::new(Vec::new());
    #[cfg(test)]
    pub(crate) static COMPUTED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

    /// 前后各取一次 metadata：算的过程中文件变了就不记（下次重算）。
    pub(crate) fn cached(path: &Path) -> anyhow::Result<String> {
        let before = key(path)?;
        if let Ok(cache) = CACHE.lock()
            && let Some((_, _, sum)) = cache.iter().find(|(p, k, _)| p == path && *k == before)
        {
            return Ok(sum.clone());
        }
        let sum = crate::management::sha256_file(path)?;
        #[cfg(test)]
        COMPUTED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if key(path)? == before
            && let Ok(mut cache) = CACHE.lock()
        {
            cache.retain(|(p, _, _)| p != path);
            cache.truncate(15);
            cache.push((path.to_path_buf(), before, sum.clone()));
        }
        Ok(sum)
    }

    #[cfg(test)]
    #[allow(clippy::unwrap_used)]
    mod tests {
        use super::*;
        use std::sync::atomic::Ordering;

        #[test]
        fn recomputes_only_when_the_file_changes() {
            let dir = std::env::temp_dir().join(format!("ms-digest-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let f = dir.join("core");
            std::fs::write(&f, b"aaaa").unwrap();
            let a = cached(&f).unwrap();
            let n = COMPUTED.load(Ordering::Relaxed);
            assert_eq!(cached(&f).unwrap(), a);
            assert_eq!(COMPUTED.load(Ordering::Relaxed), n, "没变就不重算");
            // 同样大小、内容不同：ctime、mtime 变了，重算
            std::thread::sleep(std::time::Duration::from_millis(20));
            std::fs::write(&f, b"bbbb").unwrap();
            let b = cached(&f).unwrap();
            assert_ne!(a, b);
            assert_eq!(b, crate::management::sha256_file(&f).unwrap());
            // 换成另一个文件（rename 换上，inode 变了）
            let g = dir.join("new");
            std::fs::write(&g, b"cccc").unwrap();
            std::fs::rename(&g, &f).unwrap();
            assert_eq!(cached(&f).unwrap(), crate::management::sha256_file(&f).unwrap());
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::inspect;
    use crate::core::auth::AuthenticatedOwner;
    use crate::core::desired::{clear_active_owner, persist_active_owner, persist_owner_core_started};
    use crate::{ClashConfig, OwnerIdentity, execution::CoreExecutionGuard};
    use serial_test::serial;

    // The App keeps its own user-level core running while it installs the service.
    #[tokio::test]
    #[serial]
    async fn sidecar_execution_does_not_fail_the_installed_service() -> anyhow::Result<()> {
        let _sidecar = CoreExecutionGuard::acquire()?;
        let status = inspect(&[], true).await?;
        assert!(status.core_busy, "a Sidecar still occupies core execution");
        assert!(status.running_core_matches, "the service manages no core to replace");
        Ok(())
    }

    #[tokio::test]
    #[serial]
    async fn unrestored_service_core_does_not_match() -> anyhow::Result<()> {
        let owner = AuthenticatedOwner {
            key: "90020".into(),
            identity: OwnerIdentity::Unix { uid: 90_020, gid: 20 },
            app_data_root: std::env::temp_dir(),
        };
        persist_owner_core_started(&owner, &ClashConfig::default()).await?;
        persist_active_owner(&owner).await?;
        let status = inspect(&[], true).await;
        clear_active_owner().await?;
        let status = status?;
        assert!(status.core_busy);
        assert!(!status.running_core_matches);
        Ok(())
    }
}
