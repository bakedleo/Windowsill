//! The window properties and the message through which apps share one popup stack
//! (docs/popup-stack.md of Porchlight). What they mean is worked out in `core::stack`.

use std::sync::OnceLock;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::WindowsAndMessaging::*;
use windowsill::core::stack::{valid, Values, VERSION};

const P_VERSION: PCWSTR = w!("PopupStack.Version");
const P_ORDER: PCWSTR = w!("PopupStack.Order");
const P_CORNER: PCWSTR = w!("PopupStack.Corner");
const P_MONITOR: PCWSTR = w!("PopupStack.Monitor");
const P_SIZE: PCWSTR = w!("PopupStack.Size");

/// "PopupStack.Changed": look at the stack again.
pub fn changed_message() -> u32 {
    static ID: OnceLock<u32> = OnceLock::new();
    *ID.get_or_init(|| unsafe { RegisterWindowMessageW(w!("PopupStack.Changed")) })
}

pub fn tick() -> u64 {
    unsafe { GetTickCount64() }
}

unsafe fn get(h: HWND, name: PCWSTR) -> u64 {
    GetPropW(h, name).0 as usize as u64
}

unsafe fn set(h: HWND, name: PCWSTR, value: u64) {
    if let Err(e) = SetPropW(h, name, HANDLE(value as usize as *mut _)) {
        log::warn!("shared stack: {e}");
    }
}

/// Puts the window in the shared stack, or changes its values there. The version is away
/// meanwhile, so nobody reads half of them.
pub fn publish(h: HWND, v: &Values) {
    unsafe {
        let _ = RemovePropW(h, P_VERSION);
        set(h, P_ORDER, v.order);
        set(h, P_CORNER, v.corner);
        set(h, P_MONITOR, v.monitor);
        set(h, P_SIZE, v.size);
        set(h, P_VERSION, VERSION);
    }
}

/// Takes the window out of the shared stack.
pub fn unpublish(h: HWND) {
    unsafe {
        for p in [P_VERSION, P_ORDER, P_CORNER, P_MONITOR, P_SIZE] {
            let _ = RemovePropW(h, p);
        }
    }
}

fn each_visible_window(mut f: impl FnMut(HWND)) {
    unsafe extern "system" fn cb(h: HWND, data: LPARAM) -> BOOL {
        let f = &mut *(data.0 as *mut &mut dyn FnMut(HWND));
        if IsWindowVisible(h).as_bool() {
            f(h);
        }
        true.into()
    }
    let mut f: &mut dyn FnMut(HWND) = &mut f;
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut f as *mut _ as isize));
    }
}

/// The stacked windows of other apps, in every stack. `monitors`: see `valid`.
pub fn others(monitors: &[u64]) -> Vec<(u64, Values)> {
    let mut out = vec![];
    let me = unsafe { GetCurrentProcessId() };
    each_visible_window(|h| unsafe {
        let version = get(h, P_VERSION);
        if version == 0 {
            return;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == me {
            return;
        }
        let v = Values { order: get(h, P_ORDER), corner: get(h, P_CORNER), monitor: get(h, P_MONITOR), size: get(h, P_SIZE) };
        if let Some(v) = valid(version, v, monitors) {
            out.push((h.0 as usize as u64, v));
        }
    });
    out
}

/// Tells every stacked window, of any app, that published values changed.
pub fn tell_all() {
    each_visible_window(|h| unsafe {
        if get(h, P_VERSION) != 0 {
            let _ = PostMessageW(h, changed_message(), WPARAM(0), LPARAM(0));
        }
    });
}
