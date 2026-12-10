// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。moonsaged 的本机控制口：一问一行 JSON、一答一行 JSON。macOS 上是 Unix 套接字，Windows 上是命名管道
// （Z9c，连法和认对端在 ctl_win.rs）。
// 协议照 moonsage 仓库 client/internal/ctl/ctl.go；样本 testdata/ 由 Go 的 golden 测试出（ctl 改了字段重出、拷过来）。

use super::tray_text::Text;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;
#[cfg(unix)]
use std::io::Write as _;
use std::io::{BufRead as _, BufReader, ErrorKind, Read};
#[cfg(all(unix, target_os = "linux"))]
use std::os::unix::fs::MetadataExt as _;
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

/// 控制口的路径，写死（主线 11-17：正式包不留改路径的口子）。
#[cfg(unix)]
pub const SOCKET: &str = "/var/run/moonsage/moonsaged.sock";
/// Windows 上是命名管道（moonsage 仓库 client/internal/winpaths 的 Pipe）：ProtectedPrefix\Administrators 下只有管理员
/// 建得了，别的进程抢不了这个名（Z9 方案 D3）。
#[cfg(windows)]
pub const SOCKET: &str = r"\\.\pipe\ProtectedPrefix\Administrators\MoonSage\moonsaged";

/// 读写各等多久，和 Go 的 ctl.Call 一样。
pub const IO_TIMEOUT: Duration = Duration::from_secs(10);

/// 一答最多读这么多：坏掉的 moonsaged 一直写不换行，也吃不光 App 的内存（独立审查 11-17）。
pub const MAX_REPLY: u64 = 1 << 20;

/// 一问。字段和顺序照 Go 的 ctl.Request（json.Encoder 按字段顺序出），空的不发。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Request {
    pub cmd: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub pin: String,
    #[serde(skip_serializing_if = "is_zero_i64")]
    pub n: i64,
    #[serde(skip_serializing_if = "is_zero_u64")]
    pub after: u64,
    /// devices（Z8f）：探谁（none、open、all、one）
    #[serde(skip_serializing_if = "String::is_empty")]
    pub probe: String,
    /// devices：选中的、要探的、要置顶的那台
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// devices：pin、unpin
    #[serde(skip_serializing_if = "String::is_empty")]
    pub star: String,
}

const fn is_zero_i64(v: &i64) -> bool {
    *v == 0
}
const fn is_zero_u64(v: &u64) -> bool {
    *v == 0
}

impl Request {
    pub fn status() -> Self {
        Self {
            cmd: "status".into(),
            ..Self::default()
        }
    }

    /// app（Z8d）：App 合配置要的几样。
    pub fn app() -> Self {
        Self {
            cmd: "app".into(),
            ..Self::default()
        }
    }

    /// enroll（Z8e）：登记到哪了；等批准、二维码没作废时带登记码。
    pub fn enroll() -> Self {
        Self {
            cmd: "enroll".into(),
            ..Self::default()
        }
    }

    /// devices（Z8f）：取设备，probe 定这一轮探谁。
    pub fn devices(probe: &str, name: &str) -> Self {
        Self {
            cmd: "devices".into(),
            probe: probe.into(),
            name: name.into(),
            ..Self::default()
        }
    }

    /// devices（Z8f）：置顶、取消置顶。
    pub fn star(name: &str, on: bool) -> Self {
        Self {
            cmd: "devices".into(),
            name: name.into(),
            star: if on { "pin" } else { "unpin" }.into(),
            ..Self::default()
        }
    }

    /// refresh-profile（89）：马上刷档案。admin 组能问，Windows 上没提权的 App 也能问（Z9e：刷新按钮先问一次）。
    pub fn refresh_profile() -> Self {
        Self {
            cmd: "refresh-profile".into(),
            ..Self::default()
        }
    }

    pub fn logs(n: i64, after: u64) -> Self {
        Self {
            cmd: "logs".into(),
            n,
            after,
            ..Self::default()
        }
    }

    /// 发出去的那一行：JSON 加换行，和 Go 的 json.Encoder 一字不差。
    pub fn line(&self) -> String {
        // 只有几个字符串和数字，序列化不会失败；万一失败发一行空对象，moonsaged 会回「不认识的命令」
        let mut s = serde_json::to_string(self).unwrap_or_else(|_| "{}".into());
        s.push('\n');
        s
    }
}

/// 时刻：Go 的 RFC 3339；零值（0001-01-01T00:00:00Z）当没有。给前端是毫秒数。
pub(crate) fn go_time<'de, D: Deserializer<'de>>(d: D) -> Result<Option<f64>, D::Error> {
    let s = Option::<String>::deserialize(d)?;
    Ok(s.and_then(|s| {
        if s.starts_with("0001-01-01") {
            return None;
        }
        chrono::DateTime::parse_from_rfc3339(&s)
            .ok()
            .map(|t| t.timestamp_millis() as f64)
    }))
}

/// Go 的空切片（nil）编码成 null：当空的读。
pub(crate) fn null_vec<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Vec<T>, D::Error> {
    Ok(Option::<Vec<T>>::deserialize(d)?.unwrap_or_default())
}

/// 在家直连的现状（Go 的 ctl.HomeStatus，只取 App 用的几项）。
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize, specta::Type)]
#[serde(default)]
pub struct HomeStatus {
    pub state: String,
    pub why: String,
    pub network: String,
    #[serde(deserialize_with = "go_time")]
    #[specta(type = Option<f64>)]
    pub since: Option<f64>,
}

/// moonsaged 的现状（Go 的 ctl.Status，只取 App 用的几项；不认识的字段忽略，缺的取默认）。
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize, specta::Type)]
#[serde(default)]
pub struct Status {
    pub version: String,
    pub node: String,
    #[serde(deserialize_with = "go_time")]
    #[specta(type = Option<f64>)]
    pub started: Option<f64>,
    pub exec: String,
    /// udp、tcp
    pub path: String,
    /// 状态机在哪一步：udp、port、enter-tcp、tcp、try、observe、tcp-restart、pull、restart
    pub phase: String,
    /// auto、udp、tcp
    pub pin: String,
    pub udp_entry: String,
    /// 档案里各 UDP 入口的名字，照档案的顺序（Z8d：线路卡一个入口一行）
    #[serde(deserialize_with = "null_vec")]
    #[specta(type = Vec<String>)]
    pub udp_entries: Vec<String>,
    pub tcp_available: bool,
    pub down: bool,
    #[serde(deserialize_with = "go_time")]
    #[specta(type = Option<f64>)]
    pub down_since: Option<f64>,
    #[serde(deserialize_with = "go_time")]
    #[specta(type = Option<f64>)]
    pub tcp_since: Option<f64>,
    #[serde(deserialize_with = "go_time")]
    #[specta(type = Option<f64>)]
    pub next_try: Option<f64>,
    #[serde(deserialize_with = "go_time")]
    #[specta(type = Option<f64>)]
    pub lock_until: Option<f64>,
    #[serde(deserialize_with = "go_time")]
    #[specta(type = Option<f64>)]
    pub last_switch: Option<f64>,
    pub last_switch_why: String,
    pub switches_24h: i32,
    pub interface: String,
    pub awg_ok: bool,
    pub endpoint: String,
    #[serde(deserialize_with = "go_time")]
    #[specta(type = Option<f64>)]
    pub handshake: Option<f64>,
    /// 本机内网地址（Z8c 第二档加的；旧版 moonsaged 没有，是空的）
    pub address: String,
    /// 手动断开了（moonsage link down）
    pub link_down: bool,
    #[serde(deserialize_with = "go_time")]
    #[specta(type = Option<f64>)]
    pub link_since: Option<f64>,
    pub home: Option<HomeStatus>,
    /// 待登记（Z8e）：还没有档案、moonsaged 在等批准时才有；只有不秘密的几样
    pub enroll: Option<EnrollStatus>,
    /// 断网保护（Z8b、Z8h，killswitch.rs）：macOS 上带断网保护的 moonsaged 才有；旧版没有这一块，是 None
    pub killswitch: Option<super::killswitch::KillswitchStatus>,
    /// 打洞直连（Z13d，Go 的 ctl.DirectStatus）：旧版 moonsaged 没有这一块，是 None
    pub direct: Option<DirectStatus>,
    /// 内网那一整段被别的路由占着、没加上黑洞时的说明（Z8b 方案 D12），原文；没有这回事是空
    pub blackhole_warning: String,
    /// 网卡没起来、因为隧道地址被别的网卡占着（Z9e，Windows），原文，例「10.20.0.101 被网卡 Ethernet 2 占着」；
    /// 这时 down 是 true、phase 停在稳定那一步。没有这回事（旧版 moonsaged、macOS）是空
    pub iface_busy: String,
    pub profile_pending: bool,
}

/// 打洞直连的现状（Go 的 ctl.DirectStatus，Z13d；Z8j 照抄）。只有名字、地址、状态、个数和往返，对端的候选地址、公钥不在这里。
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize, specta::Type)]
#[serde(default)]
pub struct DirectStatus {
    /// 最近一次取名单的结果（给人看的原文）
    pub list: String,
    #[serde(deserialize_with = "go_time")]
    #[specta(type = Option<f64>)]
    pub fetched: Option<f64>,
    #[serde(deserialize_with = "go_time")]
    #[specta(type = Option<f64>)]
    pub lease_end: Option<f64>,
    /// 协调口开着
    pub coord: bool,
    /// 直连网卡的名字；没建是空
    pub interface: String,
    /// 建不了直连网卡的原因
    pub interface_error: String,
    pub local_v6: i32,
    pub local_v4: i32,
    #[serde(deserialize_with = "null_vec")]
    #[specta(type = Vec<DirectPeer>)]
    pub peers: Vec<DirectPeer>,
}

/// 直连名单里的一台（Go 的 ctl.DirectPeer）。
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize, specta::Type)]
#[serde(default)]
pub struct DirectPeer {
    pub name: String,
    /// 内网地址（和设备列表的 address 对得上）
    pub address: String,
    /// waiting 等回音、heard 对方在、silent 没回音
    pub state: String,
    /// 隧道里 hello 来回一趟（经 VPS）
    pub rtt_ms: i32,
    pub v6: i32,
    pub v4: i32,
    #[serde(deserialize_with = "go_time")]
    #[specta(type = Option<f64>)]
    pub heard: Option<f64>,
    /// 包走哪条路：空是经 VPS，trying 在打洞，handshake 路验过、直连网卡在握手，direct 直连
    pub path: String,
    /// 直连走的哪一族：ipv6、lan（私网 IPv4）、ipv4（公网 IPv4）
    pub via: String,
    /// 直连的往返（探测包）
    pub direct_rtt_ms: i32,
    /// 连着几轮没打通
    pub fails: i32,
    /// 退避中：这一刻再打
    #[serde(deserialize_with = "go_time")]
    #[specta(type = Option<f64>)]
    pub retry: Option<f64>,
}

/// 登记到哪了（Go 的 ctl.EnrollStatus，Z8e）。不带任何秘密：登记码只在 enroll 命令的回话里（EnrollCode）。
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize, specta::Type)]
#[serde(default)]
pub struct EnrollStatus {
    /// waiting 等批准、expired 作废、cancelled 撤销、failed 取到的档案不对
    pub phase: String,
    pub name: String,
    pub fingerprint: String,
    pub front: String,
    pub panel: String,
    #[serde(deserialize_with = "go_time")]
    #[specta(type = Option<f64>)]
    pub created: Option<f64>,
    /// 过了这一刻二维码作废
    #[serde(deserialize_with = "go_time")]
    #[specta(type = Option<f64>)]
    pub code_expires: Option<f64>,
    /// 过了这一刻不再问前门、删钥匙
    #[serde(deserialize_with = "go_time")]
    #[specta(type = Option<f64>)]
    pub give_up: Option<f64>,
    #[serde(deserialize_with = "go_time")]
    #[specta(type = Option<f64>)]
    pub polled: Option<f64>,
    pub poll_err: String,
    pub why: String,
}

/// 二维码的内容（Go 的 ctl.EnrollCode）：登记码和批准页地址。里面有预共享密钥和一次性令牌：
/// 只拿来画二维码、给用户复制，不打日志（主线 11-17 决定 1），所以 Debug 里抹掉。
#[derive(Clone, Default, PartialEq, Eq, Deserialize, Serialize, specta::Type)]
#[serde(default)]
pub struct EnrollCode {
    pub code: String,
    pub url: String,
}

impl std::fmt::Debug for EnrollCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("EnrollCode(<set, not printed>)")
    }
}

/// 一行日志。
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize, specta::Type)]
#[serde(default)]
pub struct LogLine {
    pub seq: f64,
    #[serde(deserialize_with = "go_time")]
    #[specta(type = Option<f64>)]
    pub time: Option<f64>,
    pub text: String,
}

/// app 命令的回话（Go 的 ctl.AppFacts，Z8d）：自动配置的订阅、虚拟网卡参数，内网保底层要的网段、名字、VPS 地址。
/// 订阅地址里有令牌：不打进日志（决定 1），所以 Debug 里抹掉它。
#[derive(Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct AppFacts {
    pub node: String,
    pub subscription: String,
    pub panel_url: Option<String>,
    pub profile_pending: bool,
    pub profile_verified: bool,
    /// 档案 tun 段原样（mihomo 的写法）；档案里没有是 None
    pub tun: Option<serde_json::Value>,
    #[serde(deserialize_with = "null_vec")]
    pub awg_cidrs: Vec<String>,
    pub interface: String,
    #[serde(deserialize_with = "null_vec")]
    pub vps: Vec<String>,
    #[serde(deserialize_with = "null_vec")]
    pub front_domains: Vec<String>,
    /// 档案 hosts；旧服务端的档案里没有，是 None
    pub hosts: Option<BTreeMap<String, String>>,
    /// 在家时的名字 → 家里地址；不在家没有
    pub home_names: BTreeMap<String, String>,
    #[serde(deserialize_with = "go_time")]
    pub profile_refreshed: Option<f64>,
}

impl std::fmt::Debug for AppFacts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppFacts")
            .field("node", &self.node)
            .field(
                "subscription",
                &if self.subscription.is_empty() {
                    ""
                } else {
                    "<set, not printed>"
                },
            )
            .field("tun", &self.tun)
            .field("awg_cidrs", &self.awg_cidrs)
            .field("interface", &self.interface)
            .field("vps", &self.vps)
            .field("front_domains", &self.front_domains)
            .field("hosts", &self.hosts)
            .field("home_names", &self.home_names)
            .field("profile_refreshed", &self.profile_refreshed)
            .finish()
    }
}

/// 一答。
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Response {
    pub err: Option<String>,
    pub status: Option<Status>,
    pub logs: Option<Vec<LogLine>>,
    pub app: Option<AppFacts>,
    pub enroll: Option<EnrollStatus>,
    pub code: Option<EnrollCode>,
    /// devices（Z8f）
    pub devices: Option<super::devices::DevicesView>,
    /// devices 改置顶：给人看的那句
    pub msg: Option<String>,
    pub profile_verified: bool,
}

/// 连控制口出的错，各对一句给人看的话（Z8c 方案第一节 4）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
pub enum CtlError {
    /// 套接字不在，或在但没人听：moonsaged 没装或没在跑
    NotRunning,
    /// 没权限连：当前用户不在 admin 组（Windows：不在 Administrators 组）
    NoPermission,
    /// 连上了，10 秒没回话
    NoReply,
    /// 回的不是 JSON，或缺该有的部分：moonsaged 和 App 的版本对不上
    BadReply(String),
    /// moonsaged 自己报的错，照原文（本来就是中文）
    Daemon(String),
    // macOS 上不出（只有 Windows 的 ctl_win 认对端）
    #[cfg_attr(not(windows), allow(dead_code))]
    /// Windows：控制口另一头不是 SCM 登记的 MoonSage 服务（属主、进程、账户对不上），不把问话交给它（Z9c，方案 D3）
    NotService(String),
}

impl CtlError {
    /// 横幅上的那句话。
    pub fn message(&self) -> String {
        self.text().render()
    }

    /// 横幅上那句话的文案键和占位。
    pub fn text(&self) -> Text {
        match self {
            Self::NotRunning => Text::plain("moonsage.err.ctl.notRunning"),
            #[cfg(windows)]
            Self::NoPermission => Text::plain("moonsage.err.ctl.noPermissionWin"),
            // Linux 桌面设置完成后，控制口才给选中的本地管理员组读。
            #[cfg(target_os = "linux")]
            Self::NoPermission => Text::with("moonsage.err.ctl.noPermissionLinux", "group", socket_admin_group()),
            #[cfg(target_os = "macos")]
            Self::NoPermission => Text::plain("moonsage.err.ctl.noPermission"),
            Self::NoReply => Text::plain("moonsage.err.ctl.noReply"),
            Self::BadReply(_) => Text::plain("moonsage.err.ctl.badReply"),
            Self::Daemon(e) if self.outdated() => Text::with("moonsage.err.ctl.outdated", "error", e.clone()),
            // moonsaged 自己报的错照原文
            Self::Daemon(e) => Text::raw(e.clone()),
            Self::NotService(why) => Text::with("moonsage.err.ctl.notService", "why", why.clone()),
        }
    }

    /// moonsaged 比 App 旧，不认识这条命令（Z8g 第一节 9）：不算出错，升级以后就好了。
    /// 只认现在的 moonsaged 平常模式下一定认的几条（命令行版 0.1.0 没有 app、devices、link）；enroll 不算：
    /// 现在的 moonsaged 登记完、平常模式下也回「不认识的命令 enroll」（z8-mac 实测撞上）。
    pub fn outdated(&self) -> bool {
        matches!(self, Self::Daemon(m) if ["app", "devices", "link"].iter().any(|c| m == &format!("不认识的命令 {c}")))
    }

    /// 给前端的种类名（和 serde 的 kind 一样）。
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::NotRunning => "not_running",
            Self::NoPermission => "no_permission",
            Self::NoReply => "no_reply",
            Self::BadReply(_) => "bad_reply",
            Self::Daemon(_) => "daemon",
            Self::NotService(_) => "not_service",
        }
    }
}

#[cfg(target_os = "linux")]
fn socket_admin_group() -> &'static str {
    let Ok(meta) = std::fs::metadata(SOCKET) else {
        return "sudo / wheel";
    };
    let gid = Some(meta.gid());
    let groups = std::fs::read_to_string("/etc/group").unwrap_or_default();
    for name in ["sudo", "wheel"] {
        if groups.lines().any(|line| {
            let mut fields = line.split(':');
            fields.next() == Some(name) && fields.nth(1).and_then(|g| g.parse().ok()) == gid
        }) {
            return name;
        }
    }
    "sudo / wheel"
}

#[cfg(unix)]
fn connect_error(e: &std::io::Error) -> CtlError {
    match e.kind() {
        // 文件不在，或在但没人听（moonsaged 死了留下的）
        ErrorKind::NotFound | ErrorKind::ConnectionRefused => CtlError::NotRunning,
        ErrorKind::PermissionDenied => CtlError::NoPermission,
        ErrorKind::TimedOut | ErrorKind::WouldBlock => CtlError::NoReply,
        _ => CtlError::NotRunning,
    }
}

pub(super) fn io_error(e: &std::io::Error) -> CtlError {
    match e.kind() {
        ErrorKind::TimedOut | ErrorKind::WouldBlock => CtlError::NoReply,
        _ => CtlError::BadReply(e.to_string()),
    }
}

/// 读一答：一行，最多 MAX_REPLY（Unix、Windows 共用）。
pub(super) fn read_reply(r: impl Read) -> Result<String, CtlError> {
    let mut line = String::new();
    let n = BufReader::new(r.take(MAX_REPLY))
        .read_line(&mut line)
        .map_err(|e| io_error(&e))?;
    if n == 0 {
        return Err(CtlError::NoReply);
    }
    if !line.ends_with('\n') && n as u64 >= MAX_REPLY {
        return Err(CtlError::BadReply("reply is over 1 MB".into()));
    }
    Ok(line)
}

/// 连上、写一问、读一答（macOS：Unix 套接字，读写各等 timeout）。
#[cfg(unix)]
fn exchange(socket: &Path, req: &str, timeout: Duration) -> Result<String, CtlError> {
    let mut c = UnixStream::connect(socket).map_err(|e| connect_error(&e))?;
    c.set_read_timeout(Some(timeout)).map_err(|e| io_error(&e))?;
    c.set_write_timeout(Some(timeout)).map_err(|e| io_error(&e))?;
    c.write_all(req.as_bytes()).map_err(|e| io_error(&e))?;
    read_reply(c)
}

#[cfg(windows)]
use super::ctl_win::exchange;

/// 问一次，读写各等 timeout。
pub fn call_with(socket: &Path, req: &Request, timeout: Duration) -> Result<Response, CtlError> {
    let line = exchange(socket, &req.line(), timeout)?;
    let resp: Response = serde_json::from_str(&line).map_err(|e| CtlError::BadReply(e.to_string()))?;
    match resp.err {
        Some(e) if !e.is_empty() => Err(CtlError::Daemon(e)),
        _ => Ok(resp),
    }
}

/// 问一次现状。
pub fn status(socket: &Path) -> Result<Status, CtlError> {
    call_with(socket, &Request::status(), IO_TIMEOUT)?
        .status
        .ok_or_else(|| CtlError::BadReply("reply has no status".into()))
}

/// 问一次 App 合配置要的几样（Z8d）。
pub fn app(socket: &Path) -> Result<AppFacts, CtlError> {
    call_with(socket, &Request::app(), IO_TIMEOUT)?
        .app
        .ok_or_else(|| CtlError::BadReply("reply has no app".into()))
}

/// 问一次登记到哪了（Z8e）：等批准、二维码没作废时带登记码。
pub fn enroll(socket: &Path) -> Result<(Option<EnrollStatus>, Option<EnrollCode>), CtlError> {
    let r = call_with(socket, &Request::enroll(), IO_TIMEOUT)?;
    Ok((r.enroll, r.code))
}

/// 取日志。
pub fn logs(socket: &Path, n: i64, after: u64) -> Result<Vec<LogLine>, CtlError> {
    Ok(call_with(socket, &Request::logs(n, after), IO_TIMEOUT)?
        .logs
        .unwrap_or_default())
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::moonsage::tray_text::tests::render_in;
    use std::io::BufReader;
    use std::os::unix::net::UnixListener;
    use std::path::PathBuf;

    // 样本里的「现在」：2026-11-17T09:31:00Z（Go golden_test.go 的 t0）
    const T0: f64 = 1_794_907_860_000.0;

    fn sample(name: &str) -> String {
        std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("src/moonsage/testdata")
                .join(name),
        )
        .unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    fn parse(name: &str) -> Response {
        serde_json::from_str(&sample(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    // 套接字放 /tmp 下的短目录：macOS 上 Unix 套接字路径不能超过 104 字节
    struct TempSock(PathBuf);
    impl TempSock {
        fn new(tag: &str) -> Self {
            let dir = PathBuf::from(format!("/tmp/ms-{}-{tag}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
        fn path(&self) -> PathBuf {
            self.0.join("s")
        }
    }
    impl Drop for TempSock {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    // 起一个只答一次的假控制口：读一行，回 reply（None 是不回话、一直挂着）
    fn serve_once(sock: &Path, reply: Option<&'static str>) -> std::thread::JoinHandle<String> {
        let l = UnixListener::bind(sock).unwrap();
        std::thread::spawn(move || {
            let (mut c, _) = l.accept().unwrap();
            let mut line = String::new();
            BufReader::new(c.try_clone().unwrap()).read_line(&mut line).unwrap();
            match reply {
                Some(r) => {
                    c.write_all(r.as_bytes()).unwrap();
                }
                None => std::thread::sleep(Duration::from_millis(600)),
            }
            line
        })
    }

    // Z8j：Z13d 的打洞直连照 Go 的字段读出来；旧版没有这一块是 None
    #[test]
    fn reads_direct_status() {
        assert_eq!(parse("status-udp.json").status.unwrap().direct, None);
        let d = parse("status-direct.json").status.unwrap().direct.unwrap();
        assert!(d.coord);
        assert_eq!((d.interface.as_str(), d.local_v6, d.local_v4), ("utun7", 1, 2));
        assert_eq!(d.lease_end, Some(T0 + 42.0 * 60_000.0));
        let by = |name: &str| d.peers.iter().find(|p| p.name == name).unwrap();
        let nas = by("test-nas");
        assert_eq!(
            (
                nas.address.as_str(),
                nas.path.as_str(),
                nas.via.as_str(),
                nas.direct_rtt_ms,
                nas.rtt_ms
            ),
            ("10.99.0.3", "direct", "ipv6", 9, 41)
        );
        assert_eq!(nas.heard, Some(T0 - 10_000.0));
        assert_eq!(
            (by("test-desktop").path.as_str(), by("test-desktop").via.as_str()),
            ("handshake", "lan")
        );
        assert_eq!(by("office-pc").path, "trying");
        let far = by("build-server");
        assert_eq!((far.path.as_str(), far.fails, far.retry), ("", 5, Some(T0 + 300_000.0)));
    }

    // A1：每份 Go 出的样本都读得出
    #[test]
    fn reads_every_go_sample() {
        for name in [
            "status-udp.json",
            "status-tcp.json",
            "status-down.json",
            "status-switching.json",
            "status-pinned-tcp.json",
            "status-first.json",
            "status-link-down.json",
            "status-direct.json",
            "status-iface-busy.json",
            "status-err.json",
            "logs.json",
        ] {
            let _ = parse(name);
        }
        let udp = parse("status-udp.json").status.unwrap();
        assert_eq!(
            (udp.path.as_str(), udp.phase.as_str(), udp.pin.as_str()),
            ("udp", "udp", "auto")
        );
        assert_eq!(udp.udp_entry, "主入口");
        assert_eq!(udp.last_switch, Some(T0 - 120_000.0));
        assert_eq!(udp.home.as_ref().map(|h| h.state.as_str()), Some("away"));

        let tcp = parse("status-tcp.json").status.unwrap();
        assert_eq!(tcp.next_try, Some(T0 + 240_000.0));
        assert_eq!(tcp.tcp_since, Some(T0 - 720_000.0));

        assert_eq!(udp.address, "10.99.0.2");
        assert!(!udp.link_down);
        let link = parse("status-link-down.json").status.unwrap();
        assert!(link.link_down);
        assert_eq!(link.link_since, Some(T0 - 300_000.0));

        let down = parse("status-down.json").status.unwrap();
        assert!(down.down);
        assert_eq!(down.down_since, Some(T0 - 90_000.0));

        // Z9e：网卡没起来（隧道地址被别的网卡占着）带出原因；平常是空
        let busy = parse("status-iface-busy.json").status.unwrap();
        assert!(busy.down && !busy.awg_ok);
        assert_eq!(busy.iface_busy, "10.99.0.2 被网卡 awgA 占着");
        assert_eq!(udp.iface_busy, "");

        let logs = parse("logs.json").logs.unwrap();
        assert_eq!(logs.len(), 2);
        assert_eq!(logs[1].seq, 42.0);
    }

    // A1 边界：第一次起来，时刻全是零值、没有 home、没有地址
    #[test]
    fn zero_times_and_missing_parts() {
        let s = parse("status-first.json").status.unwrap();
        assert_eq!(s.last_switch, None);
        assert_eq!(s.handshake, None);
        assert_eq!(s.down_since, None);
        assert!(s.started.is_some());
        assert_eq!(s.home, None);
        assert_eq!(s.address, "");
        assert_eq!(parse("status-err.json").err.as_deref(), Some("不认识的命令 statuz"));
    }

    // Z8d 验收题 6：app 的两份样本读得出；多一个不认识的字段不报错；Debug 里没有订阅地址
    #[test]
    fn reads_app_samples() {
        let a = parse("app-home.json").app.unwrap();
        assert_eq!(a.node, "z8c-test");
        assert!(a.subscription.ends_with("/clash-z8c-test.yaml"));
        assert_eq!(a.awg_cidrs, ["10.99.0.0/24"]);
        assert_eq!(a.interface, "utun4");
        assert_eq!(a.vps, ["203.0.113.10"]);
        assert_eq!(a.front_domains, ["www.moonsage.test"]);
        assert_eq!(
            a.hosts
                .as_ref()
                .and_then(|h| h.get("vps.moonsage.test"))
                .map(String::as_str),
            Some("10.99.0.1")
        );
        assert_eq!(
            a.home_names.get("git.moonsage.test").map(String::as_str),
            Some("192.168.104.1")
        );
        assert_eq!(
            a.tun.as_ref().and_then(|t| t.get("stack")),
            Some(&serde_json::json!("mixed"))
        );
        assert_eq!(a.profile_refreshed, Some(T0 - 3.0 * 3_600_000.0));
        assert!(!format!("{a:?}").contains("abab"), "订阅地址不能进 Debug");

        let first = parse("app-first.json").app.unwrap();
        assert_eq!((first.tun, first.hosts, first.profile_refreshed), (None, None, None));
        assert!(first.vps.is_empty() && first.home_names.is_empty());

        let mut v: serde_json::Value = serde_json::from_str(&sample("app-home.json")).unwrap();
        v["app"]["field_from_the_future"] = serde_json::json!(1);
        assert!(serde_json::from_value::<Response>(v).unwrap().app.is_some());
        assert_eq!(Request::app().line(), sample("request-app.json"));
        assert_eq!(
            parse("status-udp.json").status.unwrap().udp_entries,
            ["主入口", "备用 1"]
        );
    }

    // A1 边界：多一个不认识的字段不拒（ctl 以后会加字段）
    // Z8g A13：命令行版 0.1.0（c95def1）的 moonsaged。样本用 c95def1 的 ctl 出（只有测试值），不随 Go 的 golden 更新
    #[test]
    fn old_daemon_0_1_0() {
        let s = parse("status-0.1.0.json").status.unwrap();
        assert_eq!(s.version, "0.1.0-c95def1");
        assert_eq!(s.node, "test-mac");
        assert!(s.enroll.is_none() && s.address.is_empty() && s.udp_entries.is_empty());
        let e = CtlError::Daemon(parse("unknown-app-0.1.0.json").err.unwrap());
        assert!(e.outdated());
        assert_eq!(e.text().key, "moonsage.err.ctl.outdated");
        for other in [
            // 现在的 moonsaged 平常模式下不认 enroll（只在待登记时认），不是版本旧
            CtlError::Daemon("不认识的命令 enroll".into()),
            CtlError::Daemon("要 root".into()),
            CtlError::NotRunning,
            CtlError::BadReply("x".into()),
        ] {
            assert!(!other.outdated(), "{other:?}");
        }
    }

    #[test]
    fn unknown_fields_are_ignored() {
        let mut v: serde_json::Value = serde_json::from_str(&sample("status-udp.json")).unwrap();
        v["status"]["field_from_the_future"] = serde_json::json!({"x": 1});
        v["also_new"] = serde_json::json!(true);
        let r: Response = serde_json::from_value(v).unwrap();
        assert_eq!(r.status.unwrap().path, "udp");
    }

    // A3：发出去的那一行和 Go 的 json.Encoder 一字不差
    #[test]
    fn request_lines_match_go() {
        assert_eq!(Request::status().line(), sample("request-status.json"));
        assert_eq!(Request::logs(20, 40).line(), sample("request-logs.json"));
        assert_eq!(
            Request::refresh_profile().line(),
            sample("request-refresh-profile.json")
        );
    }

    // A4：出错的几种都对上第一节 4 那张表
    #[test]
    fn socket_missing_is_not_running() {
        let t = TempSock::new("missing");
        assert_eq!(status(&t.path()), Err(CtlError::NotRunning));
        assert_eq!(render_in("zh", &CtlError::NotRunning.text()), "moonsaged 没装或没在跑");
    }

    #[test]
    fn stale_socket_file_is_not_running() {
        use socket2::{Domain, SockAddr, Socket, Type};

        let t = TempSock::new("stale");
        let path = t.path();
        let socket = Socket::new(Domain::UNIX, Type::STREAM, None).unwrap();
        // Bind without listening so a concurrent fork cannot keep a listener alive before exec.
        socket.bind(&SockAddr::unix(&path).unwrap()).unwrap();
        drop(socket);
        assert!(path.exists());
        assert_eq!(status(&path), Err(CtlError::NotRunning));
    }

    #[test]
    fn no_permission() {
        use std::os::unix::fs::PermissionsExt as _;
        let t = TempSock::new("perm");
        let _l = UnixListener::bind(t.path()).unwrap();
        std::fs::set_permissions(t.path(), std::fs::Permissions::from_mode(0o000)).unwrap();
        if unsafe { libc::geteuid() } == 0 {
            return; // root 不受权限位限制，这题在 root 下不成立
        }
        assert_eq!(status(&t.path()), Err(CtlError::NoPermission));
        #[cfg(target_os = "macos")]
        assert_eq!(
            render_in("zh", &CtlError::NoPermission.text()),
            "当前用户不在 admin 组，看不到内网状态"
        );
        #[cfg(target_os = "linux")]
        assert!(render_in("zh", &CtlError::NoPermission.text()).contains(socket_admin_group()));
    }

    #[test]
    fn no_reply_times_out() {
        let t = TempSock::new("silent");
        let h = serve_once(&t.path(), None);
        let got = call_with(&t.path(), &Request::status(), Duration::from_millis(200));
        assert_eq!(got, Err(CtlError::NoReply));
        assert_eq!(h.join().unwrap(), "{\"cmd\":\"status\"}\n");
        assert_eq!(render_in("zh", &CtlError::NoReply.text()), "moonsaged 没回话");
    }

    #[test]
    fn half_line_is_bad_reply() {
        let t = TempSock::new("half");
        let _h = serve_once(&t.path(), Some("{\"status\":{\"path\":"));
        assert!(matches!(status(&t.path()), Err(CtlError::BadReply(_))));
        assert_eq!(
            render_in("zh", &CtlError::BadReply(String::new()).text()),
            "moonsaged 和 App 的版本对不上"
        );
    }

    // 独立审查 11-17：一行没有上限，坏掉的 moonsaged 能把 App 的内存吃光。超过 1 MB 当版本对不上
    #[test]
    fn oversized_reply_is_bad_reply() {
        let t = TempSock::new("big");
        let l = UnixListener::bind(t.path()).unwrap();
        let h = std::thread::spawn(move || {
            let (mut c, _) = l.accept().unwrap();
            let mut line = String::new();
            BufReader::new(c.try_clone().unwrap()).read_line(&mut line).unwrap();
            let chunk = vec![b'x'; 64 * 1024];
            for _ in 0..40 {
                if c.write_all(&chunk).is_err() {
                    break;
                }
            }
        });
        assert!(matches!(status(&t.path()), Err(CtlError::BadReply(_))));
        let _ = h.join();
    }

    #[test]
    fn missing_status_is_bad_reply() {
        let t = TempSock::new("nostatus");
        let _h = serve_once(&t.path(), Some("{}\n"));
        assert!(matches!(status(&t.path()), Err(CtlError::BadReply(_))));
    }

    #[test]
    fn daemon_error_is_shown_as_is() {
        let t = TempSock::new("err");
        let _h = serve_once(&t.path(), Some("{\"err\":\"改线路要 root：sudo moonsage path udp\"}\n"));
        let e = status(&t.path()).unwrap_err();
        assert_eq!(e, CtlError::Daemon("改线路要 root：sudo moonsage path udp".into()));
        assert_eq!(render_in("en", &e.text()), "改线路要 root：sudo moonsage path udp");
    }

    #[test]
    fn good_reply_round_trip() {
        let t = TempSock::new("ok");
        let h = serve_once(&t.path(), Some(include_str!("testdata/status-tcp.json")));
        let s = status(&t.path()).unwrap();
        assert_eq!(s.path, "tcp");
        assert_eq!(h.join().unwrap(), "{\"cmd\":\"status\"}\n");
    }

    #[test]
    fn logs_round_trip() {
        let t = TempSock::new("logs");
        let h = serve_once(&t.path(), Some(include_str!("testdata/logs.json")));
        let got = logs(&t.path(), 20, 40).unwrap();
        assert_eq!(got[0].text, "切回 UDP 主入口，观察 60 秒稳定，停掉 TCP 备用线路");
        assert_eq!(h.join().unwrap(), sample("request-logs.json"));
    }

    // Z8e 验收题 15：登记模式的样本读得出；status 的 enroll 段没有码；enroll 回话等批准时带码、作废后不带；Debug 里没有码
    #[test]
    fn reads_enroll_samples() {
        let st = parse("status-enroll-waiting.json").status.unwrap();
        assert_eq!((st.phase.as_str(), st.down), ("enroll", true));
        let e = st.enroll.as_ref().unwrap();
        assert_eq!(
            (
                e.phase.as_str(),
                e.name.as_str(),
                e.fingerprint.as_str(),
                e.front.as_str()
            ),
            ("waiting", "z8e-test", "0123456789abcdef", "www.moonsage.test")
        );
        assert_eq!(e.code_expires, Some(T0 + 210_000.0));
        assert_eq!(e.give_up, Some(T0 + 510_000.0));
        assert_eq!(e.polled, Some(T0 - 2_000.0));
        assert_eq!(e.poll_err, "");
        let x = parse("status-enroll-expired.json").status.unwrap().enroll.unwrap();
        assert_eq!(x.phase, "expired");
        assert!(x.poll_err.contains("连不上") && !x.why.is_empty());

        let w = parse("enroll-waiting.json");
        let code = w.code.clone().unwrap();
        assert!(code.url.starts_with("http://10.20.0.1:9080/network/devices/approve/#"));
        assert!(code.url.ends_with(&code.code));
        assert_eq!(w.enroll.as_ref().map(|e| e.phase.as_str()), Some("waiting"));
        assert!(!format!("{w:?}").contains(&code.code), "Debug 里不许有登记码");
        assert!(parse("enroll-expired.json").code.is_none());
        assert_eq!(
            parse("enroll-err.json").err.as_deref(),
            Some("还没登记：先 sudo moonsage enroll")
        );
        assert!(parse("status-udp.json").status.unwrap().enroll.is_none());
    }

    #[test]
    fn asks_enroll() {
        let d = TempSock::new("enroll");
        let reply: &'static str = Box::leak(sample("enroll-waiting.json").into_boxed_str());
        let h = serve_once(&d.path(), Some(reply));
        let (e, code) = enroll(&d.path()).unwrap();
        assert_eq!(h.join().unwrap(), sample("request-enroll.json"));
        assert_eq!(e.map(|e| e.phase), Some("waiting".into()));
        assert!(code.is_some());
    }
}
