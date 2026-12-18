// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加

use dark_light::Mode;
use tauri::{Theme, utils::config::Color};

pub const LIGHT_CARD: u32 = 0xFFFFFF;
pub const DARK_CARD: u32 = 0x182C39;
pub const LIGHT_TEXT: u32 = 0x193444;
pub const DARK_TEXT: u32 = 0xE8F3FA;
#[cfg(any(windows, test))]
const LIGHT_BORDER: u32 = 0xD7E4E9;
#[cfg(any(windows, test))]
const DARK_BORDER: u32 = 0x314958;

const fn background(dark: bool) -> Color {
    let [_, r, g, b] = if dark { DARK_CARD } else { LIGHT_CARD }.to_be_bytes();
    Color(r, g, b, 255)
}

pub fn initial(mode: &str, detect: impl FnOnce() -> Result<Mode, dark_light::Error>) -> (Option<Theme>, Color) {
    match mode {
        "dark" => (Some(Theme::Dark), background(true)),
        "light" => (Some(Theme::Light), background(false)),
        _ => (None, background(matches!(detect(), Ok(Mode::Dark)))),
    }
}

#[cfg(target_os = "macos")]
pub fn install(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    use objc2::rc::Retained;
    use objc2_app_kit::{NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSColor, NSWindow};
    use objc2_foundation::NSArray;
    use std::ptr::NonNull;

    let main = window.clone();
    window.run_on_main_thread(move || {
        let Ok(ptr) = main.ns_window() else { return };
        // AppKit resolves this color in the same appearance as the native title text.
        // A later set_background_color would replace the provider with a fixed color.
        let provider = block2::RcBlock::new(|appearance: NonNull<NSAppearance>| {
            // SAFETY: AppKit supplies a live appearance for the duration of this call.
            let dark = unsafe {
                let names = NSArray::from_slice(&[NSAppearanceNameAqua, NSAppearanceNameDarkAqua]);
                appearance.as_ref().bestMatchFromAppearancesWithNames(&names).as_deref()
                    == Some(NSAppearanceNameDarkAqua)
            };
            let Color(r, g, b, _) = background(dark);
            let [r, g, b] = [r, g, b].map(|v| f64::from(v) / 255.0);
            let color = NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 1.0);
            // SAFETY: The provider returns a non-null autoreleased NSColor (+0).
            unsafe { NonNull::new_unchecked(Retained::autorelease_ptr(color)) }
        });
        // SAFETY: Tauri owns this NSWindow on the main thread. AppKit copies the block.
        unsafe {
            let color = NSColor::colorWithName_dynamicProvider(None, &provider);
            (*ptr.cast::<NSWindow>()).setBackgroundColor(Some(&color));
        }
    })
}

#[cfg(any(windows, test))]
const fn colorref(rgb: u32) -> u32 {
    let [_, r, g, b] = rgb.to_be_bytes();
    u32::from_le_bytes([r, g, b, 0])
}

#[cfg(target_os = "windows")]
pub fn apply(window: &tauri::WebviewWindow, theme: Theme) -> tauri::Result<()> {
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DwmSetWindowAttribute,
    };

    let dark = theme == Theme::Dark;
    let hwnd = window.hwnd()?.0;
    for (attribute, rgb) in [
        (DWMWA_CAPTION_COLOR, if dark { DARK_CARD } else { LIGHT_CARD }),
        (DWMWA_TEXT_COLOR, if dark { DARK_TEXT } else { LIGHT_TEXT }),
        (DWMWA_BORDER_COLOR, if dark { DARK_BORDER } else { LIGHT_BORDER }),
    ] {
        let value = colorref(rgb);
        // SAFETY: All three attributes take a COLORREF. Unsupported attributes on
        // Windows 10 leave tao's native light/dark caption in effect.
        unsafe {
            DwmSetWindowAttribute(
                hwnd,
                attribute as u32,
                std::ptr::from_ref(&value).cast(),
                size_of::<u32>() as u32,
            );
        }
    }
    window.set_background_color(Some(background(dark)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_caption_colors_are_bgr() {
        for (rgb, expected) in [
            (LIGHT_CARD, 0x00FFFFFF),
            (DARK_CARD, 0x00392C18),
            (LIGHT_TEXT, 0x00443419),
            (DARK_TEXT, 0x00FAF3E8),
            (LIGHT_BORDER, 0x00E9E4D7),
            (DARK_BORDER, 0x00584931),
        ] {
            assert_eq!(colorref(rgb), expected);
        }
    }

    #[test]
    fn explicit_modes_override_the_system_and_only_detected_dark_uses_a_dark_background() {
        let light = Color(255, 255, 255, 255);
        let dark = Color(24, 44, 57, 255);
        assert_eq!(initial("light", || Ok(Mode::Dark)), (Some(Theme::Light), light));
        assert_eq!(initial("dark", || Ok(Mode::Light)), (Some(Theme::Dark), dark));
        for (system, expected) in [
            (Ok(Mode::Dark), dark),
            (Ok(Mode::Light), light),
            (Ok(Mode::Unspecified), light),
            (Err(dark_light::Error::Timeout), light),
        ] {
            assert_eq!(initial("system", || system), (None, expected));
        }
    }
}
