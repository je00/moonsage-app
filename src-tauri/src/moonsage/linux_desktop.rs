// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。Linux 电脑版向导的「要不要弹框、怎么说」（92，moonsage 仓库 docs/client/linux-desktop-方案.md E3）：
// App 不提权先跑 deb 里那份 `moonsage desktop-setup --check`，读它的「键=值」，决定给不给「完成设置」按钮。纯函数，mac 上也测；
// 真跑在 bundle.rs 的 Linux 分支。
//
// --check 的接口照 moonsage 仓库 102 定死的（setup.DesktopCheck）：
// - 一行一个键：moonsaged=<版本|none>、package=<版本>、desktop=yes|no|bad、boot_unit=yes|no、service=yes|no、
//   verge_service=yes|no、todo=<逗号隔开的步名，空是不用做>；步名 moonsaged、desktop、boot_unit、service；
// - 要告诉用户的另起一行，以「! 」打头；
// - 退出码 0 不用做、4 要做、1 核不了、2 用法错（旧版 moonsage 不认 desktop-setup 也是 2）。
#![cfg_attr(not(target_os = "linux"), allow(dead_code))] // 只有 Linux 调；纯函数，mac 上也测

use super::bundle::Offer;
use super::privileged::Outcome;
use super::tray_text::Text;
use clash_verge_service_ipc::{CoreAvailability, CoreRequirement, InstallationStatus};

/// --check 读出来的。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DesktopCheck {
    /// 装着的 moonsaged；没装是 None
    pub moonsaged: Option<String>,
    /// deb 里带的版本
    pub package: String,
    /// yes、no、bad，或 unknown（普通用户读不到 desktop.json：107 起 desktop-setup 把 /etc/moonsage 设成 0711，
    /// 以前装的读不到时报它、不进 todo，另起一行「! 」）
    pub desktop: String,
    pub boot_unit: bool,
    pub service: bool,
    /// 装着 Clash Verge 的特权服务（desktop.json 要带上它的 cgroup）
    pub verge_service: bool,
    /// 还要做的几步（空是都好了）
    pub todo: Vec<String>,
    /// 「! 」开头的那几行（去掉「! 」）
    pub notes: Vec<String>,
}

/// 读 --check 的输出。code 是退出码（None：被信号打断）。0、4 照键值读；别的回给用户看的那句。
/// stderr 只在说不出原因时用（审查低 5：退 1 又没有「! 」行、被信号打断、退别的数时，带上它最后一行，
/// moonsage 崩了、动态库缺了都只写在那里）。
#[cfg_attr(not(target_os = "linux"), allow(dead_code))] // 只有 Linux 调；纯函数，mac 上也测
pub fn parse_check(code: Option<i32>, stdout: &str, stderr: &str) -> Result<DesktopCheck, Text> {
    let notes: Vec<String> = stdout
        .lines()
        .filter_map(|l| l.strip_prefix("! "))
        .map(str::to_owned)
        .collect();
    // detailed：带上 stderr 最后一行的那个键
    let with_stderr =
        |why: Text, detailed: &'static str| match stderr.lines().rev().map(str::trim).find(|l| !l.is_empty()) {
            Some(last) => Text { key: detailed, ..why }.and("detail", last),
            None => why,
        };
    match code {
        Some(0 | 4) => {}
        Some(2) => return Err(Text::plain("moonsage.linuxDesktop.check.unsupported")),
        // 「! 」行是 moonsage 自己的话，照原文
        Some(1) if !notes.is_empty() => return Err(Text::raw(notes.join("；"))),
        Some(c) => {
            return Err(with_stderr(
                Text::with("moonsage.linuxDesktop.check.exit", "code", c.to_string()),
                "moonsage.linuxDesktop.check.exitDetail",
            ));
        }
        None => {
            return Err(with_stderr(
                Text::plain("moonsage.linuxDesktop.check.signal"),
                "moonsage.linuxDesktop.check.signalDetail",
            ));
        }
    }
    let mut kv = std::collections::BTreeMap::new();
    for l in stdout.lines().filter(|l| !l.starts_with("! ")) {
        if let Some((k, v)) = l.split_once('=') {
            kv.insert(k, v);
        }
    }
    let mut take = |k: &str| {
        kv.remove(k)
            .ok_or_else(|| Text::with("moonsage.linuxDesktop.check.missingKey", "key", k))
    };
    let yes = |v: &str| v == "yes";
    let moonsaged = take("moonsaged")?;
    let c = DesktopCheck {
        moonsaged: (moonsaged != "none" && !moonsaged.is_empty()).then(|| moonsaged.to_owned()),
        package: take("package")?.to_owned(),
        desktop: take("desktop")?.to_owned(),
        boot_unit: yes(take("boot_unit")?),
        service: yes(take("service")?),
        verge_service: yes(take("verge_service")?),
        todo: take("todo")?
            .split(',')
            .filter(|t| !t.is_empty())
            .map(str::to_owned)
            .collect(),
        notes,
    };
    // 退出码和 todo 要对得上（0 是不用做、4 是要做），对不上不信
    if (code == Some(0)) != c.todo.is_empty() {
        return Err(Text::plain("moonsage.linuxDesktop.check.mismatch"));
    }
    Ok(c)
}

/// Linux 上该给什么按钮（同 bundle::offer 那张表，多一个 Setup）：
/// - 都好了：不给；
/// - moonsaged 没装：Install（向导走登记那一页，一次 pkexec 全装）；
/// - moonsaged 要换：照 bundle::offer 的「升级」「换成」；
/// - 只差 desktop.json、开机单元、特权服务：Setup（「完成设置」）。
#[cfg_attr(not(target_os = "linux"), allow(dead_code))] // 只有 Linux 调；纯函数，mac 上也测
pub fn linux_offer(check: &DesktopCheck) -> Offer {
    if check.todo.is_empty() {
        return Offer::Nothing;
    }
    if check.todo.iter().any(|t| t == "moonsaged") {
        // desktop-setup 自己比过版本（不降级）：它说要换，就照 bundle::offer 那张表分「装」「升级」「换成」
        return match super::bundle::offer(check.moonsaged.as_deref(), &check.package) {
            Offer::Nothing | Offer::Setup => Offer::Setup,
            o => o,
        };
    }
    Offer::Setup
}

/// 特权服务装着的和 deb 里的比出来的（审查中 1）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServiceFresh {
    /// 特权服务回了话，服务程序、内核、协议版本都和 deb 里的一样
    Same,
    /// 不一样：给人看的那句，要「完成设置」
    Stale(Text),
    /// 没问（--check 还差别的）或问不到（服务没起、连不上、超时）：说不准
    Unknown,
}

/// 审查中 1（方案 E3 交给 92b 的那一问）：特权服务装着的服务程序、内核和 deb 里的一样不一样。`--check` 只看单元装没装，
/// 装了新 deb、只换了服务程序或内核（moonsaged 没变）时它说「都好了」，这里补上。status 是特权服务带服务程序摘要回的，
/// want_service 是 deb 里服务程序的 sha256，cores 带着 deb 里内核的 sha256。
#[cfg_attr(not(target_os = "linux"), allow(dead_code))] // 只有 Linux 调；纯函数，mac 上也测
pub fn service_fresh(status: &InstallationStatus, want_service: &str, cores: &[CoreRequirement]) -> ServiceFresh {
    if !status.service_sha256.eq_ignore_ascii_case(want_service) {
        return ServiceFresh::Stale(Text::plain("moonsage.linuxDesktop.stale.service"));
    }
    for want in cores {
        let ready = status
            .cores
            .iter()
            .any(|c| c.name == want.name && c.availability == CoreAvailability::Ready);
        if !ready {
            return ServiceFresh::Stale(Text::with(
                "moonsage.linuxDesktop.stale.core",
                "core",
                want.name.clone(),
            ));
        }
    }
    if !status.satisfies(cores) {
        return ServiceFresh::Stale(Text::plain("moonsage.linuxDesktop.stale.version"));
    }
    ServiceFresh::Same
}

/// 比出不一样时：那句放进 notes 给人看；按钮本来不给的改给「完成设置」，本来就给的照旧（那一次一起换上）。
/// 一样、说不准：不动（说不准时不凭空给按钮）。
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn with_stale(offer: Offer, fresh: &ServiceFresh, notes: &mut Vec<String>) -> Offer {
    let ServiceFresh::Stale(why) = fresh else {
        return offer;
    };
    notes.push(why.render());
    if offer == Offer::Nothing { Offer::Setup } else { offer }
}

/// 「装」那一次要不要弹框：--check 还差东西、特权服务比出不一样，要；--check 都好了**并且**特权服务明说一样，不要；
/// 特权服务问不到（服务没起、超时），说不准（None，照跑：不然单元在、服务不答话时点「装」什么都不发生）。
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub const fn setup_needed(check: &DesktopCheck, fresh: &ServiceFresh) -> Option<bool> {
    if !check.todo.is_empty() {
        return Some(true);
    }
    match fresh {
        ServiceFresh::Same => Some(false),
        ServiceFresh::Stale(_) => Some(true),
        ServiceFresh::Unknown => None,
    }
}

/// 装、重装、修特权服务（core/service.rs 的 Linux 那几条）的结果。
#[derive(Debug, PartialEq, Eq)]
pub enum SetupRun {
    /// 跑了 desktop-setup，输出照原样
    Ran(String),
    /// 只有「装」：--check 和特权服务都说什么都不差，没弹框
    Skipped,
}

/// 审查中 1：Linux 上装、重装、修特权服务都走 desktop-setup。force（重装、修复：服务已经判出不对，或用户点了修复）一律跑，
/// 它自己比 sha256、没变就跳过、不停内核，多跑只多一次框。只有装（上游「装服务并重起内核」紧跟着向导、设置块那一次又来装，
/// 8caa2aeb）先问 needed：明说什么都不差（Some(false)）才不弹框；问不出（None）照跑。
/// daemon_installed：moonsaged 没装的新设备要先登记（要前门），叫用户去向导。
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn desktop_setup_with(
    force: bool,
    daemon_installed: bool,
    needed: impl FnOnce() -> Option<bool>,
    run: impl FnOnce() -> Outcome,
) -> Result<SetupRun, Text> {
    if !daemon_installed {
        return Err(Text::plain("moonsage.linuxDesktop.setup.notInstalled"));
    }
    if !force && needed() == Some(false) {
        return Ok(SetupRun::Skipped);
    }
    match run() {
        Outcome::Done(out) => Ok(SetupRun::Ran(out)),
        Outcome::Cancelled => Err(Text::plain("moonsage.linuxDesktop.setup.cancelled")),
        Outcome::Failed(e) => Err(e),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::moonsage::tray_text::tests::render_in;
    use clash_verge_service_ipc::{CoreInspection, ProtocolInfo};

    fn parse(code: Option<i32>, out: &str) -> Result<DesktopCheck, String> {
        zh(parse_check(code, out, ""))
    }

    fn zh<T>(r: Result<T, Text>) -> Result<T, String> {
        r.map_err(|t| render_in("zh", &t))
    }

    // 装了 deb、还没走向导的样子：moonsaged 0.6.0 脚本装的，Verge 的服务在
    const THINKPAD: &str = "moonsaged=0.6.0-61e2735\npackage=0.6.1-abc1234\ndesktop=no\nboot_unit=no\nservice=no\nverge_service=yes\ntodo=moonsaged,desktop,boot_unit,service\n";

    #[test]
    fn parse_old_install() {
        let c = parse(Some(4), THINKPAD).unwrap();
        assert_eq!(c.moonsaged.as_deref(), Some("0.6.0-61e2735"));
        assert_eq!(c.package, "0.6.1-abc1234");
        assert_eq!(c.desktop, "no");
        assert!(!c.boot_unit && !c.service && c.verge_service);
        assert_eq!(c.todo, ["moonsaged", "desktop", "boot_unit", "service"]);
        assert!(c.notes.is_empty());
        assert_eq!(linux_offer(&c), Offer::Upgrade);
    }

    #[test]
    fn parse_done_and_notes() {
        let done = "moonsaged=0.6.1-abc1234\npackage=0.6.1-abc1234\ndesktop=yes\nboot_unit=yes\nservice=yes\nverge_service=no\ntodo=\n";
        let c = parse(Some(0), done).unwrap();
        assert!(c.todo.is_empty());
        assert_eq!(linux_offer(&c), Offer::Nothing);
        let bad = "moonsaged=0.6.1-abc1234\npackage=0.6.1-abc1234\ndesktop=bad\nboot_unit=yes\nservice=yes\nverge_service=no\ntodo=desktop\n! /etc/moonsage/desktop.json 读不懂（坏 JSON）：重跑一遍设置会重写它\n";
        let c = parse(Some(4), bad).unwrap();
        assert_eq!(c.desktop, "bad");
        assert_eq!(
            c.notes,
            ["/etc/moonsage/desktop.json 读不懂（坏 JSON）：重跑一遍设置会重写它"]
        );
        assert_eq!(linux_offer(&c), Offer::Setup);
    }

    #[test]
    fn offers() {
        let base = parse(Some(4), THINKPAD).unwrap();
        // 没装 moonsaged：Install
        let fresh = DesktopCheck {
            moonsaged: None,
            todo: vec![
                "moonsaged".into(),
                "desktop".into(),
                "boot_unit".into(),
                "service".into(),
            ],
            ..base.clone()
        };
        assert_eq!(linux_offer(&fresh), Offer::Install);
        // 版本数字一样、提交不同：换成
        let replace = DesktopCheck {
            moonsaged: Some("0.6.1-0000000".into()),
            todo: vec!["moonsaged".into()],
            ..base.clone()
        };
        assert_eq!(linux_offer(&replace), Offer::Replace);
        // 只差特权服务（moonsaged 一样）：完成设置
        let svc = DesktopCheck {
            moonsaged: Some("0.6.1-abc1234".into()),
            todo: vec!["service".into()],
            ..base
        };
        assert_eq!(linux_offer(&svc), Offer::Setup);
    }

    // 107：读不到 desktop.json 时 desktop=unknown、不进 todo，另起一行「! 」：照「不用做」，那行给人看，不弹框
    #[test]
    fn unknown_desktop() {
        let out = "moonsaged=0.6.0-5e59aa6\npackage=0.6.0-5e59aa6\ndesktop=unknown\nboot_unit=yes\nservice=yes\nverge_service=yes\ntodo=\n! 读不到 /etc/moonsage/desktop.json（目录不给普通用户进）：要看就 sudo cat\n";
        let c = parse(Some(0), out).unwrap();
        assert_eq!(c.desktop, "unknown");
        assert_eq!(linux_offer(&c), Offer::Nothing);
        assert_eq!(c.notes.len(), 1);
        // 还差别的（特权服务）时照给按钮，那行照样带着
        let out2 = out
            .replace("service=yes", "service=no")
            .replace("todo=\n", "todo=service\n");
        let c = parse(Some(4), &out2).unwrap();
        assert_eq!(linux_offer(&c), Offer::Setup);
        assert_eq!(c.notes.len(), 1);
    }

    // 退出码 1、2 和读不懂的：回给用户看的那句，不当成「都好了」
    #[test]
    fn failures() {
        let e = parse(Some(1), "! 读不了安装包里的 VERSION：no such file\n").unwrap_err();
        assert!(e.contains("VERSION"), "{e}");
        let e = parse(Some(2), "").unwrap_err();
        assert!(e.contains("重装"), "{e}");
        assert!(parse(None, THINKPAD).is_err());
        assert!(parse(Some(7), THINKPAD).is_err());
        // 退 0 却还列着要做的、退 4 却什么都不用做：对不上，不信
        assert!(parse(Some(0), THINKPAD).is_err());
        assert!(
            parse(
                Some(4),
                "moonsaged=none\npackage=1\ndesktop=no\nboot_unit=no\nservice=no\nverge_service=no\ntodo=\n"
            )
            .is_err()
        );
        // 缺键
        assert!(parse(Some(4), "todo=service\n").is_err());
    }

    // 审查低 5：说不出原因时带上 stderr 最后一行；有「! 」行时照用「! 」行
    #[test]
    fn stderr_when_no_notes() {
        let e = zh(parse_check(
            Some(1),
            "",
            "panic: runtime error\n\tgoroutine 1\nexit status 2\n\n",
        ))
        .unwrap_err();
        assert!(e.ends_with("：exit status 2"), "{e}");
        let e = zh(parse_check(
            Some(127),
            "",
            "moonsage: error while loading shared libraries: libc.so.6\n",
        ))
        .unwrap_err();
        assert!(e.contains("退出码 127") && e.contains("libc.so.6"), "{e}");
        let e = zh(parse_check(None, "", "killed\n")).unwrap_err();
        assert!(e.contains("信号") && e.ends_with("killed"), "{e}");
        let e = zh(parse_check(
            Some(1),
            "! 读不了安装包里的 VERSION：no such file\n",
            "something else\n",
        ))
        .unwrap_err();
        assert!(e.contains("VERSION") && !e.contains("something else"), "{e}");
        // stderr 空：照原来那句
        assert_eq!(
            zh(parse_check(Some(9), "", "")).unwrap_err(),
            "核不了现在的样子（desktop-setup --check 退出码 9）"
        );
    }

    const SVC: &str = "aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11aa11";
    const CORE: &str = "bb22bb22bb22bb22bb22bb22bb22bb22bb22bb22bb22bb22bb22bb22bb22bb22";

    fn status(service: &str, core: CoreAvailability) -> InstallationStatus {
        InstallationStatus {
            service_sha256: service.into(),
            protocol: ProtocolInfo::current(),
            cores: vec![CoreInspection {
                name: "moonsage-mihomo".into(),
                availability: core,
            }],
            core_busy: false,
        }
    }

    fn reqs() -> Vec<CoreRequirement> {
        vec![CoreRequirement {
            name: "moonsage-mihomo".into(),
            sha256: Some(CORE.into()),
        }]
    }

    // 审查中 1：--check 退 0、todo 空，特权服务回的服务程序摘要或内核和包里的不同 → 给「完成设置」，那句进 notes
    #[test]
    fn stale_service_offers_setup() {
        let done = parse(
            Some(0),
            "moonsaged=0.6.1-abc1234\npackage=0.6.1-abc1234\ndesktop=yes\nboot_unit=yes\nservice=yes\nverge_service=no\ntodo=\n",
        )
        .unwrap();
        assert_eq!(linux_offer(&done), Offer::Nothing);
        // 一样：不给
        assert_eq!(
            service_fresh(&status(SVC, CoreAvailability::Ready), SVC, &reqs()),
            ServiceFresh::Same
        );
        // 大写的摘要也认是一样
        assert_eq!(
            service_fresh(
                &status(&SVC.to_ascii_uppercase(), CoreAvailability::Ready),
                SVC,
                &reqs()
            ),
            ServiceFresh::Same
        );
        // 服务程序换了
        let why = stale_why(service_fresh(&status("cc33", CoreAvailability::Ready), SVC, &reqs()));
        assert!(why.contains("服务的程序"), "{why}");
        // 内核换了、没了、被拒
        for core in [
            CoreAvailability::DigestMismatch,
            CoreAvailability::Missing,
            CoreAvailability::Rejected { reason: "x".into() },
        ] {
            let why = stale_why(service_fresh(&status(SVC, core), SVC, &reqs()));
            assert!(why.contains("上网内核 moonsage-mihomo"), "{why}");
        }
        // 协议版本对不上
        let mut old = status(SVC, CoreAvailability::Ready);
        old.protocol.build_version = "0.0.0-old".into();
        assert!(stale_why(service_fresh(&old, SVC, &reqs())).contains("版本"));

        let mut notes = done.notes.clone();
        let stale = service_fresh(&status("cc33", CoreAvailability::Ready), SVC, &reqs());
        assert_eq!(with_stale(linux_offer(&done), &stale, &mut notes), Offer::Setup);
        assert_eq!(notes.len(), 1);
        // 本来就给「升级」的照给，那句照样带上
        let mut notes = Vec::new();
        assert_eq!(
            with_stale(Offer::Upgrade, &ServiceFresh::Stale(Text::raw("x")), &mut notes),
            Offer::Upgrade
        );
        assert_eq!(notes, ["x"]);
        // 一样、说不准：不动，不凭空给按钮
        for fresh in [ServiceFresh::Same, ServiceFresh::Unknown] {
            let mut notes = Vec::new();
            assert_eq!(with_stale(Offer::Nothing, &fresh, &mut notes), Offer::Nothing);
            assert!(notes.is_empty());
        }
    }

    fn stale_why(f: ServiceFresh) -> String {
        match f {
            ServiceFresh::Stale(why) => render_in("zh", &why),
            other => panic!("该是 Stale：{other:?}"),
        }
    }

    // advisor 复核：「装」那次只有 --check 都好了、特权服务明说一样才不弹框；问不到（服务没起、超时）照跑
    #[test]
    fn setup_needed_skips_only_on_a_positive_same() {
        let done = parse(
            Some(0),
            "moonsaged=0.6.1-abc1234\npackage=0.6.1-abc1234\ndesktop=yes\nboot_unit=yes\nservice=yes\nverge_service=no\ntodo=\n",
        )
        .unwrap();
        assert_eq!(setup_needed(&done, &ServiceFresh::Same), Some(false));
        assert_eq!(setup_needed(&done, &ServiceFresh::Stale(Text::plain("x"))), Some(true));
        assert_eq!(setup_needed(&done, &ServiceFresh::Unknown), None);
        let todo = DesktopCheck {
            todo: vec!["service".into()],
            ..done.clone()
        };
        for fresh in [ServiceFresh::Same, ServiceFresh::Unknown] {
            assert_eq!(setup_needed(&todo, &fresh), Some(true));
        }
        // 接上 desktop_setup_with：--check 都好了、特权服务问不到时，「装」照跑
        let ran = std::cell::Cell::new(0);
        let r = desktop_setup_with(
            false,
            true,
            || setup_needed(&done, &ServiceFresh::Unknown),
            || {
                ran.set(ran.get() + 1);
                Outcome::Done(String::new())
            },
        );
        assert_eq!((r, ran.get()), (Ok(SetupRun::Ran(String::new())), 1));
    }

    // 审查中 1：重装、修复（force）在 --check 说什么都不差时照样跑 desktop-setup；只有装才跳过
    #[test]
    fn reinstall_is_not_short_circuited() {
        use std::cell::Cell;
        let (asked, ran) = (Cell::new(0), Cell::new(0));
        let go = |force: bool, needed: Option<bool>| {
            desktop_setup_with(
                force,
                true,
                || {
                    asked.set(asked.get() + 1);
                    needed
                },
                || {
                    ran.set(ran.get() + 1);
                    Outcome::Done("ok".into())
                },
            )
        };
        // 装、都不差：不弹框
        assert_eq!(go(false, Some(false)), Ok(SetupRun::Skipped));
        assert_eq!((asked.get(), ran.get()), (1, 0));
        // 重装、修复、都不差：照跑一次，不先问
        assert_eq!(go(true, Some(false)), Ok(SetupRun::Ran("ok".into())));
        assert_eq!((asked.get(), ran.get()), (1, 1));
        // 装、差东西或问不出：跑
        assert_eq!(go(false, Some(true)), Ok(SetupRun::Ran("ok".into())));
        assert_eq!(go(false, None), Ok(SetupRun::Ran("ok".into())));
        assert_eq!(ran.get(), 3);
        // 没装 moonsaged：不弹框、叫去向导
        let e = zh(desktop_setup_with(true, false, || None, || unreachable!())).unwrap_err();
        assert!(e.contains("向导"), "{e}");
        // 取消、失败照实
        assert!(
            zh(desktop_setup_with(true, true, || None, || Outcome::Cancelled))
                .unwrap_err()
                .contains("取消")
        );
        assert_eq!(
            zh(desktop_setup_with(
                true,
                true,
                || None,
                || Outcome::Failed(Text::raw("坏了"))
            ))
            .unwrap_err(),
            "坏了"
        );
    }
}
