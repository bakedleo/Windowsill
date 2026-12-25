//! What a wake word model hears: 40 numbers for every 10 ms of sound.
//!
//! The models were trained on exactly the numbers of TensorFlow's "microfrontend" (Apache-2.0) with the fixed-point
//! FFT of KISS FFT (BSD-3-Clause), so this follows both step by step, with the settings of microWakeWord.
//! See THIRD-PARTY.md.

pub const RATE: usize = 16_000;
/// How many numbers there are for one step.
pub const COUNT: usize = 40;
/// 10 ms.
pub const STEP: usize = 160;

/// 30 ms.
const WINDOW: usize = 480;
const FFT: usize = 512;
const HALF: usize = FFT / 2;
const LOW: f32 = 125.0;
const HIGH: f32 = 7500.0;
const PCAN_STRENGTH: f32 = 0.95;
const PCAN_OFFSET: f32 = 80.0;
const PCAN_GAIN_BITS: i32 = 21;
const SMOOTHING_BITS: i32 = 10;
/// log2 of the size of the FFT, without the half of the bits of a weight.
const CORRECTION: i32 = 3;

const LOG: [u16; 130] = [
    0, 224, 442, 654, 861, 1063, 1259, 1450, 1636, 1817, 1992, 2163, 2329, 2490, 2646, 2797, 2944, 3087, 3224, 3358, 3487, 3611, 3732, 3848, 3960, 4068, 4172, 4272, 4368, 4460,
    4549, 4633, 4714, 4791, 4864, 4934, 5001, 5063, 5123, 5178, 5231, 5280, 5326, 5368, 5408, 5444, 5477, 5507, 5533, 5557, 5578, 5595, 5610, 5622, 5631, 5637, 5640, 5641, 5638,
    5633, 5626, 5615, 5602, 5586, 5568, 5547, 5524, 5498, 5470, 5439, 5406, 5370, 5332, 5291, 5249, 5203, 5156, 5106, 5054, 5000, 4944, 4885, 4825, 4762, 4697, 4630, 4561, 4490,
    4416, 4341, 4264, 4184, 4103, 4020, 3935, 3848, 3759, 3668, 3575, 3481, 3384, 3286, 3186, 3084, 2981, 2875, 2768, 2659, 2549, 2437, 2323, 2207, 2090, 1971, 1851, 1729, 1605,
    1480, 1353, 1224, 1094, 963, 830, 695, 559, 421, 282, 142, 0, 0,
];

#[derive(Clone, Copy, Default)]
struct Cpx {
    r: i16,
    i: i16,
}

/// Rounded back to 16 bits, as the fixed-point FFT does it.
fn sround(x: i32) -> i16 {
    (x.wrapping_add(1 << 14) >> 15) as i16
}

impl Cpx {
    fn turn(phase: f64) -> Cpx {
        let f = |v: f64| (0.5 + 32767.0 * v).floor() as i16;
        Cpx { r: f(phase.cos()), i: f(phase.sin()) }
    }
    fn div(self, by: i32) -> Cpx {
        let f = |v: i16| sround(v as i32 * (32767 / by));
        Cpx { r: f(self.r), i: f(self.i) }
    }
    fn mul(self, b: Cpx) -> Cpx {
        let (ar, ai, br, bi) = (self.r as i32, self.i as i32, b.r as i32, b.i as i32);
        Cpx { r: sround((ar * br).wrapping_sub(ai * bi)), i: sround((ar * bi).wrapping_add(ai * br)) }
    }
    fn add(self, b: Cpx) -> Cpx {
        Cpx { r: self.r.wrapping_add(b.r), i: self.i.wrapping_add(b.i) }
    }
    fn sub(self, b: Cpx) -> Cpx {
        Cpx { r: self.r.wrapping_sub(b.r), i: self.i.wrapping_sub(b.i) }
    }
}

/// An FFT of `out.len()` (a power of 4) of every `stride`-th value of `from`.
fn fft(out: &mut [Cpx], from: &[Cpx], stride: usize, tw: &[Cpx]) {
    let m = out.len() / 4;
    if m == 0 {
        out[0] = from[0];
        return;
    }
    for (k, part) in out.chunks_exact_mut(m).enumerate() {
        fft(part, &from[k * stride..], stride * 4, tw);
    }
    for k in 0..m {
        let at = |i: usize| i * m + k;
        let zero = out[at(0)].div(4);
        let a = out[at(1)].div(4).mul(tw[k * stride]);
        let b = out[at(2)].div(4).mul(tw[k * stride * 2]);
        let c = out[at(3)].div(4).mul(tw[k * stride * 3]);
        let (minus, plus) = (zero.sub(b), zero.add(b));
        let (sum, diff) = (a.add(c), a.sub(c));
        out[at(0)] = plus.add(sum);
        out[at(1)] = Cpx { r: minus.r.wrapping_add(diff.i), i: minus.i.wrapping_sub(diff.r) };
        out[at(2)] = plus.sub(sum);
        out[at(3)] = Cpx { r: minus.r.wrapping_sub(diff.i), i: minus.i.wrapping_add(diff.r) };
    }
}

/// How many bits it takes to write `x`.
fn bits(x: u32) -> i32 {
    32 - x.leading_zeros() as i32
}

/// The rounded square root.
fn root(num: u64) -> u32 {
    let mut res = num.isqrt();
    // (for small numbers the original stops at 16 bits)
    let most = if num >> 32 == 0 { 0xffff } else { 0xffff_ffff };
    if num - res * res > res && res != most {
        res += 1;
    }
    res as u32
}

fn mel(f: f32) -> f32 {
    1127.0 * (f / 700.0).ln_1p()
}

/// One of the triangles that gather the spectrum: where it starts, and how much of each value goes to this channel and
/// to the next one.
struct Channel {
    start: usize,
    weights: Vec<(i16, i16)>,
}

fn channels() -> Vec<Channel> {
    let (low, high) = (mel(LOW), mel(HIGH));
    let spacing = (high - low) / (COUNT + 1) as f32;
    let hz = 0.5 * RATE as f32 / HALF as f32;
    let mut at = (1.5 + LOW / hz) as usize;
    let mut before = low;
    (0..=COUNT)
        .map(|i| {
            let center = low + spacing * (i + 1) as f32;
            let start = at;
            let mut weights = vec![];
            while mel(at as f32 * hz) <= center {
                let w = (center - mel(at as f32 * hz)) / (center - before);
                weights.push(((w * 4096.0 + 0.5).floor() as i16, ((1.0 - w) * 4096.0 + 0.5).floor() as i16));
                at += 1;
            }
            before = center;
            Channel { start, weights }
        })
        .collect()
}

/// The table for the gain: values and slopes for every power of two.
fn gains() -> Vec<i16> {
    let input_bits = SMOOTHING_BITS - CORRECTION;
    let look = |x: u32| {
        let gain = (1u32 << PCAN_GAIN_BITS) as f32 * (x as f32 / (1u32 << input_bits) as f32 + PCAN_OFFSET).powf(-PCAN_STRENGTH);
        if gain > 32767.0 {
            32767
        } else {
            (gain + 0.5) as i16
        }
    };
    let mut lut = vec![look(0), look(1)];
    for interval in 2..=32 {
        let x0 = 1u32 << (interval - 1);
        let x1 = x0 + (x0 >> 1);
        let x2 = if interval == 32 { x0 + (x0 - 1) } else { 2 * x0 };
        let (y0, y1, y2) = (look(x0), look(x1), look(x2));
        let (d1, d2) = (y1 as i32 - y0 as i32, y2 as i32 - y0 as i32);
        let a1 = 4 * d1 - d2;
        lut.extend([y0, a1 as i16, (d2 - a1) as i16, 0]);
    }
    lut
}

fn gain(x: u32, lut: &[i16]) -> i16 {
    if x <= 2 {
        return lut[x as usize];
    }
    let interval = bits(x);
    let l = &lut[4 * interval as usize - 6..];
    let frac = (if interval < 11 { x << (11 - interval) } else { x >> (interval - 11) } & 0x3ff) as i32;
    let mut r = (l[2] as i32 * frac) >> 5;
    r = r.wrapping_add((l[1] as i32) << 5);
    r = r.wrapping_mul(frac);
    r = r.wrapping_add(1 << 14) >> 15;
    (r + l[0] as i32) as i16
}

fn shrink(x: u32) -> u32 {
    if x < 2 << 12 {
        (x * x) >> 20
    } else {
        (x >> 6) - 64
    }
}

fn log(x: u32) -> u32 {
    let whole = bits(x) - 1;
    let frac = (x as i64 - (1i64 << whole)) as i32;
    let frac = if whole < 16 { frac << (16 - whole) } else { frac >> (whole - 16) };
    let seg = (frac >> 9) as usize;
    let (c0, c1) = (LOG[seg] as i32, LOG[seg + 1] as i32);
    let rel = ((c1 - c0) * (frac - ((seg as i32) << 9))) >> 16;
    let log2 = ((whole as u32) << 16) + (frac + c0 + rel) as u32;
    let loge = ((45426u64 * log2 as u64 + 32768) >> 16) as u32;
    ((loge << 6) + 32768) >> 16
}

pub struct Features {
    window: Vec<i16>,
    tw: Vec<Cpx>,
    /// For the real values out of the complex FFT.
    super_tw: Vec<Cpx>,
    channels: Vec<Channel>,
    gains: Vec<i16>,
    /// What was heard and is not used up.
    input: Vec<i16>,
    noise: [u32; COUNT],
}

impl Default for Features {
    fn default() -> Self {
        let arg = std::f32::consts::PI * 2.0 / WINDOW as f32;
        let pi = std::f64::consts::PI;
        Features {
            window: (0..WINDOW).map(|i| ((0.5 - 0.5 * (arg * (i as f32 + 0.5)).cos()) * 4096.0 + 0.5).floor() as i16).collect(),
            tw: (0..HALF).map(|i| Cpx::turn(-2.0 * pi * i as f64 / HALF as f64)).collect(),
            super_tw: (0..HALF / 2).map(|i| Cpx::turn(-pi * ((i + 1) as f64 / HALF as f64 + 0.5))).collect(),
            channels: channels(),
            gains: gains(),
            input: Vec::with_capacity(WINDOW + STEP),
            noise: [0; COUNT],
        }
    }
}

impl Features {
    /// Takes sound in (16 kHz), and calls `each` for every step that is complete.
    pub fn hear(&mut self, samples: &[i16], mut each: impl FnMut(&[u16; COUNT])) {
        self.input.extend_from_slice(samples);
        let mut from = 0;
        while self.input.len() - from >= WINDOW {
            let out = self.step(from);
            from += STEP;
            each(&out);
        }
        self.input.drain(..from);
    }

    pub fn reset(&mut self) {
        self.input.clear();
        self.noise = [0; COUNT];
    }

    fn step(&mut self, from: usize) -> [u16; COUNT] {
        let mut sound = [0i16; FFT];
        for ((o, s), w) in sound.iter_mut().zip(&self.input[from..from + WINDOW]).zip(&self.window) {
            *o = ((*s as i32 * *w as i32) >> 12) as i16;
        }
        let peak = sound.iter().map(|v| v.unsigned_abs()).max().unwrap_or(0);
        let shift = 15 - bits(peak as u32).min(15);
        let spectrum = self.spectrum(&sound, shift);

        // the energy in every channel; the values between two centers belong to both
        let mut value = [0u32; COUNT];
        let mut carried = 0u64;
        for (i, c) in self.channels.iter().enumerate() {
            let (mut sum, mut next) = (carried, 0u64);
            for (s, (w, u)) in spectrum[c.start..].iter().zip(&c.weights) {
                let energy = s.r as i64 * s.r as i64 + s.i as i64 * s.i as i64;
                sum += (energy * *w as i64) as u64;
                next += (energy * *u as i64) as u64;
            }
            carried = next;
            if i > 0 {
                value[i - 1] = root(sum) >> shift;
            }
        }

        let mut out = [0u16; COUNT];
        for (i, (v, noise)) in value.iter().zip(&mut self.noise).enumerate() {
            // without the steady noise
            let smoothing: u64 = if i % 2 == 0 { (0.025f32 * 16384.0) as u64 } else { (0.06f32 * 16384.0) as u64 };
            let up = v << SMOOTHING_BITS;
            *noise = ((up as u64 * smoothing + *noise as u64 * (16384 - smoothing)) >> 14) as u32;
            let floor = ((*v as u64 * (0.05f32 * 16384.0) as u64) >> 14) as u32;
            let v = ((up - (*noise).min(up)) >> SMOOTHING_BITS).max(floor);
            // as loud as it stands out from it
            let snr = (v as u64 * gain(*noise, &self.gains) as u32 as u64) >> (PCAN_GAIN_BITS - CORRECTION - 12);
            let v = shrink(snr as u32) << CORRECTION;
            out[i] = if v > 1 { log(v).min(0xffff) as u16 } else { 0 };
        }
        out
    }

    fn spectrum(&self, sound: &[i16; FFT], shift: i32) -> [Cpx; HALF + 1] {
        let mut pairs = [Cpx::default(); HALF];
        for (p, s) in pairs.iter_mut().zip(sound.chunks_exact(2)) {
            *p = Cpx { r: ((s[0] as u16) << shift) as i16, i: ((s[1] as u16) << shift) as i16 };
        }
        let mut tmp = [Cpx::default(); HALF];
        fft(&mut tmp, &pairs, 1, &self.tw);
        let mut out = [Cpx::default(); HALF + 1];
        let dc = tmp[0].div(2);
        out[0].r = dc.r.wrapping_add(dc.i);
        out[HALF].r = dc.r.wrapping_sub(dc.i);
        for k in 1..=HALF / 2 {
            let a = tmp[k].div(2);
            let b = Cpx { r: tmp[HALF - k].r, i: tmp[HALF - k].i.wrapping_neg() }.div(2);
            let (sum, tw) = (a.add(b), a.sub(b).mul(self.super_tw[k - 1]));
            let half = |x: i32| (x >> 1) as i16;
            let (sr, si, tr, ti) = (sum.r as i32, sum.i as i32, tw.r as i32, tw.i as i32);
            out[k] = Cpx { r: half(sr + tr), i: half(si + ti) };
            out[HALF - k] = Cpx { r: half(sr - tr), i: half(ti - si) };
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The numbers TensorFlow's own code gives for a tone of 440 Hz.
    #[test]
    fn the_same_as_the_original() {
        let want: [u16; COUNT] = [
            548, 546, 604, 582, 665, 610, 662, 583, 583, 493, 0, 0, 0, 0, 419, 464, 425, 436, 492, 473, 400, 0, 0, 0, 448, 371, 0, 446, 478, 406, 377, 436, 425, 411, 0, 464, 500,
            497, 485, 476,
        ];
        let tone: Vec<i16> = (0..WINDOW).map(|i| (10_000.0 * (2.0 * std::f64::consts::PI * 440.0 * i as f64 / 16_000.0).sin()).round() as i16).collect();
        let mut f = Features::default();
        let mut got = vec![];
        for part in tone.chunks(100) {
            f.hear(part, |x| got.push(*x));
        }
        assert_eq!(got, [want]);
    }

    #[test]
    fn silence_and_the_loudest_sound_are_fine() {
        let mut f = Features::default();
        let mut n = 0;
        f.hear(&[0; 1600], |x| {
            n += 1;
            assert_eq!(*x, [0; COUNT]);
        });
        assert_eq!(n, 8);
        f.hear(&[i16::MIN; 1600], |_| n += 1);
        let square: Vec<i16> = (0..3200).map(|i| if i / 20 % 2 == 0 { i16::MIN } else { i16::MAX }).collect();
        f.hear(&square, |_| n += 1);
        assert_eq!(n, 38);
    }
}
