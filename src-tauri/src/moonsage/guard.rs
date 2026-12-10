// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。内网保底层（设计 6.5「两种模式都保底」，Z8d 方案第一节 4、5、6）：
// 合成配置的最后一步，订阅、Merge、Script 都改不掉。纯函数：（合成好的配置，事实）→ 配置。
// 只在 enhance 里调一次（enhance/mod.rs，authoritative.enforce 之后）；出站名、规则的写法只在这个文件里。

use super::tray_text::Text;
use serde::{Deserialize, Serialize};
use serde_yaml_ng::{Mapping, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::net::Ipv4Addr;

/// 绑在 AWG 网卡上的直连出站（Z8 实测 KB、EB：内网的去向不写 DIRECT，写它）。
pub const OUTBOUND: &str = "MoonSage Intranet";
/// Linux：内核 AWG 的网卡（92 E1，安装脚本建的就叫 moonsage）。
#[cfg(target_os = "linux")]
pub const DEFAULT_IFACE: &str = "moonsage";
#[cfg(windows)]
pub const DEFAULT_IFACE: &str = "MoonSage";

/// 同订阅 lib/clash_bundle.py 那条：moonsaged、wstunnel 自己的包直连。
pub const PROCESS_RULE: &str = r"PROCESS-NAME-REGEX,(?i)^(moonsaged|wstunnel)(\.exe)?$,DIRECT";
/// mihomo 的 fake-ip 默认段（上游 enhance/tun.rs 补的也是它）。
const DEFAULT_FAKE_IP_RANGE: &str = "198.18.0.1/16";

/// 保底层要的事实，来自 moonsaged 的 app 命令（去掉订阅地址），存在 App 自己的设置文件里。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Facts {
    pub has_subscription: bool,
    /// AWG 网段（档案 awg.allowed_ips）
    pub awg_cidrs: Vec<String>,
    /// AWG 网卡名
    pub iface: String,
    /// VPS 公网地址，不带掩码
    pub vps: Vec<String>,
    /// 前门的名字
    pub front_domains: Vec<String>,
    /// 档案 hosts：内网名字 → 地址
    pub hosts: BTreeMap<String, String>,
    /// 在家时的名字 → 家里地址；不在家是空的
    pub home_names: BTreeMap<String, String>,
}

/// IPv4 网段，主机位清零。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Net {
    addr: u32,
    bits: u8,
}

impl Net {
    fn parse(s: &str) -> Option<Self> {
        let (a, b) = s.trim().split_once('/')?;
        let ip: Ipv4Addr = a.parse().ok()?;
        let bits: u8 = b.parse().ok()?;
        if bits > 32 {
            return None;
        }
        let addr = u32::from(ip) & Self::mask(bits);
        Some(Self { addr, bits })
    }

    const fn mask(bits: u8) -> u32 {
        if bits == 0 { 0 } else { u32::MAX << (32 - bits) }
    }

    const fn contains(&self, ip: Ipv4Addr) -> bool {
        (ip.to_bits() & Self::mask(self.bits)) == self.addr
    }

    fn text(&self) -> String {
        format!("{}/{}", Ipv4Addr::from(self.addr), self.bits)
    }
}

/// 名字只认域名的字符，带逗号、换行这类的不写进规则（规则是逗号分隔的一行）。
fn safe_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 253
        && !s.starts_with('.')
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-' || b == b'_')
}

fn safe_iface(s: &str) -> bool {
    !s.is_empty() && s.len() <= 15 && s.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn iface(f: &Facts) -> &str {
    #[cfg(target_os = "macos")]
    return f
        .iface
        .strip_prefix("utun")
        .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        .filter(|_| safe_iface(&f.iface))
        .map_or("", |_| f.iface.as_str());
    #[cfg(not(target_os = "macos"))]
    if safe_iface(&f.iface) { &f.iface } else { DEFAULT_IFACE }
}

fn awg_nets(f: &Facts) -> Vec<Net> {
    f.awg_cidrs.iter().filter_map(|c| Net::parse(c)).collect()
}

/// 写得进排除的 VPS 地址：落在 fake-ip 段、回环、全零、组播、广播的不写（moonsaged 在虚拟网卡下解析前门，
/// 前门要是没进 fake-ip-filter 会拿到 198.18 的地址；排除它，fake-ip 的连接就不进虚拟网卡了）。
/// fake-ip 段：配置里写的那段，加上 198.18.0.0/15 一律算（92 审查低 2，同 moonsaged 的 bypass.FakeIP）：Linux 上 apart 在这之后
/// 才把段换成 198.19.0.1/16，这里读到的还是换之前的；198.18.0.0/15 是测试用的保留段（RFC 2544），不会是真 VPS 的地址。
fn vps_addrs(f: &Facts, config: &Mapping) -> Vec<Ipv4Addr> {
    let fake = config
        .get("dns")
        .and_then(Value::as_mapping)
        .and_then(|d| d.get("fake-ip-range"))
        .and_then(Value::as_str)
        .and_then(Net::parse)
        .or_else(|| Net::parse(DEFAULT_FAKE_IP_RANGE));
    let mut out = Vec::new();
    for v in &f.vps {
        let Ok(ip) = v.trim().parse::<Ipv4Addr>() else {
            continue;
        };
        if ip.is_loopback() || ip.is_unspecified() || ip.is_multicast() || ip.is_broadcast() {
            continue;
        }
        let benchmark = ip.octets()[0] == 198 && (ip.octets()[1] & 0xfe) == 18;
        if fake.is_some_and(|n| n.contains(ip)) || benchmark || out.contains(&ip) {
            continue;
        }
        out.push(ip);
    }
    out
}

/// 内网名字：hosts 里地址落在 AWG 网段的（自定义目标指向别处的不算）。
fn intranet_names(f: &Facts) -> Vec<(&str, &str)> {
    let nets = awg_nets(f);
    f.hosts
        .iter()
        .filter(|(n, a)| {
            safe_name(n)
                && a.parse::<Ipv4Addr>()
                    .is_ok_and(|ip| nets.iter().any(|net| net.contains(ip)))
        })
        .map(|(n, a)| (n.as_str(), a.as_str()))
        .collect()
}

fn home_names(f: &Facts) -> Vec<(&str, &str)> {
    f.home_names
        .iter()
        .filter(|(n, a)| safe_name(n) && a.parse::<Ipv4Addr>().is_ok())
        .map(|(n, a)| (n.as_str(), a.as_str()))
        .collect()
}

/// 保底的规则，按顺序（第一节 5：在家名字排在内网名字前面，同一个名字先命中它）。进程那条总在最后
/// （strip 靠它认保底层的尾巴）。
fn rules(f: &Facts, vps: &[Ipv4Addr]) -> Vec<String> {
    let mut out = Vec::new();
    for (n, _) in home_names(f) {
        out.push(format!("DOMAIN,{n},DIRECT"));
    }
    for (n, _) in intranet_names(f) {
        out.push(format!("DOMAIN,{n},{OUTBOUND}"));
    }
    for net in awg_nets(f) {
        out.push(format!("IP-CIDR,{},{OUTBOUND},no-resolve", net.text()));
    }
    for ip in vps {
        out.push(format!("IP-CIDR,{ip}/32,DIRECT,no-resolve"));
    }
    out.push(PROCESS_RULE.into());
    out
}

fn mapping_mut<'a>(config: &'a mut Mapping, key: &str) -> &'a mut Mapping {
    if !config.get(key).is_some_and(Value::is_mapping) {
        config.insert(key.into(), Value::Mapping(Mapping::new()));
    }
    // 上一行保证了是 Mapping
    match config.get_mut(key) {
        Some(Value::Mapping(m)) => m,
        _ => unreachable!("{key} was just set to a Mapping"),
    }
}

fn seq_mut<'a>(m: &'a mut Mapping, key: &str) -> &'a mut Vec<Value> {
    if !m.get(key).is_some_and(Value::is_sequence) {
        m.insert(key.into(), Value::Sequence(Vec::new()));
    }
    match m.get_mut(key) {
        Some(Value::Sequence(s)) => s,
        _ => unreachable!("{key} was just set to a Sequence"),
    }
}

fn add_missing(seq: &mut Vec<Value>, items: &[String]) {
    for i in items {
        if !seq.iter().any(|v| v.as_str() == Some(i)) {
            seq.push(Value::String(i.clone()));
        }
    }
}

/// 加保底层。facts 是 None（从没连上过 moonsaged）时原样返回：合出来就是上游原样，内核照收。
pub fn apply(mut config: Mapping, facts: Option<&Facts>) -> Mapping {
    let Some(f) = facts else {
        return config;
    };
    let vps = vps_addrs(f, &config);

    // 1. 出站：同名的先删（订阅里有同名的，日志由调用方记），再加绑 AWG 网卡的直连。
    //    同名的代理组、提供者也删：和出站撞名内核整份不收，启动时就退到上游的默认最小配置，保底层整个没了（审查中 2）
    if let Some(Value::Sequence(groups)) = config.get_mut("proxy-groups") {
        groups.retain(|g| g.get("name").and_then(Value::as_str) != Some(OUTBOUND));
    }
    for key in ["proxy-providers", "rule-providers"] {
        if let Some(Value::Mapping(m)) = config.get_mut(key) {
            m.remove(OUTBOUND);
        }
    }
    let proxies = seq_mut(&mut config, "proxies");
    proxies.retain(|p| p.get("name").and_then(Value::as_str) != Some(OUTBOUND));
    let mut out = Mapping::new();
    out.insert("name".into(), OUTBOUND.into());
    let tunnel = iface(f);
    if !tunnel.is_empty() {
        out.insert("type".into(), "direct".into());
        out.insert("interface-name".into(), tunnel.into());
        out.insert("udp".into(), true.into());
        proxies.push(Value::Mapping(out));
    } else {
        // Keep existing rules valid while refusing traffic until the tunnel has a name.
        out.insert("type".into(), "select".into());
        out.insert("proxies".into(), Value::Sequence(vec!["REJECT".into()]));
        seq_mut(&mut config, "proxy-groups").push(Value::Mapping(out));
    }

    // 2. 规则：插在最前面，已有一模一样的先去掉（跑两遍一样）
    let ours = rules(f, &vps);
    let rules = seq_mut(&mut config, "rules");
    rules.retain(|r| !r.as_str().is_some_and(|s| ours.iter().any(|o| o == s)));
    let rest = std::mem::take(rules);
    rules.extend(ours.into_iter().map(Value::String));
    rules.extend(rest);

    // 3. hosts：内网名字 → 内网地址，在家名字盖过去；别的键不动
    let mut names: Vec<String> = Vec::new();
    let hosts = mapping_mut(&mut config, "hosts");
    for (n, a) in intranet_names(f).into_iter().chain(home_names(f)) {
        hosts.insert(n.into(), a.into());
        names.push(n.into());
    }

    // 4. DNS：用 hosts；前门、内网名字不走 fake-ip。没有 dns 段的不加（那时内核的 DNS 没开）
    if let Some(Value::Mapping(dns)) = config.get_mut("dns") {
        dns.insert("use-hosts".into(), true.into());
        let mut skip: Vec<String> = f.front_domains.iter().filter(|n| safe_name(n)).cloned().collect();
        skip.extend(names);
        match dns.get("fake-ip-filter-mode").and_then(Value::as_str) {
            None | Some("blacklist") => add_missing(seq_mut(dns, "fake-ip-filter"), &skip),
            Some("whitelist") => {
                if let Some(Value::Sequence(list)) = dns.get_mut("fake-ip-filter") {
                    list.retain(|v| !v.as_str().is_some_and(|s| skip.iter().any(|k| k == s)));
                }
            }
            // 别的写法（例如按规则）不认识，不动它：名字有 hosts 兜着，hosts 比 fake-ip 先查
            Some(_) => {}
        }
    }

    // 5、6. 虚拟网卡：并进 AWG 网段、VPS 地址的排除；网卡名撞了 AWG 网卡就去掉，让内核挑号
    if let Some(Value::Mapping(tun)) = config.get_mut("tun") {
        let mut ex: Vec<String> = awg_nets(f).iter().map(Net::text).collect();
        ex.extend(vps.iter().map(|ip| format!("{ip}/32")));
        add_missing(seq_mut(tun, "route-exclude-address"), &ex);
        if !tunnel.is_empty() && tun.get("device").and_then(Value::as_str) == Some(tunnel) {
            tun.remove("device");
        }
    }
    config
}

/// 内核正在用的那份（合成时加过保底层）去掉旧保底层：规则从头去到进程那一条为止（保底层插在最前面、
/// 最后一条总是它，后面合成的步骤不动规则的顺序），hosts 去掉见过的在家名字（内网名字下一步 apply 照样写回）。
/// 出站、排除、fake-ip-filter 留着：apply 会换掉出站，多出来的排除和过滤项不把流量引到别处。
/// 没有保底层的（找不到进程那一条）规则原样。
pub fn strip(mut config: Mapping, home_seen: &BTreeSet<String>) -> Mapping {
    if let Some(Value::Sequence(rules)) = config.get_mut("rules")
        && let Some(end) = rules.iter().position(|r| r.as_str() == Some(PROCESS_RULE))
    {
        rules.drain(..=end);
    }
    if let Some(Value::Mapping(hosts)) = config.get_mut("hosts") {
        for n in home_seen {
            hosts.remove(n.as_str());
        }
    }
    config
}

/// 在内核正在用的那份上换成现在的保底层（审查中 1）：整份重合出来内核不收（多半是订阅本身坏了）时用，
/// 订阅的代理、规则照旧，在家的规则不留着。
pub fn refloor(config: Mapping, facts: &Facts, home_seen: &BTreeSet<String>) -> Mapping {
    apply(strip(config, home_seen), Some(facts))
}

/// 订阅里原来有没有和出站同名的代理、代理组、提供者（调用方记一行日志用）。
pub fn has_outbound(config: &Mapping) -> bool {
    let named = |key: &str| {
        config.get(key).and_then(Value::as_sequence).is_some_and(|s| {
            s.iter()
                .any(|p| p.get("name").and_then(Value::as_str) == Some(OUTBOUND))
        })
    };
    let keyed = |key: &str| {
        config
            .get(key)
            .and_then(Value::as_mapping)
            .is_some_and(|m| m.contains_key(OUTBOUND))
    };
    named("proxies") || named("proxy-groups") || keyed("proxy-providers") || keyed("rule-providers")
}

/// 系统代理的绕过列表要并进的（决定 3）：内网名字、在家名字、AWG 网段。认系统代理的程序就不把它们交给 mihomo，
/// 代理模式切到全局、直连也照通。
pub fn bypass_extra(f: &Facts) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (n, _) in intranet_names(f).into_iter().chain(home_names(f)) {
        if !out.iter().any(|o| o == n) {
            out.push(n.into());
        }
    }
    out.extend(awg_nets(f).iter().map(Net::text));
    out
}

/// 手动配置下改成「内网要用的被拿掉」时的提醒（第一节 6「补回的」）：都由保底层照样加上，只提醒、不拦。
/// tun 是虚拟网卡对话框要存的那份，dns 是 DNS 覆写要存的那份；没改的传 None。
pub fn reminders(tun: Option<&Mapping>, dns: Option<&Mapping>, f: &Facts) -> Vec<Text> {
    let mut out = Vec::new();
    if let Some(tun) = tun {
        let ex: Vec<&str> = tun
            .get("route-exclude-address")
            .and_then(Value::as_sequence)
            .map(|s| s.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let has = |want: &str| {
            ex.iter()
                .any(|e| Net::parse(e).map(|n| n.text()).as_deref() == Some(want))
        };
        for net in awg_nets(f) {
            if !has(&net.text()) {
                out.push(Text::with("moonsage.guard.missingNet", "net", net.text()));
            }
        }
        for ip in vps_addrs(f, &Mapping::new()) {
            if !has(&format!("{ip}/32")) {
                out.push(Text::with("moonsage.guard.missingVps", "address", format!("{ip}/32")));
            }
        }
        let name = iface(f);
        if !name.is_empty() && tun.get("device").and_then(Value::as_str) == Some(name) {
            out.push(Text::with("moonsage.guard.device", "name", name));
        }
    }
    if let Some(dns) = dns {
        if dns.get("use-hosts").and_then(Value::as_bool) == Some(false) {
            out.push(Text::plain("moonsage.guard.useHosts"));
        }
        let blacklist = matches!(
            dns.get("fake-ip-filter-mode").and_then(Value::as_str),
            None | Some("blacklist")
        );
        if blacklist && let Some(list) = dns.get("fake-ip-filter").and_then(Value::as_sequence) {
            let list: Vec<&str> = list.iter().filter_map(Value::as_str).collect();
            let want = f
                .front_domains
                .iter()
                .map(String::as_str)
                .chain(intranet_names(f).into_iter().map(|(n, _)| n));
            let missing: Vec<&str> = want.filter(|w| !list.contains(w)).collect();
            if !missing.is_empty() {
                out.push(Text::with(
                    "moonsage.guard.fakeIpFilter",
                    "names",
                    missing.join(&Text::plain("moonsage.listSep").render()),
                ));
            }
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::moonsage::tray_text::tests::render_in;

    fn yaml(s: &str) -> Mapping {
        serde_yaml_ng::from_str(s).unwrap()
    }

    fn facts() -> Facts {
        Facts {
            has_subscription: false,
            awg_cidrs: vec!["10.99.0.0/24".into()],
            iface: "utun4".into(),
            vps: vec!["203.0.113.10".into()],
            front_domains: vec!["www.moonsage.test".into()],
            hosts: BTreeMap::from([
                ("git.moonsage.test".into(), "10.99.0.3".into()),
                ("vps.moonsage.test".into(), "10.99.0.1".into()),
                ("printer.moonsage.test".into(), "192.168.50.9".into()), // 自定义目标，不在 AWG 网段
            ]),
            home_names: BTreeMap::new(),
        }
    }

    fn at_home() -> Facts {
        let mut f = facts();
        f.home_names = BTreeMap::from([("git.moonsage.test".into(), "192.168.104.1".into())]);
        f
    }

    fn rules_of(c: &Mapping) -> Vec<String> {
        c.get("rules")
            .and_then(Value::as_sequence)
            .map(|s| s.iter().filter_map(Value::as_str).map(String::from).collect())
            .unwrap_or_default()
    }

    fn strs(c: &Mapping, path: &[&str]) -> Vec<String> {
        let mut v = Value::Mapping(c.clone());
        for p in path {
            v = v.get(*p).cloned().unwrap_or(Value::Null);
        }
        v.as_sequence()
            .map(|s| s.iter().filter_map(Value::as_str).map(String::from).collect())
            .unwrap_or_default()
    }

    fn host(c: &Mapping, n: &str) -> Option<String> {
        c.get("hosts")?.get(n)?.as_str().map(String::from)
    }

    const AWAY_RULES: [&str; 5] = [
        "DOMAIN,git.moonsage.test,MoonSage Intranet",
        "DOMAIN,vps.moonsage.test,MoonSage Intranet",
        "IP-CIDR,10.99.0.0/24,MoonSage Intranet,no-resolve",
        "IP-CIDR,203.0.113.10/32,DIRECT,no-resolve",
        PROCESS_RULE,
    ];

    /// 自家订阅（测试值，形状照 lib/clash_bundle.py 出的）：保底那几条在最前面，原有的规则都还在。
    const SELF_SUB: &str = include_str!("testdata/sub-self.yaml");
    /// 第三方订阅：没有内网规则、兜底送进连不上的代理，没有 hosts，tun 什么都不排除。
    const THIRD: &str = "
proxies: [{name: dead, type: socks5, server: 192.0.2.1, port: 1080, udp: true}]
rules: ['MATCH,dead']
dns: {enable: true, enhanced-mode: fake-ip, fake-ip-range: 198.18.0.1/16}
tun: {enable: true, stack: mixed, auto-route: true}
";

    #[test]
    fn self_subscription_keeps_its_rules_after_ours() {
        let before = yaml(SELF_SUB);
        let old = rules_of(&before);
        let got = rules_of(&apply(before, Some(&facts())));
        assert_eq!(&got[..AWAY_RULES.len()], AWAY_RULES);
        for r in old {
            assert!(got.contains(&r), "原有规则没了：{r}");
        }
    }

    #[test]
    fn third_party_subscription_gets_the_whole_floor() {
        let c = apply(yaml(THIRD), Some(&facts()));
        assert_eq!(rules_of(&c)[..AWAY_RULES.len()], AWAY_RULES);
        assert_eq!(rules_of(&c).last().map(String::as_str), Some("MATCH,dead"));
        assert_eq!(host(&c, "git.moonsage.test").as_deref(), Some("10.99.0.3"));
        assert_eq!(host(&c, "printer.moonsage.test"), None, "不在 AWG 网段的名字不归保底层");
        let ex = strs(&c, &["tun", "route-exclude-address"]);
        assert_eq!(ex, ["10.99.0.0/24", "203.0.113.10/32"]);
        let filter = strs(&c, &["dns", "fake-ip-filter"]);
        assert_eq!(filter, ["www.moonsage.test", "git.moonsage.test", "vps.moonsage.test"]);
        assert_eq!(c["dns"]["use-hosts"], Value::Bool(true));
        let out = c["proxies"].as_sequence().unwrap().last().unwrap();
        assert_eq!(out["name"], Value::from(OUTBOUND));
        assert_eq!(out["type"], Value::from("direct"));
        assert_eq!(out["interface-name"], Value::from("utun4"));
        assert_eq!(out["udp"], Value::Bool(true));
    }

    #[test]
    fn same_named_outbound_in_subscription_is_replaced() {
        let sub = format!("{THIRD}\n");
        let mut c = yaml(&sub);
        let fake: Mapping = yaml("{name: MoonSage Intranet, type: socks5, server: 192.0.2.9, port: 1}");
        c["proxies"].as_sequence_mut().unwrap().push(Value::Mapping(fake));
        assert!(has_outbound(&c));
        let c = apply(c, Some(&facts()));
        let named: Vec<&Value> = c["proxies"]
            .as_sequence()
            .unwrap()
            .iter()
            .filter(|p| p["name"].as_str() == Some(OUTBOUND))
            .collect();
        assert_eq!(named.len(), 1);
        assert_eq!(named[0]["type"], Value::from("direct"));
    }

    // 审查中 2：订阅里有同名的代理组、提供者（撞名内核整份不收，启动时退到默认最小配置）
    #[test]
    fn same_named_group_and_providers_are_removed() {
        let c = yaml(
            "proxies: [{name: dead, type: socks5, server: 192.0.2.1, port: 1080}]
proxy-groups: [{name: MoonSage Intranet, type: select, proxies: [dead]}, {name: G, type: select, proxies: [MoonSage Intranet, dead]}]
proxy-providers: {MoonSage Intranet: {type: http, url: 'http://192.0.2.1/p.yaml', path: ./p.yaml}}
rule-providers: {MoonSage Intranet: {type: http, behavior: domain, url: 'http://192.0.2.1/r.yaml', path: ./r.yaml}}
rules: ['MATCH,dead']",
        );
        assert!(has_outbound(&c));
        let c = apply(c, Some(&facts()));
        let groups: Vec<&str> = c["proxy-groups"]
            .as_sequence()
            .unwrap()
            .iter()
            .filter_map(|g| g["name"].as_str())
            .collect();
        assert_eq!(groups, ["G"], "同名的组去掉，别的组照留（它指过来的就是保底出站）");
        assert!(c["proxy-providers"].get(OUTBOUND).is_none());
        assert!(c["rule-providers"].get(OUTBOUND).is_none());
        assert!(has_outbound(&yaml("rule-providers: {MoonSage Intranet: {}}")));
        assert!(!has_outbound(&yaml("proxies: [{name: x}]")));
    }

    #[test]
    fn subscription_hosts_pointing_elsewhere_are_overridden() {
        let c = yaml("hosts: {git.moonsage.test: 198.51.100.7, other.test: 198.51.100.8}");
        let c = apply(c, Some(&facts()));
        assert_eq!(host(&c, "git.moonsage.test").as_deref(), Some("10.99.0.3"));
        assert_eq!(host(&c, "other.test").as_deref(), Some("198.51.100.8"));
    }

    #[test]
    fn whitelist_mode_removes_our_names_instead() {
        let c = yaml(
            "dns: {fake-ip-filter-mode: whitelist, fake-ip-filter: [www.moonsage.test, a.test, git.moonsage.test]}",
        );
        let c = apply(c, Some(&facts()));
        assert_eq!(strs(&c, &["dns", "fake-ip-filter"]), ["a.test"]);
    }

    #[test]
    fn unknown_filter_mode_is_left_alone() {
        let c = yaml("dns: {fake-ip-filter-mode: rule, fake-ip-filter: ['MATCH,fake-ip']}");
        let c = apply(c, Some(&facts()));
        assert_eq!(strs(&c, &["dns", "fake-ip-filter"]), ["MATCH,fake-ip"]);
    }

    #[test]
    fn use_hosts_is_turned_back_on() {
        let c = apply(yaml("dns: {enable: true, use-hosts: false}"), Some(&facts()));
        assert_eq!(c["dns"]["use-hosts"], Value::Bool(true));
    }

    #[test]
    fn no_dns_or_tun_section_is_not_invented() {
        let c = apply(yaml("rules: ['MATCH,DIRECT']"), Some(&facts()));
        assert!(c.get("dns").is_none());
        assert!(c.get("tun").is_none());
    }

    #[test]
    fn tun_without_excludes_gets_them_and_device_clash_is_dropped() {
        let c = apply(yaml("tun: {enable: true, device: utun4}"), Some(&facts()));
        assert_eq!(
            strs(&c, &["tun", "route-exclude-address"]),
            ["10.99.0.0/24", "203.0.113.10/32"]
        );
        assert!(c["tun"].get("device").is_none());
        let c = apply(yaml("tun: {enable: true, device: utun1024}"), Some(&facts()));
        assert_eq!(c["tun"]["device"], Value::from("utun1024"));
    }

    #[test]
    fn at_home_home_names_win_and_come_first() {
        let c = apply(yaml(THIRD), Some(&at_home()));
        let r = rules_of(&c);
        assert_eq!(r[0], "DOMAIN,git.moonsage.test,DIRECT");
        let direct = r.iter().position(|x| x == "DOMAIN,git.moonsage.test,DIRECT").unwrap();
        let awg = r
            .iter()
            .position(|x| x == "DOMAIN,git.moonsage.test,MoonSage Intranet")
            .unwrap();
        assert!(direct < awg, "在家那条要先命中");
        assert_eq!(host(&c, "git.moonsage.test").as_deref(), Some("192.168.104.1"));
        assert_eq!(host(&c, "vps.moonsage.test").as_deref(), Some("10.99.0.1"));
    }

    #[test]
    fn empty_or_bad_iface_never_creates_unbound_direct() {
        for bad in ["", "utun,DIRECT", "a-very-long-interface-name"] {
            let mut f = facts();
            f.iface = bad.into();
            let c = apply(yaml(THIRD), Some(&f));
            #[cfg(not(target_os = "macos"))]
            assert_eq!(
                c["proxies"].as_sequence().unwrap().last().unwrap()["interface-name"],
                Value::from(DEFAULT_IFACE)
            );
            #[cfg(target_os = "macos")]
            {
                let group = c["proxy-groups"].as_sequence().unwrap().last().unwrap();
                assert_eq!(group["name"], Value::from(OUTBOUND));
                assert_eq!(group["proxies"], Value::Sequence(vec!["REJECT".into()]));
            }
        }
    }

    #[test]
    fn no_facts_returns_config_unchanged() {
        let c = yaml(THIRD);
        assert_eq!(apply(c.clone(), None), c);
    }

    #[test]
    fn vps_in_fake_ip_range_or_loopback_is_not_written() {
        let mut f = facts();
        f.vps = vec![
            "198.18.0.7".into(),
            "127.0.0.1".into(),
            "0.0.0.0".into(),
            "2001:db8::1".into(),
            "203.0.113.10".into(),
        ];
        let c = apply(yaml(THIRD), Some(&f));
        assert_eq!(
            strs(&c, &["tun", "route-exclude-address"]),
            ["10.99.0.0/24", "203.0.113.10/32"]
        );
        // 订阅自己改了 fake-ip 段：照它的段判，198.18.0.0/15 照样不写（92 审查低 2）
        f.vps = vec!["198.18.0.7".into(), "28.0.0.9".into(), "203.0.113.10".into()];
        let c = apply(yaml("dns: {fake-ip-range: 28.0.0.1/8}\ntun: {enable: true}"), Some(&f));
        assert_eq!(
            strs(&c, &["tun", "route-exclude-address"]),
            ["10.99.0.0/24", "203.0.113.10/32"]
        );
    }

    // 92 审查低 2：Linux 上 apart 在 guard 之后才把 fake-ip 段换成 198.19.0.1/16；事实里混进 198.19 的假地址也不写进排除
    #[test]
    fn vps_in_moved_fake_ip_range_is_not_written() {
        let mut f = facts();
        f.vps = vec!["198.19.0.7".into(), "198.20.0.1".into()];
        let c = apply(yaml(THIRD), Some(&f));
        let ex = strs(&c, &["tun", "route-exclude-address"]);
        assert!(!ex.iter().any(|e| e.starts_with("198.19.")), "{ex:?}");
        // 198.18.0.0/15 以外的照写
        assert!(ex.iter().any(|e| e == "198.20.0.1/32"), "{ex:?}");
        #[cfg(target_os = "linux")]
        {
            // Linux 合完（guard 再 apart）：段换成我们的 198.19.0.1/16，198.19.0.7 照样不在排除里
            let mut c = apply(yaml(THIRD), Some(&f));
            super::super::linux_apart::apart(&mut c);
            let ex = strs(&c, &["tun", "route-exclude-address"]);
            assert!(!ex.iter().any(|e| e.starts_with("198.19.")), "{ex:?}");
        }
    }

    #[test]
    fn names_that_could_break_a_rule_line_are_skipped() {
        let mut f = facts();
        f.hosts.insert("evil.test,DIRECT\nMATCH".into(), "10.99.0.9".into());
        f.home_names.insert("x,y".into(), "192.168.104.9".into());
        let c = apply(yaml(THIRD), Some(&f));
        assert!(rules_of(&c).iter().all(|r| !r.contains("evil") && !r.contains("x,y")));
    }

    #[test]
    fn applying_twice_is_the_same() {
        for f in [facts(), at_home()] {
            let once = apply(yaml(THIRD), Some(&f));
            assert_eq!(apply(once.clone(), Some(&f)), once);
        }
    }

    // 审查中 1：在家时收下的那份（多一个只在家里有的名字），出门以后整份合出来内核不收（订阅坏了），
    // 在内核正在用的那份上换保底层：在家的规则、hosts 不留，订阅自己的照旧
    fn home_with_extra() -> Facts {
        let mut f = at_home();
        f.home_names.insert("nas.home.test".into(), "192.168.104.7".into());
        f
    }

    fn seen() -> BTreeSet<String> {
        BTreeSet::from(["git.moonsage.test".to_string(), "nas.home.test".to_string()])
    }

    fn named(c: &Mapping, name: &str) -> usize {
        c["proxies"]
            .as_sequence()
            .map(|s| {
                s.iter()
                    .filter(|p| p.get("name").and_then(Value::as_str) == Some(name))
                    .count()
            })
            .unwrap_or_default()
    }

    #[test]
    fn refloor_drops_old_home_names_and_keeps_the_subscription() {
        let running = apply(yaml(THIRD), Some(&home_with_extra()));
        let c = refloor(running, &facts(), &seen());
        let r = rules_of(&c);
        assert_eq!(r[..AWAY_RULES.len()], AWAY_RULES);
        assert!(
            !r.iter().any(|x| x.starts_with("DOMAIN,") && x.ends_with(",DIRECT")),
            "在家那几条还在：{r:?}"
        );
        assert_eq!(r.iter().filter(|x| *x == PROCESS_RULE).count(), 1);
        assert_eq!(r.len(), AWAY_RULES.len() + 1);
        assert_eq!(r.last().map(String::as_str), Some("MATCH,dead"));
        assert_eq!(host(&c, "git.moonsage.test").as_deref(), Some("10.99.0.3"));
        assert_eq!(host(&c, "nas.home.test"), None);
        assert_eq!(named(&c, OUTBOUND), 1);
        assert_eq!(named(&c, "dead"), 1);
    }

    #[test]
    fn refloor_is_a_fresh_floor_and_comes_back_home() {
        let running = apply(yaml(THIRD), Some(&home_with_extra()));
        let away = refloor(running, &facts(), &seen());
        let fresh = apply(yaml(THIRD), Some(&facts()));
        assert_eq!(rules_of(&away), rules_of(&fresh));
        assert_eq!(away["hosts"], fresh["hosts"]);
        assert_eq!(refloor(away.clone(), &facts(), &seen()), away);
        let home = refloor(away, &at_home(), &seen());
        let fresh = apply(yaml(THIRD), Some(&at_home()));
        assert_eq!(rules_of(&home), rules_of(&fresh));
        assert_eq!(home["hosts"], fresh["hosts"]);
    }

    #[test]
    fn strip_without_a_floor_leaves_the_subscription_alone() {
        let c = strip(yaml(THIRD), &seen());
        assert_eq!(c, yaml(THIRD));
    }

    #[test]
    fn bypass_has_names_and_networks() {
        assert_eq!(
            bypass_extra(&at_home()),
            ["git.moonsage.test", "vps.moonsage.test", "10.99.0.0/24"]
        );
    }

    // 第一节 6「补回的」：每条一题，加一题没违反时不提醒（验收题 A2）
    #[test]
    fn reminders_for_removed_floor_items() {
        let f = facts();
        let tun = yaml("route-exclude-address: [192.168.0.0/16]\ndevice: utun4");
        let zh = |r: Vec<Text>| r.iter().map(|t| render_in("zh", t)).collect::<Vec<_>>();
        let r = zh(reminders(Some(&tun), None, &f));
        assert_eq!(
            r,
            [
                "排除里少了内网网段 10.99.0.0/24",
                "排除里少了 VPS 地址 203.0.113.10/32",
                "网卡名 utun4 是内网在用的",
            ]
        );
        let dns = yaml("use-hosts: false\nfake-ip-filter: [www.moonsage.test]");
        assert_eq!(
            zh(reminders(None, Some(&dns), &f)),
            [
                "关了 use-hosts：内网名字要靠它解析",
                "fake-ip-filter 里少了 git.moonsage.test, vps.moonsage.test",
            ]
        );
    }

    #[test]
    fn no_reminders_when_nothing_is_removed() {
        let f = facts();
        let tun = yaml("route-exclude-address: [10.99.0.0/24, 203.0.113.10/32]\ndevice: utun9");
        let dns = yaml("use-hosts: true\nfake-ip-filter: [www.moonsage.test, git.moonsage.test, vps.moonsage.test]");
        assert!(reminders(Some(&tun), Some(&dns), &f).is_empty());
        // 没写 fake-ip-filter：mihomo 用自己的，不算拿掉
        assert!(reminders(None, Some(&yaml("enable: true")), &f).is_empty());
    }
}
