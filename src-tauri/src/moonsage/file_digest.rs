// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。文件的 sha256，照文件缓存（92b 复看低 N5）：Linux 的设置页开着时每几秒比一次 deb 里的
// /usr/bin/moonsage-service、/usr/bin/moonsage-mihomo（几十 MB）。照设备号、inode、大小、修改时间、ctime 缓存，变了才重算
// （ctime 普通用户改不了；这两个文件都是 root 的）。特权服务那边同样的做法在它的 core/installation.rs。
#![cfg_attr(not(target_os = "linux"), allow(dead_code))] // 只有 Linux 调；unix 上都测

#[cfg(unix)] // 模块本身只给 unix 编（mod.rs）；这里照 WA1 的结构题再写一遍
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
static COMPUTED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// 前后各取一次 metadata：算的过程中文件变了就不记（下次重算）。
pub fn sha256(path: &Path) -> anyhow::Result<String> {
    let before = key(path)?;
    if let Ok(cache) = CACHE.lock()
        && let Some((_, _, sum)) = cache.iter().find(|(p, k, _)| p == path && *k == before)
    {
        return Ok(sum.clone());
    }
    let sum = clash_verge_service_ipc::management::sha256_file(path)?;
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
        let dir = std::env::temp_dir().join(format!("ms-app-digest-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("moonsage-mihomo");
        std::fs::write(&f, b"aaaa").unwrap();
        let a = sha256(&f).unwrap();
        let n = COMPUTED.load(Ordering::Relaxed);
        assert_eq!(sha256(&f).unwrap(), a);
        assert_eq!(COMPUTED.load(Ordering::Relaxed), n, "没变就不重算");
        // 同样大小、内容不同（装了新 deb）：重算
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&f, b"bbbb").unwrap();
        let b = sha256(&f).unwrap();
        assert_ne!(a, b);
        assert_eq!(b, clash_verge_service_ipc::management::sha256_file(&f).unwrap());
        // dpkg 那样 rename 换上（inode 变了）
        let g = dir.join("new");
        std::fs::write(&g, b"cccc").unwrap();
        std::fs::rename(&g, &f).unwrap();
        assert_eq!(
            sha256(&f).unwrap(),
            clash_verge_service_ipc::management::sha256_file(&f).unwrap()
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
