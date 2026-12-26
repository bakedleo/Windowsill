//! Turning the service on and off. That needs an administrator, and Windows asks for that. The service lies in
//! Program Files, where nobody else can change it, and only gets there with the signature of a release.

use crate::pipe::Rights;
use crate::scm::{self, sid_text, status_of, Sc};
use anyhow::{bail, ensure, Context, Result};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Security::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Services::*;
use windows::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONWARNING, MB_OK, SW_HIDE};
use windowsill::core::service::*;
use windowsill::core::update;

const TITLE: &str = "Windowsill Background Service";
const ABOUT: &str =
    "Tells Home Assistant how this PC is doing, and shuts it down when Home Assistant asks, also while nobody is signed in. Set up in Windowsill under Settings > This PC.";

fn text(p: &Path) -> HSTRING {
    HSTRING::from_wide(&p.as_os_str().encode_wide().collect::<Vec<_>>()).unwrap_or_default()
}

/// Its folder in Program Files. (Windows is asked, not the environment, which the caller could have changed.)
fn folder() -> Result<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, None)?;
        let s = p.to_string();
        CoTaskMemFree(Some(p.0 as *const _));
        Ok(PathBuf::from(s?).join(FOLDER))
    }
}

/// The id that Windows gives the service.
pub fn service_sid() -> windows::core::Result<String> {
    unsafe {
        // (of u64: it needs that alignment)
        let (mut sid, mut domain) = ([0u64; 16], [0u16; 256]);
        let (mut len, mut domain_len, mut kind) = (std::mem::size_of_val(&sid) as u32, domain.len() as u32, SID_NAME_USE::default());
        let id = PSID(sid.as_mut_ptr() as *mut _);
        LookupAccountNameW(PCWSTR::null(), &HSTRING::from(format!(r"NT SERVICE\{NAME}")), id, &mut len, PWSTR(domain.as_mut_ptr()), &mut domain_len, &mut kind)?;
        sid_text(id)
    }
}

// ---------------------------------------------------------------- asking for approval

/// Only where there is something to do, and never with the service of another account.
pub fn turn(on: bool, window: isize) -> i32 {
    let me = match scm::user() {
        Ok(me) => me,
        Err(e) => return e.code().0,
    };
    match scm::installed() {
        Some(i) if i.owner != me => OTHER_OWNER,
        Some(i) if on && i.version >= VERSION && scm::process().is_some() => DONE,
        None if !on => DONE,
        _ => ask_for(&if on { format!("install {me}") } else { "uninstall".into() }, window),
    }
}

/// Starts this program again as an administrator, and waits for it. Returns how it ended.
fn ask_for(order: &str, window: isize) -> i32 {
    let run = || -> windows::core::Result<i32> {
        unsafe {
            let (exe, order) = (text(&std::env::current_exe()?), HSTRING::from(order));
            let mut s = SHELLEXECUTEINFOW {
                cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
                fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
                hwnd: HWND(window as *mut _),
                lpVerb: w!("runas"),
                lpFile: PCWSTR(exe.as_ptr()),
                lpParameters: PCWSTR(order.as_ptr()),
                nShow: SW_HIDE.0,
                ..Default::default()
            };
            ShellExecuteExW(&mut s)?;
            WaitForSingleObject(s.hProcess, INFINITE);
            let mut code = 0u32;
            let r = GetExitCodeProcess(s.hProcess, &mut code);
            let _ = CloseHandle(s.hProcess);
            r.map(|_| code as i32)
        }
    };
    match run() {
        Ok(code) => code,
        Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => REFUSED,
        Err(e) => e.code().0,
    }
}

/// From the installed apps in Windows' settings.
pub fn remove() -> i32 {
    let code = ask_for("uninstall", 0);
    if code != DONE && code != REFUSED {
        let words = HSTRING::from(format!("The Windowsill Background Service could not be removed. {}.", explain(code)));
        unsafe { MessageBoxW(None, &words, &HSTRING::from(TITLE), MB_OK | MB_ICONWARNING) };
    }
    code
}

// ---------------------------------------------------------------- as an administrator

fn is_admin() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut t = TOKEN_ELEVATION::default();
        let r = GetTokenInformation(token, TokenElevation, Some(&mut t as *mut _ as *mut _), std::mem::size_of::<TOKEN_ELEVATION>() as u32, &mut 0);
        let _ = CloseHandle(token);
        r.is_ok() && t.TokenIsElevated != 0
    }
}

/// How an error leaves the program: Windows' own number, or 1.
fn code_of(e: anyhow::Error) -> i32 {
    if let Some(w) = e.downcast_ref::<windows::core::Error>() {
        return w.code().0;
    }
    e.downcast_ref::<std::io::Error>().and_then(|e| e.raw_os_error()).filter(|c| *c != 0).unwrap_or(1)
}

pub fn install(owner: &str) -> i32 {
    if !is_admin() || !is_sid(owner) {
        return ERROR_ACCESS_DENIED.0 as i32;
    }
    if let Some(i) = scm::installed() {
        if i.owner != owner {
            return OTHER_OWNER;
        }
        // (an old one is not put in place of a newer one)
        if i.version > VERSION {
            return if scm::process().is_some() || start().is_ok() { DONE } else { DID_NOT_START };
        }
    }
    let Ok(exe) = genuine() else { return NOT_GENUINE };
    match put(&exe, owner) {
        Ok(()) if start().is_ok() => DONE,
        Ok(()) => DID_NOT_START,
        Err(e) => code_of(e),
    }
}

/// This program, read once and checked: these very bytes are what is installed.
fn genuine() -> Result<Vec<u8>> {
    let path = std::env::current_exe()?;
    let exe = std::fs::read(&path)?;
    // (one that was just built has no signature)
    if !cfg!(debug_assertions) {
        let signature = std::fs::read_to_string(path.with_extension("exe.minisig"))?;
        let version = update::parse_version(windowsill::VERSION).context("version")?;
        update::verify_signed(&exe, &signature, update::RELEASE_PUBLIC_KEY, &version)?;
    }
    Ok(exe)
}

unsafe fn open(rights: u32) -> windows::core::Result<Sc> {
    let all = Sc(OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT)?);
    Ok(Sc(OpenServiceW(all.0, &HSTRING::from(NAME), rights)?))
}

/// Stops it if it is there.
unsafe fn stop() -> Result<()> {
    let s = match open(SERVICE_STOP | SERVICE_QUERY_STATUS) {
        Err(e) if e.code() == ERROR_SERVICE_DOES_NOT_EXIST.to_hresult() => return Ok(()),
        s => s?,
    };
    let _ = ControlService(s.0, SERVICE_CONTROL_STOP, &mut SERVICE_STATUS::default());
    let until = Instant::now() + Duration::from_secs(15);
    while status_of(&s)?.dwCurrentState != SERVICE_STOPPED {
        ensure!(Instant::now() < until, "it does not stop");
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

/// Its program ends a moment after the service has stopped, and its files are in use until then. (Windows does not
/// let an administrator wait for that program itself.)
fn once_free(what: impl Fn() -> std::io::Result<()>) -> std::io::Result<()> {
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        match what() {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound && Instant::now() < until => std::thread::sleep(Duration::from_millis(100)),
            r => return r,
        }
    }
}

fn put(exe: &[u8], owner: &str) -> Result<()> {
    let folder = folder()?;
    let place = folder.join(EXE);
    unsafe { stop()? };
    // (made in Program Files, it gets the rights from there: everybody reads, administrators write)
    std::fs::create_dir_all(&folder)?;
    let new = folder.join(EXE).with_extension("new");
    std::fs::write(&new, exe)?;
    once_free(|| std::fs::rename(&new, &place))?;
    unsafe {
        let all = Sc(OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT | SC_MANAGER_CREATE_SERVICE)?);
        let (name, title) = (HSTRING::from(NAME), HSTRING::from(TITLE));
        let command = HSTRING::from(format!("\"{}\" run", place.display()));
        let account = w!(r"NT AUTHORITY\LocalService");
        let s = match OpenServiceW(all.0, &name, SERVICE_ALL_ACCESS) {
            Ok(s) => {
                let s = Sc(s);
                ChangeServiceConfigW(s.0, SERVICE_WIN32_OWN_PROCESS, SERVICE_AUTO_START, SERVICE_ERROR_NORMAL, &command, None, None, None, account, None, &title)?;
                s
            }
            Err(e) if e.code() == ERROR_SERVICE_DOES_NOT_EXIST.to_hresult() => Sc(CreateServiceW(
                all.0,
                &name,
                &title,
                SERVICE_ALL_ACCESS,
                SERVICE_WIN32_OWN_PROCESS,
                SERVICE_AUTO_START,
                SERVICE_ERROR_NORMAL,
                &command,
                None,
                None,
                None,
                account,
                None,
            )?),
            Err(e) => return Err(e.into()),
        };
        let set = |what, info: *const core::ffi::c_void| ChangeServiceConfig2W(s.0, what, Some(info));
        let mut about: Vec<u16> = ABOUT.encode_utf16().chain([0]).collect();
        set(SERVICE_CONFIG_DESCRIPTION, &SERVICE_DESCRIPTIONW { lpDescription: PWSTR(about.as_mut_ptr()) } as *const _ as *const _)?;
        // an id of its own, for the rights to its folder and its pipe
        set(SERVICE_CONFIG_SERVICE_SID_INFO, &SERVICE_SID_INFO { dwServiceSidType: SERVICE_SID_TYPE_UNRESTRICTED } as *const _ as *const _)?;
        // and none of what the account may do but this
        let mut may: Vec<u16> = "SeShutdownPrivilege\0SeChangeNotifyPrivilege\0\0".encode_utf16().collect();
        set(SERVICE_CONFIG_REQUIRED_PRIVILEGES_INFO, &SERVICE_REQUIRED_PRIVILEGES_INFOW { pmszRequiredPrivileges: PWSTR(may.as_mut_ptr()) } as *const _ as *const _)?;
        let mut again = [5_000, 60_000, 600_000].map(|ms| SC_ACTION { Type: SC_ACTION_RESTART, Delay: ms });
        let failed = SERVICE_FAILURE_ACTIONSW { dwResetPeriod: 86_400, cActions: again.len() as u32, lpsaActions: again.as_mut_ptr(), ..Default::default() };
        set(SERVICE_CONFIG_FAILURE_ACTIONS, &failed as *const _ as *const _)?;
        set(SERVICE_CONFIG_FAILURE_ACTIONS_FLAG, &SERVICE_FAILURE_ACTIONS_FLAG { fFailureActionsOnNonCrashFailures: TRUE } as *const _ as *const _)?;
    }
    // (only now, with the service there, its id has a meaning)
    let rights = Rights::new(&format!("D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1301bf;;;{})", service_sid()?))?;
    let data = text(&folder.join("data"));
    unsafe {
        match CreateDirectoryW(&data, Some(&rights.attributes())) {
            Err(e) if e.code() == ERROR_ALREADY_EXISTS.to_hresult() => {
                SetFileSecurityW(&data, DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION, rights.raw()).ok()?
            }
            r => r?,
        }
    }
    entry(&place, owner, exe.len() as u32 / 1024)?;
    // (an earlier version may have had another name)
    for old in std::fs::read_dir(&folder)?.flatten().map(|e| e.path()).filter(|p| p.is_file() && *p != place) {
        if once_free(|| std::fs::remove_file(&old)).is_err() {
            unsafe {
                let _ = MoveFileExW(&text(&old), PCWSTR::null(), MOVEFILE_DELAY_UNTIL_REBOOT);
            }
        }
    }
    Ok(())
}

/// Among the installed apps.
fn entry(exe: &Path, owner: &str, kb: u32) -> Result<()> {
    unsafe {
        let mut key = HKEY::default();
        RegCreateKeyExW(HKEY_LOCAL_MACHINE, &HSTRING::from(ENTRY), 0, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut key, None).ok()?;
        let put = |name: &str, kind, data: &[u8]| RegSetValueExW(key, &HSTRING::from(name), 0, kind, Some(data)).ok();
        let exe = exe.display().to_string();
        let remove = format!("\"{exe}\" remove");
        let version = VERSION.to_string();
        let words = [("DisplayName", TITLE), ("DisplayVersion", &version), ("Publisher", "Zehner Software"), ("DisplayIcon", &exe), ("UninstallString", &remove), ("Owner", owner)];
        let mut r = Ok(());
        for (name, value) in words {
            let wide: Vec<u8> = value.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
            r = r.and_then(|_| put(name, REG_SZ, &wide));
        }
        for (name, value) in [("ServiceVersion", VERSION), ("EstimatedSize", kb), ("NoModify", 1), ("NoRepair", 1)] {
            r = r.and_then(|_| put(name, REG_DWORD, &value.to_le_bytes()));
        }
        let _ = RegCloseKey(key);
        Ok(r?)
    }
}

fn start() -> Result<()> {
    unsafe {
        let s = open(SERVICE_START | SERVICE_QUERY_STATUS)?;
        StartServiceW(s.0, None)?;
        let until = Instant::now() + Duration::from_secs(20);
        while Instant::now() < until {
            match status_of(&s)?.dwCurrentState {
                SERVICE_RUNNING => return Ok(()),
                SERVICE_STOPPED => bail!("it stopped"),
                _ => std::thread::sleep(Duration::from_millis(200)),
            }
        }
        bail!("it takes too long")
    }
}

pub fn uninstall() -> i32 {
    if !is_admin() {
        return ERROR_ACCESS_DENIED.0 as i32;
    }
    take_away().map_or_else(code_of, |_| DONE)
}

fn take_away() -> Result<()> {
    unsafe {
        stop()?;
        match open(DELETE.0) {
            Err(e) if e.code() == ERROR_SERVICE_DOES_NOT_EXIST.to_hresult() => {}
            s => DeleteService(s?.0)?,
        }
    }
    let folder = folder()?;
    // This program may be the very one that goes. While it runs Windows only lets it be moved: out of the way, and
    // gone with the next start of the PC.
    let me = std::env::current_exe()?;
    if me.parent() == Some(&folder) {
        let mut buf = [0u16; 260];
        let n = unsafe { GetSystemWindowsDirectoryW(Some(&mut buf)) } as usize;
        let away = PathBuf::from(String::from_utf16_lossy(&buf[..n])).join("Temp").join(format!("{NAME}-{}.exe", std::process::id()));
        once_free(|| std::fs::rename(&me, &away))?;
        unsafe {
            let _ = MoveFileExW(&text(&away), PCWSTR::null(), MOVEFILE_DELAY_UNTIL_REBOOT);
        }
    }
    if folder.exists() {
        once_free(|| std::fs::remove_dir_all(&folder))?;
    }
    unsafe { RegDeleteKeyW(HKEY_LOCAL_MACHINE, &HSTRING::from(ENTRY)) }.ok()?;
    Ok(())
}
