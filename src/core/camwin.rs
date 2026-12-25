//! The rules of a camera's window, as in Porchlight: zooming, resizing, snapping, and which buttons fit.

use crate::core::place::Rect;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Zoom {
    /// 1 = whole picture, up to MAX.
    pub z: f64,
    /// Video point (0..1) shown at the window centre.
    pub cx: f64,
    pub cy: f64,
}

pub const MAX: f64 = 8.0;

impl Default for Zoom {
    fn default() -> Self {
        Zoom { z: 1.0, cx: 0.5, cy: 0.5 }
    }
}

/// Size of the picture fitted into a w x h window at zoom 1 (keeping the aspect).
pub fn fit(w: f64, h: f64, aspect: f64) -> (f64, f64) {
    let aspect = if aspect > 0.05 { aspect } else { 16.0 / 9.0 };
    if w / h.max(1.0) > aspect {
        (h * aspect, h)
    } else {
        (w, w / aspect)
    }
}

impl Zoom {
    pub fn is_zoomed(&self) -> bool {
        self.z > 1.001
    }

    /// Zooms by `factor` keeping the video point under window pixel (px, py) in place.
    pub fn zoom_at(&mut self, factor: f64, px: f64, py: f64, w: f64, h: f64, aspect: f64) {
        let (fw, fh) = fit(w, h, aspect);
        let (dx, dy) = (px - w / 2.0, py - h / 2.0);
        let (vx, vy) = (self.cx + dx / (fw * self.z), self.cy + dy / (fh * self.z));
        let nz = (self.z * factor).clamp(1.0, MAX);
        self.cx = vx - dx / (fw * nz);
        self.cy = vy - dy / (fh * nz);
        self.z = nz;
        self.clamp(w, h, aspect);
    }

    /// Moves the picture with the mouse: (dx, dy) window pixels.
    pub fn pan(&mut self, dx: f64, dy: f64, w: f64, h: f64, aspect: f64) {
        let (fw, fh) = fit(w, h, aspect);
        self.cx -= dx / (fw * self.z);
        self.cy -= dy / (fh * self.z);
        self.clamp(w, h, aspect);
    }

    fn clamp(&mut self, w: f64, h: f64, aspect: f64) {
        if !self.is_zoomed() {
            *self = Zoom::default();
            return;
        }
        let (fw, fh) = fit(w, h, aspect);
        let hx = (w / 2.0) / (fw * self.z);
        let hy = (h / 2.0) / (fh * self.z);
        self.cx = if hx >= 0.5 { 0.5 } else { self.cx.clamp(hx, 1.0 - hx) };
        self.cy = if hy >= 0.5 { 0.5 } else { self.cy.clamp(hy, 1.0 - hy) };
    }

    /// Where the picture is in the window, and which part of it that is (both x, y, width, height).
    pub fn shown(&self, w: f64, h: f64, aspect: f64) -> ([f64; 4], [f64; 4]) {
        let (fw, fh) = fit(w, h, aspect);
        let (pw, ph) = (fw * self.z, fh * self.z);
        let one = |middle: f64, all: f64, room: f64| {
            let from = room / 2.0 - middle * all;
            let (a, b) = (from.max(0.0), (from + all).min(room));
            ((a, b - a), ((a - from) / all, (b - a) / all))
        };
        let ((x, dw), (px, qw)) = one(self.cx, pw, w);
        let ((y, dh), (py, qh)) = one(self.cy, ph, h);
        ([x, y, dw, dh], [px, py, qw, qh])
    }
}

/// Resizing edge, as Windows numbers them in WM_SIZING.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    Left = 1,
    Right = 2,
    Top = 3,
    TopLeft = 4,
    TopRight = 5,
    Bottom = 6,
    BottomLeft = 7,
    BottomRight = 8,
}

impl Edge {
    pub fn from_wmsz(v: u32) -> Option<Edge> {
        Some(match v {
            1 => Edge::Left,
            2 => Edge::Right,
            3 => Edge::Top,
            4 => Edge::TopLeft,
            5 => Edge::TopRight,
            6 => Edge::Bottom,
            7 => Edge::BottomLeft,
            8 => Edge::BottomRight,
            _ => return None,
        })
    }
}

/// Keeps w / h = `aspect` while the user drags `edge`; the opposite edge or corner stays put.
pub fn keep_aspect(edge: Edge, r: Rect, aspect: f64, min_w: i32) -> Rect {
    let aspect = if aspect > 0.05 { aspect } else { 16.0 / 9.0 };
    let (right, bottom) = (r.right(), r.bottom());
    let mut w = r.w.max(min_w);
    let mut h = (w as f64 / aspect).round() as i32;
    if matches!(edge, Edge::Top | Edge::Bottom) {
        h = r.h.max((min_w as f64 / aspect) as i32);
        w = (h as f64 * aspect).round() as i32;
    }
    let x = match edge {
        Edge::Left | Edge::TopLeft | Edge::BottomLeft => right - w,
        _ => r.x,
    };
    let y = match edge {
        Edge::Top | Edge::TopLeft | Edge::TopRight => bottom - h,
        _ => r.y,
    };
    Rect::new(x, y, w, h)
}

/// Which of `items` (width, priority; higher = more important) fit in `avail` pixels with
/// `gap` between them. Drops the least important first. Returns kept indices in order.
pub fn fit_by_priority(items: &[(i32, u8)], gap: i32, avail: i32) -> Vec<usize> {
    let mut keep: Vec<usize> = (0..items.len()).collect();
    let total = |k: &[usize]| -> i32 { k.iter().map(|&i| items[i].0).sum::<i32>() + gap * (k.len() as i32 - 1).max(0) };
    while !keep.is_empty() && total(&keep) > avail {
        // drop the lowest priority (the right-most among equals)
        let (pos, _) = keep.iter().enumerate().min_by_key(|(p, &i)| (items[i].1, usize::MAX - *p)).unwrap();
        keep.remove(pos);
    }
    keep
}

/// A dragged window that is close to an edge of the screen or of another window goes to it.
pub fn snap(r: Rect, others: &[Rect], work: Rect, dist: i32) -> Rect {
    let mut out = r;
    let mut xs = vec![work.x, work.right()];
    let mut ys = vec![work.y, work.bottom()];
    for o in others {
        xs.extend([o.x, o.right()]);
        ys.extend([o.y, o.bottom()]);
    }
    if let Some(&x) = xs.iter().filter(|&&x| (x - r.x).abs() <= dist).min_by_key(|&&x| (x - r.x).abs()) {
        out.x = x;
    } else if let Some(&x) = xs.iter().filter(|&&x| (x - r.right()).abs() <= dist).min_by_key(|&&x| (x - r.right()).abs()) {
        out.x = x - r.w;
    }
    if let Some(&y) = ys.iter().filter(|&&y| (y - r.y).abs() <= dist).min_by_key(|&&y| (y - r.y).abs()) {
        out.y = y;
    } else if let Some(&y) = ys.iter().filter(|&&y| (y - r.bottom()).abs() <= dist).min_by_key(|&&y| (y - r.bottom()).abs()) {
        out.y = y - r.h;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_keeps_point_under_cursor() {
        let mut z = Zoom::default();
        // 1600x900 window, 16:9 video: cursor at the right quarter
        z.zoom_at(2.0, 1200.0, 450.0, 1600.0, 900.0, 16.0 / 9.0);
        assert!((z.z - 2.0).abs() < 1e-9);
        // the point under the cursor was x = 0.75; it is now 400 px right of centre at zoom 2
        let shown = z.cx + 400.0 / (1600.0 * 2.0);
        assert!((shown - 0.75).abs() < 1e-9, "{shown}");
        assert!((z.cy - 0.5).abs() < 1e-9);
    }

    #[test]
    fn pan_stops_at_the_edges() {
        let mut z = Zoom::default();
        z.zoom_at(4.0, 800.0, 450.0, 1600.0, 900.0, 16.0 / 9.0);
        z.pan(-100_000.0, 0.0, 1600.0, 900.0, 16.0 / 9.0);
        // at zoom 4 a quarter of the width is visible: centre at most 1 - 0.125
        assert!((z.cx - 0.875).abs() < 1e-9, "{}", z.cx);
        z.pan(100_000.0, 100_000.0, 1600.0, 900.0, 16.0 / 9.0);
        assert!((z.cx - 0.125).abs() < 1e-9);
        assert!((z.cy - 0.125).abs() < 1e-9);
    }

    #[test]
    fn what_is_shown() {
        let mut z = Zoom::default();
        // (a wide picture on a square: bars above and below)
        assert_eq!(z.shown(400.0, 400.0, 2.0), ([0.0, 100.0, 400.0, 200.0], [0.0, 0.0, 1.0, 1.0]));
        z.zoom_at(2.0, 200.0, 200.0, 400.0, 400.0, 2.0);
        assert_eq!(z.shown(400.0, 400.0, 2.0), ([0.0, 0.0, 400.0, 400.0], [0.25, 0.0, 0.5, 1.0]));
        z.zoom_at(0.1, 0.0, 0.0, 400.0, 400.0, 2.0);
        assert_eq!(z, Zoom::default());
    }

    #[test]
    fn fit_drops_least_important_first() {
        let items = [(32, 3), (32, 1), (32, 5), (32, 2)];
        assert_eq!(fit_by_priority(&items, 4, 200), vec![0, 1, 2, 3]);
        assert_eq!(fit_by_priority(&items, 4, 104), vec![0, 2, 3]);
        assert_eq!(fit_by_priority(&items, 4, 70), vec![0, 2]);
        assert_eq!(fit_by_priority(&items, 4, 10), Vec::<usize>::new());
    }

    #[test]
    fn a_resize_keeps_the_shape() {
        let r = Rect::new(100, 100, 320, 500);
        assert_eq!(keep_aspect(Edge::TopLeft, r, 2.0, 200), Rect::new(100, 440, 320, 160));
        assert_eq!(keep_aspect(Edge::Bottom, r, 2.0, 200), Rect::new(100, 100, 1000, 500));
        assert_eq!(keep_aspect(Edge::Left, Rect::new(300, 100, 50, 500), 2.0, 200).w, 200);
    }

    #[test]
    fn snaps_to_edges() {
        let work = Rect::new(0, 0, 1000, 800);
        assert_eq!(snap(Rect::new(8, 500, 100, 100), &[], work, 12), Rect::new(0, 500, 100, 100));
        assert_eq!(snap(Rect::new(295, 693, 100, 100), &[Rect::new(400, 0, 50, 50)], work, 12), Rect::new(300, 700, 100, 100));
    }
}
