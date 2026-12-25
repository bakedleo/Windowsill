//! The icons in the notification area (Windowsill's own, and one for each pinned room or device), their menus and
//! balloon notifications, on one hidden window.

use crate::app::sys::wide;
use crate::app::text;
use crate::app::theme;
use crate::app::ui_queue::{post, push, Cmd};
use std::cell::RefCell;
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering::SeqCst};
use windows::core::{GUID, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windowsill::core::appearance::{contrast, mix};
use windowsill::core::glyph;
use windowsill::core::icon::{icon_style, render_icon};
use windowsill::core::place::Rect;
use windowsill::core::shortcut::Shortcut;

const WM_TRAY: u32 = WM_APP + 10;
/// Sent by a second start of Windowsill.
pub const WM_SHOW_SETTINGS: u32 = WM_APP + 11;
/// The id of Windowsill's own icon; pinned rooms and devices have ids above 100.
pub const MAIN: u32 = 1;

/// One item of a menu.
pub struct MenuItem {
    pub id: u32,
    pub text: String,
    pub checked: bool,
}

/// GUID_SESSION_DISPLAY_STATUS: the monitors of this user's session.
const SESSION_DISPLAY_STATUS: GUID = GUID::from_u128(0x2b84c20e_ad23_4ddf_93db_05ffbd7efca5);

/// The hidden window behind the icons.
pub fn window() -> isize {
    TRAY.with(|t| t.borrow().as_ref().map_or(0, |t| t.hwnd.0 as isize))
}

/// How an icon looks.
#[derive(Debug, Clone, PartialEq)]
pub enum Look {
    /// The window, with a dot in this colour.
    Main { icon: &'static str, dot: Option<u32> },
    /// A room's own icon. Grey while Home Assistant cannot be reached.
    Room { icon: String, lit: bool, reachable: bool },
    /// A device: its icon or, for a reading, the number itself; in this colour while it is on. Grey like a room.
    Device { icon: String, badge: Option<String>, color: Option<u32>, reachable: bool },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Spec {
    pub id: u32,
    pub look: Look,
    pub tip: String,
}

struct Shown {
    spec: Spec,
    dark: bool,
    icon: HICON,
}

struct Tray {
    hwnd: HWND,
    shown: Vec<Shown>,
}

thread_local! {
    static TRAY: RefCell<Option<Tray>> = const { RefCell::new(None) };
    static TASKBAR_CREATED: RefCell<u32> = const { RefCell::new(0) };
    /// The app icons by id and size. Kept: drawing one makes a Windows object, and those run out.
    static APP_ICONS: RefCell<Vec<(&'static str, u32, HICON)>> = const { RefCell::new(Vec::new()) };
}

/// The app icon at `size` pixels. Shared: do not destroy it.
pub fn app_icon(size: u32) -> HICON {
    let style = theme::icon();
    APP_ICONS.with(|c| {
        let mut c = c.borrow_mut();
        if let Some((.., h)) = c.iter().find(|(id, s, _)| (*id, *s) == (style.id, size)) {
            return *h;
        }
        let h = make_icon(size, &render_icon(style, size, None));
        c.push((style.id, size, h));
        h
    })
}

/// Gives a window the app icon, for its title bar, the taskbar and Alt+Tab.
pub fn set_window_icon(hwnd: HWND) {
    unsafe {
        let dpi = windows::Win32::UI::HiDpi::GetDpiForWindow(hwnd).max(96);
        for (which, base) in [(ICON_SMALL, 16), (ICON_BIG, 32)] {
            let h = app_icon(base * dpi / 96);
            SendMessageW(hwnd, WM_SETICON, WPARAM(which as usize), LPARAM(h.0 as isize));
        }
    }
}

/// A color that can be told from the taskbar, as close to `c` as that allows.
fn on_taskbar(c: u32, dark: bool) -> u32 {
    let (back, to, least) = if dark { (0x202020, 0xffffff, 5.0) } else { (0xeeeeee, 0x000000, 3.4) };
    (0..=20).map(|i| mix(c, to, i as f32 / 20.0)).find(|c| contrast(back, *c) >= least).unwrap_or(to)
}

/// The pixels of a tray icon.
pub fn pixels(look: &Look, size: u32, dark_taskbar: bool) -> Vec<u32> {
    match look {
        Look::Main { icon, dot } => render_icon(icon_style(icon), size, *dot),
        Look::Room { icon, lit, reachable } => {
            let color = match (reachable, lit, dark_taskbar) {
                (false, _, true) => 0x7a7a7a,
                (false, _, false) => 0x9a9a9a,
                (true, true, true) => 0xffd76a,
                (true, true, false) => 0xb86e00,
                (true, false, true) => 0xffffff,
                (true, false, false) => 0x1a1a1a,
            };
            glyph::argb(glyph::known(Some(icon), DEFAULT_ROOM), size, 1.15, color)
        }
        Look::Device { icon, badge, color, reachable } => {
            let color = match (reachable, color, dark_taskbar) {
                (false, _, true) => 0x7a7a7a,
                (false, _, false) => 0x9a9a9a,
                (true, Some(c), dark) => on_taskbar(*c, dark),
                (true, None, true) => 0xffffff,
                (true, None, false) => 0x1a1a1a,
            };
            // (a number that may be old is not shown at all)
            match badge.as_ref().filter(|_| *reachable) {
                Some(b) => text::fitted(b, size).into_iter().map(|a| (a as u32) << 24 | color).collect(),
                None => glyph::argb(glyph::known(Some(icon), "gesture-tap"), size, 1.15, color),
            }
        }
    }
}

/// The dot on Windowsill's own icon while all is well.
pub const DOT_OK: u32 = 0x35c759;

/// For a room without an icon of its own.
pub const DEFAULT_ROOM: &str = "door";

fn make_icon(size: u32, px: &[u32]) -> HICON {
    unsafe {
        let bi = BITMAPV5HEADER {
            bV5Size: std::mem::size_of::<BITMAPV5HEADER>() as u32,
            bV5Width: size as i32,
            bV5Height: -(size as i32),
            bV5Planes: 1,
            bV5BitCount: 32,
            bV5Compression: BI_BITFIELDS,
            bV5RedMask: 0x00ff0000,
            bV5GreenMask: 0x0000ff00,
            bV5BlueMask: 0x000000ff,
            bV5AlphaMask: 0xff000000,
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let dc = GetDC(None);
        let color = CreateDIBSection(dc, &bi as *const _ as *const BITMAPINFO, DIB_RGB_COLORS, &mut bits, None, 0).unwrap_or_default();
        ReleaseDC(None, dc);
        if !bits.is_null() {
            std::ptr::copy_nonoverlapping(px.as_ptr(), bits as *mut u32, px.len());
        }
        let mask = CreateBitmap(size as i32, size as i32, 1, 1, None);
        let info = ICONINFO { fIcon: TRUE, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
        let icon = CreateIconIndirect(&info).unwrap_or_default();
        let _ = DeleteObject(color);
        let _ = DeleteObject(mask);
        icon
    }
}

pub const CLASS: &str = "WindowsillTray";

/// The name of the hidden window: a copy with folders of its own is not the real one.
pub fn title() -> String {
    format!("{CLASS}{}", crate::app::sys::copy_name())
}

pub fn create() {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap();
        let cls = wide(CLASS);
        let title = wide(&title());
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            lpszClassName: PCWSTR(cls.as_ptr()),
            ..Default::default()
        };
        RegisterClassExW(&wc);
        let hwnd =
            CreateWindowExW(WINDOW_EX_STYLE::default(), PCWSTR(cls.as_ptr()), PCWSTR(title.as_ptr()), WS_OVERLAPPED, 0, 0, 0, 0, None, None, hinst, None).expect("tray window");
        TASKBAR_CREATED.with(|t| *t.borrow_mut() = RegisterWindowMessageW(PCWSTR(wide("TaskbarCreated").as_ptr())));
        // Windows says at once, and then at every change, whether the monitors are on
        if let Err(e) = RegisterPowerSettingNotification(HANDLE(hwnd.0), &SESSION_DISPLAY_STATUS, DEVICE_NOTIFY_WINDOW_HANDLE) {
            log::warn!("no word about the monitors: {e}");
        }
        TRAY.with(|t| *t.borrow_mut() = Some(Tray { hwnd, shown: vec![] }));
    }
}

/// The shortcut of an icon, instead of the one it had before. False: Windows does not give it, because
/// something else has it.
pub fn set_hotkey(icon: u32, s: Option<Shortcut>) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_NOREPEAT};
    let Some(hwnd) = TRAY.with(|t| t.borrow().as_ref().map(|t| t.hwnd)) else {
        return false;
    };
    unsafe {
        let _ = UnregisterHotKey(hwnd, icon as i32);
        s.is_none_or(|s| RegisterHotKey(hwnd, icon as i32, HOT_KEY_MODIFIERS(s.mods) | MOD_NOREPEAT, s.key).is_ok())
    }
}

fn copy_into(dst: &mut [u16], s: &str) {
    let w: Vec<u16> = s.encode_utf16().take(dst.len() - 1).collect();
    dst[..w.len()].copy_from_slice(&w);
    dst[w.len()] = 0;
}

fn data(hwnd: HWND, s: &Shown) -> NOTIFYICONDATAW {
    let mut d = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: s.spec.id,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP,
        uCallbackMessage: WM_TRAY,
        hIcon: s.icon,
        ..Default::default()
    };
    copy_into(&mut d.szTip, &s.spec.tip);
    d
}

fn add(hwnd: HWND, s: &Shown) {
    unsafe {
        let mut d = data(hwnd, s);
        if !Shell_NotifyIconW(NIM_ADD, &d).as_bool() {
            log::warn!("Windows did not take the icon {}", s.spec.id);
        }
        d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        let _ = Shell_NotifyIconW(NIM_SETVERSION, &d);
    }
}

/// Shows exactly these icons. What did not change is left alone.
pub fn show(specs: Vec<Spec>) {
    let size = unsafe { GetSystemMetrics(SM_CXSMICON).max(16) as u32 };
    let dark = theme::taskbar_is_dark();
    TRAY.with(|t| {
        let mut t = t.borrow_mut();
        let Some(t) = t.as_mut() else { return };
        let hwnd = t.hwnd;
        t.shown.retain(|s| {
            let stays = specs.iter().any(|n| n.id == s.spec.id);
            if !stays {
                unsafe {
                    let _ = Shell_NotifyIconW(NIM_DELETE, &data(hwnd, s));
                    let _ = DestroyIcon(s.icon);
                }
            }
            stays
        });
        for spec in specs {
            match t.shown.iter_mut().find(|s| s.spec.id == spec.id) {
                Some(s) if s.spec == spec && s.dark == dark => {}
                Some(s) => {
                    let icon = make_icon(size, &pixels(&spec.look, size, dark));
                    let old = std::mem::replace(s, Shown { spec, dark, icon });
                    unsafe {
                        let _ = Shell_NotifyIconW(NIM_MODIFY, &data(hwnd, s));
                        let _ = DestroyIcon(old.icon);
                    }
                }
                None => {
                    let icon = make_icon(size, &pixels(&spec.look, size, dark));
                    t.shown.push(Shown { spec, dark, icon });
                    add(hwnd, t.shown.last().unwrap());
                }
            }
        }
    });
}

/// Test hook: the icons as they are now, at the sizes Windows uses, on a dark and on a light taskbar.
pub fn picture(file: &str) {
    const SIZES: [u32; 4] = [16, 20, 24, 32];
    const CELL: u32 = 40;
    let looks: Vec<Look> = TRAY.with(|t| t.borrow().as_ref().map(|t| t.shown.iter().map(|s| s.spec.look.clone()).collect()).unwrap_or_default());
    let mut out = image::RgbaImage::new(CELL * looks.len().max(1) as u32, CELL * 8);
    for (row, dark) in [true, false].into_iter().enumerate() {
        let back = if dark { 0x202020u32 } else { 0xeeeeee };
        for (i, size) in SIZES.into_iter().enumerate() {
            for (n, look) in looks.iter().enumerate() {
                let px = pixels(look, size, dark);
                let (left, top) = (n as u32 * CELL, (row * 4 + i) as u32 * CELL);
                for (x, y) in (0..CELL * CELL).map(|k| (k % CELL, k / CELL)) {
                    let gap = (CELL - size) / 2;
                    let inside = (gap..gap + size).contains(&x) && (gap..gap + size).contains(&y);
                    let p = if inside { px[((y - gap) * size + x - gap) as usize] } else { 0 };
                    let c = mix(back, p & 0xffffff, (p >> 24) as f32 / 255.0);
                    out.put_pixel(left + x, top + y, image::Rgba([(c >> 16) as u8, (c >> 8) as u8, c as u8, 255]));
                }
            }
        }
    }
    if let Err(e) = out.save(file) {
        log::warn!("{file}: {e}");
    }
}

/// A balloon / toast from the app's own icon.
pub fn notify(title: &str, body: &str) {
    TRAY.with(|t| {
        if let Some((hwnd, s)) = t.borrow().as_ref().and_then(|t| Some((t.hwnd, t.shown.iter().find(|s| s.spec.id == MAIN)?))) {
            let mut d = data(hwnd, s);
            d.uFlags = NIF_INFO;
            copy_into(&mut d.szInfoTitle, title);
            copy_into(&mut d.szInfo, body);
            d.dwInfoFlags = NIIF_USER | NIIF_LARGE_ICON;
            d.hBalloonIcon = app_icon(32);
            unsafe {
                let _ = Shell_NotifyIconW(NIM_MODIFY, &d);
            }
        }
    });
}

fn build(menu: HMENU, items: &[MenuItem]) {
    for it in items {
        // (an & would underline the next letter)
        let text = wide(&it.text.replace('&', "&&"));
        unsafe {
            let _ = AppendMenuW(menu, if it.checked { MF_STRING | MF_CHECKED } else { MF_STRING }, it.id as usize, PCWSTR(text.as_ptr()));
        }
    }
}

/// The window behind the open menu (0: none is open).
static MENU: AtomicIsize = AtomicIsize::new(0);
static MENUS_OPEN: AtomicU32 = AtomicU32::new(0);

/// A menu is open, or about to be.
pub fn menu_open() -> bool {
    MENUS_OPEN.load(SeqCst) > 0
}

/// Shows a menu with its upper left corner at `at`; `then` makes a command of the chosen id. Cmd::MenuClosed follows.
///
/// Windows runs a menu in a loop of its own until something is chosen. That is on a thread of its
/// own here, so that everything else goes on meanwhile.
pub fn show_menu(items: Vec<MenuItem>, at: Option<POINT>, then: impl FnOnce(u32) -> Cmd + Send + 'static) {
    theme::menu_theme();
    let mut pt = POINT::default();
    unsafe {
        match at {
            Some(at) => pt = at,
            None => drop(GetCursorPos(&mut pt)),
        }
        // one at a time
        let old = MENU.load(SeqCst);
        if old != 0 {
            let _ = PostMessageW(HWND(old as *mut _), WM_CANCELMODE, WPARAM(0), LPARAM(0));
        }
    }
    MENUS_OPEN.fetch_add(1, SeqCst);
    let run = move || {
        let id = unsafe { choose(&items, pt) };
        MENUS_OPEN.fetch_sub(1, SeqCst);
        if let Some(id) = id {
            post(then(id));
        }
        post(Cmd::MenuClosed);
    };
    if std::thread::Builder::new().name("menu".into()).spawn(run).is_err() {
        MENUS_OPEN.fetch_sub(1, SeqCst);
    }
}

unsafe fn choose(items: &[MenuItem], pt: POINT) -> Option<u32> {
    let before = GetForegroundWindow();
    let cls = wide("STATIC");
    let h = CreateWindowExW(WS_EX_TOOLWINDOW, PCWSTR(cls.as_ptr()), PCWSTR::null(), WS_POPUP, pt.x, pt.y, 0, 0, None, None, None, None).ok()?;
    MENU.store(h.0 as isize, SeqCst);
    let menu = CreatePopupMenu().ok()?;
    build(menu, items);
    // (in front: only then does a click elsewhere close the menu)
    let _ = SetForegroundWindow(h);
    let id = TrackPopupMenuEx(menu, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, pt.x, pt.y, h, None);
    let _ = DestroyMenu(menu);
    let _ = MENU.compare_exchange(h.0 as isize, 0, SeqCst, SeqCst);
    // the keyboard goes back to where it was, unless the user went elsewhere
    if GetForegroundWindow() == h && !before.0.is_null() {
        let _ = SetForegroundWindow(before);
    }
    let _ = DestroyWindow(h);
    (id.0 != 0).then_some(id.0 as u32)
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let tc = TASKBAR_CREATED.with(|t| *t.borrow());
    if msg == tc && tc != 0 {
        // Explorer started again: it wants the icons once more
        TRAY.with(|t| {
            if let Some(t) = t.try_borrow().ok().as_ref().and_then(|t| t.as_ref()) {
                t.shown.iter().for_each(|s| add(t.hwnd, s));
            }
        });
        return LRESULT(0);
    }
    match msg {
        WM_TRAY => {
            let (ev, id) = ((lp.0 & 0xffff) as u32, (lp.0 >> 16 & 0xffff) as u32);
            match ev {
                // Either mouse button opens the panel. Version 4 icons send WM_RBUTTONUP and then WM_CONTEXTMENU
                // (and WM_LBUTTONUP, then NIN_SELECT) for one click: act on one of each, or it closes again.
                WM_CONTEXTMENU => push(Cmd::TrayClick { icon: id, right: true }),
                0x400 | 0x401 => push(Cmd::TrayClick { icon: id, right: false }),
                0x405 => push(Cmd::BalloonClick),
                _ => {}
            }
            LRESULT(0)
        }
        WM_HOTKEY => {
            push(Cmd::Shortcut(wp.0 as u32));
            LRESULT(0)
        }
        WM_SHOW_SETTINGS => {
            push(Cmd::ShowSettings);
            LRESULT(0)
        }
        WM_SETTINGCHANGE | WM_DWMCOLORIZATIONCOLORCHANGED | WM_THEMECHANGED | WM_DISPLAYCHANGE => {
            push(Cmd::ThemeChanged);
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_POWERBROADCAST => {
            match wp.0 as u32 {
                PBT_APMRESUMEAUTOMATIC => push(Cmd::Resumed),
                PBT_POWERSETTINGCHANGE => {
                    let s = &*(lp.0 as *const POWERBROADCAST_SETTING);
                    if s.PowerSetting == SESSION_DISPLAY_STATUS && s.DataLength >= 1 {
                        crate::app::pc::MONITORS.store(s.Data[0], SeqCst);
                    }
                }
                _ => {}
            }
            LRESULT(1)
        }
        // Windows signs the user out, or an installer asks the app to close
        WM_ENDSESSION if wp.0 != 0 => {
            push(Cmd::Quit);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// Where an icon is on screen, when Windows says (it may be in the overflow area).
pub fn icon_rect(id: u32) -> Option<Rect> {
    let hwnd = TRAY.with(|t| t.borrow().as_ref().map(|t| t.hwnd))?;
    let id = NOTIFYICONIDENTIFIER { cbSize: std::mem::size_of::<NOTIFYICONIDENTIFIER>() as u32, hWnd: hwnd, uID: id, ..Default::default() };
    let r = unsafe { Shell_NotifyIconGetRect(&id) }.ok()?;
    (r.right > r.left).then(|| Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top))
}

/// Takes every icon away; `create` and `show` bring them back.
pub fn remove() {
    show(vec![]);
    if let Some(t) = TRAY.with(|t| t.borrow_mut().take()) {
        unsafe {
            let _ = DestroyWindow(t.hwnd);
        }
    }
}
