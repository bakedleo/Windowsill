//! Small Windows helpers: paths, logging, DPAPI, autostart, opening URLs, wide strings.

use anyhow::{anyhow, Result};
use base64::Engine;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPT_INTEGER_BLOB};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windowsill::core::monitor::MonitorId;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
/// Started with --demo.
static DEMO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn is_demo() -> bool {
    DEMO.load(std::sync::atomic::Ordering::Relaxed)
}

/// A demo has folders of its own, does nothing to this PC, and is left alone by the real one. First thing
/// in the program: everything else asks for the folders.
pub fn start_demo() {
    DEMO.store(true, std::sync::atomic::Ordering::Relaxed);
    if std::env::var_os("WINDOWSILL_HOME").is_none() {
        std::env::set_var("WINDOWSILL_HOME", std::env::temp_dir().join("Windowsill demo"));
    }
    std::env::set_var("WINDOWSILL_DRY", "1");
}

/// Tells a copy with folders of its own (a test, the demo) from the real one, whose name is empty.
pub fn copy_name() -> String {
    std::env::var("WINDOWSILL_HOME").unwrap_or_default().replace(['\\', '/', ':'], "_")
}

/// %AppData%\Windowsill (settings); WINDOWSILL_HOME overrides it for tests.
pub fn config_dir() -> PathBuf {
    if let Some(h) = std::env::var_os("WINDOWSILL_HOME") {
        let d = PathBuf::from(h).join("config");
        let _ = std::fs::create_dir_all(&d);
        return d;
    }
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    let d = base.join("Windowsill");
    let _ = std::fs::create_dir_all(&d);
    d
}

/// %LocalAppData%\Windowsill (log, thumbnails, update staging).
pub fn data_dir() -> PathBuf {
    if let Some(h) = std::env::var_os("WINDOWSILL_HOME") {
        let d = PathBuf::from(h).join("data");
        let _ = std::fs::create_dir_all(&d);
        return d;
    }
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    let d = base.join("Windowsill");
    let _ = std::fs::create_dir_all(&d);
    d
}

/// Porchlight is installed for this user: it shows who is at the door already.
pub fn has_porchlight() -> bool {
    std::env::var_os("LOCALAPPDATA").is_some_and(|d| PathBuf::from(d).join("Programs/Porchlight/porchlight.exe").is_file())
}

pub fn exe_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(|p| p.to_path_buf())).unwrap_or_else(|| PathBuf::from("."))
}

/// What the program file is called, which is also what Windows shows of it here and there (Task Manager). Up to
/// 0.13.1 it had no capital.
pub const EXE: &str = "Windowsill.exe";

/// This program, spelled as it should be: it may have been started by its old name.
pub fn exe_path() -> std::io::Result<PathBuf> {
    let p = std::env::current_exe()?;
    Ok(if p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(EXE)) { p.with_file_name(EXE) } else { p })
}

/// Gives the file and the start with Windows the capital that they lack after an update.
/// (Shortcuts work as they are: Windows goes by the name on the disk.)
pub fn name_the_exe() {
    let Ok(exe) = exe_path() else { return };
    let there = std::fs::read_dir(exe_dir()).into_iter().flatten().flatten().map(|e| e.file_name()).find(|n| n.eq_ignore_ascii_case(EXE));
    if there.is_some_and(|n| n != EXE) {
        match std::fs::rename(&exe, &exe) {
            Ok(()) => log::info!("the program file is called {EXE} now"),
            Err(e) => log::warn!("the program file keeps its old name: {e}"),
        }
    }
    let (Some(now), want) = (reg_string(HKEY_CURRENT_USER, RUN_KEY, "Windowsill"), run_command(&exe)) else { return };
    if now != want && now.eq_ignore_ascii_case(&want) {
        if let Err(e) = set_autostart(true) {
            log::warn!("start with Windows: {e:#}");
        }
    }
}

fn run_command(exe: &std::path::Path) -> String {
    format!("\"{}\" --autostart", exe.display())
}

// ---------------------------------------------------------------- logging

struct FileLog {
    file: Mutex<Option<std::fs::File>>,
}

impl log::Log for FileLog {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Info || m.target().starts_with("windowsill")
    }
    fn log(&self, r: &log::Record) {
        if !self.enabled(r.metadata()) {
            return;
        }
        let line = format!("{} {:5} {}: {}\n", chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f"), r.level(), r.target(), r.args());
        if let Ok(mut g) = self.file.lock() {
            if let Some(f) = g.as_mut() {
                let _ = f.write_all(line.as_bytes());
            }
        }
        if cfg!(debug_assertions) {
            eprint!("{line}");
        }
    }
    fn flush(&self) {}
}

pub fn init_logging() {
    let path = data_dir().join("windowsill.log");
    // keep the log small: start over above 2 MB, keeping one old copy
    if std::fs::metadata(&path).map(|m| m.len() > 2_000_000).unwrap_or(false) {
        let _ = std::fs::rename(&path, data_dir().join("windowsill.old.log"));
    }
    let file = OpenOptions::new().create(true).append(true).open(&path).ok();
    let logger = Box::leak(Box::new(FileLog { file: Mutex::new(file) }));
    let _ = log::set_logger(logger);
    log::set_max_level(log::LevelFilter::Debug);
}

// ---------------------------------------------------------------- DPAPI

pub fn protect(plain: &str) -> Result<String> {
    if plain.is_empty() {
        return Ok(String::new());
    }
    unsafe {
        let bytes = plain.as_bytes();
        let input = CRYPT_INTEGER_BLOB { cbData: bytes.len() as u32, pbData: bytes.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB::default();
        CryptProtectData(&input, &HSTRING::from("Windowsill"), None, None, None, 0, &mut out)?;
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        let _ = LocalFree(HLOCAL(out.pbData as _));
        Ok(base64::engine::general_purpose::STANDARD.encode(v))
    }
}

pub fn unprotect(enc: &str) -> Result<String> {
    if enc.is_empty() {
        return Ok(String::new());
    }
    let data = base64::engine::general_purpose::STANDARD.decode(enc)?;
    unsafe {
        let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB::default();
        CryptUnprotectData(&input, None, None, None, None, 0, &mut out).map_err(|e| anyhow!("cannot decrypt (made on another PC or user?): {e}"))?;
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        let _ = LocalFree(HLOCAL(out.pbData as _));
        Ok(String::from_utf8(v)?)
    }
}

// ---------------------------------------------------------------- autostart

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

pub fn autostart_enabled() -> bool {
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(RUN_KEY), 0, KEY_READ, &mut key).is_err() {
            return false;
        }
        let ok = RegQueryValueExW(key, &HSTRING::from("Windowsill"), None, None, None, None).is_ok();
        let _ = RegCloseKey(key);
        ok
    }
}

pub fn set_autostart(on: bool) -> Result<()> {
    unsafe {
        let mut key = HKEY::default();
        RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(RUN_KEY), 0, KEY_SET_VALUE, &mut key).ok()?;
        let r = if on {
            let v = wide(&run_command(&exe_path()?));
            let bytes = std::slice::from_raw_parts(v.as_ptr() as *const u8, v.len() * 2);
            RegSetValueExW(key, &HSTRING::from("Windowsill"), 0, REG_SZ, Some(bytes))
        } else {
            RegDeleteValueW(key, &HSTRING::from("Windowsill"))
        };
        let _ = RegCloseKey(key);
        r.ok()?;
        Ok(())
    }
}

pub fn open_url(url: &str) {
    let u = wide(url);
    let verb = wide("open");
    unsafe {
        ShellExecuteW(None, PCWSTR(verb.as_ptr()), PCWSTR(u.as_ptr()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
    }
}

/// Monotonic milliseconds since the app started.
pub fn mono_ms() -> u64 {
    use std::sync::OnceLock;
    use std::time::Instant;
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

// ---------------------------------------------------------------- monitors and dialogs

#[derive(Debug, Clone)]
pub struct Monitor {
    pub device: String,
    pub work: windowsill::core::place::Rect,
    pub full: windowsill::core::place::Rect,
    pub primary: bool,
}

pub fn monitors() -> Vec<Monitor> {
    use windows::Win32::Foundation::{BOOL, LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::*;
    unsafe extern "system" fn cb(h: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        let out = &mut *(data.0 as *mut Vec<Monitor>);
        let mut mi = MONITORINFOEXW::default();
        mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(h, &mut mi as *mut _ as *mut MONITORINFO).as_bool() {
            let r = |r: RECT| windowsill::core::place::Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top);
            let len = mi.szDevice.iter().position(|&c| c == 0).unwrap_or(mi.szDevice.len());
            out.push(Monitor {
                device: String::from_utf16_lossy(&mi.szDevice[..len]),
                work: r(mi.monitorInfo.rcWork),
                full: r(mi.monitorInfo.rcMonitor),
                primary: mi.monitorInfo.dwFlags & 1 != 0,
            });
        }
        true.into()
    }
    let mut out: Vec<Monitor> = vec![];
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut out as *mut _ as isize));
    }
    out
}

/// The names and lasting ids of `all`, in the same order.
pub fn monitor_ids(all: &[Monitor]) -> Vec<MonitorId> {
    use windows::Win32::Graphics::Gdi::{EnumDisplayDevicesW, DISPLAY_DEVICEW};
    const INTERFACE_NAME: u32 = 1; // EDD_GET_DEVICE_INTERFACE_NAME
    all.iter()
        .map(|m| {
            let name = wide(&m.device);
            let mut d = DISPLAY_DEVICEW { cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
            let ok = unsafe { EnumDisplayDevicesW(PCWSTR(name.as_ptr()), 0, &mut d, INTERFACE_NAME) }.as_bool();
            let len = d.DeviceID.iter().position(|&c| c == 0).unwrap_or(d.DeviceID.len());
            MonitorId { device: m.device.clone(), id: if ok { String::from_utf16_lossy(&d.DeviceID[..len]) } else { String::new() }, primary: m.primary }
        })
        .collect()
}

/// The monitor chosen in Settings, while it is connected.
pub fn chosen_monitor(device: &str, id: &str) -> Option<Monitor> {
    if device.is_empty() && id.is_empty() {
        return None;
    }
    let all = monitors();
    let i = windowsill::core::monitor::find(&monitor_ids(&all), device, id)?;
    all.get(i).cloned()
}

/// Whether Do not disturb is on in Windows.
pub fn do_not_disturb() -> bool {
    use windows::UI::Notifications::{ToastNotificationManager, ToastNotificationMode};
    // (a demo shows what it is there to show)
    if is_demo() {
        return false;
    }
    if let Ok(mode) = ToastNotificationManager::GetDefault().and_then(|m| m.NotificationMode()) {
        return mode != ToastNotificationMode::Unrestricted;
    }
    focus_assist()
}

/// The same for Windows 10, which has no official way to ask: 0 off, 1 priority only, 2 alarms only.
fn focus_assist() -> bool {
    use windows::core::{s, w};
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    type Query = unsafe extern "system" fn(*const u64, *const u8, *const u8, *mut u32, *mut u32, *mut u32) -> i32;
    const ACTIVE_PROFILE: u64 = 0x0D83_063E_A3BF_1C75; // WNF_SHEL_QUIETHOURS_ACTIVE_PROFILE_CHANGED
    unsafe {
        let Some(f) = GetModuleHandleW(w!("ntdll.dll")).ok().and_then(|h| GetProcAddress(h, s!("NtQueryWnfStateData"))) else {
            return false;
        };
        let query: Query = std::mem::transmute(f);
        let (mut stamp, mut profile, mut size) = (0u32, 0u32, 4u32);
        query(&ACTIVE_PROFILE, std::ptr::null(), std::ptr::null(), &mut stamp, &mut profile, &mut size) == 0 && size >= 4 && profile > 0
    }
}

/// Notifications of earlier versions were shown by Windows, under a name registered for them.
pub fn forget_windows_notifications() {
    use windows::UI::Notifications::ToastNotificationManager;
    const APP: &str = r"Software\Classes\AppUserModelId\Windowsill.App";
    const SERVER: &str = r"Software\Classes\CLSID\{7C0E6F0B-53A4-4D0E-9A5E-2F6B1A7D94C3}";
    if is_demo() || std::env::var_os("WINDOWSILL_HOME").is_some() || reg_string(HKEY_CURRENT_USER, APP, "DisplayName").is_none() {
        return;
    }
    std::thread::spawn(|| {
        let _ = ToastNotificationManager::History().and_then(|h| h.ClearWithId(&HSTRING::from("Windowsill.App")));
        for key in [APP, SERVER] {
            unsafe {
                let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(key));
            }
        }
        let _ = std::fs::remove_dir_all(data_dir().join("notification-pictures"));
    });
}

/// The monitor named `device`, else the primary one.
pub fn monitor_for(device: &str) -> Monitor {
    let all = monitors();
    all.iter().find(|m| !device.is_empty() && m.device == device).or_else(|| all.iter().find(|m| m.primary)).or(all.first()).cloned().unwrap_or(Monitor {
        device: String::new(),
        work: windowsill::core::place::Rect::new(0, 0, 1920, 1040),
        full: windowsill::core::place::Rect::new(0, 0, 1920, 1080),
        primary: true,
    })
}

/// DPI scale of the monitor holding `r`.
pub fn scale_at(r: windowsill::core::place::Rect) -> f32 {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTOPRIMARY};
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    unsafe {
        let m = MonitorFromPoint(POINT { x: r.x + r.w / 2, y: r.y + r.h / 2 }, MONITOR_DEFAULTTOPRIMARY);
        let (mut x, mut y) = (96u32, 96u32);
        let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
        x as f32 / 96.0
    }
}

const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{AE3DEEF8-5982-44BF-B3AA-55C0744F4A1F}_is1";

fn reg_read_string(key: HKEY, name: &str) -> Option<String> {
    unsafe {
        let mut len = 0u32;
        RegQueryValueExW(key, &HSTRING::from(name), None, None, None, Some(&mut len)).ok().ok()?;
        let mut buf = vec![0u16; (len as usize / 2) + 1];
        let mut len2 = (buf.len() * 2) as u32;
        RegQueryValueExW(key, &HSTRING::from(name), None, None, Some(buf.as_mut_ptr() as *mut u8), Some(&mut len2)).ok().ok()?;
        let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..n]))
    }
}

/// When this copy was put in place by the installer, keeps the version shown in
/// Apps and Features in step after a self-update (the updater swaps files in the install folder).
pub fn sync_installed_version() {
    if set_uninstall_values(&[("DisplayVersion", windowsill::VERSION), ("DisplayName", "Windowsill")]) {
        log::info!("Apps and Features entry now shows {}", windowsill::VERSION);
        // Windows caches an exe's icon by path: after an update it must look again
        if let Ok(exe) = std::env::current_exe() {
            crate::app::shortcuts::refresh(&exe);
            crate::app::shortcuts::refresh_all();
        }
    }
}

/// The icon of Windowsill in the list of installed apps.
pub fn set_installed_icon(ico: &std::path::Path) {
    set_uninstall_values(&[("DisplayIcon", &ico.to_string_lossy())]);
}

/// The uninstaller Windows starts for this copy.
pub fn installed_uninstaller() -> Option<PathBuf> {
    let s = reg_string(HKEY_CURRENT_USER, UNINSTALL_KEY, "UninstallString")?;
    let p = PathBuf::from(s.trim().trim_matches('"'));
    let ours = p.file_name()?.to_string_lossy().to_lowercase();
    (ours.starts_with("unins") && ours.ends_with(".exe")).then_some(p)
}

/// True when this exe is the one the installer put on this PC.
pub fn is_installed_copy() -> bool {
    let Some(loc) = reg_string(HKEY_CURRENT_USER, UNINSTALL_KEY, "InstallLocation").filter(|l| !l.is_empty()) else { return false };
    PathBuf::from(loc.trim_end_matches('\\')).canonicalize().ok() == exe_dir().canonicalize().ok()
}

/// Writes values of the installer's entry in Windows; only from the installed copy, and only when
/// one differs. True when written.
fn set_uninstall_values(values: &[(&str, &str)]) -> bool {
    if !is_installed_copy() || values.iter().all(|(n, v)| reg_string(HKEY_CURRENT_USER, UNINSTALL_KEY, n).as_deref() == Some(*v)) {
        return false;
    }
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(UNINSTALL_KEY), 0, KEY_SET_VALUE, &mut key).is_err() {
            return false;
        }
        for (name, value) in values {
            let v = wide(value);
            let bytes = std::slice::from_raw_parts(v.as_ptr() as *const u8, v.len() * 2);
            let _ = RegSetValueExW(key, &HSTRING::from(*name), 0, REG_SZ, Some(bytes));
        }
        let _ = RegCloseKey(key);
    }
    true
}

/// Reads a string value under `root\path` (None if missing).
pub fn reg_string(root: HKEY, path: &str, name: &str) -> Option<String> {
    unsafe {
        let mut key = HKEY::default();
        RegOpenKeyExW(root, &HSTRING::from(path), 0, KEY_READ, &mut key).ok().ok()?;
        let v = reg_read_string(key, name);
        let _ = RegCloseKey(key);
        v
    }
}

/// Reads a DWORD value under `root\path` (None if missing).
pub fn reg_dword(root: HKEY, path: &str, name: &str) -> Option<u32> {
    unsafe {
        let mut key = HKEY::default();
        RegOpenKeyExW(root, &HSTRING::from(path), 0, KEY_READ, &mut key).ok().ok()?;
        let mut v = 0u32;
        let mut len = 4u32;
        let r = RegQueryValueExW(key, &HSTRING::from(name), None, None, Some(&mut v as *mut u32 as *mut u8), Some(&mut len));
        let _ = RegCloseKey(key);
        r.ok().ok().map(|_| v)
    }
}

/// Title bar in the theme's colours (Windows 11; Windows 10 only takes light or dark).
pub fn set_title_bar(hwnd: windows::Win32::Foundation::HWND, dark: bool, bg: u32, text: u32) {
    use windows::Win32::Graphics::Dwm::*;
    let set = |attr, v: u32| unsafe {
        let _ = DwmSetWindowAttribute(hwnd, attr, &v as *const u32 as *const _, 4);
    };
    set(DWMWA_USE_IMMERSIVE_DARK_MODE, dark as u32);
    set(DWMWA_CAPTION_COLOR, crate::app::text::colorref(bg).0);
    set(DWMWA_TEXT_COLOR, crate::app::text::colorref(text).0);
}

static STEP: std::sync::Mutex<&str> = std::sync::Mutex::new("");

/// Notes what closing down is doing, for the log if it hangs.
pub fn closing(step: &'static str) {
    if let Ok(mut s) = STEP.lock() {
        *s = step;
    }
}

/// Ends the process in 3 seconds if closing down has not done so by then.
pub fn end_soon() {
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(3));
        log::error!("closing hung ({}); ending the process", STEP.lock().map(|s| *s).unwrap_or(""));
        end_process();
    });
}

/// Ends the process once everything is saved and closed. A normal exit runs the unload code of
/// every DLL, and one of them can block there for good: the process stays and keeps the exe locked.
pub fn end_process() -> ! {
    use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
    log::logger().flush();
    unsafe {
        let _ = TerminateProcess(GetCurrentProcess(), 0);
    }
    std::process::exit(0)
}

/// 32 random hex digits.
pub fn new_id() -> String {
    let g = unsafe { windows::Win32::System::Com::CoCreateGuid() }.expect("a GUID");
    format!("{:032x}", g.to_u128())
}

/// True when the user's clock says 3:15 PM, not 15:15.
pub fn twelve_hours() -> bool {
    use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_SSHORTTIME};
    let mut b = [0u16; 80];
    let n = unsafe { GetLocaleInfoEx(windows::core::PCWSTR::null(), LOCALE_SSHORTTIME, Some(&mut b)) };
    String::from_utf16_lossy(&b[..n.max(0) as usize]).contains('h')
}
