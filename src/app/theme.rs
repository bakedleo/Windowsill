//! The look in use: theme (light, dark or following Windows), colour scheme and icon, from the
//! Appearance settings. Everything drawn natively asks here; `refresh` works it out again after
//! a settings change or when Windows says its theme changed.

use crate::app::sys::{reg_dword, wide};
use windowsill::core::appearance::{self, Appearance};
pub use windowsill::core::appearance::Palette;
use std::cell::RefCell;
use windowsill::core::icon::{icon_style, IconStyle};
use windows::core::{PCSTR, PCWSTR};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;

const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

thread_local! {
    static APPEARANCE: RefCell<Appearance> = RefCell::new(Appearance::default());
    static PALETTE: RefCell<Option<Palette>> = const { RefCell::new(None) };
}

/// True when Windows apps use the dark theme.
fn windows_is_dark() -> bool {
    reg_dword(HKEY_CURRENT_USER, PERSONALIZE, "AppsUseLightTheme").map(|v| v == 0).unwrap_or(false)
}

/// True when the taskbar is dark (it has a setting of its own).
pub fn taskbar_is_dark() -> bool {
    match std::env::var("WINDOWSILL_THEME").as_deref() {
        Ok("dark") => true,
        Ok("light") => false,
        _ => reg_dword(HKEY_CURRENT_USER, PERSONALIZE, "SystemUsesLightTheme").map(|v| v == 0).unwrap_or(true),
    }
}

/// The Windows accent colour (0xRRGGBB), in the shade its controls use in this theme.
fn windows_accent(dark: bool) -> u32 {
    // AccentPalette: 8 RGBA colours, light3..dark3; controls use light2 in dark mode, dark1 in light mode
    if let Some(p) = reg_binary(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent", "AccentPalette") {
        let i = if dark { 1 } else { 4 };
        if p.len() >= 32 {
            let c = &p[i * 4..i * 4 + 3];
            return ((c[0] as u32) << 16) | ((c[1] as u32) << 8) | c[2] as u32;
        }
    }
    if dark {
        0x4cc2ff
    } else {
        0x005fb8
    }
}

/// Uses these settings from now on.
pub fn set_appearance(a: &Appearance) {
    APPEARANCE.with(|x| *x.borrow_mut() = a.clone());
    refresh();
}

/// The icon in use.
pub fn icon() -> &'static IconStyle {
    APPEARANCE.with(|a| icon_style(&a.borrow().icon))
}

/// Works the colours out again. True when they changed.
pub fn refresh() -> bool {
    let (dark, seed) = APPEARANCE.with(|a| {
        let a = a.borrow();
        // WINDOWSILL_THEME is for tests: it stands in for the Windows setting
        let win = match std::env::var("WINDOWSILL_THEME").as_deref() {
            Ok("dark") => true,
            Ok("light") => false,
            _ => windows_is_dark(),
        };
        (a.is_dark(win), a.seed())
    });
    let p = appearance::palette(seed, dark, windows_accent(dark));
    PALETTE.with(|x| x.borrow_mut().replace(p)) != Some(p)
}

pub fn palette() -> Palette {
    if let Some(p) = PALETTE.with(|p| *p.borrow()) {
        return p;
    }
    refresh();
    PALETTE.with(|p| p.borrow().unwrap())
}

fn reg_binary(path: &str, name: &str) -> Option<Vec<u8>> {
    use windows::core::HSTRING;
    use windows::Win32::System::Registry::*;
    unsafe {
        let mut key = HKEY::default();
        RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(path), 0, KEY_READ, &mut key).ok().ok()?;
        let mut len = 0u32;
        let _ = RegQueryValueExW(key, &HSTRING::from(name), None, None, None, Some(&mut len));
        let mut buf = vec![0u8; len as usize];
        let r = RegQueryValueExW(key, &HSTRING::from(name), None, None, Some(buf.as_mut_ptr()), Some(&mut len));
        let _ = RegCloseKey(key);
        r.ok().ok().map(|_| buf)
    }
}

/// Native menus in this theme; call before opening one (uxtheme's unnamed SetPreferredAppMode / FlushMenuThemes,
/// Windows 10 1903 and later).
pub fn menu_theme() {
    let dark = palette().dark;
    unsafe {
        let Ok(ux) = LoadLibraryW(PCWSTR(wide("uxtheme.dll").as_ptr())) else { return };
        if let Some(set_mode) = GetProcAddress(ux, PCSTR(135usize as *const u8)) {
            let f: extern "system" fn(i32) -> i32 = std::mem::transmute(set_mode);
            f(if dark { 2 } else { 3 }); // ForceDark / ForceLight
        }
        if let Some(flush) = GetProcAddress(ux, PCSTR(136usize as *const u8)) {
            let f: extern "system" fn() = std::mem::transmute(flush);
            f();
        }
    }
}
