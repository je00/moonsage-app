// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。断网保护（Z8h，Z8h 方案）：moonsaged 现状里 killswitch 那一块，和托盘提示里那一句。
// 字段照 moonsage 仓库 client/internal/ctl/killswitch.go（Z8b 方案第六节）。App 只读这一块（每 2 秒随 status 来）；
// 改状态的（开、关、临时直连、改手写例外）都弹管理员认证跑 sudo moonsage killswitch …，拼命令在 privileged.rs。

use super::ctl::{go_time, null_vec};
use super::poller::Snapshot;
use super::tray_ks::clock;
use super::tray_text::Text;
use serde::{Deserialize, Serialize};

/// 认出来的上网内核（moonsaged 自己在进程表里认：两个 uid 都是 0、名字在名单里）。
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize, specta::Type)]
#[serde(default)]
pub struct KsCore {
    pub pid: i32,
    pub name: String,
    /// 认出它的时刻
    #[serde(deserialize_with = "go_time")]
    #[specta(type = Option<f64>)]
    pub since: Option<f64>,
}

/// 外网出口：发往 1.1.1.1 的路由走哪张网卡、是不是隧道（排查「开着 App 却上不了网」先看它）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize, specta::Type)]
#[serde(default)]
pub struct KsEgress {
    pub interface: String,
    pub tunnel: bool,
}

/// 一条直连例外：自动的来自档案，手写的来自 /etc/moonsage/killswitch-allow.conf。
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize, specta::Type)]
#[serde(default)]
pub struct KsException {
    /// auto、manual
    pub source: String,
    pub domain: String,
    pub port: u16,
    /// tcp、udp
    pub proto: String,
    /// pf 表里放的地址；空是还没有地址，这条暂时不通
    #[serde(deserialize_with = "null_vec")]
    #[specta(type = Vec<String>)]
    pub addrs: Vec<String>,
    /// 地址从哪来：doh、cache（上次的结果）、seed（初始值）、ip（本身就是 IP）
    pub from: String,
    /// 上次 DoH 解析成的时刻
    #[serde(deserialize_with = "go_time")]
    #[specta(type = Option<f64>)]
    pub resolved: Option<f64>,
}

/// 断网保护的现状（Go 的 ctl.KillswitchStatus）。
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize, specta::Type)]
#[serde(default)]
pub struct KillswitchStatus {
    /// on、off、paused
    pub state: String,
    pub gate: Option<String>,
    /// 临时直连到点的时刻；没在临时直连是 None
    #[serde(deserialize_with = "go_time")]
    #[specta(type = Option<f64>)]
    pub paused_until: Option<f64>,
    /// pf 里是哪份：core（内核在跑，放内核直连）、blocked（内核不在）、none（没加载）
    pub rules: String,
    pub core: Option<KsCore>,
    /// 认内核用的名单
    #[serde(deserialize_with = "null_vec")]
    #[specta(type = Vec<String>)]
    pub core_names: Vec<String>,
    pub pf_enabled: bool,
    /// utun0–15 以外此刻放行的隧道网卡
    #[serde(deserialize_with = "null_vec")]
    #[specta(type = Vec<String>)]
    pub tunnels: Vec<String>,
    pub egress: Option<KsEgress>,
    /// 物理网卡
    pub physical: String,
    /// 开着时只许走隧道的内网网段
    #[serde(deserialize_with = "null_vec")]
    #[specta(type = Vec<String>)]
    pub awg_cidrs: Vec<String>,
    #[serde(deserialize_with = "null_vec")]
    #[specta(type = Vec<KsException>)]
    pub exceptions: Vec<KsException>,
    /// 另一套断网保护还加载着时是它的 anchor 名
    pub other_anchor: String,
    /// 最近一次 5 秒核对的时刻
    #[serde(deserialize_with = "go_time")]
    #[specta(type = Option<f64>)]
    pub checked: Option<f64>,
    /// 最近一次加载或核对出的错，原文
    pub error: String,
}

/// 托盘提示里加的那一句：开着却断着外网、规则没加上、临时直连中才有；别的时候 None（提示照上游）。
/// 文字照 App 的语言（Z8k 起走 i18n，键在 tray_tip_text）。
pub fn tray_tip(s: &Snapshot) -> Option<String> {
    tray_tip_text(s).map(|t| t.render())
}

pub fn tray_tip_text(s: &Snapshot) -> Option<Text> {
    let ks = s.status.as_ref()?.killswitch.as_ref()?;
    match (ks.state.as_str(), ks.rules.as_str()) {
        ("on", "blocked") => Some(Text::plain("moonsage.tray.tip.blocked")),
        ("on", "none") => Some(Text::plain("moonsage.tray.tip.notLoaded")),
        // Z8b：关了或临时直连，规则却没撤掉（撤不掉照实报）
        ("off" | "paused", "core" | "blocked") => Some(Text::plain("moonsage.tray.tip.stuck")),
        ("paused", _) => Some(match ks.paused_until.and_then(clock) {
            Some(t) => Text::with("moonsage.tray.tip.paused", "time", t),
            None => Text::plain("moonsage.tray.tip.pausedNoTime"),
        }),
        _ => None,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::moonsage::ctl::{Response, Status};
    use crate::moonsage::tray_state::TrayState;
    use crate::moonsage::tray_text::tests::render_in;

    fn tip(s: &Snapshot) -> Option<String> {
        tray_tip_text(s).map(|t| render_in("zh", &t))
    }

    // 样本里的「现在」：2026-11-17T09:31:00Z（Go golden_test.go 的 t0）
    const T0: f64 = 1_794_907_860_000.0;

    fn sample(name: &str) -> String {
        std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("src/moonsage/testdata")
                .join(name),
        )
        .unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    /// killswitch 命令回话里的那一块（App 不发这条命令，只拿样本核字段：同一块也在 status 里）。
    fn ks(name: &str) -> KillswitchStatus {
        #[derive(Deserialize)]
        struct R {
            killswitch: KillswitchStatus,
        }
        serde_json::from_str::<R>(&sample(name))
            .unwrap_or_else(|e| panic!("{name}: {e}"))
            .killswitch
    }

    fn status(name: &str) -> Status {
        serde_json::from_str::<Response>(&sample(name))
            .unwrap_or_else(|e| panic!("{name}: {e}"))
            .status
            .unwrap()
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
            at: 0.0,
        }
    }

    // H1：Z8b 的金样本（客户端线 bcb5ec4）每份都读得出，字段对得上：从没开过
    #[test]
    fn reads_never() {
        let never = ks("killswitch-never.json");
        assert_eq!((never.state.as_str(), never.rules.as_str()), ("off", "none"));
        assert_eq!(never.paused_until, None);
        assert_eq!(never.core, None);
        assert_eq!(never.core_names, ["verge-mihomo", "verge-mihomo-alpha"]);
        assert!(never.exceptions.is_empty() && never.tunnels.is_empty());
        assert_eq!(never.egress, None);
        assert_eq!(never.checked, Some(T0 - 3_000.0));
        assert_eq!(never.error, "");
    }

    // H1：开着、内核在跑，例外三种来源
    #[test]
    fn reads_on_core() {
        let on = ks("killswitch-on-core.json");
        assert_eq!((on.state.as_str(), on.rules.as_str()), ("on", "core"));
        let core = on.core.as_ref().unwrap();
        assert_eq!((core.pid, core.name.as_str()), (4321, "verge-mihomo"));
        assert_eq!(core.since, Some(T0 - 2_400_000.0));
        assert_eq!(
            on.egress,
            Some(KsEgress {
                interface: "utun1024".into(),
                tunnel: true
            })
        );
        assert_eq!(on.awg_cidrs, ["10.99.0.0/24"]);
        assert_eq!(on.exceptions.len(), 3);
        let e = &on.exceptions[0];
        assert_eq!(
            (e.source.as_str(), e.domain.as_str(), e.port, e.proto.as_str()),
            ("auto", "www.moonsage.test", 443, "udp")
        );
        assert_eq!(
            (e.addrs.as_slice(), e.from.as_str()),
            (["203.0.113.10".to_string()].as_slice(), "doh")
        );
        assert_eq!(e.resolved, Some(T0 - 30_000.0));
        assert_eq!(on.exceptions[1].from, "ip");
        assert_eq!(on.exceptions[1].resolved, None);
        assert_eq!(
            (on.exceptions[2].source.as_str(), on.exceptions[2].port),
            ("manual", 2222)
        );
    }

    // H1：内核不在、临时直连、加载失败、另一套在
    #[test]
    fn reads_other_states() {
        let nocore = ks("killswitch-on-nocore.json");
        assert_eq!((nocore.rules.as_str(), nocore.core.is_none()), ("blocked", true));
        assert_eq!(nocore.egress.as_ref().map(|e| e.tunnel), Some(false));
        assert_eq!(nocore.exceptions[0].from, "cache");

        let paused = ks("killswitch-paused.json");
        assert_eq!((paused.state.as_str(), paused.rules.as_str()), ("paused", "none"));
        assert_eq!(paused.paused_until, Some(T0 + 270_000.0));

        let err = ks("killswitch-load-error.json");
        assert_eq!((err.state.as_str(), err.rules.as_str()), ("on", "none"));
        assert!(!err.pf_enabled);
        assert!(err.error.starts_with("加载 pf 规则失败"), "{}", err.error);

        assert_eq!(
            ks("killswitch-other-anchor.json").other_anchor,
            "com.apple/100.clash-killswitch"
        );
    }

    // H1：status 带这一块；旧样本没有这一块是 None，blackhole_warning 是空
    #[test]
    fn status_carries_killswitch() {
        let s = status("status-killswitch.json");
        assert_eq!(s.killswitch, Some(ks("killswitch-on-core.json")));
        assert_eq!(s.blackhole_warning, "");
        let b = status("status-blackhole-taken.json");
        assert_eq!(b.killswitch.as_ref().map(|k| k.state.as_str()), Some("off"));
        assert!(b.blackhole_warning.contains("utun7"), "{}", b.blackhole_warning);
        let old = status("status-udp.json");
        assert_eq!((old.killswitch, old.blackhole_warning.as_str()), (None, ""));
    }

    // 被拒的几种是 err，照原文（App 自己不发这条命令；sudo 跑的命令行报错走 privileged 的 Failed）
    #[test]
    fn error_samples_are_errors() {
        for name in [
            "killswitch-err-root.json",
            "killswitch-err-pause-off.json",
            "killswitch-err-platform.json",
        ] {
            let r: Response = serde_json::from_str(&sample(name)).unwrap();
            assert!(r.err.as_deref().is_some_and(|e| !e.is_empty()), "{name}");
        }
    }

    // H6：托盘提示只在开着断外网、没加上、临时直连时多一句
    #[test]
    fn tray_tips() {
        assert_eq!(tip(&snap(None)), None);
        assert_eq!(tip(&snap(Some(ks("killswitch-never.json")))), None);
        assert_eq!(tip(&snap(Some(ks("killswitch-on-core.json")))), None);
        assert_eq!(tip(&snap(Some(ks("killswitch-other-anchor.json")))), None);
        assert_eq!(
            tip(&snap(Some(ks("killswitch-on-nocore.json")))).as_deref(),
            Some("断网保护：上网内核不在，外网已断（内网照通）")
        );
        assert_eq!(
            tip(&snap(Some(ks("killswitch-load-error.json")))).as_deref(),
            Some("断网保护：开着，但规则没加上")
        );
        // Z8b：关了、临时直连，规则却没撤掉
        for (state, rules) in [("off", "blocked"), ("off", "core"), ("paused", "blocked")] {
            let mut stuck = ks("killswitch-on-nocore.json");
            stuck.state = state.into();
            stuck.rules = rules.into();
            assert_eq!(
                tip(&snap(Some(stuck))).as_deref(),
                Some("断网保护：规则没撤掉，外网可能还断着"),
                "{state} {rules}"
            );
        }
        let paused = ks("killswitch-paused.json");
        let want = format!("断网保护：临时直连中，{} 自动恢复", clock(T0 + 270_000.0).unwrap());
        assert_eq!(tip(&snap(Some(paused.clone()))), Some(want));
        let mut no_until = paused;
        no_until.paused_until = None;
        assert_eq!(tip(&snap(Some(no_until))).as_deref(), Some("断网保护：临时直连中"));
        // 连不上 moonsaged：不说断网保护（不知道）
        let mut gone = snap(None);
        gone.status = None;
        assert_eq!(tip(&gone), None);
    }
}
