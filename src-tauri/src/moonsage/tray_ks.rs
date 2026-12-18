// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11（Z8k，Z8k 方案）。托盘「内网」一组里断网保护的两项，和临时直连时菜单栏图标旁的倒计时。
// 算什么都只看 poller 那一份快照（status 里的 killswitch），不另起一路问；种类照前端 killswitch-view.ts 的 describeKillswitch。
// 点了走设置页同一条路：同一条 sudo moonsage killswitch …、同一个认证框、同一个「没装系统服务先拦」（needsServiceFirst）；
// 要先拦时托盘没地方弹确认框，记一条待办、把主窗口叫出来，由前端在设置页弹那个框（tray-ks-confirm.tsx）。

use super::killswitch::KillswitchStatus;
use super::poller::{self, Snapshot};
use super::privileged::{self, Action, Ks, Outcome};
use super::tray_text::Text;
use crate::core::manager::RunningMode;
use crate::process::AsyncHandler;
use clash_verge_logging::{Type, logging};
use parking_lot::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub const TOGGLE_ID: &str = "moonsage_killswitch";
pub const EXTRA_ID: &str = "moonsage_killswitch_extra";

/// 临时直连离到点超过这么久当已到点（时钟往回跳过；同 moonsaged，设计 6.4）。
pub const PAUSE_MAX_MS: f64 = 120.0 * 60_000.0;
/// 托盘要先拦的待办过了这么久没被前端取走就作废（免得过很久打开窗口突然弹框）。
const CONFIRM_TTL: Duration = Duration::from_secs(60);

/// 种类，照 describeKillswitch（只要托盘用得着的几种）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// 关了或临时直连，规则却没撤掉
    Stuck,
    Paused,
    /// 开着；rules 是 core、blocked、none 都算（托盘不分）
    On,
    Off,
}

pub fn kind(ks: &KillswitchStatus) -> Kind {
    let rules_up = ks.rules == "core" || ks.rules == "blocked";
    match ks.state.as_str() {
        "on" => Kind::On,
        _ if rules_up => Kind::Stuck,
        "paused" => Kind::Paused,
        _ => Kind::Off,
    }
}

/// 第二项点了做什么。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extra {
    Pause,
    Resume,
}

/// 「断网保护」勾选那一项。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toggle {
    pub text: Text,
    pub checked: bool,
    pub enabled: bool,
}

/// 断网保护的两项：勾选，和开着时的「临时直连 5 分钟」或临时直连中的「几点恢复 · 点此现在恢复」。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Menu {
    pub toggle: Toggle,
    pub extra: Option<(Text, Extra)>,
}

/// 从快照算这两项。busy：托盘点的命令还在等认证或在跑，两项都先灰掉。
pub fn menu(s: &Snapshot, busy: bool) -> Menu {
    let gray = |key| Menu {
        toggle: Toggle {
            text: Text::plain(key),
            checked: false,
            enabled: false,
        },
        extra: None,
    };
    let Some(st) = &s.status else {
        return gray("moonsage.tray.ks.unreachable");
    };
    let Some(ks) = &st.killswitch else {
        // 登记模式下 status 不带这一块；平常模式不带是 moonsaged 太旧
        return gray(if st.enroll.is_some() {
            "moonsage.tray.ks.enroll"
        } else {
            "moonsage.tray.ks.outdated"
        });
    };
    let k = kind(ks);
    if ks.gate.as_deref() == Some("no_proxy") && ks.state == "off" {
        return gray("moonsage.tray.ks.noProxy");
    }
    let extra = match k {
        Kind::On => Some((Text::plain("moonsage.tray.ks.pause"), Extra::Pause)),
        Kind::Paused => Some((
            match ks.paused_until.and_then(clock) {
                Some(t) => Text::with("moonsage.tray.ks.resumeAt", "time", t),
                None => Text::plain("moonsage.tray.ks.resumeNoTime"),
            },
            Extra::Resume,
        )),
        Kind::Stuck | Kind::Off => None,
    };
    Menu {
        toggle: Toggle {
            text: Text::plain(if ks.gate.as_deref() == Some("no_proxy") {
                "moonsage.tray.ks.proxyRemoved"
            } else {
                "moonsage.tray.ks.name"
            }),
            // 没撤掉的照记下的状态勾，同设置页的开关
            checked: match k {
                Kind::Stuck => ks.state != "off",
                Kind::Off => false,
                Kind::On | Kind::Paused => true,
            },
            enabled: !busy,
        },
        extra,
    }
}

/// Linux（92 E9）：XFCE、GNOME 的托盘不显示图标旁的字（100 探路 T2、T4：Ayatana 的 label 给了也不画），倒计时放进菜单里
/// 「几点恢复」那一项的字里。left 是 countdown 算的 m:ss；不在临时直连、没算出来就原样。
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn with_countdown(mut m: Menu, left: Option<&str>) -> Menu {
    if let (Some((text, Extra::Resume)), Some(left)) = (&mut m.extra, left) {
        *text = match text.args.iter().find(|(k, _)| *k == "time").map(|(_, v)| v.clone()) {
            Some(time) => Text {
                key: "moonsage.tray.ks.resumeIn",
                args: vec![("left", left.to_owned()), ("time", time)],
            },
            None => Text::with("moonsage.tray.ks.resumeInNoTime", "left", left),
        };
    }
    m
}

/// Windows 托盘提示文字第一行的倒计时（Z9c C8：Windows 托盘没有标题）。
#[cfg_attr(not(windows), allow(dead_code))]
pub fn countdown_line(left: &str) -> String {
    super::tray_text::Text::with("moonsage.tray.tip.countdown", "left", left).render()
}

/// 菜单栏图标旁的倒计时（m:ss）：只在临时直连中、离到点 0–120 分钟时有。按墙上时间算，取整同前端 countdown（往下取整）。
pub fn countdown(s: &Snapshot, now_ms: f64) -> Option<String> {
    let ks = s.status.as_ref()?.killswitch.as_ref()?;
    if kind(ks) != Kind::Paused {
        return None;
    }
    let left = ks.paused_until? - now_ms;
    if left <= 0.0 || left > PAUSE_MAX_MS {
        return None;
    }
    let secs = (left / 1000.0).floor() as u64;
    Some(format!("{}:{:02}", secs / 60, secs % 60))
}

/// 没装系统服务时打开之前先拦，同前端 needsServiceFirst：内核以 sidecar 跑，或者没在跑、系统服务也用不了。
pub const fn needs_service_first(mode: RunningMode, service_usable: bool) -> bool {
    match mode {
        RunningMode::Sidecar => true,
        RunningMode::NotRunning => !service_usable,
        RunningMode::Service => false,
    }
}

/// 点了以后做什么。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Click {
    /// 灰着、或命令还没办完：什么都不做（勾回到快照的样子）
    Ignore,
    /// 叫主窗口在设置页弹「没装系统服务」的确认框
    Confirm,
    Run(Cmd),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cmd {
    On,
    Off,
    Pause,
    /// 临时直连中提前恢复：跑 on（方案 D7）；不拦，那时本来就开着
    Resume,
}

/// 点的那一刻照快照定发什么，不看菜单项自己的勾（macOS 点了会先自己翻）。
pub fn click(id: &str, s: &Snapshot, busy: bool, service_first: bool) -> Click {
    let m = menu(s, busy);
    match id {
        TOGGLE_ID if m.toggle.enabled => {
            if m.toggle.checked {
                Click::Run(Cmd::Off)
            } else if service_first {
                Click::Confirm
            } else {
                Click::Run(Cmd::On)
            }
        }
        EXTRA_ID if !busy => match m.extra {
            Some((_, Extra::Pause)) => Click::Run(Cmd::Pause),
            Some((_, Extra::Resume)) => Click::Run(Cmd::Resume),
            None => Click::Ignore,
        },
        _ => Click::Ignore,
    }
}

/// 毫秒 → 本地时间「15:35」。
pub fn clock(ms: f64) -> Option<String> {
    use chrono::TimeZone as _;
    chrono::Local
        .timestamp_millis_opt(ms as i64)
        .single()
        .map(|t| t.format("%H:%M").to_string())
}

static BUSY: AtomicBool = AtomicBool::new(false);
static CONFIRM: Mutex<Option<Instant>> = Mutex::new(None);

pub fn busy() -> bool {
    BUSY.load(Ordering::Relaxed)
}

/// 前端来取：托盘刚要求在设置页弹确认框就回 true，取一次就清。
pub fn take_confirm() -> bool {
    CONFIRM.lock().take().is_some_and(|at| at.elapsed() < CONFIRM_TTL)
}

/// 点了断网保护的一项：是就处理、回 true。
pub fn handle(id: &str) -> bool {
    if id != TOGGLE_ID && id != EXTRA_ID {
        return false;
    }
    let state = crate::core::runstate::RUN_STATE.state();
    let act = click(
        id,
        &poller::snapshot(),
        busy(),
        needs_service_first(state.mode, state.service_usable()),
    );
    match act {
        Click::Ignore => redraw(),
        Click::Confirm => {
            *CONFIRM.lock() = Some(Instant::now());
            redraw();
            AsyncHandler::spawn(|| async {
                crate::utils::window_manager::WindowManager::show_main_window().await;
            });
        }
        Click::Run(cmd) => run(cmd),
    }
    true
}

/// 勾先回到快照的样子（macOS 点了会先自己翻），不等命令。
fn redraw() {
    AsyncHandler::spawn(|| async {
        crate::core::tray::Tray::global().update_menu_and_icon().await;
    });
}

fn run(cmd: Cmd) {
    if BUSY.swap(true, Ordering::SeqCst) {
        return redraw();
    }
    redraw();
    AsyncHandler::spawn(move || async move {
        let ks = match cmd {
            Cmd::On | Cmd::Resume => Ks::On,
            Cmd::Off => Ks::Off,
            Cmd::Pause => Ks::Pause,
        };
        let out = AsyncHandler::spawn_blocking(move || privileged::run(Action::Killswitch(ks))).await;
        match out {
            Ok(Outcome::Done(_)) => poller::poke(),
            Ok(Outcome::Cancelled) => {}
            // 照设置页：原文（带修法）照说；托盘这边走系统通知。退 1 也可能办成了（例外表不合格时 on 照开），
            // 所以通知不说「没开成」，叫看托盘的勾；现状照 status 跟上
            Ok(Outcome::Failed(e)) => {
                poller::poke();
                fail(failed_text(cmd, e.render()));
            }
            Err(e) => fail(Text::with("moonsage.tray.ks.notify.notRun", "error", e.to_string())),
        }
        BUSY.store(false, Ordering::SeqCst);
        crate::core::tray::Tray::global().update_menu_and_icon().await;
    });
}

pub fn failed_text(cmd: Cmd, error: String) -> Text {
    let key = match cmd {
        Cmd::On => "moonsage.tray.ks.notify.on",
        Cmd::Off => "moonsage.tray.ks.notify.off",
        Cmd::Pause => "moonsage.tray.ks.notify.pause",
        Cmd::Resume => "moonsage.tray.ks.notify.resume",
    };
    Text::with(key, "error", error.trim().to_owned())
}

/// 系统通知；通知没授权时看不到，日志里同样记一行。
fn fail(body: Text) {
    use tauri_plugin_notification::NotificationExt as _;
    let body = body.render();
    logging!(warn, Type::Tray, "Kill switch (tray): {body}");
    if let Err(e) = crate::core::handle::Handle::app_handle()
        .notification()
        .builder()
        .title(Text::plain("moonsage.tray.ks.notify.title").render())
        .body(body)
        .show()
    {
        logging!(warn, Type::Tray, "System notification was not sent: {e}");
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::moonsage::ctl::{EnrollStatus, Status};
    use crate::moonsage::poller::ErrorView;
    use crate::moonsage::tray_state::TrayState;
    use crate::moonsage::tray_text::tests::render_in;

    // 样本里的「现在」：2026-11-17T09:31:00Z；killswitch-paused.json 的到点是 T0 + 4 分 30 秒
    const T0: f64 = 1_794_907_860_000.0;
    const UNTIL: f64 = T0 + 270_000.0;

    fn ks(name: &str) -> KillswitchStatus {
        #[derive(serde::Deserialize)]
        struct R {
            killswitch: KillswitchStatus,
        }
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src/moonsage/testdata")
            .join(name);
        serde_json::from_str::<R>(&std::fs::read_to_string(path).unwrap())
            .unwrap()
            .killswitch
    }

    fn snap(ks: Option<KillswitchStatus>) -> Snapshot {
        Snapshot {
            service_update: None,
            status: Some(Status {
                killswitch: ks,
                ..Status::default()
            }),
            error: None,
            tray: TrayState::Udp,
            at: T0,
        }
    }

    fn with(name: &str, state: &str, rules: &str) -> Snapshot {
        let mut k = ks(name);
        k.state = state.into();
        k.rules = rules.into();
        snap(Some(k))
    }

    fn gone() -> Snapshot {
        Snapshot {
            service_update: None,
            status: None,
            error: Some(ErrorView {
                kind: "not_running".into(),
                message: "moonsaged 没装或没在跑".into(),
            }),
            tray: TrayState::Down,
            at: T0,
        }
    }

    fn toggle(s: &Snapshot) -> (&'static str, bool, bool) {
        let m = menu(s, false);
        (m.toggle.text.key, m.toggle.checked, m.toggle.enabled)
    }

    fn extra(s: &Snapshot) -> Option<Extra> {
        menu(s, false).extra.map(|(_, e)| e)
    }

    // 边界：没有 killswitch 块（旧版、登记中）、连不上
    #[test]
    fn gray_when_unknown() {
        assert_eq!(toggle(&gone()), ("moonsage.tray.ks.unreachable", false, false));
        let mut not_yet = gone();
        not_yet.error = None; // 还没问过
        assert_eq!(toggle(&not_yet), ("moonsage.tray.ks.unreachable", false, false));
        assert_eq!(toggle(&snap(None)), ("moonsage.tray.ks.outdated", false, false));
        let mut enroll = snap(None);
        enroll.status.as_mut().unwrap().enroll = Some(EnrollStatus::default());
        assert_eq!(toggle(&enroll), ("moonsage.tray.ks.enroll", false, false));
        for s in [gone(), snap(None), enroll] {
            assert_eq!(extra(&s), None);
            assert_eq!(click(TOGGLE_ID, &s, false, false), Click::Ignore);
            assert_eq!(click(EXTRA_ID, &s, false, false), Click::Ignore);
        }
        assert_eq!(
            render_in("zh", &menu(&gone(), false).toggle.text),
            "断网保护（连不上 moonsaged，不知道开没开）"
        );
    }

    // 每份金样本：勾、能不能点、第二项
    #[test]
    fn golden_samples() {
        let on = "moonsage.tray.ks.name";
        for (name, checked, ex) in [
            ("killswitch-never.json", false, None),
            ("killswitch-on-core.json", true, Some(Extra::Pause)),
            ("killswitch-on-nocore.json", true, Some(Extra::Pause)),
            ("killswitch-load-error.json", true, Some(Extra::Pause)),
            ("killswitch-other-anchor.json", true, Some(Extra::Pause)),
            ("killswitch-paused.json", true, Some(Extra::Resume)),
        ] {
            let s = snap(Some(ks(name)));
            assert_eq!(toggle(&s), (on, checked, true), "{name}");
            assert_eq!(extra(&s), ex, "{name}");
        }
    }

    // stuck：关了、临时直连，规则却没撤掉——勾照记下的状态，不给临时直连
    #[test]
    fn stuck() {
        let n = "killswitch-on-nocore.json";
        assert_eq!(
            toggle(&with(n, "off", "blocked")),
            ("moonsage.tray.ks.name", false, true)
        );
        assert_eq!(
            toggle(&with(n, "paused", "core")),
            ("moonsage.tray.ks.name", true, true)
        );
        assert_eq!(extra(&with(n, "paused", "blocked")), None);
        assert_eq!(countdown(&with(n, "paused", "blocked"), T0), None);
        // 关着却挡着：点一下是开（同设置页的开关），moonsaged 那边会照开处理
        assert_eq!(
            click(TOGGLE_ID, &with(n, "off", "blocked"), false, false),
            Click::Run(Cmd::On)
        );
        assert_eq!(
            click(TOGGLE_ID, &with(n, "paused", "core"), false, false),
            Click::Run(Cmd::Off)
        );
    }

    #[test]
    fn clicks() {
        let off = snap(Some(ks("killswitch-never.json")));
        let on = snap(Some(ks("killswitch-on-core.json")));
        let paused = snap(Some(ks("killswitch-paused.json")));
        assert_eq!(click(TOGGLE_ID, &off, false, false), Click::Run(Cmd::On));
        // needsServiceFirst：打开之前先拦，叫主窗口弹框
        assert_eq!(click(TOGGLE_ID, &off, false, true), Click::Confirm);
        // 关、临时直连、现在恢复都不拦
        assert_eq!(click(TOGGLE_ID, &on, false, true), Click::Run(Cmd::Off));
        assert_eq!(click(EXTRA_ID, &on, false, true), Click::Run(Cmd::Pause));
        assert_eq!(click(EXTRA_ID, &paused, false, true), Click::Run(Cmd::Resume));
        assert_eq!(click(TOGGLE_ID, &paused, false, true), Click::Run(Cmd::Off));
        // 关着没有第二项
        assert_eq!(click(EXTRA_ID, &off, false, false), Click::Ignore);
        // 上一条还在等认证：都不理，两项灰掉
        assert_eq!(click(TOGGLE_ID, &off, true, false), Click::Ignore);
        assert_eq!(click(EXTRA_ID, &on, true, false), Click::Ignore);
        assert!(!menu(&on, true).toggle.enabled);
        // 别人的 id 不是这里的
        assert_eq!(click("tray_dashboard", &on, false, false), Click::Ignore);
        assert!(!handle("tray_dashboard"));
    }

    #[test]
    fn service_first_like_frontend() {
        assert!(needs_service_first(RunningMode::Sidecar, true));
        assert!(needs_service_first(RunningMode::Sidecar, false));
        assert!(needs_service_first(RunningMode::NotRunning, false));
        assert!(!needs_service_first(RunningMode::NotRunning, true));
        assert!(!needs_service_first(RunningMode::Service, false));
    }

    #[test]
    fn extra_texts() {
        let paused = snap(Some(ks("killswitch-paused.json")));
        let (t, _) = menu(&paused, false).extra.unwrap();
        let time = clock(UNTIL).unwrap();
        assert_eq!(t, Text::with("moonsage.tray.ks.resumeAt", "time", time.clone()));
        assert_eq!(
            render_in("zh", &t),
            format!("临时直连中，{time} 自动恢复 · 点此现在恢复")
        );
        let mut k = ks("killswitch-paused.json");
        k.paused_until = None;
        let (t, e) = menu(&snap(Some(k)), false).extra.unwrap();
        assert_eq!((t.key, e), ("moonsage.tray.ks.resumeNoTime", Extra::Resume));
        let on = snap(Some(ks("killswitch-on-core.json")));
        assert_eq!(render_in("zh", &menu(&on, false).extra.unwrap().0), "临时直连 5 分钟");
        assert_eq!(
            render_in("en", &menu(&on, false).extra.unwrap().0),
            "Go direct for 5 minutes"
        );
    }

    // 92 E9：Linux 的倒计时进菜单那一项的字；开着、关着不动
    #[test]
    fn countdown_in_menu_text() {
        let paused = snap(Some(ks("killswitch-paused.json")));
        let m = with_countdown(menu(&paused, false), Some("4:30"));
        let (t, e) = m.extra.unwrap();
        assert_eq!((t.key, e), ("moonsage.tray.ks.resumeIn", Extra::Resume));
        let zh = render_in("zh", &t);
        assert!(zh.contains("4:30") && zh.contains("点此现在恢复"), "{zh}");
        let mut k = ks("killswitch-paused.json");
        k.paused_until = None;
        let (t, _) = with_countdown(menu(&snap(Some(k)), false), Some("1:00")).extra.unwrap();
        assert_eq!(t.key, "moonsage.tray.ks.resumeInNoTime");
        assert!(render_in("en", &t).contains("1:00"));
        let on = snap(Some(ks("killswitch-on-core.json")));
        assert_eq!(with_countdown(menu(&on, false), Some("4:30")), menu(&on, false));
        assert_eq!(with_countdown(menu(&paused, false), None), menu(&paused, false));
    }

    // 倒计时：paused 刚开始、剩 1 秒、刚好到点、已过点、时钟往回跳、别的状态
    #[test]
    fn countdown_edges() {
        let paused = snap(Some(ks("killswitch-paused.json")));
        assert_eq!(countdown(&paused, UNTIL - 300_000.0).as_deref(), Some("5:00")); // 刚开始
        assert_eq!(countdown(&paused, UNTIL - 299_999.0).as_deref(), Some("4:59"));
        assert_eq!(countdown(&paused, T0).as_deref(), Some("4:30"));
        assert_eq!(countdown(&paused, UNTIL - 1_000.0).as_deref(), Some("0:01")); // 剩 1 秒
        assert_eq!(countdown(&paused, UNTIL - 1.0).as_deref(), Some("0:00"));
        assert_eq!(countdown(&paused, UNTIL), None); // 到点
        assert_eq!(countdown(&paused, UNTIL + 60_000.0), None); // 已过点、status 还没跟上
        // 时钟往回跳了 1 小时：照墙上时间说还剩 65 分钟
        assert_eq!(countdown(&paused, UNTIL - 3_900_000.0).as_deref(), Some("65:00"));
        // 往回跳过 120 分钟：moonsaged 当已到点，这里也不显示
        assert_eq!(countdown(&paused, UNTIL - PAUSE_MAX_MS), Some("120:00".into()));
        assert_eq!(countdown(&paused, UNTIL - PAUSE_MAX_MS - 1.0), None);
        // 没到点时刻、不在临时直连、没有这一块、连不上
        let mut k = ks("killswitch-paused.json");
        k.paused_until = None;
        assert_eq!(countdown(&snap(Some(k)), T0), None);
        assert_eq!(countdown(&snap(Some(ks("killswitch-on-core.json"))), T0), None);
        assert_eq!(countdown(&snap(Some(ks("killswitch-never.json"))), T0), None);
        assert_eq!(countdown(&snap(None), T0), None);
        assert_eq!(countdown(&gone(), T0), None);
    }

    #[test]
    fn failure_text_keeps_original() {
        let t = failed_text(
            Cmd::On,
            "moonsage killswitch：例外表组可写；修法：sudo chmod 644 /etc/moonsage/killswitch-allow.conf\n".into(),
        );
        assert_eq!(
            render_in("zh", &t),
            "开断网保护时报了错，开没开看托盘的勾：moonsage killswitch：例外表组可写；修法：sudo chmod 644 /etc/moonsage/killswitch-allow.conf"
        );
        assert_eq!(
            failed_text(Cmd::Resume, "x".into()).key,
            "moonsage.tray.ks.notify.resume"
        );
        assert_eq!(failed_text(Cmd::Pause, "x".into()).key, "moonsage.tray.ks.notify.pause");
        assert_eq!(failed_text(Cmd::Off, "x".into()).key, "moonsage.tray.ks.notify.off");
    }

    #[test]
    fn confirm_is_taken_once() {
        *CONFIRM.lock() = Some(Instant::now());
        assert!(take_confirm());
        assert!(!take_confirm());
        *CONFIRM.lock() = Instant::now().checked_sub(CONFIRM_TTL + Duration::from_secs(1));
        assert!(!take_confirm());
    }
}
