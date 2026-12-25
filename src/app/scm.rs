//! What Windows knows about the background service, for the app and the service itself (src/service).

use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Services::*;
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windowsill::core::service::{ENTRY, NAME};

/// From its entry among the installed apps, which only administrators can write.
#[derive(Debug, Clone, PartialEq)]
pub struct Installed {
    pub version: u32,
    /// The id of the user who turned it on.
    pub owner: String,
    pub exe: std::path::PathBuf,
}

pub fn installed() -> Option<Installed> {
    let (version, owner, exe) = (number("ServiceVersion")?, text("Owner")?, text("DisplayIcon")?);
    Some(Installed { version, owner, exe: exe.into() })
}

fn text(name: &str) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut len = std::mem::size_of_val(&buf) as u32;
    let (path, name) = (HSTRING::from(ENTRY), HSTRING::from(name));
    unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, &path, &name, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut len)) }.ok().ok()?;
    Some(String::from_utf16_lossy(&buf[..(len as usize / 2).saturating_sub(1)]))
}

fn number(name: &str) -> Option<u32> {
    let (mut v, mut len) = (0u32, 4u32);
    let (path, name) = (HSTRING::from(ENTRY), HSTRING::from(name));
    unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, &path, &name, RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as *mut _), Some(&mut len)) }.ok().ok()?;
    Some(v)
}

/// A handle that is closed again.
pub struct Sc(pub SC_HANDLE);

impl Drop for Sc {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseServiceHandle(self.0);
        }
    }
}

pub unsafe fn status_of(service: &Sc) -> windows::core::Result<SERVICE_STATUS_PROCESS> {
    let mut s = SERVICE_STATUS_PROCESS::default();
    let size = std::mem::size_of::<SERVICE_STATUS_PROCESS>();
    QueryServiceStatusEx(service.0, SC_STATUS_PROCESS_INFO, Some(std::slice::from_raw_parts_mut(&mut s as *mut _ as *mut u8, size)), &mut 0)?;
    Ok(s)
}

/// The number of its process. None: it does not run.
pub fn process() -> Option<u32> {
    unsafe {
        let all = Sc(OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT).ok()?);
        let one = Sc(OpenServiceW(all.0, &HSTRING::from(NAME), SERVICE_QUERY_STATUS).ok()?);
        let s = status_of(&one).ok()?;
        (s.dwCurrentState == SERVICE_RUNNING).then_some(s.dwProcessId)
    }
}

/// The id of whoever runs this program.
pub fn user() -> windows::core::Result<String> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        // (of u64: it needs that alignment)
        let mut buf = [0u64; 32];
        let r = GetTokenInformation(token, TokenUser, Some(buf.as_mut_ptr() as *mut _), std::mem::size_of_val(&buf) as u32, &mut 0);
        let _ = CloseHandle(token);
        r?;
        sid_text((*(buf.as_ptr() as *const TOKEN_USER)).User.Sid)
    }
}

pub unsafe fn sid_text(sid: PSID) -> windows::core::Result<String> {
    let mut p = PWSTR::null();
    ConvertSidToStringSidW(sid, &mut p)?;
    let s = p.to_string().unwrap_or_default();
    let _ = LocalFree(HLOCAL(p.0 as _));
    Ok(s)
}
