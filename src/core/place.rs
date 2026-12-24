//! Where the tray panel goes.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }
    pub fn right(&self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }
    pub fn intersects(&self, o: &Rect) -> bool {
        self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom()
    }
    pub fn inflate(&self, d: i32) -> Rect {
        Rect::new(self.x - d, self.y - d, self.w + 2 * d, self.h + 2 * d)
    }
    pub fn contains_rect(&self, o: &Rect) -> bool {
        o.x >= self.x && o.y >= self.y && o.right() <= self.right() && o.bottom() <= self.bottom()
    }
    pub fn overlap_area(&self, o: &Rect) -> i64 {
        let w = (self.right().min(o.right()) - self.x.max(o.x)).max(0) as i64;
        let h = (self.bottom().min(o.bottom()) - self.y.max(o.y)).max(0) as i64;
        w * h
    }
}


/// Where a tray flyout of w x h goes, next to the tray icon `icon`, inside `work` (the work
/// area of the icon's monitor), `margin` from the taskbar and screen edges.
pub fn flyout_rect(icon: Rect, work: Rect, w: i32, h: i32, margin: i32) -> Rect {
    let w = w.min(work.w - 2 * margin);
    let h = h.min(work.h - 2 * margin);
    let cx = icon.x + icon.w / 2;
    let cy = icon.y + icon.h / 2;
    let clamp_x = |x: i32| x.clamp(work.x + margin, work.right() - margin - w);
    let clamp_y = |y: i32| y.clamp(work.y + margin, work.bottom() - margin - h);
    if icon.y >= work.bottom() - 2 || cy > work.bottom() {
        // taskbar at the bottom
        Rect::new(clamp_x(work.right() - margin - w).min(clamp_x(cx - w / 2).max(clamp_x(cx - w + 40))), work.bottom() - margin - h, w, h)
    } else if icon.bottom() <= work.y + 2 || cy < work.y {
        Rect::new(clamp_x(cx - w / 2), work.y + margin, w, h)
    } else if icon.x >= work.right() - 2 || cx > work.right() {
        Rect::new(work.right() - margin - w, clamp_y(cy - h / 2), w, h)
    } else if icon.right() <= work.x + 2 || cx < work.x {
        Rect::new(work.x + margin, clamp_y(cy - h / 2), w, h)
    } else {
        // icon in the overflow area or unknown: bottom right
        Rect::new(work.right() - margin - w, work.bottom() - margin - h, w, h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_stays_beside_its_icon_and_on_the_screen() {
        let work = Rect::new(0, 0, 1920, 1032);
        // taskbar at the bottom: centred on the icon, within the screen
        assert_eq!(flyout_rect(Rect::new(1500, 1040, 24, 24), work, 360, 400, 12), Rect::new(1332, 620, 360, 400));
        assert_eq!(flyout_rect(Rect::new(1890, 1040, 24, 24), work, 360, 400, 12).right(), 1908);
        // on the left
        assert_eq!(flyout_rect(Rect::new(10, 500, 24, 24), Rect::new(60, 0, 1860, 1080), 360, 400, 12).x, 72);
        // too tall
        assert_eq!(flyout_rect(Rect::new(1500, 1040, 24, 24), work, 360, 5000, 12).h, 1008);
    }
}
