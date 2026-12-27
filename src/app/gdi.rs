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

fn info(w: i32, h: i32) -> BITMAPINFO {
    // (a negative height: the first line is the top one)
    let head = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() };
    BITMAPINFO { bmiHeader: head, ..Default::default() }
}

/// Puts pixels on what is there, one to one: solid, or premultiplied ones that it shows through. Many times as fast
/// as GDI+.
pub fn stamp(dc: HDC, px: &[u32], (w, h): (i32, i32), (x, y): (i32, i32), solid: bool) {
    if w <= 0 || h <= 0 || px.len() < (w * h) as usize {
        return;
    }
    unsafe {
        if solid {
            SetDIBitsToDevice(dc, x, y, w as u32, h as u32, 0, 0, 0, h as u32, px.as_ptr() as *const _, &info(w, h), DIB_RGB_COLORS);
            return;
        }
        let mut bits = std::ptr::null_mut();
        let Ok(bmp) = CreateDIBSection(dc, &info(w, h), DIB_RGB_COLORS, &mut bits, None, 0) else { return };
        std::ptr::copy_nonoverlapping(px.as_ptr(), bits as *mut u32, (w * h) as usize);
        let from = CreateCompatibleDC(dc);
        let old = SelectObject(from, bmp);
        let how = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        let _ = AlphaBlend(dc, x, y, w, h, from, 0, 0, w, h, how);
        SelectObject(from, old);
        let _ = DeleteDC(from);
        let _ = DeleteObject(bmp);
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
        // (a bitmap that is selected cannot be read)
        SelectObject(b.dc, b.old);
        GetDIBits(b.dc, b.bmp, 0, h as u32, Some(out.as_mut_ptr() as *mut _), &mut info(w, h), DIB_RGB_COLORS);
        ReleaseDC(None, screen);
    }
    out.iter_mut().for_each(|p| *p &= 0xffffff);
    out
}
