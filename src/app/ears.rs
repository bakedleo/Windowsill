//! The microphone. It is on only while a question is spoken, or while the user has "Okay Nabu" on. What is heard
//! goes to Home Assistant only during a question; until then it stays on this thread and is forgotten at once.

use crate::app::net::Sounds;
use crate::app::ui_queue::{post, Cmd};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use windows::core::PWSTR;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windowsill::core::wake::features::RATE;
use windowsill::core::wake::{Ear, OKAY_NABU};

/// How often it is looked what the microphone has heard.
const PAUSE: Duration = Duration::from_millis(80);
/// After the words were heard, what follows is kept for the question for this long.
const HOLD: Duration = Duration::from_secs(3);
/// After the microphone could not be had for "Okay Nabu".
const AGAIN: Duration = Duration::from_secs(15);
/// Whether Windows uses another microphone by now.
const LOOK: Duration = Duration::from_secs(8);

#[derive(Default)]
struct Want {
    wake: bool,
    /// A question is being spoken.
    talk: Option<Sounds>,
    /// The words were just heard, and the question has not begun yet: since when, and what was said so far.
    held: Option<(Instant, Vec<i16>)>,
}

impl Want {
    fn any(&self) -> bool {
        self.wake || self.talk.is_some()
    }
}

type Shared = Arc<(Mutex<Want>, Condvar)>;

/// The thread starts with the first use.
#[derive(Default)]
pub struct Ears {
    shared: Option<Shared>,
}

fn lock(s: &Shared) -> MutexGuard<'_, Want> {
    s.0.lock().unwrap_or_else(|e| e.into_inner())
}

impl Ears {
    fn tell(&mut self, f: impl FnOnce(&mut Want)) {
        let s = self.shared.get_or_insert_with(|| {
            let s: Shared = Default::default();
            let t = s.clone();
            std::thread::Builder::new().name("windowsill-ears".into()).spawn(move || run(&t)).expect("a thread");
            s
        });
        f(&mut lock(s));
        s.1.notify_all();
    }

    /// Listen for the words, or not.
    pub fn wake(&mut self, on: bool) {
        if on != self.shared.as_ref().is_some_and(|s| lock(s).wake) {
            self.tell(|w| {
                w.wake = on;
                w.held = None;
            });
        }
    }

    /// Passes on what is said from now on, and what was said since the words.
    pub fn talk(&mut self, to: Sounds) {
        self.tell(|w| w.talk = Some(to));
    }

    /// The question is over; `last`: Home Assistant does not know yet.
    pub fn hush(&mut self, last: bool) {
        if self.shared.is_some() {
            self.tell(|w| {
                if let Some(t) = w.talk.take().filter(|_| last) {
                    t.send(vec![]);
                }
                w.held = None;
            });
        }
    }
}

enum Source {
    Real {
        client: IAudioClient,
        capture: IAudioCaptureClient,
        id: String,
        all: IMMDeviceEnumerator,
    },
    /// Test hook: WINDOWSILL_MIC names a file to hear instead (a WAV with 16 kHz, 16 bits, mono).
    File {
        sound: Vec<i16>,
        at: usize,
        since: Instant,
    },
}

unsafe fn device(all: &IMMDeviceEnumerator) -> windows::core::Result<(IMMDevice, String)> {
    let d = all.GetDefaultAudioEndpoint(eCapture, eConsole)?;
    let id: PWSTR = d.GetId()?;
    let name = id.to_string().unwrap_or_default();
    CoTaskMemFree(Some(id.0 as *const _));
    Ok((d, name))
}

impl Source {
    fn open() -> windows::core::Result<Source> {
        if let Some(file) = std::env::var_os("WINDOWSILL_MIC") {
            let data = std::fs::read(file)?;
            let sound = data.get(44..).unwrap_or_default().chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
            return Ok(Source::File { sound, at: 0, since: Instant::now() });
        }
        unsafe {
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let (d, id) = device(&all)?;
            let client: IAudioClient = d.Activate(CLSCTX_ALL, None)?;
            // (Windows turns what the microphone gives into this)
            let format = WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_PCM as u16,
                nChannels: 1,
                nSamplesPerSec: RATE as u32,
                nAvgBytesPerSec: RATE as u32 * 2,
                nBlockAlign: 2,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            // room for two seconds, in units of 100 ns
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, 20_000_000, 0, &format, None)?;
            let capture: IAudioCaptureClient = client.GetService()?;
            client.Start()?;
            Ok(Source::Real { client, capture, id, all })
        }
    }

    /// What was heard since the last time.
    fn read(&mut self, out: &mut Vec<i16>) -> windows::core::Result<()> {
        match self {
            Source::File { sound, at, since } => {
                let to = (since.elapsed().as_millis() as usize * RATE / 1000).max(*at);
                out.extend((*at..to).map(|i| sound.get(i).copied().unwrap_or(0)));
                *at = to;
            }
            Source::Real { capture, .. } => unsafe {
                while capture.GetNextPacketSize()? > 0 {
                    let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
                    capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                    if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                        out.resize(out.len() + frames as usize, 0);
                    } else {
                        out.extend_from_slice(std::slice::from_raw_parts(data as *const i16, frames as usize));
                    }
                    capture.ReleaseBuffer(frames)?;
                }
            },
        }
        Ok(())
    }

    fn still_the_one(&self) -> bool {
        match self {
            Source::Real { id, all, .. } => unsafe { device(all) }.map_or(true, |d| d.1 == *id),
            Source::File { .. } => true,
        }
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        if let Source::Real { client, .. } = self {
            unsafe {
                let _ = client.Stop();
            }
        }
    }
}

fn explain(e: &windows::core::Error) -> &'static str {
    match e.code().0 as u32 {
        // access denied; not found
        0x8007_0005 => "Windows does not let apps use the microphone. Allow it in the settings of Windows, under Privacy & security, Microphone",
        0x8007_0490 => "This PC has no microphone",
        0x8889_000A => "Another program has the microphone to itself",
        _ => "The microphone does not work",
    }
}

/// How loud it is, 0 to 100, as it feels.
fn loudness(sound: &[i16]) -> u8 {
    let sum: f32 = sound.iter().map(|s| (*s as f32).powi(2)).sum();
    let db = 10.0 * (sum / sound.len().max(1) as f32 / 1.0737e9 + 1e-9).log10();
    ((db + 55.0) * 2.5).clamp(0.0, 100.0) as u8
}

fn bytes(sound: &[i16]) -> Vec<u8> {
    sound.iter().flat_map(|s| s.to_le_bytes()).collect()
}

fn run(shared: &Shared) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut ear = None;
    // (the same trouble is told once)
    let mut told = false;
    loop {
        {
            let mut w = lock(shared);
            while !w.any() {
                w = shared.1.wait(w).unwrap_or_else(|e| e.into_inner());
            }
        }
        let why = match Source::open() {
            Ok(s) => {
                if std::mem::take(&mut told) {
                    post(Cmd::Mic(None));
                }
                listen(shared, s, &mut ear)
            }
            Err(e) => Some(e),
        };
        let Some(e) = why else {
            continue;
        };
        log::warn!("the microphone: {e}");
        let mut w = lock(shared);
        w.held = None;
        if w.talk.take().is_some() || !told {
            told = true;
            post(Cmd::Mic(Some(explain(&e).into())));
        }
        // (a question does not wait)
        let _w = shared.1.wait_timeout_while(w, AGAIN, |w| w.wake && w.talk.is_none());
    }
}

/// Until nobody needs the microphone any more, or it fails.
fn listen(shared: &Shared, mut source: Source, ear: &mut Option<Ear>) -> Option<windows::core::Error> {
    log::info!("the microphone is on");
    if let Some(e) = ear {
        e.reset();
    }
    let mut looked = Instant::now();
    let mut sound = vec![];
    let end = loop {
        std::thread::sleep(PAUSE);
        sound.clear();
        if let Err(e) = source.read(&mut sound) {
            break Some(e);
        }
        let mut w = lock(shared);
        if !w.any() {
            break None;
        }
        if looked.elapsed() > LOOK {
            looked = Instant::now();
            if !source.still_the_one() {
                break None;
            }
        }
        if w.talk.is_some() {
            let mut said = w.held.take().map(|h| h.1).unwrap_or_default();
            said.extend_from_slice(&sound);
            // (Home Assistant takes small pieces)
            if let Some(t) = &w.talk {
                said.chunks(RATE / 10).for_each(|c| t.send(bytes(c)));
            }
            post(Cmd::Level(loudness(&sound)));
            if let Some(e) = ear {
                e.reset();
            }
        } else if let Some((since, said)) = &mut w.held {
            said.extend_from_slice(&sound);
            if since.elapsed() > HOLD {
                w.held = None;
            }
        } else if w.wake {
            drop(w);
            if ear.is_none() {
                *ear = Ear::new(&OKAY_NABU);
            }
            if ear.as_mut().is_some_and(|e| e.hear(&sound)) {
                log::info!("woken by {}", OKAY_NABU.name);
                let mut w = lock(shared);
                if w.wake {
                    w.held = Some((Instant::now(), vec![]));
                    post(Cmd::Woken);
                }
            }
        }
    };
    log::info!("the microphone is off");
    end
}
