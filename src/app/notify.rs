//! What becomes a notification, and when: at once, later because something is full-screen or the PC is locked,
//! or only behind the bell in the popup because Do not disturb is on.

use crate::app::notes::{self, Bar, Card, Do, Sound, Then};
use crate::app::pictures::{self, Art};
use crate::app::state::App;
use crate::app::timing::Waiting;
use crate::app::ui_queue::{post, Chosen, Cmd};
use crate::app::{cards, live, look, sys, theme};
use std::sync::Arc;
use windowsill::core::glyph;
use windowsill::core::notice::{Notice, Used};
use windowsill::core::pc::{Plan, LATER_MINUTES};

const COUNTDOWN: &str = "countdown";

pub enum When {
    Now,
    Later,
    /// It is in the list under the bell, and that is all.
    Bell,
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

fn home_key(n: &Notice) -> String {
    format!("home:{}", n.tag.as_ref().unwrap_or(&n.id))
}

impl App {
    pub(super) fn when(&self, critical: bool) -> When {
        if critical {
            When::Now
        } else if sys::do_not_disturb() {
            When::Bell
        } else if self.in_the_way() || self.holds_back() {
            When::Later
        } else {
            When::Now
        }
    }

    // ---------------------------------------------------------------- from Home Assistant

    /// Shows it, once its picture is read.
    pub(super) fn show_notice(&mut self, n: Notice) {
        if n.picture.is_none() {
            return self.notice_ready(n, None);
        }
        std::thread::spawn(move || {
            let art = n.picture.as_deref().and_then(pictures::read);
            if art.is_none() {
                log::warn!("the picture of a notification cannot be read");
            }
            post(Cmd::Notice(Box::new(n), art.map(Arc::new)));
        });
    }

    pub(super) fn notice_ready(&mut self, n: Notice, art: Option<Arc<Art>>) {
        // (taken back meanwhile)
        if self.history.get(&n.id).is_none() {
            return;
        }
        let used = |u: Used| Then::Used(u);
        let title = n.title.as_deref().unwrap_or("").trim();
        let (icon, color) = match () {
            _ if n.critical => ("bell-outline", notes::RED),
            _ if art.is_some() => ("cctv", notes::INDIGO),
            _ if n.reply.is_some() => ("message-processing", notes::PURPLE),
            _ if !n.buttons.is_empty() => ("home-assistant", notes::ORANGE),
            _ => ("message-text", notes::BLUE),
        };
        let mut c = Card::new(&home_key(&n), glyph::known(n.icon.as_deref(), icon), color, title, n.message.trim());
        c.past = n.id.clone();
        c.picture = art;
        c.click = Some(used(Used::Open(n.id.clone())));
        c.reply = n.reply.as_ref().map(|hint| (if hint.trim().is_empty() { "Reply".into() } else { hint.clone() }, used(Used::Reply(n.id.clone()))));
        c.buttons = n.buttons.iter().enumerate().map(|(i, b)| (b.title.clone(), used(Used::Press(n.id.clone(), i)))).collect();
        let answers = c.reply.is_some() || !c.buttons.is_empty();
        c.seconds = (!n.critical).then_some(if answers { notes::SECONDS_WITH_BUTTONS } else { notes::SECONDS });
        if n.critical && !answers {
            c.buttons.push(("OK".into(), used(Used::Stop)));
        }
        if n.live {
            c.seconds = None;
            c.bar = n.progress.map(|p| Bar {
                part: (p / 100.0) as f32,
                color: live::BAR,
                left: n.progress_left.clone().unwrap_or_default(),
                right: n.progress_right.clone().unwrap_or_default(),
            });
        }
        c.sound = match n.sound.as_str() {
            "none" => Sound::None,
            "message" => Sound::Message,
            "mail" => Sound::Mail,
            "reminder" => Sound::Reminder,
            _ => Sound::Default,
        };
        if n.update {
            // (one that was closed stays closed)
            notes::change(c, false);
        } else {
            notes::show(c);
        }
    }

    /// The button in Settings: whatever is in the way, to see where they are.
    pub(super) fn try_note(&mut self) {
        let mut c = Card::new("try", "message-text", notes::BLUE, "This is a notification", "Drag it anywhere to keep it open there.");
        c.click = Some(Then::Used(Used::Stop));
        notes::show(c);
    }

    pub(super) fn take_back(&mut self, tag: &str) {
        notes::close_key(&format!("home:{tag}"));
    }

    // ---------------------------------------------------------------- the app's own

    /// Now or when nothing is in the way any more; and in the list under the bell. `launch` says what a click on
    /// it is (core::notice::Used).
    pub fn report(&mut self, title: &str, text: &str, launch: &str) {
        let past = self.remember(title, text, launch);
        match self.when(false) {
            When::Now => self.show_own(past, title, text, launch),
            When::Later => self.hold_own(past, title, text, launch),
            When::Bell => {}
        }
    }

    /// In the list under the bell. Returns what it is called there.
    pub(super) fn remember(&mut self, title: &str, text: &str, launch: &str) -> String {
        let past = self.history.add_own(title, text, launch, now());
        self.save_history();
        past
    }

    pub(super) fn show_own(&mut self, past: String, title: &str, text: &str, launch: &str) {
        let used = Used::read(launch);
        let (icon, color) = match &used {
            Used::Device(id) => match self.device(id) {
                Some(d) => {
                    let icon = self.own_icon(id).map(String::from).unwrap_or_else(|| cards::device_icon(&d).to_string());
                    (icon, look::hues(&theme::palette(), id, &d).1)
                }
                None => ("bell-outline".into(), notes::ORANGE),
            },
            Used::Updates | Used::ServiceUpdate => ("update".into(), notes::BLUE),
            Used::ThisPc => ("information-outline".into(), notes::BLUE),
            Used::Notices => ("bell-outline".into(), notes::BLUE),
            _ => ("information-outline".into(), notes::ORANGE),
        };
        let key = if launch.starts_with("device:") { launch.to_string() } else { format!("own:{title}") };
        let mut c = Card::new(&key, &icon, color, title, text);
        c.past = past;
        if used == Used::ServiceUpdate {
            // (it stays until something is done with it)
            c.buttons = vec![("Update".into(), Then::Used(used))];
            (c.click, c.seconds) = (Some(Then::Used(Used::ThisPc)), None);
        } else {
            c.click = Some(Then::Used(used));
        }
        notes::show(c);
    }

    pub fn ring_card(&mut self, id: &str, title: &str, text: &str, name: &str) {
        let mut c = Card::new(&format!("timer:{id}"), "timer-outline", notes::GREEN, title, text);
        c.buttons = vec![("Stop".into(), Then::Used(Used::Stop)), ("1 more minute".into(), Then::Used(Used::Again(name.into())))];
        (c.seconds, c.sound) = (None, Sound::Alarm);
        notes::show(c);
    }

    // ---------------------------------------------------------------- before a shutdown

    /// The time before a shutdown and the like.
    pub(super) fn show_countdown(&mut self, plan: &Plan) {
        notes::show(countdown(plan, plan.at.saturating_sub(sys::mono_ms())));
    }

    pub(super) fn fill_countdown(&self, plan: &Plan, left: u64) {
        notes::change(countdown(plan, left), false);
    }

    pub(super) fn hide_countdown(&self) {
        notes::close_key(COUNTDOWN);
    }

    // ---------------------------------------------------------------- what is done with them

    pub(super) fn on_note(&mut self, id: u32, what: Do) {
        let Some((past, then, typed)) = notes::done(id, what) else {
            return;
        };
        // (somebody has read it)
        if self.history.see_one(&past) {
            self.save_history();
        }
        match then {
            Some(Then::Used(u)) => self.used(u, typed),
            Some(Then::Countdown(c)) => self.countdown_chosen(c),
            Some(Then::Live(id, end)) => self.live_pressed(&id, end),
            Some(Then::Auto(id, yes)) => self.auto_allowed(id, yes),
            Some(Then::Lamp) => self.lamp_pressed(),
            Some(Then::Camera(id)) => self.open_camera(&id),
            None => {}
        }
        self.refresh();
    }

    pub(super) fn let_out(&mut self, all: Vec<Waiting>) {
        /// More than this are not shown one by one afterwards.
        const ONE_BY_ONE: usize = 3;
        log::info!("nothing is in the way any more: {} notifications waited", all.len());
        if sys::do_not_disturb() {
            return;
        }
        let (live, all): (Vec<_>, Vec<_>) = all.into_iter().partition(|w| matches!(w, Waiting::Live(_)));
        for w in live {
            if let Waiting::Live(id) = w {
                self.live_show(&id);
            }
        }
        if all.len() > ONE_BY_ONE {
            let text = "They came while something was full-screen or this PC was locked. Click to see them.";
            return self.show_own(String::new(), &format!("{} notifications", all.len()), text, "notices:");
        }
        for w in all {
            match w {
                Waiting::Home(n) => self.show_notice(*n),
                Waiting::Live(_) => {}
                Waiting::Own { past, title, text, launch } => self.show_own(past, &title, &text, &launch),
            }
        }
    }
}

fn countdown(plan: &Plan, left: u64) -> Card {
    let (doing, what) = plan.action.words();
    let seconds = left.div_ceil(1000);
    let text = match plan.warning {
        true => "Save your work.".into(),
        false => format!("Home Assistant asked this PC to {what}."),
    };
    let mut c = Card::new(COUNTDOWN, "power-standby", notes::BLUE, &format!("{doing} in {}:{:02}", seconds / 60, seconds % 60), &text);
    let button = |t: &str, c: Chosen| (t.to_string(), Then::Countdown(c));
    if plan.warning {
        c.buttons.push(button(&format!("Delay {LATER_MINUTES} Min"), Chosen::Later));
    }
    c.buttons.extend([button("Cancel", Chosen::Skip), button("Now", Chosen::Now)]);
    if !plan.warning {
        let part = left as f32 / plan.span.max(1) as f32;
        c.bar = Some(Bar { part, color: notes::BLUE, left: String::new(), right: String::new() });
    }
    (c.seconds, c.closes, c.sound) = (None, false, Sound::Reminder);
    c
}
