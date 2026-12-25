//! The UI thread's command queue. Window procedures and background threads never touch the
//! app state directly: they queue a `Cmd`, and the app handles the queue from the event loop.

use std::cell::RefCell;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Chosen {
    Now,
    Later,
    /// Not at all.
    Skip,
}

#[derive(Debug)]
pub enum Cmd {
    /// A click on a tray icon (its id), with the right mouse button or another one.
    TrayClick {
        icon: u32,
        right: bool,
    },
    /// The app has started.
    Connect,
    /// Chosen in the list of a device's modes.
    Mode {
        device: String,
        mode: String,
    },
    MenuClosed,
    /// The keyboard shortcut of this icon.
    Shortcut(u32),
    /// Something was done with a notification.
    Note(u32, crate::app::notes::Do),
    /// One of Home Assistant's, once its picture is read.
    Notice(Box<windowsill::core::notice::Notice>, Option<std::sync::Arc<crate::app::pictures::Art>>),
    /// A camera that is looked at has a new picture.
    Frame(std::sync::Arc<crate::app::pictures::Art>),
    /// Its video cannot be shown on this PC.
    NoVideo(u32),
    /// Something was pressed on the window of a camera.
    Camera(isize, crate::app::camwin::Btn),
    /// Its sound is to be louder, or not as loud.
    CameraVolume(isize, bool),
    /// A snapshot of it was written, and is to be copied.
    Snapped(isize, Result<crate::app::camwin::Copied, String>),
    /// From another thread: title and text for a notification.
    Tell(String, String),
    /// Another start of the program asks this one to show itself.
    ShowSettings,
    /// Windows changed its theme or accent colour.
    ThemeChanged,
    Resumed,
    Panel(crate::app::panel::Act),
    Net {
        run: u64,
        msg: crate::app::net::NetMsg,
    },
    /// What this PC knows about itself has changed.
    PcFacts(Box<windowsill::core::pc::Facts>),
    /// Home Assistant asks this PC to do something.
    PcAsked {
        seq: i64,
        action: String,
        data: serde_json::Value,
    },
    PcDone {
        seq: Option<i64>,
        error: Option<String>,
    },
    /// About the background service.
    Service(crate::app::service::Msg),
    /// A button of the countdown.
    Countdown(Chosen),
    /// Test hook: what this PC says about itself.
    Pretend(String),
    Paired {
        address: String,
        result: Result<crate::app::net::PairDone, String>,
    },
    /// A file for the setup was chosen, to write or to read.
    SetupFile {
        save: bool,
        file: std::path::PathBuf,
    },
    Update(crate::app::updater::UpdateMsg),
    Ui(crate::app::ui::UiAct),
    /// The microphone cannot be used, and why; None: it works again.
    Mic(Option<String>),
    /// How loud the user speaks, 0 to 100.
    Level(u8),
    /// "Okay Nabu" was said.
    Woken,
    /// The answer was read out.
    Spoken,
    Tick,
    Quit,
}

thread_local! {
    static QUEUE: RefCell<Vec<Cmd>> = const { RefCell::new(Vec::new()) };
    static SCHEDULED: RefCell<bool> = const { RefCell::new(false) };
    static HANDLER: RefCell<Option<Box<dyn FnMut(Cmd)>>> = const { RefCell::new(None) };
}

pub fn set_handler(h: Box<dyn FnMut(Cmd)>) {
    HANDLER.with(|x| *x.borrow_mut() = Some(h));
}

/// Queues a command (UI thread only).
pub fn push(c: Cmd) {
    QUEUE.with(|q| q.borrow_mut().push(c));
    let need = SCHEDULED.with(|s| !std::mem::replace(&mut *s.borrow_mut(), true));
    if need {
        let _ = slint::invoke_from_event_loop(drain);
    }
}

/// Queues a command from any thread.
pub fn post(c: Cmd) {
    let _ = slint::invoke_from_event_loop(move || push(c));
}

fn drain() {
    SCHEDULED.with(|s| *s.borrow_mut() = false);
    // re-entered while the handler runs (a modal loop): the outer drain does the rest
    let Some(mut h) = HANDLER.with(|h| h.borrow_mut().take()) else {
        return;
    };
    loop {
        let batch: Vec<Cmd> = QUEUE.with(|q| std::mem::take(&mut *q.borrow_mut()));
        if batch.is_empty() {
            break;
        }
        batch.into_iter().for_each(&mut h);
    }
    HANDLER.with(|x| *x.borrow_mut() = Some(h));
}
