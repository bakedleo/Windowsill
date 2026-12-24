//! Small GDI helpers: solid fills and an off-screen buffer for flicker-free painting.

use windows::Win32::Foundation::{COLORREF, RECT};
use windows::Win32::Graphics::Gdi::*;

pub fn fill(dc: HDC, r: RECT, c: COLORREF) {
    unsafe {
        let b = CreateSolidBrush(c);
        FillRect(dc, &r, b);
        let _ = DeleteObject(b);
    }
}

/// Off-screen buffer for flicker-free painting.
pub struct Buffer {
    pub dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
}

impl Buffer {
    pub fn new(target: HDC, w: i32, h: i32) -> Buffer {
        unsafe {
            let dc = CreateCompatibleDC(target);
            let bmp = CreateCompatibleBitmap(target, w.max(1), h.max(1));
            let old = SelectObject(dc, bmp);
            Buffer { dc, bmp, old }
        }
    }
    pub fn blit(&self, target: HDC, w: i32, h: i32) {
        unsafe {
            let _ = BitBlt(target, 0, 0, w, h, self.dc, 0, 0, SRCCOPY);
        }
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bmp);
            let _ = DeleteDC(self.dc);
        }
    }
}

/// What `draw` paints, as 0x00RRGGBB from the top left.
pub fn pixels(w: i32, h: i32, draw: impl FnOnce(HDC)) -> Vec<u32> {
    let (w, h) = (w.max(1), h.max(1));
    let mut out = vec![0u32; (w * h) as usize];
    unsafe {
        let screen = GetDC(None);
        let b = Buffer::new(screen, w, h);
        draw(b.dc);
        let mut info = BITMAPINFO::default();
        // (a negative height: the first line is the top one)
        info.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() };
        // (a bitmap that is selected cannot be read)
        SelectObject(b.dc, b.old);
        GetDIBits(b.dc, b.bmp, 0, h as u32, Some(out.as_mut_ptr() as *mut _), &mut info, DIB_RGB_COLORS);
        ReleaseDC(None, screen);
    }
    out.iter_mut().for_each(|p| *p &= 0xffffff);
    out
}
