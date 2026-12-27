//! Anti-aliased shapes and images (GDI+) for the tray panel. Text stays with GDI (ClearType).

use windows::Win32::Graphics::Gdi::HDC;
use windows::Win32::Graphics::GdiPlus::*;

pub fn startup() {
    use std::sync::Once;
    static ONCE: Once = Once::new();
    ONCE.call_once(|| unsafe {
        let mut token = 0usize;
        let input = GdiplusStartupInput { GdiplusVersion: 1, ..Default::default() };
        let mut out = GdiplusStartupOutput::default();
        let _ = GdiplusStartup(&mut token, &input, &mut out);
    });
}

fn argb(c: u32, alpha: u8) -> u32 {
    // (see `appearance::clear`)
    let alpha = alpha as u32 * (255 - (c >> 24)) / 255;
    (alpha << 24) | (c & 0xffffff)
}

/// Which corners are round: at the top left, and on clockwise.
pub type Corners = [bool; 4];
pub const ALL: Corners = [true; 4];

pub struct G {
    g: *mut GpGraphics,
    /// What it draws on, if that is no window.
    bmp: *mut GpBitmap,
}

impl G {
    pub fn new(dc: HDC) -> G {
        startup();
        let mut g = std::ptr::null_mut();
        unsafe {
            let _ = GdipCreateFromHDC(dc, &mut g);
            let _ = GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            let _ = GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
            let _ = GdipSetInterpolationMode(g, InterpolationModeHighQualityBicubic);
        }
        G { g, bmp: std::ptr::null_mut() }
    }

    /// Draws on premultiplied pixels, everything so many times as large. (They have to stay there as long as this.)
    pub fn on(px: &mut [u8], w: i32, h: i32, zoom: f32) -> G {
        startup();
        assert!(w > 0 && h > 0 && px.len() >= (w * h * 4) as usize);
        let (mut g, mut bmp) = (std::ptr::null_mut(), std::ptr::null_mut());
        unsafe {
            let _ = GdipCreateBitmapFromScan0(w, h, w * 4, 0x000E_200B /* PixelFormat32bppPARGB */, Some(px.as_ptr()), &mut bmp);
            let _ = GdipGetImageGraphicsContext(bmp as *mut GpImage, &mut g);
            let _ = GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            let _ = GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
            let _ = GdipSetInterpolationMode(g, InterpolationModeHighQualityBicubic);
            let _ = GdipScaleWorldTransform(g, zoom, zoom, MatrixOrderPrepend);
        }
        G { g, bmp }
    }

    /// A thick line that bends through all these places, with round ends.
    pub fn rope(&self, at: &[(f32, f32)], color: u32, width: f32) {
        let points: Vec<PointF> = at.iter().map(|(x, y)| PointF { X: *x, Y: *y }).collect();
        unsafe {
            let mut pen = std::ptr::null_mut();
            let _ = GdipCreatePen1(argb(color, 255), width, UnitWorld, &mut pen);
            let _ = GdipSetPenLineJoin(pen, LineJoinRound);
            let _ = GdipSetPenLineCap197819(pen, LineCapRound, LineCapRound, DashCapRound);
            let _ = GdipDrawCurve(self.g, pen, points.as_ptr(), points.len() as i32);
            let _ = GdipDeletePen(pen);
        }
    }

    /// A ring of dashes.
    pub fn dashes(&self, cx: f32, cy: f32, r: f32, color: u32, width: f32) {
        unsafe {
            let mut pen = std::ptr::null_mut();
            let _ = GdipCreatePen1(argb(color, 255), width, UnitWorld, &mut pen);
            let _ = GdipSetPenDashStyle(pen, DashStyleDash);
            let _ = GdipDrawEllipse(self.g, pen, cx - r, cy - r, 2.0 * r, 2.0 * r);
            let _ = GdipDeletePen(pen);
        }
    }

    unsafe fn path(x: f32, y: f32, w: f32, h: f32, r: f32) -> *mut GpPath {
        Self::path_with(x, y, w, h, r, ALL)
    }

    /// Only these corners are round.
    unsafe fn path_with(x: f32, y: f32, w: f32, h: f32, r: f32, round: Corners) -> *mut GpPath {
        let mut p = std::ptr::null_mut();
        let _ = GdipCreatePath(FillModeAlternate, &mut p);
        let r = r.min(w / 2.0).min(h / 2.0);
        if r <= 0.5 || round == [false; 4] {
            let _ = GdipAddPathRectangle(p, x, y, w, h);
        } else {
            let d = r * 2.0;
            let corners = [((x, y), (x, y), 180.0), ((x + w - d, y), (x + w, y), 270.0), ((x + w - d, y + h - d), (x + w, y + h), 0.0), ((x, y + h - d), (x, y + h), 90.0)];
            for ((arc, at, from), round) in corners.into_iter().zip(round) {
                if round {
                    let _ = GdipAddPathArc(p, arc.0, arc.1, d, d, from, 90.0);
                } else {
                    let _ = GdipAddPathLine(p, at.0, at.1, at.0, at.1);
                }
            }
            let _ = GdipClosePathFigure(p);
        }
        p
    }

    /// A rectangle whose corners are round, or cut out by a circle around them (`cut`), or neither.
    #[allow(clippy::too_many_arguments)]
    pub fn ticket(&self, x: i32, y: i32, w: i32, h: i32, r: f32, round: Corners, cut: (Corners, f32), color: u32, alpha: u8) {
        let (x, y, w, h) = (x as f32, y as f32, w as f32, h as f32);
        let most = w.min(h) / 2.0;
        let (r, n) = (r.min(most), cut.1.min(most));
        unsafe {
            let mut p = std::ptr::null_mut();
            let _ = GdipCreatePath(FillModeAlternate, &mut p);
            let at = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)];
            for (i, (cx, cy)) in at.into_iter().enumerate() {
                let from = 180.0 + 90.0 * i as f32;
                if cut.0[i] && n > 0.5 {
                    // (around the corner itself, the other way)
                    let _ = GdipAddPathArc(p, cx - n, cy - n, 2.0 * n, 2.0 * n, from - 90.0, -90.0);
                } else if round[i] && r > 0.5 {
                    let (ax, ay) = (if i == 0 || i == 3 { cx } else { cx - 2.0 * r }, if i < 2 { cy } else { cy - 2.0 * r });
                    let _ = GdipAddPathArc(p, ax, ay, 2.0 * r, 2.0 * r, from, 90.0);
                } else {
                    let _ = GdipAddPathLine(p, cx, cy, cx, cy);
                }
            }
            let _ = GdipClosePathFigure(p);
            let mut b = std::ptr::null_mut();
            let _ = GdipCreateSolidFill(argb(color, alpha), &mut b);
            let _ = GdipFillPath(self.g, b as *mut GpBrush, p);
            let _ = GdipDeleteBrush(b as *mut GpBrush);
            let _ = GdipDeletePath(p);
        }
    }

    /// Many dots of the same size.
    pub fn dots(&self, at: impl Iterator<Item = (f32, f32)>, r: f32, color: u32) {
        unsafe {
            let mut p = std::ptr::null_mut();
            let _ = GdipCreatePath(FillModeWinding, &mut p);
            for (x, y) in at {
                let _ = GdipAddPathEllipse(p, x - r, y - r, 2.0 * r, 2.0 * r);
            }
            let mut b = std::ptr::null_mut();
            let _ = GdipCreateSolidFill(argb(color, 255), &mut b);
            let _ = GdipFillPath(self.g, b as *mut GpBrush, p);
            let _ = GdipDeleteBrush(b as *mut GpBrush);
            let _ = GdipDeletePath(p);
        }
    }

    /// What `draw` paints around 0, 0 is seen around `cx`, `cy`, turned by this many degrees.
    pub fn turned(&self, (cx, cy): (f32, f32), degrees: f32, draw: impl FnOnce(&G)) {
        unsafe {
            let _ = GdipTranslateWorldTransform(self.g, cx, cy, MatrixOrderPrepend);
            let _ = GdipRotateWorldTransform(self.g, degrees, MatrixOrderPrepend);
            draw(self);
            let _ = GdipResetWorldTransform(self.g);
        }
    }

    /// The grip of a fader: metal that is darker at two of its ends.
    pub fn metal(&self, x: i32, y: i32, w: i32, h: i32, r: f32, across: bool) {
        unsafe {
            let a = PointF { X: x as f32 - 0.5, Y: y as f32 - 0.5 };
            let b = if across { PointF { X: (x + w) as f32 + 0.5, Y: a.Y } } else { PointF { X: a.X, Y: (y + h) as f32 + 0.5 } };
            let mut brush = std::ptr::null_mut();
            let _ = GdipCreateLineBrush(&a, &b, 0xffaab4b9, 0xff97a2a8, WrapModeTileFlipXY, &mut brush);
            if brush.is_null() {
                return;
            }
            let colors = [0xffaab4b9u32, 0xfff2f5f6, 0xffc3ccd0, 0xffc3ccd0, 0xfff2f5f6, 0xff97a2a8];
            let places = [0.0f32, 0.18, 0.45, 0.55, 0.82, 1.0];
            let _ = GdipSetLinePresetBlend(brush, colors.as_ptr(), places.as_ptr(), 6);
            let p = Self::path(x as f32, y as f32, w as f32, h as f32, r);
            let _ = GdipFillPath(self.g, brush as *mut GpBrush, p);
            let _ = GdipDeleteBrush(brush as *mut GpBrush);
            let _ = GdipDeletePath(p);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn round_some(&self, x: i32, y: i32, w: i32, h: i32, r: f32, round: Corners, color: u32, alpha: u8) {
        unsafe {
            let p = Self::path_with(x as f32, y as f32, w as f32, h as f32, r, round);
            let mut b = std::ptr::null_mut();
            let _ = GdipCreateSolidFill(argb(color, alpha), &mut b);
            let _ = GdipFillPath(self.g, b as *mut GpBrush, p);
            let _ = GdipDeleteBrush(b as *mut GpBrush);
            let _ = GdipDeletePath(p);
        }
    }

    /// Light on a rectangle with round corners, from below its lower edge: `strength` there, gone toward the top.
    #[allow(clippy::too_many_arguments)]
    pub fn round_light(&self, x: i32, y: i32, w: i32, h: i32, r: f32, color: u32, strength: f32) {
        unsafe {
            let (cx, cy, rx, ry) = (x as f32 + w as f32 / 2.0, y as f32 + h as f32 * 1.1, w as f32 * 0.94, h as f32 * 0.9);
            let mut light = std::ptr::null_mut();
            let _ = GdipCreatePath(FillModeAlternate, &mut light);
            let _ = GdipAddPathEllipse(light, cx - rx, cy - ry, 2.0 * rx, 2.0 * ry);
            let mut brush = std::ptr::null_mut();
            let _ = GdipCreatePathGradientFromPath(light, &mut brush);
            if !brush.is_null() {
                let _ = GdipSetPathGradientCenterColor(brush, argb(color, (strength.clamp(0.0, 1.0) * 255.0).round() as u8));
                let (edge, mut n) = ([argb(color, 0)], 1);
                let _ = GdipSetPathGradientSurroundColorsWithCount(brush, edge.as_ptr(), &mut n);
                let p = Self::path(x as f32, y as f32, w as f32, h as f32, r);
                let _ = GdipFillPath(self.g, brush as *mut GpBrush, p);
                let _ = GdipDeletePath(p);
                let _ = GdipDeleteBrush(brush as *mut GpBrush);
            }
            let _ = GdipDeletePath(light);
        }
    }

    pub fn round_rect(&self, x: i32, y: i32, w: i32, h: i32, r: f32, color: u32, alpha: u8) {
        unsafe {
            let p = Self::path(x as f32, y as f32, w as f32, h as f32, r);
            let mut b = std::ptr::null_mut();
            let _ = GdipCreateSolidFill(argb(color, alpha), &mut b);
            let _ = GdipFillPath(self.g, b as *mut GpBrush, p);
            let _ = GdipDeleteBrush(b as *mut GpBrush);
            let _ = GdipDeletePath(p);
        }
    }

    /// A rectangle with round corners, from one color at the top to another at the bottom.
    #[allow(clippy::too_many_arguments)]
    pub fn round_blend(&self, x: i32, y: i32, w: i32, h: i32, r: f32, top: u32, bottom: u32) {
        unsafe {
            let (a, b) = (PointF { X: x as f32, Y: y as f32 - 1.0 }, PointF { X: x as f32, Y: (y + h) as f32 + 1.0 });
            let mut brush = std::ptr::null_mut();
            let _ = GdipCreateLineBrush(&a, &b, argb(top, 255), argb(bottom, 255), WrapModeTileFlipXY, &mut brush);
            if brush.is_null() {
                return;
            }
            let p = Self::path(x as f32, y as f32, w as f32, h as f32, r);
            let _ = GdipFillPath(self.g, brush as *mut GpBrush, p);
            let _ = GdipDeleteBrush(brush as *mut GpBrush);
            let _ = GdipDeletePath(p);
        }
    }

    /// Black, from one strength at the top to another at the bottom.
    pub fn shade(&self, x: i32, y: i32, w: i32, h: i32, top: f32, bottom: f32) {
        unsafe {
            let (a, b) = (PointF { X: x as f32, Y: y as f32 - 1.0 }, PointF { X: x as f32, Y: (y + h) as f32 + 1.0 });
            let mut brush = std::ptr::null_mut();
            let dark = |v: f32| argb(0, (v * 255.0).round() as u8);
            let _ = GdipCreateLineBrush(&a, &b, dark(top), dark(bottom), WrapModeTileFlipXY, &mut brush);
            if !brush.is_null() {
                let _ = GdipFillRectangleI(self.g, brush as *mut GpBrush, x, y, w, h);
                let _ = GdipDeleteBrush(brush as *mut GpBrush);
            }
        }
    }

    /// A soft edge around a rectangle with round corners: a shadow, or a glow. `blur`: how far it reaches.
    #[allow(clippy::too_many_arguments)]
    pub fn round_soft(&self, x: i32, y: i32, w: i32, h: i32, r: f32, color: u32, blur: f32, strength: f32) {
        // rectangles on top of each other, the largest first: each adds what is still missing there
        let reach = blur.ceil() as i32;
        let mut so_far = 0.0f32;
        for out in (0..=reach).rev() {
            // (close to the edge of a blurred rectangle: half at the edge, nothing at `blur`)
            let near = 1.0 - out as f32 / blur.max(1.0);
            let want = strength * 0.5 * (near.max(0.0)).powi(2) * (3.0 - 2.0 * near.max(0.0)).min(2.0);
            let add = ((want.min(strength * 0.5) - so_far) / (1.0 - so_far) * 255.0).round().max(0.0);
            if add >= 1.0 {
                self.round_rect(x - out, y - out, w + 2 * out, h + 2 * out, r + out as f32, color, add as u8);
                so_far += (1.0 - so_far) * add / 255.0;
            }
        }
    }

    /// Light that is `strength` strong in the middle and gone at `r`.
    pub fn light(&self, cx: f32, cy: f32, r: f32, color: u32, strength: f32) {
        unsafe {
            let mut p = std::ptr::null_mut();
            let _ = GdipCreatePath(FillModeAlternate, &mut p);
            let _ = GdipAddPathEllipse(p, cx - r, cy - r, 2.0 * r, 2.0 * r);
            let mut brush = std::ptr::null_mut();
            let _ = GdipCreatePathGradientFromPath(p, &mut brush);
            if !brush.is_null() {
                let _ = GdipSetPathGradientCenterColor(brush, argb(color, (strength * 255.0).round() as u8));
                let (edge, mut n) = ([argb(color, 0)], 1);
                let _ = GdipSetPathGradientSurroundColorsWithCount(brush, edge.as_ptr(), &mut n);
                let _ = GdipFillPath(self.g, brush as *mut GpBrush, p);
                let _ = GdipDeleteBrush(brush as *mut GpBrush);
            }
            let _ = GdipDeletePath(p);
        }
    }

    /// Only draws inside of this, or everywhere again.
    pub fn only(&self, part: Option<(i32, i32, i32, i32)>) {
        unsafe {
            let _ = match part {
                Some((x, y, w, h)) => GdipSetClipRectI(self.g, x, y, w, h, CombineModeReplace),
                None => GdipResetClip(self.g),
            };
        }
    }

    /// A rectangle with round corners, filled from the bottom up to `level` (0 to 1) and with `back` above that.
    /// `fill`: its color at the bottom, and where it ends.
    #[allow(clippy::too_many_arguments)]
    pub fn round_level(&self, x: i32, y: i32, w: i32, h: i32, r: f32, round: Corners, back: u32, fill: (u32, u32), level: f32, across: bool) {
        self.round_some(x, y, w, h, r, round, back, 255);
        if level <= 0.0 {
            return;
        }
        let level = level.min(1.0);
        unsafe {
            // a gradient that changes at one place: so the round corners stay smooth
            let (a, b) = match across {
                // (from right to left: what is reached comes last, as from top to bottom)
                true => (PointF { X: (x + w) as f32 + 1.0, Y: y as f32 }, PointF { X: x as f32 - 1.0, Y: y as f32 }),
                false => (PointF { X: x as f32, Y: y as f32 - 1.0 }, PointF { X: x as f32, Y: (y + h) as f32 + 1.0 }),
            };
            let mut brush = std::ptr::null_mut();
            let _ = GdipCreateLineBrush(&a, &b, argb(back, 255), argb(fill.0, 255), WrapModeTileFlipXY, &mut brush);
            if brush.is_null() {
                return;
            }
            let long = if across { w } else { h } as f32;
            let edge = ((long * (1.0 - level)).round() + 1.0) / (long + 2.0);
            // (what is not filled is there already)
            let edge = if level >= 1.0 { 0.0005 } else { edge };
            let colors = [argb(fill.1, 0), argb(fill.1, 0), argb(fill.1, 255), argb(fill.0, 255)];
            let places = [0.0, edge, (edge + 0.0005).min(1.0), 1.0];
            let _ = GdipSetLinePresetBlend(brush, colors.as_ptr(), places.as_ptr(), 4);
            let p = Self::path_with(x as f32, y as f32, w as f32, h as f32, r, round);
            let _ = GdipFillPath(self.g, brush as *mut GpBrush, p);
            let _ = GdipDeleteBrush(brush as *mut GpBrush);
            let _ = GdipDeletePath(p);
        }
    }

    pub fn round_outline(&self, x: i32, y: i32, w: i32, h: i32, r: f32, color: u32, width: f32) {
        unsafe {
            let p = Self::path(x as f32 + width / 2.0, y as f32 + width / 2.0, w as f32 - width, h as f32 - width, r);
            let mut pen = std::ptr::null_mut();
            let _ = GdipCreatePen1(argb(color, 255), width, UnitPixel, &mut pen);
            let _ = GdipDrawPath(self.g, pen, p);
            let _ = GdipDeletePen(pen);
            let _ = GdipDeletePath(p);
        }
    }

    /// A line through all these places.
    pub fn curve(&self, at: &[(f32, f32)], color: u32, width: f32) {
        let points: Vec<PointF> = at.iter().map(|(x, y)| PointF { X: *x, Y: *y }).collect();
        unsafe {
            let mut pen = std::ptr::null_mut();
            let _ = GdipCreatePen1(argb(color, 255), width, UnitPixel, &mut pen);
            let _ = GdipSetPenLineJoin(pen, LineJoinRound);
            let _ = GdipDrawLines(self.g, pen, points.as_ptr(), points.len() as i32);
            let _ = GdipDeletePen(pen);
        }
    }

    /// What is between such a line and `base` below it.
    pub fn area(&self, at: &[(f32, f32)], base: f32, color: u32, alpha: u8) {
        let (Some(first), Some(last)) = (at.first(), at.last()) else {
            return;
        };
        let ends = [(last.0, base), (first.0, base)];
        let points: Vec<PointF> = at.iter().chain(&ends).map(|(x, y)| PointF { X: *x, Y: *y }).collect();
        unsafe {
            let mut b = std::ptr::null_mut();
            let _ = GdipCreateSolidFill(argb(color, alpha), &mut b);
            let _ = GdipFillPolygon(self.g, b as *mut GpBrush, points.as_ptr(), points.len() as i32, FillModeAlternate);
            let _ = GdipDeleteBrush(b as *mut GpBrush);
        }
    }

    pub fn circle(&self, cx: f32, cy: f32, r: f32, color: u32) {
        unsafe {
            let mut b = std::ptr::null_mut();
            let _ = GdipCreateSolidFill(argb(color, 255), &mut b);
            let _ = GdipFillEllipse(self.g, b as *mut GpBrush, cx - r, cy - r, 2.0 * r, 2.0 * r);
            let _ = GdipDeleteBrush(b as *mut GpBrush);
        }
    }

    pub fn ring(&self, cx: f32, cy: f32, r: f32, color: u32, width: f32) {
        unsafe {
            let mut pen = std::ptr::null_mut();
            let _ = GdipCreatePen1(argb(color, 255), width, UnitPixel, &mut pen);
            let _ = GdipDrawEllipse(self.g, pen, cx - r, cy - r, 2.0 * r, 2.0 * r);
            let _ = GdipDeletePen(pen);
        }
    }

    /// Draws premultiplied ARGB pixels, one to one.
    pub fn image(&self, px: &[u32], w: i32, h: i32, x: i32, y: i32) {
        if w <= 0 || h <= 0 || px.len() < (w * h) as usize {
            return;
        }
        unsafe {
            let mut bmp = std::ptr::null_mut();
            let _ = GdipCreateBitmapFromScan0(w, h, w * 4, 0x000E_200B /* PixelFormat32bppPARGB */, Some(px.as_ptr() as *const u8), &mut bmp);
            if !bmp.is_null() {
                // (nothing to smooth: this is several times as fast)
                let _ = GdipSetInterpolationMode(self.g, InterpolationModeNearestNeighbor);
                let _ = GdipDrawImageRectI(self.g, bmp as *mut GpImage, x, y, w, h);
                let _ = GdipSetInterpolationMode(self.g, InterpolationModeHighQualityBicubic);
                let _ = GdipDisposeImage(bmp as *mut GpImage);
            }
        }
    }
}

impl G {
    /// The same, as large as `to` (left, top, width, height).
    pub fn image_in(&self, px: &[u32], (w, h): (i32, i32), to: (f32, f32, f32, f32)) {
        if w <= 0 || h <= 0 || px.len() < (w * h) as usize {
            return;
        }
        unsafe {
            let mut bmp = std::ptr::null_mut();
            let _ = GdipCreateBitmapFromScan0(w, h, w * 4, 0x000E_200B /* PixelFormat32bppPARGB */, Some(px.as_ptr() as *const u8), &mut bmp);
            if !bmp.is_null() {
                let _ = GdipDrawImageRect(self.g, bmp as *mut GpImage, to.0, to.1, to.2, to.3);
                let _ = GdipDisposeImage(bmp as *mut GpImage);
            }
        }
    }
}

impl Drop for G {
    fn drop(&mut self) {
        unsafe {
            let _ = GdipDeleteGraphics(self.g);
            if !self.bmp.is_null() {
                let _ = GdipDisposeImage(self.bmp as *mut GpImage);
            }
        }
    }
}
