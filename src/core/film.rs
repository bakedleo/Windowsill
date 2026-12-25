//! Reads the video Home Assistant sends: pieces of fragmented MP4, with H.264 or H.265 in them, and with AAC. Only as much of
//! the format as its streams use, and nothing in it is trusted.

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Codec {
    H264,
    H265,
}

/// What the start of a video says about the rest.
#[derive(Debug, Clone, PartialEq)]
pub struct Film {
    pub codec: Codec,
    pub width: u32,
    pub height: u32,
    /// What a decoder has to see before the first picture.
    head: Vec<u8>,
    /// So many bytes say how long a part of a picture is.
    length: usize,
    track: Track,
}

/// What the start says about the sound: AAC.
#[derive(Debug, Clone, PartialEq)]
pub struct Tone {
    pub rate: u32,
    pub channels: u16,
    /// What a decoder has to know (AudioSpecificConfig).
    pub config: Vec<u8>,
    track: Track,
}

#[derive(Debug, Clone, PartialEq)]
struct Track {
    id: u32,
    /// Units per second.
    scale: u32,
    /// Length, size and flags of a piece that has none of its own.
    usual: (u32, u32, u32),
}

/// One picture, or a moment of sound, as it is in the file.
struct Bit<'a> {
    at: f64,
    whole: bool,
    data: &'a [u8],
}

/// One picture, or a moment of sound, as a decoder takes it.
#[derive(Debug, Clone, PartialEq)]
pub struct Shot {
    /// Milliseconds: when it is due.
    pub at: f64,
    /// It needs none before it.
    pub whole: bool,
    pub data: Vec<u8>,
}

const START: [u8; 4] = [0, 0, 0, 1];
/// Larger than any camera sends.
const MOST: usize = 64_000_000;

fn u16_at(b: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_be_bytes(b.get(at..at + 2)?.try_into().ok()?) as usize)
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn u64_at(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(b.get(at..at + 8)?.try_into().ok()?))
}

/// The boxes in `b`: name, where it begins, and what is in it.
fn boxes(b: &[u8]) -> Vec<(&[u8], usize, &[u8])> {
    let mut out = vec![];
    let mut at = 0;
    while let (Some(size), Some(name)) = (u32_at(b, at), b.get(at + 4..at + 8)) {
        let (head, size) = match size {
            0 => (8, b.len() - at),
            1 => (16, u64_at(b, at + 8).unwrap_or(0).min(b.len() as u64) as usize),
            n => (8, n as usize),
        };
        let Some(inner) = b.get(at + head..at + size.max(head)).filter(|_| size >= head) else {
            break;
        };
        out.push((name, at, inner));
        at += size;
    }
    out
}

fn child<'a>(b: &'a [u8], path: &[&[u8; 4]]) -> Option<&'a [u8]> {
    path.iter().try_fold(b, |b, name| boxes(b).into_iter().find(|x| x.0 == &name[..]).map(|x| x.2))
}

/// None: there is no video in it that Windows could decode.
pub fn open(init: &[u8]) -> Option<Film> {
    let moov = child(init, &[b"moov"])?;
    boxes(moov).into_iter().filter(|b| b.0 == b"trak").find_map(|t| film(moov, t.2))
}

/// None: there is no sound with it, or another kind.
pub fn tone(init: &[u8]) -> Option<Tone> {
    let moov = child(init, &[b"moov"])?;
    boxes(moov).into_iter().filter(|b| b.0 == b"trak").find_map(|t| sound(moov, t.2))
}

/// A track of this kind: how it is told apart, and the name and contents of its first description.
fn track<'a>(moov: &'a [u8], trak: &'a [u8], kind: &[u8; 4]) -> Option<(Track, &'a [u8], &'a [u8])> {
    if child(trak, &[b"mdia", b"hdlr"])?.get(8..12)? != kind {
        return None;
    }
    let tkhd = child(trak, &[b"tkhd"])?;
    let id = u32_at(tkhd, if tkhd.first()? == &1 { 20 } else { 12 })?;
    let mdhd = child(trak, &[b"mdia", b"mdhd"])?;
    let scale = u32_at(mdhd, if mdhd.first()? == &1 { 20 } else { 12 })?.max(1);
    let stsd = child(trak, &[b"mdia", b"minf", b"stbl", b"stsd"])?;
    let (name, _, entry) = boxes(stsd.get(8..)?).into_iter().next()?;
    let trex = child(moov, &[b"mvex"]).and_then(|m| boxes(m).into_iter().find(|b| b.0 == b"trex" && u32_at(b.2, 4) == Some(id)).map(|b| b.2));
    let usual = trex.and_then(|t| Some((u32_at(t, 12)?, u32_at(t, 16)?, u32_at(t, 20)?))).unwrap_or_default();
    Some((Track { id, scale, usual }, name, entry))
}

fn sound(moov: &[u8], trak: &[u8]) -> Option<Tone> {
    let (track, name, entry) = track(moov, trak, b"soun")?;
    if name != b"mp4a" {
        return None;
    }
    let config = aac(child(entry.get(28..)?, &[b"esds"])?.get(4..)?)?;
    // (the description of the track may be wrong about both, this is not)
    let bits = u16_at(&config, 0)?;
    const RATES: [u32; 13] = [96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350];
    let rate = match bits >> 7 & 15 {
        15 => track.scale,
        n => *RATES.get(n)?,
    };
    let channels = if bits >> 7 & 15 == 15 { u16_at(entry, 16)? } else { bits >> 3 & 15 };
    ((1..=2).contains(&channels) && (7000..=96_000).contains(&rate)).then_some(Tone { rate, channels: channels as u16, config, track })
}

/// Finds what a decoder needs in the description of the sound, which is made of tags in tags.
fn aac(mut b: &[u8]) -> Option<Vec<u8>> {
    loop {
        let (tag, mut at, mut len) = (*b.first()?, 1, 0usize);
        for _ in 0..4 {
            let v = *b.get(at)?;
            at += 1;
            len = len << 7 | (v & 127) as usize;
            if v & 128 == 0 {
                break;
            }
        }
        let inner = b.get(at..at.checked_add(len)?)?;
        b = match tag {
            // (no camera sends the parts that may follow here)
            3 => inner.get(3..)?,
            // (0x40: AAC; others are MP3)
            4 if inner.first()? == &0x40 => inner.get(13..)?,
            5 => return (2..=64).contains(&inner.len()).then(|| inner.to_vec()),
            _ => return None,
        };
    }
}

fn film(moov: &[u8], trak: &[u8]) -> Option<Film> {
    let (track, name, entry) = track(moov, trak, b"vide")?;
    let (width, height) = (u16_at(entry, 24)? as u32, u16_at(entry, 26)? as u32);
    let more = entry.get(78..)?;
    let (codec, head, length) = match name {
        b"avc1" | b"avc3" => {
            let (head, length) = h264(child(more, &[b"avcC"])?)?;
            (Codec::H264, head, length)
        }
        b"hvc1" | b"hev1" => {
            let (head, length) = h265(child(more, &[b"hvcC"])?)?;
            (Codec::H265, head, length)
        }
        _ => return None,
    };
    (width > 0 && height > 0).then_some(Film { codec, width, height, head, length, track })
}

/// The parameter sets, each after a start code, and the size of the lengths.
fn h264(c: &[u8]) -> Option<(Vec<u8>, usize)> {
    let mut out = vec![];
    let mut at = 5;
    for bits in [31, 255] {
        let n = c.get(at)? & bits;
        at += 1;
        for _ in 0..n {
            let len = u16_at(c, at)?;
            out.extend(START);
            out.extend(c.get(at + 2..at + 2 + len)?);
            at += 2 + len;
        }
    }
    Some((out, (c.get(4)? & 3) as usize + 1))
}

fn h265(c: &[u8]) -> Option<(Vec<u8>, usize)> {
    let mut out = vec![];
    let mut at = 23;
    for _ in 0..*c.get(22)? {
        let n = u16_at(c, at + 1)?;
        at += 3;
        for _ in 0..n {
            let len = u16_at(c, at)?;
            out.extend(START);
            out.extend(c.get(at + 2..at + 2 + len)?);
            at += 2 + len;
        }
    }
    Some((out, (c.get(21)? & 3) as usize + 1))
}

impl Track {
    /// What there is of it in a piece. What cannot be read is left out.
    fn bits<'a>(&self, part: &'a [u8]) -> Vec<Bit<'a>> {
        let mut out = vec![];
        for (_, at, moof) in boxes(part).into_iter().filter(|b| b.0 == b"moof") {
            for (_, _, traf) in boxes(moof).into_iter().filter(|b| b.0 == b"traf") {
                let _ = self.run(part, at, traf, &mut out);
            }
        }
        out
    }

    fn run<'a>(&self, part: &'a [u8], moof: usize, traf: &[u8], out: &mut Vec<Bit<'a>>) -> Option<()> {
        let tfhd = child(traf, &[b"tfhd"])?;
        let flags = u32_at(tfhd, 0)? & 0xffffff;
        if u32_at(tfhd, 4)? != self.id {
            return None;
        }
        let mut at = 8;
        let mut next = |bit: u32, size: usize| {
            let here = (flags & bit != 0).then_some(at);
            at += if here.is_some() { size } else { 0 };
            here
        };
        let base = next(1, 8);
        next(2, 4);
        let (length, size, how) = (next(8, 4), next(16, 4), next(32, 4));
        let of = |at: Option<usize>, usual: u32| at.map_or(Some(usual), |a| u32_at(tfhd, a));
        let usual = (of(length, self.usual.0)?, of(size, self.usual.1)?, of(how, self.usual.2)?);
        let base = match base {
            Some(b) => usize::try_from(u64_at(tfhd, b)?).ok()?,
            None => moof,
        };
        let tfdt = child(traf, &[b"tfdt"])?;
        let mut time = if tfdt.first()? == &1 { u64_at(tfdt, 4)? } else { u32_at(tfdt, 4)? as u64 };
        let mut data = base;
        for (_, _, trun) in boxes(traf).into_iter().filter(|b| b.0 == b"trun") {
            let flags = u32_at(trun, 0)? & 0xffffff;
            // (more are not in a piece of about a second)
            let count = u32_at(trun, 4)?.min(5000);
            let mut at = 8;
            let mut field = |there: bool| {
                if !there {
                    return Some(None);
                }
                at += 4;
                u32_at(trun, at - 4).map(Some)
            };
            if let Some(offset) = field(flags & 1 != 0)? {
                data = base.checked_add_signed(offset as i32 as isize)?;
            }
            let first = field(flags & 4 != 0)?;
            for i in 0..count {
                let length = field(flags & 0x100 != 0)?.unwrap_or(usual.0);
                let size = field(flags & 0x200 != 0)?.unwrap_or(usual.1) as usize;
                let how = field(flags & 0x400 != 0)?.or(first.filter(|_| i == 0)).unwrap_or(usual.2);
                field(flags & 0x800 != 0)?;
                let bytes = part.get(data..data.checked_add(size)?)?;
                out.push(Bit { at: time as f64 * 1000.0 / self.scale as f64, whole: how & 0x10000 == 0, data: bytes });
                data += size;
                time += length as u64;
            }
        }
        Some(())
    }
}

impl Tone {
    /// The sound of a piece, a moment each.
    pub fn moments(&self, part: &[u8]) -> Vec<Shot> {
        // (larger ones there are not)
        self.track.bits(part).into_iter().filter(|b| (1..=8192).contains(&b.data.len())).map(|b| Shot { at: b.at, whole: true, data: b.data.to_vec() }).collect()
    }
}

impl Film {
    /// The pictures of a piece.
    pub fn shots(&self, part: &[u8]) -> Vec<Shot> {
        self.track.bits(part).into_iter().filter_map(|b| Some(Shot { at: b.at, whole: b.whole, data: self.unpack(b.data, b.whole)? })).collect()
    }

    /// Start codes in place of the lengths.
    fn unpack(&self, b: &[u8], whole: bool) -> Option<Vec<u8>> {
        if b.len() > MOST {
            return None;
        }
        let mut out = if whole { self.head.clone() } else { vec![] };
        let mut at = 0;
        while at < b.len() {
            let len = b.get(at..at + self.length)?.iter().fold(0usize, |n, x| n << 8 | *x as usize);
            at += self.length;
            out.extend(START);
            out.extend(b.get(at..at.checked_add(len)?)?);
            at += len;
        }
        Some(out)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// What a real Home Assistant sent of a film of 320 x 180 with ten pictures a second (tests/ha, KEEP_VIDEO).
    pub fn recorded() -> Vec<(u8, Vec<u8>)> {
        let all = include_bytes!("../../tests/data/film.bin");
        let mut out = vec![];
        let mut at = 0;
        while at < all.len() {
            let len = u32::from_le_bytes(all[at + 1..at + 5].try_into().unwrap()) as usize;
            out.push((all[at], all[at + 5..at + 5 + len].to_vec()));
            at += 5 + len;
        }
        out
    }

    #[test]
    fn a_real_video_is_read() {
        let all = recorded();
        let film = open(&all[0].1).unwrap();
        assert_eq!((film.codec, film.width, film.height, film.length), (Codec::H264, 320, 180, 4));
        // both parameter sets
        assert_eq!((&film.head[..4], film.head[4] & 31), (&START[..], 7));
        assert_eq!(film.head.windows(4).filter(|w| *w == START).count(), 2);
        let shots: Vec<Shot> = all[1..].iter().flat_map(|p| film.shots(&p.1)).collect();
        assert!(shots.len() > 50, "{}", shots.len());
        assert!(shots[0].whole && shots[0].data.starts_with(&film.head));
        assert_eq!(shots.iter().filter(|s| s.whole).count(), shots.len().div_ceil(10));
        for two in shots.windows(2) {
            assert!((two[1].at - two[0].at - 100.0).abs() < 2.0, "{} {}", two[0].at, two[1].at);
        }
        assert!(shots.iter().all(|s| s.data.starts_with(&START)));
        // and its sound, which begins a little later
        let tone = tone(&all[0].1).unwrap();
        assert_eq!((tone.rate, tone.channels), (16_000, 1));
        let moments: Vec<Shot> = all[1..].iter().flat_map(|p| tone.moments(&p.1)).collect();
        assert!((moments[0].at - shots[0].at).abs() < 500.0, "{} {}", moments[0].at, shots[0].at);
        for two in moments.windows(2) {
            assert!((two[1].at - two[0].at - 64.0).abs() < 1.0, "{} {}", two[0].at, two[1].at);
        }
    }

    #[test]
    fn what_kind_of_sound_it_is() {
        let of = |kind: u8| [&[3u8, 0x80, 0x80, 25, 0, 1, 0, 4, 17, kind][..], &[0; 12], &[5, 2, 0x14, 0x08, 6, 1, 2]].concat();
        assert_eq!(aac(&of(0x40)), Some(vec![0x14, 0x08]));
        assert_eq!(aac(&of(0x6b)), None);
        assert_eq!(aac(&of(0x40)[..20]), None);
    }

    #[test]
    fn nonsense_does_no_harm() {
        let all = recorded();
        assert_eq!(open(b""), None);
        assert_eq!(open(&all[1].1), None);
        let (film, tone_) = (open(&all[0].1).unwrap(), tone(&all[0].1).unwrap());
        assert!(film.shots(b"nonsense").is_empty());
        // cut off anywhere, or with a wrong byte
        for n in 0..all[0].1.len() {
            open(&all[0].1[..n]);
            let mut odd = all[0].1.clone();
            odd[n] ^= 0xff;
            tone(&all[0].1[..n]);
            if let Some(f) = open(&odd) {
                f.shots(&all[1].1);
            }
            if let Some(t) = tone(&odd) {
                t.moments(&all[1].1);
            }
        }
        for n in 0..1500 {
            film.shots(&all[1].1[..n]);
            let mut odd = all[1].1.clone();
            odd[n] ^= 0xff;
            film.shots(&odd);
            tone_.moments(&odd);
        }
    }

    #[test]
    fn the_sets_of_h265() {
        let mut c = vec![0; 22];
        c[21] = 3;
        c.push(2);
        for (kind, set) in [(32u8, &[1u8, 2, 3][..]), (33, &[4, 5])] {
            c.extend([kind, 0, 1, 0, set.len() as u8]);
            c.extend(set);
        }
        assert_eq!(h265(&c), Some((vec![0, 0, 0, 1, 1, 2, 3, 0, 0, 0, 1, 4, 5], 4)));
        assert_eq!(h265(&c[..30]), None);
    }
}
