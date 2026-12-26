//! Pictures from Home Assistant: covers of what plays, and what cameras see.

use crate::app::paint::Corners;
use base64::Engine;
use image::imageops::FilterType;
use image::RgbaImage;
use std::io::Cursor;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

/// The longer side of what is kept, in pixels: enough for the widest place it is shown in.
const MOST: u32 = 960;
/// So many sizes of a picture are kept ready.
const READY: usize = 4;
/// One that was not needed for so many pictures is no longer shown anywhere.
const UNUSED: u32 = 30;

/// Width, height, radius of the corners and which of them are round, and whether its lower part is darkened for
/// words on it.
type Cut = (u32, u32, u32, Corners, bool);

/// A part of the picture (x, y, width and height, from 0 to 1), and how many pixels a window has for it.
pub type Look = ([f64; 4], (u32, u32));

/// That part, as 0xffRRGGBB.
pub struct Seen {
    pub part: [f64; 4],
    pub w: u32,
    pub h: u32,
    pub px: Vec<u32>,
}

/// Gets the next picture as large as it comes.
pub type Snap = Box<dyn FnOnce(RgbaImage) + Send>;

/// What there is to hear with a camera's video, and whether anybody wants to.
#[derive(Default)]
pub struct Sound {
    /// Somebody wants to hear it.
    pub on: AtomicBool,
    /// 0 to 100.
    pub volume: AtomicU32,
    /// It comes with the video.
    pub there: AtomicBool,
}

pub struct Art {
    id: u64,
    pub sound: Sound,
    now: Mutex<Now>,
}

#[derive(Default)]
struct Now {
    /// None: nothing has come yet.
    whole: Option<Arc<RgbaImage>>,
    /// And how many pictures came since it was last asked for.
    ready: Vec<(Cut, Arc<Vec<u32>>, u32)>,
    /// What a camera's own window shows of it.
    look: Option<Look>,
    seen: Option<Arc<Seen>>,
    snap: Option<Snap>,
}

impl PartialEq for Art {
    fn eq(&self, other: &Art) -> bool {
        self.id == other.id
    }
}

impl std::fmt::Debug for Art {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Art {}", self.id)
    }
}

impl Art {
    pub fn new(whole: RgbaImage) -> Art {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Art { id: NEXT.fetch_add(1, Ordering::Relaxed), sound: Sound::default(), now: Mutex::new(Now { whole: Some(Arc::new(whole)), ..Now::default() }) }
    }

    /// One that changes: what a camera sees. There is nothing on it yet.
    pub fn moving() -> Art {
        let a = Art::new(RgbaImage::new(1, 1));
        a.lock().whole = None;
        a
    }

    fn lock(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// How large it was shown last.
    pub fn wanted(&self) -> (u32, u32) {
        self.lock().ready.iter().map(|r| (r.0 .0, r.0 .1)).reduce(|a, b| (a.0.max(b.0), a.1.max(b.1))).unwrap_or((640, 360))
    }

    /// The next picture. It is made ready here, for where it is shown: not on the thread that draws.
    pub fn put(&self, whole: RgbaImage, seen: Option<Seen>) {
        let sizes: Vec<(Cut, u32)> = self.lock().ready.iter().map(|r| (r.0, r.2)).filter(|r| r.1 < UNUSED).collect();
        let ready = sizes.into_iter().map(|(c, n)| (c, Arc::new(draw(&whole, c)), n + 1)).collect();
        let mut now = self.lock();
        (now.whole, now.ready) = (Some(Arc::new(whole)), ready);
        now.seen = seen.filter(|_| now.look.is_some()).map(Arc::new);
    }

    pub fn look(&self) -> Option<Look> {
        self.lock().look
    }

    /// What its window shows from now on. None: there is no window.
    pub fn look_at(&self, look: Option<Look>) {
        let mut now = self.lock();
        now.look = look;
        if look.is_none() {
            (now.seen, now.snap) = (None, None);
        }
    }

    pub fn seen(&self) -> Option<Arc<Seen>> {
        self.lock().seen.clone()
    }

    /// Width and height of what there is of the whole picture.
    pub fn size(&self) -> Option<(u32, u32)> {
        self.lock().whole.as_ref().map(|w| w.dimensions())
    }

    pub fn snap(&self, s: Option<Snap>) {
        self.lock().snap = s;
    }

    pub fn take_snap(&self) -> Option<Snap> {
        self.lock().snap.take()
    }

    /// Width divided by height.
    pub fn shape(&self) -> f32 {
        self.lock().whole.as_ref().map_or(16.0 / 9.0, |w| w.width() as f32 / w.height().max(1) as f32)
    }

    /// The picture as premultiplied ARGB, filling `w` x `h` pixels: what is too much is cut off.
    pub fn cut(&self, w: u32, h: u32, radius: u32, round: Corners, shade: bool) -> Arc<Vec<u32>> {
        let cut = (w.max(1), h.max(1), radius, round, shade);
        let mut now = self.lock();
        if let Some(r) = now.ready.iter_mut().find(|r| r.0 == cut) {
            r.2 = 0;
            return r.1.clone();
        }
        let px = Arc::new(match &now.whole {
            Some(whole) => draw(whole, cut),
            None => vec![0; (cut.0 * cut.1) as usize],
        });
        if now.ready.len() >= READY {
            now.ready.remove(0);
        }
        now.ready.push((cut, px.clone(), 0));
        px
    }
}

fn draw(whole: &RgbaImage, (w, h, radius, round, shade): Cut) -> Vec<u32> {
    let (iw, ih) = (whole.width() as f32, whole.height() as f32);
    let k = (iw / w as f32).min(ih / h as f32);
    let (cw, ch) = ((w as f32 * k).max(1.0), (h as f32 * k).max(1.0));
    let part = image::imageops::crop_imm(whole, ((iw - cw) / 2.0) as u32, ((ih - ch) / 2.0) as u32, cw as u32, ch as u32).to_image();
    let small = image::imageops::resize(&part, w, h, FilterType::Triangle);
    let radius = radius as f32;
    small
        .enumerate_pixels()
        .map(|(x, y, p)| {
            // how far outside of the round corner this pixel is
            let far = |v: u32, all: u32| (radius - (v as f32 + 0.5)).max(v as f32 + 0.5 - (all as f32 - radius)).max(0.0);
            let corner = match (x < w / 2, y < h / 2) {
                (true, true) => 0,
                (false, true) => 1,
                (false, false) => 2,
                (true, false) => 3,
            };
            let edge = if round[corner] && radius > 0.0 { (radius + 0.5 - far(x, w).hypot(far(y, h))).clamp(0.0, 1.0) } else { 1.0 };
            let a = (p[3] as f32 * edge).round() as u32;
            let down = (y as f32 / h as f32 - 0.35).max(0.0) / 0.65;
            let light = if shade { 1.0 - 0.82 * down.min(1.0).powf(0.8) } else { 1.0 };
            let ch = |v: u8| ((v as f32 * light) as u32 * a + 127) / 255;
            a << 24 | ch(p[0]) << 16 | ch(p[1]) << 8 | ch(p[2])
        })
        .collect()
}

/// The part of a picture that a camera's window shows.
pub fn part(whole: &RgbaImage, (part, (w, h)): Look) -> Seen {
    let (iw, ih) = (whole.width() as f64, whole.height() as f64);
    let (pw, ph) = ((part[2] * iw).max(1.0) as u32, (part[3] * ih).max(1.0) as u32);
    let cut = image::imageops::crop_imm(whole, (part[0] * iw) as u32, (part[1] * ih) as u32, pw, ph).to_image();
    let (w, h) = (w.clamp(1, pw), h.clamp(1, ph));
    let small = if (w, h) == cut.dimensions() { cut } else { image::imageops::resize(&cut, w, h, FilterType::Triangle) };
    Seen { part, w, h, px: small.pixels().map(|p| 0xff << 24 | (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32).collect() }
}

/// None when it is no picture, or one that is too large.
pub fn read(base64: &str) -> Option<Art> {
    decode(&base64::engine::general_purpose::STANDARD.decode(base64).ok()?)
}

pub fn decode(bytes: &[u8]) -> Option<Art> {
    unpack(bytes, MOST).map(Art::new)
}

/// `most`: its longer side at most, in pixels.
pub fn unpack(bytes: &[u8], most: u32) -> Option<RgbaImage> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height, limits.max_alloc) = (Some(6000), Some(6000), Some(150_000_000));
    reader.limits(limits);
    let picture = reader.decode().ok()?;
    let picture = if picture.width().max(picture.height()) > most { picture.resize(most, most, FilterType::Triangle) } else { picture };
    Some(picture.to_rgba8())
}

/// What the camera of the made-up home sees: a door, and somebody who comes and goes. `at`: seconds.
pub fn porch(at: f32) -> RgbaImage {
    let x0 = 0.62 + 0.1 * (at * 0.9).sin();
    let step = 0.008 * (at * 7.0).sin();
    RgbaImage::from_fn(640, 360, |x, y| {
        let (x, y) = (x as f32 / 360.0, y as f32 / 360.0);
        let x = x / (16.0 / 9.0);
        let wide = 16.0 / 9.0;
        let round = |cx: f32, cy: f32, r: f32| ((x - cx) * wide).hypot(y - cy) < r;
        let body = (x - x0).abs() * wide < 0.13 + 0.03 * (y - 0.45) && y > 0.45 + step && y < 0.98 && !((x - x0).abs() * wide > 0.09 && y < 0.5 + step);
        let c: [u8; 3] = if round(x0, 0.34 + step, 0.085) {
            [226, 178, 146]
        } else if body {
            [52, 92, 138]
        } else if (0.1..0.3).contains(&x) && (0.14..0.86).contains(&y) {
            if (0.13..0.27).contains(&x) && (0.2..0.5).contains(&y) {
                [172, 196, 204]
            } else {
                [146, 62, 48]
            }
        } else if y > 0.86 {
            [104, 100, 96]
        } else if x < 0.42 {
            let gap = (y * 14.0).fract() < 0.08;
            if gap {
                [150, 146, 136]
            } else {
                [196, 190, 176]
            }
        } else if y > 0.62 + 0.03 * (x * 9.0).sin() {
            [84, 118, 74]
        } else {
            [(150.0 + 60.0 * y) as u8, (180.0 + 40.0 * y) as u8, 214]
        };
        image::Rgba([c[0], c[1], c[2], 255])
    })
}

/// A cover for the made-up home: hills under a sky, another one for each `mark`.
pub fn made_up(mark: &str) -> Art {
    let seed = mark.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    let skies = [([244, 162, 97], [106, 76, 147]), ([72, 202, 180], [29, 53, 87]), ([255, 183, 178], [58, 80, 140])];
    let (low, high) = skies[seed as usize % skies.len()];
    let turn = (seed % 97) as f32 / 9.0;
    let whole = RgbaImage::from_fn(480, 480, |x, y| {
        let (x, y) = (x as f32 / 480.0, y as f32 / 480.0);
        let sun = (x - 0.68).hypot(y - 0.34) < 0.12;
        let hill = |n: f32| 0.55 + 0.13 * n + 0.07 * (x * (5.0 + n) + turn + n * 1.7).sin();
        let depth = (0..3).filter(|n| y > hill(*n as f32)).count() as f32;
        let c = |i: usize| {
            let sky = high[i] as f32 + (low[i] as f32 - high[i] as f32) * (y * 1.5).min(1.0);
            let v = if depth > 0.0 {
                high[i] as f32 * (0.75 - 0.2 * depth)
            } else if sun {
                250.0 - 20.0 * i as f32
            } else {
                sky
            };
            v as u8
        };
        image::Rgba([c(0), c(1), c(2), 255])
    });
    Art::new(whole)
}
