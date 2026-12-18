// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11（Z8i，Z8j 补复审的低）。停内核失败以后把系统代理、DNS 改回去的那几步（Z8i 方案）：
// - 以当前用户改：退出时（feat/window.rs 的尽力清理、服务没了时的托盘「退出」）和启动收尾时都走这里；
// - 以当前用户改不回、原因是没有管理员权限：退出时自动起一次管理员认证（App 不等它）；启动时不自己弹框，
//   留一个待修复的记录，App 里的对话框（和窗口不在时一条系统通知）请用户点「修复」，点了才起认证。
// root 那段只放 App 以当前用户核过的字面量（服务名、地址、端口、IP），不跑磁盘上的脚本、不碰用户目录（Z8i 审查中 1、中 2）。
// 只在 macOS 上编（moonsage/mod.rs）。

use super::tray_text::Text;
use crate::feat::RestoreStep;
use clash_verge_logging::{Type, logging};
use parking_lot::Mutex;
use std::io::{Read as _, Write as _};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::time::{Duration, Instant};

/// 以当前用户关代理的上限：networksetup 一个服务要写好几次，等别的写偏好的进程时不设上限。
pub const PROXY_TIMEOUT: Duration = Duration::from_secs(4);
/// 读备份、问 scutil 拼 root 计划的上限（退出时也在 15 秒的预算里）。
pub const PLAN_TIMEOUT: Duration = Duration::from_secs(1);
/// 认证框上的那句。
pub const PROMPT: Text = Text::plain("moonsage.exitFallback.prompt");
/// root 那段在跑之前先看有没有内核在跑：在跑就什么都不做（认证可能几分钟后才点，到那时内核可能又起来了）。
const CORE_PROCESS: &str = "verge-mihomo";
const SCUTIL: &str = "/usr/sbin/scutil";

// ---------------------------------------------------------------------------------------------
// 以当前用户的那几步

/// 测试包才有（Z8i 实测）：带 MOONSAGE_E2E_EXIT_LOCAL_FAIL=proxy|dns|both 起 App，就假装以当前用户的那一半
/// 「要管理员」，好在管理员账户的虚拟机里走到管理员兜底和「修复」。
#[cfg(feature = "moonsage-e2e")]
fn e2e_needs_admin(part: &str) -> bool {
    std::env::var("MOONSAGE_E2E_EXIT_LOCAL_FAIL").is_ok_and(|v| v == part || v == "both" || v == "1")
}
#[cfg(not(feature = "moonsage-e2e"))]
const fn e2e_needs_admin(_part: &str) -> bool {
    false
}

/// 以当前用户关系统代理（不看运行模式，走 Sysopt 那条本机路）。why 只进日志。
pub async fn clear_proxy_step(why: &str) -> RestoreStep {
    if e2e_needs_admin("proxy") {
        logging!(
            warn,
            Type::Window,
            "E2E: pretending the system proxy write needs admin ({why})"
        );
        return RestoreStep::NeedsAdmin;
    }
    match tokio::time::timeout(
        PROXY_TIMEOUT,
        crate::core::proxy_control::clear_locally_after_failed_stop(),
    )
    .await
    {
        Ok(Ok(())) => {
            logging!(
                info,
                Type::Window,
                "{why}: turned the system proxy off as the current user"
            );
            RestoreStep::Done
        }
        Ok(Err(err)) if crate::core::proxy_control::needs_admin(&err) => {
            logging!(
                warn,
                Type::Window,
                "{why}: turning the system proxy off needs admin: {err:#}"
            );
            RestoreStep::NeedsAdmin
        }
        Ok(Err(err)) => {
            logging!(
                warn,
                Type::Window,
                "{why}: turning the system proxy off failed: {err:#}"
            );
            RestoreStep::Failed
        }
        Err(_) => {
            logging!(
                warn,
                Type::Window,
                "{why}: turning the system proxy off timed out after {} seconds",
                PROXY_TIMEOUT.as_secs()
            );
            RestoreStep::Failed
        }
    }
}

/// 以当前用户改回 DNS（上游的 unset_dns.sh）。退出时用：内核停没停下来都改。
pub async fn restore_dns_step(why: &str, limit: Duration) -> RestoreStep {
    restore_dns(why, limit, false).await.unwrap_or(RestoreStep::Done)
}

/// unless_core_running：在 DNS 锁里核内核没在跑才改（启动收尾用，和 sync_public_dns 设占位值排开），
/// 核到在跑回 None、什么都不改。
async fn restore_dns(why: &str, limit: Duration, unless_core_running: bool) -> Option<RestoreStep> {
    use crate::utils::resolve::dns;
    if e2e_needs_admin("dns") {
        logging!(
            warn,
            Type::Window,
            "E2E: pretending the DNS restore needs admin ({why})"
        );
        return Some(RestoreStep::NeedsAdmin);
    }
    // limit 里只有拿 DNS 锁那一段归这里限：脚本自己有 DNS_SCRIPT_TIMEOUT 的上限（到点整个进程组杀掉）。整段包在外层超时里，
    // 超时丢掉 future 时锁先放了、脚本还在跑，别的改 DNS 的就跟它撞上（Z8j 复审低 7）
    let lock_wait = dns_lock_wait(limit);
    let result = if unless_core_running {
        dns::restore_public_dns_unless_core_running(lock_wait).await
    } else {
        dns::restore_public_dns_within(lock_wait).await.map(|()| true)
    };
    match result {
        Ok(true) => Some(RestoreStep::Done),
        Ok(false) => {
            logging!(info, Type::Window, "{why}: a core is running now; leaving DNS to it");
            None
        }
        Err(err) if dns::needs_admin(&err) => {
            logging!(warn, Type::Window, "{why}: restoring DNS needs admin: {err:#}");
            Some(RestoreStep::NeedsAdmin)
        }
        Err(err) => {
            logging!(warn, Type::Window, "{why}: restoring DNS failed: {err:#}");
            Some(RestoreStep::Failed)
        }
    }
}

/// 改回 DNS 的总上限里，留给等 DNS 锁的那段：总上限减去脚本自己的上限，至少 100 毫秒。
pub fn dns_lock_wait(limit: Duration) -> Duration {
    limit
        .saturating_sub(crate::utils::resolve::dns::DNS_SCRIPT_TIMEOUT)
        .max(Duration::from_millis(100))
}

// ---------------------------------------------------------------------------------------------
// 认「指着 App 自己」的代理

/// 认 App 设的系统代理用的几样，这次运行的和上次运行的都算（Z8j，复审：PAC 口上次被占换了随机口、
/// mixed 口这次运行临时换了、用户自定义了 proxy_host，这几种以前都认不出上次留下的）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ours {
    /// 系统代理里写的地址：127.0.0.1、localhost，加上设置里的 proxy_host（核过 safe_host）
    pub hosts: Vec<String>,
    /// mixed 口：这次运行在用的（可能是临时借的）、设置里的、上次运行临时借的（moonsage.json 记的）
    pub ports: Vec<u16>,
    /// 本机内嵌服务口（PAC 在它的 /commands/pac）：这次的、上次运行记在实例记录里的
    pub pac_ports: Vec<u16>,
}

/// 能拿来比对、能进 root 那段的地址：只有主机名、IP 的字符（字母数字 . - :），不长于 253。
pub fn safe_host(host: &str) -> bool {
    !host.is_empty() && host.len() <= 253 && host.bytes().all(|b| b.is_ascii_alphanumeric() || b".-:".contains(&b))
}

/// proxy_host 是不是本机地址（Z8j 复审低 1）：localhost、回环、0.0.0.0 或 ::、本机网卡上的 IP。别的（别的机器、主机名）
/// 不算 App 的：别人的代理正好写了那个地址和口，App 不替它关。
pub fn local_host(host: &str, local_ips: &[IpAddr]) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<IpAddr>()
            .is_ok_and(|ip| ip.is_loopback() || ip.is_unspecified() || local_ips.contains(&ip))
}

impl Ours {
    /// proxy_host 核不过 safe_host、不是本机地址（local_host）的不算进来（调用处记日志）；端口 0 和重复的去掉。
    pub fn new(proxy_host: Option<&str>, local_ips: &[IpAddr], ports: &[u16], pac_ports: &[u16]) -> Self {
        let mut hosts = vec!["127.0.0.1".to_owned(), "localhost".to_owned()];
        if let Some(h) = proxy_host
            && safe_host(h)
            && local_host(h, local_ips)
            && !hosts.iter().any(|x| x == h)
        {
            hosts.push(h.to_owned());
        }
        let uniq = |items: &[u16]| {
            let mut out: Vec<u16> = Vec::new();
            for &p in items {
                if p != 0 && !out.contains(&p) {
                    out.push(p);
                }
            }
            out
        };
        Self {
            hosts,
            ports: uniq(ports),
            pac_ports: uniq(pac_ports),
        }
    }

    /// App 设 PAC 时写的地址（照 core/sysopt.rs 的拼法：http://<proxy_host>:<口>/commands/pac）。
    pub fn pac_urls(&self) -> Vec<String> {
        self.hosts
            .iter()
            .flat_map(|h| {
                self.pac_ports
                    .iter()
                    .map(move |p| format!("http://{h}:{p}/commands/pac"))
            })
            .collect()
    }

    /// 能进 root 那段：地址都核过、口不是 0、至少有一个 mixed 口。
    fn usable(&self) -> bool {
        !self.hosts.is_empty()
            && self.hosts.iter().all(|h| safe_host(h))
            && !self.ports.is_empty()
            && !self.ports.contains(&0)
            && !self.pac_ports.contains(&0)
    }
}

/// 系统代理（或 PAC）是不是 App 留下的、该关的：
/// - 全局代理：开着，地址在 hosts 里、口在 ports 里，**而且那个口上没人在听**（有人在听就是别的代理工具用着同一个口）；
/// - PAC：开着，地址是 pac_urls 里的一个，**而且 ports 里哪个口都没人在听**（PAC 让流量走 mixed 口，有人在听就不碰）。
///
/// live 只在前面都对上时才问（连口要时间）。
pub fn leftover_proxy(
    sys: Option<&sysproxy::Sysproxy>,
    auto: Option<&sysproxy::Autoproxy>,
    ours: &Ours,
    live: impl Fn(u16) -> bool,
) -> bool {
    let global =
        sys.is_some_and(|s| s.enable && ours.hosts.contains(&s.host) && ours.ports.contains(&s.port) && !live(s.port));
    let pac =
        auto.is_some_and(|a| a.enable && ours.pac_urls().contains(&a.url)) && !ours.ports.iter().any(|&p| live(p));
    global || pac
}

/// 读到的系统代理合起来看（Z8j 复审低 3）：sys、auto 是 None 就是那一样没读成。有一样读成了、是 App 留下的 → Some(true)；
/// 两样都读成了、都不是 → Some(false)；别的（有一样没读成、读成的又不是）→ None，不知道。
pub fn proxy_reading(
    sys: Option<&sysproxy::Sysproxy>,
    auto: Option<&sysproxy::Autoproxy>,
    ours: &Ours,
    live: impl Fn(u16) -> bool,
) -> Option<bool> {
    let global = sys.map(|s| leftover_proxy(Some(s), None, ours, &live));
    let pac = auto.map(|a| leftover_proxy(None, Some(a), ours, &live));
    match (global, pac) {
        (Some(true), _) | (_, Some(true)) => Some(true),
        (Some(false), Some(false)) => Some(false),
        _ => None,
    }
}

fn port_live(port: u16) -> bool {
    std::net::TcpStream::connect_timeout(
        &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
        Duration::from_millis(200),
    )
    .is_ok()
}

/// 以当前用户读一次系统代理（阻塞：读系统设置、连口）：(是不是 App 留下的、口上有没有人听都不管时是不是指着 App)，
/// 没读成的是 None（proxy_reading）。
fn read_proxy(ours: &Ours) -> (Option<bool>, Option<bool>) {
    let sys = sysproxy::Sysproxy::get_system_proxy().ok();
    let auto = sysproxy::Autoproxy::get_auto_proxy().ok();
    (
        proxy_reading(sys.as_ref(), auto.as_ref(), ours, port_live),
        proxy_reading(sys.as_ref(), auto.as_ref(), ours, |_| false),
    )
}

/// 认 App 自己的代理用的几样各从哪来（current_ours 收集，ours_from 拼）。
#[derive(Debug, Clone, Default)]
pub struct OursSources {
    /// 这次运行在用的 mixed 口（MixedPort::desired，借了口就是借的）
    pub session_port: u16,
    /// 设置里的 mixed 口
    pub configured_port: u16,
    /// 上次运行临时借的 mixed 口（moonsage.json）
    pub last_borrowed: Option<u16>,
    /// 设置里的 proxy_host
    pub proxy_host: Option<String>,
    /// 本机网卡上的 IP（proxy_host 是不是本机地址用）
    pub local_ips: Vec<IpAddr>,
    /// 这次的本机内嵌服务口
    pub embedded_port: Option<u16>,
    /// 上次运行记在实例记录里的内嵌服务口
    pub previous_embedded_port: Option<u16>,
}

pub fn ours_from(s: &OursSources) -> Ours {
    let mut ports = vec![s.session_port, s.configured_port];
    ports.extend(s.last_borrowed);
    let pac: Vec<u16> = [s.embedded_port, s.previous_embedded_port]
        .into_iter()
        .flatten()
        .collect();
    Ours::new(s.proxy_host.as_deref(), &s.local_ips, &ports, &pac)
}

/// 本机网卡上的 IP（读不到就是空的，proxy_host 只认回环、0.0.0.0 和 localhost）。
fn local_ips() -> Vec<IpAddr> {
    use network_interface::{NetworkInterface, NetworkInterfaceConfig as _};
    NetworkInterface::show()
        .map(|ifaces| {
            ifaces
                .iter()
                .flat_map(|i| i.addr.iter().copied().map(network_interface::Addr::ip))
                .collect()
        })
        .unwrap_or_default()
}

/// 这次运行认 App 自己的代理用的几样。
async fn current_ours() -> Ours {
    use crate::config::{Config, MixedPort};
    let session_port = MixedPort::desired().await;
    let verge = Config::verge().await.latest_arc();
    let configured_port = match verge.verge_mixed_port {
        Some(port) => port,
        None => Config::clash().await.latest_arc().get_mixed_port(),
    };
    let sources = OursSources {
        session_port,
        configured_port,
        last_borrowed: last_borrowed_port(),
        proxy_host: verge.proxy_host.as_deref().map(str::to_owned),
        local_ips: local_ips(),
        embedded_port: crate::utils::server::embedded_server_port().ok(),
        previous_embedded_port: crate::utils::server::previous_embedded_server_port(),
    };
    let ours = ours_from(&sources);
    if let Some(h) = sources.proxy_host.as_deref()
        && !ours.hosts.iter().any(|x| x == h)
    {
        logging!(
            warn,
            Type::Window,
            "proxy_host {h:?} is not a local address (loopback, 0.0.0.0 or an IP on this Mac) or has odd characters; \
             not matched as the app's own"
        );
    }
    ours
}

/// 上次运行临时借的 mixed 口：启动一开头从 moonsage.json 读进来（这次运行改写之前），0 是没借。
static LAST_BORROWED: AtomicU16 = AtomicU16::new(0);

fn last_borrowed_port() -> Option<u16> {
    match LAST_BORROWED.load(Ordering::Acquire) {
        0 => None,
        port => Some(port),
    }
}

/// 记下这次运行临时借的 mixed 口（没借就清掉），下次启动认上次留下的代理用（Z8j，复审：mixed 口临时换了）。
/// keep_last：上次借的口留下的可能还没收拾掉（待修复、没走到收尾），没借新的时把它留着；不留就连这次运行记着的
/// （LAST_BORROWED）一起清掉（复审低 5）。
fn remember_borrowed_port(keep_last: bool) {
    if !keep_last {
        LAST_BORROWED.store(0, Ordering::Release);
    }
    let value =
        crate::config::MixedPort::session_fallback().or_else(|| if keep_last { last_borrowed_port() } else { None });
    if let Err(err) = super::settings::update(|s| s.borrowed_mixed_port = value) {
        logging!(warn, Type::Setup, "Could not record the borrowed mixed port: {err:#}");
    }
}

// ---------------------------------------------------------------------------------------------
// root 计划：全是 App 以当前用户核过的字面量

/// 关代理那一半：只关这个服务上指着 App 自己的（见 Ours、leftover_proxy）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxyCheck {
    pub service: String,
    pub ours: Ours,
}

/// 改回 DNS 那一半的一个服务：当前还是占位值才写回 servers（空表就是 empty）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DnsBackup {
    pub service: String,
    pub servers: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RootPlan {
    pub proxy: Option<ProxyCheck>,
    pub dns: Vec<DnsBackup>,
}

impl RootPlan {
    pub const fn is_empty(&self) -> bool {
        self.proxy.is_none() && self.dns.is_empty()
    }
}

/// 能放进单引号的名字：不空、没有单引号、没有控制字符（换行、制表这些）。
pub fn safe_name(name: &str) -> bool {
    !name.is_empty() && !name.contains('\'') && !name.chars().any(char::is_control)
}

/// 网络服务 ID（.original_dns/ 下的文件名）：8-4-4-4-12 位十六进制。
pub fn is_service_id(id: &str) -> bool {
    let parts: Vec<&str> = id.split('-').collect();
    parts.len() == 5
        && parts
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(p, n)| p.len() == n && p.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// 一个 DNS 地址：IP，可带 %网卡（unset_dns.sh 的 dns_of 也认）。
fn is_dns_server(token: &str) -> bool {
    let (ip, zone) = token
        .split_once('%')
        .map_or((token, None), |(ip, zone)| (ip, Some(zone)));
    ip.parse::<IpAddr>().is_ok()
        && zone.is_none_or(|z| !z.is_empty() && z.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b)))
}

/// 备份文件的内容（set_dns.sh 写的 dns_of 输出）：「empty」或一行一个地址。核不过回 None。
/// 旧版会把占位值本身当备份存下，照 unset_dns.sh 当 empty。
pub fn parse_backup(content: &str, placeholder: &str) -> Option<Vec<String>> {
    let lines: Vec<&str> = content.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    match lines.as_slice() {
        [] => None,
        ["empty"] => Some(Vec::new()),
        [only] if *only == placeholder => Some(Vec::new()),
        _ if lines.iter().all(|l| is_dns_server(l)) => Some(lines.iter().map(|l| (*l).to_owned()).collect()),
        _ => None,
    }
}

/// root 那段用的几个程序（绝对路径，测试里换成假的）。
#[derive(Debug, Clone)]
pub struct Tools {
    pub networksetup: String,
    pub pgrep: String,
    pub logger: String,
    pub grep: String,
    pub nc: String,
}

impl Default for Tools {
    fn default() -> Self {
        Self {
            networksetup: "/usr/sbin/networksetup".into(),
            pgrep: "/usr/bin/pgrep".into(),
            logger: "/usr/bin/logger".into(),
            grep: "/usr/bin/grep".into(),
            nc: "/usr/bin/nc".into(),
        }
    }
}

fn single_quoted(s: &str) -> Option<String> {
    safe_name(s).then(|| format!("'{s}'"))
}

/// root 那段（里层 sh）。名字、地址核不过、计划是空的回 None：宁可不跑也不拼出别的命令。
/// 不往标准输出写：退出时 App 不等它，读的那头可能早就没了；bash 3.2 的内建 echo 写失败以后，没写出去的内容会混进
/// 后面的命令替换（z8-mac 实测：DNS 那步拿到的「当前值」多了几行，比不上占位值就跳过了）。也不理 SIGPIPE。
/// 结果只进系统日志（logger，正文以 moonsage-restore: 开头）和退出码：
/// 「skipped」有内核在跑没动（退 3）；「done rc=0」改完；「done rc=4」有一步写失败（同时退 4）。
/// 内核按名字前缀认（`pgrep '^verge-mihomo'`，alpha 版的内核也叫 verge-mihomo-alpha）。
/// 代理那一半照 leftover_proxy 的规矩：每个 mixed 口先连一下，有人在听的口不算 App 的；有一个口有人在听就不碰 PAC。
/// 比对一律 `grep -qxF`（整行、字面量），地址、口、PAC 地址都是核过的字面量，不进正则。
pub fn root_script(plan: &RootPlan, placeholder: &str, tools: &Tools) -> Option<String> {
    if plan.is_empty() || placeholder.parse::<IpAddr>().is_err() {
        return None;
    }
    let ns = single_quoted(&tools.networksetup)?;
    let pgrep = single_quoted(&tools.pgrep)?;
    let logger = single_quoted(&tools.logger)?;
    let grep = single_quoted(&tools.grep)?;
    let nc = single_quoted(&tools.nc)?;
    let mut s = format!(
        "trap '' PIPE; N={ns}; G={grep}; \
         say() {{ {logger} -t moonsage-restore \"moonsage-restore: $1\"; return 0; }}; \
         if {pgrep} '^{CORE_PROCESS}' >/dev/null 2>&1; then say 'skipped: a core is running'; exit 3; fi; \
         rc=0; "
    );
    if let Some(p) = &plan.proxy {
        let o = &p.ours;
        if !o.usable() {
            return None;
        }
        let service = single_quoted(&p.service)?;
        s.push_str(&format!("s={service}; busy=; "));
        for (i, port) in o.ports.iter().enumerate() {
            s.push_str(&format!(
                "f{i}=1; if {nc} -z -G 1 127.0.0.1 {port} >/dev/null 2>&1; then f{i}=; busy=1; \
                 say 'proxy left: port {port} is in use'; fi; "
            ));
        }
        let servers: Vec<String> = o.hosts.iter().map(|h| format!("-e 'Server: {h}'")).collect();
        let ports: Vec<String> = o
            .ports
            .iter()
            .enumerate()
            .map(|(i, port)| format!("{{ [ -n \"$f{i}\" ] && printf '%s\\n' \"$o\" | \"$G\" -qxF 'Port: {port}'; }}"))
            .collect();
        s.push_str(&format!(
            "ours() {{ o=$(\"$N\" \"$1\" \"$s\") || return 1; \
             printf '%s\\n' \"$o\" | \"$G\" -qxF 'Enabled: Yes' && \
             printf '%s\\n' \"$o\" | \"$G\" -qxF {} && {{ {}; }}; }}; ",
            servers.join(" "),
            ports.join(" || ")
        ));
        for (get, set, what) in [
            ("-getwebproxy", "-setwebproxystate", "http"),
            ("-getsecurewebproxy", "-setsecurewebproxystate", "https"),
            ("-getsocksfirewallproxy", "-setsocksfirewallproxystate", "socks"),
        ] {
            s.push_str(&format!(
                "if ours {get}; then \"$N\" {set} \"$s\" off && say \"proxy off: {what} on $s\" || rc=4; fi; "
            ));
        }
        if !o.pac_ports.is_empty() {
            let urls: Vec<String> = o.pac_urls().iter().map(|u| format!("-e 'URL: {u}'")).collect();
            s.push_str(&format!(
                "if [ -z \"$busy\" ] && o=$(\"$N\" -getautoproxyurl \"$s\") && \
                 printf '%s\\n' \"$o\" | \"$G\" -qxF 'Enabled: Yes' && \
                 printf '%s\\n' \"$o\" | \"$G\" -qxF {}; then \
                 \"$N\" -setautoproxystate \"$s\" off && say \"proxy off: pac on $s\" || rc=4; fi; ",
                urls.join(" ")
            ));
        }
    }
    for d in &plan.dns {
        let service = single_quoted(&d.service)?;
        if !d.servers.iter().all(|t| is_dns_server(t)) {
            return None;
        }
        let servers = if d.servers.is_empty() {
            "empty".to_owned()
        } else {
            d.servers.join(" ")
        };
        s.push_str(&format!(
            "s={service}; \
             if d=$(\"$N\" -getdnsservers \"$s\") && [ \"$d\" = '{placeholder}' ]; then \
             \"$N\" -setdnsservers \"$s\" {servers} && say \"dns restored on $s\" || rc=4; fi; "
        ));
    }
    s.push_str("say \"done rc=$rc\"; exit $rc");
    Some(s)
}

/// 外层：照 privileged.rs 的两层约定，root 那边再 env -i、只给定死的 PATH。
pub fn root_command(inner: &str) -> String {
    format!(
        "{} /bin/sh -c '{}'",
        super::privileged::CLEAN_ENV,
        inner.replace('\'', "'\\''")
    )
}

/// 放进 AppleScript 的字符串字面量。
fn applescript_string(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// osascript -e 的那句：框上写明是 MoonSage、要做什么。
pub fn osascript_line(command: &str) -> String {
    format!(
        "do shell script {} with prompt {} with administrator privileges",
        applescript_string(command),
        applescript_string(&PROMPT.render())
    )
}

// ---------------------------------------------------------------------------------------------
// 以当前用户读现状、拼计划

/// scutil 输出里的一个字段（unset_dns.sh 的 sc_value：行首可有空白，「字段 : 值」）。
pub fn scutil_field(out: &str, field: &str) -> Option<String> {
    let prefix = format!("{field} : ");
    out.lines()
        .find_map(|l| l.trim_start().strip_prefix(&prefix).map(str::to_owned))
}

/// 问 scutil 一个键，回它的输出；起不来、超过期限回 None（问不成）。scutil 是程序路径（测试里换成假的）。
fn scutil_show(scutil: &str, key: &str, deadline: Instant) -> Option<String> {
    let mut child = Command::new(scutil)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    child
        .stdin
        .take()?
        .write_all(format!("show {key}\nquit\n").as_bytes())
        .ok()?;
    loop {
        if child.try_wait().ok()?.is_some() {
            break;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let mut out = String::new();
    child.stdout.take()?.read_to_string(&mut out).ok()?;
    Some(out)
}

/// 问 scutil 一个键里的一个字段，有上限；问不成、没有这个字段都回 None。
fn scutil_value(scutil: &str, key: &str, field: &str, deadline: Instant) -> Option<String> {
    scutil_field(&scutil_show(scutil, key, deadline)?, field)
}

fn primary_service_id(scutil: &str, deadline: Instant) -> Option<String> {
    scutil_value(scutil, "State:/Network/Global/IPv4", "PrimaryService", deadline).filter(|id| is_service_id(id))
}

/// 网络服务还在不在（Setup: 下是配置，服务停用、网线拔了也在；不在就是被删了）：
/// Some(true) 在；Some(false) scutil 明说没有这个键；None 问不成（起不来、超时、回的看不懂）。
fn service_present(scutil: &str, id: &str, deadline: Instant) -> Option<bool> {
    if !is_service_id(id) {
        return Some(false);
    }
    let out = scutil_show(scutil, &format!("Setup:/Network/Service/{id}"), deadline)?;
    if scutil_field(&out, "UserDefinedName").is_some_and(|n| !n.is_empty()) {
        Some(true)
    } else if out.lines().any(|l| l.trim() == "No such key") {
        Some(false)
    } else {
        None
    }
}

fn service_name(scutil: &str, id: &str, deadline: Instant) -> Option<String> {
    if !is_service_id(id) {
        return None;
    }
    scutil_value(
        scutil,
        &format!("Setup:/Network/Service/{id}"),
        "UserDefinedName",
        deadline,
    )
    .filter(|n| safe_name(n))
}

/// 普通文件（不跟符号链接）。
fn regular_file(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_file())
}

/// App 改过的 DNS 的备份：`.original_dns/<服务 ID>`，只认名字是服务 ID 的普通文件（符号链接、子目录、别的名字都不算，
/// `.original_dns` 本身是符号链接也整个不算）。旧版的 `.original_dns.txt`（普通文件才算）归主服务，主服务读不到就不列。
pub fn backup_files(dir: &Path, primary: Option<&str>) -> Vec<(String, PathBuf)> {
    use crate::utils::resolve::dns;
    let backup_dir = dir.join(dns::DNS_BACKUP_DIR);
    let mut found: Vec<(String, PathBuf)> = if std::fs::symlink_metadata(&backup_dir).is_ok_and(|m| m.is_dir()) {
        std::fs::read_dir(&backup_dir)
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    // DirEntry::file_type 不跟符号链接
                    .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                    .filter_map(|e| Some((e.file_name().into_string().ok()?, e.path())))
                    .filter(|(name, _)| is_service_id(name))
                    .collect()
            })
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let legacy = dir.join(dns::DNS_STATE_FILE);
    if let Some(id) = primary
        && regular_file(&legacy)
        && !found.iter().any(|(f, _)| f == id)
    {
        found.push((id.to_owned(), legacy));
    }
    found.sort();
    found
}

/// 还有没改回的 DNS 备份：对应的网络服务还在的，加上旧版的 `.original_dns.txt`（普通文件）。
/// 只有 scutil 明说服务没了的那份不算（unset_dns.sh 不删它、也没处可写，Z8i 低 10）；问不成的照「还在」算，
/// 宁可多跑一次 unset_dns.sh（它自己跳过没了的服务），不让用户留在占位 DNS 上。
pub fn backups_left(scutil: &str, dir: &Path, deadline: Instant) -> bool {
    use crate::utils::resolve::dns;
    regular_file(&dir.join(dns::DNS_STATE_FILE))
        || backup_files(dir, None)
            .iter()
            .any(|(id, _)| match service_present(scutil, id, deadline) {
                Some(present) => present,
                None => {
                    logging!(
                        warn,
                        Type::Setup,
                        "Could not ask scutil whether service {id} still exists; counting its DNS backup as left"
                    );
                    true
                }
            })
}

/// 以当前用户读备份、拼 DNS 那一半，逐个核过。
pub fn dns_backups(scutil: &str, dir: &Path, primary: Option<&str>, deadline: Instant) -> Vec<DnsBackup> {
    use crate::utils::resolve::dns;
    let mut out = Vec::new();
    for (id, path) in backup_files(dir, primary) {
        let content = read_small(&path);
        let servers = content.as_deref().and_then(|c| parse_backup(c, dns::PLACEHOLDER_DNS));
        match (service_name(scutil, &id, deadline), servers) {
            (Some(service), Some(servers)) => out.push(DnsBackup { service, servers }),
            (name, servers) => logging!(
                warn,
                Type::Window,
                "Admin restore: skipped DNS backup {id} (service found: {}, content valid: {})",
                name.is_some(),
                servers.is_some()
            ),
        }
    }
    out
}

/// 读前 4 KB，不跟符号链接（O_NOFOLLOW）。
fn read_small(path: &Path) -> Option<String> {
    use std::os::unix::fs::OpenOptionsExt as _;
    let mut s = String::new();
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .ok()?
        .take(4096)
        .read_to_string(&mut s)
        .ok()?;
    Some(s)
}

/// 以当前用户拼 root 计划：proxy、dns 是哪一半要管理员。核不过的那一项不拼、记日志。
/// dns_dir 是 DNS 脚本的工作目录（备份在它下面），读不到就是 None。
pub fn build_plan(proxy: bool, dns: bool, ours: Ours, dns_dir: Option<&Path>, scutil: &str) -> RootPlan {
    build_plan_before(proxy, dns, ours, dns_dir, scutil, Instant::now() + PLAN_TIMEOUT)
}

fn build_plan_before(
    proxy: bool,
    dns: bool,
    ours: Ours,
    dns_dir: Option<&Path>,
    scutil: &str,
    deadline: Instant,
) -> RootPlan {
    let mut plan = RootPlan::default();
    let primary = primary_service_id(scutil, deadline);
    if proxy {
        match primary.as_deref().and_then(|id| service_name(scutil, id, deadline)) {
            Some(service) if ours.usable() => plan.proxy = Some(ProxyCheck { service, ours }),
            Some(_) => logging!(
                warn,
                Type::Window,
                "Admin restore: no usable address or port to match the proxy against"
            ),
            None => logging!(
                warn,
                Type::Window,
                "Admin restore: no usable primary network service for the proxy"
            ),
        }
    }
    if dns && let Some(dir) = dns_dir {
        plan.dns = dns_backups(scutil, dir, primary.as_deref(), deadline);
    }
    plan
}

/// DNS 脚本的工作目录（备份在它下面）。
fn dns_dir() -> Option<PathBuf> {
    crate::utils::resolve::dns::restore_paths().ok().map(|(_, dir)| dir)
}

// ---------------------------------------------------------------------------------------------
// 起认证

/// 认证跑完的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdminResult {
    /// 跑完了：root 那段打的几行
    Done(String),
    /// 认证框点了取消
    Cancelled,
    /// root 那段看到有内核在跑，什么都没改（退 3）
    Skipped,
    /// root 那段有一步写失败（退 4），别的照做了
    WriteFailed,
    Failed(String),
}

/// root 那段退 n：测试包的 sudo -n 直接是退出码；osascript 的 do shell script 把它写在错误末尾「(n)」。
fn exited_with(n: i32, code: Option<i32>, stderr: &str) -> bool {
    code == Some(n) || stderr.trim_end().ends_with(&format!("({n})"))
}

/// root 那段跳过（退 3）。
pub fn is_skipped(code: Option<i32>, stderr: &str) -> bool {
    exited_with(3, code, stderr)
}

/// root 那段有一步写失败（退 4）。
pub fn is_write_failed(code: Option<i32>, stderr: &str) -> bool {
    exited_with(4, code, stderr)
}

fn admin_process(command: &str) -> Command {
    // 测试包里（Z8g 那套）没人点认证框：带 MOONSAGE_E2E_SUDO 起的用 sudo -n 跑同一串外层命令
    #[cfg(feature = "moonsage-e2e")]
    if std::env::var_os("MOONSAGE_E2E_SUDO").is_some() {
        let mut c = super::privileged::clean_command("/usr/bin/sudo");
        c.args(["-n", "/bin/sh", "-c", command]);
        return c;
    }
    let mut c = super::privileged::clean_command("/usr/bin/osascript");
    c.args(["-e", &osascript_line(command)]);
    c
}

/// capture：要不要接它的输出（「修复」等它、要看结果；退出时不等它，接了管道 App 一退管道就断）。
fn start_admin(command: &str, capture: bool) -> std::io::Result<std::process::Child> {
    use std::os::unix::process::CommandExt as _;
    let out = || if capture { Stdio::piped() } else { Stdio::null() };
    // 自己一个进程组：App 退出、进程组收信号都不连累它
    admin_process(command)
        .stdin(Stdio::null())
        .stdout(out())
        .stderr(out())
        .process_group(0)
        .spawn()
}

/// 认证跑完的结果（退出码、标准输出、标准错误）怎么认。
pub fn admin_result(success: bool, code: Option<i32>, stdout: &str, stderr: &str) -> AdminResult {
    if !success && is_skipped(code, stderr) {
        return AdminResult::Skipped;
    }
    if !success && is_write_failed(code, stderr) {
        return AdminResult::WriteFailed;
    }
    match super::privileged::outcome(success, stdout, stderr) {
        super::privileged::Outcome::Done(out) => AdminResult::Done(out),
        super::privileged::Outcome::Cancelled => AdminResult::Cancelled,
        super::privileged::Outcome::Failed(e) => AdminResult::Failed(e.render()),
    }
}

fn wait_admin(child: std::process::Child) -> AdminResult {
    match child.wait_with_output() {
        Ok(o) => admin_result(
            o.status.success(),
            o.status.code(),
            &String::from_utf8_lossy(&o.stdout),
            &String::from_utf8_lossy(&o.stderr),
        ),
        Err(e) => AdminResult::Failed(e.to_string()),
    }
}

fn plan_command(plan: &RootPlan) -> Option<String> {
    root_script(plan, crate::utils::resolve::dns::PLACEHOLDER_DNS, &Tools::default()).map(|s| root_command(&s))
}

async fn current_plan(proxy: bool, dns: bool, ours: Ours) -> Option<RootPlan> {
    tokio::time::timeout(
        PLAN_TIMEOUT + Duration::from_millis(200),
        crate::process::AsyncHandler::spawn_blocking(move || {
            build_plan(proxy, dns, ours, dns_dir().as_deref(), SCUTIL)
        }),
    )
    .await
    .ok()?
    .ok()
}

/// 自动起的认证（退出时）每次运行最多一次。
static AUTO_STARTED: AtomicBool = AtomicBool::new(false);

/// 退出时（停内核失败、服务没了、以当前用户那一半要管理员）调：起认证、不等它。
/// 起一个线程等它、记下结果；App 先退了就记不到，root 那段自己在系统日志里留了一行。
pub async fn escalate_on_exit(proxy: bool, dns: bool) {
    if AUTO_STARTED.swap(true, Ordering::AcqRel) {
        logging!(
            info,
            Type::Window,
            "Admin restore already started once in this run; not again"
        );
        return;
    }
    let ours = current_ours().await;
    // 认证点得晚、或者没点 App 就没了：下次启动还要认得出这次借的口
    remember_borrowed_port(true);
    let Some(plan) = current_plan(proxy, dns, ours).await else {
        logging!(
            warn,
            Type::Window,
            "Admin restore not started: could not read the network services in time"
        );
        return;
    };
    let Some(command) = plan_command(&plan) else {
        logging!(
            warn,
            Type::Window,
            "Admin restore not started: nothing usable to restore"
        );
        return;
    };
    match start_admin(&command, false) {
        Ok(mut child) => {
            logging!(
                warn,
                Type::Window,
                "Started admin restore (pid {}, proxy {}, dns {} services); the app does not wait for it",
                child.id(),
                plan.proxy.is_some(),
                plan.dns.len()
            );
            let _ = std::thread::Builder::new()
                .name("moonsage-admin-restore".into())
                .spawn(move || {
                    let status = child.wait();
                    logging!(info, Type::Window, "Admin restore finished: {status:?}");
                });
        }
        Err(err) => logging!(warn, Type::Window, "Admin restore failed to start: {err}"),
    }
}

// ---------------------------------------------------------------------------------------------
// 启动收尾

/// 启动一开头（还没起内核）还有没改回的 DNS 备份：有就是上次退出没改回（note_startup_state 记）。
static DNS_LEFT_AT_START: AtomicBool = AtomicBool::new(false);

/// 以当前用户看还有没有没改回的 DNS 备份（阻塞：每份备份问一次 scutil）。备份目录都找不到也照「还在」算（复审低 3）。
fn dns_left_now() -> bool {
    match dns_dir() {
        Some(dir) => backups_left(SCUTIL, &dir, Instant::now() + PLAN_TIMEOUT),
        None => {
            logging!(
                warn,
                Type::Setup,
                "Could not find the DNS backup directory; counting DNS as not restored"
            );
            true
        }
    }
}

/// 启动一开头调（resolve_setup，还没起内核）：记下还有没有没改回的 DNS 备份、上次运行临时借的 mixed 口。
pub async fn note_startup_state() {
    if let Some(port) = super::settings::get().borrowed_mixed_port {
        LAST_BORROWED.store(port, Ordering::Release);
    }
    let left = crate::process::AsyncHandler::spawn_blocking(dns_left_now)
        .await
        .unwrap_or(true);
    DNS_LEFT_AT_START.store(left, Ordering::Release);
}

/// 启动收尾对 DNS 做什么。
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum StartupDns {
    /// 没有上次留下的，或者内核这次起来了（它照设置用 DNS）
    #[default]
    Nothing,
    /// 上次留下的备份，起内核那一路已经处理掉了：记一句
    AlreadyHandled,
    /// 上次留下的、到现在还在：改回去
    Restore,
}

/// 启动收尾时看到的现状（Clash Verge 开着时根本不走到这里：clear_startup_leftovers 一开头就回）。
#[derive(Debug, Default, Clone, Copy)]
pub struct StartupFacts {
    pub core_running: bool,
    /// 系统代理（或 PAC）是 App 留下的、口上又没人在听（leftover_proxy）
    pub proxy_leftover: bool,
    pub dns_left_at_start: bool,
    pub dns_backups_now: bool,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct StartupPlan {
    pub clear_proxy: bool,
    pub dns: StartupDns,
}

/// 启动收尾做什么。内核在跑都不碰。
pub const fn startup_plan(f: &StartupFacts) -> StartupPlan {
    if f.core_running {
        return StartupPlan {
            clear_proxy: false,
            dns: StartupDns::Nothing,
        };
    }
    StartupPlan {
        clear_proxy: f.proxy_leftover,
        dns: match (f.dns_left_at_start, f.dns_backups_now) {
            (false, _) => StartupDns::Nothing,
            (true, false) => StartupDns::AlreadyHandled,
            (true, true) => StartupDns::Restore,
        },
    }
}

/// 以当前用户改不回、要管理员的那几半：只提议，不起认证（启动时一律不自己弹框，中 3）。
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Fix {
    pub proxy: bool,
    pub dns: bool,
}

impl Fix {
    pub const fn any(self) -> bool {
        self.proxy || self.dns
    }
}

pub fn startup_followup(proxy: Option<RestoreStep>, dns: Option<RestoreStep>) -> Option<Fix> {
    let fix = Fix {
        proxy: proxy == Some(RestoreStep::NeedsAdmin),
        dns: dns == Some(RestoreStep::NeedsAdmin),
    };
    fix.any().then_some(fix)
}

/// 待修复的（启动收尾留下、用户点「修复」或「以后再说」清掉）。
static PENDING: Mutex<Option<Fix>> = Mutex::new(None);
/// 「修复」正在跑：只防同时点两次，点了取消以后还能再点。
static FIXING: AtomicBool = AtomicBool::new(false);

/// 「修复」跑完（返回、panic、调用方不等了把 future 丢掉）都把 FIXING 复位（Z8j，复审）。
struct FixingGuard;

impl Drop for FixingGuard {
    fn drop(&mut self) {
        FIXING.store(false, Ordering::Release);
    }
}

pub fn pending() -> Option<Fix> {
    *PENDING.lock()
}

pub fn dismiss() {
    *PENDING.lock() = None;
}

/// 启动收尾结束时上次借的口留不留（复审低 5）：要关的代理没关成（要管理员、失败、动手前内核起来了没动）就留着，
/// 下次启动、这次的「修复」还要认它。
pub fn keep_borrowed(clear_proxy: bool, proxy_step: Option<RestoreStep>) -> bool {
    clear_proxy && proxy_step != Some(RestoreStep::Done)
}

fn core_running() -> bool {
    use crate::core::{CoreManager, manager::RunningMode};
    !matches!(*CoreManager::global().get_running_mode(), RunningMode::NotRunning)
}

/// Wait leaves the app in NotRunning even when the old service still owns a core.
pub(crate) async fn service_core_busy() -> bool {
    if let Ok(Ok(status)) = tokio::time::timeout(PLAN_TIMEOUT, clash_verge_service_ipc::inspect_installation(&[])).await
    {
        return status.core_busy;
    }

    // An incompatible service may reject inspection. Only pgrep exit 1 confirms no match.
    crate::process::AsyncHandler::spawn_blocking(|| {
        Command::new(Tools::default().pgrep)
            .arg(format!("^{CORE_PROCESS}"))
            .stdout(Stdio::null())
            .status()
            .ok()
            .and_then(|status| status.code())
            != Some(1)
    })
    .await
    .unwrap_or(true)
}

/// 启动收尾（内核起没起来都过了）时调，上次退出没改回的再改一次（主线 11-18 的「乙」）：
/// - 内核没在跑、系统代理还是 App 留下的（leftover_proxy）：以当前用户关掉；
/// - 起来时还有没改回的 DNS 备份、内核又没在跑：还在就改回；
/// - 以当前用户改不回、原因是权限：不弹框，留一个待修复的，App 里的对话框请用户点「修复」；窗口不在时发一条系统通知。
///
/// Clash Verge 开着时都不碰（它的代理也指 127.0.0.1:7897，DNS 占位也是 114.114.114.114）。
/// 读现状（ps、系统代理、连口、读备份）在锁外，读不成的不动手；照 network_watch::reapply 的顺序拿锁（配置写锁、
/// 再 lifecycle_lock），锁里只核内核没在跑、定做什么（低 2）。放锁以后才动手（关代理最多 4 秒、改 DNS 最多 6 秒，
/// 别让 autocfg 的 try_lock_config_write 一直拿不到，Z8j 复审）：
/// - 关代理只拿 lifecycle_lock（起停内核都要它；关代理那条路只拿 Sysopt 自己的锁，没有反过来先拿 Sysopt 的锁再等
///   lifecycle_lock 的），锁里再读一次系统代理（连口 200 毫秒）、再核内核没在跑，还是 App 留下的才关（复审低 2）；
/// - DNS 在 DNS 锁里核内核没在跑。
pub async fn clear_startup_leftovers() {
    use crate::config::Config;
    use crate::core::CoreManager;
    use crate::process::AsyncHandler;
    use crate::utils::resolve::dns;

    let clash_verge_running = AsyncHandler::spawn_blocking(super::migrate::clash_verge_running_now)
        .await
        .unwrap_or(true);
    if clash_verge_running || (!core_running() && service_core_busy().await) {
        remember_borrowed_port(true);
        return;
    }
    let ours = current_ours().await;
    let probe = ours.clone();
    let proxy_leftover = match AsyncHandler::spawn_blocking(move || read_proxy(&probe).0).await {
        Ok(Some(leftover)) => leftover,
        _ => {
            logging!(
                warn,
                Type::Setup,
                "Startup: could not read the system proxy; leaving it alone"
            );
            false
        }
    };
    let dns_backups_now = AsyncHandler::spawn_blocking(dns_left_now).await.unwrap_or(true);

    let plan = {
        let _config = Config::lock_config_write().await;
        let _life = CoreManager::global().lifecycle_lock.lock().await;
        startup_plan(&StartupFacts {
            core_running: core_running(),
            proxy_leftover,
            dns_left_at_start: DNS_LEFT_AT_START.load(Ordering::Acquire),
            dns_backups_now,
        })
    };

    let proxy_step = if plan.clear_proxy {
        let _life = CoreManager::global().lifecycle_lock.lock().await;
        let again = ours.clone();
        let still = AsyncHandler::spawn_blocking(move || read_proxy(&again).0)
            .await
            .ok()
            .flatten();
        if core_running() || still != Some(true) {
            logging!(
                info,
                Type::Setup,
                "Startup: leaving the system proxy (core running {}, still the app's {still:?})",
                core_running()
            );
            None
        } else {
            Some(clear_proxy_step("Startup: core not running, system proxy still pointed at the app").await)
        }
    } else {
        None
    };
    let dns_step = match plan.dns {
        StartupDns::Nothing => None,
        StartupDns::AlreadyHandled => {
            logging!(
                info,
                Type::Setup,
                "A DNS backup from the last run was found at startup; handled while starting the core"
            );
            None
        }
        StartupDns::Restore => {
            restore_dns(
                "Startup: core not running, DNS the app changed is still in place",
                dns::DNS_SCRIPT_TIMEOUT + Duration::from_secs(1),
                true,
            )
            .await
        }
    };
    if proxy_step == Some(RestoreStep::Done) || dns_step == Some(RestoreStep::Done) {
        logging!(
            warn,
            Type::Setup,
            "Restored what the last run left behind: proxy {proxy_step:?}, dns {dns_step:?}"
        );
    }
    if let Some(fix) = startup_followup(proxy_step, dns_step) {
        logging!(
            warn,
            Type::Setup,
            "Restoring what the last run left needs admin ({fix:?}); offering 'Fix' in the app instead of prompting"
        );
        *PENDING.lock() = Some(fix);
        notify_if_no_window(fix);
    }
    remember_borrowed_port(keep_borrowed(plan.clear_proxy, proxy_step));
}

/// 没有可见窗口（静默启动）时发一条系统通知；通知本身不起认证。文案照 App 的语言（crates/clash-verge-i18n 的
/// locales/moonsage.*.yml），写明没改回的是哪一半。
fn notify_if_no_window(fix: Fix) {
    use crate::utils::window_manager::WindowManager;
    use clash_verge_i18n::t;
    use tauri_plugin_notification::NotificationExt as _;
    let visible = WindowManager::get_main_window().is_some_and(|w| w.is_visible().unwrap_or(false));
    if visible {
        return;
    }
    let body = match (fix.proxy, fix.dns) {
        (true, true) => t!("moonsage.leftover.notify.both"),
        (true, false) => t!("moonsage.leftover.notify.proxy"),
        _ => t!("moonsage.leftover.notify.dns"),
    };
    let _ = crate::core::handle::Handle::app_handle()
        .notification()
        .builder()
        .title(t!("moonsage.leftover.notify.title"))
        .body(body)
        .show();
}

/// 「修复」的结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixOutcome {
    /// 要改的都改回了（或已经没有要改的）
    Fixed,
    /// 改回了一半，另一半还在（FixReport 里写哪一半）
    Partial,
    /// 认证跑完了，要改的一样都没改回
    NotFixed,
    /// root 那段有一步写失败（退 4），要改的一样都没改回
    WriteFailed,
    /// 认证框点了取消（还能再点）
    Cancelled,
    /// 起认证之前看到自己的内核或 Clash Verge 在跑：不用修，没弹框
    NotNeeded,
    /// 认证点完的时候 root 那段看到有内核在跑，什么都没改
    Skipped,
    /// 拼不出 root 那段（服务名、备份内容核不过）：自动改不了，请用户到系统设置里手动改（left 写是哪几半）
    Manual,
}

/// 「修复」报给界面的：结果，加上这次改回了哪几半、还剩哪几半（Z8j，复审：只改了一半时照实说）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FixReport {
    pub outcome: FixOutcome,
    pub fixed: Fix,
    pub left: Fix,
}

impl FixReport {
    const fn plain(outcome: FixOutcome, left: Fix) -> Self {
        Self {
            outcome,
            fixed: Fix {
                proxy: false,
                dns: false,
            },
            left,
        }
    }
}

/// 认证跑完（root 那段退 0 或 4）以后，照以当前用户重读的现状定结果：asked 是要改的几半，still 是重读时还在的几半，
/// others 是不归 App 管了的几半（代理还指着候选口、可口上有别的程序在听：root 照规矩没动，不算「改回了」也不算「还剩」）。
pub const fn fix_report(asked: Fix, still: Fix, others: Fix, write_failed: bool) -> FixReport {
    let left = Fix {
        proxy: asked.proxy && still.proxy,
        dns: asked.dns && still.dns,
    };
    let fixed = Fix {
        proxy: asked.proxy && !still.proxy && !others.proxy,
        dns: asked.dns && !still.dns && !others.dns,
    };
    let outcome = match (fixed.any(), left.any()) {
        (_, false) => FixOutcome::Fixed,
        (true, true) => FixOutcome::Partial,
        (false, true) if write_failed => FixOutcome::WriteFailed,
        (false, true) => FixOutcome::NotFixed,
    };
    FixReport { outcome, fixed, left }
}

/// 拼不出 root 那段时：还剩的报「请手动改」，没剩的照原样报（复审低 4）。
pub const fn manual_if_left(report: FixReport) -> FixReport {
    if report.left.any() {
        FixReport {
            outcome: FixOutcome::Manual,
            ..report
        }
    } else {
        report
    }
}

/// 起认证之前先核（复审低 2）：自己的内核或 Clash Verge 在跑，代理、DNS 都由它管，不用修。
pub const fn fix_not_needed(core_running: bool, clash_verge_running: bool) -> bool {
    core_running || clash_verge_running
}

/// 「修复」按钮：先核内核和 Clash Verge，再照现状重拼计划，起认证并等它；跑完以当前用户重读现状报结果。
pub async fn fix_pending() -> Result<FixReport, String> {
    if FIXING.swap(true, Ordering::AcqRel) {
        return Err(Text::plain("moonsage.exitFallback.busy").render());
    }
    let _reset = FixingGuard;
    fix_pending_inner().await
}

/// 「修复」以后重读的代理：(还剩、不归 App 管了)。读不成一律照「还剩」算（复审低 3）；指着候选口但口上有别的程序在听的，
/// 不归 App 管（root 照规矩没动它）。leftover、points 见 read_proxy。
pub const fn proxy_after_fix(leftover: Option<bool>, points: Option<bool>) -> (bool, bool) {
    match (leftover, points) {
        (Some(false), Some(true)) => (false, true),
        (Some(false), _) => (false, false),
        _ => (true, false),
    }
}

/// 认证跑完以后还剩哪几半（第一个）、哪几半不归 App 管了（第二个）：代理照 proxy_after_fix；DNS 先以当前用户再跑一次
/// unset_dns.sh（root 不碰备份：DNS 已经不是占位值它会删掉备份，还是占位值它改不回、备份留着），再看还有没有备份。
async fn still_left(asked: Fix, ours: Ours) -> (Fix, Fix) {
    use crate::process::AsyncHandler;
    let (proxy, busy) = if asked.proxy {
        match AsyncHandler::spawn_blocking(move || read_proxy(&ours)).await {
            Ok((leftover, points)) => proxy_after_fix(leftover, points),
            Err(_) => (true, false),
        }
    } else {
        (false, false)
    };
    let dns = if asked.dns {
        // 不走 restore_dns：测试包「假装要管理员」的开关只管改回那一步，这里是收拾备份
        let limit = crate::utils::resolve::dns::DNS_SCRIPT_TIMEOUT + Duration::from_secs(1);
        let _ = crate::utils::resolve::dns::restore_public_dns_unless_core_running(dns_lock_wait(limit)).await;
        AsyncHandler::spawn_blocking(dns_left_now).await.unwrap_or(true)
    } else {
        false
    };
    (
        Fix { proxy, dns },
        Fix {
            proxy: busy,
            dns: false,
        },
    )
}

async fn fix_pending_inner() -> Result<FixReport, String> {
    let Some(fix) = pending() else {
        return Ok(FixReport::plain(FixOutcome::Fixed, Fix::default()));
    };
    let core_running = core_running();
    let clash_verge_running = crate::process::AsyncHandler::spawn_blocking(super::migrate::clash_verge_running_now)
        .await
        .unwrap_or(false);
    if fix_not_needed(core_running, clash_verge_running) {
        logging!(
            info,
            Type::Window,
            "Fix: a core is running (ours {core_running}, Clash Verge {clash_verge_running}); nothing to restore"
        );
        dismiss();
        return Ok(FixReport::plain(FixOutcome::NotNeeded, Fix::default()));
    }
    let ours = current_ours().await;
    let plan = current_plan(fix.proxy, fix.dns, ours.clone())
        .await
        .ok_or_else(|| Text::plain("moonsage.exitFallback.noServices").render())?;
    let write_failed = match plan_command(&plan) {
        None => {
            // 拼不出 root 那段（复审低 4）：还剩的只能请用户手动改，不再叫他点「修复」
            let (still, others) = still_left(fix, ours).await;
            let report = fix_report(fix, still, others, false);
            logging!(
                warn,
                Type::Window,
                "Fix: no usable admin plan; asking for a manual change ({report:?})"
            );
            dismiss();
            return Ok(manual_if_left(report));
        }
        Some(command) => {
            let child = start_admin(&command, true)
                .map_err(|e| Text::with("moonsage.exitFallback.authStart", "error", e.to_string()).render())?;
            let result = crate::process::AsyncHandler::spawn_blocking(move || wait_admin(child))
                .await
                .map_err(|e| e.to_string())?;
            logging!(info, Type::Window, "Fix: admin restore finished: {result:?}");
            match result {
                AdminResult::Done(_) => false,
                AdminResult::WriteFailed => true,
                AdminResult::Cancelled => return Ok(FixReport::plain(FixOutcome::Cancelled, fix)),
                AdminResult::Skipped => {
                    dismiss();
                    return Ok(FixReport::plain(FixOutcome::Skipped, Fix::default()));
                }
                AdminResult::Failed(e) => {
                    return Err(Text::with("moonsage.exitFallback.authFailed", "error", e).render());
                }
            }
        }
    };
    let (still, others) = still_left(fix, ours).await;
    let report = fix_report(fix, still, others, write_failed);
    logging!(info, Type::Window, "Fix: {report:?}");
    *PENDING.lock() = report.left.any().then_some(report.left);
    Ok(report)
}

#[cfg(test)]
#[path = "exit_fallback_tests.rs"]
mod tests;
