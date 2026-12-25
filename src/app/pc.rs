//! What this PC knows about itself, looked up on a thread of its own while Home Assistant is connected,
//! and what it does when asked. What of it goes out is decided in core/pc.rs.

use crate::app::ui_queue::{post, Cmd};
use crate::app::{media, picture, programs, sound, wol};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::SeqCst};
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eMultimedia, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::Security::*;
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives};
use windows::Win32::System::Com::*;
use windows::Win32::System::Performance::*;
use windows::Win32::System::Power::*;
use windows::Win32::System::RemoteDesktop::*;
use windows::Win32::System::Shutdown::*;
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Threading::{GetCurrentProcess, GetSystemTimes, OpenProcessToken};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windowsill::core::pc::{Facts, PcAction, Shared, Sound, Wish};

/// Whether anybody listens.
static WATCHING: AtomicBool = AtomicBool::new(false);
/// What is looked up only where the user shares it.
static PROGRAMS: AtomicBool = AtomicBool::new(false);
static MEDIA: AtomicBool = AtomicBool::new(false);
/// Something was changed here: look at once.
static LOOK_NOW: AtomicBool = AtomicBool::new(false);
/// As Windows last said: 0 off, 1 on, 2 dimmed; 9 not yet.
pub static MONITORS: AtomicU8 = AtomicU8::new(9);

/// Stands in for a sound device while trying things out (WINDOWSILL_DRY): the volume, and 128 while muted.
static PRETEND: AtomicU8 = AtomicU8::new(40);

fn dry() -> bool {
    std::env::var_os("WINDOWSILL_DRY").is_some()
}

const LOOK: Duration = Duration::from_secs(1);
/// Loads are averages over this time.
const MEASURE: Duration = Duration::from_secs(30);

/// How often the lists of monitors and sound devices are read.
const LISTS: Duration = Duration::from_secs(5);

/// `programs`: something here needs to know them.
pub fn shares(s: &Shared, programs: bool) {
    PROGRAMS.store(s.see_program || programs, SeqCst);
    MEDIA.store(s.see_media, SeqCst);
}

/// Reads the lists again, and tells what is known also if it is the same.
pub fn look_now() {
    LOOK_NOW.store(true, SeqCst);
}

pub fn watch(on: bool) {
    WATCHING.store(on, SeqCst);
}

/// Starts the thread; it sends Cmd::PcFacts whenever something changed.
pub fn start() {
    let r = std::thread::Builder::new().name("windowsill-pc".into()).spawn(|| {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let mut facts = Facts { user: user(), boot: boot(), ..Default::default() };
        let mut told: Option<Facts> = None;
        let mut load = Load::new();
        let mut names = programs::Programs::default();
        let mut lists_at = Instant::now();
        // (the first look at the load comes soon, the others are averages)
        let mut measure_at = Instant::now() + Duration::from_secs(3);
        loop {
            std::thread::sleep(LOOK);
            if !WATCHING.load(SeqCst) {
                told = None;
                continue;
            }
            facts.locked = locked();
            facts.idle = idle();
            facts.full_screen = Some(facts.locked != Some(true) && full_screen());
            facts.monitors = match MONITORS.load(SeqCst) {
                9 => None,
                m => Some(m != 0),
            };
            (facts.volume, facts.muted) = match endpoint().and_then(|e| unsafe { Ok((e.GetMasterVolumeLevelScalar()?, e.GetMute()?)) }) {
                Ok((v, m)) => (Some((v * 100.0).round() as u8), Some(m.as_bool())),
                Err(_) if dry() => (Some(PRETEND.load(SeqCst) & 127), Some(PRETEND.load(SeqCst) >= 128)),
                Err(_) => (None, None),
            };
            facts.looked = PROGRAMS.load(SeqCst);
            (facts.program, facts.programs) = if facts.looked { names.look() } else { (None, vec![]) };
            facts.media = MEDIA.load(SeqCst).then(media::look);
            let now = LOOK_NOW.swap(false, SeqCst);
            if now || Instant::now() >= lists_at {
                lists_at = Instant::now() + LISTS;
                facts.screens = picture::look();
                facts.sound = if dry() { Some(pretend_sound()) } else { sound::look() };
            }
            if Instant::now() >= measure_at {
                facts.adapters = wol::adapters().into_iter().map(|a| a.mac).collect();
                measure_at = Instant::now() + MEASURE;
                facts.cpu = load.cpu();
                facts.gpu = load.gpu();
                facts.memory = memory();
                facts.disks = disks();
                (facts.battery, facts.charging) = battery();
            }
            if now || told.as_ref() != Some(&facts) {
                told = Some(facts.clone());
                post(Cmd::PcFacts(Box::new(facts.clone())));
            }
        }
    });
    if let Err(e) = r {
        log::error!("this PC cannot be watched: {e}");
    }
}

fn user() -> Option<String> {
    std::env::var("USERNAME").ok().filter(|u| !u.is_empty())
}

fn boot() -> Option<String> {
    let up = chrono::Duration::milliseconds(unsafe { GetTickCount64() } as i64);
    let at = chrono::Utc::now() - up;
    // (to the minute: worked out anew after every start of the app, it should come out the same)
    use chrono::{DurationRound, SecondsFormat};
    Some(at.duration_round(chrono::Duration::minutes(1)).ok()?.to_rfc3339_opts(SecondsFormat::Secs, true))
}

/// Whether the user signed in to Windows a moment ago, so that this start of the app belongs to it.
pub fn just_signed_in() -> bool {
    unsafe {
        let mut data = PWSTR::null();
        let mut len = 0u32;
        if WTSQuerySessionInformationW(WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION, WTSSessionInfo, &mut data, &mut len).is_err() {
            return false;
        }
        // (both in units of 100 ns)
        let since = (len as usize >= std::mem::size_of::<WTSINFOW>()).then(|| {
            let info = &*(data.0 as *const WTSINFOW);
            info.CurrentTime - info.LogonTime
        });
        WTSFreeMemory(data.0 as *mut _);
        since.is_some_and(|s| (0..5 * 60 * 10_000_000).contains(&s))
    }
}

fn locked() -> Option<bool> {
    unsafe {
        let mut data = PWSTR::null();
        let mut len = 0u32;
        WTSQuerySessionInformationW(WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION, WTSSessionInfoEx, &mut data, &mut len).ok()?;
        let info = &*(data.0 as *const WTSINFOEXW);
        // SessionFlags: 0 locked, 1 unlocked
        let flags = (len as usize >= std::mem::size_of::<WTSINFOEXW>() && info.Level == 1).then(|| info.Data.WTSInfoExLevel1.SessionFlags);
        WTSFreeMemory(data.0 as *mut _);
        match flags? {
            0 => Some(true),
            1 => Some(false),
            _ => None,
        }
    }
}

fn idle() -> Option<u64> {
    let mut l = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe { GetLastInputInfo(&mut l).as_bool().then(|| (GetTickCount64() as u32).wrapping_sub(l.dwTime) as u64 / 60_000) }
}

/// Whether a window covers a whole screen. Which one stays here.
fn full_screen() -> bool {
    unsafe {
        let h = GetForegroundWindow();
        if h.is_invalid() || h == GetShellWindow() || !IsWindowVisible(h).as_bool() {
            return false;
        }
        let mut class = [0u16; 32];
        let n = GetClassNameW(h, &mut class).max(0) as usize;
        if matches!(String::from_utf16_lossy(&class[..n]).as_str(), "WorkerW" | "Progman" | "XamlExplorerHostIslandWindow") {
            return false;
        }
        // (a maximized window may cover the screen too, when the taskbar hides by itself)
        let style = GetWindowLongW(h, GWL_STYLE) as u32;
        if IsZoomed(h).as_bool() && style & WS_CAPTION.0 == WS_CAPTION.0 {
            return false;
        }
        let mut r = RECT::default();
        let mut m = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetWindowRect(h, &mut r).is_err() || !GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m).as_bool() {
            return false;
        }
        let s = m.rcMonitor;
        r.left <= s.left && r.top <= s.top && r.right >= s.right && r.bottom >= s.bottom
    }
}

fn memory() -> Option<u8> {
    let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe { GlobalMemoryStatusEx(&mut m) }.ok()?;
    Some(m.dwMemoryLoad.min(100) as u8)
}

fn battery() -> (Option<u8>, Option<bool>) {
    let mut s = SYSTEM_POWER_STATUS::default();
    // (flags: 128 no battery, 255 unknown, 8 charging)
    if unsafe { GetSystemPowerStatus(&mut s) }.is_err() || s.BatteryFlag & 128 != 0 || s.BatteryLifePercent > 100 {
        return (None, None);
    }
    (Some(s.BatteryLifePercent), Some(s.BatteryFlag & 8 != 0))
}

/// Free space of the built-in drives. In whole GB, or it would change all the time.
fn disks() -> std::collections::BTreeMap<char, f64> {
    const FIXED: u32 = 3;
    let there = unsafe { GetLogicalDrives() };
    (0..26u32)
        .filter(|i| there >> i & 1 == 1)
        .filter_map(|i| {
            let letter = (b'A' + i as u8) as char;
            let root = crate::app::sys::wide(&format!("{letter}:\\"));
            let root = PCWSTR(root.as_ptr());
            let mut free = 0u64;
            unsafe {
                if GetDriveTypeW(root) != FIXED {
                    return None;
                }
                GetDiskFreeSpaceExW(root, None, None, Some(&mut free)).ok()?;
            }
            Some((letter, (free as f64 / 1e9).round()))
        })
        .collect()
}

struct Load {
    /// Idle and total time when last asked.
    cpu: Option<(u64, u64)>,
    /// The query and its counter.
    gpu: Option<(isize, isize)>,
}

impl Load {
    fn new() -> Load {
        let mut l = Load { cpu: None, gpu: None };
        l.cpu();
        let (mut q, mut c) = (0isize, 0isize);
        unsafe {
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut q) == 0 {
                if PdhAddEnglishCounterW(q, w!("\\GPU Engine(*)\\Utilization Percentage"), 0, &mut c) == 0 {
                    PdhCollectQueryData(q);
                    l.gpu = Some((q, c));
                } else {
                    PdhCloseQuery(q);
                }
            }
        }
        l
    }

    fn cpu(&mut self) -> Option<u8> {
        let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
        unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.ok()?;
        let n = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
        // (kernel time includes the idle time)
        let now = (n(idle), n(kernel) + n(user));
        let was = self.cpu.replace(now)?;
        let (idle, all) = (now.0.saturating_sub(was.0), now.1.saturating_sub(was.1));
        (all > 0).then(|| (100.0 * (1.0 - idle as f64 / all as f64)).round().clamp(0.0, 100.0) as u8)
    }

    /// The busiest part of the GPU, as Task Manager shows it: what all programs use of each part, added up.
    fn gpu(&mut self) -> Option<u8> {
        let (q, c) = self.gpu?;
        unsafe {
            if PdhCollectQueryData(q) != 0 {
                return None;
            }
            let (mut size, mut count) = (0u32, 0u32);
            PdhGetFormattedCounterArrayW(c, PDH_FMT_DOUBLE, &mut size, &mut count, None);
            if size == 0 {
                return None;
            }
            // (of u64: the items need that alignment)
            let mut buf = vec![0u64; size as usize / 8 + 1];
            let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
            if PdhGetFormattedCounterArrayW(c, PDH_FMT_DOUBLE, &mut size, &mut count, Some(items)) != 0 {
                return None;
            }
            let mut parts = std::collections::HashMap::<String, f64>::new();
            for i in std::slice::from_raw_parts(items, count as usize) {
                // pid_4711_luid_0x00000000_0x0000D3A5_phys_0_eng_0_engtype_3D
                let name = i.szName.to_string().unwrap_or_default();
                if let Some((_, part)) = name.split_once("_luid_").filter(|_| i.FmtValue.CStatus == 0) {
                    *parts.entry(part.to_string()).or_default() += i.FmtValue.Anonymous.doubleValue;
                }
            }
            parts.into_values().fold(None, |most: Option<f64>, v| Some(most.unwrap_or(0.0).max(v))).map(|v| v.round().clamp(0.0, 100.0) as u8)
        }
    }
}

/// The volume of the sound device in use.
fn endpoint() -> windows::core::Result<IAudioEndpointVolume> {
    unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        all.GetDefaultAudioEndpoint(eRender, eMultimedia)?.Activate(CLSCTX_ALL, None)
    }
}

/// Does it, on a thread of its own, then answers with Cmd::PcDone. `seq` None: nobody waits.
pub fn act(a: PcAction, force: bool, tray: isize, seq: Option<i64>) {
    std::thread::spawn(move || {
        // (for trying it out)
        let result = if dry() {
            log::info!("would do {a:?}, force {force}");
            let now = PRETEND.load(SeqCst);
            match a {
                PcAction::Volume(v) => PRETEND.store(now & 128 | v, SeqCst),
                PcAction::Muted(on) => PRETEND.store(now & 127 | (on as u8) << 7, SeqCst),
                _ => {}
            }
            Ok(())
        } else {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                run(a, force, HWND(tray as *mut _))
            }
        };
        if let Err(e) = &result {
            log::warn!("{a:?} did not work: {e}");
        }
        post(Cmd::PcDone { seq, error: result.err().map(|e| words(a, &e)) });
    });
}

/// The same for what is not a PcAction. The app itself does the rest of them.
pub fn wish(w: Wish, seq: Option<i64>) {
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let result = match &w {
            Wish::Picture(m, way, data) => picture::set(m.as_deref(), *way, data),
            Wish::PictureNormal(m, way) => picture::normal(m.as_deref(), *way),
            Wish::Preset(m, way, name, Some(levels)) => picture::preset(m.as_deref(), *way, name, *levels),
            Wish::Preset(_, _, name, None) => Err(format!("There is no preset called {name}")),
            _ if dry() => {
                log::info!("would do {w:?}");
                Ok(())
            }
            Wish::Sound(which, name) => sound::choose(*which, name),
            Wish::Media(key) => media::press(*key),
            Wish::Camera(_) | Wish::Cancel => Ok(()),
        };
        if let Err(e) = &result {
            log::warn!("{w:?} did not work: {e}");
        }
        look_now();
        post(Cmd::PcDone { seq, error: result.err() });
    });
}

fn pretend_sound() -> Sound {
    let all = |n: &[&str]| n.iter().map(|n| n.to_string()).collect::<Vec<_>>();
    let one = |n: &str| Some(n.to_string());
    Sound { outputs: all(&["Speakers", "Headset"]), inputs: all(&["Headset microphone", "Webcam"]), output: one("Speakers"), output_calls: one("Headset"), input: one("Webcam"), input_calls: one("Headset microphone") }
}

fn words(a: PcAction, e: &windows::core::Error) -> String {
    match a {
        PcAction::Volume(_) | PcAction::Muted(_) => "This PC has no sound device in use".into(),
        _ => format!("Windows did not do it: {}", e.message()),
    }
}

unsafe fn run(a: PcAction, force: bool, tray: HWND) -> windows::core::Result<()> {
    let reason = SHTDN_REASON_MAJOR_OTHER | SHTDN_REASON_MINOR_OTHER | SHTDN_REASON_FLAG_PLANNED;
    let how = |f: EXIT_WINDOWS_FLAGS| f | if force { EWX_FORCE } else { EWX_FORCEIFHUNG };
    match a {
        PcAction::Lock => LockWorkStation(),
        PcAction::Monitors(on) => {
            // to our own window: Windows does the rest, and no other program is asked
            PostMessageW(tray, WM_SYSCOMMAND, WPARAM(SC_MONITORPOWER as usize), LPARAM(if on { -1 } else { 2 }))?;
            if on {
                // a small movement wakes them for certain
                for dx in [1, -1] {
                    let mi = MOUSEINPUT { dx, dwFlags: MOUSEEVENTF_MOVE, ..Default::default() };
                    SendInput(&[INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } }], std::mem::size_of::<INPUT>() as i32);
                }
            }
            Ok(())
        }
        PcAction::Volume(v) => endpoint()?.SetMasterVolumeLevelScalar(v as f32 / 100.0, std::ptr::null()),
        PcAction::Muted(on) => endpoint()?.SetMute(on, std::ptr::null()),
        PcAction::Sleep | PcAction::Hibernate => {
            allow_shutdown()?;
            match SetSuspendState(a == PcAction::Hibernate, false, false).as_bool() {
                true => Ok(()),
                false => Err(windows::core::Error::from_win32()),
            }
        }
        PcAction::ShutDown => allow_shutdown().and_then(|_| ExitWindowsEx(how(EWX_SHUTDOWN | EWX_POWEROFF), reason)),
        PcAction::Restart => allow_shutdown().and_then(|_| ExitWindowsEx(how(EWX_REBOOT), reason)),
        PcAction::SignOut => ExitWindowsEx(how(EWX_LOGOFF), reason),
    }
}

/// Every user has this right, but a program has to switch it on.
unsafe fn allow_shutdown() -> windows::core::Result<()> {
    let mut token = HANDLE::default();
    OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token)?;
    let mut p = TOKEN_PRIVILEGES { PrivilegeCount: 1, ..Default::default() };
    let r = LookupPrivilegeValueW(PCWSTR::null(), SE_SHUTDOWN_NAME, &mut p.Privileges[0].Luid).and_then(|_| {
        p.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
        AdjustTokenPrivileges(token, false, Some(&p), 0, None, None)
    });
    let _ = CloseHandle(token);
    r
}
