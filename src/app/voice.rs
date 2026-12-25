//! Reads answers out, with the voice that is set in Windows.

use crate::app::sys::wide;
use crate::app::ui_queue::{post, Cmd};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;
use windows::core::PCWSTR;
use windows::Win32::Foundation::WAIT_TIMEOUT;
use windows::Win32::Media::Speech::{ISpVoice, SpVoice, SPF_ASYNC, SPF_IS_NOT_XML, SPF_PURGEBEFORESPEAK};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::WaitForSingleObject;

/// The thread starts with the first use. An empty text makes it stop.
#[derive(Default)]
pub struct Voice {
    tx: Option<Sender<String>>,
}

impl Voice {
    /// `Cmd::Spoken` follows, also when it does not work.
    pub fn say(&mut self, text: &str) {
        let tx = self.tx.get_or_insert_with(|| {
            let (tx, rx) = channel();
            std::thread::Builder::new().name("windowsill-voice".into()).spawn(move || run(&rx)).expect("a thread");
            tx
        });
        let _ = tx.send(text.into());
    }

    pub fn hush(&self) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(String::new());
        }
    }
}

fn run(rx: &Receiver<String>) {
    let made: windows::core::Result<ISpVoice> = unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&SpVoice, None, CLSCTX_ALL)
    };
    let flags = (SPF_ASYNC.0 | SPF_IS_NOT_XML.0 | SPF_PURGEBEFORESPEAK.0) as u32;
    let mut speaking = false;
    loop {
        // (while it speaks: whether it is done, or should stop)
        let next = if speaking { rx.recv_timeout(Duration::from_millis(60)) } else { rx.recv().map_err(|_| RecvTimeoutError::Disconnected) };
        match next {
            Ok(text) => {
                let wants = !text.is_empty();
                if !wants && !speaking {
                    continue;
                }
                let w = wide(&text);
                let r = made.as_ref().map_err(|e| e.clone()).and_then(|v| unsafe { v.Speak(PCWSTR(w.as_ptr()), flags, None) });
                if let Err(e) = &r {
                    log::warn!("the answer cannot be read out: {e}");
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
