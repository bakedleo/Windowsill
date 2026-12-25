//! The head of a sound file as Home Assistant sends it. It may come before the rest is known, so the
//! lengths in it mean nothing.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Format {
    pub channels: u16,
    pub rate: u32,
}

impl Format {
    /// Bytes of one moment: 16-bit numbers, one for each channel.
    pub fn frame(&self) -> usize {
        self.channels as usize * 2
    }

    pub fn bytes(&self, ms: usize) -> usize {
        self.rate as usize * ms / 1000 * self.frame()
    }
}

#[derive(Debug, PartialEq)]
pub enum Head {
    /// The rest of it has not come yet.
    More,
    /// The sound begins at this byte.
    Good(Format, usize),
    /// Not one that can be played.
    Bad,
}

pub fn head(data: &[u8]) -> Head {
    let word = |at: usize| u16::from_le_bytes([data[at], data[at + 1]]);
    let long = |at: usize| u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]);
    if data.len() < 12 {
        return Head::More;
    }
    if &data[..4] != b"RIFF" || &data[8..12] != b"WAVE" {
        return Head::Bad;
    }
    let (mut at, mut format) = (12usize, None);
    // (what comes before the sound is short)
    while at < 1_000_000 {
        if data.len() < at + 8 {
            return Head::More;
        }
        let (kind, size, body) = (&data[at..at + 4], long(at + 4) as usize, at + 8);
        if kind == b"data" {
            return format.map_or(Head::Bad, |f| Head::Good(f, body));
        }
        if kind == b"fmt " {
            if size < 16 {
                return Head::Bad;
            }
            if data.len() < body + 16 {
                return Head::More;
            }
            let f = Format { channels: word(body + 2), rate: long(body + 4) };
            // (0xfffe: the longer way to say the same)
            if !matches!(word(body), 1 | 0xfffe) || word(body + 14) != 16 || !(1..=2).contains(&f.channels) || !(4000..=192_000).contains(&f.rate) {
                return Head::Bad;
            }
            format = Some(f);
        }
        at = body.saturating_add(size).saturating_add(size % 2);
    }
    Head::Bad
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(bits: u16, extra: bool) -> Vec<u8> {
        let mut d = b"RIFF\xff\xff\xff\xffWAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
        d.extend(22050u32.to_le_bytes());
        d.extend(44100u32.to_le_bytes());
        d.extend([2, 0]);
        d.extend(bits.to_le_bytes());
        if extra {
            d.extend(b"LIST\x03\0\0\0abc\0");
        }
        d.extend(b"data\0\0\0\0");
        d
    }

    #[test]
    fn a_head_is_read_as_it_comes() {
        for extra in [false, true] {
            let d = wav(16, extra);
            assert_eq!(head(&d), Head::Good(Format { channels: 1, rate: 22050 }, d.len()));
            for n in 0..d.len() {
                assert_eq!(head(&d[..n]), Head::More, "{n}");
            }
        }
        assert_eq!(head(&wav(8, false)), Head::Bad);
        assert_eq!(head(b"ID3 is another kind"), Head::Bad);
        assert_eq!(head(b"RIFF\0\0\0\0WAVEdata\0\0\0\0"), Head::Bad);
        assert_eq!(head(b"RIFF\0\0\0\0WAVEjunk\xff\xff\xff\xffxx"), Head::Bad);
        assert_eq!(Format { channels: 2, rate: 48000 }.bytes(100), 19200);
    }
}
