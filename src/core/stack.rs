//! The popup stack shared with other apps: what a stacked window tells the others, and the order
//! of the windows. The rules are in docs/popup-stack.md of Porchlight
//! (https://github.com/bakedleo/Porchlight), which shares this code (MIT).

use super::place::Rect;

pub const VERSION: u64 = 1;
/// How far apart order numbers normally are, so that others fit in between.
pub const STEP: u64 = 1 << 20;

/// What a stacked window publishes, next to the version. No value is ever 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Values {
    pub order: u64,
    /// See `corner_value`.
    pub corner: u64,
    /// See `monitor_value`.
    pub monitor: u64,
    /// See `size_value`.
    pub size: u64,
}

/// A window in the stack, of this app or another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Member {
    pub hwnd: u64,
    pub order: u64,
    pub size: (i32, i32),
}

pub fn corner_value(c: Corner) -> u64 {
    match c {
        Corner::TopLeft => 1,
        Corner::TopRight => 2,
        Corner::BottomLeft => 3,
        Corner::BottomRight => 4,
    }
}

/// A monitor by the top left of its full area. The top bits are flipped, so 0,0 is not 0.
pub fn monitor_value(left: i32, top: i32) -> u64 {
    pack(left as u32 ^ 0x8000_0000, top as u32 ^ 0x8000_0000)
}

pub fn size_value((w, h): (i32, i32)) -> u64 {
    pack(w.max(1) as u32, h.max(1) as u32)
}

/// Width and height again. Absurdly big ones become the biggest there is; the layout clamps them.
pub fn size_of(value: u64) -> (i32, i32) {
    let side = |v: u64| (v & 0xffff_ffff).min(i32::MAX as u64) as i32;
    (side(value >> 32), side(value))
}

fn pack(high: u32, low: u32) -> u64 {
    (high as u64) << 32 | low as u64
}

/// The values read from another app's window (0 = missing). None: not a window to count.
/// `monitors`: the `monitor_value` of each one connected now.
pub fn valid(version: u64, v: Values, monitors: &[u64]) -> Option<Values> {
    let (w, h) = size_of(v.size);
    (version != 0 && v.order != 0 && (1..=4).contains(&v.corner) && monitors.contains(&v.monitor) && w > 0 && h > 0).then_some(v)
}

/// Puts the windows in stack order: by order number, then by window handle.
pub fn sort(members: &mut [Member]) {
    members.sort_by_key(|m| (m.order, m.hwnd));
}

/// The gap between windows (and to the screen edges) while other apps are in the stack.
pub fn shared_gap(dpi: u32) -> i32 {
    (12 * dpi / 96) as i32
}

/// How close (px) a dropped window must be to a place in the stack to join.
pub fn drop_reach(dpi: u32) -> i32 {
    (48 * dpi / 96) as i32
}

/// `size` made to fit in `max`, keeping its shape.
pub fn limit_size((w, h): (i32, i32), max: (i32, i32)) -> (i32, i32) {
    let (w, h, mw, mh) = (w.max(1) as i64, h.max(1) as i64, max.0.max(1) as i64, max.1.max(1) as i64);
    let (w, h) = if w <= mw && h <= mh {
        (w, h)
    } else if w * mh >= h * mw {
        (mw, (h * mw / w).max(1))
    } else {
        ((w * mh / h).max(1), mh)
    };
    (w as i32, h as i32)
}

/// The order number of a window that joins at the end. `tick` is GetTickCount64, `orders` those
/// of the windows in the stack (without the joining one).
pub fn join_order(orders: &[u64], tick: u64) -> u64 {
    let after = orders.iter().max().map(|o| o.saturating_add(STEP)).unwrap_or(0);
    tick.saturating_mul(STEP).max(after).max(1)
}

/// The order number of a window dropped at `pos` among windows with `orders` (sorted): between
/// its neighbours, or at the next place where a number is free.
pub fn drop_order(orders: &[u64], pos: usize, tick: u64) -> u64 {
    (pos..orders.len())
        .find_map(|i| match i {
            0 => orders[0].checked_sub(STEP).filter(|&o| o > 0),
            _ => {
                let room = orders[i].saturating_sub(orders[i - 1]);
                (room >= 2).then(|| orders[i - 1] + room / 2)
            }
        })
        .unwrap_or_else(|| join_order(orders, tick))
}

/// The screen corner the popups of all apps stack from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    #[default]
    BottomRight,
}

impl Corner {
    pub const ALL: [Corner; 4] = [Corner::TopLeft, Corner::TopRight, Corner::BottomLeft, Corner::BottomRight];

    pub fn label(self) -> &'static str {
        match self {
            Corner::TopLeft => "Top Left",
            Corner::TopRight => "Top Right",
            Corner::BottomLeft => "Bottom Left",
            Corner::BottomRight => "Bottom Right",
        }
    }

    pub fn right(self) -> bool {
        matches!(self, Corner::TopRight | Corner::BottomRight)
    }

    pub fn bottom(self) -> bool {
        matches!(self, Corner::BottomLeft | Corner::BottomRight)
    }
}

/// Where stacked windows go, in stack order: the first sits in `corner` of `work`, the next
/// ones stack away from it (upward from a bottom corner, downward from a top one), `gap` apart.
/// When the next window does not fit in the column, a new column starts toward the centre,
/// as wide as the widest window of the column before. Closing a window and laying the stack
/// out again closes its gap: positions follow from the order alone.
pub fn stack_rects(work: Rect, corner: Corner, sizes: &[(i32, i32)], gap: i32) -> Vec<Rect> {
    let mut out = Vec::with_capacity(sizes.len());
    let (mut col_off, mut col_w, mut y_off) = (0, 0, 0);
    let avail_h = (work.h - 2 * gap).max(1);
    for &(w, h) in sizes {
        let w = w.clamp(1, (work.w - 2 * gap).max(1));
        let h = h.clamp(1, avail_h);
        if y_off > 0 && y_off + h > avail_h {
            col_off += col_w + gap;
            col_w = 0;
            y_off = 0;
        }
        // past the far edge: start over at the corner (windows overlap rather than leave the screen)
        if col_off + w > work.w - 2 * gap {
            col_off = 0;
        }
        let x = if corner.right() { work.right() - gap - col_off - w } else { work.x + gap + col_off };
        let y = if corner.bottom() { work.bottom() - gap - y_off - h } else { work.y + gap + y_off };
        out.push(Rect::new(x, y, w, h));
        y_off += h + gap;
        col_w = col_w.max(w);
    }
    out
}

/// How a window's move or resize changes its place: a new size keeps it in the stack (laid out
/// again with that size); a move alone takes it out of the stack, where it stays put.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveOutcome {
    Unchanged,
    Resized,
    DraggedOut,
}

/// Where a window that was only dragged counts as having started: at the size it has now. Windows
/// gives it another one by itself on a monitor with other scaling, which is not a resize.
pub fn drag_start(before: Rect, after: Rect, resized: bool) -> Rect {
    if resized {
        before
    } else {
        Rect::new(before.x, before.y, after.w, after.h)
    }
}

pub fn classify_move(before: Rect, after: Rect, tolerance: i32) -> MoveOutcome {
    if (before.w - after.w).abs() > tolerance || (before.h - after.h).abs() > tolerance {
        MoveOutcome::Resized
    } else if (before.x - after.x).abs() > tolerance || (before.y - after.y).abs() > tolerance {
        MoveOutcome::DraggedOut
    } else {
        MoveOutcome::Unchanged
    }
}

/// Where a window dragged near the stack would join it: the stack position whose slot (the
/// place the window would get there, at `size`) lies nearest the dragged window, when that
/// slot is within `reach` pixels of it (touching or overlapping counts as 0). `sizes` are the
/// stacked windows in order, without the dragged one. Returns the position and its slot.
pub fn drop_slot(work: Rect, corner: Corner, sizes: &[(i32, i32)], gap: i32, dragged: Rect, size: (i32, i32), reach: i32) -> Option<(usize, Rect)> {
    let centre = |r: &Rect| (r.x as i64 * 2 + r.w as i64, r.y as i64 * 2 + r.h as i64);
    let (dx, dy) = centre(&dragged);
    let mut best: Option<(i64, usize, Rect)> = None;
    for i in 0..=sizes.len() {
        let mut s = sizes.to_vec();
        s.insert(i, size);
        let slot = stack_rects(work, corner, &s, gap)[i];
        let (sx, sy) = centre(&slot);
        let d = (sx - dx).pow(2) + (sy - dy).pow(2);
        if best.map(|b| d < b.0).unwrap_or(true) {
            best = Some((d, i, slot));
        }
    }
    let (_, i, slot) = best?;
    (rect_distance(&slot, &dragged) <= reach).then_some((i, slot))
}

/// Gap between two rectangles (0 when they touch or overlap).
pub fn rect_distance(a: &Rect, b: &Rect) -> i32 {
    let dx = (b.x - a.right()).max(a.x - b.right()).max(0);
    let dy = (b.y - a.bottom()).max(a.y - b.bottom()).max(0);
    ((dx as f64).hypot(dy as f64)).round() as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monitors_as_in_the_spec() {
        assert_eq!(monitor_value(0, 0), 0x8000_0000_8000_0000);
        assert_eq!(monitor_value(-2560, 0), 0x7FFF_F600_8000_0000);
        assert_ne!(monitor_value(0, -1080), monitor_value(-1080, 0));
    }

    #[test]
    fn sizes_and_corners() {
        assert_eq!(size_value((480, 270)), 480 << 32 | 270);
        assert_eq!(size_of(size_value((480, 270))), (480, 270));
        assert_ne!(size_value((0, 0)), 0);
        assert_eq!(size_of(u64::MAX), (i32::MAX, i32::MAX));
        assert_eq!(Corner::ALL.map(corner_value), [1, 2, 3, 4]);
    }

    #[test]
    fn what_counts_as_a_stacked_window() {
        let here = monitor_value(0, 0);
        let ok = Values { order: 5, corner: 4, monitor: here, size: size_value((480, 270)) };
        let mons = [monitor_value(-1920, 0), here];
        assert_eq!(valid(1, ok, &mons), Some(ok));
        assert_eq!(valid(7, ok, &mons), Some(ok)); // later versions only add
        assert_eq!(valid(0, ok, &mons), None);
        assert_eq!(valid(1, Values { order: 0, ..ok }, &mons), None);
        assert_eq!(valid(1, Values { corner: 0, ..ok }, &mons), None);
        assert_eq!(valid(1, Values { corner: 5, ..ok }, &mons), None);
        assert_eq!(valid(1, Values { monitor: 0, ..ok }, &mons), None);
        assert_eq!(valid(1, Values { monitor: monitor_value(1920, 0), ..ok }, &mons), None);
        assert_eq!(valid(1, Values { size: 480 << 32, ..ok }, &mons), None);
        assert_eq!(valid(1, Values { size: 270, ..ok }, &mons), None);
        assert!(valid(1, Values { size: u64::MAX, ..ok }, &mons).is_some()); // clamped later
    }

    #[test]
    fn sorted_by_order_then_handle() {
        let m = |hwnd, order| Member { hwnd, order, size: (1, 1) };
        let mut v = [m(0xffff_ffff_0000_0001, 7), m(9, 8), m(3, 7), m(5, 2)];
        sort(&mut v);
        assert_eq!(v.map(|m| m.hwnd), [5, 3, 0xffff_ffff_0000_0001, 9]);
    }

    #[test]
    fn joining_goes_to_the_end() {
        assert_eq!(join_order(&[], 1000), 1000 * STEP);
        assert_eq!(join_order(&[400 * STEP, 900 * STEP], 1000), 1000 * STEP);
        // opened in the same millisecond, or the other one is ahead
        assert_eq!(join_order(&[1000 * STEP], 1000), 1001 * STEP);
        assert_eq!(join_order(&[2000 * STEP + 5, 3], 1000), 2001 * STEP + 5);
        assert_ne!(join_order(&[], 0), 0);
        assert_eq!(join_order(&[u64::MAX], 1), u64::MAX);
    }

    #[test]
    fn dropped_between_the_others() {
        let o = [10 * STEP, 20 * STEP, 20 * STEP + 1, 20 * STEP + 4];
        assert_eq!(drop_order(&o, 0, 1000), 9 * STEP);
        assert_eq!(drop_order(&o, 1, 1000), 15 * STEP);
        assert_eq!(drop_order(&o, 3, 1000), 20 * STEP + 2);
        assert_eq!(drop_order(&o, 4, 1000), 1000 * STEP);
        assert_eq!(drop_order(&[], 0, 1000), 1000 * STEP);
        // no number free: the next place that has one
        assert_eq!(drop_order(&o, 2, 1000), 20 * STEP + 2);
        assert_eq!(drop_order(&[5, 5, 6], 1, 1000), 1000 * STEP);
        assert_eq!(drop_order(&[STEP, 3 * STEP], 0, 1000), 2 * STEP);
    }

    #[test]
    fn sizes_are_limited_in_shape() {
        assert_eq!(limit_size((480, 270), (1896, 1008)), (480, 270));
        assert_eq!(limit_size((3792, 1000), (1896, 1008)), (1896, 500));
        assert_eq!(limit_size((1500, 2016), (1896, 1008)), (750, 1008));
        assert_eq!(limit_size((5000, 1), (100, 100)), (100, 1));
    }

    #[test]
    fn gap_and_reach_follow_the_dpi() {
        assert_eq!([96, 110, 120, 144, 168].map(shared_gap), [12, 13, 15, 18, 21]);
        assert_eq!([96, 120, 144].map(drop_reach), [48, 60, 72]);
    }

    /// Two apps, each knowing its own windows and reading the other's, get the same stack.
    #[test]
    fn a_drop_lands_where_the_outline_was() {
        let (work, c, s) = (Rect::new(0, 0, 1920, 1032), Corner::BottomRight, (480, 270));
        let mut all = vec![Member { hwnd: 7, order: 30 * STEP, size: s }, Member { hwnd: 2, order: 10 * STEP, size: s }];
        sort(&mut all);
        let sizes: Vec<_> = all.iter().map(|m| m.size).collect();
        let near = Rect::new(1400, 470, 480, 270);
        let (pos, slot) = drop_slot(work, c, &sizes, 12, near, s, 48).unwrap();
        assert_eq!(pos, 1);
        let order = drop_order(&all.iter().map(|m| m.order).collect::<Vec<_>>(), pos, 99);
        all.push(Member { hwnd: 1, order, size: s });
        sort(&mut all);
        assert_eq!(all.iter().map(|m| m.hwnd).collect::<Vec<_>>(), [2, 1, 7]);
        assert_eq!(stack_rects(work, c, &all.iter().map(|m| m.size).collect::<Vec<_>>(), 12)[1], slot);
    }

    /// The six cases every app checks its copy of `stack_rects` with.
    #[test]
    fn stack_rects_cases_of_the_spec() {
        const S: (i32, i32) = (480, 270);
        let check = |work: (i32, i32, i32, i32), corner, gap, sizes: &[(i32, i32)], want: &[(i32, i32, i32, i32)]| {
            let got: Vec<_> = stack_rects(Rect::new(work.0, work.1, work.2, work.3), corner, sizes, gap).iter().map(|r| (r.x, r.y, r.w, r.h)).collect();
            assert_eq!(got, want);
        };
        let full = (0, 0, 1920, 1032);
        check(full, Corner::BottomRight, 12, &[S, (640, 360)], &[(1428, 750, 480, 270), (1268, 378, 640, 360)]);
        check(full, Corner::TopLeft, 12, &[(640, 360), S, S], &[(12, 12, 640, 360), (12, 384, 480, 270), (12, 666, 480, 270)]);
        check(full, Corner::BottomRight, 12, &[(640, 360), S, S, S], &[(1268, 660, 640, 360), (1428, 378, 480, 270), (1428, 96, 480, 270), (776, 750, 480, 270)]);
        check(full, Corner::TopRight, 12, &[(293, 640), S, S], &[(1615, 12, 293, 640), (1428, 664, 480, 270), (936, 12, 480, 270)]);
        check((-2560, 0, 2560, 1392), Corner::BottomLeft, 18, &[(720, 405), (960, 540), (720, 405)], &[(-2542, 969, 720, 405), (-2542, 411, 960, 540), (-1564, 969, 720, 405)]);
        check((0, 0, 1000, 600), Corner::BottomRight, 12, &[S; 5], &[(508, 318, 480, 270), (508, 36, 480, 270), (16, 318, 480, 270), (16, 36, 480, 270), (508, 318, 480, 270)]);
    }
}

#[cfg(test)]
mod stack_tests {
    use super::*;

    const WORK: Rect = Rect { x: 0, y: 0, w: 1920, h: 1040 };
    const S: (i32, i32) = (480, 270);

    fn no_overlaps(rs: &[Rect]) -> bool {
        (0..rs.len()).all(|i| (i + 1..rs.len()).all(|j| !rs[i].intersects(&rs[j])))
    }

    #[test]
    fn each_corner_stacks_away_from_it() {
        let g = 12;
        let br = stack_rects(WORK, Corner::BottomRight, &[S, S], g);
        assert_eq!(br[0], Rect::new(1920 - 12 - 480, 1040 - 12 - 270, 480, 270));
        assert_eq!(br[1].y, br[0].y - 270 - 12);
        assert_eq!(br[1].x, br[0].x);
        let bl = stack_rects(WORK, Corner::BottomLeft, &[S, S], g);
        assert_eq!((bl[0].x, bl[0].bottom()), (12, 1028));
        assert!(bl[1].y < bl[0].y);
        let tr = stack_rects(WORK, Corner::TopRight, &[S, S], g);
        assert_eq!((tr[0].right(), tr[0].y), (1908, 12));
        assert_eq!(tr[1].y, 12 + 270 + 12);
        let tl = stack_rects(WORK, Corner::TopLeft, &[S, S], g);
        assert_eq!((tl[0].x, tl[0].y), (12, 12));
        assert!(tl[1].y > tl[0].y);
        for v in [&br, &bl, &tr, &tl] {
            assert!(no_overlaps(v));
            assert!(v.iter().all(|r| WORK.contains_rect(r)));
        }
    }

    #[test]
    fn full_column_starts_a_new_one_toward_the_centre() {
        // 1040 high: three 270-high windows fit (3 * 282 = 846), the fourth starts column two
        let r = stack_rects(WORK, Corner::BottomRight, &[S, S, S, S], 12);
        assert_eq!(r[2].x, r[0].x);
        assert_eq!(r[3].x, r[0].x - 480 - 12);
        assert_eq!(r[3].bottom(), 1028);
        let l = stack_rects(WORK, Corner::TopLeft, &[S, S, S, S], 12);
        assert_eq!(l[3].x, 12 + 480 + 12);
        assert_eq!(l[3].y, 12);
        // a wide window widens its column, so the next column clears it
        let m = stack_rects(WORK, Corner::BottomRight, &[(640, 360), S, S, S], 12);
        assert!(no_overlaps(&m), "{m:?}");
    }

    #[test]
    fn closing_a_window_closes_its_gap_and_keeps_the_order() {
        let sizes = [S, (320, 427), S];
        let before = stack_rects(WORK, Corner::BottomRight, &sizes, 12);
        // the middle one (a doorbell) closes: the third slides down into its place
        let after = stack_rects(WORK, Corner::BottomRight, &[sizes[0], sizes[2]], 12);
        assert_eq!(after[0], before[0]);
        assert_eq!(after[1].bottom(), before[1].bottom());
        assert!(after[1].y > before[2].y);
        // reopening appends it at the end of the stack, at its normal size
        let reopened = stack_rects(WORK, Corner::BottomRight, &[sizes[0], sizes[2], (320, 427)], 12);
        assert_eq!(reopened[1], after[1]);
        assert_eq!(reopened[2].bottom(), after[1].y - 12);
    }

    #[test]
    fn resized_windows_restack_and_monitors_offset() {
        let r = stack_rects(WORK, Corner::BottomRight, &[(800, 450), S], 12);
        assert_eq!(r[1].bottom(), r[0].y - 12);
        assert_eq!(r[1].right(), r[0].right());
        let left = Rect::new(-1920, 0, 1920, 1040);
        let r = stack_rects(left, Corner::BottomRight, &[S], 12);
        assert_eq!(r[0].right(), -12);
        // a window too big for the screen is clamped
        let r = stack_rects(Rect::new(0, 0, 800, 600), Corner::TopLeft, &[(3000, 2000)], 10);
        assert!(Rect::new(0, 0, 800, 600).contains_rect(&r[0]));
    }

    #[test]
    fn moves_and_resizes_are_told_apart() {
        let a = Rect::new(100, 100, 480, 270);
        assert_eq!(classify_move(a, a, 2), MoveOutcome::Unchanged);
        assert_eq!(classify_move(a, Rect::new(300, 50, 480, 270), 2), MoveOutcome::DraggedOut);
        assert_eq!(classify_move(a, Rect::new(60, 80, 520, 292), 2), MoveOutcome::Resized);
        // dragged to a monitor with other scaling: Windows made it larger, not the user
        let b = Rect::new(2000, 80, 720, 405);
        assert_eq!(classify_move(drag_start(a, b, false), b, 2), MoveOutcome::DraggedOut);
        assert_eq!(classify_move(drag_start(a, b, true), b, 2), MoveOutcome::Resized);
    }

    #[test]
    fn drop_slot_near_the_stack() {
        let c = Corner::BottomRight;
        let sizes = [S, S];
        let stack = stack_rects(WORK, c, &sizes, 8);
        // the next free slot is above the second window
        let next = stack_rects(WORK, c, &[S, S, S], 8)[2];
        // dropped 30 px left of the next slot: joins at the end
        let near = Rect::new(next.x - 30 - S.0 / 2, next.y, S.0, S.1);
        let (i, slot) = drop_slot(WORK, c, &sizes, 8, near, S, 48).unwrap();
        assert_eq!((i, slot), (2, next));
        // far away: stays where it was dropped
        assert_eq!(drop_slot(WORK, c, &sizes, 8, Rect::new(100, 100, S.0, S.1), S, 48), None);
        // over the first window: takes its place, the others move up
        let over = Rect::new(stack[0].x + 20, stack[0].y + 10, S.0, S.1);
        assert_eq!(drop_slot(WORK, c, &sizes, 8, over, S, 48).map(|s| s.0), Some(0));
        // 60 px left of the next slot: too far
        let far = drop_slot(WORK, c, &sizes, 8, Rect::new(next.x - S.0 - 60, next.y, S.0, S.1), S, 48);
        assert_eq!(far, None);
    }

    #[test]
    fn drop_slot_into_an_empty_stack_is_the_corner() {
        let c = Corner::TopLeft;
        let corner = stack_rects(WORK, c, &[S], 8)[0];
        let near = Rect::new(corner.x + 40, corner.y + 40, S.0, S.1);
        assert_eq!(drop_slot(WORK, c, &[], 8, near, S, 48), Some((0, corner)));
    }

    #[test]
    fn rect_distance_counts_the_gap() {
        let a = Rect::new(0, 0, 100, 100);
        assert_eq!(rect_distance(&a, &Rect::new(50, 50, 10, 10)), 0);
        assert_eq!(rect_distance(&a, &Rect::new(130, 0, 10, 10)), 30);
        assert_eq!(rect_distance(&a, &Rect::new(130, 140, 10, 10)), 50);
    }
}
