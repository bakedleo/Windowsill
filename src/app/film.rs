//! Shows what a camera sees: a thread of its own that has the video decoded and keeps its time.

use crate::app::decoder::{Decoder, Ear, Nv12};
use crate::app::out::Out;
use crate::app::pictures::{self, Art, Look, Seen};
use crate::app::ui_queue::{post, Cmd};
use std::collections::VecDeque;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windowsill::core::film::{self, Film, Shot, Tone};
use windowsill::core::wav::Format;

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

/// Sound is handed to Windows so long before it is due.
const EARLY: Duration = Duration::from_millis(250);
/// Sound that is off by more than this many milliseconds is put right.
const OFF: f64 = 120.0;
/// With sound, so long is watched whether there is more in hand than needed, and so much of it is kept.
const WATCH: Duration = Duration::from_secs(6);
const KEEP: f64 = 500.0;

/// A camera that is being looked at. Dropping it ends the thread.
pub struct Player {
    tx: Sender<(u8, Vec<u8>)>,
}

impl Player {
    /// What it sees goes to `art`.
    pub fn new(seq: u32, art: Arc<Art>) -> Player {
        let (tx, rx) = channel();
        std::thread::spawn(move || Thread::new(seq, art).run(rx));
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
    /// The least that was in hand since then, in milliseconds.
    spare: (f64, Instant),
    tone: Option<Tone>,
    ear: Option<Ear>,
    /// Sound that is not due yet.
    moments: VecDeque<Shot>,
    out: Option<Out>,
    /// Playing did not work: not to be tried again before this.
    mute: Option<Instant>,
}

impl Thread {
    fn new(seq: u32, art: Arc<Art>) -> Thread {
        let now = Instant::now();
        Thread {
            seq,
            art,
            film: None,
            decoder: None,
            waiting: VecDeque::new(),
            begin: now,
            drawn: None,
            spare: (f64::MAX, now),
            tone: None,
            ear: None,
            moments: VecDeque::new(),
            out: None,
            mute: None,
        }
    }

    fn run(mut self, rx: Receiver<(u8, Vec<u8>)>) {
        loop {
            self.hear();
            let picture = self.waiting.front().map(|s| self.due(s));
            let sound = self.moments.front().map(|s| self.due(s).checked_sub(EARLY).unwrap_or(self.begin));
            let next = picture.into_iter().chain(sound).min();
            let wait = next.map_or(Duration::from_secs(3600), |t| t.saturating_duration_since(Instant::now()));
            match rx.recv_timeout(wait) {
                Ok((kind, data)) => {
                    if !self.came(kind, data) {
                        post(Cmd::NoVideo(self.seq));
                        return;
                    }
                }
                // (it may have been the sound that was due)
                Err(RecvTimeoutError::Timeout) => {
                    if self.waiting.front().is_some_and(|s| self.due(s) <= Instant::now()) && !self.step() {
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
                let (film, tone) = (film::open(&data), film::tone(&data));
                // (with sound, Home Assistant begins every few seconds anew, and nothing is different)
                if film.is_some() && film == self.film && tone == self.tone {
                    return true;
                }
                self.waiting.clear();
                self.moments.clear();
                (self.film, self.out) = (film, None);
                self.ear = tone.as_ref().and_then(|t| Ear::new(t).map_err(|e| log::info!("no decoder for the sound: {e}")).ok());
                self.tone = tone;
                self.art.sound.there.store(self.ear.is_some(), Ordering::Relaxed);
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
                if let (Some(tone), true) = (&self.tone, self.ear.is_some()) {
                    self.moments.extend(tone.moments(&data));
                }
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
        let hand = self.waiting.back().map_or(0.0, |b| b.at - shot.at);
        let sooner = |from: Instant, ms: f64| from.checked_sub(Duration::from_secs_f64(ms.max(0.0) / 1000.0)).unwrap_or(from);
        if self.out.is_none() {
            if hand > AHEAD {
                let step = self.waiting.front().map_or(0.0, |a| a.at - shot.at);
                self.begin = sooner(self.begin, (step * 0.25).min(1000.0));
            }
            self.spare = (f64::MAX, now);
        } else {
            // (sound that goes faster is odd to listen to: rather one jump, and only when it helps for good)
            self.spare.0 = self.spare.0.min(hand);
            if now > self.spare.1 + WATCH {
                if self.spare.0 > KEEP + 1000.0 {
                    self.begin = sooner(self.begin, self.spare.0 - KEEP);
                }
                self.spare = (f64::MAX, now);
            }
        }
        true
    }

    /// Hands on the sound that is due soon.
    fn hear(&mut self) {
        let now = Instant::now();
        let on = self.art.sound.on.load(Ordering::Relaxed) && self.mute.is_none_or(|t| now >= t);
        if !on {
            self.out = None;
        }
        while let Some(m) = self.moments.front() {
            let due = self.due(m);
            if due > now + EARLY {
                break;
            }
            let Some(m) = self.moments.pop_front() else { break };
            // how long until it should be heard
            let left = due.saturating_duration_since(now).as_secs_f64() * 1000.0 - now.saturating_duration_since(due).as_secs_f64() * 1000.0;
            if !on || left < -OFF {
                continue;
            }
            let Some(ear) = &mut self.ear else { continue };
            let mut sound = match ear.decode(&m) {
                Ok(s) => s,
                Err(e) => {
                    log::debug!("a moment of sound cannot be decoded: {e}");
                    continue;
                }
            };
            let format = ear.format;
            if sound.is_empty() {
                continue;
            }
            louder(&mut sound, self.art.sound.volume.load(Ordering::Relaxed));
            if self.out.as_ref().is_none_or(|o| o.format != format) {
                let again = self.mute.is_some();
                self.out = Out::open(format).map_err(|e| (!again).then(|| log::info!("the sound of a camera cannot be played: {e}"))).ok();
            }
            let played = self.out.as_mut().is_some_and(|o| {
                let Some(gap) = gap(left, o.ahead()) else {
                    return true;
                };
                (gap == 0.0 || o.put(silence(format, gap))) && o.put(sound)
            });
            if !played {
                (self.out, self.mute) = (None, Some(now + Duration::from_secs(3)));
                return;
            }
        }
    }

    fn show(&self, p: image::RgbaImage, seen: Option<Seen>) {
        self.art.put(p, seen);
        post(Cmd::Frame(self.art.clone()));
    }
}

/// What is to be heard in `left` milliseconds, when so much is still to be heard before: how much silence comes
/// first. None: it is too late for it.
fn gap(left: f64, ahead: f64) -> Option<f64> {
    match left - ahead {
        // (nothing plays: from here on it is on time)
        d if ahead <= 0.0 => Some(d.max(0.0)),
        d if d > OFF => Some(d),
        d if d < -OFF => None,
        _ => Some(0.0),
    }
}

fn silence(f: Format, ms: f64) -> Vec<u8> {
    vec![0; (ms * f.rate as f64 / 1000.0) as usize * f.frame()]
}

/// `volume`: 0 to 100, as in Porchlight (whose video player has the ear in mind, too).
fn louder(sound: &mut [u8], volume: u32) {
    let k = (volume.min(100) as f32 / 100.0).powi(3);
    if k < 1.0 {
        for s in sound.chunks_exact_mut(2) {
            let v = (i16::from_le_bytes([s[0], s[1]]) as f32 * k) as i16;
            s.copy_from_slice(&v.to_le_bytes());
        }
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

    fn recorded() -> Vec<(u8, &'static [u8])> {
        let mut rest = &include_bytes!("../../tests/data/film.bin")[..];
        let mut out = vec![];
        while !rest.is_empty() {
            let len = u32::from_le_bytes(rest[1..5].try_into().unwrap()) as usize;
            out.push((rest[0], &rest[5..5 + len]));
            rest = &rest[5 + len..];
        }
        out
    }

    #[test]
    fn sound_stays_with_the_picture() {
        // the first one waits for its time; then they follow each other, also when they are a little off
        assert_eq!((gap(250.0, 0.0), gap(-30.0, 0.0), gap(250.0, 240.0), gap(200.0, 260.0)), (Some(250.0), Some(0.0), Some(0.0), Some(0.0)));
        // something was missing, or it fell behind
        assert_eq!((gap(250.0, 50.0), gap(50.0, 250.0)), (Some(200.0), None));
        assert_eq!(silence(Format { channels: 2, rate: 48_000 }, 10.0).len(), 1920);
        let mut s = [1000i16.to_le_bytes(), (-1000i16).to_le_bytes()].concat();
        louder(&mut s, 50);
        assert_eq!(s, [125i16.to_le_bytes(), (-125i16).to_le_bytes()].concat());
    }

    #[test]
    fn recorded_sound_can_be_heard() {
        let all = recorded();
        let tone = film::tone(all[0].1).unwrap();
        // (a Windows without its media parts has nothing to test)
        let Ok(mut ear) = Ear::new(&tone) else {
            return;
        };
        let mut heard: Vec<i16> = vec![];
        let moments: Vec<Shot> = all[1..].iter().flat_map(|p| tone.moments(p.1)).collect();
        for m in &moments {
            heard.extend(ear.decode(m).unwrap().chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])));
        }
        assert_eq!(ear.format, Format { channels: 1, rate: 16_000 });
        assert!(heard.len() + 4096 > moments.len() * 1024, "{} of {}", heard.len(), moments.len() * 1024);
        // a tone for half of each second, and silence for the other half
        let loud = |from: usize| heard[from..from + 1600].iter().map(|v| v.unsigned_abs() as u32).max().unwrap_or(0);
        let tenths: Vec<u32> = (0..heard.len() / 1600).map(|i| loud(i * 1600)).collect();
        let (on, off) = (tenths.iter().filter(|v| **v > 7000).count(), tenths.iter().filter(|v| **v < 300).count());
        assert!(on * 10 > tenths.len() * 4 && off * 10 > tenths.len() * 3, "{tenths:?}");
    }

    #[test]
    fn a_recorded_video_becomes_pictures() {
        let (mut film, mut decoder, mut pictures, mut parts) = (None, None, vec![], vec![]);
        for (kind, data) in recorded() {
            if kind == INIT {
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
