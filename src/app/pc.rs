//! What this PC knows about itself, looked up on a thread of its own while Home Assistant is connected,
//! and what it does when asked. What of it goes out is decided in core/pc.rs.

use crate::app::machine::{allow_shutdown, battery, boot, disks, memory, Load};
use crate::app::ui_queue::{post, Cmd};
use crate::app::{media, picture, programs, sound, wol};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::SeqCst};
use std::time::{Duration, Instant};
use windows::core::PWSTR;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eMultimedia, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::*;
use windows::Win32::System::Power::*;
use windows::Win32::System::RemoteDesktop::*;
use windows::Win32::System::Shutdown::*;
use windows::Win32::System::SystemInformation::*;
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

/// `programs`, `media`: something here needs to know them.
pub fn shares(s: &Shared, programs: bool, media: bool) {
    PROGRAMS.store(s.see_program || programs, SeqCst);
    MEDIA.store(s.see_media || media, SeqCst);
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
    Sound { outputs: all(&["Speakers", "Headset", "Speakers (2- USB Audio Device with a Long Name)"]), inputs: all(&["Headset microphone", "Webcam"]), output: one("Speakers"), output_calls: one("Headset"), input: one("Webcam"), input_calls: one("Headset microphone") }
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
