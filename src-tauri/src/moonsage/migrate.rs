// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。从 Clash Verge 迁过来（Z8g，Z8g 方案第一节 4、10，决定 6）：
// - Clash Verge 的数据目录、开机自启文件、进程在哪，只写在这里；
// - 它开着时 App 不起内核（两个会抢端口和虚拟网卡），只认路径、不杀它；
// - 导入只读它的目录，先排出一份计划（纯函数，能离线测），再照计划用上游的接口逐项加；
// - 订阅地址带令牌：不进日志、不进给人看的结果。

use super::tray_text::Text;
use serde::Serialize;
use serde_yaml_ng::{Mapping, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Clash Verge 的数据目录（相对家目录）。
#[cfg(target_os = "macos")]
pub const DATA_DIR: &str = "Library/Application Support/io.github.clash-verge-rev.clash-verge-rev";
/// Linux（92 E6）：XDG 数据目录下，同名（真机核过：profiles.yaml、verge.yaml、config.yaml、profiles/ 都在）。
#[cfg(target_os = "linux")]
pub const DATA_DIR: &str = ".local/share/io.github.clash-verge-rev.clash-verge-rev";
/// Windows：%APPDATA%（漫游）下，同名（Z9c 上机 cvx 核过；里面的几份文件和 macOS 一样）。
#[cfg(windows)]
pub const DATA_DIR: &str = r"AppData\Roaming\io.github.clash-verge-rev.clash-verge-rev";
/// Clash Verge 的开机自启（tauri-plugin-autostart 的 LaunchAgent，标签是它的 identifier；相对家目录）。
pub const AUTOSTART: &str = "Library/LaunchAgents/io.github.clash-verge-rev.clash-verge-rev.plist";
/// 关它的开机自启时，那个文件挪到我们数据目录里的这个名字（决定 6：留底，能挪回去）。
pub const AUTOSTART_KEPT: &str = "clash-verge-autostart.plist";

/// 它在跑时进程表里会有的路径：它的主程序和 App 里的内核、它的服务起的内核。它的 helper 不在这里（那个一直在）。
#[cfg(target_os = "macos")]
const RUNNING_MARKS: [&str; 2] = [
    "/Clash Verge.app/",
    "/Library/Application Support/clash-verge-service/cores/",
];

/// 跟着订阅走的几样（PrfOption 的键），导进来时换成新 uid。
const CHAIN: [&str; 5] = ["merge", "script", "rules", "proxies", "groups"];

/// verge.yaml 里导的键（第一节 10 那张表）。别的一律不导：虚拟网卡、DNS、内核选择、自动更新、startup_script、
/// WebDAV、托盘图标、外部控制……
const VERGE_KEYS: [&str; 51] = [
    // 外观、首页、托盘显示
    "language",
    "theme_mode",
    "theme_setting",
    "start_page",
    "traffic_graph",
    "enable_memory_usage",
    "enable_group_icon",
    "notice_position",
    "collapse_navbar",
    "home_cards",
    "proxy_layout_column",
    "enable_hover_jump_navigator",
    "hover_jump_navigator_delay",
    "pause_render_traffic_stats_on_blur",
    "tray_event",
    "enable_tray_speed",
    "tray_proxy_groups_display_mode",
    "tray_inline_outbound_modes",
    "enable_auto_light_weight_mode",
    "auto_light_weight_minutes",
    // 热键、测速、连接
    "enable_global_hotkey",
    "hotkeys",
    "auto_close_connection",
    "default_latency_test",
    "default_latency_timeout",
    "enable_auto_delay_detection",
    "auto_delay_detection_interval_minutes",
    "test_list",
    "web_ui_list",
    // 日志
    "auto_log_clean",
    "app_log_level",
    "app_log_max_size",
    "app_log_max_count",
    // 系统代理
    "enable_system_proxy",
    "system_proxy_bypass",
    "use_default_bypass",
    "enable_bypass_check",
    "enable_proxy_guard",
    "proxy_guard_duration",
    "proxy_auto_config",
    "pac_file_content",
    "proxy_host",
    // 开机自启（Clash Verge 那边的由导入卡上的选项关，决定 6）
    "enable_auto_launch",
    "enable_silent_start",
    // 端口（两个同时开会撞，起内核前另拦，第一节 4）
    "verge_mixed_port",
    "verge_socks_port",
    "verge_socks_enabled",
    "verge_port",
    "verge_http_enabled",
    "verge_redir_port",
    "verge_redir_enabled",
];

/// config.yaml（Verge 的 mihomo 底子）里导的键。虚拟网卡、DNS、外部控制、密钥不导。
const CLASH_KEYS: [&str; 9] = [
    "mode",
    "allow-lan",
    "ipv6",
    "log-level",
    "unified-delay",
    "tcp-concurrent",
    "mixed-port",
    "socks-port",
    "port",
];

/// Linux（92 E6）：/proc/<pid>/exe 读出来的路径里有没有 Clash Verge 在跑（`ps -o comm=` 在 Linux 上只给 15 个字）：
/// deb 装的主程序 /usr/bin/clash-verge、界面直接起的内核 /usr/bin/verge-mihomo(-alpha)、服务起的内核
/// /var/lib/clash-verge-service/cores/ 下的。它的服务本身（/var/lib/clash-verge-service/bin/）不算，那个一直在。
#[cfg_attr(not(target_os = "linux"), allow(dead_code))] // 只有 Linux 调；纯函数，mac 上也测
pub fn clash_verge_running_exes<'a>(exes: impl IntoIterator<Item = &'a str>) -> bool {
    exes.into_iter().any(|e| {
        let e = e.strip_suffix(" (deleted)").unwrap_or(e);
        [
            "/usr/bin/clash-verge",
            "/usr/bin/verge-mihomo",
            "/usr/bin/verge-mihomo-alpha",
        ]
        .contains(&e)
            || e.starts_with("/var/lib/clash-verge-service/cores/")
    })
}

/// 进程表（`ps -axo comm=` 的输出，macOS 上是全路径）里有没有 Clash Verge 在跑：
/// 它的主程序、它 App 里的内核、它的服务起的内核算；只有它的 helper 不算（那个一直在，第一节 3）。
#[cfg(target_os = "macos")]
pub fn clash_verge_running(ps: &str) -> bool {
    ps.lines().any(|l| {
        let l = l.trim();
        RUNNING_MARKS.iter().any(|m| l.contains(m))
    })
}

/// Windows：进程名里有没有 clash-verge.exe（它的主程序；Z9c C7）。只看名字：枚举进程不用打开它，没提权也行；我们自己的
/// 主程序叫 moonsage-app.exe（C2），不会认错。它的内核和我们的同名（verge-mihomo.exe），不认。
#[cfg_attr(not(windows), allow(dead_code))] // 只有 Windows 调；纯函数，mac 上也测
pub fn clash_verge_running_names<'a>(names: impl IntoIterator<Item = &'a str>) -> bool {
    names.into_iter().any(|n| n.eq_ignore_ascii_case("clash-verge.exe"))
}

/// 现在 Clash Verge 在不在跑（起内核前问，第一节 4）。问不出当不在：不因为枚举进程失败就不起内核。
#[cfg(windows)]
pub fn clash_verge_running_now() -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snap == INVALID_HANDLE_VALUE {
        return false;
    }
    let mut names = Vec::new();
    let mut e = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut ok = unsafe { Process32FirstW(snap, &mut e) } != 0;
    while ok {
        let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
        names.push(String::from_utf16_lossy(&e.szExeFile[..len]));
        ok = unsafe { Process32NextW(snap, &mut e) } != 0;
    }
    unsafe { CloseHandle(snap) };
    clash_verge_running_names(names.iter().map(String::as_str))
}

/// Linux：读每个进程的 /proc/<pid>/exe（别的用户的读不到，跳过；Clash Verge 的界面是本用户的，服务、内核是 root 的——读不到时
/// 照「不在」算，只用来在导入卡上提示，不拦起内核）。
#[cfg(target_os = "linux")]
pub fn clash_verge_running_now() -> bool {
    let exes: Vec<String> = std::fs::read_dir("/proc")
        .map(|rd| {
            rd.filter_map(Result::ok)
                .filter(|e| e.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()))
                .filter_map(|e| std::fs::read_link(e.path().join("exe")).ok())
                .map(|p| p.to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    clash_verge_running_exes(exes.iter().map(String::as_str))
}

/// 现在 Clash Verge 在不在跑（起内核前问，第一节 4）。问不出当不在：不因为 ps 跑不了就不起内核。
#[cfg(target_os = "macos")]
pub fn clash_verge_running_now() -> bool {
    std::process::Command::new("/bin/ps")
        .args(["-axo", "comm="])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .is_some_and(|o| clash_verge_running(&String::from_utf8_lossy(&o.stdout)))
}

/// Clash Verge 开着时给人看的那句（第一节 4）。
pub const RUNNING_MSG: Text = Text::plain("moonsage.migrate.running");

static WAITING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 起内核前问（第一节 4）：Clash Verge 在跑就说一声、在后台每 3 秒看一次，它退了再起内核；回 true 叫调用的人这次别起。
/// 不杀它的进程，不碰它的服务。
pub fn hold_core_for_clash_verge() -> bool {
    use std::sync::atomic::Ordering;
    // Linux（92 E6，审查二轮中 6）：端口、TUN 网卡名、路由表、fake-ip 段都和它错开了，内核照起；拦的是「它的虚拟网卡开着时
    // 开我们的」（tun_watch_linux）
    if cfg!(target_os = "linux") {
        return false;
    }
    if !clash_verge_running_now() {
        return false;
    }
    if !WAITING.swap(true, Ordering::SeqCst) {
        crate::core::handle::Handle::notice(crate::core::notify::NoticeStatus::Info, RUNNING_MSG.render());
        crate::process::AsyncHandler::spawn(|| async {
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                let running = crate::process::AsyncHandler::spawn_blocking(clash_verge_running_now)
                    .await
                    .unwrap_or(false);
                if !running {
                    WAITING.store(false, Ordering::SeqCst);
                    let _ = crate::core::CoreManager::global().start_core().await;
                    break;
                }
            }
        });
    }
    true
}

/// 读出来的 Clash Verge（只读）：三份配置和 profiles/ 下的文件。
#[derive(Debug, Clone, Default)]
pub struct Source {
    pub profiles: Value,
    pub verge: Value,
    pub clash: Value,
    pub files: BTreeMap<String, String>,
}

fn read_yaml(path: &Path) -> Result<Value, Text> {
    // 不跟链接（独立审查低 6）：是链接就当没有
    if std::fs::symlink_metadata(path).is_ok_and(|m| !m.file_type().is_file()) {
        return Ok(Value::Null);
    }
    match std::fs::read_to_string(path) {
        Ok(t) => serde_yaml_ng::from_str(&t).map_err(|e| {
            Text::with("moonsage.migrate.read.unreadable", "path", path.display().to_string())
                .and("error", e.to_string())
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Value::Null),
        Err(e) => Err(
            Text::with("moonsage.migrate.read.failed", "path", path.display().to_string()).and("error", e.to_string()),
        ),
    }
}

/// 读 Clash Verge 的目录，一个字节不写。目录不在回「没找到 Clash Verge」。
pub fn read_source(dir: &Path) -> Result<Source, Text> {
    if !dir.join("profiles.yaml").is_file() {
        return Err(Text::plain("moonsage.migrate.read.notFound"));
    }
    let mut files = BTreeMap::new();
    if let Ok(rd) = std::fs::read_dir(dir.join("profiles")) {
        for e in rd.flatten() {
            // 只读普通文件，不跟链接
            if e.file_type().is_ok_and(|t| t.is_file())
                && let (Some(name), Ok(body)) = (e.file_name().to_str(), std::fs::read(e.path()))
            {
                files.insert(name.to_string(), String::from_utf8_lossy(&body).into_owned());
            }
        }
    }
    Ok(Source {
        profiles: read_yaml(&dir.join("profiles.yaml"))?,
        verge: read_yaml(&dir.join("verge.yaml"))?,
        clash: read_yaml(&dir.join("config.yaml"))?,
        files,
    })
}

/// 跟着订阅走的一项（Merge、Script、rules、proxies、groups）。
#[derive(Debug, Clone, PartialEq)]
pub struct Chained {
    /// merge、script、rules、proxies、groups（同 PrfOption 的键）
    pub kind: String,
    pub source_uid: String,
    pub name: String,
    pub content: String,
}

/// 要导进来的一个订阅（远程或本地）。
#[derive(Debug, Clone, PartialEq)]
pub struct Planned {
    pub source_uid: String,
    /// remote、local
    pub itype: String,
    pub name: String,
    pub desc: Option<String>,
    pub url: Option<String>,
    /// PrfOption 里除了 merge、script、rules、proxies、groups 以外的（那几个导进来时换成新 uid）
    pub option: Mapping,
    /// 各组选中的节点，原样
    pub selected: Option<Value>,
    pub content: String,
    pub chain: Vec<Chained>,
}

/// 跳过的一项，给人看（不带地址）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    /// 订阅的名字
    pub what: String,
    /// 给人看的那一行：跳过了什么、为什么
    pub line: Text,
}

/// 导入计划。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    pub profiles: Vec<Planned>,
    pub global_merge: Option<String>,
    pub global_script: Option<String>,
    /// 照白名单取的 verge.yaml 的键（系统代理绕过列表照原样，合并在 apply 时做）
    pub verge: Mapping,
    /// 照白名单取的 config.yaml 的键
    pub clash: Mapping,
    pub skipped: Vec<Skipped>,
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::to_string)
}

fn pick(from: &Value, keys: &[&str]) -> Mapping {
    let mut out = Mapping::new();
    if let Some(m) = from.as_mapping() {
        for k in keys {
            if let Some(v) = m.get(*k) {
                out.insert(Value::from(*k), v.clone());
            }
        }
    }
    out
}

/// 排计划：self_url 是本机订阅的地址（同地址的跳过），imported 是上次导入过的「Clash Verge 的 uid → 我们的 uid」。
pub fn plan(src: &Source, self_url: Option<&str>, imported: &BTreeMap<String, String>) -> Plan {
    plan_for(src, self_url, imported, cfg!(target_os = "linux"))
}

/// 同 plan；linux 为真时端口那几个键不导（92 E6：两个 mihomo 并存，端口各用各的默认值）。题里两种都测。
pub fn plan_for(src: &Source, self_url: Option<&str>, imported: &BTreeMap<String, String>, linux: bool) -> Plan {
    let mut p = plan_keys(src, self_url, imported);
    if linux {
        for k in LINUX_SKIP {
            p.verge.remove(k);
            p.clash.remove(k);
        }
    }
    p
}

/// Linux 上不导的端口键（verge.yaml、config.yaml 各几个）：Verge 用它自己的默认端口、我们用 constants.rs 的 Linux 那组。
const LINUX_SKIP: [&str; 10] = [
    "verge_mixed_port",
    "verge_socks_port",
    "verge_port",
    "verge_redir_port",
    "verge_tproxy_port",
    "mixed-port",
    "socks-port",
    "port",
    "redir-port",
    "tproxy-port",
];

fn plan_keys(src: &Source, self_url: Option<&str>, imported: &BTreeMap<String, String>) -> Plan {
    let items: Vec<&Value> = src
        .profiles
        .get("items")
        .and_then(Value::as_sequence)
        .map(|s| s.iter().collect())
        .unwrap_or_default();
    let by_uid = |uid: &str| items.iter().find(|i| text(i, "uid").as_deref() == Some(uid));
    let content = |item: &Value| text(item, "file").and_then(|f| src.files.get(&f).cloned());
    let mut p = Plan {
        verge: pick(&src.verge, &VERGE_KEYS),
        clash: pick(&src.clash, &CLASH_KEYS),
        global_merge: by_uid("Merge").and_then(|i| content(i)),
        global_script: by_uid("Script").and_then(|i| content(i)),
        ..Plan::default()
    };
    for item in &items {
        let itype = text(item, "type").unwrap_or_default();
        if itype != "remote" && itype != "local" {
            continue;
        }
        let uid = text(item, "uid").unwrap_or_default();
        let name = text(item, "name").unwrap_or_else(|| uid.clone());
        let skip = |key: &'static str| Skipped {
            what: name.clone(),
            line: Text::with(key, "what", name.clone()),
        };
        if imported.contains_key(&uid) {
            p.skipped.push(skip("moonsage.migrate.skip.imported"));
            continue;
        }
        let url = text(item, "url");
        if itype == "remote" && url.is_some() && url.as_deref() == self_url {
            p.skipped.push(skip("moonsage.migrate.skip.self"));
            continue;
        }
        let Some(body) = content(item) else {
            p.skipped.push(skip("moonsage.migrate.skip.noFile"));
            continue;
        };
        let mut option = item
            .get("option")
            .and_then(Value::as_mapping)
            .cloned()
            .unwrap_or_default();
        let mut chain = Vec::new();
        for kind in CHAIN {
            let Some(ref_uid) = option.remove(kind).and_then(|v| v.as_str().map(str::to_string)) else {
                continue;
            };
            match by_uid(&ref_uid).and_then(|c| content(c).map(|body| (c, body))) {
                Some((c, body)) => chain.push(Chained {
                    kind: kind.into(),
                    source_uid: ref_uid,
                    name: text(c, "name").unwrap_or_else(|| kind.into()),
                    content: body,
                }),
                None => p.skipped.push(Skipped {
                    what: name.clone(),
                    line: Text::with("moonsage.migrate.skip.chainNoFile", "what", name.clone()).and("kind", kind),
                }),
            }
        }
        p.profiles.push(Planned {
            source_uid: uid,
            itype,
            name: name.clone(),
            desc: text(item, "desc"),
            url,
            option,
            selected: item.get("selected").cloned(),
            content: body,
            chain,
        });
    }
    p
}

/// 给人看的结果，一项一行：导入了的订阅名字、设置几项、跳过了什么和为什么。不带地址。
pub fn summary(plan: &Plan) -> Vec<Text> {
    let mut out: Vec<Text> = plan
        .profiles
        .iter()
        .map(|x| {
            let kinds: Vec<&str> = x.chain.iter().map(|c| c.kind.as_str()).collect();
            if kinds.is_empty() {
                Text::with("moonsage.migrate.plan.profile", "name", x.name.clone())
            } else {
                Text::with("moonsage.migrate.plan.profileWith", "name", x.name.clone())
                    .and("kinds", kinds.join(&Text::plain("moonsage.listSep").render()))
            }
        })
        .collect();
    if plan.global_merge.is_some() || plan.global_script.is_some() {
        out.push(Text::plain("moonsage.migrate.plan.globals"));
    }
    if !plan.verge.is_empty() || !plan.clash.is_empty() {
        out.push(Text::with(
            "moonsage.migrate.plan.settings",
            "count",
            (plan.verge.len() + plan.clash.len()).to_string(),
        ));
    }
    out.extend(plan.skipped.iter().map(|s| s.line.clone()));
    out
}

/// 系统代理的绕过列表：我们的在前，它的里面我们没有的接在后面（去掉空项）。macOS 用逗号分，Windows 用分号
/// （上游 core/sysopt.rs；Z9c C7）。
pub fn merge_bypass(ours: &str, theirs: &str) -> String {
    merge_bypass_with(if cfg!(windows) { ';' } else { ',' }, ours, theirs)
}

pub fn merge_bypass_with(sep: char, ours: &str, theirs: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for x in ours.split(sep).chain(theirs.split(sep)).map(str::trim) {
        if !x.is_empty() && !out.contains(&x) {
            out.push(x);
        }
    }
    out.join(&sep.to_string())
}

/// Clash Verge 的开机自启文件（home 是家目录）。
pub fn autostart_path(home: &Path) -> PathBuf {
    home.join(AUTOSTART)
}

/// 关 Clash Verge 的开机自启（决定 6）：把它的 LaunchAgent 文件挪到 keep_dir 里留底。本来就没有回 false。
/// Windows 上它的开机自启是计划任务，不替它关、只提示（Z9c C7，W6）：一律回 false。
pub fn autostart_off(home: &Path, keep_dir: &Path) -> std::io::Result<bool> {
    // Linux 同 Windows（92 E6）：它的自启在 ~/.config/autostart/ 下，换 TUN 以后由用户在它的设置里关，App 不替它改
    if cfg!(any(windows, target_os = "linux")) {
        return Ok(false);
    }
    let from = autostart_path(home);
    if !from.is_file() {
        return Ok(false);
    }
    std::fs::create_dir_all(keep_dir)?;
    std::fs::rename(&from, keep_dir.join(AUTOSTART_KEPT))?;
    Ok(true)
}

/// 把留底的那份挪回去（「恢复 Clash Verge 的开机自启」）。那边已经有了（它自己又写了一份）就不盖，留底的删掉。
pub fn autostart_restore(home: &Path, keep_dir: &Path) -> std::io::Result<bool> {
    let kept = keep_dir.join(AUTOSTART_KEPT);
    if !kept.is_file() {
        return Ok(false);
    }
    let to = autostart_path(home);
    if to.exists() {
        std::fs::remove_file(&kept)?;
        return Ok(true);
    }
    if let Some(d) = to.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::rename(&kept, &to)?;
    Ok(true)
}

/// 导入卡要的（向导第二步之后、设置块）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
pub struct ImportOffer {
    /// 找到 Clash Verge 的数据目录了
    pub found: bool,
    /// 导入过（再点一次只补没导的）
    pub imported_before: bool,
    /// 它设着开机自启（LaunchAgent 文件在）：导入卡上出「关掉它的开机自启」那个默认勾着的选项（决定 6）
    pub autostart_on: bool,
    /// 关过、留着底：设置块出「恢复 Clash Verge 的开机自启」
    pub autostart_kept: bool,
    /// 它开着（第一节 4）
    pub running: bool,
}

fn home() -> Result<PathBuf, String> {
    #[cfg(windows)]
    let h = dirs::home_dir();
    #[cfg(unix)]
    let h = std::env::var_os("HOME").map(PathBuf::from);
    h.ok_or_else(|| Text::plain("moonsage.migrate.noHome").render())
}

fn keep_dir() -> Result<PathBuf, String> {
    crate::utils::dirs::app_home_dir().map_err(|e| e.to_string())
}

pub fn offer() -> ImportOffer {
    let home = home().unwrap_or_default();
    ImportOffer {
        found: home.join(DATA_DIR).join("profiles.yaml").is_file(),
        imported_before: !super::settings::get().clash_verge_imported.is_empty(),
        // Windows 上不替它关（C7）：导入卡不出那个选项，提示到它的设置里关
        autostart_on: cfg!(target_os = "macos") && autostart_path(&home).is_file(),
        autostart_kept: keep_dir().is_ok_and(|d| d.join(AUTOSTART_KEPT).is_file()),
        running: clash_verge_running_now(),
    }
}

/// Clash Verge 订阅里的地址（向导认前门用，Z8e）：只读它的 profiles.yaml，不解析别的。
pub fn subscription_urls() -> Vec<String> {
    home()
        .ok()
        .and_then(|h| std::fs::read_to_string(h.join(DATA_DIR).join("profiles.yaml")).ok())
        .map(|t| super::enroll::urls_in(&t))
        .unwrap_or_default()
}

/// 导入完给人看的。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
pub struct ImportResult {
    pub lines: Vec<String>,
}

fn chain_prefix(kind: &str) -> (&'static str, &'static str) {
    match kind {
        "merge" => ("m", "yaml"),
        "script" => ("s", "js"),
        "rules" => ("r", "yaml"),
        "proxies" => ("p", "yaml"),
        _ => ("g", "yaml"),
    }
}

/// 照计划加一个订阅（和它的 Merge、Script……），回我们这边的 uid。不下载：内容用 Clash Verge 存着的那份，订阅照它自己的间隔更新。
async fn add_profile(x: &Planned) -> anyhow::Result<String> {
    use crate::config::{PrfItem, PrfOption, PrfSelected, profiles::profiles_append_item_safe};
    use crate::utils::help::get_uid;
    let now = chrono::Local::now().timestamp() as usize;
    let mut option = x.option.clone();
    for c in &x.chain {
        let (prefix, ext) = chain_prefix(&c.kind);
        let uid = get_uid(prefix);
        let mut item = PrfItem {
            uid: Some(uid.as_str().into()),
            itype: Some(c.kind.as_str().into()),
            name: Some(c.name.as_str().into()),
            file: Some(format!("{uid}.{ext}").into()),
            updated: Some(now),
            file_data: Some(c.content.as_str().into()),
            ..PrfItem::default()
        };
        profiles_append_item_safe(&mut item).await?;
        option.insert(Value::from(c.kind.as_str()), Value::from(uid.as_str()));
    }
    let uid = get_uid(if x.itype == "remote" { "R" } else { "L" });
    let mut item = PrfItem {
        uid: Some(uid.as_str().into()),
        itype: Some(x.itype.as_str().into()),
        name: Some(x.name.as_str().into()),
        desc: x.desc.as_deref().map(Into::into),
        file: Some(format!("{uid}.yaml").into()),
        url: x.url.as_deref().map(Into::into),
        selected: x
            .selected
            .clone()
            .and_then(|v| serde_yaml_ng::from_value::<Vec<PrfSelected>>(v).ok()),
        option: Some(serde_yaml_ng::from_value::<PrfOption>(Value::Mapping(option)).unwrap_or_default()),
        updated: Some(now),
        file_data: Some(x.content.as_str().into()),
        ..PrfItem::default()
    };
    profiles_append_item_safe(&mut item).await?;
    Ok(uid.to_string())
}

/// 全局 Merge、Script：我们这边还是上游的默认内容（或没有）才写它的。
async fn put_global(file: &str, theirs: Option<&str>, defaults: &[&str]) -> anyhow::Result<bool> {
    let Some(theirs) = theirs else {
        return Ok(false);
    };
    let path = crate::utils::dirs::app_profiles_dir()?.join(file);
    let ours = tokio::fs::read_to_string(&path).await.unwrap_or_default();
    if !ours.trim().is_empty() && !defaults.iter().any(|d| d.trim() == ours.trim()) {
        return Ok(false);
    }
    tokio::fs::write(&path, theirs).await?;
    Ok(true)
}

/// 导入（第一节 10）：读 Clash Verge（只读）→ 排计划 → 用上游的接口逐项加 → 记下导过哪些；勾着就关它的开机自启（决定 6）。
pub async fn run(turn_off_autostart: bool) -> Result<ImportResult, String> {
    use crate::config::{Config, IVerge};
    // 它开着时导不进设置：写设置要重载 MoonSage 的内核，而内核正等它退出（第一节 4；z8-mac 实测，设置、模式写不进去）
    if clash_verge_running_now() {
        return Err(Text::plain("moonsage.migrate.runningImport").render());
    }
    let home = home()?;
    let src = read_source(&home.join(DATA_DIR)).map_err(|t| t.render())?;
    let st = super::settings::get();
    let self_url = match &st.subscription_uid {
        Some(uid) => Config::profiles()
            .await
            .latest_arc()
            .items
            .iter()
            .flatten()
            .find(|i| i.uid.as_deref() == Some(uid.as_str()))
            .and_then(|i| i.url.as_ref().map(ToString::to_string)),
        None => None,
    };
    let p = plan(&src, self_url.as_deref(), &st.clash_verge_imported);
    let mut lines = summary(&p);
    let mut done = BTreeMap::new();
    for x in &p.profiles {
        match add_profile(x).await {
            Ok(uid) => {
                done.insert(x.source_uid.clone(), uid);
            }
            // 不带地址：错误里可能有
            Err(_) => lines.push(Text::with(
                "moonsage.migrate.result.profileFailed",
                "name",
                x.name.clone(),
            )),
        }
    }
    // 上游的 append 只改内存里那份，要存盘（z8-mac 实测：不存的话 profiles.yaml 还是空的）
    if let Err(e) = crate::config::profiles::profiles_save_file_safe().await {
        lines.push(Text::with("moonsage.migrate.result.saveFailed", "error", e.to_string()));
    }
    let _ = super::settings::update(|s| s.clash_verge_imported.extend(done));
    use crate::utils::tmpl;
    if put_global(
        "Merge.yaml",
        p.global_merge.as_deref(),
        &[tmpl::ITEM_MERGE, tmpl::ITEM_MERGE_EMPTY],
    )
    .await
    .is_err()
        || put_global("Script.js", p.global_script.as_deref(), &[tmpl::ITEM_SCRIPT])
            .await
            .is_err()
    {
        lines.push(Text::plain("moonsage.migrate.result.globalsFailed"));
    }
    // verge.yaml：逐键转，转不了的那一键跳过（它的版本和我们的可能对不上）
    let ours_bypass = Config::verge().await.latest_arc().system_proxy_bypass.clone();
    let mut patch = Mapping::new();
    for (k, v) in &p.verge {
        let v = match (k.as_str(), v.as_str()) {
            (Some("system_proxy_bypass"), Some(theirs)) => {
                Value::from(merge_bypass(ours_bypass.as_deref().unwrap_or_default(), theirs))
            }
            _ => v.clone(),
        };
        let one = Mapping::from_iter([(k.clone(), v.clone())]);
        if serde_yaml_ng::from_value::<IVerge>(Value::Mapping(one)).is_ok() {
            patch.insert(k.clone(), v);
        } else {
            lines.push(Text::with(
                "moonsage.migrate.result.unknownSetting",
                "key",
                k.as_str().unwrap_or("?"),
            ));
        }
    }
    // 先 config.yaml 再 verge.yaml；改了要重载内核，前一个还在重载时后一个会被拒（「configuration update is already
    // running」，z8-mac 实测），等一等再试
    if !p.clash.is_empty()
        && let Err(e) = retry_busy(|| crate::feat::patch_clash(&p.clash)).await
    {
        lines.push(Text::with(
            "moonsage.migrate.result.clashFailed",
            "error",
            e.to_string(),
        ));
    }
    if let Ok(v) = serde_yaml_ng::from_value::<IVerge>(Value::Mapping(patch))
        && let Err(e) = retry_busy(|| crate::feat::patch_verge(&v, false)).await
    {
        lines.push(Text::with(
            "moonsage.migrate.result.vergeFailed",
            "error",
            e.to_string(),
        ));
    }
    if turn_off_autostart {
        // 前面导入的已经做了：这里出错只记一行，不把整份结果丢掉（独立审查低 6）
        match keep_dir().and_then(|k| autostart_off(&home, &k).map_err(|e| e.to_string())) {
            Ok(true) => lines.push(Text::plain("moonsage.migrate.result.autostartOff")),
            Ok(false) => {}
            Err(e) => lines.push(Text::with("moonsage.migrate.result.autostartFailed", "error", e)),
        }
    }
    Ok(ImportResult {
        lines: lines.iter().map(Text::render).collect(),
    })
}

/// 内核配置正在重载时上游会拒新的改动：每 0.5 秒再试，最多 30 秒。
async fn retry_busy<F, Fut>(f: F) -> anyhow::Result<()>
where
    F: Fn() -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<()>>,
{
    let mut tries = 0;
    loop {
        match f().await {
            Err(e) if tries < 60 && format!("{e:#}").contains("already running") => {
                tries += 1;
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            }
            r => return r,
        }
    }
}

/// 恢复 Clash Verge 的开机自启（决定 6）。
pub fn restore_autostart() -> Result<bool, String> {
    autostart_restore(&home()?, &keep_dir()?).map_err(|e| e.to_string())
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::moonsage::tray_text::tests::render_in;

    fn fixture() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/moonsage/testdata/clash-verge")
    }

    fn zh_summary(p: &Plan) -> String {
        summary(p)
            .iter()
            .map(|t| render_in("zh", t))
            .collect::<Vec<_>>()
            .join("\n")
    }

    const SELF_URL: &str =
        "https://door.example.com/0000000000000000000000000000000000000000000000000000000000000000/clash-test.yaml";

    // A4：Clash Verge 在不在跑
    #[cfg(target_os = "macos")] // 认进程、关自启只在 macOS 这样做（Linux 见 running_on_linux，同 Windows 不替它关）
    #[test]
    fn running() {
        let helper = "/Library/PrivilegedHelperTools/io.github.clash-verge-rev.clash-verge-rev.service.bundle/Contents/MacOS/clash-verge-service";
        let ours = "/Library/Application Support/moonsage-service/cores/verge-mihomo\n/Applications/MoonSage.app/Contents/MacOS/clash-verge";
        for (ps, want) in [
            ("/Applications/Clash Verge.app/Contents/MacOS/clash-verge", true),
            ("/Applications/Clash Verge.app/Contents/MacOS/verge-mihomo", true),
            (
                "/Library/Application Support/clash-verge-service/cores/verge-mihomo",
                true,
            ),
            (helper, false),
            (ours, false),
            ("", false),
            ("/usr/sbin/cfprefsd\n/bin/zsh", false),
        ] {
            assert_eq!(clash_verge_running(ps), want, "{ps}");
            assert_eq!(clash_verge_running(&format!("{helper}\n{ours}\n{ps}")), want, "{ps}");
        }
    }

    fn digest_dir(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
        let mut out = BTreeMap::new();
        let mut stack = vec![dir.to_path_buf()];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    stack.push(p);
                } else {
                    out.insert(p.clone(), std::fs::read(&p).unwrap());
                }
            }
        }
        out
    }

    /// 夹具第一次导的计划。
    fn fixture_plan() -> Plan {
        let src = read_source(&fixture()).unwrap();
        plan_for(&src, Some(SELF_URL), &BTreeMap::new(), false)
    }

    // A9：导入计划只读：导之前、导之后每个文件一样
    #[test]
    fn plan_from_fixture() {
        let before = digest_dir(&fixture());
        let _ = fixture_plan();
        assert_eq!(digest_dir(&fixture()), before);
    }

    // A9：订阅：同地址的本节点订阅跳过，机场、本地配置导
    #[test]
    fn plan_profiles() {
        let p = fixture_plan();
        let names: Vec<&str> = p.profiles.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(names, ["机场（测试）", "本地配置（测试）"]);
        let remote = &p.profiles[0];
        assert_eq!(remote.itype, "remote");
        assert_eq!(remote.desc.as_deref(), Some("测试用的远程订阅"));
        assert!(remote.url.as_deref().unwrap().contains("TOKEN-X1"));
        assert!(remote.content.contains("测试节点 B"));
        assert_eq!(remote.option.get("update_interval"), Some(&Value::from(720)));
        assert_eq!(
            remote.option.get("user_agent"),
            Some(&Value::from("clash-verge/v2.5.10"))
        );
        for k in ["merge", "script", "rules", "proxies", "groups"] {
            assert!(remote.option.get(k).is_none(), "{k} 要换成新 uid，不原样带");
        }
        let sel = serde_yaml_ng::to_string(remote.selected.as_ref().unwrap()).unwrap();
        assert!(sel.contains("测试节点 B"), "{sel}");
        let chain: Vec<(&str, &str)> = remote
            .chain
            .iter()
            .map(|c| (c.kind.as_str(), c.source_uid.as_str()))
            .collect();
        assert_eq!(
            chain,
            [
                ("merge", "mRemote00001"),
                ("script", "sRemote00001"),
                ("rules", "lRules000001")
            ]
        );
        assert!(remote.chain[0].content.contains("merge.example"));
        let local = &p.profiles[1];
        assert_eq!(local.itype, "local");
        assert!(local.url.is_none());
        assert!(local.content.contains("本地配置（测试）"));
    }

    // A9：全局 Merge、Script 的内容带上（我们的还是默认内容才写，apply 时判）；verge.yaml 只导白名单
    #[test]
    fn plan_globals_and_verge() {
        let p = fixture_plan();
        assert!(p.global_merge.as_deref().unwrap().contains("global.example"));
        assert!(p.global_script.as_deref().unwrap().contains("全局 Script"));

        // verge.yaml：白名单的过来，不导的一个都没过来，认不出的键不导
        for k in [
            "language",
            "theme_mode",
            "start_page",
            "traffic_graph",
            "enable_group_icon",
            "enable_global_hotkey",
            "hotkeys",
            "default_latency_test",
            "default_latency_timeout",
            "enable_system_proxy",
            "system_proxy_bypass",
            "use_default_bypass",
            "enable_auto_launch",
            "enable_silent_start",
            "verge_mixed_port",
            "verge_socks_enabled",
            "app_log_level",
        ] {
            assert!(p.verge.contains_key(k), "要导 {k}");
        }
        for k in [
            "enable_tun_mode",
            "enable_dns_settings",
            "clash_core",
            "auto_check_update",
            "startup_script",
            "webdav_url",
            "webdav_username",
            "webdav_password",
            "enable_auto_backup_schedule",
            "common_tray_icon",
            "tray_icon",
            "enable_external_controller",
            "a_future_key",
        ] {
            assert!(!p.verge.contains_key(k), "不导 {k}");
        }
        assert_eq!(
            p.verge.get("system_proxy_bypass"),
            Some(&Value::from("127.0.0.1,localhost,*.test.example"))
        );
    }

    // 92 E6：Linux 上认 Clash Verge 在跑，看 /proc/<pid>/exe；它的服务本身不算
    #[test]
    fn running_on_linux() {
        assert!(clash_verge_running_exes([
            "/usr/lib/systemd/systemd",
            "/usr/bin/clash-verge"
        ]));
        assert!(clash_verge_running_exes([
            "/var/lib/clash-verge-service/cores/verge-mihomo"
        ]));
        assert!(clash_verge_running_exes([
            "/var/lib/clash-verge-service/cores/verge-mihomo (deleted)"
        ]));
        assert!(clash_verge_running_exes(["/usr/bin/verge-mihomo"]));
        assert!(!clash_verge_running_exes([
            "/var/lib/clash-verge-service/bin/clash-verge-service",
            "/usr/bin/moonsage-app",
            "/var/lib/moonsage-service/cores/moonsage-mihomo",
            "/usr/bin/clash-verge-service-install",
        ]));
    }

    // 92 E6（审查二轮中 6）：Linux 上端口不导（verge.yaml 的 verge_*_port、config.yaml 的几个 *-port），别的照 macOS
    #[test]
    fn plan_linux_skips_ports() {
        let src = read_source(&fixture()).unwrap();
        let mac = plan_for(&src, Some(SELF_URL), &BTreeMap::new(), false);
        let linux = plan_for(&src, Some(SELF_URL), &BTreeMap::new(), true);
        for k in ["verge_mixed_port", "verge_socks_port", "verge_port", "verge_redir_port"] {
            assert!(!linux.verge.contains_key(k), "Linux 不导 {k}");
        }
        for k in ["mixed-port", "socks-port", "port", "redir-port", "tproxy-port"] {
            assert!(!linux.clash.contains_key(k), "Linux 不导 {k}");
        }
        assert!(mac.verge.contains_key("verge_mixed_port") && mac.clash.contains_key("mixed-port"));
        // 端口以外的照导（开关照导：verge_socks_enabled 这类）
        for k in ["language", "verge_socks_enabled", "enable_system_proxy"] {
            assert_eq!(linux.verge.get(k), mac.verge.get(k), "{k}");
        }
        for k in ["mode", "allow-lan", "ipv6"] {
            assert_eq!(linux.clash.get(k), mac.clash.get(k), "{k}");
        }
        assert_eq!(linux.profiles.len(), mac.profiles.len());
    }

    // A9：config.yaml：模式、端口、allow-lan、ipv6、日志级别这些导；虚拟网卡、DNS、外部控制、密钥不导
    #[test]
    fn plan_clash_keys() {
        let p = fixture_plan();
        for k in [
            "mode",
            "allow-lan",
            "ipv6",
            "log-level",
            "unified-delay",
            "tcp-concurrent",
            "mixed-port",
            "socks-port",
            "port",
        ] {
            assert!(p.clash.contains_key(k), "要导 {k}");
        }
        for k in ["tun", "dns", "external-controller", "secret"] {
            assert!(!p.clash.contains_key(k), "不导 {k}");
        }
    }

    // A9：给人看的：有订阅名字，有跳过的理由，没有地址、令牌、密码、密钥
    #[test]
    fn plan_summary_hides_secrets() {
        let p = fixture_plan();
        let text = zh_summary(&p);
        assert!(text.contains("机场（测试）"), "{text}");
        assert!(text.contains("本节点订阅（测试）"), "跳过的要说：{text}");
        for secret in [
            "TOKEN-X1",
            "sub.example.net",
            "door.example.com",
            "PW-X1",
            "SECRET-X1",
            "https://",
        ] {
            assert!(!text.contains(secret), "{secret} 不该出现在结果里：{text}");
            assert!(!format!("{p:?}").contains("PW-X1") && !format!("{p:?}").contains("SECRET-X1"));
        }
    }

    // A9：再导一次不重复；本机订阅还没取到（没登记）时同地址的那个也导
    #[test]
    fn plan_again_and_without_self() {
        let src = read_source(&fixture()).unwrap();
        let once = BTreeMap::from([
            ("rOther000001".to_string(), "rNew0001".to_string()),
            ("lLocal000001".to_string(), "lNew0001".to_string()),
        ]);
        let p = plan_for(&src, Some(SELF_URL), &once, false);
        assert!(p.profiles.is_empty());
        assert!(zh_summary(&p).contains("导入过"));
        let p = plan(&src, None, &BTreeMap::new());
        assert_eq!(p.profiles.len(), 3);
    }

    // A9：目录不在、缺文件、多出不认识的键
    #[test]
    fn tolerant_source() {
        let missing = std::env::temp_dir().join(format!("moonsage-no-clash-verge-{}", std::process::id()));
        assert!(render_in("zh", &read_source(&missing).unwrap_err()).contains("没找到 Clash Verge"));

        let dir = std::env::temp_dir().join(format!("moonsage-cv-min-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("profiles")).unwrap();
        // 只有 profiles.yaml，项里缺可选的键、多一个不认识的键，文件不在
        std::fs::write(
            dir.join("profiles.yaml"),
            "items:\n- uid: rA\n  type: remote\n  name: A\n  file: rA.yaml\n  url: https://a.example/x\n  unknown: 1\n- uid: lB\n  type: local\n  name: B\n  file: lB.yaml\n",
        )
        .unwrap();
        std::fs::write(dir.join("profiles/rA.yaml"), "proxies: []\n").unwrap();
        // verge.yaml 是指向别处的链接：不跟（独立审查低 6），当没有
        std::os::unix::fs::symlink(fixture().join("verge.yaml"), dir.join("verge.yaml")).unwrap();
        let src = read_source(&dir).unwrap();
        let p = plan(&src, None, &BTreeMap::new());
        assert_eq!(p.profiles.len(), 1);
        assert_eq!(p.profiles[0].name, "A");
        assert!(p.skipped.iter().any(|s| s.what == "B"), "{:?}", p.skipped);
        assert!(p.verge.is_empty() && p.clash.is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    // 决定 6：关 Clash Verge 的开机自启是挪走留底，能挪回去；它自己又写了一份时不盖
    #[cfg(target_os = "macos")] // 认进程、关自启只在 macOS 这样做（Linux 见 running_on_linux，同 Windows 不替它关）
    #[test]
    fn autostart_move_and_restore() {
        let root = std::env::temp_dir().join(format!("moonsage-cv-autostart-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (home, keep) = (root.join("home"), root.join("keep"));
        assert!(!autostart_off(&home, &keep).unwrap(), "没有就不动");
        std::fs::create_dir_all(home.join("Library/LaunchAgents")).unwrap();
        std::fs::write(autostart_path(&home), b"<plist>cv</plist>").unwrap();
        assert!(autostart_off(&home, &keep).unwrap());
        assert!(!autostart_path(&home).exists());
        assert_eq!(std::fs::read(keep.join(AUTOSTART_KEPT)).unwrap(), b"<plist>cv</plist>");
        assert!(autostart_restore(&home, &keep).unwrap());
        assert_eq!(std::fs::read(autostart_path(&home)).unwrap(), b"<plist>cv</plist>");
        assert!(!keep.join(AUTOSTART_KEPT).exists());
        // 关了以后它自己又写了一份：恢复时不盖它的，留底的删掉
        assert!(autostart_off(&home, &keep).unwrap());
        std::fs::write(autostart_path(&home), b"<plist>new</plist>").unwrap();
        assert!(autostart_restore(&home, &keep).unwrap());
        assert_eq!(std::fs::read(autostart_path(&home)).unwrap(), b"<plist>new</plist>");
        assert!(!keep.join(AUTOSTART_KEPT).exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn bypass() {
        assert_eq!(merge_bypass("a,b", "b, c ,,d"), "a,b,c,d");
        assert_eq!(merge_bypass("", "x"), "x");
        assert_eq!(merge_bypass("a", ""), "a");
    }
}

/// Windows 那半（Z9c C7、WU5）：不分平台，mac 上也跑。
#[cfg(test)]
mod win_tests {
    use super::*;

    #[test]
    fn running_by_process_name() {
        assert!(clash_verge_running_names(["System", "Clash-Verge.EXE"]));
        // 我们自己的主程序、内核（和它的内核同名）、它的服务都不算它的 App 在跑
        assert!(!clash_verge_running_names([
            "moonsage-app.exe",
            "verge-mihomo.exe",
            "clash-verge-service.exe"
        ]));
    }

    #[test]
    fn bypass_windows_separator() {
        assert_eq!(
            merge_bypass_with(';', "localhost;127.*;<local>", "127.*;*.lan; ;10.*"),
            "localhost;127.*;<local>;*.lan;10.*"
        );
        assert_eq!(merge_bypass_with(',', "a,b", "b,c"), "a,b,c");
    }
}
