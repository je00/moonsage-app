// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11（Z8k，Z8k 方案第四节）。只在测试包（moonsage-e2e 特性）里：
// 虚拟机里开着 SIP、没人点授权框，辅助功能读不到菜单栏，截屏也截不到托盘菜单。这里每帧把托盘上「内网」一组的
// 原生菜单项（字、勾、灰不灰，从 muda 的菜单项对象读）和状态栏按钮的 title（从 NSStatusItem 读）写进一个文件；
// 往另一个文件写菜单项的 id 就当点了一下（走 tray_menu::handle，同真点；只是 macOS 自己先翻勾那一下模拟不到）。
// 往 SHOT_FILE 写个路径前缀就把菜单栏按钮画成 PNG（截屏截不到菜单栏，见 shot）。正式包里没有这个模块。

use parking_lot::Mutex;
use serde::Serialize;
use tauri::Wry;
use tauri::menu::{CheckMenuItem, MenuItem};

pub const PROBE_FILE: &str = "/tmp/moonsage-tray-probe.json";
pub const CLICK_FILE: &str = "/tmp/moonsage-tray-click";

/// 最近一次建托盘菜单时「内网」一组的几项（菜单项对象是句柄，读的是原生菜单此刻的样子）。
pub struct Items {
    pub status: MenuItem<Wry>,
    pub ks: Option<CheckMenuItem<Wry>>,
    pub ks_extra: Option<MenuItem<Wry>>,
}

pub static ITEMS: Mutex<Option<Items>> = Mutex::new(None);

#[derive(Serialize, PartialEq)]
struct Item {
    id: String,
    text: String,
    enabled: bool,
    checked: Option<bool>,
}

#[derive(Serialize, PartialEq)]
struct Probe {
    title: Option<String>,
    items: Vec<Item>,
}

fn read_items() -> Vec<Item> {
    // 先拷出句柄再放锁：读字要到主线程去，别拿着锁等（主线程建菜单时也要这把锁）
    let Some(g) = ITEMS.lock().as_ref().map(|g| Items {
        status: g.status.clone(),
        ks: g.ks.clone(),
        ks_extra: g.ks_extra.clone(),
    }) else {
        return Vec::new();
    };
    let mut out = vec![Item {
        id: g.status.id().0.clone(),
        text: g.status.text().unwrap_or_default(),
        enabled: g.status.is_enabled().unwrap_or(false),
        checked: None,
    }];
    if let Some(k) = &g.ks {
        out.push(Item {
            id: k.id().0.clone(),
            text: k.text().unwrap_or_default(),
            enabled: k.is_enabled().unwrap_or(false),
            checked: k.is_checked().ok(),
        });
    }
    if let Some(e) = &g.ks_extra {
        out.push(Item {
            id: e.id().0.clone(),
            text: e.text().unwrap_or_default(),
            enabled: e.is_enabled().unwrap_or(false),
            checked: None,
        });
    }
    out
}

fn read_title() -> Option<String> {
    use objc2::MainThreadMarker;
    let app = crate::core::handle::Handle::app_handle();
    let tray = app.tray_by_id(crate::core::tray::TRAY_ID)?;
    tray.with_inner_tray_icon(|inner| {
        let item = inner.ns_status_item()?;
        let mtm = MainThreadMarker::new()?;
        let button = item.button(mtm)?;
        Some(button.title().to_string())
    })
    .ok()
    .flatten()
    .filter(|t| !t.is_empty())
}

/// 往这个文件写一个路径前缀，就把菜单栏按钮此刻的样子（含图标）在本进程里画成 PNG：
/// `<前缀>-now.png`（当前外观）、`-light.png`、`-dark.png`（按钮临时套浅色、深色外观再画，画完还原）。
/// 虚拟机里截屏截不到菜单栏，自己画自己的按钮不要屏幕录制权限（托盘图标换 App 造型那步加的）。
pub const SHOT_FILE: &str = "/tmp/moonsage-tray-shot";

fn shot(prefix: &str) -> Option<usize> {
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{MainThreadMarker, class, msg_send};
    use objc2_foundation::{NSDictionary, NSRect, NSString};
    let app = crate::core::handle::Handle::app_handle();
    let tray = app.tray_by_id(crate::core::tray::TRAY_ID)?;
    let prefix = prefix.to_owned();
    tray.with_inner_tray_icon(move |inner| {
        let item = inner.ns_status_item()?;
        let mtm = MainThreadMarker::new()?;
        let button = item.button(mtm)?;
        let view: &AnyObject = &button;
        let mut written = 0;
        for (name, appearance) in [
            ("now", None),
            ("light", Some("NSAppearanceNameAqua")),
            ("dark", Some("NSAppearanceNameDarkAqua")),
        ] {
            // SAFETY: 都是 AppKit 公开的方法，在主线程上调（MainThreadMarker 上面拿到了），参数类型照头文件
            unsafe {
                if let Some(a) = appearance {
                    let ap: Option<Retained<AnyObject>> =
                        msg_send![class!(NSAppearance), appearanceNamed: &*NSString::from_str(a)];
                    let _: () = msg_send![view, setAppearance: ap.as_deref()];
                }
                let bounds: NSRect = msg_send![view, bounds];
                let rep: Option<Retained<AnyObject>> = msg_send![view, bitmapImageRepForCachingDisplayInRect: bounds];
                let Some(rep) = rep else { continue };
                let _: () = msg_send![view, cacheDisplayInRect: bounds, toBitmapImageRep: &*rep];
                let props = NSDictionary::<NSString, AnyObject>::new();
                // NSBitmapImageFileTypePNG = 4
                let data: Option<Retained<AnyObject>> =
                    msg_send![&*rep, representationUsingType: 4usize, properties: &*props];
                let Some(data) = data else { continue };
                let len: usize = msg_send![&*data, length];
                let ptr: *const u8 = msg_send![&*data, bytes];
                let png = std::slice::from_raw_parts(ptr, len);
                if std::fs::write(format!("{prefix}-{name}.png"), png).is_ok() {
                    written += 1;
                }
            }
        }
        // SAFETY: 同上，nil 是回到跟着菜单栏走
        unsafe {
            let _: () = msg_send![view, setAppearance: None::<&AnyObject>];
        }
        Some(written)
    })
    .ok()
    .flatten()
}

static LAST: Mutex<Option<Probe>> = Mutex::new(None);

/// poller 每帧调：有点击就照点，再把此刻的样子写出去（变了才写）。
pub fn tick() {
    if let Ok(id) = std::fs::read_to_string(CLICK_FILE) {
        let _ = std::fs::remove_file(CLICK_FILE);
        let id = id.trim().to_owned();
        let ours = super::tray_menu::handle(&id);
        clash_verge_logging::logging!(
            info,
            clash_verge_logging::Type::Tray,
            "MoonSage test: clicked tray item {id} ({ours})"
        );
    }
    if let Ok(prefix) = std::fs::read_to_string(SHOT_FILE) {
        let _ = std::fs::remove_file(SHOT_FILE);
        let prefix = prefix.trim().to_owned();
        let n = shot(&prefix);
        clash_verge_logging::logging!(
            info,
            clash_verge_logging::Type::Tray,
            "MoonSage test: drew {n:?} menu bar button images to {prefix}"
        );
    }
    let now = Probe {
        title: read_title(),
        items: read_items(),
    };
    let mut last = LAST.lock();
    if last.as_ref() == Some(&now) {
        return;
    }
    if let Ok(json) = serde_json::to_string_pretty(&now) {
        let tmp = format!("{PROBE_FILE}.tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, PROBE_FILE);
        }
    }
    *last = Some(now);
}
