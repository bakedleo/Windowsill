//! The text field of the assistant: a text box of Windows inside the panel, so that everything about typing
//! (marking, copying, other keyboards) is as everywhere. The panel draws its frame.

use crate::app::sys::wide;
use crate::app::text::{self, colorref, Font};
use std::cell::RefCell;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

const EM_SETCUEBANNER: u32 = 0x1501;
const EM_LIMITTEXT: u32 = 0x00C5;

struct Field {
    hwnd: HWND,
    at: RECT,
    font: Option<Font>,
    color: u32,
    back: u32,
    brush: HBRUSH,
}

thread_local! {
    static FIELD: RefCell<Option<Field>> = const { RefCell::new(None) };
}

fn hwnd() -> Option<HWND> {
    FIELD.with(|f| f.borrow().as_ref().map(|f| f.hwnd))
}

/// Puts it into `parent`, or takes it away. Not while the panel is borrowed: Windows calls back.
pub fn place(parent: HWND, at: Option<RECT>, font: Font, color: u32, back: u32) {
    let Some(r) = at else {
        if let Some(h) = hwnd() {
            unsafe {
                if GetFocus() == h {
                    let _ = SetFocus(parent);
                }
                let _ = ShowWindow(h, SW_HIDE);
            }
        }
        return;
    };
    let h = hwnd().unwrap_or_else(|| unsafe {
        let hinst = GetModuleHandleW(None).unwrap();
        let style = WS_CHILD | WINDOW_STYLE(ES_AUTOHSCROLL as u32);
        let h = CreateWindowExW(WINDOW_EX_STYLE(0), w!("EDIT"), PCWSTR::null(), style, 0, 0, 10, 10, parent, None, hinst, None).expect("text field");
        SendMessageW(h, EM_LIMITTEXT, WPARAM(2000), LPARAM(0));
        let hint = wide("Ask or tell Home Assistant");
        SendMessageW(h, EM_SETCUEBANNER, WPARAM(1), LPARAM(hint.as_ptr() as isize));
        let _ = SetWindowSubclass(h, Some(proc_), 1, 0);
        FIELD.with(|f| *f.borrow_mut() = Some(Field { hwnd: h, at: RECT::default(), font: None, color: 0, back: 0, brush: HBRUSH::default() }));
        h
    });
    let changed = FIELD.with(|f| {
        let mut f = f.borrow_mut();
        let f = f.as_mut()?;
        let same = (f.at, f.color, f.back, f.font) == (r, color, back, Some(font));
        f.at = r;
        if f.back != back || f.brush.is_invalid() {
            unsafe {
                let _ = DeleteObject(f.brush);
                f.brush = CreateSolidBrush(colorref(back));
            }
        }
        (f.color, f.back) = (color, back);
        Some(((f.font.replace(font) != Some(font)).then(|| text::handle(font)), same))
    });
    let Some((new_font, _)) = changed.filter(|n| !(n.1 && shown())) else {
        return;
    };

    unsafe {
        if let Some(f) = new_font {
            SendMessageW(h, WM_SETFONT, WPARAM(f.0 as usize), LPARAM(1));
        }
        let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        let _ = InvalidateRect(h, None, true);
    }
}

pub fn shown() -> bool {
    hwnd().is_some_and(|h| unsafe { IsWindowVisible(h) }.as_bool())
}

pub fn focus() {
    if let Some(h) = hwnd().filter(|_| shown()) {
        unsafe {
            let _ = SetFocus(h);
        }
    }
}

pub fn is_empty() -> bool {
    hwnd().is_none_or(|h| unsafe { GetWindowTextLengthW(h) } == 0)
}

/// What was typed; after that it is empty.
pub fn take() -> String {
    let Some(h) = hwnd() else {
        return String::new();
    };
    unsafe {
        let mut buf = vec![0u16; GetWindowTextLengthW(h) as usize + 1];
        let n = GetWindowTextW(h, &mut buf) as usize;
        set("");
        String::from_utf16_lossy(&buf[..n])
    }
}

pub fn set(text: &str) {
    if let Some(h) = hwnd() {
        let w = wide(text);
        unsafe {
            let _ = SetWindowTextW(h, PCWSTR(w.as_ptr()));
        }
    }
}

/// WM_CTLCOLOREDIT: the colors, and the brush for what is behind the text.
pub fn colors(dc: HDC) -> LRESULT {
    FIELD.with(|f| {
        f.borrow().as_ref().map_or(LRESULT(0), |f| unsafe {
            SetTextColor(dc, colorref(f.color));
            SetBkColor(dc, colorref(f.back));
            LRESULT(f.brush.0 as isize)
        })
    })
}

unsafe extern "system" fn proc_(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    // the keys that belong to the panel: Tab, Enter, Escape, up and down, the page keys
    let panels = |key: usize| matches!(key, 0x09 | 0x0D | 0x1B | 0x21 | 0x22 | 0x26 | 0x28);
    match msg {
        WM_KEYDOWN if panels(wp.0) => {
            if let Ok(p) = GetParent(h) {
                SendMessageW(p, WM_KEYDOWN, wp, lp);
            }
            LRESULT(0)
        }
        // (Windows would beep; and Ctrl+Backspace would type a box where it does not take a word away)
        WM_CHAR if matches!(wp.0, 0x09 | 0x0D | 0x1B | 0x7F) => LRESULT(0),
        WM_MOUSEWHEEL => {
            if let Ok(p) = GetParent(h) {
                SendMessageW(p, msg, wp, lp);
            }
            LRESULT(0)
        }
        _ => DefSubclassProc(h, msg, wp, lp),
    }
}
