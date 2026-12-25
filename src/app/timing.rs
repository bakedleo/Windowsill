//! What comes at its time: timers that ring, notifications that wait while something is full-screen, and
//! announcements that are read out one after the other.

use crate::app::state::{App, Screen};
use crate::app::{panel, sys, toast, tray};
use windowsill::core::chat::Doing;
use windowsill::core::notice::Notice;
use windowsill::core::timers::{self, Do, Over, Row, Timers, Told};

/// More than this are not shown one by one afterwards.
const ONE_BY_ONE: usize = 3;
/// A game that changes the screen is not over yet.
const REALLY_MS: u64 = 3000;

pub enum Waiting {
    Home(Box<Notice>),
    Own { title: String, text: String, launch: String },
}

#[derive(Default)]
pub struct Timing {
    timers: Timers,
    /// What the popup shows of them, to notice when it is no longer right.
    rows: Vec<Row>,
    /// The same for how far the song is.
    song: Option<(u32, u32)>,
    waiting: Vec<Waiting>,
    /// When the full-screen window was first gone.
    clear_since: Option<u64>,
    to_say: Vec<(String, bool)>,
}

impl App {
    // ---------------------------------------------------------------- timers

    pub(super) fn timer_rows(&self) -> Vec<Row> {
        self.timing.timers.rows(sys::mono_ms())
    }

    pub(super) fn timers_came(&mut self, run: &str, all: Vec<Told>, done: &[String]) {
        let over = self.timing.timers.told(run, all, done, sys::mono_ms());
        self.ring(over);
    }

    pub(super) fn forget_timers(&mut self) {
        self.timing.timers.clear();
    }

    pub(super) fn timer_pressed(&mut self, id: &str, what: Do) {
        let online = self.is_online();
        if let Some(m) = self.timing.timers.act(id, what, sys::mono_ms(), online) {
            self.say(m);
        }
    }

    fn ring(&mut self, over: Vec<Over>) {
        for o in over {
            log::info!("a timer is over");
            let clock = chrono::Local::now().format(if sys::twelve_hours() { "%-I:%M %p" } else { "%H:%M" });
            toast::ring(&o.id, &timers::title(&o.name), &format!("Time is up. It is {clock}."), &o.name);
        }
    }

    /// "1 more minute" on one that rang. Home Assistant is told if it can be, so that it can be asked about it.
    pub(super) fn once_more(&mut self, name: &str) {
        if self.is_online() && self.assistant().0 {
            self.say(timers::start(name, 60));
        } else {
            self.timing.timers.start_own(name, 60, sys::mono_ms());
        }
    }

    // ---------------------------------------------------------------- while something is full-screen

    pub(super) fn in_the_way(&self) -> bool {
        self.settings.quiet.full_screen && self.facts.as_ref().is_some_and(|f| f.full_screen == Some(true))
    }

    /// Something has to come out yet, so this PC has to be watched.
    pub(super) fn holds_back(&self) -> bool {
        !self.timing.waiting.is_empty()
    }

    /// A notification of the app itself, now or when nothing is full-screen any more.
    pub(super) fn report(&mut self, title: &str, text: &str, launch: &str) {
        if self.in_the_way() || self.holds_back() {
            self.timing.waiting.push(Waiting::Own { title: title.into(), text: text.into(), launch: launch.into() });
        } else {
            toast::plain(title, text, launch);
        }
    }

    /// One of Home Assistant's. Returns whether it waits.
    pub(super) fn hold_back(&mut self, n: &Notice) -> bool {
        // (the later one with a tag takes the place of the one before)
        if n.tag.is_some() {
            self.never_mind(n.tag.as_deref());
        }
        let wait = !n.critical && (self.in_the_way() || self.holds_back());
        if wait {
            // (read out hours later it would only confuse)
            let n = Notice { aloud: false, only_aloud: false, ..n.clone() };
            self.timing.waiting.push(Waiting::Home(Box::new(n)));
        }
        wait
    }

    /// Takes back what waits: with this tag, or everything.
    pub(super) fn never_mind(&mut self, tag: Option<&str>) {
        self.timing.waiting.retain(|w| tag.is_some() && !matches!(w, Waiting::Home(n) if n.tag.as_deref() == tag));
    }

    fn let_out(&mut self) {
        let all = std::mem::take(&mut self.timing.waiting);
        log::info!("nothing is full-screen any more: {} notifications waited", all.len());
        // (Home Assistant's are in the list under the bell; the app's own are nowhere else)
        let many = all.iter().filter(|w| matches!(w, Waiting::Home(_))).count();
        if many > ONE_BY_ONE {
            toast::plain(&format!("{many} notifications"), "They came while something was full-screen. Click to see them.", "notices:");
        }
        for w in all {
            match w {
                Waiting::Home(_) if many > ONE_BY_ONE => {}
                Waiting::Home(n) => toast::show(*n, None),
                Waiting::Own { title, text, launch } => toast::plain(&title, &text, &launch),
            }
        }
    }

    // ---------------------------------------------------------------- announcements

    pub(super) fn announce(&mut self, text: String, chime: bool) {
        log::info!("an announcement");
        self.timing.to_say.push((text, chime));
        self.speak_up();
    }

    fn speak_up(&mut self) {
        // (the microphone would hear it)
        if self.chat.doing != Doing::Listening {
            for (text, chime) in std::mem::take(&mut self.timing.to_say) {
                self.voice.announce(&text, chime);
            }
        }
    }

    pub(super) fn timing_tick(&mut self, now: u64) {
        let over = self.timing.timers.tick(now, self.is_online());
        self.ring(over);
        let rows = self.timer_rows();
        let song = self.song();
        if rows != self.timing.rows || song != self.timing.song {
            (self.timing.rows, self.timing.song) = (rows, song);
            if panel::is_open() {
                panel::update(self.panel_state());
            }
        }
        if self.holds_back() {
            let locked = self.facts.as_ref().and_then(|f| f.locked) == Some(true);
            if self.in_the_way() || locked {
                self.timing.clear_since = None;
            } else if now >= *self.timing.clear_since.get_or_insert(now) + REALLY_MS {
                self.timing.clear_since = None;
                self.let_out();
            }
        }
        self.speak_up();
    }

    pub(super) fn show_notices(&mut self) {
        self.open_panel(tray::MAIN);
        self.see_notices();
        self.screen = Screen::Notices;
        self.refresh();
    }
}
