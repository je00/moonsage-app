// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。App 自己的设置：数据目录里的 moonsage.json（0600），不往上游的 IVerge 里加字段
// （加了要登记进 verge_registry!，每月合上游冲突；Z8d 方案第一节 10）。

use super::guard::Facts;
use anyhow::{Context as _, Result};
use clash_verge_logging::{Type, logging};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::io::Write as _;
use std::path::{Path, PathBuf};

pub const FILE: &str = "moonsage.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// 自动配置开没开（默认开，设计 6.5）
    pub auto_config: bool,
    /// 本机订阅（本节点那份）在订阅列表里的 uid
    pub subscription_uid: Option<String>,
    /// 上一份事实（app 回话去掉订阅地址、在家名字）：App 刚起、moonsaged 没回话时保底层用它
    pub facts: Option<Facts>,
    /// 首次运行向导点过「以后再说」（Z8e）：不再自动进向导，「内网」页、设置块的入口照旧在
    pub wizard_dismissed: bool,
    /// 从 Clash Verge 导入过的订阅：它那边的 uid → 我们这边的 uid（Z8g：再导一次不重复）
    pub clash_verge_imported: std::collections::BTreeMap<String, String>,
    /// 「升级 MoonSage 服务」提示过的那个 App 带的版本（Z8g：每个版本只主动提示一次）
    pub upgrade_prompted: Option<String>,
    /// 上次运行临时借的 mixed 口（设置里的口被占时借的，上游不落盘）：下次启动认上次留下的系统代理用（Z8j）
    pub borrowed_mixed_port: Option<u16>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            auto_config: true,
            subscription_uid: None,
            facts: None,
            wizard_dismissed: false,
            clash_verge_imported: std::collections::BTreeMap::new(),
            upgrade_prompted: None,
            borrowed_mixed_port: None,
        }
    }
}

/// 读：文件不在或读不懂都当默认（读不懂记一行，下次写时覆盖）。
pub fn load_from(path: &Path) -> Settings {
    match std::fs::read(path) {
        Ok(b) => serde_json::from_slice(&b).unwrap_or_else(|e| {
            logging!(
                warn,
                Type::Config,
                "Cannot parse {} ({e}); using defaults",
                path.display()
            );
            Settings::default()
        }),
        Err(_) => Settings::default(),
    }
}

/// 写：先写临时文件、落盘、再改名；0600。
pub fn save_to(path: &Path, s: &Settings) -> Result<()> {
    #[cfg(unix)]
    use std::os::unix::fs::OpenOptionsExt as _;
    let dir = path
        .parent()
        .with_context(|| super::tray_text::Text::plain("moonsage.err.settingsNoDir").render())?;
    std::fs::create_dir_all(dir)?;
    // 进程号加计数：同一进程里几处同时写也不共用一个临时文件（Z8j 复审低 6）
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = dir.join(format!(".{FILE}.{}.{seq}", std::process::id()));
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    // Windows：App 的数据目录在用户自己的配置目录下，默认只有本人能读
    #[cfg(unix)]
    o.mode(0o600);
    let mut f = o.open(&tmp)?;
    f.write_all(&serde_json::to_vec_pretty(s)?)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)?;
    Ok(())
}

static CACHE: RwLock<Option<Settings>> = RwLock::new(None);

fn path() -> Result<PathBuf> {
    Ok(crate::utils::dirs::app_home_dir()?.join(FILE))
}

/// 现在的设置（第一次读盘）。
pub fn get() -> Settings {
    let cached = CACHE.read().clone();
    if let Some(s) = cached {
        return s;
    }
    let s = path().map(|p| load_from(&p)).unwrap_or_default();
    *CACHE.write() = Some(s.clone());
    s
}

/// 读、改、存整段串起来（Z8j 复审低 6）：两处同时改不会一处盖掉另一处。
static UPDATE: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

/// 改一处并存盘；没变不写。
pub fn update(f: impl FnOnce(&mut Settings)) -> Result<Settings> {
    let _one_at_a_time = UPDATE.lock();
    let old = get();
    let mut new = old.clone();
    f(&mut new);
    if new != old {
        save_to(&path()?, &new)?;
        *CACHE.write() = Some(new.clone());
    }
    Ok(new)
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt as _;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ms-settings-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d.join(FILE)
    }

    #[test]
    fn missing_or_broken_file_is_default_auto_on() {
        let p = tmp("missing");
        assert_eq!(load_from(&p), Settings::default());
        assert!(load_from(&p).auto_config);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, b"{not json").unwrap();
        assert_eq!(load_from(&p), Settings::default());
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }

    #[test]
    fn saves_0600_and_reads_back() {
        let p = tmp("save");
        let s = Settings {
            auto_config: false,
            subscription_uid: Some("R1".into()),
            facts: Some(Facts {
                iface: "utun4".into(),
                ..Facts::default()
            }),
            wizard_dismissed: true,
            clash_verge_imported: [("rA".to_string(), "R1".to_string())].into(),
            upgrade_prompted: Some("0.2.0-1a2b3c4".into()),
            borrowed_mixed_port: Some(7898),
        };
        save_to(&p, &s).unwrap();
        assert_eq!(load_from(&p), s);
        let mode = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }
}
