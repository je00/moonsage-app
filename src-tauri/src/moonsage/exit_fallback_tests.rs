// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11（Z8i，Z8j 补）。exit_fallback.rs 的单元题：root 那段真交给 sh 跑（工具换成假的）、AppleScript 那句
// 真交给 osacompile 编、启动收尾和起认证的编排、正式构建里没有测试开关的字样（Z8i 审查「测试」一节）；
// 读备份、问 scutil、拼计划换成假的 scutil 和临时目录（Z8j）。

#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use crate::feat::RestoreStep::{Done, Failed, NeedsAdmin};
use crate::moonsage::tray_text::tests::render_in;
use std::path::PathBuf;

const PLACEHOLDER: &str = "114.114.114.114";
/// 假的网络服务 ID（8-4-4-4-12 位十六进制）。拼出来而不写成一整串：仓库的密钥扫描把 UUID 形状的字样当密钥
fn service_id() -> String {
    ["0000AAAA", "1111", "2222", "3333", "444455556666"].join("-")
}
/// 名字里带 "、\、$()、反引号：都在单引号里，到 networksetup 时要一字不差，而且不能被执行
const TRICKY: &str = "Wi-Fi \"x\" \\y $(touch pwned) `touch pwned2`";

struct Fake {
    dir: PathBuf,
}

impl Fake {
    /// 一套假工具：networksetup 记下每次的参数、按场景文件回 -get*（三种代理各回各的文件）；pgrep 照文件里的退出码；
    /// nc 照 nc-rc-<口>（没有就 nc-rc）的退出码；logger 记下每行。
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("moonsage-restore-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let d = dir.display();
        Self::script(
            &dir,
            "networksetup",
            &format!(
                "#!/bin/sh\nD='{d}'\nprintf '%s\\037' \"$@\" >> \"$D/calls\"; printf '\\n' >> \"$D/calls\"\n\
                 case \"$1\" in\n\
                 -getwebproxy) cat \"$D/proxy-web\" ;;\n\
                 -getsecurewebproxy) cat \"$D/proxy-secure\" ;;\n\
                 -getsocksfirewallproxy) cat \"$D/proxy-socks\" ;;\n\
                 -getautoproxyurl) cat \"$D/pac\" ;;\n\
                 -getdnsservers) cat \"$D/dns\" ;;\n\
                 esac\nexit 0\n"
            ),
        );
        Self::script(
            &dir,
            "pgrep",
            &format!("#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{d}/pgrep-args'\nexit $(cat '{d}/pgrep-rc')\n"),
        );
        // 参数是 -z -G 1 127.0.0.1 <口>
        Self::script(
            &dir,
            "nc",
            &format!("#!/bin/sh\nexit $(cat '{d}/nc-rc-'\"$5\" 2>/dev/null || cat '{d}/nc-rc')\n"),
        );
        Self::script(
            &dir,
            "logger",
            &format!("#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{d}/log'\n"),
        );
        let fake = Self { dir };
        fake.set("pgrep-rc", "1");
        fake.set("nc-rc", "1");
        fake.set(
            "proxy",
            "Enabled: Yes\nServer: 127.0.0.1\nPort: 7897\nAuthenticated Proxy Enabled: 0\n",
        );
        fake.set("pac", "URL: http://127.0.0.1:33331/commands/pac\nEnabled: Yes\n");
        fake.set("dns", &format!("{PLACEHOLDER}\n"));
        fake
    }

    fn script(dir: &Path, name: &str, body: &str) {
        use std::os::unix::fs::PermissionsExt as _;
        let p = dir.join(name);
        std::fs::write(&p, body).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// 「proxy」三种代理一起设（另留一份 proxy 给自己写假 networksetup 的题）。
    fn set(&self, file: &str, content: &str) {
        if file == "proxy" {
            for f in ["proxy-web", "proxy-secure", "proxy-socks"] {
                std::fs::write(self.dir.join(f), content).unwrap();
            }
        }
        std::fs::write(self.dir.join(file), content).unwrap();
    }

    fn tools(&self) -> Tools {
        Tools {
            networksetup: self.dir.join("networksetup").display().to_string(),
            pgrep: self.dir.join("pgrep").display().to_string(),
            logger: self.dir.join("logger").display().to_string(),
            grep: "/usr/bin/grep".into(),
            nc: self.dir.join("nc").display().to_string(),
        }
    }

    /// 跑最外层那串（env -i … /bin/sh -c '…'），回（退出码、logger 收到的几行、每次调 networksetup 的参数）。
    fn run(&self, plan: &RootPlan) -> (i32, String, Vec<Vec<String>>) {
        let inner = root_script(plan, PLACEHOLDER, &self.tools()).expect("plan should be accepted");
        let out = Command::new("/bin/sh")
            .arg("-c")
            .arg(root_command(&inner))
            .current_dir(&self.dir)
            .output()
            .unwrap();
        let calls = std::fs::read_to_string(self.dir.join("calls"))
            .unwrap_or_default()
            .lines()
            .map(|l| l.split('\u{1f}').filter(|a| !a.is_empty()).map(str::to_owned).collect())
            .collect();
        assert!(
            out.stdout.is_empty(),
            "root 那段不往标准输出写：{}",
            String::from_utf8_lossy(&out.stdout)
        );
        let log = std::fs::read_to_string(self.dir.join("log")).unwrap_or_default();
        (out.status.code().unwrap_or(-1), log, calls)
    }

    fn sets(calls: &[Vec<String>]) -> Vec<Vec<String>> {
        calls.iter().filter(|c| c[0].starts_with("-set")).cloned().collect()
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// 测试里当「本机网卡上的 IP」用的地址
fn lan() -> IpAddr {
    "192.168.1.5".parse().unwrap()
}

fn args(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| (*s).to_owned()).collect()
}

fn full_plan(service: &str) -> RootPlan {
    plan_with(service, Ours::new(None, &[], &[7897], &[33331]))
}

fn plan_with(service: &str, ours: Ours) -> RootPlan {
    RootPlan {
        proxy: Some(ProxyCheck {
            service: service.into(),
            ours,
        }),
        dns: vec![DnsBackup {
            service: service.into(),
            servers: vec!["1.1.1.1".into(), "fe80::1%en0".into()],
        }],
    }
}

#[test]
fn root_script_turns_off_only_the_apps_proxy_and_restores_dns() {
    let fake = Fake::new("full");
    let (code, out, calls) = fake.run(&full_plan("Ethernet"));
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("moonsage-restore: done rc=0"), "{out}");
    assert!(
        out.contains("-t moonsage-restore moonsage-restore: dns restored on Ethernet"),
        "{out}"
    );
    assert_eq!(
        Fake::sets(&calls),
        vec![
            args(&["-setwebproxystate", "Ethernet", "off"]),
            args(&["-setsecurewebproxystate", "Ethernet", "off"]),
            args(&["-setsocksfirewallproxystate", "Ethernet", "off"]),
            args(&["-setautoproxystate", "Ethernet", "off"]),
            args(&["-setdnsservers", "Ethernet", "1.1.1.1", "fe80::1%en0"]),
        ]
    );
}

// 不是 App 设的（别的地址、别的口、别人的 PAC、关着的）都不动（审查中 2）。
// 一题只放一处不同、别的都照 App 的写：哪一处的整行比对（-x）被人去掉，那一处的题就红（Z8j，复审）。
const OURS_PROXY: &str = "Enabled: Yes\nServer: 127.0.0.1\nPort: 7897\nAuthenticated Proxy Enabled: 0\n";
const OURS_PAC: &str = "URL: http://127.0.0.1:33331/commands/pac\nEnabled: Yes\n";

#[test]
fn root_script_leaves_someone_elses_proxy_alone() {
    let fake = Fake::new("others");
    let three = || {
        vec![
            args(&["-setwebproxystate", "Ethernet", "off"]),
            args(&["-setsecurewebproxystate", "Ethernet", "off"]),
            args(&["-setsocksfirewallproxystate", "Ethernet", "off"]),
        ]
    };
    let pac_off = || vec![args(&["-setautoproxystate", "Ethernet", "off"])];
    // 代理那三种不是 App 的：只关 PAC
    for proxy in [
        "Enabled: Yes\nServer: 10.0.0.1\nPort: 7897\n",
        "Enabled: Yes\nServer: 127.0.0.10\nPort: 7897\n",
        // 去掉 -F 时「.」成了通配，这一行就对上了（复审低 9）
        "Enabled: Yes\nServer: 127a0a0a1\nPort: 7897\n",
        "Enabled: Yes\nServer: 127.0.0.1.evil\nPort: 7897\n",
        "Enabled: Yes\nServer: localhost2\nPort: 7897\n",
        "Enabled: Yes\nServer: 127.0.0.1\nPort: 8080\n",
        "Enabled: Yes\nServer: 127.0.0.1\nPort: 78970\n",
        "Enabled: Yes\nServer: 127.0.0.1\nPort: 789\n",
        "Enabled: No\nServer: 127.0.0.1\nPort: 7897\n",
        "Enabled: Yes!\nServer: 127.0.0.1\nPort: 7897\n",
    ] {
        fake.set("proxy", proxy);
        fake.set("pac", OURS_PAC);
        fake.set("dns", "1.1.1.1\n");
        let _ = std::fs::remove_file(fake.dir.join("calls"));
        let (code, out, calls) = fake.run(&full_plan("Ethernet"));
        assert_eq!(code, 0, "{out}");
        assert_eq!(Fake::sets(&calls), pac_off(), "{proxy:?}");
    }
    // PAC 不是 App 的：只关代理那三种
    for pac in [
        "URL: http://wpad.corp/wpad.dat\nEnabled: Yes\n",
        "URL: http://127.0.0.1:9999/commands/pac\nEnabled: Yes\n",
        "URL: http://127.0.0.1:3333/commands/pac\nEnabled: Yes\n",
        "URL: http://127.0.0.1:333310/commands/pac\nEnabled: Yes\n",
        "URL: http://127.0.0.1:33331/commands/pac?x=1\nEnabled: Yes\n",
        "URL: http://127.0.0.1:33331/commands/pac2\nEnabled: Yes\n",
        "URL: https://127.0.0.1:33331/commands/pac\nEnabled: Yes\n",
        "URL: http://127.0.0.10:33331/commands/pac\nEnabled: Yes\n",
        "URL: http://127a0a0a1:33331/commands/pac\nEnabled: Yes\n",
        "URL: http://127.0.0.1:33331/commands/pac\nEnabled: No\n",
        "URL: http://127.0.0.1:33331/commands/pac\nEnabled: Yes!\n",
    ] {
        fake.set("proxy", OURS_PROXY);
        fake.set("pac", pac);
        fake.set("dns", "1.1.1.1\n");
        let _ = std::fs::remove_file(fake.dir.join("calls"));
        let (code, out, calls) = fake.run(&full_plan("Ethernet"));
        assert_eq!(code, 0, "{out}");
        assert_eq!(Fake::sets(&calls), three(), "{pac:?}");
    }
}

// 三种代理各核各的：只有 https 那种指着 App，就只关它（Z8j，复审：假 networksetup 三种回不同的内容）
#[test]
fn root_script_checks_each_proxy_kind_on_its_own() {
    for (kind, set) in [
        ("proxy-web", "-setwebproxystate"),
        ("proxy-secure", "-setsecurewebproxystate"),
        ("proxy-socks", "-setsocksfirewallproxystate"),
    ] {
        let fake = Fake::new(&format!("kinds-{kind}"));
        fake.set("proxy", "Enabled: Yes\nServer: 10.0.0.1\nPort: 3128\n");
        fake.set(kind, OURS_PROXY);
        fake.set("pac", "URL: http://wpad.corp/wpad.dat\nEnabled: Yes\n");
        fake.set("dns", "1.1.1.1\n");
        let (code, out, calls) = fake.run(&full_plan("Ethernet"));
        assert_eq!(code, 0, "{out}");
        assert_eq!(Fake::sets(&calls), vec![args(&[set, "Ethernet", "off"])], "{kind}");
    }
}

// 认得出上次留下的：设置里的 proxy_host、上次的 PAC 口、设置里的 mixed 口（这次临时借了别的口）（Z8j，复审）
#[test]
fn root_script_recognizes_what_the_last_run_left() {
    let fake = Fake::new("last-run");
    let ours = Ours::new(Some("192.168.1.5"), &[lan()], &[7898, 7897], &[40001, 33331]);
    fake.set("proxy", "Enabled: Yes\nServer: 192.168.1.5\nPort: 7897\n");
    fake.set("pac", "URL: http://192.168.1.5:33331/commands/pac\nEnabled: Yes\n");
    fake.set("dns", "1.1.1.1\n");
    let (code, out, calls) = fake.run(&plan_with("Ethernet", ours));
    assert_eq!(code, 0, "{out}");
    assert_eq!(Fake::sets(&calls).len(), 4, "{calls:?}");
    // 不认设置以外的地址
    let fake = Fake::new("last-run-other-host");
    fake.set("proxy", "Enabled: Yes\nServer: 192.168.1.6\nPort: 7897\n");
    fake.set("pac", "URL: http://192.168.1.6:33331/commands/pac\nEnabled: Yes\n");
    fake.set("dns", "1.1.1.1\n");
    let (_, _, calls) = fake.run(&plan_with(
        "Ethernet",
        Ours::new(Some("192.168.1.5"), &[lan()], &[7897], &[33331]),
    ));
    assert!(Fake::sets(&calls).is_empty(), "{calls:?}");
}

// 有人在听的口不算 App 的、别的口照关；有一个口有人在听就不碰 PAC（Z8j：候选口变成几个以后，按代理实际指着的口核）
#[test]
fn root_script_probes_the_port_the_proxy_points_at() {
    let ours = || Ours::new(None, &[], &[7898, 7897], &[33331]);
    // 7897 有人在听（别的代理工具占着），代理指着 7897：不关；PAC 也不关
    let fake = Fake::new("busy-pointed");
    fake.set("nc-rc-7897", "0");
    let (code, out, calls) = fake.run(&plan_with("Ethernet", ours()));
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("proxy left: port 7897 is in use"), "{out}");
    assert!(!out.contains("port 7898 is in use"), "{out}");
    assert_eq!(
        Fake::sets(&calls),
        vec![args(&["-setdnsservers", "Ethernet", "1.1.1.1", "fe80::1%en0"])]
    );
    // 代理指着没人听的 7898：关；PAC 照样不碰（7897 有人在听）
    let fake = Fake::new("busy-other");
    fake.set("nc-rc-7897", "0");
    fake.set("proxy", "Enabled: Yes\nServer: 127.0.0.1\nPort: 7898\n");
    let (code, out, calls) = fake.run(&plan_with("Ethernet", ours()));
    assert_eq!(code, 0, "{out}");
    let sets = Fake::sets(&calls);
    assert_eq!(sets.len(), 4, "{sets:?}");
    assert!(sets.iter().all(|c| c[0] != "-setautoproxystate"), "{sets:?}");
}

// 地址、口核不过的整个不拼（root 那段只放核过的字面量）
#[test]
fn root_script_refuses_unchecked_addresses() {
    let tools = Tools::default();
    let mut bad_host = Ours::new(None, &[], &[7897], &[33331]);
    bad_host.hosts.push("x' -e 'y".into());
    let mut zero = Ours::new(None, &[], &[7897], &[33331]);
    zero.ports.push(0);
    let no_port = Ours::new(None, &[], &[], &[33331]);
    for ours in [bad_host, zero, no_port] {
        assert!(
            root_script(&plan_with("Ethernet", ours.clone()), PLACEHOLDER, &tools).is_none(),
            "{ours:?}"
        );
    }
}

// 只有 DNS 那一半要管理员：root 那段连问都不问代理
#[test]
fn root_script_with_only_dns_never_touches_the_proxy() {
    let fake = Fake::new("dns-only");
    let mut plan = full_plan("Ethernet");
    plan.proxy = None;
    let (code, _, calls) = fake.run(&plan);
    assert_eq!(code, 0);
    assert!(calls.iter().all(|c| c[0].ends_with("dnsservers")), "{calls:?}");
    assert_eq!(
        Fake::sets(&calls),
        vec![args(&["-setdnsservers", "Ethernet", "1.1.1.1", "fe80::1%en0"])]
    );
}

// 认证点得晚、内核又起来了：什么都不做
#[test]
fn root_script_does_nothing_while_a_core_runs() {
    let fake = Fake::new("core-running");
    fake.set("pgrep-rc", "0");
    let (code, out, calls) = fake.run(&full_plan("Ethernet"));
    assert_eq!(code, 3, "{out}");
    assert!(out.contains("skipped"), "{out}");
    assert!(calls.is_empty(), "{calls:?}");
    // 按名字前缀认（alpha 版内核叫 verge-mihomo-alpha），不带 -x
    let args = std::fs::read_to_string(fake.dir.join("pgrep-args")).unwrap();
    assert_eq!(args.trim(), "^verge-mihomo");
}

// 读输出的那头早就关了（退出时 App 不等它）：echo 不能把 root 那段杀掉，后面几步照做
#[test]
fn root_script_survives_a_closed_stdout() {
    let fake = Fake::new("sigpipe");
    // pgrep 慢一点，保证读的那头先关
    Fake::script(
        &fake.dir,
        "pgrep",
        &format!("#!/bin/sh\nsleep 0.3\nexit $(cat '{}/pgrep-rc')\n", fake.dir.display()),
    );
    let inner = root_script(&full_plan("Ethernet"), PLACEHOLDER, &fake.tools()).unwrap();
    let mut child = Command::new("/bin/sh")
        .arg("-c")
        .arg(root_command(&inner))
        .current_dir(&fake.dir)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let status = child.wait().unwrap();
    let calls = std::fs::read_to_string(fake.dir.join("calls")).unwrap_or_default();
    let sets = calls.lines().filter(|l| l.starts_with("-set")).count();
    assert_eq!((status.code(), sets), (Some(0), 5), "{calls}");
}

// mixed 口上有人在听（内核或别的程序）：代理一项都不关，DNS 照改（复审低 1）
#[test]
fn root_script_keeps_the_proxy_while_the_port_is_in_use() {
    let fake = Fake::new("port-in-use");
    fake.set("nc-rc", "0");
    let (code, out, calls) = fake.run(&full_plan("Ethernet"));
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("proxy left: port 7897 is in use"), "{out}");
    // 口有人在听就不再问代理那三种；PAC 也不问
    assert!(
        calls
            .iter()
            .all(|c| c[0].ends_with("dnsservers") || c[0].ends_with("proxy")),
        "{calls:?}"
    );
    assert_eq!(Fake::sets(&calls).len(), 1);
}

// root 那段跳过（退 3）：sudo -n 直接是退出码，osascript 写在错误末尾
#[test]
fn skipped_is_read_from_both_paths() {
    assert!(is_skipped(Some(3), ""));
    assert!(is_skipped(
        Some(1),
        "0:120: execution error: The command exited with a non-zero status. (3)\n"
    ));
    assert!(!is_skipped(
        Some(1),
        "0:120: execution error: The command exited with a non-zero status. (4)"
    ));
    assert!(!is_skipped(Some(1), "0:120: execution error: User canceled. (-128)"));
    assert!(!is_skipped(Some(4), ""));
}

// 认证跑完的结果：退 3 跳过、退 4 写失败（两条路都认），取消照 privileged 的认法（Z8j，复审：rc=4 给一句中文）
#[test]
fn admin_results_are_read_from_both_paths() {
    let osa = |n: i32| format!("0:120: execution error: The command exited with a non-zero status. ({n})\n");
    assert_eq!(admin_result(false, Some(3), "", ""), AdminResult::Skipped);
    assert_eq!(admin_result(false, Some(1), "", &osa(3)), AdminResult::Skipped);
    assert_eq!(admin_result(false, Some(4), "", ""), AdminResult::WriteFailed);
    assert_eq!(admin_result(false, Some(1), "", &osa(4)), AdminResult::WriteFailed);
    assert!(is_write_failed(Some(1), &osa(4)) && !is_write_failed(Some(1), &osa(14)));
    assert_eq!(
        admin_result(false, Some(1), "", "0:120: execution error: User canceled. (-128)"),
        AdminResult::Cancelled
    );
    assert!(matches!(admin_result(true, Some(0), "", ""), AdminResult::Done(_)));
    assert!(matches!(
        admin_result(false, Some(1), "", "0:1: syntax error"),
        AdminResult::Failed(_)
    ));
}

// 「修复」跑完照重读的现状报：改回了哪一半、还剩哪一半（Z8j，复审：只改了一半时照实写）
#[test]
fn fix_report_says_which_half_was_restored() {
    let f = |proxy, dns| Fix { proxy, dns };
    let none = f(false, false);
    let r = fix_report(f(true, true), f(false, false), none, false);
    assert_eq!(
        (r.outcome, r.fixed, r.left),
        (FixOutcome::Fixed, f(true, true), f(false, false))
    );
    let r = fix_report(f(true, true), f(false, true), none, false);
    assert_eq!(
        (r.outcome, r.fixed, r.left),
        (FixOutcome::Partial, f(true, false), f(false, true))
    );
    let r = fix_report(f(true, true), f(true, false), none, true);
    assert_eq!(
        (r.outcome, r.fixed, r.left),
        (FixOutcome::Partial, f(false, true), f(true, false))
    );
    let r = fix_report(f(true, false), f(true, true), none, false);
    assert_eq!(
        (r.outcome, r.fixed, r.left),
        (FixOutcome::NotFixed, f(false, false), f(true, false))
    );
    let r = fix_report(f(false, true), f(true, true), none, true);
    assert_eq!(
        (r.outcome, r.fixed, r.left),
        (FixOutcome::WriteFailed, f(false, false), f(false, true))
    );
    // 没要改的那一半重读时还在也不算（不是这次修的）
    let r = fix_report(f(false, true), f(true, false), none, false);
    assert_eq!(
        (r.outcome, r.fixed, r.left),
        (FixOutcome::Fixed, f(false, true), f(false, false))
    );
    // 代理还指着候选口、口上有别的程序在听：root 没动它，不报「改回了」也不留着待修
    let r = fix_report(f(true, true), f(false, false), f(true, false), false);
    assert_eq!(
        (r.outcome, r.fixed, r.left),
        (FixOutcome::Fixed, f(false, true), f(false, false))
    );
    let r = fix_report(f(true, false), f(false, false), f(true, false), false);
    assert_eq!((r.outcome, r.fixed, r.left), (FixOutcome::Fixed, none, none));
}

// 「修复」半路 panic 也把「正在修复」复位，不然这次运行里就点不动了（Z8j，复审：FIXING 加 drop 守卫）
#[test]
#[allow(clippy::panic)] // 这题要的就是半路 panic（clippy::panic 防的是正式代码里的 panic）
fn fixing_flag_resets_even_after_a_panic() {
    FIXING.store(true, Ordering::Release);
    let r = std::panic::catch_unwind(|| {
        let _reset = FixingGuard;
        panic!("half way");
    });
    assert!(r.is_err());
    assert!(!FIXING.load(Ordering::Acquire));
}

// 「修复」起认证之前：自己的内核或 Clash Verge 在跑就不用修、不弹框（复审低 2）
#[test]
fn fix_is_not_needed_while_a_core_runs() {
    assert!(fix_not_needed(true, false));
    assert!(fix_not_needed(false, true));
    assert!(!fix_not_needed(false, false));
}

// 写失败照实退 4，后面几步照做
#[test]
fn root_script_reports_a_failed_write() {
    let fake = Fake::new("write-fails");
    Fake::script(
        &fake.dir,
        "networksetup",
        &format!(
            "#!/bin/sh\nD='{}'\nprintf '%s\\037' \"$@\" >> \"$D/calls\"; printf '\\n' >> \"$D/calls\"\n\
             case \"$1\" in -get*proxy) cat \"$D/proxy\" ;; -getautoproxyurl) cat \"$D/pac\" ;; -getdnsservers) cat \"$D/dns\" ;; \
             -setwebproxystate) exit 14 ;; esac\nexit 0\n",
            fake.dir.display()
        ),
    );
    let (code, out, calls) = fake.run(&full_plan("Ethernet"));
    assert_eq!(code, 4, "{out}");
    assert_eq!(Fake::sets(&calls).len(), 5);
}

// 名字里的 "、\、$()、反引号一字不差到 networksetup，也没有被执行
#[test]
fn root_script_passes_tricky_names_verbatim() {
    let fake = Fake::new("tricky");
    let (code, out, calls) = fake.run(&full_plan(TRICKY));
    assert_eq!(code, 0, "{out}");
    assert!(Fake::sets(&calls).iter().all(|c| c[1] == TRICKY), "{calls:?}");
    assert_eq!(Fake::sets(&calls).len(), 5);
    assert!(!fake.dir.join("pwned").exists() && !fake.dir.join("pwned2").exists());
}

// 单引号、换行这些放不进单引号的：整个不拼
#[test]
fn root_script_refuses_names_it_cannot_quote() {
    let tools = Tools::default();
    for bad in ["O'Neil Wi-Fi", "Wi-Fi\nrm -rf /", "Wi-Fi\t1", ""] {
        assert!(root_script(&full_plan(bad), PLACEHOLDER, &tools).is_none(), "{bad:?}");
    }
    let mut plan = full_plan("Ethernet");
    plan.dns[0].servers = vec!["1.1.1.1; rm -rf /".into()];
    assert!(root_script(&plan, PLACEHOLDER, &tools).is_none());
    assert!(root_script(&full_plan("Ethernet"), "1.1.1.1;", &tools).is_none());
    assert!(root_script(&RootPlan::default(), PLACEHOLDER, &tools).is_none());
}

// 两层转义拼出来的那句，osacompile 编得过（只编不跑，不会弹框）
#[test]
fn osascript_line_compiles() {
    let fake = Fake::new("osacompile");
    for service in ["Ethernet", TRICKY] {
        let inner = root_script(&full_plan(service), PLACEHOLDER, &Tools::default()).unwrap();
        let line = osascript_line(&root_command(&inner));
        // 认证框那句照 App 的语言翻，测试不碰全进程的语言：中英哪份都算（别的语言回英文）
        assert!(
            ["zh", "en"]
                .iter()
                .any(|lang| line.contains(&format!("with prompt \"{}\"", render_in(lang, &PROMPT)))),
            "{line}"
        );
        let out = Command::new("/usr/bin/osacompile")
            .args(["-o"])
            .arg(fake.dir.join("t.scpt"))
            .args(["-e", &line])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{service}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

// AppleScript 那层转义回得来：return 那个字面量，osascript 打出来的就是原文（不带管理员，不会弹框）
#[test]
fn applescript_string_round_trips() {
    for s in [TRICKY, "a\\\"b", "MoonSage 要把系统代理和 DNS 改回去", "x'\\''y"] {
        let out = Command::new("/usr/bin/osascript")
            .args(["-e", &format!("return {}", applescript_string(s))])
            .output()
            .unwrap();
        assert!(out.status.success());
        assert_eq!(String::from_utf8_lossy(&out.stdout), format!("{s}\n"));
    }
}

#[test]
fn backups_and_names_are_checked() {
    assert!(is_service_id(&service_id()));
    assert!(!is_service_id("../../etc"));
    assert!(!is_service_id(&format!("{}\n", &service_id()[..35])));
    assert_eq!(parse_backup("empty\n", PLACEHOLDER), Some(vec![]));
    assert_eq!(parse_backup(&format!("{PLACEHOLDER}\n"), PLACEHOLDER), Some(vec![]));
    assert_eq!(
        parse_backup("192.168.1.1\nfe80::1%en0\n", PLACEHOLDER),
        Some(vec!["192.168.1.1".into(), "fe80::1%en0".into()])
    );
    for bad in [
        "",
        "1.1.1.1; rm -rf /",
        "1.1.1.1\n$(x)",
        "fe80::1%en0;x",
        "empty\n1.1.1.1",
    ] {
        assert_eq!(parse_backup(bad, PLACEHOLDER), None, "{bad:?}");
    }
    assert!(safe_name("Thunderbolt Bridge"));
    assert!(!safe_name("a'b") && !safe_name("a\u{7}") && !safe_name(""));
}

#[test]
fn leftover_is_only_a_proxy_pointing_at_the_app() {
    use sysproxy::{Autoproxy, Sysproxy};
    let sys = |enable, host: &str, port| Sysproxy {
        enable,
        host: host.to_owned(),
        port,
        bypass: String::new(),
    };
    let pac = |enable, url: &str| Autoproxy {
        enable,
        url: url.to_owned(),
    };
    let ours = Ours::new(None, &[], &[7897], &[33331]);
    let idle = |_: u16| false;
    assert!(leftover_proxy(Some(&sys(true, "127.0.0.1", 7897)), None, &ours, idle));
    assert!(leftover_proxy(Some(&sys(true, "localhost", 7897)), None, &ours, idle));
    assert!(leftover_proxy(
        None,
        Some(&pac(true, "http://127.0.0.1:33331/commands/pac")),
        &ours,
        idle
    ));
    // PAC 要核端口（审查低 1）；关着的、别的口、别的机器、别人的 PAC、相似值都不算
    for p in [
        "http://127.0.0.1:9999/commands/pac",
        "http://127.0.0.1:33331/commands/pac?x=1",
        "http://127.0.0.10:33331/commands/pac",
        "http://wpad.corp/wpad.dat",
    ] {
        assert!(!leftover_proxy(None, Some(&pac(true, p)), &ours, idle), "{p}");
    }
    assert!(!leftover_proxy(
        None,
        Some(&pac(false, "http://127.0.0.1:33331/commands/pac")),
        &ours,
        idle
    ));
    for (enable, host, port) in [
        (false, "127.0.0.1", 7897),
        (true, "127.0.0.1", 8080),
        (true, "127.0.0.1", 7898),
        (true, "10.0.0.1", 7897),
        (true, "127.0.0.10", 7897),
    ] {
        assert!(
            !leftover_proxy(Some(&sys(enable, host, port)), None, &ours, idle),
            "{enable} {host}:{port}"
        );
    }
    assert!(!leftover_proxy(None, None, &ours, idle));
}

// 上次留下的也认（Z8j，复审）：设置里的 proxy_host、设置里的 mixed 口（这次临时借了别的口）、上次运行的 PAC 口
#[test]
fn leftover_from_the_last_run_is_recognized() {
    use sysproxy::{Autoproxy, Sysproxy};
    let ours = Ours::new(Some("192.168.1.5"), &[lan()], &[7898, 7897], &[40001, 33331]);
    let idle = |_: u16| false;
    let sys = |host: &str, port| Sysproxy {
        enable: true,
        host: host.to_owned(),
        port,
        bypass: String::new(),
    };
    let pac = |url: &str| Autoproxy {
        enable: true,
        url: url.to_owned(),
    };
    assert!(leftover_proxy(Some(&sys("192.168.1.5", 7897)), None, &ours, idle));
    assert!(leftover_proxy(Some(&sys("127.0.0.1", 7898)), None, &ours, idle));
    assert!(leftover_proxy(
        None,
        Some(&pac("http://192.168.1.5:33331/commands/pac")),
        &ours,
        idle
    ));
    assert!(leftover_proxy(
        None,
        Some(&pac("http://127.0.0.1:40001/commands/pac")),
        &ours,
        idle
    ));
    assert!(!leftover_proxy(Some(&sys("192.168.1.6", 7897)), None, &ours, idle));
    // 核不过的 proxy_host（引号、空格、斜杠）不算进来
    for bad in ["x' y", "a b", "a/b", ""] {
        let o = Ours::new(Some(bad), &[], &[7897], &[33331]);
        assert_eq!(o.hosts, vec!["127.0.0.1".to_owned(), "localhost".to_owned()], "{bad:?}");
    }
    // 口 0 和重复的去掉
    assert_eq!(Ours::new(None, &[], &[7897, 0, 7897], &[0]).ports, vec![7897]);
    assert!(Ours::new(None, &[], &[7897], &[0]).pac_ports.is_empty());
}

// 有人在听的口不算：只探代理实际指着的那个口；PAC 是候选口哪个有人在听都不碰（Z8j）
#[test]
fn leftover_skips_a_port_someone_listens_on() {
    use sysproxy::{Autoproxy, Sysproxy};
    let ours = Ours::new(None, &[], &[7898, 7897], &[33331]);
    let busy_7897 = |p: u16| p == 7897;
    let sys = |port| Sysproxy {
        enable: true,
        host: "127.0.0.1".into(),
        port,
        bypass: String::new(),
    };
    let pac = Autoproxy {
        enable: true,
        url: "http://127.0.0.1:33331/commands/pac".into(),
    };
    assert!(!leftover_proxy(Some(&sys(7897)), None, &ours, busy_7897));
    assert!(leftover_proxy(Some(&sys(7898)), None, &ours, busy_7897));
    assert!(!leftover_proxy(None, Some(&pac), &ours, busy_7897));
    assert!(leftover_proxy(None, Some(&pac), &ours, |_| false));
}

fn facts() -> StartupFacts {
    StartupFacts {
        proxy_leftover: true,
        dns_left_at_start: true,
        dns_backups_now: true,
        ..StartupFacts::default()
    }
}

#[test]
fn startup_plan_leaves_running_cores_alone() {
    let both = StartupPlan {
        clear_proxy: true,
        dns: StartupDns::Restore,
    };
    assert_eq!(startup_plan(&facts()), both);
    assert_eq!(
        startup_plan(&StartupFacts {
            core_running: true,
            ..facts()
        }),
        StartupPlan::default()
    );
    // 代理不是 App 留下的（或口上有人在听）：不关代理，DNS 照改
    assert_eq!(
        startup_plan(&StartupFacts {
            proxy_leftover: false,
            ..facts()
        }),
        StartupPlan {
            clear_proxy: false,
            dns: StartupDns::Restore
        }
    );
    // 起来时没有备份：这次的内核自己设的不算；已经被起内核那一路处理掉了：只记一句
    assert_eq!(
        startup_plan(&StartupFacts {
            dns_left_at_start: false,
            ..facts()
        })
        .dns,
        StartupDns::Nothing
    );
    assert_eq!(
        startup_plan(&StartupFacts {
            dns_backups_now: false,
            ..facts()
        })
        .dns,
        StartupDns::AlreadyHandled
    );
}

// 启动收尾两把锁里只判断；关代理只拿 lifecycle_lock、锁里再读一次系统代理再核内核；DNS 在 DNS 锁里核（Z8j，复审低 2）
#[test]
fn startup_acts_only_after_releasing_the_locks() {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/moonsage/exit_fallback.rs")).unwrap();
    let start = src.find("pub async fn clear_startup_leftovers").unwrap();
    let body = &src[start..start + src[start..].find("\n}\n").unwrap()];
    let block = |from: &str| {
        let at = body.find(from).unwrap();
        &body[at..at + body[at..].find("\n    };\n").unwrap()]
    };
    let judged = block("let plan = {");
    assert!(judged.contains("lock_config_write") && judged.contains("lifecycle_lock"));
    for slow in [
        "clear_proxy_step",
        "restore_dns",
        "spawn_blocking",
        "current_ours",
        "read_proxy",
    ] {
        assert!(!judged.contains(slow), "{slow} runs while holding both locks");
    }
    let proxy = block("let proxy_step = ");
    assert!(proxy.contains("lifecycle_lock") && !proxy.contains("lock_config_write"));
    let acted = proxy.find("clear_proxy_step(").unwrap();
    let before = &proxy[..acted];
    let locked_at = before.find("lifecycle_lock").unwrap();
    assert!(before[locked_at..].contains("read_proxy(") && before[locked_at..].contains("core_running()"));
    // DNS：restore_dns 的最后一个参数（unless_core_running）恰好是 true
    let call = &body[body.find("restore_dns(").unwrap() + "restore_dns(".len()..];
    // 这个调用到哪结束：按括号层数数，参数里还有 from_secs(1) 这种
    let mut depth = 0;
    let end = call
        .char_indices()
        .find(|&(_, c)| {
            match c {
                '(' => depth += 1,
                ')' if depth == 0 => return true,
                ')' => depth -= 1,
                _ => {}
            }
            false
        })
        .unwrap()
        .0;
    let last = call[..end]
        .trim()
        .trim_end_matches(',')
        .rsplit(',')
        .next()
        .unwrap()
        .trim();
    assert_eq!(last, "true", "{}", &call[..end]);
}

// proxy_host 只有本机地址才算 App 的（复审低 1）：localhost、回环、0.0.0.0 / ::、本机网卡上的 IP；别的机器、主机名不算
#[test]
fn proxy_host_counts_only_when_local() {
    let ips = [lan()];
    for h in [
        "localhost",
        "LOCALHOST",
        "127.0.0.1",
        "127.0.0.2",
        "::1",
        "0.0.0.0",
        "::",
        "192.168.1.5",
    ] {
        assert!(local_host(h, &ips), "{h}");
        assert!(
            Ours::new(Some(h), &ips, &[7897], &[]).hosts.iter().any(|x| x == h),
            "{h}"
        );
    }
    for h in ["192.168.1.6", "10.0.0.1", "my-mac.local", "proxy.corp", "fe80::1"] {
        assert!(!local_host(h, &ips), "{h}");
        assert_eq!(
            Ours::new(Some(h), &ips, &[7897], &[]).hosts,
            vec!["127.0.0.1".to_owned(), "localhost".to_owned()],
            "{h}"
        );
    }
    // root 那段也只拿到本机地址：别的机器的地址进不了比对
    let fake = Fake::new("non-local-host");
    fake.set("proxy", "Enabled: Yes\nServer: 10.0.0.1\nPort: 7897\n");
    fake.set("pac", "URL: http://10.0.0.1:33331/commands/pac\nEnabled: Yes\n");
    fake.set("dns", "1.1.1.1\n");
    let (_, _, calls) = fake.run(&plan_with(
        "Ethernet",
        Ours::new(Some("10.0.0.1"), &ips, &[7897], &[33331]),
    ));
    assert!(Fake::sets(&calls).is_empty(), "{calls:?}");
}

// 候选的每个来源都算进去（复审低 9：current_ours 每个来源一题）
#[test]
fn every_source_of_ours_counts() {
    let base = OursSources {
        session_port: 7897,
        configured_port: 7897,
        ..OursSources::default()
    };
    assert_eq!(ours_from(&base).ports, vec![7897]);
    assert!(ours_from(&base).pac_ports.is_empty());
    let with = |f: &dyn Fn(&mut OursSources)| {
        let mut s = base.clone();
        f(&mut s);
        ours_from(&s)
    };
    assert_eq!(
        with(&|s| s.session_port = 7898).ports,
        vec![7898, 7897],
        "this run's borrowed port"
    );
    assert_eq!(
        with(&|s| s.configured_port = 7899).ports,
        vec![7897, 7899],
        "configured port"
    );
    assert_eq!(
        with(&|s| s.last_borrowed = Some(7900)).ports,
        vec![7897, 7900],
        "last run's borrowed port"
    );
    assert_eq!(
        with(&|s| s.embedded_port = Some(33331)).pac_ports,
        vec![33331],
        "this run's PAC port"
    );
    assert_eq!(
        with(&|s| s.previous_embedded_port = Some(40001)).pac_ports,
        vec![40001],
        "last run's PAC port"
    );
    let o = with(&|s| {
        s.proxy_host = Some("192.168.1.5".into());
        s.local_ips = vec![lan()];
    });
    assert!(o.hosts.iter().any(|h| h == "192.168.1.5"), "local proxy_host");
    let o = with(&|s| s.proxy_host = Some("192.168.1.5".into()));
    assert!(
        !o.hosts.iter().any(|h| h == "192.168.1.5"),
        "proxy_host not on this Mac"
    );
}

// 读系统代理：有一样没读成、读成的又不是，就是「不知道」；「修复」以后不知道的照「还剩」算（复审低 3）
#[test]
fn unreadable_proxy_counts_as_left() {
    use sysproxy::{Autoproxy, Sysproxy};
    let ours = Ours::new(None, &[], &[7897], &[33331]);
    let idle = |_: u16| false;
    let ours_sys = Sysproxy {
        enable: true,
        host: "127.0.0.1".into(),
        port: 7897,
        bypass: String::new(),
    };
    let off_sys = Sysproxy {
        enable: false,
        ..ours_sys.clone()
    };
    let ours_pac = Autoproxy {
        enable: true,
        url: "http://127.0.0.1:33331/commands/pac".into(),
    };
    let off_pac = Autoproxy {
        enable: false,
        ..ours_pac.clone()
    };
    assert_eq!(proxy_reading(Some(&ours_sys), None, &ours, idle), Some(true));
    assert_eq!(proxy_reading(None, Some(&ours_pac), &ours, idle), Some(true));
    assert_eq!(proxy_reading(Some(&off_sys), Some(&off_pac), &ours, idle), Some(false));
    assert_eq!(proxy_reading(Some(&off_sys), None, &ours, idle), None);
    assert_eq!(proxy_reading(None, Some(&off_pac), &ours, idle), None);
    assert_eq!(proxy_reading(None, None, &ours, idle), None);
    // 「修复」以后：(还剩, 不归 App 管)
    assert_eq!(proxy_after_fix(Some(false), Some(false)), (false, false));
    assert_eq!(proxy_after_fix(Some(true), Some(true)), (true, false));
    assert_eq!(proxy_after_fix(None, None), (true, false), "unreadable counts as left");
    assert_eq!(proxy_after_fix(None, Some(true)), (true, false));
    assert_eq!(proxy_after_fix(Some(false), None), (false, false));
}

// 「修复」以后：代理还指着候选口、口上有别的程序在听，算不归 App 管（复审低 9：still_left 里「有人在听」那一半）
#[test]
fn proxy_on_a_busy_port_is_someone_elses_after_fix() {
    use sysproxy::Sysproxy;
    let ours = Ours::new(None, &[], &[7897], &[]);
    let sys = Sysproxy {
        enable: true,
        host: "127.0.0.1".into(),
        port: 7897,
        bypass: String::new(),
    };
    let busy = |p: u16| p == 7897;
    let leftover = proxy_reading(Some(&sys), None, &ours, busy);
    let points = proxy_reading(Some(&sys), None, &ours, |_| false);
    assert_eq!(
        (leftover, points),
        (None, Some(true)),
        "PAC unread: not sure it is the app's"
    );
    let auto = sysproxy::Autoproxy::default();
    let leftover = proxy_reading(Some(&sys), Some(&auto), &ours, busy);
    let points = proxy_reading(Some(&sys), Some(&auto), &ours, |_| false);
    assert_eq!(proxy_after_fix(leftover, points), (false, true));
    let f = |proxy, dns| Fix { proxy, dns };
    let r = fix_report(f(true, false), f(false, false), f(true, false), false);
    assert_eq!(
        (r.outcome, r.fixed, r.left),
        (FixOutcome::Fixed, f(false, false), f(false, false))
    );
}

// 上次借的口留不留（复审低 5）：要关的代理没关成才留
#[test]
fn borrowed_port_is_kept_only_while_its_proxy_is_not_off() {
    assert!(!keep_borrowed(false, None));
    assert!(!keep_borrowed(true, Some(Done)));
    assert!(keep_borrowed(true, Some(NeedsAdmin)));
    assert!(keep_borrowed(true, Some(Failed)));
    assert!(
        keep_borrowed(true, None),
        "a core came up or the proxy changed before it was turned off"
    );
}

// 拼不出 root 那段：还剩的请用户手动改，没剩的照原样（复审低 4）
#[test]
fn no_plan_asks_for_a_manual_change() {
    let f = |proxy, dns| Fix { proxy, dns };
    let r = manual_if_left(fix_report(f(true, true), f(false, true), f(false, false), false));
    assert_eq!(
        (r.outcome, r.fixed, r.left),
        (FixOutcome::Manual, f(true, false), f(false, true))
    );
    let r = manual_if_left(fix_report(f(true, false), f(false, false), f(false, false), false));
    assert_eq!(r.outcome, FixOutcome::Fixed);
}

// 改回 DNS 的上限里只有等锁那段归外层限（复审低 7）：总上限减脚本自己的 5 秒，至少 100 毫秒
#[test]
fn dns_limit_only_bounds_the_lock_wait() {
    use crate::utils::resolve::dns::DNS_SCRIPT_TIMEOUT;
    assert_eq!(
        dns_lock_wait(DNS_SCRIPT_TIMEOUT + Duration::from_secs(1)),
        Duration::from_secs(1)
    );
    assert_eq!(dns_lock_wait(Duration::from_secs(1)), Duration::from_millis(100));
}

// scutil 的输出：行首空白、「字段 : 值」；没有这个键时什么都不回（Z8j，复审补题）
#[test]
fn scutil_output_is_parsed_like_unset_dns() {
    let out = "<dictionary> {\n  PrimaryInterface : en0\n  PrimaryService : ABC\n  Router : 192.168.1.1\n}\n";
    assert_eq!(scutil_field(out, "PrimaryService").as_deref(), Some("ABC"));
    assert_eq!(scutil_field(out, "PrimaryInterface").as_deref(), Some("en0"));
    assert_eq!(scutil_field("  No such key\n", "PrimaryService"), None);
    // 字段名要整个对上，值里的空格照留
    assert_eq!(
        scutil_field("  UserDefinedName : USB 10/100 LAN\n", "UserDefinedName").as_deref(),
        Some("USB 10/100 LAN")
    );
    assert_eq!(scutil_field("  XPrimaryService : X\n", "PrimaryService"), None);
}

/// 假的 scutil：读「show <键>」，主服务 ID 在 primary 文件里，各服务的名字在 svc-<ID> 里；没有就照真的回「No such key」。
fn fake_scutil(dir: &Path) -> String {
    let d = dir.display();
    Fake::script(
        dir,
        "scutil",
        &format!(
            r#"#!/bin/sh
read -r _ key
while read -r _; do :; done
case "$key" in
    State:/Network/Global/IPv4)
        file='{d}/primary'
        field=PrimaryService ;;
    Setup:/Network/Service/*)
        file='{d}/svc-'"${{key#Setup:/Network/Service/}}"
        field=UserDefinedName ;;
    *) echo '  No such key'; exit 0 ;;
esac
if [ -f "$file" ]; then
    IFS= read -r value < "$file" || :
    printf '<dictionary> {{\n  %s : %s\n}}\n' "$field" "$value"
else
    echo '  No such key'
fi
"#
        ),
    );
    dir.join("scutil").display().to_string()
}

fn other_id() -> String {
    ["BBBB0000", "1111", "2222", "3333", "444455556666"].join("-")
}

fn deadline() -> Instant {
    Instant::now() + Duration::from_secs(30)
}

// 读备份：只认服务 ID 名字的普通文件；符号链接（文件、旧版文件、整个目录）都不算；旧版的归主服务（Z8j，复审补题）
#[test]
fn backups_are_read_like_unset_dns() {
    use crate::utils::resolve::dns::{DNS_BACKUP_DIR, DNS_STATE_FILE};
    let fake = Fake::new("backups");
    let scutil = fake_scutil(&fake.dir);
    let state = fake.dir.join("state");
    let backups = state.join(DNS_BACKUP_DIR);
    std::fs::create_dir_all(&backups).unwrap();
    std::fs::write(backups.join(service_id()), "1.1.1.1\n").unwrap();
    std::fs::write(backups.join("not-a-service-id"), "8.8.8.8\n").unwrap();
    std::fs::write(fake.dir.join("elsewhere"), "9.9.9.9\n").unwrap();
    std::os::unix::fs::symlink(fake.dir.join("elsewhere"), backups.join(other_id())).unwrap();
    std::fs::create_dir(backups.join(["CCCC0000", "1111", "2222", "3333", "444455556666"].join("-"))).unwrap();
    std::fs::write(fake.dir.join(format!("svc-{}", service_id())), "Ethernet").unwrap();
    std::fs::write(fake.dir.join(format!("svc-{}", other_id())), "Wi-Fi").unwrap();

    let names = |v: Vec<(String, PathBuf)>| v.into_iter().map(|(id, _)| id).collect::<Vec<_>>();
    assert_eq!(names(backup_files(&state, None)), vec![service_id()]);
    assert_eq!(
        dns_backups(&scutil, &state, None, deadline()),
        vec![DnsBackup {
            service: "Ethernet".into(),
            servers: vec!["1.1.1.1".into()]
        }]
    );

    // 旧版的 .original_dns.txt 归主服务；主服务已经有一份时不重复
    std::fs::write(state.join(DNS_STATE_FILE), "8.8.4.4\n").unwrap();
    let other = other_id();
    assert_eq!(names(backup_files(&state, Some(&other))), {
        let mut v = vec![service_id(), other.clone()];
        v.sort();
        v
    });
    assert_eq!(names(backup_files(&state, Some(&service_id()))), vec![service_id()]);
    assert_eq!(names(backup_files(&state, None)), vec![service_id()]);
    // 旧版文件是符号链接：不算
    std::fs::remove_file(state.join(DNS_STATE_FILE)).unwrap();
    std::os::unix::fs::symlink(fake.dir.join("elsewhere"), state.join(DNS_STATE_FILE)).unwrap();
    assert_eq!(names(backup_files(&state, Some(&other))), vec![service_id()]);
    std::fs::remove_file(state.join(DNS_STATE_FILE)).unwrap();

    // .original_dns 整个是符号链接：不算
    let linked = fake.dir.join("linked");
    std::fs::create_dir_all(&linked).unwrap();
    std::os::unix::fs::symlink(&backups, linked.join(DNS_BACKUP_DIR)).unwrap();
    assert!(backup_files(&linked, None).is_empty());
}

// 服务被删了的那份备份不算「没改回」（unset_dns.sh 不删它、也没处可写，Z8i 低 10）
#[test]
fn backups_of_deleted_services_are_not_left() {
    use crate::utils::resolve::dns::{DNS_BACKUP_DIR, DNS_STATE_FILE};
    let fake = Fake::new("backups-gone");
    let scutil = fake_scutil(&fake.dir);
    let state = fake.dir.join("state");
    std::fs::create_dir_all(state.join(DNS_BACKUP_DIR)).unwrap();
    assert!(!backups_left(&scutil, &state, deadline()));
    std::fs::write(state.join(DNS_BACKUP_DIR).join(service_id()), "1.1.1.1\n").unwrap();
    assert!(!backups_left(&scutil, &state, deadline()), "service is gone");
    std::fs::write(fake.dir.join(format!("svc-{}", service_id())), "Ethernet").unwrap();
    assert!(backups_left(&scutil, &state, deadline()));
    // scutil 问不成（不在、超时、回的看不懂）：照「还在」算，宁可多跑一次 unset_dns.sh
    std::fs::remove_file(fake.dir.join(format!("svc-{}", service_id()))).unwrap();
    let missing = fake.dir.join("no-scutil").display().to_string();
    assert!(backups_left(&missing, &state, deadline()));
    Fake::script(&fake.dir, "slow-scutil", "#!/bin/sh\nexec /bin/sleep 3\n");
    let slow = fake.dir.join("slow-scutil").display().to_string();
    assert!(backups_left(&slow, &state, Instant::now() + Duration::from_millis(200)));
    Fake::script(
        &fake.dir,
        "odd-scutil",
        "#!/bin/sh\ncat >/dev/null\necho '<dictionary> {'\necho '}'\n",
    );
    let odd = fake.dir.join("odd-scutil").display().to_string();
    assert!(backups_left(&odd, &state, deadline()));
    assert!(
        !backups_left(&scutil, &state, deadline()),
        "scutil says the service is gone"
    );
    // 旧版文件在就算（unset_dns.sh 会把它挪给主服务）
    std::fs::remove_file(state.join(DNS_BACKUP_DIR).join(service_id())).unwrap();
    assert!(!backups_left(&scutil, &state, deadline()));
    std::fs::write(state.join(DNS_STATE_FILE), "empty\n").unwrap();
    assert!(backups_left(&scutil, &state, deadline()));
}

// 拼计划：主服务取名字给代理那半；DNS 那半逐份核（名字、内容），核不过的那份不拼（Z8j，复审补题）
#[test]
fn build_plan_uses_checked_values_only() {
    use crate::utils::resolve::dns::DNS_BACKUP_DIR;
    let fake = Fake::new("build-plan");
    let scutil = fake_scutil(&fake.dir);
    let state = fake.dir.join("state");
    std::fs::create_dir_all(state.join(DNS_BACKUP_DIR)).unwrap();
    std::fs::write(state.join(DNS_BACKUP_DIR).join(service_id()), "1.1.1.1\n").unwrap();
    std::fs::write(state.join(DNS_BACKUP_DIR).join(other_id()), "1.1.1.1; rm -rf /\n").unwrap();
    std::fs::write(fake.dir.join("primary"), service_id()).unwrap();
    std::fs::write(fake.dir.join(format!("svc-{}", service_id())), "Ethernet").unwrap();
    std::fs::write(fake.dir.join(format!("svc-{}", other_id())), "Wi-Fi").unwrap();
    let ours = Ours::new(None, &[], &[7897], &[33331]);
    let plan_for = |proxy, dns| build_plan_before(proxy, dns, ours.clone(), Some(&state), &scutil, deadline());

    let plan = plan_for(true, true);
    assert_eq!(
        plan,
        RootPlan {
            proxy: Some(ProxyCheck {
                service: "Ethernet".into(),
                ours: ours.clone()
            }),
            dns: vec![DnsBackup {
                service: "Ethernet".into(),
                servers: vec!["1.1.1.1".into()]
            }],
        }
    );
    // 只要 DNS 那半：不拼代理
    assert!(plan_for(false, true).proxy.is_none());
    // 主服务的名字放不进单引号：代理那半不拼
    std::fs::write(fake.dir.join(format!("svc-{}", service_id())), "O'Neil").unwrap();
    let plan = plan_for(true, true);
    assert!(plan.proxy.is_none() && plan.dns.is_empty(), "{plan:?}");
    // 没有主服务：代理那半不拼
    std::fs::remove_file(fake.dir.join("primary")).unwrap();
    assert!(plan_for(true, false).is_empty());
}

// 启动时缺权限只提议「修复」，别的失败只记日志（审查中 3）
#[test]
fn startup_offers_a_fix_only_for_missing_privileges() {
    assert_eq!(startup_followup(Some(Done), Some(Done)), None);
    assert_eq!(startup_followup(Some(Failed), None), None);
    assert_eq!(
        startup_followup(Some(NeedsAdmin), Some(Failed)),
        Some(Fix {
            proxy: true,
            dns: false
        })
    );
    assert_eq!(
        startup_followup(None, Some(NeedsAdmin)),
        Some(Fix {
            proxy: false,
            dns: true
        })
    );
}

// 启动收尾一律不自己起认证：只有退出时（escalate_on_exit）和「修复」按钮（fix_pending）起
#[test]
fn startup_never_starts_the_admin_prompt_itself() {
    // 运行时读：include_str! 会把源码（连测试开关的字样）编进测试程序，下面那道结构测试就搜得到了
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/moonsage/exit_fallback.rs")).unwrap();
    let src = src.as_str();
    let start = src.find("pub async fn clear_startup_leftovers").unwrap();
    let end = start + src[start..].find("\n}\n").unwrap();
    let body = &src[start..end];
    for forbidden in ["start_admin(", "escalate_on_exit(", "fix_pending("] {
        assert!(!body.contains(forbidden), "clear_startup_leftovers calls {forbidden}");
    }
    // 定义一处、escalate_on_exit 一处（不接输出）、fix_pending_inner 一处（接输出、等它）
    assert_eq!(src.matches("start_admin(").count(), 3);
    assert!(src.contains("start_admin(&command, false)") && src.contains("start_admin(&command, true)"));
}

// 正式构建里没有测试开关的字样（照 Z8e 的 test_ca_path_only_in_e2e_build，真搜编出来的程序）
#[test]
fn e2e_switches_only_in_e2e_build() {
    let needle = ["MOONSAGE", "E2E_"].join("_");
    let exe = std::fs::read(std::env::current_exe().unwrap()).unwrap();
    let found = exe.windows(needle.len()).any(|w| w == needle.as_bytes());
    assert_eq!(
        found,
        cfg!(feature = "moonsage-e2e"),
        "编出来的程序里{}测试开关的字样",
        if found { "有" } else { "没有" }
    );
}

// unset_dns.sh：没有管理员权限写不了时整体退 14、备份留着（App 据此才提议或起认证）
#[test]
fn unset_dns_script_exits_14_without_admin() {
    let fake = Fake::new("unset-dns");
    let bin = fake.dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    Fake::script(
        &bin,
        "scutil",
        &format!(
            "#!/bin/sh\ncat >/dev/null\necho '  PrimaryService : {}'\necho '  UserDefinedName : Ethernet'\n",
            service_id()
        ),
    );
    Fake::script(
        &bin,
        "networksetup",
        &format!(
            "#!/bin/sh\ncase \"$1\" in -getdnsservers) echo {PLACEHOLDER} ;; \
             -setdnsservers) echo 'You cannot set DNS: requires admin privileges.'; exit 14 ;; esac\n"
        ),
    );
    let state = fake.dir.join("state");
    std::fs::create_dir_all(state.join(".original_dns")).unwrap();
    std::fs::write(state.join(".original_dns").join(service_id()), "1.1.1.1\n").unwrap();
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../scripts/unset_dns.sh");
    let out = Command::new("/bin/bash")
        .arg(&script)
        .arg(PLACEHOLDER)
        .current_dir(&state)
        .env_clear()
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(14), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(state.join(".original_dns").join(service_id()).exists());
}

// 系统通知的文案取得到（Z8j）：rust-i18n 取不到键时原样回键名，编译、clippy、i18n:check 都不会红。
// 不改全局语言（别的题也用 t!），只核：当前语言下四个键都不回键名本身；中文、英文的原文都编进了程序。
#[test]
fn notify_texts_resolve() {
    for key in [
        "moonsage.leftover.notify.title",
        "moonsage.leftover.notify.both",
        "moonsage.leftover.notify.proxy",
        "moonsage.leftover.notify.dns",
    ] {
        assert_ne!(clash_verge_i18n::translate(key), key);
    }
    let exe = std::fs::read(std::env::current_exe().unwrap()).unwrap();
    for text in [
        "上次退出没把系统代理和 DNS 改回去",
        "The system proxy and DNS were not restored",
    ] {
        assert!(
            exe.windows(text.len()).any(|w| w == text.as_bytes()),
            "{text} is not built in"
        );
    }
}
