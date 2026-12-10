// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。托盘图标：弯月、满月表示内网，外框表示上网方式（普通无框、系统代理虚线、TUN 实线）。图由 scripts/moonsage-icons.mjs 出。

use super::tray_state::TrayState;

/// 上网方式（上游的三种托盘图标）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Common,
    SysProxy,
    Tun,
}

macro_rules! icon {
    ($state:literal, $kind:literal, $style:literal) => {
        include_bytes!(concat!(
            "../../icons/moonsage/tray-",
            $state,
            "-",
            $kind,
            "-",
            $style,
            ".png"
        ))
        .as_slice()
    };
}

macro_rules! by_kind {
    ($state:literal, $kind:expr, $mono:expr) => {
        match ($kind, $mono) {
            (Kind::Common, true) => icon!($state, "common", "mono"),
            (Kind::Common, false) => icon!($state, "common", "color"),
            (Kind::SysProxy, true) => icon!($state, "sys", "mono"),
            (Kind::SysProxy, false) => icon!($state, "sys", "color"),
            (Kind::Tun, true) => icon!($state, "tun", "mono"),
            (Kind::Tun, false) => icon!($state, "tun", "color"),
        }
    };
}

/// 该画的那张 PNG。切换中在弯月 UDP（frame=false）、满月 TCP（frame=true）之间交替。mono 是单色模板图。
pub const fn bytes(state: TrayState, frame: bool, kind: Kind, mono: bool) -> &'static [u8] {
    let shown = match state {
        TrayState::Switching if frame => TrayState::Tcp,
        TrayState::Switching => TrayState::Udp,
        s => s,
    };
    match shown {
        TrayState::Udp | TrayState::Switching => by_kind!("udp", kind, mono),
        TrayState::Tcp => by_kind!("tcp", kind, mono),
        TrayState::Down => by_kind!("down", kind, mono),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

    #[test]
    fn every_state_has_a_png() {
        for state in [TrayState::Udp, TrayState::Tcp, TrayState::Down, TrayState::Switching] {
            for kind in [Kind::Common, Kind::SysProxy, Kind::Tun] {
                for mono in [true, false] {
                    assert!(
                        bytes(state, false, kind, mono).starts_with(PNG),
                        "{state:?} {kind:?} {mono}"
                    );
                }
            }
        }
    }

    #[test]
    fn switching_alternates_crescent_and_full_moon() {
        let k = Kind::Common;
        assert_eq!(
            bytes(TrayState::Switching, false, k, true),
            bytes(TrayState::Udp, false, k, true)
        );
        assert_eq!(
            bytes(TrayState::Switching, true, k, true),
            bytes(TrayState::Tcp, false, k, true)
        );
        assert_ne!(
            bytes(TrayState::Udp, false, k, true),
            bytes(TrayState::Tcp, false, k, true)
        );
        assert_ne!(
            bytes(TrayState::Udp, false, k, true),
            bytes(TrayState::Down, false, k, true)
        );
        assert_ne!(
            bytes(TrayState::Udp, false, Kind::Tun, true),
            bytes(TrayState::Udp, false, k, true)
        );
    }
}
