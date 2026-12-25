//! Sound that is being played, handed to Windows piece by piece.

use std::collections::VecDeque;
use std::time::{Duration, Instant};
use windows::core::PSTR;
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::{MMTIME, TIME_SAMPLES};
use windowsill::core::wav::Format;

/// Dropping it stops the sound.
pub struct Out {
    to: HWAVEOUT,
    pub format: Format,
    /// Windows reads them until it marks them as done: neither may move until then.
    pieces: VecDeque<(Box<WAVEHDR>, Vec<u8>)>,
    /// Frames handed on so far. (Windows counts in 32 bits, too, and begins again at 0.)
    given: u32,
    test: Option<Tape>,
}

/// Test hook, for a PC without speakers: WINDOWSILL_TAPE is a file that gets the sound instead, at the same pace.
struct Tape {
    file: std::fs::File,
    /// When what was handed on so far would be over.
    end: Instant,
}

const HEADER: u32 = std::mem::size_of::<WAVEHDR>() as u32;

impl Out {
    pub fn open(format: Format) -> Result<Out, String> {
        if let Some(file) = std::env::var_os("WINDOWSILL_TAPE").and_then(|f| std::fs::OpenOptions::new().create(true).append(true).open(f).ok()) {
            return Ok(Out { to: HWAVEOUT::default(), format, pieces: VecDeque::new(), given: 0, test: Some(Tape { file, end: Instant::now() }) });
        }
        let frame = format.frame() as u32;
        let f = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: format.channels,
            nSamplesPerSec: format.rate,
            nAvgBytesPerSec: format.rate * frame,
            nBlockAlign: frame as u16,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let mut to = HWAVEOUT::default();
        match unsafe { waveOutOpen(Some(&mut to), WAVE_MAPPER, &f, 0, 0, CALLBACK_NULL) } {
            0 => Ok(Out { to, format, pieces: VecDeque::new(), given: 0, test: None }),
            e => Err(format!("error {e}")),
        }
    }

    /// One more piece, of whole frames. False: it does not work any more.
    pub fn put(&mut self, mut sound: Vec<u8>) -> bool {
        self.tidy();
        let n = sound.len();
        if let Some(t) = &mut self.test {
            log::info!("sound: {} ms, {} ms before", n * 1000 / self.format.bytes(1000), t.end.saturating_duration_since(Instant::now()).as_millis());
            t.end = t.end.max(Instant::now()) + Duration::from_secs_f64(n as f64 / self.format.bytes(1000) as f64);
            return std::io::Write::write_all(&mut t.file, &sound).is_ok();
        }
        let mut head = Box::new(WAVEHDR { lpData: PSTR(sound.as_mut_ptr()), dwBufferLength: n as u32, ..Default::default() });
        unsafe {
            if waveOutPrepareHeader(self.to, &mut *head, HEADER) != 0 {
                return false;
            }
            let e = waveOutWrite(self.to, &mut *head, HEADER);
            if e != 0 {
                waveOutUnprepareHeader(self.to, &mut *head, HEADER);
                log::warn!("the sound broke off: error {e}");
                return false;
            }
        }
        self.pieces.push_back((head, sound));
        self.given = self.given.wrapping_add((n / self.format.frame()) as u32);
        true
    }

    /// So many milliseconds were handed on and are still to be heard.
    pub fn ahead(&mut self) -> f64 {
        if self.is_done() {
            return 0.0;
        }
        if let Some(t) = &self.test {
            return t.end.saturating_duration_since(Instant::now()).as_secs_f64() * 1000.0;
        }
        let mut t = MMTIME { wType: TIME_SAMPLES, ..Default::default() };
        let left = unsafe {
            // (a device may answer in another unit than it was asked for)
            if waveOutGetPosition(self.to, &mut t, std::mem::size_of::<MMTIME>() as u32) == 0 && t.wType == TIME_SAMPLES {
                self.given.wrapping_sub(t.u.sample)
            } else {
                (self.pieces.iter().map(|p| p.1.len()).sum::<usize>() / self.format.frame()) as u32
            }
        };
        left as f64 * 1000.0 / self.format.rate as f64
    }

    fn tidy(&mut self) {
        // (Windows changes it behind our back)
        while self.pieces.front().is_some_and(|p| unsafe { std::ptr::read_volatile(std::ptr::addr_of!(p.0.dwFlags)) } & WHDR_DONE != 0) {
            if let Some((mut head, _sound)) = self.pieces.pop_front() {
                unsafe { waveOutUnprepareHeader(self.to, &mut *head, HEADER) };
            }
        }
    }

    pub fn is_done(&mut self) -> bool {
        self.tidy();
        self.test.as_ref().map_or(self.pieces.is_empty(), |t| t.end <= Instant::now())
    }
}

impl Drop for Out {
    fn drop(&mut self) {
        if self.test.is_some() {
            return;
        }
        unsafe {
            waveOutReset(self.to);
            for (head, _) in &mut self.pieces {
                waveOutUnprepareHeader(self.to, &mut **head, HEADER);
            }
            waveOutClose(self.to);
        }
    }
}
