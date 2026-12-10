// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。托盘四态：弯月 UDP、满月 TCP、灰色断开、闪一下切换中（Z8c 方案第一节 2，主线 11-17 定）。
// 纯函数，时刻由调用的人给，测试不用等。

use super::ctl::{CtlError, Status};
use serde::Serialize;

/// 托盘该画哪一种。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum TrayState {
    Udp,
    Tcp,
    Down,
    Switching,
}

/// 断了多久以内还在换端口、进 TCP 的算切换中（设计 5.4「UDP 被丢 → 改走 TCP」目标 ≤ 60 秒）。
pub const DOWN_GRACE_MS: f64 = 60_000.0;
/// 线路刚换过，至少闪这么久。
pub const FLASH_MS: f64 = 1_500.0;
/// 连续几次连不上才变灰。
pub const FAILS_TO_GRAY: u32 = 2;
/// 过渡阶段（Go 的 machine.Phase）。observe 已经切回 UDP，不算。
pub const TRANSITIONAL: [&str; 6] = ["port", "enter-tcp", "try", "tcp-restart", "pull", "restart"];

/// 记着上一次看到的，算这一次该画哪种。
#[derive(Debug, Clone)]
pub struct Tracker {
    fails: u32,
    last: TrayState,
    seen_switch: Option<Option<f64>>,
    flash_until: f64,
}

impl Default for Tracker {
    fn default() -> Self {
        Self::new()
    }
}

impl Tracker {
    /// 还没问过：先画灰。
    pub const fn new() -> Self {
        Self {
            fails: 0,
            last: TrayState::Down,
            seen_switch: None,
            flash_until: 0.0,
        }
    }

    /// 问了一次控制口，now 是毫秒。
    pub fn observe(&mut self, got: Result<&Status, &CtlError>, now: f64) -> TrayState {
        let Ok(s) = got else {
            self.fails = self.fails.saturating_add(1);
            if self.fails >= FAILS_TO_GRAY {
                self.last = TrayState::Down;
            }
            return self.last;
        };
        self.fails = 0;
        // 线路换过就闪一下；第一次看到不算
        if let Some(seen) = self.seen_switch
            && seen != s.last_switch
        {
            self.flash_until = now + FLASH_MS;
        }
        self.seen_switch = Some(s.last_switch);

        let base = steady(s, now);
        self.last = if base != TrayState::Down && now < self.flash_until {
            TrayState::Switching
        } else {
            base
        };
        self.last
    }
}

/// 不看闪不闪，只看这一次的现状。
fn steady(s: &Status, now: f64) -> TrayState {
    if s.link_down || s.enroll.is_some() {
        return TrayState::Down; // 手动断开了；或者还没登记（Z8e）
    }
    let moving = TRANSITIONAL.contains(&s.phase.as_str());
    if s.down {
        // 断了：60 秒内还在换端口、进 TCP，算切换中；过了，或停在稳定阶段，算断开
        return match s.down_since {
            Some(since) if moving && now - since <= DOWN_GRACE_MS => TrayState::Switching,
            _ => TrayState::Down,
        };
    }
    if moving {
        TrayState::Switching
    } else if s.path == "tcp" {
        TrayState::Tcp
    } else {
        TrayState::Udp
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const NOW: f64 = 1_794_907_860_000.0;

    fn st(path: &str, phase: &str) -> Status {
        Status {
            path: path.into(),
            phase: phase.into(),
            ..Status::default()
        }
    }

    fn down(phase: &str, since_ms_ago: f64) -> Status {
        Status {
            down: true,
            down_since: Some(NOW - since_ms_ago),
            ..st("tcp", phase)
        }
    }

    fn once(s: &Status) -> TrayState {
        Tracker::new().observe(Ok(s), NOW)
    }

    // A2：每行一题
    #[test]
    fn steady_udp_and_tcp() {
        assert_eq!(once(&st("udp", "udp")), TrayState::Udp);
        assert_eq!(once(&st("tcp", "tcp")), TrayState::Tcp);
        assert_eq!(once(&st("udp", "observe")), TrayState::Udp); // 切回了 UDP、观察期
    }

    #[test]
    fn transitional_phases_switch() {
        for p in TRANSITIONAL {
            assert_eq!(once(&st("udp", p)), TrayState::Switching, "{p}");
        }
        // 钉线路：不置 down，进 enter-tcp
        assert_eq!(once(&st("udp", "enter-tcp")), TrayState::Switching);
    }

    #[test]
    fn down_within_grace_is_switching_after_is_down() {
        assert_eq!(once(&down("port", 59_000.0)), TrayState::Switching);
        assert_eq!(once(&down("port", 61_000.0)), TrayState::Down);
        assert_eq!(once(&down("enter-tcp", 20_000.0)), TrayState::Switching);
    }

    #[test]
    fn down_in_steady_phase_is_down() {
        assert_eq!(once(&down("tcp", 5_000.0)), TrayState::Down);
        assert_eq!(once(&down("udp", 5_000.0)), TrayState::Down);
    }

    // 手动断开（moonsage link down）：灰，不管断开前走的是哪条
    #[test]
    fn link_down_is_down() {
        let s = Status {
            link_down: true,
            ..st("udp", "udp")
        };
        assert_eq!(once(&s), TrayState::Down);
    }

    #[test]
    fn down_without_since_is_down() {
        let s = Status {
            down: true,
            down_since: None,
            ..st("udp", "port")
        };
        assert_eq!(once(&s), TrayState::Down);
    }

    #[test]
    fn last_switch_change_flashes_then_settles() {
        let mut t = Tracker::new();
        let mut s = st("tcp", "tcp");
        s.last_switch = Some(NOW - 600_000.0);
        assert_eq!(t.observe(Ok(&s), NOW), TrayState::Tcp); // 第一次看到，不闪
        s.last_switch = Some(NOW + 1_000.0);
        assert_eq!(t.observe(Ok(&s), NOW + 2_000.0), TrayState::Switching);
        assert_eq!(t.observe(Ok(&s), NOW + 2_000.0 + FLASH_MS - 1.0), TrayState::Switching);
        assert_eq!(t.observe(Ok(&s), NOW + 2_000.0 + FLASH_MS + 1.0), TrayState::Tcp);
    }

    #[test]
    fn flash_does_not_hide_down() {
        let mut t = Tracker::new();
        let mut s = down("tcp", 90_000.0);
        s.last_switch = Some(NOW - 600_000.0);
        t.observe(Ok(&s), NOW);
        s.last_switch = Some(NOW);
        assert_eq!(t.observe(Ok(&s), NOW + 1.0), TrayState::Down);
    }

    #[test]
    fn one_failure_keeps_last_two_gray() {
        let mut t = Tracker::new();
        assert_eq!(t.observe(Ok(&st("udp", "udp")), NOW), TrayState::Udp);
        assert_eq!(t.observe(Err(&CtlError::NoReply), NOW + 2_000.0), TrayState::Udp);
        assert_eq!(t.observe(Err(&CtlError::NoReply), NOW + 4_000.0), TrayState::Down);
        assert_eq!(t.observe(Ok(&st("udp", "udp")), NOW + 6_000.0), TrayState::Udp);
        // 恢复后计数清零：又是一次失败不变灰
        assert_eq!(t.observe(Err(&CtlError::NotRunning), NOW + 8_000.0), TrayState::Udp);
    }

    #[test]
    fn starts_gray() {
        let mut t = Tracker::new();
        assert_eq!(t.observe(Err(&CtlError::NotRunning), NOW), TrayState::Down);
    }

    // Z8e 验收题 16：待登记时托盘灰
    #[test]
    fn enroll_is_down() {
        let s = Status {
            down: true,
            enroll: Some(crate::moonsage::ctl::EnrollStatus::default()),
            ..st("", "enroll")
        };
        assert_eq!(once(&s), TrayState::Down);
    }
}
