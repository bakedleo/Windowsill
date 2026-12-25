//! The text fields: that of the assistant, and those for replies to notifications. Each is a text box of Windows inside the window, so that everything about typing
//! (marking, copying, other keyboards) is as everywhere. The window draws its frame.

use crate::app::panel;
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
    parent: HWND,
    /// The one of the assistant.
    main: bool,
    at: RECT,
    font: Option<Font>,
    color: u32,
    back: u32,
    brush: HBRUSH,
}

thread_local! {
    static FIELDS: RefCell<Vec<Field>> = const { RefCell::new(vec![]) };
}

fn hwnd() -> Option<HWND> {
    FIELDS.with(|f| f.borrow().iter().find(|f| f.main).map(|f| f.hwnd))
}

fn of(parent: HWND) -> Option<HWND> {
    FIELDS.with(|f| f.borrow().iter().find(|f| f.parent == parent).map(|f| f.hwnd))
}

/// Puts it into `parent`, or takes it away. Not while the panel is borrowed: Windows calls back.
pub fn place(parent: HWND, at: Option<RECT>, font: Font, color: u32, back: u32) {
    put(parent, at, font, color, back, None);
}

/// The same for the window of a notification.
pub fn place_in(parent: HWND, at: Option<RECT>, font: Font, color: u32, back: u32, hint: &str) {
    put(parent, at, font, color, back, Some(hint));
}

fn put(parent: HWND, at: Option<RECT>, font: Font, color: u32, back: u32, hint: Option<&str>) {
    let Some(r) = at else {
        if let Some(h) = of(parent) {
            unsafe {
                if GetFocus() == h {
                    let _ = SetFocus(parent);
                }
                let _ = ShowWindow(h, SW_HIDE);
            }
        }
        return;
    };
    let h = of(parent).unwrap_or_else(|| unsafe {
        let hinst = GetModuleHandleW(None).unwrap();
        let style = WS_CHILD | WINDOW_STYLE(ES_AUTOHSCROLL as u32);
        let h = CreateWindowExW(WINDOW_EX_STYLE(0), w!("EDIT"), PCWSTR::null(), style, 0, 0, 10, 10, parent, None, hinst, None).expect("text field");
        SendMessageW(h, EM_LIMITTEXT, WPARAM(2000), LPARAM(0));
        let words = wide(hint.unwrap_or("Ask or tell Home Assistant"));
        SendMessageW(h, EM_SETCUEBANNER, WPARAM(1), LPARAM(words.as_ptr() as isize));
        let _ = SetWindowSubclass(h, Some(proc_), 1, 0);
        FIELDS.with(|f| f.borrow_mut().push(Field { hwnd: h, parent, main: hint.is_none(), at: RECT::default(), font: None, color: 0, back: 0, brush: HBRUSH::default() }));
        h
    });
    let changed = FIELDS.with(|f| {
        let mut f = f.borrow_mut();
        let f = f.iter_mut().find(|f| f.hwnd == h)?;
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
    let Some((new_font, _)) = changed.filter(|n| !(n.1 && unsafe { IsWindowVisible(h) }.as_bool())) else {
        return;
    };

    unsafe {
        if let Some(f) = new_font {
            SendMessageW(h, WM_SETFONT, WPARAM(f.0 as usize), LPARAM(1));
        }
        let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        let _ = InvalidateRect(h, None, true);
        // (it came while its window has the keyboard: one can type at once)
        if GetFocus() == parent && hint.is_none() {
            let _ = SetFocus(h);
        }
    }
}

pub fn shown() -> bool {
    hwnd().is_some_and(|h| unsafe { IsWindowVisible(h) }.as_bool())
}

/// The window of `parent` goes away, and its field with it.
pub fn forget(parent: HWND) {
    FIELDS.with(|f| {
        f.borrow_mut().retain(|f| {
            if f.parent == parent {
                unsafe {
                    let _ = DeleteObject(f.brush);
                }
            }
            f.parent != parent
        })
    });
}

pub fn has_focus(parent: HWND) -> bool {
    of(parent).is_some_and(|h| unsafe { GetFocus() } == h)
}

pub fn focus_in(parent: HWND) {
    if let Some(h) = of(parent) {
        unsafe {
            let _ = SetFocus(h);
        }
    }
}

pub fn focus() {
    if let Some(h) = hwnd().filter(|_| shown()) {
        unsafe {
            let _ = SetFocus(h);
        }
    }
}

pub fn is_empty() -> bool {
    empty(hwnd())
}

pub fn is_empty_in(parent: HWND) -> bool {
    empty(of(parent))
}

fn empty(h: Option<HWND>) -> bool {
    h.is_none_or(|h| unsafe { GetWindowTextLengthW(h) } == 0)
}

/// What was typed; after that it is empty.
pub fn take() -> String {
    let typed = read(hwnd());
    set("");
    typed
}

pub fn take_from(parent: HWND) -> String {
    read(of(parent))
}

fn read(h: Option<HWND>) -> String {
    let Some(h) = h else {
        return String::new();
    };
    unsafe {
        let mut buf = vec![0u16; GetWindowTextLengthW(h) as usize + 1];
        let n = GetWindowTextW(h, &mut buf) as usize;
        String::from_utf16_lossy(&buf[..n])
    }
}

pub fn set(text: &str) {
    write(hwnd(), text);
}

pub fn set_in(parent: HWND, text: &str) {
    write(of(parent), text);
}

fn write(h: Option<HWND>, text: &str) {
    if let Some(h) = h {
        let w = wide(text);
        unsafe {
            let _ = SetWindowTextW(h, PCWSTR(w.as_ptr()));
        }
    }
}

/// WM_CTLCOLOREDIT: the colors, and the brush for what is behind the text.
pub fn colors(field: HWND, dc: HDC) -> LRESULT {
    FIELDS.with(|f| {
        f.borrow().iter().find(|f| f.hwnd == field).map_or(LRESULT(0), |f| unsafe {
            SetTextColor(dc, colorref(f.color));
            SetBkColor(dc, colorref(f.back));
            LRESULT(f.brush.0 as isize)
        })
    })
}

unsafe extern "system" fn proc_(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    // the keys that belong to the window: Tab, Enter, Escape, up and down, the page keys
    let panels = |key: usize| matches!(key, 0x09 | 0x0D | 0x1B | 0x21 | 0x22 | 0x26 | 0x28);
    let main = || hwnd() == Some(h);
    match msg {
        WM_KEYDOWN if panels(wp.0) || matches!(wp.0, 0x25 | 0x27) && main() && (is_empty() || panel::steers()) || wp.0 == 0x20 && main() && panel::steers() => {
            if let Ok(p) = GetParent(h) {
                SendMessageW(p, WM_KEYDOWN, wp, lp);
            }
            LRESULT(0)
        }
        // (Windows would beep; and Ctrl+Backspace would type a box where it does not take a word away)
        WM_CHAR if matches!(wp.0, 0x09 | 0x0D | 0x1B | 0x7F) => LRESULT(0),
        WM_CHAR if wp.0 == 0x20 && main() && panel::steers() => LRESULT(0),
        WM_MOUSEWHEEL => {
            if let Ok(p) = GetParent(h) {
                SendMessageW(p, msg, wp, lp);
            }
            LRESULT(0)
        }
        _ => DefSubclassProc(h, msg, wp, lp),
    }
}
