//! Talking to Home Assistant's assistant: by text, with the microphone, and after "Okay Nabu".

use crate::app::field;
use crate::app::panel::{self, Talk};
use crate::app::state::{App, Screen};
use crate::app::ui::s;
use crate::app::{sys, tray};
use crate::SettingsWindow;
use windowsill::core::chat::{ideas, Doing, News, Then};
use windowsill::core::protocol;
use windowsill::core::settings::Bar;

/// The number of its shortcut, among those of the icons.
pub const SHORTCUT: u32 = 2;
/// A popup that came by itself goes away again this long after the last word.
const LINGER_MS: u64 = 8000;

/// What the settings page tells the user to do when Home Assistant keeps the assistant from this PC.
const NOT_ALLOWED: &str =
    "Home Assistant does not let this PC use its assistant yet. Turn it on there, under Settings > Devices & services > Windowsill, in the menu of this PC: Change PC.";
const TOO_OLD: &str = "The Windowsill integration in Home Assistant is too old for this. Update it there first.";

#[derive(Debug, Clone)]
pub enum Set {
    Aloud(bool),
    HomeVoice(bool),
    Wake(bool),
    Muted(bool),
    /// Off, above the tiles, below them.
    Bar(i32),
}

impl App {
    /// Whether it can be asked at all, and with the microphone.
    pub(super) fn assistant(&self) -> (bool, bool) {
        if self.settings.paired() {
            self.offer
        } else {
            (false, false)
        }
    }

    /// The text box among the tiles, if there is one.
    pub(super) fn bar(&self) -> Option<Bar> {
        Some(self.settings.assistant.bar).filter(|b| *b != Bar::Off && self.assistant().0)
    }

    /// None: it does not wait for "Okay Nabu". Else whether it is muted.
    pub(super) fn mute(&self) -> Option<bool> {
        (self.settings.assistant.wake && self.assistant().1).then_some(self.settings.assistant.muted)
    }

    pub(super) fn talk_view(&self) -> Talk {
        let ideas = if self.chat.lines.is_empty() && self.chat.doing == Doing::Nothing {
            let tiles = self.settings.popup.tiles().filter_map(|t| Some((t.device.clone(), self.home.device(&t.device)?)));
            let named: Vec<_> = tiles.map(|(id, d)| (self.name_of(&id, &d), d)).collect();
            ideas(named.iter().map(|(n, d)| (n.clone(), d)))
        } else {
            vec![]
        };
        Talk { lines: self.chat.lines.clone(), doing: self.chat.doing, hearing: self.chat.hearing.clone(), voice: self.assistant().1, ideas }
    }

    /// Turns the listening for the words on or off, after anything it depends on has changed.
    pub(super) fn set_ears(&mut self) {
        // (nobody sees an answer on a locked PC, and nobody should open a door from there)
        let locked = self.facts.as_ref().and_then(|f| f.locked) == Some(true);
        let on = self.mute() == Some(false) && self.is_online() && !locked && hears();
        self.ears.wake(on);
    }

    pub(super) fn offered(&mut self, on: bool, voice: bool) {
        let shortcut = self.offer.0 != on;
        self.offer = (on, voice);
        if shortcut {
            self.set_shortcuts();
        }
        if !on && self.screen == Screen::Assistant {
            self.stop_talking();
            self.screen = Screen::Grid;
        }
    }

    /// From the popup: its page. `at_once`: opened by its shortcut.
    pub(super) fn open_assistant(&mut self, at_once: bool) {
        if !self.assistant().0 {
            return;
        }
        // (whether it can be used may have changed in Home Assistant)
        self.say(protocol::assist());
        if at_once {
            if self.screen == Screen::Assistant && panel::is_active() {
                self.leave_assistant();
                return self.close_panel();
            }
            self.open_panel(tray::MAIN);
        }
        self.screen = Screen::Assistant;
        self.refresh();
        field::focus();
    }

    /// Somebody said the words.
    pub(super) fn woken(&mut self) {
        if self.mute() != Some(false) || !self.is_online() {
            return;
        }
        self.screen = Screen::Assistant;
        self.listen(false);
        if !panel::is_open() {
            self.linger = Some(None);
            (self.note, self.ask) = (None, None);
            panel::show(self.panel_state(), tray::MAIN, None, true);
        }
        self.refresh();
    }

    pub(super) fn ask_assistant(&mut self, typed: String) {
        let text = if typed.is_empty() { field::take() } else { typed };
        if text.trim().is_empty() || !self.is_online() {
            // (nothing is lost)
            return field::set(&text);
        }
        // (it may have been typed among the tiles)
        self.screen = Screen::Assistant;
        self.stop_talking();
        if let Some(m) = self.chat.ask(&text) {
            self.say(m);
        }
    }

    /// The microphone button: starts, or says that everything was said, or gives up.
    pub(super) fn mic_button(&mut self) {
        if self.screen != Screen::Assistant {
            self.screen = Screen::Assistant;
            return self.listen(false);
        }
        match self.chat.doing {
            Doing::Nothing => self.listen(false),
            Doing::Listening => {
                self.chat.listened();
                self.ears.hush(true);
            }
            Doing::Thinking => self.stop_talking(),
        }
    }

    /// `asked`: by the assistant, and not by the user.
    fn listen(&mut self, asked: bool) {
        if !self.is_online() || !self.assistant().1 {
            return;
        }
        if self.chat.doing != Doing::Nothing {
            self.stop_talking();
        }
        self.hush();
        self.follow_up = false;
        let m = if asked { self.chat.listen_on() } else { self.chat.listen() };
        self.say(m);
        if let Some(l) = self.link.as_ref().filter(|_| hears()) {
            self.ears.talk(l.sounds());
        }
    }

    /// Ends whatever is going on: a question, or an answer that is read out.
    pub(super) fn stop_talking(&mut self) {
        self.follow_up = false;
        self.hush();
        if let Some(m) = self.chat.stop() {
            self.ears.hush(false);
            self.say(m);
        }
    }

    /// The page is left: nobody waits for the microphone any more. (A typed question gets its answer.)
    pub(super) fn leave_assistant(&mut self) {
        if self.chat.doing == Doing::Listening {
            self.stop_talking();
        }
        self.hush();
        (self.linger, self.follow_up) = (None, false);
    }

    /// Under which number the sound of it comes from Home Assistant, if that is to say it.
    pub(super) fn home_voice(&mut self, text: &str) -> Option<u32> {
        if !(self.speaks && self.assistant().0 && self.settings.assistant.home_voice && self.is_online()) {
            return None;
        }
        let seq = self.next_seq() as u32;
        self.say(protocol::speak(seq, text)?);
        Some(seq)
    }

    fn read_out(&mut self, text: &str) {
        self.hush();
        self.reading = self.home_voice(text);
        self.voice.say(text, self.reading);
    }

    /// Nothing is read out any more.
    pub(super) fn hush(&mut self) {
        self.voice.hush();
        if let Some(seq) = self.reading.take().filter(|_| self.is_online()) {
            self.say(protocol::speak_stop(seq));
        }
    }

    pub(super) fn assistant_offline(&mut self) {
        self.voice.lost();
        if self.chat.doing != Doing::Nothing {
            self.ears.hush(false);
            self.chat.fail("The connection to Home Assistant broke off");
        }
    }

    pub(super) fn assistant_news(&mut self, n: News) {
        match self.chat.came(n) {
            Then::Nothing => {}
            Then::MicOff => self.ears.hush(false),
            Then::Over { spoken, answer, more } => {
                self.ears.hush(false);
                let seen = self.screen == Screen::Assistant && panel::is_open();
                self.follow_up = spoken && more && seen;
                match answer.filter(|_| spoken && seen && self.settings.assistant.aloud && hears()) {
                    Some(a) => self.read_out(&a),
                    None => self.spoken(),
                }
            }
        }
    }

    /// The answer was read out, or did not need to be.
    pub(super) fn spoken(&mut self) {
        if std::mem::take(&mut self.follow_up) && panel::is_open() {
            // (the answer was a question)
            self.listen(true);
        } else if self.linger.is_some() {
            self.linger = Some(Some(sys::mono_ms() + LINGER_MS));
        }
    }

    /// The microphone works again, or why it does not.
    pub(super) fn mic_trouble(&mut self, why: Option<String>) {
        if let Some(w) = why.as_ref().filter(|_| self.chat.doing == Doing::Listening) {
            self.stop_talking();
            self.chat.fail(w);
        }
        self.mic_note = why.unwrap_or_default();
    }

    /// A popup that came by itself closes by itself, unless the user has taken to it.
    pub(super) fn assistant_tick(&mut self, now: u64) {
        let Some(until) = self.linger else {
            return;
        };
        if panel::is_active() || panel::floats() || !panel::is_open() || self.screen != Screen::Assistant {
            self.linger = None;
        } else if until.is_some_and(|u| now >= u) && !panel::pointed_at() {
            self.linger = None;
            panel::dismiss();
        }
    }

    pub(super) fn set_assistant(&mut self, set: Set) {
        let a = &mut self.settings.assistant;
        match set {
            Set::Aloud(on) => a.aloud = on,
            Set::HomeVoice(on) => a.home_voice = on,
            Set::Wake(on) => (a.wake, a.muted) = (on, false),
            Set::Muted(on) => a.muted = on,
            Set::Bar(i) => a.bar = [Bar::Off, Bar::Top, Bar::Bottom][i.clamp(0, 2) as usize],
        }
        if !self.settings.assistant.aloud {
            self.hush();
        }
        self.mic_note.clear();
        self.save();
    }

    pub(super) fn fill_assistant(&self, w: &SettingsWindow) {
        let (on, voice) = self.assistant();
        let old = self.integration.as_ref().is_some_and(|v| *v < semver::Version::new(0, 10, 0));
        w.set_a_on(on);
        w.set_a_voice(voice);
        w.set_a_why(s(match () {
            _ if !self.is_online() => "This needs a connection to Home Assistant.",
            _ if old => TOO_OLD,
            _ => NOT_ALLOWED,
        }));
        let a = &self.settings.assistant;
        w.set_a_aloud(a.aloud);
        w.set_a_speaks(self.speaks);
        w.set_a_home_voice(a.home_voice);
        w.set_a_wake(a.wake);
        w.set_a_muted(a.muted);
        w.set_a_trouble(s(&self.mic_note));
        w.set_a_shortcut(s(&a.shortcut));
        w.set_a_recording(self.design.recording == SHORTCUT);
        w.set_a_note(s(self.note_for(SHORTCUT)));
    }
}

/// The demo makes everything up, also what is said (unless a file is there to be heard).
fn hears() -> bool {
    !sys::is_demo() || std::env::var_os("WINDOWSILL_MIC").is_some()
}
