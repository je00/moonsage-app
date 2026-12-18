// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。deb 的 prerm、postinst、postrm 离线题（92 B2 的离线部分，moonsage 仓库 docs/client/linux-desktop-方案.md E4）：
// 把脚本头上的几个路径（moonsage、nft、特权服务的卸载程序、systemctl、systemd 的运行目录、特权服务的状态目录、rm）换成测试目录里
// 的假的，用 /bin/sh 真跑（mac 上是 bash 当 sh，Linux 上是 dash；Lima 上另用真 dpkg 跑，结果.md「92」B2）。脚本本身不读环境变量换路径。
// 按脚本种类无条件换（审查低 4）：检查脚本的 Linux 段以 root 在 moonsage-build 里跑这些题，换漏了就会真跑 nft（自动加载内核模块，
// 那个 WSL 和别的发行版共用内核）、真卸特权服务、真删目录。

#![allow(clippy::unwrap_used, clippy::panic)]

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;

const PRERM: &str = include_str!("../../packages/linux/moonsage-prerm.sh");
const POSTINST: &str = include_str!("../../packages/linux/moonsage-postinst.sh");
const POSTRM: &str = include_str!("../../packages/linux/moonsage-postrm.sh");

/// 跑哪个维护脚本：决定换哪几个路径（不看脚本内容猜）。
#[derive(Clone, Copy, Debug)]
enum Script {
    Prerm,
    Postinst,
    Postrm,
}

/// postrm 题里特权服务的状态目录是什么样子。
#[derive(Clone, Copy)]
enum State {
    Dir,
    Link,
    Missing,
}

/// 一次的现场：假 moonsage 退几、打什么；有没有表；nft 能不能问。
#[derive(Clone)]
struct Scene {
    /// None：/usr/local/bin/moonsage 不在
    moonsage: Option<(i32, &'static str)>,
    table: bool,
    nft_broken: bool,
    systemd: bool,
    state: State,
    /// postrm：`systemctl is-active moonsage-service` 说在跑
    service_active: bool,
}

const fn scene() -> Scene {
    Scene {
        moonsage: Some((0, "断网保护本来就关着\n")),
        table: false,
        nft_broken: false,
        systemd: true,
        state: State::Dir,
        service_active: false,
    }
}

struct Ran {
    code: i32,
    /// 假程序被调用的记录，一行一次：「名字 参数…」
    calls: Vec<String>,
    out: String,
}

fn dir() -> PathBuf {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let d = std::env::temp_dir().join(format!(
        "ms-deb-{}-{}",
        std::process::id(),
        N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn fake(d: &Path, name: &str, body: &str) -> PathBuf {
    let p = d.join(name);
    std::fs::write(
        &p,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"{name}${{*:+ $*}}\" >> '{}/calls'\n{body}\n",
            d.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    p
}

/// 把脚本里 `变量=原路径` 那一行换成 `变量=新路径`；那一行一定要在（不然题就测不到它）。
fn swap(script: &str, var: &str, to: &Path) -> String {
    let mut found = false;
    let out: Vec<String> = script
        .lines()
        .map(|l| {
            if l.starts_with(&format!("{var}=")) {
                found = true;
                format!("{var}='{}'", to.display())
            } else {
                l.to_owned()
            }
        })
        .collect();
    assert!(found, "脚本里没有 {var}= 那一行");
    out.join("\n") + "\n"
}

fn run(which: Script, arg: &str, s: &Scene) -> Ran {
    let d = dir();
    std::fs::write(d.join("calls"), "").unwrap();
    let moonsage = match s.moonsage {
        Some((code, say)) => fake(&d, "moonsage", &format!("printf '%s' '{say}'\nexit {code}")),
        None => d.join("no-moonsage"),
    };
    let tables = if s.table {
        "table ip filter\\ntable inet moonsage\\ntable inet rdp_limit\\n"
    } else {
        "table ip filter\\ntable inet rdp_limit\\n"
    };
    let nft = fake(
        &d,
        "nft",
        &if s.nft_broken {
            "echo 'netlink: Error: cache initialization failed' >&2\nexit 1".to_owned()
        } else {
            format!(
                "if [ \"$*\" = 'list tables' ]; then printf '{tables}'; exit 0; fi\n\
                 if [ \"$*\" = 'list table inet moonsage' ]; then {}; fi\nexit 1",
                if s.table { "exit 0" } else { "exit 1" }
            )
        },
    );
    let uninstall = fake(&d, "moonsage-service-uninstall", "exit 0");
    let systemctl = fake(
        &d,
        "systemctl",
        &format!(
            "if [ \"$1\" = is-active ]; then exit {}; fi\nexit 0",
            if s.service_active { 0 } else { 3 }
        ),
    );
    let run_dir = d.join("run-systemd");
    if s.systemd {
        std::fs::create_dir_all(&run_dir).unwrap();
    }
    let state = d.join("state");
    match s.state {
        State::Dir => std::fs::create_dir_all(state.join("users/501")).unwrap(),
        State::Link => {
            std::fs::create_dir_all(d.join("elsewhere")).unwrap();
            std::os::unix::fs::symlink(d.join("elsewhere"), &state).unwrap();
        }
        State::Missing => {}
    }
    let rm = fake(&d, "rm", "exit 0");
    // swap 自己 assert 那一行在：改了变量名，题就红，不会原样真跑
    let text = match which {
        Script::Prerm => {
            let t = swap(PRERM, "MOONSAGE", &moonsage);
            let t = swap(&t, "NFT", &nft);
            swap(&t, "SERVICE_UNINSTALL", &uninstall)
        }
        Script::Postinst => {
            let t = swap(POSTINST, "SYSTEMCTL", &systemctl);
            swap(&t, "SYSTEMD_RUN", &run_dir)
        }
        Script::Postrm => {
            let t = swap(POSTRM, "STATE", &state);
            let t = swap(&t, "RM", &rm);
            let t = swap(&t, "SYSTEMCTL", &systemctl);
            swap(&t, "SYSTEMD_RUN", &run_dir)
        }
    };
    // 换完不该再有真路径（变量改名以外，另起一行写死的路径也挡住）
    for real in [
        "/usr/local/bin/moonsage",
        "/usr/sbin/nft",
        "/usr/bin/moonsage-service-uninstall",
        "/usr/bin/systemctl",
        "/var/lib/moonsage-service",
        "/bin/rm",
    ] {
        let live: Vec<&str> = text
            .lines()
            .filter(|l| !l.trim_start().starts_with('#') && l.contains(real))
            .collect();
        assert!(live.is_empty(), "{which:?} 换完还有真路径 {real}：{live:?}");
    }
    let path = d.join("script");
    std::fs::write(&path, text).unwrap();
    // dpkg 跑维护脚本时环境很少：只给 PATH
    let o = Command::new("/bin/sh")
        .arg(&path)
        .arg(arg)
        .env_clear()
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
        .output()
        .unwrap();
    let calls = std::fs::read_to_string(d.join("calls"))
        .unwrap()
        .lines()
        .map(|l| l.replace(&format!("{}/", d.display()), ""))
        .collect();
    let _ = std::fs::remove_dir_all(&d);
    Ran {
        code: o.status.code().unwrap_or(-1),
        calls,
        out: format!(
            "{}{}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        ),
    }
}

// E4：dpkg 升级也跑 prerm（upgrade）；failed-upgrade、deconfigure 同样什么都不动，特权服务和内核照跑（审查一轮中 2）
#[test]
fn prerm_upgrade_does_nothing() {
    for arg in ["upgrade", "failed-upgrade", "deconfigure"] {
        let r = run(Script::Prerm, arg, &Scene { table: true, ..scene() });
        assert_eq!(r.code, 0, "{arg}: {}", r.out);
        assert!(r.calls.is_empty(), "{arg} 不该调任何东西：{:?}", r.calls);
    }
}

// remove、moonsage 在：一律跑 killswitch off --offline，退 0 往下卸特权服务
#[test]
fn prerm_remove_offline_ok() {
    let r = run(Script::Prerm, "remove", &scene());
    assert_eq!(r.code, 0, "{}", r.out);
    assert_eq!(
        r.calls,
        ["moonsage killswitch off --offline", "moonsage-service-uninstall"],
        "{}",
        r.out
    );
}

// --offline 别的非 0：拒卸，把它的话原样打出来，不卸特权服务
#[test]
fn prerm_remove_offline_fails_refuses() {
    let r = run(
        Script::Prerm,
        "remove",
        &Scene {
            moonsage: Some((1, "停不下 moonsaged：什么都没改\n")),
            table: true,
            ..scene()
        },
    );
    assert_eq!(r.code, 1, "{}", r.out);
    assert!(r.out.contains("停不下 moonsaged：什么都没改"), "{}", r.out);
    assert!(
        !r.calls.iter().any(|c| c.starts_with("moonsage-service-uninstall")),
        "{:?}",
        r.calls
    );
}

// 复看中 1：装回 0.6.0 以后再 apt remove：旧版不认 --offline、退 2，照表在不在走
#[test]
fn prerm_remove_old_moonsage() {
    let old = Some((2, "用法：moonsage killswitch [on|off|pause <分钟>]\n"));
    let r = run(
        Script::Prerm,
        "remove",
        &Scene {
            moonsage: old,
            ..scene()
        },
    );
    assert_eq!(r.code, 0, "没表：卸得掉。{}", r.out);
    assert!(r.calls.iter().any(|c| c == "moonsage-service-uninstall"));
    let r = run(
        Script::Prerm,
        "remove",
        &Scene {
            moonsage: old,
            table: true,
            ..scene()
        },
    );
    assert_eq!(r.code, 1, "有表：拒卸。{}", r.out);
    assert!(r.out.contains("sudo nft delete table inet moonsage"), "{}", r.out);
    assert!(!r.calls.iter().any(|c| c == "moonsage-service-uninstall"));
}

// 复看中 1：moonsage 不在：有表拒卸、提示手工删（这时删是持久的）；没表往下卸
#[test]
fn prerm_remove_without_moonsage() {
    let r = run(
        Script::Prerm,
        "remove",
        &Scene {
            moonsage: None,
            ..scene()
        },
    );
    assert_eq!(r.code, 0, "{}", r.out);
    assert_eq!(r.calls.last().map(String::as_str), Some("moonsage-service-uninstall"));
    let r = run(
        Script::Prerm,
        "remove",
        &Scene {
            moonsage: None,
            table: true,
            ..scene()
        },
    );
    assert_eq!(r.code, 1, "{}", r.out);
    assert!(r.out.contains("sudo nft delete table inet moonsage"), "{}", r.out);
    assert!(!r.calls.iter().any(|c| c == "moonsage-service-uninstall"));
}

// 看不出有没有表（nft 问不了）：不猜，拒卸
#[test]
fn prerm_nft_broken_refuses() {
    let r = run(
        Script::Prerm,
        "remove",
        &Scene {
            moonsage: None,
            nft_broken: true,
            ..scene()
        },
    );
    assert_eq!(r.code, 1, "{}", r.out);
    assert!(!r.calls.iter().any(|c| c == "moonsage-service-uninstall"));
    let old = Some((2, "用法\n"));
    let r = run(
        Script::Prerm,
        "remove",
        &Scene {
            moonsage: old,
            nft_broken: true,
            ..scene()
        },
    );
    assert_eq!(r.code, 1, "{}", r.out);
}

// 不认得的参数：什么都不动
#[test]
fn prerm_unknown_arg() {
    let r = run(Script::Prerm, "whatever", &Scene { table: true, ..scene() });
    assert_eq!(r.code, 0);
    assert!(r.calls.is_empty());
}

// E4：prerm 退 1 以后 dpkg 跑 postinst abort-remove：什么都不做；configure 只 daemon-reload（没跑 systemd 的机器上跳过）
#[test]
fn postinst() {
    for arg in ["abort-remove", "abort-upgrade", "abort-deconfigure"] {
        let r = run(Script::Postinst, arg, &scene());
        assert_eq!(r.code, 0, "{arg}: {}", r.out);
        assert!(r.calls.is_empty(), "{arg}: {:?}", r.calls);
    }
    let r = run(Script::Postinst, "configure", &scene());
    assert_eq!(r.code, 0, "{}", r.out);
    assert_eq!(r.calls, ["systemctl daemon-reload"]);
    let r = run(
        Script::Postinst,
        "configure",
        &Scene {
            systemd: false,
            ..scene()
        },
    );
    assert_eq!(r.code, 0, "{}", r.out);
    assert!(
        r.calls.is_empty(),
        "没跑 systemd（编包的 WSL）不调 systemctl：{:?}",
        r.calls
    );
}

// 维护脚本不装特权服务、不装 moonsaged、不碰断网保护以外的东西（E3「两次提权」第 1 次只放文件）
#[test]
fn postinst_installs_nothing() {
    for bad in [
        "moonsage-service-install",
        "moonsage-install.sh",
        "desktop-setup",
        "apt",
        "sudo",
    ] {
        assert!(!POSTINST.contains(bad), "postinst 里不该有 {bad}");
    }
    assert!(!PRERM.contains("\"$NFT\" delete"), "prerm 自己不删表（只提示）");
    assert!(
        !PRERM.contains("killswitch off\n") && !PRERM.contains("killswitch off\""),
        "只走 --offline"
    );
}

// 审查低 8：purge 时清特权服务的状态目录（只真目录、不跨挂载）；别的参数、链接、不在都不动
#[test]
fn postrm_purge_clears_service_state() {
    let r = run(Script::Postrm, "purge", &scene());
    assert_eq!(r.code, 0, "{}", r.out);
    assert_eq!(
        r.calls,
        [
            "systemctl is-active --quiet moonsage-service.service",
            "rm -rf --one-file-system state"
        ]
    );
    // 没跑 systemd 的机器：当它不在跑，照删
    let r = run(
        Script::Postrm,
        "purge",
        &Scene {
            systemd: false,
            ..scene()
        },
    );
    assert_eq!(r.calls, ["rm -rf --one-file-system state"]);
    for arg in [
        "remove",
        "upgrade",
        "failed-upgrade",
        "abort-install",
        "abort-upgrade",
        "disappear",
        "",
    ] {
        let r = run(Script::Postrm, arg, &scene());
        assert_eq!(r.code, 0, "{arg}: {}", r.out);
        assert!(r.calls.is_empty(), "{arg}: {:?}", r.calls);
    }
    for state in [State::Link, State::Missing] {
        let r = run(Script::Postrm, "purge", &Scene { state, ..scene() });
        assert_eq!(r.code, 0, "{}", r.out);
        assert!(r.calls.is_empty(), "链接、不在都不删：{:?}", r.calls);
    }
}

// 92b 复看低 N4：特权服务还在跑（prerm 里卸载程序失败、照样卸了包）时 purge 不删状态目录，打一行怎么手动收
#[test]
fn postrm_purge_keeps_state_while_service_runs() {
    let r = run(
        Script::Postrm,
        "purge",
        &Scene {
            service_active: true,
            ..scene()
        },
    );
    assert_eq!(r.code, 0, "{}", r.out);
    assert_eq!(r.calls, ["systemctl is-active --quiet moonsage-service.service"]);
    assert!(
        r.out.contains("还在跑") && r.out.contains("systemctl disable --now moonsage-service"),
        "{}",
        r.out
    );
}

#[test]
fn update_uses_one_fixed_authenticated_command() {
    use super::linux_privileged_args::PKG_MOONSAGE;
    let policy = include_str!("../../packages/linux/io.github.je00.moonsage.policy");
    let action = policy
        .split_once("<action id=\"io.github.je00.moonsage.update\">")
        .unwrap()
        .1
        .split_once("</action>")
        .unwrap()
        .0;
    assert!(action.contains(PKG_MOONSAGE));
    assert!(action.contains("org.freedesktop.policykit.exec.argv1\">desktop-update<"));
    assert_eq!(action.matches(">auth_admin<").count(), 3);
    assert!(!action.contains("keep"));
    assert_eq!(super::linux_update::COMMAND, [PKG_MOONSAGE, "desktop-update"]);
}
