//! Shutting down, restarting, sleeping, and whether anybody is signed in.

use crate::machine::allow_shutdown;
use windows::core::{Error, HSTRING, PCWSTR, PWSTR};
use windows::Win32::System::Power::SetSuspendState;
use windows::Win32::System::RemoteDesktop::*;
use windows::Win32::System::Shutdown::*;
use windowsill::core::pc::PcAction;

/// Whether anybody is signed in, here or from another PC, also when the screen is locked. When Windows does not say:
/// yes, and a shutdown is announced.
fn signed_in() -> bool {
    unsafe {
        let (mut all, mut count) = (std::ptr::null_mut(), 0u32);
        if WTSEnumerateSessionsW(WTS_CURRENT_SERVER_HANDLE, 0, 1, &mut all, &mut count).is_err() {
            return true;
        }
        // (session 0 is the one of the services)
        let r = std::slice::from_raw_parts(all, count as usize).iter().filter(|s| s.SessionId != 0).any(|s| match user(s.SessionId) {
            Some(name) => !name.is_empty(),
            None => s.State == WTSActive || s.State == WTSDisconnected,
        });
        WTSFreeMemory(all as *mut _);
        r
    }
}

unsafe fn user(session: u32) -> Option<String> {
    let (mut data, mut len) = (PWSTR::null(), 0u32);
    WTSQuerySessionInformationW(WTS_CURRENT_SERVER_HANDLE, session, WTSUserName, &mut data, &mut len).ok()?;
    let name = data.to_string().ok();
    WTSFreeMemory(data.0 as *mut _);
    name
}

pub struct Power {
    /// For trying it out: only says what it would do.
    pub dry: bool,
}

fn words(e: Error) -> String {
    format!("Windows did not do it: {}", e.message())
}

impl Power {
    /// (WINDOWSILL_NOBODY: as if nobody was, for trying it out)
    pub fn signed_in(&self) -> bool {
        !(self.dry && std::env::var_os("WINDOWSILL_NOBODY").is_some()) && signed_in()
    }

    /// Shuts down or restarts in `seconds`. Windows itself shows a notice until then.
    pub fn end(&self, a: PcAction, seconds: u32, force: bool) -> Result<(), String> {
        if self.dry {
            log::info!("would do {a:?} in {seconds} s, force {force}");
            return Ok(());
        }
        let restart = a == PcAction::Restart;
        let text = HSTRING::from(format!("Home Assistant asked this PC to {}.", a.words().1));
        let reason = SHTDN_REASON_MAJOR_OTHER | SHTDN_REASON_MINOR_OTHER | SHTDN_REASON_FLAG_PLANNED;
        unsafe { allow_shutdown().and_then(|_| InitiateSystemShutdownExW(PCWSTR::null(), &text, seconds, force, restart, reason)).map_err(words) }
    }

    pub fn call_off(&self) -> Result<(), String> {
        if self.dry {
            log::info!("would call the shutdown off");
            return Ok(());
        }
        unsafe { allow_shutdown().and_then(|_| AbortSystemShutdownW(PCWSTR::null())).map_err(words) }
    }

    /// On a thread of its own: it comes back when the PC is awake again.
    pub fn sleep(&self, a: PcAction) {
        if self.dry {
            log::info!("would do {a:?}");
            return;
        }
        std::thread::spawn(move || unsafe {
            // (the last words to Home Assistant go out first)
            std::thread::sleep(std::time::Duration::from_secs(1));
            let r = allow_shutdown().and_then(|_| match SetSuspendState(a == PcAction::Hibernate, false, false).as_bool() {
                true => Ok(()),
                false => Err(Error::from_win32()),
            });
            if let Err(e) = r {
                log::warn!("{a:?} did not work: {e}");
            }
        });
    }
}
