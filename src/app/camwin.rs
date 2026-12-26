//! The window of a camera, as Porchlight has it: just the video, with buttons that float over it while the mouse
//! moves. It takes part in the stack of the notifications (see `notes`), which keeps it, too.

use crate::app::gdi::{fill, Buffer};
use crate::app::notes::{self, Do, Note};
use crate::app::paint::G;
use crate::app::pictures::{Art, Seen};
use crate::app::sys::{self, mono_ms, wide};
use crate::app::text::{self, measure, Align, Font};
use crate::app::tray::{self, MenuItem};
use crate::app::ui_queue::{post, push, Cmd};
use crate::app::{slotmark, theme};
use anyhow::{Context, Result};
use std::path::PathBuf;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, ReleaseCapture, SetCapture, VK_CONTROL};
use windows::Win32::UI::WindowsAndMessaging::*;
use windowsill::core::camwin::{fit_by_priority, keep_aspect, snap, Edge, Zoom};
use windowsill::core::place::Rect;

/// Its usual width, unscaled. One that is higher than wide is narrower.
const WIDTH: f32 = 480.0;
const NARROW: f32 = 298.0;
const LEAST: f32 = 200.0;
/// The buttons go this long after the mouse stopped.
const IDLE_MS: u64 = 2600;
/// So long a new picture may take, for a snapshot.
const SNAP_MS: u64 = 4000;
const TOAST_MS: u64 = 2500;
const HOVER_TIMER: usize = 2;
const CLASS: &str = "WindowsillCamera";
/// Windows' symbols, the ones that Porchlight has on its buttons.
mod sign {
    pub const CLOSE: &str = "\u{E8BB}";
    pub const PIN: &str = "\u{E718}";
    pub const SOUND: &str = "\u{E767}";
    pub const MUTE: &str = "\u{E74F}";
    pub const CAMERA: &str = "\u{E722}";
    pub const FULL: &str = "\u{E740}";
    pub const WINDOW: &str = "\u{E73F}";
    pub const BACK: &str = "\u{E90E}";
    /// (it has none for a light)
    pub const LAMP: &str = "\u{EA80}";
}
const RED: u32 = 0xdc2626;
const WHITE: u32 = 0xffffff;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Btn {
    Close,
    Back,
    Unzoom,
    Snapshot,
    /// (`App::camera_sound`)
    Mute,
    Lamp,
    OnTop,
    Full,
    /// Only in the menu.
    Folder,
}

pub struct View {
    /// In the stack, or where it was dragged to; not in full screen.
    pub size: (i32, i32),
    /// The user made it that large.
    pub resized: bool,
    pub on_top: bool,
    pub full: bool,
    zoom: Zoom,
    toast: Option<(String, u64)>,
    /// Since when it waits for a picture to save.
    snapping: Option<u64>,
    hot: Option<Btn>,
    pressed: Option<Btn>,
    /// The mouse is down on the picture: where that was, and where it was last.
    held: Option<(POINT, POINT)>,
    /// An edge is being pulled.
    pulled: bool,
    controls: bool,
    cursor: POINT,
    moved: u64,
    inside: u64,
    hits: Vec<(Btn, RECT)>,
}

impl View {
    pub fn new() -> View {
        View {
            size: (0, 0),
            resized: false,
            on_top: true,
            full: false,
            zoom: Zoom::default(),
            toast: None,
            snapping: None,
            hot: None,
            pressed: None,
            held: None,
            pulled: false,
            controls: false,
            cursor: POINT::default(),
            moved: 0,
            inside: 0,
            hits: vec![],
        }
    }

    fn hit(&self, x: i32, y: i32) -> Option<Btn> {
        self.hits.iter().rev().find(|(_, r)| x >= r.left && x < r.right && y >= r.top && y < r.bottom).map(|h| h.0)
    }
}

/// How large it is in the stack, for a picture of this shape.
pub fn usual(shape: f32, s: f32) -> (i32, i32) {
    let w = if shape < 1.0 { NARROW } else { WIDTH } * s;
    (w.round() as i32, (w / shape).round() as i32)
}

/// Width by height of what it shows.
pub(super) fn shape(n: &Note) -> f32 {
    n.card.live.map_or(16.0 / 9.0, |l| l.0 as f32 / 1000.0).clamp(0.3, 4.0)
}

pub fn window(title: &str) -> HWND {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap();
        let (c, t) = (wide(CLASS), wide(title));
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(proc_),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: PCWSTR(c.as_ptr()),
            ..Default::default()
        };
        RegisterClassExW(&wc);
        // (with a frame, so that Windows resizes it at its edges; WM_NCCALCSIZE takes the frame away)
        let style = WS_POPUP | WS_THICKFRAME | WS_SYSMENU;
        let h = CreateWindowExW(WS_EX_APPWINDOW | WS_EX_TOPMOST, PCWSTR(c.as_ptr()), PCWSTR(t.as_ptr()), style, 0, 0, 10, 10, None, None, hinst, None).expect("camera window");
        corners(h, true);
        tray::set_window_icon(h);
        SetTimer(h, HOVER_TIMER, 80, None);
        h
    }
}

fn corners(h: HWND, round: bool) {
    let c = if round { DWMWCP_ROUND } else { DWMWCP_DONOTROUND };
    unsafe {
        let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &c as *const _ as *const _, 4);
    }
}

// ---------------------------------------------------------------- how it looks

/// How the buttons over the video look.
struct Chrome {
    face: (u32, f32),
    hot: (u32, f32),
    pressed: u32,
    ink: u32,
    accent: (u32, u32),
}

fn chrome() -> Chrome {
    let p = theme::palette();
    if p.dark {
        Chrome { face: (p.bg, 0.55), hot: (p.hover, 0.9), pressed: p.line, ink: WHITE, accent: (p.accent, p.on_accent) }
    } else {
        Chrome { face: (p.card, 0.88), hot: (p.hover, 1.0), pressed: p.pressed, ink: p.text, accent: (p.accent, p.on_accent) }
    }
}

/// Of this height, as Porchlight counts it: with the room above and below the letters.
fn letters(px: f32, weight: u16) -> Font {
    Font { px: px.round().max(6.0) as i32, weight, mono: false }
}

fn alpha(v: f32) -> u8 {
    (v * 255.0).round() as u8
}

fn paint(n: &mut Note, dc: HDC, w: i32, h: i32) {
    let s = n.sheet.s;
    let px = |v: f32| (v * s).round() as i32;
    let shape = shape(n) as f64;
    let live = n.card.live.is_some_and(|l| l.1);
    let lamp = !n.card.buttons.is_empty();
    let (lit, loud, title, out) = (n.card.icon == "lightbulb-on", n.card.loud, n.card.title.clone(), n.out);
    let waits = if n.card.text.is_empty() { "Waiting for the picture".to_string() } else { n.card.text.clone() };
    let art = n.card.picture.clone();
    let Some(v) = &mut n.cam else { return };
    fill(dc, RECT { left: 0, top: 0, right: w, bottom: h }, COLORREF(0));
    if let Some(a) = &art {
        picture(dc, a, v.zoom, (w, h), shape);
    }
    let g = G::new(dc);
    let c = chrome();
    let (pad, side, gap) = (px(10.0), px(34.0).max(22), px(6.0));
    let zoomed = v.zoom.is_zoomed();
    v.hits.clear();
    let rect = |l: i32, t: i32, r: i32, b: i32| RECT { left: l, top: t, right: r, bottom: b };
    let button = |v: &mut View, b: Btn, x: i32, y: i32, sign: &str, on: bool| {
        let ((face, a), ink) = match () {
            _ if on => ((c.accent.0, if v.hot == Some(b) { 1.0 } else { 0.92 }), c.accent.1),
            _ if v.pressed == Some(b) => ((c.pressed, 1.0), c.ink),
            _ if v.hot == Some(b) => (c.hot, c.ink),
            _ => (c.face, c.ink),
        };
        g.round_rect(x, y, side, side, side as f32 / 2.0, face, alpha(a));
        let r = rect(x, y, x + side, y + side);
        if b == Btn::Unzoom {
            text::over(&g, r, sign, letters(side as f32 * 0.44, 700), ink, Align::Center, false);
        } else {
            text::symbol(&g, r, sign, (side as f32 * 0.5).round() as i32, ink);
        }
        v.hits.push((b, r));
    };
    if v.controls {
        g.shade(0, 0, w, px(78.0), 0.6, 0.0);
        g.shade(0, h - px(96.0), w, px(96.0), 0.0, 0.7);
        button(v, Btn::Close, w - pad - side, pad, sign::CLOSE, false);
    }
    if v.controls || zoomed {
        let f = letters(16.0 * s, 600);
        let end = if v.controls { w - pad - side - gap } else { w - pad };
        let x = pad + px(if v.controls { 4.0 } else { 10.0 });
        let small = letters(12.0 * s, 600);
        let chip = zoomed.then(|| format!("{:.1}\u{00D7}", v.zoom.z));
        let cw = chip.as_ref().map_or(0, |t| measure(t, small) + (12.0 * s * 1.3) as i32);
        let tw = (measure(&title, f) + 2).min((end - x - if cw > 0 { cw + px(12.0) } else { 0 }).max(0));
        // (on the dark shade it is white, and on a ground of its own as the buttons are)
        let ink = if v.controls { WHITE } else { c.ink };
        if !v.controls {
            let all = tw + px(20.0) + if cw > 0 { cw + px(12.0) } else { 0 };
            g.round_rect(pad, pad + px(3.0), all, side - px(6.0), side as f32, c.face.0, alpha(0.8));
        }
        text::over(&g, rect(x, pad, x + tw, pad + side), &title, f, ink, Align::Left, v.controls);
        if let Some(t) = chip {
            let (cx, ch) = (x + tw + px(12.0), (12.0 * s * 1.55).round() as i32);
            let r = rect(cx, pad + (side - ch) / 2, cx + cw, pad + (side - ch) / 2 + ch);
            g.round_rect(r.left, r.top, cw, ch, ch as f32, ink, alpha(0.25));
            text::over(&g, r, &t, small, ink, Align::Center, false);
        }
    }
    if v.controls {
        let y = h - pad - side;
        // (the higher the number, the longer it stays when there is little room)
        let mut all: Vec<(Btn, &str, bool, u8)> = vec![];
        if out && !v.full {
            all.push((Btn::Back, sign::BACK, false, 4));
        }
        if zoomed {
            all.push((Btn::Unzoom, "1\u{00D7}", false, 7));
        }
        all.push((Btn::Snapshot, sign::CAMERA, false, 4));
        all.push((Btn::Mute, if loud { sign::SOUND } else { sign::MUTE }, false, 5));
        // (where Porchlight has the quality)
        if lamp {
            all.push((Btn::Lamp, sign::LAMP, lit, 3));
        }
        all.push((Btn::OnTop, sign::PIN, v.on_top, 6));
        all.push((Btn::Full, if v.full { sign::WINDOW } else { sign::FULL }, false, 2));
        let keep = fit_by_priority(&all.iter().map(|b| (side, b.3)).collect::<Vec<_>>(), gap, w - 2 * pad - px(70.0));
        let mut x = w - pad - keep.len() as i32 * (side + gap) + gap;
        let first = x;
        for i in keep {
            button(v, all[i].0, x, y, all[i].1, all[i].2);
            x += side + gap;
        }
        if live {
            let d = px(8.0) as f32 / 2.0;
            g.circle((pad + px(4.0)) as f32 + d, (y + side / 2) as f32, d, RED);
            text::over(&g, rect(pad + px(18.0), y, first - gap, y + side), "Live", letters(13.0 * s, 600), WHITE, Align::Left, true);
        }
    }
    if !live {
        let f = letters((15.0 * s).max(11.0), 400);
        let lines = text::wrap(&waits, f, (w - px(48.0)).max(px(80.0)), 4);
        let tw = lines.iter().map(|l| measure(l, f)).max().unwrap_or(0) + 2;
        let lh = (f.px as f32 * 1.15) as i32;
        let th = lh * lines.len() as i32;
        let side = px(14.0);
        let (x, y) = (w / 2 - tw / 2 - side, h / 2 - th / 2 - side * 2 / 3);
        g.round_rect(x, y, tw + 2 * side, th + side * 4 / 3, px(10.0) as f32, c.face.0, alpha(0.85));
        for (i, l) in lines.iter().enumerate() {
            let top = h / 2 - th / 2 + i as i32 * lh;
            text::over(&g, rect(x, top, x + tw + 2 * side, top + lh), l, f, c.ink, Align::Center, false);
        }
    }
    if let Some((t, _)) = &v.toast {
        let f = letters(13.5 * s, 600);
        let (tw, th) = ((measure(t, f) + px(28.0)).min(w - px(8.0)), px(32.0));
        let y = h - pad - th - if v.controls { side + gap } else { 0 };
        let r = rect(w / 2 - tw / 2, y, w / 2 - tw / 2 + tw, y + th);
        g.round_rect(r.left, y, tw, th, th as f32, c.face.0, alpha(0.9));
        text::over(&g, r, t, f, c.ink, Align::Center, false);
    }
}

/// The part of the video that the window shows. What was made ready for another part or size is stretched, until
/// the next picture comes.
fn picture(dc: HDC, art: &Art, zoom: Zoom, (w, h): (i32, i32), shape: f64) {
    let (to, part) = zoom.shown(w as f64, h as f64, shape);
    art.look_at(Some((part, (to[2].round().max(1.0) as u32, to[3].round().max(1.0) as u32))));
    // where something that shows `of` the picture is in the window
    let place = |of: [f64; 4]| {
        let (kx, ky) = (to[2] / part[2], to[3] / part[3]);
        let x0 = to[0] + (of[0] - part[0]) * kx;
        let y0 = to[1] + (of[1] - part[1]) * ky;
        (x0.round() as i32, y0.round() as i32, (x0 + of[2] * kx).round() as i32, (y0 + of[3] * ky).round() as i32)
    };
    let seen = art.seen();
    let whole = |s: &Seen| {
        s.part[0] <= part[0] + 0.002 && s.part[1] <= part[1] + 0.002 && s.part[0] + s.part[2] >= part[0] + part[2] - 0.002 && s.part[1] + s.part[3] >= part[1] + part[3] - 0.002
    };
    if !seen.as_ref().is_some_and(|s| whole(s)) {
        if let Some((aw, ah)) = art.size() {
            stretch(dc, &art.cut(aw, ah, 0, crate::app::paint::ALL, false), aw, ah, place([0.0, 0.0, 1.0, 1.0]));
        }
    }
    if let Some(s) = seen {
        stretch(dc, &s.px, s.w, s.h, place(s.part));
    }
}

fn stretch(dc: HDC, px: &[u32], w: u32, h: u32, (x0, y0, x1, y1): (i32, i32, i32, i32)) {
    if px.len() < (w * h) as usize {
        return;
    }
    let mut info = BITMAPINFO::default();
    info.bmiHeader =
        BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w as i32, biHeight: -(h as i32), biPlanes: 1, biBitCount: 32, ..Default::default() };
    unsafe {
        SetStretchBltMode(dc, HALFTONE);
        let _ = SetBrushOrgEx(dc, 0, 0, None);
        StretchDIBits(dc, x0, y0, x1 - x0, y1 - y0, 0, 0, w as i32, h as i32, Some(px.as_ptr() as *const _), &info, DIB_RGB_COLORS, SRCCOPY);
    }
}

// ---------------------------------------------------------------- what is done with it

fn again(h: HWND) {
    unsafe {
        let _ = InvalidateRect(h, None, false);
    }
}

/// Changes the view, and paints it again.
fn view<R>(h: HWND, f: impl FnOnce(&mut View) -> R) -> Option<R> {
    let r = notes::note(h, |n| n.cam.as_mut().map(f)).flatten();
    again(h);
    r
}

fn client(h: HWND) -> (i32, i32) {
    let mut r = RECT::default();
    unsafe {
        let _ = GetClientRect(h, &mut r);
    }
    (r.right, r.bottom)
}

fn zoom_by(h: HWND, k: f64, at: Option<(i32, i32)>) {
    let (w, hh) = client(h);
    let (x, y) = at.unwrap_or((w / 2, hh / 2));
    notes::note(h, |n| {
        let shape = shape(n) as f64;
        if let Some(v) = &mut n.cam {
            v.zoom.zoom_at(k, x as f64, y as f64, w as f64, hh as f64, shape);
        }
    });
    again(h);
}

pub fn toast(h: HWND, text: &str) {
    view(h, |v| v.toast = Some((text.into(), mono_ms() + TOAST_MS)));
}

/// A button, a key, or something in the menu.
pub fn press(h: HWND, b: Btn) {
    match b {
        Btn::Close => notes::say(h, Do::Close),
        Btn::Back => notes::say(h, Do::Back),
        Btn::Lamp => notes::say(h, Do::Button(0)),
        Btn::Mute => push(Cmd::Camera(h.0 as isize, b)),
        Btn::Unzoom => drop(view(h, |v| v.zoom = Zoom::default())),
        Btn::Full => full(h),
        Btn::Snapshot => snapshot(h),
        Btn::Folder => sys::open_url(&folder().display().to_string()),
        Btn::OnTop => {
            let to = view(h, |v| {
                v.on_top = !v.on_top;
                (!v.full).then_some(if v.on_top { HWND_TOPMOST } else { HWND_NOTOPMOST })
            });
            if let Some(Some(z)) = to {
                unsafe {
                    let _ = SetWindowPos(h, z, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                }
            }
        }
    }
}

fn full(h: HWND) {
    let on = view(h, |v| {
        v.full = !v.full;
        v.zoom = Zoom::default();
        v.full
    });
    match on {
        Some(true) => unsafe {
            let monitor = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(monitor, &mut info);
            let r = info.rcMonitor;
            corners(h, false);
            let _ = SetWindowPos(h, HWND_TOPMOST, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE);
        },
        Some(false) => {
            corners(h, true);
            notes::settle(h);
        }
        None => {}
    }
}

/// Pictures\Windowsill.
fn folder() -> PathBuf {
    use windows::Win32::UI::Shell::{FOLDERID_Pictures, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
    let known = || unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Pictures, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from)
    };
    // (a demo leaves nothing among the pictures of the user)
    let base = if sys::is_demo() { None } else { known() };
    let d = base.unwrap_or_else(sys::data_dir).join("Windowsill");
    let _ = std::fs::create_dir_all(&d);
    d
}

fn snapshot(h: HWND) {
    let Some(Some((art, name, live))) = notes::note(h, |n| n.card.picture.clone().map(|a| (a, n.card.title.clone(), n.card.live.is_some_and(|l| l.1)))) else {
        return;
    };
    if !live {
        return toast(h, "No snapshot: there is no picture yet");
    }
    let safe: String = name.chars().map(|c| if c.is_alphanumeric() || " -".contains(c) { c } else { '_' }).collect();
    let file = folder().join(format!("{} {}.jpg", safe.trim(), chrono::Local::now().format("%Y-%m-%d %H.%M.%S")));
    let at = h.0 as isize;
    // (on the thread that decodes the video: the next picture, as large as it comes)
    art.snap(Some(Box::new(move |p| {
        // (which goes on meanwhile)
        std::thread::spawn(move || post(Cmd::Snapped(at, save(p, &file).map_err(|e| format!("{e:#}")))));
    })));
    view(h, |v| v.snapping = Some(mono_ms()));
}

/// Writes it, and makes it ready for the clipboard: as a bitmap, and as PNG.
fn save(p: image::RgbaImage, file: &std::path::Path) -> Result<Copied> {
    let (w, h) = p.dimensions();
    let plain = image::DynamicImage::ImageRgba8(p).to_rgb8();
    let mut out = std::io::BufWriter::new(std::fs::File::create(file).context("the file cannot be written")?);
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 92).encode_image(&plain)?;
    std::io::Write::flush(&mut out)?;
    log::info!("snapshot saved: {}", file.display());
    let mut dib = Vec::with_capacity(40 + (w * h * 4) as usize);
    for v in [40, w, h, 1 | 32 << 16, 0, w * h * 4, 0, 0, 0, 0] {
        dib.extend(v.to_le_bytes());
    }
    for y in (0..h).rev() {
        for x in 0..w {
            let c = plain.get_pixel(x, y);
            dib.extend([c[2], c[1], c[0], 255]);
        }
    }
    let mut png = vec![];
    plain.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)?;
    Ok(Copied { dib, png })
}

pub struct Copied {
    dib: Vec<u8>,
    png: Vec<u8>,
}

impl std::fmt::Debug for Copied {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "a picture of {} bytes", self.dib.len())
    }
}

/// A snapshot is written, or not.
pub fn snapped(h: isize, r: Result<Copied, String>) {
    let h = HWND(h as *mut _);
    view(h, |v| v.snapping = None);
    match r {
        // (tests leave the clipboard as it is)
        Ok(_) if sys::is_demo() => toast(h, "Snapshot saved to Pictures\\Windowsill and copied"),
        Ok(c) => {
            let copied = copy(h, &c);
            if let Err(e) = &copied {
                log::warn!("snapshot to the clipboard: {e:#}");
            }
            toast(h, if copied.is_ok() { "Snapshot saved to Pictures\\Windowsill and copied" } else { "Snapshot saved to Pictures\\Windowsill" });
        }
        Err(e) => {
            log::warn!("no snapshot: {e}");
            toast(h, &format!("No snapshot: {e}"));
        }
    }
}

fn copy(h: HWND, c: &Copied) -> Result<()> {
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData};
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    const CF_DIB: u32 = 8;
    unsafe {
        OpenClipboard(h)?;
        let _ = EmptyClipboard();
        let put = |kind: u32, data: &[u8]| -> Result<()> {
            let m = GlobalAlloc(GMEM_MOVEABLE, data.len())?;
            let p = GlobalLock(m) as *mut u8;
            anyhow::ensure!(!p.is_null(), "no memory");
            std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
            let _ = GlobalUnlock(m);
            SetClipboardData(kind, HANDLE(m.0))?;
            Ok(())
        };
        let done = put(CF_DIB, &c.dib);
        let png = RegisterClipboardFormatW(w!("PNG"));
        if png != 0 {
            let _ = put(png, &c.png);
        }
        let _ = CloseClipboard();
        done
    }
}

fn menu(h: HWND) {
    let Some(Some(items)) = notes::note(h, |n| {
        let lamp = n.card.buttons.first().map(|b| b.0.clone());
        let loud = n.card.loud;
        let v = n.cam.as_ref()?;
        let mut all = vec![
            (Btn::Snapshot, "Take Snapshot\tS".to_string(), false),
            (Btn::Full, "Full Screen\tF".into(), v.full),
            (Btn::Mute, "Sound\tM".into(), loud),
            (Btn::OnTop, "Always on Top\tT".into(), v.on_top),
        ];
        if let Some(l) = lamp {
            all.push((Btn::Lamp, l, false));
        }
        if v.zoom.is_zoomed() {
            all.push((Btn::Unzoom, "Reset Zoom\t0".into(), false));
        }
        if n.out && !v.full {
            all.push((Btn::Back, "Back to Stack".into(), false));
        }
        all.push((Btn::Folder, "Open Snapshots Folder".into(), false));
        all.push((Btn::Close, "Close\tCtrl+W".into(), false));
        Some(all)
    }) else {
        return;
    };
    let list = items.iter().enumerate().map(|(i, (_, text, checked))| MenuItem { id: i as u32 + 1, text: text.clone(), checked: *checked }).collect();
    let at = h.0 as isize;
    tray::show_menu(list, None, move |n| Cmd::Camera(at, items[n as usize - 1].0));
}

/// Where the mouse is, and what that changes.
fn hover(h: HWND) {
    let now = mono_ms();
    let mut pt = POINT::default();
    let over = unsafe {
        let _ = GetCursorPos(&mut pt);
        GetAncestor(WindowFromPoint(pt), GA_ROOT) == h
    };
    let mut at = pt;
    unsafe {
        let _ = ScreenToClient(h, &mut at);
    }
    let changed = notes::note(h, |n| {
        let v = n.cam.as_mut()?;
        let before = (v.controls, v.hot, v.toast.is_some());
        if over {
            v.inside = now;
            if (pt.x, pt.y) != (v.cursor.x, v.cursor.y) {
                (v.moved, v.cursor) = (now, pt);
            }
        }
        let idle = now.saturating_sub(v.moved) > IDLE_MS;
        if v.pressed.is_none() {
            v.hot = if over { v.hit(at.x, at.y) } else { None };
        }
        v.controls = v.pressed.is_some() || v.held.is_some() || over && (!idle || v.hot.is_some()) || !over && v.controls && now.saturating_sub(v.inside) < 400 || shows_controls();
        v.toast = v.toast.take().filter(|t| now < t.1);
        if v.snapping.is_some_and(|s| now > s + SNAP_MS) {
            v.snapping = None;
            v.toast = Some(("No snapshot: no new picture comes".into(), now + TOAST_MS));
            if let Some(a) = &n.card.picture {
                a.snap(None);
            }
        }
        Some((v.controls, v.hot, v.toast.is_some()) != before)
    });
    if changed.flatten() == Some(true) {
        again(h);
    }
}

/// Test hook: the buttons show without the mouse.
fn shows_controls() -> bool {
    std::env::var_os("WINDOWSILL_CONTROLS").is_some()
}

fn rect_of(r: &RECT) -> Rect {
    Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
}

unsafe extern "system" fn proc_(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (x, y) = ((lp.0 & 0xffff) as i16 as i32, (lp.0 >> 16 & 0xffff) as i16 as i32);
    match msg {
        // (no frame: the video goes to the edges)
        WM_NCCALCSIZE if wp.0 != 0 => LRESULT(0),
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut ps);
            let (w, hh) = client(h);
            let buf = Buffer::new(dc, w, hh);
            notes::note(h, |n| paint(n, buf.dc, w, hh));
            buf.blit(dc, w, hh);
            let _ = EndPaint(h, &ps);
            LRESULT(0)
        }
        // (for screenshots with PrintWindow)
        WM_PRINTCLIENT => {
            let (w, hh) = client(h);
            notes::note(h, |n| paint(n, HDC(wp.0 as *mut _), w, hh));
            LRESULT(0)
        }
        WM_SIZE => {
            again(h);
            LRESULT(0)
        }
        // (`notes` lays it out for the screen it is on)
        WM_DPICHANGED => LRESULT(0),
        WM_TIMER if wp.0 == HOVER_TIMER => {
            hover(h);
            LRESULT(0)
        }
        WM_TIMER => {
            notes::slide_on(h);
            LRESULT(0)
        }
        WM_NCHITTEST => {
            let mut pt = POINT { x, y };
            let _ = ScreenToClient(h, &mut pt);
            let (w, hh) = client(h);
            let inner =
                notes::note(h, |n| n.cam.as_ref().is_none_or(|v| v.full || v.hit(pt.x, pt.y).is_some()).then_some(0).or(Some((7.0 * n.sheet.s) as i32))).flatten().unwrap_or(0);
            let hit = match (pt.x < inner, pt.x >= w - inner, pt.y < inner, pt.y >= hh - inner) {
                _ if inner == 0 => HTCLIENT,
                (true, _, true, _) => HTTOPLEFT,
                (_, true, true, _) => HTTOPRIGHT,
                (true, _, _, true) => HTBOTTOMLEFT,
                (_, true, _, true) => HTBOTTOMRIGHT,
                (true, ..) => HTLEFT,
                (_, true, ..) => HTRIGHT,
                (_, _, true, _) => HTTOP,
                (_, _, _, true) => HTBOTTOM,
                _ => HTCLIENT,
            };
            LRESULT(hit as isize)
        }
        WM_SETCURSOR if (lp.0 & 0xffff) as u32 == HTCLIENT => {
            let pans = notes::note(h, |n| n.cam.as_ref().is_some_and(|v| v.zoom.is_zoomed() && v.hot.is_none())) == Some(true);
            SetCursor(LoadCursorW(None, if pans { IDC_SIZEALL } else { IDC_ARROW }).unwrap_or_default());
            LRESULT(1)
        }
        WM_MOUSEMOVE => {
            let mut pt = POINT { x, y };
            let _ = ClientToScreen(h, &mut pt);
            let (w, hh) = client(h);
            let far = (GetSystemMetrics(SM_CXDRAG), GetSystemMetrics(SM_CYDRAG));
            let (mut go, mut pans) = (false, false);
            notes::note(h, |n| {
                let shape = shape(n) as f64;
                let Some(v) = &mut n.cam else { return };
                let Some((from, last)) = v.held else { return };
                if v.zoom.is_zoomed() {
                    v.zoom.pan((pt.x - last.x) as f64, (pt.y - last.y) as f64, w as f64, hh as f64, shape);
                    v.held = Some((from, pt));
                    pans = true;
                } else if !v.full && ((pt.x - from.x).abs() > far.0 || (pt.y - from.y).abs() > far.1) {
                    v.held = None;
                    go = true;
                }
            });
            if pans {
                again(h);
            }
            if go {
                let _ = ReleaseCapture();
                // (Windows moves it from here on, until the button is let go)
                SendMessageW(h, WM_SYSCOMMAND, WPARAM(0xF012), LPARAM(0));
            }
            hover(h);
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let mut pt = POINT { x, y };
            let _ = ClientToScreen(h, &mut pt);
            let hit = view(h, |v| {
                v.pressed = v.hit(x, y);
                v.held = (v.pressed.is_none() && msg == WM_LBUTTONDOWN).then_some((pt, pt));
                v.pressed
            });
            if hit == Some(None) && msg == WM_LBUTTONDBLCLK {
                full(h);
            } else {
                SetCapture(h);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let hit = view(h, |v| {
                v.held = None;
                v.pressed.take().filter(|b| v.hit(x, y) == Some(*b))
            });
            let _ = ReleaseCapture();
            if let Some(Some(b)) = hit {
                push(Cmd::Camera(h.0 as isize, b));
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            view(h, |v| (v.pressed, v.held) = (None, None));
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let mut pt = POINT { x, y };
            let _ = ScreenToClient(h, &mut pt);
            zoom_by(h, 1.25f64.powf((wp.0 >> 16 & 0xffff) as i16 as f64 / 120.0), Some((pt.x, pt.y)));
            LRESULT(0)
        }
        WM_RBUTTONUP | WM_CONTEXTMENU => {
            menu(h);
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
            let is = notes::note(h, |n| n.cam.as_ref().map(|v| (v.full, v.zoom.is_zoomed()))).flatten().unwrap_or_default();
            match wp.0 as u32 {
                0x1B if is.0 => full(h),
                0x1B if is.1 => press(h, Btn::Unzoom),
                0x7A | 0x0D => full(h),
                0x46 if !ctrl => full(h),
                0x53 if !ctrl => snapshot(h),
                0x43 if ctrl => snapshot(h),
                0x4D if !ctrl => press(h, Btn::Mute),
                0x26 | 0x28 => push(Cmd::CameraVolume(h.0 as isize, wp.0 == 0x26)),
                0x54 | 0x50 if !ctrl => press(h, Btn::OnTop),
                0x30 | 0x60 => press(h, Btn::Unzoom),
                0xBB | 0x6B => zoom_by(h, 1.25, None),
                0xBD | 0x6D => zoom_by(h, 0.8, None),
                0x57 if ctrl => press(h, Btn::Close),
                _ => {}
            }
            LRESULT(0)
        }
        WM_ENTERSIZEMOVE => {
            view(h, |v| v.pulled = false);
            notes::drag_begins(h);
            LRESULT(0)
        }
        WM_SIZING => {
            if let Some(edge) = Edge::from_wmsz(wp.0 as u32) {
                let r = &mut *(lp.0 as *mut RECT);
                let to = notes::note(h, |n| {
                    let (shape, least) = (shape(n) as f64, (LEAST * n.sheet.s) as i32);
                    if let Some(v) = &mut n.cam {
                        v.pulled = true;
                    }
                    keep_aspect(edge, rect_of(r), shape, least)
                });
                if let Some(k) = to {
                    *r = RECT { left: k.x, top: k.y, right: k.right(), bottom: k.bottom() };
                }
            }
            LRESULT(1)
        }
        WM_MOVING => {
            let r = &mut *(lp.0 as *mut RECT);
            let at = rect_of(r);
            let (work, others) = notes::around(h, at);
            let to = snap(at, &others, work, 12);
            slotmark::show(notes::slot_at(h, to), h);
            *r = RECT { left: to.x, top: to.y, right: to.right(), bottom: to.bottom() };
            LRESULT(1)
        }
        WM_EXITSIZEMOVE => {
            let pulled = view(h, |v| std::mem::take(&mut v.pulled)).unwrap_or(false);
            notes::drag_ends(h, pulled);
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            let m = &mut *(lp.0 as *mut MINMAXINFO);
            m.ptMinTrackSize = POINT { x: 60, y: 40 };
            LRESULT(0)
        }
        WM_CLOSE => {
            press(h, Btn::Close);
            LRESULT(0)
        }
        m if m == crate::app::popupstack::changed_message() => {
            notes::arrange();
            LRESULT(0)
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}
