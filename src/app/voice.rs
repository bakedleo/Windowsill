//! Reads answers out, with the voice that is set in Windows.

use crate::app::sys::wide;
use crate::app::ui_queue::{post, Cmd};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::WAIT_TIMEOUT;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_SYNC};
use windows::Win32::Media::Speech::{ISpVoice, SpVoice, SPF_ASYNC, SPF_IS_NOT_XML, SPF_PURGEBEFORESPEAK};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::WaitForSingleObject;

enum Job {
    /// At once, whatever is being said.
    Say(String),
    /// After what is being said; with a short sound first, if it says so.
    Announce(String, bool),
    Hush,
}

/// The thread starts with the first use.
#[derive(Default)]
pub struct Voice {
    tx: Option<Sender<Job>>,
}

impl Voice {
    /// `Cmd::Spoken` follows, also when it does not work.
    pub fn say(&mut self, text: &str) {
        self.send(Job::Say(text.into()));
    }

    pub fn announce(&mut self, text: &str, chime: bool) {
        self.send(Job::Announce(text.into(), chime));
    }

    fn send(&mut self, j: Job) {
        let tx = self.tx.get_or_insert_with(|| {
            let (tx, rx) = channel();
            std::thread::Builder::new().name("windowsill-voice".into()).spawn(move || run(&rx)).expect("a thread");
            tx
        });
        let _ = tx.send(j);
    }

    pub fn hush(&self) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(Job::Hush);
        }
    }
}

fn run(rx: &Receiver<Job>) {
    let made: windows::core::Result<ISpVoice> = unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&SpVoice, None, CLSCTX_ALL)
    };
    let mut speaking = false;
    loop {
        // (while it speaks: whether it is done, or should stop)
        let next = if speaking { rx.recv_timeout(Duration::from_millis(60)) } else { rx.recv().map_err(|_| RecvTimeoutError::Disconnected) };
        match next {
            Ok(job) => {
                let (text, chime, after) = match job {
                    Job::Say(t) => (t, false, false),
                    Job::Announce(t, chime) => (t, chime, true),
                    Job::Hush => (String::new(), false, false),
                };
                let wants = !text.is_empty();
                if !wants && !speaking {
                    continue;
                }
                let first = if after { 0 } else { SPF_PURGEBEFORESPEAK.0 };
                let flags = (SPF_ASYNC.0 | SPF_IS_NOT_XML.0 | first) as u32;
                if chime && !speaking && !crate::app::notes::RINGS.load(std::sync::atomic::Ordering::Relaxed) {
                    unsafe {
                        let _ = PlaySoundW(w!("Notification.Default"), None, SND_ALIAS | SND_SYNC);
                    }
                }
                let w = wide(&text);
                let r = made.as_ref().map_err(|e| e.clone()).and_then(|v| unsafe { v.Speak(PCWSTR(w.as_ptr()), flags, None) });
                if let Err(e) = &r {
                    log::warn!("this cannot be read out: {e}");
                    if after {
                        post(Cmd::Tell("Announcement".into(), text.clone()));
                    }
                }
                speaking = wants && r.is_ok();
                if wants && !speaking {
                    post(Cmd::Spoken);
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                if made.as_ref().map_or(true, done) {
                    speaking = false;
                    post(Cmd::Spoken);
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Whether everything was said.
fn done(v: &ISpVoice) -> bool {
    unsafe { WaitForSingleObject(v.SpeakCompleteEvent(), 0) != WAIT_TIMEOUT }
}
