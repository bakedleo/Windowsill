//! Shows what a camera sees: a thread of its own that has the video decoded and keeps its time.

use crate::app::decoder::{Decoder, Nv12};
use crate::app::pictures::{self, Art, Look, Seen};
use crate::app::ui_queue::{post, Cmd};
use std::collections::VecDeque;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windowsill::core::film::{self, Film, Shot};

/// Kinds of what comes from Home Assistant (custom_components/windowsill/video.py).
const INIT: u8 = 1;
const PART: u8 = 2;
const PICTURE: u8 = 3;

/// More pictures a second are not drawn.
const EVERY: Duration = Duration::from_millis(45);
/// With more than so many milliseconds in hand it goes a little faster.
const AHEAD: f64 = 2500.0;
/// And with more than this waiting, it jumps.
const MOST: usize = 60_000_000;

/// A camera that is being looked at. Dropping it ends the thread.
pub struct Player {
    tx: Sender<(u8, Vec<u8>)>,
}

impl Player {
    /// What it sees goes to `art`.
    pub fn new(seq: u32, art: Arc<Art>) -> Player {
        let (tx, rx) = channel();
        std::thread::spawn(move || Thread { seq, art, film: None, decoder: None, waiting: VecDeque::new(), begin: Instant::now(), drawn: None }.run(rx));
        Player { tx }
    }

    pub fn put(&self, kind: u8, data: Vec<u8>) {
        let _ = self.tx.send((kind, data));
    }
}

struct Thread {
    seq: u32,
    art: Arc<Art>,
    film: Option<Film>,
    decoder: Option<Decoder>,
    waiting: VecDeque<Shot>,
    /// When the video would have been at its time 0.
    begin: Instant,
    drawn: Option<Instant>,
}

impl Thread {
    fn run(mut self, rx: Receiver<(u8, Vec<u8>)>) {
        loop {
            let wait = self.waiting.front().map_or(Duration::from_secs(3600), |s| self.due(s).saturating_duration_since(Instant::now()));
            match rx.recv_timeout(wait) {
                Ok((kind, data)) => {
                    if !self.came(kind, data) {
                        post(Cmd::NoVideo(self.seq));
                        return;
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    if !self.step() {
                        post(Cmd::NoVideo(self.seq));
                        return;
                    }
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn due(&self, s: &Shot) -> Instant {
        self.begin + Duration::from_secs_f64((s.at / 1000.0).clamp(0.0, 1e8))
    }

    /// Returns false when this PC cannot show it.
    fn came(&mut self, kind: u8, data: Vec<u8>) -> bool {
        match kind {
            INIT => {
                self.waiting.clear();
                self.film = film::open(&data);
                self.decoder = self.film.as_ref().and_then(|f| Decoder::new(f).map_err(|e| log::info!("no decoder for {:?}: {e}", f.codec)).ok());
                self.decoder.is_some()
            }
            PART => {
                let Some(film) = &self.film else { return true };
                let shots = film.shots(&data);
                if let Some(first) = shots.first().filter(|_| self.waiting.is_empty()) {
                    let now = Instant::now();
                    // it begins, or it had to wait: from here on it is that much later
                    if self.drawn.is_none() || self.due(first) < now || self.due(first) > now + Duration::from_secs(10) {
                        self.begin = now.checked_sub(Duration::from_secs_f64((first.at / 1000.0).clamp(0.0, 1e8))).unwrap_or(now);
                    }
                }
                self.waiting.extend(shots);
                if self.waiting.iter().map(|s| s.data.len()).sum::<usize>() > MOST {
                    if let Some(i) = self.waiting.iter().rposition(|s| s.whole) {
                        self.waiting.drain(..i);
                        self.begin = Instant::now() - Duration::from_secs_f64(self.waiting[0].at / 1000.0);
                    }
                }
                true
            }
            PICTURE => {
                // (a window of its own may be large)
                let snap = self.art.take_snap();
                let look = self.art.look();
                if let Some(p) = pictures::unpack(&data, if snap.is_some() || look.is_some() { 3840 } else { 960 }) {
                    let seen = look.map(|l| pictures::part(&p, l));
                    if let Some(snap) = snap {
                        snap(p.clone());
                    }
                    self.show(p, seen);
                }
                true
            }
            _ => true,
        }
    }

    /// The next picture is due.
    fn step(&mut self) -> bool {
        let (Some(shot), Some(decoder)) = (self.waiting.pop_front(), &mut self.decoder) else {
            return true;
        };
        let now = Instant::now();
        // one that is not on time is decoded, as the next ones need it, but not drawn
        let late = self.waiting.front().is_some_and(|next| self.begin + Duration::from_secs_f64((next.at / 1000.0).max(0.0)) <= now);
        let draw = !late && self.drawn.is_none_or(|d| now >= d + EVERY);
        let (art, mut picture) = (self.art.clone(), None);
        let done = decoder.decode(&shot, |p| {
            if draw {
                picture = Some((scaled(&p, art.wanted()), art.look().map(|l| part(&p, l))));
            }
            if let Some(snap) = art.take_snap() {
                snap(scaled(&p, (p.width as u32, p.height as u32)));
            }
        });
        if let Err(e) = done {
            log::info!("the video cannot be decoded: {e}");
            return false;
        }
        if let Some((p, seen)) = picture {
            self.show(p, seen);
            self.drawn = Some(now);
        }
        if let (Some(a), Some(b)) = (self.waiting.front(), self.waiting.back()) {
            if b.at - a.at > AHEAD {
                self.begin = self.begin.checked_sub(Duration::from_secs_f64(((a.at - shot.at) / 1000.0 * 0.25).clamp(0.0, 1.0))).unwrap_or(self.begin);
            }
        }
        true
    }

    fn show(&self, p: image::RgbaImage, seen: Option<Seen>) {
        self.art.put(p, seen);
        post(Cmd::Frame(self.art.clone()));
    }
}

/// The picture so small that it still fills `want`.
fn scaled(p: &Nv12, want: (u32, u32)) -> image::RgbaImage {
    let k = (p.width as f32 / want.0.max(1) as f32).min(p.height as f32 / want.1.max(1) as f32).max(1.0);
    let (w, h) = (((p.width as f32 / k).round() as usize).max(1), ((p.height as f32 / k).round() as usize).max(1));
    let mut out = Vec::with_capacity(w * h * 4);
    sample(p, (0, 0, p.width, p.height), w, h, |r, g, b| out.extend([r, g, b, 255]));
    image::RgbaImage::from_raw(w as u32, h as u32, out).unwrap_or_default()
}

/// What a camera's window shows of the picture; no larger than it comes.
fn part(p: &Nv12, (part, want): Look) -> Seen {
    let of = |v: f64, all: usize| ((v * all as f64).round() as usize).min(all);
    let (x, y) = (of(part[0], p.width).min(p.width.saturating_sub(1)), of(part[1], p.height).min(p.height.saturating_sub(1)));
    let (pw, ph) = (of(part[2], p.width).clamp(1, p.width - x), of(part[3], p.height).clamp(1, p.height - y));
    let (w, h) = ((want.0 as usize).clamp(1, pw), (want.1 as usize).clamp(1, ph));
    let mut px = Vec::with_capacity(w * h);
    sample(p, (x, y, pw, ph), w, h, |r, g, b| px.push(0xff << 24 | (r as u32) << 16 | (g as u32) << 8 | b as u32));
    Seen { part, w: w as u32, h: h as u32, px }
}

/// `w` x `h` pixels of a part of the picture (left, top, width, height), each the middle of those it stands for.
fn sample(p: &Nv12, (px, py, pw, ph): (usize, usize, usize, usize), w: usize, h: usize, mut put: impl FnMut(u8, u8, u8)) {
    let (bright, colors) = p.data.split_at(p.stride * p.rows);
    let edge = |i: usize, to: usize, first: usize, from: usize| (first + i * from / to, first + ((i + 1) * from).div_ceil(to).min(from));
    let columns: Vec<(usize, usize)> = (0..w).map(|x| edge(x, w, px, pw)).collect();
    // (cameras of more than standard size use the newer numbers for colours)
    let (kr, kgu, kgv, kb) = if p.height > 576 { (1.5748, 0.1873, 0.4681, 1.8556) } else { (1.402, 0.3441, 0.7141, 1.772) };
    let (black, light, color) = if p.full_range { (0.0, 1.0, 1.0) } else { (16.0, 255.0 / 219.0, 255.0 / 224.0) };
    for y in 0..h {
        let (top, bottom) = edge(y, h, py, ph);
        // (three rows of what a pixel stands for are enough)
        let step = ((bottom - top) / 3).max(1);
        for (left, right) in &columns {
            let across = ((right - left) / 3).max(1);
            let (mut sum, mut n) = (0u32, 0u32);
            for row in (top..bottom).step_by(step) {
                for v in bright[row * p.stride + left..row * p.stride + right].iter().step_by(across) {
                    sum += *v as u32;
                    n += 1;
                }
            }
            let c = (top + bottom) / 4 * p.stride + (left + right) / 4 * 2;
            let (u, v) = (colors[c] as f32 - 128.0, colors[c + 1] as f32 - 128.0);
            let l = (sum as f32 / n as f32 - black) * light;
            let (u, v) = (u * color, v * color);
            // (a number outside of 0 to 255 is cut off here)
            put((l + kr * v) as u8, (l - kgu * u - kgv * v) as u8, (l + kb * u) as u8);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recorded_video_becomes_pictures() {
        let all = include_bytes!("../../tests/data/film.bin");
        let (mut at, mut film, mut decoder, mut pictures, mut parts) = (0, None, None, vec![], vec![]);
        while at < all.len() {
            let len = u32::from_le_bytes(all[at + 1..at + 5].try_into().unwrap()) as usize;
            let data = &all[at + 5..at + 5 + len];
            if all[at] == INIT {
                film = film::open(data);
                // (a Windows without its media parts, as some servers are, has nothing to test)
                let Ok(d) = Decoder::new(film.as_ref().unwrap()) else {
                    return;
                };
                decoder = Some(d);
            } else {
                for shot in film.as_ref().unwrap().shots(data) {
                    decoder
                        .as_mut()
                        .unwrap()
                        .decode(&shot, |p| {
                            pictures.push(scaled(&p, (160, 90)));
                            parts.push(part(&p, ([0.5, 0.0, 0.5, 0.5], (80, 45))));
                        })
                        .unwrap();
                }
            }
            at += 5 + len;
        }
        assert!(pictures.len() > 40, "{}", pictures.len());
        assert_eq!(pictures[0].dimensions(), (160, 90));
        // a blue ground, and a yellow bar that begins at the left edge
        let near = |p: &image::Rgba<u8>, c: [i32; 3]| (0..3).all(|i| (p[i] as i32 - c[i]).abs() < 14);
        assert!(near(pictures[0].get_pixel(120, 10), [40, 90, 160]), "{:?}", pictures[0].get_pixel(120, 10));
        assert!(near(pictures[0].get_pixel(4, 45), [250, 200, 60]), "{:?}", pictures[0].get_pixel(4, 45));
        assert!(near(pictures[10].get_pixel(4, 45), [40, 90, 160]));
        assert_eq!((parts[0].w, parts[0].h, parts[0].px.len()), (80, 45, 3600));
        assert!(near(&image::Rgba([(parts[0].px[1000] >> 16) as u8, (parts[0].px[1000] >> 8) as u8, parts[0].px[1000] as u8, 255]), [40, 90, 160]));
    }
}
