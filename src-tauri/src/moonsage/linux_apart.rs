// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。Linux 上和 Clash Verge 并存（92，moonsage 仓库 docs/client/linux-desktop-方案.md E6，审查二轮中 6）：
// 两个 mihomo 一起跑会撞，不能只靠用户记得关 Verge。纯函数，mac 上也测；Linux 上 guard 合配置的最后一步调 apart，
// tun_watch_linux.rs 读网卡后调 tun_peers。
//
// - 我们的 TUN 网卡叫 moontun（Verge 和上游默认是 Mihomo；也别和 AWG 的 moonsage 只差大小写），路由表 2032、规则号 9100
//   （要大于 moonsaged 的 TUN 旁路 8990，旁路才排在前面）；
// - fake-ip 段 198.19.0.1/16（Verge 和上游默认 198.18.0.1/16）：TUN 网卡的地址跟着 fake-ip 段走（段开头的 /30），一起错开；
// - DNS 覆写要是听 53：改听 127.0.0.1:1053（Verge 开着 DNS 覆写时也听 53；systemd-resolved 的桩在 127.0.0.53:53）；
// - 端口（mixed、socks、http、redir、tproxy）、外部控制口的默认值在 constants.rs 的 Linux 分支，迁移不导（migrate.rs）。
// 订阅、Merge、Script 写的这几样也照改：保底层是合配置的最后一步，盖得住。
#![cfg_attr(not(target_os = "linux"), allow(dead_code))] // 只有 Linux 调；纯函数，mac 上也测

use serde_yaml_ng::{Mapping, Value};
use std::net::Ipv4Addr;

/// 我们的 TUN 网卡名。
pub const TUN_DEVICE: &str = "moontun";
/// 我们的路由表号（mihomo 默认 2022）。
pub const TABLE_INDEX: u64 = 2032;
/// 我们的策略路由规则号（mihomo 默认 9000；要大于 8990）。
pub const RULE_INDEX: u64 = 9100;
/// 我们的 fake-ip 段。
pub const FAKE_IP_RANGE: &str = "198.19.0.1/16";
/// DNS 覆写听 53 时改听这里。
pub const DNS_LISTEN: &str = "127.0.0.1:1053";
/// 我们自己的 tun 网卡：上网内核的 moontun，moonsaged 用户态建的直连网卡 moonsage-p2p（不是 mihomo 的）。
pub const OUR_TUNS: [&str; 2] = [TUN_DEVICE, "moonsage-p2p"];

/// 照上面那几条改合好的配置（只在 Linux 上调）。
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn apart(config: &mut Mapping) {
    let tun = sub(config, "tun");
    let dev = tun.get("device").and_then(Value::as_str).unwrap_or_default();
    // mihomo、Verge 的默认名，或和我们 AWG 网卡、直连网卡同名（不分大小写）：换成 moontun；用户自己挑的别的名字照留
    if ["", "mihomo", "meta", "utun", "moonsage", "moonsage-p2p"].contains(&dev.to_ascii_lowercase().as_str()) {
        tun.insert("device".into(), TUN_DEVICE.into());
    }
    let num = |m: &Mapping, k: &str| m.get(k).and_then(Value::as_u64);
    if matches!(num(tun, "iproute2-table-index"), None | Some(2022)) {
        tun.insert("iproute2-table-index".into(), TABLE_INDEX.into());
    }
    if num(tun, "iproute2-rule-index").is_none_or(|n| n <= 8990 || n == 9000) {
        tun.insert("iproute2-rule-index".into(), RULE_INDEX.into());
    }
    let dns = sub(config, "dns");
    let in_default = dns
        .get("fake-ip-range")
        .and_then(Value::as_str)
        .is_none_or(in_mihomo_default);
    if in_default {
        dns.insert("fake-ip-range".into(), FAKE_IP_RANGE.into());
    }
    if dns
        .get("listen")
        .and_then(Value::as_str)
        .is_some_and(|l| l.rsplit_once(':').is_some_and(|(_, p)| p == "53"))
    {
        dns.insert("listen".into(), DNS_LISTEN.into());
    }
}

/// config 里键 k 的映射（不在或不是映射就换成空映射）。
fn sub<'a>(config: &'a mut Mapping, k: &str) -> &'a mut Mapping {
    if !config.get(k).is_some_and(Value::is_mapping) {
        config.insert(k.into(), Value::Mapping(Mapping::new()));
    }
    match config.get_mut(k) {
        Some(Value::Mapping(m)) => m,
        _ => unreachable!("it was just set to a mapping"),
    }
}

/// 段的开头落在 mihomo 的默认 fake-ip 段 198.18.0.0/16 里（Verge 和上游默认 198.18.0.1/16；TUN 地址取段开头的 /30）。
fn in_mihomo_default(range: &str) -> bool {
    range
        .split_once('/')
        .and_then(|(a, _)| a.parse::<Ipv4Addr>().ok())
        .is_some_and(|a| a.octets()[..2] == [198, 18])
}

/// 一张网卡（tun_watch_linux.rs 从 /sys/class/net 和 `ip -4 -o addr` 读的）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub name: String,
    /// 是 tun 设备（/sys/class/net/<名>/tun_flags 在）
    pub tun: bool,
    pub v4: Vec<Ipv4Addr>,
}

/// 这次合成配置里我们 TUN 网卡的实际名字（审查低 1：用户在虚拟网卡设置里自己挑的名字 apart 照留，盯着时要认得出是自己）。
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn our_device(config: &Mapping) -> Option<String> {
    config
        .get("tun")?
        .as_mapping()?
        .get("device")?
        .as_str()
        .filter(|d| !d.is_empty())
        .map(str::to_owned)
}

/// 别的 mihomo 的 TUN 网卡（审查二轮中 6：拒开、一直盯着的条件）：是 tun、不是我们的，并且名字是 mihomo 的默认名（Mihomo、
/// Meta、utun，不分大小写）或地址落在 mihomo、Verge 的默认段 198.18.0.0/16 里。别的 VPN 的 tun（名字、地址都对不上）不算。
/// 我们的：OUR_TUNS，加上 ours（这次合成配置里 tun.device 的实际值）。地址只认 198.18/16，不认 /15：我们自己的 fake-ip 段
/// 198.19.0.1/16（TUN 地址跟着是 198.19.0.1/30）在 /15 里，自己改了名会被认成别人（审查低 1）。
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn tun_peers(links: &[Link], ours: Option<&str>) -> Vec<String> {
    links
        .iter()
        .filter(|l| l.tun && !OUR_TUNS.contains(&l.name.as_str()) && ours != Some(l.name.as_str()))
        .filter(|l| {
            ["mihomo", "meta", "utun"].contains(&l.name.to_ascii_lowercase().as_str())
                || l.v4.iter().any(|a| a.octets()[..2] == [198, 18])
        })
        .map(|l| l.name.clone())
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn yaml(s: &str) -> Mapping {
        serde_yaml_ng::from_str(s).unwrap()
    }

    fn get<'a>(m: &'a Mapping, a: &str, b: &str) -> Option<&'a Value> {
        m.get(a)?.as_mapping()?.get(b)
    }

    // E6：Verge、上游的默认值都换成我们的
    #[test]
    fn verge_defaults_moved_apart() {
        let mut c = yaml(
            "tun: {enable: true, device: Mihomo, auto-route: true}\ndns: {enable: true, enhanced-mode: fake-ip, fake-ip-range: 198.18.0.1/16, listen: ':53'}",
        );
        apart(&mut c);
        assert_eq!(get(&c, "tun", "device"), Some(&Value::from(TUN_DEVICE)));
        assert_eq!(get(&c, "tun", "iproute2-table-index"), Some(&Value::from(TABLE_INDEX)));
        assert_eq!(get(&c, "tun", "iproute2-rule-index"), Some(&Value::from(RULE_INDEX)));
        assert_eq!(get(&c, "tun", "auto-route"), Some(&Value::from(true)), "别的键不动");
        assert_eq!(get(&c, "dns", "fake-ip-range"), Some(&Value::from(FAKE_IP_RANGE)));
        assert_eq!(get(&c, "dns", "listen"), Some(&Value::from(DNS_LISTEN)));
    }

    // 没写的也补上（mihomo 不写就用默认值，正好和 Verge 撞）
    #[test]
    fn missing_filled() {
        let mut c = yaml("mode: rule");
        apart(&mut c);
        assert_eq!(get(&c, "tun", "device"), Some(&Value::from(TUN_DEVICE)));
        assert_eq!(get(&c, "tun", "iproute2-rule-index"), Some(&Value::from(RULE_INDEX)));
        assert_eq!(get(&c, "dns", "fake-ip-range"), Some(&Value::from(FAKE_IP_RANGE)));
        assert!(get(&c, "tun", "enable").is_none(), "不替用户开虚拟网卡");
        assert!(get(&c, "dns", "listen").is_none(), "没听的不加");
    }

    // 撞的几种写法都改；用户自己挑的、不撞的照留
    #[test]
    fn variants() {
        for dev in ["mihomo", "Meta", "utun", "moonsage", "MoonSage", "moonsage-p2p", ""] {
            let mut c = yaml(&format!("tun: {{device: '{dev}'}}"));
            apart(&mut c);
            assert_eq!(get(&c, "tun", "device"), Some(&Value::from(TUN_DEVICE)), "{dev:?}");
        }
        let mut c = yaml(
            "tun: {device: mytun0, iproute2-table-index: 3000, iproute2-rule-index: 9500}\ndns: {fake-ip-range: 28.0.0.1/8, listen: '127.0.0.1:5353'}",
        );
        apart(&mut c);
        assert_eq!(get(&c, "tun", "device"), Some(&Value::from("mytun0")));
        assert_eq!(get(&c, "tun", "iproute2-table-index"), Some(&Value::from(3000)));
        assert_eq!(get(&c, "tun", "iproute2-rule-index"), Some(&Value::from(9500)));
        assert_eq!(get(&c, "dns", "fake-ip-range"), Some(&Value::from("28.0.0.1/8")));
        assert_eq!(get(&c, "dns", "listen"), Some(&Value::from("127.0.0.1:5353")));
        // 规则号不大于 8990 时排到 TUN 旁路前面去了：改
        let mut c = yaml("tun: {iproute2-rule-index: 8000}");
        apart(&mut c);
        assert_eq!(get(&c, "tun", "iproute2-rule-index"), Some(&Value::from(RULE_INDEX)));
        // fake-ip 段落在 198.18.0.0/16 里的（同段别的写法）都改
        for r in ["198.18.0.0/16", "198.18.0.1/15", "198.18.10.1/24"] {
            let mut c = yaml(&format!("dns: {{fake-ip-range: '{r}'}}"));
            apart(&mut c);
            assert_eq!(
                get(&c, "dns", "fake-ip-range"),
                Some(&Value::from(FAKE_IP_RANGE)),
                "{r}"
            );
        }
        for l in ["0.0.0.0:53", "[::]:53", "127.0.0.1:53"] {
            let mut c = yaml(&format!("dns: {{listen: '{l}'}}"));
            apart(&mut c);
            assert_eq!(get(&c, "dns", "listen"), Some(&Value::from(DNS_LISTEN)), "{l}");
        }
    }

    fn link(name: &str, tun: bool, v4: &[&str]) -> Link {
        Link {
            name: name.into(),
            tun,
            v4: v4.iter().map(|a| a.parse().unwrap()).collect(),
        }
    }

    // 审查二轮中 6：拒开的条件是有别的 mihomo 的 TUN 网卡
    #[test]
    fn peers() {
        let links = [
            link("lo", false, &["127.0.0.1"]),
            link("enp0s31f6", false, &["192.168.0.111"]),
            link("moonsage", false, &["10.20.0.104"]),
            link("moontun", true, &["198.19.0.1"]),
            link("moonsage-p2p", true, &["10.21.0.2"]),
        ];
        assert!(tun_peers(&links, Some("moontun")).is_empty(), "我们自己的都不算");
        let mut with_verge = links.to_vec();
        with_verge.push(link("Mihomo", true, &["198.18.0.1"]));
        assert_eq!(tun_peers(&with_verge, Some("moontun")), ["Mihomo"]);
        // 改过名的：看地址
        assert_eq!(tun_peers(&[link("cvtun", true, &["198.18.0.1"])], None), ["cvtun"]);
        // 名字对、还没配地址的也算
        assert_eq!(tun_peers(&[link("Meta", true, &[])], None), ["Meta"]);
        // 别的 VPN 的 tun：不算
        assert!(
            tun_peers(
                &[
                    link("tun0", true, &["10.8.0.2"]),
                    link("tailscale0", true, &["100.64.0.1"])
                ],
                None
            )
            .is_empty()
        );
        // 不是 tun 的同名网卡：不算
        assert!(tun_peers(&[link("Mihomo", false, &["198.18.0.1"])], None).is_empty());
    }

    // 审查低 1：用户把我们的网卡改名成 mytun0（apart 照留），地址是我们的 198.19.0.1：是自己，不算；地址只认 198.18/16
    #[test]
    fn renamed_own_tun() {
        let mut c = yaml("tun: {enable: true, device: mytun0}\ndns: {enable: true, enhanced-mode: fake-ip}");
        apart(&mut c);
        let ours = our_device(&c);
        assert_eq!(ours.as_deref(), Some("mytun0"));
        let mine = [link("mytun0", true, &["198.19.0.1"])];
        assert!(tun_peers(&mine, ours.as_deref()).is_empty());
        // 不知道这次的名字时也不算：198.19 不在 mihomo、Verge 的默认段里
        assert!(tun_peers(&mine, None).is_empty());
        // 别人的照报：Verge 默认名，或 198.18 的地址
        let both = [
            link("mytun0", true, &["198.19.0.1"]),
            link("cvtun", true, &["198.18.0.1"]),
        ];
        assert_eq!(tun_peers(&both, ours.as_deref()), ["cvtun"]);
        // 配置里没写名字、写了空串：只按 OUR_TUNS 排
        assert_eq!(our_device(&yaml("tun: {enable: true}")), None);
        assert_eq!(our_device(&yaml("tun: {device: ''}")), None);
        assert_eq!(our_device(&yaml("dns: {}")), None);
    }
}
