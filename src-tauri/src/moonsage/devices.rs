// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。「设备」页签（Z8f，设计 6.6）：问控制口 devices，回话照 moonsage 仓库 client/internal/devices
// 的 Report.JSON（和 moonsage devices --json 一样）。判断都在 moonsaged 里，这里只读、只转给前端，不另判。
// 样本 testdata/devices-*.json 由那边 go test ./internal/devices -run Golden -update 出（Z8f 方案）。

use super::ctl::{self, CtlError, Request, go_time, null_vec};
use super::tray_text::Text;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeSet;
use std::net::Ipv4Addr;
use std::path::Path;
use std::sync::Mutex;

/// Go 的 time.Duration 是纳秒整数；给前端是毫秒。没有（0、null）是 None。
fn ns_ms<'de, D: Deserializer<'de>>(d: D) -> Result<Option<f64>, D::Error> {
    Ok(Option::<i64>::deserialize(d)?
        .filter(|n| *n > 0)
        .map(|n| n as f64 / 1e6))
}

/// 一条授权范围（设计 7.5 的 scopes）。
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize, specta::Type)]
#[serde(default)]
pub struct DeviceScope {
    /// all、tcp、udp；认不出是 unknown
    pub protocol: String,
    /// 闭区间端口段
    #[serde(deserialize_with = "null_vec")]
    #[specta(type = Vec<Vec<u32>>)]
    pub ports: Vec<Vec<u32>>,
    /// 面板的原话
    pub text: String,
}

/// VPS 看到的在线。
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize, specta::Type)]
#[serde(default)]
pub struct DeviceOnline {
    pub state: String,
    /// Unix 秒，按 VPS 的钟
    pub last_handshake: Option<f64>,
}

/// 这台探什么（Go 的 devices.Plan）。
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize, specta::Type)]
#[serde(default)]
pub struct DevicePlan {
    #[serde(deserialize_with = "null_vec")]
    #[specta(type = Vec<u32>)]
    pub ports: Vec<u32>,
    pub skipped: u32,
    pub ping: bool,
    /// 不探的码
    pub reason: String,
    pub ranges: bool,
    pub udp: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize, specta::Type)]
#[serde(default)]
pub struct PortResult {
    pub port: u32,
    pub ok: bool,
    #[serde(rename(deserialize = "rtt_ns", serialize = "rtt_ms"), deserialize_with = "ns_ms")]
    #[specta(type = Option<f64>)]
    pub rtt_ms: Option<f64>,
    pub fail: String,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize, specta::Type)]
#[serde(default)]
pub struct PingResult {
    pub ok: bool,
    #[serde(rename(deserialize = "rtt_ns", serialize = "rtt_ms"), deserialize_with = "ns_ms")]
    #[specta(type = Option<f64>)]
    pub rtt_ms: Option<f64>,
    pub fail: String,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize, specta::Type)]
#[serde(default)]
pub struct DeviceMeasured {
    #[serde(deserialize_with = "null_vec")]
    #[specta(type = Vec<PortResult>)]
    pub ports: Vec<PortResult>,
    pub ping: Option<PingResult>,
    /// 测的时刻（毫秒）
    #[serde(deserialize_with = "go_time")]
    #[specta(type = Option<f64>)]
    pub at: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize, specta::Type)]
#[serde(default)]
pub struct DeviceConn {
    pub port: u32,
    pub inbound: bool,
}

/// 断在哪（Go 的 devices.Verdict）。
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize, specta::Type)]
#[serde(default)]
pub struct DeviceConclusion {
    pub segment: u32,
    pub code: String,
    /// 没通的端口
    #[serde(deserialize_with = "null_vec")]
    #[specta(type = Vec<u32>)]
    pub ports: Vec<u32>,
    /// 其中拒绝连接的（对方在，端口上没有服务在听）
    #[serde(deserialize_with = "null_vec")]
    #[specta(type = Vec<u32>)]
    pub refused: Vec<u32>,
    /// 其中没有应答的（多半是对方防火墙没放行）
    #[serde(deserialize_with = "null_vec")]
    #[specta(type = Vec<u32>)]
    pub silent: Vec<u32>,
}

/// 一台设备（Go 的 devices.JSONDevice）。
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize, specta::Type)]
#[serde(default)]
pub struct Device {
    pub name: String,
    pub kind: String,
    pub address: String,
    /// mutual、outbound、inbound
    pub direction: String,
    /// bad、ok、off、quiet、unknown、unseen
    pub state: String,
    pub pinned: bool,
    pub online: DeviceOnline,
    #[serde(deserialize_with = "null_vec")]
    #[specta(type = Vec<String>)]
    pub domains: Vec<String>,
    #[serde(deserialize_with = "null_vec")]
    #[specta(type = Vec<DeviceScope>)]
    pub outbound: Vec<DeviceScope>,
    #[serde(deserialize_with = "null_vec")]
    #[specta(type = Vec<DeviceScope>)]
    pub inbound: Vec<DeviceScope>,
    pub plan: Option<DevicePlan>,
    pub measured: Option<DeviceMeasured>,
    #[serde(deserialize_with = "null_vec")]
    #[specta(type = Vec<DeviceConn>)]
    pub connections: Vec<DeviceConn>,
    pub conclusion: DeviceConclusion,
}

/// 本机到 VPS 那一段（第 1 段）。
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize, specta::Type)]
#[serde(default)]
pub struct DevicesLine {
    pub node: String,
    pub down: bool,
    /// daemon、unreachable、link_down
    pub reason: String,
    pub path: String,
    pub udp_entry: String,
    #[serde(rename(deserialize = "rtt_ns", serialize = "rtt_ms"), deserialize_with = "ns_ms")]
    #[specta(type = Option<f64>)]
    pub rtt_ms: Option<f64>,
    pub rtt_fail: String,
}

/// 一次 devices 的回话。
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize, specta::Type)]
#[serde(default)]
pub struct DevicesView {
    pub node: String,
    pub panel_url: Option<String>,
    /// VPS 的钟（Unix 秒）
    pub vps_now: f64,
    pub online_available: bool,
    pub line: DevicesLine,
    pub stale: bool,
    pub connections_err: String,
    /// 连接表里读不懂、跳过的行数（表照用）
    pub connections_skipped: u32,
    pub probe_limited: bool,
    /// 期限到了还没探完：这一轮测的都不算，照记着的上次给
    pub probe_cut: bool,
    #[serde(deserialize_with = "null_vec")]
    #[specta(type = Vec<Device>)]
    pub devices: Vec<Device>,
}

/// 探谁（Go 的 devices.Probe）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum DevicesProbe {
    None,
    Open,
    All,
    One,
}

impl DevicesProbe {
    const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Open => "open",
            Self::All => "all",
            Self::One => "one",
        }
    }
}

/// 问一次设备。name 是选中的（open）或要探的（one）那台。
pub fn fetch(socket: &Path, probe: DevicesProbe, name: &str) -> Result<DevicesView, CtlError> {
    let mut view = ctl::call_with(socket, &Request::devices(probe.as_str(), name), ctl::IO_TIMEOUT)?
        .devices
        .ok_or_else(|| CtlError::BadReply("reply has no devices".into()))?;
    view.panel_url = ctl::app(socket)
        .ok()
        .filter(|facts| facts.node == view.node)
        .and_then(|facts| facts.panel_url);
    remember(&view);
    Ok(view)
}

/// 最近一次 devices 回话里、本机可访问的设备地址：「打开网页 / 远程桌面 / 屏幕共享」只认这些，
/// 前端不能让它打开任意地址（Z8f 独立审查低 5）。
static KNOWN: Mutex<BTreeSet<Ipv4Addr>> = Mutex::new(BTreeSet::new());

fn remember(view: &DevicesView) {
    let set = view
        .devices
        .iter()
        .filter(|d| !d.outbound.is_empty())
        .filter_map(|d| d.address.parse().ok())
        .collect();
    *KNOWN.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = set;
}

fn known(ip: Ipv4Addr) -> bool {
    KNOWN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .contains(&ip)
}

/// 置顶、取消置顶（和 moonsage devices -pin、-unpin 同一个文件）。回 moonsaged 那句话。
pub fn star(socket: &Path, name: &str, on: bool) -> Result<String, CtlError> {
    Ok(ctl::call_with(socket, &Request::star(name, on), ctl::IO_TIMEOUT)?
        .msg
        .unwrap_or_default())
}

/// 选中设备「打开」那几样（设计 6.6 的操作）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum OpenKind {
    Https,
    Http,
    /// 远程桌面（Windows App 认 rdp://）
    Rdp,
    /// 屏幕共享（macOS 自带的认 vnc://）
    Vnc,
}

/// 拼打开的地址：地址只认 IPv4（AWG 的内网地址），先核再拼，不把别的字样带进链接。
pub fn open_url(kind: OpenKind, address: &str) -> Option<String> {
    let ip: Ipv4Addr = address.parse().ok()?;
    if !known(ip) {
        return None;
    }
    Some(match kind {
        OpenKind::Https => format!("https://{ip}/"),
        OpenKind::Http => format!("http://{ip}/"),
        OpenKind::Rdp => format!("rdp://full%20address=s:{ip}:3389"),
        OpenKind::Vnc => format!("vnc://{ip}"),
    })
}

/// 打不开时那句话：多半是这台电脑上没有认这种链接的程序。
pub const fn open_failed(kind: OpenKind) -> Text {
    match kind {
        OpenKind::Rdp => Text::plain("moonsage.devices.openFailed.rdp"),
        OpenKind::Vnc => Text::plain("moonsage.devices.openFailed.vnc"),
        OpenKind::Https | OpenKind::Http => Text::plain("moonsage.devices.openFailed.browser"),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::moonsage::ctl::Response;

    fn sample(name: &str) -> String {
        let p = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src/moonsage/testdata")
            .join(name);
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    }

    fn view(name: &str) -> DevicesView {
        let r: Response = serde_json::from_str(&sample(name)).unwrap();
        r.devices.unwrap_or_else(|| panic!("{name} 没有 devices"))
    }

    /// X11：VPS 开着临时端口拦截时，不受限的一对是「全部协议 · 1-49151」：protocol all 带端口段，照原样传给前端
    #[test]
    fn reads_all_protocols_with_port_ranges() {
        let v = view("devices-ephemeral.json");
        let dev = v.devices.iter().find(|d| d.name == "dev-box").expect("dev-box");
        assert_eq!(dev.outbound[0].protocol, "all");
        assert_eq!(dev.outbound[0].ports, vec![vec![1, 49151]]);
        assert_eq!(dev.outbound[0].text, "全部协议 · 1-49151");
        let plan = dev.plan.as_ref().expect("plan");
        assert!(plan.ping && plan.ranges && plan.ports.is_empty());
    }

    #[test]
    fn reads_every_devices_sample() {
        for name in [
            "devices-many.json",
            "devices-few.json",
            "devices-tcp.json",
            "devices-limited.json",
            "devices-down.json",
            "devices-unreachable.json",
            "devices-link-down.json",
            "devices-empty.json",
            "devices-ephemeral.json",
        ] {
            // 手动断开不问 VPS、不列旧的：只有它没有节点名
            let v = view(name);
            assert_eq!(v.node.is_empty(), name == "devices-link-down.json", "{name}");
        }
    }

    #[test]
    fn many_devices_sample_has_what_the_page_needs() {
        let v = view("devices-many.json");
        assert!(v.devices.len() > 20);
        assert_eq!(v.vps_now, 1_794_907_860.0);
        assert_eq!(v.line.rtt_ms, Some(38.0));
        let desk = &v.devices[0];
        assert_eq!(
            (desk.name.as_str(), desk.state.as_str(), desk.direction.as_str()),
            ("test-desktop", "bad", "mutual")
        );
        assert_eq!(
            desk.conclusion,
            DeviceConclusion {
                segment: 3,
                code: "ports_silent".into(),
                ports: vec![3389],
                refused: vec![],
                silent: vec![3389]
            }
        );
        let win = v.devices.iter().find(|d| d.name == "win-srv").unwrap();
        assert_eq!(
            (win.conclusion.code.as_str(), win.conclusion.refused.as_slice()),
            ("ports_refused", &[3389][..])
        );
        let m = desk.measured.as_ref().unwrap();
        assert_eq!(m.ports[0].rtt_ms, Some(12.0));
        assert_eq!(m.ports[1].rtt_ms, None);
        assert_eq!(m.at, Some(1_794_907_860_000.0));
        assert_eq!(desk.outbound[0].ports, vec![vec![22, 22], vec![3389, 3389]]);
        // 上次测的（moonsaged 记着）：3 分钟前
        let build = v.devices.iter().find(|d| d.name == "build-server").unwrap();
        assert_eq!(
            build.measured.as_ref().unwrap().at,
            Some(1_794_907_860_000.0 - 180_000.0)
        );
        // 没探的：有计划、没实测，结论 not_probed
        let cam = v.devices.iter().find(|d| d.name == "cam-01").unwrap();
        assert!(cam.measured.is_none() && cam.plan.as_ref().unwrap().ports == vec![554]);
        assert_eq!(cam.conclusion.code, "not_probed");
        // 置顶、正在连、VLESS 没地址
        assert!(v.devices.iter().any(|d| d.name == "office-pc" && d.pinned));
        assert!(v.devices.iter().any(|d| d.name == "test-nas"
            && d.connections
                == vec![DeviceConn {
                    port: 22,
                    inbound: false
                }]));
        assert!(v.devices.iter().any(|d| d.kind == "vless" && d.address.is_empty()));
    }

    #[test]
    fn line_down_link_down_and_limited() {
        let down = view("devices-down.json");
        assert!(down.line.down && down.stale && down.line.reason == "daemon");
        assert!(down.devices.iter().all(|d| d.state == "unseen"));
        let link = view("devices-link-down.json");
        assert!(link.line.down && link.line.reason == "link_down" && link.devices.is_empty());
        let un = view("devices-unreachable.json");
        assert_eq!(un.line.reason, "unreachable");
        let lim = view("devices-limited.json");
        assert!(lim.probe_limited && !lim.online_available);
    }

    #[test]
    fn requests_match_go() {
        // Go 的 json.Encoder 出的那一行，和 Request::line 一字不差
        assert_eq!(
            Request::devices("open", "test-desktop").line(),
            sample("request-devices-open.json")
        );
        assert_eq!(
            Request::devices("one", "win-srv").line(),
            sample("request-devices-one.json")
        );
        assert_eq!(
            Request::star("office-pc", true).line(),
            sample("request-devices-star.json")
        );
        let r: Response = serde_json::from_str(&sample("devices-star.json")).unwrap();
        assert_eq!(r.msg.as_deref(), Some("已置顶：office-pc"));
    }

    #[test]
    fn open_urls_only_take_ipv4() {
        remember(&view("devices-many.json"));
        assert_eq!(
            open_url(OpenKind::Rdp, "10.99.0.21").as_deref(),
            Some("rdp://full%20address=s:10.99.0.21:3389")
        );
        assert_eq!(
            open_url(OpenKind::Vnc, "10.99.0.25").as_deref(),
            Some("vnc://10.99.0.25")
        );
        assert_eq!(
            open_url(OpenKind::Https, "10.99.0.3").as_deref(),
            Some("https://10.99.0.3/")
        );
        assert_eq!(
            open_url(OpenKind::Http, "10.99.0.3").as_deref(),
            Some("http://10.99.0.3/")
        );
        for bad in [
            "",
            "nas.moonsage.test",
            "10.99.0.3/evil",
            "10.99.0.3:22",
            "::1",
            "10.99.0.3\" -a Terminal",
            "javascript:alert(1)",
        ] {
            assert_eq!(open_url(OpenKind::Https, bad), None, "{bad}");
        }
        // 只认最近一次回话里、本机可访问的设备：不在列表里的、只能它访问本机的（laptop2）都不开
        for other in ["10.99.0.200", "192.168.1.1", "8.8.8.8", "10.99.0.33"] {
            assert_eq!(open_url(OpenKind::Rdp, other), None, "{other}");
        }
        // 换一份回话（没有授权）以后，原来认的也不认了
        remember(&view("devices-empty.json"));
        assert_eq!(open_url(OpenKind::Vnc, "10.99.0.25"), None);
        remember(&view("devices-many.json"));
    }
}
