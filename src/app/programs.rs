//! The program in front, and those that have a window. By name only, and asked only while the user shares it.
//! No window title is read, and nothing of a program but where its file is, as Task Manager does.

use std::collections::{BTreeSet, HashMap};
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM, TRUE};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWM_CLOAKED_SHELL};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Threading::{GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Default)]
pub struct Programs {
    /// Names by the path of the file: they do not change while it runs.
    names: HashMap<String, String>,
    /// What was last in the frames of apps from the Store.
    framed: HashMap<isize, String>,
}

/// The frame around apps from the Store; the app itself is a window in it.
const FRAME: &str = "applicationframehost.exe";

fn process(h: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    pid
}

fn path(pid: u32) -> Option<String> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let r = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(p);
        r.ok()?;
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}

/// What the file calls itself, as in Task Manager; else the name of the file.
pub fn name(path: &str) -> String {
    let stem = std::path::Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let told = || unsafe {
        let file = crate::app::sys::wide(path);
        let file = PCWSTR(file.as_ptr());
        let size = GetFileVersionInfoSizeW(file, None);
        let mut data = vec![0u8; size as usize];
        if size == 0 {
            return None;
        }
        GetFileVersionInfoW(file, 0, size, data.as_mut_ptr() as *mut _).ok()?;
        let (mut p, mut n) = (std::ptr::null_mut(), 0u32);
        if !VerQueryValueW(data.as_ptr() as *const _, w!("\\VarFileInfo\\Translation"), &mut p, &mut n).as_bool() || n < 4 {
            return None;
        }
        let lang = *(p as *const [u16; 2]);
        let key = crate::app::sys::wide(&format!("\\StringFileInfo\\{:04x}{:04x}\\FileDescription", lang[0], lang[1]));
        if !VerQueryValueW(data.as_ptr() as *const _, PCWSTR(key.as_ptr()), &mut p, &mut n).as_bool() || n == 0 {
            return None;
        }
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(p as *const u16, n as usize));
        Some(text.trim_matches(['\0', ' ']).chars().take(100).collect::<String>()).filter(|t| !t.is_empty())
    };
    told().unwrap_or(stem)
}

/// Whether it is a window that somebody works with: one that could be in the taskbar.
fn counts(h: HWND) -> bool {
    unsafe {
        let style = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        if !IsWindowVisible(h).as_bool() || style & WS_EX_TOOLWINDOW.0 != 0 && style & WS_EX_APPWINDOW.0 == 0 {
            return false;
        }
        if GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid()) && style & WS_EX_APPWINDOW.0 == 0 {
            return false;
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, 4);
        let mut class = [0u16; 32];
        let n = GetClassNameW(h, &mut class).max(0) as usize;
        let class = String::from_utf16_lossy(&class[..n]);
        // Hidden by Windows: it is on another virtual desktop. But apps from the Store leave such windows behind when they close.
        let there = cloaked == 0 || cloaked == DWM_CLOAKED_SHELL && !matches!(class.as_str(), "ApplicationFrameWindow" | "Windows.UI.Core.CoreWindow");
        there && !matches!(class.as_str(), "WorkerW" | "Progman" | "Shell_TrayWnd")
    }
}

impl Programs {
    fn of(&mut self, h: HWND) -> Option<String> {
        let mut pid = process(h);
        let mut file = path(pid)?;
        let frame = file.to_lowercase().ends_with(FRAME);
        if frame {
            // (a minimized one has none in it)
            let Ok(inner) = (unsafe { FindWindowExW(h, None, w!("Windows.UI.Core.CoreWindow"), None) }) else {
                return self.framed.get(&(h.0 as isize)).cloned();
            };
            pid = process(inner);
            file = path(pid)?;
        }
        if pid == unsafe { GetCurrentProcessId() } {
            return None;
        }
        let name = self.names.entry(file).or_insert_with_key(|f| name(f)).clone();
        if frame {
            self.framed.insert(h.0 as isize, name.clone());
        }
        Some(name)
    }

    pub fn look(&mut self) -> (Option<String>, Vec<String>) {
        unsafe extern "system" fn each(h: HWND, all: LPARAM) -> BOOL {
            if counts(h) {
                (*(all.0 as *mut Vec<HWND>)).push(h);
            }
            TRUE
        }
        let mut windows: Vec<HWND> = vec![];
        let front = unsafe {
            let _ = EnumWindows(Some(each), LPARAM(&mut windows as *mut _ as isize));
            GetForegroundWindow()
        };
        self.framed.retain(|h, _| windows.iter().any(|w| w.0 as isize == *h));
        let all: BTreeSet<String> = windows.iter().filter_map(|h| self.of(*h)).collect();
        let front = windows.contains(&front).then(|| self.of(front)).flatten();
        (front, all.into_iter().take(100).collect())
    }
}
