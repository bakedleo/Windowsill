//! Reads answers and announcements out: with the voice of Home Assistant's assistant, or with the one that is
//! set in Windows when that does not come.

use crate::app::sys::wide;
use crate::app::ui_queue::{post, Cmd};
use std::collections::VecDeque;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::WAIT_TIMEOUT;
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::Speech::{ISpVoice, SpVoice, SPF_ASYNC, SPF_IS_NOT_XML, SPF_PURGEBEFORESPEAK};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::WaitForSingleObject;
use windowsill::core::wav::{self, Format, Head};

/// So long the sound from Home Assistant may keep one waiting.
const PATIENCE: Duration = Duration::from_secs(10);
const LOOK: Duration = Duration::from_millis(40);
/// It begins with so much of it, and hands it on in pieces of the same length.
const PIECE_MS: usize = 200;

enum Job {
    /// `after`: when everything before it was said. Else at once.
    Say {
        text: String,
        sound: Option<u32>,
        chime: bool,
        after: bool,
    },
    Sound(u32, Vec<u8>),
    /// All of it came, or none will.
    Over(u32, bool),
    /// Home Assistant is gone.
    Lost,
    Hush,
}

/// The thread starts with the first use.
#[derive(Default)]
pub struct Voice {
    tx: Option<Sender<Job>>,
}

impl Voice {
    /// `Cmd::Spoken` follows, also when it does not work. `sound`: under this number it comes from Home Assistant.
    pub fn say(&mut self, text: &str, sound: Option<u32>) {
        self.start(Job::Say { text: text.into(), sound, chime: false, after: false });
    }

    /// After what is being said; with a short sound first, if it says so.
    pub fn announce(&mut self, text: &str, sound: Option<u32>, chime: bool) {
        self.start(Job::Say { text: text.into(), sound, chime, after: true });
    }

    fn start(&mut self, j: Job) {
        self.tx.get_or_insert_with(|| {
            let (tx, rx) = channel();
            std::thread::Builder::new().name("windowsill-voice".into()).spawn(move || Thread::new().run(&rx)).expect("a thread");
            tx
        });
        self.tell(j);
    }

    fn tell(&self, j: Job) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(j);
        }
    }

    pub fn sound(&self, seq: u32, data: Vec<u8>) {
        self.tell(Job::Sound(seq, data));
    }

    pub fn over(&self, seq: u32, good: bool) {
        self.tell(Job::Over(seq, good));
    }

    pub fn lost(&self) {
        self.tell(Job::Lost);
    }

    pub fn hush(&self) {
        self.tell(Job::Hush);
    }
}

/// Something to say.
struct Words {
    text: String,
    sound: Option<u32>,
    chime: bool,
    announced: bool,
    data: Vec<u8>,
    over: Option<bool>,
    /// When something of it came last.
    heard: Instant,
}

enum Now {
    Nothing,
    Windows,
    /// How much of it was handed on.
    Home(Out, usize),
}

struct Thread {
    windows: windows::core::Result<ISpVoice>,
    /// The first is the one that is being said.
    all: VecDeque<Words>,
    now: Now,
    ended: Option<Instant>,
}

impl Thread {
    fn new() -> Thread {
        let windows = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            CoCreateInstance(&SpVoice, None, CLSCTX_ALL)
        };
        Thread { windows, all: VecDeque::new(), now: Now::Nothing, ended: None }
    }

    fn run(mut self, rx: &Receiver<Job>) {
        loop {
            let next = if self.all.is_empty() { rx.recv().map_err(|_| RecvTimeoutError::Disconnected) } else { rx.recv_timeout(LOOK) };
            match next {
                Ok(job) => self.take(job),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            self.go_on();
        }
    }

    fn take(&mut self, job: Job) {
        match job {
            Job::Say { text, sound, chime, after } => {
                if !after {
                    self.hush();
                }
                self.all.push_back(Words { text, sound, chime, announced: after, data: vec![], over: None, heard: Instant::now() });
            }
            Job::Sound(seq, data) => {
                if let Some(w) = self.all.iter_mut().find(|w| w.sound == Some(seq)) {
                    w.data.extend(data);
                    w.heard = Instant::now();
                }
            }
            Job::Over(seq, good) => {
                if let Some(w) = self.all.iter_mut().find(|w| w.sound == Some(seq)) {
                    w.over = Some(good);
                }
            }
            Job::Lost => self.all.iter_mut().for_each(|w| w.over = w.over.or(Some(false))),
            Job::Hush => self.hush(),
        }
    }

    fn hush(&mut self) {
        if let (Now::Windows, Ok(v)) = (&self.now, &self.windows) {
            unsafe {
                let _ = v.Speak(PCWSTR::null(), (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0) as u32, None);
            }
        }
        // (dropping a sound stops it)
        self.now = Now::Nothing;
        self.all.clear();
    }

    fn go_on(&mut self) {
        let Some(w) = self.all.front_mut() else {
            return;
        };
        let done = match &mut self.now {
            Now::Nothing => return self.begin(),
            Now::Windows => self.windows.as_ref().map_or(true, said),
            Now::Home(out, given) => {
                let late = w.over.is_none() && w.heard.elapsed() > PATIENCE;
                let whole = w.over.is_some() || late;
                let good = out.feed(&w.data, given, whole);
                !good || whole && out.is_done()
            }
        };
        if done {
            self.end();
        }
    }

    fn end(&mut self) {
        self.now = Now::Nothing;
        self.all.pop_front();
        self.ended = Some(Instant::now());
        // (nobody waits for the end of an announcement but one that listens again after an answer)
        post(Cmd::Spoken);
    }

    /// The next one, as soon as it is clear with which voice.
    fn begin(&mut self) {
        let Some(w) = self.all.front() else {
            return;
        };
        let head = if w.sound.is_some() { wav::head(&w.data) } else { Head::Bad };
        let from_home = match head {
            Head::Good(f, at) if w.data.len() >= at + f.bytes(PIECE_MS) || w.over == Some(true) && w.data.len() > at => Some((f, at)),
            Head::Bad => None,
            _ if w.over.is_some() || w.heard.elapsed() > PATIENCE => None,
            _ => return,
        };
        let chime = w.chime && self.ended.is_none_or(|e| e.elapsed() > Duration::from_secs(1));
        if chime && !crate::app::notes::RINGS.load(std::sync::atomic::Ordering::Relaxed) {
            unsafe {
                let _ = PlaySoundW(w!("Notification.Default"), None, SND_ALIAS | SND_SYNC);
            }
        }
        if let Some((f, at)) = from_home {
            match Out::open(f) {
                Ok(out) => {
                    self.now = Now::Home(out, at);
                    return;
                }
                Err(e) => log::warn!("the sound from Home Assistant cannot be played: {e}"),
            }
        } else if w.sound.is_some() {
            log::info!("Home Assistant's voice did not come: Windows reads it out");
        }
        let text = wide(&w.text);
        let flags = (SPF_ASYNC.0 | SPF_IS_NOT_XML.0) as u32;
        match self.windows.as_ref().map_err(|e| e.clone()).and_then(|v| unsafe { v.Speak(PCWSTR(text.as_ptr()), flags, None) }) {
            Ok(()) => self.now = Now::Windows,
            Err(e) => {
                log::warn!("this cannot be read out: {e}");
                if w.announced {
                    post(Cmd::Tell("Announcement".into(), w.text.clone()));
                }
                self.end();
            }
        }
    }
}

/// Whether Windows said everything.
fn said(v: &ISpVoice) -> bool {
    unsafe { WaitForSingleObject(v.SpeakCompleteEvent(), 0) != WAIT_TIMEOUT }
}

/// Sound that is being played. Dropping it stops it.
struct Out {
    to: HWAVEOUT,
    format: Format,
    /// Windows reads them until it marks them as done: neither may move until then.
    pieces: VecDeque<(Box<WAVEHDR>, Vec<u8>)>,
}

const HEADER: u32 = std::mem::size_of::<WAVEHDR>() as u32;

impl Out {
    fn open(format: Format) -> Result<Out, String> {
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
            0 => Ok(Out { to, format, pieces: VecDeque::new() }),
            e => Err(format!("error {e}")),
        }
    }

    /// Hands on what is there from `given` on. `whole`: nothing more will come. False: it does not work any more.
    fn feed(&mut self, data: &[u8], given: &mut usize, whole: bool) -> bool {
        self.tidy();
        let piece = self.format.bytes(PIECE_MS);
        loop {
            let n = (data.len() - *given).min(piece);
            let n = n - n % self.format.frame();
            if n == 0 || n < piece && !whole {
                return true;
            }
            let mut sound = data[*given..*given + n].to_vec();
            let mut head = Box::new(WAVEHDR { lpData: windows::core::PSTR(sound.as_mut_ptr()), dwBufferLength: n as u32, ..Default::default() });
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
            *given += n;
        }
    }

    fn tidy(&mut self) {
        // (Windows changes it behind our back)
        while self.pieces.front().is_some_and(|p| unsafe { std::ptr::read_volatile(std::ptr::addr_of!(p.0.dwFlags)) } & WHDR_DONE != 0) {
            if let Some((mut head, _sound)) = self.pieces.pop_front() {
                unsafe { waveOutUnprepareHeader(self.to, &mut *head, HEADER) };
            }
        }
    }

    fn is_done(&mut self) -> bool {
        self.tidy();
        self.pieces.is_empty()
    }
}

impl Drop for Out {
    fn drop(&mut self) {
        unsafe {
            waveOutReset(self.to);
            for (head, _) in &mut self.pieces {
                waveOutUnprepareHeader(self.to, &mut **head, HEADER);
            }
            waveOutClose(self.to);
        }
    }
}
