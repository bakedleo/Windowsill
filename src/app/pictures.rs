//! Pictures from Home Assistant: covers of what plays, and what cameras see.

use base64::Engine;
use image::imageops::FilterType;
use image::RgbaImage;
use std::io::Cursor;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// The longer side of what is kept, in pixels: enough for the widest place it is shown in.
const MOST: u32 = 960;
/// So many sizes of a picture are kept ready.
const READY: usize = 4;

/// Width, height, radius of the corners, and whether its lower part is darkened for words on it.
type Cut = (u32, u32, u32, bool);

pub struct Art {
    id: u64,
    whole: RgbaImage,
    ready: Mutex<Vec<(Cut, Arc<Vec<u32>>)>>,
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
    fn new(whole: RgbaImage) -> Art {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Art { id: NEXT.fetch_add(1, Ordering::Relaxed), whole, ready: Mutex::default() }
    }

    /// Width divided by height.
    #[allow(dead_code)]
    pub fn shape(&self) -> f32 {
        self.whole.width() as f32 / self.whole.height().max(1) as f32
    }

    /// The picture as premultiplied ARGB, filling `w` x `h` pixels: what is too much is cut off.
    pub fn cut(&self, w: u32, h: u32, radius: u32, shade: bool) -> Arc<Vec<u32>> {
        let cut = (w.max(1), h.max(1), radius, shade);
        let mut ready = self.ready.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(r) = ready.iter().find(|r| r.0 == cut) {
            return r.1.clone();
        }
        let px = Arc::new(self.draw(cut));
        if ready.len() >= READY {
            ready.remove(0);
        }
        ready.push((cut, px.clone()));
        px
    }

    fn draw(&self, (w, h, radius, shade): Cut) -> Vec<u32> {
        let (iw, ih) = (self.whole.width() as f32, self.whole.height() as f32);
        let k = (iw / w as f32).min(ih / h as f32);
        let (cw, ch) = ((w as f32 * k).max(1.0), (h as f32 * k).max(1.0));
        let part = image::imageops::crop_imm(&self.whole, ((iw - cw) / 2.0) as u32, ((ih - ch) / 2.0) as u32, cw as u32, ch as u32).to_image();
        let small = image::imageops::resize(&part, w, h, FilterType::Triangle);
        let radius = radius as f32;
        small
            .enumerate_pixels()
            .map(|(x, y, p)| {
                // how far outside of the round corner this pixel is
                let far = |v: u32, all: u32| (radius - (v as f32 + 0.5)).max(v as f32 + 0.5 - (all as f32 - radius)).max(0.0);
                let edge = (radius + 0.5 - far(x, w).hypot(far(y, h))).clamp(0.0, 1.0);
                let a = (p[3] as f32 * edge).round() as u32;
                let down = (y as f32 / h as f32 - 0.35).max(0.0) / 0.65;
                let light = if shade { 1.0 - 0.82 * down.min(1.0).powf(0.8) } else { 1.0 };
                let ch = |v: u8| ((v as f32 * light) as u32 * a + 127) / 255;
                a << 24 | ch(p[0]) << 16 | ch(p[1]) << 8 | ch(p[2])
            })
            .collect()
    }
}

/// None when it is no picture, or one that is too large.
pub fn read(base64: &str) -> Option<Art> {
    decode(&base64::engine::general_purpose::STANDARD.decode(base64).ok()?)
}

pub fn decode(bytes: &[u8]) -> Option<Art> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height, limits.max_alloc) = (Some(6000), Some(6000), Some(150_000_000));
    reader.limits(limits);
    let picture = reader.decode().ok()?;
    let picture = if picture.width().max(picture.height()) > MOST { picture.resize(MOST, MOST, FilterType::Triangle) } else { picture };
    Some(Art::new(picture.to_rgba8()))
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
