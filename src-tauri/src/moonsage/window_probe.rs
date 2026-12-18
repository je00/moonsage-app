// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加。Only the test app can capture its own native title bar without Screen Recording access.

use anyhow::{Context as _, Result, bail};
use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSAppearanceCustomization as _, NSApplication, NSBitmapImageFileType, NSBitmapImageRep, NSColorSpace, NSWindow,
};
use objc2_foundation::{NSDictionary, NSRect};
use serde_json::{Value, json};
use std::{cell::Cell, ffi::c_void, fs, thread, time::Duration};
use tauri::{AppHandle, LogicalSize, Manager as _, Theme};

const COMMAND: &str = "/tmp/moonsage-win-cmd";
const OUTPUT: &str = "/tmp/moonsage-win-out";

pub fn start(app: AppHandle) {
    thread::spawn(move || {
        loop {
            thread::sleep(Duration::from_millis(50));
            let Ok(command) = fs::read_to_string(COMMAND) else {
                continue;
            };
            let _ = fs::remove_file(COMMAND);
            let handle = app.clone();
            if app
                .run_on_main_thread(move || {
                    let result = run(&handle, &command).unwrap_or_else(|e| json!({"error": e.to_string()}));
                    let tmp = format!("{OUTPUT}.tmp");
                    if fs::write(&tmp, result.to_string()).is_ok() {
                        let _ = fs::rename(tmp, OUTPUT);
                    }
                })
                .is_err()
            {
                break;
            }
        }
    });
}

fn run(app: &AppHandle, command: &str) -> Result<Value> {
    let mtm = MainThreadMarker::new().context("not on main thread")?;
    let ns_app = NSApplication::sharedApplication(mtm);
    let window = app.get_webview_window("main").context("no main window")?;
    let args = command.split_whitespace().collect::<Vec<_>>();
    match args.as_slice() {
        ["dump"] | ["shot"] => {
            // SAFETY: The main window stays alive for this main-thread callback.
            let ns = unsafe { &*window.ns_window()?.cast::<NSWindow>() };
            let content = ns.contentView().context("no content view")?;
            let frame = unsafe { content.superview() }.context("no frame view")?;
            let appearance = ns.effectiveAppearance();
            let background = Cell::new(None);
            appearance.performAsCurrentDrawingAppearance(&block2::StackBlock::new(|| {
                if let Some(rgb) = ns
                    .backgroundColor()
                    .colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())
                {
                    background.set(Some(
                        [rgb.redComponent(), rgb.greenComponent(), rgb.blueComponent()]
                            .map(|v| (v * 255.0).round() as u8),
                    ));
                }
            }));
            if args[0] == "shot" {
                let bounds = frame.bounds();
                let bitmap = frame
                    .bitmapImageRepForCachingDisplayInRect(bounds)
                    .context("no bitmap")?;
                frame.cacheDisplayInRect_toBitmapImageRep(bounds, &bitmap);
                png(&bitmap, "/tmp/moonsage-win-view.png")?;
                composite(ns.windowNumber() as u32)?;
            }
            return Ok(json!({
                "app": ns_app.effectiveAppearance().name().to_string(),
                "window": appearance.name().to_string(),
                "appearance": ns.appearance().map(|a| a.name().to_string()),
                "background": background.get(),
                "styleMask": ns.styleMask().0,
                "focused": ns.isKeyWindow(),
                "visible": ns.isVisible(),
                "frame": rect(ns.frame()),
                "content": rect(content.frame()),
                "root": rect(frame.frame()),
            }));
        }
        ["theme", "system"] => window.set_theme(None)?,
        ["theme", "dark"] => window.set_theme(Some(Theme::Dark))?,
        ["theme", "light"] => window.set_theme(Some(Theme::Light))?,
        ["deco", on] => window.set_decorations(on.parse()?)?,
        ["hide"] => window.hide()?,
        ["show"] => window.show()?,
        ["deactivate"] => ns_app.deactivate(),
        ["focus"] => window.set_focus()?,
        ["size", w, h] => window.set_size(LogicalSize::new(w.parse::<f64>()?, h.parse::<f64>()?))?,
        ["fs", on] => window.set_fullscreen(on.parse()?)?,
        ["devtools", "open"] => window.open_devtools(),
        ["devtools", "close"] => window.close_devtools(),
        _ => bail!("unknown window probe command"),
    }
    Ok(json!({"ok": true}))
}

const fn rect(r: NSRect) -> [f64; 4] {
    [r.origin.x, r.origin.y, r.size.width, r.size.height]
}

fn png(bitmap: &NSBitmapImageRep, path: &str) -> Result<()> {
    // SAFETY: An empty dictionary has no incorrectly typed image properties.
    let data = unsafe { bitmap.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) };
    fs::write(path, data.context("PNG encoding failed")?.to_vec())?;
    Ok(())
}

fn composite(number: u32) -> Result<()> {
    type Capture = unsafe extern "C" fn(NSRect, u32, u32, u32) -> *mut c_void;
    unsafe extern "C" {
        fn CGImageRelease(image: *mut c_void);
    }
    // SAFETY: The SDK no longer exposes this symbol. Use its CoreGraphics ABI, requesting
    // only our own window (IncludingWindow = 8, BoundsIgnoreFraming = 1).
    let bitmap = unsafe {
        let symbol = libc::dlsym(libc::RTLD_DEFAULT, c"CGWindowListCreateImage".as_ptr());
        if symbol.is_null() {
            bail!("window capture unavailable");
        }
        let capture = std::mem::transmute::<*mut c_void, Capture>(symbol);
        let image = capture(NSRect::ZERO, 8, number, 1);
        if image.is_null() {
            bail!("no composited image");
        }
        let bitmap = NSBitmapImageRep::initWithCGImage(objc2::AnyThread::alloc(), &*image.cast());
        CGImageRelease(image);
        bitmap
    };
    png(&bitmap, "/tmp/moonsage-win-screen.png")
}
