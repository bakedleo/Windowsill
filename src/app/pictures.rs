//! Covers of what plays: read once, cut square, and small.

use base64::Engine;
use image::imageops::FilterType;
use std::io::Cursor;

/// Pixels per side; the panel draws it smaller.
pub const SIDE: u32 = 136;

/// A square picture with round corners.
#[derive(PartialEq)]
pub struct Art {
    /// Premultiplied ARGB, SIDE x SIDE.
    pub px: Vec<u32>,
}

impl std::fmt::Debug for Art {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("Art")
    }
}

/// None when it is no picture, or one that is too large.
pub fn read(base64: &str) -> Option<Art> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(base64).ok()?;
    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height, limits.max_alloc) = (Some(6000), Some(6000), Some(150_000_000));
    reader.limits(limits);
    let picture = reader.decode().ok()?.resize_to_fill(SIDE, SIDE, FilterType::Triangle).to_rgba8();
    let radius = SIDE as f32 * 0.14;
    let px = picture
        .enumerate_pixels()
        .map(|(x, y, p)| {
            // how far outside of the round corner this pixel is
            let far = |v: u32| (radius - (v as f32 + 0.5)).max(v as f32 + 0.5 - (SIDE as f32 - radius)).max(0.0);
            let edge = (radius + 0.5 - far(x).hypot(far(y))).clamp(0.0, 1.0);
            let a = (p[3] as f32 * edge).round() as u32;
            let ch = |v: u8| (v as u32 * a + 127) / 255;
            a << 24 | ch(p[0]) << 16 | ch(p[1]) << 8 | ch(p[2])
        })
        .collect();
    Some(Art { px })
}
